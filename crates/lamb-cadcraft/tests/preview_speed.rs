//! The live preview of travelling lines in a large project (LAMB T782): how long one cursor move
//! takes ([`dragging_a_linked_wall_keeps_up`], ignored, run in release), and that nothing it keeps
//! from one move to the next is ever stale.
//!
//! ```text
//! cargo test --release -p lamb-cadcraft --test preview_speed -- --ignored --nocapture
//! ```
//! `LAMB_SPEED_MOVES` (200) and `LAMB_SPEED_ROUNDS` (3) set how much is measured of a drag;
//! `LAMB_SPEED_PICKS` (5) how often a wall is then picked up and placed, split by observer.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cadcraft_color::Rgb;
use cadcraft_doc::{Common, Drawing, EntityKind, Handle, Line, Space};
use cadcraft_engine::{AfterCommand, Input, Session};
use cadcraft_geom::{Vec2, Vec3};
use cadcraft_render::{Kind, Options, overlays};
use lamb_cadcraft::schedule::{elevation_marks, opening_rows, plan_marks};
use lamb_cadcraft::schema::annotation_block_name;
use lamb_cadcraft::{
    DrawingProject, DrawingProjectMut, commands, install, lamb_overlay, project_to_drawing, read_document, travel_box_observer, view_block_name,
    write_document,
};
use lamb_core::derivation::linking::link_still_coincides;
use lamb_core::derivation::markers::compute_link_markers_for_view;
use lamb_core::derivation::read::{EntityRef, ProjectRead, SegmentLink, ViewRef};
use lamb_core::derivation::travel::{SegmentMove, travel_faces};
use lamb_core::derivation::write::ProjectWrite;
use lamb_core::geometry::{Point2, Polyline2};
use lamb_core::model::{DrawingLayer, Id, Level, LinkRecord, Project, ProjectDefaults};
use serde_json::{Value, json};

type T<X> = Result<X, Box<dyn std::error::Error>>;
type R = T<()>;

/// The preview is process-global: one test at a time.
static PREVIEW: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ------------------------------------------------------------------------------- the fixture --

const STOREY: f64 = 3000.0;
const CUT: f64 = 1200.0;
const COLUMN: f64 = 6000.0;
const ROW: f64 = 5000.0;
/// The id of the lowest floor's level.
const LEVEL: usize = 900;
const ROOM: (f64, f64) = (4200.0, 4000.0);

/// `floors` plans P0.. of `columns` x `rows` rooms, each a closed wall outline, the same on every
/// floor. Rows are shifted along X, so no two walls share a place in an elevation. Each wall a
/// section S0.. or an elevation E0.. shows is one full-height line there, linked where it crosses
/// each floor.
struct Size {
    floors: usize,
    columns: usize,
    rows: usize,
    /// One along each row, then one along each column.
    sections: usize,
    /// One in front of each row, then as many again as asked, 100 further out.
    elevations: usize,
    /// Lines in model space.
    objects: usize,
    /// Every room this much further right.
    shift: f64,
    /// A partition across every room, with a door and a window in it, and a level for every floor.
    openings: bool,
}

const LARGE: Size = Size { floors: 8, columns: 15, rows: 10, sections: 12, elevations: 12, objects: 50_000, shift: 0.0, openings: false };
const SMALL: Size = Size { floors: 3, columns: 3, rows: 2, sections: 3, elevations: 2, objects: 10, shift: 0.0, openings: false };

impl Size {
    /// The lower left corner of a room.
    fn corner(&self, column: usize, row: usize) -> (f64, f64) {
        (column as f64 * COLUMN + row as f64 * 173.0 + self.shift, row as f64 * ROW)
    }

    fn vertical(&self, i: usize) -> Value {
        let (name, intent, from, to) = if i < self.sections {
            let (from, to) = if i < self.rows {
                let y = i as f64 * ROW + 2000.0;
                ([-1000.0, y], [self.columns as f64 * COLUMN + 3000.0, y])
            } else {
                let x = (i - self.rows) as f64 * COLUMN + 3000.0;
                ([x, -1000.0], [x, self.rows as f64 * ROW])
            };
            (format!("S{i}"), "section", from, to)
        } else {
            let e = i - self.sections;
            let y = (e % self.rows) as f64 * ROW - 500.0 + 100.0 * (e / self.rows) as f64;
            let (from, to) = ([-1000.0, y], [self.columns as f64 * COLUMN + 3000.0, y]);
            // Behind its row instead, looking at the side the partitions' marks are on.
            let (from, to) = if self.openings { ([to[0], y + ROW], [from[0], y + ROW]) } else { (from, to) };
            (format!("E{e}"), "elevation", from, to)
        };
        json!({"id": 101 + i, "kind": "vertical", "intent": intent, "name": name, "entities": [], "placement": {"kind": "vertical",
            "hostViewId": 1, "transform": ident(), "cutLine": outline(&[from, to])}})
    }

    /// The lines of a room's partition, by layer: two faces 100 apart, clear of the room's own walls,
    /// broken by a door and a window.
    fn partition(&self, column: usize, row: usize) -> Vec<(&'static str, [[f64; 2]; 2])> {
        let (x, y) = self.corner(column, row);
        let at = |a: f64, b: f64, dy: f64| [[x + a, y + 1000.0 + dy], [x + b, y + 1000.0 + dy]];
        let faces =
            [0.0, 100.0].into_iter().flat_map(|dy| [(1000.0, 1300.0), (2200.0, 2500.0), (3100.0, 3400.0)].map(|(a, b)| ("WALL-INT", at(a, b, dy))));
        faces.chain([("DOOR", at(1300.0, 2200.0, 50.0)), ("WINDOW", at(2500.0, 3100.0, 50.0))]).collect()
    }

    /// The row an elevation shows; the walls behind it have markers there and no lines.
    fn shown_row(&self, vertical: usize) -> Option<usize> {
        vertical.checked_sub(self.sections).map(|e| e % self.rows)
    }

    fn drawing(&self) -> T<Drawing> {
        let mut next = 1000u64;
        let mut row_of: BTreeMap<u64, usize> = BTreeMap::new();
        let mut views = Vec::new();
        for f in 0..self.floors {
            let mut walls = Vec::new();
            for row in 0..self.rows {
                for column in 0..self.columns {
                    let (x, y) = self.corner(column, row);
                    let (r, t) = (x + ROOM.0, y + ROOM.1);
                    walls.push(entity(next, 1 + f as u64, &[[x, y], [r, y], [r, t], [x, t], [x, y]]));
                    row_of.insert(next, row);
                    next += 1;
                }
            }
            if self.openings {
                for (column, row) in (0..self.rows).flat_map(|row| (0..self.columns).map(move |column| (column, row))) {
                    walls.extend(self.partition(column, row).iter().map(|(layer, pts)| {
                        next += 1;
                        on_layer(layer, entity(next - 1, 1 + f as u64, pts))
                    }));
                }
            }
            let level = if self.openings { LEVEL + f } else { 41 };
            views.push(json!({"id": 1 + f, "kind": "plan", "name": format!("P{f}"), "entities": walls,
                "placement": {"kind": "plan", "cutElevation": CUT + STOREY * f as f64, "levelId": level, "transform": ident()}}));
        }
        let verticals = self.sections + self.elevations;
        views.extend((0..verticals).map(|i| self.vertical(i)));
        let project = |views: &[Value], links: &[Value]| {
            let mut p = project(views, links);
            if self.openings {
                p["levels"] = (0..self.floors)
                    .map(|f| {
                        let floor = json!({"value": STOREY * f as f64, "provenance": {"kind": "defaulted", "sourceDefaultId": "floor"}});
                        json!({"id": LEVEL + f, "name": format!("L{f}"), "order": f, "floorElevation": floor})
                    })
                    .collect();
                let first = p["layers"][0].clone();
                p["layers"] = std::iter::once(first.clone())
                    .chain(["WALL-INT", "DOOR", "WINDOW"].map(|name| {
                        let mut l = first.clone();
                        l["id"] = json!(name);
                        l["name"] = json!(name);
                        l
                    }))
                    .collect();
            }
            p
        };
        let unlinked: Project = serde_json::from_value(project(&views, &[]))?;

        let height = STOREY * self.floors as f64;
        let mut links = Vec::new();
        for i in 0..verticals {
            let view = 101 + i as u64;
            // Where a line belongs (thousandths of u) and the markers it runs through.
            let mut lines: BTreeMap<i64, Vec<_>> = BTreeMap::new();
            for m in compute_link_markers_for_view(&unlinked, Id(view))? {
                if self.shown_row(i).is_none_or(|row| row_of.get(&m.source_entity_id.0) == Some(&row)) {
                    lines.entry((m.position.x * 1e3).round() as i64).or_default().push(m);
                }
            }
            let mut drawn = Vec::new();
            for (u, markers) in lines {
                let x = u as f64 / 1e3;
                drawn.push(entity(next, view, &[[x, 0.0], [x, height]]));
                for m in markers {
                    links.push(json!({"id": 1_000_000 + links.len(), "origin": "automatic", "createdAt": "2026-01-01T00:00:00.000Z",
                        "createdBy": {"kind": "user", "userId": "t"},
                        "a": {"entityId": next, "segmentIndex": 0, "segmentParam": m.position.y / height},
                        "b": {"entityId": m.source_entity_id.0, "segmentIndex": m.source_segment_index, "segmentParam": m.source_segment_param}}));
                }
                next += 1;
            }
            let v = views.iter_mut().find(|v| v["id"] == json!(view)).ok_or("no view")?;
            v["entities"] = json!(drawn);
        }
        let mut d = project_to_drawing(&serde_json::from_value(project(&views, &links))?)?.0;
        for i in 0..self.objects {
            let (x, y) = ((i % 250) as f64 * 100.0, (i / 250) as f64 * 100.0);
            let line = Line { a: Vec3::new(x, y, 0.0), b: Vec3::new(x + 80.0, y + 40.0, 0.0) };
            d.add(&Space::Model, Common::default(), EntityKind::Line(line))?;
        }
        let p = DrawingProject::new(&d)?;
        for l in p.document().links.iter().step_by(1 + links.len() / 50) {
            assert!(link_still_coincides(&p, l)?, "fixture link holds: {l:?}");
        }
        drop(p);
        Ok(d)
    }

    /// Its index among the open drawings.
    fn open(&self, s: &mut Session) -> T<usize> {
        let i = s.open_drawing(self.drawing()?, "t782", None);
        install(s);
        s.viewport_px = (1600.0, 1000.0);
        Ok(i)
    }
}

fn ident() -> Value {
    json!({"originX": 0, "originY": 0, "rotation": 0})
}

fn outline(pts: &[[f64; 2]]) -> Value {
    let at = |p: &[f64; 2]| json!({"x": p[0], "y": p[1]});
    json!({"closed": pts.len() > 2, "start": at(&pts[0]), "segments": pts[1..].iter().map(|p| json!({"bulge": 0, "to": at(p)})).collect::<Vec<_>>()})
}

fn entity(id: u64, view: u64, pts: &[[f64; 2]]) -> Value {
    json!({"id": id, "layerId": "layer-0", "role": "cut", "viewId": view, "geometry": {"kind": "polyline", "geometry": outline(pts)}})
}

fn on_layer(layer: &str, mut entity: Value) -> Value {
    entity["layerId"] = json!(layer);
    entity
}

fn project(views: &[Value], links: &[Value]) -> Value {
    json!({"commandLog": [], "name": "T782", "patterns": {}, "schemaVersion": 3, "levels": [], "views": views, "links": links,
        "defaults": {"defaultCutHeightMm": 1000, "defaultFloorToFloorMm": 3000, "defaultSurfaceDepthMm": 2700,
            "defaultSurfaceHeightMm": 2700, "dimTextHeightPaperMm": 3, "plotScale": 50, "units": "mm"},
        "layers": [{"color": "#d0d0d0", "defaultRole": "cut", "id": "layer-0", "lineweight": 0.25, "locked": false, "name": "0", "visible": true}]})
}

fn session() -> Session {
    commands::install_app().expect("register LAMB");
    Session::new()
}

// --------------------------------------------------------------------------------- the edits --

#[derive(Clone, Copy, Debug)]
enum Edit {
    /// The middle grip of a wall linked through every floor.
    Wall,
    /// A room's corner grip, so two walls turn.
    Corner,
    /// MOVE of the first rooms of the lowest floor, every circle picked.
    Move(usize),
}

fn view_named(d: &Drawing, name: &str) -> T<Id> {
    Ok(DrawingProject::new(d)?.views().find(|v| v.name == name).ok_or("no such view")?.id)
}

/// The rooms of P0, in drawing order.
fn rooms(d: &Drawing) -> T<Vec<Handle>> {
    let plan = view_named(d, "P0")?;
    Ok(DrawingProject::new(d)?.entities(plan).map(|e| Handle(e.id.0)).collect())
}

/// Starts `edit` in P0, up to where the cursor places it; where it starts from.
fn grab(s: &mut Session, edit: Edit, size: &Size) -> T<Vec2> {
    let plan = view_named(s.doc()?, "P0")?;
    s.execute("editview", &json!({"viewId": plan.0}))?;
    let rooms = rooms(s.doc()?)?;
    let (x, y) = size.corner(0, 0);
    if let Edit::Move(n) = edit {
        let picked = rooms.get(..n).ok_or("too few rooms")?.to_vec();
        s.set_selection(picked.clone());
        travel_box_observer(s, &picked, None);
        s.start("move")?;
        s.input(Input::Point(Vec2::new(x, y)))?;
        return Ok(Vec2::new(x, y));
    }
    let at = if matches!(edit, Edit::Wall) { Vec2::new(x + ROOM.0, y + ROOM.1 / 2.0) } else { Vec2::new(x + ROOM.0, y + ROOM.1) };
    let room = *rooms.first().ok_or("no room")?;
    s.set_selection(vec![room]);
    let d = s.doc()?;
    let grips = cadcraft_engine::grips::shown_grips(d, d.entity(room).ok_or("no room")?, s.anno_view());
    let i = grips.iter().position(|g| (g.x - at.x).hypot(g.y - at.y) < 1e-6).ok_or("no grip there")?;
    s.start_grip_edit(&[(room, i)])?;
    Ok(at)
}

fn block(d: &Drawing, name: &str) -> T<Space> {
    Ok(Space::Block(view_block_name(view_named(d, name)?)))
}

// ------------------------------------------------------------------------- nothing is stale --

type Lines = Vec<Vec<[i64; 2]>>;

fn rounded(pts: impl Iterator<Item = (f64, f64)>) -> Vec<[i64; 2]> {
    pts.map(|(x, y)| [(x * 1e3).round() as i64, (y * 1e3).round() as i64]).collect()
}

/// Every polyline of every view, by view and entity.
fn drawn(d: &Drawing) -> T<BTreeMap<(u64, u64), Polyline2>> {
    let p = DrawingProject::new(d)?;
    let lines = p.views().flat_map(|v| p.entities(v.id).filter_map(|e| Some(((e.view_id.0, e.id.0), e.polyline?.into_owned()))).collect::<Vec<_>>());
    Ok(lines.collect())
}

/// The lines each view shows as following. Its overlay is checked against one built from nothing.
fn following(s: &Session) -> T<BTreeMap<u64, Lines>> {
    let d = s.doc()?;
    let views: Vec<Id> = DrawingProject::new(d)?.views().map(|v| v.id).collect();
    // A copy is another drawing, so it is read from nothing.
    assert_eq!(DrawingProject::new(d)?.document(), DrawingProject::new(&d.clone())?.document(), "the kept reading is stale");
    let mut out = BTreeMap::new();
    for view in views {
        let space = Space::Block(view_block_name(view));
        let opts = Options { view_height: 30_000.0, min_dash: 2.0, ..Options::default() };
        let (lists, fresh) = (overlays(d, &space, &opts), lamb_overlay(d, &space, &opts));
        let verts: Vec<Vec2> = lists.iter().flat_map(|l| l.verts.iter().copied()).collect();
        let tris: Vec<Vec2> = lists.iter().flat_map(|l| l.tris.iter().copied()).collect();
        let prims: Vec<_> = lists.iter().flat_map(|l| l.prims.iter().map(|p| (p.handle, p.color, p.kind, p.len))).collect();
        assert!(verts == fresh.verts && tris == fresh.tris, "the kept overlay of view {} is stale", view.0);
        assert_eq!(prims, fresh.prims.iter().map(|p| (p.handle, p.color, p.kind, p.len)).collect::<Vec<_>>());

        // As the canvas asks for it: no `min_dash`.
        let lists = overlays(d, &space, &Options { view_height: 30_000.0, ..Options::default() });
        let mut lines: Lines = Vec::new();
        for l in &lists {
            let mine = l.prims.iter().filter(|p| p.handle == Handle(0) && p.color == Rgb(0, 190, 255) && p.kind == Kind::Polyline);
            lines.extend(mine.map(|p| rounded(l.points(p).iter().map(|p| (p.x, p.y)))));
        }
        if !lines.is_empty() {
            lines.sort();
            out.insert(view.0, lines);
        }
    }
    Ok(out)
}

/// Drags `edit` through several cursors and picks: the last preview is what the pick left.
fn preview_equals_pick(s: &mut Session, edit: Edit, size: &Size) -> R {
    let from = grab(s, edit, size)?;
    following(s)?;
    for k in 1..4 {
        s.preview(Vec2::new(from.x + 20.0 * f64::from(k), from.y + 7.0 * f64::from(k)));
        assert!(!following(s)?.is_empty(), "{edit:?} carries something");
    }
    let to = Vec2::new(from.x + 130.0, from.y + 40.0);
    s.preview(to);
    let shown = following(s)?;
    let before = drawn(s.doc()?)?;
    let rooms: Vec<u64> = rooms(s.doc()?)?.iter().map(|h| h.0).collect();
    s.input(Input::Point(to))?;
    assert!(s.running.is_none());
    let mut left: BTreeMap<u64, Lines> = BTreeMap::new();
    for ((view, id), now) in drawn(s.doc()?)? {
        // The objects the command itself moved have CADCraft's preview.
        if rooms.contains(&id) || before.get(&(view, id)) == Some(&now) {
            continue;
        }
        let pts = std::iter::once(now.start).chain(now.segments.iter().map(|s| s.to));
        left.entry(view).or_default().push(rounded(pts.map(|p| (p.x, p.y))));
    }
    left.values_mut().for_each(|l| l.sort());
    assert_eq!(shown, left, "{edit:?}");
    assert!(following(s)?.is_empty(), "placed");
    Ok(())
}

const EDITS: [Edit; 3] = [Edit::Wall, Edit::Corner, Edit::Move(3)];

#[test]
fn the_preview_is_what_the_pick_leaves() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = session();
    SMALL.open(&mut s)?;
    for edit in EDITS {
        preview_equals_pick(&mut s, edit, &SMALL)?;
        s.undo()?;
    }
    Ok(())
}

const NUDGE: f64 = 60.0;

/// The first room of P1, which follows P0's.
fn room_above(d: &Drawing) -> T<(Id, Id)> {
    let plan = view_named(d, "P1")?;
    let room = DrawingProject::new(d)?.entities(plan).next().ok_or("no room")?.id;
    Ok((plan, room))
}

/// The drawing changes under the running command: the room above moves up, and the preview with it.
fn a_change_mid_drag_shows(s: &mut Session, edit: Edit, size: &Size) -> R {
    let from = grab(s, edit, size)?;
    // Sideways: a wall that turned would put the room above on its own face, wherever that room was.
    let to = Vec2::new(from.x + 130.0, from.y);
    s.preview(to);
    let was = following(s)?;
    let held = s.state()?.doc.clone();
    let (plan, room) = room_above(s.doc()?)?;
    s.doc_mut()?.modify_entity(Handle(room.0), |e| {
        if let EntityKind::LwPolyline(p) = &mut e.kind {
            p.vertices.iter_mut().for_each(|v| v.p.y += NUDGE);
        }
    })?;
    s.preview(Vec2::new(from.x + 90.0, from.y));
    s.preview(to);
    let now = following(s)?;
    let (was, now) = (was.get(&plan.0).ok_or("nothing above")?, now.get(&plan.0).ok_or("nothing above, nudged")?);
    assert_ne!(was, now, "{edit:?}");
    if !matches!(edit, Edit::Corner) {
        let up = |l: &Vec<[i64; 2]>| l.iter().map(|p| [p[0], p[1] + (NUDGE * 1e3) as i64]).collect::<Vec<_>>();
        let nudged = was.iter().filter(|l| !now.contains(l)).collect::<Vec<_>>();
        assert_eq!(nudged.len(), 1, "{edit:?}");
        assert!(now.contains(&up(nudged[0])), "{edit:?}");
    }
    s.cancel();
    assert!(following(s)?.is_empty(), "Esc");
    let st = s.state_mut()?;
    st.doc = held;
    st.revision += 1;
    Ok(())
}

#[test]
fn an_edit_an_undo_or_another_drawing_between_moves_leaves_nothing_stale() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = session();
    let first = SMALL.open(&mut s)?;
    // The same ids, other places.
    let other = Size { shift: 410.0, ..SMALL };
    let second = other.open(&mut s)?;
    for edit in EDITS {
        for (i, size) in [(first, &SMALL), (second, &other), (first, &SMALL)] {
            s.active = i;
            let original = drawn(s.doc()?)?;
            a_change_mid_drag_shows(&mut s, edit, size)?;
            assert!(drawn(s.doc()?)? == original);
            // An edit between two commands, then its undo.
            let (plan, room) = room_above(s.doc()?)?;
            s.execute("editview", &json!({"viewId": plan.0}))?;
            s.execute("move", &json!({"handles": [Handle(room.0).hex()], "delta": [0.0, NUDGE]}))?;
            assert!(drawn(s.doc()?)? != original);
            preview_equals_pick(&mut s, edit, size)?;
            s.undo()?;
            s.undo()?;
            assert!(drawn(s.doc()?)? == original);
            preview_equals_pick(&mut s, edit, size)?;
            s.undo()?;
        }
    }
    Ok(())
}

// ----------------------------------------------------------------- lookups that do not scan --

/// A project read only through what [`ProjectRead`] requires, so its provided methods scan.
struct Scanned<'a, P>(&'a P);

impl<P: ProjectRead> ProjectRead for Scanned<'_, P> {
    fn views(&self) -> impl Iterator<Item = ViewRef<'_>> {
        self.0.views()
    }
    fn entities(&self, view: Id) -> impl Iterator<Item = EntityRef<'_>> {
        self.0.entities(view)
    }
    fn links(&self) -> impl Iterator<Item = &LinkRecord> {
        self.0.links()
    }
    fn layers(&self) -> &[DrawingLayer] {
        self.0.layers()
    }
    fn level(&self, id: Id) -> Option<&Level> {
        self.0.level(id)
    }
    fn defaults(&self) -> &ProjectDefaults {
        self.0.defaults()
    }
    fn suppressed_proposals(&self) -> &[String] {
        self.0.suppressed_proposals()
    }
}

/// `p` looks up what scanning it finds, for every id of `ids`; how many markers were filled.
fn looks_up_what_scanning_finds(p: &impl ProjectRead, ids: &[Id]) -> T<usize> {
    let scanned = Scanned(p);
    for &id in ids {
        assert_eq!(p.entity_view_id(id), scanned.entity_view_id(id), "{id:?}");
        assert_eq!(format!("{:?}", p.entity(id)), format!("{:?}", scanned.entity(id)));
        assert_eq!(p.links_touching(id), scanned.links_touching(id), "{id:?}");
        for segment in 0..5 {
            let of = |links: Vec<SegmentLink<'_>>| links.iter().map(|l| (l.link.id, l.mine.clone(), l.other.clone())).collect::<Vec<_>>();
            assert_eq!(of(p.links_for_segment(id, segment)), of(scanned.links_for_segment(id, segment)), "{id:?} {segment}");
        }
    }
    let mut filled = 0;
    for v in p.views() {
        let markers = compute_link_markers_for_view(p, v.id)?;
        assert_eq!(markers, compute_link_markers_for_view(&scanned, v.id)?, "{}", v.name);
        filled += markers.iter().filter(|m| m.filled).count();
    }
    Ok(filled)
}

#[test]
fn an_index_answers_as_a_scan_does() -> R {
    let mut d = SMALL.drawing()?;
    let loose = d.model.iter().next().ok_or("no model line")?.handle;
    let (missing, nowhere) = (Id(9_999_999), Id(loose.0));
    let mut doc = read_document(&d)?;
    // Links to an entity that is gone, to one in no view, and from an entity to itself.
    let first = doc.links.first().ok_or("no link")?.clone();
    let mut to = |id: u64, a: Id, b: Id, at: usize| {
        let mut l = first.clone();
        (l.id, l.a.entity_id, l.b.entity_id) = (Id(id), a, b);
        doc.links.insert(at, l);
    };
    let (a, b) = (first.a.entity_id, first.b.entity_id);
    to(8_000_001, a, missing, 0);
    to(8_000_002, nowhere, b, 3);
    to(8_000_003, b, b, 5);
    to(8_000_004, b, a, 7);
    write_document(&mut d, &doc)?;

    let p = DrawingProject::new(&d)?;
    let mut ids: Vec<Id> = p.views().flat_map(|v| p.entities(v.id).map(|e| e.id).collect::<Vec<_>>()).collect();
    ids.extend([missing, nowhere]);
    assert!(p.views().count() > 3 && p.entity_view_id(nowhere).is_none() && p.entity(missing).is_none());
    assert_eq!((p.links_touching(missing).len(), p.links_touching(nowhere).len()), (1, 1));
    let filled = looks_up_what_scanning_finds(&p, &ids)?;
    assert!(filled > 0);
    drop(p);

    // The writable project, after each way to write to its links and one to its lines.
    let mut m = DrawingProjectMut::new(&mut d)?;
    assert_eq!(looks_up_what_scanning_finds(&m, &ids)?, filled);
    let taken = m.take_links(&mut |l| l.a.entity_id == a);
    assert!(!taken.is_empty() && looks_up_what_scanning_finds(&m, &ids)? < filled);
    taken.into_iter().for_each(|l| m.push_link(l));
    assert_eq!(looks_up_what_scanning_finds(&m, &ids)?, filled);
    m.document_mut().links.retain(|l| l.b.entity_id != b);
    m.remove_entities(&[a].into_iter().collect());
    assert!(m.entity_view_id(a).is_none());
    assert!(looks_up_what_scanning_finds(&m, &ids)? < filled);
    Ok(())
}

// ------------------------------------------------------------------------------- the timing --

fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Median and worst.
fn spread(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v.get(v.len() / 2).copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0))
}

fn timed<X>(f: impl FnOnce() -> X) -> (X, f64) {
    let t = Instant::now();
    let x = f();
    (x, ms(t.elapsed()))
}

#[test]
#[ignore = "a measurement: run it in release, alone"]
fn dragging_a_linked_wall_keeps_up() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (moves, rounds) = (setting("LAMB_SPEED_MOVES", 200), setting("LAMB_SPEED_ROUNDS", 3));
    let mut s = session();
    LARGE.open(&mut s)?;
    describe(s.doc()?)?;
    assert!(read_document(s.doc()?)?.links.len() >= 5000);
    let spaces = [block(s.doc()?, "P0")?, block(s.doc()?, "S0")?, block(s.doc()?, "E0")?];
    // As the canvas asks for them, but for `min_dash`, without which T756 drew no following line.
    let opts = Options { view_height: 30_000.0, tolerance: 8.0, min_dash: 2.0, ..Options::default() };
    let draw = |s: &Session| -> T<usize> {
        let d = s.doc()?;
        Ok(spaces.iter().map(|space| overlays(d, space, &opts).iter().map(|l| l.prims.len()).sum::<usize>()).sum())
    };
    println!("{moves} moves; ms per move, median / worst; budget 8 / 16");
    for edit in [Edit::Wall, Edit::Corner, Edit::Move(20)] {
        for round in 1..=rounds {
            let (from, grabbed) = timed(|| grab(&mut s, edit, &LARGE));
            let from = from?;
            // The frame that shows the picked circles, before the cursor moves.
            let (prims, frame) = timed(|| draw(&s));
            let prims = prims?;
            let (mut total, mut told, mut lists) = (Vec::new(), Vec::new(), Vec::new());
            for k in 1..=moves {
                let to = Vec2::new(from.x + 2.0 * k as f64, from.y + k as f64);
                let first = timed(|| s.preview(to)).1;
                // Asked again for the same cursor, only CADCraft's own preview is computed.
                let tell = (first - timed(|| s.preview(to)).1).max(0.0);
                let (n, list) = timed(|| draw(&s));
                assert!(n? > prims, "{edit:?} previews nothing");
                total.push(tell + list);
                told.push(tell);
                lists.push(list);
            }
            let (all, tell, list) = (spread(total), spread(told), spread(lists));
            println!(
                "{edit:?} round {round}: total {:.2} / {:.2}  observer {:.2} / {:.2}  overlays {:.2} / {:.2}  (grab {grabbed:.0}, its frame {frame:.0})",
                all.0, all.1, tell.0, tell.1, list.0, list.1
            );
            s.cancel();
        }
    }
    placing(&mut s, &draw, setting("LAMB_SPEED_PICKS", 5))
}

/// The same with 300 openings on each of `LAMB_SPEED_FLOORS` (8) floors (LAMB T790), `LAMB_SPEED_NOTES` (0) of them typed on.
#[test]
#[ignore = "a measurement: run it in release, alone"]
fn placing_a_linked_wall_among_openings_keeps_up() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = session();
    let floors = setting("LAMB_SPEED_FLOORS", LARGE.floors);
    Size { openings: true, floors, ..LARGE }.open(&mut s)?;
    // Doors and windows of the ground floor with something typed on them (LAMB T800).
    let notes: Vec<_> = plan_marks(s.doc()?).into_iter().take(setting("LAMB_SPEED_NOTES", 0)).collect();
    for m in &notes {
        s.execute("openingnote", &json!({ "viewId": m.plan.0, "at": {"x": m.at.x, "y": m.at.y}, "type": "A1" }))?;
    }
    let d = s.doc()?;
    describe(d)?;
    let (marks, took) = timed(|| plan_marks(d));
    let again = timed(|| plan_marks(d)).1;
    let (rows, rows_took) = timed(|| opening_rows(d));
    let (on_elevations, elevations_took) = timed(|| elevation_marks(d));
    println!(
        "{} plan marks in {took:.1} ms, again in {again:.1}, {} rows in {rows_took:.1}, {} elevation marks in {elevations_took:.1}",
        marks.len(),
        rows.len(),
        on_elevations.len()
    );
    assert!(marks.len() == 300 * floors && rows.len() == marks.len() && !on_elevations.is_empty());
    let spaces = [block(d, "P0")?, block(d, "S0")?, block(d, "E0")?];
    let opts = Options { view_height: 30_000.0, tolerance: 8.0, min_dash: 2.0, ..Options::default() };
    let draw = |s: &Session| -> T<usize> {
        let d = s.doc()?;
        Ok(spaces.iter().map(|space| overlays(d, space, &opts).iter().map(|l| l.prims.len()).sum::<usize>()).sum())
    };
    placing(&mut s, &draw, setting("LAMB_SPEED_PICKS", 5))
}

/// [`install`]'s observers, in its order.
const OBSERVERS: [&str; 19] = [
    "flatz",
    "corners",
    "ceilingplans",
    "segments",
    "links",
    "tagfollow",
    "openingnote",
    "sweeps",
    "asmview",
    "repeats",
    "assembly",
    "sheets",
    "viewscale",
    "bubbles",
    "titleblock",
    "annotations",
    "vptitles",
    "layerhatch",
    "holes",
];

/// The observers [`clocked`] stands in for, and what each has taken since last asked, in ms.
static CLOCKED: std::sync::Mutex<(Vec<AfterCommand>, [f64; 19])> = std::sync::Mutex::new((Vec::new(), [0.0; 19]));

/// Runs observer `I` of the session, timed.
fn clocked<const I: usize>(s: &mut Session, before: &Arc<Drawing>) {
    let f = CLOCKED.lock().expect("clocked").0[I];
    let took = timed(|| f(s, before)).1;
    CLOCKED.lock().expect("clocked").1[I] += took;
}

/// Grabs the linked wall's grip and places it `picks` times: the frame after the grab, the markers of
/// the three views in it, the pick, each observer of the pick, and the frame after it.
fn placing(s: &mut Session, draw: &impl Fn(&Session) -> T<usize>, picks: usize) -> R {
    let stand_ins: [AfterCommand; 19] = [
        clocked::<0>,
        clocked::<1>,
        clocked::<2>,
        clocked::<3>,
        clocked::<4>,
        clocked::<5>,
        clocked::<6>,
        clocked::<7>,
        clocked::<8>,
        clocked::<9>,
        clocked::<10>,
        clocked::<11>,
        clocked::<12>,
        clocked::<13>,
        clocked::<14>,
        clocked::<15>,
        clocked::<16>,
        clocked::<17>,
        clocked::<18>,
    ];
    assert_eq!(s.observers.len(), OBSERVERS.len(), "one name for each observer");
    CLOCKED.lock().expect("clocked").0 = std::mem::replace(&mut s.observers, stand_ins.to_vec());
    let (mut frames, mut marks, mut placed, mut next) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut each: [Vec<f64>; 19] = Default::default();
    for _ in 0..picks {
        let from = grab(s, Edit::Wall, &LARGE)?;
        let (n, frame) = timed(|| draw(s));
        n?;
        frames.push(frame);
        let p = DrawingProject::new(s.doc()?)?;
        let views = ["P0", "S0", "E0"].map(|name| p.views().find(|v| v.name == name).map(|v| v.id));
        let (n, mark) = timed(|| views.iter().flatten().map(|v| compute_link_markers_for_view(&p, *v).map(|m| m.len())).sum::<Result<usize, _>>());
        assert!(n? > 0);
        marks.push(mark);
        drop(p);
        CLOCKED.lock().expect("clocked").1 = [0.0; 19];
        let (r, pick) = timed(|| s.input(Input::Point(Vec2::new(from.x + 100.0, from.y))));
        r?;
        assert!(s.running.is_none());
        placed.push(pick);
        for (all, one) in each.iter_mut().zip(CLOCKED.lock().expect("clocked").1) {
            all.push(one);
        }
        let (n, frame) = timed(|| draw(s));
        n?;
        next.push(frame);
        println!("the pick left {:016x}", digest(s.doc()?)?);
        s.undo()?;
    }
    println!("{picks} picks of Wall; ms, median / worst; budget: frame after the grab 100, pick 1000");
    let show = |name: &str, v: Vec<f64>| {
        let (median, worst) = spread(v);
        println!("{name:<22} {median:>10.1} / {worst:.1}");
    };
    show("frame after the grab", frames);
    show("  its markers alone", marks);
    show("the pick", placed);
    for (name, v) in OBSERVERS.iter().zip(each) {
        show(&format!("  {name}"), v);
    }
    show("frame after the pick", next);
    Ok(())
}

/// What a change of speed must leave alone: every line, link and marker of the project, every opening's
/// marks and schedule row, and what the annotation blocks show.
fn digest(d: &Drawing) -> T<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let p = DrawingProject::new(d)?;
    format!("{:?}", drawn(d)?).hash(&mut h);
    // A new link's time of creation differs from run to run.
    p.links().for_each(|l| format!("{:?} {:?} {:?} {:?}", l.id, l.a, l.b, l.stale).hash(&mut h));
    for name in ["P0", "S0", "E0"] {
        format!("{:?}", compute_link_markers_for_view(&p, view_named(d, name)?)?).hash(&mut h);
    }
    format!("{:?} {:?} {:?}", plan_marks(d), elevation_marks(d), opening_rows(d)).hash(&mut h);
    for v in p.views() {
        let block = d.block(&annotation_block_name(v.id));
        block.into_iter().flat_map(|b| b.entities.iter()).for_each(|e| format!("{:?}", e.kind).hash(&mut h));
    }
    Ok(h.finish())
}

/// The fixture's counts, and what one reading of it and one walk over it cost.
fn describe(d: &Drawing) -> R {
    let (doc, slot) = timed(|| read_document(d));
    let links = doc?.links;
    let (p, read) = timed(|| DrawingProject::new(d));
    let p = p?;
    let (views, lines) = (p.views().count(), p.views().map(|v| p.entities(v.id).count()).sum::<usize>());
    println!("{views} views, {lines} lines in them, {} links, {} model objects", links.len(), d.model.len());
    assert!(d.model.len() >= 50_000);
    let wall = Id(rooms(d)?.first().ok_or("no room")?.0);
    let step = [SegmentMove { entity_id: wall, segment_index: 1, delta: Point2 { x: 10.0, y: 0.0 } }];
    let (walk, took) = timed(|| travel_faces(&p, &step, |_| true, |id| id == wall));
    println!("one reading {read:.1} ms ({slot:.1} of it the LAMB document), one walk over it {took:.1} ms ({} lines moved)", walk.moved.len());
    Ok(())
}
