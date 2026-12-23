//! LAMB (fork, T795): the phone layout opens the Views, Blocks, External References and Plot Style
//! Manager panels, from its row and by the commands that open them in the docks. A test binary of its
//! own, as the view list's source is registered for the whole process.

use cadcraft_engine::Session;
use cadcraft_engine::doc::{Block, Drawing, Space, XrefStatus};
use cadcraft_ui_egui::docking::Panel;
use cadcraft_ui_egui::icons::Icon;
use cadcraft_ui_egui::viewlist::{self, Cell, Row, Tab};
use cadcraft_ui_egui::{CadApp, Services, menus};
use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

const PORTRAIT: Vec2 = Vec2::new(360.0, 640.0);
const LANDSCAPE: Vec2 = Vec2::new(640.0, 360.0);

type App = Harness<'static, CadApp>;

/// Each panel: its button, something only it shows, the text its last control has, and its table, which
/// scrolls sideways: a label at each end of its first line, and what is under it.
struct Case {
    panel: Panel,
    button: &'static str,
    shows: &'static str,
    last: &'static str,
    table: Option<(&'static str, &'static str, &'static str)>,
}

const CASES: [Case; 4] = [
    Case { panel: Panel::Views, button: "Views", shows: "Plan 0", last: "Plan 29", table: Some(("Plan 0", "Underlay Plan 0", "")) },
    Case { panel: Panel::Blocks, button: "Blocks", shows: "Repeat Placement", last: "Click a block, then pick its insertion point.", table: None },
    Case {
        panel: Panel::ExternalRefs,
        button: "External References",
        shows: "Attach DWG...",
        last: "Apply",
        table: Some(("Reference Name", "Saved Path", "Reload")),
    },
    Case {
        panel: Panel::PlotStyles,
        button: "Plot Style Manager",
        shows: "Import JSON into drawing...",
        last: "lot styles folder",
        table: Some(("Select all displayed styles", "Used", "lot styles folder")),
    },
];

/// Thirty views with LAMB's columns.
fn views(_: &Drawing, _: &Space) -> Vec<Row> {
    let cell = |column: &str, i: usize| {
        Some(Cell { icon: Icon::Layers, on: false, tip: format!("{column} Plan {i}"), command: ("layout.set".into(), json!({"name": "Model"})) })
    };
    (0..30)
        .map(|i| Row {
            label: format!("Plan {i}"),
            active: false,
            heading: false,
            tab: 0,
            fields: vec!["Level".into(), "A1".into()],
            command: None,
            cells: vec![cell("Ref", i), cell("Underlay", i)],
        })
        .collect()
}

static TABS: [Tab; 2] = [
    Tab { name: "Plans", text_columns: &["Level", "Sheet"], icon_columns: &["Ref", "Underlay"] },
    Tab { name: "Sheets", text_columns: &["Title"], icon_columns: &["Up", "Down"] },
];

fn harness(size: Vec2) -> App {
    let _ = viewlist::register_row_source(views);
    let _ = viewlist::register_tabs(&TABS);
    let mut app = CadApp::new(Session::new(), Services::default());
    app.set_phone_default(true);
    for i in 0..12 {
        let circle = app.run("circle", json!({"center": [0, 0], "radius": 1})).unwrap();
        app.run("block", json!({"name": format!("Door {i}"), "base": [0, 0], "handles": [circle["handle"]], "keep": "convert"})).unwrap();
    }
    let doc = app.session.doc_mut().unwrap();
    for i in 0..3 {
        let mut b = Block::new(&format!("site{i}"));
        b.xref_path = Some(format!("../a rather long project folder/survey drawings/site{i}.dwg"));
        b.xref_status = XrefStatus::Loaded;
        doc.blocks.insert(b.name.clone(), std::sync::Arc::new(b));
    }
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(size).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(8);
    h
}

fn click(h: &mut App, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
    h.run_steps(8);
}

fn scroll(h: &mut App, at: Pos2, delta: Vec2) {
    h.event(Event::PointerMoved(at));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        source: egui::MouseWheelSource::Unknown,
        delta,
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(15);
}

/// The row's button `label`, by the line it is on: the menus and tool bars have such names too.
fn row_button(h: &App, label: &str) -> Option<(Rect, bool)> {
    let line = h.query_all_by_role_and_label(Role::Button, "Canvas").next()?.rect();
    h.query_all_by_label(label)
        .map(|n| (n.rect(), n.accesskit_node().toggled().is_some_and(|t| t == egui::accesskit::Toggled::True)))
        .find(|(r, _)| (r.center().y - line.center().y).abs() < 2.0)
}

/// The panel: what is between the row and the drawing.
fn panel_rect(h: &App) -> Rect {
    let row = h.query_all_by_role_and_label(Role::Button, "Canvas").next().unwrap().rect();
    let canvas = h.state().canvas.rect.unwrap();
    Rect::from_min_max(Pos2::new(canvas.left(), row.bottom()), Pos2::new(canvas.right(), canvas.top()))
}

/// Where the text `label` is, whole and in the panel.
fn seen(h: &App, label: &str) -> Option<Rect> {
    let panel = panel_rect(h).expand(1.0);
    h.query_all_by_label_contains(label).map(|n| n.rect()).find(|r| panel.contains_rect(*r))
}

fn exists(h: &App, label: &str) -> bool {
    h.query_all_by_label_contains(label).next().is_some()
}

/// Scroll the row to `label` as a finger does, and tap it.
fn tap(h: &mut App, label: &str) {
    let screen = h.ctx.content_rect().x_range();
    let whole = |r: Rect| screen.contains(r.left()) && screen.contains(r.right());
    let (r, _) = row_button(h, label).unwrap_or_else(|| panic!("no {label} in the row"));
    let line = Pos2::new(20.0, r.center().y);
    scroll(h, line, vec2(50000.0, 0.0));
    for _ in 0..40 {
        if whole(row_button(h, label).unwrap().0) {
            break;
        }
        scroll(h, line, vec2(-40.0, 0.0));
    }
    let (r, _) = row_button(h, label).unwrap();
    assert!(whole(r), "{label} at {r:?} is not reached by scrolling the row");
    click(h, r.center());
}

/// The panel's controls that leave the screen sideways, but for those of its table. `in_table` is
/// whether the table's first line has been shown: scrolled away, it is no longer there to find.
fn cut_off(h: &App, table: Option<(&str, &str, &str)>, in_table: &mut bool) -> Vec<String> {
    let panel = panel_rect(h);
    let table = table.and_then(|(first, _, under)| {
        let line = h.query_all_by_label(first).next().map(|n| n.rect().top() - 4.0);
        *in_table |= line.is_some();
        let top = line.or(in_table.then_some(f32::NEG_INFINITY))?;
        let end = h.query_all_by_label_contains(under).map(|n| n.rect().top()).find(|y| !under.is_empty() && *y > top + 4.0);
        Some(egui::Rangef::new(top, end.unwrap_or(f32::INFINITY)))
    });
    h.query_all_by(|_| true)
        .filter(|n| n.accesskit_node().raw_bounds().is_some())
        .filter_map(|n| Some((n.rect(), n.accesskit_node().label()?)))
        .filter(|(r, _)| r.is_positive() && r.center().y > panel.top() && r.bottom() < panel.bottom())
        .filter(|(r, _)| r.left() < panel.left() - 0.5 || r.right() > panel.right() + 0.5)
        .filter(|(r, _)| table.is_none_or(|t| !t.contains(r.top())))
        .map(|(r, label)| format!("{label} at {r:?}"))
        .collect()
}

#[test]
fn each_panel_opens_from_the_row_shows_all_it_has_and_closes_on_a_second_tap() {
    let mut wrong = Vec::new();
    for size in [PORTRAIT, LANDSCAPE] {
        for case in &CASES {
            let name = format!("{} at {size:?}", case.button);
            let mut h = harness(size);
            let whole_canvas = h.state().canvas.rect.unwrap();
            assert!(!exists(&h, case.shows), "{name}: closed at first");
            tap(&mut h, case.button);
            assert!(row_button(&h, case.button).unwrap().1, "{name}: its button is on");
            let panel = panel_rect(&h);
            let screen = h.ctx.content_rect();
            let canvas = h.state().canvas.rect.unwrap();
            if !screen.contains_rect(canvas) || canvas.height() < 24.0 || panel.height() < 60.0 {
                wrong.push(format!("{name}: panel {panel:?}, drawing {canvas:?}, before {whole_canvas:?}"));
            }
            let at = Pos2::new(panel.left() + 3.0, panel.center().y);
            let mut in_table = false;
            // Down in steps, looking for what is cut off on the way.
            for _ in 0..60 {
                let cut = cut_off(&h, case.table, &mut in_table);
                if !cut.is_empty() {
                    wrong.push(format!("{name}: {} cut off", cut.join(", ")));
                    break;
                }
                if seen(&h, case.last).is_some() {
                    break;
                }
                scroll(&mut h, at, vec2(0.0, -0.7 * panel.height()));
            }
            scroll(&mut h, at, vec2(0.0, -50000.0));
            if seen(&h, case.last).is_none() {
                let all: Vec<_> = h.query_all_by_label_contains(case.last).map(|n| n.rect()).collect();
                wrong.push(format!("{name}: {} at {all:?} is not reached in {panel:?}", case.last));
            }
            tap(&mut h, case.button);
            if exists(&h, case.shows) || h.state().canvas.rect != Some(whole_canvas) {
                wrong.push(format!("{name}: a second tap does not close it"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_panels_wide_table_scrolls_sideways_to_its_last_column() {
    let mut wrong = Vec::new();
    for case in &CASES {
        let Some((first, last, _)) = case.table else { continue };
        let mut h = harness(PORTRAIT);
        tap(&mut h, case.button);
        let panel = panel_rect(&h);
        for _ in 0..60 {
            if seen(&h, first).is_some() {
                break;
            }
            scroll(&mut h, Pos2::new(panel.left() + 3.0, panel.center().y), vec2(0.0, -40.0));
        }
        let Some(start) = seen(&h, first) else {
            let all: Vec<_> = h.query_all_by_label_contains(first).map(|n| n.rect()).collect();
            let shown: Vec<_> = h
                .query_all_by(|n| n.raw_bounds().is_some())
                .filter(|n| panel.intersects(n.rect()))
                .filter_map(|n| n.accesskit_node().label())
                .collect();
            wrong.push(format!("{}: {first} at {all:?} is not reached in {panel:?}, which shows {shown:?}", case.button));
            continue;
        };
        scroll(&mut h, Pos2::new(180.0, start.center().y), vec2(-50000.0, 0.0));
        let line = |r: Rect| (r.center().y - start.center().y).abs() < 14.0 && panel.x_range().contains(r.left()) && r.right() <= panel.right();
        if !h.query_all_by_label(last).any(|n| line(n.rect())) {
            let all: Vec<_> = h.query_all_by_label(last).map(|n| n.rect()).collect();
            wrong.push(format!("{}: {last} at {all:?} is not reached", case.button));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_commands_that_open_a_panel_in_the_docks_open_it_on_the_phone() {
    type Open = (&'static str, fn(&mut CadApp));
    let commands: [(Panel, &[Open]); 4] = [
        (Panel::Views, &[("ui.panel.views", |a| drop(a.run("ui.panel.views", json!({})).unwrap()))]),
        (
            Panel::Blocks,
            &[("BLOCKSPALETTE", |a| drop(a.cmdline("BLOCKSPALETTE"))), ("ui.dialog.blocks", |a| drop(a.run("ui.dialog.blocks", json!({})).unwrap()))],
        ),
        (
            Panel::ExternalRefs,
            &[("XREF", |a| drop(a.cmdline("XREF"))), ("XR", |a| drop(a.cmdline("XR"))), ("Reference Manager", |a| menus::activate(a, "xref"))],
        ),
        (Panel::PlotStyles, &[("STYLESMANAGER", |a| drop(a.cmdline("STYLESMANAGER")))]),
    ];
    for (panel, opens) in commands {
        let case = CASES.iter().find(|c| c.panel == panel).unwrap();
        for (name, open) in opens {
            let mut h = harness(PORTRAIT);
            tap(&mut h, "Properties");
            // Shown in the docks or not, the command opens it here.
            for docked in [false, true] {
                h.state_mut().run("ui.dock", json!({"operation": "open", "panel": panel.id()})).unwrap();
                if !docked {
                    h.state_mut().run("ui.dock", json!({"operation": "close", "panel": panel.id()})).unwrap();
                }
                tap(&mut h, "Layers");
                assert_eq!(h.state().ui.docking.layout().contains(&panel), docked);
                assert!(!row_button(&h, case.button).unwrap().1);
                open(h.state_mut());
                h.run_steps(8);
                assert!(exists(&h, case.shows), "{name}, docked {docked}");
                let (r, on) = row_button(&h, case.button).unwrap();
                assert!(on && !row_button(&h, "Layers").unwrap().1, "{name}: one panel at a time");
                assert!(r.left() >= 0.0 && r.right() <= PORTRAIT.x, "{name}: its button {r:?} is on the screen");
            }
            // The menu's entry closes the panel it shows.
            if *name == "Reference Manager" {
                menus::activate(h.state_mut(), "xref");
                h.run_steps(8);
                assert!(!exists(&h, case.shows), "{name} again closes it");
            }
        }
    }
}

#[test]
fn the_calculator_says_that_the_phone_layout_has_none() {
    let message = "The calculator is not available in the phone layout.";
    let opens: [fn(&mut CadApp); 4] = [
        |a| drop(a.cmdline("QUICKCALC")),
        |a| drop(a.cmdline("QC")),
        |a| menus::activate(a, "ui.toggle.quickcalc"),
        |a| assert!(a.run("ui.panel.quickcalc", json!({})).is_err()),
    ];
    for open in opens {
        let mut h = harness(PORTRAIT);
        tap(&mut h, "Blocks");
        let docks = h.state().ui.docking.clone();
        let said = |h: &App| h.state().session.log.iter().filter(|l| l.contains(message)).count();
        assert_eq!(said(&h), 0);
        open(h.state_mut());
        h.run_steps(8);
        assert_eq!(said(&h), 1);
        assert!(h.state().ui.docking == docks, "the docks are left alone");
        assert!(row_button(&h, "Blocks").unwrap().1, "and so is the panel shown");
    }
    // Off the phone layout it opens.
    let mut h = harness(PORTRAIT);
    h.state_mut().run("ui.toggle.phonelayout", json!({"on": false})).unwrap();
    h.state_mut().cmdline("QUICKCALC");
    assert!(h.state().ui.docking.layout().contains(&Panel::QuickCalc));
}

/// Held sideways with the keyboard open there is no room for the panel, which comes back.
#[test]
fn a_panel_opened_in_a_cramped_layout_shows_when_there_is_room() {
    let mut h = harness(vec2(640.0, 200.0));
    h.state_mut().cmdline("BLOCKSPALETTE");
    h.run_steps(8);
    assert!(!exists(&h, "Repeat Placement") && row_button(&h, "Blocks").is_none());
    h.set_size(PORTRAIT);
    h.run_steps(8);
    assert!(exists(&h, "Repeat Placement") && row_button(&h, "Blocks").unwrap().1);
}
