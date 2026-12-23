//! T108 cross-view link travel (TS `travel.ts`): given a link and a delta applied to one anchor's
//! segment (in that anchor's view's local space), the PARTNER entity's new polyline: its crossing
//! segment translated by the correctly projected delta, its neighbours stretched to reconnect.
//! Plan → vertical shifts the partner by the exact crossing distance along the cut, (d·n)/(c·n)
//! (LAMB T541); vertical → plan translates the plan partner by du along the cut, which moves its
//! crossing by exactly du whatever its angle; vertical → vertical shifts the partner in z only, by
//! how far the moved line's height at the two cuts' crossing changed (LAMB T772).
//!
//! [`travel_faces`] (LAMB T752) is the translation case for whole faces: a linked pair of lines is one
//! face in 3D, and every line drawn on it, in every view its links reach, takes the face's one
//! displacement. [`travel_turned_faces`] (LAMB T755) adds faces the command turned: every line on one
//! goes to where the new face crosses its view.
//! Pure. Source: LAMB's `docs/06-ui-ux/selection-and-link-editing.md` §4b.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::markers::{cut_crossing, marked_u, plan_cut_elevation, upright_hits};
use super::projection::{
    VerticalBasis, plan_global_to_local_xy, plan_local_to_global_xy, project_to_u, vertical_basis, vertical_local_to_global3, vertical_local_to_uz,
};
use super::read::{EntityRef, ProjectRead, ViewKind, ViewRef};
use crate::geometry::point::{add2, cross2, dot2, normalize2, scale2, sub2};
use crate::geometry::polyline::{
    ResolvedSegment, is_arc, point_at_param, resolved_segments, set_segment_lines, slide_segment_by_delta, tangent_at_param,
};
use crate::geometry::tolerance::TOLERANCE;
use crate::geometry::transform2d::{local_to_world_dir2, world_to_local_dir2};
use crate::geometry::{Point2, Point3, Polyline2, Transform2D};
use crate::model::{Id, LineRole, LinkAnchor, LinkRecord};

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
    placed_basis(project, view).map(|(t, basis)| (t, basis.c_hat))
}

/// A vertical view's transform and basis.
fn placed_basis<'a, P: ProjectRead>(project: &P, view: &ViewRef<'a>) -> Result<(&'a Transform2D, VerticalBasis), String> {
    if view.kind != ViewKind::Vertical {
        return Err(format!("View {} is neither plan nor vertical", view.id.0));
    }
    let t = view.transform().ok_or_else(|| format!("Vertical view {} is floating; has no global position", view.id.0))?;
    let host_id = view.host_view_id().ok_or_else(|| format!("Vertical view {} has no vertical placement", view.id.0))?;
    let host = project.view(host_id).ok_or_else(|| format!("Vertical view {}'s host {} not found", view.id.0, host_id.0))?;
    Ok((t, vertical_basis(view, &host)?))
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
    } else if moved_view.kind == ViewKind::Vertical && partner_view.kind == ViewKind::Vertical {
        let Some(moved_poly) = moved.polyline.as_deref() else { return Ok(None) };
        let Some(seg) = resolved_segments(moved_poly).into_iter().nth(mine.segment_index) else { return Ok(None) };
        let (t, _) = vertical_frame(project, &moved_view)?;
        let (vt, _) = vertical_frame(project, &partner_view)?;
        // The two views share only the upright where their cuts cross: the same rule, along z.
        let dir = local_to_world_dir2(t, tangent_at_param(&seg, mine.segment_param));
        let n = Point2 { x: -dir.y, y: dir.x };
        if n.y.abs() < 1e-9 {
            return Ok(None); // upright: it runs along the crossing
        }
        world_to_local_dir2(vt, Point2 { x: 0.0, y: dot2(local_to_world_dir2(t, delta), n) / n.y })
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
    /// Segments two faces asked to move differently, or whose neighbours could not meet their turned
    /// line; they stay put, and nothing is reached through them.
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

/// What became of a face; `normal` is a unit vector.
#[derive(Clone, Copy)]
enum Face {
    /// Displaced by `offset` along `normal`, the line stood on rising by `rise` in z.
    Slid { normal: Point3, offset: f64, rise: f64 },
    /// Now the plane through `at`.
    Turned { normal: Point3, at: Point3 },
}

/// Where a reached segment goes, in its view's local space.
#[derive(Clone, Copy)]
enum Target {
    Shift(Point2),
    /// Onto the infinite line through a point, with a unit direction.
    Line(Point2, Point2),
}

/// A turned plan line whose direction differs by less than this (sine) is only shifted.
const SAME_HEADING: f64 = 1e-7;

/// How often a turned walk is retaken with the lengths the last one gave its plan lines.
const MAX_SETTLES: usize = 8;

/// `seg` where `target` puts it, its ends taken straight across.
fn placed(seg: &ResolvedSegment, target: Target) -> ResolvedSegment {
    let put = |p: Point2| match target {
        Target::Shift(d) => add2(p, d),
        Target::Line(at, dir) => add2(at, scale2(dir, dot2(sub2(p, at), dir))),
    };
    ResolvedSegment { from: put(seg.from), to: put(seg.to), ..*seg }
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

    fn segment(&self, at: Segment) -> Option<ResolvedSegment> {
        resolved_segments(self.entities.get(&at.0)?.0.polyline.as_deref()?).into_iter().nth(at.1)
    }

    /// The segment's direction at the anchor, in project-global 3D.
    fn direction(&self, a: &LinkAnchor) -> Option<Point3> {
        let (_, view) = self.entities.get(&a.entity_id)?;
        let seg = self.segment((a.entity_id, a.segment_index))?;
        moved_delta_to_global3(self.project, view, tangent_at_param(&seg, a.segment_param)).ok()
    }

    /// Where a link between a `seen` plan line and an upright under that plan's cut plane was made, on
    /// the upright as `seg` has it (its view's local space): at its top, not at the cut plane (LAMB T796).
    /// `None` for every other link.
    fn seat_below(&self, plan: &LinkAnchor, upright: &LinkAnchor, seg: &ResolvedSegment) -> Option<Point2> {
        let (line, plan_view) = self.entities.get(&plan.entity_id)?;
        let (_, view) = self.entities.get(&upright.entity_id)?;
        if plan_view.kind != ViewKind::Plan || view.kind != ViewKind::Vertical || is_arc(seg.bulge) || self.project.role_of(line) != LineRole::Seen {
            return None;
        }
        let top = vertical_local_to_uz(view, seg.from).z.max(vertical_local_to_uz(view, seg.to).z);
        (top < plan_cut_elevation(plan_view)?).then(|| point_at_param(seg, upright.segment_param))
    }

    /// `face` as `other`'s segment meets it. A plan line linked to an upright's top goes where that top
    /// goes: the upright's rise lifts the line and does not slide it along a leaning face.
    fn met(&self, mine: &LinkAnchor, other: &LinkAnchor, face: Face, now: &ResolvedSegment) -> Face {
        match face {
            Face::Slid { normal, offset, rise } if self.seat_below(other, mine, now).is_some() => {
                Face::Slid { normal, offset: offset - rise * normal.z, rise: 0.0 }
            }
            _ => face,
        }
    }

    /// `face` as the links of `to`'s segment, which `target` moves, meet it.
    fn onward(&self, to: Segment, target: Target, face: Face) -> Face {
        let (Face::Slid { normal, offset, .. }, Target::Shift(shift)) = (face, target) else { return face };
        let global = self.entities.get(&to.0).and_then(|(_, view)| moved_delta_to_global3(self.project, view, shift).ok());
        Face::Slid { normal, offset, rise: global.map_or(0.0, |d| d.z) }
    }

    /// The face through both ends of a link whose `mine` end's segment moved by local `delta`.
    fn slid_face(&self, mine: &LinkAnchor, other: &LinkAnchor, delta: Point2) -> Option<Face> {
        let normal = unit_cross(self.direction(mine)?, self.direction(other)?)?;
        let (_, view) = self.entities.get(&mine.entity_id)?;
        let d = moved_delta_to_global3(self.project, view, delta).ok()?;
        Some(Face::Slid { normal, offset: dot3(normal, d), rise: d.z })
    }

    /// The face through `mine`'s turned segment holding the direction of `other`'s.
    fn turned_face(&self, mine: &LinkAnchor, other: &LinkAnchor) -> Option<Face> {
        let normal = unit_cross(self.direction(mine)?, self.direction(other)?)?;
        let (_, view) = self.entities.get(&mine.entity_id)?;
        let from = self.segment((mine.entity_id, mine.segment_index))?.from;
        let at = match view.kind {
            ViewKind::Plan => {
                let xy = plan_local_to_global_xy(view, from).ok()?;
                let upright = self.segment((other.entity_id, other.segment_index))?;
                let z = match self.seat_below(mine, other, &upright) {
                    Some(seat) => vertical_local_to_uz(&self.entities.get(&other.entity_id)?.1, seat).z,
                    None => plan_cut_elevation(view)?,
                };
                Point3 { x: xy.x, y: xy.y, z }
            }
            _ => vertical_local_to_global3(view, &self.project.view(view.host_view_id()?)?, from).ok()?,
        };
        Some(Face::Turned { normal, at })
    }

    /// Where `other`'s segment goes, reached from `mine`'s over a link. `now` is `mine`'s segment as
    /// this edit leaves it. `None`: the link is not crossed.
    fn target(&self, mine: &LinkAnchor, other: &LinkAnchor, face: Face, now: &ResolvedSegment) -> Option<Target> {
        match face {
            Face::Slid { normal, offset, .. } => self.shift(mine, other, normal, offset).map(Target::Shift),
            Face::Turned { normal, at } => self.turned_target(mine, other, normal, at, now),
        }
    }

    /// The local shift of `other`'s segment when a face moves by `offset` along `normal`: along the
    /// cut line of the vertical view at either end, or in z between two vertical views, which share
    /// only the upright where their cuts cross.
    fn shift(&self, mine: &LinkAnchor, other: &LinkAnchor, normal: Point3, offset: f64) -> Option<Point2> {
        let (_, from) = self.entities.get(&mine.entity_id)?;
        let (_, to) = self.entities.get(&other.entity_id)?;
        if from.kind == ViewKind::Vertical && to.kind == ViewKind::Vertical {
            let up = Point3 { x: 0.0, y: 0.0, z: offset / normal.z };
            return (normal.z.abs() >= 1e-9).then(|| global3_to_local_delta(self.project, to, up).ok()).flatten();
        }
        let (_, c) = vertical_frame(self.project, if to.kind == ViewKind::Vertical { to } else { from }).ok()?;
        let nc = dot3(normal, Point3 { x: c.x, y: c.y, z: 0.0 });
        if nc.abs() < 1e-9 {
            return None;
        }
        let s = offset / nc;
        global3_to_local_delta(self.project, to, Point3 { x: c.x * s, y: c.y * s, z: 0.0 }).ok()
    }

    /// Where the face through `at` puts `other`'s segment. A vertical view's line keeps its heading
    /// and shifts along u to the wall's new crossing, and is not reached when the wall makes no
    /// marker there any more; reached from another vertical view, it shifts in z to that view's line at
    /// the crossing of the two cuts; a straight plan line goes onto the face's cut by its plane, and an arc
    /// shifts along the section's cut line.
    fn turned_target(&self, mine: &LinkAnchor, other: &LinkAnchor, normal: Point3, at: Point3, now: &ResolvedSegment) -> Option<Target> {
        let (_, from) = self.entities.get(&mine.entity_id)?;
        let (_, to) = self.entities.get(&other.entity_id)?;
        let seg = self.segment((other.entity_id, other.segment_index))?;
        let seated = point_at_param(&seg, other.segment_param);

        if to.kind == ViewKind::Vertical {
            let (t, basis) = placed_basis(self.project, to).ok()?;
            if from.kind == ViewKind::Vertical {
                let (_, theirs) = placed_basis(self.project, from).ok()?;
                let at = cut_crossing(&basis, &theirs)?;
                // The line's own z at the crossing; a curve is taken where the link sits on it.
                let (a, b, own) = (vertical_local_to_uz(to, seg.from), vertical_local_to_uz(to, seg.to), vertical_local_to_uz(to, seated));
                let was = if is_arc(seg.bulge) || (b.u - a.u).abs() <= TOLERANCE.coincidence_mm {
                    own.z
                } else {
                    a.z + (b.z - a.z) * (at.t_a - a.u) / (b.u - a.u)
                };
                let near = |z: f64| (z - was).abs();
                let z = upright_hits(from, at.t_b, now).into_iter().map(|(_, z, _)| z).min_by(|p, q| near(*p).total_cmp(&near(*q)))?;
                return Some(Target::Shift(world_to_local_dir2(t, Point2 { x: 0.0, y: z - was })));
            }
            let z = plan_cut_elevation(from)?;
            let global = |p: Point2| plan_local_to_global_xy(from, p).ok();
            let wall = ResolvedSegment { from: global(now.from)?, to: global(now.to)?, ..*now };
            let u = marked_u(to, &basis, &wall)?;
            // The line's own u at the plan's height; a curve, and an upright under the plan's cut plane,
            // is taken where the link sits on it.
            let (a, b) = (vertical_local_to_uz(to, seg.from), vertical_local_to_uz(to, seg.to));
            let was = if is_arc(seg.bulge) || (b.z - a.z).abs() <= TOLERANCE.coincidence_mm || self.seat_below(mine, other, &seg).is_some() {
                vertical_local_to_uz(to, seated).u
            } else {
                a.u + (b.u - a.u) * (z - a.z) / (b.z - a.z)
            };
            return Some(Target::Shift(world_to_local_dir2(t, Point2 { x: u - was, y: 0.0 })));
        }

        let z = match self.seat_below(other, mine, now) {
            Some(seat) => vertical_local_to_uz(from, seat).z,
            None => plan_cut_elevation(to)?,
        };
        // On the plan line's plane the face is the line n·p = k.
        let k = dot3(normal, at) - normal.z * z;
        let n = Point2 { x: normal.x, y: normal.y };
        if is_arc(seg.bulge) {
            let (_, basis) = placed_basis(self.project, from).ok()?;
            let nc = dot2(n, basis.c_hat);
            if nc.abs() < 1e-9 {
                return None;
            }
            let s = (k - dot2(n, basis.origin_xy)) / nc - project_to_u(&basis, plan_local_to_global_xy(to, seated).ok()?);
            let d = Point3 { x: basis.c_hat.x * s, y: basis.c_hat.y * s, z: 0.0 };
            return global3_to_local_delta(self.project, to, d).ok().map(Target::Shift);
        }
        let len = n.x.hypot(n.y);
        if len < 1e-9 {
            return None;
        }
        let start = plan_local_to_global_xy(to, seg.from).ok()?;
        let on = plan_global_to_local_xy(to, add2(start, scale2(n, (k - dot2(n, start)) / (len * len)))).ok()?;
        let dir = normalize2(world_to_local_dir2(plan_transform(to).ok()?, Point2 { x: -n.y, y: n.x }));
        Some(if cross2(dir, normalize2(sub2(seg.to, seg.from))).abs() < SAME_HEADING {
            Target::Shift(sub2(on, seg.from))
        } else {
            Target::Line(on, dir)
        })
    }

    /// Two targets put `at`'s segment in the same place.
    fn same_target(&self, at: Segment, a: Target, b: Target) -> bool {
        if let (Target::Shift(a), Target::Shift(b)) = (a, b) {
            return self.same_shift(at, a, b);
        }
        let Some(seg) = self.segment(at) else { return false };
        let (a, b) = (placed(&seg, a), placed(&seg, b));
        let dir = normalize2(sub2(b.to, b.from));
        [a.from, a.to].iter().all(|p| cross2(dir, sub2(*p, b.from)).abs() <= TOLERANCE.coincidence_mm)
    }

    /// Two shifts put `at`'s segment in the same place. Views on one plan line give shifts along
    /// their own cut lines, and a plan and a crossing section shift a section line along u and in z,
    /// so on a straight line only the offset across it counts.
    fn same_shift(&self, at: Segment, a: Point2, b: Point2) -> bool {
        let d = Point2 { x: a.x - b.x, y: a.y - b.y };
        let apart = self
            .entities
            .get(&at.0)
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

    /// `at`'s segment in `laid`, the lines as an earlier pass left them.
    fn laid_segment(&self, at: Segment, laid: &[FaceTravel]) -> Option<ResolvedSegment> {
        let t = laid.iter().find(|t| t.entity_id == at.0)?;
        resolved_segments(&t.geometry).into_iter().nth(index_past_connectors(at.1, &t.inserted))
    }

    /// One breadth-first pass that never enters `held`: each reached segment's target in reach
    /// order, and the first segment reached with two different ones. Only the first: what lies past
    /// it was reached through it, and may not be in dispute once it is held.
    fn pass(
        &self,
        starts: &[(Segment, usize, Face)],
        enterable: &impl Fn(Id) -> bool,
        held: &BTreeSet<Segment>,
        laid: &[FaceTravel],
    ) -> (Vec<(Segment, Target)>, Option<Segment>) {
        let mut order: Vec<Segment> = Vec::new();
        let mut targets: BTreeMap<Segment, Target> = BTreeMap::new();
        let mut conflict = None;
        // (segment stood on, link to cross, its face)
        let mut queue: VecDeque<(Segment, usize, Face)> = starts.iter().copied().collect();
        while let Some((from, i, face)) = queue.pop_front() {
            let Some((mine, other)) = self.ends(i, from) else { continue };
            let to = (other.entity_id, other.segment_index);
            if held.contains(&to) || !enterable(to.0) {
                continue;
            }
            let Some(before) = self.segment(from) else { continue };
            // A corner's final place is known only once every line of the pass is laid.
            let now = self.laid_segment(from, laid).unwrap_or_else(|| targets.get(&from).map_or(before, |t| placed(&before, *t)));
            let face = self.met(mine, other, face, &now);
            let Some(target) = self.target(mine, other, face, &now) else { continue };
            if let Some(&known) = targets.get(&to) {
                if !self.same_target(to, known, target) {
                    conflict = conflict.or(Some(to));
                }
                continue;
            }
            targets.insert(to, target);
            order.push(to);
            // A turned plane says nothing about the rest of a curve it meets.
            if matches!(face, Face::Turned { .. }) && self.segment(to).is_none_or(|s| is_arc(s.bulge)) {
                continue;
            }
            let face = self.onward(to, target, face);
            queue.extend(self.by_segment.get(&to).into_iter().flatten().filter(|&&next| next != i).map(|&next| (to, next, face)));
        }
        (order.into_iter().filter_map(|k| targets.get(&k).map(|t| (k, *t))).collect(), conflict)
    }

    /// The geometry `reached` gives each entity, and the segments that could not take their line.
    fn lay(&self, reached: &[(Segment, Target)]) -> (Vec<FaceTravel>, Vec<Segment>) {
        let mut moved: Vec<FaceTravel> = Vec::new();
        let mut stuck = Vec::new();
        for &((id, segment), target) in reached {
            if let Target::Shift(shift) = target
                && shift.x.hypot(shift.y) <= 1e-9
            {
                continue;
            }
            let Some((e, view)) = self.entities.get(&id) else { continue };
            let at = match moved.iter().position(|t| t.entity_id == id) {
                Some(at) => at,
                None => {
                    let Some(poly) = e.polyline.as_deref() else { continue };
                    // Every turned line of the entity at once, so two at a corner meet; the shifted
                    // ones then slide along them.
                    let lines: Vec<(usize, Point2, Point2)> = reached
                        .iter()
                        .filter(|((other, _), _)| *other == id)
                        .filter_map(|&((_, i), t)| if let Target::Line(at, dir) = t { Some((i, at, dir)) } else { None })
                        .collect();
                    let turned = set_segment_lines(poly, &lines);
                    let count = lines.len() - turned.held.len();
                    stuck.extend(turned.held.into_iter().map(|i| (id, i)));
                    let geometry = turned.poly;
                    moved.push(FaceTravel { entity_id: id, view_id: view.id, geometry, lines: count, unreachable: Vec::new(), inserted: Vec::new() });
                    moved.len() - 1
                }
            };
            let (Some(t), Target::Shift(shift)) = (moved.get_mut(at), target) else { continue };
            let slid = slide_segment_by_delta(&t.geometry, index_past_connectors(segment, &t.inserted), shift);
            t.unreachable.extend(slid.unreachable);
            if slid.poly != t.geometry {
                t.lines += 1;
                t.geometry = slid.poly;
                t.inserted.extend(slid.inserted);
            }
        }
        (moved, stuck)
    }
}

/// [`travel_turned_faces`] with nothing turned.
pub fn travel_faces(project: &impl ProjectRead, moves: &[SegmentMove], carried: impl Fn(Id) -> bool, changed: impl Fn(Id) -> bool) -> FaceWalk {
    travel_turned_faces(project, moves, &[], carried, changed)
}

/// LAMB T752, T755: moves every line drawn on the faces the command moved. `moves` are the segments
/// it translated and `turned` the straight ones (entity, segment) it put on another line, both already
/// in place in `project`; a link on one of them is crossed only when `carried`, every link further on
/// always.
///
/// The face through a translated line and its partner has one normal N and one offset N·D; a line
/// reached over a link with vertical view V shifts along V's cut direction c by (N·D)/(N·c), and a
/// face the cut runs along (N·c = 0) is not followed there; between two vertical views it shifts in z
/// by (N·D)/N.z, both views holding only the upright where their cuts cross (LAMB T772). A turned line's face becomes the plane
/// through it that holds the partner's unchanged 3D direction. A line in a vertical view then shifts
/// to the new crossing with its heading kept, and stays, with nothing reached through it, where the
/// wall no longer makes a marker (from another vertical view, to that view's line at the crossing, in
/// z); a plan line goes onto the face's cut by that plan's plane. A `seen` plan line linked to an upright
/// under the cut plane is measured at that upright's top instead, both ways (LAMB T796).
///
/// Never entered: an entity the command `changed`, an unaccepted AI line, a line on a locked layer, an
/// unplaced view.
pub fn travel_turned_faces(
    project: &impl ProjectRead,
    moves: &[SegmentMove],
    turned: &[(Id, usize)],
    carried: impl Fn(Id) -> bool,
    changed: impl Fn(Id) -> bool,
) -> FaceWalk {
    if moves.is_empty() && turned.is_empty() {
        return FaceWalk::default();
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
    let mut starts: Vec<(Segment, usize, Face)> = Vec::new();
    let sources = moves.iter().map(|m| ((m.entity_id, m.segment_index), Some(m.delta))).chain(turned.iter().map(|&at| (at, None)));
    for (from, delta) in sources {
        for &i in walker.by_segment.get(&from).into_iter().flatten().filter(|&&i| walker.links.get(i).is_some_and(|l| carried(l.id))) {
            let face = walker.ends(i, from).and_then(|(mine, other)| match delta {
                Some(delta) => walker.slid_face(mine, other, delta),
                None => walker.turned_face(mine, other),
            });
            starts.extend(face.map(|face| (from, i, face)));
        }
    }

    // A held segment carries nothing on, so the walk is taken again without it. Where a turned wall
    // crosses a section depends on its corners, so with one turned the walk is also taken again until
    // the lines it lays agree with those it was given.
    let mut held = BTreeSet::new();
    let mut laid: Vec<FaceTravel> = Vec::new();
    let mut settles = 0;
    loop {
        let (reached, conflict) = walker.pass(&starts, &enterable, &held, &laid);
        let (moved, stuck) = walker.lay(&reached);
        if !turned.is_empty() && moved != laid && settles < MAX_SETTLES {
            laid = moved;
            settles += 1;
            continue;
        }
        if conflict.is_none() && stuck.is_empty() {
            return FaceWalk { moved, held: held.into_iter().collect() };
        }
        held.extend(stuck.into_iter().chain(conflict));
        settles = 0;
    }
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

    /// LAMB T772: a second section, along Y at x = 5000, crosses the first at u = 5000 there and u =
    /// 3000 in itself; its level line meets the first's slope at z = 1000.
    #[test]
    fn a_crossing_sections_line_shifts_in_z_by_the_slopes_change_at_the_crossing() {
        let mut p = serde_json::to_value(sloped([[4000.0, 0.0], [6000.0, 2000.0]])).unwrap();
        let mut other = p["views"][1].clone();
        other["id"] = json!(3);
        other["entities"][0]["id"] = json!(22);
        other["entities"][0]["viewId"] = json!(3);
        other["entities"][0]["geometry"]["geometry"] =
            json!({"closed": false, "start": {"x": 0, "y": 1000}, "segments": [{"bulge": 0, "to": {"x": 6000, "y": 1000}}]});
        other["placement"]["cutLine"] =
            json!({"closed": false, "start": {"x": 5000, "y": -3000}, "segments": [{"bulge": 0, "to": {"x": 5000, "y": 3000}}]});
        p["views"].as_array_mut().unwrap().push(other);
        p["links"][0]["a"] = json!({"entityId": 22, "segmentIndex": 0, "segmentParam": 0.5});
        let p: Project = serde_json::from_value(p).unwrap();
        let link = &p.links[0];
        for (from, to, delta, want) in [
            (21, 22, (0.0, 100.0), 1100.0),
            (21, 22, (100.0, 0.0), 900.0),
            (21, 22, (50.0, 50.0), 1000.0),
            (22, 21, (0.0, 100.0), 100.0),
            (22, 21, (100.0, 0.0), 0.0),
        ] {
            let mine = if link.a.entity_id == Id(from) { &link.a } else { &link.b };
            let one = travel_segment_move(&p, link, mine, Point2 { x: delta.0, y: delta.1 }).unwrap().unwrap().geometry;
            assert!((one.start.y - want).abs() < 1e-6, "{from} by {delta:?}: {one:?}");
            let w = travel_faces(&p, &[mv(from, 0, delta.0, delta.1)], |_| true, |id| id == Id(from));
            let was = p.entity(Id(to)).unwrap().polyline.unwrap().start.y;
            assert!((w.moved.first().map_or(was, |t| t.geometry.start.y) - want).abs() < 1e-6, "{w:?}");
        }
        // Turned to 1 in 2 about its lower end: 500 at the crossing.
        let mut turned = serde_json::to_value(&p).unwrap();
        turned["views"][1]["entities"][0]["geometry"]["geometry"]["segments"][0]["to"]["y"] = json!(1000);
        let turned: Project = serde_json::from_value(turned).unwrap();
        let w = travel_turned_faces(&turned, &[], &[(Id(21), 0)], |_| true, |id| id == Id(21));
        assert!((w.moved[0].geometry.start.y - 500.0).abs() < 1e-6 && w.held.is_empty(), "{w:?}");
    }

    /// An elevation sees the wall end-on: its line follows the turned wall's near end, and stays once
    /// the wall is turned too far to be seen end-on.
    #[test]
    fn a_turned_seen_wall_carries_its_elevation_line_by_its_near_end() {
        for (near_x, want) in [(5100.0, Some(5100.0)), (6000.0, None)] {
            let mut p = serde_json::to_value(project([[near_x, 1000.0], [5000.0, 5000.0]])).unwrap();
            p["views"][1]["intent"] = json!("elevation");
            p["links"][0]["a"]["segmentParam"] = json!(0);
            let p: Project = serde_json::from_value(p).unwrap();
            let w = travel_turned_faces(&p, &[], &[(Id(11), 0)], |_| true, |id| id == Id(11));
            let got = w.moved.first().map(|t| resolved_segments(&t.geometry)[1].from.x);
            assert!(w.held.is_empty());
            assert_eq!(got.map(|x| x.round()), want, "{w:?}");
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
