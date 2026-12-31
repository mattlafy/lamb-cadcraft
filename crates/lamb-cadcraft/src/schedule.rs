//! OPENINGSCHEDULE (LAMB T639): the door and window schedule of a drawing set, written as a `Table`
//! on a sheet layout, and the mark each opening shows on its plan.
//!
//! Computed on demand, never stored: one row per opening bridge of the wall graph of every placed
//! plan but a ceiling plan (LAMB T872), by level order, then document order, then x and y of the bridge's midpoint. Marks are
//! `D01`, `D02`, … and `W01`, `W02`, … over the whole project in row order, so **they renumber when
//! an opening is added or moves past another**, unless OPENINGNOTE typed one: a typed mark shows as
//! typed, computed marks skip it ([`crate::openingnote`], LAMB T800), and should two openings carry
//! the same one, the first in row order shows it. A kind is the layer of the first entity spanning
//! the bridge: a name starting `DOOR` (ASCII case-insensitive) is a door, otherwise a window, the
//! only other layer the wall graph takes an opening from.
//!
//! `Width` is the bridge's length. `Jamb detail` is the name of the detail
//! [`crate::assembly::opening_assembly`] resolves for the bridge. `Height` and `Sill` come from the
//! first placed section, in document order, whose cut line crosses the bridge: of that section's
//! openings with a head and a sill ([`section_openings`]: its bridges, and each door standing on
//! the floor under a wall with no wall drawn below it, read from its bottom — LAMB T717), the
//! nearest to the crossing's `u`, no further from it than the plan's wall is wide, whose sill
//! stands on the row's level (the level's floor up to the next
//! floor, so a window above another in one cut is read at its own level). Height is head z minus
//! sill z, Sill is sill z minus the floor. With no such section, or no such opening in it, they come
//! from the jambs' links to an elevation (LAMB T722, [`jamb_extent`]): the vertical extent of the
//! plan's jamb caps, the straight segments square to the bridge at its ends. One linked cap is
//! enough; caps that disagree read nothing. A cap linked to the bottom edge of an outline takes the
//! upright of that outline standing at the link (LAMB T831: a plan cut at its floor meets a door's
//! outline at its corner); any other extent with no height is passed over (LAMB T822), so no row has
//! a height of 0. An opening neither reads shows what OPENINGNOTE typed for each of the two (LAMB
//! T869), which nothing but this schedule and SETCHECK reads, else `—`; nothing is guessed from defaults, a
//! line drawn at the right place but not linked is only named by SETCHECK ([`unread`]), and blocks
//! used as openings are not read.
//!
//! [`crate::annotations`] writes each [`plan_marks`] entry into the plan's annotation block, so the
//! plan and the schedule agree, and each [`elevation_marks`] entry into its elevation's (LAMB T710).
//! An elevation marks an opening of an exterior wall ([`lamb_core::derivation::wall_spaces::RunSides`]
//! `exterior`, LAMB T822: one inside the house cannot be seen from outside, so neither is one in a
//! wall standing apart inside a closed space) whose plan `out` faces the viewer (within 45° of the reverse gaze),
//! whose midpoint projects onto the cut line (`0 ≤ u ≤ length`), and which is not hidden: another
//! such opening on the same level within [`HIDE_U_MM`] in `u` and nearer the viewer hides it. The
//! mark sits at the opening's centre, `floor + sill + height / 2`, when its row has both, else at
//! `floor +` [`UNREAD_MARK_Z_MM`] — a first try, so a wing hiding a wall further back can still
//! leave a wrong mark. An opening on no level is not marked.
//!
//! `openingschedule {layout?, at?}` (`osch`): the table (`Mark | Type | Level | Width | Height |
//! Sill | Jamb detail`, titled `Opening Schedule`) on layout `layout` (default `A602`, its sheet in
//! the set ([`crate::sheetset`]), created without viewports when absent) at paper point `at` (default
//! where a table of that title already stands, else the top-left corner of the sheet's usable area).
//! A table on that layout with that title is replaced; one undo step. On `A602` a table too long for
//! the sheet continues in further parts and sheets ([`crate::longtable`], LAMB T799), and `layout`
//! and `handle` are part 1's; on any other layout it is one table. Without `layout`, a schedule sharing another's
//! sheet is updated there (LAMB T828). No openings is refused,
//! nothing changed. When an opening has a typed type or remarks the table is `Mark | Kind | Type |
//! Level | Width | Height | Sill | Jamb detail | Remarks`. Returns `{layout, handle, rows: [{mark,
//! type, typeMark, level, width, height, sill, jambDetail, remarks}], message}`: `type` is the kind,
//! `typeMark` and `remarks` what was typed, or null; `height` and `sill` are the ones the table shows.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use cadcraft_doc::{Drawing, EntityKind, Handle, Table};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::Vec3;
use lamb_core::derivation::detail_tags::RunDetail;
use lamb_core::derivation::markers::{CutLineOverlay, compute_cut_lines_for_view};
use lamb_core::derivation::projection::{
    Uz, plan_local_to_global_xy, project_to_u, vertical_basis, vertical_gaze_dir, vertical_local_to_uz, vertical_uz_to_local,
};
use lamb_core::derivation::read::{EntityRef, ProjectRead, ViewRef};
use lamb_core::derivation::resolve::{ProvenanceKind, VerticalExtent, resolve_cut_segment};
use lamb_core::derivation::wall_junctions::{RunEnd, wall_graph};
use lamb_core::derivation::wall_spaces::{SideKind, boundary_points, outside_on_left};
use lamb_core::derivation::walls::{RunCurve, WallRun, WallRunParams};
use lamb_core::geometry::Point2;
use lamb_core::geometry::point::{add2, cross2, dist2, dot2, lerp2, normalize2, sub2};
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc, point_at_param, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::triangulate::point_in_loop;
use lamb_core::model::{AnyView, DrawingLayer, Id, Level, LineRole, LinkAnchor, Placement, VerticalIntent};
use serde_json::{Value, json};

use crate::bom;
use crate::commands::{bad, name_input, other, point_param};
use crate::detailtags::{graph_and_sides, resolve_view_openings, tags_in, wall_params};
use crate::longtable::{self, Glued, SheetChange};
use crate::openingnote::matched;
use crate::project::DrawingProject;
use crate::schema::view_block_name;
use crate::views::internal_layer;

pub const OPENING_TITLE: &str = "Opening Schedule";
pub(crate) const DEFAULT_LAYOUT: &str = "A602";
const NONE: &str = "—";
/// An elevation's mark height above the floor for an opening with no height or sill read (LAMB T710).
pub const UNREAD_MARK_Z_MM: f64 = 1200.0;
/// How near in `u` a nearer facing opening hides one behind it on an elevation.
pub const HIDE_U_MM: f64 = 300.0;
const HEADER: [&str; 7] = ["Mark", "Type", "Level", "Width", "Height", "Sill", "Jamb detail"];
const COL_WIDTHS: [f64; 7] = [15.0, 20.0, 30.0, 20.0, 20.0, 20.0, 45.0];
/// The same once an opening has a typed type or remarks.
const NOTED_HEADER: [&str; 9] = ["Mark", "Kind", "Type", "Level", "Width", "Height", "Sill", "Jamb detail", "Remarks"];
const NOTED_COL_WIDTHS: [f64; 9] = [15.0, 20.0, 30.0, 30.0, 20.0, 20.0, 20.0, 45.0, 70.0];

/// One opening of a placed plan. Lengths are millimetres, as computed.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningRow {
    pub mark: String,
    /// `Door` or `Window`.
    pub kind: String,
    pub level: String,
    pub width: f64,
    /// As a section or a linked elevation draws them.
    pub height: Option<f64>,
    pub sill: Option<f64>,
    pub jamb_detail: Option<String>,
    /// The typed type and remarks ([`crate::openingnote`]).
    pub type_mark: Option<String>,
    pub remarks: Option<String>,
    /// The typed height and sill, for the schedule only.
    pub typed_height: Option<f64>,
    pub typed_sill: Option<f64>,
}

impl OpeningRow {
    /// The height and sill the schedule shows: each the drawn one, else the typed one.
    pub fn shown_size(&self) -> (Option<f64>, Option<f64>) {
        (self.height.or(self.typed_height), self.sill.or(self.typed_sill))
    }

    /// Whether the schedule shows no height or no sill.
    pub(crate) fn lacks_size(&self) -> bool {
        let (height, sill) = self.shown_size();
        height.is_none() || sill.is_none()
    }
}

/// Where a plan shows an opening's mark, in the plan's local coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanMark {
    pub plan: Id,
    pub mark: String,
    /// The bridge's midpoint.
    pub at: Point2,
    /// Unit vector square to the bridge, to the outside, or to the left of the wall run's direction
    /// when the outside is undecided.
    pub out: Point2,
    /// The bridge's length and the wall's width.
    pub width: f64,
    pub wall_width: f64,
}

/// Where an elevation shows an opening's mark, in the elevation's local coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct ElevationMark {
    pub view: Id,
    pub mark: String,
    pub at: Point2,
    /// The opening's midpoint along the elevation's cut line.
    pub u: f64,
    /// The opening's level's floor elevation.
    pub floor: f64,
    /// The opening's index into [`opening_rows`].
    pub row: usize,
}

/// One opening before its section and detail are read.
#[derive(Clone, Debug)]
pub(crate) struct Opening {
    bridge: usize,
    level: Option<usize>,
    pub(crate) from: Point2,
    pub(crate) to: Point2,
    pub(crate) wall_width: f64,
    pub(crate) mark: PlanMark,
    pub(crate) door: bool,
    /// Either wall run it bridges is exterior and no closed space encloses them; only these show on elevations.
    exterior: bool,
    /// The bridge's opening entities.
    pub(crate) ids: Arc<[Id]>,
    /// The index of its [`crate::schema::OpeningRecord`]; never set on a kept opening.
    pub(crate) record: Option<usize>,
}

/// The left of `run`'s direction of travel at `end`.
fn run_left(run: &WallRun, end: RunEnd) -> Point2 {
    let dir = match run.centreline {
        RunCurve::Line { from, to } => normalize2(sub2(to, from)),
        RunCurve::Arc { start_angle, sweep, .. } => {
            let a = if end == RunEnd::Start { start_angle } else { start_angle + sweep };
            let turn = if sweep < 0.0 { -1.0 } else { 1.0 };
            Point2 { x: -a.sin() * turn, y: a.cos() * turn }
        }
    };
    Point2 { x: -dir.y, y: dir.x }
}

/// The openings of `plan`, unmarked and without their level, in bridge order.
fn openings_of_plan(p: &DrawingProject<'_>, plan: Id) -> Vec<Opening> {
    let (graph, sides) = graph_and_sides(p, plan);
    let mut found = Vec::with_capacity(graph.bridges.len());
    for (bridge, b) in graph.bridges.iter().enumerate() {
        let Some(run) = graph.runs.get(b.a.0) else { continue };
        let outside_left = sides.runs.get(b.a.0).and_then(outside_on_left).unwrap_or(true);
        let runs = [b.a.0, b.b.0].map(|r| sides.runs.get(r));
        // A partition that only touches an unbroken wall face joins no wall: the outside is on both its
        // sides, and the room it stands in encloses it.
        let apart = runs.iter().flatten().all(|s| s.left == SideKind::Outside && s.right == SideKind::Outside);
        let enclosed = apart && sides.spaces.iter().any(|s| point_in_loop(&boundary_points(s), lerp2(b.from, b.to, 0.5)));
        let exterior = !enclosed && runs.iter().flatten().any(|s| s.exterior);
        let along = normalize2(sub2(b.to, b.from));
        let square = Point2 { x: -along.y, y: along.x };
        // `square` is on the run's left or its right; the mark takes the outside of the two.
        let square_is_left = dot2(square, run_left(run, b.a.1)) >= 0.0;
        let out = if square_is_left == outside_left { square } else { Point2 { x: along.y, y: -along.x } };
        let layer = b.opening_entity_ids.first().and_then(|id| p.entity(*id)).map(|e| e.layer_id.to_owned());
        let name = layer.and_then(|id| p.layers().iter().find(|l| l.id == id).map(|l| l.name.clone())).unwrap_or_default();
        let door = name.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("DOOR"));
        let mark = PlanMark { plan, mark: String::new(), at: lerp2(b.from, b.to, 0.5), out, width: dist2(b.from, b.to), wall_width: run.width };
        let ids = b.opening_entity_ids.as_slice().into();
        found.push(Opening { bridge, level: None, from: b.from, to: b.to, wall_width: run.width, mark, door, exterior, ids, record: None });
    }
    found
}

/// The plans' openings as last worked out. A plan's come from its block, the layers and nothing else, so
/// they hold while its [`block_token`] and the layers do, in whichever drawing.
#[derive(Default)]
struct KeptOpenings {
    layers: Vec<DrawingLayer>,
    /// The layers that are LAMB's own ([`internal_layer`]), which walls are never on.
    internal: Vec<String>,
    /// By plan and its block's token.
    plans: HashMap<(Id, u64), Arc<Vec<Opening>>>,
}

static KEPT: Mutex<Option<KeptOpenings>> = Mutex::new(None);

/// The state of `view`'s block: every edit of it gives it a number no block has had.
pub(crate) fn block_token(d: &Drawing, view: Id) -> Option<u64> {
    d.block(&view_block_name(view)).map(|b| b.entities.content_token())
}

fn internal_layers(p: &DrawingProject<'_>) -> Vec<String> {
    p.layers().iter().filter(|l| internal_layer(p.drawing(), &l.name)).map(|l| l.name.clone()).collect()
}

/// [`openings_of_plan`] of one plan, kept or added to what is kept, which stays. A ceiling plan's none are
/// not kept: they would hold for the ordinary plan it is once unplaced.
pub(crate) fn openings_in(p: &DrawingProject<'_>, plan: Id) -> Arc<Vec<Opening>> {
    if p.document().is_ceiling_plan(plan) {
        return Arc::default();
    }
    let internal = internal_layers(p);
    let holds = |k: &KeptOpenings| k.layers == p.layers() && k.internal == internal;
    let key = block_token(p.drawing(), plan).map(|token| (plan, token));
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner).as_ref().filter(|k| holds(k)).and_then(|k| k.plans.get(key.as_ref()?).cloned());
    if let Some(found) = kept {
        return found;
    }
    let found = Arc::new(openings_of_plan(p, plan));
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let (Some(key), Some(k)) = (key, kept.as_mut().filter(|k| holds(k))) {
        k.plans.insert(key, found.clone());
    }
    found
}

/// [`openings_of_plan`] of each of `plans`: kept from the last call where nothing it reads has changed.
fn openings_by_plan(p: &DrawingProject<'_>, plans: &[Id]) -> Vec<Arc<Vec<Opening>>> {
    let d = p.drawing();
    let internal = internal_layers(p);
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner).take().filter(|k| k.layers == p.layers() && k.internal == internal);
    let kept = kept.map(|k| k.plans).unwrap_or_default();
    let keys: Vec<Option<(Id, u64)>> = plans.iter().map(|id| block_token(d, *id).map(|token| (*id, token))).collect();
    let mut found: Vec<Option<Arc<Vec<Opening>>>> = keys.iter().map(|key| kept.get(key.as_ref()?).cloned()).collect();

    for (slot, plan) in found.iter_mut().zip(plans).filter(|(slot, _)| slot.is_none()) {
        *slot = Some(Arc::new(openings_of_plan(p, *plan)));
    }
    let found: Vec<Arc<Vec<Opening>>> = found.into_iter().map(Option::unwrap_or_default).collect();
    let plans = keys.iter().zip(&found).filter_map(|(key, openings)| Some(((*key)?, openings.clone()))).collect();
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = Some(KeptOpenings { layers: p.layers().to_vec(), internal, plans });
    found
}

/// Every opening of every placed plan but the ceiling plans in row order, marked; their `level` indexes the document's.
/// A plan with nothing on an opening layer costs no wall graph.
pub(crate) fn openings(p: &DrawingProject<'_>) -> Vec<Opening> {
    let doc = p.document();
    let opening_layers = WallRunParams::defaults(p.layers()).opening_layer_ids;
    // (index among the views, id, level) of each placed plan with something on an opening layer.
    let plans: Vec<(usize, Id, Id)> = doc
        .views
        .iter()
        .enumerate()
        .filter_map(|(vi, v)| match v {
            AnyView::Plan(pv) => match &pv.placement {
                Some(Placement::Plan { level_id, .. }) if !doc.is_ceiling_plan(pv.id) => Some((vi, pv.id, *level_id)),
                _ => None,
            },
            _ => None,
        })
        .filter(|(_, id, _)| p.entities(*id).any(|e| opening_layers.iter().any(|layer| layer == e.layer_id)))
        .collect();
    let ids: Vec<Id> = plans.iter().map(|(_, id, _)| *id).collect();
    let mut found: Vec<(f64, usize, Opening)> = Vec::new();
    for ((vi, plan, level_id), openings) in plans.into_iter().zip(openings_by_plan(p, &ids)) {
        let level = doc.levels.iter().position(|l| l.id == level_id);
        let order = level.and_then(|i| doc.levels.get(i)).map_or(f64::INFINITY, |l| l.order);
        let noted = matched(&doc.opening_records, plan, &openings);
        found.extend(openings.iter().enumerate().map(|(i, o)| (order, vi, Opening { level, record: noted.get(&i).copied(), ..o.clone() })));
    }
    found.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then_with(|| a.2.mark.at.x.total_cmp(&b.2.mark.at.x))
            .then_with(|| a.2.mark.at.y.total_cmp(&b.2.mark.at.y))
    });
    let (mut doors, mut windows) = (0, 0);
    let mut out: Vec<Opening> = found.into_iter().map(|(_, _, o)| o).collect();
    let mut typed: HashSet<String> = HashSet::new();
    for o in &mut out {
        let mark = o.record.and_then(|r| doc.opening_records.get(r)).map(|r| &r.mark).filter(|m| !m.is_empty());
        if let Some(mark) = mark.filter(|m| typed.insert(m.to_uppercase())) {
            o.mark.mark = mark.clone();
        }
    }
    for o in out.iter_mut().filter(|o| o.mark.mark.is_empty()) {
        let (letter, n) = if o.door { ('D', &mut doors) } else { ('W', &mut windows) };
        while o.mark.mark.is_empty() || typed.contains(&o.mark.mark) {
            *n += 1;
            o.mark.mark = format!("{letter}{n:02}");
        }
    }
    out
}

/// Each opening's mark, for the plans' annotation blocks.
pub fn plan_marks(d: &Drawing) -> Vec<PlanMark> {
    DrawingProject::new(d).map_or_else(|_| Vec::new(), |p| openings(&p).into_iter().map(|o| o.mark).collect())
}

/// [`plan_marks`] and [`elevation_marks`] from one search for the openings.
pub(crate) fn marks(p: &DrawingProject<'_>) -> (Vec<PlanMark>, Vec<ElevationMark>) {
    let found = openings(p);
    let elevation = marks_on_elevations(p, &found);
    (found.into_iter().map(|o| o.mark).collect(), elevation)
}

/// Where segment `a`–`b` crosses the cut `from`–`to`, as the distance along the cut.
fn crossing_u(from: Point2, to: Point2, a: Point2, b: Point2) -> Option<f64> {
    let (cut, span) = (sub2(to, from), sub2(b, a));
    let (cut_len, span_len) = (dist2(from, to), dist2(a, b));
    let denom = cross2(cut, span);
    if denom.abs() <= TOLERANCE.angle_deg.to_radians().sin() * cut_len * span_len {
        return None;
    }
    let along_cut = cross2(sub2(a, from), span) / denom * cut_len;
    let along_span = cross2(sub2(a, from), cut) / denom * span_len;
    let within = |t: f64, len: f64| t >= -TOLERANCE.coincidence_mm && t <= len + TOLERANCE.coincidence_mm;
    (within(along_cut, cut_len) && within(along_span, span_len)).then_some(along_cut)
}

/// A section's openings that have a head and a sill: (u, sill z, head z, cut wall width).
///
/// Its bridges first, then by `u` each opening standing under a wall with no wall drawn below it
/// (LAMB T717): a downward-facing free end of a straight run whose cap (the segment `run.width`
/// long square to the run through the end) an opening-layer entity touches within
/// `TOLERANCE.grouping_mm`. Its head is that end's z, its sill the lowest z of the entity's
/// connected opening cluster. A cluster touching two free-end caps is left to the bridges.
pub(crate) fn section_openings(p: &DrawingProject<'_>, section: Id) -> Vec<(f64, f64, f64, f64)> {
    let Some(view) = p.view(section) else { return Vec::new() };
    let params = wall_params(p, section);
    let graph = wall_graph(p, section, &params);
    let mut out: Vec<(f64, f64, f64, f64)> = graph
        .bridges
        .iter()
        .filter_map(|b| {
            let (a, c) = (vertical_local_to_uz(&view, b.from), vertical_local_to_uz(&view, b.to));
            let width = graph.runs.get(b.a.0).map_or(0.0, |r| r.width);
            ((a.z - c.z).abs() > TOLERANCE.coincidence_mm).then(|| ((a.u + c.u) / 2.0, a.z.min(c.z), a.z.max(c.z), width))
        })
        .collect();
    // The cap of every downward-facing free end of a straight run: (end, cap, run width).
    let down = -TOLERANCE.angle_deg.to_radians().cos();
    let caps: Vec<(Point2, ResolvedSegment, f64)> = graph
        .free_ends
        .iter()
        .filter_map(|&(i, end)| {
            let run = graph.runs.get(i)?;
            let RunCurve::Line { from, to } = run.centreline else { return None };
            let (at, away) = if end == RunEnd::Start { (from, to) } else { (to, from) };
            let (a, b) = (vertical_local_to_uz(&view, at), vertical_local_to_uz(&view, away));
            let outward = normalize2(Point2 { x: a.u - b.u, y: a.z - b.z });
            if outward.y >= down {
                return None;
            }
            let dir = normalize2(sub2(at, away));
            let half = Point2 { x: -dir.y * run.width / 2.0, y: dir.x * run.width / 2.0 };
            Some((at, ResolvedSegment { index: 0, from: sub2(at, half), to: add2(at, half), bulge: 0.0 }, run.width))
        })
        .collect();
    if caps.is_empty() {
        return out;
    }
    let clusters = opening_clusters(p, section, &params.opening_layer_ids);
    let touches = |a: &[ResolvedSegment], b: &[ResolvedSegment]| {
        a.iter().flat_map(|s| [s.from, s.to]).any(|pt| b.iter().any(|t| closest_point_on_segment(t, pt).distance <= TOLERANCE.grouping_mm))
    };
    let mut found: Vec<(f64, f64, f64, f64)> = Vec::new();
    for (at, cap, width) in &caps {
        let cap = std::slice::from_ref(cap);
        let Some(cluster) = clusters.iter().find(|c| touches(c, cap) || touches(cap, c)) else { continue };
        let capped = caps
            .iter()
            .filter(|(_, other, _)| touches(cluster, std::slice::from_ref(other)) || touches(std::slice::from_ref(other), cluster))
            .count();
        if capped > 1 {
            continue;
        }
        let head = vertical_local_to_uz(&view, *at);
        let sill = cluster.iter().flat_map(|s| [s.from, s.to]).map(|pt| vertical_local_to_uz(&view, pt).z).fold(f64::INFINITY, f64::min);
        if head.z - sill > TOLERANCE.coincidence_mm {
            found.push((head.u, sill, head.z, *width));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.extend(found);
    out
}

/// The segments of each connected group of `view`'s entities on `layers`, touching within
/// `TOLERANCE.grouping_mm`, in entity id order.
fn opening_clusters(p: &DrawingProject<'_>, view: Id, layers: &[String]) -> Vec<Vec<ResolvedSegment>> {
    let mut ents: Vec<(Id, Vec<ResolvedSegment>)> = p
        .entities(view)
        .filter(|e| layers.iter().any(|id| id == e.layer_id))
        .filter_map(|e| e.polyline.as_ref().map(|poly| (e.id, resolved_segments(poly))))
        .filter(|(_, segs)| !segs.is_empty())
        .collect();
    ents.sort_by_key(|(id, _)| *id);
    let near = |a: &[ResolvedSegment], b: &[ResolvedSegment]| {
        a.iter().flat_map(|s| [s.from, s.to]).any(|pt| b.iter().any(|t| closest_point_on_segment(t, pt).distance <= TOLERANCE.grouping_mm))
    };
    let mut groups: Vec<Vec<ResolvedSegment>> = Vec::new();
    for (_, segs) in ents {
        let (joined, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|g| near(g, &segs) || near(&segs, g));
        let mut merged = segs;
        merged.extend(joined.into_iter().flatten());
        groups = rest;
        groups.push(merged);
    }
    groups
}

/// The jamb caps of opening `o`: each straight segment of any entity of its plan, within
/// `TOLERANCE.grouping_mm` of either end of the bridge (a point on the wall's centreline) and square
/// to it within `TOLERANCE.angle_deg`. `lines` are the plan's ([`plan_lines`]).
fn caps<'l, 'a>(lines: &'l [(EntityRef<'a>, Vec<ResolvedSegment>)], o: &Opening) -> Vec<(&'l EntityRef<'a>, &'l ResolvedSegment)> {
    let along = normalize2(sub2(o.to, o.from));
    let square = TOLERANCE.angle_deg.to_radians().sin();
    // The box around a straight segment: most of a plan is ruled out by it.
    let in_reach = |s: &ResolvedSegment, p: Point2| {
        let g = TOLERANCE.grouping_mm;
        p.x >= s.from.x.min(s.to.x) - g && p.x <= s.from.x.max(s.to.x) + g && p.y >= s.from.y.min(s.to.y) - g && p.y <= s.from.y.max(s.to.y) + g
    };
    let is_cap = |s: &ResolvedSegment| {
        let len = dist2(s.from, s.to);
        !is_arc(s.bulge)
            && len > TOLERANCE.coincidence_mm
            && dot2(sub2(s.to, s.from), along).abs() <= square * len
            && [o.from, o.to].iter().any(|end| in_reach(s, *end) && closest_point_on_segment(s, *end).distance <= TOLERANCE.grouping_mm)
    };
    lines.iter().flat_map(|(e, segments)| segments.iter().filter(|s| is_cap(s)).map(move |s| (e, s))).collect()
}

/// The ends of `s`, a segment of vertical view `view`, as (u, z), lower first, when it is straight,
/// upright within `TOLERANCE.angle_deg` and has a height.
fn upright(view: &ViewRef<'_>, s: &ResolvedSegment) -> Option<(Uz, Uz)> {
    let (a, b) = (vertical_local_to_uz(view, s.from), vertical_local_to_uz(view, s.to));
    let (low, high) = if a.z <= b.z { (a, b) } else { (b, a) };
    let rise = high.z - low.z;
    (!is_arc(s.bulge) && rise > TOLERANCE.coincidence_mm && (a.u - b.u).abs() <= TOLERANCE.angle_deg.to_radians().tan() * rise).then_some((low, high))
}

/// The extents of the uprights of the elevation line `at` is on that end at `at` (LAMB T831). None
/// for a line of any other view.
fn uprights_at(p: &DrawingProject<'_>, at: &LinkAnchor) -> Vec<VerticalExtent> {
    let Some(view) = p.entity_view_id(at.entity_id).and_then(|v| p.view(v)).filter(|v| v.elevation) else { return Vec::new() };
    let Some(segments) = p.entity(at.entity_id).and_then(|e| e.polyline.as_deref().map(resolved_segments)) else { return Vec::new() };
    let Some(point) = segments.iter().find(|s| s.index == at.segment_index).map(|s| point_at_param(s, at.segment_param)) else { return Vec::new() };
    segments
        .iter()
        .filter(|s| dist2(s.from, point).min(dist2(s.to, point)) <= TOLERANCE.coincidence_mm)
        .filter_map(|s| upright(&view, s))
        .map(|(low, high)| VerticalExtent { bottom: low.z, top: high.z })
        .collect()
}

/// The vertical extent the jamb [`caps`] of opening `o` take from their links to an elevation (LAMB
/// T722). An extent whose top is not above its bottom by more than `TOLERANCE.coincidence_mm` gives
/// way to the uprights standing at the cap's links ([`uprights_at`]); with none (a cap linked to a
/// level line) it is passed over. `None` when no cap has an authored or proposed extent, or when two
/// extents differ by more than `TOLERANCE.height_agreement_mm`.
fn jamb_extent(p: &DrawingProject<'_>, lines: &[(EntityRef<'_>, Vec<ResolvedSegment>)], o: &Opening) -> Option<VerticalExtent> {
    let agree = |a: f64, b: f64| (a - b).abs() <= TOLERANCE.height_agreement_mm;
    let mut read: Option<VerticalExtent> = None;
    for (e, s) in caps(lines, o) {
        let spans = resolve_cut_segment(p, e, s.index).unwrap_or_default();
        let [span] = spans.as_slice() else { continue };
        if !matches!(span.provenance, ProvenanceKind::Authored | ProvenanceKind::Proposed) {
            continue;
        }
        let Some(extent) = span.extent else { continue };
        let extents = if extent.top - extent.bottom > TOLERANCE.coincidence_mm {
            vec![extent]
        } else {
            p.links_for_segment(e.id, s.index).iter().flat_map(|l| uprights_at(p, l.other)).collect()
        };
        for extent in extents {
            match &read {
                Some(first) if !agree(first.top, extent.top) || !agree(first.bottom, extent.bottom) => return None,
                Some(_) => {}
                None => read = Some(extent),
            }
        }
    }
    read
}

/// The floor of `level` and the next floor above it, infinite when there is none.
fn storey(levels: &[Level], level: &Level) -> (f64, f64) {
    let floor = level.floor_elevation.value;
    let next = levels.iter().map(|l| l.floor_elevation.value).filter(|z| *z > floor + TOLERANCE.coincidence_mm).fold(f64::INFINITY, f64::min);
    (floor, next)
}

/// Whether a sill at `z` stands on the level from `floor` up to `next`.
fn on_level((floor, next): (f64, f64), z: f64) -> bool {
    z >= floor - TOLERANCE.coincidence_mm && z < next - TOLERANCE.coincidence_mm
}

/// Why an opening has no height or sill, for SETCHECK (LAMB T831). It words a message and never
/// fills in a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unread {
    /// Inside the house, and no section cuts it.
    Inside,
    /// Outside, no section cuts it and no elevation draws it.
    NotDrawn,
    /// A line on its own layer stands at one of its jambs on `elevation`, linked to neither.
    NotLinked {
        elevation: Id,
        /// Its plan is cut between that line's ends.
        cut_through: bool,
        /// Its jambs on the plan have a line of role `cut`.
        role_cut: bool,
    },
}

/// Why each opening of `found` shows no height or sill in `rows`, its row; `None` when it shows both, or
/// when none of the reasons is true: a section cuts it without drawing it, or its jambs are linked to
/// sides that disagree.
pub(crate) fn unread(p: &DrawingProject<'_>, found: &[Opening], rows: &[OpeningRow]) -> Vec<Option<Unread>> {
    let missing = |i: usize| rows.get(i).is_some_and(OpeningRow::lacks_size);
    if !(0..found.len()).any(missing) {
        return vec![None; found.len()];
    }
    let marks = facing_marks(p, found, rows);
    let mut plans: HashMap<Id, PlanLines<'_>> = HashMap::new();
    let mut why = Vec::with_capacity(found.len());
    for (i, o) in found.iter().enumerate() {
        why.push(if missing(i) {
            let (cuts, lines) = plans.entry(o.mark.plan).or_insert_with_key(|id| (section_cuts(p, *id), plan_lines(p, *id)));
            let cut = cuts.iter().any(|c| crossing_u(c.from, c.to, o.from, o.to).is_some());
            let caps = caps(lines, o);
            if !o.exterior {
                (!cut).then_some(Unread::Inside)
            } else {
                let on = marks.iter().filter(|m| m.row == i).map(|m| m.view);
                not_linked(p, o, &caps, on).or_else(|| (!cut && !linked_to_a_side(p, &caps)).then_some(Unread::NotDrawn))
            }
        } else {
            None
        });
    }
    why
}

/// A plan's section cut lines and its [`plan_lines`].
type PlanLines<'a> = (Vec<CutLineOverlay>, Vec<(EntityRef<'a>, Vec<ResolvedSegment>)>);

/// Whether a cap is linked to an elevation line with a height, or to the foot of one.
fn linked_to_a_side(p: &DrawingProject<'_>, caps: &[(&EntityRef<'_>, &ResolvedSegment)]) -> bool {
    let side = |a: &LinkAnchor| {
        let view = p.entity_view_id(a.entity_id).and_then(|v| p.view(v)).filter(|v| v.elevation)?;
        let segments = resolved_segments(p.entity(a.entity_id)?.polyline.as_deref()?);
        segments.iter().find(|s| s.index == a.segment_index).and_then(|s| upright(&view, s))
    };
    caps.iter().any(|(e, s)| p.links_for_segment(e.id, s.index).iter().any(|l| side(l.other).is_some() || !uprights_at(p, l.other).is_empty()))
}

/// [`Unread::NotLinked`] for the first of `elevations` where a line on a layer of opening `o` stands
/// upright within `TOLERANCE.grouping_mm` of either jamb's `u`, from a foot on the opening's level,
/// and is linked to none of its `caps`.
fn not_linked(
    p: &DrawingProject<'_>,
    o: &Opening,
    caps: &[(&EntityRef<'_>, &ResolvedSegment)],
    elevations: impl Iterator<Item = Id>,
) -> Option<Unread> {
    let levels = &p.document().levels;
    let storey = storey(levels, o.level.and_then(|i| levels.get(i))?);
    let plan = p.view(o.mark.plan)?;
    let Some(Placement::Plan { cut_elevation, .. }) = plan.placement else { return None };
    let ends = [plan_local_to_global_xy(&plan, o.from).ok()?, plan_local_to_global_xy(&plan, o.to).ok()?];
    let own: Vec<EntityRef<'_>> = o.ids.iter().filter_map(|id| p.entity(*id)).collect();
    let is_own = |layer: &str| own.iter().any(|e| e.layer_id == layer);
    let linked: HashSet<Id> = caps.iter().flat_map(|(e, s)| p.links_for_segment(e.id, s.index)).map(|l| l.other.entity_id).collect();
    for id in elevations {
        let Some(view) = p.view(id) else { continue };
        let Some(host) = view.host_view_id().and_then(|h| p.view(h)) else { continue };
        let Ok(basis) = vertical_basis(&view, &host) else { continue };
        let jambs = ends.map(|e| project_to_u(&basis, e));
        let sides: Vec<(Uz, Uz)> = p
            .entities(id)
            .filter(|e| is_own(e.layer_id) && !linked.contains(&e.id))
            .filter_map(|e| Some(resolved_segments(e.polyline.as_deref()?)))
            .flatten()
            .filter_map(|s| upright(&view, &s))
            .filter(|(low, _)| on_level(storey, low.z) && jambs.iter().any(|u| (u - low.u).abs() <= TOLERANCE.grouping_mm))
            .collect();
        if sides.is_empty() {
            continue;
        }
        let tol = TOLERANCE.coincidence_mm;
        let cut_through = sides.iter().any(|(low, high)| *cut_elevation >= low.z - tol && *cut_elevation <= high.z + tol);
        // The lines a link can end on: its own at the jambs, else the wall's there, else what spans it.
        let is_cut = |e: &EntityRef<'_>| p.role_of(e) == LineRole::Cut;
        let mut at_jambs: Vec<&EntityRef<'_>> = caps.iter().map(|(e, _)| *e).filter(|e| is_own(e.layer_id)).collect();
        if at_jambs.is_empty() {
            at_jambs = caps.iter().map(|(e, _)| *e).collect();
        }
        let role_cut = if at_jambs.is_empty() { own.iter().any(is_cut) } else { at_jambs.into_iter().any(is_cut) };
        return Some(Unread::NotLinked { elevation: id, cut_through, role_cut });
    }
    None
}

/// Every entity of `plan` that has segments, with them.
fn plan_lines<'a>(p: &'a DrawingProject<'_>, plan: Id) -> Vec<(EntityRef<'a>, Vec<ResolvedSegment>)> {
    p.entities(plan)
        .filter_map(|e| {
            let segments = resolved_segments(e.polyline.as_deref()?);
            Some((e, segments))
        })
        .collect()
}

/// The opening detail of each bridge of `plan`'s wall graph, placeable or not; empty in a plan with no
/// detail tag, where no opening has one.
fn opening_details(d: &Drawing, plan: Id) -> Vec<Option<Id>> {
    if tags_in(d, plan).map_or(true, |tags| tags.is_empty()) {
        return Vec::new();
    }
    let id = |r: RunDetail| match r {
        RunDetail::Tagged(id) | RunDetail::Spread(id) | RunDetail::Gap(id) => id.parse().ok().map(Id),
        RunDetail::Conflict | RunDetail::Untyped => None,
    };
    resolve_view_openings(d, plan).unwrap_or_default().into_iter().map(id).collect()
}

/// What the rows read of one plan, whatever number of openings it has.
struct PlanRead<'a> {
    cuts: Vec<CutLineOverlay>,
    details: Vec<Option<Id>>,
    lines: Vec<(EntityRef<'a>, Vec<ResolvedSegment>)>,
}

/// Every opening of every placed plan, in row order.
pub fn opening_rows(d: &Drawing) -> Vec<OpeningRow> {
    DrawingProject::new(d).map_or_else(|_| Vec::new(), |p| rows_of(&p, &openings(&p)))
}

/// The cut lines of the sections crossing `plan`.
fn section_cuts(p: &DrawingProject<'_>, plan: Id) -> Vec<CutLineOverlay> {
    let is_section =
        |id: Id| p.document().views.iter().any(|v| matches!(v, AnyView::Vertical(s) if s.id == id && s.intent == VerticalIntent::Section));
    let cuts = compute_cut_lines_for_view(p, plan).unwrap_or_default();
    cuts.into_iter().filter(|c| is_section(c.source_view_id)).collect()
}

/// The row of each opening of `found`.
pub(crate) fn rows_of(p: &DrawingProject<'_>, found: &[Opening]) -> Vec<OpeningRow> {
    let (d, doc) = (p.drawing(), p.document());
    let levels = &doc.levels;
    let name_of = |id: Id| doc.views.iter().find(|v| v.id() == id).map(|v| v.name().to_owned());
    let mut sections: HashMap<Id, Vec<(f64, f64, f64, f64)>> = HashMap::new();
    let mut plans: HashMap<Id, PlanRead<'_>> = HashMap::new();
    let mut rows = Vec::with_capacity(found.len());
    for o in found {
        let level = o.level.and_then(|i| levels.get(i));
        let plan = plans.entry(o.mark.plan).or_insert_with_key(|id| PlanRead {
            cuts: section_cuts(p, *id),
            details: opening_details(d, *id),
            lines: plan_lines(p, *id),
        });
        let crossing = plan.cuts.iter().find_map(|c| crossing_u(c.from, c.to, o.from, o.to).map(|u| (c.source_view_id, u)));
        // (height, sill above the floor)
        let read = level.and_then(|level| {
            let storey = storey(levels, level);
            let cut = crossing.and_then(|(section, u)| {
                sections
                    .entry(section)
                    .or_insert_with(|| section_openings(p, section))
                    .iter()
                    .filter(|(at, sill, _, _)| (at - u).abs() <= o.wall_width && on_level(storey, *sill))
                    .min_by(|a, b| (a.0 - u).abs().total_cmp(&(b.0 - u).abs()))
                    .map(|(_, sill, head, _)| (*sill, *head))
            });
            let seen = || jamb_extent(p, &plan.lines, o).map(|e| (e.bottom, e.top)).filter(|(sill, _)| on_level(storey, *sill));
            cut.or_else(seen).map(|(sill, head)| (head - sill, sill - storey.0))
        });
        let jamb_detail = plan.details.get(o.bridge).copied().flatten().and_then(name_of);
        let record = o.record.and_then(|r| doc.opening_records.get(r));
        let typed = |t: &String| (!t.is_empty()).then(|| t.clone());
        rows.push(OpeningRow {
            mark: o.mark.mark.clone(),
            kind: if o.door { "Door" } else { "Window" }.to_owned(),
            level: level.map_or_else(|| NONE.to_owned(), |l| l.name.clone()),
            width: dist2(o.from, o.to),
            height: read.map(|c| c.0),
            sill: read.map(|c| c.1),
            jamb_detail,
            type_mark: record.and_then(|r| typed(&r.type_mark)),
            remarks: record.and_then(|r| typed(&r.remarks)),
            typed_height: record.and_then(|r| r.height),
            typed_sill: record.and_then(|r| r.sill),
        });
    }
    rows
}

/// Every placed elevation's marks of the openings facing it, in the elevations' document order,
/// then row order. An unreadable drawing has none.
pub fn elevation_marks(d: &Drawing) -> Vec<ElevationMark> {
    DrawingProject::new(d).map_or_else(|_| Vec::new(), |p| marks_on_elevations(&p, &openings(&p)))
}

/// [`elevation_marks`] of the openings `found`.
fn marks_on_elevations(p: &DrawingProject<'_>, found: &[Opening]) -> Vec<ElevationMark> {
    let placed_elevation = |v: &AnyView| matches!(v, AnyView::Vertical(e) if e.intent == VerticalIntent::Elevation && e.placement.is_some());
    if found.is_empty() || !p.document().views.iter().any(placed_elevation) {
        return Vec::new();
    }
    facing_marks(p, found, &rows_of(p, found))
}

/// [`marks_on_elevations`] of `found` with its `rows`.
fn facing_marks(p: &DrawingProject<'_>, found: &[Opening], rows: &[OpeningRow]) -> Vec<ElevationMark> {
    let doc = p.document();
    let levels = &doc.levels;
    // Each exterior opening in global XY: (row index, level, global midpoint, global out, z, floor).
    let placed: Vec<(usize, usize, Point2, Point2, f64, f64)> = found
        .iter()
        .enumerate()
        .filter(|(_, o)| o.exterior)
        .filter_map(|(i, o)| {
            let level = o.level?;
            let floor = levels.get(level)?.floor_elevation.value;
            let plan = p.view(o.mark.plan)?;
            let at = plan_local_to_global_xy(&plan, o.mark.at).ok()?;
            let out = sub2(plan_local_to_global_xy(&plan, add2(o.mark.at, o.mark.out)).ok()?, at);
            let row = rows.get(i)?;
            let z = match (row.sill, row.height) {
                (Some(sill), Some(height)) => floor + sill + height / 2.0,
                _ => floor + UNREAD_MARK_Z_MM,
            };
            Some((i, level, at, out, z, floor))
        })
        .collect();
    let mut marks = Vec::new();
    for v in &doc.views {
        let AnyView::Vertical(e) = v else { continue };
        if e.intent != VerticalIntent::Elevation {
            continue;
        }
        let Some(view) = p.view(e.id) else { continue };
        let Some(host) = view.host_view_id().and_then(|h| p.view(h)) else { continue };
        let Ok(b) = vertical_basis(&view, &host) else { continue };
        let gaze = vertical_gaze_dir(b.c_hat, b.flipped);
        let tol = TOLERANCE.coincidence_mm;
        // (row index, level, u, depth, z, floor) of each facing opening inside the cut line.
        let facing: Vec<(usize, usize, f64, f64, f64, f64)> = placed
            .iter()
            .filter(|(.., out, _, _)| dot2(*out, gaze) <= -std::f64::consts::FRAC_1_SQRT_2)
            .map(|&(i, level, at, _, z, floor)| (i, level, dot2(sub2(at, b.origin_xy), b.c_hat), dot2(sub2(at, b.origin_xy), gaze), z, floor))
            .filter(|&(_, _, u, ..)| u >= -tol && u <= b.length_mm + tol)
            .collect();
        for &(i, level, u, depth, z, floor) in &facing {
            let hidden = facing.iter().any(|&(j, l, u2, d2, ..)| j != i && l == level && (u2 - u).abs() <= HIDE_U_MM && d2 < depth - tol);
            if hidden {
                continue;
            }
            let Some(o) = found.get(i) else { continue };
            marks.push(ElevationMark { view: e.id, mark: o.mark.mark.clone(), at: vertical_uz_to_local(&view, Uz { u, z }), u, floor, row: i });
        }
    }
    marks
}

/// Whole millimetres, never `-0`.
pub(crate) fn mm(v: f64) -> String {
    format!("{:.0}", v.round() + 0.0)
}

/// A row's table cells, in [`HEADER`] order.
fn cells(r: &OpeningRow) -> Vec<String> {
    let opt = |v: Option<f64>| v.map_or_else(|| NONE.to_owned(), mm);
    let (height, sill) = r.shown_size();
    vec![
        r.mark.clone(),
        r.kind.clone(),
        r.level.clone(),
        mm(r.width),
        opt(height),
        opt(sill),
        r.jamb_detail.clone().unwrap_or_else(|| NONE.to_owned()),
    ]
}

/// A row's table cells, in [`NOTED_HEADER`] order.
fn noted_cells(r: &OpeningRow) -> Vec<String> {
    let typed = |t: &Option<String>| t.clone().unwrap_or_else(|| NONE.to_owned());
    let mut out = cells(r);
    out.insert(2, typed(&r.type_mark));
    out.push(typed(&r.remarks));
    out
}

/// The opening schedule with its top-left corner at `at` (paper mm).
pub fn opening_table(rows: &[OpeningRow], at: Point2) -> Table {
    if rows.iter().any(|r| r.type_mark.is_some() || r.remarks.is_some()) {
        let rows: Vec<Vec<String>> = rows.iter().map(noted_cells).collect();
        return bom::schedule_table(OPENING_TITLE, &NOTED_HEADER, &NOTED_COL_WIDTHS, &rows, at);
    }
    let rows: Vec<Vec<String>> = rows.iter().map(cells).collect();
    bom::schedule_table(OPENING_TITLE, &HEADER, &COL_WIDTHS, &rows, at)
}

/// Refreshes the Opening Schedule on its set sheet, and those it continues on, from
/// [`opening_rows`]; no rows touches nothing.
pub(crate) fn refresh_opening_schedule(d: &mut Drawing) -> Result<Vec<SheetChange>> {
    let rows = opening_rows(d);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    longtable::refresh(d, DEFAULT_LAYOUT, OPENING_TITLE, None, &|at| opening_table(&rows, at), |_| false)
}

/// The handle of the opening schedule on `layout`, and its table.
#[cfg(test)]
fn schedule_on(d: &Drawing, layout: &str) -> Option<(Handle, Table)> {
    titled_on(d, layout, OPENING_TITLE)
}

/// The handle of the table titled `title` on `layout`, and the table.
pub(crate) fn titled_on(d: &Drawing, layout: &str, title: &str) -> Option<(Handle, Table)> {
    d.layout(layout)?.entities.iter().find_map(|e| match &e.kind {
        EntityKind::Table(t) if t.cells.first().and_then(|r| r.first()).is_some_and(|c| c.text == title) => Some((e.handle, t.clone())),
        _ => None,
    })
}

/// A schedule command's `{layout?, at?}`: writes the table `make` builds, titled `title`, on
/// `layout` (default its home, [`longtable::home_of`] of `default_layout`, its own sheet) at `at` (default where it stands, else the sheet's usable
/// top-left), replacing one of that title. With `split`, on `default_layout`, a table too long for
/// the sheet continues in further parts ([`crate::longtable`]). Asked for on `default_layout`, one that
/// shares another schedule's sheet moves there. One undo step, none when nothing changes. Returns the layout and the table's handle, part 1's.
pub(crate) fn write_schedule(
    s: &mut Session,
    cmd: &str,
    p: &Value,
    default_layout: &str,
    title: &str,
    make: &dyn Fn(Point2) -> Table,
    split: Option<Glued>,
) -> Result<(String, Handle)> {
    let asked = match p.get("layout").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(v.as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(cmd, "`layout` must be a layout name"))?),
    };
    let at = match p.get("at").filter(|v| !v.is_null()) {
        None => None,
        Some(_) => Some(point_param(cmd, p, "at")?),
    };
    // Build on a copy and assign it back once: one undo step, and none when nothing changes.
    let mut d = s.doc()?.clone();
    let (layout, mut changed) = match asked.filter(|l| *l != default_layout) {
        None => {
            let changed = longtable::write_at_home(&mut d, (default_layout, title), asked.is_some(), at, make, split)?;
            (longtable::home_of(&d, default_layout, title), changed)
        }
        Some(layout) => (layout.to_owned(), bom::refresh_on(&mut d, layout, title, None, make)?.is_some()),
    };
    let (handle, table) = titled_on(&d, &layout, title).ok_or_else(|| other("The schedule was not written"))?;
    if let Some(at) = at.filter(|at| (table.insert.x, table.insert.y) != (at.x, at.y)) {
        let l = d.layouts.iter_mut().find(|l| l.name == layout).ok_or_else(|| other("The schedule's layout is gone"))?;
        l.entities.modify(handle, |e| {
            if let EntityKind::Table(t) = &mut e.kind {
                t.insert = Vec3::new(at.x, at.y, 0.0);
            }
        });
        changed = true;
    }
    if changed {
        longtable::commit(s, d)?;
    }
    Ok((layout, handle))
}

pub(crate) fn openingschedule(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = opening_rows(s.doc()?);
    if rows.is_empty() {
        return Err(other("No openings: no placed plan has a door or window spanning a wall gap"));
    }
    let (layout, handle) = write_schedule(s, "openingschedule", p, DEFAULT_LAYOUT, OPENING_TITLE, &|at| opening_table(&rows, at), Some(|_| false))?;
    let message = format!("{OPENING_TITLE} on \"{layout}\": {} openings.", rows.len());
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            let (height, sill) = r.shown_size();
            json!({ "mark": r.mark, "type": r.kind, "typeMark": r.type_mark, "level": r.level, "width": r.width, "height": height,
                "sill": sill, "jambDetail": r.jamb_detail, "remarks": r.remarks })
        })
        .collect();
    Ok(json!({ "layout": layout, "handle": format!("{:X}", handle.0), "rows": rows, "message": message }))
}

/// OPENINGSCHEDULE: `Enter layout for the opening schedule <A602>:`.
struct OpeningSchedule;

impl Interactive for OpeningSchedule {
    fn name(&self) -> &'static str {
        "openingschedule"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter layout for the opening schedule", Accept::TEXT).default(DEFAULT_LAYOUT.to_owned())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(layout) = name_input(i, DEFAULT_LAYOUT) else { return Ok(Step::Continue) };
        match openingschedule(s, &json!({ "layout": layout })) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn openingschedule_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(OpeningSchedule))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::annotations::tests::mark_texts;
    use crate::schema::{annotation_block_name, read_document};
    use cadcraft_engine::cmd::file::{IoHooks, set_io};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn id(v: &Value) -> T<Id> {
        Ok(Id(v["viewId"].as_u64().ok_or("no id")?))
    }

    /// A fresh LAMB project, its observers installed and its plan edited.
    pub(crate) fn project() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    /// Makes layer `name` current, adding it when absent.
    pub(crate) fn layer(s: &mut Session, name: &str) -> R {
        if s.doc()?.layers.iter().any(|l| l.name == name) {
            s.execute("layer.current", &json!({ "name": name }))?;
        } else {
            s.execute("layer.new", &json!({ "name": name, "current": true }))?;
        }
        Ok(())
    }

    /// Draws a 5000 × 4000, 200-thick room on the edited plan: a `(lo, hi)` gap in its south wall
    /// (y 0..200), and one in its north wall (y 3800..4000) when given.
    pub(crate) fn walls(s: &mut Session, south: (f64, f64), north: Option<(f64, f64)>) -> R {
        walls_at(s, 0.0, south, north)
    }

    /// [`walls`] moved `dy` north.
    fn walls_at(s: &mut Session, dy: f64, south: (f64, f64), north: Option<(f64, f64)>) -> R {
        layer(s, "WALL-EXT")?;
        for (y0, x0, x1, y1) in [(dy, 0.0, 5000.0, 4000.0 + dy), (200.0 + dy, 200.0, 4800.0, 3800.0 + dy)] {
            match north {
                Some(n) => {
                    s.execute("pline", &json!({ "vertices": [[south.0, y0], [x0, y0], [x0, y1], [n.0, y1]] }))?;
                    s.execute("pline", &json!({ "vertices": [[n.1, y1], [x1, y1], [x1, y0], [south.1, y0]] }))?;
                }
                None => {
                    s.execute("pline", &json!({ "vertices": [[south.0, y0], [x0, y0], [x0, y1], [x1, y1], [x1, y0], [south.1, y0]] }))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn opening(s: &mut Session, layer: &str, a: (f64, f64), b: (f64, f64)) -> R {
        self::layer(s, layer)?;
        s.execute("line", &json!({ "points": [[a.0, a.1], [b.0, b.1]] }))?;
        Ok(())
    }

    /// Level 1: a window 2000..3000 in the south wall, a door 1000..1900 in the north. `First` at
    /// 3000: a door 500..1400 in the south wall. Returns (session, ground, first), ground edited.
    fn two_levels() -> T<(Session, Id, Id)> {
        let (mut s, ground) = project()?;
        walls(&mut s, (2000.0, 3000.0), Some((1000.0, 1900.0)))?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        opening(&mut s, "door-1", (1000.0, 3900.0), (1900.0, 3900.0))?;
        let first = id(&s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 3000, "name": "First" }))?)?;
        s.execute("editview", &json!({ "viewId": first.0 }))?;
        walls(&mut s, (500.0, 1400.0), None)?;
        opening(&mut s, "door-1", (500.0, 100.0), (1400.0, 100.0))?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        Ok((s, ground, first))
    }

    /// A section cut across the south wall at x = 2500 (the wall's centreline at u 1100), with each
    /// `(sill, head)` opening drawn in the wall from z 0 up to `top`.
    pub(crate) fn section_through(s: &mut Session, plan: Id, windows: &[(f64, f64)], top: f64) -> T<Id> {
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 2500, "y": -1000}, "cutTo": {"x": 2500, "y": 1000} }),
        )?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        layer(s, "WALL-EXT")?;
        let mut z = 0.0;
        for &(sill, head) in windows.iter().chain([&(top, top)]) {
            for u in [1000.0, 1200.0] {
                s.execute("pline", &json!({ "vertices": [[u, z], [u, sill]] }))?;
            }
            z = head;
        }
        layer(s, "WINDOW")?;
        for &(sill, head) in windows {
            s.execute("pline", &json!({ "vertices": [[1100.0, sill], [1100.0, head]] }))?;
        }
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(sec)
    }

    /// [`section_through`]'s cut with a door: wall from `head` to `top` (and from `footing` up to
    /// z 0 when given), a `DOOR` line at u 1100 from z 0 to `head`, nothing else below it.
    pub(crate) fn door_section_through(s: &mut Session, plan: Id, head: f64, top: f64, footing: Option<f64>) -> T<Id> {
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 2500, "y": -1000}, "cutTo": {"x": 2500, "y": 1000} }),
        )?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        layer(s, "WALL-EXT")?;
        for (z0, z1) in footing.map(|f| (f, 0.0)).into_iter().chain([(head, top)]) {
            for u in [1000.0, 1200.0] {
                s.execute("pline", &json!({ "vertices": [[u, z0], [u, z1]] }))?;
            }
        }
        layer(s, "DOOR")?;
        s.execute("pline", &json!({ "vertices": [[1100.0, 0.0], [1100.0, head]] }))?;
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(sec)
    }

    /// A room with door D01 at x 2000..3000 in its south wall, the plan edited.
    pub(crate) fn door_south() -> T<(Session, Id)> {
        let (mut s, plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), None)?;
        opening(&mut s, "DOOR", (2000.0, 100.0), (3000.0, 100.0))?;
        Ok((s, plan))
    }

    fn openings_of(s: &Session, section: Id) -> T<Vec<(f64, f64, f64, f64)>> {
        let d = s.doc()?;
        Ok(section_openings(&DrawingProject::new(d)?, section))
    }

    #[test]
    fn a_door_with_no_wall_below_reads_from_its_bottom_on_a602() -> R {
        let (mut s, plan) = door_south()?;
        let sec = door_section_through(&mut s, plan, 2100.0, 2700.0, None)?;
        assert_eq!(openings_of(&s, sec)?, [(1100.0, 0.0, 2100.0, 200.0)]);
        s.execute("sheetset", &json!({}))?;
        assert_eq!(body(&s)?, [["D01", "Door", "Level 1", "1000", "2100", "0", "—"]]);
        Ok(())
    }

    #[test]
    fn a_door_on_a_footing_reads_once() -> R {
        let (mut s, plan) = door_south()?;
        let sec = door_section_through(&mut s, plan, 2100.0, 2700.0, Some(-300.0))?;
        assert_eq!(openings_of(&s, sec)?.len(), 1, "{:?}", openings_of(&s, sec)?);
        assert_eq!(rows(&s)?, [["D01", "Door", "Level 1", "1000", "2100", "0", "—"]]);
        Ok(())
    }

    #[test]
    fn a_window_with_wall_below_and_none_above_stays_unread() -> R {
        let (mut s, plan) = window_south()?;
        let sec = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 2500, "y": -1000}, "cutTo": {"x": 2500, "y": 1000} }),
        )?;
        let sec = id(&sec)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        layer(&mut s, "WALL-EXT")?;
        for u in [1000.0, 1200.0] {
            s.execute("pline", &json!({ "vertices": [[u, 0.0], [u, 900.0]] }))?;
        }
        layer(&mut s, "WINDOW")?;
        s.execute("pline", &json!({ "vertices": [[1100.0, 900.0], [1100.0, 2100.0]] }))?;
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert_eq!(openings_of(&s, sec)?, []);
        assert_eq!(rows(&s)?, [["W01", "Window", "Level 1", "1000", "—", "—", "—"]]);
        Ok(())
    }

    #[test]
    fn the_elevation_facing_a_door_with_no_wall_below_marks_its_centre() -> R {
        let (mut s, plan) = door_south()?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        door_section_through(&mut s, plan, 2100.0, 2700.0, None)?;
        assert_eq!(mark_texts(&s, south)?, [("D01".to_owned(), 3000.0, 1050.0)]);
        Ok(())
    }

    fn rows(s: &Session) -> T<Vec<Vec<String>>> {
        Ok(opening_rows(s.doc()?).iter().map(cells).collect())
    }

    /// Each opening's Height and Sill cells.
    pub(crate) fn opening_cells(s: &Session) -> T<Vec<(String, String)>> {
        Ok(rows(s)?.iter().map(|r| (r[4].clone(), r[5].clone())).collect())
    }

    /// Every cell of the A602 table below its header row.
    fn body(s: &Session) -> T<Vec<Vec<String>>> {
        let (_, t) = schedule_on(s.doc()?, DEFAULT_LAYOUT).ok_or("no schedule")?;
        Ok(t.cells[2..].iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    fn laid(r: &Value) -> Vec<(String, String)> {
        let sheets = r["sheets"].as_array().map(Vec::as_slice).unwrap_or_default();
        sheets.iter().map(|x| (x["layout"].as_str().unwrap_or_default().to_owned(), x["group"].as_str().unwrap_or_default().to_owned())).collect()
    }

    pub(crate) fn erase_view(s: &mut Session, view: Id, keep_walls: bool) -> R {
        let block = s.doc()?.block(&view_block_name(view)).ok_or("no block")?;
        let gone: Vec<String> = block.entities.iter().filter(|e| !keep_walls || e.common.layer != "WALL-EXT").map(|e| e.handle.hex()).collect();
        s.execute("erase", &json!({ "handles": gone }))?;
        Ok(())
    }

    #[test]
    fn rows_marks_and_widths_run_by_level_and_a_section_fills_only_the_window_it_cuts() -> R {
        let (mut s, ground, _first) = two_levels()?;
        section_through(&mut s, ground, &[(900.0, 2100.0)], 3000.0)?;
        assert_eq!(
            rows(&s)?,
            [
                ["D01", "Door", "Level 1", "900", "—", "—", "—"],
                ["W01", "Window", "Level 1", "1000", "1200", "900", "—"],
                ["D02", "Door", "First", "900", "—", "—", "—"],
            ]
        );
        Ok(())
    }

    #[test]
    fn a_window_above_another_in_one_cut_is_read_at_its_own_level() -> R {
        let (mut s, ground, first) = two_levels()?;
        s.execute("editview", &json!({ "viewId": first.0 }))?;
        erase_view(&mut s, first, false)?;
        walls(&mut s, (2000.0, 3000.0), None)?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        section_through(&mut s, ground, &[(900.0, 2100.0), (3600.0, 5000.0)], 6000.0)?;
        let got = rows(&s)?;
        assert_eq!(got[1], ["W01", "Window", "Level 1", "1000", "1200", "900", "—"]);
        assert_eq!(got[2], ["W02", "Window", "First", "1000", "1400", "600", "—"]);
        Ok(())
    }

    #[test]
    fn a_tagged_opening_names_its_jamb_detail() -> R {
        let (mut s, plan) = crate::assembly::tests::window_room(false, true)?;
        let level =
            s.execute("level", &json!({ "mode": "create", "name": "Level 1", "floorElevationMm": 0 }))?["levelId"].as_u64().ok_or("no level")?;
        let t = lamb_core::geometry::IDENTITY_TRANSFORM;
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": t }))?;
        assert_eq!(rows(&s)?, [["W01", "Window", "Level 1", "1000", "—", "—", "JD"]]);
        Ok(())
    }

    /// The rows' mark and jamb detail, once the rows, the marks and the blocks that show them are found to
    /// equal what a copy of the drawing works out, and the details what [`opening_assembly`] resolves.
    fn agreed(s: &Session, plan: Id, elevation: Id) -> T<Vec<(String, Option<String>)>> {
        let fresh = s.doc()?.clone();
        let found = opening_rows(s.doc()?);
        let (on_plan, on_elevation) = marks(&DrawingProject::new(s.doc()?)?);
        // Other tests may have replaced what is kept; nothing kept is what the copy is read with.
        *KEPT.lock().map_err(|e| e.to_string())? = None;
        assert_eq!(found, opening_rows(&fresh));
        assert_eq!((&on_plan, &on_elevation), (&plan_marks(&fresh), &elevation_marks(&fresh)));
        let shown = |view: Id| -> T<Vec<String>> { Ok(mark_texts(s, view)?.into_iter().map(|(m, ..)| m).collect()) };
        assert_eq!(shown(plan)?, on_plan.iter().map(|m| m.mark.clone()).collect::<Vec<_>>());
        assert_eq!(shown(elevation)?, on_elevation.iter().map(|m| m.mark.clone()).collect::<Vec<_>>());
        assert!(crate::annotations::settled(&fresh)?);
        let p = DrawingProject::new(&fresh)?;
        let placed = crate::assembly::opening_assembly(&fresh, plan)?;
        for (o, row) in openings(&p).iter().zip(&found) {
            let detail = placed.iter().find(|a| a.bridge == o.bridge && a.end.is_none()).and_then(|a| a.detail);
            assert_eq!(row.jamb_detail, detail.and_then(|id| p.view(id).map(|v| v.name.to_owned())), "{}", row.mark);
        }
        Ok(found.into_iter().map(|r| (r.mark, r.jamb_detail)).collect())
    }

    #[test]
    fn marks_and_rows_follow_every_edit_of_an_opening() -> R {
        let (mut s, plan) = crate::assembly::tests::window_room(true, true)?;
        crate::install(&mut s);
        let level =
            s.execute("level", &json!({ "mode": "create", "name": "Level 1", "floorElevationMm": 0 }))?["levelId"].as_u64().ok_or("no level")?;
        let t = lamb_core::geometry::IDENTITY_TRANSFORM;
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": t }))?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let start = agreed(&s, plan, south)?;
        assert_eq!(start.len(), 3);
        assert!(start.iter().any(|(_, detail)| detail.as_deref() == Some("JD")));
        assert!(!elevation_marks(s.doc()?).is_empty());

        let on = |s: &Session, layer: &str| -> T<Vec<Handle>> {
            let block = s.doc()?.block(&view_block_name(plan)).ok_or("no block")?;
            Ok(block.entities.iter().filter(|e| e.common.layer == layer).map(|e| e.handle).collect())
        };
        let window = *on(&s, "WINDOW")?.first().ok_or("no window")?;
        let handles = json!([window.hex()]);
        // Each edit, the openings it leaves, and its undo.
        let edits = [
            ("move", json!({ "handles": handles, "delta": [0.0, 9000.0] }), 2),
            ("erase", json!({ "handles": handles }), 2),
            ("chprop", json!({ "handles": handles, "layer": "0" }), 2),
            ("chprop", json!({ "handles": handles, "layer": "DOOR" }), 3),
        ];
        layer(&mut s, "DOOR")?;
        for (command, params, left) in edits {
            s.execute(command, &params)?;
            let now = agreed(&s, plan, south)?;
            assert_eq!(now.len(), left, "{command} {params}");
            assert_ne!(now, start, "{command} {params}");
            s.undo()?;
            assert_eq!(agreed(&s, plan, south)?, start, "{command} {params}");
        }
        s.execute("erase", &json!({ "handles": handles }))?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        assert_eq!(agreed(&s, plan, south)?.len(), 3, "drawn again");
        s.undo()?;
        assert_eq!(agreed(&s, plan, south)?.len(), 2, "undone");
        Ok(())
    }

    #[test]
    fn sheetset_makes_a602_lists_it_and_a_rerun_is_a_no_op() -> R {
        let (mut s, _ground, _first) = two_levels()?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(laid(&r).contains(&("A602".to_owned(), "schedule".to_owned())), "{r}");
        assert_eq!(body(&s)?.len(), 3);
        let (_, t) = schedule_on(s.doc()?, DEFAULT_LAYOUT).ok_or("no schedule")?;
        assert_eq!(t.cells[0][0].text, OPENING_TITLE);
        assert_eq!(t.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), HEADER);
        let l = s.doc()?.layout("A001").ok_or("no list")?;
        let list = l.entities.iter().find_map(|e| if let EntityKind::Table(t) = &e.kind { Some(t.clone()) } else { None }).ok_or("no table")?;
        assert!(list.cells.iter().any(|r| r[0].text == "A602" && r[1].text == "Schedules"), "{list:?}");

        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!((undo_len(&s)?, laid(&r)), (n, vec![]), "{r}");
        Ok(())
    }

    #[test]
    fn a_moved_window_updates_only_a602_and_the_plans_mark() -> R {
        let (mut s, ground, _first) = two_levels()?;
        s.execute("sheetset", &json!({}))?;
        assert!(mark_texts(&s, ground)?.iter().any(|(m, x, y)| m == "W01" && *x == 2500.0 && *y == -300.0), "{:?}", mark_texts(&s, ground)?);

        erase_view(&mut s, ground, false)?;
        walls(&mut s, (2200.0, 3400.0), Some((1000.0, 1900.0)))?;
        opening(&mut s, "WINDOW", (2200.0, 100.0), (3400.0, 100.0))?;
        opening(&mut s, "door-1", (1000.0, 3900.0), (1900.0, 3900.0))?;
        assert!(mark_texts(&s, ground)?.iter().any(|(m, x, y)| m == "W01" && *x == 2800.0 && *y == -300.0), "{:?}", mark_texts(&s, ground)?);

        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(laid(&r), [("A602".to_owned(), "schedule".to_owned())], "{r}");
        assert_eq!(body(&s)?[1][3], "1200");
        Ok(())
    }

    #[test]
    fn no_openings_makes_no_a602_and_one_undo_takes_a_new_one_away() -> R {
        let (mut s, _plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), None)?;
        let n = undo_len(&s)?;
        assert!(s.execute("openingschedule", &json!({})).is_err(), "nothing to schedule");
        assert_eq!(undo_len(&s)?, n);
        s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout(DEFAULT_LAYOUT).is_none());

        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(body(&s)?.len(), 1);
        s.undo()?;
        assert!(s.doc()?.layout(DEFAULT_LAYOUT).is_none(), "one undo takes the sheet away");
        Ok(())
    }

    #[test]
    fn an_existing_schedule_stays_when_the_last_opening_goes() -> R {
        let (mut s, ground, first) = two_levels()?;
        s.execute("sheetset", &json!({}))?;
        let before = body(&s)?;
        for view in [ground, first] {
            s.execute("editview", &json!({ "viewId": view.0 }))?;
            erase_view(&mut s, view, true)?;
        }
        assert!(rows(&s)?.is_empty());
        s.execute("sheetset", &json!({}))?;
        assert_eq!(body(&s)?, before);
        Ok(())
    }

    #[test]
    fn the_pdf_grows_by_the_schedule_sheet() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, _plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), None)?;
        let dir = crate::testdir::TempDir::new("openings")?;
        let path = dir.join("set.pdf").to_string_lossy().into_owned();
        let before = s.execute("sheetset", &json!({ "pdf": path }))?["pdf"]["pages"].as_u64().ok_or("no pages")?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        let after = s.execute("sheetset", &json!({ "pdf": path }))?["pdf"]["pages"].as_u64().ok_or("no pages")?;
        // The window also closes the room: the Floor Areas share the schedule's sheet.
        assert_eq!(after, before + 1);
        Ok(())
    }

    #[test]
    fn the_plan_shows_each_mark_outside_in_its_annotation_block_not_its_view_block() -> R {
        let (s, ground, first) = two_levels()?;
        assert_eq!(mark_texts(&s, ground)?, [("D01".to_owned(), 1450.0, 4300.0), ("W01".to_owned(), 2500.0, -300.0)]);
        assert_eq!(mark_texts(&s, first)?, [("D02".to_owned(), 950.0, -300.0)]);
        let d = s.doc()?;
        let view = d.block(&view_block_name(ground)).ok_or("no block")?;
        assert!(!view.entities.iter().any(|e| matches!(&e.kind, EntityKind::Text(t) if t.value == "D01")), "the view block has no mark");
        let ann = d.block(&annotation_block_name(ground)).ok_or("no annotation")?;
        let h = ann.entities.iter().find_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.height) } else { None }).ok_or("no text")?;
        assert_eq!(h, crate::annotations::CUT_TEXT_MM);
        Ok(())
    }

    #[test]
    fn an_undecided_outside_takes_the_left_of_the_wall_run() -> R {
        let (mut s, plan) = project()?;
        s.execute("layer.new", &json!({ "name": "WALL-INT", "current": true }))?;
        for y in [0, 100] {
            s.execute("line", &json!({ "points": [[0, y], [1000, y]] }))?;
            s.execute("line", &json!({ "points": [[2000, y], [3000, y]] }))?;
        }
        opening(&mut s, "DOOR", (1000.0, 50.0), (2000.0, 50.0))?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, sides) = graph_and_sides(&p, plan);
        let b = graph.bridges.first().ok_or("no bridge")?;
        assert_eq!(sides.runs.get(b.a.0).and_then(outside_on_left), None);
        let left = run_left(&graph.runs[b.a.0], b.a.1);
        let marks = plan_marks(d);
        assert_eq!(marks.len(), 1);
        assert!(dot2(marks[0].out, left) > 0.999, "{marks:?} {left:?}");
        assert_eq!(marks[0].at, Point2 { x: 1500.0, y: 50.0 });
        Ok(())
    }

    #[test]
    fn the_command_writes_where_asked_in_one_undo_step_and_prompts_for_its_sheet() -> R {
        let (mut s, _ground, _first) = two_levels()?;
        let n = undo_len(&s)?;
        let r = s.execute("openingschedule", &json!({ "at": {"x": 50, "y": 100} }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert_eq!(r["message"], "Opening Schedule on \"A602\": 3 openings.");
        assert_eq!((r["rows"][1]["mark"].as_str(), r["rows"][1]["height"].is_null()), (Some("W01"), true));
        let (_, t) = schedule_on(s.doc()?, DEFAULT_LAYOUT).ok_or("no schedule")?;
        assert_eq!((t.insert.x, t.insert.y), (50.0, 100.0));
        let n = undo_len(&s)?;
        s.execute("openingschedule", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "nothing changed");
        s.start("osch")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("A602"));
        s.input(Input::Text("Sched".into()))?;
        assert!(s.doc()?.layout("Sched").is_some());
        Ok(())
    }

    /// Elevation `name` on `plan`, cut from `from` to `to` (it looks to the left of that direction).
    pub(crate) fn elevation(s: &mut Session, plan: Id, name: &str, from: (f64, f64), to: (f64, f64)) -> T<Id> {
        let r = s.execute(
            "newelevationline",
            &json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": from.0, "y": from.1}, "cutTo": {"x": to.0, "y": to.1} }),
        )?;
        id(&r)
    }

    /// A room with window W01 at x 2000..3000 in its south wall, the plan edited.
    pub(crate) fn window_south() -> T<(Session, Id)> {
        let (mut s, plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), None)?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        Ok((s, plan))
    }

    #[test]
    fn an_elevation_marks_the_window_facing_it_at_1200_or_at_its_section_read_centre() -> R {
        let (mut s, plan) = window_south()?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert_eq!(elevation_marks(s.doc()?).iter().map(|m| (m.view, m.mark.as_str())).collect::<Vec<_>>(), [(south, "W01")]);
        assert_eq!(mark_texts(&s, south)?, [("W01".to_owned(), 3000.0, UNREAD_MARK_Z_MM)], "in the elevation's annotation block");
        assert!(crate::annotations::settled(s.doc()?)?, "a second pass changes nothing");
        let sec = section_through(&mut s, plan, &[(900.0, 2100.0)], 3000.0)?;
        assert_eq!(mark_texts(&s, south)?, [("W01".to_owned(), 3000.0, 1500.0)]);
        assert!(mark_texts(&s, sec)?.is_empty(), "a section gets no marks");
        assert!(crate::annotations::settled(s.doc()?)?);
        Ok(())
    }

    #[test]
    fn an_elevation_from_inside_one_off_the_window_and_one_square_to_its_wall_mark_nothing() -> R {
        let (mut s, plan) = window_south()?;
        elevation(&mut s, plan, "Inside", (5000.0, 2000.0), (0.0, 2000.0))?;
        elevation(&mut s, plan, "Short", (3500.0, -1000.0), (5500.0, -1000.0))?;
        elevation(&mut s, plan, "West", (-1000.0, 5000.0), (-1000.0, -1000.0))?;
        assert_eq!(elevation_marks(s.doc()?), []);
        Ok(())
    }

    #[test]
    fn a_window_behind_a_nearer_one_within_300_in_u_is_not_marked() -> R {
        let (mut s, plan) = window_south()?;
        walls_at(&mut s, 6000.0, (2100.0, 3100.0), None)?;
        opening(&mut s, "WINDOW", (2100.0, 6100.0), (3100.0, 6100.0))?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        let marks = elevation_marks(s.doc()?);
        assert_eq!(opening_rows(s.doc()?).len(), 2);
        assert_eq!(
            marks,
            [ElevationMark { view: south, mark: "W01".to_owned(), at: Point2 { x: 3000.0, y: UNREAD_MARK_Z_MM }, u: 3000.0, floor: 0.0, row: 0 }]
        );
        Ok(())
    }

    /// The room of `s`'s edited `plan` schedules D01 and W01, and of the two only W01, in its south
    /// wall, is marked on an elevation.
    fn only_the_window_faces_out(s: &mut Session, plan: Id) -> R {
        // The door's undecided outside is one of the two, so one of these elevations faces it.
        let south = elevation(s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        elevation(s, plan, "North", (5500.0, 5000.0), (-500.0, 5000.0))?;
        assert_eq!(rows(s)?.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), ["D01", "W01"], "both are scheduled");
        assert_eq!(mark_texts(s, plan)?.len(), 2, "both are marked on the plan");
        assert_eq!(elevation_marks(s.doc()?).iter().map(|m| (m.view, m.mark.as_str())).collect::<Vec<_>>(), [(south, "W01")]);
        Ok(())
    }

    #[test]
    fn a_partitions_door_is_marked_on_no_elevation() -> R {
        let (mut s, plan) = project()?;
        layer(&mut s, "WALL")?;
        for vertices in [
            json!([[2000, 0], [0, 0], [0, 4000], [5000, 4000], [5000, 0], [3000, 0]]),
            json!([[2000, 200], [200, 200], [200, 2000], [1000, 2000]]),
            json!([[1900, 2000], [4800, 2000], [4800, 200], [3000, 200]]),
            json!([[1000, 2100], [200, 2100], [200, 3800], [4800, 3800], [4800, 2100], [1900, 2100]]),
        ] {
            s.execute("pline", &json!({ "vertices": vertices }))?;
        }
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        opening(&mut s, "DOOR", (1000.0, 2050.0), (1900.0, 2050.0))?;
        only_the_window_faces_out(&mut s, plan)
    }

    #[test]
    fn a_door_in_a_partition_between_unbroken_wall_faces_is_marked_on_no_elevation() -> R {
        let (mut s, plan) = window_south()?;
        layer(&mut s, "WALL-INT")?;
        for (x0, x1) in [(200.0, 1000.0), (1900.0, 4800.0)] {
            for y in [2000.0, 2100.0] {
                s.execute("line", &json!({ "points": [[x0, y], [x1, y]] }))?;
            }
        }
        opening(&mut s, "DOOR", (1000.0, 2050.0), (1900.0, 2050.0))?;
        only_the_window_faces_out(&mut s, plan)
    }

    /// `window_south`, cut at 1200 as a new plan is (LAMB T849), with WALL-EXT caps closing both jambs, and a South elevation
    /// (u = x + 500) with a WALL-EXT line at each `(plan x, sill, head)`. The plan edited.
    pub(crate) fn jambs_in_elevation(jambs: &[(f64, f64, f64)]) -> T<(Session, Id, Id)> {
        let (mut s, plan) = window_south()?;
        layer(&mut s, "WALL-EXT")?;
        for x in [2000.0, 3000.0] {
            s.execute("line", &json!({ "points": [[x, 0.0], [x, 200.0]] }))?;
        }
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": south.0 }))?;
        layer(&mut s, "WALL-EXT")?;
        for &(x, sill, head) in jambs {
            let ends = {
                let p = DrawingProject::new(s.doc()?)?;
                let v = p.view(south).ok_or("no elevation")?;
                [sill, head].map(|z| vertical_uz_to_local(&v, Uz { u: x + 500.0, z })).map(|q| [q.x, q.y])
            };
            s.execute("line", &json!({ "points": ends }))?;
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan, south))
    }

    /// W01's Height and Sill cells.
    fn height_and_sill(s: &Session) -> T<(String, String)> {
        let r = rows(s)?;
        let [w] = r.as_slice() else { return Err(format!("{r:?}").into()) };
        Ok((w[4].clone(), w[5].clone()))
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_owned(), b.to_owned())
    }

    #[test]
    fn a_window_no_section_cuts_reads_its_jambs_in_the_elevation() -> R {
        let (s, _, south) = jambs_in_elevation(&[(2000.0, 900.0, 2100.0), (3000.0, 900.0, 2100.0)])?;
        assert_eq!(height_and_sill(&s)?, pair("1200", "900"));
        assert_eq!(mark_texts(&s, south)?, [("W01".to_owned(), 3000.0, 1500.0)]);
        assert!(crate::annotations::settled(s.doc()?)?);
        Ok(())
    }

    #[test]
    fn one_linked_jamb_is_enough_and_two_that_disagree_read_nothing() -> R {
        let (s, ..) = jambs_in_elevation(&[(3000.0, 900.0, 2100.0)])?;
        assert_eq!(height_and_sill(&s)?, pair("1200", "900"));
        let (s, _, south) = jambs_in_elevation(&[(2000.0, 900.0, 2100.0), (3000.0, 1000.0, 2100.0)])?;
        assert_eq!(height_and_sill(&s)?, pair(NONE, NONE));
        let p = DrawingProject::new(s.doc()?)?;
        let found = openings(&p);
        assert_eq!(unread(&p, &found, &rows_of(&p, &found)), [None], "linked to sides that disagree: no reason is given");
        assert_eq!(mark_texts(&s, south)?, [("W01".to_owned(), 3000.0, UNREAD_MARK_Z_MM)]);
        Ok(())
    }

    /// Draws a level line at the plan's cut height in elevation `south`, 200 either side of the jamb at
    /// plan `x`, which links to its cap. The plan edited.
    fn link_flat(s: &mut Session, plan: Id, south: Id, x: f64) -> R {
        s.execute("editview", &json!({ "viewId": south.0 }))?;
        layer(s, "WALL-EXT")?;
        let ends = {
            let p = DrawingProject::new(s.doc()?)?;
            let v = p.view(south).ok_or("no elevation")?;
            [x + 300.0, x + 700.0].map(|u| vertical_uz_to_local(&v, Uz { u, z: 1200.0 })).map(|q| [q.x, q.y])
        };
        let links = read_document(s.doc()?)?.links.len();
        s.execute("line", &json!({ "points": ends }))?;
        assert_eq!(read_document(s.doc()?)?.links.len(), links + 1);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    #[test]
    fn a_jamb_linked_to_a_level_line_reads_nothing_and_setcheck_lists_it() -> R {
        let (mut s, plan, south) = jambs_in_elevation(&[])?;
        link_flat(&mut s, plan, south, 2000.0)?;
        assert_eq!(height_and_sill(&s)?, pair(NONE, NONE));
        assert_eq!(mark_texts(&s, south)?, [("W01".to_owned(), 3000.0, UNREAD_MARK_Z_MM)]);
        s.execute("sheetset", &json!({}))?;
        assert_eq!(body(&s)?.iter().map(|r| (r[4].clone(), r[5].clone())).collect::<Vec<_>>(), [pair(NONE, NONE)]);
        let r = s.execute("openingschedule", &json!({}))?;
        assert_eq!((&r["rows"][0]["height"], &r["rows"][0]["sill"]), (&Value::Null, &Value::Null));
        let r = s.execute("setcheck", &json!({}))?;
        let listed = r["findings"].as_array().ok_or("no findings")?.iter().filter(|f| f["kind"] == "openingSize").count();
        assert_eq!(listed, 1);
        Ok(())
    }

    #[test]
    fn a_level_line_on_one_jamb_does_not_disagree_with_the_other_jambs_height() -> R {
        let (mut s, plan, south) = jambs_in_elevation(&[(3000.0, 0.0, 2100.0)])?;
        link_flat(&mut s, plan, south, 2000.0)?;
        assert_eq!(height_and_sill(&s)?, pair("2100", "0"));
        Ok(())
    }

    #[test]
    fn a_section_through_the_window_wins_over_its_elevation() -> R {
        let (mut s, plan, _) = jambs_in_elevation(&[(2000.0, 900.0, 2100.0), (3000.0, 900.0, 2100.0)])?;
        section_through(&mut s, plan, &[(800.0, 2300.0)], 3000.0)?;
        assert_eq!(height_and_sill(&s)?, pair("1500", "800"));
        Ok(())
    }

    /// Draws closed outlines `(plan x0, x1, sill, head)` on `name` in elevation `south` (u = x + 500),
    /// then edits the plan.
    pub(crate) fn outlines(s: &mut Session, plan: Id, south: Id, name: &str, boxes: &[(f64, f64, f64, f64)]) -> R {
        s.execute("editview", &json!({ "viewId": south.0 }))?;
        layer(s, name)?;
        for &(x0, x1, sill, head) in boxes {
            let ring = {
                let p = DrawingProject::new(s.doc()?)?;
                let v = p.view(south).ok_or("no elevation")?;
                [(x0, sill), (x1, sill), (x1, head), (x0, head)].map(|(x, z)| vertical_uz_to_local(&v, Uz { u: x + 500.0, z })).map(|q| [q.x, q.y])
            };
            s.execute("pline", &json!({ "vertices": ring, "closed": true }))?;
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    /// `door_south` with the door's leaf square to the wall at x 2000, DOOR lines `seen`, and a South
    /// elevation. The plan is cut at its floor.
    fn leaf_and_elevation() -> T<(Session, Id, Id)> {
        let (mut s, plan) = door_south()?;
        s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 0 }))?;
        s.execute("layerrole", &json!({ "layer": "DOOR", "role": "seen" }))?;
        opening(&mut s, "DOOR", (2000.0, 100.0), (2000.0, 1100.0))?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        Ok((s, plan, south))
    }

    #[test]
    fn a_door_linked_at_the_corner_of_its_outline_reads_the_outlines_height() -> R {
        let (mut s, plan, south) = leaf_and_elevation()?;
        outlines(&mut s, plan, south, "DOOR", &[(2000.0, 3000.0, 0.0, 2100.0)])?;
        assert!(!read_document(s.doc()?)?.links.is_empty(), "the leaf links to the outline");
        assert_eq!(height_and_sill(&s)?, pair("2100", "0"));
        assert_eq!(mark_texts(&s, south)?, [("D01".to_owned(), 3000.0, 1050.0)]);
        Ok(())
    }

    #[test]
    fn a_door_linked_to_a_level_line_or_between_two_uprights_reads_nothing() -> R {
        let (mut s, plan, south) = leaf_and_elevation()?;
        s.execute("editview", &json!({ "viewId": south.0 }))?;
        layer(&mut s, "DOOR")?;
        let local = |s: &Session, pts: &[(f64, f64)]| -> T<Vec<[f64; 2]>> {
            let p = DrawingProject::new(s.doc()?)?;
            let v = p.view(south).ok_or("no elevation")?;
            Ok(pts.iter().map(|&(u, z)| vertical_uz_to_local(&v, Uz { u, z })).map(|q| [q.x, q.y]).collect())
        };
        let level = local(&s, &[(2500.0, 0.0), (3500.0, 0.0)])?;
        s.execute("line", &json!({ "points": level }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert!(!read_document(s.doc()?)?.links.is_empty());
        assert_eq!(height_and_sill(&s)?, pair(NONE, NONE));

        // An upright going up and one going down from the link's point.
        let (mut s, plan, south) = leaf_and_elevation()?;
        s.execute("editview", &json!({ "viewId": south.0 }))?;
        layer(&mut s, "DOOR")?;
        let both = local(&s, &[(3500.0, 0.0), (2500.0, 0.0), (2500.0, 2100.0), (2500.0, 0.0), (2500.0, -300.0)])?;
        s.execute("pline", &json!({ "vertices": both }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert!(!read_document(s.doc()?)?.links.is_empty());
        assert_eq!(height_and_sill(&s)?, pair(NONE, NONE));
        Ok(())
    }

    #[test]
    fn a_ceiling_plan_made_erased_or_unplaced_renumbers_no_opening() -> R {
        let (mut s, ground, _first) = two_levels()?;
        let before = rows(&s)?;
        assert_eq!(before.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["D01", "W01", "D02"]);

        let erased = crate::bom::tests::traced_ceiling(&mut s, ground, true)?;
        assert_eq!(rows(&s)?, before, "made");
        s.execute("editview", &json!({ "viewId": erased.0 }))?;
        erase_view(&mut s, erased, false)?;
        assert_eq!(rows(&s)?, before, "erased");

        let ceiling = crate::bom::tests::traced_ceiling(&mut s, ground, true)?;
        assert!(openings_in(&DrawingProject::new(s.doc()?)?, ceiling).is_empty());
        s.execute("unplaceview", &json!({ "viewId": ceiling.0 }))?;
        assert_eq!(rows(&s)?, before, "unplaced");

        // Placed again it is an ordinary plan, whose door and window count.
        let level = read_document(s.doc()?)?.levels.iter().find(|l| l.name == "Level 1").ok_or("no level")?.id;
        let t = json!({ "originX": 0, "originY": 0, "rotation": 0 });
        s.execute("placeview", &json!({ "viewId": ceiling.0, "kind": "plan", "levelId": level.0, "cutElevation": 1200, "transform": t }))?;
        assert_eq!(rows(&s)?.len(), 5);
        Ok(())
    }
}
