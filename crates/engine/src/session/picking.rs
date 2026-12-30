use super::{Bounds2, Drawing, Entity, Handle, Input, PendingWindow, Result, Session, Space, Vec2, Vec3, cmd, idle_pick, select, travel};
use cadcraft_doc::EntityKind;
use cadcraft_geom::Mat4;

impl Session {
    // ---------------- picking without a command ----------------

    /// Open a selection window with one corner at `corner`, for press-and-drag selection
    /// (AutoCAD's PICKDRAG = 2: a drag opens the window wherever it starts, even over an object;
    /// the next point, where the drag ends, closes it). Only while objects are being selected: no
    /// command running, or a command asking for objects. Returns whether a window was opened.
    pub fn begin_window(&mut self, corner: Vec2) -> bool {
        // The drag comes after the value the frames are working out: that value answers its
        // prompt first, and may be the corner of a window of its own or end the command.
        self.lisp_settle_answer();
        let during_command = self.running.is_some();
        // A release still to come from an earlier press is not for this window.
        self.idle_press_state = None;
        if !self.settings.pickdrag || !corner.is_finite() || (during_command && !self.current_prompt().is_some_and(|p| p.accept.select)) {
            return false;
        }
        self.pending_window = Some(PendingWindow { corner, during_command });
        true
    }

    /// Whether a selection window from `corner` to `p` is a crossing window: it was dragged
    /// leftwards on screen (in a twisted view, not along the drawing's X axis).
    pub fn window_is_crossing(&self, corner: Vec2, p: Vec2) -> bool {
        let twist = self.state().map_or(0.0, |st| st.view().twist);
        (p - corner).rotate(twist).x < 0.0
    }

    /// The corners, in drawing coordinates, of the selection window dragged from `corner` to `p`:
    /// a rectangle aligned with the screen, so in a twisted view it is turned in the drawing.
    pub fn window_corners(&self, corner: Vec2, p: Vec2) -> [Vec2; 4] {
        let twist = self.state().map_or(0.0, |st| st.view().twist);
        let d = (p - corner).rotate(twist);
        [Vec2::new(0.0, 0.0), Vec2::new(d.x, 0.0), d, Vec2::new(0.0, d.y)].map(|v| corner + v.rotate(-twist))
    }

    /// [`Self::window_corners`] when the window is turned in the drawing; `None` at a whole number
    /// of quarter turns, where it is the box between the two corners.
    pub(super) fn turned_corners(&self, corner: Vec2, p: Vec2) -> Option<[Vec2; 4]> {
        let twist = self.state().map_or(0.0, |st| st.view().twist);
        // The rounding a twist set as an angle in degrees carries.
        let quarter_turns = twist / std::f64::consts::FRAC_PI_2;
        let square = !twist.is_finite() || (quarter_turns - quarter_turns.round()).abs() < 1e-9;
        (!square).then(|| self.window_corners(corner, p))
    }

    /// The area of a selection window dragged from `corner` to `p`: the box between the two
    /// corners, or a turned rectangle ([`Self::turned_corners`]).
    fn drag_window_area(&self, corner: Vec2, p: Vec2) -> select::SelectArea {
        match self.turned_corners(corner, p) {
            None => select::SelectArea::Box(Bounds2::new(corner, p)),
            Some(corners) => select::SelectArea::Polygon(corners.to_vec()),
        }
    }

    /// The objects a selection window dragged from `corner` to `p` takes: what its area
    /// ([`Self::drag_window_area`]) takes.
    pub(super) fn drag_window_hits(&self, corner: Vec2, p: Vec2) -> Result<Vec<Handle>> {
        let crossing = self.window_is_crossing(corner, p);
        let (space, frozen) = (self.space(), self.viewport_frozen());
        Ok(match self.drag_window_area(corner, p) {
            select::SelectArea::Box(bx) => select::select_window_in(&*self.pick_doc()?, &space, frozen, bx, crossing),
            select::SelectArea::Polygon(_) => {
                select::select_turned_window_in(&*self.pick_doc()?, &space, frozen, &self.window_corners(corner, p), crossing)
            }
        })
    }

    /// A click with no command running: [`Self::idle_press`], then [`Self::idle_release`].
    pub fn idle_click(&mut self, p: Vec2, shift: bool) -> Result<()> {
        self.idle_press(p, shift)?;
        self.idle_release();
        Ok(())
    }

    /// The press that opened a selection window with no command running came up as a click and not
    /// as a drag. The window waits for its other corner; with PICKDESELECT on, no Shift at the press
    /// and objects selected, the click clears the selection instead. Nothing is cleared when input
    /// since the press changed the selection or the active document, or another press or drag came.
    pub fn idle_release(&mut self) {
        let Some((uid, selected)) = self.idle_press_state.take() else { return };
        if self.settings.pickdeselect
            && self.state().is_ok_and(|st| st.uid == uid && st.selection == selected)
            && self.running.is_none()
            && self.pending_window.as_ref().is_some_and(|w| !w.during_command)
            && !self.selection().is_empty()
        {
            self.pending_window = None;
            self.set_selection(Vec::new());
        }
    }

    /// A press with no command running: pick/toggle objects or start a selection window.
    ///
    /// PICKADD on (the default): picks add to the selection and Shift removes. PICKADD off: each pick
    /// replaces the selection and Shift adds (Shift+pick on a selected object removes it).
    pub fn idle_press(&mut self, p: Vec2, shift: bool) -> Result<()> {
        // A click comes after the value the frames are working out, as every input does.
        self.lisp_settle_answer();
        let r = self.idle_click_inner(p, shift);
        self.settle_travel();
        r
    }

    fn idle_click_inner(&mut self, p: Vec2, shift: bool) -> Result<()> {
        self.idle_press_state = None;
        let space = self.space();
        let pickadd = self.settings.pickadd;
        if let Ok(st) = self.state_mut() {
            st.set_picked(None);
        }
        if let Some(pw) = self.pending_window.take() {
            let crossing = self.window_is_crossing(pw.corner, p);
            let (bounds, corners) = (Bounds2::new(pw.corner, p), self.turned_corners(pw.corner, p));
            let hits = self.drag_window_hits(pw.corner, p)?;
            let hs = cmd::groups::expand(self, hits.clone());
            let before = self.selection_to_add_to(shift);
            let mut sel = before.clone();
            let removing = shift && pickadd;
            if removing {
                sel.retain(|h| !hs.contains(h));
            } else {
                sel.extend(hs.iter().copied());
            }
            if pickadd || shift {
                self.select_keeping_windows(sel);
            } else {
                self.set_selection(sel);
            }
            // STRETCH stretches only the objects the window hit; the rest of their groups come
            // into the selection and move whole.
            if !removing {
                let area = self.drag_window_area(pw.corner, p);
                self.state_mut()?.add_window(area, hits, &before);
            }
            // LAMB fork patch 19: the adapter's box observer ([`travel`]).
            self.tell_box(&hs, travel::SelBox { bounds, corners, crossing, removing });
            return Ok(());
        }
        let ap = self.pixel_size() * self.settings.pickbox.max(1.0) * 1.5;
        match select::pick_in(&*self.pick_doc()?, &space, self.viewport_frozen(), p, ap) {
            Some(h) => self.idle_pick(h, shift),
            None => {
                // LAMB fork: an adapter's idle-pick hook may claim an empty click ([`idle_pick`]).
                if !shift
                    && let Some(hook) = idle_pick::idle_pick()
                    && let Some(res) = hook(self, p, ap)
                {
                    match res {
                        idle_pick::IdlePicked::Pick(key) => {
                            self.set_selection(vec![]);
                            if let Ok(st) = self.state_mut() {
                                st.set_picked(Some((space, key)));
                            }
                        }
                        // The hook acted on the click itself: selection and window untouched.
                        idle_pick::IdlePicked::Consumed => {}
                    }
                    return Ok(());
                }
                self.pending_window = Some(PendingWindow { corner: p, during_command: false });
                if !shift {
                    self.idle_press_state = self.state().ok().map(|st| (st.uid, st.selection.clone()));
                }
            }
        }
        Ok(())
    }

    /// The selection an idle pick or box adds to: with PICKADD off and no Shift it starts a new one,
    /// and the travel set goes with the old (LAMB fork patch 19, [`travel`]).
    fn selection_to_add_to(&mut self, shift: bool) -> Vec<Handle> {
        if self.settings.pickadd || shift {
            return self.stored_selection();
        }
        self.set_travel(Vec::new());
        Vec::new()
    }

    /// An idle click that picked `h`, with [`Self::idle_press`]'s PICKADD and Shift rules.
    fn idle_pick(&mut self, h: Handle, shift: bool) {
        let pickadd = self.settings.pickadd;
        // With group selection the object's selectable groups come (or go) with it.
        let hs = cmd::groups::expand(self, vec![h]);
        let mut sel = self.selection_to_add_to(shift);
        let had = sel.contains(&h);
        if shift && (pickadd || had) {
            sel.retain(|x| !hs.contains(x));
        } else if !had {
            sel.extend(hs);
        }
        if pickadd || shift {
            self.select_keeping_windows(sel);
        } else {
            self.set_selection(sel);
        }
    }

    /// Whether a click at `p` selects objects by picking: no command running, or a command at
    /// "Select objects" with no selection window or typed mode under way.
    pub fn click_picks(&self) -> bool {
        self.pending_window.is_none()
            && match self.running.as_ref() {
                None => self.lisp_prompt().is_none(),
                Some(r) => self.select_mode.is_none() && r.machine.prompt(self).accept.select,
            }
    }

    /// The objects under the pick box at `p` when selection cycling is on and more than one is
    /// there: what a click at `p` would choose between.
    fn cycling_hits(&self, p: Vec2) -> Vec<Handle> {
        if !self.settings.selection_cycling {
            return Vec::new();
        }
        let hs = self.pick_candidates(p);
        if hs.len() > 1 { hs } else { Vec::new() }
    }

    /// Every object under the pick box at `p`, nearest first, when a click there picks objects
    /// (empty otherwise): what Shift+Space steps the highlight through.
    pub fn pick_candidates(&self, p: Vec2) -> Vec<Handle> {
        if !self.click_picks() {
            return Vec::new();
        }
        let ap = self.pixel_size() * self.settings.pickbox.max(1.0) * 1.5;
        let _locked = select::LockedPicking::allow(self.prompt_takes_locked());
        self.pick_doc().map(|d| select::pick_all_in(&d, &self.space(), self.viewport_frozen(), p, ap)).unwrap_or_default()
    }

    /// Whether selection cycling marks `p` with its badge (SELECTIONCYCLING 1 or 2): overlapping
    /// objects a click there would choose between.
    pub fn cycling_badge(&self, p: Vec2) -> bool {
        self.settings.selection_cycling_display >= 1 && !self.cycling_hits(p).is_empty()
    }

    /// The objects a click at `p` lists to choose from (SELECTIONCYCLING 2), nearest first; empty
    /// when the click should pick as usual.
    pub fn cycling_candidates(&self, p: Vec2) -> Vec<Handle> {
        if self.settings.selection_cycling_display < 2 {
            return Vec::new();
        }
        self.cycling_hits(p)
    }

    /// Pick `h` from the selection cycling list, as a click on it alone would have: into the
    /// command at "Select objects", else into the selection (Shift as for [`Self::idle_press`]).
    pub fn pick_cycled(&mut self, h: Handle, shift: bool) -> Result<()> {
        // Whether a command takes the pick is known once the value the frames are working out
        // has answered its prompt: that value can end the command.
        self.lisp_settle_answer();
        // The list may be older than an undo or an erase.
        if self.doc()?.entity(h).is_none() {
            return Ok(());
        }
        if self.running.is_some() {
            let hs = {
                let _locked = select::LockedPicking::allow(self.prompt_takes_locked());
                cmd::groups::expand(self, vec![h])
            };
            return self.input(Input::Pick(hs));
        }
        self.idle_pick(h, shift);
        self.settle_travel();
        Ok(())
    }

    /// Whether the running command's prompt takes objects on locked layers
    /// ([`crate::Prompt::takes_locked`], LAMB fork patch 67). Not [`Session::current_prompt`], which
    /// is a typed selection mode's own prompt while that collects its points.
    pub fn prompt_takes_locked(&self) -> bool {
        self.lisp_prompt().is_none() && self.running.as_ref().is_some_and(|r| r.machine.prompt(self).takes_locked)
    }

    /// The object under `p` that a click there would pick, by the running command's prompt or by
    /// none: what the pointer highlights.
    pub fn pick_under(&self, p: Vec2, aperture: f64) -> Option<Handle> {
        let st = self.state().ok()?;
        let _locked = select::LockedPicking::allow(self.prompt_takes_locked());
        select::pick_in(&st.pick_doc(), &st.edit_space(), st.viewport_frozen(), p, aperture)
    }

    /// Remember the selection used by a command as "Previous".
    pub fn remember_selection(&mut self, sel: &[Handle]) {
        if let Ok(st) = self.state_mut() {
            st.previous_selection = sel.to_vec();
        }
    }

    // ---------------- one object by name ----------------

    /// Give the running command an object by name, as AutoLISP's `command` does with an entity
    /// name or an `entsel` list (name and point). A prompt picking one object with a point
    /// (BREAK's "Select object", MEASURE's "Select object to measure"…) takes the point, and a
    /// pick there finds that object ([`Session::pick_object`]) wherever it lies. A bare name
    /// stands at the object's DXF group 10 point (a line's start, a circle's centre, a
    /// polyline's first vertex), the point AutoCAD picks it at. The name holds for that input
    /// only: a later pick at the same point finds what lies there. Other prompts take the object
    /// as a pick.
    pub fn input_object(&mut self, h: Handle, at: Option<Vec2>) -> Result<()> {
        // What the prompt takes is read once the value the frames are working out has answered
        // its own prompt: the object is for the prompt after it.
        self.lisp_settle_answer();
        let one = self.current_prompt().is_some_and(|p| p.accept.point && !p.accept.select && p.picks_objects());
        let p = if one { at.or_else(|| self.doc().ok().and_then(|d| group_10(d, d.entity(h)?))) } else { None };
        let Some(p) = p.filter(|p| p.is_finite()) else { return self.input(Input::Pick(vec![h])) };
        self.pick_hint = Some((h, p));
        let r = self.input(Input::Point(p));
        self.pick_hint = None;
        r
    }

    /// The object a prompt picking one object finds at `p` in `space`: the one named for that
    /// point ([`Session::input_object`]), which is none when it lies in another space, else the
    /// object under `p` within `aperture`. Inside an MSPACE viewport a pick in model space finds
    /// what that viewport draws: not the objects on the layers frozen in it.
    pub fn pick_object(&self, space: &Space, p: Vec2, aperture: f64) -> Result<Option<Handle>> {
        let d = self.doc()?;
        if let Some((h, q)) = self.pick_hint
            && q == p
        {
            return Ok((d.space_of(h).as_ref() == Some(space)).then_some(h));
        }
        // The viewport shows model space only: its frozen layers hide nothing on the sheet.
        let frozen = if *space == Space::Model { self.viewport_frozen() } else { &[] };
        Ok(select::pick_in(&*self.pick_doc()?, space, frozen, p, aperture))
    }
}

/// An object's DXF group 10 point: the first point of its entity list, or its first grip where
/// entity lists are not built in. An arc's is its centre as the drawing holds it: the writer gives
/// one facing down as seen from below, which is not where the arc lies.
pub(crate) fn group_10(d: &Drawing, e: &Entity) -> Option<Vec2> {
    if let cadcraft_doc::EntityKind::Arc(a) = &e.kind {
        return Some(a.center.xy());
    }
    let Some(codec) = cmd::file::entity_codec() else { return e.kind.grips().first().copied() };
    let (_, tags) = (codec.groups)(d, e);
    let i = tags.iter().position(|t| t.code == 10)?;
    let y = tags.get(i + 1).filter(|t| t.code == 20)?;
    let p = Vec2::new(tags[i].value.as_f64(), y.value.as_f64());
    // A circle, arc, solid or trace in a tilted plane is listed in that plane's own coordinates, with
    // its normal (210): the point the pick stands at is the world one.
    if !matches!(e.kind, EntityKind::Circle(_) | EntityKind::Arc(_) | EntityKind::Solid(_) | EntityKind::Trace(_)) {
        return Some(p);
    }
    let get = |code: i32| tags.iter().find(|t| t.code == code).map(|t| t.value.as_f64());
    let (Some(nx), Some(ny), Some(nz)) = (get(210), get(220), get(230)) else { return Some(p) };
    let z = tags.get(i + 2).filter(|t| t.code == 30).map_or(0.0, |t| t.value.as_f64());
    let w = Mat4::ocs(Vec3::new(nx, ny, nz)).apply(Vec3::new(p.x, p.y, z));
    Some(Vec2::new(w.x, w.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::file::{EntityCodec, set_entity_codec};

    #[test]
    fn a_tilted_circle_is_named_at_its_world_centre() {
        set_entity_codec(EntityCodec { groups: cadcraft_io::entity_groups, entity: cadcraft_io::entity_from_groups });
        let mut s = Session::new();
        let h = s.add_entity(EntityKind::Circle(cadcraft_doc::Circle { center: Vec3::new(3.0, -5.0, 4.0), radius: 2.0 })).unwrap();
        let d = s.doc().unwrap();
        let mut e = (**d.entity(h).unwrap()).clone();
        // Plane normal (0,-1,0): object (3,4,5) is world (3,-5,4).
        e.common.extrusion = Vec3::new(0.0, -1.0, 0.0);
        let p = group_10(d, &e).unwrap();
        assert!((p.x - 3.0).abs() < 1e-9 && (p.y + 5.0).abs() < 1e-9, "{p:?}");
    }
}
