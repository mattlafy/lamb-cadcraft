//! BOMTABLE (LAMB T601): a framing bill of materials counted from what the assembly plans lay,
//! per floor level, written as a `Table` on a sheet layout.
//!
//! Computed on demand, never stored: for every placed plan and every section or elevation view,
//! [`assembly_lines`], [`corner_assembly`], [`opening_assembly`] and [`end_assembly`] (a call that errs adds nothing
//! for that view). Each repeat copy of a run (`lines[bands..]` chunked by `copies`) is one of the
//! item named by its first line's layer (`STUD`, `JOIST`); a placed corner detail is one
//! `"<detail> (corner)"`; a placed opening detail is `"<detail> (jamb)"`, two when it is laid at
//! both jambs (a plan), one for a single end (a section's head or sill); a placed termination at a
//! wall's free end is one `"<detail> (end)"` (LAMB T617).
//!
//! Members drawn inside a placed corner, opening or end count too (LAMB T638). A drawing's member
//! layers are those naming a repeat copy in any view, or a repeat's first member in any detail, so
//! a project whose only studs are in corners still counts. In a placement's `lines`, those on a
//! member layer are grouped per layer into connected components, ends joining within
//! `TOLERANCE.coincidence_mm`, and each component is as many of the item named by its layer as it has
//! closed outlines, added to the same row as the run copies (LAMB T843): studs side by side or
//! corner to corner each count, a shared side drawn once or twice, a cross drawn corner to corner in a
//! cut member splits nothing, and a component that closes nothing (a lone line) is one. A space studs
//! close in between them cannot be told from a stud and counts as one. A plan's
//! opening `lines` hold both jambs, so its components need no doubling. A detail's reference laid as
//! a drawn face (LAMB T809) is a face line, not lumber: it is no member, joins no two members and
//! gives no cut length (LAMB T816), but its band counts in the lengths below.
//!
//! Bands have a running length (LAMB T649), plans only: in a section a band's length is its height
//! or its run across the cut. For each laid run of a placed plan, each layer among its bands
//! (`lines[..bands]`) adds the length of its longest line in that run, as many times as the build-up of
//! the run's detail lists the layer ([`detail_layers`], which Wall Types prints; LAMB T844): a partition's
//! gypsum on both faces counts twice. A band is drawn as face lines, so summing those would double it.
//! Boards of one layer face to face count each (LAMB T847), a member with a line inside it once, and so
//! does every layer of a detail it cannot read. An arc line's length is its radius times its sweep. A placed corner, jamb or end adds
//! its part too (LAMB T843), since runs stop where it starts: for each layer the drawing's plan runs
//! lay as a band, and each wall it stands at (a corner's arms, each jamb, an end), its longest line
//! running along that wall. Lines across the wall add nothing, and where two of them cover the same
//! part of a wall (the jambs either side of a narrow pier) it counts once. That part takes the factor of
//! the wall's own detail, so a wall does not change its factor at a corner. A layer that has both members and a
//! band gets its count and its length on one row.
//!
//! A band is a sheet good, so it also has an area per level (LAMB T708): each run's band length
//! times the plan's storey height, the floor elevation of the next level above (by elevation, not
//! order) minus its own. A level with no level above it takes its height from the wall itself
//! (LAMB T712): the longest stud length a section or elevation measured on that level (below), never
//! a joist's or a rafter's. With no whole wall drawn there the area is left blank: the table never
//! guesses a roof height. Openings are not deducted; the opening schedule gives their sizes.
//!
//! A floor's own sheets have an area too (LAMB T814), from sections, since no plan lays them. A floor
//! run is a straight horizontal run of a placed section whose first face is on a layer starting
//! `FLOOR` or `SLAB`, with a laid edge detail. Its floor is the level whose floor elevation lies
//! within the run's thickness, and each of its band layers that is no member layer is one row
//! `"<layer> (floor)"` holding that level's gross floor area ([`crate::floorareas`]) as many times as the
//! build-up lists the layer (LAMB T847), on the BOM
//! level the run's joists count on. A floor and layer count once, in the first section that has them,
//! however many bays or sections do, so different floors on one BOM level add up (LAMB T835): one standing
//! on its level and the next one hanging below its own. With no such level, two of them, or no closed walls on it,
//! there is no row: nothing is taken from nearness. Floor areas are gross: stairs, shafts and other
//! openings are not deducted, nor is a build-up that stops short, and the command's message says so.
//!
//! A roof's sheets have an area as well (LAMB T866), from its outline in plan and the slope the sections
//! draw. A roof run is a straight run, level or sloping, of a placed section that Wall Types letters `R`,
//! with a laid edge detail. A roof outline is a closed polyline of a placed plan on a layer starting `ROOF`,
//! the same one on several plans being one. It belongs to the runs that together fill, along the cut line,
//! a stretch over which that line crosses it, each end within the widest run's width. Its area is the
//! outline's over the cosine of the slope, on one row `"<layer> (roof)"` per band layer that is no member
//! layer, as many times as the build-up lists it, on the level the run's rafters count on, in the first
//! section that has the outline and the layer. That is right for a gable, a shed and a hip whose planes
//! share a slope. A section along a ridge or an eave draws a sloping roof level, so a level run is left out
//! of the comparison when a section more than 45° from its own draws the same outline sloping. There is no
//! row, and the command's message says why, when no outline fits, several that differ do, or the runs over
//! it differ in slope or in detail. Overhangs count, as the outline has them; chimneys and skylights are
//! not deducted.
//!
//! A plan's level is its placement's level; a floating plan is skipped, and so is a ceiling plan, whose
//! walls the floor plan has (LAMB T872). In a vertical view a run
//! belongs to the level with the greatest floor elevation at or below its centreline's mid-point
//! height (view-local y is absolute z), a corner or opening to the one below the mid-point of its
//! placed lines; none → level `—`. Rows are keyed (level, item, view), so two sections through
//! one floor show as two rows, each naming its view — nothing is silently counted twice. Sorted
//! by level order, then item, then view document order.
//!
//! Each level ends with a total per item (LAMB T718, [`level_totals`]), the number to order from:
//! counted from the item's plan rows on that level when there are any, else from its one section or
//! elevation row with the greatest count, since two sections through one floor cut the same
//! members and summing them would double count. Its `Each` is that of the rows it counts, never another
//! section's (LAMB T835). Floor and roof rows, which have no count and hold each floor or roof once, add up.
//! The table writes a `"<level> total"` row (View blank) after the level's rows only for an item
//! with two or more rows there; a single row is its own total.
//!
//! Members have a cut length, `Each`, from the band lines sections and elevations lay (LAMB T711, T835), always the
//! longest: the stock length that covers the tallest piece. What no section shows is left blank, never
//! guessed from a storey height. Plans, details and placed corners, jambs and ends add no cut length.
//!
//! - A stud's is per level, on every row of its layer there, plan rows included. Only upright runs
//!   give it. Runs joined end to end by opening bridges are one wall, measured on the level from the
//!   lowest to the highest end of its lines on the layer. A wall with an opening drawn against its
//!   lowest or highest end (a door with only the piece above it, a window up to the plate), or whose
//!   lowest or highest piece does not lay the layer, is not whole and gives none.
//! - A member laid as repeat copies in a section (a joist, a rafter) is seen end on there, so that
//!   section's lines never give its length, and `Each` belongs to the row: the longest line on the
//!   layer, on the same level, in the sections whose cut lines are more than 45° from this one's in
//!   plan. Upright runs do not count: they never show the side of a member another section cuts across.
//!
//! Once a counted layer has a stock size ([`crate::stocksize`], LAMB T806) the table has an `Order`
//! column before `View`: the sticks or sheets a level takes, on the row that is the level's number
//! to order from (its `total` row, or the single row), and after the last level a `Set total` row
//! per sized item sums them, a layer's floor and roof rows each apart from its others. With no sizes neither is there.
//!
//! `bomtable {layout?, at?}` (`bom`): the table (`Level | Item | Count | Each | Length | Area | View`, titled
//! `Framing BOM`, a zero count, cut length, length or area left blank, a cut length written `2.44 m`, a length `12.4 m`, an area `37.2 m²`) on layout `layout` (default `A601`, the BOM's sheet in the set
//! ([`crate::sheetset`]), created without viewports when absent) at
//! paper point `at` (default the top-left corner of the sheet's
//! [`crate::sheets::usable_area`]). A table on that
//! layout titled `Framing BOM` is replaced; one undo step. On `A601` a table too long for the sheet
//! continues in further parts and sheets ([`crate::longtable`], LAMB T799), part 1 staying where it
//! stands without `at`, a level's `total` rows never first in a part, and `layout` and `handle` are
//! part 1's; on any other layout it is one table. Without `layout`, a BOM already standing on another
//! schedule's sheet is updated there (LAMB T828). Nothing to count is refused, nothing
//! changed. Returns `{layout, handle, rows: [{level, item, count, eachMm, lengthMm, areaM2, view}],
//! totals: [{level, item, count, eachMm, lengthMm, areaM2, order}], message}`, `order` a total's
//! `{pieces, lengthMm?, widthMm?, heightMm?}` or null, the message's item count
//! summing the totals. It names each level with no order number for a sized layer, and with a floor
//! row it ends `Floor areas are gross: openings are not deducted.` (`Floor and roof areas` with a roof
//! row). Before that it says `The roof in Section A-A has no area: <reason>.` for each roof without one.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use cadcraft_doc::{Common, Drawing, EntityKind, Layout, Space, Table, TableCell};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::Vec3;
use cadcraft_render::Sheet;
use lamb_core::derivation::assembly::{AssemblyLine, arc_end, arm_tangent};
use lamb_core::derivation::projection::{VerticalBasis, plan_local_to_global_xy, project_to_u, vertical_basis, vertical_local_to_uz};
use lamb_core::derivation::read::{ProjectRead, ViewRef, view_ref};
use lamb_core::derivation::wall_junctions::{RunEnd, WallGraph};
use lamb_core::derivation::walls::{RunCurve, WallRun};
use lamb_core::geometry::Point2;
use lamb_core::geometry::intersect::intersect_segments;
use lamb_core::geometry::polyline::{
    PolySegment, Polyline2, ResolvedSegment, arc_from_bulge, closest_point_on_segment, resolved_segments, sweep_angle,
};
use lamb_core::geometry::tolerance::{TOLERANCE, rad_to_deg};
use lamb_core::geometry::triangulate::polygon_area_signed;
use lamb_core::model::{AnyView, Id, Level, Placement, VerticalIntent};
use serde_json::{Value, json};

use crate::assembly::{RunAssembly, assembly_lines, corner_assembly, detail_layers, end_assembly, opening_assembly};
use crate::commands::{bad, name_input, other, point_param};
use crate::detailtags::{graph_and_sides, starts_with_ci, wall_params};
use crate::floorareas::{FloorArea, floor_areas};
use crate::layerhatch::flattened;
use crate::longtable::{self, SheetChange};
use crate::project::DrawingProject;
use crate::repeats::detail_repeats;
use crate::schedule::titled_on;
use crate::schema::{StockSizeRecord, read_document, view_block_name};
use crate::sheets::{sheet_page, usable_area};
use crate::stocksize;
use crate::walltypes::section_letter;

pub const BOM_TITLE: &str = "Framing BOM";
pub(crate) const DEFAULT_LAYOUT: &str = "A601";
const NO_LEVEL: &str = "—";
const SET_TOTAL: &str = "Set total";
const GROSS_FLOORS: &str = "Floor areas are gross: openings are not deducted.";
const GROSS_ROOFS: &str = "Floor and roof areas are gross: openings are not deducted.";
/// Why a roof has no area.
const NO_OUTLINE: &str = "no closed outline on a ROOF layer in plan fits what the section draws";
const OUTLINES_DIFFER: &str = "more than one outline in plan fits it, and they differ";
const SLOPES_DIFFER: &str = "its slopes differ";
const DETAILS_DIFFER: &str = "it is laid from different details";
const TEXT_HEIGHT: f64 = 2.5;
const ROW_HEIGHT: f64 = 7.0;
const HEADER: [&str; 7] = ["Level", "Item", "Count", "Each", "Length", "Area", "View"];
/// 155 mm in all, so that two parts stand beside each other on an A3 sheet. A total of `Level 12`, a
/// count of 9999, a cut length of `9.99 m`, a length of `999.9 m` and an area of `999.9 m²` each keep
/// to one line in the stroke font (LAMB T854).
const COL_WIDTHS: [f64; 7] = [29.0, 36.5, 12.5, 15.0, 17.5, 19.5, 25.0];
/// The `Order` column's place, just before `View`, and its width.
const ORDER_COL: usize = 6;
const ORDER_WIDTH: f64 = 42.0;

/// One BOM row: `count` of `item`, `each_mm` the cut length of one piece, `length_mm` of it as a
/// continuous band and `area_m2` of that band over the level's storey height (each 0 when there is
/// none) on `level`, as laid in `view`.
#[derive(Clone, Debug, PartialEq)]
pub struct BomRow {
    pub level: String,
    pub item: String,
    pub count: usize,
    pub each_mm: f64,
    pub length_mm: f64,
    pub area_m2: f64,
    pub view: String,
    /// Whether `view` is a plan (a total row: whether it was counted from plans).
    pub plan: bool,
}

/// The level whose floor is the highest at or below `z`.
fn level_at(levels: &[Level], z: f64) -> Option<&Level> {
    levels
        .iter()
        .filter(|l| l.floor_elevation.value <= z + TOLERANCE.coincidence_mm)
        .max_by(|a, b| a.floor_elevation.value.total_cmp(&b.floor_elevation.value))
}

/// How far the line `from`–`to` of `view`, a vertical one, is off horizontal, in degrees (0 to 90).
fn tilt_deg(view: &ViewRef<'_>, from: Point2, to: Point2) -> f64 {
    let (a, b) = (vertical_local_to_uz(view, from), vertical_local_to_uz(view, to));
    rad_to_deg((b.z - a.z).abs().atan2((b.u - a.u).abs()))
}

/// The height of the centreline of a straight run that is horizontal in `view`, a vertical one.
fn flat_height(view: &ViewRef<'_>, c: &RunCurve) -> Option<f64> {
    let RunCurve::Line { from, to } = *c else { return None };
    let (a, b) = (vertical_local_to_uz(view, from), vertical_local_to_uz(view, to));
    (tilt_deg(view, from, to) <= TOLERANCE.angle_deg).then_some((a.z + b.z) / 2.0)
}

/// The low and the high end of the centreline of a straight run that is upright in `view`, a
/// vertical one.
fn upright_ends(view: &ViewRef<'_>, c: &RunCurve) -> Option<(Point2, Point2)> {
    let RunCurve::Line { from, to } = *c else { return None };
    let z = |p| vertical_local_to_uz(view, p).z;
    (tilt_deg(view, from, to) >= 90.0 - TOLERANCE.angle_deg).then(|| if z(from) <= z(to) { (from, to) } else { (to, from) })
}

/// Whether one of `openings` is drawn against the end `end` of a straight wall `width` thick running
/// to `other`: within the distance at which one bridges a gap (`lamb_core`'s `opening_bridges`).
fn opening_against(openings: &[ResolvedSegment], end: Point2, other: Point2, width: f64) -> bool {
    let (dx, dy) = (other.x - end.x, other.y - end.y);
    let half = width / 2.0 / dx.hypot(dy).max(f64::MIN_POSITIVE);
    let side = |k: f64| Point2 { x: end.x - dy * half * k, y: end.y + dx * half * k };
    let cap = ResolvedSegment { index: 0, from: side(-1.0), to: side(1.0), bulge: 0.0 };
    let near = |s: &ResolvedSegment, p: Point2| closest_point_on_segment(s, p).distance <= TOLERANCE.grouping_mm;
    openings
        .iter()
        .any(|s| !intersect_segments(&cap, s, 1e-9).is_empty() || near(s, cap.from) || near(s, cap.to) || near(&cap, s.from) || near(&cap, s.to))
}

/// The one of `areas` whose level's floor lies within a floor build-up `width` thick centred on
/// height `z`; none when several do.
fn floor_within<'a>(levels: &[Level], areas: &'a [FloorArea], z: f64, width: f64) -> Option<&'a FloorArea> {
    let reach = width / 2.0 + TOLERANCE.coincidence_mm;
    let mut on = areas.iter().filter(|a| levels.iter().any(|l| l.id == a.level_id && (l.floor_elevation.value - z).abs() <= reach));
    let first = on.next()?;
    on.next().is_none().then_some(first)
}

/// The height from `level`'s floor to the next floor above it by elevation; none for the top level.
fn storey_height(levels: &[Level], level: &Level) -> Option<f64> {
    let floor = level.floor_elevation.value;
    levels.iter().map(|l| l.floor_elevation.value).filter(|&z| z > floor + TOLERANCE.coincidence_mm).min_by(f64::total_cmp).map(|z| z - floor)
}

fn curve_mid(c: &RunCurve) -> Point2 {
    match *c {
        RunCurve::Line { from, to } => Point2 { x: (from.x + to.x) / 2.0, y: (from.y + to.y) / 2.0 },
        RunCurve::Arc { center, radius, start_angle, sweep } => {
            let a = start_angle + sweep / 2.0;
            Point2 { x: center.x + radius * a.cos(), y: center.y + radius * a.sin() }
        }
    }
}

/// The centre of `lines`' bounding box (view-local).
fn lines_mid(lines: &[AssemblyLine]) -> Point2 {
    let ys = lines.iter().flat_map(|l| [l.from.y, l.to.y]);
    let (lo, hi) = (ys.clone().fold(f64::INFINITY, f64::min), ys.fold(f64::NEG_INFINITY, f64::max));
    let xs = lines.iter().flat_map(|l| [l.from.x, l.to.x]);
    let (xl, xh) = (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max));
    Point2 { x: (xl + xh) / 2.0, y: (lo + hi) / 2.0 }
}

/// The layer each repeat copy of `r` is counted under: its first line's.
fn copy_layers(r: &RunAssembly) -> impl Iterator<Item = &str> {
    let mut at = r.bands;
    r.copies.iter().filter_map(move |&n| {
        let first = r.lines.get(at..at + n).and_then(|c| c.first());
        at += n;
        first.map(|l| l.layer.as_str())
    })
}

/// The length of a laid line: a straight one's distance, an arc's radius times its sweep.
fn line_length(l: &AssemblyLine) -> f64 {
    let Some(arc) = l.arc else { return (l.to.x - l.from.x).hypot(l.to.y - l.from.y) };
    let angle = |p: Point2| (p.y - arc.center.y).atan2(p.x - arc.center.x);
    arc.radius * sweep_angle(angle(l.from), angle(l.to), arc.ccw).abs()
}

/// Each band layer of `r` with its longest line in the run and that line's length.
fn band_lines(r: &RunAssembly) -> HashMap<&str, (f64, &AssemblyLine)> {
    let mut longest: HashMap<&str, (f64, &AssemblyLine)> = HashMap::new();
    for l in r.lines.get(..r.bands).unwrap_or_default() {
        let len = line_length(l);
        let each = longest.entry(l.layer.as_str()).or_insert((len, l));
        if len > each.0 {
            *each = (len, l);
        }
    }
    longest
}

/// Each band layer of `r` with the length of its longest line in the run.
fn band_lengths(r: &RunAssembly) -> HashMap<&str, f64> {
    band_lines(r).into_iter().map(|(layer, (len, _))| (layer, len)).collect()
}

/// The layers that hold framing members: those naming a repeat copy in `laid`, or a repeat's first
/// member in a detail of `views`.
fn member_layers(d: &Drawing, views: &[AnyView], laid: &[Option<Vec<RunAssembly>>]) -> HashSet<String> {
    let mut layers: HashSet<String> = laid.iter().flatten().flatten().flat_map(copy_layers).map(str::to_owned).collect();
    for v in views.iter().filter(|v| matches!(v, AnyView::Detail(_))) {
        let Some(block) = d.block(&view_block_name(v.id())) else { continue };
        for r in detail_repeats(d, v.id()).unwrap_or_default() {
            let first = r.members.first().and_then(|h| block.entities.iter().find(|e| e.handle == *h));
            layers.extend(first.map(|e| e.common.layer.clone()));
        }
    }
    layers
}

/// The layers `plans`' runs lay as bands: those a corner, jamb or end adds a length to.
fn band_layers(views: &[AnyView], laid: &[Option<Vec<RunAssembly>>]) -> HashSet<String> {
    let plans = views.iter().zip(laid).filter(|(v, _)| matches!(v, AnyView::Plan(_)));
    plans.filter_map(|(_, runs)| runs.as_ref()).flatten().flat_map(|r| band_lengths(r).into_keys().map(str::to_owned)).collect()
}

/// A wall end a placed detail stands at.
struct Arm {
    /// Index into the wall graph's runs.
    run: usize,
    node: Point2,
    /// The unit direction from `node` into the wall.
    dir: Point2,
}

/// The end `end` of run `run` as an [`Arm`], an arc run's direction being its tangent there.
fn arm_at(graph: &WallGraph, (run, end): (usize, RunEnd)) -> Option<Arm> {
    let wall = graph.runs.get(run)?;
    let (node, x, y) = match wall.centreline {
        RunCurve::Line { from, to } => {
            let (a, b) = if end == RunEnd::Start { (from, to) } else { (to, from) };
            (a, b.x - a.x, b.y - a.y)
        }
        RunCurve::Arc { center, radius, .. } => {
            let (_, a, toward) = arc_end(wall, end)?;
            (Point2 { x: center.x + radius * a.cos(), y: center.y + radius * a.sin() }, -a.sin() * toward, a.cos() * toward)
        }
    };
    let len = x.hypot(y);
    (len > 0.0).then(|| Arm { run, node, dir: Point2 { x: x / len, y: y / len } })
}

/// What the lines of one band layer cover of one wall.
#[derive(Default)]
struct Cover {
    /// On a straight wall, from where to where along it (mm from its start).
    spans: Vec<(f64, f64)>,
    /// On an arc wall, the lengths added up.
    curved: f64,
}

impl Cover {
    /// The length covered, a part covered twice counted once.
    fn length(mut self) -> f64 {
        self.spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut end = f64::NEG_INFINITY;
        let mut total = self.curved;
        for (a, b) in self.spans {
            total += (b - a.max(end)).max(0.0);
            end = end.max(b);
        }
        total
    }
}

/// How many times the build-up of `detail` lists each layer; none for a detail it cannot read.
fn layer_counts(d: &Drawing, detail: Id) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for l in detail_layers(d, detail).unwrap_or_default() {
        *counts.entry(l.layer).or_insert(0) += 1;
    }
    counts
}

/// The covers of a plan's walls: (run, layer).
type Covers = BTreeMap<(usize, String), Cover>;

/// Adds to `covers` the line `a`-`b`, `length` long, on `layer` along run `run`.
fn cover(covers: &mut Covers, graph: &WallGraph, run: usize, layer: &str, (a, b): (Point2, Point2), length: f64) {
    let Some(wall) = graph.runs.get(run) else { return };
    let each = covers.entry((run, layer.to_owned())).or_default();
    match wall.centreline {
        RunCurve::Line { from, to } => {
            let len = (to.x - from.x).hypot(to.y - from.y);
            let along = |p: Point2| ((p.x - from.x) * (to.x - from.x) + (p.y - from.y) * (to.y - from.y)) / len;
            if len > 0.0 {
                each.spans.push((along(a).min(along(b)), along(a).max(along(b))));
            }
        }
        RunCurve::Arc { .. } => each.curved += length,
    }
}

/// Adds to `covers` what one placed detail lays: per wall of `arms` and layer of `bands` its longest
/// line running along that wall. Where two walls run on in one line (a T's through walls), each has the
/// part on its own side, so a face drawn straight through counts once.
fn cover_placed(covers: &mut Covers, graph: &WallGraph, lines: &[AssemblyLine], arms: &[Arm], bands: &HashSet<String>) {
    let parallel = |u: Point2, v: Point2| (u.x * v.y - u.y * v.x).abs() <= TOLERANCE.angle_deg.to_radians().sin();
    for (i, arm) in arms.iter().enumerate() {
        let (node, dir) = (arm.node, arm.dir);
        let through = arms.iter().enumerate().any(|(k, other)| k != i && parallel(dir, other.dir));
        let mut longest: HashMap<&str, (f64, f64)> = HashMap::new();
        for l in lines.iter().filter(|l| l.arc.is_none() && bands.contains(&l.layer)) {
            let len = line_length(l);
            if len <= 0.0 || !parallel(dir, Point2 { x: (l.to.x - l.from.x) / len, y: (l.to.y - l.from.y) / len }) {
                continue;
            }
            let along = |p: Point2| (p.x - node.x) * dir.x + (p.y - node.y) * dir.y;
            let least = if through { 0.0 } else { f64::NEG_INFINITY };
            let (a, b) = (along(l.from).max(least), along(l.to).max(least));
            let (a, b) = (a.min(b), a.max(b));
            let each = longest.entry(l.layer.as_str()).or_insert((a, b));
            if b - a > each.1 - each.0 {
                *each = (a, b);
            }
        }
        let at = |t: f64| Point2 { x: node.x + dir.x * t, y: node.y + dir.y * t };
        for (layer, (a, b)) in longest.into_iter().filter(|(_, (a, b))| b > a) {
            cover(covers, graph, arm.run, layer, (at(a), at(b)), b - a);
        }
    }
}

/// One side of a drawn outline between two of its points, by their indices; an arc is never a straight side.
type Side = (usize, usize, bool);

/// How many closed outlines `lines`, joined by their ends, draw: the regions they enclose, once a line
/// from corner to corner of an outline (a cut member's cross) is left out. Lines crossing mid-line do not
/// join there, so outlines that only overlap stay apart.
fn outlines(lines: &[&AssemblyLine]) -> usize {
    let tol = TOLERANCE.coincidence_mm;
    let mut points: Vec<Point2> = Vec::new();
    let mut index = |p: Point2| {
        points.iter().position(|q| (p.x - q.x).hypot(p.y - q.y) <= tol).unwrap_or_else(|| {
            points.push(p);
            points.len() - 1
        })
    };
    let ends: Vec<Side> = lines.iter().map(|l| (index(l.from), index(l.to), l.arc.is_some())).collect();
    let at = |i: usize| points.get(i).copied().unwrap_or(Point2 { x: 0.0, y: 0.0 });
    // Every line cut where a point stands on it, so a side drawn twice, whole or in part, is one.
    let mut sides: Vec<Side> = Vec::new();
    for (a, b, arc) in ends {
        let (p, q) = (at(a), at(b));
        let len = (q.x - p.x).hypot(q.y - p.y);
        let mut on: Vec<(f64, usize)> = vec![(0.0, a), (len, b)];
        if !arc && len > 0.0 {
            let u = Point2 { x: (q.x - p.x) / len, y: (q.y - p.y) / len };
            on.extend(points.iter().enumerate().filter(|(i, _)| *i != a && *i != b).filter_map(|(i, c)| {
                let (x, y) = (c.x - p.x, c.y - p.y);
                let t = x * u.x + y * u.y;
                ((x * u.y - y * u.x).abs() <= tol && t > 0.0 && t < len).then_some((t, i))
            }));
            on.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        for w in on.windows(2) {
            if let [(_, i), (_, j)] = *w {
                let side = (i.min(j), i.max(j), arc);
                if i != j && !sides.contains(&side) {
                    sides.push(side);
                }
            }
        }
    }
    let angle = |i: usize, j: usize| rad_to_deg((at(j).y - at(i).y).atan2(at(j).x - at(i).x));
    // The angles from side `i`-`j` to the next side at `i` on its either hand.
    let beside = |sides: &[Side], i: usize, j: usize| -> Vec<f64> {
        let others = sides.iter().filter_map(|&(a, b, _)| if a == i { Some(b) } else { (b == i).then_some(a) }).filter(|&o| o != j);
        others.map(|o| (angle(i, o) - angle(i, j)).rem_euclid(360.0)).collect()
    };
    // Longest first: a rectangle's diagonal is longer than its sides, which other diagonals may flank.
    let length = |s: &Side| (at(s.0).x - at(s.1).x).hypot(at(s.0).y - at(s.1).y);
    sides.sort_by(|a, b| length(b).total_cmp(&length(a)));
    let square = |turns: &[f64]| turns.iter().any(|l| *l < 90.0 && turns.iter().any(|r| (l + 360.0 - r - 90.0).abs() <= 1.0));
    let convex = |turns: &[f64]| {
        let (left, right) = (turns.iter().copied().fold(f64::INFINITY, f64::min), turns.iter().copied().fold(0.0, f64::max));
        left + 360.0 - right < 180.0 - 1.0
    };
    // A rectangle's crosses go first: they would hide what stands beside a slanted outline's.
    for corner in [&square as &dyn Fn(&[f64]) -> bool, &convex] {
        let mut k = 0;
        while let Some(&(i, j, arc)) = sides.get(k) {
            if !arc && corner(&beside(&sides, i, j)) && corner(&beside(&sides, j, i)) {
                sides.remove(k);
            } else {
                k += 1;
            }
        }
    }
    // Each side between points already joined closes one region.
    let mut group: Vec<usize> = (0..points.len()).collect();
    let mut closed = 0;
    for (i, j, _) in sides {
        let (Some(&a), Some(&b)) = (group.get(i), group.get(j)) else { continue };
        if a == b {
            closed += 1;
        } else {
            group.iter_mut().filter(|g| **g == b).for_each(|g| *g = a);
        }
    }
    closed
}

/// How many members `lines` hold on each of the `members` layers: per group of lines joined by their
/// ends its closed [`outlines`], or one when it closes none.
fn member_counts<'a>(lines: &'a [AssemblyLine], members: &HashSet<String>) -> HashMap<&'a str, usize> {
    let near = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) <= TOLERANCE.coincidence_mm;
    let touches = |a: &AssemblyLine, b: &AssemblyLine| a.layer == b.layer && [a.from, a.to].into_iter().any(|p| near(p, b.from) || near(p, b.to));
    let mut counts = HashMap::new();
    let mut rest: Vec<&AssemblyLine> = lines.iter().filter(|l| members.contains(&l.layer)).collect();
    while let Some(seed) = rest.pop() {
        let mut group = Vec::new();
        let mut open = vec![seed];
        while let Some(l) = open.pop() {
            let (touching, others): (Vec<_>, Vec<_>) = std::mem::take(&mut rest).into_iter().partition(|o| touches(l, o));
            open.extend(touching);
            rest = others;
            group.push(l);
        }
        *counts.entry(seed.layer.as_str()).or_insert(0) += outlines(&group).max(1);
    }
    counts
}

/// The longest member line per (level name, layer): a piece's cut length.
type Cuts = HashMap<(String, String), f64>;

/// The lines of `r`'s bands that can be a framing member's side: no repeat copies, no drawn face.
fn band_members(r: &RunAssembly) -> &[AssemblyLine] {
    r.lines.get(usize::from(r.face_band)..r.bands).unwrap_or_default()
}

fn level_name(level: Option<&Level>) -> String {
    level.map_or_else(|| NO_LEVEL.to_owned(), |l| l.name.clone())
}

/// Folds the lines of `lines` on a `members` layer into `cut` under `level`, keeping the longest.
fn add_cuts(cut: &mut Cuts, level: Option<&Level>, lines: &[AssemblyLine], members: &HashSet<String>) {
    for l in lines.iter().filter(|l| members.contains(&l.layer)) {
        let each = cut.entry((level_name(level), l.layer.clone())).or_insert(0.0);
        *each = each.max(line_length(l));
    }
}

/// Folds into `cut` the stud lengths of the walls standing in one vertical `view`: per level and
/// `members` layer the longest over its whole walls (module doc). `runs` are what the view lays along
/// `graph`'s runs, `openings` its drawn windows and doors, `level_of` the level at a point.
fn add_studs<'l>(
    cut: &mut Cuts,
    view: &ViewRef<'_>,
    (graph, runs): (&WallGraph, &[RunAssembly]),
    openings: &[ResolvedSegment],
    level_of: impl Fn(Point2) -> Option<&'l Level>,
    members: &HashSet<String>,
) {
    let z = |p: Point2| vertical_local_to_uz(view, p).z;
    // Runs joined by bridges share a wall number.
    let mut wall: Vec<usize> = (0..graph.runs.len()).collect();
    for b in &graph.bridges {
        let (Some(&to), Some(&from)) = (wall.get(b.a.0), wall.get(b.b.0)) else { continue };
        wall.iter_mut().filter(|w| **w == from).for_each(|w| *w = to);
    }
    // (wall, level name) → its pieces there: low end, high end, run.
    let mut pieces: BTreeMap<(usize, String), Vec<(Point2, Point2, usize)>> = BTreeMap::new();
    for (i, (run, &wall)) in graph.runs.iter().zip(&wall).enumerate() {
        if let Some((low, high)) = upright_ends(view, &run.centreline) {
            pieces.entry((wall, level_name(level_of(curve_mid(&run.centreline))))).or_default().push((low, high, i));
        }
    }
    let width = |run: usize| graph.runs.get(run).map_or(0.0, |r| r.width);
    for ((_, level), pieces) in pieces {
        let bottom = pieces.iter().min_by(|a, b| z(a.0).total_cmp(&z(b.0)));
        let top = pieces.iter().max_by(|a, b| z(a.1).total_cmp(&z(b.1)));
        let (Some(bottom), Some(top)) = (bottom, top) else { continue };
        if opening_against(openings, bottom.0, bottom.1, width(bottom.2)) || opening_against(openings, top.1, top.0, width(top.2)) {
            continue;
        }
        for layer in members {
            let on = |run: usize| runs.iter().filter(move |r| r.run == run).flat_map(band_members).filter(move |l| l.layer == *layer);
            if on(bottom.2).next().is_none() || on(top.2).next().is_none() {
                continue;
            }
            let length = if pieces.len() == 1 {
                on(bottom.2).map(line_length).fold(0.0, f64::max)
            } else {
                let zs = || pieces.iter().flat_map(|p| on(p.2)).flat_map(|l| [z(l.from), z(l.to)]);
                zs().fold(f64::NEG_INFINITY, f64::max) - zs().fold(f64::INFINITY, f64::min)
            };
            let each = cut.entry((level.clone(), layer.clone())).or_insert(0.0);
            *each = each.max(length);
        }
    }
}

/// Whether two cut lines along `a` and `b` are more than 45° apart in plan.
fn crosses(a: Point2, b: Point2) -> bool {
    (a.x * b.y - a.y * b.x).abs() > (a.x * b.x + a.y * b.y).abs()
}

/// `rows` with each row's cut length from `cut` (0 when its level and item have none).
fn with_cuts(rows: Vec<BomRow>, cut: &Cuts) -> Vec<BomRow> {
    rows.into_iter().map(|r| BomRow { each_mm: cut.get(&(r.level.clone(), r.item.clone())).copied().unwrap_or(0.0), ..r }).collect()
}

/// `rows` with each band row on a `top` level (one with no level above) that has no area given
/// one over that level's measured height: the longest stud length in `cut` on it, of any layer. A level
/// with no cut keeps its blank area; rows of other levels are untouched.
fn top_level_areas(rows: Vec<BomRow>, top: &HashSet<String>, cut: &Cuts) -> Vec<BomRow> {
    let mut height: HashMap<&str, f64> = HashMap::new();
    for ((level, _), &each) in cut.iter().filter(|((level, _), _)| top.contains(level)) {
        let h = height.entry(level.as_str()).or_insert(0.0);
        *h = h.max(each);
    }
    rows.into_iter()
        .map(|r| match height.get(r.level.as_str()) {
            Some(&h) if h > 0.0 && r.length_mm > 0.0 && r.area_m2 == 0.0 => BomRow { area_m2: r.length_mm * h / 1e6, ..r },
            _ => r,
        })
        .collect()
}

/// One laid run of a roof in a section (LAMB T866).
struct RoofRun {
    /// The section's index among the document's views.
    view: usize,
    /// Where its centreline starts and ends along the cut line.
    span: (f64, f64),
    width: f64,
    /// How far it is off level, in degrees.
    tilt: f64,
    detail: Id,
    /// The level it counts on, and that level's order.
    level: (String, f64),
    /// Its band layers that are no member layers.
    layers: Vec<String>,
}

/// The run `run` of the section `view`, given with its index, as a roof run on `level`, when it is one:
/// a roof's, straight, not upright, and `laid` from a detail.
fn roof_run(
    p: &DrawingProject<'_>,
    (index, view): (usize, &ViewRef<'_>),
    run: &WallRun,
    laid: &RunAssembly,
    level: Option<&Level>,
    members: &HashSet<String>,
) -> Option<RoofRun> {
    let RunCurve::Line { from, to } = run.centreline else { return None };
    let tilt = tilt_deg(view, from, to);
    if laid.bands == 0 || tilt >= 90.0 - TOLERANCE.angle_deg || section_letter(p, run) != 'R' {
        return None;
    }
    let (a, b) = (vertical_local_to_uz(view, from).u, vertical_local_to_uz(view, to).u);
    Some(RoofRun {
        view: index,
        span: (a.min(b), a.max(b)),
        width: run.width,
        tilt,
        detail: laid.detail?,
        level: (level_name(level), level.map_or(f64::INFINITY, |l| l.order)),
        layers: band_lengths(laid).into_keys().filter(|l| !members.contains(*l)).map(str::to_owned).collect(),
    })
}

/// The cut line in plan of the vertical view `view` of `views`, when it and its host are placed.
fn cut_basis(views: &[AnyView], view: usize) -> Option<VerticalBasis> {
    let vr = view_ref(views.get(view)?);
    let host = vr.host_view_id()?;
    let host = views.iter().find(|v| v.id() == host)?;
    vertical_basis(&vr, &view_ref(host)).ok()
}

/// Every closed polyline of a placed plan, not a ceiling plan, on a layer starting `ROOF`, in project-global XY, each once
/// however many plans draw it.
fn roof_outlines(p: &DrawingProject<'_>, views: &[AnyView]) -> Vec<Polyline2> {
    let on_roof = |layer: &str| p.layers().iter().any(|l| l.id == layer && starts_with_ci(&l.name, "ROOF"));
    let mut out: Vec<Polyline2> = Vec::new();
    for v in views.iter().filter(|v| matches!(v, AnyView::Plan(pv) if pv.placement.is_some() && !p.document().is_ceiling_plan(pv.id))) {
        let vr = view_ref(v);
        for e in p.entities(v.id()).filter(|e| on_roof(e.layer_id)) {
            let Some(poly) = e.polyline.as_ref().filter(|poly| poly.closed) else { continue };
            let global = |at: Point2| plan_local_to_global_xy(&vr, at).ok();
            let segments: Option<Vec<PolySegment>> = poly.segments.iter().map(|s| Some(PolySegment { to: global(s.to)?, ..*s })).collect();
            let (Some(start), Some(segments)) = (global(poly.start), segments) else { continue };
            let outline = Polyline2 { start, segments, closed: true };
            if !out.iter().any(|o| same_outline(o, &outline)) {
                out.push(outline);
            }
        }
    }
    out
}

/// The points of `outline`, its arcs as chords, the first repeated at the end.
fn outline_points(outline: &Polyline2) -> Vec<Point2> {
    flattened(outline).into_iter().map(|v| Point2 { x: v.x, y: v.y }).collect()
}

/// Whether two closed outlines run along each other all the way round.
fn same_outline(a: &Polyline2, b: &Polyline2) -> bool {
    let along = |a: &Polyline2, b: &Polyline2| {
        let sides = resolved_segments(b);
        outline_points(a).into_iter().all(|p| sides.iter().any(|s| closest_point_on_segment(s, p).distance <= TOLERANCE.coincidence_mm))
    };
    along(a, b) && along(b, a)
}

/// The area inside a closed outline, its arcs exact.
fn outline_area_m2(outline: &Polyline2) -> f64 {
    let sides = resolved_segments(outline);
    let corners: Vec<Point2> = sides.iter().map(|s| s.from).collect();
    // Between each arc and its chord: added when it bulges out of the outline, else taken off.
    let arcs = sides.iter().filter_map(|s| {
        let radius = arc_from_bulge(s.from, s.to, s.bulge)?.radius;
        let sweep = 4.0 * s.bulge.atan();
        Some(radius * radius * (sweep - sweep.sin()) / 2.0)
    });
    (polygon_area_signed(&corners) + arcs.sum::<f64>()).abs() / 1e6
}

/// The stretches along the cut line `basis` over which it crosses `outline`.
fn crossed(basis: &VerticalBasis, outline: &Polyline2) -> Vec<(f64, f64)> {
    let off = |p: Point2| basis.c_hat.x * (p.y - basis.origin_xy.y) - basis.c_hat.y * (p.x - basis.origin_xy.x);
    let mut at: Vec<f64> = Vec::new();
    for side in outline_points(outline).windows(2) {
        let [a, b] = *side else { continue };
        let (da, db) = (off(a), off(b));
        if (da > 0.0) != (db > 0.0) {
            let (ua, ub) = (project_to_u(basis, a), project_to_u(basis, b));
            at.push(ua + (ub - ua) * da / (da - db));
        }
    }
    at.sort_by(f64::total_cmp);
    at.chunks_exact(2).filter_map(|c| if let [a, b] = *c { Some((a, b)) } else { None }).collect()
}

/// Those of one section's `runs` that lie over the stretch `lo` to `hi` of its cut line, when they fill
/// it together, each end of each within the widest run's width; else none. Each is given with its index.
fn filling(runs: &[(usize, &RoofRun)], (lo, hi): (f64, f64)) -> Vec<usize> {
    let reach = runs.iter().map(|(_, r)| r.width).fold(0.0, f64::max) + TOLERANCE.coincidence_mm;
    let mut over: Vec<&(usize, &RoofRun)> = runs.iter().filter(|(_, r)| r.span.0 >= lo - reach && r.span.1 <= hi + reach).collect();
    over.sort_by(|a, b| a.1.span.0.total_cmp(&b.1.span.0));
    let mut end = lo - reach;
    for (_, r) in &over {
        if r.span.0 > end + 2.0 * reach {
            return Vec::new();
        }
        end = end.max(r.span.1);
    }
    if end + reach < hi { Vec::new() } else { over.into_iter().map(|(i, _)| *i).collect() }
}

/// The slope in degrees of the roof that `over` draws; none when they differ. `crossing` says whether two
/// sections, by view index, cross: a level run tells nothing when a section crossing its own draws a slope.
fn roof_slope(over: &[&RoofRun], crossing: impl Fn(usize, usize) -> bool) -> Option<f64> {
    let level = |tilt: f64| tilt <= TOLERANCE.angle_deg;
    let along_ridge = |r: &RoofRun| level(r.tilt) && over.iter().any(|o| !level(o.tilt) && crossing(r.view, o.view));
    let tilts: Vec<f64> = over.iter().filter(|r| !along_ridge(r)).map(|r| r.tilt).collect();
    let (lo, hi) = (tilts.iter().copied().fold(f64::INFINITY, f64::min), tilts.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    (!tilts.is_empty() && hi - lo <= TOLERANCE.angle_deg).then_some((lo + hi) / 2.0)
}

/// What the roofs of the sections order.
#[derive(Default)]
struct RoofSheets {
    /// (level name, item, view index) → (level order, area).
    rows: HashMap<(String, String, usize), (f64, f64)>,
    /// The sections (by view index) whose roof has no area, each with the reason, in document order.
    missing: Vec<(usize, &'static str)>,
}

/// The sheets of the roofs that `runs` draw (module doc). `listed` holds, per detail, how many times its
/// build-up lists each layer.
fn roof_sheets(p: &DrawingProject<'_>, views: &[AnyView], runs: &[RoofRun], listed: &mut HashMap<Id, HashMap<String, usize>>) -> RoofSheets {
    let mut out = RoofSheets::default();
    if runs.is_empty() {
        return out;
    }
    let mut sections: BTreeMap<usize, Vec<(usize, &RoofRun)>> = BTreeMap::new();
    for (i, r) in runs.iter().enumerate() {
        sections.entry(r.view).or_default().push((i, r));
    }
    let bases: HashMap<usize, VerticalBasis> = sections.keys().filter_map(|&v| Some((v, cut_basis(views, v)?))).collect();
    let crossing = |a: usize, b: usize| matches!((bases.get(&a), bases.get(&b)), (Some(a), Some(b)) if crosses(a.c_hat, b.c_hat));
    // Each outline with the indices of the runs over it.
    let over: Vec<(Polyline2, BTreeSet<usize>)> = roof_outlines(p, views)
        .into_iter()
        .map(|outline| {
            let mut its = BTreeSet::new();
            for (view, drawn) in &sections {
                let stretches = bases.get(view).map(|b| crossed(b, &outline)).unwrap_or_default();
                its.extend(stretches.into_iter().flat_map(|stretch| filling(drawn, stretch)));
            }
            (outline, its)
        })
        .collect();
    let outlines_of = |i: usize| over.iter().filter(|(_, its)| its.contains(&i)).count();
    for (i, r) in runs.iter().enumerate() {
        if outlines_of(i) == 0 && !r.layers.is_empty() {
            out.missing.push((r.view, NO_OUTLINE));
        }
    }
    for (outline, its) in &over {
        let of: Vec<&RoofRun> = its.iter().filter_map(|&i| runs.get(i)).collect();
        // The first run that lays a sheet: with none there is nothing to order.
        let Some(first) = of.iter().find(|r| !r.layers.is_empty()) else { continue };
        let slope = roof_slope(&of, crossing);
        let area = if its.iter().any(|&i| outlines_of(i) > 1) {
            Err(OUTLINES_DIFFER)
        } else if of.iter().any(|r| r.detail != first.detail) {
            Err(DETAILS_DIFFER)
        } else {
            slope.map(|deg| outline_area_m2(outline) / deg.to_radians().cos()).ok_or(SLOPES_DIFFER)
        };
        let area = match area {
            Ok(area) => area,
            Err(reason) => {
                out.missing.push((first.view, reason));
                continue;
            }
        };
        let times = listed.entry(first.detail).or_insert_with(|| layer_counts(p.drawing(), first.detail));
        let mut shown: HashSet<&str> = HashSet::new();
        for r in of {
            for layer in r.layers.iter().filter(|l| shown.insert(l.as_str())) {
                let (level, order) = &r.level;
                let row = out.rows.entry((level.clone(), format!("{layer}{}", stocksize::ROOF_ITEM), r.view)).or_insert((*order, 0.0));
                row.1 += area * times.get(layer).map_or(1.0, |&n| n as f64);
            }
        }
    }
    out.missing.sort_unstable();
    out.missing.dedup();
    out
}

/// Whether `r` is a floor's or a roof's own sheets: the only rows of a vertical view with an area.
fn is_sheet_row(r: &BomRow) -> bool {
    !r.plan && r.area_m2 > 0.0
}

/// A placed detail: `corner`, `jamb` or `end`, the detail, how many places it stands at and its member lines.
type Placed = (&'static str, Option<Id>, usize, Vec<AssemblyLine>);

/// The corners, openings and ends placed in `view`, of wall graph `graph`. In a plan, `cover` is its
/// walls' covers, to which each adds its lines on the band layers.
fn placed_details(d: &Drawing, view: Id, graph: &WallGraph, mut cover: Option<(&mut Covers, &HashSet<String>)>) -> Vec<Placed> {
    let mut placed = Vec::new();
    let mut add = |lines: &[AssemblyLine], arms: &[Arm]| {
        if let Some((covers, bands)) = &mut cover {
            cover_placed(covers, graph, lines, arms, bands);
        }
    };
    for c in corner_assembly(d, view).unwrap_or_default() {
        if c.detail.is_none() || c.skipped.is_some() || c.lines.is_empty() {
            continue;
        }
        placed.push(("corner", c.detail, 1, c.member_lines()));
        if let Some(j) = graph.junctions.get(c.junction) {
            let arms = j.arms.iter().enumerate();
            let arms: Vec<Arm> = arms.filter_map(|(k, a)| Some(Arm { run: a.run, node: j.point, dir: arm_tangent(j, &graph.runs, k)? })).collect();
            add(&c.lines, &arms);
        }
    }
    for o in opening_assembly(d, view).unwrap_or_default() {
        if o.detail.is_none() || o.skipped.is_some() || o.lines.is_empty() {
            continue;
        }
        placed.push(("jamb", o.detail, if o.end.is_none() { 2 } else { 1 }, o.member_lines()));
        if let Some(bridge) = graph.bridges.get(o.bridge) {
            let (a, b) = o.lines.split_at(o.lines.len() / 2);
            add(a, arm_at(graph, bridge.a).as_slice());
            add(b, arm_at(graph, bridge.b).as_slice());
        }
    }
    for e in end_assembly(d, view).unwrap_or_default() {
        if e.detail.is_none() || e.skipped.is_some() || e.lines.is_empty() {
            continue;
        }
        placed.push(("end", e.detail, 1, e.member_lines()));
        if let Some(end) = graph.free_ends.get(e.end) {
            add(&e.lines, arm_at(graph, *end).as_slice());
        }
    }
    placed
}

/// Every framing count, band length and floor and roof area the assembly plans lay, per (level, item, view), sorted.
pub fn bom_rows(d: &Drawing) -> Vec<BomRow> {
    counted(d).0
}

/// [`bom_rows`], and a sentence for each section's roof that has no area.
fn counted(d: &Drawing) -> (Vec<BomRow>, Vec<String>) {
    let (Ok(doc), Ok(p)) = (read_document(d), DrawingProject::new(d)) else { return (Vec::new(), Vec::new()) };
    let detail_name = |id: Option<Id>| {
        let id = id.unwrap_or(Id(0));
        doc.views.iter().find(|v| v.id() == id).map_or_else(|| format!("detail {}", id.0), |v| v.name().to_owned())
    };
    let laid: Vec<Option<Vec<RunAssembly>>> = doc.views.iter().map(|v| assembly_lines(d, v.id()).ok()).collect();
    let members = member_layers(d, &doc.views, &laid);
    let bands = band_layers(&doc.views, &laid);
    // (level name, item, view index) → (level order, count, length, area).
    let mut counts: HashMap<(String, String, usize), (f64, usize, f64, f64)> = HashMap::new();
    // The stud lengths.
    let mut cut = Cuts::new();
    // The (level name, layer, view index) laid as repeat copies in a vertical view.
    let mut end_on: HashSet<(String, String, usize)> = HashSet::new();
    // Per placed section: its view index and what it shows from the side.
    let mut spans: Vec<(usize, Cuts)> = Vec::new();
    // The plan levels with no level above them, whose band areas take a measured height.
    let mut top: HashSet<String> = HashSet::new();
    let mut bump = |level: Option<&Level>, item: String, view: usize, n: usize, length: f64, area: f64| {
        let order = level.map_or(f64::INFINITY, |l| l.order);
        let entry = counts.entry((level_name(level), item, view)).or_insert((order, 0, 0.0, 0.0));
        entry.1 += n;
        entry.2 += length;
        entry.3 += area;
    };
    // The floor sheets: (level name, item, view index) → (level order, area), each floor and layer once.
    let mut floors: HashMap<(String, String, usize), (f64, f64)> = HashMap::new();
    let mut shown: HashSet<(Id, String)> = HashSet::new();
    let measured: OnceCell<Vec<FloorArea>> = OnceCell::new();
    let mut roofs: Vec<RoofRun> = Vec::new();
    // Per detail, how many times its build-up lists each layer.
    let mut listed: HashMap<Id, HashMap<String, usize>> = HashMap::new();
    for (vi, v) in doc.views.iter().enumerate() {
        let id = v.id();
        // The level of a point in this view's local space: a plan's fixed one, or by height.
        let (fixed, vertical) = match v {
            AnyView::Plan(pv) => match &pv.placement {
                Some(Placement::Plan { level_id, .. }) if !doc.is_ceiling_plan(id) => (doc.levels.iter().find(|l| l.id == *level_id), None),
                _ => continue,
            },
            AnyView::Vertical(_) => (None, Some(view_ref(v))),
            AnyView::Detail(_) => continue,
        };
        let levels = &doc.levels;
        let level_of = |pt: Point2| match &vertical {
            Some(vr) => level_at(levels, vertical_local_to_uz(vr, pt).z),
            None => fixed,
        };
        let section = matches!(v, AnyView::Vertical(x) if x.intent == VerticalIntent::Section && x.placement.is_some());
        // A plan's storey height, which its band lengths' areas take.
        let storey = fixed.and_then(|l| storey_height(levels, l));
        if let Some(l) = fixed
            && storey.is_none()
        {
            top.insert(l.name.clone());
        }
        let (graph, _) = graph_and_sides(&p, id);
        // What a plan's bands cover of its walls, by its runs and its placed details.
        let mut covers = Covers::new();
        // The detail each of a plan's runs is laid from.
        let mut detail_of: HashMap<usize, Id> = HashMap::new();
        if let Some(runs) = laid.get(vi).and_then(Option::as_ref) {
            let mut side = Cuts::new();
            if let Some(vr) = &vertical {
                let layers = wall_params(&p, id).opening_layer_ids;
                let openings: Vec<ResolvedSegment> = p
                    .entities(id)
                    .filter(|e| layers.iter().any(|l| l == e.layer_id))
                    .filter_map(|e| e.polyline.as_ref().map(|poly| resolved_segments(poly)))
                    .flatten()
                    .collect();
                add_studs(&mut cut, vr, (&graph, runs), &openings, level_of, &members);
            }
            for r in runs {
                let level = graph.runs.get(r.run).and_then(|run| level_of(curve_mid(&run.centreline)));
                for layer in copy_layers(r) {
                    bump(level, layer.to_owned(), vi, 1, 0.0, 0.0);
                    if vertical.is_some() {
                        end_on.insert((level_name(level), layer.to_owned(), vi));
                    }
                }
                if let Some(vr) = &vertical {
                    let run = graph.runs.get(r.run);
                    if run.is_some_and(|run| upright_ends(vr, &run.centreline).is_none()) {
                        add_cuts(&mut side, level, band_members(r), &members);
                    }
                    if section
                        && r.bands > 0
                        && let Some(run) = run
                        && section_letter(&p, run) == 'F'
                        && let Some(z) = flat_height(vr, &run.centreline)
                        && let Some(floor) = floor_within(levels, measured.get_or_init(|| floor_areas(d)), z, run.width)
                    {
                        let times = r.detail.map(|id| &*listed.entry(id).or_insert_with(|| layer_counts(d, id)));
                        for layer in band_lengths(r).into_keys().filter(|l| !members.contains(*l)) {
                            if shown.insert((floor.level_id, layer.to_owned())) {
                                let key = (level_name(level), format!("{layer}{}", stocksize::FLOOR_ITEM), vi);
                                let row = floors.entry(key).or_insert((level.map_or(f64::INFINITY, |l| l.order), 0.0));
                                row.1 += floor.gross_m2 * times.and_then(|t| t.get(layer)).map_or(1.0, |&n| n as f64);
                            }
                        }
                    }
                    roofs.extend(run.filter(|_| section).and_then(|run| roof_run(&p, (vi, vr), run, r, level, &members)));
                } else {
                    detail_of.extend(r.detail.map(|detail| (r.run, detail)));
                    for (layer, (length, l)) in band_lines(r) {
                        cover(&mut covers, &graph, r.run, layer, (l.from, l.to), length);
                    }
                }
            }
            if section {
                spans.push((vi, side));
            }
        }
        // A placed detail: its own row, plus the members drawn inside it, at one level.
        for (kind, detail, n, lines) in placed_details(d, id, &graph, vertical.is_none().then_some((&mut covers, &bands))) {
            let level = level_of(lines_mid(&lines));
            bump(level, format!("{} ({kind})", detail_name(detail)), vi, n, 0.0, 0.0);
            for (layer, c) in member_counts(&lines, &members) {
                bump(level, layer.to_owned(), vi, c, 0.0, 0.0);
            }
        }
        for ((run, layer), c) in covers {
            let times = detail_of.get(&run).and_then(|&id| listed.entry(id).or_insert_with(|| layer_counts(d, id)).get(&layer));
            let length = c.length() * times.map_or(1.0, |&n| n as f64);
            bump(fixed, layer, vi, 0, length, storey.map_or(0.0, |h| length * h / 1e6));
        }
    }
    let roofs = roof_sheets(&p, &doc.views, &roofs, &mut listed);
    for (key, (order, area)) in floors.into_iter().chain(roofs.rows) {
        let row = counts.entry(key).or_insert((order, 0, 0.0, 0.0));
        row.3 += area;
    }
    let mut rows: Vec<((f64, String, String, usize), (usize, f64, f64))> = counts
        .into_iter()
        .filter(|(_, (_, n, length, area))| *n > 0 || *length > 0.0 || *area > 0.0)
        .map(|((level, item, view), (order, n, length, area))| ((order, level, item, view), (n, length, area)))
        .collect();
    rows.sort_by(|a, b| a.0.0.total_cmp(&b.0.0).then_with(|| a.0.1.cmp(&b.0.1)).then_with(|| a.0.2.cmp(&b.0.2)).then_with(|| a.0.3.cmp(&b.0.3)));
    let views: Vec<usize> = rows.iter().map(|((_, _, _, view), _)| *view).collect();
    let rows = rows
        .into_iter()
        .map(|((_, level, item, view), (count, length_mm, area_m2))| BomRow {
            level,
            item,
            count,
            each_mm: 0.0,
            length_mm,
            area_m2,
            view: doc.views.get(view).map(|v| v.name().to_owned()).unwrap_or_default(),
            plan: matches!(doc.views.get(view), Some(AnyView::Plan(_))),
        })
        .collect();
    let mut rows = with_cuts(rows, &cut);
    // The direction in plan of a placed vertical view's cut line.
    let along = |view: usize| cut_basis(&doc.views, view).map(|b| b.c_hat);
    for (r, &view) in rows.iter_mut().zip(&views) {
        let key = (r.level.clone(), r.item.clone());
        if end_on.contains(&(key.0.clone(), key.1.clone(), view)) {
            let dir = along(view);
            let crossing = spans.iter().filter(|(v, _)| matches!((dir, along(*v)), (Some(a), Some(b)) if crosses(a, b)));
            r.each_mm = crossing.filter_map(|(_, side)| side.get(&key)).copied().fold(0.0, f64::max);
        }
    }
    let view_name = |view: usize| doc.views.get(view).map_or("", |v| v.name());
    let missing = roofs.missing.iter().map(|&(view, reason)| format!("The roof in {} has no area: {reason}.", view_name(view))).collect();
    (top_level_areas(rows, &top, &cut), missing)
}

/// A schedule table with its top-left corner at `at` (paper mm): a merged title row over a header
/// row over `rows`.
pub(crate) fn schedule_table(title: &str, header: &[&str], col_widths: &[f64], rows: &[Vec<String>], at: Point2) -> Table {
    let cell = |s: &str| TableCell { text: s.to_owned(), ..TableCell::default() };
    let mut title_row = vec![TableCell::default(); col_widths.len()];
    if let Some(c) = title_row.first_mut() {
        *c = TableCell { text: title.to_owned(), merged: Some((1, col_widths.len() as u32)), ..TableCell::default() };
    }
    let mut cells = vec![title_row, header.iter().map(|s| cell(s)).collect()];
    cells.extend(rows.iter().map(|r| r.iter().map(|s| cell(s)).collect()));
    Table {
        insert: Vec3::new(at.x, at.y, 0.0),
        col_widths: col_widths.to_vec(),
        row_heights: vec![ROW_HEIGHT; cells.len()],
        cells,
        text_height: TEXT_HEIGHT,
        title: true,
        header: true,
        ..Table::default()
    }
}

/// `t` with each row as tall as its tallest cell's text needs, laid out as the renderer draws it:
/// the wrapped text and the cell margin above and below it, up to a whole mm, and never less than
/// the row's height in `t`.
pub(crate) fn fit_rows(d: &Drawing, mut t: Table) -> Table {
    let style = cadcraft_render::table_style_of(d, &t);
    // The renderer scales the style's margins by the table's text height.
    let k = Some(t.text_height / style.text_height).filter(|k| k.is_finite() && *k > 0.0).unwrap_or(1.0);
    for text in &cadcraft_render::table_geometry(d, &t).texts {
        let margin = style.cell_style(t.cell_style_name(text.row, text.col)).margin_v * k;
        let need = cadcraft_render::layout_table_text(d, text).bounds.height() + 2.0 * margin;
        if let Some(h) = t.row_heights.get_mut(text.row).filter(|_| need.is_finite()) {
            *h = h.max((need - TOLERANCE.coincidence_mm).ceil());
        }
    }
    t
}

/// Whether two tables have rows of the same heights.
pub(crate) fn same_heights(a: &Table, b: &Table) -> bool {
    a.row_heights.len() == b.row_heights.len() && a.row_heights.iter().zip(&b.row_heights).all(|(x, y)| (x - y).abs() <= TOLERANCE.coincidence_mm)
}

/// One total per (level, item) of `rows`, in row order: counted from the item's plan rows on that
/// level (summed), else from its floor or roof rows (summed: each floor or roof stands in one of them), else from its
/// one vertical-view row with the greatest count (on a tie the longest, then the first), since two
/// sections through one floor cut the same members. `each_mm` is the longest over the rows counted;
/// `view` is empty and `plan` says whether plans were the source.
pub fn level_totals(rows: &[BomRow]) -> Vec<BomRow> {
    let mut keys: Vec<(&str, &str)> = Vec::new();
    for r in rows {
        if !keys.contains(&(r.level.as_str(), r.item.as_str())) {
            keys.push((r.level.as_str(), r.item.as_str()));
        }
    }
    keys.into_iter()
        .map(|(level, item)| {
            let of: Vec<&BomRow> = rows.iter().filter(|r| r.level == level && r.item == item).collect();
            let plans: Vec<&BomRow> = of.iter().copied().filter(|r| r.plan).collect();
            let sheets: Vec<&BomRow> = of.iter().copied().filter(|r| is_sheet_row(r)).collect();
            let source = if !plans.is_empty() {
                plans
            } else if !sheets.is_empty() {
                sheets
            } else {
                of.iter()
                    .copied()
                    .fold(None, |best: Option<&BomRow>, r| match best {
                        Some(b) if b.count > r.count || (b.count == r.count && b.each_mm >= r.each_mm) => Some(b),
                        _ => Some(r),
                    })
                    .into_iter()
                    .collect()
            };
            BomRow {
                level: level.to_owned(),
                item: item.to_owned(),
                count: source.iter().map(|r| r.count).sum(),
                each_mm: source.iter().map(|r| r.each_mm).fold(0.0, f64::max),
                length_mm: source.iter().map(|r| r.length_mm).sum(),
                area_m2: source.iter().map(|r| r.area_m2).sum(),
                view: String::new(),
                plan: source.iter().any(|r| r.plan),
            }
        })
        .collect()
}

/// The BOM table with its top-left corner at `at` (paper mm): `rows` in order, each level's rows
/// followed by a `"<level> total"` row for every item with two or more rows on it. No stock sizes.
pub fn bom_table(rows: &[BomRow], at: Point2) -> Table {
    sized_bom_table(rows, &[], at)
}

/// [`bom_table`] with what to order in the stock sizes `sizes`, when one of them is a counted layer's.
pub(crate) fn sized_bom_table(rows: &[BomRow], sizes: &[StockSizeRecord], at: Point2) -> Table {
    let count = |n: usize| if n > 0 { n.to_string() } else { String::new() };
    let each = |mm: f64| if mm > 0.0 { format!("{:.2} m", mm / 1000.0) } else { String::new() };
    let length = |mm: f64| if mm > 0.0 { format!("{:.1} m", mm / 1000.0) } else { String::new() };
    let area = |m2: f64| if m2 > 0.0 { format!("{m2:.1} m²") } else { String::new() };
    let totals = level_totals(rows);
    let set = stocksize::set_orders(&totals, sizes);
    let sized = !set.is_empty();
    let with_order = |mut row: Vec<String>, order: String| {
        if sized {
            row.insert(ORDER_COL, order);
        }
        row
    };
    let cells = |level: String, r: &BomRow, view: String, order: String| {
        let row = vec![level, r.item.clone(), count(r.count), each(r.each_mm), length(r.length_mm), area(r.area_m2), view];
        with_order(row, order)
    };
    let rows_of = |t: &BomRow| rows.iter().filter(|o| o.level == t.level && o.item == t.item).count();
    let order_of = |t: &BomRow| stocksize::size_of(sizes, &t.item).map(|size| stocksize::order(size, t).text(size)).unwrap_or_default();
    let mut out: Vec<Vec<String>> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let single = totals.iter().find(|t| t.level == r.level && t.item == r.item).filter(|t| rows_of(t) == 1);
        out.push(cells(r.level.clone(), r, r.view.clone(), single.map(order_of).unwrap_or_default()));
        if rows.get(i + 1).is_some_and(|n| n.level == r.level) {
            continue;
        }
        for t in totals.iter().filter(|t| t.level == r.level) {
            if rows_of(t) >= 2 {
                out.push(cells(format!("{} total", t.level), t, String::new(), order_of(t)));
            }
        }
    }
    for o in &set {
        let mut row = vec![SET_TOTAL.to_owned(), o.item.clone()];
        row.resize(HEADER.len(), String::new());
        out.push(with_order(row, o.text()));
    }
    let (mut header, mut widths) = (HEADER.to_vec(), COL_WIDTHS.to_vec());
    if sized {
        header.insert(ORDER_COL, "Order");
        widths.insert(ORDER_COL, ORDER_WIDTH);
    }
    schedule_table(BOM_TITLE, &header, &widths, &out, at)
}

/// Whether `e` is a table titled `title`.
fn is_titled(e: &cadcraft_doc::Entity, title: &str) -> bool {
    matches!(&e.kind, EntityKind::Table(t) if t.cells.first().and_then(|r| r.first()).is_some_and(|c| c.text == title))
}

/// The table titled `title` on `layout`.
pub(crate) fn titled_table<'a>(d: &'a Drawing, layout: &str, title: &str) -> Option<&'a Table> {
    d.layout(layout)?.entities.iter().filter(|e| is_titled(e, title)).find_map(|e| match &e.kind {
        EntityKind::Table(t) => Some(t),
        _ => None,
    })
}

/// Adds `layout`, without viewports and on the project's sheet paper, unless it exists.
pub(crate) fn ensure_sheet_layout(d: &mut Drawing, layout: &str) -> Result<()> {
    if d.layout(layout).is_none() {
        let page = sheet_page(&read_document(d).map_err(other)?);
        let tab_order = d.layouts.iter().map(|l| l.tab_order).max().map_or(0, |t| t + 1);
        d.layouts.push(Layout { page, ..Layout::new(layout, tab_order) });
    }
    Ok(())
}

/// `layout`'s sheet, by its own page or else the project's sheet paper.
pub(crate) fn layout_sheet(d: &Drawing, layout: &str) -> Result<Sheet> {
    match cadcraft_render::sheet(d, layout) {
        Some(sheet) => Ok(sheet),
        None => Ok(Sheet::from_page(&sheet_page(&read_document(d).map_err(other)?), 1.0)),
    }
}

/// Writes the table `make` builds, its rows fitted to their text, to `layout`, created if absent, in place of any table titled
/// `title` there: at `at`, or else the top-left corner of the sheet's usable area.
fn write_table(d: &mut Drawing, layout: &str, title: &str, at: Option<Point2>, make: &dyn Fn(Point2) -> Table) -> Result<cadcraft_doc::Handle> {
    ensure_sheet_layout(d, layout)?;
    remove_table(d, layout, title);
    let at = match at {
        Some(at) => at,
        None => {
            let area = usable_area(&layout_sheet(d, layout)?);
            Point2 { x: area.min.x, y: area.max.y }
        }
    };
    let table = fit_rows(d, make(at));
    d.add(&Space::Paper(layout.to_owned()), Common::default(), EntityKind::Table(table)).map_err(other)
}

/// What [`refresh_table`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refreshed {
    Made,
    Updated,
}

/// Brings the table titled `title` on `layout` up to what `make` builds, where it stands: a table
/// with the same cell text and row heights ([`fit_rows`]) is left alone (`None`), a different one replaced at its own corner, a
/// missing one written at `default_at`, or else the sheet's usable top-left. One of the set's schedules, `layout` being its own
/// sheet, is brought up to date at its home, and a missing one may share a sheet ([`longtable::refresh_home`]).
pub(crate) fn refresh_table(
    d: &mut Drawing,
    layout: &str,
    title: &str,
    default_at: Option<Point2>,
    make: &dyn Fn(Point2) -> Table,
) -> Result<Option<Refreshed>> {
    Ok(longtable::refresh_home(d, layout, title, default_at, make, None)?.first().and_then(|c| c.what))
}

/// As [`refresh_table`], on `layout` whatever the table.
pub(crate) fn refresh_on(
    d: &mut Drawing,
    layout: &str,
    title: &str,
    default_at: Option<Point2>,
    make: &dyn Fn(Point2) -> Table,
) -> Result<Option<Refreshed>> {
    let at = match titled_table(d, layout, title) {
        None => None,
        Some(t) => {
            let at = Point2 { x: t.insert.x, y: t.insert.y };
            let want = fit_rows(d, make(at));
            if longtable::same_text(t, &want) && same_heights(t, &want) {
                return Ok(None);
            }
            Some(at)
        }
    };
    write_table(d, layout, title, at.or(default_at), make)?;
    Ok(Some(if at.is_some() { Refreshed::Updated } else { Refreshed::Made }))
}

/// Removes every table titled `title` on `layout`; whether there was one.
pub(crate) fn remove_table(d: &mut Drawing, layout: &str, title: &str) -> bool {
    let old: Vec<cadcraft_doc::Handle> =
        d.layout(layout).map(|l| l.entities.iter().filter(|e| is_titled(e, title)).map(|e| e.handle).collect()).unwrap_or_default();
    for h in &old {
        d.remove_entity(*h);
    }
    !old.is_empty()
}

/// Whether `row` of a BOM table is a level's or the set's total: it names no view.
fn is_total(row: &[TableCell]) -> bool {
    row.first().is_some_and(|c| c.text.ends_with(" total")) && row.last().is_some_and(|c| c.text.is_empty())
}

/// Refreshes the Framing BOM on its set sheet, and those it continues on, from [`bom_rows`]; no rows
/// touches nothing.
pub(crate) fn refresh_bom(d: &mut Drawing) -> Result<Vec<SheetChange>> {
    let rows = bom_rows(d);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let sizes = read_document(d).map_err(other)?.stock_sizes;
    longtable::refresh(d, DEFAULT_LAYOUT, BOM_TITLE, None, &|at| sized_bom_table(&rows, &sizes, at), is_total)
}

/// Whether the table titled `title`, whose own sheet is `layout`, reaches below the usable area of the sheet it stands on.
pub(crate) fn table_runs_off(d: &Drawing, layout: &str, title: &str) -> Result<bool> {
    let layout = longtable::home_of(d, layout, title);
    let Some(t) = titled_table(d, &layout, title) else { return Ok(false) };
    let area = usable_area(&layout_sheet(d, &layout)?);
    Ok(t.insert.y - t.row_heights.iter().sum::<f64>() < area.min.y - TOLERANCE.coincidence_mm)
}

pub(crate) fn bomtable(s: &mut Session, p: &Value) -> Result<Value> {
    let asked = match p.get("layout").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(v.as_str().map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad("bomtable", "`layout` must be a layout name"))?),
    };
    let at = match p.get("at").filter(|v| !v.is_null()) {
        None => None,
        Some(_) => Some(point_param("bomtable", p, "at")?),
    };
    let d0 = s.doc()?;
    let (rows, roofs) = counted(d0);
    if rows.is_empty() {
        return Err(other("Nothing to count: no assembly plan lays repeats or placed details"));
    }
    // Build on a copy and assign it back once: one undo step.
    let mut d = d0.clone();
    let sizes = read_document(&d).map_err(other)?.stock_sizes;
    let make = |at| sized_bom_table(&rows, &sizes, at);
    let (layout, handle) = match asked.filter(|l| *l != DEFAULT_LAYOUT) {
        None => {
            let own = asked.is_some() || longtable::home_of(&d, DEFAULT_LAYOUT, BOM_TITLE) == DEFAULT_LAYOUT;
            let at = match at {
                None if own => longtable::corner_if_whole(&d, DEFAULT_LAYOUT, &make)?,
                at => at,
            };
            longtable::write_at_home(&mut d, (DEFAULT_LAYOUT, BOM_TITLE), asked.is_some(), at, &make, Some(is_total))?;
            let home = longtable::home_of(&d, DEFAULT_LAYOUT, BOM_TITLE);
            let handle = titled_on(&d, &home, BOM_TITLE).ok_or_else(|| other("The BOM was not written"))?.0;
            (home, handle)
        }
        Some(layout) => (layout.to_owned(), write_table(&mut d, layout, BOM_TITLE, at, &make)?),
    };
    longtable::commit(s, d)?;
    let totals = level_totals(&rows);
    let items: usize = totals.iter().map(|t| t.count).sum();
    let mut message = format!("{BOM_TITLE} on \"{layout}\": {} rows, {items} items.", rows.len());
    for o in stocksize::set_orders(&totals, &sizes).iter().filter(|o| !o.missing.is_empty()) {
        message.push_str(&format!(" {} has no order number for {}.", o.missing.join(", "), o.item));
    }
    for roof in &roofs {
        message.push_str(&format!(" {roof}"));
    }
    if rows.iter().any(is_sheet_row) {
        let roofed = rows.iter().any(|r| is_sheet_row(r) && r.item.ends_with(stocksize::ROOF_ITEM));
        message.push_str(&format!(" {}", if roofed { GROSS_ROOFS } else { GROSS_FLOORS }));
    }
    Ok(json!({
        "layout": layout,
        "handle": format!("{:X}", handle.0),
        "rows": rows.iter().map(|r| json!({ "level": r.level, "item": r.item, "count": r.count, "eachMm": r.each_mm, "lengthMm": r.length_mm, "areaM2": r.area_m2, "view": r.view })).collect::<Vec<_>>(),
        "totals": totals.iter().map(|t| json!({ "level": t.level, "item": t.item, "count": t.count, "eachMm": t.each_mm, "lengthMm": t.length_mm, "areaM2": t.area_m2, "order": stocksize::order_json(&sizes, t) })).collect::<Vec<_>>(),
        "message": message,
    }))
}

/// BOMTABLE: `Enter layout for the BOM <A601>:`.
struct BomTable;

impl Interactive for BomTable {
    fn name(&self) -> &'static str {
        "bomtable"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter layout for the BOM", Accept::TEXT).default(DEFAULT_LAYOUT.to_owned())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(layout) = name_input(i, DEFAULT_LAYOUT) else { return Ok(Step::Continue) };
        match bomtable(s, &json!({ "layout": layout })) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn bomtable_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(BomTable))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assembly::tests::{
        clad_room, corner_detail, d_room, free_wall_section, gap_room, line, relayer_reference, room_with, undo_len, window_room, window_section,
        without_assembly,
    };
    use crate::schema::{CeilingPlanRecord, read_document, write_document};
    use lamb_core::derivation::walls::RunFace;
    use lamb_core::geometry::IDENTITY_TRANSFORM;
    use lamb_core::model::{Actor, LinkAnchor, authored_field};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    /// Adds level `name` at `floor` (order = floor) and returns its id.
    fn add_level(s: &mut Session, name: &str, floor: f64) -> T<Id> {
        add_level_ordered(s, name, floor, floor)
    }

    /// Adds level `name` at `floor` with sort order `order` and returns its id.
    fn add_level_ordered(s: &mut Session, name: &str, floor: f64, order: f64) -> T<Id> {
        let d = s.doc_mut()?;
        let id = Id(d.new_handle().0);
        let mut doc = read_document(d)?;
        let floor_elevation = authored_field(floor, Id(0), Actor::User { user_id: "local".into() }, "2026-11-02T00:00:00Z");
        doc.levels.push(Level { id, name: name.into(), order, floor_elevation });
        write_document(d, &doc)?;
        Ok(id)
    }

    /// Places `plan` on `level` with the identity transform.
    fn place(s: &mut Session, plan: Id, level: Id) -> R {
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(pv) = v
                && pv.id == plan
            {
                pv.placement = Some(Placement::Plan { level_id: level, cut_elevation: 1200.0, transform: IDENTITY_TRANSFORM });
            }
        }
        write_document(d, &doc)?;
        Ok(())
    }

    /// The assembly room with a 38-wide `STUD` repeated at 400 in its detail, placed on `Level 1`.
    pub(crate) fn stud_room() -> T<(Session, Id)> {
        let (mut s, plan) = room_with("exterior_face", true, 200.0)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        repeat_on(&mut s, detail, "STUD")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    /// Adds to `detail` a 38-wide member on the new layer `layer`, repeated at 400.
    fn repeat_on(s: &mut Session, detail: Id, layer: &str) -> R {
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        use_layer(s, layer)?;
        let stud = new_handle(s, "pline", json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let dim = new_handle(s, "dimaligned", json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        s.execute("repeat", &json!({ "dimension": dim, "handles": [stud] }))?;
        Ok(())
    }

    /// Draws a rectangle of four lines on `layer` in `detail`, then returns to editing `back`.
    fn draw_rect(s: &mut Session, detail: Id, layer: &str, (x0, y0): (f64, f64), (x1, y1): (f64, f64), back: Id) -> R {
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": layer }))?;
        line(s, [x0, y0], [x1, y0])?;
        line(s, [x1, y0], [x1, y1])?;
        line(s, [x1, y1], [x0, y1])?;
        line(s, [x0, y1], [x0, y0])?;
        s.execute("editview", &json!({ "viewId": back.0 }))?;
        Ok(())
    }

    /// `Level 1` at 0 and `First` at 3000, each a house 10 × 8 m to its outside faces, and the section
    /// detail `FD`, 300 thick: `GYP` below, `OSB` above, a `JOIST` repeat. Returns (session, ground
    /// plan, FD), editing the ground plan.
    pub(crate) fn floor_house() -> T<(Session, Id, Id)> {
        let (mut s, ground) = crate::schedule::tests::project()?;
        let first = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 3000, "name": "First" }))?;
        for plan in [first["viewId"].as_u64().ok_or("no id")?, ground.0] {
            s.execute("editview", &json!({ "viewId": plan }))?;
            use_layer(&mut s, "WALL-EXT")?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [10000, 0], [10000, 8000], [0, 8000]], "closed": true }))?;
            s.execute("pline", &json!({ "vertices": [[200, 200], [9800, 200], [9800, 7800], [200, 7800]], "closed": true }))?;
        }
        let fd = floor_detail(&mut s, "FD", &[("GYP", 13.0), ("OSB", 280.0), ("OSB", 300.0)])?;
        repeat_on(&mut s, fd, "JOIST")?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        Ok((s, ground, fd))
    }

    /// Section detail `name`, its reference on layer `0`, with `bands` as (layer, offset) lines.
    fn floor_detail(s: &mut Session, name: &str, bands: &[(&str, f64)]) -> T<Id> {
        let fd = Id(s.execute("newdetail", &json!({ "name": name, "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": fd.0 }))?;
        use_layer(s, "0")?;
        let r = line(s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        for (layer, y) in bands {
            use_layer(s, layer)?;
            line(s, [0.0, *y], [1000.0, *y])?;
        }
        Ok(fd)
    }

    /// Section `name` through `plan` with a 300 thick cut build-up per `slabs` (layer, underside from,
    /// to), each tagged `detail` from below when given; then edits `plan`.
    pub(crate) fn floor_section(s: &mut Session, plan: Id, name: &str, detail: Option<Id>, slabs: &[(&str, [f64; 2], [f64; 2])]) -> T<Id> {
        floor_section_along(s, plan, name, [[0.0, 4000.0], [10000.0, 4000.0]], detail, slabs)
    }

    /// [`floor_section`] cut from `cut[0]` to `cut[1]`.
    fn floor_section_along(
        s: &mut Session,
        plan: Id,
        name: &str,
        cut: [[f64; 2]; 2],
        detail: Option<Id>,
        slabs: &[(&str, [f64; 2], [f64; 2])],
    ) -> T<Id> {
        let [a, b] = cut.map(|[x, y]| json!({ "x": x, "y": y }));
        let r = s.execute("newsectionline", &json!({ "name": name, "hostViewId": plan.0, "cutFrom": a, "cutTo": b }))?;
        let sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        for (layer, a, b) in slabs {
            use_layer(s, layer)?;
            for up in [0.0, 300.0] {
                s.execute("line", &json!({ "points": [[a[0], a[1] + up], [b[0], b[1] + up]] }))?;
            }
        }
        let drawn: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": drawn, "role": "cut" }))?;
        use_layer(s, "TAGS")?;
        for (_, a, b) in slabs {
            let (x, y) = ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0);
            if let Some(fd) = detail {
                s.execute("detailtag", &json!({ "detailViewId": fd.0, "tip": {"x": x, "y": y}, "bubble": {"x": x, "y": y - 800.0} }))?;
            }
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(sec)
    }

    /// A floor on layer `FLOOR` across the house, its top at 3000.
    pub(crate) const FLOOR_3000: (&str, [f64; 2], [f64; 2]) = ("FLOOR", [200.0, 2700.0], [9800.0, 2700.0]);

    /// The floor rows as (level, item, area, view).
    fn floor_rows(s: &Session) -> T<Vec<(String, String, f64, String)>> {
        let rows = bom_rows(s.doc()?).into_iter().filter(|r| r.item.ends_with(" (floor)"));
        Ok(rows.map(|r| (r.level, r.item, (r.area_m2 * 1e3).round() / 1e3, r.view)).collect())
    }

    fn floor_row(item: &str, view: &str) -> (String, String, f64, String) {
        ("Level 1".into(), item.into(), 80.0, view.into())
    }

    #[test]
    fn a_floor_s_sheets_have_the_level_s_gross_area_once_however_many_bays_and_sections() -> R {
        let (mut s, ground, fd) = floor_house()?;
        floor_section(&mut s, ground, "A-A", Some(fd), &[FLOOR_3000])?;
        let want = [floor_row("GYP (floor)", "A-A"), floor_row("OSB (floor)", "A-A")];
        assert_eq!(floor_rows(&s)?, want);
        let rows = bom_rows(s.doc()?);
        let joists: Vec<&BomRow> = rows.iter().filter(|r| r.item.starts_with("JOIST")).collect();
        assert!(matches!(joists[..], [j] if j.count > 10 && j.each_mm == 0.0 && j.area_m2 == 0.0 && j.level == "Level 1"), "{rows:?}");
        let osb = rows.iter().find(|r| r.item == "OSB (floor)").ok_or("no OSB")?;
        assert_eq!((osb.count, osb.each_mm, osb.length_mm), (0, 0.0, 0.0));
        let r = s.execute("bomtable", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.ends_with(" items. Floor areas are gross: openings are not deducted.")), "{r}");

        // A second section, cutting the floor in two bays.
        floor_section(
            &mut s,
            ground,
            "B-B",
            Some(fd),
            &[("FLOOR", [200.0, 2700.0], [4900.0, 2700.0]), ("FLOOR", [5100.0, 2700.0], [9800.0, 2700.0])],
        )?;
        assert_eq!(floor_rows(&s)?, want);
        // A third with another build-up adds the layer only it has.
        let tiled = floor_detail(&mut s, "TD", &[("OSB", 250.0), ("TILE", 300.0)])?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        floor_section(&mut s, ground, "C-C", Some(tiled), &[("slab-1", [200.0, 2700.0], [9800.0, 2700.0])])?;
        let [gyp, osb] = want;
        assert_eq!(floor_rows(&s)?, [gyp, osb, floor_row("TILE (floor)", "C-C")]);
        let totals = level_totals(&bom_rows(s.doc()?));
        assert!(totals.iter().filter(|t| t.item.ends_with(" (floor)")).all(|t| close(t.area_m2, 80.0)), "{totals:?}");

        s.execute("sheetset", &json!({}))?;
        let check = s.execute("setcheck", &json!({}))?;
        let findings = check["findings"].as_array().ok_or("no findings")?;
        assert!(findings.iter().all(|f| f["kind"] != "outOfDate"), "{check}");
        Ok(())
    }

    #[test]
    fn a_floor_with_no_level_of_its_own_a_slope_and_a_roof_have_no_floor_row() -> R {
        let (mut s, ground, fd) = floor_house()?;
        let attic = ("FLOOR", [200.0, 5700.0], [9800.0, 5700.0]);
        let slope = ("FLOOR", [200.0, 2700.0], [9800.0, 2900.0]);
        let roof = ("ROOF", [200.0, 2700.0], [9800.0, 2700.0]);
        for (name, slab) in [("A-A", attic), ("B-B", slope), ("C-C", roof)] {
            let sec = floor_section(&mut s, ground, name, Some(fd), &[slab])?;
            let laid = assembly_lines(s.doc()?, sec)?;
            assert!(laid.iter().any(|r| r.bands > 0), "{name} is laid: {laid:?}");
        }
        // The floor stands in a section with no detail on it.
        floor_section(&mut s, ground, "D-D", None, &[FLOOR_3000])?;
        assert_eq!(floor_rows(&s)?, []);
        let r = s.execute("bomtable", &json!({}))?;
        // The roof has no outline in plan, and no note on gross areas.
        assert!(r["message"].as_str().is_some_and(|m| m.ends_with(&format!(" items. The roof in C-C has no area: {NO_OUTLINE}."))), "{r}");
        // A level at the attic floor with no closed walls has no area to give.
        add_level(&mut s, "Attic", 6000.0)?;
        assert_eq!(floor_rows(&s)?, []);
        Ok(())
    }

    type Slab = (&'static str, [f64; 2], [f64; 2]);
    /// A gable of 6 in 12 over x -200 to 10200, its ridge along y at x 5000, as A-A cuts it.
    const GABLE: [Slab; 2] = [("ROOF", [-200.0, 5000.0], [5000.0, 7600.0]), ("ROOF", [5000.0, 7600.0], [10200.0, 5000.0])];
    /// The ridge, as a section along it cuts it.
    const RIDGE: [Slab; 1] = [("ROOF", [0.0, 7600.0], [8000.0, 7600.0])];
    const ALONG_RIDGE: [[f64; 2]; 2] = [[5000.0, 0.0], [5000.0, 8000.0]];
    /// The gable's outline in plan, 10.4 by 8 m.
    const EAVES: [f64; 4] = [-200.0, 0.0, 10200.0, 8000.0];

    /// [`floor_house`] and the section detail `RD`: `GYPSUM` below, `ROOF-SHEATHING` above, a `RAFTER` repeat.
    fn roof_house() -> T<(Session, Id, Id)> {
        let (mut s, ground, _) = floor_house()?;
        let rd = floor_detail(&mut s, "RD", &[("GYPSUM", 13.0), ("ROOF-SHEATHING", 250.0)])?;
        repeat_on(&mut s, rd, "RAFTER")?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        Ok((s, ground, rd))
    }

    /// Draws the rectangle from (x0, y0) to (x1, y1) on `ROOF` in `plan`, then edits `back`.
    fn eaves(s: &mut Session, plan: Id, [x0, y0, x1, y1]: [f64; 4], back: Id) -> T<String> {
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        use_layer(s, "ROOF")?;
        let h = new_handle(s, "pline", json!({ "vertices": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "closed": true }))?;
        s.execute("editview", &json!({ "viewId": back.0 }))?;
        Ok(h)
    }

    /// The roof rows as (item, area to 0.001 m², view).
    fn roof_rows(s: &Session) -> T<Vec<(String, f64, String)>> {
        let rows = bom_rows(s.doc()?).into_iter().filter(|r| r.item.ends_with(" (roof)"));
        Ok(rows.map(|r| (r.item, (r.area_m2 * 1e3).round() / 1e3, r.view)).collect())
    }

    fn roof_of(area: f64, view: &str) -> [(String, f64, String); 2] {
        ["GYPSUM (roof)", "ROOF-SHEATHING (roof)"].map(|item| (item.to_owned(), area, view.to_owned()))
    }

    fn bom_message(s: &mut Session) -> T<String> {
        Ok(s.execute("bomtable", &json!({}))?["message"].as_str().ok_or("no message")?.to_owned())
    }

    #[test]
    fn a_gable_s_sheets_are_its_outline_over_the_cosine_of_its_slope_once_in_two_sections() -> R {
        let (mut s, ground, rd) = roof_house()?;
        eaves(&mut s, ground, EAVES, ground)?;
        floor_section(&mut s, ground, "A-A", Some(rd), &GABLE)?;
        // 10.4 × 8 = 83.2, times √(1 + 0.5²) = 1.118034.
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "A-A"));
        let rows = bom_rows(s.doc()?);
        let rafters: Vec<&BomRow> = rows.iter().filter(|r| r.item.starts_with("RAFTER")).collect();
        assert!(matches!(rafters[..], [r] if r.count > 10 && r.area_m2 == 0.0 && r.level == "First"), "{rows:?}");
        assert!(rows.iter().filter(|r| r.item.ends_with(" (roof)")).all(|r| r.level == "First" && r.count == 0), "{rows:?}");
        // Along the ridge the same roof is drawn level.
        floor_section_along(&mut s, ground, "B-B", ALONG_RIDGE, Some(rd), &RIDGE)?;
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "A-A"));
        let m = bom_message(&mut s)?;
        assert!(m.ends_with(" items. Floor and roof areas are gross: openings are not deducted."), "{m}");
        Ok(())
    }

    #[test]
    fn a_roof_outline_moved_and_turned_with_its_plan_or_drawn_on_two_plans_gives_the_same_area() -> R {
        let (mut s, ground, rd) = roof_house()?;
        floor_section(&mut s, ground, "A-A", Some(rd), &GABLE)?;
        let r = s.execute(
            "newoffsetplan",
            &json!({ "mode": "height", "fromViewId": ground.0, "floorElevationMm": 5700, "cutHeightMm": 0, "inferLines": false, "name": "Roof" }),
        )?;
        let roof = Id(r["viewId"].as_u64().ok_or("no id")?);
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(pv) = v
                && pv.id == roof
                && let Some(Placement::Plan { transform, .. }) = &mut pv.placement
            {
                // A quarter turn: the plan's (x, y) stands at (10000 - y, x).
                *transform = lamb_core::geometry::Transform2D { origin_x: 10000.0, origin_y: 0.0, rotation: std::f64::consts::FRAC_PI_2 };
            }
        }
        write_document(d, &doc)?;
        eaves(&mut s, roof, [0.0, -200.0, 8000.0, 10200.0], ground)?;
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "A-A"));
        // The ground plan draws the same outline too.
        eaves(&mut s, ground, EAVES, ground)?;
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "A-A"));
        Ok(())
    }

    #[test]
    fn a_roof_with_two_slopes_no_outline_or_two_outlines_has_no_row_and_the_message_says_why() -> R {
        let (mut s, ground, rd) = roof_house()?;
        floor_section(&mut s, ground, "Section A-A", Some(rd), &GABLE)?;
        let why = |s: &mut Session, reason: &str| -> R {
            assert_eq!(roof_rows(s)?, []);
            let m = bom_message(s)?;
            assert!(m.ends_with(&format!(" items. The roof in Section A-A has no area: {reason}.")), "{m}");
            Ok(())
        };
        why(&mut s, NO_OUTLINE)?;
        // One that stops 1.2 m short of the eave is not this roof's.
        let short = eaves(&mut s, ground, [-200.0, 0.0, 9000.0, 8000.0], ground)?;
        why(&mut s, NO_OUTLINE)?;
        s.execute("erase", &json!({ "handles": [short] }))?;
        eaves(&mut s, ground, EAVES, ground)?;
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "Section A-A"));
        // A second as wide where the section cuts it, and 1 m deeper.
        let deeper = eaves(&mut s, ground, [-200.0, 0.0, 10200.0, 9000.0], ground)?;
        why(&mut s, OUTLINES_DIFFER)?;
        s.execute("erase", &json!({ "handles": [deeper] }))?;
        assert_eq!(roof_rows(&s)?, roof_of(93.02, "Section A-A"));
        // A second section further along cuts it steeper.
        let steep = [("ROOF", [-200.0, 5000.0], [5000.0, 8900.0]), ("ROOF", [5000.0, 8900.0], [10200.0, 5000.0])];
        floor_section_along(&mut s, ground, "C-C", [[0.0, 6000.0], [10000.0, 6000.0]], Some(rd), &steep)?;
        why(&mut s, SLOPES_DIFFER)
    }

    #[test]
    fn a_roof_laid_from_two_details_has_no_row() -> R {
        let (mut s, ground, rd) = roof_house()?;
        eaves(&mut s, ground, EAVES, ground)?;
        floor_section(&mut s, ground, "A-A", Some(rd), &GABLE)?;
        let other = floor_detail(&mut s, "RE", &[("GYPSUM", 13.0), ("ROOF-SHEATHING", 250.0)])?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        floor_section_along(&mut s, ground, "B-B", ALONG_RIDGE, Some(other), &RIDGE)?;
        assert_eq!(roof_rows(&s)?, []);
        let m = bom_message(&mut s)?;
        assert!(m.ends_with(&format!(" items. The roof in A-A has no area: {DETAILS_DIFFER}.")), "{m}");
        Ok(())
    }

    #[test]
    fn a_flat_roof_has_its_outline_s_area() -> R {
        let (mut s, ground, rd) = roof_house()?;
        eaves(&mut s, ground, [0.0, 0.0, 10000.0, 8000.0], ground)?;
        floor_section(&mut s, ground, "A-A", Some(rd), &[("ROOF", [0.0, 5700.0], [10000.0, 5700.0])])?;
        assert_eq!(roof_rows(&s)?, roof_of(80.0, "A-A"));
        assert_eq!(floor_rows(&s)?, []);
        Ok(())
    }

    #[test]
    fn a_roof_s_sheets_are_ordered_in_their_stock_size_with_a_set_total() -> R {
        let (mut s, ground, rd) = roof_house()?;
        eaves(&mut s, ground, EAVES, ground)?;
        floor_section(&mut s, ground, "A-A", Some(rd), &GABLE)?;
        let r = s.execute("stocksize", &json!({ "layer": "ROOF-SHEATHING", "width": 1220, "height": 2440 }))?;
        // 93.02 m² in sheets of 2.9768: 31.2.
        assert!(r["message"].as_str().is_some_and(|m| m.starts_with("ROOF-SHEATHING (roof): order 32 × 1220×2440.")), "{r}");
        let sizes = read_document(s.doc()?)?.stock_sizes;
        let cells = sized_bom_table(&bom_rows(s.doc()?), &sizes, Point2 { x: 0.0, y: 0.0 }).cells;
        let of = cells.iter().filter(|r| r.get(1).is_some_and(|c| c.text == "ROOF-SHEATHING (roof)"));
        let ordered: Vec<(&str, &str)> = of.filter_map(|r| Some((r.first()?.text.as_str(), r.get(ORDER_COL)?.text.as_str()))).collect();
        assert_eq!(ordered, [("First", "32 × 1220×2440"), (SET_TOTAL, "32 × 1220×2440")]);
        Ok(())
    }

    #[test]
    fn a_level_run_tells_no_slope_only_when_a_crossing_section_draws_one() {
        let run = |view: usize, tilt: f64| RoofRun {
            view,
            span: (0.0, 1.0),
            width: 250.0,
            tilt,
            detail: Id(1),
            level: ("L".into(), 0.0),
            layers: Vec::new(),
        };
        // Sections 0 and 2 run one way, 1 the other.
        let slope = |runs: &[RoofRun]| roof_slope(&runs.iter().collect::<Vec<_>>(), |a, b| a % 2 != b % 2);
        assert_eq!(slope(&[run(0, 30.0), run(0, 30.05), run(1, 0.0)]).map(f64::round), Some(30.0));
        assert_eq!(slope(&[run(0, 30.0), run(0, 0.0)]), None, "a flat part beside a slope");
        assert_eq!(slope(&[run(0, 30.0), run(2, 0.0)]), None, "sections the same way");
        assert_eq!(slope(&[run(0, 30.0), run(1, 0.0), run(1, 30.0)]), Some(30.0), "a hip");
        assert_eq!(slope(&[run(0, 30.0), run(1, 40.0)]), None);
        assert_eq!(slope(&[run(0, 0.0), run(1, 0.0)]), Some(0.0), "flat both ways");
    }

    #[test]
    fn an_outline_s_arc_counts_in_its_area_and_two_wings_are_two_stretches() {
        let poly = |points: &[(f64, f64, f64)]| {
            let at = |&(x, y, _): &(f64, f64, f64)| Point2 { x, y };
            let to = points.iter().skip(1).chain(points.first());
            let segments = points.iter().zip(to).map(|(p, to)| PolySegment { to: at(to), bulge: p.2, corner_at_to: None }).collect();
            Polyline2 { start: points.first().map(at).unwrap_or(Point2 { x: 0.0, y: 0.0 }), segments, closed: true }
        };
        // A 2 m square with a half circle of radius 1 m on its right side, bulging out and then in.
        let half = std::f64::consts::FRAC_PI_2;
        for (bulge, area) in [(1.0, 4.0 + half), (-1.0, 4.0 - half)] {
            let square = poly(&[(0.0, 0.0, 0.0), (2000.0, 0.0, bulge), (2000.0, 2000.0, 0.0), (0.0, 2000.0, 0.0)]);
            assert!(close(outline_area_m2(&square), area), "{}", outline_area_m2(&square));
        }
        // A U open upwards, cut across its two wings.
        let u = [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (6.0, 9.0), (6.0, 3.0), (3.0, 3.0), (3.0, 9.0), (0.0, 9.0)].map(|(x, y)| (x, y, 0.0));
        let cut = VerticalBasis { origin_xy: Point2 { x: -1.0, y: 5.0 }, c_hat: Point2 { x: 1.0, y: 0.0 }, length_mm: 11.0, flipped: false };
        assert_eq!(crossed(&cut, &poly(&u)), [(1.0, 4.0), (7.0, 10.0)]);
    }

    #[test]
    fn a_floor_s_level_is_one_within_its_thickness_and_two_of_them_are_none() {
        let level = |id: u64, z: f64| Level {
            id: Id(id),
            name: format!("L{id}"),
            order: z,
            floor_elevation: authored_field(z, Id(0), Actor::User { user_id: "local".into() }, "2026-12-24T00:00:00Z"),
        };
        let area =
            |id: u64| FloorArea { level_id: Id(id), level: format!("L{id}"), plan: "P".into(), others: Vec::new(), gross_m2: 80.0, inside_m2: 70.0 };
        let levels = [level(1, 0.0), level(2, 3000.0), level(3, 2900.0)];
        let at = |areas: &[FloorArea], z: f64| floor_within(&levels, areas, z, 300.0).map(|a| a.level_id);
        assert_eq!(at(&[area(1), area(2)], 2850.0), Some(Id(2)), "the top");
        assert_eq!(at(&[area(1), area(2)], 3150.0), Some(Id(2)), "the underside");
        assert_eq!(at(&[area(1), area(2)], 2849.0), None);
        assert_eq!(at(&[area(1)], 2850.0), None, "no closed walls on it");
        assert_eq!(at(&[area(1), area(2), area(3)], 2850.0), None, "either of two");
    }

    #[test]
    fn a_level_s_floor_total_adds_its_floor_rows() {
        let row = |view: &str, area_m2: f64| BomRow {
            level: "L".into(),
            item: "OSB (floor)".into(),
            count: 0,
            each_mm: 0.0,
            length_mm: 0.0,
            area_m2,
            view: view.into(),
            plan: false,
        };
        let totals = level_totals(&[row("A-A", 60.0), row("B-B", 80.0), row("C-C", 70.0)]);
        assert_eq!(totals.iter().map(|t| t.area_m2).collect::<Vec<_>>(), [210.0]);
    }

    fn length_of(rows: &[BomRow], item: &str) -> f64 {
        rows.iter().filter(|r| r.item == item).map(|r| r.length_mm).sum()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    /// Makes `name` the current layer, creating it when the drawing has none of that name.
    fn use_layer(s: &mut Session, name: &str) -> R {
        if s.execute("layer.new", &json!({ "name": name, "current": true })).is_err() {
            s.execute("layer.current", &json!({ "name": name }))?;
        }
        Ok(())
    }

    /// A 4000 x 3000 room, 200 thick, on `Level 1`, whose detail has a `SHEATHING` band drawn as two
    /// face lines and `STUD` repeats.
    fn sheathed_room() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = sheathed_plan(&mut s, "Ground", "D1")?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        Ok((s, plan))
    }

    /// Adds to `s` the unplaced plan `name` of [`sheathed_room`], its detail named `detail_name`.
    fn sheathed_plan(s: &mut Session, name: &str, detail_name: &str) -> T<Id> {
        let plan = Id(s.execute("newplan", &json!({ "name": name }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": detail_name }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let r = line(s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        use_layer(s, "SHEATHING")?;
        line(s, [0.0, 20.0], [1000.0, 20.0])?;
        line(s, [0.0, 32.0], [1000.0, 32.0])?;
        use_layer(s, "GYP")?;
        line(s, [0.0, 200.0], [1000.0, 200.0])?;
        repeat_on(s, detail, "STUD")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        use_layer(s, "WALL-EXT")?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [3800, 200], [3800, 2800], [200, 2800]], "closed": true }))?;
        use_layer(s, "TAGS")?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2000.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        without_assembly(s)?;
        Ok(plan)
    }

    #[test]
    fn a_band_of_two_face_lines_runs_once_per_run_and_studs_still_count() -> R {
        let (s, plan) = sheathed_room()?;
        let d = s.doc()?;
        let runs = assembly_lines(d, plan)?;
        assert_eq!(runs.len(), 4);
        // Each run lays the band as two face lines, between the inner corners.
        let mut laid = 0.0;
        for r in &runs {
            let faces: Vec<f64> = r.lines[..r.bands].iter().filter(|l| l.layer == "SHEATHING").map(line_length).collect();
            assert_eq!(faces.len(), 2, "{r:?}");
            assert!(close(faces[0], faces[1]), "{faces:?}");
            laid += faces[0];
        }
        assert!(close(laid, 2.0 * 3600.0 + 2.0 * 2600.0), "{laid}");
        let rows = bom_rows(d);
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "SHEATHING".into(),
                count: 0,
                each_mm: 0.0,
                length_mm: laid,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{rows:?}"
        );
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "STUD".into(),
                count: copies(d, plan)?,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{rows:?}"
        );
        let cells = bom_table(&rows, Point2 { x: 0.0, y: 0.0 }).cells;
        let texts: Vec<Vec<&str>> = cells.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect()).collect();
        assert!(texts.contains(&vec!["Level 1", "SHEATHING", "", "", "12.4 m", "", "Ground"]), "{texts:?}");
        Ok(())
    }

    #[test]
    fn a_layer_s_longest_line_in_a_run_counts_once_and_repeat_lines_add_none() {
        let at =
            |x1: f64, layer: &str| AssemblyLine { from: Point2 { x: 0.0, y: 0.0 }, to: Point2 { x: x1, y: 0.0 }, layer: layer.to_owned(), arc: None };
        let r = RunAssembly {
            run: 0,
            detail: None,
            // Two separate bands on A, and a repeat copy on A past `bands`.
            lines: vec![at(100.0, "A"), at(300.0, "A"), at(200.0, "B"), at(900.0, "A")],
            bands: 3,
            copies: vec![1],
            face_band: false,
            skipped: None,
            conflict: None,
            face: None,
            hatches: Vec::new(),
            copy_hatches: Vec::new(),
        };
        assert_eq!(band_lengths(&r), HashMap::from([("A", 300.0), ("B", 200.0)]));
    }

    #[test]
    fn an_arc_line_s_length_is_its_radius_times_its_sweep_either_way_round() {
        let center = Point2 { x: 10.0, y: -5.0 };
        let arc = |ccw: bool| AssemblyLine {
            from: Point2 { x: 1010.0, y: -5.0 },
            to: Point2 { x: 10.0, y: 995.0 },
            layer: "A".to_owned(),
            arc: Some(lamb_core::derivation::assembly::ArcSpan { center, radius: 1000.0, ccw }),
        };
        assert!(close(line_length(&arc(true)), 500.0 * std::f64::consts::PI));
        assert!(close(line_length(&arc(false)), 1500.0 * std::f64::consts::PI));
    }

    #[test]
    fn an_arc_run_s_band_reads_its_arc_length() -> R {
        let (mut s, plan) = d_room()?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        let rows = bom_rows(s.doc()?);
        // Three straight runs between the inner corners, and the half circle at each layer's outer radius.
        let straight = 2800.0 + 2800.0 + 1800.0;
        let half = std::f64::consts::PI;
        assert!(close(length_of(&rows, "CLAD"), straight + half * 1120.0), "{rows:?}");
        assert!(close(length_of(&rows, "GYP"), straight + half * 1050.0), "{rows:?}");
        Ok(())
    }

    #[test]
    fn a_section_adds_no_length_and_keeps_its_counted_rows() -> R {
        let (mut s, sec, _) = window_section(true)?;
        add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 2000.0)?;
        let d = s.doc()?;
        let gyp = assembly_lines(d, sec)?.iter().flat_map(|r| r.lines[..r.bands].to_vec()).filter(|l| l.layer == "GYP").count();
        assert!(gyp > 0, "the section lays GYP bands");
        let rows = bom_rows(d);
        assert!(!rows.iter().any(|r| r.item == "GYP"), "{rows:?}");
        assert!(count_of(&rows, "STUD") > 0, "{rows:?}");
        assert!(rows.iter().all(|r| r.length_mm == 0.0), "{rows:?}");
        Ok(())
    }

    /// Adds a `STUD` band to the section detail `SD`, whose `STUD` is otherwise only a repeat.
    fn stud_band(s: &mut Session, sec: Id) -> R {
        let sd = view_named(s, "SD")?;
        s.execute("editview", &json!({ "viewId": sd.0 }))?;
        use_layer(s, "STUD")?;
        line(s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        Ok(())
    }

    /// [`sheathed_room`] with `Level 2` at 2700, and the section detail `WS` with a `STUD` band.
    fn walled_room() -> T<(Session, Id, Id)> {
        let (mut s, plan) = sheathed_room()?;
        add_level(&mut s, "Level 2", 2700.0)?;
        let ws = floor_detail(&mut s, "WS", &[("SHEATHING", 20.0), ("STUD", 160.0), ("GYP", 200.0)])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan, ws))
    }

    /// Section `name` through `plan` cutting one 200 mm wall in the `pieces` (z from, z to), each
    /// tagged `ws`, with a `WINDOW` line across each of `openings`; then edits `plan`.
    fn wall_section(s: &mut Session, plan: Id, name: &str, ws: Id, pieces: &[(f64, f64)], openings: &[(f64, f64)]) -> R {
        let r = s.execute(
            "newsectionline",
            &json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 1500}, "cutTo": {"x": 4000, "y": 1500} }),
        )?;
        let sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        use_layer(s, "WALL-EXT")?;
        for &(lo, hi) in pieces {
            for u in [0.0, 200.0] {
                line(s, [u, lo], [u, hi])?;
            }
        }
        use_layer(s, "WINDOW")?;
        for &(lo, hi) in openings {
            line(s, [100.0, lo], [100.0, hi])?;
        }
        let drawn: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": drawn, "role": "cut" }))?;
        use_layer(s, "TAGS")?;
        for &(lo, hi) in pieces {
            let z = (lo + hi) / 2.0;
            s.execute("outsidepoint", &json!({ "point": {"x": -1000, "y": z} }))?;
            s.execute("detailtag", &json!({ "detailViewId": ws.0, "tip": {"x": 0, "y": z}, "bubble": {"x": -800, "y": z} }))?;
        }
        without_assembly(s)?;
        let laid = assembly_lines(s.doc()?, sec)?;
        assert!(laid.len() == pieces.len() && laid.iter().all(|r| r.skipped.is_none() && r.bands > 0), "every piece is laid: {laid:?}");
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    /// BOMTABLE's total of `item` on Level 1 as (count, each, pieces to order), and its message.
    fn ordered(s: &mut Session, item: &str) -> T<(u64, f64, Option<u64>, String)> {
        let r = s.execute("bomtable", &json!({}))?;
        let t = r["totals"].as_array().and_then(|t| t.iter().find(|t| t["item"] == item && t["level"] == "Level 1")).ok_or("no total")?;
        let (count, each) = (t["count"].as_u64().ok_or("no count")?, t["eachMm"].as_f64().ok_or("no each")?);
        Ok((count, each, t["order"]["pieces"].as_u64(), r["message"].as_str().unwrap_or_default().to_owned()))
    }

    #[test]
    fn a_wall_cut_at_a_window_measures_from_its_lowest_piece_to_its_highest() -> R {
        let (mut s, plan, ws) = walled_room()?;
        s.execute("stocksize", &json!({ "layer": "STUD", "length": 3660 }))?;
        wall_section(&mut s, plan, "A-A", ws, &[(0.0, 900.0), (2100.0, 2440.0)], &[(900.0, 2100.0)])?;
        let (count, each, pieces, message) = ordered(&mut s, "STUD")?;
        assert!(close(each, 2440.0), "{each}");
        // One 2440 from a 3660 stick, where the 900 under the window would give four.
        assert_eq!((count, pieces), (copies(s.doc()?, plan)? as u64, Some(count)));
        assert!(!message.contains("no order number"), "{message}");
        // Two windows in one wall are still one wall.
        wall_section(&mut s, plan, "B-B", ws, &[(0.0, 500.0), (900.0, 1500.0), (2100.0, 2600.0)], &[(500.0, 900.0), (1500.0, 2100.0)])?;
        assert!(close(ordered(&mut s, "STUD")?.1, 2600.0));
        Ok(())
    }

    #[test]
    fn a_wall_open_at_its_foot_or_its_head_gives_no_stud_length() -> R {
        for (piece, opening) in [((2032.0, 2440.0), (0.0, 2032.0)), ((0.0, 900.0), (900.0, 2440.0))] {
            let (mut s, plan, ws) = walled_room()?;
            s.execute("stocksize", &json!({ "layer": "STUD", "length": 3660 }))?;
            wall_section(&mut s, plan, "A-A", ws, &[piece], &[opening])?;
            let (count, each, pieces, message) = ordered(&mut s, "STUD")?;
            assert!(count > 0 && each == 0.0 && pieces.is_none(), "{piece:?}: {each} {pieces:?}");
            assert!(message.contains(" Level 1 has no order number for STUD."), "{message}");
            // A whole wall elsewhere on the level gives it, however tall the pieces are.
            wall_section(&mut s, plan, "B-B", ws, &[(0.0, 2440.0)], &[])?;
            assert!(close(ordered(&mut s, "STUD")?.1, 2440.0));
        }
        Ok(())
    }

    #[test]
    fn a_member_laid_as_copies_takes_its_length_from_the_crossing_section_and_its_total_from_one_row() -> R {
        let (mut s, ground, _) = floor_house()?;
        let jd = floor_detail(&mut s, "JD", &[("OSB", 20.0), ("JOIST", 280.0), ("GYP", 300.0)])?;
        repeat_on(&mut s, jd, "JOIST")?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let joists = |s: &Session| -> T<Vec<(String, usize, f64)>> {
            Ok(bom_rows(s.doc()?).into_iter().filter(|r| r.item == "JOIST").map(|r| (r.view, r.count, r.each_mm.round())).collect())
        };
        floor_section(&mut s, ground, "A-A", Some(jd), &[FLOOR_3000])?;
        s.execute("stocksize", &json!({ "layer": "JOIST", "length": 10000 }))?;
        let one = joists(&s)?;
        assert!(matches!(&one[..], [(_, n, each)] if *n > 20 && *each == 0.0), "only end on: {one:?}");
        let (_, each, pieces, message) = ordered(&mut s, "JOIST")?;
        assert!(each == 0.0 && pieces.is_none() && message.contains(" Level 1 has no order number for JOIST."), "{message}");
        // One beside it, and one at 45 degrees, do not cross it.
        floor_section(&mut s, ground, "P-P", Some(jd), &[("FLOOR", [200.0, 2700.0], [5000.0, 2700.0])])?;
        floor_section_along(&mut s, ground, "Q-Q", [[0.0, 0.0], [8000.0, 8000.0]], Some(jd), &[("FLOOR", [200.0, 2700.0], [5000.0, 2700.0])])?;
        assert!(joists(&s)?.iter().all(|r| r.2 == 0.0), "{:?}", joists(&s)?);

        // The 8 m way: 200 to 7800.
        floor_section_along(&mut s, ground, "B-B", [[5000.0, 0.0], [5000.0, 8000.0]], Some(jd), &[("FLOOR", [200.0, 2700.0], [7800.0, 2700.0])])?;
        let rows = joists(&s)?;
        let of = |view: &str| rows.iter().find(|r| r.0 == view).map(|r| (r.1, r.2)).ok_or("no row");
        let (a, b) = (of("A-A")?, of("B-B")?);
        assert_eq!((a.1, b.1), (7600.0, 9600.0), "each the other's: {rows:?}");
        assert!(a.0 > b.0, "{rows:?}");
        let (count, each, pieces, _) = ordered(&mut s, "JOIST")?;
        assert_eq!((count, each.round(), pieces), (a.0 as u64, 7600.0, Some(a.0 as u64)), "A-A's row, count and length");
        Ok(())
    }

    #[test]
    fn a_floor_on_its_level_and_one_below_the_next_add_up_in_one_section_and_in_two() -> R {
        let own = ("FLOOR", [200.0, 0.0], [9800.0, 0.0]);
        let total = |s: &Session| -> T<Vec<f64>> {
            let totals = level_totals(&bom_rows(s.doc()?));
            Ok(totals.iter().filter(|t| t.item.ends_with(" (floor)")).map(|t| t.area_m2.round()).collect())
        };
        let (mut s, ground, fd) = floor_house()?;
        floor_section(&mut s, ground, "A-A", Some(fd), &[own, FLOOR_3000])?;
        assert_eq!(total(&s)?, [160.0, 160.0], "GYP and OSB: {:?}", floor_rows(&s)?);
        // The same two floors cut again add nothing.
        floor_section(&mut s, ground, "B-B", Some(fd), &[own, FLOOR_3000])?;
        assert_eq!(total(&s)?, [160.0, 160.0], "{:?}", floor_rows(&s)?);

        let (mut s, ground, fd) = floor_house()?;
        floor_section(&mut s, ground, "A-A", Some(fd), &[own])?;
        floor_section(&mut s, ground, "B-B", Some(fd), &[FLOOR_3000])?;
        let rows = floor_rows(&s)?;
        assert!(rows.len() == 4 && rows.iter().all(|r| r.0 == "Level 1" && r.2 == 80.0), "{rows:?}");
        assert_eq!(total(&s)?, [160.0, 160.0]);
        Ok(())
    }

    #[test]
    fn a_top_level_s_wall_areas_do_not_take_a_joist_s_length() -> R {
        let (mut s, plan) = sheathed_room()?;
        let ws = floor_detail(&mut s, "WS", &[("SHEATHING", 20.0), ("STUD", 160.0), ("GYP", 200.0)])?;
        let jd = floor_detail(&mut s, "JD", &[("OSB", 20.0), ("JOIST", 280.0), ("GYP", 300.0)])?;
        repeat_on(&mut s, jd, "JOIST")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let ceiling = ("FLOOR", [200.0, 2400.0], [3800.0, 2400.0]);
        floor_section(&mut s, plan, "A-A", Some(jd), &[ceiling])?;
        let area = |s: &Session| -> T<f64> {
            let rows = bom_rows(s.doc()?);
            Ok(rows.iter().find(|r| r.item == "SHEATHING" && r.plan).ok_or("no sheathing")?.area_m2)
        };
        assert_eq!(area(&s)?, 0.0, "a joist is no wall height");
        wall_section(&mut s, plan, "B-B", ws, &[(0.0, 2400.0)], &[])?;
        assert!(close(area(&s)?, 12.4 * 2.4), "{}", area(&s)?);
        Ok(())
    }

    #[test]
    fn a_plan_s_stud_row_takes_the_cut_length_a_section_measured_on_its_level() -> R {
        let (s, plan) = stud_room()?;
        let d = s.doc()?;
        let doc = read_document(d)?;
        let l1 = doc.levels.iter().find(|l| l.name == "Level 1");
        let members: HashSet<String> = ["STUD".to_owned()].into();
        let at =
            |y1: f64, layer: &str| AssemblyLine { from: Point2 { x: 0.0, y: 0.0 }, to: Point2 { x: 0.0, y: y1 }, layer: layer.to_owned(), arc: None };
        // As a section's runs on Level 1 would lay them: two runs, and one off every level.
        let mut cut = Cuts::new();
        add_cuts(&mut cut, l1, &[at(2440.0, "STUD"), at(38.0, "STUD"), at(3000.0, "SHEATHING")], &members);
        add_cuts(&mut cut, l1, &[at(2400.0, "STUD")], &members);
        add_cuts(&mut cut, None, &[at(9000.0, "STUD")], &members);
        assert_eq!(cut, HashMap::from([(("Level 1".to_owned(), "STUD".to_owned()), 2440.0), ((NO_LEVEL.to_owned(), "STUD".to_owned()), 9000.0)]));
        let rows = with_cuts(bom_rows(d), &cut);
        let stud = rows.iter().find(|r| r.item == "STUD" && r.view == "Ground").ok_or("no stud row")?;
        assert_eq!((stud.count, stud.each_mm), (copies(d, plan)?, 2440.0));
        assert!(rows.iter().filter(|r| r.item != "STUD").all(|r| r.each_mm == 0.0), "{rows:?}");
        let texts: Vec<Vec<String>> =
            bom_table(&rows, Point2 { x: 0.0, y: 0.0 }).cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect();
        assert!(texts.iter().any(|r| r[1] == "STUD" && r[3] == "2.44 m"), "{texts:?}");
        Ok(())
    }

    #[test]
    fn with_no_vertical_view_a_stud_has_no_cut_length_and_bomtable_says_so() -> R {
        let (mut s, _) = stud_room()?;
        let rows = bom_rows(s.doc()?);
        let stud = rows.iter().find(|r| r.item == "STUD").ok_or("no stud row")?;
        assert_eq!(stud.each_mm, 0.0);
        let out = s.execute("bomtable", &json!({}))?;
        let json_rows = out["rows"].as_array().ok_or("no rows")?;
        assert!(json_rows.iter().all(|r| r["eachMm"].as_f64() == Some(0.0)), "{out}");
        let texts: Vec<Vec<String>> = boms(&s)?[0].cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect();
        assert_eq!(texts[1].len(), 7);
        assert_eq!(texts[1][3], "Each");
        assert!(texts.iter().any(|r| r[1] == "STUD" && r[3].is_empty()), "{texts:?}");
        Ok(())
    }

    #[test]
    fn a_member_layer_with_a_band_has_its_count_and_length_on_one_row() -> R {
        let (mut s, plan) = stud_room()?;
        let detail = view_named(&s, "D1")?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "STUD" }))?;
        line(&mut s, [0.0, 30.0], [1000.0, 30.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let d = s.doc()?;
        let rows = bom_rows(d);
        let stud: Vec<&BomRow> = rows.iter().filter(|r| r.item == "STUD").collect();
        assert_eq!(stud.len(), 1, "{rows:?}");
        assert_eq!(stud[0].count, copies(d, plan)?);
        assert!(close(stud[0].length_mm, 16400.0), "{rows:?}");
        Ok(())
    }

    #[test]
    fn sheetset_brings_an_old_four_column_bom_up_to_the_length_column_once() -> R {
        let (mut s, _) = sheathed_room()?;
        s.execute("sheetset", &json!({}))?;
        let old = |at: Point2| {
            let row = vec!["Level 1".to_owned(), "STUD".to_owned(), "3".to_owned(), "Ground".to_owned()];
            schedule_table(BOM_TITLE, &["Level", "Item", "Count", "View"], &[30.0, 45.0, 15.0, 45.0], &[row], at)
        };
        write_table(s.doc_mut()?, DEFAULT_LAYOUT, BOM_TITLE, Some(Point2 { x: 50.0, y: 100.0 }), &old)?;
        let n = undo_len(&s)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let t = boms(&s)?;
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Level", "Item", "Count", "Each", "Length", "Area", "View"]);
        assert_eq!((t[0].insert.x, t[0].insert.y, t[0].col_widths.clone()), (50.0, 100.0, COL_WIDTHS.to_vec()), "it stays where it stood");
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "a rerun adds no undo step");
        Ok(())
    }

    #[test]
    fn a_band_s_area_is_its_length_times_the_storey_height_and_an_unmeasured_top_level_has_none() -> R {
        let (mut s, plan) = sheathed_room()?;
        let l2 = add_level(&mut s, "Level 2", 3000.0)?;
        let r = s.execute("duplicateview", &json!({ "viewId": plan.0, "name": "Upper" }))?;
        place(&mut s, Id(r["viewId"].as_u64().ok_or("no id")?), l2)?;
        let rows = bom_rows(s.doc()?);
        let sheathing = |level: &str| rows.iter().find(|r| r.item == "SHEATHING" && r.level == level).map(|r| (r.length_mm, r.area_m2));
        let (len1, area1) = sheathing("Level 1").ok_or("no Level 1 sheathing")?;
        assert!(close(len1, 12400.0) && close(area1, 37.2), "12.4 m x 3 m: {rows:?}");
        assert_eq!(sheathing("Level 2"), Some((12400.0, 0.0)), "the top level, no section on it: its length, no area: {rows:?}");
        assert!(rows.iter().filter(|r| r.item == "STUD").all(|r| r.area_m2 == 0.0), "members have no area: {rows:?}");
        let texts: Vec<Vec<String>> =
            bom_table(&rows, Point2 { x: 0.0, y: 0.0 }).cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect();
        assert_eq!(texts[1].len(), 7);
        assert_eq!(texts[1][5], "Area");
        let row = |cells: [&str; 7]| cells.map(str::to_owned).to_vec();
        assert!(texts.contains(&row(["Level 1", "SHEATHING", "", "", "12.4 m", "37.2 m²", "Ground"])), "{texts:?}");
        assert!(texts.contains(&row(["Level 2", "SHEATHING", "", "", "12.4 m", "", "Upper"])), "{texts:?}");
        let out = s.execute("bomtable", &json!({}))?;
        let rows = out["rows"].as_array().ok_or("no rows")?;
        let area = |level: &str| rows.iter().find(|r| r["item"] == "SHEATHING" && r["level"] == level).and_then(|r| r["areaM2"].as_f64());
        assert!(area("Level 1").is_some_and(|a| close(a, 37.2)), "{out}");
        assert_eq!(area("Level 2"), Some(0.0), "{out}");
        Ok(())
    }

    #[test]
    fn a_top_level_band_takes_its_area_from_the_tallest_cut_on_its_level() {
        let row = |level: &str, item: &str, length_mm: f64, area_m2: f64| BomRow {
            level: level.to_owned(),
            item: item.to_owned(),
            count: 0,
            each_mm: 0.0,
            length_mm,
            area_m2,
            view: "P".to_owned(),
            plan: true,
        };
        let key = |level: &str, layer: &str| (level.to_owned(), layer.to_owned());
        let cut: Cuts = HashMap::from([(key("Top", "STUD"), 2400.0), (key("Top", "JOIST"), 2600.0), (key("Lower", "STUD"), 2700.0)]);
        let top: HashSet<String> = ["Top".to_owned(), "Unmeasured".to_owned()].into();
        let rows = vec![
            row("Top", "SHEATHING", 10000.0, 0.0),
            row("Top", "STUD", 0.0, 0.0),
            row("Lower", "SHEATHING", 10000.0, 0.0),
            row("Lower", "OSB", 10000.0, 27.0),
            row("Unmeasured", "SHEATHING", 10000.0, 0.0),
        ];
        let got = top_level_areas(rows.clone(), &top, &cut);
        assert!(close(got[0].area_m2, 26.0), "the tallest cut on the level, of any layer: {got:?}");
        assert_eq!(got[1..], rows[1..], "a member row, a lower level and an unmeasured top level are untouched");
    }

    #[test]
    fn a_section_on_the_only_level_gives_its_bands_an_area() -> R {
        let (mut s, sec, _) = window_section(true)?;
        stud_band(&mut s, sec)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        let plan = sheathed_plan(&mut s, "Upper", "D1")?;
        place(&mut s, plan, l1)?;
        let d = s.doc()?;
        // The wall over and under the window, 0 to 3000.
        let tallest = 3000.0;
        let rows = bom_rows(d);
        let band = rows.iter().find(|r| r.item == "SHEATHING" && r.level == "Level 1").ok_or("no sheathing")?;
        assert!(close(band.length_mm, 12400.0), "{rows:?}");
        assert!(close(band.area_m2, band.length_mm * tallest / 1e6), "{tallest}: {rows:?}");
        Ok(())
    }

    #[test]
    fn a_level_s_stud_total_counts_the_plan_not_the_section_too_and_takes_the_section_s_cut() -> R {
        let (mut s, sec, _) = window_section(true)?;
        stud_band(&mut s, sec)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        let plan = sheathed_plan(&mut s, "Upper", "D1")?;
        place(&mut s, plan, l1)?;
        let d = s.doc()?;
        let tallest = 3000.0;
        let rows = bom_rows(d);
        let studs: Vec<&BomRow> = rows.iter().filter(|r| r.item == "STUD" && r.level == "Level 1").collect();
        assert!(studs.iter().any(|r| r.plan) && studs.iter().any(|r| !r.plan), "a plan row and a section row: {rows:?}");
        let n = copies(d, plan)?;
        let totals = level_totals(&rows);
        let stud = totals.iter().find(|t| t.item == "STUD" && t.level == "Level 1").ok_or("no stud total")?;
        assert_eq!((stud.count, stud.view.as_str(), stud.plan), (n, "", true), "{totals:?}");
        assert!(close(stud.each_mm, tallest), "{tallest}: {stud:?}");
        let texts: Vec<Vec<String>> =
            bom_table(&rows, Point2 { x: 0.0, y: 0.0 }).cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect();
        let at = texts.iter().position(|r| r[0] == "Level 1 total" && r[1] == "STUD").ok_or("no total row")?;
        assert_eq!(texts[at][2], n.to_string());
        assert_eq!(texts[at][6], "");
        assert!(texts[at + 1..].iter().all(|r| r[0].ends_with("total")), "after Level 1's rows: {texts:?}");
        let out = s.execute("bomtable", &json!({}))?;
        let sum: u64 = out["totals"].as_array().ok_or("no totals")?.iter().filter_map(|t| t["count"].as_u64()).sum();
        let rows_n = out["rows"].as_array().ok_or("no rows")?.len();
        assert_eq!(out["message"], format!("Framing BOM on \"A601\": {rows_n} rows, {sum} items."));
        assert!(sum < out["rows"].as_array().ok_or("no rows")?.iter().filter_map(|r| r["count"].as_u64()).sum::<u64>(), "{out}");
        Ok(())
    }

    #[test]
    fn totals_take_the_larger_section_count_with_no_plan_and_singletons_get_no_table_row() {
        let row = |level: &str, item: &str, count: usize, each_mm: f64, view: &str, plan: bool| BomRow {
            level: level.to_owned(),
            item: item.to_owned(),
            count,
            each_mm,
            length_mm: 0.0,
            area_m2: 0.0,
            view: view.to_owned(),
            plan,
        };
        let rows = vec![
            row("Level 1", "STUD", 6, 2400.0, "A-A", false),
            row("Level 1", "STUD", 9, 2440.0, "B-B", false),
            row("Level 1", "JOIST", 4, 0.0, "A-A", false),
            row("Level 2", "STUD", 20, 2700.0, "Upper", true),
            row("Level 2", "STUD", 3, 2700.0, "C-C", false),
        ];
        let got: Vec<(String, String, usize, f64, bool)> =
            level_totals(&rows).into_iter().map(|t| (t.level, t.item, t.count, t.each_mm, t.plan)).collect();
        assert_eq!(
            got,
            [
                ("Level 1".to_owned(), "STUD".to_owned(), 9, 2440.0, false),
                ("Level 1".to_owned(), "JOIST".to_owned(), 4, 0.0, false),
                ("Level 2".to_owned(), "STUD".to_owned(), 20, 2700.0, true),
            ]
        );
        let texts: Vec<Vec<String>> =
            bom_table(&rows, Point2 { x: 0.0, y: 0.0 }).cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect();
        let firsts: Vec<(&str, &str)> = texts[2..].iter().map(|r| (r[0].as_str(), r[1].as_str())).collect();
        assert_eq!(
            firsts,
            [
                ("Level 1", "STUD"),
                ("Level 1", "STUD"),
                ("Level 1", "JOIST"),
                ("Level 1 total", "STUD"),
                ("Level 2", "STUD"),
                ("Level 2", "STUD"),
                ("Level 2 total", "STUD"),
            ],
            "{texts:?}"
        );
        assert_eq!(texts[5], ["Level 1 total", "STUD", "9", "2.44 m", "", "", ""]);
        assert_eq!(texts[8], ["Level 2 total", "STUD", "20", "2.70 m", "", "", ""]);
    }

    #[test]
    fn the_storey_height_is_taken_by_elevation_not_by_order() -> R {
        let (mut s, _) = sheathed_room()?;
        // sheathed_room's Level 1 is at 0 with order 0; the next floor up by elevation is 2700,
        // though its order puts it after the 6000 one.
        add_level_ordered(&mut s, "Roof", 6000.0, 1.0)?;
        add_level_ordered(&mut s, "Level 2", 2700.0, 2.0)?;
        let doc = read_document(s.doc()?)?;
        let level = |name: &str| doc.levels.iter().find(|l| l.name == name).ok_or("no level");
        assert_eq!(storey_height(&doc.levels, level("Level 2")?), Some(3300.0));
        assert_eq!(storey_height(&doc.levels, level("Roof")?), None);
        let rows = bom_rows(s.doc()?);
        let area = rows.iter().find(|r| r.item == "SHEATHING").map(|r| r.area_m2).ok_or("no sheathing")?;
        assert!(close(area, 12.4 * 2.7), "{rows:?}");
        Ok(())
    }

    #[test]
    fn bomtable_returns_each_row_s_length() -> R {
        let (mut s, _) = sheathed_room()?;
        let r = s.execute("bomtable", &json!({}))?;
        let rows = r["rows"].as_array().ok_or("no rows")?;
        let of = |item: &str| rows.iter().find(|r| r["item"] == item).map(|r| (r["count"].as_u64(), r["lengthMm"].as_f64()));
        assert_eq!(of("SHEATHING"), Some((Some(0), Some(12400.0))), "{r}");
        assert_eq!(of("STUD").and_then(|c| c.1), Some(0.0), "{r}");
        Ok(())
    }

    fn count_of(rows: &[BomRow], item: &str) -> usize {
        rows.iter().filter(|r| r.item == item).map(|r| r.count).sum()
    }

    fn view_named(s: &Session, name: &str) -> T<Id> {
        Ok(read_document(s.doc()?)?.views.iter().find(|v| v.name() == name).ok_or("no such view")?.id())
    }

    /// Runs `cmd` and returns the hex handle of the one entity it added to the edited block.
    pub(crate) fn new_handle(s: &mut Session, cmd: &str, p: Value) -> T<String> {
        let all = |s: &Session| -> T<Vec<cadcraft_doc::Handle>> {
            let d = s.doc()?;
            Ok(d.blocks.values().flat_map(|b| b.entities.iter().map(|e| e.handle)).collect())
        };
        let before = all(s)?;
        s.execute(cmd, &p)?;
        let h = all(s)?.into_iter().find(|h| !before.contains(h)).ok_or("nothing added")?;
        Ok(format!("{:X}", h.0))
    }

    fn copies(d: &Drawing, plan: Id) -> T<usize> {
        Ok(assembly_lines(d, plan)?.iter().map(|r| r.copies.len()).sum())
    }

    #[test]
    fn a_stud_repeat_counts_one_stud_per_copy_on_the_plan_s_level() -> R {
        let (s, plan) = stud_room()?;
        let d = s.doc()?;
        let n = copies(d, plan)?;
        assert!(n > 10, "studs laid round the room: {n}");
        let rows = bom_rows(d);
        let studs: Vec<&BomRow> = rows.iter().filter(|r| r.item == "STUD").collect();
        assert_eq!(
            studs,
            [&BomRow {
                level: "Level 1".into(),
                item: "STUD".into(),
                count: n,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }]
        );
        Ok(())
    }

    #[test]
    fn a_placed_termination_is_one_end_row_per_free_end() -> R {
        let (mut s, plan, jd) = gap_room()?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 2000, "y": 100}, "bubble": {"x": 1500, "y": -400} }))?;
        let rows = bom_rows(s.doc()?);
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "JD (end)".into(),
                count: 2,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{rows:?}"
        );
        assert!(!rows.iter().any(|r| r.item.ends_with("(jamb)")), "{rows:?}");
        Ok(())
    }

    #[test]
    fn jamb_and_corner_details_add_their_own_rows() -> R {
        let (mut s, plan) = window_room(false, true)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        let bridges = opening_assembly(s.doc()?, plan)?.iter().filter(|o| !o.lines.is_empty()).count();
        assert_eq!(bridges, 1);
        let rows = bom_rows(s.doc()?);
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "JD (jamb)".into(),
                count: 2,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{rows:?}"
        );
        // One corner tag spreads to all four corners of the room.
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 4000.0))?;
        let rows = bom_rows(s.doc()?);
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "CD (corner)".into(),
                count: 4,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{rows:?}"
        );
        Ok(())
    }

    #[test]
    fn two_placed_plans_count_under_their_levels_and_a_floating_one_adds_none() -> R {
        let (mut s, plan) = stud_room()?;
        let l2 = add_level(&mut s, "Level 2", 3000.0)?;
        let r = s.execute("duplicateview", &json!({ "viewId": plan.0, "name": "Upper" }))?;
        let upper = Id(r["viewId"].as_u64().ok_or("no id")?);
        place(&mut s, upper, l2)?;
        let r = s.execute("duplicateview", &json!({ "viewId": plan.0, "name": "Loose" }))?;
        let loose = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert!(copies(s.doc()?, loose)? > 0, "the floating copy lays studs too");
        {
            let d = s.doc_mut()?;
            let mut doc = read_document(d)?;
            for v in &mut doc.views {
                if let AnyView::Plan(pv) = v
                    && pv.id == loose
                {
                    pv.placement = None;
                }
            }
            write_document(d, &doc)?;
        }
        let n = copies(s.doc()?, plan)?;
        let rows = bom_rows(s.doc()?);
        let got: Vec<(&str, &str, usize, &str)> =
            rows.iter().filter(|r| r.item == "STUD").map(|r| (r.level.as_str(), r.item.as_str(), r.count, r.view.as_str())).collect();
        assert_eq!(got, [("Level 1", "STUD", n, "Ground"), ("Level 2", "STUD", copies(s.doc()?, upper)?, "Upper")]);
        let clad: Vec<(&str, f64, &str)> =
            rows.iter().filter(|r| r.item == "CLAD").map(|r| (r.level.as_str(), r.length_mm, r.view.as_str())).collect();
        assert_eq!(clad, [("Level 1", 16400.0, "Ground"), ("Level 2", 16400.0, "Upper")], "each level its own row");
        Ok(())
    }

    #[test]
    fn studs_drawn_in_a_corner_detail_count_with_the_run_copies() -> R {
        let (mut s, plan) = stud_room()?;
        // One corner tag spreads to all four corners of the room.
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        draw_rect(&mut s, cd, "STUD", (-100.0, 50.0), (-62.0, 140.0), plan)?;
        draw_rect(&mut s, cd, "STUD", (-50.0, 50.0), (-12.0, 140.0), plan)?;
        let d = s.doc()?;
        assert!(corner_assembly(d, plan)?.iter().all(|c| c.skipped.is_none()), "{:?}", corner_assembly(d, plan)?);
        let n = copies(d, plan)?;
        let rows = bom_rows(d);
        assert!(
            rows.contains(&BomRow {
                level: "Level 1".into(),
                item: "STUD".into(),
                // Two rectangles a corner. Its reference, drawn on STUD too, is laid as a face of that
                // layer (LAMB T809) and is no member (LAMB T816).
                count: n + 2 * 4,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: "Ground".into(),
                plan: true
            }),
            "{n}: {rows:?}"
        );
        assert_eq!(count_of(&rows, "CD (corner)"), 4, "{rows:?}");
        Ok(())
    }

    #[test]
    fn two_studs_touching_a_corner_detail_s_drawn_reference_are_two_members() -> R {
        let (mut s, plan) = stud_room()?;
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        s.execute("layer.current", &json!({ "name": "STUD" }))?;
        // One from the far end of each arm of the reference (-1000,0) → (0,0) → (0,1000).
        line(&mut s, [-1000.0, 0.0], [-1000.0, 200.0])?;
        line(&mut s, [0.0, 1000.0], [-200.0, 1000.0])?;
        relayer_reference(&mut s, cd, "STUD")?;
        let d = s.doc()?;
        let corners = corner_assembly(d, plan)?;
        assert!(corners.len() == 4 && corners.iter().all(|c| c.skipped.is_none() && c.faces == 2), "{corners:?}");
        let rows = bom_rows(d);
        assert_eq!(count_of(&rows, "STUD"), copies(d, plan)? + 2 * 4, "{rows:?}");
        Ok(())
    }

    /// The BOM of `s` as it is, then with `detail`'s reference moved onto STUD, a layer it draws studs on.
    fn rows_before_and_after(s: &mut Session, detail: Id) -> T<(Vec<BomRow>, Vec<BomRow>)> {
        let before = bom_rows(s.doc()?);
        relayer_reference(s, detail, "STUD")?;
        Ok((before, bom_rows(s.doc()?)))
    }

    #[test]
    fn a_jamb_and_an_end_detail_s_reference_on_stud_changes_no_row() -> R {
        let (mut s, plan) = window_room(false, true)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        let (d1, jd) = (view_named(&s, "D1")?, view_named(&s, "JD")?);
        repeat_on(&mut s, d1, "STUD")?;
        draw_rect(&mut s, jd, "STUD", (-48.0, 50.0), (-10.0, 150.0), plan)?;
        let n = copies(s.doc()?, plan)?;
        let (before, after) = rows_before_and_after(&mut s, jd)?;
        assert!(opening_assembly(s.doc()?, plan)?.iter().all(|o| o.faces == 2 && o.member_lines().len() + 4 == o.lines.len()));
        assert_eq!(count_of(&after, "STUD"), n + 2, "{after:?}");
        assert_eq!(after, before);

        let (mut s, plan, jd) = gap_room()?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 2000, "y": 100}, "bubble": {"x": 1500, "y": -400} }))?;
        let d1 = view_named(&s, "D1")?;
        repeat_on(&mut s, d1, "STUD")?;
        draw_rect(&mut s, jd, "STUD", (-48.0, 50.0), (-10.0, 150.0), plan)?;
        let n = copies(s.doc()?, plan)?;
        let (before, after) = rows_before_and_after(&mut s, jd)?;
        assert!(end_assembly(s.doc()?, plan)?.iter().all(|e| e.faces == 2));
        assert_eq!(count_of(&after, "STUD"), n + 2, "{after:?}");
        assert_eq!(after, before);
        Ok(())
    }

    #[test]
    fn a_head_detail_s_long_reference_on_stud_is_not_the_section_s_longest_stud() -> R {
        let (mut s, sec, _) = window_section(true)?;
        add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 2000.0)?;
        let head = view_named(&s, "H")?;
        draw_rect(&mut s, head, "STUD", (-48.0, 50.0), (-10.0, 150.0), sec)?;
        let (before, after) = rows_before_and_after(&mut s, head)?;
        // The reference's arm is 1000 long; the wall over the window is 900 high.
        assert!(opening_assembly(s.doc()?, sec)?.iter().any(|o| o.faces == 2 && o.lines.iter().any(|l| close(line_length(l), 1000.0))));
        assert!(after.iter().any(|r| r.item == "STUD") && after.iter().all(|r| r.each_mm == 0.0), "{after:?}");
        assert_eq!(after, before);
        Ok(())
    }

    #[test]
    fn a_jamb_stud_counts_at_both_jambs_and_sheathing_lines_are_not_members() -> R {
        let (mut s, plan) = window_room(false, true)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        place(&mut s, plan, l1)?;
        let (d1, jd) = (view_named(&s, "D1")?, view_named(&s, "JD")?);
        repeat_on(&mut s, d1, "STUD")?;
        draw_rect(&mut s, jd, "STUD", (-48.0, 50.0), (-10.0, 150.0), plan)?;
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 4000.0))?;
        let d = s.doc()?;
        let n = copies(d, plan)?;
        let rows = bom_rows(d);
        assert_eq!(count_of(&rows, "STUD"), n + 2, "{n}: {rows:?}");
        assert_eq!(count_of(&rows, "JD (jamb)"), 2, "{rows:?}");
        assert_eq!(count_of(&rows, "CD (corner)"), 4, "{rows:?}");
        for layer in ["CRN-A", "CRN-B", "JAMB", "GYP", "CLAD"] {
            assert_eq!(count_of(&rows, layer), 0, "{layer}: {rows:?}");
        }
        Ok(())
    }

    #[test]
    fn a_section_s_head_detail_counts_its_joist_at_the_level_under_its_mid_point() -> R {
        let (mut s, sec, _) = window_section(true)?;
        add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 2000.0)?;
        // JOIST is a member layer only through this detail's repeat: no view lays a copy of it.
        let r = s.execute("newdetail", &json!({ "name": "R" }))?;
        let repeated = Id(r["viewId"].as_u64().ok_or("no id")?);
        repeat_on(&mut s, repeated, "JOIST")?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let head = view_named(&s, "H")?;
        let block = s.doc()?.block(&view_block_name(head)).ok_or("no H block")?;
        let handle = block.entities.iter().find(|e| e.common.layer == "HEAD").ok_or("no HEAD line")?.handle;
        s.doc_mut()?.modify_entity(handle, |e| e.common.layer = "JOIST".to_owned())?;
        let rows = bom_rows(s.doc()?);
        let got: Vec<(&str, usize)> = rows.iter().filter(|r| r.item == "JOIST").map(|r| (r.level.as_str(), r.count)).collect();
        assert_eq!(got, [("Level 2", 1)], "{rows:?}");
        assert_eq!(count_of(&rows, "H (jamb)"), 1, "{rows:?}");
        assert_eq!(count_of(&rows, "SILL"), 0, "{rows:?}");
        Ok(())
    }

    #[test]
    fn a_section_wall_top_s_termination_is_one_end_row_at_the_level_under_its_mid_point() -> R {
        let (mut s, sec, t) = free_wall_section()?;
        add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 2000.0)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("detailtag", &json!({ "detailViewId": t.0, "corner": true, "tip": {"x": 150, "y": 2700}, "bubble": {"x": 1500, "y": 3200} }))?;
        let rows = bom_rows(s.doc()?);
        let got: Vec<(&str, usize)> = rows.iter().filter(|r| r.item == "T (end)").map(|r| (r.level.as_str(), r.count)).collect();
        assert_eq!(got, [("Level 2", 1)], "{rows:?}");
        Ok(())
    }

    #[test]
    fn members_group_into_connected_components_per_layer() {
        let at = |x0: f64, y0: f64, x1: f64, y1: f64, layer: &str| AssemblyLine {
            from: Point2 { x: x0, y: y0 },
            to: Point2 { x: x1, y: y1 },
            layer: layer.to_owned(),
            arc: None,
        };
        let members: HashSet<String> = ["A".to_owned(), "B".to_owned()].into();
        let lines = [
            // A chain joined out of order, its ends either way round.
            at(0.0, 0.0, 10.0, 0.0, "A"),
            at(20.0, 0.0, 30.0, 0.0, "A"),
            at(20.0, 0.0, 10.0, 0.0, "A"),
            // A lone line.
            at(0.0, 50.0, 10.0, 50.0, "A"),
            // Touches A's chain, but on another layer.
            at(0.0, 0.0, 0.0, 9.0, "B"),
            // Not a member layer.
            at(0.0, 0.0, 0.0, -9.0, "C"),
        ];
        let got = member_counts(&lines, &members);
        assert_eq!(got, HashMap::from([("A", 2), ("B", 1)]));
    }

    /// The four sides of a rectangle on `STUD`, then its two diagonals when `crossed`.
    fn stud((x0, y0): (f64, f64), (x1, y1): (f64, f64), crossed: bool) -> Vec<AssemblyLine> {
        let mut sides = vec![((x0, y0), (x1, y0)), ((x1, y0), (x1, y1)), ((x1, y1), (x0, y1)), ((x0, y1), (x0, y0))];
        if crossed {
            sides.extend([((x0, y0), (x1, y1)), ((x1, y0), (x0, y1))]);
        }
        let at = |(x, y): (f64, f64)| Point2 { x, y };
        sides.into_iter().map(|(a, b)| AssemblyLine { from: at(a), to: at(b), layer: "STUD".into(), arc: None }).collect()
    }

    fn studs_in(lines: &[AssemblyLine]) -> usize {
        member_counts(lines, &["STUD".to_owned()].into()).get("STUD").copied().unwrap_or(0)
    }

    #[test]
    fn touching_studs_each_count_and_a_crossed_one_counts_once() {
        for crossed in [false, true] {
            // Two under one laid flat across them: ends meet at two corners, the rest mid-side.
            let corner =
                [stud((0.0, 0.0), (38.0, 140.0), crossed), stud((102.0, 0.0), (140.0, 140.0), crossed), stud((0.0, 140.0), (140.0, 178.0), crossed)]
                    .concat();
            assert_eq!(studs_in(&corner), 3, "crossed: {crossed}");
            let mut pair = [stud((0.0, 0.0), (38.0, 140.0), crossed), stud((38.0, 0.0), (76.0, 140.0), crossed)].concat();
            assert_eq!(studs_in(&pair), 2, "shared side drawn twice, crossed: {crossed}");
            pair.remove(1);
            assert_eq!(studs_in(&pair), 2, "shared side drawn once, crossed: {crossed}");
            let square = [stud((0.0, 0.0), (89.0, 89.0), crossed), stud((89.0, 0.0), (178.0, 89.0), crossed)].concat();
            assert_eq!(studs_in(&square), 2, "crossed: {crossed}");
            let corners = [stud((0.0, 0.0), (38.0, 140.0), crossed), stud((38.0, 140.0), (76.0, 280.0), crossed)].concat();
            assert_eq!(studs_in(&corners), 2, "sharing one point, crossed: {crossed}");
            assert_eq!(studs_in(&stud((0.0, 0.0), (38.0, 140.0), crossed)), 1);
            let apart = [stud((0.0, 0.0), (38.0, 140.0), crossed), stud((20.0, 50.0), (200.0, 90.0), crossed)].concat();
            assert_eq!(studs_in(&apart), 2, "overlapping mid-line, crossed: {crossed}");
        }
        assert_eq!(studs_in(&stud((0.0, 0.0), (38.0, 140.0), true)[..5]), 1, "one diagonal");
        assert_eq!(studs_in(&stud((0.0, 0.0), (38.0, 140.0), false)[..1]), 1, "a lone line");
        // A member cut on the slant, with its cross.
        let mut slant = stud((0.0, 0.0), (38.0, 140.0), true);
        for p in slant.iter_mut().flat_map(|l| [&mut l.from, &mut l.to]) {
            p.y += p.x / 2.0;
        }
        assert_eq!(studs_in(&slant), 1, "a slanted outline");
    }

    #[test]
    fn a_face_drawn_through_a_tee_is_shared_by_its_two_walls_and_a_return_adds_nothing() {
        let p = |x: f64, y: f64| Point2 { x, y };
        let l = |a: Point2, b: Point2| AssemblyLine { from: a, to: b, layer: "GYP".into(), arc: None };
        let node = p(0.0, 0.0);
        let far = [p(1000.0, 0.0), p(-1000.0, 0.0), p(0.0, 1000.0)];
        let on = || LinkAnchor { entity_id: Id(1), segment_index: 0, segment_param: 0.0 };
        let face = || RunFace { from: on(), to: on() };
        let wall = |&to: &Point2| WallRun { view_id: Id(1), faces: [face(), face()], width: 200.0, centreline: RunCurve::Line { from: node, to } };
        let runs = far.iter().map(wall).collect();
        let graph = WallGraph { runs, junctions: Vec::new(), free_ends: Vec::new(), bridges: Vec::new() };
        let arms: Vec<Arm> = (0..3).filter_map(|i| arm_at(&graph, (i, RunEnd::Start))).collect();
        let lines = [
            l(p(-400.0, -90.0), p(300.0, -90.0)),
            l(p(-400.0, 90.0), p(-50.0, 90.0)),
            l(p(50.0, 90.0), p(300.0, 90.0)),
            l(p(50.0, 90.0), p(50.0, 500.0)),
        ];
        let covered = |lines: &[AssemblyLine], arms: &[Arm], bands: &HashSet<String>| {
            let mut covers = Covers::new();
            cover_placed(&mut covers, &graph, lines, arms, bands);
            // A second detail over the same part of the walls adds nothing.
            cover_placed(&mut covers, &graph, lines, arms, bands);
            covers.into_values().map(Cover::length).sum::<f64>()
        };
        let bands: HashSet<String> = ["GYP".to_owned()].into();
        assert!(close(covered(&lines, &arms, &bands), 700.0 + 410.0));
        assert!(close(covered(&lines[3..], &arms[..1], &bands), 0.0));
        assert!(close(covered(&lines, &arms, &HashSet::new()), 0.0));
    }

    /// Draws in the detail `name` a `SHEATHING` band along `lines`, two face lines of a 12 mm sheet each.
    fn sheathe(s: &mut Session, name: &str, lines: &[[[f64; 2]; 2]], plan: Id) -> R {
        let id = view_named(s, name)?;
        s.execute("editview", &json!({ "viewId": id.0 }))?;
        use_layer(s, "SHEATHING")?;
        for [a, b] in lines {
            line(s, *a, *b)?;
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    #[test]
    fn corners_and_jambs_order_the_sheathing_and_the_studs_they_draw() -> R {
        // 5000 x 4000 to its outside faces, one 1000 window.
        let (mut s, plan) = window_room(false, true)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 3000.0)?;
        place(&mut s, plan, l1)?;
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 4000.0))?;
        let d1 = view_named(&s, "D1")?;
        repeat_on(&mut s, d1, "STUD")?;
        // The sheathing stands on the exterior face, its other line 12 into the wall; a jamb's returns into the opening.
        sheathe(&mut s, "D1", &[[[0.0, 0.0], [1000.0, 0.0]], [[0.0, 12.0], [1000.0, 12.0]]], plan)?;
        let corner = [[[-1000.0, 0.0], [0.0, 0.0]], [[0.0, 0.0], [0.0, 1000.0]], [[-1000.0, 12.0], [-12.0, 12.0]], [[-12.0, 12.0], [-12.0, 1000.0]]];
        sheathe(&mut s, "CD", &corner, plan)?;
        sheathe(&mut s, "JD", &[[[-300.0, 0.0], [0.0, 0.0]], [[-300.0, 12.0], [0.0, 12.0]], [[0.0, 0.0], [0.0, 200.0]]], plan)?;
        let (cd, jd) = (view_named(&s, "CD")?, view_named(&s, "JD")?);
        for (x, y) in [((-50.0, 50.0), (-12.0, 140.0)), ((-140.0, 50.0), (-102.0, 140.0)), ((-140.0, 140.0), (-12.0, 178.0))] {
            draw_rect(&mut s, cd, "STUD", x, y, plan)?;
        }
        draw_rect(&mut s, jd, "STUD", (-38.0, 50.0), (0.0, 190.0), plan)?;
        draw_rect(&mut s, jd, "STUD", (-76.0, 50.0), (-38.0, 190.0), plan)?;
        let d = s.doc()?;
        assert!(corner_assembly(d, plan)?.iter().all(|c| c.skipped.is_none()), "{:?}", corner_assembly(d, plan)?);
        let rows = bom_rows(d);
        let length = 2.0 * (5000.0 + 4000.0) - 1000.0;
        assert!(close(length_of(&rows, "SHEATHING"), length), "{rows:?}");
        let area: f64 = rows.iter().filter(|r| r.item == "SHEATHING").map(|r| r.area_m2).sum();
        assert!(close(area, length * 3000.0 / 1e6), "{rows:?}");
        assert_eq!(count_of(&rows, "STUD"), copies(d, plan)? + 3 * 4 + 2 * 2, "{rows:?}");
        assert!(close(length_of(&rows, "STUD"), 0.0), "a member layer that is no band has no length: {rows:?}");
        assert!(!rows.iter().any(|r| r.item.starts_with("CRN") || r.item == "JAMB"), "{rows:?}");
        Ok(())
    }

    /// A 4000 x 3000 room to its outside faces on `Level 1`, 3000 high, whose walls are as thick as the
    /// last of `bands` (offset, layer) of its detail; with a corner detail whose `GYP` stands on the outside
    /// face when `corner`. Returns (session, detail), editing the plan.
    fn boarded_room(bands: &[(f64, &str)], corner: bool) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "P1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        for &(offset, layer) in bands {
            use_layer(&mut s, layer)?;
            line(&mut s, [0.0, offset], [1000.0, offset])?;
        }
        let t = bands.last().ok_or("no bands")?.0;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        use_layer(&mut s, "WALL-EXT")?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
        let (x, y) = (4000.0 - t, 3000.0 - t);
        s.execute("pline", &json!({ "vertices": [[t, t], [x, t], [x, y], [t, y]], "closed": true }))?;
        use_layer(&mut s, "TAGS")?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2000.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        without_assembly(&mut s)?;
        let l1 = add_level(&mut s, "Level 1", 0.0)?;
        add_level(&mut s, "Level 2", 3000.0)?;
        place(&mut s, plan, l1)?;
        if corner {
            let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 3000.0))?;
            s.execute("editview", &json!({ "viewId": cd.0 }))?;
            use_layer(&mut s, "GYP")?;
            line(&mut s, [-1000.0, 0.0], [0.0, 0.0])?;
            line(&mut s, [0.0, 0.0], [0.0, 1000.0])?;
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
            let placed = corner_assembly(s.doc()?, plan)?;
            assert!(placed.len() == 4 && placed.iter().all(|c| c.skipped.is_none() && c.detail == Some(cd)), "{placed:?}");
        }
        Ok((s, detail))
    }

    /// The length and area of `GYP` in `s` and the build-up of `detail`.
    fn boards_of(s: &Session, detail: Id) -> T<(f64, f64, Vec<String>)> {
        let rows = bom_rows(s.doc()?);
        let area = rows.iter().filter(|r| r.item == "GYP").map(|r| r.area_m2).sum();
        let build_up = detail_layers(s.doc()?, detail)?.iter().map(|l| l.text(&l.layer)).collect();
        Ok((length_of(&rows, "GYP"), area, build_up))
    }

    /// [`boards_of`] a [`boarded_room`].
    fn boarded(bands: &[(f64, &str)], corner: bool) -> T<(f64, f64, Vec<String>)> {
        let (s, detail) = boarded_room(bands, corner)?;
        boards_of(&s, detail)
    }

    const BOTH_FACES: [(f64, &str); 3] = [(13.0, "GYP"), (102.0, "PLATE"), (115.0, "GYP")];
    const ONE_FACE: [(f64, &str); 2] = [(102.0, "PLATE"), (115.0, "GYP")];

    #[test]
    fn a_layer_on_both_faces_of_a_wall_is_ordered_twice_and_on_one_face_once() -> R {
        // Between the inner corners.
        let walls = 2.0 * (4000.0 + 3000.0 - 4.0 * 115.0);
        for (bands, times) in [(&BOTH_FACES[..], 2.0), (&ONE_FACE[..], 1.0)] {
            let (length, area, build_up) = boarded(bands, false)?;
            assert!(close(length, times * walls), "{length} of {walls}: {build_up:?}");
            assert!(close(area, times * walls * 3000.0 / 1e6), "{area}: {build_up:?}");
        }
        Ok(())
    }

    #[test]
    fn two_sheets_on_one_face_are_ordered_as_often_as_the_build_up_lists_them() -> R {
        let walls = 2.0 * (4000.0 + 3000.0 - 4.0 * 115.0);
        // A membrane between the sheets keeps them apart.
        let (length, _, build_up) = boarded(&[(89.0, "PLATE"), (89.0, "GYP"), (102.0, "GYP"), (102.0, "MEMBRANE"), (115.0, "GYP")], false)?;
        assert_eq!(build_up, ["89 PLATE", "13 GYP", "13 GYP"]);
        assert!(close(length, 2.0 * walls), "{length} of {walls}");
        // So do sheets with nothing between them.
        let (length, area, build_up) = boarded(&[(89.0, "PLATE"), (102.0, "GYP"), (115.0, "GYP")], false)?;
        assert_eq!(build_up, ["89 PLATE", "13 GYP", "13 GYP"]);
        assert!(close(length, 2.0 * walls), "{length} of {walls}");
        assert!(close(area, 2.0 * walls * 3000.0 / 1e6), "{area}");
        // Gaps too unequal to be boards are one layer, with no stock size to say otherwise.
        let (length, _, build_up) = boarded(&[(83.0, "PLATE"), (83.0, "GYP"), (96.0, "GYP"), (115.0, "GYP")], false)?;
        assert_eq!(build_up, ["83 PLATE", "32 GYP"]);
        assert!(close(length, walls), "{length} of {walls}");
        Ok(())
    }

    #[test]
    fn two_boards_face_to_face_double_the_area_and_the_sheets_ordered_unless_bought_by_length() -> R {
        let (mut s, detail) = boarded_room(&[(89.0, "PLATE"), (102.0, "GYP"), (115.0, "GYP")], false)?;
        let walls = 2.0 * (4000.0 + 3000.0 - 4.0 * 115.0);
        let two = ["89 PLATE", "13 GYP", "13 GYP"];
        let sheets = |times: f64| (times * walls * 3000.0 / (1220.0 * 2440.0)).ceil();
        for (size, times, build_up, order) in [
            (json!({ "layer": "GYP", "width": 1220, "height": 2440 }), 2.0, &two[..], format!("{} × 1220×2440", sheets(2.0))),
            (json!({ "layer": "GYP", "length": 3000 }), 1.0, &["89 PLATE", "26 GYP"], format!("{} × 3.00 m", (walls / 3000.0).ceil())),
            // From one by length to sheets: the order is for both boards.
            (json!({ "layer": "GYP", "width": 1220, "height": 2440 }), 2.0, &two, format!("{} × 1220×2440", sheets(2.0))),
        ] {
            let r = s.execute("stocksize", &size)?;
            assert!(r["message"].as_str().is_some_and(|m| m.starts_with(&format!("GYP: order {order}."))), "{r}");
            let (length, area, got) = boards_of(&s, detail)?;
            assert_eq!(got, build_up, "{size}");
            assert!(close(length, times * walls) && close(area, times * walls * 3000.0 / 1e6), "{length}, {area} of {walls}");
            let r = s.execute("bomtable", &json!({}))?;
            let gyp = r["totals"].as_array().and_then(|t| t.iter().find(|t| t["item"] == "GYP")).ok_or("no GYP")?;
            assert!(order.starts_with(&format!("{} ×", gyp["order"]["pieces"])), "{gyp}");
        }
        Ok(())
    }

    #[test]
    fn a_stud_with_a_line_down_its_middle_is_one_stud_with_and_without_a_length() -> R {
        let (mut s, detail) = boarded_room(&[(0.0, "STUD"), (70.0, "STUD"), (140.0, "STUD")], false)?;
        let plan = view_named(&s, "Ground")?;
        repeat_on(&mut s, detail, "STUD")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let read = |s: &Session| -> T<(usize, f64, Vec<String>)> {
            let rows = bom_rows(s.doc()?);
            Ok((count_of(&rows, "STUD"), length_of(&rows, "STUD"), boards_of(s, detail)?.2))
        };
        let before = read(&s)?;
        assert_eq!((before.0, &before.2), (copies(s.doc()?, plan)?, &vec!["140 STUD".to_owned()]));
        assert!(before.0 > 0);
        s.execute("stocksize", &json!({ "layer": "STUD", "length": 3660 }))?;
        assert_eq!(read(&s)?, before);
        Ok(())
    }

    #[test]
    fn a_floor_s_two_boards_are_ordered_twice() -> R {
        let (mut s, ground, _) = floor_house()?;
        let fd = floor_detail(&mut s, "F2", &[("GYP", 13.0), ("OSB", 262.0), ("OSB", 281.0), ("OSB", 300.0)])?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        floor_section(&mut s, ground, "A-A", Some(fd), &[FLOOR_3000])?;
        let area = |item: &str| ("Level 1".to_owned(), item.to_owned(), if item.starts_with("OSB") { 160.0 } else { 80.0 }, "A-A".to_owned());
        assert_eq!(floor_rows(&s)?, [area("GYP (floor)"), area("OSB (floor)")]);
        Ok(())
    }

    #[test]
    fn a_corner_s_part_of_a_wall_takes_the_wall_s_factor() -> R {
        // The corners carry the gypsum on to the outside corners.
        let walls = 2.0 * (4000.0 + 3000.0);
        for (bands, times) in [(&BOTH_FACES[..], 2.0), (&ONE_FACE[..], 1.0)] {
            let (length, area, build_up) = boarded(bands, true)?;
            assert!(close(length, times * walls), "{length} of {walls}: {build_up:?}");
            assert!(close(area, times * walls * 3000.0 / 1e6), "{area}: {build_up:?}");
        }
        Ok(())
    }

    fn boms(s: &Session) -> T<Vec<Table>> {
        let l = s.doc()?.layout(DEFAULT_LAYOUT).ok_or("no BOM layout")?;
        Ok(l.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Table(t) if is_titled(e, BOM_TITLE) => Some(t.clone()),
                _ => None,
            })
            .collect())
    }

    #[test]
    fn bomtable_writes_one_table_in_one_undo_step_and_a_rerun_replaces_it() -> R {
        let (mut s, plan) = stud_room()?;
        let n = undo_len(&s)?;
        let r = s.execute("bomtable", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let studs = copies(s.doc()?, plan)?;
        assert_eq!(r["message"], format!("Framing BOM on \"A601\": 3 rows, {studs} items."));
        let t = boms(&s)?;
        assert_eq!(t.len(), 1);
        let texts: Vec<Vec<&str>> = t[0].cells.iter().map(|r| r.iter().map(|c| c.text.as_str()).collect()).collect();
        assert_eq!(texts[1], ["Level", "Item", "Count", "Each", "Length", "Area", "View"]);
        assert_eq!(texts[2], ["Level 1", "CLAD", "", "", "16.4 m", "", "Ground"]);
        assert_eq!(texts[4], ["Level 1", "STUD", studs.to_string().as_str(), "", "", "", "Ground"]);
        assert_eq!((t[0].title, t[0].header, t[0].text_height, t[0].col_widths.clone()), (true, true, 2.5, COL_WIDTHS.to_vec()));
        assert_eq!(t[0].row_heights, [7.0; 5]);
        let first = t[0].clone();

        // A second run at another point replaces it.
        s.execute("bomtable", &json!({ "at": {"x": 50, "y": 100} }))?;
        let t = boms(&s)?;
        assert_eq!(t.len(), 1, "still one table");
        assert_eq!((t[0].insert.x, t[0].insert.y), (50.0, 100.0));
        s.undo()?;
        assert_eq!(boms(&s)?, [first], "undo restores the first");
        s.undo()?;
        assert!(s.doc()?.layout(DEFAULT_LAYOUT).is_none(), "and the layout it created");
        Ok(())
    }

    #[test]
    fn a_figure_stays_on_one_line_with_its_unit() {
        // The total row adds the two views up to the widest figures.
        let row = |view: &str, count, length_mm, area_m2| BomRow {
            level: "Level 12".into(),
            item: "SHEATHING".into(),
            count,
            each_mm: 9990.0,
            length_mm,
            area_m2,
            view: view.into(),
            plan: false,
        };
        let rows = [row("A-A", 5000, 500_000.0, 500.0), row("B-B", 4999, 499_900.0, 499.9)];
        let sheet = [StockSizeRecord { layer: "SHEATHING".into(), size: crate::schema::StockSize::Sheet { width_mm: 1220.0, height_mm: 2440.0 } }];
        let d = Drawing::new_metric();
        for (sizes, order) in [(&sheet[..0], None), (&sheet[..], Some("336 × 1220×2440"))] {
            let t = fit_rows(&d, sized_bom_table(&rows, sizes, Point2 { x: 0.0, y: 0.0 }));
            let total: Vec<&str> = t.cells[4].iter().map(|c| c.text.as_str()).collect();
            let want = ["Level 12 total", "SHEATHING", "9999", "9.99 m", "999.9 m", "999.9 m²"];
            assert_eq!(total, want.into_iter().chain(order).chain([""]).collect::<Vec<_>>());
            for x in &cadcraft_render::table_geometry(&d, &t).texts {
                let lines = cadcraft_render::layout_table_text(&d, x).lines;
                assert!(lines.len() <= 1, "{lines:?}");
            }
            assert_eq!(t.row_heights, vec![ROW_HEIGHT; t.cells.len()]);
        }
    }

    #[test]
    fn nothing_to_count_is_refused_and_interactive_defaults_to_the_bom_sheet() -> R {
        let (mut s, _plan) = room_with("exterior_face", true, 200.0)?;
        let n = undo_len(&s)?;
        assert!(s.execute("bomtable", &json!({})).is_err(), "a floating plan counts nothing");
        assert_eq!(undo_len(&s)?, n);
        assert!(s.doc()?.layout(DEFAULT_LAYOUT).is_none());

        let (mut s, _plan) = stud_room()?;
        s.start("bomtable")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("A601"));
        s.input(Input::Text("Sched".into()))?;
        assert!(s.doc()?.layout("Sched").is_some());
        assert!(s.log.iter().any(|l| l.starts_with("Framing BOM on \"Sched\": 3 rows")), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn a_drawn_reference_face_gives_its_cladding_the_exterior_face_s_length_once() -> R {
        let clad = |on: &str| -> T<(f64, f64)> {
            let (mut s, plan, _) = clad_room("exterior_face", on)?;
            let l1 = add_level(&mut s, "Level 1", 0.0)?;
            place(&mut s, plan, l1)?;
            let face = assembly_lines(s.doc()?, plan)?.iter().filter_map(|r| r.lines.first()).map(line_length).sum();
            Ok((length_of(&bom_rows(s.doc()?), "CLAD"), face))
        };
        let (length, face) = clad("CLAD")?;
        assert!(length > 0.0 && close(length, face), "{length} on a {face} face");
        assert!(close(length, clad("REF")?.0), "as with the inner line alone");
        Ok(())
    }

    /// The floating plan `name`, everything in `under` copied into it on the same layers.
    fn copied(s: &mut Session, under: Id, name: &str) -> T<Id> {
        let id = Id(s.execute("newplan", &json!({ "name": name }))?["viewId"].as_u64().ok_or("no id")?);
        let d = s.doc_mut()?;
        let from = d.block(&view_block_name(under)).ok_or("no block")?;
        let entities: Vec<_> = from.entities.iter().map(|e| (e.common.clone(), e.kind.clone())).collect();
        for (common, kind) in entities {
            d.add(&Space::Block(view_block_name(id)), common, kind)?;
        }
        Ok(id)
    }

    /// The ceiling plan `Ceiling` over the placed plan `under`, on its level, with everything in `under`
    /// copied into it; the first view of the document with `first`, else the last.
    pub(crate) fn traced_ceiling(s: &mut Session, under: Id, first: bool) -> T<Id> {
        let id = copied(s, under, "Ceiling")?;
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        let placed = doc.views.iter().find(|v| v.id() == under).and_then(|v| v.placement().cloned());
        let Some(Placement::Plan { level_id, transform, .. }) = placed else { return Err("not a placed plan".into()) };
        let at = doc.views.iter().position(|v| v.id() == id).ok_or("no view")?;
        let mut view = doc.views.remove(at);
        if let AnyView::Plan(pv) = &mut view {
            pv.placement = Some(Placement::Plan { level_id, cut_elevation: 2700.0, transform });
        }
        let at = if first { 0 } else { doc.views.len() };
        doc.views.insert(at, view);
        doc.ceiling_plans.push(CeilingPlanRecord { view: id, entity_id: Id(1), segment_index: 0 });
        write_document(d, &doc)?;
        Ok(id)
    }

    /// Two floors of the same tagged walls, `Ground` on `Level 1` and `Upper` on `Level 2`, the top one:
    /// studs in the wall detail, jamb details, two windows and a door each, and a room in `Ground`.
    pub(crate) fn traced_house() -> T<(Session, [Id; 2])> {
        let (mut s, ground) = window_room(true, true)?;
        let left = |e: &cadcraft_doc::Entity| matches!(&e.kind, EntityKind::Line(l) if e.common.layer == "WINDOW" && l.a.x == 100.0);
        let block = s.doc()?.block(&view_block_name(ground)).ok_or("no block")?;
        let door = block.entities.iter().find(|e| left(e)).ok_or("no left window")?.handle.hex();
        use_layer(&mut s, "DOOR")?;
        s.execute("properties.set", &json!({ "handles": [door], "layer": "DOOR" }))?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "D1").ok_or("no detail")?.id();
        repeat_on(&mut s, detail, "STUD")?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let (l1, l2) = (add_level(&mut s, "Level 1", 0.0)?, add_level(&mut s, "Level 2", 3000.0)?);
        place(&mut s, ground, l1)?;
        let upper = copied(&mut s, ground, "Upper")?;
        place(&mut s, upper, l2)?;
        s.execute("room", &json!({ "viewId": ground.0, "at": {"x": 2500, "y": 2000}, "name": "Living" }))?;
        Ok((s, [ground, upper]))
    }

    #[test]
    fn a_ceiling_plan_with_the_walls_traced_in_it_is_in_no_table() -> R {
        const TABLES: [&str; 5] = ["bomtable", "openingschedule", "walltypes", "floorareas", "roomschedule"];
        let counts = |s: &mut Session| -> T<Vec<[Value; 4]>> {
            let mut out = Vec::new();
            for table in TABLES {
                let r = s.execute(table, &json!({}))?;
                out.push(["rows", "totals", "notMeasured", "message"].map(|k| r[k].clone()));
            }
            Ok(out)
        };
        let (mut s, _) = traced_house()?;
        let without = counts(&mut s)?;
        let rows: Vec<usize> = without.iter().map(|[rows, ..]| rows.as_array().map_or(0, Vec::len)).collect();
        // Three openings and one floor area on each of the two levels, and the one room.
        assert_eq!((rows.get(1), rows.get(3), rows.get(4)), (Some(&6), Some(&2), Some(&1)), "{without:?}");

        for (level, first) in [(0, false), (0, true), (1, false), (1, true)] {
            let (mut s, plans) = traced_house()?;
            traced_ceiling(&mut s, plans[level], first)?;
            assert_eq!(counts(&mut s)?, without, "over floor {level}, first: {first}");

            // The same plan without its record is an ordinary one, and is counted.
            let d = s.doc_mut()?;
            let mut doc = read_document(d)?;
            doc.ceiling_plans.clear();
            write_document(d, &doc)?;
            for ((table, with), without) in TABLES.iter().zip(counts(&mut s)?).zip(&without).take(4) {
                assert_ne!(&with, without, "{table} over floor {level}, first: {first}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_roof_outline_traced_in_a_ceiling_plan_is_no_second_outline() -> R {
        let (mut s, [ground, _]) = traced_house()?;
        use_layer(&mut s, "ROOF")?;
        s.execute("pline", &json!({ "vertices": [[-400, -400], [5400, -400], [5400, 4400], [-400, 4400]], "closed": true }))?;
        let ceiling = traced_ceiling(&mut s, ground, true)?;
        s.execute("editview", &json!({ "viewId": ceiling.0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        let views = read_document(s.doc()?)?.views;
        assert_eq!(roof_outlines(&DrawingProject::new(s.doc()?)?, &views).len(), 1);
        Ok(())
    }
}
