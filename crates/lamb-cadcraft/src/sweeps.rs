//! The after-command AI-line and solid-cut sweeps — the fork's port of the TS engine's
//! `applyDocumentEffects` (`packages/command-engine/src/engine.ts`), run in the command's own undo
//! step:
//! 0. every view-block entity new after the command whose `proposal_id` an entity before it
//!    already held (a COPY) has its `ai_origin` cleared — the copy is plain user geometry;
//!    0a. every unaccepted AI line that is an end of an explicit link new after the command is
//!    accepted: linking a proposal is taking it, and an unaccepted solid cut would otherwise be
//!    re-synthesised around the new link and removed, link and all (LAMB T597);
//!    0b. every unaccepted AI polyline that an entity new after the command (not an AI line) is
//!    drawn over (a segment collinear with one of the AI line's, within the coincidence tolerance
//!    of it, overlapping it by more than the grouping tolerance) is erased whole, and its slot
//!    suppressed as step 1 does, so it is not re-proposed (T597);
//! 1. every AI line (accepted or not) in a view block of the drawing `before` the command that is
//!    gone after it (ERASE), its slot held by nothing left, has its `proposal_id` appended to
//!    `suppressed_proposals` (unless already there), so the sweep that follows doesn't re-propose
//!    it — a slot filled once stays filled (T513);
//! 2. lamb-core's `reconcile_ai_lines` proposes, moves and removes AI lines — proposing only in the
//!    views the command made and asked to have filled ([`infer_into`], LAMB T611); a view the drawing
//!    already had never gains a line here;
//! 3. lamb-core's `reconcile_solid_cut_lines_once` materialises derived solid cuts, in those
//!    same new views only and never on a slot already filled (T513);
//!    3a. lamb-core's `reconcile_seen_lines` does the same for the solid edges those views look at
//!    (LAMB T778);
//! 4. ghost upkeep: every unaccepted AI line draws at [`AI_GHOST`] transparency, and an accepted
//!    one still at it goes back to `ByLayer` (T597; ACCEPT writes the origin directly).
//!
//! The sweeps write through [`DrawingProjectMut`]; minted ids are handles taken from the
//! drawing's handle seed, which is bumped past the last one afterwards. The sweeps'
//! `ReconcileResult` is not kept: undo restores the drawing snapshot.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::Arc;

use cadcraft_doc::{Drawing, Handle, Transparency};
use cadcraft_engine::{Result as EngineResult, Session};
use lamb_core::derivation::proposals::{ReconcileResult, reconcile_ai_lines};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::derivation::seen_lines::reconcile_seen_lines;
use lamb_core::derivation::solid_cut_lines::reconcile_solid_cut_lines_once;
use lamb_core::derivation::write::ProjectWrite;
use lamb_core::geometry::polyline::{ResolvedSegment, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{AiOrigin, Id, LinkOrigin};

use crate::commands::{bad, id_value};
use crate::project::DrawingProject;
use crate::project_mut::{AI_GHOST, DrawingProjectMut};
use crate::schema::SchemaError;

thread_local! {
    /// The views made since the last sweep that are to be filled from the 3D.
    static INFER_INTO: RefCell<Vec<Id>> = const { RefCell::new(Vec::new()) };
}

/// Whether a view-creating command called with `p` infers the new view's lines from the 3D: its
/// `inferLines`, for this call only, else the user's setting ([`crate::prefs::infer_lines`]).
pub(crate) fn infer_param(cmd: &str, p: &serde_json::Value) -> EngineResult<bool> {
    match p.get("inferLines").filter(|v| !v.is_null()) {
        None => Ok(crate::prefs::infer_lines()),
        Some(v) => v.as_bool().ok_or_else(|| bad(cmd, "`inferLines` must be true or false")),
    }
}

/// Asks the next sweep to fill the view a creating command returned in `viewId`. The sweep takes
/// the request whether or not it can meet it.
pub(crate) fn infer_into(created: &serde_json::Value) {
    if let Some(id) = created.get("viewId").and_then(id_value) {
        INFER_INTO.with(|v| v.borrow_mut().push(id));
    }
}

/// What [`run_sweeps`] did.
#[derive(Debug, Default)]
pub struct Swept {
    pub changed: bool,
    /// How many lines each view got that was asked to be filled, views with none left out.
    pub inferred: Vec<(Id, usize)>,
    /// A view that was asked to be filled has too much in view to infer its seen lines.
    pub too_much: bool,
}

/// (entity id, proposal id) of every AI line in a view block — every one when `accepted_too`,
/// else only the unaccepted (TS `listUnacceptedAiEntityIds`).
fn ai_lines(p: &DrawingProject<'_>, accepted_too: bool) -> Vec<(Id, String)> {
    let mut out = Vec::new();
    for v in p.views() {
        for e in p.entities(v.id) {
            if let Some(o) = e.ai_origin
                && (accepted_too || !o.accepted)
            {
                out.push((e.id, o.proposal_id.clone()));
            }
        }
    }
    out
}

/// Every view-block entity new in `a` whose `proposal_id` is also held by an entity that exists in
/// `b` — a COPY of an AI line, which carried its origin along (T513). The copy is the user's line.
fn copied_ai_lines(b: &DrawingProject<'_>, a: &DrawingProject<'_>) -> Vec<Id> {
    let mut held: HashSet<String> = HashSet::new();
    for v in b.views() {
        for e in b.entities(v.id) {
            if let Some(o) = e.ai_origin {
                held.insert(o.proposal_id.clone());
            }
        }
    }
    let mut out = Vec::new();
    for v in a.views() {
        for e in a.entities(v.id) {
            if let Some(o) = e.ai_origin
                && held.contains(&o.proposal_id)
                && b.entity(e.id).is_none()
            {
                out.push(e.id);
            }
        }
    }
    out
}

/// Every unaccepted AI line in `a` that is an end of an explicit link `b` did not have, with its
/// origin accepted.
fn newly_linked_proposals(b: &DrawingProject<'_>, a: &DrawingProject<'_>) -> Vec<(Id, AiOrigin)> {
    let old: HashSet<Id> = b.links().map(|l| l.id).collect();
    let mut out: Vec<(Id, AiOrigin)> = Vec::new();
    for l in a.links().filter(|l| l.origin == LinkOrigin::Explicit && !old.contains(&l.id)) {
        for end in [l.a.entity_id, l.b.entity_id] {
            if let Some(o) = a.entity(end).and_then(|e| e.ai_origin.filter(|o| !o.accepted).cloned())
                && !out.iter().any(|x| x.0 == end)
            {
                out.push((end, AiOrigin { accepted: true, ..o }));
            }
        }
    }
    out
}

/// Whether straight segments `n` (a new line's) and `ai` lie on one another: collinear within
/// `TOLERANCE.angle_deg`, both ends of `n` within `TOLERANCE.coincidence_mm` of `ai`'s line, and
/// their overlap along it longer than `TOLERANCE.grouping_mm`.
fn drawn_over(n: &ResolvedSegment, ai: &ResolvedSegment) -> bool {
    if n.bulge != 0.0 || ai.bulge != 0.0 {
        return false;
    }
    let (dx, dy) = (ai.to.x - ai.from.x, ai.to.y - ai.from.y);
    let len = dx.hypot(dy);
    let (ex, ey) = (n.to.x - n.from.x, n.to.y - n.from.y);
    let nlen = ex.hypot(ey);
    if len <= TOLERANCE.grouping_mm || nlen <= TOLERANCE.grouping_mm {
        return false;
    }
    if ((dx * ey - dy * ex) / (len * nlen)).abs() > TOLERANCE.angle_deg.to_radians().sin() {
        return false;
    }
    let (ux, uy) = (dx / len, dy / len);
    let off = |x: f64, y: f64| ((x - ai.from.x) * uy - (y - ai.from.y) * ux).abs();
    if off(n.from.x, n.from.y) > TOLERANCE.coincidence_mm || off(n.to.x, n.to.y) > TOLERANCE.coincidence_mm {
        return false;
    }
    let along = |x: f64, y: f64| (x - ai.from.x) * ux + (y - ai.from.y) * uy;
    let (t1, t2) = (along(n.from.x, n.from.y), along(n.to.x, n.to.y));
    t1.max(t2).min(len) - t1.min(t2).max(0.0) > TOLERANCE.grouping_mm
}

/// (entity, proposal id) of every unaccepted AI polyline in `a` that an entity new in `a` (not
/// itself an AI line) in the same view is drawn over.
fn drawn_over_proposals(b: &DrawingProject<'_>, a: &DrawingProject<'_>) -> Vec<(Id, String)> {
    let mut out = Vec::new();
    for v in a.views() {
        let new: Vec<ResolvedSegment> = a
            .entities(v.id)
            .filter(|e| e.ai_origin.is_none() && b.entity(e.id).is_none())
            .filter_map(|e| e.polyline.map(|p| resolved_segments(&p)))
            .flatten()
            .collect();
        if new.is_empty() {
            continue;
        }
        for e in a.entities(v.id) {
            let Some(o) = e.ai_origin.filter(|o| !o.accepted) else { continue };
            let Some(poly) = e.polyline else { continue };
            if resolved_segments(&poly).iter().any(|g| new.iter().any(|n| drawn_over(n, g))) {
                out.push((e.id, o.proposal_id.clone()));
            }
        }
    }
    out
}

/// Step 4: every unaccepted AI line at [`AI_GHOST`], every accepted one off it. Returns whether
/// anything was written.
fn ghost_upkeep(m: &mut DrawingProjectMut<'_>) -> bool {
    let want: Vec<(Handle, Transparency)> = {
        let views: Vec<Id> = m.views().map(|v| v.id).collect();
        let lines: Vec<(Handle, bool)> = views
            .into_iter()
            .flat_map(|v| m.entities(v).filter_map(|e| e.ai_origin.map(|o| (Handle(e.id.0), o.accepted))).collect::<Vec<_>>())
            .collect();
        lines
            .into_iter()
            .filter_map(|(h, accepted)| match (accepted, m.transparency(h)?) {
                (false, Transparency::ByLayer) => Some((h, AI_GHOST)),
                (true, t) if t == AI_GHOST => Some((h, Transparency::ByLayer)),
                _ => None,
            })
            .collect()
    };
    for &(h, t) in &want {
        m.set_transparency(h, t);
    }
    !want.is_empty()
}

fn sweep_error(message: String) -> SchemaError {
    SchemaError::Malformed { what: "AI / solid-cut sweep".into(), message }
}

/// Runs the four steps on `after`, given the drawing `before` the command ran. Lines are created
/// only in the views of `infer_into` that `before` did not have. On `Err`, `after` may be partly
/// written and must be discarded.
pub fn run_sweeps(before: &Drawing, after: &mut Drawing, now: &str, infer_into: &[Id]) -> Result<Swept, SchemaError> {
    let (mut erased, copies, linked, over, create_in) = {
        let b = DrawingProject::new(before)?;
        let a = DrawingProject::new(after)?;
        let held_after = ai_lines(&a, true).into_iter().map(|(_, key)| key).collect::<HashSet<_>>();
        let erased: Vec<String> =
            ai_lines(&b, true).into_iter().filter(|(id, key)| a.entity(*id).is_none() && !held_after.contains(key)).map(|(_, key)| key).collect();
        let create_in: HashSet<Id> = infer_into.iter().copied().filter(|&v| b.view(v).is_none()).collect();
        (erased, copied_ai_lines(&b, &a), newly_linked_proposals(&b, &a), drawn_over_proposals(&b, &a), create_in)
    };
    let seed = after.handseed;
    let next = Cell::new(seed);
    let mut mint = || {
        let id = next.get();
        next.set(id.saturating_add(1));
        Id(id)
    };
    let swept = {
        let mut m = DrawingProjectMut::new(after)?;
        let mut suppressed = !copies.is_empty() || !linked.is_empty() || !over.is_empty();
        for id in copies {
            m.set_ai_origin(id, None);
        }
        for (id, origin) in linked {
            m.set_ai_origin(id, Some(origin));
        }
        if !over.is_empty() {
            let ids: HashSet<Id> = over.iter().map(|x| x.0).collect();
            m.take_links(&mut |l| ids.contains(&l.a.entity_id) || ids.contains(&l.b.entity_id));
            m.remove_entities(&ids);
            erased.extend(over.into_iter().map(|x| x.1));
        }
        let doc = m.document_mut();
        for key in erased {
            if !doc.suppressed_proposals.contains(&key) {
                doc.suppressed_proposals.push(key);
                suppressed = true;
            }
        }
        let ai = reconcile_ai_lines(&mut m, now, Some(&create_in), &mut mint).map_err(sweep_error)?;
        let cuts = reconcile_solid_cut_lines_once(&mut m, Some(&create_in), &mut mint).map_err(sweep_error)?;
        let seen = reconcile_seen_lines(&mut m, &create_in, &mut mint).map_err(sweep_error)?;
        let ghosts = ghost_upkeep(&mut m);
        let changed = suppressed || ghosts || [&ai, &cuts, &seen.result].iter().any(|r| !is_empty(r));
        if changed {
            m.finish()?;
        }
        let created = || [&ai, &cuts, &seen.result].into_iter().flat_map(|r| &r.created_entities);
        let made = |v: Id| created().filter(|c| c.view_id == v).count();
        let inferred = create_in.iter().map(|&v| (v, made(v))).filter(|x| x.1 > 0).collect();
        Swept { changed, inferred, too_much: !seen.too_much.is_empty() }
    };
    if next.get() > seed {
        after.bump_handseed(Handle(next.get() - 1));
    }
    Ok(swept)
}

fn is_empty(r: &ReconcileResult) -> bool {
    r.created_entities.is_empty()
        && r.removed_entities.is_empty()
        && r.updated_entities.is_empty()
        && r.created_links.is_empty()
        && r.removed_links.is_empty()
        && r.accepted_by_divergence.is_empty()
        && r.pruned_suppressions.is_empty()
}

/// The after-command observer: runs [`run_sweeps`] on a copy of the current drawing and writes it
/// back only when something changed. A failure is echoed and the drawing is left as it was. Lines
/// inferred into a new view are told of on the echo that said it was created.
pub fn sweep_observer(s: &mut Session, before: &Arc<Drawing>) {
    let infer_into = INFER_INTO.with(RefCell::take);
    let Ok(current) = s.doc() else { return };
    let mut after = current.clone();
    match run_sweeps(before, &mut after, &crate::maintain::now(), &infer_into) {
        Ok(swept) => {
            if swept.changed
                && let Ok(d) = s.doc_mut()
            {
                *d = after;
            }
            for (view, n) in swept.inferred {
                echo_inferred(s, view, n);
            }
            if swept.too_much {
                s.echo("Too much in view to infer seen lines; none added.".to_owned());
            }
        }
        Err(e) => s.echo(format!("LAMB sweeps: {e}")),
    }
}

/// Ends the `... created (view 12).` echo of `view` with the lines it was given. A call that
/// echoed nothing (JSON) stays silent.
fn echo_inferred(s: &mut Session, view: Id, n: usize) {
    let created = format!(" created (view {}).", view.0);
    if let Some(line) = s.log.iter_mut().rev().find(|l| l.ends_with(&created)) {
        line.pop();
        line.push_str(&format!("; {n} line{} inferred from 3D, ghosted: ACCEPT keeps them.", if n == 1 { "" } else { "s" }));
    }
}

#[cfg(test)]
mod infer_tests {
    //! LAMB T611: a new view starts with the lines the 3D implies; no other view gains one. Every
    //! test keeps its preferences in a folder of its own.
    use super::*;
    use cadcraft_engine::Input;
    use cadcraft_geom::Vec2;
    use lamb_core::geometry::Polyline2;
    use serde_json::{Value, json};

    type R = Result<(), Box<dyn std::error::Error>>;
    type Res<T> = Result<T, Box<dyn std::error::Error>>;

    fn id_of(r: &Value) -> Res<u64> {
        Ok(r["viewId"].as_u64().ok_or("no viewId")?)
    }

    /// A 4000 x 200 WALL-EXT wall in a plan at 0, edited, and with `upper` a plan at 2600.
    fn walls(upper: bool) -> Res<(Session, u64)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        crate::maintain::install(&mut s);
        s.new_drawing(true);
        let plan = id_of(&s.execute("lambproject", &json!({}))?)?;
        if upper {
            s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan, "floorToFloorMm": 2600 }))?;
            s.execute("editview", &json!({ "viewId": plan }))?;
        }
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 200], [0, 200]], "closed": true }))?;
        Ok((s, plan))
    }

    /// A section across the wall at `x`; the edit space is left alone.
    fn section(s: &mut Session, plan: u64, x: f64, infer: Option<bool>) -> Res<u64> {
        let p = json!({ "name": format!("S{x}"), "hostViewId": plan, "cutFrom": {"x": x, "y": -1000}, "cutTo": {"x": x, "y": 1000}, "inferLines": infer });
        id_of(&s.execute("newsectionline", &p)?)
    }

    /// Every unaccepted AI line in `view`: its handle, its x range and its y range.
    fn pending(s: &Session, view: u64) -> Res<Vec<(Id, [f64; 4])>> {
        let bounds = |p: &Polyline2| {
            let pts = || std::iter::once(p.start).chain(p.segments.iter().map(|g| g.to));
            let of = |f: fn(f64, f64) -> f64, xs: Vec<f64>| xs.into_iter().reduce(f).unwrap_or(f64::NAN).round();
            let (xs, ys): (Vec<f64>, Vec<f64>) = pts().map(|q| (q.x, q.y)).unzip();
            [of(f64::min, xs.clone()), of(f64::max, xs), of(f64::min, ys.clone()), of(f64::max, ys)]
        };
        let p = DrawingProject::new(s.doc()?)?;
        let lines = p.entities(Id(view)).filter(|e| e.ai_origin.is_some_and(|o| !o.accepted));
        Ok(lines.filter_map(|e| e.polyline.as_deref().map(|q| (e.id, bounds(q)))).collect())
    }

    /// [`walls`] with two storeys, and a first section at x = 1000 drawn 0 to 2400 on the wall's
    /// two faces, each linked to its plan line.
    fn drawn_section() -> Res<(Session, u64, u64)> {
        let (mut s, plan) = walls(true)?;
        let wall = DrawingProject::new(s.doc()?)?.entities(Id(plan)).next().ok_or("no wall")?.id;
        let first = section(&mut s, plan, 1000.0, Some(false))?;
        assert!(pending(&s, first)?.is_empty(), "asked not to");
        s.execute("editview", &json!({ "viewId": first }))?;
        for (u, segment) in [(1000, 0), (1200, 2)] {
            s.execute("line", &json!({ "points": [[u, 0], [u, 2400]] }))?;
            let face = DrawingProject::new(s.doc()?)?.entities(Id(first)).map(|e| e.id).max_by_key(|i| i.0).ok_or("no face")?;
            let linked = crate::schema::read_document(s.doc()?)?.links.iter().any(|l| [l.a.entity_id, l.b.entity_id].contains(&face));
            if !linked {
                let t = if segment == 0 { 0.25 } else { 0.75 };
                let ends = json!({ "a": { "entityId": face.0, "segmentIndex": 0, "segmentParam": 0.5 },
                                   "b": { "entityId": wall.0, "segmentIndex": segment, "segmentParam": t } });
                s.execute("link", &ends)?;
            }
        }
        assert!(pending(&s, first)?.is_empty(), "{:?}", pending(&s, first)?);
        s.execute("editview", &json!({ "viewId": plan }))?;
        Ok((s, plan, first))
    }

    #[test]
    fn a_second_section_gets_the_walls_at_their_drawn_height_and_no_view_gains_more() -> R {
        let dir = crate::testdir::TempDir::new("infer")?;
        crate::prefs::testing::use_dir(Some(&dir));
        let (mut s, plan, first) = drawn_section()?;
        let views = DrawingProject::new(s.doc()?)?.views().count();
        let second = section(&mut s, plan, 3000.0, None)?;
        let lines = pending(&s, second)?;
        assert_eq!(lines.iter().map(|l| l.1).collect::<Vec<_>>(), [[1000.0, 1200.0, 0.0, 2400.0]], "at the drawn height, not the storey's");
        let ghost = lines.first().ok_or("no line")?.0;
        assert_eq!(s.doc()?.entity(Handle(ghost.0)).ok_or("gone")?.common.transparency, AI_GHOST);

        // A wall drawn later adds nothing to either section, nor to a plan.
        s.execute("pline", &json!({ "vertices": [[0, 500], [4000, 500], [4000, 700], [0, 700]], "closed": true }))?;
        assert_eq!((pending(&s, first)?.len(), pending(&s, plan)?.len()), (0, 0));
        assert_eq!(pending(&s, second)?, lines);
        s.undo()?;

        // The wall moved: the ghost follows it.
        let wall = DrawingProject::new(s.doc()?)?.entities(Id(plan)).next().ok_or("no wall")?.id;
        s.execute("move", &json!({ "handles": [Handle(wall.0).hex()], "delta": [0, 100] }))?;
        let moved = pending(&s, second)?;
        assert_eq!(moved.iter().map(|l| (l.0, [l.1[0], l.1[1]])).collect::<Vec<_>>(), [(ghost, [1100.0, 1300.0])]);
        s.undo()?;

        // Erased, it stays gone; one undo of the command takes the view and its ghosts.
        s.execute("erase", &json!({ "handles": [Handle(ghost.0).hex()] }))?;
        s.execute("move", &json!({ "handles": [Handle(wall.0).hex()], "delta": [100, 0] }))?;
        assert!(pending(&s, second)?.is_empty());
        for _ in 0..3 {
            s.undo()?;
        }
        assert_eq!(DrawingProject::new(s.doc()?)?.views().count(), views);
        assert!(s.doc()?.entity(Handle(ghost.0)).is_none());
        Ok(())
    }

    #[test]
    fn infer_off_leaves_new_views_empty_in_every_session_until_turned_on() -> R {
        let dir = crate::testdir::TempDir::new("infer-off")?;
        crate::prefs::testing::use_dir(Some(&dir));
        let (mut s, plan, first) = drawn_section()?;
        s.execute("editview", &json!({ "viewId": plan }))?;
        s.start("newsectionline")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Specify first point of cut line or [Infer]:"));
        s.input(Input::Keyword("Infer".into()))?;
        assert_eq!(s.log.last().map(String::as_str), Some("Infer lines from 3D: off"));
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Specify first point of cut line"), "asks again");
        s.input(Input::Point(Vec2::new(3000.0, -1000.0)))?;
        s.input(Input::Point(Vec2::new(3000.0, 1000.0)))?;
        s.input(Input::Text("Off".into()))?;
        let off = DrawingProject::new(s.doc()?)?.views().map(|v| v.id.0).max().ok_or("no view")?;
        assert!(off != first && pending(&s, off)?.is_empty());
        assert!(s.log.iter().any(|l| l.ends_with(&format!("created (view {off})."))), "{:?}", s.log);

        // The setting outlives the session; one call can still ask for the lines.
        let (mut s, plan, first) = drawn_section()?;
        let empty = section(&mut s, plan, 2000.0, None)?;
        assert!(pending(&s, empty)?.is_empty());
        let asked = section(&mut s, plan, 2500.0, Some(true))?;
        assert_eq!(pending(&s, asked)?.len(), 1);
        assert!(!crate::prefs::infer_lines(), "which leaves the setting off");
        assert!(pending(&s, empty)?.is_empty(), "and the other views alone");
        let e = s.execute("newoffsetsection", &json!({ "fromViewId": first, "offsetMm": 700, "inferLines": 1 }));
        assert!(e.is_err_and(|e| e.to_string().contains("`inferLines` must be true or false")));

        // On again, at the one-click prompt of a section; the echo counts what was drawn.
        s.execute("editview", &json!({ "viewId": first }))?;
        s.start("newoffsetsection")?;
        s.input(Input::Text("700".into()))?;
        s.execute("editview", &json!({ "viewId": first }))?;
        s.start("newsectionline")?;
        s.input(Input::Text("i".into()))?;
        assert_eq!(s.log.last().map(String::as_str), Some("Infer lines from 3D: on"));
        s.input(Input::Cancel)?;
        s.start("newoffsetsection")?;
        s.input(Input::Text("-800".into()))?;
        let last = DrawingProject::new(s.doc()?)?.views().map(|v| v.id.0).max().ok_or("no view")?;
        assert_eq!(pending(&s, last)?.len(), 1, "the offset views follow the setting");
        let echo = format!(" created (view {last}); 1 line inferred from 3D, ghosted: ACCEPT keeps them.");
        assert!(s.log.iter().any(|l| l.ends_with(&echo)), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn a_wall_of_unknown_height_infers_nothing_and_a_placed_view_is_not_new() -> R {
        let dir = crate::testdir::TempDir::new("infer-none")?;
        crate::prefs::testing::use_dir(Some(&dir));
        let (mut s, plan) = walls(false)?;
        let only = section(&mut s, plan, 1000.0, None)?;
        assert!(pending(&s, only)?.is_empty(), "one plan, nothing drawn in section");

        let (mut s, plan) = walls(true)?;
        let sec = section(&mut s, plan, 1000.0, Some(false))?;
        s.execute("unplaceview", &json!({ "viewId": sec }))?;
        let cut = json!({ "start": {"x": 1000, "y": -1000}, "segments": [{ "to": {"x": 1000, "y": 1000} }] });
        let t = json!({ "originX": 0, "originY": 0, "rotation": 0 });
        s.execute("placeview", &json!({ "viewId": sec, "kind": "vertical", "hostViewId": plan, "cutLine": cut, "transform": t }))?;
        assert!(pending(&s, sec)?.is_empty(), "placing a view the drawing had infers nothing");
        Ok(())
    }
}
