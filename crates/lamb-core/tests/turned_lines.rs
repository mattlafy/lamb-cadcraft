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
    let out = set_segment_lines(&l, &[(0, p(0.0, -200.0), dir(1.0, 1.0))]);
    assert!(out.held.is_empty());
    same(&out.poly, &[(100.0, -100.0), (1000.0, 800.0), (1000.0, 1000.0)]);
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

/// T781: a wall of 3000 beside one of 1000 a little over 3 degrees off its line, turned by 2 degrees.
#[test]
fn a_turn_never_puts_a_corner_past_the_neighbours_far_end() {
    let (sin, cos) = 3.1_f64.to_radians().sin_cos();
    let far = (3000.0 + 1000.0 * cos, 1000.0 * sin);
    let walls = poly(&[(0.0, 0.0), (3000.0, 0.0), far], false);
    let turn = |x: f64| set_segment_lines(&walls, &[(0, p(x, 0.0), dir(2.0_f64.to_radians().cos(), 2.0_f64.to_radians().sin()))]);
    let out = turn(0.0);
    assert_eq!(out.held, vec![0]);
    assert_eq!(out.poly, walls, "the lines meet 5400 along the short wall");

    let out = turn(2725.0);
    assert!(out.held.is_empty(), "they meet inside the short wall");
    let corner = out.poly.segments[0].to;
    assert!((3400.0..3600.0).contains(&corner.x), "{corner:?}");
    assert!((corner.y - (corner.x - 3000.0) * sin / cos).abs() < 1e-6, "on the short wall's own line");
    assert_eq!(out.poly.segments[1], walls.segments[1]);
}

#[test]
fn of_two_turns_that_flip_a_wall_the_further_one_is_held() {
    let z = poly(&[(0.0, -3000.0), (0.0, 0.0), (1000.0, 0.0), (1000.0, 3000.0)], false);
    let out = set_segment_lines(&z, &[(0, p(700.0, 0.0), dir(700.0, 3000.0)), (2, p(200.0, 0.0), dir(800.0, 3000.0))]);
    assert_eq!(out.held, vec![2], "its corner moved 800, the other 700");
    same(&out.poly, &[(0.0, -3000.0), (700.0, 0.0), (1000.0, 0.0), (1000.0, 3000.0)]);
}

#[test]
fn a_turn_that_makes_the_outline_cross_itself_is_held() {
    let hook = |end: &[(f64, f64)]| poly(&[&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (2000.0, 3000.0)], end].concat(), false);
    let turn = |outline: &Polyline2, rise: f64| set_segment_lines(outline, &[(0, p(0.0, 0.0), dir(4000.0, rise))]);
    let far = hook(&[(2000.0, 500.0)]);
    let out = turn(&far, 1200.0);
    assert_eq!((out.held, out.poly), (vec![0], far.clone()), "through the far wall");
    assert!(turn(&far, 900.0).held.is_empty(), "short of it");
    assert_eq!(turn(&hook(&[(2000.0, 500.0), (1500.0, 700.0)]), 1000.0).held, vec![0], "through a far corner");
    assert!(turn(&hook(&[(2000.0, -500.0)]), 1200.0).held.is_empty(), "they crossed before");

    // Past the point where the two walls beside it meet, those two cross each other.
    let tent = poly(&[(0.0, 0.0), (1000.0, 3000.0), (2000.0, 3000.0), (3000.0, 0.0)], false);
    let out = set_segment_lines(&tent, &[(1, p(1500.0, 5000.0), dir(100.0, 3.0))]);
    assert_eq!((out.held, out.poly), (vec![1], tent));
}

#[test]
fn a_whole_outline_turned_by_120_degrees_is_placed() {
    let turn = |(x, y): (f64, f64)| {
        let (sin, cos) = 120.0_f64.to_radians().sin_cos();
        (x * cos - y * sin, x * sin + y * cos)
    };
    let room = [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (2500.0, 3000.0), (2500.0, 2000.0), (0.0, 2000.0), (0.0, 0.0)];
    let turned = room.map(turn);
    let lines: Vec<_> = turned.windows(2).enumerate().map(|(i, w)| (i, p(w[0].0, w[0].1), dir(w[1].0 - w[0].0, w[1].1 - w[0].1))).collect();
    let out = set_segment_lines(&poly(&room, true), &lines);
    assert!(out.held.is_empty(), "{:?}", out.held);
    same(&out.poly, &turned);
}
