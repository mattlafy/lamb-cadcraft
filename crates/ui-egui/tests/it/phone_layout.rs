//! LAMB (fork, T736): the phone layout is an interface setting with a host default, on every host.

use cadcraft_engine::Session;
use cadcraft_geom::Vec2;
use cadcraft_ui_egui::{CadApp, Services};
use egui::{PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};

fn app() -> CadApp {
    CadApp::new(Session::new(), Services::default())
}

fn harness() -> Harness<'static, CadApp> {
    let mut harness =
        Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1000.0, 760.0)).build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app(),
        );
    harness.run_steps(5);
    harness
}

fn set_phone(harness: &mut Harness<'_, CadApp>, on: bool) {
    harness.state_mut().run("ui.toggle.phonelayout", json!({ "on": on })).unwrap();
    harness.run_steps(5);
}

fn center(harness: &Harness<'_, CadApp>) -> Vec2 {
    harness.state().session.state().unwrap().view().center
}

/// A primary drag across the drawing, one frame per event.
fn drag(harness: &mut Harness<'_, CadApp>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for event in [
        egui::Event::PointerMoved(from),
        button(from, true),
        egui::Event::PointerMoved(from.lerp(to, 0.5)),
        egui::Event::PointerMoved(to),
        button(to, false),
    ] {
        harness.event(event);
        harness.step();
    }
    harness.run_steps(2);
}

/// The phone row's Pan button: a toggle, unlike the tool bar's Pan.
fn pan_toggle<'h>(harness: &'h Harness<'_, CadApp>) -> Option<egui_kittest::Node<'h>> {
    harness.query_all_by_label("Pan").find(|node| node.accesskit_node().toggled().is_some())
}

fn has_row(harness: &Harness<'_, CadApp>) -> bool {
    pan_toggle(harness).is_some()
        && ["Tools", "Layers", "Properties", "Canvas"].iter().all(|label| harness.query_all_by_label(label).next().is_some())
}

#[test]
fn the_setting_shows_and_hides_the_phone_row() {
    let mut h = harness();
    assert!(!has_row(&h), "off by default");
    assert!(h.query_by_label("Canvas").is_none() && pan_toggle(&h).is_none());
    set_phone(&mut h, true);
    assert!(has_row(&h));
    set_phone(&mut h, false);
    assert!(!has_row(&h));
    assert!(h.query_by_label("Canvas").is_none() && pan_toggle(&h).is_none());
}

#[test]
fn pan_mode_drags_the_view_only_in_the_phone_layout() {
    let (from, to) = (pos2(450.0, 350.0), pos2(530.0, 410.0));
    let mut h = harness();
    set_phone(&mut h, true);
    let start = center(&h);
    drag(&mut h, from, to);
    assert_eq!(center(&h), start, "Pan Mode is off until its button is pressed");
    h.state_mut().run("cancel", json!({})).ok();
    h.state_mut().session.pending_window = None;

    pan_toggle(&h).unwrap().click();
    h.run_steps(3);
    drag(&mut h, from, to);
    let panned = center(&h);
    assert!(panned.x < start.x && panned.y > start.y, "the drawing follows the finger right and down: {start:?} -> {panned:?}");
    assert!(h.state().session.pending_window.is_none(), "a Pan Mode drag starts no selection window");

    set_phone(&mut h, false);
    let start = center(&h);
    drag(&mut h, from, to);
    assert_eq!(center(&h), start, "leaving the phone layout ends Pan Mode");
}

#[test]
fn the_choice_is_saved_and_beats_the_host_default() {
    for choice in [Some(true), Some(false), None] {
        let mut saved = app();
        saved.ui.phone_layout = choice;
        let json = saved.prefs_json();
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap().get("phoneLayout"), choice.map(Value::from).as_ref());
        for default in [false, true] {
            let mut restarted = app();
            restarted.set_phone_default(default);
            restarted.load_prefs(&json);
            assert_eq!(restarted.ui.phone_layout, choice);
            assert_eq!(restarted.phone_layout(), choice.unwrap_or(default));
        }
    }
    let mut a = app();
    a.load_prefs(r#"{"phoneLayout": "yes"}"#);
    assert_eq!(a.ui.phone_layout, None, "a malformed value is ignored");
}

#[test]
fn a_bare_toggle_flips_what_is_shown_and_resets_follow_the_host_again() {
    for (reset, params) in [("ui.resetpalettes", json!({})), ("options", json!({ "reset": true }))] {
        let mut a = app();
        a.set_phone_default(true);
        a.run("ui.toggle.phonelayout", json!({})).unwrap();
        assert_eq!(a.ui.phone_layout, Some(false));
        a.run(reset, params).unwrap();
        assert_eq!(a.ui.phone_layout, None, "{reset}");
        assert!(a.phone_layout());
    }
}
