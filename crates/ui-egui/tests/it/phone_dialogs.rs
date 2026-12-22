//! LAMB (fork, T750): the dialogs people type into, and Drawing Recovery, fit a phone's screen
//! beside its on-screen keyboard, and keep their size everywhere else.

use cadcraft_engine::Session;
use cadcraft_engine::autosave::Recoverable;
use cadcraft_ui_egui::{CadApp, Services};
use egui::accesskit::Role;
use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

const PORTRAIT: Vec2 = Vec2::new(360.0, 640.0);
/// Held sideways with the keyboard open.
const SHORT: Vec2 = Vec2::new(640.0, 200.0);

type App = Harness<'static, CadApp>;

fn harness(size: Vec2, phone: bool) -> App {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.set_phone_default(phone);
    let circle = app.run("circle", json!({"center": [0, 0], "radius": 1})).unwrap();
    app.run("block", json!({"name": "Door", "base": [0, 0], "handles": [circle["handle"]], "keep": "convert"})).unwrap();
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(size).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);
    h
}

/// Open the dialog and give its area.
fn open(h: &mut App, dialog: &str) -> Id {
    let app = h.state_mut();
    let id = match dialog {
        "find" => {
            app.ui.dialog = Some("find".into());
            "Find and Replace"
        }
        "rename" => {
            app.cmdline("RENAME");
            "rename_objects"
        }
        "textedit" => {
            let text = app.run("text", json!({"at": [0, 0], "text": "A note", "height": 1})).unwrap();
            app.ui.dialog = Some(format!("textedit:{}", text["handle"].as_str().unwrap()));
            "Edit Text"
        }
        _ => {
            for i in 0..12 {
                let drawing = format!("A house with a rather long drawing name {i}.dxf");
                app.recovery.items.push(Recoverable { path: format!("missing{i}.sv$"), drawing, modified: 0, bytes: 2048 });
            }
            "cc_drawing_recovery"
        }
    };
    h.run_steps(8);
    Id::unique(id)
}

fn area(h: &App, id: Id) -> Rect {
    h.ctx.memory(|m| m.area_rect(id)).unwrap()
}

fn click(h: &mut App, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(3);
}

/// Where `label`'s button in `within` is.
fn button(h: &App, within: Rect, label: &str) -> Rect {
    h.query_all_by_role_and_label(Role::Button, label).map(|n| n.rect()).filter(|r| within.x_range().contains(r.center().x)).next_back().unwrap()
}

/// Scroll the window at `at` to its end.
fn scroll_down(h: &mut App, at: Pos2) {
    h.event(Event::PointerMoved(at));
    for _ in 0..10 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(0.0, -100.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(20);
}

#[test]
fn dialogs_fit_the_phone_and_their_last_button_is_reached() {
    for size in [PORTRAIT, SHORT] {
        for (dialog, last) in [("find", "Replace All"), ("rename", "Close"), ("textedit", "OK"), ("recovery", "Later")] {
            let mut h = harness(size, true);
            let id = open(&mut h, dialog);
            let content = h.ctx.content_rect();
            let r = area(&h, id);
            assert!(content.shrink(7.0).contains_rect(r), "{dialog} at {size:?}: {r:?}");
            // Later is there without scrolling.
            if dialog != "recovery" {
                scroll_down(&mut h, r.left_center() + vec2(5.0, 10.0));
            }
            let r = area(&h, id);
            assert!(content.shrink(7.0).contains_rect(r), "{dialog} at {size:?}, scrolled: {r:?}");
            let b = button(&h, r, last);
            assert!(r.contains_rect(b), "{last} of {dialog} at {size:?}: {b:?} in {r:?}");
            if dialog != "find" {
                click(&mut h, b.center());
                assert!(h.state().ui.dialog.is_none() && h.state().recovery.items.is_empty(), "{last} closes {dialog} at {size:?}");
            }
        }
    }
}

#[test]
fn dialogs_keep_their_size_off_the_phone_layout() {
    for (size, sizes) in [
        (PORTRAIT, [(350.0, 359.0), (340.0, 392.0), (350.0, 120.0), (566.8, 470.0)]),
        (SHORT, [(480.0, 280.0), (340.0, 392.0), (440.0, 120.0), (566.8, 470.0)]),
        (vec2(1000.0, 760.0), [(480.0, 359.0), (340.0, 392.0), (440.0, 120.0), (566.8, 470.0)]),
    ] {
        for (dialog, (width, height)) in ["find", "rename", "textedit", "recovery"].into_iter().zip(sizes) {
            let mut h = harness(size, false);
            let id = open(&mut h, dialog);
            let r = area(&h, id);
            assert!((r.size() - vec2(width, height)).abs().max_elem() < 1.0, "{dialog} at {size:?}: {r:?}");
        }
    }
}

#[test]
fn a_name_typed_before_a_selection_is_kept_until_one_is_made() {
    for phone in [false, true] {
        let mut h = harness(vec2(1000.0, 760.0), phone);
        let id = open(&mut h, "rename");
        let r = area(&h, id);
        let name = |h: &App| {
            h.query_all_by_role(Role::TextInput)
                .filter(|n| r.contains(n.rect().center()))
                .next_back()
                .map(|n| (n.rect(), n.value().unwrap_or_default()))
                .unwrap()
        };
        let at = name(&h).0.center();
        click(&mut h, at);
        h.event(Event::Text("Gate".into()));
        h.run_steps(3);
        assert_eq!(name(&h).1, "Gate", "phone {phone}");
        let door = h.query_all_by_label("Door").map(|n| n.rect().center()).find(|p| r.contains(*p)).unwrap();
        click(&mut h, door);
        assert_eq!(name(&h).1, "Door", "phone {phone}");
    }
}

#[test]
fn the_focused_text_box_stays_in_view_as_the_keyboard_opens() {
    let mut h = harness(PORTRAIT, true);
    let id = open(&mut h, "rename");
    let field =
        |h: &App, r: Rect| h.query_all_by_role(Role::TextInput).map(|n| n.rect()).filter(|b| r.x_range().contains(b.center().x)).next_back().unwrap();
    let before = area(&h, id);
    let at = field(&h, before).center();
    click(&mut h, at);
    assert!(h.ctx.text_edit_focused());
    h.set_size(vec2(360.0, 220.0));
    h.run_steps(20);
    let r = area(&h, id);
    assert!(r.height() < before.height() && h.ctx.content_rect().contains_rect(r), "{r:?}");
    let f = field(&h, r);
    assert!(r.contains_rect(f), "{f:?} in {r:?}");
    // The window gets its room back with the keyboard gone.
    h.set_size(PORTRAIT);
    h.run_steps(20);
    assert!((area(&h, id).height() - before.height()).abs() < 1.0, "{:?} was {before:?}", area(&h, id));
}
