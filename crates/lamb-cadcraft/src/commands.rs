//! LAMB's view commands as engine `CommandSpec`s, registered once per process with
//! `cadcraft_engine::register_command_provider(lamb_cadcraft::commands)` (FORK.md patch 4).
//!
//! - `newplan {name, site?}` (`npl`): a floating plan view. Interactively NEWPLAN is the TS app's New
//!   Plan and places by default (`New plan [Offset/Height/Floating/Site]`) — see [`crate::newviews`].
//!   `site: true` makes a site plan ([`crate::schema::LambDocument::is_site_plan`], LAMB T813): the lot
//!   is drawn in it in global X and Y, round the building's outline [`crate::annotations`] keeps there.
//! - `newsectionline` / `newelevationline {name, hostViewId, cutFrom:{x,y}, cutTo:{x,y}, inferLines?}` (`nsl`,
//!   `nel`): a vertical view placed on a straight cut line in the host view; a floating host plan
//!   is placed first, in the same undo step ([`crate::viewlife::place_floating_plan`]). A site plan is
//!   refused as host: it stands on no level.
//! - `editview {viewId?}`: edit inside the view's block; no `viewId` returns to Model.
//! - `newsheet {name, viewIds?, assemblyIds?}` (`nsh`): a paper layout with one viewport per view
//!   (default every view, when neither list is given), then one per plan in `assemblyIds` showing
//!   its assembly plan; each freezes every other view's layer and every other assembly layer;
//!   returns `{layout, viewports: [hex handles]}`. Typed only: a sheet is an ordinary layout (`+`,
//!   MVIEW) whose viewports each pick their view with VPVIEW.
//! - `detailsheets {prefix?, perSheet?}` (`dsh`): every detail assigned to a wall and on no sheet yet,
//!   laid out on new numbered sheets `A501`, `A502`, … — see [`crate::detailsheets`].
//! - `sheetset {pdf?}` (`sset`): every placed plan, elevation and section on no sheet yet on its own
//!   sheet (`A1nn`, `A2nn`, `A3nn`), the unplaced assigned details on `A5nn`, tabs in set order,
//!   optionally plotted to one PDF — see [`crate::sheetset`].
//! - `setcheck {}` (`scheck`): what is missing or wrong in the sheet set, a line each, changing
//!   nothing — see [`crate::setcheck`].
//! - `sheetorder {layout, step?, before?, after?}` (`sord`): moves a sheet in plot order, by one LAMB
//!   sheet or next to a named layout — see [`crate::sheetset`].
//! - `enlargedsheet {viewId, from, to, scale?, show?}` (`esheet`): a chosen area of a plan, section or
//!   elevation on a new sheet at a larger scale, plotted after the view's own sheet — see
//!   [`crate::sheetset`].
//! - `autodim {view?, off?, interior?, locate?}` (`adim`): a placed plan's generated exterior
//!   dimension strings, or with `interior: true` its rooms' clear dimensions, or with `locate: true`
//!   the setting-out strings locating its interior walls, on or off — see [`crate::autodim`].
//! - `layerhatch {layer, pattern?, scale?, angle?, transparency?, off?}` (`lhatch`), `layerhatches
//!   {view?, on}` (`lhs`) and the query `layerfills {view?}`: a layer's one hatch, the per-view
//!   switch that fills every closed shape on hatched layers, and the fills a view gets — see
//!   [`crate::layerhatch`].
//! - `detailnotes {viewId?, off?}` (`dnote`): an edge detail's generated layer notes with leaders,
//!   on or off — see [`crate::detailnotes`].
//! - `sheetsize {paper}` (`ssize`): the paper new sheets are made on, ARCH D landscape until set;
//!   existing sheets keep their size — see [`crate::sheetset`].
//! - `titleblock {project?, client?, address?, drawnBy?, date?, north?}` (`tblock`): the text every
//!   sheet's title block shows and project north, in one undo step — see [`crate::titleblock`].
//! - `sheettitle {layout?, title}` (`stitle`): a sheet's own title, or with an empty one the generated
//!   title again — see [`crate::titleblock`].
//! - `issue {description, date?, revision?, sheets?}` / `issue {remove}` (`iss`): adds an issue of the
//!   set (numbered one past the highest, dated today unless given) or removes one; a sheet's title
//!   strip lists the latest six of the set-wide issues and the revisions that touch it — see
//!   [`crate::titleblock`].
//! - `revdelta {issue, at, layout?}` (`rdelta`): a numbered revision delta on a sheet, which lists that
//!   revision there — see [`crate::titleblock`].
//! - `generalnote {text}` / `{remove}` / `{text, at}` (`gnote`): adds, removes or replaces one of the
//!   set's numbered general notes, printed on `A001` beside the drawing list — see [`crate::titleblock`].
//! - `bomtable {layout?, at?}` (`bom`): the framing BOM — repeat copies and placed corner and jamb
//!   details counted per level — as a table on layout `BOM` — see [`crate::bom`].
//! - `stocksize {layer, length? | width?, height? | clear?}` (`stk`): the size a layer the framing BOM
//!   counts is bought in, from which the BOM says how many to order — see [`crate::stocksize`].
//! - `openingschedule {layout?, at?}` (`osch`): the door and window schedule, marks computed in row
//!   order, as a table on layout `A602` — see [`crate::schedule`].
//! - `openingnote {viewId?, at, type?, remarks?, height?, sill?, mark?}` (`onote`): the type, remarks,
//!   scheduled height and sill, and fixed mark of the door or window at `at` in a placed plan — see [`crate::openingnote`].
//! - `room {viewId?, at, name, number?}` (`rm`): names the space of a placed plan containing `at`; its
//!   tag shows name, number and the area inside the inner faces — see [`crate::rooms`].
//! - `roomfinish {viewId?, at?, rooms?, floor?, walls?, ceiling?, height?}` (`rfin`): the floor, wall and
//!   ceiling finishes and ceiling height of the room at `at`, or of the plan's rooms numbered in
//!   `rooms`, for the room schedule — see [`crate::roomfinish`].
//! - `roomschedule {layout?, at?}` (`rsch`): the room schedule, by level then number with a total,
//!   as a table on layout `A603` — see [`crate::rooms`].
//! - `walltypes {layout?, at?}` (`wtype`): the wall-type legend — each edge detail on a wall, marked
//!   `W1`… (`F1`… a floor, `R1`… a roof), with its build-up, thickness and repeats — as a table on layout `A604` — see
//!   [`crate::walltypes`].
//! - `floorareas {layout?, at?}` (`farea`): each level's gross and inside floor area with a total, as
//!   a table on layout `A605` — see [`crate::floorareas`].
//! - `walltags {viewId?, off?}` (`wtag`): tags each wall, floor and roof of a placed plan or section
//!   with its type mark in a hexagon, generated into its annotation block — see [`crate::walltypes`].
//! - `gridname {viewId?, entityId, segmentIndex, name}` / `{grid, name}` (`gn`, LAMB ▸ Levels & Cuts
//!   ▸ Grid Name): names one building grid, and every bubble on every view and sheet reads it; `""`
//!   returns it to automatic naming — see [`crate::gridname`].
//! - `newceilingplan {viewId?, at, name?}` (`ncp`, LAMB ▸ New View ▸ New Ceiling Plan): a ceiling plan
//!   at the height of the level line at `at` in a placed section or elevation, or with `planViewId` that
//!   ceiling plan tied to the line at `at` — see [`crate::ceilingplan`].
//! - `heightmark {viewId?, at, kind?, remove?}` (`hmark`, LAMB ▸ Levels & Cuts ▸ Height or Slope Mark):
//!   marks the height of a point on a section's or elevation's line, or the line's slope — see
//!   [`crate::heightmarks`].
//! - `vpview {handle, viewId | null}`: binds a layout viewport to a view — its `view_id`, every other
//!   view's layer frozen in it, zoomed to the view; `null` unbinds it. One undo step; the
//!   Properties palette's View row runs it ([`crate::props`]).
//!
//! - `link {a:{entityId, segmentIndex, segmentParam}, b:{…}}` (`lk`): an explicit link between two
//!   segments in different views (the escape hatch from the same-layer auto-link rule); `entityId`
//!   is a hex handle string or a JSON number. Returns `{"linkId": <id>}`.
//! - `unlink {linkId}` (`ulk`): removes that link.
//!   Both are interactive too (LAMB ▸ Links ▸ Link / Unlink): pick a line then its match in another
//!   pane, or click a filled marker — see [`crate::linkcmds`]. Both run through `link.apply` /
//!   `unlink.apply`, which hold the undo step.
//! - `panelock {on?}`: camera lock for VPORTS panes (absent `on` toggles; off by default) — panning
//!   or zooming the current tile re-centres every related tile at the same scale. Returns
//!   `{on, message}` (`<Pane lock on>` / `<Pane lock off>`); not an undo step.
//! - `ghosthide {}` / `ghostshow {}`: the 3D pane leaves ghosted geometry (surfaces, massing,
//!   defaulted paths) undrawn / draws it again — see [`crate::scene::without_ghosts`]. Display only:
//!   no element's state changes, RESOLVE still lists them; session-only, not an undo step. Returns
//!   `{hidden, message}` (`<Ghosted geometry hidden: N of M meshes>` / `<Ghosted geometry shown>`).
//! - `ucsalign {on?}`: ORTHO and direct distance entry follow the current pane's rotation (on, the
//!   default) or keep to world X/Y (off); absent `on` toggles. Transparent, session-only, not an
//!   undo step; returns `{on, message}` (`<UCS align on>` / `<UCS align off>`).
//!
//! - `newoffsetplan` (`np`) and `newplanline` (`npln`): placed plans at a new level — see
//!   [`crate::newviews`]. NEWSECTIONLINE and NEWELEVATIONLINE in a placed section take one click for a perpendicular cut.
//! - `newoffsetsection` (`nos`) and `newoffsetelevation` (`noe`): a parallel section/elevation a
//!   typed distance from the edited one — see [`crate::offsetviews`].
//!
//! - `refpane {on?, viewId?}` (LAMB ▸ Display ▸ Reference Pane): the reference pane — two tiles, the
//!   edited view's reference in the other one, chosen for you and overridable; see [`crate::refpane`].
//! - `underlay {viewId?}` (LAMB ▸ Display ▸ Underlay): another placed view of the edited view's kind
//!   drawn pale and snappable under it; the current one again, or none, turns it off — see
//!   [`crate::overlays::underlay`].
//! - `viewhole {boundary?, source?, remove?}` (`vhole`, LAMB ▸ Levels & Cuts ▸ View Hole): a closed polyline
//!   in a placed section or elevation showing a parallel placed view's line work through it — see
//!   [`crate::holes`].
//! - `resolve {}` (`res`, LAMB ▸ Walls & Framing ▸ Review Issues): the project's issues (heights that
//!   disagree, undetailed walls, corners and openings); interactively, step through
//!   them, each one's view edited, centred and haloed — see [`crate::resolvecmd`].
//!
//! - `lambproject` (LAMB ▸ Project ▸ Start Project): `Level 1` and a placed `Ground Floor` plan on
//!   it, then edit the plan; refused ("Already a LAMB project") once the drawing has views.
//!
//! - `newdetail {name, cutDirection?}` (LAMB ▸ New View ▸ New Detail): a floating detail view drawn in
//!   `plan` (default) or `vertical` (section), entered; interactively `Enter detail name or
//!   [Plan/Section] <Detail N>:`. `detailtag` (`dtag`) / `detailtags` / `detailflip {handle}` (LAMB ▸ Details ▸ Detail Flip):
//!   detail tags in a plan or section view, their resolution report, and a tag's outside flip — see
//!   [`crate::detailtags`]. `detailsave` / `detaillibrary` (LAMB ▸ Details): details saved to and used from
//!   library folders — see [`crate::detaillib`]. `dxfimport {path | data, fileName?, name?, unitScale?}` (typed only,
//!   Import DXF as View; IMPORT into Model space then MAKEVIEW is the menu's path): a DXF/DWG file's line work as a new unplaced plan view — see
//!   [`crate::dxfimport`]. `lambopen {path}` (typed only, Import TS-app Project): TS-app interchange, not the save format
//!   (LAMB's data lives in the DWG/DXF and ordinary Save/Open carry it) — a TS-app `.lamb`
//!   project (directory or its JSON file form) opened as a new document tab — see
//!   [`crate::lambopen`]. `lambsave {path}` (typed only, Export TS-app Project): the open drawing
//!   written as a `.lamb` project directory — see [`crate::lambopen`]. `outsidepoint {point:{x,y}}` (typed only; detail tags' flips set a wall chain's outside): a tagged
//!   POINT in the edited plan view marking its region outside — see [`crate::outside`]. `studgrid {point:{x,y}, pitch?}` (LAMB ▸ Walls & Framing ▸ Stud Grid): the edited
//!   the project's stud grid origin (pitch 406.4), at a point of the edited plan, that every view's repeats line up on; with `wall: true` (and `off?`) a point inside one plan wall's band overrules it for that run only; `studmove {point:{x,y}}` (LAMB ▸ Walls & Framing ▸ Move Stud) a point in one plan or section run's band that its nearest stud or joist is laid centred on — see [`crate::studgrid`]. `assemblyplan {viewId, mitre?}` (LAMB ▸ Walls & Framing ▸ Assembly Plan): the plan's or section's laid
//!   detail bands, then each two-arm corner's placed corner detail, written into its block
//!   `LAMB_ASSEMBLY_<id>` (`corners` counts the placed ones), `mitre` turning the plan's mitring
//!   of undetailed corners on or off — see [`crate::assembly`]; interactive on the edited plan or section:
//!   `Mitre missing corner details [Yes/No]`, Enter keeping the current setting.
//!   `assemblyview {viewId?}` (`asv`, LAMB ▸ Walls & Framing ▸ Assembly View) edits inside that block,
//!   read-only (edits regenerate away), and `assemblysource {point:{x,y}, viewId?, aperture?}` names
//!   the run or junction, detail and faces an assembly line came from — see [`crate::asmview`].
//!   `wallconflicts {viewId}` (LAMB ▸ Walls & Framing ▸ Wall Conflicts): each run whose detail is thicker or
//!   thinner than the drawn wall, read-only, in a plan or section; interactive, the edited view's conflicts one per line.
//!   `wallrun {viewId, point:{x,y}}` (LAMB ▸ Walls & Framing ▸ Wall Run): the wall run under a point — its
//!   resolved detail, faces, width and conflict, read-only — see [`crate::wallrun`]; interactive on
//!   the edited plan or section, each pick echoed and its faces haloed.
//!   `wallfit {viewId, runs?, hold?}` (LAMB ▸ Walls & Framing ▸ Wall Fit): moves each conflicted run's faces to
//!   its detail's width, holding the reference face, the exterior, the interior or the centre — see
//!   [`crate::wallfit`]; interactive on the edited plan: `Hold [Reference/Exterior/Interior/Centre]`,
//!   then every conflicted run is fitted.
//!   `detailref {handle?, kind?}` (LAMB ▸ Details ▸ Detail Reference): the
//!   edited detail view's reference line and its kind — see [`crate::detailref`].
//!   `repeat {dimension?, handles?}` (LAMB ▸ Details ▸ Repeat): in the edited detail view, a linear or
//!   aligned dimension tagged as the pitch of the geometry it repeats — see [`crate::repeats`].
//!
//! - `viewprops {mode, viewId, …}` (LAMB ▸ View Setup ▸ View Properties): rename a view, a placed plan's
//!   cut elevation, a vertical view's intent or flip — see [`crate::viewprops`].
//!
//! - `accept {handles?}` (`acc`), `setrole {handles?, role}`, `layerrole {layer, role}` (View ▸
//!   LAMB): take ownership of AI lines, an entity's role, a layer's default role — see
//!   [`crate::entitycmds`].
//! - `showlinks {handle?}` (`sl`, LAMB ▸ Links ▸ Show Links) and `query {…}` (parameter-only):
//!   read-only — an edit's link blast radius, haloed in every view, and the filter lookup; see
//!   [`crate::querycmds`].
//! - `duplicateview {viewId?, name?}`, `placeview {viewId, kind, …}` (interactive: PLACEVIEW / `pv`),
//!   `unplaceview {viewId?}` (typed only) and `level {mode, …}` (LAMB ▸ View Setup, LAMB ▸ Levels & Cuts): a view's lifecycle and the level
//!   cascade — see [`crate::viewlife`].
//! - `hideview {viewId?}` / `unhideview {viewId}` (LAMB ▸ View Setup ▸ Hide View, Unhide View): a
//!   view set aside as if deleted, and restored — see [`crate::hideview`].
//! - `cutline {planViewId, elevation}` (`cl`, LAMB ▸ Levels & Cuts ▸ Cut Line): move a placed plan's cut
//!   elevation by picking its cut line in a placed section, then placing it — see
//!   [`crate::cutlinecmd`].
//! - `levelline {levelId, elevation}` (`lvl`, LAMB ▸ Levels & Cuts ▸ Level Line): move a level (and every
//!   plan on it) by picking its level line in a placed section, then placing it — see
//!   [`crate::levellinecmd`].
//! - `makeview {handles, viewId?, name?}` (`mkv`, LAMB ▸ Project ▸ Make View): loose model-space
//!   entities move into a new floating plan or an existing plan view — see [`crate::makeview`].
//!
//! Creating commands return `{"viewId": <id>}`; each is one undo step (block, layer, insert and
//! document entry together). Refusals use the TS command engine's wording.
//!
//! Each command is also interactive (typed at the command line or picked from View > LAMB): the
//! machines below prompt for what the JSON form takes and call the same `run` functions.
//! [`install_app`] registers all of it for an app process.

use std::sync::OnceLock;

use cadcraft_doc::{EntityKind, Handle, Line, Space};
use cadcraft_engine::{Accept, CommandSpec, EngineError, Input, Interactive, Prompt, Result, Session, Step, register_command_provider};
use cadcraft_geom::Vec2;
use lamb_core::derivation::linking::link_still_coincides;
use lamb_core::derivation::read::ProjectRead;
use lamb_core::geometry::polyline::line2;
use lamb_core::geometry::polyline::resolved_segments;
use lamb_core::geometry::{IDENTITY_TRANSFORM, Point2};
use lamb_core::model::{
    Actor, AnyView, CutDirection, DetailView, Id, Level, LinkAnchor, LinkOrigin, LinkRecord, Placement, PlanView, VerticalIntent, VerticalView,
    authored_field,
};
use serde_json::{Value, json};

use crate::maintain::now;
use crate::newviews;
use crate::project::DrawingProject;
use crate::schema::{read_document, view_block_name, write_document};
use crate::sheets::{create_sheet, set_viewport_view};
use crate::views::create_view;

pub(crate) fn other(e: impl std::fmt::Display) -> EngineError {
    EngineError::Other(e.to_string())
}

pub(crate) fn bad(cmd: &str, msg: &str) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

fn str_param<'a>(cmd: &str, p: &'a Value, key: &str) -> Result<&'a str> {
    p.get(key).and_then(Value::as_str).ok_or_else(|| bad(cmd, &format!("`{key}` must be a string")))
}

/// A view id: a JSON number, or a decimal string.
pub(crate) fn id_value(v: &Value) -> Option<Id> {
    v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).map(Id)
}

pub(crate) fn point_param(cmd: &str, p: &Value, key: &str) -> Result<Point2> {
    let q = p.get(key).ok_or_else(|| bad(cmd, &format!("`{key}` is required")))?;
    let c = |k: &str| q.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
    match (c("x"), c("y")) {
        (Some(x), Some(y)) => Ok(Point2 { x, y }),
        _ => Err(bad(cmd, &format!("`{key}` must be {{x, y}} with finite numbers"))),
    }
}

pub(crate) fn create(s: &mut Session, view: AnyView) -> Result<Value> {
    let id = create_view(s.doc_mut()?, view).map_err(other)?;
    Ok(json!({ "viewId": id.0 }))
}

pub(crate) fn newplan(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param("newplan", p, "name")?.to_owned();
    let site = match p.get("site").filter(|v| !v.is_null()) {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| bad("newplan", "`site` must be true or false"))?,
    };
    let r = create(s, AnyView::Plan(PlanView { id: Id(0), name, entities: Vec::new(), placement: None }))?;
    if let (true, Some(id)) = (site, r.get("viewId").and_then(id_value)) {
        let d = s.doc_mut()?;
        let mut doc = read_document(d).map_err(other)?;
        doc.site_plans.push(id);
        write_document(d, &doc).map_err(other)?;
    }
    Ok(r)
}

/// NEWDETAIL: a floating detail view (`cutDirection` plan — the default — or vertical; no
/// condition or hosts yet).
fn newdetail(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param("newdetail", p, "name")?.to_owned();
    let cut_direction = match p.get("cutDirection").filter(|v| !v.is_null()).map(Value::as_str) {
        None | Some(Some("plan")) => CutDirection::Plan,
        Some(Some("vertical")) => CutDirection::Vertical,
        Some(_) => return Err(bad("newdetail", "`cutDirection` must be plan or vertical")),
    };
    create(
        s,
        AnyView::Detail(DetailView {
            id: Id(0),
            name,
            entities: Vec::new(),
            placement: None,
            condition_type: String::new(),
            host_element_ids: Vec::new(),
            cut_direction,
        }),
    )
}

/// Why a section or elevation line is refused in a site plan.
pub(crate) const SITE_HOST: &str = "A site plan stands on no level: draw the line in a floor plan";

fn new_vertical(s: &mut Session, p: &Value, cmd: &str, intent: VerticalIntent) -> Result<Value> {
    let name = str_param(cmd, p, "name")?.to_owned();
    let host = p.get("hostViewId").and_then(id_value).ok_or_else(|| bad(cmd, "`hostViewId` is required"))?;
    let from = point_param(cmd, p, "cutFrom")?;
    let to = point_param(cmd, p, "cutTo")?;
    let infer = crate::sweeps::infer_param(cmd, p)?;
    let doc = read_document(s.doc()?).map_err(other)?;
    let host_view = doc.views.iter().find(|v| v.id() == host).ok_or_else(|| other("No such host view"))?;
    match host_view {
        AnyView::Plan(_) if doc.is_site_plan(host) => return Err(other(SITE_HOST)),
        AnyView::Plan(_) if doc.is_ceiling_plan(host) => return Err(other(crate::ceilingplan::CEILING_HOST)),
        AnyView::Vertical(v) if v.placement.is_none() => return Err(other("Host vertical view must be placed")),
        // A floating plan host is placed first, in this command's undo step (LAMB T507).
        AnyView::Plan(PlanView { placement: None, .. }) => {
            crate::viewlife::place_floating_plan(s, host)?;
        }
        _ => {}
    }
    let placement = Placement::Vertical { cut_line: line2(from, to), host_view_id: host, transform: IDENTITY_TRANSFORM, flipped: None };
    let r = create(s, AnyView::Vertical(VerticalView { id: Id(0), name, intent, entities: Vec::new(), placement: Some(placement) }))?;
    if infer {
        crate::sweeps::infer_into(&r);
    }
    Ok(r)
}

fn newsectionline(s: &mut Session, p: &Value) -> Result<Value> {
    new_vertical(s, p, "newsectionline", VerticalIntent::Section)
}

fn newelevationline(s: &mut Session, p: &Value) -> Result<Value> {
    new_vertical(s, p, "newelevationline", VerticalIntent::Elevation)
}

fn editview(s: &mut Session, p: &Value) -> Result<Value> {
    let space = match p.get("viewId").filter(|v| !v.is_null()) {
        None => Space::Model,
        Some(v) => {
            let id = id_value(v).ok_or_else(|| other("No such view"))?;
            let doc = read_document(s.doc()?).map_err(other)?;
            if !doc.views.iter().any(|v| v.id() == id) {
                return Err(other("No such view"));
            }
            Space::Block(view_block_name(id))
        }
    };
    enter_space(s, space)?;
    Ok(Value::Null)
}

/// LAMBPROJECT: the TS app's starting state (`bootstrap.ts`) — `Level 1` at floor 0 and a placed
/// plan `Ground Floor` on it at the default cut height, then edit inside the plan. Refused when the
/// drawing already has views.
fn lambproject(s: &mut Session, _p: &Value) -> Result<Value> {
    // Read before `doc_mut`: touching the drawing on a refusal would still record an undo step.
    let doc = read_document(s.doc()?).map_err(other)?;
    if !doc.views.is_empty() {
        return Err(other("Already a LAMB project"));
    }
    let d = s.doc_mut()?;
    let level_id = Id(d.new_handle().0);
    let placement = Placement::Plan { level_id, cut_elevation: doc.defaults.default_cut_height_mm, transform: IDENTITY_TRANSFORM };
    let plan = AnyView::Plan(PlanView { id: Id(0), name: "Ground Floor".into(), entities: Vec::new(), placement: Some(placement) });
    let plan_id = create_view(d, plan).map_err(other)?;
    let mut doc = read_document(d).map_err(other)?;
    let floor_elevation = authored_field(0.0, plan_id, Actor::User { user_id: "local".into() }, &now());
    doc.levels.push(Level { id: level_id, name: "Level 1".into(), order: 0.0, floor_elevation });
    write_document(d, &doc).map_err(other)?;
    crate::import::apply_annotation_scale(d, &doc.defaults);
    enter_space(s, Space::Block(view_block_name(plan_id)))?;
    Ok(json!({ "viewId": plan_id.0, "levelId": level_id.0 }))
}

fn newsheet(s: &mut Session, p: &Value) -> Result<Value> {
    let name = str_param("newsheet", p, "name")?.to_owned();
    let ids = |key: &str| match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(Vec::new()),
        Some(v) => {
            let arr = v.as_array().ok_or_else(|| bad("newsheet", &format!("`{key}` must be an array")))?;
            arr.iter().map(|x| id_value(x).ok_or_else(|| other("No such view"))).collect::<Result<Vec<Id>>>()
        }
    };
    let (views, assemblies) = (ids("viewIds")?, ids("assemblyIds")?);
    // Build on a copy: touching the drawing on a refusal would still record an undo step.
    let mut d = s.doc()?.clone();
    let handles = create_sheet(&mut d, &name, &views, &assemblies).map_err(other)?;
    *s.doc_mut()? = d;
    let hex: Vec<String> = handles.iter().map(|h| format!("{:X}", h.0)).collect();
    Ok(json!({ "layout": name, "viewports": hex }))
}

fn vpview(s: &mut Session, p: &Value) -> Result<Value> {
    let handle =
        p.get("handle").and_then(Value::as_str).and_then(Handle::parse_hex).ok_or_else(|| bad("vpview", "`handle` must be a hex viewport handle"))?;
    let view = match p.get("viewId") {
        None | Some(Value::Null) => None,
        Some(v) => Some(id_value(v).ok_or_else(|| other("No such view"))?),
    };
    // Build on a copy: touching the drawing on a refusal would still record an undo step.
    let mut d = s.doc()?.clone();
    set_viewport_view(&mut d, handle, view).map_err(other)?;
    *s.doc_mut()? = d;
    Ok(json!({ "handle": handle.hex(), "viewId": view.map(|v| v.0) }))
}

/// One end of a `link` call, as given: the entity id (hex handle string or JSON number), the
/// segment index and param. Shapes are `BadParams`; ranges are checked in [`link`].
struct RawAnchor {
    entity: Id,
    index: Value,
    param: f64,
}

fn raw_anchor(p: &Value, end: &str) -> Result<RawAnchor> {
    let q = p.get(end).filter(|q| q.is_object()).ok_or_else(|| bad("link", &format!("`{end}` must be {{entityId, segmentIndex, segmentParam}}")))?;
    let entity = match q.get("entityId") {
        Some(Value::String(h)) => Handle::parse_hex(h).map(|h| Id(h.0)),
        Some(v) => v.as_u64().map(Id),
        None => None,
    }
    .ok_or_else(|| bad("link", &format!("`{end}.entityId` must be a hex handle or a number")))?;
    let index =
        q.get("segmentIndex").filter(|v| v.is_number()).cloned().ok_or_else(|| bad("link", &format!("`{end}.segmentIndex` must be a number")))?;
    let param = q.get("segmentParam").and_then(Value::as_f64).ok_or_else(|| bad("link", &format!("`{end}.segmentParam` must be a number")))?;
    Ok(RawAnchor { entity, index, param })
}

/// TS T282's range check for one end: the param in 0..1, the index a whole number naming a real
/// segment of the entity (left unchecked when the entity is missing — that refusal comes next).
fn anchor_range(p: &DrawingProject<'_>, end: &str, a: &RawAnchor) -> Result<LinkAnchor> {
    if !(0.0..=1.0).contains(&a.param) {
        return Err(other(format!("Link end {end}: segmentParam {} is outside 0..1", a.param)));
    }
    let Some(index) = a.index.as_u64().and_then(|i| usize::try_from(i).ok()) else {
        return Err(other(format!("Link end {end}: segmentIndex {} is not a whole number >= 0", a.index)));
    };
    if let Some(e) = p.entity(a.entity) {
        let count = e.polyline.as_deref().map_or(1, |poly| resolved_segments(poly).len());
        if index >= count {
            let last = count.checked_sub(1).map_or_else(|| "-1".to_owned(), |n| n.to_string());
            return Err(other(format!("Link end {end}: segmentIndex {index} is past the last segment ({last})")));
        }
    }
    Ok(LinkAnchor { entity_id: a.entity, segment_index: index, segment_param: a.param })
}

fn link(s: &mut Session, p: &Value) -> Result<Value> {
    let (ra, rb) = (raw_anchor(p, "a")?, raw_anchor(p, "b")?);
    let (record, unlinked) = {
        let proj = DrawingProject::new(s.doc()?).map_err(other)?;
        let (a, b) = (anchor_range(&proj, "a", &ra)?, anchor_range(&proj, "b", &rb)?);
        let (va, vb) = (proj.entity_view_id(a.entity_id), proj.entity_view_id(b.entity_id));
        let (Some(va), Some(vb)) = (va, vb) else { return Err(other("No such entity")) };
        if va == vb {
            return Err(other("Link ends must be in different views"));
        }
        // LAMB T514: a link exists only where its two lines cross.
        let probe = LinkRecord {
            id: Id(0),
            a,
            b,
            origin: LinkOrigin::Explicit,
            created_at: String::new(),
            created_by: Actor::User { user_id: "local".into() },
            stale: None,
        };
        if !link_still_coincides(&proj, &probe).map_err(other)? {
            return Err(other("Those lines do not cross at a marker"));
        }
        let unlinked = proj.document().unlinked.iter().filter(|u| !crate::maintain::unlink_covers(&proj, u, &probe)).cloned().collect();
        (probe, unlinked)
    };
    let d = s.doc_mut()?;
    let mut doc = read_document(d).map_err(other)?;
    let id = Id(d.new_handle().0);
    doc.links.push(LinkRecord { id, created_at: now(), ..record });
    doc.unlinked = unlinked;
    write_document(d, &doc).map_err(other)?;
    Ok(json!({ "linkId": id.0 }))
}

/// LINK's JSON form: `link.apply`, one undo step.
fn link_json(s: &mut Session, p: &Value) -> Result<Value> {
    s.execute("link.apply", p)
}

/// UNLINK's JSON form: `unlink.apply`, one undo step.
fn unlink_json(s: &mut Session, p: &Value) -> Result<Value> {
    s.execute("unlink.apply", p)
}

fn unlink(s: &mut Session, p: &Value) -> Result<Value> {
    let id = p.get("linkId").and_then(id_value).ok_or_else(|| bad("unlink", "`linkId` is required"))?;
    let mut doc = read_document(s.doc()?).map_err(other)?;
    let Some(gone) = doc.links.iter().position(|l| l.id == id) else { return Err(other("No such link")) };
    let gone = doc.links.remove(gone);
    doc.unlinked.push(crate::schema::UnlinkedPair { a: (gone.a.entity_id, gone.a.segment_index), b: (gone.b.entity_id, gone.b.segment_index) });
    write_document(s.doc_mut()?, &doc).map_err(other)?;
    Ok(Value::Null)
}

// ---------------- interactive machines ----------------

/// The `Plan N` default: one more than the views already of that kind.
pub(crate) fn next_name(s: &Session, prefix: &str, kind: impl Fn(&AnyView) -> bool) -> String {
    let n = s.doc().ok().and_then(|d| read_document(d).ok()).map_or(0, |doc| doc.views.iter().filter(|v| kind(v)).count());
    format!("{prefix} {}", n + 1)
}

/// The LAMB view the session is editing (`Space::Block(view_block_name(id))`), if any.
pub(crate) fn edited_view(s: &Session) -> Option<Id> {
    // Through `space()`: a command that asks for its view when it starts is then known to belong to it.
    let Space::Block(name) = &s.space() else { return None };
    let id = Id(name.strip_prefix("LAMB_VIEW_")?.parse().ok()?);
    let doc = read_document(s.doc().ok()?).ok()?;
    (view_block_name(id) == *name && doc.views.iter().any(|v| v.id() == id)).then_some(id)
}

/// The first layout tab's text while editing a LAMB view (LAMB T466): the edited view's name; None
/// in model space, a layout, or a non-LAMB block.
pub fn view_tab_label(s: &Session) -> Option<String> {
    let id = edited_view(s)?;
    let doc = read_document(s.doc().ok()?).ok()?;
    doc.views.iter().find(|v| v.id() == id).map(|v| v.name().to_owned())
}

/// The answer to a name prompt: typed text, or the default on Enter.
pub(crate) fn name_input(i: Input, default: &str) -> Option<String> {
    match i {
        Input::Enter => Some(default.to_owned()),
        Input::Text(t) | Input::Keyword(t) => {
            let t = t.trim();
            Some(if t.is_empty() { default.to_owned() } else { t.to_owned() })
        }
        _ => None,
    }
}

pub(crate) fn kind_word(v: &AnyView) -> &'static str {
    match v {
        AnyView::Plan(_) => "Plan",
        AnyView::Vertical(v) if v.intent == VerticalIntent::Elevation => "Elevation",
        AnyView::Vertical(_) => "Section",
        _ => "Detail",
    }
}

/// Echo `Plan "Ground" created (view 12).` for a creating command's result.
pub(crate) fn echo_created(s: &mut Session, word: &str, name: &str, r: &Value) -> Option<Id> {
    let id = r.get("viewId").and_then(Value::as_u64).map(Id)?;
    s.echo(format!("{word} \"{name}\" created (view {}).", id.0));
    Some(id)
}

/// Make `space` the edit space (EDITVIEW, NEWPLAN, LAMBPROJECT, a Views palette click). A space
/// the session has never shown (no stored view for it) is fitted with zoom extents, so it doesn't
/// open on whatever window the last space had. A shown reference pane then keeps or
/// swaps the other tile's view, or closes ([`crate::refpane::refresh`]).
pub(crate) fn enter_space(s: &mut Session, space: Space) -> Result<()> {
    let st = s.state_mut()?;
    // Switching views drops the selection (and a half-drawn window), as a layout switch does, so
    // the previous view's grips are not left drawn over the new one. Re-entering the same view
    // keeps it; `previous_selection` is untouched, so Select > Previous still works.
    let switching = st.space != space;
    let previous = st.space.clone();
    if switching {
        st.selection.clear();
    }
    let first_visit = !st.views.iter().any(|(sp, _)| *sp == space);
    st.space = space;
    st.mspace = None;
    if first_visit {
        // A failed fit (no viewport yet) still enters the space.
        let _ = s.zoom_extents();
    }
    if switching {
        s.pending_window = None;
    }
    s.touch();
    // The reference pane follows the edited view.
    crate::refpane::refresh(s, &previous)
}

/// NEWDETAIL: `Enter detail name or [Plan/Section] <Detail N>:`, where `P` / `S` set the detail's
/// cut direction and ask the name again; then edit inside the new detail.
struct NewDetail {
    default: String,
    direction: CutDirection,
}

impl Interactive for NewDetail {
    fn name(&self) -> &'static str {
        "newdetail"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter detail name", Accept::TEXT).kw(&["Plan", "Section"]).default(self.default.clone())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(name) = name_input(i, &self.default) else { return Ok(Step::Continue) };
        let dir = match name.to_ascii_lowercase().as_str() {
            "p" | "plan" => Some((CutDirection::Plan, "<Plan detail>")),
            "s" | "section" => Some((CutDirection::Vertical, "<Section detail>")),
            _ => None,
        };
        if let Some((d, echo)) = dir {
            self.direction = d;
            s.echo(echo);
            return Ok(Step::Continue);
        }
        let dir = if self.direction == CutDirection::Vertical { "vertical" } else { "plan" };
        match newdetail(s, &json!({ "name": name, "cutDirection": dir })) {
            Ok(r) => {
                if let Some(id) = echo_created(s, "Detail", &name, &r) {
                    enter_space(s, Space::Block(view_block_name(id)))?;
                }
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

fn newdetail_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewDetail { default: next_name(s, "Detail", |v| matches!(v, AnyView::Detail(_))), direction: CutDirection::Plan }))
}

/// NEWSECTIONLINE / NEWELEVATIONLINE: two points of the cut line in the edited view, then a name.
struct NewVertical {
    intent: VerticalIntent,
    host: Option<Id>,
    first: Option<Vec2>,
    second: Option<Vec2>,
    /// Begun in a placed section: one click gives a cut perpendicular to it, on its
    /// host plan ([`newviews::perpendicular_cut`]); `host` is the section until then.
    one_click: bool,
}

impl NewVertical {
    fn new(intent: VerticalIntent) -> Self {
        NewVertical { intent, host: None, first: None, second: None, one_click: false }
    }
    fn word(&self) -> &'static str {
        if self.intent == VerticalIntent::Elevation { "Elevation" } else { "Section" }
    }
    fn default_name(&self, s: &Session) -> String {
        let intent = self.intent;
        next_name(s, self.word(), move |v| matches!(v, AnyView::Vertical(v) if v.intent == intent))
    }
}

impl Interactive for NewVertical {
    fn name(&self) -> &'static str {
        if self.intent == VerticalIntent::Elevation { "newelevationline" } else { "newsectionline" }
    }
    fn prompt(&self, s: &Session) -> Prompt {
        match (self.first, self.second) {
            (None, _) if self.one_click => {
                let article = if self.intent == VerticalIntent::Elevation { "an" } else { "a" };
                Prompt::new(format!("Click a point for {article} {} perpendicular to this one", self.word().to_ascii_lowercase()), Accept::POINT)
                    .kw(&[newviews::INFER])
            }
            (None, _) => Prompt::new("Specify first point of cut line", Accept::POINT).kw(&[newviews::INFER]),
            (Some(a), None) => Prompt::new("Specify second point of cut line", Accept::POINT).base(a),
            (Some(_), Some(_)) => Prompt::new(format!("Enter {} name", self.word().to_ascii_lowercase()), Accept::TEXT).default(self.default_name(s)),
        }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.host = edited_view(s);
        let Some(host) = self.host else {
            s.echo("Edit a plan or section first (EDITVIEW).");
            return Ok(Step::Done);
        };
        let doc = read_document(s.doc()?).map_err(other)?;
        if doc.is_site_plan(host) {
            s.echo(SITE_HOST);
            return Ok(Step::Done);
        }
        if doc.is_ceiling_plan(host) {
            s.echo(crate::ceilingplan::CEILING_HOST);
            return Ok(Step::Done);
        }
        self.one_click = newviews::is_placed_vertical(s, host);
        // The command stays in the view it was started in, so it does not promise to open the new one.
        s.echo(if self.intent == VerticalIntent::Elevation {
            "NEWELEVATIONLINE: draw where the building is looked at from; an elevation to draw in is added to the views."
        } else {
            "NEWSECTIONLINE: draw where the building is cut; a section to draw in is added to the views."
        });
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        if self.first.is_none() && newviews::infer_keyword(s, &self.prompt(s), &i) {
            return Ok(Step::Continue);
        }
        if let (true, None, Some(view)) = (self.one_click, self.first, self.host) {
            match i {
                Input::Point(p) => match newviews::perpendicular_cut(s, view, p) {
                    Ok(cut) => {
                        self.host = Some(cut.host_view_id);
                        self.first = Some(Vec2::new(cut.cut_from.x, cut.cut_from.y));
                        self.second = Some(Vec2::new(cut.cut_to.x, cut.cut_to.y));
                    }
                    Err(e) => {
                        s.echo(e.to_string());
                        return Ok(Step::Done);
                    }
                },
                Input::Enter => return Ok(Step::Cancel),
                _ => {}
            }
            return Ok(Step::Continue);
        }
        let (Some(first), Some(second), Some(host)) = (self.first, self.second, self.host) else {
            match i {
                Input::Point(p) if self.first.is_none() => self.first = Some(p),
                Input::Point(p) if self.first.is_some_and(|a| a.dist(p) > 1e-9) => self.second = Some(p),
                Input::Point(_) => return Err(other("The cut line needs two different points")),
                Input::Enter => return Ok(Step::Cancel),
                _ => {}
            }
            return Ok(Step::Continue);
        };
        let default = self.default_name(s);
        let Some(name) = name_input(i, &default) else { return Ok(Step::Continue) };
        let params = json!({
            "name": name,
            "hostViewId": host.0,
            "cutFrom": {"x": first.x, "y": first.y},
            "cutTo": {"x": second.x, "y": second.y},
        });
        match new_vertical(s, &params, self.name(), self.intent) {
            Ok(r) => {
                echo_created(s, self.word(), &name, &r);
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
    fn preview(&self, s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        match (self.first, self.second, self.host) {
            (None, _, Some(view)) if self.one_click => newviews::vertical_preview(s, view, cursor),
            (Some(a), None, _) => vec![EntityKind::Line(Line { a: a.to3(0.0), b: cursor.to3(0.0) })],
            _ => Vec::new(),
        }
    }
}

fn newsectionline_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewVertical::new(VerticalIntent::Section)))
}

fn newelevationline_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(NewVertical::new(VerticalIntent::Elevation)))
}

/// EDITVIEW: `Enter view name or [Model/?] <Model>:`.
struct EditView;

impl Interactive for EditView {
    fn name(&self) -> &'static str {
        "editview"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter view name", Accept::TEXT).kw(&["Model", "?"]).default("Model")
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let text = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => "Model".to_owned(),
            Input::Text(t) | Input::Keyword(t) => t.trim().to_owned(),
            _ => return Ok(Step::Continue),
        };
        if text.is_empty() || text.eq_ignore_ascii_case("model") {
            enter_space(s, Space::Model)?;
            return Ok(Step::Done);
        }
        let doc = read_document(s.doc()?).map_err(other)?;
        if text == "?" {
            let rows: Vec<String> = doc.views.iter().map(|v| format!("{}  {}", kind_word(v), v.name())).collect();
            crate::choices::echo_numbered(s, &rows);
            return Ok(Step::Continue);
        }
        let names: Vec<&str> = doc.views.iter().map(AnyView::name).collect();
        let picked = crate::choices::pick_numbered(&names, &text).map(|n| &doc.views[n]);
        let by_id = || text.parse::<u64>().ok().and_then(|n| doc.views.iter().find(|v| v.id() == Id(n)));
        match picked.or_else(by_id).map(AnyView::id) {
            Some(id) => {
                enter_space(s, Space::Block(view_block_name(id)))?;
                Ok(Step::Done)
            }
            None => Err(other("No such view")),
        }
    }
}

fn editview_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(EditView))
}

/// NEWSHEET: `Enter sheet name <Sheet N>:`, one viewport per view.
struct NewSheet {
    default: String,
}

impl Interactive for NewSheet {
    fn name(&self) -> &'static str {
        "newsheet"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter sheet name", Accept::TEXT).default(self.default.clone())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(name) = name_input(i, &self.default) else { return Ok(Step::Continue) };
        match newsheet(s, &json!({ "name": name })) {
            Ok(r) => {
                let n = r.get("viewports").and_then(Value::as_array).map_or(0, Vec::len);
                s.echo(format!("Sheet \"{name}\" created ({n} viewports)."));
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

fn newsheet_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    let taken = |n: &str| s.doc().is_ok_and(|d| d.layout(n).is_some());
    let default = (1..).map(|n| format!("Sheet {n}")).find(|n| !taken(n)).unwrap_or_default();
    Ok(Box::new(NewSheet { default }))
}

/// Register LAMB with an app process: its commands (a command provider) and its overlay and snap
/// providers. Call before anything builds the command registry. Only the first call registers;
/// later calls return its result.
pub fn install_app() -> std::result::Result<(), &'static str> {
    static DONE: OnceLock<std::result::Result<(), &'static str>> = OnceLock::new();
    *DONE.get_or_init(|| {
        register_command_provider(commands)?;
        crate::overlays::register_providers()
    })
}

/// PANELOCK: toggle (or set, with `on`) the panes' camera lock.
fn panelock(s: &mut Session, p: &Value) -> Result<Value> {
    let on = p.get("on").and_then(Value::as_bool).unwrap_or(!s.panes_locked());
    s.set_panes_locked(on);
    Ok(json!({ "on": on, "message": format!("<Pane lock {}>", if on { "on" } else { "off" }) }))
}

/// GHOSTHIDE: the 3D pane stops drawing ghosted geometry; the message says how much it hides.
fn ghosthide(s: &mut Session, _: &Value) -> Result<Value> {
    crate::scene::set_ghosts_hidden(true);
    let (n, m) = s
        .doc()
        .ok()
        .and_then(|d| crate::scene::scene(d).ok())
        .map_or((0, 0), |sc| (sc.meshes.len() - crate::scene::without_ghosts(&sc).meshes.len(), sc.meshes.len()));
    Ok(json!({ "hidden": true, "message": format!("<Ghosted geometry hidden: {n} of {m} meshes>") }))
}

/// GHOSTSHOW: the 3D pane draws ghosted geometry again.
fn ghostshow(_: &mut Session, _: &Value) -> Result<Value> {
    crate::scene::set_ghosts_hidden(false);
    Ok(json!({ "hidden": false, "message": "<Ghosted geometry shown>" }))
}

/// UCSALIGN: toggle (or set, with `on`) whether ORTHO follows the current pane's rotation.
fn ucsalign(s: &mut Session, p: &Value) -> Result<Value> {
    let on = p.get("on").and_then(Value::as_bool).unwrap_or(s.world_ortho());
    s.set_world_ortho(!on);
    Ok(json!({ "on": on, "message": format!("<UCS align {}>", if on { "on" } else { "off" }) }))
}

/// One LAMB status-bar toggle; the app maps it onto ui-egui's `statusext::StatusToggle`.
#[derive(Clone, Debug, PartialEq)]
pub struct StatusToggle {
    pub label: String,
    pub on: bool,
    pub tip: String,
    pub command: (String, Value),
}

/// The status-bar toggles (LAMB T360): pane LOCK (PANELOCK) and UCS (UCSALIGN), only while the
/// drawing has LAMB views.
pub fn status_toggles(s: &Session) -> Vec<StatusToggle> {
    let has_views = s.doc().ok().and_then(|d| DrawingProject::new(d).ok()).is_some_and(|p| p.views().next().is_some());
    if !has_views {
        return Vec::new();
    }
    vec![
        StatusToggle {
            label: "LOCK".into(),
            on: s.panes_locked(),
            tip: "Pane camera lock (PANELOCK)".into(),
            command: ("panelock".into(), json!({})),
        },
        StatusToggle {
            label: "UCS".into(),
            on: !s.world_ortho(),
            tip: "ORTHO follows the pane's rotation (UCSALIGN, F6)".into(),
            command: ("ucsalign".into(), json!({})),
        },
    ]
}

/// The Object Snap menu's LAMB entries (LAMB T679): Detail snaps (DETAILSNAP), only while the
/// drawing has LAMB views.
pub fn osnap_extras(s: &Session) -> Vec<StatusToggle> {
    let has_views = s.doc().ok().and_then(|d| DrawingProject::new(d).ok()).is_some_and(|p| p.views().next().is_some());
    if !has_views {
        return Vec::new();
    }
    vec![StatusToggle {
        label: "Detail snaps".into(),
        on: crate::overlays::underlay::detail_snaps_on(),
        tip: "Assembled detail lines snap with the running object snaps (DETAILSNAP)".into(),
        command: ("detailsnap".into(), json!({})),
    }]
}

/// Whether the canvas shows its scale bar HUD (LAMB T363): only in a drawing with LAMB views.
pub fn scale_bar_wanted(d: &cadcraft_doc::Drawing) -> bool {
    DrawingProject::new(d).ok().is_some_and(|p| p.views().next().is_some())
}

/// LAMB ▸ <submenu> ▸ <the command's label>: the top-level LAMB menu, grouped by task. Item order
/// inside a submenu is registration order in [`commands`].
const MENU_PROJECT: &[&str] = &["LAMB", "Project", ""];
const MENU_NEW_VIEW: &[&str] = &["LAMB", "New View", ""];
const MENU_VIEW_SETUP: &[&str] = &["LAMB", "View Setup", ""];
const MENU_LEVELS: &[&str] = &["LAMB", "Levels & Cuts", ""];
const MENU_DISPLAY: &[&str] = &["LAMB", "Display", ""];
const MENU_LINKS: &[&str] = &["LAMB", "Links", ""];
const MENU_DETAILS: &[&str] = &["LAMB", "Details", ""];
const MENU_WALLS: &[&str] = &["LAMB", "Walls & Framing", ""];
const MENU_ROLES: &[&str] = &["LAMB", "Line Roles", ""];
const MENU_SHEETS: &[&str] = &["LAMB", "Sheets", ""];
const MENU_NOTES: &[&str] = &["LAMB", "Schedules & Notes", ""];

/// Each menu command's second place: the ordinary menu a drafter would look in (LAMB T773).
const ALSO_SHEET_SET: &[&str] = &["File", "Sheet Set", ""];
const ALSO_INSERT_VIEWS: &[&str] = &["Insert", "Views", ""];
const ALSO_INSERT_SHEETS: &[&str] = &["Insert", "Sheets", ""];
const ALSO_INSERT_SCHEDULES: &[&str] = &["Insert", "Schedules", ""];
const ALSO_BUILDING_VIEWS: &[&str] = &["View", "Building Views", ""];
const ALSO_LEVEL_LINES: &[&str] = &["Format", "Levels & Cut Lines", ""];
const ALSO_LAYER_TOOLS: &[&str] = &["Format", "Layer Tools", ""];
const ALSO_DRAFTING_AIDS: &[&str] = &["Tools", "Drafting Aids", ""];
const ALSO_DRAWING_CHECK: &[&str] = &["Tools", "Drawing Check", ""];
const ALSO_DRAW_WALLS: &[&str] = &["Draw", "Walls & Framing", ""];
const ALSO_DRAW_DETAILS: &[&str] = &["Draw", "Details", ""];
const ALSO_DIMENSION: &[&str] = &["Dimension", ""];
const ALSO_DRAW_TEXT: &[&str] = &["Draw", "Text", ""];
const ALSO_LINKED_LINES: &[&str] = &["Modify", "Linked Lines", ""];
const ALSO_MODIFY_WALLS: &[&str] = &["Modify", "Walls & Details", ""];
const ALSO_TOOLS: &[&str] = &["Tools", ""];

/// The LAMB commands, for `register_command_provider`.
pub fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("lambproject", "Start Project", lambproject).menu(MENU_PROJECT).also(ALSO_TOOLS),
        CommandSpec::new("dxfimport", "Import DXF as View", crate::dxfimport::dxfimport)
            .params("{path | data: base64, fileName?, name?, unitScale?} → {viewId, imported, skipped: {TYPE: n}}")
            .interactive(crate::dxfimport::dxfimport_machine),
        CommandSpec::new("makeview", "Make View", crate::makeview::makeview)
            .alias(&["mkv"])
            .params("{handles: [hex], viewId?, name?} → {viewId, moved}")
            .menu(MENU_PROJECT)
            .also(ALSO_INSERT_VIEWS)
            .interactive(crate::makeview::makeview_machine),
        CommandSpec::new("newplan", "New Plan", newplan).alias(&["npl"]).params("{name, site?: true}").menu(MENU_NEW_VIEW).also(ALSO_INSERT_VIEWS).interactive(newviews::newplan_machine),
        CommandSpec::new("newoffsetplan", "New Offset Plan", newviews::newoffsetplan)
            .alias(&["np"])
            .params("{mode: \"offset\"|\"height\", fromViewId, floorToFloorMm | floorElevationMm, name?, cutHeightMm?, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(newviews::newoffsetplan_machine),
        CommandSpec::new("newplanline", "Plan Here", newviews::newplanline)
            .alias(&["npln"])
            .params("{fromVerticalViewId, localPoint:{x,y}, name?, cutHeightMm?, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(newviews::newplanline_machine),
        CommandSpec::new("newceilingplan", "New Ceiling Plan", crate::ceilingplan::newceilingplan)
            .alias(&["ncp"])
            .params("{viewId?, at:{x,y}, name?, planViewId?} → {viewId, levelId}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(crate::ceilingplan::newceilingplan_machine),
        CommandSpec::new("newsectionline", "New Section Line", newsectionline)
            .alias(&["nsl"])
            .params("{name, hostViewId, cutFrom:{x,y}, cutTo:{x,y}, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(newsectionline_machine),
        CommandSpec::new("newelevationline", "New Elevation Line", newelevationline)
            .alias(&["nel"])
            .params("{name, hostViewId, cutFrom:{x,y}, cutTo:{x,y}, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(newelevationline_machine),
        CommandSpec::new("newoffsetsection", "New Offset Section", crate::offsetviews::newoffsetsection)
            .alias(&["nos"])
            .params("{fromViewId, offsetMm, name?, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(crate::offsetviews::newoffsetsection_machine),
        CommandSpec::new("newoffsetelevation", "New Offset Elevation", crate::offsetviews::newoffsetelevation)
            .alias(&["noe"])
            .params("{fromViewId, offsetMm, name?, inferLines?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(crate::offsetviews::newoffsetelevation_machine),
        CommandSpec::new("newdetail", "New Detail", newdetail).params("{name, cutDirection?}").menu(MENU_NEW_VIEW).also(ALSO_INSERT_VIEWS).interactive(newdetail_machine),
        CommandSpec::new("duplicateview", "Duplicate View", crate::viewlife::duplicateview)
            .params("{viewId?, name?}")
            .menu(MENU_NEW_VIEW)
            .also(ALSO_INSERT_VIEWS)
            .interactive(crate::viewlife::duplicateview_machine),
        CommandSpec::new("newsheet", "New Sheet", newsheet).alias(&["nsh"]).params("{name, viewIds?, assemblyIds?}").interactive(newsheet_machine),
        CommandSpec::new("detailsheets", "Detail Sheets", crate::detailsheets::detailsheets)
            .alias(&["dsh"])
            .params("{prefix?, perSheet?}")
            .menu(MENU_SHEETS)
            .also(ALSO_INSERT_SHEETS)
            .interactive(crate::detailsheets::detailsheets_machine),
        CommandSpec::new("sheetset", "Sheet Set", crate::sheetset::sheetset).alias(&["sset"]).params("{pdf?}").menu(MENU_SHEETS).also(ALSO_SHEET_SET),
        CommandSpec::new("setcheck", "Check Sheet Set", crate::setcheck::setcheck)
            .alias(&["scheck"])
            .params("{} → {findings: [{kind, sheet?, viewId?, text}], reviewIssues, message}")
            .noundo()
            .menu(MENU_SHEETS)
            .also(ALSO_SHEET_SET),
        CommandSpec::new("sheetorder", "Sheet Order", crate::sheetset::sheetorder)
            .alias(&["sord"])
            .params("{layout, step?, before?, after?} → {order, message}")
            .menu(MENU_SHEETS)
            .also(ALSO_SHEET_SET)
            .interactive(crate::sheetset::sheetorder_machine),
        CommandSpec::new("enlargedsheet", "Enlarged Sheet", crate::sheetset::enlargedsheet)
            .alias(&["esheet"])
            .params("{viewId, from, to, scale?, show?} → {layout, viewId, scale, show, viewport, message}")
            .menu(MENU_SHEETS)
            .also(ALSO_INSERT_SHEETS)
            .interactive(crate::sheetset::enlargedsheet_machine),
        CommandSpec::new("sheetsize", "Sheet Size", crate::sheetset::sheetsize)
            .alias(&["ssize"])
            .params("{paper} → {paper, widthMm, heightMm, message}")
            .menu(MENU_SHEETS)
            .also(ALSO_INSERT_SHEETS)
            .interactive(crate::sheetset::sheetsize_machine),
        CommandSpec::new("titleblock", "Title Block", crate::titleblock::titleblock)
            .alias(&["tblock"])
            .params("{project?, client?, address?, drawnBy?, date?, north?} → {project, client, address, drawnBy, date, north}")
            .menu(MENU_SHEETS)
            .also(ALSO_INSERT_SHEETS)
            .interactive(crate::titleblock::titleblock_machine),
        CommandSpec::new("sheettitle", "Sheet Title", crate::titleblock::sheettitle)
            .alias(&["stitle"])
            .params("{layout?, title} → {layout, title, message}")
            .menu(MENU_SHEETS)
            .also(ALSO_INSERT_SHEETS)
            .interactive(crate::titleblock::sheettitle_machine),
        CommandSpec::new("issue", "Issue", crate::titleblock::issue)
            .alias(&["iss"])
            .params("{description, date?, revision?, sheets?} | {remove} → {issues, message}")
            .menu(MENU_SHEETS)
            .also(ALSO_SHEET_SET)
            .interactive(crate::titleblock::issue_machine),
        CommandSpec::new("bomtable", "Framing BOM", crate::bom::bomtable)
            .alias(&["bom"])
            .params("{layout?, at?}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::bom::bomtable_machine),
        CommandSpec::new("stocksize", "Stock Size", crate::stocksize::stocksize)
            .alias(&["stk"])
            .params("{layer, length? | width?, height? | clear?: bool} → {layer, size: {lengthMm} | {widthMm, heightMm} | null, message}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::stocksize::stocksize_machine),
        CommandSpec::new("openingschedule", "Opening Schedule", crate::schedule::openingschedule)
            .alias(&["osch"])
            .params("{layout?, at?}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::schedule::openingschedule_machine),
        CommandSpec::new("openingnote", "Opening Note", crate::openingnote::openingnote)
            .alias(&["onote"])
            .params("{viewId?, at, type?, remarks?, height?, sill?, mark?} → {mark, type, remarks, height, sill, typedMark, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::openingnote::openingnote_machine),
        CommandSpec::new("room", "Room", crate::rooms::room)
            .alias(&["rm"])
            .params("{viewId?, at, name, number?} → {id, name, number, area_m2, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::rooms::room_machine),
        CommandSpec::new("roomfinish", "Room Finishes", crate::roomfinish::roomfinish)
            .alias(&["rfin"])
            .params("{viewId?, at?, rooms?, floor?, walls?, ceiling?, height?} → {rooms: [{number, name, floor, walls, ceiling, height}], message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::roomfinish::roomfinish_machine),
        CommandSpec::new("roomschedule", "Room Schedule", crate::rooms::roomschedule)
            .alias(&["rsch"])
            .params("{layout?, at?} → {layout, handle, rows: [{number, name, level, area_m2, floor, walls, ceiling, height}], message}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::rooms::roomschedule_machine),
        CommandSpec::new("walltypes", "Wall Types", crate::walltypes::walltypes)
            .alias(&["wtype"])
            .params("{layout?, at?} → {layout, handle, rows: [{mark, detail, buildUp, thicknessMm, repeats, usedIn}], message}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::walltypes::walltypes_machine),
        CommandSpec::new("floorareas", "Floor Areas", crate::floorareas::floorareas)
            .alias(&["farea"])
            .params("{layout?, at?} → {layout, handle, rows: [{level, plan, gross_m2, inside_m2}], notMeasured, lot: {plan, area_m2, footprint_m2, coverage} | null, message}")
            .menu(MENU_NOTES)
            .also(ALSO_INSERT_SCHEDULES)
            .interactive(crate::floorareas::floorareas_machine),
        CommandSpec::new("walltags", "Wall Tags", crate::walltypes::walltags)
            .alias(&["wtag"])
            .params("{viewId?, off?} → {viewId, tags, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::walltypes::walltags_machine),
        CommandSpec::new("generalnote", "General Note", crate::titleblock::generalnote)
            .alias(&["gnote"])
            .params("{text} | {remove} | {text, at} → {notes, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::titleblock::generalnote_machine),
        CommandSpec::new("detailnotes", "Detail Notes", crate::detailnotes::detailnotes)
            .alias(&["dnote"])
            .params("{viewId?, off?} → {viewId, notes, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::detailnotes::detailnotes_machine),
        CommandSpec::new("revdelta", "Revision Delta", crate::titleblock::revdelta)
            .alias(&["rdelta"])
            .params("{issue, at, layout?} → {issue, layout, handle, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DRAW_TEXT)
            .interactive(crate::titleblock::revdelta_machine),
        CommandSpec::new("autodim", "Dimension Plan", crate::autodim::autodim)
            .alias(&["adim"])
            .params("{view?, off?, interior?, locate?} → {view, dimensions, interior, locate, message}")
            .menu(MENU_NOTES)
            .also(ALSO_DIMENSION)
            .interactive(crate::autodim::autodim_machine),
        CommandSpec::new("layerhatch", "Layer Hatch", crate::layerhatch::layerhatch)
            .alias(&["lhatch"])
            .params("{layer, pattern?, scale?, angle?, transparency?, off?} → {layer, hatch, message}")
            .menu(MENU_NOTES)
            .also(ALSO_LAYER_TOOLS)
            .interactive(crate::layerhatch::layerhatch_machine),
        CommandSpec::new("layerhatches", "Layer Hatches", crate::layerhatch::layerhatches)
            .alias(&["lhs"])
            .params("{view?, on} → {view, on, fills, message}")
            .menu(MENU_NOTES)
            .also(ALSO_LAYER_TOOLS)
            .interactive(crate::layerhatch::layerhatches_machine),
        CommandSpec::new("layerfills", "Layer Fills", crate::layerhatch::layerfills)
            .params("{view?} → {view, on, fills: [{layer, pattern, loop, holes}]}")
            .noundo().menu(MENU_NOTES).also(ALSO_LAYER_TOOLS),
        CommandSpec::new("vpview", "Viewport View", vpview).params("{handle, viewId | null} → {handle, viewId}"),
        CommandSpec::new("editview", "Edit View", editview).params("{viewId?}").noundo().menu(MENU_VIEW_SETUP).also(ALSO_BUILDING_VIEWS).interactive(editview_machine),
        CommandSpec::new("viewprops", "View Properties", crate::viewprops::viewprops)
            .params("{mode: rename|cutElevation|intent|flip|cutOffset, viewId, name | cutElevation | intent: section|elevation | flipped | offsetMm}")
            .menu(MENU_VIEW_SETUP)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::viewprops::viewprops_machine),
        CommandSpec::new("hideview", "Hide View", crate::hideview::hideview)
            .params("{viewId?} → {droppedLinks}")
            .menu(MENU_VIEW_SETUP)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::hideview::hideview_machine),
        CommandSpec::new("unhideview", "Unhide View", crate::hideview::unhideview)
            .params("{viewId} → {restoredLinks, droppedLinks}")
            .menu(MENU_VIEW_SETUP)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::hideview::unhideview_machine),
        CommandSpec::new("unplaceview", "Unplace View", crate::viewlife::unplaceview)
            .params("{viewId?}")
            .interactive(crate::viewlife::unplaceview_machine),
        CommandSpec::new("level", "Level", crate::viewlife::level)
            .params("{mode: \"create\", name, floorElevationMm, order?} | {mode: \"rename\", levelId, name} | {mode: \"elevation\", levelId, floorElevationMm}")
            .menu(MENU_LEVELS)
            .also(ALSO_LEVEL_LINES)
            .interactive(crate::viewlife::level_machine),
        CommandSpec::new("levelline", "Level Line", crate::levellinecmd::levelline)
            .alias(&["lvl"])
            .params("{levelId, elevation}")
            .menu(MENU_LEVELS)
            .also(ALSO_LEVEL_LINES)
            .interactive(crate::levellinecmd::levelline_machine),
        CommandSpec::new("cutline", "Cut Line", crate::cutlinecmd::cutline)
            .alias(&["cl"])
            .params("{planViewId, elevation} | {viewId, offsetMm}")
            .menu(MENU_LEVELS)
            .also(ALSO_LEVEL_LINES)
            .interactive(crate::cutlinecmd::cutline_machine),
        CommandSpec::new("viewhole", "View Hole", crate::holes::viewhole)
            .alias(&["vhole"])
            .params("{boundary?, source?, remove?: bool} → {holes} | {boundary, source, sourceName}")
            .menu(MENU_LEVELS)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::holes::viewhole_machine),
        CommandSpec::new("gridname", "Grid Name", crate::gridname::gridname)
            .alias(&["gn"])
            .params("{viewId?, entityId, segmentIndex, name} | {grid, name} → {grid, name, message}")
            .menu(MENU_LEVELS)
            .also(ALSO_LEVEL_LINES)
            .interactive(crate::gridname::gridname_machine),
        CommandSpec::new("heightmark", "Height or Slope Mark", crate::heightmarks::heightmark)
            .alias(&["hmark"])
            .params("{viewId?, at:{x,y}, kind?: \"height\"|\"slope\", remove?: bool} → {id, message}")
            .noundo()
            .menu(MENU_LEVELS)
            .also(ALSO_DIMENSION)
            .interactive(crate::heightmarks::heightmark_machine),
        CommandSpec::new("refpane", "Reference Pane", crate::refpane::refpane)
            .params("{on?: bool, viewId?}")
            .noundo()
            .menu(MENU_DISPLAY)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::refpane::refpane_machine),
        CommandSpec::new("underlay", "Underlay", crate::overlays::underlay::underlay)
            .params("{viewId?}")
            .noundo()
            .menu(MENU_DISPLAY)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::overlays::underlay::underlay_machine),
        CommandSpec::new("detailsnap", "Detail Snaps", crate::overlays::underlay::detailsnap)
            .params("{on?: bool}")
            .noundo()
            .menu(MENU_DISPLAY)
            .also(ALSO_DRAFTING_AIDS)
            .interactive(crate::overlays::underlay::detailsnap_machine),
        CommandSpec::new("panelock", "Pane Lock", panelock).params("{on?: bool}").noundo().menu(MENU_DISPLAY).also(ALSO_BUILDING_VIEWS),
        CommandSpec::new("ucsalign", "UCS Align", ucsalign).params("{on?: bool}").key("F6").noundo().transparent().menu(MENU_DISPLAY).also(ALSO_DRAFTING_AIDS),
        CommandSpec::new("ghosthide", "Ghost Hide", ghosthide).params("{}").noundo().menu(MENU_DISPLAY).also(ALSO_BUILDING_VIEWS),
        CommandSpec::new("ghostshow", "Ghost Show", ghostshow).params("{}").noundo().menu(MENU_DISPLAY).also(ALSO_BUILDING_VIEWS),
        // The typed/menu forms are outside undo; each link or unlink they make is its own step,
        // recorded by the `.apply` spec they run through (see `crate::linkcmds`).
        CommandSpec::new("link", "Link", link_json)
            .alias(&["lk"])
            .params("{a:{entityId, segmentIndex, segmentParam}, b:{…}}")
            .noundo()
            .menu(MENU_LINKS)
            .also(ALSO_LINKED_LINES)
            .interactive(crate::linkcmds::link_machine),
        CommandSpec::new("unlink", "Unlink", unlink_json)
            .alias(&["ulk"])
            .params("{linkId}")
            .noundo()
            .menu(MENU_LINKS)
            .also(ALSO_LINKED_LINES)
            .interactive(crate::linkcmds::unlink_machine),
        CommandSpec::new("showlinks", "Show Links", crate::querycmds::showlinks)
            .alias(&["sl"])
            .params("{handle?}")
            .noundo()
            .menu(MENU_LINKS)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::querycmds::showlinks_machine),
        CommandSpec::new("detailtag", "Detail Tag", crate::detailtags::detailtag)
            .alias(&["dtag"])
            .params("{detailViewId | library: a saved detail's path, corner?: bool, flip?: bool, tip:{x,y}, bubble:{x,y}}")
            .menu(MENU_DETAILS)
            .also(ALSO_DRAW_DETAILS)
            .interactive(crate::detailtags::detailtag_machine),
        CommandSpec::new("detailtags", "Detail Tags Report", crate::detailtags::detailtags).params("{viewId?}").noundo().menu(MENU_DETAILS).also(ALSO_DRAWING_CHECK),
        CommandSpec::new("detailref", "Detail Reference", crate::detailref::detailref)
            .params("{handle?, kind?: exterior_face|interior_face|structural_centre|grid}")
            .menu(MENU_DETAILS)
            .also(ALSO_DRAW_DETAILS)
            .interactive(crate::detailref::detailref_machine),
        CommandSpec::new("repeat", "Repeat", crate::repeats::repeat).params("{dimension?, handles?: [handle], copies?: [handle]}").menu(MENU_DETAILS).also(ALSO_MODIFY_WALLS).interactive(crate::repeats::repeat_machine),
        CommandSpec::new("detailflip", "Detail Flip", crate::detailtags::detailflip)
            .params("{handle} → {handle, flip}")
            .menu(MENU_DETAILS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::detailtags::detailflip_machine),
        CommandSpec::new("detailsave", "Save Detail", crate::detaillib::detailsave)
            .params("{viewId?, to?: project|company, type?: folder name, overwrite?: bool} → {path, name, type}")
            .noundo()
            .menu(MENU_DETAILS)
            .also(ALSO_DRAW_DETAILS)
            .interactive(crate::detaillib::detailsave_machine),
        CommandSpec::new("detaillibrary", "Detail Library", crate::detaillib::detaillibrary)
            .params("{company?: folder path|null} → {project, company, details: [{name, direction, type, path, library}]}")
            .noundo()
            .menu(MENU_DETAILS)
            .also(ALSO_DRAW_DETAILS)
            .interactive(crate::detaillib::detaillibrary_machine),
        CommandSpec::new("outsidepoint", "Outside Point", crate::outside::outsidepoint)
            .params("{point:{x,y}}")
            .interactive(crate::outside::outsidepoint_machine),
        CommandSpec::new("assemblyplan", "Assembly Plan", crate::assembly::assemblyplan)
            .params("{viewId, mitre?: bool}")
            .menu(MENU_WALLS)
            .also(ALSO_DRAW_WALLS)
            .interactive(crate::assembly::assemblyplan_machine),
        CommandSpec::new("assemblyview", "Assembly View", crate::asmview::assemblyview)
            .alias(&["asv"])
            .params("{viewId?} → {block}")
            .noundo()
            .menu(MENU_WALLS)
            .also(ALSO_DRAW_WALLS)
            .interactive(crate::asmview::assemblyview_machine),
        CommandSpec::new("wallrun", "Wall Run", crate::wallrun::wallrun)
            .params("{viewId, point}")
            .noundo()
            .menu(MENU_WALLS)
            .also(ALSO_DRAW_WALLS)
            .interactive(crate::wallrun::wallrun_machine),
        CommandSpec::new("wallfit", "Wall Fit", crate::wallfit::wallfit)
            .params("{viewId, runs?: [index], hold?: reference|exterior|interior|centre}")
            .menu(MENU_WALLS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::wallfit::wallfit_machine),
        CommandSpec::new("wallconflicts", "Wall Conflicts", crate::assembly::wallconflicts)
            .params("{viewId}")
            .noundo()
            .menu(MENU_WALLS)
            .also(ALSO_DRAWING_CHECK)
            .interactive(crate::assembly::wallconflicts_machine),
        CommandSpec::new("studgrid", "Stud Grid", crate::studgrid::studgrid)
            .params("{point:{x,y}, pitch?: mm} → {handle, pitch}")
            .menu(MENU_WALLS)
            .also(ALSO_DRAW_WALLS)
            .interactive(crate::studgrid::studgrid_machine),
        CommandSpec::new("studmove", "Move Stud", crate::studgrid::studmove)
            .alias(&["smv"])
            .params("{point:{x,y}} → {handle}")
            .menu(MENU_WALLS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::studgrid::studmove_machine),
        CommandSpec::new("restorefillets", "Restore Fillets", crate::restorecorners::restorefillets)
            .alias(&["rfillet"])
            .params("{handles?} → {restored, polylines, skipped, message}")
            .menu(MENU_WALLS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::restorecorners::restorefillets_machine),
        CommandSpec::new("restorechamfers", "Restore Chamfers", crate::restorecorners::restorechamfers)
            .alias(&["rchamfer"])
            .params("{handles?, distance1: mm, distance2?: mm} → {restored, polylines, skipped, message}")
            .menu(MENU_WALLS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::restorecorners::restorechamfers_machine),
        CommandSpec::new("applycorners", "Apply Corners", crate::restorecorners::applycorners)
            .alias(&["acorner"])
            .params("{handles?} → {applied, polylines, skipped, message}")
            .menu(MENU_WALLS)
            .also(ALSO_MODIFY_WALLS)
            .interactive(crate::restorecorners::applycorners_machine),
        CommandSpec::new("resolve", "Review Issues", crate::resolvecmd::resolve)
            .alias(&["res"])
            .params("{}")
            .noundo()
            .menu(MENU_WALLS)
            .also(ALSO_DRAWING_CHECK)
            .interactive(crate::resolvecmd::resolve_machine),
        CommandSpec::new("setrole", "Set Role", crate::entitycmds::setrole)
            .params("{handles?, role: cut|seen|datum|view_clip|annotation|reference|bylayer}")
            .menu(MENU_ROLES)
            .also(ALSO_LINKED_LINES)
            .interactive(crate::entitycmds::setrole_machine),
        CommandSpec::new("layerrole", "Layer Default Role", crate::entitycmds::layerrole)
            .params("{layer, role: cut|seen|datum|view_clip|annotation|reference}")
            .menu(MENU_ROLES)
            .also(ALSO_LAYER_TOOLS)
            .interactive(crate::entitycmds::layerrole_machine),
        CommandSpec::new("accept", "Accept AI Line", crate::entitycmds::accept)
            .alias(&["acc"])
            .params("{handles?}")
            .menu(MENU_ROLES)
            .also(ALSO_LINKED_LINES)
            .interactive(crate::entitycmds::accept_machine),
        CommandSpec::new("link.apply", "Link", link).params("{a:{entityId, segmentIndex, segmentParam}, b:{…}}"),
        CommandSpec::new("heightmark.apply", "Height or Slope Mark", crate::heightmarks::apply)
            .params("{viewId?, at:{x,y}, kind?: \"height\"|\"slope\", remove?: bool, reach?: mm} → {id, message}"),
        CommandSpec::new("unlink.apply", "Unlink", unlink).params("{linkId}"),
        CommandSpec::new("lambopen", "Import TS-app Project", crate::lambopen::lambopen)
            .params("{path} → {views, entities, skipped: {kind: n}, droppedLinks, unknownLayers, document}")
            .noundo()
            .interactive(crate::lambopen::lambopen_machine),
        CommandSpec::new("lambsave", "Export TS-app Project", crate::lambopen::lambsave)
            .params("{path} → {views, entities, skipped: {kind: n}, droppedTags, unknownPatterns, path}")
            .noundo()
            .interactive(crate::lambopen::lambsave_machine),
        CommandSpec::new("assemblysource", "Assembly Source", crate::asmview::assemblysource)
            .params("{point:{x,y}, viewId?, aperture?: mm} → {view, run, junction, detail, kind, layer, sources} | null")
            .noundo(),
        CommandSpec::new(crate::assistant::ID, "Apply Assistant Script", crate::assistant::apply).params("{steps:[{command, params}], proposalId?}"),
        CommandSpec::new(crate::assistant::PROMPT_ID, "Assistant Prompt", crate::assistant::prompt_cmd).params("{message}").noundo(),
        CommandSpec::new(crate::assistant::START_ID, "Assistant Start", crate::assistant::start_cmd).params("{message, dryRun?}").noundo(),
        CommandSpec::new(crate::assistant::RESUME_ID, "Assistant Resume", crate::assistant::resume_cmd).params("{turn, reply}").noundo(),
        CommandSpec::new(crate::assistant::GHOST_ID, "Assistant Ghost", crate::assistant::ghost_cmd).params("{steps?}").noundo(),
        CommandSpec::new("query", "Query", crate::querycmds::query)
            .params("{viewId?, layerName?, role?, kind?, closed?, near?: {entityIds?, layerName?, minMm?, maxMm?}, include?: \"geometry\", limit?}")
            .noundo(),
        CommandSpec::new("placeview", "Place View", crate::viewlife::placeview)
            .alias(&["pv"])
            .params("{viewId, kind: \"plan\", levelId, cutElevation, transform} | {viewId, kind: \"vertical\", cutLine, hostViewId, transform, intent?}")
            .menu(MENU_VIEW_SETUP)
            .also(ALSO_BUILDING_VIEWS)
            .interactive(crate::viewlife::placeview_machine),
    ]
}

#[cfg(test)]
mod tests {
    //! The interactive forms, driven like the command line. The command registry is process-global:
    //! every test calls [`install_app`] first, which registers once.
    use super::*;
    use cadcraft_engine::command_specs;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;

    fn session() -> std::result::Result<Session, Box<dyn std::error::Error>> {
        install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        Ok(s)
    }

    fn views(s: &Session) -> std::result::Result<Vec<AnyView>, Box<dyn std::error::Error>> {
        Ok(read_document(s.doc()?)?.views)
    }

    fn space(s: &Session) -> std::result::Result<Space, Box<dyn std::error::Error>> {
        Ok(s.state()?.space.clone())
    }

    fn text(s: &mut Session, t: &str) -> Result<()> {
        s.input(Input::Text(t.into()))
    }

    /// NEWPLAN's `Floating` option: a floating plan named `name`, edited.
    fn floating_plan(s: &mut Session, name: &str) -> Result<()> {
        s.start("newplan")?;
        s.input(Input::Keyword("Floating".into()))?;
        text(s, name)
    }

    #[test]
    fn the_lamb_menu_groups_every_command_by_task() -> R {
        install_app()?;
        let groups: [(&str, &[&str]); 11] = [
            ("Project", &["lambproject", "makeview"]),
            (
                "New View",
                &[
                    "newplan",
                    "newoffsetplan",
                    "newplanline",
                    "newceilingplan",
                    "newsectionline",
                    "newelevationline",
                    "newoffsetsection",
                    "newoffsetelevation",
                    "newdetail",
                    "duplicateview",
                ],
            ),
            ("View Setup", &["editview", "viewprops", "hideview", "unhideview", "placeview"]),
            ("Levels & Cuts", &["level", "levelline", "cutline", "viewhole", "gridname", "heightmark"]),
            ("Display", &["refpane", "underlay", "detailsnap", "panelock", "ucsalign", "ghosthide", "ghostshow"]),
            ("Links", &["link", "unlink", "showlinks"]),
            ("Details", &["detailtag", "detailtags", "detailref", "repeat", "detailflip", "detailsave", "detaillibrary"]),
            (
                "Walls & Framing",
                &[
                    "assemblyplan",
                    "assemblyview",
                    "wallrun",
                    "wallfit",
                    "wallconflicts",
                    "studgrid",
                    "studmove",
                    "restorefillets",
                    "restorechamfers",
                    "applycorners",
                    "resolve",
                ],
            ),
            ("Line Roles", &["setrole", "layerrole", "accept"]),
            ("Sheets", &["detailsheets", "sheetset", "setcheck", "sheetorder", "enlargedsheet", "sheetsize", "titleblock", "sheettitle", "issue"]),
            (
                "Schedules & Notes",
                &[
                    "bomtable",
                    "stocksize",
                    "openingschedule",
                    "openingnote",
                    "room",
                    "roomfinish",
                    "roomschedule",
                    "walltypes",
                    "floorareas",
                    "walltags",
                    "generalnote",
                    "detailnotes",
                    "revdelta",
                    "autodim",
                    "layerhatch",
                    "layerhatches",
                    "layerfills",
                ],
            ),
        ];
        let ours: Vec<&str> = commands().iter().map(|c| c.id).collect();
        let specs: Vec<_> = command_specs().iter().filter(|c| ours.contains(&c.id)).collect();
        for (sub, ids) in groups {
            let got: Vec<&str> = specs.iter().filter(|c| c.menu.first() == Some(&"LAMB") && c.menu.get(1) == Some(&sub)).map(|c| c.id).collect();
            assert_eq!(got, ids, "{sub}");
            for c in specs.iter().filter(|c| ids.contains(&c.id)) {
                assert_eq!(c.menu, ["LAMB", sub, ""], "{}", c.id);
            }
        }
        let menued = specs.iter().filter(|c| !c.menu.is_empty()).count();
        assert_eq!(menued, groups.iter().map(|(_, ids)| ids.len()).sum::<usize>(), "every menu item is in a listed submenu");
        assert!(specs.iter().all(|c| c.menu.first() != Some(&"View")), "View ▸ LAMB is gone");
        for id in ["lambopen", "lambsave", "newsheet", "unplaceview", "dxfimport"] {
            let c = command_specs().iter().find(|c| c.id == id).ok_or(id)?;
            assert!(c.interactive.is_some(), "{id}");
        }
        // Every command is typed only, or has a place under LAMB and one in an ordinary menu.
        // Ids with a dot (`link.apply`, `assistant.start`) are run by other code, never by hand.
        let typed = ["lambopen", "lambsave", "newsheet", "unplaceview", "dxfimport", "outsidepoint", "vpview", "query", "assemblysource"];
        for c in &specs {
            if typed.contains(&c.id) || c.id.contains('.') {
                assert!(c.menu.is_empty() && c.also.is_empty(), "{} is typed only", c.id);
            } else {
                assert_eq!(c.menu.first(), Some(&"LAMB"), "{}", c.id);
                assert!(c.also.first().is_some_and(|top| *top != "LAMB"), "{} has no place outside the LAMB menu", c.id);
                assert_eq!(c.also.last(), Some(&""), "{} shows its own label", c.id);
            }
        }
        // One-shot commands with no prompts; everything else on the menu prompts.
        let one_shot = ["lambproject", "panelock", "ucsalign", "ghosthide", "ghostshow", "detailtags", "sheetset", "setcheck", "layerfills"];
        for (sub, ids) in groups {
            for id in ids.iter().filter(|id| !one_shot.contains(id)) {
                let c = command_specs().iter().find(|c| c.id == *id).ok_or(*id)?;
                assert!(c.interactive.is_some(), "{sub} ▸ {id} has an interactive form");
            }
        }
        assert_eq!(command_specs().iter().find(|c| c.id == "resolve").map(|c| c.label), Some("Review Issues"));
        Ok(())
    }

    #[test]
    fn newplan_floating_takes_the_default_name_enters_it_and_undoes() -> R {
        let mut s = session()?;
        s.start("newplan")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("New plan or [Height/Floating/Site/Infer] <Height>:"));
        s.input(Input::Text("f".into()))?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter plan name <Plan 1>:"));
        s.input(Input::Enter)?;
        let v = views(&s)?;
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name(), "Plan 1");
        assert!(v[0].placement().is_none(), "floating on request");
        assert_eq!(space(&s)?, Space::Block(view_block_name(v[0].id())));
        assert!(s.log.iter().any(|l| l == &format!("Plan \"Plan 1\" created (view {}).", v[0].id().0)), "{:?}", s.log);

        s.undo()?;
        assert!(views(&s)?.is_empty(), "undo removes the plan");
        assert_eq!(space(&s)?, Space::Model, "undo leaves the removed view's block");
        Ok(())
    }

    #[test]
    fn newplan_site_makes_and_opens_a_site_plan_in_one_undo_step() -> R {
        let mut s = session()?;
        for want in ["Site Plan", "Site Plan 2"] {
            s.start("newplan")?;
            s.input(Input::Text("s".into()))?;
            assert_eq!(s.current_prompt().map(|p| p.display()), Some(format!("Enter plan name <{want}>:")));
            s.input(Input::Enter)?;
            let v = views(&s)?;
            let v = v.last().ok_or("no view")?;
            assert_eq!(v.name(), want);
            assert_eq!(space(&s)?, Space::Block(view_block_name(v.id())));
            assert!(read_document(s.doc()?)?.is_site_plan(v.id()));
        }
        s.undo()?;
        assert_eq!((views(&s)?.len(), read_document(s.doc()?)?.site_plans.len()), (1, 1), "undo removes it whole");
        s.execute("newplan", &json!({ "name": "Loose" }))?;
        assert_eq!(read_document(s.doc()?)?.site_plans.len(), 1);
        assert!(s.execute("newplan", &json!({ "name": "X", "site": "yes" })).is_err());
        Ok(())
    }

    /// LAMB T507: NEWPLAN in an empty drawing places the plan, so a section drawn in it derives.
    #[test]
    fn newplan_places_by_default_and_a_section_in_it_derives() -> R {
        use lamb_core::derivation::markers::{compute_cut_lines_for_view, compute_markers_for_view};
        use lamb_core::derivation::reference::find_eligible_reference_views;
        let mut s = session()?;
        s.start("newplan")?;
        s.input(Input::Enter)?; // Height
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Specify absolute floor elevation"));
        s.input(Input::Enter)?; // 0
        assert!(s.running.is_none());
        let doc = read_document(s.doc()?)?;
        let level = doc.levels.first().ok_or("no level")?;
        assert_eq!((doc.levels.len(), level.name.as_str(), level.floor_elevation.value, level.order), (1, "Level 1", 0.0, 0.0));
        let plan = doc.views.first().ok_or("no plan")?.id();
        assert_eq!(
            doc.views[0].placement(),
            Some(&Placement::Plan { level_id: level.id, cut_elevation: doc.defaults.default_cut_height_mm, transform: IDENTITY_TRANSFORM })
        );
        assert_eq!(space(&s)?, Space::Block(view_block_name(plan)), "edits the new plan");

        s.execute("line", &json!({ "points": [[0, -1000], [0, 1000]] }))?;
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": -2000, "y": 0}, "cutTo": {"x": 2000, "y": 0} }),
        )?;
        let section = Id(r["viewId"].as_u64().ok_or("no id")?);
        let proj = DrawingProject::new(s.doc()?)?;
        assert!(!compute_cut_lines_for_view(&proj, plan)?.is_empty(), "the cut line shows in the plan");
        assert_eq!(compute_markers_for_view(&proj, section)?.len(), 1, "the crossed line is a marker in the section");
        assert!(find_eligible_reference_views(&proj, plan).contains(&section), "the plan can reference the section");
        Ok(())
    }

    /// LAMB T507: a section drawn in a floating plan places the plan in the same undo step.
    #[test]
    fn a_section_in_a_floating_plan_places_it_in_one_undo_step() -> R {
        let mut s = session()?;
        let plan = Id(s.execute("newplan", &json!({ "name": "Loose" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let doc = read_document(s.doc()?)?;
        let level = doc.levels.first().ok_or("no level created")?;
        assert_eq!(level.name, "Level 1");
        assert!(matches!(doc.views[0].placement(), Some(Placement::Plan { level_id, .. }) if *level_id == level.id));
        assert!(s.log.iter().any(|l| l == "Loose placed on Level 1"), "{:?}", s.log);
        s.undo()?;
        let doc = read_document(s.doc()?)?;
        assert_eq!(doc.views.len(), 1, "the section is gone");
        assert!(doc.views[0].placement().is_none(), "the plan floats again");
        assert!(doc.levels.is_empty(), "and its level is gone");
        Ok(())
    }

    #[test]
    fn newsectionline_refuses_in_model_and_cuts_the_edited_plan() -> R {
        let mut s = session()?;
        s.start("newsectionline")?;
        assert!(s.running.is_none(), "refused at once");
        assert!(s.log.iter().any(|l| l == "Edit a plan or section first (EDITVIEW)."), "{:?}", s.log);
        assert!(views(&s)?.is_empty());

        floating_plan(&mut s, "Ground")?;
        let plan = views(&s)?[0].id();
        s.start("nsl")?;
        assert_eq!(s.current_prompt().map(|p| p.message), Some("Specify first point of cut line".into()));
        s.input(Input::Point(Vec2::new(0.0, 0.0)))?;
        let p = s.current_prompt().ok_or("no prompt")?;
        assert_eq!(p.base, Some(Vec2::new(0.0, 0.0)));
        s.input(Input::Point(Vec2::new(5000.0, 1000.0)))?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter section name <Section 1>:"));
        text(&mut s, "A-A")?;
        let v = views(&s)?;
        let AnyView::Vertical(sec) = v.iter().find(|v| v.name() == "A-A").ok_or("no section")? else { return Err("not vertical".into()) };
        assert_eq!(sec.intent, VerticalIntent::Section);
        let Some(Placement::Vertical { host_view_id, cut_line, .. }) = &sec.placement else { return Err("not placed".into()) };
        assert_eq!(*host_view_id, plan);
        assert_eq!(cut_line, &line2(Point2 { x: 0.0, y: 0.0 }, Point2 { x: 5000.0, y: 1000.0 }));
        assert_eq!(space(&s)?, Space::Block(view_block_name(plan)), "stays in the host");
        Ok(())
    }

    #[test]
    fn a_site_plan_refuses_section_and_elevation_lines_typed_and_interactive() -> R {
        let mut s = session()?;
        let r = s.execute("newplan", &json!({ "name": "Site Plan", "site": true }))?;
        let site = r.get("viewId").and_then(id_value).ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        let undo = s.state()?.undo.len();
        for cmd in ["newsectionline", "newelevationline"] {
            let p = json!({ "name": "A-A", "hostViewId": site.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 1000} });
            let e = s.execute(cmd, &p).err().ok_or("accepted")?;
            assert!(e.to_string().contains(SITE_HOST), "{e}");
            s.log.clear();
            s.start(cmd)?;
            assert!(s.running.is_none(), "{cmd} refused at once");
            assert!(s.log.iter().any(|l| l == SITE_HOST), "{:?}", s.log);
        }
        let doc = read_document(s.doc()?)?;
        assert_eq!((s.state()?.undo.len(), doc.views.len()), (undo, 1));
        assert!(doc.is_site_plan(site));
        Ok(())
    }

    #[test]
    fn newelevationline_preview_is_the_rubber_band() -> R {
        let mut s = session()?;
        floating_plan(&mut s, "Plan 1")?;
        s.start("newelevationline")?;
        s.input(Input::Point(Vec2::new(1.0, 2.0)))?;
        let pv = s.running.as_ref().ok_or("not running")?.machine.preview(&s, Vec2::new(3.0, -4.0));
        assert_eq!(pv, vec![EntityKind::Line(Line { a: Vec2::new(1.0, 2.0).to3(0.0), b: Vec2::new(3.0, -4.0).to3(0.0) })]);
        s.input(Input::Point(Vec2::new(3.0, -4.0)))?;
        s.input(Input::Enter)?;
        assert!(views(&s)?.iter().any(|v| v.name() == "Elevation 1"));
        Ok(())
    }

    /// Both buttons take one click in a placed section and two points in a plan; only the name and
    /// the sheet group differ.
    #[test]
    fn newelevationline_in_a_section_takes_the_same_one_click_cut_as_newsectionline() -> R {
        let mut s = session()?;
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no id")?);
        for cmd in ["newsectionline", "newelevationline"] {
            s.start(cmd)?;
            assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Specify first point of cut line"), "{cmd} in a plan");
            s.input(Input::Cancel)?;
        }
        let host = Id(s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 10000, "y": 0} }),
        )?["viewId"]
            .as_u64()
            .ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": host.0 }))?;
        let click = Vec2::new(4000.0, 1500.0);

        s.start("newelevationline")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Click a point for an elevation perpendicular to this one"));
        s.input(Input::Point(click))?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter elevation name <Elevation 1>:"));
        s.input(Input::Enter)?;
        s.start("newsectionline")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Click a point for a section perpendicular to this one"));
        s.input(Input::Point(click))?;
        text(&mut s, "B-B")?;

        let v = views(&s)?;
        let vertical = |name: &str| v.iter().find_map(|x| if let AnyView::Vertical(x) = x { Some(x).filter(|x| x.name == name) } else { None });
        let (elev, sec) = (vertical("Elevation 1").ok_or("no elevation")?, vertical("B-B").ok_or("no section")?);
        assert_eq!((elev.intent, sec.intent), (VerticalIntent::Elevation, VerticalIntent::Section));
        let Some(Placement::Vertical { host_view_id, cut_line, .. }) = &elev.placement else { return Err("not placed".into()) };
        assert_eq!(*host_view_id, plan, "on the host plan, not the section");
        let Some(Placement::Vertical { host_view_id: sec_host, cut_line: sec_cut, .. }) = &sec.placement else { return Err("not placed".into()) };
        assert_eq!((host_view_id, cut_line), (sec_host, sec_cut), "the same line from the same click");

        let r = s.execute("sheetset", &json!({}))?;
        let sheets = r["sheets"].as_array().ok_or("no sheets")?;
        let holding =
            |id: Id| sheets.iter().find(|x| x["viewIds"].as_array().is_some_and(|ids| ids.contains(&json!(id.0))) && x["group"] != "framing");
        assert_eq!(holding(elev.id).ok_or("elevation on no sheet")?["layout"], "A201");
        assert_eq!(holding(sec.id).ok_or("section on no sheet")?["group"], "section");
        Ok(())
    }

    #[test]
    fn editview_by_name_id_model_and_unknown() -> R {
        let mut s = session()?;
        floating_plan(&mut s, "Ground")?;
        floating_plan(&mut s, "First")?;
        let v = views(&s)?;
        let (ground, first) = (v[0].id(), v[1].id());

        s.start("editview")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter view name or [Model/?] <Model>:"));
        s.input(Input::Enter)?;
        assert_eq!(space(&s)?, Space::Model);

        s.start("editview")?;
        text(&mut s, "ground")?;
        assert_eq!(space(&s)?, Space::Block(view_block_name(ground)), "by name, any case");

        s.start("editview")?;
        text(&mut s, &first.0.to_string())?;
        assert_eq!(space(&s)?, Space::Block(view_block_name(first)), "by id");

        s.start("editview")?;
        let n = s.log.len();
        text(&mut s, "Nowhere")?;
        assert!(s.log[n..].iter().any(|l| l.contains("No such view")), "{:?}", &s.log[n..]);
        assert!(s.running.is_some(), "re-prompts");
        s.input(Input::Keyword("?".into()))?;
        assert!(s.log.iter().any(|l| l == "1  Plan  Ground"), "{:?}", s.log);
        assert!(s.log.iter().any(|l| l == "2  Plan  First"), "{:?}", s.log);
        assert!(s.running.is_some(), "the prompt stays");
        text(&mut s, "2")?;
        assert_eq!(space(&s)?, Space::Block(view_block_name(first)), "a number picks that option");
        s.start("editview")?;
        s.input(Input::Keyword("Model".into()))?;
        assert_eq!(space(&s)?, Space::Model);
        assert!(s.running.is_none());
        Ok(())
    }

    #[test]
    fn switching_views_clears_the_selection_and_re_entering_the_same_view_keeps_it() -> R {
        let mut s = session()?;
        floating_plan(&mut s, "A")?;
        floating_plan(&mut s, "B")?;
        let v = views(&s)?;
        let (a, b) = (v[0].id(), v[1].id());
        s.execute("editview", &serde_json::json!({ "viewId": a.0 }))?;
        let r = s.execute("line", &serde_json::json!({ "points": [[0, 0], [1000, 250]] }))?;
        let h = Handle::parse_hex(r["handles"][0].as_str().ok_or("no handle")?).ok_or("bad handle")?;
        s.set_selection(vec![h]);
        s.execute("editview", &serde_json::json!({ "viewId": b.0 }))?;
        assert!(s.selection().is_empty(), "another view's grips are not kept");
        assert!(s.pending_window.is_none());
        s.execute("editview", &serde_json::json!({ "viewId": a.0 }))?;
        s.set_selection(vec![h]);
        s.execute("editview", &serde_json::json!({ "viewId": a.0 }))?;
        assert_eq!(s.selection(), vec![h], "re-entering the same view keeps the selection");
        Ok(())
    }

    #[test]
    fn newsheet_lays_out_every_view() -> R {
        let mut s = session()?;
        floating_plan(&mut s, "Plan 1")?;
        s.start("newsheet")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("Sheet 1"));
        s.input(Input::Enter)?;
        assert!(s.doc()?.layout("Sheet 1").is_some());
        assert!(s.log.iter().any(|l| l == "Sheet \"Sheet 1\" created (1 viewports)."), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn lambproject_starts_one_level_and_a_placed_plan_undoes_and_refuses_twice() -> R {
        let mut s = session()?;
        let fresh = |s: &Session, v: &str| s.doc().map(|d| d.header.f64(v, -1.0));
        let (dimscale0, textsize0) = (fresh(&s, "DIMSCALE")?, fresh(&s, "TEXTSIZE")?);
        let r = s.execute("lambproject", &json!({}))?;
        assert_eq!((fresh(&s, "DIMSCALE")?, fresh(&s, "TEXTSIZE")?), (50.0, 150.0), "sized at 1:50 x 3 mm");
        assert!(s.doc()?.dim_overrides().is_empty());
        let doc = read_document(s.doc()?)?;
        assert_eq!(doc.levels.len(), 1);
        let level = &doc.levels[0];
        assert_eq!((level.name.as_str(), level.order, level.floor_elevation.value), ("Level 1", 0.0, 0.0));
        assert_eq!(doc.views.len(), 1);
        let AnyView::Plan(plan) = &doc.views[0] else { return Err("not a plan".into()) };
        assert_eq!(plan.name, "Ground Floor");
        assert_eq!(
            plan.placement,
            Some(Placement::Plan { level_id: level.id, cut_elevation: doc.defaults.default_cut_height_mm, transform: IDENTITY_TRANSFORM })
        );
        assert_eq!(r["viewId"], json!(plan.id.0));
        assert_eq!(space(&s)?, Space::Block(view_block_name(plan.id)), "edits the new plan");

        assert!(s.execute("lambproject", &json!({})).is_err_and(|e| e.to_string().contains("Already a LAMB project")));
        assert_eq!(read_document(s.doc()?)?.views.len(), 1, "a refusal changes nothing");

        s.execute("text", &json!({ "at": [0, 0], "text": "A" }))?;
        let last = s.doc()?.block(&view_block_name(plan.id)).and_then(|b| b.entities.iter().last().cloned()).ok_or("no text")?;
        let cadcraft_doc::EntityKind::Text(t) = &last.kind else { return Err("not a text".into()) };
        assert_eq!(t.height, 150.0, "TEXT takes the LAMB default height");
        s.undo()?;

        s.undo()?;
        let doc = read_document(s.doc()?)?;
        assert!(doc.levels.is_empty() && doc.views.is_empty(), "one undo step removes both");
        assert_eq!((fresh(&s, "DIMSCALE")?, fresh(&s, "TEXTSIZE")?), (dimscale0, textsize0), "and the sizing");
        assert_eq!(space(&s)?, Space::Model);
        Ok(())
    }

    #[test]
    fn entering_a_never_visited_view_fits_it_and_a_revisit_keeps_its_window() -> R {
        let mut s = session()?;
        let id = s.execute("newplan", &json!({ "name": "Far" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": id }))?;
        s.execute("line", &json!({ "points": [[100000, 50000], [101000, 50000]] }))?;
        s.execute("editview", &json!({}))?;
        // As in a freshly opened drawing: no space has a stored view yet.
        s.state_mut()?.views.clear();
        s.execute("view.set", &json!({ "center": [0, 0], "height": 100 }))?;
        s.execute("editview", &json!({ "viewId": id }))?;
        let v = s.state()?.view();
        assert!((v.center.x - 100500.0).abs() < 1.0 && (v.center.y - 50000.0).abs() < 1.0, "fitted to the line: {v:?}");
        s.execute("view.set", &json!({ "center": [5, 5], "height": 7 }))?;
        s.execute("editview", &json!({}))?;
        assert_eq!(s.state()?.view().height, 100.0, "Model keeps its window");
        s.execute("editview", &json!({ "viewId": id }))?;
        assert_eq!(s.state()?.view().height, 7.0, "a revisit keeps the view it had");
        Ok(())
    }

    #[test]
    fn the_view_tab_label_is_the_edited_views_name() -> R {
        let mut s = session()?;
        assert_eq!(view_tab_label(&s), None, "model space");
        let id = s.execute("newplan", &json!({ "name": "Ground floor" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": id }))?;
        assert_eq!(view_tab_label(&s).as_deref(), Some("Ground floor"));
        s.execute("editview", &json!({}))?;
        assert_eq!(view_tab_label(&s), None, "back in model space");
        Ok(())
    }

    #[test]
    fn scale_bar_is_wanted_on_a_lamb_drawing_only() -> R {
        use std::collections::BTreeMap;
        use std::path::Path;
        let plain = session()?;
        assert!(!scale_bar_wanted(plain.doc()?), "a plain drawing has no scale bar");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb/u-wall-two-sections.lamb.json");
        let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let project = lamb_core::persistence::files_to_project(&files).map_err(|e| format!("{e:?}"))?;
        let (d, _, _) = crate::import::project_to_drawing(&project)?;
        assert!(scale_bar_wanted(&d), "a drawing with LAMB views shows the scale bar");
        Ok(())
    }

    #[test]
    fn status_toggles_follow_panelock_and_ucsalign_on_a_lamb_drawing_only() -> R {
        use std::collections::BTreeMap;
        use std::path::Path;
        install_app()?;
        let plain = session()?;
        assert!(status_toggles(&plain).is_empty(), "a plain drawing has no LAMB toggles");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb/u-wall-two-sections.lamb.json");
        let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let project = lamb_core::persistence::files_to_project(&files).map_err(|e| format!("{e:?}"))?;
        let (d, _, _) = crate::import::project_to_drawing(&project)?;
        let mut s = Session::new();
        s.open_drawing(d, "u-wall", None);
        let state = |s: &Session| status_toggles(s).into_iter().map(|t| (t.label, t.on)).collect::<Vec<_>>();
        assert_eq!(state(&s), vec![("LOCK".to_string(), false), ("UCS".to_string(), true)]);
        for t in status_toggles(&s) {
            s.execute(&t.command.0, &t.command.1)?;
        }
        assert_eq!(state(&s), vec![("LOCK".to_string(), true), ("UCS".to_string(), false)]);
        Ok(())
    }

    #[test]
    fn osnap_extras_offer_detail_snaps_on_a_lamb_drawing_only() -> R {
        use std::collections::BTreeMap;
        use std::path::Path;
        let _g = crate::overlays::underlay::tests::lock();
        install_app()?;
        assert!(osnap_extras(&session()?).is_empty(), "a plain drawing has no LAMB snap entries");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../lamb-core/tests/lamb/u-wall-two-sections.lamb.json");
        let files: BTreeMap<String, String> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let project = lamb_core::persistence::files_to_project(&files).map_err(|e| format!("{e:?}"))?;
        let (d, _, _) = crate::import::project_to_drawing(&project)?;
        let mut s = Session::new();
        s.open_drawing(d, "u-wall", None);
        let state = |s: &Session| osnap_extras(s).into_iter().map(|t| (t.label, t.on)).collect::<Vec<_>>();
        assert_eq!(state(&s), vec![("Detail snaps".to_string(), true)]);
        for t in osnap_extras(&s) {
            s.execute(&t.command.0, &t.command.1)?;
        }
        assert_eq!(state(&s), vec![("Detail snaps".to_string(), false)], "after detailsnap");
        s.execute("detailsnap", &json!({ "on": true }))?;
        Ok(())
    }

    /// GHOSTHIDE / GHOSTSHOW on T493's room whose top wall is untyped (three runs laid, the rest
    /// massing). One test touches the process-wide flag, and leaves it off.
    #[test]
    fn ghosthide_and_ghostshow_only_toggle_the_display_flag() -> R {
        install_app()?;
        let (mut s, plan) = crate::assembly::tests::room("exterior_face", true)?;
        let old: Vec<String> = crate::layered::tests::plines(&s, plan)?.iter().map(|h| h.hex()).collect();
        s.execute("erase", &json!({ "handles": old }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3700], [200, 3700]], "closed": true }))?;
        let level = s.execute("level", &json!({ "mode": "create", "name": "L1", "floorElevationMm": 0 }))?["levelId"].as_u64().ok_or("no id")?;
        let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": t }))?;
        // The plan above gives the walls their height.
        s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": 2700 }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;

        let before = crate::scene::scene(s.doc()?)?;
        let massing = before
            .meshes
            .iter()
            .filter(|m| m.kind == crate::scene::SceneMeshKind::Surface || m.construction == Some(crate::scene::ConstructionState::Massing))
            .count();
        assert!(massing > 0 && massing < before.meshes.len(), "some massing, some laid layers");
        let issues = s.execute("resolve", &json!({}))?;
        let undo = s.state()?.undo.len();

        let r = s.execute("ghosthide", &json!({}));
        let hidden = crate::scene::ghosts_hidden();
        let after = crate::scene::scene(s.doc()?);
        let issues_after = s.execute("resolve", &json!({}));
        let undo_after = s.state()?.undo.len();
        let shown = s.execute("ghostshow", &json!({}));
        let hidden_after_show = crate::scene::ghosts_hidden();
        crate::scene::set_ghosts_hidden(false);

        let r = r?;
        assert_eq!(r["hidden"], json!(true));
        assert_eq!(r["message"], json!(format!("<Ghosted geometry hidden: {massing} of {} meshes>", before.meshes.len())));
        assert!(hidden);
        assert_eq!(after?, before, "scene() never filters");
        assert_eq!(issues_after?, issues, "RESOLVE still lists everything");
        assert_eq!(undo_after, undo);
        let shown = shown?;
        assert_eq!(shown["hidden"], json!(false));
        assert_eq!(shown["message"], json!("<Ghosted geometry shown>"));
        assert!(!hidden_after_show);
        assert_eq!(s.state()?.undo.len(), undo, "neither is an undo step");

        // A drawing with no LAMB model hides nothing.
        let mut plain = session()?;
        let r = plain.execute("ghosthide", &json!({}));
        crate::scene::set_ghosts_hidden(false);
        assert_eq!(r?["message"], json!("<Ghosted geometry hidden: 0 of 0 meshes>"));
        Ok(())
    }
}
