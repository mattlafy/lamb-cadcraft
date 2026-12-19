//! Every press on the canvas is one input, taken where and when the button goes down
//! (`canvas/press.rs`), with the snap showing there. What the pointer does while the button is held
//! only decides whether the press is also a drag: a selection window closed where the button comes
//! up, or (LAMB fork) a grip moved there.

use cadcraft_engine::Session;
use cadcraft_engine::doc::{Common, Drawing, EntityKind, Line, Space};
use cadcraft_engine::geom::Vec2;
use cadcraft_ui_egui::{CadApp, Services};
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2 as V, vec2};
use egui_kittest::Harness;
use serde_json::json;

fn harness() -> Harness<'static, CadApp> {
    let mut d = Drawing::new_imperial();
    d.add(&Space::Model, Common::default(), EntityKind::Line(Line { a: Vec2::new(60.0, 40.0).to3(0.0), b: Vec2::new(62.0, 42.0).to3(0.0) })).unwrap();
    let mut session = Session::empty();
    session.open_drawing(d, "Selection window clicks", None);
    session.execute("view.set", &json!({"center":[50,50],"height":100})).unwrap();
    session.settings.osmode = 0;
    session.settings.snapmode = false;
    session.settings.orthomode = false;
    let mut app = CadApp::new(session, Services::default());
    app.canvas.zoom_pending = false;
    let mut h = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(vec2(1600.0, 1000.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(ui.ctx());
                app.ui(ui);
            },
            app,
        );
    h.run_steps(5);
    h
}

fn screen(h: &Harness<'_, CadApp>, p: Vec2) -> Pos2 {
    h.state().canvas.xf.unwrap().to_screen(p)
}

fn world(h: &Harness<'_, CadApp>, p: Pos2) -> Vec2 {
    h.state().canvas.xf.unwrap().to_world(p)
}

fn button(h: &mut Harness<'_, CadApp>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(pos));
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

/// Press at `at`, wander through `path` (offsets from `at`), release at the last offset.
fn click(h: &mut Harness<'_, CadApp>, at: Pos2, path: &[V]) {
    button(h, at, true);
    for d in path {
        h.event(Event::PointerMoved(at + *d));
        h.run_steps(1);
    }
    button(h, at + path.last().copied().unwrap_or(V::ZERO), false);
    h.run_steps(1);
}

/// Press at `from`, move to `to` and hold there long enough to be a drag, then release.
fn drag(h: &mut Harness<'_, CadApp>, from: Pos2, to: Pos2) {
    button(h, from, true);
    h.event(Event::PointerMoved(from + (to - from) * 0.5));
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(20);
    button(h, to, false);
    h.run_steps(1);
}

fn corner(h: &Harness<'_, CadApp>) -> Option<Vec2> {
    h.state().session.pending_window.as_ref().map(|w| w.corner)
}

#[test]
fn a_press_that_wanders_a_few_pixels_is_the_first_click_where_it_went_down() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    click(&mut h, p, &[vec2(1.0, 0.0), vec2(2.0, 1.0), vec2(3.0, 2.0)]);
    let c = corner(&h).expect("the first click opens a window");
    assert!(c.near(world(&h, p), 1e-6), "{c:?}");
    assert!(h.state().session.selection().is_empty());
}

#[test]
fn a_press_held_still_for_a_while_is_still_a_click() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    button(&mut h, p, true);
    h.run_steps(90);
    button(&mut h, p, false);
    h.run_steps(1);
    let c = corner(&h).expect("the first click opens a window");
    assert!(c.near(world(&h, p), 1e-6), "{c:?}");
}

#[test]
fn the_second_click_closes_the_window_where_it_went_down_however_it_moved() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    click(&mut h, p, &[]);
    assert!(corner(&h).is_some());
    let q = screen(&h, Vec2::new(64.0, 44.0));
    click(&mut h, q, &[vec2(5.0, -3.0), vec2(20.0, -10.0)]);
    assert!(corner(&h).is_none(), "the second click closes the window");
    assert_eq!(h.state().session.selection().len(), 1);
}

#[test]
fn a_real_drag_still_selects_with_a_window_from_press_to_release() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    let q = screen(&h, Vec2::new(66.0, 46.0));
    drag(&mut h, p, q);
    assert!(corner(&h).is_none(), "a drag opens and closes its window");
    assert_eq!(h.state().session.selection().len(), 1);
}

fn line_ends(h: &Harness<'_, CadApp>) -> Vec<(Vec2, Vec2)> {
    let st = h.state().session.state().unwrap();
    st.doc
        .space(&Space::Model)
        .unwrap()
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::Line(l) => Some((l.a.xy(), l.b.xy())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_point_click_that_wanders_a_few_pixels_places_the_point_where_it_went_down() {
    let mut h = harness();
    h.state_mut().start("line");
    h.run_steps(2);
    let a = screen(&h, Vec2::new(10.0, 10.0));
    click(&mut h, a, &[vec2(2.0, 1.0), vec2(4.0, -2.0)]);
    let b = screen(&h, Vec2::new(30.0, 20.0));
    // Held still long enough that egui would call it a drag.
    button(&mut h, b, true);
    h.run_steps(90);
    button(&mut h, b, false);
    h.run_steps(1);
    let got = line_ends(&h);
    assert_eq!(got.len(), 2, "{got:?}");
    let new = got[1];
    assert!(new.0.near(world(&h, a), 1e-6), "{new:?}");
    assert!(new.1.near(world(&h, b), 1e-6), "{new:?}");
}

#[test]
fn a_select_objects_prompt_uses_the_same_window_clicks() {
    let mut h = harness();
    h.state_mut().start("erase");
    h.run_steps(2);
    assert!(h.state().session.prompting());
    let p = screen(&h, Vec2::new(55.0, 35.0));
    click(&mut h, p, &[vec2(2.0, 2.0)]);
    let c = corner(&h).expect("the first click opens a window");
    assert!(c.near(world(&h, p), 1e-6), "{c:?}");
    let q = screen(&h, Vec2::new(64.0, 44.0));
    click(&mut h, q, &[vec2(15.0, -15.0)]);
    assert!(corner(&h).is_none(), "the second click closes the window");
}

#[test]
fn a_grip_dragged_is_picked_up_where_it_went_down_and_put_down_where_it_comes_up() {
    let mut h = harness();
    let mid = screen(&h, Vec2::new(61.0, 41.0));
    click(&mut h, mid, &[]);
    assert_eq!(h.state().session.selection().len(), 1);
    let end = screen(&h, Vec2::new(62.0, 42.0));
    let to = screen(&h, Vec2::new(70.0, 30.0));
    drag(&mut h, end, to);
    assert!(h.state().session.running.is_none(), "the grip is put down");
    let got = line_ends(&h);
    assert!(got[0].1.near(world(&h, to), 1e-6), "{got:?}");
}

#[test]
fn a_slow_little_drag_draws_a_little_window() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    button(&mut h, p, true);
    h.event(Event::PointerMoved(p + vec2(12.0, 9.0)));
    h.run_steps(40);
    button(&mut h, p + vec2(12.0, 9.0), false);
    h.run_steps(1);
    assert!(corner(&h).is_none(), "the slow drag opens and closes its own window");
    assert!(h.state().session.selection().is_empty());
}

#[test]
fn a_shift_press_on_a_grip_dragged_away_does_nothing() {
    let mut h = harness();
    let mid = screen(&h, Vec2::new(61.0, 41.0));
    click(&mut h, mid, &[]);
    assert_eq!(h.state().session.selection().len(), 1);
    let end = screen(&h, Vec2::new(62.0, 42.0));
    let to = screen(&h, Vec2::new(80.0, 20.0));
    let shift = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT };
    h.event(Event::PointerMoved(end));
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    h.event(shift(end, true));
    h.run_steps(1);
    h.event(Event::PointerMoved(to));
    h.run_steps(20);
    h.event(shift(to, false));
    h.run_steps(2);
    assert!(h.state().session.running.is_none(), "no grip edit");
    assert!(line_ends(&h)[0].1.near(Vec2::new(62.0, 42.0), 1e-9), "the line is untouched");
    assert!(corner(&h).is_none());
    assert_eq!(h.state().session.selection().len(), 1);
}

#[test]
fn a_fast_click_that_moves_is_a_click_where_it_went_down() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    click(&mut h, p, &[vec2(25.0, 10.0)]);
    let c = corner(&h).expect("the fast click opens a window");
    assert!(c.near(world(&h, p), 1e-6), "{c:?}");
}

#[test]
fn a_fast_point_click_that_moves_places_the_point_where_it_went_down() {
    let mut h = harness();
    h.state_mut().start("line");
    h.run_steps(2);
    let a = screen(&h, Vec2::new(10.0, 10.0));
    click(&mut h, a, &[]);
    let b = screen(&h, Vec2::new(30.0, 20.0));
    click(&mut h, b, &[vec2(-20.0, 15.0)]);
    let got = line_ends(&h);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[1].1.near(world(&h, b), 1e-6), "{got:?}");
}

#[test]
fn a_25_px_drag_held_past_the_drag_delay_is_a_window() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    button(&mut h, p, true);
    h.event(Event::PointerMoved(p + vec2(25.0, 10.0)));
    h.run_steps(30);
    button(&mut h, p + vec2(25.0, 10.0), false);
    h.run_steps(1);
    assert!(corner(&h).is_none(), "the drag opens and closes its own window");
}

#[test]
fn a_press_held_045_s_wandering_4_px_opens_the_window_where_it_went_down() {
    let mut h = harness();
    let p = screen(&h, Vec2::new(55.0, 35.0));
    button(&mut h, p, true);
    h.event(Event::PointerMoved(p + vec2(4.0, 0.0)));
    h.run_steps(27);
    button(&mut h, p + vec2(4.0, 0.0), false);
    h.run_steps(1);
    let c = corner(&h).expect("the click opens a window");
    assert!(c.near(world(&h, p), 1e-6), "{c:?}");
}

#[test]
fn a_fast_click_on_a_showing_snap_lands_on_the_snap_not_where_it_comes_up() {
    let mut h = harness();
    h.state_mut().session.settings.osmode = 1; // ENDpoint
    h.state_mut().start("line");
    h.run_steps(2);
    let a = screen(&h, Vec2::new(60.0, 40.0));
    h.event(Event::PointerMoved(a));
    h.run_steps(2);
    click(&mut h, a, &[vec2(30.0, 0.0)]);
    let b = screen(&h, Vec2::new(10.0, 10.0));
    click(&mut h, b, &[]);
    let got = line_ends(&h);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[1].0.near(Vec2::new(60.0, 40.0), 1e-9), "{got:?}");
}
