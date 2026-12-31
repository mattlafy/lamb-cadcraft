//! Generated annotation (LAMB's `docs/07-architecture/cadcraft-integration.md` §5, LAMB T474):
//! every placed plan gets a plotted section cut symbol for each placed vertical view whose cut line
//! projects into it — the cut LINE, a gaze arrow at each end, and the section's name at each end
//! (plus `<n>/<layout>` when a sheet shows the section, [`crate::sheets::sheet_refs`]); an elevation
//! gets an [`elevation_marker`] at its cut line's midpoint instead (LAMB T706) — and every
//! placed section or elevation gets a plotted level line for each LEVEL (LAMB T473): a LINE at the
//! level's projected floor elevation spanning the view block's extents ±[`LEVEL_OVERRUN_MM`], and
//! `"<name> <±elev>"` standing on its right end, plus a vertical floor-to-floor dimension per
//! pair of consecutive levels by elevation (LAMB T500), a span from the top level to the highest
//! drawn geometry and an overall dimension from the lowest level to it (LAMB T715). Each ceiling plan gets a line and
//! label like a level's at its cut elevation, the ceiling's surface, and no dimension ([`ceiling_marks`], LAMB T873). Any
//! other plan's cut elevation stays overlay-only. A
//! plan in `auto_dim_plans` also gets its exterior dimension strings ([`crate::autodim`], LAMB T641), one
//! in `auto_dim_interior_plans` its rooms' clear dimensions (LAMB T686), one in `auto_dim_locate_plans`
//! the setting-out strings locating its interior walls (LAMB T694), one in `auto_dim_grid_plans` its
//! grid strings (LAMB T705),
//! and every placed plan a text of each opening's schedule mark outside it ([`crate::schedule`], LAMB T639),
//! and every placed elevation the marks of the openings facing it (LAMB T710), then, when it is in
//! `auto_dim_elevations`, each marked opening's floor-to-sill-to-head chain (LAMB T713); sections
//! get no marks, but one in `auto_dim_sections` gets each cut opening's floor-to-sill-to-head chain
//! beside its wall (LAMB T714).
//! A plan or section in `wall_tag_plans` gets each wall type tag, its mark in a hexagon inside the run
//! ([`crate::walltypes::wall_tags`], LAMB T690, T810).
//! A detail in `detail_note_views` gets a leader and a `<thickness> <material>` note per layer
//! and one per repeat ([`crate::detailnotes`], LAMB T689).
//! A placed plan, section or elevation with an enlarged sheet gets a box around each enlarged area and
//! `<n>/<layout>` above its top-left corner ([`crate::sheets::enlarged_windows`], LAMB T655).
//! A placed section or elevation gets its height and slope marks ([`crate::heightmarks`], LAMB T804).
//! A placed section names each room it cuts, above that room's floor ([`crate::sectionrooms`], LAMB T802).
//! A site plan ([`crate::schema::LambDocument::is_site_plan`], LAMB T813) gets the building's outline, in
//! global X and Y ([`site_outline`]), the box of each enlarged area, in `auto_dim_plans` the building's setbacks
//! from the lot's sides ([`setback_items`], LAMB T868), and nothing else.
//! A ceiling plan ([`crate::schema::LambDocument::is_ceiling_plan`], LAMB T874) gets the wall faces and rooms of the floor
//! plan under it ([`floor_under`]), section symbols, grids and enlarged areas' boxes, and no elevation marker, opening
//! mark, tag or dimension.
//! Every generated entity carries the lineweight SHEETSET gives a drawn line of its role ([`common_of`],
//! LAMB T832): a grid's line, stem and bubble a datum's, a site plan's outline and a ceiling plan's walls none, and all else an
//! annotation's. In a view whose layer has a lineweight chosen they are ByLayer and take that one.
//! Every building grid ([`named_grids`], LAMB T703) a placed plan, section or elevation shows gets
//! its name in a bubble ([`grid_bubble`]) at both ends in a plan and at the top in a vertical view;
//! a grid drawn in another view also gets its line, a section's clipped to the view block's
//! extents ±[`LEVEL_OVERRUN_MM`].
//!
//! The annotation lives in its own block per view, [`annotation_block_name`]`(view)`, never in the
//! view block, so derivation, the wall graph, links and LAMBSAVE never see them. The block's one
//! model-space INSERT sits at the origin on the view's own view layer, so a sheet viewport showing
//! the view shows its annotation and every other viewport freezes it. Editing a view's block draws
//! no model-space INSERT, so [`draw`] shows the view's annotation there as an overlay: visible,
//! non-pickable and never plotted. [`annotation_observer`] regenerates the blocks after every
//! command, writing the drawing back only when one changed, so the change lands in the command's own
//! undo step.
//!
//! A view with an assembly block gets a second block, [`framing_annotation_block_name`]`(view)` (LAMB T827),
//! whose INSERT is on the assembly's layer: the framing sheet shows it and the view's own sheets do not. A plan's
//! holds its grid lines and bubbles, opening marks, exterior strings and grid string, whether or not AUTODIM is
//! on, clear of the assembly's lines; a vertical view's its level lines and grids. It is sized for the
//! framing viewport ([`assembly_scale`]).
//!
//! In a plan the marks give way to each other and to what is drawn (LAMB T833). The view block, room tags,
//! section symbols, grid bubbles and enlarged areas' boxes stay where they are; then opening marks,
//! exterior strings, elevation markers, clear and locating dimensions and wall type tags each take the first of their
//! places clear of all those before them ([`crate::clearance`]). A dimension's number too wide for its
//! span stands beyond the end of its string or in a second row ([`string_row`]).
//! An opening mark first looks for a place [`MARK_APART_MM`] from every other text and circle (LAMB T836).
//! Clear means [`CLEAR_MM`] from every text, circle and line and along no line. When no place is clear a mark takes the one that
//! meets the fewest things, so none is left out. An extension line starts past the texts and circles it would cross.
//! The long line of a section's cut symbol is drawn in pieces, broken round the room tags, detail bubbles and
//! drawn texts it would cross ([`broken_line`], LAMB T836); every mark is placed clear of the whole line.
//!
//! In a section or elevation (LAMB T837) the view block, level lines, dimensions, grids, opening marks and
//! enlarged areas' boxes stay where they are ([`Standing`]); each height and slope mark takes the clear side of its line,
//! a wall type tag one of them would meet moves along its run, and each room name takes the first clear place in its room.
//! Every mark is placed clear of whole lines; then the generated grid and level lines are drawn in pieces, broken round every
//! text, tag, room name and bubble they would still cross ([`broken_round_texts`], LAMB T846), here and on the framing
//! sheet. A number in a generated dimension breaks none, nor does a level's name break a level line.
//!
//! The annotation is the same size on paper at any scale (LAMB T644): every length here is its value
//! at 1:50 and is multiplied by [`k`]`(`[`view_scale`]`)`, and a floor-to-floor dimension carries
//! that scale as its DIMSCALE override, in the drawing's current dimension style
//! (LAMB T819). A viewport scale change resizes the block in the command that made it.

use std::borrow::Cow;
use std::sync::Arc;

use cadcraft_doc::{
    Block, BlockBoundsCache, Circle, Common, DimKind, DimStyle, Dimension, Drawing, Entity, EntityKind, HAlign, Insert, Line, Lineweight, Space,
    Text, VAlign, extent_bounds_cached,
};
use cadcraft_engine::Session;
use cadcraft_fonts::{TextFont, text_width};
use cadcraft_geom::{Bounds2, Vec2, Vec3};
use cadcraft_render::{DimGeometry, DisplayList, Kind as PrimKind, LineRole as DimLine, Options, dimension_in};
use lamb_core::derivation::datums::{GridMember, compute_datum_lines_for_view, named_grids};
use lamb_core::derivation::markers::compute_cut_lines_for_view;
use lamb_core::derivation::projection::{Uz, plan_global_to_local_xy, plan_local_to_global_xy, vertical_uz_to_local};
use lamb_core::derivation::read::{ProjectRead, ViewKind};
use lamb_core::derivation::wall_spaces::{WallSides, boundary_points, offset_points};
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::resolved_segments;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::triangulate::{point_in_loop, polygon_area_signed};
use lamb_core::model::{AnyView, Id, LineRole, Placement, VerticalIntent, resolve_entity_role};

use crate::autodim::{DimSpan, Kind, Place};
use crate::bubbles::{BUBBLE_BLOCK, BUBBLE_RADIUS_MM};
use crate::clearance::{Shape, Taken, Turned, first_clear};
use crate::detailtags::graph_and_sides;
use crate::lot::{Setback, cross, holds, lot_outline, sampled, setbacks};
use crate::project::DrawingProject;
use crate::rooms::{RoomTag, area_text, room_tags_and_sides};
use crate::schedule::{ElevationMark, PlanMark, marks};
use crate::schema::{annotation_block_name, assembly_block_name, framing_annotation_block_name, read_entity_data, view_block_name};
use crate::sheets::{assembly_scale, enlarged_windows, sheet_refs, view_scale};
use crate::sheetset::role_lineweight;
use crate::walltypes::{WallTag, wall_tags};

/// The scale every length constant below is the value at.
const BASE_SCALE: f64 = 50.0;
/// Length of a gaze arrow's shaft, from the cut line's end.
pub const CUT_ARROW_MM: f64 = 600.0;
/// Length of each of an arrow head's two strokes, ±30° back from the tip.
pub const CUT_HEAD_MM: f64 = 200.0;
/// The section name's text height.
pub const CUT_TEXT_MM: f64 = 250.0;
/// The name stands half this far beyond the arrow's tip.
const CUT_TEXT_GAP_MM: f64 = 300.0;
/// A level line runs this far past the view block's extents at each end.
pub const LEVEL_OVERRUN_MM: f64 = 1000.0;
/// A level label's text height.
pub const LEVEL_TEXT_MM: f64 = 250.0;
/// The longest level label ends at least this far short of the floor-to-floor dimensions' line, which is
/// this far past the level lines' right end.
const LEVEL_TEXT_GAP_MM: f64 = 200.0;
/// A floor-to-floor dimension's line sits at least this far right of the level labels' start, and the
/// overall dimension's this far right of it.
pub const LEVEL_DIM_OFFSET_MM: f64 = 1200.0;
/// An opening's mark sits this far from the opening's midpoint, on the outside.
pub const MARK_OFFSET_MM: f64 = 400.0;
/// A grid bubble's radius; its name is 0.8 × this high.
pub const GRID_BUBBLE_MM: f64 = 250.0;
/// From a grid line's end to its bubble's edge.
pub const GRID_GAP_MM: f64 = 500.0;
/// An elevation marker's circle radius.
pub const ELEV_MARK_MM: f64 = 300.0;
/// The middle of an elevation marker's texts is this far above and below its centre, × its radius.
const ELEV_TEXT_UP: f64 = 0.35;
/// Two texts' or circles' boxes in a plan stand at least this far apart where there is room.
pub(crate) const CLEAR_MM: f64 = 50.0;
/// The gap an opening mark first looks for between itself and any other text or circle: 2 mm on paper.
const MARK_APART_MM: f64 = 100.0;
/// A broken line's shortest piece, and what always stays at each of its ends: 2 and 5 mm on paper.
const PIECE_MM: f64 = 100.0;
const LINE_END_MM: f64 = 250.0;
/// An opening's mark that is clear neither side of the opening moves along the wall by half the opening and this.
const MARK_ASIDE_MM: f64 = 250.0;
/// A dimension string moves out by this much at a time, to at most [`STRING_REACH_MM`] beyond the
/// string before it or the wall, and stands at least [`STRING_APART_MM`] beyond the string before it.
const STRING_STEP_MM: f64 = 100.0;
const STRING_APART_MM: f64 = 500.0;
const STRING_REACH_MM: f64 = 4000.0;
/// An elevation marker moves along its cut line by this much at a time, and at last this far past an end.
const MARKER_STEP_MM: f64 = 500.0;
/// A wall type tag moves along its run by this much at a time, never further than [`TAG_REACH_MM`].
const TAG_STEP_MM: f64 = 400.0;
const TAG_REACH_MM: f64 = 20_000.0;
/// How far along what it may move on a dimension inside the building tries after where it is.
const ALONG: [f64; 9] = [1.0 / 2.0, 2.0 / 3.0, 1.0 / 4.0, 3.0 / 4.0, 1.0 / 8.0, 7.0 / 8.0, 1.0 / 3.0, 3.0 / 8.0, 5.0 / 8.0];
/// How far a drawn curve may be from the chords it is tested as.
const CHORD_MM: f64 = 5.0;
/// Every generated entity's layer inside the block.
const LAYER: &str = "0";
/// The linetype of every grid line the block generates ([`Item::CenterLine`]).
pub const GRID_LINETYPE: &str = "CENTER";
/// A generated grid line's entity linetype scale. The plot scales a viewport's model-space dashes
/// by 1/scale (PSLTSCALE), so this one value gives the same dash on paper at every view scale.
pub const GRID_LTSCALE: f64 = 0.5;
/// The linetype of every level line in a section or elevation ([`Item::LevelLine`]).
pub const LEVEL_LINETYPE: &str = "DASHED";
/// A level line's entity linetype scale: a dash of 3.2 on paper and a gap of 1.6, at every view scale as [`GRID_LTSCALE`].
pub const LEVEL_LTSCALE: f64 = 0.25;

/// One generated entity, in view-local coordinates.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item {
    Line(Vec3, Vec3),
    /// A grid line or bubble stem: a LINE in [`GRID_LINETYPE`] at [`GRID_LTSCALE`].
    CenterLine(Vec3, Vec3),
    /// A level's line, at its finished floor: a LINE in [`LEVEL_LINETYPE`] at [`LEVEL_LTSCALE`].
    LevelLine(Vec3, Vec3),
    /// A cut symbol's name and its height: centred.
    Text(Vec3, String, f64),
    /// A centred text, its height and its width factor: one narrowed to stay in its circle.
    Narrow(Vec3, String, f64, f64),
    /// A level label and its height: left-aligned.
    Label(Vec3, String, f64),
    /// A rotated-linear dimension: its two measured points, its rotation in radians, a point on its
    /// dimension line, the view scale that is its DIMSCALE, and the middle of its number when that is
    /// not where the style puts it.
    Dim(Vec3, Vec3, f64, Vec3, f64, Option<Vec3>),
    /// An [`Item::Dim`] too short for its style's arrowheads, and the arrowhead size it has instead.
    ShortDim(Vec3, Vec3, f64, Vec3, f64, Option<Vec3>, f64),
    /// A circle: its centre and radius.
    Circle(Vec3, f64),
    /// A grid bubble's circle: a [`Item::Circle`] of a datum's weight.
    GridCircle(Vec3, f64),
    /// A grid bubble's name: a [`Item::Text`] of a datum's weight.
    GridText(Vec3, String, f64),
    /// A building outline's side on a site plan or a wall face on a ceiling plan: an [`Item::Line`] of the drawing, not a mark, so
    /// it has no annotation weight.
    Outline(Vec3, Vec3),
}

/// A generated annotation block: view `.0`'s own, or the one for its framing sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Holder {
    View(Id),
    Framing(Id),
}

impl Holder {
    fn block(self) -> String {
        match self {
            Holder::View(id) => annotation_block_name(id),
            Holder::Framing(id) => framing_annotation_block_name(id),
        }
    }

    /// The layer the block's INSERT is on, and the block whose drawn lines it annotates: they share a name.
    fn shown_with(self) -> String {
        match self {
            Holder::View(id) => view_block_name(id),
            Holder::Framing(id) => assembly_block_name(id),
        }
    }
}

/// What a length constant is multiplied by at 1:`scale`.
pub(crate) fn k(scale: f64) -> f64 {
    scale / BASE_SCALE
}

fn v(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= TOLERANCE.coincidence_mm
}

/// The box around each enlarged area of view `id` and the sheet it is on, at 1:`scale`.
fn enlarged_boxes(d: &Drawing, id: Id, scale: f64) -> Vec<Item> {
    // Few views have one, and `enlarged_windows` reads the whole LAMB document.
    let enlarges = |e: &Entity| {
        matches!(e.kind, EntityKind::Viewport(_))
            && read_entity_data(&e.common).is_ok_and(|x| x.enlarged && (x.view_id == Some(id) || x.assembly_of == Some(id)))
    };
    if !d.layouts.iter().any(|l| l.entities.iter().any(|e| enlarges(e))) {
        return Vec::new();
    }
    let height = CUT_TEXT_MM * k(scale);
    let mut out = Vec::new();
    for (w, sheet) in enlarged_windows(d, id) {
        let (a, b, c, e) = (v(w.min.x, w.min.y), v(w.max.x, w.min.y), v(w.max.x, w.max.y), v(w.min.x, w.max.y));
        out.extend([Item::Line(a, b), Item::Line(b, c), Item::Line(c, e), Item::Line(e, a)]);
        out.push(Item::Label(v(w.min.x, w.max.y + 0.5 * height), sheet, height));
    }
    out
}

/// The font generated annotation is drawn in: `d`'s text style `Standard`'s.
pub(crate) fn text_font(d: &Drawing) -> TextFont {
    cadcraft_render::style_font(&d.text_style("Standard").cloned().unwrap_or_default())
}

/// How far along unit `dir` the middle of an upright box, `half` its half width and height, stands
/// from a point for every part of it to be `clear` away from that point along x or along y.
fn stand_off(dir: (f64, f64), half: (f64, f64), clear: f64) -> f64 {
    let along = |half: f64, c: f64| if c.abs() > 1e-9 { (half + clear) / c.abs() } else { f64::INFINITY };
    along(half.0, dir.0).min(along(half.1, dir.1))
}

/// What a section symbol shows of the section's name: `X` for `Section X-X` or `X-X`, whatever the
/// case, and any other name whole.
fn section_letter(name: &str) -> &str {
    let name = name.trim();
    let pair = match name.split_at_checked(8) {
        Some((head, rest)) if head.eq_ignore_ascii_case("section ") => rest.trim(),
        _ => name,
    };
    match pair.split_once('-') {
        Some((a, b)) if !a.trim().is_empty() && a.trim().to_lowercase() == b.trim().to_lowercase() => a.trim(),
        _ => name,
    }
}

/// Whether a symbol's circle holds `name`: one word of up to four characters.
pub(crate) fn fits_inside(name: &str) -> bool {
    name.chars().count() <= 4 && !name.contains(char::is_whitespace)
}

/// The width factor, at most 1, that keeps `s`, `height` high, inside a circle of radius `r` when its
/// far edge is `far` from the circle's horizontal diameter: 1.7 × `r` wide, or less where the circle
/// is narrower there.
pub(crate) fn circle_width_factor(font: &TextFont, s: &str, height: f64, r: f64, far: f64) -> f64 {
    let room = (1.9 * (r * r - far * far).max(0.0).sqrt()).min(1.7 * r);
    let width = text_width(font, s, height, 1.0);
    // Four decimals, so a file round trip gives the same factor.
    if width > room { (room / width * 1e4).floor() / 1e4 } else { 1.0 }
}

/// A section cut symbol from `from` to `to` looking along unit `gaze`, with every length its 1:50
/// value × `f`: the cut line, then at each end a gaze arrow (shaft and two head strokes), then beyond
/// each arrow's tip along the gaze the [`section_letter`] of `name` and, on the line below it, `sheet`
/// (when given), the nearer line's edge half [`CUT_TEXT_GAP_MM`] from the tip.
pub(crate) fn cut_symbol(font: &TextFont, from: Vec3, to: Vec3, gaze: (f64, f64), name: &str, sheet: Option<&str>, f: f64) -> Vec<Item> {
    let (arrow, head, height) = (CUT_ARROW_MM * f, CUT_HEAD_MM * f, CUT_TEXT_MM * f);
    let g = gaze;
    let mut out = vec![Item::Line(from, to)];
    for end in [from, to] {
        let tip = v(end.x + g.0 * arrow, end.y + g.1 * arrow);
        out.push(Item::Line(v(end.x, end.y), tip));
        for a in [30f64, -30f64] {
            let (s, co) = a.to_radians().sin_cos();
            // Back from the tip: -gaze rotated by ±30°.
            let (bx, by) = (-(g.0 * co - g.1 * s), -(g.0 * s + g.1 * co));
            out.push(Item::Line(tip, v(tip.x + bx * head, tip.y + by * head)));
        }
    }
    let name = section_letter(name);
    let width = |s: &str| text_width(font, s, height, 1.0);
    let half = (0.5 * sheet.map_or(0.0, width).max(width(name)), if sheet.is_some() { 1.25 * height } else { 0.5 * height });
    let clear = 0.5 * CUT_TEXT_GAP_MM * f;
    // Clear of the tip, and, for a long name on a diagonal gaze, of the cut line too.
    let from_tip = stand_off(g, half, clear).max(half.0 * g.0.abs() + half.1 * g.1.abs() + clear - arrow);
    for end in [from, to] {
        let at = v(end.x + g.0 * (arrow + from_tip), end.y + g.1 * (arrow + from_tip));
        match sheet {
            Some(sheet) => {
                out.push(Item::Text(v(at.x, at.y + 0.75 * height), name.to_owned(), height));
                out.push(Item::Text(v(at.x, at.y - 0.75 * height), sheet.to_owned(), height));
            }
            None => out.push(Item::Text(at, name.to_owned(), height)),
        }
    }
    out
}

/// An elevation marker at `centre` looking along unit `gaze`, with every length its 1:50 value ×
/// `f`: a circle of radius `r` = [`ELEV_MARK_MM`] × `f`, a pointer (apex 1.6 `r` along the gaze, its two
/// sides tangent to the circle, so none of it is inside), a horizontal divider, `name` centred above
/// it and `sheet` (when given) below, both 0.4 `r` high and narrowed to stay inside. A name that does
/// not go inside ([`fits_inside`]) stands on the side away from the pointer, half its height clear of
/// the circle.
pub(crate) fn elevation_marker(font: &TextFont, centre: Vec3, gaze: (f64, f64), name: &str, sheet: Option<&str>, f: f64) -> Vec<Item> {
    let r = ELEV_MARK_MM * f;
    let (c, g) = (v(centre.x, centre.y), gaze);
    let reach = 1.6;
    let apex = v(c.x + g.0 * reach * r, c.y + g.1 * reach * r);
    // Where the two tangents from the apex touch the circle: `along` the gaze and ± `across` it.
    let (along, across) = (r / reach, r * (1.0 - 1.0 / (reach * reach)).sqrt());
    let touch = |side: f64| v(c.x + g.0 * along - g.1 * side * across, c.y + g.1 * along + g.0 * side * across);
    let (height, up) = (0.4 * r, ELEV_TEXT_UP * r);
    let inside = |dy: f64, s: &str| {
        let at = v(c.x, c.y + dy);
        let factor = circle_width_factor(font, s, height, r, up + 0.5 * height);
        if factor < 1.0 { Item::Narrow(at, s.to_owned(), height, factor) } else { Item::Text(at, s.to_owned(), height) }
    };
    let mut out = vec![Item::Circle(c, r), Item::Line(touch(1.0), apex), Item::Line(apex, touch(-1.0)), Item::Line(v(c.x - r, c.y), v(c.x + r, c.y))];
    if fits_inside(name) {
        out.push(inside(up, name));
    } else {
        let half = (0.5 * text_width(font, name, height, 1.0), 0.5 * height);
        let t = stand_off(g, half, r + 0.5 * height);
        out.push(Item::Text(v(c.x - g.0 * t, c.y - g.1 * t), name.to_owned(), height));
    }
    if let Some(sheet) = sheet {
        out.push(inside(-up, sheet));
    }
    out
}

/// A level's dashed line from `from` to `to` at `y`, and `label`, `height` high, standing on it from `start`
/// with its baseline half its height above.
pub(crate) fn level_mark((from, start, to): (f64, f64, f64), y: f64, label: String, height: f64) -> [Item; 2] {
    [Item::LevelLine(v(from, y), v(to, y)), Item::Label(v(start, y + height), label, height)]
}

/// What `i` covers: a text its measured width in `font` by its height.
pub(crate) fn item_bounds(font: &TextFont, i: &Item) -> Bounds2 {
    let points = |ps: &[Vec3]| Bounds2::from_points(ps.iter().map(|p| p.xy()));
    let text = |at: &Vec3, s: &str, h: f64, factor: f64, start: f64| {
        let w = text_width(font, s, h, factor);
        points(&[v(at.x + start * w, at.y - 0.5 * h), v(at.x + (start + 1.0) * w, at.y + 0.5 * h)])
    };
    match i {
        Item::Line(a, b) | Item::CenterLine(a, b) | Item::LevelLine(a, b) | Item::Outline(a, b) => points(&[*a, *b]),
        Item::Text(at, s, h) | Item::GridText(at, s, h) => text(at, s, *h, 1.0, -0.5),
        Item::Narrow(at, s, h, factor) => text(at, s, *h, *factor, -0.5),
        Item::Label(at, s, h) => text(at, s, *h, 1.0, 0.0),
        Item::Dim(a, b, _, line_at, _, _) | Item::ShortDim(a, b, _, line_at, _, _, _) => points(&[*a, *b, *line_at]),
        Item::Circle(c, r) | Item::GridCircle(c, r) => points(&[v(c.x - r, c.y - r), v(c.x + r, c.y + r)]),
    }
}

/// A grid bubble past a grid line's `end`, along unit `out`, with every length its 1:50 value ×
/// `f`: the line on from `end` to the bubble's edge, the circle, and `name` centred in it.
pub(crate) fn grid_bubble(end: Vec3, out: (f64, f64), name: &str, f: f64) -> Vec<Item> {
    let (r, gap) = (GRID_BUBBLE_MM * f, GRID_GAP_MM * f);
    let edge = v(end.x + out.0 * gap, end.y + out.1 * gap);
    let c = v(end.x + out.0 * (gap + r), end.y + out.1 * (gap + r));
    vec![Item::CenterLine(v(end.x, end.y), edge), Item::GridCircle(c, r), Item::GridText(c, name.to_owned(), 0.8 * r)]
}

/// One grid line a placed view shows, in view-local coordinates: `own` when it is one of the
/// view's own datum segments (already drawn in the view block), else a line another view draws,
/// an infinite one clipped to the view block's extents ±[`LEVEL_OVERRUN_MM`] × `f`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GridLine {
    pub a: Vec3,
    pub b: Vec3,
    pub name: String,
    pub own: bool,
}

/// Placed view `id`'s grid lines at length factor `f`: first those another view draws, then the
/// view's own grid datum segments, each with its grid's name ([`named_grids`]).
pub(crate) fn grid_lines(d: &Drawing, dp: &DrawingProject, id: Id, f: f64) -> Result<Vec<GridLine>, String> {
    let grids = named_grids(dp, &crate::gridname::overrides(dp.document()))?;
    if grids.is_empty() {
        return Ok(Vec::new());
    }
    let name_of = |m: GridMember| grids.iter().find(|g| g.members.contains(&m)).map(|g| g.name.clone());
    let mut out = Vec::new();
    let ext = d.extents(&Space::Block(view_block_name(id)));
    for o in compute_datum_lines_for_view(dp, id)? {
        let member = GridMember { view_id: o.source_view_id, entity_id: o.source_entity_id, segment_index: o.source_segment_index };
        let Some(name) = name_of(member) else { continue };
        let (a, b) = if o.infinite {
            let (dx, dy) = (o.to.x - o.from.x, o.to.y - o.from.y);
            let len = dx.hypot(dy);
            if ext.is_empty() || len <= 0.0 {
                continue;
            }
            let dir = (dx / len, dy / len);
            let ts = [(ext.min.x, ext.min.y), (ext.max.x, ext.min.y), (ext.max.x, ext.max.y), (ext.min.x, ext.max.y)]
                .map(|(x, y)| (x - o.from.x) * dir.0 + (y - o.from.y) * dir.1);
            let over = LEVEL_OVERRUN_MM * f;
            let t0 = ts.iter().copied().fold(f64::INFINITY, f64::min) - over;
            let t1 = ts.iter().copied().fold(f64::NEG_INFINITY, f64::max) + over;
            (v(o.from.x + dir.0 * t0, o.from.y + dir.1 * t0), v(o.from.x + dir.0 * t1, o.from.y + dir.1 * t1))
        } else {
            (v(o.from.x, o.from.y), v(o.to.x, o.to.y))
        };
        out.push(GridLine { a, b, name, own: false });
    }
    for g in &grids {
        for m in g.members.iter().filter(|m| m.view_id == id) {
            let Some(e) = dp.entity(m.entity_id) else { continue };
            let Some(poly) = e.polyline.as_deref() else { continue };
            let Some(seg) = resolved_segments(poly).into_iter().find(|s| s.index == m.segment_index) else { continue };
            out.push(GridLine { a: v(seg.from.x, seg.from.y), b: v(seg.to.x, seg.to.y), name: g.name.clone(), own: true });
        }
    }
    Ok(out)
}

/// Placed view `id`'s grid items at length factor `f`: per [`grid_lines`] line another view draws,
/// the line and its bubbles; per line of `id`'s own, its bubbles. Bubbles go at both ends in a plan
/// and at the upper end in a vertical view. With `own_lines` its own lines come too, for a sheet that
/// does not show the view block.
fn grid_items(d: &Drawing, dp: &DrawingProject, id: Id, vertical: bool, own_lines: bool, f: f64) -> Result<Vec<Item>, String> {
    let bubbles = |a: Vec3, b: Vec3, name: &str, out: &mut Vec<Item>| {
        let len = (b.x - a.x).hypot(b.y - a.y);
        if len <= TOLERANCE.coincidence_mm {
            return;
        }
        let u = ((b.x - a.x) / len, (b.y - a.y) / len);
        if vertical {
            let (top, dir) = if b.y >= a.y { (b, u) } else { (a, (-u.0, -u.1)) };
            out.extend(grid_bubble(top, dir, name, f));
        } else {
            out.extend(grid_bubble(a, (-u.0, -u.1), name, f));
            out.extend(grid_bubble(b, u, name, f));
        }
    };
    let mut out = Vec::new();
    for g in grid_lines(d, dp, id, f)? {
        if own_lines || !g.own {
            out.push(Item::CenterLine(g.a, g.b));
        }
        bubbles(g.a, g.b, &g.name, &mut out);
    }
    Ok(out)
}

/// A wall type tag: a flat-topped hexagon of circumradius 0.9 × `height` round `centre`, and `mark`
/// in it at 0.6 × `height`.
pub(crate) fn wall_tag_symbol(centre: Vec3, mark: &str, height: f64) -> Vec<Item> {
    let (c, r) = (centre, 0.9 * height);
    let corner = |i: usize| {
        let (s, co) = (i as f64 * std::f64::consts::FRAC_PI_3).sin_cos();
        v(c.x + r * co, c.y + r * s)
    };
    let mut out: Vec<Item> = (0..6).map(|i| Item::Line(corner(i), corner((i + 1) % 6))).collect();
    out.push(Item::Text(c, mark.to_owned(), 0.6 * height));
    out
}

/// Wall type tag `t` with its middle `off` from its run's centreline, `along` the run from its midpoint; `None`
/// past the run's ends.
fn tag_at(t: &WallTag, off: f64, along: f64, f: f64) -> Option<Vec<Item>> {
    let (p, inward) = t.along(along)?;
    Some(wall_tag_symbol(v(p.x + inward.x * off, p.y + inward.y * off), &t.mark, CUT_TEXT_MM * f))
}

/// What a wall type tag covers: the whole of its hexagon.
fn tag_shape(font: &TextFont, symbol: &[Item]) -> Shape {
    let bounds = symbol.iter().fold(Bounds2::EMPTY, |b, i| b.union(&item_bounds(font, i)));
    Shape { boxes: Turned::upright(&bounds).into_iter().collect(), lines: Vec::new() }
}

/// Wall type tag `t` in the first of its places clear of `taken`: [`MARK_OFFSET_MM`] × `f` inside its run's inner
/// face at the middle, then along the run either way, then the same outside.
fn place_tag(font: &TextFont, t: &WallTag, f: f64, taken: &Taken) -> Option<Vec<Item>> {
    let off = t.half_width + MARK_OFFSET_MM * f;
    let places = [off, -off]
        .into_iter()
        .flat_map(|off| steps_either_way(TAG_STEP_MM * f, TAG_REACH_MM * f).map(move |s| (off, s)))
        .filter_map(|(off, s)| tag_at(t, off, s, f))
        .map(|symbol| {
            let shape = tag_shape(font, &symbol);
            (symbol, shape)
        });
    first_clear(taken, CLEAR_MM * f, places).map(|(symbol, _)| symbol)
}

/// Puts `view`'s wall type tags among its annotation items: each at the middle of its run, or when one of the
/// height and slope `marks` is in the way there, where [`place_tag`] finds.
fn place_section_tags(tags: &[WallTag], view: Id, f: f64, marks: &Shape, standing: &mut Standing<'_>) {
    let mut in_marks = Taken::default();
    in_marks.add(marks);
    for t in tags.iter().filter(|t| t.plan == view) {
        let Some(middle) = tag_at(t, t.half_width + MARK_OFFSET_MM * f, 0.0, f) else { continue };
        let symbol = if in_marks.met(&tag_shape(&standing.font, &middle), CLEAR_MM * f, 1) == 0 {
            middle
        } else {
            let font = standing.font.clone();
            place_tag(&font, t, f, &standing.gathered().1).unwrap_or(middle)
        };
        standing.add(symbol);
    }
}

/// A room tag: `name`, `number` and `area` centred on `at`, 0.35 × `height` apart.
pub(crate) fn room_tag_items(at: Vec3, name: &str, number: &str, area: &str, height: f64) -> Vec<Item> {
    room_lines(at, &[name, number, area], height)
}

/// A room's `lines`, the second centred on `at` and the others 0.35 × `height` apart above and below it.
fn room_lines(at: Vec3, lines: &[&str], height: f64) -> Vec<Item> {
    let step = 1.35 * height;
    lines.iter().enumerate().map(|(i, s)| Item::Text(v(at.x, at.y + (1.0 - i as f64) * step), (*s).to_owned(), height)).collect()
}

/// The loops a level's walls show from outside: the outer faces of each group of joined walls and
/// the faces round each courtyard. Walls standing loose in a room are inside the building, so they
/// have none, as they add nothing to its gross floor area. A structure joined to a courtyard's walls
/// is a loop of that courtyard traced the other way round, so it bounds no courtyard of its own.
/// With `loose` the walls standing loose in a room show their outer faces too.
fn outside_loops(sides: &WallSides, loose: bool) -> Vec<Vec<Point2>> {
    let courtyards: Vec<Vec<Point2>> = sides.courtyards.iter().map(|c| c.iter().flat_map(|e| e.points.iter().copied()).collect()).collect();
    // Every region with its area, and whether it is a room.
    let rooms = sides.spaces.iter().map(|s| (boundary_points(s), true));
    let regions: Vec<(Vec<Point2>, f64, bool)> = rooms
        .chain(courtyards.iter().map(|c| (c.clone(), false)))
        .map(|(poly, room)| {
            let area = polygon_area_signed(&poly);
            (poly, area, room)
        })
        .filter(|r| r.1 > 0.0)
        .collect();
    let in_a_room = |at: Point2| {
        let round = regions.iter().filter(|(poly, ..)| point_in_loop(poly, at));
        round.min_by(|a, b| a.1.total_cmp(&b.1)).is_some_and(|r| r.2)
    };
    let outlines = sides.outlines.iter().map(|o| offset_points(o)).filter(|f| f.first().is_some_and(|&at| loose || !in_a_room(at)));
    // Walls thicker than the gap between them turn the offset loop inside out: no opening to show.
    let open = sides.courtyards.iter().zip(&courtyards).map(|(c, poly)| (offset_points(c), polygon_area_signed(poly)));
    outlines.chain(open.filter(|(f, area)| polygon_area_signed(f) * area > 0.0).map(|(f, _)| f)).collect()
}

/// Plan `plan`'s wall sides: from `known`, the sides already worked out, else worked out here.
fn sides_of<'k>(dp: &DrawingProject, known: &'k [(Id, WallSides)], plan: Id) -> Cow<'k, WallSides> {
    match known.iter().find(|(id, _)| *id == plan) {
        Some((_, sides)) => Cow::Borrowed(sides),
        None => Cow::Owned(graph_and_sides(dp, plan).1),
    }
}

/// The floor plan ceiling plan `ceiling` hangs over, and its wall faces in the ceiling plan's coordinates: the first plan
/// in document order on the same level that is no ceiling plan and has closed walls. The faces are the
/// [`outside_loops`], with those of walls standing loose in a room, and the inner faces of each space; they run
/// unbroken over openings. `None` for no ceiling plan or with no such floor plan.
fn floor_under(dp: &DrawingProject, ceiling: Id, known: &[(Id, WallSides)]) -> Result<Option<(Id, Vec<Vec<Point2>>)>, String> {
    let doc = dp.document();
    if !doc.is_ceiling_plan(ceiling) {
        return Ok(None);
    }
    let level_of = |v: &AnyView| match v.placement() {
        Some(Placement::Plan { level_id, .. }) => Some(*level_id),
        _ => None,
    };
    let Some(level) = doc.views.iter().find(|v| v.id() == ceiling).and_then(level_of) else { return Ok(None) };
    for floor in doc.views.iter().filter(|v| level_of(v) == Some(level) && !doc.is_ceiling_plan(v.id())).map(AnyView::id) {
        let sides = sides_of(dp, known, floor);
        if sides.outlines.is_empty() {
            continue;
        }
        let inner = sides.spaces.iter().map(|s| offset_points(&s.boundary)).filter(|f| polygon_area_signed(f) > 0.0);
        let faces = outside_loops(&sides, true).into_iter().chain(inner);
        let loops = faces.map(|f| f.into_iter().map(|p| on_ceiling(dp, floor, ceiling, p)).collect()).collect::<Result<Vec<_>, String>>()?;
        return Ok(Some((floor, loops)));
    }
    Ok(None)
}

/// Point `p` of plan `floor` in the coordinates of plan `ceiling`, over the same place.
fn on_ceiling(dp: &DrawingProject, floor: Id, ceiling: Id, p: Point2) -> Result<Point2, String> {
    let (Some(from), Some(to)) = (dp.view(floor), dp.view(ceiling)) else { return Err("no such plan".to_owned()) };
    plan_global_to_local_xy(&to, plan_local_to_global_xy(&from, p)?)
}

/// The extents of the walls ceiling plan `id` shows, in its own coordinates; empty for any other view.
pub(crate) fn ceiling_extents(d: &Drawing, id: Id) -> Bounds2 {
    let walls = DrawingProject::new(d).ok().and_then(|dp| floor_under(&dp, id, &[]).ok().flatten());
    Bounds2::from_points(walls.into_iter().flat_map(|(_, loops)| loops).flatten().map(|p| Vec2::new(p.x, p.y)))
}

/// The building's outlines and marked courtyards in global X and Y, as a site plan shows them, whose own
/// coordinates those are: the [`outside_loops`] of the
/// level whose floor is nearest 0, the higher on a tie, among those with a placed plan whose walls
/// close, from the first such plan in document order. Empty with no closed walls. `known` holds the
/// sides already worked out.
pub(crate) fn site_loops(dp: &DrawingProject, known: &[(Id, WallSides)]) -> Result<Vec<Vec<Point2>>, String> {
    let doc = dp.document();
    let mut levels: Vec<_> = doc.levels.iter().collect();
    levels.sort_by(|a, b| {
        let (za, zb) = (a.floor_elevation.value, b.floor_elevation.value);
        za.abs().total_cmp(&zb.abs()).then(zb.total_cmp(&za)).then(a.order.total_cmp(&b.order))
    });
    for level in levels {
        for v in &doc.views {
            let AnyView::Plan(plan) = v else { continue };
            if !matches!(&plan.placement, Some(Placement::Plan { level_id, .. }) if *level_id == level.id) {
                continue;
            }
            let sides = sides_of(dp, known, plan.id);
            let Some(view) = dp.view(plan.id).filter(|_| !sides.outlines.is_empty()) else { continue };
            return outside_loops(&sides, false).iter().map(|f| f.iter().map(|&p| plan_local_to_global_xy(&view, p)).collect()).collect();
        }
    }
    Ok(Vec::new())
}

/// The [`site_loops`] as a site plan's annotation draws them, or the faces of [`floor_under`] as a ceiling plan's does.
fn site_outline(loops: &[Vec<Point2>]) -> Vec<Item> {
    let mut out = Vec::new();
    for f in loops {
        let at: Vec<Vec3> = f.iter().map(|q| v(q.x, q.y)).collect();
        out.extend(at.iter().zip(at.iter().cycle().skip(1)).filter(|(a, b)| !near(**a, **b)).map(|(a, b)| Item::Outline(*a, *b)));
    }
    out
}

/// A setback as a dimension: its line from the building to the lot, reading upright, and the arrowhead size
/// it has when it is too short for its style's.
struct SetbackDim {
    wall: Vec2,
    foot: Vec2,
    rotation: f64,
    scale: f64,
    arrow: Option<f64>,
}

impl SetbackDim {
    fn new(set: &DimStyle, s: &Setback, scale: f64) -> SetbackDim {
        let (wall, foot) = (Vec2::new(s.wall.x, s.wall.y), Vec2::new(s.foot.x, s.foot.y));
        let out = (foot - wall).normalized();
        let turn = out.x < -1e-9 || (out.x <= 1e-9 && out.y < 0.0);
        let len = wall.dist(foot);
        // Arrowheads that do not fit between the points would stand outside them, past the lot line.
        let arrow = (len <= 2.0 * set.arrow_size * scale + 1e-6).then(|| len / (2.5 * scale));
        let up = if turn { -out } else { out };
        SetbackDim { wall, foot, rotation: up.y.atan2(up.x), scale, arrow }
    }

    /// The dimension moved `by`, its number's middle at `number` before the move.
    fn item(&self, by: Vec2, number: Option<Vec2>) -> Item {
        let at = |p: Vec2| (p + by).to3(0.0);
        let (a, b, number) = (at(self.wall), at(self.foot), number.map(at));
        match self.arrow {
            None => Item::Dim(a, b, self.rotation, b, self.scale, number),
            Some(size) => Item::ShortDim(a, b, self.rotation, b, self.scale, number, size),
        }
    }

    /// The places its number may take, best first, with what the dimension then covers: along its line where it fits;
    /// else past the building's end of the line, or beside the line and just inside the lot.
    fn numbers(&self, d: &Drawing, style: &str, set: &DimStyle) -> Vec<(Option<Vec2>, Shape)> {
        let drawn = |number: Option<Vec2>| match entity_in(&self.item(Vec2::ZERO, number), style) {
            EntityKind::Dimension(dm) => dimension_in(d, &dm),
            _ => DimGeometry::default(),
        };
        let gap = CLEAR_MM * k(self.scale);
        let (len, out, across) = (self.wall.dist(self.foot), (self.foot - self.wall).normalized(), Vec2::from_angle(self.rotation).perp());
        let g = drawn(None);
        let here = dim_shape(&g);
        let half = here.boxes.first().map_or(0.0, |b| b.reach(out));
        let (along, lift) = ((g.text_pos - self.wall).dot(out), (g.text_pos - self.wall).dot(across));
        let play = len / 2.0 - self.arrow.unwrap_or(set.arrow_size) * self.scale - half;
        let at = |along: f64, lift: f64| Some(self.wall + out * along + across * lift);
        if half == 0.0 {
            return vec![(None, here)];
        }
        let places: Vec<Option<Vec2>> = if play >= 0.0 && (along - len / 2.0).abs() <= half.min(len) / 2.0 {
            let shift = play.min(len / 6.0);
            let moved = if shift > gap { vec![at(len / 2.0 - shift, lift), at(len / 2.0 + shift, lift)] } else { Vec::new() };
            std::iter::once(None).chain(moved).collect()
        } else {
            let past = (set.text_gap * self.scale).max(1.5 * gap) + half;
            // A number the style centres on its line stands off it here.
            let aside = if lift.abs() < g.text_height / 2.0 { g.text_height + gap } else { lift.abs() };
            vec![at(-past, lift), at(len - gap - half, aside), at(len - gap - half, -aside)]
        };
        places.into_iter().map(|n| (n, dim_shape(&drawn(n)))).collect()
    }
}

/// Site plan `site`'s setback dimensions at 1:`scale`, one per side of its lot that has a setback
/// ([`crate::lot::setbacks`], LAMB T868); none without a lot. Those at a corner of the building stand where they are; one
/// from a wall moves along it, clear of what is drawn, of `standing` and of the dimensions before it, and
/// where no other's line crosses its own. No number stands outside the lot while it has a place inside.
fn setback_items(d: &Drawing, site: Id, building: &[Vec<Point2>], standing: &[Item], scale: f64) -> Vec<Item> {
    if building.is_empty() {
        return Vec::new();
    }
    let Some(lot) = lot_outline(d, site, building) else { return Vec::new() };
    let (round, gap, style) = (sampled(&lot), CLEAR_MM * k(scale), current_dim_style(d));
    let set = d.dim_style(&style).cloned().unwrap_or_default();
    let (mut found, _) = setbacks(&lot, building);
    let slides = |s: &Setback| s.reach != Point2::default();
    found.sort_by_key(slides);
    let mut taken = Taken::default();
    taken.add(&drawn_shape(d, &view_block_name(site)).0);
    taken.add(&shape_of(&text_font(d), standing));
    let mut lines: Vec<(Point2, Point2)> = Vec::new();
    let mut out = Vec::new();
    for s in &found {
        let dim = SetbackDim::new(&set, s, scale);
        let numbers = dim.numbers(d, &style, &set);
        let reach = Vec2::new(s.reach.x, s.reach.y);
        // The first of `ALONG` is the middle.
        let tries = ALONG.iter().take(if slides(s) { ALONG.len() } else { 1 });
        let places: Vec<((Vec2, Option<Vec2>), Shape)> = tries
            .flat_map(|t| {
                let by = reach * (2.0 * t - 1.0);
                numbers.iter().map(move |(number, shape)| ((by, *number), shape.moved(by)))
            })
            .collect();
        let line = |by: Vec2| {
            let at = |p: Vec2| Point2 { x: p.x + by.x, y: p.y + by.y };
            (at(dim.wall), at(dim.foot))
        };
        let crossed = |by: Vec2| {
            let (a, b) = line(by);
            lines.iter().any(|(p, q)| cross(a, b, *p, *q))
        };
        let inside = |shape: &Shape| shape.boxes.iter().all(|b| holds(&round, &b.corners().map(|c| Point2 { x: c.x, y: c.y })));
        // Inside the lot and crossing no other; else inside the lot; else anywhere.
        let placed = (0..3).find_map(|slack| {
            let fine = |p: &&((Vec2, Option<Vec2>), Shape)| (slack > 0 || !crossed(p.0.0)) && (slack > 1 || inside(&p.1));
            first_clear(&taken, gap, places.iter().filter(fine).cloned())
        });
        if let Some(((by, number), shape)) = placed {
            taken.add(&shape);
            lines.push(line(by));
            out.push(dim.item(by, number));
        }
    }
    out
}

/// What view `id` wants, in write order: a plan its cut symbols, opening marks and room tags, a vertical view
/// its level lines (an elevation then its opening marks, a section last its wall type tags and the rooms it cuts), and either the box of each enlarged area; a detail in `detail_note_views` its layer
/// notes ([`crate::detailnotes`]); nothing for an unplaced plan or vertical view or any other detail.
/// A site plan's is not from here: see [`plan_changes`].
fn wanted(
    dp: &DrawingProject,
    id: Id,
    sheet_of: &dyn Fn(Id) -> Option<String>,
    marks: &[PlanMark],
    elevation: &[ElevationMark],
    (rooms, sides): (&[RoomTag], &[(Id, WallSides)]),
    tags: &[WallTag],
) -> Result<Vec<Item>, String> {
    let d = dp.drawing();
    if dp.view(id).is_some_and(|v| v.kind == ViewKind::Detail) {
        if !dp.document().detail_note_views.contains(&id) {
            return Ok(Vec::new());
        }
        let at = |p: lamb_core::geometry::Point2| v(p.x, p.y);
        let mut out = Vec::new();
        for n in crate::detailnotes::notes(d, id, view_scale(d, dp.document(), id)) {
            out.extend(n.leader.windows(2).map(|w| Item::Line(at(w[0]), at(w[1]))));
            out.push(Item::Label(at(n.at), n.text, n.height));
        }
        return Ok(out);
    }
    let Some(view) = dp.view(id).filter(|v| v.placement.is_some()) else { return Ok(Vec::new()) };
    let scale = view_scale(d, dp.document(), id);
    if view.kind == ViewKind::Vertical {
        let mut standing = Standing::new(dp, id, scale, elevation)?;
        let before = standing.items.len();
        crate::heightmarks::place(dp, id, scale, &mut standing);
        let marks = shape_of(&standing.font, standing.items.get(before..).unwrap_or_default());
        place_section_tags(tags, id, k(scale), &marks, &mut standing);
        crate::sectionrooms::place(dp, id, scale, rooms, sides, &mut standing);
        return Ok(broken_round_texts(d, &view_block_name(id), standing.items, 0..standing.levels, standing.whole, k(scale)));
    }
    plan_items(dp, id, sheet_of, marks, (rooms, sides), tags)
}

/// A section's or elevation's annotation as it is made: the level lines, opening marks, dimensions, grids and
/// enlarged areas' boxes, which stand where they are, then each mark placed clear of what is there.
pub(crate) struct Standing<'a> {
    d: &'a Drawing,
    id: Id,
    pub(crate) font: TextFont,
    pub(crate) items: Vec<Item>,
    /// How many of the first `items` are level lines and their names.
    levels: usize,
    /// The boxes of room names and wall type tags, which a line breaks round as one.
    whole: Vec<Turned>,
    /// What is drawn in the view, and all that is taken: gathered when the first mark asks.
    gathered: Option<(Shape, Taken)>,
}

impl<'a> Standing<'a> {
    pub(crate) fn new(dp: &'a DrawingProject, id: Id, scale: f64, elevation: &[ElevationMark]) -> Result<Standing<'a>, String> {
        let d = dp.drawing();
        let mut out = level_lines(d, dp, id, scale);
        let levels = level_items(&out);
        let height = CUT_TEXT_MM * k(scale);
        out.extend(elevation.iter().filter(|m| m.view == id).map(|m| Item::Text(v(m.at.x, m.at.y), m.mark.clone(), height)));
        if dp.document().auto_dim_elevations.contains(&id) {
            let at = |p: lamb_core::geometry::Point2| v(p.x, p.y);
            out.extend(
                crate::autodim::elevation(d, dp, id, k(scale))
                    .into_iter()
                    .map(|d| Item::Dim(at(d.a), at(d.b), d.rotation, at(d.line_at), scale, None)),
            );
        }
        if dp.document().auto_dim_sections.contains(&id) {
            let at = |p: lamb_core::geometry::Point2| v(p.x, p.y);
            out.extend(
                crate::autodim::section(d, dp, id, k(scale)).into_iter().map(|d| Item::Dim(at(d.a), at(d.b), d.rotation, at(d.line_at), scale, None)),
            );
        }
        out.extend(grid_items(d, dp, id, true, false, k(scale))?);
        out.extend(enlarged_boxes(d, id, scale));
        Ok(Standing { d, id, font: text_font(d), items: out, levels, whole: Vec::new(), gathered: None })
    }

    /// What is drawn in the view, and everything a mark keeps clear of.
    pub(crate) fn gathered(&mut self) -> &(Shape, Taken) {
        self.gathered.get_or_insert_with(|| {
            let (drawn, _) = drawn_shape(self.d, &view_block_name(self.id));
            let mut taken = Taken::default();
            taken.add(&drawn);
            taken.add(&shape_of(&self.font, &self.items));
            let style = current_dim_style(self.d);
            for i in self.items.iter().filter(|i| matches!(i, Item::Dim(..))) {
                if let EntityKind::Dimension(dm) = entity_in(i, &style) {
                    taken.add(&dim_shape(&dimension_in(self.d, &dm)));
                }
            }
            (drawn, taken)
        })
    }

    /// Adds a mark's `items`; the marks after it keep clear of them.
    pub(crate) fn add(&mut self, items: Vec<Item>) {
        if let Some((_, taken)) = &mut self.gathered {
            taken.add(&shape_of(&self.font, &items));
        }
        // A room's label is texts alone, and only a tag's outline has six sides.
        let sides = items.iter().filter(|i| matches!(i, Item::Line(..))).count();
        if sides == 0 || sides == 6 {
            self.whole.extend(tag_shape(&self.font, &items).boxes);
        }
        self.items.extend(items);
    }
}

/// What view `id`'s framing sheet adds to its assembly block: nothing without one or for a view not placed.
fn framing_items(dp: &DrawingProject, id: Id, marks: &[PlanMark]) -> Result<Vec<Item>, String> {
    let d = dp.drawing();
    let Some(view) = dp.view(id).filter(|v| v.placement.is_some()) else { return Ok(Vec::new()) };
    if d.block(&assembly_block_name(id)).is_none_or(|b| b.entities.is_empty()) {
        return Ok(Vec::new());
    }
    let scale = assembly_scale(d, dp.document(), id);
    let f = k(scale);
    match view.kind {
        ViewKind::Detail => return Ok(Vec::new()),
        ViewKind::Vertical => {
            let mut out = grid_items(d, dp, id, true, true, f)?;
            let levels = level_lines(d, dp, id, scale);
            let named = out.len()..out.len() + level_items(&levels);
            out.extend(levels);
            return Ok(broken_round_texts(d, &assembly_block_name(id), out, named, Vec::new(), f));
        }
        _ => {}
    }
    let font = text_font(d);
    let mut out = grid_items(d, dp, id, false, true, f)?;
    let mut dims = PlanDims::new(d, &crate::autodim::dims_of(dp, id, f, &[Kind::Exterior, Kind::Grid]), scale);
    let mut taken = Taken::default();
    taken.add(&drawn_shape(d, &assembly_block_name(id)).0);
    taken.add(&shape_of(&font, &out));
    out.extend(place_marks(&font, marks, id, f, &mut taken));
    dims.place_strings(&mut taken);
    out.extend(dims.items(&taken));
    Ok(out)
}

/// The opening marks of plan `plan`, each at the first of its places clear of `taken`, which they join.
fn place_marks(font: &TextFont, marks: &[PlanMark], plan: Id, f: f64, taken: &mut Taken) -> Vec<Item> {
    let (height, gap) = (CUT_TEXT_MM * f, CLEAR_MM * f);
    let mut mark_items = Vec::new();
    for m in marks.iter().filter(|m| m.plan == plan) {
        let (near, aside) = (MARK_OFFSET_MM * f, m.width / 2.0 + MARK_ASIDE_MM * f);
        let place = |o: f64, s: f64| {
            let item = Item::Text(v(m.at.x + m.out.x * o - m.out.y * s, m.at.y + m.out.y * o + m.out.x * s), m.mark.clone(), height);
            let shape = shape_of(font, std::slice::from_ref(&item));
            (item, shape)
        };
        // A mark beside an upright wall may need more room than the usual distance leaves it.
        let reach = place(0.0, 0.0).1.boxes.first().map_or(0.0, |b| b.reach(Vec2::new(m.out.x, m.out.y)));
        let far = near.max(m.wall_width / 2.0 + reach + 1.5 * gap);
        let square = [near, far, -near, -far].map(|o| (o, 0.0));
        let shifted = [near, far, -near, -far].into_iter().flat_map(|o| [(o, aside), (o, -aside)]);
        let places: Vec<(Item, Shape)> = square.into_iter().chain(shifted).map(|(o, s)| place(o, s)).collect();
        let apart = places.iter().find(|(_, s)| taken.boxes_apart(s, MARK_APART_MM * f) && taken.met(s, gap, 1) == 0).cloned();
        if let Some((item, shape)) = apart.or_else(|| first_clear(taken, gap, places)) {
            taken.add(&shape);
            mark_items.push(item);
        }
    }
    mark_items
}

/// Placed plan `plan`'s items, each kind placed clear of what the module doc says comes before it.
fn plan_items(
    dp: &DrawingProject,
    plan: Id,
    sheet_of: &dyn Fn(Id) -> Option<String>,
    marks: &[PlanMark],
    (rooms, sides): (&[RoomTag], &[(Id, WallSides)]),
    tags: &[WallTag],
) -> Result<Vec<Item>, String> {
    let d = dp.drawing();
    let is_ceiling = dp.document().is_ceiling_plan(plan);
    let scale = view_scale(d, dp.document(), plan);
    let f = k(scale);
    let (height, gap) = (CUT_TEXT_MM * f, CLEAR_MM * f);
    let font = text_font(d);
    let mut cut_lines = compute_cut_lines_for_view(dp, plan)?;
    if is_ceiling {
        cut_lines.retain(|c| !is_elevation(dp, c.source_view_id));
    }
    // Each cut line's symbol; an elevation's marker is placed after the strings.
    let mut cuts: Vec<Vec<Item>> = cut_lines
        .iter()
        .map(|c| {
            if is_elevation(dp, c.source_view_id) {
                return Vec::new();
            }
            let sheet = sheet_of(c.source_view_id);
            cut_symbol(&font, v(c.from.x, c.from.y), v(c.to.x, c.to.y), (c.gaze_dir.x, c.gaze_dir.y), &c.name, sheet.as_deref(), f)
        })
        .collect();
    let mut labels: Vec<Vec<Item>> = Vec::new();
    for r in rooms.iter().filter(|r| r.plan == plan) {
        labels.push(room_tag_items(v(r.at.x, r.at.y), &r.name, &r.number, &area_text(r.area_m2), height));
    }
    let mut walls = Vec::new();
    if let Some((floor, loops)) = floor_under(dp, plan, sides)? {
        walls = site_outline(&loops);
        for r in dp.document().rooms.iter().filter(|r| r.plan == floor) {
            let at = on_ceiling(dp, floor, plan, r.at)?;
            // The finish and height as typed; never the plan's own cut.
            let typed = [r.ceiling.as_str(), r.height.as_str()].into_iter().filter(|t| !t.is_empty());
            let lines: Vec<&str> = [r.name.as_str(), r.number.as_str()].into_iter().chain(typed).collect();
            labels.push(room_lines(v(at.x, at.y), &lines, height));
        }
    }
    let (mut room_tags, mut room_boxes) = (Vec::new(), Vec::new());
    for tag in labels {
        room_boxes.extend(Turned::upright(&tag.iter().fold(Bounds2::EMPTY, |b, i| b.union(&item_bounds(&font, i)))));
        room_tags.extend(tag);
    }
    let grids = grid_items(d, dp, plan, false, false, f)?;
    let enlarged = enlarged_boxes(d, plan, scale);
    let spans = if is_ceiling { Vec::new() } else { crate::autodim::plan_dims(dp, plan, f) };
    let mut dims = PlanDims::new(d, &spans, scale);

    let mut taken = Taken::default();
    let mut stops = Stops::default();
    if !dims.spans.is_empty() || !cuts.is_empty() || marks.iter().any(|m| m.plan == plan) || tags.iter().any(|t| t.plan == plan) {
        let (drawn, written) = drawn_shape(d, &view_block_name(plan));
        taken.add(&drawn);
        stops = written;
        // A room tag is one box: a piece of line beside its number would read as a digit.
        stops.boxes.extend(room_boxes);
        for items in cuts.iter().chain([&room_tags, &grids, &enlarged]) {
            taken.add(&shape_of(&font, items));
        }
    }

    let mark_items = place_marks(&font, marks, plan, f, &mut taken);
    dims.place_strings(&mut taken);

    for (c, slot) in cut_lines.iter().zip(&mut cuts).filter(|(c, _)| is_elevation(dp, c.source_view_id)) {
        let sheet = sheet_of(c.source_view_id);
        let (from, to) = (Vec2::new(c.from.x, c.from.y), Vec2::new(c.to.x, c.to.y));
        let (mid, along) = (from.mid(to), (to - from).normalized());
        let marker = |at: Vec2| elevation_marker(&font, at.to3(0.0), (c.gaze_dir.x, c.gaze_dir.y), &c.name, sheet.as_deref(), f);
        let shape = shape_of(&font, &marker(mid));
        let (half, past) = (from.dist(to) / 2.0, MARKER_STEP_MM * f);
        let places = steps_either_way(MARKER_STEP_MM * f, half)
            .chain([half, -half, half + past, -half - past])
            .map(|s| (mid + along * s, shape.moved(along * s)));
        if let Some((at, shape)) = first_clear(&taken, gap, places) {
            taken.add(&shape);
            *slot = marker(at);
        }
    }

    dims.place_inside(&mut taken);

    let mut tag_symbols = Vec::new();
    for t in tags.iter().filter(|t| t.plan == plan) {
        if let Some(symbol) = place_tag(&font, t, f, &taken) {
            taken.add(&tag_shape(&font, &symbol));
            tag_symbols.extend(symbol);
        }
    }

    let mut out: Vec<Item> = Vec::new();
    for (c, symbol) in cut_lines.iter().zip(cuts) {
        let mut symbol = symbol.into_iter();
        // A section's first item is its long line.
        if !is_elevation(dp, c.source_view_id)
            && let Some(line) = symbol.next()
        {
            match line {
                Item::Line(from, to) => out.extend(broken_line(from, to, &stops, f).into_iter().map(|(a, b)| Item::Line(a, b))),
                other => out.push(other),
            }
        }
        out.extend(symbol);
    }
    for part in [walls, mark_items, tag_symbols, room_tags, dims.items(&taken), grids, enlarged] {
        out.extend(part);
    }
    Ok(out)
}

/// What a line breaks round: boxes of text, and bubbles' circles by middle and radius.
#[derive(Default)]
struct Stops {
    boxes: Vec<Turned>,
    circles: Vec<(Vec2, f64)>,
}

/// How many of the first of [`level_lines`]' items are levels' and ceilings' lines and their names: all before the dimensions.
fn level_items(items: &[Item]) -> usize {
    items.iter().take_while(|i| matches!(i, Item::LevelLine(..) | Item::Label(..))).count()
}

/// A section's, elevation's or their framing sheet's `items`, each level line (those among `levels`) and grid
/// line in the pieces [`broken_line`] leaves of it round the texts and bubbles drawn in block `name`, those of `items`
/// and the boxes of `whole`. A level's name breaks grid lines alone, so none is left without its line.
fn broken_round_texts(d: &Drawing, name: &str, items: Vec<Item>, levels: std::ops::Range<usize>, whole: Vec<Turned>, f: f64) -> Vec<Item> {
    if levels.is_empty() && !items.iter().any(|i| matches!(i, Item::CenterLine(..))) {
        return items;
    }
    let font = text_font(d);
    let mut stops = written(d, name).stops;
    stops.boxes.extend(whole);
    let mut names = Vec::new();
    for (n, i) in items.iter().enumerate() {
        match i {
            Item::Circle(c, r) | Item::GridCircle(c, r) => stops.circles.push((c.xy(), *r)),
            _ if levels.contains(&n) => names.extend(shape_of(&font, std::slice::from_ref(i)).boxes),
            _ => stops.boxes.extend(shape_of(&font, std::slice::from_ref(i)).boxes),
        }
    }
    let others = stops.boxes.len();
    stops.boxes.extend(names);
    let for_levels = Stops { boxes: stops.boxes.iter().take(others).copied().collect(), circles: stops.circles.clone() };
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        match i {
            Item::LevelLine(a, b) => out.extend(broken_line(a, b, &for_levels, f).into_iter().map(|(a, b)| Item::LevelLine(a, b))),
            Item::CenterLine(a, b) => out.extend(broken_line(a, b, &stops, f).into_iter().map(|(a, b)| Item::CenterLine(a, b))),
            other => out.push(other),
        }
    }
    out
}

/// The line from `from` to `to`, less what lies within [`CLEAR_MM`] × `f` of
/// `stops`. [`LINE_END_MM`] × `f` stays at each end whatever is there, and a piece between two gaps shorter than
/// [`PIECE_MM`] × `f` is left out.
fn broken_line(from: Vec3, to: Vec3, stops: &Stops, f: f64) -> Vec<(Vec3, Vec3)> {
    let (a, b, gap, end) = (from.xy(), to.xy(), CLEAR_MM * f, LINE_END_MM * f);
    let (len, u) = (a.dist(b), (b - a).normalized());
    let on_boxes = stops.boxes.iter().filter_map(|t| t.within(a, b, gap)).map(|(s, e)| (s * len, e * len));
    let on_circles = stops.circles.iter().filter_map(|&(c, r)| {
        let (along, off, reach) = ((c - a).dot(u), (c - a).cross(u), r + gap);
        (off.abs() < reach).then(|| (along - (reach * reach - off * off).sqrt(), along + (reach * reach - off * off).sqrt()))
    });
    let kept = on_boxes.chain(on_circles).map(|(s, e)| (s.max(end), e.min(len - end)));
    let mut gaps: Vec<(f64, f64)> = kept.filter(|(s, e)| e - s > TOLERANCE.coincidence_mm).collect();
    gaps.sort_by(|p, q| p.0.total_cmp(&q.0));
    let at = |s: f64| v(from.x + u.x * s, from.y + u.y * s);
    let mut out = Vec::new();
    let (mut start, mut reached) = (from, 0.0f64);
    for (s, e) in gaps {
        if s - reached >= PIECE_MM * f {
            out.push((start, at(s)));
        }
        if e > reached {
            (start, reached) = (at(e), e);
        }
    }
    out.push((start, to));
    out
}

/// `0`, then `step` one way and the other, `2 * step` one way and the other, no further than `reach`.
pub(crate) fn steps_either_way(step: f64, reach: f64) -> impl Iterator<Item = f64> {
    let n = if step > 0.0 { (reach / step + 1e-9).floor().max(0.0) as i32 } else { 0 };
    std::iter::once(0.0).chain((1..=n).flat_map(move |i| [f64::from(i) * step, f64::from(-i) * step]))
}

/// What `items` cover, a dimension left out: a box per text and circle, and the lines.
pub(crate) fn shape_of(font: &TextFont, items: &[Item]) -> Shape {
    let mut out = Shape::default();
    for i in items {
        match i {
            Item::Line(a, b) | Item::CenterLine(a, b) | Item::LevelLine(a, b) | Item::Outline(a, b) => out.lines.push((a.xy(), b.xy())),
            Item::Text(..) | Item::Narrow(..) | Item::Label(..) | Item::GridText(..) => out.boxes.extend(Turned::upright(&item_bounds(font, i))),
            Item::Circle(c, r) | Item::GridCircle(c, r) => out.boxes.push(Turned::circle(c.xy(), *r)),
            Item::Dim(..) | Item::ShortDim(..) => {}
        }
    }
    out
}

/// What dimension geometry `g` covers: its number, turned as it is, and its dimension line and arrows. Its extension
/// lines may cross anything.
fn dim_shape(g: &DimGeometry) -> Shape {
    let ink = g.text.iter().flatten().chain(g.text_glyphs.iter().flatten().flatten()).copied();
    let drawn = g.lines.iter().zip(&g.line_roles).filter(|(_, role)| **role == DimLine::Dim);
    Shape { boxes: Turned::round(ink, g.text_angle).into_iter().collect(), lines: drawn.flat_map(|(l, _)| pieces(l)).collect() }
}

/// The straight pieces of a run of points.
fn pieces(points: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    points.iter().copied().zip(points.iter().copied().skip(1))
}

/// The box round single-line text `t`, turned as it is; `None` for one stretched between two points.
fn text_box(d: &Drawing, t: &Text) -> Option<Turned> {
    let font = cadcraft_render::style_font(&d.text_style(&t.style).cloned().unwrap_or_default());
    let (w, h) = (text_width(&font, &t.value, t.height, t.width_factor), t.height);
    let start = match t.halign {
        HAlign::Left => 0.0,
        HAlign::Center | HAlign::Middle => -0.5,
        HAlign::Right => -1.0,
        HAlign::Aligned | HAlign::Fit => return None,
    };
    // A bottom-justified text's baseline is a third of its height above its point.
    let foot = match (t.halign, t.valign) {
        (HAlign::Middle, _) | (_, VAlign::Middle) => -0.5,
        (_, VAlign::Baseline) => 0.0,
        (_, VAlign::Bottom) => 1.0 / 3.0,
        (_, VAlign::Top) => -1.0,
    };
    let at = if t.halign == HAlign::Left && t.valign == VAlign::Baseline { t.insert } else { t.align_pt.unwrap_or(t.insert) };
    let axis = Vec2::from_angle(t.rotation);
    let middle = at.xy() + axis * ((start + 0.5) * w) + axis.perp() * ((foot + 0.5) * h);
    (w > 0.0).then_some(Turned { middle, axis, half: Vec2::new(w / 2.0, h / 2.0) })
}

/// What [`written`] finds in a block.
#[derive(Default)]
struct Written<'a> {
    /// Its texts, drawn dimensions' numbers and detail bubbles.
    stops: Stops,
    /// Its dimensions' lines and arrows.
    dim_lines: Vec<(Vec2, Vec2)>,
    /// Its multileaders, and everything else that draws lines.
    notes: Vec<&'a Entity>,
    lines: Vec<&'a Entity>,
}

/// The texts and detail bubbles of block `name`, and the entities still to be drawn for their lines.
fn written<'a>(d: &'a Drawing, name: &str) -> Written<'a> {
    let Written { mut stops, mut dim_lines, mut notes, mut lines } = Written::default();
    let mut cache = BlockBoundsCache::default();
    let block = d.block(name);
    for e in block.into_iter().flat_map(|b| b.entities.iter()).filter(|e| d.in_extents(e)) {
        match &e.kind {
            EntityKind::Text(t) => {
                stops.boxes.extend(text_box(d, t).or_else(|| Turned::upright(&extent_bounds_cached(d, e, &mut cache))));
            }
            EntityKind::MText(_) | EntityKind::Table(_) | EntityKind::Tolerance(_) => {
                stops.boxes.extend(Turned::upright(&extent_bounds_cached(d, e, &mut cache)));
            }
            EntityKind::Dimension(dm) => {
                let shape = dim_shape(&dimension_in(d, dm));
                stops.boxes.extend(shape.boxes);
                dim_lines.extend(shape.lines);
            }
            EntityKind::Insert(i) => {
                stops.boxes.extend(i.attribs.iter().filter(|a| !a.invisible).filter_map(|a| text_box(d, &a.text)));
                if i.block.eq_ignore_ascii_case(BUBBLE_BLOCK) {
                    stops.circles.push((i.insert.xy(), BUBBLE_RADIUS_MM * i.scale.x.abs()));
                } else {
                    lines.push(e);
                }
            }
            EntityKind::MLeader(m) => {
                if let Some(t) = &m.text {
                    let mut text = Entity::clone(e);
                    text.kind = EntityKind::MText(t.clone());
                    stops.boxes.extend(Turned::upright(&extent_bounds_cached(d, &text, &mut cache)));
                }
                notes.push(e);
            }
            EntityKind::Hatch(_)
            | EntityKind::Solid(_)
            | EntityKind::Trace(_)
            | EntityKind::Point(_)
            | EntityKind::Image(_)
            | EntityKind::Wipeout(_)
            | EntityKind::Viewport(_)
            | EntityKind::Ray(_)
            | EntityKind::XLine(_) => {}
            _ => lines.push(e),
        }
    }
    Written { stops, dim_lines, notes, lines }
}

/// What is drawn in block `name`: a box round each text and detail bubble, and every line, curves as
/// chords. Hatches, fills, points and images are left out. Its texts and bubbles are also given by themselves.
fn drawn_shape(d: &Drawing, name: &str) -> (Shape, Stops) {
    let Written { stops, dim_lines, notes, lines } = written(d, name);
    let mut out = Shape { boxes: Vec::new(), lines: dim_lines };
    let opts = Options { tolerance: CHORD_MM, linetypes: false, fill: false, text: false, ..Options::default() };
    // A multileader's text is part of it, so it is drawn: its glyphs are boxes when filled and lines when not.
    let written = Options { fill: true, text: true, ..opts.clone() };
    for (entities, opts) in [(lines, opts), (notes, written)] {
        if entities.is_empty() {
            continue;
        }
        let list = cadcraft_render::build_entities(d, entities, &opts);
        for p in &list.prims {
            let range = p.start as usize..p.start as usize + p.len as usize;
            match p.kind {
                PrimKind::Polyline => out.lines.extend(list.verts.get(range).into_iter().flat_map(pieces)),
                PrimKind::Tris => {
                    let round = Bounds2::from_points(list.tris.get(range).into_iter().flatten().copied());
                    out.boxes.extend(Turned::upright(&round));
                }
                _ => {}
            }
        }
    }
    out.boxes.extend(&stops.boxes);
    out.boxes.extend(stops.circles.iter().map(|(c, r)| Turned::circle(*c, *r)));
    (out, stops)
}

/// One of a plan's strings of dimensions: which of its spans, its numbers that are not where the style puts them,
/// and what it covers, at the place its spans give.
struct Row {
    spans: std::ops::Range<usize>,
    numbers: Vec<Option<Vec2>>,
    shape: Shape,
}

/// Where a number too wide for a span at the end of its string goes.
#[derive(Clone, Copy, PartialEq)]
enum Ends {
    Beyond,
    SecondRow,
}

/// A string's spans with each number too wide for its own (its length less two arrows) moved: at an end of
/// the string, when `ends` is [`Ends::Beyond`], past that end in line with the others; else into a second row one and a half text heights
/// further from the line, on the outside, centred on its span or the least along that clears the numbers
/// already there. A number that fits stands `along` its span, half way being where the style puts it. `spans` starts
/// at `first` of the plan's.
fn string_row(d: &Drawing, style: &str, first: usize, spans: &[DimSpan], scale: f64, ends: Ends, along: f64) -> Row {
    let set = d.dim_style(style).cloned().unwrap_or_default();
    let (arrow, gap) = (set.arrow_size * scale, (set.text_gap * scale).max(1.5 * CLEAR_MM * k(scale)));
    let at = |p: Point2| v(p.x, p.y);
    let dim = |s: &DimSpan, number: Option<Vec2>| {
        dimension_in(d, &rotated_dim(at(s.a), at(s.b), s.rotation, at(s.line_at), scale, style, number.map(|n| n.to3(0.0))))
    };
    let mut order: Vec<(f64, f64, usize)> = spans
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let u = Vec2::from_angle(s.rotation);
            let (a, b) = (at(s.a).xy().dot(u), at(s.b).xy().dot(u));
            (a.min(b), a.max(b), i)
        })
        .collect();
    order.sort_by(|x, y| x.0.total_cmp(&y.0));
    let last = order.len().saturating_sub(1);
    let mut numbers = vec![None; spans.len()];
    let mut shape = Shape::default();
    let mut second: Vec<(f64, f64)> = Vec::new();
    for (n, (lo, hi, i)) in order.iter().copied().enumerate() {
        let Some(s) = spans.get(i) else { continue };
        let g = dim(s, None);
        let here = dim_shape(&g);
        let (u, across) = (Vec2::from_angle(s.rotation), Vec2::from_angle(s.rotation).perp());
        let mid = (lo + hi) / 2.0;
        let half = here.boxes.first().map_or(0.0, |b| b.reach(u));
        let wide = half > 0.0 && (2.0 * half > hi - lo - 2.0 * arrow || (g.text_pos.dot(u) - mid).abs() > half.min(hi - lo) / 2.0);
        let line = at(s.line_at).xy().dot(across);
        let lift = g.text_pos.dot(across) - line;
        let play = (hi - lo) / 2.0 - arrow - half;
        if !wide && (along == 0.5 || half == 0.0 || play < CLEAR_MM * k(scale)) {
            shape.add(here);
            continue;
        }
        let beyond = ends == Ends::Beyond;
        let (along, lift) = if !wide {
            (mid + ((along - 0.5) * (hi - lo)).clamp(-play, play), lift)
        } else if beyond && n == last {
            (hi + gap + half, lift)
        } else if beyond && n == 0 {
            (lo - gap - half, lift)
        } else {
            let out = match s.place {
                Place::Out { out, .. } => at(out).xy().dot(across),
                _ => lift,
            };
            let side = if out < 0.0 { -1.0 } else { 1.0 };
            // A number on the wall's side of its line goes over to the other side.
            let lift = if lift * side < 0.0 { -lift } else { lift + side * 1.5 * g.text_height };
            let apart = half + CLEAR_MM * k(scale);
            let clears = |c: &f64| second.iter().all(|(a, b)| c + apart <= a + 1e-6 || c - apart >= b - 1e-6);
            let places = second.iter().flat_map(|(a, b)| [a - apart, b + apart]).chain([mid]).filter(clears);
            let along = places.min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs())).unwrap_or(mid);
            second.push((along - half, along + half));
            (along, lift)
        };
        let number = u * along + across * (line + lift);
        shape.add(dim_shape(&dim(s, Some(number))));
        if let Some(slot) = numbers.get_mut(i) {
            *slot = Some(number);
        }
    }
    Row { spans: first..first + spans.len(), numbers, shape }
}

/// A plan's generated dimensions while they are placed: every span and, per string, how it stands.
struct PlanDims<'a> {
    d: &'a Drawing,
    style: String,
    scale: f64,
    spans: Vec<DimSpan>,
    /// Per span, how far it moves and the middle of its number, before the move.
    placed: Vec<(Vec2, Option<Vec2>)>,
}

impl<'a> PlanDims<'a> {
    fn new(d: &'a Drawing, dims: &[(crate::autodim::Kind, DimSpan)], scale: f64) -> PlanDims<'a> {
        let spans: Vec<DimSpan> = dims.iter().map(|(_, s)| *s).collect();
        PlanDims { d, style: current_dim_style(d), scale, placed: vec![(Vec2::ZERO, None); spans.len()], spans }
    }

    /// The strings whose first span is one of `kind`.
    fn rows(&self, ends: Ends, along: f64, kind: impl Fn(&Place) -> bool) -> Vec<Row> {
        let mut first = 0;
        let mut out = Vec::new();
        for spans in self.spans.chunk_by(|a, b| a.string == b.string) {
            if spans.first().is_some_and(|s| kind(&s.place)) {
                out.push(string_row(self.d, &self.style, first, spans, self.scale, ends, along));
            }
            first += spans.len();
        }
        out
    }

    fn put(&mut self, row: &Row, by: Vec2) {
        for (slot, number) in self.placed.iter_mut().skip(row.spans.start).zip(&row.numbers) {
            *slot = (by, *number);
        }
    }

    /// Places the strings beside walls, after those that stay: each stack from its wall outward, a string at least
    /// [`STRING_APART_MM`] beyond the one before it.
    fn place_strings(&mut self, taken: &mut Taken) {
        let f = k(self.scale);
        for row in self.rows(Ends::Beyond, 0.5, |p| matches!(p, Place::Stay)) {
            taken.add(&row.shape);
            self.put(&row, Vec2::ZERO);
        }
        let mut stacks: Vec<(usize, Vec<(u8, f64, Vec2, bool, Row)>)> = Vec::new();
        for row in self.rows(Ends::Beyond, 0.5, |p| matches!(p, Place::Out { .. })) {
            let Some(Place::Out { out, off, stack, rank, carried }) = self.spans.get(row.spans.start).map(|s| s.place) else { continue };
            let one = (rank, off, Vec2::new(out.x, out.y), carried, row);
            match stacks.iter_mut().find(|s| s.0 == stack) {
                Some(s) => s.1.push(one),
                None => stacks.push((stack, vec![one])),
            }
        }
        for (_, mut strings) in stacks {
            strings.sort_by_key(|s| s.0);
            let mut before: Option<f64> = None;
            for (_, off, out, carried, row) in strings {
                let from = before.map_or(crate::autodim::INNER_STRING_MM * f, |b| b + STRING_APART_MM * f);
                let reach = before.unwrap_or(0.0) + STRING_REACH_MM * f;
                let step = STRING_STEP_MM * f;
                let n = ((reach - from) / step + 1e-9).floor().max(0.0) as u32;
                // A wall's own string first where it stood alone.
                let own = (!carried && off >= from - 1e-6).then_some(off);
                let places = own.into_iter().chain((0..=n).map(|i| from + f64::from(i) * step)).map(|p| (p, row.shape.moved(out * (p - off))));
                if let Some((p, shape)) = first_clear(taken, CLEAR_MM * f, places) {
                    taken.add(&shape);
                    self.put(&row, out * (p - off));
                    before = Some(p);
                }
            }
        }
    }

    /// Places the clear and locating dimensions along the walls they run between. A number too wide at the end
    /// of one tries both beyond the end and the second row, since a wall is usually there; when no place is clear, a
    /// number that fits tries a third and two thirds along its span, since a line square to it may cross them all.
    fn place_inside(&mut self, taken: &mut Taken) {
        let inside = |p: &Place| matches!(p, Place::Along { .. });
        let variants: Vec<Vec<Row>> = [0.5, 1.0 / 3.0, 2.0 / 3.0]
            .into_iter()
            .flat_map(|along| [Ends::Beyond, Ends::SecondRow].map(|ends| self.rows(ends, along, inside)))
            .collect();
        for n in 0..variants.first().map_or(0, Vec::len) {
            let mut rows: Vec<&Row> = Vec::new();
            for r in variants.iter().filter_map(|v| v.get(n)) {
                if !rows.iter().any(|q| q.numbers == r.numbers) {
                    rows.push(r);
                }
            }
            let start = rows.first().and_then(|r| self.spans.get(r.spans.start));
            let Some(Place::Along { run, at }) = start.map(|s| s.place) else { continue };
            let run = Vec2::new(run.x, run.y);
            let places = rows.iter().flat_map(|r| {
                std::iter::once(at).chain(ALONG).map(move |t| {
                    let by = run * (t - at);
                    ((by, *r), r.shape.moved(by))
                })
            });
            if let Some(((by, r), shape)) = first_clear(taken, CLEAR_MM * k(self.scale), places) {
                taken.add(&shape);
                self.put(r, by);
            }
        }
    }

    /// The dimensions where they were placed. An extension line that would cross one of the boxes `taken` starts
    /// past the last of them: the measured point moves square to the dimension, which measures the same.
    fn items(&self, taken: &Taken) -> Vec<Item> {
        let gap = CLEAR_MM * k(self.scale);
        let one = |(s, (by, number)): (&DimSpan, &(Vec2, Option<Vec2>))| {
            let at = |p: Point2| v(p.x + by.x, p.y + by.y);
            let measured = |p: Point2| {
                let Place::Out { out, carried: false, .. } = s.place else { return at(p) };
                let (from, out) = (Vec2::new(p.x, p.y), Vec2::new(out.x, out.y));
                let foot = from + out * (at(s.line_at).xy() - from).dot(out);
                from.lerp(foot, taken.past(from, foot, gap)).to3(0.0)
            };
            Item::Dim(measured(s.a), measured(s.b), s.rotation, at(s.line_at), self.scale, number.map(|n| (n + *by).to3(0.0)))
        };
        self.spans.iter().zip(&self.placed).map(one).collect()
    }
}

/// `true` when view `id` is an elevation.
pub(crate) fn is_elevation(dp: &DrawingProject, id: Id) -> bool {
    dp.document().views.iter().any(|w| matches!(w, AnyView::Vertical(x) if x.id == id && x.intent == VerticalIntent::Elevation))
}

/// `"+0"`, `"+3000"`, `"-2700"`: signed whole millimetres, never `-0`.
pub(crate) fn signed_mm(z: f64) -> String {
    let r = z.round();
    format!("{:+.0}", if r == 0.0 { 0.0 } else { r })
}

/// `true` when `e`, in a view's block, is drawn building: not a tag, a reference line, an outside
/// point, a repeat, a bubble, written annotation of any kind, or anything whose resolved role is
/// annotation, datum or reference.
fn is_building(dp: &DrawingProject, e: &Entity) -> bool {
    let written = match &e.kind {
        EntityKind::Insert(i) => i.block.eq_ignore_ascii_case(BUBBLE_BLOCK),
        EntityKind::Text(_)
        | EntityKind::MText(_)
        | EntityKind::Dimension(_)
        | EntityKind::Leader(_)
        | EntityKind::MLeader(_)
        | EntityKind::Table(_)
        | EntityKind::Tolerance(_) => true,
        _ => false,
    };
    if written {
        return false;
    }
    let Ok(data) = read_entity_data(&e.common) else { return false };
    data.detail_tag.is_none()
        && data.detail_ref.is_none()
        && !data.outside
        && data.repeat.is_none()
        && !matches!(resolve_entity_role(dp.layers(), data.role, &e.common.layer), LineRole::Annotation | LineRole::Datum | LineRole::Reference)
}

/// The extents of what [`is_building`] in view `id`'s block, counted as [`Drawing::extents`] counts.
fn building_extents(d: &Drawing, dp: &DrawingProject, id: Id) -> Bounds2 {
    let mut cache = BlockBoundsCache::default();
    let block = d.block(&view_block_name(id));
    block
        .into_iter()
        .flat_map(|b| b.entities.iter())
        .filter(|e| d.in_extents(e) && is_building(dp, e))
        .fold(Bounds2::EMPTY, |b, e| b.union(&extent_bounds_cached(d, e, &mut cache)))
}

/// The ceiling plans' marks among the `levels`' heights: each ceiling's elevation, its label, and whether that stands
/// under its own line, `height` high. Plans within `TOLERANCE.height_agreement_mm` share one, their names joined; one at a
/// level has none. `y_of` is where an elevation is drawn. A label goes under where the one next above leaves it no room.
fn ceiling_marks(dp: &DrawingProject, levels: &[f64], y_of: &dyn Fn(f64) -> f64, height: f64) -> Vec<(f64, String, bool)> {
    let doc = dp.document();
    let agree = |a: f64, b: f64| (a - b).abs() <= TOLERANCE.height_agreement_mm;
    let mut ceilings: Vec<(f64, &str)> = doc
        .views
        .iter()
        .filter_map(|v| match v {
            AnyView::Plan(p) if doc.is_ceiling_plan(p.id) => match &p.placement {
                Some(Placement::Plan { cut_elevation, .. }) => Some((*cut_elevation, p.name.as_str())),
                _ => None,
            },
            _ => None,
        })
        .filter(|(z, _)| !levels.iter().any(|l| agree(*z, *l)))
        .collect();
    ceilings.sort_by(|a, b| a.0.total_cmp(&b.0)); // stable: document order at one height
    let mut shared: Vec<(f64, String)> = Vec::new();
    for (z, name) in ceilings {
        match shared.last_mut() {
            Some((at, names)) if agree(*at, z) => {
                names.push_str(", ");
                names.push_str(name);
            }
            _ => shared.push((z, name.to_owned())),
        }
    }
    // Every line with whether its label is under it, the levels' first; the ceilings from the top down.
    let mut placed: Vec<(f64, bool)> = levels.iter().map(|z| (y_of(*z), false)).collect();
    shared.sort_by(|a, b| y_of(b.0).total_cmp(&y_of(a.0)));
    let mut out: Vec<(f64, String, bool)> = Vec::new();
    for (z, names) in shared {
        let y = y_of(z);
        let above = placed.iter().filter(|(at, _)| *at > y).min_by(|a, b| a.0.total_cmp(&b.0));
        // A label reaches 1.5 heights from its line.
        let under = above.is_some_and(|(at, hangs)| {
            let room = if *hangs { 3.0 } else { 1.5 };
            at - y < room * height
        });
        placed.push((y, under));
        out.push((z, format!("{names} {}", signed_mm(z)), under));
    }
    out.reverse();
    out
}

/// Placed vertical view `id`'s level lines at 1:`scale`: per LEVEL (by `order`, then id) a LINE at
/// its projected floor elevation across the view's building ([`building_extents`]) ±[`LEVEL_OVERRUN_MM`] and on
/// under the longest label, then its label ([`level_mark`]). Then the same for each ceiling ([`ceiling_marks`]), which no
/// dimension measures. Then the floor-to-floor dimensions between consecutive levels, a top span from the top
/// level to the building's highest drawn geometry when that is above it, and, when that chain has
/// two or more spans, an overall dimension from the lowest level to that top (LAMB T715). Geometry
/// below the lowest level is not dimensioned. A view with no building drawn wants none.
fn level_lines(d: &Drawing, dp: &DrawingProject, id: Id, scale: f64) -> Vec<Item> {
    let Some(view) = dp.view(id) else { return Vec::new() };
    let ext = building_extents(d, dp, id);
    if ext.is_empty() {
        return Vec::new();
    }
    let f = k(scale);
    let (x0, x1) = (ext.min.x - LEVEL_OVERRUN_MM * f, ext.max.x + LEVEL_OVERRUN_MM * f);
    let mut levels: Vec<_> = dp.document().levels.iter().collect();
    levels.sort_by(|a, b| a.order.total_cmp(&b.order).then(a.id.0.cmp(&b.id.0)));
    let y_of = |z: f64| vertical_uz_to_local(&view, Uz { u: 0.0, z }).y;
    let (font, height, gap) = (text_font(d), LEVEL_TEXT_MM * f, LEVEL_TEXT_GAP_MM * f);
    let labels: Vec<(f64, String)> =
        levels.iter().map(|l| (l.floor_elevation.value, format!("{} {}", l.name, signed_mm(l.floor_elevation.value)))).collect();
    let mut zs: Vec<f64> = levels.iter().map(|l| l.floor_elevation.value).collect();
    let ceilings = ceiling_marks(dp, &zs, &y_of, height);
    let longest =
        labels.iter().map(|(_, s)| s).chain(ceilings.iter().map(|(_, s, _)| s)).map(|s| text_width(&font, s, height, 1.0)).fold(0.0, f64::max);
    // The lines' right end, where the dimensions' extension lines begin.
    let end = x1 + longest.max(LEVEL_DIM_OFFSET_MM * f - gap);
    let mut out: Vec<Item> = labels.into_iter().flat_map(|(z, s)| level_mark((x0, x1, end), y_of(z), s, height)).collect();
    for (z, s, under) in ceilings {
        let [line, mut label] = level_mark((x0, x1, end), y_of(z), s, height);
        if let Item::Label(at, ..) = &mut label
            && under
        {
            at.y -= 2.0 * height;
        }
        out.extend([line, label]);
    }
    zs.sort_by(f64::total_cmp);
    let mut spans = 0;
    for w in zs.windows(2) {
        if w[1] - w[0] > TOLERANCE.coincidence_mm {
            let (a, b) = (v(end, y_of(w[0])), v(end, y_of(w[1])));
            out.push(Item::Dim(a, b, std::f64::consts::FRAC_PI_2, dim_line_pt(b, scale), scale, None));
            spans += 1;
        }
    }
    let (Some(&lo), Some(&hi)) = (zs.first(), zs.last()) else { return out };
    let (y_lo, y_hi) = (y_of(lo), y_of(hi));
    // The highest drawn geometry, on the side of the top level away from the lowest one.
    let up = if y_hi >= y_lo { 1.0 } else { -1.0 };
    let top = if up > 0.0 { ext.max.y } else { ext.min.y };
    if (top - y_hi) * up > TOLERANCE.coincidence_mm {
        let (a, b) = (v(end, y_hi), v(end, top));
        out.push(Item::Dim(a, b, std::f64::consts::FRAC_PI_2, dim_line_pt(b, scale), scale, None));
        spans += 1;
        if spans >= 2 {
            let (a, b) = (v(end, y_lo), v(end, top));
            out.push(Item::Dim(a, b, std::f64::consts::FRAC_PI_2, overall_line_pt(b, scale), scale, None));
        }
    }
    out
}

fn text(at: Vec3, value: &str, height: f64, halign: HAlign) -> Text {
    Text {
        insert: at,
        align_pt: Some(at),
        height,
        value: value.into(),
        rotation: 0.0,
        width_factor: 1.0,
        oblique: 0.0,
        style: "Standard".into(),
        halign,
        valign: VAlign::Middle,
        backwards: false,
        upside_down: false,
    }
}

/// The lineweight of item `i`: the one SHEETSET gives a drawn line of its role ([`role_lineweight`]).
fn weight_of(i: &Item) -> Lineweight {
    let role = match i {
        Item::CenterLine(..) | Item::GridCircle(..) | Item::GridText(..) => LineRole::Datum,
        Item::Outline(..) => LineRole::Seen,
        Item::Line(..)
        | Item::LevelLine(..)
        | Item::Text(..)
        | Item::Narrow(..)
        | Item::Label(..)
        | Item::Dim(..)
        | Item::ShortDim(..)
        | Item::Circle(..) => LineRole::Annotation,
    };
    role_lineweight(role).unwrap_or(Lineweight::ByLayer)
}

/// Whether the drafter chose a lineweight for the layer block `of` is inserted on: its generated
/// entities are then ByLayer.
fn weight_chosen(d: &Drawing, of: Holder) -> bool {
    d.layer(&of.shown_with()).is_some_and(|l| l.lineweight != Lineweight::Default)
}

/// The linetype and linetype scale of a generated line that is not continuous.
fn linetype_of(i: &Item) -> Option<(&'static str, f64)> {
    match i {
        Item::CenterLine(..) => Some((GRID_LINETYPE, GRID_LTSCALE)),
        Item::LevelLine(..) => Some((LEVEL_LINETYPE, LEVEL_LTSCALE)),
        _ => None,
    }
}

/// The common properties item `i` is written with: layer `0`, its lineweight, and its linetype and
/// scale ([`linetype_of`]).
pub(crate) fn common_of(i: &Item) -> Common {
    let common = Common { layer: LAYER.into(), lineweight: weight_of(i), ..Common::default() };
    match linetype_of(i) {
        Some((linetype, ltscale)) => Common { linetype: linetype.into(), ltscale, ..common },
        None => common,
    }
}

/// Loads into `d` from the standard library each linetype `items` are written in ([`linetype_of`])
/// that `d` lacks.
pub(crate) fn ensure_linetypes<'a>(d: &mut Drawing, items: impl Iterator<Item = &'a Item>) {
    for (name, _) in items.filter_map(linetype_of) {
        if d.linetype(name).is_some() {
            continue;
        }
        if let Some(lt) = cadcraft_doc::library::standard_linetypes_for(d).into_iter().find(|l| l.name.eq_ignore_ascii_case(name)) {
            d.linetypes.push(lt);
        }
    }
}

/// The entity item `i` is written as; a dimension takes style `Standard`.
pub(crate) fn entity_of(i: &Item) -> EntityKind {
    entity_in(i, "Standard")
}

/// The dimension style generated dimensions take: `d`'s current one, which LAMBPROJECT sizes, or
/// `Standard` when the header names one `d` lacks.
fn current_dim_style(d: &Drawing) -> String {
    d.dim_style(&d.header.str("DIMSTYLE", "Standard")).map_or_else(|| "Standard".to_owned(), |st| st.name.clone())
}

/// [`entity_of`], a dimension taking style `dim_style`.
fn entity_in(i: &Item, dim_style: &str) -> EntityKind {
    match i {
        Item::Line(a, b) | Item::CenterLine(a, b) | Item::LevelLine(a, b) | Item::Outline(a, b) => EntityKind::Line(Line { a: *a, b: *b }),
        Item::Text(at, s, h) | Item::GridText(at, s, h) => EntityKind::Text(text(*at, s, *h, HAlign::Center)),
        Item::Narrow(at, s, h, factor) => EntityKind::Text(Text { width_factor: *factor, ..text(*at, s, *h, HAlign::Center) }),
        Item::Label(at, s, h) => EntityKind::Text(text(*at, s, *h, HAlign::Left)),
        Item::Dim(a, b, rotation, line_at, scale, number) => {
            EntityKind::Dimension(rotated_dim(*a, *b, *rotation, *line_at, *scale, dim_style, *number))
        }
        Item::ShortDim(a, b, rotation, line_at, scale, number, arrow) => {
            let mut dm = rotated_dim(*a, *b, *rotation, *line_at, *scale, dim_style, *number);
            dm.overrides.insert("arrowSize".to_owned(), serde_json::json!(arrow));
            EntityKind::Dimension(dm)
        }
        Item::Circle(center, radius) | Item::GridCircle(center, radius) => EntityKind::Circle(Circle { center: *center, radius: *radius }),
    }
}

/// Where a floor-to-floor dimension's line, vertical from the lower to the upper level line's right
/// end, passes at 1:`scale`: level with `b`,
/// [`LEVEL_TEXT_GAP_MM`] right.
fn dim_line_pt(b: Vec3, scale: f64) -> Vec3 {
    v(b.x + LEVEL_TEXT_GAP_MM * k(scale), b.y)
}

/// Where the overall-height dimension's line, lowest level to the view's top (LAMB T715), passes at
/// 1:`scale`: level with `b`, [`LEVEL_DIM_OFFSET_MM`] outside the floor-to-floor chain.
fn overall_line_pt(b: Vec3, scale: f64) -> Vec3 {
    v(b.x + (LEVEL_TEXT_GAP_MM + LEVEL_DIM_OFFSET_MM) * k(scale), b.y)
}

/// A linear dimension from `a` to `b` at `rotation` and 1:`scale`, as DIMLINEAR draws one: `defpt`
/// the point `line_at` on the dimension line, measured text, style `style` with DIMSCALE overridden
/// to `scale` and DIMDEC to 0 (whole millimetres), never associative.
/// Its number's middle is `number`, or where the style puts it.
fn rotated_dim(a: Vec3, b: Vec3, rotation: f64, line_at: Vec3, scale: f64, style: &str, number: Option<Vec3>) -> Dimension {
    let mut overrides = serde_json::Map::new();
    overrides.insert("scale".to_owned(), serde_json::json!(scale));
    overrides.insert("decimals".to_owned(), serde_json::json!(0));
    Dimension {
        kind: DimKind::Linear { rotation },
        defpt: line_at,
        text_mid: number.unwrap_or(Vec3::ZERO),
        p13: a,
        p14: b,
        p15: Vec3::ZERO,
        p16: Vec3::ZERO,
        text: String::new(),
        style: style.into(),
        measurement: 0.0,
        text_rotation: 0.0,
        user_text_pos: number.is_some(),
        block: None,
        insertion_point: Vec3::ZERO,
        overrides,
        assoc: Vec::new(),
        marks: Default::default(),
    }
}

/// `true` when `dm` is a linear dimension at `rotation` (or its reverse) whose dimension line passes
/// through `line_at`.
fn same_dim_line(dm: &Dimension, rotation: f64, line_at: Vec3) -> bool {
    let DimKind::Linear { rotation: got } = dm.kind else { return false };
    let (sin, cos) = rotation.sin_cos();
    (got - rotation).sin().abs() <= TOLERANCE.angle_deg.to_radians().sin()
        && ((dm.defpt.x - line_at.x) * sin - (dm.defpt.y - line_at.y) * cos).abs() <= TOLERANCE.coincidence_mm
}

/// `true` when `a` and `b` are the same size or scale, whatever a file round trip did to the last
/// few bits.
fn same_size(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// `true` when `e` has the linetype and scale item `i` is written with ([`linetype_of`]), a continuous one's
/// being any but those the block generates.
fn same_linetype(e: &Entity, i: &Item) -> bool {
    let is = |name: &str| e.common.linetype.eq_ignore_ascii_case(name);
    match linetype_of(i) {
        Some((name, ltscale)) => is(name) && same_size(e.common.ltscale, ltscale),
        None => !is(GRID_LINETYPE) && !is(LEVEL_LINETYPE),
    }
}

/// `true` when `block` holds exactly `want`, in order: each on layer `0` with its own lineweight
/// ([`common_of`]), or ByLayer when the view's layer has one (`chosen`), LINE ends, TEXT
/// alignment points and DIMENSION points within [`TOLERANCE`]`.coincidence_mm`, the same text
/// strings, heights and width factors, and every dimension at the wanted rotation and line with measured text,
/// style `dim_style`, the wanted DIMSCALE, no decimals and its number where wanted.
fn block_matches(block: &Block, want: &[Item], dim_style: &str, chosen: bool) -> bool {
    block.entities.len() == want.len()
        && block.entities.iter().zip(want).all(|(e, w)| {
            e.common.layer == LAYER
                && e.common.lineweight == if chosen { Lineweight::ByLayer } else { weight_of(w) }
                && match (&e.kind, w) {
                    (EntityKind::Line(l), Item::Line(a, b) | Item::CenterLine(a, b) | Item::LevelLine(a, b) | Item::Outline(a, b)) => {
                        same_linetype(e, w) && near(l.a, *a) && near(l.b, *b)
                    }
                    (EntityKind::Text(t), Item::Text(at, s, h) | Item::GridText(at, s, h)) => {
                        t.halign == HAlign::Center
                            && near(t.align_pt.unwrap_or(t.insert), *at)
                            && t.value == *s
                            && same_size(t.height, *h)
                            && same_size(t.width_factor, 1.0)
                    }
                    (EntityKind::Text(t), Item::Narrow(at, s, h, factor)) => {
                        t.halign == HAlign::Center
                            && near(t.align_pt.unwrap_or(t.insert), *at)
                            && t.value == *s
                            && same_size(t.height, *h)
                            && same_size(t.width_factor, *factor)
                    }
                    (EntityKind::Text(t), Item::Label(at, s, h)) => {
                        t.halign == HAlign::Left && near(t.align_pt.unwrap_or(t.insert), *at) && t.value == *s && same_size(t.height, *h)
                    }
                    (
                        EntityKind::Dimension(dm),
                        Item::Dim(a, b, rotation, line_at, scale, number) | Item::ShortDim(a, b, rotation, line_at, scale, number, _),
                    ) => {
                        let set = DimStyle::default().with_overrides(&dm.overrides);
                        same_dim_line(dm, *rotation, *line_at)
                            && near(dm.p13, *a)
                            && near(dm.p14, *b)
                            && dm.text.is_empty()
                            && dm.style.eq_ignore_ascii_case(dim_style)
                            && same_size(set.scale, *scale)
                            && set.decimals == 0
                            && dm.user_text_pos == number.is_some()
                            && number.is_none_or(|n| near(dm.text_mid, n))
                            && match w {
                                Item::ShortDim(.., arrow) => same_size(set.arrow_size, *arrow),
                                _ => true,
                            }
                    }
                    (EntityKind::Circle(c), Item::Circle(at, r) | Item::GridCircle(at, r)) => near(c.center, *at) && same_size(c.radius, *r),
                    _ => false,
                }
        })
}

/// The block's canonical model-space INSERT: at the origin, scale 1, on the layer it is shown with.
/// Added only when model space has no INSERT of the block.
fn ensure_insert(d: &mut Drawing, of: Holder) {
    let name = of.block();
    if d.model.iter().any(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == name)) {
        return;
    }
    let layer = of.shown_with();
    d.ensure_layer(&layer);
    let insert = Insert {
        clip: None,
        block: name,
        insert: Vec3::ZERO,
        scale: Vec3::new(1.0, 1.0, 1.0),
        rotation: 0.0,
        attribs: Vec::new(),
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
    };
    let handle = d.new_handle();
    d.model.push(Entity { handle, common: Common { layer, ..Common::default() }, kind: EntityKind::Insert(insert) });
}

fn replace_block(d: &mut Drawing, of: Holder, items: &[Item]) -> Result<(), String> {
    let name = of.block();
    d.blocks.insert(name.clone(), Arc::new(Block::new(&name)));
    let space = Space::Block(name);
    ensure_linetypes(d, items.iter());
    let dim_style = current_dim_style(d);
    let chosen = weight_chosen(d, of);
    for i in items {
        let mut common = common_of(i);
        if chosen {
            common.lineweight = Lineweight::ByLayer;
        }
        d.add(&space, common, entity_in(i, &dim_style)).map_err(|e| e.to_string())?;
    }
    ensure_insert(d, of);
    Ok(())
}

/// Per annotation block that must change: which it is and its wanted items.
fn plan_changes(d: &Drawing) -> Result<Vec<(Holder, Vec<Item>)>, String> {
    let dp = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let doc = dp.document();
    let blocks: Vec<(Id, String)> = doc.views.iter().map(|v| (v.id(), view_block_name(v.id()))).collect();
    let refs = sheet_refs(d, &blocks);
    let sheet_of = |id: Id| refs.iter().find(|(v, _, _)| *v == id).map(|(_, n, l)| format!("{n}/{l}"));
    let (marks, elevation) = marks(&dp);
    let (rooms, sides) = room_tags_and_sides(d);
    let tags = wall_tags(d);
    let building = if doc.views.iter().any(|v| doc.is_site_plan(v.id())) { site_loops(&dp, &sides)? } else { Vec::new() };
    let site = site_outline(&building);
    let dim_style = current_dim_style(d);
    let mut out = Vec::new();
    for p in doc.views.iter().map(AnyView::id) {
        let want = if doc.is_site_plan(p) {
            let scale = view_scale(d, doc, p);
            let mut want: Vec<Item> = site.iter().cloned().chain(enlarged_boxes(d, p, scale)).collect();
            if doc.auto_dim_plans.contains(&p) {
                want.extend(setback_items(d, p, &building, &want, scale));
            }
            want
        } else {
            wanted(&dp, p, &sheet_of, &marks, &elevation, (&rooms, &sides), &tags)?
        };
        for (of, want) in [(Holder::View(p), want), (Holder::Framing(p), framing_items(&dp, p, &marks)?)] {
            let changed = match d.block(&of.block()) {
                Some(b) => !block_matches(b, &want, &dim_style, weight_chosen(d, of)),
                None => !want.is_empty(),
            };
            if changed {
                out.push((of, want));
            }
        }
    }
    Ok(out)
}

/// The extents of what view `id`'s framing sheet adds to its assembly block: the block's, or in a drawing
/// no command has given one yet, those it will have.
pub(crate) fn framing_extents(d: &Drawing, id: Id) -> Bounds2 {
    let of = Holder::Framing(id);
    if d.block(&of.block()).is_some() {
        return d.extents(&Space::Block(of.block()));
    }
    let made = || {
        let dp = DrawingProject::new(d).map_err(|e| e.to_string())?;
        let items = framing_items(&dp, id, &marks(&dp).0)?;
        let mut with = d.clone();
        replace_block(&mut with, of, &items)?;
        Ok::<_, String>(with.extents(&Space::Block(of.block())))
    };
    made().unwrap_or(Bounds2::EMPTY)
}

/// `true` when [`annotation_observer`] would change nothing.
#[cfg(test)]
pub(crate) fn settled(d: &Drawing) -> Result<bool, String> {
    plan_changes(d).map(|t| t.is_empty())
}

/// The after-command observer: every view's [`annotation_block_name`] and [`framing_annotation_block_name`] blocks made to equal its
/// wanted annotation — untouched when it already does, rewritten (and given its INSERT) when not,
/// emptied but kept when the view now wants nothing. The drawing is written back only when some
/// block changed; an error is echoed and changes nothing. Height marks whose line is gone are
/// dropped first ([`crate::heightmarks::drop_lost`]).
pub fn annotation_observer(s: &mut Session, _before: &Arc<Drawing>) {
    crate::heightmarks::drop_lost(s);
    let todo = match s.doc().map_err(|e| e.to_string()).and_then(plan_changes) {
        Ok(t) if t.is_empty() => return,
        Ok(t) => t,
        Err(e) => {
            s.echo(format!("LAMB annotations: {e}"));
            return;
        }
    };
    let Ok(current) = s.doc() else { return };
    let mut after = current.clone();
    for (p, items) in &todo {
        if let Err(e) = replace_block(&mut after, *p, items) {
            s.echo(format!("LAMB annotations: {e}"));
            return;
        }
    }
    if let Ok(d) = s.doc_mut() {
        *d = after;
    }
}

/// The annotation of the view whose block `space` edits, as an overlay in the view's local
/// coordinates. Empty for any other space and for a view without an annotation block.
pub(crate) fn draw(d: &Drawing, space: &Space, opts: &Options) -> DisplayList {
    let block = crate::overlays::view_id(space).and_then(|id| d.block(&annotation_block_name(id)));
    let Some(block) = block else { return DisplayList { bounds: Bounds2::EMPTY, ..DisplayList::default() } };
    cadcraft_render::build_entities(d, block.entities.iter().map(|e| &**e), &Options { view: None, ..opts.clone() })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::overlays::lamb_overlay;
    use crate::schema::read_document;
    use cadcraft_render::build_plot;
    use serde_json::{Value, json};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn is_vertical(k: &DimKind) -> bool {
        matches!(k, DimKind::Linear { rotation } if (rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9)
    }

    /// LAMBPROJECT's placed ground-floor plan, edited, with section `A-A` cut from (0,0) to
    /// (5000,0); observers installed. Returns (session, plan, section).
    fn fixture() -> T<(Session, Id, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        Ok((s, plan, sec))
    }

    fn block_of(s: &Session, plan: Id) -> Option<Arc<Block>> {
        s.doc().ok()?.blocks.get(&annotation_block_name(plan)).cloned()
    }

    /// The block's content as items (layer checked to be `0`).
    fn items(s: &Session, plan: Id) -> T<Vec<Item>> {
        let b = block_of(s, plan).ok_or("no annotation block")?;
        b.entities
            .iter()
            .map(|e| {
                if e.common.layer != LAYER {
                    return Err("not on layer 0".into());
                }
                let datum = Some(e.common.lineweight) == role_lineweight(LineRole::Datum);
                match &e.kind {
                    EntityKind::Line(l) if e.common.linetype == GRID_LINETYPE => Ok(Item::CenterLine(l.a, l.b)),
                    EntityKind::Line(l) if e.common.linetype == LEVEL_LINETYPE => Ok(Item::LevelLine(l.a, l.b)),
                    EntityKind::Line(l) if e.common.lineweight == Lineweight::ByLayer => Ok(Item::Outline(l.a, l.b)),
                    EntityKind::Circle(c) if datum => Ok(Item::GridCircle(c.center, c.radius)),
                    EntityKind::Text(t) if datum => Ok(Item::GridText(t.align_pt.unwrap_or(t.insert), t.value.clone(), t.height)),
                    EntityKind::Line(l) => Ok(Item::Line(l.a, l.b)),
                    EntityKind::Circle(c) => Ok(Item::Circle(c.center, c.radius)),
                    EntityKind::Text(t) if t.halign == HAlign::Left => Ok(Item::Label(t.align_pt.unwrap_or(t.insert), t.value.clone(), t.height)),
                    EntityKind::Text(t) if t.width_factor != 1.0 => {
                        Ok(Item::Narrow(t.align_pt.unwrap_or(t.insert), t.value.clone(), t.height, t.width_factor))
                    }
                    EntityKind::Text(t) => Ok(Item::Text(t.align_pt.unwrap_or(t.insert), t.value.clone(), t.height)),
                    EntityKind::Dimension(dm) if is_vertical(&dm.kind) => {
                        let scale = DimStyle::default().with_overrides(&dm.overrides).scale;
                        Ok(Item::Dim(dm.p13, dm.p14, std::f64::consts::FRAC_PI_2, dm.defpt, scale, dm.user_text_pos.then_some(dm.text_mid)))
                    }
                    _ => Err("unexpected kind".into()),
                }
            })
            .collect()
    }

    /// The opening marks in the plan's annotation block: (mark, x, y), in block order.
    pub(crate) fn mark_texts(s: &Session, plan: Id) -> T<Vec<(String, f64, f64)>> {
        let is_mark = |t: &str| t.len() == 3 && (t.starts_with('D') || t.starts_with('W')) && t[1..].bytes().all(|b| b.is_ascii_digit());
        Ok(items(s, plan)?
            .into_iter()
            .filter_map(|i| if let Item::Text(at, t, _) = i { is_mark(&t).then_some((t, at.x, at.y)) } else { None })
            .collect())
    }

    fn texts(s: &Session, plan: Id) -> T<Vec<String>> {
        Ok(items(s, plan)?.into_iter().filter_map(|i| text_of(&i)).map(|(t, _)| t).collect())
    }

    /// A text item's string and height.
    fn text_of(i: &Item) -> Option<(String, f64)> {
        match i {
            Item::Text(_, t, h) | Item::Narrow(_, t, h, _) | Item::Label(_, t, h) => Some((t.clone(), *h)),
            _ => None,
        }
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    fn inserts(s: &Session, plan: Id) -> T<Vec<String>> {
        let name = annotation_block_name(plan);
        Ok(s.doc()?.model.iter().filter(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == name)).map(|e| e.common.layer.clone()).collect())
    }

    fn close(a: Vec3, x: f64, y: f64) -> bool {
        (a.x - x).abs() < 1e-6 && (a.y - y).abs() < 1e-6
    }

    #[test]
    fn a_section_line_gets_its_cut_symbol_in_the_same_undo_step() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let n = undo_len(&s)?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let _sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert_eq!(undo_len(&s)?, n + 1);
        let it = items(&s, plan)?;
        assert_eq!(it.len(), 1 + 2 * 3 + 2, "{it:?}");
        let Item::Line(a, b) = &it[0] else { return Err("first is not the cut line".into()) };
        assert!(close(*a, 0.0, 0.0) && close(*b, 5000.0, 0.0), "{a:?} {b:?}");
        // The arrows point along the gaze, perpendicular to the cut.
        let Item::Line(e, tip) = &it[1] else { return Err("no arrow".into()) };
        assert!(close(*e, 0.0, 0.0));
        assert!((tip.x).abs() < 1e-6 && (tip.y.abs() - CUT_ARROW_MM).abs() < 1e-6, "{tip:?}");
        let gy = tip.y.signum();
        let Item::Line(t2, h) = &it[2] else { return Err("no head".into()) };
        assert!(near(*t2, *tip));
        assert!(((h.x - tip.x).hypot(h.y - tip.y) - CUT_HEAD_MM).abs() < 1e-6 && (h.y - tip.y) * gy < 0.0, "head points back: {h:?}");
        let Item::Line(e2, _) = &it[4] else { return Err("no second arrow".into()) };
        assert!(close(*e2, 5000.0, 0.0));
        let k = gy * (CUT_ARROW_MM + CUT_TEXT_GAP_MM / 2.0 + CUT_TEXT_MM / 2.0);
        assert_eq!(it[7..].to_vec(), vec![Item::Text(v(0.0, k), "A".into(), CUT_TEXT_MM), Item::Text(v(5000.0, k), "A".into(), CUT_TEXT_MM)]);
        assert_eq!(inserts(&s, plan)?, [view_block_name(plan)]);
        let ins = s.doc()?.model.iter().find(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == annotation_block_name(plan))).cloned();
        let Some(EntityKind::Insert(i)) = ins.as_deref().map(|e| &e.kind) else { return Err("no insert".into()) };
        assert_eq!((i.insert, i.scale, i.rotation), (Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0.0));

        s.undo()?;
        assert!(block_of(&s, plan).is_none() && inserts(&s, plan)?.is_empty());
        s.redo()?;
        assert_eq!(items(&s, plan)?, it);
        Ok(())
    }

    #[test]
    fn rename_and_flip_regenerate_unrelated_commands_rewrite_nothing_unplace_empties() -> R {
        let (mut s, plan, sec) = fixture()?;
        let first = items(&s, plan)?;
        let b0 = block_of(&s, plan).ok_or("no block")?;
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert!(Arc::ptr_eq(&b0, &block_of(&s, plan).ok_or("no block")?), "an unrelated command leaves the block alone");

        s.execute("viewprops", &json!({ "mode": "rename", "viewId": sec.0, "name": "B-B" }))?;
        assert_eq!(texts(&s, plan)?, ["B", "B"]);

        s.execute("viewprops", &json!({ "mode": "flip", "viewId": sec.0, "flipped": true }))?;
        let flipped = items(&s, plan)?;
        let (Item::Line(_, t0), Item::Line(_, t1)) = (&first[1], &flipped[1]) else { return Err("no arrows".into()) };
        assert!(near(*t1, v(t0.x, -t0.y)), "the arrow turns round: {t0:?} -> {t1:?}");

        s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
        assert!(items(&s, plan)?.is_empty(), "emptied");
        assert_eq!(inserts(&s, plan)?.len(), 1, "the insert stays");
        Ok(())
    }

    #[test]
    fn a_sheet_showing_the_section_adds_its_reference() -> R {
        let (mut s, plan, sec) = fixture()?;
        let n = undo_len(&s)?;
        s.execute("newsheet", &json!({ "name": "A301", "viewIds": [plan.0, sec.0] }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert_eq!(texts(&s, plan)?, ["A", "2/A301", "A", "2/A301"]);
        let it = items(&s, plan)?;
        let (Item::Text(a, ..), Item::Text(b, ..)) = (&it[7], &it[8]) else { return Err("no texts".into()) };
        assert!(close(*b, a.x, a.y - 1.5 * CUT_TEXT_MM));
        s.undo()?;
        assert_eq!(texts(&s, plan)?, ["A", "A"]);
        Ok(())
    }

    /// [`fixture`] plus elevation `North` cut on a diagonal from (0,6000) to (4000,9000), with a line
    /// drawn in it. Returns (session, plan, section, elevation).
    fn with_elevation() -> T<(Session, Id, Id, Id)> {
        let (mut s, plan, sec) = fixture()?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "North", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 6000}, "cutTo": {"x": 4000, "y": 9000} }),
        )?;
        let el = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": el.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [5000, 0]] }))?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [5000, 0]] }))?;
        s.execute("editview", &json!({}))?;
        Ok((s, plan, sec, el))
    }

    #[test]
    fn an_elevation_gets_a_marker_at_its_line_midpoint_and_a_section_keeps_its_cut_symbol() -> R {
        let (s, plan, _sec, _el) = with_elevation()?;
        let it = items(&s, plan)?;
        // The section's symbol is unchanged: its cut line and arrows come first.
        let Item::Line(a, b) = &it[0] else { return Err("first is not the cut line".into()) };
        assert!(close(*a, 0.0, 0.0) && close(*b, 5000.0, 0.0), "{a:?} {b:?}");
        assert_eq!(it.iter().filter(|i| matches!(i, Item::Text(_, t, _) if t == "A")).count(), 2);
        // No line spans the elevation's cut line.
        let (from, to) = (v(0.0, 6000.0), v(4000.0, 9000.0));
        assert!(!it.iter().any(|i| matches!(i, Item::Line(p, q) if (near(*p, from) && near(*q, to)) || (near(*p, to) && near(*q, from)))));
        // One circle at the midpoint; the apex on the gaze side, the left of from → to.
        let r = ELEV_MARK_MM;
        let circles: Vec<_> = it.iter().filter_map(|i| if let Item::Circle(c, rr) = i { Some((*c, *rr)) } else { None }).collect();
        assert_eq!(circles.len(), 1, "{it:?}");
        assert!(close(circles[0].0, 2000.0, 7500.0) && (circles[0].1 - r).abs() < 1e-9, "{circles:?}");
        let (ax, ay) = (2000.0 - 0.6 * 1.6 * r, 7500.0 + 0.8 * 1.6 * r);
        let apexes = it.iter().filter(|i| matches!(i, Item::Line(p, q) if close(*p, ax, ay) || close(*q, ax, ay))).count();
        assert_eq!(apexes, 2, "two pointer sides meet at the apex: {it:?}");
        let tangent = |p: &Vec3| {
            ((p.x - 2000.0).hypot(p.y - 7500.0) - r).abs() < 1e-6 && ((p.x - 2000.0) * (ax - p.x) + (p.y - 7500.0) * (ay - p.y)).abs() < 1e-3
        };
        let sides = it.iter().filter(|i| matches!(i, Item::Line(p, q) if (close(*p, ax, ay) && tangent(q)) || (close(*q, ax, ay) && tangent(p))));
        assert_eq!(sides.count(), 2, "both sides touch the circle and stay outside it");
        assert!(it.iter().any(|i| matches!(i, Item::Line(p, q) if close(*p, 2000.0 - r, 7500.0) && close(*q, 2000.0 + r, 7500.0))), "divider");
        // `North` is too long for the circle: it stands on the side away from the pointer.
        let name = it.iter().find_map(|i| if let Item::Text(at, t, h) = i { (t == "North").then_some((*at, *h)) } else { None }).ok_or("no name")?;
        assert!((name.1 - 0.4 * r).abs() < 1e-9 && name.0.x > 2000.0 && name.0.y < 7500.0, "{name:?}");
        assert_eq!(texts(&s, plan)?.iter().filter(|t| *t == "North").count(), 1);
        Ok(())
    }

    #[test]
    fn a_sheetset_numbers_the_marker_and_a_rename_updates_it_in_one_undo_step() -> R {
        let (mut s, plan, _sec, el) = with_elevation()?;
        s.execute("sheetset", &json!({}))?;
        let r = ELEV_MARK_MM;
        let below = |s: &Session| -> T<Vec<String>> {
            Ok(items(s, plan)?
                .into_iter()
                .filter_map(|i| {
                    if let Item::Text(at, t, _) | Item::Narrow(at, t, ..) = i {
                        close(at, 2000.0, 7500.0 - ELEV_TEXT_UP * r).then_some(t)
                    } else {
                        None
                    }
                })
                .collect())
        };
        let refs = below(&s)?;
        assert_eq!(refs.len(), 1, "{refs:?}");
        let (n, sheet) = refs[0].split_once('/').ok_or("no slash")?;
        assert!(n.parse::<u32>().is_ok() && sheet.starts_with("A2") && sheet.len() == 4, "{refs:?}");

        let n = undo_len(&s)?;
        s.execute("viewprops", &json!({ "mode": "rename", "viewId": el.0, "name": "South" }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert!(texts(&s, plan)?.iter().any(|t| t == "South"));
        assert!(!texts(&s, plan)?.iter().any(|t| t == "North"));
        s.undo()?;
        assert!(texts(&s, plan)?.iter().any(|t| t == "North"));
        Ok(())
    }

    #[test]
    fn derivation_ignores_the_block_and_a_dxf_round_trip_keeps_it() -> R {
        let (s, plan, _sec) = fixture()?;
        let d = s.doc()?;
        let mut bare = d.clone();
        bare.blocks.remove(&annotation_block_name(plan));
        let h =
            bare.model.iter().find(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == annotation_block_name(plan))).ok_or("no insert")?.handle;
        bare.model.remove(h);
        let (with, without) = (DrawingProject::new(d)?, DrawingProject::new(&bare)?);
        let ents = |p: &DrawingProject| -> String {
            use lamb_core::derivation::read::ProjectRead;
            let ids: Vec<Id> = p.views().map(|v| v.id).collect();
            ids.iter().map(|id| format!("{:?}", p.entities(*id).collect::<Vec<_>>())).collect()
        };
        assert!(!ents(&with).is_empty());
        assert_eq!(ents(&with), ents(&without));
        let markers = |p: &DrawingProject| format!("{:?}", lamb_core::derivation::markers::compute_markers_for_view(p, plan));
        assert_eq!(markers(&with), markers(&without));

        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(d).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(back.model.iter().any(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == annotation_block_name(plan))));
        assert!(plan_changes(&back)?.is_empty(), "the observer would change nothing after a round trip");
        Ok(())
    }
    /// [`fixture`] plus `Level 2` at 3000 and a 4000-wide rectangle drawn in the section from
    /// (0,0); returns (session, plan, section, level 1, level 2).
    pub(crate) fn levelled() -> T<(Session, Id, Id, Id, Id)> {
        let (mut s, plan, sec) = fixture()?;
        let l1 = read_document(s.doc()?)?.levels.first().ok_or("no level")?.id;
        let l2 =
            Id(s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000 }))?["levelId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
        Ok((s, plan, sec, l1, l2))
    }

    /// The level lines' (y, left end, label start, label) per level, in block order.
    fn levels_of(s: &Session, view: Id) -> T<Vec<(f64, f64, f64, String)>> {
        let it: Vec<Item> = items(s, view)?.into_iter().filter(|i| !matches!(i, Item::Dim(..))).collect();
        it.chunks(2)
            .map(|c| match c {
                [Item::LevelLine(a, b), Item::Label(at, t, _)] => {
                    assert!((a.y - b.y).abs() < 1e-9 && (at.y - a.y - LEVEL_TEXT_MM).abs() < 1e-9, "{c:?}");
                    let end = at.x + text_width(&text_font(s.doc()?), t, LEVEL_TEXT_MM, 1.0);
                    assert!(b.x > end - 1e-6, "the line runs under the whole label: {c:?}");
                    Ok((a.y, a.x, at.x, t.clone()))
                }
                _ => Err(format!("not a level line: {c:?}").into()),
            })
            .collect()
    }

    fn local_y(s: &Session, view: Id, z: f64) -> T<f64> {
        let d = s.doc()?;
        let dp = DrawingProject::new(d)?;
        let vr = dp.view(view).ok_or("no view")?;
        Ok(vertical_uz_to_local(&vr, Uz { u: 0.0, z }).y)
    }

    #[test]
    fn a_placed_section_gets_a_level_line_per_level_and_its_block_is_unchanged() -> R {
        let (s, plan, sec, _l1, _l2) = levelled()?;
        let (y0, y1) = (local_y(&s, sec, 0.0)?, local_y(&s, sec, 3000.0)?);
        assert!((y1 - y0 - 3000.0).abs() < 1e-6, "{y0} {y1}");
        let ext = s.doc()?.extents(&Space::Block(view_block_name(sec)));
        let (x0, x1) = (ext.min.x - LEVEL_OVERRUN_MM, ext.max.x + LEVEL_OVERRUN_MM);
        let got = levels_of(&s, sec)?;
        assert_eq!(got.len(), 2, "{got:?}");
        for ((y, a, b, t), (wy, wt)) in got.iter().zip([(y0, "Level 1 +0"), (y1, "Level 2 +3000")]) {
            assert!((y - wy).abs() < 1e-6 && (a - x0).abs() < 1e-6 && (b - x1).abs() < 1e-6, "{y} {a} {b}");
            assert_eq!(t, wt);
        }
        // The section's own block holds only what was drawn; the plan keeps its cut symbols only.
        assert_eq!(s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.len(), 1);
        assert_eq!(texts(&s, plan)?, ["A", "A"]);
        assert_eq!(inserts(&s, sec)?, [view_block_name(sec)]);
        let t = s.doc()?.block(&annotation_block_name(sec)).ok_or("no block")?;
        let Some(EntityKind::Text(tx)) = t.entities.iter().nth(1).map(|e| &e.kind) else { return Err("no label".into()) };
        assert_eq!((tx.height, tx.halign), (LEVEL_TEXT_MM, HAlign::Left));
        Ok(())
    }

    #[test]
    fn level_edits_move_and_relabel_the_line_in_one_undo_step_and_longer_geometry_widens_it() -> R {
        let (mut s, _plan, sec, l1, l2) = levelled()?;
        let before = levels_of(&s, sec)?;
        let n = undo_len(&s)?;
        s.execute("level", &json!({ "mode": "elevation", "levelId": l2.0, "floorElevationMm": 3300 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let moved = levels_of(&s, sec)?;
        assert!((moved[1].0 - local_y(&s, sec, 3300.0)?).abs() < 1e-6 && moved[1].3 == "Level 2 +3300", "{moved:?}");
        s.undo()?;
        assert_eq!(levels_of(&s, sec)?, before);

        s.execute("level", &json!({ "mode": "rename", "levelId": l1.0, "name": "Basement" }))?;
        s.execute("level", &json!({ "mode": "elevation", "levelId": l1.0, "floorElevationMm": -2700 }))?;
        assert_eq!(levels_of(&s, sec)?[0].3, "Basement -2700");

        s.execute("line", &json!({ "points": [[-2000, 500], [9000, 500]] }))?;
        let wide = levels_of(&s, sec)?;
        assert!(
            wide.iter().all(|l| (l.1 - (-2000.0 - LEVEL_OVERRUN_MM)).abs() < 1e-6 && (l.2 - (9000.0 + LEVEL_OVERRUN_MM)).abs() < 1e-6),
            "{wide:?}"
        );
        Ok(())
    }

    #[test]
    fn elevations_get_them_unplaced_verticals_and_plans_do_not_unrelated_commands_rewrite_nothing() -> R {
        let (mut s, plan, sec, _l1, _l2) = levelled()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "North", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 8000}, "cutTo": {"x": 5000, "y": 8000} }),
        )?;
        let el = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert!(block_of(&s, el).is_none_or(|b| b.entities.is_empty()), "an empty elevation wants nothing");
        s.execute("editview", &json!({ "viewId": el.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [5000, 0]] }))?;
        assert_eq!(levels_of(&s, el)?.len(), 2);
        assert!(items(&s, plan)?.iter().all(|i| !matches!(i, Item::Label(..))), "a plan gets no level lines");

        let b0 = block_of(&s, sec).ok_or("no block")?;
        s.execute("line", &json!({ "points": [[100, 100], [200, 100]] }))?;
        assert!(Arc::ptr_eq(&b0, &block_of(&s, sec).ok_or("no block")?), "an unrelated command leaves the block alone");

        s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
        assert!(items(&s, sec)?.is_empty(), "an unplaced vertical wants nothing");
        Ok(())
    }

    #[test]
    fn level_lines_change_no_marker_link_or_wall_graph_run() -> R {
        let (s, _plan, sec, _l1, _l2) = levelled()?;
        let d = s.doc()?;
        assert!(!items(&s, sec)?.is_empty());
        let mut bare = d.clone();
        bare.blocks.remove(&annotation_block_name(sec));
        let h =
            bare.model.iter().find(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == annotation_block_name(sec))).ok_or("no insert")?.handle;
        bare.model.remove(h);
        let (with, without) = (DrawingProject::new(d)?, DrawingProject::new(&bare)?);
        let all = |p: &DrawingProject| -> String {
            let ids: Vec<Id> = p.views().map(|v| v.id).collect();
            let ents: String = ids.iter().map(|id| format!("{:?}", p.entities(*id).collect::<Vec<_>>())).collect();
            let marks: String = ids.iter().map(|id| format!("{:?}", lamb_core::derivation::markers::compute_markers_for_view(p, *id))).collect();
            let params = lamb_core::derivation::walls::WallRunParams::for_vertical(p.layers());
            let walls = format!("{:?}", lamb_core::derivation::wall_junctions::wall_graph(p, sec, &params));
            format!("{ents}|{marks}|{walls}|{:?}", p.document().links)
        };
        assert_eq!(all(&with), all(&without));
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(d).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "level labels survive a DXF round trip unchanged");
        Ok(())
    }

    /// The view's floor-to-floor dimensions, in block order.
    fn dims_of(s: &Session, view: Id) -> T<Vec<Dimension>> {
        let b = block_of(s, view).ok_or("no annotation block")?;
        Ok(b.entities.iter().filter_map(|e| if let EntityKind::Dimension(d) = &e.kind { Some(d.clone()) } else { None }).collect())
    }

    /// The value CADCraft displays for `dm`, under its own style.
    fn measured(s: &Session, dm: &Dimension) -> T<f64> {
        let st = s.doc()?.dim_style(&dm.style).cloned().unwrap_or_default();
        Ok(cadcraft_render::dimension_geometry(dm, &st, 1.0).measurement)
    }

    /// The right end of the section's level lines at 1:50 × `f`, past the longest of its labels.
    fn end_at(s: &Session, view: Id, f: f64) -> T<f64> {
        let d = s.doc()?;
        let font = text_font(d);
        let longest = items(s, view)?
            .iter()
            .filter_map(|i| if let Item::Label(_, t, h) = i { Some(text_width(&font, t, *h, 1.0)) } else { None })
            .fold((LEVEL_DIM_OFFSET_MM - LEVEL_TEXT_GAP_MM) * f, f64::max);
        Ok(d.extents(&Space::Block(view_block_name(view))).max.x + LEVEL_OVERRUN_MM * f + longest)
    }

    fn x1_of(s: &Session, view: Id) -> T<f64> {
        end_at(s, view, 1.0)
    }

    #[test]
    fn consecutive_levels_get_a_vertical_floor_to_floor_dimension_measuring_their_height() -> R {
        let (s, _plan, sec, _l1, _l2) = levelled()?;
        let dims = dims_of(&s, sec)?;
        assert_eq!(dims.len(), 1, "{dims:?}");
        let (dm, x1) = (&dims[0], x1_of(&s, sec)?);
        assert!(close(dm.p13, x1, local_y(&s, sec, 0.0)?) && close(dm.p14, x1, local_y(&s, sec, 3000.0)?), "{dm:?}");
        assert!((dm.defpt.x - (x1 + LEVEL_TEXT_GAP_MM)).abs() < 1e-6);
        assert!(is_vertical(&dm.kind) && dm.text.is_empty() && dm.style == "ISO-25" && dm.assoc.is_empty() && dm.block.is_none());
        assert!((measured(&s, dm)? - 3000.0).abs() < 1e-6, "{}", measured(&s, dm)?);
        // The section's own block still holds only what was drawn.
        assert_eq!(s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.len(), 1);
        Ok(())
    }

    /// The view's level dimensions as (from y, to y, dimension-line x, measured), in block order.
    fn spans_of(s: &Session, view: Id) -> T<Vec<(f64, f64, f64, f64)>> {
        dims_of(s, view)?.iter().map(|d| Ok((d.p13.y, d.p14.y, d.defpt.x, measured(s, d)?))).collect()
    }

    fn assert_spans(s: &Session, view: Id, want: &[(f64, f64, f64, f64)]) -> R {
        let got = spans_of(s, view)?;
        assert_eq!(got.len(), want.len(), "{got:?}");
        let x1 = x1_of(s, view)?;
        for (g, w) in got.iter().zip(want) {
            let (wa, wb) = (local_y(s, view, w.0)?, local_y(s, view, w.1)?);
            assert!(
                (g.0 - wa).abs() < 1e-6
                    && (g.1 - wb).abs() < 1e-6
                    && (g.2 - (x1 + LEVEL_TEXT_GAP_MM + (w.2 - 1.0) * LEVEL_DIM_OFFSET_MM)).abs() < 1e-6
                    && (g.3 - w.3).abs() < 1e-6,
                "{got:?} vs {want:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn walls_above_the_top_level_get_a_top_span_and_an_overall_height() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        // Walls drawn only to the top level: the one floor-to-floor span and no overall.
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0)])?;
        let top = local_y(&s, sec, 5400.0)?;
        s.execute("line", &json!({ "points": [[0, 0], [0, top]] }))?;
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0), (3000.0, 5400.0, 1.0, 2400.0), (0.0, 5400.0, 2.0, 5400.0)])?;
        // Stretched taller, the top span and the overall follow.
        let n = undo_len(&s)?;
        s.execute("stretch", &json!({ "window": [[-100, top - 100.0], [100, top + 100.0]], "delta": [0, 600] }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0), (3000.0, 6000.0, 1.0, 3000.0), (0.0, 6000.0, 2.0, 6000.0)])?;
        s.undo()?;
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0), (3000.0, 5400.0, 1.0, 2400.0), (0.0, 5400.0, 2.0, 5400.0)])?;
        Ok(())
    }

    #[test]
    fn a_single_level_gets_one_top_span_and_no_overall() -> R {
        let (mut s, _plan, sec) = fixture()?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let top = local_y(&s, sec, 2700.0)?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, top], [0, top]], "closed": true }))?;
        assert_spans(&s, sec, &[(0.0, 2700.0, 1.0, 2700.0)])
    }

    #[test]
    fn levels_out_of_order_are_dimensioned_by_elevation() -> R {
        let (mut s, _plan, sec) = fixture()?;
        // Level 1 (order 0) at 0; then order 1 at 6000 and order 2 at 3000.
        s.execute("level", &json!({ "mode": "create", "name": "Roof", "floorElevationMm": 6000, "order": 1 }))?;
        s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000, "order": 2 }))?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [4000, 0]] }))?;
        let dims = dims_of(&s, sec)?;
        let spans: Vec<(f64, f64, f64)> = dims.iter().map(|d| (d.p13.y, d.p14.y, measured(&s, d).unwrap_or(f64::NAN))).collect();
        let want = [(0.0, 3000.0), (3000.0, 6000.0)].map(|(a, b)| (local_y(&s, sec, a), local_y(&s, sec, b)));
        assert_eq!(spans.len(), 2, "{spans:?}");
        for ((a, b, m), (wa, wb)) in spans.iter().zip(want) {
            assert!((a - wa?).abs() < 1e-6 && (b - wb?).abs() < 1e-6 && (m - 3000.0).abs() < 1e-6, "{spans:?}");
        }
        Ok(())
    }

    #[test]
    fn a_level_edit_moves_the_dimension_in_one_undo_step_and_unrelated_commands_leave_it() -> R {
        let (mut s, _plan, sec, _l1, l2) = levelled()?;
        let before = dims_of(&s, sec)?;
        let b0 = block_of(&s, sec).ok_or("no block")?;
        s.execute("line", &json!({ "points": [[100, 100], [200, 100]] }))?;
        assert!(Arc::ptr_eq(&b0, &block_of(&s, sec).ok_or("no block")?), "an unrelated command leaves the block alone");

        let n = undo_len(&s)?;
        s.execute("level", &json!({ "mode": "elevation", "levelId": l2.0, "floorElevationMm": 3200 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let moved = dims_of(&s, sec)?;
        assert_eq!(moved.len(), 1);
        assert!((moved[0].p14.y - local_y(&s, sec, 3200.0)?).abs() < 1e-6 && (measured(&s, &moved[0])? - 3200.0).abs() < 1e-6);
        s.undo()?;
        assert_eq!(dims_of(&s, sec)?, before);

        s.execute("level", &json!({ "mode": "elevation", "levelId": l2.0, "floorElevationMm": 0 }))?;
        // Two levels at one elevation get no floor-to-floor dimension, only the top span to the walls' 3000.
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0)])?;
        assert_eq!(levels_of(&s, sec)?.len(), 2, "but keep both level lines");
        Ok(())
    }

    #[test]
    fn one_level_gets_no_dimension() -> R {
        let (mut s, _plan, sec) = fixture()?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [4000, 0]] }))?;
        assert_eq!(levels_of(&s, sec)?.len(), 1);
        assert!(dims_of(&s, sec)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_dimensioned_section_survives_a_dxf_round_trip_and_derivation_ignores_it() -> R {
        let (s, _plan, sec, _l1, _l2) = levelled()?;
        let d = s.doc()?;
        assert_eq!(dims_of(&s, sec)?.len(), 1);
        let mut bare = d.clone();
        bare.blocks.remove(&annotation_block_name(sec));
        let (with, without) = (DrawingProject::new(d)?, DrawingProject::new(&bare)?);
        let all = |p: &DrawingProject| -> String {
            let ids: Vec<Id> = p.views().map(|v| v.id).collect();
            let ents: String = ids.iter().map(|id| format!("{:?}", p.entities(*id).collect::<Vec<_>>())).collect();
            let marks: String = ids.iter().map(|id| format!("{:?}", lamb_core::derivation::markers::compute_markers_for_view(p, *id))).collect();
            format!("{ents}|{marks}|{:?}", p.document().links)
        };
        assert_eq!(all(&with), all(&without));
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(d).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "the observer would change nothing after a round trip");
        Ok(())
    }

    /// A viewport made and rebound on a sheet: `view` alone on layout `name`, then a line far enough
    /// across `view` that VPVIEW picks 1:100. Returns the viewport's handle (hex).
    fn pushed_to_1_100(s: &mut Session, view: Id, name: &str) -> T<String> {
        let out = s.execute("newsheet", &json!({ "name": name, "viewIds": [view.0] }))?;
        let hex = out["viewports"][0].as_str().ok_or("no viewport")?.to_owned();
        assert_eq!(scale_of(s, &hex)?, 50.0);
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("line", &json!({ "points": [[0, 500], [40000, 500]] }))?;
        s.execute("vpview", &json!({ "handle": hex, "viewId": view.0 }))?;
        assert_eq!(scale_of(s, &hex)?, 100.0);
        Ok(hex)
    }

    fn scale_of(s: &Session, hex: &str) -> T<f64> {
        let h = cadcraft_doc::Handle::parse_hex(hex).ok_or("bad handle")?;
        let EntityKind::Viewport(vp) = &s.doc()?.entity(h).ok_or("gone")?.kind else { return Err("not a viewport".into()) };
        Ok(crate::sheets::viewport_scale(vp))
    }

    /// The height the number of every horizontal generated dimension of `view` is drawn at, in mm.
    fn number_heights(s: &Session, view: Id) -> T<Vec<f64>> {
        let d = s.doc()?;
        let flat = |dm: &Dimension| matches!(dm.kind, DimKind::Linear { rotation } if rotation.abs() < 1e-9);
        Ok(dims_of(s, view)?
            .iter()
            .filter(|dm| flat(dm))
            .map(|dm| {
                let b = Bounds2::from_points(cadcraft_render::dimension_in(d, dm).text.into_iter().flatten());
                b.max.y - b.min.y
            })
            .collect())
    }

    #[test]
    fn a_generated_dimensions_number_stands_3_mm_on_paper_at_1_50_and_1_100() -> R {
        let (mut s, plan, _sec) = fixture()?;
        wall_loops(
            &mut s,
            &[&[[0.0, 0.0], [4000.0, 0.0], [4000.0, 3000.0], [0.0, 3000.0]], &[[200.0, 200.0], [3800.0, 200.0], [3800.0, 2800.0], [200.0, 2800.0]]],
        )?;
        s.execute("autodim", &json!({ "view": plan.0 }))?;
        let stands = |s: &Session, want: f64| -> R {
            let hs = number_heights(s, plan)?;
            assert!(!hs.is_empty() && hs.iter().all(|h| (h - want).abs() < 0.15 * want), "{want}: {hs:?}");
            Ok(())
        };
        stands(&s, 150.0)?;
        pushed_to_1_100(&mut s, plan, "P1")?;
        stands(&s, 300.0)
    }

    #[test]
    fn dimensions_in_another_style_are_restyled_by_the_next_command() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        // As an earlier version saved them.
        let name = annotation_block_name(sec);
        let d = s.doc_mut()?;
        let mut old = Block::clone(d.blocks.get(&name).ok_or("no block")?);
        let kinds: Vec<EntityKind> = old.entities.iter().map(|e| e.kind.clone()).collect();
        old = Block::new(&name);
        d.blocks.insert(name.clone(), Arc::new(old));
        for mut kind in kinds {
            if let EntityKind::Dimension(dm) = &mut kind {
                dm.style = "Standard".into();
            }
            d.add(&Space::Block(name.clone()), Common { layer: LAYER.into(), ..Common::default() }, kind)?;
        }
        let styles = |s: &Session| -> T<Vec<String>> { Ok(dims_of(s, sec)?.into_iter().map(|dm| dm.style).collect()) };
        assert_eq!(styles(&s)?, ["Standard"]);
        s.execute("line", &json!({ "points": [[100, 500], [200, 500]] }))?;
        assert_eq!(styles(&s)?, ["ISO-25"]);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "the observer would change nothing after a round trip");
        // Changing the current style restyles them.
        s.doc_mut()?.header.set_str("DIMSTYLE", "Standard");
        s.execute("line", &json!({ "points": [[100, 600], [200, 600]] }))?;
        assert_eq!(styles(&s)?, ["Standard"]);
        Ok(())
    }

    /// The number each generated dimension of `view` prints.
    fn numbers(s: &Session, view: Id) -> T<Vec<String>> {
        let d = s.doc()?;
        Ok(dims_of(s, view)?.iter().map(|dm| cadcraft_render::dimension_in(d, dm).value).collect())
    }

    #[test]
    fn generated_dimensions_print_whole_millimetres_and_an_old_drawings_are_rebuilt_once() -> R {
        let (mut s, plan, _sec) = fixture()?;
        wall_loops(
            &mut s,
            &[&[[0.0, 0.0], [5274.5, 0.0], [5274.5, 3000.0], [0.0, 3000.0]], &[[200.0, 200.0], [5074.5, 200.0], [5074.5, 2800.0], [200.0, 2800.0]]],
        )?;
        s.execute("autodim", &json!({ "view": plan.0 }))?;
        let got = numbers(&s, plan)?;
        assert!(got.iter().any(|n| n == "5275" || n == "5274") && got.iter().any(|n| n == "3000"), "{got:?}");
        assert!(dims_of(&s, plan)?.iter().any(|dm| measured(&s, dm).is_ok_and(|m| (m - 5274.5).abs() < 1e-6)), "the measured value is kept");

        // As an earlier version saved them.
        let name = annotation_block_name(plan);
        let d = s.doc_mut()?;
        let kinds: Vec<EntityKind> = d.blocks.get(&name).ok_or("no block")?.entities.iter().map(|e| e.kind.clone()).collect();
        d.blocks.insert(name.clone(), Arc::new(Block::new(&name)));
        for mut kind in kinds {
            if let EntityKind::Dimension(dm) = &mut kind {
                dm.overrides.remove("decimals");
            }
            d.add(&Space::Block(name.clone()), Common { layer: LAYER.into(), ..Common::default() }, kind)?;
        }
        assert!(numbers(&s, plan)?.iter().any(|n| n.contains("5274.5") || n.contains("5274,5")), "{:?}", numbers(&s, plan)?);
        assert!(!settled(s.doc()?)?);
        s.execute("line", &json!({ "points": [[100, 9500], [200, 9500]] }))?;
        assert_eq!(numbers(&s, plan)?, got);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "the observer would change nothing after a round trip");
        Ok(())
    }

    #[test]
    fn a_sections_heights_print_no_decimals() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [0, 7519.51]] }))?;
        let got = numbers(&s, sec)?;
        assert!(got.len() == 3 && got.iter().all(|n| n.chars().all(|c| c.is_ascii_digit())), "{got:?}");
        assert!(got.iter().any(|n| n == "7520"), "{got:?}");
        Ok(())
    }

    #[test]
    fn a_detail_tags_bubble_and_a_note_above_the_ridge_do_not_raise_the_building() -> R {
        let (mut s, _plan, sec) = fixture()?;
        s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000 }))?;
        let detail = s.execute("newdetail", &json!({ "name": "R1", "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let (foot, ridge) = (local_y(&s, sec, 0.0)?, local_y(&s, sec, 7520.0)?);
        for x in [0.0, 200.0] {
            s.execute("pline", &json!({ "vertices": [[x, foot], [x, ridge]] }))?;
        }
        let block = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?;
        let faces: Vec<String> = block.entities.iter().map(|e| format!("{:X}", e.handle.0)).collect();
        s.execute("setrole", &json!({ "handles": faces, "role": "cut" }))?;
        let want = [(0.0, 3000.0, 1.0, 3000.0), (3000.0, 7520.0, 1.0, 4520.0), (0.0, 7520.0, 2.0, 7520.0)];
        assert_spans(&s, sec, &want)?;
        let levels =
            |s: &Session| -> T<Vec<Item>> { Ok(items(s, sec)?.into_iter().filter(|i| matches!(i, Item::Label(..) | Item::Dim(..))).collect()) };
        let before = levels(&s)?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute(
            "detailtag",
            &json!({ "detailViewId": detail, "corner": false, "tip": {"x": 100, "y": foot + 7000.0}, "bubble": {"x": 1500, "y": ridge + 100.0} }),
        )?;
        s.execute("text", &json!({ "at": [0, ridge + 900.0], "text": "RIDGE" }))?;
        let top = s.doc()?.extents(&Space::Block(view_block_name(sec))).max.y;
        assert!(top > ridge + 900.0, "the tag and the note are drawn above the ridge: {top}");
        assert_eq!(levels(&s)?, before);
        Ok(())
    }

    /// Every text height in the view's annotation block.
    fn heights(s: &Session, view: Id) -> T<Vec<f64>> {
        Ok(items(s, view)?.into_iter().filter_map(|i| text_of(&i)).map(|(_, h)| h).collect())
    }

    #[test]
    fn a_section_name_is_the_same_size_on_paper_at_1_50_and_1_100() -> R {
        let (mut s, plan, _sec) = fixture()?;
        assert!(heights(&s, plan)?.iter().all(|h| *h == 250.0));
        let hex = pushed_to_1_100(&mut s, plan, "P1")?;
        let hs = heights(&s, plan)?;
        assert!(!hs.is_empty() && hs.iter().all(|h| *h == 500.0), "5 mm on paper at 1:100: {hs:?}");
        let Item::Line(_, tip) = items(&s, plan)?[1].clone() else { return Err("no arrow".into()) };
        assert_eq!(tip.y.abs(), 2.0 * CUT_ARROW_MM);

        let b0 = block_of(&s, plan).ok_or("no block")?;
        s.execute("line", &json!({ "points": [[100, 9000], [200, 9000]] }))?;
        assert!(Arc::ptr_eq(&b0, &block_of(&s, plan).ok_or("no block")?), "an unrelated command rewrites nothing");
        s.undo()?;

        // One undo restores the viewport and the sizes.
        let n = undo_len(&s)?;
        s.undo()?;
        assert_eq!(undo_len(&s)?, n - 1);
        assert_eq!(scale_of(&s, &hex)?, 50.0);
        assert!(heights(&s, plan)?.iter().all(|h| *h == 250.0));
        Ok(())
    }

    #[test]
    fn a_level_label_and_dimension_follow_the_scale_and_survive_a_round_trip() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        pushed_to_1_100(&mut s, sec, "S1")?;
        let hs = heights(&s, sec)?;
        assert_eq!(hs, [500.0, 500.0]);
        let x1 = end_at(&s, sec, 2.0)?;
        let dims = dims_of(&s, sec)?;
        assert_eq!(dims.len(), 1);
        assert!((dims[0].p14.x - x1).abs() < 1e-6 && (dims[0].defpt.x - (x1 + 2.0 * LEVEL_TEXT_GAP_MM)).abs() < 1e-6, "{:?}", dims[0]);
        let st = s.doc()?.dim_style(&dims[0].style).cloned().unwrap_or_default().with_overrides(&dims[0].overrides);
        assert_eq!((dims[0].style.as_str(), st.scale), ("ISO-25", 100.0));
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "the observer would change nothing after a round trip");
        Ok(())
    }

    #[test]
    fn a_view_on_two_sheets_sizes_for_the_first_by_layout_name() -> R {
        let (mut s, plan, _sec) = fixture()?;
        s.execute("newsheet", &json!({ "name": "B1", "viewIds": [plan.0] }))?;
        pushed_to_1_100(&mut s, plan, "A1")?;
        assert!(heights(&s, plan)?.iter().all(|h| *h == 500.0), "A1 comes before B1");
        Ok(())
    }

    #[test]
    fn a_section_that_only_just_fits_without_its_levels_takes_the_next_scale_with_them_inside() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        // A sheet's single viewport, measured on a throwaway: its paper size at 1:50.
        let out = s.execute("newsheet", &json!({ "name": "S0", "viewIds": [sec.0] }))?;
        let h0 = cadcraft_doc::Handle::parse_hex(out["viewports"][0].as_str().ok_or("no viewport")?).ok_or("bad handle")?;
        let EntityKind::Viewport(vp0) = &s.doc()?.entity(h0).ok_or("gone")?.kind else { return Err("not a viewport".into()) };
        let w = vp0.width;
        s.execute("erase", &json!({ "handles": [h0.hex()] }))?;

        // A block whose width grown 5 % each way just fits that width at 1:50.
        let ext = s.doc()?.extents(&Space::Block(view_block_name(sec)));
        let wide = ext.min.x + w * 50.0 / 1.1 - 1.0;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("line", &json!({ "points": [[ext.min.x, 500], [wide, 500]] }))?;

        s.execute("newsheet", &json!({ "name": "S1", "viewIds": [sec.0] }))?;
        let vps: Vec<cadcraft_doc::Viewport> = s
            .doc()?
            .layout("S1")
            .ok_or("no layout")?
            .entities
            .iter()
            .filter_map(|e| if let EntityKind::Viewport(vp) = &e.kind { Some(vp.clone()) } else { None })
            .collect();
        let vp = vps.first().ok_or("no viewport")?;
        assert_eq!(crate::sheets::viewport_scale(vp), 100.0, "{vp:?}");

        let d = s.doc()?;
        let (block, ann) = (d.extents(&Space::Block(view_block_name(sec))), d.extents(&Space::Block(annotation_block_name(sec))));
        let shown = block.union(&ann);
        let half = Vec2::new(vp.width * 100.0 / 2.0, vp.view_height / 2.0);
        let window = Bounds2::new(vp.view_center - half, vp.view_center + half);
        assert!(
            window.min.x <= shown.min.x && window.min.y <= shown.min.y && window.max.x >= shown.max.x && window.max.y >= shown.max.y,
            "{window:?} holds {shown:?}"
        );
        Ok(())
    }

    /// Every text's box, straight line and circle that `kinds` draw in `d`: a dimension's as it is drawn,
    /// an INSERT's from its attributes and its block.
    pub(crate) type Drawn = (Vec<(String, Bounds2)>, Vec<(Vec2, Vec2)>, Vec<(Vec2, f64)>);
    pub(crate) fn drawn(d: &Drawing, kinds: &[EntityKind]) -> Drawn {
        let font = text_font(d);
        let mut out = Drawn::default();
        let text = |t: &Text| {
            let (at, w, h) = (t.align_pt.unwrap_or(t.insert).xy(), text_width(&font, &t.value, t.height, t.width_factor), t.height);
            let x = if t.halign == HAlign::Center { at.x - w / 2.0 } else { at.x };
            // A bottom-justified text's baseline is a third of its height above its point.
            let y = if t.valign == VAlign::Bottom { at.y + h / 3.0 } else { at.y - h / 2.0 };
            (t.value.clone(), Bounds2::new(Vec2::new(x, y), Vec2::new(x + w, y + h)))
        };
        for kind in kinds {
            match kind {
                EntityKind::Line(l) => out.1.push((l.a.xy(), l.b.xy())),
                EntityKind::Circle(c) => out.2.push((c.center.xy(), c.radius)),
                EntityKind::Text(t) if !t.value.is_empty() => out.0.push(text(t)),
                EntityKind::Dimension(dm) => {
                    let g = cadcraft_render::dimension_in(d, dm);
                    out.1.extend(g.lines.iter().flat_map(|l| l.windows(2)).map(|w| (w[0], w[1])));
                    let ink = g.text.iter().flatten().chain(g.text_glyphs.iter().flatten().flatten()).copied();
                    out.0.push(("dimension".into(), Bounds2::from_points(ink)));
                }
                EntityKind::Insert(i) => {
                    out.0.extend(i.attribs.iter().filter(|a| !a.text.value.is_empty()).map(|a| text(&a.text)));
                    let to = |p: Vec3| i.insert.xy() + p.xy() * i.scale.x;
                    for e in d.block(&i.block).into_iter().flat_map(|b| b.entities.iter()) {
                        match &e.kind {
                            EntityKind::Line(l) => out.1.push((to(l.a), to(l.b))),
                            EntityKind::Circle(c) => out.2.push((to(c.center), c.radius * i.scale.x)),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Whether the segment `a`–`b` passes through the inside of `r`.
    fn crosses(r: &Bounds2, a: Vec2, b: Vec2) -> bool {
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q, lo, hi) in [(a.x, b.x, r.min.x, r.max.x), (a.y, b.y, r.min.y, r.max.y)] {
            if (q - p).abs() < 1e-12 {
                if p <= lo || p >= hi {
                    return false;
                }
                continue;
            }
            let (u, w) = ((lo - p) / (q - p), (hi - p) / (q - p));
            (t0, t1) = (t0.max(u.min(w)), t1.min(u.max(w)));
        }
        t0 < t1
    }

    /// Every place `kinds` print over themselves: two texts' boxes that meet, and a line or circle that
    /// crosses a text's box.
    pub(crate) fn overprints(d: &Drawing, kinds: &[EntityKind]) -> Vec<String> {
        let (texts, lines, circles) = drawn(d, kinds);
        let mut out = Vec::new();
        for (i, (s, r)) in texts.iter().enumerate() {
            let r = r.expand(-1e-6);
            for (t, q) in &texts[i + 1..] {
                if r.min.x < q.max.x && q.min.x < r.max.x && r.min.y < q.max.y && q.min.y < r.max.y {
                    out.push(format!("{s} meets {t}"));
                }
            }
            out.extend(lines.iter().filter(|(a, b)| crosses(&r, *a, *b)).map(|(a, b)| format!("a line {a:?} {b:?} crosses {s}")));
            out.extend(
                circles
                    .iter()
                    .filter(|(c, radius)| {
                        let near = Vec2::new(c.x.clamp(r.min.x, r.max.x), c.y.clamp(r.min.y, r.max.y));
                        let far =
                            [r.min, r.max, Vec2::new(r.min.x, r.max.y), Vec2::new(r.max.x, r.min.y)].iter().map(|p| p.dist(*c)).fold(0.0, f64::max);
                        near.dist(*c) < *radius && far > *radius
                    })
                    .map(|(c, _)| format!("the circle at {c:?} crosses {s}")),
            );
        }
        out
    }

    fn kinds(items: &[Item]) -> Vec<EntityKind> {
        items.iter().map(entity_of).collect()
    }

    const GAZES: [(f64, f64); 8] = [(0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 0.0), (0.6, 0.8), (-0.8, 0.6), (-0.6, -0.8), (0.96, -0.28)];

    #[test]
    fn a_section_symbol_never_prints_over_itself_whichever_way_it_looks() {
        let (d, font) = (Drawing::new_metric(), TextFont::Stroke);
        for g in GAZES {
            for name in ["Section A-A", "Stair section", "A section through the main stair and landing"] {
                for sheet in [None, Some("1/A301")] {
                    // The cut line is across the gaze, long enough for the two ends' texts.
                    let s = cut_symbol(&font, Vec3::ZERO, v(20000.0 * g.1, -20000.0 * g.0), g, name, sheet, 1.0);
                    let bad = overprints(&d, &kinds(&s));
                    assert!(bad.is_empty(), "{name} {sheet:?} looking {g:?}: {bad:?}");
                }
            }
        }
    }

    #[test]
    fn a_section_symbol_shows_the_letter_of_a_lettered_section_and_any_other_name_whole() {
        for (name, shown) in [
            ("Section A-A", "A"),
            ("section b-B", "b"),
            ("A-A", "A"),
            ("Section 1-1", "1"),
            ("Stair section", "Stair section"),
            ("Section A-B", "Section A-B"),
            ("Section", "Section"),
            ("-", "-"),
        ] {
            assert_eq!(section_letter(name), shown);
        }
    }

    #[test]
    fn an_elevation_marker_never_prints_over_itself_and_keeps_only_a_short_name_inside() {
        let (d, font) = (Drawing::new_metric(), TextFont::Stroke);
        for g in GAZES {
            for name in ["N", "WWWW", "North", "South Elevation"] {
                let s = elevation_marker(&font, Vec3::ZERO, g, name, Some("12/A201"), 1.0);
                let bad = overprints(&d, &kinds(&s));
                assert!(bad.is_empty(), "{name} looking {g:?}: {bad:?}");
                let at =
                    s.iter().find_map(|i| if let Item::Text(at, t, _) | Item::Narrow(at, t, ..) = i { (t == name).then_some(*at) } else { None });
                assert_eq!(at.is_some_and(|p| p.x.hypot(p.y) < ELEV_MARK_MM), name.len() <= 4, "{name} {at:?}");
            }
        }
    }

    #[test]
    fn three_levels_and_their_dimensions_never_print_over_each_other() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        s.execute("level", &json!({ "mode": "create", "name": "Upper Roof Terrace", "floorElevationMm": 5440 }))?;
        let top = local_y(&s, sec, 7520.0)?;
        s.execute("line", &json!({ "points": [[0, 0], [0, top]] }))?;
        let b = block_of(&s, sec).ok_or("no block")?;
        let bad = overprints(s.doc()?, &b.entities.iter().map(|e| e.kind.clone()).collect::<Vec<_>>());
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!((levels_of(&s, sec)?.len(), dims_of(&s, sec)?.len()), (3, 4));
        Ok(())
    }

    #[test]
    fn an_old_drawings_symbols_are_rebuilt_by_the_next_command_and_survive_a_round_trip() -> R {
        let (mut s, plan, _sec, _el) = with_elevation()?;
        s.execute("sheetset", &json!({}))?;
        let want = items(&s, plan)?;
        assert!(want.iter().any(|i| matches!(i, Item::Narrow(..))), "a narrowed sheet number: {want:?}");
        // The block as it was once written: whole names, and nothing narrowed.
        let old: Vec<Item> = want
            .iter()
            .map(|i| match i {
                Item::Text(at, t, h) if t == "A" => Item::Text(*at, "A-A".into(), *h),
                Item::Narrow(at, t, h, _) => Item::Text(*at, t.clone(), *h),
                i => i.clone(),
            })
            .collect();
        replace_block(s.doc_mut()?, Holder::View(plan), &old)?;
        assert_eq!(items(&s, plan)?, old);
        s.execute("line", &json!({ "points": [[100, 20000], [200, 20000]] }))?;
        assert_eq!(items(&s, plan)?, want);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "the observer would change nothing after a round trip");
        Ok(())
    }

    /// The four box lines and label an enlarged area from `min` to `max` wants at 1:50.
    fn box_of(min: (f64, f64), max: (f64, f64), label: &str) -> Vec<Item> {
        let (a, b, c, e) = (v(min.0, min.1), v(max.0, min.1), v(max.0, max.1), v(min.0, max.1));
        let at = v(min.0, max.1 + 0.5 * CUT_TEXT_MM);
        vec![Item::Line(a, b), Item::Line(b, c), Item::Line(c, e), Item::Line(e, a), Item::Label(at, label.to_owned(), CUT_TEXT_MM)]
    }

    fn enlarge(s: &mut Session, view: Id, from: (f64, f64), to: (f64, f64)) -> T<(String, cadcraft_doc::Handle)> {
        let r = s.execute(
            "enlargedsheet",
            &json!({ "viewId": view.0, "from": {"x": from.0, "y": from.1}, "to": {"x": to.0, "y": to.1}, "scale": 10, "show": "view" }),
        )?;
        let h = cadcraft_doc::Handle::parse_hex(r["viewport"].as_str().ok_or("no viewport")?).ok_or("bad handle")?;
        Ok((r["layout"].as_str().ok_or("no layout")?.to_owned(), h))
    }

    #[test]
    fn an_enlarged_area_of_a_plan_gets_a_box_naming_its_sheet_in_the_same_undo_step() -> R {
        let (mut s, plan, _sec) = fixture()?;
        let bare = items(&s, plan)?;
        let n = undo_len(&s)?;
        let (layout, _) = enlarge(&mut s, plan, (1000.0, 500.0), (3000.0, 2000.0))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let got = items(&s, plan)?;
        let want = box_of((1000.0, 500.0), (3000.0, 2000.0), &format!("1/{layout}"));
        assert_eq!(got[..bare.len()], bare[..], "what was there stays first");
        assert_eq!(got[bare.len()..], want[..]);
        assert!(plan_changes(s.doc()?)?.is_empty(), "settled");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "the box survives a DXF round trip unchanged");
        s.undo()?;
        assert_eq!(items(&s, plan)?, bare, "undo removes it");
        Ok(())
    }

    #[test]
    fn an_enlarged_area_of_a_section_gets_the_same_box_after_its_level_lines() -> R {
        let (mut s, plan, sec, _l1, _l2) = levelled()?;
        let (bare, marks) = (items(&s, sec)?, items(&s, plan)?);
        let (layout, _) = enlarge(&mut s, sec, (500.0, 200.0), (2500.0, 1700.0))?;
        let got = items(&s, sec)?;
        assert_eq!(got[..bare.len()], bare[..]);
        assert_eq!(got[bare.len()..], box_of((500.0, 200.0), (2500.0, 1700.0), &format!("1/{layout}"))[..]);
        assert_eq!(items(&s, plan)?, marks, "the plan shows no box for a section's area");
        Ok(())
    }

    #[test]
    fn the_box_follows_its_viewport_and_goes_when_it_is_erased() -> R {
        let (mut s, plan, _sec) = fixture()?;
        let bare = items(&s, plan)?;
        let (layout, h) = enlarge(&mut s, plan, (1000.0, 500.0), (3000.0, 2000.0))?;
        let label = format!("1/{layout}");
        s.doc_mut()?.modify_entity(h, |e| {
            if let EntityKind::Viewport(vp) = &mut e.kind {
                vp.view_center += Vec2::new(500.0, -300.0);
            }
        })?;
        s.execute("line", &json!({ "points": [[100, 100], [200, 100]] }))?;
        let got = items(&s, plan)?;
        assert_eq!(got[bare.len()..], box_of((1500.0, 200.0), (3500.0, 1700.0), &label)[..]);

        let n = undo_len(&s)?;
        s.execute("erase", &json!({ "handles": [h.hex()] }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert_eq!(items(&s, plan)?, bare, "erased with its viewport");
        s.undo()?;
        assert_eq!(items(&s, plan)?, got, "and back");
        Ok(())
    }

    #[test]
    fn the_box_is_sized_for_the_views_own_sheet_and_each_enlargement_has_one() -> R {
        let (mut s, plan, _sec) = fixture()?;
        pushed_to_1_100(&mut s, plan, "P1")?;
        let bare = items(&s, plan)?.len();
        let (first, _) = enlarge(&mut s, plan, (1000.0, 500.0), (3000.0, 2000.0))?;
        let (second, _) = enlarge(&mut s, plan, (4000.0, 500.0), (5000.0, 1500.0))?;
        let got = items(&s, plan)?;
        assert_eq!(got.len(), bare + 10);
        let labels: Vec<_> =
            got[bare..].iter().filter_map(|i| if let Item::Label(at, t, h) = i { Some((at.y, t.clone(), *h)) } else { None }).collect();
        assert_eq!(labels, [(2000.0 + 250.0, format!("1/{first}"), 500.0), (1500.0 + 250.0, format!("1/{second}"), 500.0)]);
        Ok(())
    }

    #[test]
    fn the_views_sheet_plots_the_box() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        let (mut s, plan, _sec) = fixture()?;
        s.execute("newsheet", &json!({ "name": "P1", "viewIds": [plan.0] }))?;
        let paper = Space::Paper("P1".into());
        let opts = Options::default();
        let before = build_plot(s.doc()?, &paper, &opts).prims.len();
        enlarge(&mut s, plan, (1000.0, 500.0), (3000.0, 2000.0))?;
        let after = build_plot(s.doc()?, &paper, &opts).prims.len();
        assert!(after >= before + 4, "{before} -> {after}");
        Ok(())
    }

    /// Whether `list` holds a polyline with a point at (x, y).
    fn has_point(list: &DisplayList, x: f64, y: f64) -> bool {
        let at = Vec2::new(x, y);
        list.prims.iter().filter(|p| p.kind == PrimKind::Polyline).any(|p| list.points(p).iter().any(|q| q.dist(at) < 1e-6))
    }

    #[test]
    fn editing_a_plan_shows_the_arrows_on_the_side_the_section_faces() -> R {
        let (mut s, plan, sec) = fixture()?;
        let space = Space::Block(view_block_name(plan));
        let Item::Line(_, tip) = items(&s, plan)?[1].clone() else { return Err("no arrow".into()) };
        let g = tip.y;
        assert_eq!(g.abs(), CUT_ARROW_MM);
        let list = lamb_overlay(s.doc()?, &space, &Options::default());
        assert!(has_point(&list, 0.0, g) && has_point(&list, 5000.0, g), "both tips");
        assert!(!has_point(&list, 0.0, -g) && !has_point(&list, 5000.0, -g), "not the far side");
        s.execute("viewprops", &json!({ "mode": "flip", "viewId": sec.0, "flipped": true }))?;
        let list = lamb_overlay(s.doc()?, &space, &Options::default());
        assert!(has_point(&list, 0.0, -g) && has_point(&list, 5000.0, -g), "flipped tips");
        assert!(!has_point(&list, 0.0, g) && !has_point(&list, 5000.0, g), "the old side is empty");
        Ok(())
    }

    #[test]
    fn editing_a_section_shows_its_level_lines() -> R {
        let (s, _plan, sec, _l1, _l2) = levelled()?;
        let list = lamb_overlay(s.doc()?, &Space::Block(view_block_name(sec)), &Options::default());
        let got = levels_of(&s, sec)?;
        assert_eq!(got.len(), 2, "{got:?}");
        let b = x1_of(&s, sec)?;
        for (y, a, _, _) in got {
            assert!(has_point(&list, a, y) && has_point(&list, b, y), "level line at {y}");
        }
        Ok(())
    }

    #[test]
    fn model_space_and_sheets_gain_nothing_and_a_plot_shows_the_annotation_once() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        let (mut s, plan, sec) = fixture()?;
        s.execute("newsheet", &json!({ "name": "A301", "viewIds": [plan.0, sec.0] }))?;
        let d = s.doc()?;
        let mut bare = d.clone();
        let handles: Vec<_> = bare
            .model
            .iter()
            .filter(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == annotation_block_name(plan) || i.block == annotation_block_name(sec)))
            .map(|e| e.handle)
            .collect();
        assert!(!handles.is_empty());
        for h in handles {
            bare.remove_entity(h);
        }
        let opts = Options::default();
        let paper = Space::Paper("A301".into());
        for space in [Space::Model, paper.clone()] {
            assert!(draw(d, &space, &opts).prims.is_empty());
            assert_eq!(lamb_overlay(d, &space, &opts).prims.len(), lamb_overlay(&bare, &space, &opts).prims.len());
        }
        // Through a viewport the INSERT draws the block; the overlay adds no second copy.
        let edited = draw(d, &Space::Block(view_block_name(plan)), &opts).prims.len();
        assert!(edited > 0);
        let (with, without) = (build_plot(d, &paper, &opts).prims.len(), build_plot(&bare, &paper, &opts).prims.len());
        assert!(with > without && with - without <= edited, "{with} {without} {edited}");
        assert!(cadcraft_render::overlays(d, &paper, &opts).iter().all(|l| l.prims.is_empty()));
        Ok(())
    }

    /// T703: a LINE drawn in the edited `view` and given the `datum` role; its entity id.
    pub(crate) fn datum_line(s: &mut Session, view: Id, a: [f64; 2], b: [f64; 2]) -> T<Id> {
        let ids = |s: &Session| -> T<Vec<Id>> { Ok(DrawingProject::new(s.doc()?)?.entities(view).map(|e| e.id).collect()) };
        let before = ids(s)?;
        s.execute("line", &json!({ "points": [a, b] }))?;
        let id = ids(s)?.into_iter().find(|i| !before.contains(i)).ok_or("line not drawn in the view")?;
        s.execute("setrole", &json!({ "handles": [format!("{:X}", id.0)], "role": "datum" }))?;
        Ok(id)
    }

    /// [`fixture`] plus `Level 2` with a second placed plan `Upper`, a 4000 × 3000 rectangle in the
    /// section, and in the ground plan a N–S datum at x = 2000 (crossing A-A) and an E–W one at
    /// y = 4000. Returns (session, plan, upper, section, the N–S datum).
    pub(crate) fn gridded() -> T<(Session, Id, Id, Id, Id)> {
        let (mut s, plan, sec) = fixture()?;
        let l2 =
            Id(s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000 }))?["levelId"].as_u64().ok_or("no id")?);
        let upper = Id(s.execute("newplan", &json!({ "name": "Upper" }))?["viewId"].as_u64().ok_or("no id")?);
        let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
        s.execute("placeview", &json!({ "viewId": upper.0, "kind": "plan", "levelId": l2.0, "cutElevation": 4200, "transform": t }))?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let ns = datum_line(&mut s, plan, [2000.0, -2000.0], [2000.0, 3000.0])?;
        datum_line(&mut s, plan, [-1000.0, 4000.0], [6000.0, 4000.0])?;
        Ok((s, plan, upper, sec, ns))
    }

    /// The view's bubbles: (centre, radius, name), each circle with the text centred on it.
    pub(crate) fn bubbles_of(s: &Session, view: Id) -> T<Vec<(Vec3, f64, String)>> {
        let it = items(s, view)?;
        let mut out = Vec::new();
        for w in it.windows(2) {
            if let [Item::GridCircle(c, r), Item::GridText(at, name, h)] = w {
                assert!(near(*c, *at) && (h - 0.8 * r).abs() < 1e-9, "{w:?}");
                out.push((*c, *r, name.clone()));
            }
        }
        Ok(out)
    }

    #[test]
    fn grid_lines_are_named_and_bubbled_on_every_plan_and_section_they_cross() -> R {
        let (s, plan, upper, sec, _ns) = gridded()?;
        let b = bubbles_of(&s, plan)?;
        assert_eq!(b.iter().map(|b| b.2.as_str()).collect::<Vec<_>>(), ["1", "1", "A", "A"], "{b:?}");
        let f = b[0].1 / GRID_BUBBLE_MM;
        let off = (GRID_GAP_MM + GRID_BUBBLE_MM) * f;
        assert!(close(b[0].0, 2000.0, -2000.0 - off) && close(b[1].0, 2000.0, 3000.0 + off), "{b:?}");
        assert!(close(b[2].0, -1000.0 - off, 4000.0) && close(b[3].0, 6000.0 + off, 4000.0), "{b:?}");

        // The other plan draws both lines too, with the same bubbles.
        let it = items(&s, upper)?;
        assert!(
            it.contains(&Item::CenterLine(v(2000.0, -2000.0), v(2000.0, 3000.0)))
                && it.contains(&Item::CenterLine(v(-1000.0, 4000.0), v(6000.0, 4000.0)))
        );
        let bu = bubbles_of(&s, upper)?;
        assert_eq!(bu.len(), 4);
        assert!(bu.iter().zip(&b).all(|(x, y)| near(x.0, y.0) && x.2 == y.2), "{bu:?}");

        // The section: one vertical line across its block ± the overrun, one bubble at its top.
        let (x, ext) = section_grid(&s, sec)?;
        let fs = bubbles_of(&s, sec)?;
        assert_eq!(fs.len(), 1, "{fs:?}");
        let over = LEVEL_OVERRUN_MM * fs[0].1 / GRID_BUBBLE_MM;
        let lines: Vec<_> =
            items(&s, sec)?.into_iter().filter(|i| matches!(i, Item::CenterLine(a, b) if (a.x - x).abs() < 1e-6 && (b.x - x).abs() < 1e-6)).collect();
        assert_eq!(lines.len(), 2, "the grid line and the bubble's stub: {lines:?}");
        let Item::CenterLine(a, top) = &lines[0] else { return Err("no line".into()) };
        assert!((a.y - (ext.0 - over)).abs() < 1e-6 && (top.y - (ext.1 + over)).abs() < 1e-6, "{a:?} {top:?} {ext:?}");
        let fsf = fs[0].1 / GRID_BUBBLE_MM;
        assert!(close(fs[0].0, x, top.y + (GRID_GAP_MM + GRID_BUBBLE_MM) * fsf) && fs[0].2 == "1", "{fs:?}");
        Ok(())
    }

    /// T839: the N–S datum ends at y = 3000, well short of a north elevation's line at y = 9000.
    #[test]
    fn a_north_elevation_gets_the_lines_and_bubbles_of_grids_that_stop_short_of_it() -> R {
        let (mut s, plan, ..) = gridded()?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "North", "hostViewId": plan.0, "cutFrom": {"x": 6000, "y": 9000}, "cutTo": {"x": 0, "y": 9000} }),
        )?;
        let el = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": el.0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [6000, 0], [6000, 3000], [0, 3000]], "closed": true }))?;
        s.execute("editview", &json!({}))?;
        let b = bubbles_of(&s, el)?;
        assert_eq!(b.iter().map(|b| b.2.as_str()).collect::<Vec<_>>(), ["1"], "{b:?}");
        assert!((b[0].0.x - 4000.0).abs() < 1e-6 && b[0].0.y > 3000.0, "{b:?}");
        let line =
            |i: &Item| matches!(i, Item::CenterLine(a, b) if (a.x - 4000.0).abs() < 1e-6 && (b.x - 4000.0).abs() < 1e-6 && a.y < 0.0 && b.y > 3000.0);
        assert!(items(&s, el)?.iter().any(line), "the grid line spans the drawing");
        Ok(())
    }

    /// The local x of the section's derived grid line and its view block's y-extents.
    fn section_grid(s: &Session, sec: Id) -> T<(f64, (f64, f64))> {
        let d = s.doc()?;
        let dp = DrawingProject::new(d)?;
        let o = compute_datum_lines_for_view(&dp, sec)?;
        let g = o.iter().find(|o| (o.to.x - o.from.x).abs() < 1e-9).ok_or("no vertical grid in the section")?;
        let ext = d.extents(&Space::Block(view_block_name(sec)));
        Ok((g.from.x, (ext.min.y, ext.max.y)))
    }

    #[test]
    fn moving_the_datum_moves_the_sections_grid_in_one_undo_step() -> R {
        let (mut s, _plan, _upper, sec, ns) = gridded()?;
        let (x0, _) = section_grid(&s, sec)?;
        let b0 = bubbles_of(&s, sec)?;
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": [format!("{:X}", ns.0)], "delta": [500, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let (x1, _) = section_grid(&s, sec)?;
        assert!(((x1 - x0).abs() - 500.0).abs() < 1e-6, "{x0} {x1}");
        let b1 = bubbles_of(&s, sec)?;
        assert!(b1.len() == 1 && (b1[0].0.x - x1).abs() < 1e-6 && (b1[0].0.y - b0[0].0.y).abs() < 1e-6, "{b1:?}");
        assert!(settled(s.doc()?)?);
        s.undo()?;
        assert_eq!(bubbles_of(&s, sec)?, b0);
        assert!((section_grid(&s, sec)?.0 - x0).abs() < 1e-9);
        Ok(())
    }

    /// The view's annotation LINEs: (linetype, ltscale, from, to).
    fn lines_of(s: &Session, view: Id) -> T<Vec<(String, f64, Vec3, Vec3)>> {
        let b = block_of(s, view).ok_or("no annotation block")?;
        Ok(b.entities
            .iter()
            .filter_map(|e| if let EntityKind::Line(l) = &e.kind { Some((e.common.linetype.clone(), e.common.ltscale, l.a, l.b)) } else { None })
            .collect())
    }

    /// Every bubble's stem (the line ending one gap short of the bubble's edge) is CENTER at 0.5.
    fn stems_are_center(s: &Session, view: Id) -> T<usize> {
        let lines = lines_of(s, view)?;
        let mut n = 0;
        for (c, r, _) in bubbles_of(s, view)? {
            let stem = lines
                .iter()
                .find(|l| (l.3.x - c.x).hypot(l.3.y - c.y) - r < 1e-6 && (l.3.x - c.x).hypot(l.3.y - c.y) > 0.5 * r)
                .ok_or("a bubble with no stem")?;
            assert!(stem.0 == GRID_LINETYPE && stem.1 == GRID_LTSCALE, "{stem:?}");
            n += 1;
        }
        Ok(n)
    }

    #[test]
    fn generated_grid_lines_and_stems_are_center_and_the_drawn_datum_keeps_its_linetype() -> R {
        let (s, plan, upper, sec, ns) = gridded()?;
        let d = s.doc()?;
        assert!(d.linetype(GRID_LINETYPE).is_some(), "CENTER is loaded");
        let derived = lines_of(&s, upper)?;
        for (a, b) in [(v(2000.0, -2000.0), v(2000.0, 3000.0)), (v(-1000.0, 4000.0), v(6000.0, 4000.0))] {
            let l = derived.iter().find(|l| near(l.2, a) && near(l.3, b)).ok_or("no derived line")?;
            assert!(l.0 == GRID_LINETYPE && l.1 == GRID_LTSCALE, "{l:?}");
        }
        assert_eq!(stems_are_center(&s, plan)?, 4);
        assert_eq!(stems_are_center(&s, upper)?, 4);
        // The plan draws no line of its own grid; the datum it drew keeps its own linetype.
        assert!(!lines_of(&s, plan)?.iter().any(|l| l.0 == GRID_LINETYPE && (l.3.y - l.2.y).abs() > 4000.0), "no derived copy in plan A");
        let datum = d.entity(cadcraft_doc::Handle(ns.0)).ok_or("no datum entity")?;
        assert_eq!(datum.common.linetype, "ByLayer");

        // The section's derived line and its bubble stem.
        let (x, _) = section_grid(&s, sec)?;
        let sl: Vec<_> = lines_of(&s, sec)?.into_iter().filter(|l| (l.2.x - x).abs() < 1e-6 && (l.3.x - x).abs() < 1e-6).collect();
        assert_eq!(sl.len(), 2, "{sl:?}");
        assert!(sl.iter().all(|l| l.0 == GRID_LINETYPE && l.1 == GRID_LTSCALE), "{sl:?}");
        assert_eq!(stems_are_center(&s, sec)?, 1);
        Ok(())
    }

    #[test]
    fn level_lines_are_dashed_at_the_finished_floor_in_sections_and_elevations() -> R {
        let (mut s, plan, sec, ..) = levelled()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "East", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": -3000}, "cutTo": {"x": 8000, "y": -3000} }),
        )?;
        let east = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": east.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [8000, 4000]] }))?;
        assert!(s.doc()?.linetype(LEVEL_LINETYPE).is_some(), "DASHED is loaded");
        for view in [sec, east] {
            let dashed: Vec<_> = lines_of(&s, view)?.into_iter().filter(|l| l.0 == LEVEL_LINETYPE).collect();
            let want = [local_y(&s, view, 0.0)?, local_y(&s, view, 3000.0)?];
            assert_eq!(dashed.len(), 2, "{dashed:?}");
            assert!(dashed.iter().zip(want).all(|(l, y)| l.1 == LEVEL_LTSCALE && near(l.2, v(l.2.x, y)) && near(l.3, v(l.3.x, y))), "{dashed:?}");
        }
        // The cut symbol's lines in the plan are continuous.
        let plain = lines_of(&s, plan)?;
        assert!(!plain.is_empty() && plain.iter().all(|l| l.0 == "ByLayer"), "{plain:?}");

        // A block saved with solid level lines is rebuilt by the next command, and only once.
        let name = annotation_block_name(sec);
        let new = items(&s, sec)?;
        let d = s.doc_mut()?;
        let mut old = (**d.blocks.get(&name).ok_or("no block")?).clone();
        for h in old.entities.handles() {
            old.entities.modify(h, |e| (e.common.linetype, e.common.ltscale) = (Common::default().linetype, 1.0));
        }
        d.blocks.insert(name, Arc::new(old));
        assert!(!settled(s.doc()?)?, "solid level lines are out of date");
        s.execute("line", &json!({ "points": [[100, 300], [200, 300]] }))?;
        assert_eq!(items(&s, sec)?, new);
        assert!(settled(s.doc()?)?);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_block_with_continuous_grid_lines_regenerates_once() -> R {
        let (mut s, _plan, upper, _sec, _ns) = gridded()?;
        let name = annotation_block_name(upper);
        let d = s.doc_mut()?;
        let mut old = (**d.blocks.get(&name).ok_or("no block")?).clone();
        for h in old.entities.handles() {
            old.entities.modify(h, |e| e.common = Common { layer: LAYER.into(), ..Common::default() });
        }
        d.blocks.insert(name.clone(), Arc::new(old));
        assert!(!settled(s.doc()?)?, "the old block does not match");
        s.execute("line", &json!({ "points": [[100, 300], [200, 300]] }))?;
        assert!(settled(s.doc()?)?);
        assert!(lines_of(&s, upper)?.iter().filter(|l| l.0 == GRID_LINETYPE).count() >= 6, "two lines and four stems");
        let before = block_of(&s, upper).ok_or("no block")?;
        s.execute("line", &json!({ "points": [[100, 100], [200, 100]] }))?;
        assert!(Arc::ptr_eq(&before, &block_of(&s, upper).ok_or("no block")?), "a second command rewrites nothing");
        Ok(())
    }

    /// Ceiling lines drawn in `sec` at each of `zs`, 4 m long, and a ceiling plan made from each: (line handle, plan).
    fn ceilings(s: &mut Session, sec: Id, zs: &[f64]) -> T<Vec<(String, Id)>> {
        let mut out = Vec::new();
        for &z in zs {
            s.execute("editview", &json!({ "viewId": sec.0 }))?;
            crate::schedule::tests::layer(s, "CEILING")?;
            let y = local_y(s, sec, z)?;
            let r = s.execute("line", &json!({ "points": [[0.0, y], [4000.0, y]] }))?;
            let line = r["handles"][0].as_str().ok_or("no handle")?.to_owned();
            let r = s.execute("newceilingplan", &json!({ "viewId": sec.0, "at": {"x": 2000.0, "y": y} }))?;
            out.push((line, Id(r["viewId"].as_u64().ok_or("no id")?)));
        }
        Ok(out)
    }

    /// The level and ceiling labels of `view`: (text, its line's elevation, whether it stands under that line).
    fn named_lines(s: &Session, view: Id) -> T<Vec<(String, i64, bool)>> {
        let zero = local_y(s, view, 0.0)?;
        let mut line = f64::NAN;
        let mut out = Vec::new();
        for i in items(s, view)? {
            match i {
                Item::LevelLine(a, _) => line = a.y,
                Item::Label(at, t, h) => {
                    assert!(((at.y - line).abs() - h).abs() < 1e-6, "{t} stands off its line");
                    out.push((t, (line - zero).round() as i64, at.y < line));
                }
                _ => {}
            }
        }
        Ok(out)
    }

    fn named(text: &str, z: i64, under: bool) -> (String, i64, bool) {
        (text.to_owned(), z, under)
    }

    #[test]
    fn a_ceiling_plan_gets_a_dashed_line_in_sections_and_elevations_and_no_dimension() -> R {
        let (mut s, plan, sec, ..) = levelled()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let cut = json!({ "name": "North", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 8000}, "cutTo": {"x": 5000, "y": 8000} });
        let el = Id(s.execute("newelevationline", &cut)?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": el.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [5000, 0]] }))?;
        let measured_in = |s: &Session| -> T<Vec<f64>> { Ok(spans_of(s, sec)?.iter().map(|x| x.3).collect()) };
        let without = measured_in(&s)?;
        let floors = [named("Level 1 +0", 0, false), named("Level 2 +3000", 3000, false)];
        assert_eq!(named_lines(&s, sec)?, floors);

        let made = ceilings(&mut s, sec, &[2700.0])?;
        let (line, rcp) = made.first().ok_or("no plan")?;
        // 300 under the floor: less than 1.5 × 250, so the label is under its line.
        let want = |z: i64| [floors[0].clone(), floors[1].clone(), named(&format!("Ground Floor Ceiling +{z}"), z, true)];
        for view in [sec, el] {
            assert_eq!(named_lines(&s, view)?, want(2700));
        }
        assert_eq!(measured_in(&s)?, without, "the dimensions read as without it");
        // They still stand clear of the longest label.
        assert_spans(&s, sec, &[(0.0, 3000.0, 1.0, 3000.0)])?;
        assert!(settled(s.doc()?)?);

        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": [line], "delta": [0, -100] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        for view in [sec, el] {
            assert_eq!(named_lines(&s, view)?, [floors[0].clone(), floors[1].clone(), named("Ground Floor Ceiling +2600", 2600, false)]);
        }
        let block = block_of(&s, sec).ok_or("no block")?;
        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        assert!(Arc::ptr_eq(&block, &block_of(&s, sec).ok_or("no block")?), "an unrelated command rewrites nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?);
        s.undo()?;
        s.undo()?;
        assert_eq!(named_lines(&s, sec)?, want(2700));

        s.execute("unplaceview", &json!({ "viewId": rcp.0 }))?;
        assert_eq!(named_lines(&s, sec)?, floors, "an ordinary plan prints no cut");
        Ok(())
    }

    #[test]
    fn ceilings_at_one_height_share_a_line_and_each_label_has_room() -> R {
        let (mut s, _plan, sec, ..) = levelled()?;
        ceilings(&mut s, sec, &[2400.0, 2401.5, 2900.0, 2999.0])?;
        // The one at 2999 is at Level 2. 2900 is 100 under it; 2400 is 500 under 2900, whose label reaches 375 down.
        let want = [
            named("Level 1 +0", 0, false),
            named("Level 2 +3000", 3000, false),
            named("Ground Floor Ceiling, Ground Floor Ceiling 2 +2400", 2400, true),
            named("Ground Floor Ceiling 3 +2900", 2900, true),
        ];
        assert_eq!(named_lines(&s, sec)?, want);
        // No label covers another.
        let font = text_font(s.doc()?);
        let labels: Vec<Bounds2> = items(&s, sec)?.iter().filter(|i| matches!(i, Item::Label(..))).map(|i| item_bounds(&font, i)).collect();
        for (i, a) in labels.iter().enumerate() {
            assert!(labels.iter().skip(i + 1).all(|b| a.max.y <= b.min.y || b.max.y <= a.min.y), "{labels:?}");
        }
        Ok(())
    }

    #[test]
    fn a_ceilings_line_breaks_round_a_text_it_crosses() -> R {
        let (mut s, _plan, sec, ..) = levelled()?;
        ceilings(&mut s, sec, &[2000.0])?;
        let y = local_y(&s, sec, 2000.0)?;
        assert_eq!(pieces_at(&s, sec, f64::NAN, y)?.1.len(), 1);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("text", &json!({ "at": [1500.0, y - 100.0], "text": "HALL", "height": 200 }))?;
        assert_eq!(pieces_at(&s, sec, f64::NAN, y)?.1.len(), 2);
        assert_eq!(struck(&s, sec)?, Vec::<String>::new());
        Ok(())
    }

    /// Closed polylines through each of `loops`, on `WALL-EXT` in the edited plan; their handles.
    fn wall_loops(s: &mut Session, loops: &[&[[f64; 2]]]) -> T<Vec<String>> {
        crate::schedule::tests::layer(s, "WALL-EXT")?;
        loops.iter().map(|l| crate::bom::tests::new_handle(s, "pline", json!({ "vertices": l, "closed": true }))).collect()
    }

    /// The two faces of a rectangle of 200 mm walls.
    fn walled(s: &mut Session, x0: f64, y0: f64, x1: f64, y1: f64) -> T<Vec<String>> {
        let ring = |o: f64| [[x0 + o, y0 + o], [x1 - o, y0 + o], [x1 - o, y1 - o], [x0 + o, y1 - o]];
        wall_loops(s, &[&ring(0.0), &ring(200.0)])
    }

    fn site_plan(s: &mut Session) -> T<Id> {
        Ok(Id(s.execute("newplan", &json!({ "name": "Site Plan", "site": true }))?["viewId"].as_u64().ok_or("no id")?))
    }

    /// Each closed loop of `site`'s annotation as (min x, min y, max x, max y, area in m²), to the mm.
    #[test]
    fn an_old_drawings_blocks_take_their_weights_once_and_a_views_chosen_weight_stands() -> R {
        let (mut s, plan, upper, sec, _ns) = gridded()?;
        let weights = |s: &Session, view: Id| -> T<Vec<Lineweight>> {
            Ok(block_of(s, view).ok_or("no block")?.entities.iter().map(|e| e.common.lineweight).collect())
        };
        let nudge = |s: &mut Session| s.execute("line", &json!({ "points": [[100, 300], [200, 300]] })).map(|_| ());
        let views = [plan, upper, sec];
        let want: Vec<_> = views.iter().map(|v| weights(&s, *v)).collect::<T<_>>()?;
        for (w, view) in want.iter().zip(views) {
            assert!(w.contains(&Lineweight::Mm100(13)), "{view:?}: {w:?}");
            assert!(w.iter().all(|w| matches!(w, Lineweight::Mm100(13 | 18))), "{view:?}: {w:?}");
        }
        assert!(want[0].contains(&Lineweight::Mm100(18)) && want[2].contains(&Lineweight::Mm100(18)), "{want:?}");
        // The blocks as they were once written.
        let d = s.doc_mut()?;
        for view in views {
            let name = annotation_block_name(view);
            let mut old = (**d.blocks.get(&name).ok_or("no block")?).clone();
            for h in old.entities.handles() {
                old.entities.modify(h, |e| e.common.lineweight = Lineweight::ByLayer);
            }
            d.blocks.insert(name, Arc::new(old));
        }
        assert!(!settled(s.doc()?)?);
        nudge(&mut s)?;
        assert_eq!(views.iter().map(|v| weights(&s, *v)).collect::<T<Vec<_>>>()?, want);
        let before = block_of(&s, plan).ok_or("no block")?;
        nudge(&mut s)?;
        assert!(Arc::ptr_eq(&before, &block_of(&s, plan).ok_or("no block")?), "a second command rewrites nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "a round trip changes nothing");

        let layer = |s: &mut Session, w: Lineweight| -> R {
            s.doc_mut()?.layer_mut(&view_block_name(plan)).ok_or("no layer")?.lineweight = w;
            Ok(())
        };
        layer(&mut s, Lineweight::Mm100(35))?;
        nudge(&mut s)?;
        assert!(weights(&s, plan)?.iter().all(|w| *w == Lineweight::ByLayer), "the layer's weight stands");
        assert_eq!(weights(&s, sec)?, want[2], "another view keeps its own");
        assert!(settled(s.doc()?)?);
        layer(&mut s, Lineweight::Default)?;
        nudge(&mut s)?;
        assert_eq!(weights(&s, plan)?, want[0]);
        Ok(())
    }

    fn outline_of(s: &Session, site: Id) -> T<Vec<([i64; 4], f64)>> {
        loops_of(block_of(s, site).map_or(Ok(Vec::new()), |_| items(s, site))?)
    }

    /// The loops of `outlines` as [`outline_of`] gives them.
    fn loops_of(outlines: Vec<Item>) -> T<Vec<([i64; 4], f64)>> {
        let mut loops: Vec<Vec<Vec3>> = Vec::new();
        let mut open = false;
        for i in outlines {
            let Item::Outline(a, b) = i else { return Err(format!("not a line: {i:?}").into()) };
            if !open {
                loops.push(vec![a]);
            }
            let l = loops.last_mut().ok_or("no loop")?;
            assert!(near(a, *l.last().ok_or("empty")?), "the lines run on: {a:?}");
            open = !near(b, l[0]);
            if open {
                l.push(b);
            }
        }
        assert!(!open, "every loop closes");
        let mm = |x: f64| x.round() as i64;
        Ok(loops
            .iter()
            .map(|l| {
                let b = l.iter().fold(Bounds2::EMPTY, |b, p| b.union(&Bounds2::new(Vec2::new(p.x, p.y), Vec2::new(p.x, p.y))));
                let pts: Vec<Point2> = l.iter().map(|p| Point2 { x: p.x, y: p.y }).collect();
                ([mm(b.min.x), mm(b.min.y), mm(b.max.x), mm(b.max.y)], (polygon_area_signed(&pts).abs() / 1e4).round() / 100.0)
            })
            .collect())
    }

    #[test]
    fn a_site_plan_has_the_outer_faces_in_global_xy_and_follows_the_walls_in_their_undo_step() -> R {
        let (mut s, plan) = crate::schedule::tests::project()?;
        // An L with no symmetry, on a plan turned 90° and moved.
        let outer = [[0.0, 0.0], [6000.0, 0.0], [6000.0, 3000.0], [2500.0, 3000.0], [2500.0, 7000.0], [0.0, 7000.0]];
        let inner = [[200.0, 200.0], [5800.0, 200.0], [5800.0, 2800.0], [2300.0, 2800.0], [2300.0, 6800.0], [200.0, 6800.0]];
        let faces = wall_loops(&mut s, &[&outer, &inner])?;
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for x in &mut doc.views {
            if let AnyView::Plan(p) = x
                && let Some(Placement::Plan { transform, .. }) = &mut p.placement
            {
                *transform = lamb_core::geometry::Transform2D { origin_x: 10000.0, origin_y: 20000.0, rotation: std::f64::consts::FRAC_PI_2 };
            }
        }
        crate::schema::write_document(d, &doc)?;
        let n = undo_len(&s)?;
        let site = site_plan(&mut s)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(read_document(s.doc()?)?.is_site_plan(site));
        // (x, y) in the plan is (10000 − y, 20000 + x) in the project.
        assert_eq!(outline_of(&s, site)?, [([3000, 20000, 10000, 26000], 28.0)]);
        let corners: Vec<Vec3> = items(&s, site)?.iter().filter_map(|i| if let Item::Outline(a, _) = i { Some(*a) } else { None }).collect();
        for [x, y] in outer {
            assert!(corners.iter().any(|c| close(*c, 10000.0 - y, 20000.0 + x)), "({x}, {y}) in {corners:?}");
        }
        assert!(plan_changes(s.doc()?)?.is_empty());

        // 500 along the plan's x is 500 up the site.
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let n = undo_len(&s)?;
        let block = |s: &Session| block_of(s, site).ok_or("no block");
        let before = block(&s)?;
        s.execute("move", &json!({ "handles": faces, "delta": [500, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(outline_of(&s, site)?, [([3000, 20500, 10000, 26500], 28.0)]);
        let moved = block(&s)?;
        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        assert!(Arc::ptr_eq(&moved, &block(&s)?), "an unrelated command rewrites nothing");
        s.undo()?;
        s.undo()?;
        assert_eq!(outline_of(&s, site)?, [([3000, 20000, 10000, 26000], 28.0)]);
        assert_eq!(block(&s)?.entities.len(), before.entities.len());

        // Saved and read back it is the same site plan; undone, the whole of it goes.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(read_document(&back)?.is_site_plan(site) && plan_changes(&back)?.is_empty());
        while s.doc()?.block(&view_block_name(site)).is_some() {
            s.undo()?;
        }
        let d = s.doc()?;
        assert!(read_document(d)?.site_plans.is_empty() && d.block(&annotation_block_name(site)).is_none());
        Ok(())
    }

    #[test]
    fn every_building_and_marked_courtyard_has_an_outline_and_a_loose_room_inside_has_none() -> R {
        let (mut s, _) = crate::schedule::tests::project()?;
        let site = site_plan(&mut s)?;
        assert!(block_of(&s, site).is_none(), "no walls, no outline");
        walled(&mut s, 0.0, 0.0, 12000.0, 12000.0)?;
        let garage = walled(&mut s, 15000.0, 1000.0, 18000.0, 7000.0)?;
        let house = ([0, 0, 12000, 12000], 144.0);
        assert_eq!(outline_of(&s, site)?, [house, ([15000, 1000, 18000, 7000], 18.0)]);
        s.execute("erase", &json!({ "handles": garage }))?;
        // Walls round a 3.6 m square, with a 1.4 m hut inside it on the end of a stub.
        wall_loops(&mut s, &[&[[4000.0, 4000.0], [8000.0, 4000.0], [8000.0, 8000.0], [4000.0, 8000.0]]])?;
        wall_loops(
            &mut s,
            &[
                &[
                    [5300.0, 5900.0],
                    [5300.0, 5300.0],
                    [6700.0, 5300.0],
                    [6700.0, 6700.0],
                    [5300.0, 6700.0],
                    [5300.0, 6100.0],
                    [4200.0, 6100.0],
                    [4200.0, 7800.0],
                    [7800.0, 7800.0],
                    [7800.0, 4200.0],
                    [4200.0, 4200.0],
                    [4200.0, 5900.0],
                ],
                &[[5500.0, 5500.0], [6500.0, 5500.0], [6500.0, 6500.0], [5500.0, 6500.0]],
            ],
        )?;
        assert_eq!(outline_of(&s, site)?, [house], "a loose room is inside the house");
        s.execute("outsidepoint", &json!({ "point": {"x": 4700, "y": 4700} }))?;
        let mut got = outline_of(&s, site)?;
        got.sort_by_key(|(b, _)| b[0]);
        assert_eq!(got, [house, ([4200, 4200, 7800, 7800], 12.96), ([5300, 5300, 6700, 6700], 1.96)]);
        // Placed, it is an ordinary plan and the outline goes.
        let level = read_document(s.doc()?)?.levels.first().ok_or("no level")?.id;
        let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
        s.execute("placeview", &json!({ "viewId": site.0, "kind": "plan", "levelId": level.0, "cutElevation": 1200, "transform": t }))?;
        assert!(!read_document(s.doc()?)?.is_site_plan(site) && outline_of(&s, site)?.is_empty());
        Ok(())
    }

    /// The walls a ceiling plan shows, as [`outline_of`] gives them, sorted.
    fn walls_over(s: &Session, ceiling: Id) -> T<Vec<([i64; 4], f64)>> {
        let mut loops = loops_of(items(s, ceiling)?.into_iter().filter(|i| matches!(i, Item::Outline(..))).collect())?;
        loops.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(loops)
    }

    /// Gives placed plan `plan` transform `t`, outside any command.
    fn turn(s: &mut Session, plan: Id, t: lamb_core::geometry::Transform2D) -> R {
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for x in &mut doc.views {
            if let AnyView::Plan(p) = x
                && p.id == plan
                && let Some(Placement::Plan { transform, .. }) = &mut p.placement
            {
                *transform = t;
            }
        }
        crate::schema::write_document(d, &doc)?;
        Ok(())
    }

    #[test]
    fn a_ceiling_plan_shows_the_walls_and_rooms_of_the_floor_plan_and_follows_them() -> R {
        use crate::schedule::tests::{opening, project, walls};
        let (mut s, plan) = project()?;
        walls(&mut s, (1000.0, 1900.0), None)?;
        opening(&mut s, "DOOR", (1000.0, 100.0), (1900.0, 100.0))?;
        s.execute("room", &json!({ "at": {"x": 2000, "y": 3000}, "name": "Living" }))?;
        for (command, name, y) in [("newelevationline", "North", 8000), ("newsectionline", "A-A", 1000)] {
            let cut = json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": 0, "y": y}, "cutTo": {"x": 5000, "y": y} });
            s.execute(command, &cut)?;
        }
        let sec = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "A-A").ok_or("no section")?.id();
        let (_, rcp) = ceilings(&mut s, sec, &[2700.0])?.pop().ok_or("no plan")?;
        // The door's gap shows in neither face.
        assert_eq!(walls_over(&s, rcp)?, [([0, 0, 5000, 4000], 20.0), ([200, 200, 4800, 3800], 16.56)]);
        s.undo()?;
        assert!(block_of(&s, rcp).is_none(), "undone, all of it goes");
        let y = local_y(&s, sec, 2700.0)?;
        let r = s.execute("newceilingplan", &json!({ "viewId": sec.0, "at": {"x": 2000.0, "y": y} }))?;
        let rcp = Id(r["viewId"].as_u64().ok_or("no id")?);

        // The floor plan turned 90° and moved, the ceiling plan not: (x, y) is (10000 − y, 20000 + x) in it.
        turn(&mut s, plan, lamb_core::geometry::Transform2D { origin_x: 10000.0, origin_y: 20000.0, rotation: std::f64::consts::FRAC_PI_2 })?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        let over = |dy: i64| [([6000, 20000 + dy, 10000, 25000 + dy], 20.0), ([6200, 20200 + dy, 9800, 24800 + dy], 16.56)];
        assert_eq!(walls_over(&s, rcp)?, over(0));

        // The room at (2000, 3000) by name and number alone, and the section's symbol; no marker, opening mark or area.
        let number = read_document(s.doc()?)?.rooms.first().ok_or("no room")?.number.clone();
        let step = 1.35 * CUT_TEXT_MM;
        let room = |s: &Session| -> T<Vec<(String, f64)>> {
            let near_room = |x: f64, y: f64| (x - 7000.0).abs() < 1e-6 && (y - 22000.0).abs() < 1000.0;
            let here = texts_at(s, rcp)?.into_iter().filter(|(_, x, y)| near_room(*x, *y));
            Ok(here.map(|(t, _, y)| (t, ((22000.0 - y) / step).round() + 1.0)).collect())
        };
        assert_eq!(room(&s)?, [("Living".to_owned(), 0.0), (number.clone(), 1.0)]);
        let (floor_texts, ceiling_texts) = (texts(&s, plan)?, texts(&s, rcp)?);
        assert!(floor_texts.iter().any(|t| t == "North") && ceiling_texts.iter().all(|t| t != "North"), "{ceiling_texts:?}");
        assert_eq!(ceiling_texts.iter().filter(|t| *t == "A").count(), 2, "{ceiling_texts:?}");
        assert!(floor_texts.iter().any(|t| t.contains("m²")) && ceiling_texts.iter().all(|t| !t.contains("m²")));
        assert_eq!((mark_texts(&s, plan)?.len(), mark_texts(&s, rcp)?.len()), (1, 0));

        s.execute("roomfinish", &json!({ "viewId": plan.0, "rooms": [number], "ceiling": "Paint P2", "height": "2700 mm" }))?;
        let want = [("Living", 0.0), (number.as_str(), 1.0), ("Paint P2", 2.0), ("2700 mm", 3.0)].map(|(t, i)| (t.to_owned(), i));
        assert_eq!(room(&s)?, want);

        // 500 along the floor plan's x is 500 up the ceiling plan.
        let walls: Vec<String> = s.doc()?.block(&view_block_name(plan)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": walls, "delta": [500, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(walls_over(&s, rcp)?, over(500));
        let block = block_of(&s, rcp).ok_or("no block")?;
        s.execute("layer.new", &json!({ "name": "ANOTHER" }))?;
        assert!(Arc::ptr_eq(&block, &block_of(&s, rcp).ok_or("no block")?), "an unrelated command rewrites nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?);
        s.undo()?;
        s.undo()?;
        assert_eq!(walls_over(&s, rcp)?, over(0));
        Ok(())
    }

    #[test]
    fn a_closet_standing_loose_in_a_room_shows_both_its_faces_on_the_ceiling_plan() -> R {
        let (mut s, plan) = crate::schedule::tests::project()?;
        walled(&mut s, 0.0, 0.0, 9600.0, 7200.0)?;
        walled(&mut s, 3000.0, 3000.0, 5000.0, 5000.0)?;
        let cut = json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 1000}, "cutTo": {"x": 5000, "y": 1000} });
        let sec = Id(s.execute("newsectionline", &cut)?["viewId"].as_u64().ok_or("no id")?);
        let (_, rcp) = ceilings(&mut s, sec, &[2700.0])?.pop().ok_or("no plan")?;
        let want = [([0, 0, 9600, 7200], 69.12), ([200, 200, 9400, 7000], 62.56), ([3000, 3000, 5000, 5000], 4.0), ([3200, 3200, 4800, 4800], 2.56)];
        assert_eq!(walls_over(&s, rcp)?, want);
        Ok(())
    }

    #[test]
    fn the_level_nearest_zero_with_closed_walls_gives_the_outline() -> R {
        let (mut s, ground) = crate::schedule::tests::project()?;
        let site = site_plan(&mut s)?;
        let draw_at = |s: &mut Session, z: f64, w: f64| -> R {
            let r = s.execute("newoffsetplan", &json!({ "mode": "height", "floorElevationMm": z }))?;
            s.execute("editview", &json!({ "viewId": r["viewId"] }))?;
            walled(s, 0.0, 0.0, w, 5000.0)?;
            Ok(())
        };
        let width = |s: &Session| -> T<Vec<i64>> { Ok(outline_of(s, site)?.iter().map(|(b, _)| b[2]).collect()) };
        draw_at(&mut s, -3000.0, 4000.0)?;
        assert_eq!(width(&s)?, [4000], "a basement only");
        draw_at(&mut s, 3000.0, 6000.0)?;
        assert_eq!(width(&s)?, [6000], "the higher on a tie");
        draw_at(&mut s, -2700.0, 7000.0)?;
        assert_eq!(width(&s)?, [7000]);
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        walled(&mut s, 0.0, 0.0, 8000.0, 5000.0)?;
        assert_eq!(width(&s)?, [8000]);
        Ok(())
    }

    /// The texts of the plan's annotation block and where each stands.
    fn texts_at(s: &Session, plan: Id) -> T<Vec<(String, f64, f64)>> {
        let block = block_of(s, plan).ok_or("no block")?;
        let texts = block.entities.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t) } else { None });
        Ok(texts.map(|t| (t.value.clone(), t.align_pt.unwrap_or(t.insert).x, t.align_pt.unwrap_or(t.insert).y)).collect())
    }

    /// Every kind of plan dimension and the wall type tags on, on `plan`.
    pub(crate) fn everything_on(s: &mut Session, plan: Id) -> R {
        for p in [json!({}), json!({ "interior": true }), json!({ "locate": true }), json!({ "grid": true })] {
            let mut p = p;
            p["view"] = json!(plan.0);
            s.execute("autodim", &p)?;
        }
        s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    /// `tools/print-review.mjs`'s ground floor with all that p03 shows: the walls, openings and grids of
    /// `autodim`'s house, the stair and a door's swing, three rooms, four detail tags, four elevation and two section lines.
    pub(crate) fn dressed_house() -> T<(Session, Id)> {
        let (mut s, plan) = crate::autodim::tests::house()?;
        let id = |r: &Value| r["viewId"].as_u64().map(Id).ok_or("no id");
        s.execute("layer.new", &json!({ "name": "STAIR", "current": true }))?;
        s.execute("layerrole", &json!({ "layer": "STAIR", "role": "seen" }))?;
        for i in 0..15 {
            let x = 1500 + i * 255;
            s.execute("line", &json!({ "points": [[x, 6100], [x, 7017]] }))?;
        }
        s.execute("line", &json!({ "points": [[1500, 6100], [5070, 6100]] }))?;
        s.execute("line", &json!({ "points": [[1700, 6550], [4900, 6550]] }))?;
        s.execute("text", &json!({ "at": [2700, 6620], "text": "UP 15R" }))?;
        s.execute("arc", &json!({ "center": [9508.5, 4800], "radius": 900, "start": 0, "end": 90 }))?;
        s.execute("line", &json!({ "points": [[9508.5, 4800], [10408.5, 4800]] }))?;
        for (name, x, y) in [("Living Room", 2700, 4300), ("Office", 7000, 2500), ("Kitchen", 7900, 5600)] {
            s.execute("room", &json!({ "viewId": plan.0, "at": { "x": x, "y": y }, "name": name }))?;
        }
        let mut details = Vec::new();
        for (name, width) in [("W1 Exterior Wall", 183.0), ("P1 Partition", 115.0), ("C1 Corner", 0.0), ("J1 Jamb", 0.0)] {
            let detail = id(&s.execute("newdetail", &json!({ "name": name, "cutDirection": "plan" }))?)?;
            details.push(detail);
            if width > 0.0 {
                s.execute("editview", &json!({ "viewId": detail.0 }))?;
                s.execute("layer.current", &json!({ "name": "0" }))?;
                let r = s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
                let line = r["handles"][0].as_str().or(r["handle"].as_str()).ok_or("no line")?.to_owned();
                s.execute("detailref", &json!({ "handle": line, "kind": "exterior_face" }))?;
                s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
                s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
                s.execute("line", &json!({ "points": [[0, width], [1000, width]] }))?;
            }
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("layerrole", &json!({ "layer": "TAGS", "role": "annotation" }))?;
        let tags =
            [((4300, 0), (4300, -900), false), ((5400, 3000), (4700, 3000), false), ((0, 0), (-700, -700), true), ((3000, 30), (2100, -900), true)];
        for (detail, (tip, bubble, corner)) in details.iter().zip(tags) {
            let at = |p: (i32, i32)| json!({ "x": p.0, "y": p.1 });
            s.execute("detailtag", &json!({ "detailViewId": detail.0, "corner": corner, "tip": at(tip), "bubble": at(bubble) }))?;
        }
        let mut cut = |command: &str, name: &str, a: [i32; 2], b: [i32; 2]| {
            let at = |p: [i32; 2]| json!({ "x": p[0], "y": p[1] });
            s.execute(command, &json!({ "name": name, "inferLines": false, "hostViewId": plan.0, "cutFrom": at(a), "cutTo": at(b) })).map(|_| ())
        };
        cut("newelevationline", "South Elevation", [-1000, -1500], [10600, -1500])?;
        cut("newelevationline", "East Elevation", [11100, -1000], [11100, 8200])?;
        cut("newelevationline", "North Elevation", [10600, 8700], [-1000, 8700])?;
        cut("newelevationline", "West Elevation", [-1500, 8200], [-1500, -1000])?;
        cut("newsectionline", "Section A-A", [2100, -1000], [2100, 8200])?;
        cut("newsectionline", "Section B-B", [-1000, 1900], [10600, 1900])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    /// Every place a generated text or circle of `view` meets another or a placed one, or one of its dimension
    /// lines crosses a text or circle, or a drawn line a generated text. Read from the blocks as they are drawn.
    fn clashes(s: &Session, view: Id) -> T<Vec<String>> {
        let d = s.doc()?;
        let of =
            |name: String| -> Vec<EntityKind> { d.block(&name).map(|b| b.entities.iter().map(|e| e.kind.clone()).collect()).unwrap_or_default() };
        let (generated, placed) = (of(annotation_block_name(view)), of(view_block_name(view)));
        let boxes = |kinds: &[EntityKind]| {
            let (texts, _, circles) = drawn(d, kinds);
            let circle = |(c, r): (Vec2, f64)| ("circle".to_owned(), Bounds2::from_points([c - Vec2::new(r, r), c + Vec2::new(r, r)]));
            texts.into_iter().chain(circles.into_iter().map(circle)).collect::<Vec<_>>()
        };
        let (ours, theirs) = (boxes(&generated), boxes(&placed));
        let meet = |a: &Bounds2, b: &Bounds2| a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y;
        let own = |(s, a): &(String, Bounds2), (t, b): &(String, Bounds2)| {
            // A symbol's own text in its own circle.
            t == "circle" && s != "dimension" && b.contains_box(a) && (a.center().x - b.center().x).abs() < 1.0
        };
        let mut out = Vec::new();
        for (i, a) in ours.iter().enumerate() {
            for b in ours.iter().skip(i + 1).chain(&theirs) {
                if meet(&a.1.expand(-1e-6), &b.1) && !own(a, b) && !own(b, a) {
                    out.push(format!("{} {:?} meets {} {:?}", a.0, a.1.center(), b.0, b.1.center()));
                }
            }
        }
        let mut dim_lines = Vec::new();
        for k in &generated {
            if let EntityKind::Dimension(dm) = k {
                let g = dimension_in(d, dm);
                let lines = g.lines.iter().zip(&g.line_roles).filter(|(_, r)| **r == DimLine::Dim);
                dim_lines.extend(lines.flat_map(|(l, _)| l.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()));
            }
        }
        for (t, b) in ours.iter().chain(&theirs) {
            let b = b.expand(-1e-6);
            out.extend(dim_lines.iter().filter(|(p, q)| crosses(&b, *p, *q)).map(|(p, q)| format!("dimension line {p:?} {q:?} crosses {t}")));
        }
        for k in &placed {
            let EntityKind::Line(l) = k else { continue };
            let through = ours.iter().filter(|(t, b)| t != "circle" && crosses(&b.expand(-1e-6), l.a.xy(), l.b.xy()));
            out.extend(through.map(|(t, b)| format!("{:?} {:?} crosses {t} {:?}", l.a, l.b, b.center())));
        }
        Ok(out)
    }

    #[test]
    fn a_dressed_plans_marks_stand_clear_of_each_other_and_of_what_is_drawn() -> R {
        let (mut s, plan) = dressed_house()?;
        let view = |s: &Session| -> T<Vec<EntityKind>> {
            Ok(s.doc()?.block(&view_block_name(plan)).ok_or("no block")?.entities.iter().map(|e| e.kind.clone()).collect())
        };
        let kept = ["Living Room", "Office", "Kitchen", "A", "B", "1", "2", "3"];
        let placed =
            |s: &Session| -> T<Vec<(String, f64, f64)>> { Ok(texts_at(s, plan)?.into_iter().filter(|t| kept.contains(&t.0.as_str())).collect()) };
        let (drawn_before, placed_before) = (view(&s)?, placed(&s)?);
        assert!(placed_before.len() >= 3 + 4 + 10, "{placed_before:?}");
        everything_on(&mut s, plan)?;
        let tags = texts_at(&s, plan)?.iter().filter(|t| t.0 == "W1" || t.0 == "W2").count();
        assert!(tags >= 3, "the walls are tagged: {tags}");
        assert_eq!(clashes(&s, plan)?, Vec::<String>::new());
        assert_eq!(view(&s)?, drawn_before);
        assert_eq!(placed(&s)?, placed_before);

        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_section_line_breaks_round_a_room_tag_a_bubble_and_a_drawn_text_and_nothing_else_changes() -> R {
        let (mut s, plan) = crate::autodim::tests::placed()?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [6000, 0], [6000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [5800, 200], [5800, 3800], [200, 3800]], "closed": true }))?;
        s.execute("room", &json!({ "viewId": plan.0, "at": { "x": 3000, "y": 2000 }, "name": "Living Room" }))?;
        let detail = s.execute("newdetail", &json!({ "name": "D1", "cutDirection": "plan" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail, "tip": { "x": 5200, "y": 200 }, "bubble": { "x": 5200, "y": 2000 } }))?;
        s.execute("text", &json!({ "at": [500, 1950], "text": "NOTE", "height": 200 }))?;
        let view = |s: &Session| -> T<Vec<EntityKind>> {
            Ok(s.doc()?.block(&view_block_name(plan)).ok_or("no block")?.entities.iter().map(|e| e.kind.clone()).collect())
        };
        let (drawn_before, tags_before) = (view(&s)?, texts_at(&s, plan)?);
        assert_eq!(tags_before.len(), 3, "{tags_before:?}");
        let number = tags_before.iter().find(|t| (t.2 - 2000.0).abs() < 1.0).ok_or("no number")?.clone();
        assert!((number.1 - 3000.0).abs() < 1.0);
        let note = drawn_before.iter().find_map(|k| if let EntityKind::Text(t) = k { text_box(s.doc().ok()?, t) } else { None }).ok_or("no note")?;

        s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "inferLines": false, "hostViewId": plan.0, "cutFrom": {"x": -1000, "y": 2000}, "cutTo": {"x": 7000, "y": 2000} }),
        )?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let on_line: Vec<(f64, f64)> = items(&s, plan)?
            .into_iter()
            .filter_map(|i| if let Item::Line(a, b) = i { (a.y == 2000.0 && b.y == 2000.0).then_some((a.x, b.x)) } else { None })
            .collect();
        let half = text_width(&text_font(s.doc()?), "Living Room", CUT_TEXT_MM, 1.0) / 2.0;
        // From end to end, less 50 either side of the note, the whole room tag and the bubble.
        let (note0, note1) = (note.middle.x - note.half.x, note.middle.x + note.half.x);
        let mut want = vec![(-1000.0, note0 - 50.0), (note1 + 50.0, number.1 - half - 50.0), (number.1 + half + 50.0, 4900.0), (5500.0, 7000.0)];
        let mut got = on_line;
        let from = if got.first().is_some_and(|p| p.0 > p.1) { -1.0 } else { 1.0 };
        if from < 0.0 {
            got = got.into_iter().rev().map(|(a, b)| (b, a)).collect();
        }
        want.retain(|p| p.1 - p.0 >= PIECE_MM);
        assert_eq!((got.len(), want.len()), (4, 4), "{got:?}");
        assert!(got.iter().zip(&want).all(|(g, w)| (g.0 - w.0).abs() < 0.01 && (g.1 - w.1).abs() < 0.01), "{got:?} {want:?}");

        // Its arrows and letters are whole, and so is the line itself.
        let lines = items(&s, plan)?.iter().filter(|i| matches!(i, Item::Line(..))).count();
        assert_eq!((lines, texts(&s, plan)?.iter().filter(|t| *t == "A").count()), (4 + 2 * 3, 2));
        let dp = DrawingProject::new(s.doc()?).map_err(|e| e.to_string())?;
        let cuts = compute_cut_lines_for_view(&dp, plan)?;
        assert_eq!(cuts.len(), 1);
        assert!(((cuts[0].from.x - cuts[0].to.x).abs() - 8000.0).abs() < 1e-6 && cuts[0].from.y == 2000.0);
        // What was placed is where it was.
        assert_eq!(view(&s)?, drawn_before);
        assert!(tags_before.iter().all(|t| texts_at(&s, plan).is_ok_and(|now| now.contains(t))));
        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_broken_line_keeps_its_ends_and_leaves_out_short_pieces() {
        let pieces = |boxes: &[(f64, f64)], circles: &[(f64, f64)], to: f64, f: f64| -> Vec<(i64, i64)> {
            let boxes = boxes.iter().map(|(x, y)| Turned { middle: Vec2::new(*x, *y), axis: Vec2::X, half: Vec2::new(100.0, 50.0) }).collect();
            let stops = Stops { boxes, circles: circles.iter().map(|(x, y)| (Vec2::new(*x, *y), 250.0)).collect() };
            let lines = broken_line(Vec3::ZERO, v(to, 0.0), &stops, f);
            lines.iter().map(|(a, b)| (a.x.round() as i64, b.x.round() as i64)).collect()
        };
        assert_eq!(pieces(&[], &[], 5000.0, 1.0), [(0, 5000)]);
        assert_eq!(pieces(&[(2000.0, 0.0)], &[], 5000.0, 1.0), [(0, 1850), (2150, 5000)]);
        assert_eq!(pieces(&[(2000.0, 90.0)], &[], 5000.0, 1.0), [(0, 1850), (2150, 5000)], "nearer than the gap");
        assert_eq!(pieces(&[(2000.0, 110.0)], &[], 5000.0, 1.0), [(0, 5000)]);
        assert_eq!(pieces(&[], &[(2000.0, 0.0)], 5000.0, 1.0), [(0, 1700), (2300, 5000)]);
        assert_eq!(pieces(&[], &[(2000.0, 310.0)], 5000.0, 1.0), [(0, 5000)]);
        assert_eq!(pieces(&[(2000.0, 0.0), (2390.0, 0.0)], &[], 5000.0, 1.0), [(0, 1850), (2540, 5000)], "90 between two gaps");
        assert_eq!(pieces(&[(2410.0, 0.0), (2000.0, 0.0)], &[], 5000.0, 1.0), [(0, 1850), (2150, 2260), (2560, 5000)]);
        assert_eq!(pieces(&[(100.0, 0.0), (4900.0, 0.0)], &[], 5000.0, 1.0), [(0, 5000)], "both ends stay");
        assert_eq!(pieces(&[], &[(200.0, 0.0)], 5000.0, 1.0), [(0, 250), (500, 5000)]);
        assert_eq!(pieces(&[(200.0, 0.0)], &[], 450.0, 1.0), [(0, 450)], "a line shorter than its two ends");
        assert_eq!(pieces(&[(2000.0, 0.0)], &[], 5000.0, 2.0), [(0, 1800), (2200, 5000)], "at 1:100");
    }

    #[test]
    fn an_opening_mark_takes_a_place_2_mm_off_other_text_when_it_has_one() {
        let font = TextFont::default();
        let mark = PlanMark {
            plan: Id(1),
            mark: "D04".into(),
            at: Point2 { x: 0.0, y: 0.0 },
            out: Point2 { x: 0.0, y: 1.0 },
            width: 900.0,
            wall_width: 100.0,
        };
        let half = text_width(&font, "D04", CUT_TEXT_MM, 1.0) / 2.0;
        // An area beside each square place, `gap` off it.
        let placed = |gaps: &[(f64, f64)]| {
            let mut taken = Taken::default();
            for (y, gap) in gaps {
                let middle = Vec2::new(half + gap + 300.0, *y);
                taken.add(&Shape { boxes: vec![Turned { middle, axis: Vec2::X, half: Vec2::new(300.0, 125.0) }], lines: Vec::new() });
            }
            match place_marks(&font, std::slice::from_ref(&mark), Id(1), 1.0, &mut taken).as_slice() {
                [Item::Text(at, _, _)] => (at.x.round() as i64, at.y.round() as i64),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(placed(&[]), (0, 400));
        assert_eq!(placed(&[(400.0, 110.0)]), (0, 400));
        assert_eq!(placed(&[(400.0, 75.0)]), (0, -400), "2 mm off on the other side");
        // Boxes all round, so that no place has 2 mm: the first with 1 mm.
        let mut taken = Taken::default();
        for x in [-3000.0, 3000.0] {
            let middle = Vec2::new(x, 0.0);
            taken.add(&Shape { boxes: vec![Turned { middle, axis: Vec2::X, half: Vec2::new(3000.0 - half - 75.0, 5000.0) }], lines: Vec::new() });
        }
        let only = place_marks(&font, std::slice::from_ref(&mark), Id(1), 1.0, &mut taken);
        assert!(matches!(only.as_slice(), [Item::Text(at, _, _)] if near(*at, v(0.0, 400.0))), "{only:?}");
    }

    /// A string of spans between `stations` along x at y 0, `out` up or down.
    fn string_of(stations: &[f64], up: bool) -> Vec<DimSpan> {
        let out = Point2 { x: 0.0, y: if up { 1.0 } else { -1.0 } };
        let place = Place::Out { out, off: 800.0, stack: 0, rank: 0, carried: false };
        let at = |x: f64, y: f64| Point2 { x, y };
        let span = |w: &[f64]| DimSpan { a: at(w[0], 0.0), b: at(w[1], 0.0), rotation: 0.0, line_at: at(w[1], 800.0 * out.y), string: 0, place };
        stations.windows(2).map(span).collect()
    }

    #[test]
    fn a_number_too_wide_for_its_span_goes_past_the_strings_end_or_to_a_second_row() -> R {
        let (s, _) = crate::autodim::tests::placed()?;
        let d = s.doc()?;
        let style = current_dim_style(d);
        for up in [true, false] {
            // 1085, 115 and 5400; two narrow neighbours; an end of 100.
            for stations in [vec![0.0, 1085.0, 1200.0, 6600.0], vec![0.0, 2000.0, 2115.0, 2230.0, 5000.0], vec![0.0, 1000.0, 1100.0]] {
                let spans = string_of(&stations, up);
                let row = string_row(d, &style, 0, &spans, 50.0, Ends::Beyond, 0.5);
                assert_eq!(row.shape.boxes.len(), spans.len());
                for (i, a) in row.shape.boxes.iter().enumerate() {
                    assert!(row.shape.boxes.iter().skip(i + 1).all(|b| !a.meets(b, 0.0)), "{stations:?}: {:?}", row.shape.boxes);
                    assert!(row.shape.lines.iter().all(|(p, q)| !a.crossed(*p, *q, 0.0)), "{stations:?} up {up}: {:?}", row.shape);
                }
                let moved: Vec<bool> = row.numbers.iter().map(Option::is_some).collect();
                let narrow: Vec<bool> = stations.windows(2).map(|w| w[1] - w[0] < 200.0).collect();
                assert_eq!(moved, narrow, "only a number that does not fit moves");
                if stations.len() == 3 {
                    let (end, first) = (row.shape.boxes[1], row.shape.boxes[0]);
                    assert!(end.middle.x - end.half.x > 1100.0, "past the end: {end:?}");
                    assert!((end.middle.y - first.middle.y).abs() < 1.0, "in line: {end:?} {first:?}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_plan_with_nothing_in_the_way_is_laid_out_as_each_mark_first_stands() -> R {
        let (mut s, plan) = crate::autodim::tests::placed()?;
        crate::autodim::tests::outline(
            &mut s,
            &["WALL-EXT"],
            &[(0, [0.0, 0.0, 6000.0, 200.0]), (0, [0.0, 3800.0, 6000.0, 4000.0]), (0, [0.0, 0.0, 200.0, 4000.0]), (0, [5800.0, 0.0, 6000.0, 4000.0])],
            &[[2000.0, 0.0, 3200.0, 200.0]],
        )?;
        s.execute("layer.new", &json!({ "name": "WINDOW", "current": true }))?;
        s.execute("line", &json!({ "points": [[2000, 100], [3200, 100]] }))?;
        s.execute("autodim", &json!({}))?;
        s.execute("autodim", &json!({ "interior": true }))?;
        let mut lines: Vec<(i64, i64)> = Vec::new();
        for e in block_of(&s, plan).ok_or("no block")?.entities.iter() {
            if let EntityKind::Dimension(dm) = &e.kind {
                assert!(!dm.user_text_pos, "every number fits");
                let DimKind::Linear { rotation } = dm.kind else { return Err("not linear".into()) };
                let up = rotation.abs() > 1.0;
                lines.push((i64::from(up), if up { dm.defpt.x } else { dm.defpt.y }.round() as i64));
            }
        }
        lines.sort();
        assert_eq!(lines, [(0, -800), (0, -800), (0, -800), (0, 1367), (0, 4800), (1, -800), (1, 4100)], "the present places");
        assert_eq!(texts_at(&s, plan)?.iter().map(|m| (m.1.round(), m.2.round())).collect::<Vec<_>>(), [(2600.0, -300.0)]);
        Ok(())
    }

    /// Run in release with `--ignored --nocapture`: the time to lay out a plan of 60 openings and 20 rooms.
    #[test]
    #[ignore = "timing, in release"]
    fn a_large_plan_is_laid_out_quickly() -> R {
        let (mut s, plan) = crate::autodim::tests::placed()?;
        let (w, h, t) = (5.0 * 5000.0, 4.0 * 5000.0, 200.0);
        let mut walls = Vec::new();
        for i in 0..=5 {
            let x = f64::from(i) * 5000.0;
            walls.push((usize::from(i % 5 != 0), [x, 0.0, x + t, h + t]));
        }
        for j in 0..=4 {
            let y = f64::from(j) * 5000.0;
            walls.push((usize::from(j % 4 != 0), [0.0, y, w + t, y + t]));
        }
        walls.sort_by_key(|w| w.0);
        let mut holes = Vec::new();
        for i in 0..5 {
            for j in 0..=4 {
                let (x, y) = (f64::from(i) * 5000.0, f64::from(j) * 5000.0);
                holes.push([x + 1500.0, y, x + 2700.0, y + t]);
                holes.extend((j == 0 || j == 4).then_some([x + 3300.0, y, x + 4100.0, y + t]));
            }
        }
        for i in 0..=5 {
            for j in 0..4 {
                let (x, y) = (f64::from(i) * 5000.0, f64::from(j) * 5000.0);
                holes.push([x, y + 1800.0, x + t, y + 2700.0]);
            }
        }
        holes.push([0.0, 3500.0, t, 4300.0]);
        assert_eq!(holes.len(), 60);
        crate::autodim::tests::outline(&mut s, &["WALL-EXT", "WALL-INT"], &walls, &holes)?;
        s.execute("layer.new", &json!({ "name": "WINDOW", "current": true }))?;
        for [x0, y0, x1, y1] in &holes {
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let points = if x1 - x0 > y1 - y0 { [[*x0, my], [*x1, my]] } else { [[mx, *y0], [mx, *y1]] };
            s.execute("line", &json!({ "points": points }))?;
        }
        for i in 0..20 {
            let at = json!({ "x": f64::from(i % 5) * 5000.0 + 2600.0, "y": f64::from(i / 5) * 5000.0 + 2600.0 });
            s.execute("room", &json!({ "viewId": plan.0, "at": at, "name": format!("Room {i}") }))?;
        }
        everything_on(&mut s, plan)?;
        let d = s.doc()?;
        let dp = DrawingProject::new(d).map_err(|e| e.to_string())?;
        let (marks, (rooms, _), tags) = (marks(&dp).0, room_tags_and_sides(d), wall_tags(d));
        assert_eq!((marks.len(), rooms.len()), (60, 20));
        let time = |f: &dyn Fn() -> usize| {
            let from = std::time::Instant::now();
            let n = (0..10).map(|_| f()).sum::<usize>() / 10;
            (n, from.elapsed().as_secs_f64() * 100.0)
        };
        let (n, whole) = time(&|| plan_items(&dp, plan, &|_| None, &marks, (&rooms, &[]), &tags).map_or(0, |i| i.len()));
        let (spans, dims) = time(&|| crate::autodim::plan_dims(&dp, plan, 1.0).len());
        println!("{n} items in {whole:.1} ms, of which {dims:.1} ms finds the {spans} dimensions");
        assert!(cfg!(debug_assertions) || whole < 100.0, "{whole} ms");
        Ok(())
    }

    /// The texts and the dimensions' lengths in view `id`'s framing annotation block, each sorted.
    fn framing_words(d: &Drawing, id: Id) -> T<(Vec<String>, Vec<i64>)> {
        let b = d.block(&framing_annotation_block_name(id)).ok_or("no framing annotation")?;
        let (mut texts, mut lengths) = (Vec::new(), Vec::new());
        for e in b.entities.iter() {
            match &e.kind {
                EntityKind::Text(t) => texts.push(t.value.clone()),
                EntityKind::Dimension(dm) => {
                    let DimKind::Linear { rotation } = dm.kind else { return Err("not linear".into()) };
                    let (sin, cos) = rotation.sin_cos();
                    lengths.push(((dm.p14.x - dm.p13.x) * cos + (dm.p14.y - dm.p13.y) * sin).abs().round() as i64);
                }
                _ => {}
            }
        }
        texts.sort();
        lengths.sort_unstable();
        Ok((texts, lengths))
    }

    /// [`crate::autodim::tests::house`] with a room, a tagged detail of two layers and a section, its assembly block made.
    fn framed_house() -> T<(Session, Id)> {
        let (mut s, plan) = crate::autodim::tests::house()?;
        s.execute("room", &json!({ "viewId": plan.0, "at": {"x": 2700, "y": 3600}, "name": "Living Room" }))?;
        let cut = json!({ "name": "Section Q", "hostViewId": plan.0, "cutFrom": {"x": -1000, "y": 3000}, "cutTo": {"x": 10600, "y": 3000} });
        s.execute("newsectionline", &cut)?;
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let before: Vec<_> = s.doc()?.block(&view_block_name(detail)).map(|b| b.entities.iter().map(|e| e.handle).collect()).unwrap_or_default();
        s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
        let b = s.doc()?.block(&view_block_name(detail)).ok_or("no detail block")?;
        let face = b.entities.iter().map(|e| e.handle).find(|h| !before.contains(h)).ok_or("no face")?;
        s.execute("detailref", &json!({ "handle": face.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        for y in [40, 140] {
            s.execute("line", &json!({ "points": [[0, y], [1000, y]] }))?;
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 4000, "y": 0}, "bubble": {"x": 4000, "y": 1500} }))?;
        s.execute("editview", &json!({}))?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    /// `d` without view `id`'s framing annotation: neither the block nor its reference.
    fn unframed(d: &Drawing, id: Id) -> Drawing {
        let name = framing_annotation_block_name(id);
        let mut bare = d.clone();
        bare.blocks.remove(&name);
        let reference = bare.model.iter().find(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == name)).map(|e| e.handle);
        if let Some(h) = reference {
            bare.model.remove(h);
        }
        bare
    }

    /// The one viewport showing view `id`'s assembly, and its layout.
    fn framing_viewport(d: &Drawing, id: Id) -> T<(String, cadcraft_doc::Handle, cadcraft_doc::Viewport)> {
        let all = d.layouts.iter().flat_map(|l| l.entities.iter().map(move |e| (l, e)));
        for (l, e) in all {
            if let EntityKind::Viewport(vp) = &e.kind
                && read_entity_data(&e.common)?.assembly_of == Some(id)
            {
                return Ok((l.name.clone(), e.handle, vp.clone()));
            }
        }
        Err("no framing viewport".into())
    }

    /// Whether the framing viewport's window holds the assembly and its annotation.
    fn framing_whole(d: &Drawing, id: Id) -> T<bool> {
        let (_, _, vp) = framing_viewport(d, id)?;
        let shown = d.extents(&Space::Block(assembly_block_name(id))).union(&d.extents(&Space::Block(framing_annotation_block_name(id))));
        let half = Vec2::new(vp.width * vp.view_height / vp.height / 2.0, vp.view_height / 2.0);
        let (lo, hi) = (vp.view_center - half, vp.view_center + half);
        Ok(shown.min.x >= lo.x - 1e-3 && shown.min.y >= lo.y - 1e-3 && shown.max.x <= hi.x + 1e-3 && shown.max.y <= hi.y + 1e-3)
    }

    #[test]
    fn a_framing_sheet_has_the_grids_marks_and_dimensions_and_nothing_else_of_the_plan() -> R {
        let (mut s, plan) = framed_house()?;
        s.execute("sheetset", &json!({}))?;
        let d = s.doc()?;
        assert!(read_document(d)?.auto_dim_plans.is_empty(), "AUTODIM is off");
        let (texts, lengths) = framing_words(d, plan)?;
        let mut want: Vec<String> = marks(&DrawingProject::new(d)?).0.iter().filter(|m| m.plan == plan).map(|m| m.mark.clone()).collect();
        assert_eq!(want.len(), 9, "every opening has a mark");
        want.extend(["1", "1", "2", "2", "3", "3", "A", "A", "B", "B"].map(String::from));
        want.sort();
        assert_eq!(texts, want, "marks and grid names, no room, wall tag or section name");
        assert!(lengths.contains(&9600) && lengths.contains(&7200) && lengths.contains(&1800) && lengths.contains(&5400), "{lengths:?}");

        // The grid lines come too: the plan's own block, where they are drawn, is not on the sheet.
        let block = d.block(&framing_annotation_block_name(plan)).ok_or("no block")?;
        assert_eq!(block.entities.iter().filter(|e| e.common.linetype == GRID_LINETYPE).count(), 5 + 10, "five lines, a stem at each end");
        assert!(matches!(block.entities.iter().next().map(|e| &e.kind), Some(EntityKind::Line(_))), "the grids first");

        // On the framing sheet only.
        let bare = unframed(d, plan);
        let framing = framing_viewport(d, plan)?.0;
        for l in d.layouts.iter() {
            let paper = Space::Paper(l.name.clone());
            let [with, without] = [d, &bare].map(|d| {
                let list = build_plot(d, &paper, &Options::default());
                format!("{:?} {:?} {:?}", list.prims, list.verts, list.tris)
            });
            assert_eq!(with != without, l.name == framing, "{}", l.name);
        }
        assert!(framing_whole(d, plan)?);
        Ok(())
    }

    #[test]
    fn a_framing_sheets_numbers_are_the_plan_sheets() -> R {
        let (mut s, plan) = framed_house()?;
        s.execute("autodim", &json!({ "view": plan.0 }))?;
        s.execute("autodim", &json!({ "view": plan.0, "grid": true }))?;
        let mut own: Vec<i64> = Vec::new();
        for e in s.doc()?.block(&annotation_block_name(plan)).ok_or("no block")?.entities.iter() {
            if let EntityKind::Dimension(dm) = &e.kind {
                let DimKind::Linear { rotation } = dm.kind else { return Err("not linear".into()) };
                let (sin, cos) = rotation.sin_cos();
                own.push(((dm.p14.x - dm.p13.x) * cos + (dm.p14.y - dm.p13.y) * sin).abs().round() as i64);
            }
        }
        own.sort_unstable();
        assert_eq!(framing_words(s.doc()?, plan)?.1, own);
        Ok(())
    }

    #[test]
    fn a_framing_sheet_made_before_its_marks_is_refitted_by_sheetset() -> R {
        let (mut s, plan) = framed_house()?;
        s.execute("sheetset", &json!({}))?;
        // As it was: the assembly alone, filling a window centred on it.
        let mut old = unframed(s.doc()?, plan);
        let ext = old.extents(&Space::Block(assembly_block_name(plan)));
        let (_, h, vp) = framing_viewport(&old, plan)?;
        let n = crate::sheets::viewport_scale(&vp);
        old.modify_entity(h, |e| {
            if let EntityKind::Viewport(vp) = &mut e.kind {
                vp.view_center = ext.center() + Vec2::new(vp.width * n / 2.0 - ext.width() / 2.0, 0.0);
            }
        })
        .map_err(|e| e.to_string())?;
        *s.doc_mut()? = old;
        s.execute("sheetset", &json!({}))?;
        assert!(framing_whole(s.doc()?, plan)?);
        assert!(same_size(crate::sheets::viewport_scale(&framing_viewport(s.doc()?, plan)?.2), n), "at its scale, since that fits");
        assert!(settled(s.doc()?)?);
        Ok(())
    }

    #[test]
    fn a_framing_sheets_marks_follow_the_plan_and_are_seen_by_nothing_else() -> R {
        let (mut s, plan) = framed_house()?;
        s.execute("sheetset", &json!({}))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let block = |s: &Session| -> T<Arc<Block>> { Ok(s.doc()?.blocks.get(&framing_annotation_block_name(plan)).cloned().ok_or("no block")?) };
        let steps = |s: &Session| -> T<usize> { Ok(s.state()?.undo.len()) };
        let before = block(&s)?;
        let (lengths, n) = (framing_words(s.doc()?, plan)?.1, steps(&s)?);
        s.execute("stretch", &json!({ "window": [[1100, -50], [3100, 250]], "delta": [100, 0] }))?;
        assert_eq!(steps(&s)?, n + 1, "one undo step");
        assert_ne!(framing_words(s.doc()?, plan)?.1, lengths);
        s.undo()?;
        assert_eq!(framing_words(s.doc()?, plan)?.1, lengths);
        let now = block(&s)?;
        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        assert!(Arc::ptr_eq(&block(&s)?, &now) && now.entities.len() == before.entities.len(), "not rewritten");

        let d = s.doc()?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(d).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(plan_changes(&back)?.is_empty(), "nothing to do after a round trip");
        let bare = unframed(d, plan);
        let seen = |d: &Drawing| -> T<String> {
            let project = crate::export::drawing_to_project(d).map_err(|e| e.to_string())?.0;
            Ok(format!("{:?} {}", crate::bom::bom_rows(d), serde_json::to_string(&project)?))
        };
        assert_eq!(seen(d)?, seen(&bare)?);
        let insert = d.model.iter().find(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == framing_annotation_block_name(plan)));
        let insert = insert.ok_or("no reference")?;
        assert_eq!(insert.common.layer, assembly_block_name(plan));
        assert!(crate::views::model_hidden(d, insert));

        // No assembly, nothing to annotate.
        s.doc_mut()?.blocks.remove(&assembly_block_name(plan));
        annotation_observer(&mut s, &Arc::new(Drawing::default()));
        assert!(block(&s)?.entities.is_empty());
        Ok(())
    }

    #[test]
    fn a_sections_framing_sheet_has_its_levels_and_grids() -> R {
        let (mut s, _, _, sec, _) = gridded()?;
        let d = s.doc_mut()?;
        let name = assembly_block_name(sec);
        d.blocks.insert(name.clone(), Arc::new(Block::new(&name)));
        let stud = EntityKind::Line(Line { a: v(0.0, 0.0), b: v(0.0, 2400.0) });
        d.add(&Space::Block(name), Common::default(), stud).map_err(|e| e.to_string())?;
        annotation_observer(&mut s, &Arc::new(Drawing::default()));
        let d = s.doc()?;
        let (texts, lengths) = framing_words(d, sec)?;
        assert!(texts.iter().any(|t| t == "Level 2 +3000"), "{texts:?}");
        assert!(texts.iter().any(|t| t == "1"), "the grid's name: {texts:?}");
        assert!(lengths.contains(&3000), "{lengths:?}");
        let mut with = d.clone();
        crate::sheets::create_sheet(&mut with, "S1", &[], &[sec])?;
        assert!(framing_whole(&with, sec)?);
        Ok(())
    }

    #[test]
    fn a_sections_room_names_and_slope_marks_stand_clear_of_its_tags_and_grids() -> R {
        let (mut s, plan, _, sec) = crate::sectionrooms::tests::house()?;
        // A grid across the roof's figures, and a floor detail's bubble over the middle of Study.
        datum_line(&mut s, plan, [1000.0, -500.0], [1000.0, 4500.0])?;
        let floor = s.execute("newdetail", &json!({ "name": "F1 Floor", "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        s.execute("line", &json!({ "points": [[800, 6000], [5000, 8100]] }))?;
        s.execute("line", &json!({ "points": [[1000, 0], [1000, 6000]] }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        for y in [2700, 3000] {
            s.execute("line", &json!({ "points": [[1100, y], [8900, y]] }))?;
        }
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        let study = |s: &Session| -> T<Vec<(f64, f64)>> {
            Ok(texts_at(s, sec)?.into_iter().filter(|t| t.0 == "Study" || t.0 == "202").map(|t| (t.1, t.2)).collect())
        };
        let before = study(&s)?;
        assert_eq!(before.len(), 2);
        s.execute("heightmark", &json!({ "at": { "x": 2700, "y": 6950 }, "kind": "slope" }))?;
        let tag = json!({ "detailViewId": floor, "corner": false, "tip": { "x": 4000, "y": 3000 }, "bubble": { "x": 4000, "y": 3600 } });
        s.execute("detailtag", &tag)?;

        let after = study(&s)?;
        assert!(after != before && after.len() == 2 && after[0].0 == after[1].0, "{after:?}");
        assert!(after.iter().all(|(x, y)| *x > 1000.0 && *x < 7000.0 && *y > 3000.0), "in Study, on Level 2: {after:?}");
        assert_eq!(clashes(&s, sec)?, Vec::<String>::new());
        let kinds: Vec<EntityKind> = block_of(&s, sec).ok_or("no block")?.entities.iter().map(|e| e.kind.clone()).collect();
        let (texts, lines, _) = drawn(s.doc()?, &kinds);
        assert!(texts.iter().any(|t| t.0.contains('°')), "{texts:?}");
        for (t, b) in &texts {
            assert!(!lines.iter().any(|(p, q)| crosses(&b.expand(-1e-6), *p, *q)), "{t} is struck through");
        }
        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_sections_wall_type_tag_moves_along_its_run_only_out_of_a_marks_way() -> R {
        let (s, _, _, sec) = crate::sectionrooms::tests::house()?;
        let dp = DrawingProject::new(s.doc()?)?;
        let p = |x: f64, y: f64| Point2 { x, y };
        let run = lamb_core::derivation::walls::RunCurve::Line { from: p(0.0, 9000.0), to: p(6000.0, 9000.0) };
        let tags = [WallTag { plan: sec, mark: "R1".into(), at: p(3000.0, 9000.0), inward: p(0.0, -1.0), half_width: 100.0, run }];
        let middle = |mark: Option<Item>, taken: Option<Item>| -> T<(f64, f64)> {
            let mut standing = Standing::new(&dp, sec, 50.0, &[])?;
            standing.items.extend(taken);
            standing.items.extend(mark.clone());
            let marks = shape_of(&standing.font, mark.as_slice());
            place_section_tags(&tags, sec, 1.0, &marks, &mut standing);
            match standing.items.last() {
                Some(Item::Text(at, t, _)) if t == "R1" => Ok((at.x, at.y)),
                other => Err(format!("{other:?}").into()),
            }
        };
        let text = |x: f64| Some(Item::Text(v(x, 8500.0), "12".into(), 250.0));
        assert_eq!(middle(None, None)?, (3000.0, 8500.0));
        assert_eq!(middle(None, text(3000.0))?, (3000.0, 8500.0), "for a mark alone");
        assert_eq!(middle(text(1000.0), None)?, (3000.0, 8500.0), "nothing in the way");
        let (x, y) = middle(text(3000.0), None)?;
        assert!(x > 3000.0 && y == 8500.0, "along the run: {x} {y}");
        let (back, y) = middle(text(3000.0), text(x + 100.0))?;
        assert!(back < 3000.0 && y == 8500.0, "clear of everything: {back} {y}");
        Ok(())
    }

    /// The pieces of the view's upright grid line at `x`, bottom to top without its stem, and of its level line at `y`.
    fn pieces_at(s: &Session, view: Id, x: f64, y: f64) -> T<(Vec<(f64, f64)>, Vec<(f64, f64)>)> {
        let (mut grid, mut level) = (Vec::new(), Vec::new());
        for i in items(s, view)? {
            match i {
                Item::CenterLine(a, b) if (a.x - x).abs() < 1e-6 && (b.x - x).abs() < 1e-6 => grid.push((a.y.min(b.y), a.y.max(b.y))),
                Item::LevelLine(a, b) if (a.y - y).abs() < 1e-6 && (b.y - y).abs() < 1e-6 => level.push((a.x, b.x)),
                _ => {}
            }
        }
        grid.sort_by(|p, q| p.0.total_cmp(&q.0));
        grid.pop();
        Ok((grid, level))
    }

    /// The texts of the view and its annotation that a generated grid or level line runs through.
    fn struck(s: &Session, view: Id) -> T<Vec<String>> {
        let d = s.doc()?;
        let of =
            |name: String| -> Vec<EntityKind> { d.block(&name).map(|b| b.entities.iter().map(|e| e.kind.clone()).collect()).unwrap_or_default() };
        let (ours, placed) = (of(annotation_block_name(view)), of(view_block_name(view)));
        let lines: Vec<(Vec2, Vec2)> = items(s, view)?
            .iter()
            .filter_map(|i| if let Item::Line(a, b) | Item::CenterLine(a, b) | Item::LevelLine(a, b) = i { Some((a.xy(), b.xy())) } else { None })
            .collect();
        let texts = drawn(d, &ours).0.into_iter().chain(drawn(d, &placed).0).filter(|t| t.0 != "dimension");
        Ok(texts.filter(|(_, b)| lines.iter().any(|(p, q)| crosses(&b.expand(-1e-6), *p, *q))).map(|t| t.0).collect())
    }

    #[test]
    fn a_grid_line_breaks_round_a_slope_marks_figures_when_neither_side_is_clear() -> R {
        let (mut s, plan, sec) = fixture()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "East", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": -3000}, "cutTo": {"x": 8000, "y": -3000} }),
        )?;
        let east = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert_ne!(east, sec);
        s.execute("editview", &json!({ "viewId": east.0 }))?;
        s.execute("line", &json!({ "points": [[0, 0], [8000, 4000]] }))?;
        s.execute("heightmark", &json!({ "at": { "x": 4000, "y": 2000 }, "kind": "slope" }))?;
        let texts_now = |s: &Session| -> T<Vec<(String, f64, f64)>> {
            Ok(texts_at(s, east)?.into_iter().filter(|t| t.0 == "12" || t.0 == "6" || t.0.ends_with('°')).collect())
        };
        let alone = texts_now(&s)?;
        assert_eq!(alone.len(), 3, "{alone:?}");
        // The mark's figures on its two sides are the same distance either way from the picked point.
        let degrees = alone.iter().find(|t| t.0.ends_with('°')).ok_or("no degrees")?.clone();
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        for x in [degrees.1, 8000.0 - degrees.1] {
            datum_line(&mut s, plan, [x, -5000.0], [x, 4000.0])?;
        }
        let now = texts_now(&s)?;
        assert!(now.iter().any(|t| t.0.ends_with('°') && ((t.1 - degrees.1).abs() < 1.0 || (t.1 - 8000.0 + degrees.1).abs() < 1.0)), "{now:?}");
        let at = now.iter().find(|t| t.0.ends_with('°')).ok_or("no degrees")?.clone();
        let (grid, _) = pieces_at(&s, east, at.1, f64::NAN)?;
        assert_eq!(grid.len(), 2, "{grid:?}");
        let half = LEVEL_TEXT_MM / 2.0 + CLEAR_MM;
        assert!((grid[0].1 - (at.2 - half)).abs() < 0.01 && (grid[1].0 - (at.2 + half)).abs() < 0.01, "{grid:?} {at:?}");
        assert_eq!(struck(&s, east)?, Vec::<String>::new());
        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_level_line_breaks_round_a_placed_text_and_keeps_its_end_at_its_name() -> R {
        let (mut s, _plan, sec, _l1, _l2) = levelled()?;
        let y = local_y(&s, sec, 3000.0)?;
        let before = items(&s, sec)?;
        let (_, whole) = pieces_at(&s, sec, f64::NAN, y)?;
        assert_eq!(whole.len(), 1);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let ext = s.doc()?.extents(&Space::Block(view_block_name(sec)));
        let x = ext.center().x;
        // Clear of every line: nothing changes.
        s.execute("text", &json!({ "at": [x, y + 100.0], "text": "NOTE", "height": 200 }))?;
        assert_eq!(items(&s, sec)?, before);
        s.execute("text", &json!({ "at": [x, y - 100.0], "text": "BEAM", "height": 200 }))?;
        let note = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().last().cloned().ok_or("no text")?;
        let EntityKind::Text(t) = &note.kind else { return Err("not a text".into()) };
        let b = text_box(s.doc()?, t).ok_or("no box")?;
        let (_, broken) = pieces_at(&s, sec, f64::NAN, y)?;
        let want = [(whole[0].0, b.middle.x - b.half.x - CLEAR_MM), (b.middle.x + b.half.x + CLEAR_MM, whole[0].1)];
        assert_eq!(broken.len(), 2, "{broken:?}");
        assert!(broken.iter().zip(want).all(|(g, w)| (g.0 - w.0).abs() < 0.01 && (g.1 - w.1).abs() < 0.01), "{broken:?} {want:?}");
        // The name still follows the piece it stands on.
        let now = items(&s, sec)?;
        assert!(now.windows(2).any(|w| matches!(w, [Item::LevelLine(a, b), Item::Label(at, t, _)]
            if t == "Level 2 +3000" && a.y == b.y && a.x < at.x && at.x < b.x)));
        assert_eq!(now.len(), before.len() + 1, "nothing else changed");
        assert_eq!(struck(&s, sec)?, Vec::<String>::new());
        assert!(settled(s.doc()?)?);
        s.undo()?;
        assert_eq!(items(&s, sec)?, before);
        Ok(())
    }

    #[test]
    fn lines_break_round_whole_room_names_and_tags_and_level_names_break_grid_lines_only() -> R {
        let (s, ..) = gridded()?;
        let d = s.doc()?;
        let grid = |x: f64| Item::CenterLine(v(x, -1000.0), v(x, 6000.0));
        let level = |y: f64, name: &str| level_mark((0.0, 5000.0, 7000.0), y, name.to_owned(), 250.0);
        let mut all: Vec<Item> = level(0.0, "Level 1 +0").into_iter().chain(level(150.0, "Level 2 +150")).collect();
        let named = level_items(&all);
        assert_eq!(named, 4);
        all.extend([grid(5100.0), grid(1000.0), Item::Text(v(2000.0, 150.0), "12".into(), 250.0)]);
        let whole = Turned::upright(&Bounds2::new(Vec2::new(900.0, 2000.0), Vec2::new(3000.0, 2600.0)));
        let got = broken_round_texts(d, "no such block", all.clone(), 0..named, whole.into_iter().collect(), 1.0);
        let upright = |x: f64| -> Vec<(i64, i64)> {
            let at = got
                .iter()
                .filter_map(|i| if let Item::CenterLine(a, b) = i { (a.x == x).then_some((a.y.round() as i64, b.y.round() as i64)) } else { None });
            at.collect()
        };
        let flat = |y: f64| got.iter().filter(|i| matches!(i, Item::LevelLine(a, _) if a.y == y)).count();
        assert_eq!(upright(1000.0), [(-1000, 1950), (2650, 6000)]);
        // From under Level 1's name to over Level 2's.
        assert_eq!(upright(5100.0), [(-1000, 75), (575, 6000)]);
        assert_eq!((flat(0.0), flat(150.0)), (2, 2), "round the 12 alone: {got:?}");
        let clear = vec![grid(1000.0), Item::Text(v(2000.0, 150.0), "12".into(), 250.0)];
        assert_eq!(broken_round_texts(d, "no such block", clear.clone(), 0..0, Vec::new(), 1.0), clear, "nothing in the way");
        Ok(())
    }

    /// Walls round 9600 × 7200 from the origin and a site plan, opened, with `lot` drawn in it: the session, the
    /// two views and the lot's handle.
    fn lotted(lot: &[[f64; 2]]) -> T<(Session, Id, Id, String)> {
        let (mut s, plan) = crate::schedule::tests::project()?;
        walled(&mut s, 0.0, 0.0, 9600.0, 7200.0)?;
        let site = site_plan(&mut s)?;
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        crate::schedule::tests::layer(&mut s, "LOT")?;
        let lot = crate::bom::tests::new_handle(&mut s, "pline", json!({ "vertices": lot, "closed": true }))?;
        Ok((s, plan, site, lot))
    }

    /// The site plan's setbacks as (length, wall point, lot point), to the mm, sorted.
    fn setbacks_of(s: &Session, site: Id) -> T<Vec<(i64, [i64; 2], [i64; 2])>> {
        let xy = |p: Vec3| [p.x.round() as i64, p.y.round() as i64];
        let mut out = Vec::new();
        for dm in dims_of(s, site)? {
            out.push((measured(s, &dm)?.round() as i64, xy(dm.p13), xy(dm.p14)));
        }
        out.sort();
        Ok(out)
    }

    /// Whether all that the site plan's dimensions draw is inside `lot`.
    fn drawn_inside(s: &Session, site: Id, lot: &Bounds2) -> T<bool> {
        let mut all = true;
        for dm in dims_of(s, site)? {
            let g = dimension_in(s.doc()?, &dm);
            let ink = g.lines.iter().chain(&g.fills).chain(&g.text).chain(g.text_glyphs.iter().flatten()).flatten().copied();
            all &= lot.expand(1e-6).contains_box(&Bounds2::from_points(ink));
        }
        Ok(all)
    }

    #[test]
    fn a_site_plans_setbacks_follow_the_walls_and_the_lot_in_their_undo_step() -> R {
        let (mut s, plan, site, lot) = lotted(&[[-4200.0, -9000.0], [13800.0, -9000.0], [13800.0, 23000.0], [-4200.0, 23000.0]])?;
        assert!(dims_of(&s, site)?.is_empty(), "none until AUTODIM");
        let n = undo_len(&s)?;
        let r = s.execute("autodim", &json!({ "view": site.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!((r["dimensions"].as_u64(), r["message"].as_str()), (Some(4), Some("4 setback dimensions")));
        let want = [
            (4200, [0, 3600], [-4200, 3600]),
            (4200, [9600, 3600], [13800, 3600]),
            (9000, [4800, 0], [4800, -9000]),
            (15800, [4800, 7200], [4800, 23000]),
        ];
        assert_eq!(setbacks_of(&s, site)?, want);
        assert!(drawn_inside(&s, site, &Bounds2::new(Vec2::new(-4200.0, -9000.0), Vec2::new(13800.0, 23000.0)))?);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "a round trip changes nothing");

        // The east wall 500 further out.
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let n = undo_len(&s)?;
        s.execute("stretch", &json!({ "window": [[9000, -100], [9700, 7300]], "delta": [500, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let moved = setbacks_of(&s, site)?;
        assert!(moved.contains(&(3700, [10100, 3600], [13800, 3600])) && moved.len() == 4, "{moved:?}");
        let block = block_of(&s, site).ok_or("no block")?;
        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        assert!(Arc::ptr_eq(&block, &block_of(&s, site).ok_or("no block")?), "an unrelated command rewrites nothing");
        s.undo()?;
        s.undo()?;
        assert_eq!(setbacks_of(&s, site)?, want);

        // Without the lot they go; the switch stays, and turning it on again says what is missing.
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        s.execute("erase", &json!({ "handles": [lot] }))?;
        assert!(dims_of(&s, site)?.is_empty() && read_document(s.doc()?)?.auto_dim_plans.contains(&site));
        let n = undo_len(&s)?;
        let refused = s.execute("autodim", &json!({ "view": site.0 })).err().ok_or("accepted")?.to_string();
        assert!(refused.contains("draw the lot as one closed polyline"), "{refused}");
        assert_eq!(undo_len(&s)?, n);
        s.undo()?;
        assert_eq!(setbacks_of(&s, site)?, want, "back with the lot");
        let r = s.execute("autodim", &json!({ "view": site.0, "off": true }))?;
        assert_eq!(r["message"], "Setback dimensions off");
        assert!(dims_of(&s, site)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_setback_moves_along_its_wall_clear_of_a_drawn_text() -> R {
        let (mut s, _, site, _) = lotted(&[[-4200.0, -9000.0], [13800.0, -9000.0], [13800.0, 23000.0], [-4200.0, 23000.0]])?;
        s.execute("autodim", &json!({ "view": site.0 }))?;
        s.execute("text", &json!({ "at": [4500, -4700], "text": "DRIVE", "height": 400 }))?;
        let got = setbacks_of(&s, site)?;
        let (_, wall, foot) = got.iter().find(|g| g.0 == 9000).ok_or("no south setback")?;
        assert_eq!((wall[1], foot[1], wall[0]), (0, -9000, foot[0]), "square to the side");
        assert!((0..4500).contains(&wall[0]) || (5000..=9600).contains(&wall[0]), "off the text, along the wall: {got:?}");
        assert_eq!(clashes(&s, site)?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn a_narrow_side_yards_dimension_stays_inside_the_lot() -> R {
        // 200 to the west, shorter than two arrowheads at 1:50, and 600 to the east, too narrow for its number.
        let (mut s, _, site, _) = lotted(&[[-200.0, -6000.0], [10200.0, -6000.0], [10200.0, 13200.0], [-200.0, 13200.0]])?;
        s.execute("autodim", &json!({ "view": site.0 }))?;
        let lengths: Vec<i64> = setbacks_of(&s, site)?.iter().map(|g| g.0).collect();
        assert_eq!(lengths, [200, 600, 6000, 6000]);
        assert!(drawn_inside(&s, site, &Bounds2::new(Vec2::new(-200.0, -6000.0), Vec2::new(10200.0, 13200.0)))?);
        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?, "nor after a round trip");
        Ok(())
    }

    #[test]
    fn a_slanting_side_of_the_lot_is_dimensioned_square_to_it() -> R {
        // The east side's line is 2x + y = 37000; the corner (9600, 7200) is (37000 − 26400) / √5 off it.
        let (mut s, _, site, _) = lotted(&[[-3000.0, -3000.0], [20000.0, -3000.0], [12000.0, 13000.0], [-3000.0, 13000.0]])?;
        s.execute("autodim", &json!({ "view": site.0 }))?;
        let got = setbacks_of(&s, site)?;
        // The foot is 10600 / 5 twice across and once up from the corner.
        assert!(got.contains(&(4740, [9600, 7200], [13840, 9320])), "{got:?}");
        let square = dims_of(&s, site)?.iter().any(|d| matches!(d.kind, DimKind::Linear { rotation } if (rotation - 0.5f64.atan()).abs() < 1e-9));
        assert!(square, "along 1 up to 2 across");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?);
        Ok(())
    }
}
