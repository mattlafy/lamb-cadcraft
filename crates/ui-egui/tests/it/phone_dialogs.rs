//! LAMB (fork, T750): the dialogs people type into, and Drawing Recovery, fit a phone's screen
//! beside its on-screen keyboard, and keep their size everywhere else.

use cadcraft_engine::autosave::Recoverable;
use cadcraft_engine::doc::Handle;
use cadcraft_engine::geom::Vec2 as Point;
use cadcraft_engine::{ArrayLiveKind, Input, Session};
use cadcraft_ui_egui::{CadApp, Services, arraydlg, attedit, bedit};
use egui::accesskit::Role;
use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

const PORTRAIT: Vec2 = Vec2::new(360.0, 640.0);
/// Held sideways with the keyboard open.
const SHORT: Vec2 = Vec2::new(640.0, 200.0);

type App = Harness<'static, CadApp>;

/// Every dialog here, and its last button or other control; empty where [`last_control`] finds it.
const DIALOGS: [(&str, &str); 26] = [
    ("find", "Replace All"),
    ("rename", "Close"),
    ("textedit", "OK"),
    ("recovery", "Later"),
    // LAMB T762
    ("attedit", "Cancel"),
    ("attentry", "Cancel"),
    ("authoring", "Cancel"),
    ("bedit", "Cancel"),
    ("bedit_save", "Cancel"),
    ("wblock", "Cancel"),
    ("qselect", "Cancel"),
    ("quick_properties", "Close"),
    ("array", "Cancel"),
    // LAMB T783
    ("hatch", "Cancel"),
    ("pdfimport", "Cancel"),
    ("preview", "Close"),
    ("dsettings", "Ortho (F8)"),
    ("units", "Cancel"),
    ("commands", ""),
    ("language", ""),
    ("ptype", "Set Size in Absolute Units"),
    ("plot", "Cancel"),
    ("csettings", "Angle tolerance (degrees)"),
    ("battman", "Apply changes to existing references"),
    ("battman_empty", "Open a drawing first."),
    ("hatch_pattern", ""),
];

/// Dialogs whose last control does not close them.
const STAYS: [&str; 9] = ["find", "dsettings", "commands", "language", "ptype", "csettings", "battman", "battman_empty", "hatch_pattern"];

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

/// A circle in the drawing.
fn circle(app: &mut CadApp) -> Handle {
    let r = app.run("circle", json!({"center": [5, 5], "radius": 1})).unwrap();
    Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap()
}

/// A block "Tag" with eight attributes.
fn attribute_block(app: &mut CadApp) {
    let definitions: Vec<_> = (0..8)
        .map(|i| {
            let p = json!({"tag": format!("TAG{i}"), "prompt": format!("Attribute number {i}"), "default": format!("{i}"), "at": [0, i]});
            app.run("attdef", p).unwrap()["handle"].clone()
        })
        .collect();
    app.run("block", json!({"name": "Tag", "base": [0, 0], "handles": definitions, "keep": "delete"})).unwrap();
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
        "attedit" => {
            attribute_block(app);
            let r = app.run("insert", json!({"name": "Tag", "at": [100, 0]})).unwrap();
            assert!(attedit::open(app, Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap(), None));
            "Attribute Editor"
        }
        "attentry" => {
            attribute_block(app);
            app.run("setvar", json!({"name": "ATTDIA", "value": 1})).unwrap();
            app.start("insert");
            app.cmdline("Tag");
            for i in [Input::Point(Point::new(50.0, 0.0)), Input::Enter, Input::Enter, Input::Enter] {
                app.session.input(i).unwrap();
            }
            let entry = app.session.attribute_entry().expect("INSERT asks for its values");
            h.run_steps(8);
            return Id::unique(("Edit Attributes", entry.drawing, entry.command));
        }
        "authoring" => {
            app.ui.dialog = Some("authoring".into());
            "Open in Block Editor"
        }
        "bedit" => {
            app.bedit.name = "Door".into();
            app.ui.dialog = Some("bedit".into());
            "Edit Block Definition"
        }
        "bedit_save" => {
            app.run("bedit", json!({"name": "Door"})).unwrap();
            circle(app);
            app.bedit.name = "Gate".into();
            app.ui.dialog = Some("bedit".into());
            assert!(!bedit::confirm(app) && app.bedit.ask_save, "{:?}", app.bedit.error);
            "Edit Block Definition"
        }
        "wblock" => {
            app.ui.dialog = Some("wblock".into());
            "Write Block"
        }
        "qselect" => {
            app.ui.dialog = Some("qselect".into());
            "Quick Select"
        }
        "quick_properties" => {
            app.run("qpmode", json!({"on": true})).unwrap();
            let selection = vec![circle(app)];
            app.session.set_selection(selection.clone());
            let drawing = app.session.state().ok().map(|s| (s.uid, None::<String>));
            h.run_steps(8);
            return Id::unique(("quick_properties", &drawing, &selection));
        }
        "array" => {
            let c = circle(app);
            app.session.set_selection(vec![c]);
            arraydlg::open(app, ArrayLiveKind::Polar);
            "array_dialog"
        }
        "hatch" => {
            app.ui.dialog = Some("hatch".into());
            "hatch_dialog"
        }
        "pdfimport" => {
            app.services.pick_open = Some(Box::new(|| Some("A house with a rather long drawing name.pdf".into())));
            app.start("pdfimport");
            "cc_pdf_import"
        }
        "preview" => {
            app.ui.dialog = Some("preview".into());
            "Plot Preview"
        }
        "dsettings" => {
            app.ui.dialog = Some("dsettings".into());
            "Drafting Settings"
        }
        "units" => {
            app.ui.dialog = Some("units".into());
            "Drawing Units"
        }
        "commands" => {
            app.ui.dialog = Some("commands".into());
            "Command Reference"
        }
        "language" => {
            app.ui.dialog = Some("language".into());
            "interface_language"
        }
        "ptype" => {
            app.ui.dialog = Some("ptype".into());
            "Point Style"
        }
        "plot" => {
            app.ui.dialog = Some("plot".into());
            "Plot"
        }
        "csettings" => {
            app.ui.dialog = Some("csettings".into());
            "Constraint Settings"
        }
        "battman" => {
            attribute_block(app);
            app.ui.dialog = Some("battman".into());
            "Block Attribute Manager"
        }
        "battman_empty" => {
            app.run("close", json!({})).unwrap();
            assert!(app.session.doc().is_err());
            app.ui.dialog = Some("battman".into());
            "Block Attribute Manager"
        }
        "hatch_pattern" => {
            app.session.start("hatch").unwrap();
            "Hatch Pattern"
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
    // A window without an id of its own has its title's, which egui holds as an option.
    let titled = ["preview", "ptype", "plot", "csettings", "battman", "battman_empty"];
    if titled.contains(&dialog) { Id::unique(Some(id)) } else { Id::unique(id) }
}

/// Whether the dialog still waits for an answer.
fn is_open(app: &CadApp, dialog: &str) -> bool {
    match dialog {
        "textedit" => app.ui.dialog.is_some(),
        "attentry" => app.session.attribute_entry().is_some(),
        "bedit_save" => app.bedit.ask_save,
        "quick_properties" => app.session.settings.qpmode,
        "battman_empty" => app.ui.dialog.as_deref() == Some("battman"),
        "hatch_pattern" => app.session.current_prompt().is_some_and(|p| p.picker.is_some()),
        "recovery" => !app.recovery.items.is_empty(),
        _ => app.ui.dialog.as_deref() == Some(dialog),
    }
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

/// Where the control `label` in `within` is: a button if there is one.
fn button(h: &App, within: Rect, label: &str) -> Option<Rect> {
    [Role::Button, Role::CheckBox, Role::RadioButton, Role::Link, Role::TextInput, Role::Label]
        .into_iter()
        .find_map(|role| h.query_all_by_role_and_label(role, label).map(|n| n.rect()).rfind(|r| within.x_range().contains(r.center().x)))
}

/// Where `dialog`'s last control is: `last` as [`DIALOGS`] names it.
fn last_control(h: &App, within: Rect, dialog: &str, last: &str) -> Option<Rect> {
    match dialog {
        "language" => h.query_all_by_role(Role::ComboBox).map(|n| n.rect()).rfind(|r| within.contains_rect(*r)),
        "commands" => button(h, within, &cadcraft_engine::command_specs().last()?.id.to_ascii_uppercase()),
        "hatch_pattern" => button(h, within, &cadcraft_engine::pattern_choices().last()?.name),
        _ => button(h, within, last),
    }
}

/// A control of the dialog `id` that is wider than its window, which does not scroll sideways.
fn cut_off(h: &App, id: Id) -> Option<Rect> {
    let r = area(h, id).x_range().expand(1.0);
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    h.ctx
        .viewport(|v| v.prev_pass.widgets.get_layer(layer).map(|w| w.rect).find(|w| w.is_positive() && !(r.contains(w.min.x) && r.contains(w.max.x))))
}

/// Scroll the window at `at` to its end.
fn scroll_down(h: &mut App, at: Pos2) {
    h.event(Event::PointerMoved(at));
    for _ in 0..10 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(0.0, -5000.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(20);
}

/// What is wrong with `dialog` on a phone's screen of `size`: it leaves the screen, or `last` is
/// not reached by scrolling to the end or does not answer it.
fn misfit(size: Vec2, dialog: &str, last: &str) -> Option<String> {
    let mut h = harness(size, true);
    let id = open(&mut h, dialog);
    assert!(is_open(h.state(), dialog), "{dialog} opens");
    if dialog == "preview" {
        assert!(h.query_all_by_label_contains(" · ").next().is_some(), "the sheet is shown");
    }
    let room = h.ctx.content_rect().shrink(7.0);
    let Some(r) = h.ctx.memory(|m| m.area_rect(id)) else { return Some("not shown".into()) };
    if !room.contains_rect(r) {
        return Some(format!("{r:?}"));
    }
    // The save question's title bar is 3 points wider than its window, which is as narrow as its text.
    if dialog != "bedit_save"
        && let Some(w) = cut_off(&h, id)
    {
        return Some(format!("{w:?} is cut off by {r:?}"));
    }
    // Later is there without scrolling.
    if dialog != "recovery" {
        scroll_down(&mut h, r.left_center() + vec2(5.0, 10.0));
    }
    let r = area(&h, id);
    if !room.contains_rect(r) {
        return Some(format!("scrolled: {r:?}"));
    }
    let b = last_control(&h, r, dialog, last);
    let Some(b) = b.filter(|b| r.contains_rect(*b)) else {
        return Some(format!("{last}: {b:?} in {r:?}"));
    };
    if !STAYS.contains(&dialog) {
        click(&mut h, b.center());
        if is_open(h.state(), dialog) {
            return Some(format!("{last} at {b:?} does not close it"));
        }
    }
    None
}

#[test]
fn dialogs_fit_the_phone_and_their_last_button_is_reached() {
    let mut wrong = Vec::new();
    for size in [PORTRAIT, SHORT] {
        for (dialog, last) in DIALOGS {
            wrong.extend(misfit(size, dialog, last).map(|w| format!("{dialog} at {size:?}: {w}")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The sizes the dialogs have off the phone layout, in the order of [`DIALOGS`].
const DESKTOP_SIZES: [(Vec2, [(f32, f32); 26]); 3] = [
    (
        PORTRAIT,
        [
            (350.0, 359.0),
            (340.0, 392.0),
            (350.0, 120.0),
            (566.8, 470.0),
            (350.0, 352.0),
            (340.0, 348.0),
            (368.9, 103.0),
            (472.0, 400.0),
            (340.0, 103.0),
            (494.0, 420.0),
            (350.0, 466.5),
            (254.0, 281.0),
            (340.0, 449.0),
            (606.0, 609.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 640.0),
            (373.2, 383.0),
            (524.3, 480.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 453.5),
            (340.0, 397.0),
            (350.0, 529.0),
            (340.0, 68.0),
            (322.0, 430.0),
        ],
    ),
    (
        SHORT,
        [
            (480.0, 280.0),
            (340.0, 392.0),
            (440.0, 120.0),
            (566.8, 470.0),
            (460.0, 235.0),
            (340.0, 237.0),
            (368.9, 103.0),
            (472.0, 400.0),
            (340.0, 103.0),
            (494.0, 420.0),
            (380.0, 466.5),
            (254.0, 281.0),
            (340.0, 221.0),
            (606.0, 474.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 200.0),
            (373.2, 383.0),
            (630.0, 190.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 453.5),
            (340.0, 397.0),
            (460.0, 461.0),
            (340.0, 68.0),
            (322.0, 190.0),
        ],
    ),
    (
        Vec2::new(1000.0, 760.0),
        [
            (480.0, 359.0),
            (340.0, 392.0),
            (440.0, 120.0),
            (566.8, 470.0),
            (460.0, 352.0),
            (340.0, 348.0),
            (368.9, 103.0),
            (472.0, 400.0),
            (340.0, 103.0),
            (494.0, 420.0),
            (380.0, 466.5),
            (254.0, 281.0),
            (340.0, 449.0),
            (606.0, 609.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 760.0),
            (373.2, 383.0),
            (640.0, 480.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 453.5),
            (340.0, 397.0),
            (460.0, 529.0),
            (340.0, 68.0),
            (322.0, 430.0),
        ],
    ),
];

#[test]
fn dialogs_keep_their_size_off_the_phone_layout() {
    let mut wrong = Vec::new();
    for (size, sizes) in DESKTOP_SIZES {
        for ((dialog, _), (width, height)) in DIALOGS.into_iter().zip(sizes) {
            let mut h = harness(size, false);
            let id = open(&mut h, dialog);
            let Some(r) = h.ctx.memory(|m| m.area_rect(id)) else {
                wrong.push(format!("{dialog} at {size:?} is not shown"));
                continue;
            };
            if (r.size() - vec2(width, height)).abs().max_elem() >= 1.0 {
                wrong.push(format!("SIZE {dialog} at {size:?}: ({:.1}, {:.1}), was ({width}, {height})", r.width(), r.height()));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_name_typed_before_a_selection_is_kept_until_one_is_made() {
    for phone in [false, true] {
        let mut h = harness(vec2(1000.0, 760.0), phone);
        let id = open(&mut h, "rename");
        let r = area(&h, id);
        let name = |h: &App| {
            h.query_all_by_role(Role::TextInput).rfind(|n| r.contains(n.rect().center())).map(|n| (n.rect(), n.value().unwrap_or_default())).unwrap()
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
    let field = |h: &App, r: Rect| h.query_all_by_role(Role::TextInput).map(|n| n.rect()).rfind(|b| r.x_range().contains(b.center().x)).unwrap();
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

#[test]
fn the_last_text_box_of_a_long_dialog_stays_in_view_as_the_keyboard_opens() {
    for (dialog, tick) in [("wblock", None), ("attedit", None), ("hatch", Some("Create a custom hatch pattern")), ("plot", Some("Fit to paper"))] {
        let mut h = harness(PORTRAIT, true);
        let id = open(&mut h, dialog);
        // The option that shows or allows its last text box.
        if let Some(option) = tick {
            let at = area(&h, id).left_center() + vec2(5.0, 10.0);
            scroll_down(&mut h, at);
            let r = area(&h, id);
            let option = button(&h, r, option).filter(|b| r.contains_rect(*b)).unwrap();
            click(&mut h, option.center());
            h.run_steps(5);
        }
        let at = area(&h, id).left_center() + vec2(5.0, 10.0);
        scroll_down(&mut h, at);
        let r = area(&h, id);
        let last = h.query_all_by_role(Role::TextInput).map(|n| n.rect()).rfind(|b| r.contains_rect(*b)).unwrap();
        click(&mut h, last.center());
        let field = h.ctx.memory(|m| m.focused()).unwrap();
        assert!((h.ctx.read_response(field).unwrap().rect.center() - last.center()).length() < 8.0, "{dialog}: the last box has the focus");
        h.set_size(vec2(360.0, 220.0));
        h.run_steps(20);
        let r = area(&h, id);
        assert!(h.ctx.content_rect().contains_rect(r), "{dialog}: {r:?}");
        let f = h.ctx.read_response(field).unwrap().rect;
        assert!(r.contains_rect(f), "{dialog}: {f:?} in {r:?}");
    }
}
