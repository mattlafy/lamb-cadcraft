//! LAMB T755: `set_segment_lines` puts straight segments on new lines, their neighbours meeting them.

use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::{PolySegment, Polyline2, set_segment_lines};

fn p(x: f64, y: f64) -> Point2 {
    Point2 { x, y }
}

fn poly(pts: &[(f64, f64)], closed: bool) -> Polyline2 {
    let segments = pts[1..].iter().map(|&(x, y)| PolySegment { to: p(x, y), bulge: 0.0, corner_at_to: None }).collect();
    Polyline2 { start: p(pts[0].0, pts[0].1), segments, closed }
}

fn same(got: &Polyline2, want: &[(f64, f64)]) {
    let got: Vec<Point2> = std::iter::once(got.start).chain(got.segments.iter().map(|s| s.to)).collect();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert!((g.x - w.0).abs() < 1e-6 && (g.y - w.1).abs() < 1e-6, "{got:?} != {want:?}");
    }
}

fn dir(x: f64, y: f64) -> Point2 {
    p(x / x.hypot(y), y / x.hypot(y))
}

#[test]
fn a_closed_polylines_start_corner_follows_both_its_turned_segments() {
    let room = poly(&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0), (0.0, 0.0)], true);
    let out = set_segment_lines(&room, &[(0, p(4000.0, 0.0), dir(-4200.0, -100.0)), (3, p(0.0, 3000.0), dir(-200.0, -3100.0))]);
    assert!(out.held.is_empty());
    same(&out.poly, &[(-200.0, -100.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0), (-200.0, -100.0)]);
}

#[test]
fn an_open_end_goes_to_the_closest_point_and_a_neighbour_changes_length() {
    let l = poly(&[(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0)], false);
    let out = set_segment_lines(&l, &[(0, p(0.0, 200.0), dir(1.0, 1.0))]);
    assert!(out.held.is_empty());
    same(&out.poly, &[(-100.0, 100.0), (1000.0, 1200.0), (1000.0, 1000.0)]);
}

/// The middle segment cannot meet the last one, so it keeps its line; the first meets it there.
#[test]
fn a_segment_near_parallel_to_its_neighbour_is_held() {
    let z = poly(&[(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0), (2000.0, 1000.0)], false);
    let out = set_segment_lines(&z, &[(0, p(0.0, 100.0), dir(10.0, 1.0)), (1, p(1000.0, 500.0), dir(100.0, 1.0))]);
    assert_eq!(out.held, vec![1]);
    same(&out.poly, &[(-9.900990099, 99.00990099), (1000.0, 200.0), (1000.0, 1000.0), (2000.0, 1000.0)]);

    let mut arc = z.clone();
    arc.segments[1].bulge = 0.4;
    assert_eq!(set_segment_lines(&arc, &[(0, p(0.0, 100.0), dir(10.0, 1.0))]).held, vec![0], "an arc neighbour");
}
