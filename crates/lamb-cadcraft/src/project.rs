//! lamb-core's `ProjectRead` over a CADCraft `Drawing` (`cadcraft-integration.md` §3.1 item 1:
//! "read through traits"), so derivation runs on a drawing with no `Project` rebuilt from it.
//!
//! [`DrawingProject::new`] parses the LAMB slots once ([`crate::schema`]): the document, every
//! layer's default role and every view-block entity's role / AI origin. Polylines are converted
//! on the fly in [`ProjectRead::entities`]; an entity with no `Polyline2` form yields
//! `polyline: None`, which derivation already treats as non-participating; a converted one gets its
//! `EntityData.corners` virtual-corner tags back ([`apply_corners`]). Flatten warnings are dropped
//! here.
//!
//! Layer `color` / `lineweight` are never read by derivation; they are filled as: colour = the
//! layer colour resolved to RGB by CADCraft's own `Color::resolve` (ACI 7 for ByLayer/ByBlock),
//! as `#rrggbb`; lineweight = `Mm100(v)` as `v / 100` mm, anything logical as 0.25 mm (DXF's
//! `LWDEFAULT` default).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use cadcraft_doc::color::Color;
use cadcraft_doc::{Drawing, Entity, EntityStore, Handle, Layer, Lineweight};
use lamb_core::derivation::read::{EntityRef, ProjectRead, ViewRef, view_ref};
use lamb_core::model::{DrawingLayer, Id, Level, LineRole, LinkRecord, ProjectDefaults};

use crate::convert::{apply_corners, to_polyline};
use crate::schema::{EntityData, LambDocument, SchemaError, read_document, read_entity_data, read_layer_data, view_block_name};

/// Logical lineweights (ByLayer, ByBlock, Default) read as this, in mm.
const DEFAULT_LINEWEIGHT_MM: f64 = 0.25;

/// A CADCraft drawing seen as a LAMB document.
pub struct DrawingProject<'a> {
    drawing: &'a Drawing,
    read: Arc<Reading>,
    /// Each view that has a block, and what the block holds, in document order.
    blocks: Vec<(Id, &'a EntityStore)>,
}

/// One reading of a drawing's LAMB slots, and where its links are.
pub(crate) struct Reading {
    pub(crate) doc: LambDocument,
    pub(crate) layers: Vec<DrawingLayer>,
    entity_data: HashMap<Handle, EntityData>,
    links_at: LinksAt,
}

/// Entity id -> the places in a document's `links` of those with an end on it, ascending.
pub(crate) type LinksAt = HashMap<Id, Vec<usize>>;

pub(crate) fn links_at(links: &[LinkRecord]) -> LinksAt {
    let mut at = LinksAt::new();
    for (i, l) in links.iter().enumerate() {
        at.entry(l.a.entity_id).or_default().push(i);
        if l.b.entity_id != l.a.entity_id {
            at.entry(l.b.entity_id).or_default().push(i);
        }
    }
    at
}

/// `ProjectRead::links_touching` from an index of `links`.
pub(crate) fn links_touching<'l>(links: &'l [LinkRecord], at: &LinksAt, entity: Id) -> Vec<&'l LinkRecord> {
    at.get(&entity).into_iter().flatten().filter_map(|i| links.get(*i)).collect()
}

/// The drawing a preview runs in and the reading of it that preview holds ([`keep_reading`]).
static KEPT: Mutex<Option<(Weak<Drawing>, Weak<Reading>)>> = Mutex::new(None);

/// Lets every [`DrawingProject`] of `drawing` share `read` for as long as somebody holds it (LAMB
/// T789). While the drawing's `Weak` is held no other drawing takes the address, and an edit of this
/// one leaves it.
pub(crate) fn keep_reading(drawing: &Arc<Drawing>, read: &Arc<Reading>) {
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = Some((Arc::downgrade(drawing), Arc::downgrade(read)));
}

fn kept_reading(drawing: &Drawing) -> Option<Arc<Reading>> {
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.as_ref().filter(|(d, _)| std::ptr::eq(d.as_ptr(), drawing)).and_then(|(_, read)| read.upgrade())
}

impl Reading {
    fn new(drawing: &Drawing) -> Result<Self, SchemaError> {
        let Parsed { doc, layers, entity_data } = parse(drawing)?;
        let links_at = links_at(&doc.links);
        Ok(Reading { doc, layers, entity_data, links_at })
    }
}

/// The parsed LAMB slots of a drawing, shared by [`DrawingProject`] and
/// [`crate::project_mut::DrawingProjectMut`].
pub(crate) struct Parsed {
    pub(crate) doc: LambDocument,
    pub(crate) layers: Vec<DrawingLayer>,
    pub(crate) entity_data: HashMap<Handle, EntityData>,
}

/// Parses every LAMB slot once; any malformed one, or a future `schemaVersion`, is an error.
pub(crate) fn parse(drawing: &Drawing) -> Result<Parsed, SchemaError> {
    let doc = read_document(drawing)?;
    let mut layers = Vec::with_capacity(drawing.layers.len());
    for l in &drawing.layers {
        layers.push(layer_of(l)?);
    }
    let mut entity_data = HashMap::new();
    for v in &doc.views {
        let Some(block) = drawing.block(&view_block_name(v.id())) else { continue };
        for e in block.entities.iter() {
            let data = read_entity_data(&e.common)?;
            if data != EntityData::default() {
                entity_data.insert(e.handle, data);
            }
        }
    }
    Ok(Parsed { doc, layers, entity_data })
}

/// One CADCraft layer as lamb-core's `DrawingLayer` (see the module docs for colour/lineweight).
pub(crate) fn layer_of(l: &Layer) -> Result<DrawingLayer, SchemaError> {
    let data = read_layer_data(l)?;
    Ok(DrawingLayer {
        id: l.name.clone(),
        name: l.name.clone(),
        color: l.color.resolve(Color::WHITE, Color::WHITE).hex(),
        lineweight: match l.lineweight {
            Lineweight::Mm100(v) => f64::from(v) / 100.0,
            _ => DEFAULT_LINEWEIGHT_MM,
        },
        visible: l.visible(),
        locked: l.locked,
        default_role: data.default_role,
        extra: Default::default(),
    })
}

/// `ProjectRead::views` over the parsed document, its ceiling plans marked.
pub(crate) fn views(doc: &LambDocument) -> impl Iterator<Item = ViewRef<'_>> {
    doc.views.iter().map(move |v| ViewRef { ceiling: doc.is_ceiling_plan(v.id()), ..view_ref(v) })
}

/// `ProjectRead::entities` over a drawing and its parsed slots.
pub(crate) fn entities<'s>(
    drawing: &'s Drawing,
    doc: &'s LambDocument,
    entity_data: &'s HashMap<Handle, EntityData>,
    view: Id,
) -> impl Iterator<Item = EntityRef<'s>> + 's {
    let known = doc.views.iter().any(|v| v.id() == view);
    let block = if known { drawing.block(&view_block_name(view)) } else { None };
    block.into_iter().flat_map(|b| b.entities.iter()).map(move |e| entity_ref(entity_data, view, e))
}

/// Entity `e` of `view`'s block as derivation sees it.
pub(crate) fn entity_ref<'s>(entity_data: &'s HashMap<Handle, EntityData>, view: Id, e: &'s Entity) -> EntityRef<'s> {
    let data = entity_data.get(&e.handle);
    EntityRef {
        id: Id(e.handle.0),
        view_id: view,
        role: data.map_or(LineRole::Bylayer, |d| d.role),
        layer_id: e.common.layer.as_str(),
        polyline: to_polyline(e).ok().map(|c| {
            let mut p = c.polyline;
            if let Some(d) = data {
                apply_corners(&mut p, &d.corners);
            }
            Cow::Owned(p)
        }),
        ai_origin: data.and_then(|d| d.ai_origin.as_ref()),
    }
}

impl<'a> DrawingProject<'a> {
    /// Parses every LAMB slot once, unless a running preview keeps its reading of this very drawing;
    /// any malformed slot, or a future `schemaVersion`, is an error.
    pub fn new(drawing: &'a Drawing) -> Result<Self, SchemaError> {
        let read = match kept_reading(drawing) {
            Some(read) => read,
            None => Arc::new(Reading::new(drawing)?),
        };
        let blocks = read.doc.views.iter().filter_map(|v| Some((v.id(), &drawing.block(&view_block_name(v.id()))?.entities))).collect();
        Ok(DrawingProject { drawing, read, blocks })
    }

    pub(crate) fn reading(&self) -> &Arc<Reading> {
        &self.read
    }

    /// The parsed `Drawing.ext["LAMB"]`.
    pub fn document(&self) -> &LambDocument {
        &self.read.doc
    }

    pub fn drawing(&self) -> &'a Drawing {
        self.drawing
    }
}

impl ProjectRead for DrawingProject<'_> {
    fn views(&self) -> impl Iterator<Item = ViewRef<'_>> {
        views(&self.read.doc)
    }

    fn entities(&self, view: Id) -> impl Iterator<Item = EntityRef<'_>> {
        entities(self.drawing, &self.read.doc, &self.read.entity_data, view)
    }

    fn links(&self) -> impl Iterator<Item = &LinkRecord> {
        self.read.doc.links.iter()
    }

    fn layers(&self) -> &[DrawingLayer] {
        &self.read.layers
    }

    fn level(&self, id: Id) -> Option<&Level> {
        self.read.doc.levels.iter().find(|l| l.id == id)
    }

    fn defaults(&self) -> &ProjectDefaults {
        &self.read.doc.defaults
    }

    fn suppressed_proposals(&self) -> &[String] {
        &self.read.doc.suppressed_proposals
    }

    fn entity(&self, id: Id) -> Option<EntityRef<'_>> {
        let h = Handle(id.0);
        self.blocks.iter().find_map(|(view, store)| Some(entity_ref(&self.read.entity_data, *view, store.get(h)?)))
    }

    fn entity_view_id(&self, id: Id) -> Option<Id> {
        self.blocks.iter().find(|(_, store)| store.contains(Handle(id.0))).map(|(view, _)| *view)
    }

    fn links_touching(&self, entity: Id) -> Vec<&LinkRecord> {
        links_touching(&self.read.doc.links, &self.read.links_at, entity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_mut::DrawingProjectMut;
    use crate::props::property_group;
    use crate::schedule::tests::layer;
    use cadcraft_engine::Session;
    use lamb_core::derivation::issues::{Issue, find_issues};
    use lamb_core::derivation::markers::{DerivedSolidCut, compute_solid_cuts_for_view};
    use lamb_core::derivation::seen_lines::{SeenLine, compute_seen_lines_for_view, reconcile_seen_lines};
    use lamb_core::derivation::solid_cut_lines::reconcile_solid_cut_lines_once;
    use lamb_core::derivation::synthesis::{SynthesisResult, synthesize};
    use lamb_core::model::EntityGeometry;
    use serde_json::{Value, json};
    use std::collections::HashSet;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    struct Fx {
        s: Session,
        /// The ground plan's closed wall outline.
        walls: Id,
        /// The section's upright on WALL-EXT at u = 4000, which is x = 3000 in the plans.
        upright: Id,
        sec: Id,
        ceiling: Id,
        level: u64,
    }

    fn id(v: &Value) -> T<Id> {
        Ok(Id(v.as_u64().ok_or("no id")?))
    }

    /// The entity `cmd` adds to the edited view's own block: a line in a section also redraws the level
    /// lines in its annotation block.
    fn draw(s: &mut Session, on: &str, cmd: &str, p: Value) -> T<Id> {
        layer(s, on)?;
        let block = view_block_name(crate::commands::edited_view(s).ok_or("no view open")?);
        let all = |s: &Session| -> T<Vec<Handle>> { Ok(s.doc()?.block(&block).ok_or("no block")?.entities.iter().map(|e| e.handle).collect()) };
        let before = all(s)?;
        s.execute(cmd, &p)?;
        let new = all(s)?.into_iter().find(|h| !before.contains(h)).ok_or("nothing added")?;
        Ok(Id(new.0))
    }

    /// A 5000 x 4000 outline on the ground plan under a plan at 3000, section `A-A` along y = 2000
    /// from x = -1000 whose local (x, y) is (u, z), and the empty ceiling plan of the ceiling drawn
    /// there at 2700, edited. Observers installed.
    fn house() -> T<Fx> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let ground = id(&s.execute("lambproject", &json!({}))?["viewId"])?;
        let outline = json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true });
        let walls = draw(&mut s, "WALL-EXT", "pline", outline)?;
        s.execute("newoffsetplan", &json!({ "mode": "height", "floorElevationMm": 3000, "name": "Upper", "inferLines": false }))?;
        s.execute("editview", &json!({ "viewId": ground.0 }))?;
        let cut = json!({
            "name": "A-A", "hostViewId": ground.0, "cutFrom": {"x": -1000, "y": 2000}, "cutTo": {"x": 9000, "y": 2000}, "inferLines": false
        });
        let sec = id(&s.execute("newsectionline", &cut)?["viewId"])?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let upright = draw(&mut s, "WALL-EXT", "line", json!({ "points": [[4000, 0], [4000, 3000]] }))?;
        draw(&mut s, "CEILING", "line", json!({ "points": [[1500, 2700], [5500, 2700]] }))?;
        let r = s.execute("newceilingplan", &json!({ "viewId": sec.0, "at": {"x": 3000, "y": 2700} }))?;
        let (ceiling, level) = (id(&r["viewId"])?, r["levelId"].as_u64().ok_or("no level")?);
        Ok(Fx { s, walls, upright, sec, ceiling, level })
    }

    /// A closed outline and an open line, both `cut`, and a `seen` line, in the edited view.
    fn bulkheads(s: &mut Session) -> T<[Id; 3]> {
        let outline = json!({ "vertices": [[1000, 1000], [2000, 1000], [2000, 3000], [1000, 3000]], "closed": true });
        let closed = draw(s, "BULKHEAD", "pline", outline)?;
        let open = draw(s, "BULKHEAD", "line", json!({ "points": [[2500, 1000], [2500, 3000]] }))?;
        let seen = draw(s, "BULKHEAD", "line", json!({ "points": [[3500, 1000], [3500, 3000]] }))?;
        s.execute("setrole", &json!({ "handles": [format!("{:X}", seen.0)], "role": "seen" }))?;
        Ok([closed, open, seen])
    }

    /// The 3D, and what each view shows of it.
    type Derived = (SynthesisResult, Vec<(Id, Vec<DerivedSolidCut>, Option<Vec<SeenLine>>)>);

    fn derived(s: &Session) -> T<Derived> {
        let dp = DrawingProject::new(s.doc()?)?;
        let made = synthesize(&dp)?;
        let mut shown = Vec::new();
        for v in dp.views() {
            let cuts = compute_solid_cuts_for_view(&dp, v.id, Some(&made.solids))?;
            shown.push((v.id, cuts, compute_seen_lines_for_view(&dp, v.id, &made.solids)?));
        }
        Ok((made, shown))
    }

    /// The lines the two sweeps would draw if every view were new.
    fn swept(s: &Session) -> T<Vec<(Id, EntityGeometry)>> {
        let mut d = s.doc()?.clone();
        let mut next = d.handseed;
        let mut mint = || {
            next += 1;
            Id(next)
        };
        let mut m = DrawingProjectMut::new(&mut d)?;
        let all: HashSet<Id> = m.views().map(|v| v.id).collect();
        let cuts = reconcile_solid_cut_lines_once(&mut m, None, &mut mint)?;
        let seen = reconcile_seen_lines(&mut m, &all, &mut mint)?;
        Ok(cuts.created_entities.into_iter().chain(seen.result.created_entities).map(|c| (c.view_id, c.entity.geometry)).collect())
    }

    fn listed(s: &mut Session) -> T<(Vec<Issue>, Value)> {
        let core = find_issues(&DrawingProject::new(s.doc()?)?)?;
        Ok((core, s.execute("resolve", &json!({}))?))
    }

    #[test]
    fn what_is_drawn_in_a_ceiling_plan_makes_nothing_in_3d_and_no_issue() -> R {
        let Fx { mut s, walls, sec, ceiling, .. } = house()?;
        let (was, was_swept, was_listed) = (derived(&s)?, swept(&s)?, listed(&mut s)?);
        assert_eq!(was.0.solids.iter().map(|x| x.entity_ids.clone()).collect::<Vec<_>>(), [vec![walls]]);
        let (_, cuts, seen) = was.1.iter().find(|x| x.0 == ceiling).ok_or("no ceiling plan")?;
        assert!(cuts.is_empty() && seen.as_ref().is_some_and(Vec::is_empty), "the walls under it are not drawn in it");
        assert!(was_swept.iter().any(|x| x.0 == sec) && !was_swept.iter().any(|x| x.0 == ceiling), "{was_swept:?}");
        assert!(was_listed.0.iter().any(|i| i.entity_ids == [walls]), "the walls' own height is a default");

        let drawn = bulkheads(&mut s)?;
        {
            let dp = DrawingProject::new(s.doc()?)?;
            let roles: Vec<LineRole> = dp.entities(ceiling).map(|e| dp.role_of(&e)).collect();
            assert_eq!(roles, [LineRole::Cut, LineRole::Cut, LineRole::Seen]);
        }
        assert_eq!(derived(&s)?, was);
        assert_eq!(swept(&s)?, was_swept);
        assert_eq!(listed(&mut s)?, was_listed);

        for line in drawn {
            let group = property_group(s.doc()?, &[Handle(line.0)], 0).ok_or("no group")?;
            assert_eq!((group.segments, group.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>()), (0, vec!["Role"]));
        }
        let group = property_group(s.doc()?, &[Handle(walls.0)], 0).ok_or("no group")?;
        assert!(group.segments == 4 && group.rows.iter().any(|r| r.label == "Height source"), "{group:?}");
        Ok(())
    }

    #[test]
    fn a_ceiling_plans_line_links_to_the_sections_and_they_move_together() -> R {
        let Fx { mut s, upright, sec, ceiling, .. } = house()?;
        let wall = draw(&mut s, "WALL-EXT", "line", json!({ "points": [[3000, 1000], [3000, 3000]] }))?;
        let links = read_document(s.doc()?)?.links;
        let [link] = &links[..] else { return Err(format!("not one link: {links:?}").into()) };
        assert!([link.a.entity_id, link.b.entity_id].contains(&wall) && [link.a.entity_id, link.b.entity_id].contains(&upright));
        let on_upright = if link.a.entity_id == upright { &link.a } else { &link.b };
        assert!((on_upright.segment_param - 0.9).abs() < 1e-6, "2700 of 3000: {on_upright:?}");

        let xs = |s: &Session| -> T<(f64, f64)> {
            let dp = DrawingProject::new(s.doc()?)?;
            let x = |line: Id| dp.entity(line).and_then(|e| e.polyline.map(|p| p.start.x)).ok_or("no line");
            Ok((x(wall)?, x(upright)?))
        };
        let near = |(a, b): (f64, f64), (c, d): (f64, f64)| (a - c).abs() < 1e-6 && (b - d).abs() < 1e-6;
        assert!(near(xs(&s)?, (3000.0, 4000.0)));
        for (view, line, by, then) in [(ceiling, wall, 200, (3200.0, 4200.0)), (sec, upright, -500, (2700.0, 3700.0))] {
            s.execute("editview", &json!({ "viewId": view.0 }))?;
            s.set_travel(vec![link.id.0]);
            s.execute("move", &json!({ "handles": [format!("{:X}", line.0)], "delta": [by, 0] }))?;
            assert!(near(xs(&s)?, then), "{:?}", xs(&s)?);
        }
        assert_eq!(read_document(s.doc()?)?.links.len(), 1, "still linked");
        Ok(())
    }

    #[test]
    fn unplaced_and_placed_again_a_ceiling_plan_makes_solids_like_any_plan() -> R {
        let Fx { mut s, ceiling, level, .. } = house()?;
        let [outline, ..] = bulkheads(&mut s)?;
        let solid = |s: &Session| -> T<bool> { Ok(derived(s)?.0.solids.iter().any(|x| x.entity_ids.contains(&outline))) };
        assert!(!solid(&s)?);
        s.execute("unplaceview", &json!({ "viewId": ceiling.0 }))?;
        assert!(!solid(&s)?, "a floating plan makes none");
        let transform = json!({ "originX": 0, "originY": 0, "rotation": 0 });
        let place = json!({ "viewId": ceiling.0, "kind": "plan", "levelId": level, "cutElevation": 2700, "transform": transform });
        s.execute("placeview", &place)?;
        assert!(solid(&s)?);
        Ok(())
    }
}
