//! LAMB's overlay and snap providers (`cadcraft-integration.md` §7): while a space is a LAMB view's
//! block (`Space::Block("LAMB_VIEW_<id>")`), [`lamb_overlay`] draws that view's intersection markers
//! and cut lines over the drawing, and [`lamb_snaps`] offers every marker centre as a snap point.
//! Block coordinates are the view's local coordinates, so lamb-core's output is drawn as-is. In a
//! view's assembly block (`LAMB_ASSEMBLY_<id>`) it draws the assembly-space ghost instead
//! ([`crate::asmview::draw`]: what the assembly plan does not lay, in grey). Any other space, and
//! any error reading the LAMB slots or deriving, gives nothing.

use std::sync::{Mutex, OnceLock, PoisonError, Weak};

use cadcraft_color::Rgb;
use cadcraft_doc::{Drawing, Entity, Handle, Space};
use cadcraft_engine::snap::{SnapHit, register_snap_provider};
use cadcraft_geom::{Vec2, Vec3};
use cadcraft_render::{DPrim, DisplayList, Kind, Options, register_overlay_provider};
use lamb_core::derivation::datums::compute_datum_lines_for_view;
use lamb_core::derivation::linking::find_link_for_marker;
use lamb_core::derivation::markers::{
    Marker, MarkerShape, VerticalCutLineOverlay, compute_cut_lines_for_view, compute_link_markers_for_view, compute_plan_cut_lines_for_view,
    compute_vertical_cut_lines_for_view,
};
use lamb_core::derivation::projection::{Uz, vertical_uz_to_local};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::model::Id;

use crate::annotations::{LEVEL_OVERRUN_MM, common_of, cut_symbol, entity_of, k, text_font};
use crate::project::DrawingProject;
use crate::schema::view_block_name;

pub(crate) mod halo;
pub(crate) mod underlay;

/// Marker radius as a fraction of the visible height: `view_height / MARKER_VIEW_FRACTION`.
const MARKER_VIEW_FRACTION: f64 = 150.0;
/// Marker radius (mm) when the build has no visible height.
const MARKER_FALLBACK_RADIUS_MM: f64 = 100.0;
/// Vertices in a marker outline.
const MARKER_SEGMENTS: usize = 32;
const MARKER_COLOR: Rgb = Rgb(0, 190, 255);
const MARKER_ASSUMED_Z_COLOR: Rgb = Rgb(120, 140, 160);
const CUT_LINE_COLOR: Rgb = Rgb(255, 170, 0);
/// Datum planes from other views: the GRID layer's `#5090e0`.
pub(crate) const DATUM_LINE_COLOR: Rgb = Rgb(0x50, 0x90, 0xe0);
/// A picked view's cut lines (TS `SELECTED_OVERLAY_COLOR`, `#4da3ff`).
const SELECTED_OVERLAY_COLOR: Rgb = Rgb(0x4d, 0xa3, 0xff);
const SNAP_NAME: &str = "LAMB marker";

/// The view id a space's block name stands for (`view_block_name(id)`), without checking the
/// document holds that view.
pub(crate) fn view_id(space: &Space) -> Option<Id> {
    let Space::Block(name) = space else { return None };
    let id = Id(name.strip_prefix("LAMB_VIEW_")?.parse().ok()?);
    (view_block_name(id) == *name).then_some(id)
}

/// The LAMB view a space edits: `Space::Block(view_block_name(id))` for a view in the document.
pub(crate) fn view_of<'a>(d: &'a Drawing, space: &Space) -> Option<(DrawingProject<'a>, Id)> {
    let id = view_id(space)?;
    let dp = DrawingProject::new(d).ok()?;
    dp.document().views.iter().any(|v| v.id() == id).then_some((dp, id))
}

fn marker_radius(opts: &Options) -> f64 {
    marker_radius_at(opts.view_height)
}

/// Marker radius at a visible height of `view_height` (0: none known).
pub(crate) fn marker_radius_at(view_height: f64) -> f64 {
    if view_height > 0.0 { view_height / MARKER_VIEW_FRACTION } else { MARKER_FALLBACK_RADIUS_MM }
}

/// Semi-axes (along local X, along local Y) of a marker of radius `r`.
pub(crate) fn semi_axes(shape: MarkerShape, r: f64) -> (f64, f64) {
    match shape {
        MarkerShape::Circle | MarkerShape::Diamond => (r, r),
        MarkerShape::Ellipse2 => (2.0 * r, r),
        MarkerShape::Ellipse5 => (5.0 * r, r),
    }
}

fn outline(m: &Marker, r: f64) -> Vec<Vec2> {
    let (a, b) = semi_axes(m.shape, r);
    let c = m.position;
    if m.shape == MarkerShape::Diamond {
        return vec![Vec2::new(c.x + a, c.y), Vec2::new(c.x, c.y + b), Vec2::new(c.x - a, c.y), Vec2::new(c.x, c.y - b)];
    }
    (0..MARKER_SEGMENTS)
        .map(|i| {
            let t = std::f64::consts::TAU * i as f64 / MARKER_SEGMENTS as f64;
            Vec2::new(c.x + a * t.cos(), c.y + b * t.sin())
        })
        .collect()
}

pub(crate) fn push(list: &mut DisplayList, handle: Handle, color: Rgb, kind: Kind, pts: &[Vec2]) {
    let into_tris = matches!(kind, Kind::Tris | Kind::Mask);
    let buf = if into_tris { &mut list.tris } else { &mut list.verts };
    let start = buf.len() as u32;
    buf.extend_from_slice(pts);
    list.prims.push(DPrim { handle, color, aci7: false, lw: 0.0, transparency: 0, kind, start, len: pts.len() as u32 });
}

/// Where a crossing section's line runs in `space`, at length factor `f`: the view block's y range,
/// or the floor line of an empty one, ±[`LEVEL_OVERRUN_MM`].
fn crossing_span(d: &Drawing, dp: &DrawingProject<'_>, space: &Space, id: Id, f: f64) -> (f64, f64) {
    let ext = d.extents(space);
    let over = LEVEL_OVERRUN_MM * f;
    if ext.is_empty() {
        let y = dp.view(id).map_or(0.0, |v| vertical_uz_to_local(&v, Uz { u: 0.0, z: 0.0 }).y);
        return (y - over, y + over);
    }
    (ext.min.y - over, ext.max.y + over)
}

/// The arrows and names of a section crossing this one, as its cut symbol has in a plan, at both
/// ends of `span`; the line itself is [`base`]'s.
fn crossing_ends(d: &Drawing, c: &VerticalCutLineOverlay, span: (f64, f64), color: Rgb, f: f64, opts: &Options) -> DisplayList {
    let end = |y: f64| Vec3::new(c.local_x, y, 0.0);
    let items = cut_symbol(&text_font(d), end(span.0), end(span.1), (c.gaze_x, 0.0), &c.name, None, f);
    let handle = Handle(c.source_view_id.0);
    let entities: Vec<Entity> = items
        .into_iter()
        .skip(1) // the finite cut line
        .map(|i| Entity { handle, common: common_of(&i), kind: entity_of(&i) })
        .collect();
    let mut list = cadcraft_render::build_entities(d, &entities, &Options { view: None, ..opts.clone() });
    for p in &mut list.prims {
        (p.handle, p.color, p.aci7) = (handle, color, false);
    }
    list
}

/// Everything LAMB draws over a view: its [`base`] and, on screen, last, the lines that would follow
/// the one being placed ([`follow_list`]).
pub fn lamb_overlay(d: &Drawing, space: &Space, opts: &Options) -> DisplayList {
    let mut list = base(d, space, opts);
    if opts.min_dash > 0.0 {
        append_list(&mut list, follow_list(d, space, opts));
    }
    list
}

/// The lines that would follow the one being placed ([`crate::viewpick::following`]). A provider of its
/// own, since only these change with the cursor. Registered providers are never plotted, so it asks
/// nothing of `opts`.
fn follow_list(_: &Drawing, space: &Space, _: &Options) -> DisplayList {
    let mut list = DisplayList::default();
    let Some(id) = view_id(space) else { return list };
    for line in crate::viewpick::following(id) {
        let pts = crate::layerhatch::flattened(&line);
        for p in &pts {
            list.bounds.add(*p);
        }
        push(&mut list, Handle(0), MARKER_COLOR, Kind::Polyline, &pts);
    }
    list
}

/// The [`base`] lists of the drawing a preview runs in (LAMB T782).
struct KeptBase {
    /// While this is held no other drawing takes the address, and an edit of this one leaves it.
    drawing: Weak<Drawing>,
    /// [`crate::viewpick::base_generation`] the lists were built at.
    generation: u64,
    lists: Vec<(Space, Options, DisplayList)>,
}

static KEPT_BASE: Mutex<Option<KeptBase>> = Mutex::new(None);

/// More than this many view heights and spaces in one command: the oldest goes.
const MAX_KEPT: usize = 16;

/// Keep the base lists of `drawing` from now on, until [`drop_base`].
pub(crate) fn keep_base(drawing: Weak<Drawing>) {
    let mut kept = KEPT_BASE.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.as_ref().is_none_or(|k| !k.drawing.ptr_eq(&drawing)) {
        *kept = Some(KeptBase { drawing, generation: 0, lists: Vec::new() });
    }
}

pub(crate) fn drop_base() {
    *KEPT_BASE.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The two ask for the same list. One with a plot style table or a cancel flag is never the same.
fn same_options(a: &Options, b: &Options) -> bool {
    // Every field named: a new one has to be decided on here.
    let Options {
        tolerance,
        min_dash,
        text,
        linetypes,
        fill,
        lineweights,
        view_height,
        view_twist,
        view_center,
        plot_style_table,
        view,
        skip_viewport,
        transparency,
        on_screen,
        cancel,
        coarser_hatches,
        plot_scale,
        clip_frames,
        thin_text,
    } = a;
    let plain = plot_style_table.is_none() && b.plot_style_table.is_none() && cancel.is_none() && b.cancel.is_none();
    plain
        && (*tolerance, *min_dash, *view_height) == (b.tolerance, b.min_dash, b.view_height)
        && (*view_twist, *view_center) == (b.view_twist, b.view_center)
        && (*text, *linetypes, *fill, *lineweights) == (b.text, b.linetypes, b.fill, b.lineweights)
        && (*transparency, *on_screen) == (b.transparency, b.on_screen)
        && (*coarser_hatches, *plot_scale, *clip_frames, *thin_text) == (b.coarser_hatches, b.plot_scale, b.clip_frames, b.thin_text)
        && *view == b.view
        && *skip_viewport == b.skip_viewport
}

/// The provider of [`base`]: the kept list where a preview runs and nothing it shows has changed.
fn kept_base(d: &Drawing, space: &Space, opts: &Options) -> DisplayList {
    let generation = crate::viewpick::base_generation();
    let of_d = |k: &KeptBase| std::ptr::eq(k.drawing.as_ptr(), d);
    {
        let kept = KEPT_BASE.lock().unwrap_or_else(PoisonError::into_inner);
        let hit = kept.as_ref().filter(|k| of_d(k) && k.generation == generation);
        if let Some((_, _, list)) = hit.and_then(|k| k.lists.iter().find(|(s, o, _)| s == space && same_options(o, opts))) {
            return list.clone();
        }
    }
    let list = base(d, space, opts);
    let mut kept = KEPT_BASE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(k) = kept.as_mut().filter(|k| of_d(k)) {
        if k.generation != generation {
            k.generation = generation;
            k.lists.clear();
        }
        if k.lists.len() >= MAX_KEPT {
            k.lists.remove(0);
        }
        k.lists.push((space.clone(), opts.clone(), list.clone()));
    }
    list
}

/// The overlay of a view without the lines following the cursor: the edited view's underlay ([`underlay`], drawn first, pale), its layer
/// hatch fills ([`crate::layerhatch::draw`], at least 50 % transparent), its generated
/// annotation ([`crate::annotations::draw`]: cut symbols or level lines), its halos
/// ([`halo`]: RESOLVE's attention, unaccepted AI lines' glow), the selected detail tag's walls and
/// placed detail ([`crate::taghighlight`]), a detail's reference line
/// ([`crate::detailref`], magenta), a detail's repeat ghosts ([`crate::repeats::draw`], one pale copy
/// of each repeat's members at its pitch), its outside points ([`crate::outside::draw`]), an assembly block's ghost ([`crate::asmview::draw`]),
/// then its markers, cut lines (in a section also the other sections crossing it, each a vertical
/// line with its name and gaze arrow at both ends, LAMB T765) and the datum planes of other views that cross it, in its block's
/// coordinates.
fn base(d: &Drawing, space: &Space, opts: &Options) -> DisplayList {
    let mut list = underlay::draw(d, space, opts);
    append_list(&mut list, crate::layerhatch::draw(d, space, opts));
    append_list(&mut list, crate::annotations::draw(d, space, opts));
    append_list(&mut list, halo::draw(d, space, opts));
    append_list(&mut list, crate::taghighlight::draw(d, space, opts));
    append_list(&mut list, crate::detailref::draw(d, space, opts));
    append_list(&mut list, crate::repeats::draw(d, space, opts));
    append_list(&mut list, crate::outside::draw(d, space, opts));
    append_list(&mut list, crate::asmview::draw(d, space, opts));
    let Some((dp, id)) = view_of(d, space) else { return list };
    let Ok(markers) = compute_link_markers_for_view(&dp, id) else { return list };
    let Ok(cuts) = compute_cut_lines_for_view(&dp, id) else { return list };
    let plan_cuts = compute_plan_cut_lines_for_view(&dp, id);
    let datums = compute_datum_lines_for_view(&dp, id).unwrap_or_default();

    let picked = crate::viewpick::highlighted();
    let cut_color = |v: Id| if picked == Some(v) { SELECTED_OVERLAY_COLOR } else { CUT_LINE_COLOR };
    let r = marker_radius(opts);
    // The travel ring sits 4 px outside the marker (TS `drawTravelRing`); plots have no pixels.
    let r_ring = if opts.min_dash > 0.0 { r + 2.0 * opts.min_dash } else { r * 1.3 };
    let travelling = crate::viewpick::travelling();
    let travels = |m: &Marker| !travelling.is_empty() && find_link_for_marker(&dp, m, id).is_some_and(|l| travelling.contains(&l.id));
    for m in &markers {
        let handle = Handle(m.source_entity_id.0);
        let color = if m.assumed_z { MARKER_ASSUMED_Z_COLOR } else { MARKER_COLOR };
        let mut ring = outline(m, r);
        for p in &ring {
            list.bounds.add(*p);
        }
        if m.filled {
            let c = Vec2::new(m.position.x, m.position.y);
            let fan: Vec<Vec2> = (0..ring.len()).flat_map(|i| [c, ring[i], ring[(i + 1) % ring.len()]]).collect();
            push(&mut list, handle, color, Kind::Tris, &fan);
        }
        if let Some(first) = ring.first().copied() {
            ring.push(first);
        }
        push(&mut list, handle, color, Kind::Polyline, &ring);
        if travels(m) {
            let mut tr = outline(m, r_ring);
            if let Some(first) = tr.first().copied() {
                tr.push(first);
            }
            for p in &tr {
                list.bounds.add(*p);
            }
            push(&mut list, handle, color, Kind::Polyline, &tr);
        }
    }
    for c in &cuts {
        let pts = [Vec2::new(c.from.x, c.from.y), Vec2::new(c.to.x, c.to.y)];
        list.bounds.add(pts[0]);
        list.bounds.add(pts[1]);
        push(&mut list, Handle(c.source_view_id.0), cut_color(c.source_view_id), Kind::Polyline, &pts);
    }
    for c in &plan_cuts {
        let base = Vec2::new(0.0, c.local_y);
        list.bounds.add(base);
        push(&mut list, Handle(c.source_view_id.0), cut_color(c.source_view_id), Kind::Infinite { ray: false }, &[base, Vec2::new(1.0, 0.0)]);
    }
    let crossings = compute_vertical_cut_lines_for_view(&dp, id);
    if !crossings.is_empty() {
        let f = k(crate::sheets::view_scale(d, dp.document(), id));
        let span = crossing_span(d, &dp, space, id, f);
        for c in &crossings {
            let color = cut_color(c.source_view_id);
            let base = Vec2::new(c.local_x, span.0);
            list.bounds.add(base);
            push(&mut list, Handle(c.source_view_id.0), color, Kind::Infinite { ray: false }, &[base, Vec2::new(0.0, 1.0)]);
            append_list(&mut list, crossing_ends(d, c, span, color, f, opts));
        }
    }
    for g in &datums {
        let from = Vec2::new(g.from.x, g.from.y);
        let to = Vec2::new(g.to.x, g.to.y);
        list.bounds.add(from);
        let handle = Handle(g.source_entity_id.0);
        if g.infinite {
            push(&mut list, handle, DATUM_LINE_COLOR, Kind::Infinite { ray: false }, &[from, to - from]);
        } else {
            list.bounds.add(to);
            push(&mut list, handle, DATUM_LINE_COLOR, Kind::Polyline, &[from, to]);
        }
    }
    list
}

/// Append `more` to `list`, rebasing its prims onto `list`'s buffers.
fn append_list(list: &mut DisplayList, more: DisplayList) {
    let (v0, t0) = (list.verts.len() as u32, list.tris.len() as u32);
    for p in &more.prims {
        let base = if matches!(p.kind, Kind::Tris | Kind::Mask) { t0 } else { v0 };
        list.prims.push(DPrim { start: p.start + base, ..*p });
    }
    list.verts.extend_from_slice(&more.verts);
    list.tris.extend_from_slice(&more.tris);
    list.bounds = list.bounds.union(&more.bounds);
}

/// The snap provider: every marker centre of the edited view within `aperture` of the cursor,
/// plus the underlay's snaps ([`underlay`]; the assembly block's with the running `osmode`).
/// Nothing inside the underlay's own snap call.
pub fn lamb_snaps(d: &Drawing, space: &Space, cursor: Vec2, aperture: f64, osmode: u32) -> Vec<SnapHit> {
    if underlay::nested() {
        return Vec::new();
    }
    let mut hits = underlay::snaps(d, space, cursor, aperture, osmode);
    let Some((dp, id)) = view_of(d, space) else { return hits };
    let Ok(markers) = compute_link_markers_for_view(&dp, id) else { return hits };
    hits.extend(markers.iter().map(|m| Vec2::new(m.position.x, m.position.y)).filter(|p| p.dist(cursor) <= aperture).map(|point| SnapHit {
        point,
        mode: 0,
        name: SNAP_NAME,
        viewport: None,
        deferred: None,
        source: None,
    }));
    hits
}

/// Register [`lamb_overlay`]'s two halves, [`lamb_snaps`], the underlay's extents, the pane relations ([`crate::panes`]) and the
/// virtual corner hook ([`crate::fillet`]) with CADCraft's process-global registries. Only the first call registers; later calls return its
/// result.
pub fn register_providers() -> Result<(), &'static str> {
    static DONE: OnceLock<Result<(), &'static str>> = OnceLock::new();
    *DONE.get_or_init(|| {
        register_overlay_provider(kept_base)?;
        register_overlay_provider(follow_list)?;
        register_snap_provider(lamb_snaps)?;
        cadcraft_engine::extents_ext::register_extents_source(underlay::extents)?;
        crate::panes::register()?;
        crate::viewpick::register()?;
        crate::fillet::register()?;
        crate::rounding::register()?;
        crate::saveform::register()?;
        cadcraft_doc::register_model_hidden(crate::views::model_hidden)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::schedule::tests::{elevation, layer, window_south};
    use cadcraft_engine::Session;
    use lamb_core::derivation::markers::compute_seen_markers_for_vertical_view;
    use lamb_core::derivation::read::ProjectRead;
    use serde_json::json;

    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    /// `window_south` cut at 1200 with a WALL-EXT cap (2000,0)-(2000,200) and the South elevation
    /// along y = -1000, edited. Returns (session, plan, elevation, cap, the cap's seen marker).
    pub(crate) fn seen_cap() -> T<(Session, Id, Id, Id, Vec2)> {
        let (mut s, plan) = window_south()?;
        s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 1200 }))?;
        layer(&mut s, "WALL-EXT")?;
        let cap = upright(&mut s, Vec2::new(2000.0, 0.0), 0.0, 200.0)?;
        let elev = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": elev.0 }))?;
        let at = {
            let dp = DrawingProject::new(s.doc()?)?;
            let v = dp.view(elev).ok_or("no elevation")?;
            let m = compute_seen_markers_for_vertical_view(&dp, &v)?.into_iter().find(|m| m.source_entity_id == cap).ok_or("no seen marker")?;
            Vec2::new(m.position.x, m.position.y)
        };
        Ok((s, plan, elev, cap, at))
    }

    /// A line up through `at` on the current layer, from `below` under it to `above` over it.
    pub(crate) fn upright(s: &mut Session, at: Vec2, below: f64, above: f64) -> T<Id> {
        let r = s.execute("line", &json!({ "points": [[at.x, at.y - below], [at.x, at.y + above]] }))?;
        Ok(Id(Handle::parse_hex(r["handles"][0].as_str().ok_or("no handle")?).ok_or("bad handle")?.0))
    }

    #[test]
    fn an_elevation_draws_a_seen_marker_as_a_diamond_filled_once_linked_and_snaps_to_it() -> T<()> {
        let (mut s, _, elev, cap, at) = seen_cap()?;
        let space = Space::Block(view_block_name(elev));
        let opts = Options { view_height: 15_000.0, ..Options::default() };
        let r = 100.0;
        let tips = [Vec2::new(at.x + r, at.y), Vec2::new(at.x, at.y + r), Vec2::new(at.x - r, at.y), Vec2::new(at.x, at.y - r)];
        // The cap's drawn prims: its outlines and its fans.
        let drawn = |s: &Session| -> T<(Vec<Vec<Vec2>>, Vec<Vec<Vec2>>)> {
            let l = lamb_overlay(s.doc()?, &space, &opts);
            let of = |kind: Kind, buf: &[Vec2]| -> Vec<Vec<Vec2>> {
                let mine = l.prims.iter().filter(|p| p.kind == kind && p.handle == Handle(cap.0));
                mine.filter_map(|p| buf.get(p.start as usize..(p.start + p.len) as usize)).map(<[Vec2]>::to_vec).collect()
            };
            Ok((of(Kind::Polyline, &l.verts), of(Kind::Tris, &l.tris)))
        };
        let ring = vec![tips[0], tips[1], tips[2], tips[3], tips[0]];
        assert_eq!(drawn(&s)?, (vec![ring.clone()], vec![]), "hollow");

        let hits = lamb_snaps(s.doc()?, &space, Vec2::new(at.x + 5.0, at.y), 50.0, 0);
        assert!(hits.iter().any(|h| h.name == SNAP_NAME && h.point == at), "snaps to the diamond");

        layer(&mut s, "WALL-EXT")?;
        upright(&mut s, at, 300.0, 900.0)?;
        let (rings, fans) = drawn(&s)?;
        assert_eq!(rings, [ring], "same outline");
        let fan: Vec<Vec2> = (0..4).flat_map(|i| [at, tips[i], tips[(i + 1) % 4]]).collect();
        assert_eq!(fans, [fan], "filled");
        Ok(())
    }

    #[test]
    fn clicking_a_filled_diamond_toggles_its_link_within_the_drawn_outline() -> T<()> {
        let (mut s, _, _, _, at) = seen_cap()?;
        layer(&mut s, "WALL-EXT")?;
        let line = upright(&mut s, at, 300.0, 900.0)?;
        s.viewport_px = (3000.0, 2000.0);
        let mut v = s.state()?.view();
        v.height = 6000.0;
        s.state_mut()?.set_view(v);
        // In marker radii: the first two are in the bounding box, one of them in a circle's outline.
        for (dx, dy, travels) in [(0.9, 0.9, false), (0.6, 0.6, false), (0.7, 0.2, true)] {
            s.set_selection(vec![Handle(line.0)]);
            let p = Vec2::new(at.x + 40.0 * dx, at.y + 40.0 * dy);
            s.idle_click(p, false)?;
            assert_eq!(s.travel().len(), usize::from(travels), "({dx}, {dy})");
            if travels {
                s.idle_click(p, false)?;
                assert!(s.travel().is_empty(), "a second click takes it out");
            }
            s.cancel();
            s.cancel();
        }
        Ok(())
    }

    /// LAMB T849: a new plan's cut line lies across a section 1200 above its floor, on screen only.
    #[test]
    fn a_new_plans_cut_line_shows_in_a_section_and_a_sheet_does_not_plot_it() -> T<()> {
        let _g = crate::refpane::tests::lock();
        let (mut s, plan, a, _) = crate::refpane::tests::project()?;
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        s.execute("line", &json!({ "points": [[1000, 0], [1000, 2500]] }))?;
        let l = lamb_overlay(s.doc()?, &Space::Block(view_block_name(a)), &Options::default());
        let of_plan: Vec<_> = l.prims.iter().filter(|p| p.handle == Handle(plan.0) && p.color == CUT_LINE_COLOR).collect();
        let [line] = of_plan.as_slice() else { return Err(format!("{of_plan:?}").into()) };
        assert_eq!(line.kind, Kind::Infinite { ray: false });
        let ends = l.verts.get(line.start as usize..(line.start + line.len) as usize);
        assert_eq!(ends, Some([Vec2::new(0.0, 1200.0), Vec2::new(1.0, 0.0)].as_slice()), "level, 1200 above the floor");

        s.execute("newsheet", &json!({ "name": "S1", "viewIds": [a.0] }))?;
        let plot = cadcraft_render::build_plot(s.doc()?, &Space::Paper("S1".into()), &Options::default());
        assert!(!plot.prims.is_empty() && plot.prims.iter().all(|p| p.color != CUT_LINE_COLOR), "never plotted");
        Ok(())
    }

    /// LAMB T765: section C on the upper plan crosses A-A on the ground plan at u 3000: each shows
    /// the other as one vertical line with a name and arrow at both ends, on screen only.
    #[test]
    fn crossing_sections_draw_each_others_line_and_name_and_a_sheet_plots_neither() -> T<()> {
        let _g = crate::refpane::tests::lock();
        let (mut s, plan, a, b) = crate::refpane::tests::project()?;
        let id = |r: serde_json::Value| r["viewId"].as_u64().map(Id).ok_or("no view");
        let up = id(s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan.0, "floorToFloorMm": 3000, "name": "Upper" }))?)?;
        let cut = json!({ "name": "C-C", "hostViewId": up.0, "cutFrom": {"x": 3000, "y": -500}, "cutTo": {"x": 3000, "y": 1500} });
        let c = id(s.execute("newsectionline", &cut)?)?;
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        s.execute("line", &json!({ "points": [[1000, 0], [1000, 2500]] }))?;

        // (the crossing's x, the furthest any of its prims reaches past it along +x and -x)
        let drawn = |s: &Session, inside: Id, of: Id| -> T<Option<(f64, f64, f64)>> {
            let l = lamb_overlay(s.doc()?, &Space::Block(view_block_name(inside)), &Options::default());
            let mine: Vec<_> = l.prims.iter().filter(|p| p.handle == Handle(of.0)).collect();
            assert!(mine.iter().all(|p| p.color == CUT_LINE_COLOR));
            let lines: Vec<_> = mine.iter().filter(|p| p.kind == Kind::Infinite { ray: false }).collect();
            let [line] = lines.as_slice() else { return Ok(None) };
            let x = l.verts[line.start as usize].x;
            assert_eq!(l.verts[line.start as usize + 1], Vec2::new(0.0, 1.0), "vertical");
            let (mut right, mut left, mut ends) = (0f64, 0f64, [false; 2]);
            for p in mine.iter().filter(|p| p.kind != Kind::Infinite { ray: false }) {
                let buf = if matches!(p.kind, Kind::Tris | Kind::Mask) { &l.tris } else { &l.verts };
                for q in &buf[p.start as usize..(p.start + p.len) as usize] {
                    (right, left) = (right.max(q.x - x), left.max(x - q.x));
                    ends[usize::from(q.y > 1250.0)] = true;
                }
            }
            assert!(inside != a || ends == [true, true], "a symbol at both ends of the drawn wall");
            Ok(Some((x, right, left)))
        };
        let (x, right, left) = drawn(&s, a, c)?.ok_or("C-C not drawn in A-A")?;
        assert!((x - 3000.0).abs() < 1e-6, "{x}");
        assert!(left > crate::annotations::CUT_ARROW_MM && right < 1.0, "C-C runs +Y, so it looks toward -u: {left} {right}");
        let (x, right, left) = drawn(&s, c, a)?.ok_or("A-A not drawn in C-C")?;
        assert!((x - 1500.0).abs() < 1e-6, "{x}");
        assert!(right > crate::annotations::CUT_ARROW_MM && left < 1.0, "A-A looks toward +Y, C-C's +u: {left} {right}");
        assert_eq!((drawn(&s, a, b)?, drawn(&s, b, c)?), (None, None), "parallel, and C-C stops short of B-B");

        let before = std::sync::Arc::new(s.doc()?.clone());
        crate::annotations::annotation_observer(&mut s, &before);
        s.execute("newsheet", &json!({ "name": "S1", "viewIds": [a.0] }))?;
        let plot = cadcraft_render::build_plot(s.doc()?, &Space::Paper("S1".into()), &Options::default());
        assert!(!plot.prims.is_empty() && plot.prims.iter().all(|p| p.color != CUT_LINE_COLOR), "never plotted");
        let note = s.doc()?.block(&crate::schema::annotation_block_name(a)).ok_or("no annotation")?;
        assert!(!note.entities.iter().any(|e| matches!(&e.kind, cadcraft_doc::EntityKind::Text(t) if t.value == "C-C")));
        Ok(())
    }
}
