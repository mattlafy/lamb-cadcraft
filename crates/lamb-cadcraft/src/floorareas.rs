//! FLOORAREAS (LAMB T803): the building's floor area by level, as a permit cover sheet asks for.
//!
//! `floorareas {layout?, at?}` (`farea`): the `Floor Areas` table (`Level | Gross (m²) | Inside walls
//! (m²)`) on layout `layout` (default `A605`, its sheet in the set ([`crate::sheetset`]), created
//! without viewports when absent) at paper point `at`, placed and replaced as [`crate::schedule`]'s
//! opening schedule is. A row per level with a placed plan whose walls close, by floor elevation then
//! order, then a `Total` row summing the unrounded areas. Several plans on one level: the first in
//! document order whose walls close is measured, and the message names the others.
//!
//! Gross is the area inside the outside walls' outer faces, openings bridged; a detached building on
//! the level adds its own. A courtyard counts until OUTSIDEPOINT marks it outside; then the area
//! inside its walls' faces comes off, and a building standing alone in it adds its own. Inside walls is the area inside the
//! inner faces of every closed space, named as a room or not, a space around a loose room losing
//! the floor that room stands on ([`floor_areas_mm2`]). Walls that stand open enclose nothing and
//! are not subtracted.
//!
//! One undo step; no closed walls at all is refused, nothing changed. Returns `{layout, handle, rows:
//! [{level, plan, gross_m2, inside_m2}], notMeasured: [plan name], message}`.

use cadcraft_doc::{Drawing, Table};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::derivation::wall_spaces::floor_areas_mm2;
use lamb_core::geometry::Point2;
use lamb_core::model::{AnyView, Id, Placement};
use serde_json::{Value, json};

use crate::bom::{self, Refreshed};
use crate::commands::{name_input, other};
use crate::detailtags::graph_and_sides;
use crate::project::DrawingProject;
use crate::schedule::write_schedule;
use crate::schema::read_document;

pub const FLOOR_AREAS_TITLE: &str = "Floor Areas";
pub(crate) const DEFAULT_LAYOUT: &str = "A605";
const HEADER: [&str; 3] = ["Level", "Gross (m²)", "Inside walls (m²)"];
const COL_WIDTHS: [f64; 3] = [50.0, 30.0, 40.0];

/// One level's floor areas.
#[derive(Clone, Debug, PartialEq)]
pub struct FloorArea {
    pub level_id: Id,
    pub level: String,
    /// The plan measured.
    pub plan: String,
    /// The level's other plans, in document order.
    pub others: Vec<String>,
    pub gross_m2: f64,
    pub inside_m2: f64,
}

/// Every level with closed walls, by floor elevation. An unreadable drawing has none.
pub fn floor_areas(d: &Drawing) -> Vec<FloorArea> {
    let (Ok(doc), Ok(p)) = (read_document(d), DrawingProject::new(d)) else { return Vec::new() };
    let mut levels: Vec<_> = doc.levels.iter().collect();
    levels.sort_by(|a, b| a.floor_elevation.value.total_cmp(&b.floor_elevation.value).then(a.order.total_cmp(&b.order)));
    levels
        .into_iter()
        .filter_map(|level| {
            let plans: Vec<_> = doc
                .views
                .iter()
                .filter_map(|v| match v {
                    AnyView::Plan(pv) if matches!(&pv.placement, Some(Placement::Plan { level_id, .. }) if *level_id == level.id) => Some(pv),
                    _ => None,
                })
                .collect();
            let (measured, (gross, inside)) = plans.iter().find_map(|pv| Some((pv, floor_areas_mm2(&graph_and_sides(&p, pv.id).1)?)))?;
            Some(FloorArea {
                level_id: level.id,
                level: level.name.clone(),
                plan: measured.name.clone(),
                others: plans.iter().filter(|pv| pv.id != measured.id).map(|pv| pv.name.clone()).collect(),
                gross_m2: gross / 1e6,
                inside_m2: inside / 1e6,
            })
        })
        .collect()
}

/// The Floor Areas table with its top-left corner at `at` (paper mm): a row per level, then the total.
pub fn floor_area_table(rows: &[FloorArea], at: Point2) -> Table {
    let line = |name: &str, gross: f64, inside: f64| vec![name.to_owned(), format!("{gross:.1}"), format!("{inside:.1}")];
    let mut cells: Vec<Vec<String>> = rows.iter().map(|r| line(&r.level, r.gross_m2, r.inside_m2)).collect();
    cells.push(line("Total", rows.iter().map(|r| r.gross_m2).sum(), rows.iter().map(|r| r.inside_m2).sum()));
    bom::schedule_table(FLOOR_AREAS_TITLE, &HEADER, &COL_WIDTHS, &cells, at)
}

/// Refreshes the Floor Areas table on its set sheet from [`floor_areas`]; no rows touches nothing.
pub(crate) fn refresh_floor_areas(d: &mut Drawing) -> Result<Option<Refreshed>> {
    let rows = floor_areas(d);
    if rows.is_empty() {
        return Ok(None);
    }
    bom::refresh_table(d, DEFAULT_LAYOUT, FLOOR_AREAS_TITLE, None, &|at| floor_area_table(&rows, at))
}

/// FLOORAREAS `{layout?, at?}`. See the module doc.
pub(crate) fn floorareas(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = floor_areas(s.doc()?);
    if rows.is_empty() {
        return Err(other("No floor areas: no placed plan has walls that close"));
    }
    let (layout, handle) = write_schedule(s, "floorareas", p, DEFAULT_LAYOUT, FLOOR_AREAS_TITLE, &|at| floor_area_table(&rows, at), None)?;
    let gross: f64 = rows.iter().map(|r| r.gross_m2).sum();
    let mut message =
        format!("{FLOOR_AREAS_TITLE} on \"{layout}\": {} level{}, {gross:.1} m² gross.", rows.len(), if rows.len() == 1 { "" } else { "s" });
    for r in rows.iter().filter(|r| !r.others.is_empty()) {
        message.push_str(&format!(" {} is measured from {}, not {}.", r.level, r.plan, r.others.join(", ")));
    }
    let not_measured: Vec<&String> = rows.iter().flat_map(|r| &r.others).collect();
    let out: Vec<Value> =
        rows.iter().map(|r| json!({ "level": r.level, "plan": r.plan, "gross_m2": r.gross_m2, "inside_m2": r.inside_m2 })).collect();
    Ok(json!({ "layout": layout, "handle": format!("{:X}", handle.0), "rows": out, "notMeasured": not_measured, "message": message }))
}

/// FLOORAREAS: `Enter layout for the floor areas <A605>:`.
struct FloorAreas;

impl Interactive for FloorAreas {
    fn name(&self) -> &'static str {
        "floorareas"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Enter layout for the floor areas", Accept::TEXT).default(DEFAULT_LAYOUT.to_owned())
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(layout) = name_input(i, DEFAULT_LAYOUT) else { return Ok(Step::Continue) };
        match floorareas(s, &json!({ "layout": layout })) {
            Ok(r) => s.echo(r["message"].as_str().unwrap_or_default().to_owned()),
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn floorareas_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(FloorAreas))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::cmd::file::{IoHooks, set_io};

    use crate::schedule::tests::{layer, project};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn rect(s: &mut Session, x0: f64, y0: f64, x1: f64, y1: f64) -> R {
        s.execute("pline", &json!({ "vertices": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "closed": true }))?;
        Ok(())
    }

    /// A house `w` × 8000 to its outside faces on the edited plan: 200 walls, and a partition whose
    /// faces are x 4000 and 4200.
    fn house(s: &mut Session, w: f64) -> R {
        layer(s, "WALL-EXT")?;
        rect(s, 0.0, 0.0, w, 8000.0)?;
        rect(s, 200.0, 200.0, 4000.0, 7800.0)?;
        rect(s, 4200.0, 200.0, w - 200.0, 7800.0)
    }

    fn erase_all(s: &mut Session, plan: Id) -> R {
        let d = s.doc()?;
        let b = d.block(&crate::schema::view_block_name(plan)).ok_or("no view block")?;
        let handles: Vec<String> = b.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("erase", &json!({ "handles": handles }))?;
        Ok(())
    }

    fn new_plan(s: &mut Session, from: Id, name: &str) -> T<Id> {
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": from.0, "floorToFloorMm": 3000, "name": name }))?;
        let plan = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(plan)
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    /// Every cell below the title row of the table titled `title` on `layout`.
    fn cells(s: &Session, layout: &str, title: &str) -> T<Vec<Vec<String>>> {
        let t = bom::titled_table(s.doc()?, layout, title).ok_or("no table")?;
        Ok(t.cells.iter().skip(1).map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())
    }

    #[test]
    fn a_ten_by_eight_house_is_80_gross_and_the_walls_less_inside_by_level_with_a_total() -> R {
        let (mut s, ground) = project()?;
        house(&mut s, 10000.0)?;
        new_plan(&mut s, ground, "First")?;
        house(&mut s, 6000.0)?;
        let n = undo_len(&s)?;
        let r = s.execute("floorareas", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        // Ground 3.8 × 7.6 and 5.6 × 7.6 inside: 80 less the walls' 8.56. First 3.8 and 1.6 wide.
        assert_eq!(
            cells(&s, "A605", FLOOR_AREAS_TITLE)?,
            [
                vec!["Level", "Gross (m²)", "Inside walls (m²)"],
                vec!["Level 1", "80.0", "71.4"],
                vec!["First", "48.0", "41.0"],
                vec!["Total", "128.0", "112.5"],
            ]
        );
        assert!((r["rows"][0]["inside_m2"].as_f64().ok_or("no area")? - 71.44).abs() < 1e-6, "{r}");
        assert_eq!(r["message"], "Floor Areas on \"A605\": 2 levels, 128.0 m² gross.");
        s.execute("floorareas", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "an unchanged rerun changes nothing");
        s.execute("floorareas", &json!({ "layout": "Cover", "at": {"x": 50, "y": 100} }))?;
        let t = bom::titled_table(s.doc()?, "Cover", FLOOR_AREAS_TITLE).ok_or("no table")?;
        assert_eq!((t.insert.x, t.insert.y), (50.0, 100.0));
        Ok(())
    }

    #[test]
    fn a_courtyard_marked_by_outsidepoint_comes_off_gross_in_one_undo_step() -> R {
        let (mut s, _plan) = project()?;
        layer(&mut s, "WALL-EXT")?;
        // 12 m square round a loose 4 m square of walls, 3.6 m inside its faces.
        rect(&mut s, 0.0, 0.0, 12000.0, 12000.0)?;
        rect(&mut s, 200.0, 200.0, 11800.0, 11800.0)?;
        rect(&mut s, 4000.0, 4000.0, 8000.0, 8000.0)?;
        rect(&mut s, 4200.0, 4200.0, 7800.0, 7800.0)?;
        s.execute("floorareas", &json!({}))?;
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1], ["Level 1", "144.0", "131.5"]);
        let n = undo_len(&s)?;
        s.execute("outsidepoint", &json!({ "point": {"x": 6000, "y": 6000} }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        s.execute("floorareas", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 2, "one undo step");
        // 144 less 12.96; inside, the walls' 5.5 and the courtyard come off.
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1], ["Level 1", "131.0", "118.6"]);
        s.undo()?;
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1][1], "144.0");
        Ok(())
    }

    #[test]
    fn sheetset_makes_a605_lists_it_plots_it_and_follows_a_moved_wall() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let (mut s, plan) = project()?;
        house(&mut s, 10000.0)?;
        let dir = crate::testdir::TempDir::new("floorareas")?;
        let path = dir.join("set.pdf");
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A605 Floor Areas") && !m.contains("runs off")), "{r}");
        assert!(cells(&s, "A001", "Drawing List")?.iter().any(|r| r[..2] == ["A605", FLOOR_AREAS_TITLE]));
        let marks = crate::sheetset::tests::bookmarks(&std::fs::read(&path)?)?;
        assert!(marks.contains(&"A605 Floor Areas".to_owned()), "{marks:?}");

        // The east wall moves 2 m out.
        erase_all(&mut s, plan)?;
        house(&mut s, 12000.0)?;
        let n = undo_len(&s)?;
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A605 Floor Areas updated")), "{r}");
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1], ["Level 1", "96.0", "86.6"]);
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1, "a second run changes nothing");
        s.undo()?;
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1][1], "80.0");
        Ok(())
    }

    #[test]
    fn a_table_moved_to_the_sheets_edge_is_reported_to_run_off() -> R {
        let (mut s, _plan) = project()?;
        house(&mut s, 10000.0)?;
        s.execute("floorareas", &json!({ "at": {"x": 50, "y": 20} }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A605 Floor Areas runs off the sheet")), "{r}");
        Ok(())
    }

    #[test]
    fn open_walls_have_no_row_and_none_at_all_is_refused() -> R {
        let (mut s, ground) = project()?;
        layer(&mut s, "WALL-EXT")?;
        for y in [0.0, 200.0] {
            s.execute("line", &json!({ "points": [[0, y], [5000, y]] }))?;
        }
        let n = undo_len(&s)?;
        assert!(s.execute("floorareas", &json!({})).is_err());
        s.start("farea")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("A605"));
        s.input(Input::Text("Areas".into()))?;
        assert_eq!(undo_len(&s)?, n, "refused, nothing changed");
        s.execute("sheetset", &json!({}))?;
        assert!(s.doc()?.layout("A605").is_none() && s.doc()?.layout("Areas").is_none());

        new_plan(&mut s, ground, "First")?;
        house(&mut s, 10000.0)?;
        let r = s.execute("floorareas", &json!({}))?;
        assert_eq!(r["rows"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["rows"][0]["level"], "First");
        Ok(())
    }

    #[test]
    fn two_plans_on_one_level_give_one_row_and_the_message_names_the_other() -> R {
        let (mut s, _ground) = project()?;
        house(&mut s, 10000.0)?;
        // A second plan of the same level, with nothing drawn, first in document order.
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        let mut twin = doc.views.first().ok_or("no plan")?.clone();
        if let AnyView::Plan(pv) = &mut twin {
            pv.id = Id(d.new_handle().0);
            pv.name = "Finishes".into();
        }
        doc.views.insert(0, twin);
        crate::schema::write_document(d, &doc)?;
        let r = s.execute("floorareas", &json!({}))?;
        assert_eq!(r["rows"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["notMeasured"], json!(["Finishes"]));
        assert!(r["message"].as_str().is_some_and(|m| m.ends_with(", not Finishes.")), "{r}");
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?[1][1], "80.0");
        Ok(())
    }
}
