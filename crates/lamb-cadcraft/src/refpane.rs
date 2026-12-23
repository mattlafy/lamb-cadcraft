//! The reference pane (LAMB T345, T602): a second canvas showing a view whose cut line is drawn in
//! the edited one — chosen for you (lamb-core [`find_reference_view_id`]), overridable per edited
//! view (REFPANE `{viewId}`, the Views palette's Ref cells).
//!
//! Built on VPORTS tiles: turning it on splits the model area in two (`-vports 2`, reference
//! below), the edited view stays in the current tile and [`show`] puts the reference into the other
//! one. EDITVIEW (any `commands::enter_space`) runs [`refresh`]: the reference stays while its cut
//! line shows in the new edited view, the two swap when the reference is the one now edited, and
//! otherwise the pane closes. Clicking into the other tile changes nothing — that tile is then the
//! one being edited.
//!
//! Session UI state, never saved: whether it is on ([`SHOWN`]) and each view's last reference
//! ([`CHOSEN`], by block name). A user running VPORTS Single turns it off ([`shown`]).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use cadcraft_doc::{Drawing, Space};
use cadcraft_engine::{Accept, EngineError, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::derivation::read::ProjectRead;
use lamb_core::derivation::reference::{SplitOrientation, find_eligible_reference_views, find_reference_view_id, split_orientation_for};
use lamb_core::model::{AnyView, Id};
use serde_json::{Value, json};

use crate::commands::{edited_view, id_value, kind_word, other};
use crate::overlays::view_id;
use crate::project::DrawingProject;
use crate::schema::{read_document, view_block_name};

/// REFPANE turned the pane on (and nothing has turned it off).
static SHOWN: AtomicBool = AtomicBool::new(false);
/// A view's block name -> the block name of the view last shown beside it (chosen or default, and
/// either way round, so [`pick`] names what the pane shows whichever tile is current).
static CHOSEN: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

fn chosen() -> std::sync::MutexGuard<'static, BTreeMap<String, String>> {
    CHOSEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The pane is on: REFPANE turned it on and the model area still has exactly two tiles.
pub(crate) fn shown(s: &Session) -> bool {
    SHOWN.load(Ordering::Relaxed) && s.model_tiles().len() == 2
}

/// [`shown`] from the drawing alone (the Views palette has no session): the active VPORTS
/// configuration has two tiles.
pub(crate) fn shown_in(d: &Drawing) -> bool {
    SHOWN.load(Ordering::Relaxed) && d.vports.iter().find(|c| c.is_active()).is_some_and(|c| c.tiles.len() == 2)
}

/// The views eligible as `edit`'s reference, and the one the pane shows, or would when turned on:
/// the remembered one while it is still eligible, else the default. `None` when nothing is eligible.
pub(crate) fn pick(d: &Drawing, edit: Id) -> Option<(Vec<Id>, Id)> {
    let dp = DrawingProject::new(d).ok()?;
    let eligible = find_eligible_reference_views(&dp, edit);
    let remembered = chosen().get(&view_block_name(edit)).and_then(|n| view_id(&Space::Block(n.clone())));
    let r = remembered.filter(|r| eligible.contains(r)).or_else(|| find_reference_view_id(&dp, edit))?;
    Some((eligible, r))
}

fn no_view() -> EngineError {
    other("Edit a plan or section first (EDITVIEW).")
}

fn view_name(d: &Drawing, id: Id) -> String {
    DrawingProject::new(d).ok().and_then(|dp| dp.view(id).map(|v| v.name.to_owned())).unwrap_or_else(|| id.0.to_string())
}

/// How the pane splits for `edit` beside `r`: side by side when both are verticals (they share Z),
/// else stacked (lamb-core [`split_orientation_for`]).
fn orientation(d: &Drawing, edit: Id, r: Id) -> SplitOrientation {
    DrawingProject::new(d).map_or(SplitOrientation::Horizontal, |dp| split_orientation_for(&dp, edit, r))
}

/// The current two-tile split read from the tiles' rects: one x range (stacked) is horizontal,
/// one y range (side by side) is vertical. `None` unless there are exactly two tiles.
fn tiling(s: &Session) -> Option<SplitOrientation> {
    let tiles = s.model_tiles();
    let [a, b] = tiles.as_slice() else { return None };
    let same = |p: f64, q: f64| (p - q).abs() <= 1e-9;
    if same(a.min.x, b.min.x) && same(a.max.x, b.max.x) {
        Some(SplitOrientation::Horizontal)
    } else if same(a.min.y, b.min.y) && same(a.max.y, b.max.y) {
        Some(SplitOrientation::Vertical)
    } else {
        None
    }
}

/// Split the model area into two tiles, `orientation`-wise (VPORTS 2 on the whole display); the
/// current tile keeps its view.
fn split(s: &mut Session, orientation: SplitOrientation) -> Result<()> {
    let arrangement = if orientation == SplitOrientation::Vertical { "vertical" } else { "horizontal" };
    s.execute("-vports", &json!({ "option": "2", "arrangement": arrangement, "applyTo": "display" }))?;
    Ok(())
}

/// The edited view has just changed from `previous`: while [`shown`], keep the pane on a view whose
/// cut line shows in the new one, or close it.
/// 1. The view in the non-current tile is eligible for the new edited view: it stays.
/// 2. It is the new edited view: `previous` takes its place.
/// 3. Otherwise the pane closes, echoing why. Model space is no view, so it closes the pane too.
///
/// A non-current tile holding no view (the user re-tiled) takes the default reference.
pub(crate) fn refresh(s: &mut Session, previous: &Space) -> Result<()> {
    if !shown(s) {
        if s.panes_follow() {
            s.set_panes_follow(false);
        }
        return Ok(());
    }
    let edit = edited_view(s);
    let beside = s.model_tiles().iter().position(|t| !t.active).and_then(|i| view_id(s.tile_spaces().get(i)?));
    let d = s.doc()?;
    let reference = if beside.is_some() && beside == edit { view_id(previous) } else { beside };
    let kept = edit.and_then(|e| {
        let dp = DrawingProject::new(d).ok()?;
        match reference {
            Some(r) => find_eligible_reference_views(&dp, e).contains(&r).then_some((e, r)),
            None => find_reference_view_id(&dp, e).map(|r| (e, r)),
        }
    });
    if let Some((e, r)) = kept {
        return show(s, e, r);
    }
    let main = edit.map_or_else(|| "Model".to_owned(), |e| view_name(d, e));
    let why = match reference {
        Some(r) => format!("Reference pane closed: {} has no cut line in {main}.", view_name(d, r)),
        None => format!("Reference pane closed: no reference view for {main}."),
    };
    close(s)?;
    s.echo(why);
    Ok(())
}

/// Turn the pane off: back to one tile, showing the edited view.
fn close(s: &mut Session) -> Result<()> {
    SHOWN.store(false, Ordering::Relaxed);
    s.set_panes_follow(false);
    if s.model_tiles().len() > 1 {
        s.execute("-vports", &json!({ "option": "single" }))?;
    }
    Ok(())
}

/// Put `r` beside the edited view `edit` and remember the pair both ways. Ends by making the two
/// tiles follow each other's pan and zoom (engine `Panes::follow`, whatever PANELOCK says): they
/// always share one scale and their shared axis.
fn show(s: &mut Session, edit: Id, r: Id) -> Result<()> {
    let placed = place(s, edit, r);
    s.set_panes_follow(shown(s));
    let (e, n) = (view_block_name(edit), view_block_name(r));
    let mut c = chosen();
    c.insert(e.clone(), n.clone());
    c.insert(n, e);
    placed
}

/// `r` into the non-current tile; the current tile keeps `edit`. When the pair wants the other
/// split ([`orientation`]) the model area is re-split first.
fn place(s: &mut Session, edit: Id, r: Id) -> Result<()> {
    let wanted = orientation(s.doc()?, edit, r);
    if tiling(s) != Some(wanted) {
        let edit_space = Space::Block(view_block_name(edit));
        split(s, wanted)?;
        if s.state()?.space != edit_space {
            let st = s.state_mut()?;
            st.space = edit_space;
            st.mspace = None;
        }
    }
    let Some(cur) = s.model_tiles().iter().position(|t| t.active) else { return Ok(()) };
    let other_tile = usize::from(cur == 0);
    let target = Space::Block(view_block_name(r));
    if s.tile_spaces().get(other_tile) == Some(&target) {
        return Ok(());
    }
    s.activate_tile(other_tile)?;
    let st = s.state_mut()?;
    st.space = target;
    st.mspace = None;
    s.activate_tile(cur)
}

/// REFPANE `{on?, viewId?}`: `viewId` (eligible for the edited view) is remembered as its
/// reference and implies on; no `on` toggles. On splits the model area in two when it is not
/// already and [`show`]s the [`pick`]; with no view edited, or none eligible, it is refused. Off
/// returns to one tile.
pub(crate) fn refpane(s: &mut Session, p: &Value) -> Result<Value> {
    let view = p.get("viewId").filter(|v| !v.is_null());
    let on = match (view, p.get("on").and_then(Value::as_bool)) {
        (Some(_), _) => true,
        (None, Some(on)) => on,
        (None, None) => !shown(s),
    };
    if let Some(v) = view {
        let edit = edited_view(s).ok_or_else(no_view)?;
        let id = id_value(v).ok_or_else(|| other("No such view"))?;
        let d = s.doc()?;
        if !pick(d, edit).is_some_and(|(eligible, _)| eligible.contains(&id)) {
            return Err(other(format!("Not a reference view for {}", view_name(d, edit))));
        }
        chosen().insert(view_block_name(edit), view_block_name(id));
    }
    if !on {
        close(s)?;
        return Ok(json!({ "on": false, "message": "<Reference pane off>" }));
    }
    let edit = edited_view(s).ok_or_else(no_view)?;
    let Some((_, r)) = pick(s.doc()?, edit) else {
        let name = view_name(s.doc()?, edit);
        if shown(s) {
            close(s)?;
        }
        return Err(other(format!("No reference view for {name}.")));
    };
    if s.model_tiles().len() != 2 {
        let wanted = orientation(s.doc()?, edit, r);
        split(s, wanted)?;
    }
    SHOWN.store(true, Ordering::Relaxed);
    show(s, edit, r)?;
    let message = format!("<Reference pane on: {}>", view_name(s.doc()?, r));
    Ok(json!({ "on": true, "viewId": r.0, "message": message }))
}

/// REFPANE: `Enter reference view name or [Off/?] <default name>:`.
struct RefPane {
    default: Option<(Id, String)>,
}

impl RefPane {
    fn run(s: &mut Session, p: &Value) -> Result<Step> {
        match refpane(s, p) {
            Ok(r) => {
                if let Some(m) = r.get("message").and_then(Value::as_str) {
                    s.echo(m.to_owned());
                }
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

impl Interactive for RefPane {
    fn name(&self) -> &'static str {
        "refpane"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let p = Prompt::new("Enter reference view name", Accept::TEXT).kw(&["Off", "?"]);
        match &self.default {
            Some((_, name)) => p.default(name.clone()),
            None => p,
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        let text = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => String::new(),
            Input::Text(t) | Input::Keyword(t) => t.trim().to_owned(),
            _ => return Ok(Step::Continue),
        };
        if text.is_empty() {
            return match self.default {
                Some((id, _)) => Self::run(s, &json!({ "viewId": id.0 })),
                None => Self::run(s, &json!({ "on": true })),
            };
        }
        if text.eq_ignore_ascii_case("off") {
            return Self::run(s, &json!({ "on": false }));
        }
        let edit = edited_view(s).ok_or_else(no_view)?;
        let eligible = pick(s.doc()?, edit).map(|(e, _)| e).unwrap_or_default();
        let doc = read_document(s.doc()?).map_err(other)?;
        let views: Vec<&AnyView> = eligible.iter().filter_map(|id| doc.views.iter().find(|v| v.id() == *id)).collect();
        if text == "?" {
            let rows: Vec<String> = views.iter().map(|v| format!("{}  {}", kind_word(v), v.name())).collect();
            crate::choices::echo_numbered(s, &rows);
            return Ok(Step::Continue);
        }
        let names: Vec<&str> = views.iter().map(|v| v.name()).collect();
        let picked = crate::choices::pick_numbered(&names, &text).map(|n| &views[n]);
        let by_id = || text.parse::<u64>().ok().and_then(|n| views.iter().find(|v| v.id() == Id(n)));
        match picked.or_else(by_id) {
            Some(v) => Self::run(s, &json!({ "viewId": v.id().0 })),
            None => Err(other(format!("Not a reference view for {}", view_name(s.doc()?, edit)))),
        }
    }
}

pub(crate) fn refpane_machine(s: &Session) -> Result<Box<dyn Interactive>> {
    let default = edited_view(s).and_then(|e| {
        let d = s.doc().ok()?;
        let (_, r) = pick(d, e)?;
        Some((r, view_name(d, r)))
    });
    Ok(Box::new(RefPane { default }))
}

/// Tests that touch the process-wide pane state hold this, and start from [`reset`].
#[cfg(test)]
pub(crate) static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn reset() {
    SHOWN.store(false, Ordering::Relaxed);
    chosen().clear();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::commands::install_app;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type E = Box<dyn std::error::Error>;

    pub(crate) fn lock() -> std::sync::MutexGuard<'static, ()> {
        let g = TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        reset();
        g
    }

    /// A LAMB project: the placed `Ground Floor` plan (edited) and sections `A-A`, `B-B` on it.
    pub(crate) fn project() -> std::result::Result<(Session, Id, Id, Id), E> {
        install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("lambproject", &json!({}))?["viewId"].as_u64().ok_or("no plan")?);
        let mut sec = |name: &str, y: f64| -> std::result::Result<Id, E> {
            let r = s.execute(
                "newsectionline",
                &json!({ "name": name, "hostViewId": plan.0, "cutFrom": {"x": 0, "y": y}, "cutTo": {"x": 5000, "y": y} }),
            )?;
            Ok(Id(r["viewId"].as_u64().ok_or("no section")?))
        };
        let a = sec("A-A", 1000.0)?;
        let b = sec("B-B", 2000.0)?;
        Ok((s, plan, a, b))
    }

    fn block(id: Id) -> Space {
        Space::Block(view_block_name(id))
    }

    fn active(s: &Session) -> Option<usize> {
        s.model_tiles().iter().position(|t| t.active)
    }

    #[test]
    fn refpane_shows_follows_remembers_and_turns_off() -> R {
        let _g = lock();
        let (mut s, plan, a, b) = project()?;
        let r = s.execute("refpane", &json!({ "on": true }))?;
        assert_eq!(r["message"], json!("<Reference pane on: A-A>"));
        assert_eq!(s.model_tiles().len(), 2);
        assert_eq!(s.tile_spaces(), [block(plan), block(a)], "the plan stays current, its first section below");
        assert_eq!(active(&s), Some(0));
        let tiles = s.model_tiles();
        assert!(tiles[1].max.y <= tiles[0].min.y + 1e-9, "horizontal: the reference is below");

        s.execute("refpane", &json!({ "viewId": b.0 }))?;
        assert_eq!(s.tile_spaces(), [block(plan), block(b)]);

        s.execute("editview", &json!({ "viewId": b.0 }))?;
        assert_eq!(s.tile_spaces(), [block(b), block(plan)], "editing the reference swaps the two");
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        assert_eq!(s.tile_spaces(), [block(a), block(plan)], "the plan stays beside another section it cuts");
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert_eq!(s.tile_spaces(), [block(plan), block(a)], "and back");
        s.execute("refpane", &json!({ "viewId": b.0 }))?;

        let e = s.execute("refpane", &json!({ "viewId": plan.0 })).err().ok_or("accepted an ineligible view")?;
        assert!(e.to_string().contains("Not a reference view for Ground Floor"), "{e}");

        let r = s.execute("refpane", &json!({ "on": false }))?;
        assert_eq!(r["on"], json!(false));
        assert!(s.model_tiles().len() < 2);
        assert!(!shown(&s));

        s.execute("refpane", &json!({}))?;
        assert!(shown(&s), "no `on` toggles");
        assert_eq!(s.tile_spaces(), [block(plan), block(b)], "the plan's choice is remembered");
        Ok(())
    }

    /// An `Upper` plan 3 m above `plan`.
    fn upper(s: &mut Session, plan: Id) -> std::result::Result<Id, E> {
        let r = s.execute("newoffsetplan", &json!({ "mode": "offset", "fromViewId": plan.0, "floorToFloorMm": 3000, "name": "Upper" }))?;
        Ok(Id(r["viewId"].as_u64().ok_or("no upper plan")?))
    }

    fn last_log(s: &Session) -> &str {
        s.log.last().map_or("", String::as_str)
    }

    #[test]
    fn the_reference_stays_across_floors_then_swaps_with_the_edited_plan() -> R {
        let _g = lock();
        let (mut s, plan, a, b) = project()?;
        let up = upper(&mut s, plan)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("refpane", &json!({ "viewId": b.0 }))?;
        s.execute("editview", &json!({ "viewId": up.0 }))?;
        assert_eq!(s.tile_spaces(), [block(up), block(b)], "the section stays, not the upper plan's default A-A");
        assert_eq!(pick(s.doc()?, up).map(|(_, r)| r), Some(b), "the palette's Ref cell names the view shown");
        assert!(s.panes_follow() && tiling(&s) == Some(SplitOrientation::Horizontal));

        s.execute("editview", &json!({ "viewId": b.0 }))?;
        assert_eq!(s.tile_spaces(), [block(b), block(up)], "the plan being edited becomes the reference, not the host");
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        assert_eq!(s.tile_spaces(), [block(a), block(up)]);

        // Clicked into the reference tile, then editing the other tile's view there: the same swap.
        s.activate_tile(1)?;
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        assert_eq!(s.tile_spaces(), [block(up), block(a)]);
        assert_eq!(active(&s), Some(1));
        Ok(())
    }

    #[test]
    fn a_view_the_reference_does_not_cut_closes_the_pane() -> R {
        let _g = lock();
        let (mut s, plan, a, b) = project()?;
        let loose = Id(s.execute("newplan", &json!({ "name": "Loose" }))?["viewId"].as_u64().ok_or("no plan")?);
        let on = |s: &mut Session| -> R {
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
            s.execute("refpane", &json!({ "viewId": a.0 }))?;
            assert!(shown(s) && s.panes_follow());
            Ok(())
        };
        for (view, name) in [(json!({ "viewId": loose.0 }), "Loose"), (json!({ "viewId": b.0 }), "B-B"), (json!({}), "Model")] {
            on(&mut s)?;
            s.execute("editview", &view)?;
            assert!(s.model_tiles().len() < 2, "{name}: one tile");
            assert!(!shown(&s) && !s.panes_follow(), "{name}");
            assert_eq!(last_log(&s), format!("Reference pane closed: A-A has no cut line in {name}."));
            let want = view.get("viewId").and_then(Value::as_u64).map_or(Space::Model, |v| block(Id(v)));
            assert_eq!(s.space(), want);
        }

        // Nothing to pair: REFPANE is refused and splits nothing.
        let e = s.execute("refpane", &json!({ "on": true })).err().ok_or("opened on Model")?;
        assert!(e.to_string().contains("Edit a plan or section first"), "{e}");
        s.execute("editview", &json!({ "viewId": loose.0 }))?;
        let e = s.execute("refpane", &json!({ "on": true })).err().ok_or("opened on a floating plan")?;
        assert!(e.to_string().contains("No reference view for Loose."), "{e}");
        assert!(s.model_tiles().len() < 2 && !shown(&s));
        Ok(())
    }

    #[test]
    fn a_section_offers_no_parallel_section_and_single_turns_the_pane_off() -> R {
        let _g = lock();
        let (mut s, plan, a, b) = project()?;
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        let e = s.execute("refpane", &json!({ "viewId": b.0 })).err().ok_or("accepted a parallel section")?;
        assert!(e.to_string().contains("Not a reference view for A-A"), "{e}");
        s.execute("refpane", &json!({ "on": true }))?;
        assert_eq!(s.tile_spaces(), [block(a), block(plan)]);

        s.execute("-vports", &json!({ "option": "single" }))?;
        assert!(!shown(&s));
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert!(s.model_tiles().len() < 2, "an off pane splits nothing");
        Ok(())
    }

    /// LAMB T765: a section on another plan that crosses A-A goes beside it, side by side.
    #[test]
    fn a_crossing_section_splits_side_by_side_and_shares_z() -> R {
        let _g = lock();
        let (mut s, plan, a, _) = project()?;
        let up = upper(&mut s, plan)?;
        let cut = json!({ "name": "C-C", "hostViewId": up.0, "cutFrom": {"x": 3000, "y": -500}, "cutTo": {"x": 3000, "y": 1500} });
        let c = Id(s.execute("newsectionline", &cut)?["viewId"].as_u64().ok_or("no section")?);
        s.execute("editview", &json!({ "viewId": a.0 }))?;
        s.execute("refpane", &json!({ "viewId": c.0 }))?;
        assert_eq!(s.tile_spaces()[active(&s).ok_or("no current tile")?], block(a));
        assert!(s.tile_spaces().contains(&block(c)));
        assert_eq!(tiling(&s), Some(SplitOrientation::Vertical));

        let other = usize::from(active(&s) == Some(0));
        let before = s.model_tiles()[other].view.center;
        assert!(s.state_mut()?.set_view(cadcraft_engine::View { center: cadcraft_geom::Vec2::new(4321.0, 1750.0), height: 3000.0, twist: 0.0 }));
        let after = s.model_tiles()[other].view.center;
        assert!((after.y - 1750.0).abs() < 1e-6 && (after.x - before.x).abs() < 1e-6, "{before:?} -> {after:?}");

        s.execute("editview", &json!({ "viewId": c.0 }))?;
        assert_eq!(tiling(&s), Some(SplitOrientation::Vertical), "the other way round too");
        assert!(s.tile_spaces().contains(&block(a)));
        Ok(())
    }

    #[test]
    fn a_retiled_pane_takes_the_default_and_stacks_again() -> R {
        let _g = lock();
        let (mut s, plan, a, _) = project()?;
        s.execute("refpane", &json!({ "on": true }))?;
        s.execute("-vports", &json!({ "option": "2", "arrangement": "vertical", "applyTo": "display" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert_eq!(tiling(&s), Some(SplitOrientation::Horizontal), "{:?}", s.model_tiles());
        let cur = active(&s).ok_or("no current tile")?;
        assert_eq!(s.tile_spaces()[cur], block(plan));
        assert_eq!(s.tile_spaces()[usize::from(cur == 0)], block(a));
        Ok(())
    }

    #[test]
    fn the_prompt_defaults_lists_picks_and_turns_off() -> R {
        let _g = lock();
        let (mut s, plan, a, b) = project()?;
        s.start("refpane")?;
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Enter reference view name or [Off/?] <A-A>:"));
        let n = s.log.len();
        s.input(Input::Keyword("?".into()))?;
        assert_eq!(&s.log[n..], ["1  Section  A-A", "2  Section  B-B"], "numbered");
        assert!(s.running.is_some(), "the prompt stays");
        let n = s.log.len();
        s.input(Input::Text("Ground Floor".into()))?;
        assert!(s.log[n..].iter().any(|l| l.contains("Not a reference view for Ground Floor")), "{:?}", &s.log[n..]);
        assert!(s.running.is_some(), "re-prompts");
        s.input(Input::Text("b-b".into()))?;
        assert!(s.running.is_none());
        assert_eq!(s.tile_spaces(), [block(plan), block(b)]);
        assert!(s.log.iter().any(|l| l == "<Reference pane on: B-B>"), "{:?}", s.log);

        s.start("refpane")?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("B-B"), "the remembered choice is the default");
        s.input(Input::Keyword("Off".into()))?;
        assert!(!shown(&s));
        s.start("refpane")?;
        s.input(Input::Text("1".into()))?;
        assert_eq!(s.tile_spaces(), [block(plan), block(a)], "a number picks that option");
        s.start("refpane")?;
        s.input(Input::Keyword("Off".into()))?;

        s.execute("editview", &json!({ "viewId": a.0 }))?;
        s.start("refpane")?;
        s.input(Input::Enter)?;
        assert_eq!(s.tile_spaces(), [block(a), block(plan)], "Enter takes the default");
        Ok(())
    }

    #[test]
    fn the_reference_follows_pan_and_zoom_without_panelock() -> R {
        use cadcraft_engine::View;
        use cadcraft_geom::Vec2;
        let _g = lock();
        let (mut s, plan, a, _) = project()?;
        s.execute("refpane", &json!({ "on": true }))?;
        assert!(!s.panes_locked(), "PANELOCK stays off");
        assert!(s.panes_follow());
        assert_eq!(s.tile_spaces(), [block(plan), block(a)]);
        let fh = |s: &Session, i: usize| {
            let t = &s.model_tiles()[i];
            t.max.y - t.min.y
        };
        let view = |s: &Session, i: usize| s.model_tiles()[i].view;

        // Zoom and pan the plan (tile 0): Y-asymmetric centre.
        let set = |s: &mut Session, c: Vec2, h: f64| -> R {
            let twist = s.state()?.view().twist;
            s.state_mut()?.set_view(View { center: c, height: h, twist });
            Ok(())
        };
        set(&mut s, Vec2::new(1200.0, 3700.0), 6000.0)?;
        let s1 = view(&s, 1);
        assert!((s1.height / fh(&s, 1) - 6000.0 / fh(&s, 0)).abs() < 1e-6, "same scale: {s1:?}");
        // Along the cut line (plan x) the section follows by the same distance; across it, nothing.
        set(&mut s, Vec2::new(1700.0, 3700.0), 6000.0)?;
        let s2 = view(&s, 1);
        assert!(((s2.center.x - s1.center.x).abs() - 500.0).abs() < 1e-6, "u follows: {s1:?} -> {s2:?}");
        assert!((s2.center.y - s1.center.y).abs() < 1e-6, "the section keeps its own height");
        set(&mut s, Vec2::new(1700.0, -900.0), 3000.0)?;
        let s3 = view(&s, 1);
        assert!((s3.center - s2.center).len() < 1e-6, "a pan across the cut moves nothing: {s3:?}");
        assert!((s3.height / fh(&s, 1) - 3000.0 / fh(&s, 0)).abs() < 1e-6);

        // Pan the section: the plan follows along the cut, keeping its own across-cut value.
        s.activate_tile(1)?;
        let p0 = view(&s, 0);
        let c = s.state()?.view().center;
        set(&mut s, Vec2::new(c.x + 250.0, c.y + 40.0), 3000.0)?;
        let p1 = view(&s, 0);
        assert!(((p1.center.x - p0.center.x).abs() - 250.0).abs() < 1e-6, "plan follows: {p0:?} -> {p1:?}");
        assert!((p1.center.y - p0.center.y).abs() < 1e-6);

        s.execute("refpane", &json!({ "on": false }))?;
        assert!(!s.panes_follow());
        Ok(())
    }
}
