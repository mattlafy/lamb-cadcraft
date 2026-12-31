//! Virtual corners in files: CADCraft's save form hook (`register_save_form`, LAMB T858).
//!
//! A polyline with corner tags is written to DXF and DWG as it is drawn, with real arcs and cuts, so
//! other programs show the same shape. `corners` is empty there, and `saved_corners` holds what
//! gives the virtual corners back: each tag, its sharp vertex and the segment that replaced it.
//!
//! On reading, each record is tested against the segment it names. The sharp vertices are put in,
//! and where that draws the segment as it was read the corner is virtual again. A corner another
//! program changed keeps its real arc or cut, its record is thrown away, and a note counts it; no
//! other segment is searched for one that would match. Files with sharp vertices and `corners` open
//! as they are.
//!
//! A curved side beside a cut is written as the part of its circle that is left, and runs on to the
//! sharp vertex again on reading. Files saved before LAMB T878 have the whole side's bulge on the
//! shortened side; their corners come back too ([`Sides::Whole`]).

use std::collections::{HashMap, HashSet};

use cadcraft_doc::{AssocSnap, DimAssoc, Drawing, Entity, EntityKind, Handle, LwPolyline};
use cadcraft_geom::{PolyVertex, Vec2};
use cadcraft_io::{SaveForm, SaveFormHook, register_save_form};
use lamb_core::geometry::fillet::{resolve_virtual_corner, resolve_virtual_polyline};
use lamb_core::geometry::polyline::{CornerEntry, arc_from_bulge, virtual_corner_at};
use lamb_core::geometry::tolerance::{TOLERANCE, deg_to_rad};
use lamb_core::geometry::{Point2, Polyline2, VirtualCornerEntry};

use crate::convert::{apply_corners, lw_to_polyline, to_polyline};
use crate::corners::{all_entities, has_width};
use crate::schema::{EXT_KEY, EntityData, SavedCorner, read_entity_data, set_entity_data};

/// Register the hook with CADCraft's reader and writer. Once per process; a second call is an error.
pub(crate) fn register() -> Result<(), &'static str> {
    register_save_form(SaveFormHook { before_write, after_read })
}

/// The note on open for `n` corners that are no longer virtual.
fn changed_note(n: usize) -> String {
    if n == 1 {
        "1 corner was changed by another program and is an ordinary arc or cut now. RESTOREFILLETS makes it adjustable again.".to_owned()
    } else {
        format!("{n} corners were changed by another program and are ordinary arcs or cuts now. RESTOREFILLETS makes them adjustable again.")
    }
}

/// Whether the entity's LAMB slot has `key`, without reading the slot.
fn has_key(e: &Entity, key: &str) -> bool {
    e.common.ext.get(EXT_KEY).is_some_and(|v| v.get(key).is_some())
}

/// The polyline of an entity whose corner tags are drawn: one with no width that LAMB can convert.
fn plain(e: &Entity) -> Option<&LwPolyline> {
    let EntityKind::LwPolyline(pl) = &e.kind else { return None };
    (!has_width(e) && to_polyline(e).is_ok()).then_some(pl)
}

fn near(a: Vec2, b: Point2) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= TOLERANCE.coincidence_mm
}

/// Whether two bulges turn through the same angle.
fn same_bend(a: f64, b: f64) -> bool {
    ((a.atan() - b.atan()) * 4.0).abs() <= deg_to_rad(TOLERANCE.angle_deg)
}

/// The entity vertices of `p`; `last_bulge` is what an open polyline's end vertex carries.
fn entity_vertices(p: &Polyline2, last_bulge: f64) -> Vec<PolyVertex> {
    let points = std::iter::once(p.start).chain(p.segments.iter().map(|s| s.to));
    let bulges = p.segments.iter().map(|s| s.bulge).chain(std::iter::once(last_bulge));
    let n = if p.closed { p.segments.len() } else { p.segments.len() + 1 };
    points.zip(bulges).take(n).map(|(at, bulge)| PolyVertex::with_bulge(Vec2::new(at.x, at.y), bulge)).collect()
}

fn with_vertices(pl: &LwPolyline, vertices: Vec<PolyVertex>) -> LwPolyline {
    LwPolyline { vertices, closed: pl.closed, const_width: pl.const_width, elevation: pl.elevation, plinegen: pl.plinegen }
}

/// Where vertex `corner` of the sharp polyline, or the cut that replaces it, starts in the written
/// one: each cut before it adds a vertex. `cuts`: the cut vertices but vertex 0, ascending; vertex
/// 0's cut comes last in the written polyline and moves nothing.
fn written_index(cuts: &[usize], corner: usize) -> usize {
    corner.saturating_add(cuts.partition_point(|c| *c < corner))
}

fn ascending_cuts(cuts: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut out: Vec<usize> = cuts.filter(|c| *c != 0).collect();
    out.sort_unstable();
    out
}

/// A tagged polyline as it is drawn, and the records that give its sharp form back.
struct DrawnForm {
    polyline: LwPolyline,
    corners: Vec<SavedCorner>,
}

/// `e`'s polyline with its corners rounded and cut; `None` when no tag is on a corner of it, or its
/// tags are not drawn (width, or a polyline LAMB can't convert).
fn drawn_form(e: &Entity, corners: &[CornerEntry]) -> Option<DrawnForm> {
    let pl = plain(e)?;
    let mut poly = lw_to_polyline(pl, &mut Vec::new())?;
    apply_corners(&mut poly, corners);
    let mut seen = HashSet::new();
    let tags: Vec<CornerEntry> =
        corners.iter().filter(|c| virtual_corner_at(&poly, c.corner_index) == Some(c.entry) && seen.insert(c.corner_index)).copied().collect();
    let cut: HashSet<usize> =
        tags.iter().filter(|c| resolve_virtual_corner(&poly, c.corner_index, &c.entry).is_some()).map(|c| c.corner_index).collect();
    let last_bulge = pl.vertices.last().map_or(0.0, |v| v.bulge);
    let vertices = entity_vertices(&resolve_virtual_polyline(&poly), last_bulge);
    // With nothing cut the vertices stay as they are; `poly` has them all but one that repeats the
    // first, and such a polyline is left alone.
    if tags.is_empty() || (cut.is_empty() && vertices.len() != pl.vertices.len()) {
        return None;
    }
    let cuts = ascending_cuts(cut.iter().copied());
    let record = |c: &CornerEntry| {
        let i = c.corner_index;
        let at = if i == 0 { poly.start } else { poly.segments.get(i - 1)?.to };
        let first = if i == 0 { vertices.len().saturating_sub(1) } else { written_index(&cuts, i) };
        Some(SavedCorner { corner: *c, at, segment: cut.contains(&i).then_some(first) })
    };
    let corners = tags.iter().filter_map(record).collect();
    Some(DrawnForm { polyline: with_vertices(pl, vertices), corners })
}

/// A polyline as read, with the corners that are still as they were written virtual again.
struct SharpForm {
    polyline: LwPolyline,
    corners: Vec<CornerEntry>,
    /// The arcs and cuts whose record no longer fits.
    lost: usize,
}

/// A record in its place on the polyline as read.
struct Held {
    entry: VirtualCornerEntry,
    at: Point2,
    /// The vertex the cut starts at, or the sharp vertex itself.
    first: usize,
    cut: bool,
}

/// What the bulge of a side beside a cut is in the file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sides {
    /// That of the side as drawn, cut back.
    Drawn,
    /// That of the whole side, up to the sharp vertices: files saved before LAMB T878.
    Whole,
}

/// `pl` with every record of `saved` that draws its segment again exactly put back as a sharp vertex.
fn sharp_form(pl: &LwPolyline, saved: &[SavedCorner]) -> SharpForm {
    let form = sharp_form_with(pl, saved, Sides::Drawn);
    if form.lost == 0 {
        return form;
    }
    let older = sharp_form_with(pl, saved, Sides::Whole);
    if older.lost < form.lost { older } else { form }
}

fn sharp_form_with(pl: &LwPolyline, saved: &[SavedCorner], sides: Sides) -> SharpForm {
    let cuts = saved.iter().filter(|s| s.segment.is_some()).count();
    let mut held = placed(pl, saved);
    while !held.is_empty() {
        let Some((polyline, poly, corners)) = rebuilt(pl, &held, sides) else { break };
        let fits: Vec<bool> = held.iter().zip(&corners).map(|(h, c)| given_back(pl, &poly, h, c)).collect();
        if fits.iter().all(|f| *f) {
            if !same_shape(pl, &resolve_virtual_polyline(&poly), sides) {
                break;
            }
            let kept = held.iter().filter(|h| h.cut).count();
            return SharpForm { polyline, corners, lost: cuts.saturating_sub(kept) };
        }
        // A corner beside a dropped one is tested again: its side now ends elsewhere.
        let mut fits = fits.into_iter();
        held.retain(|_| fits.next().unwrap_or(false));
    }
    SharpForm { polyline: pl.clone(), corners: Vec::new(), lost: cuts }
}

/// The records whose segment or vertex `pl` has, each on vertices of its own.
fn placed(pl: &LwPolyline, saved: &[SavedCorner]) -> Vec<Held> {
    let n = pl.vertices.len();
    let segments = if pl.closed { n } else { n.saturating_sub(1) };
    let cuts = ascending_cuts(saved.iter().filter(|s| s.segment.is_some()).map(|s| s.corner.corner_index));
    let mut taken = HashSet::new();
    let mut held = Vec::new();
    for s in saved {
        let cut = s.segment.is_some();
        let first = s.segment.unwrap_or_else(|| written_index(&cuts, s.corner.corner_index));
        // The first segment is never a cut: vertex 0's own is the last.
        let there = if cut { (1..segments).contains(&first) } else { first < n };
        if !there {
            continue;
        }
        let last = if !cut {
            first
        } else if first + 1 == n {
            0
        } else {
            first + 1
        };
        if taken.contains(&first) || taken.contains(&last) {
            continue;
        }
        taken.extend([first, last]);
        held.push(Held { entry: s.corner.entry, at: s.at, first, cut });
    }
    held
}

/// The sharp vertex of `h`, leaving as the vertex `out` at its cut's far end does.
fn sharp(h: &Held, out: &PolyVertex) -> PolyVertex {
    PolyVertex { p: Vec2::new(h.at.x, h.at.y), ..*out }
}

/// The bulge of the arc `a` -> `b` once it runs on along its circle to `from` and `to`, each less than
/// half a turn away.
fn run_on(a: Vec2, b: Vec2, bulge: f64, from: Vec2, to: Vec2) -> f64 {
    let point = |v: Vec2| Point2 { x: v.x, y: v.y };
    let Some(arc) = arc_from_bulge(point(a), point(b), bulge) else { return bulge };
    let centre = Vec2::new(arc.center.x, arc.center.y);
    let turn = |p: Vec2, q: Vec2| {
        let (p, q) = (p - centre, q - centre);
        (p.x * q.y - p.y * q.x).atan2(p.x * q.x + p.y * q.y)
    };
    (bulge.atan() + (turn(from, a) + turn(b, to)) / 4.0).tan()
}

/// Gives the sides of the rebuilt `vertices` that end elsewhere than in `pl` the bulge that keeps
/// them on their circle. `leaves`: the vertex of `pl` each one's side starts at.
fn run_sides_on(pl: &LwPolyline, vertices: &mut [PolyVertex], leaves: &[usize]) {
    let points: Vec<Vec2> = vertices.iter().map(|v| v.p).collect();
    let wrap = if pl.closed { points.first() } else { None };
    let ends = points.iter().skip(1).chain(wrap);
    for ((v, to), leave) in vertices.iter_mut().zip(ends).zip(leaves) {
        let Some(a) = pl.vertices.get(*leave) else { continue };
        let Some(b) = pl.vertices.get(leave + 1).or_else(|| pl.vertices.first()) else { continue };
        if v.p != a.p || *to != b.p {
            v.bulge = run_on(a.p, b.p, a.bulge, v.p, *to);
        }
    }
}

/// `pl` with the sharp vertex of each held cut in place of its segment: as an entity, and tagged;
/// and each record's tag there, in the order of `held`.
fn rebuilt(pl: &LwPolyline, held: &[Held], sides: Sides) -> Option<(LwPolyline, Polyline2, Vec<CornerEntry>)> {
    let n = pl.vertices.len();
    let starts: HashMap<usize, &Held> = held.iter().map(|h| (h.first, h)).collect();
    // The cut that ends at vertex 0, which its sharp vertex replaces.
    let wrap = held.iter().find(|h| h.cut && h.first + 1 == n);
    let mut index: HashMap<usize, usize> = wrap.iter().map(|h| (h.first, 0)).collect();
    let mut vertices = Vec::with_capacity(n);
    let mut leaves = Vec::with_capacity(n);
    let mut i = 0;
    while let Some(v) = pl.vertices.get(i) {
        match starts.get(&i) {
            Some(h) if h.cut && i + 1 == n => {}
            Some(h) if h.cut => {
                index.insert(i, vertices.len());
                i += 1;
                leaves.push(i);
                vertices.push(sharp(h, pl.vertices.get(i)?));
            }
            Some(_) => {
                index.insert(i, vertices.len());
                leaves.push(i);
                vertices.push(*v);
            }
            None => {
                leaves.push(i);
                vertices.push(if i == 0 { wrap.map_or(*v, |h| sharp(h, v)) } else { *v });
            }
        }
        i += 1;
    }
    if sides == Sides::Drawn {
        run_sides_on(pl, &mut vertices, &leaves);
    }
    let polyline = with_vertices(pl, vertices);
    let mut poly = lw_to_polyline(&polyline, &mut Vec::new())?;
    // A closed polyline whose ends meet loses a vertex in LAMB, and the tags would count wrong.
    let open_end = usize::from(!poly.closed);
    if poly.segments.len() + open_end != polyline.vertices.len() {
        return None;
    }
    let corners: Vec<CornerEntry> =
        held.iter().map(|h| Some(CornerEntry { corner_index: *index.get(&h.first)?, entry: h.entry })).collect::<Option<_>>()?;
    apply_corners(&mut poly, &corners);
    Some((polyline, poly, corners))
}

/// Whether tag `c` of the rebuilt `poly` draws what `pl` has at `h`: the same cut, or for a tag the
/// geometry didn't admit the same vertex, still not admitting it.
fn given_back(pl: &LwPolyline, poly: &Polyline2, h: &Held, c: &CornerEntry) -> bool {
    let resolved = resolve_virtual_corner(poly, c.corner_index, &c.entry);
    let Some(a) = pl.vertices.get(h.first) else { return false };
    if !h.cut {
        return resolved.is_none() && near(a.p, h.at);
    }
    let end = pl.vertices.get(h.first + 1).or_else(|| pl.vertices.first());
    match (resolved, end) {
        (Some(r), Some(b)) => near(a.p, r.trim_p0) && near(b.p, r.trim_p2) && same_bend(a.bulge, r.bulge),
        _ => false,
    }
}

/// Whether `drawn` is `pl`, vertex by vertex. An older file's sides bend as the whole ones do, so
/// there only the vertices are compared; the bends of the cuts are [`given_back`]'s to test.
fn same_shape(pl: &LwPolyline, drawn: &Polyline2, sides: Sides) -> bool {
    let last_bulge = pl.vertices.last().map_or(0.0, |v| v.bulge);
    let drawn = entity_vertices(drawn, last_bulge);
    drawn.len() == pl.vertices.len()
        && drawn
            .iter()
            .zip(&pl.vertices)
            .all(|(a, b)| near(b.p, Point2 { x: a.p.x, y: a.p.y }) && (sides == Sides::Whole || same_bend(a.bulge, b.bulge)))
}

/// The hook's first half: the drawing with every tagged polyline as it is drawn.
fn before_write(d: &Drawing) -> Option<SaveForm> {
    let mut forms: Vec<(Handle, EntityData, LwPolyline)> = Vec::new();
    for e in all_entities(d).filter(|e| has_key(e, "corners")) {
        let Ok(mut data) = read_entity_data(&e.common) else { continue };
        let Some(form) = drawn_form(e, &data.corners) else { continue };
        data.corners.clear();
        data.saved_corners = form.corners;
        forms.push((e.handle, data, form.polyline));
    }
    if forms.is_empty() {
        return None;
    }
    let mut drawing = d.clone();
    let mut rewritten = HashSet::new();
    for (h, data, polyline) in forms {
        let cut = data.saved_corners.iter().any(|c| c.segment.is_some());
        let mut written = false;
        let _ = drawing.modify_entity(h, |e| {
            written = set_entity_data(&mut e.common, &data).is_ok();
            if written {
                e.kind = EntityKind::LwPolyline(polyline);
            }
        });
        if written && cut {
            rewritten.insert(h);
        }
    }
    Some(SaveForm { drawing, rewritten })
}

/// The hook's second half: virtual corners again where the drawing read still has their shape.
fn after_read(d: &mut Drawing) {
    let saved: Vec<Handle> = all_entities(d).filter(|e| has_key(e, "savedCorners")).map(|e| e.handle).collect();
    let mut lost = 0;
    // The polylines that lost a corner, and whether each is closed.
    let mut changed: HashMap<Handle, bool> = HashMap::new();
    for h in saved {
        let Some((data, form)) = d.entity(h).and_then(|e| restored(e)) else { continue };
        if form.lost > 0 {
            lost += form.lost;
            changed.insert(h, form.polyline.as_ref().is_none_or(|p| p.closed));
        }
        let _ = d.modify_entity(h, |e| {
            if set_entity_data(&mut e.common, &data).is_ok()
                && let Some(p) = form.polyline
            {
                e.kind = EntityKind::LwPolyline(p);
            }
        });
    }
    if lost > 0 {
        drop_links(d, &changed);
        d.read_notes.push(changed_note(lost));
    }
}

/// What reading gives an entity with saved corners.
struct Restored {
    /// Its new geometry; `None` leaves it as read.
    polyline: Option<LwPolyline>,
    lost: usize,
}

/// `e`'s data without the saved corners, and what they give back. `None` when its slot can't be read.
fn restored(e: &Entity) -> Option<(EntityData, Restored)> {
    let mut data = read_entity_data(&e.common).ok()?;
    let saved = std::mem::take(&mut data.saved_corners);
    // Tags beside the records were put on the polyline as it is now, so its vertices stay.
    let Some(pl) = plain(e).filter(|_| data.corners.is_empty()) else {
        let lost = saved.iter().filter(|s| s.segment.is_some()).count();
        return Some((data, Restored { polyline: None, lost }));
    };
    let form = sharp_form(pl, &saved);
    data.corners = form.corners;
    Some((data, Restored { polyline: Some(form.polyline), lost: form.lost }))
}

/// Drops the dimension links that name a vertex or segment of a `changed` polyline (with whether it
/// is closed): they count those of the sharp one it no longer is. An open one keeps its two ends.
fn drop_links(d: &mut Drawing, changed: &HashMap<Handle, bool>) {
    let stale = |a: &DimAssoc| {
        changed.get(&a.handle).is_some_and(|closed| match &a.snap {
            AssocSnap::Vertex { .. } | AssocSnap::SegmentCenter { .. } | AssocSnap::OnSegment { .. } => true,
            AssocSnap::Start | AssocSnap::End => *closed,
            _ => false,
        })
    };
    let dims: Vec<Handle> =
        all_entities(d).filter(|e| matches!(&e.kind, EntityKind::Dimension(dm) if dm.assoc.iter().any(stale))).map(|e| e.handle).collect();
    for h in dims {
        let _ = d.modify_entity(h, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.assoc.retain(|a| !stale(a));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    //! Through CADCraft's writer and reader. The hooks are process-global: every test calls
    //! [`crate::commands::install_app`] first, which registers once. "Another program" is an edit of
    //! the DXF text.
    use std::f64::consts::PI;
    use std::fmt::Write;

    use cadcraft_doc::{Common, Space};
    use cadcraft_engine::Session;
    use cadcraft_io::{read, read_dxf, write, write_dxf};
    use serde_json::{Value, json};

    use super::*;
    use crate::rounding::rounded;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type Res<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    fn fillet(corner_index: usize, radius: f64) -> CornerEntry {
        CornerEntry { corner_index, entry: VirtualCornerEntry::Fillet { radius } }
    }

    fn chamfer(corner_index: usize, distance1: f64, distance2: f64) -> CornerEntry {
        CornerEntry { corner_index, entry: VirtualCornerEntry::Chamfer { distance1, distance2 } }
    }

    fn vertex(x: f64, y: f64, bulge: f64) -> PolyVertex {
        PolyVertex::with_bulge(Vec2::new(x, y), bulge)
    }

    /// A model space polyline of `(x, y, bulge)` vertices with `corners`.
    fn drawing(vertices: &[(f64, f64, f64)], closed: bool, corners: &[CornerEntry]) -> Res<(Drawing, Handle)> {
        crate::commands::install_app()?;
        let mut d = Drawing::new_metric();
        let mut common = Common::default();
        set_entity_data(&mut common, &EntityData { corners: corners.to_vec(), ..EntityData::default() })?;
        let vertices = vertices.iter().map(|&(x, y, b)| vertex(x, y, b)).collect();
        let kind = EntityKind::LwPolyline(LwPolyline { vertices, closed, const_width: 0.0, elevation: 0.0, plinegen: false });
        let h = d.add(&Space::Model, common, kind)?;
        Ok((d, h))
    }

    /// A 4000 x 3000 rectangle with a different fillet on each corner.
    fn filleted_rectangle() -> Res<(Drawing, Handle)> {
        let corners = [fillet(1, 300.0), fillet(2, 400.0), fillet(3, 200.0), fillet(0, 100.0)];
        drawing(&[(0.0, 0.0, 0.0), (4000.0, 0.0, 0.0), (4000.0, 3000.0, 0.0), (0.0, 3000.0, 0.0)], true, &corners)
    }

    /// The bulge of a quarter turn to the left.
    fn quarter() -> f64 {
        (PI / 8.0).tan()
    }

    fn entity(d: &Drawing, h: Handle) -> Res<&Entity> {
        Ok(d.entity(h).ok_or("no entity")?)
    }

    fn data(d: &Drawing, h: Handle) -> Res<EntityData> {
        Ok(read_entity_data(&entity(d, h)?.common)?)
    }

    fn vertices_of(kind: &EntityKind) -> Res<Vec<PolyVertex>> {
        match kind {
            EntityKind::LwPolyline(p) => Ok(p.vertices.clone()),
            k => Err(format!("a {}", k.type_name()).into()),
        }
    }

    /// The vertices LAMB draws `h` with.
    fn drawn(d: &Drawing, h: Handle) -> Res<Vec<PolyVertex>> {
        let e = entity(d, h)?;
        rounded(e).map_or_else(|| vertices_of(&e.kind), |(kind, _)| vertices_of(&kind))
    }

    fn assert_same(a: &[PolyVertex], b: &[PolyVertex]) {
        let same = |(a, b): (&PolyVertex, &PolyVertex)| a.p.near(b.p, 1e-6) && (a.bulge - b.bulge).abs() < 1e-9;
        assert!(a.len() == b.len() && a.iter().zip(b).all(same), "{a:?}\n{b:?}");
    }

    /// The DXF's groups, and where the record of the polyline with saved corners is among them.
    fn saved_polyline(dxf: &str) -> Res<(Vec<(i32, String)>, std::ops::Range<usize>)> {
        let lines: Vec<&str> = dxf.lines().collect();
        let mut groups = Vec::new();
        for pair in lines.as_chunks::<2>().0 {
            groups.push((pair[0].trim().parse::<i32>()?, pair[1].to_owned()));
        }
        let starts: Vec<usize> = groups.iter().enumerate().filter(|(_, g)| g.0 == 0).map(|(i, _)| i).collect();
        let record = starts
            .windows(2)
            .map(|w| w[0]..w[1])
            .find(|r| groups[r.start].1 == "LWPOLYLINE" && groups[r.clone()].iter().any(|g| g.0 == 1000 && g.1.contains("savedCorners")))
            .ok_or("no polyline with saved corners")?;
        Ok((groups, record))
    }

    /// The vertices the DXF holds for that polyline.
    fn written(dxf: &str) -> Res<Vec<PolyVertex>> {
        let (groups, record) = saved_polyline(dxf)?;
        let mut out: Vec<PolyVertex> = Vec::new();
        for (code, value) in &groups[record] {
            match code {
                10 => out.push(vertex(value.trim().parse()?, 0.0, 0.0)),
                20 => out.last_mut().ok_or("20 before 10")?.p.y = value.trim().parse()?,
                42 => out.last_mut().ok_or("42 before 10")?.bulge = value.trim().parse()?,
                _ => {}
            }
        }
        Ok(out)
    }

    /// The DXF after another program changed that polyline's vertices, and those vertices.
    fn changed_elsewhere(dxf: &str, edit: impl FnOnce(&mut Vec<PolyVertex>)) -> Res<(String, Vec<PolyVertex>)> {
        let mut vertices = written(dxf)?;
        edit(&mut vertices);
        let (groups, record) = saved_polyline(dxf)?;
        let mut out = String::new();
        let mut placed = false;
        for (i, (code, value)) in groups.iter().enumerate() {
            if record.contains(&i) && matches!(code, 10 | 20 | 42) {
                if !placed {
                    for v in &vertices {
                        writeln!(out, "10\n{}\n20\n{}\n42\n{}", v.p.x, v.p.y, v.bulge)?;
                    }
                    placed = true;
                }
            } else if record.contains(&i) && *code == 90 {
                writeln!(out, "90\n{}", vertices.len())?;
            } else {
                writeln!(out, "{code}\n{value}")?;
            }
        }
        Ok((out, vertices))
    }

    /// Writes and reads `d`, whose polyline `h` comes back as it was; its records in the file, by
    /// the segment each names.
    fn comes_back(d: &Drawing, h: Handle) -> Res<Vec<Option<usize>>> {
        let before = entity(d, h)?.clone();
        let dxf = write_dxf(d);
        assert_eq!(*entity(d, h)?, before, "a save changes nothing in the open drawing");
        assert_same(&written(&dxf)?, &drawn(d, h)?);
        let back = read_dxf(dxf.as_bytes())?;
        let sharp = vertices_of(&before.kind)?;
        if sharp.iter().all(|v| v.bulge == 0.0) {
            assert_eq!(entity(&back, h)?.kind, before.kind);
        } else {
            // A curved side's bulge is worked out from its circle again.
            assert_same(&vertices_of(&entity(&back, h)?.kind)?, &sharp);
        }
        assert_eq!(data(&back, h)?, read_entity_data(&before.common)?);
        assert!(back.read_notes.is_empty(), "{:?}", back.read_notes);
        let form = drawn_form(&before, &read_entity_data(&before.common)?.corners).ok_or("nothing to write")?;
        Ok(form.corners.iter().map(|c| c.segment).collect())
    }

    #[test]
    fn four_fillets_are_arcs_in_the_file_and_virtual_again_on_reading() -> R {
        let (d, h) = filleted_rectangle()?;
        assert_eq!(comes_back(&d, h)?, [Some(1), Some(3), Some(5), Some(7)]);
        let q = quarter();
        let want = [
            vertex(100.0, 0.0, 0.0),
            vertex(3700.0, 0.0, q),
            vertex(4000.0, 300.0, 0.0),
            vertex(4000.0, 2600.0, q),
            vertex(3600.0, 3000.0, 0.0),
            vertex(200.0, 3000.0, q),
            vertex(0.0, 2800.0, 0.0),
            vertex(0.0, 100.0, q),
        ];
        assert_same(&written(&write_dxf(&d))?, &want);
        Ok(())
    }

    #[test]
    fn a_chamfer_an_open_polyline_the_wrap_corner_and_a_curved_side_come_back() -> R {
        let (d, h) = drawing(&[(0.0, 0.0, 0.0), (1000.0, 0.0, 0.0), (1000.0, 800.0, 0.0)], false, &[chamfer(1, 100.0, 250.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(1)]);
        let want = [vertex(0.0, 0.0, 0.0), vertex(900.0, 0.0, 0.0), vertex(1000.0, 250.0, 0.0), vertex(1000.0, 800.0, 0.0)];
        assert_same(&written(&write_dxf(&d))?, &want);

        let square = [(0.0, 0.0, 0.0), (1000.0, 0.0, 0.0), (1000.0, 1000.0, 0.0), (0.0, 1000.0, 0.0)];
        let (d, h) = drawing(&square, true, &[fillet(0, 100.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(4)]);

        let (d, h) = curved_side()?;
        assert_eq!(comes_back(&d, h)?, [Some(1)]);
        Ok(())
    }

    /// An arc that bulges down to (500, -250) and meets a vertical line at an acute angle.
    fn curved_side() -> Res<(Drawing, Handle)> {
        drawing(&[(0.0, 0.0, 0.5), (1000.0, 0.0, 0.0), (1000.0, -1000.0, 0.0)], false, &[fillet(1, 50.0)])
    }

    #[test]
    fn a_curved_side_is_written_on_its_own_circle() -> R {
        let (d, h) = curved_side()?;
        let file = written(&write_dxf(&d))?;
        let point = |v: &PolyVertex| Point2 { x: v.p.x, y: v.p.y };
        // Chord 1000, bulge 1/2: radius 1000 * 1.25 / 2, centre 1000 * 0.75 / 2 above the chord.
        let arc = arc_from_bulge(point(&file[0]), point(&file[1]), file[0].bulge).ok_or("the side is straight")?;
        assert!((arc.radius - 625.0).abs() < 1e-6 && near(Vec2::new(500.0, 375.0), arc.center), "{arc:?}");
        assert_same(&file, &drawn(&d, h)?);
        Ok(())
    }

    #[test]
    fn a_file_with_the_whole_bulge_on_a_shortened_side_comes_back() -> R {
        // What LAMB wrote before T878.
        let (d, h) = curved_side()?;
        let (dxf, _) = changed_elsewhere(&write_dxf(&d), |v| v[0].bulge = 0.5)?;
        let back = read_dxf(dxf.as_bytes())?;
        assert!(back.read_notes.is_empty(), "{:?}", back.read_notes);
        assert_eq!(entity(&back, h)?.kind, entity(&d, h)?.kind);
        assert_eq!(data(&back, h)?.corners, [fillet(1, 50.0)]);
        Ok(())
    }

    #[test]
    fn a_curved_side_between_two_fillets_comes_back_and_keeps_one_when_the_other_changed() -> R {
        // A quarter of the circle of radius 50 about the origin, clockwise, between two lines.
        let shape = [(-150.0, 0.0, 0.0), (-50.0, 0.0, -quarter()), (0.0, 50.0, 0.0), (0.0, 150.0, 0.0)];
        let (d, h) = drawing(&shape, false, &[fillet(1, 10.0), fillet(2, 10.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(1), Some(3)]);
        let (dxf, vertices) = changed_elsewhere(&write_dxf(&d), |v| v[3].bulge = 0.1)?;
        let back = read_dxf(dxf.as_bytes())?;
        assert_eq!(data(&back, h)?.corners, [fillet(1, 10.0)]);
        assert_eq!(back.read_notes, [changed_note(1)]);
        assert_same(&drawn(&back, h)?, &vertices);
        Ok(())
    }

    #[test]
    fn a_polyline_facing_down_is_written_where_it_is_drawn_and_comes_back() -> R {
        let (mut d, h) = filleted_rectangle()?;
        let up = drawn(&d, h)?;
        d.modify_entity(h, |e| e.common.extrusion.z = -1.0)?;
        assert_same(&drawn(&d, h)?, &up);
        assert_eq!(comes_back(&d, h)?, [Some(1), Some(3), Some(5), Some(7)]);
        Ok(())
    }

    #[test]
    fn a_tag_that_does_not_fit_keeps_its_vertex_in_the_file() -> R {
        let shape = [(0.0, 0.0, 0.0), (1000.0, 0.0, 0.0), (1000.0, 800.0, 0.0), (0.0, 800.0, 0.0)];
        let (d, h) = drawing(&shape, true, &[fillet(1, 100.0), fillet(2, 5000.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(1), None]);
        assert!(written(&write_dxf(&d))?.iter().any(|v| v.p.near(Vec2::new(1000.0, 800.0), 1e-9)));
        let (d, h) = drawing(&shape, true, &[fillet(2, 5000.0)])?;
        assert_eq!(comes_back(&d, h)?, [None]);
        Ok(())
    }

    #[test]
    fn two_fillets_that_meet_come_back() -> R {
        let shape = [(0.0, 0.0, 0.0), (1000.0, 0.0, 0.0), (1000.0, 3000.0, 0.0), (0.0, 3000.0, 0.0)];
        let (d, h) = drawing(&shape, true, &[fillet(0, 500.0), fillet(1, 500.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(5), Some(1)]);
        Ok(())
    }

    #[test]
    fn only_the_virtual_corner_becomes_virtual_not_a_real_arc_like_it() -> R {
        let shape = [(0.0, 0.0, 0.0), (900.0, 0.0, quarter()), (1000.0, 100.0, 0.0), (1000.0, 1000.0, 0.0), (0.0, 1000.0, 0.0)];
        let (d, h) = drawing(&shape, false, &[fillet(3, 100.0)])?;
        assert_eq!(comes_back(&d, h)?, [Some(3)]);
        Ok(())
    }

    #[test]
    fn a_polyline_with_width_or_no_tags_is_written_as_stored() -> R {
        let (mut d, h) = filleted_rectangle()?;
        d.modify_entity(h, |e| {
            if let EntityKind::LwPolyline(p) = &mut e.kind {
                p.const_width = 20.0;
            }
        })?;
        assert!(before_write(&d).is_none());
        let back = read_dxf(write_dxf(&d).as_bytes())?;
        assert_eq!((&entity(&back, h)?.kind, data(&back, h)?), (&entity(&d, h)?.kind, data(&d, h)?));
        let (d, _) = drawing(&[(0.0, 0.0, 0.0), (1000.0, 0.0, 0.0), (1000.0, 800.0, 0.0)], false, &[])?;
        assert!(before_write(&d).is_none());
        Ok(())
    }

    fn handle(r: &Value) -> Res<Handle> {
        Ok(r["handle"].as_str().and_then(Handle::parse_hex).ok_or("no handle")?)
    }

    /// The rectangle drawn by command, with a 300 fillet on its corner at (4000, 0).
    fn one_fillet(s: &mut Session) -> Res<Handle> {
        let shape = json!({"vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true});
        let h = handle(&s.execute("pline", &shape)?)?;
        s.execute("fillet", &json!({"h1": h.hex(), "p1": [2000, 0], "h2": h.hex(), "p2": [4000, 1500], "radius": 300}))?;
        assert_eq!(data(s.doc()?, h)?.corners, [fillet(1, 300.0)]);
        Ok(h)
    }

    fn session() -> Res<Session> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        Ok(s)
    }

    #[test]
    fn a_polyline_in_a_view_comes_back() -> R {
        let mut s = session()?;
        let view = s.execute("newplan", &json!({"name": "P"}))?["viewId"].clone();
        s.execute("editview", &json!({ "viewId": view }))?;
        let h = one_fillet(&mut s)?;
        let d = s.doc()?;
        assert!(matches!(d.space_of(h), Some(Space::Block(_))));
        assert_eq!(comes_back(d, h)?, [Some(1)]);
        Ok(())
    }

    #[test]
    fn four_fillets_come_back_from_a_dwg() -> R {
        cadcraft_io::dwg_worker::allow_in_process();
        let (d, h) = filleted_rectangle()?;
        let back = read(&write(&d, "t.dwg")?, "t.dwg")?;
        let e = back.model.iter().find(|e| matches!(e.kind, EntityKind::LwPolyline(_))).ok_or("no polyline")?;
        assert_eq!(e.kind, entity(&d, h)?.kind);
        assert_eq!(read_entity_data(&e.common)?, data(&d, h)?);
        Ok(())
    }

    /// Reads the rectangle after `edit`: it is drawn exactly as the file has it, only `kept` are
    /// virtual, and the note counts the `lost` ones.
    fn check_changed(what: &str, edit: impl FnOnce(&mut Vec<PolyVertex>), kept: &[CornerEntry], lost: usize) -> R {
        let (d, h) = filleted_rectangle()?;
        let (dxf, vertices) = changed_elsewhere(&write_dxf(&d), edit)?;
        let back = read_dxf(dxf.as_bytes())?;
        assert_same(&drawn(&back, h)?, &vertices);
        let data = data(&back, h)?;
        assert_eq!(data.corners, kept, "{what}");
        assert!(data.saved_corners.is_empty(), "{what}");
        assert_eq!(back.read_notes, [changed_note(lost)], "{what}");
        Ok(())
    }

    #[test]
    fn a_corner_changed_elsewhere_keeps_its_arc_and_the_others_are_virtual() -> R {
        // The end of the first arc, along the side: vertices 3 and 4 are the sharp corners after it.
        let after_first = [fillet(3, 400.0), fillet(4, 200.0), fillet(0, 100.0)];
        check_changed("moved along the side", |v| v[2].p.y += 50.0, &after_first, 1)?;
        check_changed("arc flattened", |v| v[1].bulge = 0.2, &after_first, 1)?;
        // Off the side's line, which then is no tangent of the next arc either.
        check_changed("moved off the side", |v| v[2].p.x += 50.0, &[fillet(5, 200.0), fillet(0, 100.0)], 2)?;
        check_changed("vertex inserted", |v| v.insert(5, vertex(2000.0, 3000.0, 0.0)), &[fillet(1, 300.0), fillet(2, 400.0)], 2)
    }

    #[test]
    fn a_polyline_moved_or_reversed_elsewhere_keeps_only_arcs() -> R {
        check_changed("moved", |v| v.iter_mut().for_each(|v| v.p.x += 1000.0), &[], 4)?;
        let reverse = |v: &mut Vec<PolyVertex>| {
            let n = v.len();
            *v = (0..n).map(|i| vertex(v[n - 1 - i].p.x, v[n - 1 - i].p.y, -v[(2 * n - 2 - i) % n].bulge)).collect();
        };
        check_changed("reversed", reverse, &[], 4)
    }

    #[test]
    fn the_note_counts_corners() {
        assert!(changed_note(1).starts_with("1 corner was changed by another program and is an ordinary arc or cut now."));
        assert!(changed_note(3).starts_with("3 corners were changed by another program and are ordinary arcs or cuts now."));
    }

    #[test]
    fn a_file_with_sharp_vertices_opens_as_before() -> R {
        crate::commands::install_app()?;
        // Saved by LAMB before the hook, on a plan: `corners` and sharp vertices.
        let d = read_dxf(include_bytes!("../tests/data/sharp-corners.dxf"))?;
        assert!(d.read_notes.is_empty(), "{:?}", d.read_notes);
        let (closed, open) = (Handle(0x102), Handle(0x103));
        let sharp = [vertex(0.0, 0.0, 0.0), vertex(4000.0, 0.0, 0.0), vertex(4000.0, 3000.0, 0.0), vertex(0.0, 3000.0, 0.0)];
        assert_eq!(vertices_of(&entity(&d, closed)?.kind)?, sharp);
        assert_eq!(data(&d, closed)?.corners, [fillet(1, 300.0), fillet(2, 400.0), chamfer(3, 200.0, 500.0), fillet(0, 100.0)]);
        assert_eq!(vertices_of(&entity(&d, open)?.kind)?.len(), 3);
        assert_eq!(data(&d, open)?.corners, [fillet(1, 250.0)]);
        Ok(())
    }

    /// The rectangle with one fillet, and a dimension of its right side linked to vertices 1 and 2.
    fn dimensioned() -> Res<(Drawing, Handle, Handle, Vec<DimAssoc>)> {
        let mut s = session()?;
        let h = one_fillet(&mut s)?;
        let dim = handle(&s.execute("dimaligned", &json!({"p1": [4000, 0], "p2": [4000, 3000], "at": [4500, 1500]}))?)?;
        let link = |point: &str, index| DimAssoc { point: point.into(), handle: h, snap: AssocSnap::Vertex { index } };
        let links = vec![link("p13", 1), link("p14", 2)];
        let mut d = s.doc()?.clone();
        d.modify_entity(dim, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.assoc.clone_from(&links);
            }
        })?;
        Ok((d, h, dim, links))
    }

    fn links_of(d: &Drawing, dim: Handle) -> Res<Vec<DimAssoc>> {
        match &entity(d, dim)?.kind {
            EntityKind::Dimension(dm) => Ok(dm.assoc.clone()),
            _ => Err("not a dimension".into()),
        }
    }

    #[test]
    fn a_dimension_on_a_filleted_polyline_has_no_standard_reference_and_stays_linked() -> R {
        let (mut d, h, dim, links) = dimensioned()?;
        let dxf = write_dxf(&d);
        assert!(!dxf.contains("AcDbOsnapPointRef"));
        assert_eq!(links_of(&read_dxf(dxf.as_bytes())?, dim)?, links);
        // The same polyline without its fillet is written as stored, so the references are.
        let mut cleared = Ok(());
        d.modify_entity(h, |e| cleared = set_entity_data(&mut e.common, &EntityData::default()))?;
        cleared?;
        assert!(write_dxf(&d).contains("AcDbOsnapPointRef"));
        Ok(())
    }

    #[test]
    fn a_dimension_is_unlinked_from_a_polyline_that_lost_a_corner() -> R {
        let (d, _, dim, _) = dimensioned()?;
        let (dxf, _) = changed_elsewhere(&write_dxf(&d), |v| v[2].p.y += 50.0)?;
        let back = read_dxf(dxf.as_bytes())?;
        assert_eq!(back.read_notes, [changed_note(1)]);
        assert!(links_of(&back, dim)?.is_empty());
        Ok(())
    }
}
