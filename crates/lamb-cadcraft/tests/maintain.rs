//! The link-maintenance observer (`maintain`): on the imported `u-wall-two-sections` fixture, ERASE
//! drops exactly the erased entity's links, a non-rigid STRETCH off a crossing drops the link (a
//! link exists only where its lines cross, LAMB T514), a line drawn through a hollow marker auto-links, an unlinked MOVE leaves links alone, and
//! a rigidly moved linked segment carries its partner across views (travel) only when the link is
//! in the selection's travel set — the circles its selection boxes and clicks picked (LAMB T753), none after Esc —
//! and is dropped otherwise, erasing a line never erases its partner, a marker fills in both views
//! whichever segment of its source the link names, each in the command's own undo step — and a FILLET's virtual corner tag follows a PEDIT vertex insert (`corners`), and same-layer lines that come to meet at a marker link themselves unless unlinked or stacked (LAMB T598), and whatever an edit leaves alone at a marker links too (LAMB T650).
//!
//! The command registry is process-global, so registration goes through one `Once`.

use std::collections::BTreeMap;
use std::path::Path;

use cadcraft_doc::{Drawing, Handle};
use cadcraft_engine::Session;
use lamb_cadcraft::{DrawingProject, commands, install, maintain_links, project_to_drawing, read_document, view_block_name};
use lamb_core::derivation::linking::link_still_coincides;
use lamb_core::derivation::markers::{MarkerShape, compute_link_markers_for_view, compute_markers_for_view};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::derivation::resolve::{ProvenanceKind, resolve_seen_z};
use lamb_core::geometry::polyline::resolved_segments;
use lamb_core::geometry::{Point2, Polyline2};
use lamb_core::model::{AnyView, Id, LinkRecord, Project};
use lamb_core::persistence::files_to_project;
use serde_json::json;

type R = Result<(), Box<dyn std::error::Error>>;

fn load(name: &str) -> Result<Project, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb").join(format!("{name}.lamb.json"));
    let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(files_to_project(&files).map_err(|e| format!("{e:?}"))?)
}

/// [`install`], minus the AI / solid-cut sweep observer: these tests gate link maintenance alone
/// (the sweeps' own session tests are in `tests/sweeps.rs`).
fn install_link_maintenance(s: &mut Session) {
    install(s);
    s.observers.retain(|o| !std::ptr::fn_addr_eq(*o, lamb_cadcraft::sweep_observer as cadcraft_engine::AfterCommand));
}

fn links(s: &Session) -> Result<Vec<LinkRecord>, Box<dyn std::error::Error>> {
    Ok(read_document(s.doc()?)?.links)
}

fn hex(id: Id) -> String {
    Handle(id.0).hex()
}

fn view_of(d: &Drawing, entity: Id) -> Result<Id, String> {
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    p.entity_view_id(entity).ok_or_else(|| format!("{entity} in no view"))
}

fn is_plan(d: &Drawing, view: Id) -> Result<bool, String> {
    let doc = read_document(d).map_err(|e| e.to_string())?;
    Ok(doc.views.iter().any(|v| v.id() == view && matches!(v, AnyView::Plan(_))))
}

fn on(link: &LinkRecord, e: Id) -> bool {
    link.a.entity_id == e || link.b.entity_id == e
}

/// The LAMB commands plus the process-global hooks (FILLET's virtual corners, rounded drawing).
fn register() {
    commands::install_app().expect("register LAMB");
}

fn poly(d: &Drawing, e: Id) -> Result<Polyline2, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    Ok(p.entity(e).and_then(|x| x.polyline.map(std::borrow::Cow::into_owned)).ok_or("no polyline")?)
}

#[test]
#[allow(clippy::cognitive_complexity)]
fn link_observer_maintains_links() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    assert_eq!(original.len(), 3, "fixture has 3 links");
    {
        let p = DrawingProject::new(&d)?;
        for l in &original {
            assert!(link_still_coincides(&p, l)?, "untouched link {} holds", l.id);
        }
    }
    // An identical before/after changes nothing.
    let mut same = d.clone();
    assert!(maintain_links(&d, &mut same, "t", &[])?.is_empty());

    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install(&mut s);
    install(&mut s);
    assert_eq!(
        s.observers.len(),
        19,
        "install is idempotent: flatten-Z, corner, ceiling plan, kept segment, link, tag follow, opening note, sweep, assembly edit, repeat parameter, assembly, sheet freeze, view scale, bubble, title block, annotation, viewport title, layer hatch, then hole observer"
    );
    install_link_maintenance(&mut s);

    // --- ERASE a linked plan entity: exactly its links go; one undo restores both.
    let plan_end = {
        let d = s.doc()?;
        let mut found = None;
        for l in &original {
            for e in [l.a.entity_id, l.b.entity_id] {
                if found.is_none() && is_plan(d, view_of(d, e)?)? {
                    found = Some(e);
                }
            }
        }
        found.ok_or("no plan-side link end")?
    };
    let plan_view = view_of(s.doc()?, plan_end)?;
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.execute("erase", &json!({"handles": [hex(plan_end)]}))?;
    let kept: Vec<LinkRecord> = original.iter().filter(|l| !on(l, plan_end)).cloned().collect();
    assert!(kept.len() < original.len());
    assert_eq!(links(&s)?, kept, "erase drops exactly the erased entity's links");
    s.undo()?;
    assert!(s.doc()?.entity(Handle(plan_end.0)).is_some(), "undo restores the entity");
    assert_eq!(links(&s)?, original, "and its links");

    // --- STRETCH one end of a linked section line (non-rigid, so no travel): its links are
    // dropped; one undo brings them back.
    // One undo step each. A rigid MOVE along the cut travels instead (`rigid_move_travels_partner`).
    let (sec_end, sec_view) = {
        let d = s.doc()?;
        let mut found = None;
        for l in &original {
            for e in [l.a.entity_id, l.b.entity_id] {
                let v = view_of(d, e)?;
                if found.is_none() && !is_plan(d, v)? {
                    found = Some((e, v));
                }
            }
        }
        found.ok_or("no section-side link end")?
    };
    let sec_links: Vec<Id> = original.iter().filter(|l| on(l, sec_end)).map(|l| l.id).collect();
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    let plan_poly = poly(s.doc()?, plan_end)?;
    let top = {
        let segs = resolved_segments(&poly(s.doc()?, sec_end)?);
        let (a, b) = (segs[0].from, segs[segs.len() - 1].to);
        if a.y > b.y { a } else { b }
    };
    let window = |x: f64, y: f64| json!([[x - 50.0, y - 50.0], [x + 50.0, y + 50.0]]);
    s.execute("stretch", &json!({"window": window(top.x, top.y), "delta": [3000, 0]}))?;
    assert_eq!(poly(s.doc()?, plan_end)?, plan_poly, "a non-rigid edit travels nothing");
    let kept: Vec<LinkRecord> = original.iter().filter(|l| !sec_links.contains(&l.id)).cloned().collect();
    assert_eq!(links(&s)?, kept, "a broken crossing drops the link");
    s.undo()?;
    assert_eq!(links(&s)?, original, "one undo: as imported");

    // --- A line drawn through a hollow marker auto-links; undo removes line and link together.
    // The fixture's markers are all filled, so erase the section end first to hollow its markers.
    s.execute("erase", &json!({"handles": [hex(sec_end)]}))?;
    let without_sec: Vec<LinkRecord> = original.iter().filter(|l| !on(l, sec_end)).cloned().collect();
    assert_eq!(links(&s)?, without_sec);
    let view = sec_view;
    let marker = {
        let p = DrawingProject::new(s.doc()?)?;
        compute_markers_for_view(&p, view)?.into_iter().find(|m| !m.filled).ok_or("no hollow marker after the erase")?
    };
    let layer = {
        let p = DrawingProject::new(s.doc()?)?;
        p.entity(marker.source_entity_id).ok_or("marker source missing")?.layer_id.to_owned()
    };
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("layer.current", &json!({"name": layer}))?;
    let before_line: Vec<Handle> = s.doc()?.block(&view_block_name(view)).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default();
    let (x, y) = (marker.position.x, marker.position.y);
    s.execute("line", &json!({"points": [[x - 500.0, y - 500.0], [x + 500.0, y + 500.0]]}))?;
    let new_line = s
        .doc()?
        .block(&view_block_name(view))
        .and_then(|b| b.entities.iter().map(|e| e.handle).find(|h| !before_line.contains(h)))
        .ok_or("line not drawn in the view block")?;
    let now = links(&s)?;
    let created: Vec<&LinkRecord> = now.iter().filter(|l| !original.iter().any(|o| o.id == l.id)).collect();
    assert_eq!(created.len(), 1, "one automatic link: {created:?}");
    {
        let p = DrawingProject::new(s.doc()?)?;
        let found = p.links_for_segment(Id(new_line.0), 0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].other.entity_id, marker.source_entity_id);
    }
    s.undo()?;
    assert!(s.doc()?.entity(new_line).is_none(), "undo removes the line");
    assert_eq!(links(&s)?, without_sec, "and the link");
    s.undo()?; // layer.current
    s.undo()?; // erase
    assert!(s.doc()?.entity(Handle(sec_end.0)).is_some(), "the erased section line is back");
    assert_eq!(links(&s)?, original);

    // --- Moving an unlinked line leaves links identical (the LAMB slot is not rewritten).
    // Every fixture line is linked, so draw one well clear of the plan's markers first.
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    let before_draw = links(&s)?;
    s.execute("line", &json!({"points": [[-90000, -90000], [-85000, -90000]]}))?;
    assert_eq!(links(&s)?, before_draw, "a line through no marker forms no link");
    let unlinked = s.doc()?.block(&view_block_name(plan_view)).and_then(|b| b.entities.iter().map(|e| e.handle).max()).ok_or("no plan entity")?;
    let ext_before = s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned();
    s.execute("move", &json!({"handles": [unlinked.hex()], "delta": [123, 45]}))?;
    assert_eq!(links(&s)?, original);
    assert_eq!(s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned(), ext_before, "LAMB slot untouched");
    Ok(())
}

/// Runs one command on a copy of `d` in a session WITHOUT the observer, then `maintain_links` on it
/// with travel set `travel`: the report the observer would have acted on.
fn raw_report(
    d: &Drawing,
    view: Id,
    cmd: &str,
    args: &serde_json::Value,
    travel: &[Id],
) -> Result<(Drawing, lamb_cadcraft::MaintenanceReport), Box<dyn std::error::Error>> {
    let mut s = Session::new();
    s.open_drawing(d.clone(), "raw", None);
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute(cmd, args)?;
    let mut after = s.doc()?.clone();
    let report = maintain_links(d, &mut after, "t", travel)?;
    Ok((after, report))
}

fn anchor_point(d: &Drawing, link: &LinkRecord, e: Id) -> Result<Point2, Box<dyn std::error::Error>> {
    let anchor = if link.a.entity_id == e { &link.a } else { &link.b };
    let seg = resolved_segments(&poly(d, e)?).into_iter().nth(anchor.segment_index).ok_or("no segment")?;
    let t = anchor.segment_param;
    Ok(Point2 { x: seg.from.x + (seg.to.x - seg.from.x) * t, y: seg.from.y + (seg.to.y - seg.from.y) * t })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// `original`'s links, none dropped or stale, each holding, and `travelled` unchanged.
fn all_hold(s: &Session, original: &[LinkRecord], travelled: &LinkRecord) -> R {
    let now = links(s)?;
    assert_eq!(now.iter().map(|l| l.id).collect::<Vec<_>>(), original.iter().map(|l| l.id).collect::<Vec<_>>(), "nothing dropped");
    let p = DrawingProject::new(s.doc()?)?;
    for l in &now {
        assert!(l.stale.is_none() && link_still_coincides(&p, l)?, "link {} holds, not stale", l.id);
    }
    assert_eq!(&find_link(&now, travelled.id)?, travelled, "the travelled link's anchors unchanged");
    Ok(())
}

/// §13 phase 3 gate: STRETCH a linked plan line, its link in the travel set → the section follows in
/// one undo step; the same from the section side. Moving both ends travels nothing.
#[test]
fn rigid_move_travels_partner() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    // The crossbar link: plan wall segment 1 (0,0)-(10000,0) ↔ a section line at u = 1000. The
    // crossbar's cut line runs plan +Y, so a plan delta (0, k) is a section delta (k, 0).
    let link = original.iter().find(|l| l.a.segment_index == 1 || l.b.segment_index == 1).ok_or("no seg-1 link")?.clone();
    let (plan_e, sec_e) =
        if is_plan(&d, view_of(&d, link.a.entity_id)?)? { (link.a.entity_id, link.b.entity_id) } else { (link.b.entity_id, link.a.entity_id) };
    let i = if link.a.entity_id == plan_e { link.a.segment_index } else { link.b.segment_index };
    let (plan_view, sec_view) = (view_of(&d, plan_e)?, view_of(&d, sec_e)?);
    let seg = resolved_segments(&poly(&d, plan_e)?).into_iter().nth(i).ok_or("no plan segment")?;
    let (lo, hi) = (seg.from.x.min(seg.to.x), seg.from.x.max(seg.to.x));
    let stretch = json!({"window": [[lo - 100.0, seg.from.y - 100.0], [hi + 100.0, seg.from.y + 100.0]], "delta": [0, 1000]});

    // The gate, plan side. The report names the section partner.
    let (_, report) = raw_report(&d, plan_view, "stretch", &stretch, &[link.id])?;
    assert_eq!(report.travelled, vec![sec_e], "{report:?}");
    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    let sec_before = anchor_point(s.doc()?, &link, sec_e)?;
    let ext_before = s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned();
    let (plan_ent, sec_ent) = (s.doc()?.entity(Handle(plan_e.0)).cloned(), s.doc()?.entity(Handle(sec_e.0)).cloned());
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.set_travel(vec![link.id.0]);
    s.execute("stretch", &stretch)?;
    let sec_after = anchor_point(s.doc()?, &link, sec_e)?;
    assert!(close(sec_after.x - sec_before.x, 1000.0) && close(sec_after.y, sec_before.y), "section anchor {sec_before:?} -> {sec_after:?}");
    {
        let p = DrawingProject::new(s.doc()?)?;
        assert!(link_still_coincides(&p, &link)?, "the travelled link holds");
    }
    // The partner's ray-slid legs keep their links' anchor points, not their params (LAMB T567 step 0e).
    all_hold(&s, &original, &link)?;
    s.undo()?;
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent, "one undo restores the plan entity");
    assert_eq!(s.doc()?.entity(Handle(sec_e.0)).cloned(), sec_ent, "and the section entity");
    assert_eq!(s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned(), ext_before, "and the LAMB slot, byte-identical");

    // Section side: MOVE the section line along u → the plan segment slides along the cut, its
    // neighbours ray-slide, vertex count unchanged.
    let mv = json!({"handles": [hex(sec_e)], "delta": [1000, 0]});
    let (_, report) = raw_report(&d, sec_view, "move", &mv, &[link.id])?;
    assert_eq!(report.travelled, vec![plan_e], "{report:?}");
    let before = poly(s.doc()?, plan_e)?;
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    s.set_travel(vec![link.id.0]);
    s.execute("move", &mv)?;
    let after = poly(s.doc()?, plan_e)?;
    assert_eq!(after.segments.len(), before.segments.len(), "vertex count unchanged");
    let (b, a) = (resolved_segments(&before), resolved_segments(&after));
    for (pb, pa) in [(b[i].from, a[i].from), (b[i].to, a[i].to)] {
        assert!(close(pa.x, pb.x) && close(pa.y - pb.y, 1000.0), "segment {i} slid along the cut: {pb:?} -> {pa:?}");
    }
    assert_eq!(a[i - 1].from, b[i - 1].from, "the neighbour's far end stays put");
    assert!(close(a[i - 1].to.x, b[i - 1].to.x), "the neighbour ray-slides along itself");
    all_hold(&s, &original, &link)?;
    s.undo()?;
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent);
    assert_eq!(s.doc()?.entity(Handle(sec_e.0)).cloned(), sec_ent);
    assert_eq!(s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned(), ext_before);

    // Both ends moved in one command: the user moved both, nothing travels.
    let (after, report) = raw_report(&d, plan_view, "move", &json!({"handles": [hex(plan_e), hex(sec_e)], "delta": [0, 500]}), &[link.id])?;
    assert!(report.travelled.is_empty(), "{report:?}");
    assert!(poly(&after, plan_e)? != poly(&d, plan_e)? && poly(&after, sec_e)? != poly(&d, sec_e)?, "both ends really moved");

    // One endpoint of the plan segment moved: the wall turns, and the face follows its crossing (LAMB T755).
    let one_end = json!({"window": [[seg.to.x - 100.0, seg.to.y - 100.0], [seg.to.x + 100.0, seg.to.y + 100.0]], "delta": [0, 1000]});
    let (after, report) = raw_report(&d, plan_view, "stretch", &one_end, &[link.id])?;
    assert_eq!(report.travelled, vec![sec_e], "{report:?}");
    let kept = find_link(&read_document(&after)?.links, link.id)?;
    assert_eq!((seg_on(&kept, plan_e), seg_on(&kept, sec_e)), (seg_on(&link, plan_e), seg_on(&link, sec_e)), "{report:?}");
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &kept)?);
    Ok(())
}

/// The crossbar link (plan wall segment 1 (0,0)-(10000,0) crossed at (5000,0) ↔ the section line
/// at u = 1000), its plan and section entities, and their views.
fn crossbar(d: &Drawing) -> Result<(LinkRecord, Id, Id, Id), Box<dyn std::error::Error>> {
    let link = read_document(d)?.links.into_iter().find(|l| l.a.segment_index == 1 || l.b.segment_index == 1).ok_or("no seg-1 link")?;
    let (plan_e, sec_e) =
        if is_plan(d, view_of(d, link.a.entity_id)?)? { (link.a.entity_id, link.b.entity_id) } else { (link.b.entity_id, link.a.entity_id) };
    let plan_view = view_of(d, plan_e)?;
    Ok((link, plan_e, sec_e, plan_view))
}

/// Every marker `source` makes in `view` — hollow or filled.
fn markers_from(d: &Drawing, view: Id, source: Id) -> Result<Vec<lamb_core::derivation::markers::Marker>, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    Ok(compute_markers_for_view(&p, view)?.into_iter().filter(|m| m.source_entity_id == source).collect())
}

/// T367 + LAMB T514: the same rigid STRETCH with the link outside the travel set leaves the section
/// partner where it is and drops the link — a link exists only where its lines cross; one undo
/// restores both. A section line MOVEd off its marker the same way drops its link and leaves both
/// markers hollow.
#[test]
fn outside_the_travel_set_a_rigid_move_drops_the_link() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    let (link, plan_e, sec_e, plan_view) = crossbar(&d)?;
    let sec_view = view_of(&d, sec_e)?;
    let stretch = json!({"window": [[-100, -100], [10100, 100]], "delta": [0, 1000]});

    let (_, report) = raw_report(&d, plan_view, "stretch", &stretch, &[])?;
    assert!(report.travelled.is_empty(), "{report:?}");
    assert!(report.separated.contains(&link.id), "{report:?}");

    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    let (plan_ent, sec_poly) = (s.doc()?.entity(Handle(plan_e.0)).cloned(), poly(s.doc()?, sec_e)?);
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    assert!(s.travel().is_empty());
    s.execute("stretch", &stretch)?;
    assert!(s.doc()?.entity(Handle(plan_e.0)).cloned() != plan_ent, "the plan wall moved");
    assert_eq!(poly(s.doc()?, sec_e)?, sec_poly, "the section partner did not travel");
    assert!(find_link(&links(&s)?, link.id).is_err(), "the link is dropped");
    s.undo()?;
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent);
    assert_eq!(links(&s)?, original, "undo brings the link back");

    // The section line moved along u, off its marker: link gone, both markers hollow; undo: back.
    let filled = |d: &Drawing| -> Result<(bool, bool), Box<dyn std::error::Error>> {
        let plan_side = markers_from(d, plan_view, sec_e)?;
        let sec_side = markers_from(d, sec_view, plan_e)?;
        assert!(!plan_side.is_empty() && !sec_side.is_empty(), "a marker on each side");
        Ok((plan_side.iter().any(|m| m.filled), sec_side.iter().any(|m| m.filled)))
    };
    assert_eq!(filled(s.doc()?)?, (true, true), "linked: filled on both sides");
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    s.execute("move", &json!({"handles": [hex(sec_e)], "delta": [500, 0]}))?;
    let now = links(&s)?;
    assert!(!now.iter().any(|l| on(l, sec_e)), "every link on the moved line is dropped: {now:?}");
    assert_eq!(filled(s.doc()?)?, (false, false), "both markers hollow");
    s.undo()?;
    assert_eq!(links(&s)?, original, "undo brings the link back");
    assert_eq!(filled(s.doc()?)?, (true, true));
    Ok(())
}

/// T367, T753, through real idle input in the plan: a crossing box over the wall's circle puts its
/// link in the travel set, Esc clears it, and an interactive MOVE carries the section partner — the
/// set dies with the selection afterwards.
#[test]
fn a_crossing_box_over_a_circle_carries_its_link() -> R {
    use cadcraft_engine::Input;
    use cadcraft_geom::Vec2;

    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (link, plan_e, sec_e, plan_view) = crossbar(&d)?;
    let at = markers_from(&d, plan_view, sec_e)?.into_iter().find(|m| m.filled).ok_or("no filled marker")?.position;
    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    let boxed = |s: &mut Session, a: (f64, f64), b: (f64, f64)| -> R {
        assert!(s.begin_window(Vec2::new(a.0, a.1)), "box opened");
        s.idle_click(Vec2::new(b.0, b.1), false)?;
        Ok(())
    };
    let crossing = |s: &mut Session| boxed(s, (at.x + 10.0, at.y + 10.0), (at.x - 10.0, at.y - 10.0));

    crossing(&mut s)?;
    let sel = s.selection();
    assert!(sel.contains(&Handle(plan_e.0)), "the crossing box caught the wall: {sel:?}");
    assert_eq!(s.travel(), vec![link.id.0], "the circle's link");
    s.cancel();
    assert!(s.selection().is_empty() && s.travel().is_empty(), "Esc clears");

    crossing(&mut s)?;
    let sec_before = anchor_point(s.doc()?, &link, sec_e)?;
    s.start("move")?;
    s.input(Input::Point(Vec2::new(0.0, 0.0)))?;
    s.input(Input::Point(Vec2::new(0.0, 1000.0)))?;
    assert!(s.running.is_none(), "MOVE finished");
    let sec_after = anchor_point(s.doc()?, &link, sec_e)?;
    assert!(close(sec_after.x - sec_before.x, 1000.0) && close(sec_after.y, sec_before.y), "section anchor {sec_before:?} -> {sec_after:?}");
    {
        let p = DrawingProject::new(s.doc()?)?;
        assert!(link_still_coincides(&p, &find_link(&links(&s)?, link.id)?)?, "the travelled link holds");
    }
    assert!(s.selection().is_empty() && s.travel().is_empty(), "the set died with the selection");
    s.undo()?;
    assert_eq!(anchor_point(s.doc()?, &link, sec_e)?, sec_before, "one undo puts the partner back");
    Ok(())
}

fn block_handles(d: &Drawing, view: Id) -> Vec<Handle> {
    d.block(&view_block_name(view)).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default()
}

/// Draws a cutting line on layer `0` in `view` (so it never auto-links) and returns its handle.
fn draw_edge(s: &mut Session, view: Id, from: [f64; 2], to: [f64; 2]) -> Result<Handle, Box<dyn std::error::Error>> {
    let before = block_handles(s.doc()?, view);
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("layer.current", &json!({"name": "0"}))?;
    s.execute("line", &json!({"points": [from, to]}))?;
    Ok(block_handles(s.doc()?, view).into_iter().find(|h| !before.contains(h)).ok_or("edge not drawn")?)
}

fn find_link(links: &[LinkRecord], id: Id) -> Result<LinkRecord, String> {
    links.iter().find(|l| l.id == id).cloned().ok_or_else(|| format!("link {id} gone"))
}

fn joins(l: &LinkRecord, x: Id, y: Id) -> bool {
    (l.a.entity_id == x && l.b.entity_id == y) || (l.a.entity_id == y && l.b.entity_id == x)
}

/// §13 phase 3 gate: TRIM a linked line → the link is maintained on the piece that still holds its
/// anchor (same id), removed when the anchor was cut away; BREAK the same; from either view. The
/// piece holding the object's start keeps its handle, the others are new.
#[test]
fn trim_reanchors_links() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    // The crossbar link: plan wall segment 1 (0,0)-(10000,0) crossed at (5000,0) ↔ the section line
    // (1000,0)-(1000,2700) anchored at (1000,1000).
    let link = original.iter().find(|l| l.a.segment_index == 1 || l.b.segment_index == 1).ok_or("no seg-1 link")?.clone();
    let (plan_e, sec_e) =
        if is_plan(&d, view_of(&d, link.a.entity_id)?)? { (link.a.entity_id, link.b.entity_id) } else { (link.b.entity_id, link.a.entity_id) };
    let (plan_view, sec_view) = (view_of(&d, plan_e)?, view_of(&d, sec_e)?);

    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    // Two cutting edges across segment 1, away from the crossing.
    let e1 = draw_edge(&mut s, plan_view, [7000.0, -500.0], [7000.0, 500.0])?;
    let e2 = draw_edge(&mut s, plan_view, [8000.0, -500.0], [8000.0, 500.0])?;
    assert_eq!(links(&s)?, original, "edges on layer 0 link nothing");
    let base = s.doc()?.clone();
    let edges = json!([e1.hex(), e2.hex()]);

    // --- The gate: trim the far span.
    let far = json!({"handle": hex(plan_e), "pick": [7500, 0], "edges": edges});
    let (_, report) = raw_report(&base, plan_view, "trim", &far, &[])?;
    assert!(report.reanchored.contains(&link.id), "{report:?}");
    assert!(report.dropped.is_empty() && report.created.is_empty(), "{report:?}");
    let ext_before = s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned();
    let plan_ent = s.doc()?.entity(Handle(plan_e.0)).cloned();
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.execute("trim", &far)?;
    let now = links(&s)?;
    assert_eq!(now.len(), original.len(), "link count unchanged: {now:?}");
    let l = find_link(&now, link.id)?;
    assert_eq!((l.origin, &l.created_at, &l.created_by, l.stale), (link.origin, &link.created_at, &link.created_by, None));
    let new_plan = if l.a.entity_id == sec_e { l.b.entity_id } else { l.a.entity_id };
    assert_eq!(new_plan, plan_e, "the piece from the start keeps the handle and holds the crossing");
    assert_eq!(now.iter().filter(|x| joins(x, new_plan, sec_e)).count(), 1, "exactly one link joins the pair");
    {
        let p = DrawingProject::new(s.doc()?)?;
        for x in &now {
            assert!(link_still_coincides(&p, x)?, "link {} holds after the trim", x.id);
        }
    }
    s.undo()?;
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent, "one undo restores the plan entity");
    assert_eq!(s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned(), ext_before, "and the LAMB slot, byte-identical");

    // --- Trimming the span holding the crossing removes that link; it is not re-formed.
    let e3 = draw_edge(&mut s, plan_view, [4000.0, -500.0], [4000.0, 500.0])?;
    let e4 = draw_edge(&mut s, plan_view, [6000.0, -500.0], [6000.0, 500.0])?;
    let base2 = s.doc()?.clone();
    let near = json!({"handle": hex(plan_e), "pick": [5000, 0], "edges": [e3.hex(), e4.hex()]});
    let (after, report) = raw_report(&base2, plan_view, "trim", &near, &[])?;
    assert_eq!(report.separated, vec![link.id], "{report:?}");
    assert!(report.created.is_empty(), "{report:?}");
    let after_links = read_document(&after)?.links;
    assert_eq!(after_links.len(), original.len() - 1);
    assert!(!after_links.iter().any(|x| on(x, sec_e)), "nothing re-formed on the section line");

    // --- BREAK across the line on one side of the crossing: the link lands on the piece holding it.
    let brk = json!({"handle": hex(plan_e), "p1": [7000, 0], "p2": [8000, 0]});
    let (after, report) = raw_report(&base, plan_view, "break", &brk, &[])?;
    assert!(report.reanchored.contains(&link.id) && report.dropped.is_empty(), "{report:?}");
    let l = find_link(&read_document(&after)?.links, link.id)?;
    let piece = if l.a.entity_id == sec_e { l.b.entity_id } else { l.a.entity_id };
    assert_eq!(piece, plan_e, "the piece from the start keeps the handle and holds the crossing");
    let at = anchor_point(&after, &l, piece)?;
    assert!(close(at.x, 5000.0) && close(at.y, 0.0), "anchor still at the crossing: {at:?}");
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &l)?);

    // --- Section side: cut the section line above its anchor at z = 1000, trim the top away.
    let e5 = draw_edge(&mut s, sec_view, [500.0, 2000.0], [1500.0, 2000.0])?;
    let base3 = s.doc()?.clone();
    let top = json!({"handle": hex(sec_e), "pick": [1000, 2500], "edges": [e5.hex()]});
    let (after, report) = raw_report(&base3, sec_view, "trim", &top, &[])?;
    assert_eq!(report.reanchored, vec![link.id], "{report:?}");
    assert!(report.dropped.is_empty() && report.created.is_empty(), "{report:?}");
    let l = find_link(&read_document(&after)?.links, link.id)?;
    assert!(on(&l, sec_e) && on(&l, plan_e) && l.stale.is_none());
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &l)?);
    // Trimming the bottom (holding the anchor) away removes it instead.
    let bottom = json!({"handle": hex(sec_e), "pick": [1000, 500], "edges": [e5.hex()]});
    let (_, report) = raw_report(&base3, sec_view, "trim", &bottom, &[])?;
    assert_eq!(report.separated, vec![link.id], "{report:?}");
    Ok(())
}

/// TRIM a span before the crossing: the object keeps its handle on the piece from its start, and
/// the link lands on the new piece holding the crossing.
#[test]
fn trim_before_the_crossing_moves_the_link_to_the_new_piece() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (link, plan_e, sec_e, plan_view) = crossbar(&d)?;
    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    let e1 = draw_edge(&mut s, plan_view, [2000.0, -500.0], [2000.0, 500.0])?;
    let e2 = draw_edge(&mut s, plan_view, [3000.0, -500.0], [3000.0, 500.0])?;
    let base = s.doc()?.clone();
    let handles_before = block_handles(&base, plan_view);
    let args = json!({"handle": hex(plan_e), "pick": [2500, 0], "edges": [e1.hex(), e2.hex()]});
    let (after, report) = raw_report(&base, plan_view, "trim", &args, &[])?;
    assert!(report.reanchored.contains(&link.id) && report.dropped.is_empty() && report.separated.is_empty(), "{report:?}");
    let l = find_link(&read_document(&after)?.links, link.id)?;
    let piece = if l.a.entity_id == sec_e { l.b.entity_id } else { l.a.entity_id };
    assert!(!handles_before.contains(&Handle(piece.0)) && after.entity(Handle(piece.0)).is_some(), "plan end on a new piece");
    let at = anchor_point(&after, &l, piece)?;
    assert!(close(at.x, 5000.0) && close(at.y, 0.0), "anchor still at the crossing: {at:?}");
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &l)?);
    Ok(())
}

/// LAMB T514: erasing a line never erases its partner, travel set or not — the link is dropped and
/// the partner's marker turns hollow; one undo restores line and link.
#[test]
fn erase_never_takes_partners() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    let (link, plan_e, sec_e, _) = crossbar(&d)?;
    let sec_view = view_of(&d, sec_e)?;
    let erase = json!({"handles": [hex(sec_e)]});
    let plan_anchor = if link.a.entity_id == plan_e { link.a.clone() } else { link.b.clone() };
    // The marker the plan wall makes in the section, at the link's plan anchor segment.
    let plan_marker_filled = |d: &Drawing| -> Result<bool, Box<dyn std::error::Error>> {
        let ms = markers_from(d, sec_view, plan_e)?;
        let m = ms.iter().find(|m| m.source_segment_index == plan_anchor.segment_index).ok_or("no plan-wall marker in the section")?;
        Ok(m.filled)
    };

    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    assert!(plan_marker_filled(s.doc()?)?);
    let ext_before = s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned();
    let plan_ent = s.doc()?.entity(Handle(plan_e.0)).cloned();
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    s.set_travel(vec![link.id.0]);
    s.execute("erase", &erase)?;
    assert!(s.doc()?.entity(Handle(sec_e.0)).is_none(), "the section line is erased");
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent, "its plan partner stays, unchanged");
    assert!(find_link(&links(&s)?, link.id).is_err(), "the link is gone");
    assert!(!plan_marker_filled(s.doc()?)?, "the plan wall's marker is hollow");
    s.undo()?;
    assert!(s.doc()?.entity(Handle(sec_e.0)).is_some(), "one undo restores the line");
    assert_eq!(links(&s)?, original, "and its link");
    assert_eq!(s.doc()?.ext.get(lamb_cadcraft::EXT_KEY).cloned(), ext_before, "and the LAMB slot, byte-identical");
    Ok(())
}

/// LAMB T514: a section polyline whose vertex sits on the plan cut makes two plan markers at one
/// point (segment 0 ends there, segment 1 starts there). Linked on segment 0 only, both are filled,
/// and so is the section-side marker: a link fills its marker in both views.
#[test]
fn a_link_fills_its_marker_in_both_views_whatever_the_segment() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (link, plan_e, sec_e, plan_view) = crossbar(&d)?;
    let sec_view = view_of(&d, sec_e)?;
    let plan_anchor = if link.a.entity_id == plan_e { link.a.clone() } else { link.b.clone() };
    let mut s = Session::new();
    s.open_drawing(d.clone(), "u-wall", None);
    install_link_maintenance(&mut s);
    // Where the plan wall crosses the section, in the section's local space: (u, plan cut z).
    let sec_marker = |d: &Drawing| -> Result<lamb_core::derivation::markers::Marker, Box<dyn std::error::Error>> {
        Ok(markers_from(d, sec_view, plan_e)?.into_iter().find(|m| m.source_segment_index == plan_anchor.segment_index).ok_or("no marker")?)
    };
    let at = sec_marker(s.doc()?)?.position;
    let layer = {
        let p = DrawingProject::new(s.doc()?)?;
        p.entity(sec_e).ok_or("no section line")?.layer_id.to_owned()
    };
    // Replace the section line by a polyline through the same point, bent there.
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    s.execute("erase", &json!({"handles": [hex(sec_e)]}))?;
    s.execute("layer.current", &json!({"name": layer}))?;
    let before = block_handles(s.doc()?, sec_view);
    s.execute("pline", &json!({"vertices": [[at.x, at.y - 1000.0], [at.x, at.y], [at.x + 600.0, at.y + 1000.0]]}))?;
    let pl = Id(block_handles(s.doc()?, sec_view).into_iter().find(|h| !before.contains(h)).ok_or("pline not drawn")?.0);
    // Clear whatever auto-linked, then link segment 0 alone.
    for l in links(&s)?.into_iter().filter(|l| on(l, pl)) {
        s.execute("unlink", &json!({"linkId": l.id.0}))?;
    }
    let plan_markers = markers_from(s.doc()?, plan_view, pl)?;
    assert_eq!(plan_markers.len(), 2, "segments 0 and 1 each make a plan marker: {plan_markers:?}");
    assert!(plan_markers.iter().all(|m| !m.filled), "unlinked: hollow");
    assert!(!sec_marker(s.doc()?)?.filled, "unlinked: the section-side marker hollow too");
    s.execute(
        "link",
        &json!({
            "a": {"entityId": pl.0, "segmentIndex": 0, "segmentParam": 1.0},
            "b": {"entityId": plan_e.0, "segmentIndex": plan_anchor.segment_index, "segmentParam": plan_anchor.segment_param},
        }),
    )?;
    let plan_markers = markers_from(s.doc()?, plan_view, pl)?;
    assert!(plan_markers.iter().all(|m| m.filled), "both plan markers filled: {plan_markers:?}");
    assert!(sec_marker(s.doc()?)?.filled, "and the section-side marker");
    Ok(())
}

/// T332: through `install`, a PEDIT vertex insert before a filleted vertex moves its tag with it,
/// the drawn arc stays at the same corner, and undo puts the old index back.
#[test]
fn corner_tag_follows_a_vertex_insert() -> R {
    use cadcraft_doc::{EntityKind, Space};
    use cadcraft_render::{Options, build};
    use lamb_cadcraft::read_entity_data;

    register();
    let mut s = Session::new();
    s.new_drawing(true);
    install_link_maintenance(&mut s);
    let r = s.execute("pline", &json!({"vertices": [[0, 0], [100, 0], [100, 80]]}))?;
    let hx = r["handle"].as_str().ok_or("no handle")?.to_owned();
    let h = Handle::parse_hex(&hx).ok_or("bad handle")?;
    s.execute("fillet", &json!({"h1": hx, "p1": [50, 0], "h2": hx, "p2": [100, 40], "radius": 10}))?;
    let index = |s: &Session| -> Result<Vec<usize>, Box<dyn std::error::Error>> {
        let e = s.doc()?.entity(h).ok_or("no entity")?;
        Ok(read_entity_data(&e.common)?.corners.iter().map(|c| c.corner_index).collect())
    };
    assert_eq!(index(&s)?, vec![1]);

    s.execute("pedit", &json!({"handle": hx, "option": "vertex", "action": "insert", "index": 0, "to": [50, 0]}))?;
    assert_eq!(index(&s)?, vec![2]);
    let d = s.doc()?;
    let EntityKind::LwPolyline(pl) = &d.entity(h).ok_or("no entity")?.kind else { return Err("not a polyline".into()) };
    let v = pl.vertices.get(2).ok_or("no vertex 2")?.p;
    assert!((v.x - 100.0).abs() < 1e-9 && v.y.abs() < 1e-9, "vertex 2 is the tagged corner: {v:?}");
    let list = build(d, &Space::Model, &Options::default());
    let pts: Vec<_> = list.prims.iter().filter(|p| p.handle == h).flat_map(|p| list.points(p).to_vec()).collect();
    let near = |x: f64, y: f64| pts.iter().any(|p| (p.x - x).abs() < 1e-6 && (p.y - y).abs() < 1e-6);
    assert!(!near(100.0, 0.0) && near(90.0, 0.0) && near(100.0, 10.0), "the arc is drawn at (100, 0): {pts:?}");

    s.undo()?;
    assert_eq!(index(&s)?, vec![1]);
    Ok(())
}

/// The stored `EntityData.role` of `h` (the slot as written, not resolved).
fn stored_role(s: &Session, h: Handle) -> Result<lamb_core::model::LineRole, Box<dyn std::error::Error>> {
    let e = s.doc()?.entity(h).ok_or("entity missing")?;
    Ok(lamb_cadcraft::read_entity_data(&e.common)?.role)
}

/// Draws a LINE on `layer` in `view` and returns its handle.
fn draw_on(s: &mut Session, view: Id, layer: &str, from: [f64; 2], to: [f64; 2]) -> Result<Handle, Box<dyn std::error::Error>> {
    let before = block_handles(s.doc()?, view);
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("layer.current", &json!({"name": layer}))?;
    s.execute("line", &json!({"points": [from, to]}))?;
    Ok(block_handles(s.doc()?, view).into_iter().find(|h| !before.contains(h)).ok_or("line not drawn")?)
}

/// The fixture's first plan view and first non-plan (section) view.
fn plan_and_section(d: &Drawing) -> Result<(Id, Id), Box<dyn std::error::Error>> {
    let doc = read_document(d)?;
    let plan = doc.views.iter().find(|v| matches!(v, AnyView::Plan(_))).ok_or("no plan")?.id();
    let sec = doc.views.iter().find(|v| matches!(v, AnyView::Vertical(_))).ok_or("no section")?.id();
    Ok((plan, sec))
}

/// TS T256: a line on a cut-default layer is stored `cut` in a plan and `seen` in a section; any
/// other layer default stores nothing; one undo takes the line and its stamp together.
#[test]
fn new_lines_on_cut_layers_get_a_concrete_role() -> R {
    use lamb_core::model::LineRole;
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (plan, sec) = plan_and_section(&d)?;
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);

    let far = |k: f64| -> ([f64; 2], [f64; 2]) { ([-90000.0, -90000.0 + k], [-85000.0, -90000.0 + k]) };
    let (a, b) = far(0.0);
    let in_plan = draw_on(&mut s, plan, "WALL-EXT", a, b)?;
    assert_eq!(stored_role(&s, in_plan)?, LineRole::Cut, "cut layer in a plan → cut");
    let in_sec = draw_on(&mut s, sec, "WALL-EXT", a, b)?;
    assert_eq!(stored_role(&s, in_sec)?, LineRole::Seen, "cut layer in a section → seen");
    // The stamp rides in the LINE's own undo step: one undo takes both, redo restores both.
    s.undo()?;
    assert!(s.doc()?.entity(in_sec).is_none(), "one undo removes the line");
    s.redo()?;
    assert_eq!(stored_role(&s, in_sec)?, LineRole::Seen, "redo brings line and stamp back together");
    let (a, b) = far(1000.0);
    let grid = draw_on(&mut s, sec, "GRID", a, b)?;
    assert_eq!(stored_role(&s, grid)?, LineRole::Bylayer, "datum layer → no slot written");
    let note = draw_on(&mut s, plan, "ANNOTATION", a, b)?;
    assert_eq!(stored_role(&s, note)?, LineRole::Bylayer, "annotation layer → no slot written");

    Ok(())
}

/// TS T113: a line whose resolved role is reference never auto-links; the same line on a cut
/// layer does.
#[test]
fn reference_lines_never_auto_link() -> R {
    use lamb_core::model::LineRole;
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let original = read_document(&d)?.links;
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);

    // Hollow a section marker by erasing a linked section line.
    let (sec_end, sec_view) = {
        let d = s.doc()?;
        let mut found = None;
        for l in &original {
            for e in [l.a.entity_id, l.b.entity_id] {
                let v = view_of(d, e)?;
                if found.is_none() && !is_plan(d, v)? {
                    found = Some((e, v));
                }
            }
        }
        found.ok_or("no section-side link end")?
    };
    s.execute("editview", &json!({"viewId": sec_view.0}))?;
    s.execute("erase", &json!({"handles": [hex(sec_end)]}))?;
    let marker = {
        let p = DrawingProject::new(s.doc()?)?;
        compute_markers_for_view(&p, sec_view)?.into_iter().find(|m| !m.filled).ok_or("no hollow marker")?
    };
    let layer = {
        let p = DrawingProject::new(s.doc()?)?;
        p.entity(marker.source_entity_id).ok_or("marker source missing")?.layer_id.to_owned()
    };
    // The source keeps a concrete role, so its marker survives the layer becoming reference.
    s.execute("setrole", &json!({"handles": [hex(marker.source_entity_id)], "role": "cut"}))?;
    s.execute("layerrole", &json!({"layer": layer, "role": "reference"}))?;
    {
        let p = DrawingProject::new(s.doc()?)?;
        let still = compute_markers_for_view(&p, sec_view)?;
        assert!(still.iter().any(|m| !m.filled && m.source_entity_id == marker.source_entity_id), "the hollow marker survives");
    }
    let (x, y) = (marker.position.x, marker.position.y);
    let through = ([x - 500.0, y - 500.0], [x + 500.0, y + 500.0]);
    let before = links(&s)?;
    let refline = draw_on(&mut s, sec_view, &layer, through.0, through.1)?;
    assert_eq!(stored_role(&s, refline)?, LineRole::Bylayer, "reference layer: nothing stamped");
    assert_eq!(links(&s)?, before, "a reference line forms no link");

    s.execute("erase", &json!({"handles": [refline.hex()]}))?;
    s.execute("layerrole", &json!({"layer": layer, "role": "cut"}))?;
    let cutline = draw_on(&mut s, sec_view, &layer, through.0, through.1)?;
    let created: Vec<LinkRecord> = links(&s)?.into_iter().filter(|l| !before.iter().any(|b| b.id == l.id)).collect();
    assert_eq!(created.len(), 1, "the same line on a cut layer links: {created:?}");
    assert!(on(&created[0], Id(cutline.0)));
    Ok(())
}

/// T469: PEDIT vertex insert, straighten and reverse on the linked plan wall (0,5000)-(0,0)-(10000,0)-
/// (10000,5000), each segment linked at its midpoint, keep every link on the segment that holds its
/// point; straightening away the vertex a link sits on drops it, and undo restores it.
#[test]
fn vertex_edits_keep_links_on_their_segments() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (_, plan_e, _, plan_view) = crossbar(&d)?;
    let original = read_document(&d)?.links;
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    let points =
        |s: &Session| -> Result<Vec<Point2>, Box<dyn std::error::Error>> { links(s)?.iter().map(|l| anchor_point(s.doc()?, l, plan_e)).collect() };
    let holds = |s: &Session| -> Result<(), Box<dyn std::error::Error>> {
        let p = DrawingProject::new(s.doc()?)?;
        for l in links(s)? {
            assert!(l.stale.is_none(), "link {} not stale", l.id);
            assert!(link_still_coincides(&p, &l)?, "link {} holds", l.id);
        }
        Ok(())
    };
    let same = |a: &[Point2], b: &[Point2]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| close(p.x, q.x) && close(p.y, q.y));
    let seg_of = |s: &Session, i: usize| -> Result<usize, Box<dyn std::error::Error>> {
        let l = links(s)?.into_iter().nth(i).ok_or("no link")?;
        Ok(if l.a.entity_id == plan_e { l.a.segment_index } else { l.b.segment_index })
    };
    let start = points(&s)?;
    let pedit = |s: &mut Session, args: serde_json::Value| -> R {
        let mut a = json!({"handle": hex(plan_e), "option": "vertex"});
        a.as_object_mut().ok_or("obj")?.extend(args.as_object().ok_or("obj")?.clone());
        s.execute("pedit", &a)?;
        Ok(())
    };

    // Insert (0,1000) inside segment 0: its anchor (0,2500) lands on piece 0; segments 1, 2 shift.
    pedit(&mut s, json!({"action": "insert", "index": 0, "to": [0, 1000]}))?;
    assert_eq!(poly(s.doc()?, plan_e)?.segments.len(), 4, "the vertex went in");
    holds(&s)?;
    assert!(same(&points(&s)?, &start), "anchor points unchanged: {:?} vs {start:?}", points(&s)?);
    assert_eq!((seg_of(&s, 0)?, seg_of(&s, 1)?, seg_of(&s, 2)?), (2, 0, 3));
    s.undo()?;
    assert_eq!(links(&s)?, original, "undo restores the anchors");

    // Insert a collinear (3000,0) before the crossbar's anchor, then straighten it away again.
    pedit(&mut s, json!({"action": "insert", "index": 1, "to": [3000, 0]}))?;
    holds(&s)?;
    assert!(same(&points(&s)?, &start));
    assert_eq!((seg_of(&s, 0)?, seg_of(&s, 1)?, seg_of(&s, 2)?), (2, 0, 3));
    pedit(&mut s, json!({"action": "straighten", "index": 1, "index2": 3}))?;
    assert_eq!(poly(s.doc()?, plan_e)?.segments.len(), 3, "the vertex came out");
    holds(&s)?;
    assert!(same(&points(&s)?, &start), "anchor points unchanged after the removal");
    assert_eq!(links(&s)?.len(), 3);
    s.undo()?;
    s.undo()?;
    assert_eq!(links(&s)?, original);

    // A vertex at the crossbar's own anchor (5000,0), then straightened away: that link drops,
    // the others stay; undo restores it.
    pedit(&mut s, json!({"action": "insert", "index": 1, "to": [5000, 0]}))?;
    holds(&s)?;
    assert_eq!(links(&s)?.len(), 3);
    let before_drop = links(&s)?;
    pedit(&mut s, json!({"action": "straighten", "index": 1, "index2": 3}))?;
    let after = links(&s)?;
    assert_eq!(after.len(), 3, "the lines still meet at the marker, so a new link replaces it: {after:?}");
    assert!(after.iter().all(|l| l.id != original[0].id), "the removed vertex's link is the crossbar's");
    holds(&s)?;
    s.undo()?;
    assert_eq!(links(&s)?, before_drop, "undo restores the dropped link");
    s.undo()?;
    assert_eq!(links(&s)?, original);

    // Reverse: every link kept, anchor points unchanged.
    s.execute("pedit", &json!({"handle": hex(plan_e), "option": "reverse"}))?;
    holds(&s)?;
    assert!(same(&points(&s)?, &start), "reverse keeps anchor points");
    assert_eq!((seg_of(&s, 0)?, seg_of(&s, 1)?, seg_of(&s, 2)?), (1, 2, 0));
    Ok(())
}

/// Every view-block entity's layer, by id.
fn layers_by_entity(d: &Drawing) -> Result<BTreeMap<Id, String>, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(d)?;
    let mut out = BTreeMap::new();
    for v in p.views() {
        for e in p.entities(v.id) {
            out.insert(e.id, e.layer_id.to_owned());
        }
    }
    Ok(out)
}

/// T468: `properties.set` of the plan wall to a new layer moves its whole automatic-link component
/// (the linked lines of both sections) with it, in one undo step; an explicit link stops the walk.
#[test]
fn a_layer_change_carries_the_automatic_link_component() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (link, plan_e, sec_e, plan_view) = crossbar(&d)?;
    let plan_anchor = if link.a.entity_id == plan_e { link.a.clone() } else { link.b.clone() };
    let component = lamb_core::derivation::linking::linked_entity_component(&DrawingProject::new(&d)?, plan_e);
    let views: std::collections::BTreeSet<Id> = component.iter().map(|m| view_of(&d, *m)).collect::<Result<_, _>>()?;
    assert!(views.len() >= 3, "the component spans the plan and both sections: {views:?}");
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);
    s.execute("layer.new", &json!({"name": "WALLS"}))?;

    // --- An explicit link from the plan wall to an otherwise unlinked section line through the
    // wall's marker (a link needs its lines to cross, LAMB T514).
    let sec_view = view_of(s.doc()?, sec_e)?;
    let at = markers_from(s.doc()?, sec_view, plan_e)?
        .into_iter()
        .find(|m| m.source_segment_index == plan_anchor.segment_index)
        .ok_or("no plan-wall marker in the section")?
        .position;
    let edge = Id(draw_edge(&mut s, sec_view, [at.x, at.y - 500.0], [at.x, at.y + 500.0])?.0);
    let anchor = |e: Id, i: usize, t: f64| json!({"entityId": hex(e), "segmentIndex": i, "segmentParam": t});
    s.execute("link", &json!({"a": anchor(plan_e, plan_anchor.segment_index, plan_anchor.segment_param), "b": anchor(edge, 0, 0.5)}))?;
    let before = layers_by_entity(s.doc()?)?;
    assert!(component.iter().all(|m| before[m] != "WALLS"));

    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.execute("properties.set", &json!({"handles": [hex(plan_e)], "layer": "WALLS"}))?;
    let after = layers_by_entity(s.doc()?)?;
    for (id, layer) in &after {
        let expect = if component.contains(id) { "WALLS" } else { before[id].as_str() };
        assert_eq!(layer, expect, "entity {id}");
    }
    assert_eq!(after[&edge], before[&edge], "the explicitly linked line keeps its layer");

    s.undo()?;
    assert_eq!(layers_by_entity(s.doc()?)?, before, "one undo puts every one back");
    Ok(())
}

/// T468: two members of one component set to different layers relayer nothing else; an unlinked
/// view entity or a model-space entity relayers nothing.
#[test]
fn a_disagreeing_or_unlinked_layer_change_relayers_nothing() -> R {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let (_, plan_e, sec_e, plan_view) = crossbar(&d)?;

    // Both changes land in one drawing (no observer), then one maintenance pass.
    let mut raw = Session::new();
    raw.open_drawing(d.clone(), "raw", None);
    raw.execute("layer.new", &json!({"name": "ONE"}))?;
    raw.execute("layer.new", &json!({"name": "TWO"}))?;
    raw.execute("editview", &json!({"viewId": plan_view.0}))?;
    raw.execute("properties.set", &json!({"handles": [hex(plan_e)], "layer": "ONE"}))?;
    raw.execute("properties.set", &json!({"handles": [hex(sec_e)], "layer": "TWO"}))?;
    let mut after = raw.doc()?.clone();
    let report = maintain_links(&d, &mut after, "t", &[])?;
    assert!(report.relayered.is_empty(), "{report:?}");
    let (old, new) = (layers_by_entity(&d)?, layers_by_entity(&after)?);
    for (id, layer) in &new {
        if *id != plan_e && *id != sec_e {
            assert_eq!(layer, &old[id], "entity {id} untouched");
        }
    }

    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);
    s.execute("layer.new", &json!({"name": "X"}))?;
    let model = {
        let model_handles = |s: &Session| -> Result<Vec<Handle>, Box<dyn std::error::Error>> {
            Ok(s.doc()?.space(&cadcraft_doc::Space::Model).map(|m| m.handles()).unwrap_or_default())
        };
        let before = model_handles(&s)?;
        s.execute("line", &json!({"points": [[0, 0], [100, 0]]}))?;
        model_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("model line not drawn")?
    };
    let edge = draw_edge(&mut s, plan_view, [-90000.0, -90000.0], [-85000.0, -90000.0])?;
    assert!(!layers_by_entity(s.doc()?)?.contains_key(&Id(model.0)), "the model-space line is in no view block");
    for h in [edge, model] {
        let before = layers_by_entity(s.doc()?)?;
        let ext = read_document(s.doc()?)?;
        s.execute("properties.set", &json!({"handles": [h.hex()], "layer": "X"}))?;
        let now = layers_by_entity(s.doc()?)?;
        for (id, layer) in &now {
            if *id != Id(h.0) {
                assert_eq!(layer, &before[id], "entity {id} untouched by {}", h.hex());
            }
        }
        assert_eq!(read_document(s.doc()?)?.links, ext.links);
    }
    Ok(())
}

/// LAMB T541's fixture: a one-segment plan wall `wall` linked to segment 1 of the section face
/// `face`, the section's cut line along global +X at y = 0 with an identity transform (local x = u).
fn wall_and_face(wall: [[f64; 2]; 2], face: &[[f64; 2]]) -> Result<Drawing, Box<dyn std::error::Error>> {
    let poly = |pts: &[[f64; 2]]| {
        json!({"kind": "polyline", "geometry": {"closed": false, "start": {"x": pts[0][0], "y": pts[0][1]},
            "segments": pts[1..].iter().map(|p| json!({"bulge": 0, "to": {"x": p[0], "y": p[1]}})).collect::<Vec<_>>()}})
    };
    let ident = json!({"originX": 0, "originY": 0, "rotation": 0});
    let project: Project = serde_json::from_value(json!({
        "commandLog": [], "name": "T541", "patterns": {}, "schemaVersion": 3,
        "levels": [],
        "defaults": {"defaultCutHeightMm": 1000, "defaultFloorToFloorMm": 3000, "defaultSurfaceDepthMm": 2700,
            "defaultSurfaceHeightMm": 2700, "dimTextHeightPaperMm": 3, "plotScale": 50, "units": "mm"},
        "layers": [{"color": "#d0d0d0", "defaultRole": "cut", "id": "layer-0", "lineweight": 0.25, "locked": false, "name": "0", "visible": true}],
        "links": [{"a": {"entityId": 11, "segmentIndex": 0, "segmentParam": 0.5}, "b": {"entityId": 21, "segmentIndex": 1, "segmentParam": 0.5},
            "createdAt": "2026-01-01T00:00:00.000Z", "createdBy": {"kind": "user", "userId": "t"}, "id": 31, "origin": "automatic"}],
        "views": [
            {"id": 1, "kind": "plan", "name": "plan", "entities": [{"id": 11, "layerId": "layer-0", "role": "cut", "viewId": 1, "geometry": poly(&wall)}],
             "placement": {"kind": "plan", "cutElevation": 1200, "levelId": 41, "transform": ident}},
            {"id": 2, "kind": "vertical", "intent": "section", "name": "sec", "entities": [{"id": 21, "layerId": "layer-0", "role": "cut", "viewId": 2, "geometry": poly(face)}],
             "placement": {"kind": "vertical", "hostViewId": 1, "transform": ident,
                "cutLine": {"closed": false, "start": {"x": 0, "y": 0}, "segments": [{"bulge": 0, "to": {"x": 10000, "y": 0}}]}}}
        ]
    }))?;
    Ok(project_to_drawing(&project)?.0)
}

/// The fixture's one link, its plan entity and plan view.
fn wall_link(d: &Drawing) -> Result<(LinkRecord, Id, Id), Box<dyn std::error::Error>> {
    let link = read_document(d)?.links.into_iter().next().ok_or("no link")?;
    let plan_e = if is_plan(d, view_of(d, link.a.entity_id)?)? { link.a.entity_id } else { link.b.entity_id };
    Ok((link, plan_e, view_of(d, plan_e)?))
}

/// LAMB T541: a 45° plan wall moved along its own direction keeps its section crossing, so its
/// travelled link survives (the crossing shift is (d·n)/(c·n), not d·c).
#[test]
fn an_oblique_wall_slid_along_itself_keeps_its_link() -> R {
    register();
    // The face's crossing segment holds the wall's section marker (u = 5000, z = the 1200 cut) at
    // its link parameter, so the link holds from the section side whatever the wall's own anchor does.
    let d = wall_and_face([[0.0, -5000.0], [10000.0, 5000.0]], &[[4000.0, 0.0], [5000.0, 0.0], [5000.0, 2400.0], [6000.0, 2400.0]])?;
    let (link, plan_e, plan_view) = wall_link(&d)?;
    {
        let p = DrawingProject::new(&d)?;
        assert!(link_still_coincides(&p, &link)?, "the fixture's link holds");
    }
    let k = 100.0 / 2f64.sqrt();
    let (after, report) = raw_report(&d, plan_view, "move", &json!({"handles": [hex(plan_e)], "delta": [k, k]}), &[link.id])?;
    assert!(report.separated.is_empty() && report.unreachable.is_empty(), "{report:?}");
    assert!(read_document(&after)?.links.iter().any(|l| l.id == link.id), "the link survives");
    // Along its normal: the section line follows 100·√2 and the link still holds.
    let (after, report) = raw_report(&d, plan_view, "move", &json!({"handles": [hex(plan_e)], "delta": [-k, k]}), &[link.id])?;
    assert!(report.separated.is_empty() && report.travelled.len() == 1, "{report:?}");
    let sec_e = report.travelled[0];
    let x = resolved_segments(&poly(&after, sec_e)?)[1].from.x;
    assert!((x - (5000.0 - 100.0 * 2f64.sqrt())).abs() < 0.1, "{x}");
    Ok(())
}

/// LAMB T573: a section partner whose crossing segment continues straight into its neighbour
/// doubles the shared vertex — a perpendicular connector joins the unchanged neighbour to the moved
/// segment, so the full move travels, nothing is unreachable or echoed, a second link further along
/// the partner shifts up one segment and still holds, and one undo restores both.
#[test]
fn a_collinear_neighbour_doubles_the_vertex_on_travel() -> R {
    register();
    // Face: seg 0 (5000,0)-(5000,1000) and seg 1 (5000,1000)-(5000,3000) are collinear; wall A
    // crosses seg 1 at the 1200 cut (t = 0.1), wall B crosses seg 3 (8000,3000)-(8000,0) (t = 0.6).
    let a: &[[f64; 2]] = &[[5000.0, -5000.0], [5000.0, 5000.0]];
    let b: &[[f64; 2]] = &[[8000.0, -5000.0], [8000.0, 5000.0]];
    let face: &[[f64; 2]] = &[[5000.0, 0.0], [5000.0, 1000.0], [5000.0, 3000.0], [8000.0, 3000.0], [8000.0, 0.0]];
    let d = plans_and_faces(&[a, b], &[face], &[(0, 0, 0.5, 0, 1, 0.1), (1, 0, 0.5, 0, 3, 0.6)])?;
    let original = read_document(&d)?.links;
    let (la, lb) = (original[0].id, original[1].id);
    let (ea, sec_e) = (original[0].a.entity_id, original[0].b.entity_id);
    let plan_view = view_of(&d, ea)?;
    {
        let p = DrawingProject::new(&d)?;
        assert!(original.iter().all(|l| link_still_coincides(&p, l).unwrap_or(false)), "the fixture's links hold");
    }
    let before_face = poly(&d, sec_e)?;
    let mv = json!({"handles": [hex(ea)], "delta": [100, 0]});
    let (_, report) = raw_report(&d, plan_view, "move", &mv, &[la])?;
    assert!(report.unreachable.is_empty() && report.travelled == vec![sec_e], "{report:?}");

    let mut s = Session::new();
    s.open_drawing(d, "t573", None);
    install_link_maintenance(&mut s);
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.set_travel(vec![la.0]);
    s.execute("move", &mv)?;
    assert!(!s.log.iter().any(|l| l.contains("could not travel")), "{:?}", s.log);
    let segs = resolved_segments(&poly(s.doc()?, sec_e)?);
    let pts: Vec<(f64, f64)> = std::iter::once(segs[0].from).chain(segs.iter().map(|g| g.to)).map(|q| (q.x, q.y)).collect();
    let want = [(5000.0, 0.0), (5000.0, 1000.0), (5100.0, 1000.0), (5100.0, 3000.0), (8000.0, 3000.0), (8000.0, 0.0)];
    assert_eq!(pts.len(), want.len(), "{pts:?}");
    assert!(pts.iter().zip(&want).all(|(g, w)| close(g.0, w.0) && close(g.1, w.1)), "{pts:?}");
    let now = links(&s)?;
    assert_eq!((seg_on(&find_link(&now, la)?, sec_e), seg_on(&find_link(&now, lb)?, sec_e)), (2, 4), "{now:?}");
    {
        let p = DrawingProject::new(s.doc()?)?;
        for id in [la, lb] {
            assert!(link_still_coincides(&p, &find_link(&now, id)?)?, "link {id} holds");
        }
    }
    s.undo()?;
    assert_eq!(links(&s)?, original, "one undo restores both links");
    assert_eq!(poly(s.doc()?, sec_e)?, before_face, "one undo restores the face");
    Ok(())
}

/// LAMB T567's fixture: plan polylines `plans` and section faces `faces` on [`wall_and_face`]'s
/// views (the cut along global +X from the origin), linked in order by `links` as (plan index,
/// segment, param, face index, segment, param). Import re-numbers entities and views, so read them
/// back from the links.
fn plans_and_faces(
    plans: &[&[[f64; 2]]],
    faces: &[&[[f64; 2]]],
    links: &[(u64, usize, f64, u64, usize, f64)],
) -> Result<Drawing, Box<dyn std::error::Error>> {
    let poly = |pts: &[[f64; 2]]| {
        json!({"kind": "polyline", "geometry": {"closed": false, "start": {"x": pts[0][0], "y": pts[0][1]},
            "segments": pts[1..].iter().map(|p| json!({"bulge": 0, "to": {"x": p[0], "y": p[1]}})).collect::<Vec<_>>()}})
    };
    let ents = |base: u64, view: u64, list: &[&[[f64; 2]]]| {
        list.iter()
            .zip(base..)
            .map(|(pts, id)| json!({"id": id, "layerId": "layer-0", "role": "cut", "viewId": view, "geometry": poly(pts)}))
            .collect::<Vec<_>>()
    };
    let links: Vec<serde_json::Value> = links
        .iter()
        .zip(31u64..)
        .map(|(&(pi, ps, pt, fi, fs, ft), id)| {
            json!({"a": {"entityId": 11 + pi, "segmentIndex": ps, "segmentParam": pt}, "b": {"entityId": 21 + fi, "segmentIndex": fs, "segmentParam": ft},
                "createdAt": "2026-01-01T00:00:00.000Z", "createdBy": {"kind": "user", "userId": "t"}, "id": id, "origin": "automatic"})
        })
        .collect();
    let ident = json!({"originX": 0, "originY": 0, "rotation": 0});
    let project: Project = serde_json::from_value(json!({
        "commandLog": [], "name": "T567", "patterns": {}, "schemaVersion": 3,
        "levels": [],
        "defaults": {"defaultCutHeightMm": 1000, "defaultFloorToFloorMm": 3000, "defaultSurfaceDepthMm": 2700,
            "defaultSurfaceHeightMm": 2700, "dimTextHeightPaperMm": 3, "plotScale": 50, "units": "mm"},
        "layers": [{"color": "#d0d0d0", "defaultRole": "cut", "id": "layer-0", "lineweight": 0.25, "locked": false, "name": "0", "visible": true}],
        "links": links,
        "views": [
            {"id": 1, "kind": "plan", "name": "plan", "entities": ents(11, 1, plans),
             "placement": {"kind": "plan", "cutElevation": 1200, "levelId": 41, "transform": ident}},
            {"id": 2, "kind": "vertical", "intent": "section", "name": "sec", "entities": ents(21, 2, faces),
             "placement": {"kind": "vertical", "hostViewId": 1, "transform": ident,
                "cutLine": {"closed": false, "start": {"x": 0, "y": 0}, "segments": [{"bulge": 0, "to": {"x": 20000, "y": 0}}]}}}
        ]
    }))?;
    Ok(project_to_drawing(&project)?.0)
}

/// A section face whose segment 1 is vertical at `u`, holding a plan crossing there at its middle.
fn face_at(u: f64) -> [[f64; 2]; 4] {
    [[u - 100.0, 0.0], [u, 0.0], [u, 2400.0], [u + 100.0, 2400.0]]
}

/// Each named link holds, and its plan end lies at the given plan point.
fn hold_at(s: &Session, want: &[(Id, Point2)]) -> R {
    let d = s.doc()?;
    let p = DrawingProject::new(d)?;
    for (id, at) in want {
        let l = find_link(&links(s)?, *id)?;
        assert!(link_still_coincides(&p, &l)?, "link {id} holds: {l:?}");
        let plan_e = if is_plan(d, view_of(d, l.a.entity_id)?)? { l.a.entity_id } else { l.b.entity_id };
        let got = anchor_point(d, &l, plan_e)?;
        assert!(close(got.x, at.x) && close(got.y, at.y), "link {id} at {got:?}, want {at:?}");
    }
    Ok(())
}

/// The segment index of `link`'s end on `e`.
fn seg_on(link: &LinkRecord, e: Id) -> usize {
    if link.a.entity_id == e { link.a.segment_index } else { link.b.segment_index }
}

/// LAMB T567: FILLET radius 0 joining two plan polylines, each linked where it crosses the cut,
/// keeps both links on the joined polyline's segments that hold their crossings; undo restores
/// both originals.
#[test]
fn fillet_joining_two_polylines_keeps_both_links() -> R {
    register();
    // A's last segment x = 1000 crosses at (1000, 0), t = 2/3; B's first segment, on
    // y = 1500 - 1.5 (x - 2000), crosses at (3000, 0), t = 1/2; the lines meet at (1000, 3000).
    let a: &[[f64; 2]] = &[[-2000.0, -2000.0], [1000.0, -2000.0], [1000.0, 1000.0]];
    let b: &[[f64; 2]] = &[[2000.0, 1500.0], [4000.0, -1500.0], [6000.0, -1500.0]];
    let d = plans_and_faces(&[a, b], &[&face_at(1000.0), &face_at(3000.0)], &[(0, 1, 2.0 / 3.0, 0, 1, 0.5), (1, 0, 0.5, 1, 1, 0.5)])?;
    let original = read_document(&d)?.links;
    let (la, lb) = (original[0].id, original[1].id);
    let (pa, pb) = (Point2 { x: 1000.0, y: 0.0 }, Point2 { x: 3000.0, y: 0.0 });
    let (ea, eb) = (original[0].a.entity_id, original[1].a.entity_id);
    let plan_view = view_of(&d, ea)?;
    let mut s = Session::new();
    s.open_drawing(d, "t567", None);
    install_link_maintenance(&mut s);
    hold_at(&s, &[(la, pa), (lb, pb)])?;
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.execute("fillet", &json!({"h1": hex(ea), "p1": [1000, 500], "h2": hex(eb), "p2": [2500, 750], "radius": 0}))?;
    assert!(DrawingProject::new(s.doc()?)?.entity(eb).is_none(), "B joined into A");
    assert_eq!(resolved_segments(&poly(s.doc()?, ea)?).len(), 4, "the joined polyline");
    let now = links(&s)?;
    assert_eq!(now.len(), 2, "both links survive: {now:?}");
    assert!(now.iter().all(|l| on(l, ea)), "both on the joined polyline: {now:?}");
    assert_eq!((seg_on(&find_link(&now, la)?, ea), seg_on(&find_link(&now, lb)?, ea)), (1, 2));
    hold_at(&s, &[(la, pa), (lb, pb)])?;
    s.undo()?;
    assert_eq!(links(&s)?, original, "undo restores the original two links");
    Ok(())
}

/// LAMB T567: FILLET closing an open polyline through its gap (T559) re-indexes the links on its
/// kept sides (the extended first side becomes the closing segment, the far side shifts), and a
/// link whose crossing was on a removed tail drops.
#[test]
fn fillet_closing_a_polyline_reindexes_its_links() -> R {
    register();
    // Tail (2000,1000)-(5000,-2000) crosses at (3000,0); the first side x = 5000 at (5000,0); the
    // far side x = 15000 at (15000,0). The first and last sides meet in the gap at (5000,-5000).
    let c: &[[f64; 2]] =
        &[[2000.0, 1000.0], [5000.0, -2000.0], [5000.0, 5000.0], [15000.0, 5000.0], [15000.0, -5000.0], [8000.0, -5000.0], [9000.0, -8000.0]];
    let (f0, f1, f2) = (face_at(3000.0), face_at(5000.0), face_at(15000.0));
    let d = plans_and_faces(&[c], &[&f0, &f1, &f2], &[(0, 0, 1.0 / 3.0, 0, 1, 0.5), (0, 1, 2.0 / 7.0, 1, 1, 0.5), (0, 3, 0.5, 2, 1, 0.5)])?;
    let original = read_document(&d)?.links;
    let (tail, first, far) = (original[0].id, original[1].id, original[2].id);
    let (p_first, p_far) = (Point2 { x: 5000.0, y: 0.0 }, Point2 { x: 15000.0, y: 0.0 });
    let e = original[0].a.entity_id;
    let plan_view = view_of(&d, e)?;
    let mut s = Session::new();
    s.open_drawing(d, "t567", None);
    install_link_maintenance(&mut s);
    hold_at(&s, &[(tail, Point2 { x: 3000.0, y: 0.0 }), (first, p_first), (far, p_far)])?;
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.execute("fillet", &json!({"h1": hex(e), "p1": [5000, 1000], "h2": hex(e), "p2": [11000, -5000], "radius": 0}))?;
    let pl = poly(s.doc()?, e)?;
    assert!(pl.closed, "closed through the gap: {pl:?}");
    let now = links(&s)?;
    assert_eq!(now.len(), 2, "the tail's link dropped: {now:?}");
    assert!(now.iter().all(|l| l.id != tail));
    hold_at(&s, &[(first, p_first), (far, p_far)])?;
    let segs = resolved_segments(&pl);
    for id in [first, far] {
        let sg = segs.get(seg_on(&find_link(&now, id)?, e)).ok_or("no segment")?;
        assert!(close(sg.from.x, sg.to.x), "link {id} on a vertical side: {sg:?}");
    }
    s.undo()?;
    assert_eq!(links(&s)?, original, "undo restores all three");
    Ok(())
}

/// LAMB T859, T860: RESTORECHAMFERS and APPLYCORNERS keep a link on a straight side at its crossing
/// while the side gets another number, and one undo each brings the wall and the link back.
#[test]
fn restoring_and_applying_a_corner_keep_the_link_on_the_side() -> R {
    register();
    // A 50/75 cut at (1000, -2000); the side after it, x = 1000, crosses at (1000, 0).
    let wall: &[[f64; 2]] = &[[-2000.0, -2000.0], [950.0, -2000.0], [1000.0, -1925.0], [1000.0, 1000.0]];
    let d = plans_and_faces(&[wall], &[&face_at(1000.0)], &[(0, 2, 1925.0 / 2925.0, 0, 1, 0.5)])?;
    let original = read_document(&d)?.links;
    let (link, e, at) = (original[0].id, original[0].a.entity_id, Point2 { x: 1000.0, y: 0.0 });
    let (plan_view, drawn) = (view_of(&d, e)?, poly(&d, e)?);
    let face = original[0].b.entity_id;
    let face_drawn = poly(&d, face)?;
    let mut s = Session::new();
    s.open_drawing(d, "t859", None);
    install_link_maintenance(&mut s);
    hold_at(&s, &[(link, at)])?;
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    let steps =
        [("restorechamfers", json!({"handles": [hex(e)], "distance1": 50, "distance2": 75}), 1), ("applycorners", json!({"handles": [hex(e)]}), 2)];
    for (cmd, params, segment) in &steps {
        s.set_travel(vec![link.0]);
        s.execute(cmd, params)?;
        assert_eq!(resolved_segments(&poly(s.doc()?, e)?).len(), segment + 1, "{cmd}");
        assert_eq!(seg_on(&find_link(&links(&s)?, link)?, e), *segment, "{cmd}");
        assert_eq!(poly(s.doc()?, face)?, face_drawn, "{cmd}: nothing travels");
        hold_at(&s, &[(link, at)])?;
    }
    s.undo()?;
    s.undo()?;
    assert_eq!(links(&s)?, original);
    assert_eq!(poly(s.doc()?, e)?, drawn);
    Ok(())
}

/// The section entity of `wall_link`'s link and its crossing segment's u (local x).
fn face_u(d: &Drawing, link: &LinkRecord, plan_e: Id) -> Result<(Id, f64), Box<dyn std::error::Error>> {
    let sec_e = if link.a.entity_id == plan_e { link.b.entity_id } else { link.a.entity_id };
    Ok((sec_e, resolved_segments(&poly(d, sec_e)?)[1].from.x))
}

/// LAMB T568 (`selection-and-link-editing.md` §7 "Rotate / scale — same as move"): ROTATE or SCALE
/// of a linked plan wall whose link is in the travel set carries the section partner to the new
/// crossing and the link survives, in the command's own undo step; outside the set, or a MIRROR,
/// nothing travels.
#[test]
fn rotate_and_scale_travel_the_partner() -> R {
    register();
    let face = [[4000.0, 0.0], [5000.0, 0.0], [5000.0, 2400.0], [6000.0, 2400.0]];
    let d = wall_and_face([[5000.0, -5000.0], [5000.0, 5000.0]], &face)?;
    let (link, plan_e, plan_view) = wall_link(&d)?;
    let rot = json!({"handles": [hex(plan_e)], "base": [5000, -5000], "angle": 10});
    let (after, report) = raw_report(&d, plan_view, "rotate", &rot, &[link.id])?;
    let (sec_e, u) = face_u(&after, &link, plan_e)?;
    assert_eq!(report.travelled, vec![sec_e], "{report:?}");
    assert!((u - (5000.0 - 5000.0 * 10f64.to_radians().tan())).abs() < 0.1, "rotated crossing at {u}");
    let kept = read_document(&after)?.links.into_iter().find(|l| l.id == link.id).ok_or("the link survives")?;
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &kept)?, "and holds");

    // Outside the travel set: nothing travels.
    let (after, report) = raw_report(&d, plan_view, "rotate", &rot, &[])?;
    assert!(report.travelled.is_empty(), "{report:?}");
    assert_eq!(poly(&after, sec_e)?, poly(&d, sec_e)?);
    // MIRROR travels nothing: a kept source is unchanged, and mirrored in place about the cut the
    // anchor stays put.
    for erase in [false, true] {
        let mi = json!({"handles": [hex(plan_e)], "p1": [0, 0], "p2": [10000, 0], "erase": erase});
        let (after, report) = raw_report(&d, plan_view, "mirror", &mi, &[link.id])?;
        assert!(report.travelled.is_empty(), "erase {erase}: {report:?}");
        assert_eq!(poly(&after, sec_e)?, poly(&d, sec_e)?);
    }

    // SCALE an oblique wall (y = x − 5000) about (0, 1000) by 1.1 → y = x − 5600, crossing u 5600.
    let od = wall_and_face([[0.0, -5000.0], [10000.0, 5000.0]], &face)?;
    let (olink, oplan, oview) = wall_link(&od)?;
    let sc = json!({"handles": [hex(oplan)], "base": [0, 1000], "factor": 1.1});
    let (after, report) = raw_report(&od, oview, "scale", &sc, &[olink.id])?;
    let (osec, u) = face_u(&after, &olink, oplan)?;
    assert_eq!(report.travelled, vec![osec], "{report:?}");
    assert!((u - 5600.0).abs() < 0.1, "scaled crossing at {u}");
    let kept = read_document(&after)?.links.into_iter().find(|l| l.id == olink.id).ok_or("the scaled link survives")?;
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &kept)?, "and holds");

    // Through the observer: one undo after the ROTATE restores both entities.
    let mut s = Session::new();
    s.open_drawing(d.clone(), "t568", None);
    install_link_maintenance(&mut s);
    let (plan_ent, sec_ent) = (s.doc()?.entity(Handle(plan_e.0)).cloned(), s.doc()?.entity(Handle(sec_e.0)).cloned());
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.set_travel(vec![link.id.0]);
    s.execute("rotate", &rot)?;
    let (_, u) = face_u(s.doc()?, &link, plan_e)?;
    assert!((u - 4118.4).abs() < 0.1, "observer travelled the face to {u}");
    assert!(links(&s)?.iter().any(|l| l.id == link.id), "the link survives the observer");
    s.undo()?;
    assert_eq!(s.doc()?.entity(Handle(plan_e.0)).cloned(), plan_ent, "one undo restores the plan wall");
    assert_eq!(s.doc()?.entity(Handle(sec_e.0)).cloned(), sec_ent, "and the section face");
    Ok(())
}

/// LAMB T576 (the user's cut-line rulings): a travelling plan wall moved clear of the cut line is a
/// valid move — its section partner travels to the apparent crossing (the wall's extended line
/// against the cut) and the link drops quietly, leaving no marker for the wall; a wall moved onto
/// the cut gains a marker there; and a section move transmits only its along-cut (u) component.
#[test]
fn a_wall_leaving_or_entering_the_cut_loses_or_gains_its_crossing() -> R {
    register();
    let face = [[1000.0, 0.0], [5000.0, 0.0], [5000.0, 2400.0], [6000.0, 2400.0]];
    let d = wall_and_face([[4000.0, -1000.0], [6000.0, 1000.0]], &face)?;
    let (link, plan_e, plan_view) = wall_link(&d)?;
    let (sec_e, _) = face_u(&d, &link, plan_e)?;
    let sec_view = view_of(&d, sec_e)?;
    assert!(link_still_coincides(&DrawingProject::new(&d)?, &link)?, "the fixture's link holds");

    // (a) Off the cut: y = x − 3000 meets y = 0 at u = 3000.
    let mv = json!({"handles": [hex(plan_e)], "delta": [0, 2000]});
    let (after, report) = raw_report(&d, plan_view, "move", &mv, &[link.id])?;
    assert!(report.separated.contains(&link.id) && report.unreachable.is_empty(), "{report:?}");
    let (_, u) = face_u(&after, &link, plan_e)?;
    assert!((u - 3000.0).abs() < 0.1, "the partner travels to the apparent crossing, at {u}");
    assert!(markers_from(&after, sec_view, plan_e)?.is_empty(), "no marker for a wall clear of the cut");
    let mut s = Session::new();
    s.open_drawing(d.clone(), "t576", None);
    install_link_maintenance(&mut s);
    s.execute("editview", &json!({"viewId": plan_view.0}))?;
    s.set_travel(vec![link.id.0]);
    s.execute("move", &mv)?;
    assert!(!s.log.iter().any(|l| l.contains("could not travel")), "no echo: {:?}", s.log);
    assert!(find_link(&links(&s)?, link.id).is_err(), "the link is dropped");
    let (_, u) = face_u(s.doc()?, &link, plan_e)?;
    assert!((u - 3000.0).abs() < 0.1, "the observer travels the face to {u}");

    // (b) Onto the cut, unlinked: a marker appears at u = 5000.
    let nd = plans_and_faces(&[&[[4000.0, 1000.0], [6000.0, 3000.0]]], &[&face], &[])?;
    let (np, ns) = plan_and_section(&nd)?;
    let wall = block_handles(&nd, np).into_iter().next().ok_or("no wall")?;
    let (after, _) = raw_report(&nd, np, "move", &json!({"handles": [wall.hex()], "delta": [0, -2000]}), &[])?;
    let marks = markers_from(&after, ns, Id(wall.0))?;
    assert!(marks.iter().any(|m| close(m.position.x, 5000.0)), "a marker at u = 5000: {marks:?}");

    // (c) The face moved (100, 300) in the section: the plan wall moves (100, 0), the link holds.
    let (after, report) = raw_report(&d, sec_view, "move", &json!({"handles": [hex(sec_e)], "delta": [100, 300]}), &[link.id])?;
    assert!(report.travelled == vec![plan_e] && report.separated.is_empty(), "{report:?}");
    let (was, now) = (resolved_segments(&poly(&d, plan_e)?), resolved_segments(&poly(&after, plan_e)?));
    for (w, n) in [(was[0].from, now[0].from), (was[0].to, now[0].to)] {
        assert!(close(n.x - w.x, 100.0) && close(n.y - w.y, 0.0), "wall moved {:?}", (n.x - w.x, n.y - w.y));
    }
    let kept = read_document(&after)?.links.into_iter().find(|l| l.id == link.id).ok_or("the link survives")?;
    assert!(link_still_coincides(&DrawingProject::new(&after)?, &kept)?, "and holds");
    Ok(())
}

/// T598's stage: wall-u with the `Crossbar` section, cut along x = 5000 running +Y from y = -1000.
/// A section line `s` on `WALL-EXT`, 2000 along that cut, puts a plan marker at (5000, 1000).
struct Meeting {
    s: Session,
    plan: Id,
    section: Id,
    line: Handle,
}

fn meeting() -> Result<Meeting, Box<dyn std::error::Error>> {
    register();
    let (d, _, _) = project_to_drawing(&load("u-wall-two-sections")?)?;
    let doc = read_document(&d)?;
    let plan = doc.views.iter().find(|v| matches!(v, AnyView::Plan(_))).ok_or("no plan")?.id();
    let section = doc.views.iter().find(|v| v.name() == "Crossbar").ok_or("no Crossbar")?.id();
    let y = {
        let p = DrawingProject::new(&d)?;
        compute_markers_for_view(&p, section)?.first().ok_or("no section marker")?.position.y
    };
    let mut s = Session::new();
    s.open_drawing(d, "u-wall", None);
    install_link_maintenance(&mut s);
    let line = draw_on(&mut s, section, "WALL-EXT", [2000.0, y - 1000.0], [2000.0, y + 1000.0])?;
    Ok(Meeting { s, plan, section, line })
}

/// A plan line beside the marker; [`stretch_onto`] swings its top end through it.
fn beside_marker(m: &mut Meeting, layer: &str) -> Result<Handle, Box<dyn std::error::Error>> {
    draw_on(&mut m.s, m.plan, layer, [4000.0, 600.0], [4000.0, 1400.0])
}

fn stretch_onto(s: &mut Session) -> R {
    s.execute("stretch", &json!({"window": [[3950, 1350], [4050, 1450]], "delta": [2000, 0]}))?;
    Ok(())
}

fn pair_links(s: &Session, x: Handle, y: Handle) -> Result<Vec<LinkRecord>, Box<dyn std::error::Error>> {
    Ok(links(s)?.into_iter().filter(|l| joins(l, Id(x.0), Id(y.0))).collect())
}

fn unlinked(s: &Session) -> Result<usize, Box<dyn std::error::Error>> {
    Ok(read_document(s.doc()?)?.unlinked.len())
}

/// T598: a line stretched onto a same-layer marker is linked by that command, one undo takes both;
/// on another layer nothing links.
#[test]
fn stretching_a_line_onto_a_marker_links_it() -> R {
    let mut m = meeting()?;
    let plan_line = beside_marker(&mut m, "WALL-EXT")?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "not crossing yet");
    let geometry = poly(m.s.doc()?, Id(plan_line.0))?;

    stretch_onto(&mut m.s)?;
    let found = pair_links(&m.s, plan_line, m.line)?;
    assert_eq!(found.len(), 1, "stretched onto the marker: {found:?}");
    assert_eq!(found[0].origin, lamb_core::model::LinkOrigin::Automatic);
    {
        let p = DrawingProject::new(m.s.doc()?)?;
        assert!(compute_markers_for_view(&p, m.plan)?.iter().any(|x| x.source_entity_id == Id(m.line.0) && x.filled), "the circle fills");
    }
    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");
    assert_eq!(poly(m.s.doc()?, Id(plan_line.0))?, geometry, "and the stretch");

    let other = draw_on(&mut m.s, m.plan, "0", [4000.0, 600.0], [4000.0, 1400.0])?;
    m.s.execute("erase", &json!({"handles": [plan_line.hex()]}))?;
    stretch_onto(&mut m.s)?;
    assert!(pair_links(&m.s, other, m.line)?.is_empty(), "different layers: no link");
    Ok(())
}

/// T598: a section's cut line moved through a same-layer plan line links the section line it now
/// meets, in the CUTLINE's undo step; the same plan line on another layer stays unlinked.
#[test]
fn moving_a_cut_line_through_a_line_links_it() -> R {
    let mut m = meeting()?;
    let plan_line = draw_on(&mut m.s, m.plan, "WALL-EXT", [3500.0, 1000.0], [4500.0, 1000.0])?;
    let other_layer = draw_on(&mut m.s, m.plan, "0", [3500.0, 1000.0], [4500.0, 1000.0])?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "the cut misses it at x = 5000");

    m.s.execute("cutline", &json!({"viewId": m.section.0, "offsetMm": 1000}))?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the cut at x = 4000 crosses it at the section line");
    assert!(pair_links(&m.s, other_layer, m.line)?.is_empty(), "another layer never links");
    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");
    Ok(())
}

/// T598: UNLINK is remembered through edits that keep the crossing and through a save and reopen;
/// an explicit LINK works and clears the memory, and erasing either line clears it too.
#[test]
fn an_unlink_is_remembered() -> R {
    let mut m = meeting()?;
    let plan_line = beside_marker(&mut m, "WALL-EXT")?;
    stretch_onto(&mut m.s)?;
    let id = pair_links(&m.s, plan_line, m.line)?.first().ok_or("no link")?.id;
    m.s.execute("unlink", &json!({"linkId": id.0}))?;
    assert_eq!(unlinked(&m.s)?, 1);

    // Extend the plan line along itself: still through the marker.
    let extend = json!({"window": [[3950, 550], [4050, 650]], "delta": [-1000, -400]});
    m.s.execute("stretch", &extend)?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "the edit does not relink");

    // Save and reopen; the memory survives it and still holds.
    let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(m.s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
    let mut s = Session::new();
    s.open_drawing(back, "u-wall", None);
    install_link_maintenance(&mut s);
    assert_eq!(unlinked(&s)?, 1, "saved and reopened");
    s.execute("editview", &json!({"viewId": m.plan.0}))?;
    s.execute("stretch", &json!({"window": [[2950, 150], [3050, 250]], "delta": [-1000, -400]}))?;
    assert!(pair_links(&s, plan_line, m.line)?.is_empty(), "no relink after reopening");

    // An explicit LINK of the pair works and forgets.
    let (t_plan, t_section) = {
        let p = DrawingProject::new(s.doc()?)?;
        let marker = compute_markers_for_view(&p, m.plan)?.into_iter().find(|x| x.source_entity_id == Id(m.line.0)).ok_or("no marker")?;
        let geometry = poly(s.doc()?, Id(plan_line.0))?;
        (lamb_core::geometry::polyline::closest_point_on_segment(&resolved_segments(&geometry)[0], marker.position).t, marker.source_segment_param)
    };
    let anchor = |h: Handle, t: f64| json!({"entityId": h.0, "segmentIndex": 0, "segmentParam": t});
    let r = s.execute("link", &json!({"a": anchor(plan_line, t_plan), "b": anchor(m.line, t_section)}))?;
    assert_eq!(unlinked(&s)?, 0, "LINK clears the memory");
    assert_eq!(pair_links(&s, plan_line, m.line)?.len(), 1);

    // UNLINK again, then erase either line: the entry goes with it, undo brings it back.
    s.execute("unlink", &json!({"linkId": r["linkId"]}))?;
    assert_eq!(unlinked(&s)?, 1);
    s.execute("erase", &json!({"handles": [plan_line.hex()]}))?;
    assert_eq!(unlinked(&s)?, 0, "erasing a line clears its entry");
    s.undo()?;
    assert_eq!(unlinked(&s)?, 1, "one undo restores it");
    Ok(())
}

/// T598: unlinking one segment of a corner on a marker unlinks the crossing, so the marker its other
/// segment makes there does not relink.
#[test]
fn an_unlink_at_a_corner_covers_both_segments() -> R {
    let mut m = meeting()?;
    m.s.execute("editview", &json!({"viewId": m.plan.0}))?;
    m.s.execute("layer.current", &json!({"name": "WALL-EXT"}))?;
    let before = block_handles(m.s.doc()?, m.plan);
    m.s.execute("pline", &json!({"points": [[4000, 1000], [5000, 1000], [5000, 2000]]}))?;
    let plan_line = block_handles(m.s.doc()?, m.plan).into_iter().find(|h| !before.contains(h)).ok_or("no polyline")?;
    let found = pair_links(&m.s, plan_line, m.line)?;
    assert!(!found.is_empty(), "the corner sits on the marker");
    for l in &found {
        m.s.execute("unlink", &json!({"linkId": l.id.0}))?;
    }
    m.s.execute("stretch", &json!({"window": [[3950, 950], [4050, 1050]], "delta": [-500, 0]}))?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "neither segment relinks");
    Ok(())
}

/// T598: more than one same-layer line at a circle is a drawing error: the link already there stays
/// and nothing new forms, however the second line arrived, from either side of the crossing.
#[test]
fn two_lines_at_one_circle_form_no_new_link() -> R {
    let mut m = meeting()?;
    let first = beside_marker(&mut m, "WALL-EXT")?;
    stretch_onto(&mut m.s)?;
    let held = pair_links(&m.s, first, m.line)?;
    assert_eq!(held.len(), 1);

    // Stretched onto the circle.
    let second = draw_on(&mut m.s, m.plan, "WALL-EXT", [6000.0, 800.0], [6000.0, 1200.0])?;
    m.s.execute("stretch", &json!({"window": [[5950, 1150], [6050, 1250]], "delta": [-2000, 0]}))?;
    assert!(pair_links(&m.s, second, m.line)?.is_empty(), "a second line stretched there");
    // Drawn through the circle.
    let third = draw_on(&mut m.s, m.plan, "WALL-EXT", [5000.0, 500.0], [5000.0, 1500.0])?;
    assert!(pair_links(&m.s, third, m.line)?.is_empty(), "a line drawn there");
    assert_eq!(pair_links(&m.s, first, m.line)?, held, "the link already there stays");

    // From the section side: a new section line through the point where several plan lines cross
    // the cut links none of them, and the old one's link went with it.
    m.s.execute("editview", &json!({"viewId": m.section.0}))?;
    m.s.execute("erase", &json!({"handles": [m.line.hex()]}))?;
    let y = {
        let p = DrawingProject::new(m.s.doc()?)?;
        compute_markers_for_view(&p, m.section)?.first().ok_or("no section marker")?.position.y
    };
    let again = draw_on(&mut m.s, m.section, "WALL-EXT", [2000.0, y - 1000.0], [2000.0, y + 1000.0])?;
    for line in [first, second, third] {
        assert!(pair_links(&m.s, line, again)?.is_empty(), "stacked markers form no link");
    }
    Ok(())
}

/// T598: an unaccepted AI line is left to `proposals`: step 3b links neither to it nor from it, and
/// it stays unaccepted.
#[test]
fn an_unaccepted_ai_line_gets_no_link_from_an_edit() -> R {
    let set_proposal = |s: &mut Session, h: Handle| -> R {
        let mut err = None;
        s.doc_mut()?.modify_entity(h, |e| {
            err = lamb_cadcraft::read_entity_data(&e.common)
                .and_then(|mut data| {
                    data.ai_origin = Some(serde_json::from_value(json!({"proposalId": "t598", "accepted": false})).expect("origin"));
                    lamb_cadcraft::set_entity_data(&mut e.common, &data)
                })
                .err();
        })?;
        Ok(err.map_or(Ok(()), Err)?)
    };
    let accepted = |s: &Session, h: Handle| -> Result<bool, Box<dyn std::error::Error>> {
        let e = s.doc()?.entity(h).ok_or("entity missing")?;
        Ok(lamb_cadcraft::read_entity_data(&e.common)?.ai_origin.ok_or("no origin")?.accepted)
    };

    // The marker's source is the AI line.
    let mut m = meeting()?;
    let plan_line = beside_marker(&mut m, "WALL-EXT")?;
    set_proposal(&mut m.s, m.line)?;
    stretch_onto(&mut m.s)?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "no link to an AI line");
    assert!(!accepted(&m.s, m.line)?, "and it stays unaccepted");

    // The touched line is the AI line.
    let mut m = meeting()?;
    let plan_line = beside_marker(&mut m, "WALL-EXT")?;
    set_proposal(&mut m.s, plan_line)?;
    stretch_onto(&mut m.s)?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "no link from an AI line");
    assert!(!accepted(&m.s, plan_line)?, "and it stays unaccepted");
    Ok(())
}

/// The height of the Crossbar section's first marker, which `m.line` is drawn around.
fn section_y(m: &Meeting) -> Result<f64, Box<dyn std::error::Error>> {
    let p = DrawingProject::new(m.s.doc()?)?;
    Ok(compute_markers_for_view(&p, m.section)?.first().ok_or("no section marker")?.position.y)
}

/// T650's stage: `m.line` and the returned diagonal, same-layer section lines through the point where
/// the returned same-layer plan line crosses the cut, none of them linked.
fn crowded() -> Result<(Meeting, Handle, Handle), Box<dyn std::error::Error>> {
    let mut m = meeting()?;
    let y = section_y(&m)?;
    let extra = draw_on(&mut m.s, m.section, "WALL-EXT", [1000.0, y - 1000.0], [3000.0, y + 1000.0])?;
    let plan_line = draw_on(&mut m.s, m.plan, "WALL-EXT", [4000.0, 1000.0], [6000.0, 1000.0])?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty() && pair_links(&m.s, plan_line, extra)?.is_empty(), "stacked: no link");
    Ok((m, extra, plan_line))
}

fn crowded_issues(s: &mut Session) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let r = s.execute("resolve", &json!({}))?;
    Ok(r["issues"].as_array().ok_or("no issues")?.iter().filter(|i| i["kind"] == "crowded_marker").cloned().collect())
}

/// T650: moving the extra line off a crowded circle clears the issue and links the pair it leaves, in
/// that undo step.
#[test]
fn moving_the_extra_line_off_a_crowded_marker_links_the_pair() -> R {
    let (mut m, extra, plan_line) = crowded()?;
    assert_eq!(crowded_issues(&mut m.s)?.len(), 1);
    let geometry = poly(m.s.doc()?, Id(extra.0))?;

    m.s.execute("editview", &json!({"viewId": m.section.0}))?;
    m.s.execute("move", &json!({"handles": [extra.hex()], "delta": [500, 0]}))?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the pair left links");
    assert!(pair_links(&m.s, plan_line, extra)?.is_empty());
    assert!(crowded_issues(&mut m.s)?.is_empty(), "the issue clears");

    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");
    assert_eq!(poly(m.s.doc()?, Id(extra.0))?, geometry, "and the move");
    assert_eq!(crowded_issues(&mut m.s)?.len(), 1, "and the issue is back");
    Ok(())
}

/// T650: erasing the extra line does the same, and from the plan side too.
#[test]
fn erasing_the_extra_line_of_a_crowded_marker_links_the_pair() -> R {
    let (mut m, extra, plan_line) = crowded()?;
    m.s.execute("editview", &json!({"viewId": m.section.0}))?;
    m.s.execute("erase", &json!({"handles": [extra.hex()]}))?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the pair left links");
    assert!(crowded_issues(&mut m.s)?.is_empty());
    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");

    // Two plan lines through the plan circle of a section line 3000 along the cut, at (5000, 2000).
    let mut m = meeting()?;
    let y = section_y(&m)?;
    let first = draw_on(&mut m.s, m.plan, "WALL-EXT", [4000.0, 2000.0], [6000.0, 2000.0])?;
    let second = draw_on(&mut m.s, m.plan, "WALL-EXT", [4000.0, 1000.0], [6000.0, 3000.0])?;
    let upright = draw_on(&mut m.s, m.section, "WALL-EXT", [3000.0, y - 1000.0], [3000.0, y + 1000.0])?;
    assert!(pair_links(&m.s, first, upright)?.is_empty() && pair_links(&m.s, second, upright)?.is_empty(), "stacked: no link");
    let list = crowded_issues(&mut m.s)?;
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0]["viewId"], json!(m.plan.0), "named in the plan");
    m.s.execute("editview", &json!({"viewId": m.plan.0}))?;
    m.s.execute("erase", &json!({"handles": [second.hex()]}))?;
    assert_eq!(pair_links(&m.s, first, upright)?.len(), 1, "the plan line left links");
    Ok(())
}

/// T650: changing the extra line to another layer takes it out of the count, and the pair it leaves links.
#[test]
fn the_extra_line_on_another_layer_does_not_count() -> R {
    let (mut m, extra, plan_line) = crowded()?;
    m.s.execute("properties.set", &json!({"handles": [extra.hex()], "layer": "0"}))?;
    assert!(crowded_issues(&mut m.s)?.is_empty());
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the pair left links");
    Ok(())
}

/// T650: the sweep keeps step 3b's filters: a remembered unlink is not relinked, and the line it
/// remembers no longer counts toward a crowded marker.
#[test]
fn the_sweep_does_not_relink_a_remembered_pair() -> R {
    let mut m = meeting()?;
    let plan_line = draw_on(&mut m.s, m.plan, "WALL-EXT", [4000.0, 1000.0], [6000.0, 1000.0])?;
    let id = pair_links(&m.s, plan_line, m.line)?.first().ok_or("no link")?.id;
    m.s.execute("unlink", &json!({"linkId": id.0}))?;

    let y = section_y(&m)?;
    let extra = draw_on(&mut m.s, m.section, "WALL-EXT", [1000.0, y - 1000.0], [3000.0, y + 1000.0])?;
    assert!(crowded_issues(&mut m.s)?.is_empty(), "the unlinked line does not count");
    m.s.execute("move", &json!({"handles": [extra.hex()], "delta": [500, 0]}))?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "the remembered pair stays apart");
    assert_eq!(unlinked(&m.s)?, 1);
    Ok(())
}

/// T650: a Seen-role plan line stretched onto a section line's marker links in that step.
#[test]
fn a_seen_line_stretched_onto_a_section_lines_marker_links() -> R {
    let mut m = meeting()?;
    let plan_line = beside_marker(&mut m, "WALL-EXT")?;
    m.s.execute("setrole", &json!({"handles": [plan_line.hex()], "role": "seen"}))?;
    stretch_onto(&mut m.s)?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1);
    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");
    Ok(())
}

/// T650: a line changed onto the layer of the source of the marker it sits at links in that step;
/// so does a source changed onto the layer of the line at its marker.
#[test]
fn a_line_changed_onto_its_partners_layer_links() -> R {
    let mut m = meeting()?;
    let plan_line = draw_on(&mut m.s, m.plan, "0", [4000.0, 1000.0], [6000.0, 1000.0])?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "another layer: no link");
    m.s.execute("properties.set", &json!({"handles": [plan_line.hex()], "layer": "WALL-EXT"}))?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the line relayered");
    m.s.undo()?;
    assert!(pair_links(&m.s, plan_line, m.line)?.is_empty(), "one undo removes the link");

    m.s.execute("editview", &json!({"viewId": m.section.0}))?;
    m.s.execute("properties.set", &json!({"handles": [m.line.hex()], "layer": "0"}))?;
    assert_eq!(pair_links(&m.s, plan_line, m.line)?.len(), 1, "the source relayered");
    Ok(())
}

/// T650: a command touching nothing near a marker adds no link, even with a hollow one elsewhere.
#[test]
fn an_edit_away_from_a_marker_adds_no_link() -> R {
    let (mut m, _extra, _plan_line) = crowded()?;
    let far = draw_on(&mut m.s, m.plan, "WALL-EXT", [20000.0, 20000.0], [21000.0, 20000.0])?;
    let before = links(&m.s)?;
    m.s.execute("move", &json!({"handles": [far.hex()], "delta": [0, 500]}))?;
    assert_eq!(links(&m.s)?, before);
    Ok(())
}

// ------------------------------------------ LAMB T752: a carried link moves the whole face --

type Pts<'a> = &'a [[f64; 2]];

/// Placed views in global coordinates: `plans` are (cut elevation, lines), `sections` (cut line
/// from, to, lines in (u, z)); the views are named P0.., S0... `links` join (view name, line,
/// segment) pairs, each end's param where the caller puts it.
type LinkEnd = (&'static str, usize, usize, f64);
fn building(
    plans: &[(f64, &[Pts<'_>])],
    sections: &[([f64; 2], [f64; 2], &[Pts<'_>])],
    links: &[(LinkEnd, LinkEnd)],
) -> Result<Drawing, Box<dyn std::error::Error>> {
    built(&building_project(plans, sections, links)?)
}

fn building_project(
    plans: &[(f64, &[Pts<'_>])],
    sections: &[([f64; 2], [f64; 2], &[Pts<'_>])],
    links: &[(LinkEnd, LinkEnd)],
) -> Result<Project, Box<dyn std::error::Error>> {
    let ident = json!({"originX": 0, "originY": 0, "rotation": 0});
    let pt = |p: &[f64; 2]| json!({"x": p[0], "y": p[1]});
    let id = |view: &str, i: usize| -> u64 {
        let n: u64 = view[1..].parse().expect("view number");
        100 * (n + if view.starts_with('P') { 1 } else { 11 }) + i as u64
    };
    let ents = |view: &str, view_id: u64, lines: &[Pts<'_>]| {
        lines
            .iter()
            .enumerate()
            .map(|(i, pts)| {
                json!({"id": id(view, i), "layerId": "layer-0", "role": "cut", "viewId": view_id, "geometry": {"kind": "polyline", "geometry": {
                    "closed": pts.first() == pts.last(), "start": pt(&pts[0]), "segments": pts[1..].iter().map(|p| json!({"bulge": 0, "to": pt(p)})).collect::<Vec<_>>()}}})
            })
            .collect::<Vec<_>>()
    };
    let mut views = Vec::new();
    for (i, (cut, lines)) in plans.iter().enumerate() {
        let (name, view_id) = (format!("P{i}"), 1 + i as u64);
        views.push(json!({"id": view_id, "kind": "plan", "name": name, "entities": ents(&name, view_id, lines),
            "placement": {"kind": "plan", "cutElevation": cut, "levelId": 41, "transform": ident}}));
    }
    for (i, (from, to, lines)) in sections.iter().enumerate() {
        let (name, view_id) = (format!("S{i}"), 11 + i as u64);
        views.push(json!({"id": view_id, "kind": "vertical", "intent": "section", "name": name, "entities": ents(&name, view_id, lines),
            "placement": {"kind": "vertical", "hostViewId": 1, "transform": ident,
                "cutLine": {"closed": false, "start": pt(from), "segments": [{"bulge": 0, "to": pt(to)}]}}}));
    }
    let end = |(view, i, seg, t): LinkEnd| json!({"entityId": id(view, i), "segmentIndex": seg, "segmentParam": t});
    let links: Vec<_> = links
        .iter()
        .zip(31u64..)
        .map(|(&(a, b), id)| {
            json!({"a": end(a), "b": end(b), "createdAt": "2026-01-01T00:00:00.000Z", "createdBy": {"kind": "user", "userId": "t"}, "id": id, "origin": "automatic"})
        })
        .collect();
    Ok(serde_json::from_value(json!({
        "commandLog": [], "name": "T752", "patterns": {}, "schemaVersion": 3, "levels": [],
        "defaults": {"defaultCutHeightMm": 1000, "defaultFloorToFloorMm": 3000, "defaultSurfaceDepthMm": 2700,
            "defaultSurfaceHeightMm": 2700, "dimTextHeightPaperMm": 3, "plotScale": 50, "units": "mm"},
        "layers": [{"color": "#d0d0d0", "defaultRole": "cut", "id": "layer-0", "lineweight": 0.25, "locked": false, "name": "0", "visible": true}],
        "links": links, "views": views
    }))?)
}

/// `project` as a drawing whose links all hold.
fn built(project: &Project) -> Result<Drawing, Box<dyn std::error::Error>> {
    let d = project_to_drawing(project)?.0;
    let p = DrawingProject::new(&d)?;
    for l in p.document().links.iter() {
        assert!(link_still_coincides(&p, l)?, "fixture link holds: {l:?}");
    }
    Ok(d.clone())
}

/// View `name` and its line `i`.
fn named(s: &Session, name: &str, i: usize) -> Result<(Id, Id), Box<dyn std::error::Error>> {
    let p = DrawingProject::new(s.doc()?)?;
    let v = p.views().find(|v| v.name == name).ok_or("no such view")?;
    let e = p.entities(v.id).nth(i).ok_or("no such line")?.id;
    Ok((v.id, e))
}

/// The vertices of line `i` of view `name`, rounded to a thousandth.
fn vertices(s: &Session, name: &str, i: usize) -> Result<Vec<[f64; 2]>, Box<dyn std::error::Error>> {
    let r = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
    let g = poly(s.doc()?, named(s, name, i)?.1)?;
    Ok(std::iter::once(g.start).chain(g.segments.iter().map(|x| x.to)).map(|p| [r(p.x), r(p.y)]).collect())
}

fn opened(d: Drawing) -> Session {
    register();
    let mut s = Session::new();
    s.open_drawing(d, "t752", None);
    install_link_maintenance(&mut s);
    s
}

/// MOVE of lines `which` of view `name`, every link on them carried or none; the `Links:` echo.
fn move_lines(s: &mut Session, name: &str, which: &[usize], delta: [f64; 2], carry: bool) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let (view, _) = named(s, name, 0)?;
    let ids = which.iter().map(|&i| named(s, name, i).map(|n| n.1)).collect::<Result<Vec<_>, _>>()?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    let mark = s.log_mark();
    let travel = links(s)?.iter().filter(|l| carry && ids.iter().any(|e| on(l, *e))).map(|l| l.id.0).collect();
    s.set_travel(travel);
    s.execute("move", &json!({"handles": ids.iter().map(|e| hex(*e)).collect::<Vec<_>>(), "delta": delta}))?;
    Ok(s.log_since(mark).iter().find(|l| l.starts_with("Links: ")).cloned())
}

fn every_link_holds(s: &Session, count: usize) -> R {
    let p = DrawingProject::new(s.doc()?)?;
    assert_eq!(p.document().links.len(), count);
    for l in &p.document().links {
        assert!(link_still_coincides(&p, l)?, "{l:?}");
    }
    Ok(())
}

/// Closed: its last point is its first.
const ROOM: [[f64; 2]; 5] = [[1000.0, 1000.0], [6000.0, 1000.0], [6000.0, 4000.0], [1000.0, 4000.0], [1000.0, 1000.0]];

/// One room on two storeys (cuts 1000 and 4000); S0 through both, S1 linked to the upper plan only.
fn two_storeys() -> Result<Session, Box<dyn std::error::Error>> {
    let tall: Pts<'_> = &[[1000.0, 0.0], [1000.0, 6000.0], [6000.0, 6000.0], [6000.0, 0.0]];
    let (left, right): (Pts<'_>, Pts<'_>) = (&[[1000.0, 3500.0], [1000.0, 6500.0]], &[[6000.0, 3500.0], [6000.0, 6500.0]]);
    let t = |y: f64| (y - 1000.0) / 3000.0;
    Ok(opened(building(
        &[(1000.0, &[&ROOM]), (4000.0, &[&ROOM])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[tall]), ([0.0, 3000.0], [9000.0, 3000.0], &[left, right])],
        &[
            (("P0", 0, 3, 1.0 - t(2000.0)), ("S0", 0, 0, 1.0 / 6.0)),
            (("P0", 0, 1, t(2000.0)), ("S0", 0, 2, 5.0 / 6.0)),
            (("P1", 0, 3, 1.0 - t(2000.0)), ("S0", 0, 0, 4.0 / 6.0)),
            (("P1", 0, 1, t(2000.0)), ("S0", 0, 2, 2.0 / 6.0)),
            (("P1", 0, 3, 1.0 - t(3000.0)), ("S1", 0, 0, 0.5 / 3.0)),
            (("P1", 0, 1, t(3000.0)), ("S1", 1, 0, 0.5 / 3.0)),
        ],
    )?))
}

fn shifted(pts: Pts<'_>, dx: f64) -> Vec<[f64; 2]> {
    pts.iter().map(|p| [p[0] + dx, p[1]]).collect()
}

#[test]
fn a_carried_wall_moves_its_face_in_every_linked_view() -> R {
    let mut s = two_storeys()?;
    let original = links(&s)?;
    let echo = move_lines(&mut s, "P0", &[0], [100.0, 0.0], true)?;
    assert_eq!(vertices(&s, "S0", 0)?, [[1100.0, 0.0], [1100.0, 6000.0], [6100.0, 6000.0], [6100.0, 0.0]]);
    assert_eq!(vertices(&s, "P1", 0)?, shifted(&ROOM, 100.0), "the upper wall");
    assert_eq!(vertices(&s, "S1", 0)?, [[1100.0, 3500.0], [1100.0, 6500.0]]);
    assert_eq!(vertices(&s, "S1", 1)?, [[6100.0, 3500.0], [6100.0, 6500.0]]);
    every_link_holds(&s, 6)?;
    assert_eq!(links(&s)?.iter().map(|l| l.id).collect::<Vec<_>>(), original.iter().map(|l| l.id).collect::<Vec<_>>());
    assert_eq!(echo.as_deref(), Some("Links: 6 lines moved in 3 views"));
    s.undo()?;
    for (v, i) in [("P0", 0), ("P1", 0)] {
        assert_eq!(vertices(&s, v, i)?, ROOM, "one undo restores {v}");
    }
    assert_eq!(vertices(&s, "S1", 0)?, [[1000.0, 3500.0], [1000.0, 6500.0]]);
    assert_eq!(links(&s)?, original);

    let echo = move_lines(&mut s, "P0", &[0], [100.0, 0.0], false)?;
    assert_eq!(vertices(&s, "P1", 0)?, ROOM);
    assert_eq!(vertices(&s, "S0", 0)?[0], [1000.0, 0.0]);
    every_link_holds(&s, 4)?;
    assert_eq!(echo.as_deref(), Some("Links: 2 links broken (select their circles to carry them)"));
    Ok(())
}

#[test]
fn execute_carries_links_only_when_asked() -> R {
    let mut s = two_storeys()?;
    let (view, wall) = named(&s, "P0", 0)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("move", &json!({"handles": [hex(wall)], "delta": [100, 0]}))?;
    assert_eq!(vertices(&s, "P1", 0)?, ROOM);
    assert_eq!(links(&s)?.len(), 4);
    s.undo()?;
    s.execute("move", &json!({"handles": [hex(wall)], "delta": [100, 0], "carryLinks": true}))?;
    assert_eq!(vertices(&s, "P1", 0)?, shifted(&ROOM, 100.0));
    assert_eq!(vertices(&s, "S1", 1)?, [[6100.0, 3500.0], [6100.0, 6500.0]]);
    every_link_holds(&s, 6)?;
    assert!(s.travel().is_empty(), "the set was for that one command");
    s.execute("move", &json!({"handles": [hex(wall)], "delta": [100, 0]}))?;
    assert_eq!(vertices(&s, "P1", 0)?, shifted(&ROOM, 100.0), "not carried again");
    Ok(())
}

#[test]
fn a_sloped_section_line_carries_its_plan_wall_up_and_across() -> R {
    let d = building(
        &[(1000.0, &[&[[5000.0, -3000.0], [5000.0, 3000.0]]])],
        &[([0.0, 0.0], [9000.0, 0.0], &[&[[4000.0, 0.0], [6000.0, 2000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 0.5))],
    )?;
    let mut s = opened(d);
    for (delta, x) in [([0.0, 100.0], 4900.0), ([100.0, 0.0], 5100.0)] {
        move_lines(&mut s, "S0", &[0], delta, true)?;
        assert_eq!(vertices(&s, "P0", 0)?, [[x, -3000.0], [x, 3000.0]], "{delta:?}");
        every_link_holds(&s, 1)?;
        s.undo()?;
    }
    Ok(())
}

/// A 45° wall y = x - 3000 on two plans; S0 along X at y = 2000 joins them, S1 along Y at x = 4000
/// is linked to the upper one. Moved 100 across itself, every crossing moves 141.421.
#[test]
fn an_oblique_wall_carries_the_plan_above_and_its_section() -> R {
    let wall: Pts<'_> = &[[3000.0, 0.0], [7000.0, 4000.0]];
    let d = building(
        &[(1000.0, &[wall]), (4000.0, &[wall])],
        &[
            ([0.0, 2000.0], [9000.0, 2000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0]]]),
            ([4000.0, 0.0], [4000.0, 9000.0], &[&[[1000.0, 3000.0], [1000.0, 5000.0]]]),
        ],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 0.5), ("S0", 0, 0, 4.0 / 6.0)), (("P1", 0, 0, 0.25), ("S1", 0, 0, 0.5))],
    )?;
    let mut s = opened(d);
    let k = 100.0 / 2f64.sqrt();
    move_lines(&mut s, "P0", &[0], [-k, k], true)?;
    for p in vertices(&s, "P1", 0)? {
        assert!((p[1] - (p[0] - 3000.0) - 2.0 * k).abs() < 0.01, "{p:?}");
    }
    assert_eq!(vertices(&s, "S0", 0)?[0], [4858.579, 0.0]);
    assert_eq!(vertices(&s, "S1", 0)?[0], [1141.421, 3000.0]);
    every_link_holds(&s, 3)
}

/// The upper wall is on two faces: a plumb wall's (through S0), which a move along it leaves still,
/// and a 45° wall's (through S1), which the same move shifts by -100.
#[test]
fn a_line_two_faces_would_move_differently_is_held() -> R {
    let d = building(
        &[(1000.0, &[&[[5000.0, 1000.0], [5000.0, 2500.0]], &[[4500.0, 2500.0], [5500.0, 3500.0]]]), (4000.0, &[&[[5000.0, 0.0], [5000.0, 5000.0]]])],
        &[
            ([0.0, 2000.0], [9000.0, 2000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0]]]),
            ([0.0, 3000.0], [9000.0, 3000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0]]]),
        ],
        &[
            (("P0", 0, 0, 2.0 / 3.0), ("S0", 0, 0, 1.0 / 6.0)),
            (("P0", 1, 0, 0.5), ("S1", 0, 0, 1.0 / 6.0)),
            (("P1", 0, 0, 0.4), ("S0", 0, 0, 4.0 / 6.0)),
            (("P1", 0, 0, 0.6), ("S1", 0, 0, 4.0 / 6.0)),
        ],
    )?;
    let mut s = opened(d);
    let echo = move_lines(&mut s, "P0", &[0, 1], [0.0, 100.0], true)?;
    assert_eq!(vertices(&s, "P1", 0)?, [[5000.0, 0.0], [5000.0, 5000.0]], "held");
    assert_eq!(vertices(&s, "S0", 0)?[0], [5000.0, 0.0]);
    assert_eq!(vertices(&s, "S1", 0)?[0], [4900.0, 0.0]);
    assert_eq!(echo.as_deref(), Some("Links: 1 line moved in 1 view; 1 held; 1 link broken (select its circle to carry it)"));
    every_link_holds(&s, 3)
}

/// The upper plan's 45° wall and the section's wall under a sloped roof both change length as they
/// slide, so both stored ends drift off the crossing: they are put back on it and the link lives.
#[test]
fn a_link_whose_two_ends_both_changed_length_survives() -> R {
    let room: Pts<'_> = &[[1000.0, 1000.0], [4000.0, 1000.0], [7000.0, 4000.0], [7000.0, 6000.0], [1000.0, 6000.0], [1000.0, 1000.0]];
    let d = building(
        &[(1000.0, &[room]), (4000.0, &[room])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0], [3000.0, 7000.0]]])],
        &[(("P0", 0, 1, 1.0 / 3.0), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 1, 1.0 / 3.0), ("S0", 0, 0, 4.0 / 6.0))],
    )?;
    let mut s = opened(d);
    move_lines(&mut s, "P0", &[0], [100.0, 0.0], true)?;
    assert_eq!(vertices(&s, "S0", 0)?, [[5100.0, 0.0], [5100.0, 5950.0], [3000.0, 7000.0]]);
    assert_eq!(vertices(&s, "P1", 0)?[1..3], [[4100.0, 1000.0], [7000.0, 3900.0]]);
    every_link_holds(&s, 2)
}

// ------------------------------------- LAMB T755: a turned wall turns its face in every view --

/// STRETCH of the vertices of view `name` within 50 of `at`, the links on its line 0 carried or
/// none; the `Links:` echo.
fn drag_vertex(s: &mut Session, name: &str, at: [f64; 2], delta: [f64; 2], carry: bool) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let args = json!({"window": [[at[0] - 50.0, at[1] - 50.0], [at[0] + 50.0, at[1] + 50.0]], "delta": delta});
    turn(s, name, "stretch", &args, carry)
}

fn turn(s: &mut Session, name: &str, cmd: &str, args: &serde_json::Value, carry: bool) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let (view, line) = named(s, name, 0)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    let mark = s.log_mark();
    let travel = links(s)?.iter().filter(|l| carry && on(l, line)).map(|l| l.id.0).collect();
    s.set_travel(travel);
    s.execute(cmd, args)?;
    Ok(s.log_since(mark).iter().find(|l| l.starts_with("Links: ")).cloned())
}

/// [`ROOM`] on two storeys. S0 (along X at y = 2000) crosses its right wall, S1 (along Y at x = 3000)
/// its bottom one; `bottom` false leaves the bottom walls unlinked.
fn cornered(bottom: bool) -> Result<Session, Box<dyn std::error::Error>> {
    let t = |z: f64| z / 6000.0;
    let mut links = vec![(("P0", 0, 1, 1.0 / 3.0), ("S0", 0, 0, t(1000.0))), (("P1", 0, 1, 1.0 / 3.0), ("S0", 0, 0, t(4000.0)))];
    if bottom {
        links.extend([(("P0", 0, 0, 0.4), ("S1", 0, 0, t(1000.0))), (("P1", 0, 0, 0.4), ("S1", 0, 0, t(4000.0)))]);
    }
    Ok(opened(building(
        &[(1000.0, &[&ROOM]), (4000.0, &[&ROOM])],
        &[
            ([0.0, 2000.0], [9000.0, 2000.0], &[&[[6000.0, 0.0], [6000.0, 6000.0]]]),
            ([3000.0, 0.0], [3000.0, 9000.0], &[&[[1000.0, 0.0], [1000.0, 6000.0]]]),
        ],
        &links,
    )?))
}

const TURNED_ROOM: [[f64; 2]; 5] = [[1000.0, 1000.0], [6300.0, 800.0], [6000.0, 4000.0], [1000.0, 4000.0], [1000.0, 1000.0]];

#[test]
fn a_dragged_corner_turns_both_walls_on_every_floor() -> R {
    let mut s = cornered(true)?;
    let original = links(&s)?;
    let echo = drag_vertex(&mut s, "P0", [6000.0, 1000.0], [300.0, -200.0], true)?;
    assert_eq!(vertices(&s, "P0", 0)?, TURNED_ROOM);
    assert_eq!(vertices(&s, "P1", 0)?, TURNED_ROOM, "the corner above lands on the same XY");
    assert_eq!(vertices(&s, "S0", 0)?, [[6187.5, 0.0], [6187.5, 6000.0]]);
    assert_eq!(vertices(&s, "S1", 0)?, [[924.528, 0.0], [924.528, 6000.0]]);
    every_link_holds(&s, 4)?;
    assert_eq!(links(&s)?.iter().map(|l| l.id).collect::<Vec<_>>(), original.iter().map(|l| l.id).collect::<Vec<_>>());
    assert_eq!(echo.as_deref(), Some("Links: 4 lines moved in 3 views"));
    s.undo()?;
    for v in ["P0", "P1"] {
        assert_eq!(vertices(&s, v, 0)?, ROOM, "one undo restores {v}");
    }
    assert_eq!(vertices(&s, "S0", 0)?[0], [6000.0, 0.0]);
    assert_eq!(vertices(&s, "S1", 0)?[0], [1000.0, 0.0]);
    assert_eq!(links(&s)?, original);

    drag_vertex(&mut s, "P0", [6000.0, 1000.0], [300.0, -200.0], false)?;
    assert_eq!(vertices(&s, "P0", 0)?, TURNED_ROOM);
    assert_eq!(vertices(&s, "P1", 0)?, ROOM, "links left behind: nothing else changes");
    assert_eq!(vertices(&s, "S0", 0)?[0], [6000.0, 0.0]);
    assert_eq!(vertices(&s, "S1", 0)?[0], [1000.0, 0.0]);
    every_link_holds(&s, 2)
}

/// The unlinked bottom wall above keeps its line, and the corner moves along it.
#[test]
fn an_unlinked_neighbour_above_only_changes_length() -> R {
    let mut s = cornered(false)?;
    drag_vertex(&mut s, "P0", [6000.0, 1000.0], [300.0, -200.0], true)?;
    assert_eq!(vertices(&s, "P1", 0)?, [[1000.0, 1000.0], [6281.25, 1000.0], [6000.0, 4000.0], [1000.0, 4000.0], [1000.0, 1000.0]]);
    assert_eq!(vertices(&s, "S0", 0)?[0], [6187.5, 0.0]);
    Ok(())
}

#[test]
fn a_neighbour_parallel_to_the_new_line_holds_it() -> R {
    let mut s = opened(building(
        &[(1000.0, &[&[[6000.0, 0.0], [6000.0, 4000.0]]]), (4000.0, &[&[[6000.0, 0.0], [6000.0, 3000.0], [7000.0, 7000.0]]])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[&[[6000.0, 0.0], [6000.0, 6000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 2.0 / 3.0), ("S0", 0, 0, 4.0 / 6.0))],
    )?);
    let echo = drag_vertex(&mut s, "P0", [6000.0, 4000.0], [1000.0, 0.0], true)?;
    assert_eq!(vertices(&s, "P1", 0)?, [[6000.0, 0.0], [6000.0, 3000.0], [7000.0, 7000.0]], "held");
    assert_eq!(vertices(&s, "S0", 0)?[0], [6500.0, 0.0]);
    assert_eq!(echo.as_deref(), Some("Links: 1 line moved in 1 view; 1 held; 1 link broken (select its circle to carry it)"));
    every_link_holds(&s, 1)
}

/// T781: the upper wall runs on into a short one about 3 degrees off its line, which the turned lower
/// wall's line meets far past its end.
#[test]
fn a_turn_that_would_flip_the_wall_beside_it_above_is_held() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let above: Pts<'_> = &[[0.0, 1000.0], [3000.0, 1000.0], [3998.5, 1054.1]];
    let mut s = opened(building(
        &[(1000.0, &[&[[0.0, 1000.0], [3000.0, 1000.0]]]), (4000.0, &[above])],
        &[([1500.0, 0.0], [1500.0, 9000.0], &[&[[1000.0, 0.0], [1000.0, 6000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 0.5), ("S0", 0, 0, 4.0 / 6.0))],
    )?);
    let original = links(&s)?;
    grab(&mut s, "P0", (3000.0, 1000.0))?;
    s.preview(cadcraft_geom::Vec2::new(3000.0, 1104.8));
    assert!(followers(&s, "P1", 2.0)?.is_empty(), "the preview shows the held wall staying");
    assert_eq!(followers(&s, "S0", 2.0)?, [[[1052.4, 0.0], [1052.4, 6000.0]]]);
    s.cancel();

    let echo = drag_vertex(&mut s, "P0", [3000.0, 1000.0], [0.0, 104.8], true)?.ok_or("no echo")?;
    assert!(echo.contains("; 1 held"), "{echo}");
    assert_eq!(vertices(&s, "P0", 0)?, [[0.0, 1000.0], [3000.0, 1104.8]], "the edited wall goes where it was put");
    assert_eq!(vertices(&s, "P1", 0)?, above);
    assert_eq!(vertices(&s, "S0", 0)?, [[1052.4, 0.0], [1052.4, 6000.0]]);
    s.undo()?;
    assert_eq!(vertices(&s, "P0", 0)?, [[0.0, 1000.0], [3000.0, 1000.0]]);
    assert_eq!(vertices(&s, "P1", 0)?, above);
    assert_eq!(vertices(&s, "S0", 0)?, [[1000.0, 0.0], [1000.0, 6000.0]]);
    assert_eq!(links(&s)?, original);
    Ok(())
}

/// A plumb wall 4000 long at x = 6000 on two plans, S0 through both at y = 2000.
fn stacked_walls() -> Result<Session, Box<dyn std::error::Error>> {
    let wall: Pts<'_> = &[[6000.0, 0.0], [6000.0, 4000.0]];
    Ok(opened(building(
        &[(1000.0, &[wall]), (4000.0, &[wall])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[&[[6000.0, 0.0], [6000.0, 6000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 0.5), ("S0", 0, 0, 4.0 / 6.0))],
    )?))
}

#[test]
fn a_wall_turned_off_a_cut_leaves_its_section_line() -> R {
    let mut s = stacked_walls()?;
    let echo = drag_vertex(&mut s, "P0", [6000.0, 0.0], [1000.0, 2500.0], true)?;
    assert_eq!(vertices(&s, "S0", 0)?[0], [6000.0, 0.0]);
    assert_eq!(vertices(&s, "P1", 0)?, [[6000.0, 0.0], [6000.0, 4000.0]]);
    assert_eq!(echo.as_deref(), Some("Links: 1 link broken (select its circle to carry it)"));
    every_link_holds(&s, 1)
}

/// ROTATE about the crossing itself: the section line stays, the wall above still turns.
#[test]
fn rotating_a_wall_turns_the_wall_above() -> R {
    for (base, u) in [([6000.0, 2000.0], 6000.0), ([6000.0, 0.0], 6000.0 - 2000.0 * 10f64.to_radians().tan())] {
        let mut s = stacked_walls()?;
        let wall = hex(named(&s, "P0", 0)?.1);
        turn(&mut s, "P0", "rotate", &json!({"handles": [wall], "base": base, "angle": 10}), true)?;
        assert!((vertices(&s, "S0", 0)?[0][0] - u).abs() < 0.01);
        let slope = -(10f64.to_radians().tan());
        for p in vertices(&s, "P1", 0)? {
            assert!((p[0] - base[0] - slope * (p[1] - base[1])).abs() < 0.01, "{p:?}");
        }
        every_link_holds(&s, 2)?;
    }
    Ok(())
}

/// A section line leaned over leans the wall: each floor's line moves to where the face is at its cut.
#[test]
fn a_leaned_section_line_shifts_each_floor_by_its_height() -> R {
    let mut s = stacked_walls()?;
    drag_vertex(&mut s, "S0", [6000.0, 6000.0], [600.0, 0.0], true)?;
    assert_eq!(vertices(&s, "P0", 0)?, [[6100.0, 0.0], [6100.0, 4000.0]]);
    assert_eq!(vertices(&s, "P1", 0)?, [[6400.0, 0.0], [6400.0, 4000.0]]);
    every_link_holds(&s, 2)
}

/// Reversing a polyline names its other walls by the same indices; that is no move.
#[test]
fn a_reversed_polyline_carries_nothing() -> R {
    let mut s = cornered(true)?;
    let wall = hex(named(&s, "P0", 0)?.1);
    turn(&mut s, "P0", "pedit", &json!({"handle": wall, "option": "reverse"}), true)?;
    assert_ne!(vertices(&s, "P0", 0)?, ROOM);
    assert_eq!(vertices(&s, "P1", 0)?, ROOM);
    assert_eq!(vertices(&s, "S0", 0)?[0], [6000.0, 0.0]);
    every_link_holds(&s, 4)
}

// ------------------------------- LAMB T753: a box picks circles, only they carry their links --

/// Section line S0 (u = 5000) through a wall on each of two plans: links 31 at z = 1000 and 32 at
/// z = 4000. The section is open, 6000 tall, so a circle's radius is 40.
fn two_circles() -> Result<Session, Box<dyn std::error::Error>> {
    let wall: Pts<'_> = &[[5000.0, 0.0], [5000.0, 4000.0]];
    let mut s = opened(building(
        &[(1000.0, &[wall]), (4000.0, &[wall])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 0.5), ("S0", 0, 0, 4.0 / 6.0))],
    )?);
    let (view, _) = named(&s, "S0", 0)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.viewport_px = (3000.0, 2000.0);
    let mut v = s.state()?.view();
    v.height = 6000.0;
    s.state_mut()?.set_view(v);
    Ok(s)
}

type Corner = (f64, f64);
/// Over the line's lower end and the lower circle, right to left.
const LOW: (Corner, Corner) = ((5200.0, 1200.0), (4800.0, -200.0));
/// Over the line between the circles.
const BETWEEN: (Corner, Corner) = ((5200.0, 3000.0), (4800.0, 2000.0));
/// The upper circle, right to left.
const HIGH: (Corner, Corner) = ((5200.0, 4200.0), (4800.0, 3800.0));
/// Round the whole line, left to right.
const ROUND: (Corner, Corner) = ((4800.0, -200.0), (5200.0, 6200.0));

fn idle_box(s: &mut Session, (a, b): (Corner, Corner), shift: bool) -> R {
    use cadcraft_geom::Vec2;
    assert!(s.begin_window(Vec2::new(a.0, a.1)));
    s.idle_click(Vec2::new(b.0, b.1), shift)?;
    Ok(())
}

fn points(s: &mut Session, at: &[Corner]) -> R {
    for p in at {
        s.input(cadcraft_engine::Input::Point(cadcraft_geom::Vec2::new(p.0, p.1)))?;
    }
    Ok(())
}

/// Where the walls of P0 and P1 are, and how many links are left.
fn walls(s: &Session) -> Result<(f64, f64, usize), Box<dyn std::error::Error>> {
    Ok((vertices(s, "P0", 0)?[0][0], vertices(s, "P1", 0)?[0][0], links(s)?.len()))
}

#[test]
fn only_the_circles_a_box_takes_carry_their_walls() -> R {
    for (bx, travel, after) in
        [(LOW, vec![31], (5100.0, 5000.0, 1)), (BETWEEN, vec![], (5000.0, 5000.0, 0)), (ROUND, vec![31, 32], (5100.0, 5100.0, 2))]
    {
        let mut s = two_circles()?;
        let line = Handle(named(&s, "S0", 0)?.1.0);
        idle_box(&mut s, bx, false)?;
        assert_eq!((s.selection(), s.travel()), (vec![line], travel.clone()), "idle {bx:?}");
        s.start("move")?;
        points(&mut s, &[(0.0, 0.0), (100.0, 0.0)])?;
        assert!(s.running.is_none());
        assert_eq!(walls(&s)?, after, "idle {bx:?}");
        s.undo()?;
        assert_eq!(walls(&s)?, (5000.0, 5000.0, 2), "one undo");

        // Verb first: the same box at the prompt takes the same circles.
        for command in ["move", "stretch"] {
            s.start(command)?;
            points(&mut s, &[bx.0, bx.1])?;
            assert_eq!((s.selection(), s.travel()), (vec![line], travel.clone()), "{command} {bx:?}");
            if command == "stretch" && bx != ROUND {
                // Only the vertices inside the box would move.
                s.cancel();
                assert!(s.travel().is_empty());
                continue;
            }
            s.input(cadcraft_engine::Input::Enter)?;
            points(&mut s, &[(0.0, 0.0), (100.0, 0.0)])?;
            assert!(s.running.is_none());
            assert_eq!(walls(&s)?, after, "{command} {bx:?}");
            s.undo()?;
        }
    }
    Ok(())
}

#[test]
fn boxes_add_and_remove_circles() -> R {
    let mut s = two_circles()?;
    let line = Handle(named(&s, "S0", 0)?.1.0);
    // A window round a circle but not its line selects nothing, so it picks no circle.
    idle_box(&mut s, ((4800.0, 800.0), (5200.0, 1200.0)), false)?;
    assert!(s.selection().is_empty() && s.travel().is_empty());
    idle_box(&mut s, LOW, false)?;
    // With the line selected, the same window picks the circle it encloses.
    idle_box(&mut s, ((4800.0, 3800.0), (5200.0, 4200.0)), false)?;
    assert_eq!((s.selection(), s.travel()), (vec![line], vec![31, 32]));
    // Shift: a window round one circle takes it out and leaves the line; a crossing one takes both.
    idle_box(&mut s, ((4800.0, 800.0), (5200.0, 1200.0)), true)?;
    assert_eq!((s.selection(), s.travel()), (vec![line], vec![32]));
    idle_box(&mut s, LOW, false)?;
    assert_eq!(s.travel(), vec![32, 31]);
    idle_box(&mut s, HIGH, true)?;
    assert!(s.selection().is_empty() && s.travel().is_empty(), "no line left, no circle left");
    idle_box(&mut s, LOW, false)?;
    idle_box(&mut s, HIGH, false)?;
    assert_eq!(s.travel(), vec![31, 32], "a second crossing box adds");
    s.cancel();
    assert!(s.selection().is_empty() && s.travel().is_empty(), "Esc");
    // The edge of the drawn circle is what counts: 40 from its centre, not 41.
    s.idle_click(cadcraft_geom::Vec2::new(5000.0, 2500.0), false)?;
    for (gap, travel) in [(41.0, vec![]), (39.0, vec![31])] {
        idle_box(&mut s, ((5200.0, 1200.0), (5000.0 + gap, 900.0)), false)?;
        assert_eq!(s.travel(), travel, "{gap}");
    }
    Ok(())
}

#[test]
fn a_clicked_line_carries_only_the_circles_clicked_after_it() -> R {
    use cadcraft_geom::Vec2;
    for circle in [false, true] {
        let mut s = two_circles()?;
        s.idle_click(Vec2::new(5000.0, 2500.0), false)?;
        assert_eq!(s.selection().len(), 1);
        assert!(s.travel().is_empty(), "clicking a line picks no circle");
        if circle {
            s.idle_click(Vec2::new(5030.0, 1000.0), false)?;
            assert_eq!(s.travel(), vec![31]);
        }
        s.start("move")?;
        points(&mut s, &[(0.0, 0.0), (100.0, 0.0)])?;
        assert_eq!(walls(&s)?, if circle { (5100.0, 5000.0, 1) } else { (5000.0, 5000.0, 0) });
    }
    Ok(())
}

// --------------------- LAMB T754: a grip edit's links come along, until a Ctrl tap says otherwise --

/// Grabs the middle grip of S0's line, taps Ctrl `taps` times, places it 100 to the right. The
/// `Links:` echo.
fn drag_middle(s: &mut Session, taps: usize) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let line = Handle(named(s, "S0", 0)?.1.0);
    s.set_selection(vec![line]);
    let d = s.doc()?;
    let grips = cadcraft_engine::grips::shown_grips(d, d.entity(line).ok_or("no line")?, s.anno_view());
    let middle = grips.iter().position(|g| (g.y - 3000.0).abs() < 1e-6).ok_or("no middle grip")?;
    let x = grips.get(middle).ok_or("no middle grip")?.x;
    let mark = s.log_mark();
    s.start_grip_edit(&[(line, middle)])?;
    for _ in 0..taps {
        s.toggle_grip_links();
    }
    points(s, &[(x + 100.0, 3000.0)])?;
    assert!(s.running.is_none());
    Ok(s.log_since(mark).iter().find(|l| l.starts_with("Links: ")).cloned())
}

#[test]
fn a_grip_drag_carries_its_links_until_told_to_leave_them() -> R {
    let mut s = two_circles()?;
    drag_middle(&mut s, 0)?;
    assert_eq!(walls(&s)?, (5100.0, 5100.0, 2));
    assert!(s.travel().is_empty(), "the set was the grip edit's own");
    s.undo()?;

    let echo = drag_middle(&mut s, 1)?;
    assert_eq!(walls(&s)?, (5000.0, 5000.0, 0));
    assert_eq!(echo.as_deref(), Some("Links: 2 links broken (tap Ctrl while dragging to carry them)"));
    s.undo()?;
    drag_middle(&mut s, 0)?;
    assert_eq!(walls(&s)?, (5000.0, 5000.0, 0), "the next drag remembers");
    s.undo()?;
    drag_middle(&mut s, 1)?;
    assert_eq!(walls(&s)?, (5100.0, 5100.0, 2), "another tap brings them again");
    Ok(())
}

#[test]
fn a_circle_picked_by_a_box_is_still_picked_after_a_grip_edit() -> R {
    let mut s = two_circles()?;
    let line = Handle(named(&s, "S0", 0)?.1.0);
    idle_box(&mut s, LOW, false)?;
    assert_eq!(s.travel(), vec![31]);
    s.start_grip_edit(&[(line, 0)])?;
    assert_eq!(s.travel(), vec![31, 32], "every link of the line: its rings show");
    s.cancel();
    assert_eq!((s.selection(), s.travel()), (vec![line], vec![31]));
    // A link the edit broke does not come back into the set.
    s.toggle_grip_links();
    s.start_grip_edit(&[(line, 0)])?;
    s.toggle_grip_links();
    s.input(cadcraft_engine::Input::Enter)?;
    points(&mut s, &[(5100.0, 0.0)])?;
    assert_eq!(walls(&s)?, (5000.0, 5000.0, 0));
    assert!(s.travel().is_empty());
    Ok(())
}

// ----------------------------------- LAMB T772: a line in one section, a line in a crossing one --

/// S0 (along X at y = 3000) and S1 (along Y at x = 3000) cross at u = 3000 in both; the plan is empty.
fn crossing(s0: &[Pts<'_>], s1: &[Pts<'_>], links: &[(LinkEnd, LinkEnd)]) -> Result<Session, Box<dyn std::error::Error>> {
    Ok(opened(building(&[(1000.0, &[])], &[([0.0, 3000.0], [9000.0, 3000.0], s0), ([3000.0, 0.0], [3000.0, 9000.0], s1)], links)?))
}

/// 1 in 4, at z = 2700 on the crossing.
const SLOPE: Pts<'_> = &[[1000.0, 2200.0], [5000.0, 3200.0]];
const LEVEL: Pts<'_> = &[[500.0, 2700.0], [7000.0, 2700.0]];
const LEVEL_OFF: Pts<'_> = &[[500.0, 2900.0], [7000.0, 2900.0]];

fn all_issues(s: &mut Session) -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    Ok(s.execute("resolve", &json!({}))?["issues"].as_array().ok_or("no issues")?.clone())
}

#[test]
fn a_level_line_off_the_slope_it_crosses_is_one_issue() -> R {
    let mut s = crossing(&[SLOPE], &[LEVEL_OFF], &[])?;
    let ((v0, slope), (_, level)) = (named(&s, "S0", 0)?, named(&s, "S1", 0)?);
    let found = all_issues(&mut s)?;
    assert_eq!(found.len(), 1, "{found:?}");
    let i = &found[0];
    assert_eq!((&i["kind"], &i["note"]), (&json!("conflicted_extent"), &json!("0: 2700 in S0, 2900 in S1.")));
    assert_eq!((&i["viewId"], &i["entityIds"]), (&json!(v0.0), &json!([slope.0, level.0])));
    assert_eq!(i["location"], json!({"x": 3000.0, "y": 2900.0}));
    Ok(())
}

#[test]
fn a_line_alone_or_with_two_to_choose_from_is_no_issue() -> R {
    let slab: Pts<'_> = &[[500.0, 3300.0], [7000.0, 3300.0]];
    let short: Pts<'_> = &[[500.0, 2900.0], [2900.0, 2900.0]];
    let near: Pts<'_> = &[[500.0, 2701.5], [7000.0, 2701.5]];
    for (what, s0, s1) in [
        ("slope alone", vec![SLOPE], vec![]),
        ("level alone", vec![], vec![LEVEL]),
        ("two in the crossing section", vec![SLOPE], vec![LEVEL_OFF, slab]),
        ("two beside the slope", vec![SLOPE, slab], vec![LEVEL_OFF]),
        ("stops short of the crossing", vec![SLOPE], vec![short]),
        ("within the height tolerance", vec![SLOPE], vec![near]),
    ] {
        let found = all_issues(&mut crossing(&s0, &s1, &[])?)?;
        assert!(found.is_empty(), "{what}: {found:?}");
    }
    Ok(())
}

#[test]
fn a_level_line_drawn_at_the_slopes_height_links_to_it() -> R {
    let mut s = crossing(&[SLOPE], &[], &[])?;
    let (v0, slope) = named(&s, "S0", 0)?;
    let v1 = {
        let p = DrawingProject::new(s.doc()?)?;
        p.views().find(|v| v.name == "S1").ok_or("no S1")?.id
    };
    let level = draw_edge(&mut s, v1, LEVEL[0], LEVEL[1])?;
    let made = links(&s)?;
    assert_eq!(made.len(), 1, "{made:?}");
    assert!(joins(&made[0], slope, Id(level.0)));
    {
        let p = DrawingProject::new(s.doc()?)?;
        for (view, source) in [(v0, Id(level.0)), (v1, slope)] {
            let m = lamb_core::derivation::markers::compute_link_markers_for_view(&p, view)?;
            assert_eq!(m.iter().map(|m| (m.source_entity_id, m.filled)).collect::<Vec<_>>(), [(source, true)]);
        }
    }
    assert!(all_issues(&mut s)?.is_empty());
    // Uncarried, it leaves the slope: the link goes and the pair is a conflict.
    move_lines(&mut s, "S1", &[0], [0.0, 200.0], false)?;
    assert!(links(&s)?.is_empty());
    assert_eq!(all_issues(&mut s)?.len(), 1);
    // Back through the marker, it links again.
    move_lines(&mut s, "S1", &[0], [0.0, -200.0], false)?;
    every_link_holds(&s, 1)
}

#[test]
fn a_slope_and_its_level_line_move_together() -> R {
    let link = [(("S0", 0, 0, 0.5), ("S1", 0, 0, 2500.0 / 6500.0))];
    let mut s = crossing(&[SLOPE], &[LEVEL], &link)?;
    let both = |s: &Session| -> Result<_, Box<dyn std::error::Error>> { Ok((vertices(s, "S0", 0)?, vertices(s, "S1", 0)?)) };
    let level = |z: f64| vec![[500.0, z], [7000.0, z]];
    let start = both(&s)?;

    // The level line up 100.
    move_lines(&mut s, "S1", &[0], [0.0, 100.0], true)?;
    assert_eq!(both(&s)?, (vec![[1000.0, 2300.0], [5000.0, 3300.0]], level(2800.0)));
    every_link_holds(&s, 1)?;
    s.undo()?;
    assert_eq!(both(&s)?, start);

    // The slope 400 across: its height at the crossing falls 100.
    move_lines(&mut s, "S0", &[0], [400.0, 0.0], true)?;
    assert_eq!(vertices(&s, "S1", 0)?, level(2600.0));
    every_link_holds(&s, 1)?;
    s.undo()?;
    assert_eq!(both(&s)?, start);

    // The slope turned to 0.35: 2900 at the crossing.
    drag_vertex(&mut s, "S0", [5000.0, 3200.0], [0.0, 400.0], true)?;
    assert_eq!(both(&s)?, (vec![[1000.0, 2200.0], [5000.0, 3600.0]], level(2900.0)));
    every_link_holds(&s, 1)?;
    s.undo()?;
    assert_eq!(both(&s)?, start);

    // The level line moved along itself moves nothing.
    move_lines(&mut s, "S1", &[0], [50.0, 0.0], true)?;
    assert_eq!(vertices(&s, "S0", 0)?, SLOPE);
    every_link_holds(&s, 1)
}

/// LAMB T791: S0's slope and, in S1, `LEVEL` and `rivals` through its marker; nothing is linked.
fn crowded_crossing(rivals: &[Pts<'_>]) -> Result<Session, Box<dyn std::error::Error>> {
    let lines: Vec<Pts<'_>> = std::iter::once(LEVEL).chain(rivals.iter().copied()).collect();
    crossing(&[SLOPE], &lines, &[])
}

const RIVAL: Pts<'_> = &[[1000.0, 3200.0], [5000.0, 2200.0]];

fn erase_line(s: &mut Session, name: &str, i: usize) -> R {
    let (view, line) = named(s, name, i)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.execute("erase", &json!({"handles": [hex(line)]}))?;
    Ok(())
}

/// LAMB T791: a rival erased or moved off a crossing section's marker links the pair it leaves, in
/// that undo step.
#[test]
fn a_line_left_alone_at_a_crossing_links() -> R {
    for erase in [true, false] {
        let mut s = crowded_crossing(&[RIVAL])?;
        let ((_, slope), (_, level)) = (named(&s, "S0", 0)?, named(&s, "S1", 0)?);
        if erase {
            erase_line(&mut s, "S1", 1)?;
        } else {
            move_lines(&mut s, "S1", &[1], [0.0, 1000.0], false)?;
        }
        let made = links(&s)?;
        assert_eq!(made.len(), 1, "erase {erase}: {made:?}");
        assert!(joins(&made[0], slope, level));
        every_link_holds(&s, 1)?;
        s.undo()?;
        assert!(links(&s)?.is_empty(), "one undo removes the link");
        assert_eq!(vertices(&s, "S1", 1)?, RIVAL, "and brings the rival back");
    }
    Ok(())
}

/// LAMB T791: two lines left at the marker stay unlinked.
#[test]
fn two_lines_left_at_a_crossing_stay_unlinked() -> R {
    let mut s = crowded_crossing(&[RIVAL, &[[1000.0, 1700.0], [5000.0, 3700.0]]])?;
    erase_line(&mut s, "S1", 2)?;
    assert!(links(&s)?.is_empty());
    Ok(())
}

/// LAMB T791: a pair the user unlinked stays apart when a rival leaves its marker.
#[test]
fn an_unlinked_pair_left_alone_at_a_crossing_stays_unlinked() -> R {
    let mut s = crossing(&[SLOPE], &[], &[])?;
    let v1 = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "S1").ok_or("no S1")?.id();
    draw_edge(&mut s, v1, LEVEL[0], LEVEL[1])?;
    let id = links(&s)?.first().ok_or("no link")?.id;
    s.execute("unlink", &json!({"linkId": id.0}))?;
    let rival = draw_edge(&mut s, v1, RIVAL[0], RIVAL[1])?;
    s.execute("erase", &json!({"handles": [rival.hex()]}))?;
    assert!(links(&s)?.is_empty());
    assert_eq!(unlinked(&s)?, 1);
    Ok(())
}

// ------------------------- LAMB T756: every view previews the lines that follow the one placed --

/// The preview is process-global: one test at a time.
static PREVIEW: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The lines drawn as following in view `name`, rounded to a thousandth.
fn followers(s: &Session, name: &str, min_dash: f64) -> Result<Vec<Vec<[f64; 2]>>, Box<dyn std::error::Error>> {
    let space = cadcraft_doc::Space::Block(lamb_cadcraft::schema::view_block_name(named(s, name, 0)?.0));
    let opts = cadcraft_render::Options { min_dash, view_height: 6000.0, ..Default::default() };
    let list = lamb_cadcraft::overlays::lamb_overlay(s.doc()?, &space, &opts);
    let r = |v: f64| (v * 1e3).round() / 1e3 + 0.0;
    let mine = list.prims.iter().filter(|p| p.handle == Handle(0) && p.color == cadcraft_color::Rgb(0, 190, 255));
    Ok(mine.map(|p| list.points(p).iter().map(|p| [r(p.x), r(p.y)]).collect()).collect())
}

/// Makes the grip of line `name` 0 at `at` hot, with only that line selected and its view edited.
fn grab(s: &mut Session, name: &str, at: Corner) -> R {
    let (view, line) = named(s, name, 0)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    let line = Handle(line.0);
    s.set_selection(vec![line]);
    let d = s.doc()?;
    let grips = cadcraft_engine::grips::shown_grips(d, d.entity(line).ok_or("no line")?, s.anno_view());
    let i = grips.iter().position(|g| (g.x - at.0).hypot(g.y - at.1) < 1e-6).ok_or("no grip there")?;
    s.start_grip_edit(&[(line, i)])?;
    Ok(())
}

#[test]
fn a_dragged_wall_previews_its_section_line_and_the_wall_above() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = two_circles()?;
    let to = cadcraft_geom::Vec2::new(5100.0, 2000.0);
    grab(&mut s, "P0", (5000.0, 2000.0))?;
    s.preview(to);
    let (section, above) = (vec![vec![[5100.0, 0.0], [5100.0, 6000.0]]], vec![vec![[5100.0, 0.0], [5100.0, 4000.0]]]);
    let shown = |s: &Session| -> Result<_, Box<dyn std::error::Error>> { Ok((followers(s, "S0", 2.0)?, followers(s, "P1", 2.0)?)) };
    assert_eq!(shown(&s)?, (section.clone(), above.clone()));
    assert!(followers(&s, "P0", 2.0)?.is_empty(), "the dragged wall has its own preview");
    assert!(followers(&s, "S0", 0.0)?.is_empty(), "never plotted");
    s.toggle_grip_links();
    s.preview(to);
    assert_eq!(shown(&s)?, (vec![], vec![]), "left behind");
    s.toggle_grip_links();
    s.preview(to);
    assert_eq!(shown(&s)?, (section, above));
    s.cancel();
    assert_eq!(shown(&s)?, (vec![], vec![]), "Esc");
    Ok(())
}

#[test]
fn a_move_previews_only_the_picked_circles_line() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut s = two_circles()?;
    idle_box(&mut s, LOW, false)?;
    s.start("move")?;
    points(&mut s, &[(0.0, 0.0)])?;
    s.drag(cadcraft_geom::Vec2::new(100.0, 0.0));
    assert_eq!(followers(&s, "P0", 2.0)?, [[[5100.0, 0.0], [5100.0, 4000.0]]]);
    assert!(followers(&s, "P1", 2.0)?.is_empty());
    points(&mut s, &[(100.0, 0.0)])?;
    assert_eq!(walls(&s)?, (5100.0, 5000.0, 1));
    assert!(followers(&s, "P0", 2.0)?.is_empty(), "placed");
    Ok(())
}

/// In every grip mode, what each other view previews is what the pick then leaves there.
#[test]
fn the_preview_is_what_the_pick_produces() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut followed = 0;
    for (mode, to) in [(5130.0, 2000.0), (5130.0, 2040.0), (5400.0, 2700.0), (5001.0, 2000.2), (5010.0, 2900.0)].into_iter().enumerate() {
        let mut s = two_circles()?;
        let before = [vertices(&s, "S0", 0)?, vertices(&s, "P1", 0)?];
        grab(&mut s, "P0", (5000.0, 2000.0))?;
        for _ in 0..mode {
            s.input(cadcraft_engine::Input::Enter)?;
        }
        s.preview(cadcraft_geom::Vec2::new(to.0, to.1));
        let shown = [followers(&s, "S0", 2.0)?, followers(&s, "P1", 2.0)?];
        points(&mut s, &[to])?;
        assert!(s.running.is_none());
        for ((name, was), shown) in ["S0", "P1"].into_iter().zip(before).zip(shown) {
            let now = vertices(&s, name, 0)?;
            assert_eq!(shown, if now == was { vec![] } else { vec![now] }, "mode {mode}, {name}");
            followed += shown.len();
        }
    }
    assert!(followed >= 4, "{followed}");
    Ok(())
}

/// The line's lower end pulled up past the lower circle: that link breaks though it was carried.
#[test]
fn a_link_broken_while_carried_gets_no_ctrl_advice() -> R {
    for (taps, echo) in [(0, "Links: 1 link broken"), (1, "Links: 1 link broken (tap Ctrl while dragging to carry it)")] {
        let mut s = two_circles()?;
        grab(&mut s, "S0", (5000.0, 0.0))?;
        for _ in 0..taps {
            s.toggle_grip_links();
        }
        let mark = s.log_mark();
        points(&mut s, &[(5000.0, 2000.0)])?;
        assert_eq!(s.log_since(mark).iter().find(|l| l.starts_with("Links: ")).map(String::as_str), Some(echo));
    }
    Ok(())
}

// ---------------- LAMB T768: a polyline grip's Tab steps carry links as its menu's options do ----

/// [`two_circles`] with a corner in both walls, and P0's corner grip hot.
fn hot_corner() -> Result<Session, Box<dyn std::error::Error>> {
    let wall: Pts<'_> = &[[5000.0, 0.0], [5000.0, 4000.0], [8000.0, 4000.0]];
    let mut s = opened(building(
        &[(1000.0, &[wall]), (4000.0, &[wall])],
        &[([0.0, 2000.0], [9000.0, 2000.0], &[&[[5000.0, 0.0], [5000.0, 6000.0]]])],
        &[(("P0", 0, 0, 0.5), ("S0", 0, 0, 1.0 / 6.0)), (("P1", 0, 0, 0.5), ("S0", 0, 0, 4.0 / 6.0))],
    )?);
    grab(&mut s, "P0", (5000.0, 4000.0))?;
    Ok(s)
}

#[test]
fn a_corner_changed_through_tab_leaves_its_links_as_the_menu_does() -> R {
    let _one = PREVIEW.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let to = (5200.0, 2500.0);
    for carry in [true, false] {
        for (tabs, option) in [(1, "add vertex beFore"), (2, "Add vertex"), (3, "Remove vertex")] {
            let run = |tab: bool| -> Result<_, Box<dyn std::error::Error>> {
                let mut s = hot_corner()?;
                if tab {
                    for _ in 0..tabs {
                        s.next_grip_step()?;
                    }
                }
                if !carry {
                    s.toggle_grip_links();
                    assert!(s.prompt_text().contains("(links stay)"), "{}", s.prompt_text());
                }
                if !tab {
                    s.input(cadcraft_engine::Input::Keyword(option.into()))?;
                }
                let was = [vertices(&s, "S0", 0)?, vertices(&s, "P1", 0)?];
                let mut shown = None;
                if s.running.is_some() {
                    s.preview(cadcraft_geom::Vec2::new(to.0, to.1));
                    shown = Some([followers(&s, "S0", 2.0)?, followers(&s, "P1", 2.0)?]);
                    points(&mut s, &[to])?;
                }
                assert!(s.running.is_none());
                let now = [vertices(&s, "S0", 0)?, vertices(&s, "P1", 0)?];
                if let Some(shown) = shown {
                    let moved = was.iter().zip(&now).map(|(w, n)| if w == n { vec![] } else { vec![n.clone()] });
                    assert_eq!(shown.to_vec(), moved.collect::<Vec<_>>(), "{option}, carry {carry}: the preview is what the pick produces");
                }
                let ends: Vec<String> = links(&s)?.iter().map(|l| format!("{:?} {:?} {:?}", l.id, l.a, l.b)).collect();
                Ok((vertices(&s, "P0", 0)?, now, ends))
            };
            assert_eq!(run(true)?, run(false)?, "{option}, carry {carry}");
        }
    }
    Ok(())
}

// ----------------------------------- LAMB T771: a face below a plan's cut plane, seen in the plan --

/// Three risers of a stair under the upper floor, on x = 1500, 1800 and 2100.
const RISER_LINES: [Pts<'_>; 3] = [&[[500.0, 2700.0], [500.0, 2850.0]], &[[800.0, 2550.0], [800.0, 2700.0]], &[[1100.0, 2400.0], [1100.0, 2550.0]]];
/// The floor opening over the first two.
const OPENING: Pts<'_> = &[[1500.0, -500.0], [1900.0, -500.0], [1900.0, 500.0], [1500.0, 500.0], [1500.0, -500.0]];

/// P0 on a floor at 0 and P1 on one at 3000 holding `plan`, each cut 1000 up, and S0 on y = 0 from
/// x = 1000 holding `section`; every line `seen`, on a layer whose default is `seen`.
fn stairwell(plan: &[Pts<'_>], section: &[Pts<'_>], turned: bool) -> Result<Session, Box<dyn std::error::Error>> {
    stairwell_cut(plan, &[([1000.0, 0.0], [4000.0, 0.0], section)], turned)
}

/// [`stairwell`] with the sections given.
fn stairwell_cut(plan: &[Pts<'_>], sections: &[([f64; 2], [f64; 2], &[Pts<'_>])], turned: bool) -> Result<Session, Box<dyn std::error::Error>> {
    let project = building_project(&[(1000.0, &[]), (4000.0, plan)], sections, &[])?;
    let mut v = serde_json::to_value(&project)?;
    let level = |id: u64, floor: f64| json!({"id": id, "name": "L", "order": id, "floorElevation": {"value": floor, "provenance": {"kind": "defaulted", "sourceDefaultId": "t"}}});
    v["levels"] = json!([level(41, 0.0), level(42, 3000.0)]);
    v["layers"][0]["defaultRole"] = json!("seen");
    v["views"][1]["placement"]["levelId"] = json!(42);
    for view in v["views"].as_array_mut().ok_or("no views")? {
        for e in view["entities"].as_array_mut().ok_or("no entities")? {
            e["role"] = json!("seen");
        }
    }
    if turned {
        // The upper plan a quarter turn about the origin, its lines given in its own coordinates; the section looks the other way.
        v["views"][1]["placement"]["transform"]["rotation"] = json!(std::f64::consts::FRAC_PI_2);
        v["views"][2]["placement"]["flipped"] = json!(true);
    }
    Ok(opened(built(&serde_json::from_value(v)?)?))
}

fn view_named(s: &Session, name: &str) -> Result<Id, Box<dyn std::error::Error>> {
    Ok(DrawingProject::new(s.doc()?)?.views().find(|v| v.name == name).ok_or("no such view")?.id)
}

/// Whether each diamond of the upper plan is filled, and that no other marker is there.
fn diamonds(s: &Session) -> Result<Vec<bool>, Box<dyn std::error::Error>> {
    let m = compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, view_named(s, "P1")?)?;
    assert!(m.iter().all(|m| m.shape == MarkerShape::Diamond), "{m:?}");
    Ok(m.iter().map(|m| m.filled).collect())
}

/// The height plan line `i` of the upper plan is at.
fn seen_z(s: &Session, line: Id) -> Result<(f64, ProvenanceKind), Box<dyn std::error::Error>> {
    let p = DrawingProject::new(s.doc()?)?;
    let r = resolve_seen_z(&p, &p.entity(line).ok_or("no line")?, 0)?;
    Ok((r.z, r.provenance))
}

#[test]
fn a_seen_plan_line_through_a_diamond_links_at_the_risers_top() -> R {
    let mut s = stairwell(&[OPENING], &RISER_LINES, false)?;
    assert_eq!(diamonds(&s)?, [false, false]);
    let (upper, riser) = (view_named(&s, "P1")?, named(&s, "S0", 1)?.1);
    let line = Id(draw_edge(&mut s, upper, [1800.0, -400.0], [1800.0, 400.0])?.0);
    let made = links(&s)?;
    assert_eq!(made.len(), 1, "{made:?}");
    assert!(joins(&made[0], line, riser));
    assert_eq!(diamonds(&s)?, [false, true]);
    assert_eq!(seen_z(&s, line)?, (2700.0, ProvenanceKind::Authored));
    every_link_holds(&s, 1)?;
    // A cut line cannot be below the cut plane: changed to one it loses the link, and back it links.
    for (role, count) in [("cut", 0), ("seen", 1)] {
        s.execute("setrole", &json!({"handles": [hex(line)], "role": role}))?;
        every_link_holds(&s, count)?;
    }
    s.execute("setrole", &json!({"handles": [hex(line)], "role": "cut"}))?;
    move_lines(&mut s, "P1", &[1], [0.0, 50.0], false)?;
    assert!(links(&s)?.is_empty(), "a cut line through the diamond");
    assert_eq!(seen_z(&s, line)?, (3000.0, ProvenanceKind::Defaulted));
    Ok(())
}

#[test]
fn a_riser_or_an_opening_drawn_after_the_plan_line_links_it() -> R {
    const TREAD_EDGE: Pts<'_> = &[[1800.0, -400.0], [1800.0, 400.0]];
    // The riser last.
    let mut s = stairwell(&[OPENING, TREAD_EDGE], &[RISER_LINES[0]], false)?;
    let section = view_named(&s, "S0")?;
    draw_edge(&mut s, section, RISER_LINES[1][0], RISER_LINES[1][1])?;
    every_link_holds(&s, 1)?;
    assert_eq!(seen_z(&s, named(&s, "P1", 1)?.1)?, (2700.0, ProvenanceKind::Authored));
    s.undo()?;
    assert!(links(&s)?.is_empty(), "one undo step");
    // The opening last.
    let mut s = stairwell(&[TREAD_EDGE], &RISER_LINES, false)?;
    let upper = view_named(&s, "P1")?;
    s.execute("editview", &json!({"viewId": upper.0}))?;
    s.execute("pline", &json!({"points": OPENING[..4], "closed": true}))?;
    // Its own edge at x = 1500 is a `seen` line through the first riser's diamond, so that links too.
    every_link_holds(&s, 2)?;
    assert_eq!(seen_z(&s, named(&s, "P1", 0)?.1)?, (2700.0, ProvenanceKind::Authored));
    Ok(())
}

/// A counter's side meets the circle of an unlinked plan line at the floor; the link still takes the
/// counter's top, whichever is drawn last and whichever of its edges meets the circle first.
#[test]
fn a_counter_gives_its_edge_its_top_in_either_order() -> R {
    const COUNTER: [[f64; 2]; 4] = [[200.0, 3000.0], [800.0, 3000.0], [800.0, 3900.0], [200.0, 3900.0]];
    const EDGE: Pts<'_> = &[[1800.0, -400.0], [1800.0, 400.0]];
    let mut s = stairwell(&[EDGE], &[RISER_LINES[2]], false)?;
    let section = view_named(&s, "S0")?;
    s.execute("editview", &json!({"viewId": section.0}))?;
    s.execute("pline", &json!({"points": COUNTER, "closed": true}))?;
    every_link_holds(&s, 1)?;
    assert_eq!(seen_z(&s, named(&s, "P1", 0)?.1)?, (3900.0, ProvenanceKind::Authored));

    let closed: Vec<[f64; 2]> = COUNTER.iter().chain(&COUNTER[..1]).copied().collect();
    let mut s = stairwell(&[], &[&closed], false)?;
    assert_eq!(diamonds(&s)?, [false, false]);
    let upper = view_named(&s, "P1")?;
    let line = Id(draw_edge(&mut s, upper, EDGE[0], EDGE[1])?.0);
    every_link_holds(&s, 1)?;
    assert_eq!(seen_z(&s, line)?, (3900.0, ProvenanceKind::Authored));
    Ok(())
}

#[test]
fn a_riser_and_its_plan_line_move_together() -> R {
    // In the turned plan global (x, y) is local (y, -x).
    for turned in [false, true] {
        let local = |x: f64, y: f64| if turned { [y, -x] } else { [x, y] };
        let opening: Vec<[f64; 2]> = OPENING.iter().map(|p| local(p[0], p[1])).collect();
        let mut s = stairwell(&[&opening], &RISER_LINES, turned)?;
        let upper = view_named(&s, "P1")?;
        let line = Id(draw_edge(&mut s, upper, local(1800.0, -400.0), local(1800.0, 400.0))?.0);
        every_link_holds(&s, 1)?;
        let both = |s: &Session| -> Result<_, Box<dyn std::error::Error>> { Ok((vertices(s, "P1", 1)?, vertices(s, "S0", 1)?)) };
        let start = both(&s)?;
        let want = |x: f64, z: f64| (vec![local(x, -400.0), local(x, 400.0)], vec![[x - 1000.0, z - 150.0], [x - 1000.0, z]]);
        let same = |got: &(Vec<[f64; 2]>, Vec<[f64; 2]>), want: &(Vec<[f64; 2]>, Vec<[f64; 2]>)| {
            got.0.iter().chain(&got.1).zip(want.0.iter().chain(&want.1)).all(|(g, w)| close(g[0], w[0]) && close(g[1], w[1]))
        };
        assert!(same(&start, &want(1800.0, 2700.0)), "{start:?}");

        // The riser 60 along and 20 up; the plan line 60 along, at the new height.
        move_lines(&mut s, "S0", &[1], [60.0, 20.0], true)?;
        assert!(same(&both(&s)?, &want(1860.0, 2720.0)), "turned {turned}: {:?}", both(&s)?);
        every_link_holds(&s, 1)?;
        let (z, from) = seen_z(&s, line)?;
        assert!(close(z, 2720.0) && from == ProvenanceKind::Authored);
        s.undo()?;
        assert_eq!(both(&s)?, start, "one undo step");

        // The plan line 60 back along the cut.
        let delta = local(-60.0, 0.0);
        move_lines(&mut s, "P1", &[1], delta, true)?;
        assert!(same(&both(&s)?, &want(1740.0, 2700.0)), "turned {turned}: {:?}", both(&s)?);
        every_link_holds(&s, 1)?;
        s.undo()?;
        assert_eq!(both(&s)?, start, "one undo step");

        // Left behind, the link goes; so does the height.
        move_lines(&mut s, "S0", &[1], [60.0, 0.0], false)?;
        assert!(links(&s)?.is_empty());
        assert_eq!(seen_z(&s, line)?, (3000.0, ProvenanceKind::Defaulted));
    }
    Ok(())
}

// ----------------------------------- LAMB T796: the upright under the cut plane leans --

/// Just inside the 3 degrees up to which a line is an upright, and both ways.
const LEANS: [f64; 5] = [0.0, 1.5, -1.5, 2.999, -2.999];
/// The plan line through the riser's top.
const NOSING: Pts<'_> = &[[1800.0, -400.0], [1800.0, 400.0]];

/// The middle riser of [`RISER_LINES`], its top in place and its foot `lean` degrees to the left.
fn leaning(lean: f64) -> [[f64; 2]; 2] {
    [[800.0 - 150.0 * lean.to_radians().tan(), 2550.0], [800.0, 2700.0]]
}

/// [`stairwell`] with [`leaning`] and a plan line linked to its top; that line.
fn leaned_stairwell(lean: f64) -> Result<(Session, Id), Box<dyn std::error::Error>> {
    let mut s = stairwell(&[OPENING], &[&leaning(lean)], false)?;
    let upper = view_named(&s, "P1")?;
    let line = Id(draw_edge(&mut s, upper, NOSING[0], NOSING[1])?.0);
    every_link_holds(&s, 1)?;
    Ok((s, line))
}

/// ROTATE of line `i` of view `name`, its links carried.
fn rotate_line(s: &mut Session, name: &str, i: usize, base: [f64; 2], angle: f64) -> R {
    let (view, line) = named(s, name, i)?;
    s.execute("editview", &json!({"viewId": view.0}))?;
    s.set_travel(links(s)?.iter().filter(|l| on(l, line)).map(|l| l.id.0).collect());
    s.execute("rotate", &json!({"handles": [hex(line)], "base": base, "angle": angle}))?;
    Ok(())
}

/// Whether two points are the same to a hundredth of a millimetre.
fn at_point(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
}

#[test]
fn a_rotated_plan_line_keeps_its_link_to_a_leaning_uprights_top() -> R {
    for lean in LEANS {
        for angle in [5.0, 30.0] {
            for base in [[1800.0, -400.0], [1800.0, 0.0]] {
                let (mut s, line) = leaned_stairwell(lean)?;
                let state = |s: &Session| -> Result<_, Box<dyn std::error::Error>> { Ok((vertices(s, "P1", 1)?, vertices(s, "S0", 0)?, links(s)?)) };
                let start = state(&s)?;
                rotate_line(&mut s, "P1", 1, base, angle)?;
                let what = format!("lean {lean}, turned {angle} about {base:?}");
                let now = state(&s)?;
                assert_eq!(now.2.iter().map(|l| l.id).collect::<Vec<_>>(), [start.2[0].id], "{what}: the same link");
                every_link_holds(&s, 1)?;
                // The riser stands under the line's new crossing with y = 0, its lean and height kept.
                let dx = base[1] * f64::to_radians(angle).tan();
                for (was, is) in start.1.iter().zip(&now.1) {
                    assert!(at_point([was[0] + dx, was[1]], *is), "{what}: {:?}", now.1);
                }
                let (z, from) = seen_z(&s, line)?;
                assert!(close(z, 2700.0) && from == ProvenanceKind::Authored, "{what}: {z}");
                s.undo()?;
                assert_eq!(state(&s)?, start, "{what}: one undo step");
            }
        }
    }
    Ok(())
}

#[test]
fn a_leaning_upright_moved_or_rotated_carries_the_plan_line_by_its_top() -> R {
    for lean in LEANS {
        let turn = if lean > 0.0 { 1.0 } else { -1.0 };
        for rotate in [false, true] {
            let (mut s, line) = leaned_stairwell(lean)?;
            let start = (vertices(&s, "P1", 1)?, vertices(&s, "S0", 0)?, links(&s)?);
            if rotate {
                rotate_line(&mut s, "S0", 0, leaning(lean)[0], turn)?;
            } else {
                move_lines(&mut s, "S0", &[0], [60.0, 100.0], true)?;
            }
            let what = format!("lean {lean}, rotated {rotate}");
            assert_eq!(links(&s)?.iter().map(|l| l.id).collect::<Vec<_>>(), [start.2[0].id], "{what}: the same link");
            every_link_holds(&s, 1)?;
            let top = vertices(&s, "S0", 0)?[1];
            assert!(top != start.1[1]);
            for (p, y) in vertices(&s, "P1", 1)?.into_iter().zip([-400.0, 400.0]) {
                assert!(at_point(p, [1000.0 + top[0], y]), "{what}: {p:?} over {top:?}");
            }
            let (z, from) = seen_z(&s, line)?;
            assert!((z - top[1]).abs() < 0.01 && from == ProvenanceKind::Authored, "{what}: {z}");
            s.undo()?;
            assert_eq!((vertices(&s, "P1", 1)?, vertices(&s, "S0", 0)?, links(&s)?), start, "{what}: one undo step");
        }
    }
    Ok(())
}

/// The edge of the opening itself, turned with the opening: the riser is outside the outline until it follows.
#[test]
fn a_rotated_openings_edge_keeps_its_link_to_a_leaning_upright() -> R {
    let mut s = stairwell(&[OPENING], &[], false)?;
    let section = view_named(&s, "S0")?;
    let riser = leaning(2.999).map(|p| [p[0] + 100.0, p[1]]);
    draw_edge(&mut s, section, riser[0], riser[1])?;
    every_link_holds(&s, 1)?;
    rotate_line(&mut s, "P1", 0, [1900.0, -500.0], 5.0)?;
    every_link_holds(&s, 1)?;
    let top = vertices(&s, "S0", 0)?[1];
    assert!(at_point(top, [900.0 - 500.0 * 5f64.to_radians().tan(), 2700.0]), "{top:?}");
    Ok(())
}

/// The upright's rise stays its own: what is reached through the plan line shifts by the line's move only.
#[test]
fn a_raised_leaning_upright_carries_the_one_in_the_next_section_level() -> R {
    let riser = leaning(2.999);
    let cut = |y: f64| [[1000.0, y], [4000.0, y]];
    let (a, b) = (cut(0.0), cut(200.0));
    let mut s = stairwell_cut(&[OPENING], &[(a[0], a[1], &[&riser]), (b[0], b[1], &[&riser])], false)?;
    let upper = view_named(&s, "P1")?;
    draw_edge(&mut s, upper, NOSING[0], NOSING[1])?;
    every_link_holds(&s, 2)?;
    move_lines(&mut s, "S0", &[0], [60.0, 100.0], true)?;
    every_link_holds(&s, 2)?;
    assert!(at_point(vertices(&s, "P1", 1)?[0], [1860.0, -400.0]));
    for (was, is) in riser.iter().zip(vertices(&s, "S1", 0)?) {
        assert!(at_point([was[0] + 60.0, was[1]], is), "{is:?}");
    }
    Ok(())
}

/// Turned clear of the cut, the line no longer meets the riser anywhere: the link goes and the riser stays.
#[test]
fn a_plan_line_turned_off_the_cut_drops_its_link_to_a_leaning_upright() -> R {
    let (mut s, line) = leaned_stairwell(2.999)?;
    let riser = vertices(&s, "S0", 0)?;
    rotate_line(&mut s, "P1", 1, [1800.0, -400.0], 80.0)?;
    assert!(links(&s)?.is_empty());
    assert_eq!(vertices(&s, "S0", 0)?, riser);
    assert_eq!(seen_z(&s, line)?, (3000.0, ProvenanceKind::Defaulted));
    Ok(())
}
