//! RESOLVE — LAMB ▸ Walls & Framing ▸ Review Issues — (LAMB T351, TS `resolveCommand.ts`, T158): step through
//! conflicting data in the drawing, then the gaps in its drawing set. Reported: lamb-core's
//! [`find_issues`] conflicts and stale links, each plan polyline whose linked lines disagree on its
//! height ([`polyline_height_conflict`], which takes a sloped line as a plane), each pair of
//! same-layer lines two crossing sections draw at different heights where they cross
//! ([`crossing_conflicts`], LAMB T772; a line the other section does not show is no conflict), each marker with more
//! than one same-layer line through it ([`crowded_marker_issues`], LAMB T650), each view the 3D does
//! not reproduce when sliced there ([`view_mismatch_issues`], LAMB T751), then the assembly
//! plans' own gaps ([`wall_issues`], LAMB T393: width conflicts and junctions with no corner
//! detail, then runs with no detail (LAMB T471), for plans that have an assembly block). Not
//! reported: a segment with no height of its own, whether defaulted or between two crossings: one
//! vertical reference sets a whole polyline's height, and none is a working default rather than a
//! conflict. Each step edits the issue's view, centres the camera on its location (block coordinates
//! are the view's local coordinates, so no transform), names it on the command line and haloes its
//! entities ([`crate::overlays::halo`]). The list is snapshotted when the command starts and never
//! re-derived mid-command; `Next`/`Previous` (or a typed `>`/`<`) step, clamped at both ends;
//! Enter or Esc ends it. The halo goes when the machine is dropped — however the command ends.
//!
//! The JSON form `resolve {}` returns `{issues:[{id, kind, viewId, location:{x,y}, entityIds,
//! note}]}` and changes nothing.

use cadcraft_doc::{Handle, Space};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step, View};
use cadcraft_geom::Vec2;
use lamb_core::derivation::consistency::view_mismatches;
use lamb_core::derivation::issues::{Issue, IssueKind, find_issues};
use lamb_core::derivation::markers::{Marker, compute_crossing_markers_for_vertical_view};
use lamb_core::derivation::projection::vertical_local_to_uz;
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::derivation::resolve::polyline_height_conflict;
use lamb_core::derivation::synthesis::synthesize;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{Id, LineRole};
use serde_json::{Value, json};

use crate::assembly::wall_issues;
use crate::commands::{enter_space, other};
use crate::linkcmds::crowded_marker_issues;
use crate::maintain::is_proposal;
use crate::overlays::halo::set_attention;
use crate::project::DrawingProject;
use crate::schema::view_block_name;

fn issues(s: &Session) -> Result<Vec<Issue>> {
    let d = s.doc()?;
    let dp = DrawingProject::new(d).map_err(other)?;
    let mut list = find_issues(&dp).map_err(other)?;
    list.retain(|i| !matches!(i.kind, IssueKind::DefaultedExtent | IssueKind::AmbiguousExtent));
    let conflicts = polyline_conflicts(&dp, &list)?;
    list.extend(conflicts);
    let crossings = crossing_conflicts(&dp, &list)?;
    list.extend(crossings);
    list.extend(crowded_marker_issues(d).map_err(other)?);
    list.extend(view_mismatch_issues(&dp)?);
    list.sort_by_key(|i| i.priority);
    list.extend(wall_issues(d).map_err(other)?);
    Ok(list)
}

/// How many entries RESOLVE lists.
pub(crate) fn issue_count(s: &Session) -> Result<usize> {
    Ok(issues(s)?.len())
}

/// One issue per place a view and the 3D sliced at its cut plane disagree.
fn view_mismatch_issues(dp: &DrawingProject<'_>) -> Result<Vec<Issue>> {
    let synthesis = synthesize(dp).map_err(other)?;
    let kind = IssueKind::ViewMismatch;
    Ok(view_mismatches(dp, &synthesis)
        .map_err(other)?
        .into_iter()
        .map(|m| {
            let ids: Vec<String> = m.entity_ids.iter().map(ToString::to_string).collect();
            let (side, note) = if m.missing {
                ("missing", "The 3D does not reproduce this outline.")
            } else {
                ("extra", "The 3D shows an edge here that this view does not draw.")
            };
            Issue {
                id: format!("view_mismatch:{}:{side}:{}", m.view_id, ids.join(",")),
                kind,
                view_id: m.view_id,
                location: m.location,
                entity_ids: m.entity_ids,
                priority: kind.priority(),
                note: note.to_owned(),
            }
        })
        .collect())
}

/// One issue per plan polyline whose linked lines disagree on its height, leaving out a polyline
/// `listed` already holds a same-point conflict for and the lines of a ceiling plan.
fn polyline_conflicts(dp: &DrawingProject<'_>, listed: &[Issue]) -> Result<Vec<Issue>> {
    let mut found = Vec::new();
    for view in dp.views().filter(|v| v.kind == ViewKind::Plan && v.placement.is_some() && !v.ceiling) {
        for entity in dp.entities(view.id).filter(|e| dp.role_of(e) == LineRole::Cut) {
            let same_point = format!("conflicted_extent:{}:", entity.id);
            if listed.iter().any(|i| i.id.starts_with(&same_point)) {
                continue;
            }
            let Some((location, note)) = polyline_height_conflict(dp, &entity).map_err(other)? else { continue };
            let kind = IssueKind::ConflictedExtent;
            found.push(Issue {
                id: format!("conflicted_extent:polyline:{}", entity.id),
                kind,
                view_id: view.id,
                location,
                entity_ids: vec![entity.id],
                priority: kind.priority(),
                note,
            });
        }
    }
    Ok(found)
}

/// The one line on `layer` among `markers`, the marks a view makes where it is crossed, and its
/// height, the markers being in `view`. `None` with no line or several; a corner on the crossing is
/// one line, and an unaccepted AI line is none.
fn sole_line(dp: &DrawingProject<'_>, view: &ViewRef<'_>, markers: &[&Marker], layer: &str) -> Option<(Id, f64)> {
    let mut found: Option<(Id, f64)> = None;
    for m in markers {
        if dp.entity(m.source_entity_id).is_none_or(|e| e.layer_id != layer || is_proposal(&e)) {
            continue;
        }
        let z = vertical_local_to_uz(view, m.position).z;
        match found {
            Some((id, at)) if id != m.source_entity_id || (at - z).abs() > TOLERANCE.coincidence_mm => return None,
            _ => found = Some((m.source_entity_id, z)),
        }
    }
    found
}

/// One issue per pair of crossing vertical views and layer where each view has exactly one line at
/// the crossing, the two are not linked and their heights differ. With several on either side,
/// nothing says which belongs to which. Left out: a pair `listed` already holds a conflict for,
/// itself or through the plan line both are linked to.
fn crossing_conflicts(dp: &DrawingProject<'_>, listed: &[Issue]) -> Result<Vec<Issue>> {
    let mut marked = Vec::new();
    for view in dp.views().filter(|v| v.kind == ViewKind::Vertical) {
        let markers = compute_crossing_markers_for_vertical_view(dp, &view).map_err(other)?;
        if !markers.is_empty() {
            marked.push((view, markers));
        }
    }
    let linked = |a: Id, b: Id| dp.links_touching(a).iter().any(|l| l.a.entity_id == b || l.b.entity_id == b);
    let known = |a: Id, b: Id| {
        listed.iter().filter(|i| i.kind == IssueKind::ConflictedExtent || i.kind == IssueKind::ConflictedSeenZ).any(|i| {
            let at = |line: Id| i.entity_ids.contains(&line);
            (at(a) && at(b)) || i.entity_ids.iter().any(|&plan| linked(a, plan) && linked(b, plan))
        })
    };
    let height = |z: f64| (z * 10.0).round() / 10.0 + 0.0;
    let mut found = Vec::new();
    for (i, (view, theirs)) in marked.iter().enumerate() {
        for (crossing, ours) in marked.iter().skip(i + 1) {
            // A view's markers are the other view's lines.
            let theirs: Vec<&Marker> = theirs.iter().filter(|m| m.source_view_id == crossing.id).collect();
            let ours: Vec<&Marker> = ours.iter().filter(|m| m.source_view_id == view.id).collect();
            let mut layers: Vec<String> = theirs.iter().filter_map(|m| dp.entity(m.source_entity_id).map(|e| e.layer_id.to_owned())).collect();
            layers.sort();
            layers.dedup();
            for layer in layers {
                let (Some((a, za)), Some((b, zb))) = (sole_line(dp, crossing, &ours, &layer), sole_line(dp, view, &theirs, &layer)) else {
                    continue;
                };
                if (za - zb).abs() <= TOLERANCE.height_agreement_mm || linked(a, b) || known(a, b) {
                    continue;
                }
                let Some(location) = theirs.iter().find(|m| m.source_entity_id == b).map(|m| m.position) else { continue };
                let name = dp.layers().iter().find(|l| l.id == layer).map_or(layer.as_str(), |l| l.name.as_str());
                let kind = IssueKind::ConflictedExtent;
                found.push(Issue {
                    id: format!("conflicted_extent:crossing:{a}:{b}"),
                    kind,
                    view_id: view.id,
                    location,
                    entity_ids: vec![a, b],
                    priority: kind.priority(),
                    note: format!("{name}: {} in {}, {} in {}.", height(za), view.name, height(zb), crossing.name),
                });
            }
        }
    }
    Ok(found)
}

/// RESOLVE `{}`: the project's conflicts and stale links by priority, then [`wall_issues`].
pub(crate) fn resolve(s: &mut Session, _p: &Value) -> Result<Value> {
    let list: Vec<Value> = issues(s)?
        .iter()
        .map(|i| {
            json!({
                "id": i.id,
                "kind": i.kind,
                "viewId": i.view_id.0,
                "location": { "x": i.location.x, "y": i.location.y },
                "entityIds": i.entity_ids.iter().map(|e| e.0).collect::<Vec<_>>(),
                "note": i.note,
            })
        })
        .collect();
    Ok(json!({ "issues": list }))
}

/// RESOLVE: `<i>/<n> — <note> [Next/Previous]:`.
struct Resolve {
    issues: Vec<Issue>,
    at: usize,
}

impl Resolve {
    fn line(&self) -> String {
        let note = self.issues.get(self.at).map_or("", |i| i.note.as_str());
        format!("{}/{} — {note}", self.at + 1, self.issues.len())
    }

    /// Show issue [`Self::at`]: its view, centred on it, haloed, named.
    fn show(&self, s: &mut Session) -> Result<()> {
        let Some(issue) = self.issues.get(self.at) else { return Ok(()) };
        let block = view_block_name(issue.view_id);
        enter_space(s, Space::Block(block.clone()))?;
        let st = s.state_mut()?;
        let v = st.view();
        st.set_view(View { center: Vec2::new(issue.location.x, issue.location.y), height: v.height, twist: v.twist });
        set_attention(Some((block, issue.entity_ids.iter().map(|id| Handle(id.0)).collect())));
        s.echo(self.line());
        Ok(())
    }

    fn step(&mut self, s: &mut Session, forward: bool) -> Result<Step> {
        let to = if forward { (self.at + 1).min(self.issues.len().saturating_sub(1)) } else { self.at.saturating_sub(1) };
        if to != self.at {
            self.at = to;
            self.show(s)?;
        }
        Ok(Step::Continue)
    }
}

impl Drop for Resolve {
    fn drop(&mut self) {
        set_attention(None);
    }
}

impl Interactive for Resolve {
    fn name(&self) -> &'static str {
        "resolve"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(self.line(), Accept::TEXT).kw(&["Next", "Previous"])
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo("Review Issues: steps through conflicts in the drawing; Next/Previous to move, Enter to finish.");
        if self.issues.is_empty() {
            s.echo("No issues found");
            return Ok(Step::Done);
        }
        self.show(s)?;
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let text = match i {
            Input::Enter => return Ok(Step::Done),
            Input::Cancel => return Ok(Step::Cancel),
            Input::Text(t) | Input::Keyword(t) => t.trim().to_ascii_lowercase(),
            _ => return Ok(Step::Continue),
        };
        match text.as_str() {
            "" => Ok(Step::Done),
            ">" | "n" | "next" => self.step(s, true),
            "<" | "p" | "previous" => self.step(s, false),
            _ => Err(other("Enter Next, Previous, > or <.")),
        }
    }
}

pub(crate) fn resolve_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(Resolve { issues: issues(s)?, at: 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlays::halo::{ATTENTION_COLOR, current_attention};
    use crate::overlays::lamb_overlay;
    use crate::schema::{read_document, write_document};
    use cadcraft_render::Options;
    use lamb_core::model::{Actor, LinkAnchor, LinkOrigin, LinkRecord};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type E = Box<dyn std::error::Error>;

    /// The entity `cmd` adds to `view`.
    fn draw(s: &mut Session, view: Id, cmd: &str, args: Value) -> std::result::Result<Id, E> {
        let block = view_block_name(view);
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        let before: Vec<Handle> = s.doc()?.block(&block).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default();
        s.execute(cmd, &args)?;
        let b = s.doc()?.block(&block).ok_or("no block")?;
        let h = b.entities.iter().map(|e| e.handle).find(|h| !before.contains(h)).ok_or("line not drawn")?;
        Ok(Id(h.0))
    }

    fn new_line(s: &mut Session, view: Id, points: Value) -> std::result::Result<Id, E> {
        draw(s, view, "line", json!({ "points": points }))
    }

    fn new_pline(s: &mut Session, view: Id, vertices: Value, closed: bool) -> std::result::Result<Id, E> {
        draw(s, view, "pline", json!({ "vertices": vertices, "closed": closed }))
    }

    /// A section of `plan` cut along `from`–`to`.
    fn new_section(s: &mut Session, plan: Id, name: &str, from: [f64; 2], to: [f64; 2]) -> std::result::Result<Id, E> {
        let r = s.execute(
            "newsectionline",
            &json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": from[0], "y": from[1]}, "cutTo": {"x": to[0], "y": to[1]} }),
        )?;
        Ok(Id(r["viewId"].as_u64().ok_or("no section")?))
    }

    /// A link written straight to the document: the LINK command only takes lines through a marker
    /// at the plan's cut elevation, and these heights are the point of the tests.
    fn link(s: &mut Session, a: (Id, usize, f64), b: (Id, f64)) -> std::result::Result<(), E> {
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        let id = Id(d.new_handle().0);
        doc.links.push(LinkRecord {
            id,
            a: LinkAnchor { entity_id: a.0, segment_index: a.1, segment_param: a.2 },
            b: LinkAnchor { entity_id: b.0, segment_index: 0, segment_param: b.1 },
            origin: LinkOrigin::Explicit,
            created_at: String::new(),
            created_by: Actor::User { user_id: "local".into() },
            stale: None,
        });
        write_document(d, &doc)?;
        Ok(())
    }

    fn new_project() -> std::result::Result<(Session, Id), E> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        Ok((s, plan))
    }

    /// A vertical section line through the crossing at u = 5000, from z = 0 to `top`.
    fn wall_line(s: &mut Session, section: Id, top: f64) -> std::result::Result<Id, E> {
        new_line(s, section, json!([[5000, 0], [5000, top]]))
    }

    /// A plan line along y, crossed at x = 3000 and x = 7000 by section lines 2700 and 3000 tall.
    fn conflicted_line(s: &mut Session, plan: Id, y: f64) -> std::result::Result<Id, E> {
        let line = new_line(s, plan, json!([[0, y], [10000, y]]))?;
        for (name, x, top) in [("a", 3000.0, 2700.0), ("b", 7000.0, 3000.0)] {
            let section = new_section(s, plan, &format!("{name}{}", plan.0), [x, y - 5000.0], [x, y + 5000.0])?;
            let upright = wall_line(s, section, top)?;
            link(s, (line, 0, x / 10000.0), (upright, 0.5))?;
        }
        Ok(line)
    }

    /// Ground Floor and an offset plan, each with one polyline whose linked lines disagree.
    fn two_plans() -> std::result::Result<(Session, Id, Id), E> {
        let (mut s, a) = new_project()?;
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": a.0, "floorToFloorMm": 3000 }))?;
        let b = Id(r["viewId"].as_u64().ok_or("no plan B")?);
        conflicted_line(&mut s, b, 0.0)?;
        conflicted_line(&mut s, a, -3000.0)?;
        Ok((s, a, b))
    }

    fn space(s: &Session) -> std::result::Result<Space, E> {
        Ok(s.state()?.space.clone())
    }

    fn at(s: &Session, issue: &Issue) -> std::result::Result<bool, E> {
        let c = s.state()?.view().center;
        Ok(space(s)? == Space::Block(view_block_name(issue.view_id)) && c.dist(Vec2::new(issue.location.x, issue.location.y)) < 1e-6)
    }

    fn attention_prims(s: &Session, issue: &Issue) -> std::result::Result<usize, E> {
        let list = lamb_overlay(s.doc()?, &Space::Block(view_block_name(issue.view_id)), &Options::default());
        Ok(list.prims.iter().filter(|p| p.color == ATTENTION_COLOR && issue.entity_ids.iter().any(|e| Handle(e.0) == p.handle)).count())
    }

    #[test]
    fn the_json_form_lists_each_polylines_conflict() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        let (mut s, a, b) = two_plans()?;
        let found = issues(&s)?;
        assert_eq!(found.len(), 2, "{found:?}");
        let views: Vec<Id> = found.iter().map(|i| i.view_id).collect();
        assert!(views.contains(&a) && views.contains(&b), "{views:?}");
        let r = s.execute("resolve", &json!({}))?;
        let got = r["issues"].as_array().ok_or("no issues")?;
        assert_eq!(got.len(), 2);
        for (g, i) in got.iter().zip(&found) {
            assert_eq!(g["id"], json!(i.id));
            assert_eq!(g["kind"], json!("conflicted_extent"));
            assert_eq!(g["viewId"], json!(i.view_id.0));
            assert_eq!(g["location"], json!({ "x": i.location.x, "y": i.location.y }));
            assert_eq!(g["entityIds"], json!(i.entity_ids.iter().map(|e| e.0).collect::<Vec<_>>()));
            assert_eq!(g["note"], json!(i.note));
        }
        Ok(())
    }

    #[test]
    fn a_conflict_in_a_ceiling_plan_is_not_listed() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        let (mut s, a, b) = two_plans()?;
        let mut left = issues(&s)?;
        assert!(left.iter().any(|i| i.view_id == b));
        left.retain(|i| i.view_id == a);
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        doc.ceiling_plans.push(crate::schema::CeilingPlanRecord { view: b, entity_id: Id(1), segment_index: 0 });
        write_document(d, &doc)?;
        assert_eq!(left.len(), 1);
        assert_eq!(issues(&s)?, left);
        Ok(())
    }

    /// LAMB T772: a slope and a level line that miss each other are one issue, and none of their own
    /// once a plan line linked to both is listed for them.
    #[test]
    fn a_crossing_pair_a_plan_line_already_lists_is_listed_once() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        let (mut s, plan) = new_project()?;
        let line = new_line(&mut s, plan, json!([[0, 0], [10000, 10000]]))?;
        let a = new_section(&mut s, plan, "a", [0.0, 3000.0], [10000.0, 3000.0])?;
        let b = new_section(&mut s, plan, "b", [5000.0, 0.0], [5000.0, 10000.0])?;
        // Crossing at (5000, 3000): the slope is at 3250 there.
        let slope = new_line(&mut s, a, json!([[0, 2000], [10000, 4500]]))?;
        let level = new_line(&mut s, b, json!([[0, 2600], [10000, 2600]]))?;
        let notes = |s: &Session| -> std::result::Result<Vec<String>, E> { Ok(issues(s)?.into_iter().map(|i| i.note).collect()) };
        assert_eq!(notes(&s)?, ["0: 3250 in a, 2600 in b."]);
        link(&mut s, (line, 0, 0.3), (slope, 0.3))?;
        link(&mut s, (line, 0, 0.5), (level, 0.5))?;
        assert_eq!(notes(&s)?, ["This polyline's linked lines disagree on its height."]);
        Ok(())
    }

    #[test]
    fn stepping_edits_centres_haloes_and_clamps() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        let (mut s, _a, _b) = two_plans()?;
        let found = issues(&s)?;
        assert_eq!(found.len(), 2);
        s.start("resolve")?;
        assert!(s.running.is_some());
        assert!(at(&s, &found[0])?, "issue 1's view, centred");
        assert_eq!(s.current_prompt().map(|p| p.message.clone()), Some(format!("1/2 — {}", found[0].note)));
        assert_eq!(attention_prims(&s, &found[0])?, found[0].entity_ids.len());

        s.input(Input::Keyword("Previous".into()))?;
        assert!(at(&s, &found[0])?, "< at the start changes nothing");
        s.input(Input::Keyword("Next".into()))?;
        assert!(at(&s, &found[1])?);
        assert_eq!(s.current_prompt().map(|p| p.message.clone()), Some(format!("2/2 — {}", found[1].note)));
        assert!(s.log.iter().any(|l| *l == format!("2/2 — {}", found[1].note)), "named on the command line");
        assert_eq!(attention_prims(&s, &found[1])?, found[1].entity_ids.len());
        assert_eq!(attention_prims(&s, &found[0])?, 0, "only the current issue");
        s.input(Input::Text(">".into()))?;
        assert!(at(&s, &found[1])?, "> at the end changes nothing");
        s.input(Input::Text("<".into()))?;
        assert!(at(&s, &found[0])?);

        s.input(Input::Cancel)?;
        assert!(s.running.is_none());
        assert_eq!(current_attention(), None, "Esc clears the halo");
        assert_eq!(attention_prims(&s, &found[0])?, 0);

        s.start("resolve")?;
        assert!(current_attention().is_some());
        s.start("underlay")?;
        assert_eq!(current_attention(), None, "another command clears it");
        s.input(Input::Cancel)?;
        s.start("resolve")?;
        s.input(Input::Enter)?;
        assert!(s.running.is_none(), "Enter ends it");
        assert_eq!(current_attention(), None);
        Ok(())
    }

    #[test]
    fn resolve_steps_onto_an_undetailed_run_with_its_faces_haloed() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        let (mut s, plan) = crate::assembly::tests::room_with("exterior_face", false, 200.0)?;
        let core = find_issues(&DrawingProject::new(s.doc()?)?)?.len();
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let found = issues(&s)?;
        assert_eq!(found.len(), core + 4);
        let first = &found[core];
        assert_eq!(first.id, format!("undetailed_run:{plan}:0"));
        s.start("resolve")?;
        for _ in 0..core {
            s.input(Input::Keyword("Next".into()))?;
        }
        assert!(at(&s, first)?, "the plan's view, centred on the run midpoint");
        let (block, handles) = current_attention().ok_or("no halo")?;
        assert_eq!(block, view_block_name(plan));
        assert_eq!(handles.len(), 2);
        assert_eq!(handles, first.entity_ids.iter().map(|e| Handle(e.0)).collect::<Vec<_>>());
        s.input(Input::Cancel)?;
        Ok(())
    }

    #[test]
    fn wall_issues_follow_find_issues_and_step_to_the_run() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        let (mut s, plan) = crate::assembly::tests::room_with("exterior_face", true, 210.0)?;
        let core = find_issues(&DrawingProject::new(s.doc()?)?)?.len();
        assert_eq!(issues(&s)?.len(), core, "no assembly block yet");
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let r = s.execute("resolve", &json!({}))?;
        let got = r["issues"].as_array().ok_or("no issues")?;
        assert_eq!(got.len(), core + 8, "{r}");
        let kinds: Vec<&str> = got[core..].iter().filter_map(|i| i["kind"].as_str()).collect();
        assert_eq!(kinds, [["width_conflict"; 4], ["undetailed_corner"; 4]].concat());
        assert_eq!(got[core]["id"], json!(format!("width_conflict:{}:0", plan)));

        let found = issues(&s)?;
        let first = &found[core];
        s.start("resolve")?;
        for _ in 0..core {
            s.input(Input::Keyword("Next".into()))?;
        }
        assert!(at(&s, first)?, "the plan's view, centred on the run midpoint");
        assert_eq!(first.entity_ids.len(), 2);
        let (block, handles) = current_attention().ok_or("no halo")?;
        assert_eq!(block, view_block_name(plan));
        assert_eq!(handles, first.entity_ids.iter().map(|e| Handle(e.0)).collect::<Vec<_>>());
        s.input(Input::Cancel)?;
        Ok(())
    }

    /// A three-segment plan polyline; section A crosses its first segment at (3000, 0), u = 5000.
    fn three_segments(top: Option<f64>) -> std::result::Result<(Session, Id, Id), E> {
        let (mut s, plan) = new_project()?;
        let line = new_pline(&mut s, plan, json!([[0, 0], [6000, 0], [6000, 4000], [9000, 4000]]), false)?;
        if let Some(top) = top {
            let section = new_section(&mut s, plan, "A-A", [3000.0, -5000.0], [3000.0, 5000.0])?;
            let upright = wall_line(&mut s, section, top)?;
            link(&mut s, (line, 0, 0.5), (upright, 0.5))?;
        }
        Ok((s, plan, line))
    }

    #[test]
    fn one_vertical_reference_sets_the_whole_polyline_in_the_review_and_in_3d() -> R {
        let (mut s, _plan, line) = three_segments(Some(2700.0))?;
        let r = s.execute("resolve", &json!({}))?;
        assert_eq!(r["issues"], json!([]));

        let surfaces = lamb_core::derivation::synthesis::synthesize(&DrawingProject::new(s.doc()?)?)?.surfaces;
        for segment in 0..3 {
            let surface = surfaces.iter().find(|f| f.entity_id == line && f.segment_index == segment).ok_or("no surface")?;
            assert_eq!(surface.provenance, lamb_core::derivation::resolve::ProvenanceKind::Authored, "segment {segment}");
            let (low, high) = surface.triangles.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p.z), h.max(p.z)));
            assert_eq!((low, high), (0.0, 2700.0), "segment {segment}");
        }
        Ok(())
    }

    /// The Height source tip of each segment of `line` (LAMB T758).
    fn height_tips(s: &Session, line: Id) -> std::result::Result<Vec<String>, E> {
        (0..3)
            .map(|segment| {
                let g = crate::props::property_group(s.doc()?, &[Handle(line.0)], segment).ok_or("no group")?;
                Ok(g.rows.into_iter().find(|r| r.label == "Height source").and_then(|r| r.tip).ok_or("no tip")?)
            })
            .collect()
    }

    #[test]
    fn the_height_source_tip_says_where_an_undrawn_height_comes_from() -> R {
        let elsewhere = "Not drawn on this segment; another segment of this line has a height.";
        let above = json!({ "mode": "height", "floorElevationMm": 2600 });
        let (mut s, _, line) = three_segments(Some(2700.0))?;
        assert_eq!(height_tips(&s, line)?, ["Drawn and unambiguous.", elsewhere, elsewhere]);
        s.execute("newoffsetplan", &above)?;
        assert_eq!(height_tips(&s, line)?, ["Drawn and unambiguous.", elsewhere, elsewhere], "a drawn height beats the plan above");
        let (mut s, _, line) = three_segments(None)?;
        assert_eq!(height_tips(&s, line)?, ["No height: no plan above and nothing drawn in section."; 3]);
        s.execute("newoffsetplan", &above)?;
        assert_eq!(height_tips(&s, line)?, ["Height from the plan above; not drawn in section."; 3]);
        Ok(())
    }

    #[test]
    fn a_polyline_with_no_section_reports_nothing() -> R {
        let (mut s, _plan, _line) = three_segments(None)?;
        assert_eq!(s.execute("resolve", &json!({}))?["issues"], json!([]));
        Ok(())
    }

    #[test]
    fn two_segments_at_different_heights_report_once_at_the_second() -> R {
        let (mut s, plan, line) = three_segments(Some(2700.0))?;
        let section = new_section(&mut s, plan, "B-B", [7500.0, -1000.0], [7500.0, 9000.0])?;
        let upright = wall_line(&mut s, section, 3000.0)?;
        link(&mut s, (line, 2, 0.5), (upright, 0.5))?;
        let r = s.execute("resolve", &json!({}))?;
        let got = r["issues"].as_array().ok_or("no issues")?;
        assert_eq!(got.len(), 1, "{r}");
        assert_eq!(got[0]["id"], json!(format!("conflicted_extent:polyline:{line}")));
        assert_eq!(got[0]["kind"], json!("conflicted_extent"));
        assert_eq!(got[0]["viewId"], json!(plan.0));
        assert_eq!(got[0]["location"], json!({ "x": 7500.0, "y": 4000.0 }));
        assert_eq!(got[0]["entityIds"], json!([line.0]));
        assert_eq!(got[0]["note"], json!("This polyline's linked lines disagree on its height."));
        Ok(())
    }

    /// An 8000 x 5000 ceiling: a diagonal in section A rising 0.2 per mm of y (z = 2800 at y =
    /// 2000), a horizontal at `z` in perpendicular section B.
    fn sloped_ceiling(z: f64) -> std::result::Result<Session, E> {
        let (mut s, plan) = new_project()?;
        let ceiling = new_pline(&mut s, plan, json!([[0, 0], [8000, 0], [8000, 5000], [0, 5000]]), true)?;
        let a = new_section(&mut s, plan, "A-A", [3000.0, -1000.0], [3000.0, 6000.0])?;
        let diagonal = new_line(&mut s, a, json!([[1000, 2400], [6000, 3400]]))?;
        link(&mut s, (ceiling, 0, 0.375), (diagonal, 0.0))?;
        link(&mut s, (ceiling, 2, 0.625), (diagonal, 1.0))?;
        let b = new_section(&mut s, plan, "B-B", [-1000.0, 2000.0], [9000.0, 2000.0])?;
        let flat = new_line(&mut s, b, json!([[500, z], [9500, z]]))?;
        link(&mut s, (ceiling, 1, 0.4), (flat, 8500.0 / 9000.0))?;
        Ok(s)
    }

    #[test]
    fn a_horizontal_cut_on_the_diagonals_plane_is_fully_specified() -> R {
        let mut s = sloped_ceiling(2800.0)?;
        let r = s.execute("resolve", &json!({}))?;
        assert_eq!(r["issues"], json!([]));
        Ok(())
    }

    #[test]
    fn a_horizontal_cut_off_the_diagonals_plane_conflicts() -> R {
        let mut s = sloped_ceiling(3000.0)?;
        let r = s.execute("resolve", &json!({}))?;
        let got = r["issues"].as_array().ok_or("no issues")?;
        assert_eq!(got.len(), 1, "{r}");
        assert_eq!(got[0]["kind"], json!("conflicted_extent"));
        assert_eq!(got[0]["location"], json!({ "x": 8000.0, "y": 2000.0 }));
        Ok(())
    }

    #[test]
    fn resolve_steps_to_a_section_the_3d_does_not_reproduce() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        let (mut s, plan) = new_project()?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let outline = new_pline(&mut s, plan, json!([[0, 0], [5000, 0], [5000, 4000], [0, 4000]]), true)?;
        let section = new_section(&mut s, plan, "A-A", [-1000.0, 2000.0], [9000.0, 2000.0])?;
        // u = x + 1000: the section draws the shape 500 wider than the plan does.
        let profile = new_pline(&mut s, section, json!([[1000, 0], [1000, 2700], [6500, 2700], [6500, 0]]), true)?;
        link(&mut s, (outline, 3, 0.5), (profile, 0.0))?;
        let found = issues(&s)?;
        let n = found.iter().position(|i| i.kind == IssueKind::ViewMismatch && i.entity_ids == [profile]).ok_or("no mismatch")?;
        let issue = &found[n];
        assert_eq!((issue.view_id, issue.location, issue.priority), (section, lamb_core::geometry::Point2 { x: 6500.0, y: 1350.0 }, 2));
        assert_eq!(issue.note, "The 3D does not reproduce this outline.");
        s.start("resolve")?;
        for _ in 0..n {
            s.input(Input::Keyword("Next".into()))?;
        }
        assert!(at(&s, issue)?, "the section, centred on the edge");
        assert_eq!(current_attention(), Some((view_block_name(section), vec![Handle(profile.0)])));
        s.input(Input::Cancel)?;
        Ok(())
    }

    #[test]
    fn no_issues_says_so_and_ends() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        s.execute("lambproject", &json!({}))?;
        s.start("res")?;
        assert!(s.running.is_none());
        assert!(s.log.iter().any(|l| l == "No issues found"), "{:?}", s.log);
        Ok(())
    }
}
