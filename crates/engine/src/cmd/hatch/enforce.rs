//! HATCHENFORCE: hatches stay tied to their boundaries (LAMB T564). With the setting on, the
//! after-command pass ([`super::assoc::update`]) asks here what becomes of a hatch that would
//! otherwise stop being associative:
//!
//! - moved, reshaped or lifted without its boundary: it goes back to where it was;
//! - its boundary erased, or no longer closed: it is deleted with it;
//! - a new hatch (a copy, a paste, an exploded block) without its boundary: it is linked to the
//!   objects that arrived with it where they trace its loops ([`link_arrived`]), and otherwise gets
//!   a boundary of its own ([`draw_boundaries`]).
//!
//! Boundaries are drawn only in model space, the layouts and the block being edited: a hatch in any
//! other block (an inserted symbol, a block a program generates) is left as it came. So are hatches
//! that were already unbound before the command.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cadcraft_doc::{Common, Drawing, Entity, EntityKind, Handle, Hatch, HatchLoop, Space, ViewportBounds, entity_bounds};
use cadcraft_geom::{Bounds2, Vec2, Vec3};

use super::assoc::{changed, detach, on_its_objects, outline_of};
use super::{object_polys, on_outline, outline_tol};
use crate::cmd::helpers::lwpoly;
use crate::cmd::props::elevation_of;

/// What is said when a hatch was asked to be non-associative.
pub(crate) const STAYS: &str = "HATCHENFORCE is on: the hatch stays associative.";

/// Upper bound on the boundary polylines drawn after one command.
const MAX_DRAWN: usize = 10_000;
/// Upper bound on the loop-with-object comparisons made after one command to link new hatches.
const MAX_COMPARED: usize = 5_000_000;
/// Upper bound on the objects one loop is linked to here.
const MAX_LINKED: usize = 4096;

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
fn height(e: &Entity) -> Option<f64> {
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

/// The objects of `space` the command added, with their boxes (hatches never are boundaries).
fn arrived(before: &Drawing, d: &Drawing, space: &Space) -> Vec<(Handle, Bounds2)> {
    let Some(store) = d.space(space) else { return Vec::new() };
    store
        .iter()
        .filter(|e| !matches!(e.kind, EntityKind::Hatch(_)) && before.entity(e.handle).is_none())
        .map(|e| (e.handle, entity_bounds(d, e, 0)))
        .filter(|(_, b)| !b.is_empty())
        .collect()
}

/// Link the loops of `h` that have no object to the `new` objects lying on them, where those trace
/// the loop: one closed object, or the lines and arcs it came apart into.
fn link_arrived(d: &Drawing, h: &mut Hatch, new: &[(Handle, Bounds2)], budget: &mut usize) {
    for l in h.loops.iter_mut().filter(|l| l.sources.is_empty()) {
        if *budget < new.len() {
            return;
        }
        *budget -= new.len();
        let lb = Bounds2::from_points(outline_of(&l.vertices, 1e-3));
        if lb.is_empty() {
            continue;
        }
        let tol = outline_tol(lb);
        let outline = outline_of(&l.vertices, tol);
        let eps = 1e-4 * (1.0 + lb.width() + lb.height());
        let on = |p: Vec2| on_outline(&outline, p, eps);
        let mut view = ViewportBounds::new(&[]);
        let sources: Vec<Handle> = new
            .iter()
            .filter(|(_, b)| b.min.x >= lb.min.x - eps && b.min.y >= lb.min.y - eps && b.max.x <= lb.max.x + eps && b.max.y <= lb.max.y + eps)
            .filter(|(s, _)| {
                d.entity(*s).is_some_and(|e| {
                    let polys = object_polys(d, e, &mut view, tol, lb);
                    !polys.is_empty() && polys.iter().all(|p| p.iter().all(|q| on(*q)) && p.windows(2).all(|w| matches!(w, [a, b] if on(a.mid(*b)))))
                })
            })
            .map(|(s, _)| *s)
            .take(MAX_LINKED)
            .collect();
        if sources.is_empty() {
            continue;
        }
        let linked = HatchLoop { sources, ..l.clone() };
        if on_its_objects(d, &linked, &[], &mut HashSet::new()) {
            *l = linked;
        }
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
    let mut new: HashMap<String, Vec<(Handle, Bounds2)>> = HashMap::new();
    let (mut compare, mut room) = (MAX_COMPARED, MAX_DRAWN);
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
                let near = new.entry(format!("{space:?}")).or_insert_with(|| arrived(before, d, &space));
                link_arrived(d, &mut h, near, &mut compare);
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
