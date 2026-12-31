//! HEIGHTMARK (LAMB T804): the height of a point on a drawn line, or the line's slope, marked in a
//! section or elevation.
//!
//! A mark is a [`HeightMarkRecord`]: a segment of a drawn line, how far along it, and what to show.
//! What it reads is never stored. [`symbols`] measures the line each time [`crate::annotations`]
//! writes the view's annotation block, so a mark follows its line and plots wherever the view does,
//! the same size on paper at any scale.
//!
//! - Height: the point's absolute z through the view's own transform, written as a level label writes
//!   one (`+5200`), beside an open triangle whose tip touches the point.
//! - Slope: a right triangle whose hypotenuse runs along the line: `12` on its level leg, the rise in
//!   12 to the nearest quarter on the upright one, and the angle in degrees beside it (`18.4°`).
//!   Neither a level or upright segment nor an arc has one.
//!
//! Both go on the side of the line away from the centre of the view's drawn geometry, upward for a tie. When
//! something is in the way there and the other side is clear, or meets fewer things, the symbol is mirrored to that
//! side at the same point of the line (LAMB T837). The segment the mark is on is never in its way.
//!
//! - `heightmark {viewId?, at, kind?: "height"|"slope", remove?}` (`hmark`): `at` is view-local and
//!   within 1 mm of a visible line of a placed section or elevation; within 1 mm of the line's end it
//!   is that end. Annotation, datum and break lines, detail tags and detail references are not taken.
//!   `remove: true` takes away the mark drawn nearest `at`. One undo step. Returns `{id, message}`.
//! - Interactive: `Pick a point on a line or [Slope/Remove]:`, within the pick box, until Enter. The
//!   prompts run outside undo; each mark is one `heightmark.apply`, which holds the undo step.
//!
//! A mark stays on its segment when an edit renumbers the line's ([`crate::segmentkeep`], LAMB T875). One whose
//! line or segment is gone is dropped in the command that removed it ([`drop_lost`] for the line), so one
//! Undo brings back both. A mark shows nothing, and stays, while its line's layer is off or
//! its line cannot show it.

use cadcraft_doc::{Handle, Space};
use cadcraft_engine::cmd::curves::pick_aperture;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::Vec3;
use lamb_core::derivation::projection::vertical_local_to_uz;
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc, point_at_param, resolved_segments, tangent_at_param};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{Id, LineRole};
use serde_json::{Value, json};

use crate::annotations::{CLEAR_MM, Item, LEVEL_TEXT_MM, Standing, k, shape_of, signed_mm};
use crate::clearance::{Shape, Taken};
use crate::commands::{bad, edited_view, id_value, other, point_param};
use crate::project::DrawingProject;
use crate::schema::{EXT_KEY, HeightMarkKind, HeightMarkRecord, read_document, read_entity_data, view_block_name, write_document};

const CMD: &str = "heightmark";
const APPLY: &str = "heightmark.apply";
/// How near a line a typed point must be, in mm.
const TYPED_REACH_MM: f64 = 1.0;

/// Lengths at 1:50, like [`crate::annotations`]'s: the height triangle's height and half width, the
/// gap to its text, and the slope triangle's longer leg.
const TIP_MM: f64 = 200.0;
const TIP_HALF_MM: f64 = 120.0;
const GAP_MM: f64 = 80.0;
const SLOPE_LEG_MM: f64 = 900.0;
/// A character's width over its height, for clearing the text beside a symbol.
pub(crate) const CHAR_WIDTH: f64 = 0.9;

/// How near a drawn chord is to the segment it is part of.
const OWN_LINE_MM: f64 = 5.0;

const NO_LINE: &str = "No line there";
const NO_MARK: &str = "This view shows no height or slope mark to remove";
const NEEDS_VIEW: &str = "HEIGHTMARK needs a placed section or elevation: open one from the Views palette or with EDITVIEW.";

/// The segments of `view`'s lines (or of just `entity`) that a mark, or a ceiling plan
/// ([`crate::ceilingplan`]), can be on: drawn and visible, and
/// not annotation, a datum, a break line, a detail tag or a detail reference.
pub(crate) fn segments_of(dp: &DrawingProject, view: Id, entity: Option<Id>) -> Vec<(Id, ResolvedSegment)> {
    let d = dp.drawing();
    let mut out = Vec::new();
    for e in dp.entities(view).filter(|e| entity.is_none_or(|id| id == e.id)) {
        let Some(poly) = e.polyline.as_deref() else { continue };
        let Some(drawn) = d.entity(Handle(e.id.0)) else { continue };
        let shown = drawn.common.visible && d.layer(&drawn.common.layer).is_none_or(|l| l.visible());
        let tagged = read_entity_data(&drawn.common).is_ok_and(|x| x.detail_tag.is_some() || x.detail_ref.is_some());
        if shown && !tagged && !matches!(dp.role_of(&e), LineRole::Annotation | LineRole::Datum | LineRole::ViewClip) {
            out.extend(resolved_segments(poly).into_iter().map(|seg| (e.id, seg)));
        }
    }
    out
}

/// A segment's slope as `(rise in 12, degrees)`, or why it has none.
fn slope_of(view: &ViewRef<'_>, seg: &ResolvedSegment) -> std::result::Result<(f64, f64), &'static str> {
    if is_arc(seg.bulge) {
        return Err("That is an arc: its slope changes along it");
    }
    let (a, b) = (vertical_local_to_uz(view, seg.from), vertical_local_to_uz(view, seg.to));
    let (run, rise) = ((b.u - a.u).abs(), (b.z - a.z).abs());
    let deg = rise.atan2(run).to_degrees();
    if deg < TOLERANCE.angle_deg {
        Err("That line is level: it has no slope to mark")
    } else if deg > 90.0 - TOLERANCE.angle_deg {
        Err("That line is upright: it has no slope to mark")
    } else {
        Ok((12.0 * rise / run, deg))
    }
}

fn v(x: f64, y: f64) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

/// The unit normal of `seg` at `t` on the side away from `centre`, upward when `centre` is on the line.
fn outward(seg: &ResolvedSegment, t: f64, p: Point2, centre: Point2) -> Point2 {
    let along = tangent_at_param(seg, t);
    let n = Point2 { x: -along.y, y: along.x };
    let away = (p.x - centre.x) * n.x + (p.y - centre.y) * n.y;
    let keep = if away.abs() > TOLERANCE.coincidence_mm { away > 0.0 } else { n.y >= 0.0 };
    if keep { n } else { Point2 { x: -n.x, y: -n.y } }
}

/// `1.0`, or `-1.0` when `x` is clearly negative.
fn sign(x: f64) -> f64 {
    if x < -1e-6 { -1.0 } else { 1.0 }
}

/// The open triangle standing on `p` toward `n`, and `text` beside it.
fn height_symbol(p: Point2, n: Point2, text: String, f: f64) -> Vec<Item> {
    let (up, out, h) = (sign(n.y), sign(n.x), LEVEL_TEXT_MM * f);
    let base = p.y + up * TIP_MM * f;
    let (tip, l, r) = (v(p.x, p.y), v(p.x - TIP_HALF_MM * f, base), v(p.x + TIP_HALF_MM * f, base));
    let clear = (TIP_HALF_MM + GAP_MM) * f;
    // Level with the triangle's base, which keeps the text clear of a level line.
    let label = if out > 0.0 {
        Item::Label(v(p.x + clear, base), text, h)
    } else {
        let half = 0.5 * CHAR_WIDTH * h * text.chars().count() as f64;
        Item::Text(v(p.x - clear - half, base), text, h)
    };
    vec![Item::Line(tip, l), Item::Line(l, r), Item::Line(r, tip), label]
}

/// The slope triangle on the `n` side of `seg` at `p`: hypotenuse along the line, right angle away
/// from it, the longer leg [`SLOPE_LEG_MM`].
fn slope_symbol(seg: &ResolvedSegment, p: Point2, n: Point2, (rise, deg): (f64, f64), f: f64) -> Vec<Item> {
    let h = LEVEL_TEXT_MM * f;
    let (dx, dy) = (seg.to.x - seg.from.x, seg.to.y - seg.from.y);
    let size = 0.5 * SLOPE_LEG_MM * f / dx.abs().max(dy.abs());
    let half = if dx < 0.0 { (-dx * size, -dy * size) } else { (dx * size, dy * size) };
    let mid = (p.x + n.x * 0.8 * h, p.y + n.y * 0.8 * h);
    let (a, b) = (v(mid.0 - half.0, mid.1 - half.1), v(mid.0 + half.0, mid.1 + half.1));
    let up = sign(n.y);
    // `c` is level with the end further to the `up` side, over the other end.
    let (far, near) = if (b.y - a.y) * up > 0.0 { (b, a) } else { (a, b) };
    let c = v(near.x, far.y);
    let out = sign(near.x - far.x);
    let (rise, deg) = (format!("{}", (rise * 4.0).round() / 4.0), format!("{deg:.1}°"));
    let width = |t: &str| CHAR_WIDTH * h * t.chars().count() as f64;
    let y = (near.y + c.y) / 2.0;
    let (rise_x, deg_x) = (0.35 * h + width(&rise) / 2.0, 0.95 * h + width(&rise) + width(&deg) / 2.0);
    vec![
        Item::Line(near, far),
        Item::Line(far, c),
        Item::Line(c, near),
        Item::Text(v((far.x + c.x) / 2.0, c.y + up * 0.8 * h), "12".to_owned(), h),
        Item::Text(v(c.x + out * rise_x, y), rise, h),
        Item::Text(v(c.x + out * deg_x, y), deg, h),
    ]
}

/// The lines of `drawn` that run along `seg`: an arc's are its chords.
fn own_line(drawn: &Shape, seg: &ResolvedSegment) -> Taken {
    let on = |x: f64, y: f64| closest_point_on_segment(seg, Point2 { x, y }).distance <= OWN_LINE_MM;
    let along = drawn.lines.iter().filter(|(a, b)| on(a.x, a.y) && on(b.x, b.y) && on((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
    let mut out = Taken::default();
    out.add(&Shape { boxes: Vec::new(), lines: along.copied().collect() });
    out
}

/// Each mark placed vertical view `id` shows at 1:`scale`, in the order they were made, each placed clear of
/// what is `standing` and added to it.
fn symbols(dp: &DrawingProject, id: Id, scale: f64, standing: &mut Standing<'_>) -> Vec<(Id, Vec<Item>)> {
    let marks = &dp.document().height_marks;
    if !marks.iter().any(|m| m.view_id == id) {
        return Vec::new();
    }
    let Some(view) = dp.view(id) else { return Vec::new() };
    let c = dp.drawing().extents(&Space::Block(view_block_name(id))).center();
    let (centre, f) = (Point2 { x: c.x, y: c.y }, k(scale));
    let mut out = Vec::new();
    for m in marks.iter().filter(|m| m.view_id == id) {
        let Some((_, seg)) = segments_of(dp, id, Some(m.entity_id)).into_iter().find(|(_, s)| s.index == m.segment_index) else { continue };
        let p = point_at_param(&seg, m.t);
        let n = outward(&seg, m.t, p, centre);
        let symbol = |n: Point2| match m.kind {
            HeightMarkKind::Height => Some(height_symbol(p, n, signed_mm(vertical_local_to_uz(&view, p).z), f)),
            HeightMarkKind::Slope => slope_of(&view, &seg).ok().map(|slope| slope_symbol(&seg, p, n, slope, f)),
        };
        let (Some(out_side), Some(other_side)) = (symbol(n), symbol(Point2 { x: -n.x, y: -n.y })) else { continue };
        let met = |items: &[Item], standing: &mut Standing<'_>| {
            let shape = shape_of(&standing.font, items);
            let (drawn, taken) = standing.gathered();
            taken.met(&shape, CLEAR_MM * f, usize::MAX) - own_line(drawn, &seg).met(&shape, CLEAR_MM * f, usize::MAX)
        };
        let blocked = met(&out_side, standing);
        let items = if blocked > 0 && met(&other_side, standing) < blocked { other_side } else { out_side };
        standing.add(items.clone());
        out.push((m.id, items));
    }
    out
}

/// Puts the marks of placed vertical view `id` among its annotation items.
pub(crate) fn place(dp: &DrawingProject, id: Id, scale: f64, standing: &mut Standing<'_>) {
    symbols(dp, id, scale, standing);
}

/// The marks of placed vertical view `id` as they are drawn.
fn drawn_symbols(dp: &DrawingProject, id: Id, scale: f64) -> std::result::Result<Vec<(Id, Vec<Item>)>, String> {
    let (_, elevation) = crate::schedule::marks(dp);
    Ok(symbols(dp, id, scale, &mut Standing::new(dp, id, scale, &elevation)?))
}

/// How far `p` is from a drawn symbol: its lines, and its text's line of writing.
fn distance_to(items: &[Item], p: Point2) -> f64 {
    let to = |a: (f64, f64), b: (f64, f64)| {
        let seg = ResolvedSegment { index: 0, from: Point2 { x: a.0, y: a.1 }, to: Point2 { x: b.0, y: b.1 }, bulge: 0.0 };
        closest_point_on_segment(&seg, p).distance
    };
    items
        .iter()
        .map(|i| match i {
            Item::Line(a, b) => to((a.x, a.y), (b.x, b.y)),
            Item::Label(at, t, h) => to((at.x, at.y), (at.x + CHAR_WIDTH * h * t.chars().count() as f64, at.y)),
            Item::Text(at, t, h) => {
                let half = 0.5 * CHAR_WIDTH * h * t.chars().count() as f64;
                to((at.x - half, at.y), (at.x + half, at.y))
            }
            _ => f64::INFINITY,
        })
        .fold(f64::INFINITY, f64::min)
}

/// `Ok` when marks can be put in `id`, else why not.
fn check_view(dp: &DrawingProject, id: Id) -> std::result::Result<(), String> {
    let view = dp.view(id).ok_or("No such view")?;
    if view.kind != ViewKind::Vertical {
        return Err("Height and slope marks go in a section or elevation".into());
    }
    if view.placement.is_none() {
        return Err("This view is not placed, so its heights are not known: place it first (PLACEVIEW)".into());
    }
    Ok(())
}

/// The new mark's record for a pick at `at` within `reach` (its id not yet given), and what it says.
fn resolve(
    dp: &DrawingProject,
    view_id: Id,
    at: Point2,
    reach: f64,
    kind: HeightMarkKind,
) -> std::result::Result<(HeightMarkRecord, String), String> {
    let view = dp.view(view_id).ok_or("No such view")?;
    let (entity_id, seg, hit) = segments_of(dp, view_id, None)
        .into_iter()
        .map(|(id, seg)| {
            let c = closest_point_on_segment(&seg, at);
            (id, seg, c)
        })
        .filter(|(_, _, c)| c.distance <= reach)
        .min_by(|a, b| a.2.distance.total_cmp(&b.2.distance))
        .ok_or(NO_LINE)?;
    let off = |q: Point2| (q.x - at.x).hypot(q.y - at.y);
    let (from, to) = (off(seg.from), off(seg.to));
    let t = if from.min(to) > reach {
        hit.t
    } else if from <= to {
        0.0
    } else {
        1.0
    };
    let p = point_at_param(&seg, t);
    let same = |m: &HeightMarkRecord| {
        m.view_id == view_id && m.entity_id == entity_id && m.segment_index == seg.index && m.kind == kind && {
            let q = point_at_param(&seg, m.t);
            (q.x - p.x).hypot(q.y - p.y) <= TOLERANCE.coincidence_mm
        }
    };
    if dp.document().height_marks.iter().any(same) {
        return Err("That point already has this mark".into());
    }
    let message = match kind {
        HeightMarkKind::Height => format!("Height {} marked", signed_mm(vertical_local_to_uz(&view, p).z)),
        HeightMarkKind::Slope => {
            let (rise, deg) = slope_of(&view, &seg)?;
            format!("Slope {} in 12 ({deg:.1}°) marked", (rise * 4.0).round() / 4.0)
        }
    };
    Ok((HeightMarkRecord { id: Id(0), view_id, entity_id, segment_index: seg.index, t, kind }, message))
}

/// HEIGHTMARK's JSON form: `heightmark.apply`, one undo step.
pub(crate) fn heightmark(s: &mut Session, p: &Value) -> Result<Value> {
    s.execute(APPLY, p)
}

/// Adds or removes one mark. See the module doc; `reach` (mm, default 1) is how near a line `at` must be.
pub(crate) fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    let view = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other(NEEDS_VIEW))?,
        Some(x) => id_value(x).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?,
    };
    let at = point_param(CMD, p, "at")?;
    let kind = match p.get("kind").filter(|x| !x.is_null()).map(Value::as_str) {
        None | Some(Some("height")) => HeightMarkKind::Height,
        Some(Some("slope")) => HeightMarkKind::Slope,
        Some(_) => return Err(bad(CMD, "`kind` must be height|slope")),
    };
    let remove = match p.get("remove") {
        None | Some(Value::Null) => false,
        Some(x) => x.as_bool().ok_or_else(|| bad(CMD, "`remove` must be true or false"))?,
    };
    let reach = p.get("reach").and_then(Value::as_f64).filter(|r| r.is_finite() && *r > 0.0).unwrap_or(TYPED_REACH_MM);
    let dp = DrawingProject::new(s.doc()?).map_err(other)?;
    check_view(&dp, view).map_err(other)?;
    let mut doc = dp.document().clone();
    let (id, message) = if remove {
        let d = dp.drawing();
        let id = drawn_symbols(&dp, view, crate::sheets::view_scale(d, &doc, view))
            .map_err(other)?
            .into_iter()
            .map(|(id, i)| (id, distance_to(&i, at)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or_else(|| other(NO_MARK))?
            .0;
        let slope = doc.height_marks.iter().any(|m| m.id == id && m.kind == HeightMarkKind::Slope);
        doc.height_marks.retain(|m| m.id != id);
        (id, format!("{} mark removed", if slope { "Slope" } else { "Height" }))
    } else {
        let (mut record, message) = resolve(&dp, view, at, reach, kind).map_err(other)?;
        record.id = Id(s.doc_mut()?.new_handle().0);
        let id = record.id;
        doc.height_marks.push(record);
        (id, message)
    };
    write_document(s.doc_mut()?, &doc).map_err(other)?;
    s.echo(message.clone());
    Ok(json!({ "id": id.0, "message": message }))
}

/// Drops the marks whose line, or whose segment of it, is no longer in the drawing: the first thing
/// [`crate::annotations::annotation_observer`] does, so it lands in the undo step of the command
/// that removed the line. A hidden view keeps its block, and so its marks.
pub(crate) fn drop_lost(s: &mut Session) {
    let kept = s.doc().ok().and_then(|d| {
        // Few drawings have marks, and reading the document takes the whole slot.
        d.ext.get(EXT_KEY)?.get("heightMarks")?;
        let mut doc = read_document(d).ok()?;
        let before = doc.height_marks.len();
        doc.height_marks.retain(|m| {
            let line = d.block(&view_block_name(m.view_id)).and_then(|b| b.entities.iter().find(|e| e.handle.0 == m.entity_id.0));
            line.and_then(|e| crate::convert::to_polyline(e).ok()).is_some_and(|c| m.segment_index < c.polyline.segments.len())
        });
        (doc.height_marks.len() < before).then_some(doc)
    });
    let Some(doc) = kept else { return };
    let written = s.doc_mut().map_err(|e| e.to_string()).and_then(|d| write_document(d, &doc).map_err(|e| e.to_string()));
    if let Err(e) = written {
        s.echo(format!("LAMB height marks: {e}"));
    }
}

/// What the next pick does.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Height,
    Slope,
    Remove,
}

struct HeightMarkM {
    mode: Mode,
}

impl Interactive for HeightMarkM {
    fn name(&self) -> &'static str {
        CMD
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let (message, options): (&str, &[&'static str]) = match self.mode {
            Mode::Height => ("Pick a point on a line", &["Slope", "Remove"]),
            Mode::Slope => ("Pick a sloping line", &["Height", "Remove"]),
            Mode::Remove => ("Pick a mark to remove", &["Height", "Slope"]),
        };
        // The pick box finds the line and its ends, so no object snap.
        Prompt { picks_one: true, ..Prompt::new(message, Accept { point: true, number: false, text: true, select: false, enter: true }).kw(options) }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo("HEIGHTMARK: marks the height of a point on a line, or the line's slope; the mark follows the line and plots with the view.");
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
        match i {
            Input::Enter | Input::Cancel => return Ok(Step::Done),
            Input::Text(t) | Input::Keyword(t) => match t.trim().to_ascii_lowercase().as_str() {
                "h" | "height" => self.mode = Mode::Height,
                "s" | "slope" => self.mode = Mode::Slope,
                "r" | "remove" => self.mode = Mode::Remove,
                _ => s.echo("Pick a point, or type Height, Slope or Remove"),
            },
            Input::Point(p) => {
                let Some(view) = edited_view(s) else {
                    s.echo(NEEDS_VIEW);
                    return Ok(Step::Done);
                };
                let params = json!({
                    "viewId": view.0,
                    "at": { "x": p.x, "y": p.y },
                    "kind": if self.mode == Mode::Slope { "slope" } else { "height" },
                    "remove": self.mode == Mode::Remove,
                    "reach": pick_aperture(s).max(TYPED_REACH_MM),
                });
                if let Err(e) = s.execute(APPLY, &params) {
                    s.echo(e.to_string());
                }
            }
            _ => {}
        }
        Ok(Step::Continue)
    }
}

pub(crate) fn heightmark_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(HeightMarkM { mode: Mode::Height }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::annotation_block_name;
    use cadcraft_doc::{Block, EntityKind};
    use cadcraft_geom::Vec2;
    use std::sync::Arc;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    /// A placed plan and section `A-A`, whose local y = 0 is z = `floor`, edited, with a gable: walls
    /// from (0, 0) and (6000, 0) up to eaves at 3000, and a 4:12 ridge at (3000, 4000). Observers
    /// installed. Returns (session, plan, section, the gable's id).
    fn gable(floor: f64) -> T<(Session, Id, Id, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let cut = json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 6000, "y": 0} });
        let sec = Id(s.execute("newsectionline", &cut)?["viewId"].as_u64().ok_or("no id")?);
        if floor != 0.0 {
            s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
            let line = json!({ "start": {"x": 0, "y": 0}, "segments": [{ "to": {"x": 6000, "y": 0} }] });
            let t = json!({ "originX": 0, "originY": floor, "rotation": 0 });
            s.execute("placeview", &json!({ "viewId": sec.0, "kind": "vertical", "cutLine": line, "hostViewId": plan.0, "transform": t }))?;
        }
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let id = draw(&mut s, sec, &[[0.0, 0.0], [0.0, 3000.0], [3000.0, 4000.0], [6000.0, 3000.0], [6000.0, 0.0]])?;
        Ok((s, plan, sec, id))
    }

    fn draw(s: &mut Session, view: Id, points: &[[f64; 2]]) -> T<Id> {
        s.execute("pline", &json!({ "vertices": points, "closed": false }))?;
        let d = s.doc()?;
        Ok(Id(d.block(&view_block_name(view)).and_then(|b| b.entities.last()).ok_or("nothing drawn")?.handle.0))
    }

    fn mark(s: &mut Session, x: f64, y: f64, kind: &str) -> Result<Value> {
        s.execute(CMD, &json!({ "at": {"x": x, "y": y}, "kind": kind }))
    }

    fn refused(r: Result<Value>, why: &str) -> R {
        let e = r.err().ok_or("no refusal")?.to_string();
        assert!(e.contains(why), "{e}");
        Ok(())
    }

    fn block(s: &Session, view: Id) -> T<Arc<Block>> {
        Ok(s.doc()?.blocks.get(&annotation_block_name(view)).cloned().ok_or("no annotation block")?)
    }

    /// The marks' items, in the view's annotation block after everything else.
    fn shown(s: &Session, view: Id) -> T<Vec<Item>> {
        let d = s.doc()?;
        let dp = DrawingProject::new(d)?;
        let want = drawn_symbols(&dp, view, crate::sheets::view_scale(d, dp.document(), view))?.into_iter().flat_map(|(_, i)| i).collect();
        assert!(crate::annotations::settled(d)?, "the block holds the marks");
        Ok(want)
    }

    fn texts(items: &[Item]) -> Vec<String> {
        items.iter().filter_map(|i| if let Item::Text(_, t, _) | Item::Label(_, t, _) = i { Some(t.clone()) } else { None }).collect()
    }

    /// Every text drawn in the view's annotation block.
    fn drawn(s: &Session, view: Id) -> T<Vec<String>> {
        Ok(block(s, view)?.entities.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.to_string()) } else { None }).collect())
    }

    fn records(s: &Session) -> T<Vec<HeightMarkRecord>> {
        Ok(read_document(s.doc()?)?.height_marks)
    }

    #[test]
    fn a_ridge_height_reads_absolute_z_and_follows_the_ridge() -> R {
        let (mut s, _plan, sec, gable) = gable(500.0)?;
        let bare = block(&s, sec)?;
        let n = s.state()?.undo.len();
        mark(&mut s, 3000.0, 4000.0, "height")?;
        assert_eq!(s.state()?.undo.len(), n + 1, "one undo step");
        let r = records(&s)?;
        assert_eq!((r.len(), r[0].view_id, r[0].entity_id, r[0].segment_index, r[0].t), (1, sec, gable, 1, 1.0));
        let it = shown(&s, sec)?;
        assert_eq!(texts(&it), ["+4500"]);
        assert!(drawn(&s, sec)?.contains(&"+4500".to_owned()));
        assert_eq!(block(&s, sec)?.entities.len(), bare.entities.len() + 4, "three strokes and the height, nothing else changed");
        // The tip is on the ridge and the base above it, away from the building.
        let Item::Line(tip, base) = &it[0] else { return Err("no triangle".into()) };
        assert!((tip.x - 3000.0).abs() < 1e-6 && (tip.y - 4000.0).abs() < 1e-6 && base.y > tip.y, "{it:?}");

        s.execute("stretch", &json!({ "window": [[2900, 3900], [3100, 4100]], "delta": [0, 250] }))?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4750"]);
        s.undo()?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4500"]);

        refused(mark(&mut s, 3000.0, 4000.0, "height"), "already has this mark")?;
        // Below the middle of the drawing the mark hangs under the line.
        let floor = draw(&mut s, sec, &[[1000.0, 0.0], [5000.0, 0.0]])?;
        mark(&mut s, 2000.0, 0.4, "height")?;
        let m = records(&s)?.pop().ok_or("no mark")?;
        assert!(m.entity_id == floor && (m.t - 0.25).abs() < 1e-9, "{m:?}");
        let it = shown(&s, sec)?;
        let Item::Line(tip, base) = &it[4] else { return Err("no triangle".into()) };
        assert!(base.y < tip.y, "{it:?}");
        assert_eq!(texts(&it), ["+4500", "+500"]);

        // Taken away, the block is what it was before any mark.
        s.execute("erase", &json!({ "handles": [Handle(floor.0).hex()] }))?;
        s.execute(CMD, &json!({ "at": {"x": 3000, "y": 4300}, "remove": true }))?;
        assert!(records(&s)?.is_empty());
        let plain = |b: &Block| b.entities.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
        assert_eq!(plain(&*block(&s, sec)?), plain(&bare));
        refused(s.execute(CMD, &json!({ "at": {"x": 0, "y": 0}, "remove": true })), "no height or slope mark")?;
        Ok(())
    }

    #[test]
    fn a_4_in_12_line_reads_the_same_drawn_either_way_and_flipped() -> R {
        let (mut s, _plan, sec, _) = gable(0.0)?;
        // The gable's two slopes run up and down; a third line is drawn right to left.
        draw(&mut s, sec, &[[9000.0, 5000.0], [7500.0, 4500.0]])?;
        for (x, y) in [(1500.0, 3500.0), (4500.0, 3500.0), (8250.0, 4750.0)] {
            mark(&mut s, x, y, "slope")?;
        }
        let one = ["12", "4", "18.4°"];
        let all = [one, one, one].concat();
        let it = shown(&s, sec)?;
        assert_eq!(texts(&it), all);
        for (m, (x, y)) in it.chunks(6).zip([(1500.0, 3500.0), (4500.0, 3500.0)]) {
            let [Item::Line(near, far), Item::Line(_, c), ..] = m else { return Err(format!("{m:?}").into()) };
            assert!((((far.y - near.y) / (far.x - near.x)).abs() - 1.0 / 3.0).abs() < 1e-9, "along the line");
            assert!((c.y - far.y).abs() < 1e-9 && (c.x - near.x).abs() < 1e-9, "a level leg and an upright one");
            assert!((far.x - c.x).abs() > (near.y - c.y).abs(), "the long side is level");
            assert!((near.x + far.x) / 2.0 != x && (near.y + far.y) / 2.0 > y, "outside the roof");
        }
        s.execute("viewprops", &json!({ "mode": "flip", "viewId": sec.0, "flipped": true }))?;
        assert_eq!(texts(&shown(&s, sec)?), all);

        // The rise is to the nearest quarter.
        draw(&mut s, sec, &[[10000.0, 0.0], [11200.0, 430.0]])?;
        mark(&mut s, 10000.0, 0.0, "slope")?;
        assert_eq!(texts(&shown(&s, sec)?)[9..], ["12", "4.25", "19.7°"]);
        Ok(())
    }

    #[test]
    fn it_refuses_what_it_cannot_mark() -> R {
        let (mut s, plan, sec, _) = gable(0.0)?;
        let n = s.state()?.undo.len();
        refused(mark(&mut s, 3000.0, 2000.0, "height"), NO_LINE)?;
        refused(mark(&mut s, 3000.0, 4001.5, "height"), NO_LINE)?;
        refused(mark(&mut s, 0.0, 1500.0, "slope"), "upright")?;
        let at = json!({"x": 0, "y": 0});
        refused(s.execute(CMD, &json!({ "viewId": plan.0, "at": at })), "section or elevation")?;
        refused(s.execute(CMD, &json!({ "viewId": 999_999, "at": at })), "No such view")?;
        refused(s.execute(CMD, &json!({ "at": at, "kind": "depth" })), "height|slope")?;
        assert_eq!(s.state()?.undo.len(), n, "refusals leave no undo step");

        draw(&mut s, sec, &[[0.0, 6000.0], [2000.0, 6000.0]])?;
        refused(mark(&mut s, 1000.0, 6000.0, "slope"), "level")?;
        s.execute("pline", &json!({ "vertices": [{ "p": [8000, 0], "bulge": 0.5 }, { "p": [9000, 1000], "bulge": 0.0 }] }))?;
        refused(mark(&mut s, 8000.0, 0.0, "slope"), "arc")?;
        mark(&mut s, 8000.0, 0.0, "height")?;

        // A datum is not a drawn line.
        let datum = draw(&mut s, sec, &[[0.0, 7000.0], [2000.0, 7500.0]])?;
        s.execute("setrole", &json!({ "handles": [Handle(datum.0).hex()], "role": "datum" }))?;
        refused(mark(&mut s, 0.0, 7000.0, "height"), NO_LINE)?;

        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        refused(s.execute(CMD, &json!({ "viewId": detail.0, "at": at })), "section or elevation")?;
        s.execute("unplaceview", &json!({ "viewId": sec.0 }))?;
        refused(s.execute(CMD, &json!({ "viewId": sec.0, "at": at })), "not placed")?;
        assert_eq!(records(&s)?.len(), 1, "unplacing keeps the mark's record");
        Ok(())
    }

    #[test]
    fn erasing_the_line_drops_its_marks_and_one_undo_brings_both_back() -> R {
        let (mut s, _plan, sec, gable) = gable(0.0)?;
        mark(&mut s, 3000.0, 4000.0, "height")?;
        mark(&mut s, 4500.0, 3500.0, "slope")?;
        let before = records(&s)?;
        s.execute("erase", &json!({ "handles": [Handle(gable.0).hex()] }))?;
        assert!(records(&s)?.is_empty());
        assert!(shown(&s, sec)?.is_empty());
        s.undo()?;
        assert_eq!(records(&s)?, before);
        assert_eq!(texts(&shown(&s, sec)?), ["+4000", "12", "4", "18.4°"]);
        Ok(())
    }

    /// Mark `i`'s segment and whether it is at `t` of it.
    fn on(s: &Session, i: usize, segment: usize, t: f64) -> R {
        let all = records(s)?;
        let m = all.get(i).ok_or("no such mark")?;
        assert!(m.segment_index == segment && (m.t - t).abs() < 1e-9, "segment {segment} at {t}: {m:?}");
        Ok(())
    }

    #[test]
    fn marks_keep_their_segments_when_vertices_come_and_go() -> R {
        let (mut s, _plan, sec, gable) = gable(0.0)?;
        mark(&mut s, 3000.0, 4000.0, "height")?;
        mark(&mut s, 4500.0, 3500.0, "slope")?;
        let before = records(&s)?;
        let read = ["+4000", "12", "4", "18.4°"];
        on(&s, 0, 1, 1.0)?;
        on(&s, 1, 2, 0.5)?;
        let h = Handle(gable.0).hex();
        let vertex = |s: &mut Session, p: Value| s.execute("pedit", &p);

        // A vertex in the wall before both.
        let n = s.state()?.undo.len();
        vertex(&mut s, json!({ "handle": h, "option": "vertex", "action": "insert", "index": 0, "to": [-100, 1500] }))?;
        assert_eq!(s.state()?.undo.len(), n + 1, "one undo step");
        on(&s, 0, 2, 1.0)?;
        on(&s, 1, 3, 0.5)?;
        assert_eq!(texts(&shown(&s, sec)?), read);
        s.undo()?;
        assert_eq!(records(&s)?, before);

        // One in the slope itself, 600 along of its 3000: the mark is 900 into the other 2400.
        vertex(&mut s, json!({ "handle": h, "option": "vertex", "action": "insert", "index": 2, "to": [3600, 3800] }))?;
        on(&s, 0, 1, 1.0)?;
        on(&s, 1, 3, 0.375)?;
        s.undo()?;

        // The line drawn the other way has its segments in reverse.
        vertex(&mut s, json!({ "handle": h, "option": "reverse" }))?;
        on(&s, 0, 2, 0.0)?;
        on(&s, 1, 1, 0.5)?;
        assert_eq!(texts(&shown(&s, sec)?), read);
        s.undo()?;

        // The marked slope and the wall after it become one line: its mark goes, and says so.
        vertex(&mut s, json!({ "handle": h, "option": "vertex", "action": "straighten", "index": 2, "index2": 4 }))?;
        assert_eq!(records(&s)?, before[..1]);
        assert!(s.log.iter().any(|l| l.contains("Slope mark removed")), "{:?}", s.log);
        assert_eq!(texts(&shown(&s, sec)?), ["+4000"]);
        s.undo()?;
        assert_eq!(records(&s)?, before);
        Ok(())
    }

    #[test]
    fn a_height_mark_on_a_corner_stays_when_the_segment_it_named_bends_away() -> R {
        let (mut s, _plan, sec, gable) = gable(0.0)?;
        mark(&mut s, 3000.0, 4000.0, "height")?;
        // Off the first slope, so neither half of it lies on it, but the ridge is still drawn.
        s.execute("pedit", &json!({ "handle": Handle(gable.0).hex(), "option": "vertex", "action": "insert", "index": 1, "to": [1500, 3800] }))?;
        on(&s, 0, 2, 1.0)?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4000"]);
        Ok(())
    }

    #[test]
    fn a_mark_past_a_fillet_follows_it_restored_and_applied() -> R {
        let (mut s, _plan, sec, _) = gable(0.0)?;
        let q = std::f64::consts::FRAC_PI_8.tan();
        let bent = [([10000, 0], 0.0), ([12000, 0], q), ([12100, 100], 0.0), ([12100, 2000], 0.0)].map(|(p, b)| json!({ "p": p, "bulge": b }));
        s.execute("pline", &json!({ "vertices": bent, "closed": false }))?;
        let id = s.doc()?.block(&view_block_name(sec)).and_then(|b| b.entities.last()).ok_or("nothing drawn")?.handle;
        mark(&mut s, 12100.0, 1000.0, "height")?;
        let before = records(&s)?;
        on(&s, 0, 2, 900.0 / 1900.0)?;
        // The corner is at (12100, 0) again, so the upright starts there.
        assert_eq!(s.execute("restorefillets", &json!({ "handles": [id.hex()] }))?["restored"], 1);
        on(&s, 0, 1, 0.5)?;
        assert_eq!(texts(&shown(&s, sec)?), ["+1000"]);
        assert_eq!(s.execute("applycorners", &json!({ "handles": [id.hex()] }))?["applied"], 1);
        on(&s, 0, 2, 900.0 / 1900.0)?;
        assert_eq!(texts(&shown(&s, sec)?), ["+1000"]);
        s.undo()?;
        on(&s, 0, 1, 0.5)?;
        s.undo()?;
        assert_eq!(records(&s)?, before);
        Ok(())
    }

    #[test]
    fn a_round_trip_keeps_the_marks_and_a_copied_view_starts_with_none() -> R {
        let (mut s, _plan, sec, _) = gable(0.0)?;
        mark(&mut s, 3000.0, 4000.0, "height")?;
        mark(&mut s, 1500.0, 3500.0, "slope")?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.height_marks, records(&s)?);
        assert!(crate::annotations::settled(&back)?, "the marks read the same after the round trip");

        let copy = Id(s.execute("duplicateview", &json!({ "viewId": sec.0 }))?["viewId"].as_u64().ok_or("no id")?);
        let r = records(&s)?;
        assert!(r.len() == 2 && r.iter().all(|m| m.view_id != copy), "{r:?}");
        // A hidden view's marks come back with it.
        s.execute("hideview", &json!({ "viewId": sec.0 }))?;
        assert_eq!(records(&s)?.len(), 2);
        s.execute("unhideview", &json!({ "viewId": sec.0 }))?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4000", "12", "4", "18.4°"]);
        Ok(())
    }

    #[test]
    fn the_prompt_repeats_and_each_mark_is_one_undo_step() -> R {
        let (mut s, plan, sec, _) = gable(0.0)?;
        let prompt = |s: &Session| s.current_prompt().map(|p| p.display());
        let n = s.state()?.undo.len();
        s.start(CMD)?;
        assert_eq!(prompt(&s).as_deref(), Some("Pick a point on a line or [Slope/Remove]:"));
        s.input(Input::Point(Vec2::new(3000.0, 1000.0)))?;
        assert!(s.log.iter().any(|l| l.contains(NO_LINE)), "{:?}", s.log);
        s.input(Input::Point(Vec2::new(3000.0, 4000.0)))?;
        s.input(Input::Point(Vec2::new(0.0, 3000.0)))?;
        s.input(Input::Keyword("Slope".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Pick a sloping line or [Height/Remove]:"));
        s.input(Input::Point(Vec2::new(4500.0, 3500.0)))?;
        assert_eq!(s.state()?.undo.len(), n + 3);
        assert_eq!(texts(&shown(&s, sec)?), ["+4000", "+3000", "12", "4", "18.4°"]);
        s.input(Input::Text("r".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Pick a mark to remove or [Height/Slope]:"));
        s.input(Input::Point(Vec2::new(-200.0, 3300.0)))?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4000", "12", "4", "18.4°"]);
        s.input(Input::Enter)?;
        assert!(prompt(&s).is_none());
        assert_eq!(s.state()?.undo.len(), n + 4, "the command itself adds no step");
        s.undo()?;
        s.undo()?;
        assert_eq!(texts(&shown(&s, sec)?), ["+4000", "+3000"]);

        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.start(CMD)?;
        assert!(prompt(&s).is_none(), "a plan is refused at once");
        Ok(())
    }

    /// The one slope mark of `view`: whether it stands above y = `line`, and its texts.
    fn above(s: &Session, view: Id, line: f64) -> T<bool> {
        let it = shown(s, view)?;
        assert_eq!(texts(&it), ["12", "4", "18.4°"]);
        Ok(it.iter().all(|i| !matches!(i, Item::Text(at, ..) if at.y < line)))
    }

    #[test]
    fn a_slope_mark_takes_the_clear_side_of_its_line_and_is_removed_where_it_stands() -> R {
        let (mut s, _plan, sec, _) = gable(0.0)?;
        mark(&mut s, 1500.0, 3500.0, "slope")?;
        assert!(above(&s, sec, 3500.0)?, "outside the roof");
        // An upright line through the figures above the roof, stopping short of it.
        let post = draw(&mut s, sec, &[[800.0, 3400.0], [800.0, 5000.0]])?;
        assert!(!above(&s, sec, 3500.0)?, "inside, where nothing is");
        let it = shown(&s, sec)?;
        let Item::Line(near, far) = &it[0] else { return Err("no triangle".into()) };
        assert!((((far.y - near.y) / (far.x - near.x)).abs() - 1.0 / 3.0).abs() < 1e-9, "along the line: {it:?}");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(crate::annotations::settled(&back)?, "nor does a round trip change it");

        // Blocked on both sides alike, it stays outside.
        let inside = draw(&mut s, sec, &[[2200.0, 2000.0], [2200.0, 3600.0]])?;
        assert!(above(&s, sec, 3500.0)?, "outside on a tie");
        s.execute("erase", &json!({ "handles": [Handle(inside.0).hex()] }))?;
        assert!(!above(&s, sec, 3500.0)?);

        // `remove` goes by where the marks are drawn: a height mark's figure is nearer to the slope's outward place.
        mark(&mut s, 0.0, 3000.0, "height")?;
        let it = shown(&s, sec)?;
        let Some(Item::Text(at, ..)) = it.iter().find(|i| matches!(i, Item::Text(_, t, _) if t == "12")) else { return Err("no 12".into()) };
        s.execute(CMD, &json!({ "at": {"x": at.x, "y": at.y}, "remove": true }))?;
        let left = records(&s)?;
        assert!(left.len() == 1 && left[0].kind == HeightMarkKind::Height, "{left:?}");
        s.execute("erase", &json!({ "handles": [Handle(post.0).hex()] }))?;
        Ok(())
    }

    #[test]
    fn a_mark_is_not_in_the_way_of_its_own_arc() -> R {
        let (mut s, _plan, sec, _) = gable(0.0)?;
        // A bowl above the roof: outward is up, inside the curve, whose sides rise past the figure.
        s.execute("arc", &json!({ "center": [3000, 6000], "radius": 700, "start": 180, "end": 360 }))?;
        mark(&mut s, 3000.0, 5300.0, "height")?;
        let it = shown(&s, sec)?;
        let Item::Line(tip, base) = &it[0] else { return Err("no triangle".into()) };
        assert!(base.y > tip.y, "{it:?}");
        Ok(())
    }
}
