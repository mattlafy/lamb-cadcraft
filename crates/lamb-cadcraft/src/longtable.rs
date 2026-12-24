//! A schedule longer than its sheet (LAMB T799): the Framing BOM, the Opening Schedule and the Room
//! Schedule continue beside themselves and then on further sheets, so every row prints.
//!
//! [`refresh`] writes a table to its home sheet (`A601`, `A602`, `A603`). One that fits there is one
//! table, as its builder makes it. A longer one is cut at whole rows into parts: part 1 keeps the
//! title and the home sheet, part `n` is titled `<title> (n)` and repeats the header row. Parts run
//! left to right, [`GAP`] apart with their tops level with part 1's, while they fit the sheet's
//! [`usable_area`]; the next one then opens a continuation sheet at its usable top-left, the lowest
//! free `A6nn` from `A611`. No part holds only its title and header, and a row its builder glues to
//! the one above (a BOM level's `total`, the rooms' `Total`) is never first in a part.
//!
//! Parts are recognised by title alone, on the home sheet and the `A6nn` sheets, so nothing is
//! stored. Part 1 stays where the user moved it and the others are measured from it; when no row
//! fits under it there it holds one row (with any glued to it) and the rest opens a new sheet. A
//! continuation sheet belongs to one schedule and is reused by it in part order, never renumbered.
//! A part no longer needed is removed, and with it a continuation sheet holding nothing else but
//! its generated frame and drawing titles.

use cadcraft_doc::{Common, Drawing, Entity, EntityKind, Handle, Space, Table, TableCell};
use cadcraft_engine::{Result, Session};
use cadcraft_geom::{Bounds2, Vec3};
use lamb_core::geometry::Point2;
use lamb_core::geometry::tolerance::TOLERANCE;

use crate::bom::{Refreshed, ensure_sheet_layout, layout_sheet};
use crate::commands::other;
use crate::sheets::usable_area;
use crate::sheetset::{BOM_PREFIX, renumber_tabs, tab_names};
use crate::titleblock::FRAME_LAYER;
use crate::vptitles::TITLE_LAYER;

/// Between two parts on a sheet, paper mm.
const GAP: f64 = 10.0;
/// The first continuation sheet's number.
const FIRST_SHEET: u32 = 11;
/// The title and header rows every part has.
const HEAD_ROWS: usize = 2;

/// Whether a data row stays in the same part as the row above it.
pub(crate) type Glued = fn(&[TableCell]) -> bool;

/// What [`refresh`] did on one sheet: `title` is its first part's, `what` is `None` when the
/// schedule left the sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SheetChange {
    pub layout: String,
    pub title: String,
    pub what: Option<Refreshed>,
}

/// A part found in the drawing.
#[derive(Clone, Debug)]
struct Held {
    layout: String,
    handle: Handle,
    n: usize,
}

/// A part to write.
#[derive(Clone, Debug)]
struct Part {
    layout: String,
    table: Table,
}

fn part_title(title: &str, n: usize) -> String {
    if n == 1 { title.to_owned() } else { format!("{title} ({n})") }
}

/// Which part of the schedule `title` the table `e` is.
fn part_number(e: &Entity, title: &str) -> Option<usize> {
    let EntityKind::Table(t) = &e.kind else { return None };
    let text = &t.cells.first()?.first()?.text;
    if text == title {
        return Some(1);
    }
    let n = text.strip_prefix(title)?.strip_prefix(" (")?.strip_suffix(')')?.parse().ok()?;
    (n > 1 && *text == part_title(title, n)).then_some(n)
}

/// `A6nn`'s number.
fn sheet_number(name: &str) -> Option<u32> {
    let digits = name.strip_prefix(BOM_PREFIX)?;
    (digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.parse().ok()).flatten()
}

/// The parts of `title` on layout `name`, in part order. Part 1 lives on `home` only: a table of
/// that title elsewhere is one the user asked for there.
fn held_on(d: &Drawing, home: &str, name: &str, title: &str) -> Vec<Held> {
    let Some(l) = d.layout(name) else { return Vec::new() };
    let mut held: Vec<Held> = l
        .entities
        .iter()
        .filter_map(|e| part_number(e, title).map(|n| Held { layout: l.name.clone(), handle: e.handle, n }))
        .filter(|h| h.n > 1 || h.layout == home)
        .collect();
    held.sort_by_key(|h| h.n);
    held
}

/// Every part of `title`, on `home` and the `A6nn` sheets, in part order.
fn held(d: &Drawing, home: &str, title: &str) -> Vec<Held> {
    let mut all: Vec<Held> =
        d.layouts.iter().filter(|l| l.name == home || sheet_number(&l.name).is_some()).flat_map(|l| held_on(d, home, &l.name, title)).collect();
    all.sort_by_key(|h| h.n);
    all
}

/// The usable area of `layout`'s sheet.
fn area_of(d: &Drawing, layout: &str) -> Result<Bounds2> {
    Ok(usable_area(&layout_sheet(d, layout)?))
}

fn top_left(area: &Bounds2) -> Point2 {
    Point2 { x: area.min.x, y: area.max.y }
}

fn fits_under(t: &Table, top: f64, area: &Bounds2) -> bool {
    t.row_heights.iter().sum::<f64>() <= top - area.min.y + TOLERANCE.coincidence_mm
}

/// `layout`'s usable top-left, when the table `make` builds there ends on the sheet.
pub(crate) fn corner_if_whole(d: &Drawing, layout: &str, make: &dyn Fn(Point2) -> Table) -> Result<Option<Point2>> {
    let area = area_of(d, layout)?;
    let at = top_left(&area);
    Ok(fits_under(&make(at), at.y, &area).then_some(at))
}

/// The cutting of one whole table.
struct Cutter<'a> {
    whole: &'a Table,
    glued: Glued,
}

impl Cutter<'_> {
    fn rows(&self) -> usize {
        self.whole.cells.len().saturating_sub(HEAD_ROWS)
    }

    fn head(&self) -> f64 {
        self.whole.row_heights.iter().take(HEAD_ROWS).sum()
    }

    /// Whether data row `i` stays with the one above it.
    fn is_glued(&self, i: usize) -> bool {
        self.whole.cells.get(HEAD_ROWS + i).is_some_and(|r| (self.glued)(r))
    }

    /// The end of the rows from `start` whose heights fit `room` under a title and header.
    fn plain_end(&self, start: usize, room: f64) -> usize {
        let mut left = room - self.head() + TOLERANCE.coincidence_mm;
        let mut end = start;
        for h in self.whole.row_heights.iter().skip(HEAD_ROWS + start) {
            left -= h;
            if left < 0.0 {
                break;
            }
            end += 1;
        }
        end.min(self.rows())
    }

    /// As [`Self::plain_end`], but never just above a glued row: `start` when no such cut fits.
    fn end(&self, start: usize, room: f64) -> usize {
        let mut end = self.plain_end(start, room);
        while end > start && self.is_glued(end) {
            end -= 1;
        }
        end
    }

    /// The end of a part that must hold something where [`Self::end`] finds no cut: the row and
    /// those glued to it when a whole sheet of `sheet_room` could hold them, else what fits, at
    /// least one row.
    fn forced_end(&self, start: usize, room: f64, sheet_room: f64) -> usize {
        let group = (start + 1..self.rows()).find(|i| !self.is_glued(*i)).unwrap_or(self.rows());
        if self.plain_end(start, sheet_room) >= group { group } else { self.plain_end(start, room).max(start + 1) }
    }

    /// Part `n` with its top-left corner at `at`, holding the data rows `start..end`.
    fn part(&self, title: &str, n: usize, at: Point2, start: usize, end: usize) -> Table {
        fn keep<T: Clone>(all: &[T], start: usize, end: usize) -> Vec<T> {
            let body = all.iter().skip(HEAD_ROWS + start).take(end - start);
            all.iter().take(HEAD_ROWS).chain(body).cloned().collect()
        }
        let mut t = self.whole.clone();
        t.insert = Vec3::new(at.x, at.y, 0.0);
        t.cells = keep(&self.whole.cells, start, end);
        t.row_heights = keep(&self.whole.row_heights, start, end);
        if let Some(c) = t.cells.first_mut().and_then(|r| r.first_mut()) {
            c.text = part_title(title, n);
        }
        t
    }
}

/// The next continuation sheet: the next of `reuse`, else a new one, noted in `made`.
fn next_sheet(d: &mut Drawing, reuse: &mut impl Iterator<Item = String>, title: &str, made: &mut Vec<String>) -> Result<String> {
    if let Some(name) = reuse.next() {
        return Ok(name);
    }
    let name = (FIRST_SHEET..100).map(|k| format!("{BOM_PREFIX}{k:02}")).find(|n| d.layout(n).is_none()).ok_or_else(|| {
        other(format!("{title} needs more sheets than {BOM_PREFIX}{FIRST_SHEET} to {BOM_PREFIX}99: use a larger sheet (SHEETSIZE)"))
    })?;
    ensure_sheet_layout(d, &name)?;
    made.push(name.clone());
    Ok(name)
}

/// Cuts `whole`, whose own corner is part 1's, into parts over `home` and then continuation sheets,
/// adding the sheets it needs to `d` and to `made`.
fn lay_parts(d: &mut Drawing, home: &str, title: &str, whole: &Table, glued: Glued, made: &mut Vec<String>) -> Result<Vec<Part>> {
    let mut reuse: Vec<String> = Vec::new();
    for h in held(d, home, title) {
        if h.layout != home && !reuse.contains(&h.layout) {
            reuse.push(h.layout);
        }
    }
    let mut reuse = reuse.into_iter();
    let cutter = Cutter { whole, glued };
    let width: f64 = whole.col_widths.iter().sum();
    let mut layout = home.to_owned();
    let mut area = area_of(d, home)?;
    let mut at = Point2 { x: whole.insert.x, y: whole.insert.y };
    let mut sheet_start = true;
    let mut start = 0;
    let mut parts: Vec<Part> = Vec::new();
    loop {
        let room = at.y - area.min.y;
        let mut end = cutter.end(start, room);
        let too_wide = !sheet_start && at.x + width > area.max.x + TOLERANCE.coincidence_mm;
        if !sheet_start && (too_wide || end == start) {
            layout = next_sheet(d, &mut reuse, title, made)?;
            area = area_of(d, &layout)?;
            at = top_left(&area);
            sheet_start = true;
            continue;
        }
        if end == start {
            end = cutter.forced_end(start, room, area.height());
        }
        parts.push(Part { layout: layout.clone(), table: cutter.part(title, parts.len() + 1, at, start, end) });
        if end >= cutter.rows() {
            return Ok(parts);
        }
        start = end;
        at.x += width + GAP;
        sheet_start = false;
    }
}

/// `t`'s cell text, title and header rows included.
pub(crate) fn text_of(t: &Table) -> Vec<Vec<String>> {
    t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()
}

/// The text of the schedule `title` of sheet `home` with its parts joined into one table, `None`
/// when no part of it stands. A part missing or there twice shows as rows missing or there twice.
pub(crate) fn joined_text(d: &Drawing, home: &str, title: &str) -> Option<Vec<Vec<String>>> {
    let mut out: Option<Vec<Vec<String>>> = None;
    for h in held(d, home, title) {
        let Some(EntityKind::Table(t)) = d.entity(h.handle).map(|e| &e.kind) else { continue };
        match &mut out {
            None => out = Some(text_of(t)),
            Some(rows) => rows.extend(text_of(t).into_iter().skip(HEAD_ROWS)),
        }
    }
    out
}

fn same_text(a: &Table, b: &Table) -> bool {
    a.cells.len() == b.cells.len() && a.cells.iter().zip(&b.cells).all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.text == q.text))
}

/// Brings the part `handle` up to `want`; whether it had to change.
fn update_part(d: &mut Drawing, handle: Handle, want: &Table) -> Result<bool> {
    let Some(EntityKind::Table(now)) = d.entity(handle).map(|e| &e.kind) else { return Ok(false) };
    let same = same_text(now, want);
    if same && (now.insert.x - want.insert.x).hypot(now.insert.y - want.insert.y) <= TOLERANCE.coincidence_mm {
        return Ok(false);
    }
    d.modify_entity(handle, |e| {
        if let EntityKind::Table(t) = &mut e.kind {
            if same {
                t.insert = want.insert;
            } else {
                *t = want.clone();
            }
        }
    })
    .map_err(other)?;
    Ok(true)
}

/// Writes part `n` where `part` says; whether the drawing changed. A sheet is titled by its first
/// table, so a missing part goes in ahead of the later ones there.
fn write_part(d: &mut Drawing, home: &str, title: &str, n: usize, part: &Part) -> Result<bool> {
    let there = held_on(d, home, &part.layout, title);
    if let Some(h) = there.iter().find(|h| h.n == n) {
        return update_part(d, h.handle, &part.table);
    }
    for later in there.iter().filter(|h| h.n > n) {
        d.remove_entity(later.handle);
    }
    d.add(&Space::Paper(part.layout.clone()), Common::default(), EntityKind::Table(part.table.clone())).map_err(other)?;
    Ok(true)
}

/// Whether `layout` holds nothing but generated entities: its frame and drawing titles.
fn only_generated(d: &Drawing, layout: &str) -> bool {
    d.layout(layout).is_some_and(|l| {
        l.entities.iter().all(|e| matches!(e.kind, EntityKind::Insert(_)) && (e.common.layer == FRAME_LAYER || e.common.layer == TITLE_LAYER))
    })
}

/// Puts each sheet of `made` straight after the last `A6nn` sheet numbered below it, else before the
/// first `A6nn` sheet. The home sheet moves only from behind a continuation sheet.
fn seat_tabs(d: &mut Drawing, made: &[String]) {
    for name in made {
        let mut order = tab_names(d);
        let continued = order.iter().any(|n| n != name && sheet_number(n).is_some_and(|k| k >= FIRST_SHEET));
        if !continued && sheet_number(name).is_some_and(|k| k < FIRST_SHEET) {
            continue;
        }
        order.retain(|n| n != name);
        let below = order.iter().rposition(|n| sheet_number(n).is_some() && n < name).map(|k| k + 1);
        if let Some(k) = below.or_else(|| order.iter().position(|n| sheet_number(n).is_some())) {
            order.insert(k, name.clone());
            renumber_tabs(d, &order);
        }
    }
}

/// Brings the schedule `title` on its home sheet up to what `make` builds, in as many parts as its
/// rows need: with part 1 at `at`, else where it stands, else at the sheet's usable top-left.
/// Returns what changed, a sheet each: the sheets written in part order, then those the schedule
/// left. Nothing out of date changes nothing.
pub(crate) fn refresh(
    d: &mut Drawing,
    home: &str,
    title: &str,
    at: Option<Point2>,
    make: &dyn Fn(Point2) -> Table,
    glued: Glued,
) -> Result<Vec<SheetChange>> {
    let mut made: Vec<String> = if d.layout(home).is_none() { vec![home.to_owned()] } else { Vec::new() };
    ensure_sheet_layout(d, home)?;
    let before = held(d, home, title);
    let stands = crate::bom::titled_table(d, home, title).map(|t| Point2 { x: t.insert.x, y: t.insert.y });
    let area = area_of(d, home)?;
    let whole = make(at.or(stands).unwrap_or_else(|| top_left(&area)));
    let parts = if fits_under(&whole, whole.insert.y, &area) {
        vec![Part { layout: home.to_owned(), table: whole }]
    } else {
        lay_parts(d, home, title, &whole, glued, &mut made)?
    };

    let mut touched: Vec<String> = Vec::new();
    // Spare parts go, and copies of one still wanted.
    let mut kept: Vec<usize> = Vec::new();
    for h in &before {
        let wanted = h.n.checked_sub(1).and_then(|i| parts.get(i)).is_some_and(|p| p.layout == h.layout);
        if wanted && !kept.contains(&h.n) {
            kept.push(h.n);
        } else {
            d.remove_entity(h.handle);
            touched.push(h.layout.clone());
        }
    }
    let mut out: Vec<SheetChange> = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if write_part(d, home, title, i + 1, part)? {
            touched.push(part.layout.clone());
        }
        if !out.iter().any(|c| c.layout == part.layout) {
            let what = if before.iter().any(|h| h.layout == part.layout) { Refreshed::Updated } else { Refreshed::Made };
            out.push(SheetChange { layout: part.layout.clone(), title: part_title(title, i + 1), what: Some(what) });
        }
    }
    out.retain(|c| touched.contains(&c.layout));
    for h in &before {
        if parts.iter().any(|p| p.layout == h.layout) || out.iter().any(|c| c.layout == h.layout) {
            continue;
        }
        if h.layout != home && only_generated(d, &h.layout) {
            d.layouts.retain(|l| l.name != h.layout);
        }
        out.push(SheetChange { layout: h.layout.clone(), title: part_title(title, h.n), what: None });
    }
    seat_tabs(d, &made);
    Ok(out)
}

/// Makes `d` the session's drawing, in one undo step; a session on a sheet `d` no longer has goes
/// to model space, as deleting a layout does.
pub(crate) fn commit(s: &mut Session, d: Drawing) -> Result<()> {
    *s.doc_mut()? = d;
    let st = s.state_mut()?;
    let doc = std::sync::Arc::clone(&st.doc);
    let gone = |sp: &Space| matches!(sp, Space::Paper(name) if doc.layout(name).is_none());
    st.views.retain(|(sp, _)| !gone(sp));
    if gone(&st.space) {
        st.space = Space::Model;
        st.mspace = None;
        st.selection.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bom::{BomRow, bom_table};
    use crate::rooms::{room_rows, room_table};
    use crate::schema::{RoomRecord, read_document, write_document};
    use cadcraft_engine::cmd::file::{IoHooks, set_io};
    use lamb_core::model::Id;
    use serde_json::json;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    const HOME: &str = "A601";
    const TITLE: &str = "Framing BOM";

    fn is_total(row: &[TableCell]) -> bool {
        row.first().is_some_and(|c| c.text.ends_with(" total")) && row.last().is_some_and(|c| c.text.is_empty())
    }

    /// A project with one placed plan, its sheets on `paper`.
    fn project(paper: &str) -> T<Session> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        s.execute("lambproject", &json!({}))?;
        s.execute("sheetsize", &json!({ "paper": paper }))?;
        Ok(s)
    }

    /// `n` rows, eight to a level: four items in two views each, so every level ends on four totals.
    fn rows(n: usize) -> Vec<BomRow> {
        (0..n)
            .map(|i| BomRow {
                level: format!("Level {}", i / 8 + 1),
                item: format!("ITEM {}", i % 4),
                count: i + 1,
                each_mm: 0.0,
                length_mm: 0.0,
                area_m2: 0.0,
                view: format!("View {}", i % 8 / 4),
                plan: true,
            })
            .collect()
    }

    fn write(d: &mut Drawing, n: usize) -> Result<Vec<SheetChange>> {
        let rows = rows(n);
        refresh(d, HOME, TITLE, None, &|at| bom_table(&rows, at), is_total)
    }

    /// Every part's sheet and table, in part order.
    fn parts(d: &Drawing, home: &str, title: &str) -> Vec<(String, Table)> {
        held(d, home, title)
            .into_iter()
            .filter_map(|h| match d.entity(h.handle).map(|e| &e.kind) {
                Some(EntityKind::Table(t)) => Some((h.layout, t.clone())),
                _ => None,
            })
            .collect()
    }

    fn texts(t: &Table) -> Vec<Vec<String>> {
        t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()
    }

    /// The parts of `title` say what `whole` does, each under its title and the header, and each
    /// lies in its sheet's usable area without touching the one before.
    fn check(d: &Drawing, home: &str, title: &str, whole: &Table) -> T<Vec<(String, Table)>> {
        let got = parts(d, home, title);
        let whole = texts(whole);
        let mut joined = Vec::new();
        for (i, (layout, t)) in got.iter().enumerate() {
            let t_rows = texts(t);
            assert_eq!(t_rows[0][0], part_title(title, i + 1));
            assert_eq!(t_rows[1], whole[1], "the header repeats");
            assert!(t_rows.len() > HEAD_ROWS, "part {} has rows", i + 1);
            assert_eq!(t.row_heights.len(), t.cells.len());
            joined.extend_from_slice(&t_rows[HEAD_ROWS..]);
            let area = area_of(d, layout)?;
            let (w, h): (f64, f64) = (t.col_widths.iter().sum(), t.row_heights.iter().sum());
            assert!(t.insert.x >= area.min.x - 1e-6 && t.insert.x + w <= area.max.x + 1e-6, "part {} across {layout}", i + 1);
            assert!(t.insert.y <= area.max.y + 1e-6 && t.insert.y - h >= area.min.y - 1e-6, "part {} down {layout}", i + 1);
            if let Some((_, before)) = i.checked_sub(1).and_then(|k| got.get(k)).filter(|(l, _)| l == layout) {
                assert!((t.insert.x - before.insert.x - w - GAP).abs() < 1e-6 && (t.insert.y - before.insert.y).abs() < 1e-6, "beside the last");
            }
        }
        assert_eq!(joined, whole[HEAD_ROWS..], "every row once, in order");
        Ok(got)
    }

    fn sheets_of(parts: &[(String, Table)]) -> Vec<String> {
        let mut out: Vec<String> = parts.iter().map(|(l, _)| l.clone()).collect();
        out.dedup();
        out
    }

    /// Gives the first plan `n` rooms and no others.
    fn rooms(s: &mut Session, n: usize) -> R {
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        let plan = doc.views.first().ok_or("no plan")?.id();
        doc.rooms = (0..n)
            .map(|k| RoomRecord {
                id: Id(900_000 + k as u64),
                plan,
                at: Point2 { x: k as f64, y: 0.0 },
                name: format!("Room {k}"),
                number: format!("{}", 101 + k),
                floor: String::new(),
                walls: String::new(),
                ceiling: String::new(),
                height: String::new(),
            })
            .collect();
        write_document(d, &doc)?;
        Ok(())
    }

    #[test]
    fn a_long_bom_on_arch_d_runs_on_beside_itself_and_no_total_leads_a_part() -> R {
        let s = project("ARCH D")?;
        let mut d = s.doc()?.clone();
        let changes = write(&mut d, 200)?;
        let want = [SheetChange { layout: HOME.into(), title: TITLE.into(), what: Some(Refreshed::Made) }];
        assert_eq!(changes, want);
        let got = check(&d, HOME, TITLE, &bom_table(&rows(200), Point2 { x: 0.0, y: 0.0 }))?;
        assert!(got.len() > 2, "{} parts", got.len());
        assert_eq!(sheets_of(&got), [HOME]);
        for (_, t) in &got {
            assert!(!is_total(&t.cells[HEAD_ROWS]), "{:?}", t.cells[HEAD_ROWS]);
        }
        assert_eq!(write(&mut d, 200)?, [], "a second run changes nothing");
        Ok(())
    }

    #[test]
    fn a_long_bom_with_stock_sizes_splits_with_its_order_column() -> R {
        use crate::schema::{StockSize, StockSizeRecord};
        let sizes = [StockSizeRecord { layer: "ITEM 0".into(), size: StockSize::Stick { length_mm: 3660.0 } }];
        let rows: Vec<BomRow> = rows(200).into_iter().map(|r| BomRow { each_mm: 2440.0, ..r }).collect();
        for paper in ["ARCH D", "A3"] {
            let s = project(paper)?;
            let mut d = s.doc()?.clone();
            let make = |at| crate::bom::sized_bom_table(&rows, &sizes, at);
            refresh(&mut d, HOME, TITLE, None, &make, is_total)?;
            let got = check(&d, HOME, TITLE, &make(Point2 { x: 0.0, y: 0.0 }))?;
            assert!(got.len() > 2, "{} parts on {paper}", got.len());
            assert!(got.iter().all(|(_, t)| !is_total(&t.cells[HEAD_ROWS]) && t.cells[1][6].text == "Order"));
            assert_eq!(got.last().and_then(|(_, t)| t.cells.last()).map(|r| r[0].text.as_str()), Some("Set total"));
        }
        Ok(())
    }

    #[test]
    fn no_total_leads_a_part_whatever_the_height() {
        let rows = rows(64);
        let whole = bom_table(&rows, Point2 { x: 0.0, y: 0.0 });
        let cutter = Cutter { whole: &whole, glued: is_total };
        for fitting in 5..40 {
            let room = 7.0 * (fitting + HEAD_ROWS) as f64;
            let mut start = 0;
            while start < cutter.rows() {
                assert!(!cutter.is_glued(start), "{fitting} rows, part from {start}");
                let end = cutter.end(start, room);
                assert!(end > start && end - start <= fitting, "{fitting} rows, {start}..{end}");
                start = end;
            }
        }
    }

    #[test]
    fn a_table_that_fits_is_the_builders_own() -> R {
        let s = project("ARCH D")?;
        let mut d = s.doc()?.clone();
        write(&mut d, 20)?;
        let mut old = s.doc()?.clone();
        let rows = rows(20);
        crate::bom::refresh_table(&mut old, HOME, TITLE, None, &|at| bom_table(&rows, at))?;
        let (new, old) = (d.layout(HOME).ok_or("no sheet")?, old.layout(HOME).ok_or("no old sheet")?);
        assert_eq!((&new.page, new.tab_order), (&old.page, old.tab_order));
        // All but the handle, which clones of a drawing draw from one counter.
        let of = |l: &cadcraft_doc::Layout| -> Vec<(Common, EntityKind)> { l.entities.iter().map(|e| (e.common.clone(), e.kind.clone())).collect() };
        assert_eq!(of(new), of(old), "the entity the plain writer makes");
        assert_eq!(write(&mut d, 20)?, []);
        Ok(())
    }

    #[test]
    fn fewer_rows_take_the_spare_parts_and_empty_sheets_but_not_one_with_a_users_line() -> R {
        let s = project("A3")?;
        let mut d = s.doc()?.clone();
        write(&mut d, 200)?;
        let got = check(&d, HOME, TITLE, &bom_table(&rows(200), Point2 { x: 0.0, y: 0.0 }))?;
        let sheets = sheets_of(&got);
        assert!(sheets.len() > 2 && sheets[..3] == [HOME, "A611", "A612"], "{sheets:?}");
        // A line of the user's on A612, a generated frame on A611.
        let line = cadcraft_doc::Line { a: Vec3::new(0.0, 0.0, 0.0), b: Vec3::new(9.0, 0.0, 0.0) };
        d.add(&Space::Paper("A612".into()), Common::default(), EntityKind::Line(line))?;
        let changes = write(&mut d, 10)?;
        assert_eq!(changes[0], SheetChange { layout: HOME.into(), title: TITLE.into(), what: Some(Refreshed::Updated) });
        assert!(changes[1..].iter().all(|c| c.what.is_none()) && changes.len() == sheets.len(), "{changes:?}");
        assert!(d.layout("A611").is_none(), "an empty continuation sheet goes");
        assert_eq!(d.layout("A612").ok_or("A612 went")?.entities.iter().count(), 1, "the line stays, the part goes");
        assert_eq!(parts(&d, HOME, TITLE).len(), 1);
        assert_eq!(write(&mut d, 10)?, []);
        // Long again: A612 is not this schedule's any more, so the next free numbers are used.
        write(&mut d, 60)?;
        let got = check(&d, HOME, TITLE, &bom_table(&rows(60), Point2 { x: 0.0, y: 0.0 }))?;
        assert!(!sheets_of(&got).contains(&"A612".to_owned()));
        Ok(())
    }

    #[test]
    fn a_moved_first_part_stays_and_a_deleted_one_comes_back_ahead_of_the_second() -> R {
        let s = project("ARCH D")?;
        let mut d = s.doc()?.clone();
        write(&mut d, 100)?;
        let move_first = |d: &mut Drawing, x: f64, y: f64| -> R {
            let h = held(d, HOME, TITLE).first().ok_or("no part")?.handle;
            d.modify_entity(h, |e| {
                if let EntityKind::Table(t) = &mut e.kind {
                    t.insert = Vec3::new(x, y, 0.0);
                }
            })?;
            Ok(())
        };
        let whole = bom_table(&rows(100), Point2 { x: 0.0, y: 0.0 });
        move_first(&mut d, 60.0, 400.0)?;
        write(&mut d, 100)?;
        let got = check(&d, HOME, TITLE, &whole)?;
        assert_eq!((got[0].1.insert.x, got[0].1.insert.y), (60.0, 400.0));

        // No row fits under it: one row there, and the rest on a new sheet.
        move_first(&mut d, 60.0, 20.0)?;
        write(&mut d, 100)?;
        let got = parts(&d, HOME, TITLE);
        assert_eq!((got[0].1.insert.x, got[0].1.insert.y), (60.0, 20.0));
        assert_eq!(got[0].1.cells.len(), HEAD_ROWS + 1);
        assert_eq!(sheets_of(&got), [HOME, "A611"]);
        assert_eq!(write(&mut d, 100)?, []);

        // Part 1 erased beside part 2: the sheet is still titled by part 1.
        move_first(&mut d, 20.0, 550.0)?;
        write(&mut d, 100)?;
        let h = held(&d, HOME, TITLE)[0].handle;
        d.remove_entity(h);
        write(&mut d, 100)?;
        check(&d, HOME, TITLE, &whole)?;
        let doc = read_document(&d)?;
        assert_eq!(crate::titleblock::sheet_title(&d, &doc, HOME), TITLE);
        Ok(())
    }

    #[test]
    fn a_long_room_schedule_prints_on_listed_bookmarked_sheets_in_one_undo_step() -> R {
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
        let mut s = project("A3")?;
        rooms(&mut s, 200)?;
        let before = s.doc()?.clone();
        let undo = s.state()?.undo.len();
        let dir = crate::testdir::TempDir::new("longtable")?;
        let path = dir.join("set.pdf");
        let r = s.execute("sheetset", &json!({ "pdf": path.to_string_lossy() }))?;
        assert_eq!(s.state()?.undo.len(), undo + 1, "one undo step");
        let message = r["message"].as_str().unwrap_or_default().to_owned();
        assert!(!message.contains("runs off"), "{message}");

        let whole = room_table(&room_rows(s.doc()?), Point2 { x: 0.0, y: 0.0 });
        let got = check(s.doc()?, "A603", "Room Schedule", &whole)?;
        let sheets = sheets_of(&got);
        assert!(sheets.len() > 2 && sheets[..3] == ["A603", "A611", "A612"], "{sheets:?}");
        let marks = crate::sheetset::tests::bookmarks(&std::fs::read(&path)?)?;
        let list = texts(crate::bom::titled_table(s.doc()?, "A001", "Drawing List").ok_or("no list")?);
        for sheet in &sheets {
            let k = got.iter().position(|(l, _)| l == sheet).ok_or("no part")?;
            let title = part_title("Room Schedule", k + 1);
            assert!(list.iter().any(|r| r[0] == *sheet && r[1] == title), "{sheet} {title} in {list:?}");
            assert!(marks.contains(&format!("{sheet} {title}")), "{sheet} {title} in {marks:?}");
            assert!(message.contains(&format!("{sheet} {title}")), "{message}");
        }
        let listed: Vec<&String> = list[HEAD_ROWS..].iter().map(|r| &r[0]).collect();
        assert_eq!(listed[listed.len() - sheets.len()..], sheets.iter().collect::<Vec<_>>()[..], "last in the set, in order");

        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(s.state()?.undo.len(), undo + 1, "a second run changes nothing: {r}");

        // The parts are known again after a DXF round trip.
        let mut back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        assert_eq!(crate::rooms::refresh_room_schedule(&mut back)?, []);

        // Fewer rooms, while one of the sheets going is open.
        rooms(&mut s, 5)?;
        s.state_mut()?.space = Space::Paper("A612".into());
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A611 Room Schedule (") && m.contains(" removed")), "{r}");
        assert!(sheets[1..].iter().all(|l| s.doc().is_ok_and(|d| d.layout(l).is_none())), "their frames do not keep them");
        assert_eq!(s.state()?.space, Space::Model);
        assert!(texts(crate::bom::titled_table(s.doc()?, "A001", "Drawing List").ok_or("no list")?).iter().all(|r| !r[0].starts_with("A61")));

        while s.state()?.undo.len() > undo {
            s.undo()?;
        }
        assert_eq!(s.doc()?.layouts, before.layouts, "undo takes it all back");
        Ok(())
    }

    /// Adds `n` windows 1000 wide to the first plan, each in a gap of one long 200 wall.
    fn windows(s: &mut Session, n: usize) -> R {
        for name in ["WALL-EXT", "WINDOW"] {
            s.execute("layer.new", &json!({ "name": name, "current": true }))?;
        }
        let d = s.doc_mut()?;
        let plan = read_document(d)?.views.first().ok_or("no plan")?.id();
        let space = Space::Block(crate::schema::view_block_name(plan));
        let mut line = |layer: &str, x: f64, y: f64| {
            let common = Common { layer: layer.into(), ..Common::default() };
            let (a, b) = (Vec3::new(x, y, 0.0), Vec3::new(x + 1000.0, y, 0.0));
            d.add(&space, common, EntityKind::Line(cadcraft_doc::Line { a, b }))
        };
        for k in 0..=n {
            let x = 2000.0 * k as f64;
            line("WALL-EXT", x, 0.0)?;
            line("WALL-EXT", x, 200.0)?;
            if k < n {
                line("WINDOW", x + 1000.0, 100.0)?;
            }
        }
        Ok(())
    }

    #[test]
    fn a_long_opening_schedule_runs_on_from_its_sheet_and_comes_back_when_it_shortens() -> R {
        let mut s = project("A3")?;
        windows(&mut s, 90)?;
        let rows = crate::schedule::opening_rows(s.doc()?);
        assert_eq!(rows.len(), 90);
        let undo = s.state()?.undo.len();
        let r = s.execute("sheetset", &json!({}))?;
        assert_eq!(s.state()?.undo.len(), undo + 1, "one undo step");
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A611 Opening Schedule (") && !m.contains("runs off")), "{r}");
        let whole = crate::schedule::opening_table(&rows, Point2 { x: 0.0, y: 0.0 });
        let got = check(s.doc()?, "A602", "Opening Schedule", &whole)?;
        assert_eq!(sheets_of(&got)[..2], ["A602", "A611"]);
        s.execute("sheetset", &json!({}))?;
        s.execute("openingschedule", &json!({}))?;
        assert_eq!(s.state()?.undo.len(), undo + 1, "neither a second run nor the command changes anything");

        let few = crate::schedule::opening_table(&rows[..5], Point2 { x: 0.0, y: 0.0 });
        let mut d = s.doc()?.clone();
        let changes = refresh(&mut d, "A602", "Opening Schedule", None, &|at| crate::schedule::opening_table(&rows[..5], at), |_| false)?;
        assert!(changes.iter().any(|c| c.layout == "A611" && c.what.is_none()), "{changes:?}");
        assert_eq!(check(&d, "A602", "Opening Schedule", &few)?.len(), 1);
        assert!(d.layout("A611").is_none());
        Ok(())
    }

    #[test]
    fn the_command_splits_on_its_own_sheet_only_and_seats_the_new_sheets() -> R {
        let mut s = project("A3")?;
        rooms(&mut s, 200)?;
        let undo = s.state()?.undo.len();
        let r = s.execute("roomschedule", &json!({ "layout": "Rooms" }))?;
        assert_eq!(r["layout"], "Rooms");
        assert_eq!(s.doc()?.layouts.iter().filter(|l| l.name.starts_with("A6")).count(), 0, "one table elsewhere");

        let r = s.execute("roomschedule", &json!({}))?;
        assert_eq!(s.state()?.undo.len(), undo + 2, "one undo step each");
        let got = parts(s.doc()?, "A603", "Room Schedule");
        assert!(got.len() > 2);
        let first = held(s.doc()?, "A603", "Room Schedule")[0].handle;
        assert_eq!((r["layout"].as_str(), r["handle"].as_str()), (Some("A603"), Some(format!("{:X}", first.0).as_str())), "part 1's");
        // A602 made later goes ahead of the continuation sheets.
        let mut d = s.doc()?.clone();
        let rows = rows(3);
        refresh(&mut d, "A602", "Opening Schedule", None, &|at| bom_table(&rows, at), |_| false)?;
        let a6: Vec<String> = tab_names(&d).into_iter().filter(|n| n.starts_with("A6")).collect();
        assert_eq!(a6[..3], ["A602", "A603", "A611"], "{a6:?}");
        Ok(())
    }
}
