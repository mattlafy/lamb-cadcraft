//! Objects on locked layers under the two-state layer rule (LAMB T777): seen and snapped to, but
//! selected only at the prompts that take them. A test binary of its own, its tests one at a time:
//! the rule is a process-wide switch.

use std::sync::{Mutex, MutexGuard, PoisonError};

use cadcraft_doc::{EntityKind, Handle, Space};
use cadcraft_engine::snap::{mode, osnap};
use cadcraft_engine::{Input, Session, layer_rule};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The rule as the test wants it, and off again after it.
struct Rule(#[allow(dead_code)] MutexGuard<'static, ()>);

fn rule(on: bool) -> Rule {
    let held = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    layer_rule::set_two_state(on);
    Rule(held)
}

impl Drop for Rule {
    fn drop(&mut self) {
        layer_rule::set_two_state(false);
    }
}

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> Handle {
    run(s, "line", json!({ "points": [a, b] }));
    s.doc().unwrap().model.iter_rev().next().unwrap().handle
}

/// A horizontal line on layer 0 and, drawn later and so on top, a vertical one across its middle
/// on the locked layer L. Returns (session, unlocked, locked).
fn crossing() -> (Session, Handle, Handle) {
    let mut s = Session::new();
    let free = line(&mut s, [0.0, 0.0], [100.0, 0.0]);
    run(&mut s, "layer.new", json!({ "name": "L", "current": true }));
    let locked = line(&mut s, [50.0, -50.0], [50.0, 50.0]);
    run(&mut s, "layer.current", json!({ "name": "0" }));
    run(&mut s, "layer.set", json!({ "name": "L", "locked": true }));
    run(&mut s, "zoom", json!({ "mode": "extents" }));
    s.set_selection(vec![]);
    (s, free, locked)
}

/// What a "Select objects" prompt (MOVE's) takes from `inputs`.
fn at_prompt(s: &mut Session, inputs: Vec<Input>) -> Vec<Handle> {
    s.set_selection(vec![]);
    s.start("move").unwrap();
    for i in inputs {
        s.input(i).unwrap();
    }
    let got = s.selection();
    s.cancel();
    s.set_selection(vec![]);
    got
}

fn word(t: &str) -> Input {
    Input::Text(t.into())
}

fn pt(x: f64, y: f64) -> Input {
    Input::Point(v(x, y))
}

/// Every way of selecting, by name, with what it took.
fn every_way(s: &mut Session, free: Handle, locked: Handle) -> Vec<(&'static str, Vec<Handle>)> {
    let mut out = Vec::new();
    let around = || vec![pt(-10.0, -60.0), pt(110.0, 60.0)];
    let typed = |w: &str, pts: Vec<Input>| [vec![word(w)], pts].concat();
    out.push(("window", at_prompt(s, typed("w", around()))));
    out.push(("crossing", at_prompt(s, typed("c", around()))));
    out.push(("implied window", at_prompt(s, around())));
    out.push(("fence", at_prompt(s, typed("f", vec![pt(40.0, -10.0), pt(40.0, 10.0), pt(60.0, 10.0), Input::Enter]))));
    let poly = || vec![pt(-10.0, -60.0), pt(110.0, -60.0), pt(110.0, 60.0), pt(-10.0, 60.0), Input::Enter];
    out.push(("window polygon", at_prompt(s, typed("wp", poly()))));
    out.push(("crossing polygon", at_prompt(s, typed("cp", poly()))));
    out.push(("ALL", at_prompt(s, vec![word("all")])));
    s.remember_selection(&[free, locked]);
    out.push(("Previous", at_prompt(s, vec![word("p")])));
    run(s, "qselect", json!({ "type": "LINE" }));
    out.push(("QSELECT", s.selection()));
    run(s, "selectsimilar", json!({ "handles": [free.hex()], "mode": 0 }));
    out.push(("SELECTSIMILAR", s.selection()));
    s.set_selection(vec![]);
    s.idle_click(v(-10.0, -60.0), false).unwrap();
    s.idle_click(v(110.0, 60.0), false).unwrap();
    out.push(("idle window", s.selection()));
    s.set_selection(vec![]);
    out.push(("cycling", s.pick_candidates(v(50.0, 0.0))));
    out
}

#[test]
fn no_way_of_selecting_takes_a_locked_object() {
    let _r = rule(true);
    let (mut s, free, locked) = crossing();
    for (way, got) in every_way(&mut s, free, locked) {
        assert_eq!(got, [free], "{way}");
    }
    // Last is the last object that can be taken, as with a frozen layer.
    assert_eq!(at_prompt(&mut s, vec![word("l")]), [free]);
    // A click where they cross takes the one below; the pointer highlights the same.
    assert_eq!(at_prompt(&mut s, vec![pt(50.0, 0.0)]), [free]);
    assert_eq!(s.pick_under(v(50.0, 0.0), 1.0), Some(free));
    s.idle_click(v(50.0, 0.0), false).unwrap();
    assert_eq!(s.selection(), [free]);
    s.set_selection(vec![]);
    // On the locked line alone a click is one in empty space: it starts a window.
    assert_eq!(s.pick_under(v(50.0, 30.0), 1.0), None);
    s.idle_click(v(50.0, 30.0), false).unwrap();
    assert!(s.selection().is_empty() && s.pending_window.is_some());
    s.cancel();
    // A group brings its members that can be taken.
    run(&mut s, "group", json!({ "name": "G", "handles": [free.hex(), locked.hex()] }));
    s.set_selection(vec![]);
    s.idle_click(v(20.0, 0.0), false).unwrap();
    assert_eq!(s.selection(), [free], "group");
    assert_eq!(at_prompt(&mut s, vec![word("g"), word("G")]), [free], "typed group");
}

#[test]
fn both_snap() {
    let _r = rule(true);
    let (s, _, _) = crossing();
    let end = |x, y| osnap(s.doc().unwrap(), &Space::Model, v(x, y), 2.0, mode::END, None, false).map(|h| h.point);
    assert_eq!(end(99.0, 0.5), Some(v(100.0, 0.0)));
    assert_eq!(end(50.5, 49.0), Some(v(50.0, 50.0)));
}

#[test]
fn without_the_rule_both_are_selected() {
    let _r = rule(false);
    let (mut s, free, locked) = crossing();
    for (way, mut got) in every_way(&mut s, free, locked) {
        got.sort_unstable();
        assert_eq!(got, [free, locked], "{way}");
    }
    assert_eq!(at_prompt(&mut s, vec![word("l")]), [locked]);
    s.set_selection(vec![locked]);
    run(&mut s, "layer.set", json!({ "name": "L", "locked": false }));
    run(&mut s, "layer.set", json!({ "name": "L", "locked": true }));
    assert_eq!(s.selection(), [locked]);
}

#[test]
fn a_block_with_locked_contents_stays_selectable() {
    let _r = rule(true);
    let (mut s, free, locked) = crossing();
    run(&mut s, "layer.set", json!({ "name": "L", "locked": false }));
    run(&mut s, "block", json!({ "name": "B", "base": [0, 0], "handles": [free.hex(), locked.hex()], "mode": "delete" }));
    let on_model = |s: &Session| s.doc().unwrap().model.iter().map(|e| e.handle).collect::<Vec<_>>();
    if on_model(&s).is_empty() {
        run(&mut s, "insert", json!({ "name": "B", "at": [0, 0] }));
    }
    let all = on_model(&s);
    run(&mut s, "layer.set", json!({ "name": "L", "locked": true }));
    let hit = s.pick_under(v(50.0, 30.0), 1.0).expect("the block, picked by its part on the locked layer");
    assert!(all.contains(&hit) && matches!(s.doc().unwrap().entity(hit).unwrap().kind, EntityKind::Insert(_)));
}

#[test]
fn locking_a_layer_deselects_its_objects_for_good() {
    let _r = rule(true);
    let (mut s, free, locked) = crossing();
    run(&mut s, "layer.set", json!({ "name": "L", "locked": false }));
    s.idle_click(v(50.0, 30.0), false).unwrap();
    s.idle_click(v(20.0, 0.0), false).unwrap();
    assert_eq!(s.selection(), [locked, free]);
    run(&mut s, "layer.set", json!({ "name": "L", "locked": true }));
    assert_eq!(s.selection(), [free]);
    run(&mut s, "layer.set", json!({ "name": "L", "locked": false }));
    assert_eq!(s.selection(), [free]);
}

/// The x extent of a line now.
fn xs(s: &Session, h: Handle) -> Option<(f64, f64)> {
    match &s.doc().unwrap().entity(h)?.kind {
        EntityKind::Line(l) => Some((l.a.x.min(l.b.x), l.a.x.max(l.b.x))),
        _ => None,
    }
}

fn set_trim_mode(s: &mut Session, mode: &str) {
    s.start("trim").unwrap();
    if s.prompt_text().contains("Select objects") {
        s.input(Input::Enter).unwrap();
    }
    s.input(Input::Keyword("mOde".into())).unwrap();
    s.input(Input::Keyword(mode.into())).unwrap();
    s.cancel();
}

#[test]
fn trim_cuts_at_a_locked_edge_and_leaves_the_edge_alone() {
    let _r = rule(true);
    for quick in [true, false] {
        let (mut s, free, locked) = crossing();
        set_trim_mode(&mut s, if quick { "Quick" } else { "Standard" });
        s.start("trim").unwrap();
        if !quick {
            assert_eq!(s.pick_under(v(50.0, 30.0), 1.0), Some(locked), "highlighted as an edge");
            s.input(pt(50.0, 30.0)).unwrap();
            assert_eq!(s.selection(), [locked], "picked as an edge");
            s.input(Input::Enter).unwrap();
        }
        assert_eq!(s.pick_under(v(50.0, 30.0), 1.0), None, "not as an object to trim");
        s.input(pt(80.0, 0.0)).unwrap();
        assert_eq!(xs(&s, free), Some((0.0, 50.0)), "quick {quick}");
        s.input(Input::Enter).unwrap();
        assert!(s.selection().is_empty());
        // The locked line itself, cut by the other: a click there trims nothing.
        run(&mut s, "undo", json!({}));
        s.start("trim").unwrap();
        if !quick {
            s.input(Input::Enter).unwrap();
        }
        s.input(pt(50.0, 30.0)).unwrap();
        s.cancel();
        let EntityKind::Line(l) = &s.doc().unwrap().entity(locked).unwrap().kind else { panic!("a line") };
        assert_eq!((l.a.y, l.b.y), (-50.0, 50.0), "quick {quick}");
    }
}

#[test]
fn extend_reaches_a_locked_boundary() {
    let _r = rule(true);
    let (mut s, _, locked) = crossing();
    set_trim_mode(&mut s, "Standard");
    let short = line(&mut s, [0.0, 20.0], [30.0, 20.0]);
    s.start("extend").unwrap();
    s.input(pt(50.0, 40.0)).unwrap();
    assert_eq!(s.selection(), [locked]);
    s.input(Input::Enter).unwrap();
    s.input(pt(29.0, 20.0)).unwrap();
    s.input(Input::Enter).unwrap();
    assert_eq!(xs(&s, short), Some((0.0, 50.0)));
}

#[test]
fn fillet_does_not_pick_a_locked_line() {
    let _r = rule(true);
    let (mut s, _, _) = crossing();
    s.start("fillet").unwrap();
    let first = s.prompt_text();
    s.input(pt(50.0, 30.0)).unwrap();
    assert_eq!(s.prompt_text(), first, "still asks for the first object");
    s.input(pt(20.0, 0.0)).unwrap();
    assert_ne!(s.prompt_text(), first, "the unlocked line is taken");
}

#[test]
fn the_layer_tools_take_a_locked_object() {
    let _r = rule(true);
    let layer = |s: &Session| s.doc().unwrap().layer("L").unwrap().clone();
    for id in ["layulk", "laymcur", "layoff", "layfrz"] {
        let (mut s, _, _) = crossing();
        s.start(id).unwrap();
        s.input(pt(50.0, 30.0)).unwrap();
        s.cancel();
        let l = layer(&s);
        let done = match id {
            "layulk" => !l.locked,
            "laymcur" => s.doc().unwrap().header.str("CLAYER", "").eq_ignore_ascii_case("L"),
            "layoff" => !l.on,
            _ => l.frozen,
        };
        assert!(done, "{id}");
        assert!(s.selection().is_empty(), "{id}");
    }
}

#[test]
fn reading_and_matching_take_a_locked_object_and_leave_it_unselected() {
    let _r = rule(true);
    let (mut s, free, locked) = crossing();
    s.start("list").unwrap();
    s.input(pt(50.0, 30.0)).unwrap();
    assert_eq!(s.selection(), [locked]);
    s.input(Input::Enter).unwrap();
    assert!(s.selection().is_empty());

    // The angle between the two lines, each picked alone.
    s.start("measuregeom").unwrap();
    s.input(Input::Keyword("Angle".into())).unwrap();
    s.input(pt(50.0, 30.0)).unwrap();
    assert!(s.prompt_text().contains("second line"), "{}", s.prompt_text());
    s.cancel();

    s.start("matchprop").unwrap();
    s.input(pt(50.0, 30.0)).unwrap();
    assert!(s.prompt_text().contains("destination"), "{}", s.prompt_text());
    // The source prompt takes a locked object; the destination prompt does not.
    assert_eq!(s.pick_under(v(50.0, 30.0), 1.0), None);
    s.input(pt(20.0, 0.0)).unwrap();
    s.input(Input::Enter).unwrap();
    assert_eq!(s.doc().unwrap().entity(free).unwrap().common.layer, "L");
    assert!(s.selection().is_empty(), "now on a locked layer itself");
}
