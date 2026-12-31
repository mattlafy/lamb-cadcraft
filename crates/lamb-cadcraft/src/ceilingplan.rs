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
//! - Interactive: `Pick the ceiling's surface in this section:`, within the pick box, asked again after a refusal.

use cadcraft_doc::Space;
use cadcraft_engine::cmd::curves::pick_aperture;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::derivation::projection::vertical_local_to_uz;
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::{Point2, Transform2D};
use lamb_core::model::{AnyView, Id, Placement, PlanView};
use serde_json::{Value, json};

use crate::annotations::signed_mm;
use crate::commands::{bad, edited_view, enter_space, id_value, other, point_param};
use crate::heightmarks::segments_of;
use crate::project::DrawingProject;
use crate::schema::{CeilingPlanRecord, LambDocument, read_document, view_block_name, write_document};
use crate::views::create_view;

const CMD: &str = "newceilingplan";
/// How near a line a typed point must be, in mm.
const TYPED_REACH_MM: f64 = 1.0;

const NEEDS_VIEW: &str = "NEWCEILINGPLAN needs a placed section or elevation: open one from the Views palette or with EDITVIEW.";
const NO_LINE: &str = "No line there: pick the ceiling drawn in the section";
const NOT_LEVEL: &str = "A ceiling plan needs a level ceiling line";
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
    use crate::schema::EXT_KEY;
    use cadcraft_doc::Handle;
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
