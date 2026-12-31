//! The lot of a site plan (LAMB T867): its outline, its area and how much of it the building covers.
//!
//! The lot is the closed polyline drawn in the site plan ([`crate::schema::LambDocument::is_site_plan`]) that holds every
//! building outline LAMB keeps there ([`crate::annotations::site_loops`]), the largest when several do, on
//! any layer. A building may stand on the lot line. Lines, arcs and open polylines that only join end to
//! end are not a lot. Bulges count, and a virtual corner counts as it is drawn.
//!
//! The footprint is the area inside those outlines, the outer wall faces of one level without roof
//! overhangs: several buildings add up and a courtyard marked outside comes off.

use cadcraft_doc::{Drawing, Entity, EntityKind};
use lamb_core::geometry::fillet::resolve_virtual_polyline;
use lamb_core::geometry::polyline::{closest_point_on_segment, point_at_param, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::triangulate::{point_in_loop, polygon_area_signed};
use lamb_core::geometry::{Point2, Polyline2, ResolvedSegment};
use lamb_core::model::Id;

use crate::annotations::site_loops;
use crate::convert::{Flattened, apply_corners, to_polyline};
use crate::project::DrawingProject;
use crate::schema::{read_entity_data, view_block_name};

/// A measured lot.
#[derive(Clone, Debug, PartialEq)]
pub struct Lot {
    /// The site plan it is drawn in.
    pub plan: String,
    /// The other site plans with a lot, in document order.
    pub others: Vec<String>,
    pub area_m2: f64,
    pub footprint_m2: f64,
}

impl Lot {
    /// How much of the lot the building covers, in percent.
    pub fn coverage(&self) -> f64 {
        self.footprint_m2 / self.area_m2 * 100.0
    }
}

/// What the site plans of a drawing say about the lot.
#[derive(Clone, Debug, PartialEq)]
pub enum SiteLot {
    /// No site plan, or no building outline to show in one.
    NoSite,
    /// No site plan has a lot; the name of the first.
    NotClosed(String),
    Measured(Lot),
}

impl SiteLot {
    pub fn lot(&self) -> Option<&Lot> {
        match self {
            SiteLot::Measured(lot) => Some(lot),
            SiteLot::NoSite | SiteLot::NotClosed(_) => None,
        }
    }
}

/// The lot of the first site plan, in document order, that has one. An unreadable drawing has none.
pub fn site_lot(d: &Drawing) -> SiteLot {
    let Ok(dp) = DrawingProject::new(d) else { return SiteLot::NoSite };
    let doc = dp.document();
    let sites: Vec<_> = doc.views.iter().filter(|v| doc.is_site_plan(v.id())).collect();
    let Some(first) = sites.first() else { return SiteLot::NoSite };
    let building = match site_loops(&dp, &[]) {
        Ok(loops) if !loops.is_empty() => loops,
        _ => return SiteLot::NoSite,
    };
    let mut lots = sites.iter().filter_map(|v| Some((v.name(), lot_outline(d, v.id(), &building)?)));
    let Some((plan, outline)) = lots.next() else { return SiteLot::NotClosed(first.name().to_owned()) };
    SiteLot::Measured(Lot {
        plan: plan.to_owned(),
        others: lots.map(|(name, _)| name.to_owned()).collect(),
        area_m2: area_mm2(&outline) / 1e6,
        footprint_m2: footprint_mm2(&building) / 1e6,
    })
}

/// The largest closed polyline drawn in site plan `site` that holds every loop of `building`, as drawn
/// (virtual corners resolved), in the site plan's coordinates.
pub(crate) fn lot_outline(d: &Drawing, site: Id, building: &[Vec<Point2>]) -> Option<Polyline2> {
    let block = d.block(&view_block_name(site))?;
    let closed = block.entities.iter().filter_map(|e| closed_polyline(e));
    let holding = closed.filter(|p| {
        let round = sampled(p);
        building.iter().all(|b| holds(&round, b))
    });
    holding.map(|p| (area_mm2(&p), p)).filter(|(area, _)| *area > 0.0).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p)| p)
}

/// `e` as it is drawn when it is a closed polyline. One with width draws its virtual corners sharp
/// ([`crate::rounding`]).
fn closed_polyline(e: &Entity) -> Option<Polyline2> {
    if !matches!(&e.kind, EntityKind::LwPolyline(lw) if lw.closed) {
        return None;
    }
    let made = to_polyline(e).ok()?;
    let mut p = made.polyline;
    if !made.warnings.contains(&Flattened::Width)
        && let Ok(data) = read_entity_data(&e.common)
    {
        apply_corners(&mut p, &data.corners);
    }
    Some(resolve_virtual_polyline(&p))
}

/// The included angle and radius of an arc segment, `None` for a straight one.
fn arc_of(s: &ResolvedSegment) -> Option<(f64, f64)> {
    let b = s.bulge.abs();
    let chord = (s.to.x - s.from.x).hypot(s.to.y - s.from.y);
    (b > 1e-12 && chord > 1e-9).then(|| (4.0 * b.atan(), chord * (1.0 + b * b) / (4.0 * b)))
}

/// The area inside closed `p`, its arcs exact.
fn area_mm2(p: &Polyline2) -> f64 {
    let segments = resolved_segments(p);
    let corners: Vec<Point2> = segments.iter().map(|s| s.from).collect();
    // An arc bulging to the right of the way round adds the piece between it and its chord.
    let pieces: f64 = segments.iter().filter_map(|s| arc_of(s).map(|(angle, r)| s.bulge.signum() * r * r * (angle - angle.sin()) / 2.0)).sum();
    (polygon_area_signed(&corners) + pieces).abs()
}

/// Closed `p` as points, no arc further from its chords than the coincidence tolerance.
fn sampled(p: &Polyline2) -> Vec<Point2> {
    let mut out = Vec::new();
    for s in resolved_segments(p) {
        out.push(s.from);
        let Some((angle, r)) = arc_of(&s) else { continue };
        // A chord over angle a stands r·a²/8 off its arc.
        let n = (angle * (r / (8.0 * TOLERANCE.coincidence_mm)).sqrt()).ceil().clamp(1.0, 5000.0) as u32;
        out.extend((1..n).map(|i| point_at_param(&s, f64::from(i) / f64::from(n))));
    }
    out
}

/// The area inside the buildings' outlines: a loop standing in an even number of others adds its own, one
/// in an odd number is a courtyard and comes off.
fn footprint_mm2(building: &[Vec<Point2>]) -> f64 {
    let signed = building.iter().enumerate().map(|(i, b)| {
        let round = building.iter().enumerate().filter(|(k, other)| *k != i && holds(other, b)).count();
        let area = polygon_area_signed(b).abs();
        if round % 2 == 0 { area } else { -area }
    });
    signed.sum()
}

/// The sides of closed loop `l`.
fn sides(l: &[Point2]) -> impl Iterator<Item = (Point2, Point2)> + '_ {
    l.iter().copied().zip(l.iter().copied().cycle().skip(1))
}

/// Whether all of loop `inner` is inside loop `outer` or on it.
fn holds(outer: &[Point2], inner: &[Point2]) -> bool {
    let within = |p: Point2| {
        point_in_loop(outer, p)
            || sides(outer).any(|(from, to)| {
                closest_point_on_segment(&ResolvedSegment { index: 0, from, to, bulge: 0.0 }, p).distance <= TOLERANCE.coincidence_mm
            })
    };
    sides(inner)
        .all(|(a, b)| within(a) && within(Point2 { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 }) && !sides(outer).any(|(c, d)| cross(a, b, c, d)))
}

/// Whether segments `a`–`b` and `c`–`d` pass through each other; touching is not crossing.
fn cross(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    let off = |from: Point2, to: Point2, p: Point2| {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let len = dx.hypot(dy);
        if len > 0.0 { (dx * (p.y - from.y) - dy * (p.x - from.x)) / len } else { 0.0 }
    };
    let split = |s: f64, t: f64| s.min(t) < -TOLERANCE.coincidence_mm && s.max(t) > TOLERANCE.coincidence_mm;
    split(off(a, b, c), off(a, b, d)) && split(off(c, d, a), off(c, d, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lamb_core::geometry::{PolySegment, VirtualCornerEntry};

    fn pt(x: f64, y: f64) -> Point2 {
        Point2 { x, y }
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point2> {
        vec![pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]
    }

    /// A closed polyline through `pts`, each with the bulge of the side it starts.
    fn closed(pts: &[(f64, f64, f64)]) -> Polyline2 {
        let to = pts.iter().cycle().skip(1);
        let segments = pts.iter().zip(to).map(|(a, b)| PolySegment { to: pt(b.0, b.1), bulge: a.2, corner_at_to: None }).collect();
        Polyline2 { start: pts.first().map_or(pt(0.0, 0.0), |p| pt(p.0, p.1)), segments, closed: true }
    }

    #[test]
    fn an_arc_side_adds_outward_and_comes_off_inward_either_way_round() {
        // A 20 × 10 rectangle with a half circle of radius 5 on its east side.
        let half = std::f64::consts::PI * 25.0 / 2.0;
        for (bulge, want) in [(1.0, 200.0 + half), (-1.0, 200.0 - half)] {
            let ccw = closed(&[(0.0, 0.0, 0.0), (20.0, 0.0, bulge), (20.0, 10.0, 0.0), (0.0, 10.0, 0.0)]);
            let cw = closed(&[(0.0, 10.0, 0.0), (20.0, 10.0, -bulge), (20.0, 0.0, 0.0), (0.0, 0.0, 0.0)]);
            assert!((area_mm2(&ccw) - want).abs() < 1e-9, "{}", area_mm2(&ccw));
            assert!((area_mm2(&cw) - want).abs() < 1e-9, "{}", area_mm2(&cw));
        }
    }

    #[test]
    fn a_filleted_corner_loses_the_square_less_the_quarter_circle() {
        let mut p = closed(&[(0.0, 0.0, 0.0), (20000.0, 0.0, 0.0), (20000.0, 10000.0, 0.0), (0.0, 10000.0, 0.0)]);
        p.segments[0].corner_at_to = Some(VirtualCornerEntry::Fillet { radius: 2000.0 });
        let want = 2e8 - 4e6 * (1.0 - std::f64::consts::FRAC_PI_4);
        assert!((area_mm2(&resolve_virtual_polyline(&p)) - want).abs() < 1e-3);
    }

    #[test]
    fn a_sampled_arc_stays_within_the_tolerance() {
        // Half circle of radius 50 m about (0, 0): every chord's middle is as far out as the tolerance lets it.
        let points = sampled(&closed(&[(0.0, -50000.0, 1.0), (0.0, 50000.0, 0.0)]));
        assert!(points.len() > 10);
        for (a, b) in sides(&points).take(points.len() - 1) {
            let r = ((a.x + b.x) / 2.0).hypot((a.y + b.y) / 2.0);
            assert!((50000.0 - r).abs() <= TOLERANCE.coincidence_mm + 1e-6, "{r}");
        }
    }

    #[test]
    fn a_loop_holds_what_is_inside_or_on_it_and_not_what_leaves_it() {
        let lot = rect(0.0, 0.0, 10000.0, 10000.0);
        assert!(holds(&lot, &rect(2000.0, 2000.0, 4000.0, 4000.0)));
        assert!(holds(&lot, &rect(0.0, 0.0, 4000.0, 4000.0)), "on the lot line");
        assert!(!holds(&lot, &rect(8000.0, 2000.0, 12000.0, 4000.0)), "half out");
        assert!(!holds(&lot, &rect(10000.0, 0.0, 12000.0, 4000.0)), "beside it");
        // A slot from the north, 1 m wide, down through the middle.
        let slotted = [(0, 0), (10000, 0), (10000, 10000), (6000, 10000), (6000, 1000), (5000, 1000), (5000, 10000), (0, 10000)]
            .map(|(x, y)| pt(f64::from(x), f64::from(y)));
        assert!(!holds(&slotted, &rect(1000.0, 2000.0, 7000.0, 4000.0)), "its corners are inside, the slot crosses it");
        assert!(!holds(&slotted, &rect(5000.0, 1000.0, 6000.0, 10000.0)), "it fills the slot");
    }

    #[test]
    fn a_courtyard_comes_off_and_a_building_in_it_adds() {
        let loops =
            [rect(0.0, 0.0, 12.0e3, 12.0e3), rect(4.2e3, 4.2e3, 7.8e3, 7.8e3), rect(5.3e3, 5.3e3, 6.7e3, 6.7e3), rect(12.0e3, 0.0, 15.0e3, 6.0e3)];
        // 144 − 12.96 + 1.96 and a garage against the house, 18.
        assert!((footprint_mm2(&loops) / 1e6 - 151.0).abs() < 1e-9);
    }
}
