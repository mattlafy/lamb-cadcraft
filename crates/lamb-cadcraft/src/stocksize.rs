//! STOCKSIZE (LAMB T806): the size a layer's material is bought in, from which the Framing BOM
//! ([`crate::bom`]) says how many sticks or sheets to order.
//!
//! A size is a [`StockSizeRecord`], at most one per layer the BOM counts, and only ever typed: none
//! is suggested, defaulted or read from a layer name. A layer's size is also that of its floor item
//! (`OSB (floor)`, LAMB T814) and its roof item (`OSB (roof)`, LAMB T866), which have orders of their own. A layer is matched ignoring case; a record
//! whose layer the BOM no longer counts (renamed, or drawn nowhere) is ignored and can be cleared.
//! A layer bought in sheets has its neighbouring gaps in a build-up read as boards face to face, one
//! bought by length as one member ([`crate::assembly::detail_layers`], LAMB T847), so a size changes what
//! Wall Types, the detail notes and the BOM list; the order echoed is the one with the new size.
//!
//! [`order`] works on one level total ([`crate::bom::level_totals`]). A stick (`length`) cuts
//! `floor(length / Each)` members, every one taken at `Each`, the longest on the level, so the order
//! is `ceil(count / that)`; a layer with no members orders `ceil(running length / length)`. A sheet
//! (`width`, `height`) orders `ceil(area / sheet area)`. A member count without `Each` and a band
//! without an area have no order number, and neither has a member longer than its stick. Lengths fit
//! within `TOLERANCE.coincidence_mm`. No waste, saw cut, lap or opening allowance is added.
//!
//! [`set_orders`] sums the levels. When some level has no number the sum is a minimum and reads
//! `24+ × 3.66 m`; when none has one it is blank.
//!
//! - `stocksize {layer, length? | width?, height? | clear?}` (`stk`), mm. Refuses a layer the BOM
//!   does not count, naming those it does, and an item that is a placed detail, whose members count
//!   on their own layers. One undo step. Returns `{layer, size, message}`, `size` `{lengthMm}`,
//!   `{widthMm, heightMm}` or null. BOMTABLE or SHEETSET then writes the table.
//! - Interactive: the BOM's items are listed numbered and `Layer:` takes a name or a number; then
//!   `Stock length or [Sheet/Clear] <current>:`, `Sheet width:` and `Sheet height:`. Enter keeps the
//!   current size.

use cadcraft_doc::Drawing;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::tolerance::TOLERANCE;
use serde_json::{Value, json};

use crate::bom::{BomRow, bom_rows, level_totals};
use crate::choices::{echo_numbered, pick_numbered};
use crate::commands::{bad, other};
use crate::schema::{StockSize, StockSizeRecord, read_document, write_document};

const CMD: &str = "stocksize";
const NO_ALLOWANCE: &str = "No waste, saw cut, lap or opening allowance is added.";
/// How the BOM names an item that is a placed detail.
const DETAIL_ITEMS: [&str; 3] = [" (corner)", " (jamb)", " (end)"];
/// How the BOM names the item that is a layer's sheets on a floor, after the layer.
pub(crate) const FLOOR_ITEM: &str = " (floor)";
/// The same for its sheets on a roof.
pub(crate) const ROOF_ITEM: &str = " (roof)";

/// What a level total takes in its stock size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// Nothing on the level is of the size's kind.
    Nothing,
    /// The BOM does not know the cut length or the area.
    Unknown,
    /// A member is longer than the stick.
    TooLong,
    Pieces(usize),
}

fn metres(mm: f64) -> String {
    format!("{:.2} m", mm / 1000.0)
}

/// `mm` to a tenth, with no trailing zero.
fn millimetres(mm: f64) -> String {
    format!("{}", (mm * 10.0).round() / 10.0)
}

fn size_text(size: StockSize) -> String {
    match size {
        StockSize::Stick { length_mm } => metres(length_mm),
        StockSize::Sheet { width_mm, height_mm } => format!("{}×{}", millimetres(width_mm), millimetres(height_mm)),
    }
}

impl Order {
    pub(crate) fn text(self, size: StockSize) -> String {
        match self {
            Order::Nothing | Order::Unknown => String::new(),
            Order::TooLong => format!("longer than {}", size_text(size)),
            Order::Pieces(n) => format!("{n} × {}", size_text(size)),
        }
    }
}

/// The layer the BOM item `item` is on: a floor or roof item's own, else the item itself.
fn layer_of(item: &str) -> &str {
    let before = |suffix: &str| {
        let (layer, end) = item.split_at_checked(item.len().checked_sub(suffix.len())?)?;
        (!layer.is_empty() && end.eq_ignore_ascii_case(suffix)).then_some(layer)
    };
    before(FLOOR_ITEM).or_else(|| before(ROOF_ITEM)).unwrap_or(item)
}

/// The stock size of the BOM item `item`: its layer's.
pub(crate) fn size_of(sizes: &[StockSizeRecord], item: &str) -> Option<StockSize> {
    let layer = layer_of(item);
    sizes.iter().find(|r| r.layer.eq_ignore_ascii_case(layer)).map(|r| r.size)
}

/// `amount` in pieces of `each`, a part piece being a whole one; `slack` is what rounding may add.
fn whole_pieces(amount: f64, each: f64, slack: f64) -> Order {
    Order::Pieces((((amount - slack) / each).ceil() as usize).max(1))
}

/// What the level total `t` takes in `size`.
pub(crate) fn order(size: StockSize, t: &BomRow) -> Order {
    let slack = TOLERANCE.coincidence_mm;
    match size {
        StockSize::Stick { length_mm } if t.count > 0 => {
            if t.each_mm <= 0.0 {
                return Order::Unknown;
            }
            match ((length_mm + slack) / t.each_mm).floor() as usize {
                0 => Order::TooLong,
                per_stick => Order::Pieces(t.count.div_ceil(per_stick)),
            }
        }
        StockSize::Stick { length_mm } if t.length_mm > 0.0 => whole_pieces(t.length_mm, length_mm, slack),
        StockSize::Sheet { width_mm, height_mm } if t.area_m2 > 0.0 => {
            whole_pieces(t.area_m2 * 1e6, width_mm * height_mm, slack * width_mm.min(height_mm))
        }
        StockSize::Sheet { .. } if t.length_mm > 0.0 => Order::Unknown,
        _ => Order::Nothing,
    }
}

/// A level total's `order` in BOMTABLE's result: `{pieces, lengthMm?, widthMm?, heightMm?}` or null.
pub(crate) fn order_json(sizes: &[StockSizeRecord], t: &BomRow) -> Value {
    let Some(size) = size_of(sizes, &t.item) else { return Value::Null };
    let Order::Pieces(pieces) = order(size, t) else { return Value::Null };
    let mut out = json!(size);
    if let Some(o) = out.as_object_mut() {
        o.insert("pieces".to_owned(), json!(pieces));
    }
    out
}

/// What the whole set takes of one sized layer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SetOrder {
    pub item: String,
    pub size: StockSize,
    pub pieces: usize,
    /// The levels with some of it and no order number.
    pub missing: Vec<String>,
}

impl SetOrder {
    pub(crate) fn text(&self) -> String {
        match self.pieces {
            0 => String::new(),
            n if self.missing.is_empty() => Order::Pieces(n).text(self.size),
            n => format!("{n}+ × {}", size_text(self.size)),
        }
    }
}

/// The set's order for each item of `totals` that has a size, in their order.
pub(crate) fn set_orders(totals: &[BomRow], sizes: &[StockSizeRecord]) -> Vec<SetOrder> {
    let mut out: Vec<SetOrder> = Vec::new();
    for t in totals {
        let Some(size) = size_of(sizes, &t.item) else { continue };
        let at = out.iter().position(|o| o.item == t.item).unwrap_or(out.len());
        if at == out.len() {
            out.push(SetOrder { item: t.item.clone(), size, pieces: 0, missing: Vec::new() });
        }
        let Some(sum) = out.get_mut(at) else { continue };
        match order(size, t) {
            Order::Pieces(n) => sum.pieces += n,
            Order::Unknown | Order::TooLong => sum.missing.push(t.level.clone()),
            Order::Nothing => {}
        }
    }
    out
}

/// Whether the BOM item `item` is a placed detail, not a layer.
fn is_detail(d: &Drawing, item: &str) -> bool {
    DETAIL_ITEMS.iter().any(|s| item.ends_with(s)) && d.layer(item).is_none()
}

/// The items of `totals`, each once, a floor or roof item as its layer.
fn items(totals: &[BomRow]) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for t in totals {
        let item = layer_of(&t.item);
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// The layers a size can be given: those the BOM counts, and those with a size already.
fn layers(d: &Drawing) -> Result<Vec<(String, Option<StockSize>)>> {
    let sizes = read_document(d).map_err(other)?.stock_sizes;
    let totals = level_totals(&bom_rows(d));
    let mut out: Vec<(String, Option<StockSize>)> =
        items(&totals).into_iter().filter(|i| !is_detail(d, i)).map(|i| (i.to_owned(), size_of(&sizes, i))).collect();
    for r in sizes {
        if !out.iter().any(|(l, _)| l.eq_ignore_ascii_case(&r.layer)) {
            out.push((r.layer, Some(r.size)));
        }
    }
    Ok(out)
}

/// `name` as the BOM spells it, or why it takes no size.
fn counted_layer(d: &Drawing, totals: &[BomRow], name: &str) -> Result<String> {
    let all = items(totals);
    if let Some(item) = all.iter().find(|i| i.eq_ignore_ascii_case(name)) {
        if is_detail(d, item) {
            return Err(other(format!("{item} is a placed detail: its members already count on their own layers, so give those a size")));
        }
        return Ok((*item).to_owned());
    }
    let counted: Vec<&str> = all.into_iter().filter(|i| !is_detail(d, i)).collect();
    if counted.is_empty() {
        return Err(other("The Framing BOM counts no layer: no assembly plan lays repeats or bands"));
    }
    Err(other(format!("The Framing BOM does not count \"{name}\"; it counts {}", counted.join(", "))))
}

/// The positive number parameter `key`, if given.
fn size_param(p: &Value, key: &str) -> Result<Option<f64>> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(v) => match v.as_f64().filter(|x| x.is_finite() && *x > 0.0) {
            Some(x) => Ok(Some(x)),
            None => Err(bad(CMD, &format!("`{key}` must be a positive number of mm"))),
        },
    }
}

/// The size `p` asks for, `None` to clear it.
fn wanted(p: &Value) -> Result<Option<StockSize>> {
    let clear = p.get("clear").and_then(Value::as_bool).unwrap_or(false);
    match (clear, size_param(p, "length")?, size_param(p, "width")?, size_param(p, "height")?) {
        (true, None, None, None) => Ok(None),
        (false, Some(length_mm), None, None) => Ok(Some(StockSize::Stick { length_mm })),
        (false, None, Some(width_mm), Some(height_mm)) => Ok(Some(StockSize::Sheet { width_mm, height_mm })),
        _ => Err(bad(CMD, "give `length`, or `width` and `height`, or `clear: true`")),
    }
}

/// STOCKSIZE's JSON form. See the module doc.
pub(crate) fn stocksize(s: &mut Session, p: &Value) -> Result<Value> {
    let name = p.get("layer").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(CMD, "`layer` is required"))?;
    let name = layer_of(name);
    let size = wanted(p)?;
    let mut doc = read_document(s.doc()?).map_err(other)?;
    let held = doc.stock_sizes.iter().position(|r| r.layer.eq_ignore_ascii_case(name));
    let (layer, message) = if let Some(size) = size {
        let layer = counted_layer(s.doc()?, &level_totals(&bom_rows(s.doc()?)), name)?;
        let record = StockSizeRecord { layer: layer.clone(), size };
        match held.and_then(|i| doc.stock_sizes.get_mut(i)) {
            Some(r) => *r = record.clone(),
            None => doc.stock_sizes.push(record.clone()),
        }
        // Counted with the size: it says which layers are boards.
        let mut sized = s.doc()?.clone();
        write_document(&mut sized, &doc).map_err(other)?;
        let message = set_message(&layer, size, &set_orders(&level_totals(&bom_rows(&sized)), &[record]));
        (layer, message)
    } else if let Some(i) = held {
        let layer = doc.stock_sizes.remove(i).layer;
        let message = format!("{layer} has no stock size now. BOMTABLE or SHEETSET updates the Framing BOM.");
        (layer, message)
    } else {
        let layer = counted_layer(s.doc()?, &level_totals(&bom_rows(s.doc()?)), name)?;
        let message = format!("{layer} has no stock size.");
        (layer, message)
    };
    if doc.stock_sizes != read_document(s.doc()?).map_err(other)?.stock_sizes {
        write_document(s.doc_mut()?, &doc).map_err(other)?;
    }
    s.echo(message.clone());
    Ok(json!({ "layer": layer, "size": size, "message": message }))
}

/// What `layer`, bought in `size`, needs over the set: `set` is its own item and its floor and roof items.
fn set_message(layer: &str, size: StockSize, set: &[SetOrder]) -> String {
    let mut out: Vec<String> = Vec::new();
    for o in set {
        if o.pieces > 0 {
            out.push(format!("{}: order {}.", o.item, o.text()));
        }
        if !o.missing.is_empty() {
            let of = if set.len() > 1 { format!(" for {}", o.item) } else { String::new() };
            out.push(format!("{} has no order number{of}.", o.missing.join(", ")));
        }
    }
    if set.iter().all(|o| o.pieces == 0) {
        out.insert(0, format!("{layer} is bought as {}.", size_text(size)));
    }
    format!("{} {NO_ALLOWANCE} BOMTABLE or SHEETSET updates the Framing BOM.", out.join(" "))
}

/// Which prompt STOCKSIZE has got to.
#[derive(Clone, Copy)]
enum Phase {
    Layer,
    Size,
    Width,
    Height(f64),
}

struct StockSizeM {
    phase: Phase,
    layer: String,
    current: Option<StockSize>,
}

impl StockSizeM {
    fn list(s: &mut Session) -> Result<()> {
        let rows: Vec<String> = layers(s.doc()?)?
            .into_iter()
            .map(|(layer, size)| match size {
                Some(size) => format!("{layer}  {}", size_text(size)),
                None => layer,
            })
            .collect();
        echo_numbered(s, &rows);
        Ok(())
    }

    /// The current sheet's width and height.
    fn sheet(&self) -> Option<(f64, f64)> {
        match self.current {
            Some(StockSize::Sheet { width_mm, height_mm }) => Some((width_mm, height_mm)),
            _ => None,
        }
    }

    /// Runs the command on the picked layer, echoing a refusal.
    fn run(&self, s: &mut Session, mut p: Value) -> Step {
        p["layer"] = json!(self.layer);
        if let Err(e) = stocksize(s, &p) {
            s.echo(e.to_string());
        }
        Step::Done
    }

    fn pick_layer(&mut self, s: &mut Session, text: &str) -> Result<Step> {
        if text.is_empty() {
            return Ok(Step::Cancel);
        }
        if text == "?" {
            Self::list(s)?;
            return Ok(Step::Continue);
        }
        let all = layers(s.doc()?)?;
        let names: Vec<&str> = all.iter().map(|(l, _)| l.as_str()).collect();
        if let Some((layer, size)) = pick_numbered(&names, text).and_then(|n| all.get(n)) {
            self.layer.clone_from(layer);
            self.current = *size;
            self.phase = Phase::Size;
        } else if let Err(e) = counted_layer(s.doc()?, &level_totals(&bom_rows(s.doc()?)), text) {
            s.echo(e.to_string());
        }
        Ok(Step::Continue)
    }
}

/// `text` as a positive number, or `default` when it is empty; echoes why not.
fn typed(s: &mut Session, text: &str, default: Option<f64>) -> Option<f64> {
    let x = if text.is_empty() { default } else { text.parse::<f64>().ok().filter(|x| x.is_finite() && *x > 0.0) };
    if x.is_none() {
        s.echo("Requires a positive number of mm");
    }
    x
}

impl Interactive for StockSizeM {
    fn name(&self) -> &'static str {
        CMD
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let (prompt, default) = match self.phase {
            Phase::Layer => (Prompt::new("Layer", Accept::TEXT), None),
            Phase::Size => (Prompt::new("Stock length", Accept::NUMBER).kw(&["Sheet", "Clear"]), self.current.map(size_text)),
            Phase::Width => (Prompt::new("Sheet width", Accept::NUMBER), self.sheet().map(|(w, _)| millimetres(w))),
            Phase::Height(_) => (Prompt::new("Sheet height", Accept::NUMBER), self.sheet().map(|(_, h)| millimetres(h))),
        };
        match default {
            Some(d) => prompt.default(d),
            None => prompt,
        }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        if layers(s.doc()?)?.is_empty() {
            s.echo("STOCKSIZE: the Framing BOM counts no layer yet; place an assembly plan that lays repeats or bands.");
            return Ok(Step::Done);
        }
        s.echo("STOCKSIZE: the size a layer is bought in, mm; the Framing BOM then says how many to order.");
        Self::list(s)?;
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let text = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => String::new(),
            Input::Text(t) | Input::Keyword(t) => t.trim().to_owned(),
            _ => return Ok(Step::Continue),
        };
        match self.phase {
            Phase::Layer => return self.pick_layer(s, &text),
            Phase::Size if text.is_empty() => return Ok(Step::Done),
            Phase::Size if ["s", "sheet"].contains(&text.to_ascii_lowercase().as_str()) => self.phase = Phase::Width,
            Phase::Size if ["c", "clear"].contains(&text.to_ascii_lowercase().as_str()) => return Ok(self.run(s, json!({ "clear": true }))),
            Phase::Size => {
                if let Some(x) = typed(s, &text, None) {
                    return Ok(self.run(s, json!({ "length": x })));
                }
            }
            Phase::Width => {
                if let Some(w) = typed(s, &text, self.sheet().map(|(w, _)| w)) {
                    self.phase = Phase::Height(w);
                }
            }
            Phase::Height(w) => {
                if let Some(h) = typed(s, &text, self.sheet().map(|(_, h)| h)) {
                    return Ok(self.run(s, json!({ "width": w, "height": h })));
                }
            }
        }
        Ok(Step::Continue)
    }
}

pub(crate) fn stocksize_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(StockSizeM { phase: Phase::Layer, layer: String::new(), current: None }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::tests::undo_len;
    use crate::bom::tests::{FLOOR_3000, floor_house, floor_section, new_handle, stud_room};
    use crate::bom::{DEFAULT_LAYOUT, bom_table, sized_bom_table, titled_table};
    use lamb_core::geometry::Point2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    const STICK: fn(f64) -> StockSize = |length_mm| StockSize::Stick { length_mm };
    const PLY: StockSize = StockSize::Sheet { width_mm: 1220.0, height_mm: 2440.0 };
    const AT: Point2 = Point2 { x: 0.0, y: 0.0 };

    fn row(level: &str, item: &str, count: usize, each_mm: f64, view: &str) -> BomRow {
        BomRow { level: level.into(), item: item.into(), count, each_mm, length_mm: 0.0, area_m2: 0.0, view: view.into(), plan: view == "Plan" }
    }

    fn band(level: &str, item: &str, length_mm: f64, area_m2: f64) -> BomRow {
        BomRow { length_mm, area_m2, ..row(level, item, 0, 0.0, "Plan") }
    }

    fn size(layer: &str, size: StockSize) -> StockSizeRecord {
        StockSizeRecord { layer: layer.into(), size }
    }

    fn texts(rows: &[BomRow], sizes: &[StockSizeRecord]) -> Vec<Vec<String>> {
        sized_bom_table(rows, sizes, AT).cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect()
    }

    /// The (level, item, order) of every data row.
    fn orders(rows: &[BomRow], sizes: &[StockSizeRecord]) -> Vec<(String, String, String)> {
        texts(rows, sizes)[2..].iter().map(|r| (r[0].clone(), r[1].clone(), r[6].clone())).collect()
    }

    fn own(all: &[(&str, &str, &str)]) -> Vec<(String, String, String)> {
        all.iter().map(|(a, b, c)| ((*a).to_owned(), (*b).to_owned(), (*c).to_owned())).collect()
    }

    #[test]
    fn members_are_cut_whole_from_sticks() {
        let studs = row("L", "STUD", 50, 2440.0, "Plan");
        assert_eq!(order(STICK(5000.0), &studs), Order::Pieces(25));
        assert_eq!(order(STICK(4880.0), &studs), Order::Pieces(25), "an exact fit");
        assert_eq!(order(STICK(2440.0), &studs), Order::Pieces(50));
        assert_eq!(order(STICK(2440.0), &BomRow { each_mm: 2_440.000_000_1, ..studs.clone() }), Order::Pieces(50), "rounding loses no fit");
        assert_eq!(order(STICK(2400.0), &studs), Order::TooLong);
        assert_eq!(Order::TooLong.text(STICK(2400.0)), "longer than 2.40 m");
        assert_eq!(order(STICK(5000.0), &row("L", "STUD", 51, 2440.0, "Plan")), Order::Pieces(26));
        assert_eq!(order(STICK(5000.0), &row("L", "STUD", 50, 0.0, "Plan")), Order::Unknown, "no Each");
    }

    #[test]
    fn bands_order_by_length_or_area_and_a_layer_with_both_by_the_size_s_kind() {
        assert_eq!(order(STICK(3660.0), &band("L", "PLATE", 12_400.0, 0.0)), Order::Pieces(4));
        assert_eq!(order(STICK(3100.0), &band("L", "PLATE", 12_400.000_001, 0.0)), Order::Pieces(4), "an exact fit");
        assert_eq!(order(PLY, &band("L", "PLY", 33_000.0, 90.0)), Order::Pieces(31));
        assert_eq!(order(PLY, &band("L", "PLY", 1.0, 2.0 * 1.22 * 2.44)), Order::Pieces(2), "an exact fit");
        assert_eq!(order(PLY, &band("L", "PLY", 33_000.0, 0.0)), Order::Unknown, "no area");
        assert_eq!(Order::Pieces(31).text(PLY), "31 × 1220×2440");
        let both = BomRow { count: 10, each_mm: 2440.0, ..band("L", "MIXED", 33_000.0, 90.0) };
        assert_eq!(order(STICK(2440.0), &both), Order::Pieces(10));
        assert_eq!(order(PLY, &both), Order::Pieces(31));
        assert_eq!(order(PLY, &row("L", "STUD", 10, 2440.0, "Plan")), Order::Nothing);
    }

    #[test]
    fn a_level_s_order_stands_once_and_the_set_total_sums_the_levels() {
        let rows = [
            row("Level 1", "STUD", 50, 2440.0, "Plan"),
            row("Level 1", "STUD", 6, 2440.0, "A-A"),
            band("Level 1", "PLY", 33_000.0, 90.0),
            row("Level 2", "STUD", 7, 2440.0, "Plan"),
        ];
        let sizes = [size("stud", STICK(5000.0)), size("PLY", PLY), size("GONE", PLY)];
        let want = own(&[
            ("Level 1", "STUD", ""),
            ("Level 1", "STUD", ""),
            ("Level 1", "PLY", "31 × 1220×2440"),
            ("Level 1 total", "STUD", "25 × 5.00 m"),
            ("Level 2", "STUD", "4 × 5.00 m"),
            ("Set total", "STUD", "29 × 5.00 m"),
            ("Set total", "PLY", "31 × 1220×2440"),
        ]);
        assert_eq!(orders(&rows, &sizes), want);
        let all = texts(&rows, &sizes);
        assert_eq!(all[1], ["Level", "Item", "Count", "Each", "Length", "Area", "Order", "View"]);
        assert!(all.iter().all(|r| r.len() == 8), "{all:?}");
        assert_eq!(all[7], ["Set total", "STUD", "", "", "", "", "29 × 5.00 m", ""]);
        // A size on a layer nothing counts adds no column.
        assert_eq!(sized_bom_table(&rows, &[size("GONE", PLY)], AT), bom_table(&rows, AT));
    }

    #[test]
    fn a_level_with_no_number_makes_the_set_total_a_minimum() {
        let rows = [row("Level 1", "STUD", 50, 2440.0, "Plan"), row("Level 2", "STUD", 7, 5200.0, "Plan")];
        let got = orders(&rows, &[size("STUD", STICK(5000.0))]);
        assert_eq!(got[1..], own(&[("Level 2", "STUD", "longer than 5.00 m"), ("Set total", "STUD", "25+ × 5.00 m")]));
        let got = orders(&rows[1..], &[size("STUD", STICK(5000.0))]);
        assert_eq!(got[1..], own(&[("Set total", "STUD", "")]));
    }

    fn table(s: &Session) -> T<Vec<Vec<String>>> {
        let t = titled_table(s.doc()?, DEFAULT_LAYOUT, crate::bom::BOM_TITLE).ok_or("no BOM")?;
        Ok(t.cells.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect())
    }

    #[test]
    fn the_command_keeps_one_size_a_layer_and_clearing_the_last_brings_the_table_back() -> R {
        let (mut s, _plan) = stud_room()?;
        assert!(!serde_json::to_string(s.doc()?.ext.get("LAMB").ok_or("no LAMB")?)?.contains("stockSizes"), "no new key");
        s.execute("bomtable", &json!({}))?;
        let before = table(&s)?;
        let n = undo_len(&s)?;
        // 16.4 m of cladding: six 3 m lengths.
        let r = s.execute(CMD, &json!({ "layer": "clad", "length": 3000 }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!((r["layer"].as_str(), &r["size"]), (Some("CLAD"), &json!({ "lengthMm": 3000.0 })), "{r}");
        let said = r["message"].as_str().unwrap_or_default();
        assert!(said.starts_with("CLAD: order 6 × 3.00 m.") && said.contains(NO_ALLOWANCE), "{said}");
        let r = s.execute("bomtable", &json!({}))?;
        let clad = r["totals"].as_array().and_then(|t| t.iter().find(|t| t["item"] == "CLAD")).ok_or("no CLAD")?;
        assert_eq!(clad["order"], json!({ "pieces": 6, "lengthMm": 3000.0 }));
        let stud = r["totals"].as_array().and_then(|t| t.iter().find(|t| t["item"] == "STUD")).ok_or("no STUD")?;
        assert!(stud["order"].is_null(), "{stud}");
        assert_eq!(table(&s)?.last().map(|r| r[6].clone()).as_deref(), Some("6 × 3.00 m"));

        // Another size replaces it, and SHEETSET brings the table along.
        s.execute(CMD, &json!({ "layer": "CLAD", "length": 6000 }))?;
        assert_eq!(read_document(s.doc()?)?.stock_sizes, [size("CLAD", STICK(6000.0))]);
        s.execute("sheetset", &json!({}))?;
        assert_eq!(table(&s)?.last().map(|r| r[6].clone()).as_deref(), Some("3 × 6.00 m"));

        s.execute(CMD, &json!({ "layer": "CLAD", "clear": true }))?;
        assert!(read_document(s.doc()?)?.stock_sizes.is_empty());
        s.execute("sheetset", &json!({}))?;
        assert_eq!(table(&s)?, before);
        Ok(())
    }

    #[test]
    fn a_layer_on_walls_and_floor_has_one_size_and_an_order_for_each() -> R {
        let (mut s, ground, fd) = floor_house()?;
        // A wall detail with an OSB band, tagged on the ground floor's walls.
        let wd = s.execute("newdetail", &json!({ "name": "WD" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": wd }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let r = new_handle(&mut s, "line", json!({ "points": [[0, 0], [1000, 0]] }))?;
        s.execute("detailref", &json!({ "handle": r, "kind": "exterior_face" }))?;
        s.execute("layer.current", &json!({ "name": "OSB" }))?;
        s.execute("line", &json!({ "points": [[0, 200], [1000, 200]] }))?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        s.execute("detailtag", &json!({ "detailViewId": wd, "tip": {"x": 5000, "y": 0}, "bubble": {"x": 5000, "y": -1000} }))?;
        let sheet = [size("OSB", PLY)];
        let walls = bom_rows(s.doc()?);
        let osb = walls.iter().find(|r| r.item == "OSB").ok_or("no wall OSB")?;
        assert!(osb.plan && osb.area_m2 > 80.0, "{walls:?}");
        let before = orders(&walls, &sheet);

        floor_section(&mut s, ground, "A-A", Some(fd), &[FLOOR_3000])?;
        let rows = bom_rows(s.doc()?);
        assert_eq!(rows.iter().filter(|r| r.plan).collect::<Vec<_>>(), walls.iter().collect::<Vec<_>>());
        let after = orders(&rows, &sheet);
        assert_eq!(after.iter().filter(|o| o.1 == "OSB").collect::<Vec<_>>(), before.iter().filter(|o| o.1 == "OSB").collect::<Vec<_>>());
        // 80 m² in sheets of 2.9768.
        let floor: Vec<_> = after.into_iter().filter(|o| o.1 == "OSB (floor)").collect();
        assert_eq!(floor, own(&[("Level 1", "OSB (floor)", "27 × 1220×2440"), ("Set total", "OSB (floor)", "27 × 1220×2440")]));

        let listed: Vec<String> = layers(s.doc()?)?.into_iter().map(|(l, _)| l).collect();
        assert_eq!(listed.iter().filter(|l| l.starts_with("OSB")).collect::<Vec<_>>(), ["OSB"], "{listed:?}");
        assert!(listed.iter().any(|l| l == "GYP") && !listed.iter().any(|l| l.ends_with(FLOOR_ITEM)), "{listed:?}");
        let r = s.execute(CMD, &json!({ "layer": "osb", "width": 1220, "height": 2440 }))?;
        let said = r["message"].as_str().unwrap_or_default();
        assert!(said.starts_with("OSB: order ") && said.contains(" OSB (floor): order 27 × 1220×2440. No waste"), "{said}");
        // A layer only on the floor takes a size, by the item's name too.
        let r = s.execute(CMD, &json!({ "layer": "GYP (floor)", "width": 1220, "height": 2440 }))?;
        assert_eq!(r["layer"], "GYP");
        assert!(r["message"].as_str().is_some_and(|m| m.starts_with("GYP (floor): order 27 × ")), "{r}");
        assert_eq!(read_document(s.doc()?)?.stock_sizes, [size("OSB", PLY), size("GYP", PLY)]);
        let r = s.execute(CMD, &json!({ "layer": "GYP", "length": 3000 }))?;
        assert!(r["message"].as_str().is_some_and(|m| m.starts_with("GYP is bought as 3.00 m. No waste")), "{r}");
        Ok(())
    }

    #[test]
    fn what_the_bom_does_not_count_and_half_a_size_are_refused() -> R {
        let (mut s, _plan) = stud_room()?;
        let n = undo_len(&s)?;
        let e = s.execute(CMD, &json!({ "layer": "ROOF", "length": 3000 })).err().ok_or("took ROOF")?.to_string();
        assert!(e.contains("CLAD") && e.contains("STUD"), "{e}");
        for p in [
            json!({ "layer": "STUD" }),
            json!({ "layer": "STUD", "length": 0 }),
            json!({ "layer": "STUD", "length": "3 m" }),
            json!({ "layer": "STUD", "width": 1220 }),
            json!({ "layer": "STUD", "length": 3000, "clear": true }),
            json!({ "length": 3000 }),
        ] {
            assert!(s.execute(CMD, &p).is_err(), "{p}");
        }
        assert_eq!(undo_len(&s)?, n);
        // A placed detail's item is refused by name.
        let totals = [row("L", "D1 (corner)", 4, 0.0, "Plan"), row("L", "STUD", 4, 0.0, "Plan")];
        let e = counted_layer(s.doc()?, &totals, "d1 (corner)").err().ok_or("took a detail")?.to_string();
        assert!(e.contains("placed detail"), "{e}");
        let e = counted_layer(s.doc()?, &totals, "X").err().ok_or("took X")?.to_string();
        assert!(e.ends_with("it counts STUD"), "{e}");
        Ok(())
    }

    #[test]
    fn sizes_survive_a_dxf_round_trip() -> R {
        let (mut s, _plan) = stud_room()?;
        s.execute(CMD, &json!({ "layer": "CLAD", "width": 1220, "height": 2440 }))?;
        s.execute(CMD, &json!({ "layer": "STUD", "length": 3660 }))?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.stock_sizes, [size("CLAD", PLY), size("STUD", STICK(3660.0))]);
        Ok(())
    }

    fn prompt(s: &Session) -> Option<String> {
        s.current_prompt().map(|p| p.display())
    }

    #[test]
    fn the_prompts_take_a_number_from_the_list_then_a_length_a_sheet_or_clear() -> R {
        let (mut s, _plan) = stud_room()?;
        let say = |s: &mut Session, t: &str| s.input(Input::Text(t.into())).map(|_| ());
        s.start(CMD)?;
        assert!(s.log.iter().any(|l| l == "1  CLAD"), "{:?}", s.log);
        assert_eq!(prompt(&s).as_deref(), Some("Layer:"));
        say(&mut s, "ROOF")?;
        assert_eq!(prompt(&s).as_deref(), Some("Layer:"), "refused and asked again");
        say(&mut s, "1")?;
        assert_eq!(prompt(&s).as_deref(), Some("Stock length or [Sheet/Clear]:"));
        say(&mut s, "S")?;
        assert_eq!(prompt(&s).as_deref(), Some("Sheet width:"));
        say(&mut s, "1220")?;
        say(&mut s, "2440")?;
        assert!(s.current_prompt().is_none());
        assert_eq!(read_document(s.doc()?)?.stock_sizes, [size("CLAD", PLY)]);

        s.start(CMD)?;
        say(&mut s, "clad")?;
        assert_eq!(prompt(&s).as_deref(), Some("Stock length or [Sheet/Clear] <1220×2440>:"));
        say(&mut s, "-5")?;
        assert_eq!(prompt(&s).as_deref(), Some("Stock length or [Sheet/Clear] <1220×2440>:"));
        s.input(Input::Enter)?;
        assert_eq!(read_document(s.doc()?)?.stock_sizes, [size("CLAD", PLY)], "Enter keeps it");

        s.start(CMD)?;
        say(&mut s, "clad")?;
        say(&mut s, "C")?;
        assert!(read_document(s.doc()?)?.stock_sizes.is_empty());
        Ok(())
    }
}
