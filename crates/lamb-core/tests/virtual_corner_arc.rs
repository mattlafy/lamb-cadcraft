//! `resolve_virtual_polyline` beside a curved side: the side is cut back along its own circle (LAMB
//! T878).
//!
//! The side is a quarter of the circle of radius 50 about the origin, from (-50, 0) to (0, 50), met
//! square by lines along both axes. A fillet of radius 10 touches the line and the circle from
//! outside, so its centre is 10 from the axis and 60 from the origin: (-√3500, 10) at the first
//! corner, (-10, √3500) at the second. It touches the circle at 50/60 of that, and takes asin(10/60)
//! off the quarter turn.

use lamb_core::geometry::fillet::resolve_virtual_polyline;
use lamb_core::geometry::polyline::{ResolvedSegment, arc_from_bulge, resolved_segments};
use lamb_core::geometry::{Point2, PolySegment, Polyline2, VirtualCornerEntry};

/// tan(π/8): the bulge of a quarter circle.
const QUARTER: f64 = 0.414_213_562_373_095_1;

/// Vertices `(x, y, bulge of the side leaving, fillet radius)`, all x and turns times `side`: -1
/// gives the mirror image, with the arc the other way round.
fn poly(vertices: &[(f64, f64, f64, Option<f64>)], closed: bool, side: f64) -> Polyline2 {
    let point = |v: &(f64, f64, f64, Option<f64>)| Point2 { x: v.0 * side, y: v.1 };
    let first = vertices.first().expect("vertices");
    let wrap = if closed { Some(first) } else { None };
    let ends = vertices.iter().skip(1).chain(wrap);
    let segments = vertices
        .iter()
        .zip(ends)
        .map(|(from, to)| PolySegment { to: point(to), bulge: from.2 * side, corner_at_to: to.3.map(|radius| VirtualCornerEntry::Fillet { radius }) })
        .collect();
    Polyline2 { start: point(first), segments, closed }
}

/// `s` runs from `from` to `to` on the circle about the origin, turning clockwise by `turn`.
fn assert_side(s: &ResolvedSegment, from: (f64, f64), to: (f64, f64), turn: f64, side: f64) {
    let near = |a: Point2, b: (f64, f64)| (a.x - b.0 * side).abs() < 1e-9 && (a.y - b.1).abs() < 1e-9;
    assert!(near(s.from, from) && near(s.to, to), "{s:?}, want {from:?} to {to:?}");
    assert!((s.bulge + side * (turn / 4.0).tan()).abs() < 1e-12, "{s:?}, want a turn of {turn}");
    let arc = arc_from_bulge(s.from, s.to, s.bulge).expect("an arc");
    assert!(near(arc.center, (0.0, 0.0)) && (arc.radius - 50.0).abs() < 1e-9, "{arc:?}");
}

#[test]
fn a_curved_side_stays_on_its_circle_when_a_fillet_shortens_it() {
    let long = 3500f64.sqrt();
    let (first, second) = ((-long * 50.0 / 60.0, 500.0 / 60.0), (-500.0 / 60.0, long * 50.0 / 60.0));
    let (quarter, cut) = (std::f64::consts::FRAC_PI_2, (10.0 / 60f64).asin());
    for side in [1.0, -1.0] {
        let open = |r1, r2| poly(&[(-150.0, 0.0, 0.0, None), (-50.0, 0.0, -QUARTER, r1), (0.0, 50.0, 0.0, r2), (0.0, 150.0, 0.0, None)], false, side);
        let r = |p: &Polyline2| resolved_segments(&resolve_virtual_polyline(p));
        assert_side(&r(&open(Some(10.0), None))[2], first, (0.0, 50.0), quarter - cut, side);
        assert_side(&r(&open(None, Some(10.0)))[1], (-50.0, 0.0), second, quarter - cut, side);
        assert_side(&r(&open(Some(10.0), Some(10.0)))[2], first, second, quarter - 2.0 * cut, side);
        // Radius 0 is the corner itself.
        assert_side(&r(&open(Some(0.0), None))[2], (-50.0, 0.0), (0.0, 50.0), quarter, side);

        // The same corner as the first vertex of a closed polyline.
        let wrap = [
            (-50.0, 0.0, -QUARTER, Some(10.0)),
            (0.0, 50.0, 0.0, None),
            (0.0, 150.0, 0.0, None),
            (-150.0, 150.0, 0.0, None),
            (-150.0, 0.0, 0.0, None),
        ];
        assert_side(&r(&poly(&wrap, true, side))[0], first, (0.0, 50.0), quarter - cut, side);
    }
}
