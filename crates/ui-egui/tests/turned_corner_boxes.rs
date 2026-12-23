//! LAMB T788: the Dynamic Input boxes at RECTANG's other corner in a tile turned to a section. The
//! live values, the point the boxes hold (the ghost) and the corner Enter places all run along the
//! tile's axes. Its own binary: the pane relations are registered once per process.

use std::error::Error;

use cadcraft_doc::{Drawing, EntityKind, Space};
use cadcraft_engine::panes::{PaneRelations, register_pane_relations};
use cadcraft_engine::{Input, Session};
use cadcraft_geom::Vec2;
use cadcraft_ui_egui::dyninput::{self, Format, Frame};
use cadcraft_ui_egui::{CadApp, Services, cmdline};
use serde_json::json;

type R = Result<(), Box<dyn Error>>;

/// The turn of the model tile beside a tile showing block `B`.
const TURN: f64 = 0.5;
const FIRST: Vec2 = Vec2::new(100.0, 200.0);
/// The cursor, seen from the first corner along the tile's axes.
const CURSOR: Vec2 = Vec2::new(70.0, 55.0);

fn rotation(_: &Drawing, a: &Space, b: &Space) -> Option<f64> {
    (*a == Space::Model && matches!(b, Space::Block(_))).then_some(TURN)
}

/// Two tiles, the current one on model space; the other shows block `B` when `turned`.
fn app(turned: bool) -> Result<CadApp, Box<dyn Error>> {
    // A second registration in this process is refused and leaves the first.
    let _ = register_pane_relations(PaneRelations { rotation, map: |_, _, _, _| None, centre: |_, _, _, _, _| None });
    let mut s = Session::new();
    s.execute("-vports", &json!({"option": "2"}))?;
    if turned {
        s.execute("line", &json!({"points": [[0, 0], [10, 0]]}))?;
        let line = s.doc()?.model.iter().next().ok_or("no line")?.handle;
        s.execute("block", &json!({"name": "B", "base": [0, 0], "handles": [line.hex()], "keep": "delete"}))?;
        s.state_mut()?.space = Space::Block("B".into());
        s.activate_tile(1)?;
    }
    assert_eq!(s.space(), Space::Model);
    assert_eq!(s.ortho_rotation(), if turned { TURN } else { 0.0 });
    s.settings.dynmode = true;
    s.settings.osmode = 0;
    Ok(CadApp::new(s, Services::default()))
}

fn turned_ucs(app: &mut CadApp) -> R {
    app.session.execute("ucs", &json!({"option": "origin", "origin": [40, -30]}))?;
    app.session.execute("ucs", &json!({"option": "z", "angle": 20}))?;
    Ok(())
}

/// `v` from the first corner along axes turned by `turn`, as a drawing point.
fn at(v: Vec2, turn: f64) -> Vec2 {
    FIRST + v.rotate(turn)
}

/// RECTANG at its other corner, the cursor at [`CURSOR`] and `text` typed.
fn at_corner(app: &mut CadApp, text: &str) -> Result<Frame, Box<dyn Error>> {
    app.session.start("rectang")?;
    app.session.input(Input::Point(FIRST))?;
    let c = at(CURSOR, TURN);
    app.canvas.cursor = Some(c);
    app.session.cursor = c;
    app.cmd.buffer = text.into();
    Ok(cmdline::entry_frame(app).ok_or("the boxes are live")?)
}

/// The text the boxes send for what is typed.
fn sent(app: &CadApp, f: &Frame) -> Option<String> {
    dyninput::parse(&app.cmd.buffer, f).and_then(|e| dyninput::complete(&e, f, app.canvas.cursor?, app.session.last_point))
}

fn vertices(kind: &EntityKind) -> Result<Vec<Vec2>, Box<dyn Error>> {
    match kind {
        EntityKind::LwPolyline(p) => Ok(p.vertices.iter().map(|v| v.p).collect()),
        other => Err(format!("not a rectangle: {other:?}").into()),
    }
}

/// Enter, and the rectangle it draws.
fn enter(app: &mut CadApp) -> Result<Vec<Vec2>, Box<dyn Error>> {
    cmdline::submit(app);
    assert!(app.session.running.is_none(), "RECTANG ended: {:?}", app.session.prompt_text());
    vertices(&app.session.doc()?.model.iter().last().ok_or("nothing drawn")?.kind)
}

fn assert_same(got: &[Vec2], want: &[Vec2], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    assert!(got.iter().zip(want).all(|(a, b)| a.near(*b, 1e-6)), "{what}: {got:?} vs {want:?}");
}

/// The rectangle `size` along axes turned by `turn`.
fn rectangle(size: Vec2, turn: f64) -> Vec<Vec2> {
    [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|v| at(v, turn)).to_vec()
}

#[test]
fn values_ghost_and_corner_run_along_the_turned_tile() -> R {
    let cases = [
        ("40,30", Vec2::new(40.0, 30.0)),
        ("-40,30", Vec2::new(-40.0, 30.0)),
        // One box typed, the other from the cursor.
        ("40,", Vec2::new(40.0, CURSOR.y)),
        (",30", Vec2::new(CURSOR.x, 30.0)),
    ];
    for in_ucs in [false, true] {
        // The base is the last point, or the last point has moved on and `#x,y` is sent.
        for moved in [false, true] {
            for (text, size) in cases {
                let what = format!("{text}, turned UCS {in_ucs}, last point moved {moved}");
                let mut app = app(true)?;
                if in_ucs {
                    turned_ucs(&mut app)?;
                }
                let f = at_corner(&mut app, text)?;
                if moved {
                    app.session.last_point = Vec2::new(-500.0, 900.0);
                }
                let (x, y) = f.live(Format::Cartesian, at(CURSOR, TURN));
                assert!(Vec2::new(x, y).near(CURSOR, 1e-9), "{what}: live {x}, {y}");
                let e = dyninput::parse(text, &f).ok_or("an entry")?;
                // Tab locks the second value, which pins the ghost to the typed point.
                let held = dyninput::constrain(&e, &f, at(CURSOR, TURN), e.second_value().is_some());
                assert!(held.near(at(size, TURN), 1e-9), "{what}: held {held:?}");
                let ghost = app.session.preview(held);
                let ghost = vertices(&ghost.first().ok_or("no ghost")?.kind)?;
                assert_eq!(sent(&app, &f).ok_or("sent")?.starts_with('#'), moved, "{what}");
                let got = enter(&mut app)?;
                assert_same(&got, &ghost, &what);
                assert_same(&got, &rectangle(size, TURN), &what);
            }
        }
    }
    Ok(())
}

#[test]
fn explicit_forms_polar_and_absolute_entries_stay_in_the_ucs() -> R {
    let ucs = 20f64.to_radians();
    // An angle typed after `<` is the UCS's: the boxes, the ghost and the corner agree on it.
    for moved in [false, true] {
        let mut app = app(true)?;
        turned_ucs(&mut app)?;
        let f = at_corner(&mut app, "40<70")?;
        if moved {
            app.session.last_point = Vec2::new(-500.0, 900.0);
        }
        let want = FIRST + Vec2::from_angle(ucs + 70f64.to_radians()) * 40.0;
        let e = dyninput::parse("40<70", &f).ok_or("an entry")?;
        assert!(dyninput::constrain(&e, &f, at(CURSOR, TURN), true).near(want, 1e-9));
        let (d, a) = f.live(Format::Polar, want);
        assert!((d - 40.0).abs() < 1e-9 && (a - 70f64.to_radians()).abs() < 1e-9, "{d} {a}");
        assert!(enter(&mut app)?.iter().any(|p| p.near(want, 1e-6)));
    }
    // `#` and `*` go through as typed: a UCS point and a world point.
    for (text, want) in [("#150,260", Vec2::new(40.0, -30.0) + Vec2::new(150.0, 260.0).rotate(ucs)), ("*150,260", Vec2::new(150.0, 260.0))] {
        let mut app = app(true)?;
        turned_ucs(&mut app)?;
        let f = at_corner(&mut app, text)?;
        assert_eq!(sent(&app, &f), None);
        assert!(enter(&mut app)?.iter().any(|p| p.near(want, 1e-6)), "{text}");
    }
    // DYNPICOORDS absolute: UCS coordinates.
    let mut app = app(true)?;
    app.session.settings.dynpi_absolute = true;
    let f = at_corner(&mut app, "150,260")?;
    let c = at(CURSOR, TURN);
    assert_eq!(f.live(Format::Cartesian, c), (c.x, c.y));
    assert_eq!(sent(&app, &f).as_deref(), Some("#150,260"));
    assert!(enter(&mut app)?.iter().any(|p| p.near(Vec2::new(150.0, 260.0), 1e-6)));
    Ok(())
}

#[test]
fn an_unturned_tile_and_other_prompts_send_what_they_did() -> R {
    let other_last = Vec2::new(-500.0, 900.0);
    let check = |app: &mut CadApp, f: &Frame| {
        assert_eq!(f.corner_turn, 0.0);
        assert_eq!(sent(app, f).as_deref(), Some("@40,30"));
        app.session.last_point = other_last;
        assert_eq!(sent(app, f).as_deref(), Some("#140,230"));
    };
    // An unturned tile.
    let mut plain = app(false)?;
    let f = at_corner(&mut plain, "40,30")?;
    check(&mut plain, &f);
    // The turned tile with UCS align off.
    let mut world = app(true)?;
    world.session.set_world_ortho(true);
    let f = at_corner(&mut world, "40,30")?;
    check(&mut world, &f);
    // LINE's second point in the turned tile.
    let mut line = app(true)?;
    line.session.start("line")?;
    line.session.input(Input::Point(FIRST))?;
    line.canvas.cursor = Some(at(CURSOR, TURN));
    line.cmd.buffer = "40,30".into();
    let f = cmdline::entry_frame(&line).ok_or("the boxes are live")?;
    check(&mut line, &f);
    Ok(())
}
