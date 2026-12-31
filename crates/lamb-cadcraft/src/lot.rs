//! The lot of a site plan (LAMB T867): its outline, its area and how much of it the building covers.
//!
//! The lot is the closed polyline drawn in the site plan ([`crate::schema::LambDocument::is_site_plan`]) that holds every
//! building outline LAMB keeps there ([`crate::annotations::site_loops`]), the largest when several do, on
//! any layer. A building may stand on the lot line. Lines, arcs and open polylines that only join end to
//! end are not a lot. Bulges count, and a virtual corner counts as it is drawn.
//!
//! The footprint is the area inside those outlines, the outer wall faces of one level without roof
//! overhangs: several buildings add up and a courtyard marked outside comes off.
//!
//! [`setbacks`] measures how far the building stands from each straight side of the lot, for AUTODIM on a
//! site plan (LAMB T868).

use cadcraft_doc::{Drawing, Entity, EntityKind};
use lamb_core::geometry::fillet::resolve_virtual_polyline;
use lamb_core::geometry::point::{add2, cross2, dist2, dot2, normalize2, scale2, sub2};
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
pub(crate) fn sampled(p: &Polyline2) -> Vec<Point2> {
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
pub(crate) fn holds(outer: &[Point2], inner: &[Point2]) -> bool {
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
pub(crate) fn cross(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    let off = |from: Point2, to: Point2, p: Point2| {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let len = dx.hypot(dy);
        if len > 0.0 { (dx * (p.y - from.y) - dy * (p.x - from.x)) / len } else { 0.0 }
    };
    let split = |s: f64, t: f64| s.min(t) < -TOLERANCE.coincidence_mm && s.max(t) > TOLERANCE.coincidence_mm;
    split(off(a, b, c), off(a, b, d)) && split(off(c, d, a), off(c, d, b))
}

/// How far the building stands from one straight side of the lot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Setback {
    /// The building's nearest point to the side, the middle of a wall parallel to it.
    pub wall: Point2,
    /// The point of the side square to `wall`.
    pub foot: Point2,
    /// The wall is as near this far either way along it from `wall`: zero at a corner.
    pub reach: Point2,
}

/// A setback shorter than this is none, mm.
const NO_SETBACK_MM: f64 = 1.0;

/// The setback of `building` from each side of closed `lot`, and how many sides have none: an arc, one the
/// nearest building touches, and one whose nearest point of the building is not opposite it.
pub(crate) fn setbacks(lot: &Polyline2, building: &[Vec<Point2>]) -> (Vec<Setback>, usize) {
    let round = sampled(lot);
    let (straight, arcs) = lot_sides(lot);
    let found: Vec<Setback> = straight.iter().filter_map(|&side| setback(side, &round, building)).collect();
    let none = arcs + straight.len() - found.len();
    (found, none)
}

/// The straight sides of closed `lot`, a corner that does not turn left out, and how many arcs it has.
fn lot_sides(lot: &Polyline2) -> (Vec<(Point2, Point2)>, usize) {
    // One side from the start of `a` to the end of `b`, when `b` carries straight on from `a`.
    let joined = |a: (Point2, Point2), b: (Point2, Point2)| {
        let (u, w) = (normalize2(sub2(a.1, a.0)), normalize2(sub2(b.1, b.0)));
        let whole = normalize2(sub2(b.1, a.0));
        let straight = dot2(u, w) > 0.0
            && cross2(u, w).abs() <= TOLERANCE.angle_deg.to_radians().sin()
            && cross2(whole, sub2(a.1, a.0)).abs() <= TOLERANCE.coincidence_mm;
        straight.then_some((a.0, b.1))
    };
    let mut out: Vec<Option<(Point2, Point2)>> = Vec::new();
    for s in resolved_segments(lot).iter().filter(|s| dist2(s.from, s.to) > TOLERANCE.coincidence_mm) {
        let side = arc_of(s).is_none().then_some((s.from, s.to));
        let before = out.last().copied().flatten();
        let longer = before.zip(side).and_then(|(a, b)| joined(a, b));
        if longer.is_some() {
            out.pop();
        }
        out.push(longer.or(side));
    }
    // The first side may carry on from the last.
    let (first, last) = (out.first().copied().flatten(), out.last().copied().flatten());
    if out.len() > 1
        && let Some(whole) = last.zip(first).and_then(|(a, b)| joined(a, b))
    {
        out.pop();
        if let Some(slot) = out.first_mut() {
            *slot = Some(whole);
        }
    }
    let arcs = out.iter().filter(|s| s.is_none()).count();
    (out.into_iter().flatten().collect(), arcs)
}

/// The setback of `building` from the side `p`–`q` of the lot whose outline is `lot`.
fn setback((p, q): (Point2, Point2), lot: &[Point2], building: &[Vec<Point2>]) -> Option<Setback> {
    let tol = TOLERANCE.coincidence_mm;
    let (len, u) = (dist2(p, q), normalize2(sub2(q, p)));
    // Unit into the lot.
    let into = if polygon_area_signed(lot) > 0.0 { Point2 { x: -u.y, y: u.x } } else { Point2 { x: u.y, y: -u.x } };
    let along = |c: Point2| dot2(sub2(c, p), u);
    let off = |c: Point2| dot2(sub2(c, p), into);
    let opposite = |c: Point2| (-tol..=len + tol).contains(&along(c));
    let walls = || building.iter().flat_map(|b| sides(b));

    // The nearest point of the building is one of its corners or opposite an end of the side. One behind the
    // side's line stands before another part of the lot.
    let near: Vec<Point2> = walls()
        .flat_map(|(from, to)| {
            let wall = ResolvedSegment { index: 0, from, to, bulge: 0.0 };
            [from, closest_point_on_segment(&wall, p).point, closest_point_on_segment(&wall, q).point]
        })
        .filter(|c| off(*c) > if opposite(*c) { -tol } else { NO_SETBACK_MM })
        .collect();
    let apart = |c: Point2| off(c).hypot((-along(c)).max(along(c) - len).max(0.0));
    let least = near.iter().map(|c| apart(*c)).reduce(f64::min)?;
    if least < NO_SETBACK_MM {
        return None;
    }
    let nearest = |c: Point2| off(c) > 0.0 && off(c) <= least + tol;
    let corner = near.iter().copied().filter(|c| opposite(*c) && nearest(*c)).min_by(|a, b| off(*a).total_cmp(&off(*b)))?;

    // The walls that are all as near, as stretches of the side, those that carry on from each other joined.
    let mut level: Vec<(f64, f64)> = walls()
        .filter(|(a, b)| nearest(*a) && nearest(*b))
        .map(|(a, b)| (along(a).min(along(b)).max(0.0), along(a).max(along(b)).min(len)))
        .filter(|(lo, hi)| hi - lo > tol)
        .collect();
    level.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stretches: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in level {
        match stretches.last_mut() {
            Some(s) if lo <= s.1 + tol => s.1 = s.1.max(hi),
            _ => stretches.push((lo, hi)),
        }
    }
    // The longest, the first of equals.
    let longest = stretches.into_iter().rev().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));

    let setback = off(corner);
    let foot = |s: f64| add2(p, scale2(u, s));
    let wall = |s: f64| add2(foot(s), scale2(into, setback));
    let (lo, hi) = longest.unwrap_or((along(corner), along(corner)));
    let mid = (lo + hi) / 2.0;
    if !holds(lot, &[wall(mid), foot(mid)]) {
        return None;
    }
    let slides = hi > lo && holds(lot, &[wall(lo), wall(hi), foot(hi), foot(lo)]);
    Some(Setback { wall: wall(mid), foot: foot(mid), reach: scale2(u, if slides { (hi - lo) / 2.0 } else { 0.0 }) })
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

    /// Each setback of `building` in a lot through `lot` as (length, wall point), to the mm, and how many sides have none.
    fn measured(lot: &[(f64, f64, f64)], building: &[Vec<Point2>]) -> (Vec<(i64, [i64; 2])>, usize) {
        let mm = |x: f64| x.round() as i64;
        let (found, none) = setbacks(&closed(lot), building);
        for s in &found {
            let (across, along) = (sub2(s.foot, s.wall), s.reach);
            assert!(dot2(across, along).abs() < 1e-3, "square to the side: {s:?}");
        }
        (found.iter().map(|s| (mm(dist2(s.wall, s.foot)), [mm(s.wall.x), mm(s.wall.y)])).collect(), none)
    }

    #[test]
    fn a_house_square_in_its_lot_has_four_setbacks_from_the_middles_of_its_walls_either_way_round() {
        let house = [rect(0.0, 0.0, 9600.0, 7200.0)];
        let mut lot = vec![(-4200.0, -9000.0, 0.0), (13800.0, -9000.0, 0.0), (13800.0, 23000.0, 0.0), (-4200.0, 23000.0, 0.0)];
        let want = [(9000, [4800, 0]), (4200, [9600, 3600]), (15800, [4800, 7200]), (4200, [0, 3600])];
        assert_eq!(measured(&lot, &house), (want.to_vec(), 0));
        let (found, _) = setbacks(&closed(&lot), &house);
        assert_eq!(found.first().map(|s| s.reach), Some(pt(4800.0, 0.0)), "it may slide along the whole wall");
        lot.reverse();
        let mut back = measured(&lot, &house).0;
        back.sort();
        let mut want = want.to_vec();
        want.sort();
        assert_eq!(back, want);
        // A corner in the middle of the south side, and the start of the polyline, divide nothing.
        let cut = [(4800.0, -9000.0, 0.0), (13800.0, -9000.0, 0.0), (13800.0, 23000.0, 0.0), (-4200.0, 23000.0, 0.0), (-4200.0, -9000.0, 0.0)];
        let mut got = measured(&cut, &house);
        got.0.sort();
        assert_eq!(got, (want, 0));
    }

    #[test]
    fn a_slanting_side_is_measured_square_to_it_from_the_nearest_corner() {
        // The east side runs from (20000, 0) to (12000, 16000), 1 across to 2 up: its line is 2x + y = 40000.
        let lot = [(0.0, 0.0, 0.0), (20000.0, 0.0, 0.0), (12000.0, 16000.0, 0.0), (0.0, 16000.0, 0.0)];
        let (found, none) = setbacks(&closed(&lot), &[rect(2000.0, 3000.0, 10000.0, 9000.0)]);
        assert_eq!((found.len(), none), (4, 0));
        // From the corner (10000, 9000): (40000 − 29000) / √5, to (10000 + 4400, 9000 + 2200).
        let east = found[1];
        assert!((dist2(east.wall, east.foot) - 11000.0 / 5f64.sqrt()).abs() < 1e-6, "{east:?}");
        assert!(dist2(east.wall, pt(10000.0, 9000.0)) < 1e-6 && dist2(east.foot, pt(14400.0, 11200.0)) < 1e-6, "{east:?}");
        assert_eq!(east.reach, pt(0.0, 0.0), "a corner has nowhere to slide");
    }

    #[test]
    fn an_arc_side_one_not_opposite_the_building_and_one_it_touches_have_none() {
        let house = [rect(2000.0, 2000.0, 8000.0, 7000.0)];
        // The north side an arc bulging out.
        let arched = [(0.0, 0.0, 0.0), (10000.0, 0.0, 0.0), (10000.0, 10000.0, 0.5), (0.0, 10000.0, 0.0)];
        assert_eq!(measured(&arched, &house), (vec![(2000, [5000, 2000]), (2000, [8000, 4500]), (2000, [2000, 4500])], 1));
        // An L: the sides from (20000, 10000) to (10000, 10000), and from there up to (10000, 20000), stand past
        // the house's corner.
        let ell =
            [(0.0, 0.0, 0.0), (20000.0, 0.0, 0.0), (20000.0, 10000.0, 0.0), (10000.0, 10000.0, 0.0), (10000.0, 20000.0, 0.0), (0.0, 20000.0, 0.0)];
        let (got, none) = measured(&ell, &house);
        assert_eq!((got, none), (vec![(2000, [5000, 2000]), (12000, [8000, 4500]), (13000, [5000, 7000]), (2000, [2000, 4500])], 2));
        // On the west lot line, and half a millimetre off the south one.
        let square = [(2000.0, 1999.5, 0.0), (10000.0, 1999.5, 0.0), (10000.0, 10000.0, 0.0), (2000.0, 10000.0, 0.0)];
        assert_eq!(measured(&square, &house), (vec![(2000, [8000, 4500]), (3000, [5000, 7000])], 2));
    }

    #[test]
    fn the_nearest_of_several_buildings_is_measured_to_each_side() {
        let buildings = [rect(5000.0, 5000.0, 12000.0, 11000.0), rect(14000.0, 2000.0, 17000.0, 6000.0)];
        let lot = [(0.0, 0.0, 0.0), (20000.0, 0.0, 0.0), (20000.0, 15000.0, 0.0), (0.0, 15000.0, 0.0)];
        let want = [(2000, [15500, 2000]), (3000, [17000, 4000]), (4000, [8500, 11000]), (5000, [5000, 8000])];
        assert_eq!(measured(&lot, &buildings), (want.to_vec(), 0));
    }
}
