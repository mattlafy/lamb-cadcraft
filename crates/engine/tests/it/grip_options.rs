//! Hot-grip options, typed at the command line as AutoCAD's grip modes take them: Base point,
//! Copy, Undo, Reference and eXit; Enter cycles the modes; several grips can be hot at once.
//! A whole grip edit, copies included, is one undo step.

use cadcraft_engine::Session;
use cadcraft_engine::doc::{EntityKind, Handle};
use cadcraft_engine::geom::{Vec2, Vec3};
use serde_json::json;

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> Handle {
    let r = s.execute("line", &json!({ "points": [a, b] })).unwrap();
    Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap()
}

fn lines(s: &Session) -> Vec<(Vec2, Vec2)> {
    let d = s.doc().unwrap();
    d.model
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Line(l) => Some((l.a.xy(), l.b.xy())),
            _ => None,
        })
        .collect()
}

fn ends(s: &Session, h: Handle) -> (Vec2, Vec2) {
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => (l.a.xy(), l.b.xy()),
        k => panic!("not a line: {k:?}"),
    }
}

fn near(p: Vec2, x: f64, y: f64) -> bool {
    p.near(Vec2::new(x, y), 1e-9)
}

fn grip_index(s: &Session, h: Handle, x: f64, y: f64) -> usize {
    s.grips_of(h).unwrap().iter().position(|g| near(*g, x, y)).unwrap()
}

fn typed(s: &mut Session, inputs: &[&str]) {
    for t in inputs {
        s.cmdline(t).unwrap();
    }
}

#[test]
fn base_point_copy_and_undo_make_one_undo_step() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![a]);
    let undo = s.state().unwrap().undo.len();
    s.start_grip_edit(&[(a, grip_index(&s, a, 10.0, 0.0))]).unwrap();
    assert!(s.prompt_text().contains("** STRETCH ** Specify stretch point or [Base point/Copy/Undo/Lengthen/eXit]"), "{}", s.prompt_text());

    // Base point 0,0, then Copy: each point stretches a new copy by (point - base).
    typed(&mut s, &["B", "0,0", "C", "5,5", "0,5", "0,9"]);
    assert_eq!(lines(&s).len(), 4, "the original and three copies");
    // Undo takes back the last copy only.
    typed(&mut s, &["U"]);
    assert_eq!(lines(&s).len(), 3);
    assert!(s.running.is_some(), "Copy mode carries on");
    // Enter after copies ends the edit.
    typed(&mut s, &[""]);
    assert!(s.running.is_none());
    let ls = lines(&s);
    assert!(near(ends(&s, a).1, 10.0, 0.0), "the original stays");
    assert!(ls.iter().any(|(p, q)| near(*p, 0.0, 0.0) && near(*q, 15.0, 5.0)), "{ls:?}");
    assert!(ls.iter().any(|(p, q)| near(*p, 0.0, 0.0) && near(*q, 10.0, 5.0)), "{ls:?}");
    assert_eq!(s.state().unwrap().undo.len(), undo + 1, "one undo step for the whole edit");
    s.undo().unwrap();
    assert_eq!(lines(&s).len(), 1);
}

#[test]
fn enter_cycles_the_modes_and_typed_values_apply() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![a]);
    s.start_grip_edit(&[(a, 0)]).unwrap();
    typed(&mut s, &[""]);
    assert!(s.prompt_text().contains("** MOVE **"), "{}", s.prompt_text());
    typed(&mut s, &[""]);
    assert!(s.prompt_text().contains("** ROTATE ** Specify rotation angle or [Base point/Copy/Undo/Reference/eXit]"), "{}", s.prompt_text());
    // A typed angle rotates about the grip; without Copy the edit ends.
    typed(&mut s, &["90"]);
    assert!(s.running.is_none());
    let (p, q) = ends(&s, a);
    assert!(near(p, 0.0, 0.0) && near(q, 0.0, 10.0), "{p:?} {q:?}");

    // SCALE takes a typed factor; MIRROR a second point; after MIRROR comes STRETCH again.
    s.start_grip_edit(&[(a, 0)]).unwrap();
    typed(&mut s, &["", "", "", "2"]);
    assert!(near(ends(&s, a).1, 0.0, 20.0), "{:?}", ends(&s, a));
    s.start_grip_edit(&[(a, 0)]).unwrap();
    typed(&mut s, &["", "", "", ""]);
    assert!(s.prompt_text().contains("** MIRROR ** Specify second point"), "{}", s.prompt_text());
    typed(&mut s, &[""]);
    assert!(s.prompt_text().contains("** STRETCH **"), "{}", s.prompt_text());
    // eXit leaves the objects as they are.
    typed(&mut s, &["X"]);
    assert!(s.running.is_none());
    assert!(near(ends(&s, a).1, 0.0, 20.0));
}

#[test]
fn reference_rotate_and_scale() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![a]);
    // ROTATE Reference: from 45° to 90° turns by 45°.
    s.start_grip_edit(&[(a, 0)]).unwrap();
    typed(&mut s, &["", "", "R", "45", "90"]);
    let q = ends(&s, a).1;
    let r = std::f64::consts::FRAC_1_SQRT_2 * 10.0;
    assert!(near(q, r, r), "{q:?}");

    // SCALE Reference with two points: reference length 5 (two points), new length 10.
    let b = line(&mut s, [0.0, 0.0], [4.0, 0.0]);
    s.set_selection(vec![b]);
    s.start_grip_edit(&[(b, 0)]).unwrap();
    typed(&mut s, &["", "", "", "R", "0,0", "5,0", "10"]);
    assert!(near(ends(&s, b).1, 8.0, 0.0), "{:?}", ends(&s, b));
    assert!(s.running.is_none());
}

#[test]
fn move_with_base_point_and_copy_on_the_selection() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut s, [0.0, 5.0], [10.0, 5.0]);
    s.set_selection(vec![a, b]);
    s.start_grip_edit(&[(a, 0)]).unwrap();
    // MOVE, Copy: both selected lines are copied by each displacement.
    typed(&mut s, &["", "C", "0,20", "0,40", "X"]);
    assert!(s.running.is_none());
    assert_eq!(lines(&s).len(), 6);
    assert!(near(ends(&s, a).0, 0.0, 0.0), "the originals stay");
}

#[test]
fn several_hot_grips_stretch_together() {
    let mut s = Session::new();
    s.execute("pline", &json!({ "vertices": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true })).unwrap();
    let h = s.doc().unwrap().model.iter().last().unwrap().handle;
    s.set_selection(vec![h]);
    let (i, j) = (grip_index(&s, h, 10.0, 0.0), grip_index(&s, h, 10.0, 10.0));
    s.start_grip_edit(&[(h, i), (h, j)]).unwrap();
    typed(&mut s, &["15,0"]);
    assert!(s.running.is_none());
    let g = s.grips_of(h).unwrap();
    assert!(g.iter().any(|p| near(*p, 15.0, 0.0)) && g.iter().any(|p| near(*p, 15.0, 10.0)), "{g:?}");

    // Typed: GRIP, pick the hot grips, Enter, then the stretch point.
    typed(&mut s, &["GRIP", "0,0", "0,10", "", "-5,0"]);
    assert!(s.running.is_none());
    let g = s.grips_of(h).unwrap();
    assert!(g.iter().any(|p| near(*p, -5.0, 0.0)) && g.iter().any(|p| near(*p, -5.0, 10.0)), "{g:?}");

    // JSON: grip.stretch with several grips.
    let (i, j) = (grip_index(&s, h, 15.0, 0.0), grip_index(&s, h, 15.0, 10.0));
    s.execute("grip.stretch", &json!({ "grips": [[h.hex(), i], [h.hex(), j]], "delta": [5, 0] })).unwrap();
    let g = s.grips_of(h).unwrap();
    assert!(g.iter().any(|p| near(*p, 20.0, 0.0)) && g.iter().any(|p| near(*p, 20.0, 10.0)), "{g:?}");
}

#[test]
fn bad_grips_are_errors_not_panics() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![a]);
    assert!(s.start_grip_edit(&[]).is_err());
    assert!(s.start_grip_edit(&[(a, 99)]).is_err());
    assert!(s.start_grip_edit(&[(Handle(0xFFFF), 0)]).is_err());
    for p in [
        json!({ "grips": "x" }),
        json!({ "grips": [] , "delta": [1, 0] }),
        json!({ "grips": [[a.hex()]], "delta": [1, 0] }),
        json!({ "grips": [[a.hex(), -1]], "delta": [1, 0] }),
        json!({ "grips": [[a.hex(), 0]], "delta": [f64::MAX, 0] }),
        json!({ "grips": [[a.hex(), 0]] }),
    ] {
        let _ = s.execute("grip.stretch", &p);
    }
    assert!(s.execute("grip", &json!({})).is_err());
    // Typed GRIP away from any grip re-prompts; nonsense at the mode prompt too.
    typed(&mut s, &["GRIP", "50,50"]);
    assert!(s.running.is_some());
    typed(&mut s, &["10,0", "", "foo", "1e400,0"]);
    s.cancel();
    assert!(s.running.is_none());
    let (p, q) = ends(&s, a);
    assert!(p.is_finite() && q.is_finite());
}

// ---------------- multifunctional grips ----------------

fn pline(s: &mut Session, pts: &[[f64; 2]], closed: bool) -> Handle {
    s.execute("pline", &json!({ "vertices": pts, "closed": closed })).unwrap();
    s.doc().unwrap().model.iter().last().unwrap().handle
}

fn vertices(s: &Session, h: Handle) -> Vec<(Vec2, f64)> {
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::LwPolyline(p) => p.vertices.iter().map(|v| (v.p, v.bulge)).collect(),
        k => panic!("not a polyline: {k:?}"),
    }
}

#[test]
fn polyline_vertex_options() {
    let mut s = Session::new();
    let h = pline(&mut s, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false);
    s.set_selection(vec![h]);
    let undo = s.state().unwrap().undo.len();
    s.start_grip_edit(&[(h, grip_index(&s, h, 10.0, 0.0))]).unwrap();
    assert!(s.prompt_text().contains("[Base point/Copy/Undo/Add vertex/add vertex beFore/Remove vertex/eXit]"), "{}", s.prompt_text());
    // Add vertex after the hot vertex.
    typed(&mut s, &["A"]);
    assert!(s.prompt_text().contains("** ADD VERTEX ** Specify new vertex point"), "{}", s.prompt_text());
    typed(&mut s, &["15,5"]);
    assert!(s.running.is_none());
    let v: Vec<Vec2> = vertices(&s, h).into_iter().map(|v| v.0).collect();
    assert_eq!(v.len(), 4);
    assert!(near(v[2], 15.0, 5.0), "{v:?}");
    assert_eq!(s.state().unwrap().undo.len(), undo + 1);

    // Remove vertex acts at once.
    s.start_grip_edit(&[(h, grip_index(&s, h, 15.0, 5.0))]).unwrap();
    typed(&mut s, &["R"]);
    assert!(s.running.is_none());
    assert_eq!(vertices(&s, h).len(), 3);

    // Add vertex from a segment midpoint: the new vertex goes on that segment.
    s.start_grip_edit(&[(h, grip_index(&s, h, 5.0, 0.0))]).unwrap();
    typed(&mut s, &["A", "5,-3"]);
    let v: Vec<Vec2> = vertices(&s, h).into_iter().map(|v| v.0).collect();
    assert!(v.len() == 4 && near(v[1], 5.0, -3.0), "{v:?}");

    // Enter at an option prompt goes back to STRETCH.
    s.start_grip_edit(&[(h, 0)]).unwrap();
    typed(&mut s, &["A", ""]);
    assert!(s.prompt_text().contains("** STRETCH **"), "{}", s.prompt_text());
    typed(&mut s, &["X"]);
    assert_eq!(vertices(&s, h).len(), 4);

    // Add vertex before, typed; "A" and "B" stay Add vertex and Base point.
    s.start_grip_edit(&[(h, grip_index(&s, h, 10.0, 10.0))]).unwrap();
    typed(&mut s, &["F"]);
    assert!(s.prompt_text().contains("** ADD VERTEX BEFORE ** Specify new vertex point"), "{}", s.prompt_text());
    typed(&mut s, &["12,8"]);
    let v: Vec<Vec2> = vertices(&s, h).into_iter().map(|v| v.0).collect();
    assert!(v.len() == 5 && near(v[3], 12.0, 8.0) && near(v[4], 10.0, 10.0), "{v:?}");
}

#[test]
fn polyline_segment_converts_to_arc_and_back() {
    let mut s = Session::new();
    let h = pline(&mut s, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false);
    s.set_selection(vec![h]);
    let mid = grip_index(&s, h, 5.0, 0.0);
    s.start_grip_edit(&[(h, mid)]).unwrap();
    assert!(s.prompt_text().contains("Add vertex/conVert to arc/eXit"), "{}", s.prompt_text());
    typed(&mut s, &["V", "5,3"]);
    let b = vertices(&s, h)[0].1;
    assert!(b.abs() > 0.1, "an arc segment: bulge {b}");
    // The arc's midpoint grip now offers Convert to Line.
    let g = s.grips_of(h).unwrap();
    assert!(near(g[mid], 5.0, 3.0), "{g:?}");
    s.start_grip_edit(&[(h, mid)]).unwrap();
    assert!(s.prompt_text().contains("conVert to line"), "{}", s.prompt_text());
    typed(&mut s, &["V"]);
    assert!(s.running.is_none());
    assert_eq!(vertices(&s, h)[0].1, 0.0);
}

#[test]
fn line_and_arc_lengthen_and_radius() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [10.0, 0.0]);
    s.set_selection(vec![a]);
    s.start_grip_edit(&[(a, 2)]).unwrap();
    assert!(s.prompt_text().contains("Undo/Lengthen/eXit"), "{}", s.prompt_text());
    // A picked point is projected onto the line.
    typed(&mut s, &["L", "15,3"]);
    assert!(near(ends(&s, a).1, 15.0, 0.0), "{:?}", ends(&s, a));
    // A typed value is the change in length; from the start grip.
    s.start_grip_edit(&[(a, 0)]).unwrap();
    typed(&mut s, &["L", "-5"]);
    assert!(near(ends(&s, a).0, 5.0, 0.0), "{:?}", ends(&s, a));
    // Shortening past the other end is refused (re-prompts).
    s.start_grip_edit(&[(a, 2)]).unwrap();
    typed(&mut s, &["L", "-50"]);
    assert!(s.running.is_some());
    s.cancel();
    assert!(near(ends(&s, a).1, 15.0, 0.0));

    // Arc: Radius from the midpoint grip, Lengthen from an end grip.
    s.execute("arc", &json!({ "center": [0, 0], "radius": 5, "start": 0, "end": 90 })).unwrap();
    let arc = s.doc().unwrap().model.iter().last().unwrap().handle;
    s.set_selection(vec![arc]);
    s.start_grip_edit(&[(arc, 1)]).unwrap();
    assert!(s.prompt_text().contains("Undo/Radius/eXit"), "{}", s.prompt_text());
    typed(&mut s, &["R", "8"]);
    s.start_grip_edit(&[(arc, 2)]).unwrap();
    typed(&mut s, &["L", "-1,0.0001"]);
    match &s.doc().unwrap().entity(arc).unwrap().kind {
        EntityKind::Arc(k) => {
            assert!((k.radius - 8.0).abs() < 1e-9, "{k:?}");
            assert!((k.end.to_degrees() - 180.0).abs() < 0.01, "{k:?}");
        }
        k => panic!("{k:?}"),
    }
}

#[test]
fn lengthen_from_a_grip_follows_a_sloped_line() {
    // (0, 0, 0) to (3, 0, 4): 5 long, 3 of it in plan (#4484).
    let sloped = |to_x: f64| {
        let mut s = Session::new();
        let h = line(&mut s, [0.0, 0.0], [3.0, 0.0]);
        s.doc_mut()
            .unwrap()
            .modify_entity(h, |e| {
                if let EntityKind::Line(l) = &mut e.kind {
                    l.b.x = to_x;
                    l.b.z = 4.0;
                }
            })
            .unwrap();
        s.set_selection(vec![h]);
        (s, h)
    };
    let check = |s: &Session, h: Handle, a: [f64; 3], b: [f64; 3]| match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Line(l) => {
            for (got, want) in [(l.a, a), (l.b, b)] {
                assert!((got - Vec3::new(want[0], want[1], want[2])).len() < 1e-9, "{l:?}");
            }
        }
        k => panic!("not a line: {k:?}"),
    };
    // A typed change in length, from either end.
    let (mut s, h) = sloped(3.0);
    s.start_grip_edit(&[(h, 2)]).unwrap();
    typed(&mut s, &["L", "5"]);
    check(&s, h, [0.0, 0.0, 0.0], [6.0, 0.0, 8.0]);
    s.start_grip_edit(&[(h, 0)]).unwrap();
    typed(&mut s, &["L", "5"]);
    check(&s, h, [-3.0, 0.0, -4.0], [6.0, 0.0, 8.0]);
    // A picked point is in plan, so the end goes above it.
    let (mut s, h) = sloped(3.0);
    s.start_grip_edit(&[(h, 2)]).unwrap();
    typed(&mut s, &["L", "6,1"]);
    check(&s, h, [0.0, 0.0, 0.0], [6.0, 0.0, 8.0]);
    // A vertical line takes a length, but no point.
    let (mut s, h) = sloped(0.0);
    let p = |k: &str, v: serde_json::Value| json!({ "handle": h.hex(), "index": 2, "option": "lengthen", k: v });
    let e = s.execute("grip.option", &p("to", json!([5, 0]))).unwrap_err().to_string();
    assert!(e.contains("give a length instead of a point"), "{e}");
    // The middle grip has no Lengthen, by a length either.
    let e = s.execute("grip.option", &json!({ "handle": h.hex(), "index": 1, "option": "lengthen", "to": [5, 0] })).unwrap_err().to_string();
    assert!(e.contains("doesn't apply"), "{e}");
    s.start_grip_edit(&[(h, 2)]).unwrap();
    s.cmdline("L").unwrap();
    let _ = s.cmdline("5,0");
    assert!(s.log.iter().any(|l| l.contains("give a length instead of a point")), "{:?}", s.log);
    s.cancel();
    check(&s, h, [0.0, 0.0, 0.0], [0.0, 0.0, 4.0]);
    s.execute("grip.option", &p("value", json!(2))).unwrap();
    check(&s, h, [0.0, 0.0, 0.0], [0.0, 0.0, 6.0]);
}

#[test]
fn grip_option_json_form() {
    let mut s = Session::new();
    let h = pline(&mut s, &[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], false);
    s.execute("grip.option", &json!({ "handle": h.hex(), "index": 0, "option": "addVertex", "to": [-5, 0] })).unwrap();
    assert_eq!(vertices(&s, h).len(), 4);
    s.execute("grip.option", &json!({ "handle": h.hex(), "index": 0, "option": "removeVertex" })).unwrap();
    assert_eq!(vertices(&s, h).len(), 3);
    // Options that don't apply, unknown options and hostile values are errors, not panics.
    for p in [
        json!({ "handle": h.hex(), "index": 0, "option": "radius", "value": 3 }),
        json!({ "handle": h.hex(), "index": 0, "option": "explode" }),
        json!({ "handle": h.hex(), "index": 99, "option": "addVertex", "to": [1, 1] }),
        json!({ "handle": h.hex(), "index": 1, "option": "toArc", "to": [1e308, 1e308] }),
        json!({ "handle": h.hex(), "index": 1, "option": "toArc" }),
        json!({ "index": 1, "option": "toLine" }),
    ] {
        assert!(s.execute("grip.option", &p).is_err(), "{p}");
    }
}

// ---------------- LAMB T768: Tab steps through what a polyline grip's click does ----------------

/// A segment as its ends, the smaller first, and whether it is an arc.
type Piece = ([i64; 2], [i64; 2], bool);

fn piece(a: Vec2, b: Vec2, arc: bool) -> Piece {
    let r = |p: Vec2| [(p.x * 1e3).round() as i64, (p.y * 1e3).round() as i64];
    let (a, b) = (r(a), r(b));
    if a <= b { (a, b, arc) } else { (b, a, arc) }
}

fn pieces(es: &[cadcraft_engine::doc::Entity]) -> Vec<Piece> {
    let mut out: Vec<Piece> = es
        .iter()
        .map(|e| match &e.kind {
            EntityKind::Line(l) => piece(l.a.xy(), l.b.xy(), false),
            EntityKind::Arc(a) => {
                let g = cadcraft_engine::geom::Arc::new(a.center.xy(), a.radius, a.start, a.end);
                piece(g.start_point(), g.end_point(), true)
            }
            k => panic!("not a segment: {k:?}"),
        })
        .collect();
    out.sort_unstable();
    out
}

/// The polyline's segments.
fn segments(s: &Session, h: Handle) -> Vec<Piece> {
    let EntityKind::LwPolyline(p) = &s.doc().unwrap().entity(h).unwrap().kind else { panic!("not a polyline") };
    let n = p.vertices.len();
    let count = if p.closed { n } else { n - 1 };
    let mut out: Vec<Piece> = (0..count).map(|i| piece(p.vertices[i].p, p.vertices[(i + 1) % n].p, p.vertices[i].bulge != 0.0)).collect();
    out.sort_unstable();
    out
}

fn step_name(s: &Session) -> String {
    s.prompt_text().split("**").nth(1).unwrap_or_default().trim().to_string()
}

/// One step of a grip: its name, how many segments it removes and how many it draws.
type StepCase<'a> = (&'a str, usize, usize);

/// Goes round the steps of the grip of `make`'s polyline at `at`: their order, what each previews
/// at `to`, and that a click there leaves the segments less the removed ones plus the added ones.
fn check_steps(make: &dyn Fn(&mut Session) -> Handle, at: [f64; 2], to: [f64; 2], steps: &[StepCase<'_>]) {
    let to = Vec2::new(to[0], to[1]);
    for (n, (name, removed, added)) in steps.iter().enumerate() {
        let mut s = Session::new();
        let h = make(&mut s);
        s.set_selection(vec![h]);
        let before = segments(&s, h);
        let undo = s.state().unwrap().undo.len();
        s.start_grip_edit(&[(h, grip_index(&s, h, at[0], at[1]))]).unwrap();
        assert_eq!(step_name(&s), "STRETCH");
        assert!(s.pick_preview(to).is_none(), "the move previews as it always did");
        for _ in 0..=n {
            s.next_grip_step().unwrap();
        }
        assert_eq!(step_name(&s), *name, "step {n} at {at:?}");
        assert!(!s.grip_step().unwrap().moving);
        assert!(s.preview(to).is_empty(), "{name}: pieces only");
        let pp = s.pick_preview(to).unwrap();
        let (gone, new) = (pieces(&pp.removed), pieces(&pp.added));
        assert_eq!((gone.len(), new.len()), (*removed, *added), "{name} at {at:?}: {gone:?} {new:?}");
        assert_eq!(segments(&s, h), before, "Tab alone changes nothing");

        // Another round ends at the move, then comes back to this step.
        for _ in n..steps.len() {
            s.next_grip_step().unwrap();
        }
        assert_eq!(step_name(&s), "STRETCH", "after the last step the move again");
        assert!(s.grip_step().unwrap().moving);
        for _ in 0..=n {
            s.next_grip_step().unwrap();
        }

        s.input(cadcraft_engine::Input::Point(to)).unwrap();
        assert!(s.running.is_none(), "{name}");
        let mut want: Vec<Piece> = before.clone();
        for g in &gone {
            let i = want.iter().position(|w| w == g).unwrap_or_else(|| panic!("{name} removes {g:?}, not a segment"));
            want.remove(i);
        }
        want.extend(new);
        want.sort_unstable();
        assert_eq!(segments(&s, h), want, "{name} at {at:?}: the click gives what was previewed");
        assert_eq!(s.state().unwrap().undo.len(), undo + 1);

        // Esc after the same Tabs leaves the drawing as it was.
        s.undo().unwrap();
        s.start_grip_edit(&[(h, grip_index(&s, h, at[0], at[1]))]).unwrap();
        for _ in 0..=n {
            s.next_grip_step().unwrap();
        }
        s.cancel();
        assert_eq!(segments(&s, h), before);
        assert_eq!(s.state().unwrap().undo.len(), undo);
    }
}

const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

#[test]
fn tab_steps_on_an_open_polyline() {
    let open = |s: &mut Session| pline(s, &SQUARE, false);
    // A segment's middle.
    check_steps(&open, [5.0, 0.0], [4.0, -3.0], &[("BULGE", 1, 1), ("SPLIT", 1, 2)]);
    // A corner between two segments.
    check_steps(&open, [10.0, 0.0], [14.0, -2.0], &[("ADD VERTEX BEFORE", 1, 2), ("ADD VERTEX AFTER", 1, 2), ("REMOVE VERTEX", 2, 1)]);
    // The ends: one new segment extends the polyline, and removing one leaves no replacement.
    check_steps(&open, [0.0, 0.0], [-4.0, 2.0], &[("ADD VERTEX BEFORE", 0, 1), ("ADD VERTEX AFTER", 1, 2), ("REMOVE VERTEX", 1, 0)]);
    check_steps(&open, [0.0, 10.0], [-4.0, 8.0], &[("ADD VERTEX BEFORE", 1, 2), ("ADD VERTEX AFTER", 0, 1), ("REMOVE VERTEX", 1, 0)]);
    // Two vertices left: neither goes.
    let two = |s: &mut Session| pline(s, &SQUARE[..2], false);
    check_steps(&two, [0.0, 0.0], [-4.0, 2.0], &[("ADD VERTEX BEFORE", 0, 1), ("ADD VERTEX AFTER", 1, 2)]);
}

#[test]
fn tab_steps_on_a_closed_polyline() {
    let closed = |s: &mut Session| pline(s, &SQUARE, true);
    for (at, to) in [([0.0, 0.0], [-4.0, -2.0]), ([10.0, 10.0], [14.0, 12.0]), ([0.0, 10.0], [-4.0, 13.0])] {
        check_steps(&closed, at, to, &[("ADD VERTEX BEFORE", 1, 2), ("ADD VERTEX AFTER", 1, 2), ("REMOVE VERTEX", 2, 1)]);
    }
    // The closing segment's middle.
    check_steps(&closed, [0.0, 5.0], [-3.0, 4.0], &[("BULGE", 1, 1), ("SPLIT", 1, 2)]);
    // A new vertex goes on the side its step names, round the start too.
    let mut s = Session::new();
    let h = closed(&mut s);
    s.set_selection(vec![h]);
    for (tabs, to, prev, next) in [(1, [-4.0, 1.0], [0.0, 10.0], [0.0, 0.0]), (2, [1.0, -4.0], [0.0, 0.0], [10.0, 0.0])] {
        s.start_grip_edit(&[(h, grip_index(&s, h, 0.0, 0.0))]).unwrap();
        for _ in 0..tabs {
            s.next_grip_step().unwrap();
        }
        s.input(cadcraft_engine::Input::Point(Vec2::new(to[0], to[1]))).unwrap();
        let v = vertices(&s, h);
        let i = v.iter().position(|v| near(v.0, to[0], to[1])).unwrap();
        assert!(near(v[(i + v.len() - 1) % v.len()].0, prev[0], prev[1]) && near(v[(i + 1) % v.len()].0, next[0], next[1]), "{v:?}");
    }
}

#[test]
fn tab_steps_on_an_arc_segment() {
    // The first segment is a half circle below the chord: its middle is at 5,-5.
    let arc = |s: &mut Session| {
        let h = pline(s, &SQUARE, false);
        s.doc_mut()
            .unwrap()
            .modify_entity(h, |e| {
                if let EntityKind::LwPolyline(p) = &mut e.kind {
                    p.vertices[0].bulge = 1.0;
                }
            })
            .unwrap();
        h
    };
    check_steps(&arc, [5.0, -5.0], [5.0, 2.0], &[("BULGE", 1, 1), ("SPLIT", 1, 2)]);
    check_steps(&arc, [10.0, 0.0], [14.0, -2.0], &[("ADD VERTEX BEFORE", 1, 2), ("ADD VERTEX AFTER", 1, 2), ("REMOVE VERTEX", 2, 1)]);
    // The arc goes through the click.
    let mut s = Session::new();
    let h = arc(&mut s);
    s.start_grip_edit(&[(h, grip_index(&s, h, 5.0, -5.0))]).unwrap();
    s.next_grip_step().unwrap();
    s.input(cadcraft_engine::Input::Point(Vec2::new(5.0, 2.0))).unwrap();
    assert!(s.grips_of(h).unwrap().iter().any(|g| near(*g, 5.0, 2.0)));
}

#[test]
fn tab_steps_belong_to_one_polyline_grip_in_stretch_mode() {
    let mut s = Session::new();
    let h = pline(&mut s, &SQUARE, false);
    let l = line(&mut s, [0.0, 20.0], [10.0, 20.0]);
    s.set_selection(vec![h, l]);
    // A line's grip, two hot grips, and another mode have none.
    s.start_grip_edit(&[(l, 0)]).unwrap();
    assert!(s.grip_step().is_none());
    s.start_grip_edit(&[(h, 0), (h, 2)]).unwrap();
    assert!(s.grip_step().is_none());
    s.next_grip_step().unwrap();
    assert_eq!(step_name(&s), "STRETCH");
    s.start_grip_edit(&[(h, 0)]).unwrap();
    s.next_grip_step().unwrap();
    // Enter goes back to the move, then on to the next mode.
    typed(&mut s, &[""]);
    assert_eq!(step_name(&s), "STRETCH");
    typed(&mut s, &[""]);
    assert_eq!(step_name(&s), "MOVE");
    assert!(s.grip_step().is_none());
    s.cancel();
    // Nothing to step without a grip edit, and a locked object previews nothing.
    s.next_grip_step().unwrap();
    assert!(s.running.is_none());
    s.execute("layer.set", &json!({ "name": "0", "locked": true })).unwrap();
    s.start_grip_edit(&[(h, 0)]).unwrap();
    s.next_grip_step().unwrap();
    assert!(s.pick_preview(Vec2::new(-5.0, 5.0)).is_none());
}

#[test]
fn a_scale_copy_whose_measurement_overflows_is_refused_before_it_is_added() {
    let mut s = Session::new();
    let a = line(&mut s, [0.0, 0.0], [100.0, 0.0]);
    // 100 long is still finite with this factor, 200 long is not.
    s.execute("setvar", &json!({"name":"DIMLFAC", "value":1.5e306})).unwrap();
    let r = s.execute("dimlinear", &json!({"p1":[0,0], "p2":[100,0], "at":[50,15]})).unwrap();
    let d = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    s.set_selection(vec![a, d]);
    let count = s.doc().unwrap().model.iter().count();
    s.start_grip_edit(&[(a, 0)]).unwrap();
    // SCALE in Copy mode, by 2: the copy is refused and nothing was ever in the drawing.
    typed(&mut s, &["", "", "", "C"]);
    assert!(s.cmdline("2").is_ok());
    assert_eq!(s.doc().unwrap().model.iter().count(), count, "no copy was added");
    assert!(s.running.is_some(), "the grip edit goes on at its prompt");
    typed(&mut s, &["X"]);
    assert!(s.running.is_none());
    assert_eq!(s.doc().unwrap().model.iter().count(), count);
}
