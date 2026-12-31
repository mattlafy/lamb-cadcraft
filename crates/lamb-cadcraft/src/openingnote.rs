//! OPENINGNOTE (LAMB T800): what the drafter types on a door or window — its type, remarks, height,
//! sill and a mark that no longer renumbers.
//!
//! It is stored, not drawn: an [`OpeningRecord`] on the document — its plan, the opening's plan-local
//! midpoint, the three texts, empty where nothing is typed, and the two sizes. A record with none of
//! the five is dropped. [`matched`] says which opening reads which record: on the record's plan, the
//! nearest pair first, no further apart than half the opening's width, one record to one opening. A record
//! whose opening is gone stays and is shown nowhere. [`crate::schedule`] shows the texts: a typed
//! mark wherever the computed one would be, and computed marks skip it.
//!
//! The height and sill (LAMB T869) are for the schedule only: each shows where neither a section nor a
//! linked elevation draws one, SETCHECK then counts it as there, and no wall, link, 3D, elevation mark
//! or dimension reads it. A drawn one always wins, and the message says so. One typed without the other
//! fills in nothing for it.
//!
//! `openingnote {viewId?, at, type?, remarks?, height?, sill?, mark?}` (`onote`): `viewId` defaults to
//! the edited plan, which must be placed; `at` is plan-local and takes the nearest opening whose midpoint is
//! within half its width plus its wall's width. An absent or null text keeps what is there; an empty
//! one or a single `-` clears it. `height` and `sill` do the same and take a number or a distance as the
//! command line does, over 0 and 0 or more; anything else is refused. A mark typed for another opening
//! is refused (case apart). One undo step, none when nothing changes. Returns `{mark, type, remarks,
//! height, sill, typedMark, message}`, `mark` being the one shown and the others as typed, null when unset. Nothing is ever suggested.
//!
//! [`opening_note_observer`] keeps a record on its opening: when a command moves the opening that read
//! the record before it, found again by its `opening_entity_ids`, the record's point goes to the new
//! midpoint in the same undo step.

use std::collections::HashMap;
use std::sync::Arc;

use cadcraft_doc::Drawing;
use cadcraft_engine::units::parse_distance;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::Point2;
use lamb_core::geometry::point::dist2;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{AnyView, Id, Placement};
use serde_json::{Value, json};

use crate::commands::{bad, edited_view, id_value, other, point_param};
use crate::project::DrawingProject;
use crate::schedule::{Opening, OpeningRow, block_token, mm, openings, openings_in, rows_of};
use crate::schema::{EXT_KEY, LambDocument, OpeningRecord, read_document, write_document};

const CMD: &str = "openingnote";
const CLEAR: &str = "-";

/// The record each of `plan`'s `found` openings reads, by the opening's index: its index in `records`.
pub(crate) fn matched(records: &[OpeningRecord], plan: Id, found: &[Opening]) -> HashMap<usize, usize> {
    let mut near: Vec<(f64, usize, usize)> = Vec::new();
    for (r, record) in records.iter().enumerate().filter(|(_, r)| r.plan == plan) {
        near.extend(found.iter().enumerate().filter_map(|(i, o)| {
            let far = dist2(o.mark.at, record.at);
            (far <= dist2(o.from, o.to) / 2.0).then_some((far, i, r))
        }));
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let mut out = HashMap::new();
    let mut read = vec![false; records.len()];
    for (_, i, r) in near {
        let Some(taken) = read.get_mut(r) else { continue };
        if !*taken && !out.contains_key(&i) {
            *taken = true;
            out.insert(i, r);
        }
    }
    out
}

/// Why openings of `plan` cannot be noted, or nothing.
fn refused(doc: &LambDocument, plan: Id) -> std::result::Result<(), String> {
    match doc.views.iter().find(|v| v.id() == plan) {
        None => Err("No such view".into()),
        Some(AnyView::Plan(pv)) if matches!(pv.placement, Some(Placement::Plan { .. })) => Ok(()),
        Some(AnyView::Plan(pv)) => Err(format!("{} is floating: place it on a level before noting its doors and windows", pv.name)),
        Some(_) => Err("Doors and windows are noted in plan views: open a plan with EDITVIEW".into()),
    }
}

/// Every opening of the project, and the index of the one a pick at `at` in `plan` takes.
fn pick(p: &DrawingProject<'_>, plan: Id, at: Point2) -> std::result::Result<(Vec<Opening>, usize), String> {
    refused(p.document(), plan)?;
    let found = openings(p);
    let nearest = found
        .iter()
        .enumerate()
        .filter(|(_, o)| o.mark.plan == plan)
        .map(|(i, o)| (i, dist2(o.mark.at, at), dist2(o.from, o.to) / 2.0 + o.wall_width))
        .filter(|(_, far, reach)| far <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, ..)| i)
        .ok_or("No door or window there")?;
    Ok((found, nearest))
}

/// The text to store for `key`: `None` keeps what is there.
fn text_param(p: &Value, key: &str) -> Result<Option<String>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) if t.trim() == CLEAR => Ok(Some(String::new())),
        Some(Value::String(t)) => Ok(Some(t.trim().to_owned())),
        Some(_) => Err(bad(CMD, &format!("`{key}` must be a string"))),
    }
}

/// The size to store for `key`, `height` or `sill`: `None` keeps what is there, `Some(None)` clears it.
fn size_param(p: &Value, key: &str) -> Result<Option<Option<f64>>> {
    let v = match p.get(key) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(t)) if t.trim().is_empty() || t.trim() == CLEAR => return Ok(Some(None)),
        Some(Value::String(t)) => parse_distance(t),
        Some(v) => v.as_f64(),
    };
    let sill = key == "sill";
    match v.filter(|v| v.is_finite() && (*v > 0.0 || (sill && *v == 0.0))) {
        // Never -0.
        Some(v) => Ok(Some(Some(v.abs()))),
        None => Err(other(if sill { "The sill must be a distance of 0 or more" } else { "The height must be a distance over 0" })),
    }
}

fn kind(o: &Opening) -> &'static str {
    if o.door { "door" } else { "window" }
}

/// The refusal when `mark` is typed for an opening of `found` other than the `own`th.
fn taken(doc: &LambDocument, found: &[Opening], own: usize, mark: &str) -> Option<String> {
    let same = |o: &Opening| {
        let typed = o.record.and_then(|r| doc.opening_records.get(r)).map(|r| r.mark.to_uppercase());
        typed.is_some_and(|typed| typed == mark.to_uppercase())
    };
    let (_, o) = found.iter().enumerate().find(|(i, o)| *i != own && same(o))?;
    let plan = doc.views.iter().find(|v| v.id() == o.mark.plan).map_or("", |v| v.name());
    Some(format!("{mark} is already the mark of the {} at {:.0},{:.0} on {plan}", kind(o), o.mark.at.x, o.mark.at.y))
}

/// `null` for a text not set.
fn unset(t: &str) -> Value {
    if t.is_empty() { Value::Null } else { json!(t) }
}

/// Puts `new` in the place of record `r`, or last; with nothing typed on it, `r` goes.
fn store(doc: &mut LambDocument, r: Option<usize>, new: OpeningRecord) {
    match r {
        Some(r) if nothing_typed(&new) => {
            doc.opening_records.remove(r);
        }
        Some(r) => {
            if let Some(slot) = doc.opening_records.get_mut(r) {
                *slot = new;
            }
        }
        None => doc.opening_records.push(new),
    }
}

fn nothing_typed(r: &OpeningRecord) -> bool {
    r.type_mark.is_empty() && r.remarks.is_empty() && r.mark.is_empty() && r.height.is_none() && r.sill.is_none()
}

/// The schedule's row of the `own`th opening of `found`.
fn row_of(p: &DrawingProject<'_>, found: &[Opening], own: usize) -> Option<OpeningRow> {
    rows_of(p, found.get(own..=own)?).pop()
}

/// What the schedule shows of the opening of row `r`, and each typed size a drawn one stands in for.
fn told(r: &OpeningRow) -> String {
    let text = |t: &Option<String>| t.clone().unwrap_or_else(|| "—".to_owned());
    let size = |v: Option<f64>| v.map_or_else(|| "—".to_owned(), mm);
    let (height, sill) = r.shown_size();
    let (type_mark, remarks, height, sill) = (text(&r.type_mark), text(&r.remarks), size(height), size(sill));
    let mut out = format!("{} {}: type {type_mark}, remarks {remarks}, height {height}, sill {sill}", r.kind, r.mark);
    for (name, drawn, typed) in [("Height", r.height, r.typed_height), ("Sill", r.sill, r.typed_sill)] {
        if let (Some(drawn), Some(typed)) = (drawn, typed) {
            out.push_str(&format!(". {name} {} is drawn; the typed {} is not used", mm(drawn), mm(typed)));
        }
    }
    out
}

/// OPENINGNOTE `{viewId?, at, type?, remarks?, height?, sill?, mark?}`. See the module doc.
pub(crate) fn openingnote(s: &mut Session, p: &Value) -> Result<Value> {
    let plan = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other("Edit a plan first (EDITVIEW), or give `viewId`"))?,
        Some(v) => id_value(v).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?,
    };
    let at = point_param(CMD, p, "at")?;
    let (type_mark, remarks, mark) = (text_param(p, "type")?, text_param(p, "remarks")?, text_param(p, "mark")?);
    let (height, sill) = (size_param(p, "height")?, size_param(p, "sill")?);
    let mut d = s.doc()?.clone();
    let mut doc = read_document(&d).map_err(other)?;
    let (found, own) = pick(&DrawingProject::new(s.doc()?).map_err(other)?, plan, at).map_err(other)?;
    let opening = found.get(own).ok_or_else(|| other("No door or window there"))?;
    if let Some(why) = mark.as_deref().filter(|m| !m.is_empty()).and_then(|m| taken(&doc, &found, own, m)) {
        return Err(other(why));
    }
    let old = opening.record.and_then(|r| doc.opening_records.get(r)).cloned();
    let mut new = old.clone().unwrap_or_else(|| OpeningRecord {
        id: Id(0),
        plan,
        at: opening.mark.at,
        type_mark: String::new(),
        remarks: String::new(),
        mark: String::new(),
        height: None,
        sill: None,
    });
    for (field, typed) in [(&mut new.type_mark, type_mark), (&mut new.remarks, remarks), (&mut new.mark, mark)] {
        if let Some(typed) = typed {
            *field = typed;
        }
    }
    new.height = height.unwrap_or(new.height);
    new.sill = sill.unwrap_or(new.sill);
    if old.as_ref().map_or(!nothing_typed(&new), |old| *old != new) {
        new.at = opening.mark.at;
        if opening.record.is_none() {
            new.id = Id(d.new_handle().0);
        }
        store(&mut doc, opening.record, new.clone());
        write_document(&mut d, &doc).map_err(other)?;
        *s.doc_mut()? = d;
    }
    // The row shown now: clearing a typed mark gives the computed one back.
    let row = {
        let p = DrawingProject::new(s.doc()?).map_err(other)?;
        row_of(&p, &openings(&p), own).ok_or_else(|| other("No door or window there"))?
    };
    let message = told(&row);
    s.echo(message.clone());
    Ok(json!({
        "mark": row.mark,
        "type": unset(&new.type_mark),
        "remarks": unset(&new.remarks),
        "height": new.height,
        "sill": new.sill,
        "typedMark": unset(&new.mark),
        "message": message,
    }))
}

/// OPENINGNOTE's interactive form, in the edited plan: `Pick a door or window`, then `Type`,
/// `Remarks`, `Height`, `Sill` and `Mark`, each showing what the schedule shows. Enter keeps what is
/// typed, `-` clears it.
#[derive(Default)]
struct OpeningNote {
    plan: Option<Id>,
    at: Option<Point2>,
    /// What stands for each of the five prompts.
    current: [String; 5],
    /// The answers so far; null keeps.
    typed: Vec<Value>,
}

const ASKED: [&str; 5] = ["Type", "Remarks", "Height", "Sill", "Mark"];

impl Interactive for OpeningNote {
    fn name(&self) -> &'static str {
        CMD
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let k = self.typed.len();
        let (Some(_), Some(asked), Some(current)) = (self.at, ASKED.get(k), self.current.get(k)) else {
            return Prompt::new("Pick a door or window", Accept::POINT);
        };
        let p = Prompt::new(*asked, Accept::TEXT);
        if current.is_empty() { p } else { p.default(current.clone()) }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let Some(plan) = edited_view(s) else {
            s.echo("OPENINGNOTE needs a plan: open one from the Views palette or with EDITVIEW.");
            return Ok(Step::Done);
        };
        if let Err(why) = refused(&read_document(s.doc()?).map_err(other)?, plan) {
            s.echo(why);
            return Ok(Step::Done);
        }
        self.plan = Some(plan);
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(plan) = self.plan else { return Ok(Step::Done) };
        let Some(at) = self.at else {
            match i {
                Input::Point(q) => self.take(s, plan, Point2 { x: q.x, y: q.y })?,
                Input::Enter => return Ok(Step::Done),
                _ => {}
            }
            return Ok(Step::Continue);
        };
        let answer = match i {
            Input::Enter => Value::Null,
            Input::Text(t) | Input::Keyword(t) if t.trim().is_empty() => Value::Null,
            Input::Text(t) | Input::Keyword(t) => json!(t),
            _ => return Ok(Step::Continue),
        };
        let checked = match ASKED.get(self.typed.len()) {
            Some(&"Height") => size_param(&json!({ "height": answer }), "height"),
            Some(&"Sill") => size_param(&json!({ "sill": answer }), "sill"),
            _ => Ok(None),
        };
        if let Err(e) = checked {
            s.echo(e.to_string());
            return Ok(Step::Continue);
        }
        self.typed.push(answer);
        let [type_mark, remarks, height, sill, mark] = self.typed.as_slice() else { return Ok(Step::Continue) };
        let params = json!({ "viewId": plan.0, "at": {"x": at.x, "y": at.y}, "type": type_mark, "remarks": remarks,
            "height": height, "sill": sill, "mark": mark });
        if let Err(e) = openingnote(s, &params) {
            // A refused mark is asked again; what was typed before it stands.
            s.echo(e.to_string());
            self.typed.pop();
            return Ok(Step::Continue);
        }
        Ok(Step::Done)
    }
}

impl OpeningNote {
    /// Takes the opening at `at`, or says why not and asks again.
    fn take(&mut self, s: &mut Session, plan: Id, at: Point2) -> Result<()> {
        let taken = {
            let p = DrawingProject::new(s.doc()?).map_err(other)?;
            pick(&p, plan, at).map(|(found, own)| {
                let Some(r) = row_of(&p, &found, own) else { return Default::default() };
                // A typed size as typed, a drawn one as the schedule prints it.
                let size = |drawn: Option<f64>, typed: Option<f64>| drawn.map(mm).or_else(|| typed.map(|v| v.to_string())).unwrap_or_default();
                let (height, sill) = (size(r.height, r.typed_height), size(r.sill, r.typed_sill));
                [r.type_mark.unwrap_or_default(), r.remarks.unwrap_or_default(), height, sill, r.mark]
            })
        };
        match taken {
            Ok(current) => (self.at, self.current) = (Some(at), current),
            Err(why) => s.echo(why),
        }
        Ok(())
    }
}

pub(crate) fn openingnote_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::<OpeningNote>::default())
}

/// The opening of `new` that `old`'s `i`th became: the one of the same opening entities. Entities
/// spanning several gaps give several: the one as far along the plan's bridges, else the nearest.
fn again<'a>(old: &[Opening], i: usize, new: &'a [Opening]) -> Option<&'a Opening> {
    let was = old.get(i)?;
    let of: Vec<&Opening> = new.iter().filter(|o| o.ids == was.ids).collect();
    let twins = old.iter().filter(|o| o.ids == was.ids).count();
    if twins == of.len() {
        return of.get(old.iter().take(i).filter(|o| o.ids == was.ids).count()).copied();
    }
    of.into_iter().min_by(|a, b| dist2(a.mark.at, was.mark.at).total_cmp(&dist2(b.mark.at, was.mark.at)))
}

/// Every record whose opening moved between `before` and `now`: its index, and the new midpoint.
fn moved(before: &Drawing, now: &Drawing, was: &LambDocument, doc: &LambDocument) -> std::result::Result<Vec<(usize, Point2)>, String> {
    let mut plans: Vec<Id> = doc.opening_records.iter().map(|r| r.plan).collect();
    plans.sort();
    plans.dedup();
    plans.retain(|plan| block_token(before, *plan) != block_token(now, *plan));
    if plans.is_empty() {
        return Ok(Vec::new());
    }
    let b = DrawingProject::new(before).map_err(|e| e.to_string())?;
    let n = DrawingProject::new(now).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for plan in plans {
        let (old, new) = (openings_in(&b, plan), openings_in(&n, plan));
        for (i, r) in matched(&was.opening_records, plan, &old) {
            let (Some(from), Some(to), Some(record)) = (old.get(i), again(&old, i, &new), was.opening_records.get(r)) else { continue };
            // A record the command itself wrote is where it belongs.
            let Some(k) = doc.opening_records.iter().position(|now| now.id == record.id && now.at == record.at) else { continue };
            if dist2(from.mark.at, to.mark.at) > TOLERANCE.coincidence_mm {
                out.push((k, to.mark.at));
            }
        }
    }
    Ok(out)
}

/// The after-command observer: moves each record with its opening (module doc). Writes back only
/// when one moved; an error is echoed, never raised.
pub fn opening_note_observer(s: &mut Session, before: &Arc<Drawing>) {
    let noted = |d: &Drawing| d.ext.get(EXT_KEY).is_some_and(|v| v.get("openingRecords").is_some());
    let Ok(now) = s.doc() else { return };
    if !noted(before) || !noted(now) {
        return;
    }
    let follow = || -> std::result::Result<Option<Drawing>, String> {
        let (was, mut doc) = (read_document(before).map_err(|e| e.to_string())?, read_document(now).map_err(|e| e.to_string())?);
        let moves = moved(before, now, &was, &doc)?;
        if moves.is_empty() {
            return Ok(None);
        }
        for (k, at) in moves {
            if let Some(r) = doc.opening_records.get_mut(k) {
                r.at = at;
            }
        }
        let mut after = now.clone();
        write_document(&mut after, &doc).map_err(|e| e.to_string())?;
        Ok(Some(after))
    };
    match follow() {
        Ok(None) => {}
        Ok(Some(after)) => {
            if let Ok(d) = s.doc_mut() {
                *d = after;
            }
        }
        Err(e) => s.echo(format!("LAMB opening notes: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::settled;
    use crate::annotations::tests::mark_texts;
    use crate::schedule::tests::{
        door_section_through, door_south, elevation, erase_view, jambs_in_elevation, opening, opening_cells, project, walls, window_south,
    };
    use crate::schedule::{DEFAULT_LAYOUT, OPENING_TITLE, elevation_marks, opening_rows, titled_on};
    use crate::schema::view_block_name;
    use cadcraft_geom::Vec2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    fn note(s: &mut Session, x: f64, y: f64, texts: Value) -> Result<Value> {
        let mut p = json!({ "at": {"x": x, "y": y} });
        for key in ["type", "remarks", "height", "sill", "mark"] {
            p[key] = texts[key].clone();
        }
        s.execute(CMD, &p)
    }

    fn table(s: &Session) -> T<Vec<Vec<String>>> {
        let (_, t) = titled_on(s.doc()?, DEFAULT_LAYOUT, OPENING_TITLE).ok_or("no schedule")?;
        Ok(t.cells.iter().skip(1).map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())
    }

    /// Each row's mark, width, type and remarks.
    fn shown(s: &Session) -> T<Vec<(String, f64, String, String)>> {
        let one = |r: OpeningRow| (r.mark, r.width.round(), r.type_mark.unwrap_or_default(), r.remarks.unwrap_or_default());
        Ok(opening_rows(s.doc()?).into_iter().map(one).collect())
    }

    fn row(mark: &str, width: f64, type_mark: &str, remarks: &str) -> (String, f64, String, String) {
        (mark.into(), width, type_mark.into(), remarks.into())
    }

    /// A row's Height and Sill cells.
    fn size(height: &str, sill: &str) -> (String, String) {
        (height.into(), sill.into())
    }

    fn all(s: &Session, plan: Id) -> T<Vec<String>> {
        Ok(s.doc()?.block(&view_block_name(plan)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect())
    }

    /// A room with a 1000 wide window in the south wall and a 900 wide one, further west, in the north.
    fn two_windows() -> T<(Session, Id)> {
        let (mut s, plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), Some((1000.0, 1900.0)))?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        opening(&mut s, "WINDOW", (1000.0, 3900.0), (1900.0, 3900.0))?;
        Ok((s, plan))
    }

    #[test]
    fn type_and_remarks_show_in_the_schedule_and_survive_a_dxf_round_trip() -> R {
        let (mut s, _plan) = two_windows()?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(table(&s)?[0], ["Mark", "Type", "Level", "Width", "Height", "Sill", "Jamb detail"], "nothing typed, nothing added");
        let r = note(&mut s, 2600.0, 50.0, json!({ "type": " A1 ", "remarks": "Obscure glass", "height": "2100.5" }))?;
        assert_eq!((&r["mark"], &r["type"], &r["remarks"], &r["typedMark"]), (&json!("W02"), &json!("A1"), &json!("Obscure glass"), &Value::Null));
        s.execute("sheetset", &json!({}))?;
        let t = table(&s)?;
        assert_eq!(t[0], ["Mark", "Kind", "Type", "Level", "Width", "Height", "Sill", "Jamb detail", "Remarks"]);
        assert_eq!((t[1][0].as_str(), t[1][2].as_str(), t[1][8].as_str()), ("W01", "—", "—"));
        assert_eq!((t[2][0].as_str(), t[2][1].as_str(), t[2][2].as_str(), t[2][8].as_str()), ("W02", "Window", "A1", "Obscure glass"));
        let r = s.execute("openingschedule", &json!({}))?;
        assert_eq!((&r["rows"][0]["typeMark"], &r["rows"][0]["remarks"]), (&Value::Null, &Value::Null), "{r}");
        assert_eq!(
            (&r["rows"][1]["type"], &r["rows"][1]["typeMark"], &r["rows"][1]["remarks"]),
            (&json!("Window"), &json!("A1"), &json!("Obscure glass"))
        );

        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert!(settled(&back)?);
        assert_eq!(read_document(&back)?.opening_records, read_document(s.doc()?)?.opening_records);
        assert_eq!(read_document(&back)?.opening_records.first().map(|r| (r.height, r.sill)), Some((Some(2100.5), None)));
        assert_eq!(opening_rows(&back), opening_rows(s.doc()?));
        Ok(())
    }

    #[test]
    fn typed_sizes_show_until_a_section_draws_them_and_again_once_it_is_erased() -> R {
        let (mut s, plan) = door_south()?;
        let r = note(&mut s, 2500.0, 100.0, json!({ "height": "2100" }))?;
        assert_eq!((&r["height"], &r["sill"], &r["type"]), (&json!(2100.0), &Value::Null, &Value::Null));
        assert_eq!(r["message"], "Door D01: type —, remarks —, height 2100, sill —", "a door's sill is not filled in");
        assert_eq!(opening_cells(&s)?, [size("2100", "—")]);
        note(&mut s, 2500.0, 100.0, json!({ "sill": 0 }))?;
        assert_eq!(opening_cells(&s)?, [size("2100", "0")]);
        let r = s.execute("openingschedule", &json!({}))?;
        assert_eq!((&r["rows"][0]["height"], &r["rows"][0]["sill"]), (&json!(2100.0), &json!(0.0)));
        let t = table(&s)?;
        assert_eq!(t[0], ["Mark", "Type", "Level", "Width", "Height", "Sill", "Jamb detail"], "sizes alone add no columns");
        assert_eq!((t[1][4].as_str(), t[1][5].as_str()), ("2100", "0"));

        let sec = door_section_through(&mut s, plan, 2032.0, 3000.0, None)?;
        assert_eq!(opening_cells(&s)?, [size("2032", "0")], "the drawn one wins");
        let n = undo_len(&s)?;
        let r = note(&mut s, 2500.0, 100.0, json!({}))?;
        assert_eq!((&r["height"], undo_len(&s)?), (&json!(2100.0), n), "still stored");
        let message = r["message"].as_str().ok_or("no message")?;
        assert!(message.contains("Height 2032 is drawn; the typed 2100 is not used"), "{message}");
        erase_view(&mut s, sec, false)?;
        assert_eq!(opening_cells(&s)?, [size("2100", "0")]);
        Ok(())
    }

    #[test]
    fn undo_and_a_dash_take_typed_sizes_away_and_other_sizes_are_refused() -> R {
        let (mut s, _plan) = door_south()?;
        let n = undo_len(&s)?;
        for bad in [json!(0), json!("0"), json!(-5), json!("-5"), json!("abc"), json!(true)] {
            assert!(note(&mut s, 2500.0, 100.0, json!({ "type": "A1", "height": bad })).is_err(), "height {bad}");
        }
        for bad in [json!(-1), json!("-1"), json!("abc")] {
            assert!(note(&mut s, 2500.0, 100.0, json!({ "type": "A1", "sill": bad })).is_err(), "sill {bad}");
        }
        assert_eq!((undo_len(&s)?, read_document(s.doc()?)?.opening_records.len()), (n, 0), "nothing changed");

        note(&mut s, 2500.0, 100.0, json!({ "height": 2100, "sill": "0" }))?;
        assert_eq!((undo_len(&s)?, opening_cells(&s)?), (n + 1, vec![size("2100", "0")]));
        s.undo()?;
        assert_eq!(opening_cells(&s)?, [size("—", "—")]);
        s.redo()?;
        note(&mut s, 2500.0, 100.0, json!({ "height": "-" }))?;
        assert_eq!(opening_cells(&s)?, [size("—", "0")]);
        note(&mut s, 2500.0, 100.0, json!({ "sill": "-" }))?;
        assert!(read_document(s.doc()?)?.opening_records.is_empty(), "nothing typed is left");
        Ok(())
    }

    #[test]
    fn the_3d_links_and_elevation_marks_are_the_same_with_typed_sizes() -> R {
        // Jambs whose sills disagree: linked, and still unread.
        let (mut s, _, south) = jambs_in_elevation(&[(2000.0, 900.0, 2100.0), (3000.0, 1000.0, 2100.0)])?;
        assert_eq!(opening_cells(&s)?, [size("—", "—")]);
        let (scene, links) = (crate::scene::scene(s.doc()?)?, read_document(s.doc()?)?.links);
        let (marks, texts) = (elevation_marks(s.doc()?), mark_texts(&s, south)?);
        assert!(!scene.meshes.is_empty() && !links.is_empty() && marks.len() == 1);
        // Drawn, these would put the mark at 700 + 2000 / 2 = 1700, not at 1200.
        note(&mut s, 2500.0, 100.0, json!({ "height": 2000, "sill": 700 }))?;
        assert_eq!(opening_cells(&s)?, [size("2000", "700")]);
        assert_eq!(crate::scene::scene(s.doc()?)?, scene);
        assert_eq!(read_document(s.doc()?)?.links, links);
        assert_eq!((elevation_marks(s.doc()?), mark_texts(&s, south)?), (marks, texts));
        Ok(())
    }

    #[test]
    fn a_note_from_before_the_sizes_reads_and_writes_unchanged() -> R {
        let old = json!({ "id": Id(7), "plan": Id(1), "at": {"x": 2500.0, "y": 100.0}, "type": "A1" });
        let record: OpeningRecord = serde_json::from_value(old.clone())?;
        assert_eq!((record.height, record.sill), (None, None));
        assert_eq!(serde_json::to_value(&record)?, old);
        Ok(())
    }

    #[test]
    fn a_typed_mark_shows_everywhere_computed_ones_go_round_it_and_a_second_is_refused() -> R {
        let (mut s, plan) = two_windows()?;
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let marks = |s: &Session, view: Id| -> T<Vec<String>> {
            let mut m: Vec<String> = mark_texts(s, view)?.into_iter().map(|(m, ..)| m).collect();
            m.sort();
            Ok(m)
        };
        assert_eq!((marks(&s, plan)?, marks(&s, south)?), (vec!["W01".to_owned(), "W02".to_owned()], vec!["W02".to_owned()]));

        note(&mut s, 2500.0, 100.0, json!({ "mark": "W01" }))?;
        assert_eq!(shown(&s)?, [row("W02", 900.0, "", ""), row("W01", 1000.0, "", "")], "the computed mark goes round the typed one");
        assert_eq!(marks(&s, south)?, ["W01"]);
        note(&mut s, 2500.0, 100.0, json!({ "mark": "W07" }))?;
        assert_eq!((marks(&s, plan)?, marks(&s, south)?), (vec!["W01".to_owned(), "W07".to_owned()], vec!["W07".to_owned()]));
        s.execute("openingschedule", &json!({}))?;
        assert_eq!(
            table(&s)?.iter().map(|r| (r.len(), r[0].clone())).collect::<Vec<_>>(),
            [(7, "Mark".into()), (7, "W01".into()), (7, "W07".into())]
        );

        let n = undo_len(&s)?;
        let e = note(&mut s, 1450.0, 3900.0, json!({ "mark": "w07" })).err().ok_or("refused")?.to_string();
        assert!(e.contains("w07 is already the mark of the window at 2500,100"), "{e}");
        note(&mut s, 2500.0, 100.0, json!({ "mark": "W07" }))?;
        assert_eq!(undo_len(&s)?, n, "refused, or typed as it stands");
        Ok(())
    }

    #[test]
    fn two_openings_with_one_typed_mark_still_show_two_marks() -> R {
        let (mut s, _plan) = two_windows()?;
        note(&mut s, 2500.0, 100.0, json!({ "mark": "W07" }))?;
        note(&mut s, 1450.0, 3900.0, json!({ "mark": "W08" }))?;
        let mut d = s.doc()?.clone();
        let mut doc = read_document(&d)?;
        doc.opening_records.iter_mut().for_each(|r| r.mark = "W07".into());
        write_document(&mut d, &doc)?;
        assert_eq!(opening_rows(&d).into_iter().map(|r| r.mark).collect::<Vec<_>>(), ["W07", "W01"]);
        Ok(())
    }

    #[test]
    fn a_record_follows_its_opening_through_a_move_and_a_stretch() -> R {
        let (mut s, plan) = window_south()?;
        note(&mut s, 2500.0, 100.0, json!({ "type": "A1", "mark": "W07" }))?;
        let at = |s: &Session| -> T<Point2> { Ok(read_document(s.doc()?)?.opening_records.first().ok_or("no record")?.at) };
        let n = undo_len(&s)?;
        let handles = all(&s, plan)?;
        s.execute("move", &json!({ "handles": handles, "delta": [9000, 500] }))?;
        assert_eq!((shown(&s)?, undo_len(&s)?), (vec![row("W07", 1000.0, "A1", "")], n + 1));
        assert!(dist2(at(&s)?, Point2 { x: 11500.0, y: 600.0 }) < 1e-6, "{:?}", at(&s)?);
        assert_eq!(mark_texts(&s, plan)?.len(), 1);
        s.undo()?;
        assert_eq!((shown(&s)?, at(&s)?.x), (vec![row("W07", 1000.0, "A1", "")], 2500.0));

        s.execute("stretch", &json!({ "window": [[2900, -500], [5500, 4500]], "delta": [2400, 0] }))?;
        assert_eq!((shown(&s)?, at(&s)?.x), (vec![row("W07", 3400.0, "A1", "")], 3700.0));
        Ok(())
    }

    #[test]
    fn a_record_stays_when_an_opening_comes_before_its_own_and_hides_while_its_own_is_gone() -> R {
        let (mut s, plan) = project()?;
        walls(&mut s, (2000.0, 3000.0), Some((1000.0, 1900.0)))?;
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        let window = all(&s, plan)?.pop().ok_or("no window")?;
        note(&mut s, 2500.0, 100.0, json!({ "type": "A1" }))?;
        opening(&mut s, "WINDOW", (1000.0, 3900.0), (1900.0, 3900.0))?;
        assert_eq!(shown(&s)?, [row("W01", 900.0, "", ""), row("W02", 1000.0, "A1", "")]);
        s.execute("erase", &json!({ "handles": [window] }))?;
        assert_eq!(shown(&s)?, [row("W01", 900.0, "", "")]);
        assert_eq!(read_document(s.doc()?)?.opening_records.len(), 1, "kept, not shown");
        opening(&mut s, "WINDOW", (2000.0, 100.0), (3000.0, 100.0))?;
        assert_eq!(shown(&s)?, [row("W01", 900.0, "", ""), row("W02", 1000.0, "A1", "")]);
        Ok(())
    }

    /// One line drawn through both gaps of a wall: the two openings have the same entities.
    #[test]
    fn openings_sharing_a_line_keep_their_own_records_when_moved_past_each_other() -> R {
        let (mut s, plan) = project()?;
        crate::schedule::tests::layer(&mut s, "WALL-EXT")?;
        for x in [0.0, 2000.0, 4000.0] {
            s.execute("pline", &json!({ "vertices": [[x, 0], [x + 1000.0, 0], [x + 1000.0, 200], [x, 200], [x, 0]] }))?;
        }
        opening(&mut s, "WINDOW", (1000.0, 100.0), (4000.0, 100.0))?;
        note(&mut s, 1500.0, 100.0, json!({ "type": "Left" }))?;
        note(&mut s, 3500.0, 100.0, json!({ "type": "Right" }))?;
        let want = [row("W01", 1000.0, "Left", ""), row("W02", 1000.0, "Right", "")];
        assert_eq!(shown(&s)?, want);
        let handles = all(&s, plan)?;
        s.execute("move", &json!({ "handles": handles, "delta": [2000, 0] }))?;
        assert_eq!(shown(&s)?, want);
        Ok(())
    }

    #[test]
    fn picks_off_an_opening_and_plans_without_a_level_are_refused() -> R {
        let (mut s, plan) = window_south()?;
        let n = undo_len(&s)?;
        // Half the width plus the wall's 200: 700 from the midpoint.
        for x in [1790.0, 3210.0] {
            let e = note(&mut s, x, 100.0, json!({ "type": "A1" })).err().ok_or("refused")?.to_string();
            assert!(e.contains("No door or window there"), "{e}");
        }
        assert!(note(&mut s, 2500.0, 100.0, json!({ "type": 7 })).is_err());
        assert_eq!(undo_len(&s)?, n);
        note(&mut s, 3190.0, 100.0, json!({ "type": "A1" }))?;
        assert_eq!(undo_len(&s)?, n + 1);

        let floating = s.execute("newplan", &json!({ "name": "Loose" }))?["viewId"].clone();
        let e = s.execute(CMD, &json!({ "viewId": floating, "at": {"x": 0, "y": 0} })).err().ok_or("refused")?.to_string();
        assert!(e.contains("Loose is floating"), "{e}");
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        let e = s.execute(CMD, &json!({ "viewId": south.0, "at": {"x": 0, "y": 0} })).err().ok_or("refused")?.to_string();
        assert!(e.contains("noted in plan views"), "{e}");
        Ok(())
    }

    #[test]
    fn the_prompts_show_what_stands_enter_keeps_it_and_a_dash_clears_it() -> R {
        let (mut s, _plan) = two_windows()?;
        note(&mut s, 1450.0, 3900.0, json!({ "mark": "W09" }))?;
        let asked = |s: &Session| s.current_prompt().map(|p| (p.message, p.default));
        let at = |message: &str, default: Option<&str>| Some((message.to_owned(), default.map(str::to_owned)));
        let n = undo_len(&s)?;
        s.start("onote")?;
        assert_eq!(asked(&s), at("Pick a door or window", None));
        s.input(Input::Point(Vec2::new(2500.0, 2000.0)))?;
        assert_eq!(asked(&s), at("Pick a door or window", None), "nothing there: asked again");
        s.input(Input::Point(Vec2::new(2500.0, 100.0)))?;
        assert_eq!(asked(&s), at("Type", None));
        s.input(Input::Text("A1".into()))?;
        assert_eq!(asked(&s), at("Remarks", None));
        s.input(Input::Text("Obscure glass".into()))?;
        assert_eq!(asked(&s), at("Height", None));
        for refused in ["abc", "0", "-5"] {
            s.input(Input::Text(refused.into()))?;
            assert_eq!(asked(&s), at("Height", None), "{refused}: asked again");
        }
        s.input(Input::Text("2100".into()))?;
        assert_eq!(asked(&s), at("Sill", None));
        s.input(Input::Text("-5".into()))?;
        assert_eq!(asked(&s), at("Sill", None), "asked again");
        s.input(Input::Text("0".into()))?;
        assert_eq!(asked(&s), at("Mark", Some("W01")));
        s.input(Input::Text("W09".into()))?;
        assert_eq!(asked(&s), at("Mark", Some("W01")), "taken: asked again");
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), None);
        assert_eq!(shown(&s)?, [row("W09", 900.0, "", ""), row("W01", 1000.0, "A1", "Obscure glass")]);
        assert_eq!(read_document(s.doc()?)?.opening_records.last().map(|r| r.mark.clone()).as_deref(), Some(""), "the computed mark was not fixed");
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(opening_cells(&s)?, [size("—", "—"), size("2100", "0")]);

        s.start("openingnote")?;
        s.input(Input::Point(Vec2::new(2500.0, 100.0)))?;
        assert_eq!(asked(&s), at("Type", Some("A1")));
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), at("Remarks", Some("Obscure glass")));
        s.input(Input::Text("-".into()))?;
        assert_eq!(asked(&s), at("Height", Some("2100")));
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), at("Sill", Some("0")));
        s.input(Input::Text("-".into()))?;
        s.input(Input::Enter)?;
        assert_eq!(shown(&s)?[1], row("W01", 1000.0, "A1", ""));
        assert_eq!(opening_cells(&s)?, [size("—", "—"), size("2100", "—")], "Enter kept the height");
        note(&mut s, 2500.0, 100.0, json!({ "height": "-" }))?;

        note(&mut s, 2500.0, 100.0, json!({ "type": "-" }))?;
        assert_eq!(read_document(s.doc()?)?.opening_records.len(), 1, "a record with nothing typed is dropped");
        note(&mut s, 1450.0, 3900.0, json!({ "mark": "-" }))?;
        assert_eq!(shown(&s)?, [row("W01", 900.0, "", ""), row("W02", 1000.0, "", "")]);
        s.undo()?;
        assert_eq!(shown(&s)?[0], row("W09", 900.0, "", ""));
        Ok(())
    }
}
