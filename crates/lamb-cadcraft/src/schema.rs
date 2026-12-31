//! Where LAMB's own data lives inside a CADCraft `Drawing` (`docs/07-architecture/
//! cadcraft-integration.md` §3.1, §4 in the LAMB repo): three extension slots, all keyed
//! [`EXT_KEY`], never a side table.
//!
//! - `Drawing.ext["LAMB"]` = [`LambDocument`]: name, defaults, levels, views (metadata only), hidden views,
//!   links, suppressed proposals.
//! - `Common.ext["LAMB"]` = [`EntityData`]: an entity's line role, AI provenance and virtual
//!   (fillet/chamfer) corner tags, on a sheet's viewport the view it shows, and on a plan's POINT
//!   whether it is an outside pick point or the plan's stud grid origin.
//! - `Layer.ext["LAMB"]` = [`LayerData`]: a layer's default role; beside it, `"hatch"`, the layer's
//!   one hatch ([`crate::layerhatch`]).
//!
//! A view's entities live in the block [`view_block_name`]`(id)`; an entity's id is its handle.
//! Writers remove a slot whose value is all-default, so a plain CADCraft drawing's DXF output is
//! unchanged.

use std::fmt;

use cadcraft_doc::{Common, Drawing, Extension, Layer};
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::CornerEntry;
use lamb_core::model::{AiOrigin, AnyView, Id, Level, LineRole, LinkRecord, ProjectDefaults, empty_project};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The application name every LAMB extension slot is stored under.
pub const EXT_KEY: &str = "LAMB";

/// This schema's own version counter (not lamb-core's `CURRENT_SCHEMA_VERSION`).
pub const SCHEMA_VERSION: u32 = 1;

/// The block holding view `id`'s entities: `LAMB_VIEW_<id>`, id in decimal.
pub fn view_block_name(id: Id) -> String {
    format!("LAMB_VIEW_{}", id.0)
}

/// The block holding plan `id`'s generated assembly lines: `LAMB_ASSEMBLY_<id>`, id in decimal.
/// Not a view: it has no entry in [`LambDocument`]`.views`.
pub fn assembly_block_name(id: Id) -> String {
    format!("LAMB_ASSEMBLY_{}", id.0)
}

/// The block holding plan `id`'s generated annotation (section cut symbols, [`crate::annotations`]):
/// `LAMB_ANNO_<id>`, id in decimal. Not a view: it has no entry in [`LambDocument`]`.views`.
pub fn annotation_block_name(id: Id) -> String {
    format!("LAMB_ANNO_{}", id.0)
}

/// The block holding what view `id`'s framing sheet adds to its assembly block: grids, opening marks,
/// dimensions, levels ([`crate::annotations`], LAMB T827): `LAMB_FANNO_<id>`, id in decimal. Not a view.
pub fn framing_annotation_block_name(id: Id) -> String {
    format!("LAMB_FANNO_{}", id.0)
}

/// The block holding view `id`'s generated layer-hatch fills ([`crate::layerhatch`], LAMB T701):
/// `LAMB_LHATCH_<id>`, id in decimal. Not a view: it has no entry in [`LambDocument`]`.views`.
pub fn layer_hatch_block_name(id: Id) -> String {
    format!("LAMB_LHATCH_{}", id.0)
}

/// The block holding vertical view `id`'s hole content (the line work its holes reveal,
/// [`crate::holes`]): `LAMB_HOLE_<id>`, id in decimal. Not a view.
pub fn hole_block_name(id: Id) -> String {
    format!("LAMB_HOLE_{}", id.0)
}

/// Why a LAMB slot could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SchemaError {
    /// The slot's JSON does not match the schema; `what` names the slot.
    Malformed { what: String, message: String },
    /// The document was written by a newer schema than this code reads.
    FutureVersion { found: u64, supported: u32 },
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaError::Malformed { what, message } => write!(f, "malformed LAMB data in {what}: {message}"),
            SchemaError::FutureVersion { found, supported } => {
                write!(f, "LAMB document schemaVersion {found} is newer than this build reads ({supported})")
            }
        }
    }
}

impl std::error::Error for SchemaError {}

/// `Drawing.ext["LAMB"]`. Views carry no entities in storage: the writer clears them and the
/// reader drops any it finds; entities live in each view's block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LambDocument {
    pub schema_version: u32,
    pub name: String,
    pub defaults: ProjectDefaults,
    pub levels: Vec<Level>,
    pub views: Vec<AnyView>,
    pub links: Vec<LinkRecord>,
    #[serde(default)]
    pub suppressed_proposals: Vec<String>,
    /// Crossings the user unlinked, which same-layer meeting does not link again; an explicit LINK
    /// of the pair forgets one, and so does either line leaving every view block.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unlinked: Vec<UnlinkedPair>,
    /// Plan views whose assembly mitres band ends at undetailed two-arm junctions
    /// ([`crate::assembly`], `assemblyplan {mitre}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mitre_plans: Vec<Id>,
    /// Plan views given generated exterior dimension strings ([`crate::autodim`], `autodim`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_plans: Vec<Id>,
    /// Plan views given generated interior clear dimensions, one width and one depth per enclosed
    /// space ([`crate::autodim::interior`], `autodim {interior: true}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_interior_plans: Vec<Id>,
    /// Plan views given generated setting-out strings locating every straight interior wall
    /// ([`crate::autodim::locate`], `autodim {locate: true}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_locate_plans: Vec<Id>,
    /// Plan views given generated grid dimension strings, bay by bay and overall
    /// ([`crate::autodim::grid`], `autodim {grid: true}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_grid_plans: Vec<Id>,
    /// Elevations given generated opening dimensions, floor to sill to head
    /// ([`crate::autodim::elevation`], `autodim {view: <elevation>}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_elevations: Vec<Id>,
    /// Sections given generated opening dimensions, floor to sill to head beside each cut opening
    /// ([`crate::autodim::section`], `autodim {view: <section>}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_dim_sections: Vec<Id>,
    /// Plan and section views given wall type tags ([`crate::walltypes::wall_tags`], `walltags`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wall_tag_plans: Vec<Id>,
    /// Plans made as site plans (`newplan {site: true}`). See [`LambDocument::is_site_plan`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub site_plans: Vec<Id>,
    /// Plans made at a ceiling's surface ([`crate::ceilingplan`], `newceilingplan`). See
    /// [`LambDocument::is_ceiling_plan`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ceiling_plans: Vec<CeilingPlanRecord>,
    /// Edge detail views given generated layer notes ([`crate::detailnotes`], `detailnotes`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detail_note_views: Vec<Id>,
    /// The paper new sheets are made on (`sheetsize`, [`crate::sheets::sheet_page`]), a canonical
    /// [`cadcraft_render::PaperSize`] name; none means ARCH D.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_paper: Option<String>,
    /// What the sheets' title blocks say about the project (`titleblock`, [`crate::titleblock`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet_info: Option<SheetInfo>,
    /// The named rooms of the plans ([`crate::rooms`], `room`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rooms: Vec<RoomRecord>,
    /// What the drafter typed on the plans' doors and windows ([`crate::openingnote`], `openingnote`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opening_records: Vec<OpeningRecord>,
    /// Views whose layers' hatches fill the closed shapes on them ([`crate::layerhatch`],
    /// `layerhatches`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layer_hatch_views: Vec<Id>,
    /// Explicit grid names, at most one per grid ([`crate::gridname`], `gridname`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grid_names: Vec<GridNameRecord>,
    /// The height and slope marks of the sections and elevations ([`crate::heightmarks`], `heightmark`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub height_marks: Vec<HeightMarkRecord>,
    /// The size each layer's material is bought in, at most one per layer ([`crate::stocksize`],
    /// `stocksize`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stock_sizes: Vec<StockSizeRecord>,
    /// Views HIDEVIEW set aside ([`crate::hideview`]): out of `views`, so every reader treats them
    /// as deleted; UNHIDEVIEW puts one back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_views: Vec<HiddenView>,
}

/// A view HIDEVIEW set aside: the view, the links it had (each with an end on one of its block's
/// entities) and the prior `on` of each layer it turned off. Its block, layer and generated blocks
/// stay in the drawing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenView {
    pub view: AnyView,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<LinkRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers_on: Vec<(String, bool)>,
}

/// A ceiling plan: plan `view`, made at the height of segment `segment_index` of line `entity_id`, the
/// ceiling drawn in a placed section or elevation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CeilingPlanRecord {
    pub view: Id,
    pub entity_id: Id,
    pub segment_index: usize,
}

/// An explicit name for the building grid that datum segment `segment_index` of `entity_id` in
/// `view_id` draws; every other member of that grid reads it too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GridNameRecord {
    pub view_id: Id,
    pub entity_id: Id,
    pub segment_index: usize,
    pub name: String,
}

/// The size the material of layer `layer` is bought in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StockSizeRecord {
    pub layer: String,
    #[serde(flatten)]
    pub size: StockSize,
}

/// A stock size, mm.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum StockSize {
    Stick { length_mm: f64 },
    Sheet { width_mm: f64, height_mm: f64 },
}

/// What a height mark shows of its line ([`crate::heightmarks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HeightMarkKind {
    Height,
    Slope,
}

/// A mark on segment `segment_index` of `entity_id` in placed vertical view `view_id`, the fraction
/// `t` along it. What it reads is measured from the line, never stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeightMarkRecord {
    pub id: Id,
    pub view_id: Id,
    pub entity_id: Id,
    pub segment_index: usize,
    pub t: f64,
    pub kind: HeightMarkKind,
}

/// A named room: the space of plan `plan` containing `at` (plan-local).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomRecord {
    pub id: Id,
    pub plan: Id,
    pub at: lamb_core::geometry::Point2,
    pub name: String,
    pub number: String,
    /// The finishes and ceiling height as typed ([`crate::roomfinish`]), empty where not set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub floor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub walls: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ceiling: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub height: String,
}

/// What the drafter typed on the opening of plan `plan` whose midpoint is at or near `at`
/// (plan-local); an empty text is not set, and one of the five always is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpeningRecord {
    pub id: Id,
    pub plan: Id,
    pub at: lamb_core::geometry::Point2,
    #[serde(default, rename = "type", skip_serializing_if = "String::is_empty")]
    pub type_mark: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remarks: String,
    /// Shown in place of the computed mark.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// The height and sill the schedule shows where nothing drawn gives one, mm. Nothing else reads them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sill: Option<f64>,
}

/// Two segments the user unlinked, each `(entity, segment index)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnlinkedPair {
    pub a: (Id, usize),
    pub b: (Id, usize),
}

/// A project's title-block text, empty until set, and project north. An empty `project` shows the
/// document's name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetInfo {
    pub project: String,
    pub client: String,
    pub address: String,
    pub drawn_by: String,
    pub date: String,
    /// Project north, degrees clockwise from the project's global +Y.
    pub north_deg: f64,
    /// The set's issues, oldest first (`issue`, [`crate::titleblock`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
    /// The set's general notes, in order; a note's number is its position (`generalnote`,
    /// [`crate::titleblock`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The titles typed for single sheets (`sheettitle`, [`crate::titleblock`]), at most one a sheet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub titles: Vec<SheetTitle>,
}

/// A sheet's typed title, shown instead of the one made from what the sheet shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetTitle {
    /// The sheet's layout name.
    pub sheet: String,
    pub title: String,
}

/// One issue of the drawing set: its number (never reused while it stands), date and what it was for.
/// A set-wide issue lists on every sheet; a `revision` lists only on the sheets it names in `sheets`
/// or that carry its `LAMB_REVDELTA` delta ([`crate::titleblock`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Issue {
    pub number: u32,
    pub date: String,
    pub description: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub revision: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sheets: Vec<String>,
}

impl LambDocument {
    /// What a drawing with no slot reads as: lamb-core's empty project's name and defaults.
    pub fn empty() -> Self {
        let p = empty_project(None);
        LambDocument {
            schema_version: SCHEMA_VERSION,
            name: p.name,
            defaults: p.defaults,
            levels: Vec::new(),
            views: Vec::new(),
            links: Vec::new(),
            suppressed_proposals: Vec::new(),
            unlinked: Vec::new(),
            mitre_plans: Vec::new(),
            auto_dim_plans: Vec::new(),
            auto_dim_interior_plans: Vec::new(),
            auto_dim_locate_plans: Vec::new(),
            auto_dim_grid_plans: Vec::new(),
            auto_dim_elevations: Vec::new(),
            auto_dim_sections: Vec::new(),
            wall_tag_plans: Vec::new(),
            site_plans: Vec::new(),
            ceiling_plans: Vec::new(),
            detail_note_views: Vec::new(),
            sheet_paper: None,
            sheet_info: None,
            rooms: Vec::new(),
            opening_records: Vec::new(),
            layer_hatch_views: Vec::new(),
            grid_names: Vec::new(),
            height_marks: Vec::new(),
            stock_sizes: Vec::new(),
            hidden_views: Vec::new(),
        }
    }

    /// Whether `view` is a site plan: a floating plan in `site_plans`, whose local coordinates are the
    /// project's global X and Y. Once placed it is an ordinary plan.
    pub(crate) fn is_site_plan(&self, view: Id) -> bool {
        self.site_plans.contains(&view) && self.views.iter().any(|v| matches!(v, AnyView::Plan(p) if p.id == view && p.placement.is_none()))
    }

    /// Whether `view` is a ceiling plan: a placed plan in `ceiling_plans`, its cut elevation a ceiling's
    /// surface. Once unplaced it is an ordinary plan.
    pub(crate) fn is_ceiling_plan(&self, view: Id) -> bool {
        self.ceiling_plans.iter().any(|c| c.view == view)
            && self.views.iter().any(|v| matches!(v, AnyView::Plan(p) if p.id == view && p.placement.is_some()))
    }
}

impl Default for LambDocument {
    fn default() -> Self {
        Self::empty()
    }
}

fn clear_entities(doc: &mut LambDocument) {
    for v in doc.views.iter_mut().chain(doc.hidden_views.iter_mut().map(|h| &mut h.view)) {
        match v {
            AnyView::Plan(p) => p.entities.clear(),
            AnyView::Vertical(p) => p.entities.clear(),
            AnyView::Detail(p) => p.entities.clear(),
        }
    }
}

fn bylayer() -> LineRole {
    LineRole::Bylayer
}

fn cut() -> LineRole {
    LineRole::Cut
}

/// `Common.ext["LAMB"]`. Absent slot or field: `role` is `Bylayer`, no AI origin, no corners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityData {
    #[serde(default = "bylayer")]
    pub role: LineRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_origin: Option<AiOrigin>,
    /// On a sheet's viewport: the LAMB view it shows ([`crate::sheets`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_id: Option<Id>,
    /// On a sheet's assembly viewport: the plan whose assembly block it shows ([`crate::sheets`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly_of: Option<Id>,
    /// On a sheet's viewport: it shows a chosen area of its view larger than the view's own sheet
    /// does, so its content overruns its window on purpose ([`crate::sheets::create_enlarged_sheet`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub enlarged: bool,
    /// LAMB virtual corners (`PolySegment.corner_at_to`) as (vertex index, tag) pairs; the vertex
    /// indices are the entity's `LwPolyline` vertex indices (closed: the wrap corner is vertex 0).
    /// Re-applied by [`crate::convert::apply_corners`]; an index that is no longer a corner is
    /// skipped there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corners: Vec<CornerEntry>,
    /// In a file only, in place of `corners`: the entity is written with its corners rounded and
    /// cut, and these give the virtual corners back on reading ([`crate::saveform`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_corners: Vec<SavedCorner>,
    /// On a `Leader` in a plan or section view's block: a detail tag (`cadcraft-integration.md` §9),
    /// its tip `vertices[0]`; on a closed `LwPolyline` there, a callout-box tag, its tip
    /// [`DetailTag::anchor`] ([`crate::detailtags`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_tag: Option<DetailTag>,
    /// On a straight line in a detail view's block: that detail's reference line and its kind
    /// (`cadcraft-integration.md` §9, [`crate::detailref`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_ref: Option<DetailRefKind>,
    /// On a linear or aligned `Dimension` in a detail view's block: the geometry it repeats at its
    /// pitch (`cadcraft-integration.md` §9 "Repeats", [`crate::repeats`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<RepeatTag>,
    /// On a `Point` in a plan view's block: an outside pick point — the region around it is
    /// outside the building (`cadcraft-integration.md` §8 "Inside and outside", [`crate::outside`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub outside: bool,
    /// On a `Point` in a plan view's block: that plan's stud grid origin, holding the grid pitch
    /// in mm ([`crate::studgrid`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stud_grid: Option<f64>,
    /// With `stud_grid`: the point is wall-scoped — it overrules the project grid for the one plan
    /// run whose band holds it ([`crate::studgrid`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stud_grid_wall: Option<WallGrid>,
    /// With `stud_grid`: the point is heading-scoped — its origin and pitch are the grid of every
    /// straight run whose project-global direction is within `TOLERANCE.angle_deg` of this heading
    /// (degrees from +X, in `[0, 180)`), building-wide ([`crate::studgrid`]). Exclusive with
    /// `stud_grid_wall`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stud_grid_heading: Option<f64>,
    /// On a `Point` in a plan or vertical view's block: a stud-move point — the nearest repeat copy
    /// of the run whose band holds it is laid centred on it ([`crate::studgrid`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stud_move: bool,
    /// On a closed straight-edged `LwPolyline` in a placed section or elevation's block: a hole
    /// showing the source view's line work through it ([`crate::holes`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole: Option<HoleTag>,
    /// On a `Dimension` or `Leader` in a view's block: the overall scale stamped on it from the
    /// view's sheet. It follows the sheet while its `scale` override equals this
    /// ([`crate::viewscale`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_scaled: Option<f64>,
}

/// A virtual corner of a polyline written as its drawn shape ([`crate::saveform`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCorner {
    /// The tag, `corner_index` counting the sharp polyline's vertices.
    pub corner: CornerEntry,
    /// The sharp vertex, in the entity's own coordinates.
    pub at: Point2,
    /// The written polyline's segment that replaced the vertex; `None` where the geometry doesn't
    /// admit the tag, so the vertex itself is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segment: Option<usize>,
}

/// A view hole's source: the parallel placed vertical view whose line work it reveals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoleTag {
    pub source: Id,
}

/// How a wall-scoped stud-grid point overrules the project grid for its run: `Phase` lays the run's
/// repeats from the point at its pitch, `Off` as if there were no grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallGrid {
    Phase,
    Off,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A repeat's members: the entity ids (handles) the tagged dimension repeats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatTag {
    pub members: Vec<Id>,
    /// The drawing's user parameter (Parameters Manager) that drives the pitch length (LAMB T503).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
}

/// What a detail view's reference line stands for, which the sweep aligns to a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailRefKind {
    ExteriorFace,
    InteriorFace,
    StructuralCentre,
    Grid,
}

/// A detail tag's assignment: the detail view it names, and whether it tags a junction (a corner
/// detail) rather than a run (an edge detail).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetailTag {
    pub detail_view_id: Id,
    #[serde(default)]
    pub corner: bool,
    /// On a callout-box tag (a closed `LwPolyline` encircling the area, LAMB T594): its tag point.
    /// `None` on a leader tag, whose tip is `vertices[0]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<[f64; 2]>,
    /// The tag's outside side is inverted (LAMB T615, [`crate::outside`]): an edge tag's run takes
    /// the side opposite its automatic one (or its bubble's), and so does the wall chain it governs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
}

impl Default for EntityData {
    fn default() -> Self {
        EntityData {
            role: LineRole::Bylayer,
            ai_origin: None,
            view_id: None,
            assembly_of: None,
            enlarged: false,
            corners: Vec::new(),
            saved_corners: Vec::new(),
            detail_tag: None,
            detail_ref: None,
            repeat: None,
            outside: false,
            stud_grid: None,
            stud_grid_wall: None,
            stud_grid_heading: None,
            stud_move: false,
            hole: None,
            view_scaled: None,
        }
    }
}

/// `Layer.ext["LAMB"]`. Absent: `Cut`, `resolve_entity_role`'s own fallback.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerData {
    #[serde(default = "cut")]
    pub default_role: LineRole,
}

impl Default for LayerData {
    fn default() -> Self {
        LayerData { default_role: LineRole::Cut }
    }
}

fn malformed(what: impl Into<String>, e: impl fmt::Display) -> SchemaError {
    SchemaError::Malformed { what: what.into(), message: e.to_string() }
}

fn read_slot<T: DeserializeOwned + Default>(ext: &Extension, what: impl FnOnce() -> String) -> Result<T, SchemaError> {
    match ext.get(EXT_KEY) {
        None => Ok(T::default()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| malformed(what(), e)),
    }
}

fn write_slot<T: Serialize + Default + PartialEq>(ext: &mut Extension, data: &T, what: &str) -> Result<(), SchemaError> {
    if *data == T::default() {
        ext.remove(EXT_KEY);
        return Ok(());
    }
    let v = serde_json::to_value(data).map_err(|e| malformed(what, e))?;
    ext.insert(EXT_KEY.to_owned(), v);
    Ok(())
}

/// The drawing's LAMB document; an absent slot is [`LambDocument::empty`].
pub fn read_document(d: &Drawing) -> Result<LambDocument, SchemaError> {
    let Some(v) = d.ext.get(EXT_KEY) else { return Ok(LambDocument::empty()) };
    let what = "Drawing.ext[\"LAMB\"]";
    let found = v.get("schemaVersion").and_then(Value::as_u64).ok_or_else(|| malformed(what, "missing or non-integer schemaVersion"))?;
    if found > u64::from(SCHEMA_VERSION) {
        return Err(SchemaError::FutureVersion { found, supported: SCHEMA_VERSION });
    }
    let mut doc: LambDocument = LambDocument::deserialize(v).map_err(|e| malformed(what, e))?;
    clear_entities(&mut doc);
    Ok(doc)
}

/// Stores `doc` (views' entities cleared, `schemaVersion` set to [`SCHEMA_VERSION`]).
pub fn write_document(d: &mut Drawing, doc: &LambDocument) -> Result<(), SchemaError> {
    let mut doc = doc.clone();
    doc.schema_version = SCHEMA_VERSION;
    clear_entities(&mut doc);
    let v = serde_json::to_value(&doc).map_err(|e| malformed("Drawing.ext[\"LAMB\"]", e))?;
    d.ext.insert(EXT_KEY.to_owned(), v);
    Ok(())
}

/// The entity's LAMB data; an absent slot is the default.
pub fn read_entity_data(c: &Common) -> Result<EntityData, SchemaError> {
    read_slot(&c.ext, || "an entity's Common.ext[\"LAMB\"]".to_owned())
}

/// Stores `data`, or removes the slot when it is all-default.
pub fn set_entity_data(c: &mut Common, data: &EntityData) -> Result<(), SchemaError> {
    write_slot(&mut c.ext, data, "Common.ext[\"LAMB\"]")
}

/// The layer's LAMB data; an absent slot is the default.
pub fn read_layer_data(l: &Layer) -> Result<LayerData, SchemaError> {
    read_slot(&l.ext, || format!("layer {:?}'s ext[\"LAMB\"]", l.name))
}

/// Stores `data`, or removes the slot when it is all-default and the layer has no hatch; the
/// layer's hatch (`ext["LAMB"]["hatch"]`, [`crate::layerhatch`]) is kept.
pub fn set_layer_data(l: &mut Layer, data: &LayerData) -> Result<(), SchemaError> {
    let hatch = l.ext.get(EXT_KEY).and_then(|v| v.get(crate::layerhatch::HATCH_KEY)).cloned();
    write_slot(&mut l.ext, data, "Layer.ext[\"LAMB\"]")?;
    if let Some(h) = hatch {
        let slot = l.ext.entry(EXT_KEY.to_owned()).or_insert_with(|| Value::Object(serde_json::Map::new()));
        if let Some(o) = slot.as_object_mut() {
            o.insert(crate::layerhatch::HATCH_KEY.to_owned(), h);
        }
    }
    Ok(())
}
