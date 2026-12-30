//! Associative hatches follow their boundary objects (#451): MOVE, STRETCH and SCALE of a
//! boundary fill the hatch again; erasing an island lets the hatch fill it; erasing or opening
//! the outer boundary, or moving the hatch on its own, ends the link.

use cadcraft_engine::Session;
use cadcraft_engine::doc::{EntityKind, Handle, Hatch, HatchLoop};
use cadcraft_engine::geom::{Bounds2, PolyVertex, Polyline, Vec2, shoelace};
use serde_json::{Value, json};

fn hatch(s: &Session, h: &str) -> Hatch {
    let h = Handle::parse_hex(h).unwrap();
    match &s.doc().unwrap().entity(h).unwrap().kind {
        EntityKind::Hatch(x) => x.clone(),
        k => panic!("not a hatch: {k:?}"),
    }
}

fn outline(l: &HatchLoop) -> Vec<Vec2> {
    Polyline { vertices: l.vertices.clone(), closed: true }.tessellate(1e-4)
}

/// Filled area: outer loops minus islands.
fn area(h: &Hatch) -> f64 {
    h.loops.iter().map(|l| shoelace(&outline(l)).abs() * if l.outer { 1.0 } else { -1.0 }).sum()
}

fn bounds(h: &Hatch) -> Bounds2 {
    Bounds2::from_points(h.loops.iter().flat_map(outline))
}

fn handle(v: &Value) -> String {
    v["handle"].as_str().unwrap().to_string()
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> String {
    s.execute("line", &json!({ "points": [a, b] })).unwrap()["handles"][0].as_str().unwrap().to_string()
}

/// A 10 x 10 square of four separate lines, hatched by picking inside.
fn square_of_lines(s: &mut Session) -> (Vec<String>, String) {
    let ls = vec![
        line(s, [0.0, 0.0], [10.0, 0.0]),
        line(s, [10.0, 0.0], [10.0, 10.0]),
        line(s, [10.0, 10.0], [0.0, 10.0]),
        line(s, [0.0, 10.0], [0.0, 0.0]),
    ];
    let h = handle(&s.execute("hatch", &json!({ "points": [[5, 5]] })).unwrap());
    (ls, h)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * (1.0 + b.abs())
}

#[test]
fn pick_point_hatch_follows_stretched_lines() {
    let mut s = Session::new();
    let (ls, h) = square_of_lines(&mut s);
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    let mut src: Vec<String> = hh.loops[0].sources.iter().map(|h| h.hex()).collect();
    src.sort();
    let mut want = ls.clone();
    want.sort();
    assert_eq!(src, want, "the outer loop remembers its four lines");
    // Stretch the right edge 5 units to the right: the hatch fills 15 x 10.
    s.execute("stretch", &json!({ "window": [[8, -1], [12, 11]], "delta": [5, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(close(area(&hh), 150.0), "area {}", area(&hh));
    // Undo puts the hatch back with its boundary.
    s.execute("u", &json!({})).unwrap();
    assert!(close(area(&hatch(&s, &h)), 100.0));
}

#[test]
fn hatch_of_selected_polyline_follows_move_and_scale() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    s.execute("move", &json!({ "handles": [r.clone()], "delta": [100, 50] })).unwrap();
    let b = bounds(&hatch(&s, &h));
    assert!(b.min.dist(Vec2::new(100.0, 50.0)) < 1e-9 && b.max.dist(Vec2::new(104.0, 52.0)) < 1e-9, "{b:?}");
    s.execute("scale", &json!({ "handles": [r], "base": [100, 50], "factor": 2 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(close(area(&hh), 32.0), "area {}", area(&hh));
    assert!(hh.associative);
}

#[test]
fn moving_hatch_with_its_boundary_keeps_the_link() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    s.execute("move", &json!({ "handles": ls, "delta": [20, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(close(area(&hh), 100.0));
    assert!(bounds(&hh).min.dist(Vec2::new(20.0, 0.0)) < 1e-6);
}

#[test]
fn erased_island_is_filled_erased_boundary_ends_the_link() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap());
    let c = handle(&s.execute("circle", &json!({ "center": [10, 10], "radius": 2 })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    assert_eq!(hatch(&s, &h).loops.len(), 2, "outer + circle island");
    s.execute("erase", &json!({ "handles": [c] })).unwrap();
    let hh = hatch(&s, &h);
    assert_eq!(hh.loops.len(), 1, "the island's area is hatched");
    assert!(hh.associative);
    assert!(close(area(&hh), 400.0));
    // Erasing the outer boundary keeps the hatch where it is, no longer associative.
    s.execute("erase", &json!({ "handles": [r] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(!hh.associative);
    assert!(hh.loops.iter().all(|l| l.sources.is_empty()));
    assert!(close(area(&hh), 400.0));
    assert!(s.log.iter().any(|m| m.contains("no longer associative")), "{:?}", s.log);
}

#[test]
fn a_boundary_erased_from_the_command_line_by_lisp_detaches_its_hatch() {
    let mut session = Session::new();
    let boundary = handle(&session.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let hatch_handle = handle(&session.execute("hatch", &json!({ "handles": [&boundary], "associative": true })).unwrap());
    let before = hatch(&session, &hatch_handle);
    assert!(before.associative);
    assert_eq!(before.loops[0].sources.len(), 1);

    session.cmdline(&format!(r#"(entdel (handent "{boundary}"))"#)).unwrap();

    assert!(session.doc().unwrap().entity(Handle::parse_hex(&boundary).unwrap()).is_none());
    let after = hatch(&session, &hatch_handle);
    assert!(!after.associative);
    assert!(after.loops.iter().all(|loop_| loop_.sources.is_empty()));
    assert!(close(area(&after), area(&before)));

    session.execute("u", &json!({})).unwrap();
    assert!(session.doc().unwrap().entity(Handle::parse_hex(&boundary).unwrap()).is_some());
    assert_eq!(hatch(&session, &hatch_handle), before);
}

#[test]
fn restoring_the_boundary_in_the_same_lisp_expression_keeps_the_hatch_link() {
    let mut session = Session::new();
    let boundary = handle(&session.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let hatch_handle = handle(&session.execute("hatch", &json!({ "handles": [&boundary], "associative": true })).unwrap());
    let before = hatch(&session, &hatch_handle);

    session.cmdline(&format!(r#"(progn (setq boundary (handent "{boundary}")) (entdel boundary) (entdel boundary))"#)).unwrap();

    assert_eq!(hatch(&session, &hatch_handle), before);
}

#[test]
fn a_new_hatch_loses_the_link_to_a_boundary_erased_in_the_same_expression() {
    let mut session = Session::new();
    session
        .cmdline(
            r#"(progn
        (setvar "HPASSOC" 1)
        (command "_.PLINE" '(0 0) '(4 0) '(4 2) '(0 2) "_Close")
        (setq boundary (entlast))
        (command "_.HATCH" "_u" "45" 1 "_n" boundary "")
        (entdel boundary))"#,
        )
        .unwrap();
    let drawing = session.doc().unwrap();
    assert_eq!(drawing.model.len(), 1);
    let EntityKind::Hatch(created) = &drawing.model.iter().next().unwrap().kind else { panic!("expected the hatch") };
    assert!(!created.associative);
    assert!(created.loops.iter().all(|loop_| loop_.sources.is_empty()));
    assert!(close(area(created), 8.0));
}

#[test]
fn a_new_hatch_fills_an_island_erased_in_the_same_lisp_expression() {
    let create = r#"
        (setvar "HPASSOC" 1)
        (command "_.PLINE" '(0 0) '(6 0) '(6 6) '(0 6) "_Close")
        (setq outer (entlast))
        (command "_.PLINE" '(2 2) '(4 2) '(4 4) '(2 4) "_Close")
        (setq island (entlast))
        (command "_.HATCH" "_u" "45" 1 "_n" (ssadd island (ssadd outer)) "")"#;
    let mut intact = Session::new();
    intact.cmdline(&format!("(progn {create})")).unwrap();
    let drawing = intact.doc().unwrap();
    let intact_hatch = drawing
        .model
        .iter()
        .find_map(|entity| match &entity.kind {
            EntityKind::Hatch(hatch) => Some(hatch),
            _ => None,
        })
        .unwrap();
    assert_eq!(intact_hatch.loops.len(), 2, "the nested boundary is an island");
    assert!(intact_hatch.associative);

    let mut session = Session::new();
    session.cmdline(&format!("(progn {create} (entdel island))")).unwrap();
    let drawing = session.doc().unwrap();
    assert_eq!(drawing.model.len(), 2, "the outer boundary and the hatch remain");
    let outer = drawing.model.iter().find(|entity| !matches!(entity.kind, EntityKind::Hatch(_))).unwrap();
    let filled = drawing
        .model
        .iter()
        .find_map(|entity| match &entity.kind {
            EntityKind::Hatch(hatch) => Some(hatch),
            _ => None,
        })
        .unwrap();
    assert!(filled.associative, "the outer boundary keeps its association");
    assert_eq!(filled.loops.len(), 1, "the erased island now fills");
    assert_eq!(filled.loops[0].sources, [outer.handle]);
    assert!(close(area(filled), 36.0));
}

#[test]
fn opening_the_boundary_ends_the_link() {
    let mut s = Session::new();
    let (ls, h) = square_of_lines(&mut s);
    // Pull the top edge away: the lines no longer enclose an area.
    s.execute("move", &json!({ "handles": [ls[2].clone()], "delta": [0, 5] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(!hh.associative);
    assert!(close(area(&hh), 100.0), "the hatch keeps its shape");
}

#[test]
fn moving_or_copying_the_hatch_alone_ends_the_link() {
    let mut s = Session::new();
    let (_, h) = square_of_lines(&mut s);
    let n = s.doc().unwrap().model.len();
    s.execute("copy", &json!({ "handles": [h.clone()], "delta": [30, 0] })).unwrap();
    let copy = s.doc().unwrap().model.iter().skip(n).find(|e| matches!(e.kind, EntityKind::Hatch(_))).map(|e| e.handle.hex()).unwrap();
    assert!(!hatch(&s, &copy).associative, "a copy away from the boundary isn't associative");
    assert!(hatch(&s, &h).associative, "the original still is");
    s.execute("move", &json!({ "handles": [h.clone()], "delta": [0, 30] })).unwrap();
    assert!(!hatch(&s, &h).associative);
}

/// The handles a command returned, in order.
fn handles(v: &Value) -> Vec<String> {
    v["handles"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().to_string()).collect()
}

fn sorted_sources(h: &Hatch) -> Vec<String> {
    let mut v: Vec<String> = h.loops.iter().flat_map(|l| &l.sources).map(|h| h.hex()).collect();
    v.sort();
    v
}

#[test]
fn copying_the_hatch_with_its_boundary_keeps_the_copy_associative() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    let out = handles(&s.execute("copy", &json!({ "handles": ls, "delta": [30, 0] })).unwrap());
    assert_eq!(out.len(), 5);
    let (copied_lines, copy) = (out[..4].to_vec(), out[4].clone());
    let ch = hatch(&s, &copy);
    assert!(ch.associative, "the copy follows its own boundary");
    let mut want = copied_lines.clone();
    want.sort();
    assert_eq!(sorted_sources(&ch), want, "the copy's loop names the copied lines");
    assert!(bounds(&ch).min.dist(Vec2::new(30.0, 0.0)) < 1e-6);
    // Stretch the copied right edge out by 5: the copy fills 15 x 10, the original stays 10 x 10.
    s.execute("stretch", &json!({ "window": [[38, -1], [42, 11]], "delta": [5, 0] })).unwrap();
    let ch = hatch(&s, &copy);
    assert!(ch.associative);
    assert!(close(area(&ch), 150.0), "copy area {}", area(&ch));
    let oh = hatch(&s, &h);
    assert!(oh.associative);
    assert!(close(area(&oh), 100.0), "original area {}", area(&oh));
}

#[test]
fn copying_the_hatch_with_part_of_its_boundary_ends_the_copys_link() {
    let mut s = Session::new();
    let (ls, h) = square_of_lines(&mut s);
    let sel = vec![ls[0].clone(), ls[1].clone(), ls[2].clone(), h.clone()];
    let out = handles(&s.execute("copy", &json!({ "handles": sel, "delta": [30, 0] })).unwrap());
    let ch = hatch(&s, &out[3]);
    assert!(!ch.associative, "three of four lines don't enclose the copy");
    assert!(hatch(&s, &h).associative);
}

#[test]
fn mirroring_the_hatch_onto_itself_with_part_of_its_boundary_ends_the_copys_link() {
    let mut s = Session::new();
    let (ls, h) = square_of_lines(&mut s);
    let sel = vec![ls[0].clone(), ls[1].clone(), ls[2].clone(), h.clone()];
    let out = handles(&s.execute("mirror", &json!({ "handles": sel, "p1": [5, 0], "p2": [5, 10] })).unwrap());
    let ch = hatch(&s, &out[3]);
    assert!(!ch.associative, "a copy made with part of its boundary keeps no link, even where the original boundary still encloses it");
    assert!(sorted_sources(&ch).is_empty());
    assert!(hatch(&s, &h).associative);
}

#[test]
fn copying_a_selection_that_names_an_object_twice_copies_it_once() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h);
    let twice: Vec<String> = ls.iter().chain(ls.iter()).cloned().collect();
    let out = handles(&s.execute("copy", &json!({ "handles": twice, "delta": [30, 0] })).unwrap());
    assert_eq!(out.len(), 5, "one copy per object");
    let ch = hatch(&s, &out[4]);
    assert!(ch.associative);
    let mut want = out[..4].to_vec();
    want.sort();
    assert_eq!(sorted_sources(&ch), want);
}

#[test]
fn copying_the_hatch_with_its_boundary_twice_links_each_copy_to_its_own_lines() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h);
    let out = handles(&s.execute("copy", &json!({ "handles": ls, "delta": [30, 0], "count": 2 })).unwrap());
    assert_eq!(out.len(), 10);
    for set in out.chunks(5) {
        let ch = hatch(&s, &set[4]);
        assert!(ch.associative);
        let mut want = set[..4].to_vec();
        want.sort();
        assert_eq!(sorted_sources(&ch), want);
    }
}

#[test]
fn mirroring_the_hatch_with_its_boundary_keeps_the_copy_associative() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    let out = handles(&s.execute("mirror", &json!({ "handles": ls, "p1": [20, 0], "p2": [20, 10] })).unwrap());
    let ch = hatch(&s, &out[4]);
    assert!(ch.associative, "the mirrored copy follows its own boundary");
    let mut want = out[..4].to_vec();
    want.sort();
    assert_eq!(sorted_sources(&ch), want);
    assert!(bounds(&ch).min.dist(Vec2::new(30.0, 0.0)) < 1e-6);
    assert!(hatch(&s, &h).associative);
}

/// ROTATE and SCALE with the copy option copy a hatch together with its boundary; the copy names
/// the copied lines and the original keeps its own.
fn assert_copy_follows_copied_lines(s: &Session, out: &[String], original: &str) {
    assert_eq!(out.len(), 5);
    let ch = hatch(s, &out[4]);
    assert!(ch.associative, "the copy follows its own boundary");
    let mut want = out[..4].to_vec();
    want.sort();
    assert_eq!(sorted_sources(&ch), want, "the copy's loop names the copied lines");
    assert!(hatch(s, original).associative);
}

#[test]
fn rotating_a_copy_of_the_hatch_with_its_boundary_keeps_the_copy_associative() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    let out = handles(&s.execute("rotate", &json!({ "handles": ls, "base": [20, 0], "angle": 90, "copy": true })).unwrap());
    assert_copy_follows_copied_lines(&s, &out, &h);
    assert!(close(area(&hatch(&s, &out[4])), 100.0));
}

#[test]
fn scaling_a_copy_of_the_hatch_with_its_boundary_keeps_the_copy_associative() {
    let mut s = Session::new();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    let out = handles(&s.execute("scale", &json!({ "handles": ls, "base": [30, 0], "factor": 2, "copy": true })).unwrap());
    assert_copy_follows_copied_lines(&s, &out, &h);
    assert!(close(area(&hatch(&s, &out[4])), 400.0));
    assert!(close(area(&hatch(&s, &h)), 100.0));
}

#[test]
fn imported_boundary_flags_survive_refill_and_copy() {
    let mut session = Session::new();
    let boundary = handle(&session.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let hatch_handle = handle(&session.execute("hatch", &json!({ "handles": [boundary.clone()] })).unwrap());
    session.doc_mut().unwrap().model.modify(Handle::parse_hex(&hatch_handle).unwrap(), |entity| {
        if let EntityKind::Hatch(hatch) = &mut entity.kind {
            hatch.loops[0].boundary_flags = Some(7);
        }
    });
    let expected = hatch(&session, &hatch_handle).loops[0].boundary_flags;
    session.execute("move", &json!({ "handles": [boundary], "delta": [10, 0] })).unwrap();
    assert_eq!(hatch(&session, &hatch_handle).loops[0].boundary_flags, expected);
    let count = session.doc().unwrap().model.len();
    session.execute("copy", &json!({ "handles": [hatch_handle], "delta": [30, 0] })).unwrap();
    let copy = session.doc().unwrap().model.iter().skip(count).find(|entity| matches!(entity.kind, EntityKind::Hatch(_))).unwrap();
    let EntityKind::Hatch(copied) = &copy.kind else { panic!("not a hatch") };
    assert_eq!(copied.loops[0].boundary_flags, expected);
}

/// Removing the outer loop through HATCHEDIT re-nests the island into the outer loop, and
/// the stored External (1) bit follows: the island's flags go from 6 (bit clear) to 7.
#[test]
fn hatchedit_keeps_the_stored_external_bit_in_step_when_the_outer_loop_goes() {
    let mut session = Session::new();
    let outer = handle(&session.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 4] })).unwrap());
    let inner = handle(&session.execute("rectang", &json!({ "p1": [1, 1], "p2": [3, 3] })).unwrap());
    let hatch_handle = handle(&session.execute("hatch", &json!({ "handles": [outer, inner], "associative": false })).unwrap());
    session.doc_mut().unwrap().model.modify(Handle::parse_hex(&hatch_handle).unwrap(), |entity| {
        if let EntityKind::Hatch(hatch) = &mut entity.kind {
            for l in &mut hatch.loops {
                l.boundary_flags = Some(if l.outer { 7 } else { 6 });
            }
        }
    });
    let outer_index = hatch(&session, &hatch_handle).loops.iter().position(|l| l.outer).expect("an outer loop");
    session.execute("hatchedit", &json!({ "handles": [hatch_handle.clone()], "removeLoops": [outer_index] })).unwrap();
    let loops = &hatch(&session, &hatch_handle).loops;
    assert_eq!(loops.len(), 1);
    assert!(loops[0].outer, "the island becomes the outer loop");
    assert_eq!(loops[0].boundary_flags, Some(7), "its stored External bit follows the new nesting");
}

#[test]
fn non_associative_hatch_keeps_no_sources() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()], "associative": false })).unwrap());
    assert!(hatch(&s, &h).loops.iter().all(|l| l.sources.is_empty()));
    s.execute("move", &json!({ "handles": [r], "delta": [10, 0] })).unwrap();
    assert!(bounds(&hatch(&s, &h)).min.dist(Vec2::ZERO) < 1e-9, "stays put");
}

#[test]
fn hostile_sources_never_panic() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let rh = Handle::parse_hex(&r).unwrap();
    let sq = vec![PolyVertex::new(Vec2::ZERO), PolyVertex::new(Vec2::new(4.0, 0.0)), PolyVertex::new(Vec2::new(4.0, 2.0))];
    let nan = vec![PolyVertex::new(Vec2::new(f64::NAN, 0.0)); 3];
    let mut sources = vec![Handle(u64::MAX), Handle(0), rh];
    sources.extend((1..10_000).map(Handle));
    let k = EntityKind::Hatch(Hatch {
        pattern: "ANSI31".into(),
        solid: false,
        loops: vec![
            HatchLoop { vertices: sq, outer: true, boundary_flags: None, sources: sources.clone() },
            HatchLoop { vertices: nan, outer: false, boundary_flags: None, sources },
        ],
        scale: 1.0,
        angle: 0.0,
        associative: true,
        style: 0,
        elevation: 0.0,
        gradient: None,
        origin: Vec2::ZERO,
        background: None,
        pattern_lines: Vec::new(),
        pixel_size: None,
    });
    s.add_entity(k).unwrap();
    s.execute("move", &json!({ "handles": [r], "delta": [1, 1] })).unwrap();
    s.execute("erase", &json!({ "handles": "all" })).ok();
}

#[test]
fn interactive_stretch_at_the_command_line_refills() {
    let mut s = Session::new();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[5, 5]] })).unwrap());
    // Crossing-select the right edge and stretch it 5 to the right: the hatch fills 15 x 10.
    s.script("STRETCH\nC\n12,-1\n8,11\n\n0,0\n5,0\n").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(close(area(&hh), 150.0), "area {}", area(&hh));
}

/// A 20 x 20 square with a 4 x 4 square hole as a region, made by BOUNDARY from two rectangles
/// that stay in the drawing. Returns the outer rectangle, the inner one and the region.
fn square_with_hole_region(s: &mut Session) -> (String, String, String) {
    let a = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap());
    let b = handle(&s.execute("rectang", &json!({ "p1": [8, 8], "p2": [12, 12] })).unwrap());
    s.cmdline("(command \"_.-boundary\" \"_A\" \"_O\" \"_R\" \"\" (list 2 2) \"\")").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let d = s.doc().unwrap();
    let r = d.model.iter().find(|e| matches!(e.kind, EntityKind::Region(_))).unwrap().handle.hex();
    (a, b, r)
}

#[test]
fn hatch_over_a_region_and_its_objects_stays_associative() {
    let mut s = Session::new();
    let (_, b, _) = square_with_hole_region(&mut s);
    let h = handle(&s.execute("hatch", &json!({ "points": [[2, 2]] })).unwrap());
    let hh = hatch(&s, &h);
    assert!(hh.associative, "the new hatch keeps its link");
    assert!(hh.loops.iter().all(|l| !l.sources.is_empty()), "every loop remembers its objects");
    let before = area(&hh);
    // Grow the inner rectangle: the hole follows it and the filled area shrinks.
    s.execute("scale", &json!({ "handles": [b], "base": [10, 10], "factor": 1.5 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(area(&hh) < before, "area {} was {before}", area(&hh));
}

#[test]
fn hatch_over_a_region_alone_follows_it() {
    let mut s = Session::new();
    let (a, b, r) = square_with_hole_region(&mut s);
    s.execute("erase", &json!({ "handles": [a, b] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[2, 2]] })).unwrap());
    let hh = hatch(&s, &h);
    assert!(hh.associative, "the new hatch keeps its link");
    assert!(hh.loops.iter().any(|l| !l.outer), "the region's hole is an island");
    let (area0, b0) = (area(&hh), bounds(&hh));
    s.execute("move", &json!({ "handles": [r], "delta": [100, 50] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(close(area(&hh), area0), "the hole moved along: area {} was {area0}", area(&hh));
    assert!(bounds(&hh).min.x > b0.max.x, "the hatch moved with the region");
}

#[test]
fn hatch_over_a_rotated_region_keeps_its_hole() {
    // A hole off-centre: a half turn puts it where the outer loop was closest by bounds.
    let mut s = Session::new();
    let a = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap());
    let b = handle(&s.execute("rectang", &json!({ "p1": [1, 1], "p2": [3, 3] })).unwrap());
    s.cmdline("(command \"_.-boundary\" \"_A\" \"_O\" \"_R\" \"\" (list 10 10) \"\")").unwrap();
    assert!(s.running.is_none(), "{}", s.prompt_text());
    let r = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Region(_))).unwrap().handle.hex();
    s.execute("erase", &json!({ "handles": [a, b] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[10, 10]] })).unwrap());
    let area0 = area(&hatch(&s, &h));
    s.execute("rotate", &json!({ "handles": [r], "base": [10, 10], "angle": 180 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert!(close(area(&hh), area0), "the hole turned with the region: area {} was {area0}", area(&hh));
    let hole = hh.loops.iter().find(|l| !l.outer).expect("the hole stays");
    assert!(Bounds2::from_points(outline(hole)).min.x > 10.0, "the hole is where the region's hole went");
}

#[test]
fn moving_or_rotating_holed_region_with_its_hatch_keeps_hole() {
    let mut s = Session::new();
    let a = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap());
    let b = handle(&s.execute("rectang", &json!({ "p1": [1, 1], "p2": [5, 5] })).unwrap());
    s.cmdline("(command \"_.-boundary\" \"_A\" \"_O\" \"_R\" \"\" (list 10 10) \"\")").unwrap();
    let r = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Region(_))).unwrap().handle.hex();
    s.execute("erase", &json!({ "handles": [a, b] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[10, 10]] })).unwrap());

    s.execute("move", &json!({ "handles": [r.clone(), h.clone()], "delta": [100, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 2);
    assert!(close(area(&hh), 384.0), "area {}", area(&hh));
    let hole = hh.loops.iter().find(|l| !l.outer).expect("hole stays");
    assert!(Bounds2::from_points(outline(hole)).min.dist(Vec2::new(101.0, 1.0)) < 1e-6);

    s.execute("move", &json!({ "handles": [r.clone(), h.clone()], "delta": [-100, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 2);
    assert!(close(area(&hh), 384.0), "area {}", area(&hh));
    let hole = hh.loops.iter().find(|l| !l.outer).expect("hole stays");
    assert!(Bounds2::from_points(outline(hole)).min.dist(Vec2::new(1.0, 1.0)) < 1e-6);

    s.execute("rotate", &json!({ "handles": [r, h.clone()], "base": [50, 50], "angle": 180 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 2);
    assert!(close(area(&hh), 384.0), "area {}", area(&hh));
}

#[test]
fn union_filling_region_hole_drops_hatch_island() {
    let mut s = Session::new();
    let (a, b, r) = square_with_hole_region(&mut s);
    s.execute("erase", &json!({ "handles": [a, b] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[2, 2]] })).unwrap());
    assert_eq!(hatch(&s, &h).loops.len(), 2);

    let c = handle(&s.execute("circle", &json!({ "center": [10, 10], "radius": 4 })).unwrap());
    s.execute("region", &json!({ "handles": [c.clone()] })).unwrap();
    s.execute("union", &json!({ "handles": [r, c] })).unwrap();

    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 1, "filled hole is dropped: {:?}", hh.loops);
    assert!(hh.loops[0].outer);
    assert!(close(area(&hh), 400.0), "area {}", area(&hh));
}

#[test]
fn thin_walled_region_hatch_keeps_its_hole_on_move() {
    let mut s = Session::new();
    let a = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [1000, 1000] })).unwrap());
    let b = handle(&s.execute("rectang", &json!({ "p1": [0.05, 0.05], "p2": [999.95, 999.95] })).unwrap());
    s.cmdline("(command \"_.-boundary\" \"_A\" \"_O\" \"_R\" \"\" (list 0.025 500) \"\")").unwrap();
    let r = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Region(_))).unwrap().handle.hex();
    s.execute("erase", &json!({ "handles": [a, b] })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[0.025, 500]] })).unwrap());
    let expected = 1000.0 * 1000.0 - 999.9 * 999.9;
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 2);
    assert!(close(area(&hh), expected), "area {}", area(&hh));

    s.execute("move", &json!({ "handles": [r], "delta": [10, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative);
    assert_eq!(hh.loops.len(), 2);
    let outer = hh.loops.iter().find(|l| l.outer).unwrap();
    let island = hh.loops.iter().find(|l| !l.outer).unwrap();
    assert!(close(shoelace(&outline(outer)).abs(), 1_000_000.0));
    assert!(close(shoelace(&outline(island)).abs(), 999.9 * 999.9));
    assert!(close(area(&hh), expected), "area {}", area(&hh));
}

// ---------------- HATCHENFORCE (LAMB T564) ----------------

fn enforced() -> Session {
    let mut s = Session::new();
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 1 })).unwrap();
    s
}

fn present(s: &Session, h: &str) -> bool {
    s.doc().unwrap().entity(Handle::parse_hex(h).unwrap()).is_some()
}

/// The lines said since `from`.
fn said(s: &Session, from: usize) -> Vec<String> {
    s.log.iter().skip(from).filter(|l| l.contains("atch")).cloned().collect()
}

/// The model without the handles' order: what one Undo has to bring back.
fn model(s: &Session) -> Vec<(String, EntityKind)> {
    s.doc().unwrap().model.iter().map(|e| (e.handle.hex(), e.kind.clone())).collect()
}

fn new_hatches(s: &Session, but: &str) -> Vec<Hatch> {
    let hs = s.doc().unwrap().model.iter().filter(|e| e.handle.hex() != but);
    hs.filter_map(|e| if let EntityKind::Hatch(h) = &e.kind { Some(h.clone()) } else { None }).collect()
}

#[test]
fn enforce_is_off_until_turned_on_and_is_a_saved_preference() {
    let mut s = Session::new();
    assert_eq!(s.execute("options", &json!({})).unwrap()["HATCHENFORCE"], json!(0));
    assert_eq!(s.execute("options", &json!({ "HATCHENFORCE": 1 })).unwrap()["HATCHENFORCE"], json!(1));
    assert!(s.execute("options", &json!({ "HATCHENFORCE": 2 })).is_err());
    assert_eq!(s.execute("options", &json!({ "reset": true })).unwrap()["HATCHENFORCE"], json!(0));
}

#[test]
fn enforce_makes_every_new_hatch_associative_and_says_so_once() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let from = s.log.len();
    let h = handle(&s.execute("hatch", &json!({ "handles": [r], "associative": false })).unwrap());
    assert!(hatch(&s, &h).associative);
    assert_eq!(said(&s, from), ["HATCHENFORCE is on: the hatch stays associative."]);
    // HATCHEDIT's Disassociate is refused with the same words; its other changes stand.
    let from = s.log.len();
    s.execute("hatchedit", &json!({ "handles": [h.clone()], "associative": false, "scale": 3 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && hh.scale == 3.0);
    assert_eq!(said(&s, from), ["HATCHENFORCE is on: the hatch stays associative."]);
    // HPASSOC 0, asked for at the prompt.
    s.execute("setvar", &json!({ "name": "HPASSOC", "value": 0 })).unwrap();
    s.execute("rectang", &json!({ "p1": [10, 0], "p2": [14, 2] })).unwrap();
    s.cmdline("-hatch").unwrap();
    s.cmdline("11,1").unwrap();
    s.cmdline("").unwrap();
    assert!(new_hatches(&s, &h).iter().all(|x| x.associative && !x.loops[0].sources.is_empty()));
    assert_eq!(new_hatches(&s, &h).len(), 1);
}

#[test]
fn enforce_matchprop_from_an_unbound_hatch_keeps_the_target_bound() {
    let mut s = Session::new();
    let a = handle(&s.execute("rectang", &json!({ "p1": [20, 0], "p2": [24, 2] })).unwrap());
    let from = handle(&s.execute("hatch", &json!({ "handles": [a], "associative": false, "scale": 5 })).unwrap());
    // Not with SETVAR, which ties the hatches there are.
    s.settings.hatch_enforce = true;
    let (_, h) = square_of_lines(&mut s);
    s.execute("matchprop", &json!({ "source": from.clone(), "targets": [h.clone()] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && hh.scale == 5.0 && hh.loops[0].sources.len() == 4);
    assert!(!hatch(&s, &from).associative, "a hatch that was unbound before is left alone");
}

#[test]
fn enforce_puts_back_a_hatch_moved_without_its_boundary() {
    let mut s = enforced();
    let (ls, h) = square_of_lines(&mut s);
    let other = line(&mut s, [50.0, 0.0], [60.0, 0.0]);
    let was = hatch(&s, &h);
    let before = model(&s);
    let from = s.log.len();
    s.execute("move", &json!({ "handles": [h.clone(), other.clone()], "delta": [0, 30] })).unwrap();
    assert_eq!(hatch(&s, &h), was);
    assert_ne!(model(&s), before, "the line did move");
    assert_eq!(said(&s, from), [format!("Hatch {h}: a hatch cannot leave its boundary.")]);
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    // Turned, scaled or lifted alone: the same.
    s.execute("rotate", &json!({ "handles": [h.clone()], "base": [0, 0], "angle": 30 })).unwrap();
    s.execute("scale", &json!({ "handles": [h.clone()], "base": [0, 0], "factor": 2 })).unwrap();
    s.execute("change", &json!({ "handles": [h.clone()], "elevation": 7 })).unwrap();
    assert_eq!(hatch(&s, &h), was);
    // Together with its boundary it goes, and stays linked.
    let mut all = ls.clone();
    all.push(h.clone());
    s.execute("change", &json!({ "handles": all.clone(), "elevation": 7 })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && hh.elevation == 7.0 && sorted_sources(&hh) == sorted_sources(&was));
    s.execute("move", &json!({ "handles": all, "delta": [20, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && bounds(&hh).min.dist(Vec2::new(20.0, 0.0)) < 1e-6);
}

#[test]
fn enforce_deletes_a_hatch_with_its_boundary_and_one_undo_brings_both_back() {
    let mut s = enforced();
    let (ls, h) = square_of_lines(&mut s);
    let before = model(&s);
    let from = s.log.len();
    s.execute("erase", &json!({ "handles": ls.clone() })).unwrap();
    assert!(!present(&s, &h));
    assert_eq!(said(&s, from), [format!("Hatch {h}: its boundary is gone, so it was deleted.")]);
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    s.execute("redo", &json!({})).unwrap();
    assert!(!present(&s, &h) && s.doc().unwrap().model.is_empty());
    s.execute("u", &json!({})).unwrap();
    // Opened instead of erased; the hatch was selected.
    s.set_selection(vec![Handle::parse_hex(&h).unwrap()]);
    s.execute("move", &json!({ "handles": [ls[2].clone()], "delta": [0, 5] })).unwrap();
    assert!(!present(&s, &h) && s.selection().is_empty());
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    // The hatch erased itself: nothing to say, nothing else goes.
    let from = s.log.len();
    s.execute("erase", &json!({ "handles": [h] })).unwrap();
    assert_eq!(s.doc().unwrap().model.len(), 4);
    assert!(said(&s, from).is_empty());
}

#[test]
fn enforce_undo_of_an_edit_made_while_off_is_left_alone() {
    let mut s = Session::new();
    let (ls, h) = square_of_lines(&mut s);
    s.execute("hatchedit", &json!({ "handles": [h.clone()], "associative": false })).unwrap();
    s.execute("erase", &json!({ "handles": ls })).unwrap();
    s.execute("u", &json!({})).unwrap();
    s.execute("u", &json!({})).unwrap();
    assert!(hatch(&s, &h).associative);
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 1 })).unwrap();
    s.execute("redo", &json!({ "count": 2 })).unwrap();
    assert!(!hatch(&s, &h).associative, "redo gives what was there");
}

#[test]
fn enforce_says_one_line_for_several_hatches() {
    let mut s = enforced();
    let mut rs = Vec::new();
    for x in [0, 10, 20] {
        let r = handle(&s.execute("rectang", &json!({ "p1": [x, 0], "p2": [x + 4, 2] })).unwrap());
        s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap();
        rs.push(r);
    }
    let from = s.log.len();
    s.execute("erase", &json!({ "handles": rs })).unwrap();
    assert!(s.doc().unwrap().model.is_empty());
    assert_eq!(said(&s, from), ["3 hatches: their boundaries are gone, so they were deleted."]);
}

#[test]
fn enforce_still_fills_an_erased_island() {
    let mut s = enforced();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap();
    let c = handle(&s.execute("circle", &json!({ "center": [10, 10], "radius": 2 })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    s.execute("erase", &json!({ "handles": [c] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && hh.loops.len() == 1 && close(area(&hh), 400.0));
}

#[test]
fn enforce_draws_a_boundary_for_a_hatch_copied_or_pasted_without_one() {
    let mut s = enforced();
    s.execute("layer.new", &json!({ "name": "FILL", "current": true })).unwrap();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap();
    s.execute("circle", &json!({ "center": [10, 10], "radius": 2 })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    s.execute("layer.current", &json!({ "name": "0" })).unwrap();
    let before = model(&s);
    s.execute("copy", &json!({ "handles": [h.clone()], "delta": [30, 0] })).unwrap();
    assert_eq!(model(&s).len(), before.len() + 3, "the copy and a polyline for each of its two loops");
    let copy = new_hatches(&s, &h).remove(0);
    assert!(copy.associative && close(area(&copy), area(&hatch(&s, &h))));
    for l in &copy.loops {
        let e = s.doc().unwrap().entity(l.sources[0]).unwrap().clone();
        assert_eq!(e.common.layer, "FILL");
        assert!(matches!(&e.kind, EntityKind::LwPolyline(p) if p.closed && p.vertices == l.vertices));
    }
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    s.execute("copyclip", &json!({ "handles": [h.clone()] })).unwrap();
    s.execute("pasteclip", &json!({ "at": [100, 100] })).unwrap();
    let pasted = new_hatches(&s, &h).remove(0);
    assert!(pasted.associative && pasted.loops.iter().all(|l| l.sources.len() == 1));
    assert_eq!(model(&s).len(), before.len() + 3);
}

#[test]
fn enforce_links_an_exploded_block_hatch_to_what_came_with_it() {
    let mut s = enforced();
    let (mut ls, h) = square_of_lines(&mut s);
    ls.push(h.clone());
    // With its lines: linked to the lines, no boundary drawn. Alone: a boundary is drawn.
    for (name, hs, extra) in [("ALL", ls.clone(), 0), ("FILL", vec![h.clone()], 1)] {
        s.execute("block", &json!({ "name": name, "base": [0, 0], "handles": hs.clone(), "keep": "retain" })).unwrap();
        let n = s.doc().unwrap().model.len();
        let i = handle(&s.execute("insert", &json!({ "name": name, "at": [40, 0] })).unwrap());
        s.execute("explode", &json!({ "handles": [i] })).unwrap();
        assert_eq!(s.doc().unwrap().model.len(), n + hs.len() + extra, "{name}");
        let x = new_hatches(&s, &h).remove(0);
        assert!(x.associative && close(area(&x), 100.0), "{name}");
        assert_eq!(x.loops[0].sources.len(), if extra == 0 { 4 } else { 1 }, "{name}");
        // A definition is not drawn in.
        assert_eq!(s.doc().unwrap().block(name).unwrap().entities.len(), hs.len(), "{name}");
        s.execute("u", &json!({})).unwrap();
        s.execute("u", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().model.len(), n);
    }
}

#[test]
fn enforce_holds_for_lisp_entdel_and_at_the_prompt() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [&r] })).unwrap());
    let before = model(&s);
    s.cmdline(&format!(r#"(entdel (handent "{r}"))"#)).unwrap();
    assert!(!present(&s, &h));
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    s.set_selection(vec![Handle::parse_hex(&h).unwrap()]);
    for t in ["move", "0,0", "5,5"] {
        s.cmdline(t).unwrap();
    }
    assert_eq!(model(&s), before);
}

// ---------------- HATCHENFORCE: a boundary taken apart, cut or joined (LAMB T779) ----------------

/// Hatch `h` is linked, covers `want`, and every object it lists is in the model.
fn assert_linked(s: &Session, h: &str, want: f64, sources: &[usize], what: &str) {
    assert!(present(s, h), "{what}: the hatch is still there");
    let hh = hatch(s, h);
    assert!(hh.associative, "{what}");
    assert!((area(&hh) - want).abs() < 1e-3 * want, "{what}: area {} for {want}", area(&hh));
    assert_eq!(hh.loops.iter().map(|l| l.sources.len()).collect::<Vec<_>>(), sources, "{what}");
    let d = s.doc().unwrap();
    assert!(hh.loops.iter().flat_map(|l| &l.sources).all(|x| d.model.contains(*x)), "{what}");
}

fn undone(s: &mut Session, before: &[(String, EntityKind)], what: &str) {
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(s), before, "{what}: one Undo");
}

#[test]
fn enforce_links_a_hatch_to_the_lines_of_its_exploded_boundary() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    // Exploded together with a rectangle that crosses it, and with a circle left alone inside.
    let x = handle(&s.execute("rectang", &json!({ "p1": [5, 5], "p2": [15, 15] })).unwrap());
    s.execute("circle", &json!({ "center": [3, 3], "radius": 1 })).unwrap();
    let before = model(&s);
    let from = s.log.len();
    s.execute("explode", &json!({ "handles": [r, x] })).unwrap();
    assert_linked(&s, &h, 100.0, &[4], "explode");
    assert!(said(&s, from).is_empty());
    s.execute("stretch", &json!({ "window": [[-1, -1], [1, 11]], "delta": [-5, 0] })).unwrap();
    assert_linked(&s, &h, 150.0, &[4], "stretch of a piece");
    s.execute("u", &json!({})).unwrap();
    undone(&mut s, &before, "explode");
    // Off: as before.
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 0 })).unwrap();
    let r = hatch(&s, &h).loops[0].sources[0].hex();
    s.execute("explode", &json!({ "handles": [r] })).unwrap();
    assert!(!hatch(&s, &h).associative);
}

#[test]
fn enforce_keeps_arcs_of_an_exploded_boundary() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10], "fillet": 2 })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    let (want, n) = (area(&hatch(&s, &h)), hatch(&s, &h).loops[0].vertices.len());
    s.execute("explode", &json!({ "handles": [r] })).unwrap();
    assert_linked(&s, &h, want, &[n], "explode");
    assert_eq!(hatch(&s, &h).loops[0].vertices.iter().filter(|v| v.bulge != 0.0).count(), 4);
}

#[test]
fn enforce_keeps_the_link_through_break_join_pedit_fillet_and_chamfer() {
    let mut s = enforced();
    let (ls, h) = square_of_lines(&mut s);
    let start = model(&s);
    s.execute("breakatpoint", &json!({ "handle": ls[0], "at": [4, 0] })).unwrap();
    assert_linked(&s, &h, 100.0, &[5], "break");
    let broken = model(&s);
    let piece = hatch(&s, &h).loops[0].sources.iter().map(|x| x.hex()).find(|x| !ls.contains(x)).unwrap();
    s.execute("join", &json!({ "handles": [ls[0], piece] })).unwrap();
    assert_linked(&s, &h, 100.0, &[4], "join back");
    undone(&mut s, &broken, "join");
    undone(&mut s, &start, "break");
    s.execute("join", &json!({ "handles": [ls[0], ls[1]] })).unwrap();
    assert_linked(&s, &h, 100.0, &[3], "join of two sides");
    undone(&mut s, &start, "join of two sides");
    s.execute("pedit", &json!({ "handle": ls[0], "option": "join", "join": [ls[1], ls[2], ls[3]] })).unwrap();
    assert_linked(&s, &h, 100.0, &[1], "pedit join");
    undone(&mut s, &start, "pedit join");
    let corner = |r: f64| 100.0 - r * r * (1.0 - std::f64::consts::FRAC_PI_4);
    s.execute("fillet", &json!({ "h1": ls[0], "p1": [5, 0], "h2": ls[1], "p2": [10, 5], "radius": 2 })).unwrap();
    assert_linked(&s, &h, corner(2.0), &[5], "fillet");
    assert_eq!(hatch(&s, &h).loops[0].vertices.iter().filter(|v| v.bulge != 0.0).count(), 1);
    undone(&mut s, &start, "fillet");
    // A gap HPGAPTOL would bridge is where the arc goes.
    s.execute("setvar", &json!({ "name": "HPGAPTOL", "value": 5 })).unwrap();
    s.execute("fillet", &json!({ "h1": ls[0], "p1": [5, 0], "h2": ls[1], "p2": [10, 5], "radius": 2 })).unwrap();
    assert_linked(&s, &h, corner(2.0), &[5], "fillet with HPGAPTOL");
    s.execute("u", &json!({})).unwrap();
    s.execute("setvar", &json!({ "name": "HPGAPTOL", "value": 0 })).unwrap();
    s.execute("chamfer", &json!({ "h1": ls[0], "p1": [5, 0], "h2": ls[1], "p2": [10, 5], "d1": 2, "d2": 2 })).unwrap();
    assert_linked(&s, &h, 98.0, &[5], "chamfer");
    undone(&mut s, &start, "chamfer");
}

#[test]
fn enforce_keeps_the_link_when_a_closed_polyline_is_broken() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    let before = model(&s);
    s.execute("explode", &json!({ "handles": [r] })).unwrap();
    let ls: Vec<String> = hatch(&s, &h).loops[0].sources.iter().map(|x| x.hex()).collect();
    s.execute("join", &json!({ "handles": ls })).unwrap();
    assert_linked(&s, &h, 100.0, &[1], "explode and join");
    let r = hatch(&s, &h).loops[0].sources[0].hex();
    s.execute("breakatpoint", &json!({ "handle": r, "at": [5, 0] })).unwrap();
    assert!(present(&s, &h) && hatch(&s, &h).associative && close(area(&hatch(&s, &h)), 100.0));
    s.execute("u", &json!({})).unwrap();
    s.execute("u", &json!({})).unwrap();
    undone(&mut s, &before, "explode and join");
}

/// Two 10 x 10 rooms with a 10 wide gap, under one top and one bottom line.
#[test]
fn enforce_links_each_hatch_to_its_part_of_a_trimmed_line() {
    let mut s = enforced();
    let top = line(&mut s, [0.0, 10.0], [30.0, 10.0]);
    line(&mut s, [0.0, 0.0], [30.0, 0.0]);
    let ends: Vec<String> = [0.0, 10.0, 20.0, 30.0].into_iter().map(|x| line(&mut s, [x, 0.0], [x, 10.0])).collect();
    let a = handle(&s.execute("hatch", &json!({ "points": [[5, 5]] })).unwrap());
    let b = handle(&s.execute("hatch", &json!({ "points": [[25, 5]] })).unwrap());
    let before = model(&s);
    s.execute("trim", &json!({ "handle": top, "pick": [15, 10], "edges": [ends[1], ends[2]] })).unwrap();
    assert_linked(&s, &a, 100.0, &[4], "left room");
    assert_linked(&s, &b, 100.0, &[4], "right room");
    let tops = |h: &str| hatch(&s, h).loops[0].sources.iter().map(|x| x.hex()).filter(|x| *x == top).count();
    assert_eq!(tops(&a) + tops(&b), 1, "one room has the line, the other the new piece");
    undone(&mut s, &before, "trim");
    // Opened with nothing to close it: the hatch goes, and says so.
    let from = s.log.len();
    s.execute("trim", &json!({ "handle": top, "pick": [5, 10], "edges": [ends[1]] })).unwrap();
    assert!(!present(&s, &a));
    assert_linked(&s, &b, 100.0, &[4], "the other room");
    assert_eq!(said(&s, from), [format!("Hatch {a}: its boundary is gone, so it was deleted.")]);
    undone(&mut s, &before, "trim open");
}

#[test]
fn enforce_keeps_both_links_when_the_outside_or_the_island_is_exploded() {
    let mut s = enforced();
    let o = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [20, 20] })).unwrap());
    let i = handle(&s.execute("rectang", &json!({ "p1": [8, 8], "p2": [12, 12] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    let before = model(&s);
    let sizes = |s: &Session| {
        let hh = hatch(s, &h);
        hh.loops.iter().map(|l| (l.outer, Bounds2::from_points(outline(l)).width().round(), l.sources.len())).collect::<Vec<_>>()
    };
    for (hs, want) in [(vec![&o], (4, 1)), (vec![&i], (1, 4)), (vec![&o, &i], (4, 4))] {
        s.execute("explode", &json!({ "handles": hs })).unwrap();
        assert!(present(&s, &h) && hatch(&s, &h).associative);
        assert_eq!(sizes(&s), [(true, 20.0, want.0), (false, 4.0, want.1)]);
        undone(&mut s, &before, "explode");
    }
    // The island cut to another shape follows its pieces.
    s.execute("explode", &json!({ "handles": [&i] })).unwrap();
    let ls: Vec<String> = hatch(&s, &h).loops[1].sources.iter().map(|x| x.hex()).collect();
    let at = |s: &Session, p: Vec2| {
        let d = s.doc().unwrap();
        let on = |x: &&String| matches!(&d.entity(Handle::parse_hex(x).unwrap()).unwrap().kind, EntityKind::Line(l) if l.a.xy().mid(l.b.xy()).dist(p) < 1e-6);
        ls.iter().find(on).unwrap().clone()
    };
    let (low, right) = (at(&s, Vec2::new(10.0, 8.0)), at(&s, Vec2::new(12.0, 10.0)));
    s.execute("chamfer", &json!({ "h1": low, "p1": [9, 8], "h2": right, "p2": [12, 11], "d1": 1, "d2": 1 })).unwrap();
    assert_eq!(sizes(&s), [(true, 20.0, 1), (false, 4.0, 5)]);
    // An erased island is still filled, also when the same routine changes the outside.
    s.cmdline(&format!(
        r#"(progn (mapcar '(lambda (x) (entdel (handent x))) (list {})) (command "_.SCALE" (handent "{o}") "" "0,0" "2"))"#,
        hatch(&s, &h).loops[1].sources.iter().map(|x| format!("\"{}\"", x.hex())).collect::<Vec<_>>().join(" ")
    ))
    .unwrap();
    assert_eq!(sizes(&s), [(true, 40.0, 1)]);
}

#[test]
fn enforce_does_not_link_to_an_unrelated_object_the_command_moved() {
    let mut s = enforced();
    let (ls, h) = square_of_lines(&mut s);
    let big = handle(&s.execute("rectang", &json!({ "p1": [-20, -20], "p2": [40, 40] })).unwrap());
    s.execute("move", &json!({ "handles": [ls[2], big], "delta": [0, 5] })).unwrap();
    assert!(!present(&s, &h), "the big rectangle was no part of the boundary");
}

#[test]
fn enforce_links_a_block_hatch_exploded_in_place_to_the_new_objects() {
    let mut s = enforced();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [10, 10] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [r, h], "keep": "delete" })).unwrap();
    let i = handle(&s.execute("insert", &json!({ "name": "B", "at": [0, 0] })).unwrap());
    let n = s.doc().unwrap().model.len();
    s.execute("explode", &json!({ "handles": [i] })).unwrap();
    assert_eq!(s.doc().unwrap().model.len(), n + 1);
    let new = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Hatch(_))).unwrap().handle.hex();
    assert_linked(&s, &new, 100.0, &[1], "explode of the block");
}

#[test]
fn enforce_links_a_long_exploded_polyline() {
    let mut s = enforced();
    let pts: Vec<[f64; 2]> = (0..2000)
        .map(|i| {
            let (t, r) = (f64::from(i) * std::f64::consts::TAU / 2000.0, if i % 2 == 0 { 1000.0 } else { 990.0 });
            [r * t.cos(), r * t.sin()]
        })
        .collect();
    let p = handle(&s.execute("pline", &json!({ "points": pts, "closed": true })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [p.clone()] })).unwrap());
    let want = area(&hatch(&s, &h));
    let t = std::time::Instant::now();
    s.execute("explode", &json!({ "handles": [p] })).unwrap();
    println!("EXPLODE of 2,000 segments with a hatch: {:?}", t.elapsed());
    assert_linked(&s, &h, want, &[2000], "explode");
}

// ---------------- HATCHENFORCE: a boundary closed by an object already there (LAMB T798) ----------------

fn rect(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> String {
    handle(&s.execute("rectang", &json!({ "p1": a, "p2": b })).unwrap())
}

/// A hatched 10 x 10 rectangle with a 1 x 1 island at (1, 1), and the edge `edge` draws across it.
fn cut_by(edge: impl Fn(&mut Session) -> String) -> (Session, String, String, String, String) {
    let mut s = enforced();
    let r = rect(&mut s, [0.0, 0.0], [10.0, 10.0]);
    let i = rect(&mut s, [1.0, 1.0], [2.0, 2.0]);
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone(), i.clone()] })).unwrap());
    assert_eq!(hatch(&s, &h).loops.len(), 2);
    let e = edge(&mut s);
    (s, r, i, h, e)
}

fn lists(s: &Session, h: &str, l: usize) -> Vec<String> {
    let mut hs: Vec<String> = hatch(s, h).loops[l].sources.iter().map(|x| x.hex()).collect();
    hs.sort();
    hs
}

fn sorted(hs: &[&String]) -> Vec<String> {
    let mut hs: Vec<String> = hs.iter().map(|h| (*h).clone()).collect();
    hs.sort();
    hs
}

#[test]
fn enforce_fills_what_a_trim_leaves_up_to_a_line_it_did_not_change() {
    // At 6 the old inside point stays in, at 4 the cut takes it away.
    for x in [6.0, 4.0] {
        let (mut s, r, i, h, e) = cut_by(|s| line(s, [x, -5.0], [x, 15.0]));
        // Around it, touching nothing.
        rect(&mut s, [-50.0, -50.0], [50.0, 50.0]);
        let before = model(&s);
        let from = s.log.len();
        s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
        assert_linked(&s, &h, 10.0 * x - 1.0, &[2, 1], "trim to a line");
        assert_eq!(lists(&s, &h, 0), sorted(&[&r, &e]));
        assert_eq!(lists(&s, &h, 1), [i]);
        assert!(said(&s, from).is_empty());
        s.execute("move", &json!({ "handles": [e], "delta": [-1, 0] })).unwrap();
        assert_linked(&s, &h, 10.0 * (x - 1.0) - 1.0, &[2, 1], "the line moved");
        s.execute("u", &json!({})).unwrap();
        undone(&mut s, &before, "trim to a line");
    }
}

#[test]
fn enforce_fills_what_a_trim_of_one_side_leaves() {
    // The other sides run on past the cutting edge, which can be a closed shape around the cut part.
    for closed in [false, true] {
        let mut s = enforced();
        let (ls, h) = square_of_lines(&mut s);
        let e = if closed { rect(&mut s, [4.0, -5.0], [20.0, 15.0]) } else { line(&mut s, [4.0, -5.0], [4.0, 15.0]) };
        let before = model(&s);
        s.execute("trim", &json!({ "handle": ls[2], "pick": [8, 10], "edges": [e] })).unwrap();
        assert_linked(&s, &h, 40.0, &[4], "trim of one side");
        assert_eq!(lists(&s, &h, 0), sorted(&[&ls[0], &ls[2], &ls[3], &e]));
        undone(&mut s, &before, "trim of one side");
    }
}

#[test]
fn enforce_fills_up_to_an_arc_or_a_polyline() {
    // Through (6, 0) and (6, 10), bulging right to x = 7.
    let (rad, a) = (13.0_f64, (5.0_f64 / 13.0).asin());
    let segment = rad * rad * (a - a.sin() * a.cos());
    let arc = |s: &mut Session| handle(&s.execute("arc", &json!({ "center": [-6, 5], "radius": 13, "start": -40, "end": 40 })).unwrap());
    let zigzag = |s: &mut Session| handle(&s.execute("pline", &json!({ "points": [[6, -5], [6, 4], [8, 5], [6, 6], [6, 15]] })).unwrap());
    let edges: [(&dyn Fn(&mut Session) -> String, f64); 2] = [(&arc, 59.0 + segment), (&zigzag, 61.0)];
    for (n, (edge, want)) in edges.into_iter().enumerate() {
        let (mut s, r, i, h, e) = cut_by(edge);
        let before = model(&s);
        s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
        assert_linked(&s, &h, want, &[2, 1], "trim to a curve");
        assert_eq!(lists(&s, &h, 0), sorted(&[&r, &e]));
        assert_eq!(lists(&s, &h, 1), [i]);
        assert_eq!(hatch(&s, &h).loops[0].vertices.iter().filter(|v| v.bulge != 0.0).count(), 1 - n);
        undone(&mut s, &before, "trim to a curve");
    }
}

#[test]
fn enforce_keeps_the_hatch_where_a_line_lies_along_the_opening() {
    // BREAK beside a line, longer or shorter than the side.
    for (y0, y1) in [(-5.0, 15.0), (2.0, 8.0)] {
        let (mut s, r, i, h, e) = cut_by(|s| line(s, [10.0, y0], [10.0, y1]));
        let before = model(&s);
        s.execute("break", &json!({ "handle": r, "p1": [10, 3], "p2": [10, 7] })).unwrap();
        assert!(present(&s, &h) && hatch(&s, &h).associative);
        assert!(close(area(&hatch(&s, &h)), 99.0));
        assert!(lists(&s, &h, 0).contains(&e) && lists(&s, &h, 0).contains(&r));
        assert_eq!(lists(&s, &h, 1), [i]);
        undone(&mut s, &before, "break");
    }
    // One side erased, with an island.
    let mut s = enforced();
    let ls = [([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0, 10.0]), ([10.0, 10.0], [0.0, 10.0]), ([0.0, 10.0], [0.0, 0.0])]
        .map(|(a, b)| line(&mut s, a, b));
    let i = rect(&mut s, [4.0, 4.0], [6.0, 6.0]);
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    let e = line(&mut s, [10.0, -5.0], [10.0, 15.0]);
    let before = model(&s);
    s.execute("erase", &json!({ "handles": [ls[1]] })).unwrap();
    assert_linked(&s, &h, 96.0, &[4, 1], "erase");
    assert_eq!(lists(&s, &h, 0), sorted(&[&ls[0], &ls[2], &ls[3], &e]));
    assert_eq!(lists(&s, &h, 1), [i]);
    undone(&mut s, &before, "erase");
}

#[test]
fn enforce_drops_an_island_in_the_part_cut_off() {
    let (mut s, r, _, h, e) = cut_by(|s| line(s, [6.0, -5.0], [6.0, 15.0]));
    s.execute("trim", &json!({ "handle": r, "pick": [0, 5], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 40.0, &[2], "trim of the side with the island");
}

/// A 10 x 10 rectangle hatched round the rectangular islands `at`, and a line from `a` to `b`.
fn cut_through(at: &[[[f64; 2]; 2]], a: [f64; 2], b: [f64; 2]) -> (Session, String, Vec<String>, String, String) {
    let mut s = enforced();
    let r = rect(&mut s, [0.0, 0.0], [10.0, 10.0]);
    let is: Vec<String> = at.iter().map(|[p, q]| rect(&mut s, *p, *q)).collect();
    let all: Vec<String> = std::iter::once(&r).chain(&is).cloned().collect();
    let h = handle(&s.execute("hatch", &json!({ "handles": all })).unwrap());
    assert_eq!(hatch(&s, &h).loops.len(), 1 + at.len());
    let e = line(&mut s, a, b);
    (s, r, is, h, e)
}

#[test]
fn enforce_cuts_an_island_at_the_edge() {
    let (mut s, r, is, h, e) = cut_through(&[[[4.0, 4.0], [6.0, 6.0]]], [5.0, -5.0], [5.0, 15.0]);
    let before = model(&s);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 48.0, &[3], "trim through the island");
    assert_eq!(lists(&s, &h, 0), sorted(&[&r, &e, &is[0]]));
    assert!(bounds(&hatch(&s, &h)).max.x < 5.0 + 1e-6);
    let trimmed = model(&s);
    s.execute("move", &json!({ "handles": [is[0]], "delta": [0, 1] })).unwrap();
    assert_linked(&s, &h, 48.0, &[3], "the island moved up");
    assert!(outline(&hatch(&s, &h).loops[0]).iter().any(|p| p.dist(Vec2::new(4.0, 7.0)) < 1e-6));
    undone(&mut s, &trimmed, "the island moved up");
    // Clear of the line, away from the inside point: an island again.
    s.execute("move", &json!({ "handles": [is[0]], "delta": [-3, -3] })).unwrap();
    assert_linked(&s, &h, 46.0, &[2, 1], "the island moved clear");
    let b = bounds(&hatch(&s, &h));
    assert!(b.min.x > -1e-6 && b.max.x < 5.0 + 1e-6);
    // UNDO traces the loop again too, which can start it at another corner.
    s.execute("u", &json!({})).unwrap();
    assert_linked(&s, &h, 48.0, &[3], "the move clear undone");
    // Around the inside point, the same.
    s.execute("move", &json!({ "handles": [is[0]], "delta": [-3, -1] })).unwrap();
    assert_linked(&s, &h, 46.0, &[2, 1], "the island moved round the inside point");
    s.execute("u", &json!({})).unwrap();
    assert_linked(&s, &h, 48.0, &[3], "that move undone");
    undone(&mut s, &before, "trim through the island");

    // Off: as before.
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 0 })).unwrap();
    let was = hatch(&s, &h).loops;
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    let now = hatch(&s, &h);
    assert!(!now.associative);
    assert!(now.loops.iter().zip(&was).all(|(a, b)| a.vertices == b.vertices) && now.loops.len() == 2);
}

#[test]
fn enforce_frees_an_island_each_time_it_is_clear_of_the_edge() {
    let (mut s, r, is, h, e) = cut_through(&[[[4.0, 4.0], [6.0, 6.0]]], [5.0, -5.0], [5.0, 15.0]);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    let linked = |s: &Session, what: &str| {
        assert_linked(s, &h, 46.0, &[2, 1], what);
        assert_eq!((lists(s, &h, 0), lists(s, &h, 1)), (sorted(&[&r, &e]), vec![is[0].clone()]), "{what}");
    };
    // The second time onto the inside point.
    for (out, back) in [([-3, -3], [3, 3]), ([-3, -1], [3, 1])] {
        let cut = model(&s);
        s.execute("move", &json!({ "handles": [is[0]], "delta": out })).unwrap();
        linked(&s, "clear");
        undone(&mut s, &cut, "clear");
        s.execute("move", &json!({ "handles": [is[0]], "delta": out })).unwrap();
        let clear = model(&s);
        s.execute("move", &json!({ "handles": [is[0]], "delta": back })).unwrap();
        assert_linked(&s, &h, 48.0, &[3], "back through the edge");
        undone(&mut s, &clear, "back through the edge");
        s.execute("move", &json!({ "handles": [is[0]], "delta": back })).unwrap();
        assert_linked(&s, &h, 48.0, &[3], "back through the edge again");
    }
    // Wholly outside, from the edge and from within.
    let cut = model(&s);
    s.execute("move", &json!({ "handles": [is[0]], "delta": [40, 30] })).unwrap();
    assert_linked(&s, &h, 50.0, &[2], "outside");
    undone(&mut s, &cut, "outside");
    s.execute("move", &json!({ "handles": [is[0]], "delta": [-3, -3] })).unwrap();
    s.execute("move", &json!({ "handles": [is[0]], "delta": [40, 30] })).unwrap();
    assert_linked(&s, &h, 50.0, &[2], "outside from within");
}

#[test]
fn enforce_frees_an_island_when_the_edge_moves_off_it() {
    let (mut s, r, is, h, e) = cut_through(&[[[4.0, 4.0], [6.0, 6.0]]], [5.0, -5.0], [5.0, 15.0]);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    for _ in 0..2 {
        let cut = model(&s);
        // The line and the ends of the outline, not the island.
        s.execute("stretch", &json!({ "window": [[4.5, -6], [5.5, 16]], "delta": [3, 0] })).unwrap();
        assert_linked(&s, &h, 76.0, &[2, 1], "the edge moved off");
        assert_eq!((lists(&s, &h, 0), lists(&s, &h, 1)), (sorted(&[&r, &e]), vec![is[0].clone()]));
        undone(&mut s, &cut, "the edge moved off");
        s.execute("stretch", &json!({ "window": [[4.5, -6], [5.5, 16]], "delta": [3, 0] })).unwrap();
        s.execute("stretch", &json!({ "window": [[7.5, -6], [8.5, 16]], "delta": [-3, 0] })).unwrap();
        assert_linked(&s, &h, 48.0, &[3], "the edge moved back");
    }
}

#[test]
fn enforce_frees_one_island_of_two() {
    let at = [[[4.0, 1.0], [6.0, 3.0]], [[4.0, 6.0], [6.0, 8.0]]];
    let (mut s, r, is, h, e) = cut_through(&at, [5.0, -5.0], [5.0, 15.0]);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 46.0, &[4], "trim");
    let cut = model(&s);
    s.execute("move", &json!({ "handles": [is[1]], "delta": [-3, 0] })).unwrap();
    assert_linked(&s, &h, 44.0, &[3, 1], "one moved clear");
    assert_eq!((lists(&s, &h, 0), lists(&s, &h, 1)), (sorted(&[&r, &e, &is[0]]), vec![is[1].clone()]));
    undone(&mut s, &cut, "one moved clear");
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 0 })).unwrap();
    s.execute("move", &json!({ "handles": [is[1]], "delta": [-3, 0] })).unwrap();
    assert_linked(&s, &h, 48.0, &[4], "off");
}

#[test]
fn enforce_leaves_loops_that_were_not_one_inside_the_other() {
    // Two separate rectangles and one across the first, hatched together, then all moved about.
    let mut s = enforced();
    let r = rect(&mut s, [0.0, 0.0], [10.0, 10.0]);
    let far = rect(&mut s, [20.0, 0.0], [30.0, 10.0]);
    let across = rect(&mut s, [8.0, 2.0], [12.0, 4.0]);
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone(), far.clone(), across] })).unwrap());
    let n = |s: &Session| hatch(s, &h).loops.iter().map(|l| l.sources.len()).collect::<Vec<_>>();
    s.execute("move", &json!({ "handles": [far], "delta": [5, 0] })).unwrap();
    assert_eq!(n(&s), [1, 1, 1]);
    s.execute("move", &json!({ "handles": [r], "delta": [0, 1] })).unwrap();
    assert_eq!(n(&s), [1, 1, 1]);
}

#[test]
fn enforce_does_not_split_the_part_two_circles_share() {
    let mut s = enforced();
    s.execute("circle", &json!({ "center": [0, 0], "radius": 10 })).unwrap();
    let c = handle(&s.execute("circle", &json!({ "center": [10, 0], "radius": 4 })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "points": [[8, 0]] })).unwrap());
    assert_eq!(hatch(&s, &h).loops.iter().map(|l| l.sources.len()).collect::<Vec<_>>(), [2]);
    s.execute("move", &json!({ "handles": [c], "delta": [-8, 0] })).unwrap();
    assert_eq!(hatch(&s, &h).loops.iter().map(|l| l.sources.len()).collect::<Vec<_>>(), [2]);
}

#[test]
fn enforce_cuts_an_island_when_a_side_is_erased() {
    let mut s = enforced();
    let ls = [([5.0, 0.0], [0.0, 0.0]), ([0.0, 0.0], [0.0, 10.0]), ([0.0, 10.0], [5.0, 10.0])].map(|(a, b)| line(&mut s, a, b));
    let far = handle(&s.execute("pline", &json!({ "points": [[5, 0], [10, 0], [10, 10], [5, 10]] })).unwrap());
    let i = rect(&mut s, [4.0, 4.0], [6.0, 6.0]);
    let h = handle(&s.execute("hatch", &json!({ "points": [[1, 1]] })).unwrap());
    let e = line(&mut s, [5.0, -5.0], [5.0, 15.0]);
    let before = model(&s);
    s.execute("erase", &json!({ "handles": [far] })).unwrap();
    assert_linked(&s, &h, 48.0, &[5], "erase");
    assert_eq!(lists(&s, &h, 0), sorted(&[&ls[0], &ls[1], &ls[2], &e, &i]));
    assert!(bounds(&hatch(&s, &h)).max.x < 5.0 + 1e-6);
    undone(&mut s, &before, "erase");
}

#[test]
fn enforce_fills_the_larger_part_an_island_leaves() {
    // From side to side, so that no corner of it is strictly inside; cut at half its height.
    let (mut s, r, is, h, e) = cut_through(&[[[3.0, 0.0], [4.0, 10.0]]], [-5.0, 5.0], [15.0, 5.0]);
    let before = model(&s);
    s.execute("trim", &json!({ "handle": r, "pick": [5, 10], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 30.0, &[3], "trim");
    assert_eq!(lists(&s, &h, 0), sorted(&[&r, &e, &is[0]]));
    assert!(bounds(&hatch(&s, &h)).min.x > 4.0 - 1e-6);
    undone(&mut s, &before, "trim");
}

#[test]
fn enforce_cuts_only_the_islands_the_edge_crosses() {
    // Two crossed, one inside, one cut off, one that only touches the line.
    let at = [[[4.0, 4.0], [6.0, 6.0]], [[1.0, 1.0], [2.0, 2.0]], [[8.0, 8.0], [9.0, 9.0]], [[3.0, 7.0], [7.0, 8.0]], [[4.0, 1.0], [5.0, 2.0]]];
    let (mut s, r, is, h, e) = cut_through(&at, [5.0, -5.0], [5.0, 15.0]);
    let before = model(&s);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 50.0 - 2.0 - 1.0 - 2.0 - 1.0, &[4, 1, 1], "trim");
    assert_eq!(lists(&s, &h, 0), sorted(&[&r, &e, &is[0], &is[3]]));
    assert_eq!((lists(&s, &h, 1), lists(&s, &h, 2)), (vec![is[1].clone()], vec![is[4].clone()]));
    undone(&mut s, &before, "trim");
}

#[test]
fn enforce_cuts_a_round_island_into_an_arc() {
    let mut s = enforced();
    let r = rect(&mut s, [0.0, 0.0], [10.0, 10.0]);
    let c = handle(&s.execute("circle", &json!({ "center": [5, 5], "radius": 2 })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone(), c] })).unwrap());
    let e = line(&mut s, [5.0, -5.0], [5.0, 15.0]);
    let before = model(&s);
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    assert_linked(&s, &h, 50.0 - 2.0 * std::f64::consts::PI, &[3], "trim");
    assert!(hatch(&s, &h).loops[0].vertices.iter().any(|v| v.bulge != 0.0));
    undone(&mut s, &before, "trim");
}

#[test]
fn enforce_leaves_an_island_that_cannot_be_traced() {
    // The island has no object: only its outline is stored.
    let (mut s, r, _, h, e) = cut_through(&[[[4.0, 4.0], [6.0, 6.0]]], [5.0, -5.0], [5.0, 15.0]);
    let mut d = cadcraft_engine::doc::Drawing::clone(s.doc().unwrap());
    let unlink = |x: &mut cadcraft_engine::doc::Entity| {
        if let EntityKind::Hatch(h) = &mut x.kind {
            h.loops[1].sources.clear();
        }
    };
    d.modify_entity(Handle::parse_hex(&h).unwrap(), unlink).unwrap();
    s = Session::new();
    s.open_drawing(d, "stored.dxf", None);
    s.settings.hatch_enforce = true;
    let was = hatch(&s, &h).loops[1].clone();
    s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
    let now = hatch(&s, &h);
    assert!(now.associative);
    assert_eq!(now.loops.iter().map(|l| l.sources.len()).collect::<Vec<_>>(), [2, 0]);
    assert_eq!(now.loops[1], was);
}

#[test]
fn enforce_does_not_adopt_an_outline_around_the_hatch_or_a_hidden_edge() {
    let mut s = enforced();
    let (ls, h) = square_of_lines(&mut s);
    rect(&mut s, [-1.0, -1.0], [11.0, 11.0]);
    s.execute("circle", &json!({ "center": [5, 5], "radius": 1 })).unwrap();
    let e = line(&mut s, [10.0, -5.0], [10.0, 15.0]);
    s.execute("layer.new", &json!({ "name": "OFF" })).unwrap();
    s.execute("chprop", &json!({ "handles": [e], "layer": "OFF" })).unwrap();
    s.execute("layer.set", &json!({ "name": "OFF", "on": false })).unwrap();
    let before = model(&s);
    let from = s.log.len();
    s.execute("erase", &json!({ "handles": [ls[1]] })).unwrap();
    assert!(!present(&s, &h));
    assert_eq!(said(&s, from), [format!("Hatch {h}: its boundary is gone, so it was deleted.")]);
    undone(&mut s, &before, "erase");
    // Shown again, the line closes it.
    s.execute("layer.set", &json!({ "name": "OFF", "on": true })).unwrap();
    s.execute("erase", &json!({ "handles": [ls[1]] })).unwrap();
    assert_linked(&s, &h, 100.0, &[4], "erase with the line shown");
    s.execute("u", &json!({})).unwrap();
    // Off: as before.
    s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 0 })).unwrap();
    s.execute("erase", &json!({ "handles": [ls[1]] })).unwrap();
    assert!(present(&s, &h) && !hatch(&s, &h).associative);
}

/// `cargo test --release -p cadcraft-engine --test it -- --ignored --nocapture trim_among`.
#[test]
#[ignore = "a measurement, for a release build"]
fn trim_among_a_hundred_thousand_objects_costs_little_more_with_enforcement() {
    use cadcraft_engine::doc::{Common, Space};
    let (s, r, _, h, e) = cut_by(|s| line(s, [6.0, -5.0], [6.0, 15.0]));
    let mut d = cadcraft_engine::doc::Drawing::clone(s.doc().unwrap());
    let shape = d.entity(Handle::parse_hex(&r).unwrap()).unwrap().kind.clone();
    for i in 0..100_000 {
        let mut k = shape.clone();
        if let EntityKind::LwPolyline(p) = &mut k {
            let at = Vec2::new(100.0 + (i % 320) as f64 * 15.0, (i / 320) as f64 * 15.0);
            p.vertices.iter_mut().for_each(|v| v.p += at);
        }
        d.add(&Space::Model, Common::default(), k).unwrap();
    }
    let mut s = Session::new();
    s.open_drawing(d, "big.dxf", None);
    // Milliseconds of one TRIM. The spatial index of the drawing: built, as a pick leaves it; of the
    // drawing one edit earlier; or none, when a script trims before anything asked for one.
    let mut run = |on: bool, index: &str| {
        s.settings.hatch_enforce = on;
        cadcraft_engine::spatial::clear_cache();
        if index != "none" {
            cadcraft_engine::spatial::index(s.doc().unwrap(), &Space::Model).unwrap();
        }
        let edited = index == "one edit old";
        if edited {
            s.execute("line", &json!({ "points": [[-20, 0], [-20, 5]] })).unwrap();
        }
        let t = std::time::Instant::now();
        s.execute("trim", &json!({ "handle": r, "pick": [10, 5], "edges": [e] })).unwrap();
        let took = t.elapsed().as_secs_f64() * 1e3;
        if on {
            assert_linked(&s, &h, 59.0, &[2, 1], "trim");
        }
        (0..=usize::from(edited)).for_each(|_| assert!(s.execute("u", &json!({})).is_ok()));
        took
    };
    run(false, "built");
    let mut slow = false;
    for index in ["none", "one edit old", "built"] {
        let mut mid = |on| {
            let mut ts: Vec<f64> = (0..9).map(|_| run(on, index)).collect();
            ts.sort_by(f64::total_cmp);
            ts[4]
        };
        let (off, on) = (mid(false), mid(true));
        println!("TRIM, index {index}: off {off:.1} ms, on {on:.1} ms, {:.1} ms more", on - off);
        slow |= on - off >= 50.0;
    }
    assert!(!slow);
}

// ---------------- HATCHTIE (LAMB T780) ----------------

/// `d` written to DXF and read again: a file whose hatches have no boundary object.
fn as_file(d: &cadcraft_engine::doc::Drawing) -> cadcraft_engine::doc::Drawing {
    cadcraft_io::read(cadcraft_io::write_dxf(d).as_bytes(), "a.dxf").unwrap()
}

/// Rectangle and circle outlines with an unbound hatch each, a hatch over four loose lines on layer
/// `Fill`, and one that is still tied to its rectangle.
fn mixed() -> cadcraft_engine::doc::Drawing {
    let mut s = Session::new();
    s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap();
    handle(&s.execute("circle", &json!({ "center": [20, 5], "radius": 0.5 })).unwrap());
    handle(&s.execute("ellipse", &json!({ "center": [40, 5], "major": [6, 1], "ratio": 0.4 })).unwrap());
    let loose = [[60.0, 0.0], [64.0, 0.0], [64.0, 3.0], [60.0, 3.0]];
    (0..4).for_each(|i| drop(line(&mut s, loose[i], loose[(i + 1) % 4])));
    let tied = handle(&s.execute("rectang", &json!({ "p1": [80, 0], "p2": [84, 2] })).unwrap());
    let unbound: Vec<String> =
        [[2.0, 1.0], [20.0, 5.0], [40.0, 5.0], [62.0, 1.5]].iter().map(|p| handle(&s.execute("hatch", &json!({ "points": [p] })).unwrap())).collect();
    s.execute("hatch", &json!({ "handles": [tied] })).unwrap();
    s.execute("layer.new", &json!({ "name": "Fill" })).unwrap();
    s.execute("chprop", &json!({ "handles": [unbound[3]], "layer": "Fill" })).unwrap();
    s.execute("hatchedit", &json!({ "handles": unbound, "associative": false })).unwrap();
    as_file(s.doc().unwrap())
}

/// In the order they were made.
fn all_hatches(s: &Session) -> Vec<Hatch> {
    let mut hs: Vec<_> = s.doc().unwrap().model.iter().filter(|e| matches!(e.kind, EntityKind::Hatch(_))).map(|e| e.handle).collect();
    hs.sort();
    hs.iter().map(|h| hatch(s, &h.hex())).collect()
}

#[test]
fn opening_a_file_ties_its_unbound_hatches_in_one_undo_step() {
    let mut s = enforced();
    s.open_drawing(mixed(), "a.dxf", None);
    let before = model(&s);
    let was = all_hatches(&s);
    assert_eq!(was.iter().map(|h| h.associative).collect::<Vec<_>>(), [false, false, false, false, true]);
    assert!(!s.state().unwrap().is_dirty());
    let from = s.log.len();
    s.tie_opened_hatches();
    assert_eq!(said(&s, from), ["4 hatches tied to their boundaries; 1 boundary drawn."]);
    assert!(s.state().unwrap().is_dirty());
    let now = all_hatches(&s);
    assert_eq!(now[4], was[4], "one already bound is untouched");
    let d = s.doc().unwrap();
    assert_eq!(d.model.len(), before.len() + 1);
    let kinds = now.iter().map(|h| {
        assert!(h.associative && h.loops.len() == 1 && h.loops[0].sources.len() == 1);
        d.entity(h.loops[0].sources[0]).unwrap()
    });
    let kinds: Vec<_> = kinds.collect();
    assert!(matches!(kinds[0].kind, EntityKind::LwPolyline(_)) && matches!(kinds[1].kind, EntityKind::Circle(_)));
    assert!(matches!(kinds[2].kind, EntityKind::Ellipse(_)));
    let drawn = d.model.last().unwrap();
    assert!(kinds[3].handle == drawn.handle && drawn.common.layer == "Fill" && matches!(&drawn.kind, EntityKind::LwPolyline(p) if p.closed));
    assert_eq!(s.state().unwrap().undo.last().unwrap().label, "Tie hatches");

    // The links hold: a hatch follows its outline, and once more has nothing to do.
    let rect = now[0].loops[0].sources[0].hex();
    s.execute("move", &json!({ "handles": [rect], "delta": [0, 10] })).unwrap();
    assert!(close(bounds(&all_hatches(&s)[0]).min.y, 10.0));
    s.execute("u", &json!({})).unwrap();
    let from = s.log.len();
    s.tie_opened_hatches();
    assert!(said(&s, from).is_empty());
    s.execute("u", &json!({})).unwrap();
    assert_eq!(model(&s), before);
    assert!(!s.state().unwrap().is_dirty(), "back to the file as read");
}

#[test]
fn opening_with_enforcement_off_changes_nothing() {
    let mut s = Session::new();
    s.open_drawing(mixed(), "a.dxf", None);
    let (before, from) = (model(&s), s.log.len());
    s.tie_opened_hatches();
    assert_eq!(model(&s), before);
    assert!(!s.state().unwrap().is_dirty() && s.state().unwrap().undo.is_empty() && s.log.len() == from);
}

/// A program's own OPEN is not the interface's: nothing is tied by opening alone.
#[test]
fn opening_alone_ties_nothing() {
    let mut s = enforced();
    s.open_drawing(mixed(), "a.dxf", None);
    assert!(!s.state().unwrap().is_dirty() && !all_hatches(&s)[0].associative);
}

#[test]
fn turning_enforcement_on_ties_the_open_drawings_once_no_command_runs() {
    for typed in [false, true] {
        let mut s = Session::new();
        s.open_drawing(mixed(), "a.dxf", None);
        s.open_drawing(mixed(), "b.dxf", None);
        let (active, from) = (s.active, s.log.len());
        if typed {
            // Typed inside LINE: it waits for the end of LINE.
            s.start("line").unwrap();
            s.cmdline("0,50").unwrap();
            s.cmdline("'setvar").unwrap();
            s.cmdline("HATCHENFORCE").unwrap();
            s.cmdline("1").unwrap();
            assert!(s.settings.hatch_enforce && !all_hatches(&s)[0].associative);
            s.cmdline("5,50").unwrap();
            s.cmdline("").unwrap();
        } else {
            s.execute("options", &json!({ "HATCHENFORCE": 1 })).unwrap();
        }
        assert_eq!(s.active, active);
        let line = "4 hatches tied to their boundaries; 1 boundary drawn.";
        assert_eq!(
            said(&s, from).iter().filter(|l| l.contains("tied")).cloned().collect::<Vec<_>>(),
            [format!("a.dxf: {line}"), format!("b.dxf: {line}")]
        );
        for st in s.docs.iter().filter(|st| st.title.ends_with(".dxf")) {
            assert_eq!(st.undo.last().unwrap().label, "Tie hatches");
            assert_eq!(st.undo.len(), if typed && st.title == "b.dxf" { 2 } else { 1 });
        }
        // Set again while on: nothing more.
        let from = s.log.len();
        s.execute("setvar", &json!({ "name": "HATCHENFORCE", "value": 1 })).unwrap();
        assert!(said(&s, from).iter().all(|l| !l.contains("tied")));
    }
}

#[test]
fn a_lisp_routine_that_turns_enforcement_on_ties_nothing() {
    let mut s = Session::new();
    s.open_drawing(mixed(), "a.dxf", None);
    s.cmdline("(setvar \"HATCHENFORCE\" 1)").unwrap();
    s.cmdline("(command \"SETVAR\" \"HATCHENFORCE\" 0 \"SETVAR\" \"HATCHENFORCE\" 1)").unwrap();
    assert!(s.settings.hatch_enforce && !all_hatches(&s)[0].associative);
}

#[test]
fn hatches_in_a_layout_are_tied_there_and_those_in_blocks_are_left() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [4, 2] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r] })).unwrap());
    s.execute("hatchedit", &json!({ "handles": [h.clone()], "associative": false })).unwrap();
    s.execute("erase", &json!({ "handles": [r] })).unwrap();
    let kind = s.doc().unwrap().entity(Handle::parse_hex(&h).unwrap()).unwrap().kind.clone();
    let name = s.doc().unwrap().layouts[0].name.clone();
    let mut d = (*s.state().unwrap().doc).clone();
    let paper = cadcraft_engine::doc::Space::Paper(name);
    d.add(&paper, Default::default(), kind.clone()).unwrap();
    s.open_drawing(d, "a.dxf", None);
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [h] })).unwrap();
    let block = |s: &Session| s.doc().unwrap().blocks["B"].entities.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    let was = block(&s);
    assert_eq!(s.execute("hatchtie", &json!({})).unwrap()["drawn"], json!(1));
    assert_eq!(block(&s), was);
    let there: Vec<_> = s.doc().unwrap().space(&paper).unwrap().iter().cloned().collect();
    let hx = there.iter().find_map(|e| if let EntityKind::Hatch(h) = &e.kind { Some(h.clone()) } else { None }).unwrap();
    assert!(hx.associative && there.iter().any(|e| [e.handle] == hx.loops[0].sources[..]));
}

/// 5,000 unbound hatches, half of them over a polyline, among 100,000 other objects. Run it in release:
/// `cargo test --release -p cadcraft-engine --test it -- --ignored --nocapture ties_five_thousand`.
#[test]
#[ignore = "a measurement, for a release build"]
fn ties_five_thousand_hatches_in_a_large_file() {
    use cadcraft_engine::doc::{Common, Space};
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [0, 0], "p2": [1, 1] })).unwrap());
    let h = handle(&s.execute("hatch", &json!({ "handles": [r.clone()] })).unwrap());
    let kind = |h: &str| s.doc().unwrap().entity(Handle::parse_hex(h).unwrap()).unwrap().kind.clone();
    let (rect, fill) = (kind(&r), kind(&h));
    let mut d = cadcraft_engine::doc::Drawing::new_imperial();
    let put = |d: &mut cadcraft_engine::doc::Drawing, k: &EntityKind, i: usize| {
        let at = Vec2::new((i % 320) as f64 * 3.0, (i / 320) as f64 * 3.0);
        let mut k = k.clone();
        match &mut k {
            EntityKind::LwPolyline(p) => p.vertices.iter_mut().for_each(|v| v.p += at),
            EntityKind::Hatch(h) => {
                h.associative = false;
                h.loops.iter_mut().for_each(|l| {
                    l.sources.clear();
                    l.vertices.iter_mut().for_each(|v| v.p += at);
                });
            }
            _ => {}
        }
        d.add(&Space::Model, Common::default(), k).unwrap();
    };
    (0..100_000).for_each(|i| put(&mut d, &rect, i));
    (97_500..102_500).for_each(|i| put(&mut d, &fill, i));
    let mut s = Session::new();
    s.settings.hatch_enforce = true;
    s.open_drawing(d, "big.dxf", None);
    let t = std::time::Instant::now();
    s.tie_opened_hatches();
    let took = t.elapsed();
    println!("tied in {:.3} s: {}", took.as_secs_f64(), s.log.last().unwrap());
    assert_eq!(s.log.last().unwrap(), "5000 hatches tied to their boundaries; 2500 boundaries drawn.");
    assert!(took.as_secs_f64() < 2.0);
}

/// An import brings its hatches in tied, as part of the import's own step (LAMB T564's rule for new
/// hatches, which also finds the loose lines that came with them).
#[test]
fn importing_a_file_ties_its_unbound_hatches() {
    use cadcraft_engine::cmd::file::{IoHooks, base64_encode, set_io};
    set_io(IoHooks {
        read: |bytes, name| cadcraft_io::read(bytes, name).map_err(|e| e.to_string()),
        write: |drawing, name| cadcraft_io::write(drawing, name).map_err(|e| e.to_string()),
        plot: None,
    });
    let file = mixed();
    let mut s = enforced();
    s.execute("import", &json!({ "data": base64_encode(cadcraft_io::write_dxf(&file).as_bytes()), "name": "a.dxf" })).unwrap();
    assert_eq!(s.doc().unwrap().model.len(), file.model.len(), "nothing had to be drawn");
    let hs = all_hatches(&s);
    assert!(hs.len() == 5 && hs.iter().all(|h| h.associative && h.loops.iter().all(|l| !l.sources.is_empty())));
    s.execute("u", &json!({})).unwrap();
    assert!(model(&s).is_empty());
}

/// #4635: the hatch on a copied layout is filled from the boundary on the copy, not from the one
/// it was copied with.
#[test]
fn a_hatch_on_a_copied_layout_follows_the_boundary_there() {
    let mut s = Session::new();
    s.execute("layout.set", &json!({ "name": "Layout1" })).unwrap();
    let outer = handle(&s.execute("rectang", &json!({ "p1": [20, 20], "p2": [60, 40] })).unwrap());
    s.execute("circle", &json!({ "center": [30, 30], "radius": 5 })).unwrap();
    let h = handle(&s.execute("hatch", &json!({ "points": [[50, 30]] })).unwrap());
    let original = hatch(&s, &h);
    assert_eq!(original.loops.len(), 2, "an outline and an island");
    s.execute("layout.copy", &json!({ "from": "Layout1", "to": "Copy" })).unwrap();
    let find = |s: &Session, want: fn(&EntityKind) -> bool| {
        let d = s.doc().unwrap();
        d.layout("Copy").unwrap().entities.iter().find(|e| want(&e.kind)).unwrap().handle.hex()
    };
    let copy = find(&s, |k| matches!(k, EntityKind::Hatch(_)));
    let copied_outer = find(&s, |k| matches!(k, EntityKind::LwPolyline(_)));

    // The source layout's boundary moves its own hatch and leaves the copy's alone.
    s.execute("move", &json!({ "handles": [outer], "delta": [0, 5] })).unwrap();
    assert!(close(bounds(&hatch(&s, &h)).min.y, 25.0));
    let on_copy = hatch(&s, &copy);
    assert!(on_copy.associative);
    assert_eq!(bounds(&on_copy), bounds(&original), "the copy stays with its own boundary");

    // The copy's hatch follows the copied boundary, also without the source layout.
    s.execute("layout.delete", &json!({ "name": "Layout1" })).unwrap();
    s.execute("layout.set", &json!({ "name": "Copy" })).unwrap();
    s.execute("move", &json!({ "handles": [copied_outer], "delta": [0, -5] })).unwrap();
    let on_copy = hatch(&s, &copy);
    assert!(on_copy.associative);
    assert!(close(bounds(&on_copy).min.y, 15.0), "{:?}", bounds(&on_copy));
    assert_eq!(on_copy.loops.len(), 2, "the island is still there");
}

/// A hatch read from a file can have an MTEXT as an island. Filled again, it goes around the box of
/// the text in the drawing, not around the tighter outline a click picks the text by.
#[test]
fn a_hatch_around_an_mtext_keeps_to_the_box_of_the_text() {
    let mut s = Session::new();
    let r = handle(&s.execute("rectang", &json!({ "p1": [-10, -10], "p2": [30, 10] })).unwrap());
    s.execute("mtext", &json!({ "at": [0, 0], "text": "SECTION A-A", "height": 1, "width": 10 })).unwrap();
    let text = s.doc().unwrap().model.last().unwrap().handle;
    let h = handle(&s.execute("hatch", &json!({ "handles": [r] })).unwrap());
    let island = [[-1.0, -3.0], [11.0, -3.0], [11.0, 1.0], [-1.0, 1.0]].map(|[x, y]| PolyVertex::new(Vec2::new(x, y)));
    s.doc_mut()
        .unwrap()
        .modify_entity(Handle::parse_hex(&h).unwrap(), |e| {
            let EntityKind::Hatch(x) = &mut e.kind else { panic!() };
            x.loops.push(HatchLoop { vertices: island.to_vec(), outer: false, boundary_flags: None, sources: vec![text] });
        })
        .unwrap();
    s.execute("move", &json!({ "handles": [text.hex()], "delta": [3, 0] })).unwrap();
    let hh = hatch(&s, &h);
    assert!(hh.associative && hh.loops.len() == 2, "{hh:?}");
    let around = Bounds2::from_points(outline(&hh.loops[1]));
    let d = s.doc().unwrap();
    let text_box = cadcraft_engine::doc::entity_bounds(d, d.entity(text).unwrap(), 0);
    assert!(around.min.dist(text_box.min) < 1e-6 && around.max.dist(text_box.max) < 1e-6, "{around:?}, the text {text_box:?}");
}

/// A hatch lies at the height of its boundary, picked or selected, associative or not; between
/// objects at different heights it lies on the ground.
#[test]
fn a_hatch_lies_at_the_height_of_its_boundary() {
    let at = |z: f64, p: Value| {
        let mut s = Session::new();
        let outer = handle(&s.execute("pline", &json!({"points": [[0, 0], [10, 0], [10, 10], [0, 10]], "closed": true})).unwrap());
        let island = handle(&s.execute("circle", &json!({"center": [5, 5], "radius": 2})).unwrap());
        s.execute("change", &json!({"handles": [outer], "elevation": 9})).unwrap();
        s.execute("change", &json!({"handles": [island], "elevation": z})).unwrap();
        let mut p = p;
        if p.get("points").is_none() {
            p["handles"] = json!([outer, island]);
        }
        let h = s.execute("hatch", &p).unwrap();
        hatch(&s, h["handles"][0].as_str().unwrap()).elevation
    };
    for p in [json!({}), json!({"points": [[1, 1]]}), json!({"associative": false})] {
        assert_eq!(at(9.0, p.clone()), 9.0, "{p}");
        assert_eq!(at(4.0, p.clone()), 0.0, "{p}: boundaries at two heights");
    }
}

/// With HPSEPARATE each hatch of the preview lies at the height of its own boundary, as the
/// hatches made from it do.
#[test]
fn separate_hatches_show_at_their_own_heights_before_they_are_made() {
    let mut s = Session::new();
    for (x, z) in [(0, 9), (20, 4)] {
        let c = handle(&s.execute("circle", &json!({"center": [x, 0], "radius": 5})).unwrap());
        s.execute("change", &json!({"handles": [c], "elevation": z})).unwrap();
    }
    s.execute("setvar", &json!({"name": "HPSEPARATE", "value": 1})).unwrap();
    s.start("hatch").unwrap();
    for x in [0.0, 20.0] {
        s.input(cadcraft_engine::Input::Point(Vec2::new(x, 0.0))).unwrap();
    }
    let heights = |kinds: Vec<EntityKind>| -> Vec<f64> {
        kinds.iter().filter_map(|k| if let EntityKind::Hatch(h) = k { Some(h.elevation) } else { None }).collect()
    };
    assert_eq!(heights(s.preview(Vec2::ZERO).into_iter().map(|e| e.kind).collect()), [9.0, 4.0], "shown");
    s.input(cadcraft_engine::Input::Enter).unwrap();
    let mut made = heights(s.doc().unwrap().model.iter().map(|e| e.kind.clone()).collect());
    made.sort_by(f64::total_cmp);
    assert_eq!(made, [4.0, 9.0], "made");
}
