//! The after-command observer that keeps `LambDocument.links` true (`cadcraft-integration.md` §7
//! "link formation runs in the after-command hook", §13 phase 3 "TRIM a linked line → links
//! maintained or dropped").
//!
//! [`maintain_links`] compares the drawing before and after one command and, in order:
//! 0. travels: a linked segment the command translated (MOVE, STRETCH, grips) moves the whole face it
//!    is drawn on (LAMB T752, lamb-core `travel_faces`): the partner across each link in the
//!    selection's **travel set**, and on through the partner's other links, explicit ones included,
//!    to every line on that face in every view, by the face's one displacement. The set (TS
//!    T109/T110): a selection box, idle or at a command's prompt, picks the circles it touches
//!    (crossing) or encloses (window), and only a picked circle's link is in it (LAMB T753); a click
//!    on a circle toggles it, `execute`'s `carryLinks` puts in every link for a script, the set dies
//!    with the selection ([`travel_box_observer`] fills it, engine patch 19 holds it). A touched link outside the set is
//!    left to step 2, which drops it once its lines no longer cross (LAMB T514). A segment two faces
//!    would move differently stays put (held). An entity the command changed, a locked layer's line
//!    and an unaccepted AI line never travel — the after-command sweep ([`crate::sweeps`]) re-seats
//!    the last on its slot instead. A straight segment put on another line (a corner dragged, ROTATE,
//!    SCALE) turns its whole face the same way (LAMB T755, [`relined`], `travel_turned_faces`); an arc
//!    that ROTATE or SCALE changed carries only its direct partner (`travel_segment_move`). Partners
//!    slide along their neighbours (`selection-and-link-editing.md` §4b); a slide that doubles a vertex at a collinear neighbour
//!    (LAMB T573) inserts a connector segment, and every link end on that partner past it shifts up
//!    one. Link ends on travelled polylines are then re-seated on their crossings ([`reseat`]);
//! 0b. re-anchors: a link end whose entity the command replaced (TRIM, BREAK erase the original
//!    handle and add a new one per piece) moves onto the new piece in the same view whose segment
//!    is a sub-span of the old one and still holds the anchor point — same link id, origin and
//!    creation stamp (§13 phase 3 "TRIM a linked line → links maintained"). No such piece: the
//!    anchor was cut away and step 1 drops the link (TS `break.ts` `remapAnchor` parity);
//! 0d. remaps vertex edits: a polyline that gained, lost or reversed vertices in place (grips' Add/
//!    Remove Vertex, `pedit` insert / straighten / reverse — same handle, so 0b never runs) keeps
//!    each anchor on its segment; one exactly at a removed vertex drops its link (TS `vertex.ts`
//!    parity, [`crate::revertex`]);
//! 0e. re-anchors on carriers: an end 0b and 0d left alone, whose polyline was joined into another
//!    (FILLET/CHAMFER of two polylines), trimmed, extended, re-ordered or rotated (FILLET removing
//!    segments, closing through a gap) and whose anchor no longer holds its point, moves onto the
//!    segment of its own or another changed entity in the view that lies on the old segment's line
//!    or circle and holds that point ([`crate::refillet`]); none — step 1 or 2 drops it;
//! 1. drops every link with an anchor whose entity is no longer in any view block (ERASE) — the
//!    partner in the other view stays, its marker hollow (LAMB T514: erasing a line never erases its
//!    partner) — and every remembered unlink with an end on such an entity;
//! 2. re-checks every link with an anchor on a touched entity (new, a different polyline or a different layer) or in
//!    a touched view (its document entry, or its host's, changed) with lamb-core's
//!    `link_still_coincides`: a link whose lines no longer cross is dropped — a link exists only
//!    where its lines cross (LAMB T514); a holding link still carrying an old `stale` flag has it
//!    cleared back to `None`;
//!    Then, 2b, stamps each entity new to a view block whose stored role is `Bylayer` and whose layer's
//!    default is `Cut` with a concrete role: `Cut` in a plan, `Seen` in a vertical or detail view
//!    (TS T256 `createEntity.ts` `pushEntity`), so later layer-role edits leave it alone;
//! 3. auto-links each entity new to a view block through its view's markers, skipping a pair of
//!    segments some link already joins (a re-anchored piece crosses the marker its own link fills),
//!    any entity whose resolved role is `Reference` (TS T113), a pair the user unlinked
//!    ([`UnlinkedPair`]) and a marker with more than one candidate ([`lines_at_marker`]: a drawing
//!    error, never resolved by choosing a line);
//!    3b. the same for each other entity the command touched (a different polyline, or in a touched
//!    view): two same-layer lines meeting at a marker are linked however they came to meet, so a
//!    line moved, stretched or trimmed onto a marker or a cut line moved onto a line needs no LINK.
//!    A filled marker is left as it is, and an unaccepted AI line on either end forms no link: it
//!    links through `proposals`, and an explicit link is what accepts it;
//!    3c. sweeps the markers the command changed the company of ([`sweep_markers`]): one whose source
//!    was touched, or that a touched or removed line used to pass through, links the one line left
//!    there, so moving or erasing the extra line of a crowded marker links the pair it leaves, and a
//!    source moved or relayered onto a line links it;
//! 4. relayers: an entity whose layer the command changed carries its automatic-link component to
//!    the new layer, stopping at explicit links (TS SETLAYER, [`crate::relayer`]).
//!
//! [`install`] registers [`link_observer`] on a `Session`, so all of this lands in the command's own
//! undo step. Out of scope: Tier 2 declarations.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};

use cadcraft_doc::{Drawing, Entity, EntityKind, Handle};
use cadcraft_engine::Session;
use cadcraft_engine::travel::SelBox;
use cadcraft_geom::Vec2;
use lamb_core::derivation::linking::{find_auto_links, find_link_for_marker, is_below_marker, link_still_coincides, marker_takes};
use lamb_core::derivation::markers::{Marker, MarkerShape, compute_link_markers_for_view};
use lamb_core::derivation::read::{EntityRef, ProjectRead, ViewKind, ViewRef, view_ref};
use lamb_core::derivation::travel::{FaceTravel, SegmentMove, index_past_connectors, travel_segment_move, travel_turned_faces};
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc, point_at_param, resolved_segments, virtual_corner_entries};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::{Point2, Polyline2};
use lamb_core::model::{Actor, AiOrigin, AnyView, DrawingLayer, Id, Level, LineRole, LinkAnchor, LinkRecord, ProjectDefaults, resolve_entity_role};

use crate::convert::{apply_corners, from_polyline, to_polyline};
use crate::overlays::{marker_radius_at, semi_axes, view_of};
use crate::project::{DrawingProject, Reading, keep_reading};
use crate::schema::{SchemaError, UnlinkedPair, read_document, read_entity_data, set_entity_data, write_document};

/// What [`maintain_links`] changed, as link ids.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaintenanceReport {
    /// Links removed because an anchored entity was erased.
    pub dropped: Vec<Id>,
    /// Links removed because their lines no longer cross.
    pub separated: Vec<Id>,
    /// Stale links whose crossing holds again, flag cleared.
    pub cleared: Vec<Id>,
    /// Automatic links formed by newly drawn entities.
    pub created: Vec<Id>,
    /// Partner entities (not links) slid to follow a rigidly moved linked segment.
    pub travelled: Vec<Id>,
    /// How many of their segments moved, and in how many views.
    pub travelled_lines: usize,
    pub travelled_views: usize,
    /// Segments reached by faces that would move them differently, or whose neighbours could not meet
    /// their turned line, left where they were.
    pub held: usize,
    /// Links moved onto the piece of an entity holding their anchor (TRIM, BREAK).
    pub reanchored: Vec<Id>,
    /// New entities (not links) given a concrete `Cut`/`Seen` role from a cut-default layer.
    pub stamped: Vec<Id>,
    /// Entities (not links) moved to the new layer of a relayered entity in their automatic-link component.
    pub relayered: Vec<Id>,
    /// Travelled partners (not links) whose neighbours could not absorb the whole move, with the
    /// unachieved length in mm (`selection-and-link-editing.md` §4b: reported, not approximated).
    /// The partial slide is still applied; this alone changes nothing.
    pub unreachable: Vec<(Id, f64)>,
    /// Remembered unlinks forgotten because one of their entities left every view block.
    pub unlinks_forgotten: usize,
}

impl MaintenanceReport {
    pub fn is_empty(&self) -> bool {
        self.dropped.is_empty()
            && self.separated.is_empty()
            && self.cleared.is_empty()
            && self.created.is_empty()
            && self.travelled.is_empty()
            && self.reanchored.is_empty()
            && self.stamped.is_empty()
            && self.relayered.is_empty()
            && self.unlinks_forgotten == 0
    }

    /// The one line saying what the command did across its links; `None` when it did nothing.
    /// `grip`: it was a grip edit, and whether it carried its links along or left them behind, which
    /// Ctrl decides (LAMB T754). A link that broke while carried gets no advice.
    pub fn links_line(&self, grip: Option<bool>) -> Option<String> {
        let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let mut parts = Vec::new();
        if self.travelled_lines > 0 {
            parts.push(format!("{} moved in {}", count(self.travelled_lines, "line"), count(self.travelled_views, "view")));
        }
        if self.held > 0 {
            parts.push(format!("{} held", self.held));
        }
        match self.separated.len() {
            0 => {}
            n if grip == Some(true) => parts.push(format!("{} broken", count(n, "link"))),
            n if grip == Some(false) => {
                let them = if n == 1 { "it" } else { "them" };
                parts.push(format!("{} broken (tap Ctrl while dragging to carry {them})", count(n, "link")));
            }
            1 => parts.push("1 link broken (select its circle to carry it)".into()),
            n => parts.push(format!("{n} links broken (select their circles to carry them)")),
        }
        (!parts.is_empty()).then(|| format!("Links: {}", parts.join("; ")))
    }

    /// One echo line per [`Self::unreachable`] entry.
    pub fn unreachable_lines(&self) -> Vec<String> {
        self.unreachable
            .iter()
            .map(|(id, len)| {
                format!("LAMB: {len:.0} mm of the move could not travel to entity {} (its neighbours cannot absorb it)", Handle(id.0).hex())
            })
            .collect()
    }
}

fn derivation_error(message: String) -> SchemaError {
    SchemaError::Malformed { what: "link maintenance".into(), message }
}

/// Entity id → (view id, polyline) over every view block.
pub(crate) type EntityMap = BTreeMap<Id, (Id, Option<Polyline2>)>;

pub(crate) fn entity_map(p: &DrawingProject<'_>) -> EntityMap {
    let mut out = BTreeMap::new();
    for v in p.views() {
        for e in p.entities(v.id) {
            out.insert(e.id, (v.id, e.polyline.map(std::borrow::Cow::into_owned)));
        }
    }
    out
}

/// Entity id → layer over every view block.
fn entity_layers(p: &DrawingProject<'_>) -> BTreeMap<Id, String> {
    p.views().flat_map(|v| p.entities(v.id).map(|e| (e.id, e.layer_id.to_owned())).collect::<Vec<_>>()).collect()
}

/// The entities that are `seen` (true) or `cut` (false); no other role crosses another view's plane.
fn entity_seen(p: &DrawingProject<'_>) -> BTreeMap<Id, bool> {
    let all = p.views().flat_map(|v| p.entities(v.id));
    all.filter_map(|e| match p.role_of(&e) {
        LineRole::Seen => Some((e.id, true)),
        LineRole::Cut => Some((e.id, false)),
        _ => None,
    })
    .collect()
}

fn host_of(v: &AnyView) -> Option<Id> {
    lamb_core::derivation::read::view_ref(v).host_view_id()
}

/// Views whose document entry differs between the two documents, plus views whose host does.
fn touched_views(before: &[AnyView], after: &[AnyView]) -> BTreeSet<Id> {
    let changed: BTreeSet<Id> = after.iter().filter(|v| !before.iter().any(|b| b.id() == v.id() && b == *v)).map(AnyView::id).collect();
    let mut out = changed.clone();
    out.extend(after.iter().filter(|v| host_of(v).is_some_and(|h| changed.contains(&h))).map(AnyView::id));
    out
}

/// The displacement of the anchor at `param` on segment `index` when the command moved it by a
/// **similarity** (rotation, uniform scale, translation, or a mix), else `None`. Same segment count
/// and the segment's bulge unchanged, and either
/// - the anchored segment alone was translated (both its ends by one delta — STRETCH of a whole
///   segment, its neighbours stretching, the §13 phase 3 gate), or
/// - one similarity maps the **whole** polyline: same `closed` flag, every bulge equal, and every
///   before vertex landing on its after vertex within coincidence under the map fitted from `start`
///   and the vertex farthest from it (complex ratio z = (a_k − a_0)/(b_k − b_0)) — ROTATE, SCALE,
///   or a single-segment line with one end stretched.
///
/// A multi-segment polyline with one vertex moved fits neither, nor does a reflection (an arc's
/// bulge flips; non-collinear vertices fail the direct fit); a collinear straight polyline mirrored
/// in place is indistinguishable from a rotation and travels as one. `None` too when the anchor did
/// not move (unchanged, or the rotation's fixed point). The anchor is assumed to sit at its link's
/// crossing, as auto-links create it, so `travel_segment_move`'s after-direction slide lands the
/// partner on the new crossing.
fn similarity_delta(before: &Polyline2, after: &Polyline2, index: usize, param: f64) -> Option<Point2> {
    let tol = TOLERANCE.coincidence_mm;
    if before.segments.len() != after.segments.len() {
        return None;
    }
    let b = resolved_segments(before).into_iter().nth(index)?;
    let a = resolved_segments(after).into_iter().nth(index)?;
    if (a.bulge - b.bulge).abs() > 1e-9 {
        return None;
    }
    let (pb, pa) = (point_at_param(&b, param), point_at_param(&a, param));
    let d = Point2 { x: pa.x - pb.x, y: pa.y - pb.y };
    let moved = d.x.hypot(d.y) > tol;
    let (d_from, d_to) = (Point2 { x: a.from.x - b.from.x, y: a.from.y - b.from.y }, Point2 { x: a.to.x - b.to.x, y: a.to.y - b.to.y });
    if (d_from.x - d_to.x).hypot(d_from.y - d_to.y) <= tol {
        return moved.then_some(d);
    }
    (moved && is_similar(before, after)).then_some(d)
}

fn vertices(p: &Polyline2) -> Vec<Point2> {
    std::iter::once(p.start).chain(p.segments.iter().map(|s| s.to)).collect()
}

/// One similarity maps the whole of `before` onto `after`, vertex for vertex.
fn is_similar(before: &Polyline2, after: &Polyline2) -> bool {
    let tol = TOLERANCE.coincidence_mm;
    if before.segments.len() != after.segments.len()
        || before.closed != after.closed
        || before.segments.iter().zip(&after.segments).any(|(b, a)| (a.bulge - b.bulge).abs() > 1e-9)
    {
        return false;
    }
    let (bv, av) = (vertices(before), vertices(after));
    let (b0, a0) = (before.start, after.start);
    let off = |p: &Point2| (p.x - b0.x).hypot(p.y - b0.y);
    let Some((bf, af)) = bv.iter().zip(&av).max_by(|(i, _), (j, _)| off(i).total_cmp(&off(j))) else { return false };
    let (bx, by) = (bf.x - b0.x, bf.y - b0.y);
    let den = bx * bx + by * by;
    // z as (re, im); a degenerate (all-coincident) polyline can only translate.
    let z = if den.sqrt() <= tol {
        (1.0, 0.0)
    } else {
        let (ax, ay) = (af.x - a0.x, af.y - a0.y);
        ((ax * bx + ay * by) / den, (ay * bx - ax * by) / den)
    };
    bv.iter().zip(&av).all(|(b, a)| {
        let (dx, dy) = (b.x - b0.x, b.y - b0.y);
        let m = Point2 { x: a0.x + z.0 * dx - z.1 * dy, y: a0.y + z.0 * dy + z.1 * dx };
        (m.x - a.x).hypot(m.y - a.y) <= tol
    })
}

/// `after` has the vertices of `before` in another order (a reversal, a new start vertex): the lines
/// are where they were, and an index names another one.
pub(crate) fn is_reordered(before: &Polyline2, after: &Polyline2) -> bool {
    let (bv, av) = (vertices(before), vertices(after));
    let within = |of: &[Point2], all: &[Point2]| of.iter().all(|p| all.iter().any(|q| (p.x - q.x).hypot(p.y - q.y) <= 1e-6));
    bv.len() == av.len() && within(&bv, &av) && within(&av, &bv)
}

/// The command put straight segment `index` on another line without translating it: it moved some
/// vertices of the polyline by one delta and left the rest (a dragged corner, STRETCH), or mapped the
/// whole by a similarity (ROTATE, SCALE). Any other edit that keeps the vertex count is no move.
fn relined(before: &Polyline2, after: &Polyline2, index: usize) -> bool {
    let nth = |p: &Polyline2| resolved_segments(p).into_iter().nth(index);
    let (Some(b), Some(a)) = (nth(before), nth(after)) else { return false };
    if is_arc(a.bulge) || is_arc(b.bulge) || before.segments.len() != after.segments.len() || before.closed != after.closed {
        return false;
    }
    let (dx, dy) = (b.to.x - b.from.x, b.to.y - b.from.y);
    let len = dx.hypot(dy);
    let off = |p: Point2| ((p.x - b.from.x) * dy - (p.y - b.from.y) * dx).abs();
    if len <= TOLERANCE.coincidence_mm || off(a.from).max(off(a.to)) <= 1e-6 * len {
        return false;
    }
    let mut shifts =
        vertices(before).into_iter().zip(vertices(after)).map(|(b, a)| Point2 { x: a.x - b.x, y: a.y - b.y }).filter(|d| d.x.hypot(d.y) > 1e-6);
    let one_delta = shifts.next().is_some_and(|first| shifts.all(|d| (d.x - first.x).hypot(d.y - first.y) <= 1e-6));
    one_delta || is_similar(before, after)
}

/// Segment `index` was translated: both its ends moved by one delta.
fn is_translation(before: &Polyline2, after: &Polyline2, index: usize) -> bool {
    let nth = |p: &Polyline2| resolved_segments(p).into_iter().nth(index);
    let (Some(b), Some(a)) = (nth(before), nth(after)) else { return false };
    let (fx, fy) = (a.from.x - b.from.x, a.from.y - b.from.y);
    let (tx, ty) = (a.to.x - b.to.x, a.to.y - b.to.y);
    (fx - tx).hypot(fy - ty) <= TOLERANCE.coincidence_mm
}

/// Step 0, travel. Every segment the command translated that has a link in `travel_set` moves its
/// whole face, and so does every straight one it put on another line ([`relined`],
/// [`travel_turned_faces`]). An arc it turned or scaled ([`similarity_delta`], not a translation)
/// slides only its direct partner, by `travel_segment_move`, each partner at most once,
/// in `doc.links` order. The new geometry goes into `after`, keeping each entity's handle, layer and
/// `ext`. A partial slide (`unreachable`) is applied too, and reported with its unachieved length.
fn travel(before_entities: &EntityMap, after: &mut Drawing, travel_set: &[Id], report: &mut MaintenanceReport) -> Result<(), SchemaError> {
    if travel_set.is_empty() {
        return Ok(());
    }
    let travels = {
        let p = DrawingProject::new(after)?;
        let after_entities = entity_map(&p);
        let pair = |id: Id| match (before_entities.get(&id), after_entities.get(&id)) {
            (Some((bv, Some(bp))), Some((av, Some(ap)))) if bv == av => Some((bp, ap)),
            _ => None,
        };
        let (travels, held) = travels_of(&p, &pair, travel_set)?;
        report.held = held;
        travels
    };
    for t in &travels {
        let lengths = t.unreachable.iter().map(|u| u.x.hypot(u.y)).filter(|len| *len > TOLERANCE.coincidence_mm);
        report.unreachable.extend(lengths.map(|len| (t.entity_id, len)));
    }
    let moved: Vec<&FaceTravel> = travels.iter().filter(|t| t.lines > 0).collect();
    report.travelled = moved.iter().map(|t| t.entity_id).collect();
    report.travelled_lines = moved.iter().map(|t| t.lines).sum();
    report.travelled_views = moved.iter().map(|t| t.view_id).collect::<BTreeSet<_>>().len();
    apply_travels(after, &travels)
}

/// What [`travel`] moves in `p`, the project after the command, and how many segments it held. `pair`
/// is an entity's polyline before and after the command: `None` when it has none on either side, or
/// is in another view.
fn travels_of<'x>(
    p: &impl ProjectRead,
    pair: &impl Fn(Id) -> Option<(&'x Polyline2, &'x Polyline2)>,
    travel_set: &[Id],
) -> Result<(Vec<FaceTravel>, usize), SchemaError> {
    let travel_set: BTreeSet<Id> = travel_set.iter().copied().collect();
    let changed = |id: Id| pair(id).is_none_or(|(b, a)| b != a);
    let mut moves: Vec<SegmentMove> = Vec::new();
    let mut turned: Vec<(Id, usize)> = Vec::new();
    let mut arcs: Vec<(&LinkRecord, &LinkAnchor, &LinkAnchor, Point2)> = Vec::new();
    for link in p.links().filter(|l| travel_set.contains(&l.id)) {
        for (mine, other) in [(&link.a, &link.b), (&link.b, &link.a)] {
            let Some((bp, ap)) = pair(mine.entity_id).filter(|(b, a)| b != a && !is_reordered(b, a)) else { continue };
            let at = (mine.entity_id, mine.segment_index);
            let translated = is_translation(bp, ap, mine.segment_index);
            if !translated && relined(bp, ap, mine.segment_index) {
                if !turned.contains(&at) {
                    turned.push(at);
                }
                continue;
            }
            let Some(delta) = similarity_delta(bp, ap, mine.segment_index, mine.segment_param) else { continue };
            if !translated {
                if ap.segments.get(mine.segment_index).is_some_and(|s| is_arc(s.bulge)) {
                    arcs.push((link, mine, other, delta));
                }
            } else if !moves.iter().any(|m| (m.entity_id, m.segment_index) == at) {
                moves.push(SegmentMove { entity_id: mine.entity_id, segment_index: mine.segment_index, delta });
            }
        }
    }
    let walk = travel_turned_faces(p, &moves, &turned, |id| travel_set.contains(&id), changed);
    let held = walk.held.len();
    let mut travels = walk.moved;
    for (link, mine, other, delta) in arcs {
        // An unaccepted AI line is the sweep's to move (`crate::sweeps`); travelling it would
        // read as a user edit and accept it by divergence.
        if changed(other.entity_id)
            || travels.iter().any(|t| t.entity_id == other.entity_id)
            || p.entity(other.entity_id).is_some_and(|e| is_proposal(&e))
        {
            continue;
        }
        let Some(view_id) = p.entity_view_id(other.entity_id) else { continue };
        let Some(t) = travel_segment_move(p, link, mine, delta).map_err(derivation_error)? else { continue };
        let lines = usize::from(pair(t.entity_id).is_some_and(|(_, now)| *now != t.geometry));
        let unreachable = t.unreachable.into_iter().collect();
        travels.push(FaceTravel { entity_id: t.entity_id, view_id, geometry: t.geometry, lines, unreachable, inserted: t.inserted });
    }
    Ok((travels, held))
}

/// A drawing as it is before the running command, parsed once and kept from one cursor move to the
/// next (LAMB T782).
pub(crate) struct Before {
    uid: u64,
    revision: u64,
    /// While this is held no other drawing takes the address, and an edit of this one leaves it.
    drawing: Weak<Drawing>,
    read: Arc<Reading>,
    /// Each view's entities, in the document's order.
    views: Vec<(Id, Vec<Kept>)>,
    /// Entity id -> its place in `views`.
    at: BTreeMap<Id, (usize, usize)>,
}

/// An [`EntityRef`] that owns what it names.
struct Kept {
    id: Id,
    role: LineRole,
    layer: String,
    polyline: Option<Polyline2>,
    ai_origin: Option<AiOrigin>,
}

impl Before {
    pub(crate) fn new(uid: u64, revision: u64, drawing: &Arc<Drawing>) -> Result<Self, SchemaError> {
        let p = DrawingProject::new(drawing)?;
        let keep = |e: EntityRef<'_>| Kept {
            id: e.id,
            role: e.role,
            layer: e.layer_id.to_owned(),
            polyline: e.polyline.map(Cow::into_owned),
            ai_origin: e.ai_origin.cloned(),
        };
        let views: Vec<(Id, Vec<Kept>)> = p.views().map(|v| (v.id, p.entities(v.id).map(keep).collect())).collect();
        let places = views.iter().enumerate().flat_map(|(v, (_, es))| es.iter().enumerate().map(move |(i, e)| (e.id, (v, i))));
        let at = places.collect();
        let read = p.reading().clone();
        keep_reading(drawing, &read);
        Ok(Before { uid, revision, drawing: Arc::downgrade(drawing), read, views, at })
    }

    /// It was read from this state of this drawing.
    pub(crate) fn is_of(&self, uid: u64, revision: u64, drawing: &Arc<Drawing>) -> bool {
        self.uid == uid && self.revision == revision && std::ptr::eq(self.drawing.as_ptr(), Arc::as_ptr(drawing))
    }

    fn polyline(&self, id: Id) -> Option<&Polyline2> {
        let (view, i) = *self.at.get(&id)?;
        self.views.get(view)?.1.get(i)?.polyline.as_ref()
    }
}

/// [`Before`] with the polylines a pick at the cursor would change.
struct Moved<'a> {
    before: &'a Before,
    changed: BTreeMap<Id, Option<Polyline2>>,
}

impl ProjectRead for Moved<'_> {
    fn views(&self) -> impl Iterator<Item = ViewRef<'_>> {
        self.before.read.doc.views.iter().map(view_ref)
    }

    fn entities(&self, view: Id) -> impl Iterator<Item = EntityRef<'_>> {
        self.before.views.iter().filter(move |(id, _)| *id == view).flat_map(|(_, es)| es).map(move |e| EntityRef {
            id: e.id,
            view_id: view,
            role: e.role,
            layer_id: &e.layer,
            polyline: self.changed.get(&e.id).unwrap_or(&e.polyline).as_ref().map(Cow::Borrowed),
            ai_origin: e.ai_origin.as_ref(),
        })
    }

    fn links(&self) -> impl Iterator<Item = &LinkRecord> {
        self.before.read.doc.links.iter()
    }

    fn layers(&self) -> &[DrawingLayer] {
        &self.before.read.layers
    }

    fn level(&self, id: Id) -> Option<&Level> {
        self.before.read.doc.levels.iter().find(|l| l.id == id)
    }

    fn defaults(&self) -> &ProjectDefaults {
        &self.before.read.doc.defaults
    }

    fn suppressed_proposals(&self) -> &[String] {
        &self.before.read.doc.suppressed_proposals
    }
}

/// `e`'s polyline as [`DrawingProject`] reads it.
pub(crate) fn polyline_of(e: &Entity) -> Result<Option<Polyline2>, SchemaError> {
    let corners = read_entity_data(&e.common)?.corners;
    Ok(to_polyline(e).ok().map(|c| {
        let mut p = c.polyline;
        apply_corners(&mut p, &corners);
        p
    }))
}

/// Object `h` of `d` as the command would leave it, its virtual corners kept on their vertices.
fn as_moved(d: &Drawing, h: Handle, kind: &EntityKind) -> Result<Entity, SchemaError> {
    let missing = || derivation_error(format!("no object {}", h.hex()));
    let was = d.entity(h).ok_or_else(missing)?;
    let mut now = Entity::clone(was);
    now.kind = kind.clone();
    if read_entity_data(&was.common)?.corners.is_empty() {
        return Ok(now);
    }
    let alone = |e: &Entity| {
        let mut d = Drawing::new_metric();
        d.model.push(e.clone());
        d
    };
    let mut after = alone(&now);
    crate::corners::maintain_corners(&alone(was), &mut after)?;
    Ok(Entity::clone(after.entity(h).ok_or_else(missing)?))
}

/// The lines that travel when `moved` (each object as the command would leave it) is applied to `d`,
/// which `before` was read from: their views and new geometry, by the same steps as the command's own
/// maintenance up to step 0.
pub(crate) fn preview_travel(
    before: &Before,
    d: &Drawing,
    moved: &[(Handle, EntityKind)],
    travel_set: &[Id],
) -> Result<Vec<(Id, Polyline2)>, SchemaError> {
    let mut after = Moved { before, changed: BTreeMap::new() };
    for (h, kind) in moved {
        after.changed.insert(Id(h.0), polyline_of(&as_moved(d, *h, kind)?)?);
    }
    let pair = |id: Id| {
        let was = before.polyline(id)?;
        Some((was, after.changed.get(&id).map_or(Some(was), Option::as_ref)?))
    };
    let (travels, _) = travels_of(&after, &pair, travel_set)?;
    let mut lines = Vec::new();
    for t in travels.iter().filter(|t| t.lines > 0) {
        // Read back as written, so the preview is the line the pick stores.
        let Some(e) = d.entity(Handle(t.entity_id.0)) else { continue };
        let mut e = Entity::clone(e);
        redraw(&mut e, &t.geometry)?;
        lines.extend(polyline_of(&e)?.map(|p| (t.view_id, p)));
    }
    Ok(lines)
}

/// Writes every travelled entity's geometry and keeps the links on them true: ends past an inserted
/// connector shift up, then ends are re-seated on their crossings.
pub(crate) fn apply_travels(after: &mut Drawing, travels: &[FaceTravel]) -> Result<(), SchemaError> {
    let moved: Vec<&FaceTravel> = travels.iter().filter(|t| t.lines > 0).collect();
    if moved.is_empty() {
        return Ok(());
    }
    let writes: Vec<(Id, Polyline2)> = moved.iter().map(|t| (t.entity_id, t.geometry.clone())).collect();
    write_travelled(after, &writes)?;
    let shifts: Vec<(Id, Vec<usize>)> = moved.iter().filter(|t| !t.inserted.is_empty()).map(|t| (t.entity_id, t.inserted.clone())).collect();
    shift_past_connectors(after, &shifts)?;
    reseat(after, &moved.iter().map(|t| t.entity_id).collect())
}

/// The markers of the views of one reading of a drawing, each view's worked out once, when first asked for.
#[derive(Default)]
struct ViewMarkers(BTreeMap<Id, Vec<Marker>>);

impl ViewMarkers {
    fn of(&mut self, p: &DrawingProject<'_>, view: Id) -> Result<&[Marker], SchemaError> {
        Ok(match self.0.entry(view) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => e.insert(compute_link_markers_for_view(p, view).map_err(derivation_error)?),
        })
    }

    /// `link_still_coincides`, without working a view's markers out again for every link.
    fn hold(&mut self, p: &DrawingProject<'_>, link: &LinkRecord) -> Result<bool, SchemaError> {
        let holds = self.holds_one_way(p, &link.a, &link.b)? || self.holds_one_way(p, &link.b, &link.a)?;
        debug_assert_eq!(Ok(holds), link_still_coincides(p, link));
        Ok(holds)
    }

    fn holds_one_way(&mut self, p: &DrawingProject<'_>, drawn: &LinkAnchor, source: &LinkAnchor) -> Result<bool, SchemaError> {
        let Some(entity) = p.entity(drawn.entity_id) else { return Ok(false) };
        let Some(seg) = entity.polyline.as_deref().and_then(|poly| resolved_segments(poly).into_iter().find(|s| s.index == drawn.segment_index))
        else {
            return Ok(false);
        };
        let at = point_at_param(&seg, drawn.segment_param);
        let markers = self.of(p, entity.view_id)?;
        let marker = markers.iter().find(|m| m.source_entity_id == source.entity_id && m.source_segment_index == source.segment_index);
        Ok(marker.is_some_and(|m| marker_takes(p, m, &entity) && (m.position.x - at.x).hypot(m.position.y - at.y) <= marker_reach()))
    }
}

/// Puts each end of every link touching a `moved` entity back on its crossing. A slide changes a
/// segment's length, so a stored param drifts off the crossing, and with both ends drifting a live
/// link reads as broken. An end moves only when the marker its partner makes in its view lies on its
/// own segment (within a link's slack) and it is not there already.
fn reseat(after: &mut Drawing, moved: &BTreeSet<Id>) -> Result<(), SchemaError> {
    let (seats, mut doc) = {
        let p = DrawingProject::new(after)?;
        let entities = entity_map(&p);
        let mut markers = ViewMarkers::default();
        let mut seats: Vec<(Id, Option<f64>, Option<f64>)> = Vec::new();
        for link in p.document().links.iter().filter(|l| moved.contains(&l.a.entity_id) || moved.contains(&l.b.entity_id)) {
            let mut seat = |end: &LinkAnchor, source: &LinkAnchor| -> Result<Option<f64>, SchemaError> {
                let Some((view, Some(poly))) = entities.get(&end.entity_id) else { return Ok(None) };
                let Some(seg) = resolved_segments(poly).into_iter().nth(end.segment_index) else { return Ok(None) };
                let at = point_at_param(&seg, end.segment_param);
                // An arc can cross twice: the crossing nearest where the end was.
                let nearest = markers
                    .of(&p, *view)?
                    .iter()
                    .filter(|m| m.source_entity_id == source.entity_id && m.source_segment_index == source.segment_index)
                    .map(|m| (closest_point_on_segment(&seg, m.position), (m.position.x - at.x).hypot(m.position.y - at.y)))
                    .filter(|(c, _)| c.distance <= marker_reach())
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                Ok(nearest.filter(|(_, off)| *off > TOLERANCE.coincidence_mm).map(|(c, _)| c.t))
            };
            let (a, b) = (seat(&link.a, &link.b)?, seat(&link.b, &link.a)?);
            if a.is_some() || b.is_some() {
                seats.push((link.id, a, b));
            }
        }
        if seats.is_empty() {
            return Ok(());
        }
        (seats, p.document().clone())
    };
    for link in &mut doc.links {
        let Some((_, a, b)) = seats.iter().find(|(id, _, _)| *id == link.id) else { continue };
        link.a.segment_param = a.unwrap_or(link.a.segment_param);
        link.b.segment_param = b.unwrap_or(link.b.segment_param);
    }
    write_document(after, &doc)
}

/// T573: moves each link end on a travelled partner up by one per connector inserted at or below
/// its running index, param unchanged — the vertices moved too, so step 0d's subsequence detection
/// cannot see the insertion. Writes the document once, only if needed.
fn shift_past_connectors(after: &mut Drawing, shifts: &[(Id, Vec<usize>)]) -> Result<(), SchemaError> {
    if shifts.is_empty() {
        return Ok(());
    }
    let mut doc = read_document(after)?;
    let mut changed = false;
    for link in &mut doc.links {
        for end in [&mut link.a, &mut link.b] {
            let Some((_, inserted)) = shifts.iter().find(|(id, _)| *id == end.entity_id) else { continue };
            let index = index_past_connectors(end.segment_index, inserted);
            if index != end.segment_index {
                end.segment_index = index;
                changed = true;
            }
        }
    }
    if changed {
        write_document(after, &doc)?;
    }
    Ok(())
}

/// Gives `e` a travelled geometry, keeping its handle, layer and `ext`; an LWPOLYLINE's corner tags
/// are re-derived with it, so `ext` never disagrees with what was written.
fn redraw(e: &mut Entity, geometry: &Polyline2) -> Result<(), SchemaError> {
    let (kind, _) = from_polyline(geometry);
    let corners = if matches!(kind, EntityKind::LwPolyline(_)) { virtual_corner_entries(geometry) } else { Vec::new() };
    e.kind = kind;
    let mut data = read_entity_data(&e.common)?;
    data.corners = corners;
    set_entity_data(&mut e.common, &data)
}

/// Writes each travelled partner's new geometry into `after` ([`redraw`]).
fn write_travelled(after: &mut Drawing, writes: &[(Id, Polyline2)]) -> Result<(), SchemaError> {
    for (id, geometry) in writes {
        let mut done = Ok(());
        after.modify_entity(Handle(id.0), |e| done = redraw(e, geometry)).map_err(|e| derivation_error(e.to_string()))?;
        done?;
    }
    Ok(())
}

/// `piece` lies along `old`: both its ends within coincidence of `old`, and the same curvature sign.
fn is_sub_span(old: &ResolvedSegment, piece: &ResolvedSegment) -> bool {
    let tol = TOLERANCE.coincidence_mm;
    let sign = |b: f64| {
        if b.abs() <= 1e-12 {
            0
        } else if b > 0.0 {
            1
        } else {
            -1
        }
    };
    sign(old.bulge) == sign(piece.bulge)
        && closest_point_on_segment(old, piece.from).distance <= tol
        && closest_point_on_segment(old, piece.to).distance <= tol
}

/// Step 0b, re-anchor. For each link end whose entity is gone from `after`, finds the first entity
/// new in `after` (handle order) in the same view with a segment that is a sub-span of the old
/// anchored segment and holds the old anchor point, and moves the end there. Ends with no such
/// piece are left for step 1 to drop. Writes `after`'s document once, only when something moved.
fn reanchor(before_entities: &EntityMap, after: &mut Drawing) -> Result<Vec<Id>, SchemaError> {
    let tol = TOLERANCE.coincidence_mm;
    let (links, moved) = {
        let p = DrawingProject::new(after)?;
        let after_entities = entity_map(&p);
        let new: Vec<(Id, Id, Vec<ResolvedSegment>)> = after_entities
            .iter()
            .filter(|(id, _)| !before_entities.contains_key(id))
            .filter_map(|(id, (view, poly))| poly.as_ref().map(|poly| (*id, *view, resolved_segments(poly))))
            .collect();
        let remap = |end: &LinkAnchor| -> Option<LinkAnchor> {
            if after_entities.contains_key(&end.entity_id) {
                return None;
            }
            let (view, Some(old_poly)) = before_entities.get(&end.entity_id)? else { return None };
            let old = resolved_segments(old_poly).into_iter().nth(end.segment_index)?;
            let at = point_at_param(&old, end.segment_param);
            new.iter().filter(|(_, v, _)| v == view).find_map(|(id, _, segs)| {
                segs.iter().filter(|s| is_sub_span(&old, s)).find_map(|s| {
                    let c = closest_point_on_segment(s, at);
                    (c.distance <= tol).then_some(LinkAnchor { entity_id: *id, segment_index: s.index, segment_param: c.t })
                })
            })
        };
        let mut moved = Vec::new();
        let links: Vec<LinkRecord> = p
            .document()
            .links
            .iter()
            .map(|link| {
                let (a, b) = (remap(&link.a), remap(&link.b));
                if a.is_none() && b.is_none() {
                    return link.clone();
                }
                let mut l = link.clone();
                if let Some(a) = a {
                    l.a = a;
                }
                if let Some(b) = b {
                    l.b = b;
                }
                moved.push(l.id);
                l
            })
            .collect();
        (links, moved)
    };
    if !moved.is_empty() {
        let mut doc = read_document(after)?;
        doc.links = links;
        write_document(after, &doc)?;
    }
    Ok(moved)
}

/// Step 2b, creation-time role (TS T256 `pushEntity`): each of `new_entities` stored as `Bylayer`
/// on a layer whose default is `Cut` gets `Cut` in a plan view and `Seen` in a vertical or detail
/// view, written into its `EntityData`. Any other layer default, or a concrete stored role, is left.
fn stamp_roles(after: &mut Drawing, new_entities: &[Id]) -> Result<Vec<Id>, SchemaError> {
    if new_entities.is_empty() {
        return Ok(Vec::new());
    }
    let writes: Vec<(Id, LineRole)> = {
        let p = DrawingProject::new(after)?;
        new_entities
            .iter()
            .filter_map(|id| {
                let e = p.entity(*id)?;
                if e.role != LineRole::Bylayer {
                    return None;
                }
                let layer = p.layers().iter().find(|l| l.id == e.layer_id)?;
                if layer.default_role != LineRole::Cut {
                    return None;
                }
                let role = if p.view(e.view_id)?.kind == ViewKind::Plan { LineRole::Cut } else { LineRole::Seen };
                Some((*id, role))
            })
            .collect()
    };
    for (id, role) in &writes {
        let mut err = None;
        after
            .modify_entity(Handle(id.0), |e| {
                err = read_entity_data(&e.common)
                    .and_then(|mut data| {
                        data.role = *role;
                        set_entity_data(&mut e.common, &data)
                    })
                    .err();
            })
            .map_err(|e| derivation_error(e.to_string()))?;
        if let Some(e) = err {
            return Err(e);
        }
    }
    Ok(writes.into_iter().map(|(id, _)| id).collect())
}

/// Some link already joins segment `a` to segment `b`, either way round.
fn already_joined(links: &[LinkRecord], r: &LinkRecord) -> bool {
    let key = |x: &LinkAnchor| (x.entity_id, x.segment_index);
    links.iter().any(|l| {
        let (la, lb, ra, rb) = (key(&l.a), key(&l.b), key(&r.a), key(&r.b));
        (la == ra && lb == rb) || (la == rb && lb == ra)
    })
}

/// How far a line may miss a marker and still meet it: `find_auto_links`' slack.
fn marker_reach() -> f64 {
    TOLERANCE.coincidence_mm + 2.0
}

/// The same-layer lines of `view` passing through marker `m`, the candidates for its link: one
/// `(entity, nearest segment)` per line (a corner on the marker is one line). A `Reference` line is
/// no candidate, and neither is an unaccepted AI line: it is a proposal, which drawing over erases.
/// Nor is a line the marker does not take ([`marker_takes`]).
pub(crate) fn lines_at_marker(p: &DrawingProject<'_>, view: Id, m: &Marker) -> Vec<(Id, usize)> {
    let Some(layer) = p.entity(m.source_entity_id).map(|e| e.layer_id.to_owned()) else { return Vec::new() };
    let reach = marker_reach();
    p.entities(view)
        .filter(|e| e.layer_id == layer && !is_proposal(e) && resolve_entity_role(p.layers(), e.role, e.layer_id) != LineRole::Reference)
        .filter(|e| marker_takes(p, m, e))
        .filter_map(|e| {
            let nearest = resolved_segments(e.polyline.as_deref()?)
                .iter()
                .map(|seg| (seg.index, closest_point_on_segment(seg, m.position).distance))
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            (nearest.1 <= reach).then_some((e.id, nearest.0))
        })
        .collect()
}

/// An unaccepted AI line.
pub(crate) fn is_proposal(e: &EntityRef<'_>) -> bool {
    e.ai_origin.is_some_and(|o| !o.accepted)
}

/// The marker a found link's `b` end names, among `markers` of the link's own view.
fn marker_of<'m>(markers: &'m [Marker], b: &LinkAnchor) -> Option<&'m Marker> {
    markers.iter().find(|m| {
        m.source_entity_id == b.entity_id && m.source_segment_index == b.segment_index && (m.source_segment_param - b.segment_param).abs() <= 1e-9
    })
}

/// More than one candidate for a link of `line` through `m`: several lines through it, or (seen from
/// the other side) a same-layer line of its source view that `line` could link to at the same point. A line of a different source view
/// is not a rival: one plan line can meet two sections where their cut lines cross.
fn ambiguous(p: &DrawingProject<'_>, line: &EntityRef<'_>, markers: &[Marker], m: &Marker) -> bool {
    let reach = marker_reach();
    let layer = p.entity(m.source_entity_id).map(|e| e.layer_id.to_owned());
    lines_at_marker(p, line.view_id, m).len() > 1
        || markers.iter().any(|o| {
            o.source_entity_id != m.source_entity_id
                && o.source_view_id == m.source_view_id
                && (o.position.x - m.position.x).hypot(o.position.y - m.position.y) <= reach
                && marker_takes(p, o, line)
                && p.entity(o.source_entity_id).is_some_and(|e| Some(e.layer_id.to_owned()) == layer && !is_proposal(&e))
        })
}

/// `r` joins the pair `u` remembers: the same two entities, each end of `r` lying on `u`'s segment
/// of that entity. A corner makes one crossing a marker on each of its segments, and unlinking one
/// unlinks the crossing.
pub(crate) fn unlink_covers(p: &DrawingProject<'_>, u: &UnlinkedPair, r: &LinkRecord) -> bool {
    unlink_covers_ends(p, u, &r.a, &r.b)
}

/// [`unlink_covers`] for a link that does not exist: its two ends.
pub(crate) fn unlink_covers_ends(p: &DrawingProject<'_>, u: &UnlinkedPair, a: &LinkAnchor, b: &LinkAnchor) -> bool {
    let on = |(id, index): (Id, usize), end: &LinkAnchor| {
        if id != end.entity_id {
            return false;
        }
        if index == end.segment_index {
            return true;
        }
        let Some(segments) = p.entity(id).and_then(|e| e.polyline.as_deref().map(resolved_segments)) else { return false };
        let (Some(held), Some(own)) = (segments.get(index), segments.get(end.segment_index)) else { return false };
        closest_point_on_segment(held, point_at_param(own, end.segment_param)).distance <= TOLERANCE.coincidence_mm
    };
    (on(u.a, a) && on(u.b, b)) || (on(u.a, b) && on(u.b, a))
}

/// Steps 3 and 3b: appends the links each of `ids` forms through its view's markers, in turn, each
/// seeing the links of the ones before it. `widened`: they are step 3b's entities, which the command
/// touched rather than created.
fn auto_link(after: &mut Drawing, ids: &[Id], now: &str, widened: bool, report: &mut MaintenanceReport) -> Result<(), SchemaError> {
    let mut left = ids.iter();
    while !left.as_slice().is_empty() {
        // One reading serves until an entity forms links.
        let (mut records, mut doc) = {
            let p = DrawingProject::new(after)?;
            let mut formed = Vec::new();
            for &id in left.by_ref() {
                formed = links_formed(&p, id, now, widened)?;
                if !formed.is_empty() {
                    break;
                }
            }
            if formed.is_empty() {
                return Ok(());
            }
            (formed, p.document().clone())
        };
        for r in &mut records {
            r.id = Id(after.new_handle().0);
            report.created.push(r.id);
        }
        doc.links.extend(records);
        write_document(after, &doc)?;
    }
    Ok(())
}

/// The links entity `id` of `p` forms ([`auto_link`]), their own ids still to be given.
fn links_formed(p: &DrawingProject<'_>, id: Id, now: &str, widened: bool) -> Result<Vec<LinkRecord>, SchemaError> {
    let actor = Actor::User { user_id: "local".into() };
    let Some(entity) = p.entity(id) else { return Ok(Vec::new()) };
    // TS T113: a reference line never auto-links.
    if resolve_entity_role(p.layers(), entity.role, entity.layer_id) == LineRole::Reference || (widened && is_proposal(&entity)) {
        return Ok(Vec::new());
    }
    let mut placeholder = 0u64;
    let mut mint = || {
        placeholder += 1;
        Id(placeholder)
    };
    let doc = p.document();
    let mut found = find_auto_links(p, &entity, &actor, now, &mut mint).map_err(derivation_error)?;
    found.retain(|r| !already_joined(&doc.links, r) && !doc.unlinked.iter().any(|u| unlink_covers(p, u, r)));
    if !found.is_empty() {
        let markers = compute_link_markers_for_view(p, entity.view_id).map_err(derivation_error)?;
        found.retain(|r| {
            let Some(m) = marker_of(&markers, &r.b) else { return false };
            let settled = widened && (m.filled || p.entity(m.source_entity_id).is_some_and(|e| is_proposal(&e)));
            !settled && !ambiguous(p, &entity, &markers, m)
        });
    }
    Ok(found)
}

/// Step 3c: [`auto_link`], as step 3b, for the one line left at each hollow marker the command
/// changed the company of. A marker qualifies when its source is in `touched`, or when it lies within
/// reach of where a touched or removed entity of its view was; a crossing section's marker (LAMB
/// T772) qualifies the same way. A seen marker (LAMB T720) also
/// qualifies when its source is `new`: a new plan line makes no marker in its own view, so a line
/// already in the elevation links when the plan segment it sees end-on is drawn after it, and a `seen`
/// plan line when the face below it is (LAMB T771). A plan's markers below its floor all qualify when a
/// closed `seen` outline of it is new or touched, since that is what lets the plan see them. Nothing to
/// do when the command created, touched and removed nothing.
fn sweep_markers(
    before_entities: &EntityMap,
    after: &mut Drawing,
    touched: &[Id],
    new: &[Id],
    now: &str,
    report: &mut MaintenanceReport,
) -> Result<(), SchemaError> {
    let lines: BTreeSet<Id> = {
        let p = DrawingProject::new(after)?;
        let after_entities = entity_map(&p);
        let changed: Vec<(Id, Vec<ResolvedSegment>)> = before_entities
            .iter()
            .filter(|(id, _)| touched.contains(id) || !after_entities.contains_key(id))
            .map(|(_, (view, poly))| (*view, poly.as_ref().map(resolved_segments).unwrap_or_default()))
            .collect();
        if changed.is_empty() && new.is_empty() {
            return Ok(());
        }
        let opened: BTreeSet<Id> = touched
            .iter()
            .chain(new)
            .filter_map(|id| p.entity(*id))
            .filter(|e| e.polyline.as_deref().is_some_and(|poly| poly.closed) && p.role_of(e) == LineRole::Seen)
            .map(|e| e.view_id)
            .collect();
        let mut lines = BTreeSet::new();
        for view in p.views() {
            for m in compute_link_markers_for_view(&p, view.id).map_err(derivation_error)? {
                let was_there = || {
                    changed
                        .iter()
                        .filter(|(v, _)| *v == view.id)
                        .flat_map(|(_, segments)| segments)
                        .any(|seg| closest_point_on_segment(seg, m.position).distance <= marker_reach())
                };
                let sourced = touched.contains(&m.source_entity_id)
                    || (m.shape == MarkerShape::Diamond && new.contains(&m.source_entity_id))
                    || (opened.contains(&view.id) && is_below_marker(&p, &m));
                if m.filled || !(sourced || was_there()) {
                    continue;
                }
                if let [(line, _)] = lines_at_marker(&p, view.id, &m)[..] {
                    lines.insert(line);
                }
            }
        }
        lines
    };
    auto_link(after, &lines.into_iter().collect::<Vec<_>>(), now, true, report)
}

/// Keeps `after`'s links true to its geometry, given the drawing `before` the command ran and the
/// selection's travel set (`travel`: the only links step 0 may travel). Writes `after`'s LAMB document once per step that changed it; when nothing changes, `after` is
/// left untouched.
pub fn maintain_links(before: &Drawing, after: &mut Drawing, now: &str, travel_set: &[Id]) -> Result<MaintenanceReport, SchemaError> {
    let mut report = MaintenanceReport::default();
    let before_project = DrawingProject::new(before)?;
    let before_entities = entity_map(&before_project);
    let before_views = before_project.document().views.clone();
    let before_links = before_project.document().links.clone();
    let before_layers = entity_layers(&before_project);
    let before_seen = entity_seen(&before_project);
    drop(before_project);

    // 0: travel, before anything reads `after`.
    travel(&before_entities, after, travel_set, &mut report)?;
    // 0b: re-anchor ends whose entity was replaced by pieces, before step 1 would drop them.
    report.reanchored = reanchor(&before_entities, after)?;
    // 0d: vertex inserts, removals and reversals on the same handle keep anchors on their segments.
    let (remapped, dropped) = crate::revertex::remap_vertex_edits(&before_entities, after)?;
    report.reanchored.extend(remapped);
    report.dropped.extend(dropped);
    // 0e: joined, trimmed, extended or re-ordered polylines keep anchors on the segment holding them.
    for id in crate::refillet::reanchor_on_carriers(&before_entities, &before_links, after)? {
        if !report.reanchored.contains(&id) {
            report.reanchored.push(id);
        }
    }

    // 1 + 2: drop and re-check, against one read of `after`.
    let (new_entities, touched_entities, links, unlinked, relayered) = {
        let p = DrawingProject::new(after)?;
        let after_entities = entity_map(&p);
        let after_layers = entity_layers(&p);
        let after_seen = entity_seen(&p);
        let touched_views = touched_views(&before_views, &p.document().views);
        let touched = |id: Id| match after_entities.get(&id) {
            None => false,
            Some((view, poly)) => {
                touched_views.contains(view)
                    || before_entities.get(&id).is_none_or(|(bv, bp)| bv != view || bp != poly)
                    || before_layers.get(&id).is_some_and(|layer| after_layers.get(&id) != Some(layer))
                    // A plan marks the faces below it for `seen` lines only (LAMB T771).
                    || before_seen.get(&id).zip(after_seen.get(&id)).is_some_and(|(was, is)| was != is)
            }
        };
        let mut links = Vec::with_capacity(p.document().links.len());
        let mut changed = false;
        let mut markers = ViewMarkers::default();
        for link in &p.document().links {
            let (a, b) = (link.a.entity_id, link.b.entity_id);
            if !after_entities.contains_key(&a) || !after_entities.contains_key(&b) {
                report.dropped.push(link.id);
                changed = true;
                continue;
            }
            let mut link = link.clone();
            if touched(a) || touched(b) {
                let holds = markers.hold(&p, &link)?;
                if !holds {
                    report.separated.push(link.id);
                    changed = true;
                    continue;
                }
                if link.stale == Some(true) {
                    link.stale = None;
                    report.cleared.push(link.id);
                    changed = true;
                }
            }
            links.push(link);
        }
        let new_entities: Vec<Id> = after_entities.keys().filter(|id| !before_entities.contains_key(id)).copied().collect();
        let touched_entities: Vec<Id> = after_entities.keys().filter(|id| before_entities.contains_key(id) && touched(**id)).copied().collect();
        let held = &p.document().unlinked;
        let unlinked: Vec<UnlinkedPair> =
            held.iter().filter(|u| after_entities.contains_key(&u.a.0) && after_entities.contains_key(&u.b.0)).cloned().collect();
        report.unlinks_forgotten = held.len() - unlinked.len();
        let relayered = after_layers.iter().any(|(id, layer)| before_layers.get(id).is_some_and(|was| was != layer));
        (new_entities, touched_entities, changed.then_some(links), unlinked, relayered)
    };
    if links.is_some() || report.unlinks_forgotten > 0 {
        let mut doc = read_document(after)?;
        if let Some(links) = links {
            doc.links = links;
        }
        doc.unlinked = unlinked;
        write_document(after, &doc)?;
    }

    // 2b: stamp a concrete role on new entities of cut-default layers, before markers and links read it.
    report.stamped = stamp_roles(after, &new_entities)?;

    // 3: auto-link each new entity, in handle order, each seeing the links of the ones before it.
    auto_link(after, &new_entities, now, false, &mut report)?;
    // 3b: then each entity the command touched, so a line that came to meet a marker links too.
    auto_link(after, &touched_entities, now, true, &mut report)?;
    // 3c: then the lines left at a marker the command changed the company of.
    sweep_markers(&before_entities, after, &touched_entities, &new_entities, now, &mut report)?;

    // 4: a layer change carries the entity's automatic-link component with it.
    if relayered {
        report.relayered = crate::relayer::cascade_layers(before, after)?;
    }
    Ok(report)
}

/// The after-command observer: runs [`maintain_links`] on a copy of the current drawing and
/// writes it back only when something changed. A failure is echoed and the drawing is left as the
/// command left it.
pub fn link_observer(s: &mut Session, before: &Arc<Drawing>) {
    let Ok(current) = s.doc() else { return };
    let mut after = current.clone();
    let travel_set: Vec<Id> = s.travel().into_iter().map(Id).collect();
    match maintain_links(before, &mut after, &now(), &travel_set) {
        Ok(report) => {
            let grip = s.grip_edit_has_links().then_some(s.grip_carries_links);
            for line in report.links_line(grip).into_iter().chain(report.unreachable_lines()) {
                s.echo(line);
            }
            // A ceiling line a link carried takes its ceiling plan with it (LAMB T870).
            if !report.travelled.is_empty() {
                match crate::ceilingplan::follow_carried(&mut after) {
                    Ok(said) => said.into_iter().for_each(|line| s.echo(line)),
                    Err(e) => s.echo(format!("LAMB ceiling plans: {e}")),
                }
            }
            if !report.is_empty()
                && let Ok(d) = s.doc_mut()
            {
                *d = after;
            }
        }
        Err(e) => s.echo(format!("LAMB link maintenance: {e}")),
    }
}

/// The selection-box observer (engine patch 19). A box picks circles as it picks lines: the filled
/// markers of the edited view it takes ([`box_takes`]), at the size they are drawn, whose link has an
/// end on an entity now selected. Their links join the travel set, or leave it for a removal box;
/// then every link with no end left on a selected entity leaves it. No box: the set becomes every link
/// of `handles`. Not a LAMB drawing: nothing.
pub fn travel_box_observer(s: &mut Session, handles: &[Handle], bx: Option<SelBox>) {
    let (space, selection, mut travel) = (s.space(), s.selection(), s.travel());
    let r = marker_radius_at(s.state().map(|st| st.view().height).unwrap_or(0.0));
    {
        let Ok(d) = s.doc() else { return };
        let Ok(p) = DrawingProject::new(d) else { return };
        let links = &p.document().links;
        let touches = |l: &LinkRecord, on: &[Handle]| on.contains(&Handle(l.a.entity_id.0)) || on.contains(&Handle(l.b.entity_id.0));
        match bx {
            None => travel = links.iter().filter(|l| touches(l, handles)).map(|l| l.id.0).collect(),
            Some(bx) => {
                let picked: Vec<u64> = view_of(d, &space)
                    .filter(|_| !bx.bounds.is_empty())
                    .and_then(|(_, view)| Some((view, compute_link_markers_for_view(&p, view).ok()?)))
                    .map(|(view, markers)| {
                        let taken = markers.iter().filter(|m| m.filled && box_takes(&bx, m, r));
                        taken.filter_map(|m| find_link_for_marker(&p, m, view)).map(|l| l.id.0).collect()
                    })
                    .unwrap_or_default();
                if bx.removing {
                    travel.retain(|id| !picked.contains(id));
                } else {
                    for id in picked {
                        if !travel.contains(&id) {
                            travel.push(id);
                        }
                    }
                }
                travel.retain(|id| links.iter().any(|l| l.id.0 == *id && touches(l, &selection)));
            }
        }
    }
    let any = !travel.is_empty();
    s.set_travel(travel);
    if any {
        crate::viewpick::prepare(s);
    }
}

/// Whether `bx` takes marker `m` drawn at radius `r`: a crossing box that touches it (its outline or
/// its fill), a window box that encloses it.
fn box_takes(bx: &SelBox, m: &Marker, r: f64) -> bool {
    let (a, b) = semi_axes(m.shape, r);
    if let Some(corners) = &bx.corners {
        return turned_box_takes(corners, bx.crossing, m, (a, b));
    }
    let (lo, hi) = (bx.bounds.min, bx.bounds.max);
    let c = m.position;
    if !bx.crossing {
        return lo.x <= c.x - a && c.x + a <= hi.x && lo.y <= c.y - b && c.y + b <= hi.y;
    }
    // The box's point nearest the centre; the axes scale apart, so it is nearest in the ellipse's
    // (or the diamond's) own measure too.
    marker_measure(m, r, Vec2::new(c.x.max(lo.x).min(hi.x), c.y.max(lo.y).min(hi.y))) <= 1.0
}

/// [`box_takes`] for a box dragged in a turned view, `corners` going round it; `(a, b)` the marker's
/// half axes, which stay along the drawing's.
fn turned_box_takes(corners: &[Vec2; 4], crossing: bool, m: &Marker, (a, b): (f64, f64)) -> bool {
    let diamond = matches!(m.shape, MarkerShape::Diamond);
    // In the marker's own measure: its centre the origin, its outline at 1.
    let own = corners.map(|p| Vec2::new((p.x - m.position.x) / a, (p.y - m.position.y) / b));
    let sides = [(own[0], own[1]), (own[1], own[2]), (own[2], own[3]), (own[3], own[0])];
    let area: f64 = sides.iter().map(|(p, q)| p.x * q.y - q.x * p.y).sum();
    // How far inside the side the centre is, and the marker's own reach towards it.
    let depth = |(p, q): &(Vec2, Vec2)| {
        let n = Vec2::new(p.y - q.y, q.x - p.x) * area.signum();
        let reach = if diamond { n.x.abs().max(n.y.abs()) } else { n.x.hypot(n.y) };
        (-(p.x * n.x + p.y * n.y), reach)
    };
    if !crossing {
        return sides.iter().map(depth).all(|(d, reach)| d >= reach);
    }
    if sides.iter().map(depth).all(|(d, _)| d >= 0.0) {
        return true;
    }
    sides.iter().any(|(p, q)| {
        let e = *q - *p;
        let at = |t: f64| *p + e * if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
        if diamond {
            // |x| + |y| along a side is least at an end or where the side crosses an axis.
            [0.0, 1.0, -p.x / e.x, -p.y / e.y].into_iter().map(at).any(|v| v.x.abs() + v.y.abs() <= 1.0)
        } else {
            let v = at(-(p.x * e.x + p.y * e.y) / (e.x * e.x + e.y * e.y));
            v.x.hypot(v.y) <= 1.0
        }
    })
}

/// How far out `p` is from the centre of marker `m` drawn at radius `r`: 0 there, 1 on its outline.
pub(crate) fn marker_measure(m: &Marker, r: f64, p: Vec2) -> f64 {
    let (a, b) = semi_axes(m.shape, r);
    let (x, y) = ((p.x - m.position.x) / a, (p.y - m.position.y) / b);
    match m.shape {
        MarkerShape::Diamond => x.abs() + y.abs(),
        _ => x.hypot(y),
    }
}

/// Registers [`crate::flatz::flatz_observer`] (every view block entity flattened to Z = 0, LAMB T588,
/// first so everything after it sees flat geometry), [`crate::corners::corner_observer`],
/// [`crate::ceilingplan::ceiling_observer`] (a ceiling plan's cut follows its ceiling line, LAMB T870),
/// [`crate::segmentkeep::segment_observer`] (grid names and height marks stay on their segments, LAMB T875), [`link_observer`],
/// [`crate::tagfollow::tag_follow_observer`] (detail tag tips follow their walls, LAMB T495), [`crate::openingnote::opening_note_observer`] (a door's
/// or window's typed texts follow it, LAMB T800),
/// [`crate::sweeps::sweep_observer`], [`crate::asmview::assembly_edit_observer`], [`crate::repeats::repeat_parameter_observer`] (a
/// repeat's pitch follows its named parameter, LAMB T503), [`crate::assembly::assembly_observer`], [`crate::sheets::sheet_freeze_observer`],
/// [`crate::viewscale::viewscale_observer`] (hand dimensions take their sheet's scale, LAMB T820), [`crate::bubbles::bubble_observer`], [`crate::titleblock::titleblock_observer`] then
/// [`crate::annotations::annotation_observer`] then [`crate::vptitles::vptitle_observer`] (a title stands clear of the marks, LAMB T841) then [`crate::layerhatch::layer_hatch_observer`] then [`crate::holes::hole_observer`] on `s` (each
/// once), so link travel reads corner tags already re-seated by the same command, the AI /
/// solid-cut sweeps see the links already maintained, and the assembly blocks regenerate from all
/// of it; and [`travel_box_observer`] once per process.
pub fn install(s: &mut Session) {
    let _ = cadcraft_engine::travel::register_box_observer(travel_box_observer);
    let fs: [cadcraft_engine::AfterCommand; 19] = [
        crate::flatz::flatz_observer,
        crate::corners::corner_observer,
        crate::ceilingplan::ceiling_observer,
        crate::segmentkeep::segment_observer,
        link_observer,
        crate::tagfollow::tag_follow_observer,
        crate::openingnote::opening_note_observer,
        crate::sweeps::sweep_observer,
        crate::asmview::assembly_edit_observer,
        crate::repeats::repeat_parameter_observer,
        crate::assembly::assembly_observer,
        crate::sheets::sheet_freeze_observer,
        crate::viewscale::viewscale_observer,
        crate::bubbles::bubble_observer,
        crate::titleblock::titleblock_observer,
        crate::annotations::annotation_observer,
        crate::vptitles::vptitle_observer,
        crate::layerhatch::layer_hatch_observer,
        crate::holes::hole_observer,
    ];
    for f in fs {
        if !s.observers.iter().any(|o| std::ptr::fn_addr_eq(*o, f)) {
            s.observers.push(f);
        }
    }
}

/// Now as ISO-8601 UTC with milliseconds (`2026-10-12T09:30:00.000Z`).
#[cfg(not(target_arch = "wasm32"))]
pub fn now() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format_utc_ms(u64::try_from(ms).unwrap_or(u64::MAX))
}

/// `SystemTime::now` panics on wasm32-unknown-unknown; a fixed epoch stamp stands in.
#[cfg(target_arch = "wasm32")]
pub fn now() -> String {
    "1970-01-01T00:00:00.000Z".into()
}

/// Milliseconds since the Unix epoch as ISO-8601 UTC (Howard Hinnant's days-to-civil).
pub fn format_utc_ms(ms: u64) -> String {
    let secs = ms / 1000;
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX / 2);
    let sod = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", sod / 3600, sod % 3600 / 60, sod % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::format_utc_ms;

    #[test]
    fn utc_formatting() {
        assert_eq!(format_utc_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_utc_ms(951_782_400_123), "2000-02-29T00:00:00.123Z");
        assert_eq!(format_utc_ms(1_791_793_845_678), "2026-10-12T08:30:45.678Z");
    }

    // ------------------------------------------- LAMB T720: seen links in an elevation (§5b) --

    mod seen_links {
        use cadcraft_doc::Handle;
        use cadcraft_engine::Session;
        use lamb_core::derivation::markers::compute_link_markers_for_view;
        use lamb_core::derivation::projection::{Uz, vertical_local_to_uz, vertical_uz_to_local};
        use lamb_core::derivation::read::ProjectRead;
        use lamb_core::derivation::resolve::{ProvenanceKind, ResolvedSpan, VerticalExtent, resolve_cut_segment, resolve_cut_segment_inherited};
        use lamb_core::geometry::Point2;
        use lamb_core::geometry::polyline::resolved_segments;
        use lamb_core::model::{Id, LinkRecord};
        use serde_json::json;

        use crate::project::DrawingProject;
        use crate::schedule::tests::{elevation, layer, window_south};
        use crate::schema::read_document;

        type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;
        type R = T<()>;

        struct Fx {
            s: Session,
            plan: Id,
            elev: Id,
            cap: Option<Id>,
        }

        fn line(s: &mut Session, a: Point2, b: Point2) -> T<Id> {
            let r = s.execute("line", &json!({ "points": [[a.x, a.y], [b.x, b.y]] }))?;
            let h = Handle::parse_hex(r["handles"][0].as_str().ok_or("no handle")?).ok_or("bad handle")?;
            Ok(Id(h.0))
        }

        /// `window_south` cut at 1200, the South elevation along y = -1000 (u = x + 500), and,
        /// when `caps`, WALL-EXT caps (2000,0)-(2000,200) and (3000,0)-(3000,200). The plan edited.
        fn fixture(caps: bool) -> T<Fx> {
            let (mut s, plan) = window_south()?;
            s.execute("cutline", &json!({ "planViewId": plan.0, "elevation": 1200 }))?;
            let elev = elevation(&mut s, plan, "South", (-500.0, -1000.0), (5500.0, -1000.0))?;
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
            layer(&mut s, "WALL-EXT")?;
            let cap = if caps {
                let c = line(&mut s, Point2 { x: 2000.0, y: 0.0 }, Point2 { x: 2000.0, y: 200.0 })?;
                line(&mut s, Point2 { x: 3000.0, y: 0.0 }, Point2 { x: 3000.0, y: 200.0 })?;
                Some(c)
            } else {
                None
            };
            Ok(Fx { s, plan, elev, cap })
        }

        /// A point in the elevation's local space.
        fn at(s: &Session, elev: Id, u: f64, z: f64) -> T<Point2> {
            let dp = DrawingProject::new(s.doc()?)?;
            let v = dp.view(elev).ok_or("no elevation")?;
            Ok(vertical_uz_to_local(&v, Uz { u, z }))
        }

        fn round(v: f64) -> f64 {
            (v * 1e6).round() / 1e6
        }

        fn uz_of_line(s: &Session, elev: Id, id: Id) -> T<Vec<(f64, f64)>> {
            let dp = DrawingProject::new(s.doc()?)?;
            let v = dp.view(elev).ok_or("no elevation")?;
            let e = dp.entity(id).ok_or("no line")?;
            let seg = *resolved_segments(e.polyline.as_deref().ok_or("no polyline")?).first().ok_or("no segment")?;
            Ok([seg.from, seg.to].iter().map(|p| vertical_local_to_uz(&v, *p)).map(|q| (round(q.u), round(q.z))).collect())
        }

        fn links_between(s: &Session, a: Id, b: Id) -> T<Vec<LinkRecord>> {
            Ok(read_document(s.doc()?)?
                .links
                .into_iter()
                .filter(|l| (l.a.entity_id == a && l.b.entity_id == b) || (l.a.entity_id == b && l.b.entity_id == a))
                .collect())
        }

        /// Every segment's inherited spans of the room's outer wall polyline.
        fn outer_wall_spans(s: &Session, plan: Id) -> T<Vec<Vec<ResolvedSpan>>> {
            let dp = DrawingProject::new(s.doc()?)?;
            let wall = dp
                .entities(plan)
                .find(|e| e.polyline.as_deref().is_some_and(|p| p.segments.len() == 5 && p.start == Point2 { x: 2000.0, y: 0.0 }))
                .ok_or("no outer wall")?;
            let n = resolved_segments(wall.polyline.as_deref().ok_or("no polyline")?).len();
            Ok((0..n).map(|i| resolve_cut_segment_inherited(&dp, &wall, i)).collect::<Result<_, _>>()?)
        }

        /// A WALL-EXT line in the elevation at the 2000 cap's u, z 900..2100.
        fn draw_jamb(fx: &mut Fx) -> T<Id> {
            fx.s.execute("editview", &json!({ "viewId": fx.elev.0 }))?;
            layer(&mut fx.s, "WALL-EXT")?;
            let (a, b) = (at(&fx.s, fx.elev, 2500.0, 900.0)?, at(&fx.s, fx.elev, 2500.0, 2100.0)?);
            line(&mut fx.s, a, b)
        }

        #[test]
        fn a_box_takes_a_diamond_by_its_drawn_outline() -> R {
            use super::super::{SelBox, box_takes};
            let fx = fixture(true)?;
            let dp = DrawingProject::new(fx.s.doc()?)?;
            let m = compute_link_markers_for_view(&dp, fx.elev)?.into_iter().find(|m| Some(m.source_entity_id) == fx.cap).ok_or("no marker")?;
            // Corners in marker radii from the centre, the radius 100.
            let takes = |crossing: bool, lo: (f64, f64), hi: (f64, f64)| {
                let mut bounds = cadcraft_geom::Bounds2::EMPTY;
                for (x, y) in [lo, hi] {
                    bounds.add(cadcraft_geom::Vec2::new(m.position.x + 100.0 * x, m.position.y + 100.0 * y));
                }
                box_takes(&SelBox { bounds, corners: None, crossing, removing: false }, &m, 100.0)
            };
            // The same, a box turned a quarter of a right angle and more in the drawing.
            let turned = |crossing: bool, (x, y): (f64, f64), half: (f64, f64), deg: f64| {
                let c = cadcraft_geom::Vec2::new(m.position.x + 100.0 * x, m.position.y + 100.0 * y);
                let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .map(|(i, j)| c + cadcraft_geom::Vec2::new(i * half.0, j * half.1).rotate(f64::to_radians(deg)) * 100.0);
                let bounds = cadcraft_geom::Bounds2::from_points(corners);
                box_takes(&SelBox { bounds, corners: Some(corners), crossing, removing: false }, &m, 100.0)
            };
            assert!(turned(false, (0.0, 0.0), (0.75, 0.75), 45.0), "a box along the diamond's sides encloses it");
            assert!(!turned(false, (0.0, 0.0), (0.75, 0.75), 30.0), "its tips outside");
            assert!(turned(true, (0.0, 0.0), (0.1, 0.1), 30.0), "a small box inside it");
            assert!(turned(true, (1.0, 1.0), (0.8, 0.1), 45.0), "its end over a side");
            assert!(!turned(true, (1.0, 1.0), (0.5, 0.1), 45.0), "short of the side, though its bounds reach the diamond's");
            assert!(!turned(true, (1.0, 1.0), (0.1, 0.8), 45.0), "beside it");
            assert!(takes(true, (0.9, -0.05), (2.0, 0.05)), "over a tip");
            assert!(takes(true, (0.45, 0.45), (2.0, 2.0)), "over a side");
            assert!(!takes(true, (0.6, 0.6), (2.0, 2.0)), "inside a circle's outline, clear of the diamond's side");
            assert!(takes(false, (-1.1, -1.1), (1.1, 1.1)), "enclosed");
            assert!(!takes(false, (-1.1, -1.1), (0.9, 1.1)), "a tip outside");
            Ok(())
        }

        fn cap_points(s: &Session, cap: Id) -> T<Vec<(f64, f64)>> {
            let dp = DrawingProject::new(s.doc()?)?;
            let e = dp.entity(cap).ok_or("no cap")?;
            let seg = *resolved_segments(e.polyline.as_deref().ok_or("no polyline")?).first().ok_or("no segment")?;
            Ok(vec![(round(seg.from.x), round(seg.from.y)), (round(seg.to.x), round(seg.to.y))])
        }

        /// The elevation-local delta for `du` along u and `dz` up.
        fn delta(s: &Session, elev: Id, du: f64, dz: f64) -> T<[f64; 2]> {
            let (a, b) = (at(s, elev, 0.0, 0.0)?, at(s, elev, du, dz)?);
            Ok([b.x - a.x, b.y - a.y])
        }

        #[test]
        fn an_elevation_line_through_a_seen_marker_links_and_sets_that_segments_extent() -> R {
            let mut fx = fixture(true)?;
            let cap = fx.cap.ok_or("no cap")?;
            {
                let dp = DrawingProject::new(fx.s.doc()?)?;
                let m: Vec<_> = compute_link_markers_for_view(&dp, fx.elev)?.into_iter().filter(|m| m.source_entity_id == cap).collect();
                assert_eq!(m.len(), 1, "{m:?}");
                assert_eq!(m[0].position, at(&fx.s, fx.elev, 2500.0, 1200.0)?);
            }
            let before = outer_wall_spans(&fx.s, fx.plan)?;
            let n = read_document(fx.s.doc()?)?.links.len();
            let jamb = draw_jamb(&mut fx)?;
            let links = links_between(&fx.s, jamb, cap)?;
            assert_eq!(links.len(), 1, "{links:?}");
            assert_eq!(read_document(fx.s.doc()?)?.links.len(), n + 1, "one new link");
            let plan_end = if links[0].a.entity_id == cap { &links[0].a } else { &links[0].b };
            assert_eq!(plan_end.segment_index, 0);
            {
                let dp = DrawingProject::new(fx.s.doc()?)?;
                let spans = resolve_cut_segment(&dp, &dp.entity(cap).ok_or("no cap")?, 0)?;
                assert_eq!(spans.len(), 1, "{spans:?}");
                assert_eq!(spans[0].provenance, ProvenanceKind::Authored);
                assert_eq!(spans[0].extent, Some(VerticalExtent { bottom: 900.0, top: 2100.0 }));
            }
            assert_eq!(outer_wall_spans(&fx.s, fx.plan)?, before, "the wall polyline's height is untouched");
            Ok(())
        }

        #[test]
        fn a_cap_drawn_after_the_elevation_line_links_too() -> R {
            let mut fx = fixture(false)?;
            let jamb = draw_jamb(&mut fx)?;
            fx.s.execute("editview", &json!({ "viewId": fx.plan.0 }))?;
            layer(&mut fx.s, "WALL-EXT")?;
            let cap = line(&mut fx.s, Point2 { x: 2000.0, y: 0.0 }, Point2 { x: 2000.0, y: 200.0 })?;
            assert_eq!(links_between(&fx.s, jamb, cap)?.len(), 1);
            Ok(())
        }

        #[test]
        fn move_travels_a_seen_link_both_ways_and_a_move_off_the_marker_drops_it() -> R {
            let mut fx = fixture(true)?;
            let cap = fx.cap.ok_or("no cap")?;
            let jamb = draw_jamb(&mut fx)?;
            let hex = |id: Id| format!("{:X}", id.0);

            // The elevation line 100 along +u, the link in the travel set (a crossing box): the cap
            // follows 100 along c_hat (+x).
            let link = links_between(&fx.s, jamb, cap)?.first().ok_or("no link")?.id;
            fx.s.set_travel(vec![link.0]);
            let d = delta(&fx.s, fx.elev, 100.0, 0.0)?;
            fx.s.execute("move", &json!({ "handles": [hex(jamb)], "delta": d }))?;
            assert_eq!(uz_of_line(&fx.s, fx.elev, jamb)?, [(2600.0, 900.0), (2600.0, 2100.0)]);
            assert_eq!(cap_points(&fx.s, cap)?, [(2100.0, 0.0), (2100.0, 200.0)]);
            assert_eq!(links_between(&fx.s, jamb, cap)?.len(), 1, "held");

            // The cap 300 along the gaze (+y): still seen end-on at the same u, the line stays.
            fx.s.execute("editview", &json!({ "viewId": fx.plan.0 }))?;
            fx.s.set_travel(vec![link.0]);
            fx.s.execute("move", &json!({ "handles": [hex(cap)], "delta": [0, 300] }))?;
            assert_eq!(cap_points(&fx.s, cap)?, [(2100.0, 300.0), (2100.0, 500.0)]);
            assert_eq!(uz_of_line(&fx.s, fx.elev, jamb)?, [(2600.0, 900.0), (2600.0, 2100.0)]);
            assert_eq!(links_between(&fx.s, jamb, cap)?.len(), 1, "held");

            // The elevation line up 2000, clear of the marker at z 1200: the link drops.
            fx.s.execute("editview", &json!({ "viewId": fx.elev.0 }))?;
            let d = delta(&fx.s, fx.elev, 0.0, 2000.0)?;
            fx.s.execute("move", &json!({ "handles": [hex(jamb)], "delta": d }))?;
            assert_eq!(uz_of_line(&fx.s, fx.elev, jamb)?, [(2600.0, 2900.0), (2600.0, 4100.0)]);
            assert!(links_between(&fx.s, jamb, cap)?.is_empty(), "dropped");
            Ok(())
        }
    }
}
