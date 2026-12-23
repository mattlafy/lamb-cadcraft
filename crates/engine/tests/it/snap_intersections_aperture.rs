//! Finite and apparent intersection behavior around the cursor aperture.

use cadcraft_doc::{Common, Drawing, Ellipse, EntityKind, Line, Space};
use cadcraft_engine::snap::{self, SnapHit, mode};
use cadcraft_geom::{Vec2, Vec3};

fn add_line(d: &mut Drawing, a: Vec2, b: Vec2) {
    d.add(&Space::Model, Common::default(), EntityKind::Line(Line { a: a.to3(0.0), b: b.to3(0.0) })).unwrap();
}

fn add_ellipse(d: &mut Drawing, center: Vec2, major: Vec2, ratio: f64) {
    d.add(
        &Space::Model,
        Common::default(),
        EntityKind::Ellipse(Ellipse { center: center.to3(0.0), major: major.to3(0.0), ratio, start: 0.0, end: std::f64::consts::TAU }),
    )
    .unwrap();
}

fn hit(d: &Drawing, cursor: Vec2, aperture: f64, osmode: u32) -> Option<SnapHit> {
    snap::osnap(d, &Space::Model, cursor, aperture, osmode, None, false)
}

#[test]
fn finite_intersection_on_the_aperture_boundary_is_included() {
    let mut d = Drawing::new_imperial();
    add_line(&mut d, Vec2::new(-1.0, 0.4), Vec2::new(1.0, 0.4));
    add_line(&mut d, Vec2::new(0.3, -1.0), Vec2::new(0.3, 1.0));

    let h = hit(&d, Vec2::ZERO, 0.5, mode::INT).expect("intersection on aperture boundary");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::new(0.3, 0.4), 1e-12), "{h:?}");
}

#[test]
fn finite_intersection_just_outside_the_aperture_is_rejected() {
    let mut d = Drawing::new_imperial();
    let x = 0.300001;
    add_line(&mut d, Vec2::new(-1.0, 0.4), Vec2::new(1.0, 0.4));
    add_line(&mut d, Vec2::new(x, -1.0), Vec2::new(x, 1.0));

    assert!(hit(&d, Vec2::ZERO, 0.5, mode::INT).is_none());
}

#[test]
fn finite_line_parameter_tolerance_is_preserved() {
    let mut d = Drawing::new_imperial();
    let x = 1.0 + 5e-10;
    add_line(&mut d, Vec2::ZERO, Vec2::new(1.0, 0.0));
    add_line(&mut d, Vec2::new(x, -1.0), Vec2::new(x, 1.0));

    let h = hit(&d, Vec2::new(x, 0.0), 1e-9, mode::INT).expect("intersection within the existing line parameter tolerance");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::new(x, 0.0), 1e-15), "{h:?}");
}

#[test]
fn tessellated_line_parameter_tolerance_is_preserved() {
    let mut d = Drawing::new_imperial();
    add_ellipse(&mut d, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.5);
    let x = 10.0 + 5e-12;
    add_line(&mut d, Vec2::new(x, -1.0), Vec2::new(x, 1.0));

    let h = hit(&d, Vec2::new(x, 0.0), 1e-10, mode::INT).expect("finite intersection within a tessellated chord's parameter tolerance");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::new(x, 0.0), 1e-10), "{h:?}");
}

#[test]
fn large_tessellated_chord_parameter_slack_is_not_pruned() {
    let mut d = Drawing::new_imperial();
    let radius = 1e12;
    let step = std::f64::consts::TAU / cadcraft_geom::arc_segments(radius, std::f64::consts::TAU, radius * 1e-3) as f64;
    let next = Vec2::new(-radius + radius * step.cos(), radius * 0.5 * step.sin());
    let t = 1.0 / next.x;
    assert!(t.abs() < 1e-9);
    let cursor = Vec2::new(1.0, t * next.y);
    add_ellipse(&mut d, Vec2::new(-radius, 0.0), Vec2::new(radius, 0.0), 0.5);
    add_line(&mut d, Vec2::new(1.0, cursor.y - 100.0), Vec2::new(1.0, cursor.y + 100.0));

    let h = hit(&d, cursor, 0.5, mode::INT).expect("finite intersection within a long tessellated chord's parameter tolerance");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(cursor, 1e-6), "{h:?}");
}

#[test]
fn tessellated_ellipse_intersection_near_cursor_is_kept() {
    let mut d = Drawing::new_imperial();
    add_ellipse(&mut d, Vec2::ZERO, Vec2::new(10.0, 0.0), 0.5);
    add_line(&mut d, Vec2::new(9.0, 0.0), Vec2::new(11.0, 0.0));

    let h = hit(&d, Vec2::new(10.0, 0.0), 0.05, mode::INT).expect("ellipse and line intersection");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::new(10.0, 0.0), 1e-9), "{h:?}");
}

#[test]
fn ellipse_bounds_covering_cursor_do_not_create_a_curve_hit() {
    let mut d = Drawing::new_imperial();
    for i in 0..12usize {
        let radius = 50.0 + i as f64 * 10.0;
        let major = Vec2::from_angle(i as f64 * 0.17) * radius;
        add_ellipse(&mut d, Vec2::ZERO, major, 0.75 + (i % 5) as f64 * 0.04);
    }

    assert!(hit(&d, Vec2::ZERO, 0.1, mode::INT).is_none());
}

#[test]
fn apparent_intersection_keeps_segments_outside_the_finite_aperture() {
    let mut d = Drawing::new_imperial();
    add_line(&mut d, Vec2::new(0.15, 0.0), Vec2::new(0.18, 0.0));
    add_line(&mut d, Vec2::new(0.0, 0.15), Vec2::new(0.0, 0.18));

    let h = hit(&d, Vec2::ZERO, 0.1, mode::APP).expect("apparent intersection of extended lines");
    assert_eq!(h.mode, mode::APP);
    assert!(h.point.near(Vec2::ZERO, 1e-12), "{h:?}");
}

#[test]
fn real_intersection_keeps_precedence_when_app_is_also_enabled() {
    let mut d = Drawing::new_imperial();
    add_line(&mut d, Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0));
    add_line(&mut d, Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0));
    add_line(&mut d, Vec2::new(0.15, 0.04), Vec2::new(0.18, 0.04));
    add_line(&mut d, Vec2::new(0.04, 0.15), Vec2::new(0.04, 0.18));

    let h = hit(&d, Vec2::ZERO, 0.1, mode::INT | mode::APP).expect("real and apparent intersections");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::ZERO, 1e-12), "{h:?}");
}

#[test]
fn line_and_circle_intersections_remain_available() {
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::ZERO, radius: 2.0 })).unwrap();
    add_line(&mut d, Vec2::new(-3.0, 0.0), Vec2::new(3.0, 0.0));
    add_line(&mut d, Vec2::new(0.0, -3.0), Vec2::new(0.0, 3.0));

    let h = hit(&d, Vec2::ZERO, 0.1, mode::INT).expect("crossing lines inside a circle drawing");
    assert_eq!(h.mode, mode::INT);
    assert!(h.point.near(Vec2::ZERO, 1e-12), "{h:?}");
}

#[test]
fn non_finite_query_inputs_return_no_hit() {
    let mut d = Drawing::new_imperial();
    add_line(&mut d, Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0));
    add_line(&mut d, Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0));

    assert!(hit(&d, Vec2::ZERO, f64::NAN, mode::INT).is_none());
    assert!(hit(&d, Vec2::new(f64::INFINITY, 0.0), 0.1, mode::INT).is_none());
}

const DEFAULT: u32 = mode::END | mode::MID | mode::CEN | mode::INT | mode::NEA;
/// The middle of the radius-200 arc round (1000, 0) between lines along y = 0 and x = 1000.
const ARC_MID: Vec2 = Vec2 { x: 800.0 + 200.0 * std::f64::consts::FRAC_1_SQRT_2, y: 200.0 - 200.0 * std::f64::consts::FRAC_1_SQRT_2 };
const CORNER: Vec2 = Vec2 { x: 1000.0, y: 0.0 };

fn add_arc(d: &mut Drawing, center: Vec2, radius: f64, start: f64, end: f64) {
    d.add(&Space::Model, Common::default(), EntityKind::Arc(cadcraft_doc::Arc { center: center.to3(0.0), radius, start, end })).unwrap();
}

fn tab(d: &Drawing, cursor: Vec2, aperture: f64, osmode: u32) -> Vec<SnapHit> {
    cadcraft_engine::pointmod::snap_candidates(d, &Space::Model, cursor, aperture, osmode, None, false)
}

/// Two lines filleted at radius 200 by FILLET itself, in separate objects or one polyline.
fn filleted(polyline: bool) -> Drawing {
    let mut s = cadcraft_engine::Session::new();
    if polyline {
        s.execute("pline", &serde_json::json!({ "points": [[0, 0], [1000, 0], [1000, 900]] })).unwrap();
    } else {
        s.execute("line", &serde_json::json!({ "points": [[0, 0], [1000, 0]] })).unwrap();
        s.execute("line", &serde_json::json!({ "points": [[1000, 0], [1000, 900]] })).unwrap();
    }
    let handles: Vec<String> = s.doc().unwrap().model.iter().map(|e| e.handle.hex()).collect();
    let (h1, h2) = (handles.first().unwrap(), handles.last().unwrap());
    s.execute("fillet", &serde_json::json!({ "h1": h1, "p1": [500, 0], "h2": h2, "p2": [1000, 500], "radius": 200 })).unwrap();
    s.doc().unwrap().clone()
}

#[test]
fn a_filleted_corner_offers_the_sharp_corner() {
    for polyline in [false, true] {
        let d = filleted(polyline);
        // On the arc: Tab reaches it after every other snap but Nearest.
        let all = tab(&d, ARC_MID, 5.0, DEFAULT);
        let at = all.iter().position(|h| h.mode == mode::INT && h.point.near(CORNER, 1e-6));
        let at = at.unwrap_or_else(|| panic!("polyline {polyline}: no sharp corner in {all:?}"));
        assert_eq!(all.first().map(|h| h.mode), Some(mode::MID), "{all:?}");
        assert!(all.iter().take(at).all(|h| h.mode != mode::NEA) && all.iter().skip(at + 1).all(|h| h.mode == mode::NEA), "{all:?}");
        // With only Intersection and Nearest it is what a click takes.
        let h = hit(&d, ARC_MID, 5.0, mode::INT | mode::NEA).unwrap();
        assert!(h.mode == mode::INT && h.point.near(CORNER, 1e-6) && h.source.is_some(), "{h:?}");
        assert!(hit(&d, ARC_MID, 5.0, mode::END).is_none(), "only with Intersection running");
        // Near the corner itself, well off the arc.
        let h = hit(&d, Vec2::new(1003.0, -3.0), 5.0, DEFAULT).unwrap();
        assert!(h.mode == mode::INT && h.point.near(CORNER, 1e-6), "{h:?}");
    }
}

#[test]
fn a_sharp_corner_outside_the_bounds_of_its_arc_is_found_with_and_without_an_index() {
    // The lines make a V whose arc is a shallow piece at the bottom, below which the corner lies.
    for crowd in [0, 400] {
        let mut d = Drawing::new_metric();
        for i in 0..crowd {
            add_line(&mut d, Vec2::new(5000.0 + f64::from(i), 5000.0), Vec2::new(5000.0 + f64::from(i), 5001.0));
        }
        let a = std::f64::consts::FRAC_PI_4;
        add_arc(&mut d, Vec2::ZERO, 100.0, -3.0 * a, -a);
        for sx in [-1.0, 1.0] {
            let end = Vec2::new(sx * 100.0 * a.cos(), -100.0 * a.sin());
            add_line(&mut d, end, end + Vec2::new(sx * 300.0, 300.0));
        }
        let sharp = Vec2::new(0.0, -100.0 * std::f64::consts::SQRT_2);
        let h = hit(&d, sharp + Vec2::new(1.0, -1.0), 3.0, DEFAULT).unwrap_or_else(|| panic!("crowd {crowd}: no snap"));
        assert!(h.mode == mode::INT && h.point.near(sharp, 1e-6), "{h:?}");
    }
}

#[test]
fn an_arc_with_no_sharp_corner_offers_none() {
    use std::f64::consts::{FRAC_PI_2, PI};
    let none = |d: &Drawing, cursor: Vec2, what: &str| {
        let all = tab(d, cursor, 5.0, mode::INT);
        assert!(all.is_empty(), "{what}: {all:?}");
    };
    // A quarter arc with nothing at one end, then with a line there that is not tangent.
    let mut d = Drawing::new_metric();
    add_arc(&mut d, Vec2::new(800.0, 200.0), 200.0, 3.0 * FRAC_PI_2, 0.0);
    add_line(&mut d, Vec2::ZERO, Vec2::new(800.0, 0.0));
    none(&d, ARC_MID, "one line");
    none(&d, CORNER, "one line, at the corner");
    add_line(&mut d, Vec2::new(1000.0, 200.0), Vec2::new(1010.0, 900.0));
    none(&d, ARC_MID, "not tangent");
    // A tangent line that stops short of the arc's end.
    let mut d = Drawing::new_metric();
    add_arc(&mut d, Vec2::new(800.0, 200.0), 200.0, 3.0 * FRAC_PI_2, 0.0);
    add_line(&mut d, Vec2::ZERO, Vec2::new(800.0, 0.0));
    add_line(&mut d, Vec2::new(1000.0, 201.0), Vec2::new(1000.0, 900.0));
    none(&d, ARC_MID, "a gap");
    // A semicircle between parallel lines, and an arc of more than half a turn.
    let mut d = Drawing::new_metric();
    add_arc(&mut d, Vec2::ZERO, 100.0, -FRAC_PI_2, FRAC_PI_2);
    add_line(&mut d, Vec2::new(0.0, -100.0), Vec2::new(-500.0, -100.0));
    add_line(&mut d, Vec2::new(0.0, 100.0), Vec2::new(-500.0, 100.0));
    none(&d, Vec2::new(100.0, 0.0), "semicircle");
    let mut d = Drawing::new_metric();
    add_arc(&mut d, Vec2::ZERO, 100.0, -FRAC_PI_2, PI);
    add_line(&mut d, Vec2::new(0.0, -100.0), Vec2::new(-500.0, -100.0));
    add_line(&mut d, Vec2::new(-100.0, 0.0), Vec2::new(-100.0, -500.0));
    none(&d, Vec2::polar(Vec2::ZERO, 100.0, PI / 4.0), "a major arc");
}
