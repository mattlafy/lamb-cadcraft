//! Associative hatches: a hatch keeps the handles of the objects each loop was made from
//! (`HatchLoop::sources`) and is filled again when a command changes them. [`update`] runs after
//! every command that changed the drawing, next to the associative dimension pass.
//!
//! - A changed boundary object: the loop is traced again from its objects. A loop of one region,
//!   or an island made only of regions, isn't traced: it takes the region's stored loop that
//!   matches it (by shape, or by its place among the region's loops after a transform), so a hole
//!   stays a hole; an island with no matching loop any more is dropped like an erased one.
//! - An erased island: the loop goes, the hatch fills the area.
//! - An erased outer boundary, or one that no longer closes: the hatch keeps its shape and
//!   stops being associative (with a message).
//! - The hatch moved or reshaped without its boundary: it stops being associative.
//! - A new hatch (COPY, paste, EXPLODE) whose loops aren't where its objects are: it stops being
//!   associative. COPY, MIRROR, ROTATE and SCALE that copy a hatch together with all of its
//!   objects point the copy at the copied objects first ([`remap_sources`]), so it follows them.
//!
//! With HATCHENFORCE on, a hatch never stops being associative this way: a loop whose objects were
//! exploded, cut or joined is linked to what took their place ([`enforce::Pieces`]), and
//! [`super::enforce`] says what happens to a hatch that has nothing to link to.
//!
//! Only hatches whose own objects changed are traced again, so a command costs a scan of the
//! hatches plus the work on the ones it touched.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cadcraft_doc::{Drawing, EntityKind, Handle, Hatch, HatchLoop, Space, ViewportBounds};
use cadcraft_geom::{Bounds2, PolyVertex, Polyline, Vec2, point_in_polygon, region, shoelace};

use super::enforce::{self, Fix, Why};
use super::{closed_loop, gap_tolerance, object_polys};

/// Upper bound on the source objects of one loop that are traced (hostile files).
pub(super) const MAX_SOURCES: usize = 4096;
/// Upper bound on new associative hatches checked against their objects in one command (bulk
/// paste); the ones beyond it stop being associative.
pub(crate) const MAX_NEW_CHECKED: usize = 1000;

/// How a loop came out of its objects.
enum Refill {
    Loop(Vec<PolyVertex>),
    /// Every object of the loop was erased.
    Erased,
    /// The objects no longer enclose an area.
    Open,
}

/// How [`refill`] traces a loop.
#[derive(Clone, Copy, Default)]
struct Trace<'a> {
    /// The command's own transform, which carries the point the loop is found around.
    transform: Option<&'a cadcraft_geom::Mat3>,
    /// The layers whose block parts are left out: those frozen in the active viewport. A hatch
    /// that follows its objects leaves none out, so it follows them the same way in every viewport.
    frozen: &'a [String],
}

/// What a pass over the hatches knows about the command besides the drawings.
#[derive(Clone, Copy, Default)]
struct Pass<'a> {
    scale: Option<&'a crate::assoc::HatchScaleXY>,
    /// The layers frozen in the active viewport ([`crate::Session::viewport_frozen`]).
    frozen: &'a [String],
    /// HATCHENFORCE is on: the space being drawn in ([`enforce`]).
    enforce: Option<&'a Space>,
}

/// What happens to a hatch after a command ([`follow`]).
enum Followed {
    /// Filled again from its objects, still linked.
    Refilled(Hatch),
    /// It no longer follows its boundary.
    Unbound(Why),
}

pub(super) fn changed(before: &Drawing, after: &Drawing, h: Handle) -> bool {
    match (before.entity(h), after.entity(h)) {
        (Some(x), Some(y)) => !Arc::ptr_eq(x, y) && x.kind != y.kind,
        (Some(_), None) => true,
        _ => false,
    }
}

/// A boundary object that is still there (hatches never are boundaries).
pub(super) fn exists(d: &Drawing, h: Handle) -> bool {
    d.entity(h).is_some_and(|e| !matches!(e.kind, EntityKind::Hatch(_)))
}

/// The box around `hs`, without the parts of blocks on the layers `frozen` in the viewport.
fn bounds_of(d: &Drawing, hs: &[Handle], frozen: &[String]) -> Bounds2 {
    let mut view = ViewportBounds::new(frozen);
    hs.iter().filter_map(|h| d.entity(*h)).fold(Bounds2::EMPTY, |b, e| b.union(&view.entity_bounds(d, e)))
}

/// `p` moved from where it sat in `from` to the same place in `to` (per axis, so a move, a
/// scale or a stretch of the objects carries a point inside the loop along).
fn map_point(p: Vec2, from: &Bounds2, to: &Bounds2) -> Vec2 {
    let axis = |v: f64, a0: f64, a1: f64, b0: f64, b1: f64| {
        let w = a1 - a0;
        if w.abs() > 1e-12 && (b1 - b0).is_finite() { b0 + (v - a0) / w * (b1 - b0) } else { v + (b0 - a0) }
    };
    Vec2::new(axis(p.x, from.min.x, from.max.x, to.min.x, to.max.x), axis(p.y, from.min.y, from.max.y, to.min.y, to.max.y))
}

pub(super) fn outline_of(vs: &[PolyVertex], tol: f64) -> Vec<Vec2> {
    Polyline { vertices: vs.to_vec(), closed: true }.tessellate(tol)
}

/// Trace a copied loop before remapping the handles. A circular
/// bulge cannot describe the affine image of a circular arc.
pub(crate) fn retrace_copy(before: &Drawing, after: &Drawing, l: &mut HatchLoop, m: &cadcraft_geom::Mat3) -> bool {
    let Refill::Loop(vertices) = refill(before, after, l, None, false, &mut HashSet::new(), Trace { transform: Some(m), frozen: &[] }) else {
        return false;
    };
    l.vertices = vertices;
    true
}

/// Boundary objects flattened for tracing.
pub(super) struct Curves {
    pub(super) polys: Vec<Vec<Vec2>>,
    /// The object each polyline came from.
    pub(super) owners: Vec<Handle>,
    pieces: Vec<Option<super::arcs::Piece>>,
    /// The tolerance they were flattened with.
    tol: f64,
    /// How close points must be to meet.
    pub(super) snap: f64,
}

impl Curves {
    /// The curves of `hs`, without block parts on the layers `frozen`; `None` when they have no extents.
    pub(super) fn of(d: &Drawing, hs: &[Handle], frozen: &[String]) -> Option<Self> {
        let nb = bounds_of(d, hs, frozen);
        if nb.is_empty() {
            return None;
        }
        let tol = super::outline_tol(nb);
        let snap = ((nb.width() + nb.height()) * 1e-9).max(1e-9);
        let (mut polys, mut owners, mut pieces) = (Vec::new(), Vec::new(), Vec::new());
        let mut view = ViewportBounds::new(frozen);
        for e in hs.iter().filter_map(|h| d.entity(*h)) {
            let ps = object_polys(d, e, &mut view, tol, nb);
            owners.extend(std::iter::repeat_n(e.handle, ps.len()));
            pieces.extend(super::arcs::pieces_of(e, ps.len()));
            polys.extend(ps);
        }
        Some(Curves { polys: region::snap_ends(&polys, tol, snap), owners, pieces, tol, snap })
    }

    /// The loop traced from the flattened curves with its circular runs as arcs again (#1167).
    pub(super) fn with_arcs(&self, pts: &[Vec2], edges: &[Option<usize>]) -> Vec<PolyVertex> {
        super::arcs::with_arcs(pts, edges, &self.pieces, self.tol)
    }
}

/// The loop traced again from its objects in `after`; `before` places the point the loop is
/// found around (the drawing the loop's vertices belong to).
fn refill(
    before: &Drawing,
    after: &Drawing,
    l: &HatchLoop,
    prev_l: Option<&HatchLoop>,
    hatch_changed: bool,
    used: &mut HashSet<(Handle, usize)>,
    trace: Trace,
) -> Refill {
    let mut live: Vec<Handle> = l.sources.iter().copied().filter(|h| exists(after, *h)).take(MAX_SOURCES).collect();
    if live.is_empty() {
        return Refill::Erased;
    }
    // A region's outline is all its loops at once, which never traces as one island, and a point
    // inside its outer loop can be in a hole. A loop of one region, or an island of regions
    // alone, is the region loop it was; an island that is also another object's loop follows
    // that object.
    let is_region = |h: &Handle| after.entity(*h).is_some_and(|e| matches!(e.kind, EntityKind::Region(_)));
    if live.iter().all(is_region) && (!l.outer || live.len() == 1) {
        return region_loop(before, after, &live, l, prev_l, hatch_changed, used);
    }
    if !l.outer {
        live.retain(|h| !is_region(h));
    }
    if let [h] = live.as_slice()
        && let Some(vs) = after.entity(*h).and_then(|e| closed_loop(after, e))
    {
        return Refill::Loop(vs);
    }
    let nb = bounds_of(after, &live, trace.frozen);
    let Some(curves) = Curves::of(after, &live, trace.frozen) else { return Refill::Open };
    let (polys, snap) = (&curves.polys, curves.snap);
    let gap = gap_tolerance(after);
    let found = if l.outer {
        // The face around a point inside the old loop, carried along with the objects.
        let ob = if hatch_changed && prev_l.is_none() { nb } else { bounds_of(before, &live, trace.frozen) };
        let ob = if ob.is_empty() { nb } else { ob };
        let ref_l = prev_l.unwrap_or(l);
        let old = outline_of(&ref_l.vertices, (ob.width() + ob.height()).max(1e-9) / 20000.0);
        region::interior_point(&old)
            .and_then(|q| region::enclosing_loop_edges_gap(polys, trace.transform.map_or_else(|| map_point(q, &ob, &nb), |m| m.apply(q)), snap, gap))
            .or_else(|| region::outline_edges(polys, snap, gap))
    } else {
        region::outline_edges(polys, snap, gap)
    };
    match found {
        Some((pts, edges)) => Refill::Loop(curves.with_arcs(&pts, &edges)),
        None => Refill::Open,
    }
}

fn region_of(d: &Drawing, h: Handle) -> Option<&cadcraft_doc::Region> {
    match d.entity(h).map(|e| &e.kind) {
        Some(EntityKind::Region(r)) => Some(r),
        _ => None,
    }
}

fn best_shape_match(
    d: &Drawing,
    hs: &[Handle],
    target: &[PolyVertex],
    outer: bool,
    used: &HashSet<(Handle, usize)>,
    filter: impl Fn(Handle, &cadcraft_doc::Region) -> bool,
) -> Option<(Handle, usize)> {
    let mut best: Option<(f64, bool, Handle, usize)> = None;
    for &h in hs {
        let Some(r) = region_of(d, h).filter(|r| filter(h, r)) else { continue };
        for (i, rl) in r.loops.iter().enumerate() {
            if used.contains(&(h, i)) {
                continue;
            }
            let Some(err) = shape_error(&rl.vertices, target) else { continue };
            let role_diff = rl.outer != outer;
            if best.is_none_or(|(be, br, ..)| err.total_cmp(&be).then_with(|| role_diff.cmp(&br)).is_lt()) {
                best = Some((err, role_diff, h, i));
            }
        }
    }
    best.map(|(_, _, h, i)| (h, i))
}

/// The loop of the regions `hs` in `after` matching `l` (or `prev_l` before the command),
/// without assigning two loops of the same hatch to the same region loop.
fn region_loop(
    before: &Drawing,
    after: &Drawing,
    hs: &[Handle],
    l: &HatchLoop,
    prev_l: Option<&HatchLoop>,
    hatch_changed: bool,
    used: &mut HashSet<(Handle, usize)>,
) -> Refill {
    // When the hatch itself changed in the same command (or is a new hatch), match `l` directly
    // against the region in `after` first so a shared move/rotate doesn't double-map bounds.
    if (hatch_changed || std::ptr::eq(before, after))
        && let Some((h, i)) = best_shape_match(after, hs, &l.vertices, l.outer, used, |_, _| true)
        && let Some(rl) = region_of(after, h).and_then(|r| r.loops.get(i))
    {
        used.insert((h, i));
        return Refill::Loop(rl.vertices.clone());
    }
    let ref_l = prev_l.unwrap_or(l);
    // A transform keeps a region's loops in order: the loop that was `ref_l` is the same loop
    // index now, wherever it went (a half turn swaps where the outer loop and a hole sit by bounds).
    if let Some((h, i)) =
        best_shape_match(before, hs, &ref_l.vertices, l.outer, used, |h, r0| region_of(after, h).is_some_and(|r1| r0.loops.len() == r1.loops.len()))
        && let Some(rl) = region_of(after, h).and_then(|r| r.loops.get(i))
    {
        used.insert((h, i));
        return Refill::Loop(rl.vertices.clone());
    }
    // If the loop count changed (e.g. UNION/SUBTRACT), surviving loops may still sit at the same
    // shape in `after`.
    if let Some((h, i)) = best_shape_match(after, hs, &ref_l.vertices, l.outer, used, |_, _| true)
        && let Some(rl) = region_of(after, h).and_then(|r| r.loops.get(i))
    {
        used.insert((h, i));
        return Refill::Loop(rl.vertices.clone());
    }
    let nb = bounds_of(after, hs, &[]);
    let ob = if hatch_changed && prev_l.is_none() { nb } else { bounds_of(before, hs, &[]) };
    let ob = if ob.is_empty() { nb } else { ob };
    let tol = super::outline_tol(nb);
    let old = Bounds2::from_points(outline_of(&ref_l.vertices, tol));
    if nb.is_empty() || old.is_empty() {
        return if l.outer { Refill::Open } else { Refill::Erased };
    }
    let (lo, hi) = (map_point(old.min, &ob, &nb), map_point(old.max, &ob, &nb));
    let mapped_size = (hi.x - lo.x).abs() + (hi.y - lo.y).abs();
    let max_off = 1e-3 * (1.0 + mapped_size);
    let best = hs
        .iter()
        .filter_map(|&h| region_of(after, h).map(|r| (h, r)))
        .flat_map(|(h, r)| r.loops.iter().enumerate().map(move |(i, rl)| (h, i, rl)))
        .filter(|(h, i, rl)| rl.outer == l.outer && !used.contains(&(*h, *i)))
        .filter_map(|(h, i, rl)| {
            let b = Bounds2::from_points(outline_of(&rl.vertices, tol));
            let off = b.min.dist(lo) + b.max.dist(hi);
            (!b.is_empty() && off.is_finite() && off <= max_off).then_some((off, h, i, rl))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((_, h, i, rl)) => {
            used.insert((h, i));
            Refill::Loop(rl.vertices.clone())
        }
        None => {
            if l.outer {
                Refill::Open
            } else {
                Refill::Erased
            }
        }
    }
}

/// How closely two loops match in extents and area (`None` when outside `same_shape` tolerance).
fn shape_error(a: &[PolyVertex], b: &[PolyVertex]) -> Option<f64> {
    let pa = outline_of(a, 1e-3);
    let pb = outline_of(b, 1e-3);
    let (ba, bb) = (Bounds2::from_points(pa.iter().copied()), Bounds2::from_points(pb.iter().copied()));
    if ba.is_empty() || bb.is_empty() {
        return None;
    }
    let size = ba.width() + ba.height();
    let eps = 1e-4 * (1.0 + size);
    let dmin = ba.min.dist(bb.min);
    let dmax = ba.max.dist(bb.max);
    let da = (shoelace(&pa).abs() - shoelace(&pb).abs()).abs();
    if dmin <= eps && dmax <= eps && da <= eps * (1.0 + size) {
        let err = dmin + dmax + da / (1.0 + size);
        err.is_finite().then_some(err)
    } else {
        None
    }
}

/// Two loops cover the same area (same extents and area, within a small tolerance).
pub(super) fn same_shape(a: &[PolyVertex], b: &[PolyVertex]) -> bool {
    shape_error(a, b).is_some()
}

pub(crate) fn detach(h: &mut Hatch) {
    h.associative = false;
    h.loops.iter_mut().for_each(|l| l.sources.clear());
}

/// Point the loops of a copied hatch at the copies of its objects, when every object of every
/// loop was copied with it (`map`: original handle to copy). A hatch copied with only some of its
/// objects is detached. Returns whether `h` changed; a hatch copied without any of its objects
/// keeps its sources, and [`update`] keeps its link only where those objects still enclose it.
pub(crate) fn remap_sources(h: &mut Hatch, map: &HashMap<Handle, Handle>) -> bool {
    let srcs = || h.loops.iter().flat_map(|l| &l.sources);
    if !h.associative || srcs().next().is_none() || !srcs().any(|s| map.contains_key(s)) {
        return false;
    }
    if !srcs().all(|s| map.contains_key(s)) {
        detach(h);
        return true;
    }
    for l in &mut h.loops {
        for s in &mut l.sources {
            if let Some(&c) = map.get(s) {
                *s = c;
            }
        }
    }
    true
}

/// Loops of `h` that aren't loops of `prev` (a hatch split by HATCHEDIT, or one that lost an
/// island, keeps the rest unchanged).
fn reshaped(prev: &Hatch, h: &Hatch) -> bool {
    if prev.loops.len() == h.loops.len() {
        return prev.loops.iter().zip(&h.loops).any(|(a, b)| a.vertices != b.vertices);
    }
    if prev.loops.len().saturating_mul(h.loops.len()) > 4_000_000 {
        return true;
    }
    h.loops.iter().any(|l| !prev.loops.iter().any(|q| q.vertices == l.vertices))
}

/// Whether the new loop `l` is where its objects are, as the active viewport draws them (HATCH
/// traced it from those parts) or whole: `frozen` lists the layers it does not draw.
pub(super) fn on_its_objects(after: &Drawing, l: &HatchLoop, frozen: &[String], used: &mut HashSet<(Handle, usize)>) -> bool {
    let mut fits = |frozen| matches!(refill(after, after, l, None, true, used, Trace { transform: None, frozen }), Refill::Loop(vs) if same_shape(&vs, &l.vertices));
    fits(frozen) || (!frozen.is_empty() && fits(&[]))
}

/// HATCHEDIT may add or remove whole loops without moving the ones it kept. New associative
/// loops must still match their source objects; a hatch moved on its own must not keep its link.
fn valid_loop_edit(prev: &Hatch, h: &Hatch, after: &Drawing, frozen: &[String]) -> bool {
    if prev.loops.len().saturating_mul(h.loops.len()) > 4_000_000 {
        return false;
    }
    let mut order: Vec<usize> = (0..h.loops.len()).collect();
    order.sort_by_key(|&i| !h.loops[i].outer);
    let mut used = HashSet::new();
    order.into_iter().all(|i| {
        let Some(l) = h.loops.get(i) else { return false };
        prev.loops.iter().any(|old| old.vertices == l.vertices) || (!l.sources.is_empty() && on_its_objects(after, l, frozen, &mut used))
    })
}

/// What happens to one associative hatch after a command; `None` when nothing changes. `pieces`:
/// HATCHENFORCE is on, and what the command added or changed in the hatch's space.
#[expect(clippy::too_many_arguments, reason = "One hatch, the command's two drawings and what the pass knows about it.")]
fn follow(
    before: &Drawing,
    after: &Drawing,
    handle: Handle,
    h: &Hatch,
    erased_source: bool,
    checked: &mut usize,
    pass: Pass,
    pieces: Option<&enforce::Lazy>,
) -> Option<Followed> {
    let prev = match before.entity(handle).map(|e| &e.kind) {
        Some(EntityKind::Hatch(p)) => Some(p),
        _ => None,
    };
    // A boundary created and erased within one Lisp routine is absent from both snapshots.
    let touched = erased_source || h.loops.iter().flat_map(|l| &l.sources).any(|s| changed(before, after, *s));
    if !touched {
        if let (Some(x), Some(y)) = (before.entity(handle), after.entity(handle))
            && Arc::ptr_eq(x, y)
        {
            return None;
        }
        match prev {
            // Moved or reshaped on its own: no longer tied to the boundary.
            Some(p) if reshaped(p, h) && !valid_loop_edit(p, h, after, pass.frozen) => return Some(Followed::Unbound(Why::Moved)),
            Some(_) => return None,
            None => {
                // A new hatch (a copy, a paste, an exploded block) keeps its link only when its
                // loops are where its objects are.
                *checked += 1;
                let mut order: Vec<usize> = (0..h.loops.len()).collect();
                order.sort_by_key(|&i| !h.loops[i].outer);
                let mut used = HashSet::new();
                // An exploded block's hatch can still name the objects in the block's definition.
                let fits = *checked <= MAX_NEW_CHECKED
                    && pieces.is_none_or(|p| h.loops.iter().all(|l| p.holds(l)))
                    && order
                        .into_iter()
                        .all(|i| h.loops.get(i).is_some_and(|l| l.sources.is_empty() || on_its_objects(after, l, pass.frozen, &mut used)));
                return (!fits).then_some(Followed::Unbound(Why::New));
            }
        }
    }
    // Use the exact transform only where the constraint pass kept the scaled geometry.
    let matrix_for = |l: &HatchLoop| {
        pass.scale
            .filter(|scale| {
                prev.is_some()
                    && !l.sources.is_empty()
                    && l.sources.iter().all(|src| scale.sources.get(src).is_some_and(|kind| after.entity(*src).is_some_and(|e| &e.kind == kind)))
            })
            .map(|scale| &scale.matrix)
    };
    let hatch_changed = prev.is_some_and(|p| reshaped(p, h));
    let mut order: Vec<usize> = (0..h.loops.len()).collect();
    order.sort_by_key(|&i| !h.loops[i].outer);
    let mut used = HashSet::new();
    let mut out: Vec<Option<HatchLoop>> = vec![None; h.loops.len()];
    let mut cut: Vec<enforce::Cut> = Vec::new();
    let mut freed: Vec<HatchLoop> = Vec::new();
    for i in order {
        let Some(l) = h.loops.get(i) else { continue };
        if l.sources.is_empty() {
            out[i] = Some(l.clone());
            continue;
        }
        let from = if prev.is_some() { before } else { after };
        let prev_l = prev.filter(|p| p.loops.len() == h.loops.len()).and_then(|p| p.loops.get(i));
        let trace = Trace { transform: matrix_for(l), frozen: &[] };
        // An island that was cut into the loop's edge and is clear of it now.
        let split = |also: &[Handle], used: &mut HashSet<(Handle, usize)>| {
            let mut again = |l: &HatchLoop| match refill(from, after, l, prev_l, hatch_changed, used, trace) {
                Refill::Loop(vertices) => Some(vertices),
                Refill::Erased | Refill::Open => None,
            };
            prev.and(pieces)?.split(l, prev_l, also, &mut again)
        };
        if let Some((outer, islands)) = split(&[], &mut used) {
            out[i] = Some(outer);
            freed.extend(islands);
            continue;
        }
        // Undo and Redo bring back the hatch with its objects: a loop that already is where they are
        // stays. The point it had after the command, carried back by the boxes of the objects, can
        // miss it when one of them was far away.
        if hatch_changed
            && l.outer
            && l.sources.len() > 1
            && l.sources.iter().all(|s| exists(after, *s))
            && on_its_objects(after, l, &[], &mut HashSet::new())
        {
            out[i] = Some(l.clone());
            continue;
        }
        let refilled = refill(from, after, l, prev_l, hatch_changed, &mut used, trace);
        // Taken apart, cut or joined: what the command put in its place closes it again. A gap
        // HPGAPTOL would bridge may be where a new piece goes.
        if let Some(pieces) = pieces
            && (matches!(refilled, Refill::Open)
                || l.sources.iter().any(|s| !exists(after, *s))
                || (gap_tolerance(after) > 0.0 && l.sources.iter().any(|s| changed(before, after, *s)) && pieces.get().added()))
        {
            let area = |l: &HatchLoop| shoelace(&outline_of(&l.vertices, 1e-3)).abs();
            let within = (!l.outer).then(|| out.iter().flatten().filter(|o| o.outer).map(area).fold(0.0, f64::max)).filter(|a| *a > 0.0);
            let moved = prev_l.filter(|p| p.vertices != l.vertices).map(|p| HatchLoop { vertices: p.vertices.clone(), ..l.clone() });
            if let Some(linked) = std::iter::once(l).chain(&moved).find_map(|l| pieces.get().relink(after, l, within)) {
                let (outer, islands) = split(&linked.sources, &mut used).unwrap_or((linked, Vec::new()));
                out[i] = Some(outer);
                freed.extend(islands);
                continue;
            }
            // Left open, with an object the command didn't touch to close it, such as a cutting edge.
            if matches!(refilled, Refill::Open)
                && let Some(closed) = std::iter::once(l).chain(&moved).find_map(|l| pieces.close(handle, h, l, within))
            {
                let (outer, islands) = split(&closed.sources, &mut used).unwrap_or((closed, Vec::new()));
                out[i] = Some(outer);
                freed.extend(islands);
                if l.outer {
                    cut.push(enforce::Cut { outer: i, islands: None });
                }
                continue;
            }
        }
        match refilled {
            Refill::Loop(vertices) => {
                let sources = l.sources.iter().copied().filter(|s| exists(after, *s)).take(MAX_SOURCES).collect();
                out[i] = Some(HatchLoop { vertices, outer: l.outer, boundary_flags: l.boundary_flags, sources });
            }
            // An erased island: the hatch fills its area.
            Refill::Erased if !l.outer => {}
            Refill::Erased => return Some(Followed::Unbound(Why::Erased)),
            Refill::Open => return Some(Followed::Unbound(Why::Open)),
        }
    }
    if let Some(pieces) = pieces {
        if let Some(p) = prev.filter(|p| p.loops.len() == h.loops.len()) {
            pieces.part_islands(p, &mut out, &mut cut);
        }
        out.extend(freed.into_iter().map(Some));
        pieces.cut_islands(&mut out, &cut);
    }
    let mut loops: Vec<HatchLoop> = out.into_iter().flatten().collect();
    if cut.iter().any(|c| c.islands.is_none()) {
        // An island in the part that was cut off is no island of what is left.
        let outers: Vec<Vec<Vec2>> = loops.iter().filter(|l| l.outer).map(|l| outline_of(&l.vertices, 1e-3)).collect();
        loops.retain(|l| l.outer || outline_of(&l.vertices, 1e-3).iter().any(|p| outers.iter().any(|o| point_in_polygon(o, *p))));
    }
    if !loops.iter().any(|l| l.outer) && h.loops.iter().any(|l| l.outer) {
        return Some(Followed::Unbound(Why::NoOuter));
    }
    let mut nh = h.clone();
    if !h.loops.is_empty()
        && h.loops.iter().all(|l| matrix_for(l).is_some())
        && let Some(scale) = pass.scale
    {
        nh.origin = scale.matrix.apply(nh.origin);
    }
    nh.loops = loops;
    (nh != *h).then_some(Followed::Refilled(nh))
}

/// After a change: fill every associative hatch whose boundary objects changed again, and
/// unlink hatches that no longer follow their boundary. `frozen`: the layers frozen in the active
/// viewport, whose block parts a new loop may have been traced without. `enforce`: HATCHENFORCE is
/// on, and the space being drawn in. Returns the messages to show.
pub fn update(after: &mut Arc<Drawing>, before: &Drawing, frozen: &[String], enforce: Option<&Space>) -> Vec<String> {
    update_hatches(after, before, None, Pass { scale: None, frozen, enforce })
}

/// A LISP routine may use `entdel` without starting a command. At the end of the routine, refresh
/// only hatches that still have an erased source. A source brought back by `entdel` or Undo is live.
pub fn refill_erased_boundaries(after: &mut Arc<Drawing>, before: &Drawing, enforce: Option<&Space>, erased: impl Fn(Handle) -> bool) -> Vec<String> {
    update_hatches(after, before, Some(&erased), Pass { enforce, ..Pass::default() })
}

pub(crate) fn refill_scaled(
    after: &mut Arc<Drawing>,
    before: &Drawing,
    scale: &crate::assoc::HatchScaleXY,
    frozen: &[String],
    enforce: Option<&Space>,
) -> Vec<String> {
    update_hatches(after, before, None, Pass { scale: Some(scale), frozen, enforce })
}

fn update_hatches(after: &mut Arc<Drawing>, before: &Drawing, erased: Option<&dyn Fn(Handle) -> bool>, pass: Pass) -> Vec<String> {
    let mut changes: Vec<(Handle, Hatch)> = Vec::new();
    let mut fixes: Vec<(Handle, Fix)> = Vec::new();
    let mut notes = Vec::new();
    {
        let d: &Drawing = after;
        let mut checked = 0;
        // A hatch without a boundary matters only to HATCHENFORCE, and only where the command
        // changed something.
        let same: HashSet<u64> = pass.enforce.map(|_| crate::assoc::assoc_stores(before).map(|st| st.content_token()).collect()).unwrap_or_default();
        for store in crate::assoc::assoc_stores(d) {
            let pieces = pass.enforce.map(|_| enforce::Lazy::new(before, d, store));
            let look = pass.enforce.is_some() && erased.is_none() && !same.contains(&store.content_token());
            for e in store.iter() {
                let EntityKind::Hatch(h) = &e.kind else { continue };
                let relinked: Hatch;
                let mut unlinked = false;
                let h = if enforce::bound(h) {
                    h
                } else {
                    match look.then(|| enforce::unlinked(before, d, e.handle, h)).flatten() {
                        None => continue,
                        Some(Err(fix)) => {
                            fixes.push((e.handle, fix));
                            continue;
                        }
                        Some(Ok(linked)) => {
                            relinked = linked;
                            unlinked = true;
                            &relinked
                        }
                    }
                };
                let erased_source = erased.is_some_and(|erased| {
                    h.loops.iter().flat_map(|loop_| &loop_.sources).copied().any(|source| erased(source) && !exists(d, source))
                });
                if erased.is_some() && !erased_source {
                    continue;
                }
                // A hatch on scaled sources compares with the drawing just before the scale, which
                // an edit made at an earlier prompt does not disturb; any other hatch compares
                // with the command's start, so a boundary edited at a prompt still refills it.
                let from: &Drawing = match pass.scale {
                    Some(sc) if h.loops.iter().flat_map(|l| &l.sources).any(|s| sc.sources.contains_key(s)) => &sc.before,
                    _ => before,
                };
                let followed = follow(from, d, e.handle, h, erased_source, &mut checked, pass, pieces.as_ref());
                if pass.enforce.is_some() {
                    let fix = match followed {
                        Some(Followed::Unbound(why)) => enforce::fix(before, d, e.handle, h, why),
                        _ if enforce::lifted(before, d, e.handle, h) => enforce::fix(before, d, e.handle, h, Why::Moved),
                        Some(Followed::Refilled(nh)) => Fix::Set(nh),
                        // The command unlinked it, and its boundary still holds.
                        None if unlinked => Fix::Set(h.clone()),
                        // A new hatch with objects for some of its loops only.
                        None if h.loops.iter().any(|l| l.sources.is_empty()) && before.entity(e.handle).is_none() => Fix::Bind(h.clone()),
                        None => continue,
                    };
                    fixes.push((e.handle, fix));
                    continue;
                }
                match followed {
                    Some(Followed::Refilled(nh)) => changes.push((e.handle, nh)),
                    Some(Followed::Unbound(why)) => {
                        let mut nh = h.clone();
                        detach(&mut nh);
                        changes.push((e.handle, nh));
                        notes.extend(why.note().map(|n| format!("Hatch {}: its boundary {n}; the hatch is no longer associative.", e.handle.hex())));
                    }
                    None => {}
                }
            }
        }
    }
    if changes.is_empty() && fixes.is_empty() {
        return notes;
    }
    let d = Arc::make_mut(after);
    if let Some(space) = pass.enforce {
        notes.extend(enforce::apply(d, before, space, fixes));
    }
    for (h, nh) in changes {
        let _ = d.modify_entity(h, |e| e.kind = EntityKind::Hatch(nh));
    }
    notes
}
