//! Panes (LAMB fork patch 9, not to be submitted): each tiled model viewport (VPORTS,
//! [`crate::ModelTiles`]) carries its own space — Model or a block (a LAMB view) — and making a
//! tile current makes its space the edit space.
//!
//! The current tile's space is always `DocState::space`; [`Panes::spaces`] only matters for the
//! other tiles. It is session state, never saved with the drawing. When the tiling changes
//! (VPORTS, or undo of it), every tile but the current one goes back to Model.
//!
//! Relations between two tiles' spaces — the rotation a tile takes to line up with another, where
//! a point in one lands in another (the crosshair), where a locked tile re-centres — are geometry
//! the engine doesn't know: an adapter registers them once ([`register_pane_relations`]) and the
//! canvas reads them through [`Session::tile_rotations`] / [`Session::tile_crosshairs_from`]
//! (from whichever tile the pointer is over; [`Session::tile_crosshairs`] from the current one).
//!
//! Camera lock ([`Panes::locked`], off by default, toggled by LAMB's `panelock`): every view change
//! of the current tile ([`after_view`], from `DocState::set_view`/`set_view_quiet`) re-centres each
//! related tile through [`PaneRelations::centre`] at the same screen scale; unrelated tiles stay.
//! [`Panes::follow`] does the same whatever `locked` says, for an adapter that wants two tiles
//! always aligned (LAMB's reference pane).
//!
//! Between tiles that show different spaces a command chooses its view late ([`ViewHold`]): until it
//! has a point or an object, a click in another tile ([`Session::tile_takes_pick`],
//! [`Session::move_to_tile`]) or typing over one ([`Session::type_into_tile`]) takes it there; after
//! that it stays ([`Session::view_holder`]).

use std::cell::Cell;
use std::sync::OnceLock;

use cadcraft_doc::{Drawing, Handle, Space};
use cadcraft_geom::Vec2;

use crate::pointmod::Frame;
use crate::{DocState, EngineError, Input, Result, Running, Session, Step, guard};

/// The space shown in each tile, for the tiling in `rects`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panes {
    pub rects: Vec<(Vec2, Vec2)>,
    pub spaces: Vec<Space>,
    /// Camera lock: the other tiles follow the current one's centre and scale. Kept across
    /// re-tiling.
    pub locked: bool,
    /// ORTHO and direct distance entry keep to world X/Y instead of the current tile's rotation
    /// ([`Session::ortho_rotation`]; LAMB's `ucsalign`, off = follow the pane, by default). Kept
    /// across re-tiling, never saved.
    pub world_ortho: bool,
    /// The tiles follow each other as under `locked`, whatever `locked` says; set by an adapter
    /// (LAMB's reference pane), kept across re-tiling, never saved.
    pub follow: bool,
}

/// Where a point in one tile's space lands in another's: a point, or (when the other space has an
/// axis the first can't fix, e.g. a plan point in a section has no height) a line through `through`
/// along unit `dir`, both in the other space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaneMap {
    Point(Vec2),
    Line { through: Vec2, dir: Vec2 },
}

/// The relations between two spaces, filled by an adapter (LAMB's `lamb-cadcraft`).
#[derive(Clone, Copy, Debug)]
pub struct PaneRelations {
    /// The rotation (radians) a tile showing the first space takes so the second reads aligned
    /// with it; `None` when the two are unrelated.
    pub rotation: fn(&Drawing, &Space, &Space) -> Option<f64>,
    /// A point in the first space mapped into the second; `None` when unrelated.
    pub map: fn(&Drawing, &Space, &Space, Vec2) -> Option<PaneMap>,
    /// Camera lock: `(from, p, to, to_prev)` — the centre the `to` tile takes when the `from` tile
    /// centres on `p`, given `to`'s previous centre; `None` when unrelated.
    pub centre: fn(&Drawing, &Space, Vec2, &Space, Vec2) -> Option<Vec2>,
}

static RELATIONS: OnceLock<PaneRelations> = OnceLock::new();

/// Register the pane relations. Once per process; a second call is an error.
pub fn register_pane_relations(r: PaneRelations) -> std::result::Result<(), &'static str> {
    RELATIONS.set(r).map_err(|_| "pane relations already registered")
}

/// The registered pane relations, if any.
pub fn pane_relations() -> Option<&'static PaneRelations> {
    RELATIONS.get()
}

/// The spaces a tiled model area can edit: Model, or a block (a view) shown in it.
pub fn tiles_space(sp: &Space) -> bool {
    matches!(sp, Space::Model | Space::Block(_))
}

/// `sp` if it still exists in the drawing, else Model.
fn existing(st: &DocState, sp: Option<&Space>) -> Space {
    match sp {
        Some(Space::Block(name)) if st.doc.block(name).is_some() => Space::Block(name.clone()),
        _ => Space::Model,
    }
}

/// Hook in `Session::activate_tile`, after `st.tiles` holds the new current tile and before its
/// view is set: tile `old` keeps the edit space, tile `new`'s space becomes it.
pub fn on_activate(st: &mut DocState, old: usize, new: usize) {
    if st.panes.rects != st.tiles.rects {
        st.panes = Panes {
            rects: st.tiles.rects.clone(),
            spaces: vec![Space::Model; st.tiles.rects.len()],
            locked: st.panes.locked,
            world_ortho: st.panes.world_ortho,
            follow: st.panes.follow,
        };
    }
    let here = st.space.clone();
    if let Some(slot) = st.panes.spaces.get_mut(old) {
        *slot = here;
    }
    st.space = existing(st, st.panes.spaces.get(new));
    st.mspace = None;
}

/// Hook in `DocState::set_view` / `set_view_quiet`, after the view is stored: with the camera
/// lock (or [`Panes::follow`]) on, each other tile related to the current one's space takes the centre
/// [`PaneRelations::centre`] gives it and the current view's px per mm (heights scaled by the
/// tiles' fraction heights). Unrelated tiles, and everything with no relations registered, stay.
pub fn after_view(st: &mut DocState) {
    if let Some(rel) = pane_relations() {
        follow_view(st, rel);
    }
}

/// [`after_view`] for the relations `rel`.
fn follow_view(st: &mut DocState, rel: &PaneRelations) {
    if !(st.panes.locked || st.panes.follow) || st.mspace.is_some() || !tiles_space(&st.space) {
        return;
    }
    let (tiles, active) = crate::cmd::view::vports::live(st, (1.0, 1.0));
    if tiles.len() < 2 {
        return;
    }
    let rects: Vec<(Vec2, Vec2)> = tiles.iter().map(|t| (t.min, t.max)).collect();
    if st.tiles.rects != rects || st.tiles.views.len() != tiles.len() {
        st.tiles = crate::ModelTiles {
            rects: rects.clone(),
            views: tiles
                .iter()
                .map(|t| crate::View { center: t.center, height: t.height, twist: if t.twist.is_finite() { t.twist } else { 0.0 } })
                .collect(),
            active,
        };
    }
    let panes_synced = st.panes.rects == rects;
    let now = st.view();
    let here = st.space.clone();
    let fh = |i: usize| (rects[i].1.y - rects[i].0.y).max(1e-12);
    for i in (0..tiles.len()).filter(|&i| i != active) {
        let sp = if panes_synced { existing(st, st.panes.spaces.get(i)) } else { Space::Model };
        let prev = st.tiles.views[i];
        if let Some(c) = (rel.centre)(&st.doc, &here, now.center, &sp, prev.center) {
            let v = crate::View { center: c, height: now.height * fh(i) / fh(active), twist: prev.twist };
            if v.center.is_finite() && v.height.is_finite() && v.height > 1e-12 {
                st.tiles.views[i] = v;
            }
        }
    }
}

impl Session {
    /// Turn the camera lock on or off ([`Panes::locked`]); nothing without a drawing.
    pub fn set_panes_locked(&mut self, on: bool) {
        if let Ok(st) = self.state_mut() {
            st.panes.locked = on;
            if on {
                let v = st.view();
                st.set_view_quiet(v);
            }
        }
        self.touch();
    }

    /// Whether the camera lock is on.
    pub fn panes_locked(&self) -> bool {
        self.state().is_ok_and(|st| st.panes.locked)
    }

    /// Make the tiles follow each other whatever the camera lock says ([`Panes::follow`]);
    /// turning it on aligns them at once. Nothing without a drawing.
    pub fn set_panes_follow(&mut self, on: bool) {
        if let Ok(st) = self.state_mut() {
            st.panes.follow = on;
            if on {
                let v = st.view();
                st.set_view_quiet(v);
            }
        }
        self.touch();
    }

    /// Whether the tiles follow each other regardless of the camera lock.
    pub fn panes_follow(&self) -> bool {
        self.state().is_ok_and(|st| st.panes.follow)
    }

    /// ORTHO keeps to world X/Y ([`Panes::world_ortho`]) instead of the current tile's rotation;
    /// nothing without a drawing.
    pub fn set_world_ortho(&mut self, on: bool) {
        if let Ok(st) = self.state_mut() {
            st.panes.world_ortho = on;
        }
        self.touch();
    }

    /// Whether ORTHO keeps to world X/Y.
    pub fn world_ortho(&self) -> bool {
        self.state().is_ok_and(|st| st.panes.world_ortho)
    }

    /// The frame ORTHO and direct distance entry constrain to (radians): the current tile's
    /// [`Session::tile_rotations`] entry, else 0 (no tiles, no relations, a layout, or
    /// [`Panes::world_ortho`]).
    pub fn ortho_rotation(&self) -> f64 {
        if self.world_ortho() {
            return 0.0;
        }
        let Some(a) = self.model_tiles().iter().position(|t| t.active) else { return 0.0 };
        self.tile_rotations().get(a).copied().filter(|r| r.is_finite()).unwrap_or(0.0)
    }

    /// The frame horizontal and vertical mean at the command line (ORTHO, DIMLINEAR), radians: the
    /// current tile's [`Session::ortho_rotation`] when it is turned, else the current UCS's X axis.
    pub fn drafting_rotation(&self) -> f64 {
        let tile = self.ortho_rotation();
        if tile != 0.0 {
            return tile;
        }
        let ucs = self.input_ucs().rotation();
        if ucs.is_finite() { ucs } else { 0.0 }
    }

    /// Each tile's space, one per [`Session::model_tiles`] entry and in its order: the current
    /// tile's is the edit space, the others' what they showed when they were last current (Model
    /// after a re-tiling, or when their block is gone).
    pub fn tile_spaces(&self) -> Vec<Space> {
        let tiles = self.model_tiles();
        let Ok(st) = self.state() else { return Vec::new() };
        let synced = st.panes.rects.len() == tiles.len() && st.panes.rects.iter().zip(&tiles).all(|(r, t)| *r == (t.min, t.max));
        tiles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if t.active {
                    st.space.clone()
                } else if synced {
                    existing(st, st.panes.spaces.get(i))
                } else {
                    Space::Model
                }
            })
            .collect()
    }

    /// Each tile's rotation (radians), one per [`Session::model_tiles`] entry: aligned with the
    /// current tile's space when they are related, else with the first related tile in tile
    /// order, else 0. All 0 with no relations registered.
    pub fn tile_rotations(&self) -> Vec<f64> {
        let spaces = self.tile_spaces();
        let (Some(rel), Ok(d)) = (pane_relations(), self.doc()) else { return vec![0.0; spaces.len()] };
        let active = self.model_tiles().iter().position(|t| t.active);
        (0..spaces.len())
            .map(|i| {
                let first = active.filter(|&a| a != i).and_then(|a| (rel.rotation)(d, &spaces[i], &spaces[a]));
                first.or_else(|| (0..spaces.len()).filter(|&j| j != i).find_map(|j| (rel.rotation)(d, &spaces[i], &spaces[j]))).unwrap_or(0.0)
            })
            .collect()
    }

    /// Where `p` (in the current tile's space) lands in each tile, one per
    /// [`Session::model_tiles`] entry: `None` for the current tile itself and for any tile whose
    /// space is unrelated. All `None` with no relations registered.
    pub fn tile_crosshairs(&self, p: Vec2) -> Vec<Option<PaneMap>> {
        let Some(a) = self.model_tiles().iter().position(|t| t.active) else { return vec![None; self.tile_spaces().len()] };
        self.tile_crosshairs_from(a, p)
    }

    /// Where `p` (in tile `from`'s space) lands in each tile, one per [`Session::model_tiles`]
    /// entry: `None` for tile `from` itself and for any tile whose space is unrelated — the
    /// hover crosshair of whichever tile the pointer is over. All `None` with no relations
    /// registered or `from` out of range.
    pub fn tile_crosshairs_from(&self, from: usize, p: Vec2) -> Vec<Option<PaneMap>> {
        let spaces = self.tile_spaces();
        match self.doc() {
            Ok(d) => crosshairs(pane_relations(), d, &spaces, from, p),
            Err(_) => vec![None; spaces.len()],
        }
    }
}

/// A whole line a point of one view sends into another ([`crossing_lines`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CrossLine {
    pub through: Vec2,
    pub dir: Vec2,
    /// The heading in the point's own view that gives it, if one does.
    pub heading: Option<Vec2>,
    /// `through` is where the point lands.
    pub anchored: bool,
}

/// What `at`, a tracking point in `from`, sends into `to`, shown turned by `turn` (LAMB T766): the
/// line it maps to; or, where it maps to a point, the lines through that along and square to the
/// tile's turned axes, and along each of `headings` (directions in `from`) that maps to a direction.
/// Nothing between unrelated views. Lines can repeat.
pub(crate) fn crossing_lines(rel: &PaneRelations, d: &Drawing, from: &Space, to: &Space, turn: f64, at: Vec2, headings: &[Vec2]) -> Vec<CrossLine> {
    let through = match (rel.map)(d, from, to, at) {
        None => return Vec::new(),
        Some(PaneMap::Line { through, dir }) => return vec![CrossLine { through, dir: dir.normalized(), heading: None, anchored: false }],
        Some(PaneMap::Point(q)) => q,
    };
    let line = |dir: Vec2, heading: Option<Vec2>| CrossLine { through, dir, heading, anchored: true };
    let mut out = vec![line(Vec2::from_angle(turn), None), line(Vec2::from_angle(turn + std::f64::consts::FRAC_PI_2), None)];
    // Far enough along for the direction to keep its precision.
    let step = 1.0 + at.len();
    out.extend(headings.iter().filter_map(|h| match (rel.map)(d, from, to, at + *h * step)? {
        PaneMap::Point(r) if r.dist(through) > 1e-9 * (1.0 + through.len()) => Some(line((r - through).normalized(), Some(*h))),
        _ => None,
    }));
    out
}

impl Session {
    /// Hook in `Session::activate_tile`, once the new tile's space is the edit space: the tracking
    /// points acquired there become the ordinary ones, those of `from` points of another view.
    pub(crate) fn exchange_tracking(&mut self, from: &Space) {
        if let Ok(to) = self.state().map(|st| st.space.clone()) {
            self.tracking.change_view(from, &to);
        }
    }
}

/// Whether a running command may still go to another tile's view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewHold {
    /// It has nothing of a view yet.
    #[default]
    Free,
    /// It read which view is current when it started, and has had no input since: in another view it
    /// starts over.
    Started,
    /// It has a point, an object or a selection of the current view, or read which view that is while
    /// taking an input. [`crate::Interactive::view_free`] can still say otherwise.
    Fixed,
}

impl ViewHold {
    /// The hold after a step that keeps the command running, given what the input was
    /// ([`Session::view_given`]) and what the step read.
    pub(crate) fn after(self, given: Given, reads: &ViewReads) -> ViewHold {
        match given {
            Given::Start if reads.selection.get() => ViewHold::Fixed,
            Given::Start if reads.space.get() => ViewHold::Started,
            Given::Start => self,
            Given::Place => ViewHold::Fixed,
            Given::Other if self == ViewHold::Started || reads.space.get() => ViewHold::Fixed,
            Given::Other => self,
        }
    }
}

/// What a running command was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Given {
    /// Nothing: it starts.
    Start,
    /// A point or objects.
    Place,
    /// A keyword, a number, text, Enter.
    Other,
}

/// Whether the current view, or a selection in it, was read since [`ViewReads::clear`].
#[derive(Debug, Default)]
pub(crate) struct ViewReads {
    space: Cell<bool>,
    selection: Cell<bool>,
}

impl ViewReads {
    pub(crate) fn clear(&self) {
        self.space.set(false);
        self.selection.set(false);
    }
    pub(crate) fn space(&self) {
        self.space.set(true);
    }
    pub(crate) fn selection(&self, sel: &[Handle]) {
        if !sel.is_empty() {
            self.selection.set(true);
        }
    }
}

impl Session {
    /// What `input` gives the running command. What was read before it no longer counts, except at
    /// the start, where creating the command counts too.
    pub(crate) fn view_given(&self, input: Option<&Input>) -> Given {
        let given = match input {
            None => return Given::Start,
            Some(Input::Pick(hs)) if !hs.is_empty() => Given::Place,
            Some(Input::Point(_) | Input::Deferred(_)) if self.wants_place() => Given::Place,
            Some(_) => Given::Other,
        };
        self.view_reads.clear();
        given
    }

    /// Whether the prompt asks for a point or objects.
    fn wants_place(&self) -> bool {
        self.current_prompt().is_some_and(|p| p.accept.point || p.accept.select)
    }

    /// Whether tile `index` is another one than the current, showing another space.
    fn shows_other_space(&self, index: usize) -> bool {
        let spaces = self.tile_spaces();
        let here = self.model_tiles().iter().position(|t| t.active).and_then(|a| spaces.get(a));
        matches!((here, spaces.get(index)), (Some(a), Some(b)) if a != b)
    }

    /// The id of the command that keeps the current view until it ends, if one does. A corner or a
    /// base point given towards the next point counts, before the command itself has it.
    fn holding_view(&self) -> Option<&str> {
        let holds = |r: &&Running| r.view == ViewHold::Fixed && !r.machine.view_free();
        let run = self.running.as_ref()?;
        let begun = self.pending_window.is_some()
            || self.select_mode.as_ref().is_some_and(|m| !m.pts.is_empty())
            || self.point_mods.iter().any(|f| {
                matches!(
                    f,
                    Frame::From { base: Some(_) }
                        | Frame::Mid { first: Some(_), .. }
                        | Frame::Filter { first: Some(_), .. }
                        | Frame::Angle { .. }
                        | Frame::Track { last: Some(_), .. }
                )
            });
        let held = if begun { Some(run) } else { Some(run).filter(holds).or(self.suspended.as_ref().filter(holds)) };
        held.map(|r| r.id.as_str())
    }

    /// The command, as the command line names it, that a click in tile `index` can't take from the
    /// current view. `None`: the click is free to go there, or the tile shows the same space.
    pub fn view_holder(&self, index: usize) -> Option<String> {
        if self.asks_for_tile() || self.lisp_prompt().is_some() || !self.shows_other_space(index) {
            return None;
        }
        self.holding_view().map(str::to_ascii_uppercase)
    }

    /// Whether a click in tile `index` answers the running command there, after
    /// [`Session::move_to_tile`]: the tile shows another space, no view holds the command, and it asks
    /// for a point or objects.
    pub fn tile_takes_pick(&self, index: usize) -> bool {
        self.running.is_some()
            && !self.asks_for_tile()
            && self.lisp_prompt().is_none()
            && !self.realtime_pan_active()
            && !self.realtime_zoom_active()
            && self.wants_place()
            && self.shows_other_space(index)
            && self.holding_view().is_none()
    }

    /// Typed input is about to be taken with the pointer over tile `index`: make that tile current
    /// when it shows another space and nothing holds the current one. With no command running, a
    /// selection holds it: the command typed may act on it. Returns whether the tile changed.
    pub fn type_into_tile(&mut self, index: usize) -> bool {
        // A LISP value still being worked out answers its prompt before the text does.
        self.lisp_settle_answer();
        if self.asks_for_tile() || self.lisp_prompt().is_some() || !self.shows_other_space(index) || self.holding_view().is_some() {
            return false;
        }
        if self.running.is_none() {
            let here = self.space();
            let selected = self.state().is_ok_and(|st| st.selection.iter().any(|h| st.doc.space_of(*h).as_ref() == Some(&here)));
            if selected || self.pending_window.is_some() || self.lisp_waiting() {
                return false;
            }
        }
        self.move_to_tile(index).is_ok()
    }

    /// Make tile `index` current and take the running command there. One that read its view when it
    /// started ([`ViewHold::Started`]) starts over in the new one; where it can't, the tile stays as it
    /// was and this is an error.
    pub fn move_to_tile(&mut self, index: usize) -> Result<()> {
        let from = self.model_tiles().iter().position(|t| t.active);
        self.activate_tile(index)?;
        let Some(id) = self.running.as_ref().filter(|r| r.view == ViewHold::Started).map(|r| r.id.clone()) else { return Ok(()) };
        let Some(factory) = crate::find_command(&id).and_then(|c| c.interactive) else { return Ok(()) };
        // The command said what it has to say when it started; a refusal is told here, in one line.
        let (told, before) = (self.log.len(), self.state()?.doc.clone());
        let fresh = guard::Guarded::create(&id, factory, self).and_then(|mut m| Ok((m.begin(self)?, m)));
        self.log.truncate(told);
        if let (Ok((Step::Continue, machine)), Some(run)) = (fresh, self.running.as_mut()) {
            run.machine = machine;
            return Ok(());
        }
        self.state_mut()?.restore_drawing(before);
        if let Some(i) = from {
            self.activate_tile(i)?;
        }
        Err(EngineError::Other(format!("{} does not work in that view.", id.to_ascii_uppercase())))
    }
}

/// [`Session::tile_crosshairs_from`] for the relations `rel`.
fn crosshairs(rel: Option<&PaneRelations>, d: &Drawing, spaces: &[Space], from: usize, p: Vec2) -> Vec<Option<PaneMap>> {
    let (Some(rel), Some(sf)) = (rel, spaces.get(from)) else { return vec![None; spaces.len()] };
    spaces.iter().enumerate().map(|(i, s)| if i == from { None } else { (rel.map)(d, sf, s, p) }).collect()
}

#[cfg(test)]
mod tests {
    use cadcraft_doc::{Drawing, Space};
    use serde_json::json;

    use crate::*;

    fn b() -> Space {
        Space::Block("B".into())
    }

    /// Two tiles, then block `B` made from a line (its own undo step).
    fn two_tiles_with_block() -> Session {
        let mut s = Session::new();
        s.execute("-vports", &json!({"option": "2"})).unwrap();
        s.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let l = s.doc().unwrap().model.iter().next().unwrap().handle;
        s.execute("block", &json!({ "name": "B", "base": [0, 0], "handles": [l.hex()], "keep": "convert" })).unwrap();
        assert_eq!(s.model_tiles().len(), 2);
        s
    }

    fn enter(s: &mut Session, sp: Space) {
        let st = s.state_mut().unwrap();
        st.space = sp;
        st.mspace = None;
    }

    fn active(s: &Session) -> usize {
        s.model_tiles().iter().position(|t| t.active).unwrap()
    }

    #[test]
    fn activating_a_tile_switches_the_edit_space() {
        let mut s = two_tiles_with_block();
        assert_eq!(active(&s), 0);
        enter(&mut s, b());
        let v0 = View { center: Vec2::new(5.0, 7.0), height: 3.0, twist: 0.0 };
        s.state_mut().unwrap().set_view_quiet(v0);
        assert_eq!(s.model_tiles().len(), 2, "tiles stay while editing a block");
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model]);

        s.activate_tile(1).unwrap();
        assert_eq!(s.space(), Space::Model);
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model]);
        assert_eq!(s.model_tiles()[0].view, v0, "tile 0 keeps its block view");

        s.activate_tile(0).unwrap();
        assert_eq!(s.space(), b());
        assert_eq!(s.state().unwrap().view(), v0, "back in B with tile 0's view");
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model]);
    }

    /// Tile 0 on block `B` and current, tile 1 on model space.
    fn two_views() -> Session {
        let mut s = two_tiles_with_block();
        enter(&mut s, b());
        assert_eq!((active(&s), s.tile_spaces()), (0, vec![b(), Space::Model]));
        s
    }

    fn count(s: &Session, sp: &Space) -> usize {
        s.doc().unwrap().space(sp).unwrap().iter().count()
    }

    #[test]
    fn typing_over_another_view_takes_a_command_without_a_point_there() {
        let mut s = two_views();
        let (in_b, in_model) = (count(&s, &b()), count(&s, &Space::Model));
        assert!(s.type_into_tile(1), "idle");
        assert!(!s.type_into_tile(1), "already there");
        s.cmdline("line").unwrap();
        assert!(s.type_into_tile(0), "no point yet");
        s.cmdline("0,0").unwrap();
        assert!(!s.type_into_tile(1), "a point fixes the view");
        assert_eq!(s.view_holder(1).as_deref(), Some("LINE"));
        s.cmdline("1000,0").unwrap();
        s.cmdline("").unwrap();
        assert_eq!((count(&s, &b()), count(&s, &Space::Model)), (in_b + 1, in_model));
        assert!(s.view_holder(1).is_none() && s.type_into_tile(1), "the command ended");
    }

    #[test]
    fn keywords_and_numbers_leave_a_command_free_and_modifiers_with_a_point_do_not() {
        let mut s = two_views();
        s.cmdline("rectang").unwrap();
        s.cmdline("f").unwrap();
        s.cmdline("2").unwrap();
        assert!(s.tile_takes_pick(1), "{}", s.prompt_text());
        s.cancel();
        s.cmdline("line").unwrap();
        s.cmdline("from").unwrap();
        assert!(s.tile_takes_pick(1), "FROM without its base point");
        s.cmdline("5,5").unwrap();
        assert!(!s.tile_takes_pick(1));
        assert_eq!(s.view_holder(1).as_deref(), Some("LINE"));
        s.cancel();
    }

    #[test]
    fn a_selection_keeps_the_command_started_on_it_in_its_view() {
        let mut s = two_views();
        let h = s.doc().unwrap().space(&b()).unwrap().iter().next().unwrap().handle;
        s.set_selection(vec![h]);
        assert!(!s.type_into_tile(1), "the command typed may act on it");
        s.cmdline("move").unwrap();
        assert_eq!(s.view_holder(1).as_deref(), Some("MOVE"));
        s.cancel();
        assert_eq!(s.selection(), vec![h]);
        s.cmdline("line").unwrap();
        assert!(s.view_holder(1).is_none() && s.type_into_tile(1), "LINE has no use for it");
        s.cancel();
    }

    #[test]
    fn offset_is_free_until_its_object_is_picked() {
        let mut s = two_views();
        let in_model = count(&s, &Space::Model);
        s.cmdline("offset").unwrap();
        s.cmdline("0,0").unwrap();
        assert_eq!(s.view_holder(1).as_deref(), Some("OFFSET"), "between the two distance points");
        s.cmdline("0,3").unwrap();
        assert!(s.view_holder(1).is_none() && s.tile_takes_pick(1));
        s.move_to_tile(1).unwrap();
        s.cmdline("5,500").unwrap();
        assert!(s.view_holder(0).is_none(), "nothing there: {:?}", s.log.last());
        s.move_to_tile(0).unwrap();
        s.cmdline("5,0").unwrap();
        assert_eq!(s.view_holder(1).as_deref(), Some("OFFSET"));
        s.cmdline("5,1").unwrap();
        s.cmdline("").unwrap();
        assert_eq!((count(&s, &b()), count(&s, &Space::Model)), (2, in_model));
        let steps = s.state().unwrap().undo.len();
        s.undo().unwrap();
        assert_eq!((count(&s, &b()), s.state().unwrap().undo.len()), (1, steps - 1), "one undo step");
    }

    #[test]
    fn tiles_of_one_space_behave_as_before() {
        let mut s = two_tiles_with_block();
        assert_eq!(s.tile_spaces(), vec![Space::Model, Space::Model]);
        assert!(!s.type_into_tile(1));
        s.cmdline("line").unwrap();
        assert!(!s.type_into_tile(1) && !s.tile_takes_pick(1));
        s.cmdline("0,0").unwrap();
        assert!(s.view_holder(1).is_none());
        s.click_tile(1).unwrap();
        assert_eq!(active(&s), 1, "in the middle of a command");
        s.cancel();
    }

    #[test]
    fn join_prompts_keep_answering_by_tile() {
        let mut s = two_views();
        s.cmdline("-vports").unwrap();
        s.cmdline("j").unwrap();
        assert!(!s.type_into_tile(1) && !s.tile_takes_pick(1) && s.view_holder(1).is_none(), "{}", s.prompt_text());
        s.cancel();
    }

    #[test]
    fn retiling_resets_the_other_tiles_to_model() {
        let mut s = two_tiles_with_block();
        enter(&mut s, b());
        s.activate_tile(1).unwrap();
        enter(&mut s, b());
        assert_eq!(s.tile_spaces(), vec![b(), b()]);
        s.execute("-vports", &json!({"option": "3", "applyTo": "display"})).unwrap();
        assert_eq!(s.space(), b(), "the current tile keeps its space");
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model, Space::Model]);
        // And activating another tile after the re-tiling finds Model there.
        s.activate_tile(2).unwrap();
        assert_eq!(s.space(), Space::Model);
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model, Space::Model]);
    }

    #[test]
    fn vports_works_while_editing_a_block() {
        let mut s = two_tiles_with_block();
        enter(&mut s, b());
        s.execute("-vports", &json!({"option": "single"})).unwrap();
        assert_eq!(s.space(), b());
        assert!(s.model_tiles().is_empty());
        assert!(s.tile_spaces().is_empty());
    }

    #[test]
    fn unregistered_relations_are_neutral() {
        // The engine's own tests never register relations (only an adapter does).
        let mut s = two_tiles_with_block();
        enter(&mut s, b());
        assert!(super::pane_relations().is_none());
        assert_eq!(s.tile_rotations(), vec![0.0, 0.0]);
        assert_eq!(s.tile_crosshairs(Vec2::new(1.0, 2.0)), vec![None, None]);
    }

    #[test]
    fn crosshairs_map_from_any_tile() {
        // A local relation (the process-wide registry stays empty in the engine's tests): Model
        // → B is a point shifted by (1, 0); B → Model a vertical line; nothing else relates.
        fn map(_: &Drawing, a: &Space, b: &Space, p: Vec2) -> Option<super::PaneMap> {
            match (a, b) {
                (Space::Model, Space::Block(_)) => Some(super::PaneMap::Point(p + Vec2::new(1.0, 0.0))),
                (Space::Block(_), Space::Model) => Some(super::PaneMap::Line { through: p, dir: Vec2::new(0.0, 1.0) }),
                _ => None,
            }
        }
        let rel = super::PaneRelations { rotation: |_, _, _| None, map, centre: |_, _, _, _, _| None };
        let s = two_tiles_with_block();
        let d = s.doc().unwrap();
        let spaces = [b(), Space::Model, Space::Model];
        let p = Vec2::new(2.0, 3.0);
        assert_eq!(
            super::crosshairs(Some(&rel), d, &spaces, 0, p),
            vec![
                None,
                Some(super::PaneMap::Line { through: p, dir: Vec2::new(0.0, 1.0) }),
                Some(super::PaneMap::Line { through: p, dir: Vec2::new(0.0, 1.0) })
            ]
        );
        assert_eq!(super::crosshairs(Some(&rel), d, &spaces, 1, p), vec![Some(super::PaneMap::Point(Vec2::new(3.0, 3.0))), None, None]);
        assert_eq!(super::crosshairs(Some(&rel), d, &spaces, 7, p), vec![None, None, None]);
        assert_eq!(super::crosshairs(None, d, &spaces, 0, p), vec![None, None, None]);
        // The session's own: `tile_crosshairs` is `tile_crosshairs_from` the current tile.
        assert_eq!(s.tile_crosshairs(p), s.tile_crosshairs_from(active(&s), p));
        assert_eq!(s.tile_crosshairs_from(1, p), vec![None, None]);
    }

    #[test]
    fn lock_without_relations_leaves_other_tiles() {
        let mut s = two_tiles_with_block();
        let before = s.model_tiles()[1].view;
        assert!(!s.panes_locked(), "off by default");
        s.set_panes_locked(true);
        assert!(s.panes_locked());
        assert!(s.state_mut().unwrap().set_view(View { center: Vec2::new(123.0, -45.0), height: 7.0, twist: 0.0 }));
        s.state_mut().unwrap().set_view_quiet(View { center: Vec2::new(-9.0, 4.0), height: 2.0, twist: 0.0 });
        assert_eq!(s.model_tiles()[1].view, before);
        assert_eq!(s.model_tiles()[0].view.center, Vec2::new(-9.0, 4.0));
    }

    #[test]
    fn world_ortho_survives_retiling_and_rotation_is_zero_without_relations() {
        let mut s = two_tiles_with_block();
        assert!(!s.world_ortho(), "follows the pane by default");
        assert_eq!(s.ortho_rotation(), 0.0);
        assert_eq!(s.drafting_settings().ortho_rotation, 0.0);
        s.set_world_ortho(true);
        s.execute("-vports", &json!({"option": "3"})).unwrap();
        s.activate_tile(1).unwrap();
        assert!(s.world_ortho(), "kept across re-tiling");
        assert_eq!(s.ortho_rotation(), 0.0);
    }

    #[test]
    fn follow_aligns_the_other_tile_whatever_the_lock() {
        // A local relation: B's centre is Model's shifted by (100, 0), keeping B's previous y.
        let rel = super::PaneRelations {
            rotation: |_, _, _| None,
            map: |_, _, _, _| None,
            centre: |_, from, p, to, prev| match (from, to) {
                (Space::Model, Space::Block(_)) => Some(Vec2::new(p.x + 100.0, prev.y)),
                _ => None,
            },
        };
        let mut s = two_tiles_with_block();
        s.activate_tile(1).unwrap();
        enter(&mut s, b());
        s.activate_tile(0).unwrap();
        assert_eq!(s.tile_spaces(), vec![Space::Model, b()]);
        let before = s.model_tiles()[1].view;
        let v = View { center: Vec2::new(3.0, -7.0), height: 40.0, twist: 0.0 };
        let st = s.state_mut().unwrap();
        st.set_view_quiet(v);
        super::follow_view(st, &rel);
        assert_eq!(s.model_tiles()[1].view, before, "neither lock nor follow: untouched");

        assert!(!s.panes_locked());
        s.set_panes_follow(true);
        assert!(s.panes_follow());
        let st = s.state_mut().unwrap();
        st.set_view_quiet(v);
        super::follow_view(st, &rel);
        let t = s.model_tiles();
        let fh = |i: usize| t[i].max.y - t[i].min.y;
        assert_eq!(t[1].view.center, Vec2::new(103.0, before.center.y), "the shared axis follows, the other keeps its value");
        assert!((t[1].view.height / fh(1) - 40.0 / fh(0)).abs() < 1e-9, "same px per mm");

        s.execute("-vports", &json!({"option": "3"})).unwrap();
        assert!(s.panes_follow(), "kept across re-tiling");
        s.set_panes_follow(false);
        assert!(!s.panes_follow());
    }

    #[test]
    fn a_deleted_block_shows_as_model() {
        let mut s = two_tiles_with_block();
        enter(&mut s, b());
        s.activate_tile(1).unwrap();
        assert_eq!(s.tile_spaces(), vec![b(), Space::Model]);
        s.undo().unwrap(); // the BLOCK that made B
        assert!(s.doc().unwrap().block("B").is_none());
        assert_eq!(s.tile_spaces(), vec![Space::Model, Space::Model]);
        s.activate_tile(0).unwrap();
        assert_eq!(s.space(), Space::Model);
    }
}
