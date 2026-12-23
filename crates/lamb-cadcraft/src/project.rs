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
        self.read.doc.views.iter().map(view_ref)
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
