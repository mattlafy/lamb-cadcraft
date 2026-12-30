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
const DIALOGS: [(&str, &str); 50] = [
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
    // LAMB T784
    ("textstyle", "Close"),
    ("dimstyle", "Delete"),
    ("dimstyle_new", "Cancel"),
    ("dimstyle_edit", "Cancel"),
    ("dimstyle_compare", "Close"),
    ("stylesmanager", ""),
    ("pstyle_new", "Cancel"),
    ("linetype", "Global scale factor"),
    ("tablestyle", "Header row"),
    ("mleaderstyle", "Text style"),
    ("pagesetup", "Edit..."),
    ("options", "Close"),
    ("options:files", "Close"),
    ("options:drafting", "Close"),
    ("options:selection", "Close"),
    ("options:preferences", "Close"),
    ("options:profiles", "Close"),
    ("options:agents", "Close"),
    ("visual_effects", "Close"),
    ("right_click", "Close"),
    // LAMB T785
    ("layers", ""),
    ("shortcuts", "Reset to Defaults"),
    ("aliasedit", "Cancel"),
    ("parameters", ""),
];

/// Dialogs whose last control does not close them.
const STAYS: [&str; 18] = [
    "find",
    "dsettings",
    "commands",
    "language",
    "ptype",
    "csettings",
    "battman",
    "battman_empty",
    "hatch_pattern",
    "dimstyle",
    "stylesmanager",
    "linetype",
    "tablestyle",
    "mleaderstyle",
    "pagesetup",
    "layers",
    "shortcuts",
    "parameters",
];

/// Dialogs with a table that scrolls sideways by itself, and that table's first heading.
const SIDEWAYS: [(&str, &str); 7] = [
    ("dimstyle_compare", "Variable"),
    ("stylesmanager", "Lineweight"),
    ("linetype", "Appearance"),
    ("layers", "Transparency"),
    ("shortcuts", FIRST_COMMAND),
    ("aliasedit", "Command"),
    ("parameters", "Expression"),
];
/// The first row of Keyboard Shortcuts, whose table has no headings.
const FIRST_COMMAND: &str = "1 Viewport";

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
        // LAMB T784
        "textstyle" => {
            app.ui.dialog = Some("textstyle".into());
            "textstyle_dialog"
        }
        "dimstyle" | "dimstyle_new" | "dimstyle_edit" | "dimstyle_compare" => {
            app.run("dimstyle", json!({"name": "Architectural 1 to 50 with oblique ticks", "textHeight": 5, "current": false})).unwrap();
            app.ui.dialog = Some("dimstyle".into());
            h.run_steps(8);
            match dialog {
                "dimstyle_new" => press(h, "New..."),
                "dimstyle_edit" => {
                    press(h, "Architectural 1 to 50 with oblique ticks");
                    press(h, "Modify...");
                }
                "dimstyle_compare" => press(h, "Compare..."),
                _ => {}
            }
            "dimstyle_manager"
        }
        "stylesmanager" | "pstyle_new" => {
            app.ui.dialog = Some("stylesmanager".into());
            h.run_steps(8);
            if dialog == "pstyle_new" {
                press(h, "New...");
                "cc_pstyle_pop"
            } else {
                "Plot Style Manager"
            }
        }
        "linetype" => {
            app.run("linetype", json!({"load": "*"})).unwrap();
            app.ui.dialog = Some("linetype".into());
            "Linetype Manager"
        }
        "tablestyle" | "mleaderstyle" => {
            app.run(dialog, json!({"name": "Schedule of doors and windows"})).unwrap();
            app.ui.dialog = Some(dialog.into());
            if dialog == "tablestyle" { "Table Style" } else { "Multileader Style" }
        }
        "pagesetup" => {
            app.ui.dialog = Some("pagesetup".into());
            "Page Setup Manager"
        }
        // LAMB T785
        "layers" => {
            for i in 10..50 {
                app.run("layer.new", json!({"name": format!("Walls {i}")})).unwrap();
            }
            app.ui.dialog = Some("layers".into());
            "lpm_window"
        }
        "shortcuts" => {
            app.ui.dialog = Some("shortcuts".into());
            "shortcuts_dialog"
        }
        "aliasedit" => {
            app.cmdline("ALIASEDIT");
            "aliasedit_dialog"
        }
        "parameters" => {
            for i in 10..50 {
                app.run("parameters", json!({"name": format!("room{i}"), "expr": "1"})).unwrap();
            }
            app.ui.dialog = Some("parameters".into());
            "Parameters Manager"
        }
        "visual_effects" | "right_click" => {
            let (tab, name, id) = if dialog == "visual_effects" {
                ("options:selection", "Visual Effect Settings...", "cc_visual_effects")
            } else {
                ("options:preferences", "Right-Click Customization...", "cc_right_click")
            };
            app.ui.dialog = Some(tab.into());
            h.run_steps(8);
            press(h, name);
            id
        }
        options if options.starts_with("options") => {
            app.ui.dialog = Some(options.into());
            "cc_options"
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
    let titled = ["preview", "ptype", "csettings", "battman", "battman_empty", "linetype", "tablestyle", "mleaderstyle", "pagesetup"];
    if titled.contains(&dialog) { Id::unique(Some(id)) } else { Id::unique(id) }
}

/// Press the button `label` as a screen reader does, which reaches one that is scrolled out of view.
fn press(h: &mut App, label: &str) {
    h.query_all_by_role_and_label(Role::Button, label).last().unwrap_or_else(|| panic!("no button {label}")).click_accesskit();
    h.run_steps(8);
}

/// Whether the dialog still waits for an answer.
fn is_open(h: &App, dialog: &str) -> bool {
    let app = h.state();
    let shown = |text: &str| h.query_all_by_label(text).next().is_some();
    match dialog {
        "dimstyle_new" => shown("New style name"),
        "dimstyle_edit" => shown("Alternate Units"),
        "dimstyle_compare" => shown("Variable"),
        "pstyle_new" => shown("New plot style table"),
        "visual_effects" => shown("Selection Preview Filter"),
        "right_click" => shown("Command Mode"),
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
        // Options, under these two, has a Close button too.
        "visual_effects" | "right_click" => h
            .query_all_by_role_and_label(Role::Button, last)
            .map(|n| n.rect())
            .filter(|b| within.contains_rect(*b))
            .max_by(|a, b| a.bottom().total_cmp(&b.bottom())),
        "language" => h.query_all_by_role(Role::ComboBox).map(|n| n.rect()).rfind(|r| within.contains_rect(*r)),
        "commands" => button(h, within, &cadcraft_engine::command_specs().last()?.id.to_ascii_uppercase()),
        "hatch_pattern" => button(h, within, &cadcraft_engine::pattern_choices().last()?.name),
        // The folder, or that there is none.
        "stylesmanager" => {
            let folder = h.query_all_by_label_contains("lot styles folder").map(|n| n.rect());
            folder.filter(|r| within.x_range().contains(r.center().x)).max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
        }
        "layers" => h.query_all_by_label_contains("Layers displayed").map(|n| n.rect()).next(),
        "parameters" => button(h, within, "room49"),
        _ => button(h, within, last),
    }
}

/// A control of the dialog `id` that is wider than its window, which does not scroll sideways.
/// Those of a table that does are left out (they begin at the line of its heading `table`), and so is
/// what a modal window puts over the whole screen.
fn cut_off(h: &App, id: Id, table: Option<&str>) -> Option<Rect> {
    let r = area(h, id).x_range().expand(1.0);
    let screen = h.ctx.content_rect();
    let layer = h.ctx.memory(|m| m.layer_ids().find(|l| l.id == id)).unwrap();
    let top = table.map_or(f32::INFINITY, |t| h.query_all_by_label(t).last().unwrap_or_else(|| panic!("no heading {t}")).rect().top() - 4.0);
    h.ctx.viewport(|v| {
        let mut all = v.prev_pass.widgets.get_layer(layer).map(|w| w.rect);
        all.find(|w| w.is_positive() && !w.contains_rect(screen) && w.top() < top && !(r.contains(w.min.x) && r.contains(w.max.x)))
    })
}

/// Scroll the window at `at` to its end.
fn scroll_down(h: &mut App, at: Pos2) {
    scroll(h, at, vec2(0.0, -5000.0));
}

fn scroll(h: &mut App, at: Pos2, delta: Vec2) {
    h.event(Event::PointerMoved(at));
    for _ in 0..10 {
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta,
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
    assert!(is_open(&h, dialog), "{dialog} opens");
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
        && let Some(w) = cut_off(&h, id, SIDEWAYS.iter().find(|(d, _)| *d == dialog).map(|(_, heading)| *heading))
    {
        return Some(format!("{w:?} is cut off by {r:?}"));
    }
    // Later is there without scrolling.
    if dialog != "recovery" {
        // In a modal window the contents scroll, not its margin.
        let inside = if dialog == "pstyle_new" { 20.0 } else { 5.0 };
        scroll_down(&mut h, r.left_center() + vec2(inside, 10.0));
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
        if is_open(&h, dialog) {
            return Some(format!("{last} at {b:?} does not close it"));
        }
    }
    None
}

#[test]
fn dialogs_fit_the_phone_and_their_last_button_is_reached() {
    let _plot = crate::software_gpu::plot_turn();
    let mut wrong = Vec::new();
    for size in [PORTRAIT, SHORT] {
        for (dialog, last) in DIALOGS {
            wrong.extend(misfit(size, dialog, last).map(|w| format!("{dialog} at {size:?}: {w}")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The sizes the dialogs have off the phone layout, in the order of [`DIALOGS`].
const DESKTOP_SIZES: [(Vec2, [(f32, f32); 50]); 3] = [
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
            (606.0, 630.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 640.0),
            (373.2, 383.0),
            (524.3, 480.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 509.5),
            (340.0, 397.0),
            (350.0, 529.0),
            (340.0, 68.0),
            (322.0, 430.0),
            (678.0, 421.0),
            (646.0, 379.0),
            (360.0, 168.0),
            (680.0, 455.0),
            (384.9, 426.0),
            (350.0, 702.0),
            (454.0, 257.0),
            (634.5, 386.0),
            (350.0, 224.0),
            (408.8, 259.0),
            (676.3, 418.5),
            (594.0, 503.5),
            (594.0, 518.0),
            (594.0, 352.0),
            (594.0, 470.0),
            (594.0, 438.0),
            (594.0, 352.0),
            (594.0, 352.0),
            (349.6, 369.0),
            (474.0, 524.0),
            (575.8, 453.0),
            (476.0, 509.0),
            (350.0, 422.0),
            (479.8, 300.0),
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
            (606.0, 495.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 200.0),
            (373.2, 383.0),
            (630.0, 190.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 509.5),
            (340.0, 397.0),
            (460.0, 461.0),
            (340.0, 68.0),
            (322.0, 190.0),
            (678.0, 421.0),
            (646.0, 379.0),
            (640.0, 168.0),
            (680.0, 350.0),
            (640.0, 227.0),
            (630.0, 388.0),
            (454.0, 257.0),
            (634.5, 237.0),
            (540.0, 207.0),
            (540.0, 207.0),
            (676.3, 418.5),
            (594.0, 503.5),
            (594.0, 518.0),
            (594.0, 352.0),
            (594.0, 470.0),
            (594.0, 438.0),
            (594.0, 352.0),
            (594.0, 352.0),
            (349.6, 369.0),
            (474.0, 524.0),
            (671.8, 453.0),
            (600.0, 256.0),
            (480.0, 264.0),
            (560.0, 190.0),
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
            (606.0, 630.0),
            (340.0, 275.0),
            (713.0, 643.0),
            (374.4, 760.0),
            (373.2, 383.0),
            (640.0, 480.0),
            (340.0, 74.0),
            (340.0, 294.0),
            (468.2, 509.5),
            (340.0, 397.0),
            (460.0, 529.0),
            (340.0, 68.0),
            (322.0, 430.0),
            (720.0, 421.0),
            (720.0, 379.0),
            (720.0, 168.0),
            (720.0, 455.0),
            (720.0, 426.0),
            (760.0, 626.0),
            (454.0, 257.0),
            (634.5, 386.0),
            (540.0, 207.0),
            (540.0, 242.0),
            (676.3, 418.5),
            (594.0, 503.5),
            (594.0, 518.0),
            (594.0, 352.0),
            (594.0, 470.0),
            (594.0, 438.0),
            (594.0, 352.0),
            (594.0, 352.0),
            (349.6, 369.0),
            (474.0, 524.0),
            (990.0, 453.0),
            (600.0, 494.0),
            (480.0, 422.0),
            (560.0, 300.0),
        ],
    ),
];

#[test]
fn dialogs_keep_their_size_off_the_phone_layout() {
    let _plot = crate::software_gpu::plot_turn();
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
    let _plot = crate::software_gpu::plot_turn();
    for (dialog, tick) in [
        ("wblock", None),
        ("attedit", None),
        ("textstyle", None),
        ("dimstyle_edit", None),
        ("hatch", Some("Create a custom hatch pattern")),
        ("plot", Some("Fit to paper")),
        ("aliasedit", Some("Add…")),
        ("parameters", None),
    ] {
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
        let boxes: Vec<Rect> = h.query_all_by_role(Role::TextInput).map(|n| n.rect()).collect();
        let now = h.ctx.memory(|m| m.focused());
        let f = h
            .ctx
            .read_response(field)
            .unwrap_or_else(|| panic!("{dialog}: box {field:?} is gone, focus on {now:?}, was at {last:?}, boxes {boxes:?} in {r:?}"))
            .rect;
        assert!(r.contains_rect(f), "{dialog}: {f:?} in {r:?}");
    }
}

/// LAMB T784.
#[test]
fn a_style_chosen_in_the_list_shows_its_details_below_and_leaves_the_list_where_it_was() {
    for dialog in ["textstyle", "dimstyle"] {
        let mut h = harness(PORTRAIT, true);
        let command = if dialog == "textstyle" { "style" } else { "dimstyle" };
        for i in 10..40 {
            let height = if dialog == "textstyle" { "height" } else { "textHeight" };
            h.state_mut().run(command, json!({"name": format!("Style {i}"), height: i, "current": false})).unwrap();
        }
        let id = open(&mut h, dialog);
        let r = area(&h, id);
        let row = |h: &App, name: &str| {
            h.query_all_by_role_and_label(Role::Button, name).map(|n| n.rect()).find(|b| r.x_range().contains(b.center().x)).unwrap()
        };
        // Over the list, not the window around it.
        h.event(Event::PointerMoved(row(&h, "Style 11").center()));
        h.event(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            delta: vec2(0.0, -300.0),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(30);
        let (first, all) = (row(&h, "Style 10"), row(&h, "Style 39").bottom() - row(&h, "Style 10").top());
        assert!(first.bottom() < r.top() + 60.0, "{dialog}: the list scrolled: {first:?} in {r:?}");
        assert!((area(&h, id).min - r.min).length() < 1.0 && all > PORTRAIT.y / 3.0, "{dialog}: the list is longer than its room");
        let chosen = row(&h, "Style 22");
        click(&mut h, chosen.center());
        h.run_steps(20);
        assert_eq!(row(&h, "Style 10"), first, "{dialog}: the list stays where it was scrolled");
        let below = if dialog == "textstyle" {
            h.query_all_by_role(Role::TextInput).find(|n| n.value().is_some_and(|v| v.starts_with("22"))).map(|n| n.rect())
        } else {
            h.query_all_by_label("Preview of: Style 22").next().map(|n| n.rect())
        };
        let below = below.unwrap_or_else(|| panic!("{dialog} shows the chosen style"));
        assert!(below.top() > chosen.bottom() && r.x_range().contains(below.center().x), "{dialog}: {below:?} is under {chosen:?}");
    }
}

/// LAMB T785.
#[test]
fn a_wide_table_is_scrolled_sideways_to_its_last_column_and_with_the_window_to_its_last_row() {
    let last_command = "Zoom Window";
    let mut wrong = Vec::new();
    for size in [PORTRAIT, SHORT] {
        // The first column's heading or first cell, a cell of the last column, and the last row.
        for (dialog, first, end, last) in [
            ("layers", "Name ▲", "Description", "Transparency"),
            ("shortcuts", FIRST_COMMAND, "Default", last_command),
            ("aliasedit", "Alias", "built-in", "Z"),
            ("parameters", "Name", "Delete room49", "room49"),
        ] {
            let mut h = harness(size, true);
            if dialog == "shortcuts" {
                h.state_mut().run("ui.shortcuts", json!({"set": {"vports.1": "Ctrl+Alt+9"}})).unwrap();
            }
            let id = open(&mut h, dialog);
            let r = area(&h, id);
            // The first and the last cell of a name that are inside the window's width.
            let cell = |h: &App, name: &str, last: bool| {
                let mut all = h.query_all_by_label(name).map(|n| n.rect()).filter(|c| c.left() > -2000.0);
                if last { all.next_back() } else { all.next() }
            };
            let across = |c: Rect| r.x_range().contains(c.left()) && r.x_range().contains(c.right());
            let start = cell(&h, first, false).unwrap_or_else(|| panic!("{dialog}: no {first}"));
            if !across(start) || start.left() > r.left() + 40.0 {
                wrong.push(format!("{dialog} at {size:?}: {first} at {start:?} is not first in {r:?}"));
            }
            // Over the table, which may be below what the window shows.
            for _ in 0..20 {
                if cell(&h, first, false).unwrap().bottom() < r.bottom() - 20.0 {
                    break;
                }
                scroll(&mut h, r.left_center() + vec2(5.0, 10.0), vec2(0.0, -3.0));
            }
            let at = Pos2::new(r.center().x, cell(&h, first, false).unwrap().center().y);
            scroll(&mut h, at, vec2(-5000.0, 0.0));
            let shown = cell(&h, end, false);
            if !shown.is_some_and(across) {
                wrong.push(format!("{dialog} at {size:?}: {end} at {shown:?} is not reached in {r:?}"));
            }
            if (area(&h, id).x_range().span() - r.width()).abs() > 1.0 {
                wrong.push(format!("{dialog} at {size:?}: the window moved"));
            }
            scroll(&mut h, r.left_center() + vec2(5.0, 10.0), vec2(5000.0, 0.0));
            scroll_down(&mut h, r.left_center() + vec2(5.0, 10.0));
            // A layer's name is painted, so the last row is known by what it is above.
            if dialog != "layers" {
                let row = cell(&h, last, true);
                if !row.is_some_and(|c| area(&h, id).y_range().contains(c.center().y)) {
                    wrong.push(format!("{dialog} at {size:?}: the last row {last} at {row:?} is not reached in {r:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// LAMB T785: the phone's screen above its keyboard, upright and held sideways.
const WITH_KEYBOARD: [Vec2; 3] = [Vec2::new(360.0, 350.0), Vec2::new(360.0, 220.0), SHORT];

/// LAMB T785.
#[test]
fn a_text_edited_in_place_at_the_bottom_of_the_screen_shows_its_caret_as_the_keyboard_opens() {
    let many_lines = (1..=12).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\\P");
    let mut wrong = Vec::new();
    for (kind, text) in [("text", "A note about the wall under the window"), ("mtext", "A note"), ("mtext", many_lines.as_str())] {
        for small in WITH_KEYBOARD {
            let mut h = harness(if small == SHORT { vec2(640.0, 360.0) } else { PORTRAIT }, true);
            let xf = h.state().canvas.xf.unwrap();
            let height = 14.0 / xf.scale;
            let at = xf.to_world(Pos2::new(xf.rect.left() + 20.0, xf.rect.bottom() - 30.0));
            let app = h.state_mut();
            app.run(kind, json!({"at": [at.x, at.y], "text": text, "height": height})).unwrap();
            app.start("textedit");
            app.session.input(Input::Point(Point::new(at.x + height * 0.3, at.y + if kind == "text" { 0.5 } else { -0.5 } * height))).unwrap();
            h.run_steps(8);
            assert!(h.ctx.text_edit_focused(), "{kind} opens");
            h.event(Event::Text("s".into()));
            h.run_steps(3);
            h.set_size(small);
            h.run_steps(20);
            let caret = h.output().platform_output.ime.as_ref().map(|i| i.cursor_rect);
            let room = h.state().canvas.rect.unwrap();
            let text_box = h.ctx.memory(|m| m.focused()).and_then(|id| h.ctx.read_response(id)).unwrap().rect;
            if !(room.x_range().contains(text_box.left()) && room.x_range().contains(text_box.right())) {
                wrong.push(format!("{kind} at {small:?}: {text_box:?} is wider than {room:?}"));
            }
            if !caret.is_some_and(|c| room.expand(1.0).contains_rect(c)) {
                wrong.push(format!("{kind} {:?} at {small:?}: caret {caret:?} in {room:?}", text.get(..8)));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// LAMB T795. Nothing in this binary registers a view list source; tests/phone_panels.rs does.
#[test]
fn without_a_view_list_the_phone_has_no_views_button() {
    let mut h = harness(PORTRAIT, true);
    let in_row = |h: &App, label: &str| {
        let line = h.query_all_by_role_and_label(Role::Button, "Canvas").next().unwrap().rect().center().y;
        h.query_all_by_label(label).any(|n| (n.rect().center().y - line).abs() < 2.0)
    };
    assert!(in_row(&h, "Blocks") && in_row(&h, "Plot Style Manager"));
    assert!(!in_row(&h, "Views"));
    let canvas = h.state().canvas.rect;
    h.state_mut().run("ui.panel.views", json!({})).unwrap();
    h.run_steps(8);
    assert!(!in_row(&h, "Views") && h.query_by_label("No views").is_none(), "nor an empty panel");
    assert_eq!(h.state().canvas.rect, canvas);
}
