//! SHEETSET (LAMB T627): the automatic first try at the whole drawing set. Every placed plan that
//! no sheet shows yet gets a sheet of its own — `A101`, `A102`, … by level order, then document
//! order. Before them each site plan ([`crate::schema::LambDocument::is_site_plan`], LAMB T813) with
//! something drawn in it gets one likewise, on `A100` when that is free. After them each ceiling plan
//! ([`crate::sheets::ceiling_shown`], LAMB T874) with walls to show or something drawn in it takes the next free `A1nn`,
//! in level order, and has no framing sheet. The drawn elevations and sections no sheet shows yet share new sheets, elevations `A201`,
//! … and sections `A301`, …, packed in rows in document order ([`crate::sheets::pack_verticals`],
//! LAMB T647), so each is numbered on its sheet in that order; an undrawn one has nothing to size a
//! viewport from and gets a sheet of its own after them. A rerun's new views go on a new sheet and
//! existing sheets are left alone. The unplaced assigned details are packed onto detail sheets
//! `A501`, …, exactly as DETAILSHEETS does ([`crate::detailsheets::lay_detail_sheets`]). Plan sheets
//! show the outline only: the walls as their details build them go on framing sheets `A401`, …
//! (LAMB T635), one per placed view with an assembly block, plans in level order and then
//! verticals in document order, each showing only that block. SHEETSET does not generate
//! assemblies, so no block means no framing sheet. Floating plans, unplaced vertical views and
//! untagged details are left alone; a view already on a sheet, or an assembly already in a
//! viewport, is skipped and counted. The set's layouts (every sheet number, `S101` and
//! `C-100` included: [`crate::titleblock::is_sheet_name`]) then lead the layout tabs,
//! every other layout after them in its previous order, so PLOT `layouts: "all"` and PUBLISH run in
//! set order. Sheets that existed before the run keep their relative order, however SHEETORDER left
//! it; each new one goes straight after the last set sheet whose name sorts below it, so a set never
//! reordered stays in name order.
//!
//! The set opens on a drawing list and ends on the BOM (LAMB T636), both rewritten by this command
//! alone, so a sheet renamed by hand shows at the next run. `A001` holds a `Drawing List` table
//! (`Sheet | Title | Rev`) of every set sheet in tab order, itself included, titled by
//! [`crate::titleblock::sheet_title`], its `Rev` the latest issue that sheet's own title strip lists
//! (blank when none, LAMB T695); it is made once another set sheet exists. `A601` holds the
//! [`crate::bom`] table when there is framing to count; with none an existing one is left alone.
//! `A602` holds the [`crate::schedule`] opening schedule (LAMB T639) likewise, when a placed plan has
//! openings, `A603` the [`crate::rooms`] room schedule (LAMB T657) when a plan has named rooms, and
//! `A604` the [`crate::walltypes`] Wall Types legend (LAMB T688) when a wall has an edge detail, and
//! `A605` the [`crate::floorareas`] table (LAMB T803) when a placed plan's walls close. A schedule made
//! here goes under the one before it instead when it fits there ([`crate::longtable`], LAMB T828), its own
//! number then left out; a sheet with several is titled `Schedules`, and the message names it once.
//! The set's general notes ([`crate::titleblock`], `generalnote`) go on `A001` too, as a `General
//! Notes` table right of the Drawing List. Below the Drawing List `A001` carries a `Legend` of the generated
//! symbols the set uses ([`crate::legend`], LAMB T696), made, updated or removed the same way. Each table is compared with what it would become and replaced, at its own corner, only when its
//! text or its row heights differ, a row being as tall as its text ([`crate::bom::fit_rows`], LAMB
//! T811). The BOM, the opening and room schedules and the wall types continue in further parts and on
//! sheets `A611`, …, and the general notes on `A002`, …, when longer than their sheet
//! ([`crate::longtable`], LAMB T799), each such sheet
//! listed and bookmarked by its first part's title and named in the message as removed once it is no
//! longer needed. Any other table taller than the sheet is written whole and the message says it runs off.
//! All of it is one undo step; nothing to change changes nothing.
//!
//! A viewport on a set sheet whose content has outgrown it is refit (LAMB T643,
//! [`crate::sheets::refit_viewport`]): re-centred, or taken to a larger scale when that is not
//! enough, in the same undo step and before the tables and the PDF. Its size and place on the sheet
//! stay, so a detail on a packed sheet shrinks rather than re-packing the sheet. A viewport naming
//! a view no longer placed or no longer in the project stays as it is and the message names it.
//!
//! `sheetset {pdf?}` (`sset`) returns `{sheets: [{layout, group, viewIds}], alreadyOnSheets,
//! refit: [{layout, view, scale}], weighted, pdf?, message}`, `weighted` counting the lines this run
//! stamped with a lineweight and `group` being `list`, `notes`, `legend`, `bom` or `schedule` for a table made
//! or updated, with no `viewIds`.
//! With `pdf`, every set sheet in tab order is plotted to that one PDF, a page and a bookmark
//! per sheet, whether or not this run placed anything, and `proposedLines` counts the unaccepted
//! AI lines in the views those sheets show: a plot ignores their ghost transparency, so the
//! message says they plot as drawn. Nothing is hidden. The session's observers run on a changed
//! drawing before it plots, so the PDF has the titles and annotation for the scales it shows.
//!
//! Older sheets come along for plotting (LAMB T645), in the same undo step: a viewport naming a
//! view or an assembly that is still on layer `0` moves to [`VPORT_LAYER`], and a set sheet with
//! no plot style table takes monochrome. A table a user chose stays, a foreign viewport stays.
//!
//! The sheets plot in black, so weight is what separates a cut wall from what lies beyond (LAMB
//! T646). In the same undo step, each entity in the view block of a placed plan or vertical takes a
//! lineweight from its resolved role: `Cut` 0.50 mm, `Annotation` 0.18 mm, `Datum` and `Reference`
//! 0.13 mm, and `Seen` and anything else none, which plots at the default 0.25 mm. The weight is
//! stamped on the entity, since one layer holds different roles in different views, and stays
//! visible in DXF, DWG and Properties. Only an entity that is ByLayer on a layer whose lineweight is
//! `Default` takes one (layer `0` plots through the view's own layer, so that layer decides): a
//! weight chosen on the entity or the layer stands. Generated annotation has
//! the weight of its role from the same table when it is written ([`crate::annotations`], LAMB T832).
//! Details, assembly blocks and paper space are not stamped. A stamp is not revisited: an entity whose role changes later
//! keeps its weight until it is set back to ByLayer.
//!
//! With `pdf` the message ends with how many things [`crate::setcheck`] (LAMB T805) finds, when any.
//!
//! SHEETSIZE (LAMB T633): `sheetsize {paper}` (`ssize`) sets the one project setting new sheets
//! take their paper from ([`crate::sheets::sheet_page`]), in one undo step, and returns
//! `{paper, widthMm, heightMm, message}` with the landscape sheet size. Existing sheets are never
//! resized or re-flowed.
//!
//! SHEETORDER (LAMB T651): `sheetorder {layout, step?, before?, after?}` (`sord`) changes the plot
//! order, which is `Layout.tab_order`, in one undo step, and returns `{order, message}` with the
//! layout names in tab order. `step` (-1 or 1) swaps with the previous or next LAMB sheet, other
//! layouts keeping their tab numbers, and changes nothing at either end. `before` or `after` puts
//! `layout` next to the named layout and renumbers every layout from the same base. Exactly one of
//! the three is required. `A001`'s Drawing List follows at the next SHEETSET.
//!
//! ENLARGEDSHEET (LAMB T654): `enlargedsheet {viewId, from, to, scale?, show?}` (`esheet`) puts the
//! view-local window `from`..`to` of a placed plan, section or elevation on a new sheet in the view's
//! group, in one undo step, and returns `{layout, viewId, scale, show, viewport, message}`. `show` is
//! `assembly` or `view`, by default `assembly` when the view has an assembly block. Without `scale`
//! it is the smallest standard denominator, not below 1:5, at which the window fits the sheet above
//! the drawing title; a given one that does not fit refuses and names the one that does. The viewport
//! is the window at that scale ([`crate::sheets::create_enlarged_sheet`]) and SHEETSET never refits
//! it. Annotation stays sized for the view's own sheet, so it reads larger here. The sheet plots
//! straight after the sheet showing the view, its framing sheet for `assembly`, and after any
//! enlargements of that view already there; with no such sheet, at the end of the set.

use cadcraft_doc::{Drawing, EntityKind, Handle, Lineweight, LwPolyline, MONOCHROME_CTB, Space, Table};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2, Vec3};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::geometry::Point2;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::entities::LineRole;
use lamb_core::model::{AnyView, Id, VerticalIntent};
use serde_json::{Value, json};

use crate::bom::{self, Refreshed};
use crate::commands::{bad, edited_view, id_value, name_input, other, point_param};
use crate::detailsheets::{lay_detail_sheets, next_sheet_name};
use crate::floorareas::{self, FLOOR_AREAS_TITLE, refresh_floor_areas};
use crate::longtable::{self, SheetChange};
use crate::project::DrawingProject;
use crate::rooms::{self, refresh_room_schedule};
use crate::schedule::{self, refresh_opening_schedule};
use crate::schema::{LambDocument, assembly_block_name, read_document, read_entity_data, view_block_name, write_document};
use crate::sheets::{
    DEFAULT_SHEET_PAPER, VPORT_LAYER, ceiling_shown, create_enlarged_sheet, create_packed_sheet, create_sheet, enlarged_area, enlarged_scale,
    ensure_vport_layer, pack_verticals, refit_viewport, sheet_paper_size, view_drawn, view_placed, view_sheet_ref, viewport_scale, window_fits,
};
use crate::titleblock::{is_lamb_sheet, is_sheet_name, refresh_notes, sheet_issues, sheet_title, typed_title};
use crate::vptitles::scale_label;
use crate::walltypes::{self, refresh_wall_types};

const PLAN_PREFIX: &str = "A1";
const ELEVATION_PREFIX: &str = "A2";
const SECTION_PREFIX: &str = "A3";
const FRAMING_PREFIX: &str = "A4";
const DETAIL_PREFIX: &str = "A5";
const ELEVATION_GROUP: &str = "elevation";
const SECTION_GROUP: &str = "section";
const FRAMING_GROUP: &str = "framing";
const SITE_GROUP: &str = "site";
const CEILING_GROUP: &str = "ceiling";
/// The first site plan's sheet, ahead of the plans'.
const SITE_SHEET: &str = "A100";
pub(crate) const LIST_SHEET: &str = "A001";
pub(crate) const LIST_TITLE: &str = "Drawing List";
pub(crate) const LIST_COL_WIDTHS: [f64; 3] = [30.0, 150.0, 15.0];

/// The drawn site plans, the placed plans, the ceiling plans with something to show, the placed elevations and sections, then the placed views with an assembly block (plans
/// in level order, then verticals in document order), as (group, prefix, [(view, name)]) in set
/// order.
fn set_views(d: &Drawing) -> Result<Vec<(&'static str, &'static str, Vec<(Id, String)>)>> {
    let doc = read_document(d).map_err(other)?;
    let level_order = |level: Id| doc.levels.iter().find(|l| l.id == level).map_or(f64::INFINITY, |l| l.order);
    let site = doc.views.iter().filter(|v| doc.is_site_plan(v.id()) && view_drawn(d, v.id())).map(|v| (v.id(), v.name().to_owned())).collect();
    let (mut plans, mut ceilings): (Vec<(f64, Id, String)>, Vec<(f64, Id, String)>) = (Vec::new(), Vec::new());
    let (mut elevations, mut sections, mut verticals) = (Vec::new(), Vec::new(), Vec::new());
    for v in &doc.views {
        match v {
            AnyView::Plan(p) => {
                if let Some(lamb_core::model::Placement::Plan { level_id, .. }) = &p.placement {
                    let plan = (level_order(*level_id), p.id, p.name.clone());
                    if !doc.is_ceiling_plan(p.id) {
                        plans.push(plan);
                    } else if ceiling_shown(d, p.id) {
                        ceilings.push(plan);
                    }
                }
            }
            AnyView::Vertical(x) if x.placement.is_some() => {
                verticals.push((x.id, x.name.clone()));
                match x.intent {
                    VerticalIntent::Elevation => elevations.push((x.id, x.name.clone())),
                    VerticalIntent::Section => sections.push((x.id, x.name.clone())),
                }
            }
            _ => {}
        }
    }
    let by_level = |mut views: Vec<(f64, Id, String)>| -> Vec<(Id, String)> {
        views.sort_by(|a, b| a.0.total_cmp(&b.0)); // stable: document order within a level
        views.into_iter().map(|(_, id, n)| (id, n)).collect()
    };
    let (plans, ceilings) = (by_level(plans), by_level(ceilings));
    let framing = plans.iter().chain(&verticals).filter(|(id, _)| d.block(&assembly_block_name(*id)).is_some()).cloned().collect();
    Ok(vec![
        (SITE_GROUP, PLAN_PREFIX, site),
        ("plan", PLAN_PREFIX, plans),
        (CEILING_GROUP, PLAN_PREFIX, ceilings),
        (ELEVATION_GROUP, ELEVATION_PREFIX, elevations),
        (SECTION_GROUP, SECTION_PREFIX, sections),
        (FRAMING_GROUP, FRAMING_PREFIX, framing),
    ])
}

/// Whether some viewport on some layout shows `view`'s assembly block.
fn assembly_on_sheet(d: &Drawing, view: Id) -> bool {
    d.layouts.iter().flat_map(|l| l.entities.iter()).any(|e| {
        matches!(e.kind, EntityKind::Viewport(_)) && read_entity_data(&e.common).is_ok_and(|data| !data.enlarged && data.assembly_of == Some(view))
    })
}

/// Every layout's name in tab order.
pub(crate) fn tab_names(d: &Drawing) -> Vec<String> {
    let mut ls: Vec<_> = d.layouts.iter().collect();
    ls.sort_by_key(|l| l.tab_order);
    ls.into_iter().map(|l| l.name.clone()).collect()
}

/// Numbers the layouts in `order` up from the lowest tab number they have now.
pub(crate) fn renumber_tabs(d: &mut Drawing, order: &[String]) {
    let base = d.layouts.iter().map(|l| l.tab_order).min().unwrap_or(0);
    for (k, name) in order.iter().enumerate() {
        if let Some(l) = d.layouts.iter_mut().find(|l| l.name == *name) {
            l.tab_order = base + k as u32;
        }
    }
}

/// Renumbers the layout tabs: set sheets first, every other layout after them in its previous
/// relative order. The set sheets named in `known` keep their relative order; each other one, in
/// name order, goes straight after the last set sheet whose name sorts below it, or to the front.
fn order_tabs(d: &mut Drawing, known: &[String]) {
    let (set, others): (Vec<String>, Vec<String>) = tab_names(d).into_iter().partition(|n| is_sheet_name(n));
    let (mut order, mut new): (Vec<String>, Vec<String>) = set.into_iter().partition(|n| known.contains(n));
    new.sort();
    for name in new {
        let at = order.iter().rposition(|o| *o < name).map_or(0, |k| k + 1);
        order.insert(at, name);
    }
    order.extend(others);
    renumber_tabs(d, &order);
}

/// The set sheets in tab order.
pub(crate) fn set_sheets(d: &Drawing) -> Vec<String> {
    let mut ls: Vec<_> = d.layouts.iter().filter(|l| is_sheet_name(&l.name)).collect();
    ls.sort_by_key(|l| l.tab_order);
    ls.into_iter().map(|l| l.name.clone()).collect()
}

/// Brings the list on `A001`, which stands, up to the set sheets, once there is another to list. Orders the tabs first,
/// since the list follows them; `known` is as for [`order_tabs`].
fn refresh_list(d: &mut Drawing, known: &[String]) -> Result<Option<Refreshed>> {
    if set_sheets(d).iter().all(|n| n == LIST_SHEET) {
        return Ok(None);
    }
    order_tabs(d, known);
    let Some(want) = list_table(d, Point2 { x: 0.0, y: 0.0 })? else { return Ok(None) };
    bom::refresh_table(d, LIST_SHEET, LIST_TITLE, None, &|at| Table { insert: Vec3::new(at.x, at.y, 0.0), ..want.clone() })
}

/// The Drawing List of the set sheets as they stand, its top-left corner at `at` (paper mm); `None`
/// with no sheet but its own to list.
pub(crate) fn list_table(d: &Drawing, at: Point2) -> Result<Option<Table>> {
    if set_sheets(d).iter().all(|n| n == LIST_SHEET) {
        return Ok(None);
    }
    let issues = read_document(d).map_err(other)?.sheet_info.map(|i| i.issues).unwrap_or_default();
    // A sheet's Rev is the latest issue its own title strip lists, so the two always agree.
    let rev = |n: &str| {
        let latest = d.layout(n).and_then(|l| sheet_issues(&issues, l).iter().map(|i| i.number).max());
        latest.map(|n| n.to_string()).unwrap_or_default()
    };
    let rows: Vec<Vec<String>> = set_titles(d)?
        .into_iter()
        .map(|(n, t)| {
            let r = rev(&n);
            vec![n, t, r]
        })
        .collect();
    Ok(Some(bom::schedule_table(LIST_TITLE, &["Sheet", "Title", "Rev"], &LIST_COL_WIDTHS, &rows, at)))
}

/// Every set sheet in tab order, with its title.
fn set_titles(d: &Drawing) -> Result<Vec<(String, String)>> {
    let doc = read_document(d).map_err(other)?;
    // The list's own row names the table being written, which a new sheet does not hold yet.
    let title = |n: &str| if n == LIST_SHEET { typed_title(&doc, n).unwrap_or(LIST_TITLE).to_owned() } else { sheet_title(d, &doc, n) };
    Ok(set_sheets(d)
        .into_iter()
        .map(|n| {
            let t = title(&n);
            (n, t)
        })
        .collect())
}

/// The plot's `pageTitles`: each set sheet with a title of its own (a sheet with nothing to name
/// it is titled with its own name, which its bookmark already reads).
fn page_titles(d: &Drawing) -> Result<Value> {
    let titled = set_titles(d)?.into_iter().filter(|(n, t)| n != t).map(|(n, t)| (n, Value::String(t)));
    Ok(Value::Object(titled.collect()))
}

/// A table's part of the message and its `sheets` entry.
fn table_report(layout: &str, group: &str, title: &str, change: Refreshed) -> (String, Value) {
    let part = match change {
        Refreshed::Made => format!("{layout} {title}"),
        Refreshed::Updated => format!("{layout} {title} updated"),
    };
    (part, json!({ "layout": layout, "group": group, "viewIds": [] }))
}

/// Reports what a continued table did, a part of the message for each sheet and an entry in `sheets`
/// for each it was written on. Returns how many sheets it left.
fn report_long(group: &str, changes: Vec<SheetChange>, parts: &mut Vec<String>, sheets: &mut Vec<Value>) -> usize {
    let mut left = 0;
    for change in changes {
        if let Some(what) = change.what {
            let (part, sheet) = table_report(&change.layout, group, &change.title, what);
            parts.push(part);
            sheets.push(sheet);
        } else {
            parts.push(format!("{} {} removed", change.layout, change.title));
            left += 1;
        }
    }
    left
}

/// Brings the five schedules up to date in set order, each clear of those before it. A sheet several
/// are written on is named once, with their titles joined. Returns how many sheets they left.
fn refresh_schedules(d: &mut Drawing, parts: &mut Vec<String>, sheets: &mut Vec<Value>) -> Result<usize> {
    let areas = |d: &mut Drawing| -> Result<Vec<SheetChange>> {
        let what = refresh_floor_areas(d)?;
        let layout = longtable::home_of(d, floorareas::DEFAULT_LAYOUT, FLOOR_AREAS_TITLE);
        Ok(what.map(|w| SheetChange { layout, title: FLOOR_AREAS_TITLE.to_owned(), what: Some(w) }).into_iter().collect())
    };
    type Write<'a> = &'a dyn Fn(&mut Drawing) -> Result<Vec<SheetChange>>;
    let all: [(&str, &str, &str, Write<'_>); 5] = [
        ("bom", bom::DEFAULT_LAYOUT, bom::BOM_TITLE, &bom::refresh_bom),
        ("schedule", schedule::DEFAULT_LAYOUT, schedule::OPENING_TITLE, &refresh_opening_schedule),
        ("schedule", rooms::DEFAULT_LAYOUT, rooms::ROOM_TITLE, &refresh_room_schedule),
        ("schedule", walltypes::DEFAULT_LAYOUT, walltypes::WALL_TYPES_TITLE, &refresh_wall_types),
        ("schedule", floorareas::DEFAULT_LAYOUT, FLOOR_AREAS_TITLE, &areas),
    ];
    let mut left = 0;
    // (sheet, its part of the message), in the order the sheets were first written.
    let mut named: Vec<(String, String)> = Vec::new();
    let mut removed: Vec<String> = Vec::new();
    for (group, own, title, write) in all {
        let mut changes = write(d)?;
        // One with nothing left to list is not written again, but still makes way.
        changes.extend(longtable::settle(d, own, title)?);
        for change in changes {
            let mut said = Vec::new();
            let is_left = change.what.is_none();
            let layout = change.layout.clone();
            left += report_long(group, vec![change], &mut said, sheets);
            for part in said {
                if is_left {
                    removed.push(part);
                } else if let Some((_, text)) = named.iter_mut().find(|(l, _)| *l == layout) {
                    text.push_str(", ");
                    text.push_str(part.strip_prefix(&format!("{layout} ")).unwrap_or(&part));
                } else {
                    named.push((layout.clone(), part));
                }
            }
        }
    }
    parts.extend(named.into_iter().map(|(_, text)| text));
    parts.extend(removed);
    Ok(left)
}

/// Brings `A001` up to date — its Drawing List, General Notes and Legend, in that order — and puts
/// what changed at the front of what is reported. Returns how many sheets the notes left.
fn refresh_cover(d: &mut Drawing, known: &[String], parts: &mut Vec<String>, sheets: &mut Vec<Value>) -> Result<usize> {
    if set_sheets(d).iter().any(|n| n != LIST_SHEET) {
        bom::ensure_sheet_layout(d, LIST_SHEET)?;
    }
    // The notes' further sheets have rows in the list, so the notes are written first.
    let notes = refresh_notes(d)?;
    let (mut front, mut front_sheets) = (Vec::new(), Vec::new());
    let whole = |group: &str, title: &str, change: Option<Refreshed>, front: &mut Vec<String>, front_sheets: &mut Vec<Value>| {
        if let Some(change) = change {
            let (part, sheet) = table_report(LIST_SHEET, group, title, change);
            front.push(part);
            front_sheets.push(sheet);
        }
    };
    whole("list", LIST_TITLE, refresh_list(d, known)?, &mut front, &mut front_sheets);
    let left = report_long("notes", notes, &mut front, &mut front_sheets);
    whole("legend", crate::legend::LEGEND_TITLE, crate::legend::refresh_legend(d)?, &mut front, &mut front_sheets);
    parts.splice(0..0, front);
    sheets.splice(0..0, front_sheets);
    Ok(left)
}

/// Brings sheets made before they plotted as drawings along: LAMB viewports on layer `0` move to
/// [`VPORT_LAYER`] and set sheets without a plot style table take monochrome. Returns how many
/// sheets changed.
fn update_for_plotting(d: &mut Drawing) -> Result<usize> {
    let mut moved = Vec::new();
    let mut updated: Vec<String> = Vec::new();
    for layout in &d.layouts {
        let on_zero = d.space(&Space::Paper(layout.name.clone())).into_iter().flat_map(|store| store.iter()).filter(|e| {
            matches!(e.kind, EntityKind::Viewport(_))
                && e.common.layer == "0"
                && read_entity_data(&e.common).is_ok_and(|x| x.view_id.is_some() || x.assembly_of.is_some())
        });
        let before = moved.len();
        moved.extend(on_zero.map(|e| e.handle));
        if moved.len() > before {
            updated.push(layout.name.clone());
        }
    }
    if !moved.is_empty() {
        ensure_vport_layer(d);
    }
    for h in moved {
        d.modify_entity(h, |e| e.common.layer = VPORT_LAYER.to_owned()).map_err(other)?;
    }
    for layout in d.layouts.iter_mut().filter(|l| is_sheet_name(&l.name) && l.page.plot_style_table.is_empty()) {
        layout.page.plot_style_table = MONOCHROME_CTB.to_owned();
        if !updated.contains(&layout.name) {
            updated.push(layout.name.clone());
        }
    }
    Ok(updated.len())
}

/// The lineweight a view line, drawn or generated, plots at for its role; `None` keeps the default.
pub(crate) fn role_lineweight(role: LineRole) -> Option<Lineweight> {
    match role {
        LineRole::Cut => Some(Lineweight::Mm100(50)),
        LineRole::Annotation => Some(Lineweight::Mm100(18)),
        LineRole::Datum | LineRole::Reference => Some(Lineweight::Mm100(13)),
        _ => None,
    }
}

/// Stamps each entity in the view block of a placed plan or vertical, or a site plan, with its role's lineweight,
/// unless the entity or its layer has a weight chosen. Returns how many were stamped.
fn stamp_lineweights(d: &mut Drawing) -> Result<usize> {
    let mut stamps: Vec<(Handle, Lineweight)> = Vec::new();
    {
        let project = DrawingProject::new(d).map_err(other)?;
        for (group, _, views) in set_views(d)? {
            if group == FRAMING_GROUP {
                continue; // The same views again, for their assembly blocks.
            }
            for (view, _) in views {
                let block = view_block_name(view);
                for e in project.entities(view) {
                    let Some(weight) = role_lineweight(project.role_of(&e)) else { continue };
                    let handle = Handle(e.id.0);
                    // Layer 0 inside a block plots through the layer of the block's reference.
                    let layer = if e.layer_id == "0" { block.as_str() } else { e.layer_id };
                    if d.entity(handle).is_some_and(|x| x.common.lineweight == Lineweight::ByLayer)
                        && d.layer(layer).is_none_or(|l| l.lineweight == Lineweight::Default)
                    {
                        stamps.push((handle, weight));
                    }
                }
            }
        }
    }
    for (handle, weight) in &stamps {
        d.modify_entity(*handle, |e| e.common.lineweight = *weight).map_err(other)?;
    }
    Ok(stamps.len())
}

/// The unaccepted AI lines in the views the set sheets show.
fn proposed_lines(d: &Drawing) -> Result<usize> {
    Ok(proposed_by_view(d)?.into_iter().map(|(_, _, n)| n).sum())
}

/// Each view the set sheets show, with the first sheet that does, in tab order, and how many
/// unaccepted AI lines it has.
pub(crate) fn proposed_by_view(d: &Drawing) -> Result<Vec<(String, Id, usize)>> {
    let mut views: Vec<(String, Id)> = Vec::new();
    for name in set_sheets(d) {
        for e in d.space(&Space::Paper(name.clone())).into_iter().flat_map(|store| store.iter()) {
            if matches!(e.kind, EntityKind::Viewport(_))
                && let Some(v) = read_entity_data(&e.common).ok().and_then(|x| x.view_id)
                && !views.iter().any(|(_, seen)| *seen == v)
            {
                views.push((name.clone(), v));
            }
        }
    }
    let project = DrawingProject::new(d).map_err(other)?;
    let proposed = |v: Id| project.entities(v).filter(|e| e.ai_origin.is_some_and(|o| !o.accepted)).count();
    Ok(views
        .into_iter()
        .map(|(sheet, v)| {
            let n = proposed(v);
            (sheet, v, n)
        })
        .collect())
}

/// Refits every viewport on a set sheet that has outgrown its window, in sheet name order. Returns
/// the `refit` report, each refit as `A101 now 1:100`, and each viewport left alone because its view
/// is not placed as `A103 shows <name>, which is not placed`.
fn refit_viewports(d: &mut Drawing) -> Result<(Vec<Value>, Vec<String>, Vec<String>)> {
    let doc = read_document(d).map_err(other)?;
    let mut layouts: Vec<_> = d.layouts.iter().filter(|l| is_sheet_name(&l.name)).collect();
    layouts.sort_by(|a, b| a.name.cmp(&b.name));
    let mut changes = Vec::new();
    let mut unplaced = Vec::new();
    for l in layouts {
        for e in l.entities.iter() {
            if !matches!(e.kind, EntityKind::Viewport(_)) {
                continue;
            }
            let data = read_entity_data(&e.common).map_err(other)?;
            let Some(view) = data.assembly_of.or(data.view_id) else { continue };
            if !view_placed(&doc, view) {
                let name = doc.views.iter().find(|v| v.id() == view).map_or_else(|| format!("view {}", view.0), |v| v.name().to_owned());
                unplaced.push(format!("{} shows {name}, which is not placed", l.name));
            } else if let Some((center, height)) = refit_viewport(d, &doc, e.handle).map_err(other)? {
                changes.push((l.name.clone(), view, e.handle, center, height));
            }
        }
    }
    let (mut refit, mut labels) = (Vec::new(), Vec::new());
    for (layout, view, handle, center, height) in changes {
        let mut scale = 0.0;
        d.modify_entity(handle, |e| {
            if let EntityKind::Viewport(vp) = &mut e.kind {
                vp.view_center = center;
                vp.view_height = height;
                scale = viewport_scale(vp);
            }
        })
        .map_err(other)?;
        labels.push(format!("{layout} now {}", scale_label(scale)));
        refit.push(json!({ "layout": layout, "view": view.0, "scale": scale }));
    }
    Ok((refit, labels, unplaced))
}

/// Lays every set view no sheet shows yet: a sheet each, but for the drawn elevations and sections,
/// which share packed sheets. Adds each new sheet to `sheets` and `parts` and returns how many views
/// were already on sheets.
fn lay_views(d: &mut Drawing, sheets: &mut Vec<Value>, parts: &mut Vec<String>) -> Result<usize> {
    let mut already = 0usize;
    for (group, prefix, mut views) in set_views(d)? {
        let framing = group == FRAMING_GROUP;
        if group == ELEVATION_GROUP || group == SECTION_GROUP {
            let (placed, todo): (Vec<_>, Vec<_>) = views.into_iter().partition(|(v, _)| view_sheet_ref(d, *v).is_some());
            already += placed.len();
            let (drawn, undrawn): (Vec<_>, Vec<_>) = todo.into_iter().partition(|(v, _)| view_drawn(d, *v));
            let ids: Vec<Id> = drawn.iter().map(|(v, _)| *v).collect();
            for packed in pack_verticals(d, &ids).map_err(other)? {
                let layout = next_sheet_name(d, prefix);
                create_packed_sheet(d, &layout, &packed).map_err(other)?;
                let shown: Vec<Id> = packed.iter().map(|(v, _)| *v).collect();
                parts.push(match shown.as_slice() {
                    [one] => format!("{layout} {}", drawn.iter().find(|(v, _)| v == one).map_or("", |(_, name)| name.as_str())),
                    many => format!("{layout} ({} views)", many.len()),
                });
                sheets.push(json!({ "layout": layout, "group": group, "viewIds": shown.iter().map(|v| v.0).collect::<Vec<_>>() }));
            }
            views = undrawn;
        }
        for (view, name) in views {
            let on_sheet = if framing { assembly_on_sheet(d, view) } else { view_sheet_ref(d, view).is_some() };
            if on_sheet {
                already += 1;
                continue;
            }
            let layout = if group == SITE_GROUP && d.layout(SITE_SHEET).is_none() { SITE_SHEET.to_owned() } else { next_sheet_name(d, prefix) };
            if framing {
                create_sheet(d, &layout, &[], &[view]).map_err(other)?;
                parts.push(format!("{layout} {name} framing"));
            } else {
                create_sheet(d, &layout, &[view], &[]).map_err(other)?;
                parts.push(format!("{layout} {name}"));
            }
            sheets.push(json!({ "layout": layout, "group": group, "viewIds": [view.0] }));
        }
    }
    Ok(already)
}

pub(crate) fn sheetset(s: &mut Session, p: &Value) -> Result<Value> {
    let pdf = match p.get("pdf").filter(|v| !v.is_null()) {
        None => None,
        Some(v) => Some(v.as_str().filter(|x| !x.trim().is_empty()).ok_or_else(|| bad("sheetset", "`pdf` must be a file path"))?.to_owned()),
    };
    // Build every sheet on a copy and assign it back once: one undo step.
    let mut d = s.doc()?.clone();
    let known: Vec<String> = d.layouts.iter().map(|l| l.name.clone()).collect();
    let updated = update_for_plotting(&mut d)?;
    let weighted = stamp_lineweights(&mut d)?;
    let mut sheets: Vec<Value> = Vec::new();
    let mut parts: Vec<String> = Vec::new();
    let mut already = lay_views(&mut d, &mut sheets, &mut parts)?;
    let (laid, placed_details) = lay_detail_sheets(&mut d, DETAIL_PREFIX, None).map_err(other)?;
    already += placed_details;
    for (layout, _, ids) in &laid {
        let n = ids.len();
        parts.push(format!("{layout} ({n} detail{})", if n == 1 { "" } else { "s" }));
        sheets.push(json!({ "layout": layout, "group": "details", "viewIds": ids.iter().map(|id| id.0).collect::<Vec<_>>() }));
    }
    let (refit, refit_labels, unplaced) = refit_viewports(&mut d)?;
    // The BOM's row in the list needs the BOM, so the BOM goes first; set order in what is reported.
    let mut left = refresh_schedules(&mut d, &mut parts, &mut sheets)?;
    left += refresh_cover(&mut d, &known, &mut parts, &mut sheets)?;
    let mut off_sheet: Vec<String> = Vec::new();
    for (layout, title) in [(LIST_SHEET, LIST_TITLE), (floorareas::DEFAULT_LAYOUT, FLOOR_AREAS_TITLE)] {
        if bom::table_runs_off(&d, layout, title)? {
            off_sheet.push(format!("{} {title}", longtable::home_of(&d, layout, title)));
        }
    }
    if crate::legend::legend_runs_off(&d) {
        off_sheet.push(format!("{LIST_SHEET} {}", crate::legend::LEGEND_TITLE));
    }
    let before = s.state()?.doc.clone();
    let changed = updated > 0 || weighted > 0 || left > 0 || !sheets.is_empty() || !refit.is_empty();
    if changed {
        order_tabs(&mut d, &known);
        longtable::commit(s, d)?;
    }

    let mut message = if parts.is_empty() { "Sheet set: nothing new to lay out".to_owned() } else { format!("Sheet set: {}", parts.join(", ")) };
    if already > 0 {
        message.push_str(&format!("; {already} already on sheets"));
    }
    if updated > 0 {
        message.push_str(&format!("; {updated} sheet{} updated for plotting", if updated == 1 { "" } else { "s" }));
    }
    if weighted > 0 {
        message.push_str(&format!("; {weighted} line{} weighted by role", if weighted == 1 { "" } else { "s" }));
    }
    if !refit.is_empty() {
        let n = refit.len();
        message.push_str(&format!("; {n} viewport{} refit ({})", if n == 1 { "" } else { "s" }, refit_labels.join(", ")));
    }
    for note in &unplaced {
        message.push_str(&format!("; {note}"));
    }
    if !off_sheet.is_empty() {
        message.push_str(&format!("; {} runs off the sheet", off_sheet.join(" and ")));
    }
    message.push('.');
    let mut out = json!({ "sheets": sheets, "alreadyOnSheets": already, "refit": refit, "weighted": weighted, "message": message });
    if let Some(path) = pdf {
        let names = set_sheets(s.doc()?);
        if names.is_empty() {
            return Err(bad("sheetset", "There are no set sheets to plot"));
        }
        // This command's own observers run after it returns, which is too late for the PDF.
        if changed {
            for f in s.observers.clone() {
                f(s, &before);
            }
        }
        let titles = page_titles(s.doc()?)?;
        let links = crate::sheetlinks::page_links(s.doc()?, &names).map_err(other)?;
        let n_links = links.len();
        let r = s.execute("plot", &json!({ "layouts": names, "pageTitles": titles, "pageLinks": links, "path": path }))?;
        let pages = r["pages"].as_u64().unwrap_or_default();
        let proposed = proposed_lines(s.doc()?)?;
        let warning = match proposed {
            0 => String::new(),
            1 => "; 1 proposed AI line plots as drawn: accept or erase it".to_owned(),
            n => format!("; {n} proposed AI lines plot as drawn: accept or erase them"),
        };
        let to_check = match crate::setcheck::findings(s.doc()?)?.len() {
            0 => String::new(),
            1 => " 1 thing to check: SETCHECK".to_owned(),
            n => format!(" {n} things to check: SETCHECK"),
        };
        out["message"] = json!(format!("{message} Plotted {pages} sheet{} to {path}{warning}.{to_check}", if pages == 1 { "" } else { "s" }));
        out["proposedLines"] = json!(proposed);
        out["pdf"] = r;
        out["pdf"]["links"] = json!(n_links);
    }
    Ok(out)
}

pub(crate) fn sheetsize(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("paper").and_then(Value::as_str).ok_or_else(|| bad("sheetsize", "`paper` must be a paper size name"))?;
    let paper = cadcraft_render::paper_size(name)
        .ok_or_else(|| bad("sheetsize", &format!("Unknown sheet size \"{name}\"; try ARCH D, ARCH C, ANSI D, ANSI B or A1")))?;
    let mut doc = read_document(s.doc()?).map_err(other)?;
    if sheet_paper_size(&doc).map(|c| c.name) != Some(paper.name) {
        doc.sheet_paper = Some(paper.name.to_owned());
        write_document(s.doc_mut()?, &doc).map_err(other)?;
    }
    let (w, h) = (paper.width_mm.max(paper.height_mm), paper.width_mm.min(paper.height_mm));
    let message = format!("New sheets are {}; existing sheets keep their size.", short_name(paper));
    Ok(json!({ "paper": paper.name, "widthMm": w, "heightMm": h, "message": message }))
}

/// `paper`'s short name (`ARCH D`), as typed at the prompt.
fn short_name(paper: &cadcraft_render::PaperSize) -> &'static str {
    paper.aliases.first().copied().unwrap_or(paper.name)
}

/// SHEETSIZE: `Enter sheet size <ARCH D>:`, the current setting as default.
struct SheetSize {
    current: String,
}

impl Interactive for SheetSize {
    fn name(&self) -> &'static str {
        "sheetsize"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter sheet size", Accept::TEXT).default(self.current.clone())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(paper) = name_input(i, &self.current) else { return Ok(Step::Continue) };
        match sheetsize(s, &json!({ "paper": paper })) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn sheetsize_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    let doc = read_document(s.doc()?).map_err(other)?;
    let current = sheet_paper_size(&doc).map_or(DEFAULT_SHEET_PAPER, short_name).to_owned();
    Ok(Box::new(SheetSize { current }))
}

/// `name`'s spelling in the drawing, or a refusal naming it.
fn known_layout(d: &Drawing, name: &str) -> Result<String> {
    d.layout(name).map(|l| l.name.clone()).ok_or_else(|| bad("sheetorder", &format!("Unknown layout \"{name}\"")))
}

/// The LAMB sheets in tab order, with their tab numbers.
fn lamb_sheets(d: &Drawing) -> Vec<(String, u32)> {
    let mut ls: Vec<_> = d.layouts.iter().filter(|l| is_lamb_sheet(l)).collect();
    ls.sort_by_key(|l| l.tab_order);
    ls.into_iter().map(|l| (l.name.clone(), l.tab_order)).collect()
}

/// `sheetorder` with `step`: swaps `name` with its neighbouring LAMB sheet. Returns the message.
fn step_sheet(s: &mut Session, name: &str, step: &Value) -> Result<String> {
    let up = match step.as_i64() {
        Some(-1) => true,
        Some(1) => false,
        _ => return Err(bad("sheetorder", "`step` must be -1 or 1")),
    };
    let sheets = lamb_sheets(s.doc()?);
    let at = sheets.iter().position(|(n, _)| n == name).ok_or_else(|| bad("sheetorder", &format!("{name} is not a sheet")))?;
    let (end, word) = if up { ("first", "up") } else { ("last", "down") };
    let neighbour = if up { at.checked_sub(1) } else { at.checked_add(1) }.and_then(|k| sheets.get(k));
    let (Some((other, other_tab)), Some((_, tab))) = (neighbour, sheets.get(at)) else {
        return Ok(format!("{name} is already {end} in plot order."));
    };
    for l in &mut s.doc_mut()?.layouts {
        if l.name == name {
            l.tab_order = *other_tab;
        } else if l.name == *other {
            l.tab_order = *tab;
        }
    }
    Ok(format!("{name} moved {word} in plot order."))
}

/// `sheetorder` with `before` or `after`: puts `name` next to `target`. Returns the message.
fn move_sheet(s: &mut Session, name: &str, target: &Value, after: bool) -> Result<String> {
    let word = if after { "after" } else { "before" };
    let target = target.as_str().ok_or_else(|| bad("sheetorder", &format!("`{word}` must be a layout name")))?;
    let target = known_layout(s.doc()?, target)?;
    let current = tab_names(s.doc()?);
    let mut order: Vec<String> = current.iter().filter(|n| *n != name).cloned().collect();
    if let Some(k) = order.iter().position(|n| *n == target) {
        order.insert(if after { k + 1 } else { k }, name.to_owned());
    }
    if target == name || order == current {
        return Ok(format!("{name} is already there in plot order."));
    }
    renumber_tabs(s.doc_mut()?, &order);
    Ok(format!("{name} moved {word} {target} in plot order."))
}

pub(crate) fn sheetorder(s: &mut Session, p: &Value) -> Result<Value> {
    let given = |key: &str| p.get(key).filter(|v| !v.is_null());
    if ["step", "before", "after"].iter().filter(|k| given(k).is_some()).count() != 1 {
        return Err(bad("sheetorder", "Give exactly one of `step`, `before` or `after`"));
    }
    let name = p.get("layout").and_then(Value::as_str).ok_or_else(|| bad("sheetorder", "`layout` must be a layout name"))?;
    let name = known_layout(s.doc()?, name)?;
    let message = match (given("step"), given("before")) {
        (Some(step), _) => step_sheet(s, &name, step)?,
        (_, Some(target)) => move_sheet(s, &name, target, false)?,
        _ => move_sheet(s, &name, given("after").unwrap_or(&Value::Null), true)?,
    };
    Ok(json!({ "order": tab_names(s.doc()?), "message": message }))
}

/// SHEETORDER: `Sheet to move:` then `Move before which sheet (or Last):`. Enter at either ends it.
struct SheetOrder {
    layout: Option<String>,
}

impl Interactive for SheetOrder {
    fn name(&self) -> &'static str {
        "sheetorder"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new(if self.layout.is_some() { "Move before which sheet (or Last)" } else { "Sheet to move" }, Accept::TEXT)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(typed) = name_input(i, "") else { return Ok(Step::Continue) };
        if typed.is_empty() {
            return Ok(Step::Done);
        }
        let Some(layout) = self.layout.clone() else {
            match known_layout(s.doc()?, &typed) {
                Ok(name) => self.layout = Some(name),
                Err(e) => s.echo(e.to_string()),
            }
            return Ok(Step::Continue);
        };
        let params = if s.doc()?.layout(&typed).is_none() && typed.eq_ignore_ascii_case("last") {
            let last = lamb_sheets(s.doc()?).pop().map_or_else(|| layout.clone(), |(n, _)| n);
            json!({ "layout": layout, "after": last })
        } else {
            json!({ "layout": layout, "before": typed })
        };
        match sheetorder(s, &params) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn sheetorder_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(SheetOrder { layout: None }))
}

/// The prefix of an enlarged sheet of `view`, or why that view cannot have one.
fn enlargeable(doc: &LambDocument, view: Id) -> std::result::Result<&'static str, String> {
    let v = doc.views.iter().find(|v| v.id() == view).ok_or_else(|| format!("No such view {}", view.0))?;
    let prefix = match v {
        AnyView::Detail(_) => return Err(format!("{} is a detail: the detail sheets size those", v.name())),
        AnyView::Plan(_) => PLAN_PREFIX,
        AnyView::Vertical(x) if x.intent == VerticalIntent::Elevation => ELEVATION_PREFIX,
        AnyView::Vertical(_) => SECTION_PREFIX,
    };
    if view_placed(doc, view) { Ok(prefix) } else { Err(format!("{} is not placed", v.name())) }
}

/// The window with corners `a` and `b`, or a refusal when it has no size.
fn enlarged_window(a: Vec2, b: Vec2) -> std::result::Result<Bounds2, String> {
    let window = Bounds2::new(Vec2::new(a.x.min(b.x), a.y.min(b.y)), Vec2::new(a.x.max(b.x), a.y.max(b.y)));
    if window.width() <= TOLERANCE.coincidence_mm || window.height() <= TOLERANCE.coincidence_mm {
        return Err("The area to enlarge has no size".to_owned());
    }
    Ok(window)
}

/// The automatic scale of `window`, or a refusal when no standard scale fits it on a sheet.
fn automatic_enlarged_scale(doc: &LambDocument, window: &Bounds2) -> std::result::Result<f64, String> {
    enlarged_scale(window, &enlarged_area(doc)).ok_or_else(|| "The area to enlarge does not fit a sheet at any standard scale".to_owned())
}

/// The layout an enlarged sheet of `view` follows: its framing sheet for `assembly`, else its own.
fn enlarged_anchor(d: &Drawing, view: Id, assembly: bool) -> Option<String> {
    let framing = || {
        let mut ls: Vec<_> = d.layouts.iter().collect();
        ls.sort_by_key(|l| l.tab_order);
        let on = |l: &cadcraft_doc::Layout| {
            l.entities.iter().any(|e| {
                matches!(e.kind, EntityKind::Viewport(_)) && read_entity_data(&e.common).is_ok_and(|x| !x.enlarged && x.assembly_of == Some(view))
            })
        };
        ls.into_iter().find(|l| on(l)).map(|l| l.name.clone())
    };
    assembly.then(framing).flatten().or_else(|| view_sheet_ref(d, view).map(|(_, layout)| layout))
}

/// Whether layout `name` is an enlarged sheet of `view`.
fn enlarges(d: &Drawing, name: &str, view: Id) -> bool {
    d.layout(name).is_some_and(|l| {
        l.entities.iter().any(|e| {
            matches!(e.kind, EntityKind::Viewport(_))
                && read_entity_data(&e.common).is_ok_and(|x| x.enlarged && x.view_id.or(x.assembly_of) == Some(view))
        })
    })
}

/// Puts new sheet `name` straight after `anchor` and any enlargements of `view` following it, or
/// with no anchor at the end of the set.
fn place_enlarged_tab(d: &mut Drawing, name: &str, view: Id, anchor: Option<&str>) {
    let mut order: Vec<String> = tab_names(d).into_iter().filter(|n| n != name).collect();
    let at = match anchor.and_then(|a| order.iter().position(|n| n == a)) {
        Some(k) => (k + 1..order.len()).find(|j| !order.get(*j).is_some_and(|n| enlarges(d, n, view))).unwrap_or(order.len()),
        None => order.iter().rposition(|n| is_sheet_name(n)).map_or(0, |k| k + 1),
    };
    order.insert(at, name.to_owned());
    renumber_tabs(d, &order);
}

pub(crate) fn enlargedsheet(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "enlargedsheet";
    let view = p.get("viewId").and_then(id_value).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?;
    let (from, to) = (point_param(CMD, p, "from")?, point_param(CMD, p, "to")?);
    let mut d = s.doc()?.clone();
    let doc = read_document(&d).map_err(other)?;
    let prefix = enlargeable(&doc, view).map_err(|e| bad(CMD, &e))?;
    let name = doc.views.iter().find(|v| v.id() == view).map_or("", |v| v.name()).to_owned();
    let has_block = d.block(&assembly_block_name(view)).is_some();
    let assembly = match p.get("show").filter(|v| !v.is_null()) {
        None => has_block,
        Some(v) => match v.as_str() {
            Some("assembly") if has_block => true,
            Some("assembly") => return Err(bad(CMD, &format!("{name} has no assembly block: run ASSEMBLYPLAN"))),
            Some("view") => false,
            _ => return Err(bad(CMD, "`show` must be `assembly` or `view`")),
        },
    };
    let window = enlarged_window(Vec2::new(from.x, from.y), Vec2::new(to.x, to.y)).map_err(|e| bad(CMD, &e))?;
    let automatic = automatic_enlarged_scale(&doc, &window).map_err(|e| bad(CMD, &e))?;
    let n = match p.get("scale").filter(|v| !v.is_null()) {
        None => automatic,
        Some(v) => {
            let n = v.as_f64().filter(|n| n.is_finite() && *n > 0.0).ok_or_else(|| bad(CMD, "`scale` must be a positive number"))?;
            if !window_fits(&window, n, &enlarged_area(&doc)) {
                return Err(bad(CMD, &format!("The area does not fit a sheet at {}; {} does", scale_label(n), scale_label(automatic))));
            }
            n
        }
    };
    let anchor = enlarged_anchor(&d, view, assembly);
    let layout = next_sheet_name(&d, prefix);
    let viewport = create_enlarged_sheet(&mut d, &layout, view, assembly, window, n).map_err(other)?;
    place_enlarged_tab(&mut d, &layout, view, anchor.as_deref());
    *s.doc_mut()? = d;
    let show = if assembly { "assembly" } else { "view" };
    let message = format!("{layout} shows {name}, enlarged, at {}.", scale_label(n));
    Ok(json!({ "layout": layout, "viewId": view.0, "scale": n, "show": show, "viewport": format!("{:X}", viewport.0), "message": message }))
}

/// ENLARGEDSHEET in the edited view: `First corner of the area to enlarge:`, `Opposite corner:`,
/// then `Scale 1:n [View/Assembly] <5>:`, the keywords only when the view has an assembly block.
struct EnlargedSheet {
    view: Id,
    has_block: bool,
    assembly: bool,
    first: Option<Vec2>,
    /// The second corner and the automatic scale for the two.
    second: Option<(Vec2, f64)>,
}

impl EnlargedSheet {
    fn take_corner(&mut self, s: &mut Session, a: Vec2, b: Vec2) -> Result<()> {
        let doc = read_document(s.doc()?).map_err(other)?;
        match enlarged_window(a, b).and_then(|w| automatic_enlarged_scale(&doc, &w)) {
            Ok(n) => self.second = Some((b, n)),
            Err(e) => s.echo(e),
        }
        Ok(())
    }
}

impl Interactive for EnlargedSheet {
    fn name(&self) -> &'static str {
        "enlargedsheet"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let doc = read_document(s.doc()?).map_err(other)?;
        let Some(view) = edited_view(s).filter(|v| !doc.views.iter().any(|x| x.id() == *v && matches!(x, AnyView::Detail(_)))) else {
            s.echo("Open a plan, section or elevation first");
            return Ok(Step::Done);
        };
        if let Err(e) = enlargeable(&doc, view) {
            s.echo(e);
            return Ok(Step::Done);
        }
        self.view = view;
        self.has_block = s.doc()?.block(&assembly_block_name(view)).is_some();
        self.assembly = self.has_block;
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match (self.first, self.second) {
            (None, _) => Prompt::new("First corner of the area to enlarge", Accept::POINT),
            (Some(a), None) => Prompt::new("Opposite corner", Accept::POINT).corner(a),
            (Some(_), Some((_, n))) => {
                let prompt = Prompt::new("Scale 1:n", Accept::TEXT).default(n.to_string());
                if self.has_block { prompt.kw(&["View", "Assembly"]) } else { prompt }
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(a) = self.first else {
            return Ok(match i {
                Input::Point(p) => {
                    self.first = Some(p);
                    Step::Continue
                }
                Input::Enter => Step::Cancel,
                _ => Step::Continue,
            });
        };
        let Some((b, automatic)) = self.second else {
            return Ok(match i {
                Input::Point(p) => {
                    self.take_corner(s, a, p)?;
                    Step::Continue
                }
                Input::Enter => Step::Cancel,
                _ => Step::Continue,
            });
        };
        let Some(typed) = name_input(i, &automatic.to_string()) else { return Ok(Step::Continue) };
        if self.has_block && (typed.eq_ignore_ascii_case("view") || typed.eq_ignore_ascii_case("assembly")) {
            self.assembly = typed.eq_ignore_ascii_case("assembly");
            s.echo(if self.assembly { "Showing the assembly." } else { "Showing the view's lines." });
            return Ok(Step::Continue);
        }
        let Ok(n) = typed.strip_prefix("1:").unwrap_or(&typed).trim().parse::<f64>() else {
            s.echo("Requires a scale, such as 20 or 1:20.");
            return Ok(Step::Continue);
        };
        let show = if self.assembly { "assembly" } else { "view" };
        let params = json!({ "viewId": self.view.0, "from": {"x": a.x, "y": a.y}, "to": {"x": b.x, "y": b.y}, "scale": n, "show": show });
        match enlargedsheet(s, &params) {
            Ok(r) => {
                s.echo(r["message"].as_str().unwrap_or_default().to_owned());
                Ok(Step::Done)
            }
            Err(e) => {
                s.echo(e.to_string());
                Ok(Step::Continue)
            }
        }
    }
    fn preview(&self, _s: &Session, cursor: Vec2) -> Vec<EntityKind> {
        let (Some(a), None) = (self.first, self.second) else { return Vec::new() };
        let vertices = [(a.x, a.y), (cursor.x, a.y), (cursor.x, cursor.y), (a.x, cursor.y)]
            .iter()
            .map(|&(x, y)| PolyVertex { p: Vec2::new(x, y), bulge: 0.0, start_width: 0.0, end_width: 0.0 })
            .collect();
        vec![EntityKind::LwPolyline(LwPolyline { vertices, closed: true, const_width: 0.0, elevation: 0.0, plinegen: false })]
    }
}

pub(crate) fn enlargedsheet_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(EnlargedSheet { view: Id(0), has_block: false, assembly: false, first: None, second: None }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::bom::tests::{new_handle, stud_room};
    use crate::schema::annotation_block_name;
    use cadcraft_doc::EntityKind;
    use cadcraft_engine::cmd::file::{IoHooks, set_io};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn id(r: &Value) -> T<Id> {
        Ok(Id(r["viewId"].as_u64().ok_or("no id")?))
    }

    /// A project: Ground (lambproject) and First (offset) plans, but First first in document
    /// order; an elevation and a section on Ground; a 5000 × 4000 room on Ground with D1 and D2
    /// tagged and D3 untagged; a floating plan. Returns (session, [ground, first, elev, sec]).
    pub(crate) fn set() -> T<(Session, [Id; 4])> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let ground = id(&s.execute("lambproject", &json!({}))?)?;
        let first = id(&s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 3000, "name": "First" }))?)?;
        let elev = id(&s.execute(
            "newelevationline",
            &json!({ "name": "North", "hostViewId": ground.0, "cutFrom": {"x": 0, "y": 6000}, "cutTo": {"x": 5000, "y": 6000} }),
        )?)?;
        let sec = id(&s.execute(
            "newsectionline",
            &json!({ "name": "Section A", "hostViewId": ground.0, "cutFrom": {"x": 0, "y": 2000}, "cutTo": {"x": 5000, "y": 2000} }),
        )?)?;
        s.execute("newplan", &json!({ "name": "Loose" }))?;
        let mut ds = Vec::new();
        for k in 1..=3 {
            ds.push(id(&s.execute("newdetail", &json!({ "name": format!("D{k}") }))?)?);
        }
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3800], [200, 3800]], "closed": true }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        for (d, tip) in [(ds[0], (2500.0, 0.0)), (ds[1], (5000.0, 2000.0))] {
            s.execute(
                "detailtag",
                &json!({ "detailViewId": d.0, "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": tip.0 - 1000.0, "y": tip.1 - 1000.0} }),
            )?;
        }
        s.execute("editview", &json!({}))?;
        // First ahead of Ground in document order: level order decides.
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        let i = doc.views.iter().position(|v| v.id() == first).ok_or("no first")?;
        let v = doc.views.remove(i);
        doc.views.insert(0, v);
        write_document(d, &doc)?;
        Ok((s, [ground, first, elev, sec]))
    }

    fn laid(r: &Value) -> Vec<(String, String, Vec<u64>)> {
        r["sheets"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| {
                        let ids = x["viewIds"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                        (x["layout"].as_str().unwrap_or_default().to_owned(), x["group"].as_str().unwrap_or_default().to_owned(), ids)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn tabs(s: &Session) -> T<Vec<String>> {
        let mut ls: Vec<_> = s.doc()?.layouts.iter().collect();
        ls.sort_by_key(|l| l.tab_order);
        Ok(ls.into_iter().map(|l| l.name.clone()).collect())
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    #[test]
    fn lays_out_the_set_in_one_undo_step_and_reruns_add_only_new_views() -> R {
        let (mut s, [ground, first, elev, sec]) = set()?;
        let details = crate::detailsheets::assigned_details(s.doc()?);
        assert_eq!(details.len(), 2);
        let before = tabs(&s)?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let want = [
            ("A001".to_owned(), "list".to_owned(), vec![]),
            ("A001".to_owned(), "legend".to_owned(), vec![]),
            ("A101".to_owned(), "plan".to_owned(), vec![ground.0]),
            ("A102".to_owned(), "plan".to_owned(), vec![first.0]),
            ("A201".to_owned(), "elevation".to_owned(), vec![elev.0]),
            ("A301".to_owned(), "section".to_owned(), vec![sec.0]),
            ("A401".to_owned(), "framing".to_owned(), vec![ground.0]),
            ("A501".to_owned(), "details".to_owned(), details.iter().map(|d| d.0).collect()),
            ("A605".to_owned(), "schedule".to_owned(), vec![]),
        ];
        assert_eq!(laid(&r), want, "{r}");
        assert_eq!(
            r["message"],
            "Sheet set: A001 Drawing List, A001 Legend, A101 Ground Floor, A102 First, A201 North, A301 Section A, A401 Ground Floor framing, A501 (2 details), A605 Floor Areas; 6 lines weighted by role."
        );
        assert_eq!(view_sheet_ref(s.doc()?, ground), Some((1, "A101".to_owned())));
        let mut want_tabs: Vec<String> = ["A001", "A101", "A102", "A201", "A301", "A401", "A501", "A605"].map(String::from).to_vec();
        want_tabs.extend(before);
        assert_eq!(tabs(&s)?, want_tabs, "set sheets lead, other layouts follow in order");

        // A re-run changes nothing.
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "no undo step");
        assert_eq!(r["message"], "Sheet set: nothing new to lay out; 7 already on sheets.");

        // A third plan, placed later (the floating one): only A103, and the tabs stay in set order.
        s.execute("newsheet", &json!({ "name": "Notes", "viewIds": [ground.0] }))?;
        let third = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "Loose").map(|v| v.id()).ok_or("no Loose")?;
        let level = s.execute("level", &json!({ "mode": "create", "name": "Roof", "floorElevationMm": 6000, "order": 2 }))?["levelId"]
            .as_u64()
            .ok_or("no id")?;
        let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
        s.execute("placeview", &json!({ "viewId": third.0, "kind": "plan", "levelId": level, "cutElevation": 7200, "transform": t }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(laid(&r), [("A001".to_owned(), "list".to_owned(), vec![]), ("A103".to_owned(), "plan".to_owned(), vec![third.0])], "{r}");
        let t = tabs(&s)?;
        assert_eq!(t[..8], ["A001", "A101", "A102", "A103", "A201", "A301", "A401", "A501"], "{t:?}");
        assert_eq!(t.last().map(String::as_str), Some("Notes"), "a non-set layout follows");

        // Undo takes the whole run back.
        s.undo()?;
        assert!(s.doc()?.layout("A103").is_none());
        assert!(s.doc()?.layout("A102").is_some());
        Ok(())
    }

    /// The `SHEET` attribute of every bubble in `view`'s block.
    fn bubble_sheets(s: &Session, view: Id) -> T<Vec<String>> {
        let b = s.doc()?.block(&view_block_name(view)).ok_or("no block")?;
        Ok(b.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Insert(i) => i.attribs.iter().find(|a| a.tag == "SHEET").map(|a| a.text.value.clone()),
                _ => None,
            })
            .collect())
    }

    /// The frozen layers of layout `name`'s viewports.
    fn frozen(s: &Session, name: &str) -> T<Vec<String>> {
        let l = s.doc()?.layout(name).ok_or("no layout")?;
        Ok(l.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Viewport(vp) if vp.id > 1 => Some(vp.frozen_layers.clone()),
                _ => None,
            })
            .flatten()
            .collect())
    }

    #[test]
    fn a_plan_made_after_the_set_gets_its_own_sheet_and_stays_out_of_the_others() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let bubbles = bubble_sheets(&s, ground)?;
        assert_eq!(bubbles.len(), 2);
        assert!(bubbles.iter().all(|b| b.ends_with("/A501")), "{bubbles:?}");
        let held = frozen(&s, "A101")?;

        let n = undo_len(&s)?;
        let later = id(&s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 6000, "name": "Later" }))?)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let layer = view_block_name(later);
        for sheet in ["A101", "A102", "A201", "A301", "A401", "A501"] {
            assert!(frozen(&s, sheet)?.contains(&layer), "{sheet}");
        }
        assert_eq!(view_sheet_ref(s.doc()?, ground), Some((1, "A101".to_owned())));
        assert_eq!(bubble_sheets(&s, ground)?, bubbles);

        // The undo takes the frozen layer with the view.
        s.undo()?;
        assert_eq!(frozen(&s, "A101")?, held);
        s.redo()?;
        assert!(frozen(&s, "A101")?.contains(&layer));

        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(laid(&r), [("A001".to_owned(), "list".to_owned(), vec![]), ("A103".to_owned(), "plan".to_owned(), vec![later.0])], "{r}");
        assert_eq!(view_sheet_ref(s.doc()?, ground), Some((1, "A101".to_owned())));
        assert_eq!(view_sheet_ref(s.doc()?, later), Some((1, "A103".to_owned())));
        assert_eq!(bubble_sheets(&s, ground)?, bubbles);
        assert!(frozen(&s, "A101")?.contains(&layer));
        Ok(())
    }

    /// The one viewport on layout `name`, as (viewport, its assembly_of).
    fn only_viewport(s: &Session, name: &str) -> T<(cadcraft_doc::Viewport, Option<Id>)> {
        let l = s.doc()?.layout(name).ok_or("no layout")?;
        let mut vps = l.entities.iter().filter_map(|e| match &e.kind {
            EntityKind::Viewport(vp) if vp.id > 1 => Some((vp.clone(), read_entity_data(&e.common).ok()?.assembly_of)),
            _ => None,
        });
        let first = vps.next().ok_or("no viewport")?;
        assert!(vps.next().is_none(), "one viewport on {name}");
        Ok(first)
    }

    /// Layout `name`'s drawing titles, as (NUM, NAME, SCALE).
    fn sheet_titles(s: &Session, name: &str) -> T<Vec<(String, String, String)>> {
        let l = s.doc()?.layout(name).ok_or("no layout")?;
        Ok(l.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Insert(i) if crate::vptitles::is_title_block(&i.block) => {
                    let v = |t: &str| i.attribs.iter().find(|a| a.tag == t).map_or_else(String::new, |a| a.text.value.clone());
                    Some((v("NUM"), v("NAME"), v("SCALE")))
                }
                _ => None,
            })
            .collect())
    }

    /// A ceiling drawn at `z` in section `sec` and the ceiling plan `name` made from it; no view is left open.
    fn ceiling_plan(s: &mut Session, sec: Id, z: f64, name: &str) -> T<Id> {
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        crate::schedule::tests::layer(s, "CEILING")?;
        s.execute("line", &json!({ "points": [[200, z], [4800, z]] }))?;
        let made = id(&s.execute("newceilingplan", &json!({ "viewId": sec.0, "at": {"x": 2500, "y": z}, "name": name }))?)?;
        s.execute("editview", &json!({}))?;
        Ok(made)
    }

    /// The findings of SETCHECK about `view`.
    fn found_about(s: &mut Session, view: Id) -> T<Vec<Value>> {
        let r = s.execute("setcheck", &json!({}))?;
        Ok(r["findings"].as_array().ok_or("no findings")?.iter().filter(|f| f["viewId"] == view.0).cloned().collect())
    }

    #[test]
    fn a_ceiling_plan_is_laid_after_the_floor_plans_at_their_scale() -> R {
        let (mut s, [ground, first, _, sec]) = set()?;
        let rcp = ceiling_plan(&mut s, sec, 2700.0, "Ground Ceiling")?;
        assert!(!view_drawn(s.doc()?, rcp), "nothing is drawn in it");
        let r = s.execute("sheetset", &json!({}))?;
        let plans: Vec<_> = laid(&r).into_iter().filter(|(sheet, ..)| sheet.starts_with("A1") || sheet.starts_with("A4")).collect();
        let want = [("A101", "plan", ground), ("A102", "plan", first), ("A103", "ceiling", rcp), ("A401", "framing", ground)];
        assert_eq!(plans, want.map(|(sheet, group, v)| (sheet.to_owned(), group.to_owned(), vec![v.0])), "{r}");
        let ((floor, _), (vp, _)) = (only_viewport(&s, "A101")?, only_viewport(&s, "A103")?);
        assert_eq!(viewport_scale(&vp), viewport_scale(&floor));
        // The section's symbol is alike at both ends, so the 5000 wide walls stand in the middle.
        assert!((vp.view_center.x - 2500.0).abs() < 1.0, "{:?}", vp.view_center);
        assert!((vp.view_center.y - 2000.0).abs() + 2000.0 < vp.view_height / 2.0, "{:?}", vp.view_center);
        assert!(sheet_titles(&s, "A103")?.iter().any(|(_, name, _)| name.eq_ignore_ascii_case("Ground Ceiling")));
        assert!(found_about(&mut s, rcp)?.is_empty());
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(laid(&r).is_empty(), "{r}");
        assert_eq!(undo_len(&s)?, n, "a second run changes nothing");
        Ok(())
    }

    #[test]
    fn a_ceiling_plan_made_after_the_set_takes_the_next_sheet_once_it_shows_something() -> R {
        let (mut s, [.., sec]) = set()?;
        s.execute("sheetset", &json!({}))?;
        // Over `First`, which has no walls.
        let bare = ceiling_plan(&mut s, sec, 5400.0, "First Ceiling")?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(laid(&r).iter().all(|(_, group, _)| group != "ceiling"), "{r}");
        assert!(found_about(&mut s, bare)?.is_empty());

        let ceiling = |r: &Value| -> Vec<(String, Vec<u64>)> {
            laid(r).into_iter().filter(|(_, group, _)| group == "ceiling").map(|(sheet, _, views)| (sheet, views)).collect()
        };
        let rcp = ceiling_plan(&mut s, sec, 2700.0, "Ground Ceiling")?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(ceiling(&r), [("A103".to_owned(), vec![rcp.0])], "{r}");
        s.execute("editview", &json!({ "viewId": bare.0 }))?;
        s.execute("circle", &json!({ "center": [2500, 2000], "radius": 100 }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(ceiling(&r), [("A104".to_owned(), vec![bare.0])], "{r}");
        assert!(s.doc()?.layout("A402").is_none(), "no framing sheet for either");
        Ok(())
    }

    #[test]
    fn a_framing_sheet_shows_the_views_assembly_at_its_scale_with_a_title() -> R {
        let (mut s, [ground, first, ..]) = set()?;
        assert!(s.doc()?.block(&assembly_block_name(first)).is_none(), "First's details are untagged");
        let r = s.execute("sheetset", &json!({}))?;
        let framing: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "framing").collect();
        assert_eq!(framing, [("A401".to_owned(), "framing".to_owned(), vec![ground.0])], "First has no assembly, so no sheet: {r}");

        let (vp, of) = only_viewport(&s, "A401")?;
        assert_eq!(of, Some(ground));
        let shown = assembly_block_name(ground);
        assert!(!vp.frozen_layers.contains(&shown), "its own block shows");
        assert!(vp.frozen_layers.contains(&view_block_name(ground)), "the outline does not");
        let (plan_vp, _) = only_viewport(&s, "A101")?;
        assert!(plan_vp.frozen_layers.contains(&shown), "the plan sheet stays outline-only");
        let scale = crate::sheets::viewport_scale(&vp);
        assert_eq!(scale, crate::sheets::viewport_scale(&plan_vp), "the plan's scale");
        assert_eq!(sheet_titles(&s, "A401")?, [("1".to_owned(), "Ground Floor framing".to_owned(), crate::vptitles::scale_label(scale))]);
        Ok(())
    }

    #[test]
    fn framing_sheets_run_plans_by_level_then_verticals_by_document_order() -> R {
        let (mut s, [ground, first, elev, sec]) = set()?;
        for v in [sec, elev, first] {
            s.execute("assemblyplan", &json!({ "viewId": v.0 }))?;
        }
        let r = s.execute("sheetset", &json!({}))?;
        let framing: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "framing").map(|(l, _, ids)| (l, ids)).collect();
        let want = [("A401", ground), ("A402", first), ("A403", elev), ("A404", sec)].map(|(l, v)| (l.to_owned(), vec![v.0]));
        assert_eq!(framing, want, "{r}");
        assert_eq!(only_viewport(&s, "A404")?.1, Some(sec));
        assert_eq!(sheet_titles(&s, "A404")?.first().map(|t| t.1.as_str()), Some("Section A framing"));
        Ok(())
    }

    #[test]
    fn an_assembly_made_later_adds_one_framing_sheet_and_moves_no_reference() -> R {
        let (mut s, [ground, first, elev, sec]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let refs = |s: &Session| -> T<Vec<_>> {
            Ok([ground, first, elev, sec].iter().map(|v| s.doc().map(|d| view_sheet_ref(d, *v))).collect::<std::result::Result<Vec<_>, _>>()?)
        };
        let (before_refs, before_bubbles) = (refs(&s)?, bubble_sheets(&s, ground)?);
        assert_eq!(before_refs[0], Some((1, "A101".to_owned())), "the framing sheet takes no reference");
        assert!(before_bubbles.len() == 2 && before_bubbles.iter().all(|b| b.ends_with("/A501")), "{before_bubbles:?}");

        // A section's assembly gets the next number.
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(laid(&r), [("A001".to_owned(), "list".to_owned(), vec![]), ("A402".to_owned(), "framing".to_owned(), vec![sec.0])], "{r}");
        assert_eq!(r["message"], "Sheet set: A001 Drawing List updated, A402 Section A framing; 7 already on sheets.");

        // A re-run adds nothing and no undo step.
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "no undo step");
        assert_eq!(r["message"], "Sheet set: nothing new to lay out; 8 already on sheets.");

        // A second plan's assembly adds exactly one, and the tabs stay in set order.
        s.execute("assemblyplan", &json!({ "viewId": first.0 }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(laid(&r), [("A001".to_owned(), "list".to_owned(), vec![]), ("A403".to_owned(), "framing".to_owned(), vec![first.0])], "{r}");
        let t = tabs(&s)?;
        assert_eq!(t[..9], ["A001", "A101", "A102", "A201", "A301", "A401", "A402", "A403", "A501"], "{t:?}");

        assert_eq!(refs(&s)?, before_refs);
        assert_eq!(bubble_sheets(&s, ground)?, before_bubbles);
        Ok(())
    }

    #[test]
    fn an_assembly_already_in_a_viewport_gets_no_framing_sheet() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("newsheet", &json!({ "name": "Mine", "assemblyIds": [ground.0] }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(laid(&r).iter().all(|(_, g, _)| g != "framing"), "{r}");
        assert_eq!(r["alreadyOnSheets"], 1, "{r}");
        assert!(s.doc()?.layout("A401").is_none());
        Ok(())
    }

    #[test]
    fn a_view_already_on_a_sheet_is_skipped_and_counted() -> R {
        let (mut s, [_, _, elev, _]) = set()?;
        s.execute("newsheet", &json!({ "name": "Mine", "viewIds": [elev.0] }))?;
        let r = s.execute("sheetset", &json!({}))?;
        let names: Vec<String> = laid(&r).into_iter().map(|(l, _, _)| l).collect();
        assert_eq!(names, ["A001", "A001", "A101", "A102", "A301", "A401", "A501", "A605"], "{r}");
        assert_eq!(r["alreadyOnSheets"], 1);
        assert!(r["message"].as_str().unwrap_or_default().contains("; 1 already on sheets;"), "{r}");
        assert_eq!(view_sheet_ref(s.doc()?, elev), Some((1, "Mine".to_owned())));
        Ok(())
    }

    /// The titles of a PDF's top-level bookmarks, in order.
    pub(crate) fn bookmarks(bytes: &[u8]) -> T<Vec<String>> {
        use craft_pdf::syntax::object::{Dict, String as PdfString};
        let pdf = craft_pdf::open_slice(bytes, None).map_err(|e| format!("the PDF opens: {e:?}"))?;
        let catalog = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).ok_or("a catalog")?;
        let mut at = catalog.get::<Dict<'_>>(b"Outlines").and_then(|o| o.get::<Dict<'_>>(b"First"));
        let mut out = Vec::new();
        while let Some(item) = at {
            let title = item.get::<PdfString<'_>>(b"Title").ok_or("a bookmark's title")?;
            out.push(String::from_utf8_lossy(title.as_bytes()).into_owned());
            at = item.get::<Dict<'_>>(b"Next");
        }
        Ok(out)
    }

    #[test]
    fn the_pdf_has_a_page_per_set_sheet() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, _) = set()?;
        let dir = crate::testdir::TempDir::new("sheetset")?;
        let path = dir.join("set.pdf");
        let path_s = path.to_string_lossy().into_owned();
        let r = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        assert_eq!(r["pdf"]["pages"], 8, "{r}");
        let bytes = std::fs::read(&path)?;
        // A001's Drawing List rows link to the other sheets' pages.
        {
            use craft_pdf::syntax::object::{Array, Dict, Name};
            let pdf = craft_pdf::open_slice(&bytes, None).map_err(|e| format!("the PDF opens: {e:?}"))?;
            let first = pdf.pages().iter().next().ok_or("no page")?;
            let annots = first.raw().get::<Array<'_>>(b"Annots").map(|a| a.iter::<Dict<'_>>().collect::<Vec<_>>()).unwrap_or_default();
            let goto = annots
                .iter()
                .filter(|a| a.get::<Name<'_>>(b"Subtype").is_some_and(|n| n.as_str() == "Link"))
                .filter(|a| a.get::<Array<'_>>(b"Dest").is_some() || a.get::<Dict<'_>>(b"A").is_some_and(|x| x.get::<Array<'_>>(b"D").is_some()))
                .count();
            assert!(goto >= 7, "A001 links to the seven other sheets: {goto}");
            assert!(r["pdf"]["links"].as_u64().is_some_and(|n| n as usize >= goto), "{r}");
        }
        let pdf = craft_pdf::open_slice(&bytes, None).map_err(|e| format!("the PDF opens: {e:?}"))?;
        assert_eq!(pdf.pages().len(), 8, "the framing, floor area and list sheets are pages");
        let marks = bookmarks(&bytes)?;
        assert_eq!(marks.len(), 8, "{marks:?}");
        assert_eq!(marks.first().map(String::as_str), Some("A001 Drawing List"), "{marks:?}");
        let d = s.doc()?;
        let doc = read_document(d)?;
        let plan = set_sheets(d).into_iter().find(|n| n.starts_with("A1")).ok_or("a plan's sheet")?;
        let title = sheet_title(d, &doc, &plan);
        assert_ne!(title, plan, "the plan's sheet has a title");
        assert!(marks.contains(&format!("{plan} {title}")), "{plan} {title} in {marks:?}");
        for page in pdf.pages().iter() {
            let m = page.media_box();
            let size = ((m.x1 - m.x0).abs() / 72.0 * 25.4, (m.y1 - m.y0).abs() / 72.0 * 25.4);
            assert!((size.0 - ARCH_D.0).abs() < 0.1 && (size.1 - ARCH_D.1).abs() < 0.1, "{size:?}");
        }
        // A re-run with nothing new still plots the set.
        let r = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        assert_eq!(r["pdf"]["pages"], 8, "{r}");

        // Counted framing: the BOM sheet is a page too.
        let (mut s, _) = stud_room()?;
        let r = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        let names = set_sheets(s.doc()?);
        assert!(names.first().is_some_and(|n| n == "A001") && names.contains(&"A601".to_owned()), "{names:?}");
        assert_eq!(r["pdf"]["pages"], names.len(), "{r}");
        assert_eq!(craft_pdf::open_slice(&std::fs::read(&path)?, None).map_err(|e| format!("{e:?}"))?.pages().len(), names.len());

        // A drawing with no set sheets has nothing to plot.
        let mut empty = Session::new();
        empty.new_drawing(true);
        let e = empty.execute("sheetset", &json!({ "pdf": path_s })).err().ok_or("plotted")?;
        assert!(e.to_string().contains("There are no set sheets to plot"), "{e}");
        Ok(())
    }

    fn sheet_size(s: &Session, layout: &str) -> T<(f64, f64)> {
        let sheet = cadcraft_render::sheet(s.doc()?, layout).ok_or("no sheet")?;
        Ok((sheet.size.x, sheet.size.y))
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    const ARCH_D: (f64, f64) = (914.4, 609.6);
    const ANSI_B: (f64, f64) = (431.8, 279.4);

    #[test]
    fn a_fresh_projects_set_is_arch_d_landscape_with_the_plan_at_1_50() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        for sheet in ["A101", "A102", "A201", "A301", "A501"] {
            assert!(near(sheet_size(&s, sheet)?, ARCH_D), "{sheet}: {:?}", sheet_size(&s, sheet)?);
        }
        let layout = s.doc()?.layout("A101").ok_or("no A101")?;
        assert_eq!(layout.page.paper, "ARCH D (24.00 x 36.00 Inches)");
        assert!(layout.page.landscape && layout.page.paper_mm == Some(true));
        assert_eq!(layout.page.margins_mm, [10.0; 4]);
        let scale = layout.entities.iter().find_map(|e| match &e.kind {
            EntityKind::Viewport(vp) if vp.id > 1 => Some(crate::sheets::viewport_scale(vp)),
            _ => None,
        });
        assert_eq!(scale, Some(50.0));
        Ok(())
    }

    #[test]
    fn sheetsize_sets_new_sheets_only_in_one_undo_step_and_refuses_an_unknown_name() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("newsheet", &json!({ "name": "A101", "viewIds": [ground.0] }))?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetsize", &json!({ "paper": "ansi b" }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(r["paper"], "ANSI B (11.00 x 17.00 Inches)");
        assert!(near((r["widthMm"].as_f64().ok_or("no width")?, r["heightMm"].as_f64().ok_or("no height")?), ANSI_B), "{r}");
        assert_eq!(r["message"], "New sheets are ANSI B; existing sheets keep their size.");
        assert_eq!(read_document(s.doc()?)?.sheet_paper.as_deref(), Some("ANSI B (11.00 x 17.00 Inches)"));

        s.execute("newsheet", &json!({ "name": "B1", "viewIds": [ground.0] }))?;
        assert!(near(sheet_size(&s, "B1")?, ANSI_B), "{:?}", sheet_size(&s, "B1")?);
        assert!(near(sheet_size(&s, "A101")?, ARCH_D), "an existing sheet keeps its size");
        s.undo()?;

        // Setting the same paper again changes nothing.
        s.execute("sheetsize", &json!({ "paper": "ANSI B" }))?;
        assert_eq!(undo_len(&s)?, n + 1, "no undo step");

        let e = s.execute("sheetsize", &json!({ "paper": "nope" })).err().ok_or("accepted")?;
        assert!(e.to_string().contains("nope") && e.to_string().contains("ARCH D"), "{e}");
        assert_eq!(read_document(s.doc()?)?.sheet_paper.as_deref(), Some("ANSI B (11.00 x 17.00 Inches)"));
        assert_eq!(undo_len(&s)?, n + 1, "a refusal is no undo step");

        s.undo()?;
        assert_eq!(read_document(s.doc()?)?.sheet_paper, None);
        assert!(near(sheet_size(&s, "A101")?, ARCH_D));
        Ok(())
    }

    #[test]
    fn the_setting_survives_a_dxf_round_trip() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetsize", &json!({ "paper": "ANSI B" }))?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.sheet_paper.as_deref(), Some("ANSI B (11.00 x 17.00 Inches)"));
        Ok(())
    }

    #[test]
    fn sheetsize_prompts_with_the_current_setting() -> R {
        let (mut s, _) = set()?;
        s.start("ssize")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("ARCH D"));
        s.input(Input::Text("ANSI B".into()))?;
        assert!(s.log.iter().any(|l| l == "New sheets are ANSI B; existing sheets keep their size."), "{:?}", s.log);
        s.start("sheetsize")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("ANSI B"));
        let n = undo_len(&s)?;
        s.input(Input::Enter)?;
        assert_eq!(undo_len(&s)?, n, "Enter keeps the setting");
        s.start("sheetsize")?;
        s.input(Input::Text("nope".into()))?;
        assert!(s.log.iter().any(|l| l.contains("Unknown sheet size")), "{:?}", s.log);
        assert_eq!(read_document(s.doc()?)?.sheet_paper.as_deref(), Some("ANSI B (11.00 x 17.00 Inches)"));
        Ok(())
    }

    /// Layout `layout`'s table titled `title`.
    fn table(s: &Session, layout: &str, title: &str) -> T<cadcraft_doc::Table> {
        let l = s.doc()?.layout(layout).ok_or("no layout")?;
        l.entities
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Table(t) if t.cells[0][0].text == title => Some(t.clone()),
                _ => None,
            })
            .ok_or_else(|| format!("no {title} on {layout}").into())
    }

    /// A table's data rows as text.
    fn body(t: &cadcraft_doc::Table) -> Vec<Vec<String>> {
        t.cells[2..].iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()
    }

    fn row(sheet: &str, title: &str) -> Vec<String> {
        row_rev(sheet, title, "")
    }

    fn row_rev(sheet: &str, title: &str, rev: &str) -> Vec<String> {
        vec![sheet.to_owned(), title.to_owned(), rev.to_owned()]
    }

    /// Moves the table on `layout` by hand.
    fn move_table(s: &mut Session, layout: &str, x: f64, y: f64) -> R {
        let d = s.doc_mut()?;
        let l = d.layouts.iter_mut().find(|l| l.name == layout).ok_or("no layout")?;
        let h = l.entities.iter().find(|e| matches!(e.kind, EntityKind::Table(_))).map(|e| e.handle).ok_or("no table")?;
        l.entities.modify(h, |e| {
            if let EntityKind::Table(t) = &mut e.kind {
                t.insert = cadcraft_geom::Vec3::new(x, y, 0.0);
            }
        });
        Ok(())
    }

    /// A second stud repeat in the only detail of a `stud_room`, so the count changes.
    fn add_stud(s: &mut Session, plan: Id) -> R {
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let stud = new_handle(s, "pline", json!({ "vertices": [[300, 50], [338, 50], [338, 200], [300, 200]], "closed": true }))?;
        let dim = new_handle(s, "dimaligned", json!({ "p1": [300, 0], "p2": [700, 0], "at": [500, -300] }))?;
        s.execute("repeat", &json!({ "dimension": dim, "handles": [stud] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    #[test]
    fn counted_framing_opens_on_the_list_and_ends_on_the_schedules_in_one_undo_step() -> R {
        let (mut s, plan) = stud_room()?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let got = laid(&r);
        assert_eq!(got.first(), Some(&("A001".to_owned(), "list".to_owned(), vec![])), "{r}");
        // The stud room's wall carries an edge detail, so the Wall Types legend follows the BOM, and its
        // walls close, so the Floor Areas come last: all short, so all on the BOM's sheet.
        let tail: Vec<_> = got.iter().rev().take(3).rev().cloned().collect();
        let want = [("A601", "bom"), ("A601", "schedule"), ("A601", "schedule")].map(|(l, g)| (l.to_owned(), g.to_owned(), vec![]));
        assert_eq!(tail, want, "{r}");

        let names: Vec<String> = tabs(&s)?.into_iter().filter(|n| is_sheet_name(n)).collect();
        assert_eq!(names.first().map(String::as_str), Some("A001"));
        assert_eq!(names.last().map(String::as_str), Some("A601"));
        assert_eq!(tabs(&s)?[..names.len()], names[..], "the set leads the tabs");
        let list = table(&s, "A001", "Drawing List")?;
        assert_eq!(list.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Sheet", "Title", "Rev"]);
        assert_eq!(list.col_widths, [30.0, 150.0, 15.0]);
        assert_eq!((list.text_height, list.row_heights[0]), (2.5, 7.0));
        let rows = body(&list);
        assert_eq!(rows.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), names, "every set sheet in tab order");
        assert_eq!(rows[0], row("A001", "Drawing List"));
        assert_eq!(rows.last(), Some(&row("A601", "Schedules")));
        assert!(rows.contains(&row("A101", "Ground")), "{rows:?}");

        let area = crate::sheets::usable_area(&cadcraft_render::sheet(s.doc()?, "A001").ok_or("no sheet")?);
        assert_eq!((list.insert.x, list.insert.y), (area.min.x, area.max.y), "the usable area's top-left");
        let bom = table(&s, "A601", "Framing BOM")?;
        assert_eq!((bom.insert.x, bom.insert.y), (area.min.x, area.max.y));
        assert!(body(&bom).iter().any(|r| r[..2] == ["Level 1".to_owned(), "STUD".to_owned()]), "{bom:?}");

        // An immediate re-run changes nothing and adds no undo step.
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "no undo step");
        assert_eq!(laid(&r), [], "{r}");
        assert_eq!(r["message"].as_str().map(|m| m.starts_with("Sheet set: nothing new to lay out")), Some(true), "{r}");

        // More framing changes the BOM, and the wall type's Repeats with it.
        add_stud(&mut s, plan)?;
        let list_before = table(&s, "A001", "Drawing List")?;
        let bom_before = table(&s, "A601", "Framing BOM")?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(laid(&r), [("A601".to_owned(), "bom".to_owned(), vec![]), ("A601".to_owned(), "schedule".to_owned(), vec![])], "{r}");
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A601 Framing BOM updated, Wall Types updated")), "{r}");
        assert_eq!(table(&s, "A001", "Drawing List")?, list_before, "the list holds");
        let bom = table(&s, "A601", "Framing BOM")?;
        assert_ne!(body(&bom), body(&bom_before), "the count moved");
        s.undo()?;
        assert_eq!(table(&s, "A601", "Framing BOM")?, bom_before, "undo restores the old count");
        Ok(())
    }

    #[test]
    fn short_schedules_share_a_sheet_titled_schedules_in_order() -> R {
        let (mut s, _) = stud_room()?;
        s.execute("room", &json!({ "at": {"x": 2500, "y": 2000}, "name": "Living" }))?;
        let before = s.doc()?.layouts.clone();
        let n = undo_len(&s)?;
        let dir = crate::testdir::TempDir::new("shared")?;
        let path = dir.join("set.pdf");
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let r = s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let message = r["message"].as_str().unwrap_or_default();
        assert!(message.contains("A601 Framing BOM, Room Schedule, Wall Types, Floor Areas"), "{message}");
        assert_eq!(message.matches("A601").count(), 1, "{message}");

        let area = crate::sheets::usable_area(&cadcraft_render::sheet(s.doc()?, "A601").ok_or("no sheet")?);
        let mut top = area.max.y;
        for title in ["Framing BOM", "Room Schedule", "Wall Types", "Floor Areas"] {
            let t = table(&s, "A601", title)?;
            let (w, h): (f64, f64) = (t.col_widths.iter().sum(), t.row_heights.iter().sum());
            assert!((t.insert.x - area.min.x).abs() < 1e-6 && (t.insert.y - top).abs() < 1e-6, "{title} at {:?}", t.insert);
            assert!(t.insert.x + w <= area.max.x && t.insert.y - h >= area.min.y, "{title} inside the usable area");
            top = t.insert.y - h - 10.0;
        }
        for gone in ["A602", "A603", "A604", "A605"] {
            assert!(s.doc()?.layout(gone).is_none(), "{gone}");
        }
        let listed = body(&table(&s, "A001", "Drawing List")?);
        assert_eq!(listed.iter().filter(|r| r[0].starts_with("A6")).collect::<Vec<_>>(), [&row("A601", "Schedules")]);
        assert!(listed.iter().all(|r| s.doc().is_ok_and(|d| d.layout(&r[0]).is_some())), "{listed:?}");
        let marks = bookmarks(&std::fs::read(&path)?)?;
        assert!(marks.contains(&"A601 Schedules".to_owned()), "{marks:?}");
        let mut doc = read_document(s.doc()?)?;
        assert_eq!(sheet_title(s.doc()?, &doc, "A601"), "Schedules", "the strip's");
        doc.sheet_info.get_or_insert_with(Default::default).titles.push(crate::schema::SheetTitle { sheet: "A601".into(), title: "Lists".into() });
        assert_eq!(sheet_title(s.doc()?, &doc, "A601"), "Lists", "a typed title wins");

        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "a second run changes nothing");
        s.undo()?;
        assert_eq!(s.doc()?.layouts, before, "undo takes it all back");
        Ok(())
    }

    #[test]
    fn a_new_plan_joins_the_list_in_its_sheets_undo_step() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let before = body(&table(&s, "A001", "Drawing List")?);
        assert_eq!(
            before,
            [
                row("A001", "Drawing List"),
                row("A101", "Ground Floor"),
                row("A102", "First"),
                row("A201", "North"),
                row("A301", "Section A"),
                row("A401", "Ground Floor framing"),
                row("A501", "Details"),
                row("A605", "Floor Areas"),
            ]
        );
        s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 6000, "name": "Later" }))?;
        let n = undo_len(&s)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(body(&table(&s, "A001", "Drawing List")?)[3], row("A103", "Later"));
        s.undo()?;
        assert_eq!(body(&table(&s, "A001", "Drawing List")?), before);
        assert!(s.doc()?.layout("A103").is_none());
        Ok(())
    }

    #[test]
    fn the_list_gives_each_sheet_its_current_revision() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        assert!(body(&table(&s, "A001", "Drawing List")?).iter().all(|r| r[2].is_empty()), "no issues, blank Rev");
        s.execute("issue", &json!({ "description": "For comment", "date": "d1" }))?;
        s.execute("issue", &json!({ "description": "Rev A", "date": "d2", "sheets": ["A201"] }))?;
        // A list written before the Rev column: two columns, replaced at its own corner.
        let old = table(&s, "A001", "Drawing List")?;
        let at = lamb_core::geometry::Point2 { x: old.insert.x, y: old.insert.y };
        let two: Vec<Vec<String>> = body(&old).into_iter().map(|r| r[..2].to_vec()).collect();
        bom::remove_table(s.doc_mut()?, "A001", LIST_TITLE);
        bom::refresh_table(s.doc_mut()?, "A001", LIST_TITLE, Some(at), &|p| {
            bom::schedule_table(LIST_TITLE, &["Sheet", "Title"], &[30.0, 150.0], &two, p)
        })?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A001 Drawing List updated")), "{r}");
        let list = table(&s, "A001", "Drawing List")?;
        assert_eq!(list.cells[1].iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Sheet", "Title", "Rev"]);
        assert_eq!((list.insert.x, list.insert.y), (old.insert.x, old.insert.y), "at its own corner");
        let rows = body(&list);
        assert_eq!(rows[0], row_rev("A001", "Drawing List", "1"));
        assert_eq!(rows[1], row_rev("A101", "Ground Floor", "1"));
        assert!(rows.contains(&row_rev("A201", "North", "2")), "{rows:?}");
        assert!(rows.iter().filter(|r| r[0] != "A201").all(|r| r[2] == "1"), "{rows:?}");
        let n = undo_len(&s)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "a second SHEETSET changes nothing");
        assert_eq!(table(&s, "A001", "Drawing List")?, list);
        Ok(())
    }

    #[test]
    fn no_framing_means_no_bom_sheet_and_an_empty_project_no_list() -> R {
        let (mut s, _) = set()?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout("A601").is_none(), "{r}");

        crate::commands::install_app()?;
        let mut empty = Session::new();
        empty.new_drawing(true);
        crate::maintain::install(&mut empty);
        empty.execute("lambproject", &json!({}))?;
        // With its one view gone the project has nothing to put on a sheet.
        let d = empty.doc_mut()?;
        let mut doc = read_document(d)?;
        doc.views.clear();
        write_document(d, &doc)?;
        let n = undo_len(&empty)?;
        let r = empty.execute("sheetset", &json!({}))?;
        assert!(empty.doc()?.layout("A001").is_none(), "{r}");
        assert_eq!(undo_len(&empty)?, n, "no undo step");
        Ok(())
    }

    #[test]
    fn a_bom_with_no_rows_left_stays_as_it_was() -> R {
        let (mut s, _) = stud_room()?;
        s.execute("sheetset", &json!({}))?;
        let before = table(&s, "A601", "Framing BOM")?;
        // Floating, the plan counts nothing.
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(p) = v {
                p.placement = None;
            }
        }
        write_document(d, &doc)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(table(&s, "A601", "Framing BOM")?, before);
        Ok(())
    }

    #[test]
    fn a_moved_table_stays_where_it_was_put_and_a_renamed_view_shows_next_run() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        move_table(&mut s, "A001", 40.0, 400.0)?;
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(p) = v
                && p.id == ground
            {
                p.name = "Renamed".into();
            }
        }
        write_document(d, &doc)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A001 Drawing List updated")), "{r}");
        let list = table(&s, "A001", "Drawing List")?;
        assert_eq!((list.insert.x, list.insert.y), (40.0, 400.0));
        assert!(body(&list).contains(&row("A101", "Renamed")), "{:?}", body(&list));
        Ok(())
    }

    #[test]
    fn a_bom_moved_to_the_sheets_edge_runs_on_to_the_next_sheet_and_a_list_there_is_reported() -> R {
        let (mut s, _) = stud_room()?;
        s.execute("sheetset", &json!({}))?;
        move_table(&mut s, "A601", 40.0, 10.0)?;
        let r = s.execute("sheetset", &json!({}))?;
        let message = r["message"].as_str().unwrap_or_default();
        assert!(message.contains("A601 Framing BOM updated, A611 Framing BOM (2)") && !message.contains("runs off"), "{r}");
        assert_eq!(body(&table(&s, "A601", "Framing BOM")?).len(), 1, "one row where it stands");
        assert_eq!(body(&table(&s, "A611", "Framing BOM (2)")?).len(), 2, "the rest on the next sheet");

        move_table(&mut s, "A001", 40.0, 10.0)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A001 Drawing List runs off the sheet")), "{r}");
        Ok(())
    }

    /// The plain lines of a display list, as segments.
    fn segments(list: &cadcraft_render::DisplayList) -> Vec<(cadcraft_geom::Vec2, cadcraft_geom::Vec2)> {
        list.prims
            .iter()
            .filter(|p| matches!(p.kind, cadcraft_render::Kind::Polyline))
            .flat_map(|p| {
                let v = &list.verts[p.start as usize..(p.start + p.len) as usize];
                v.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    fn a_set_sheet_plots_the_view_without_the_viewports_rectangle() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        let (vp, _) = only_viewport(&s, "A101")?;
        let d = s.doc()?;
        let (hw, hh) = (vp.width / 2.0, vp.height / 2.0);
        let (c, near) = (vp.center, |a: f64, b: f64| (a - b).abs() < 1e-6);
        let on_rect = |a: cadcraft_geom::Vec2, b: cadcraft_geom::Vec2| {
            (near(a.x, b.x) && (near(a.x, c.x - hw) || near(a.x, c.x + hw))) || (near(a.y, b.y) && (near(a.y, c.y - hh) || near(a.y, c.y + hh)))
        };
        let space = Space::Paper("A101".into());
        let opts = cadcraft_render::Options::default();
        let shown = segments(&cadcraft_render::build(d, &space, &opts));
        assert!(shown.iter().filter(|(a, b)| on_rect(*a, *b)).count() >= 4, "the border stays on screen: {shown:?}");
        let plotted = segments(&cadcraft_render::build_plot(d, &space, &opts));
        assert!(!plotted.iter().any(|(a, b)| on_rect(*a, *b)), "no rectangle on paper: {plotted:?}");
        // The 5000 mm wall at the viewport's scale.
        let wall = 5000.0 / crate::sheets::viewport_scale(&vp);
        assert!(plotted.iter().any(|(a, b)| near((b.x - a.x).abs(), wall) && near(a.y, b.y)), "the view's lines plot: {plotted:?}");
        Ok(())
    }

    /// The RGB colours a PDF's content stream sets, in 0..=1.
    fn pdf_colours(d: &Drawing, sheet: &str) -> T<Vec<[f64; 3]>> {
        let bytes = cadcraft_io::plot(d, &Space::Paper(sheet.into()), &json!({ "compress": false }))?;
        let pdf = craft_pdf::open_slice(&bytes, None).map_err(|e| format!("the PDF opens: {e:?}"))?;
        let pages = pdf.pages();
        let page = pages.iter().next().ok_or("no page")?;
        let content = String::from_utf8_lossy(page.page_stream().ok_or("no content")?).into_owned();
        let tokens: Vec<&str> = content.split_whitespace().collect();
        let mut out: Vec<[f64; 3]> = Vec::new();
        for w in tokens.windows(4) {
            if matches!(w[3], "RG" | "rg" | "SC" | "sc" | "SCN" | "scn")
                && let (Ok(r), Ok(g), Ok(b)) = (w[0].parse(), w[1].parse(), w[2].parse())
                && !out.contains(&[r, g, b])
            {
                out.push([r, g, b]);
            }
        }
        Ok(out)
    }

    #[test]
    fn a_red_layer_plots_black_and_a_chosen_table_survives() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        s.doc_mut()?.layer_mut("WALL-EXT").ok_or("no layer")?.color = cadcraft_color::Color::Index(1);
        let page = |d: &Drawing, name: &str| d.layout(name).map(|l| l.page.plot_style_table.clone());
        assert_eq!(page(s.doc()?, "A101").as_deref(), Some(MONOCHROME_CTB));
        let red = [1.0, 0.0, 0.0];
        let black = pdf_colours(s.doc()?, "A101")?;
        assert!(black.contains(&[0.0, 0.0, 0.0]) && !black.contains(&red), "{black:?}");
        // The same sheet in the object's colours prints red: the test can see it.
        let mut d = s.doc()?.clone();
        d.layouts.iter_mut().find(|l| l.name == "A101").ok_or("no layout")?.page.plot_style_table.clear();
        let coloured = pdf_colours(&d, "A101")?;
        assert!(coloured.contains(&red), "{coloured:?}");

        // A user's choice stands, and the screen keeps its colours.
        s.doc_mut()?.layouts.iter_mut().find(|l| l.name == "A101").ok_or("no layout")?.page.plot_style_table = "grayscale.ctb".to_owned();
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(page(s.doc()?, "A101").as_deref(), Some("grayscale.ctb"), "{r}");
        assert_eq!(undo_len(&s)?, n, "nothing to change: {r}");
        assert!(!s.doc()?.layout("A101").ok_or("no layout")?.page.show_plot_styles);
        Ok(())
    }

    #[test]
    fn older_sheets_move_in_one_undo_step_and_a_second_run_is_a_no_op() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        // As older sheets were built, with a foreign viewport beside them.
        let handles: Vec<cadcraft_doc::Handle> = {
            let d = s.doc()?;
            let mut out = Vec::new();
            for l in &d.layouts {
                for e in d.space(&Space::Paper(l.name.clone())).into_iter().flat_map(|st| st.iter()) {
                    if matches!(e.kind, EntityKind::Viewport(_))
                        && read_entity_data(&e.common).is_ok_and(|x| x.view_id.is_some() || x.assembly_of.is_some())
                    {
                        out.push(e.handle);
                    }
                }
            }
            out
        };
        assert!(!handles.is_empty());
        let (vp, _) = only_viewport(&s, "A101")?;
        let d = s.doc_mut()?;
        for h in &handles {
            d.modify_entity(*h, |e| e.common.layer = "0".to_owned())?;
        }
        for l in &mut d.layouts {
            l.page.plot_style_table.clear();
        }
        d.layers.retain(|l| l.name != VPORT_LAYER);
        let foreign = d.add(&Space::Paper("A201".into()), cadcraft_doc::Common::default(), EntityKind::Viewport(vp))?;
        let layer_of = |d: &Drawing, h| d.entity(h).map(|e| e.common.layer.clone());

        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step: {r}");
        let d = s.doc()?;
        for h in &handles {
            assert_eq!(layer_of(d, *h).as_deref(), Some(VPORT_LAYER), "{r}");
        }
        assert_eq!(layer_of(d, foreign).as_deref(), Some("0"), "a foreign viewport stays");
        assert!(d.layer(VPORT_LAYER).is_some_and(|l| !l.plot));
        for name in set_sheets(d) {
            assert_eq!(d.layout(&name).ok_or("no layout")?.page.plot_style_table, MONOCHROME_CTB, "{name}");
        }
        assert!(r["message"].as_str().ok_or("no message")?.contains(&format!("; {} sheets updated for plotting", set_sheets(d).len())), "{r}");

        let again = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "no change, no undo step: {again}");
        assert!(!again["message"].as_str().ok_or("no message")?.contains("updated for plotting"), "{again}");

        s.execute("undo", &json!({}))?;
        let d = s.doc()?;
        for h in &handles {
            assert_eq!(layer_of(d, *h).as_deref(), Some("0"), "undone");
        }
        assert!(d.layout("A101").ok_or("no layout")?.page.plot_style_table.is_empty(), "undone");
        Ok(())
    }

    #[test]
    fn proposed_lines_are_counted_and_drop_to_zero_after_accept() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        // A section made across the drawn room starts with its proposed lines.
        let (mut s, [ground, ..]) = set()?;
        let cut = json!({ "name": "Section B", "hostViewId": ground.0, "cutFrom": {"x": 0, "y": 3000}, "cutTo": {"x": 5000, "y": 3000}, "inferLines": true });
        let sec = id(&s.execute("newsectionline", &cut)?)?;
        let proposals = |s: &Session| -> T<Vec<cadcraft_doc::Handle>> {
            let d = s.doc()?;
            let block = d.block(&view_block_name(sec)).ok_or("no block")?;
            let unaccepted =
                |e: &&std::sync::Arc<cadcraft_doc::Entity>| read_entity_data(&e.common).is_ok_and(|x| x.ai_origin.is_some_and(|o| !o.accepted));
            Ok(block.entities.iter().filter(unaccepted).map(|e| e.handle).collect())
        };
        let lines = proposals(&s)?;
        assert!(!lines.is_empty(), "the fixture proposes lines");
        let dir = crate::testdir::TempDir::new("sheetset-ai")?;
        let path = dir.join("set.pdf").to_string_lossy().into_owned();

        // Only with a plot: a sheet with no PDF says nothing about it.
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r.get("proposedLines").is_none(), "{r}");
        let r = s.execute("sheetset", &json!({ "pdf": path }))?;
        assert_eq!(r["proposedLines"], lines.len(), "{r}");
        let n = lines.len();
        let plural = if n == 1 {
            "; 1 proposed AI line plots as drawn: accept or erase it.".to_owned()
        } else {
            format!("; {n} proposed AI lines plot as drawn: accept or erase them.")
        };
        assert!(r["message"].as_str().ok_or("no message")?.contains(&plural), "{r}");

        // The plot counts what SETCHECK lists; a run without one says nothing of it.
        let n = s.execute("setcheck", &json!({}))?["findings"].as_array().ok_or("no findings")?.len();
        assert!(n > 1 && r["message"].as_str().is_some_and(|m| m.ends_with(&format!(". {n} things to check: SETCHECK"))), "{n}: {r}");
        let quiet = s.execute("sheetset", &json!({}))?;
        assert!(!quiet["message"].as_str().ok_or("no message")?.contains("SETCHECK"), "{quiet}");

        let hexes: Vec<String> = lines.iter().map(|h| h.hex()).collect();
        s.execute("accept", &json!({ "handles": hexes }))?;
        assert!(proposals(&s)?.is_empty());
        let r = s.execute("sheetset", &json!({ "pdf": path }))?;
        assert_eq!(r["proposedLines"], 0, "{r}");
        assert!(!r["message"].as_str().ok_or("no message")?.contains("proposed"), "{r}");
        Ok(())
    }

    /// Adds a line to `view`'s block from the origin to `(x, 0)`.
    fn far_line(s: &mut Session, view: Id, x: f64) -> R {
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [x, 0]], "closed": false }))?;
        s.execute("editview", &json!({}))?;
        Ok(())
    }

    fn refit_layouts(r: &Value) -> Vec<(String, f64)> {
        r["refit"].as_array().map_or_else(Vec::new, |a| {
            a.iter().map(|x| (x["layout"].as_str().unwrap_or_default().to_owned(), x["scale"].as_f64().unwrap_or_default())).collect()
        })
    }

    fn inside_window(s: &Session, view: Id, vp: &cadcraft_doc::Viewport) -> T<bool> {
        let ext = s.doc()?.extents(&Space::Block(view_block_name(view)));
        let (hw, hh) = (vp.width * viewport_scale(vp) / 2.0, vp.view_height / 2.0);
        let c = vp.view_center;
        Ok(ext.min.x >= c.x - hw && ext.max.x <= c.x + hw && ext.min.y >= c.y - hh && ext.max.y <= c.y + hh)
    }

    #[test]
    fn a_plan_that_outgrew_its_viewport_recentres_at_its_scale_then_goes_larger() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let (old, _) = only_viewport(&s, "A101")?;
        assert_eq!(viewport_scale(&old), 50.0);

        // Too far for the window, but the viewport holds it at 1:50.
        far_line(&mut s, ground, old.width * 50.0 * 0.7)?;
        assert!(!inside_window(&s, ground, &old)?, "the line is cut off");
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(refit_layouts(&r), [("A101".to_owned(), 50.0)], "{r}");
        assert_eq!(r["refit"][0]["view"], ground.0);
        assert!(r["message"].as_str().is_some_and(|m| m.contains("; 1 viewport refit (A101 now 1:50)")), "{r}");
        let (vp, _) = only_viewport(&s, "A101")?;
        assert!(inside_window(&s, ground, &vp)?, "centred on the extents");
        assert_eq!((vp.width, vp.height, vp.center, vp.view_height), (old.width, old.height, old.center, old.view_height), "only the centre moved");
        assert_eq!(sheet_titles(&s, "A101")?[0].2, "1:50");

        // One undo restores the old window.
        s.undo()?;
        let (back, _) = only_viewport(&s, "A101")?;
        assert_eq!((back.view_center, back.view_height), (old.view_center, old.view_height));
        s.redo()?;

        // Past what 1:50 holds: the next larger denominator, and the title follows.
        far_line(&mut s, ground, old.width * 50.0 * 1.5)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(refit_layouts(&r), [("A101".to_owned(), 100.0)], "{r}");
        assert!(r["message"].as_str().is_some_and(|m| m.contains("; 1 viewport refit (A101 now 1:100)")), "{r}");
        let (vp, _) = only_viewport(&s, "A101")?;
        assert!(inside_window(&s, ground, &vp)?);
        assert_eq!(vp.center, old.center, "same place on the sheet");
        assert_eq!(sheet_titles(&s, "A101")?[0].2, "1:100");

        // Done: a second run changes nothing.
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n, "no undo step");
        assert_eq!(r["refit"], json!([]), "{r}");
        Ok(())
    }

    #[test]
    fn a_viewport_panned_by_hand_that_still_shows_everything_is_untouched() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        let d = s.doc_mut()?;
        let l = d.layout("A101").ok_or("no layout")?;
        let h = l.entities.iter().find(|e| matches!(&e.kind, EntityKind::Viewport(vp) if vp.id > 1)).map(|e| e.handle).ok_or("no viewport")?;
        d.modify_entity(h, |e| {
            if let EntityKind::Viewport(vp) = &mut e.kind {
                vp.view_center += cadcraft_geom::Vec2::new(500.0, -300.0);
            }
        })?;
        let (panned, _) = only_viewport(&s, "A101")?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(r["refit"], json!([]), "{r}");
        assert_eq!(undo_len(&s)?, n, "no undo step");
        let (vp, _) = only_viewport(&s, "A101")?;
        assert_eq!((vp.view_center, vp.view_height), (panned.view_center, panned.view_height));
        Ok(())
    }

    #[test]
    fn the_pdf_shows_the_refit_viewport_and_its_title() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let (old, _) = only_viewport(&s, "A101")?;
        far_line(&mut s, ground, old.width * 50.0 * 1.5)?;
        let dir = crate::testdir::TempDir::new("sheetset-refit")?;
        let path = dir.join("set.pdf");
        let path_s = path.to_string_lossy().into_owned();
        let a101_page = |p: &std::path::Path| -> T<Vec<u8>> {
            let pdf = craft_pdf::open_slice(&std::fs::read(p)?, None).map_err(|e| format!("{e:?}"))?;
            let pages = pdf.pages();
            let page = pages.get(1).ok_or("no page")?;
            Ok(page.page_stream().ok_or("no content")?.to_vec())
        };
        let r = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        assert_eq!(refit_layouts(&r), [("A101".to_owned(), 100.0)], "{r}");
        let first = a101_page(&path)?;
        // A run with nothing left to change plots the drawing as it now stands: the same page.
        let r = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        assert_eq!(r["refit"], json!([]), "{r}");
        assert_eq!(first, a101_page(&path)?, "the first PDF already showed the refit, its title and annotation");
        Ok(())
    }

    #[test]
    fn a_sheet_whose_view_is_not_placed_is_reported_and_unchanged() -> R {
        let (mut s, [ground, first, _, sec]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let (old, _) = only_viewport(&s, "A102")?;
        let (old_sec, _) = only_viewport(&s, "A301")?;
        far_line(&mut s, first, old.width * 50.0 * 1.5)?;
        far_line(&mut s, sec, old_sec.width * 50.0 * 1.5)?;
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        for v in &mut doc.views {
            if let AnyView::Plan(p) = v
                && p.id == first
            {
                p.placement = None;
            }
        }
        doc.views.retain(|v| v.id() != sec);
        write_document(d, &doc)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(r["refit"], json!([]), "{r}");
        // The legend loses its Section row with the section (LAMB T706).
        assert!(laid(&r).iter().all(|(_, group, _)| group == "list" || group == "legend"), "only the list's rows and the legend change: {r}");
        let m = r["message"].as_str().ok_or("no message")?;
        assert!(m.contains("; A102 shows First, which is not placed"), "{m}");
        assert!(m.contains(&format!("; A301 shows view {}, which is not placed", sec.0)), "{m}");
        let (vp, _) = only_viewport(&s, "A102")?;
        assert_eq!((vp.view_center, vp.view_height), (old.view_center, old.view_height));
        let (vp, _) = only_viewport(&s, "A301")?;
        assert_eq!((vp.view_center, vp.view_height), (old_sec.view_center, old_sec.view_height));
        assert_eq!(view_sheet_ref(s.doc()?, ground), Some((1, "A101".to_owned())));
        Ok(())
    }

    /// A line of `length` drawn along y = `y` in the view being edited, on the current layer.
    fn line_of(s: &mut Session, y: f64, length: f64) -> T<String> {
        new_handle(s, "line", json!({ "points": [[0, y], [length, y]] }))
    }

    /// [`line_of`] in `view`, whose block alone is searched: drawing in a vertical view can add
    /// generated entities to other blocks.
    fn line_in(s: &mut Session, view: Id, y: f64, length: f64) -> T<String> {
        let all = |s: &Session| -> T<Vec<Handle>> {
            Ok(s.doc()?.block(&view_block_name(view)).ok_or("no block")?.entities.iter().map(|e| e.handle).collect())
        };
        let before = all(s)?;
        s.execute("line", &json!({ "points": [[0, y], [length, y]] }))?;
        let h = all(s)?.into_iter().find(|h| !before.contains(h)).ok_or("nothing added")?;
        Ok(format!("{:X}", h.0))
    }

    /// The width (mm) `layout` plots the line of `length` (model mm) with, in monochrome.
    fn plotted_width(d: &Drawing, layout: &str, length: f64) -> T<f32> {
        let table = cadcraft_doc::plot_style_table(d, MONOCHROME_CTB).ok_or("no table")?;
        let opts = cadcraft_render::Options { lineweights: true, plot_style_table: Some(std::sync::Arc::new(table)), ..Default::default() };
        let space = Space::Paper(layout.into());
        let list = cadcraft_render::build_plot(d, &space, &opts);
        let port = d.space(&space).ok_or("no sheet")?.iter().find_map(|e| match &e.kind {
            EntityKind::Viewport(v) if read_entity_data(&e.common).is_ok_and(|x| x.view_id.is_some()) => Some(v.clone()),
            _ => None,
        });
        let want = length / crate::sheets::viewport_scale(&port.ok_or("no viewport")?);
        let widths: Vec<f32> = list
            .prims
            .iter()
            .filter(|p| matches!(p.kind, cadcraft_render::Kind::Polyline) && p.len == 2)
            .filter(|p| {
                let v = &list.verts[p.start as usize..(p.start + p.len) as usize];
                ((v[1].x - v[0].x).hypot(v[1].y - v[0].y) - want).abs() < 1e-6
            })
            .map(|p| p.lw)
            .collect();
        match widths.as_slice() {
            [w] => Ok(*w),
            found => Err(format!("{layout}: a line {length} long plots as {found:?}").into()),
        }
    }

    /// The widths `layout` plots with along the segment `a`–`b` of its LAMB viewport (model mm),
    /// in monochrome: of every straight stroke that lies on it, a dash or a dimension line's part included.
    fn widths_along(d: &Drawing, layout: &str, a: Vec3, b: Vec3) -> T<Vec<f32>> {
        let table = cadcraft_doc::plot_style_table(d, MONOCHROME_CTB).ok_or("no table")?;
        let opts = cadcraft_render::Options { lineweights: true, plot_style_table: Some(std::sync::Arc::new(table)), ..Default::default() };
        let space = Space::Paper(layout.into());
        let list = cadcraft_render::build_plot(d, &space, &opts);
        let port = d.space(&space).ok_or("no sheet")?.iter().find_map(|e| match &e.kind {
            EntityKind::Viewport(v) if read_entity_data(&e.common).is_ok_and(|x| x.view_id.is_some()) => Some(v.clone()),
            _ => None,
        });
        let port = port.ok_or("no viewport")?;
        let n = crate::sheets::viewport_scale(&port);
        let paper = |p: Vec3| ((p.x - port.view_center.x) / n + port.center.x, (p.y - port.view_center.y) / n + port.center.y);
        let ((ax, ay), (bx, by)) = (paper(a), paper(b));
        let len = (bx - ax).hypot(by - ay);
        let on = |x: f64, y: f64| {
            let (along, off) = (((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len, ((x - ax) * (by - ay) - (y - ay) * (bx - ax)) / len);
            off.abs() < 1e-3 && (-1e-3..=len + 1e-3).contains(&along)
        };
        let mut out: Vec<f32> = Vec::new();
        for p in list.prims.iter().filter(|p| matches!(p.kind, cadcraft_render::Kind::Polyline) && p.len >= 2) {
            let v = &list.verts[p.start as usize..(p.start + p.len) as usize];
            if v.windows(2).any(|e| e.iter().all(|q| on(q.x, q.y))) && !out.contains(&p.lw) {
                out.push(p.lw);
            }
        }
        Ok(out)
    }

    /// The annotation block of `view`: its LINEs, and each dimension's line, as (what, from, to).
    fn generated_lines(d: &Drawing, view: Id) -> T<Vec<(&'static str, Vec3, Vec3)>> {
        let block = d.block(&annotation_block_name(view)).ok_or("no annotation block")?;
        let line = |e: &cadcraft_doc::Entity| match &e.kind {
            EntityKind::Line(l) if e.common.linetype.eq_ignore_ascii_case(crate::annotations::GRID_LINETYPE) => Some(("grid", l.a, l.b)),
            EntityKind::Line(l) => Some(("mark", l.a, l.b)),
            EntityKind::Dimension(dm) => {
                let cadcraft_doc::DimKind::Linear { rotation, .. } = &dm.kind else { return None };
                let (c, s) = (rotation.cos(), rotation.sin());
                let foot = |p: Vec3| {
                    let t = (p.x - dm.defpt.x) * c + (p.y - dm.defpt.y) * s;
                    Vec3::new(dm.defpt.x + t * c, dm.defpt.y + t * s, 0.0)
                };
                Some(("dimension", foot(dm.p13), foot(dm.p14)))
            }
            _ => None,
        };
        Ok(block.entities.iter().filter_map(|e| line(e)).collect())
    }

    #[test]
    fn generated_marks_plot_lighter_than_what_is_drawn_unless_the_views_layer_has_a_weight() -> R {
        let (mut s, plan) = crate::annotations::tests::dressed_house()?;
        crate::annotations::tests::everything_on(&mut s, plan)?;
        s.execute("editview", &json!({}))?;
        s.execute("sheetset", &json!({}))?;
        let d = s.doc()?;
        let sheet_of = |d: &Drawing, v: Id| -> T<String> { Ok(view_sheet_ref(d, v).ok_or("no sheet")?.1) };
        let sheet = sheet_of(d, plan)?;
        let at = |x: f64, y: f64| Vec3::new(x, y, 0.0);
        assert_eq!(widths_along(d, &sheet, at(1500.0, 6100.0), at(5070.0, 6100.0))?, [0.25], "the stair, a seen line");
        assert_eq!(widths_along(d, &sheet, at(3000.0, 183.0), at(5400.0, 183.0))?, [0.5], "a cut wall's face");
        let check = |d: &Drawing, view: Id, want: &dyn Fn(&str) -> f32| -> T<Vec<&'static str>> {
            let sheet = sheet_of(d, view)?;
            let mut seen = Vec::new();
            for (what, a, b) in generated_lines(d, view)? {
                let got = widths_along(d, &sheet, a, b)?;
                assert!(got.contains(&want(what)), "{what} {a:?} {b:?} on {sheet}: {got:?}");
                seen.push(what);
            }
            Ok(seen)
        };
        let light = |what: &str| if what == "grid" { 0.13 } else { 0.18 };
        let on_plan = check(d, plan, &light)?;
        for what in ["mark", "dimension", "grid"] {
            assert!(on_plan.contains(&what), "{what}: {on_plan:?}");
        }

        s.execute("layer.set", &json!({ "name": view_block_name(plan), "lineweight": 0.35 }))?;
        check(s.doc()?, plan, &|_| 0.35)?;

        let (mut s, _, section, ..) = crate::annotations::tests::levelled()?;
        s.execute("editview", &json!({}))?;
        s.execute("sheetset", &json!({}))?;
        let on_section = check(s.doc()?, section, &light)?;
        assert!(on_section.contains(&"mark") && on_section.contains(&"dimension"), "the level lines and heights: {on_section:?}");
        Ok(())
    }

    /// The widths (hundredths of a mm) a sheet's PDF strokes with.
    fn pdf_widths(d: &Drawing, sheet: &str) -> T<Vec<i64>> {
        let bytes = cadcraft_io::plot(d, &Space::Paper(sheet.into()), &json!({ "compress": false }))?;
        let pdf = craft_pdf::open_slice(&bytes, None).map_err(|e| format!("the PDF opens: {e:?}"))?;
        let pages = pdf.pages();
        let page = pages.iter().next().ok_or("no page")?;
        let content = String::from_utf8_lossy(page.page_stream().ok_or("no content")?).into_owned();
        let tokens: Vec<&str> = content.split_whitespace().collect();
        let mut out: Vec<i64> = Vec::new();
        for w in tokens.windows(2).filter(|w| w[1] == "w") {
            let hundredths = (w[0].parse::<f64>()? * 25.4 / 72.0 * 100.0).round() as i64;
            if !out.contains(&hundredths) {
                out.push(hundredths);
            }
        }
        Ok(out)
    }

    fn weight_of(s: &Session, handle: &str) -> T<Lineweight> {
        let h = Handle::parse_hex(handle).ok_or("not a handle")?;
        Ok(s.doc()?.entity(h).ok_or("no entity")?.common.lineweight)
    }

    #[test]
    fn a_plans_cut_lines_plot_heavier_than_its_seen_lines_in_one_undo_step() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        s.execute("layer.new", &json!({ "name": "MIXED", "current": true }))?;
        let cut = line_of(&mut s, 1000.0, 3100.0)?;
        let seen = line_of(&mut s, 1500.0, 2100.0)?;
        let grid = line_of(&mut s, 2000.0, 2300.0)?;
        let note = line_of(&mut s, 2500.0, 2700.0)?;
        for (h, role) in [(&seen, "seen"), (&grid, "datum"), (&note, "annotation")] {
            s.execute("setrole", &json!({ "handles": [h], "role": role }))?;
        }
        s.execute("editview", &json!({}))?;

        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step: {r}");
        let d = s.doc()?;
        let w = |len| plotted_width(d, "A101", len);
        assert_eq!((w(3100.0)?, w(2100.0)?, w(2300.0)?, w(2700.0)?), (0.5, 0.25, 0.13, 0.18), "{r}");
        assert_eq!(weight_of(&s, &seen)?, Lineweight::ByLayer, "seen stays at the default");
        // On paper, in the monochrome PDF.
        let widths = pdf_widths(d, "A101")?;
        assert!(widths.contains(&50) && widths.contains(&25), "{widths:?}");
        let weighted = r["weighted"].as_u64().ok_or("no count")?;
        assert!(weighted >= 3, "{r}");
        assert!(r["message"].as_str().ok_or("no message")?.contains(&format!("; {weighted} lines weighted by role")), "{r}");

        // A rerun stamps nothing and adds no undo step.
        let again = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "no undo step: {again}");
        assert_eq!(again["weighted"], 0, "{again}");
        assert!(!again["message"].as_str().ok_or("no message")?.contains("weighted"), "{again}");

        // One new line is one line, in the singular.
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let later = line_of(&mut s, 3000.0, 3300.0)?;
        s.execute("editview", &json!({}))?;
        let one = s.execute("sheetset", &json!({}))?;
        assert_eq!(one["weighted"], 1, "{one}");
        assert!(one["message"].as_str().ok_or("no message")?.contains("; 1 line weighted by role"), "{one}");
        s.execute("undo", &json!({}))?;
        assert_eq!(weight_of(&s, &later)?, Lineweight::ByLayer, "undone");
        assert_eq!(weight_of(&s, &cut)?, Lineweight::Mm100(50), "the earlier stamp stays");

        // Undoing back past the first run restores every stamp along with the sheets.
        while undo_len(&s)? > n {
            s.execute("undo", &json!({}))?;
        }
        assert_eq!(weight_of(&s, &cut)?, Lineweight::ByLayer, "undone");
        assert!(s.doc()?.layout("A101").is_none(), "the sheets go with it");
        Ok(())
    }

    #[test]
    fn a_rerun_writes_the_same_pdf() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, _) = set()?;
        let dir = crate::testdir::TempDir::new("sheetset-weights")?;
        let path = dir.join("set.pdf");
        let path_s = path.to_string_lossy().into_owned();
        s.execute("sheetset", &json!({ "pdf": path_s }))?;
        let first = std::fs::read(&path)?;
        let n = undo_len(&s)?;
        let again = s.execute("sheetset", &json!({ "pdf": path_s }))?;
        let second = std::fs::read(&path)?;
        assert_eq!(again["weighted"], 0, "{again}");
        assert_eq!(undo_len(&s)?, n, "{again}");
        assert!(first == second, "the PDF bytes are unchanged: {} and {} long", first.len(), second.len());
        Ok(())
    }

    #[test]
    fn a_vertical_views_lines_are_weighted_by_their_own_role() -> R {
        let (mut s, [_, _, elev, _]) = set()?;
        s.execute("editview", &json!({ "viewId": elev.0 }))?;
        s.execute("layer.new", &json!({ "name": "BEYOND", "current": true }))?;
        let seen = line_in(&mut s, elev, 500.0, 1000.0)?; // A cut-default layer stamps seen in a vertical.
        let cut = line_in(&mut s, elev, 900.0, 1200.0)?;
        s.execute("setrole", &json!({ "handles": [&cut], "role": "cut" }))?;
        s.execute("editview", &json!({}))?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(weight_of(&s, &seen)?, Lineweight::ByLayer);
        assert_eq!(weight_of(&s, &cut)?, Lineweight::Mm100(50));
        Ok(())
    }

    #[test]
    fn a_chosen_weight_stands_and_layer_0_goes_by_the_views_layer() -> R {
        let (mut s, [ground, first, ..]) = set()?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        s.execute("layer.new", &json!({ "name": "CHOSEN", "current": true }))?;
        let on_chosen = line_of(&mut s, 1000.0, 3100.0)?;
        s.execute("layer.new", &json!({ "name": "PLAIN", "current": true }))?;
        let own = line_of(&mut s, 1500.0, 2100.0)?;
        let by_block = line_of(&mut s, 1700.0, 2200.0)?;
        let on_zero = line_of(&mut s, 2000.0, 2300.0)?;
        s.execute("editview", &json!({ "viewId": first.0 }))?;
        let zero_chosen = line_of(&mut s, 500.0, 2400.0)?;
        s.execute("editview", &json!({}))?;
        let at = |h: &str| Handle::parse_hex(h).ok_or("not a handle");
        let d = s.doc_mut()?;
        d.layer_mut("CHOSEN").ok_or("no layer")?.lineweight = Lineweight::Mm100(70);
        d.layer_mut(&view_block_name(first)).ok_or("no view layer")?.lineweight = Lineweight::Mm100(35);
        d.modify_entity(at(&own)?, |e| e.common.lineweight = Lineweight::Mm100(35))?;
        d.modify_entity(at(&by_block)?, |e| e.common.lineweight = Lineweight::ByBlock)?;
        d.modify_entity(at(&on_zero)?, |e| e.common.layer = "0".to_owned())?;
        d.modify_entity(at(&zero_chosen)?, |e| e.common.layer = "0".to_owned())?;

        s.execute("sheetset", &json!({}))?;
        assert_eq!(weight_of(&s, &on_chosen)?, Lineweight::ByLayer, "the layer's weight stands");
        assert_eq!(weight_of(&s, &own)?, Lineweight::Mm100(35), "the entity's weight stands");
        assert_eq!(weight_of(&s, &by_block)?, Lineweight::ByBlock, "so does ByBlock");
        assert_eq!(weight_of(&s, &on_zero)?, Lineweight::Mm100(50), "layer 0 goes by the view's plain layer");
        assert_eq!(weight_of(&s, &zero_chosen)?, Lineweight::ByLayer, "this view's layer has a weight chosen");
        let d = s.doc()?;
        let sheet = view_sheet_ref(d, ground).ok_or("no sheet")?.1;
        assert_eq!(plotted_width(d, &sheet, 2300.0)?, 0.5, "the renderer agrees about layer 0");
        assert_eq!(plotted_width(d, &sheet, 3100.0)?, 0.7, "the layer's weight plots");
        let sheet = view_sheet_ref(d, first).ok_or("no sheet")?.1;
        assert_eq!(plotted_width(d, &sheet, 2400.0)?, 0.35, "layer 0 plots at the view layer's weight");
        Ok(())
    }

    #[test]
    fn details_and_assembly_blocks_are_not_stamped() -> R {
        let (mut s, plan) = stud_room()?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        s.execute("editview", &json!({}))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["weighted"].as_u64().ok_or("no count")? > 0, "{r}");
        let d = s.doc()?;
        let doc = read_document(d)?;
        let detail = doc.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        for name in [view_block_name(detail), assembly_block_name(plan)] {
            let b = d.block(&name).ok_or_else(|| format!("no block {name}"))?;
            assert!(b.entities.iter().next().is_some(), "{name} has lines");
            assert!(b.entities.iter().all(|e| e.common.lineweight == Lineweight::ByLayer), "{name}");
        }
        Ok(())
    }

    /// A project of `lambproject`'s plan alone, plus a vertical view per `(command, name, width,
    /// height)`, each drawn as a rectangle of that size (`width` 0: undrawn). Returns (session, plan,
    /// the views).
    fn drawn_verticals(views: &[(&str, &str, f64, f64)]) -> T<(Session, Id, Vec<Id>)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?)?;
        let mut ids = Vec::new();
        for (k, (command, name, w, h)) in views.iter().enumerate() {
            ids.push(add_vertical(&mut s, plan, command, name, 6000.0 + 500.0 * k as f64, *w, *h)?);
        }
        Ok((s, plan, ids))
    }

    /// One vertical view on `plan` with its cut at `y`, drawn as a `w` × `h` rectangle unless `w` is 0.
    fn add_vertical(s: &mut Session, plan: Id, command: &str, name: &str, y: f64, w: f64, h: f64) -> T<Id> {
        let v = id(&s.execute(command, &json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": 0, "y": y}, "cutTo": {"x": 5000, "y": y} }))?)?;
        if w > 0.0 {
            s.execute("editview", &json!({ "viewId": v.0 }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [w, 0], [w, h], [0, h]], "closed": true }))?;
            s.execute("editview", &json!({}))?;
        }
        Ok(v)
    }

    /// Layout `name`'s sheet viewports with the view each names, in numbering order.
    fn sheet_viewports(s: &Session, name: &str) -> T<Vec<(Id, cadcraft_doc::Viewport)>> {
        let l = s.doc()?.layout(name).ok_or("no layout")?;
        let mut out: Vec<(Id, cadcraft_doc::Viewport)> = l
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Viewport(vp) if vp.id > 1 => Some((read_entity_data(&e.common).ok()?.view_id?, vp.clone())),
                _ => None,
            })
            .collect();
        out.sort_by_key(|(_, vp)| vp.id);
        Ok(out)
    }

    /// Whether `vp`'s window holds `view`'s extents and its annotation's.
    fn shows_all_of(s: &Session, view: Id, vp: &cadcraft_doc::Viewport) -> T<bool> {
        let d = s.doc()?;
        let (hw, hh) = (vp.width * viewport_scale(vp) / 2.0, vp.view_height / 2.0);
        let c = vp.view_center;
        let blocks = [view_block_name(view), annotation_block_name(view)];
        Ok(blocks.into_iter().map(|b| d.extents(&Space::Block(b))).all(|b| {
            b.is_empty() || (b.min.x >= c.x - hw - 1e-6 && b.max.x <= c.x + hw + 1e-6 && b.min.y >= c.y - hh - 1e-6 && b.max.y <= c.y + hh + 1e-6)
        }))
    }

    /// Each viewport of `layout` and its title clear of the others and inside the usable area.
    fn assert_packed(s: &Session, layout: &str) -> R {
        let d = s.doc()?;
        let area = crate::sheets::usable_area(&cadcraft_render::sheet(d, layout).ok_or("no sheet")?);
        const TITLE: f64 = 15.0;
        let claims: Vec<(f64, f64, f64, f64)> = sheet_viewports(s, layout)?
            .iter()
            .map(|(_, vp)| {
                (vp.center.x - vp.width / 2.0, vp.center.y - vp.height / 2.0 - TITLE, vp.center.x + vp.width / 2.0, vp.center.y + vp.height / 2.0)
            })
            .collect();
        for (i, a) in claims.iter().enumerate() {
            assert!(a.0 >= area.min.x - 1e-6 && a.1 >= area.min.y - 1e-6 && a.2 <= area.max.x + 1e-6 && a.3 <= area.max.y + 1e-6, "{layout}: {a:?}");
            for b in &claims[i + 1..] {
                assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1, "{layout}: {a:?} and {b:?}");
            }
        }
        Ok(())
    }

    /// The text values in `view`'s annotation block.
    fn annotation_texts(s: &Session, view: Id) -> T<Vec<String>> {
        let b = s.doc()?.block(&annotation_block_name(view)).ok_or("no annotation block")?;
        Ok(b.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) => Some(t.value.clone()),
                _ => None,
            })
            .collect())
    }

    const ELEV: &str = "newelevationline";
    const SECT: &str = "newsectionline";
    const FOUR: [(&str, &str, f64, f64); 4] =
        [(ELEV, "North", 5000.0, 3000.0), (ELEV, "East", 5000.0, 3000.0), (ELEV, "South", 5000.0, 3000.0), (ELEV, "West", 5000.0, 3000.0)];

    #[test]
    fn four_elevations_share_a_sheet_numbered_in_document_order() -> R {
        let (mut s, plan, ids) = drawn_verticals(&FOUR)?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let elevations: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "elevation").collect();
        assert_eq!(elevations, [("A201".to_owned(), "elevation".to_owned(), ids.iter().map(|v| v.0).collect())], "{r}");
        assert!(r["message"].as_str().unwrap_or_default().contains("A201 (4 views)"), "{r}");
        assert!(s.doc()?.layout("A202").is_none());

        let vps = sheet_viewports(&s, "A201")?;
        assert_eq!(vps.iter().map(|(v, _)| *v).collect::<Vec<_>>(), ids);
        assert_packed(&s, "A201")?;
        let mut titles = sheet_titles(&s, "A201")?;
        titles.sort();
        let cut = annotation_texts(&s, plan)?;
        for (k, ((view, vp), name)) in vps.iter().zip(["North", "East", "South", "West"]).enumerate() {
            let num = k + 1;
            assert_eq!(viewport_scale(vp), 50.0, "the plot scale on ARCH D");
            assert!(shows_all_of(&s, *view, vp)?, "{view:?} in {vp:?}");
            assert_eq!(view_sheet_ref(s.doc()?, *view), Some((num, "A201".to_owned())));
            assert_eq!(titles[k], (num.to_string(), name.to_owned(), "1:50".to_owned()), "{titles:?}");
            let reference = format!("{num}/A201");
            assert!(cut.windows(2).any(|w| w[0] == name && w[1] == reference), "{name} {reference} in {cut:?}");
        }

        // A rerun adds nothing, refits nothing and takes no undo step.
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "no undo step");
        assert_eq!(r["alreadyOnSheets"], 5, "the plan and the four: {r}");
        assert_eq!(r["sheets"], json!([]), "{r}");
        assert_eq!(r["refit"], json!([]), "{r}");

        s.undo()?;
        assert!(s.doc()?.layout("A201").is_none() && s.doc()?.layout("A101").is_none(), "one undo removes the run");
        Ok(())
    }

    #[test]
    fn sections_overflow_in_order_and_a_long_one_takes_its_own_scale() -> R {
        // 250 × 200 on paper before the annotation's room: more than one sheet holds.
        let many: Vec<String> = (1..=7).map(|k| format!("S{k}")).collect();
        let spec: Vec<(&str, &str, f64, f64)> = many.iter().map(|n| (SECT, n.as_str(), 10_000.0, 8000.0)).collect();
        let (mut s, _, ids) = drawn_verticals(&spec)?;
        let r = s.execute("sheetset", &json!({}))?;
        let sections: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "section").collect();
        assert_eq!(sections.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["A301", "A302"], "{r}");
        let order: Vec<u64> = sections.iter().flat_map(|x| x.2.iter().copied()).collect();
        assert_eq!(order, ids.iter().map(|v| v.0).collect::<Vec<_>>(), "in document order: {r}");
        let first = sections[0].2.len();
        assert!(first > 1 && first < ids.len(), "{r}");
        let message = r["message"].as_str().unwrap_or_default();
        assert!(message.contains(&format!("A301 ({first} views), A302 ")), "{message}");
        for layout in ["A301", "A302"] {
            assert_packed(&s, layout)?;
        }
        assert_eq!(view_sheet_ref(s.doc()?, ids[first]), Some((1, "A302".to_owned())));

        let (mut s, _, ids) =
            drawn_verticals(&[(SECT, "Short", 5000.0, 3000.0), (SECT, "Long", 100_000.0, 3000.0), (SECT, "Also short", 5000.0, 3000.0)])?;
        let r = s.execute("sheetset", &json!({}))?;
        let vps = sheet_viewports(&s, "A301")?;
        assert_eq!(vps.iter().map(|(v, vp)| (*v, viewport_scale(vp))).collect::<Vec<_>>(), [(ids[0], 50.0), (ids[1], 200.0), (ids[2], 50.0)], "{r}");
        assert_packed(&s, "A301")?;
        for (view, vp) in &vps {
            assert!(shows_all_of(&s, *view, vp)?, "{view:?} in {vp:?}");
        }
        let long = sheet_titles(&s, "A301")?.into_iter().find(|t| t.1 == "Long").ok_or("no title")?;
        assert_eq!(long.2, "1:200", "the title has its own scale from the first run");
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(r["refit"], json!([]), "{r}");
        Ok(())
    }

    #[test]
    fn a_later_elevation_gets_a_new_sheet_and_an_empty_section_its_own() -> R {
        let (mut s, plan, ids) = drawn_verticals(&[
            (ELEV, "North", 5000.0, 3000.0),
            (ELEV, "East", 5000.0, 3000.0),
            (SECT, "Drawn", 5000.0, 3000.0),
            (SECT, "Empty", 0.0, 0.0),
        ])?;
        let r = s.execute("sheetset", &json!({}))?;
        let sections: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "section").map(|(l, _, v)| (l, v)).collect();
        assert_eq!(sections, [("A301".to_owned(), vec![ids[2].0]), ("A302".to_owned(), vec![ids[3].0])], "{r}");
        assert!(r["message"].as_str().unwrap_or_default().contains("A301 Drawn, A302 Empty"), "{r}");
        // An undrawn view keeps create_sheet's viewport, with room for what is drawn later.
        let area = crate::sheets::usable_area(&cadcraft_render::sheet(s.doc()?, "A302").ok_or("no sheet")?);
        let (vp, _) = only_viewport(&s, "A302")?;
        assert!((vp.width - area.width() * 0.9).abs() < 1e-6 && (vp.height - area.height() * 0.9).abs() < 1e-6, "{vp:?}");

        let held = sheet_viewports(&s, "A201")?;
        let later = add_vertical(&mut s, plan, ELEV, "South", 9000.0, 5000.0, 3000.0)?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let new: Vec<_> = laid(&r).into_iter().filter(|(_, g, _)| g == "elevation").map(|(l, _, v)| (l, v)).collect();
        assert_eq!(new, [("A202".to_owned(), vec![later.0])], "{r}");
        assert_eq!(r["alreadyOnSheets"], 5, "the plan, two elevations, two sections: {r}");
        assert!(r["message"].as_str().unwrap_or_default().contains("A202 South"), "{r}");
        let now = sheet_viewports(&s, "A201")?;
        assert_eq!(now.len(), held.len());
        for ((_, a), (_, b)) in held.iter().zip(&now) {
            assert_eq!((a.center, a.width, a.height, a.view_center, a.view_height), (b.center, b.width, b.height, b.view_center, b.view_height));
        }
        Ok(())
    }

    #[test]
    fn a_packed_sets_pdf_has_a_page_per_sheet() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, _, _) = drawn_verticals(&FOUR)?;
        let dir = crate::testdir::TempDir::new("sheetset-packed")?;
        let path = dir.join("set.pdf");
        let r = s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(set_sheets(s.doc()?), ["A001", "A101", "A201"], "{r}");
        assert_eq!(r["pdf"]["pages"], 3, "{r}");
        // The sheet of elevations has one name in the strip, the drawing list and the bookmarks.
        let strip = s.doc()?.layout("A201").ok_or("no layout")?.entities.iter().find_map(|e| {
            let a = crate::titleblock::frame_of(e)?.attribs.iter().find(|a| a.tag == "TITLE")?;
            Some(a.text.value.clone())
        });
        assert_eq!(strip.as_deref(), Some("Elevations"));
        let rows = body(&table(&s, "A001", "Drawing List")?);
        assert!(rows.iter().any(|r| r.starts_with(&["A201".to_owned(), "Elevations".to_owned()])), "{rows:?}");
        let marks = bookmarks(&std::fs::read(&path)?)?;
        assert!(marks.contains(&"A201 Elevations".to_owned()), "{marks:?}");
        assert_eq!(craft_pdf::open_slice(&std::fs::read(&path)?, None).map_err(|e| format!("{e:?}"))?.pages().len(), 3);
        Ok(())
    }

    /// The sheets `A001`'s Drawing List names, in its order.
    fn listed(s: &Session) -> T<Vec<String>> {
        Ok(body(&table(s, "A001", "Drawing List")?).into_iter().filter_map(|r| r.into_iter().next()).collect())
    }

    #[test]
    fn sheetorder_moves_a_sheet_in_one_undo_step_through_the_list_palette_and_pdf() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        let before = tabs(&s)?;
        let n = undo_len(&s)?;

        let r = s.execute("sheetorder", &json!({ "layout": "a301", "before": "A101" }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(r["message"], "A301 moved before A101 in plot order.");
        assert_eq!(r["order"], json!(tabs(&s)?));
        let names = set_sheets(s.doc()?);
        let at = |n: &str| names.iter().position(|x| x == n);
        assert_eq!(at("A301").map(|k| k + 1), at("A101"), "{names:?}");
        s.undo()?;
        assert_eq!(tabs(&s)?, before, "undo restores it");
        s.execute("sheetorder", &json!({ "layout": "A301", "before": "A101" }))?;

        let list = s.execute("layout", &json!({ "option": "list" }))?;
        let list: Vec<&str> = list.as_array().ok_or("no list")?.iter().filter_map(|l| l["name"].as_str()).collect();
        assert_eq!(list, tabs(&s)?, "layout list");
        let rows = crate::views::browser_rows(s.doc()?, &s.state()?.space);
        let row_names: Vec<&str> = rows.iter().filter(|r| r.tab == crate::views::SHEETS_TAB).map(|r| r.label.as_str()).collect();
        assert_eq!(row_names, names, "palette rows");

        // SHEETORDER leaves the Drawing List to the next SHEETSET, and that run keeps the order.
        assert_ne!(listed(&s)?, names, "the list waits");
        let dir = crate::testdir::TempDir::new("sheetorder")?;
        let path = dir.join("set.pdf");
        s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(set_sheets(s.doc()?), names, "a rerun keeps the order");
        assert_eq!(listed(&s)?, names, "the list follows it");
        let marks = bookmarks(&std::fs::read(&path)?)?;
        let marked: Vec<&str> = marks.iter().filter_map(|m| m.split(' ').next()).collect();
        assert_eq!(marked, names, "bookmarks");
        Ok(())
    }

    #[test]
    fn a_new_sheet_lands_after_the_last_lower_name_and_an_untouched_set_stays_in_name_order() -> R {
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let untouched = set_sheets(s.doc()?);
        let mut sorted = untouched.clone();
        sorted.sort();
        assert_eq!(untouched, sorted, "an untouched set stays in name order");

        s.execute("sheetorder", &json!({ "layout": "A301", "before": "A102" }))?;
        s.execute("layout", &json!({ "option": "new", "name": "Notes" }))?;
        let second =
            id(&s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": ground.0, "floorToFloorMm": 6000, "name": "Second" }))?)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(laid(&r).iter().any(|(l, _, ids)| l == "A103" && *ids == [second.0]), "{r}");
        let mut want: Vec<String> = untouched.iter().filter(|n| *n != "A301").cloned().collect();
        let at = want.iter().position(|n| n == "A102").ok_or("no A102")?;
        want.insert(at, "A301".to_owned());
        want.insert(at + 2, "A103".to_owned());
        assert_eq!(set_sheets(s.doc()?), want, "A103 goes right after A102, the set's last lower name");
        assert_eq!(tabs(&s)?.last().map(String::as_str), Some("Notes"), "other layouts follow");
        Ok(())
    }

    #[test]
    fn sheetorder_step_swaps_neighbours_and_is_a_no_op_at_the_ends() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        s.execute("layout", &json!({ "option": "new", "name": "Notes" }))?;
        s.execute("sheetorder", &json!({ "layout": "Notes", "before": "A102" }))?;
        let tab = |s: &Session, n: &str| s.doc().ok().and_then(|d| d.layout(n).map(|l| l.tab_order));
        let notes = tab(&s, "Notes");
        let names = set_sheets(s.doc()?);

        // A101 and A102 with Notes between them: the swap passes over it and leaves its number.
        let r = s.execute("sheetorder", &json!({ "layout": "A102", "step": -1 }))?;
        assert_eq!(r["message"], "A102 moved up in plot order.");
        assert_eq!(tab(&s, "Notes"), notes, "a non-sheet keeps its tab number");
        let moved = set_sheets(s.doc()?);
        let at = |n: &str| moved.iter().position(|x| x == n);
        assert_eq!(at("A102").map(|k| k + 1), at("A101"), "{moved:?}");

        let n = undo_len(&s)?;
        let first = lamb_sheets(s.doc()?).first().ok_or("no first")?.0.clone();
        let r = s.execute("sheetorder", &json!({ "layout": first, "step": -1 }))?;
        assert!(r["message"].as_str().ok_or("no message")?.contains("already first"), "{r}");
        let last = lamb_sheets(s.doc()?).pop().ok_or("no last")?.0;
        let r = s.execute("sheetorder", &json!({ "layout": last, "step": 1 }))?;
        assert!(r["message"].as_str().ok_or("no message")?.contains("already last"), "{r}");
        assert_eq!(undo_len(&s)?, n, "no undo step at the ends");
        assert_eq!(set_sheets(s.doc()?), moved);

        s.execute("sheetorder", &json!({ "layout": "A102", "step": 1 }))?;
        assert_eq!(set_sheets(s.doc()?), names, "a step back restores it");
        Ok(())
    }

    #[test]
    fn sheetorder_refuses_what_it_cannot_do_and_changes_nothing() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        s.execute("layout", &json!({ "option": "new", "name": "Notes" }))?;
        let n = undo_len(&s)?;
        let order = tabs(&s)?;
        for p in [
            json!({ "layout": "A101" }),
            json!({ "layout": "A101", "step": 1, "before": "A102" }),
            json!({ "layout": "A101", "before": "A102", "after": "A102" }),
        ] {
            let e = s.execute("sheetorder", &p).err().ok_or("accepted")?.to_string();
            assert!(e.contains("`step`") && e.contains("`before`") && e.contains("`after`"), "{e}");
        }
        for (p, word) in [
            (json!({ "layout": "Z999", "step": 1 }), "Z999"),
            (json!({ "layout": "A101", "before": "Z999" }), "Z999"),
            (json!({ "layout": "A101", "after": "Z999" }), "Z999"),
            (json!({ "layout": "A101", "step": 2 }), "-1 or 1"),
            (json!({ "layout": "Notes", "step": 1 }), "not a sheet"),
            (json!({ "before": "A101" }), "`layout`"),
        ] {
            let e = s.execute("sheetorder", &p).err().ok_or("accepted")?.to_string();
            assert!(e.contains(word), "{e}");
        }
        s.execute("sheetorder", &json!({ "layout": "A101", "before": "A101" }))?;
        assert_eq!(undo_len(&s)?, n, "no undo step");
        assert_eq!(tabs(&s)?, order);
        Ok(())
    }

    #[test]
    fn sheetorder_prompts_for_the_sheet_then_its_place_or_last() -> R {
        let (mut s, _) = set()?;
        s.execute("sheetset", &json!({}))?;
        let n = undo_len(&s)?;
        s.start("sord")?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Sheet to move"));
        s.input(Input::Text("nope".into()))?;
        assert!(s.log.iter().any(|l| l.contains("Unknown layout") && l.contains("nope")), "{:?}", s.log);
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Sheet to move"), "it asks again");
        s.input(Input::Text("a101".into()))?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Move before which sheet (or Last)"));
        s.input(Input::Text("last".into()))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(set_sheets(s.doc()?).last().map(String::as_str), Some("A101"));

        s.start("sheetorder")?;
        s.input(Input::Text("A101".into()))?;
        s.input(Input::Text("A102".into()))?;
        let names = set_sheets(s.doc()?);
        let at = |n: &str| names.iter().position(|x| x == n);
        assert_eq!(at("A101").map(|k| k + 1), at("A102"), "{names:?}");

        let n = undo_len(&s)?;
        s.start("sheetorder")?;
        s.input(Input::Enter)?;
        assert_eq!(undo_len(&s)?, n, "Enter ends it");
        assert!(s.current_prompt().is_none(), "ended");
        Ok(())
    }

    /// The enlarged viewport on layout `name`, with its `EntityData`.
    fn enlarged_vp(s: &Session, name: &str) -> T<(cadcraft_doc::Viewport, crate::schema::EntityData)> {
        let l = s.doc()?.layout(name).ok_or_else(|| format!("no layout {name}"))?;
        for e in l.entities.iter() {
            if let EntityKind::Viewport(vp) = &e.kind
                && read_entity_data(&e.common)?.enlarged
            {
                return Ok((vp.clone(), read_entity_data(&e.common)?));
            }
        }
        Err("no enlarged viewport".into())
    }

    /// [`set`] with Ground grown to a 10 m square of walls.
    fn ten_metres() -> T<(Session, [Id; 4])> {
        let (mut s, ids) = set()?;
        s.execute("editview", &json!({ "viewId": ids[0].0 }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [10000, 0], [10000, 10000], [0, 10000]], "closed": true }))?;
        s.execute("editview", &json!({}))?;
        Ok((s, ids))
    }

    #[test]
    fn enlargedsheet_shows_the_window_at_its_scale_next_after_the_views_sheet() -> R {
        let (mut s, [ground, ..]) = ten_metres()?;
        s.execute("sheetset", &json!({}))?;
        let n = undo_len(&s)?;
        let before = s.doc()?.layouts.len();
        let r = s.execute(
            "enlargedsheet",
            &json!({ "viewId": ground.0, "from": {"x": 8000, "y": 10000}, "to": {"x": 10000, "y": 8000}, "show": "view" }),
        )?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!((r["layout"].as_str(), r["scale"].as_f64(), r["show"].as_str()), (Some("A103"), Some(5.0), Some("view")), "{r}");
        let check = |d: &Drawing| -> R {
            let l = d.layout("A103").ok_or("no A103")?;
            let (vp, data) = l
                .entities
                .iter()
                .find_map(|e| match &e.kind {
                    EntityKind::Viewport(vp) => read_entity_data(&e.common).ok().filter(|x| x.enlarged).map(|x| (vp.clone(), x)),
                    _ => None,
                })
                .ok_or("no enlarged viewport")?;
            assert_eq!((data.view_id, data.assembly_of), (Some(ground), None));
            assert_eq!((vp.view_center.x, vp.view_center.y, vp.view_height), (9000.0, 9000.0, 2000.0));
            assert_eq!((vp.width, vp.height, viewport_scale(&vp)), (400.0, 400.0, 5.0));
            assert!(!vp.frozen_layers.contains(&view_block_name(ground)), "{:?}", vp.frozen_layers);
            assert!(vp.frozen_layers.contains(&assembly_block_name(ground)), "{:?}", vp.frozen_layers);
            Ok(())
        };
        check(s.doc()?)?;
        let t = tabs(&s)?;
        let at = |n: &str| t.iter().position(|x| x == n);
        assert_eq!(at("A101").map(|k| k + 1), at("A103"), "next after the plan's sheet: {t:?}");
        let doc = read_document(s.doc()?)?;
        assert_eq!(sheet_title(s.doc()?, &doc, "A103"), "Ground Floor, enlarged");
        assert_eq!(view_sheet_ref(s.doc()?, ground), Some((1, "A101".to_owned())));

        // It survives a DXF round trip, as data.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        check(&back)?;

        s.undo()?;
        assert!(s.doc()?.layout("A103").is_none());
        assert_eq!(s.doc()?.layouts.len(), before);
        Ok(())
    }

    #[test]
    fn sheetset_leaves_an_enlarged_window_alone_and_its_view_keeps_its_own_references() -> R {
        let (mut s, [ground, _, _, sec]) = ten_metres()?;
        // Before the section has a sheet: an enlargement alone is no reference, and takes A301.
        let area = json!({ "viewId": sec.0, "from": {"x": 0, "y": 0}, "to": {"x": 1000, "y": 1000} });
        assert_eq!(s.execute("enlargedsheet", &area)?["layout"], "A301");
        assert_eq!(view_sheet_ref(s.doc()?, sec), None);
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(view_sheet_ref(s.doc()?, sec), Some((1, "A302".to_owned())), "SHEETSET still gives it a sheet: {r}");
        let plan_marks = s.doc()?.block(&annotation_block_name(ground)).map(|b| format!("{:?}", b.entities)).unwrap_or_default();
        assert!(plan_marks.contains("1/A302") && !plan_marks.contains("A301"), "the section mark names its own sheet: {plan_marks}");

        // A window deep inside its content: nothing to refit.
        let made =
            s.execute("enlargedsheet", &json!({ "viewId": ground.0, "from": {"x": 0, "y": 0}, "to": {"x": 2000, "y": 2000}, "show": "view" }))?;
        let (vp, _) = enlarged_vp(&s, "A103")?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(r["refit"], json!([]), "{r}");
        let (after, _) = enlarged_vp(&s, "A103")?;
        assert_eq!((after.view_center.x, after.view_height), (vp.view_center.x, vp.view_height));

        // VPVIEW fits the whole view again, so it is no longer an enlargement.
        s.execute("vpview", &json!({ "handle": made["viewport"], "viewId": ground.0 }))?;
        assert!(enlarged_vp(&s, "A103").is_err());
        Ok(())
    }

    #[test]
    fn a_view_shown_only_enlarged_in_its_assembly_still_gets_its_framing_sheet() -> R {
        let (mut s, [ground, ..]) = ten_metres()?;
        let r = s.execute("enlargedsheet", &json!({ "viewId": ground.0, "from": {"x": 0, "y": 0}, "to": {"x": 2000, "y": 2000} }))?;
        assert_eq!((r["layout"].as_str(), r["show"].as_str()), (Some("A101"), Some("assembly")), "the block by default: {r}");
        let (vp, data) = enlarged_vp(&s, "A101")?;
        assert_eq!((data.view_id, data.assembly_of), (None, Some(ground)));
        assert!(
            vp.frozen_layers.contains(&view_block_name(ground)) && !vp.frozen_layers.contains(&assembly_block_name(ground)),
            "{:?}",
            vp.frozen_layers
        );
        let doc = read_document(s.doc()?)?;
        assert_eq!(sheet_title(s.doc()?, &doc, "A101"), "Ground Floor, enlarged");
        let t = laid(&s.execute("sheetset", &json!({}))?);
        assert!(t.iter().any(|(l, g, v)| l == "A401" && g == "framing" && *v == [ground.0]), "{t:?}");
        assert!(t.iter().any(|(_, g, v)| g == "plan" && *v == [ground.0]), "{t:?}");

        // A second assembly enlargement follows the framing sheet; a third, the second.
        let window = json!({ "viewId": ground.0, "from": {"x": 0, "y": 0}, "to": {"x": 1000, "y": 1000} });
        let second = s.execute("enlargedsheet", &window)?["layout"].as_str().ok_or("no layout")?.to_owned();
        let third = s.execute("enlargedsheet", &window)?["layout"].as_str().ok_or("no layout")?.to_owned();
        let names = tabs(&s)?;
        let at = |n: &str| names.iter().position(|x| x == n).ok_or("missing");
        assert_eq!((at(&second)?, at(&third)?), (at("A401")? + 1, at("A401")? + 2), "{names:?}");
        Ok(())
    }

    #[test]
    fn enlargedsheet_refuses_what_it_cannot_show() -> R {
        let (mut s, [ground, first, ..]) = ten_metres()?;
        let doc = read_document(s.doc()?)?;
        let view = |name: &str| doc.views.iter().find(|v| v.name() == name).map(|v| v.id().0).ok_or("no view");
        let (detail, loose) = (view("D1")?, view("Loose")?);
        let corners = |v: u64, w: f64| json!({ "viewId": v, "from": {"x": 0.0, "y": 0.0}, "to": {"x": w, "y": w} });
        let n = undo_len(&s)?;
        let refused = |s: &mut Session, p: Value, want: &str| -> R {
            let e = s.execute("enlargedsheet", &p).err().ok_or("accepted")?;
            assert!(e.to_string().contains(want), "{e}");
            Ok(())
        };
        refused(&mut s, corners(detail, 500.0), "is a detail")?;
        refused(&mut s, corners(loose, 500.0), "is not placed")?;
        refused(&mut s, corners(ground.0, 0.0), "no size")?;
        let mut flat = corners(ground.0, 500.0);
        flat["to"]["y"] = json!(0.0);
        refused(&mut s, flat, "no size")?;
        let mut none = corners(first.0, 500.0);
        none["show"] = json!("assembly");
        refused(&mut s, none, "no assembly block")?;
        let mut big = corners(ground.0, 10000.0);
        big["scale"] = json!(5.0);
        refused(&mut s, big.clone(), "at 1:5; 1:20 does")?;
        big["scale"] = json!(-2.0);
        refused(&mut s, big, "positive")?;
        assert_eq!(undo_len(&s)?, n, "nothing changed");
        Ok(())
    }

    #[test]
    fn enlargedsheet_prompts_for_the_corners_then_the_scale_with_the_rectangle_previewed() -> R {
        let (mut s, [ground, first, ..]) = ten_metres()?;
        s.start("enlargedsheet")?;
        assert!(s.current_prompt().is_none());
        assert!(s.log.iter().any(|l| l.contains("Open a plan, section or elevation first")), "{:?}", s.log);

        let msg = |s: &Session| s.current_prompt().map(|p| p.message);
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let n = undo_len(&s)?;
        s.start("esheet")?;
        assert_eq!(msg(&s).as_deref(), Some("First corner of the area to enlarge"));
        s.input(Input::Point(Vec2::new(8000.0, 8000.0)))?;
        assert_eq!(msg(&s).as_deref(), Some("Opposite corner"));
        let pv = s.running.as_ref().ok_or("not running")?.machine.preview(&s, Vec2::new(10000.0, 10000.0));
        let [EntityKind::LwPolyline(rect)] = pv.as_slice() else { return Err(format!("{pv:?}").into()) };
        assert!(rect.closed);
        assert_eq!((rect.vertices[0].p, rect.vertices[2].p), (Vec2::new(8000.0, 8000.0), Vec2::new(10000.0, 10000.0)));
        s.input(Input::Point(Vec2::new(8000.0, 8000.0)))?;
        assert_eq!(msg(&s).as_deref(), Some("Opposite corner"), "a window with no size asks again");
        s.input(Input::Point(Vec2::new(10000.0, 10000.0)))?;
        let p = s.current_prompt().ok_or("no prompt")?;
        assert_eq!((p.message.as_str(), p.default.as_deref()), ("Scale 1:n", Some("5")));
        assert_eq!(p.keywords, ["View", "Assembly"], "Ground has a block");
        s.input(Input::Keyword("View".into()))?;
        s.input(Input::Text("x".into()))?;
        assert!(s.current_prompt().is_some(), "a bad scale asks again");
        s.input(Input::Enter)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let (vp, data) = enlarged_vp(&s, "A101")?;
        assert_eq!(data.view_id, Some(ground));
        assert_eq!((vp.view_center.x, vp.view_height, viewport_scale(&vp)), (9000.0, 2000.0, 5.0));

        // No block, no keywords; a given scale that does not fit asks again, then 1:50 is taken.
        s.execute("editview", &json!({ "viewId": first.0 }))?;
        s.start("esheet")?;
        s.input(Input::Point(Vec2::new(0.0, 0.0)))?;
        s.input(Input::Point(Vec2::new(10000.0, 10000.0)))?;
        let p = s.current_prompt().ok_or("no prompt")?;
        assert_eq!((p.keywords.len(), p.default.as_deref()), (0, Some("20")));
        s.input(Input::Text("1:5".into()))?;
        assert!(s.current_prompt().is_some(), "{:?}", s.log);
        s.input(Input::Text("1:50".into()))?;
        assert!(s.current_prompt().is_none());
        assert_eq!(viewport_scale(&enlarged_vp(&s, "A102")?.0), 50.0);

        // A detail being edited is refused at once.
        let detail = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "D1").map(|v| v.id()).ok_or("no D1")?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.log.clear();
        s.start("esheet")?;
        assert!(s.current_prompt().is_none());
        assert!(s.log.iter().any(|l| l.contains("Open a plan, section or elevation first")), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn every_numbered_sheet_is_in_the_set() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, [ground, ..]) = set()?;
        s.execute("sheetset", &json!({}))?;
        let made = set_sheets(s.doc()?);
        s.execute("layout.rename", &json!({ "from": "A101", "to": "A1.1" }))?;
        s.execute("newsheet", &json!({ "name": "S101", "viewIds": [ground.0] }))?;
        for name in ["C-100", "A1", "A4"] {
            s.execute("layout", &json!({ "option": "new", "name": name }))?;
        }
        s.doc_mut()?.add(
            &Space::Paper("C-100".into()),
            cadcraft_doc::Common::default(),
            EntityKind::Line(cadcraft_doc::Line { a: Vec3::new(50.0, 50.0, 0.0), b: Vec3::new(200.0, 50.0, 0.0) }),
        )?;
        s.execute("issue", &json!({ "description": "For comment", "date": "d1" }))?;
        s.execute("issue", &json!({ "description": "Rev A", "date": "d2", "sheets": ["S101"] }))?;
        s.execute("sheettitle", &json!({ "layout": "S101", "title": "Foundation Plan" }))?;
        s.execute("sheettitle", &json!({ "layout": "A001", "title": "Cover" }))?;

        let dir = crate::testdir::TempDir::new("numbered")?;
        let path = dir.join("set.pdf");
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(!laid(&r).iter().any(|(_, group, _)| group == "plan"), "no second sheet for the renamed plan: {r}");
        let names = set_sheets(s.doc()?);
        let mut want: Vec<String> = made.iter().map(|n| if n == "A101" { "A1.1".to_owned() } else { n.clone() }).collect();
        want.extend(["S101".to_owned(), "C-100".to_owned()]);
        assert_eq!(names, want, "in tab order, the ones made by hand where they were");
        assert_eq!(listed(&s)?, names, "the list");
        let rows = body(&table(&s, "A001", "Drawing List")?);
        for want in [
            row_rev("A001", "Cover", "1"),
            row_rev("A1.1", "Ground Floor", "1"),
            row_rev("S101", "Foundation Plan", "2"),
            row_rev("C-100", "C-100", "1"),
        ] {
            assert!(rows.contains(&want), "{want:?} in {rows:?}");
        }
        assert_eq!(r["pdf"]["pages"], names.len(), "{r}");
        let marks = bookmarks(&std::fs::read(&path)?)?;
        let marked: Vec<&str> = marks.iter().filter_map(|m| m.split(' ').next()).collect();
        assert_eq!(marked, names, "bookmarks");
        assert!(marks.contains(&"S101 Foundation Plan".to_owned()) && marks.contains(&"A001 Cover".to_owned()), "{marks:?}");
        let palette = crate::views::browser_rows(s.doc()?, &s.state()?.space);
        assert!(palette.iter().any(|r| r.label == "S101" && r.fields == ["Foundation Plan"]), "the palette");

        // The plain sheet plots in black; layouts with other names are left alone.
        let table_of = |name: &str| s.doc().ok().and_then(|d| d.layout(name).map(|l| l.page.plot_style_table.clone()));
        assert_eq!(table_of("C-100").as_deref(), Some(MONOCHROME_CTB));
        for name in ["Layout1", "A1", "A4"] {
            assert_eq!(table_of(name).as_deref(), Some(""), "{name}");
        }

        // A sheet the set now covers and that shows nothing is SETCHECK's to say.
        s.execute("layout", &json!({ "option": "new", "name": "S102" }))?;
        s.execute("erase", &json!({ "handles": viewports_of(&s, "S102")? }))?;
        let found = crate::setcheck::findings(s.doc()?)?;
        assert!(found.iter().any(|f| f.kind == "emptySheet" && f.sheet.as_deref() == Some("S102")), "{found:?}");
        assert!(!found.iter().any(|f| f.sheet.as_deref().is_some_and(|n| ["Layout1", "A1", "A4"].contains(&n))), "{found:?}");
        Ok(())
    }

    /// The handles of layout `name`'s viewports, its paper's own (id 1) not among them.
    fn viewports_of(s: &Session, name: &str) -> T<Vec<String>> {
        let l = s.doc()?.layout(name).ok_or("no layout")?;
        Ok(l.entities.iter().filter(|e| matches!(&e.kind, EntityKind::Viewport(v) if v.id != 1)).map(|e| e.handle.hex()).collect())
    }

    /// The entities of every block and the LAMB document's levels and links, as text by block name.
    fn contents(s: &Session) -> T<Vec<(String, String)>> {
        let d = s.doc()?;
        let doc = read_document(d)?;
        let mut out: Vec<(String, String)> =
            d.blocks.iter().map(|(n, b)| (n.clone(), format!("{:?}", b.entities.iter().collect::<Vec<_>>()))).collect();
        out.push(("levels and links".into(), format!("{:?} {:?}", doc.levels, doc.links)));
        out.sort();
        Ok(out)
    }

    #[test]
    fn a_site_plan_with_a_lot_drawn_goes_on_a100_showing_the_lot_and_the_house() -> R {
        let (mut s, _) = set()?;
        let before = contents(&s)?;
        let n = undo_len(&s)?;
        let site = id(&s.execute("newplan", &json!({ "name": "Site Plan", "site": true }))?)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let after = contents(&s)?;
        assert!(before.iter().all(|b| after.contains(b)), "every other view, the levels and the links are as they were");
        let r = s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout("A100").is_none(), "nothing drawn on it: {r}");
        assert!(r["message"].as_str().is_some_and(|m| !m.contains("not placed")), "{r}");
        let checks = s.execute("setcheck", &json!({}))?;

        // A 30 × 40 m lot with the house's south-west corner 6 m east of its west side; the house is
        // 5 m deep and the lot starts 2 m up it, so the outline reaches past what is drawn.
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        s.execute("layer.new", &json!({ "name": "LOT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[-6000, 2000], [24000, 2000], [24000, 42000], [-6000, 42000]], "closed": true }))?;
        s.execute("editview", &json!({}))?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(laid(&r).contains(&("A100".to_owned(), "site".to_owned(), vec![site.0])), "{r}");
        assert_eq!(tabs(&s)?[..3], ["A001", "A100", "A101"]);
        let (vp, _) = only_viewport(&s, "A100")?;
        assert_eq!(viewport_scale(&vp), 100.0);
        assert!(inside_window(&s, site, &vp)?, "the whole lot");
        assert_eq!((vp.view_center.x, vp.view_center.y), (9000.0, 21000.0), "centred on the lot and the house");
        let rows = body(&table(&s, "A001", LIST_TITLE)?);
        let at = rows.iter().position(|r| r[0] == "A100").ok_or("not listed")?;
        assert_eq!((rows[at][1].as_str(), rows[at + 1][0].as_str()), ("Site Plan", "A101"));
        assert!(!sheet_titles(&s, "A100")?.is_empty(), "a drawing title");

        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "a second run changes nothing");
        let m = r["message"].as_str().ok_or("no message")?;
        assert!(m.starts_with("Sheet set: nothing new to lay out") && !m.contains("not placed"), "{m}");
        assert_eq!(s.execute("setcheck", &json!({}))?["findings"], checks["findings"], "nothing to check on A100");

        // A lot drawn wider is refit, and a second site plan takes the next free number.
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        s.execute("line", &json!({ "points": [[24000, 2000], [90000, 2000]] }))?;
        let other = id(&s.execute("newplan", &json!({ "name": "Site Plan 2", "site": true }))?)?;
        s.execute("editview", &json!({ "viewId": other.0 }))?;
        s.execute("line", &json!({ "points": [[0, -2000], [9000, -2000]] }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(refit_layouts(&r), [("A100".to_owned(), 200.0)], "{r}");
        assert!(inside_window(&s, site, &only_viewport(&s, "A100")?.0)?);
        assert_eq!(view_sheet_ref(s.doc()?, other), Some((1, "A103".to_owned())));
        s.execute("enlargedsheet", &json!({ "viewId": site.0, "from": {"x": 0, "y": 0}, "to": {"x": 5000, "y": 4000} }))?;
        Ok(())
    }

    #[test]
    fn setback_dimensions_take_no_more_of_a100_than_the_lot() -> R {
        let (mut s, _) = set()?;
        let site = id(&s.execute("newplan", &json!({ "name": "Site Plan", "site": true }))?)?;
        s.execute("editview", &json!({ "viewId": site.0 }))?;
        s.execute("layer.new", &json!({ "name": "LOT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[-6000, -4000], [24000, -4000], [24000, 36000], [-6000, 36000]], "closed": true }))?;
        s.execute("editview", &json!({}))?;
        s.execute("sheetset", &json!({}))?;
        let (before, _) = only_viewport(&s, "A100")?;
        let shown = |s: &Session| -> T<cadcraft_geom::Bounds2> {
            let d = s.doc()?;
            let l = d.layout("A100").ok_or("no layout")?;
            let vp = l.entities.iter().find(|e| matches!(&e.kind, EntityKind::Viewport(vp) if vp.id > 1)).ok_or("no viewport")?;
            Ok(crate::sheets::shown_bounds(d, &read_document(d)?, vp).ok_or("nothing shown")?)
        };
        let lot = shown(&s)?;
        assert_eq!((lot.min.x, lot.min.y, lot.max.x, lot.max.y), (-6000.0, -4000.0, 24000.0, 36000.0));
        assert_eq!(s.execute("autodim", &json!({ "view": site.0 }))?["dimensions"], 4);
        assert_eq!(shown(&s)?, lot);
        let r = s.execute("sheetset", &json!({}))?;
        assert!(refit_layouts(&r).is_empty(), "{r}");
        let (after, _) = only_viewport(&s, "A100")?;
        assert_eq!((after.view_center, after.view_height), (before.view_center, before.view_height));
        Ok(())
    }
}
