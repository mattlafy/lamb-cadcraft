//! Halos over the edited view's own linework (LAMB T351, TS `paths.ts` `HALO_COLOR`): RESOLVE's
//! attention halo on the current issue's entities ([`set_attention`], cleared when the command
//! ends; SHOWLINKS haloes several blocks at once with [`set_attention_blocks`]), and the tentative
//! glow on every unaccepted AI line (`EntityData.ai_origin.accepted == false`). Both are the entities
//! rebuilt with [`cadcraft_render::build_entities`], recoloured, translucent and at least
//! [`HALO_MIN_LW`] wide; CADCraft's renderer is unchanged. An entity in
//! both draws the attention halo only (the TS rule).
//!
//! The assistant's candidate ghost ([`set_ghost`], `assistant.ghost`): clones of the shapes a
//! dry-run script would remove, in [`REMOVED_COLOR`], then of the entities it would create or
//! modify, in [`ADDED_COLOR`] (TS `HALO_COLOR`), keyed by view block and drawn last.
//!
//! The attention and ghost states are session UI state, never saved; every change bumps
//! [`cadcraft_render::bump_overlays`], since the drawing's revision doesn't move.

use std::sync::Mutex;

use cadcraft_color::Rgb;
use cadcraft_doc::{Drawing, Entity, Handle, Space};
use cadcraft_geom::Bounds2;
use cadcraft_render::{DPrim, DisplayList, Kind, Options};

use super::view_id;
use crate::schema::read_entity_data;

/// TS `HALO_COLOR.attention`.
pub(crate) const ATTENTION_COLOR: Rgb = Rgb(0x3e, 0xa6, 0xff);
const ATTENTION_TRANSPARENCY: u8 = 40;
const TENTATIVE_TRANSPARENCY: u8 = 60;
/// Halo lineweight floor (mm), so a thin line still shows a wide halo.
const HALO_MIN_LW: f32 = 0.7;

/// Each haloed block's name and the handles to halo in it.
static ATTENTION: Mutex<Vec<(String, Vec<Handle>)>> = Mutex::new(Vec::new());

fn attention() -> std::sync::MutexGuard<'static, Vec<(String, Vec<Handle>)>> {
    ATTENTION.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Halo `handles` in block `block` (RESOLVE's current issue), or nothing with `None`.
pub(crate) fn set_attention(to: Option<(String, Vec<Handle>)>) {
    set_attention_blocks(to.into_iter().collect());
}

/// Halo each block's handles at once (SHOWLINKS' linked component); empty halos nothing.
pub(crate) fn set_attention_blocks(to: Vec<(String, Vec<Handle>)>) {
    *attention() = to;
    cadcraft_render::bump_overlays();
}

/// The hover halo (LAMB T550): the rollover entity's linked lines in their own view blocks, paler
/// than the attention halo and under it.
const HOVER_TRANSPARENCY: u8 = 70;

/// Each hover-haloed block's name and the handles to halo in it.
static HOVER: Mutex<Vec<(String, Vec<Handle>)>> = Mutex::new(Vec::new());

fn hover() -> std::sync::MutexGuard<'static, Vec<(String, Vec<Handle>)>> {
    HOVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Halo each block's handles as the hovered entity's links; empty halos nothing. Bumps the
/// overlays only when the value changes, since the pointer moves every frame.
pub(crate) fn set_hover_blocks(to: Vec<(String, Vec<Handle>)>) {
    let mut h = hover();
    if *h != to {
        *h = to;
        drop(h);
        cadcraft_render::bump_overlays();
    }
}

/// The hovered entity itself when it is in a LAMB view (LAMB T552), for the 3D pane.
static HOVERED: Mutex<Option<Handle>> = Mutex::new(None);

fn hovered() -> std::sync::MutexGuard<'static, Option<Handle>> {
    HOVERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn set_hovered(h: Option<Handle>) {
    *hovered() = h;
}

/// The entities whose 3D meshes draw highlighted (LAMB T552, the 3D pane's `highlight`): the
/// hovered entity, its hover-haloed links and the attention halo's handles, deduplicated.
pub fn highlight_3d() -> Vec<Handle> {
    let mut out: Vec<Handle> = hovered().into_iter().collect();
    for h in hover().iter().chain(attention().iter()).flat_map(|(_, hs)| hs.iter().copied()) {
        if !out.contains(&h) {
            out.push(h);
        }
    }
    out
}

/// Every hover-haloed block and its handles.
#[cfg(test)]
pub(crate) fn current_hover_blocks() -> Vec<(String, Vec<Handle>)> {
    hover().clone()
}

/// TS `HALO_COLOR.added` (`#4caf50`): the assistant candidate ghost.
pub(crate) const ADDED_COLOR: Rgb = Rgb(0x4c, 0xaf, 0x50);
/// TS `HALO_COLOR.removed` (`#ff5252`): what the candidate takes away.
pub(crate) const REMOVED_COLOR: Rgb = Rgb(0xff, 0x52, 0x52);
const GHOST_TRANSPARENCY: u8 = 40;

/// The candidate ghost: entity clones, each with its view block's name.
pub(crate) struct Ghost {
    /// Erased entities, and the old shapes of the reshaped ones.
    pub removed: Vec<(String, Entity)>,
    /// Created entities, and the modified ones as they would be.
    pub added: Vec<(String, Entity)>,
}

static GHOST: Mutex<Option<Ghost>> = Mutex::new(None);

fn ghost() -> std::sync::MutexGuard<'static, Option<Ghost>> {
    GHOST.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Ghost this dry-run candidate, or nothing with `None`.
pub(crate) fn set_ghost(to: Option<Ghost>) {
    *ghost() = to;
    cadcraft_render::bump_overlays();
}

/// The currently haloed block and handles.
#[cfg(test)]
pub(crate) fn current_attention() -> Option<(String, Vec<Handle>)> {
    attention().first().cloned()
}

/// Every haloed block and its handles.
#[cfg(test)]
pub(crate) fn current_attention_blocks() -> Vec<(String, Vec<Handle>)> {
    attention().clone()
}

fn tentative(e: &Entity) -> bool {
    read_entity_data(&e.common).ok().and_then(|d| d.ai_origin).is_some_and(|a| !a.accepted)
}

/// Append `src`'s prims to `out` recoloured (`None` keeps each prim's colour) and translucent.
fn append(out: &mut DisplayList, src: &DisplayList, color: Option<Rgb>, transparency: u8) {
    for prim in &src.prims {
        if prim.kind == Kind::Mask {
            continue;
        }
        let pts = src.points(prim);
        let buf = if prim.kind == Kind::Tris { &mut out.tris } else { &mut out.verts };
        let start = buf.len() as u32;
        buf.extend_from_slice(pts);
        if !matches!(prim.kind, Kind::Infinite { .. }) {
            for p in pts {
                out.bounds.add(*p);
            }
        }
        let (color, aci7) = match color {
            Some(c) => (c, false),
            None => (prim.color, prim.aci7),
        };
        out.prims.push(DPrim { color, aci7, transparency, lw: prim.lw.max(HALO_MIN_LW), start, len: pts.len() as u32, ..*prim });
    }
}

/// The halos for `space` when it is a LAMB view's block: the tentative glow first, then the pale
/// hover halo, then the attention halo when RESOLVE is pointing into this block, then the candidate
/// ghost, red under green. Empty anywhere else.
pub(super) fn draw(d: &Drawing, space: &Space, opts: &Options) -> DisplayList {
    let mut out = DisplayList { bounds: Bounds2::EMPTY, ..DisplayList::default() };
    let Space::Block(name) = space else { return out };
    if view_id(space).is_none() {
        return out;
    }
    let Some(block) = d.block(name) else { return out };
    let opts = Options { view: None, ..opts.clone() };
    let haloed: Vec<Handle> = attention().iter().filter(|(b, _)| b == name).flat_map(|(_, hs)| hs.iter().copied()).collect();
    let glow: Vec<&Entity> = block.entities.iter().map(|e| &**e).filter(|e| tentative(e) && !haloed.contains(&e.handle)).collect();
    if !glow.is_empty() {
        append(&mut out, &cadcraft_render::build_entities(d, glow, &opts), None, TENTATIVE_TRANSPARENCY);
    }
    let hovered: Vec<Handle> =
        hover().iter().filter(|(b, _)| b == name).flat_map(|(_, hs)| hs.iter().copied()).filter(|h| !haloed.contains(h)).collect();
    if !hovered.is_empty() {
        let ents: Vec<&Entity> = block.entities.iter().map(|e| &**e).filter(|e| hovered.contains(&e.handle)).collect();
        append(&mut out, &cadcraft_render::build_entities(d, ents, &opts), Some(ATTENTION_COLOR), HOVER_TRANSPARENCY);
    }
    if !haloed.is_empty() {
        let ents: Vec<&Entity> = block.entities.iter().map(|e| &**e).filter(|e| haloed.contains(&e.handle)).collect();
        append(&mut out, &cadcraft_render::build_entities(d, ents, &opts), Some(ATTENTION_COLOR), ATTENTION_TRANSPARENCY);
    }
    if let Some(g) = &*ghost() {
        for (list, color) in [(&g.removed, REMOVED_COLOR), (&g.added, ADDED_COLOR)] {
            let ents: Vec<&Entity> = list.iter().filter(|(b, _)| b == name).map(|(_, e)| e).collect();
            if !ents.is_empty() {
                append(&mut out, &cadcraft_render::build_entities(d, ents, &opts), Some(color), GHOST_TRANSPARENCY);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlays::lamb_overlay;
    use crate::schema::{EntityData, set_entity_data, view_block_name};
    use cadcraft_engine::Session;
    use lamb_core::model::{AiOrigin, Id};
    use serde_json::json;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;

    fn handles(s: &Session, block: &str) -> std::result::Result<Vec<Handle>, Box<dyn std::error::Error>> {
        Ok(s.doc()?.block(block).ok_or("no block")?.entities.iter().map(|e| e.handle).collect())
    }

    fn mark_ai(s: &mut Session, h: Handle, accepted: bool) -> R {
        let data = EntityData {
            ai_origin: Some(AiOrigin {
                proposal_id: "p1".into(),
                accepted,
                assumption_note: None,
                source_entity_id: None,
                swept_geometry: None,
                producer: None,
            }),
            ..EntityData::default()
        };
        let mut err = None;
        s.doc_mut()?.modify_entity(h, |e| err = set_entity_data(&mut e.common, &data).err())?;
        if let Some(e) = err {
            return Err(e.into());
        }
        Ok(())
    }

    #[test]
    fn unaccepted_ai_lines_glow_and_accepted_ones_do_not() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let name = view_block_name(plan);
        let before: Vec<Handle> = handles(&s, &name)?;
        s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
        let h = *handles(&s, &name)?.iter().find(|h| !before.contains(h)).ok_or("no line")?;
        let space = Space::Block(name.clone());
        let base = lamb_overlay(s.doc()?, &space, &Options::default()).prims.len();

        mark_ai(&mut s, h, false)?;
        let list = lamb_overlay(s.doc()?, &space, &Options::default());
        let glow: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert_eq!(glow.len(), 1, "{:?}", list.prims);
        assert_eq!(glow[0].transparency, TENTATIVE_TRANSPARENCY);
        assert!(glow[0].lw >= HALO_MIN_LW);
        assert_ne!(glow[0].color, ATTENTION_COLOR, "keeps its own colour");

        set_attention(Some((name.clone(), vec![h])));
        let list = lamb_overlay(s.doc()?, &space, &Options::default());
        let mine: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == h).collect();
        assert_eq!(mine.len(), 1, "both: attention only");
        assert_eq!((mine[0].color, mine[0].transparency), (ATTENTION_COLOR, ATTENTION_TRANSPARENCY));
        set_attention(None);

        mark_ai(&mut s, h, true)?;
        assert_eq!(lamb_overlay(s.doc()?, &space, &Options::default()).prims.len(), base, "accepted: no glow");
        Ok(())
    }

    #[test]
    fn the_hover_halo_is_paler_and_attention_wins() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        set_ghost(None);
        set_hover_blocks(Vec::new());
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let name = view_block_name(plan);
        let before: Vec<Handle> = handles(&s, &name)?;
        s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
        s.execute("line", &json!({ "points": [[0, 500], [1000, 500]] }))?;
        let new: Vec<Handle> = handles(&s, &name)?.into_iter().filter(|h| !before.contains(h)).collect();
        let [a, b] = new.as_slice() else { return Err("two lines".into()) };
        let space = Space::Block(name.clone());

        let g0 = cadcraft_render::overlays_generation();
        set_hover_blocks(vec![(name.clone(), vec![*a, *b])]);
        let g1 = cadcraft_render::overlays_generation();
        assert!(g1 > g0, "a change bumps");
        set_hover_blocks(vec![(name.clone(), vec![*a, *b])]);
        assert_eq!(cadcraft_render::overlays_generation(), g1, "the same value does not");
        let list = draw(s.doc()?, &space, &Options::default());
        for h in [a, b] {
            let mine: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == *h).collect();
            assert_eq!(mine.len(), 1, "{:?}", list.prims);
            assert_eq!((mine[0].color, mine[0].transparency), (ATTENTION_COLOR, HOVER_TRANSPARENCY));
        }
        assert!(draw(s.doc()?, &Space::Model, &Options::default()).prims.is_empty(), "only its own block");

        set_attention(Some((name.clone(), vec![*a])));
        let list = draw(s.doc()?, &space, &Options::default());
        let mine: Vec<&DPrim> = list.prims.iter().filter(|p| p.handle == *a).collect();
        assert_eq!(mine.len(), 1, "in both: drawn once");
        assert_eq!(mine[0].transparency, ATTENTION_TRANSPARENCY, "as attention");
        set_attention(None);
        set_hover_blocks(Vec::new());
        assert!(draw(s.doc()?, &space, &Options::default()).prims.is_empty(), "cleared");
        Ok(())
    }

    #[test]
    fn the_assistant_ghost_draws_a_candidate_in_added_green_and_clears() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        set_ghost(None);
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let space = Space::Block(view_block_name(plan));
        let green = |s: &Session| -> std::result::Result<usize, Box<dyn std::error::Error>> {
            Ok(draw(s.doc()?, &space, &Options::default()).prims.iter().filter(|p| p.color == ADDED_COLOR).count())
        };
        assert_eq!(green(&s)?, 0);
        let snapshot = std::sync::Arc::clone(&s.state()?.doc);
        let g0 = cadcraft_render::overlays_generation();
        let r = s.execute(
            crate::assistant::GHOST_ID,
            &json!({ "steps": [
                { "command": "line", "params": { "points": [[0, 0], [1000, 0]] } },
                { "command": "line", "params": { "points": [[0, 500], [1000, 500]] } },
            ] }),
        )?;
        assert_eq!(r, json!({ "shown": 2, "removed": 0 }));
        let g1 = cadcraft_render::overlays_generation();
        assert!(g1 > g0, "generation bumped");
        assert!(green(&s)? >= 2, "ghost prims in ADDED_COLOR");
        assert!(std::sync::Arc::ptr_eq(&s.state()?.doc, &snapshot), "the drawing is untouched");

        let bad = s.execute(crate::assistant::GHOST_ID, &json!({ "steps": [{ "command": "circle", "params": {} }] }));
        assert!(bad.is_err_and(|e| e.to_string().contains("step 1 (circle)")));
        assert_eq!(green(&s)?, 0, "a failing script clears the ghost");

        s.execute(crate::assistant::GHOST_ID, &json!({ "steps": [{ "command": "line", "params": { "points": [[0, 0], [10, 0]] } }] }))?;
        assert!(green(&s)? >= 1);
        let g2 = cadcraft_render::overlays_generation();
        assert_eq!(s.execute(crate::assistant::GHOST_ID, &json!({}))?, json!({ "shown": 0, "removed": 0 }));
        assert!(cadcraft_render::overlays_generation() > g2, "clearing bumps too");
        assert_eq!(green(&s)?, 0, "cleared");
        Ok(())
    }

    /// Every shape drawn in `color` in draw order: its handle and its corners, rounded.
    fn shapes(list: &DisplayList, color: Rgb) -> Vec<(Handle, Vec<[i64; 2]>)> {
        let round = |p: &DPrim| list.points(p).iter().map(|q| [q.x.round() as i64, q.y.round() as i64]).collect();
        list.prims.iter().filter(|p| p.color == color).map(|p| (p.handle, round(p))).collect()
    }

    #[test]
    fn the_assistant_ghost_draws_what_goes_in_red_under_what_comes_in_green() -> R {
        let _g = crate::overlays::underlay::tests::lock();
        set_attention(None);
        set_ghost(None);
        set_hover_blocks(Vec::new());
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let name = view_block_name(plan);
        let before: Vec<Handle> = handles(&s, &name)?;
        s.execute("line", &json!({ "points": [[0, 0], [1000, 0]] }))?;
        s.execute("line", &json!({ "points": [[0, 500], [1000, 500]] }))?;
        let new: Vec<Handle> = handles(&s, &name)?.into_iter().filter(|h| !before.contains(h)).collect();
        let [a, b] = new.as_slice() else { return Err("two lines".into()) };
        let space = Space::Block(name.clone());
        s.set_selection(vec![*b]);
        let (snapshot, undo) = (std::sync::Arc::clone(&s.state()?.doc), s.state()?.undo.len());

        let r = s.execute(
            crate::assistant::GHOST_ID,
            &json!({ "steps": [
                { "command": "erase", "params": { "handles": [a.hex()] } },
                { "command": "move", "params": { "handles": [b.hex()], "delta": [0, 100] } },
                { "command": "line", "params": { "points": [[0, 900], [1000, 900]] } },
            ] }),
        )?;
        assert_eq!(r, json!({ "shown": 2, "removed": 2 }));
        let list = draw(s.doc()?, &space, &Options::default());
        let mut red = shapes(&list, REMOVED_COLOR);
        red.sort();
        assert_eq!(red, [(*a, vec![[0, 0], [1000, 0]]), (*b, vec![[0, 500], [1000, 500]])], "the old places");
        let mut green: Vec<Vec<[i64; 2]>> = shapes(&list, ADDED_COLOR).into_iter().map(|x| x.1).collect();
        green.sort();
        assert_eq!(green, [vec![[0, 600], [1000, 600]], vec![[0, 900], [1000, 900]]], "the new places");
        let last_red = list.prims.iter().rposition(|p| p.color == REMOVED_COLOR);
        assert!(last_red < list.prims.iter().position(|p| p.color == ADDED_COLOR), "green on top");
        assert!(list.prims.iter().all(|p| p.transparency == GHOST_TRANSPARENCY && p.lw >= HALO_MIN_LW));
        assert!(draw(s.doc()?, &Space::Model, &Options::default()).prims.is_empty(), "only its own block");

        assert!(std::sync::Arc::ptr_eq(&s.state()?.doc, &snapshot), "the drawing is untouched");
        assert_eq!((s.selection(), s.state()?.undo.len()), (vec![*b], undo), "and so are the selection and Undo");
        s.execute(crate::assistant::GHOST_ID, &json!({}))?;
        assert!(draw(s.doc()?, &space, &Options::default()).prims.is_empty(), "cleared");

        s.execute("layer.new", &json!({ "name": "OTHER" }))?;
        let steps = json!({ "steps": [{ "command": "properties.set", "params": { "handles": [a.hex()], "layer": "OTHER" } }] });
        assert_eq!(s.execute(crate::assistant::GHOST_ID, &steps)?, json!({ "shown": 1, "removed": 0 }));
        let list = draw(s.doc()?, &space, &Options::default());
        assert!(shapes(&list, REMOVED_COLOR).is_empty(), "a layer change removes nothing");
        assert_eq!(shapes(&list, ADDED_COLOR), [(*a, vec![[0, 0], [1000, 0]])]);
        set_ghost(None);
        Ok(())
    }
}
