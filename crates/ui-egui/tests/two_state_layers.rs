//! The two-state layer rule (LAMB T767) in the Layers palette and the Layer Properties Manager.
//! A test binary of its own, with one test: the rule is a process-wide switch.

use cadcraft_engine::{Session, layer_rule};
use cadcraft_ui_egui::{CadApp, Services};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

const NO_PLOT: &str = "This layer does not plot.";

/// The app with a frozen layer, a no-plot one and one frozen in new viewports, inside a layout
/// viewport, so the manager shows all its columns.
fn app() -> CadApp {
    let mut app = CadApp::new(Session::new(), Services::default());
    app.ui.start_tab = false;
    app.ui.show_layer_list = true;
    app.run("line", json!({ "points": [[0, 0], [100, 40]] })).unwrap();
    app.run("layer.new", json!({ "name": "Iced", "frozen": true })).unwrap();
    app.run("layer.new", json!({ "name": "Guides", "plot": false })).unwrap();
    app.run("layer.new", json!({ "name": "Later", "newVpFreeze": true })).unwrap();
    app.run("layout.set", json!({ "name": "Layout1" })).unwrap();
    let made = app.session.execute("mview", &json!({ "count": 2, "p1": [20, 20], "p2": [220, 120] })).unwrap();
    app.run("mspace", json!({ "handle": made["viewports"][0] })).unwrap();
    app
}

/// Without the harness's check for unnamed controls: the manager's layer state box and transparency
/// fields have no names.
fn harness(app: CadApp) -> Harness<'static, CadApp> {
    let mut h = Harness::builder()
        .with_context_setup(cadcraft_ui_egui::framework::install_headless)
        .with_size(egui::vec2(1800.0, 1000.0))
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, app: &mut CadApp| {
                app.logic(&ui.ctx().clone());
                app.ui(ui);
            },
            app,
        );
    h.run_steps(5);
    h
}

/// How many controls or headings are named exactly `name`.
fn named(h: &Harness<'_, CadApp>, name: &str) -> usize {
    h.query_all_by_label(name).count()
}

/// (on, frozen) of a layer.
fn state(h: &Harness<'_, CadApp>, layer: &str) -> (bool, bool) {
    h.state().session.doc().unwrap().layer(layer).map(|l| (l.on, l.frozen)).unwrap()
}

#[test]
fn the_two_state_rule_takes_freeze_and_plot_out_of_the_layer_lists() {
    // The standard states: every control is there.
    let mut h = harness(app());
    assert!(named(&h, "Freeze Layer") > 0 && named(&h, "Freeze/Thaw") > 0, "the palette's tool row and rows");
    h.get_by_role_and_label(Role::ComboBox, "0").click();
    h.run_steps(3);
    assert_eq!(named(&h, "Freeze/Thaw, Iced"), 1, "the current layer list");
    h.state_mut().ui.dialog = Some("layers".into());
    h.run_steps(5);
    for column in ["Freeze", "Plot", "New VP Freeze", "VP Freeze", "VP Color"] {
        assert!(named(&h, column) > 0, "the manager has a {column} column");
    }

    layer_rule::set_two_state(true);
    let mut h = harness(app());
    assert!(named(&h, "Turn Off Layer") > 0 && named(&h, "On/Off") > 0, "the palette is drawn");
    assert_eq!(h.query_all_by_label_contains("Freeze").count(), 0, "nothing in the palette is named Freeze");
    h.get_by_role_and_label(Role::ComboBox, "0").click();
    h.run_steps(3);
    assert_eq!(h.query_all_by_label_contains("Freeze").count(), 0, "nor in the current layer list");

    // The On/Off button turns a frozen layer on in one step.
    h.get_by_label("On/Off, Iced").click();
    h.run_steps(3);
    assert_eq!(state(&h, "Iced"), (true, false));
    h.state_mut().run("undo", json!({})).unwrap();
    h.run_steps(3);
    assert_eq!(state(&h, "Iced"), (true, true), "one Undo freezes it again");

    // A layer that does not plot says so; one that does says nothing.
    for (layer, says) in [("Iced", 0), ("Guides", 1)] {
        h.get_by_label(&format!("On/Off, {layer}")).hover();
        h.run_steps(60);
        assert_eq!(named(&h, NO_PLOT), says, "hovering {layer}");
    }

    // The manager keeps only what turns a layer off within a viewport.
    let mut h = harness({
        let mut app = app();
        app.ui.dialog = Some("layers".into());
        app
    });
    h.run_steps(5);
    for gone in ["Freeze", "Plot", "New VP Freeze", "Freeze/Thaw in all viewports", "Freeze in new viewports", "Do not plot (click: plot)"] {
        assert_eq!(named(&h, gone), 0, "{gone} is gone from the manager");
    }
    for kept in ["On", "Lock", "Color", "VP Freeze", "VP Color", "Description"] {
        assert!(named(&h, kept) > 0, "the manager keeps {kept}");
    }

    // The file keeps the flags the lists no longer show.
    let bytes = cadcraft_io::write(h.state().session.doc().unwrap(), "layers.dxf").unwrap();
    let back = cadcraft_io::read(&bytes, "layers.dxf").unwrap();
    let flags = |name: &str| back.layer(name).map(|l| (l.on, l.frozen, l.plot, l.vp_freeze_new)).unwrap();
    assert_eq!(flags("Iced"), (true, true, true, false));
    assert_eq!(flags("Guides"), (true, false, false, false));
    assert_eq!(flags("Later"), (true, false, true, true));
}
