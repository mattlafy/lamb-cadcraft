//! Pane relations (LAMB T323): what one VPORTS tile's LAMB view means in another's — the rotation
//! a plan pane takes so a section's cut line reads horizontal, where a point in one pane lands in
//! another (the crosshair), and where a locked pane re-centres when another pans. Registered into
//! the engine's slot ([`cadcraft_engine::panes::register_pane_relations`]) by
//! [`crate::register_providers`]; the canvas reads them through `Session::tile_rotations` /
//! `Session::tile_crosshairs`. Ports of the TS app's `computeMainRotation` and
//! `projectReferencePointToMain` (`referenceAlignment.ts`).
//!
//! A space maps to a view as the overlays do ([`crate::overlays::view_of`]): Model space, or a
//! block that is not a LAMB view, relates to nothing.

use cadcraft_doc::{Drawing, Space};
use cadcraft_engine::panes::{PaneMap, PaneRelations, register_pane_relations};
use cadcraft_geom::Vec2;
use lamb_core::derivation::alignment::{AlignmentBasis, compute_alignment_basis, plan_point_to_uv};
use lamb_core::derivation::projection::{Uz, plan_global_to_local_xy, vertical_local_to_uz, vertical_uz_to_local};
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::derivation::underlay::map_plan_vertical_center;
use lamb_core::geometry::Point2;
use lamb_core::geometry::intersect::infinite_line_intersect;
use lamb_core::geometry::point::{add2, normalize2, scale2, sub2};
use lamb_core::geometry::transform2d::world_to_local_dir2;

use crate::overlays::{view_id, view_of};
use crate::project::DrawingProject;

fn pt(v: Vec2) -> Point2 {
    Point2 { x: v.x, y: v.y }
}

fn vec(p: Point2) -> Vec2 {
    Vec2::new(p.x, p.y)
}

/// Both spaces' views, read from one `DrawingProject`.
fn with_views<T>(d: &Drawing, a: &Space, b: &Space, f: impl FnOnce(&DrawingProject<'_>, &ViewRef<'_>, &ViewRef<'_>) -> Option<T>) -> Option<T> {
    let (dp, ida) = view_of(d, a)?;
    let idb = view_id(b)?;
    let (va, vb) = (dp.view(ida)?, dp.view(idb)?);
    f(&dp, &va, &vb)
}

/// The cut line of `vertical` in global XY, when `vertical` is a placed vertical view and `plan` any
/// placed plan: always from the vertical view's own host, whichever plan is being shown.
fn cut_basis(dp: &DrawingProject<'_>, vertical: &ViewRef<'_>, plan: &ViewRef<'_>) -> Option<AlignmentBasis> {
    if plan.kind != ViewKind::Plan || plan.placement.is_none() {
        return None;
    }
    own_basis(dp, vertical)
}

/// The cut line of placed vertical view `vertical` in global XY, through its own placed host.
fn own_basis(dp: &DrawingProject<'_>, vertical: &ViewRef<'_>) -> Option<AlignmentBasis> {
    if vertical.kind != ViewKind::Vertical {
        return None;
    }
    let host = dp.view(vertical.host_view_id()?).filter(|h| h.placement.is_some())?;
    compute_alignment_basis(vertical, &host).ok()
}

/// The rotation (radians) of a pane showing placed plan `pane` so the cut line of `other`, a
/// vertical view placed on any plan, reads horizontal: the cut direction's angle in plan-local.
pub fn rotation(d: &Drawing, pane: &Space, other: &Space) -> Option<f64> {
    with_views(d, pane, other, |dp, plan, sec| {
        let basis = cut_basis(dp, sec, plan)?;
        let t = plan.transform()?;
        let local = world_to_local_dir2(t, basis.c_hat);
        Some(local.y.atan2(local.x))
    })
}

/// The unit direction in `view`'s local space of a step `(du, dz)` in (u, z) from `at`.
fn uz_dir(view: &ViewRef<'_>, at: Uz, du: f64, dz: f64) -> Vec2 {
    let a = vertical_uz_to_local(view, at);
    let b = vertical_uz_to_local(view, Uz { u: at.u + du, z: at.z + dz });
    vec(normalize2(sub2(b, a)))
}

/// `p` in `from`'s space, in `to`'s: vertical -> a placed plan is a point on the cut line; plan ->
/// a placed vertical is the vertical line at that `u` (a plan point has no z); vertical <->
/// vertical, whichever plans host them, is the point where the cut lines cross, at `p`'s z (a
/// horizontal line at that z when they are parallel). Anything else `None`.
pub fn map(d: &Drawing, from: &Space, to: &Space, p: Vec2) -> Option<PaneMap> {
    with_views(d, from, to, |dp, f, t| {
        let local = pt(p);
        if let Some(basis) = cut_basis(dp, f, t) {
            let u = vertical_local_to_uz(f, local).u;
            let g = add2(basis.origin_xy, scale2(basis.c_hat, u));
            return Some(PaneMap::Point(vec(plan_global_to_local_xy(t, g).ok()?)));
        }
        if let Some(basis) = cut_basis(dp, t, f) {
            let u = plan_point_to_uv(f, &basis, local).ok()?.x;
            let at = Uz { u, z: 0.0 };
            return Some(PaneMap::Line { through: vec(vertical_uz_to_local(t, at)), dir: uz_dir(t, at, 0.0, 1.0) });
        }
        if f.id != t.id {
            let (bf, bt) = (own_basis(dp, f)?, own_basis(dp, t)?);
            let z = vertical_local_to_uz(f, local).z;
            let hit = infinite_line_intersect(bt.origin_xy, add2(bt.origin_xy, bt.c_hat), bf.origin_xy, add2(bf.origin_xy, bf.c_hat));
            return Some(match hit {
                Some(hit) => PaneMap::Point(vec(vertical_uz_to_local(t, Uz { u: hit.t_a, z }))),
                None => {
                    let at = Uz { u: 0.0, z };
                    PaneMap::Line { through: vec(vertical_uz_to_local(t, at)), dir: uz_dir(t, at, 1.0, 0.0) }
                }
            });
        }
        None
    })
}

/// Camera lock: the centre `to`'s pane takes when `from`'s centres on `p`, given `to`'s previous
/// centre `to_prev` (lamb-core `map_plan_vertical_center`; plan <-> plan by global XY too). Two
/// vertical views that are not parallel share only Z: `p`'s z, at `to_prev`'s u (LAMB T765).
pub fn centre(d: &Drawing, from: &Space, p: Vec2, to: &Space, to_prev: Vec2) -> Option<Vec2> {
    with_views(d, from, to, |dp, f, t| {
        if let Some(c) = map_plan_vertical_center(dp, f, pt(p), t, pt(to_prev)).ok().flatten() {
            return Some(vec(c));
        }
        if f.id == t.id {
            return None;
        }
        own_basis(dp, f).and(own_basis(dp, t))?;
        let at = Uz { u: vertical_local_to_uz(t, pt(to_prev)).u, z: vertical_local_to_uz(f, pt(p)).z };
        Some(vec(vertical_uz_to_local(t, at)))
    })
}

/// Register [`rotation`], [`map`] and [`centre`] in the engine's pane-relations slot.
pub fn register() -> Result<(), &'static str> {
    register_pane_relations(PaneRelations { rotation, map, centre })
}
