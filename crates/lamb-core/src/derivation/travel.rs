//! T108 cross-view link travel (TS `travel.ts`): given a link and a delta applied to one anchor's
//! segment (in that anchor's view's local space), the PARTNER entity's new polyline: its crossing
//! segment translated by the correctly projected delta, its neighbours stretched to reconnect.
//! Plan → vertical shifts the partner by the exact crossing distance along the cut, (d·n)/(c·n)
//! (LAMB T541); vertical → plan translates the plan partner by du along the cut, which moves its
//! crossing by exactly du whatever its angle.
//!
//! [`travel_faces`] (LAMB T752) is the translation case for whole faces: a linked pair of lines is one
//! face in 3D, and every line drawn on it, in every view its links reach, takes the face's one
//! displacement.
//! Pure. Source: LAMB's `docs/06-ui-ux/selection-and-link-editing.md` §4b.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::projection::vertical_basis;
use super::read::{EntityRef, ProjectRead, ViewKind, ViewRef};
use crate::geometry::point::dot2;
use crate::geometry::polyline::{resolved_segments, slide_segment_by_delta, tangent_at_param};
use crate::geometry::tolerance::TOLERANCE;
use crate::geometry::transform2d::{local_to_world_dir2, world_to_local_dir2};
use crate::geometry::{Point2, Point3, Polyline2, Transform2D};
use crate::model::{Id, LinkAnchor, LinkRecord};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TravelResult {
    pub entity_id: Id,
    /// The partner's new polyline.
    pub geometry: Polyline2,
    /// The part of the delta ray-sliding could not absorb, in the PARTNER's local space. `None`
    /// when the full delta was achieved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreachable: Option<Point2>,
    /// LAMB T573: connector segments inserted into `geometry` at doubled vertices, ascending
    /// (see `SegmentSlideResult::inserted`); link ends on the partner past them shift up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserted: Vec<usize>,
}

fn anchors_match(a: &LinkAnchor, b: &LinkAnchor) -> bool {
    a.entity_id == b.entity_id && a.segment_index == b.segment_index
}

/// `findEntityAndView`: the entity and the view whose entity list holds it.
fn entity_and_view<P: ProjectRead>(project: &P, id: Id) -> Option<(EntityRef<'_>, ViewRef<'_>)> {
    project.views().find_map(|v| project.entities(v.id).find(|e| e.id == id).map(|e| (e, v)))
}

fn plan_transform<'a>(view: &ViewRef<'a>) -> Result<&'a Transform2D, String> {
    view.transform().ok_or_else(|| format!("Plan view {} is floating; has no global position", view.id.0))
}

/// A vertical view's transform and its cut line's global direction.
fn vertical_frame<'a, P: ProjectRead>(project: &P, view: &ViewRef<'a>) -> Result<(&'a Transform2D, Point2), String> {
    if view.kind != ViewKind::Vertical {
        return Err(format!("View {} is neither plan nor vertical", view.id.0));
    }
    let t = view.transform().ok_or_else(|| format!("Vertical view {} is floating; has no global position", view.id.0))?;
    let host_id = view.host_view_id().ok_or_else(|| format!("Vertical view {} has no vertical placement", view.id.0))?;
    let host = project.view(host_id).ok_or_else(|| format!("Vertical view {}'s host {} not found", view.id.0, host_id.0))?;
    Ok((t, vertical_basis(view, &host)?.c_hat))
}

/// A view-local 2D delta as a project-global 3D one. A plan delta has dz = 0; a vertical's local
/// delta maps to (du, dz), and du carries into XY along the cut line.
fn moved_delta_to_global3<P: ProjectRead>(project: &P, view: &ViewRef<'_>, delta: Point2) -> Result<Point3, String> {
    if view.kind == ViewKind::Plan {
        let w = local_to_world_dir2(plan_transform(view)?, delta);
        return Ok(Point3 { x: w.x, y: w.y, z: 0.0 });
    }
    let (t, c_hat) = vertical_frame(project, view)?;
    let uz = local_to_world_dir2(t, delta);
    Ok(Point3 { x: c_hat.x * uz.x, y: c_hat.y * uz.x, z: uz.y })
}

/// The inverse of [`moved_delta_to_global3`]. A plan has no Z axis, so dz does not travel into it.
fn global3_to_local_delta<P: ProjectRead>(project: &P, view: &ViewRef<'_>, delta3: Point3) -> Result<Point2, String> {
    let world_xy = Point2 { x: delta3.x, y: delta3.y };
    if view.kind == ViewKind::Plan {
        return Ok(world_to_local_dir2(plan_transform(view)?, world_xy));
    }
    let (t, c_hat) = vertical_frame(project, view)?;
    Ok(world_to_local_dir2(t, Point2 { x: dot2(world_xy, c_hat), y: delta3.z }))
}

pub fn travel_segment_move(
    project: &impl ProjectRead,
    link: &LinkRecord,
    moved_anchor: &LinkAnchor,
    delta: Point2,
) -> Result<Option<TravelResult>, String> {
    let (mine, other) = if anchors_match(&link.a, moved_anchor) {
        (&link.a, &link.b)
    } else if anchors_match(&link.b, moved_anchor) {
        (&link.b, &link.a)
    } else {
        return Ok(None); // moved_anchor isn't either side of this link
    };

    let (Some((moved, moved_view)), Some((partner, partner_view))) =
        (entity_and_view(project, mine.entity_id), entity_and_view(project, other.entity_id))
    else {
        return Ok(None);
    };
    let Some(partner_poly) = partner.polyline.as_deref() else { return Ok(None) };

    let partner_delta = if moved_view.kind == ViewKind::Plan && partner_view.kind == ViewKind::Vertical {
        let Some(moved_poly) = moved.polyline.as_deref() else { return Ok(None) };
        let Some(seg) = resolved_segments(moved_poly).into_iter().nth(mine.segment_index) else { return Ok(None) };
        let t = plan_transform(&moved_view)?;
        let (vt, c_hat) = vertical_frame(project, &partner_view)?;
        // The crossing of a segment translated by `d` with the fixed cut line moves along the cut by
        // s = (d·n)/(c·n), n the segment's normal (for an arc, at the link's crossing). Reading the
        // direction from the current (after) drawing makes it exact for any similarity — a
        // translation keeps it, a rotation or scale gives the moved segment's own new normal.
        let dir = local_to_world_dir2(t, tangent_at_param(&seg, mine.segment_param));
        let n = Point2 { x: -dir.y, y: dir.x };
        let cn = dot2(c_hat, n);
        if cn.abs() < 1e-9 {
            return Ok(None); // parallel to the cut: they cannot cross
        }
        let d = local_to_world_dir2(t, delta);
        world_to_local_dir2(vt, Point2 { x: dot2(d, n) / cn, y: 0.0 })
    } else {
        let global_delta = moved_delta_to_global3(project, &moved_view, delta)?;
        global3_to_local_delta(project, &partner_view, global_delta)?
    };

    let slid = slide_segment_by_delta(partner_poly, other.segment_index, partner_delta);
    Ok(Some(TravelResult { entity_id: other.entity_id, geometry: slid.poly, unreachable: slid.unreachable, inserted: slid.inserted }))
}

/// A segment the command translated: the entity as it now is, and the move in its view's local space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentMove {
    pub entity_id: Id,
    pub segment_index: usize,
    pub delta: Point2,
}

/// One entity [`travel_faces`] moved.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceTravel {
    pub entity_id: Id,
    pub view_id: Id,
    pub geometry: Polyline2,
    /// How many of its segments moved.
    pub lines: usize,
    /// The part of each slide its neighbours could not absorb, in local space.
    pub unreachable: Vec<Point2>,
    /// Connector segments inserted, in the order the slides made them: walk them in this order to
    /// remap an index (see `SegmentSlideResult::inserted`).
    pub inserted: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FaceWalk {
    /// In the order the walk reached them.
    pub moved: Vec<FaceTravel>,
    /// Segments two faces asked to move differently; they stay put, and nothing is reached through them.
    pub held: Vec<(Id, usize)>,
}

/// `index` after `inserted` connectors, walked in order.
pub fn index_past_connectors(index: usize, inserted: &[usize]) -> usize {
    inserted.iter().fold(index, |i, &k| if i >= k { i + 1 } else { i })
}

fn dot3(a: Point3, b: Point3) -> f64 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

/// Unit cross product; `None` when the two are parallel.
fn unit_cross(a: Point3, b: Point3) -> Option<Point3> {
    let n = Point3 { x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x };
    let len = dot3(n, n).sqrt();
    (len >= 1e-9).then(|| Point3 { x: n.x / len, y: n.y / len, z: n.z / len })
}

type Segment = (Id, usize);

/// A face's displacement: `offset` along the unit normal.
#[derive(Clone, Copy)]
struct Face {
    normal: Point3,
    offset: f64,
}

struct Walker<'p, P: ProjectRead> {
    project: &'p P,
    entities: BTreeMap<Id, (EntityRef<'p>, ViewRef<'p>)>,
    links: Vec<&'p LinkRecord>,
    by_segment: BTreeMap<Segment, Vec<usize>>,
}

impl<P: ProjectRead> Walker<'_, P> {
    /// Link `i`'s end on `from`, and its other end.
    fn ends(&self, i: usize, from: Segment) -> Option<(&LinkAnchor, &LinkAnchor)> {
        let link = self.links.get(i)?;
        let on = |a: &LinkAnchor| (a.entity_id, a.segment_index) == from;
        if on(&link.a) {
            Some((&link.a, &link.b))
        } else if on(&link.b) {
            Some((&link.b, &link.a))
        } else {
            None
        }
    }

    /// The segment's direction at the anchor, in project-global 3D.
    fn direction(&self, a: &LinkAnchor) -> Option<Point3> {
        let (e, view) = self.entities.get(&a.entity_id)?;
        let seg = resolved_segments(e.polyline.as_deref()?).into_iter().nth(a.segment_index)?;
        moved_delta_to_global3(self.project, view, tangent_at_param(&seg, a.segment_param)).ok()
    }

    /// The face through both ends of a link whose `mine` end's segment moved by local `delta`.
    fn face(&self, mine: &LinkAnchor, other: &LinkAnchor, delta: Point2) -> Option<Face> {
        let normal = unit_cross(self.direction(mine)?, self.direction(other)?)?;
        let (_, view) = self.entities.get(&mine.entity_id)?;
        let d = moved_delta_to_global3(self.project, view, delta).ok()?;
        Some(Face { normal, offset: dot3(normal, d) })
    }

    /// The local shift of `other`'s segment when `face` moves, reached over a link from `mine`:
    /// along the cut line of the vertical view at either end. `None`: the link is not crossed.
    fn shift(&self, mine: &LinkAnchor, other: &LinkAnchor, face: Face) -> Option<Point2> {
        let (_, from) = self.entities.get(&mine.entity_id)?;
        let (_, to) = self.entities.get(&other.entity_id)?;
        let (_, c) = vertical_frame(self.project, if to.kind == ViewKind::Vertical { to } else { from }).ok()?;
        let c3 = Point3 { x: c.x, y: c.y, z: 0.0 };
        let nc = dot3(face.normal, c3);
        if nc.abs() < 1e-9 {
            return None;
        }
        let s = face.offset / nc;
        global3_to_local_delta(self.project, to, Point3 { x: c.x * s, y: c.y * s, z: 0.0 }).ok()
    }

    /// Two shifts put `at`'s segment in the same place. Views on one plan line give shifts along
    /// their own cut lines, so on a straight plan line only the offset across it counts.
    fn same_shift(&self, at: Segment, a: Point2, b: Point2) -> bool {
        let d = Point2 { x: a.x - b.x, y: a.y - b.y };
        let apart = self
            .entities
            .get(&at.0)
            .filter(|(_, v)| v.kind == ViewKind::Plan)
            .and_then(|(e, _)| resolved_segments(e.polyline.as_deref()?).into_iter().nth(at.1))
            .filter(|seg| seg.bulge.abs() <= 1e-12)
            .and_then(|seg| {
                let (x, y) = (seg.to.x - seg.from.x, seg.to.y - seg.from.y);
                let len = x.hypot(y);
                (len > TOLERANCE.coincidence_mm).then(|| (x * d.y - y * d.x).abs() / len)
            })
            .unwrap_or_else(|| d.x.hypot(d.y));
        apart <= TOLERANCE.coincidence_mm
    }

    /// One breadth-first pass that never enters `held`: each reached segment's shift in reach
    /// order, or the first segment reached with two different shifts. Only the first: what lies past
    /// it was reached through it, and may not be in dispute once it is held.
    fn pass(
        &self,
        moves: &[SegmentMove],
        carried: &impl Fn(Id) -> bool,
        enterable: &impl Fn(Id) -> bool,
        held: &BTreeSet<Segment>,
    ) -> Result<Vec<(Segment, Point2)>, Segment> {
        let mut order: Vec<Segment> = Vec::new();
        let mut shifts: BTreeMap<Segment, Point2> = BTreeMap::new();
        // (segment stood on, link to cross, its face)
        let mut queue: VecDeque<(Segment, usize, Face)> = VecDeque::new();
        for m in moves {
            let from = (m.entity_id, m.segment_index);
            for &i in self.by_segment.get(&from).into_iter().flatten() {
                if self.links.get(i).is_some_and(|l| carried(l.id))
                    && let Some((mine, other)) = self.ends(i, from)
                    && let Some(face) = self.face(mine, other, m.delta)
                {
                    queue.push_back((from, i, face));
                }
            }
        }
        while let Some((from, i, face)) = queue.pop_front() {
            let Some((mine, other)) = self.ends(i, from) else { continue };
            let to = (other.entity_id, other.segment_index);
            if held.contains(&to) || !enterable(to.0) {
                continue;
            }
            let Some(shift) = self.shift(mine, other, face) else { continue };
            if let Some(&known) = shifts.get(&to) {
                if !self.same_shift(to, known, shift) {
                    return Err(to);
                }
                continue;
            }
            shifts.insert(to, shift);
            order.push(to);
            queue.extend(self.by_segment.get(&to).into_iter().flatten().filter(|&&next| next != i).map(|&next| (to, next, face)));
        }
        Ok(order.into_iter().filter_map(|k| shifts.get(&k).map(|s| (k, *s))).collect())
    }
}

/// LAMB T752: moves every line drawn on the faces the command moved. `moves` are the segments it
/// translated, already in place in `project`; a link on one of them is crossed only when `carried`,
/// every link further on always. The face through a carried link's two lines has one normal N and one
/// offset N·D; a line reached over a link with vertical view V shifts along V's cut direction c by
/// (N·D)/(N·c), and a face the cut runs along (N·c = 0) is not followed there. Never entered: an
/// entity the command `changed`, an unaccepted AI line, a line on a locked layer, an unplaced view.
pub fn travel_faces(project: &impl ProjectRead, moves: &[SegmentMove], carried: impl Fn(Id) -> bool, changed: impl Fn(Id) -> bool) -> FaceWalk {
    let mut walk = FaceWalk::default();
    if moves.is_empty() {
        return walk;
    }
    let mut walker = Walker {
        project,
        entities: project.views().flat_map(|v| project.entities(v.id).map(move |e| (e.id, (e, v)))).collect(),
        links: project.links().collect(),
        by_segment: BTreeMap::new(),
    };
    for (i, l) in walker.links.iter().enumerate() {
        for a in [&l.a, &l.b] {
            walker.by_segment.entry((a.entity_id, a.segment_index)).or_default().push(i);
        }
    }
    let locked: BTreeSet<&str> = project.layers().iter().filter(|l| l.locked).map(|l| l.id.as_str()).collect();
    let enterable = |id: Id| {
        !changed(id)
            && walker
                .entities
                .get(&id)
                .is_some_and(|(e, _)| e.polyline.is_some() && !locked.contains(e.layer_id) && e.ai_origin.is_none_or(|o| o.accepted))
    };
    // A held segment carries nothing on, so the walk is taken again without it.
    let mut held = BTreeSet::new();
    let reached = loop {
        match walker.pass(moves, &carried, &enterable, &held) {
            Ok(reached) => break reached,
            Err(conflict) => held.insert(conflict),
        };
    };
    walk.held = held.into_iter().collect();

    for ((id, segment), shift) in reached {
        if shift.x.hypot(shift.y) <= 1e-9 {
            continue;
        }
        let Some((e, view)) = walker.entities.get(&id) else { continue };
        let at = match walk.moved.iter().position(|t| t.entity_id == id) {
            Some(at) => at,
            None => {
                let Some(poly) = e.polyline.as_deref() else { continue };
                let geometry = poly.clone();
                walk.moved.push(FaceTravel { entity_id: id, view_id: view.id, geometry, lines: 0, unreachable: Vec::new(), inserted: Vec::new() });
                walk.moved.len() - 1
            }
        };
        let Some(t) = walk.moved.get_mut(at) else { continue };
        let slid = slide_segment_by_delta(&t.geometry, index_past_connectors(segment, &t.inserted), shift);
        t.unreachable.extend(slid.unreachable);
        if slid.poly != t.geometry {
            t.lines += 1;
            t.geometry = slid.poly;
            t.inserted.extend(slid.inserted);
        }
    }
    walk
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::Project;
    use serde_json::json;

    /// A plan wall `wall` (one segment) linked to segment 1 of a section face crossing at u = 5000;
    /// the section's cut line runs global +X along y = 0, its transform identity (local x = u).
    fn project(wall: [[f64; 2]; 2]) -> Project {
        let poly = |start: [f64; 2], to: &[[f64; 2]]| {
            json!({"kind": "polyline", "geometry": {"closed": false, "start": {"x": start[0], "y": start[1]},
                "segments": to.iter().map(|p| json!({"bulge": 0, "to": {"x": p[0], "y": p[1]}})).collect::<Vec<_>>()}})
        };
        let ident = json!({"originX": 0, "originY": 0, "rotation": 0});
        serde_json::from_value(json!({
            "commandLog": [], "levels": [], "name": "T541", "patterns": {}, "schemaVersion": 3,
            "defaults": {"defaultCutHeightMm": 1000, "defaultFloorToFloorMm": 3000, "defaultSurfaceDepthMm": 2700,
                "defaultSurfaceHeightMm": 2700, "dimTextHeightPaperMm": 3, "plotScale": 50, "units": "mm"},
            "layers": [{"color": "#d0d0d0", "defaultRole": "cut", "id": "layer-0", "lineweight": 0.25, "locked": false, "name": "0", "visible": true}],
            "links": [{"a": {"entityId": 11, "segmentIndex": 0, "segmentParam": 0.5}, "b": {"entityId": 21, "segmentIndex": 1, "segmentParam": 0.5},
                "createdAt": "2026-01-01T00:00:00.000Z", "createdBy": {"kind": "user", "userId": "t"}, "id": 31, "origin": "automatic"}],
            "views": [
                {"id": 1, "kind": "plan", "name": "plan", "entities": [{"id": 11, "layerId": "layer-0", "role": "cut", "viewId": 1,
                    "geometry": poly(wall[0], &[wall[1]])}],
                 "placement": {"kind": "plan", "cutElevation": 1200, "levelId": 41, "transform": ident}},
                {"id": 2, "kind": "vertical", "intent": "section", "name": "sec", "entities": [{"id": 21, "layerId": "layer-0", "role": "cut", "viewId": 2,
                    "geometry": poly([4000.0, 0.0], &[[5000.0, 0.0], [5000.0, 3000.0], [6000.0, 3000.0]])}],
                 "placement": {"kind": "vertical", "hostViewId": 1, "transform": ident,
                    "cutLine": {"closed": false, "start": {"x": 0, "y": 0}, "segments": [{"bulge": 0, "to": {"x": 10000, "y": 0}}]}}}
            ]
        }))
        .unwrap()
    }

    /// The x of the partner's crossing segment (segment 1) after moving the wall by `delta`.
    fn moved_x(p: &Project, delta: Point2) -> Option<f64> {
        let link = &p.links[0];
        let r = travel_segment_move(p, link, &link.a, delta).unwrap()?;
        assert_eq!(r.entity_id, Id(21));
        assert!(r.unreachable.is_none(), "{r:?}");
        let seg = &resolved_segments(&r.geometry)[1];
        assert!((seg.from.x - seg.to.x).abs() < 1e-9);
        Some(seg.from.x)
    }

    #[test]
    fn an_oblique_wall_shifts_its_partner_by_the_true_crossing_distance() {
        // 45° wall through (5000, 0).
        let p = project([[0.0, -5000.0], [10000.0, 5000.0]]);
        let k = 100.0 / 2f64.sqrt();
        // 100 mm along its normal (-1, 1)/√2: the crossing moves −100·√2 along u.
        let x = moved_x(&p, Point2 { x: -k, y: k }).unwrap();
        assert!((x - (5000.0 - 141.421)).abs() < 0.1, "{x}");
        // 100 mm along its own direction: the crossing does not move.
        if let Some(x) = moved_x(&p, Point2 { x: k, y: k }) {
            assert!((x - 5000.0).abs() < 1e-6, "{x}");
        }
    }

    #[test]
    fn a_square_wall_shifts_its_partner_by_the_move() {
        let p = project([[5000.0, -5000.0], [5000.0, 5000.0]]);
        let x = moved_x(&p, Point2 { x: 100.0, y: 0.0 }).unwrap();
        assert!((x - 5100.0).abs() < 1e-6, "{x}");
        // Along itself: nothing moves.
        assert!((moved_x(&p, Point2 { x: 0.0, y: 100.0 }).unwrap() - 5000.0).abs() < 1e-6);
    }

    #[test]
    fn a_wall_parallel_to_the_cut_does_not_travel() {
        let p = project([[0.0, 0.0], [10000.0, 0.0]]);
        assert_eq!(moved_x(&p, Point2 { x: 0.0, y: 100.0 }), None);
    }

    // ------------------------------------------------------------------ LAMB T752: whole faces --

    /// A [`SegmentMove`] of segment `segment` of `id`.
    fn mv(id: u64, segment: usize, x: f64, y: f64) -> SegmentMove {
        SegmentMove { entity_id: Id(id), segment_index: segment, delta: Point2 { x, y } }
    }

    /// [`project`] with its face replaced by the single section line `face` and the cut at 1000.
    fn sloped(face: [[f64; 2]; 2]) -> Project {
        let mut p = serde_json::to_value(project([[5000.0, -5000.0], [5000.0, 5000.0]])).unwrap();
        p["views"][0]["placement"]["cutElevation"] = json!(1000);
        p["views"][1]["entities"][0]["geometry"]["geometry"] = json!({"closed": false, "start": {"x": face[0][0], "y": face[0][1]},
            "segments": [{"bulge": 0, "to": {"x": face[1][0], "y": face[1][1]}}]});
        p["links"][0]["b"]["segmentIndex"] = json!(0);
        serde_json::from_value(p).unwrap()
    }

    /// The plan wall's x after the section line moved by (x, y).
    fn wall_x(p: &Project, x: f64, y: f64) -> f64 {
        let w = travel_faces(p, &[mv(21, 0, x, y)], |_| true, |id| id == Id(21));
        assert!(w.held.is_empty(), "{w:?}");
        w.moved.first().map_or(5000.0, |t| {
            assert!((t.geometry.start.x - t.geometry.segments[0].to.x).abs() < 1e-9);
            t.geometry.start.x
        })
    }

    #[test]
    fn a_sloped_section_line_carries_its_wall_by_the_faces_shift() {
        let p = sloped([[4000.0, 0.0], [6000.0, 2000.0]]);
        assert!((wall_x(&p, 0.0, 100.0) - 4900.0).abs() < 1e-6);
        assert!((wall_x(&p, 100.0, 0.0) - 5100.0).abs() < 1e-6);
        let plumb = sloped([[5000.0, 0.0], [5000.0, 2000.0]]);
        assert!((wall_x(&plumb, 0.0, 100.0) - 5000.0).abs() < 1e-9);
        assert!((wall_x(&plumb, 100.0, 0.0) - 5100.0).abs() < 1e-9);
    }

    #[test]
    fn the_direct_partner_moves_as_travel_segment_move_moves_it() {
        for wall in [[[0.0, -5000.0], [10000.0, 5000.0]], [[5000.0, -5000.0], [5000.0, 5000.0]]] {
            let p = project(wall);
            for (x, y) in [(100.0, 0.0), (0.0, 100.0), (-70.0, 30.0)] {
                let link = &p.links[0];
                let one = travel_segment_move(&p, link, &link.a, Point2 { x, y }).unwrap().unwrap().geometry;
                let w = travel_faces(&p, &[mv(11, 0, x, y)], |_| true, |id| id == Id(11));
                let got = w.moved.first().map_or_else(
                    || p.views[1].entities()[0].clone(),
                    |t| {
                        let mut e = p.views[1].entities()[0].clone();
                        e.geometry = crate::model::EntityGeometry::Polyline { geometry: t.geometry.clone() };
                        e
                    },
                );
                let crate::model::EntityGeometry::Polyline { geometry: got } = got.geometry else { panic!() };
                for (a, b) in resolved_segments(&one).iter().zip(resolved_segments(&got)) {
                    assert!((a.from.x - b.from.x).hypot(a.from.y - b.from.y) < 1e-6, "{one:?} {got:?}");
                }
            }
        }
    }

    #[test]
    fn a_link_not_carried_and_a_locked_partner_stay() {
        let mut p = project([[5000.0, -5000.0], [5000.0, 5000.0]]);
        let go = |p: &Project, carry: bool| travel_faces(p, &[mv(11, 0, 100.0, 0.0)], |_| carry, |id| id == Id(11));
        assert_eq!(go(&p, true).moved.len(), 1);
        assert_eq!(go(&p, false), FaceWalk::default());
        p.layers[0].locked = true;
        assert_eq!(go(&p, true), FaceWalk::default());
    }
}
