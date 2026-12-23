//! Pane relations (LAMB T323) on imported fixtures: the rotation a plan tile takes for a section in
//! another tile, where the active tile's point lands in the others (the crosshair), and the
//! camera-lock centre, and PANELOCK driving it. Tiles come from `-vports`, each showing a view through EDITVIEW.
//!
//! The command and relation registries are process-global, so registration goes through one `Once`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Once;

use cadcraft_doc::Space;
use cadcraft_engine::panes::PaneMap;
use cadcraft_engine::{Input, Session, View, register_command_provider};
use cadcraft_geom::Vec2;
use lamb_cadcraft::{DrawingProject, commands, panes, project_to_drawing, read_document, register_providers, view_block_name, write_document};
use lamb_core::derivation::projection::{Uz, plan_global_to_local_xy, plan_local_to_global_xy, vertical_local_to_uz, vertical_uz_to_local};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::geometry::Point2;
use lamb_core::geometry::transform2d::Transform2D;
use lamb_core::model::{AnyView, Id, Placement, Project};
use lamb_core::persistence::files_to_project;
use serde_json::json;

type R = Result<(), Box<dyn std::error::Error>>;

const EPS: f64 = 1e-9;

fn load(name: &str) -> Result<Project, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb").join(format!("{name}.lamb.json"));
    let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(files_to_project(&files).map_err(|e| format!("{e:?}"))?)
}

static REGISTER: Once = Once::new();

fn register() {
    REGISTER.call_once(|| {
        register_command_provider(commands).expect("register LAMB commands");
        register_providers().expect("register LAMB providers");
    });
}

/// The fixture opened in a session with `tiles` model tiles; the plan view and the vertical views
/// (with their cut lines' plan-local start and end), in document order.
struct Fixture {
    s: Session,
    plan: Id,
    secs: Vec<(Id, Point2, Point2)>,
}

fn open(name: &str, tiles: u32) -> Result<Fixture, Box<dyn std::error::Error>> {
    register();
    let (d, _, _) = project_to_drawing(&load(name)?)?;
    let doc = read_document(&d)?;
    let mut plan = None;
    let mut secs = Vec::new();
    for v in &doc.views {
        match v {
            AnyView::Plan(_) => plan = Some(v.id()),
            AnyView::Vertical(_) => {
                let dp = DrawingProject::new(&d)?;
                let cut = dp.view(v.id()).and_then(|r| r.cut_line()).ok_or("no cut line")?;
                secs.push((v.id(), cut.start, cut.segments[0].to));
            }
            AnyView::Detail(_) => {}
        }
    }
    let mut s = Session::new();
    s.open_drawing(d, name, None);
    s.execute("-vports", &json!({"option": tiles.to_string()}))?;
    assert_eq!(s.model_tiles().len(), tiles as usize);
    Ok(Fixture { s, plan: plan.ok_or("no plan")?, secs })
}

fn show(s: &mut Session, tile: usize, view: Id) -> R {
    s.activate_tile(tile)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    assert_eq!(s.space(), Space::Block(view_block_name(view)));
    Ok(())
}

fn close(a: Vec2, b: Vec2) -> bool {
    (a.x - b.x).abs() < EPS && (a.y - b.y).abs() < EPS
}

/// A vertical view's local point at (u, z).
fn uz_local(s: &Session, view: Id, u: f64, z: f64) -> Result<Vec2, Box<dyn std::error::Error>> {
    let dp = DrawingProject::new(s.doc()?)?;
    let p = vertical_uz_to_local(&dp.view(view).ok_or("no view")?, Uz { u, z });
    Ok(Vec2::new(p.x, p.y))
}

fn uz_of(s: &Session, view: Id, p: Vec2) -> Result<Uz, Box<dyn std::error::Error>> {
    let dp = DrawingProject::new(s.doc()?)?;
    Ok(vertical_local_to_uz(&dp.view(view).ok_or("no view")?, Point2 { x: p.x, y: p.y }))
}

#[test]
fn rotated_section_turns_the_plan_tile() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 0, f.plan)?;
    show(&mut f.s, 1, sec)?;
    let want = (b.y - a.y).atan2(b.x - a.x);
    assert!(want.abs() > 0.1, "the fixture's cut line is not axis-aligned");
    let r = f.s.tile_rotations();
    assert_eq!(r.len(), 2);
    assert!((r[0] - want).abs() < EPS, "plan tile rotation {} vs cut direction {want}", r[0]);
    assert_eq!(r[1], 0.0, "the section tile does not rotate");
    // Same answer with the plan tile current: it falls back to the first related tile.
    f.s.activate_tile(0)?;
    let r = f.s.tile_rotations();
    assert!((r[0] - want).abs() < EPS && r[1] == 0.0, "{r:?}");
    Ok(())
}

#[test]
fn crosshairs_and_centre_on_u_wall() -> R {
    let mut f = open("u-wall-two-sections", 3)?;
    let ((sa, a0, a1), (sb, _, _)) = (f.secs[0], f.secs[1]);
    let plan = f.plan;
    // Tile 0 = section A, tile 1 = plan, tile 2 stays Model, then section A current.
    show(&mut f.s, 1, plan)?;
    show(&mut f.s, 0, sa)?;
    assert_eq!(f.s.tile_spaces()[2], Space::Model);

    // Section A point -> a point on the plan's cut line, u along it; the Model tile has none.
    let (u, z) = (1234.5, 678.0);
    let p = uz_local(&f.s, sa, u, z)?;
    let c = f.s.tile_crosshairs(p);
    assert_eq!(c.len(), 3);
    assert_eq!(c[0], None, "no crosshair in the current tile");
    assert_eq!(c[2], None, "a Model tile relates to nothing");
    let Some(PaneMap::Point(q)) = c[1] else { return Err(format!("plan crosshair {:?}", c[1]).into()) };
    let len = (a1.x - a0.x).hypot(a1.y - a0.y);
    let along = Vec2::new(a0.x + (a1.x - a0.x) * u / len, a0.y + (a1.y - a0.y) * u / len);
    assert!(close(q, along), "{q:?} vs {along:?} on the cut line");

    // Section B in tile 2: section A -> B lands where the cut lines cross, at the same z.
    show(&mut f.s, 2, sb)?;
    f.s.activate_tile(0)?;
    assert_eq!(f.s.space(), Space::Block(view_block_name(sa)));
    let c = f.s.tile_crosshairs(p);
    let Some(PaneMap::Point(qb)) = c[2] else { return Err(format!("section B crosshair {:?}", c[2]).into()) };
    let uzb = uz_of(&f.s, sb, qb)?;
    assert!((uzb.z - z).abs() < EPS, "z carried: {} vs {z}", uzb.z);
    // u in B = where A's cut line crosses B's: both lines here are axis-aligned through (5000, 2500).
    let cross = Vec2::new(5000.0, 2500.0);
    let (_, b0, b1) = f.secs[1];
    let blen = (b1.x - b0.x).hypot(b1.y - b0.y);
    let ub = ((cross.x - b0.x) * (b1.x - b0.x) + (cross.y - b0.y) * (b1.y - b0.y)) / blen;
    assert!((uzb.u - ub).abs() < EPS, "u at the crossing: {} vs {ub}", uzb.u);

    // Plan current: a plan point -> a vertical line in each section, at the point's u.
    f.s.activate_tile(1)?;
    let pp = Vec2::new(5000.0, 1000.0);
    let c = f.s.tile_crosshairs(pp);
    assert_eq!(c[1], None);
    for (tile, (sec, s0, s1)) in [(0, f.secs[0]), (2, f.secs[1])] {
        let Some(PaneMap::Line { through, dir }) = c[tile] else { return Err(format!("tile {tile}: {:?}", c[tile]).into()) };
        assert!(close(dir, Vec2::new(0.0, 1.0)), "vertical line in tile {tile}: {dir:?}");
        let slen = (s1.x - s0.x).hypot(s1.y - s0.y);
        let u = ((pp.x - s0.x) * (s1.x - s0.x) + (pp.y - s0.y) * (s1.y - s0.y)) / slen;
        assert!((uz_of(&f.s, sec, through)?.u - u).abs() < EPS, "tile {tile} line at u {u}");
    }

    // Camera lock, plan -> section A: u from the plan point, z kept from the previous centre.
    let d = f.s.doc()?;
    let prev = uz_local(&f.s, sa, 50.0, 2222.0)?;
    let (pspace, aspace) = (Space::Block(view_block_name(plan)), Space::Block(view_block_name(sa)));
    let got = panes::centre(d, &pspace, pp, &aspace, prev).ok_or("no centre")?;
    let uz = uz_of(&f.s, sa, got)?;
    assert!((uz.z - 2222.0).abs() < EPS, "z kept: {}", uz.z);
    let u = ((pp.x - a0.x) * (a1.x - a0.x) + (pp.y - a0.y) * (a1.y - a0.y)) / len;
    assert!((uz.u - u).abs() < EPS, "u from the plan point: {} vs {u}", uz.u);
    assert_eq!(panes::centre(d, &Space::Model, pp, &aspace, prev), None, "Model relates to nothing");
    // Plan <-> section are unrelated for rotation the other way round, and Model never rotates.
    assert_eq!(panes::rotation(d, &aspace, &pspace), None);
    assert_eq!(panes::rotation(d, &Space::Model, &aspace), None);
    Ok(())
}

/// A plan above the fixture's, placed with a turn and a shift of its own.
fn turned_upper(f: &mut Fixture) -> Result<Id, Box<dyn std::error::Error>> {
    let r = f.s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": f.plan.0, "floorToFloorMm": 3000 }))?;
    let up = Id(r["viewId"].as_u64().ok_or("no upper plan")?);
    let mut doc = read_document(f.s.doc()?)?;
    for v in &mut doc.views {
        if let AnyView::Plan(p) = v
            && p.id == up
            && let Some(Placement::Plan { transform, .. }) = &mut p.placement
        {
            *transform = Transform2D { origin_x: 1700.0, origin_y: -4300.0, rotation: 0.4 };
        }
    }
    write_document(f.s.doc_mut()?, &doc)?;
    Ok(up)
}

/// LAMB T765: two sections on different plans meet at their crossing, at the same z, both ways; a
/// camera centre shares only z.
#[test]
fn crossing_sections_on_different_plans_map_to_each_other() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    let up = turned_upper(&mut f)?;
    // Across `sec` at u 700, from 400 on one side to 900 on the other: the crossing is at u 400 of it.
    let (from, to) = {
        let dp = DrawingProject::new(f.s.doc()?)?;
        let (host, upper) = (dp.view(f.plan).ok_or("no host")?, dp.view(up).ok_or("no upper")?);
        let len = (b.x - a.x).hypot(b.y - a.y);
        let c = Point2 { x: (b.x - a.x) / len, y: (b.y - a.y) / len };
        let at = |u: f64, n: f64| -> Result<Point2, String> {
            let g = plan_local_to_global_xy(&host, Point2 { x: a.x + c.x * u - c.y * n, y: a.y + c.y * u + c.x * n })?;
            plan_global_to_local_xy(&upper, g)
        };
        (at(700.0, -400.0)?, at(700.0, 900.0)?)
    };
    let cut = json!({ "name": "X", "hostViewId": up.0, "cutFrom": {"x": from.x, "y": from.y}, "cutTo": {"x": to.x, "y": to.y} });
    let other = Id(f.s.execute("newsectionline", &cut)?["viewId"].as_u64().ok_or("no section")?);
    let d = f.s.doc()?;
    let (sect, across) = (Space::Block(view_block_name(sec)), Space::Block(view_block_name(other)));
    for (from, to, (vf, vt), want) in [(&sect, &across, (sec, other), 400.0), (&across, &sect, (other, sec), 700.0)] {
        let p = uz_local(&f.s, vf, 123.0, 678.0)?;
        let Some(PaneMap::Point(q)) = panes::map(d, from, to, p) else { return Err("not a point".into()) };
        let uz = uz_of(&f.s, vt, q)?;
        assert!((uz.u - want).abs() < 1e-6 && (uz.z - 678.0).abs() < 1e-6, "{uz:?}, want u {want}");
        let c = panes::centre(d, from, p, to, uz_local(&f.s, vt, 50.0, 2222.0)?).ok_or("no centre")?;
        let uz = uz_of(&f.s, vt, c)?;
        assert!((uz.u - 50.0).abs() < 1e-6 && (uz.z - 678.0).abs() < 1e-6, "z shared, u kept: {uz:?}");
    }
    Ok(())
}

/// LAMB T602: a section relates to every placed plan, through its own host's cut line.
#[test]
fn a_plan_that_does_not_host_the_section_turns_and_maps_too() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    let up = turned_upper(&mut f)?;
    show(&mut f.s, 0, up)?;
    show(&mut f.s, 1, sec)?;

    let (host, upper, sect) = (Space::Block(view_block_name(f.plan)), Space::Block(view_block_name(up)), Space::Block(view_block_name(sec)));
    let d = f.s.doc()?;
    let turn = panes::rotation(d, &upper, &sect).ok_or("the upper plan does not turn")?;
    assert!((f.s.tile_rotations()[0] - turn).abs() < EPS);
    let host_turn = panes::rotation(d, &host, &sect).ok_or("the host does not turn")?;
    assert!((turn - host_turn).abs() > 0.1, "the two placements differ");
    assert_eq!(panes::rotation(d, &sect, &upper), None, "a section never turns");
    assert_eq!(panes::rotation(d, &upper, &host), None, "plans do not turn for each other");

    let dp = DrawingProject::new(d)?;
    let (vh, vu) = (dp.view(f.plan).ok_or("no host")?, dp.view(up).ok_or("no upper")?);
    let global = |v, p: Vec2| plan_local_to_global_xy(v, Point2 { x: p.x, y: p.y });
    let point = |to: &Space, p: Vec2| match panes::map(d, &sect, to, p) {
        Some(PaneMap::Point(q)) => Ok(q),
        other => Err(format!("{other:?}")),
    };
    // Two section points: the same global XY through either plan, on the cut line.
    let (u0, u1) = (350.0, 1234.5);
    let (p0, p1) = (uz_local(&f.s, sec, u0, 678.0)?, uz_local(&f.s, sec, u1, -90.0)?);
    let (q0, q1) = (point(&upper, p0)?, point(&upper, p1)?);
    let len = (b.x - a.x).hypot(b.y - a.y);
    for (u, p, q) in [(u0, p0, q0), (u1, p1, q1)] {
        let on_cut = global(&vh, Vec2::new(a.x + (b.x - a.x) * u / len, a.y + (b.y - a.y) * u / len))?;
        let (gh, gu) = (global(&vh, point(&host, p)?)?, global(&vu, q)?);
        assert!((gu.x - on_cut.x).hypot(gu.y - on_cut.y) < 1e-6, "{gu:?} vs {on_cut:?}");
        assert!((gh.x - gu.x).hypot(gh.y - gu.y) < 1e-6, "{gh:?} vs {gu:?}");
    }
    // The cut's direction in the upper plan's own space is what the tile turns by.
    assert!(((q1.y - q0.y).atan2(q1.x - q0.x) - turn).abs() < 1e-9, "the cut reads horizontal, u to the right");
    // And back: that plan point is the vertical line at its u in the section.
    let Some(PaneMap::Line { through, .. }) = panes::map(d, &upper, &sect, q1) else { return Err("no line".into()) };
    assert!((uz_of(&f.s, sec, through)?.u - u1).abs() < 1e-6);
    Ok(())
}

#[test]
fn panelock_recentres_the_section_tile() -> R {
    let mut f = open("u-wall-two-sections", 2)?;
    let (sa, a0, a1) = f.secs[0];
    let plan = f.plan;
    show(&mut f.s, 0, plan)?;
    show(&mut f.s, 1, sa)?;
    f.s.activate_tile(0)?;
    assert!(!f.s.panes_locked(), "off by default");
    let r = f.s.execute("panelock", &json!({}))?;
    assert_eq!(r["on"], json!(true));
    assert_eq!(r["message"], json!("<Pane lock on>"));

    let prev = f.s.model_tiles()[1].view;
    let z_prev = uz_of(&f.s, sa, prev.center)?.z;
    let pc = Vec2::new(4321.0, 1500.0);
    assert!(f.s.state_mut()?.set_view(View { center: pc, height: 3000.0, twist: 0.0 }));
    let tiles = f.s.model_tiles();
    let got = tiles[1].view;
    let uz = uz_of(&f.s, sa, got.center)?;
    let len = (a1.x - a0.x).hypot(a1.y - a0.y);
    let u = ((pc.x - a0.x) * (a1.x - a0.x) + (pc.y - a0.y) * (a1.y - a0.y)) / len;
    assert!((uz.u - u).abs() < EPS, "u from the plan centre: {} vs {u}", uz.u);
    assert!((uz.z - z_prev).abs() < EPS, "z kept: {} vs {z_prev}", uz.z);
    let fh = |i: usize| tiles[i].max.y - tiles[i].min.y;
    assert!((got.height - 3000.0 * fh(1) / fh(0)).abs() < EPS, "scaled height {}", got.height);

    // Off: tile 1 no longer follows.
    let r = f.s.execute("panelock", &json!({}))?;
    assert_eq!(r["on"], json!(false));
    assert_eq!(r["message"], json!("<Pane lock off>"));
    f.s.state_mut()?.set_view(View { center: Vec2::new(100.0, 200.0), height: 500.0, twist: 0.0 });
    assert_eq!(f.s.model_tiles()[1].view, got);

    // Re-tiling keeps the lock.
    f.s.execute("panelock", &json!({"on": true}))?;
    f.s.execute("-vports", &json!({"option": "3", "applyTo": "display"}))?;
    assert_eq!(f.s.model_tiles().len(), 3);
    assert!(f.s.panes_locked(), "re-tiling keeps the lock");
    f.s.activate_tile(1)?;
    assert!(f.s.panes_locked());
    Ok(())
}

#[test]
fn a_level_line_command_starts_over_in_the_view_that_takes_it() -> R {
    let mut f = open("u-wall-two-sections", 3)?;
    let (plan, a, b) = (f.plan, f.secs[0].0, f.secs[1].0);
    f.s.execute("level", &json!({ "mode": "create", "name": "Upper", "floorElevationMm": 1000 }))?;
    for (tile, view) in [(2, plan), (1, b), (0, a)] {
        show(&mut f.s, tile, view)?;
    }
    f.s.start("levelline")?;
    assert!(f.s.move_to_tile(2).is_err(), "LEVELLINE needs a section");
    assert_eq!(f.s.space(), Space::Block(view_block_name(a)), "the plan did not take it");
    assert!(f.s.tile_takes_pick(1), "still waiting: {}", f.s.prompt_text());
    f.s.move_to_tile(1)?;
    assert_eq!(f.s.space(), Space::Block(view_block_name(b)));

    // It works in that section: a pick on its lowest level is given the elevation typed.
    let level =
        read_document(f.s.doc()?)?.levels.iter().map(|l| (l.id, l.floor_elevation.value)).min_by(|x, y| x.1.total_cmp(&y.1)).ok_or("no level")?;
    let at = uz_local(&f.s, b, 0.0, level.1)?;
    f.s.input(Input::Point(at))?;
    assert_eq!(f.s.view_holder(0).as_deref(), Some("LEVELLINE"));
    f.s.input(Input::Point(uz_local(&f.s, b, 0.0, level.1 - 100.0)?))?;
    let now = read_document(f.s.doc()?)?.levels.iter().find(|l| l.id == level.0).map(|l| l.floor_elevation.value).ok_or("level gone")?;
    assert!((now - (level.1 - 100.0)).abs() < 1e-6, "{now}");
    Ok(())
}

/// Snap off everything but ORTHO, so `snap_cursor` answers with ortho alone.
fn ortho_only(s: &mut Session) {
    s.settings.orthomode = true;
    s.settings.osmode = 0;
    s.settings.polarmode = false;
    s.settings.otrack = false;
    s.settings.snapmode = false;
}

fn ortho_at(s: &mut Session, base: Vec2, raw: Vec2) -> Vec2 {
    let q = cadcraft_engine::snap::tracking::CursorQuery {
        base: Some(base),
        deferred: false,
        corner: false,
        aperture: 1e-6,
        tol: 1e-6,
        now: 0.0,
        shift: false,
    };
    s.snap_cursor(raw, &q).point
}

#[test]
fn ortho_follows_the_rotated_plan_tile_and_ucsalign_turns_it_off() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 1, sec)?;
    show(&mut f.s, 0, f.plan)?;
    let want = (b.y - a.y).atan2(b.x - a.x);
    ortho_only(&mut f.s);
    let base = Vec2::new(a.x, a.y);
    let raw = base + Vec2::from_angle(want + 2f64.to_radians()) * 1000.0;
    let on_cut = base + Vec2::from_angle(want) * (1000.0 * 2f64.to_radians().cos());
    assert!((f.s.ortho_rotation() - want).abs() < EPS);
    let p = ortho_at(&mut f.s, base, raw);
    assert!((p - on_cut).len() < 1e-6, "{p:?} vs {on_cut:?}");
    // UCSALIGN off: world X/Y.
    let r = f.s.execute("ucsalign", &json!({"on": false}))?;
    assert_eq!(r["message"], "<UCS align off>");
    assert_eq!(f.s.ortho_rotation(), 0.0);
    assert_eq!(ortho_at(&mut f.s, base, raw), cadcraft_engine::snap::ortho(base, raw));
    // Toggled back on.
    let r = f.s.execute("ucsalign", &json!({}))?;
    assert_eq!(r["on"], true);
    assert!((ortho_at(&mut f.s, base, raw) - on_cut).len() < 1e-6);
    // The section tile current: rotation 0, world behaviour.
    f.s.activate_tile(1)?;
    assert_eq!(f.s.ortho_rotation(), 0.0);
    assert_eq!(ortho_at(&mut f.s, base, raw), cadcraft_engine::snap::ortho(base, raw));
    Ok(())
}

/// The linear rotation of the dimension a DIMLINEAR call just added.
fn last_linear_rotation(s: &Session) -> f64 {
    let h = s.last_dim.expect("a dimension");
    match &s.doc().unwrap().entity(h).unwrap().kind {
        cadcraft_doc::EntityKind::Dimension(d) => match d.kind {
            cadcraft_doc::DimKind::Linear { rotation } => rotation,
            ref other => panic!("not linear: {other:?}"),
        },
        other => panic!("not a dimension: {other:?}"),
    }
}

#[test]
fn dimlinear_measures_in_the_rotated_plan_tile() -> R {
    use cadcraft_engine::Input;
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 1, sec)?;
    show(&mut f.s, 0, f.plan)?;
    let want = (b.y - a.y).atan2(b.x - a.x);
    let (pa, pb) = (Vec2::new(a.x, a.y), Vec2::new(b.x, b.y));
    let mid = (pa + pb) * 0.5 + Vec2::from_angle(want + std::f64::consts::FRAC_PI_2) * 500.0;
    // Interactive, automatic choice: along the cut.
    f.s.start("dimlinear")?;
    for p in [pa, pb, mid] {
        f.s.input(Input::Point(p))?;
    }
    assert!((last_linear_rotation(&f.s) - want).abs() < EPS, "{} vs {want}", last_linear_rotation(&f.s));
    // The parameter form with no rotation chooses the same way.
    f.s.execute("dimlinear", &json!({"p1": [pa.x, pa.y], "p2": [pb.x, pb.y], "at": [mid.x, mid.y]}))?;
    assert!((last_linear_rotation(&f.s) - want).abs() < EPS);
    // Horizontal / Vertical keywords follow the tile.
    f.s.start("dimlinear")?;
    f.s.input(Input::Point(pa))?;
    f.s.input(Input::Point(pb))?;
    f.s.input(Input::Keyword("Horizontal".into()))?;
    f.s.input(Input::Point(mid))?;
    assert!((last_linear_rotation(&f.s) - want).abs() < EPS);
    f.s.start("dimlinear")?;
    f.s.input(Input::Point(pa))?;
    f.s.input(Input::Point(pb))?;
    f.s.input(Input::Keyword("Vertical".into()))?;
    f.s.input(Input::Point(mid))?;
    assert!((last_linear_rotation(&f.s) - (want + std::f64::consts::FRAC_PI_2)).abs() < EPS);
    // UCSALIGN off: world X/Y.
    f.s.execute("ucsalign", &json!({"on": false}))?;
    f.s.start("dimlinear")?;
    f.s.input(Input::Point(pa))?;
    f.s.input(Input::Point(pb))?;
    f.s.input(Input::Keyword("Horizontal".into()))?;
    f.s.input(Input::Point(mid))?;
    assert_eq!(last_linear_rotation(&f.s), 0.0);
    Ok(())
}

#[test]
fn ortho_without_tiles_is_world() -> R {
    register();
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[0, 0], [10, 0]]}))?;
    ortho_only(&mut s);
    assert_eq!(s.ortho_rotation(), 0.0);
    let (base, raw) = (Vec2::new(1.0, 2.0), Vec2::new(30.0, 9.0));
    assert_eq!(ortho_at(&mut s, base, raw), Vec2::new(30.0, 2.0));
    Ok(())
}

#[test]
fn direct_distance_runs_along_the_rotated_cut() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 1, sec)?;
    show(&mut f.s, 0, f.plan)?;
    let want = (b.y - a.y).atan2(b.x - a.x);
    ortho_only(&mut f.s);
    let space = Space::Block(view_block_name(f.plan));
    let before: Vec<_> = f.s.doc()?.space(&space).ok_or("no block")?.iter().map(|e| e.handle).collect();
    f.s.cmdline(&format!("line {},{}", a.x, a.y))?;
    f.s.cursor = Vec2::new(a.x, a.y) + Vec2::from_angle(want + 2f64.to_radians()) * 500.0;
    f.s.cmdline("1000")?;
    f.s.cmdline("")?;
    let d = f.s.doc()?;
    let new: Vec<_> = d.space(&space).ok_or("no block")?.iter().filter(|e| !before.contains(&e.handle)).collect();
    assert_eq!(new.len(), 1);
    let g = new[0].kind.grips();
    let end = Vec2::new(a.x, a.y) + Vec2::from_angle(want) * 1000.0;
    assert!(g.iter().any(|p| (*p - end).len() < 1e-6), "{g:?} vs {end:?}");
    Ok(())
}

/// The corners of the rectangle RECTANG just drew in `space`, given the handles there before.
fn new_rectangle(s: &Session, before: &[cadcraft_doc::Handle]) -> Result<Vec<Vec2>, Box<dyn std::error::Error>> {
    let new: Vec<_> = s.doc()?.space(&s.space()).ok_or("no block")?.iter().filter(|e| !before.contains(&e.handle)).collect();
    assert_eq!(new.len(), 1);
    match &new[0].kind {
        cadcraft_doc::EntityKind::LwPolyline(p) => Ok(p.vertices.iter().map(|v| v.p).collect()),
        other => Err(format!("not a rectangle: {other:?}").into()),
    }
}

/// Runs RECTANG on typed tokens and gives the rectangle's corners.
fn rectangle(s: &mut Session, tokens: &[&str]) -> Result<Vec<Vec2>, Box<dyn std::error::Error>> {
    let before: Vec<_> = s.doc()?.space(&s.space()).ok_or("no block")?.iter().map(|e| e.handle).collect();
    s.start("rectang")?;
    for t in tokens {
        s.cmdline(t)?;
    }
    assert!(s.current_prompt().is_none(), "RECTANG ended");
    new_rectangle(s, &before)
}

/// Four corners from `first`, `w` along `rot` and `h` across it.
fn assert_rectangle(got: &[Vec2], first: Vec2, (w, h): (f64, f64), rot: f64) {
    let want = [Vec2::ZERO, Vec2::new(w, 0.0), Vec2::new(w, h), Vec2::new(0.0, h)].map(|v| first + v.rotate(rot));
    assert_eq!(got.len(), 4);
    for q in want {
        assert!(got.iter().any(|p| (*p - q).len() < 1e-6), "{got:?} vs {want:?}");
    }
}

#[test]
fn rectang_is_square_to_the_rotated_plan_tile() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 1, sec)?;
    show(&mut f.s, 0, f.plan)?;
    let turn = (b.y - a.y).atan2(b.x - a.x);
    assert!(turn.sin().abs() > 0.1 && turn.cos().abs() > 0.1, "the cut is oblique");
    f.s.settings.osmode = 0;
    let first = Vec2::new(100.0, 200.0);
    let at = |v: Vec2| first + v.rotate(turn);

    // Two picks: both are corners, and the rubber band is the rectangle drawn.
    let before: Vec<_> = f.s.doc()?.space(&f.s.space()).ok_or("no block")?.iter().map(|e| e.handle).collect();
    let picked = at(Vec2::new(-700.0, 500.0));
    f.s.start("rectang")?;
    f.s.input(Input::Point(first))?;
    let ghost = f.s.preview(picked);
    f.s.input(Input::Point(picked))?;
    let got = new_rectangle(&f.s, &before)?;
    assert_rectangle(&got, first, (-700.0, 500.0), turn);
    match ghost.iter().map(|e| &e.kind).collect::<Vec<_>>()[..] {
        [cadcraft_doc::EntityKind::LwPolyline(p)] => assert_eq!(p.vertices.iter().map(|v| v.p).collect::<Vec<_>>(), got),
        ref other => panic!("one ghost rectangle: {other:?}"),
    }

    // A typed size, bare or relative, runs along the tile; `#` stays a drawing point.
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "4000,3000"])?, first, (4000.0, 3000.0), turn);
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "@4000,-3000"])?, first, (4000.0, -3000.0), turn);
    let far = at(Vec2::new(600.0, 400.0));
    assert_rectangle(&rectangle(&mut f.s, &["100,200", &format!("#{},{}", far.x, far.y)])?, first, (600.0, 400.0), turn);
    // Area, Dimensions and Center.
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "A", "200000", "L", "500"])?, first, (500.0, 400.0), turn);
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "D", "500", "300", "1,1"])?, first, (500.0, 300.0), turn);
    let low = at(Vec2::new(-400.0, -300.0));
    assert_rectangle(&rectangle(&mut f.s, &["CE", "100,200", "400,300"])?, low, (800.0, 600.0), turn);

    // The Rotation option adds to the tile's; only it is remembered. A picked angle is the side's.
    let own = 20f64.to_radians();
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "R", "20", "D", "500", "300", "1,100"])?, first, (500.0, 300.0), turn + own);
    assert!((f.s.last_used.rectang.rotation - own).abs() < EPS);
    let before: Vec<_> = f.s.doc()?.space(&f.s.space()).ok_or("no block")?.iter().map(|e| e.handle).collect();
    f.s.start("rectang")?;
    f.s.input(Input::Point(first))?;
    f.s.input(Input::Keyword("Rotation".into()))?;
    f.s.input(Input::Point(first + Vec2::from_angle(turn + 2.0 * own) * 50.0))?;
    assert!((f.s.last_used.rectang.rotation - 2.0 * own).abs() < EPS);
    f.s.input(Input::Point(first + Vec2::new(500.0, 300.0).rotate(turn + 2.0 * own)))?;
    assert_rectangle(&new_rectangle(&f.s, &before)?, first, (500.0, 300.0), turn + 2.0 * own);
    f.s.last_used.rectang.rotation = 0.0;

    // The parameter form's rotation is absolute.
    let before: Vec<_> = f.s.doc()?.space(&f.s.space()).ok_or("no block")?.iter().map(|e| e.handle).collect();
    f.s.execute("rectang", &json!({"p1": [100, 200], "p2": [500, 600]}))?;
    assert_rectangle(&new_rectangle(&f.s, &before)?, first, (400.0, 400.0), 0.0);

    // The section's tile is not turned: square to its X/Y, and a bare `x,y` is a drawing point.
    f.s.activate_tile(1)?;
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "4000,3000"])?, first, (3900.0, 2800.0), 0.0);

    // UCS align off in the turned tile: the same.
    f.s.activate_tile(0)?;
    f.s.execute("ucsalign", &json!({"on": false}))?;
    assert_rectangle(&rectangle(&mut f.s, &["100,200", "4000,3000"])?, first, (3900.0, 2800.0), 0.0);
    Ok(())
}

#[test]
fn typed_corner_sizes_leave_scripts_and_other_prompts_alone() -> R {
    let mut f = open("t76-rotated-section", 2)?;
    let (sec, a, b) = f.secs[0];
    show(&mut f.s, 1, sec)?;
    show(&mut f.s, 0, f.plan)?;
    let turn = (b.y - a.y).atan2(b.x - a.x);
    let space = f.s.space();
    let before: Vec<_> = f.s.doc()?.space(&space).ok_or("no block")?.iter().map(|e| e.handle).collect();
    // LINE's second point is a drawing point, typed as ever.
    f.s.cmdline("line 100,200")?;
    f.s.cmdline("4000,3000")?;
    f.s.cmdline("")?;
    let d = f.s.doc()?;
    let line = d.space(&space).ok_or("no block")?.iter().find(|e| !before.contains(&e.handle)).ok_or("no line")?;
    assert!(line.kind.grips().iter().any(|p| (*p - Vec2::new(4000.0, 3000.0)).len() < 1e-6));
    // A script's corner is the drawing point it names.
    let before: Vec<_> = d.space(&space).ok_or("no block")?.iter().map(|e| e.handle).collect();
    f.s.script("rectang 100,200 4000,3000")?;
    let size = Vec2::new(3900.0, 2800.0).rotate(-turn);
    assert_rectangle(&new_rectangle(&f.s, &before)?, Vec2::new(100.0, 200.0), (size.x, size.y), turn);
    Ok(())
}

/// A cursor query for tracking (T766): a 1 mm aperture, `now` seconds.
fn cursor(now: f64) -> cadcraft_engine::snap::tracking::CursorQuery {
    cadcraft_engine::snap::tracking::CursorQuery { base: None, deferred: false, corner: false, aperture: 1.0, tol: 0.5, now, shift: false }
}

fn tracking_only(s: &mut Session) {
    use cadcraft_engine::snap::mode;
    s.settings.osmode = mode::END | mode::INT | mode::EXT;
    (s.settings.otrack, s.settings.orthomode, s.settings.polarmode, s.settings.snapmode) = (true, false, false, false);
}

/// The lines points of other views send into the view the cursor was last in.
fn crossing_count(s: &Session) -> usize {
    let cfg = cadcraft_engine::snap::tracking::TrackConfig::new(&s.settings, 0.0);
    s.tracking.paths(&cfg, None).iter().filter(|p| p.cross.is_some()).count()
}

#[test]
fn a_plan_corner_lines_up_a_point_in_the_section() -> R {
    let mut f = open("u-wall-two-sections", 3)?;
    let (plan, sec) = (f.plan, f.secs[0].0);
    // Well clear of the building: a line in the plan, and a level line in the section over its end.
    show(&mut f.s, 1, plan)?;
    let corner = Vec2::new(5300.0, -30000.0);
    f.s.execute("line", &json!({ "points": [[corner.x, corner.y], [corner.x + 700.0, corner.y - 300.0]] }))?;
    let Some(PaneMap::Line { through, .. }) = panes::map(f.s.doc()?, &f.s.space(), &Space::Block(view_block_name(sec)), corner) else {
        return Err("a plan point is a line in the section".into());
    };
    let u = uz_of(&f.s, sec, through)?.u;
    show(&mut f.s, 0, sec)?;
    let (l, r) = (uz_local(&f.s, sec, u - 400.0, 17000.0)?, uz_local(&f.s, sec, u + 600.0, 17000.0)?);
    f.s.execute("line", &json!({ "points": [[l.x, l.y], [r.x, r.y]] }))?;
    tracking_only(&mut f.s);

    // LINE has no point yet: rest on the plan's corner with the section current.
    f.s.start("line")?;
    for now in [0.0, 1.0] {
        let c = f.s.snap_cursor_in_tile(1, corner + Vec2::new(0.2, 0.2), &cursor(now));
        assert!(c.snap.is_some() && close(c.point, corner));
    }
    assert_eq!((f.s.tracking.acquired.len(), f.s.tracking.other.len()), (0, 1));

    let c = f.s.snap_cursor(uz_local(&f.s, sec, u + 0.3, 15000.0)?, &cursor(2.0));
    let got = uz_of(&f.s, sec, c.point)?;
    assert!((got.u - u).abs() < 1e-6 && (got.z - 15000.0).abs() < 1e-6, "{got:?} for u {u}");
    assert_eq!(crossing_count(&f.s), 1);
    let c = f.s.snap_cursor(uz_local(&f.s, sec, u + 0.3, 17000.4)?, &cursor(3.0));
    let got = uz_of(&f.s, sec, c.point)?;
    assert!((got.u - u).abs() < 1e-6 && (got.z - 17000.0).abs() < 1e-6, "on both: {got:?}");
    assert_eq!(c.track.and_then(|t| t.object), Some("Intersection"));

    // Where the line passes z = 0 is no special place on it.
    let c = f.s.snap_cursor(uz_local(&f.s, sec, u + 0.3, 0.1)?, &cursor(4.0));
    assert!(c.snap.is_some() || (uz_of(&f.s, sec, c.point)?.u - u).abs() < 1e-6, "{c:?}");

    // OTRACK off: none.
    f.s.settings.otrack = false;
    f.s.snap_cursor(uz_local(&f.s, sec, u + 0.3, 15000.0)?, &cursor(5.0));
    assert_eq!(crossing_count(&f.s), 0);
    f.s.tracking.clear();
    assert!(f.s.tracking.acquired.is_empty() && f.s.tracking.other.is_empty());
    Ok(())
}

#[test]
fn a_section_corner_lines_up_a_point_in_the_plan() -> R {
    let mut f = open("t76-rotated-section", 3)?;
    let (plan, (sec, a, b)) = (f.plan, f.secs[0]);
    show(&mut f.s, 1, plan)?;
    show(&mut f.s, 0, sec)?;
    // A sloped line, so its end has a heading of its own (EXT).
    let (p, q) = (uz_local(&f.s, sec, 1234.5, 17000.0)?, uz_local(&f.s, sec, 2000.0, 18000.0)?);
    f.s.execute("line", &json!({ "points": [[p.x, p.y], [q.x, q.y]] }))?;
    tracking_only(&mut f.s);
    f.s.start("line")?;
    for now in [0.0, 1.0] {
        f.s.snap_cursor(p + Vec2::new(0.2, 0.2), &cursor(now));
    }
    assert_eq!(f.s.tracking.acquired.len(), 1);

    let len = (b.x - a.x).hypot(b.y - a.y);
    let along = Vec2::new((b.x - a.x) / len, (b.y - a.y) / len);
    let square = Vec2::new(-along.y, along.x);
    let on_cut = Vec2::new(a.x, a.y) + along * 1234.5;
    let want = on_cut + square * 40000.0;
    // Before the click that takes LINE to the plan, and after it.
    let before = f.s.snap_cursor_in_tile(1, want + along * 0.3, &cursor(2.0));
    assert!(before.point.dist(want) < 1e-6, "{:?} vs {want:?}", before.point);
    assert_eq!(f.s.tracking.acquired.len(), 1, "still the section's");
    f.s.move_to_tile(1)?;
    assert_eq!((f.s.tracking.acquired.len(), f.s.tracking.other.len()), (0, 1));
    let after = f.s.snap_cursor(want + along * 0.3, &cursor(3.0));
    assert_eq!(after.point, before.point);
    // Along the cut and square to it; the sloped end adds no third line.
    assert_eq!(crossing_count(&f.s), 2);
    f.s.input(Input::Point(after.point))?;
    assert!(f.s.last_point.dist(want) < 1e-6);

    // Model space relates to nothing.
    f.s.cancel();
    f.s.start("line")?;
    f.s.move_to_tile(2)?;
    f.s.snap_cursor(Vec2::new(10.0, 10.0), &cursor(4.0));
    assert_eq!((f.s.tracking.other.len(), crossing_count(&f.s)), (1, 0));
    Ok(())
}
