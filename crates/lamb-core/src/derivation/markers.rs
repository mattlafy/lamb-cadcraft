//! Intersection markers, cut-line overlays and a view's cut plane through the solids (TS
//! `markers.ts`). All derived per view, never written into a view's entities.
//!
//! Seen markers (LAMB T720, `docs/01-core-concept/line-model-and-linking.md` §5b): an elevation
//! also marks the `u` of every straight plan segment it sees end-on, at its near end, so a line
//! drawn through one links to that segment. Only elevations carry them; sections are deferred.
//!
//! Crossing markers (LAMB T772): two vertical views whose cuts cross mark each other's lines on the
//! upright where they cross, so a sloped ceiling in one links to the level line it meets in the other.
//!
//! Below markers (LAMB T771, §5b "Plans see down"): a plan marks each upright line of a vertical view
//! that ends below its cut plane, a face it sees edge-on from above, on that view's cut line.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::js_to_fixed;
use super::projection::{
    Uz, VerticalBasis, plan_global_to_local_xy, plan_local_to_global_xy, project_to_u, vertical_basis, vertical_gaze_dir, vertical_local_to_uz,
    vertical_uz_to_local,
};
use super::read::{EntityRef, ProjectRead, ViewKind, ViewRef};
use super::resolve::{ProvenanceKind, resolve_seen_z};
use super::solids::SynthesizedSolid;
use super::synthesis::synthesize;
use crate::geometry::halfspace::{HalfSpace, section_polyhedron};
use crate::geometry::intersect::{
    IntersectionHit, crossing_angle_deg, infinite_line_intersect, intersect_segment_with_infinite_line, intersect_segments, tangent_at_hit,
};
use crate::geometry::point::{add2, cross2, dot2, normalize2, sub2};
use crate::geometry::polyline::{arc_from_bulge, closest_point_on_segment, point_at_param, resolved_segments};
use crate::geometry::tolerance::TOLERANCE;
use crate::geometry::transform2d::{world_to_local_dir2, world_to_local2};
use crate::geometry::triangulate::{point_in_loop, polygon_area_signed};
use crate::geometry::{Point2, Point3, ResolvedSegment};
use crate::model::{DrawingLayer, Id, LineRole, Placement, resolve_entity_role};

/// TS `intersectSegmentWithInfiniteLine` / `intersectSegments` default.
const INTERSECT_EPS: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerShape {
    Circle,
    Ellipse2,
    Ellipse5,
    /// A seen marker ([`compute_seen_markers_for_vertical_view`], [`compute_below_markers_for_plan_view`]);
    /// every other shape is a cut marker.
    Diamond,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    /// `{view_id}:{entity_id}:{seg_index}:{t_a.toFixed(6)}`, ids printed with `Id`'s `Display`.
    pub id: String,
    pub view_id: Id,
    pub source_entity_id: Id,
    pub source_view_id: Id,
    pub source_segment_index: usize,
    pub source_segment_param: f64,
    /// Position in `view_id`'s local 2D space.
    pub position: Point2,
    pub theta_deg: f64,
    pub shape: MarkerShape,
    pub filled: bool,
    pub assumed_z: bool,
}

fn shape_for_theta(theta_deg: f64) -> MarkerShape {
    if theta_deg >= TOLERANCE.marker_circle_min_deg {
        MarkerShape::Circle
    } else if theta_deg < TOLERANCE.marker_near_parallel_max_deg {
        MarkerShape::Ellipse5
    } else {
        MarkerShape::Ellipse2
    }
}

fn marker_id(view_id: Id, entity_id: Id, seg_index: usize, t_a: f64) -> String {
    format!("{}:{}:{}:{}", view_id, entity_id, seg_index, js_to_fixed(t_a, 6))
}

pub(super) fn plan_cut_elevation(view: &ViewRef<'_>) -> Option<f64> {
    match view.placement? {
        Placement::Plan { cut_elevation, .. } => Some(*cut_elevation),
        Placement::Vertical { .. } => None,
    }
}

/// `cut` or `seen` polylines: the lines that cross another view's plane.
fn crossing_role(doc: &impl ProjectRead, e: &EntityRef<'_>) -> Option<LineRole> {
    e.polyline.as_ref()?;
    match doc.role_of(e) {
        r @ (LineRole::Cut | LineRole::Seen) => Some(r),
        _ => None,
    }
}

/// A marker is filled when some link joins `entity` to an entity in `view` with its anchor on
/// `entity` within coincidence of the marker's source point `at` (in `entity`'s own view space),
/// whatever segment that anchor names — so a link on one segment of a closed loop's corner, or of
/// a line ending on a cut plane, fills the marker its neighbouring segment makes there too, in both
/// views (LAMB T514).
fn marker_filled(doc: &impl ProjectRead, entity: Id, segments: &[ResolvedSegment], view: Id, at: Point2) -> bool {
    doc.links_touching(entity).into_iter().any(|l| {
        [(&l.a, &l.b), (&l.b, &l.a)].into_iter().any(|(mine, other)| {
            mine.entity_id == entity
                && segments.get(mine.segment_index).is_some_and(|s| {
                    let p = point_at_param(s, mine.segment_param);
                    (p.x - at.x).hypot(p.y - at.y) <= TOLERANCE.coincidence_mm
                })
                && doc.entity_view_id(other.entity_id) == Some(view)
        })
    })
}

/// Markers in a placed vertical view where every placed plan view's `cut`/`seen` lines cross its
/// cut line (taken as an infinite line in plan).
pub fn compute_markers_for_vertical_view(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Result<Vec<Marker>, String> {
    let Some(transform) = view.transform() else { return Ok(Vec::new()) };
    let Some(host_view) = view.host_view_id().and_then(|h| doc.view(h)) else { return Ok(Vec::new()) };
    let basis = vertical_basis(view, &host_view)?;
    let cut_line_from = basis.origin_xy;
    let cut_line_to = Point2 { x: basis.origin_xy.x + basis.c_hat.x, y: basis.origin_xy.y + basis.c_hat.y };

    let mut markers = Vec::new();
    for other_view in doc.views() {
        if other_view.kind != ViewKind::Plan {
            continue;
        }
        let Some(cut_elevation) = plan_cut_elevation(&other_view) else { continue };
        for entity in doc.entities(other_view.id) {
            let Some(role) = crossing_role(doc, &entity) else { continue };
            let Some(poly) = entity.polyline.as_deref() else { continue };
            let segments = resolved_segments(poly);
            for seg in &segments {
                let global_seg = ResolvedSegment {
                    index: seg.index,
                    from: plan_local_to_global_xy(&other_view, seg.from)?,
                    to: plan_local_to_global_xy(&other_view, seg.to)?,
                    bulge: seg.bulge,
                };
                for hit in intersect_segment_with_infinite_line(&global_seg, cut_line_from, cut_line_to, INTERSECT_EPS) {
                    let theta_deg = crossing_angle_deg(tangent_at_hit(&global_seg, hit.t_a), basis.c_hat);
                    let (z, assumed_z) = if role == LineRole::Cut {
                        (cut_elevation, false)
                    } else {
                        let r = resolve_seen_z(doc, &entity, seg.index)?;
                        (r.z, r.provenance != ProvenanceKind::Authored)
                    };
                    let u = project_to_u(&basis, hit.point);
                    markers.push(Marker {
                        id: marker_id(view.id, entity.id, seg.index, hit.t_a),
                        view_id: view.id,
                        source_entity_id: entity.id,
                        source_view_id: other_view.id,
                        source_segment_index: seg.index,
                        source_segment_param: hit.t_a,
                        position: world_to_local2(transform, Point2 { x: u, y: z }),
                        theta_deg,
                        shape: shape_for_theta(theta_deg),
                        filled: marker_filled(doc, entity.id, &segments, view.id, point_at_param(seg, hit.t_a)),
                        assumed_z,
                    });
                }
            }
        }
    }
    Ok(markers)
}

/// Markers in a placed plan view where every placed vertical view's `cut`/`seen` lines cross the
/// plan's horizontal cut plane.
pub fn compute_markers_for_plan_view(doc: &impl ProjectRead, plan_view: &ViewRef<'_>) -> Result<Vec<Marker>, String> {
    let Some(cut_elevation) = plan_cut_elevation(plan_view) else { return Ok(Vec::new()) };
    let mut markers = Vec::new();
    for other_view in doc.views() {
        if other_view.kind != ViewKind::Vertical || other_view.placement.is_none() {
            continue;
        }
        let Some(host_view) = other_view.host_view_id().and_then(|h| doc.view(h)) else { continue };
        let basis = vertical_basis(&other_view, &host_view)?;

        for entity in doc.entities(other_view.id) {
            if crossing_role(doc, &entity).is_none() {
                continue;
            }
            let Some(poly) = entity.polyline.as_deref() else { continue };
            let segments = resolved_segments(poly);
            for seg in &segments {
                let seg_uz = segment_uz(&other_view, seg);
                for hit in level_hits(&seg_uz, cut_elevation) {
                    let theta_deg = crossing_angle_deg(tangent_at_hit(&seg_uz, hit.t_a), Point2 { x: 1.0, y: 0.0 });
                    let u = hit.point.x;
                    let global_xy = Point2 { x: basis.origin_xy.x + u * basis.c_hat.x, y: basis.origin_xy.y + u * basis.c_hat.y };
                    markers.push(Marker {
                        id: marker_id(plan_view.id, entity.id, seg.index, hit.t_a),
                        view_id: plan_view.id,
                        source_entity_id: entity.id,
                        source_view_id: other_view.id,
                        source_segment_index: seg.index,
                        source_segment_param: hit.t_a,
                        position: plan_global_to_local_xy(plan_view, global_xy)?,
                        theta_deg,
                        shape: shape_for_theta(theta_deg),
                        filled: marker_filled(doc, entity.id, &segments, plan_view.id, point_at_param(seg, hit.t_a)),
                        assumed_z: false,
                    });
                }
            }
        }
    }
    Ok(markers)
}

/// A segment of a vertical view with (u, z) as its x and y.
fn segment_uz(view: &ViewRef<'_>, seg: &ResolvedSegment) -> ResolvedSegment {
    let uz = |p: Point2| {
        let Uz { u, z } = vertical_local_to_uz(view, p);
        Point2 { x: u, y: z }
    };
    ResolvedSegment { from: uz(seg.from), to: uz(seg.to), ..*seg }
}

/// Where a segment in (u, z) crosses the height `z`.
fn level_hits(seg: &ResolvedSegment, z: f64) -> Vec<IntersectionHit> {
    // A horizontal test segment padded well past this segment's own u-range, so any crossing lands
    // inside it.
    let (u_min, u_max) = (seg.from.x.min(seg.to.x), seg.from.x.max(seg.to.x));
    let pad = 1f64.max(u_max - u_min);
    let level = ResolvedSegment { index: 0, from: Point2 { x: u_min - pad, y: z }, to: Point2 { x: u_max + pad, y: z }, bulge: 0.0 };
    intersect_segments(seg, &level, INTERSECT_EPS)
}

/// How far a placed plan sees below its cut plane (LAMB T771, §5b "How far down").
pub(super) struct SightBelow<'p> {
    plan: ViewRef<'p>,
    cut: f64,
    floor: f64,
    /// The floor of the next placed plan below; `None` when this is the lowest.
    lower_floor: Option<f64>,
    /// The plan's closed `seen` outlines, in its local space.
    openings: Vec<Vec<ResolvedSegment>>,
}

impl<'p> SightBelow<'p> {
    /// `None` for a view that is not a placed plan, or whose level is missing: with no floor drawn
    /// there is nothing to measure the sight by.
    pub(super) fn of(doc: &'p impl ProjectRead, plan: &ViewRef<'p>) -> Option<Self> {
        let floor_of = |v: &ViewRef<'_>| match v.placement? {
            Placement::Plan { level_id, .. } => doc.level(*level_id).map(|l| l.floor_elevation.value),
            Placement::Vertical { .. } => None,
        };
        let (cut, floor) = (plan_cut_elevation(plan)?, floor_of(plan)?);
        let below = |z: &f64| *z < floor - TOLERANCE.coincidence_mm;
        let openings = doc
            .entities(plan.id)
            .filter(|e| doc.role_of(e) == LineRole::Seen)
            .filter_map(|e| e.polyline.as_deref().filter(|p| p.closed).map(resolved_segments))
            .collect();
        Some(SightBelow {
            plan: *plan,
            cut,
            floor,
            lower_floor: doc.views().filter_map(|v| floor_of(&v)).filter(below).max_by(f64::total_cmp),
            openings,
        })
    }

    /// Whether the plan sees down to height `z` at `at` (its local space). A face that only reaches a
    /// floor from below is hidden by it.
    fn reaches(&self, z: f64, at: Point2) -> bool {
        let above = |floor: f64| z > floor + TOLERANCE.coincidence_mm;
        above(self.floor) || (self.lower_floor.is_none_or(above) && self.openings.iter().any(|o| outline_contains(o, at)))
    }

    /// The below markers `entity` of the vertical view `view` makes in the plan, the highest first, so
    /// that where two faces of one line stand over each other the one on top is met first.
    pub(super) fn markers_of(
        &self,
        doc: &impl ProjectRead,
        view: &ViewRef<'_>,
        basis: &VerticalBasis,
        entity: &EntityRef<'_>,
    ) -> Result<Vec<Marker>, String> {
        if crossing_role(doc, entity).is_none() {
            return Ok(Vec::new());
        }
        let Some(poly) = entity.polyline.as_deref() else { return Ok(Vec::new()) };
        let segments = resolved_segments(poly);
        let mut found: Vec<(f64, Marker)> = Vec::new();
        for seg in segments.iter().filter(|s| s.bulge == 0.0) {
            let seg_uz = segment_uz(view, seg);
            let theta_deg = crossing_angle_deg(sub2(seg_uz.to, seg_uz.from), Point2 { x: 1.0, y: 0.0 });
            let (t, top) = if seg_uz.from.y > seg_uz.to.y { (0.0, seg_uz.from) } else { (1.0, seg_uz.to) };
            if theta_deg < TOLERANCE.marker_circle_min_deg || top.y > self.cut || !level_hits(&seg_uz, self.cut).is_empty() {
                continue;
            }
            let global_xy = Point2 { x: basis.origin_xy.x + top.x * basis.c_hat.x, y: basis.origin_xy.y + top.x * basis.c_hat.y };
            let position = plan_global_to_local_xy(&self.plan, global_xy)?;
            if !self.reaches(top.y, position) {
                continue;
            }
            found.push((
                top.y,
                Marker {
                    id: marker_id(self.plan.id, entity.id, seg.index, t),
                    view_id: self.plan.id,
                    source_entity_id: entity.id,
                    source_view_id: view.id,
                    source_segment_index: seg.index,
                    source_segment_param: t,
                    position,
                    theta_deg,
                    shape: MarkerShape::Diamond,
                    filled: marker_filled(doc, entity.id, &segments, self.plan.id, point_at_param(seg, t)),
                    assumed_z: false,
                },
            ));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(found.into_iter().map(|(_, m)| m).collect())
    }
}

/// Whether the closed outline `segments` holds `p`, on its boundary (within `coincidence_mm`) or inside.
fn outline_contains(segments: &[ResolvedSegment], p: Point2) -> bool {
    if segments.iter().any(|s| closest_point_on_segment(s, p).distance <= TOLERANCE.coincidence_mm) {
        return true;
    }
    // `p` is further than the tolerance from every arc here, so chords that stay within half of it
    // answer exactly.
    let corners: Vec<Point2> = segments
        .iter()
        .flat_map(|s| {
            let chords = arc_from_bulge(s.from, s.to, s.bulge).map_or(1, |arc| {
                let half_step = (1.0 - TOLERANCE.coincidence_mm / (2.0 * arc.radius)).clamp(0.0, 1.0).acos();
                (2.0 * s.bulge.abs().atan() / half_step).ceil().max(1.0) as usize
            });
            (0..chords).map(move |i| point_at_param(s, i as f64 / chords as f64))
        })
        .collect();
    point_in_loop(&corners, p)
}

/// Below markers in a placed plan (LAMB T771, §5b "Plans see down"): one on a vertical view's cut line
/// at every upright, straight `cut`/`seen` line of it whose upper end is under the plan's cut plane
/// and in its sight ([`SightBelow`]). Its source param is that upper end, whose height a `seen` line
/// linked there takes. Empty for any other view.
pub fn compute_below_markers_for_plan_view(doc: &impl ProjectRead, plan_view: &ViewRef<'_>) -> Result<Vec<Marker>, String> {
    let Some(plan) = doc.view(plan_view.id) else { return Ok(Vec::new()) };
    let Some(sight) = SightBelow::of(doc, &plan) else { return Ok(Vec::new()) };
    let mut markers = Vec::new();
    for view in doc.views() {
        if view.kind != ViewKind::Vertical || view.placement.is_none() {
            continue;
        }
        let Some(host_view) = view.host_view_id().and_then(|h| doc.view(h)) else { continue };
        let basis = vertical_basis(&view, &host_view)?;
        for entity in doc.entities(view.id) {
            markers.extend(sight.markers_of(doc, &view, &basis, &entity)?);
        }
    }
    Ok(markers)
}

/// Where the infinite line of a vertical view's cut crosses a plan segment, both in project-global XY.
fn cut_hits(basis: &VerticalBasis, seg: &ResolvedSegment) -> Vec<IntersectionHit> {
    let along = Point2 { x: basis.origin_xy.x + basis.c_hat.x, y: basis.origin_xy.y + basis.c_hat.y };
    intersect_segment_with_infinite_line(seg, basis.origin_xy, along, INTERSECT_EPS)
}

/// The near end (param 0 or 1) an elevation sees a straight plan segment at, and its angle to the
/// cut line; `None` when it has no seen marker ([`compute_seen_markers_for_vertical_view`]).
fn seen_end(basis: &VerticalBasis, seg: &ResolvedSegment) -> Option<(f64, f64)> {
    let theta_deg = crossing_angle_deg(sub2(seg.to, seg.from), basis.c_hat);
    if !cut_hits(basis, seg).is_empty() || theta_deg < TOLERANCE.marker_circle_min_deg {
        return None;
    }
    let gaze = vertical_gaze_dir(basis.c_hat, basis.flipped);
    let depth = |p: Point2| dot2(sub2(p, basis.origin_xy), gaze);
    let (d_from, d_to) = (depth(seg.from), depth(seg.to));
    let (t, near) = if d_from <= d_to { (0.0, d_from) } else { (1.0, d_to) };
    (near > TOLERANCE.coincidence_mm).then_some((t, theta_deg))
}

/// The u where vertical view `view` marks a straight plan segment (project-global XY): its crossing
/// with the cut line, or for an elevation its seen near end. `None`: no marker.
pub(super) fn marked_u(view: &ViewRef<'_>, basis: &VerticalBasis, seg: &ResolvedSegment) -> Option<f64> {
    if let Some(hit) = cut_hits(basis, seg).first() {
        return Some(project_to_u(basis, hit.point));
    }
    let (t, _) = seen_end(basis, seg).filter(|_| view.elevation)?;
    Some(project_to_u(basis, if t == 0.0 { seg.from } else { seg.to }))
}

/// Seen markers in a placed elevation (LAMB T720, §5b): one at the near end of every straight plan
/// `cut`/`seen` segment that does not reach the cut line, points away from it within
/// `marker_circle_min_deg` of the gaze, and lies in front of the view. Empty for any other view —
/// sections are deferred.
pub fn compute_seen_markers_for_vertical_view(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Result<Vec<Marker>, String> {
    if !view.elevation {
        return Ok(Vec::new());
    }
    let Some(transform) = view.transform() else { return Ok(Vec::new()) };
    let Some(host_view) = view.host_view_id().and_then(|h| doc.view(h)) else { return Ok(Vec::new()) };
    let basis = vertical_basis(view, &host_view)?;

    let mut markers = Vec::new();
    for other_view in doc.views() {
        if other_view.kind != ViewKind::Plan {
            continue;
        }
        let Some(cut_elevation) = plan_cut_elevation(&other_view) else { continue };
        for entity in doc.entities(other_view.id) {
            let Some(role) = crossing_role(doc, &entity) else { continue };
            let Some(poly) = entity.polyline.as_deref() else { continue };
            let segments = resolved_segments(poly);
            for seg in &segments {
                if seg.bulge != 0.0 {
                    continue;
                }
                let global_seg = ResolvedSegment {
                    index: seg.index,
                    from: plan_local_to_global_xy(&other_view, seg.from)?,
                    to: plan_local_to_global_xy(&other_view, seg.to)?,
                    bulge: 0.0,
                };
                let Some((t, theta_deg)) = seen_end(&basis, &global_seg) else { continue };
                let end = if t == 0.0 { global_seg.from } else { global_seg.to };
                let (z, assumed_z) = if role == LineRole::Cut {
                    (cut_elevation, false)
                } else {
                    let r = resolve_seen_z(doc, &entity, seg.index)?;
                    (r.z, r.provenance != ProvenanceKind::Authored)
                };
                let u = project_to_u(&basis, end);
                markers.push(Marker {
                    id: marker_id(view.id, entity.id, seg.index, t),
                    view_id: view.id,
                    source_entity_id: entity.id,
                    source_view_id: other_view.id,
                    source_segment_index: seg.index,
                    source_segment_param: t,
                    position: world_to_local2(transform, Point2 { x: u, y: z }),
                    theta_deg,
                    shape: MarkerShape::Diamond,
                    filled: marker_filled(doc, entity.id, &segments, view.id, point_at_param(seg, t)),
                    assumed_z,
                });
            }
        }
    }
    Ok(markers)
}

/// Where a segment of a vertical view (its local space) crosses the upright at `u` in that view: per
/// crossing, the param along the segment, its z, and its angle to the upright in degrees. A line that
/// runs along the upright has none.
pub(super) fn upright_hits(view: &ViewRef<'_>, u: f64, seg: &ResolvedSegment) -> Vec<(f64, f64, f64)> {
    let seg = segment_uz(view, seg);
    let up = Point2 { x: 0.0, y: 1.0 };
    intersect_segment_with_infinite_line(&seg, Point2 { x: u, y: 0.0 }, Point2 { x: u, y: 1.0 }, INTERSECT_EPS)
        .into_iter()
        .map(|hit| (hit.t_a, hit.point.y, crossing_angle_deg(tangent_at_hit(&seg, hit.t_a), up)))
        .filter(|(_, _, theta_deg)| *theta_deg > TOLERANCE.angle_deg)
        .collect()
}

/// Crossing markers in a placed vertical view (LAMB T772): one at the height of every `cut`/`seen`
/// line of each vertical view whose cut crosses this one's, where that line passes the crossing
/// ([`cut_crossing`]). Empty for any other view.
pub fn compute_crossing_markers_for_vertical_view(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Result<Vec<Marker>, String> {
    let mut markers = Vec::new();
    for (other_view, _, at) in crossing_views(doc, view) {
        for entity in doc.entities(other_view.id) {
            if crossing_role(doc, &entity).is_none() {
                continue;
            }
            let Some(poly) = entity.polyline.as_deref() else { continue };
            let segments = resolved_segments(poly);
            for seg in &segments {
                for (t, z, theta_deg) in upright_hits(&other_view, at.t_b, seg) {
                    markers.push(Marker {
                        id: marker_id(view.id, entity.id, seg.index, t),
                        view_id: view.id,
                        source_entity_id: entity.id,
                        source_view_id: other_view.id,
                        source_segment_index: seg.index,
                        source_segment_param: t,
                        position: vertical_uz_to_local(view, Uz { u: at.t_a, z }),
                        theta_deg,
                        shape: shape_for_theta(theta_deg),
                        filled: marker_filled(doc, entity.id, &segments, view.id, point_at_param(seg, t)),
                        assumed_z: false,
                    });
                }
            }
        }
    }
    Ok(markers)
}

/// The markers a line in `view_id` links through: [`compute_markers_for_view`] plus an
/// elevation's seen markers (LAMB T720, §5b; sections are deferred), the crossing markers of a
/// vertical view (LAMB T772) and a plan's below markers (LAMB T771): what a view draws, snaps to,
/// links and reviews.
pub fn compute_link_markers_for_view(doc: &impl ProjectRead, view_id: Id) -> Result<Vec<Marker>, String> {
    let mut markers = compute_markers_for_view(doc, view_id)?;
    let Some(view) = doc.view(view_id) else { return Ok(markers) };
    match view.kind {
        ViewKind::Vertical => {
            markers.extend(compute_seen_markers_for_vertical_view(doc, &view)?);
            markers.extend(compute_crossing_markers_for_vertical_view(doc, &view)?);
        }
        ViewKind::Plan => markers.extend(compute_below_markers_for_plan_view(doc, &view)?),
        ViewKind::Detail => {}
    }
    Ok(markers)
}

/// Dispatches on the view's kind; empty for an unknown or detail view.
pub fn compute_markers_for_view(doc: &impl ProjectRead, view_id: Id) -> Result<Vec<Marker>, String> {
    let Some(view) = doc.view(view_id) else { return Ok(Vec::new()) };
    match view.kind {
        ViewKind::Vertical => compute_markers_for_vertical_view(doc, &view),
        ViewKind::Plan => compute_markers_for_plan_view(doc, &view),
        ViewKind::Detail => Ok(Vec::new()),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutLineOverlay {
    pub view_id: Id,
    pub source_view_id: Id,
    pub name: String,
    pub from: Point2,
    pub to: Point2,
    /// Unit vector in `view_id`'s local space: `vertical_gaze_dir` rotated by this view's placement.
    pub gaze_dir: Point2,
}

/// Every placed vertical view's cut line, projected into a placed plan view's local coords.
pub fn compute_cut_lines_for_view(doc: &impl ProjectRead, view_id: Id) -> Result<Vec<CutLineOverlay>, String> {
    let Some(view) = doc.view(view_id) else { return Ok(Vec::new()) };
    let Some(transform) = view.transform().filter(|_| view.kind == ViewKind::Plan) else { return Ok(Vec::new()) };

    let mut overlays = Vec::new();
    for other_view in doc.views() {
        if other_view.kind != ViewKind::Vertical || other_view.placement.is_none() {
            continue;
        }
        let Some(host_view) = other_view.host_view_id().and_then(|h| doc.view(h)) else { continue };
        if host_view.kind != ViewKind::Plan || host_view.placement.is_none() {
            continue;
        }
        let Some(cut_line) = other_view.cut_line() else { continue };
        let Some(seg) = cut_line.segments.first() else { continue };

        let from_global = plan_local_to_global_xy(&host_view, cut_line.start)?;
        let to_global = plan_local_to_global_xy(&host_view, seg.to)?;
        let gaze_global = vertical_gaze_dir(normalize2(sub2(to_global, from_global)), other_view.flipped());
        overlays.push(CutLineOverlay {
            view_id: view.id,
            source_view_id: other_view.id,
            name: other_view.name.to_owned(),
            from: plan_global_to_local_xy(&view, from_global)?,
            to: plan_global_to_local_xy(&view, to_global)?,
            gaze_dir: world_to_local_dir2(transform, gaze_global),
        });
    }
    Ok(overlays)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanCutLineOverlay {
    pub view_id: Id,
    pub source_view_id: Id,
    pub name: String,
    /// Y in the vertical view's local 2D space: the plan's cut elevation through its transform.
    pub local_y: f64,
}

/// Every placed plan view's cut elevation, projected into a placed vertical view's local Z.
pub fn compute_plan_cut_lines_for_view(doc: &impl ProjectRead, view_id: Id) -> Vec<PlanCutLineOverlay> {
    let Some(view) = doc.view(view_id) else { return Vec::new() };
    if view.kind != ViewKind::Vertical || view.placement.is_none() {
        return Vec::new();
    }
    doc.views()
        .filter(|v| v.kind == ViewKind::Plan)
        .filter_map(|other| {
            let z = plan_cut_elevation(&other)?;
            Some(PlanCutLineOverlay {
                view_id: view.id,
                source_view_id: other.id,
                name: other.name.to_owned(),
                local_y: vertical_uz_to_local(&view, Uz { u: 0.0, z }).y,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerticalCutLineOverlay {
    pub view_id: Id,
    pub source_view_id: Id,
    pub name: String,
    /// X in the vertical view's local 2D space: the crossing's `u` through its transform.
    pub local_x: f64,
    /// Which way the crossing view looks in this one: `1.0` toward +u, `-1.0` toward -u.
    pub gaze_x: f64,
}

/// A placed vertical view's cut segment in project-global XY; `None` unless its host is a placed
/// plan, the condition for its cut line to show in any plan ([`compute_cut_lines_for_view`]).
fn placed_cut(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Option<VerticalBasis> {
    if view.kind != ViewKind::Vertical {
        return None;
    }
    let host = doc.view(view.host_view_id()?).filter(|h| h.kind == ViewKind::Plan && h.placement.is_some())?;
    vertical_basis(view, &host).ok()
}

/// Where two vertical views' cut segments cross in project-global XY: `t_a` is the crossing's `u` in
/// `mine`, `t_b` in `theirs`. `None` for parallel cuts and for segments that stop short of each other
/// by more than `coincidence_mm`.
pub(super) fn cut_crossing(mine: &VerticalBasis, theirs: &VerticalBasis) -> Option<IntersectionHit> {
    if cross2(mine.c_hat, theirs.c_hat).abs() <= TOLERANCE.angle_deg.to_radians().sin() {
        return None;
    }
    let within = |t: f64, len: f64| (-TOLERANCE.coincidence_mm..=len + TOLERANCE.coincidence_mm).contains(&t);
    // Both directions are unit vectors, so the parameters are millimetres along each cut.
    infinite_line_intersect(mine.origin_xy, add2(mine.origin_xy, mine.c_hat), theirs.origin_xy, add2(theirs.origin_xy, theirs.c_hat))
        .filter(|hit| within(hit.t_a, mine.length_mm) && within(hit.t_b, theirs.length_mm))
}

/// Every other placed vertical view whose cut crosses `view`'s, whichever plans host them, with its
/// basis and the crossing (`t_a` in `view`).
fn crossing_views<'d>(doc: &'d impl ProjectRead, view: &ViewRef<'_>) -> Vec<(ViewRef<'d>, VerticalBasis, IntersectionHit)> {
    let Some(mine) = placed_cut(doc, view) else { return Vec::new() };
    doc.views()
        .filter(|v| v.id != view.id)
        .filter_map(|other| {
            let theirs = placed_cut(doc, &other)?;
            let hit = cut_crossing(&mine, &theirs)?;
            Some((other, theirs, hit))
        })
        .collect()
}

/// Every other placed vertical view whose cut segment crosses this placed vertical view's, both in
/// project-global XY and whichever plans host them, as the vertical line at the crossing's `u`
/// (LAMB T765). Segments that stop short of each other by more than `coincidence_mm` and parallel
/// cuts give nothing.
pub fn compute_vertical_cut_lines_for_view(doc: &impl ProjectRead, view_id: Id) -> Vec<VerticalCutLineOverlay> {
    let Some(view) = doc.view(view_id) else { return Vec::new() };
    let Some(mine) = placed_cut(doc, &view) else { return Vec::new() };
    crossing_views(doc, &view)
        .into_iter()
        .map(|(other, theirs, hit)| VerticalCutLineOverlay {
            view_id: view.id,
            source_view_id: other.id,
            name: other.name.to_owned(),
            local_x: vertical_uz_to_local(&view, Uz { u: hit.t_a, z: 0.0 }).x,
            gaze_x: dot2(vertical_gaze_dir(theirs.c_hat, theirs.flipped), mine.c_hat).signum(),
        })
        .collect()
}

pub fn is_near_marker(marker: &Marker, point: Point2, tolerance_mm: f64) -> bool {
    (marker.position.x - point.x).hypot(marker.position.y - point.y) <= tolerance_mm
}

pub fn entity_role_participates_3d(layers: &[DrawingLayer], role: LineRole, layer_id: &str) -> bool {
    matches!(resolve_entity_role(layers, role, layer_id), LineRole::Cut | LineRole::Seen | LineRole::Datum)
}

// ------------------------------------------------------- a view's cut plane through the solids --

/// Where a placed view's cut plane slices a solid. Derived, never authored.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedSolidCut {
    /// `{view_id}:solidcut:{n}`.
    pub id: String,
    pub view_id: Id,
    pub source_entity_ids: Vec<Id>,
    /// The solid's own provenance.
    pub provenance: ProvenanceKind,
    /// Closed loop in the view's local 2D space, first vertex not repeated, wound CCW: one boundary
    /// of the solid's cross-section (an outer outline or a hole's), not its convex hull (T542).
    #[serde(rename = "loop")]
    pub loop_: Vec<Point2>,
    /// This loop's index among its solid's loops in this view, largest first; 0 for a solid the
    /// plane cuts in one piece. Fork-only (T542).
    #[serde(skip_serializing_if = "is_zero")]
    pub piece: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Prefix of an `ai_origin.proposal_id` that a solid-cut sweep materialised.
pub const SOLID_CUT_PROPOSAL_PREFIX: &str = "solidcut:";

/// How a point on a view's cut plane maps back into the view's local 2D.
pub(super) enum ToLocal<'a> {
    Plan(ViewRef<'a>),
    Vertical(ViewRef<'a>, VerticalBasis),
}

impl ToLocal<'_> {
    pub(super) fn map(&self, p: Point3) -> Result<Point2, String> {
        match self {
            ToLocal::Plan(view) => plan_global_to_local_xy(view, Point2 { x: p.x, y: p.y }),
            ToLocal::Vertical(view, basis) => Ok(vertical_uz_to_local(view, Uz { u: project_to_u(basis, Point2 { x: p.x, y: p.y }), z: p.z })),
        }
    }
}

/// The plane a placed view slices the 3D with, in global 3D; `None` for a floating or detail view, and
/// for a ceiling plan, which shows none of it.
pub(super) fn cut_plane_for_view<'a>(doc: &'a impl ProjectRead, view: ViewRef<'a>) -> Result<Option<(HalfSpace, ToLocal<'a>)>, String> {
    match view.kind {
        ViewKind::Plan => {
            let Some(d) = plan_cut_elevation(&view).filter(|_| !view.ceiling) else { return Ok(None) };
            Ok(Some((HalfSpace { n: Point3 { x: 0.0, y: 0.0, z: 1.0 }, d }, ToLocal::Plan(view))))
        }
        ViewKind::Vertical => {
            if view.placement.is_none() {
                return Ok(None);
            }
            let Some(host_view) = view.host_view_id().and_then(|h| doc.view(h)) else { return Ok(None) };
            if host_view.kind == ViewKind::Plan && host_view.placement.is_none() {
                return Ok(None);
            }
            let basis = vertical_basis(&view, &host_view)?;
            // The vertical plane containing the cut line; `flipped` never moves a plane.
            let n = Point3 { x: -basis.c_hat.y, y: basis.c_hat.x, z: 0.0 };
            let d = n.x * basis.origin_xy.x + n.y * basis.origin_xy.y;
            Ok(Some((HalfSpace { n, d }, ToLocal::Vertical(view, basis))))
        }
        ViewKind::Detail => Ok(None),
    }
}

/// Every solid this view's cut plane passes through, as a closed loop in the view's local 2D.
/// `solids` defaults to a full [`synthesize`].
pub fn compute_solid_cuts_for_view(doc: &impl ProjectRead, view_id: Id, solids: Option<&[SynthesizedSolid]>) -> Result<Vec<DerivedSolidCut>, String> {
    let Some(view) = doc.view(view_id) else { return Ok(Vec::new()) };
    let Some((plane, to_local)) = cut_plane_for_view(doc, view)? else { return Ok(Vec::new()) };

    let own_entity_ids: HashSet<Id> = doc.entities(view_id).map(|e| e.id).collect();
    let synthesized;
    let solids = match solids {
        Some(s) => s,
        None => {
            synthesized = synthesize(doc)?.solids;
            &synthesized[..]
        }
    };

    let mut cuts: Vec<DerivedSolidCut> = Vec::new();
    for solid in solids {
        // A view never derives its own shape back out of the solid it made.
        if solid.entity_ids.iter().any(|id| own_entity_ids.contains(id)) {
            continue;
        }
        // Nor does a solid built from a previous sweep's materialised cut entity.
        let from_sweep = solid
            .entity_ids
            .iter()
            .any(|id| doc.entity(*id).and_then(|e| e.ai_origin).is_some_and(|o| o.proposal_id.starts_with(SOLID_CUT_PROPOSAL_PREFIX)));
        if from_sweep {
            continue;
        }

        for (piece, loop3) in section_polyhedron(&solid.faces, plane).into_iter().enumerate() {
            let mut loop_ = loop3.into_iter().map(|p| to_local.map(p)).collect::<Result<Vec<_>, _>>()?;
            if polygon_area_signed(&loop_) < 0.0 {
                loop_.reverse();
            }
            cuts.push(DerivedSolidCut {
                id: format!("{}:solidcut:{}", view_id, cuts.len()),
                view_id,
                source_entity_ids: solid.entity_ids.clone(),
                provenance: solid.provenance,
                loop_,
                piece,
            });
        }
    }
    Ok(cuts)
}

#[cfg(test)]
mod floor_cut_tests {
    //! LAMB T849: a new plan cuts 1200 above its level's floor, and its links to sections are there.
    //! LAMB T516: an unlinked wall spans floor → floor + 2700 wherever the plan cuts, and in a plan cut
    //! at its floor a section's wall lines drawn from the floor up end on the cut plane and link there.
    use super::*;
    use crate::geometry::transform2d::IDENTITY_TRANSFORM;
    use crate::geometry::{PolySegment, Polyline2};
    use crate::model::{
        AnyView, DEFAULT_CUT_HEIGHT_MM, DrawingEntity, EntityGeometry, Field, Level, PlanView, Project, Provenance, VerticalIntent, VerticalView,
        empty_project,
    };

    const PLAN: Id = Id(10);
    const SEC: Id = Id(20);
    const LEVEL: Id = Id(5);
    const FLOOR: f64 = 3000.0;

    fn pl(pts: &[(f64, f64)], closed: bool) -> Polyline2 {
        Polyline2 {
            start: Point2 { x: pts[0].0, y: pts[0].1 },
            segments: pts[1..].iter().map(|&(x, y)| PolySegment { to: Point2 { x, y }, bulge: 0.0, corner_at_to: None }).collect(),
            closed,
        }
    }

    fn ent(id: u64, view_id: Id, layer: &str, geometry: Polyline2) -> DrawingEntity {
        DrawingEntity {
            id: Id(id),
            view_id,
            role: LineRole::Cut,
            layer_id: layer.into(),
            geometry: EntityGeometry::Polyline { geometry },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        }
    }

    /// A plan placed on a level at +3000 with the default cut height, and a section along plan
    /// y = 0 (identity transforms: section local = (u, z)).
    fn project(plan: Vec<DrawingEntity>, sec: Vec<DrawingEntity>) -> Project {
        project_cut(plan, sec, pl(&[(0.0, 0.0), (5000.0, 0.0)], false))
    }

    /// The top of the plan's storey: the floor of the empty plan above it.
    const ABOVE: f64 = FLOOR + 2700.0;

    /// [`project`] with the section's cut line given. An empty plan above gives the walls a height.
    fn project_cut(plan: Vec<DrawingEntity>, sec: Vec<DrawingEntity>, cut_line: Polyline2) -> Project {
        let mut p = empty_project(None);
        p.levels.push(Level {
            id: LEVEL,
            name: "L1".into(),
            order: 1.0,
            floor_elevation: Field { value: FLOOR, provenance: Provenance::Defaulted { source_default_id: "test".into() } },
        });
        let cut_elevation = FLOOR + p.defaults.default_cut_height_mm;
        p.views.push(AnyView::Plan(PlanView {
            id: PLAN,
            name: "plan".into(),
            entities: plan,
            placement: Some(Placement::Plan { level_id: LEVEL, cut_elevation, transform: IDENTITY_TRANSFORM }),
        }));
        p.views.push(AnyView::Vertical(VerticalView {
            id: SEC,
            name: "A-A".into(),
            intent: VerticalIntent::Section,
            entities: sec,
            placement: Some(Placement::Vertical { cut_line, host_view_id: PLAN, transform: IDENTITY_TRANSFORM, flipped: None }),
        }));
        p.levels.push(Level {
            id: Id(6),
            name: "L2".into(),
            order: 2.0,
            floor_elevation: Field { value: ABOVE, provenance: Provenance::Defaulted { source_default_id: "test".into() } },
        });
        p.views.push(AnyView::Plan(PlanView {
            id: Id(11),
            name: "above".into(),
            entities: vec![],
            placement: Some(Placement::Plan { level_id: Id(6), cut_elevation: ABOVE, transform: IDENTITY_TRANSFORM }),
        }));
        p
    }

    /// [`project`] with the plan cut at its floor.
    fn project_cut_at_the_floor(plan: Vec<DrawingEntity>, sec: Vec<DrawingEntity>) -> Project {
        let mut p = project(plan, sec);
        for v in &mut p.views {
            if let AnyView::Plan(PlanView { id: PLAN, placement: Some(Placement::Plan { cut_elevation, .. }), .. }) = v {
                *cut_elevation = FLOOR;
            }
        }
        p
    }

    fn at(markers: &[Marker]) -> Vec<(f64, f64, usize)> {
        let mut v: Vec<_> = markers.iter().map(|m| (m.position.x, m.position.y, m.source_segment_index)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }

    #[test]
    fn the_default_cut_height_is_1200_above_the_floor() {
        assert_eq!(DEFAULT_CUT_HEIGHT_MM, 1200.0);
        assert_eq!(crate::model::default_project_defaults().default_cut_height_mm, 1200.0);
    }

    #[test]
    fn a_plan_line_marks_the_section_1200_above_the_floor() -> Result<(), String> {
        let p = project(vec![ent(1, PLAN, "layer-wall-ext", pl(&[(1000.0, -500.0), (1000.0, 500.0)], false))], vec![]);
        let m = compute_markers_for_view(&p, SEC)?;
        assert_eq!(at(&m), [(1000.0, FLOOR + 1200.0, 0)]);
        Ok(())
    }

    #[test]
    fn a_leaning_wall_line_marks_the_plan_where_it_stands_at_1200() -> Result<(), String> {
        let lean = ent(2, SEC, "layer-wall-ext", pl(&[(1000.0, FLOOR), (1540.0, FLOOR + 2700.0)], false));
        let m = compute_markers_for_view(&project(vec![], vec![lean]), PLAN)?;
        let [m] = m.as_slice() else { return Err(format!("{m:?}")) };
        assert!((m.position.x - 1240.0).abs() < 1e-6 && m.position.y.abs() < 1e-6, "{m:?}");
        Ok(())
    }

    #[test]
    fn a_wall_line_from_the_floor_up_marks_the_plan_at_its_end() -> Result<(), String> {
        let up = ent(2, SEC, "layer-wall-ext", pl(&[(1000.0, FLOOR), (1000.0, FLOOR + 2700.0)], false));
        let down = ent(3, SEC, "layer-wall-ext", pl(&[(2000.0, FLOOR + 2700.0), (2000.0, FLOOR)], false));
        let p = project_cut_at_the_floor(vec![], vec![up, down]);
        let m = compute_markers_for_view(&p, PLAN)?;
        assert_eq!(at(&m), [(1000.0, 0.0, 0), (2000.0, 0.0, 0)], "{m:?}");
        assert_eq!(m.iter().find(|m| m.position.x == 1000.0).map(|m| m.source_segment_param), Some(0.0));
        assert_eq!(m.iter().find(|m| m.position.x == 2000.0).map(|m| m.source_segment_param), Some(1.0));
        Ok(())
    }

    #[test]
    fn a_loops_bottom_edge_in_the_cut_plane_makes_no_marker_of_its_own() -> Result<(), String> {
        let lp = ent(
            4,
            SEC,
            "layer-wall-ext",
            pl(&[(500.0, FLOOR), (1500.0, FLOOR), (1500.0, FLOOR + 2700.0), (500.0, FLOOR + 2700.0), (500.0, FLOOR)], true),
        );
        let p = project_cut_at_the_floor(vec![], vec![lp]);
        let m = compute_markers_for_view(&p, PLAN)?;
        // Only the two uprights, each where it ends on the floor; the bottom edge (segment 0) none.
        assert_eq!(at(&m), [(500.0, 0.0, 3), (1500.0, 0.0, 1)], "{m:?}");
        Ok(())
    }

    #[test]
    fn a_floor_wall_line_auto_links_and_both_markers_fill() -> Result<(), String> {
        let plan_line = ent(1, PLAN, "layer-wall-ext", pl(&[(1000.0, -500.0), (1000.0, 500.0)], false));
        let up = ent(2, SEC, "layer-wall-ext", pl(&[(1000.0, FLOOR), (1000.0, FLOOR + 2700.0)], false));
        let mut p = project(vec![plan_line], vec![up]);
        let mut n = 100u64;
        let mut mint = || {
            n += 1;
            Id(n)
        };
        let actor = crate::model::Actor::User { user_id: "t".into() };
        let e = p.entity(Id(2)).ok_or("no line")?;
        let links = super::super::linking::find_auto_links(&p, &e, &actor, "t", &mut mint)?;
        drop(e);
        assert_eq!(links.len(), 1, "{links:?}");
        p.links.extend(links);
        assert!(compute_markers_for_view(&p, PLAN)?.iter().all(|m| m.filled), "plan marker filled");
        assert!(compute_markers_for_view(&p, SEC)?.iter().all(|m| m.filled), "section marker filled");
        Ok(())
    }

    #[test]
    fn an_unlinked_wall_spans_its_floor_to_the_floor_of_the_plan_above() -> Result<(), String> {
        let wall = ent(1, PLAN, "layer-wall-ext", pl(&[(0.0, 1000.0), (4000.0, 1000.0), (4000.0, 3000.0), (0.0, 3000.0), (0.0, 1000.0)], true));
        let mut p = project(vec![wall], vec![]);
        let solids = synthesize(&p)?.solids;
        assert_eq!(solids.len(), 1);
        let zs: Vec<f64> = solids[0].faces.iter().flatten().map(|q| q.z).collect();
        let lo = zs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = zs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert_eq!((lo, hi), (FLOOR, ABOVE));
        // Without the plan above it has no height, so a section across it finds no material.
        p.views.retain(|v| v.id() != Id(11));
        assert!(synthesize(&p)?.solids.is_empty());
        assert!(compute_solid_cuts_for_view(&p, SEC, None)?.is_empty());
        Ok(())
    }

    // ---------------------------------------------- T542: concave and holed solids' real sections --

    const PLAN2: Id = Id(30);
    const MID: f64 = FLOOR + 1200.0;

    fn square(id: u64, lo: f64, hi: f64) -> DrawingEntity {
        ent(id, PLAN, "layer-wall-ext", pl(&[(lo, lo), (hi, lo), (hi, hi), (lo, hi), (lo, lo)], true))
    }

    /// A wall ring (T540 even/odd: two loops on one layer) and a section along plan x = 2000, so
    /// the section's local u is plan y.
    fn ring() -> Project {
        project_cut(vec![square(1, 0.0, 4000.0), square(2, 200.0, 3800.0)], vec![], pl(&[(2000.0, 0.0), (2000.0, 5000.0)], false))
    }

    /// `p` plus a second, empty plan on the same level cutting at mid-height.
    fn with_mid_plan(mut p: Project) -> Project {
        p.views.push(AnyView::Plan(PlanView {
            id: PLAN2,
            name: "mid".into(),
            entities: vec![],
            placement: Some(Placement::Plan { level_id: LEVEL, cut_elevation: MID, transform: IDENTITY_TRANSFORM }),
        }));
        p
    }

    fn range(l: &[Point2], f: impl Fn(&Point2) -> f64) -> (f64, f64) {
        l.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)))
    }

    #[test]
    fn a_rings_section_is_two_wall_slices() -> Result<(), String> {
        let cuts = compute_solid_cuts_for_view(&ring(), SEC, None)?;
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        let mut us: Vec<(f64, f64)> = cuts.iter().map(|c| range(&c.loop_, |p| p.x)).collect();
        us.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(us, [(0.0, 200.0), (3800.0, 4000.0)], "{cuts:?}");
        for c in &cuts {
            assert_eq!(c.loop_.len(), 4, "{c:?}");
            assert_eq!(range(&c.loop_, |p| p.y), (FLOOR, ABOVE));
            assert!(polygon_area_signed(&c.loop_) > 0.0);
        }
        assert_eq!(cuts.iter().map(|c| c.piece).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(cuts.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["20:solidcut:0", "20:solidcut:1"]);
        Ok(())
    }

    #[test]
    fn a_plan_cut_through_a_ring_is_its_outer_and_hole_loops() -> Result<(), String> {
        let cuts = compute_solid_cuts_for_view(&with_mid_plan(ring()), PLAN2, None)?;
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        assert_eq!(range(&cuts[0].loop_, |p| p.x), (0.0, 4000.0), "outer, the larger, first");
        assert_eq!(range(&cuts[1].loop_, |p| p.x), (200.0, 3800.0));
        assert!(cuts.iter().all(|c| c.loop_.len() == 4), "{cuts:?}");
        Ok(())
    }

    #[test]
    fn a_plan_cut_through_an_l_is_its_six_vertex_outline() -> Result<(), String> {
        let l = ent(
            1,
            PLAN,
            "layer-wall-ext",
            pl(&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 1000.0), (1000.0, 1000.0), (1000.0, 3000.0), (0.0, 3000.0), (0.0, 0.0)], true),
        );
        let cuts = compute_solid_cuts_for_view(&with_mid_plan(project(vec![l], vec![])), PLAN2, None)?;
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        assert_eq!(cuts[0].loop_.len(), 6, "{cuts:?}");
        assert!((polygon_area_signed(&cuts[0].loop_) - 6_000_000.0).abs() < 1.0, "the L's area, not the hull's");
        Ok(())
    }

    #[test]
    fn a_boxs_section_is_the_convex_sections_loop() -> Result<(), String> {
        use crate::geometry::halfspace::section_convex_polyhedron;
        let wall = ent(1, PLAN, "layer-wall-ext", pl(&[(0.0, 1000.0), (4000.0, 1000.0), (4000.0, 3000.0), (0.0, 3000.0), (0.0, 1000.0)], true));
        let p = project_cut(vec![wall], vec![], pl(&[(2000.0, 0.0), (2000.0, 5000.0)], false));
        let cuts = compute_solid_cuts_for_view(&p, SEC, None)?;
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        let solids = synthesize(&p)?.solids;
        let old = section_convex_polyhedron(&solids[0].faces, HalfSpace { n: Point3 { x: -1.0, y: 0.0, z: 0.0 }, d: -2000.0 });
        let mut old: Vec<Point2> = old.into_iter().map(|q| Point2 { x: q.y, y: q.z }).collect();
        if polygon_area_signed(&old) < 0.0 {
            old.reverse();
        }
        assert_eq!(cuts[0].loop_.len(), old.len());
        for (a, b) in cuts[0].loop_.iter().zip(&old) {
            assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9, "{:?} vs {old:?}", cuts[0].loop_);
        }
        Ok(())
    }

    #[test]
    fn a_rings_pieces_are_keyed_and_suppressed_separately() -> Result<(), String> {
        use super::super::solid_cut_lines::{reconcile_solid_cut_lines_once, solid_cut_slot_key};
        use super::super::write::ProjectWrite;
        let mut p = ring();
        let mut n = 1u64 << 40;
        let mut mint = || {
            n += 1;
            Id(n)
        };
        let keys = |p: &Project| -> Vec<String> {
            let mut k: Vec<String> = p
                .views
                .iter()
                .flat_map(|v| v.entities().iter())
                .filter_map(|e| e.ai_origin.as_ref())
                .filter(|o| !o.accepted)
                .map(|o| o.proposal_id.clone())
                .collect();
            k.sort();
            k
        };
        reconcile_solid_cut_lines_once(&mut p, None, &mut mint)?;
        let k = solid_cut_slot_key(&[Id(1), Id(2)], SEC);
        assert_eq!(keys(&p), [k.clone(), format!("{k}#1")]);
        p.set_suppressed_proposals(vec![format!("{k}#1")]);
        reconcile_solid_cut_lines_once(&mut p, None, &mut mint)?;
        assert_eq!(keys(&p), [k]);
        Ok(())
    }
}

#[cfg(test)]
mod seen_marker_tests {
    //! LAMB T720 (§5b): an elevation marks the plan segments it sees end-on; a section does not.
    use super::*;
    use crate::geometry::transform2d::IDENTITY_TRANSFORM;
    use crate::geometry::{PolySegment, Polyline2};
    use crate::model::{AnyView, DrawingEntity, EntityGeometry, PlanView, Project, VerticalIntent, VerticalView, empty_project};

    const PLAN: Id = Id(10);
    const ELEV: Id = Id(20);

    fn pl(a: (f64, f64), b: (f64, f64)) -> Polyline2 {
        Polyline2 {
            start: Point2 { x: a.0, y: a.1 },
            segments: vec![PolySegment { to: Point2 { x: b.0, y: b.1 }, bulge: 0.0, corner_at_to: None }],
            closed: false,
        }
    }

    /// A plan cut at 1200 holding one segment `a`–`b`, and a vertical view along y = −1000 from
    /// x = −500 (identity transform: local = (u, z), u = x + 500), gazing north unless flipped.
    fn project(a: (f64, f64), b: (f64, f64), intent: VerticalIntent, flipped: bool) -> Project {
        let mut p = empty_project(None);
        let e = DrawingEntity {
            id: Id(1),
            view_id: PLAN,
            role: LineRole::Cut,
            layer_id: "layer-wall-ext".into(),
            geometry: EntityGeometry::Polyline { geometry: pl(a, b) },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        };
        p.views.push(AnyView::Plan(PlanView {
            id: PLAN,
            name: "plan".into(),
            entities: vec![e],
            placement: Some(Placement::Plan { level_id: Id(5), cut_elevation: 1200.0, transform: IDENTITY_TRANSFORM }),
        }));
        p.views.push(AnyView::Vertical(VerticalView {
            id: ELEV,
            name: "South".into(),
            intent,
            entities: vec![],
            placement: Some(Placement::Vertical {
                cut_line: pl((-500.0, -1000.0), (5500.0, -1000.0)),
                host_view_id: PLAN,
                transform: IDENTITY_TRANSFORM,
                flipped: flipped.then_some(true),
            }),
        }));
        p
    }

    fn seen(p: &Project) -> Result<Vec<Marker>, String> {
        let v = p.view(ELEV).ok_or("no view")?;
        compute_seen_markers_for_vertical_view(p, &v)
    }

    #[test]
    fn an_elevation_marks_a_segment_it_sees_end_on_at_its_near_end() -> Result<(), String> {
        let p = project((2000.0, 0.0), (2000.0, 200.0), VerticalIntent::Elevation, false);
        let m = seen(&p)?;
        assert_eq!(m.len(), 1, "{m:?}");
        assert_eq!((m[0].position.x, m[0].position.y, m[0].source_segment_param), (2500.0, 1200.0, 0.0));
        assert_eq!(m[0].shape, MarkerShape::Diamond);
        assert!(!m[0].filled);
        assert_eq!(compute_link_markers_for_view(&p, ELEV)?, m, "no cut marker: the segment never reaches the cut line");
        // Drawn the other way, the near end is the segment's end.
        let p = project((2000.0, 200.0), (2000.0, 0.0), VerticalIntent::Elevation, false);
        assert_eq!(seen(&p)?.iter().map(|m| m.source_segment_param).collect::<Vec<_>>(), [1.0]);
        Ok(())
    }

    #[test]
    fn behind_oblique_crossing_or_in_a_section_gives_no_seen_marker() -> Result<(), String> {
        assert!(seen(&project((2000.0, 0.0), (2000.0, 200.0), VerticalIntent::Elevation, true))?.is_empty(), "behind the view");
        assert!(seen(&project((2000.0, 0.0), (2200.0, 200.0), VerticalIntent::Elevation, false))?.is_empty(), "at 45°");
        let crossing = project((2000.0, -1500.0), (2000.0, 200.0), VerticalIntent::Elevation, false);
        assert!(seen(&crossing)?.is_empty(), "crossing the cut line");
        let cut = compute_link_markers_for_view(&crossing, ELEV)?;
        assert_eq!(cut.iter().map(|m| m.shape).collect::<Vec<_>>(), [MarkerShape::Circle], "only its cut marker");
        let sec = project((2000.0, 0.0), (2000.0, 200.0), VerticalIntent::Section, false);
        assert!(seen(&sec)?.is_empty(), "a section");
        assert!(compute_link_markers_for_view(&sec, ELEV)?.is_empty());
        Ok(())
    }
}

#[cfg(test)]
mod vertical_cut_line_tests {
    //! LAMB T765: vertical views whose cuts cross show each other's line, by global XY.
    use super::*;
    use crate::geometry::Polyline2;
    use crate::geometry::polyline::line2;
    use crate::geometry::transform2d::{IDENTITY_TRANSFORM, Transform2D};
    use crate::model::{AnyView, DrawingEntity, EntityGeometry, PlanView, Project, VerticalIntent, VerticalView, empty_project};

    /// The upper plan's placement: turned and shifted against the lower one's.
    const TURNED: Transform2D = Transform2D { origin_x: 1700.0, origin_y: -4300.0, rotation: 0.4 };

    fn plan(id: u64, transform: Transform2D) -> AnyView {
        let placement = Some(Placement::Plan { level_id: Id(1), cut_elevation: 1200.0, transform });
        AnyView::Plan(PlanView { id: Id(id), name: format!("P{id}"), entities: Vec::new(), placement })
    }

    /// A section on plan `host` (placed by `on`) cut from `a` to `b`, both global XY.
    fn section(id: u64, host: u64, on: Transform2D, a: (f64, f64), b: (f64, f64), transform: Transform2D, flipped: bool) -> AnyView {
        let local = |p: (f64, f64)| world_to_local2(&on, Point2 { x: p.0, y: p.1 });
        let placement =
            Placement::Vertical { cut_line: line2(local(a), local(b)), host_view_id: Id(host), transform, flipped: flipped.then_some(true) };
        AnyView::Vertical(VerticalView {
            id: Id(id),
            name: format!("S{id}"),
            intent: VerticalIntent::Section,
            entities: Vec::new(),
            placement: Some(placement),
        })
    }

    fn project(views: Vec<AnyView>) -> Project {
        let mut p = empty_project(None);
        p.views = views;
        p
    }

    fn lines(p: &Project, id: u64) -> Vec<(u64, f64, f64)> {
        compute_vertical_cut_lines_for_view(p, Id(id)).into_iter().map(|c| (c.source_view_id.0, c.local_x, c.gaze_x)).collect()
    }

    #[test]
    fn perpendicular_sections_on_different_plans_show_each_other_at_the_crossing() {
        let shifted = Transform2D { origin_x: 250.0, origin_y: 0.0, rotation: 0.0 };
        for flipped in [false, true] {
            let p = project(vec![
                plan(10, IDENTITY_TRANSFORM),
                plan(11, TURNED),
                // Along +X at y = 1000 from x = 500, its space shifted 250 along u.
                section(20, 10, IDENTITY_TRANSFORM, (500.0, 1000.0), (6500.0, 1000.0), shifted, false),
                // Along +Y at x = 3000 from y = -400, looking toward -X unless flipped.
                section(21, 11, TURNED, (3000.0, -400.0), (3000.0, 5000.0), IDENTITY_TRANSFORM, flipped),
            ]);
            let (a, b) = (lines(&p, 20), lines(&p, 21));
            assert_eq!((a.len(), b.len()), (1, 1), "{a:?} {b:?}");
            assert_eq!((a[0].0, b[0].0), (21, 20));
            assert!((a[0].1 - 2250.0).abs() < 1e-6, "u 2500 less the shift: {a:?}");
            assert!((b[0].1 - 1400.0).abs() < 1e-6, "{b:?}");
            assert_eq!(a[0].2, if flipped { 1.0 } else { -1.0 });
            assert_eq!(b[0].2, 1.0, "S20 looks toward +Y, S21's +u");
            assert_eq!(compute_vertical_cut_lines_for_view(&p, Id(20))[0].name, "S21");
            assert!(lines(&p, 10).is_empty(), "nothing in a plan");
        }
    }

    #[test]
    fn parallel_short_and_unhosted_cuts_draw_nothing() {
        let sec = |id, host, a, b| section(id, host, IDENTITY_TRANSFORM, a, b, IDENTITY_TRANSFORM, false);
        let main = || sec(20, 10, (0.0, 0.0), (5000.0, 0.0));
        let with = |other: AnyView| project(vec![plan(10, IDENTITY_TRANSFORM), main(), other]);
        for (what, other) in [
            ("parallel", sec(21, 10, (0.0, 2000.0), (5000.0, 2000.0))),
            ("on the same line", sec(21, 10, (5000.0, 0.0), (0.0, 0.0))),
            ("stops short", sec(21, 10, (2000.0, 1.0), (2000.0, 3000.0))),
            ("past the end", sec(21, 10, (5001.0, -1000.0), (5001.0, 1000.0))),
            ("no host", sec(21, 99, (2000.0, -1000.0), (2000.0, 1000.0))),
        ] {
            let p = with(other);
            assert!(lines(&p, 20).is_empty() && lines(&p, 21).is_empty(), "{what}");
        }
        let touching = with(sec(21, 10, (2000.0, 0.4), (2000.0, 3000.0)));
        assert_eq!((lines(&touching, 20).len(), lines(&touching, 21).len()), (1, 1), "within coincidence");
    }

    // ------------------------------------------------------ LAMB T772: crossing markers --

    fn with_lines(view: AnyView, lines: &[(u64, Polyline2)]) -> AnyView {
        let AnyView::Vertical(mut v) = view else { return view };
        v.entities = lines
            .iter()
            .map(|(id, line)| DrawingEntity {
                id: Id(*id),
                view_id: v.id,
                role: LineRole::Cut,
                layer_id: "layer-0".into(),
                geometry: EntityGeometry::Polyline { geometry: line.clone() },
                color_override: None,
                lineweight_override: None,
                ai_origin: None,
            })
            .collect();
        AnyView::Vertical(v)
    }

    fn at(x: f64, y: f64) -> Point2 {
        Point2 { x, y }
    }

    /// (source line, local x, local y, shape) of each crossing marker of `view`.
    fn marks(p: &Project, view: u64) -> Result<Vec<(u64, f64, f64, MarkerShape)>, String> {
        let v = p.view(Id(view)).ok_or("no view")?;
        let r = |v: f64| (v * 1e3).round() / 1e3;
        let found = compute_crossing_markers_for_vertical_view(p, &v)?;
        Ok(found.iter().map(|m| (m.source_entity_id.0, r(m.position.x), r(m.position.y), m.shape)).collect())
    }

    /// The crossing is at u = 2500 in S20 (its space shifted 250 along u, 40 up) and u = 1400 in S21,
    /// on differently placed plans.
    #[test]
    fn crossing_sections_mark_each_others_lines_at_their_heights() -> Result<(), String> {
        let shifted = Transform2D { origin_x: 250.0, origin_y: 40.0, rotation: 0.0 };
        let p = project(vec![
            plan(10, IDENTITY_TRANSFORM),
            plan(11, TURNED),
            with_lines(
                section(20, 10, IDENTITY_TRANSFORM, (500.0, 1000.0), (6500.0, 1000.0), shifted, false),
                // 45° through z = 2700 at the crossing; one short of it; one upright on it.
                &[
                    (100, line2(at(1250.0, 1660.0), at(3250.0, 3660.0))),
                    (101, line2(at(0.0, 900.0), at(2000.0, 900.0))),
                    (102, line2(at(2250.0, 0.0), at(2250.0, 3000.0))),
                ],
            ),
            with_lines(
                section(21, 11, TURNED, (3000.0, -400.0), (3000.0, 5000.0), IDENTITY_TRANSFORM, true),
                &[(110, line2(at(0.0, 2500.0), at(4000.0, 2500.0)))],
            ),
        ]);
        assert_eq!(marks(&p, 21)?, [(100, 1400.0, 2700.0, MarkerShape::Ellipse2)]);
        assert_eq!(marks(&p, 20)?, [(110, 2250.0, 2460.0, MarkerShape::Circle)]);
        assert!(marks(&p, 10)?.is_empty() && marks(&p, 11)?.is_empty(), "plans carry none");
        for id in [10, 11, 20, 21] {
            let own = compute_markers_for_view(&p, Id(id))?.len();
            let all = compute_link_markers_for_view(&p, Id(id))?.len();
            assert_eq!(all, own + usize::from(id >= 20), "view {id}: only the crossing marker is added");
        }
        Ok(())
    }

    #[test]
    fn parallel_and_missing_cuts_mark_nothing() -> Result<(), String> {
        let sec = |id, line, a, b| {
            with_lines(section(id, 10, IDENTITY_TRANSFORM, a, b, IDENTITY_TRANSFORM, false), &[(line, line2(at(0.0, 2500.0), at(9000.0, 2500.0)))])
        };
        for (a, b) in [((0.0, 2000.0), (5000.0, 2000.0)), ((2000.0, 1.0), (2000.0, 3000.0)), ((5001.0, -1000.0), (5001.0, 1000.0))] {
            let p = project(vec![plan(10, IDENTITY_TRANSFORM), sec(20, 100, (0.0, 0.0), (5000.0, 0.0)), sec(21, 110, a, b)]);
            assert!(marks(&p, 20)?.is_empty() && marks(&p, 21)?.is_empty(), "{a:?} {b:?}");
        }
        Ok(())
    }
}

#[cfg(test)]
mod below_marker_tests {
    //! LAMB T771 (§5b "Plans see down"): a plan marks the upright faces under its cut plane.
    use std::f64::consts::FRAC_PI_2;

    use super::*;
    use crate::geometry::polyline::line2;
    use crate::geometry::transform2d::{IDENTITY_TRANSFORM, Transform2D};
    use crate::geometry::{PolySegment, Polyline2};
    use crate::model::{
        AnyView, DrawingEntity, EntityGeometry, Field, Level, PlanView, Project, Provenance, VerticalIntent, VerticalView, empty_project,
    };

    const LOWER: Id = Id(10);
    const UPPER: Id = Id(11);
    const SEC: Id = Id(20);

    fn at(x: f64, y: f64) -> Point2 {
        Point2 { x, y }
    }

    fn ring(pts: &[(f64, f64)], bulge: f64) -> Polyline2 {
        let to = |&(x, y): &(f64, f64)| PolySegment { to: at(x, y), bulge, corner_at_to: None };
        Polyline2 { start: at(pts[0].0, pts[0].1), segments: pts[1..].iter().chain(&pts[..1]).map(to).collect(), closed: true }
    }

    fn ent(id: u64, view_id: Id, role: LineRole, geometry: Polyline2) -> DrawingEntity {
        DrawingEntity {
            id: Id(id),
            view_id,
            role,
            layer_id: "layer-stair".into(),
            geometry: EntityGeometry::Polyline { geometry },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        }
    }

    /// Plans with floors at 0 and 3000, each cut 1000 up, and a section on y = 0 from x = 1000 to 4000
    /// (local = (u, z), x = u + 1000) holding `lines`, numbered from 1; `outlines` are `seen` in the
    /// upper plan.
    fn project(lines: &[((f64, f64), (f64, f64))], outlines: Vec<Polyline2>) -> Project {
        let mut p = empty_project(None);
        for (id, level, floor, outlines) in [(LOWER, Id(5), 0.0, vec![]), (UPPER, Id(6), 3000.0, outlines)] {
            let floor_elevation = Field { value: floor, provenance: Provenance::Defaulted { source_default_id: "test".into() } };
            p.levels.push(Level { id: level, name: "L".into(), order: floor, floor_elevation });
            p.views.push(AnyView::Plan(PlanView {
                id,
                name: "plan".into(),
                entities: (100..).zip(outlines).map(|(i, o)| ent(i, id, LineRole::Seen, o)).collect(),
                placement: Some(Placement::Plan { level_id: level, cut_elevation: floor + 1000.0, transform: IDENTITY_TRANSFORM }),
            }));
        }
        let lines = (1..).zip(lines).map(|(i, &(a, b))| ent(i, SEC, LineRole::Seen, line2(at(a.0, a.1), at(b.0, b.1))));
        p.views.push(AnyView::Vertical(VerticalView {
            id: SEC,
            name: "A-A".into(),
            intent: VerticalIntent::Section,
            entities: lines.collect(),
            placement: Some(Placement::Vertical {
                cut_line: line2(at(1000.0, 0.0), at(4000.0, 0.0)),
                host_view_id: LOWER,
                transform: IDENTITY_TRANSFORM,
                flipped: None,
            }),
        }));
        p
    }

    /// Source, position (rounded to a thousandth) and source param of each marker the upper plan links through.
    fn marks(p: &Project) -> Result<Vec<(u64, f64, f64, f64)>, String> {
        let round = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
        let all = compute_link_markers_for_view(p, UPPER)?;
        assert!(all.iter().all(|m| m.shape == MarkerShape::Diamond && !m.assumed_z), "{all:?}");
        Ok(all.iter().map(|m| (m.source_entity_id.0, round(m.position.x), round(m.position.y), m.source_segment_param)).collect())
    }

    /// Going down away from u = 500; the first is drawn downwards.
    const RISERS: [((f64, f64), (f64, f64)); 3] =
        [((500.0, 2850.0), (500.0, 2700.0)), ((800.0, 2550.0), (800.0, 2700.0)), ((1100.0, 2400.0), (1100.0, 2550.0))];

    fn opening() -> Polyline2 {
        ring(&[(1500.0, -500.0), (1900.0, -500.0), (1900.0, 500.0), (1500.0, 500.0)], 0.0)
    }

    #[test]
    fn risers_show_through_a_closed_seen_outline_only() -> Result<(), String> {
        // The first stands on the outline's edge, the third outside it.
        let mut p = project(&RISERS, vec![opening()]);
        assert_eq!(marks(&p)?, [(1, 1500.0, 0.0, 0.0), (2, 1800.0, 0.0, 1.0)]);
        assert!(marks(&project(&RISERS, vec![]))?.is_empty(), "no outline");
        let open = Polyline2 { closed: false, ..opening() };
        assert!(marks(&project(&RISERS, vec![open]))?.is_empty(), "an open outline");
        if let Some(AnyView::Plan(v)) = p.views.get_mut(1) {
            v.entities[0].role = LineRole::Cut;
        }
        assert!(marks(&p)?.is_empty(), "a cut outline");
        Ok(())
    }

    #[test]
    fn a_counter_on_the_plans_floor_shows_without_an_outline() -> Result<(), String> {
        let sides = [((200.0, 3000.0), (200.0, 3900.0)), ((800.0, 3900.0), (800.0, 3000.0)), ((200.0, 3900.0), (800.0, 3900.0))];
        for outlines in [vec![], vec![opening()]] {
            assert_eq!(marks(&project(&sides, outlines))?, [(1, 1200.0, 0.0, 1.0), (2, 1800.0, 0.0, 0.0)]);
        }
        // Beyond the drawn cut: the cut is an infinite line.
        assert_eq!(marks(&project(&[((9000.0, 3000.0), (9000.0, 3900.0))], vec![]))?, [(1, 10_000.0, 0.0, 1.0)]);
        Ok(())
    }

    #[test]
    fn crossing_leaning_and_out_of_sight_uprights_give_no_diamond() -> Result<(), String> {
        let round_all = ring(&[(-9000.0, -9000.0), (9000.0, -9000.0), (9000.0, 9000.0), (-9000.0, 9000.0)], 0.0);
        for (what, a, b) in [
            ("above the cut", (500.0, 4100.0), (500.0, 5000.0)),
            ("leaning 10 in 100", (500.0, 3000.0), (590.0, 3900.0)),
            ("under the lower plan's floor", (500.0, -900.0), (500.0, -100.0)),
            ("up to the lower plan's floor", (500.0, -900.0), (500.0, 0.0)),
        ] {
            assert!(marks(&project(&[(a, b)], vec![round_all.clone()]))?.is_empty(), "{what}");
        }
        let hidden = project(&[((500.0, 2000.0), (500.0, 3000.0))], vec![]);
        assert!(marks(&hidden)?.is_empty(), "a wall up to the floor from below");
        for top in [4000.0, 5000.0] {
            let p = project(&[((500.0, 3000.0), (500.0, top))], vec![]);
            let shapes: Vec<_> = compute_link_markers_for_view(&p, UPPER)?.iter().map(|m| m.shape).collect();
            assert_eq!(shapes, [MarkerShape::Circle], "up to {top}: only its cut marker");
        }
        // The lowest plan sees all the way down.
        let pit = project(&[((500.0, -900.0), (500.0, -100.0))], vec![]);
        assert!(compute_link_markers_for_view(&pit, LOWER)?.is_empty());
        let mut pit = pit;
        if let Some(AnyView::Plan(v)) = pit.views.first_mut() {
            v.entities.push(ent(100, LOWER, LineRole::Seen, round_all));
        }
        assert_eq!(compute_link_markers_for_view(&pit, LOWER)?.len(), 1);
        // No level, no floor to measure by.
        let mut p = project(&[((500.0, 3000.0), (500.0, 3900.0))], vec![]);
        p.levels.clear();
        assert!(marks(&p)?.is_empty());
        Ok(())
    }

    #[test]
    fn an_outlines_arcs_count_as_arcs() -> Result<(), String> {
        // A circle of two half turns, centre (2000, 0), radius 500: as chords it would have no inside.
        let circle = |bulge| ring(&[(1500.0, 0.0), (2500.0, 0.0)], bulge);
        let riser = |x: f64| ((x - 1000.0, 2000.0), (x - 1000.0, 2500.0));
        for bulge in [1.0, -1.0] {
            let p = project(&[riser(1499.0), riser(1500.0), riser(2000.0), riser(2499.0), riser(2501.0)], vec![circle(bulge)]);
            assert_eq!(marks(&p)?.iter().map(|m| m.0).collect::<Vec<_>>(), [2, 3, 4], "{bulge}");
        }
        for (x, y, inside) in [(2000.0, 499.0, true), (2000.0, -499.0, true), (2352.0, 352.0, true), (2355.0, 355.0, false), (2000.0, 501.0, false)] {
            assert_eq!(outline_contains(&resolved_segments(&circle(1.0)), at(x, y)), inside, "({x}, {y})");
        }
        Ok(())
    }

    #[test]
    fn a_turned_plan_and_a_flipped_section() -> Result<(), String> {
        let t = Transform2D { origin_x: 1000.0, origin_y: 2000.0, rotation: FRAC_PI_2 };
        let mut p = project(&RISERS, vec![]);
        for v in &mut p.views {
            match v {
                AnyView::Plan(v) if v.id == UPPER => {
                    if let Some(Placement::Plan { transform, .. }) = &mut v.placement {
                        *transform = t;
                    }
                    let local: Vec<(f64, f64)> = [(1500.0, -500.0), (1900.0, -500.0), (1900.0, 500.0), (1500.0, 500.0)]
                        .iter()
                        .map(|&(x, y)| world_to_local2(&t, at(x, y)))
                        .map(|q| (q.x, q.y))
                        .collect();
                    v.entities.push(ent(100, UPPER, LineRole::Seen, ring(&local, 0.0)));
                }
                AnyView::Vertical(v) => {
                    if let Some(Placement::Vertical { flipped, .. }) = &mut v.placement {
                        *flipped = Some(true);
                    }
                }
                _ => {}
            }
        }
        // (1500, 0) and (1800, 0), turned a quarter about (1000, 2000).
        assert_eq!(marks(&p)?, [(1, -2000.0, -500.0, 0.0), (2, -2000.0, -800.0, 1.0)]);
        Ok(())
    }
}
