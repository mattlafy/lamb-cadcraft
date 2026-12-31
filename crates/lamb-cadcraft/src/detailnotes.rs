//! DETAILNOTES (LAMB T689): an edge detail's generated layer notes, one per layer of its build-up, a
//! layer met twice noted twice ([`crate::assembly::detail_layers`]), and one per repeat ([`crate::repeats::detail_repeats`])
//! of a material that has none there, each with a leader from the layer to a column of notes.
//! `detailnotes {viewId?, off?}` (`dnote`) adds the detail to, or removes it from,
//! the document's `detail_note_views`; [`crate::annotations`] writes each listed detail's [`notes`]
//! into its annotation block, so they follow the bands after every command and plot wherever the
//! detail does. Off by default: a drafter who writes their own notes is not given a second set.
//!
//! A layer's note reads `<thickness> <material>` (`13 Gypsum board`), the material being the CAD
//! layer's description, or its name when the description is empty; the note of a detail's
//! only line is the material alone, and an undrawn cavity's `25 cavity`. A repeat whose first
//! member is on a layer's own CAD layer with its middle inside that layer's thickness adds its pitch to that layer's note (`140 STUD @ 406`, LAMB T863);
//! any other reads `<material> @ <pitch>`, the material its first member's layer.
//!
//! A corner, jamb, head, sill or end detail (LAMB T865) is noted along its reference's face arm, the one that
//! ends at the anchor ([`crate::assembly::face_arm_layers`]); the return arm repeats the layers and gets no notes.
//! Each layer with closed outlines that has no note yet gets one, its material alone, from the middle of
//! its outline nearest the arm's free end. Where the arm's bands cannot be read, only the members are noted.
//!
//! Layout beside a level or sloping reference, in the detail's frame ([`detail_frame`]): the label
//! end `E` is whichever reference end has the larger x (ties: larger y), `M` the reference's midpoint. Notes are sorted by offset `m`
//! (a layer's mid-offset, a repeat's first member's centroid on `into`) and stacked at rows
//! `y₀ = m₀`, `yᵢ = max(mᵢ, yᵢ₋₁ + 1.5h)`. A leader runs `M + into·m` → `E + s·along·gap/2 +
//! into·y` → `E + s·along·gap + into·y`, `s` pointing away from `M`; its note is left-aligned at
//! the leader's end + `(0.3h, −0.5h)`. Beside an upright reference the notes stand one under the other
//! right of the detail ([`beside_upright`], LAMB T863). A corner detail's notes stand past the arm's free end
//! instead of the label end, reading up to their leaders where that is the left one, and its leaders start a
//! quarter of the way along the arm from there ([`past_the_end`]); beside an upright arm they are centred on
//! that point. `h` is half the cut-symbol text height and `gap` the
//! cut-arrow length, both sized for the paper like every generated annotation
//! ([`crate::annotations::k`]).

use cadcraft_doc::Drawing;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_fonts::text_width;
use lamb_core::derivation::assembly::{DetailFrame, detail_frame};
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::polyline_bbox;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::Id;
use serde_json::{Value, json};

use crate::annotations::{CUT_ARROW_MM, CUT_TEXT_MM, k, text_font};
use crate::assembly::{DetailLayer, detail_layers, detail_lines, face_arm_layers, is_outline};
use crate::commands::{bad, edited_view, id_value, other};
use crate::convert::to_polyline;
use crate::detailref::{CornerArm, DetailRef, detail_reference};
use crate::repeats::{detail_repeats, repeat_members};
use crate::schema::{read_document, view_block_name, write_document};

/// One generated note in the detail's local coordinates: its leader polyline (from the layer to
/// the note), the note's left-aligned insertion point, its text and height.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub leader: Vec<Point2>,
    pub at: Point2,
    pub text: String,
    pub height: f64,
}

/// The CAD layer's description, or its name when that is empty.
fn material(d: &Drawing, layer: &str) -> String {
    d.layer(layer).map(|l| l.description.trim().to_owned()).filter(|t| !t.is_empty()).unwrap_or_else(|| layer.to_owned())
}

fn add(a: Point2, b: Point2, f: f64) -> Point2 {
    Point2 { x: a.x + b.x * f, y: a.y + b.y * f }
}

/// The centroid of `e`'s polyline vertices, if it converts.
fn centroid(e: &cadcraft_doc::Entity) -> Option<Point2> {
    let poly = to_polyline(e).ok()?.polyline;
    let mut pts: Vec<Point2> = std::iter::once(poly.start).chain(poly.segments.iter().map(|s| s.to)).collect();
    if pts.len() > 1 && pts.last() == Some(&poly.start) {
        pts.pop();
    }
    let n = pts.len() as f64;
    Some(Point2 { x: pts.iter().map(|p| p.x).sum::<f64>() / n, y: pts.iter().map(|p| p.y).sum::<f64>() / n })
}

/// A note still to be placed: how far into the wall what it names lies, its text, and the member its
/// leader starts from; without one the leader starts on the layer's line.
struct Row {
    offset: f64,
    text: String,
    member: Option<Member>,
}

/// A member of a corner detail: its middle, how far along the reference that is, and its right edge.
#[derive(Clone, Copy)]
struct Member {
    middle: Point2,
    along: f64,
    right: f64,
}

/// How far `p` is along the frame's line and into the wall.
fn within(f: &DetailFrame, p: Point2) -> (f64, f64) {
    let (dx, dy) = (p.x - f.origin.x, p.y - f.origin.y);
    (dx * f.along.x + dy * f.along.y, dx * f.into.x + dy * f.into.y)
}

fn member(e: &cadcraft_doc::Entity, f: &DetailFrame) -> Option<Member> {
    let middle = centroid(e)?;
    let right = polyline_bbox(&to_polyline(e).ok()?.polyline).max_x;
    Some(Member { middle, along: within(f, middle).0, right })
}

/// The frame of a corner reference's face arm whose bands name no wall side: the side its return is on.
fn toward_return(r: &DetailRef, c: CornerArm) -> DetailFrame {
    let len = (r.to.x - r.from.x).hypot(r.to.y - r.from.y);
    let along = Point2 { x: (r.to.x - r.from.x) / len, y: (r.to.y - r.from.y) / len };
    let left = Point2 { x: -along.y, y: along.x };
    let on_left = (c.end.x - r.to.x) * left.x + (c.end.y - r.to.y) * left.y >= 0.0;
    DetailFrame { origin: r.from, along, into: if on_left { left } else { Point2 { x: along.y, y: -along.x } } }
}

/// A row for each layer of `detail` with closed outlines, none in a repeat, that is not in `noted`: the
/// layer's material, from its outline nearest the start of `f`.
fn member_rows(d: &Drawing, detail: Id, f: &DetailFrame, noted: &[String]) -> Vec<Row> {
    let repeated = repeat_members(d, detail).unwrap_or_default();
    let mut nearest: Vec<(&str, Member)> = Vec::new();
    for e in d.block(&view_block_name(detail)).into_iter().flat_map(|b| b.entities.iter()) {
        let layer = e.common.layer.as_str();
        if repeated.contains(&e.handle) || noted.iter().any(|n| n.eq_ignore_ascii_case(layer)) || !is_outline(e) {
            continue;
        }
        let Some(m) = member(e, f) else { continue };
        match nearest.iter_mut().find(|(l, _)| l.eq_ignore_ascii_case(layer)) {
            Some((_, old)) if m.along < old.along => *old = m,
            Some(_) => {}
            None => nearest.push((layer, m)),
        }
    }
    nearest.into_iter().map(|(layer, m)| Row { offset: within(f, m.middle).1, text: material(d, layer), member: Some(m) }).collect()
}

/// The notes beside the upright reference `from`–`to`, lowest first, given `rows` in offset order and
/// the offsets of the detail's bands (`bands`). The column stands `gap` right of
/// the rightmost of the reference, the bands and the noted members. Its rows are 1.5 `h` apart, centred on the
/// height `centre`, the layer nearest the column lowest, so that the level leaders, each from its layer's middle
/// at the row's height, never cross. A row off the end of its layer's line has a leader of two segments
/// from that end. Two such leaders below the detail would cross, so at most one row stands there, half
/// a row's height down: a column too tall for that moves up. Members stand by the anchor, `to`, so their
/// rows are at that end of the column, in the order their leaders reach it.
fn beside_upright(
    (from, to): (Point2, Point2),
    f: &DetailFrame,
    centre: f64,
    bands: impl Iterator<Item = f64>,
    rows: Vec<Row>,
    (h, gap): (f64, f64),
) -> Vec<Note> {
    let (bottom, top) = if from.y <= to.y { (from, to) } else { (to, from) };
    let right = std::iter::once(0.0)
        .chain(bands)
        .flat_map(|o| [add(bottom, f.into, o).x, add(top, f.into, o).x])
        .chain(rows.iter().filter_map(|r| r.member.map(|m| m.right)))
        .fold(f64::NEG_INFINITY, f64::max);
    let column = right + gap;
    let (mut members, mut rows): (Vec<Row>, Vec<Row>) = rows.into_iter().partition(|r| r.member.is_some());
    if f.into.x > 0.0 {
        rows.reverse();
    }
    let step = 1.5 * h;
    let highest_foot = rows.iter().map(|r| add(bottom, f.into, r.offset).y).fold(f64::NEG_INFINITY, f64::max);
    let rise = |r: &Row| r.member.map_or(0.0, |m| (m.middle.y - centre) / (column - gap / 2.0 - m.middle.x));
    members.sort_by(|a, b| rise(a).total_cmp(&rise(b)));
    if to.y > from.y {
        rows.append(&mut members);
    } else {
        members.append(&mut rows);
        rows = members;
    }
    let centred = centre - step * rows.len().saturating_sub(1) as f64 / 2.0;
    let lowest = centred.max(highest_foot - step / 2.0);
    let mut out = Vec::new();
    for (i, Row { offset, text, member }) in rows.into_iter().enumerate() {
        let y = lowest + step * i as f64;
        let (foot, head) = (add(bottom, f.into, offset), add(top, f.into, offset));
        let (elbow, end) = (Point2 { x: column - gap / 2.0, y }, Point2 { x: column, y });
        let leader = if let Some(m) = member {
            vec![m.middle, elbow, end]
        } else if y < foot.y - TOLERANCE.coincidence_mm {
            vec![foot, elbow, end]
        } else if y > head.y + TOLERANCE.coincidence_mm {
            vec![head, elbow, end]
        } else {
            vec![Point2 { x: foot.x + (head.x - foot.x) * (y - foot.y) / (head.y - foot.y), y }, end]
        };
        out.push(Note { leader, at: Point2 { x: end.x + 0.3 * h, y: end.y - 0.5 * h }, text, height: h });
    }
    out
}

/// The notes past the reference's end `end`, `away` pointing out of the detail there, given `rows` in offset
/// order. A layer's leader starts beside `station`, a point of the reference. A member's starts at the member and, from
/// beyond `station`, passes there between the leaders of the layers either side of it, so none cross.
/// Left of the detail a note ends at its leader, right of it it starts there.
fn past_the_end(d: &Drawing, f: &DetailFrame, station: Point2, (end, away): (Point2, Point2), rows: Vec<Row>, (h, gap): (f64, f64)) -> Vec<Note> {
    let font = text_font(d);
    let layers: Vec<f64> = rows.iter().filter(|r| r.member.is_none()).map(|r| r.offset).collect();
    let mut out = Vec::new();
    let (mut row, mut passed): (Option<f64>, Option<f64>) = (None, None);
    for Row { offset: m, text, member } in rows {
        let y = row.map_or(m, |p| m.max(p + 1.5 * h));
        row = Some(y);
        let through = match passed {
            Some(p) if member.is_some() && m - p < 0.25 * h => layers.iter().find(|l| **l > p).map_or(p + 0.5 * h, |l| (p + l) / 2.0),
            _ => m,
        };
        passed = Some(through);
        let mut leader: Vec<Point2> = member.iter().map(|o| o.middle).collect();
        if member.is_none_or(|o| o.along > within(f, station).0) {
            leader.push(add(station, f.into, through));
        }
        let tip = add(add(end, away, gap), f.into, y);
        leader.extend([add(add(end, away, gap / 2.0), f.into, y), tip]);
        let x = if away.x < 0.0 { tip.x - 0.3 * h - text_width(&font, &text, h, 1.0) } else { tip.x + 0.3 * h };
        out.push(Note { leader, at: Point2 { x, y: tip.y - 0.5 * h }, text, height: h });
    }
    out
}

/// The notes of `detail` at 1:`scale`, in offset order, or lowest first beside an upright
/// reference; none for a detail without a reference. An edge detail without bands or whose wall side is
/// ambiguous has none either, a corner detail then only its members'.
pub fn notes(d: &Drawing, detail: Id, scale: f64) -> Vec<Note> {
    let Ok(Some(r)) = detail_reference(d, detail) else { return Vec::new() };
    let (f, layers) = match r.corner {
        Some(c) => face_arm_layers(d, detail).unwrap_or_else(|_| (toward_return(&r, c), Vec::new())),
        None => {
            let Ok(lines) = detail_lines(d, detail, &r.handles()) else { return Vec::new() };
            let Ok(f) = detail_frame((r.from, r.to), &lines) else { return Vec::new() };
            let Ok(layers) = detail_layers(d, detail) else { return Vec::new() };
            (f, layers)
        }
    };
    let mut rows: Vec<Row> =
        layers.iter().map(|l| Row { offset: l.offset + l.thickness / 2.0, text: l.text(&material(d, &l.layer)), member: None }).collect();
    let mut noted: Vec<String> = layers.iter().map(|l| l.layer.clone()).collect();
    let mut own = Vec::new();
    for rep in detail_repeats(d, detail).unwrap_or_default() {
        let Some(e) = rep.members.first().and_then(|h| d.entity(*h)) else { continue };
        let Some(c) = centroid(e) else { continue };
        let off = within(&f, c).1;
        let pitch = format!(" @ {:.0}", rep.pitch.x.hypot(rep.pitch.y));
        let tol = TOLERANCE.coincidence_mm;
        let holds = |l: &DetailLayer| l.layer.eq_ignore_ascii_case(&e.common.layer) && (l.offset - tol..=l.offset + l.thickness + tol).contains(&off);
        match layers.iter().position(holds).and_then(|i| rows.get_mut(i)) {
            Some(row) if row.text.ends_with(&pitch) => {}
            Some(row) => row.text.push_str(&pitch),
            None => {
                let from = r.corner.and_then(|_| member(e, &f));
                own.push(Row { offset: off, text: format!("{}{pitch}", material(d, &e.common.layer)), member: from });
                noted.push(e.common.layer.clone());
            }
        }
    }
    rows.append(&mut own);
    if r.corner.is_some() {
        rows.extend(member_rows(d, detail, &f, &noted));
    }
    // At one offset a layer comes before its members, and the member farther from the notes last.
    let along = |r: &Row| r.member.map_or(f64::NEG_INFINITY, |m| m.along);
    rows.sort_by(|a, b| a.offset.total_cmp(&b.offset).then_with(|| along(a).total_cmp(&along(b))));

    let (h, gap) = (0.5 * CUT_TEXT_MM * k(scale), CUT_ARROW_MM * k(scale));
    // Leaders start halfway along an edge detail's reference; a quarter of the way from an arm's free end.
    let part = if r.corner.is_some() { 0.25 } else { 0.5 };
    let station = Point2 { x: r.from.x + (r.to.x - r.from.x) * part, y: r.from.y + (r.to.y - r.from.y) * part };
    if f.along.y.abs() > f.along.x.abs() {
        return beside_upright((r.from, r.to), &f, station.y, layers.iter().flat_map(|l| [l.offset, l.offset + l.thickness]), rows, (h, gap));
    }
    let forward = r.corner.is_none() && (r.to.x > r.from.x || (r.to.x == r.from.x && r.to.y > r.from.y));
    let (end, s) = if forward { (r.to, 1.0) } else { (r.from, -1.0) };
    past_the_end(d, &f, station, (end, Point2 { x: f.along.x * s, y: f.along.y * s }), rows, (h, gap))
}

/// Whether `view` is a detail with a reference, a face or a corner; else the refusal.
fn check_detail(d: &Drawing, view: Id) -> std::result::Result<(), String> {
    const REFUSE: &str = "Not a detail with a face reference";
    match detail_reference(d, view) {
        Ok(Some(_)) => Ok(()),
        _ => Err(REFUSE.to_owned()),
    }
}

/// DETAILNOTES `{viewId?, off?}`: turns the detail's generated layer notes on, or off with
/// `off: true`. `viewId` defaults to the edited view. Returns `{viewId, notes, message}`. A detail
/// already in that state records no undo step.
pub fn detailnotes(s: &mut Session, p: &Value) -> Result<Value> {
    let view = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other("Edit a detail first (EDITVIEW), or give `viewId`"))?,
        Some(v) => id_value(v).ok_or_else(|| bad("detailnotes", "`viewId` must be a view id"))?,
    };
    let off = match p.get("off") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("detailnotes", "`off` must be true or false")),
    };
    check_detail(s.doc()?, view).map_err(other)?;
    let mut doc = read_document(s.doc()?).map_err(|e| other(e.to_string()))?;
    let name = doc.views.iter().find(|v| v.id() == view).map(|v| v.name().to_owned()).unwrap_or_default();
    let list = &mut doc.detail_note_views;
    if list.contains(&view) == off {
        list.retain(|v| *v != view);
        if !off {
            list.push(view);
        }
        write_document(s.doc_mut()?, &doc).map_err(|e| other(e.to_string()))?;
    }
    let (n, message) = if off {
        (0, format!("Detail notes off for {name}."))
    } else {
        let n = notes(s.doc()?, view, 50.0).len();
        (n, format!("{n} notes on {name}."))
    };
    s.echo(message.clone());
    Ok(json!({ "viewId": view.0, "notes": n, "message": message }))
}

/// DETAILNOTES' interactive form, on the edited detail.
struct DetailNotesM {
    view: Id,
}

impl Interactive for DetailNotesM {
    fn name(&self) -> &'static str {
        "detailnotes"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Detail notes", Accept::TEXT).kw(&["On", "Off"]).options_only().default("On".to_owned())
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo("DETAILNOTES: labels each layer of this detail with its thickness and material, with leaders, on screen and on its sheet.");
        let edited = edited_view(s).ok_or_else(|| "DETAILNOTES needs a detail: open one from the Views palette or with EDITVIEW.".to_owned());
        match edited.and_then(|v| check_detail(s.doc().map_err(|e| e.to_string())?, v).map(|()| v)) {
            Ok(v) => {
                self.view = v;
                Ok(Step::Continue)
            }
            Err(e) => {
                s.echo(e);
                Ok(Step::Done)
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let off = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => false,
            Input::Text(t) | Input::Keyword(t) => match t.trim().to_ascii_lowercase().as_str() {
                "on" => false,
                "off" => true,
                _ => {
                    s.echo("On or Off");
                    return Ok(Step::Continue);
                }
            },
            _ => return Ok(Step::Continue),
        };
        if let Err(e) = detailnotes(s, &json!({ "viewId": self.view.0, "off": off })) {
            s.echo(e.to_string());
        }
        Ok(Step::Done)
    }
}

pub(crate) fn detailnotes_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DetailNotesM { view: Id(0) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::annotation_block_name;
    use cadcraft_doc::{EntityKind, HAlign, Handle, Space};
    use std::collections::HashSet;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn all_handles(s: &Session) -> T<HashSet<Handle>> {
        let d = s.doc()?;
        Ok(d.model.iter().map(|e| e.handle).chain(d.blocks.values().flat_map(|b| b.entities.iter().map(|e| e.handle))).collect())
    }

    fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> T<Handle> {
        let before = all_handles(s)?;
        s.execute("line", &json!({ "points": [a, b] }))?;
        Ok(all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("line not drawn")?)
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    /// A horizontal edge detail `2x6 wall`, edited: reference (0,0)→(1000,0), bands GYP 0/13 (layer
    /// described "Gypsum board"), STUD 13/153, OSB 153/164, and a STUD stud 100..138 × 13..153
    /// repeated at 406.
    fn detail() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let d = Id(s.execute("newdetail", &json!({ "name": "2x6 wall" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "interior_face" }))?;
        for (layer, a, b) in [("GYP", 0.0, 13.0), ("STUD", 13.0, 153.0), ("OSB", 153.0, 164.0)] {
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
            line(&mut s, [0.0, a], [1000.0, a])?;
            line(&mut s, [0.0, b], [1000.0, b])?;
        }
        s.doc_mut()?.layers.iter_mut().find(|l| l.name == "GYP").ok_or("no GYP")?.description = "Gypsum board".into();
        repeat(&mut s, "STUD", (13.0, 153.0), level)?;
        Ok((s, d))
    }

    /// Where the point `t` along the reference and `m` into the wall is drawn.
    type Place = fn(f64, f64) -> [f64; 2];

    fn level(t: f64, m: f64) -> [f64; 2] {
        [t, m]
    }
    fn wall_on_the_right(t: f64, m: f64) -> [f64; 2] {
        [m, t]
    }
    fn wall_on_the_left(t: f64, m: f64) -> [f64; 2] {
        [-m, t]
    }

    /// A 38 thick member on the existing layer `layer`, from 100 along the reference and `a`..`b` into the
    /// wall of the edited detail, repeated at 406.
    fn repeat(s: &mut Session, layer: &str, (a, b): (f64, f64), place: Place) -> R {
        s.execute("layer.current", &json!({ "name": layer }))?;
        let before = all_handles(s)?;
        let vertices = [place(100.0, a), place(138.0, a), place(138.0, b), place(100.0, b)];
        s.execute("pline", &json!({ "vertices": vertices, "closed": true }))?;
        let member = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no member")?;
        let before = all_handles(s)?;
        s.execute("dimaligned", &json!({ "p1": place(100.0, -50.0), "p2": place(506.0, -50.0), "at": place(300.0, -300.0) }))?;
        let pitch = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": format!("{:X}", pitch.0), "handles": [format!("{:X}", member.0)] }))?;
        Ok(())
    }

    const THREE: &[(&str, f64)] = &[("GYP", 13.0), ("STUD", 140.0), ("OSB", 11.0)];

    /// An edited edge detail with a `length` long reference from the origin on layer 0, and `layers`
    /// (name, thickness) from it into the wall, each with a line at both its faces.
    fn walled(layers: &[(&str, f64)], length: f64, place: Place) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let d = Id(s.execute("newdetail", &json!({ "name": "Wall" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        let r = line(&mut s, place(0.0, 0.0), place(length, 0.0))?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "interior_face" }))?;
        let mut m = 0.0;
        for (layer, thickness) in layers {
            if !s.doc()?.layers.iter().any(|l| l.name == *layer) {
                s.execute("layer.new", &json!({ "name": layer }))?;
            }
            s.execute("layer.current", &json!({ "name": layer }))?;
            line(&mut s, place(0.0, m), place(length, m))?;
            m += thickness;
            line(&mut s, place(0.0, m), place(length, m))?;
        }
        Ok((s, d))
    }

    fn assert_near(got: &[Point2], want: &[[f64; 2]]) {
        assert_eq!(got.len(), want.len(), "{got:?} is not {want:?}");
        assert!(got.iter().zip(want).all(|(p, w)| (p.x - w[0]).abs() < 1e-9 && (p.y - w[1]).abs() < 1e-9), "{got:?} is not {want:?}");
    }

    /// No two notes' boxes meet, and no leader crosses or touches another note's.
    fn assert_clear(d: &Drawing, notes: &[Note]) {
        let font = text_font(d);
        let boxed = |n: &Note| (n.at.x, n.at.y, n.at.x + text_width(&font, &n.text, n.height, 1.0), n.at.y + n.height);
        let side = |a: Point2, b: Point2, p: Point2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
        for (i, a) in notes.iter().enumerate() {
            for b in &notes[i + 1..] {
                let (p, q) = (boxed(a), boxed(b));
                assert!(p.2 <= q.0 || q.2 <= p.0 || p.3 <= q.1 || q.3 <= p.1, "{a:?} is printed over {b:?}");
                for v in a.leader.windows(2) {
                    for w in b.leader.windows(2) {
                        let apart = side(v[0], v[1], w[0]) * side(v[0], v[1], w[1]) > 0.0 || side(w[0], w[1], v[0]) * side(w[0], w[1], v[1]) > 0.0;
                        assert!(apart, "{a:?} crosses {b:?}");
                    }
                }
            }
        }
    }

    /// At 1:10 a note is 25 high, the rows 37.5 apart and the column 120 from the detail.
    #[test]
    fn beside_an_upright_detail_the_notes_stand_one_under_the_other_on_its_right() -> R {
        let (s, d) = walled(THREE, 1000.0, wall_on_the_right)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_clear(s.doc()?, &got);
        assert_eq!(got.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["11 OSB", "140 STUD", "13 GYP"]);
        for (n, (x, y)) in got.iter().zip([(158.5, 462.5), (83.0, 500.0), (6.5, 537.5)]) {
            assert_near(&n.leader, &[[x, y], [284.0, y]]);
            assert_near(&[n.at], &[[291.5, y - 12.5]]);
            assert_eq!(n.height, 25.0);
        }

        // The wall on the other side: the column still stands on the right, now 120 from the reference.
        let (s, d) = walled(THREE, 1000.0, wall_on_the_left)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_clear(s.doc()?, &got);
        assert_eq!(got.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["13 GYP", "140 STUD", "11 OSB"]);
        for (n, (x, y)) in got.iter().zip([(-6.5, 462.5), (-83.0, 500.0), (-158.5, 537.5)]) {
            assert_near(&n.leader, &[[x, y], [120.0, y]]);
        }
        Ok(())
    }

    #[test]
    fn a_column_taller_than_the_upright_detail_starts_its_outer_leaders_at_the_lines_ends() -> R {
        let (s, d) = walled(THREE, 60.0, wall_on_the_right)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_clear(s.doc()?, &got);
        assert_eq!(got.len(), 3);
        assert_near(&got[0].leader, &[[158.5, 0.0], [224.0, -7.5], [284.0, -7.5]]);
        assert_near(&got[1].leader, &[[83.0, 30.0], [284.0, 30.0]]);
        assert_near(&got[2].leader, &[[6.5, 60.0], [224.0, 67.5], [284.0, 67.5]]);

        // Five notes beside a line 20 long: one row below it, the rest from its foot up.
        let five = [("SIDING", 19.0), ("OSB", 11.0), ("STUD", 140.0), ("GYP", 13.0), ("TILE", 20.0)];
        for place in [wall_on_the_right as Place, wall_on_the_left] {
            let (s, d) = walled(&five, 20.0, place)?;
            let got = notes(s.doc()?, d, 10.0);
            assert_clear(s.doc()?, &got);
            let rows: Vec<f64> = got.iter().filter_map(|n| n.leader.last()).map(|p| p.y).collect();
            assert_eq!(rows, [-18.75, 18.75, 56.25, 93.75, 131.25]);
        }
        Ok(())
    }

    #[test]
    fn an_upright_details_notes_fit_in_its_viewport() -> R {
        let (mut s, d) = walled(THREE, 1000.0, wall_on_the_left)?;
        s.execute("detailnotes", &json!({}))?;
        let out = s.execute("newsheet", &json!({ "name": "A501", "viewIds": [d.0] }))?;
        let hex = out["viewports"][0].as_str().ok_or("no viewport")?;
        let e = s.doc()?.entity(Handle(u64::from_str_radix(hex, 16)?)).ok_or("no viewport entity")?;
        let EntityKind::Viewport(vp) = &e.kind else { return Err("not a viewport".into()) };
        let (half_h, c) = (vp.view_height / 2.0, vp.view_center);
        let half_w = half_h * vp.width / vp.height;
        let shown = s.doc()?.extents(&Space::Block(annotation_block_name(d)));
        assert!(shown.max.x > 0.0, "the notes are drawn on the right: {shown:?}");
        assert!(shown.min.x >= c.x - half_w && shown.max.x <= c.x + half_w, "{shown:?} in {half_w} each way of {c:?}");
        assert!(shown.min.y >= c.y - half_h && shown.max.y <= c.y + half_h, "{shown:?} in {half_h} each way of {c:?}");
        Ok(())
    }

    #[test]
    fn a_level_detail_keeps_its_notes_past_the_references_end() -> R {
        let (s, d) = walled(THREE, 1000.0, level)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_eq!(got.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["13 GYP", "140 STUD", "11 OSB"]);
        for (n, m) in got.iter().zip([6.5, 83.0, 158.5]) {
            assert_near(&n.leader, &[[500.0, m], [1060.0, m], [1120.0, m]]);
            assert_near(&[n.at], &[[1127.5, m - 12.5]]);
        }
        Ok(())
    }

    #[test]
    fn a_repeat_joins_the_note_of_the_layer_it_stands_in_or_keeps_its_own() -> R {
        // Blocking on a layer the build-up lacks, and a stud outside the stud layer.
        let (mut s, d) = walled(THREE, 1000.0, level)?;
        repeat(&mut s, "STUD", (13.0, 153.0), level)?;
        s.execute("layer.new", &json!({ "name": "BLOCKING" }))?;
        repeat(&mut s, "BLOCKING", (113.0, 153.0), level)?;
        repeat(&mut s, "STUD", (164.0, 202.0), level)?;
        let texts = |s: &Session, d: Id| -> T<Vec<String>> { Ok(notes(s.doc()?, d, 10.0).into_iter().map(|n| n.text).collect()) };
        assert_eq!(texts(&s, d)?, ["13 GYP", "140 STUD @ 406", "BLOCKING @ 406", "11 OSB", "STUD @ 406"]);

        // Two rows of studs, only the farther one repeated; standing up, it is the lowest note.
        let (mut s, d) = walled(&[("STUD", 89.0), ("GYP", 13.0), ("STUD", 89.0)], 1000.0, wall_on_the_right)?;
        repeat(&mut s, "STUD", (102.0, 191.0), wall_on_the_right)?;
        assert_eq!(texts(&s, d)?, ["89 STUD @ 406", "13 GYP", "89 STUD"]);
        Ok(())
    }

    /// The annotation block's labels (text, insert, height) and lines.
    fn block(s: &Session, view: Id) -> T<(Vec<(String, Point2, f64)>, Vec<(Point2, Point2)>)> {
        let Some(b) = s.doc()?.block(&annotation_block_name(view)) else { return Ok((Vec::new(), Vec::new())) };
        let (mut labels, mut lines) = (Vec::new(), Vec::new());
        for e in b.entities.iter() {
            match &e.kind {
                EntityKind::Text(t) => {
                    assert_eq!(t.halign, HAlign::Left);
                    let p = t.align_pt.unwrap_or(t.insert);
                    labels.push((t.value.clone(), Point2 { x: p.x, y: p.y }, t.height));
                }
                EntityKind::Line(l) => lines.push((Point2 { x: l.a.x, y: l.a.y }, Point2 { x: l.b.x, y: l.b.y })),
                _ => return Err("unexpected entity".into()),
            }
        }
        Ok((labels, lines))
    }

    #[test]
    fn notes_label_each_layer_in_offset_order_the_studs_with_their_pitch() -> R {
        let (mut s, d) = detail()?;
        assert!(block(&s, d)?.0.is_empty(), "off by default");
        let r = s.execute("detailnotes", &json!({}))?;
        assert_eq!(r["notes"], 3);
        assert_eq!(r["message"], "3 notes on 2x6 wall.");
        let (labels, lines) = block(&s, d)?;
        let texts: Vec<&str> = labels.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(texts, ["13 Gypsum board", "140 STUD @ 406", "11 OSB"]);
        let h = labels[0].2;
        assert!(labels.windows(2).all(|w| w[1].1.y - w[0].1.y >= 1.5 * h - 1e-9), "{labels:?}");
        // Two leader segments per note, the first starting on the layer's mid-offset at the
        // reference's midpoint, the note past the right end.
        assert_eq!(lines.len(), 6);
        let starts: Vec<f64> = lines.iter().step_by(2).map(|(a, _)| a.y).collect();
        assert_eq!(starts, [6.5, 83.0, 158.5]);
        assert!(lines.iter().step_by(2).all(|(a, _)| a.x == 500.0));
        assert!(labels.iter().all(|l| l.1.x > 1000.0));
        // A rerun changes nothing and records no undo step.
        let n = undo_len(&s)?;
        s.execute("detailnotes", &json!({}))?;
        assert_eq!(undo_len(&s)?, n);
        Ok(())
    }

    #[test]
    fn on_a_1_5_sheet_the_notes_are_2_5_mm_on_paper_and_follow_the_viewport_scale() -> R {
        let (mut s, d) = detail()?;
        s.execute("detailnotes", &json!({}))?;
        let out = s.execute("newsheet", &json!({ "name": "A501", "viewIds": [d.0] }))?;
        let hex = out["viewports"][0].as_str().ok_or("no viewport")?.to_owned();
        s.execute("viewport.set", &json!({ "handle": hex, "scale": "1:5" }))?;
        let (labels, _) = block(&s, d)?;
        assert!(!labels.is_empty() && labels.iter().all(|l| (l.2 / 5.0 - 2.5).abs() < 1e-9), "{labels:?}");
        s.execute("viewport.set", &json!({ "handle": hex, "scale": "1:10" }))?;
        let (labels, _) = block(&s, d)?;
        assert!(labels.iter().all(|l| (l.2 / 10.0 - 2.5).abs() < 1e-9), "{labels:?}");
        Ok(())
    }

    #[test]
    fn off_empties_refusals_record_nothing_undo_restores_and_dxf_keeps_the_list() -> R {
        let (mut s, d) = detail()?;
        s.execute("detailnotes", &json!({}))?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.detail_note_views, [d]);

        let n = undo_len(&s)?;
        let r = s.execute("detailnotes", &json!({ "off": true }))?;
        assert_eq!(r["message"], "Detail notes off for 2x6 wall.");
        assert!(block(&s, d)?.0.is_empty() && block(&s, d)?.1.is_empty());
        assert_eq!(undo_len(&s)?, n + 1);
        s.undo()?;
        assert_eq!(block(&s, d)?.0.len(), 3);

        // A plan and a detail without a reference refuse, with no undo step.
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let bare = Id(s.execute("newdetail", &json!({ "name": "Bare" }))?["viewId"].as_u64().ok_or("no id")?);
        let n = undo_len(&s)?;
        for v in [plan, bare] {
            let e = s.execute("detailnotes", &json!({ "viewId": v.0 })).err().ok_or("accepted")?;
            assert!(e.to_string().contains("Not a detail with a face reference"), "{e}");
        }
        assert_eq!(undo_len(&s)?, n);
        Ok(())
    }

    fn arm_from_the_left(t: f64, m: f64) -> [f64; 2] {
        [-t, m]
    }
    fn arm_from_below(t: f64, m: f64) -> [f64; 2] {
        [m, -t]
    }

    /// An edited detail whose corner reference has a face arm `arm` long, ending at the origin, and a
    /// return arm `across` long; `place` takes the distance from the anchor along the face arm.
    fn anchored(arm: f64, across: f64, place: Place) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let d = Id(s.execute("newdetail", &json!({ "name": "Corner" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [place(arm, 0.0), place(0.0, 0.0), place(0.0, across)] }))?;
        let r = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no reference")?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        for l in ["GYP", "STUD", "OSB", "POST"] {
            s.execute("layer.new", &json!({ "name": l }))?;
        }
        Ok((s, d))
    }

    /// A closed `t0`..`t1` × `m0`..`m1` outline on `layer`.
    fn outline(s: &mut Session, layer: &str, (t0, t1): (f64, f64), (m0, m1): (f64, f64), place: Place) -> R {
        s.execute("layer.current", &json!({ "name": layer }))?;
        s.execute("pline", &json!({ "vertices": [place(t0, m0), place(t1, m0), place(t1, m1), place(t0, m1)], "closed": true }))?;
        Ok(())
    }

    /// Three layers whose lines turn the corner, and two posts, the nearer one's middle 221 from the anchor.
    fn cornered(place: Place) -> T<(Session, Id)> {
        let (mut s, d) = anchored(1000.0, 1000.0, place)?;
        for (layer, m) in [("GYP", 13.0), ("STUD", 153.0), ("OSB", 164.0)] {
            s.execute("layer.current", &json!({ "name": layer }))?;
            s.execute("pline", &json!({ "vertices": [place(1000.0, m), place(m, m), place(m, 1000.0)] }))?;
        }
        outline(&mut s, "POST", (164.0, 202.0), (13.0, 153.0), place)?;
        outline(&mut s, "POST", (202.0, 240.0), (13.0, 153.0), place)?;
        Ok((s, d))
    }

    fn texts(got: &[Note]) -> Vec<&str> {
        got.iter().map(|n| n.text.as_str()).collect()
    }

    /// At 1:10 a note is 25 high, the rows 37.5 apart and the column 120 from the detail.
    #[test]
    fn a_corner_details_notes_stand_past_the_free_end_of_its_face_arm() -> R {
        for (place, side) in [(arm_from_the_left as Place, -1.0), (level as Place, 1.0)] {
            let (s, d) = cornered(place)?;
            assert_eq!(detail_layers(s.doc()?, d).err().as_deref(), Some("corner detail"));
            let got = notes(s.doc()?, d, 10.0);
            assert_clear(s.doc()?, &got);
            assert_eq!(texts(&got), ["13 GYP", "140 STUD", "POST", "11 OSB"]);
            for (n, y) in got.iter().zip([6.5, 83.0, 120.5, 158.5]) {
                let mut want = vec![[side * 750.0, y], [side * 1060.0, y], [side * 1120.0, y]];
                if n.text == "POST" {
                    // Past the start of the other leaders, halfway between STUD's and OSB's.
                    want = vec![[side * 221.0, 83.0], [side * 750.0, 120.75], [side * 1060.0, y], [side * 1120.0, y]];
                }
                assert_near(&n.leader, &want);
                // The text starts at its leader on the right, and ends at it on the left.
                let width = if side < 0.0 { text_width(&text_font(s.doc()?), &n.text, 25.0, 1.0) } else { 0.0 };
                assert_near(&[n.at], &[[side * 1127.5 - width, y - 12.5]]);
            }
        }
        Ok(())
    }

    #[test]
    fn an_upright_face_arms_notes_stand_beside_its_free_end() -> R {
        // The anchor above: the post's row is the highest.
        let (s, d) = cornered(arm_from_below)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_clear(s.doc()?, &got);
        assert_eq!(texts(&got), ["11 OSB", "140 STUD", "13 GYP", "POST"]);
        for (n, (x, y)) in got.iter().zip([(158.5, -806.25), (83.0, -768.75), (6.5, -731.25)]) {
            assert_near(&n.leader, &[[x, y], [284.0, y]]);
        }
        assert_near(&got[3].leader, &[[83.0, -221.0], [224.0, -693.75], [284.0, -693.75]]);

        // The anchor below: it is the lowest.
        let (s, d) = cornered(wall_on_the_right)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_clear(s.doc()?, &got);
        assert_eq!(texts(&got), ["POST", "11 OSB", "140 STUD", "13 GYP"]);
        assert_near(&got[0].leader, &[[83.0, 221.0], [224.0, 693.75], [284.0, 693.75]]);
        assert_near(&got[1].leader, &[[158.5, 731.25], [284.0, 731.25]]);
        Ok(())
    }

    #[test]
    fn a_jamb_details_layers_are_noted_and_only_its_members_when_its_bands_tie() -> R {
        let place: Place = arm_from_the_left;
        let (mut s, d) = anchored(400.0, 200.0, place)?;
        for (layer, m) in [("GYP", 13.0), ("STUD", 153.0), ("OSB", 164.0)] {
            s.execute("layer.current", &json!({ "name": layer }))?;
            line(&mut s, place(400.0, m), place(0.0, m))?;
        }
        outline(&mut s, "STUD", (0.0, 38.0), (13.0, 153.0), place)?;
        let r = s.execute("detailnotes", &json!({}))?;
        assert_eq!(r["notes"], 3, "the stud's layer is noted already: {r}");
        assert_eq!(block(&s, d)?.0.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["13 GYP", "140 STUD", "11 OSB"]);
        assert_eq!(detail_layers(s.doc()?, d).err().as_deref(), Some("corner detail"));

        let (mut s, d) = anchored(400.0, 200.0, place)?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        for m in [-100.0, 100.0] {
            line(&mut s, place(400.0, m), place(0.0, m))?;
        }
        outline(&mut s, "STUD", (0.0, 38.0), (20.0, 80.0), place)?;
        let got = notes(s.doc()?, d, 10.0);
        assert_eq!(texts(&got), ["STUD"]);
        assert_near(&got[0].leader, &[[-19.0, 50.0], [-300.0, 50.0], [-460.0, 50.0], [-520.0, 50.0]]);
        Ok(())
    }

    #[test]
    fn a_corner_details_notes_fit_the_viewport_detailsheets_gives_it_and_change_no_schedule() -> R {
        // A placed plan: an unplaced one has no BOM.
        let (mut s, plan) = crate::bom::tests::stud_room()?;
        let cd = crate::assembly::tests::corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        crate::maintain::install(&mut s);
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        s.execute("layer.new", &json!({ "name": "POST" }))?;
        outline(&mut s, "POST", (0.0, 38.0), (0.0, 200.0), arm_from_the_left)?;
        let schedules = |s: &Session| -> T<_> { Ok((crate::walltypes::wall_type_rows(s.doc()?), crate::bom::bom_rows(s.doc()?))) };
        let before = schedules(&s)?;
        assert!(!before.0.is_empty() && !before.1.is_empty());
        assert_eq!(s.execute("detailnotes", &json!({}))?["notes"], 2);
        assert_eq!(schedules(&s)?, before);

        let out = s.execute("detailsheets", &json!({}))?;
        let sheet = &out["sheets"][0];
        let i = sheet["detailIds"].as_array().and_then(|ids| ids.iter().position(|v| *v == json!(cd.0))).ok_or("not on the sheet")?;
        let hex = sheet["viewports"][i].as_str().ok_or("no viewport")?;
        let e = s.doc()?.entity(Handle(u64::from_str_radix(hex, 16)?)).ok_or("no viewport entity")?;
        let EntityKind::Viewport(vp) = &e.kind else { return Err("not a viewport".into()) };
        let (half_h, c) = (vp.view_height / 2.0, vp.view_center);
        let half_w = half_h * vp.width / vp.height;
        let shown = s.doc()?.extents(&Space::Block(annotation_block_name(cd)));
        assert!(shown.min.x < -1000.0, "the notes are drawn past the free end: {shown:?}");
        assert!(shown.min.x >= c.x - half_w && shown.max.x <= c.x + half_w, "{shown:?} in {half_w} each way of {c:?}");
        assert!(shown.min.y >= c.y - half_h && shown.max.y <= c.y + half_h, "{shown:?} in {half_h} each way of {c:?}");
        Ok(())
    }

    #[test]
    fn the_interactive_form_prompts_on_or_off() -> R {
        let (mut s, d) = detail()?;
        s.start("detailnotes")?;
        s.input(Input::Enter)?;
        assert_eq!(read_document(s.doc()?)?.detail_note_views, [d]);
        s.start("detailnotes")?;
        s.input(Input::Keyword("Off".into()))?;
        assert!(read_document(s.doc()?)?.detail_note_views.is_empty());
        Ok(())
    }

    #[test]
    fn a_partition_drawn_with_shared_lines_has_a_note_for_each_sheet_of_gypsum() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let d = Id(s.execute("newdetail", &json!({ "name": "Partition" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "interior_face" }))?;
        for (layer, y) in [("GYPSUM", 13.0), ("STUD", 102.0), ("GYPSUM", 115.0), ("GYPSUM", 128.0)] {
            if !s.doc()?.layers.iter().any(|l| l.name == layer) {
                s.execute("layer.new", &json!({ "name": layer }))?;
            }
            s.execute("layer.current", &json!({ "name": layer }))?;
            line(&mut s, [0.0, y], [1000.0, y])?;
        }
        let got = notes(s.doc()?, d, 10.0);
        let texts: Vec<&str> = got.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["13 GYPSUM", "89 STUD", "13 GYPSUM", "13 GYPSUM"]);
        let from: Vec<f64> = got.iter().filter_map(|n| n.leader.first()).map(|p| p.y).collect();
        assert_eq!(from, [6.5, 57.5, 108.5, 121.5]);
        Ok(())
    }

    #[test]
    fn an_undrawn_cavity_is_noted_once_with_its_leader_in_the_gap() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let d = Id(s.execute("newdetail", &json!({ "name": "Brick" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        for (layer, ys) in [("BRICK", &[90.0][..]), ("SHEATHING", &[115.0, 126.0]), ("STUD", &[266.0]), ("GYPSUM", &[279.0])] {
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
            for y in ys {
                line(&mut s, [0.0, *y], [1000.0, *y])?;
            }
        }
        let got: Vec<(String, f64)> = notes(s.doc()?, d, 10.0).into_iter().filter_map(|n| Some((n.text, n.leader.first()?.y))).collect();
        let want = [("90 BRICK", 45.0), ("25 cavity", 102.5), ("11 SHEATHING", 120.5), ("140 STUD", 196.0), ("13 GYPSUM", 272.5)];
        assert_eq!(got, want.map(|(t, y)| (t.to_owned(), y)));
        Ok(())
    }

    #[test]
    fn a_reference_on_its_cladding_s_layer_is_noted_with_its_thickness() -> R {
        let (mut s, _, d) = crate::assembly::tests::clad_room("exterior_face", "CLAD")?;
        s.doc_mut()?.layers.iter_mut().find(|l| l.name == "CLAD").ok_or("no CLAD")?.description = "Fibre cement".into();
        let texts: Vec<String> = notes(s.doc()?, d, 10.0).into_iter().map(|n| n.text).collect();
        assert_eq!(texts, ["20 Fibre cement", "140 STUD"]);
        Ok(())
    }
}
