//! The AI-line / solid-cut sweeps over a drawing (`project_mut`, `sweeps`):
//! - parity: every `reconcileAiLines` / `reconcileSolidCutLines` golden case, imported with
//!   `project_to_drawing`, reconciles through `DrawingProjectMut` to the same counts and the same
//!   per-view polylines as lamb-core on the `Project`;
//! - session: MOVE of an AI line's source moves the AI line in the same command, one UNDO restores
//!   both; ERASE of an unaccepted AI line suppresses its slot, so the next command doesn't
//!   re-propose it.
//!
//! The command registry is process-global, so registration goes through `install_app`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cadcraft_doc::{Drawing, Handle};
use cadcraft_engine::Session;
use lamb_cadcraft::{DrawingProject, DrawingProjectMut, IdMap, commands, install, project_to_drawing, read_document, run_sweeps, write_document};
use lamb_core::derivation::proposals::{ReconcileResult, reconcile_ai_lines};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::derivation::solid_cut_lines::reconcile_solid_cut_lines;
use lamb_core::geometry::Polyline2;
use lamb_core::model::{AiOrigin, EntityGeometry, Id, Project, with_string_ids};
use lamb_core::persistence::files_to_project;
use serde_json::{Value, json};

type R = Result<(), Box<dyn std::error::Error>>;

const NOW: &str = "2026-01-01T00:00:00.000Z";

// ---------------------------------------------------------------------------------------------
// Parity with lamb-core on the golden cases
// ---------------------------------------------------------------------------------------------

/// The golden codec's argument decoding, as much of it as a `Project` needs.
fn decode(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(decode).collect()),
        Value::Object(o) => {
            if o.get("$undefined") == Some(&Value::Bool(true)) {
                return Value::Null;
            }
            if let Some(Value::Array(items)) = o.get("$map").or_else(|| o.get("$set")) {
                return Value::Array(items.iter().map(decode).collect());
            }
            Value::Object(o.iter().map(|(k, v)| (k.clone(), decode(v))).collect())
        }
        _ => v.clone(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sweep {
    AiLines,
    SolidCuts,
}

fn run(sweep: Sweep, doc: &mut impl lamb_core::derivation::write::ProjectWrite, mint: &mut impl FnMut() -> Id) -> Result<ReconcileResult, String> {
    match sweep {
        Sweep::AiLines => reconcile_ai_lines(doc, NOW, None, mint),
        Sweep::SolidCuts => reconcile_solid_cut_lines(doc, mint),
    }
}

/// Counts that must agree: created, removed, updated, links created / removed, accepted, pruned.
fn counts(r: &ReconcileResult) -> [usize; 7] {
    [
        r.created_entities.len(),
        r.removed_entities.len(),
        r.updated_entities.len(),
        r.created_links.len(),
        r.removed_links.len(),
        r.accepted_by_divergence.len(),
        r.pruned_suppressions.len(),
    ]
}

/// A polyline as comparable text (coordinates rounded to 1e-6 mm).
fn key(p: &Polyline2) -> String {
    let r = |x: f64| format!("{:.6}", x + 0.0);
    let mut s = format!("{}({},{})", if p.closed { "C" } else { "O" }, r(p.start.x), r(p.start.y));
    for seg in &p.segments {
        s += &format!("->({},{} b{})", r(seg.to.x), r(seg.to.y), r(seg.bulge));
    }
    s
}

/// `p` as the drawing stores it (through an entity and back), so a polyline the import normalises
/// (a closed one whose last segment doesn't return to its start) compares equal.
fn round_trip(p: &Polyline2) -> Polyline2 {
    let (kind, _) = lamb_cadcraft::from_polyline(p);
    lamb_cadcraft::to_polyline(&cadcraft_doc::Entity::new(Handle(1), kind)).map_or_else(|_| p.clone(), |c| c.polyline)
}

/// Per view (old id), the sorted polyline keys of every polyline entity.
fn project_polylines(p: &Project) -> BTreeMap<Id, Vec<String>> {
    p.views
        .iter()
        .map(|v| {
            let mut keys: Vec<String> = v
                .entities()
                .iter()
                .filter_map(|e| match &e.geometry {
                    EntityGeometry::Polyline { geometry } => Some(key(&round_trip(geometry))),
                    _ => None,
                })
                .collect();
            keys.sort();
            (v.id(), keys)
        })
        .collect()
}

/// The same, read from the drawing and keyed by the old view id.
fn drawing_polylines(d: &Drawing, map: &IdMap, old_views: &[Id]) -> Result<BTreeMap<Id, Vec<String>>, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    let mut out = BTreeMap::new();
    for old in old_views {
        let new = map.get(*old).ok_or("view not imported")?;
        let mut keys: Vec<String> = p.entities(new).filter_map(|e| e.polyline.map(|q| key(&q))).collect();
        keys.sort();
        out.insert(*old, keys);
    }
    Ok(out)
}

/// A slot key written with the fixture's string ids, rewritten with the imported handles: each
/// `:`-part, and each `,`-item of a solid-cut key's id list, that names an id is mapped through the
/// import (`strings`: id display string inside the fixture's interner → old id).
fn remap_key(k: &str, strings: &HashMap<String, Id>, map: &IdMap) -> String {
    let one = |s: &str| strings.get(s).and_then(|old| map.get(*old)).map_or_else(|| s.to_owned(), |new| new.0.to_string());
    k.split(':')
        .map(|part| {
            if part.contains(',') || strings.contains_key(part) {
                let mut items: Vec<String> = part.split(',').map(one).collect();
                items.sort();
                items.join(",")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// What the fixture's project looked like, decoded inside its own string-id interner, and what
/// lamb-core's sweep did to it there.
struct Expected {
    project: Project,
    after: Project,
    result: ReconcileResult,
    strings: HashMap<String, Id>,
}

fn expected(sweep: Sweep, arg: &Value) -> Result<Expected, String> {
    with_string_ids(|| {
        let project: Project = serde_json::from_value(decode(arg)).map_err(|e| e.to_string())?;
        let mut strings = HashMap::new();
        for v in &project.views {
            strings.insert(v.id().to_string(), v.id());
            for e in v.entities() {
                strings.insert(e.id.to_string(), e.id);
            }
        }
        let mut after = project.clone();
        let mut n = 1u64 << 40;
        let mut mint = || {
            n += 1;
            Id(n)
        };
        let result = run(sweep, &mut after, &mut mint)?;
        Ok(Expected { project, after, result, strings })
    })
}

/// Imports the case's project, rewrites its slot keys onto the new handles, and reconciles it
/// through `DrawingProjectMut`.
fn actual(sweep: Sweep, e: &Expected) -> Result<(Drawing, IdMap, ReconcileResult), Box<dyn std::error::Error>> {
    let (mut d, map, _) = project_to_drawing(&e.project)?;
    let mut doc = read_document(&d)?;
    doc.suppressed_proposals = doc.suppressed_proposals.iter().map(|k| remap_key(k, &e.strings, &map)).collect();
    write_document(&mut d, &doc)?;
    let ai: Vec<(Id, AiOrigin)> = {
        let p = DrawingProject::new(&d)?;
        p.views().flat_map(|v| p.entities(v.id).filter_map(|x| x.ai_origin.map(|o| (x.id, o.clone()))).collect::<Vec<_>>()).collect()
    };
    {
        use lamb_core::derivation::write::ProjectWrite;
        let mut m = DrawingProjectMut::new(&mut d)?;
        for (id, mut o) in ai {
            o.proposal_id = remap_key(&o.proposal_id, &e.strings, &map);
            m.set_ai_origin(id, Some(o));
        }
        m.finish()?;
    }
    let mut next = d.handseed;
    let mut mint = || {
        next += 1;
        Id(next)
    };
    let mut m = DrawingProjectMut::new(&mut d)?;
    let result = run(sweep, &mut m, &mut mint)?;
    m.finish()?;
    d.bump_handseed(Handle(next));
    Ok((d, map, result))
}

fn parity(file: &str, export: &str, sweep: Sweep) -> Result<usize, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/golden/derivation-engine").join(file);
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let cases = fixture.get("cases").and_then(Value::as_array).ok_or("no cases")?;
    let mut checked = 0;
    for case in cases.iter().filter(|c| c.get("export").and_then(Value::as_str) == Some(export)) {
        let name = case.get("test").and_then(Value::as_str).unwrap_or("?");
        let arg = case.get("args").and_then(|a| a.get(0)).ok_or("no args")?;
        let e = expected(sweep, arg)?;
        let (d, map, got) = actual(sweep, &e)?;
        assert_eq!(counts(&got), counts(&e.result), "{name}: created/removed/updated/links/accepted/pruned counts");
        let views: Vec<Id> = e.project.views.iter().map(|v| v.id()).collect();
        assert_eq!(drawing_polylines(&d, &map, &views)?, project_polylines(&e.after), "{name}: per-view polylines after the sweep");
        checked += 1;
    }
    Ok(checked)
}

#[test]
fn reconcile_ai_lines_parity() -> R {
    let n = parity("proposals.json", "reconcileAiLines", Sweep::AiLines)?;
    assert!(n >= 8, "every reconcileAiLines case replayed ({n})");
    Ok(())
}

#[test]
fn reconcile_solid_cut_lines_parity() -> R {
    let n = parity("solidCutLines.json", "reconcileSolidCutLines", Sweep::SolidCuts)?;
    assert!(n >= 6, "every reconcileSolidCutLines case replayed ({n})");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// In a session
// ---------------------------------------------------------------------------------------------

fn load(name: &str) -> Result<Project, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb").join(format!("{name}.lamb.json"));
    let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(files_to_project(&files).map_err(|e| format!("{e:?}"))?)
}

/// The imported `u-wall-two-sections`, open in a session with every LAMB observer.
fn session() -> Result<Session, Box<dyn std::error::Error>> {
    commands::install_app().map_err(|e| e.to_string())?;
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install(&mut s);
    Ok(s)
}

/// T355: an imported, settled project's first sweep creates and removes nothing — its AI lines'
/// slot keys were rewritten onto the imported handles, so every slot is found filled.
#[test]
fn first_sweep_after_import_keeps_every_ai_line() -> R {
    let (mut d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let before_lines = ai_lines(&d)?;
    assert!(!before_lines.is_empty(), "the fixture carries AI lines");
    let before = d.clone();
    run_sweeps(&before, &mut d, NOW, &[])?;
    let ids = |l: &[(Id, Id, AiOrigin, Polyline2)]| l.iter().map(|x| (x.0, x.2.proposal_id.clone())).collect::<Vec<_>>();
    assert_eq!(ids(&ai_lines(&d)?), ids(&before_lines), "no AI line created or removed; each keeps its handle");
    Ok(())
}

/// T355: a suppressed slot key survives the import rewritten onto the new handles.
#[test]
fn suppressed_proposals_are_rewritten_onto_imported_handles() -> R {
    let mut p = load("u-wall-two-sections")?;
    let (source, view) = (p.views[0].entities()[0].id, p.views[1].id());
    let ai_key = lamb_core::derivation::proposals::ai_proposal_slot_key(source, 2, view);
    let cut_key = format!("solidcut:{}:{}", source.0, view.0);
    p.suppressed_proposals = Some(vec![ai_key, cut_key, "foreign".to_owned()]);
    let (d, map, _) = project_to_drawing(&p)?;
    let (s, v) = (map.get(source).ok_or("source")?.0, map.get(view).ok_or("view")?.0);
    assert_eq!(read_document(&d)?.suppressed_proposals, vec![format!("{s}:2:{v}"), format!("solidcut:{s}:{v}"), "foreign".to_owned()]);
    Ok(())
}

/// (id, view, origin, polyline) of every AI line.
fn ai_lines(d: &Drawing) -> Result<Vec<(Id, Id, AiOrigin, Polyline2)>, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    let mut out = Vec::new();
    for v in p.views() {
        for e in p.entities(v.id) {
            if let (Some(o), Some(poly)) = (e.ai_origin, e.polyline) {
                out.push((e.id, v.id, o.clone(), poly.into_owned()));
            }
        }
    }
    Ok(out)
}

fn polyline_of(d: &Drawing, id: Id) -> Result<Polyline2, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    Ok(p.entity(id).and_then(|e| e.polyline.map(std::borrow::Cow::into_owned)).ok_or("no polyline")?)
}

#[test]
fn move_source_moves_ai_line_and_one_undo_restores_both() -> R {
    let mut s = session()?;
    let lines = ai_lines(s.doc()?)?;
    let (ai, _, origin, ai_before) =
        lines.iter().find(|l| !l.2.accepted && l.2.source_entity_id.is_some()).cloned().ok_or("no unaccepted AI line")?;
    let source = origin.source_entity_id.ok_or("no source")?;
    let source_view = DrawingProject::new(s.doc()?)?.entity_view_id(source).ok_or("source in no view")?;
    let source_before = polyline_of(s.doc()?, source)?;
    let doc_before = s.doc()?.clone();

    s.execute("editview", &json!({"viewId": source_view.0}))?;
    // The source's user links travel with it (as a crossing box over it would seed them, T367).
    let on_source = read_document(s.doc()?)?.links.iter().filter(|l| l.a.entity_id == source || l.b.entity_id == source).map(|l| l.id.0).collect();
    s.set_travel(on_source);
    s.execute("move", &json!({"handles": [Handle(source.0).hex()], "delta": [300, 200]}))?;
    assert_ne!(polyline_of(s.doc()?, source)?, source_before, "the source moved");
    let after = ai_lines(s.doc()?)?;
    let moved = after.iter().find(|l| l.2.proposal_id == origin.proposal_id).ok_or("the AI line's slot is still filled")?;
    assert_ne!(moved.3, ai_before, "the AI line moved with its source in the same command");
    assert!(!moved.2.accepted, "and is still an unaccepted proposal (the sweep moved it; link travel leaves AI lines alone)");
    let links = read_document(s.doc()?)?.links;
    assert!(links.iter().all(|l| l.stale.is_none()), "no link left stale: {links:?}");

    s.undo()?;
    assert_eq!(polyline_of(s.doc()?, source)?, source_before, "one undo restores the source");
    assert_eq!(polyline_of(s.doc()?, ai)?, ai_before, "and the AI line");
    assert_eq!(read_document(s.doc()?)?, read_document(&doc_before)?, "and the LAMB document");
    Ok(())
}

#[test]
fn erase_suppresses_the_slot() -> R {
    let mut s = session()?;
    let lines = ai_lines(s.doc()?)?;
    let (ai, view, origin, _) = lines.iter().find(|l| !l.2.accepted).cloned().ok_or("no unaccepted AI line")?;
    assert!(!read_document(s.doc()?)?.suppressed_proposals.contains(&origin.proposal_id));

    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("erase", &json!({"handles": [Handle(ai.0).hex()]}))?;
    assert!(s.doc()?.entity(Handle(ai.0)).is_none(), "erased");
    assert!(read_document(s.doc()?)?.suppressed_proposals.contains(&origin.proposal_id), "its slot is suppressed in the same command");
    let refilled =
        |s: &Session| -> Result<bool, Box<dyn std::error::Error>> { Ok(ai_lines(s.doc()?)?.iter().any(|l| l.2.proposal_id == origin.proposal_id)) };
    assert!(!refilled(&s)?, "not re-proposed by the erase's own sweep");

    // The next document-changing command: a line drawn in the same view, far from everything.
    s.execute("line", &json!({"points": [[-90000, -90000], [-85000, -90000]]}))?;
    assert!(!refilled(&s)?, "not re-proposed by the next command");

    s.undo()?;
    s.undo()?;
    assert!(s.doc()?.entity(Handle(ai.0)).is_some(), "two undos bring the AI line back");
    assert!(!read_document(s.doc()?)?.suppressed_proposals.contains(&origin.proposal_id), "and lift the suppression");
    Ok(())
}

/// The real face line the fixture's AI lines are implied from: a non-AI line in a vertical view
/// other than `ai_view`, and that view.
fn face_line(d: &Drawing, ai_view: Id) -> Result<(Id, Id), Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    let doc = read_document(d)?;
    let vertical = |id: Id| doc.views.iter().any(|v| v.id() == id && matches!(v, lamb_core::model::AnyView::Vertical(_)));
    for v in p.views().filter(|v| v.id != ai_view && vertical(v.id)) {
        if let Some(e) = p.entities(v.id).find(|e| e.ai_origin.is_none() && e.polyline.is_some()) {
            return Ok((e.id, v.id));
        }
    }
    Err("no face line".into())
}

/// Raises the real face line 500 mm (a z move in its section: nothing travels to the plan), so
/// the height every AI line is implied from changes. Returns whether `ai` moved.
fn raise_face_line(s: &mut Session, ai: Id, ai_view: Id) -> Result<bool, Box<dyn std::error::Error>> {
    let before = polyline_of(s.doc()?, ai)?;
    let (face, view) = face_line(s.doc()?, ai_view)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("move", &json!({"handles": [Handle(face.0).hex()], "delta": [0, 500]}))?;
    Ok(polyline_of(s.doc()?, ai)? != before)
}

#[test]
fn accepted_ai_line_no_longer_follows_the_sweep() -> R {
    // Control: unaccepted, the sweep re-seats the AI line on the new height.
    let mut s = session()?;
    let lines = ai_lines(s.doc()?)?;
    let (ai, ai_view, origin, _) = lines.iter().find(|l| !l.2.accepted && l.2.source_entity_id.is_some()).cloned().ok_or("no unaccepted AI line")?;
    assert!(raise_face_line(&mut s, ai, ai_view)?, "control: an unaccepted AI line follows the height it is implied from");

    // Accepted: the same edit leaves it where it was.
    let mut s = session()?;
    let r = s.execute("accept", &json!({"handles": [Handle(ai.0).hex()]}))?;
    assert!(r["accepted"].as_u64().is_some_and(|n| n >= 1), "{r}");
    let now = ai_lines(s.doc()?)?;
    assert!(now.iter().find(|l| l.0 == ai).ok_or("the accepted line survived the accept's own sweep")?.2.accepted);
    let source = origin.source_entity_id.ok_or("no source")?;
    assert!(now.iter().filter(|l| l.2.source_entity_id == Some(source)).all(|l| l.2.accepted), "every AI line of that source is accepted");
    assert!(!raise_face_line(&mut s, ai, ai_view)?, "an accepted AI line is the user's: the sweep leaves it alone");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// T513: a slot filled once stays filled; a copy is the user's line; pending reads in Properties
// ---------------------------------------------------------------------------------------------

/// A fresh LAMBPROJECT: a 2000x8000 WALL-EXT outline in a plan placed at 1200, sections across
/// y=4000 and along x=1000 — the solid-cut sweep materialises pending lines in every placed view.
fn solid_cut_session() -> Result<Session, Box<dyn std::error::Error>> {
    commands::install_app().map_err(|e| e.to_string())?;
    let mut s = Session::new();
    install(&mut s);
    s.new_drawing(true);
    s.execute("lambproject", &json!({}))?;
    let level = s.execute("level", &json!({ "mode": "create", "name": "L1", "floorElevationMm": 0 }))?["levelId"].clone();
    let plan = s.execute("newplan", &json!({ "name": "P" }))?["viewId"].clone();
    s.execute(
        "placeview",
        &json!({ "viewId": plan, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": { "originX": 0, "originY": 0, "rotation": 0 } }),
    )?;
    // The plan above gives the walls their height.
    s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan, "floorElevationMm": 2700 }))?;
    s.execute("editview", &json!({ "viewId": plan }))?;
    s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
    s.execute("pline", &json!({ "vertices": [[0, 0], [2000, 0], [2000, 8000], [0, 8000]], "closed": true }))?;
    s.execute(
        "newsectionline",
        &json!({ "name": "A", "hostViewId": plan, "cutFrom": { "x": -1000, "y": 4000 }, "cutTo": { "x": 3000, "y": 4000 }, "inferLines": true }),
    )?;
    s.execute(
        "newsectionline",
        &json!({ "name": "B", "hostViewId": plan, "cutFrom": { "x": 1000, "y": -1000 }, "cutTo": { "x": 1000, "y": 9000 }, "inferLines": true }),
    )?;
    s.execute(
        "newsectionline",
        &json!({ "name": "C", "hostViewId": plan, "cutFrom": { "x": -1000, "y": 2000 }, "cutTo": { "x": 3000, "y": 2000 }, "inferLines": true }),
    )?;
    Ok(s)
}

fn solid_cuts(d: &Drawing) -> Result<Vec<(Id, Id, AiOrigin, Polyline2)>, Box<dyn std::error::Error>> {
    Ok(ai_lines(d)?.into_iter().filter(|l| l.2.proposal_id.starts_with("solidcut:")).collect())
}

/// How many entities hold `key`, and how many of those are pending.
fn holders(d: &Drawing, key: &str) -> Result<(usize, usize), Box<dyn std::error::Error>> {
    let l: Vec<_> = solid_cuts(d)?.into_iter().filter(|l| l.2.proposal_id == key).collect();
    Ok((l.len(), l.iter().filter(|l| !l.2.accepted).count()))
}

/// A document-changing command far from everything, in `view`.
fn poke(s: &mut Session, view: Id, n: i64) -> R {
    s.execute("editview", &json!({ "viewId": view.0 }))?;
    s.execute("line", &json!({ "points": [[-90000 - n * 1000, -90000], [-89500 - n * 1000, -90000]] }))?;
    Ok(())
}

#[test]
fn accepted_moved_and_erased_solid_cut_lines_are_never_respawned() -> R {
    let mut s = solid_cut_session()?;
    let pending = solid_cuts(s.doc()?)?;
    assert!(pending.len() >= 3 && pending.iter().all(|l| !l.2.accepted), "pending solid-cut lines in every placed view: {}", pending.len());
    let (a, b, c) = (pending[0].clone(), pending[1].clone(), pending[2].clone());

    // ERASE first: ACCEPT takes every AI line of the same source, so `c` is still pending here.
    s.execute("editview", &json!({ "viewId": c.1.0 }))?;
    s.execute("erase", &json!({ "handles": [Handle(c.0.0).hex()] }))?;
    poke(&mut s, c.1, 0)?;
    poke(&mut s, c.1, 1)?;
    assert_eq!(holders(s.doc()?, &c.2.proposal_id)?, (0, 0), "ERASE: stays gone after two more commands");

    s.execute("editview", &json!({ "viewId": b.1.0 }))?;
    s.execute("move", &json!({ "handles": [Handle(b.0.0).hex()], "delta": [150, 0] }))?;
    poke(&mut s, b.1, 2)?;
    assert_eq!(holders(s.doc()?, &b.2.proposal_id)?, (1, 0), "MOVE: the moved line is accepted and no replacement appears");
    assert!(s.doc()?.entity(Handle(b.0.0)).is_some(), "the moved line itself survives");

    s.execute("editview", &json!({ "viewId": a.1.0 }))?;
    s.execute("accept", &json!({ "handles": [Handle(a.0.0).hex()] }))?;
    poke(&mut s, a.1, 3)?;
    assert_eq!(holders(s.doc()?, &a.2.proposal_id)?, (1, 0), "ACCEPT: exactly the accepted line on its slot, no new pending one");

    // An accepted line erased stays gone too.
    s.execute("editview", &json!({ "viewId": a.1.0 }))?;
    s.execute("erase", &json!({ "handles": [Handle(a.0.0).hex()] }))?;
    poke(&mut s, a.1, 4)?;
    poke(&mut s, a.1, 5)?;
    assert_eq!(holders(s.doc()?, &a.2.proposal_id)?, (0, 0), "ERASE of an accepted line: not re-proposed");
    Ok(())
}

#[test]
fn a_copied_ai_line_is_plain_geometry_and_the_original_stays() -> R {
    let mut s = solid_cut_session()?;
    let (orig, view, origin, poly) = solid_cuts(s.doc()?)?.into_iter().next().ok_or("no pending solid-cut line")?;
    s.execute("editview", &json!({ "viewId": view.0 }))?;
    let before: Vec<Id> = DrawingProject::new(s.doc()?)?.entities(view).map(|e| e.id).collect();
    s.execute("copy", &json!({ "handles": [Handle(orig.0).hex()], "delta": [100000, 100000] }))?;

    let after = solid_cuts(s.doc()?)?;
    let kept = after.iter().find(|l| l.0 == orig).ok_or("the original vanished")?;
    assert!(!kept.2.accepted && kept.2.proposal_id == origin.proposal_id && kept.3 == poly, "the original is still pending on its slot");
    assert_eq!(holders(s.doc()?, &origin.proposal_id)?, (1, 1), "only the original holds the slot");
    let copy = {
        let p = DrawingProject::new(s.doc()?)?;
        let new: Vec<_> = p.entities(view).filter(|e| !before.contains(&e.id)).map(|e| (e.id, e.ai_origin.is_none())).collect();
        assert_eq!(new.len(), 1, "one copy: {new:?}");
        assert!(new[0].1, "the copy has no ai_origin");
        new[0].0
    };
    assert!(lamb_cadcraft::props::property_group(s.doc()?, &[Handle(copy.0)], 0).ok_or("no group")?.rows.iter().all(|r| r.label != "AI line"));

    s.execute("erase", &json!({ "handles": [Handle(copy.0).hex()] }))?;
    assert!(s.doc()?.entity(Handle(orig.0)).is_some(), "erasing the copy leaves the original");
    assert_eq!(holders(s.doc()?, &origin.proposal_id)?, (1, 1));
    Ok(())
}

#[test]
fn properties_say_whether_an_ai_line_is_pending() -> R {
    let mut s = solid_cut_session()?;
    let (ai, view, ..) = solid_cuts(s.doc()?)?.into_iter().next().ok_or("no pending solid-cut line")?;
    let row = |s: &Session| -> Result<Option<String>, Box<dyn std::error::Error>> {
        let g = lamb_cadcraft::props::property_group(s.doc()?, &[Handle(ai.0)], 0).ok_or("no group")?;
        Ok(g.rows.into_iter().find(|r| r.label == "AI line").map(|r| r.value))
    };
    assert_eq!(row(&s)?.as_deref(), Some("Proposed — ACCEPT to keep"));
    s.execute("editview", &json!({ "viewId": view.0 }))?;
    s.execute("accept", &json!({ "handles": [Handle(ai.0).hex()] }))?;
    assert_eq!(row(&s)?.as_deref(), Some("Accepted"));
    let plain = DrawingProject::new(s.doc()?)?.entities(view).find(|e| e.ai_origin.is_none()).map(|e| e.id);
    if let Some(plain) = plain {
        let g = lamb_cadcraft::props::property_group(s.doc()?, &[Handle(plain.0)], 0).ok_or("no group")?;
        assert!(g.rows.iter().all(|r| r.label != "AI line"), "absent for a plain line");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// T597: linking plan segments to the automatic section lines; ghosted AI lines; drawn-over erase
// ---------------------------------------------------------------------------------------------

/// A placed plan with a closed 4000x3000 WALL-EXT rectangle and one placed section across it at
/// y = 1500, so the solid-cut sweep materialises the section's wall cut lines. Returns the session,
/// the plan, the section and the rectangle.
fn rectangle_session(as_lines: bool) -> Result<(Session, Id, Id, Vec<Id>), Box<dyn std::error::Error>> {
    commands::install_app().map_err(|e| e.to_string())?;
    let mut s = Session::new();
    install(&mut s);
    s.new_drawing(true);
    s.execute("lambproject", &json!({}))?;
    let level = s.execute("level", &json!({ "mode": "create", "name": "L1", "floorElevationMm": 0 }))?["levelId"].clone();
    let plan = s.execute("newplan", &json!({ "name": "P" }))?["viewId"].clone();
    s.execute(
        "placeview",
        &json!({ "viewId": plan, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": { "originX": 0, "originY": 0, "rotation": 0 } }),
    )?;
    // The plan above gives the walls their height.
    s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan, "floorElevationMm": 2700 }))?;
    s.execute("editview", &json!({ "viewId": plan }))?;
    s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
    let plan = Id(plan.as_u64().ok_or("plan id")?);
    let corners = [[0, 0], [4000, 0], [4000, 3000], [0, 3000]];
    let before: Vec<Id> = DrawingProject::new(s.doc()?)?.entities(plan).map(|e| e.id).collect();
    if as_lines {
        for i in 0..4 {
            s.execute("line", &json!({ "points": [corners[i], corners[(i + 1) % 4]] }))?;
        }
    } else {
        s.execute("pline", &json!({ "vertices": corners, "closed": true }))?;
    }
    let rect: Vec<Id> = DrawingProject::new(s.doc()?)?.entities(plan).map(|e| e.id).filter(|id| !before.contains(id)).collect();
    let section = s.execute(
        "newsectionline",
        &json!({ "name": "A", "hostViewId": plan.0, "cutFrom": { "x": -1000, "y": 1500 }, "cutTo": { "x": 5000, "y": 1500 }, "inferLines": true }),
    )?["viewId"]
        .as_u64()
        .ok_or("section id")?;
    Ok((s, plan, Id(section), rect))
}

/// (id, proposal id or "", accepted, polyline key) of every entity in `view`, sorted by id.
fn snapshot(d: &Drawing, view: Id) -> Result<Vec<(Id, String, bool, String)>, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    let mut out: Vec<_> = p
        .entities(view)
        .map(|e| {
            let (key_, acc) = e.ai_origin.map_or((String::new(), false), |o| (o.proposal_id.clone(), o.accepted));
            (e.id, key_, acc, e.polyline.map_or_else(String::new, |q| key(&q)))
        })
        .collect();
    out.sort_by_key(|x| x.0);
    Ok(out)
}

/// Links every hollow marker of `rect` in `section` to the section line through it, one
/// `link.apply` each (in `order`), and checks after every link that no non-AI entity of either
/// view was erased or moved and no slot is held twice. Returns how many links were made.
fn link_every_marker(s: &mut Session, plan: Id, section: Id, rect: &[Id], reverse: bool) -> Result<usize, Box<dyn std::error::Error>> {
    use lamb_core::derivation::markers::compute_markers_for_view;
    use lamb_core::geometry::polyline::{closest_point_on_segment, resolved_segments};
    s.execute("editview", &json!({ "viewId": section.0 }))?;
    let mut made = 0;
    let mut markers: Vec<_> = compute_markers_for_view(&DrawingProject::new(s.doc()?)?, section)?
        .into_iter()
        .filter(|m| rect.contains(&m.source_entity_id))
        .map(|m| (m.source_entity_id, m.source_segment_index))
        .collect();
    assert!(markers.len() >= 2, "the rectangle crosses the cut twice: {markers:?}");
    if reverse {
        markers.reverse();
    }
    for (source, seg) in markers {
        let m = compute_markers_for_view(&DrawingProject::new(s.doc()?)?, section)?
            .into_iter()
            .find(|m| m.source_entity_id == source && m.source_segment_index == seg)
            .ok_or("marker vanished")?;
        if m.filled {
            continue;
        }
        let near = {
            let p = DrawingProject::new(s.doc()?)?;
            p.entities(section)
                .filter_map(|e| {
                    let poly = e.polyline?;
                    resolved_segments(&poly)
                        .iter()
                        .map(|g| (e.id, g.index, closest_point_on_segment(g, m.position)))
                        .min_by(|a, b| a.2.distance.total_cmp(&b.2.distance))
                })
                .filter(|x| x.2.distance <= 2.0)
                .map(|x| (x.0, x.1, x.2.t))
                .next()
        };
        let Some((line, index, t)) = near else { continue };
        let (plan_before, sec_before) = (snapshot(s.doc()?, plan)?, snapshot(s.doc()?, section)?);
        s.execute(
            "link.apply",
            &json!({ "a": { "entityId": line.0, "segmentIndex": index, "segmentParam": t },
                     "b": { "entityId": source.0, "segmentIndex": seg, "segmentParam": m.source_segment_param } }),
        )?;
        made += 1;
        let (plan_after, sec_after) = (snapshot(s.doc()?, plan)?, snapshot(s.doc()?, section)?);
        for (before, after, name) in [(&plan_before, &plan_after, "plan"), (&sec_before, &sec_after, "section")] {
            for e in before.iter().filter(|e| e.1.is_empty() || e.2) {
                assert!(after.contains(e), "{name}: linking {source}:{seg} erased or moved user line {e:?}\nbefore {before:?}\nafter {after:?}");
            }
            let mut keys: Vec<&String> = after.iter().map(|e| &e.1).filter(|k| !k.is_empty()).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), n, "{name}: a slot is held twice after linking {source}:{seg}: {after:?}");
        }
        let linked = read_document(s.doc()?)?.links.iter().any(|l| l.a.entity_id == line && l.b.entity_id == source);
        assert!(linked, "the link linking {source}:{seg} made survives its own sweep\nbefore {sec_before:?}\nafter {sec_after:?}");
    }
    Ok(made)
}

#[test]
fn linking_rectangle_segments_to_section_lines_erases_and_adds_nothing() -> R {
    for (as_lines, reverse) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut s, plan, section, rect) = rectangle_session(as_lines)?;
        // Four separate LINEs synthesise no solid, so the section has no automatic line to link.
        if solid_cuts(s.doc()?)?.is_empty() {
            assert!(as_lines, "a closed rectangle pline shows its wall cut in the section");
            continue;
        }
        let made = link_every_marker(&mut s, plan, section, &rect, reverse)?;
        assert!(made >= 1, "at least one link made (lines {as_lines}, reverse {reverse})");
    }
    Ok(())
}

fn transparency(d: &Drawing, id: Id) -> Result<cadcraft_doc::Transparency, Box<dyn std::error::Error>> {
    Ok(d.entity(Handle(id.0)).ok_or("no entity")?.common.transparency)
}

#[test]
fn unaccepted_ai_lines_are_ghosted_and_accept_or_copy_clears_it() -> R {
    use cadcraft_doc::Transparency;
    let (mut s, _, section, _) = rectangle_session(false)?;
    let (ai, ..) = solid_cuts(s.doc()?)?.into_iter().find(|l| l.1 == section).ok_or("no solid cut")?;
    assert_eq!(transparency(s.doc()?, ai)?, Transparency::Percent(70), "a proposal draws faint");
    s.execute("editview", &json!({ "viewId": section.0 }))?;
    let before: Vec<Id> = DrawingProject::new(s.doc()?)?.entities(section).map(|e| e.id).collect();
    s.execute("copy", &json!({ "handles": [Handle(ai.0).hex()], "delta": [100000, 100000] }))?;
    let copy = DrawingProject::new(s.doc()?)?.entities(section).map(|e| e.id).find(|id| !before.contains(id)).ok_or("no copy")?;
    assert_eq!(transparency(s.doc()?, copy)?, Transparency::ByLayer, "a copy is the user's line, not a ghost");
    s.execute("accept", &json!({ "handles": [Handle(ai.0).hex()] }))?;
    assert_eq!(transparency(s.doc()?, ai)?, Transparency::ByLayer, "accepted: drawn like any line");
    Ok(())
}

#[test]
fn a_line_drawn_over_an_ai_polyline_erases_it_whole_and_undo_restores_it() -> R {
    let (mut s, _, section, _) = rectangle_session(false)?;
    let (ai, _, origin, poly) = solid_cuts(s.doc()?)?.into_iter().find(|l| l.1 == section).ok_or("no solid cut")?;
    s.execute("editview", &json!({ "viewId": section.0 }))?;
    // Along the first segment of the loop, a little inside both ends.
    let seg = poly.segments.first().ok_or("no segment")?;
    let (a, b) = (poly.start, seg.to);
    let lerp = |t: f64| [a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t];
    s.execute("line", &json!({ "points": [lerp(0.2), lerp(0.8)] }))?;
    assert!(s.doc()?.entity(Handle(ai.0)).is_none(), "the whole AI polyline is erased");
    assert!(read_document(s.doc()?)?.suppressed_proposals.contains(&origin.proposal_id), "and its slot suppressed");
    assert_eq!(holders(s.doc()?, &origin.proposal_id)?, (0, 0), "not re-proposed");
    s.undo()?;
    assert!(s.doc()?.entity(Handle(ai.0)).is_some(), "one undo restores it");
    assert!(!read_document(s.doc()?)?.suppressed_proposals.contains(&origin.proposal_id));
    // A line crossing it, not along it, leaves it alone.
    s.execute("line", &json!({ "points": [[lerp(0.5)[0] - 300.0, lerp(0.5)[1] - 300.0], [lerp(0.5)[0] + 300.0, lerp(0.5)[1] + 300.0]] }))?;
    assert!(s.doc()?.entity(Handle(ai.0)).is_some(), "a crossing line erases nothing");
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// T778: a new view starts with ghosted seen lines, beside the cut ones
// ---------------------------------------------------------------------------------------------

/// The pending seen lines of `view`: handle, and its ends rounded, the lower first.
fn seen(d: &Drawing, view: Id) -> Result<Vec<(Id, [i64; 4])>, Box<dyn std::error::Error>> {
    let mut out = Vec::new();
    for (id, v, o, p) in ai_lines(d)? {
        if v == view && !o.accepted && o.proposal_id.starts_with("solidseen:") {
            let end = p.segments.last().ok_or("no segment")?.to;
            let r = |q: lamb_core::geometry::Point2| [q.x.round() as i64, q.y.round() as i64];
            let (a, b) = (r(p.start).min(r(end)), r(p.start).max(r(end)));
            out.push((id, [a[0], a[1], b[0], b[1]]));
        }
    }
    out.sort_by_key(|x| x.1);
    Ok(out)
}

fn new_elevation(s: &mut Session, plan: Id, infer: bool) -> Result<Id, Box<dyn std::error::Error>> {
    let cut =
        json!({ "name": "E", "hostViewId": plan.0, "cutFrom": { "x": -1000, "y": -1000 }, "cutTo": { "x": 5000, "y": -1000 }, "inferLines": infer });
    Ok(Id(s.execute("newelevationline", &cut)?["viewId"].as_u64().ok_or("elevation id")?))
}

#[test]
fn a_new_elevation_starts_with_ghosted_seen_lines_and_no_other_view_gains_any() -> R {
    let (mut s, plan, section, rect) = rectangle_session(false)?;
    let others = (seen(s.doc()?, plan)?, seen(s.doc()?, section)?);
    assert_eq!(others, (vec![], vec![]), "the section cuts the only solid; the plan was there before");
    let off = new_elevation(&mut s, plan, false)?;
    assert!(seen(s.doc()?, off)?.is_empty(), "option off");
    let elev = new_elevation(&mut s, plan, true)?;
    let lines = seen(s.doc()?, elev)?;
    let outline = [[1000, 0, 1000, 2700], [1000, 0, 5000, 0], [1000, 2700, 5000, 2700], [5000, 0, 5000, 2700]];
    assert_eq!(lines.iter().map(|l| l.1).collect::<Vec<_>>(), outline);
    assert_eq!((seen(s.doc()?, plan)?, seen(s.doc()?, section)?), others);
    assert!(seen(s.doc()?, off)?.is_empty(), "a view that exists gains nothing");
    {
        let p = DrawingProject::new(s.doc()?)?;
        for (id, _) in &lines {
            let e = p.entity(*id).ok_or("gone")?;
            assert_eq!((e.role, e.layer_id), (lamb_core::model::LineRole::Seen, "WALL-EXT"));
            assert_eq!(transparency(s.doc()?, *id)?, cadcraft_doc::Transparency::Percent(70));
        }
        assert!(p.links().all(|l| lines.iter().all(|x| x.0 != l.a.entity_id && x.0 != l.b.entity_id)), "a ghost does not link");
    }

    // The wall moves: the same lines follow it.
    s.execute("editview", &json!({ "viewId": plan.0 }))?;
    s.execute("move", &json!({ "handles": [Handle(rect[0].0).hex()], "delta": [100, 0] }))?;
    let moved = seen(s.doc()?, elev)?;
    assert_eq!(moved.iter().map(|l| l.0).collect::<Vec<_>>(), lines.iter().map(|l| l.0).collect::<Vec<_>>());
    assert_eq!(moved.iter().map(|l| l.1[0]).collect::<Vec<_>>(), [1100, 1100, 1100, 5100]);
    s.undo()?;

    // Erased, a line stays away.
    s.execute("editview", &json!({ "viewId": elev.0 }))?;
    s.execute("erase", &json!({ "handles": [Handle(lines[2].0.0).hex()] }))?;
    poke(&mut s, plan, 1)?;
    assert_eq!(seen(s.doc()?, elev)?.len(), 3);

    // Accepted, the rest are the user's, and link where the elevation marks the wall.
    s.execute("accept", &json!({ "handles": [Handle(lines[0].0.0).hex()] }))?;
    poke(&mut s, plan, 2)?;
    assert!(seen(s.doc()?, elev)?.is_empty());
    assert!(s.doc()?.entity(Handle(lines[0].0.0)).is_some());
    let m = lamb_core::derivation::markers::compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, elev)?
        .into_iter()
        .find(|m| m.source_entity_id == rect[0] && m.position.x.round() == 1000.0)
        .ok_or("the wall has a seen marker")?;
    let t = {
        let p = DrawingProject::new(s.doc()?)?;
        let line = p.entity(lines[0].0).and_then(|e| e.polyline).ok_or("no line")?;
        let seg = lamb_core::geometry::polyline::resolved_segments(&line)[0];
        lamb_core::geometry::polyline::closest_point_on_segment(&seg, m.position).t
    };
    s.execute(
        "link",
        &json!({ "a": { "entityId": lines[0].0.0, "segmentIndex": 0, "segmentParam": t },
                 "b": { "entityId": rect[0].0, "segmentIndex": m.source_segment_index, "segmentParam": m.source_segment_param } }),
    )?;
    poke(&mut s, plan, 3)?;
    assert!(read_document(s.doc()?)?.links.iter().any(|l| [l.a.entity_id, l.b.entity_id].contains(&lines[0].0)), "the link holds");
    assert_eq!(seen(s.doc()?, elev)?.len(), 0, "and brings nothing back");
    Ok(())
}

#[test]
fn a_new_plan_sees_the_counter_below_its_cut() -> R {
    let (mut s, plan, ..) = rectangle_session(false)?;
    // A plan at 900 gives a counter drawn at 0 its height.
    s.execute("editview", &json!({ "viewId": plan.0 }))?;
    s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": 900, "inferLines": false }))?;
    s.execute("editview", &json!({ "viewId": plan.0 }))?;
    s.execute("pline", &json!({ "vertices": [[6000, 0], [8000, 0], [8000, 600], [6000, 600]], "closed": true }))?;
    let below = json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": -100, "cutHeightMm": 1300, "inferLines": true });
    let new = Id(s.execute("newoffsetplan", &below)?["viewId"].as_u64().ok_or("plan id")?);
    let lines: Vec<_> = seen(s.doc()?, new)?.into_iter().map(|l| l.1).filter(|l| l[0] >= 6000).collect();
    assert_eq!(lines, [[6000, 0, 6000, 600], [6000, 0, 8000, 0], [6000, 600, 8000, 600], [8000, 0, 8000, 600]]);
    assert!(seen(s.doc()?, plan)?.is_empty());
    Ok(())
}
