//! Which other view a reference pane may show beside the edited one — a port of the TS app's
//! `viewport2d/referenceViews.ts` (`findEligibleReferenceViews`, `findReferenceViewId`; the fork's
//! rule is by visible cut line, LAMB T602) and `ReferenceView.tsx`'s `splitOrientationFor`.

use super::markers::{compute_cut_lines_for_view, compute_plan_cut_lines_for_view, compute_vertical_cut_lines_for_view};
use super::read::{ProjectRead, ViewKind};
use crate::model::Id;

/// How the canvas splits for a reference pane: `Horizontal` puts the reference below the edited
/// view, `Vertical` side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitOrientation {
    Horizontal,
    Vertical,
}

/// Every view the reference pane may show beside `main`: exactly those whose cut line is drawn in
/// it. For a placed plan, the placed vertical views [`compute_cut_lines_for_view`] draws, whichever
/// plan hosts them, its own first; for a placed vertical view, the placed plans
/// [`compute_plan_cut_lines_for_view`] draws, its host first, then the vertical views
/// [`compute_vertical_cut_lines_for_view`] draws because their cuts cross its own (LAMB T765).
/// Each group is in document order. Never plan with plan or parallel sections. A vertical view whose host is missing or
/// unplaced has no cut line in any plan, so it has none either; nor has a detail, an unplaced or an
/// unknown `main`. This is the one place the rule lives.
pub fn find_eligible_reference_views(p: &impl ProjectRead, main: Id) -> Vec<Id> {
    let Some(m) = p.view(main).filter(|m| m.placement.is_some()) else { return Vec::new() };
    let (drawn, first): (Vec<Id>, Vec<Id>) = match m.kind {
        ViewKind::Plan => {
            let drawn = compute_cut_lines_for_view(p, main).unwrap_or_default().into_iter().map(|c| c.source_view_id).collect();
            (drawn, p.views().filter(|v| v.host_view_id() == Some(main)).map(|v| v.id).collect())
        }
        ViewKind::Vertical => {
            let Some(host) = m.host_view_id().and_then(|h| p.view(h)).filter(|h| h.placement.is_some()) else { return Vec::new() };
            let plans = compute_plan_cut_lines_for_view(p, main).into_iter().map(|c| c.source_view_id);
            let crossing = compute_vertical_cut_lines_for_view(p, main).into_iter().map(|c| c.source_view_id);
            (plans.chain(crossing).collect(), vec![host.id])
        }
        ViewKind::Detail => return Vec::new(),
    };
    let (mut out, rest): (Vec<Id>, Vec<Id>) = drawn.into_iter().partition(|id| first.contains(id));
    out.extend(rest);
    out
}

/// The reference pane's default for `main`: the first eligible view (a vertical's host plan, a
/// plan's first hosted vertical, else the first one hosted elsewhere).
pub fn find_reference_view_id(p: &impl ProjectRead, main: Id) -> Option<Id> {
    find_eligible_reference_views(p, main).into_iter().next()
}

/// `Vertical` (side by side) only when both views are vertical views; otherwise `Horizontal`.
pub fn split_orientation_for(p: &impl ProjectRead, main: Id, reference: Id) -> SplitOrientation {
    let vertical = |id| p.view(id).is_some_and(|v| v.kind == ViewKind::Vertical);
    if vertical(main) && vertical(reference) { SplitOrientation::Vertical } else { SplitOrientation::Horizontal }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::polyline::line2;
    use crate::geometry::{IDENTITY_TRANSFORM, Point2};
    use crate::model::{AnyView, Placement, PlanView, Project, VerticalIntent, VerticalView, empty_project};

    fn plan(id: u64, placed: bool) -> AnyView {
        let placement = placed.then_some(Placement::Plan { level_id: Id(1), cut_elevation: 1200.0, transform: IDENTITY_TRANSFORM });
        AnyView::Plan(PlanView { id: Id(id), name: format!("P{id}"), entities: Vec::new(), placement })
    }

    fn section(id: u64, host: Option<u64>) -> AnyView {
        section_along(id, host, (0.0, 0.0), (1000.0, 0.0))
    }

    fn section_along(id: u64, host: Option<u64>, a: (f64, f64), b: (f64, f64)) -> AnyView {
        let cut = line2(Point2 { x: a.0, y: a.1 }, Point2 { x: b.0, y: b.1 });
        let placement = host.map(|h| Placement::Vertical { cut_line: cut, host_view_id: Id(h), transform: IDENTITY_TRANSFORM, flipped: None });
        AnyView::Vertical(VerticalView { id: Id(id), name: format!("S{id}"), intent: VerticalIntent::Section, entities: Vec::new(), placement })
    }

    fn project(views: Vec<AnyView>) -> Project {
        let mut p = empty_project(None);
        p.views = views;
        p
    }

    #[test]
    fn a_plan_lists_every_placed_vertical_its_own_first() {
        let p = project(vec![section(30, Some(11)), plan(10, true), section(20, Some(10)), plan(11, true), section(21, Some(10)), section(22, None)]);
        assert_eq!(find_eligible_reference_views(&p, Id(10)), [Id(20), Id(21), Id(30)]);
        assert_eq!(find_reference_view_id(&p, Id(10)), Some(Id(20)));
        assert_eq!(find_eligible_reference_views(&p, Id(11)), [Id(30), Id(20), Id(21)]);
    }

    #[test]
    fn a_section_lists_every_placed_plan_its_host_first() {
        let p = project(vec![plan(11, true), section(20, Some(10)), plan(10, true), section(21, Some(10)), plan(12, false)]);
        assert_eq!(find_eligible_reference_views(&p, Id(20)), [Id(10), Id(11)]);
        assert_eq!(find_reference_view_id(&p, Id(21)), Some(Id(10)));
    }

    #[test]
    fn crossing_sections_offer_each_other_after_the_plans_and_parallel_ones_do_not() {
        let p = project(vec![
            section_along(23, Some(11), (500.0, -500.0), (500.0, 500.0)),
            section(20, Some(10)),
            plan(11, true),
            section(21, Some(10)),
            plan(10, true),
            section_along(22, Some(10), (200.0, 0.0), (200.0, 900.0)),
            section_along(24, Some(10), (700.0, 100.0), (700.0, 900.0)),
        ]);
        assert_eq!(find_eligible_reference_views(&p, Id(20)), [Id(10), Id(11), Id(23), Id(22)], "not 21 (parallel) nor 24 (short of it)");
        assert_eq!(find_eligible_reference_views(&p, Id(23)), [Id(11), Id(10), Id(20), Id(21)]);
        assert_eq!(find_eligible_reference_views(&p, Id(24)), [Id(10), Id(11)]);
        assert_eq!(find_reference_view_id(&p, Id(20)), Some(Id(10)), "the host stays the default");
        assert_eq!(split_orientation_for(&p, Id(20), Id(23)), SplitOrientation::Vertical);
    }

    #[test]
    fn a_plan_with_no_section_of_its_own_offers_another_plans() {
        let p = project(vec![plan(10, true), section(20, Some(10)), plan(11, true)]);
        assert_eq!(find_eligible_reference_views(&p, Id(11)), [Id(20)]);
        assert_eq!(find_reference_view_id(&p, Id(11)), Some(Id(20)));
    }

    #[test]
    fn a_section_on_a_missing_or_unplaced_host_pairs_with_nothing() {
        let p = project(vec![plan(10, true), plan(12, false), section(20, Some(12)), section(21, Some(99))]);
        for id in [20, 21, 10] {
            assert!(find_eligible_reference_views(&p, Id(id)).is_empty(), "{id}");
        }
    }

    #[test]
    fn floating_unknown_and_unplaced_have_none() {
        let p = project(vec![plan(10, false), section(20, None), plan(11, true)]);
        assert!(find_eligible_reference_views(&p, Id(10)).is_empty());
        assert!(find_eligible_reference_views(&p, Id(20)).is_empty());
        assert!(find_eligible_reference_views(&p, Id(11)).is_empty(), "a placed plan with nothing on it");
        assert!(find_eligible_reference_views(&p, Id(99)).is_empty());
        assert_eq!(find_reference_view_id(&p, Id(10)), None);
    }

    #[test]
    fn side_by_side_only_for_two_verticals() {
        let p = project(vec![plan(10, true), section(20, Some(10)), section(21, Some(10))]);
        assert_eq!(split_orientation_for(&p, Id(20), Id(21)), SplitOrientation::Vertical);
        assert_eq!(split_orientation_for(&p, Id(10), Id(20)), SplitOrientation::Horizontal);
        assert_eq!(split_orientation_for(&p, Id(20), Id(10)), SplitOrientation::Horizontal);
    }
}
