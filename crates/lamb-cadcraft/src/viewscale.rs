//! A view's dimensions and leaders are drawn for its sheet (LAMB T820): their text and arrows read
//! at their own size on paper, whatever scale the view's viewport plots at.
//!
//! [`viewscale_observer`] gives every DIMENSION and LEADER in a view block that has no overall scale
//! of its own the view's scale ([`crate::sheets::view_scale`]) as its `scale` override, and records
//! it in [`crate::schema::EntityData::view_scaled`]. It restamps only while the override still equals
//! that record: a scale the drafter set is theirs, its record is dropped, and nothing here touches it
//! again. The overall scale changes no measured length, so a repeat's dimension is stamped too.
//!
//! Generated blocks, paper space, TEXT, MTEXT and MLEADER are left alone: a hand-drawn text's height
//! is model geometry the drafter sized.

use std::sync::Arc;

use cadcraft_doc::{Dimension, Drawing, Entity, EntityKind, Handle, Space};
use cadcraft_engine::Session;
use serde_json::{Map, Value, json};

use crate::schema::{SchemaError, read_document, read_entity_data, set_entity_data, view_block_name};
use crate::sheets::view_scale;

/// The style field an overall scale is overridden under.
const SCALE: &str = "scale";

/// Equal but for the last few bits a file round trip may change.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn overrides(e: &Entity) -> Option<&Map<String, Value>> {
    match &e.kind {
        EntityKind::Dimension(d) => Some(&d.overrides),
        EntityKind::Leader(l) => Some(&l.overrides),
        _ => None,
    }
}

/// Who an entity's overall scale belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    /// The view's sheet, with the scale stamped now, if any.
    Sheet(Option<f64>),
    /// The drafter; `recorded` while an old stamp's record is still on it.
    Drafter { recorded: bool },
}

/// `None` for an entity that has no overall scale, or whose LAMB data cannot be read.
fn owner(e: &Entity) -> Option<Owner> {
    let set = overrides(e)?.get(SCALE);
    let record = read_entity_data(&e.common).ok()?.view_scaled;
    Some(match (set, record) {
        (None, _) => Owner::Sheet(None),
        (Some(v), Some(r)) if v.as_f64().is_some_and(|x| same(x, r)) => Owner::Sheet(Some(r)),
        (Some(_), r) => Owner::Drafter { recorded: r.is_some() },
    })
}

/// Whether `e`'s overall scale follows its view's sheet.
pub(crate) fn follows_sheet(e: &Entity) -> bool {
    matches!(owner(e), Some(Owner::Sheet(_)))
}

/// `dm` as it is drawn at 1:`n`, to be measured or stored: its drawn block dropped.
pub(crate) fn at_scale(dm: &Dimension, n: f64) -> Dimension {
    let mut out = dm.clone();
    out.overrides.insert(SCALE.to_owned(), json!(n));
    out.block = None;
    out
}

/// What to write: the scale to stamp, or `None` to drop the record of a scale now the drafter's.
type Change = (Handle, Option<f64>);

fn plan(d: &Drawing) -> Result<Vec<Change>, SchemaError> {
    let doc = read_document(d)?;
    let mut out = Vec::new();
    for v in &doc.views {
        let Some(store) = d.space(&Space::Block(view_block_name(v.id()))) else { continue };
        let owned: Vec<(Handle, Owner)> = store.iter().filter_map(|e| Some((e.handle, owner(e)?))).collect();
        if owned.is_empty() {
            continue;
        }
        let n = view_scale(d, &doc, v.id());
        out.extend(owned.into_iter().filter_map(|(h, o)| match o {
            Owner::Sheet(Some(now)) if same(now, n) => None,
            Owner::Sheet(_) => Some((h, Some(n))),
            Owner::Drafter { recorded } => recorded.then_some((h, None)),
        }));
    }
    Ok(out)
}

fn apply(d: &mut Drawing, changes: &[Change]) -> Result<(), String> {
    let dimscale = d.header.f64("DIMSCALE", 1.0);
    for (h, to) in changes {
        let Some(e) = d.entity(*h) else { continue };
        let (mut common, mut kind) = (e.common.clone(), e.kind.clone());
        let mut data = read_entity_data(&common).map_err(|e| e.to_string())?;
        data.view_scaled = *to;
        set_entity_data(&mut common, &data).map_err(|e| e.to_string())?;
        if let Some(n) = to {
            match &mut kind {
                EntityKind::Dimension(dm) => {
                    let mut new = at_scale(dm, *n);
                    // The stored place of a text the drafter has not moved follows its size.
                    if !new.user_text_pos {
                        let style = d.dim_style(&new.style).cloned().unwrap_or_default();
                        new.text_mid = cadcraft_render::dimension_geometry(&new, &style, dimscale).text_pos.to3(new.text_mid.z);
                    }
                    *dm = new;
                }
                EntityKind::Leader(l) => {
                    l.overrides.insert(SCALE.to_owned(), json!(n));
                }
                _ => continue,
            }
        }
        d.modify_entity(*h, |e| {
            e.common = common;
            e.kind = kind;
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The after-command observer: dimensions and leaders drawn in a view, or whose view's sheet scale
/// changed, take the view's scale in the command's own undo step. The drawing is written back only
/// when something changed.
pub fn viewscale_observer(s: &mut Session, _before: &Arc<Drawing>) {
    let Ok(d) = s.doc() else { return };
    let changes = match plan(d) {
        Ok(c) if c.is_empty() => return,
        Ok(c) => c,
        Err(e) => {
            s.echo(format!("LAMB view scales: {e}"));
            return;
        }
    };
    let mut after = d.clone();
    if let Err(e) = apply(&mut after, &changes) {
        s.echo(format!("LAMB view scales: {e}"));
        return;
    }
    if let Ok(d) = s.doc_mut() {
        *d = after;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::tests::{room_with, undo_len};
    use crate::sheets::numbered_viewports;
    use lamb_core::model::{AnyView, Id};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn scale_of(d: &Drawing, h: Handle) -> T<(Option<f64>, Option<f64>)> {
        let e = d.entity(h).ok_or("no entity")?;
        let set = overrides(e).ok_or("no overrides")?.get(SCALE).and_then(Value::as_f64);
        Ok((set, read_entity_data(&e.common)?.view_scaled))
    }

    /// The assigned detail of [`room_with`], edited, with a dimension and a leader drawn in it.
    fn detail() -> T<(Session, Id, Handle, Handle)> {
        let (mut s, _) = room_with("exterior_face", true, 200.0)?;
        crate::maintain::install(&mut s);
        let view = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("dimaligned", &json!({ "p1": [100, 50], "p2": [500, 50], "at": [300, 300] }))?;
        s.execute("leader", &json!({ "points": [[200, 100], [300, 260], [400, 260]] }))?;
        let store = s.doc()?.space(&Space::Block(view_block_name(view))).ok_or("no block")?;
        let of = |f: fn(&EntityKind) -> bool| store.iter().find(|e| f(&e.kind)).map(|e| e.handle);
        let dim = of(|k| matches!(k, EntityKind::Dimension(_))).ok_or("no dimension")?;
        let leader = of(|k| matches!(k, EntityKind::Leader(_))).ok_or("no leader")?;
        Ok((s, view, dim, leader))
    }

    fn viewport_of(s: &Session, view: Id) -> T<String> {
        let vps = numbered_viewports(s.doc()?, &[(view, view_block_name(view))]);
        Ok(format!("{:X}", vps.first().ok_or("no viewport")?.3.0))
    }

    #[test]
    fn dimensions_and_leaders_take_their_sheets_scale_until_the_drafter_sets_one() -> R {
        let (mut s, view, dim, leader) = detail()?;
        assert_eq!(scale_of(s.doc()?, dim)?, (Some(50.0), Some(50.0)), "on no sheet: the plot scale");

        // Placing at 1:5 restamps, in the placing's own undo step.
        let n = undo_len(&s)?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(undo_len(&s)?, n + 1);
        for h in [dim, leader] {
            assert_eq!(scale_of(s.doc()?, h)?, (Some(5.0), Some(5.0)));
        }
        s.undo()?;
        assert!(viewport_of(&s, view).is_err(), "the sheet is gone");
        for h in [dim, leader] {
            assert_eq!(scale_of(s.doc()?, h)?, (Some(50.0), Some(50.0)));
        }
        s.execute("sheetset", &json!({}))?;

        let vp = viewport_of(&s, view)?;
        s.execute("viewport.set", &json!({ "handle": vp, "scale": "1:10" }))?;
        assert_eq!(scale_of(s.doc()?, dim)?, (Some(10.0), Some(10.0)));

        // The drafter's own scale stays, even where it once more equals the sheet's old one.
        let hex = format!("{:X}", dim.0);
        s.execute("properties.set", &json!({ "handles": [hex], "dimScale": 7.0 }))?;
        assert_eq!(scale_of(s.doc()?, dim)?, (Some(7.0), None));
        s.execute("viewport.set", &json!({ "handle": vp, "scale": "1:5" }))?;
        assert_eq!(scale_of(s.doc()?, dim)?, (Some(7.0), None));
        assert_eq!(scale_of(s.doc()?, leader)?, (Some(5.0), Some(5.0)), "the leader still follows");
        s.execute("properties.set", &json!({ "handles": [hex], "dimScale": 5.0 }))?;
        s.execute("viewport.set", &json!({ "handle": vp, "scale": "1:10" }))?;
        assert_eq!(scale_of(s.doc()?, dim)?, (Some(5.0), None));
        Ok(())
    }

    #[test]
    fn a_dxf_round_trip_changes_nothing() -> R {
        let (mut s, _, dim, leader) = detail()?;
        s.execute("sheetset", &json!({}))?;
        assert_eq!(plan(s.doc()?)?, [], "settled");
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        for h in [dim, leader] {
            assert_eq!(scale_of(&back, h)?, (Some(5.0), Some(5.0)));
        }
        assert_eq!(plan(&back)?, []);
        Ok(())
    }

    #[test]
    fn paper_space_and_generated_dimensions_are_left_alone() -> R {
        let (mut s, _, _, _) = detail()?;
        s.execute("sheetset", &json!({}))?;
        let name = s.doc()?.layouts.iter().map(|l| l.name.clone()).next_back().ok_or("no layout")?;
        s.execute("layout.set", &json!({ "name": name }))?;
        s.execute("dimaligned", &json!({ "p1": [100, 50], "p2": [200, 50], "at": [150, 80] }))?;
        let layout = s.doc()?.layout(&name).ok_or("gone")?;
        let e = layout.entities.iter().find(|e| matches!(e.kind, EntityKind::Dimension(_))).ok_or("no dimension")?;
        assert_eq!(scale_of(s.doc()?, e.handle)?, (None, None));
        Ok(())
    }
}
