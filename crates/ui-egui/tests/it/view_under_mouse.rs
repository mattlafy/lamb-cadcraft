//! LAMB (fork, T603): with tiles showing different spaces, typed input goes to the view under the
//! pointer, and a command takes the view of its first point or pick.

use cadcraft_engine::Session;
use cadcraft_engine::doc::{EntityKind, Space};
use cadcraft_engine::geom::Vec2;
use cadcraft_ui_egui::{CadApp, Services};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};
use egui_kittest::Harness;
use serde_json::json;

fn b() -> Space {
    Space::Block("B".into())
}

/// Model space (the plan) in the current tile, block `B` (the section: a line 0,0 → 1000,0) in the
/// other, or model space in both.
fn harness(section: bool) -> Harness<'static, CadApp> {
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[0, 0], [1000, 0]]})).unwrap();
    let l = s.doc().unwrap().model.iter().next().unwrap().handle;
    s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [l.hex()], "keep": "delete" })).unwrap();
    s.execute("view.set", &json!({"center": [500, 500], "height": 4000})).unwrap();
    s.execute("-vports", &json!({ "option": "2", "arrangement": "vertical" })).unwrap();
    s.settings.osmode = 0;
    s.settings.snapmode = false;
    s.settings.orthomode = false;
    let plan = s.model_tiles().iter().position(|t| t.active).unwrap();
    if section {
        s.activate_tile(1 - plan).unwrap();
        s.state_mut().unwrap().space = b();
        // A block keeps a view of its own.
        s.execute("view.set", &json!({"center": [500, 500], "height": 4000})).unwrap();
        s.activate_tile(plan).unwrap();
    }
    let mut app = CadApp::new(s, Services::default());
    app.canvas.zoom_pending = false;
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(vec2(1600.0, 1000.0)).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);
    h
}

fn hover(h: &mut Harness<'_, CadApp>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, CadApp>, at: Pos2) {
    hover(h, at);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn typed(h: &mut Harness<'_, CadApp>, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(1);
    h.event(Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// The point `p` on screen in the current tile, and the same place in the other: both tiles have one
/// size and one view.
fn both(h: &Harness<'_, CadApp>, p: Vec2) -> (Pos2, Pos2) {
    let xf = h.state().canvas.xf.unwrap();
    let (here, r) = (xf.to_screen(p), xf.rect);
    let step = if r.left() > 700.0 { -(r.width() + 2.0) } else { r.width() + 2.0 };
    (here, pos2(here.x + step, here.y))
}

/// Lines and polylines in `sp`.
fn kinds(h: &Harness<'_, CadApp>, sp: &Space) -> (usize, usize) {
    let st = h.state().session.state().unwrap();
    let count = |f: fn(&EntityKind) -> bool| st.doc.space(sp).unwrap().iter().filter(|e| f(&e.kind)).count();
    (count(|k| matches!(k, EntityKind::Line(_))), count(|k| matches!(k, EntityKind::LwPolyline(_))))
}

fn waiting(h: &Harness<'_, CadApp>) -> Option<String> {
    h.state().session.running.as_ref().map(|r| r.id.clone())
}

#[test]
fn a_line_typed_over_the_section_lands_in_the_section() {
    let mut h = harness(true);
    let (_, over) = both(&h, Vec2::new(300.0, 700.0));
    hover(&mut h, over);
    assert_eq!(h.state().session.space(), Space::Model);
    typed(&mut h, "line");
    typed(&mut h, "0,0");
    typed(&mut h, "1000,0");
    assert_eq!(h.state().session.space(), b());
    assert_eq!((kinds(&h, &b()).0, kinds(&h, &Space::Model).0), (2, 0));
}

#[test]
fn a_first_point_typed_over_the_section_takes_a_line_started_over_the_plan() {
    let mut h = harness(true);
    let (here, over) = both(&h, Vec2::new(300.0, 700.0));
    hover(&mut h, here);
    typed(&mut h, "line");
    assert_eq!(h.state().session.space(), Space::Model);
    hover(&mut h, over);
    typed(&mut h, "0,0");
    // Fixed: the rest goes to the section wherever the pointer is.
    let (_, plan) = both(&h, Vec2::new(300.0, 700.0));
    hover(&mut h, plan);
    typed(&mut h, "1000,0");
    assert_eq!((kinds(&h, &b()).0, kinds(&h, &Space::Model).0), (2, 0));
}

#[test]
fn a_rectangle_takes_the_view_of_its_first_corner() {
    let mut h = harness(true);
    let (here, over) = both(&h, Vec2::new(300.0, 700.0));
    hover(&mut h, here);
    typed(&mut h, "rectang");
    click(&mut h, over);
    assert_eq!(h.state().session.space(), b());
    let first = h.state().session.last_point;
    assert!(first.dist(Vec2::new(300.0, 700.0)) < 20.0, "one click gave the corner: {first:?}");

    let (_, plan) = both(&h, Vec2::new(600.0, 900.0));
    click(&mut h, plan);
    assert_eq!((waiting(&h).as_deref(), h.state().session.space()), (Some("rectang"), b()));
    assert_eq!(h.state().session.log.last().map(String::as_str), Some("RECTANG is drawing in B; finish it there."));
    assert_eq!(h.state().session.last_point, first, "the click gave no point");

    let (section, _) = both(&h, Vec2::new(600.0, 900.0));
    click(&mut h, section);
    assert_eq!(waiting(&h), None);
    assert_eq!((kinds(&h, &b()).1, kinds(&h, &Space::Model).1), (1, 0));
}

#[test]
fn offset_measures_in_the_plan_and_offsets_in_the_section() {
    let mut h = harness(true);
    h.state_mut().start("offset");
    for p in [Vec2::new(0.0, 1500.0), Vec2::new(0.0, 1700.0)] {
        let (here, _) = both(&h, p);
        click(&mut h, here);
    }
    let (_, line) = both(&h, Vec2::new(500.0, 0.0));
    click(&mut h, line);
    assert_eq!(h.state().session.space(), b());
    assert_eq!(h.state().session.selection().len(), 1, "one click picked the line");
    let (side, _) = both(&h, Vec2::new(500.0, 900.0));
    click(&mut h, side);
    assert_eq!((kinds(&h, &b()).0, kinds(&h, &Space::Model).0), (2, 0));
}

#[test]
fn an_idle_click_only_switches_and_typing_off_the_canvas_stays() {
    let mut h = harness(true);
    let (_, over) = both(&h, Vec2::new(500.0, 0.0));
    click(&mut h, over);
    assert_eq!(h.state().session.space(), b());
    assert!(h.state().session.selection().is_empty(), "the click picked nothing");
    hover(&mut h, pos2(800.0, 2.0));
    typed(&mut h, "line");
    assert_eq!(h.state().session.space(), b());
}

#[test]
fn two_tiles_of_model_space_behave_as_before() {
    let mut h = harness(false);
    let (_, over) = both(&h, Vec2::new(300.0, 700.0));
    let before = h.state().canvas.rect;
    hover(&mut h, over);
    typed(&mut h, "line");
    assert_eq!(h.state().canvas.rect, before, "typing switches no tile");
    let last = h.state().session.last_point;
    click(&mut h, over);
    assert_ne!(h.state().canvas.rect, before);
    assert_eq!((waiting(&h).as_deref(), h.state().session.last_point), (Some("line"), last), "the click only switched");
}
