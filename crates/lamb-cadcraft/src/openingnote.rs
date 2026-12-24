//! OPENINGNOTE (LAMB T800): what the drafter types on a door or window — its type, remarks and a
//! mark that no longer renumbers.
//!
//! It is stored, not drawn: an [`OpeningRecord`] on the document — its plan, the opening's plan-local
//! midpoint and the three texts, empty where nothing is typed. A record with all three empty is
//! dropped. [`matched`] says which opening reads which record: on the record's plan, the nearest
//! pair first, no further apart than half the opening's width, one record to one opening. A record
//! whose opening is gone stays and is shown nowhere. [`crate::schedule`] shows the texts: a typed
//! mark wherever the computed one would be, and computed marks skip it.
//!
//! `openingnote {viewId?, at, type?, remarks?, mark?}` (`onote`): `viewId` defaults to the edited
//! plan, which must be placed; `at` is plan-local and takes the nearest opening whose midpoint is
//! within half its width plus its wall's width. An absent or null text keeps what is there; an empty
//! one or a single `-` clears it. A mark typed for another opening is refused (case apart). One undo
//! step, none when nothing changes. Returns `{mark, type, remarks, typedMark, message}`, `mark` being
//! the one shown and the others null when unset. Nothing is ever suggested.
//!
//! [`opening_note_observer`] keeps a record on its opening: when a command moves the opening that read
//! the record before it, found again by its `opening_entity_ids`, the record's point goes to the new
//! midpoint in the same undo step.

use std::collections::HashMap;
use std::sync::Arc;

use cadcraft_doc::Drawing;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::Point2;
use lamb_core::geometry::point::dist2;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{AnyView, Id, Placement};
use serde_json::{Value, json};

use crate::commands::{bad, edited_view, id_value, other, point_param};
use crate::project::DrawingProject;
use crate::schedule::{Opening, block_token, openings, openings_in};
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

/// OPENINGNOTE `{viewId?, at, type?, remarks?, mark?}`. See the module doc.
pub(crate) fn openingnote(s: &mut Session, p: &Value) -> Result<Value> {
    let plan = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other("Edit a plan first (EDITVIEW), or give `viewId`"))?,
        Some(v) => id_value(v).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?,
    };
    let at = point_param(CMD, p, "at")?;
    let (type_mark, remarks, mark) = (text_param(p, "type")?, text_param(p, "remarks")?, text_param(p, "mark")?);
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
    });
    for (field, typed) in [(&mut new.type_mark, type_mark), (&mut new.remarks, remarks), (&mut new.mark, mark)] {
        if let Some(typed) = typed {
            *field = typed;
        }
    }
    let empty = new.type_mark.is_empty() && new.remarks.is_empty() && new.mark.is_empty();
    if old.as_ref().map_or(!empty, |old| *old != new) {
        new.at = opening.mark.at;
        match opening.record {
            Some(r) if empty => {
                doc.opening_records.remove(r);
            }
            Some(r) => {
                if let Some(slot) = doc.opening_records.get_mut(r) {
                    *slot = new.clone();
                }
            }
            None => {
                new.id = Id(d.new_handle().0);
                doc.opening_records.push(new.clone());
            }
        }
        write_document(&mut d, &doc).map_err(other)?;
        *s.doc_mut()? = d;
    }
    // The mark shown now: clearing a typed one gives the computed one back.
    let p = DrawingProject::new(s.doc()?).map_err(other)?;
    let shown = openings(&p).get(own).map(|o| o.mark.mark.clone()).unwrap_or_default();
    let text = |t: &str| if t.is_empty() { "—".to_owned() } else { t.to_owned() };
    let message = format!("{} {shown}: type {}, remarks {}", if opening.door { "Door" } else { "Window" }, text(&new.type_mark), text(&new.remarks));
    s.echo(message.clone());
    Ok(json!({
        "mark": shown,
        "type": unset(&new.type_mark),
        "remarks": unset(&new.remarks),
        "typedMark": unset(&new.mark),
        "message": message,
    }))
}

/// OPENINGNOTE's interactive form, in the edited plan: `Pick a door or window`, then `Type`,
/// `Remarks` and `Mark`, each showing what stands. Enter keeps it, `-` clears it.
#[derive(Default)]
struct OpeningNote {
    plan: Option<Id>,
    at: Option<Point2>,
    /// What stands for each of the three prompts.
    current: [String; 3],
    /// The answers so far; null keeps.
    typed: Vec<Value>,
}

const ASKED: [&str; 3] = ["Type", "Remarks", "Mark"];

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
        self.typed.push(match i {
            Input::Enter => Value::Null,
            Input::Text(t) | Input::Keyword(t) if t.trim().is_empty() => Value::Null,
            Input::Text(t) | Input::Keyword(t) => json!(t),
            _ => return Ok(Step::Continue),
        });
        let [type_mark, remarks, mark] = self.typed.as_slice() else { return Ok(Step::Continue) };
        let params = json!({ "viewId": plan.0, "at": {"x": at.x, "y": at.y}, "type": type_mark, "remarks": remarks, "mark": mark });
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
                let Some(o) = found.get(own) else { return Default::default() };
                let record = o.record.and_then(|r| p.document().opening_records.get(r));
                let (type_mark, remarks) = record.map(|r| (r.type_mark.clone(), r.remarks.clone())).unwrap_or_default();
                [type_mark, remarks, o.mark.mark.clone()]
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
    use crate::schedule::tests::{elevation, opening, project, walls, window_south};
    use crate::schedule::{DEFAULT_LAYOUT, OPENING_TITLE, OpeningRow, opening_rows, titled_on};
    use crate::schema::view_block_name;
    use cadcraft_geom::Vec2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    fn note(s: &mut Session, x: f64, y: f64, texts: Value) -> Result<Value> {
        let mut p = json!({ "at": {"x": x, "y": y} });
        for key in ["type", "remarks", "mark"] {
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
        let r = note(&mut s, 2600.0, 50.0, json!({ "type": " A1 ", "remarks": "Obscure glass" }))?;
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
        assert_eq!(opening_rows(&back), opening_rows(s.doc()?));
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
        assert_eq!(asked(&s), at("Mark", Some("W01")));
        s.input(Input::Text("W09".into()))?;
        assert_eq!(asked(&s), at("Mark", Some("W01")), "taken: asked again");
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), None);
        assert_eq!(shown(&s)?, [row("W09", 900.0, "", ""), row("W01", 1000.0, "A1", "Obscure glass")]);
        assert_eq!(read_document(s.doc()?)?.opening_records.last().map(|r| r.mark.clone()).as_deref(), Some(""), "the computed mark was not fixed");
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");

        s.start("openingnote")?;
        s.input(Input::Point(Vec2::new(2500.0, 100.0)))?;
        assert_eq!(asked(&s), at("Type", Some("A1")));
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), at("Remarks", Some("Obscure glass")));
        s.input(Input::Text("-".into()))?;
        s.input(Input::Enter)?;
        assert_eq!(shown(&s)?[1], row("W01", 1000.0, "A1", ""));

        note(&mut s, 2500.0, 100.0, json!({ "type": "-" }))?;
        assert_eq!(read_document(s.doc()?)?.opening_records.len(), 1, "a record with nothing typed is dropped");
        note(&mut s, 1450.0, 3900.0, json!({ "mark": "-" }))?;
        assert_eq!(shown(&s)?, [row("W01", 900.0, "", ""), row("W02", 1000.0, "", "")]);
        s.undo()?;
        assert_eq!(shown(&s)?[0], row("W09", 900.0, "", ""));
        Ok(())
    }
}
