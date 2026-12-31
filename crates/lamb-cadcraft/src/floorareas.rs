//! FLOORAREAS (LAMB T803): the building's floor area by level, as a permit cover sheet asks for.
//!
//! `floorareas {layout?, at?}` (`farea`): the `Floor Areas` table (`Level | Gross (m²) | Inside walls
//! (m²)`) on layout `layout` (default `A605`, its sheet in the set ([`crate::sheetset`]), created
//! without viewports when absent) at paper point `at`, placed and replaced as [`crate::schedule`]'s
//! opening schedule is. A row per level with a placed plan whose walls close, by floor elevation then
//! order, then a `Total` row summing the unrounded areas. Several plans on one level: the first in
//! document order whose walls close is measured, and the message names the others. A ceiling plan is
//! neither measured nor named (LAMB T872).
//!
//! Gross is the area inside the outside walls' outer faces, openings bridged; a detached building on
//! the level adds its own. A courtyard counts until OUTSIDEPOINT marks it outside; then the area
//! inside its walls' faces comes off, and a building standing alone in it adds its own. Inside walls is the area inside the
//! inner faces of every closed space, named as a room or not, a space around a loose room losing
//! the floor that room stands on ([`floor_areas_mm2`]). Walls that stand open enclose nothing and
//! are not subtracted.
//!
//! With a lot in a site plan ([`crate::lot`], LAMB T867) three rows follow the total, their figures in the
//! `Gross` column: `Lot area`, `Building footprint` and `Lot coverage`, the footprint in percent of the
//! lot. With lots in several site plans the first in document order is used, and the message names the
//! others.
//!
//! One undo step; no closed walls at all is refused, nothing changed. Returns `{layout, handle, rows:
//! [{level, plan, gross_m2, inside_m2}], notMeasured: [plan name], lot: {plan, area_m2, footprint_m2,
//! coverage} | null, message}`, `coverage` in percent.

use cadcraft_doc::{Drawing, Table};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::derivation::wall_spaces::floor_areas_mm2;
use lamb_core::geometry::Point2;
use lamb_core::model::{AnyView, Id, Placement};
use serde_json::{Value, json};

use crate::bom::{self, Refreshed};
use crate::commands::{name_input, other};
use crate::detailtags::graph_and_sides;
use crate::lot::{Lot, SiteLot, site_lot};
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
                    AnyView::Plan(pv)
                        if matches!(&pv.placement, Some(Placement::Plan { level_id, .. }) if *level_id == level.id)
                            && !doc.is_ceiling_plan(pv.id) =>
                    {
                        Some(pv)
                    }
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

/// The Floor Areas table with its top-left corner at `at` (paper mm): a row per level, then the total,
/// then the lot's three.
pub fn floor_area_table(rows: &[FloorArea], lot: Option<&Lot>, at: Point2) -> Table {
    let line = |name: &str, gross: f64, inside: f64| vec![name.to_owned(), format!("{gross:.1}"), format!("{inside:.1}")];
    let mut cells: Vec<Vec<String>> = rows.iter().map(|r| line(&r.level, r.gross_m2, r.inside_m2)).collect();
    cells.push(line("Total", rows.iter().map(|r| r.gross_m2).sum(), rows.iter().map(|r| r.inside_m2).sum()));
    if let Some(lot) = lot {
        let figures = [
            ("Lot area", format!("{:.1}", lot.area_m2)),
            ("Building footprint", format!("{:.1}", lot.footprint_m2)),
            ("Lot coverage", format!("{:.1} %", lot.coverage())),
        ];
        cells.extend(figures.map(|(name, figure)| vec![name.to_owned(), figure, String::new()]));
    }
    bom::schedule_table(FLOOR_AREAS_TITLE, &HEADER, &COL_WIDTHS, &cells, at)
}

/// Refreshes the Floor Areas table on its set sheet from [`floor_areas`] and [`site_lot`]; no rows touches nothing.
pub(crate) fn refresh_floor_areas(d: &mut Drawing) -> Result<Option<Refreshed>> {
    let rows = floor_areas(d);
    if rows.is_empty() {
        return Ok(None);
    }
    let site = site_lot(d);
    bom::refresh_table(d, DEFAULT_LAYOUT, FLOOR_AREAS_TITLE, None, &|at| floor_area_table(&rows, site.lot(), at))
}

/// FLOORAREAS `{layout?, at?}`. See the module doc.
pub(crate) fn floorareas(s: &mut Session, p: &Value) -> Result<Value> {
    let rows = floor_areas(s.doc()?);
    if rows.is_empty() {
        return Err(other("No floor areas: no placed plan has walls that close"));
    }
    let site = site_lot(s.doc()?);
    let make = |at: Point2| floor_area_table(&rows, site.lot(), at);
    let (layout, handle) = write_schedule(s, "floorareas", p, DEFAULT_LAYOUT, FLOOR_AREAS_TITLE, &make, None)?;
    let gross: f64 = rows.iter().map(|r| r.gross_m2).sum();
    let mut message =
        format!("{FLOOR_AREAS_TITLE} on \"{layout}\": {} level{}, {gross:.1} m² gross.", rows.len(), if rows.len() == 1 { "" } else { "s" });
    for r in rows.iter().filter(|r| !r.others.is_empty()) {
        message.push_str(&format!(" {} is measured from {}, not {}.", r.level, r.plan, r.others.join(", ")));
    }
    match &site {
        SiteLot::NoSite => {}
        SiteLot::NotClosed(plan) => message.push_str(&format!(" No lot area: draw the lot in {plan} as one closed polyline.")),
        SiteLot::Measured(lot) => {
            if !lot.others.is_empty() {
                message.push_str(&format!(" The lot is measured from {}, not {}.", lot.plan, lot.others.join(", ")));
            }
            message.push_str(&format!(" Lot {:.1} m², coverage {:.1} %.", lot.area_m2, lot.coverage()));
        }
    }
    let lot = site.lot().map(|l| json!({ "plan": l.plan, "area_m2": l.area_m2, "footprint_m2": l.footprint_m2, "coverage": l.coverage() }));
    let not_measured: Vec<&String> = rows.iter().flat_map(|r| &r.others).collect();
    let out: Vec<Value> =
        rows.iter().map(|r| json!({ "level": r.level, "plan": r.plan, "gross_m2": r.gross_m2, "inside_m2": r.inside_m2 })).collect();
    Ok(json!({ "layout": layout, "handle": format!("{:X}", handle.0), "rows": out, "notMeasured": not_measured, "lot": lot, "message": message }))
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

    /// A new site plan `name`, opened, its layer `LOT` current.
    fn site(s: &mut Session, name: &str) -> T<Id> {
        let r = s.execute("newplan", &json!({ "name": name, "site": true }))?;
        let id = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": id.0 }))?;
        layer(s, "LOT")?;
        Ok(id)
    }

    /// A 9.6 × 7.2 m house, its outside corner at the origin, on the edited plan.
    fn small_house(s: &mut Session) -> R {
        layer(s, "WALL-EXT")?;
        rect(s, 0.0, 0.0, 9600.0, 7200.0)?;
        rect(s, 200.0, 200.0, 9400.0, 7000.0)
    }

    /// The first two cells of the table's last three rows.
    fn lot_rows(s: &Session) -> T<Vec<[String; 2]>> {
        let all = cells(s, "A605", FLOOR_AREAS_TITLE)?;
        let last = all.get(all.len().saturating_sub(3)..).ok_or("no rows")?;
        assert!(last.iter().all(|r| r.get(2).is_some_and(String::is_empty)), "Inside walls is blank: {last:?}");
        last.iter().map(|r| Ok([r.first().ok_or("no name")?.clone(), r.get(1).ok_or("no figure")?.clone()])).collect()
    }

    fn figures(lot: &str, footprint: &str, coverage: &str) -> Vec<[String; 2]> {
        [("Lot area", lot), ("Building footprint", footprint), ("Lot coverage", coverage)].map(|(a, b)| [a.to_owned(), b.to_owned()]).to_vec()
    }

    fn message(r: &Value) -> &str {
        r["message"].as_str().unwrap_or_default()
    }

    #[test]
    fn a_lot_round_the_house_gives_its_area_the_footprint_and_the_coverage() -> R {
        let (mut s, _plan) = project()?;
        small_house(&mut s)?;
        let r = s.execute("floorareas", &json!({}))?;
        assert!(r["lot"].is_null() && message(&r).ends_with(" m² gross."), "no site plan: {r}");
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?.len(), 3);
        site(&mut s, "Site Plan")?;
        // 18 × 32 m; a drive inside it, and a bigger rectangle whose west side runs through the house.
        rect(&mut s, -4000.0, -8000.0, 14000.0, 24000.0)?;
        rect(&mut s, 10000.0, -8000.0, 13000.0, 0.0)?;
        rect(&mut s, 5000.0, -20000.0, 60000.0, 40000.0)?;
        let r = s.execute("floorareas", &json!({}))?;
        // 9.6 × 7.2 = 69.12 of 576.
        assert_eq!(lot_rows(&s)?, figures("576.0", "69.1", "12.0 %"));
        assert!(message(&r).ends_with(" m² gross. Lot 576.0 m², coverage 12.0 %."), "{r}");
        assert_eq!(r["lot"]["plan"], "Site Plan");
        for (key, want) in [("area_m2", 576.0), ("footprint_m2", 69.12), ("coverage", 12.0)] {
            assert!((r["lot"][key].as_f64().ok_or("no figure")? - want).abs() < 1e-6, "{key}: {r}");
        }

        site(&mut s, "Phase 2")?;
        rect(&mut s, -10000.0, -10000.0, 20000.0, 30000.0)?;
        let r = s.execute("floorareas", &json!({}))?;
        assert!(message(&r).ends_with(" The lot is measured from Site Plan, not Phase 2. Lot 576.0 m², coverage 12.0 %."), "{r}");
        Ok(())
    }

    #[test]
    fn a_second_building_adds_a_marked_courtyard_comes_off_and_an_arc_side_counts() -> R {
        let (mut s, plan) = project()?;
        layer(&mut s, "WALL-EXT")?;
        rect(&mut s, 0.0, 0.0, 12000.0, 12000.0)?;
        rect(&mut s, 200.0, 200.0, 11800.0, 11800.0)?;
        rect(&mut s, 4000.0, 4000.0, 8000.0, 8000.0)?;
        rect(&mut s, 4200.0, 4200.0, 7800.0, 7800.0)?;
        site(&mut s, "Site Plan")?;
        // 40 × 20 m with a half circle of radius 10 m on its east side: 800 + 157.08.
        let v = |x: f64, y: f64, bulge: f64| json!({ "p": [x, y], "bulge": bulge });
        let sides = [v(-10000.0, -4000.0, 0.0), v(30000.0, -4000.0, 1.0), v(30000.0, 16000.0, 0.0), v(-10000.0, 16000.0, 0.0)];
        s.execute("pline", &json!({ "vertices": sides, "closed": true }))?;
        s.execute("floorareas", &json!({}))?;
        assert_eq!(lot_rows(&s)?, figures("957.1", "144.0", "15.0 %"));

        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        layer(&mut s, "WALL-EXT")?;
        rect(&mut s, 15000.0, 1000.0, 18000.0, 7000.0)?;
        rect(&mut s, 15200.0, 1200.0, 17800.0, 6800.0)?;
        s.execute("floorareas", &json!({}))?;
        assert_eq!(lot_rows(&s)?, figures("957.1", "162.0", "16.9 %"));

        // The courtyard is 3.6 m square to its walls' faces: 162 less 12.96.
        s.execute("outsidepoint", &json!({ "point": {"x": 6000, "y": 6000} }))?;
        s.execute("floorareas", &json!({}))?;
        assert_eq!(lot_rows(&s)?, figures("957.1", "149.0", "15.6 %"));
        Ok(())
    }

    #[test]
    fn a_lot_of_four_lines_gives_no_rows_and_the_message_says_to_close_it() -> R {
        let (mut s, _plan) = project()?;
        small_house(&mut s)?;
        site(&mut s, "Site Plan")?;
        let corners = [[-4000.0, -8000.0], [14000.0, -8000.0], [14000.0, 24000.0], [-4000.0, 24000.0]];
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            s.execute("line", &json!({ "points": [a, b] }))?;
        }
        let r = s.execute("floorareas", &json!({}))?;
        assert!(r["lot"].is_null(), "{r}");
        assert!(message(&r).ends_with(" No lot area: draw the lot in Site Plan as one closed polyline."), "{r}");
        assert_eq!(cells(&s, "A605", FLOOR_AREAS_TITLE)?.len(), 3, "header, level and total");
        Ok(())
    }

    #[test]
    fn sheetset_updates_the_lot_rows_after_a_moved_wall_and_setcheck_has_no_more_to_say() -> R {
        let (mut s, plan) = project()?;
        small_house(&mut s)?;
        site(&mut s, "Site Plan")?;
        rect(&mut s, -4000.0, -8000.0, 14000.0, 24000.0)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(lot_rows(&s)?, figures("576.0", "69.1", "12.0 %"));
        let stale = |s: &mut Session| -> T<bool> {
            let r = s.execute("setcheck", &json!({}))?;
            let found = r["findings"].as_array().ok_or("no findings")?;
            Ok(found.iter().any(|f| f["text"].as_str().is_some_and(|t| t.contains("A605 Floor Areas is out of date"))))
        };
        assert!(!stale(&mut s)?);
        // The east wall moves 2.4 m out: 12 × 7.2.
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        erase_all(&mut s, plan)?;
        layer(&mut s, "WALL-EXT")?;
        rect(&mut s, 0.0, 0.0, 12000.0, 7200.0)?;
        rect(&mut s, 200.0, 200.0, 11800.0, 7000.0)?;
        assert!(stale(&mut s)?);
        s.execute("sheetset", &json!({}))?;
        assert_eq!(lot_rows(&s)?, figures("576.0", "86.4", "15.0 %"));
        assert!(!stale(&mut s)?);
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
