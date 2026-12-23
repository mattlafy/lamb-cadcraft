//! LAMB (fork, T775): the sharp corner a fillet or chamfer cut off, offered as an Intersection,
//! and the shape an object is drawn as where that isn't the one it stores.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::{Arc, OnceLock};

use cadcraft_doc::{Drawing, Entity, EntityKind, Prim, Space};
use cadcraft_geom::{Bounds2, Mat3, Segment, Vec2, line_line_infinite};

use super::{SnapSource, Sources, fix_circle, gather_in, mode, prim_source, xform_prim};
use crate::spatial::SpatialIndex;

/// An object as it is drawn: what it snaps to in place of what it stores.
pub struct SnapShape {
    pub kind: EntityKind,
    /// The corners the drawn shape cuts off.
    pub cuts: Vec<CutCorner>,
}

/// A corner that isn't drawn, and the fillet arc or chamfer line drawn in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutCorner {
    pub corner: Vec2,
    pub cut: Segment,
}

/// `Some` for an object drawn as another shape than it stores.
pub type SnapShapeFn = fn(&Drawing, &Entity) -> Option<SnapShape>;

static SNAP_SHAPE: OnceLock<SnapShapeFn> = OnceLock::new();

/// Register the process-global [`SnapShapeFn`]. Once per process; a second call is an error.
pub fn register_snap_shape(f: SnapShapeFn) -> Result<(), &'static str> {
    SNAP_SHAPE.set(f).map_err(|_| "a snap shape hook is already registered")
}

pub(super) fn shape_of(d: &Drawing, e: &Entity) -> Option<SnapShape> {
    SNAP_SHAPE.get().and_then(|f| f(d, e))
}

/// `cut` placed by `m`; `None` when its arc is no longer one.
pub(super) fn placed(cut: &CutCorner, m: &Mat3) -> Option<CutCorner> {
    match xform_prim(&Prim::Seg(cut.cut), m) {
        Prim::Seg(s) => Some(CutCorner { corner: m.apply(cut.corner), cut: s }),
        _ => None,
    }
}

/// How far an arc and its lines may be from tangent, in radians.
const TANGENT: f64 = 1e-6;
/// The smallest turn between two lines that still says where they meet.
const MIN_TURN: f64 = 1e-5;
/// Arcs whose lines are looked for in one query.
const MAX_ARCS: usize = 32;
/// How far from the cursor, in apertures, the arc of a corner under the cursor is looked for: the
/// first reach that takes in at most [`MAX_AROUND`] objects.
const REACHES: [f64; 3] = [32.0, 8.0, 2.0];
const MAX_AROUND: usize = 1000;

/// Adds the sharp corners near `cursor`: one within `aperture` to `cands`, one whose arc or cut
/// passes within it to [`Sources::corners`].
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    d: &Drawing,
    space: &Space,
    ix: &Option<Arc<SpatialIndex>>,
    cursor: Vec2,
    aperture: f64,
    frozen: &[String],
    near: &[Prim],
    cands: &mut Vec<(u32, Vec2)>,
    src: &mut Sources,
) {
    let on = |s: &Segment| fix_circle(s).closest(cursor).dist(cursor);
    let cuts = std::mem::take(&mut src.cuts);
    let mut found: Vec<(CutCorner, Option<SnapSource>)> = cuts;
    let mut left = MAX_ARCS;
    let wanted = |arc: &Segment| sharp_corner(arc).is_some_and(|c| c.dist(cursor) <= 2.0 * aperture);
    for (i, p) in near.iter().enumerate() {
        let Prim::Seg(arc @ Segment::Arc { .. }) = p else { continue };
        if left == 0 {
            break;
        }
        if on(arc) <= aperture || wanted(arc) {
            left -= 1;
            found.extend(between_lines(d, space, ix, arc, frozen).map(|corner| (CutCorner { corner, cut: *arc }, prim_source(src, i))));
        }
    }
    for (arc, from) in arcs_around(d, ix, space, cursor, aperture, frozen, &wanted) {
        if left == 0 {
            break;
        }
        // Not one of the arcs near the cursor again.
        if found.iter().any(|(f, _)| f.cut == arc) {
            continue;
        }
        left -= 1;
        found.extend(between_lines(d, space, ix, &arc, frozen).map(|corner| (CutCorner { corner, cut: arc }, from)));
    }
    for (c, from) in found {
        if !c.corner.is_finite() {
            continue;
        }
        if c.corner.dist(cursor) <= aperture {
            cands.push((mode::INT, c.corner));
            src.cands.push(from);
        }
        let dist = on(&c.cut);
        if dist <= aperture {
            src.corners.push((dist, c.corner, from));
        }
    }
}

/// The arcs of the drawing's own objects round the cursor that `wanted` takes.
fn arcs_around(
    d: &Drawing,
    ix: &Option<Arc<SpatialIndex>>,
    space: &Space,
    cursor: Vec2,
    aperture: f64,
    frozen: &[String],
    wanted: &impl Fn(&Segment) -> bool,
) -> Vec<(Segment, Option<SnapSource>)> {
    let mut out = Vec::new();
    let mut look = |e: &Entity, reach: f64| {
        let round = match &e.kind {
            EntityKind::Arc(_) => true,
            EntityKind::LwPolyline(p) => p.vertices.iter().any(|v| v.bulge != 0.0),
            _ => false,
        };
        if !round || !d.is_visible(e) || frozen.iter().any(|l| l.eq_ignore_ascii_case(&e.common.layer)) {
            return;
        }
        let shape = shape_of(d, e);
        for p in shape.as_ref().map_or(&e.kind, |s| &s.kind).prims() {
            if let Prim::Seg(arc @ Segment::Arc { .. }) = p
                && wanted(&arc)
                && fix_circle(&arc).closest(cursor).dist(cursor) <= reach
            {
                out.push((arc, Some(SnapSource { handle: e.handle, leaf: None })));
            }
        }
    };
    for reach in REACHES.map(|k| k * aperture) {
        let Some(ix) = ix else {
            for e in d.space(space).into_iter().flat_map(|s| s.iter()) {
                look(e, reach);
            }
            break;
        };
        match ix.query_at_most(&Bounds2::new(cursor, cursor).expand(reach), false, MAX_AROUND) {
            Some(Some(found)) => {
                for e in found.into_iter().filter_map(|i| ix.entity(i)) {
                    look(e, reach);
                }
                break;
            }
            Some(None) => {}
            None => break,
        }
    }
    out
}

/// Where the tangents at the ends of an arc meet on its outer side; `None` for half a turn or more.
fn sharp_corner(arc: &Segment) -> Option<Vec2> {
    let Segment::Arc { arc, .. } = arc else { return None };
    let sweep = (arc.end - arc.start).rem_euclid(TAU);
    let corner = Vec2::polar(arc.center, arc.radius / (sweep / 2.0).cos(), arc.start + sweep / 2.0);
    ((MIN_TURN..=PI - MIN_TURN).contains(&sweep) && corner.is_finite()).then_some(corner)
}

/// Where the two straight lines an arc runs into would meet, when it is tangent to one at each end.
fn between_lines(d: &Drawing, space: &Space, ix: &Option<Arc<SpatialIndex>>, arc: &Segment, frozen: &[String]) -> Option<Vec2> {
    sharp_corner(arc)?;
    let Segment::Arc { arc, .. } = arc else { return None };
    let line = |a: f64| {
        let end = Vec2::polar(arc.center, arc.radius, a);
        let tol = ((end.x.abs() + end.y.abs() + arc.radius) * 1e-9).max(1e-9);
        let (_, prims, _) = gather_in(d, space, ix, end, tol, 0, frozen, None)?;
        let tangent = Vec2::from_angle(a + FRAC_PI_2);
        prims.iter().find_map(|p| {
            let (a, dir, touches) = match p {
                Prim::Seg(Segment::Line(l)) => (l.a, l.b - l.a, l.closest(end).dist(end) <= tol),
                Prim::Infinite { base, dir, .. } => (*base, *dir, (end - *base).cross(dir.normalized()).abs() <= tol),
                _ => return None,
            };
            let u = dir.normalized();
            (touches && u != Vec2::ZERO && u.cross(tangent).abs() <= TANGENT).then_some((a, a + dir))
        })
    };
    let ((a, b), (p, q)) = (line(arc.start)?, line(arc.end)?);
    line_line_infinite(a, b, p, q).map(|(x, _, _)| x).filter(|x| x.is_finite())
}
