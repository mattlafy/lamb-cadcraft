//! LINK and UNLINK at the command line (TS `linkCommand.ts` `LinkCommand`, `pickCommands.ts`
//! `UnlinkCommand`): in the edited view, click a hollow marker, then the line through it; or click a
//! filled marker to unlink it.
//!
//! Both are repeatable until Enter/Esc, and each completed link or unlink is its own undo step: the
//! machines run under the non-undoable `link` / `unlink` specs and apply through `link.apply` /
//! `unlink.apply` with [`Session::execute`], which records one step per call (an undoable
//! interactive spec would fold the whole run into one step when it ends).
//!
//! Two same-layer lines meeting at a marker are linked by themselves ([`crate::maintain`] step 3b),
//! so LINK is for what that does not do: lines on different layers, a pair it left alone because
//! other lines meet at the same marker, and a pair UNLINK told it to leave, whose memory LINK clears.
//!
//! A link only exists where two lines cross, which is where a marker is drawn, so LINK never leaves
//! the edited view (a marker is a cut marker's circle or, in an elevation, a seen marker's diamond,
//! LAMB T721): the marker names the far end, the clicked line the near one. Crossings stacked
//! at one marker position are a drawing error and are refused, never resolved by choosing one;
//! [`crowded_marker_issues`] names them in Review Issues.

use cadcraft_doc::Drawing;
use cadcraft_engine::cmd::curves::{pick_aperture, pick_at};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::Vec2;
use lamb_core::derivation::issues::{Issue, IssueKind};
use lamb_core::derivation::linking::{find_link_for_marker, is_below_marker, marker_takes, upper_end_at};
use lamb_core::derivation::markers::{Marker, compute_link_markers_for_view, is_near_marker};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::{closest_point_on_segment, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{Id, LinkAnchor};
use serde_json::{Value, json};

use crate::commands::{edited_view, other};
use crate::maintain::{is_proposal, lines_at_marker, unlink_covers_ends};
use crate::project::DrawingProject;
use crate::viewlife::needs_view;

/// One end of a link as picked: the entity, its nearest segment and the parameter along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Picked {
    pub entity: Id,
    pub segment_index: usize,
    pub param: f64,
}

impl Picked {
    fn json(self) -> Value {
        json!({ "entityId": self.entity.0, "segmentIndex": self.segment_index, "segmentParam": self.param })
    }
}

/// The line under `p` in the current space and the nearest point on it. Block coordinates are
/// view-local (a view block is inserted at the origin, scale 1), so `p` needs no transform.
pub(crate) fn pick_line(s: &Session, p: Vec2) -> Option<Picked> {
    let h = pick_at(s, p)?;
    let proj = DrawingProject::new(s.doc().ok()?).ok()?;
    let e = proj.entity(Id(h.0))?;
    let poly = e.polyline.as_deref()?;
    let q = Point2 { x: p.x, y: p.y };
    resolved_segments(poly)
        .iter()
        .map(|seg| (seg.index, closest_point_on_segment(seg, q)))
        .min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))
        .map(|(segment_index, c)| Picked { entity: e.id, segment_index, param: c.t })
}

const LINK_INTRO: &str = "LINK: ties a line here to the line it meets in another view, so they describe one surface.";
const UNLINK_INTRO: &str = "UNLINK: separates two linked lines; neither line moves.";
const NO_LINE: &str = "No line there: click the marker again, then the line that passes through it.";
const NO_MARKER: &str = "No marker there: click one of the hollow circles or diamonds.";
const STACKED: &str = "Several lines from other views meet at this marker: move all but one of them, then link it.";
const FILLED: &str = "That marker is already linked: click a hollow one, or separate its lines with UNLINK.";
const MISSES: &str = "That line misses the marker: click the marker again, then the line that passes through it.";
const BELOW_CUT: &str = "That marker is below the plan's cut; draw it on a seen line.";
const NO_FILLED_MARKER: &str = "No marker there: click one of the filled circles or diamonds.";
const HOLLOW: &str = "That marker is not linked: click a filled one.";

/// A prompt whose click picks what is drawn: the pick box, and no object snap.
fn click(message: &str) -> Prompt {
    Prompt { picks_one: true, ..Prompt::new(message, Accept::POINT) }
}

/// The marker of `view` under `p`, or the refusal to echo. A plan can have two there, one at its cut
/// plane and one for a face below it (LAMB T771): both come back, and the line picked next decides.
fn markers_under(s: &Session, view: Id, p: Vec2) -> Result<std::result::Result<Vec<Marker>, &'static str>> {
    let dp = DrawingProject::new(s.doc()?).map_err(other)?;
    let markers = compute_link_markers_for_view(&dp, view).map_err(other)?;
    let q = Point2 { x: p.x, y: p.y };
    let near = markers.into_iter().filter(|m| is_near_marker(m, q, pick_aperture(s)));
    let (below, level): (Vec<Marker>, Vec<Marker>) = near.partition(|m| is_below_marker(&dp, m));
    let (mut hollow, mut refusal) = (Vec::new(), NO_MARKER);
    for group in [level, below] {
        let Some(first) = group.first() else { continue };
        if group.iter().any(|m| m.source_entity_id != first.source_entity_id) {
            refusal = STACKED;
        } else if !first.filled {
            hollow.push(first.clone());
        } else if refusal != STACKED {
            refusal = FILLED;
        }
    }
    Ok(if hollow.is_empty() { Err(refusal) } else { Ok(hollow) })
}

/// The line under `p` and the one of `markers` it links through, anchored at its point nearest that
/// marker, or at its upper end where the marker's plan sees it from above — or the refusal to echo
/// when there is no line, no one marker takes it, or it misses the marker by more than the auto-link
/// slack.
fn line_through<'m>(s: &Session, p: Vec2, markers: &'m [Marker]) -> std::result::Result<(Picked, &'m Marker), &'static str> {
    let h = pick_line(s, p).ok_or(NO_LINE)?;
    let proj = DrawingProject::new(s.doc().map_err(|_| NO_LINE)?).map_err(|_| NO_LINE)?;
    let line = proj.entity(h.entity).ok_or(NO_LINE)?;
    let m = match markers.iter().filter(|m| marker_takes(&proj, m, &line)).collect::<Vec<_>>()[..] {
        [] => return Err(BELOW_CUT),
        [m] => m,
        _ => return Err(STACKED),
    };
    let (segment_index, c) = resolved_segments(line.polyline.as_deref().ok_or(NO_LINE)?)
        .iter()
        .map(|seg| (seg.index, closest_point_on_segment(seg, m.position)))
        .min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))
        .ok_or(NO_LINE)?;
    if c.distance > TOLERANCE.coincidence_mm + 2.0 {
        return Err(MISSES);
    }
    let (segment_index, param) = upper_end_at(&proj, &line, m).ok().flatten().unwrap_or((segment_index, c.t));
    Ok((Picked { entity: h.entity, segment_index, param }, m))
}

/// LINK: a hollow marker, then the line through it, in the edited view; repeatable.
#[derive(Default)]
struct Link {
    /// The hollow markers under the first click; empty before it.
    markers: Vec<Marker>,
}

impl Interactive for Link {
    fn name(&self) -> &'static str {
        "link"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        click(if self.markers.is_empty() { "Click a hollow marker (Enter to finish)" } else { "Click the line that passes through it" })
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo(LINK_INTRO);
        if edited_view(s).is_none() {
            s.echo(needs_view("LINK", "a placed view"));
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let p = match i {
            Input::Enter | Input::Cancel => return Ok(Step::Done),
            Input::Point(p) => p,
            _ => return Ok(Step::Continue),
        };
        let Some(view) = edited_view(s) else {
            s.echo(needs_view("LINK", "a placed view"));
            return Ok(Step::Done);
        };
        let markers = std::mem::take(&mut self.markers);
        if markers.is_empty() {
            match markers_under(s, view, p)? {
                Ok(near) => self.markers = near,
                Err(msg) => s.echo(msg),
            }
            return Ok(Step::Continue);
        }
        // Repeatable: back to the first prompt whatever the outcome.
        match line_through(s, p, &markers) {
            Err(msg) => s.echo(msg),
            Ok((near, m)) => {
                let far = Picked { entity: m.source_entity_id, segment_index: m.source_segment_index, param: m.source_segment_param };
                match s.execute("link.apply", &json!({ "a": near.json(), "b": far.json() })) {
                    Ok(_) => s.echo("Linked"),
                    Err(e) => s.echo(format!("Error: {e}")),
                }
            }
        }
        Ok(Step::Continue)
    }
}

pub(crate) fn link_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(Link::default()))
}

/// UNLINK: a filled marker in the edited view; repeatable.
struct Unlink;

impl Interactive for Unlink {
    fn name(&self) -> &'static str {
        "unlink"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        click("Click a filled marker (Enter to finish)")
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo(UNLINK_INTRO);
        if edited_view(s).is_none() {
            s.echo(needs_view("UNLINK", "a placed view"));
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let p = match i {
            Input::Enter | Input::Cancel => return Ok(Step::Done),
            Input::Point(p) => p,
            _ => return Ok(Step::Continue),
        };
        let Some(view) = edited_view(s) else {
            s.echo(needs_view("UNLINK", "a placed view"));
            return Ok(Step::Done);
        };
        let link_id = {
            let dp = DrawingProject::new(s.doc()?).map_err(other)?;
            let markers = compute_link_markers_for_view(&dp, view).map_err(other)?;
            let q = Point2 { x: p.x, y: p.y };
            let near = || markers.iter().filter(|m| is_near_marker(m, q, pick_aperture(s)));
            match near().find(|m| m.filled).or_else(|| near().next()) {
                None => Err(NO_FILLED_MARKER),
                Some(m) if !m.filled => Err(HOLLOW),
                Some(m) => find_link_for_marker(&dp, m, view).map(|l| l.id).ok_or("Could not find the underlying link"),
            }
        };
        match link_id {
            Err(msg) => s.echo(msg),
            Ok(id) => match s.execute("unlink.apply", &json!({ "linkId": id.0 })) {
                Ok(_) => s.echo("Unlinked"),
                Err(e) => s.echo(format!("Error: {e}")),
            },
        }
        Ok(Step::Continue)
    }
}

pub(crate) fn unlink_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(Unlink))
}

/// `line`, on its segment `index`, is one the drafter unlinked from `m`'s source at `m`.
fn unlinked_from_source(p: &DrawingProject<'_>, m: &Marker, line: Id, index: usize) -> bool {
    let Some(segment) = p.entity(line).and_then(|e| e.polyline.as_deref().map(resolved_segments)).and_then(|s| s.into_iter().nth(index)) else {
        return false;
    };
    let near = LinkAnchor { entity_id: line, segment_index: index, segment_param: closest_point_on_segment(&segment, m.position).t };
    let far = LinkAnchor { entity_id: m.source_entity_id, segment_index: m.source_segment_index, segment_param: m.source_segment_param };
    p.document().unlinked.iter().any(|u| unlink_covers_ends(p, u, &near, &far))
}

/// One issue per crowded marker: more than one same-layer line through it, leaving out a line the
/// drafter unlinked from the marker's source and a marker whose source is an unaccepted AI line. A
/// source's corner on the circle, one marker per segment, reports once.
pub(crate) fn crowded_marker_issues(d: &Drawing) -> std::result::Result<Vec<Issue>, String> {
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let mut issues = Vec::new();
    for view in p.views() {
        let mut reported: Vec<(Id, Point2)> = Vec::new();
        for m in compute_link_markers_for_view(&p, view.id)? {
            if p.entity(m.source_entity_id).is_none_or(|e| is_proposal(&e)) {
                continue;
            }
            let lines: Vec<Id> = lines_at_marker(&p, view.id, &m)
                .into_iter()
                .filter(|&(line, index)| !unlinked_from_source(&p, &m, line, index))
                .map(|(line, _)| line)
                .collect();
            let at = m.position;
            let same = |(source, q): &(Id, Point2)| *source == m.source_entity_id && (q.x - at.x).hypot(q.y - at.y) <= TOLERANCE.coincidence_mm;
            if lines.len() < 2 || reported.iter().any(same) {
                continue;
            }
            reported.push((m.source_entity_id, at));
            let kind = IssueKind::CrowdedMarker;
            let note = format!("{} lines on this layer meet this circle; move or unlink all but one.", lines.len());
            let mut entity_ids = lines;
            entity_ids.push(m.source_entity_id);
            issues.push(Issue {
                id: format!("crowded_marker:{}", m.id),
                kind,
                view_id: view.id,
                location: at,
                entity_ids,
                priority: kind.priority(),
                note,
            });
        }
    }
    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{enter_space, install_app};
    use crate::schema::{read_document, view_block_name};
    use cadcraft_doc::Space;
    use lamb_core::model::{LinkOrigin, LinkRecord};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type E<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    struct Fixture {
        s: Session,
        plan: Id,
        section: Id,
        /// Plan line (0,0)–(10000,0), crossing the cut line x = 3000 at 30% of its length.
        plan_line: Id,
        /// Plan line (0,2000)–(10000,2000): crosses the cut line too, never linked.
        other_line: Id,
        /// Section line (5000,-5000)–(5000,5000): through the plan line's marker in the section.
        section_line: Id,
    }

    fn new_entity(s: &mut Session, view: Id, points: Value) -> E<Id> {
        let before: Vec<_> = s.doc()?.block(&view_block_name(view)).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default();
        s.execute("line", &json!({ "points": points }))?;
        let b = s.doc()?.block(&view_block_name(view)).ok_or("no block")?;
        let h = b.entities.iter().map(|e| e.handle).find(|h| !before.contains(h)).ok_or("line not drawn")?;
        Ok(Id(h.0))
    }

    /// A placed plan with two lines and a placed section cutting both at x = 3000, with one line.
    fn fixture() -> E<Fixture> {
        install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let plan_line = new_entity(&mut s, plan, json!([[0, 0], [10000, 0]]))?;
        let other_line = new_entity(&mut s, plan, json!([[0, 2000], [10000, 2000]]))?;
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 3000, "y": -5000}, "cutTo": {"x": 3000, "y": 5000} }),
        )?;
        let section = Id(r["viewId"].as_u64().ok_or("no section")?);
        enter_space(&mut s, Space::Block(view_block_name(section)))?;
        // Vertical through u = 5000 (plan (3000, 0)), so it crosses the plan cut where the plan
        // line crosses the section's cut line (a link needs its lines to cross, LAMB T514).
        let section_line = new_entity(&mut s, section, json!([[5000, -5000], [5000, 5000]]))?;
        enter_space(&mut s, Space::Block(view_block_name(plan)))?;
        Ok(Fixture { s, plan, section, plan_line, other_line, section_line })
    }

    fn links(s: &Session) -> E<Vec<LinkRecord>> {
        Ok(read_document(s.doc()?)?.links)
    }

    fn prompt(s: &Session) -> Option<String> {
        s.current_prompt().map(|p| p.message)
    }

    /// Where `source` crosses `view`'s cut, in `view`'s local space.
    fn marker_at(s: &Session, view: Id, source: Id) -> E<Vec2> {
        let markers = compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, view)?;
        let m = markers.iter().find(|m| m.source_entity_id == source).ok_or("no marker")?;
        Ok(Vec2::new(m.position.x, m.position.y))
    }

    const FIRST: &str = "Click a hollow marker (Enter to finish)";
    const SECOND: &str = "Click the line that passes through it";

    fn filled(s: &Session, view: Id, source: Id) -> E<bool> {
        let markers = compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, view)?;
        Ok(markers.iter().find(|m| m.source_entity_id == source).ok_or("no marker")?.filled)
    }

    #[test]
    fn link_clicks_a_marker_then_the_line_through_it_in_one_view_and_repeats() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        let base = links(s)?.len();
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        let crossing = marker_at(s, f.section, f.plan_line)?;
        assert!(!filled(s, f.section, f.plan_line)? && !filled(s, f.plan, f.section_line)?, "hollow before");
        s.start("link")?;
        assert_eq!(prompt(s).as_deref(), Some(FIRST));
        s.input(Input::Point(crossing))?;
        assert_eq!(prompt(s).as_deref(), Some(SECOND));
        // The line, clicked away from the crossing: anchored at the marker, not the click.
        s.input(Input::Point(Vec2::new(5000.0, 4000.0)))?;
        assert!(s.log.iter().any(|l| l == "Linked"), "{:?}", s.log);
        let now = links(s)?;
        assert_eq!(now.len(), base + 1);
        let l = now.last().ok_or("no link")?;
        assert_eq!(l.origin, LinkOrigin::Explicit);
        assert_eq!((l.a.entity_id, l.a.segment_index), (f.section_line, 0));
        let want = (crossing.y + 5000.0) / 10000.0;
        assert!((l.a.segment_param - want).abs() < 1e-9, "{} vs {want}", l.a.segment_param);
        assert_eq!((l.b.entity_id, l.b.segment_index), (f.plan_line, 0));
        assert!((l.b.segment_param - 0.3).abs() < 1e-9, "{}", l.b.segment_param);
        assert!(filled(s, f.section, f.plan_line)? && filled(s, f.plan, f.section_line)?, "filled in both views");
        assert_eq!(prompt(s).as_deref(), Some(FIRST), "repeatable");
        assert!(s.running.is_some());
        s.input(Input::Enter)?;
        assert!(s.running.is_none(), "Enter ends it");
        s.undo()?;
        assert_eq!(links(s)?.len(), base, "one undo step");
        Ok(())
    }

    #[test]
    fn link_refusals_echo_and_keep_prompting() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        // A third plan line through (3000, 0): its crossing stacks on the plan line's in the section.
        let stacked = new_entity(s, f.plan, json!([[0, -3000], [6000, 3000]]))?;
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        let base = links(s)?.len();
        let (crossing, other) = (marker_at(s, f.section, f.plan_line)?, marker_at(s, f.section, f.other_line)?);
        assert!((marker_at(s, f.section, stacked)? - crossing).len() < 1e-6, "stacked");
        s.start("lk")?;
        let n = s.log.len();
        s.input(Input::Point(Vec2::new(-50000.0, -50000.0)))?;
        assert_eq!(prompt(s).as_deref(), Some(FIRST), "empty spot keeps the first prompt");
        s.input(Input::Point(crossing))?;
        assert_eq!(prompt(s).as_deref(), Some(FIRST), "stacked crossings refused");
        // The other line's marker is hollow, but the section line misses it.
        s.input(Input::Point(other))?;
        assert_eq!(prompt(s).as_deref(), Some(SECOND));
        s.input(Input::Point(Vec2::new(5000.0, 4000.0)))?;
        assert_eq!(prompt(s).as_deref(), Some(FIRST));
        // Second prompt, nothing there.
        s.input(Input::Point(other))?;
        s.input(Input::Point(Vec2::new(-50000.0, 50000.0)))?;
        assert_eq!(&s.log[n..], [NO_MARKER, STACKED, MISSES, NO_LINE].map(str::to_owned));
        assert_eq!(links(s)?.len(), base);
        s.input(Input::Enter)?;

        // Filled: erase the stacked line, link the crossing, then click it again.
        enter_space(s, Space::Block(view_block_name(f.plan)))?;
        s.execute("erase", &json!({ "handles": [cadcraft_doc::Handle(stacked.0).hex()] }))?;
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        s.start("link")?;
        s.input(Input::Point(crossing))?;
        s.input(Input::Point(Vec2::new(5000.0, 4000.0)))?;
        assert_eq!(links(s)?.len(), base + 1);
        let n = s.log.len();
        s.input(Input::Point(crossing))?;
        assert_eq!(&s.log[n..], [FILLED.to_owned()]);
        assert_eq!(links(s)?.len(), base + 1);
        Ok(())
    }

    #[test]
    fn link_and_unlink_say_what_they_do() -> R {
        use crate::viewlife::said;
        let mut f = fixture()?;
        let s = &mut f.s;
        said::starts_with(s, "link", LINK_INTRO, "Click a hollow marker (Enter to finish):")?;
        said::starts_with(s, "unlink", UNLINK_INTRO, "Click a filled marker (Enter to finish):")?;
        for cmd in ["link", "unlink"] {
            s.start(cmd)?;
            assert!(s.current_prompt().is_some_and(|p| p.picks_objects()), "{cmd}: the pick box, not a snapped point");
            s.input(Input::Cancel)?;
        }
        let refusal = |name: &str| format!("{name} needs a placed view: open one from the Views palette or with EDITVIEW.");
        said::refuses_with_no_view(s, "link", LINK_INTRO, &refusal("LINK"))?;
        said::refuses_with_no_view(s, "unlink", UNLINK_INTRO, &refusal("UNLINK"))
    }

    #[test]
    fn link_outside_a_view_refuses() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        enter_space(s, Space::Model)?;
        s.start("link")?;
        assert!(s.running.is_none());
        assert!(s.log.iter().any(|l| l == &needs_view("LINK", "a placed view")), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn unlink_clicks_a_filled_marker_and_undo_restores_it() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        let crossing = marker_at(s, f.section, f.plan_line)?;
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        s.start("link")?;
        s.input(Input::Point(crossing))?;
        s.input(Input::Point(Vec2::new(5000.0, 4000.0)))?;
        s.input(Input::Enter)?;
        let linked = links(s)?;
        let link = linked.last().ok_or("no link")?.clone();

        let markers = compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, f.section)?;
        let at = |id: Id| markers.iter().find(|m| m.source_entity_id == id).map(|m| Vec2::new(m.position.x, m.position.y)).ok_or("no marker");
        let (filled, empty) = (at(f.plan_line)?, at(f.other_line)?);

        s.start("ulk")?;
        assert_eq!(prompt(s).as_deref(), Some("Click a filled marker (Enter to finish)"));
        let n = s.log.len();
        s.input(Input::Point(Vec2::new(-90000.0, -90000.0)))?;
        s.input(Input::Point(empty))?;
        assert_eq!(&s.log[n..], [NO_FILLED_MARKER, HOLLOW]);
        s.input(Input::Point(filled))?;
        assert_eq!(s.log.last().map(String::as_str), Some("Unlinked"));
        assert!(!links(s)?.iter().any(|l| l.id == link.id), "the link is gone");
        assert!(s.running.is_some(), "repeatable");
        s.input(Input::Enter)?;
        s.undo()?;
        assert_eq!(links(s)?, linked, "undo restores the link");
        Ok(())
    }

    /// LAMB T771: a face under the plan's floor, seen through an opening, takes a `seen` line only.
    #[test]
    fn a_marker_below_the_plans_cut_links_a_seen_line_only() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        // At u = 6000 of the section: plan (3000, 1000).
        s.execute("layer.new", &json!({ "name": "W" }))?;
        s.execute("layer.current", &json!({ "name": "W" }))?;
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        let riser = new_entity(s, f.section, json!([[6000, -500], [6000, -200]]))?;
        enter_space(s, Space::Block(view_block_name(f.plan)))?;
        let before = s.doc()?.block(&view_block_name(f.plan)).ok_or("no block")?.entities.len();
        s.execute("pline", &json!({ "points": [[2000, 500], [4000, 500], [4000, 1500], [2000, 1500]], "closed": true }))?;
        let outline = s.doc()?.block(&view_block_name(f.plan)).ok_or("no block")?.entities.iter().nth(before).ok_or("no outline")?.handle;
        s.execute("setrole", &json!({ "handles": [outline.hex()], "role": "seen" }))?;
        // On the other layer, so nothing links by itself.
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let line = new_entity(s, f.plan, json!([[0, 1000], [10000, 1000]]))?;
        let at = marker_at(s, f.plan, riser)?;
        assert_eq!((at.x, at.y), (3000.0, 1000.0));

        for (role, echo) in [("cut", BELOW_CUT), ("seen", "Linked")] {
            s.execute("setrole", &json!({ "handles": [format!("{:X}", line.0)], "role": role }))?;
            let n = links(s)?.len();
            s.start("link")?;
            s.input(Input::Point(at))?;
            assert_eq!(prompt(s).as_deref(), Some(SECOND));
            s.input(Input::Point(Vec2::new(500.0, 1000.0)))?;
            assert_eq!(s.log.last().map(String::as_str), Some(echo));
            s.input(Input::Enter)?;
            assert_eq!(links(s)?.len(), n + usize::from(role == "seen"));
            assert_eq!(filled(s, f.plan, riser)?, role == "seen");
        }
        s.start("unlink")?;
        s.input(Input::Point(at))?;
        assert_eq!(s.log.last().map(String::as_str), Some("Unlinked"));
        s.input(Input::Enter)?;
        assert!(!filled(s, f.plan, riser)?);
        Ok(())
    }

    #[test]
    fn unlink_outside_a_view_refuses() -> R {
        let mut f = fixture()?;
        let s = &mut f.s;
        enter_space(s, Space::Model)?;
        s.start("unlink")?;
        assert!(s.running.is_none());
        assert!(s.log.iter().any(|l| l == &needs_view("UNLINK", "a placed view")), "{:?}", s.log);
        Ok(())
    }

    /// `fixture` plus, on one new layer, two section lines through the plan line's marker and a plan
    /// line along the same crossing, so nothing links at it. Returns that plan line and the upright.
    fn crowded() -> E<(Fixture, Id, Id)> {
        let mut f = fixture()?;
        let s = &mut f.s;
        s.execute("layer.new", &json!({ "name": "W" }))?;
        s.execute("layer.current", &json!({ "name": "W" }))?;
        enter_space(s, Space::Block(view_block_name(f.section)))?;
        let at = marker_at(s, f.section, f.plan_line)?;
        let (x, y) = (at.x, at.y);
        let upright = new_entity(s, f.section, json!([[x, y - 1000.0], [x, y + 1000.0]]))?;
        new_entity(s, f.section, json!([[x - 1000.0, y - 1000.0], [x + 1000.0, y + 1000.0]]))?;
        enter_space(s, Space::Block(view_block_name(f.plan)))?;
        let plan_line = new_entity(s, f.plan, json!([[0, 0], [10000, 0]]))?;
        Ok((f, plan_line, upright))
    }

    fn crowded_list(s: &Session) -> E<Vec<Issue>> {
        Ok(crowded_marker_issues(s.doc()?)?)
    }

    #[test]
    fn a_crowded_marker_is_one_issue_in_its_view_naming_every_line() -> R {
        let (mut f, plan_line, upright) = crowded()?;
        let at = marker_at(&f.s, f.section, plan_line)?;
        let list = crowded_list(&f.s)?;
        assert_eq!(list.len(), 1, "{list:?}");
        let i = &list[0];
        assert_eq!(i.kind, IssueKind::CrowdedMarker);
        assert_eq!(i.view_id, f.section);
        assert!((i.location.x - at.x).abs() < 1e-6 && (i.location.y - at.y).abs() < 1e-6);
        assert_eq!(i.entity_ids.len(), 3);
        assert_eq!(i.entity_ids.last(), Some(&plan_line));
        assert!(i.entity_ids.contains(&upright));
        assert!(i.id.starts_with(&format!("crowded_marker:{}:{}:", f.section, plan_line)), "{}", i.id);
        assert_eq!(i.note, "2 lines on this layer meet this circle; move or unlink all but one.");

        // Listed by the JSON form, stepped to by the interactive one, with no link made.
        let links_before = links(&f.s)?;
        let r = f.s.execute("resolve", &json!({}))?;
        let got = r["issues"].as_array().ok_or("no issues")?;
        let index = got.iter().position(|x| x["kind"] == "crowded_marker").ok_or("not listed")?;
        assert_eq!(got.iter().filter(|x| x["kind"] == "crowded_marker").count(), 1, "{r}");
        assert_eq!(got[index]["id"], json!(i.id));
        f.s.start("resolve")?;
        for _ in 0..index {
            f.s.input(Input::Keyword("Next".into()))?;
        }
        assert_eq!(f.s.state()?.space, Space::Block(view_block_name(f.section)));
        assert!(f.s.state()?.view().center.dist(at) < 1e-6, "centred on the marker");
        f.s.input(Input::Cancel)?;
        assert_eq!(links(&f.s)?, links_before, "no link");
        assert!(!filled(&f.s, f.section, plan_line)?, "hollow");
        Ok(())
    }

    #[test]
    fn a_source_corner_on_the_circle_is_still_one_issue() -> R {
        let (mut f, plan_line, _) = crowded()?;
        let s = &mut f.s;
        s.execute("erase", &json!({ "handles": [cadcraft_doc::Handle(plan_line.0).hex()] }))?;
        // The corner sits on the cut line at the erased line's crossing: one marker per segment.
        let block = view_block_name(f.plan);
        let before: Vec<_> = s.doc()?.block(&block).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default();
        s.execute("pline", &json!({ "points": [[0, 0], [3000, 0], [6000, 3000]] }))?;
        let corner = s.doc()?.block(&block).and_then(|b| b.entities.iter().map(|e| e.handle).find(|h| !before.contains(h))).ok_or("no pline")?;
        let markers = compute_link_markers_for_view(&DrawingProject::new(s.doc()?)?, f.section)?;
        assert_eq!(markers.iter().filter(|m| m.source_entity_id == Id(corner.0)).count(), 2, "one marker per segment");
        let list = crowded_list(s)?;
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].entity_ids.last(), Some(&Id(corner.0)));
        Ok(())
    }

    #[test]
    fn another_layer_does_not_count_toward_a_crowded_marker() -> R {
        let (mut f, _, upright) = crowded()?;
        let s = &mut f.s;
        s.execute("layer.new", &json!({ "name": "X" }))?;
        s.execute("properties.set", &json!({ "handles": [cadcraft_doc::Handle(upright.0).hex()], "layer": "X" }))?;
        let list = crowded_list(s)?;
        assert!(list.is_empty(), "{list:?}");
        Ok(())
    }

    #[test]
    fn link_and_unlink_pick_a_seen_marker_in_an_elevation() -> R {
        let (mut s, _, elev, cap, at) = crate::overlays::tests::seen_cap()?;
        crate::schedule::tests::layer(&mut s, "TRIM")?;
        let trim = crate::overlays::tests::upright(&mut s, at, 300.0, 900.0)?;
        let joins = |s: &Session| -> E<usize> {
            let ends = |l: &LinkRecord| [l.a.entity_id, l.b.entity_id];
            Ok(links(s)?.iter().filter(|l| ends(l).contains(&trim) && ends(l).contains(&cap)).count())
        };
        assert_eq!(joins(&s)?, 0, "another layer never links by itself");
        assert!(!filled(&s, elev, cap)?);

        s.start("link")?;
        s.input(Input::Point(at))?;
        assert_eq!(prompt(&s).as_deref(), Some(SECOND));
        s.input(Input::Point(Vec2::new(at.x, at.y + 600.0)))?;
        s.input(Input::Enter)?;
        assert_eq!(joins(&s)?, 1, "{:?}", s.log);
        assert!(filled(&s, elev, cap)?);

        s.start("unlink")?;
        s.input(Input::Point(at))?;
        s.input(Input::Enter)?;
        assert_eq!(s.log.last().map(String::as_str), Some("Unlinked"));
        assert_eq!(joins(&s)?, 0);
        // Later edits leave the pair unlinked: along the line, still through the marker.
        s.execute("move", &json!({ "handles": [cadcraft_doc::Handle(trim.0).hex()], "delta": [0, 50] }))?;
        assert_eq!(joins(&s)?, 0, "stays unlinked");
        assert!(!filled(&s, elev, cap)?, "hollow again");
        Ok(())
    }

    #[test]
    fn a_crowded_seen_marker_is_one_issue() -> R {
        let (mut s, plan, elev, _, at) = crate::overlays::tests::seen_cap()?;
        enter_space(&mut s, Space::Block(view_block_name(plan)))?;
        crate::schedule::tests::layer(&mut s, "TRIM")?;
        let jamb = new_entity(&mut s, plan, json!([[2000, 0], [2000, 200]]))?;
        enter_space(&mut s, Space::Block(view_block_name(elev)))?;
        // One command draws both, so neither has the marker to itself.
        s.execute("line", &json!({ "points": [[at.x - 500.0, at.y], [at.x + 500.0, at.y], [at.x, at.y + 900.0], [at.x, at.y - 300.0]] }))?;
        let list = crowded_list(&s)?;
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!((list[0].view_id, list[0].entity_ids.last()), (elev, Some(&jamb)));
        Ok(())
    }
}
