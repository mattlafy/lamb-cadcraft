//! Link-travel set hook (LAMB fork patch 19, not to be submitted): the ids an adapter attached to
//! the current selection (LAMB: the links that travel with the next MOVE/STRETCH), picked by
//! selection boxes.
//!
//! `DocState::travel` is session state — never saved, not in undo snapshots. [`Session::travel`]
//! reads it, [`Session::set_travel`] replaces it. The adapter registers one [`BoxObserver`]
//! ([`register_box_observer`]). It is called with the [`SelBox`] each time a selection box closes,
//! after the selection is set: an idle box ([`Session::idle_click`]), a box or typed W/C/BOX window
//! at a command's `Select objects:` prompt, and STRETCH's own. Removal boxes (Shift, or `Remove
//! objects:`) say so in `removing`. While the set is not empty, every idle click also calls it with
//! an empty removal box, which picks nothing, so the adapter can drop ids whose objects are no
//! longer selected. Fences and polygons do not call it. A selection that replaces the last one
//! (PICKADD off) empties the set first.
//!
//! The set dies with the selection: at the quiet points — the end of an idle click, Esc with no
//! command, and after the after-command observers of a finished command — it is cleared when the
//! selection is empty. Not in `set_selection`: MOVE empties the selection mid-run, before the
//! observers that read the set have run.
//!
//! A grip edit has a set of its own: it starts with every id of the objects it moves, or with none
//! ([`Session::grip_carries_links`], flipped by [`Session::toggle_grip_links`]), and the set of
//! before comes back when it ends. With no observer registered none of this happens.
//!
//! While a command with a travel set places objects, the [`MovedObserver`] is told how a pick at the
//! cursor would leave them, so the adapter can preview what travels with them.

use std::sync::OnceLock;

use cadcraft_doc::{EntityKind, Handle};
use cadcraft_geom::{Bounds2, Vec2};

use crate::Session;

/// A selection box that closed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelBox {
    /// The box between its two picked corners.
    pub bounds: Bounds2,
    /// Its corners in order, when it is turned in the drawing (dragged in a twisted view).
    pub corners: Option<[Vec2; 4]>,
    /// It takes what it touches, not only what it encloses.
    pub crossing: bool,
    /// It takes objects out of the selection.
    pub removing: bool,
}

/// `(session, handles the box found, the box)`, called after the selection is set. No box: the
/// set becomes every id of those handles (`execute`'s `carryLinks`).
pub type BoxObserver = fn(&mut Session, &[Handle], Option<SelBox>);

static OBSERVER: OnceLock<BoxObserver> = OnceLock::new();

/// Register the selection-box observer. Once per process; a second call is an error.
pub fn register_box_observer(f: BoxObserver) -> Result<(), &'static str> {
    OBSERVER.set(f).map_err(|_| "box observer already registered")
}

/// The registered observer, if any.
pub fn box_observer() -> Option<BoxObserver> {
    OBSERVER.get().copied()
}

impl Session {
    /// Tell the registered observer, if any, that `bx` closed over `handles`.
    pub(crate) fn tell_box(&mut self, handles: &[Handle], bx: SelBox) {
        if let Some(f) = box_observer() {
            f(self, handles, Some(bx));
        }
    }
    /// The quiet point after an idle click: the set goes with an empty selection, and the observer
    /// drops what no longer belongs to the rest.
    pub(crate) fn settle_travel(&mut self) {
        self.drop_travel_if_unselected();
        if self.state().is_ok_and(|st| !st.travel.is_empty()) {
            self.tell_box(&[], SelBox { bounds: Bounds2::EMPTY, corners: None, crossing: false, removing: true });
        }
    }
}

/// What a grip edit changed in the travel set, from its start to its end.
pub(crate) struct GripLinks {
    /// The drawing it runs in, and the set that drawing had.
    uid: u64,
    held: Vec<u64>,
    /// The objects the edit moves in its current mode.
    handles: Vec<Handle>,
}

impl Session {
    /// The running grip edit moves `handles`: seed the travel set for them, putting the set of
    /// before the edit aside the first time.
    pub(crate) fn seed_grip_links(&mut self, handles: Vec<Handle>) {
        let Some(observer) = box_observer() else { return };
        let Ok(now) = self.state().map(|st| (st.uid, st.travel.clone())) else { return };
        let (uid, held) = self.grip_links.take().map_or(now, |g| (g.uid, g.held));
        if self.grip_carries_links {
            observer(self, &handles, None);
        } else {
            self.set_travel(Vec::new());
        }
        self.grip_links = Some(GripLinks { uid, held, handles });
    }

    /// Whether a grip edit is moving objects, its after-command observers included, with an
    /// adapter registered to carry their links.
    pub fn grip_edit_has_links(&self) -> bool {
        self.grip_links.is_some()
    }

    /// Flip whether this grip edit, and those after it, bring the links along. Only while one runs.
    pub fn toggle_grip_links(&mut self) {
        if self.running.as_ref().is_none_or(|r| r.id != "grip") {
            return;
        }
        let Some(handles) = self.grip_links.as_ref().map(|g| g.handles.clone()) else { return };
        self.grip_carries_links = !self.grip_carries_links;
        self.seed_grip_links(handles);
        self.echo(if self.grip_carries_links { "Links come along" } else { "Links stay behind" });
    }

    /// The grip edit is over: the set it put aside comes back, less what no longer belongs to it.
    pub(crate) fn restore_grip_links(&mut self) {
        let Some(g) = self.grip_links.take() else { return };
        if let Some(st) = self.docs.iter_mut().find(|d| d.uid == g.uid) {
            st.set_travel_ids(g.held);
        }
        self.settle_travel();
    }
}

/// `(session, each object as a pick at the cursor would leave it)` ([`crate::Interactive::moved`]):
/// called as the running command's preview is computed, when the cursor or the travel set changed or
/// the command took an input since. With nothing moved or an empty travel set the list is empty, and
/// told once; so it is when the command ends.
pub type MovedObserver = fn(&Session, &[(Handle, EntityKind)]);

static MOVED_OBSERVER: OnceLock<MovedObserver> = OnceLock::new();

/// Register the moved-objects observer. Once per process; a second call is an error.
pub fn register_moved_observer(f: MovedObserver) -> Result<(), &'static str> {
    MOVED_OBSERVER.set(f).map_err(|_| "moved observer already registered")
}

/// What the moved-objects observer was last told.
#[derive(Default)]
pub(crate) struct MovedTold {
    /// The drawing, cursor and travel set it was told for; `None` once a command took an input.
    at: Option<(u64, Vec2, Vec<u64>)>,
    /// The list was not empty.
    shown: bool,
}

impl Session {
    /// Tell the observer what a pick at `cursor` would move, unless it was already told.
    pub(crate) fn tell_moved(&self, cursor: Vec2) {
        let Some(f) = MOVED_OBSERVER.get() else { return };
        let Ok(st) = self.state() else { return };
        let at = Some((st.uid, cursor, st.travel.clone()));
        if self.moved_told.borrow().at == at {
            return;
        }
        let moved = match &self.running {
            Some(r) if !st.travel.is_empty() => r.machine.moved(self, cursor),
            _ => Vec::new(),
        };
        let shown = self.moved_told.replace(MovedTold { at, shown: !moved.is_empty() }).shown;
        if shown || !moved.is_empty() {
            f(self, &moved);
        }
    }

    /// The running command takes an input: the same cursor may now move something else.
    pub(crate) fn forget_moved(&self) {
        self.moved_told.borrow_mut().at = None;
    }

    /// The command ended: nothing is being moved.
    pub(crate) fn clear_moved(&self) {
        if self.moved_told.take().shown
            && let Some(f) = MOVED_OBSERVER.get()
        {
            f(self, &[]);
        }
    }
}

/// Told the new travel set whenever `DocState::travel` changes value (and only then) — an adapter
/// that draws the set (LAMB: the travel ring) mirrors it from here.
pub type TravelObserver = fn(&[u64]);

static TRAVEL_OBSERVER: OnceLock<TravelObserver> = OnceLock::new();

/// Register the travel-set observer. Once per process; a second call is an error.
pub fn register_travel_observer(f: TravelObserver) -> Result<(), &'static str> {
    TRAVEL_OBSERVER.set(f).map_err(|_| "travel observer already registered")
}

/// The registered travel-set observer, if any.
pub fn travel_observer() -> Option<TravelObserver> {
    TRAVEL_OBSERVER.get().copied()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use cadcraft_doc::Space;
    use cadcraft_geom::Vec2;
    use serde_json::json;

    use super::*;

    /// The test observer only acts in block `TRAVELTEST`, so other engine tests' boxes are
    /// untouched by it: a crossing box adds the values of the handles it found, a removal box
    /// takes them out, no box sets them. Every call is kept in `BOXES`.
    fn observer(s: &mut Session, handles: &[Handle], bx: Option<SelBox>) {
        if s.space() != Space::Block("TRAVELTEST".into()) {
            return;
        }
        BOXES.with(|b| b.borrow_mut().push((handles.to_vec(), bx)));
        let mut set = s.travel();
        match bx {
            None => set = handles.iter().map(|h| h.0).collect(),
            Some(b) if b.removing => set.retain(|id| !handles.contains(&Handle(*id))),
            Some(b) if b.crossing => set.extend(handles.iter().map(|h| h.0)),
            Some(_) => {}
        }
        s.set_travel(set);
    }
    thread_local! {
        static BOXES: std::cell::RefCell<Vec<(Vec<Handle>, Option<SelBox>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn boxes() -> Vec<(Vec<Handle>, Option<SelBox>)> {
        BOXES.with(|b| std::mem::take(&mut *b.borrow_mut()))
    }
    fn sel_box(a: (f64, f64), b: (f64, f64), crossing: bool, removing: bool) -> Option<SelBox> {
        Some(SelBox { bounds: Bounds2::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1)), corners: None, crossing, removing })
    }

    /// A session editing block `TRAVELTEST` (a line from 0,0 to 10,0), with the test observer.
    fn session() -> (Session, Handle) {
        let _ = register_box_observer(observer);
        let mut s = Session::new();
        s.execute("line", &json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let l = s.doc().unwrap().model.iter().next().unwrap().handle;
        s.execute("block", &json!({ "name": "TRAVELTEST", "base": [0, 0], "handles": [l.hex()], "keep": "delete" })).unwrap();
        let st = s.state_mut().unwrap();
        st.space = Space::Block("TRAVELTEST".into());
        st.mspace = None;
        let h = s.doc().unwrap().block("TRAVELTEST").unwrap().entities.iter().next().unwrap().handle;
        (s, h)
    }

    /// A box from `a` to `b`, opened over empty space.
    fn boxed(s: &mut Session, a: (f64, f64), b: (f64, f64), shift: bool) {
        assert!(s.begin_window(Vec2::new(a.0, a.1)));
        s.idle_click(Vec2::new(b.0, b.1), shift).unwrap();
    }

    #[test]
    fn a_second_registration_is_refused() {
        let _ = register_box_observer(observer);
        assert!(register_box_observer(observer).is_err());
    }

    thread_local! {
        /// Travel-set changes the travel observer saw on this test's thread.
        static TOLD: std::cell::RefCell<Vec<Vec<u64>>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn travel_seen(ids: &[u64]) {
        TOLD.with(|t| t.borrow_mut().push(ids.to_vec()));
    }

    #[test]
    fn the_travel_observer_counts_only_real_changes() {
        let _ = register_travel_observer(travel_seen);
        assert!(register_travel_observer(travel_seen).is_err());
        let (mut s, h) = session();
        TOLD.with(|t| t.borrow_mut().clear());
        s.set_travel(vec![7]);
        s.set_travel(vec![7]);
        s.set_travel(vec![7, 8]);
        assert_eq!(TOLD.with(|t| t.borrow().clone()), vec![vec![7], vec![7, 8]], "same value twice is told once");
        // Dropped at a quiet point (Esc with an empty selection): told the empty set, once.
        s.set_selection(vec![h]);
        s.cancel();
        s.cancel();
        assert_eq!(TOLD.with(|t| t.borrow().clone()), vec![vec![7], vec![7, 8], vec![]]);
    }

    #[test]
    fn every_idle_box_is_told_after_the_selection_is_set() {
        let (mut s, h) = session();
        boxes();
        // Right to left: crossing, catching the line by touching it.
        boxed(&mut s, (5.0, 5.0), (-5.0, -5.0), false);
        assert_eq!(s.selection(), vec![h]);
        assert_eq!(s.travel(), vec![h.0]);
        assert_eq!(boxes()[0], (vec![h], sel_box((5.0, 5.0), (-5.0, -5.0), true, false)));
        // Left to right over the whole line: a window.
        boxed(&mut s, (-5.0, -5.0), (15.0, 5.0), false);
        assert_eq!(s.selection(), vec![h]);
        assert_eq!(boxes()[0], (vec![h], sel_box((-5.0, -5.0), (15.0, 5.0), false, false)));
        // Shift: a removal box, told too; one over nothing keeps the selection.
        boxed(&mut s, (500.0, 505.0), (495.0, 495.0), true);
        assert_eq!(s.selection(), vec![h]);
        assert_eq!(boxes()[0], (vec![], sel_box((500.0, 505.0), (495.0, 495.0), true, true)));
    }

    #[test]
    fn an_idle_click_prunes_only_a_set_that_holds_something() {
        let (mut s, h) = session();
        boxes();
        s.idle_click(Vec2::new(5.0, 0.0), false).unwrap();
        assert_eq!(s.selection(), vec![h]);
        assert_eq!(boxes(), vec![], "no set, no call");
        s.set_travel(vec![h.0]);
        s.idle_click(Vec2::new(5.0, 0.0), false).unwrap();
        let prune = Some(SelBox { bounds: Bounds2::EMPTY, corners: None, crossing: false, removing: true });
        assert_eq!(boxes(), vec![(vec![], prune)]);
        assert_eq!(s.travel(), vec![h.0]);
        // PICKADD off: the click replaces the selection, and the set with it.
        s.settings.pickadd = false;
        s.idle_click(Vec2::new(5.0, 0.0), false).unwrap();
        assert_eq!(s.selection(), vec![h]);
        assert!(s.travel().is_empty());
    }

    #[test]
    fn a_prompt_box_is_told_like_an_idle_one() {
        use crate::Input::{Keyword, Point};
        for command in ["move", "stretch"] {
            let (mut s, h) = session();
            boxes();
            s.start(command).unwrap();
            let at = |s: &mut Session, x: f64, y: f64| s.input(Point(Vec2::new(x, y))).unwrap();
            at(&mut s, 5.0, 5.0);
            assert_eq!(boxes(), vec![], "{command}: one corner is no box");
            at(&mut s, -5.0, -5.0);
            assert_eq!(boxes(), vec![(vec![h], sel_box((5.0, 5.0), (-5.0, -5.0), true, false))], "{command}");
            assert_eq!(s.travel(), vec![h.0], "{command}");
            s.input(Keyword("W".into())).unwrap();
            at(&mut s, 15.0, 5.0);
            at(&mut s, -5.0, -5.0);
            assert_eq!(boxes(), vec![(vec![h], sel_box((15.0, 5.0), (-5.0, -5.0), false, false))], "{command}: typed W");
            s.input(Keyword("R".into())).unwrap();
            at(&mut s, 5.0, 5.0);
            at(&mut s, -5.0, -5.0);
            assert_eq!(boxes(), vec![(vec![h], sel_box((5.0, 5.0), (-5.0, -5.0), true, true))], "{command}: Remove");
            assert!(s.travel().is_empty(), "{command}");
            s.cancel();
        }
    }

    #[test]
    fn a_grip_edit_seeds_the_set_and_gives_the_old_one_back() {
        use crate::Input::{Enter, Point};
        let (mut s, h) = session();
        s.set_selection(vec![h]);
        s.set_travel(vec![h.0, 7]);
        s.toggle_grip_links();
        assert!(s.grip_carries_links, "nothing to flip without a grip edit");
        s.start_grip_edit(&[(h, 0)]).unwrap();
        assert_eq!(s.travel(), vec![h.0], "the grip's object only");
        assert!(!s.prompt_text().contains("links stay"));
        s.toggle_grip_links();
        assert!(s.travel().is_empty());
        assert_eq!(s.log.last().map(String::as_str), Some("Links stay behind"));
        assert!(s.prompt_text().contains("Specify stretch point (links stay) or ["), "{}", s.prompt_text());
        s.input(Enter).unwrap();
        assert!(s.prompt_text().contains("Specify move point (links stay)"), "{}", s.prompt_text());
        s.cancel();
        assert_eq!(s.travel(), vec![h.0, 7], "cancelled: the set of before");
        // The next edit remembers; flipped back, it brings them again. Placing it ends it too.
        s.start_grip_edit(&[(h, 0)]).unwrap();
        assert!(s.travel().is_empty());
        s.toggle_grip_links();
        assert_eq!(s.travel(), vec![h.0]);
        assert_eq!(s.log.last().map(String::as_str), Some("Links come along"));
        s.input(Point(Vec2::new(0.0, 3.0))).unwrap();
        assert!(s.running.is_none() && !s.grip_edit_has_links());
        assert_eq!(s.travel(), vec![h.0, 7]);
        // MOVE goes by the set, never by the choice.
        s.start("move").unwrap();
        s.toggle_grip_links();
        assert!(s.grip_carries_links);
        s.cancel();
    }

    #[test]
    fn a_grip_edit_carries_what_its_mode_moves() {
        let (mut s, h) = session();
        s.execute("line", &json!({"points": [[0, 20], [10, 20]]})).unwrap();
        let other = s.doc().unwrap().block("TRAVELTEST").unwrap().entities.iter().map(|e| e.handle).find(|x| *x != h).unwrap();
        s.set_selection(vec![h, other]);
        s.start_grip_edit(&[(h, 0)]).unwrap();
        assert_eq!(s.travel(), vec![h.0], "STRETCH moves the hot grip's object");
        s.input(crate::Input::Enter).unwrap();
        assert_eq!(s.travel(), vec![h.0, other.0], "MOVE the whole selection");
        s.cancel();
        assert!(s.travel().is_empty());
        // Typed GRIP: once the grips are picked.
        s.start("grip").unwrap();
        assert!(s.travel().is_empty() && !s.grip_edit_has_links());
        s.input(crate::Input::Point(Vec2::new(0.0, 20.0))).unwrap();
        s.input(crate::Input::Enter).unwrap();
        assert_eq!(s.travel(), vec![other.0]);
        s.cancel();
        assert!(s.travel().is_empty());
    }

    #[test]
    fn the_moved_observer_is_told_once_per_cursor_and_once_that_it_is_over() {
        thread_local! {
            static TOLD: std::cell::RefCell<Vec<Vec<Handle>>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        fn told(_: &Session, moved: &[(Handle, EntityKind)]) {
            TOLD.with(|v| v.borrow_mut().push(moved.iter().map(|m| m.0).collect()));
        }
        let taken = || TOLD.with(|v| std::mem::take(&mut *v.borrow_mut()));
        let _ = register_moved_observer(told);
        let (mut s, h) = session();
        let at = |x: f64| Vec2::new(x, 7.0);
        for carried in [vec![], vec![h.0]] {
            s.set_selection(vec![h]);
            s.set_travel(carried.clone());
            s.start("move").unwrap();
            s.preview(at(1.0));
            assert!(taken().is_empty(), "no base point yet");
            s.input(crate::Input::Point(Vec2::ZERO)).unwrap();
            for x in [1.0, 1.0, 2.0] {
                s.preview(at(x));
                s.drag(at(x));
            }
            let want = if carried.is_empty() { vec![] } else { vec![vec![h]; 2] };
            assert_eq!(taken(), want, "{carried:?}");
            s.cancel();
            assert_eq!(taken().len(), carried.len(), "the end, when something was moving");
        }
        // Copy changes no object, at the same cursor too.
        s.set_selection(vec![h]);
        s.start_grip_edit(&[(h, 0)]).unwrap();
        s.preview(at(3.0));
        assert_eq!(taken(), vec![vec![h]]);
        s.input(crate::Input::Keyword("Copy".into())).unwrap();
        s.preview(at(3.0));
        assert_eq!(taken(), vec![Vec::<Handle>::new()]);
        s.cancel();
    }

    #[test]
    fn esc_and_an_empty_selection_clear() {
        let (mut s, _) = session();
        boxed(&mut s, (5.0, 5.0), (-5.0, -5.0), false);
        assert!(!s.travel().is_empty());
        s.cancel();
        assert!(s.selection().is_empty() && s.travel().is_empty(), "Esc clears");

        // An idle click after the selection was emptied by the host clears at that quiet point.
        boxed(&mut s, (5.0, 5.0), (-5.0, -5.0), false);
        s.set_selection(vec![]);
        assert!(!s.travel().is_empty(), "set_selection itself never clears");
        s.idle_click(Vec2::new(500.0, 500.0), false).unwrap();
        assert!(s.travel().is_empty(), "the next idle click does");

        // PICKADD off: a window over nothing empties the selection, and with it the set.
        s.cancel();
        boxed(&mut s, (5.0, 5.0), (-5.0, -5.0), false);
        s.settings.pickadd = false;
        boxed(&mut s, (500.0, 500.0), (600.0, 600.0), false);
        assert!(s.selection().is_empty() && s.travel().is_empty());
    }

    #[test]
    fn a_move_keeps_the_set_until_its_observers_ran() {
        thread_local! {
            static SEEN: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        fn seen(s: &mut Session, _before: &std::sync::Arc<cadcraft_doc::Drawing>) {
            SEEN.with(|v| *v.borrow_mut() = s.travel());
        }
        let (mut s, h) = session();
        s.observers.push(seen);
        boxed(&mut s, (5.0, 5.0), (-5.0, -5.0), false);
        s.execute("move", &json!({"handles": [h.hex()], "delta": [3, 4]})).unwrap();
        assert_eq!(SEEN.with(|v| v.borrow().clone()), vec![h.0], "the observers read the set");
        assert_eq!(s.travel().is_empty(), s.selection().is_empty(), "afterwards it lives exactly as long as the selection");
        // Interactively: MOVE empties the selection mid-run; the observers still see the set.
        s.set_selection(vec![h]);
        s.set_travel(vec![h.0]);
        SEEN.with(|v| v.borrow_mut().clear());
        s.start("move").unwrap();
        for p in [(0.0, 0.0), (1.0, 1.0)] {
            s.input(crate::Input::Point(Vec2::new(p.0, p.1))).unwrap();
        }
        assert!(s.running.is_none(), "MOVE finished");
        assert_eq!(SEEN.with(|v| v.borrow().clone()), vec![h.0]);
        assert!(s.selection().is_empty() && s.travel().is_empty());
    }
}
