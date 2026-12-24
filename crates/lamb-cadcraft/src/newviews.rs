//! The view-creating commands that place a plan at a level, ported from the TS app
//! (`commandline/newPlanCommand.ts`, `commandline/oneClickViewCommands.ts`, backend
//! `command-engine/src/commands/views.ts`):
//!
//! - `newoffsetplan {mode:"offset"|"height", fromViewId, floorToFloorMm | floorElevationMm, name?,
//!   cutHeightMm?}` (`np`, LAMB ▸ New View ▸ New Offset Plan): a new level and a placed plan on it, a
//!   floor-to-floor distance above the from-plan's level or at an absolute floor elevation, with
//!   the from-plan's transform; then edit the new plan. In `height` mode `fromViewId` may be
//!   omitted: identity transform.
//!   A new level's order goes by its floor elevation ([`order_at`]).
//! - Interactive NEWPLAN (LAMB T507, the TS app's New Plan) is the same machine:
//!   `New plan [Offset/Height/Floating/Site] <Offset>` from the edited placed plan, else the first placed
//!   plan; `[Height/Floating/Site] <Height>` with none. Plans are placed by default; `Floating` asks a
//!   name and makes the old floating plan, and `Site` likewise a site plan (LAMB T813). Neither machine refuses for want of a placed plan.
//! - `newplanline {fromVerticalViewId, localPoint:{x,y}, name?, cutHeightMm?}` (`npln`, Plan Here):
//!   one point in a section or elevation gives a new level and plan at that point's absolute
//!   height, with the host plan's transform; the edit space stays where it is. A floating host plan
//!   is placed first; a floating section is built backwards — the new plan at the point's `y`,
//!   identity transform, then the section placed on it along local x (one undo step).
//! - NEWSECTIONLINE's one-click form in a placed section ([`perpendicular_cut`],
//!   [`vertical_preview`]): the branch itself lives in `commands.rs`'s machine.
//!
//! Both creating commands, and NEWSECTIONLINE and the rest of the family, take `inferLines?: bool`: the
//! new view starts with the lines the 3D implies in it, ghosted ([`crate::sweeps`]), for that call
//! only; else the user's setting, which the keyword `Infer` at their first prompt flips
//! ([`infer_keyword`], LAMB T611).
//!
//! Both creating commands return `{viewId, levelId}` and are one undo step. Unless given a name
//! (which names both), the level is `Level <n+1>` and the plan is named by storey
//! ([`default_plan_name`]): `Ground Floor`, `Second Floor`, … `11th Floor`, or `Basement` below
//! every level.

use std::sync::{Mutex, PoisonError};

use cadcraft_doc::{EntityKind, Line, Space};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step, units::parse_distance};
use cadcraft_geom::{Bounds2, Vec2};
use lamb_core::derivation::projection::{PerpendicularCutLine, perpendicular_cut_line_through, plan_placement_through};
use lamb_core::derivation::read::{ProjectRead, ViewKind};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::{IDENTITY_TRANSFORM, Point2, Transform2D};
use lamb_core::model::{Actor, AnyView, Id, Level, Placement, PlanView, VerticalIntent, authored_field, is_plan_view};
use serde_json::{Value, json};

use crate::commands::{bad, echo_created, edited_view, enter_space, id_value, name_input, newplan, next_name, other, point_param};
use crate::maintain::now;
use crate::project::DrawingProject;
use crate::schema::{LambDocument, read_document, view_block_name, write_document};
use crate::viewlife::{place_floating_plan, placeview};
use crate::views::create_view;

/// How far a one-click preview line runs past the view's drawn extents (TS `PREVIEW_MARGIN_MM`).
const PREVIEW_MARGIN_MM: f64 = 2000.0;
/// Half the span of a preview line in an empty view (TS `EMPTY_VIEW_SPAN_MM / 2`).
const EMPTY_HALF_SPAN_MM: f64 = 5000.0;
/// Length of a one-click perpendicular section's cut line (TS `CUT_LINE_LENGTH_MM`).
pub(crate) const CUT_LINE_LENGTH_MM: f64 = 20000.0;

/// What a new level-and-plan gets; without a name the level is `Level <levels + 1>` and the plan
/// [`default_plan_name`].
struct PlanSpec {
    name: Option<String>,
    floor: f64,
    cut_height: Option<f64>,
    transform: Transform2D,
}

/// TS `createLevelAndPlacedPlan`: the level and its placed plan, one undo step.
fn create_level_and_plan(s: &mut Session, spec: PlanSpec) -> Result<Value> {
    let doc = read_document(s.doc()?).map_err(other)?;
    let (level_name, name) = match spec.name {
        Some(n) => (n.clone(), n),
        None => (default_level_name(doc.levels.len()), default_plan_name(&doc, spec.floor)),
    };
    let order = order_at(&doc, spec.floor);
    let cut = spec.cut_height.unwrap_or(doc.defaults.default_cut_height_mm);
    let d = s.doc_mut()?;
    let level_id = Id(d.new_handle().0);
    let placement = Placement::Plan { level_id, cut_elevation: spec.floor + cut, transform: spec.transform };
    let plan = AnyView::Plan(PlanView { id: Id(0), name: name.clone(), entities: Vec::new(), placement: Some(placement) });
    let view_id = create_view(d, plan).map_err(other)?;
    let mut doc = read_document(d).map_err(other)?;
    let floor_elevation = authored_field(spec.floor, view_id, Actor::User { user_id: "local".into() }, &now());
    doc.levels.push(Level { id: level_id, name: level_name, order, floor_elevation });
    write_document(d, &doc).map_err(other)?;
    Ok(json!({ "viewId": view_id.0, "levelId": level_id.0 }))
}

/// The `order` of a new level at `floor` (LAMB T823): halfway between those of its neighbours by
/// floor elevation (a level at `floor` is below it), one past the largest with none above, one
/// before the smallest with none below, 0 with no levels.
fn order_at(doc: &LambDocument, floor: f64) -> f64 {
    let key = |l: &&Level| (l.floor_elevation.value, l.order);
    let by_height = |a: &&Level, b: &&Level| key(a).0.total_cmp(&key(b).0).then(key(a).1.total_cmp(&key(b).1));
    let below = doc.levels.iter().filter(|l| l.floor_elevation.value <= floor).max_by(by_height);
    let above = doc.levels.iter().filter(|l| l.floor_elevation.value > floor).min_by(by_height);
    let orders = doc.levels.iter().map(|l| l.order);
    match (below, above) {
        (Some(b), Some(a)) => (b.order + a.order) / 2.0,
        (_, None) => orders.reduce(f64::max).map_or(0.0, |m| m + 1.0),
        (None, _) => orders.reduce(f64::min).map_or(0.0, |m| m - 1.0),
    }
}

fn default_level_name(levels: usize) -> String {
    format!("Level {}", levels + 1)
}

/// A plan's default name by storey: `n` is one more than the levels whose floor is below `floor`;
/// `n == 1` is `Basement` when a level is above it, else `Ground Floor`; then `Second Floor` …
/// `Tenth Floor`, `11th Floor`, `21st Floor`. A name a view already has gets ` 2`, ` 3`, ….
pub(crate) fn default_plan_name(doc: &LambDocument, floor: f64) -> String {
    let tol = TOLERANCE.coincidence_mm;
    let n = 1 + doc.levels.iter().filter(|l| l.floor_elevation.value < floor - tol).count();
    let base = match n {
        1 if doc.levels.iter().any(|l| l.floor_elevation.value > floor + tol) => "Basement".to_owned(),
        1 => "Ground Floor".to_owned(),
        n => format!("{} Floor", storey_ordinal(n)),
    };
    let taken = |name: &str| doc.views.iter().any(|v| v.name() == name);
    if !taken(&base) {
        return base;
    }
    (2..).map(|k| format!("{base} {k}")).find(|c| !taken(c)).unwrap_or(base)
}

/// `Second` … `Tenth`, then `11th`, `12th`, `13th`, `21st`, `22nd`, `23rd`, ….
fn storey_ordinal(n: usize) -> String {
    const WORDS: [&str; 9] = ["Second", "Third", "Fourth", "Fifth", "Sixth", "Seventh", "Eighth", "Ninth", "Tenth"];
    if let Some(w) = n.checked_sub(2).and_then(|i| WORDS.get(i)) {
        return (*w).to_owned();
    }
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// The name of the view a creating command returned in `viewId`.
fn created_name(s: &Session, r: &Value) -> Option<String> {
    let id = r.get("viewId").and_then(id_value)?;
    read_document_of(s)?.views.iter().find(|v| v.id() == id).map(|v| v.name().to_owned())
}

fn opt_name(p: &Value) -> Option<String> {
    p.get("name").and_then(Value::as_str).map(str::to_owned)
}

fn opt_num(cmd: &str, p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => v.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| bad(cmd, &format!("`{key}` must be a finite number"))),
    }
}

fn num(cmd: &str, p: &Value, key: &str) -> Result<f64> {
    opt_num(cmd, p, key)?.ok_or_else(|| bad(cmd, &format!("`{key}` is required")))
}

/// NEWOFFSETPLAN (TS `applyNewOffsetPlan`), then edit the new plan.
pub(crate) fn newoffsetplan(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "newoffsetplan";
    let mode = p.get("mode").and_then(Value::as_str);
    if !matches!(mode, Some("offset" | "height")) {
        return Err(bad(CMD, "`mode` must be \"offset\" or \"height\""));
    }
    let from = p.get("fromViewId").filter(|v| !v.is_null());
    let (from_floor, transform) = if from.is_none() && mode == Some("height") {
        (0.0, IDENTITY_TRANSFORM)
    } else {
        let from = from.and_then(id_value).ok_or_else(|| bad(CMD, "`fromViewId` is required"))?;
        let doc = read_document(s.doc()?).map_err(other)?;
        let Some(AnyView::Plan(PlanView { placement: Some(Placement::Plan { level_id, transform, .. }), .. })) =
            doc.views.iter().find(|v| v.id() == from)
        else {
            return Err(other("fromViewId must be a placed plan"));
        };
        let level = doc.levels.iter().find(|l| l.id == *level_id);
        (level.map_or(0.0, |l| l.floor_elevation.value), *transform)
    };
    let infer = crate::sweeps::infer_param(CMD, p)?;
    let floor = if mode == Some("offset") { from_floor + num(CMD, p, "floorToFloorMm")? } else { num(CMD, p, "floorElevationMm")? };
    let cut_height = opt_num(CMD, p, "cutHeightMm")?;
    let r = create_level_and_plan(s, PlanSpec { name: opt_name(p), floor, cut_height, transform })?;
    if let Some(id) = r.get("viewId").and_then(Value::as_u64) {
        enter_space(s, Space::Block(view_block_name(Id(id))))?;
    }
    if infer {
        crate::sweeps::infer_into(&r);
    }
    Ok(r)
}

/// NEWPLANLINE (TS `applyNewPlanLine`): the edit space is left alone.
pub(crate) fn newplanline(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "newplanline";
    let from = p.get("fromVerticalViewId").and_then(id_value).ok_or_else(|| bad(CMD, "`fromVerticalViewId` is required"))?;
    let local = point_param(CMD, p, "localPoint")?;
    let infer = crate::sweeps::infer_param(CMD, p)?;
    let cut_height = opt_num(CMD, p, "cutHeightMm")?;
    let doc = read_document(s.doc()?).map_err(other)?;
    let Some(AnyView::Vertical(vertical)) = doc.views.iter().find(|v| v.id() == from) else {
        return Err(other("fromVerticalViewId must be a section or elevation"));
    };
    match &vertical.placement {
        // A floating section, built backwards: a plan at the point's height, then the section on it.
        None => {
            let spec = PlanSpec { name: opt_name(p), floor: local.y, cut_height, transform: IDENTITY_TRANSFORM };
            let r = create_level_and_plan(s, spec)?;
            let plan = r.get("viewId").and_then(id_value).ok_or_else(|| other("no plan created"))?;
            let intent = if vertical.intent == VerticalIntent::Elevation { "elevation" } else { "section" };
            let cut = json!({ "start": {"x": 0.0, "y": 0.0}, "segments": [{ "to": {"x": CUT_LINE_LENGTH_MM, "y": 0.0} }] });
            let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
            placeview(s, &json!({ "viewId": from.0, "kind": "vertical", "hostViewId": plan.0, "cutLine": cut, "transform": t, "intent": intent }))?;
            if infer {
                crate::sweeps::infer_into(&r);
            }
            return Ok(r);
        }
        Some(Placement::Vertical { host_view_id, .. })
            if doc.views.iter().any(|v| v.id() == *host_view_id && matches!(v, AnyView::Plan(PlanView { placement: None, .. }))) =>
        {
            place_floating_plan(s, *host_view_id)?;
        }
        Some(_) => {}
    }
    let through = {
        let proj = DrawingProject::new(s.doc()?).map_err(other)?;
        let view =
            proj.view(from).filter(|v| v.kind == ViewKind::Vertical).ok_or_else(|| other("fromVerticalViewId must be a section or elevation"))?;
        let host = view.host_view_id().and_then(|h| proj.view(h)).ok_or_else(|| other(format!("Vertical view {} has no host view", from.0)))?;
        plan_placement_through(&view, &host, local).map_err(other)?
    };
    let spec = PlanSpec { name: opt_name(p), floor: through.floor_elevation_mm, cut_height, transform: through.transform };
    let r = create_level_and_plan(s, spec)?;
    if infer {
        crate::sweeps::infer_into(&r);
    }
    Ok(r)
}

// ---------------- shared one-click helpers ----------------

/// The view, when it is a placed plan.
fn is_placed_plan(s: &Session, id: Id) -> bool {
    read_document_of(s).is_some_and(|doc| doc.views.iter().any(|v| v.id() == id && matches!(v, AnyView::Plan(PlanView { placement: Some(_), .. }))))
}

/// The first placed plan in document order.
fn first_placed_plan(s: &Session) -> Option<Id> {
    read_document_of(s)?.views.iter().find(|v| matches!(v, AnyView::Plan(PlanView { placement: Some(_), .. }))).map(AnyView::id)
}

/// The view, when it is a section or elevation, placed or not.
fn is_vertical(s: &Session, id: Id) -> bool {
    read_document_of(s).is_some_and(|doc| doc.views.iter().any(|v| v.id() == id && matches!(v, AnyView::Vertical(_))))
}

/// The view, when it is a placed section or elevation.
pub(crate) fn is_placed_vertical(s: &Session, id: Id) -> bool {
    read_document_of(s).is_some_and(|doc| doc.views.iter().any(|v| v.id() == id && matches!(v, AnyView::Vertical(v) if v.placement.is_some())))
}

fn read_document_of(s: &Session) -> Option<crate::schema::LambDocument> {
    read_document(s.doc().ok()?).ok()
}

/// TS `perpendicularCutLineThrough` for a click at `p` in the placed vertical view `view`.
pub(crate) fn perpendicular_cut(s: &Session, view: Id, p: Vec2) -> Result<PerpendicularCutLine> {
    let proj = DrawingProject::new(s.doc()?).map_err(other)?;
    let v = proj.view(view).ok_or_else(|| other("No such view"))?;
    let host = v.host_view_id().and_then(|h| proj.view(h)).ok_or_else(|| other(format!("Section {} has no host plan", view.0)))?;
    perpendicular_cut_line_through(&v, &host, Point2 { x: p.x, y: p.y }, CUT_LINE_LENGTH_MM).map_err(other)
}

/// TS `previewSpan`: the view's drawn extents along one axis plus a margin, or a fixed span about
/// the cursor in an empty view.
fn preview_span(s: &Session, view: Id, axis_x: bool, at: f64) -> (f64, f64) {
    let b: Option<Bounds2> = s.doc().ok().map(|d| d.extents(&Space::Block(view_block_name(view)))).filter(|b| !b.is_empty());
    match b {
        None => (at - EMPTY_HALF_SPAN_MM, at + EMPTY_HALF_SPAN_MM),
        Some(b) if axis_x => (b.min.x - PREVIEW_MARGIN_MM, b.max.x + PREVIEW_MARGIN_MM),
        Some(b) => (b.min.y - PREVIEW_MARGIN_MM, b.max.y + PREVIEW_MARGIN_MM),
    }
}

fn line(a: Vec2, b: Vec2) -> Vec<EntityKind> {
    vec![EntityKind::Line(Line { a: a.to3(0.0), b: b.to3(0.0) })]
}

/// The one-click section's preview: a vertical line at the cursor's x over the view's y extents.
pub(crate) fn vertical_preview(s: &Session, view: Id, cursor: Vec2) -> Vec<EntityKind> {
    let (y0, y1) = preview_span(s, view, false, cursor.y);
    line(Vec2::new(cursor.x, y0), Vec2::new(cursor.x, y1))
}

/// NEWPLANLINE's preview: a horizontal line at the cursor's y over the view's x extents.
fn horizontal_preview(s: &Session, view: Id, cursor: Vec2) -> Vec<EntityKind> {
    let (x0, x1) = preview_span(s, view, true, cursor.x);
    line(Vec2::new(x0, cursor.y), Vec2::new(x1, cursor.y))
}

// ---------------- interactive machines ----------------

/// The keyword at a creating command's first prompt that flips [`crate::prefs::infer_lines`].
pub(crate) const INFER: &str = "Infer";

/// Takes the [`INFER`] keyword: flips the setting and echoes it. `false` for any other input.
pub(crate) fn infer_keyword(s: &mut Session, prompt: &Prompt, i: &Input) -> bool {
    let (Input::Text(t) | Input::Keyword(t)) = i else { return false };
    if prompt.match_keyword(t).as_deref() != Some(INFER) {
        return false;
    }
    match crate::prefs::flip_infer_lines() {
        Ok(on) => s.echo(format!("Infer lines from 3D: {}", if on { "on" } else { "off" })),
        Err(e) => s.echo(format!("Infer lines from 3D: not saved, {e}")),
    }
    true
}

/// The last value typed at each NEWOFFSETPLAN number prompt, for this process (TS `getRemembered`).
static LAST_OFFSET: Mutex<f64> = Mutex::new(3000.0);
static LAST_HEIGHT: Mutex<f64> = Mutex::new(0.0);

fn remembered(m: &Mutex<f64>) -> f64 {
    *m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember(m: &Mutex<f64>, v: f64) {
    *m.lock().unwrap_or_else(PoisonError::into_inner) = v;
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Offset,
    Height,
    /// NEWPLAN only: `Enter plan name`, then a floating plan.
    Floating,
    /// NEWPLAN only: `Enter plan name`, then a site plan.
    Site,
}

/// `Site Plan`, or the first `Site Plan N` from 2 when a view has that name.
fn site_plan_name(s: &Session) -> String {
    const NAME: &str = "Site Plan";
    let doc = read_document_of(s);
    let taken = |n: &str| doc.as_ref().is_some_and(|d| d.views.iter().any(|v| v.name() == n));
    std::iter::once(NAME.to_owned()).chain((2..).map(|k| format!("{NAME} {k}"))).find(|n| !taken(n)).unwrap_or_default()
}

/// NEWOFFSETPLAN / NEWPLAN: `New plan or [Offset/Height(/Floating/Site)/Infer] <Offset>:` from a placed plan
/// (`[Height(/Floating/Site)/Infer] <Height>` with none), then the distance, elevation or name.
struct NewOffsetPlan {
    name: &'static str,
    from: Option<Id>,
    mode: Option<Mode>,
}

impl NewOffsetPlan {
    fn store(&self) -> &'static Mutex<f64> {
        if self.mode == Some(Mode::Height) { &LAST_HEIGHT } else { &LAST_OFFSET }
    }
    fn keywords(&self) -> Vec<&'static str> {
        let mut k = if self.from.is_some() { vec!["Offset", "Height"] } else { vec!["Height"] };
        if self.name == "newplan" {
            k.extend(["Floating", "Site"]);
        }
        k.push(INFER);
        k
    }
}

impl Interactive for NewOffsetPlan {
    fn name(&self) -> &'static str {
        self.name
    }
    fn prompt(&self, s: &Session) -> Prompt {
        match self.mode {
            None => Prompt::new("New plan", Accept::TEXT).kw(&self.keywords()).default(self.keywords()[0]),
            Some(Mode::Offset) => Prompt::new("Specify floor-to-floor distance", Accept::NUMBER).default(remembered(&LAST_OFFSET).to_string()),
            Some(Mode::Height) => Prompt::new("Specify absolute floor elevation", Accept::NUMBER).default(remembered(&LAST_HEIGHT).to_string()),
            Some(Mode::Floating) => Prompt::new("Enter plan name", Accept::TEXT).default(next_name(s, "Plan", is_plan_view)),
            Some(Mode::Site) => Prompt::new("Enter plan name", Accept::TEXT).default(site_plan_name(s)),
        }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        // The edited placed plan, else the first one (LAMB T507: plans are placed by default).
        self.from = edited_view(s).filter(|&id| is_placed_plan(s, id)).or_else(|| first_placed_plan(s));
        if self.name == "newplan" {
            s.echo("NEWPLAN: adds a floor plan on a new level, a floating one or a site plan.");
        }
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(mode) = self.mode else {
            if infer_keyword(s, &self.prompt(s), &i) {
                return Ok(Step::Continue);
            }
            let picked = match i {
                Input::Enter => Some(self.keywords()[0].to_owned()),
                Input::Text(t) | Input::Keyword(t) => self.prompt(s).match_keyword(&t),
                _ => return Ok(Step::Continue),
            };
            self.mode = match picked.as_deref() {
                Some("Offset") => Some(Mode::Offset),
                Some("Height") => Some(Mode::Height),
                Some("Floating") => Some(Mode::Floating),
                Some("Site") => Some(Mode::Site),
                _ => return Err(other("Unrecognized mode (try O for offset or H for height)")),
            };
            return Ok(Step::Continue);
        };
        if matches!(mode, Mode::Floating | Mode::Site) {
            let site = mode == Mode::Site;
            let default = if site { site_plan_name(s) } else { next_name(s, "Plan", is_plan_view) };
            let Some(name) = name_input(i, &default) else { return Ok(Step::Continue) };
            match newplan(s, &json!({ "name": name, "site": site })) {
                Ok(r) => {
                    if let Some(id) = echo_created(s, "Plan", &name, &r) {
                        enter_space(s, Space::Block(view_block_name(id)))?;
                    }
                }
                Err(e) => s.echo(e.to_string()),
            }
            return Ok(Step::Done);
        }
        let value = match i {
            Input::Enter => remembered(self.store()),
            Input::Text(t) | Input::Keyword(t) => parse_distance(&t).filter(|v| v.is_finite()).ok_or_else(|| other("Requires a number."))?,
            _ => return Ok(Step::Continue),
        };
        remember(self.store(), value);
        let mut params = match mode {
            Mode::Offset => json!({ "mode": "offset", "floorToFloorMm": value }),
            _ => json!({ "mode": "height", "floorElevationMm": value }),
        };
        if let Some(from) = self.from {
            params["fromViewId"] = json!(from.0);
        }
        match newoffsetplan(s, &params) {
            Ok(r) => {
                let name = created_name(s, &r).unwrap_or_default();
                echo_created(s, "Plan", &name, &r);
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn newoffsetplan_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewOffsetPlan { name: "newoffsetplan", from: None, mode: None }))
}

/// Interactive NEWPLAN (LAMB T507): the TS app's New Plan, placed by default. From an edited
/// section or elevation it is the one-point NEWPLANLINE flow (LAMB T606).
pub(crate) fn newplan_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    if edited_view(s).is_some_and(|id| is_vertical(s, id)) {
        return newplanline_machine(s);
    }
    Ok(Box::new(NewOffsetPlan { name: "newplan", from: None, mode: None }))
}

/// NEWPLANLINE: one point in a section or elevation, placed or floating.
struct NewPlanLine {
    view: Option<Id>,
}

impl Interactive for NewPlanLine {
    fn name(&self) -> &'static str {
        "newplanline"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Click a point to place a plan at that elevation", Accept::POINT).kw(&[INFER])
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.view = edited_view(s).filter(|&id| is_vertical(s, id));
        if self.view.is_none() {
            s.echo("Switch to a section or elevation first");
            return Ok(Step::Done);
        }
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if infer_keyword(s, &self.prompt(s), &i) {
            return Ok(Step::Continue);
        }
        let p = match i {
            Input::Point(p) => p,
            Input::Cancel | Input::Enter => return Ok(Step::Cancel),
            _ => return Ok(Step::Continue),
        };
        let Some(view) = self.view else { return Ok(Step::Done) };
        let params = json!({ "fromVerticalViewId": view.0, "localPoint": {"x": p.x, "y": p.y} });
        match newplanline(s, &params) {
            Ok(r) => {
                let name = created_name(s, &r).unwrap_or_default();
                echo_created(s, "Plan", &name, &r);
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        self.view.map_or_else(Vec::new, |v| horizontal_preview(s, v, cursor))
    }
}

pub(crate) fn newplanline_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewPlanLine { view: None }))
}

#[cfg(test)]
mod tests {
    //! Headless, as `commands.rs`'s own: the registry is process-global, so every test installs.
    use super::*;
    use crate::commands::install_app;
    use lamb_core::geometry::IDENTITY_TRANSFORM;
    use lamb_core::geometry::polyline::line2;
    use lamb_core::model::VerticalView;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type Res<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    const MOVED: Transform2D = Transform2D { origin_x: 1000.0, origin_y: 500.0, rotation: 0.25 };

    /// LAMBPROJECT (Level 1 at 0, `Ground Floor` placed and edited), with the plan moved to
    /// [`MOVED`] so a copied transform is not just the identity.
    fn project() -> Res<(Session, Id)> {
        install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let r = s.execute("lambproject", &json!({}))?;
        let plan = Id(r["viewId"].as_u64().ok_or("no id")?);
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(PlanView { placement: Some(Placement::Plan { transform, .. }), .. }) = v {
                *transform = MOVED;
            }
        }
        write_document(d, &doc)?;
        Ok((s, plan))
    }

    /// A section on the ground plan along local x from 0 to 10000, edited.
    fn with_section(s: &mut Session, plan: Id) -> Res<Id> {
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 10000, "y": 0} }))?;
        let id = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": id.0 }))?;
        Ok(id)
    }

    fn level_of(s: &Session, view: Id) -> Res<(Level, Placement)> {
        let doc = read_document(s.doc()?)?;
        let Some(AnyView::Plan(PlanView { placement: Some(pl @ Placement::Plan { level_id, .. }), .. })) = doc.views.iter().find(|v| v.id() == view)
        else {
            return Err("not a placed plan".into());
        };
        let level = doc.levels.iter().find(|l| l.id == *level_id).ok_or("no level")?.clone();
        Ok((level, pl.clone()))
    }

    fn space(s: &Session) -> Res<Space> {
        Ok(s.state()?.space.clone())
    }

    fn check_offset_result(s: &Session, r: &Value) -> Res<Id> {
        let view = Id(r["viewId"].as_u64().ok_or("no viewId")?);
        let (level, placement) = level_of(s, view)?;
        let cut = read_document(s.doc()?)?.defaults.default_cut_height_mm;
        assert_eq!(r["levelId"], json!(level.id.0));
        assert_eq!((level.name.as_str(), level.order, level.floor_elevation.value), ("Level 2", 1.0, 3000.0));
        assert_eq!(placement, Placement::Plan { level_id: level.id, cut_elevation: 3000.0 + cut, transform: MOVED });
        assert_eq!(space(s)?, Space::Block(view_block_name(view)), "edits the new plan");
        Ok(view)
    }

    #[test]
    fn newoffsetplan_offset_makes_a_level_above_edits_it_and_undoes_both() -> R {
        let (mut s, plan) = project()?;
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan.0, "floorToFloorMm": 3000 }))?;
        check_offset_result(&s, &r)?;
        s.undo()?;
        let doc = read_document(s.doc()?)?;
        assert_eq!((doc.views.len(), doc.levels.len()), (1, 1), "one undo removes the plan and its level");
        Ok(())
    }

    #[test]
    fn newoffsetplan_height_mode_and_refusals() -> R {
        let (mut s, plan) = project()?;
        let r = s.execute(
            "newoffsetplan",
            &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": -450, "name": "Basement", "cutHeightMm": 1000 }),
        )?;
        let (level, placement) = level_of(&s, Id(r["viewId"].as_u64().ok_or("no id")?))?;
        assert_eq!((level.name.as_str(), level.floor_elevation.value), ("Basement", -450.0));
        assert!(matches!(placement, Placement::Plan { cut_elevation, .. } if cut_elevation == 550.0));

        let floating = s.execute("newplan", &json!({ "name": "Loose" }))?["viewId"].as_u64().ok_or("no id")?;
        let n = read_document(s.doc()?)?.views.len();
        let e = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": floating, "floorToFloorMm": 3000 }));
        assert!(e.is_err_and(|e| e.to_string().contains("fromViewId must be a placed plan")));
        assert_eq!(read_document(s.doc()?)?.views.len(), n, "a refusal changes nothing");
        Ok(())
    }

    #[test]
    fn newoffsetplan_interactive_matches_the_backend() -> R {
        let (mut s, plan) = project()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.start("newoffsetplan")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("New plan or [Offset/Height/Infer] <Offset>:"));
        s.input(Input::Text("o".into()))?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Specify floor-to-floor distance"));
        s.input(Input::Text("3000".into()))?;
        assert!(s.running.is_none(), "done");
        let doc = read_document(s.doc()?)?;
        let view = doc.views.iter().find(|v| v.name() == "Second Floor").ok_or("no plan")?.id();
        check_offset_result(&s, &json!({ "viewId": view.0, "levelId": level_of(&s, view)?.0.id.0 }))?;
        assert!(s.log.iter().any(|l| l == &format!("Plan \"Second Floor\" created (view {}).", view.0)), "{:?}", s.log);

        // Height mode, Enter at the mode prompt is Offset, so pick H.
        s.start("np")?;
        s.input(Input::Keyword("Height".into()))?;
        s.input(Input::Text("6000".into()))?;
        let doc = read_document(s.doc()?)?;
        assert!(doc.levels.iter().any(|l| l.name == "Level 3" && l.floor_elevation.value == 6000.0 && l.order == 2.0));

        // LAMB T507: in Model, or editing a floating plan, NEWPLAN offsets from the first placed plan.
        s.execute("editview", &json!({}))?;
        s.start("newoffsetplan")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("New plan or [Offset/Height/Infer] <Offset>:"));
        s.input(Input::Cancel)?;
        let loose = s.execute("newplan", &json!({ "name": "Loose" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": loose }))?;
        s.start("newplan")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("New plan or [Offset/Height/Floating/Site/Infer] <Offset>:"));
        s.input(Input::Enter)?;
        s.input(Input::Text("3000".into()))?;
        let doc = read_document(s.doc()?)?;
        let view = doc.views.iter().find(|v| v.name() == "Second Floor 2").ok_or("no plan")?.id();
        let (level, placement) = level_of(&s, view)?;
        assert_eq!(level.floor_elevation.value, 3000.0, "3000 above the ground plan's level");
        assert!(matches!(placement, Placement::Plan { transform, .. } if transform == MOVED), "the ground plan's transform");
        assert!(read_document(s.doc()?)?.views.iter().any(|v| v.id().0 == loose && v.placement().is_none()), "the floating plan is untouched");
        Ok(())
    }

    #[test]
    fn a_new_level_s_order_goes_by_its_height() -> R {
        let (mut s, ground) = project()?;
        let order = |s: &mut Session, floor: f64| -> Res<f64> {
            let r = s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": ground.0, "floorElevationMm": floor }))?;
            Ok(level_of(s, Id(r["viewId"].as_u64().ok_or("no id")?))?.0.order)
        };
        // Second floor, roof made from the ground plan, a loft between them, a basement.
        assert_eq!(order(&mut s, 3000.0)?, 1.0);
        assert_eq!(order(&mut s, 5440.0)?, 2.0);
        assert_eq!(order(&mut s, 4200.0)?, 1.5);
        assert_eq!(order(&mut s, -2700.0)?, -1.0);
        // Plan Here, from a section on the ground plan.
        let section = with_section(&mut s, ground)?;
        let r = s.execute("newplanline", &json!({ "fromVerticalViewId": section.0, "localPoint": {"x": 4000, "y": 1500} }))?;
        assert_eq!(level_of(&s, Id(r["viewId"].as_u64().ok_or("no id")?))?.0.order, 0.5);
        Ok(())
    }

    #[test]
    fn newoffsetplan_height_without_a_from_plan_uses_the_identity() -> R {
        let (mut s, _) = project()?;
        let r = s.execute("newoffsetplan", &json!({ "mode": "height", "floorElevationMm": 6000 }))?;
        let (level, placement) = level_of(&s, Id(r["viewId"].as_u64().ok_or("no id")?))?;
        assert_eq!((level.order, level.floor_elevation.value), (1.0, 6000.0));
        assert!(matches!(placement, Placement::Plan { transform, .. } if transform == IDENTITY_TRANSFORM));
        let e = s.execute("newoffsetplan", &json!({ "mode": "offset", "floorToFloorMm": 3000 }));
        assert!(e.is_err_and(|e| e.to_string().contains("`fromViewId` is required")));
        Ok(())
    }

    /// LAMB T507: NEWPLANLINE in a floating section builds it backwards — a plan at the clicked
    /// height, and the section placed on it — in one undo step.
    #[test]
    fn newplanline_in_a_floating_section_places_both_in_one_undo_step() -> R {
        install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        // A floating section: placed on a plan, then unplaced.
        let plan = Id(s.execute("newplan", &json!({ "name": "Seed" }))?["viewId"].as_u64().ok_or("no id")?);
        let sec = Id(s
            .execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?
            ["viewId"]
            .as_u64()
            .ok_or("no id")?);
        s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let (views, levels) = {
            let d = read_document(s.doc()?)?;
            (d.views.len(), d.levels.len())
        };
        s.start("newplanline")?;
        s.input(Input::Point(Vec2::new(500.0, 2700.0)))?;
        assert!(s.running.is_none());
        let doc = read_document(s.doc()?)?;
        let new_plan = doc.views.iter().find(|v| v.id() != plan && matches!(v, AnyView::Plan(_))).ok_or("no new plan")?.id();
        let (level, placement) = level_of(&s, new_plan)?;
        assert_eq!(level.floor_elevation.value, 2700.0);
        assert!(matches!(placement, Placement::Plan { transform, .. } if transform == IDENTITY_TRANSFORM));
        let a = sections(&s)?.into_iter().find(|v| v.id == sec).ok_or("no section")?;
        let Some(Placement::Vertical { host_view_id, cut_line, .. }) = &a.placement else { return Err("section not placed".into()) };
        assert_eq!(*host_view_id, new_plan, "hosted by the new plan");
        assert_eq!(cut_line, &line2(Point2 { x: 0.0, y: 0.0 }, Point2 { x: CUT_LINE_LENGTH_MM, y: 0.0 }));
        assert_eq!(space(&s)?, Space::Block(view_block_name(sec)), "the edit space is unchanged");
        s.undo()?;
        let doc = read_document(s.doc()?)?;
        assert_eq!((doc.views.len(), doc.levels.len()), (views, levels), "one undo removes the plan and its level");
        assert!(sections(&s)?.into_iter().any(|v| v.id == sec && v.placement.is_none()), "and floats the section again");
        Ok(())
    }

    #[test]
    fn newplanline_places_a_plan_at_the_clicked_height_and_stays() -> R {
        let (mut s, plan) = project()?;
        let section = with_section(&mut s, plan)?;
        let r = s.execute("newplanline", &json!({ "fromVerticalViewId": section.0, "localPoint": {"x": 4000, "y": 2700} }))?;
        let (level, placement) = level_of(&s, Id(r["viewId"].as_u64().ok_or("no id")?))?;
        let cut = read_document(s.doc()?)?.defaults.default_cut_height_mm;
        assert_eq!((level.name.as_str(), level.order, level.floor_elevation.value), ("Level 2", 1.0, 2700.0));
        assert_eq!(placement, Placement::Plan { level_id: level.id, cut_elevation: 2700.0 + cut, transform: MOVED });
        assert_eq!(space(&s)?, Space::Block(view_block_name(section)), "the edit space is unchanged");

        let e = s.execute("newplanline", &json!({ "fromVerticalViewId": plan.0, "localPoint": {"x": 0, "y": 0} }));
        assert!(e.is_err_and(|e| e.to_string().contains("fromVerticalViewId must be a section or elevation")));
        Ok(())
    }

    #[test]
    fn newplan_from_a_section_takes_one_point_and_from_a_plan_prompts_as_before() -> R {
        let (mut s, plan) = project()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.start("newplan")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("New plan"));
        s.input(Input::Cancel)?;

        let section = with_section(&mut s, plan)?;
        s.start("newplan")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Click a point to place a plan at that elevation"));
        s.input(Input::Point(Vec2::new(4000.0, 2700.0)))?;
        assert!(s.running.is_none());
        let doc = read_document(s.doc()?)?;
        let view = doc.views.iter().find(|v| v.name() == "Second Floor").ok_or("no plan")?.id();
        assert_eq!(level_of(&s, view)?.0.floor_elevation.value, 2700.0);
        assert_eq!(space(&s)?, Space::Block(view_block_name(section)), "stays in the section, as newplanline does");
        Ok(())
    }

    #[test]
    fn newplanline_interactive_previews_and_matches_the_backend() -> R {
        let (mut s, plan) = project()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.start("newplanline")?;
        assert!(s.running.is_none() && s.log.iter().any(|l| l == "Switch to a section or elevation first"), "{:?}", s.log);

        let section = with_section(&mut s, plan)?;
        s.start("newplanline")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Click a point to place a plan at that elevation"));
        let pv = s.running.as_ref().ok_or("not running")?.machine.preview(&s, Vec2::new(10.0, 2700.0));
        assert_eq!(pv, line(Vec2::new(-4990.0, 2700.0), Vec2::new(5010.0, 2700.0)), "empty view: ±5000 about the cursor");
        s.execute("line", &json!({ "points": [[0, 0], [8000, 3000]] }))?;
        let pv = s.running.as_ref().ok_or("not running")?.machine.preview(&s, Vec2::new(10.0, 2700.0));
        assert_eq!(pv, line(Vec2::new(-2000.0, 2700.0), Vec2::new(10000.0, 2700.0)), "extents ± 2000");
        s.input(Input::Point(Vec2::new(4000.0, 2700.0)))?;
        assert!(s.running.is_none());
        let doc = read_document(s.doc()?)?;
        let view = doc.views.iter().find(|v| v.name() == "Second Floor").ok_or("no plan")?.id();
        assert_eq!(level_of(&s, view)?.0.floor_elevation.value, 2700.0);
        assert_eq!(space(&s)?, Space::Block(view_block_name(section)));
        Ok(())
    }

    /// LAMB T664: defaulted plans are named by storey; their levels stay `Level n`.
    #[test]
    fn default_plan_names_follow_the_storey() -> R {
        let (mut s, plan) = project()?;
        let plan_and_level = |s: &Session, r: &Value| -> Res<(String, String)> {
            let view = Id(r["viewId"].as_u64().ok_or("no id")?);
            let name = read_document(s.doc()?)?.views.iter().find(|v| v.id() == view).ok_or("no view")?.name().to_owned();
            Ok((name, level_of(s, view)?.0.name))
        };
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan.0, "floorToFloorMm": 3000 }))?;
        assert_eq!(plan_and_level(&s, &r)?, ("Second Floor".into(), "Level 2".into()));
        let second = Id(r["viewId"].as_u64().ok_or("no id")?);
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": second.0, "floorToFloorMm": 3000 }))?;
        assert_eq!(plan_and_level(&s, &r)?, ("Third Floor".into(), "Level 3".into()));
        let section = with_section(&mut s, plan)?;
        let r = s.execute("newplanline", &json!({ "fromVerticalViewId": section.0, "localPoint": {"x": 4000, "y": 9000} }))?;
        assert_eq!(plan_and_level(&s, &r)?, ("Fourth Floor".into(), "Level 4".into()));
        let r = s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": -2700 }))?;
        assert_eq!(plan_and_level(&s, &r)?, ("Basement".into(), "Level 5".into()));
        let r = s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": -2700 }))?;
        assert_eq!(plan_and_level(&s, &r)?.0, "Basement 2", "a taken default gets a number");
        let r = s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": 12000, "name": "Roof" }))?;
        assert_eq!(plan_and_level(&s, &r)?, ("Roof".into(), "Roof".into()), "an explicit name names both");

        // Interactive: the echo names the plan actually created.
        s.execute("editview", &json!({ "viewId": section.0 }))?;
        s.start("newplanline")?;
        s.input(Input::Point(Vec2::new(4000.0, 15000.0)))?;
        let doc = read_document(s.doc()?)?;
        let view = doc.views.iter().find(|v| v.name() == "Eighth Floor").ok_or("no plan")?.id();
        assert!(s.log.iter().any(|l| l == &format!("Plan \"Eighth Floor\" created (view {}).", view.0)), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn default_plan_name_ordinals_and_basement() -> R {
        let mut doc = LambDocument::default();
        assert_eq!(default_plan_name(&doc, 0.0), "Ground Floor");
        let level = |i: usize, floor: f64| Level {
            id: Id(1000 + i as u64),
            name: format!("Level {i}"),
            order: i as f64,
            floor_elevation: authored_field(floor, Id(0), Actor::User { user_id: "local".into() }, "t"),
        };
        let mut named = |n: usize| {
            while doc.levels.len() < n - 1 {
                let i = doc.levels.len();
                doc.levels.push(level(i, i as f64 * 3000.0));
            }
            default_plan_name(&doc, (n - 1) as f64 * 3000.0)
        };
        let got: Vec<String> = [1, 2, 10, 11, 12, 13, 21, 22, 23].into_iter().map(&mut named).collect();
        assert_eq!(
            got,
            ["Ground Floor", "Second Floor", "Tenth Floor", "11th Floor", "12th Floor", "13th Floor", "21st Floor", "22nd Floor", "23rd Floor"]
        );
        assert_eq!(default_plan_name(&doc, -3000.0), "Basement");
        assert_eq!(storey_ordinal(101), "101st");
        assert_eq!(storey_ordinal(111), "111th");
        Ok(())
    }

    fn sections(s: &Session) -> Res<Vec<VerticalView>> {
        Ok(read_document(s.doc()?)?.views.into_iter().filter_map(|v| if let AnyView::Vertical(v) = v { Some(v) } else { None }).collect())
    }

    #[test]
    fn newsectionline_in_a_section_takes_one_click_for_a_perpendicular_cut() -> R {
        let (mut s, plan) = project()?;
        // Identity host, so the expected cut line reads straight off the click.
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(PlanView { placement: Some(Placement::Plan { transform, .. }), .. }) = v {
                *transform = IDENTITY_TRANSFORM;
            }
        }
        write_document(d, &doc)?;
        let first = with_section(&mut s, plan)?;
        s.start("newsectionline")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Click a point for a section perpendicular to this one"));
        let pv = s.running.as_ref().ok_or("not running")?.machine.preview(&s, Vec2::new(4000.0, 100.0));
        assert_eq!(pv, line(Vec2::new(4000.0, -4900.0), Vec2::new(4000.0, 5100.0)));
        s.input(Input::Point(Vec2::new(4000.0, 1500.0)))?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter section name <Section 2>:"));
        s.input(Input::Text("B-B".into()))?;
        let b = sections(&s)?.into_iter().find(|v| v.name == "B-B").ok_or("no section")?;
        let Some(Placement::Vertical { host_view_id, cut_line, .. }) = &b.placement else { return Err("not placed".into()) };
        assert_eq!(*host_view_id, plan, "on the host plan, not the section");
        assert_eq!(cut_line, &line2(Point2 { x: 4000.0, y: -10000.0 }, Point2 { x: 4000.0, y: 10000.0 }));
        assert_eq!(space(&s)?, Space::Block(view_block_name(first)));

        // The backend form gives the same line.
        let cut = perpendicular_cut(&s, first, Vec2::new(4000.0, 1500.0))?;
        assert_eq!((cut.host_view_id, cut.cut_from, cut.cut_to), (plan, Point2 { x: 4000.0, y: -10000.0 }, Point2 { x: 4000.0, y: 10000.0 }));
        Ok(())
    }
}
