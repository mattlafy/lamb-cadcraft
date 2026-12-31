//! NEWCEILINGPLAN (LAMB T851): a reflected ceiling plan, made from the ceiling drawn in a section.
//!
//! A ceiling plan is an ordinary placed plan whose cut elevation is the height of a level line of a
//! placed section or elevation: the surface of the ceiling. A [`CeilingPlanRecord`] names that line,
//! and [`crate::schema::LambDocument::is_ceiling_plan`] tells the plan from a floor plan. The height is
//! always read off the line, never typed and never a default: with no ceiling drawn there is no
//! ceiling plan. It is drawn as seen in a mirror on the floor, so it lies over the floor plan unreversed.
//!
//! - `newceilingplan {viewId?, at, name?}` (`ncp`, LAMB ▸ New View ▸ New Ceiling Plan): `at` is
//!   view-local and within 1 mm of a level line of `viewId`, the edited view by default; lines are the
//!   ones HEIGHTMARK takes ([`segments_of`]). Of several level lines in reach the nearest is taken.
//!   An upright, sloping or arc segment is refused.
//! - The plan stands on the level with the highest floor below the line that has a placed plan other than
//!   a ceiling plan, over the first such plan: its transform, and by default its name with ` Ceiling`
//!   (then ` 2`, ` 3`, …). With none it is refused; no level is ever made.
//! - One undo step; the new plan is then edited. No lines are inferred into it. Returns
//!   `{viewId, levelId}`.
//! - `newceilingplan {planViewId, viewId?, at}` (LAMB T870) ties ceiling plan `planViewId` to the line at
//!   `at` instead, with the same refusals: its cut and level become that line's, its transform and name
//!   stay, and the edited view stays open. Typed only.
//! - Interactive: `Pick the ceiling's surface in this section:`, within the pick box, asked again after a refusal.
//!
//! The plan stays at its ceiling (LAMB T870). [`ceiling_observer`] gives it the line's height in the undo
//! step of the command that moved the line, and takes the plan's lines linked to leaning walls to where
//! those walls stand at that height; [`follow_carried`] does the same for a line that a link carried.
//! While the line stands, in a shown or hidden view, the cut cannot be set by hand ([`held_cut`]). With
//! the line gone or no longer level the cut stays, and so does the record, so a line back by undo or made
//! level again holds the plan again. A hidden ceiling plan catches up when it is shown. A ceiling plan
//! hosts no section or elevation line ([`CEILING_HOST`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use cadcraft_doc::{Drawing, Handle, Space};
use cadcraft_engine::cmd::curves::pick_aperture;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::derivation::projection::vertical_local_to_uz;
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef, view_ref};
use lamb_core::derivation::travel::travel_turned_faces;
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc, point_at_param, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::{Point2, Polyline2, Transform2D};
use lamb_core::model::{AnyView, Id, LinkAnchor, Placement, PlanView};
use serde_json::{Value, json};

use crate::annotations::signed_mm;
use crate::commands::{bad, edited_view, enter_space, id_value, other, point_param};
use crate::heightmarks::segments_of;
use crate::maintain::{apply_travels, is_reordered, maintain_links, now, polyline_of};
use crate::project::DrawingProject;
use crate::schema::{CeilingPlanRecord, EXT_KEY, LambDocument, SchemaError, read_document, view_block_name, write_document};
use crate::views::create_view;

const CMD: &str = "newceilingplan";
/// How near a line a typed point must be, in mm.
const TYPED_REACH_MM: f64 = 1.0;

const NEEDS_VIEW: &str = "NEWCEILINGPLAN needs a placed section or elevation: open one from the Views palette or with EDITVIEW.";
const NO_LINE: &str = "No line there: pick the ceiling drawn in the section";
const NOT_LEVEL: &str = "A ceiling plan needs a level ceiling line";
/// Why a section or elevation line is refused in a ceiling plan.
pub(crate) const CEILING_HOST: &str = "Draw the line in a floor plan";
const NO_FLOOR: &str = "No level with a placed floor plan is below that line: place the floor plan under the ceiling first (NEWPLAN or PLACEVIEW)";

/// The line a ceiling plan is made from, and its height.
struct CeilingLine {
    entity_id: Id,
    segment_index: usize,
    z: f64,
}

/// The floor plan a ceiling plan is made over.
struct FloorPlan {
    level_id: Id,
    name: String,
    transform: Transform2D,
}

/// The absolute height of `seg` of placed vertical view `view`, when it is straight and level.
fn level_height(view: &ViewRef<'_>, seg: &ResolvedSegment) -> Option<f64> {
    if is_arc(seg.bulge) {
        return None;
    }
    let (a, b) = (vertical_local_to_uz(view, seg.from), vertical_local_to_uz(view, seg.to));
    let (run, rise) = ((b.u - a.u).abs(), (b.z - a.z).abs());
    let level = run > TOLERANCE.coincidence_mm && rise <= TOLERANCE.coincidence_mm && rise.atan2(run).to_degrees() < TOLERANCE.angle_deg;
    level.then_some((a.z + b.z) / 2.0)
}

/// `Ok` when a ceiling can be picked in `id`, else why not.
fn check_view(dp: &DrawingProject, id: Id) -> std::result::Result<(), String> {
    let view = dp.view(id).ok_or("No such view")?;
    if view.kind != ViewKind::Vertical {
        return Err("A ceiling plan is made from the ceiling drawn in a section or elevation".into());
    }
    if view.placement.is_none() {
        return Err("This view is not placed, so its heights are not known: place it first (PLACEVIEW)".into());
    }
    Ok(())
}

/// The nearest level line of `view_id` within `reach` of `at`.
fn ceiling_line(dp: &DrawingProject, view_id: Id, at: Point2, reach: f64) -> std::result::Result<CeilingLine, String> {
    let view = dp.view(view_id).ok_or("No such view")?;
    let near: Vec<(Id, ResolvedSegment, f64)> = segments_of(dp, view_id, None)
        .into_iter()
        .map(|(id, seg)| {
            let distance = closest_point_on_segment(&seg, at).distance;
            (id, seg, distance)
        })
        .filter(|(_, _, distance)| *distance <= reach)
        .collect();
    if near.is_empty() {
        return Err(NO_LINE.into());
    }
    near.iter()
        .filter_map(|(id, seg, distance)| Some((CeilingLine { entity_id: *id, segment_index: seg.index, z: level_height(&view, seg)? }, *distance)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(line, _)| line)
        .ok_or_else(|| NOT_LEVEL.into())
}

/// The first placed plan, no ceiling plan, on the level with the highest floor below `z` that has one.
fn floor_plan_below(doc: &LambDocument, z: f64) -> Option<FloorPlan> {
    let mut best: Option<(f64, FloorPlan)> = None;
    for v in &doc.views {
        let AnyView::Plan(PlanView { id, name, placement: Some(Placement::Plan { level_id, transform, .. }), .. }) = v else { continue };
        let Some(floor) = doc.levels.iter().find(|l| l.id == *level_id).map(|l| l.floor_elevation.value) else { continue };
        let below = floor < z - TOLERANCE.coincidence_mm;
        if below && !doc.is_ceiling_plan(*id) && best.as_ref().is_none_or(|(f, _)| floor > *f) {
            best = Some((floor, FloorPlan { level_id: *level_id, name: name.clone(), transform: *transform }));
        }
    }
    best.map(|(_, plan)| plan)
}

/// `<floor plan> Ceiling`, with ` 2`, ` 3`, … when a view, shown or hidden, has that name.
fn default_name(doc: &LambDocument, floor_plan: &str) -> String {
    let base = format!("{floor_plan} Ceiling");
    let taken = |name: &str| doc.views.iter().chain(doc.hidden_views.iter().map(|h| &h.view)).any(|v| v.name() == name);
    if !taken(&base) {
        return base;
    }
    (2..).map(|k| format!("{base} {k}")).find(|c| !taken(c)).unwrap_or(base)
}

/// NEWCEILINGPLAN. See the module doc; `reach` (mm, default 1) is how near a line `at` must be.
pub(crate) fn newceilingplan(s: &mut Session, p: &Value) -> Result<Value> {
    let view = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other(NEEDS_VIEW))?,
        Some(x) => id_value(x).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?,
    };
    let at = point_param(CMD, p, "at")?;
    let tied = match p.get("planViewId") {
        None | Some(Value::Null) => None,
        Some(x) => Some(id_value(x).ok_or_else(|| bad(CMD, "`planViewId` must be a view id"))?),
    };
    let given = match p.get("name").filter(|v| !v.is_null()) {
        None => "",
        Some(v) => v.as_str().ok_or_else(|| bad(CMD, "`name` must be a string"))?.trim(),
    };
    let reach = p.get("reach").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0).unwrap_or(TYPED_REACH_MM);
    // Everything that can refuse is read before the drawing is touched, so a refusal leaves no undo step.
    let (line, floor, name) = {
        let dp = DrawingProject::new(s.doc()?).map_err(other)?;
        check_view(&dp, view).map_err(other)?;
        let line = ceiling_line(&dp, view, at, reach).map_err(other)?;
        let floor = floor_plan_below(dp.document(), line.z).ok_or_else(|| other(NO_FLOOR))?;
        let name = if given.is_empty() { default_name(dp.document(), &floor.name) } else { given.to_owned() };
        (line, floor, name)
    };
    if let Some(plan) = tied {
        return tie(s, plan, &line, floor.level_id);
    }
    let placement = Placement::Plan { level_id: floor.level_id, cut_elevation: line.z, transform: floor.transform };
    let plan = AnyView::Plan(PlanView { id: Id(0), name: name.clone(), entities: Vec::new(), placement: Some(placement) });
    let d = s.doc_mut()?;
    let id = create_view(d, plan).map_err(other)?;
    let mut doc = read_document(d).map_err(other)?;
    doc.ceiling_plans.push(CeilingPlanRecord { view: id, entity_id: line.entity_id, segment_index: line.segment_index });
    write_document(d, &doc).map_err(other)?;
    enter_space(s, Space::Block(view_block_name(id)))?;
    s.echo(format!("Ceiling plan \"{name}\" created at {} (view {}).", signed_mm(line.z), id.0));
    Ok(json!({ "viewId": id.0, "levelId": floor.level_id.0 }))
}

/// NEWCEILINGPLAN `{planViewId}`: ceiling plan `plan` stands at `line` from now on, on level `level_id`.
/// Its transform stays, so what is drawn in it stays over the same place.
fn tie(s: &mut Session, plan: Id, line: &CeilingLine, level_id: Id) -> Result<Value> {
    let before = s.doc()?.clone();
    let mut doc = read_document(&before).map_err(other)?;
    if !doc.is_ceiling_plan(plan) {
        return Err(other(format!("View {} is not a ceiling plan", plan.0)));
    }
    let mut name = String::new();
    for v in &mut doc.views {
        if let AnyView::Plan(PlanView { id, name: named, placement: Some(Placement::Plan { level_id: level, .. }), .. }) = v
            && *id == plan
        {
            *level = level_id;
            name.clone_from(named);
        }
    }
    for c in doc.ceiling_plans.iter_mut().filter(|c| c.view == plan) {
        c.entity_id = line.entity_id;
        c.segment_index = line.segment_index;
    }
    let mut after = before.clone();
    write_document(&mut after, &doc).map_err(other)?;
    follow(&before, &mut after, &[]).map_err(other)?;
    *s.doc_mut()? = after;
    s.echo(format!("Ceiling plan \"{name}\" stands at {}.", signed_mm(line.z)));
    Ok(json!({ "viewId": plan.0, "levelId": level_id.0 }))
}

// ---------------- following the ceiling line ----------------

/// The `segment_index` of a record whose line is there without the segment it named: no line has it.
const NO_SEGMENT: usize = 0xFFFF_FFFF;
/// A plan's cut this near its line's height, in mm, is at it.
const SAME_HEIGHT_MM: f64 = 1e-6;

/// Whether `d` has a ceiling plan, without parsing its document.
fn has_ceiling_plans(d: &Drawing) -> bool {
    d.ext.get(EXT_KEY).is_some_and(|slot| slot.get("ceilingPlans").is_some())
}

fn line_of(d: &Drawing, id: Id) -> Option<Polyline2> {
    polyline_of(d.entity(Handle(id.0))?).ok().flatten()
}

/// The view, shown or hidden, whose block in `d` holds `id`.
fn view_holding<'v>(d: &Drawing, doc: &'v LambDocument, id: Id) -> Option<&'v AnyView> {
    let mut views = doc.views.iter().chain(doc.hidden_views.iter().map(|h| &h.view));
    views.find(|v| d.block(&view_block_name(v.id())).is_some_and(|b| b.entities.contains(Handle(id.0))))
}

/// The height of `record`'s line and the name of the view it is drawn in. `None` when the line is gone
/// or no longer level, or its view is not placed.
fn standing(d: &Drawing, doc: &LambDocument, record: &CeilingPlanRecord) -> Option<(f64, String)> {
    let holder = view_holding(d, doc, record.entity_id)?;
    let view = view_ref(holder);
    if view.kind != ViewKind::Vertical || view.placement.is_none() {
        return None;
    }
    let seg = resolved_segments(&line_of(d, record.entity_id)?).into_iter().nth(record.segment_index)?;
    Some((level_height(&view, &seg)?, holder.name().to_owned()))
}

/// Whether ceiling plan `plan`'s ceiling line is there, shown or hidden, and level.
pub(crate) fn line_stands(d: &Drawing, doc: &LambDocument, plan: Id) -> bool {
    doc.ceiling_plans.iter().any(|c| c.view == plan && standing(d, doc, c).is_some())
}

/// Why the cut of `plan` cannot be set by hand: it is a ceiling plan and its line stands.
pub(crate) fn held_cut(d: &Drawing, doc: &LambDocument, plan: Id) -> Option<String> {
    let record = doc.ceiling_plans.iter().find(|c| c.view == plan)?;
    let name = doc.views.iter().find(|v| v.id() == plan)?.name();
    let (_, section) = standing(d, doc, record)?;
    Some(format!("{name} stands at its ceiling: move the ceiling line in {section}"))
}

/// Whether straight `piece` lies along straight `old` and shares more than an end with it.
fn lies_on(old: &ResolvedSegment, piece: &ResolvedSegment) -> bool {
    let (dx, dy) = (old.to.x - old.from.x, old.to.y - old.from.y);
    let len = dx.hypot(dy);
    if is_arc(old.bulge) || is_arc(piece.bulge) || len <= TOLERANCE.coincidence_mm {
        return false;
    }
    let off = |p: Point2| ((p.x - old.from.x) * dy - (p.y - old.from.y) * dx).abs() / len;
    let on_line = off(piece.from).max(off(piece.to)) <= TOLERANCE.coincidence_mm;
    on_line && closest_point_on_segment(piece, point_at_param(old, 0.5)).distance < len / 2.0 - TOLERANCE.coincidence_mm
}

/// The line and segment `record` names once a command has turned `before` into `after`. A line moved or
/// stretched keeps its segments' places. When the command added, removed or re-ordered vertices, or
/// replaced the line (TRIM, BREAK, JOIN, EXPLODE), it is the piece in the same view that lies on the old
/// segment, the nearest to its middle. With none, a line that is gone keeps its record, so undo ties it
/// again, and one that is still there gets [`NO_SEGMENT`], so another of its segments is never taken for the ceiling.
fn kept_segment(before: &Drawing, after: &Drawing, doc: &LambDocument, record: &CeilingPlanRecord) -> (Id, usize) {
    let id = record.entity_id;
    let same = (id, record.segment_index);
    let Some(was) = line_of(before, id) else { return same };
    let now = line_of(after, id);
    if now.as_ref().is_some_and(|now| *now == was || (now.segments.len() == was.segments.len() && !is_reordered(&was, now))) {
        return same;
    }
    let Some(old) = resolved_segments(&was).into_iter().nth(record.segment_index) else { return same };
    let mut pieces: Vec<(Id, ResolvedSegment)> = now.iter().flat_map(resolved_segments).map(|seg| (id, seg)).collect();
    if let Some(block) = view_holding(before, doc, id).and_then(|v| after.block(&view_block_name(v.id()))) {
        let edited = block.entities.iter().filter(|e| e.handle.0 != id.0 && before.entity(e.handle).is_none_or(|b| !Arc::ptr_eq(b, e)));
        for e in edited {
            let segments = polyline_of(e).ok().flatten().map(|p| resolved_segments(&p)).unwrap_or_default();
            pieces.extend(segments.into_iter().map(|seg| (Id(e.handle.0), seg)));
        }
    }
    let middle = point_at_param(&old, 0.5);
    let away = |seg: &ResolvedSegment| closest_point_on_segment(seg, middle).distance;
    let nearest = pieces.iter().filter(|(_, seg)| lies_on(&old, seg)).min_by(|a, b| away(&a.1).total_cmp(&away(&b.1)));
    match nearest {
        Some((piece, seg)) => (*piece, seg.index),
        None if now.is_some() => (id, NO_SEGMENT),
        None => same,
    }
}

/// Puts each shown ceiling plan of `after` at the height its line has there, and takes the lines drawn
/// in it that are linked to leaning walls along ([`carry_lines`]). `before` is the drawing the command
/// began with and `travel_set` its selection's. Returns what to echo; `None` when nothing was written.
fn follow(before: &Drawing, after: &mut Drawing, travel_set: &[Id]) -> std::result::Result<Option<Vec<String>>, SchemaError> {
    if !has_ceiling_plans(after) {
        return Ok(None);
    }
    let mut doc = read_document(after)?;
    let mut retied = false;
    let mut records = doc.ceiling_plans.clone();
    for c in &mut records {
        let (entity_id, segment_index) = kept_segment(before, after, &doc, c);
        retied |= (entity_id, segment_index) != (c.entity_id, c.segment_index);
        c.entity_id = entity_id;
        c.segment_index = segment_index;
    }
    let heights: Vec<(Id, f64)> = records.iter().filter_map(|c| Some((c.view, standing(after, &doc, c)?.0))).collect();
    doc.ceiling_plans = records;
    let (mut moved, mut said) = (Vec::new(), Vec::new());
    for v in &mut doc.views {
        let AnyView::Plan(PlanView { id, name, placement: Some(Placement::Plan { cut_elevation, .. }), .. }) = v else { continue };
        let Some((_, z)) = heights.iter().find(|(plan, _)| plan == id) else { continue };
        if (*cut_elevation - z).abs() > SAME_HEIGHT_MM {
            *cut_elevation = *z;
            moved.push(*id);
            said.push(format!("Ceiling plan \"{name}\" moved with its ceiling to {}.", signed_mm(*z)));
        }
    }
    if !retied && moved.is_empty() {
        return Ok(None);
    }
    write_document(after, &doc)?;
    if !moved.is_empty() {
        carry_lines(before, after, &moved, travel_set)?;
    }
    Ok(Some(said))
}

/// A line of a ceiling plan to be taken to where the wall it is linked to stands at the plan's new height.
struct Carried {
    link: Id,
    wall: (Id, usize),
    line: (Id, usize),
    /// The command changed the wall too.
    led: bool,
}

/// `link` as one that carries `line`, drawn in one of `plans`, along the face of `wall`. Only a straight
/// leaning wall does, where it reaches the plan's height: an upright one is where it was, and past a
/// wall's end nothing says where it would be. A wall the command itself changed carries only when
/// `link` is in the travel set, as link upkeep has it; a line the command changed stays as drawn.
fn carried_by(
    p: &DrawingProject,
    before: &Drawing,
    plans: &[Id],
    travel_set: &[Id],
    link: Id,
    (wall, line): (&LinkAnchor, &LinkAnchor),
) -> Option<Carried> {
    let drawn = p.entity(line.entity_id).filter(|e| plans.contains(&e.view_id))?;
    let Some(Placement::Plan { cut_elevation, .. }) = p.view(drawn.view_id)?.placement else { return None };
    let face = p.entity(wall.entity_id)?;
    let view = p.view(face.view_id).filter(|v| v.kind == ViewKind::Vertical)?;
    let seg = resolved_segments(face.polyline.as_deref()?).into_iter().nth(wall.segment_index)?;
    let (a, b) = (vertical_local_to_uz(&view, seg.from), vertical_local_to_uz(&view, seg.to));
    let tol = TOLERANCE.coincidence_mm;
    let leans = !is_arc(seg.bulge) && (b.u - a.u).abs() > SAME_HEIGHT_MM && (b.z - a.z).abs() > tol;
    let reaches = (a.z.min(b.z) - tol..=a.z.max(b.z) + tol).contains(cut_elevation);
    let led = line_of(before, wall.entity_id).as_ref() != face.polyline.as_deref();
    let as_drawn = line_of(before, line.entity_id).as_ref() == drawn.polyline.as_deref();
    (leans && reaches && as_drawn && (!led || travel_set.contains(&link))).then_some(Carried {
        link,
        wall: (wall.entity_id, wall.segment_index),
        line: (line.entity_id, line.segment_index),
        led,
    })
}

/// Moves the lines drawn in `plans`, whose cuts are already at their new heights, onto the leaning walls
/// they are linked to, and seats those links there. Lines of other views never move.
fn carry_lines(before: &Drawing, after: &mut Drawing, plans: &[Id], travel_set: &[Id]) -> std::result::Result<(), SchemaError> {
    let walk = {
        let p = DrawingProject::new(after)?;
        let mut all: Vec<Carried> = p
            .links()
            .flat_map(|l| [(l.id, (&l.a, &l.b)), (l.id, (&l.b, &l.a))])
            .filter_map(|(link, ends)| carried_by(&p, before, plans, travel_set, link, ends))
            .collect();
        // Where one section's wall moved, another section's is still to follow it.
        let led: BTreeSet<(Id, usize)> = all.iter().filter(|c| c.led).map(|c| c.line).collect();
        all.retain(|c| c.led || !led.contains(&c.line));
        let walls: BTreeSet<(Id, usize)> = all.iter().map(|c| c.wall).collect();
        let walls: Vec<(Id, usize)> = walls.into_iter().collect();
        travel_turned_faces(&p, &[], &walls, |link| all.iter().any(|c| c.link == link), |id| !all.iter().any(|c| c.line.0 == id))
    };
    apply_travels(after, &walk.moved)
}

/// The after-command observer: a ceiling plan is at its ceiling when the command that moved the ceiling
/// ends. It runs before [`crate::maintain::link_observer`], so link upkeep sees the new cut.
pub(crate) fn ceiling_observer(s: &mut Session, before: &Arc<Drawing>) {
    let Ok(current) = s.doc() else { return };
    if !has_ceiling_plans(current) {
        return;
    }
    let mut after = current.clone();
    let travel_set: Vec<Id> = s.travel().into_iter().map(Id).collect();
    match follow(before, &mut after, &travel_set) {
        Ok(None) => {}
        Ok(Some(said)) => {
            if let Ok(d) = s.doc_mut() {
                *d = after;
            }
            for line in said {
                s.echo(line);
            }
        }
        Err(e) => s.echo(format!("LAMB ceiling plans: {e}")),
    }
}

/// [`follow`] once more for a ceiling line that link upkeep itself carried (a link from a crossing
/// section), with the upkeep the new cut asks for. Nothing travels in it, so it ends here. Returns what to echo.
pub(crate) fn follow_carried(after: &mut Drawing) -> std::result::Result<Vec<String>, SchemaError> {
    let mut next = after.clone();
    let Some(mut said) = follow(after, &mut next, &[])? else { return Ok(Vec::new()) };
    said.extend(maintain_links(after, &mut next, &now(), &[])?.links_line(None));
    *after = next;
    Ok(said)
}

/// NEWCEILINGPLAN in the edited section or elevation: one pick.
struct NewCeilingPlan;

impl Interactive for NewCeilingPlan {
    fn name(&self) -> &'static str {
        CMD
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        // The pick box finds the line, so no object snap.
        Prompt { picks_one: true, ..Prompt::new("Pick the ceiling's surface in this section", Accept::POINT) }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo("NEWCEILINGPLAN: makes a ceiling plan at the height of the ceiling drawn in this section.");
        let refusal = match edited_view(s) {
            None => Some(NEEDS_VIEW.to_owned()),
            Some(view) => check_view(&DrawingProject::new(s.doc()?).map_err(other)?, view).err(),
        };
        Ok(match refusal {
            None => Step::Continue,
            Some(e) => {
                s.echo(e);
                Step::Done
            }
        })
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let p = match i {
            Input::Point(p) => p,
            Input::Cancel | Input::Enter => return Ok(Step::Cancel),
            _ => return Ok(Step::Continue),
        };
        let params = json!({ "at": { "x": p.x, "y": p.y }, "reach": pick_aperture(s).max(TYPED_REACH_MM) });
        match newceilingplan(s, &params) {
            Ok(_) => Ok(Step::Done),
            Err(e) => {
                s.echo(e.to_string());
                Ok(Step::Continue)
            }
        }
    }
}

pub(crate) fn newceilingplan_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewCeilingPlan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::layer;
    use cadcraft_geom::Vec2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    const GROUND: Transform2D = Transform2D { origin_x: 1000.0, origin_y: 500.0, rotation: 0.25 };
    const UPPER: Transform2D = Transform2D { origin_x: -200.0, origin_y: 300.0, rotation: -0.5 };

    struct Fx {
        s: Session,
        ground: Id,
        upper: Id,
        sec: Id,
        /// The ceilings' lines at 2700 and 5400.
        ceilings: [Id; 2],
    }

    fn view_id(r: &Value) -> T<Id> {
        Ok(Id(r["viewId"].as_u64().ok_or("no view id")?))
    }

    fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> T<Id> {
        let r = s.execute("line", &json!({ "points": [a, b] }))?;
        Ok(Id(Handle::parse_hex(r["handles"][0].as_str().ok_or("no handle")?).ok_or("bad handle")?.0))
    }

    fn place(s: &mut Session, view: Id, level: Id, cut: f64, t: Transform2D) -> R {
        let t = json!({ "originX": t.origin_x, "originY": t.origin_y, "rotation": t.rotation });
        s.execute("placeview", &json!({ "viewId": view.0, "kind": "plan", "levelId": level.0, "cutElevation": cut, "transform": t }))?;
        Ok(())
    }

    /// `Ground Floor` at 0 and `Upper` at 3000, each moved and turned, and section `A-A` along the
    /// ground plan's x axis, edited, whose local (x, y) is (u, z). Ceilings at 2700 and 5400 from
    /// x = 1500 to 5500. Observers installed.
    fn house() -> T<Fx> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let ground = view_id(&s.execute("lambproject", &json!({}))?)?;
        let first = read_document(s.doc()?)?.levels.first().ok_or("no level")?.id;
        s.execute("unplaceview", &json!({ "viewId": ground.0 }))?;
        place(&mut s, ground, first, 1200.0, GROUND)?;
        let r = s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000 }))?;
        let second = Id(r["levelId"].as_u64().ok_or("no level id")?);
        let upper = view_id(&s.execute("newplan", &json!({ "name": "Upper" }))?)?;
        place(&mut s, upper, second, 4200.0, UPPER)?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let cut = json!({ "name": "A-A", "hostViewId": ground.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 6000, "y": 0} });
        let sec = view_id(&s.execute("newsectionline", &cut)?)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        layer(&mut s, "CEILING")?;
        let ceilings = [line(&mut s, [1500.0, 2700.0], [5500.0, 2700.0])?, line(&mut s, [1500.0, 5400.0], [5500.0, 5400.0])?];
        Ok(Fx { s, ground, upper, sec, ceilings })
    }

    fn make(s: &mut Session, sec: Id, x: f64, y: f64) -> Result<Value> {
        s.execute(CMD, &json!({ "viewId": sec.0, "at": {"x": x, "y": y} }))
    }

    fn doc(s: &Session) -> T<LambDocument> {
        Ok(read_document(s.doc()?)?)
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    /// A placed plan's name, level, cut elevation and transform.
    fn placed(s: &Session, id: Id) -> T<(String, Id, f64, Transform2D)> {
        match doc(s)?.views.into_iter().find(|v| v.id() == id) {
            Some(AnyView::Plan(PlanView { name, placement: Some(Placement::Plan { level_id, cut_elevation, transform }), .. })) => {
                Ok((name, level_id, cut_elevation, transform))
            }
            _ => Err("not a placed plan".into()),
        }
    }

    fn refused(r: Result<Value>, why: &str) -> R {
        let e = r.err().ok_or("no refusal")?.to_string();
        assert!(e.contains(why), "{e}");
        Ok(())
    }

    #[test]
    fn each_ceiling_makes_a_plan_at_its_height_over_the_floor_plan_under_it() -> R {
        let Fx { mut s, ground, upper, sec, ceilings } = house()?;
        let levels = doc(&s)?.levels.len();
        let made = [(2700.0, ground, "Ground Floor Ceiling", GROUND), (5400.0, upper, "Upper Ceiling", UPPER)];
        for ((z, under, name, t), entity_id) in made.into_iter().zip(ceilings) {
            let r = make(&mut s, sec, 3000.0, z)?;
            let id = view_id(&r)?;
            let (got, level, cut, transform) = placed(&s, id)?;
            assert_eq!((got.as_str(), level, transform), (name, placed(&s, under)?.1, t));
            assert!((cut - z).abs() < 1e-9, "{cut}");
            assert_eq!(r["levelId"], json!(level.0));
            assert_eq!(edited_view(&s), Some(id), "the new plan is open");
            let doc = doc(&s)?;
            assert!(doc.is_ceiling_plan(id) && !doc.is_ceiling_plan(under));
            assert_eq!(doc.ceiling_plans.last(), Some(&CeilingPlanRecord { view: id, entity_id, segment_index: 0 }));
            assert!(s.doc()?.block(&view_block_name(id)).is_some_and(|b| b.entities.is_empty()), "no lines are inferred into it");
        }
        // A second one is over the floor plan too, not over the first ceiling plan.
        let again = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let (name, _, _, transform) = placed(&s, again)?;
        assert_eq!((name.as_str(), transform), ("Ground Floor Ceiling 2", GROUND));
        let named = s.execute(CMD, &json!({ "viewId": sec.0, "at": {"x": 3000, "y": 2700.5}, "name": "RCP" }))?;
        assert_eq!(placed(&s, view_id(&named)?)?.0, "RCP");
        assert_eq!(doc(&s)?.levels.len(), levels, "no level is made");
        Ok(())
    }

    #[test]
    fn it_refuses_what_is_no_level_ceiling_over_a_floor_plan() -> R {
        let Fx { mut s, ground, sec, .. } = house()?;
        line(&mut s, [7000.0, 0.0], [7000.0, 2500.0])?;
        line(&mut s, [8000.0, 2000.0], [9000.0, 2100.0])?;
        // Half a circle, its top at (11000, 1500).
        s.execute("arc", &json!({ "center": [11000, 1000], "radius": 500, "start": 0, "end": 180 }))?;
        line(&mut s, [0.0, -300.0], [5000.0, -300.0])?;
        line(&mut s, [0.0, 0.0], [5000.0, 0.0])?;
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        for (x, y) in [(7000.0, 1200.0), (8500.0, 2050.0), (11000.0, 1500.0)] {
            refused(make(&mut s, sec, x, y), NOT_LEVEL)?;
        }
        refused(make(&mut s, sec, 3000.0, 2000.0), NO_LINE)?;
        refused(make(&mut s, sec, 3000.0, 2701.5), NO_LINE)?;
        for y in [-300.0, 0.0] {
            refused(make(&mut s, sec, 2500.0, y), NO_FLOOR)?;
        }
        refused(make(&mut s, ground, 0.0, 0.0), "section or elevation")?;
        refused(make(&mut s, Id(999_999), 0.0, 0.0), "No such view")?;
        assert_eq!((undo_len(&s)?, doc(&s)?), (n, before), "refusals leave no undo step");

        s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
        refused(make(&mut s, sec, 3000.0, 2700.0), "not placed")?;
        Ok(())
    }

    fn move_line(s: &mut Session, view: Id, id: Id, by: [f64; 2], carry: bool) -> R {
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("move", &json!({ "handles": [Handle(id.0).hex()], "delta": by, "carryLinks": carry }))?;
        Ok(())
    }

    fn cut(s: &Session, plan: Id) -> T<f64> {
        Ok(placed(s, plan)?.2)
    }

    fn points(s: &Session, id: Id) -> T<Vec<[f64; 2]>> {
        let p = line_of(s.doc()?, id).ok_or("no line")?;
        Ok(std::iter::once(p.start).chain(p.segments.iter().map(|g| g.to)).map(|q| [q.x, q.y]).collect())
    }

    fn at(s: &Session, id: Id, want: &[[f64; 2]]) -> R {
        let got = points(s, id)?;
        let near = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g[0] - w[0]).hypot(g[1] - w[1]) < 1e-6);
        assert!(near, "{got:?} is not {want:?}");
        Ok(())
    }

    /// Each refusal says the ceiling is to be moved in A-A, and leaves no undo step.
    fn cut_is_held(s: &mut Session, plan: Id) -> R {
        let (n, before) = (undo_len(s)?, doc(s)?);
        let why = "Ground Floor Ceiling stands at its ceiling: move the ceiling line in A-A";
        refused(s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 2500 })), why)?;
        refused(s.execute("viewprops", &json!({ "mode": "cutElevation", "viewId": plan.0, "cutElevation": 2500 })), why)?;
        assert_eq!((undo_len(s)?, doc(s)?), (n, before));
        Ok(())
    }

    #[test]
    fn the_plan_moves_with_its_ceiling_in_one_undo_step() -> R {
        let Fx { mut s, sec, ceilings: [low, high], .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        move_line(&mut s, sec, low, [0.0, 100.0], false)?;
        assert!((cut(&s, id)? - 2800.0).abs() < 1e-9);
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        s.undo()?;
        assert_eq!(doc(&s)?, before);
        at(&s, low, &[[1500.0, 2700.0], [5500.0, 2700.0]])?;
        s.redo()?;
        assert!((cut(&s, id)? - 2800.0).abs() < 1e-9);

        // Moved along itself, or another line moved: nothing of the project is written.
        let before = doc(&s)?;
        move_line(&mut s, sec, low, [50.0, 0.0], false)?;
        move_line(&mut s, sec, high, [0.0, 100.0], false)?;
        assert_eq!(doc(&s)?, before);
        Ok(())
    }

    #[test]
    fn an_unrelated_command_gives_the_follower_nothing_to_write() -> R {
        let Fx { mut s, sec, ceilings: [low, _], .. } = house()?;
        make(&mut s, sec, 3000.0, 2700.0)?;
        let before = s.doc()?.clone();
        let mut after = before.clone();
        assert_eq!(follow(&before, &mut after, &[])?, None);
        move_line(&mut s, sec, low, [50.0, 0.0], false)?;
        let mut after = s.doc()?.clone();
        assert_eq!(follow(&before, &mut after, &[])?, None);
        Ok(())
    }

    #[test]
    fn a_link_from_a_crossing_section_carries_ceiling_and_plan() -> R {
        let Fx { mut s, ground, sec, ceilings: [low, _], .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        // B-B crosses A-A at A-A's u = 3000 and its own u = 2000.
        let across = json!({ "name": "B-B", "hostViewId": ground.0, "cutFrom": {"x": 3000, "y": -2000}, "cutTo": {"x": 3000, "y": 2000}, "inferLines": false });
        let crossing = view_id(&s.execute("newsectionline", &across)?)?;
        s.execute("editview", &json!({ "viewId": crossing.0 }))?;
        layer(&mut s, "CEILING")?;
        let there = line(&mut s, [1000.0, 2700.0], [3000.0, 2700.0])?;
        assert_eq!(doc(&s)?.links.len(), 1, "the two sections' lines are linked");
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        move_line(&mut s, crossing, there, [0.0, 100.0], true)?;
        at(&s, low, &[[1500.0, 2800.0], [5500.0, 2800.0]])?;
        assert!((cut(&s, id)? - 2800.0).abs() < 1e-6);
        assert_eq!((undo_len(&s)?, doc(&s)?.links.len()), (n + 1, 1));
        s.undo()?;
        assert_eq!(doc(&s)?, before);
        at(&s, low, &[[1500.0, 2700.0], [5500.0, 2700.0]])
    }

    #[test]
    fn a_line_linked_to_a_leaning_wall_goes_where_the_wall_stands_at_the_new_height() -> R {
        let Fx { mut s, sec, ceilings: [low, _], .. } = house()?;
        layer(&mut s, "WALL-EXT")?;
        // 1 in 5: at u = 1540 at 2700 and at u = 1560 at 2800. Its top is at 3000.
        let wall = line(&mut s, [1000.0, 0.0], [1600.0, 3000.0])?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let drawn = line(&mut s, [1540.0, -500.0], [1540.0, 500.0])?;
        let links = doc(&s)?.links;
        let [link] = &links[..] else { return Err(format!("not one link: {links:?}").into()) };
        assert!([link.a.entity_id, link.b.entity_id].contains(&wall));
        move_line(&mut s, sec, low, [0.0, 100.0], false)?;
        at(&s, drawn, &[[1560.0, -500.0], [1560.0, 500.0]])?;
        at(&s, wall, &[[1000.0, 0.0], [1600.0, 3000.0]])?;
        assert_eq!(doc(&s)?.links.iter().map(|l| l.id).collect::<Vec<_>>(), [link.id], "the same link");
        s.undo()?;
        at(&s, drawn, &[[1540.0, -500.0], [1540.0, 500.0]])?;
        assert_eq!((cut(&s, id)?, doc(&s)?.links), (2700.0, links));

        // Above the wall's top nothing says where the wall is: the line stays and is no longer linked.
        move_line(&mut s, sec, low, [0.0, 400.0], false)?;
        assert!((cut(&s, id)? - 3100.0).abs() < 1e-9);
        at(&s, drawn, &[[1540.0, -500.0], [1540.0, 500.0]])?;
        assert!(doc(&s)?.links.is_empty());
        Ok(())
    }

    #[test]
    fn a_tilted_ceiling_leaves_the_cut_until_it_is_level_again() -> R {
        let Fx { mut s, sec, ceilings: [low, _], .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        cut_is_held(&mut s, id)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let rotate = |deg: f64| json!({ "handles": [Handle(low.0).hex()], "base": [1500, 2700], "angle": deg });
        s.execute("rotate", &rotate(10.0))?;
        assert_eq!(cut(&s, id)?, 2700.0);
        assert!(doc(&s)?.is_ceiling_plan(id));
        s.execute("cutline", &json!({ "planViewId": id.0, "elevation": 2500 }))?;
        assert_eq!(cut(&s, id)?, 2500.0, "set by hand while no level line holds it");
        s.execute("rotate", &rotate(-10.0))?;
        assert!((cut(&s, id)? - 2700.0).abs() < 1e-6, "level again, it is tied again");
        cut_is_held(&mut s, id)
    }

    #[test]
    fn a_plan_whose_ceiling_is_erased_is_tied_to_another_line() -> R {
        let Fx { mut s, ground, upper, sec, ceilings: [low, high] } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("erase", &json!({ "handles": [Handle(low.0).hex()] }))?;
        assert_eq!(cut(&s, id)?, 2700.0);
        s.execute("cutline", &json!({ "planViewId": id.0, "elevation": 2500 }))?;
        assert_eq!(cut(&s, id)?, 2500.0);

        line(&mut s, [7000.0, 0.0], [7000.0, 2500.0])?;
        let lower = line(&mut s, [1500.0, 2600.0], [5500.0, 2600.0])?;
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        let tie =
            |s: &mut Session, plan: Id, x: f64, y: f64| s.execute(CMD, &json!({ "planViewId": plan.0, "viewId": sec.0, "at": {"x": x, "y": y} }));
        refused(tie(&mut s, ground, 3000.0, 2600.0), "is not a ceiling plan")?;
        refused(tie(&mut s, id, 3000.0, 2000.0), NO_LINE)?;
        refused(tie(&mut s, id, 7000.0, 1200.0), NOT_LEVEL)?;
        assert_eq!((undo_len(&s)?, doc(&s)?), (n, before), "refusals leave no undo step");

        let r = tie(&mut s, id, 3000.0, 2600.0)?;
        assert_eq!(view_id(&r)?, id);
        assert_eq!((undo_len(&s)?, edited_view(&s)), (n + 1, Some(sec)), "one step, and the section stays open");
        assert!((cut(&s, id)? - 2600.0).abs() < 1e-9);
        assert_eq!(doc(&s)?.ceiling_plans, [CeilingPlanRecord { view: id, entity_id: lower, segment_index: 0 }]);
        move_line(&mut s, sec, lower, [0.0, -50.0], false)?;
        assert!((cut(&s, id)? - 2550.0).abs() < 1e-9);

        // The ceiling over the floor above puts it on that floor's level, over the same place.
        tie(&mut s, id, 3000.0, 5400.0)?;
        let (_, level, z, transform) = placed(&s, id)?;
        assert_eq!((level, transform), (placed(&s, upper)?.1, GROUND));
        assert!((z - 5400.0).abs() < 1e-9);
        assert_eq!(doc(&s)?.ceiling_plans.first().map(|c| c.entity_id), Some(high));
        Ok(())
    }

    #[test]
    fn hiding_the_section_or_the_plan_keeps_them_tied() -> R {
        let Fx { mut s, sec, ceilings: [low, _], .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        s.execute("hideview", &json!({ "viewId": sec.0 }))?;
        cut_is_held(&mut s, id)?;
        s.execute("unhideview", &json!({ "viewId": sec.0 }))?;

        s.execute("hideview", &json!({ "viewId": id.0 }))?;
        move_line(&mut s, sec, low, [0.0, 100.0], false)?;
        s.execute("unhideview", &json!({ "viewId": id.0 }))?;
        assert!((cut(&s, id)? - 2800.0).abs() < 1e-9, "it catches up when it is shown");
        Ok(())
    }

    #[test]
    fn a_vertex_added_to_the_section_keeps_the_plan_at_its_own_segment() -> R {
        let Fx { mut s, sec, .. } = house()?;
        // Up, over and down: the ceiling at 2400 is segment 1.
        let room = json!({ "vertices": [[7000, 0], [7000, 2400], [9000, 2400], [9000, 300], [7500, 300]] });
        let r = s.execute("pline", &room)?;
        let h = r["handle"].as_str().ok_or("no handle")?.to_owned();
        let room = Id(Handle::parse_hex(&h).ok_or("bad handle")?.0);
        let id = view_id(&make(&mut s, sec, 8000.0, 2400.0)?)?;
        assert_eq!(doc(&s)?.ceiling_plans, [CeilingPlanRecord { view: id, entity_id: room, segment_index: 1 }]);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("pedit", &json!({ "handle": h, "option": "vertex", "action": "insert", "index": 0, "to": [7000, 1000] }))?;
        assert_eq!(points(&s, room)?.len(), 6);
        assert_eq!(doc(&s)?.ceiling_plans, [CeilingPlanRecord { view: id, entity_id: room, segment_index: 2 }]);
        assert_eq!(cut(&s, id)?, 2400.0);
        Ok(())
    }

    #[test]
    fn a_ceiling_plan_refuses_section_and_elevation_lines() -> R {
        let Fx { mut s, sec, .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        for cmd in ["newsectionline", "newelevationline"] {
            let p = json!({ "name": "C-C", "hostViewId": id.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 1000} });
            refused(s.execute(cmd, &p), CEILING_HOST)?;
            s.log.clear();
            s.start(cmd)?;
            assert!(s.running.is_none(), "{cmd} refused at once");
            assert!(s.log.iter().any(|l| l == CEILING_HOST), "{:?}", s.log);
        }
        assert_eq!((undo_len(&s)?, doc(&s)?), (n, before));
        Ok(())
    }

    #[test]
    fn undo_takes_plan_and_record_and_hiding_keeps_it_a_ceiling_plan() -> R {
        let Fx { mut s, sec, .. } = house()?;
        let (n, before) = (undo_len(&s)?, doc(&s)?);
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        s.undo()?;
        assert_eq!(doc(&s)?, before, "plan and record gone");
        s.redo()?;
        assert!(doc(&s)?.is_ceiling_plan(id));

        s.execute("hideview", &json!({ "viewId": id.0 }))?;
        s.execute("unhideview", &json!({ "viewId": id.0 }))?;
        assert!(doc(&s)?.is_ceiling_plan(id), "shown again it still is one");

        let copy = view_id(&s.execute("duplicateview", &json!({ "viewId": id.0 }))?)?;
        let level = placed(&s, id)?.1;
        place(&mut s, copy, level, 2700.0, GROUND)?;
        assert!(!doc(&s)?.is_ceiling_plan(copy), "a copy is an ordinary plan");

        s.execute("unplaceview", &json!({ "viewId": id.0 }))?;
        assert!(doc(&s)?.ceiling_plans.is_empty());
        s.undo()?;
        assert!(doc(&s)?.is_ceiling_plan(id), "undo gives the ceiling plan back");
        s.redo()?;
        place(&mut s, id, level, 2700.0, GROUND)?;
        assert!(!doc(&s)?.is_ceiling_plan(id), "placed again it is an ordinary plan");
        Ok(())
    }

    #[test]
    fn moving_the_level_moves_the_floor_plan_and_not_the_ceiling() -> R {
        let Fx { mut s, ground, sec, .. } = house()?;
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let level = placed(&s, id)?.1;
        let r = s.execute("level", &json!({ "mode": "elevation", "levelId": level.0, "floorElevationMm": 100 }))?;
        assert_eq!(r["plans"], json!(1));
        assert!((placed(&s, ground)?.2 - 1300.0).abs() < 1e-9);
        assert!((placed(&s, id)?.2 - 2700.0).abs() < 1e-9, "the ceiling is where the section draws it");
        Ok(())
    }

    #[test]
    fn a_wall_drawn_in_it_links_to_the_sections_wall_at_the_ceiling() -> R {
        let Fx { mut s, sec, .. } = house()?;
        layer(&mut s, "WALL-EXT")?;
        let wall = line(&mut s, [1000.0, 0.0], [1000.0, 3000.0])?;
        make(&mut s, sec, 3000.0, 2700.0)?;
        // The section's u = 1000 is x = 1000 on the ground plan's x axis, and the ceiling plan lies over it.
        let drawn = line(&mut s, [1000.0, -500.0], [1000.0, 500.0])?;
        let links = doc(&s)?.links;
        let [l] = &links[..] else { return Err(format!("not one link: {links:?}").into()) };
        let (on_wall, on_plan) = if l.a.entity_id == wall { (&l.a, &l.b) } else { (&l.b, &l.a) };
        assert_eq!((on_wall.entity_id, on_plan.entity_id), (wall, drawn));
        assert!((on_wall.segment_param - 0.9).abs() < 1e-6, "2700 of 3000: {on_wall:?}");
        assert!((on_plan.segment_param - 0.5).abs() < 1e-6, "{on_plan:?}");
        Ok(())
    }

    #[test]
    fn a_round_trip_keeps_the_record_and_a_drawing_without_one_reads_as_none() -> R {
        let Fx { mut s, sec, .. } = house()?;
        let slot = s.doc()?.ext.get(EXT_KEY).ok_or("no LAMB slot")?;
        assert!(slot.get("ceilingPlans").is_none(), "nothing is written without one");
        assert!(doc(&s)?.ceiling_plans.is_empty());
        let id = view_id(&make(&mut s, sec, 3000.0, 2700.0)?)?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        let read = read_document(&back)?;
        assert_eq!(read.ceiling_plans, doc(&s)?.ceiling_plans);
        assert!(read.is_ceiling_plan(id));
        Ok(())
    }

    #[test]
    fn the_prompt_takes_the_line_in_the_pick_box_and_asks_again_after_a_miss() -> R {
        let Fx { mut s, ground, .. } = house()?;
        let prompt = |s: &Session| s.current_prompt().map(|p| p.display());
        let (n, views) = (undo_len(&s)?, doc(&s)?.views.len());
        s.start("ncp")?;
        assert_eq!(prompt(&s).as_deref(), Some("Pick the ceiling's surface in this section:"));
        s.input(Input::Point(Vec2::new(3000.0, 4000.0)))?;
        assert!(s.log.iter().any(|l| l.contains(NO_LINE)), "{:?}", s.log);
        assert!(prompt(&s).is_some(), "asked again");
        let off = 0.4 * pick_aperture(&s);
        s.input(Input::Point(Vec2::new(3000.0, 2700.0 + off)))?;
        assert!(prompt(&s).is_none(), "done");
        assert_eq!((undo_len(&s)?, doc(&s)?.views.len()), (n + 1, views + 1));
        let id = edited_view(&s).ok_or("no view open")?;
        assert!(doc(&s)?.is_ceiling_plan(id));
        assert!((placed(&s, id)?.2 - 2700.0).abs() < 1e-9, "the line's height, not the pick's");

        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        s.start(CMD)?;
        assert!(prompt(&s).is_none(), "a plan is refused at once");
        Ok(())
    }
}
