//! Does slicing the 3D at each view give back what that view draws? (LAMB T751, fork-only.)
//!
//! Every closed `cut` outline is a constraint on the 3D: at the view's cut plane, material lies
//! inside the outline and nowhere else. [`view_mismatches`] compares the two regions, per view and
//! layer, by sampling either side of the midpoint of every edge of both. Material that a plane only
//! touches (a prism's cap lying on it) may count as inside or outside, whichever agrees.
//!
//! Left out, because they say nothing about a slice: elevations (they draw what is beyond their
//! plane), detail and unplaced views, open polylines, unaccepted AI lines, outlines that became
//! surfaces instead of a solid, outlines left flat because nothing gives them a height, and section
//! outlines linked to no plan solid. A solid the view draws no outline of, and none linked to, is
//! unfinished work and never a mismatch.

use std::collections::HashSet;

use super::markers::cut_plane_for_view;
use super::read::{ProjectRead, ViewKind};
use super::solids::SynthesizedSolid;
use super::synthesis::{ClosedLoop, SynthesisResult, closed_loops, solids_with_holes};
use crate::geometry::Point2;
use crate::geometry::halfspace::{HalfSpace, section_polyhedron};
use crate::geometry::tolerance::TOLERANCE;
use crate::geometry::triangulate::point_in_loop;
use crate::model::Id;

/// How far to each side of an edge the regions are sampled, so also the largest offset between an
/// outline and the 3D that still counts as agreement.
const STEP_MM: f64 = 5.0;

/// One place a view and the 3D disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    pub view_id: Id,
    /// Midpoint of the first disagreeing edge, in the view's local 2D.
    pub location: Point2,
    /// `missing`: the drawn outline. Otherwise the view's outlines the solid belongs to, then the
    /// solid's other source entities.
    pub entity_ids: Vec<Id>,
    /// True: the view draws an outline the 3D does not reproduce. False: the 3D has an edge the
    /// view does not draw.
    pub missing: bool,
}

type Loop = Vec<Point2>;

fn edges(lp: &[Point2]) -> impl Iterator<Item = (Point2, Point2)> + '_ {
    lp.iter().copied().zip(lp.iter().copied().cycle().skip(1))
}

/// Even-odd containment in a set of loops.
fn in_loops(loops: &[Loop], p: Point2) -> bool {
    loops.iter().filter(|l| point_in_loop(l, p)).count() % 2 == 1
}

fn near_edge(lp: &[Point2], p: Point2) -> bool {
    edges(lp).any(|(a, b)| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
        (a.x + t * dx - p.x).hypot(a.y + t * dy - p.y) <= TOLERANCE.coincidence_mm
    })
}

/// A solid's cross-section at a view's cut plane, in the view's local 2D.
struct Slice<'a> {
    index: usize,
    solid: &'a SynthesizedSolid,
    at: Vec<Loop>,
    /// The sections just below and just above the plane; they differ from `at` where the solid only
    /// touches it.
    beside: [Vec<Loop>; 2],
    /// The outlines of this view and layer the solid is made from or linked to.
    outlines: Vec<Id>,
    /// Made from an unaccepted AI line.
    proposed: bool,
}

impl Slice<'_> {
    fn may_contain(&self, p: Point2) -> bool {
        in_loops(&self.at, p) || self.beside.iter().any(|b| in_loops(b, p))
    }

    fn surely_contains(&self, p: Point2) -> bool {
        in_loops(&self.at, p) && self.beside.iter().all(|b| in_loops(b, p))
    }

    /// The view draws this solid, so an edge of it the view leaves out is a contradiction.
    fn judged(&self) -> bool {
        !self.proposed && !self.outlines.is_empty()
    }
}

/// The two regions of one view and layer.
struct Regions<'a> {
    /// Each drawn outline with its holes, nested as synthesis nests them.
    drawn: Vec<Vec<Loop>>,
    /// Drawn outlines that are not judged: whatever the 3D has there is accepted.
    open: Vec<Vec<Loop>>,
    slices: Vec<Slice<'a>>,
}

impl Regions<'_> {
    fn disagree_at(&self, p: Point2) -> bool {
        if self.open.iter().any(|shape| in_loops(shape, p)) {
            return false;
        }
        let differs = if self.drawn.iter().any(|shape| in_loops(shape, p)) {
            !self.slices.iter().any(|s| s.may_contain(p))
        } else {
            self.slices.iter().any(|s| s.judged() && s.surely_contains(p))
        };
        differs && !self.drawn.iter().chain(self.slices.iter().map(|s| &s.at)).flatten().any(|lp| near_edge(lp, p))
    }

    /// The midpoint of the first edge of `lp` with a disagreement on either side.
    fn first_bad_edge(&self, lp: &[Point2]) -> Option<Point2> {
        edges(lp).find_map(|(a, b)| {
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = dx.hypot(dy);
            if len <= TOLERANCE.coincidence_mm {
                return None;
            }
            let mid = Point2 { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 };
            let (nx, ny) = (-dy / len * STEP_MM, dx / len * STEP_MM);
            [1.0, -1.0].into_iter().any(|side| self.disagree_at(Point2 { x: mid.x + side * nx, y: mid.y + side * ny })).then_some(mid)
        })
    }
}

/// Every place a placed plan or section and the 3D `synthesis` made from the drawing disagree:
/// views in document order; in each, drawn outlines first, then solids.
pub fn view_mismatches(doc: &impl ProjectRead, synthesis: &SynthesisResult) -> Result<Vec<Mismatch>, String> {
    let mut linked: HashSet<(Id, Id)> = HashSet::new();
    for l in doc.links() {
        linked.insert((l.a.entity_id, l.b.entity_id));
        linked.insert((l.b.entity_id, l.a.entity_id));
    }
    let proposed: HashSet<Id> =
        doc.views().flat_map(|v| doc.entities(v.id).filter(|e| e.ai_origin.is_some_and(|o| !o.accepted)).map(|e| e.id).collect::<Vec<_>>()).collect();
    let surfaced: HashSet<Id> = synthesis.surfaces.iter().map(|s| s.entity_id).collect();
    // A closed `cut` outline is a path only when it has no height.
    let flat_ids: HashSet<Id> = synthesis.paths.iter().map(|p| p.entity_id).collect();

    let plan_ids: HashSet<Id> =
        doc.views().filter(|v| v.kind == ViewKind::Plan).flat_map(|v| doc.entities(v.id).map(|e| e.id).collect::<Vec<_>>()).collect();
    // What the solids are made from, and what is linked to a plan's part in one.
    let sources: HashSet<Id> = synthesis.solids.iter().flat_map(|s| s.entity_ids.iter().copied()).collect();
    let partners = linked.iter().filter(|(a, _)| plan_ids.contains(a) && sources.contains(a)).map(|(_, b)| *b);
    let coordinated: HashSet<Id> = sources.iter().copied().chain(partners).collect();

    let mut out = Vec::new();
    for view in doc.views().filter(|v| !v.elevation) {
        let Some((plane, to_local)) = cut_plane_for_view(doc, view)? else { continue };
        let section = |solid: &SynthesizedSolid, by: f64| -> Result<Vec<Loop>, String> {
            let at = HalfSpace { d: plane.d + by, ..plane };
            section_polyhedron(&solid.faces, at).into_iter().map(|lp| lp.into_iter().map(|p| to_local.map(p)).collect()).collect()
        };
        // An outline that says nothing about the 3D: no height, or a section's linked to no plan solid.
        let unjudged = |id: Id| flat_ids.contains(&id) || (view.kind == ViewKind::Vertical && !coordinated.contains(&id));

        let mut by_layer: Vec<(&str, Vec<ClosedLoop<'_>>)> = Vec::new();
        for lp in closed_loops(doc, view.id).into_iter().filter(|l| !proposed.contains(&l.entity.id)) {
            let layer = lp.entity.layer_id;
            match by_layer.iter_mut().find(|(name, _)| *name == layer) {
                Some((_, loops)) => loops.push(lp),
                None => by_layer.push((layer, vec![lp])),
            }
        }

        let mut reported: HashSet<usize> = HashSet::new();
        for (layer, loops) in &by_layer {
            let mut slices = Vec::new();
            for (index, solid) in synthesis.solids.iter().enumerate() {
                let outlines: Vec<Id> = loops
                    .iter()
                    .map(|l| l.entity.id)
                    .filter(|id| !unjudged(*id) && solid.entity_ids.iter().any(|s| s == id || linked.contains(&(*s, *id))))
                    .collect();
                if solid.layer_id != *layer && outlines.is_empty() {
                    continue;
                }
                let beside = 2.0 * TOLERANCE.coincidence_mm;
                slices.push(Slice {
                    index,
                    solid,
                    at: section(solid, 0.0)?,
                    beside: [section(solid, -beside)?, section(solid, beside)?],
                    outlines,
                    proposed: solid.entity_ids.iter().any(|id| proposed.contains(id)),
                });
            }
            let (mut drawn, mut open) = (Vec::new(), Vec::new());
            for (outer, holes) in solids_with_holes(loops) {
                let shape = std::iter::once(outer).chain(holes).filter_map(|i| loops.get(i)).map(|l| l.loop2.clone()).collect();
                let is_open = loops.get(outer).is_some_and(|l| unjudged(l.entity.id));
                if is_open { open.push(shape) } else { drawn.push(shape) }
            }
            let regions = Regions { drawn, open, slices };

            for lp in loops.iter().filter(|l| !surfaced.contains(&l.entity.id) && !unjudged(l.entity.id)) {
                if let Some(location) = regions.first_bad_edge(&lp.loop2) {
                    out.push(Mismatch { view_id: view.id, location, entity_ids: vec![lp.entity.id], missing: true });
                }
            }
            for s in regions.slices.iter().filter(|s| s.judged()) {
                if reported.contains(&s.index) {
                    continue;
                }
                if let Some(location) = s.at.iter().find_map(|lp| regions.first_bad_edge(lp)) {
                    reported.insert(s.index);
                    let rest = s.solid.entity_ids.iter().filter(|id| !s.outlines.contains(id));
                    let entity_ids = s.outlines.iter().chain(rest).copied().collect();
                    out.push(Mismatch { view_id: view.id, location, entity_ids, missing: false });
                }
            }
        }
    }
    // Drawn outlines first within a view, whatever their layer.
    let order: Vec<Id> = doc.views().map(|v| v.id).collect();
    out.sort_by_key(|m| (order.iter().position(|v| *v == m.view_id), !m.missing));
    Ok(out)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::derivation::synthesis::synthesize;
    use crate::geometry::transform2d::IDENTITY_TRANSFORM;
    use crate::geometry::{PolySegment, Polyline2};
    use crate::model::{
        Actor, AiOrigin, AnyView, DrawingEntity, EntityGeometry, LineRole, LinkAnchor, LinkOrigin, LinkRecord, Placement, PlanView, Project,
        VerticalIntent, VerticalView, empty_project,
    };

    const PLAN: Id = Id(100);
    const UPPER: Id = Id(101);
    const SECTION: Id = Id(200);

    fn line_to(x: f64, y: f64) -> PolySegment {
        PolySegment { to: Point2 { x, y }, bulge: 0.0, corner_at_to: None }
    }

    /// Segments: 0 bottom, 1 right, 2 top, 3 left (drawn downwards).
    fn rect(id: u64, view: Id, (x0, y0): (f64, f64), (x1, y1): (f64, f64)) -> DrawingEntity {
        let geometry = Polyline2 {
            start: Point2 { x: x0, y: y0 },
            segments: vec![line_to(x1, y0), line_to(x1, y1), line_to(x0, y1), line_to(x0, y0)],
            closed: true,
        };
        DrawingEntity {
            id: Id(id),
            view_id: view,
            role: LineRole::Cut,
            layer_id: "layer-0".into(),
            geometry: EntityGeometry::Polyline { geometry },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        }
    }

    fn plan(id: Id, cut_elevation: f64, entities: Vec<DrawingEntity>) -> AnyView {
        let placement = Placement::Plan { level_id: Id(1), cut_elevation, transform: IDENTITY_TRANSFORM };
        AnyView::Plan(PlanView { id, name: format!("plan {id}"), entities, placement: Some(placement) })
    }

    /// Along plan y = 4000 from x = 0, so section local = (x, z).
    fn section(intent: VerticalIntent, entities: Vec<DrawingEntity>) -> AnyView {
        let cut_line = Polyline2 { start: Point2 { x: 0.0, y: 4000.0 }, segments: vec![line_to(10000.0, 4000.0)], closed: false };
        let placement = Placement::Vertical { cut_line, host_view_id: PLAN, transform: IDENTITY_TRANSFORM, flipped: None };
        AnyView::Vertical(VerticalView { id: SECTION, name: "section".into(), intent, entities, placement: Some(placement) })
    }

    fn bounds(e: &DrawingEntity) -> (Point2, Point2) {
        let EntityGeometry::Polyline { geometry: g } = &e.geometry else { panic!("not a polyline") };
        (g.start, g.segments[1].to)
    }

    fn project(views: Vec<AnyView>) -> Project {
        let mut p = empty_project(None);
        p.views = views;
        p
    }

    /// Links both uprights of the section rectangle to the sides of the plan rectangle they cross.
    fn link(p: &mut Project, plan_rect: u64, section_rect: u64) {
        let find = |id: u64| p.views.iter().flat_map(|v| v.entities()).find(|e| e.id == Id(id)).expect("entity");
        let (plan_view, (p0, p1), (s0, s1)) = (find(plan_rect).view_id, bounds(find(plan_rect)), bounds(find(section_rect)));
        let cut = p
            .views
            .iter()
            .find_map(|v| match v.placement() {
                Some(Placement::Plan { cut_elevation, .. }) if v.id() == plan_view => Some(*cut_elevation),
                _ => None,
            })
            .expect("plan");
        for segment_index in [1, 3] {
            let along = |v: f64, lo: f64, hi: f64| if segment_index == 1 { (v - lo) / (hi - lo) } else { (hi - v) / (hi - lo) };
            p.links.push(LinkRecord {
                id: Id(1000 + p.links.len() as u64),
                a: LinkAnchor { entity_id: Id(plan_rect), segment_index, segment_param: along(4000.0, p0.y, p1.y) },
                b: LinkAnchor { entity_id: Id(section_rect), segment_index, segment_param: along(cut, s0.y, s1.y) },
                origin: LinkOrigin::Explicit,
                created_at: String::new(),
                created_by: Actor::User { user_id: "u".into() },
                stale: None,
            });
        }
    }

    /// Two storeys of void in one outer shape: plans at 1000 and 4000, each an outline (1, 3) and a
    /// void (2, 4), and a section along y = 4000 with the outline (11) and both voids (12, 13), every
    /// upright linked to the plan lines it crosses.
    pub(in crate::derivation) fn two_voids() -> Project {
        let storey = |view, id| vec![rect(id, view, (0.0, 0.0), (10000.0, 8000.0)), rect(id + 1, view, (200.0, 200.0), (9800.0, 7800.0))];
        let mut p = project(vec![
            plan(PLAN, 1000.0, storey(PLAN, 1)),
            plan(UPPER, 4000.0, storey(UPPER, 3)),
            section(
                VerticalIntent::Section,
                vec![
                    rect(11, SECTION, (0.0, -300.0), (10000.0, 6300.0)),
                    rect(12, SECTION, (200.0, 0.0), (9800.0, 2700.0)),
                    rect(13, SECTION, (200.0, 3300.0), (9800.0, 6000.0)),
                ],
            ),
        ]);
        for (plan_rect, section_rect) in [(1, 11), (3, 11), (2, 12), (4, 13)] {
            link(&mut p, plan_rect, section_rect);
        }
        p
    }

    fn check(p: &Project) -> Vec<Mismatch> {
        view_mismatches(p, &synthesize(p).expect("synth")).expect("check")
    }

    /// A 5000 x 8000 plan rectangle linked to a section rectangle reaching `right`.
    fn linked_box(right: f64) -> Project {
        let mut p = project(vec![
            plan(PLAN, 1000.0, vec![rect(1, PLAN, (0.0, 0.0), (5000.0, 8000.0))]),
            section(VerticalIntent::Section, vec![rect(11, SECTION, (0.0, 0.0), (right, 2700.0))]),
        ]);
        link(&mut p, 1, 11);
        p
    }

    #[test]
    fn a_linked_plan_and_section_agree() {
        assert_eq!(check(&linked_box(5000.0)), vec![]);
        assert_eq!(check(&linked_box(5004.0)), vec![], "within the sampling step");
    }

    #[test]
    fn a_section_wider_than_the_plan_is_reported_on_the_wide_side() {
        let found = check(&linked_box(5500.0));
        let at = |x| Point2 { x, y: 1350.0 };
        assert_eq!(
            found,
            vec![
                Mismatch { view_id: SECTION, location: at(5500.0), entity_ids: vec![Id(11)], missing: true },
                Mismatch { view_id: SECTION, location: at(5000.0), entity_ids: vec![Id(11), Id(1)], missing: false },
            ]
        );
    }

    #[test]
    fn a_plan_with_nothing_drawn_or_linked_in_section_is_no_mismatch() {
        let outline = || rect(1, PLAN, (0.0, 0.0), (5000.0, 8000.0));
        assert_eq!(check(&project(vec![plan(PLAN, 1000.0, vec![outline()])])), vec![], "it has no height");
        let empty = section(VerticalIntent::Section, vec![]);
        assert_eq!(check(&project(vec![plan(PLAN, 1000.0, vec![outline()]), empty])), vec![]);
        // Another wall in the same section, touching where the undrawn one is.
        let other = section(VerticalIntent::Section, vec![rect(11, SECTION, (5000.0, 1000.0), (6000.0, 3700.0))]);
        assert_eq!(check(&project(vec![plan(PLAN, 1000.0, vec![outline()]), other])), vec![]);
    }

    #[test]
    fn a_neighbour_of_a_flat_outline_is_not_blamed_for_it() {
        // Undrawn in section, so flat, and sharing the linked wall's right edge.
        let mut p = linked_box(5000.0);
        let Some(AnyView::Plan(v)) = p.views.get_mut(0) else { panic!("no plan") };
        v.entities.push(rect(2, PLAN, (5000.0, 0.0), (9000.0, 8000.0)));
        assert_eq!(synthesize(&p).expect("synth").paths.len(), 4);
        assert_eq!(check(&p), vec![]);
    }

    #[test]
    fn open_section_lines_are_not_judged() {
        let mut p = linked_box(5000.0);
        let Some(AnyView::Vertical(v)) = p.views.get_mut(1) else { panic!("no section") };
        let EntityGeometry::Polyline { geometry } = &mut v.entities[0].geometry else { panic!("not a polyline") };
        geometry.closed = false;
        assert_eq!(check(&p), vec![]);
    }

    #[test]
    fn overlapping_outlines_on_one_layer_agree() {
        let p =
            project(vec![plan(PLAN, 1000.0, vec![rect(1, PLAN, (0.0, 0.0), (5000.0, 200.0)), rect(2, PLAN, (2000.0, -1000.0), (2200.0, 3000.0))])]);
        assert_eq!(check(&p), vec![]);
    }

    #[test]
    fn elevations_and_unaccepted_ai_outlines_are_left_out() {
        let mut p = linked_box(5500.0);
        let Some(AnyView::Vertical(v)) = p.views.get_mut(1) else { panic!("no section") };
        v.intent = VerticalIntent::Elevation;
        assert_eq!(check(&p), vec![]);
        let Some(AnyView::Vertical(v)) = p.views.get_mut(1) else { panic!("no section") };
        v.intent = VerticalIntent::Section;
        v.entities[0].ai_origin = Some(AiOrigin {
            proposal_id: "p".into(),
            accepted: false,
            assumption_note: None,
            source_entity_id: None,
            swept_geometry: None,
            producer: None,
        });
        assert_eq!(check(&p), vec![]);
    }

    #[test]
    fn a_section_outline_linked_to_no_plan_solid_is_not_judged() {
        let stray = || rect(12, SECTION, (5000.0, 500.0), (7000.0, 900.0));
        assert_eq!(check(&project(vec![plan(PLAN, 1000.0, vec![]), section(VerticalIntent::Section, vec![stray()])])), vec![]);
        // Beside a linked one, which is still judged.
        for (right, found) in [(5000.0, 0), (5500.0, 2)] {
            let mut p = linked_box(right);
            let Some(AnyView::Vertical(v)) = p.views.get_mut(1) else { panic!("no section") };
            v.entities.push(stray());
            assert_eq!(check(&p).len(), found, "{right}");
        }
    }

    #[test]
    fn two_voids_agree_in_every_view() {
        assert_eq!(check(&two_voids()), vec![]);
    }
}
