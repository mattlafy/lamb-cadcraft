//! HATCHENFORCE: hatches stay tied to their boundaries (LAMB T564). With the setting on, the
//! after-command pass ([`super::assoc::update`]) asks here what becomes of a hatch that would
//! otherwise stop being associative:
//!
//! - moved, reshaped or lifted without its boundary: it goes back to where it was;
//! - its boundary taken apart, cut or joined: it is linked to the objects the command added or
//!   changed that close it again ([`Pieces`], LAMB T779), and to no others;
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

use cadcraft_doc::{Common, Drawing, Entity, EntityKind, EntityStore, Handle, Hatch, HatchLoop, Space, entity_bounds};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2, Vec3, point_in_polygon, region, shoelace};

use super::assoc::{Curves, MAX_SOURCES, changed, detach, exists, outline_of, same_shape};
use super::{gap_tolerance, on_outline, outline_tol, tie};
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

/// The objects of one space the command added or changed: the only ones a loop that lost its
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
}

impl<'a> Lazy<'a> {
    pub(super) fn new(before: &'a Drawing, after: &'a Drawing, store: &'a EntityStore) -> Self {
        Lazy { before, after, store, pieces: OnceCell::new() }
    }

    pub(super) fn get(&self) -> &Pieces {
        self.pieces.get_or_init(|| Pieces::of(self.before, self.after, self.store))
    }

    /// Whether every object of `l` is in the space of its hatch.
    pub(super) fn holds(&self, l: &HatchLoop) -> bool {
        l.sources.iter().all(|s| self.store.contains(*s))
    }
}

impl Pieces {
    fn of(before: &Drawing, d: &Drawing, store: &EntityStore) -> Self {
        let everywhere = Bounds2 { min: Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY), max: Vec2::new(f64::INFINITY, f64::INFINITY) };
        let mut list: Vec<Piece> = store
            .iter()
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
        self.pieces.budget.set(self.pieces.budget.get().checked_sub(compared)?);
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
