//! SETCHECK (LAMB T805): `setcheck {}` (`scheck`) lists what is missing or wrong in the sheet set
//! before it is printed and changes nothing. It returns `{findings: [{kind, sheet?, viewId?, text}],
//! reviewIssues, message}`, the message a line per finding, or `The sheet set is complete`.
//!
//! The findings, in this order, and by sheet tab order then document order within each:
//!
//! 1. `notOnSheet`: a placed plan (a ceiling plan once it has walls to show or something drawn in it), a drawn placed elevation or section, or an assigned detail that no
//!    sheet shows;
//! 2. `lostView`: a set sheet's viewport whose view is gone or not placed; `emptySheet`: a set sheet
//!    with nothing on it but its generated border and title strip; `lostCeiling`: a ceiling plan, on a sheet
//!    or not, whose ceiling line is gone or no longer level (LAMB T873);
//! 3. `noReference`: a section mark, elevation mark or detail bubble on a set sheet whose view is on
//!    no sheet. An enlarged area's box exists only with the sheet it names, so it always has one;
//! 4. `outOfDate`: a table SHEETSET writes that does not read as SHEETSET would write it now, or that
//!    is not there. Only the text counts, a continued table as its parts joined. SHEETSET leaves a
//!    table with nothing left to list as it was, so that is no finding;
//! 5. `roomSpace`: a room in no closed space; `roomNumber`: rooms sharing a number; `openingSize`: an
//!    opening on a sheeted plan that shows no height or sill, drawn or typed, and why ([`schedule::unread`], LAMB T831);
//! 6. `unframed`: the walls of a placed plan with an edge tag that no detail is laid on, a line for each
//!    width and reason, a wall counted in pieces between its junctions and openings (LAMB T845);
//! 7. `proposedLines`: a sheeted view's unaccepted AI lines;
//! 8. `titleStrip`: the empty ones among project name, address, drawn by and date.
//!
//! More than [`MAX_LINES`] of one kind on one sheet (or in one view on no sheet) are one line with
//! their count. What RESOLVE lists is only counted, in a last line.

use std::collections::HashMap;

use cadcraft_doc::{Drawing, EntityKind, Table};
use cadcraft_engine::{Result, Session};
use lamb_core::derivation::detail_tags::{RunClass, RunDetail, run_classes};
use lamb_core::derivation::markers::compute_cut_lines_for_view;
use lamb_core::derivation::walls::WallRun;
use lamb_core::geometry::Point2;
use lamb_core::model::{AnyView, Id, Placement};
use serde_json::{Value, json};

use crate::annotations::{is_elevation, signed_mm};
use crate::assembly::assembly_lines;
use crate::ceilingplan::line_stands;
use crate::commands::other;
use crate::detailtags::{graph_and_sides, resolve_view_details, tags_in};
use crate::lot::site_lot;
use crate::outside::is_partition;
use crate::project::DrawingProject;
use crate::schema::{LambDocument, read_document, read_entity_data, view_block_name};
use crate::sheets::{ceiling_shown, is_enlarged, numbered_viewports, sheet_refs, view_drawn, view_placed};
use crate::sheetset::{LIST_SHEET, LIST_TITLE, list_table, proposed_by_view, set_sheets};
use crate::titleblock::{NOTES_TITLE, frame_of, notes_table};
use crate::walltypes::run_length;
use crate::{bom, detailsheets, floorareas, longtable, rooms, schedule, walltypes};

/// The most findings of one kind on one sheet or view that get a line each.
const MAX_LINES: usize = 10;

/// One thing missing or wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finding {
    pub kind: &'static str,
    pub sheet: Option<String>,
    pub view: Option<Id>,
    pub text: String,
    /// What many of them are called, after their count.
    many: &'static str,
}

impl Finding {
    fn json(&self) -> Value {
        let mut v = json!({ "kind": self.kind, "text": self.text });
        if let Some(sheet) = &self.sheet {
            v["sheet"] = json!(sheet);
        }
        if let Some(view) = self.view {
            v["viewId"] = json!(view.0);
        }
        v
    }
}

/// `a`, `a and b`, `a, b and c`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Whether `run` is the space between two walls, a closet or a narrow passage no wider than a wall may
/// be: each of its faces is also a face of a thinner run of `runs`.
fn between_walls(run: &WallRun, runs: &[WallRun]) -> bool {
    run.faces.iter().all(|f| {
        runs.iter().any(|o| {
            o.width < run.width && o.faces.iter().any(|g| g.from.entity_id == f.from.entity_id && g.from.segment_index == f.from.segment_index)
        })
    })
}

/// What the checks share.
struct Checker<'a> {
    d: &'a Drawing,
    doc: LambDocument,
    /// The set sheets in tab order.
    sheets: Vec<String>,
    /// Each view's sheet reference.
    refs: Vec<(Id, usize, String)>,
    /// Each view on a set sheet, in tab order then as numbered there, and whether it is enlarged.
    shown: Vec<(String, Id, bool)>,
    found: Vec<Finding>,
}

impl<'a> Checker<'a> {
    fn new(d: &'a Drawing) -> Result<Self> {
        let doc = read_document(d).map_err(other)?;
        let blocks: Vec<(Id, String)> = doc.views.iter().map(|v| (v.id(), view_block_name(v.id()))).collect();
        let sheets = set_sheets(d);
        let mut shown: Vec<(usize, String, Id, bool)> = numbered_viewports(d, &blocks)
            .into_iter()
            .filter_map(|(view, _, layout, h)| Some((sheets.iter().position(|n| *n == layout)?, layout, view, is_enlarged(d, h))))
            .collect();
        shown.sort_by_key(|(tab, ..)| *tab); // stable: as numbered on a sheet
        let shown = shown.into_iter().map(|(_, layout, view, enlarged)| (layout, view, enlarged)).collect();
        Ok(Self { d, refs: sheet_refs(d, &blocks), doc, sheets, shown, found: Vec::new() })
    }

    fn add(&mut self, kind: &'static str, sheet: Option<String>, view: Option<Id>, text: String, many: &'static str) {
        self.found.push(Finding { kind, sheet, view, text, many });
    }

    fn name(&self, view: Id) -> String {
        self.doc.views.iter().find(|v| v.id() == view).map_or_else(|| format!("view {}", view.0), |v| v.name().to_owned())
    }

    fn referenced(&self, view: Id) -> bool {
        self.refs.iter().any(|(v, _, _)| *v == view)
    }

    /// The first set sheet showing `view`.
    fn sheet_of(&self, view: Id) -> Option<String> {
        self.shown.iter().find(|(_, v, _)| *v == view).map(|(sheet, ..)| sheet.clone())
    }

    /// Where `sheet` comes in the set; one not in it, or none, after them all.
    fn tab(&self, sheet: Option<&str>) -> usize {
        sheet.and_then(|s| self.sheets.iter().position(|n| n == s)).unwrap_or(usize::MAX)
    }

    fn views_on_no_sheet(&mut self) {
        let wanted: Vec<Id> = self
            .doc
            .views
            .iter()
            .filter(|v| match v {
                AnyView::Plan(p) => p.placement.is_some() && (!self.doc.is_ceiling_plan(p.id) || ceiling_shown(self.d, p.id)),
                AnyView::Vertical(x) => x.placement.is_some() && view_drawn(self.d, x.id),
                AnyView::Detail(_) => false,
            })
            .map(AnyView::id)
            .chain(detailsheets::assigned_details(self.d))
            .collect();
        for view in wanted {
            if !self.referenced(view) {
                let text = format!("{} is on no sheet", self.name(view));
                self.add("notOnSheet", None, Some(view), text, "views are on no sheet");
            }
        }
    }

    fn sheets_showing_nothing(&mut self) {
        for sheet in self.sheets.clone() {
            let Some(layout) = self.d.layout(&sheet) else { continue };
            let mut filled = false;
            for e in layout.entities.iter() {
                match &e.kind {
                    // Id 1 is the paper itself.
                    EntityKind::Viewport(vp) if vp.id == 1 => {}
                    EntityKind::Viewport(_) => {
                        filled = true;
                        let Some(view) = read_entity_data(&e.common).ok().and_then(|x| x.assembly_of.or(x.view_id)) else { continue };
                        if view_placed(&self.doc, view) {
                            continue;
                        }
                        let text = if self.doc.views.iter().any(|v| v.id() == view) {
                            format!("{sheet} shows {}, which is not placed", self.name(view))
                        } else {
                            format!("{sheet} shows a view that is gone")
                        };
                        self.add("lostView", Some(sheet.clone()), Some(view), text, "viewports show a view that is gone or not placed");
                    }
                    _ => filled |= frame_of(e).is_none(),
                }
            }
            if !filled {
                let text = format!("{sheet} has no viewport and no table");
                self.add("emptySheet", Some(sheet), None, text, "sheets are empty");
            }
        }
    }

    fn lost_ceilings(&mut self) {
        let mut lost: Vec<(Option<String>, Id, String)> = Vec::new();
        for v in &self.doc.views {
            let Some(Placement::Plan { cut_elevation, .. }) = v.placement() else { continue };
            if self.doc.is_ceiling_plan(v.id()) && !line_stands(self.d, &self.doc, v.id()) {
                let at = signed_mm(*cut_elevation);
                let text = format!("{} stands at {at}, where its ceiling was last drawn: tie it to a line with NEWCEILINGPLAN", v.name());
                lost.push((self.sheet_of(v.id()), v.id(), text));
            }
        }
        lost.sort_by_key(|(sheet, ..)| self.tab(sheet.as_deref())); // stable: document order within a sheet
        for (sheet, view, text) in lost {
            self.add("lostCeiling", sheet, Some(view), text, "ceiling plans have lost their ceiling line");
        }
    }

    fn marks_without_a_sheet(&mut self, p: &DrawingProject<'_>) -> Result<()> {
        let mut done: Vec<Id> = Vec::new();
        for (sheet, view, enlarged) in self.shown.clone() {
            if enlarged || done.contains(&view) {
                continue;
            }
            done.push(view);
            let mut marks: Vec<(String, Id)> = Vec::new();
            for c in compute_cut_lines_for_view(p, view).map_err(other)? {
                // A ceiling plan has no elevation markers.
                if self.doc.is_ceiling_plan(view) && is_elevation(p, c.source_view_id) {
                    continue;
                }
                let what = if is_elevation(p, c.source_view_id) { "elevation" } else { "section" };
                marks.push((format!("{what} mark {}", c.name), c.source_view_id));
            }
            for (_, _, tag) in tags_in(self.d, view).map_err(other)? {
                let detail = self.doc.views.iter().find(|v| v.id() == tag.detail_view_id).map_or("?", AnyView::name);
                marks.push((format!("detail bubble {detail}"), tag.detail_view_id));
            }
            for (mark, to) in marks {
                if !self.referenced(to) {
                    let text = format!("{sheet}: {mark} names no sheet");
                    self.add("noReference", Some(sheet.clone()), Some(view), text, "marks name no sheet");
                }
            }
        }
        Ok(())
    }

    fn tables(&mut self, openings: &[schedule::OpeningRow]) -> Result<()> {
        if self.sheets.is_empty() {
            return Ok(());
        }
        let d = self.d;
        let at = Point2 { x: 0.0, y: 0.0 };
        let bom_rows = bom::bom_rows(d);
        let room_rows = rooms::room_rows(d);
        let type_rows = walltypes::wall_type_rows(d);
        let areas = floorareas::floor_areas(d);
        let notes = self.doc.sheet_info.as_ref().map(|i| i.notes.as_slice()).unwrap_or_default();
        // (own sheet, title, what SHEETSET would write, whether it continues on other sheets)
        let tables: [(&str, &str, Option<Table>, bool); 7] = [
            (LIST_SHEET, LIST_TITLE, list_table(d, at)?, false),
            (LIST_SHEET, NOTES_TITLE, notes_table(notes, at), true),
            (bom::DEFAULT_LAYOUT, bom::BOM_TITLE, (!bom_rows.is_empty()).then(|| bom::sized_bom_table(&bom_rows, &self.doc.stock_sizes, at)), true),
            (schedule::DEFAULT_LAYOUT, schedule::OPENING_TITLE, (!openings.is_empty()).then(|| schedule::opening_table(openings, at)), true),
            (rooms::DEFAULT_LAYOUT, rooms::ROOM_TITLE, (!room_rows.is_empty()).then(|| rooms::room_table(&room_rows, at)), true),
            (
                walltypes::DEFAULT_LAYOUT,
                walltypes::WALL_TYPES_TITLE,
                (!type_rows.is_empty()).then(|| walltypes::wall_type_table(&type_rows, at)),
                true,
            ),
            (
                floorareas::DEFAULT_LAYOUT,
                floorareas::FLOOR_AREAS_TITLE,
                (!areas.is_empty()).then(|| floorareas::floor_area_table(&areas, site_lot(d).lot(), at)),
                false,
            ),
        ];
        let mut stale: Vec<(usize, String, String)> = Vec::new();
        for (own, title, want, long) in tables {
            let Some(want) = want else { continue };
            let home = longtable::home_of(d, own, title);
            let home = home.as_str();
            let now = if long { longtable::joined_text(d, home, title) } else { bom::titled_table(d, home, title).map(longtable::text_of) };
            let state = match now {
                None => "missing",
                Some(now) if now != longtable::text_of(&want) => "out of date",
                Some(_) => continue,
            };
            stale.push((self.tab(Some(home)), home.to_owned(), format!("{home} {title} is {state}: run SHEETSET")));
        }
        stale.sort_by_key(|(tab, ..)| *tab);
        for (_, home, text) in stale {
            self.add("outOfDate", Some(home), None, text, "tables are out of date: run SHEETSET");
        }
        Ok(())
    }

    fn rooms(&mut self) {
        let mut tags: Vec<(usize, Option<String>, rooms::RoomTag)> = rooms::room_tags(self.d)
            .into_iter()
            .map(|t| {
                let sheet = self.sheet_of(t.plan);
                (self.tab(sheet.as_deref()), sheet, t)
            })
            .collect();
        tags.sort_by_key(|(tab, ..)| *tab); // stable: document order on a sheet
        for (_, sheet, t) in tags.iter().filter(|(_, _, t)| t.area_m2.is_none()) {
            let text = format!("Room {} {} in {} is in no closed space", t.number, t.name, self.name(t.plan));
            self.add("roomSpace", sheet.clone(), Some(t.plan), text, "rooms are in no closed space");
        }
        let mut seen: Vec<&str> = Vec::new();
        for (_, sheet, t) in &tags {
            let number = t.number.trim();
            if number.is_empty() || seen.contains(&number) {
                continue;
            }
            seen.push(number);
            let same: Vec<&str> = tags.iter().filter(|(_, _, o)| o.number.trim() == number).map(|(_, _, o)| o.name.as_str()).collect();
            if same.len() > 1 {
                let text = format!("Rooms {} have one number, {number}", listed(&same));
                self.add("roomNumber", sheet.clone(), Some(t.plan), text, "room numbers are used more than once");
            }
        }
    }

    /// What follows `has no height or sill` for an opening of `plan`.
    fn why(&self, plan: Id, reason: schedule::Unread) -> String {
        let (elevation, cut_through, role_cut) = match reason {
            schedule::Unread::Inside => return ": no section cuts it".to_owned(),
            schedule::Unread::NotDrawn => return ": no section cuts it and no elevation draws it".to_owned(),
            schedule::Unread::NotLinked { elevation, cut_through, role_cut } => (self.name(elevation), cut_through, role_cut),
        };
        let cut = format!("Cut {} through it with CUTLINE", self.name(plan));
        let role = "ive its lines on the plan the role Cut (SETROLE or LAYERROLE)";
        let what = match (cut_through, role_cut) {
            (false, false) => format!("{cut}, and g{role}"),
            (false, true) => cut,
            (true, false) => format!("G{role}"),
            (true, true) => "Link its side there with LINK".to_owned(),
        };
        format!(": it is drawn on {elevation} but not linked. {what}")
    }

    fn openings(&mut self, p: &DrawingProject<'_>, rows: &[schedule::OpeningRow]) {
        // The rows, the openings and the reasons are in the same order.
        let found = schedule::openings(p);
        let reasons = schedule::unread(p, &found, rows);
        let mut unread: Vec<(usize, String, Id, String)> = rows
            .iter()
            .zip(found.iter().zip(reasons))
            .filter(|(r, _)| r.lacks_size())
            .filter_map(|(r, (o, reason))| {
                let sheet = self.sheet_of(o.mark.plan)?;
                let missing = match r.shown_size() {
                    (Some(_), None) => "sill",
                    (None, Some(_)) => "height",
                    _ => "height or sill",
                };
                let why = reason.map(|w| self.why(o.mark.plan, w)).unwrap_or_default();
                let text = format!("{sheet}: {} {} in {} has no {missing}{why}", r.kind.to_lowercase(), r.mark, self.name(o.mark.plan));
                Some((self.tab(Some(&sheet)), sheet, o.mark.plan, text))
            })
            .collect();
        unread.sort_by_key(|(tab, ..)| *tab);
        for (_, sheet, plan, text) in unread {
            self.add("openingSize", Some(sheet), Some(plan), text, "openings have no height or sill");
        }
    }

    /// The walls no detail is laid on, in each placed plan that has an edge tag.
    fn unframed(&mut self, p: &DrawingProject<'_>) -> Result<()> {
        let mut plans: Vec<(usize, Option<String>, Id)> = Vec::new();
        for v in &self.doc.views {
            let AnyView::Plan(plan) = v else { continue };
            if plan.placement.is_some() && tags_in(self.d, plan.id).map_err(other)?.iter().any(|(_, _, t)| !t.corner) {
                let sheet = self.sheet_of(plan.id);
                plans.push((self.tab(sheet.as_deref()), sheet, plan.id));
            }
        }
        plans.sort_by_key(|(tab, ..)| *tab); // stable: document order on a sheet
        for (_, sheet, plan) in plans {
            let (graph, sides) = graph_and_sides(p, plan);
            let classes = run_classes(&graph, &sides);
            let (details, _) = resolve_view_details(self.d, plan).map_err(other)?;
            let tagged: Vec<RunClass> =
                classes.iter().zip(&details).filter(|(_, r)| matches!(r, RunDetail::Tagged(_) | RunDetail::Conflict)).map(|(c, _)| *c).collect();
            // (class, partition, reason, pieces, mm), in graph order.
            let mut groups: Vec<(RunClass, bool, String, usize, f64)> = Vec::new();
            for r in assembly_lines(self.d, plan).map_err(other)? {
                let (Some(why), Some(class), Some(run)) = (r.skipped, classes.get(r.run), graph.runs.get(r.run)) else { continue };
                if between_walls(run, &graph.runs) {
                    continue;
                }
                let why = match details.get(r.run) {
                    Some(RunDetail::Untyped) if tagged.contains(class) => {
                        format!("the details tagged for a {} wall differ and none reaches it alone", class.width_mm)
                    }
                    Some(RunDetail::Untyped) => format!("no detail is tagged for a {} wall", class.width_mm),
                    Some(RunDetail::Conflict) => "different details are tagged on one wall".to_owned(),
                    _ => why,
                };
                let (inside, mm) = (is_partition(p, &graph, &sides, r.run), run_length(run));
                match groups.iter_mut().find(|(c, i, w, ..)| c == class && *i == inside && *w == why) {
                    Some((_, _, _, n, sum)) => {
                        *n += 1;
                        *sum += mm;
                    }
                    None => groups.push((*class, inside, why, 1, mm)),
                }
            }
            for (_, inside, why, n, mm) in groups {
                let what = if inside { "partition" } else { "exterior wall" };
                let (s, have) = if n == 1 { ("", "has") } else { ("s", "have") };
                let text = format!("{}: {n} {what}{s} ({:.1} m) {have} no framing: {why}", self.name(plan), mm / 1000.0);
                self.add("unframed", sheet.clone(), Some(plan), text, "kinds of wall have no framing");
            }
        }
        Ok(())
    }

    fn proposed(&mut self) -> Result<()> {
        for (sheet, view, n) in proposed_by_view(self.d)? {
            if n > 0 {
                let text = format!("{sheet}: {} has {n} proposed AI line{}", self.name(view), if n == 1 { "" } else { "s" });
                self.add("proposedLines", Some(sheet), Some(view), text, "views have proposed AI lines");
            }
        }
        Ok(())
    }

    fn title_strip(&mut self) {
        if self.sheets.is_empty() {
            return;
        }
        let info = self.doc.sheet_info.clone().unwrap_or_default();
        let fields = [("project name", &info.project), ("address", &info.address), ("drawn by", &info.drawn_by), ("date", &info.date)];
        let empty: Vec<&str> = fields.into_iter().filter(|(_, text)| text.trim().is_empty()).map(|(name, _)| name).collect();
        if !empty.is_empty() {
            let text = format!("Title strip: {} {} empty", listed(&empty), if empty.len() == 1 { "is" } else { "are" });
            self.add("titleStrip", None, None, text, "");
        }
    }
}

/// `found` with more than [`MAX_LINES`] of one kind in one place as one, where the first stood.
fn folded(found: Vec<Finding>, name: &dyn Fn(Id) -> String) -> Vec<Finding> {
    // A sheet is the place, whichever view it shows; a view on no sheet is its own.
    let place = |f: &Finding| (f.kind, f.sheet.clone(), if f.sheet.is_none() { f.view } else { None });
    let mut counts: HashMap<_, usize> = HashMap::new();
    for f in &found {
        *counts.entry(place(f)).or_default() += 1;
    }
    let mut out: Vec<Finding> = Vec::new();
    for f in found {
        let key = place(&f);
        let n = counts.get(&key).copied().unwrap_or_default();
        if n <= MAX_LINES {
            out.push(f);
        } else if let Some(first) = out.iter_mut().find(|o| place(o) == key) {
            if first.view != f.view {
                first.view = None;
            }
        } else {
            let at = f.sheet.clone().or_else(|| f.view.map(name)).unwrap_or_default();
            out.push(Finding { text: format!("{at}: {n} {}", f.many), ..f });
        }
    }
    out
}

/// Everything missing or wrong in `d`'s sheet set, in the order of the module doc.
pub(crate) fn findings(d: &Drawing) -> Result<Vec<Finding>> {
    let p = DrawingProject::new(d).map_err(other)?;
    let openings = schedule::opening_rows(d);
    let mut c = Checker::new(d)?;
    c.views_on_no_sheet();
    c.sheets_showing_nothing();
    c.lost_ceilings();
    c.marks_without_a_sheet(&p)?;
    c.tables(&openings)?;
    c.rooms();
    c.openings(&p, &openings);
    c.unframed(&p)?;
    c.proposed()?;
    c.title_strip();
    let found = std::mem::take(&mut c.found);
    Ok(folded(found, &|view| c.name(view)))
}

/// SETCHECK `{}`. See the module doc.
pub(crate) fn setcheck(s: &mut Session, _p: &Value) -> Result<Value> {
    let found = findings(s.doc()?)?;
    let more = crate::resolvecmd::issue_count(s)?;
    let mut lines: Vec<String> = found.iter().map(|f| f.text.clone()).collect();
    if more > 0 {
        lines.push(format!("Review Issues lists {more} more"));
    } else if lines.is_empty() {
        let none = set_sheets(s.doc()?).is_empty();
        lines.push(if none { "There is no sheet set yet: run SHEETSET" } else { "The sheet set is complete" }.to_owned());
    }
    Ok(json!({ "findings": found.iter().map(Finding::json).collect::<Vec<_>>(), "reviewIssues": more, "message": lines.join("\n") }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::tests::{elevation, layer, opening, opening_cells, outlines, section_through, window_south};
    use crate::schema::write_document;
    use cadcraft_doc::{Layout, Space};
    use std::sync::Arc;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    const COMPLETE: &str = "The sheet set is complete";

    /// A house whose set is complete: a room with a window its section reads, named, its title
    /// strip filled, laid out. The plan is edited.
    fn house() -> T<(Session, Id, Id)> {
        let (mut s, plan) = window_south()?;
        let sec = section_through(&mut s, plan, &[(900.0, 2100.0)], 3000.0)?;
        s.execute("room", &json!({ "at": {"x": 2500, "y": 2000}, "name": "Living" }))?;
        s.execute("titleblock", &json!({ "project": "House", "address": "1 Main St", "drawnBy": "ML", "date": "2026-12-23" }))?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(message(&mut s)?, COMPLETE);
        Ok((s, plan, sec))
    }

    fn message(s: &mut Session) -> T<String> {
        Ok(s.execute("setcheck", &json!({}))?["message"].as_str().ok_or("no message")?.to_owned())
    }

    /// The findings of `kind`: (sheet, view, text).
    fn of(s: &mut Session, kind: &str) -> T<Vec<(Option<String>, Option<u64>, String)>> {
        let r = s.execute("setcheck", &json!({}))?;
        Ok(r["findings"]
            .as_array()
            .ok_or("no findings")?
            .iter()
            .filter(|f| f["kind"] == kind)
            .map(|f| (f["sheet"].as_str().map(str::to_owned), f["viewId"].as_u64(), f["text"].as_str().unwrap_or_default().to_owned()))
            .collect())
    }

    fn one(sheet: Option<&str>, view: Option<Id>, text: &str) -> Vec<(Option<String>, Option<u64>, String)> {
        vec![(sheet.map(str::to_owned), view.map(|v| v.0), text.to_owned())]
    }

    /// Edits the LAMB document and returns it as it was.
    fn edit(s: &mut Session, f: impl FnOnce(&mut LambDocument)) -> T<LambDocument> {
        let d = s.doc_mut()?;
        let was = read_document(d)?;
        let mut doc = was.clone();
        f(&mut doc);
        write_document(d, &doc)?;
        Ok(was)
    }

    fn put_back(s: &mut Session, doc: &LambDocument) -> R {
        write_document(s.doc_mut()?, doc)?;
        assert_eq!(message(s)?, COMPLETE);
        Ok(())
    }

    fn relaid(s: &mut Session) -> R {
        s.execute("sheetset", &json!({}))?;
        assert_eq!(message(s)?, COMPLETE);
        Ok(())
    }

    #[test]
    fn a_complete_set_says_so_and_the_check_changes_nothing() -> R {
        let (mut s, ..) = house()?;
        let (doc, undo) = (Arc::clone(&s.state()?.doc), s.state()?.undo.len());
        let r = s.execute("setcheck", &json!({}))?;
        assert_eq!(r, json!({ "findings": [], "reviewIssues": 0, "message": COMPLETE }));
        assert!(Arc::ptr_eq(&doc, &s.state()?.doc), "the same drawing");
        assert_eq!(s.state()?.undo.len(), undo);
        Ok(())
    }

    #[test]
    fn a_drawing_with_no_set_says_that() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        assert_eq!(message(&mut s)?, "There is no sheet set yet: run SHEETSET");
        Ok(())
    }

    #[test]
    fn a_new_plan_and_a_new_details_bubble_are_listed_until_laid_out() -> R {
        let (mut s, plan, _) = house()?;
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan.0, "floorToFloorMm": 3000, "name": "First" }))?;
        let first = Id(r["viewId"].as_u64().ok_or("no id")?);
        let r = s.execute("newdetail", &json!({ "name": "D1" }))?;
        let detail = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert_eq!(of(&mut s, "notOnSheet")?, one(None, Some(first), "First is on no sheet"), "D1 is on no wall");
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        layer(&mut s, "TAGS")?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 5000, "y": 2000}, "bubble": {"x": 6000, "y": 2500} }))?;
        let mut both = one(None, Some(first), "First is on no sheet");
        both.extend(one(None, Some(detail), "D1 is on no sheet"));
        assert_eq!(of(&mut s, "notOnSheet")?, both);
        assert_eq!(of(&mut s, "noReference")?, one(Some("A101"), Some(plan), "A101: detail bubble D1 names no sheet"));
        s.execute("sheetset", &json!({}))?;
        // The tag assembles the walls, so Review Issues has the undetailed ones.
        let r = s.execute("setcheck", &json!({}))?;
        let text = "Ground Floor: 5 exterior walls (15.4 m) have no framing: detail has no reference line";
        assert_eq!(r["findings"], json!([{ "kind": "unframed", "sheet": "A101", "viewId": plan.0, "text": text }]), "{r}");
        Ok(())
    }

    #[test]
    fn an_undrawn_elevation_is_only_a_mark_without_a_sheet() -> R {
        let (mut s, plan, _) = house()?;
        elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        assert!(of(&mut s, "notOnSheet")?.is_empty());
        assert_eq!(of(&mut s, "noReference")?, one(Some("A101"), Some(plan), "A101: elevation mark South names no sheet"));
        relaid(&mut s)
    }

    #[test]
    fn a_sheet_with_a_lost_view_or_nothing_on_it_is_listed() -> R {
        let (mut s, _, sec) = house()?;
        let was = edit(&mut s, |doc| {
            for v in &mut doc.views {
                if let AnyView::Vertical(x) = v {
                    x.placement = None;
                }
            }
        })?;
        assert_eq!(of(&mut s, "lostView")?, one(Some("A301"), Some(sec), "A301 shows A-A, which is not placed"));
        put_back(&mut s, &was)?;
        let was = edit(&mut s, |doc| doc.views.retain(|v| v.id() != sec))?;
        assert_eq!(of(&mut s, "lostView")?, one(Some("A301"), Some(sec), "A301 shows a view that is gone"));
        put_back(&mut s, &was)?;

        s.doc_mut()?.layouts.push(Layout::new("A109", 90));
        assert_eq!(of(&mut s, "emptySheet")?, one(Some("A109"), None, "A109 has no viewport and no table"));
        s.doc_mut()?.layouts.retain(|l| l.name != "A109");
        assert_eq!(message(&mut s)?, COMPLETE);
        Ok(())
    }

    #[test]
    fn a_ceiling_plan_whose_line_is_erased_is_listed_until_it_is_tied_again() -> R {
        let (mut s, _, sec) = house()?;
        let ceiling = |s: &mut Session, z: f64| -> T<String> {
            s.execute("editview", &json!({ "viewId": sec.0 }))?;
            layer(s, "CEILING")?;
            let r = s.execute("line", &json!({ "points": [[1200.0, z], [1900.0, z]] }))?;
            Ok(r["handles"][0].as_str().ok_or("no handle")?.to_owned())
        };
        let line = ceiling(&mut s, 2700.0)?;
        let r = s.execute("newceilingplan", &json!({ "viewId": sec.0, "at": {"x": 1500.0, "y": 2700.0}, "name": "RCP" }))?;
        let rcp = Id(r["viewId"].as_u64().ok_or("no id")?);
        assert!(of(&mut s, "lostCeiling")?.is_empty());
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("erase", &json!({ "handles": [line] }))?;
        let text = "RCP stands at +2700, where its ceiling was last drawn: tie it to a line with NEWCEILINGPLAN";
        assert_eq!(of(&mut s, "lostCeiling")?, one(None, Some(rcp), text));
        ceiling(&mut s, 2600.0)?;
        s.execute("newceilingplan", &json!({ "planViewId": rcp.0, "viewId": sec.0, "at": {"x": 1500.0, "y": 2600.0} }))?;
        assert!(of(&mut s, "lostCeiling")?.is_empty());
        Ok(())
    }

    #[test]
    fn a_sheet_with_only_plain_drafting_on_it_is_not_empty() -> R {
        let (mut s, ..) = house()?;
        for (name, tab) in [("A109", 90), ("C-100", 91)] {
            s.doc_mut()?.layouts.push(Layout::new(name, tab));
        }
        let d = s.doc_mut()?;
        let mut lines = Vec::new();
        for y in [10.0, 20.0] {
            let line = cadcraft_doc::Line { a: cadcraft_geom::Vec3::new(0.0, y, 0.0), b: cadcraft_geom::Vec3::new(90.0, y, 0.0) };
            lines.push(d.add(&Space::Paper("C-100".into()), cadcraft_doc::Common::default(), EntityKind::Line(line))?);
        }
        // Any recorded command runs the observers, which draw both borders.
        s.execute("sheetset", &json!({}))?;
        for name in ["A109", "C-100"] {
            let l = s.doc()?.layout(name).ok_or("no sheet")?;
            assert_eq!(l.entities.iter().filter(|e| frame_of(e).is_some()).count(), 1, "{name} has its border");
        }
        let bare = |name: &str| (Some(name.to_owned()), None, format!("{name} has no viewport and no table"));
        assert_eq!(of(&mut s, "emptySheet")?, [bare("A109")]);
        for h in lines {
            s.doc_mut()?.remove_entity(h);
        }
        assert_eq!(of(&mut s, "emptySheet")?, [bare("A109"), bare("C-100")]);
        Ok(())
    }

    #[test]
    fn a_table_is_judged_by_its_text_alone() -> R {
        let (mut s, ..) = house()?;
        s.execute("room", &json!({ "at": {"x": 2500, "y": 2000}, "name": "Kitchen" }))?;
        assert_eq!(message(&mut s)?, "A602 Room Schedule is out of date: run SHEETSET");
        relaid(&mut s)?;

        // Moved by hand.
        let h = schedule::titled_on(s.doc()?, "A602", rooms::ROOM_TITLE).ok_or("no table")?.0;
        s.doc_mut()?.modify_entity(h, |e| {
            if let EntityKind::Table(t) = &mut e.kind {
                t.insert.x += 40.0;
                t.insert.y -= 40.0;
            }
        })?;
        assert_eq!(message(&mut s)?, COMPLETE);

        // Erased, the openings above it kept.
        s.doc_mut()?.remove_entity(h);
        // The list is not behind: two schedules still share the sheet.
        let stale: Vec<String> = of(&mut s, "outOfDate")?.into_iter().map(|f| f.2).collect();
        assert_eq!(stale, ["A603 Room Schedule is missing: run SHEETSET"]);
        relaid(&mut s)?;

        // Reordered or renamed: only the printed list is behind, and SHEETSET keeps the user's order.
        s.execute("sheetorder", &json!({ "layout": "A301", "before": "A101" }))?;
        assert_eq!(message(&mut s)?, "A001 Drawing List is out of date: run SHEETSET");
        relaid(&mut s)?;
        if let Some(l) = s.doc_mut()?.layouts.iter_mut().find(|l| l.name == "A301") {
            l.name = "A305".into();
        }
        assert_eq!(message(&mut s)?, "A001 Drawing List is out of date: run SHEETSET");
        relaid(&mut s)
    }

    #[test]
    fn rooms_in_no_space_and_sharing_a_number_are_listed() -> R {
        let (mut s, plan, _) = house()?;
        let was = edit(&mut s, |doc| {
            if let Some(r) = doc.rooms.first_mut() {
                r.at.x = 50_000.0;
            }
        })?;
        assert_eq!(of(&mut s, "roomSpace")?, one(Some("A101"), Some(plan), "Room 101 Living in Ground Floor is in no closed space"));
        put_back(&mut s, &was)?;
        let was = edit(&mut s, |doc| {
            if let Some(mut r) = doc.rooms.first().cloned() {
                r.name = "Dining".into();
                doc.rooms.push(r);
            }
        })?;
        assert_eq!(of(&mut s, "roomNumber")?, one(Some("A101"), Some(plan), "Rooms Living and Dining have one number, 101"));
        put_back(&mut s, &was)
    }

    #[test]
    fn a_window_nothing_measures_is_listed_until_a_section_does() -> R {
        let (mut s, plan) = window_south()?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(
            of(&mut s, "openingSize")?,
            one(Some("A101"), Some(plan), "A101: window W01 in Ground Floor has no height or sill: no section cuts it and no elevation draws it")
        );
        section_through(&mut s, plan, &[(900.0, 2100.0)], 3000.0)?;
        assert!(of(&mut s, "openingSize")?.is_empty());
        assert_eq!(of(&mut s, "outOfDate")?.first().map(|f| f.2.as_str()), Some("A602 Opening Schedule is out of date: run SHEETSET"));
        Ok(())
    }

    /// `window_south` with its frame drawn as an outline on the plan, WINDOW lines of `role`, drawn 900
    /// to 2100 on the South elevation, the plan cut at `cut` or else where a new one cuts, and laid out.
    fn window_on_both(role: &str, cut: Option<f64>) -> T<(Session, Id)> {
        let (mut s, plan) = window_south()?;
        s.execute("layerrole", &json!({ "layer": "WINDOW", "role": role }))?;
        s.execute("pline", &json!({ "vertices": [[2000, 0], [3000, 0], [3000, 200], [2000, 200]], "closed": true }))?;
        if let Some(z) = cut {
            s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": z }))?;
        }
        let south = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
        outlines(&mut s, plan, south, "WINDOW", &[(2000.0, 3000.0, 900.0, 2100.0)])?;
        s.execute("sheetset", &json!({}))?;
        Ok((s, plan))
    }

    fn unread_text(plan: Id, why: &str) -> Vec<(Option<String>, Option<u64>, String)> {
        one(Some("A101"), Some(plan), &format!("A101: window W01 in Ground Floor has no height or sill: {why}"))
    }

    #[test]
    fn a_window_drawn_but_not_linked_says_what_links_it() -> R {
        let (mut s, plan) = window_on_both("seen", Some(0.0))?;
        let both = "it is drawn on South but not linked. Cut Ground Floor through it with CUTLINE, and give its lines on the plan the role Cut (SETROLE or LAYERROLE)";
        assert_eq!(opening_cells(&s)?, [("—".to_owned(), "—".to_owned())]);
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, both));

        s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 1200 }))?;
        let role = "it is drawn on South but not linked. Give its lines on the plan the role Cut (SETROLE or LAYERROLE)";
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, role));

        s.execute("layerrole", &json!({ "layer": "WINDOW", "role": "cut" }))?;
        let read = [("1200".to_owned(), "900".to_owned())];
        assert_eq!(opening_cells(&s)?, read);
        assert!(of(&mut s, "openingSize")?.is_empty());
        s.undo()?;
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, role), "one undo of the role");

        // The other way round: the role first, then the cut.
        let (mut s, plan) = window_on_both("cut", Some(0.0))?;
        let cut = "it is drawn on South but not linked. Cut Ground Floor through it with CUTLINE";
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, cut));
        s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 1200 }))?;
        assert_eq!(opening_cells(&s)?, read);
        s.undo()?;
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, cut), "one undo of the cut");
        Ok(())
    }

    #[test]
    fn a_window_unlinked_by_hand_is_told_to_link() -> R {
        let (mut s, plan) = window_on_both("cut", None)?;
        assert!(of(&mut s, "openingSize")?.is_empty());
        for id in read_document(s.doc()?)?.links.iter().map(|l| l.id.0).collect::<Vec<_>>() {
            s.execute("unlink", &json!({ "linkId": id }))?;
        }
        assert_eq!(of(&mut s, "openingSize")?, unread_text(plan, "it is drawn on South but not linked. Link its side there with LINK"));
        Ok(())
    }

    #[test]
    fn an_inside_door_needs_a_section() -> R {
        let (mut s, plan, _) = house()?;
        layer(&mut s, "WALL-INT")?;
        for (x0, x1) in [(200.0, 1000.0), (1900.0, 4800.0)] {
            for y in [2000.0, 2100.0] {
                s.execute("line", &json!({ "points": [[x0, y], [x1, y]] }))?;
            }
        }
        opening(&mut s, "DOOR", (1000.0, 2050.0), (1900.0, 2050.0))?;
        assert_eq!(
            of(&mut s, "openingSize")?,
            one(Some("A101"), Some(plan), "A101: door D01 in Ground Floor has no height or sill: no section cuts it")
        );
        // Typed sizes do as well (LAMB T869); the one still missing is named.
        let at = json!({ "x": 1450, "y": 2050 });
        s.execute("openingnote", &json!({ "at": at, "height": "2100" }))?;
        let no_sill = one(Some("A101"), Some(plan), "A101: door D01 in Ground Floor has no sill: no section cuts it");
        assert_eq!(of(&mut s, "openingSize")?, no_sill);
        s.execute("openingnote", &json!({ "at": at, "sill": 0 }))?;
        assert!(of(&mut s, "openingSize")?.is_empty());
        s.execute("openingnote", &json!({ "at": at, "height": "-" }))?;
        assert_eq!(of(&mut s, "openingSize")?, one(Some("A101"), Some(plan), "A101: door D01 in Ground Floor has no height: no section cuts it"));
        s.undo()?;
        assert!(of(&mut s, "openingSize")?.is_empty());
        s.undo()?;
        assert_eq!(of(&mut s, "openingSize")?, no_sill);
        Ok(())
    }

    #[test]
    fn an_opening_a_section_cuts_undrawn_gets_no_false_reason() -> R {
        let (mut s, plan) = window_south()?;
        section_through(&mut s, plan, &[], 3000.0)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(of(&mut s, "openingSize")?, one(Some("A101"), Some(plan), "A101: window W01 in Ground Floor has no height or sill"));
        Ok(())
    }

    #[test]
    fn a_wall_with_no_framing_is_named_once_the_plan_has_an_edge_tag() -> R {
        let (mut s, plan) = crate::assembly::tests::partitions(false)?;
        let level =
            s.execute("level", &json!({ "mode": "create", "name": "Level 1", "floorElevationMm": 0 }))?["levelId"].as_u64().ok_or("no level")?;
        let t = lamb_core::geometry::IDENTITY_TRANSFORM;
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level, "cutElevation": 1200, "transform": t }))?;
        assert_eq!(of(&mut s, "unframed")?, vec![], "every wall framed, and the exterior ones 200 wide have D1");
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.current", &json!({ "name": "WALL-INT" }))?;
        // A 90 mm partition across the right-hand lower room, 800 mm from the outside wall: that gap is no wall.
        for y in [1000.0, 1090.0] {
            s.execute("line", &json!({ "points": [[3100.0, y], [4800.0, y]] }))?;
        }
        let text = "Ground: 1 partition (1.7 m) has no framing: no detail is tagged for a 90 wall";
        assert_eq!(of(&mut s, "unframed")?, one(None, Some(plan), text));
        // With no edge tag there is no framing plan to be missing from.
        for (h, _, _) in tags_in(s.doc()?, plan)? {
            s.execute("erase", &json!({ "handles": [h.hex()] }))?;
        }
        assert_eq!(of(&mut s, "unframed")?, vec![]);
        Ok(())
    }

    #[test]
    fn proposed_lines_are_counted_per_view_until_accepted() -> R {
        let (mut s, [ground, ..]) = crate::sheetset::tests::set()?;
        let cut = json!({ "name": "Section B", "hostViewId": ground.0, "cutFrom": {"x": 0, "y": 3000}, "cutTo": {"x": 5000, "y": 3000}, "inferLines": true });
        let sec = Id(s.execute("newsectionline", &cut)?["viewId"].as_u64().ok_or("no id")?);
        s.execute("sheetset", &json!({}))?;
        let sheet = crate::sheets::view_sheet_ref(s.doc()?, sec).ok_or("no sheet")?.1;
        let lines: Vec<String> = s
            .doc()?
            .block(&view_block_name(sec))
            .ok_or("no block")?
            .entities
            .iter()
            .filter(|e| read_entity_data(&e.common).is_ok_and(|x| x.ai_origin.is_some_and(|o| !o.accepted)))
            .map(|e| e.handle.hex())
            .collect();
        assert!(lines.len() > 1, "the fixture proposes lines");
        let text = format!("{sheet}: Section B has {} proposed AI lines", lines.len());
        assert_eq!(of(&mut s, "proposedLines")?, one(Some(&sheet), Some(sec), &text));
        s.execute("accept", &json!({ "handles": lines }))?;
        assert!(of(&mut s, "proposedLines")?.is_empty());
        Ok(())
    }

    #[test]
    fn the_empty_parts_of_the_title_strip_are_one_line() -> R {
        let (mut s, ..) = house()?;
        s.execute("titleblock", &json!({ "address": "" }))?;
        assert_eq!(message(&mut s)?, "Title strip: address is empty");
        s.execute("titleblock", &json!({ "project": "", "date": "" }))?;
        assert_eq!(message(&mut s)?, "Title strip: project name, address and date are empty");
        s.execute("titleblock", &json!({ "project": "House", "address": "1 Main St", "date": "2026-12-23" }))?;
        assert_eq!(message(&mut s)?, COMPLETE);
        Ok(())
    }

    #[test]
    fn many_of_one_kind_on_one_sheet_are_one_line_and_the_kinds_keep_their_order() -> R {
        let (mut s, plan, _) = house()?;
        let stray = |doc: &mut LambDocument, n: usize| {
            let Some(room) = doc.rooms.first().cloned() else { return };
            for k in 0..n {
                let mut r = room.clone();
                (r.name, r.number, r.at.x) = (format!("R{k}"), format!("9{k:02}"), 50_000.0);
                doc.rooms.push(r);
            }
        };
        let was = edit(&mut s, |doc| stray(doc, 10))?;
        let ten = of(&mut s, "roomSpace")?;
        assert_eq!((ten.len(), ten.first().map(|f| f.2.as_str())), (10, Some("Room 900 R0 in Ground Floor is in no closed space")));
        put_back(&mut s, &was)?;
        edit(&mut s, |doc| {
            stray(doc, 11);
            doc.sheet_info = None;
        })?;
        s.doc_mut()?.layouts.push(Layout::new("A109", 90));
        assert_eq!(of(&mut s, "roomSpace")?, one(Some("A101"), Some(plan), "A101: 11 rooms are in no closed space"));
        let text = message(&mut s)?;
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines,
            [
                "A109 has no viewport and no table",
                "A001 Drawing List is out of date: run SHEETSET",
                "A602 Room Schedule is out of date: run SHEETSET",
                "A101: 11 rooms are in no closed space",
                "Title strip: project name, address, drawn by and date are empty",
            ]
        );
        Ok(())
    }

    #[test]
    fn a_continued_schedule_is_read_as_one_table() -> R {
        let (mut s, ..) = house()?;
        s.execute("sheetsize", &json!({ "paper": "A3" }))?;
        s.doc_mut()?.layouts.retain(|l| l.name != "A603");
        edit(&mut s, |doc| {
            let Some(room) = doc.rooms.first().cloned() else { return };
            for k in 0..150 {
                let mut r = room.clone();
                (r.name, r.number) = (format!("R{k}"), format!("{}", 200 + k));
                doc.rooms.push(r);
            }
        })?;
        s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout("A611").is_some(), "the schedule continues on another sheet");
        assert_eq!(message(&mut s)?, COMPLETE);
        let last = s.doc()?.layout("A611").and_then(|l| l.entities.iter().find(|e| matches!(e.kind, EntityKind::Table(_)))).ok_or("no part")?.handle;
        s.doc_mut()?.modify_entity(last, |e| {
            if let EntityKind::Table(t) = &mut e.kind
                && let Some(c) = t.cells.last_mut().and_then(|r| r.get_mut(1))
            {
                c.text = "Changed".into();
            }
        })?;
        assert_eq!(message(&mut s)?, "A603 Room Schedule is out of date: run SHEETSET");
        relaid(&mut s)
    }

    #[test]
    fn what_review_issues_lists_is_only_counted_last() -> R {
        let (mut s, plan, _) = house()?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let n = s.execute("resolve", &json!({}))?["issues"].as_array().ok_or("no issues")?.len();
        assert!(n > 0, "a house with no details has undetailed runs");
        let r = s.execute("setcheck", &json!({}))?;
        assert_eq!(r["reviewIssues"], n);
        let text = r["message"].as_str().ok_or("no message")?;
        assert_eq!(text.lines().last(), Some(format!("Review Issues lists {n} more").as_str()));
        assert_eq!(text.lines().count(), r["findings"].as_array().ok_or("no findings")?.len() + 1, "{text}");
        Ok(())
    }

    #[test]
    fn a_plan_on_a_users_own_layout_is_on_a_sheet() -> R {
        let (mut s, ..) = house()?;
        if let Some(l) = s.doc_mut()?.layouts.iter_mut().find(|l| l.name == "A101") {
            l.name = "Ground floor".into();
        }
        assert!(s.doc()?.space(&Space::Paper("Ground floor".into())).is_some());
        assert_eq!(message(&mut s)?, "A001 Drawing List is out of date: run SHEETSET");
        Ok(())
    }
}
