//! WALLTYPES (LAMB T688): the drawing set's wall-type legend — what each wall is built of, read from
//! the edge details assigned to the walls.
//!
//! A wall type is an edge detail (a detail whose reference is one face line, not a corner) that
//! resolves onto at least one wall run of a plan or section view ([`resolve_view_details`]); corner,
//! opening and end details are not wall types. A type first met in a section, whose
//! longest run there has either face on a layer starting `FLOOR` or `SLAB` is marked `F`, `ROOF` `R`, and every other type `W` (LAMB
//! T810); each letter counts from 1 in the order its types are first met — views in document order,
//! runs in graph order — and the table lists W, then F, then R. A detail whose build-up cannot be
//! read ([`detail_layers`]) is skipped.
//!
//! One wall has one mark on plans and sections (LAMB T864): a `W` detail first met in a section joins
//! the type of the one plan detail whose build-up reads the same — the same layers in the same order,
//! each as thick in whole mm, from the same reference face — unless both have repeats and those
//! differ. The type then keeps the plan detail's mark and place, `Detail` names both details, plan
//! first, and `Used in` the views of both.
//!
//! `walltypes {layout?, at?}` (`wtype`): the `Wall Types` table (`Mark | Detail | Build-up |
//! Thickness | Repeats | Used in`) on layout `layout` (default `A604`, its sheet in the set
//! ([`crate::sheetset`]), created without viewports when absent) at paper point `at`, placed and
//! replaced as [`crate::schedule`]'s opening schedule is, continuing on `A611`, … when long. Build-up is each layer's whole-mm thickness
//! then its name, `·`-separated from the reference face (`13 GYP · 140 STUD`; a zero-thickness layer
//! shows its name alone, a layer met twice is listed twice, and an undrawn cavity reads `25 cavity`); Thickness the distance across the
//! layers and the reference; Repeats `STUD @ 406` per repeat (its
//! first member's layer and pitch length), the plan detail's when it has any, else the section detail's; Used in the views' names in document order. One undo
//! step; no wall types is refused, nothing changed. Returns `{layout, handle, rows: [{mark, detail,
//! buildUp, thicknessMm, repeats, usedIn}], message}`.
//!
//! `walltags {viewId?, off?}` (`wtag`, LAMB T690) adds the placed plan or section to, or removes it from,
//! `wall_tag_plans` (refused for any other view); [`crate::annotations`] writes each
//! listed view's [`wall_tags`] into its annotation block: per run whose resolved detail is a wall
//! type, its mark in a hexagon on the run's inside face at its midpoint, none on a run shorter than
//! [`MIN_TAGGED_RUN_MM`] at 1:50. A view already in that state records no undo step. Returns
//! `{viewId, tags, message}`.

use cadcraft_doc::{Drawing, Table};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::Point2;
use lamb_core::model::{AnyView, Id, VerticalIntent};
use serde_json::{Value, json};

use lamb_core::derivation::read::ProjectRead;
use lamb_core::derivation::wall_spaces::outside_on_left;
use lamb_core::derivation::walls::{RunCurve, WallRun};
use lamb_core::geometry::point::{normalize2, sub2};

use crate::annotations::k;
use crate::assembly::{detail_layers, run_midpoint};
use crate::bom;
use crate::commands::{bad, edited_view, id_value, name_input, other};
use crate::detailref::detail_reference;
use crate::detailsheets::named;
use crate::detailtags::{graph_and_sides, resolve_view_details, starts_with_ci};
use crate::longtable::{self, SheetChange};
use crate::project::DrawingProject;
use crate::repeats::detail_repeats;
use crate::schedule::write_schedule;
use crate::schema::{DetailRefKind, LambDocument, read_document, view_block_name, write_document};
use crate::sheets::view_scale;

pub const WALL_TYPES_TITLE: &str = "Wall Types";
pub(crate) const DEFAULT_LAYOUT: &str = "A604";
const HEADER: [&str; 6] = ["Mark", "Detail", "Build-up", "Thickness", "Repeats", "Used in"];
const COL_WIDTHS: [f64; 6] = [12.0, 40.0, 90.0, 20.0, 35.0, 50.0];

/// One wall type of the legend.
#[derive(Clone, Debug, PartialEq)]
pub struct WallTypeRow {
    pub mark: String,
    /// The type's first detail: the plan one, when a section's detail has joined it.
    pub detail: Id,
    /// The detail views' names, `, `-separated.
    pub name: String,
    pub build_up: String,
    /// The largest band offset, whole mm.
    pub thickness_mm: f64,
    pub repeats: String,
    /// Names of the plan and section views using it, document order.
    pub used_in: Vec<String>,
}

/// `STUD @ 406, …` for `detail`'s repeats; none (or unreadable) is blank.
fn repeats_text(d: &Drawing, detail: Id) -> String {
    let Ok(repeats) = detail_repeats(d, detail) else { return String::new() };
    let block = d.block(&view_block_name(detail));
    repeats
        .iter()
        .map(|r| {
            let layer = r
                .members
                .first()
                .and_then(|h| block.and_then(|b| b.entities.iter().find(|e| e.handle == *h)))
                .map_or_else(String::new, |e| e.common.layer.clone());
            format!("{layer} @ {:.0}", r.pitch.x.hypot(r.pitch.y))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The letters of the marks, in the order the table lists them: walls, floors and slabs, roofs.
const LETTERS: [char; 3] = ['W', 'F', 'R'];

/// The letter of a type whose longest run in a section is `run`, from the layers of both the run's faces
/// (LAMB T823; one may be the end of a wall standing on the floor): `F` when either is a floor's or
/// a slab's, else `R` when either is a roof's, else `W`.
pub(crate) fn section_letter(p: &DrawingProject<'_>, run: &WallRun) -> char {
    let on = |prefix: &str| {
        run.faces.iter().any(|face| {
            let layer = p.entity(face.from.entity_id).and_then(|e| p.layers().iter().find(|l| l.id == e.layer_id));
            layer.is_some_and(|l| starts_with_ci(&l.name, prefix))
        })
    };
    if on("FLOOR") || on("SLAB") {
        'F'
    } else if on("ROOF") {
        'R'
    } else {
        'W'
    }
}

fn is_section(v: &AnyView) -> bool {
    matches!(v, AnyView::Vertical(x) if x.intent == VerticalIntent::Section)
}

fn is_plan(v: &AnyView) -> bool {
    matches!(v, AnyView::Plan(_))
}

/// One wall type: its details (the plan one first), its mark and the names of the views using it.
struct WallType {
    details: Vec<Id>,
    mark: String,
    used_in: Vec<String>,
}

/// A wall type before it is numbered.
struct MetType {
    /// The detail first met, then those that joined it ([`join_sections`]).
    details: Vec<Id>,
    /// What the reference line of the detail first met stands for.
    face: DetailRefKind,
    /// That detail's layers as the table prints them.
    build_up: Vec<String>,
    letter: char,
    /// The views using it, as positions in the document's views.
    views: Vec<usize>,
}

impl MetType {
    /// Whether the first view using it is one `is` accepts.
    fn first_met_in(&self, doc: &LambDocument, is: fn(&AnyView) -> bool) -> bool {
        self.views.first().and_then(|i| doc.views.get(*i)).is_some_and(is)
    }
}

/// The repeats of a type made of `details`: those of the first detail that has any.
fn type_repeats(d: &Drawing, details: &[Id]) -> String {
    details.iter().map(|id| repeats_text(d, *id)).find(|r| !r.is_empty()).unwrap_or_default()
}

/// Every edge detail on a run of a plan or a vertical view, in first-met order; one whose build-up
/// cannot be read is left out.
fn met_types(d: &Drawing, doc: &LambDocument) -> Vec<MetType> {
    let mut found: Vec<MetType> = Vec::new();
    for (at, v) in doc.views.iter().enumerate().filter(|(_, v)| matches!(v, AnyView::Plan(_) | AnyView::Vertical(_))) {
        let Ok((runs, _)) = resolve_view_details(d, v.id()) else { continue };
        // Read only for a section where some type is first met.
        let mut section = None;
        for detail in runs.iter().filter_map(named) {
            if let Some(t) = found.iter_mut().find(|t| t.details.contains(&detail)) {
                if t.views.last() != Some(&at) {
                    t.views.push(at);
                }
                continue;
            }
            let Ok(Some(r)) = detail_reference(d, detail) else { continue };
            // A corner detail has none.
            let Ok(layers) = detail_layers(d, detail) else { continue };
            if section.is_none() && is_section(v) {
                section = DrawingProject::new(d).ok().map(|p| {
                    let graph = graph_and_sides(&p, v.id()).0;
                    (p, graph)
                });
            }
            // The type's longest run there: a short one can pair the ends of the walls above
            // and below a floor.
            let letter = section.as_ref().and_then(|(p, graph)| {
                let its = graph.runs.iter().zip(&runs).filter(|(_, r)| named(r) == Some(detail)).map(|(run, _)| run);
                Some(section_letter(p, its.max_by(|a, b| run_length(a).total_cmp(&run_length(b)))?))
            });
            found.push(MetType {
                details: vec![detail],
                face: r.kind,
                build_up: layers.iter().map(|l| l.text(&l.layer)).collect(),
                letter: letter.unwrap_or('W'),
                views: vec![at],
            });
        }
    }
    found
}

/// Moves each `W` type first met in a section into the one plan type that reads the same (LAMB
/// T864; see the module doc). With two plan types reading the same it joins neither.
fn join_sections(d: &Drawing, doc: &LambDocument, found: Vec<MetType>) -> Vec<MetType> {
    // Decided before anything joins, since joining adds a section's views to a plan type.
    let plans: Vec<bool> = found.iter().map(|t| t.first_met_in(doc, is_plan)).collect();
    let mut types: Vec<Option<MetType>> = found.into_iter().map(Some).collect();
    for i in 0..types.len() {
        let Some(section) = types.get_mut(i).and_then(|t| t.take_if(|t| t.letter == 'W' && t.first_met_in(doc, is_section))) else { continue };
        let mut same = types
            .iter_mut()
            .zip(&plans)
            .filter_map(|(t, plan)| t.as_mut().filter(|t| *plan && t.face == section.face && t.build_up == section.build_up));
        let joined = match (same.next(), same.next()) {
            (Some(plan), None) => {
                let (own, of_plan) = (type_repeats(d, &section.details), type_repeats(d, &plan.details));
                let fits = own.is_empty() || of_plan.is_empty() || own == of_plan;
                if fits {
                    plan.details.extend(&section.details);
                    plan.views.extend(&section.views);
                }
                fits
            }
            _ => false,
        };
        if !joined && let Some(t) = types.get_mut(i) {
            *t = Some(section);
        }
    }
    types.into_iter().flatten().collect()
}

/// The names of the views at `at` in the document, in its order, each once.
fn view_names(doc: &LambDocument, mut at: Vec<usize>) -> Vec<String> {
    at.sort_unstable();
    let mut names: Vec<String> = Vec::new();
    for v in at.iter().filter_map(|i| doc.views.get(*i)) {
        if !names.iter().any(|n| n == v.name()) {
            names.push(v.name().to_owned());
        }
    }
    names
}

/// Every wall type, W then F then R, each letter in first-met order, a type whose build-up cannot be
/// read left out and a section's wall detail joined to its plan one: the one numbering the legend and
/// the tags both read. An unreadable drawing has none.
fn wall_types(d: &Drawing) -> Vec<WallType> {
    let Ok(doc) = read_document(d) else { return Vec::new() };
    let mut found = join_sections(d, &doc, met_types(d, &doc));
    // Stable, so each letter keeps its first-met order.
    found.sort_by_key(|t| LETTERS.iter().position(|l| *l == t.letter));
    let mut out: Vec<WallType> = Vec::new();
    let (mut letter, mut n) = (None, 0);
    for t in found {
        n = if letter == Some(t.letter) { n + 1 } else { 1 };
        letter = Some(t.letter);
        out.push(WallType { mark: format!("{}{n}", t.letter), used_in: view_names(&doc, t.views), details: t.details });
    }
    out
}

/// Every wall type in [`wall_types`]' order. An unreadable drawing has none.
pub fn wall_type_rows(d: &Drawing) -> Vec<WallTypeRow> {
    let Ok(doc) = read_document(d) else { return Vec::new() };
    let mut rows = Vec::new();
    for WallType { details, mark, used_in } in wall_types(d) {
        let Some(&detail) = details.first() else { continue };
        let Ok(layers) = detail_layers(d, detail) else { continue };
        let name = details.iter().filter_map(|id| doc.views.iter().find(|v| v.id() == *id)).map(|v| v.name()).collect::<Vec<_>>().join(", ");
        let build_up = layers.iter().map(|l| l.text(&l.layer)).collect::<Vec<_>>().join(" · ");
        let inner = layers.iter().map(|l| l.offset + l.thickness).fold(0.0, f64::max);
        let thickness_mm = (inner - layers.iter().map(|l| l.offset).fold(0.0, f64::min)).round();
        rows.push(WallTypeRow { mark, detail, name, build_up, thickness_mm, repeats: type_repeats(d, &details), used_in });
    }
    rows
}

/// One wall type tag on a plan or section (`plan`): its type's mark at a run's midpoint, `inward` the unit normal
/// toward the run's inside, `half_width` half the run's width.
#[derive(Clone, Debug, PartialEq)]
pub struct WallTag {
    pub plan: Id,
    pub mark: String,
    pub at: Point2,
    pub inward: Point2,
    pub half_width: f64,
    /// The run's centreline, along which the tag may move.
    pub run: RunCurve,
}

impl WallTag {
    /// The point `s` along the run from its midpoint and the unit normal toward the inside there;
    /// `None` past the run's ends.
    pub(crate) fn along(&self, s: f64) -> Option<(Point2, Point2)> {
        if s == 0.0 {
            return Some((self.at, self.inward));
        }
        match self.run {
            RunCurve::Line { from, to } => {
                let (dx, dy) = (to.x - from.x, to.y - from.y);
                let len = dx.hypot(dy);
                (s.abs() <= len / 2.0).then(|| (Point2 { x: self.at.x + dx / len * s, y: self.at.y + dy / len * s }, self.inward))
            }
            RunCurve::Arc { center, radius, sweep, .. } => {
                if s.abs() > (radius * sweep).abs() / 2.0 {
                    return None;
                }
                let (sin, cos) = (s / radius).sin_cos();
                let turned = |p: Point2| Point2 { x: p.x * cos - p.y * sin, y: p.x * sin + p.y * cos };
                let r = turned(Point2 { x: self.at.x - center.x, y: self.at.y - center.y });
                Some((Point2 { x: center.x + r.x, y: center.y + r.y }, turned(self.inward)))
            }
        }
    }
}

/// A run shorter than this (× [`k`] of its view's scale) gets no tag.
pub const MIN_TAGGED_RUN_MM: f64 = 1500.0;

pub(crate) fn run_length(run: &WallRun) -> f64 {
    match run.centreline {
        RunCurve::Line { from, to } => (to.x - from.x).hypot(to.y - from.y),
        RunCurve::Arc { radius, sweep, .. } => (radius * sweep).abs(),
    }
}

/// The left of `run`'s direction of travel at its midpoint: for an arc, radial at mid-sweep.
fn left_at_mid(run: &WallRun) -> Point2 {
    let dir = match run.centreline {
        RunCurve::Line { from, to } => normalize2(sub2(to, from)),
        RunCurve::Arc { start_angle, sweep, .. } => {
            let a = start_angle + sweep / 2.0;
            let turn = if sweep < 0.0 { -1.0 } else { 1.0 };
            Point2 { x: -a.sin() * turn, y: a.cos() * turn }
        }
    };
    Point2 { x: -dir.y, y: dir.x }
}

/// Every wall type tag of every placed plan and section in `wall_tag_plans`: one per run whose resolved edge
/// detail is a wall type and whose length is at least [`MIN_TAGGED_RUN_MM`] × k(scale), on its
/// inside (an undecided run's left).
pub fn wall_tags(d: &Drawing) -> Vec<WallTag> {
    let Ok(doc) = read_document(d) else { return Vec::new() };
    if doc.wall_tag_plans.is_empty() {
        return Vec::new();
    }
    let Ok(p) = DrawingProject::new(d) else { return Vec::new() };
    let types = wall_types(d);
    let mut out = Vec::new();
    for &plan in &doc.wall_tag_plans {
        if check_view(&doc, plan).is_err() {
            continue;
        }
        let Ok((details, _)) = resolve_view_details(d, plan) else { continue };
        let min = MIN_TAGGED_RUN_MM * k(view_scale(d, &doc, plan));
        let (graph, sides) = graph_and_sides(&p, plan);
        for (i, rd) in details.iter().enumerate() {
            let Some(t) = named(rd).and_then(|id| types.iter().find(|t| t.details.contains(&id))) else { continue };
            let Some(run) = graph.runs.get(i).filter(|r| run_length(r) >= min) else { continue };
            let left = left_at_mid(run);
            let inward = match sides.runs.get(i).and_then(outside_on_left) {
                Some(true) => Point2 { x: -left.x, y: -left.y },
                _ => left,
            };
            out.push(WallTag { plan, mark: t.mark.clone(), at: run_midpoint(run), inward, half_width: run.width / 2.0, run: run.centreline });
        }
    }
    out
}

/// The Wall Types table with its top-left corner at `at` (paper mm): a row per type.
pub fn wall_type_table(rows: &[WallTypeRow], at: Point2) -> Table {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| vec![r.mark.clone(), r.name.clone(), r.build_up.clone(), format!("{:.0}", r.thickness_mm), r.repeats.clone(), r.used_in.join(", ")])
        .collect();
    bom::schedule_table(WALL_TYPES_TITLE, &HEADER, &COL_WIDTHS, &cells, at)
}

/// Refreshes the Wall Types table on its set sheet, and those it continues on, from
/// [`wall_type_rows`]; none touches nothing.
pub(crate) fn refresh_wall_types(d: &mut Drawing) -> Result<Vec<SheetChange>> {
    let rows = wall_type_rows(d);
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    longtable::refresh(d, DEFAULT_LAYOUT, WALL_TYPES_TITLE, None, &|at| wall_type_table(&rows, at), |_| false)
}

/// WALLTYPES `{layout?, at?}`. See the module doc.
pub(crate) fn walltypes(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = wall_type_rows(s.doc()?);
    if rows.is_empty() {
        return Err(other("No wall types: tag a wall with an edge detail first (DETAILTAG)"));
    }
    let (layout, handle) = write_schedule(s, "walltypes", p, DEFAULT_LAYOUT, WALL_TYPES_TITLE, &|at| wall_type_table(&rows, at), Some(|_| false))?;
    let message = format!("{WALL_TYPES_TITLE} on \"{layout}\": {} type{}.", rows.len(), if rows.len() == 1 { "" } else { "s" });
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({ "mark": r.mark, "detail": r.name, "buildUp": r.build_up, "thicknessMm": r.thickness_mm, "repeats": r.repeats, "usedIn": r.used_in })
        })
        .collect();
    Ok(json!({ "layout": layout, "handle": format!("{:X}", handle.0), "rows": rows, "message": message }))
}

/// WALLTYPES: `Enter layout for the wall types <A604>:`.
struct WallTypes;

impl Interactive for WallTypes {
    fn name(&self) -> &'static str {
        "walltypes"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter layout for the wall types", Accept::TEXT).default(DEFAULT_LAYOUT.to_owned())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(layout) = name_input(i, DEFAULT_LAYOUT) else { return Ok(Step::Continue) };
        match walltypes(s, &json!({ "layout": layout })) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn walltypes_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(WallTypes))
}

/// A placed plan or section `view`'s name, or why it is not one.
fn check_view(doc: &LambDocument, view: Id) -> std::result::Result<String, String> {
    match doc.views.iter().find(|v| v.id() == view) {
        None => Err("No such view".into()),
        Some(AnyView::Plan(p)) if p.placement.is_some() => Ok(p.name.clone()),
        Some(AnyView::Plan(p)) => Err(format!("{} is floating: place it on a level before tagging its walls", p.name)),
        Some(v @ AnyView::Vertical(x)) if is_section(v) => match x.placement {
            Some(_) => Ok(x.name.clone()),
            None => Err(format!("{} is floating: place it (PLACEVIEW) before tagging its walls, floors and roofs", x.name)),
        },
        Some(_) => Err("WALLTAGS tags plans and sections only".into()),
    }
}

/// WALLTAGS `{viewId?, off?}`. See the module doc.
pub(crate) fn walltags(s: &mut Session, p: &Value) -> Result<Value> {
    let view = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other("Edit a plan or section first (EDITVIEW), or give `viewId`"))?,
        Some(v) => id_value(v).ok_or_else(|| bad("walltags", "`viewId` must be a view id"))?,
    };
    let off = match p.get("off") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("walltags", "`off` must be true or false")),
    };
    let mut doc = read_document(s.doc()?).map_err(|e| other(e.to_string()))?;
    let name = check_view(&doc, view).map_err(other)?;
    let list = &mut doc.wall_tag_plans;
    if list.contains(&view) == off {
        list.retain(|v| *v != view);
        if !off {
            list.push(view);
        }
        write_document(s.doc_mut()?, &doc).map_err(|e| other(e.to_string()))?;
    }
    let (n, message) = if off {
        (0, format!("Wall tags off for {name}."))
    } else {
        let n = wall_tags(s.doc()?).iter().filter(|t| t.plan == view).count();
        (n, format!("{n} wall tag{} on {name}.", if n == 1 { "" } else { "s" }))
    };
    s.echo(message.clone());
    Ok(json!({ "viewId": view.0, "tags": n, "message": message }))
}

/// WALLTAGS' interactive form, on the edited plan or section: `Wall tags [On/Off] <On>:`.
struct WallTagsM {
    view: Id,
}

impl Interactive for WallTagsM {
    fn name(&self) -> &'static str {
        "walltags"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Wall tags", Accept::TEXT).kw(&["On", "Off"]).options_only().default("On".to_owned())
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        s.echo("WALLTAGS: tags each wall, floor and roof of this plan or section with its type mark from the Wall Types legend, on screen and on its sheet.");
        let edited = edited_view(s).ok_or_else(|| "WALLTAGS needs a plan or section: open one from the Views palette or with EDITVIEW.".to_owned());
        let checked = edited.and_then(|v| {
            let doc = read_document(s.doc().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            check_view(&doc, v).map(|_| v)
        });
        match checked {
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
        if let Err(e) = walltags(s, &json!({ "viewId": self.view.0, "off": off })) {
            s.echo(e.to_string());
        }
        Ok(Step::Done)
    }
}

pub(crate) fn walltags_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(WallTagsM { view: Id(0) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::tests::{clad_room, corner_detail, line, room_with};
    use cadcraft_doc::{EntityKind, Handle};
    use std::collections::HashSet;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    fn all_handles(s: &Session) -> T<HashSet<Handle>> {
        let d = s.doc()?;
        Ok(d.model.iter().map(|e| e.handle).chain(d.blocks.values().flat_map(|b| b.entities.iter().map(|e| e.handle))).collect())
    }

    fn id(r: &Value) -> T<Id> {
        Ok(Id(r["viewId"].as_u64().ok_or("no id")?))
    }

    /// `assembly.rs`'s tagged room (plan `Ground`, detail `D1`: CLAD at −20, GYP at 50 and 200) plus
    /// a corner detail `CD` at its (0,0) corner, a vertical detail `SD` (GYP at 50 and 300, a STUD
    /// repeat at 406), section `A-A` along y = 0 whose left cut wall takes `SD`, and a second plan
    /// `Upper` with the same room taking `D1`. Returns (session, [D1, SD]).
    fn tagged() -> T<(Session, [Id; 2])> {
        let (mut s, plan) = room_with("exterior_face", true, 200.0)?;
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let d1 = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "D1").ok_or("no D1")?.id();
        let sd = id(&s.execute("newdetail", &json!({ "name": "SD", "cutDirection": "vertical" }))?)?;
        s.execute("editview", &json!({ "viewId": sd.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 300.0], [1000.0, 300.0])?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [506, 0], "at": [300, -300] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": format!("{:X}", pitch.0), "handles": [format!("{:X}", stud.0)] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[300, 250], [3700, 250], [3700, 2750], [300, 2750]], "closed": true }))?;
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| format!("{:X}", e.handle.0)).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": sd.0, "tip": {"x": 150.0, "y": 2000.0}, "bubble": {"x": -1000.0, "y": 2500.0} }))?;
        let upper = id(&s.execute("newplan", &json!({ "name": "Upper" }))?)?;
        s.execute("editview", &json!({ "viewId": upper.0 }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3800], [200, 3800]], "closed": true }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": d1.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, [d1, sd]))
    }

    /// Every cell of the table below its header row, on the sheet it stands on.
    fn body(s: &Session) -> T<Vec<Vec<String>>> {
        let home = longtable::home_of(s.doc()?, DEFAULT_LAYOUT, WALL_TYPES_TITLE);
        let (_, t) = crate::schedule::titled_on(s.doc()?, &home, WALL_TYPES_TITLE).ok_or("no table")?;
        assert_eq!(t.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), HEADER);
        Ok(t.cells[2..].iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())
    }

    /// An edge detail `name`: reference (0,0)–(1000,0), GYP bands at `bands`.
    fn edge_detail(s: &mut Session, name: &str, bands: [f64; 2]) -> T<Id> {
        edge_detail_cut(s, name, bands, "plan")
    }

    /// [`edge_detail`] drawn in `cut` (`plan` or `vertical`).
    fn edge_detail_cut(s: &mut Session, name: &str, bands: [f64; 2], cut: &str) -> T<Id> {
        let d = id(&s.execute("newdetail", &json!({ "name": name, "cutDirection": cut }))?)?;
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let r = line(s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        if s.execute("layer.new", &json!({ "name": "GYP", "current": true })).is_err() {
            s.execute("layer.current", &json!({ "name": "GYP" }))?;
        }
        for y in bands {
            line(s, [0.0, y], [1000.0, y])?;
        }
        Ok(d)
    }

    /// A placed plan with the observers installed, a closed room of 200 mm WALL-EXT walls, outer face
    /// 0..`w` × 0..4000, edge detail `D1` tagged on its bottom and left walls and `D2` on its top and
    /// right. Returns (session, plan, [D1, D2], the top tag's entities).
    fn two_types(w: f64) -> T<(Session, Id, [Id; 2], Vec<Handle>)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        let d1 = edge_detail(&mut s, "D1", [50.0, 200.0])?;
        let d2 = edge_detail(&mut s, "D2", [13.0, 140.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [w, 0], [w, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [w - 200.0, 200], [w - 200.0, 3800], [200, 3800]], "closed": true }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": d1.0, "tip": {"x": w / 2.0, "y": 0.0}, "bubble": {"x": w / 2.0, "y": -1000.0} }))?;
        s.execute("detailtag", &json!({ "detailViewId": d1.0, "tip": {"x": 0.0, "y": 2000.0}, "bubble": {"x": -1000.0, "y": 2000.0} }))?;
        s.execute("detailtag", &json!({ "detailViewId": d2.0, "tip": {"x": w, "y": 2000.0}, "bubble": {"x": w + 1000.0, "y": 2000.0} }))?;
        let before = all_handles(&s)?;
        s.execute("detailtag", &json!({ "detailViewId": d2.0, "tip": {"x": w / 2.0, "y": 4000.0}, "bubble": {"x": w / 2.0, "y": 5000.0} }))?;
        let top = all_handles(&s)?.into_iter().filter(|h| !before.contains(h)).collect();
        Ok((s, plan, [d1, d2], top))
    }

    /// Plan `plan`'s annotation block: each hexagon's centre (the centroid of its six LINEs) with
    /// the text inside it, in block order.
    fn hexagons(s: &Session, plan: Id) -> T<Vec<(f64, f64, String)>> {
        let Some(b) = s.doc()?.block(&crate::schema::annotation_block_name(plan)) else { return Ok(Vec::new()) };
        let es: Vec<&EntityKind> = b.entities.iter().map(|e| &e.kind).collect();
        let mut out = Vec::new();
        for w in es.windows(7) {
            let lines: Vec<_> = w[..6].iter().filter_map(|k| if let EntityKind::Line(l) = k { Some(l) } else { None }).collect();
            let (EntityKind::Text(t), 6) = (w[6], lines.len()) else { continue };
            let closed = (0..6).all(|j| (lines[j].b.x - lines[(j + 1) % 6].a.x).abs() < 1e-6 && (lines[j].b.y - lines[(j + 1) % 6].a.y).abs() < 1e-6);
            if !closed {
                continue;
            }
            let (x, y) = (lines.iter().map(|l| l.a.x).sum::<f64>() / 6.0, lines.iter().map(|l| l.a.y).sum::<f64>() / 6.0);
            out.push((x.round(), y.round(), t.value.clone()));
        }
        Ok(out)
    }

    fn sorted(mut h: Vec<(f64, f64, String)>) -> Vec<(f64, f64, String)> {
        h.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        h
    }

    fn tag(x: f64, y: f64, m: &str) -> (f64, f64, String) {
        (x, y, m.to_owned())
    }

    #[test]
    fn a_tagged_plan_marks_each_run_inside_with_its_a604_row() -> R {
        let (mut s, plan, [d1, d2], _) = two_types(5000.0)?;
        assert!(hexagons(&s, plan)?.is_empty(), "off by default");
        let n = undo_len(&s)?;
        let r = s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(r["tags"], 4, "{r}");
        s.execute("walltypes", &json!({}))?;
        let rows = body(&s)?;
        let mark = |d: &str| rows.iter().find(|r| r[1] == d).map(|r| r[0].clone()).ok_or("no row");
        let (m1, m2) = (mark("D1")?, mark("D2")?);
        assert_eq!(wall_type_rows(s.doc()?).iter().map(|r| r.detail).collect::<Vec<_>>(), [d1, d2]);
        // Each centre sits half the wall plus 400 inside the run's midpoint: inside the room.
        assert_eq!(
            sorted(hexagons(&s, plan)?),
            sorted(vec![tag(2500.0, 600.0, &m1), tag(600.0, 2000.0, &m1), tag(2500.0, 3400.0, &m2), tag(4400.0, 2000.0, &m2)]),
        );
        let n = undo_len(&s)?;
        s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n, "already on records no undo step");
        Ok(())
    }

    #[test]
    fn a_short_run_gets_no_tag() -> R {
        let (mut s, plan, _, _) = two_types(1000.0)?;
        let r = s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        assert_eq!(r["message"], "2 wall tags on Ground Floor.", "{r}");
        assert_eq!(hexagons(&s, plan)?.len(), 2);
        // Only the 4000 walls; the room is too narrow for the tags side by side, so they move along them.
        let at: Vec<f64> = hexagons(&s, plan)?.iter().map(|h| h.1).collect();
        assert!(at.iter().all(|y| [0.0, 400.0].contains(&(y - 2000.0).abs())) && at.first() != at.last(), "{at:?}");
        Ok(())
    }

    #[test]
    fn tags_follow_their_walls_and_details_and_turn_off() -> R {
        let (mut s, plan, [d1, _], top) = two_types(5000.0)?;
        s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        let n = undo_len(&s)?;
        s.execute("stretch", &json!({ "window": [[4700, -100], [5100, 4100]], "delta": [500, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "the move and its tag are one step");
        assert!(hexagons(&s, plan)?.contains(&tag(4900.0, 2000.0, "W2")), "{:?}", hexagons(&s, plan)?);
        s.undo()?;
        assert!(hexagons(&s, plan)?.contains(&tag(4400.0, 2000.0, "W2")));
        s.execute("erase", &json!({ "handles": top.iter().map(|h| format!("{:X}", h.0)).collect::<Vec<_>>() }))?;
        s.execute("detailtag", &json!({ "detailViewId": d1.0, "tip": {"x": 2500.0, "y": 4000.0}, "bubble": {"x": 2500.0, "y": 5000.0} }))?;
        assert!(hexagons(&s, plan)?.contains(&tag(2500.0, 3400.0, "W1")), "retagged: {:?}", hexagons(&s, plan)?);
        let r = s.execute("walltags", &json!({ "viewId": plan.0, "off": true }))?;
        assert_eq!(r["message"], "Wall tags off for Ground Floor.");
        assert!(hexagons(&s, plan)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_plan_never_turned_on_is_unchanged_and_the_list_survives_dxf() -> R {
        let (mut s, plan, _, _) = two_types(5000.0)?;
        let block = |s: &Session| -> T<Option<String>> {
            Ok(s.doc()?.block(&crate::schema::annotation_block_name(plan)).map(|b| format!("{:?}", b.entities)))
        };
        let before = block(&s)?;
        s.execute("walltypes", &json!({}))?;
        assert_eq!(block(&s)?, before, "a legend alone tags nothing");
        assert!(hexagons(&s, plan)?.is_empty());
        s.execute("walltags", &json!({ "viewId": plan.0 }))?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.wall_tag_plans, [plan]);
        assert!(crate::annotations::settled(&back)?, "the observer would change nothing after a round trip");
        Ok(())
    }

    #[test]
    fn walltags_outside_a_placed_plan_is_refused_with_no_undo_step() -> R {
        let (mut s, _, [d1, _], _) = two_types(5000.0)?;
        let floating = id(&s.execute("newplan", &json!({ "name": "Loose" }))?)?;
        let n = undo_len(&s)?;
        assert!(s.execute("walltags", &json!({ "viewId": d1.0 })).is_err(), "a detail");
        assert!(s.execute("walltags", &json!({ "viewId": floating.0 })).is_err(), "a floating plan");
        assert_eq!(undo_len(&s)?, n);
        assert!(read_document(s.doc()?)?.wall_tag_plans.is_empty());
        Ok(())
    }

    #[test]
    fn the_interactive_form_asks_on_or_off() -> R {
        let (mut s, plan, _, _) = two_types(5000.0)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.start("wtag")?;
        let p = s.current_prompt().ok_or("no prompt")?;
        assert_eq!((p.message.as_str(), p.default.as_deref()), ("Wall tags", Some("On")));
        s.input(Input::Enter)?;
        assert_eq!(hexagons(&s, plan)?.len(), 4);
        Ok(())
    }

    #[test]
    fn an_undrawn_cavity_is_listed_and_leaves_the_thickness() -> R {
        let (mut s, _, [d1, _], _) = two_types(5000.0)?;
        let first = |s: &Session| -> T<(Id, String, f64)> {
            Ok(wall_type_rows(s.doc()?).into_iter().next().map(|r| (r.detail, r.build_up, r.thickness_mm)).ok_or("no row")?)
        };
        assert_eq!(first(&s)?, (d1, "200 GYP".to_owned(), 200.0));
        s.execute("editview", &json!({ "viewId": d1.0 }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, 25.0], [1000.0, 25.0])?;
        assert_eq!(first(&s)?, (d1, "25 CLAD · 25 cavity · 150 GYP".to_owned(), 200.0));
        Ok(())
    }

    #[test]
    fn a_stock_size_set_cleared_or_undone_changes_the_boards_listed_and_noted() -> R {
        let (mut s, _, [d1, _], _) = two_types(5000.0)?;
        s.execute("detailnotes", &json!({ "viewId": d1.0 }))?;
        // The build-ups (with the marks and thicknesses) and D1's notes as they stand in its annotation block.
        let read = |s: &Session| -> T<(Vec<[String; 4]>, Vec<String>)> {
            let rows = wall_type_rows(s.doc()?).into_iter().map(|r| [r.mark, r.name, r.build_up, r.thickness_mm.to_string()]).collect();
            let b = s.doc()?.block(&crate::schema::annotation_block_name(d1)).ok_or("no notes")?;
            let texts = b.entities.iter().filter_map(|e| if let EntityKind::Text(t) = &e.kind { Some(t.value.clone()) } else { None });
            Ok((rows, texts.filter(|t| t.ends_with("GYP")).collect()))
        };
        let own = |rows: [[&str; 4]; 2], notes: &[&str]| {
            (rows.map(|r| r.map(str::to_owned)).to_vec(), notes.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>())
        };
        let one = own([["W1", "D1", "200 GYP", "200"], ["W2", "D2", "140 GYP", "140"]], &["200 GYP"]);
        let two = own([["W1", "D1", "50 GYP · 150 GYP", "200"], ["W2", "D2", "13 GYP · 127 GYP", "140"]], &["50 GYP", "150 GYP"]);
        assert_eq!(read(&s)?, one);
        s.execute("walltypes", &json!({}))?;
        s.execute("stocksize", &json!({ "layer": "GYP", "width": 1220, "height": 2440 }))?;
        assert_eq!(read(&s)?, two);
        assert_eq!(body(&s)?[0][2], "200 GYP", "the table waits for its refresh");
        s.execute("walltypes", &json!({}))?;
        assert_eq!(body(&s)?[0][2], "50 GYP · 150 GYP");
        s.execute("stocksize", &json!({ "layer": "GYP", "clear": true }))?;
        assert_eq!(read(&s)?, one);
        s.undo()?;
        assert_eq!(read(&s)?, two);
        s.undo()?;
        s.undo()?;
        assert_eq!(read(&s)?, one);
        assert_eq!(body(&s)?[0][2], "200 GYP");
        Ok(())
    }

    #[test]
    fn edge_details_on_walls_become_marked_types_and_the_corner_detail_does_not() -> R {
        let (mut s, [d1, sd]) = tagged()?;
        let rows = wall_type_rows(s.doc()?);
        assert_eq!(rows.iter().map(|r| r.detail).collect::<Vec<_>>(), [d1, sd], "{rows:?}");
        let n = undo_len(&s)?;
        let r = s.execute("walltypes", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(r["message"], "Wall Types on \"A604\": 2 types.");
        assert_eq!(r["rows"][1]["repeats"], "STUD @ 406", "{r}");
        assert_eq!(
            body(&s)?,
            [["W1", "D1", "20 CLAD · 200 GYP", "220", "", "Ground, Upper"], ["W2", "SD", "300 GYP", "300", "STUD @ 406", "A-A"],],
            "{r}"
        );
        let n = undo_len(&s)?;
        s.execute("walltypes", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "an unchanged rerun changes nothing");
        Ok(())
    }

    #[test]
    fn sheetset_writes_the_wall_types_under_the_bom_lists_them_and_a_rerun_changes_nothing() -> R {
        let (mut s, _) = tagged()?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A601 Framing BOM, Wall Types")), "{r}");
        assert_eq!(body(&s)?.len(), 2);
        let l = s.doc()?.layout("A001").ok_or("no list")?;
        let list = l.entities.iter().find_map(|e| if let EntityKind::Table(t) = &e.kind { Some(t.clone()) } else { None }).ok_or("no table")?;
        assert!(list.cells.iter().any(|r| r[0].text == "A601" && r[1].text == "Schedules"), "{list:?}");
        let n = undo_len(&s)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "a second SHEETSET changes nothing");
        Ok(())
    }

    #[test]
    fn no_edge_detail_is_refused_and_sheetset_makes_no_a604() -> R {
        let (mut s, _plan) = room_with("exterior_face", false, 200.0)?;
        let n = undo_len(&s)?;
        assert!(s.execute("walltypes", &json!({})).is_err(), "nothing to list");
        assert_eq!(undo_len(&s)?, n, "no undo step");
        s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout(DEFAULT_LAYOUT).is_none(), "SHEETSET makes no A604");
        Ok(())
    }

    #[test]
    fn the_interactive_form_prompts_for_its_sheet() -> R {
        let (mut s, _) = tagged()?;
        s.start("wtype")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("A604"));
        s.input(Input::Text("Walls".into()))?;
        assert!(s.doc()?.layout("Walls").is_some());
        Ok(())
    }

    #[test]
    fn a_reference_on_its_cladding_s_layer_gives_the_type_its_thickness() -> R {
        let (s, _, d1) = clad_room("exterior_face", "CLAD")?;
        let rows = wall_type_rows(s.doc()?);
        assert_eq!(rows.iter().map(|r| (r.detail, r.build_up.as_str(), r.thickness_mm)).collect::<Vec<_>>(), [(d1, "20 CLAD · 140 STUD", 160.0)]);
        Ok(())
    }

    /// The handles in the edited view's own block: its annotation block, which the observers rewrite
    /// in the same step, left out.
    fn view_handles(s: &Session) -> T<Vec<Handle>> {
        let view = edited_view(s).ok_or("no view edited")?;
        Ok(s.doc()?.block(&view_block_name(view)).map_or_else(Vec::new, |b| b.entities.iter().map(|e| e.handle).collect()))
    }

    /// The line from `a` to `b` on the edited view's current layer, in the `cut` role.
    fn cut_line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> R {
        let before = view_handles(s)?;
        line(s, a, b)?;
        let h = view_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("line not drawn")?;
        s.execute("setrole", &json!({ "handles": [format!("{:X}", h.0)], "role": "cut" }))?;
        Ok(())
    }

    /// A placed plan with nothing drawn and a section `A-A` holding, in drawing order, a roof on
    /// `ROOF` (z 2700..3000), a floor on `FLOOR` (−300..0) and a wall on `WALL-EXT` (x 0..200) between
    /// them, each tagged with its own edge detail `RD`, `FD` or `WD` on its outer face; observers
    /// installed. Returns (session, plan, section, [WD, FD, RD], the floor tag's entities).
    fn built_section() -> T<(Session, Id, Id, [Id; 3], Vec<Handle>)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        let wd = edge_detail_cut(&mut s, "WD", [50.0, 200.0], "vertical")?;
        let fd = edge_detail_cut(&mut s, "FD", [20.0, 300.0], "vertical")?;
        let rd = edge_detail_cut(&mut s, "RD", [30.0, 300.0], "vertical")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let slab = |s: &mut Session, layer: &str, y: f64| -> R {
            if s.execute("layer.new", &json!({ "name": layer, "current": true })).is_err() {
                s.execute("layer.current", &json!({ "name": layer }))?;
            }
            cut_line(s, [0.0, y], [4000.0, y])?;
            cut_line(s, [0.0, y + 300.0], [4000.0, y + 300.0])?;
            Ok(())
        };
        slab(&mut s, "ROOF", 2700.0)?;
        slab(&mut s, "FLOOR", -300.0)?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        cut_line(&mut s, [0.0, 0.0], [0.0, 2700.0])?;
        cut_line(&mut s, [200.0, 0.0], [200.0, 2700.0])?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        for (detail, tip, bubble) in [(rd, [2000.0, 3000.0], [2000.0, 4000.0]), (wd, [0.0, 1350.0], [-1000.0, 1350.0])] {
            s.execute(
                "detailtag",
                &json!({ "detailViewId": detail.0, "tip": {"x": tip[0], "y": tip[1]}, "bubble": {"x": bubble[0], "y": bubble[1]} }),
            )?;
        }
        let before = view_handles(&s)?;
        s.execute("detailtag", &json!({ "detailViewId": fd.0, "tip": {"x": 2000.0, "y": -300.0}, "bubble": {"x": 2000.0, "y": -1300.0} }))?;
        let floor_tag = view_handles(&s)?.into_iter().filter(|h| !before.contains(h)).collect();
        Ok((s, plan, sec, [wd, fd, rd], floor_tag))
    }

    #[test]
    fn a_section_tags_its_wall_floor_and_roof_with_their_own_letters() -> R {
        let (mut s, _, sec, [wd, fd, rd], _) = built_section()?;
        s.execute("sheetset", &json!({}))?;
        let paper = crate::sheets::sheet_refs(s.doc()?, &[(sec, view_block_name(sec))]).first().map(|r| r.2.clone()).ok_or("no sheet")?;
        let paper = cadcraft_doc::Space::Paper(paper);
        let opts = cadcraft_render::Options::default();
        let shown = |s: &Session| -> T<[usize; 2]> {
            let d = s.doc()?;
            let edited = crate::annotations::draw(d, &cadcraft_doc::Space::Block(view_block_name(sec)), &opts);
            Ok([edited.prims.len(), cadcraft_render::build_plot(d, &paper, &opts).prims.len()])
        };
        let (n, before) = (undo_len(&s)?, shown(&s)?);
        let r = s.execute("walltags", &json!({ "viewId": sec.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(r["message"], "3 wall tags on A-A.", "{r}");
        let after = shown(&s)?;
        assert!(after[0] > before[0] && after[1] > before[1], "on screen and on the sheet: {before:?} {after:?}");
        // Each hexagon is beside the middle of its run, inside: half the width plus 400 × k.
        let f = k(view_scale(s.doc()?, &read_document(s.doc()?)?, sec));
        let off = 400.0 * f;
        assert_eq!(
            sorted(hexagons(&s, sec)?),
            sorted(vec![tag((200.0 + off).round(), 1350.0, "W1"), tag(2000.0, off.round(), "F1"), tag(2000.0, (2700.0 - off).round(), "R1")]),
        );
        s.execute("walltypes", &json!({}))?;
        assert_eq!(wall_type_rows(s.doc()?).iter().map(|r| r.detail).collect::<Vec<_>>(), [wd, fd, rd]);
        let marks: Vec<[String; 2]> = body(&s)?.iter().map(|r| [r[0].clone(), r[1].clone()]).collect();
        assert_eq!(marks, [["W1", "WD"], ["F1", "FD"], ["R1", "RD"]]);
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.wall_tag_plans, [sec]);
        assert!(crate::annotations::settled(&back)?, "the observer would change nothing after a round trip");
        s.execute("walltags", &json!({ "viewId": sec.0, "off": true }))?;
        assert!(hexagons(&s, sec)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_floor_between_the_walls_under_and_on_it_is_f_in_the_section_and_on_a604() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        let fd = edge_detail_cut(&mut s, "FD", [20.0, 300.0], "vertical")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let before = view_handles(&s)?;
        let walls = [[0.0, 0.0, 200.0, 2700.0], [3800.0, 0.0, 4000.0, 2700.0], [0.0, 3000.0, 200.0, 5400.0], [3800.0, 3000.0, 4000.0, 5400.0]];
        for (layer, rects) in [("WALL-EXT", &walls[..]), ("FLOOR", &[[0.0, 2700.0, 4000.0, 3000.0]][..])] {
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
            for [x0, y0, x1, y1] in rects {
                s.execute("pline", &json!({ "vertices": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "closed": true }))?;
            }
        }
        let cut: Vec<String> = view_handles(&s)?.iter().filter(|h| !before.contains(h)).map(|h| format!("{:X}", h.0)).collect();
        s.execute("setrole", &json!({ "handles": cut, "role": "cut" }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": fd.0, "tip": {"x": 2000.0, "y": 3000.0}, "bubble": {"x": 2000.0, "y": 3600.0} }))?;
        s.execute("walltags", &json!({ "viewId": sec.0 }))?;
        let marks: Vec<String> = hexagons(&s, sec)?.into_iter().map(|h| h.2).collect();
        assert!(!marks.is_empty() && marks.iter().all(|m| m == "F1"), "{marks:?}");
        s.execute("walltypes", &json!({}))?;
        assert_eq!(body(&s)?.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), ["F1"]);
        Ok(())
    }

    /// A detail belongs to plans or to sections, never both, so two sections share this one.
    #[test]
    fn a_detail_first_met_on_a_wall_is_w_on_another_sections_floor_too() -> R {
        let (mut s, plan, sec, [wd, ..], _) = built_section()?;
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "B-B", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 1000}, "cutTo": {"x": 5000, "y": 1000} }),
        )?;
        let other = id(&r)?;
        s.execute("editview", &json!({ "viewId": other.0 }))?;
        s.execute("layer.current", &json!({ "name": "FLOOR" }))?;
        cut_line(&mut s, [0.0, -200.0], [4000.0, -200.0])?;
        cut_line(&mut s, [0.0, 0.0], [4000.0, 0.0])?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": wd.0, "tip": {"x": 2000.0, "y": -200.0}, "bubble": {"x": 2000.0, "y": -1000.0} }))?;
        for v in [sec, other] {
            s.execute("walltags", &json!({ "viewId": v.0 }))?;
        }
        let marks = |v: Id| -> T<Vec<String>> {
            let mut m: Vec<String> = hexagons(&s, v)?.into_iter().map(|h| h.2).collect();
            m.sort();
            Ok(m)
        };
        assert_eq!(marks(sec)?, ["F1", "R1", "W1"]);
        assert_eq!(marks(other)?, ["W1"], "the floor keeps the wall's mark");
        Ok(())
    }

    #[test]
    fn a_detail_tag_moved_to_another_floor_takes_its_mark_along_in_one_step() -> R {
        let (mut s, _, sec, _, floor_tag) = built_section()?;
        s.execute("layer.current", &json!({ "name": "FLOOR" }))?;
        for x in [6000.0, 12000.0] {
            cut_line(&mut s, [x, -300.0], [x + 4000.0, -300.0])?;
            cut_line(&mut s, [x, 0.0], [x + 4000.0, 0.0])?;
        }
        let fd2 = edge_detail_cut(&mut s, "FD2", [40.0, 300.0], "vertical")?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": fd2.0, "tip": {"x": 7000.0, "y": -300.0}, "bubble": {"x": 7000.0, "y": -1300.0} }))?;
        s.execute("walltags", &json!({ "viewId": sec.0 }))?;
        let floors = |s: &Session| -> T<Vec<(f64, String)>> {
            Ok(sorted(hexagons(s, sec)?).into_iter().filter(|h| h.2.starts_with('F')).map(|h| (h.0, h.2)).collect())
        };
        let before = floors(&s)?;
        assert_eq!(before, [(2000.0, "F1".to_owned()), (8000.0, "F2".to_owned())]);
        let n = undo_len(&s)?;
        s.execute("erase", &json!({ "handles": floor_tag.iter().map(|h| format!("{:X}", h.0)).collect::<Vec<_>>() }))?;
        assert_eq!(undo_len(&s)?, n + 1, "the tag and the marks are one step");
        let after = floors(&s)?;
        assert!(after.contains(&(8000.0, "F1".to_owned())), "FD2 is the only floor type left: {after:?}");
        s.undo()?;
        assert_eq!(floors(&s)?, before);
        // FD's tag goes to the third floor, so FD2's floor is met first.
        let hs: Vec<String> = floor_tag.iter().map(|h| format!("{:X}", h.0)).collect();
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": hs, "delta": [12000, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "the move and its marks are one step");
        assert_eq!(floors(&s)?, [(8000.0, "F1".to_owned()), (14000.0, "F2".to_owned())]);
        Ok(())
    }

    #[test]
    fn walltags_refuses_an_elevation_and_a_floating_section_with_no_undo_step() -> R {
        let (mut s, plan, _, _, _) = built_section()?;
        let r = s.execute(
            "newelevationline",
            &json!({ "name": "South", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": -2000}, "cutTo": {"x": 5000, "y": -2000} }),
        )?;
        let elevation = id(&r)?;
        s.execute("editview", &json!({ "viewId": elevation.0 }))?;
        let n = undo_len(&s)?;
        let e = s.execute("walltags", &json!({})).err().ok_or("accepted")?.to_string();
        assert!(e.contains("WALLTAGS tags plans and sections only"), "{e}");
        assert_eq!(undo_len(&s)?, n);
        assert!(read_document(s.doc()?)?.wall_tag_plans.is_empty());
        let mut doc = read_document(s.doc()?)?;
        for v in &mut doc.views {
            if let AnyView::Vertical(x) = v {
                x.placement = None;
            }
        }
        let section = doc.views.iter().find(|v| is_section(v)).ok_or("no section")?.id();
        assert!(check_view(&doc, section).is_err_and(|e| e.contains("A-A is floating: place it")));
        Ok(())
    }

    /// `name` as the current layer, made when the drawing has none.
    fn on_layer(s: &mut Session, name: &str) -> R {
        if s.execute("layer.new", &json!({ "name": name, "current": true })).is_err() {
            s.execute("layer.current", &json!({ "name": name }))?;
        }
        Ok(())
    }

    /// An edge detail `name` drawn in `cut` (`plan` or `vertical`): a reference (0,0)–(1000,0) of
    /// `kind`, alone on layer 0, and a line across at each of `lines`' offsets, on its layer.
    fn layered_detail(s: &mut Session, name: &str, cut: &str, kind: &str, lines: &[(&str, f64)]) -> T<Id> {
        let d = id(&s.execute("newdetail", &json!({ "name": name, "cutDirection": cut }))?)?;
        s.execute("editview", &json!({ "viewId": d.0 }))?;
        on_layer(s, "0")?;
        let r = line(s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": kind }))?;
        for &(layer, y) in lines {
            on_layer(s, layer)?;
            line(s, [0.0, y], [1000.0, y])?;
        }
        Ok(d)
    }

    /// Repeats a new STUD at `pitch` along detail `detail`.
    fn add_repeat(s: &mut Session, detail: Id, pitch: f64) -> R {
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        on_layer(s, "STUD")?;
        let before = view_handles(s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 150], [100, 150]], "closed": true }))?;
        let stud = view_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = view_handles(s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [100.0 + pitch, 0], "at": [300, -300] }))?;
        let dim = view_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": dim.hex(), "handles": [stud.hex()] }))?;
        Ok(())
    }

    /// 20 CLAD then 180 GYP from the reference face.
    const PLAN_WALL: [(&str, f64); 2] = [("CLAD", 20.0), ("GYP", 200.0)];

    /// A placed plan with a closed 5000 × 4000 room of 200 mm walls, and a section `A-A` with one
    /// 200 mm wall at x 0..200; observers installed. `plans` plan details of [`PLAN_WALL`], `P1` on
    /// the bottom wall and `P2` on the top one, and a vertical detail `S1` of `section` (its
    /// reference's kind and its lines) on the section's wall. Returns (session, plan, section, the plan
    /// details, S1).
    fn plan_and_section(plans: usize, section: (&str, &[(&str, f64)])) -> T<(Session, Id, Id, Vec<Id>, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        let details = (1..=plans).map(|i| layered_detail(&mut s, &format!("P{i}"), "plan", "exterior_face", &PLAN_WALL)).collect::<T<Vec<_>>>()?;
        let s1 = layered_detail(&mut s, "S1", "vertical", section.0, section.1)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = id(&r)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        on_layer(&mut s, "WALL-EXT")?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3800], [200, 3800]], "closed": true }))?;
        on_layer(&mut s, "TAGS")?;
        for (detail, (y, bubble)) in details.iter().zip([(0.0, -1000.0), (4000.0, 5000.0)]) {
            s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500.0, "y": y}, "bubble": {"x": 2500.0, "y": bubble} }))?;
        }
        section_wall(&mut s, sec, s1, 0.0)?;
        Ok((s, plan, sec, details, s1))
    }

    /// Draws a 200 mm wall 2700 high in section `sec`, its outer face at `x`, tagged with `detail`.
    fn section_wall(s: &mut Session, sec: Id, detail: Id, x: f64) -> R {
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        on_layer(s, "WALL-EXT")?;
        cut_line(s, [x, 0.0], [x, 2700.0])?;
        cut_line(s, [x + 200.0, 0.0], [x + 200.0, 2700.0])?;
        on_layer(s, "TAGS")?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": x, "y": 1350.0}, "bubble": {"x": x - 1000.0, "y": 1350.0} }))?;
        Ok(())
    }

    /// Each row's mark, details and repeats.
    fn listed(s: &Session) -> T<Vec<[String; 3]>> {
        Ok(wall_type_rows(s.doc()?).into_iter().map(|r| [r.mark, r.name, r.repeats]).collect())
    }

    /// The marks on `view`'s wall tags, each once.
    fn marks_on(s: &Session, view: Id) -> T<Vec<String>> {
        let mut m: Vec<String> = hexagons(s, view)?.into_iter().map(|h| h.2).collect();
        m.sort();
        m.dedup();
        Ok(m)
    }

    #[test]
    fn a_wall_detailed_in_plan_and_in_section_is_one_type_with_one_mark() -> R {
        let (mut s, plan, sec, details, s1) = plan_and_section(1, ("exterior_face", &PLAN_WALL))?;
        assert_eq!(wall_type_rows(s.doc()?).iter().map(|r| r.detail).collect::<Vec<_>>(), details, "the plan detail's row");
        for v in [plan, sec] {
            s.execute("walltags", &json!({ "viewId": v.0 }))?;
            assert_eq!(marks_on(&s, v)?, ["W1"]);
        }
        let r = s.execute("walltypes", &json!({}))?;
        assert_eq!(r["rows"][0]["detail"], "P1, S1", "{r}");
        assert_eq!(body(&s)?, [["W1", "P1, S1", "20 CLAD · 180 GYP", "200", "", "Ground Floor, A-A"]]);
        s.execute("sheetset", &json!({}))?;
        let stale = |s: &mut Session| -> T<Vec<String>> {
            let r = s.execute("setcheck", &json!({}))?;
            let texts = r["findings"].as_array().ok_or("no findings")?.iter().filter_map(|f| f["text"].as_str());
            Ok(texts.filter(|t| t.contains(WALL_TYPES_TITLE)).map(str::to_owned).collect())
        };
        assert!(stale(&mut s)?.is_empty(), "{:?}", stale(&mut s)?);
        // One more line makes S1 a 210 mm wall: it takes its own mark, and the table is behind.
        s.execute("editview", &json!({ "viewId": s1.0 }))?;
        on_layer(&mut s, "GYP")?;
        line(&mut s, [0.0, 210.0], [1000.0, 210.0])?;
        assert_eq!((marks_on(&s, plan)?, marks_on(&s, sec)?), (vec!["W1".to_owned()], vec!["W2".to_owned()]));
        assert_eq!(stale(&mut s)?.len(), 1, "{:?}", stale(&mut s)?);
        Ok(())
    }

    #[test]
    fn a_section_detail_joins_only_when_its_build_up_reads_the_same() -> R {
        let own = [["W1", "P1", ""], ["W2", "S1", ""]];
        let exterior = "exterior_face";
        let (s, ..) = plan_and_section(1, (exterior, &[("CLAD", 20.0), ("GYP", 201.0)]))?;
        assert_eq!(listed(&s)?, own, "1 mm thicker");
        let (s, ..) = plan_and_section(1, (exterior, &[("GYP", 180.0), ("CLAD", 200.0)]))?;
        assert_eq!(listed(&s)?, own, "the layers the other way round");
        let (s, ..) = plan_and_section(1, ("interior_face", &PLAN_WALL))?;
        assert_eq!(listed(&s)?, own, "read from the other face");
        let (s, ..) = plan_and_section(1, (exterior, &[("CLAD", 20.0), ("GYP", 200.4)]))?;
        assert_eq!(listed(&s)?, [["W1", "P1, S1", ""]], "the same in whole mm");
        Ok(())
    }

    #[test]
    fn a_section_detail_reading_like_two_plan_types_joins_neither() -> R {
        let (mut s, _, _, details, s1) = plan_and_section(2, ("exterior_face", &PLAN_WALL))?;
        for (detail, pitch) in details.iter().zip([406.0, 610.0]) {
            add_repeat(&mut s, *detail, pitch)?;
        }
        let rows = |s: &Session| -> T<Vec<[String; 2]>> {
            let mut rows: Vec<[String; 2]> = listed(s)?.into_iter().map(|[_, name, repeats]| [name, repeats]).collect();
            rows.sort();
            Ok(rows)
        };
        assert_eq!(rows(&s)?, [["P1", "STUD @ 406"], ["P2", "STUD @ 610"], ["S1", ""]]);
        add_repeat(&mut s, s1, 610.0)?;
        assert_eq!(rows(&s)?, [["P1", "STUD @ 406"], ["P2", "STUD @ 610"], ["S1", "STUD @ 610"]]);
        Ok(())
    }

    #[test]
    fn repeats_keep_two_details_apart_only_when_both_have_them_and_they_differ() -> R {
        let (mut s, _, sec, details, s1) = plan_and_section(1, ("exterior_face", &PLAN_WALL))?;
        let p1 = *details.first().ok_or("no P1")?;
        add_repeat(&mut s, s1, 406.0)?;
        assert_eq!(listed(&s)?, [["W1", "P1, S1", "STUD @ 406"]], "the section detail's, the plan one having none");
        // A second section detail with studs of its own cannot be the type that lists S1's.
        let s2 = layered_detail(&mut s, "S2", "vertical", "exterior_face", &PLAN_WALL)?;
        add_repeat(&mut s, s2, 610.0)?;
        section_wall(&mut s, sec, s2, 3000.0)?;
        assert_eq!(listed(&s)?, [["W1", "P1, S1", "STUD @ 406"], ["W2", "S2", "STUD @ 610"]]);
        add_repeat(&mut s, p1, 610.0)?;
        assert_eq!(listed(&s)?, [["W1", "P1, S2", "STUD @ 610"], ["W2", "S1", "STUD @ 406"]], "the plan detail's own decide");
        Ok(())
    }

    #[test]
    fn a_floor_and_a_roof_built_like_a_plan_wall_keep_their_letters() -> R {
        let (mut s, plan, ..) = built_section()?;
        // FD and RD read `300 GYP` too, WD `200 GYP`.
        let pd = edge_detail(&mut s, "PD", [150.0, 300.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        on_layer(&mut s, "WALL-EXT")?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[300, 300], [4700, 300], [4700, 3700], [300, 3700]], "closed": true }))?;
        on_layer(&mut s, "TAGS")?;
        s.execute("detailtag", &json!({ "detailViewId": pd.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 2500.0, "y": -1000.0} }))?;
        let rows: Vec<[String; 3]> = wall_type_rows(s.doc()?).into_iter().map(|r| [r.mark, r.name, r.build_up]).collect();
        assert_eq!(rows, [["W1", "PD", "300 GYP"], ["W2", "WD", "200 GYP"], ["F1", "FD", "300 GYP"], ["R1", "RD", "300 GYP"]]);
        Ok(())
    }
}
