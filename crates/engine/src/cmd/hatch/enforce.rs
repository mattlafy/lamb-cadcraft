//! HATCHENFORCE: hatches stay tied to their boundaries (LAMB T564). With the setting on, the
//! after-command pass ([`super::assoc::update`]) asks here what becomes of a hatch that would
//! otherwise stop being associative:
//!
//! - moved, reshaped or lifted without its boundary: it goes back to where it was;
//! - its boundary taken apart, cut or joined: it is linked to the objects the command added or
//!   changed that close it again ([`Pieces`], LAMB T779), and otherwise also to the objects already
//!   there that do, such as the cutting edge of a TRIM ([`Lazy::close`], LAMB T798), which also cuts
//!   the islands it runs through ([`Lazy::cut_islands`], LAMB T808);
//! - an island cut that way and moved clear of the edge, or the edge moved off it: it is an island
//!   again ([`Lazy::split`], LAMB T818), and one moved back across the edge is cut again
//!   ([`Lazy::part_islands`]);
//! - its boundary erased, or no longer closed, with nothing to take its place: it is deleted with it;
//! - a new hatch (a copy, a paste, an exploded block) without its boundary: it is linked to the
//!   objects that arrived with it where they trace its loops ([`Pieces::relink`]), and otherwise gets
//!   a boundary of its own ([`draw_boundaries`]).
//!
//! Boundaries are drawn only in model space, the layouts and the block being edited: a hatch in any
//! other block (an inserted symbol, a block a program generates) is left as it came. So are hatches
//! that were already unbound before the command.

use std::cell::{Cell, OnceCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cadcraft_doc::{Common, Drawing, Entity, EntityKind, EntityStore, Handle, Hatch, HatchLoop, Space, ViewportBounds, entity_bounds};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2, Vec3, point_in_polygon, region, shoelace};

use super::assoc::{Curves, MAX_SOURCES, changed, detach, exists, outline_of, same_shape};
use super::{gap_tolerance, object_polys, on_outline, outline_tol, tie};
use crate::cmd::helpers::lwpoly;
use crate::cmd::props::elevation_of;

/// What is said when a hatch was asked to be non-associative.
pub(crate) const STAYS: &str = "HATCHENFORCE is on: the hatch stays associative.";

/// Upper bound on the boundary polylines drawn after one command.
const MAX_DRAWN: usize = 10_000;
/// Upper bound on the comparisons of an object with a loop's edge made after one command.
const MAX_COMPARED: usize = 200_000_000;

/// Why a hatch would stop being associative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// It was moved or reshaped without its boundary.
    Moved,
    /// It is new, and its loops are not where its objects are.
    New,
    /// Every object of its outer loop was erased.
    Erased,
    /// Its objects no longer enclose an area.
    Open,
    /// No outer loop is left.
    NoOuter,
}

impl Why {
    /// What is said, with HATCHENFORCE off, about the boundary of a hatch that lost it.
    pub(super) fn note(self) -> Option<&'static str> {
        match self {
            Why::Erased => Some("was erased"),
            Why::Open => Some("no longer encloses an area"),
            Why::Moved | Why::New | Why::NoOuter => None,
        }
    }
}

/// What the pass does to a hatch to keep it tied.
pub(super) enum Fix {
    /// It becomes this hatch, still linked.
    Set(Hatch),
    /// It goes back to what it was, extrusion included.
    Back(Hatch, Vec3),
    Delete,
    /// It needs objects for the loops that have none.
    Bind(Hatch),
}

/// Whether `h` is associative with a boundary object.
pub(super) fn bound(h: &Hatch) -> bool {
    h.associative && h.loops.iter().any(|l| !l.sources.is_empty())
}

fn as_hatch(e: &Entity) -> Option<&Hatch> {
    match &e.kind {
        EntityKind::Hatch(h) => Some(h),
        _ => None,
    }
}

/// The hatch `handle` as it was in `before`, when it was in the space it is in now.
fn was(before: &Drawing, after: &Drawing, handle: Handle) -> Option<(Hatch, Vec3)> {
    let e = before.entity(handle)?;
    let h = as_hatch(e)?;
    (before.space_of(handle) == after.space_of(handle)).then(|| (h.clone(), e.common.extrusion))
}

/// What to do about `h`, which would stop being associative because of `why`.
pub(super) fn fix(before: &Drawing, after: &Drawing, handle: Handle, h: &Hatch, why: Why) -> Fix {
    match (was(before, after, handle), why) {
        (Some((p, extrusion)), Why::Moved) => Fix::Back(p, extrusion),
        (Some(_), Why::Erased | Why::Open | Why::NoOuter) => Fix::Delete,
        (Some(_), Why::New) | (None, _) => {
            let mut h = h.clone();
            detach(&mut h);
            Fix::Bind(h)
        }
    }
}

/// What to do about `h`, which has no boundary object: `None` when it had none before either. A
/// hatch the command itself unlinked (`Ok`) comes back with its links, to be followed as usual.
pub(super) fn unlinked(before: &Drawing, after: &Drawing, handle: Handle, h: &Hatch) -> Option<Result<Hatch, Fix>> {
    let Some(old) = before.entity(handle) else { return Some(Err(Fix::Bind(h.clone()))) };
    if !as_hatch(old).is_some_and(bound) {
        return None;
    }
    let Some((p, extrusion)) = was(before, after, handle) else { return Some(Err(Fix::Bind(h.clone()))) };
    let mut linked = h.clone();
    linked.associative = true;
    let same_count = p.loops.len() == h.loops.len();
    for (i, l) in linked.loops.iter_mut().enumerate() {
        let from = if same_count { p.loops.get(i) } else { p.loops.iter().find(|q| q.vertices == l.vertices) };
        match from {
            Some(q) => l.sources.clone_from(&q.sources),
            None => return Some(Err(Fix::Back(p, extrusion))),
        }
    }
    Some(Ok(linked))
}

/// The height of an object that lies at one height, along its own normal for a flat curve.
pub(super) fn height(e: &Entity) -> Option<f64> {
    let z = elevation_of(&e.kind)??;
    let turned = matches!(e.kind, EntityKind::LwPolyline(_) | EntityKind::Hatch(_)) && e.common.extrusion.z < 0.0;
    Some(if turned { -z } else { z })
}

/// Whether the command set `h` at another height than its boundary: neither at the height of its
/// objects nor moved by as much as they were.
pub(super) fn lifted(before: &Drawing, after: &Drawing, handle: Handle, h: &Hatch) -> bool {
    let (Some(old), Some(new)) = (before.entity(handle), after.entity(handle)) else { return false };
    if Arc::ptr_eq(old, new) {
        return false;
    }
    let (Some(from), Some(to)) = (height(old), height(new)) else { return false };
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()));
    if same(from, to) {
        return false;
    }
    !h.loops.iter().flat_map(|l| &l.sources).filter_map(|s| after.entity(*s).map(|e| (*s, e))).all(|(s, e)| match height(e) {
        Some(z) => same(z, to) || before.entity(s).and_then(|e| height(e)).is_some_and(|z0| same(z - z0, to - from)),
        None => changed(before, after, s),
    })
}

/// An object the command added or changed.
struct Piece {
    handle: Handle,
    bounds: Bounds2,
    added: bool,
}

/// The objects of one space the command added or changed: the first ones a loop that lost its
/// boundary is linked to, so the search costs what the command did.
pub(super) struct Pieces {
    /// By the left edge of their boxes.
    list: Vec<Piece>,
    /// The widest box.
    widest: f64,
    /// The comparisons left for this command.
    budget: Cell<usize>,
}

/// [`Pieces`] of a store, listed when they are first asked for.
pub(super) struct Lazy<'a> {
    before: &'a Drawing,
    after: &'a Drawing,
    store: &'a EntityStore,
    pieces: OnceCell<Pieces>,
    /// Whether [`Lazy::unchanged`] has read a space without an index.
    scanned: Cell<bool>,
}

impl<'a> Lazy<'a> {
    pub(super) fn new(before: &'a Drawing, after: &'a Drawing, store: &'a EntityStore) -> Self {
        Lazy { before, after, store, pieces: OnceCell::new(), scanned: Cell::new(false) }
    }

    pub(super) fn get(&self) -> &Pieces {
        self.pieces.get_or_init(|| Pieces::of(self.before, self.after, self.store))
    }

    /// Whether every object of `l` is in the space of its hatch.
    pub(super) fn holds(&self, l: &HatchLoop) -> bool {
        l.sources.iter().all(|s| self.store.contains(*s))
    }

    /// The loop `l` of the hatch `handle` (`h`), which what the command added or changed doesn't
    /// close, closed with the objects around it, whether the command touched them or not (LAMB
    /// T798). First with those at the open ends of what is left of its boundary, where the loop
    /// may also be the part of the old one that is still enclosed; then with every object in reach,
    /// for a loop around the old one's inside point. `None` when they make none, or when there are
    /// more than [`MAX_SOURCES`].
    ///
    /// `within`: as for [`Pieces::relink`].
    pub(super) fn close(&self, handle: Handle, h: &Hatch, l: &HatchLoop, within: Option<f64>) -> Option<HatchLoop> {
        let d = self.after;
        let region = |s: &Handle| d.entity(*s).is_some_and(|e| matches!(e.kind, EntityKind::Region(_)));
        let own: Vec<Handle> = l.sources.iter().copied().filter(|s| exists(d, *s) && (l.outer || !region(s))).collect();
        let bounds = Bounds2::from_points(outline_of(&l.vertices, 1e-3));
        if own.is_empty() || own.len() > MAX_SOURCES || bounds.is_empty() {
            return None;
        }
        let gap = gap_tolerance(d);
        let eps = 1e-4 * (1.0 + bounds.width() + bounds.height());
        let touch = eps.max(gap);
        let reach = bounds.expand(touch);
        let pieces = self.get();
        // The objects of the hatch's other loops bound those.
        let taken: HashSet<Handle> = h.loops.iter().flat_map(|l| &l.sources).copied().collect();
        let changed = pieces.near(reach).filter(|p| d.entity(p.handle).is_some_and(|e| closes(e))).map(|p| (p.handle, p.bounds));
        let mut near: Vec<(Handle, Bounds2)> = self.unchanged(handle, &reach)?;
        near.extend(changed);
        near.retain(|(s, _)| !taken.contains(s));
        if near.is_empty() || near.len() > MAX_SOURCES {
            return None;
        }
        pieces.spend(near.len().saturating_mul(1000))?;
        let open = Open { d, l, outline: outline_of(&l.vertices, outline_tol(bounds)), eps, gap, own, pieces, within };

        let left = Curves::of(d, &open.own, &[])?;
        let ends: Vec<Vec2> = region::free_ends(&left.polys, left.snap)?.into_iter().filter(|p| reach.contains(*p)).collect();
        pieces.spend(near.len().saturating_mul(ends.len()))?;
        let mut view = ViewportBounds::new(&[]);
        let mut touching: Vec<Handle> = Vec::new();
        for (s, b) in &near {
            let b = b.expand(touch);
            let at: Vec<Vec2> = ends.iter().copied().filter(|p| b.contains(*p)).collect();
            let Some(e) = d.entity(*s).filter(|_| !at.is_empty()) else { continue };
            let polys = object_polys(d, e, &mut view, outline_tol(bounds), bounds);
            pieces.spend(polys.iter().map(Vec::len).sum::<usize>().saturating_mul(at.len()))?;
            if polys.iter().flat_map(|p| p.windows(2)).any(|w| at.iter().any(|p| on_outline(w, *p, touch))) {
                touching.push(*s);
            }
        }
        let first = (!touching.is_empty()).then(|| open.around(&touching).or_else(|| open.rest(&touching))).flatten();
        first.or_else(|| {
            let all: Vec<Handle> = near.iter().map(|(s, _)| *s).collect();
            (all.len() > touching.len()).then(|| open.around(&all)).flatten()
        })
    }

    /// The outer loop `l` as the outer loop and the islands its objects make now, when they fall into
    /// separate closed outlines (LAMB T818): an island cut in by [`Lazy::cut_islands`] and moved clear
    /// of the edge is an island again. `also`: objects the loop is linked to besides its own; `prev`:
    /// the loop before the command; `trace`: a loop's outline traced again from the objects it lists.
    ///
    /// The outer loop is the outline whose objects held the hatch before the command; when the command
    /// replaced those, the largest one, with another in it. An outline outside it is dropped. `None`
    /// when the loop is to stay whole: its objects make one outline, more than one of them held the
    /// hatch (the part two shapes share), or another outline runs round the outer loop.
    pub(super) fn split(
        &self,
        l: &HatchLoop,
        prev: Option<&HatchLoop>,
        also: &[Handle],
        trace: &mut dyn FnMut(&HatchLoop) -> Option<Vec<PolyVertex>>,
    ) -> Option<(HatchLoop, Vec<HatchLoop>)> {
        let d = self.after;
        if !l.outer || l.sources.len() < 2 || !l.sources.iter().any(|s| changed(self.before, d, *s)) {
            return None;
        }
        let mut seen = HashSet::new();
        let pool: Vec<Handle> = l.sources.iter().chain(also).copied().filter(|s| exists(d, *s) && seen.insert(*s)).collect();
        // A region has all its loops at once.
        let region = |s: &Handle| d.entity(*s).is_some_and(|e| matches!(e.kind, EntityKind::Region(_)));
        if pool.len() < 2 || pool.len() > MAX_SOURCES || pool.iter().any(region) {
            return None;
        }
        let (gap, pieces) = (gap_tolerance(d), self.get());
        let c = Curves::of(d, &pool, &[])?;
        pieces.spend(c.polys.iter().map(Vec::len).sum::<usize>().saturating_mul(100))?;
        let groups = region::curve_groups(&c.polys, c.snap, gap)?;
        if groups.len() < 2 {
            return None;
        }
        let mut outlines: Vec<(Vec<Handle>, Vec<Vec2>)> = Vec::new();
        for g in groups {
            let polys: Vec<Vec<Vec2>> = g.curves.iter().filter_map(|&k| c.polys.get(k).cloned()).collect();
            let Some(ring) = region::outline(&polys, c.snap, gap) else { continue };
            let mut of: Vec<Handle> = g.curves.iter().filter_map(|&k| c.owners.get(k).copied()).collect();
            of.dedup();
            // An object with several outlines, such as a block, is no loop of its own.
            if !of.iter().all(|s| seen.remove(s)) {
                return None;
            }
            outlines.push((of, ring));
        }
        if outlines.len() < 2 {
            return None;
        }

        let old = &prev.unwrap_or(l).vertices;
        let q = region::interior_point(&outline_of(old, outline_tol(Bounds2::from_points(outline_of(old, 1e-3)))))?;
        // Whether the objects were around the hatch; `None` when the command made some of them.
        let held = |of: &[Handle]| {
            let c = Curves::of(self.before, of, &[]);
            let around = c.is_some_and(|c| region::enclosing_loop_edges_gap(&c.polys, q, c.snap, gap).is_some());
            (around || of.iter().all(|s| self.before.entity(*s).is_some())).then_some(around)
        };
        let roles: Vec<Option<bool>> = outlines.iter().map(|(of, _)| held(of)).collect();
        let mut holders = roles.iter().enumerate().filter(|(_, r)| **r == Some(true)).map(|(i, _)| i);
        let known = holders.next();
        if holders.next().is_some() {
            return None;
        }
        let area = |i: &usize| outlines.get(*i).map_or(0.0, |(_, ring)| shoelace(ring).abs());
        let unknown = || (0..outlines.len()).filter(|i| roles.get(*i) == Some(&None)).max_by(|a, b| area(a).total_cmp(&area(b)));
        let at = known.or_else(unknown)?;
        let (of, _) = outlines.remove(at);

        let mut outer = HatchLoop { sources: of, ..l.clone() };
        outer.vertices = trace(&outer)?;
        let (outline, eps) = flat(&outer);
        let mut islands = Vec::new();
        for (of, ring) in outlines {
            match pieces.place(&ring, &outline, eps)? {
                Place::In => {
                    let mut island = HatchLoop { vertices: Vec::new(), outer: false, boundary_flags: None, sources: of };
                    island.vertices = trace(&island)?;
                    islands.push(island);
                }
                Place::Out => {}
                Place::Across | Place::Around => return None,
            }
        }
        if known.is_none() && islands.is_empty() {
            return None;
        }
        // What closes nothing now stays linked: it can after the next edit.
        outer.sources.extend(pool.iter().filter(|s| seen.contains(*s)));
        Some((outer, islands))
    }

    /// The islands of `prev` that the command took out of their outer loop, or that loop off them (LAMB
    /// T818): those outside it now are dropped from `loops`, and those across its edge are added to
    /// `cut` for [`Lazy::cut_islands`]. Loops that were not one inside the other before (separate or
    /// overlapping objects hatched together) are left as they are.
    pub(super) fn part_islands(&self, prev: &Hatch, loops: &mut [Option<HatchLoop>], cut: &mut Vec<Cut>) {
        let touched = |l: &HatchLoop| l.sources.iter().any(|s| changed(self.before, self.after, *s));
        for (at, was) in prev.loops.iter().enumerate().filter(|(_, l)| l.outer && !l.sources.is_empty()) {
            if cut.iter().any(|c| c.outer == at) {
                continue;
            }
            let Some(outer) = loops.get(at).and_then(Option::as_ref) else { continue };
            let ((outline, eps), moved) = (flat(outer), touched(was));
            let mut was_flat = None;
            let (mut across, mut gone) = (Vec::new(), Vec::new());
            for (i, old) in prev.loops.iter().enumerate().filter(|(_, l)| !l.outer && !l.sources.is_empty() && (moved || touched(l))) {
                let Some(island) = loops.get(i).and_then(Option::as_ref) else { continue };
                let to = match self.get().place(&flat(island).0, &outline, eps) {
                    None => return,
                    Some(Place::In | Place::Around) => continue,
                    Some(Place::Across) => &mut across,
                    Some(Place::Out) => &mut gone,
                };
                let (outline, eps) = was_flat.get_or_insert_with(|| flat(was));
                match self.get().place(&flat(old).0, outline, *eps) {
                    None => return,
                    Some(Place::In) => to.push(i),
                    Some(_) => {}
                }
            }
            for i in gone {
                if let Some(l) = loops.get_mut(i) {
                    *l = None;
                }
            }
            if !across.is_empty() {
                cut.push(Cut { outer: at, islands: Some(across) });
            }
        }
    }

    /// Islands that cross an outer loop the command closed or moved (`cut`) become part of its edge
    /// (LAMB T808): hatches fill odd-even, so the part of an island past the edge would be filled. All
    /// loops stay as they are when one of the outer loops can't be traced.
    pub(super) fn cut_islands(&self, loops: &mut [Option<HatchLoop>], cut: &[Cut]) {
        let Some((outers, gone)) = self.without_islands(loops, cut) else { return };
        for (i, l) in loops.iter_mut().enumerate() {
            if gone.contains(&i) {
                *l = None;
            }
        }
        for (i, outer) in outers {
            if let Some(l) = loops.get_mut(i) {
                *l = Some(outer);
            }
        }
    }

    /// The outer loops `cut` that islands cross, traced round those, and the places of the islands.
    fn without_islands(&self, loops: &[Option<HatchLoop>], cut: &[Cut]) -> Option<(Vec<(usize, HatchLoop)>, HashSet<usize>)> {
        let (mut outers, mut gone) = (Vec::new(), HashSet::new());
        let pieces = self.get();
        for &Cut { outer: at, islands: ref only } in cut {
            let Some(l) = loops.get(at).and_then(Option::as_ref) else { continue };
            let bounds = Bounds2::from_points(outline_of(&l.vertices, 1e-3));
            let tol = outline_tol(bounds);
            let outline = outline_of(&l.vertices, tol);
            let eps = 1e-4 * (1.0 + bounds.width() + bounds.height());
            let (mut islands, mut with) = (Vec::new(), Vec::new());
            for (i, island) in loops.iter().enumerate().filter_map(|(i, l)| l.as_ref().map(|l| (i, l))) {
                if island.outer || island.sources.is_empty() || only.as_ref().is_some_and(|only| !only.contains(&i)) {
                    continue;
                }
                let ring = outline_of(&island.vertices, tol);
                if !Bounds2::from_points(ring.iter().copied()).intersects(&bounds) {
                    continue;
                }
                pieces.spend(ring.len().saturating_mul(outline.len()).saturating_mul(4))?;
                if crosses(&ring, &outline, eps) {
                    islands.push(ring);
                    with.extend(&island.sources);
                    gone.insert(i);
                }
            }
            if islands.is_empty() {
                continue;
            }
            let mut seen: HashSet<Handle> = l.sources.iter().copied().collect();
            with.retain(|s| seen.insert(*s));
            if seen.len() > MAX_SOURCES {
                return None;
            }
            let open = Open { d: self.after, l, outline, eps, gap: gap_tolerance(self.after), own: l.sources.clone(), pieces, within: None };
            outers.push((at, open.round(&islands, &with)?));
        }
        Some((outers, gone))
    }

    /// The objects in `b` that can close a loop and that the command left as they were, in the space
    /// of `handle`; `None` when more than [`MAX_SOURCES`] objects are there. Read from the index of
    /// the drawing before the command, which the pick that started it has usually built. Without one,
    /// the first hatch reads the boxes of the space once, which takes a fraction of the time an index
    /// does; an index is built for a second.
    fn unchanged(&self, handle: Handle, b: &Bounds2) -> Option<Vec<(Handle, Bounds2)>> {
        let space = self.after.space_of(handle)?;
        let Some(store) = self.before.space(&space) else { return Some(Vec::new()) };
        let stays = |e: &Entity| !changed(self.before, self.after, e.handle) && self.after.entity(e.handle).is_some_and(|e| self.after.is_visible(e));
        let cached = crate::spatial::cached_index(self.before, &space);
        let index = cached.or_else(|| self.scanned.replace(true).then(|| crate::spatial::index(self.before, &space)).flatten());
        let Some(ix) = index else {
            let boxed = store.iter().filter(|e| closes(e)).map(|e| (e, entity_bounds(self.before, e, 0)));
            let found = boxed.filter(|(e, o)| o.intersects(b) && stays(e)).map(|(e, o)| (e.handle, o));
            return Some(found.take(MAX_SOURCES + 1).collect());
        };
        let found = ix.query_at_most(b, false, MAX_SOURCES)??;
        let entities = found.into_iter().filter_map(|i| ix.entity(i).map(|e| (e, ix.bounds(i))));
        Some(entities.filter(|(e, _)| closes(e) && stays(e)).map(|(e, o)| (e.handle, o)).collect())
    }
}

/// Whether `e` is a curve that can close the boundary of a hatch the command left open.
fn closes(e: &Entity) -> bool {
    matches!(
        e.kind,
        EntityKind::Line(_)
            | EntityKind::Arc(_)
            | EntityKind::Circle(_)
            | EntityKind::Ellipse(_)
            | EntityKind::LwPolyline(_)
            | EntityKind::Polyline3d(_)
            | EntityKind::Spline(_)
    )
}

/// How many shapes that are no part of the boundary are set aside to find the loop around them.
const MAX_ASIDE: usize = 8;
/// How many parts of the old loop are tried, from the largest down.
const MAX_PARTS: usize = 16;

/// A loop whose boundary the command left open ([`Lazy::close`]).
struct Open<'a> {
    d: &'a Drawing,
    l: &'a HatchLoop,
    outline: Vec<Vec2>,
    eps: f64,
    gap: f64,
    /// Its own objects that are left.
    own: Vec<Handle>,
    pieces: &'a Pieces,
    within: Option<f64>,
}

impl Open<'_> {
    /// Its own curves and those of `with`. Each has a vertex where an end of the other lies on it: two
    /// that run along one another don't cross there, and the trace would not pass from one to the other.
    fn curves(&self, with: &[Handle]) -> Option<Curves> {
        let pool: Vec<Handle> = self.own.iter().chain(with).copied().collect();
        let mut c = Curves::of(self.d, &pool, &[])?;
        let n = c.owners.iter().take_while(|o| self.own.contains(o)).count();
        let snap = c.snap;
        let (own, others) = c.polys.split_at_mut_checked(n)?;
        let ends = |polys: &[Vec<Vec2>]| -> Vec<Vec2> { polys.iter().flat_map(|p| [p.first(), p.last()]).flatten().copied().collect() };
        let (own_ends, other_ends) = (ends(own), ends(others));
        for (polys, ends) in [(own, other_ends), (others, own_ends)] {
            self.pieces.spend(polys.iter().map(Vec::len).sum::<usize>().saturating_mul(ends.len()))?;
            polys.iter_mut().for_each(|p| split_at(p, &ends, snap));
        }
        Some(c)
    }

    /// The face around `q`, and the objects on it.
    fn face(&self, c: &Curves, q: Vec2) -> Option<(HatchLoop, Vec<Vec2>)> {
        let (pts, edges) = region::enclosing_loop_edges_gap(&c.polys, q, c.snap, self.gap)?;
        let (pts, edges) = without_spurs(&pts, &edges);
        if pts.len() < 3 {
            return None;
        }
        let mut sources: Vec<Handle> = edges.iter().flatten().filter_map(|&i| c.owners.get(i).copied()).collect();
        sources.sort_unstable();
        sources.dedup();
        Some((HatchLoop { vertices: c.with_arcs(&pts, &edges), sources, ..self.l.clone() }, pts))
    }

    /// Whether one of the old objects, or a piece the command made, lies on `l`.
    fn uses_old(&self, l: &HatchLoop) -> bool {
        l.sources.iter().any(|s| self.own.contains(s) || self.pieces.list.iter().any(|p| p.added && p.handle == *s))
    }

    /// The smallest loop around the old one's inside point that an old object lies on. A shape
    /// around that point that is no part of the boundary is set aside.
    fn around(&self, with: &[Handle]) -> Option<HatchLoop> {
        let q = region::interior_point(&self.outline)?;
        let mut with = with.to_vec();
        for _ in 0..=MAX_ASIDE {
            let (found, pts) = self.face(&self.curves(&with)?, q)?;
            if self.uses_old(&found) {
                return self.within.is_none_or(|w| shoelace(&pts).abs() < w * (1.0 - 1e-6)).then_some(found);
            }
            let n = with.len();
            with.retain(|s| !found.sources.contains(s));
            if with.len() == n {
                return None;
            }
        }
        None
    }

    /// The largest part of the old loop that is still enclosed, when a cut took its inside point away.
    fn rest(&self, with: &[Handle]) -> Option<HatchLoop> {
        let c = self.curves(with)?;
        self.pieces.spend(c.polys.iter().map(Vec::len).sum::<usize>().saturating_mul(2).saturating_mul(self.outline.len()))?;
        let area = |pts: &[Vec2]| shoelace(pts).abs();
        let most = area(&self.outline) * (1.0 + 1e-6);
        let inside = |p: &Vec2| point_in_polygon(&self.outline, *p) || on_outline(&self.outline, *p, self.eps);
        let mut parts = region::faces(&c.polys, c.snap);
        parts.retain(|f| area(&f.outer) <= most && f.outer.iter().all(inside));
        parts.sort_by(|a, b| area(&b.outer).total_cmp(&area(&a.outer)));
        parts.iter().take(MAX_PARTS).find_map(|f| {
            let q = f.interior_point().filter(|q| point_in_polygon(&self.outline, *q))?;
            self.face(&c, q).map(|(l, _)| l).filter(|l| self.uses_old(l))
        })
    }

    /// The largest part of the loop that is outside `islands`, traced from its own objects and those
    /// of the islands (`with`), and linked to all of them: a side of an island that isn't on the loop
    /// now can be after the next edit. `None` when the objects don't make that part.
    fn round(&self, islands: &[Vec<Vec2>], with: &[Handle]) -> Option<HatchLoop> {
        let rings: Vec<Vec<Vec2>> = std::iter::once(&self.outline).chain(islands).map(|r| closed(r)).collect();
        let n = rings.iter().map(Vec::len).sum::<usize>();
        self.pieces.spend(n.saturating_mul(n))?;
        let bounds = Bounds2::from_points(self.outline.iter().copied());
        let size = 1.0 + bounds.width() + bounds.height();
        let area = |pts: &[Vec2]| shoelace(pts).abs();
        let mut parts = region::faces(&rings, (size * 1e-9).max(1e-9));
        parts.sort_by(|a, b| area(&b.outer).total_cmp(&area(&a.outer)));
        let left = |q: &Vec2| point_in_polygon(&self.outline, *q) && !islands.iter().any(|i| point_in_polygon(i, *q));
        let (part, q) = parts.iter().find_map(|f| f.interior_point().filter(left).map(|q| (f, q)))?;

        let c = self.curves(with)?;
        let n = c.polys.iter().map(Vec::len).sum::<usize>();
        self.pieces.spend(n.saturating_mul(n))?;
        let (mut found, pts) = self.face(&c, q)?;
        let (is, want) = (Bounds2::from_points(pts.iter().copied()), Bounds2::from_points(part.outer.iter().copied()));
        let same =
            is.min.dist(want.min) <= self.eps && is.max.dist(want.max) <= self.eps && (area(&pts) - area(&part.outer)).abs() <= self.eps * size;
        found.sources = self.own.iter().chain(with).copied().collect();
        same.then_some(found)
    }
}

/// An outer loop to cut the islands out of that cross it ([`Lazy::cut_islands`]).
pub(super) struct Cut {
    /// Its place among the hatch's loops.
    pub(super) outer: usize,
    /// The places of the islands looked at; `None`: all of them.
    pub(super) islands: Option<Vec<usize>>,
}

/// Where a closed outline lies to another one.
enum Place {
    In,
    Out,
    Across,
    /// Outside it, with the other one inside.
    Around,
}

/// The outline of `l`, and how far from it a point still lies on it.
fn flat(l: &HatchLoop) -> (Vec<Vec2>, f64) {
    let bounds = Bounds2::from_points(outline_of(&l.vertices, 1e-3));
    (outline_of(&l.vertices, outline_tol(bounds)), 1e-4 * (1.0 + bounds.width() + bounds.height()))
}

/// `ring` with its first point again at the end.
fn closed(ring: &[Vec2]) -> Vec<Vec2> {
    let mut out = ring.to_vec();
    if ring.first() != ring.last() {
        out.extend(ring.first());
    }
    out
}

/// Whether the closed outline `ring` has points more than `eps` inside the closed outline `outer`
/// and points more than `eps` outside it.
fn crosses(ring: &[Vec2], outer: &[Vec2], eps: f64) -> bool {
    let (mut inside, mut outside) = (false, false);
    for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        // Where the edge meets `outer`; between two of those it is on one side.
        let mut ts = vec![0.0, 1.0];
        for (&p, &q) in outer.iter().zip(outer.iter().cycle().skip(1)) {
            let (u, v) = (b - a, q - p);
            let den = u.cross(v);
            let (t, s) = ((p - a).cross(v) / den, (p - a).cross(u) / den);
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
                ts.push(t);
            }
        }
        ts.sort_by(f64::total_cmp);
        let between = ts.windows(2).filter_map(|w| if let [t0, t1] = w { Some((t0 + t1) / 2.0) } else { None });
        for p in std::iter::once(0.0).chain(between).map(|t| a + (b - a) * t) {
            if !on_outline(outer, p, eps) {
                let is_in = point_in_polygon(outer, p);
                inside |= is_in;
                outside |= !is_in;
            }
        }
        if inside && outside {
            return true;
        }
    }
    false
}

/// Give the polyline `poly` a vertex at each of `at` that lies on it, within `tol`.
fn split_at(poly: &mut Vec<Vec2>, at: &[Vec2], tol: f64) {
    let mut out: Vec<Vec2> = Vec::with_capacity(poly.len());
    for w in poly.windows(2) {
        let [a, b] = w else { continue };
        out.push(*a);
        let mut on: Vec<Vec2> = at.iter().copied().filter(|p| !p.near(*a, tol) && !p.near(*b, tol) && on_outline(w, *p, tol)).collect();
        on.sort_by(|p, q| p.dist(*a).total_cmp(&q.dist(*a)));
        out.extend(on);
    }
    out.extend(poly.last());
    *poly = out;
}

/// The closed loop `pts` (`edges`: what each edge comes from) without the open ends it runs out
/// along and back.
fn without_spurs(pts: &[Vec2], edges: &[Option<usize>]) -> (Vec<Vec2>, Vec<Option<usize>>) {
    let mut out: std::collections::VecDeque<(Vec2, Option<usize>)> = std::collections::VecDeque::with_capacity(pts.len());
    for (&p, &e) in pts.iter().zip(edges) {
        if out.len().checked_sub(2).and_then(|i| out.get(i)).is_some_and(|(q, _)| *q == p) {
            out.truncate(out.len().saturating_sub(2));
        }
        out.push_back((p, e));
    }
    // The same where the loop starts.
    while out.len() >= 3 {
        let at = |i: usize| out.get(i).map(|(p, _)| *p);
        if at(0) == at(out.len() - 2) {
            out.truncate(out.len() - 2);
        } else if at(1) == at(out.len() - 1) {
            out.pop_front();
            out.pop_back();
        } else {
            break;
        }
    }
    out.into_iter().unzip()
}

impl Pieces {
    fn of(before: &Drawing, d: &Drawing, store: &EntityStore) -> Self {
        let everywhere = Bounds2 { min: Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY), max: Vec2::new(f64::INFINITY, f64::INFINITY) };
        // A chunk the two drawings share holds nothing the command touched, and looking up each of
        // its objects in both is most of the time in a large drawing.
        let kept: HashSet<usize> = crate::assoc::assoc_stores(before).flat_map(|st| st.chunk_slices().map(|(key, _)| key)).collect();
        let mut list: Vec<Piece> = store
            .chunk_slices()
            .filter(|(key, _)| !kept.contains(key))
            .flat_map(|(_, items)| items)
            .filter(|e| !matches!(e.kind, EntityKind::Hatch(_) | EntityKind::Text(_) | EntityKind::MText(_) | EntityKind::Dimension(_)))
            .filter_map(|e| {
                let added = before.entity(e.handle).is_none();
                if !added && !changed(before, d, e.handle) || !d.is_visible(e) {
                    return None;
                }
                let bounds = if matches!(e.kind, EntityKind::XLine(_) | EntityKind::Ray(_)) { everywhere } else { entity_bounds(d, e, 0) };
                (!bounds.is_empty()).then_some(Piece { handle: e.handle, bounds, added })
            })
            .collect();
        list.sort_by(|a, b| a.bounds.min.x.total_cmp(&b.bounds.min.x));
        let widest = list.iter().fold(0.0, |w: f64, p| w.max(p.bounds.width()));
        Pieces { list, widest, budget: Cell::new(MAX_COMPARED) }
    }

    /// Take `n` from the comparisons left; `None` when there are not so many.
    fn spend(&self, n: usize) -> Option<()> {
        self.budget.set(self.budget.get().checked_sub(n)?);
        Some(())
    }

    /// Where the closed outline `ring` lies to the closed outline `outer`; `None` past the budget.
    fn place(&self, ring: &[Vec2], outer: &[Vec2], eps: f64) -> Option<Place> {
        self.spend(ring.len().saturating_add(outer.len()))?;
        let reach = Bounds2::from_points(ring.iter().copied()).expand(eps);
        let near = |(&a, &b): (&Vec2, &Vec2)| Bounds2::from_points([a, b]).intersects(&reach);
        if outer.iter().zip(outer.iter().cycle().skip(1)).any(near) {
            self.spend(ring.len().saturating_mul(outer.len()).saturating_mul(4))?;
            if crosses(ring, outer, eps) {
                return Some(Place::Across);
            }
        }
        // All of it is on one side: any point off the edge tells which.
        let mids = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.mid(*b));
        let off = ring.iter().copied().chain(mids).find(|p| !on_outline(outer, *p, eps));
        Some(match off {
            Some(p) if !point_in_polygon(outer, p) => {
                let around = region::interior_point(outer).is_some_and(|q| point_in_polygon(ring, q));
                if around { Place::Around } else { Place::Out }
            }
            _ => Place::In,
        })
    }

    /// Whether the command added any object.
    pub(super) fn added(&self) -> bool {
        self.list.iter().any(|p| p.added)
    }

    fn near(&self, b: Bounds2) -> impl Iterator<Item = &Piece> {
        let from = self.list.partition_point(|p| p.bounds.min.x < b.min.x - self.widest);
        self.list.iter().skip(from).take_while(move |p| p.bounds.min.x <= b.max.x).filter(move |p| p.bounds.intersects(&b))
    }

    /// `l` traced again from the objects it still has and the pieces around it, and linked to
    /// those that lie on it. The pieces on the loop come first: a boundary taken apart in place
    /// has the shape it had. Otherwise the loop has the shape they make now. `None` when they
    /// make none.
    ///
    /// `within`: for an island, the area of the outer loop, which the island is smaller than.
    pub(super) fn relink(&self, d: &Drawing, l: &HatchLoop, within: Option<f64>) -> Option<HatchLoop> {
        let near = Near::new(self, l, |_| true)?;
        near.in_place(d).or_else(|| near.trace(d, near.all.iter().map(|p| p.handle), gap_tolerance(d), within, false))
    }

    /// [`Self::relink`] for a loop that has no object: only to pieces the command added, and only
    /// where they have the loop's shape. A single closed object comes first ([`tie::outlines`]).
    fn link(&self, d: &Drawing, l: &HatchLoop) -> Option<HatchLoop> {
        let near = Near::new(self, l, |p| p.added)?;
        // A curve's box and that of its flattened loop differ by a little more than the outlines do.
        let far = near.eps + 5e-3 * (near.bounds.width() + near.bounds.height());
        let boxed = |p: &&&Piece| p.bounds.min.dist(near.bounds.min) <= far && p.bounds.max.dist(near.bounds.max) <= far;
        let whole = near.all.iter().filter(boxed).find(|p| d.entity(p.handle).is_some_and(|e| tie::outlines(d, e, l)));
        if let Some(p) = whole {
            return Some(HatchLoop { sources: vec![p.handle], ..l.clone() });
        }
        near.in_place(d).or_else(|| near.trace(d, near.all.iter().map(|p| p.handle), gap_tolerance(d), None, true))
    }
}

/// A loop and the pieces around it.
struct Near<'a> {
    pieces: &'a Pieces,
    l: &'a HatchLoop,
    outline: Vec<Vec2>,
    bounds: Bounds2,
    /// How far from the outline a point still lies on it.
    eps: f64,
    /// The pieces in reach that are not among the loop's own objects.
    all: Vec<&'a Piece>,
}

impl<'a> Near<'a> {
    fn new(pieces: &'a Pieces, l: &'a HatchLoop, wanted: impl Fn(&Piece) -> bool) -> Option<Self> {
        let bounds = Bounds2::from_points(outline_of(&l.vertices, 1e-3));
        if bounds.is_empty() || pieces.list.is_empty() {
            return None;
        }
        let eps = 1e-4 * (1.0 + bounds.width() + bounds.height());
        let own: HashSet<Handle> = l.sources.iter().copied().collect();
        let all: Vec<&Piece> = pieces.near(bounds.expand(eps)).filter(|p| wanted(p) && !own.contains(&p.handle)).collect();
        let outline = outline_of(&l.vertices, outline_tol(bounds));
        (!all.is_empty()).then_some(Near { pieces, l, outline, bounds, eps, all })
    }

    /// The loop from the pieces that lie on it, when they close it in the shape it had.
    fn in_place(&self, d: &Drawing) -> Option<HatchLoop> {
        let reach = self.bounds.expand(self.eps);
        let inside: Vec<Handle> = self.all.iter().filter(|p| reach.contains_box(&p.bounds)).map(|p| p.handle).collect();
        let curves = Curves::of(d, &inside, &[])?;
        let compared = curves.polys.iter().map(Vec::len).sum::<usize>().saturating_mul(2).saturating_mul(self.outline.len());
        self.pieces.spend(compared)?;
        let on = |p: Vec2| on_outline(&self.outline, p, self.eps);
        let mut off: HashSet<Handle> = HashSet::new();
        for (owner, poly) in curves.owners.iter().zip(&curves.polys) {
            if !off.contains(owner) && !(poly.iter().all(|q| on(*q)) && poly.windows(2).all(|w| matches!(w, [a, b] if on(a.mid(*b))))) {
                off.insert(*owner);
            }
        }
        self.trace(d, inside.into_iter().filter(|h| !off.contains(h)), 0.0, None, true)
    }

    /// The loop around the old one that `with` and the loop's own objects trace; `same`: only in
    /// the shape it had.
    fn trace(&self, d: &Drawing, with: impl Iterator<Item = Handle>, gap: f64, within: Option<f64>, same: bool) -> Option<HatchLoop> {
        let region = |h: &Handle| d.entity(*h).is_some_and(|e| matches!(e.kind, EntityKind::Region(_)));
        // A region's outline is all its loops at once, which never traces as one island.
        let mut pool: Vec<Handle> = self.l.sources.iter().copied().filter(|h| exists(d, *h) && (self.l.outer || !region(h))).collect();
        let own = pool.len();
        pool.extend(with);
        if pool.len() == own || pool.len() > MAX_SOURCES {
            return None;
        }
        let c = Curves::of(d, &pool, &[])?;
        let q = region::interior_point(&self.outline);
        let area = shoelace(&self.outline).abs();
        let fits = |pts: &[Vec2]| within.is_none_or(|w| shoelace(pts).abs() < w * (1.0 - 1e-6));
        let round = region::outline_edges(&c.polys, c.snap, gap);
        let face = q.and_then(|q| region::enclosing_loop_edges_gap(&c.polys, q, c.snap, gap));
        // Of the loops around the old one's inside point, the one nearest to it in size; when a cut
        // took that point away, the outline of what is left inside it.
        let off = |pts: &[Vec2]| (shoelace(pts).abs() - area).abs();
        let around = |pts: &[Vec2]| q.is_some_and(|q| point_in_polygon(pts, q));
        let left = |pts: &[Vec2]| region::interior_point(pts).is_some_and(|p| point_in_polygon(&self.outline, p));
        let (pts, edges) = [&face, &round]
            .into_iter()
            .flatten()
            .filter(|(pts, _)| fits(pts) && around(pts))
            .min_by(|a, b| off(&a.0).total_cmp(&off(&b.0)))
            .or_else(|| round.as_ref().filter(|(pts, _)| fits(pts) && left(pts)))?;
        let mut sources: Vec<Handle> = edges.iter().flatten().filter_map(|&i| c.owners.get(i).copied()).collect();
        sources.sort_unstable();
        sources.dedup();
        // An object that was there all along and only changed doesn't take a boundary's place alone.
        let takes = |h: &Handle| self.l.sources.contains(h) || self.all.iter().any(|p| p.added && p.handle == *h);
        if !sources.iter().any(takes) {
            return None;
        }
        let vertices: Vec<PolyVertex> = c.with_arcs(pts, edges);
        (!same || same_shape(&vertices, &self.l.vertices)).then(|| HatchLoop { vertices, sources, ..self.l.clone() })
    }
}

/// Draw a closed polyline around every loop of `h` that has no boundary object, on the hatch's
/// layer and at its height, and link the loop to it. `handle` is the hatch in `d`; the caller
/// writes `h` back to it. Returns how many were drawn, or `None` (and draws nothing) when a loop
/// can't be drawn or `room` is too small.
pub(crate) fn draw_boundaries(d: &mut Drawing, handle: Handle, h: &mut Hatch, room: usize) -> Option<usize> {
    let space = d.space_of(handle)?;
    let e = d.entity(handle)?;
    let (layer, extrusion) = (e.common.layer.clone(), e.common.extrusion);
    // The elevation runs along the hatch's normal; the polyline faces up (HATCHGENERATEBOUNDARY).
    let z = if extrusion.z < 0.0 { -h.elevation } else { h.elevation };
    let missing: Vec<&HatchLoop> = h.loops.iter().filter(|l| l.sources.is_empty()).collect();
    let drawable = |l: &HatchLoop| l.vertices.len() >= 2 && l.vertices.iter().all(|v| v.p.is_finite() && v.bulge.is_finite());
    if h.loops.is_empty() || missing.len() > room || !missing.iter().all(|l| drawable(l)) {
        return None;
    }
    let mut n = 0;
    for l in h.loops.iter_mut().filter(|l| l.sources.is_empty()) {
        let mut kind = lwpoly(l.vertices.clone(), true);
        if let EntityKind::LwPolyline(p) = &mut kind {
            p.elevation = z;
        }
        l.sources = vec![d.add(&space, Common { layer: layer.clone(), ..Common::default() }, kind).ok()?];
        n += 1;
    }
    h.associative = true;
    Some(n)
}

/// Carry out the `fixes` of one command and return what to say. `edited` is the space being drawn
/// in, the one block in which boundaries may be drawn.
pub(super) fn apply(d: &mut Drawing, before: &Drawing, edited: &Space, fixes: Vec<(Handle, Fix)>) -> Vec<String> {
    let (mut back, mut gone, mut left) = (Vec::new(), Vec::new(), Vec::new());
    let mut new: HashMap<String, Option<Pieces>> = HashMap::new();
    let mut room = MAX_DRAWN;
    for (handle, fix) in fixes {
        match fix {
            Fix::Set(h) => {
                let _ = d.modify_entity(handle, |e| e.kind = EntityKind::Hatch(h));
            }
            Fix::Back(h, extrusion) => {
                back.push(handle);
                let _ = d.modify_entity(handle, |e| {
                    e.kind = EntityKind::Hatch(h);
                    e.common.extrusion = extrusion;
                });
            }
            Fix::Delete => {
                gone.push(handle);
                d.remove_entity(handle);
            }
            Fix::Bind(mut h) => {
                let Some(space) = d.space_of(handle) else { continue };
                let elsewhere = matches!(space, Space::Block(_)) && space != *edited;
                // Written unbound into a block nobody is editing: generated, or part of a symbol.
                if elsewhere && !d.entity(handle).and_then(|e| as_hatch(e)).is_some_and(|h| h.associative) {
                    continue;
                }
                // Read before any boundary is drawn there, so none of those counts as arrived.
                let near = new.entry(format!("{space:?}")).or_insert_with(|| d.space(&space).map(|st| Pieces::of(before, d, st)));
                if let Some(near) = near {
                    for l in h.loops.iter_mut().filter(|l| l.sources.is_empty()) {
                        if let Some(linked) = near.link(d, l) {
                            *l = linked;
                        }
                    }
                }
                if h.loops.iter().all(|l| !l.sources.is_empty()) && !h.loops.is_empty() {
                    h.associative = true;
                } else if elsewhere {
                    detach(&mut h);
                } else if let Some(n) = draw_boundaries(d, handle, &mut h, room) {
                    room -= n;
                } else {
                    detach(&mut h);
                    left.push(handle);
                }
                if d.entity(handle).and_then(|e| as_hatch(e)) != Some(&h) {
                    let _ = d.modify_entity(handle, |e| e.kind = EntityKind::Hatch(h));
                }
            }
        }
    }
    let say = |hs: &[Handle], one: &str, many: &str| match hs {
        [] => None,
        [h] => Some(format!("Hatch {}: {one}", h.hex())),
        _ => Some(format!("{} hatches: {many}", hs.len())),
    };
    [
        say(&back, "a hatch cannot leave its boundary.", "a hatch cannot leave its boundary."),
        say(&gone, "its boundary is gone, so it was deleted.", "their boundaries are gone, so they were deleted."),
        say(&left, "no boundary could be drawn for it.", "no boundary could be drawn for them."),
    ]
    .into_iter()
    .flatten()
    .collect()
}
