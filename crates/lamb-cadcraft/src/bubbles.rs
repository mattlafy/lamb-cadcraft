//! Detail-tag bubbles (LAMB's `docs/07-architecture/cadcraft-integration.md` §9, LAMB T395): a
//! detail tag is a leader ([`crate::detailtags`]) plus a bubble — an `Insert` of the shared block
//! [`BUBBLE_BLOCK`] whose circle the leader's last vertex touches, on the leader's layer, with a `DETAIL` attribute
//! holding the detail view's name (`?` when that view is gone) and a `SHEET` attribute naming the
//! sheet that shows the detail (`<n>/<layout>`, [`crate::sheets::sheet_refs`]; empty when none).
//! DXF/DWG see an ordinary callout.
//!
//! A callout-box tag (LAMB T594, a tagged `LwPolyline` with an anchor) gets the same bubble, with
//! no leader, its circle through the box's upper-right corner (the vertex with the largest
//! `x + y`) and outside the box (LAMB T684). The box always drives: a box's bubble moved on its own
//! goes back to the corner, and MOVE/COPY/ROTATE of the box carry it.
//!
//! A tag leader and its bubble are the two members of one unnamed, selectable group
//! ([`GROUP_DESCRIPTION`], LAMB T509), so picking either selects both and MOVE/COPY/ERASE act on
//! the pair. The group is the bubble's identity: [`bubble_observer`] reconciles every plan and
//! section view's bubbles with its tag leaders after every command, updating a leader's bubble in
//! place (same handle), and writes the drawing back only when something changed, so the bubble
//! change lands in the command's own undo step. A bubble moved on its own (its grip) drags the
//! leader's end with it; a leader's end moved on its own carries the bubble ([`middle_wanted`]).
//! The leader stops at the circle, its last segment aimed at the bubble's middle ([`end_on_circle`],
//! LAMB T848); a last segment too short to reach out of the circle ends on the middle. The
//! bubble's attributes have Lock position set, so they have no grips: the text can't be dragged
//! off the bubble. A detail name of one word and up to four characters stands inside the circle, a
//! longer one above it, and text wider than the circle there is narrowed (LAMB T824). A name above the
//! circle that its own leader would cross stands below it, right or left of it instead, the first the
//! leader leaves clear ([`Label::detail`], LAMB T836).
//!
//! A bubble is the same size on paper at any scale (LAMB T644): the block and the lengths here are
//! their values at 1:50, the `Insert` takes the uniform scale of its view's
//! [`crate::sheets::view_scale`] over 50, and its attributes, which hold world positions, take
//! that scale's heights and offsets. At a new scale the middle stays and the leader's end moves to
//! the new circle.

use std::sync::Arc;

use cadcraft_doc::{
    Attrib, AttribModes, Block, Circle, Common, Drawing, Entity, EntityKind, Group, HAlign, Handle, Insert, Leader, Line, Lineweight, LwPolyline,
    Space, Text, VAlign,
};
use cadcraft_engine::Session;
use cadcraft_fonts::{TextFont, text_width};
use cadcraft_geom::{Vec2, Vec3};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{AnyView, Id, LineRole};

use crate::annotations::{CLEAR_MM, circle_width_factor, fits_inside, text_font};
use crate::clearance::Turned;
use crate::schema::{read_document, read_entity_data, view_block_name};
use crate::sheets::{sheet_refs, view_scale};
use crate::sheetset::role_lineweight;

/// The scale the bubble's lengths are the values at.
const BASE_SCALE: f64 = 50.0;
/// The bubble block's name; one definition per drawing.
pub const BUBBLE_BLOCK: &str = "LAMB_DTAG";
/// The bubble circle's radius.
pub const BUBBLE_RADIUS_MM: f64 = 250.0;
/// The description of the unnamed group holding a tag leader and its bubble.
pub const GROUP_DESCRIPTION: &str = "LAMB detail tag";
/// The bubble attributes' text height.
pub const BUBBLE_TEXT_MM: f64 = 120.0;
/// The middle of `DETAIL` is this far above the bubble's line and the middle of `SHEET` this far below.
const TEXT_OFFSET_MM: f64 = 100.0;
/// The middle of a `DETAIL` too long for the bubble, half its height clear of the circle's top.
const ABOVE_OFFSET_MM: f64 = BUBBLE_RADIUS_MM + BUBBLE_TEXT_MM;

/// One attribute a bubble wants: its value, how far its middle is right of the bubble's middle and above
/// the bubble's line at 1:50, and its width factor.
#[derive(Clone, Debug, PartialEq)]
struct Label {
    value: String,
    dx: f64,
    dy: f64,
    width_factor: f64,
}

impl Label {
    /// `value` inside the circle with its middle `dy` above the line, narrowed to fit.
    fn inside(font: &TextFont, value: String, dy: f64) -> Label {
        let width_factor = circle_width_factor(font, &value, BUBBLE_TEXT_MM, BUBBLE_RADIUS_MM, dy.abs() + BUBBLE_TEXT_MM / 2.0);
        Label { value, dx: 0.0, dy, width_factor }
    }

    /// `DETAIL`: inside, above the line, when it is short enough ([`fits_inside`]), else the first of above,
    /// below, right and left of the circle that `leader`, the tag's own at 1:50 from the bubble's middle, stays
    /// [`CLEAR_MM`] away from; above when it crosses them all.
    fn detail(font: &TextFont, name: String, leader: &[Vec2]) -> Label {
        if fits_inside(&name) {
            return Label::inside(font, name, TEXT_OFFSET_MM);
        }
        let half = Vec2::new(text_width(font, &name, BUBBLE_TEXT_MM, 1.0) / 2.0, BUBBLE_TEXT_MM / 2.0);
        let aside = BUBBLE_RADIUS_MM + CLEAR_MM + half.x;
        let clear = |at: &Vec2| {
            let name = Turned { middle: *at, axis: Vec2::X, half };
            !leader.iter().zip(leader.iter().skip(1)).any(|(a, b)| name.crossed(*a, *b, CLEAR_MM))
        };
        let above = Vec2::new(0.0, ABOVE_OFFSET_MM);
        let places = [above, Vec2::new(0.0, -ABOVE_OFFSET_MM), Vec2::new(aside, 0.0), Vec2::new(-aside, 0.0)];
        let at = places.into_iter().find(clear).unwrap_or(above);
        Label { value: name, dx: at.x, dy: at.y, width_factor: 1.0 }
    }

    /// `SHEET`: inside, below the line.
    fn sheet(font: &TextFont, sheet: String) -> Label {
        Label::inside(font, sheet, -TEXT_OFFSET_MM)
    }
}

/// One bubble a tag leader wants: where, on which layer, its two attributes, and what its
/// lengths are multiplied by.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    at: Vec3,
    layer: String,
    detail: Label,
    sheet: Label,
    k: f64,
}

fn near(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).hypot(a.y - b.y) <= TOLERANCE.coincidence_mm
}

/// Where a leader coming from `prev` to a bubble with its middle at `middle` ends: on the circle of
/// radius `r`, or on the middle when `prev` is not outside the circle. [`middle_past`] is its inverse.
fn end_on_circle(prev: Vec3, middle: Vec3, r: f64) -> Vec3 {
    let (dx, dy) = (prev.x - middle.x, prev.y - middle.y);
    let len = dx.hypot(dy);
    if len <= r + TOLERANCE.coincidence_mm {
        return middle;
    }
    Vec3::new(middle.x + dx / len * r, middle.y + dy / len * r, middle.z)
}

/// The middle of the bubble of radius `r` that a leader's last segment `prev`–`end` stops at.
fn middle_past(prev: Vec3, end: Vec3, r: f64) -> Vec3 {
    let (dx, dy) = (end.x - prev.x, end.y - prev.y);
    let len = dx.hypot(dy);
    if len <= TOLERANCE.coincidence_mm {
        return end;
    }
    Vec3::new(end.x + dx / len * r, end.y + dy / len * r, end.z)
}

/// The middle a leader's bubble wants: `now` is where the bubble is (`None` when it is gone), `was`
/// the leader's end and its bubble's middle before the command. The bubble stays where it is unless
/// the leader's end moved without it.
fn middle_wanted(prev: Vec3, end: Vec3, r: f64, now: Option<Vec3>, was: Option<(Vec3, Vec3)>) -> Vec3 {
    let end_moved = was.is_some_and(|(e, _)| !near(e, end));
    if let Some(now) = now {
        let together = was.is_some_and(|(e, b)| near(now, Vec3::new(b.x + end.x - e.x, b.y + end.y - e.y, b.z)));
        if !end_moved || together || near(now, end) || near(end_on_circle(prev, now, r), end) {
            return now;
        }
    }
    match was {
        Some((_, b)) if !end_moved => b,
        // The leader ended on the middle: too short to trim, or an old drawing's.
        Some((e, b)) if near(e, b) => end,
        _ => middle_past(prev, end, r),
    }
}

fn same_size(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn attrib(tag: &str, at: Vec3, label: &Label, k: f64) -> Attrib {
    let p = Vec3::new(at.x + label.dx * k, at.y + label.dy * k, at.z);
    Attrib {
        tag: tag.into(),
        text: Text {
            insert: p,
            align_pt: Some(p),
            height: BUBBLE_TEXT_MM * k,
            value: label.value.clone(),
            rotation: 0.0,
            width_factor: label.width_factor,
            oblique: 0.0,
            style: "Standard".into(),
            halign: HAlign::Center,
            valign: VAlign::Middle,
            backwards: false,
            upside_down: false,
        },
        invisible: false,
        constant: false,
        prompt: String::new(),
        props: Default::default(),
        multiline: None,
        modes: AttribModes { lock_position: true, ..AttribModes::default() },
    }
}

/// A bubble [`Insert`] of [`BUBBLE_BLOCK`] at `at`, its lengths × `k`, with `DETAIL` and `SHEET`
/// attributes `detail` and `sheet`, laid out for `font` with no leader. (Its layer is the entity's, not the insert's.)
pub(crate) fn bubble_insert(font: &TextFont, at: Vec3, detail: &str, sheet: &str, k: f64) -> Insert {
    insert_of(&Wanted { at, layer: String::new(), detail: Label::detail(font, detail.into(), &[]), sheet: Label::sheet(font, sheet.into()), k })
}

fn insert_of(w: &Wanted) -> Insert {
    Insert {
        clip: None,
        block: BUBBLE_BLOCK.into(),
        insert: w.at,
        scale: Vec3::new(w.k, w.k, w.k),
        rotation: 0.0,
        attribs: vec![attrib("DETAIL", w.at, &w.detail, w.k), attrib("SHEET", w.at, &w.sheet, w.k)],
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
    }
}

/// Adds a new tag's two-vertex `leader`, its last vertex the bubble's middle, to `view`'s block with
/// its bubble there, and stops it at the circle. [`bubble_observer`] groups the two and fills in the sheet.
pub(crate) fn add_tag(d: &mut Drawing, view: Id, common: Common, mut leader: Leader, detail: &str) -> Result<Handle, String> {
    let doc = read_document(d).map_err(|e| e.to_string())?;
    let k = view_scale(d, &doc, view) / BASE_SCALE;
    let space = Space::Block(view_block_name(view));
    let [prev, end] = leader.vertices.as_mut_slice() else { return Err("a tag's leader has two vertices".into()) };
    let middle = *end;
    *end = end_on_circle(*prev, middle, BUBBLE_RADIUS_MM * k);
    let bubble = bubble_insert(&text_font(d), middle, detail, "", k);
    let layer = common.layer.clone();
    let h = d.add(&space, common, EntityKind::Leader(leader)).map_err(|e| e.to_string())?;
    ensure_block(d)?;
    d.add(&space, Common { layer, ..Common::default() }, EntityKind::Insert(bubble)).map_err(|e| e.to_string())?;
    Ok(h)
}

#[cfg(test)]
fn attrib_value<'a>(i: &'a Insert, tag: &str) -> Option<&'a str> {
    i.attribs.iter().find(|a| a.tag.eq_ignore_ascii_case(tag)).map(|a| a.text.value.as_str())
}

/// Whether attribute `tag` of `i` is `label`, at the height, position and width `w` wants.
fn attrib_fits(i: &Insert, tag: &str, label: &Label, w: &Wanted) -> bool {
    i.attribs.iter().find(|a| a.tag.eq_ignore_ascii_case(tag)).is_some_and(|a| {
        a.text.value == label.value
            && a.text.valign == VAlign::Middle
            && same_size(a.text.height, BUBBLE_TEXT_MM * w.k)
            && same_size(a.text.width_factor, label.width_factor)
            && near(a.text.align_pt.unwrap_or(a.text.insert), Vec3::new(w.at.x + label.dx * w.k, w.at.y + label.dy * w.k, w.at.z))
    })
}

/// Whether `e` is the bubble `w` wants, exactly.
fn matches(e: &Entity, i: &Insert, w: &Wanted) -> bool {
    e.common.layer == w.layer
        && near(i.insert, w.at)
        && [i.scale.x, i.scale.y, i.scale.z].iter().all(|s| same_size(*s, w.k))
        && attrib_fits(i, "DETAIL", &w.detail, w)
        && attrib_fits(i, "SHEET", &w.sheet, w)
        && i.attribs.len() == 2
        && i.attribs.iter().all(|a| a.modes.lock_position)
}

/// The lineweight of the bubble's circle and line: SHEETSET's for annotation (LAMB T832).
fn bubble_weight() -> Lineweight {
    role_lineweight(LineRole::Annotation).unwrap_or(Lineweight::ByLayer)
}

/// Whether `d`'s bubble block is an old drawing's, with an entity that has no lineweight.
fn block_unweighted(d: &Drawing) -> bool {
    d.block(BUBBLE_BLOCK).is_some_and(|b| b.entities.iter().any(|e| e.common.lineweight == Lineweight::ByLayer))
}

/// The block definition: a circle and a horizontal line across it, on layer `0`, in
/// [`bubble_weight`]. An existing one only has its ByLayer entities given that weight.
fn ensure_block(d: &mut Drawing) -> Result<(), String> {
    if let Some(block) = d.blocks.get_mut(BUBBLE_BLOCK) {
        let unweighted: Vec<Handle> = block.entities.iter().filter(|e| e.common.lineweight == Lineweight::ByLayer).map(|e| e.handle).collect();
        if !unweighted.is_empty() {
            let entities = &mut Arc::make_mut(block).entities;
            for h in unweighted {
                entities.modify(h, |e| e.common.lineweight = bubble_weight());
            }
        }
        return Ok(());
    }
    d.blocks.insert(BUBBLE_BLOCK.into(), Arc::new(Block::new(BUBBLE_BLOCK)));
    let space = Space::Block(BUBBLE_BLOCK.into());
    let common = || Common { layer: "0".into(), lineweight: bubble_weight(), ..Common::default() };
    let r = BUBBLE_RADIUS_MM;
    d.add(&space, common(), EntityKind::Circle(Circle { center: Vec3::ZERO, radius: r })).map_err(|e| e.to_string())?;
    d.add(&space, common(), EntityKind::Line(Line { a: Vec3::new(-r, 0.0, 0.0), b: Vec3::new(r, 0.0, 0.0) })).map_err(|e| e.to_string())?;
    Ok(())
}

/// Whether `g` is a tag leader's group (made by this module).
fn is_tag_group(g: &Group) -> bool {
    g.name.starts_with('*') && g.description == GROUP_DESCRIPTION
}

/// The first free unnamed group name, `*A1`, `*A2`… (the engine's scheme).
fn next_unnamed(groups: &[Group]) -> String {
    let used: std::collections::HashSet<String> = groups.iter().map(|g| g.name.to_ascii_uppercase()).collect();
    (1..=groups.len() + 1).map(|n| format!("*A{n}")).find(|n| !used.contains(n)).unwrap_or_else(|| format!("*A{}", groups.len() + 1))
}

/// A tag leader's bubble: one already in the view block, or the `k`-th one [`apply`] adds there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bubble {
    Kept(Handle),
    Added(usize),
}

/// One view block's changes.
#[derive(Debug, Default)]
struct BlockPlan {
    block: String,
    remove: Vec<Handle>,
    /// Bubbles rewritten in place.
    update: Vec<(Handle, Wanted)>,
    add: Vec<Wanted>,
    /// Leaders whose last vertex moves to their bubble's circle.
    leader_ends: Vec<(Handle, Vec3)>,
}

impl BlockPlan {
    fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.update.is_empty() && self.add.is_empty() && self.leader_ends.is_empty()
    }
}

/// Every plan view block's changes, plus each tag leader's (block index, leader, bubble) — the
/// pairs the tag groups must hold — and whether the groups need rewriting.
#[derive(Debug, Default)]
struct Plan {
    blocks: Vec<BlockPlan>,
    pairs: Vec<(usize, Handle, Bubble)>,
    groups_dirty: bool,
    /// The bubble block is an old drawing's ([`block_unweighted`]).
    unweighted: bool,
}

impl Plan {
    fn is_empty(&self) -> bool {
        !self.groups_dirty && !self.unweighted && self.blocks.iter().all(BlockPlan::is_empty)
    }
}

fn insert_at(d: &Drawing, h: Handle) -> Option<Vec3> {
    match &d.entity(h)?.kind {
        EntityKind::Insert(i) => Some(i.insert),
        _ => None,
    }
}

fn leader_end(d: &Drawing, h: Handle) -> Option<Vec3> {
    match &d.entity(h)?.kind {
        EntityKind::Leader(l) => l.vertices.last().copied(),
        _ => None,
    }
}

/// The bubble in `h`'s tag group.
fn grouped_bubble(d: &Drawing, h: Handle) -> Option<Handle> {
    let mut members = d.groups.iter().filter(|g| is_tag_group(g) && g.members.contains(&h)).flat_map(|g| g.members.iter().copied());
    members.find(|m| *m != h && d.entity(*m).is_some_and(|e| is_bubble(e)))
}

/// The middle of tag leader `h`'s bubble in `view`: the one in its group, else (a new tag not grouped yet)
/// one whose circle the leader's end touches. `None` while it has neither.
pub(crate) fn bubble_middle(d: &Drawing, view: Id, h: Handle) -> Option<Vec3> {
    if let Some(b) = grouped_bubble(d, h) {
        return insert_at(d, b);
    }
    let EntityKind::Leader(l) = &d.entity(h)?.kind else { return None };
    let [.., prev, end] = l.vertices.as_slice() else { return None };
    d.block(&view_block_name(view))?.entities.iter().filter(|e| is_bubble(e)).find_map(|e| match &e.kind {
        EntityKind::Insert(i) if near(end_on_circle(*prev, i.insert, BUBBLE_RADIUS_MM * i.scale.x), *end) => Some(i.insert),
        _ => None,
    })
}

/// Where a callout box's bubble goes: its circle passes through the box's upper-right corner
/// (the vertex with the largest `x + y`), outside the box, for a bubble scaled by `k`.
fn box_bubble_at(pl: &LwPolyline, k: f64) -> Option<Vec3> {
    let c = pl.vertices.iter().map(|v| v.p).max_by(|a, b| (a.x + a.y).total_cmp(&(b.x + b.y)))?;
    let off = BUBBLE_RADIUS_MM * k / std::f64::consts::SQRT_2;
    Some(Vec3::new(c.x + off, c.y + off, pl.elevation))
}

fn is_bubble(e: &Entity) -> bool {
    matches!(&e.kind, EntityKind::Insert(i) if i.block.eq_ignore_ascii_case(BUBBLE_BLOCK))
}

/// The changes that make every plan and section view's bubbles and tag groups equal what its tag
/// leaders want. `before` (the drawing before the command) decides who drives ([`middle_wanted`]): a
/// leader's end that moved without its bubble carries the bubble; otherwise the bubble's middle
/// stays and the leader's end goes to its circle.
fn plan(d: &Drawing, before: Option<&Drawing>) -> Result<Plan, String> {
    let doc = read_document(d).map_err(|e| e.to_string())?;
    let name_of = |id| doc.views.iter().find(|v| matches!(v, AnyView::Detail(_)) && v.id() == id).map(|v| v.name().to_owned());
    let blocks: Vec<(Id, String)> = doc.views.iter().map(|v| (v.id(), view_block_name(v.id()))).collect();
    let refs = sheet_refs(d, &blocks);
    let sheet_of = |id: Id| refs.iter().find(|(v, _, _)| *v == id).map_or_else(String::new, |(_, n, l)| format!("{n}/{l}"));
    let font = text_font(d);
    let grouped = |h: Handle| d.groups.iter().any(|g| is_tag_group(g) && g.members.contains(&h));
    let mut out = Plan { unweighted: block_unweighted(d), ..Plan::default() };
    // Each plan and section view block is reconciled on its own.
    for v in doc.views.iter().filter(|v| matches!(v, AnyView::Plan(_) | AnyView::Vertical(_))) {
        let block_name = view_block_name(v.id());
        let Some(block) = d.block(&block_name) else { continue };
        let bi = out.blocks.len();
        let k = view_scale(d, &doc, v.id()) / BASE_SCALE;
        let mut bp = BlockPlan { block: block_name, ..BlockPlan::default() };
        let mut claimed: Vec<Handle> = Vec::new();
        for e in block.entities.iter() {
            if !matches!(e.kind, EntityKind::Leader(_) | EntityKind::LwPolyline(_)) {
                continue;
            }
            let Some(tag) = read_entity_data(&e.common).map_err(|e| e.to_string())?.detail_tag else { continue };
            // A callout box's bubble is on its upper-right corner; a leader's is past its last vertex.
            let r = BUBBLE_RADIUS_MM * k;
            let (ends, corner) = match &e.kind {
                EntityKind::Leader(l) => match l.vertices.as_slice() {
                    [.., prev, end] => (Some((*prev, *end)), *end),
                    [end] => (Some((*end, *end)), *end),
                    [] => continue,
                },
                EntityKind::LwPolyline(pl) if tag.anchor.is_some() => match box_bubble_at(pl, k) {
                    Some(v) => (None, v),
                    None => continue,
                },
                _ => continue,
            };
            let was = before.and_then(|b| Some((leader_end(b, e.handle)?, insert_at(b, grouped_bubble(b, e.handle)?)?)));
            let middle = |now: Option<Vec3>| ends.map_or(corner, |(prev, end)| middle_wanted(prev, end, r, now, was));
            // The leader's end for a bubble at `at`, when it is not there yet.
            let new_end = |at: Vec3| ends.map(|(prev, end)| (end_on_circle(prev, at, r), end)).filter(|(to, end)| !near(*to, *end)).map(|(to, _)| to);
            // The leader as it will run: its last vertex on the bubble's circle.
            let run_to = |at: Vec3| -> Vec<Vec2> {
                let (EntityKind::Leader(l), Some((prev, _))) = (&e.kind, ends) else { return Vec::new() };
                let before_end = l.vertices.iter().copied().take(l.vertices.len().saturating_sub(1));
                before_end.chain([end_on_circle(prev, at, r)]).map(|p| (p.xy() - at.xy()) * (1.0 / k)).collect()
            };
            let wanted_at = |at: Vec3| Wanted {
                at,
                layer: e.common.layer.clone(),
                detail: Label::detail(&font, name_of(tag.detail_view_id).unwrap_or_else(|| "?".into()), &run_to(at)),
                sheet: Label::sheet(&font, sheet_of(tag.detail_view_id)),
                k,
            };
            let mine = d
                .groups
                .iter()
                .filter(|g| is_tag_group(g) && g.members.contains(&e.handle))
                .flat_map(|g| g.members.iter().copied())
                .find(|h| *h != e.handle && !claimed.contains(h) && block.entities.get(*h).is_some_and(|e| is_bubble(e)));
            let Some(hb) = mine else {
                // An ungrouped bubble the leader ends at, on its middle or its circle, is adopted.
                let at_end = |p: Vec3| ends.map_or(near(p, corner), |(prev, end)| near(p, end) || near(p, middle_past(prev, end, r)));
                let adopt = block
                    .entities
                    .iter()
                    .filter(|be| is_bubble(be) && !claimed.contains(&be.handle) && !grouped(be.handle))
                    .find_map(|be| insert_at(d, be.handle).filter(|p| at_end(*p)).map(|p| (be.handle, p)));
                let at = middle(adopt.map(|(_, p)| p));
                bp.leader_ends.extend(new_end(at).map(|to| (e.handle, to)));
                let w = wanted_at(at);
                match adopt {
                    Some((hb, _)) => {
                        claimed.push(hb);
                        if let Some(be) = block.entities.get(hb)
                            && let EntityKind::Insert(i) = &be.kind
                            && !matches(be, i, &w)
                        {
                            bp.update.push((hb, w));
                        }
                        out.pairs.push((bi, e.handle, Bubble::Kept(hb)));
                    }
                    None => {
                        out.pairs.push((bi, e.handle, Bubble::Added(bp.add.len())));
                        bp.add.push(w);
                    }
                }
                continue;
            };
            claimed.push(hb);
            let at = middle(insert_at(d, hb));
            bp.leader_ends.extend(new_end(at).map(|to| (e.handle, to)));
            let w = wanted_at(at);
            if let Some(be) = block.entities.get(hb)
                && let EntityKind::Insert(i) = &be.kind
                && !matches(be, i, &w)
            {
                bp.update.push((hb, w));
            }
            out.pairs.push((bi, e.handle, Bubble::Kept(hb)));
        }
        bp.remove = block.entities.iter().filter(|e| is_bubble(e) && !claimed.contains(&e.handle)).map(|e| e.handle).collect();
        out.blocks.push(bp);
    }
    // The tag groups must be exactly one selectable {leader, bubble} group per pair.
    let tag_groups: Vec<&Group> = d.groups.iter().filter(|g| is_tag_group(g)).collect();
    out.groups_dirty = tag_groups.len() != out.pairs.len()
        || out.pairs.iter().any(|(_, hl, b)| match b {
            Bubble::Added(_) => true,
            Bubble::Kept(hb) => !tag_groups.iter().any(|g| g.selectable && g.members == [*hl, *hb]),
        });
    Ok(out)
}

fn apply(d: &mut Drawing, plan: &Plan) -> Result<(), String> {
    if plan.unweighted || plan.blocks.iter().any(|b| !b.add.is_empty()) {
        ensure_block(d)?;
    }
    let mut added: Vec<Vec<Handle>> = Vec::new();
    for bp in &plan.blocks {
        let space = Space::Block(bp.block.clone());
        let store = d.space_mut(&space).ok_or("view block gone")?;
        for h in &bp.remove {
            store.remove(*h);
        }
        for (h, w) in &bp.update {
            store.modify(*h, |e| {
                e.common.layer = w.layer.clone();
                e.kind = EntityKind::Insert(insert_of(w));
            });
        }
        for (h, to) in &bp.leader_ends {
            store.modify(*h, |e| {
                if let EntityKind::Leader(l) = &mut e.kind
                    && let Some(v) = l.vertices.last_mut()
                {
                    *v = *to;
                }
            });
        }
        let mut hs = Vec::new();
        for w in &bp.add {
            let common = Common { layer: w.layer.clone(), ..Common::default() };
            hs.push(d.add(&space, common, EntityKind::Insert(insert_of(w))).map_err(|e| e.to_string())?);
        }
        added.push(hs);
    }
    if plan.groups_dirty {
        // Each leader keeps its group's name; the groups of leaders that are gone go too.
        let old: Vec<Group> = d.groups.iter().filter(|g| is_tag_group(g)).cloned().collect();
        d.groups.retain(|g| !is_tag_group(g));
        for (bi, hl, b) in &plan.pairs {
            let hb = match b {
                Bubble::Kept(h) => *h,
                Bubble::Added(k) => *added.get(*bi).and_then(|hs| hs.get(*k)).ok_or("added bubble missing")?,
            };
            let name = old
                .iter()
                .find(|g| g.members.contains(hl))
                .map(|g| g.name.clone())
                .filter(|n| !d.groups.iter().any(|g| g.name.eq_ignore_ascii_case(n)))
                .unwrap_or_else(|| next_unnamed(&d.groups));
            d.groups.push(Group { name, description: GROUP_DESCRIPTION.into(), selectable: true, members: vec![*hl, hb] });
        }
    }
    Ok(())
}

/// The after-command observer: every plan and section view's `LAMB_DTAG` inserts and tag groups
/// made to equal its tag leaders' wanted bubbles — grouped ones updated in place, the rest erased,
/// missing ones added. The drawing is written back only when something changed.
pub fn bubble_observer(s: &mut Session, before: &Arc<Drawing>) {
    let todo = match s.doc().map_err(|e| e.to_string()).and_then(|d| plan(d, Some(before))) {
        Ok(p) if p.is_empty() => return,
        Ok(p) => p,
        Err(e) => {
            s.echo(format!("LAMB bubbles: {e}"));
            return;
        }
    };
    let Ok(current) = s.doc() else { return };
    let mut after = current.clone();
    if let Err(e) = apply(&mut after, &todo) {
        s.echo(format!("LAMB bubbles: {e}"));
        return;
    }
    if let Ok(d) = s.doc_mut() {
        *d = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::Session;
    use lamb_core::model::Id;
    use serde_json::{Value, json};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    /// detailtags.rs's room: a 5000 × 4000 room of 200 mm walls, detail `D1`, editing the plan on
    /// layer `TAGS`, observers installed. Returns (session, plan, D1).
    fn room() -> T<(Session, Id, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3800], [200, 3800]], "closed": true }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        Ok((s, plan, detail))
    }

    /// A tag at `tip` with its bubble 1000 mm down-left; returns the leader's handle (hex).
    fn tag(s: &mut Session, detail: Id, tip: (f64, f64)) -> T<String> {
        let r = s.execute(
            "detailtag",
            &json!({ "detailViewId": detail.0, "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": tip.0 - 1000.0, "y": tip.1 - 1000.0} }),
        )?;
        Ok(r["handle"].as_str().ok_or("no handle")?.to_owned())
    }

    /// The plan block's bubbles: (handle, point, layer, DETAIL, SHEET).
    fn bubbles(s: &Session, plan: Id) -> T<Vec<(Handle, (f64, f64), String, String, String)>> {
        let b = s.doc()?.block(&view_block_name(plan)).ok_or("no block")?;
        Ok(b.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Insert(i) if i.block == BUBBLE_BLOCK => Some((
                    e.handle,
                    (i.insert.x, i.insert.y),
                    e.common.layer.clone(),
                    attrib_value(i, "DETAIL").unwrap_or("-").to_owned(),
                    attrib_value(i, "SHEET").unwrap_or("-").to_owned(),
                )),
                _ => None,
            })
            .collect())
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    #[test]
    fn a_tag_gets_one_bubble_that_undoes_and_redoes_with_it() -> R {
        let (mut s, plan, detail) = room()?;
        let n = undo_len(&s)?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let b = bubbles(&s, plan)?;
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!((b[0].1, b[0].2.as_str(), b[0].3.as_str(), b[0].4.as_str()), ((1500.0, -1000.0), "TAGS", "D1", ""));
        let EntityKind::Insert(i) = &s.doc()?.entity(b[0].0).ok_or("gone")?.kind else { return Err("not an insert".into()) };
        let d = &i.attribs[0].text;
        assert_eq!(
            (d.align_pt, d.height, d.halign, d.valign),
            (Some(Vec3::new(1500.0, -900.0, 0.0)), BUBBLE_TEXT_MM, HAlign::Center, VAlign::Middle)
        );
        assert_eq!(i.attribs[1].text.align_pt, Some(Vec3::new(1500.0, -1100.0, 0.0)));
        let def = s.doc()?.block(BUBBLE_BLOCK).ok_or("no block definition")?;
        assert_eq!(def.entities.len(), 2);
        assert!(def.entities.iter().all(|e| e.common.layer == "0"));

        s.undo()?;
        assert!(bubbles(&s, plan)?.is_empty());
        assert!(s.doc()?.block(&view_block_name(plan)).ok_or("no block")?.entities.iter().all(|e| !matches!(e.kind, EntityKind::Leader(_))));
        s.redo()?;
        assert_eq!(bubbles(&s, plan)?.len(), 1);
        Ok(())
    }

    #[test]
    fn the_bubble_follows_move_erase_rename_and_comes_back_when_erased_alone() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = tag(&mut s, detail, (2500.0, 0.0))?;
        s.execute("move", &json!({ "handles": [leader], "delta": [500, 0] }))?;
        let b = bubbles(&s, plan)?;
        assert_eq!(b.iter().map(|b| (b.1.0.round(), b.1.1.round())).collect::<Vec<_>>(), [(2000.0, -1000.0)]);

        s.execute("viewprops", &json!({ "mode": "rename", "viewId": detail.0, "name": "Eaves" }))?;
        assert_eq!(bubbles(&s, plan)?.iter().map(|b| b.3.clone()).collect::<Vec<_>>(), ["Eaves"]);

        let only = bubbles(&s, plan)?[0].0.hex();
        s.execute("erase", &json!({ "handles": [only] }))?;
        assert_eq!(bubbles(&s, plan)?.len(), 1, "the observer restores it in the same command");
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(bubbles(&s, plan)?.len(), 1);

        s.execute("erase", &json!({ "handles": [leader] }))?;
        assert!(bubbles(&s, plan)?.is_empty());
        Ok(())
    }

    #[test]
    fn an_unrelated_command_leaves_bubbles_alone_and_two_tags_share_one_block() -> R {
        let (mut s, plan, detail) = room()?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        tag(&mut s, detail, (2500.0, 4000.0))?;
        let before = bubbles(&s, plan)?;
        assert_eq!(before.len(), 2);
        let block_before = s.doc()?.block(BUBBLE_BLOCK).ok_or("no def")?.clone();
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(bubbles(&s, plan)?, before, "same handles, same values");
        assert_eq!(s.doc()?.blocks.keys().filter(|k| k.eq_ignore_ascii_case(BUBBLE_BLOCK)).count(), 1);
        assert_eq!(s.doc()?.block(BUBBLE_BLOCK).ok_or("no def")?.entities.len(), block_before.entities.len());

        // A tag naming a deleted detail reads `?`.
        let d = s.doc_mut()?;
        let mut doc = read_document(d)?;
        doc.views.retain(|v| v.id() != detail);
        crate::schema::write_document(d, &doc)?;
        s.execute("line", &json!({ "points": [[9000, 9100], [9500, 9100]] }))?;
        assert!(bubbles(&s, plan)?.iter().all(|b| b.3 == "?"));
        Ok(())
    }

    #[test]
    fn the_bubble_has_annotations_weight_and_an_old_drawings_block_takes_it_once() -> R {
        let (mut s, _plan, detail) = room()?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        let weights = |s: &Session| -> T<Vec<Lineweight>> {
            Ok(s.doc()?.block(BUBBLE_BLOCK).ok_or("no block")?.entities.iter().map(|e| e.common.lineweight).collect())
        };
        assert_eq!(weights(&s)?, [Lineweight::Mm100(18); 2]);
        let d = s.doc_mut()?;
        let old = Arc::make_mut(d.blocks.get_mut(BUBBLE_BLOCK).ok_or("no block")?);
        for h in old.entities.handles() {
            old.entities.modify(h, |e| e.common.lineweight = Lineweight::ByLayer);
        }
        s.execute("line", &json!({ "points": [[100, 9000], [200, 9000]] }))?;
        assert_eq!(weights(&s)?, [Lineweight::Mm100(18); 2]);
        assert!(plan_for(s.doc()?)?.is_empty(), "settled");
        Ok(())
    }

    #[test]
    fn a_dxf_round_trip_keeps_the_bubble_and_its_attributes() -> R {
        let (mut s, plan, detail) = room()?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        // The drawing's own save version keeps attribute Lock position (R2000 DXF has no group for it).
        let bytes = cadcraft_io::write(s.doc()?, "t.dxf").map_err(|e| format!("{e:?}"))?;
        let back = cadcraft_io::read(&bytes, "t.dxf").map_err(|e| format!("{e:?}"))?;
        assert!(back.block(BUBBLE_BLOCK).is_some_and(|b| b.entities.len() == 2));
        let wanted = plan_for(&back)?;
        assert!(wanted.is_empty(), "the observer would change nothing after a round trip: {wanted:?}");
        let ins: Vec<(String, String)> = back
            .block(&view_block_name(plan))
            .ok_or("no block")?
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Insert(i) if i.block == BUBBLE_BLOCK => {
                    Some((attrib_value(i, "DETAIL")?.to_owned(), attrib_value(i, "SHEET")?.to_owned()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(ins, [("D1".to_owned(), String::new())]);
        Ok(())
    }

    #[test]
    fn a_bubble_never_prints_over_itself_and_only_a_short_name_stays_inside() -> R {
        let (mut s, plan, detail) = room()?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        s.execute("newsheet", &json!({ "name": "A501", "viewIds": [plan.0, detail.0] }))?;
        let bubble = |s: &Session| -> T<Insert> {
            let hb = bubbles(s, plan)?[0].0;
            match &s.doc()?.entity(hb).ok_or("gone")?.kind {
                EntityKind::Insert(i) => Ok(i.clone()),
                _ => Err("not an insert".into()),
            }
        };
        for (name, inside) in [("D1", true), ("WWWW", true), ("W1 Exterior Wall", false), ("Eaves", false), ("D 1", false)] {
            s.execute("viewprops", &json!({ "mode": "rename", "viewId": detail.0, "name": name }))?;
            let i = bubble(&s)?;
            assert_eq!((attrib_value(&i, "DETAIL"), attrib_value(&i, "SHEET")), (Some(name), Some("2/A501")));
            let up = i.attribs[0].text.align_pt.ok_or("no point")?.y - i.insert.y;
            assert_eq!(up.abs() < BUBBLE_RADIUS_MM, inside, "{name} {up}");
            let bad = crate::annotations::tests::overprints(s.doc()?, &[EntityKind::Insert(i)]);
            assert!(bad.is_empty(), "{name}: {bad:?}");
        }
        assert!(bubble(&s)?.attribs[1].text.width_factor < 1.0, "the sheet is narrowed");
        let bytes = cadcraft_io::write(s.doc()?, "t.dxf").map_err(|e| format!("{e:?}"))?;
        let back = cadcraft_io::read(&bytes, "t.dxf").map_err(|e| format!("{e:?}"))?;
        let again = plan_for(&back)?;
        assert!(again.is_empty(), "a round trip changes nothing: {again:?}");

        // An old drawing's bubble, its texts at full width on their bottoms, is laid out again.
        let want = bubble(&s)?;
        let hb = bubbles(&s, plan)?[0].0;
        let space = Space::Block(view_block_name(plan));
        s.doc_mut()?.space_mut(&space).ok_or("no block")?.modify(hb, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                for a in &mut i.attribs {
                    (a.text.width_factor, a.text.valign) = (1.0, VAlign::Bottom);
                }
            }
        });
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(bubble(&s)?, want);
        Ok(())
    }

    #[test]
    fn the_sheet_attribute_names_the_sheet_showing_the_detail() -> R {
        let (mut s, plan, detail) = room()?;
        tag(&mut s, detail, (2500.0, 0.0))?;
        let sheet = |s: &Session| -> T<Vec<String>> { Ok(bubbles(s, plan)?.into_iter().map(|b| b.4).collect()) };

        let n = undo_len(&s)?;
        s.execute("newsheet", &json!({ "name": "A501", "viewIds": [plan.0, detail.0] }))?;
        assert_eq!((sheet(&s)?, undo_len(&s)?), (vec!["2/A501".to_owned()], n + 1), "in NEWSHEET's own undo step");
        s.undo()?;
        assert_eq!(sheet(&s)?, [""]);
        s.redo()?;
        assert_eq!(sheet(&s)?, ["2/A501"]);

        let out = s.execute("newsheet", &json!({ "name": "A100", "viewIds": [detail.0] }))?;
        assert_eq!(sheet(&s)?, ["1/A100"], "name order wins");
        let vp = out["viewports"][0].as_str().ok_or("no viewport")?.to_owned();
        s.execute("erase", &json!({ "handles": [vp] }))?;
        assert_eq!(sheet(&s)?, ["2/A501"], "falls back when A100's viewport goes");

        let before = bubbles(&s, plan)?;
        let n = undo_len(&s)?;
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!((bubbles(&s, plan)?, undo_len(&s)?), (before, n + 1), "an unrelated command changes no bubble");
        Ok(())
    }

    #[test]
    fn a_bubble_is_the_same_size_on_paper_at_1_50_and_1_100_and_one_undo_restores_it() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = tag(&mut s, detail, (2500.0, 0.0))?;
        let size = |s: &Session| -> T<(Vec3, f64, Option<Vec3>)> {
            let hb = bubbles(s, plan)?[0].0;
            let EntityKind::Insert(i) = &s.doc()?.entity(hb).ok_or("gone")?.kind else { return Err("not an insert".into()) };
            Ok((i.scale, i.attribs[0].text.height, i.attribs[1].text.align_pt))
        };
        let at_50 = (Vec3::new(1.0, 1.0, 1.0), BUBBLE_TEXT_MM, Some(Vec3::new(1500.0, -1100.0, 0.0)));
        assert_eq!(size(&s)?, at_50);
        let out = s.execute("newsheet", &json!({ "name": "P1", "viewIds": [plan.0] }))?;
        let vp = out["viewports"][0].as_str().ok_or("no viewport")?.to_owned();
        s.execute("line", &json!({ "points": [[0, 500], [40000, 500]] }))?;
        assert_eq!(size(&s)?, at_50, "the viewport has not changed");
        assert!(touches(&s, &leader, plan, 250.0)?);
        s.execute("vpview", &json!({ "handle": vp, "viewId": plan.0 }))?;
        let at_100 = (Vec3::new(2.0, 2.0, 2.0), 2.0 * BUBBLE_TEXT_MM, Some(Vec3::new(1500.0, -1200.0, 0.0)));
        assert_eq!(size(&s)?, at_100);
        assert!(touches(&s, &leader, plan, 500.0)?, "the leader's end is on the new circle");
        assert_eq!(bubbles(&s, plan)?[0].1, (1500.0, -1000.0), "the middle stays");
        let EntityKind::Insert(i) = &s.doc()?.entity(bubbles(&s, plan)?[0].0).ok_or("gone")?.kind else { return Err("not an insert".into()) };
        assert_eq!(i.attribs[0].text.align_pt, Some(Vec3::new(1500.0, -800.0, 0.0)));

        let b0 = bubbles(&s, plan)?;
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(bubbles(&s, plan)?, b0, "an unrelated command changes no bubble");
        s.undo()?;

        s.undo()?;
        assert_eq!(size(&s)?, at_50);
        assert!(touches(&s, &leader, plan, 250.0)?);
        let back = cadcraft_io::read(&cadcraft_io::write(s.doc()?, "t.dxf").map_err(|e| format!("{e:?}"))?, "t.dxf").map_err(|e| format!("{e:?}"))?;
        assert!(plan_for(&back)?.is_empty());
        Ok(())
    }

    fn leader_points(s: &Session, leader: &str) -> T<Vec<Vec3>> {
        let EntityKind::Leader(l) = &s.doc()?.entity(hx(leader)?).ok_or("gone")?.kind else { return Err("not a leader".into()) };
        Ok(l.vertices.clone())
    }

    /// Whether `leader`'s end is `r` from the middle of `view`'s only bubble, its last segment aimed at it.
    fn touches(s: &Session, leader: &str, view: Id, r: f64) -> T<bool> {
        let b = bubbles(s, view)?;
        let points = leader_points(s, leader)?;
        let ([b], [.., prev, end]) = (b.as_slice(), points.as_slice()) else { return Err("not one tag".into()) };
        let m = Vec2::new(b.1.0, b.1.1);
        let (long, short) = (prev.xy().dist(m), prev.xy().dist(end.xy()));
        Ok((end.xy().dist(m) - r).abs() < 1e-6 && (long - short - r).abs() < 1e-6)
    }

    fn hx(h: &str) -> T<Handle> {
        Ok(Handle::parse_hex(h).ok_or("bad handle")?)
    }

    fn tag_groups(s: &Session) -> T<Vec<Group>> {
        Ok(s.doc()?.groups.iter().filter(|g| is_tag_group(g)).cloned().collect())
    }

    fn end_of(s: &Session, leader: Handle) -> T<(f64, f64)> {
        let v = leader_end(s.doc()?, leader).ok_or("no leader")?;
        Ok((v.x, v.y))
    }

    #[test]
    fn a_long_name_stands_where_its_own_leader_does_not_cross_it() -> R {
        let (mut s, plan, detail) = room()?;
        s.execute("viewprops", &json!({ "mode": "rename", "viewId": detail.0, "name": "W1 Exterior Wall" }))?;
        let leader = tag(&mut s, detail, (2500.0, 0.0))?;
        let hb = bubbles(&s, plan)?[0].0;
        s.set_selection(Vec::new());
        // Where the name's middle is from the bubble's.
        let name = |s: &Session| -> T<Vec2> {
            let EntityKind::Insert(i) = &s.doc()?.entity(hb).ok_or("gone")?.kind else { return Err("not an insert".into()) };
            Ok(i.attribs[0].text.align_pt.ok_or("no point")?.xy() - i.insert.xy())
        };
        let half = Vec2::new(text_width(&text_font(s.doc()?), "W1 Exterior Wall", BUBBLE_TEXT_MM, 1.0) / 2.0, BUBBLE_TEXT_MM / 2.0);
        let (above, below) = (Vec2::new(0.0, ABOVE_OFFSET_MM), Vec2::new(0.0, -ABOVE_OFFSET_MM));
        // The way the leader leaves the bubble.
        let ways = [
            ((0.0, 1.0), below),
            ((0.0, -1.0), above),
            ((1.0, 0.0), above),
            ((-1.0, 0.0), above),
            ((0.7, 0.7), below),
            ((-0.7, 0.7), below),
            ((0.7, -0.7), above),
            ((-0.7, -0.7), above),
        ];
        for ((x, y), want) in ways {
            let (was_at, was) = (bubbles(&s, plan)?[0].1, name(&s)?);
            let n = undo_len(&s)?;
            let to = Vec2::new(2500.0 - 1500.0 * x, -1500.0 * y);
            s.grip_edit(hb, 0, to, cadcraft_engine::grips::GripMode::Stretch)?;
            assert_eq!(undo_len(&s)?, n + 1);
            let at = name(&s)?;
            assert!(at.dist(want) < 1e-6, "leader {x} {y}: {at:?}");
            let line: Vec<Vec2> = leader_points(&s, &leader)?.iter().map(|p| p.xy() - to).collect();
            assert!(!Turned { middle: at, axis: Vec2::X, half }.crossed(line[0], line[1], CLEAR_MM - 1.0), "{x} {y}");
            s.undo()?;
            assert_eq!((bubbles(&s, plan)?[0].1, name(&s)?), (was_at, was), "one undo restores both");
            s.redo()?;
        }
        assert!(plan_for(s.doc()?)?.is_empty());

        // Leaders with bends, past two, three and four of the places.
        let font = text_font(s.doc()?);
        let at = |leader: &[(f64, f64)]| {
            let leader: Vec<Vec2> = leader.iter().map(|p| Vec2::new(p.0, p.1)).collect();
            let l = Label::detail(&font, "W1 Exterior Wall".into(), &leader);
            (l.dx, l.dy)
        };
        let aside = BUBBLE_RADIUS_MM + CLEAR_MM + half.x;
        let round = [(-400.0, -900.0), (-400.0, 900.0), (0.0, 900.0), (0.0, 0.0)];
        assert_eq!(at(&round), (aside, 0.0));
        assert_eq!(at(&round.map(|p| (-p.0, p.1))), (-aside, 0.0));
        assert_eq!(at(&[(400.0, -900.0), (400.0, 900.0), (-400.0, 900.0), (-400.0, -900.0), (0.0, 0.0)]), (above.x, above.y), "none is clear");
        assert_eq!(at(&[]), (above.x, above.y));
        Ok(())
    }

    #[test]
    fn a_tag_and_its_bubble_are_one_selectable_group() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
        let b = bubbles(&s, plan)?;
        let g = tag_groups(&s)?;
        assert_eq!(g.len(), 1, "{g:?}");
        assert!(g[0].selectable && g[0].name.starts_with("*A") && g[0].description == GROUP_DESCRIPTION);
        assert_eq!(g[0].members, [leader, b[0].0]);
        // Picking the leader (halfway along it, clear of the walls) selects both.
        s.idle_click(cadcraft_geom::Vec2::new(2000.0, -500.0), false)?;
        assert_eq!(s.selection(), vec![leader, b[0].0]);
        // An unrelated command keeps the group as it is.
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(tag_groups(&s)?, g);
        Ok(())
    }

    #[test]
    fn the_bubble_grip_drags_the_leader_end_and_the_leader_grip_drags_the_bubble() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
        let hb = bubbles(&s, plan)?[0].0;
        let placed = end_of(&s, leader)?;
        s.set_selection(Vec::new());
        let n = undo_len(&s)?;
        s.grip_edit(hb, 0, cadcraft_geom::Vec2::new(1900.0, -1250.0), cadcraft_engine::grips::GripMode::Stretch)?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert!(touches(&s, &leader.hex(), plan, 250.0)?, "the leader's end follows the bubble");
        let b = bubbles(&s, plan)?;
        assert_eq!((b.len(), b[0].0, b[0].1), (1, hb, (1900.0, -1250.0)), "same bubble, where it was dragged");
        let EntityKind::Insert(i) = &s.doc()?.entity(hb).ok_or("gone")?.kind else { return Err("not an insert".into()) };
        assert_eq!(i.attribs[0].text.align_pt, Some(Vec3::new(1900.0, -1150.0, 0.0)), "the attributes went with it");
        s.undo()?;
        assert_eq!((end_of(&s, leader)?, bubbles(&s, plan)?[0].1), (placed, (1500.0, -1000.0)));

        // The leader's last-vertex grip carries the bubble.
        let g = s.grips_of(leader)?;
        let k = g.iter().position(|p| p.near(cadcraft_geom::Vec2::new(placed.0, placed.1), 1e-6)).ok_or("no end grip")?;
        s.grip_edit(leader, k, cadcraft_geom::Vec2::new(1000.0, -800.0), cadcraft_engine::grips::GripMode::Stretch)?;
        let b = bubbles(&s, plan)?;
        assert_eq!((b.len(), b[0].0, end_of(&s, leader)?), (1, hb, (1000.0, -800.0)), "the end stays where it was put");
        assert!(touches(&s, &leader.hex(), plan, 250.0)?);
        s.undo()?;
        assert_eq!((end_of(&s, leader)?, bubbles(&s, plan)?[0].1), (placed, (1500.0, -1000.0)), "one undo restores both");

        // The tip moved: the bubble stays and the end goes round its circle.
        s.grip_edit(leader, 0, cadcraft_geom::Vec2::new(1000.0, 0.0), cadcraft_engine::grips::GripMode::Stretch)?;
        assert_eq!(bubbles(&s, plan)?[0].1, (1500.0, -1000.0));
        assert!(touches(&s, &leader.hex(), plan, 250.0)?);
        Ok(())
    }

    #[test]
    fn move_carries_the_pair_and_erasing_the_leader_takes_bubble_and_group() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
        let hb = bubbles(&s, plan)?[0].0;
        s.execute("move", &json!({ "handles": [leader.hex(), hb.hex()], "delta": [300, 200] }))?;
        let b = bubbles(&s, plan)?;
        assert_eq!((b.len(), b[0].0, b[0].1), (1, hb, (1800.0, -800.0)), "moved, not re-created");
        assert!(touches(&s, &leader.hex(), plan, 250.0)?);
        assert_eq!(tag_groups(&s)?.len(), 1);
        s.execute("erase", &json!({ "handles": [leader.hex()] }))?;
        assert!(bubbles(&s, plan)?.is_empty());
        assert!(tag_groups(&s)?.is_empty());
        Ok(())
    }

    #[test]
    fn bubble_text_has_no_grips_and_old_ungrouped_bubbles_are_adopted() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
        let hb = bubbles(&s, plan)?[0].0;
        assert_eq!(s.grips_of(hb)?.len(), 1, "locked attributes have no grips");
        // A drawing from before the groups: the bubble at the leader's end is adopted, unlocked
        // attributes are locked, and the handle stays.
        let d = s.doc_mut()?;
        d.groups.clear();
        d.space_mut(&Space::Block(view_block_name(plan))).ok_or("no block")?.modify(hb, |e| {
            if let EntityKind::Insert(i) = &mut e.kind {
                i.attribs.iter_mut().for_each(|a| a.modes.lock_position = false);
            }
        });
        s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
        assert_eq!(tag_groups(&s)?.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), [vec![leader, hb]]);
        assert_eq!(s.grips_of(hb)?.len(), 1);
        Ok(())
    }

    /// detailtags.rs's section room: plan `Ground`, section `A-A` (cut walls and floors) edited on
    /// layer `TAGS`, vertical detail `SD`. Returns (session, section, SD).
    fn section_room() -> T<(Session, Id, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let sd = Id(s.execute("newdetail", &json!({ "name": "SD", "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?);
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": -2000}, "cutTo": {"x": 5000, "y": -2000} }),
        )?;
        let sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [0, 3000]] }))?;
        s.execute("pline", &json!({ "vertices": [[300, 0], [300, 3000]] }))?;
        let block = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?;
        let hs: Vec<String> = block.entities.iter().filter(|e| e.common.layer == "WALL-EXT").map(|e| format!("{:X}", e.handle.0)).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        Ok((s, sec, sd))
    }

    #[test]
    fn a_section_tag_gets_its_bubble_and_sheet_reference() -> R {
        let (mut s, sec, sd) = section_room()?;
        let n = undo_len(&s)?;
        let r = s.execute(
            "detailtag",
            &json!({ "detailViewId": sd.0, "corner": false, "tip": {"x": 150, "y": 2000}, "bubble": {"x": -800, "y": 2500} }),
        )?;
        let leader = hx(r["handle"].as_str().ok_or("no handle")?)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let b = bubbles(&s, sec)?;
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!((b[0].1, b[0].2.as_str(), b[0].3.as_str(), b[0].4.as_str()), ((-800.0, 2500.0), "TAGS", "SD", ""));
        assert!(touches(&s, &leader.hex(), sec, 250.0)?);
        assert_eq!(tag_groups(&s)?.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), [vec![leader, b[0].0]]);

        let out = s.execute("newsheet", &json!({ "name": "A300", "viewIds": [sd.0] }))?;
        let refs = crate::sheets::sheet_refs(s.doc()?, &[(sd, view_block_name(sd))]);
        let want = refs.iter().find(|(v, _, _)| *v == sd).map(|(_, k, l)| format!("{k}/{l}")).ok_or("no sheet ref")?;
        assert_eq!(bubbles(&s, sec)?.into_iter().map(|b| b.4).collect::<Vec<_>>(), [want], "{out}");
        s.undo()?;
        assert_eq!(bubbles(&s, sec)?.into_iter().map(|b| b.4).collect::<Vec<_>>(), [""]);

        s.undo()?;
        assert!(bubbles(&s, sec)?.is_empty());
        assert!(s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().all(|e| !matches!(e.kind, EntityKind::Leader(_))));
        assert!(tag_groups(&s)?.is_empty());
        Ok(())
    }

    fn set_end(s: &mut Session, view: Id, leader: Handle, to: (f64, f64)) -> R {
        s.doc_mut()?.space_mut(&Space::Block(view_block_name(view))).ok_or("no block")?.modify(leader, |e| {
            if let EntityKind::Leader(l) = &mut e.kind
                && let Some(v) = l.vertices.last_mut()
            {
                *v = Vec3::new(to.0, to.1, 0.0);
            }
        });
        Ok(())
    }

    #[test]
    fn an_old_drawings_leader_is_trimmed_once_and_its_bubble_stays() -> R {
        for grouped in [true, false] {
            let (mut s, plan, detail) = room()?;
            let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
            let b = bubbles(&s, plan)?;
            set_end(&mut s, plan, leader, (1500.0, -1000.0))?;
            if !grouped {
                s.doc_mut()?.groups.clear();
            }
            s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
            assert_eq!(bubbles(&s, plan)?, b, "same bubble, same place");
            assert!(touches(&s, &leader.hex(), plan, 250.0)?);
            assert!(plan_for(s.doc()?)?.is_empty(), "settled");
            let end = end_of(&s, leader)?;
            s.execute("line", &json!({ "points": [[9000, 9100], [9500, 9100]] }))?;
            assert_eq!((end_of(&s, leader)?, bubbles(&s, plan)?), (end, b), "a rebuild with nothing changed writes nothing");
        }
        Ok(())
    }

    #[test]
    fn a_bubble_placed_close_stays_where_it_was_clicked() -> R {
        // Closer than the radius the leader keeps running to the middle; closer than twice it a short piece is left.
        for (away, trimmed) in [(150.0, false), (400.0, true)] {
            let (mut s, plan, detail) = room()?;
            let at = (2500.0, -away);
            let r = s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500, "y": 0}, "bubble": {"x": at.0, "y": at.1} }))?;
            let leader = hx(r["handle"].as_str().ok_or("no handle")?)?;
            let end = if trimmed { (2500.0, 250.0 - away) } else { at };
            assert_eq!((bubbles(&s, plan)?[0].1, end_of(&s, leader)?), (at, end));
            assert!(plan_for(s.doc()?)?.is_empty(), "settled");
            // Erased alone, the bubble comes back in the same place.
            let hb = bubbles(&s, plan)?[0].0;
            s.execute("erase", &json!({ "handles": [hb.hex()] }))?;
            assert_eq!((bubbles(&s, plan)?[0].1, end_of(&s, leader)?), (at, end));
        }
        Ok(())
    }

    #[test]
    fn rotating_or_copying_the_pair_keeps_it_as_it_is() -> R {
        let (mut s, plan, detail) = room()?;
        let leader = hx(&tag(&mut s, detail, (2500.0, 0.0))?)?;
        let hb = bubbles(&s, plan)?[0].0;
        s.execute("rotate", &json!({ "handles": [leader.hex(), hb.hex()], "base": [2500, 0], "angle": 90 }))?;
        let b = bubbles(&s, plan)?;
        assert!(b.len() == 1 && b[0].0 == hb && Vec2::new(b[0].1.0, b[0].1.1).dist(Vec2::new(3500.0, -1000.0)) < 1e-6, "{b:?}");
        assert!(touches(&s, &leader.hex(), plan, 250.0)?);
        s.execute("copy", &json!({ "handles": [leader.hex(), hb.hex()], "delta": [500, 0] }))?;
        let mut at: Vec<f64> = bubbles(&s, plan)?.iter().map(|b| b.1.0.round()).collect();
        at.sort_by(f64::total_cmp);
        assert_eq!(at, [3500.0, 4000.0]);
        assert!(plan_for(s.doc()?)?.is_empty(), "settled");
        Ok(())
    }

    /// LAMB T684: a callout box around tip (1200, 0); returns the box's handle (hex).
    fn box_tag(s: &mut Session, detail: Id) -> T<String> {
        let r = s.execute(
            "detailtag",
            &json!({ "detailViewId": detail.0, "tip": {"x": 1200, "y": 0}, "box": {"a": {"x": 900, "y": -300}, "b": {"x": 1500, "y": 300}} }),
        )?;
        Ok(r["handle"].as_str().ok_or("no handle")?.to_owned())
    }

    fn corner_at(x: f64, y: f64, k: f64) -> (f64, f64) {
        let off = BUBBLE_RADIUS_MM * k / std::f64::consts::SQRT_2;
        (x + off, y + off)
    }

    #[test]
    fn a_box_tag_gets_its_bubble_on_the_upper_right_corner_grouped_in_one_undo_step() -> R {
        let (mut s, plan, detail) = room()?;
        let n = undo_len(&s)?;
        let bx = hx(&box_tag(&mut s, detail)?)?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let b = bubbles(&s, plan)?;
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!((b[0].1, b[0].2.as_str(), b[0].3.as_str(), b[0].4.as_str()), (corner_at(1500.0, 300.0, 1.0), "TAGS", "D1", ""));
        assert_eq!(tag_groups(&s)?.iter().map(|g| (g.selectable, g.members.clone())).collect::<Vec<_>>(), [(true, vec![bx, b[0].0])]);
        assert!(plan_for(s.doc()?)?.is_empty(), "settled");
        s.undo()?;
        assert!(bubbles(&s, plan)?.is_empty());
        assert!(tag_groups(&s)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_box_carries_its_bubble_takes_it_back_when_moved_alone_and_erases_it() -> R {
        let (mut s, plan, detail) = room()?;
        let bx = box_tag(&mut s, detail)?;
        let hb = bubbles(&s, plan)?[0].0;
        s.execute("move", &json!({ "handles": [bx], "delta": [100, 0] }))?;
        let b = bubbles(&s, plan)?;
        assert_eq!((b.len(), b[0].0, b[0].1), (1, hb, corner_at(1600.0, 300.0, 1.0)), "moved, not re-created");
        s.execute("move", &json!({ "handles": [hb.hex()], "delta": [500, 500] }))?;
        let b = bubbles(&s, plan)?;
        assert_eq!((b.len(), b[0].0, b[0].1), (1, hb, corner_at(1600.0, 300.0, 1.0)), "the box drives");
        s.execute("erase", &json!({ "handles": [bx] }))?;
        assert!(bubbles(&s, plan)?.is_empty());
        assert!(tag_groups(&s)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_box_bubble_names_its_sheet_and_keeps_its_paper_size() -> R {
        let (mut s, plan, detail) = room()?;
        box_tag(&mut s, detail)?;
        s.execute("detailsheets", &json!({}))?;
        assert_eq!(bubbles(&s, plan)?.into_iter().map(|b| b.4).collect::<Vec<_>>(), ["1/A501"]);

        let out = s.execute("newsheet", &json!({ "name": "P1", "viewIds": [plan.0] }))?;
        let vp = out["viewports"][0].as_str().ok_or("no viewport")?.to_owned();
        // A plan this long only fits its viewport at 1:100.
        s.execute("line", &json!({ "points": [[0, 500], [40000, 500]] }))?;
        s.execute("vpview", &json!({ "handle": vp, "viewId": plan.0 }))?;
        let b = bubbles(&s, plan)?;
        let EntityKind::Insert(i) = &s.doc()?.entity(b[0].0).ok_or("gone")?.kind else { return Err("not an insert".into()) };
        assert_eq!((i.scale, b[0].1), (Vec3::new(2.0, 2.0, 2.0), corner_at(1500.0, 300.0, 2.0)), "1:100 is twice 1:50");
        Ok(())
    }

    #[test]
    fn a_section_box_tag_gets_its_bubble() -> R {
        let (mut s, sec, sd) = section_room()?;
        let r = s.execute(
            "detailtag",
            &json!({ "detailViewId": sd.0, "corner": false, "tip": {"x": 150, "y": 2000}, "box": {"a": {"x": -200, "y": 1500}, "b": {"x": 500, "y": 2500}} }),
        )?;
        let bx = hx(r["handle"].as_str().ok_or("no handle")?)?;
        let b = bubbles(&s, sec)?;
        assert_eq!((b.len(), b[0].1, b[0].3.as_str()), (1, corner_at(500.0, 2500.0, 1.0), "SD"));
        assert_eq!(tag_groups(&s)?.iter().map(|g| g.members.clone()).collect::<Vec<_>>(), [vec![bx, b[0].0]]);
        Ok(())
    }

    fn plan_for(d: &Drawing) -> T<Vec<Value>> {
        let p = plan(d, None)?;
        Ok(if p.is_empty() { Vec::new() } else { vec![json!(format!("{p:?}"))] })
    }
}
