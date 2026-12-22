//! Full 3D synthesis (TS `synthesis.ts`): surfaces from `cut` lines, paths from `seen` lines, and
//! capped solids from closed `cut` loops, in every placed view. Full recompute, no caching.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::markers::SOLID_CUT_PROPOSAL_PREFIX;
use super::projection::plan_local_to_global_xy;
use super::read::{EntityRef, ProjectRead, ViewKind, ViewRef};
use super::resolve::{ProvenanceKind, ResolvedSpan, VerticalExtent, resolve_cut_segment, resolve_cut_segment_inherited, resolve_seen_z};
use super::solids::{PrismHole, SolidForm, SynthesizedSolid, intersect_solids, most_doubtful, prism_half_spaces, prism_with_holes, vertical_prism};
use crate::geometry::polyline::{is_arc, point_at_param, resolved_segments, tangent_at_param};
use crate::geometry::tolerance::{TOLERANCE, deg_to_rad};
use crate::geometry::triangulate::{bridge_holes, is_convex_loop, point_in_loop, polygon_area_signed};
use crate::geometry::{Point2, Point3, ResolvedSegment};
use crate::model::{Id, LineRole, Placement};

/// Always `Plane`: a surface is only emitted for a span that did not go into a solid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SurfaceForm {
    Plane,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SynthesizedSurface {
    pub entity_id: Id,
    pub segment_index: usize,
    pub span_index: usize,
    pub provenance: ProvenanceKind,
    /// Triangle list, project-global mm, 3 * n vertices.
    pub triangles: Vec<Point3>,
    pub tilt_deg: f64,
    pub form: SurfaceForm,
    pub layer_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SynthesizedPath {
    pub entity_id: Id,
    pub segment_index: usize,
    pub provenance: ProvenanceKind,
    pub points: Vec<Point3>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SynthesisResult {
    pub surfaces: Vec<SynthesizedSurface>,
    pub paths: Vec<SynthesizedPath>,
    pub solids: Vec<SynthesizedSolid>,
}

const SAMPLES_PER_SEGMENT: usize = 12;

fn rotate90ccw(v: Point2) -> Point2 {
    Point2 { x: -v.y, y: v.x }
}

/// A placed plan view's cut elevation.
fn plan_cut_elevation(view: &ViewRef<'_>) -> Option<f64> {
    match (view.kind, view.placement) {
        (ViewKind::Plan, Some(Placement::Plan { cut_elevation, .. })) => Some(*cut_elevation),
        _ => None,
    }
}

/// The floor of a placed plan's level.
fn plan_floor(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Option<f64> {
    match (view.kind, view.placement) {
        (ViewKind::Plan, Some(Placement::Plan { level_id, .. })) => Some(doc.plane_elevation(*level_id, 0.0)),
        _ => None,
    }
}

/// The height the levels give a wall of placed plan `view` (LAMB T758): its own floor to the floor of
/// the next placed plan above. `None` when no placed plan is higher; nothing stands in for it.
pub fn storey_extent(doc: &impl ProjectRead, view: &ViewRef<'_>) -> Option<VerticalExtent> {
    let bottom = plan_floor(doc, view)?;
    let top = doc.views().filter_map(|v| plan_floor(doc, &v)).filter(|z| *z - bottom > TOLERANCE.height_agreement_mm).min_by(f64::total_cmp)?;
    Some(VerticalExtent { bottom, top })
}

#[allow(clippy::too_many_arguments)]
fn path_points_3d(
    plan_view: &ViewRef<'_>,
    seg: &ResolvedSegment,
    from_t: f64,
    to_t: f64,
    contour_z: f64,
    bottom_z: f64,
    top_z: f64,
    tilt_deg: f64,
) -> Result<(Vec<Point3>, Vec<Point3>), String> {
    let rot = plan_view.transform().ok_or_else(|| format!("Plan view {} is floating", plan_view.id.0))?.rotation;
    let (sin, cos) = rot.sin_cos();
    let tan_alpha = deg_to_rad(tilt_deg).tan();

    let mut bottom = Vec::new();
    let mut top = Vec::new();
    // Always positive, so f64::round matches Math.round.
    let steps = ((SAMPLES_PER_SEGMENT as f64) * (to_t - from_t).max(0.05)).round().max(1.0);

    let bottom_offset = (bottom_z - contour_z) * tan_alpha;
    let top_offset = (top_z - contour_z) * tan_alpha;
    let mut i = 0.0;
    while i <= steps {
        let t = from_t + ((to_t - from_t) * i) / steps;
        let global_xy = plan_local_to_global_xy(plan_view, point_at_param(seg, t))?;
        let lt = tangent_at_param(seg, t);
        let perp = rotate90ccw(Point2 { x: lt.x * cos - lt.y * sin, y: lt.x * sin + lt.y * cos });
        bottom.push(Point3 { x: global_xy.x + perp.x * bottom_offset, y: global_xy.y + perp.y * bottom_offset, z: bottom_z });
        top.push(Point3 { x: global_xy.x + perp.x * top_offset, y: global_xy.y + perp.y * top_offset, z: top_z });
        i += 1.0;
    }
    Ok((bottom, top))
}

fn ribbon_triangles(bottom: &[Point3], top: &[Point3]) -> Vec<Point3> {
    let mut tris = Vec::new();
    for (b, t) in bottom.windows(2).zip(top.windows(2)) {
        let (b0, b1, t0, t1) = (b[0], b[1], t[0], t[1]);
        tris.extend([b0, b1, t1, b0, t1, t0]);
    }
    tris
}

/// A whole plan segment in global space at height `z`.
fn flat_points(view: &ViewRef<'_>, seg: &ResolvedSegment, z: f64) -> Result<Vec<Point3>, String> {
    (0..=SAMPLES_PER_SEGMENT)
        .map(|i| plan_local_to_global_xy(view, point_at_param(seg, i as f64 / SAMPLES_PER_SEGMENT as f64)).map(|g| Point3 { x: g.x, y: g.y, z }))
        .collect()
}

/// Surfaces from `cut` lines and paths from `seen` lines in every placed plan view, plus solids
/// from closed `cut` loops in placed plan and vertical views. A `cut` segment with no height, drawn
/// or from the levels, is a flat path at its plan's floor.
pub fn synthesize(doc: &impl ProjectRead) -> Result<SynthesisResult, String> {
    let mut surfaces = Vec::new();
    let mut paths = Vec::new();

    // Solids first: an entity that closes into one emits no ribbons.
    let PlanSolids { records: plan_solids, conflicted, flat } = plan_solid_records(doc)?;
    let vertical_solids = vertical_solid_records(doc)?;
    let solids = pair_solids(doc, &plan_solids, &vertical_solids);
    // Solids that survived pairing, not merely entities whose plan loop closed.
    let surviving_ids: HashSet<Id> = solids.iter().flat_map(|s| s.entity_ids.iter().copied()).collect();
    let closed_entity_ids: HashSet<Id> =
        plan_solids.iter().filter(|r| surviving_ids.contains(&r.entity_id)).flat_map(|r| r.solid.entity_ids.iter().copied()).collect();

    for view in doc.views() {
        let (Some(contour_z), Some(floor)) = (plan_cut_elevation(&view), plan_floor(doc, &view)) else { continue };
        let storey = storey_extent(doc, &view);

        for entity in doc.entities(view.id) {
            let Some(poly) = entity.polyline.as_deref() else { continue };
            let role = doc.role_of(&entity);

            if role == LineRole::Cut && !closed_entity_ids.contains(&entity.id) {
                // A loop that failed to close because its own spans disagree ghosts every segment.
                let forced_conflict = conflicted.contains(&entity.id);
                for seg in resolved_segments(poly) {
                    let spans = resolve_cut_segment_inherited(doc, &entity, seg.index)?;
                    let drawn = spans.iter().any(|s| s.extent.is_some() || s.conflict_candidates.as_ref().is_some_and(|c| !c.is_empty()));
                    if flat.contains(&entity.id) || (storey.is_none() && !drawn) {
                        if spans.iter().any(|s| s.provenance != ProvenanceKind::NotThreeD) {
                            let provenance = if forced_conflict { ProvenanceKind::Conflicted } else { ProvenanceKind::Defaulted };
                            let points = flat_points(&view, &seg, floor)?;
                            paths.push(SynthesizedPath { entity_id: entity.id, segment_index: seg.index, provenance, points });
                        }
                        continue;
                    }
                    for (span_index, span) in spans.iter().enumerate() {
                        if span.provenance == ProvenanceKind::NotThreeD {
                            continue;
                        }
                        let Some(extent) = plane_extent_for(storey, span, &spans, span_index) else { continue };
                        let tilt = span.tilt_deg.unwrap_or(0.0);
                        let (bottom, top) = path_points_3d(&view, &seg, span.from_t, span.to_t, contour_z, extent.bottom, extent.top, tilt)?;
                        surfaces.push(SynthesizedSurface {
                            entity_id: entity.id,
                            segment_index: seg.index,
                            span_index,
                            provenance: if forced_conflict { ProvenanceKind::Conflicted } else { span.provenance },
                            triangles: ribbon_triangles(&bottom, &top),
                            tilt_deg: tilt,
                            form: SurfaceForm::Plane,
                            layer_id: entity.layer_id.to_string(),
                        });
                    }
                }
            }

            if role == LineRole::Seen {
                for seg in resolved_segments(poly) {
                    let seen = resolve_seen_z(doc, &entity, seg.index)?;
                    let points = flat_points(&view, &seg, seen.z)?;
                    paths.push(SynthesizedPath { entity_id: entity.id, segment_index: seg.index, provenance: seen.provenance, points });
                }
            }
        }
    }

    Ok(SynthesisResult { surfaces, paths, solids })
}

// ------------------------------------------------------- closed loops -> solids --

struct SolidRecord {
    solid: SynthesizedSolid,
    /// The outline's entity.
    entity_id: Id,
    /// Entities of the loops subtracted from it (odd nesting depth, this outline their smallest
    /// container).
    hole_ids: Vec<Id>,
    /// Every entity drawing the outline (`entity_id` first, then the same outline in other plans)
    /// with its segment count: what a link's `segment_index` indexes.
    outlines: Vec<(Id, usize)>,
    /// The outline in 2D (a plan's in global XY, a vertical view's in its own space): what `is_convex_loop` is asked about.
    loop2: Vec<Point2>,
    base_loop: Vec<Point3>,
    axis: Point3,
    layer_id: String,
}

/// A closed polyline as a vertex loop, first vertex not repeated: a straight segment gives its
/// start point, a bulged one `SAMPLES_PER_SEGMENT` samples.
fn sample_closed_loop(segs: &[ResolvedSegment]) -> Vec<Point2> {
    let mut lp = Vec::new();
    for seg in segs {
        let steps = if is_arc(seg.bulge) { SAMPLES_PER_SEGMENT } else { 1 };
        for i in 0..steps {
            lp.push(point_at_param(seg, i as f64 / steps as f64));
        }
    }
    lp
}

fn closed_cut_loop(doc: &impl ProjectRead, entity: &EntityRef<'_>) -> Option<Vec<ResolvedSegment>> {
    let poly = entity.polyline.as_deref().filter(|p| p.closed)?;
    if doc.role_of(entity) != LineRole::Cut {
        return None;
    }
    // An unaccepted solid-cut proposal is a slice of an existing solid, not a solid source.
    if entity.ai_origin.is_some_and(|o| !o.accepted && o.proposal_id.starts_with(SOLID_CUT_PROPOSAL_PREFIX)) {
        return None;
    }
    let segs = resolved_segments(poly);
    (segs.len() >= 3).then_some(segs)
}

/// One closed `cut` loop of a view, sampled in that view's 2D space.
pub(super) struct ClosedLoop<'a> {
    pub(super) entity: EntityRef<'a>,
    segs: Vec<ResolvedSegment>,
    pub(super) loop2: Vec<Point2>,
}

pub(super) fn closed_loops<'a>(doc: &'a impl ProjectRead, view: Id) -> Vec<ClosedLoop<'a>> {
    doc.entities(view)
        .filter_map(|entity| {
            let segs = closed_cut_loop(doc, &entity)?;
            let loop2 = sample_closed_loop(&segs);
            (loop2.len() >= 3).then_some(ClosedLoop { entity, segs, loop2 })
        })
        .collect()
}

/// A loop as nesting compares it, with its area and bounds worked out once.
struct Shape<'a> {
    layer: &'a str,
    lp: &'a [Point2],
    area: f64,
    min: Point2,
    max: Point2,
}

impl<'a> Shape<'a> {
    fn new(layer: &'a str, lp: &'a [Point2]) -> Self {
        let (mut min, mut max) = (Point2 { x: f64::INFINITY, y: f64::INFINITY }, Point2 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY });
        for p in lp {
            min = Point2 { x: min.x.min(p.x), y: min.y.min(p.y) };
            max = Point2 { x: max.x.max(p.x), y: max.y.max(p.y) };
        }
        Self { layer, lp, area: polygon_area_signed(lp).abs(), min, max }
    }

    fn bounds_meet(&self, o: &Shape<'_>) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }

    /// Every vertex inside `outer` by even–odd, and smaller.
    fn inside(&self, outer: &Shape<'_>) -> bool {
        self.area < outer.area && self.bounds_meet(outer) && self.lp.iter().all(|&p| point_in_loop(outer.lp, p))
    }

    /// The same loop, whatever its start vertex or direction: every vertex coincident.
    fn same(&self, o: &Shape<'_>) -> bool {
        let n = self.lp.len();
        if n != o.lp.len() || !self.bounds_meet(o) {
            return false;
        }
        let close = |(p, q): (&Point2, &Point2)| (p.x - q.x).hypot(p.y - q.y) <= TOLERANCE.coincidence_mm;
        (0..n).any(|k| self.lp.iter().zip(o.lp.iter().cycle().skip(k)).all(close) || self.lp.iter().zip(o.lp.iter().rev().cycle().skip(k)).all(close))
    }

    /// The two share an area, not only an edge or a corner.
    fn overlaps(&self, o: &Shape<'_>) -> bool {
        self.bounds_meet(o) && (self.edge_runs_in(o) || o.edge_runs_in(self))
    }

    /// Some stretch of this loop's edges has this loop's inside and `o`'s on the same side. Each edge
    /// is cut where it meets `o`, and tested just inside the middle of every piece.
    fn edge_runs_in(&self, o: &Shape<'_>) -> bool {
        let nudge = 2.0 * TOLERANCE.coincidence_mm;
        let side = if polygon_area_signed(self.lp) >= 0.0 { nudge } else { -nudge };
        loop_edges(self.lp).any(|(a, b)| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = dx.hypot(dy);
            if len <= nudge {
                return false;
            }
            let off = |p: Point2| (dx * (p.y - a.y) - dy * (p.x - a.x)) / len;
            let mut cuts = vec![0.0, 1.0];
            for (p, q) in loop_edges(o.lp) {
                let (d0, d1) = (off(p), off(q));
                if (d0 > 0.0) != (d1 > 0.0) {
                    let t = d0 / (d0 - d1);
                    let x = Point2 { x: p.x + t * (q.x - p.x), y: p.y + t * (q.y - p.y) };
                    cuts.push((((x.x - a.x) * dx + (x.y - a.y) * dy) / (len * len)).clamp(0.0, 1.0));
                }
                // An edge lying along this one ends without crossing it.
                cuts.extend(
                    [p, q]
                        .into_iter()
                        .filter(|&v| off(v).abs() <= nudge)
                        .map(|v| (((v.x - a.x) * dx + (v.y - a.y) * dy) / (len * len)).clamp(0.0, 1.0)),
                );
            }
            cuts.sort_by(f64::total_cmp);
            cuts.iter().zip(cuts.iter().skip(1)).filter(|(t0, t1)| (*t1 - *t0) * len > 2.0 * nudge).any(|(t0, t1)| {
                let t = (t0 + t1) / 2.0;
                let p = Point2 { x: a.x + t * dx - dy / len * side, y: a.y + t * dy + dx / len * side };
                point_in_loop(o.lp, p) && point_in_loop(self.lp, p)
            })
        })
    }
}

fn loop_edges(lp: &[Point2]) -> impl Iterator<Item = (Point2, Point2)> + '_ {
    lp.iter().copied().zip(lp.iter().copied().cycle().skip(1))
}

/// A stretch of height, bottom and top.
type Reach = (f64, f64);

/// The height two stretches share, when it is more than the heights' own tolerance.
fn shared_reach(a: Reach, b: Reach) -> Option<Reach> {
    let (lo, hi) = (a.0.max(b.0), a.1.min(b.1));
    (hi - lo > TOLERANCE.height_agreement_mm).then_some((lo, hi))
}

/// Even/odd nesting (T540): per loop, its depth — how many loops of the same layer contain it — and
/// the smallest of those. `reach(b, a)` is the height at which `a` could contain `b`, `None` when they
/// never meet. Containers at different heights do not add up: the depth is the most at any one
/// height, and a loop passing through several containers in turn has one smallest for each.
fn nesting(shapes: &[Shape<'_>], reach: impl Fn(usize, usize) -> Option<Reach>) -> Vec<(usize, Vec<usize>)> {
    shapes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let containers: Vec<(&Shape<'_>, usize, Reach)> = shapes
                .iter()
                .enumerate()
                .filter(|(j, a)| *j != i && a.layer == b.layer)
                .filter_map(|(j, a)| reach(i, j).filter(|_| b.inside(a)).map(|r| (a, j, r)))
                .collect();
            let mut depth = 0;
            let mut parents: Vec<usize> = Vec::new();
            for &(_, _, (z, _)) in &containers {
                let here = || containers.iter().filter(|(_, _, (lo, hi))| *lo <= z && *hi > z + TOLERANCE.height_agreement_mm);
                let count = here().count();
                if count > depth {
                    depth = count;
                    parents.clear();
                }
                if count == depth
                    && let Some((_, j, _)) = here().min_by(|x, y| x.0.area.total_cmp(&y.0.area))
                    && !parents.contains(j)
                {
                    parents.push(*j);
                }
            }
            (depth, parents)
        })
        .collect()
}

/// Each even-depth loop's index and the indices of its holes.
fn nested_solids(nest: &[(usize, Vec<usize>)]) -> Vec<(usize, Vec<usize>)> {
    nest.iter()
        .enumerate()
        .filter(|(_, (depth, _))| depth % 2 == 0)
        .map(|(i, _)| (i, nest.iter().enumerate().filter(|(_, (d, parents))| d % 2 == 1 && parents.contains(&i)).map(|(j, _)| j).collect()))
        .collect()
}

/// The solid loops of one view as it is drawn, heights ignored.
pub(super) fn solids_with_holes(loops: &[ClosedLoop<'_>]) -> Vec<(usize, Vec<usize>)> {
    let shapes: Vec<Shape<'_>> = loops.iter().map(|l| Shape::new(l.entity.layer_id, &l.loop2)).collect();
    nested_solids(&nesting(&shapes, |_, _| Some((f64::NEG_INFINITY, f64::INFINITY))))
}

/// `holes`, each wound opposite to `outer`.
fn wound_against(outer: &[Point2], holes: &[&[Point2]]) -> Vec<Vec<Point2>> {
    let ccw = polygon_area_signed(outer) >= 0.0;
    holes
        .iter()
        .map(|h| {
            let mut h = h.to_vec();
            if (polygon_area_signed(&h) >= 0.0) == ccw {
                h.reverse();
            }
            h
        })
        .collect()
}

/// A holed outline in 2D: the holes wound opposite to `outer`, and the cap loop — every hole
/// bridged in — wound like it.
fn holed_loops(outer: &[Point2], holes: &[&[Point2]]) -> (Vec<Vec<Point2>>, Vec<Point2>) {
    let holes = wound_against(outer, holes);
    let mut cap = if holes.is_empty() { outer.to_vec() } else { bridge_holes(outer, &holes) };
    if polygon_area_signed(outer) < 0.0 && !holes.is_empty() {
        cap.reverse();
    }
    (holes, cap)
}

/// The outcome of trying to make one loop's spans agree on a single vertical extent. `conflict`
/// is true only when the loop's own spans genuinely disagree (not tilt, not a missing extent);
/// `flat` only when nothing gives it a height: none drawn, and no plan above.
struct LoopExtentResult {
    extent: Option<VerticalExtent>,
    conflict: bool,
    flat: bool,
}

/// The whole loop's single vertical extent, or why it cannot close. The default extent is drawn
/// from the whole loop's spans, so a shape linked on one side takes that extent all the way round.
fn loop_extent(storey: Option<VerticalExtent>, spans: &[ResolvedSpan]) -> LoopExtentResult {
    let none = |conflict| LoopExtentResult { extent: None, conflict, flat: false };
    if spans.is_empty() || spans.iter().any(|s| s.provenance == ProvenanceKind::NotThreeD) {
        return none(false);
    }
    if spans.iter().any(|s| s.tilt_deg.unwrap_or(0.0).abs() > TOLERANCE.angle_deg) {
        return none(false);
    }
    if spans.iter().any(|s| s.provenance == ProvenanceKind::Conflicted) {
        return none(true);
    }

    let mut extent: Option<VerticalExtent> = None;
    for (i, span) in spans.iter().enumerate() {
        let Some(here) = span.extent.or_else(|| default_extent_for(storey, spans, i)) else {
            return LoopExtentResult { extent: None, conflict: false, flat: true };
        };
        match extent {
            None => extent = Some(here),
            Some(e) => {
                if (here.bottom - e.bottom).abs() > TOLERANCE.height_agreement_mm || (here.top - e.top).abs() > TOLERANCE.height_agreement_mm {
                    return none(true);
                }
            }
        }
    }
    LoopExtentResult { extent, conflict: false, flat: false }
}

/// A closed `cut` loop of a placed plan, or one loop drawn the same in several.
struct PlanLoop {
    /// The entities drawing it and their segment counts, first drawn first.
    drawn_by: Vec<(Id, usize)>,
    views: Vec<Id>,
    layer_id: String,
    /// Global XY.
    lp: Vec<Point2>,
    contour_z: f64,
    kinds: Vec<ProvenanceKind>,
    height: LoopExtentResult,
}

impl PlanLoop {
    fn ids(&self) -> impl Iterator<Item = Id> + '_ {
        self.drawn_by.iter().map(|(id, _)| *id)
    }

    fn shares_view(&self, o: &PlanLoop) -> bool {
        self.views.iter().any(|v| o.views.contains(v))
    }

    fn extent(&self) -> Option<Reach> {
        self.height.extent.map(|e| (e.bottom, e.top))
    }

    /// The height the drawing gives it; `None` when it only has its storey's, or none it agrees on.
    fn own_height(&self) -> Option<Reach> {
        self.extent().filter(|_| self.kinds.iter().any(|k| *k != ProvenanceKind::Defaulted))
    }

    /// The height at which `outer` could contain this loop. Drawn in the same plan, a loop without a
    /// height of its own takes its container's, and one that cannot close contains at any height. A
    /// loop of another plan with no height at all is in what that plan cuts through.
    fn reach_in(&self, outer: &PlanLoop) -> Option<Reach> {
        const ALWAYS: Reach = (f64::NEG_INFINITY, f64::INFINITY);
        if self.shares_view(outer) {
            shared_reach(self.own_height().unwrap_or(ALWAYS), outer.extent().unwrap_or(ALWAYS))
        } else if self.height.flat {
            outer.extent().filter(|(lo, hi)| (*lo..=*hi).contains(&self.contour_z))
        } else {
            shared_reach(self.extent()?, outer.extent()?)
        }
    }

    fn shape(&self) -> Shape<'_> {
        Shape::new(&self.layer_id, &self.lp)
    }
}

/// Every closed `cut` loop of every placed plan, the same outline at the same height in two plans
/// being one loop.
fn plan_loops(doc: &impl ProjectRead) -> Result<Vec<PlanLoop>, String> {
    let mut out: Vec<PlanLoop> = Vec::new();
    for view in doc.views() {
        let Some(contour_z) = plan_cut_elevation(&view) else { continue };
        let storey = storey_extent(doc, &view);
        for l in closed_loops(doc, view.id) {
            let mut spans = Vec::new();
            for seg in &l.segs {
                spans.extend(resolve_cut_segment(doc, &l.entity, seg.index)?);
            }
            let mut new = PlanLoop {
                drawn_by: vec![(l.entity.id, l.segs.len())],
                views: vec![view.id],
                layer_id: l.entity.layer_id.to_string(),
                lp: l.loop2.iter().map(|&p| plan_local_to_global_xy(&view, p)).collect::<Result<_, _>>()?,
                contour_z,
                kinds: spans.iter().map(|s| s.provenance).collect(),
                height: loop_extent(storey, &spans),
            };
            let agree = |a: Option<Reach>, b: Option<Reach>| {
                a.zip(b)
                    .is_some_and(|(a, b)| (a.0 - b.0).abs() <= TOLERANCE.height_agreement_mm && (a.1 - b.1).abs() <= TOLERANCE.height_agreement_mm)
            };
            let twin = out
                .iter_mut()
                .find(|o| o.layer_id == new.layer_id && !o.shares_view(&new) && agree(o.extent(), new.extent()) && o.shape().same(&new.shape()));
            match twin {
                Some(o) => {
                    o.drawn_by.append(&mut new.drawn_by);
                    o.views.append(&mut new.views);
                    o.kinds.append(&mut new.kinds);
                }
                None => out.push(new),
            }
        }
    }
    Ok(out)
}

/// A void of one plan solid, clipped to it.
struct PlanVoid<'a> {
    source: &'a PlanLoop,
    reach: Reach,
}

/// The voids of `outline`, whose extent is `(bottom, top)`: each at its own height or else the
/// outline's, an end within tolerance of the outline's put on it, and one shape stacked on itself
/// joined into a single void.
fn plan_voids<'a>(holes: &[&'a PlanLoop], (bottom, top): Reach) -> Vec<PlanVoid<'a>> {
    let tol = TOLERANCE.height_agreement_mm;
    let mut voids: Vec<PlanVoid<'a>> = holes
        .iter()
        .filter_map(|h| {
            let (lo, hi) = shared_reach(h.own_height().unwrap_or((bottom, top)), (bottom, top))?;
            let reach = (if lo - bottom <= tol { bottom } else { lo }, if top - hi <= tol { top } else { hi });
            Some(PlanVoid { source: h, reach })
        })
        .collect();
    voids.sort_by(|a, b| a.reach.0.total_cmp(&b.reach.0));
    let mut out: Vec<PlanVoid<'a>> = Vec::new();
    for v in voids {
        match out.iter_mut().find(|o| v.reach.0 <= o.reach.1 + tol && o.source.shape().same(&v.source.shape())) {
            Some(o) => o.reach.1 = o.reach.1.max(v.reach.1),
            None => out.push(v),
        }
    }
    out
}

struct PlanSolids {
    records: Vec<SolidRecord>,
    /// Outlines whose own spans disagree.
    conflicted: HashSet<Id>,
    /// Outlines with no height, and their holes whatever height those have.
    flat: HashSet<Id>,
}

/// Closed `cut` loops in placed plan views, capped top and bottom, minus the loops nested inside
/// them by even/odd parity, across plans.
fn plan_solid_records(doc: &impl ProjectRead) -> Result<PlanSolids, String> {
    let loops = plan_loops(doc)?;
    let shapes: Vec<Shape<'_>> = loops.iter().map(PlanLoop::shape).collect();
    let nest = nesting(&shapes, |b, a| loops.get(b).zip(loops.get(a)).and_then(|(b, a)| b.reach_in(a)));
    let solids: Vec<(&PlanLoop, Vec<&PlanLoop>)> = nested_solids(&nest)
        .into_iter()
        .filter_map(|(oi, holes)| Some((loops.get(oi)?, holes.into_iter().filter_map(|h| loops.get(h)).collect())))
        .collect();

    // Two plans claiming the same space with different outlines contradict each other.
    let contradicts = |a: &PlanLoop, ar: Reach, b: &PlanLoop, br: Reach| {
        let (sa, sb) = (a.shape(), b.shape());
        a.layer_id == b.layer_id && !a.shares_view(b) && shared_reach(ar, br).is_some() && !sa.inside(&sb) && !sb.inside(&sa) && sa.overlaps(&sb)
    };

    let mut out = Vec::new();
    let mut conflicted = HashSet::new();
    let mut flat = HashSet::new();
    for (oi, (outline, holes)) in solids.iter().enumerate() {
        let Some(&(entity_id, _)) = outline.drawn_by.first() else { continue };
        if outline.height.conflict {
            conflicted.extend(outline.ids());
        }
        if outline.height.flat {
            flat.extend(outline.ids().chain(holes.iter().flat_map(|h| h.ids())));
        }
        let Some((bottom, top)) = outline.extent() else { continue };

        let mut kinds: Vec<ProvenanceKind> = outline.kinds.iter().chain(holes.iter().flat_map(|h| &h.kinds)).copied().collect();
        let voids = plan_voids(holes, (bottom, top));
        let outline_clash =
            solids.iter().enumerate().any(|(j, (other, _))| j != oi && other.extent().is_some_and(|r| contradicts(outline, (bottom, top), other, r)));
        let void_clash = voids.iter().enumerate().any(|(i, a)| voids.iter().skip(i + 1).any(|b| contradicts(a.source, a.reach, b.source, b.reach)));
        if outline_clash || void_clash {
            kinds.push(ProvenanceKind::Conflicted);
        }

        let z = outline.contour_z;
        let to3 = |lp: &[Point2]| lp.iter().map(|p| Point3 { x: p.x, y: p.y, z }).collect::<Vec<_>>();
        let cap = |reaches: &dyn Fn(&PlanVoid<'_>) -> bool| {
            let at_end: Vec<&[Point2]> = voids.iter().filter(|v| reaches(v)).map(|v| v.source.lp.as_slice()).collect();
            to3(&holed_loops(&outline.lp, &at_end).1)
        };
        let (bottom_cap, top_cap) = (cap(&|v| v.reach.0 <= bottom), cap(&|v| v.reach.1 >= top));
        let void_loops: Vec<&[Point2]> = voids.iter().map(|v| v.source.lp.as_slice()).collect();
        let holes3: Vec<PrismHole> = wound_against(&outline.lp, &void_loops)
            .iter()
            .zip(&voids)
            .map(|(lp, v)| PrismHole { base_loop: to3(lp), from: v.reach.0 - z, to: v.reach.1 - z })
            .collect();
        let base_loop = to3(&outline.lp);
        let axis = Point3 { x: 0.0, y: 0.0, z: 1.0 };
        let faces = prism_with_holes(&base_loop, &holes3, [&bottom_cap, &top_cap], axis, bottom - z, top - z);
        if faces.is_empty() {
            continue;
        }

        let hole_ids: Vec<Id> = holes.iter().flat_map(|h| h.ids()).collect();
        out.push(SolidRecord {
            solid: SynthesizedSolid {
                entity_ids: std::iter::once(entity_id).chain(hole_ids.iter().copied()).chain(outline.ids().skip(1)).collect(),
                provenance: most_doubtful(&kinds),
                faces,
                form: SolidForm::Shell,
                layer_id: outline.layer_id.clone(),
            },
            entity_id,
            hole_ids,
            outlines: outline.drawn_by.clone(),
            loop2: outline.lp.clone(),
            base_loop,
            axis,
            layer_id: outline.layer_id.clone(),
        });
    }
    Ok(PlanSolids { records: out, conflicted, flat })
}

/// Closed `cut` loops in placed vertical views, extruded along the gaze direction, minus the loops
/// nested inside them by even/odd parity. Always `Defaulted`: nothing authored the depth.
fn vertical_solid_records(doc: &impl ProjectRead) -> Result<Vec<SolidRecord>, String> {
    let mut out = Vec::new();
    for view in doc.views() {
        if view.kind != ViewKind::Vertical {
            continue;
        }
        let Some(host_id) = view.host_view_id() else { continue };
        let Some(host_view) = doc.view(host_id) else { continue };
        if host_view.kind == ViewKind::Plan && host_view.placement.is_none() {
            continue; // basis would throw
        }
        let loops = closed_loops(doc, view.id);

        for (oi, hole_idx) in solids_with_holes(&loops) {
            let outline = &loops[oi];
            let hole2: Vec<&[Point2]> = hole_idx.iter().map(|&hi| loops[hi].loop2.as_slice()).collect();
            let (holes, cap) = holed_loops(&outline.loop2, &hole2);
            let prism = vertical_prism(&view, &host_view, &outline.loop2, &holes, &cap, doc.defaults().default_surface_depth_mm)?;
            if prism.faces.is_empty() {
                continue;
            }
            let entity = &outline.entity;
            let hole_ids: Vec<Id> = hole_idx.iter().map(|&hi| loops[hi].entity.id).collect();
            out.push(SolidRecord {
                solid: SynthesizedSolid {
                    entity_ids: std::iter::once(entity.id).chain(hole_ids.iter().copied()).collect(),
                    provenance: ProvenanceKind::Defaulted,
                    faces: prism.faces,
                    form: SolidForm::Shell,
                    layer_id: entity.layer_id.to_string(),
                },
                entity_id: entity.id,
                hole_ids,
                outlines: vec![(entity.id, outline.segs.len())],
                loop2: outline.loop2.clone(),
                base_loop: prism.base_loop,
                axis: prism.axis,
                layer_id: entity.layer_id.to_string(),
            });
        }
    }
    Ok(out)
}

/// Does any link join any segment of `entity_id` to `other_entity_id`?
fn entities_are_linked(doc: &impl ProjectRead, entity_id: Id, segment_count: usize, other_entity_id: Id) -> bool {
    (0..segment_count).any(|i| doc.links_for_segment(entity_id, i).iter().any(|l| l.other.entity_id == other_entity_id))
}

/// A plan solid linked to one or more convex vertical solids resolves to their intersection. Any
/// other section outline linked to a plan solid, by its outline or a void of it, is a view of that
/// solid: it adds its entities and makes no solid of its own. Unlinked shapes that merely overlap keep
/// their own solids.
fn pair_solids(doc: &impl ProjectRead, plan_solids: &[SolidRecord], vertical_solids: &[SolidRecord]) -> Vec<SynthesizedSolid> {
    let mut consumed: HashSet<usize> = HashSet::new();
    let mut out: Vec<SynthesizedSolid> = Vec::new();
    let mut standing = Vec::new();

    let linked = |plan: &SolidRecord, vert: &SolidRecord| plan.outlines.iter().any(|&(id, n)| entities_are_linked(doc, id, n, vert.entity_id));

    for plan in plan_solids {
        let mut current: Option<SynthesizedSolid> = None;
        let mut partners: Vec<usize> = Vec::new();

        for (vi, vert) in vertical_solids.iter().enumerate() {
            if !linked(plan, vert) {
                continue;
            }
            // Convex only: a concave or holed loop's half-space set is not the shape.
            if !is_convex_loop(&plan.loop2) || !is_convex_loop(&vert.loop2) || !plan.hole_ids.is_empty() || !vert.hole_ids.is_empty() {
                continue;
            }
            // The vertical prism contributes no depth caps.
            let Some(clipped) = intersect_solids(current.as_ref().unwrap_or(&plan.solid), &prism_half_spaces(&vert.base_loop, vert.axis, None))
            else {
                continue; // no overlap in space
            };
            current = Some(clipped);
            partners.push(vi);
        }

        let Some(current) = current.filter(|_| !partners.is_empty()) else {
            out.push(plan.solid.clone());
            continue;
        };
        consumed.extend(partners.iter().copied());
        let partner_records: Vec<&SolidRecord> = partners.iter().filter_map(|&i| vertical_solids.get(i)).collect();
        let mut entity_ids = plan.solid.entity_ids.clone();
        entity_ids.extend(partner_records.iter().map(|p| p.entity_id));
        let mut kinds = vec![plan.solid.provenance];
        kinds.extend(partner_records.iter().map(|p| p.solid.provenance));
        out.push(SynthesizedSolid {
            entity_ids,
            provenance: most_doubtful(&kinds),
            faces: current.faces,
            form: SolidForm::Shell,
            layer_id: plan.layer_id.clone(),
        });
    }

    for (vi, vert) in vertical_solids.iter().enumerate() {
        if consumed.contains(&vi) {
            continue;
        }
        let mut is_view = false;
        // `out` holds one solid per plan record so far, in order.
        for (plan, solid) in plan_solids.iter().zip(out.iter_mut()) {
            let segments = vert.outlines.iter().map(|&(_, n)| n).sum();
            if plan.solid.entity_ids.iter().any(|&id| entities_are_linked(doc, vert.entity_id, segments, id)) {
                is_view = true;
                solid.entity_ids.extend(vert.solid.entity_ids.iter().copied());
            }
        }
        if !is_view {
            standing.push(vert.solid.clone());
        }
    }
    out.extend(standing);
    out
}

/// A flanking span's extent when any other span has one, else the storey's.
fn default_extent_for(storey: Option<VerticalExtent>, all_spans: &[ResolvedSpan], span_index: usize) -> Option<VerticalExtent> {
    all_spans.iter().enumerate().filter(|(i, _)| *i != span_index).find_map(|(_, s)| s.extent).or(storey)
}

/// The extent a plane draws at: its own, else the union of a conflicted span's candidates, else
/// [`default_extent_for`].
fn plane_extent_for(storey: Option<VerticalExtent>, span: &ResolvedSpan, all_spans: &[ResolvedSpan], span_index: usize) -> Option<VerticalExtent> {
    if let Some(e) = span.extent {
        return Some(e);
    }
    if span.provenance == ProvenanceKind::Conflicted
        && let Some(candidates) = span.conflict_candidates.as_ref().filter(|c| !c.is_empty())
    {
        return Some(VerticalExtent {
            bottom: candidates.iter().fold(f64::INFINITY, |m, c| m.min(c.extent.bottom)),
            top: candidates.iter().fold(f64::NEG_INFINITY, |m, c| m.max(c.extent.top)),
        });
    }
    default_extent_for(storey, all_spans, span_index)
}

#[cfg(test)]
mod nested_loop_tests {
    //! T540: closed cut loops nested on one layer synthesize by even/odd parity.
    use super::*;
    use std::collections::HashMap;

    use crate::derivation::consistency::tests::two_voids;
    use crate::derivation::solids::solid_triangles;
    use crate::geometry::halfspace::{HalfSpace, section_polyhedron};
    use crate::geometry::point::{cross3, dot3, sub3};
    use crate::geometry::transform2d::IDENTITY_TRANSFORM;
    use crate::geometry::{PolySegment, Polyline2};
    use crate::model::{
        Actor, AnyView, DrawingEntity, EntityGeometry, Level, LinkAnchor, LinkOrigin, LinkRecord, PlanView, Project, VerticalIntent, VerticalView,
        defaulted_field, empty_project,
    };

    const PLAN: Id = Id(100);
    const UPPER: Id = Id(101);
    const SECTION: Id = Id(200);

    fn closed_rect(w: f64, h: f64, cx: f64, cy: f64) -> Polyline2 {
        let (x0, y0, x1, y1) = (cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0);
        let to = |x, y| PolySegment { to: Point2 { x, y }, bulge: 0.0, corner_at_to: None };
        Polyline2 { start: Point2 { x: x0, y: y0 }, segments: vec![to(x1, y0), to(x1, y1), to(x0, y1), to(x0, y0)], closed: true }
    }

    fn ent(id: u64, view: Id, layer: &str, geometry: Polyline2) -> DrawingEntity {
        DrawingEntity {
            id: Id(id),
            view_id: view,
            role: LineRole::Cut,
            layer_id: layer.into(),
            geometry: EntityGeometry::Polyline { geometry },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        }
    }

    /// One plan at floor 0, and an empty one at 2700 that gives its walls their height.
    fn plan_project(entities: Vec<DrawingEntity>) -> Project {
        let mut p = plan_at(empty_project(None), Id(150), 2700.0, vec![]);
        let placement = Placement::Plan { level_id: Id(1), cut_elevation: 1000.0, transform: IDENTITY_TRANSFORM };
        p.views.push(AnyView::Plan(PlanView { id: PLAN, name: "plan".into(), entities, placement: Some(placement) }));
        p
    }

    /// Concentric rectangles on layer-0, outermost first, centred on (5000, 4000).
    fn concentric(n: usize) -> Project {
        plan_project(
            (0..n)
                .map(|k| ent(k as u64 + 1, PLAN, "layer-0", closed_rect(10000.0 - 400.0 * k as f64, 8000.0 - 400.0 * k as f64, 5000.0, 4000.0)))
                .collect(),
        )
    }

    fn top_cap_area(solid: &SynthesizedSolid) -> f64 {
        let tris = solid_triangles(solid);
        let top = tris.iter().fold(f64::NEG_INFINITY, |m, p| m.max(p.z));
        tris.chunks(3)
            .filter(|t| t.iter().all(|p| (p.z - top).abs() < 1e-6))
            .map(|t| ((t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[2].x - t[0].x) * (t[1].y - t[0].y)).abs() / 2.0)
            .sum()
    }

    #[test]
    fn an_outline_and_its_inward_offset_make_one_wall_ring() {
        let solids = synthesize(&concentric(2)).expect("synth").solids;
        assert_eq!(solids.len(), 1);
        let ring = &solids[0];
        assert_eq!(ring.entity_ids, vec![Id(1), Id(2)]);
        let want = 10000.0 * 8000.0 - 9600.0 * 7600.0;
        assert!((top_cap_area(ring) - want).abs() <= 1.0, "top cap {}", top_cap_area(ring));

        // Hole walls: vertical quads on the inner rectangle, normals pointing into the void.
        let centre = Point3 { x: 5000.0, y: 4000.0, z: 0.0 };
        let on_inner = |p: &Point3| (p.x - 5000.0).abs() <= 4800.0 + 1e-6 && (p.y - 4000.0).abs() <= 3800.0 + 1e-6;
        let mut inward = 0;
        let mut outward_outer = 0;
        for f in ring.faces.iter().filter(|f| f.len() == 4 && f.iter().any(|p| (p.z - f[0].z).abs() > 1.0)) {
            let n = cross3(sub3(f[1], f[0]), sub3(f[3], f[0]));
            let to_centre = sub3(centre, f[0]);
            let facing = n.x * to_centre.x + n.y * to_centre.y;
            if f.iter().all(on_inner) {
                assert!(facing > 0.0, "hole wall faces away from the void: {f:?}");
                inward += 1;
            } else if facing < 0.0 {
                outward_outer += 1;
            }
        }
        assert_eq!(inward, 4);
        assert_eq!(outward_outer, 4);
    }

    #[test]
    fn three_rings_alternate_solid_void_solid() {
        let solids = synthesize(&concentric(3)).expect("synth").solids;
        assert_eq!(solids.iter().map(|s| s.entity_ids.clone()).collect::<Vec<_>>(), vec![vec![Id(1), Id(2)], vec![Id(3)]]);
        let solids = synthesize(&concentric(4)).expect("synth").solids;
        assert_eq!(solids.iter().map(|s| s.entity_ids.clone()).collect::<Vec<_>>(), vec![vec![Id(1), Id(2)], vec![Id(3), Id(4)]]);
    }

    #[test]
    fn loops_on_different_layers_never_subtract() {
        let p = plan_project(vec![
            ent(1, PLAN, "layer-0", closed_rect(10000.0, 8000.0, 5000.0, 4000.0)),
            ent(2, PLAN, "layer-wall-ext", closed_rect(9600.0, 7600.0, 5000.0, 4000.0)),
        ]);
        let solids = synthesize(&p).expect("synth").solids;
        assert_eq!(solids.len(), 2);
        assert!((top_cap_area(&solids[0]) - 10000.0 * 8000.0).abs() <= 1.0);
        assert!((top_cap_area(&solids[1]) - 9600.0 * 7600.0).abs() <= 1.0);
    }

    #[test]
    fn a_ring_emits_no_ribbons() {
        assert!(synthesize(&concentric(2)).expect("synth").surfaces.is_empty());
    }

    #[test]
    fn a_section_with_nested_loops_makes_one_holed_vertical_solid() {
        let mut p = plan_project(Vec::new());
        let cut_line = Polyline2 {
            start: Point2 { x: 0.0, y: 0.0 },
            segments: vec![PolySegment { to: Point2 { x: 20000.0, y: 0.0 }, bulge: 0.0, corner_at_to: None }],
            closed: false,
        };
        p.views.push(AnyView::Vertical(VerticalView {
            id: SECTION,
            name: "section".into(),
            intent: VerticalIntent::Section,
            entities: vec![
                ent(11, SECTION, "layer-0", closed_rect(4000.0, 3000.0, 5000.0, 1500.0)),
                ent(12, SECTION, "layer-0", closed_rect(3000.0, 2000.0, 5000.0, 1500.0)),
            ],
            placement: Some(Placement::Vertical { cut_line, host_view_id: PLAN, transform: IDENTITY_TRANSFORM, flipped: None }),
        }));
        let solids = synthesize(&p).expect("synth").solids;
        assert_eq!(solids.len(), 1);
        assert_eq!(solids[0].entity_ids, vec![Id(11), Id(12)]);
        // 4 outer walls + 4 hole walls + 2 caps.
        assert_eq!(solids[0].faces.len(), 10);
    }

    /// Signed volume enclosed by the faces, positive when they face outward.
    fn volume(solid: &SynthesizedSolid) -> f64 {
        solid_triangles(solid).chunks(3).map(|t| dot3(t[0], cross3(t[1], t[2])) / 6.0).sum()
    }

    fn assert_watertight(solid: &SynthesizedSolid) {
        let key = |p: Point3| [p.x, p.y, p.z].map(|v| (v * 1000.0).round() as i64);
        let mut count: HashMap<_, usize> = HashMap::new();
        for f in &solid.faces {
            for (i, &p) in f.iter().enumerate() {
                *count.entry((key(p), key(f[(i + 1) % f.len()]))).or_default() += 1;
            }
        }
        for (&(a, b), &n) in &count {
            assert_eq!((n, count.get(&(b, a)).copied()), (1, Some(1)), "edge {a:?} -> {b:?}");
        }
    }

    fn z_range(solid: &SynthesizedSolid) -> (f64, f64) {
        solid.faces.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)))
    }

    fn loops_at(solid: &SynthesizedSolid, z: f64) -> usize {
        section_polyhedron(&solid.faces, HalfSpace { n: Point3 { x: 0.0, y: 0.0, z: 1.0 }, d: z }).len()
    }

    fn assert_volume(solid: &SynthesizedSolid, want: f64) {
        let got = volume(solid);
        assert!((got - want).abs() <= want * 1e-4, "volume {got}, want {want}");
    }

    const PLATE: f64 = 10000.0 * 8000.0;
    const ROOM: f64 = 9600.0 * 7600.0;

    /// Moves the bottom (segment 0) or top (segment 2) of a section rectangle.
    fn set_section_z(p: &mut Project, id: u64, bottom: f64, top: f64) {
        let e = p.views.iter_mut().find_map(|v| match v {
            AnyView::Vertical(v) => v.entities.iter_mut().find(|e| e.id == Id(id)),
            _ => None,
        });
        let EntityGeometry::Polyline { geometry: g } = &mut e.expect("section rectangle").geometry else { panic!("not a polyline") };
        g.start.y = bottom;
        for (s, y) in g.segments.iter_mut().zip([bottom, top, top, bottom]) {
            s.to.y = y;
        }
    }

    #[test]
    fn two_storeys_of_void_in_one_outline_make_one_solid() {
        let solids = synthesize(&two_voids()).expect("synth").solids;
        assert_eq!(solids.len(), 1);
        let s = &solids[0];
        assert_eq!(s.entity_ids, [1, 2, 4, 3, 11, 12, 13].map(Id));
        assert_ne!(s.provenance, ProvenanceKind::Conflicted);
        assert_eq!(z_range(s), (-300.0, 6300.0));
        assert_volume(s, PLATE * 6600.0 - 2.0 * ROOM * 2700.0);
        assert_watertight(s);
        assert_eq!((loops_at(s, 1000.0), loops_at(s, 3000.0), loops_at(s, 4000.0)), (2, 1, 2));
    }

    #[test]
    fn a_void_open_at_the_top_is_watertight() {
        let mut p = two_voids();
        // Past the outline's top, so clipped to it.
        set_section_z(&mut p, 13, 3300.0, 7000.0);
        let solids = synthesize(&p).expect("synth").solids;
        assert_eq!(solids.len(), 1);
        assert_eq!(z_range(&solids[0]), (-300.0, 6300.0));
        assert_volume(&solids[0], PLATE * 6600.0 - ROOM * (2700.0 + 3000.0));
        assert_watertight(&solids[0]);
    }

    #[test]
    fn one_void_stacked_on_itself_joins() {
        let mut p = two_voids();
        set_section_z(&mut p, 13, 2700.0, 6000.0);
        let solids = synthesize(&p).expect("synth").solids;
        assert_eq!(solids.len(), 1);
        assert_volume(&solids[0], PLATE * 6600.0 - ROOM * 6000.0);
        assert_watertight(&solids[0]);
    }

    /// `p` plus placed plan `id` on a new level at `floor`, cut there.
    fn plan_at(mut p: Project, id: Id, floor: f64, entities: Vec<DrawingEntity>) -> Project {
        let level_id = Id(id.0 + 1000);
        p.levels.push(Level { id: level_id, name: format!("{floor}"), order: floor, floor_elevation: defaulted_field(floor, "test") });
        let placement = Placement::Plan { level_id, cut_elevation: floor, transform: IDENTITY_TRANSFORM };
        p.views.push(AnyView::Plan(PlanView { id, name: format!("plan {floor}"), entities, placement: Some(placement) }));
        p
    }

    fn box_at(id: u64, view: Id) -> DrawingEntity {
        ent(id, view, "layer-0", closed_rect(5000.0, 4000.0, 0.0, 0.0))
    }

    /// The same closed wall in a plan at 0 (1) and one at 2600 (2), nothing linked.
    fn two_storeys() -> Project {
        plan_at(plan_at(empty_project(None), PLAN, 0.0, vec![box_at(1, PLAN)]), UPPER, 2600.0, vec![box_at(2, UPPER)])
    }

    /// Each solid's outline and z range, and the flat segments' (entity, segment, z).
    type Heights = (Vec<(Id, (f64, f64))>, Vec<(Id, usize, f64)>);
    fn heights(p: &Project) -> Heights {
        let r = synthesize(p).expect("synth");
        assert!(r.surfaces.is_empty());
        assert!(r.solids.iter().map(|s| s.provenance).chain(r.paths.iter().map(|p| p.provenance)).all(|k| k != ProvenanceKind::Conflicted));
        assert_eq!(crate::derivation::consistency::view_mismatches(p, &r).expect("check"), vec![]);
        let flat = r.paths.iter().map(|q| {
            assert_eq!(q.provenance, ProvenanceKind::Defaulted);
            assert!(q.points.iter().all(|v| v.z == q.points[0].z));
            (q.entity_id, q.segment_index, q.points[0].z)
        });
        (r.solids.iter().map(|s| (s.entity_ids[0], z_range(s))).collect(), flat.collect())
    }

    fn flat(id: u64, z: f64) -> Vec<(Id, usize, f64)> {
        (0..4).map(|i| (Id(id), i, z)).collect()
    }

    /// A section along plan y = 0 with one upright at x = 2500, linked to segment 1 of wall 1.
    fn with_drawn_height(mut p: Project, bottom: f64, top: f64) -> Project {
        let line = |a: (f64, f64), b: (f64, f64)| Polyline2 {
            start: Point2 { x: a.0, y: a.1 },
            segments: vec![PolySegment { to: Point2 { x: b.0, y: b.1 }, bulge: 0.0, corner_at_to: None }],
            closed: false,
        };
        let cut_line = line((0.0, 0.0), (5000.0, 0.0));
        p.views.push(AnyView::Vertical(VerticalView {
            id: SECTION,
            name: "section".into(),
            intent: VerticalIntent::Section,
            entities: vec![ent(11, SECTION, "layer-0", line((2500.0, bottom), (2500.0, top)))],
            placement: Some(Placement::Vertical { cut_line, host_view_id: PLAN, transform: IDENTITY_TRANSFORM, flipped: None }),
        }));
        p.links.push(LinkRecord {
            id: Id(500),
            a: LinkAnchor { entity_id: Id(1), segment_index: 1, segment_param: 0.5 },
            b: LinkAnchor { entity_id: Id(11), segment_index: 0, segment_param: 0.0 },
            origin: LinkOrigin::Explicit,
            created_at: String::new(),
            created_by: Actor::User { user_id: "u".into() },
            stale: None,
        });
        p
    }

    #[test]
    fn an_unlinked_wall_reaches_the_next_plan_above_or_stays_flat() {
        assert_eq!(heights(&two_storeys()), (vec![(Id(1), (0.0, 2600.0))], flat(2, 2600.0)));
        let three = plan_at(two_storeys(), Id(102), 5400.0, vec![]);
        assert_eq!(heights(&three), (vec![(Id(1), (0.0, 2600.0)), (Id(2), (2600.0, 5400.0))], vec![]));
        // A second plan on the wall's own level, or a level without a plan, is no storey above.
        let mut one = plan_at(plan_at(empty_project(None), PLAN, 0.0, vec![box_at(1, PLAN)]), Id(103), 0.0, vec![]);
        one.levels.push(Level { id: Id(7), name: "unused".into(), order: 9.0, floor_elevation: defaulted_field(3000.0, "test") });
        assert_eq!(heights(&one), (vec![], flat(1, 0.0)));
    }

    #[test]
    fn a_height_drawn_in_section_beats_the_plan_above() {
        let (solids, _) = heights(&with_drawn_height(two_storeys(), 0.0, 2400.0));
        assert_eq!(solids, [(Id(1), (0.0, 2400.0))]);
    }

    #[test]
    fn an_open_unlinked_wall_line_is_a_ribbon_or_flat() {
        let mut wall = box_at(1, PLAN);
        let EntityGeometry::Polyline { geometry } = &mut wall.geometry else { panic!("not a polyline") };
        geometry.closed = false;
        geometry.segments.pop();
        let p = plan_at(empty_project(None), PLAN, 0.0, vec![wall]);
        assert_eq!(heights(&p), (vec![], flat(1, 0.0)[..3].to_vec()));
        let r = synthesize(&plan_at(p, UPPER, 2600.0, vec![])).expect("synth");
        assert_eq!((r.surfaces.len(), r.paths.len()), (3, 0));
        let zs = || r.surfaces.iter().flat_map(|s| &s.triangles).map(|v| v.z);
        assert_eq!((zs().fold(f64::INFINITY, f64::min), zs().fold(f64::NEG_INFINITY, f64::max)), (0.0, 2600.0));
    }

    #[test]
    fn a_hole_with_a_drawn_height_stays_flat_with_its_outline() {
        let outline = ent(9, PLAN, "layer-0", closed_rect(9000.0, 8000.0, 0.0, 0.0));
        let p = with_drawn_height(plan_at(empty_project(None), PLAN, 0.0, vec![outline, box_at(1, PLAN)]), 0.0, 2400.0);
        assert_eq!(heights(&p), (vec![], [flat(9, 0.0), flat(1, 0.0)].concat()));
    }

    #[test]
    fn a_hole_with_no_height_in_the_top_plan_takes_its_outlines_height() {
        let room = ent(2, UPPER, "layer-0", closed_rect(3000.0, 2000.0, 0.0, 0.0));
        let one = plan_at(empty_project(None), PLAN, 0.0, vec![box_at(1, PLAN)]);
        let p = plan_at(with_drawn_height(one, 0.0, 6000.0), UPPER, 3000.0, vec![room]);
        let r = synthesize(&p).expect("synth");
        assert_eq!((r.solids.len(), r.paths.len()), (1, 0));
        assert_volume(&r.solids[0], (5000.0 * 4000.0 - 3000.0 * 2000.0) * 6000.0);
    }

    #[test]
    fn outlines_of_two_plans_that_cross_are_conflicted() {
        let wall = |id, view, w, h, x| ent(id, view, "layer-0", closed_rect(w, h, x, 0.0));
        // The lower wall's drawn height reaches 1000 into the upper storey.
        let kinds = |upper| {
            let lower = plan_at(empty_project(None), PLAN, 0.0, vec![wall(1, PLAN, 5000.0, 200.0, 0.0)]);
            let p = plan_at(plan_at(with_drawn_height(lower, 0.0, 3600.0), UPPER, 2600.0, vec![upper]), Id(102), 5400.0, vec![]);
            synthesize(&p).expect("synth").solids.iter().map(|s| s.provenance).collect::<Vec<_>>()
        };
        assert_eq!(kinds(wall(2, UPPER, 200.0, 5000.0, 1000.0)), [ProvenanceKind::Conflicted; 2], "crossing");
        assert_eq!(kinds(wall(2, UPPER, 5000.0, 200.0, 0.0)), [ProvenanceKind::Conflicted; 2], "same outline, other height");
        assert!(!kinds(wall(2, UPPER, 200.0, 5000.0, 2600.0)).contains(&ProvenanceKind::Conflicted), "side by side");
    }

    #[test]
    fn a_shaft_through_two_stacked_solids_is_a_void_in_both() {
        let shapes = [closed_rect(10.0, 10.0, 0.0, 0.0), closed_rect(10.0, 10.0, 0.0, 0.0), closed_rect(4.0, 4.0, 0.0, 0.0)]
            .map(|g| sample_closed_loop(&resolved_segments(&g)));
        let shapes: Vec<Shape<'_>> = shapes.iter().map(|lp| Shape::new("l", lp)).collect();
        let reach = [(0.0, 3000.0), (3000.0, 6000.0), (0.0, 6000.0)];
        let nest = nesting(&shapes, |b, a| shared_reach(reach[b], reach[a]));
        assert_eq!(nested_solids(&nest), vec![(0, vec![2]), (1, vec![2])]);
    }

    #[test]
    fn an_unlinked_section_outline_still_extrudes() {
        let mut p = two_voids();
        p.links.retain(|l| l.b.entity_id != Id(11));
        let solids = synthesize(&p).expect("synth").solids;
        assert_eq!(solids.last().expect("solids").entity_ids, [11, 12, 13].map(Id));
    }
}
