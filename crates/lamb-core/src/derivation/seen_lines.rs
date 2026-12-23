//! Inferred seen lines (LAMB T778, `line-model-and-linking.md` §5b): the edges of the synthesized
//! solids a placed view looks at, hidden parts removed, kept as unaccepted `seen` AI lines. The
//! sibling of [`super::solid_cut_lines`], which does the same for what the view cuts.
//!
//! The picture: every solid is projected into the view as (x, y, depth), depth growing along the
//! gaze from 0 at the cut plane. An edge is split wherever what is in front of it can change, and
//! each part is judged by the nearest face just to either side of it ([`Scene::draws`]). That one
//! test covers hidden edges, joints between flush solids and the seams of curved walls.

use std::collections::{HashMap, HashSet};

use super::markers::{ToLocal, compute_solid_cuts_for_view, cut_plane_for_view};
use super::projection::{plan_global_to_local_xy, project_to_u, vertical_gaze_dir, vertical_uz_to_local};
use super::proposals::{CreatedEntity, ReconcileResult, UpdatedEntity};
use super::read::{ProjectRead, ViewKind, ViewRef};
use super::resolve::ProvenanceKind;
use super::solid_cut_lines::filled_slots;
use super::solids::SynthesizedSolid;
use super::synthesis::synthesize;
use super::write::ProjectWrite;
use crate::geometry::halfspace::{HalfSpace, section_polyhedron};
use crate::geometry::point::{cross2, dist2, dot2, dot3, normalize2, normalize3, sub2};
use crate::geometry::polyline::{Polyline2, ResolvedSegment, closest_point_on_segment, is_arc, line2, resolved_segments};
use crate::geometry::tolerance::TOLERANCE;
use crate::geometry::triangulate::point_in_loop;
use crate::geometry::{Point2, Point3};
use crate::model::{AiOrigin, DrawingEntity, EntityGeometry, Id, LineRole, Placement};

/// Prefix of an `ai_origin.proposal_id` this sweep materialised.
pub const SEEN_LINE_PROPOSAL_PREFIX: &str = "solidseen:";

/// More solids than this in reach of a view, or more lines than [`MAX_LINES`], infers none.
const MAX_SOLIDS: usize = 2000;
const MAX_LINES: usize = 5000;

const EPS: f64 = TOLERANCE.coincidence_mm;
/// How far either side of an edge its neighbourhood is looked at.
const PROBE: f64 = 0.1;
/// Points of the picture closer than this are one split of an edge.
const SAME: f64 = 0.01;
/// A face whose normal is this close to square with the gaze shows as a line and covers nothing.
const EDGE_ON: f64 = 0.01;
/// The most a curved face turns where it runs on smoothly into a straight one: one facet.
const SMOOTH_DEG: f64 = 16.0;

/// The slot of one seen line: the plan entities its solid is drawn by, the view, the edge of the
/// solid, and which of the lines that edge gives. A link made later adds the vertical line it joins
/// to the solid's entities, so those are not in the key.
pub fn seen_line_key(source_entity_ids: &[Id], view: Id, edge: usize, run: usize) -> String {
    let mut ids: Vec<String> = source_entity_ids.iter().map(Id::to_string).collect();
    ids.sort();
    let key = format!("{SEEN_LINE_PROPOSAL_PREFIX}{}:{view}#{edge}", ids.join(","));
    if run == 0 { key } else { format!("{key}.{run}") }
}

/// One line a view sees, in its local 2D.
#[derive(Debug, Clone, PartialEq)]
pub struct SeenLine {
    pub key: String,
    /// The first (sorted) entity of the key.
    pub source: Option<Id>,
    pub layer_id: String,
    pub provenance: ProvenanceKind,
    pub from: Point2,
    pub to: Point2,
}

// ------------------------------------------------------------------------- the view's picture --

struct Frame<'a> {
    to_local: ToLocal<'a>,
    /// The cut plane, project-global.
    plane: HalfSpace,
    gaze: Point3,
    /// `gaze . p` on the cut plane.
    base: f64,
    /// How deep the view looks.
    max: f64,
    /// A vertical view's cut length: it sees between its ends.
    width: Option<f64>,
}

impl<'a> Frame<'a> {
    /// `None` for a view that is not placed, or one with no depth to look into.
    fn new(doc: &'a impl ProjectRead, view: ViewRef<'a>) -> Result<Option<Self>, String> {
        let Some((plane, to_local)) = cut_plane_for_view(doc, view)? else { return Ok(None) };
        let (gaze, base, max, width) = match (&to_local, view.placement) {
            (ToLocal::Plan(_), Some(Placement::Plan { level_id, cut_elevation, .. })) => {
                (Point3 { x: 0.0, y: 0.0, z: -1.0 }, -cut_elevation, cut_elevation - doc.plane_elevation(*level_id, 0.0), None)
            }
            (ToLocal::Vertical(_, basis), _) => {
                let g = vertical_gaze_dir(basis.c_hat, basis.flipped);
                (Point3 { x: g.x, y: g.y, z: 0.0 }, dot2(g, basis.origin_xy), f64::INFINITY, Some(basis.length_mm))
            }
            _ => return Ok(None),
        };
        if max <= EPS || width.is_some_and(|w| w <= EPS) {
            return Ok(None);
        }
        Ok(Some(Self { to_local, plane, gaze, base, max, width }))
    }

    /// A global point in the picture: a plan's local xy or a vertical view's (u, z), and its depth.
    fn picture(&self, p: Point3) -> Result<Point3, String> {
        let xy = Point2 { x: p.x, y: p.y };
        let at = match &self.to_local {
            ToLocal::Plan(view) => plan_global_to_local_xy(view, xy)?,
            ToLocal::Vertical(_, basis) => Point2 { x: project_to_u(basis, xy), y: p.z },
        };
        Ok(Point3 { x: at.x, y: at.y, z: dot3(self.gaze, p) - self.base })
    }

    fn loops(&self, loops: &[Vec<Point3>]) -> Result<Vec<Vec<Point3>>, String> {
        loops.iter().map(|l| l.iter().map(|&p| self.picture(p)).collect()).collect()
    }

    /// A point of the picture in the view's local 2D.
    fn to_view(&self, p: Point2) -> Point2 {
        match &self.to_local {
            ToLocal::Plan(_) => p,
            ToLocal::Vertical(view, _) => vertical_uz_to_local(view, super::projection::Uz { u: p.x, z: p.y }),
        }
    }
}

/// A solid within the view's depth.
struct Body<'a> {
    solid: &'a SynthesizedSolid,
    /// What its slot keys name.
    ids: Vec<Id>,
    /// Drawn in this view: it hides what is behind it and gives no line.
    own: bool,
    faces: Vec<Vec<Point3>>,
}

fn bodies<'s>(doc: &impl ProjectRead, view: Id, frame: &Frame<'_>, solids: &'s [SynthesizedSolid]) -> Result<Vec<Body<'s>>, String> {
    let of_plans: HashSet<Id> =
        doc.views().filter(|v| v.kind == ViewKind::Plan).flat_map(|v| doc.entities(v.id).map(|e| e.id).collect::<Vec<_>>()).collect();
    let own_ids: HashSet<Id> = doc.entities(view).map(|e| e.id).collect();
    let mut out = Vec::new();
    for solid in solids {
        let faces = frame.loops(&solid.faces)?;
        let depths = || faces.iter().flatten().map(|p| p.z);
        if depths().fold(f64::NEG_INFINITY, f64::max) <= EPS || depths().fold(f64::INFINITY, f64::min) >= frame.max - EPS {
            continue;
        }
        let mut ids: Vec<Id> = solid.entity_ids.iter().copied().filter(|id| of_plans.contains(id)).collect();
        if ids.is_empty() {
            ids.clone_from(&solid.entity_ids);
        }
        out.push(Body { solid, ids, own: solid.entity_ids.first().is_some_and(|id| own_ids.contains(id)), faces });
    }
    Ok(out)
}

// ----------------------------------------------------------------------------- what hides what --

/// A face as the picture shows it.
struct Face {
    body: usize,
    /// Even-odd boundaries.
    loops: Vec<Vec<Point2>>,
    min: Point2,
    max: Point2,
    /// Its nearest depth, not nearer than the cut plane.
    near: f64,
    centre: Point3,
    normal: Point3,
}

impl Face {
    /// `None` for a face seen edge-on.
    fn new(body: usize, loops: &[Vec<Point3>], normal: Option<Point3>) -> Option<Self> {
        let outer = loops.first().filter(|l| l.len() >= 3)?;
        let n = outer.len() as f64;
        let centre = outer.iter().fold(Point3 { x: 0.0, y: 0.0, z: 0.0 }, |c, p| Point3 { x: c.x + p.x / n, y: c.y + p.y / n, z: c.z + p.z / n });
        let normal = normal.unwrap_or_else(|| loop_normal(outer, centre));
        if normal.z.abs() < EDGE_ON {
            return None;
        }
        let (mut min, mut max, mut near) =
            (Point2 { x: f64::INFINITY, y: f64::INFINITY }, Point2 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY }, f64::INFINITY);
        for p in outer {
            min = Point2 { x: min.x.min(p.x), y: min.y.min(p.y) };
            max = Point2 { x: max.x.max(p.x), y: max.y.max(p.y) };
            near = near.min(p.z);
        }
        let loops = loops.iter().map(|l| l.iter().map(|p| Point2 { x: p.x, y: p.y }).collect()).collect();
        Some(Self { body, loops, min, max, near: near.max(0.0), centre, normal })
    }

    fn depth_at(&self, x: f64, y: f64) -> f64 {
        self.centre.z - (self.normal.x * (x - self.centre.x) + self.normal.y * (y - self.centre.y)) / self.normal.z
    }

    fn covers(&self, p: Point2) -> bool {
        let boxed = p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y;
        boxed && self.loops.iter().filter(|l| point_in_loop(l, p)).count() % 2 == 1
    }
}

/// Newell's normal, taken about `centre` so far-off coordinates lose nothing.
fn loop_normal(lp: &[Point3], centre: Point3) -> Point3 {
    let mut n = Point3 { x: 0.0, y: 0.0, z: 0.0 };
    for (a, b) in ring(lp) {
        n.x += (a.y - b.y) * (a.z + b.z - 2.0 * centre.z);
        n.y += (a.z - b.z) * (a.x + b.x - 2.0 * centre.x);
        n.z += (a.x - b.x) * (a.y + b.y - 2.0 * centre.y);
    }
    normalize3(n)
}

/// The sides of a closed loop, first vertex not repeated.
fn ring<T: Copy>(lp: &[T]) -> impl Iterator<Item = (T, T)> + '_ {
    lp.iter().copied().zip(lp.iter().copied().cycle().skip(1))
}

struct Scene<'a> {
    bodies: &'a [Body<'a>],
    /// Nearest first.
    faces: Vec<Face>,
    depth: f64,
    min: Point2,
    cell: Point2,
    /// Cells a side.
    n: usize,
    /// The faces over each cell, nearest first.
    cells: Vec<Vec<usize>>,
}

impl<'a> Scene<'a> {
    fn new(frame: &Frame<'_>, bodies: &'a [Body<'a>]) -> Result<Self, String> {
        let mut faces = Vec::new();
        for (i, body) in bodies.iter().enumerate() {
            faces.extend(body.faces.iter().filter_map(|f| Face::new(i, std::slice::from_ref(f), None)));
            // What the cut opens: the material on the cut plane itself.
            let cap = frame.loops(&section_polyhedron(&body.solid.faces, frame.plane))?;
            faces.extend(Face::new(i, &cap, Some(Point3 { x: 0.0, y: 0.0, z: 1.0 })));
        }
        faces.sort_by(|a, b| a.near.total_cmp(&b.near));
        let (mut min, mut max) = (Point2 { x: 0.0, y: 0.0 }, Point2 { x: 0.0, y: 0.0 });
        for (i, f) in faces.iter().enumerate() {
            min = if i == 0 { f.min } else { Point2 { x: min.x.min(f.min.x), y: min.y.min(f.min.y) } };
            max = if i == 0 { f.max } else { Point2 { x: max.x.max(f.max.x), y: max.y.max(f.max.y) } };
        }
        let n = ((faces.len() as f64).sqrt().ceil() as usize).clamp(1, 64);
        let cell = Point2 { x: ((max.x - min.x) / n as f64).max(1.0), y: ((max.y - min.y) / n as f64).max(1.0) };
        let mut scene = Self { bodies, faces, depth: frame.max, min, cell, n, cells: vec![Vec::new(); n * n] };
        for i in 0..scene.faces.len() {
            for c in scene.faces.get(i).map(|f| scene.over(f.min, f.max)).unwrap_or_default() {
                if let Some(list) = scene.cells.get_mut(c) {
                    list.push(i);
                }
            }
        }
        Ok(scene)
    }

    /// The cells a box touches.
    fn over(&self, min: Point2, max: Point2) -> Vec<usize> {
        let index = |v: f64, from: f64, size: f64| (((v - from) / size).floor().max(0.0) as usize).min(self.n - 1);
        let (x0, x1) = (index(min.x, self.min.x, self.cell.x), index(max.x, self.min.x, self.cell.x));
        let (y0, y1) = (index(min.y, self.min.y, self.cell.y), index(max.y, self.min.y, self.cell.y));
        (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).map(|(x, y)| y * self.n + x).collect()
    }

    /// The nearest faces at a point of the picture: more than one where faces coincide.
    fn front(&self, p: Point2) -> Vec<&Face> {
        let mut best = f64::INFINITY;
        let mut hits: Vec<(f64, &Face)> = Vec::new();
        let cell = self.over(p, p).first().and_then(|&c| self.cells.get(c));
        for f in cell.into_iter().flatten().filter_map(|&i| self.faces.get(i)) {
            if f.near > best + EPS {
                break;
            }
            let d = f.depth_at(p.x, p.y);
            if d < -EPS || d > self.depth + EPS || d > best + EPS || !f.covers(p) {
                continue;
            }
            best = best.min(d);
            hits.push((d, f));
        }
        hits.into_iter().filter(|h| h.0 <= best + EPS).map(|h| h.1).collect()
    }

    /// Whether the picture shows a line at `t` of an edge: it is hidden when a nearer face covers
    /// both sides of it, and is no line where the surface runs on across it.
    fn draws(&self, e: &Edge, t: f64) -> bool {
        let m = e.at(t);
        let d = normalize2(e.direction());
        let side = |by: f64| self.front(Point2 { x: m.x - d.y * by, y: m.y + d.x * by });
        let (left, right) = (side(PROBE), side(-PROBE));
        let behind = |f: &Face| f.depth_at(m.x, m.y) - m.z;
        let open = |fs: &[&Face]| fs.is_empty() || fs.iter().any(|f| behind(f) >= -EPS);
        if !open(&left) && !open(&right) {
            return false;
        }
        let touches = |f: &&&Face| behind(f).abs() <= EPS;
        !left.iter().filter(touches).any(|a| right.iter().filter(touches).any(|b| self.runs_on(e, a, b)))
    }

    /// Whether faces `a` and `b`, meeting at `e`, are one surface there.
    fn runs_on(&self, e: &Edge, a: &Face, b: &Face) -> bool {
        let within = |deg: f64| dot3(a.normal, b.normal).abs() >= deg.to_radians().cos();
        let layer = |f: &Face| self.bodies.get(f.body).map(|b| b.solid.layer_id.as_str());
        if within(TOLERANCE.angle_deg) && layer(a) == layer(b) {
            return true;
        }
        let same_body = a.body == e.body && b.body == e.body;
        match e.kind {
            EdgeKind::Plain => false,
            EdgeKind::Seam => same_body,
            EdgeKind::CurveEnd => same_body && within(SMOOTH_DEG),
        }
    }

    /// Where along `lo..hi` of an edge what the picture shows of it can change, both ends included.
    fn splits(&self, e: &Edge, lo: f64, hi: f64) -> Vec<f64> {
        let (a, b) = (e.at(lo), e.at(hi));
        let (min, max) = (Point2 { x: a.x.min(b.x), y: a.y.min(b.y) }, Point2 { x: a.x.max(b.x), y: a.y.max(b.y) });
        let far = a.z.max(b.z);
        let mut near: Vec<usize> = Vec::new();
        for c in self.over(min, max) {
            let list = self.cells.get(c).into_iter().flatten().copied();
            near.extend(list.take_while(|&i| self.faces.get(i).is_some_and(|f| f.near <= far + EPS)));
        }
        near.sort_unstable();
        near.dedup();

        let mut ts = vec![lo, hi];
        for f in near.iter().filter_map(|&i| self.faces.get(i)) {
            if f.min.x > max.x + EPS || f.max.x < min.x - EPS || f.min.y > max.y + EPS || f.max.y < min.y - EPS {
                continue;
            }
            for (p, q) in f.loops.iter().flat_map(|l| ring(l)) {
                e.crossings(p, q, &mut ts);
            }
            // Where the edge passes through the face's plane, and where that plane leaves the view.
            let (fa, fb) = (f.depth_at(e.a.x, e.a.y), f.depth_at(e.b.x, e.b.y));
            for (ga, gb) in [(fa - e.a.z, fb - e.b.z), (fa, fb), (fa - self.depth, fb - self.depth)] {
                if (ga - gb).abs() > 1e-9 && ga.is_finite() {
                    ts.push(ga / (ga - gb));
                }
            }
        }
        let same = SAME / e.length();
        ts.retain(|&t| t == lo || t == hi || (t > lo + same && t < hi - same));
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|t, kept| *t - *kept < same && *t != hi);
        ts
    }
}

// ----------------------------------------------------------------------------- the solids' edges --

#[derive(Clone, Copy, PartialEq)]
enum EdgeKind {
    Plain,
    /// Between two facets of one curved face.
    Seam,
    /// Where a curved face ends: a corner, or a smooth join.
    CurveEnd,
}

struct Edge {
    body: usize,
    /// Its place among its solid's edges, whatever the view shows of it.
    index: usize,
    kind: EdgeKind,
    a: Point3,
    b: Point3,
}

impl Edge {
    fn at(&self, t: f64) -> Point3 {
        if t == 1.0 {
            return self.b;
        }
        let on = |a: f64, b: f64| a + (b - a) * t;
        Point3 { x: on(self.a.x, self.b.x), y: on(self.a.y, self.b.y), z: on(self.a.z, self.b.z) }
    }

    fn direction(&self) -> Point2 {
        Point2 { x: self.b.x - self.a.x, y: self.b.y - self.a.y }
    }

    fn length(&self) -> f64 {
        self.direction().x.hypot(self.direction().y)
    }

    /// Adds the parameters where the picture's segment `p`-`q` meets this edge's line.
    fn crossings(&self, p: Point2, q: Point2, ts: &mut Vec<f64>) {
        let (a, d, s) = (Point2 { x: self.a.x, y: self.a.y }, self.direction(), sub2(q, p));
        let (len2, slen) = (dot2(d, d), s.x.hypot(s.y));
        let cross = cross2(d, s);
        if cross.abs() <= 1e-9 * len2.sqrt() * slen {
            if cross2(d, sub2(p, a)).abs() <= EPS * len2.sqrt() {
                ts.extend([p, q].map(|v| dot2(sub2(v, a), d) / len2));
            }
            return;
        }
        let along = cross2(sub2(p, a), d) / cross;
        if along * slen >= -EPS && (along - 1.0) * slen <= EPS {
            ts.push(cross2(sub2(p, a), s) / cross);
        }
    }

    /// The stretch of the edge inside the view's depth and width; `None` when it shows no length.
    fn reach(&self, frame: &Frame<'_>) -> Option<(f64, f64)> {
        let mut limits = vec![(self.a.z, self.b.z), (frame.max - self.a.z, frame.max - self.b.z)];
        if let Some(w) = frame.width {
            limits.extend([(self.a.x, self.b.x), (w - self.a.x, w - self.b.x)]);
        }
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        for (fa, fb) in limits {
            match (fa >= -EPS, fb >= -EPS) {
                (true, true) => {}
                (false, false) => return None,
                (true, false) => hi = hi.min(fa / (fa - fb)),
                (false, true) => lo = lo.max(fa / (fa - fb)),
            }
        }
        ((hi - lo) * self.length() > EPS).then_some((lo, hi))
    }
}

/// The arcs of one drawn entity, in its view's 2D.
struct Curve<'a> {
    to_local: ToLocal<'a>,
    normal: Point3,
    arcs: Vec<ResolvedSegment>,
}

fn curves<'a>(doc: &'a impl ProjectRead) -> Result<HashMap<Id, Curve<'a>>, String> {
    let mut out = HashMap::new();
    for view in doc.views() {
        for e in doc.entities(view.id) {
            let arcs: Vec<ResolvedSegment> = e.polyline.as_deref().map(resolved_segments).into_iter().flatten().filter(|s| is_arc(s.bulge)).collect();
            if arcs.is_empty() {
                continue;
            }
            if let Some((plane, to_local)) = cut_plane_for_view(doc, view)? {
                out.insert(e.id, Curve { to_local, normal: plane.n, arcs });
            }
        }
    }
    Ok(out)
}

/// How the solid edge `p`-`q` relates to the curves its solid is drawn with; `None` for a chord the
/// view shows as part of a curve.
fn edge_kind(curves: &[&Curve<'_>], frame: &Frame<'_>, p: Point3, q: Point3) -> Result<Option<EdgeKind>, String> {
    for c in curves {
        let (a, b) = (c.to_local.map(p)?, c.to_local.map(q)?);
        for arc in &c.arcs {
            let (on_a, on_b) = (closest_point_on_segment(arc, a), closest_point_on_segment(arc, b));
            if on_a.distance > EPS || on_b.distance > EPS {
                continue;
            }
            if dist2(a, b) <= EPS {
                let ends = dist2(a, arc.from) <= EPS || dist2(a, arc.to) <= EPS;
                return Ok(Some(if ends { EdgeKind::CurveEnd } else { EdgeKind::Seam }));
            }
            // Seen along its own plane a curve is a straight line, and so are its chords.
            if (on_a.t - on_b.t).abs() < 0.5 && dot3(c.normal, frame.gaze).abs() > 1e-6 {
                return Ok(None);
            }
        }
    }
    Ok(Some(EdgeKind::Plain))
}

fn edges_of(index: usize, body: &Body<'_>, frame: &Frame<'_>, curves: &HashMap<Id, Curve<'_>>) -> Result<Vec<Edge>, String> {
    let curves: Vec<&Curve<'_>> = body.solid.entity_ids.iter().filter_map(|id| curves.get(id)).collect();
    let at = |p: Point3| [p.x, p.y, p.z].map(|v| (v / SAME).round() as i64);
    let mut known: HashSet<([i64; 3], [i64; 3])> = HashSet::new();
    let mut out = Vec::new();
    for (global, picture) in body.solid.faces.iter().zip(&body.faces) {
        for ((p, q), (a, b)) in ring(global).zip(ring(picture)) {
            let (k, l) = (at(p), at(q));
            if k == l || !known.insert((k.min(l), k.max(l))) {
                continue;
            }
            if let Some(kind) = edge_kind(&curves, frame, p, q)? {
                out.push(Edge { body: index, index: known.len() - 1, kind, a, b });
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------------------ pieces to lines --

/// A visible stretch of an edge, or a cut line the view has, in the view's local 2D.
struct Piece {
    /// (body, edge); `None` for a cut line, under which nothing seen is drawn.
    owner: Option<(usize, usize)>,
    a: Point2,
    b: Point2,
    depth: (f64, f64),
}

fn visible_pieces(scene: &Scene<'_>, frame: &Frame<'_>, e: &Edge, out: &mut Vec<Piece>) {
    let Some((lo, hi)) = e.reach(frame) else { return };
    let ts = scene.splits(e, lo, hi);
    let mut runs: Vec<(f64, f64)> = Vec::new();
    for (&s, &t) in ts.iter().zip(ts.iter().skip(1)) {
        if !scene.draws(e, (s + t) / 2.0) {
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.1 == s => run.1 = t,
            _ => runs.push((s, t)),
        }
    }
    out.extend(runs.into_iter().map(|(s, t)| {
        let (a, b) = (e.at(s), e.at(t));
        let view = |p: Point3| frame.to_view(Point2 { x: p.x, y: p.y });
        Piece { owner: Some((e.body, e.index)), a: view(a), b: view(b), depth: (a.z, b.z) }
    }));
}

/// A piece on its line: its span along it, start before end.
struct Span<'p> {
    piece: &'p Piece,
    lo: (f64, Point2),
    hi: (f64, Point2),
    depth: (f64, f64),
}

impl Span<'_> {
    fn depth_at(&self, t: f64) -> f64 {
        let part = (t - self.lo.0) / (self.hi.0 - self.lo.0);
        self.depth.0 + (self.depth.1 - self.depth.0) * part
    }
}

struct Line {
    owner: (usize, usize),
    a: Point2,
    b: Point2,
}

/// The pieces as lines: those on one line laid over each other, the nearest showing, no part under a
/// cut line, and touching parts on one layer joined.
fn merge(pieces: &[Piece], layer: &impl Fn(usize) -> String) -> Vec<Line> {
    const BUCKETS: f64 = 18000.0;
    let Some(centre) = pieces.first().map(|p| p.a) else { return Vec::new() };
    // Pieces on one line share a direction bucket and lie at one offset from the centre.
    let mut keyed: Vec<(i64, f64, Point2, &Piece)> = pieces
        .iter()
        .filter(|p| dist2(p.a, p.b) > SAME)
        .map(|p| {
            let mut d = normalize2(sub2(p.b, p.a));
            let mut bucket = (d.y.atan2(d.x) / std::f64::consts::PI * BUCKETS).round();
            if bucket < 0.0 || bucket >= BUCKETS {
                d = Point2 { x: -d.x, y: -d.y };
                bucket = if bucket < 0.0 { bucket + BUCKETS } else { 0.0 };
            }
            (bucket as i64, cross2(d, sub2(p.a, centre)), d, p)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));

    let mut out = Vec::new();
    let mut rest = keyed.as_slice();
    while let Some(&(bucket, offset, d, _)) = rest.first() {
        let n = rest.iter().take_while(|k| k.0 == bucket && k.1 - offset <= EPS).count();
        let (line, after) = rest.split_at(n);
        rest = after;
        let mut spans: Vec<Span<'_>> = line
            .iter()
            .map(|&(.., piece)| {
                let (a, b) = ((dot2(d, sub2(piece.a, centre)), piece.a), (dot2(d, sub2(piece.b, centre)), piece.b));
                let (lo, hi, depth) = if a.0 <= b.0 { (a, b, piece.depth) } else { (b, a, (piece.depth.1, piece.depth.0)) };
                Span { piece, lo, hi, depth }
            })
            .collect();
        spans.sort_by(|a, b| a.lo.0.total_cmp(&b.lo.0));
        merge_line(&spans, layer, &mut out);
    }
    out
}

/// [`merge`] for the spans of one line, sorted by their start.
fn merge_line(spans: &[Span<'_>], layer: &impl Fn(usize) -> String, out: &mut Vec<Line>) {
    let mut stops: Vec<(f64, Point2)> = spans.iter().flat_map(|s| [s.lo, s.hi]).collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    stops.dedup_by(|b, a| b.0 - a.0 < SAME);

    // The line being drawn: its owner, layer, start and end.
    let mut open: Option<(Line, String, f64)> = None;
    for (&(s, from), &(t, to)) in stops.iter().zip(stops.iter().skip(1)) {
        let mid = (s + t) / 2.0;
        let over = || spans.iter().take_while(|x| x.lo.0 <= mid).filter(|x| x.hi.0 >= mid);
        let cut = over().any(|x| x.piece.owner.is_none());
        let nearest = over().map(|x| x.depth_at(mid)).fold(f64::INFINITY, f64::min);
        let top = if cut { None } else { over().filter(|x| x.depth_at(mid) <= nearest + EPS).filter_map(|x| x.piece.owner).min() };
        let Some(owner) = top else { continue };
        let on = layer(owner.0);
        match &mut open {
            Some((line, l, end)) if *l == on && s - *end <= EPS => {
                line.b = to;
                line.owner = line.owner.min(owner);
                *end = t;
            }
            _ => out.extend(open.replace((Line { owner, a: from, b: to }, on, t)).map(|o| o.0)),
        }
    }
    out.extend(open.map(|o| o.0));
}

/// The cut lines of a view, drawn or derived, as pieces that keep seen lines off them.
fn cut_pieces(doc: &impl ProjectRead, view: Id, solids: &[SynthesizedSolid]) -> Result<Vec<Piece>, String> {
    let piece = |(a, b): (Point2, Point2)| Piece { owner: None, a, b, depth: (0.0, 0.0) };
    let mut out: Vec<Piece> = Vec::new();
    for cut in compute_solid_cuts_for_view(doc, view, Some(solids))? {
        out.extend(ring(&cut.loop_).map(piece));
    }
    for e in doc.entities(view).filter(|e| doc.role_of(e) == LineRole::Cut) {
        let segments = e.polyline.as_deref().map(resolved_segments).into_iter().flatten();
        out.extend(segments.filter(|s| !is_arc(s.bulge)).map(|s| piece((s.from, s.to))));
    }
    Ok(out)
}

/// The lines a placed view sees of `solids`, in its local 2D: from its cut plane along its gaze
/// between the ends of its cut, or from a plan's cut plane down to its floor. `None` when there is
/// too much in view to work out.
pub fn compute_seen_lines_for_view(doc: &impl ProjectRead, view_id: Id, solids: &[SynthesizedSolid]) -> Result<Option<Vec<SeenLine>>, String> {
    let Some(view) = doc.view(view_id) else { return Ok(Some(Vec::new())) };
    let Some(frame) = Frame::new(doc, view)? else { return Ok(Some(Vec::new())) };
    let bodies = bodies(doc, view_id, &frame, solids)?;
    if bodies.len() > MAX_SOLIDS {
        return Ok(None);
    }
    let scene = Scene::new(&frame, &bodies)?;
    let curves = curves(doc)?;
    let mut pieces = Vec::new();
    for (i, body) in bodies.iter().enumerate().filter(|b| !b.1.own) {
        for e in edges_of(i, body, &frame, &curves)? {
            visible_pieces(&scene, &frame, &e, &mut pieces);
        }
    }
    if pieces.is_empty() {
        return Ok(Some(Vec::new()));
    }
    pieces.extend(cut_pieces(doc, view_id, solids)?);
    let mut lines = merge(&pieces, &|b| bodies.get(b).map(|b| b.solid.layer_id.clone()).unwrap_or_default());
    lines.retain(|l| dist2(l.a, l.b) > EPS);
    if lines.len() > MAX_LINES {
        return Ok(None);
    }
    lines.sort_by_key(|l| l.owner);

    let mut runs: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for l in lines {
        let Some(body) = bodies.get(l.owner.0) else { continue };
        let run = runs.entry(seen_line_key(&body.ids, view_id, l.owner.1, 0)).or_default();
        out.push(SeenLine {
            key: seen_line_key(&body.ids, view_id, l.owner.1, *run),
            source: body.ids.iter().copied().min_by_key(Id::to_string),
            layer_id: body.solid.layer_id.clone(),
            provenance: body.solid.provenance,
            from: l.a,
            to: l.b,
        });
        *run += 1;
    }
    Ok(Some(out))
}

// ------------------------------------------------------------------------------------ the sweep --

/// What [`reconcile_seen_lines`] did.
#[derive(Debug, Default)]
pub struct SeenReconcile {
    pub result: ReconcileResult,
    /// The views of `create_in` that got no seen lines because there was too much in view.
    pub too_much: Vec<Id>,
}

/// The pending seen lines of a view: slot key to entity.
fn pending(doc: &impl ProjectRead, view: Id) -> HashMap<String, Id> {
    let own = doc.entities(view).filter_map(|e| e.ai_origin.map(|o| (e.id, o)));
    own.filter(|(_, o)| !o.accepted && o.proposal_id.starts_with(SEEN_LINE_PROPOSAL_PREFIX)).map(|(id, o)| (o.proposal_id.clone(), id)).collect()
}

/// Gives the views of `create_in` their seen lines, and has the pending ones of every other view
/// follow the solids: moved or removed, never added. A slot in [`filled_slots`] (erased, or held by
/// an accepted line) stays as it is. A pending line the user moved is accepted by
/// [`super::proposals::reconcile_ai_lines`], which runs first.
pub fn reconcile_seen_lines(doc: &mut impl ProjectWrite, create_in: &HashSet<Id>, mint: &mut impl FnMut() -> Id) -> Result<SeenReconcile, String> {
    let mut out = SeenReconcile::default();
    let mut views: Vec<(Id, HashMap<String, Id>)> = doc.views().map(|v| (v.id, pending(&*doc, v.id))).collect();
    views.retain(|(v, pending)| create_in.contains(v) || !pending.is_empty());
    if views.is_empty() {
        return Ok(out);
    }
    let filled = filled_slots(&*doc);
    let solids = synthesize(&*doc)?.solids;
    for (view, pending) in views {
        let Some(mut lines) = compute_seen_lines_for_view(&*doc, view, &solids)? else {
            if create_in.contains(&view) {
                out.too_much.push(view);
            }
            continue;
        };
        lines.retain(|l| !filled.contains(&l.key));
        apply(doc, view, &pending, &lines, create_in.contains(&view), mint, &mut out.result)?;
    }
    Ok(out)
}

fn apply(
    doc: &mut impl ProjectWrite,
    view_id: Id,
    pending: &HashMap<String, Id>,
    lines: &[SeenLine],
    create: bool,
    mint: &mut impl FnMut() -> Id,
    result: &mut ReconcileResult,
) -> Result<(), String> {
    let wanted: HashSet<&str> = lines.iter().map(|l| l.key.as_str()).collect();
    let gone: HashSet<Id> = pending.iter().filter(|(k, _)| !wanted.contains(k.as_str())).map(|(_, &id)| id).collect();
    if !gone.is_empty() {
        result.removed_links.extend(doc.take_links(&mut |l| gone.contains(&l.a.entity_id) || gone.contains(&l.b.entity_id)));
        result.removed_entities.extend(doc.remove_entities(&gone));
    }
    for line in lines {
        let geometry = line2(line.from, line.to);
        let origin = AiOrigin {
            proposal_id: line.key.clone(),
            accepted: false,
            assumption_note: provenance_note(line.provenance),
            source_entity_id: line.source,
            swept_geometry: Some(geometry.clone()),
            producer: None,
        };
        if let Some(&id) = pending.get(&line.key) {
            follow(doc, view_id, id, geometry, origin, result);
        } else if create {
            let entity = DrawingEntity {
                id: mint(),
                view_id,
                role: LineRole::Seen,
                layer_id: line.layer_id.clone(),
                geometry: EntityGeometry::Polyline { geometry },
                color_override: None,
                lineweight_override: None,
                ai_origin: Some(origin),
            };
            doc.push_entity(entity.clone())?;
            result.created_entities.push(CreatedEntity { view_id, entity });
        }
    }
    Ok(())
}

/// Moves pending line `id` to `geometry`, if it is not there.
fn follow(doc: &mut impl ProjectWrite, view_id: Id, id: Id, geometry: Polyline2, origin: AiOrigin, result: &mut ReconcileResult) {
    let Some(previous) = doc.entity(id).and_then(|e| e.polyline.as_deref().cloned()) else { return };
    let ends = |p: &Polyline2| (p.start, p.segments.last().map_or(p.start, |s| s.to));
    let ((a, b), (c, d)) = (ends(&previous), ends(&geometry));
    if dist2(a, c) <= EPS && dist2(b, d) <= EPS {
        return;
    }
    result.removed_links.extend(doc.take_links(&mut |l| l.a.entity_id == id || l.b.entity_id == id));
    doc.set_polyline(id, geometry);
    doc.set_ai_origin(id, Some(origin));
    result.updated_entities.push(UpdatedEntity { view_id, entity_id: id, previous_geometry: EntityGeometry::Polyline { geometry: previous } });
}

/// A provenance's serialized name, what `assumptionNote` stores.
fn provenance_note(kind: ProvenanceKind) -> Option<String> {
    serde_json::to_value(kind).ok()?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::derivation::solids::{PrismHole, SolidForm, prism_from_loop, prism_with_holes};
    use crate::geometry::polyline::PolySegment;
    use crate::geometry::transform2d::IDENTITY_TRANSFORM;
    use crate::geometry::triangulate::bridge_holes;
    use crate::model::{AnyView, Level, PlanView, Project, VerticalIntent, VerticalView, defaulted_field, empty_project};

    const PLAN: Id = Id(10);
    const ELEV: Id = Id(20);
    const X: Point3 = Point3 { x: 1.0, y: 0.0, z: 0.0 };
    const Y: Point3 = Point3 { x: 0.0, y: 1.0, z: 0.0 };
    const Z: Point3 = Point3 { x: 0.0, y: 0.0, z: 1.0 };

    /// A plan cut at 1200 over a floor at 0, and an elevation along y = -1000 looking to +y, u = x + 1000.
    fn project(entities: Vec<DrawingEntity>) -> Project {
        let mut p = empty_project(None);
        p.levels.push(Level { id: Id(5), name: "L1".into(), order: 1.0, floor_elevation: defaulted_field(0.0, "test") });
        let placement = Placement::Plan { level_id: Id(5), cut_elevation: 1200.0, transform: IDENTITY_TRANSFORM };
        p.views.push(AnyView::Plan(PlanView { id: PLAN, name: "plan".into(), entities, placement: Some(placement) }));
        let cut_line = line2(Point2 { x: -1000.0, y: -1000.0 }, Point2 { x: 9000.0, y: -1000.0 });
        let placement = Placement::Vertical { cut_line, host_view_id: PLAN, transform: IDENTITY_TRANSFORM, flipped: None };
        p.views.push(AnyView::Vertical(VerticalView {
            id: ELEV,
            name: "E".into(),
            intent: VerticalIntent::Elevation,
            entities: vec![],
            placement: Some(placement),
        }));
        p
    }

    fn solid(id: u64, layer: &str, faces: Vec<Vec<Point3>>) -> SynthesizedSolid {
        SynthesizedSolid { entity_ids: vec![Id(id)], provenance: ProvenanceKind::Authored, faces, form: SolidForm::Shell, layer_id: layer.into() }
    }

    fn cuboid(id: u64, layer: &str, x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> SynthesizedSolid {
        let base: Vec<Point3> = [(x[0], y[0]), (x[1], y[0]), (x[1], y[1]), (x[0], y[1])].map(|(x, y)| Point3 { x, y, z: z[0] }).to_vec();
        solid(id, layer, prism_from_loop(&base, Z, 0.0, z[1] - z[0]))
    }

    /// Every line as rounded ends, the lower first, sorted.
    fn drawn(p: &Project, view: Id, solids: &[SynthesizedSolid]) -> Vec<[i64; 4]> {
        let r = |v: f64| v.round() as i64;
        let ends = |l: &SeenLine| {
            let (a, b) = ([r(l.from.x), r(l.from.y)], [r(l.to.x), r(l.to.y)]);
            let (a, b) = (a.min(b), a.max(b));
            [a[0], a[1], b[0], b[1]]
        };
        let mut out: Vec<_> = compute_seen_lines_for_view(p, view, solids).expect("seen").expect("not too much").iter().map(ends).collect();
        out.sort();
        out
    }

    fn sorted(mut v: Vec<[i64; 4]>) -> Vec<[i64; 4]> {
        v.sort();
        v
    }

    fn rect(x: [i64; 2], y: [i64; 2]) -> Vec<[i64; 4]> {
        vec![[x[0], y[0], x[0], y[1]], [x[0], y[0], x[1], y[0]], [x[0], y[1], x[1], y[1]], [x[1], y[0], x[1], y[1]]]
    }

    /// The front wall, y 0 to 200, with a window x 1000..2000, z 900..2100 through it.
    fn window_wall() -> SynthesizedSolid {
        let p2 = |v: &[(f64, f64)]| v.iter().map(|&(x, y)| Point2 { x, y }).collect::<Vec<_>>();
        let up = |v: &[Point2]| v.iter().map(|p| Point3 { x: p.x, y: 0.0, z: p.y }).collect::<Vec<_>>();
        let outer = p2(&[(0.0, 0.0), (4000.0, 0.0), (4000.0, 2400.0), (0.0, 2400.0)]);
        let hole = p2(&[(1000.0, 900.0), (1000.0, 2100.0), (2000.0, 2100.0), (2000.0, 900.0)]);
        let cap = up(&bridge_holes(&outer, std::slice::from_ref(&hole)));
        let hole = PrismHole { base_loop: up(&hole), from: 0.0, to: 200.0 };
        solid(1, "WALL", prism_with_holes(&up(&outer), &[hole], [&cap, &cap], Y, 0.0, 200.0))
    }

    #[test]
    fn a_box_with_one_opening_gives_its_outline_and_the_opening() {
        let p = project(vec![]);
        let room = [
            window_wall(),
            cuboid(2, "WALL", [0.0, 4000.0], [3000.0, 3200.0], [0.0, 2400.0]),
            cuboid(3, "WALL", [0.0, 200.0], [200.0, 3000.0], [0.0, 2400.0]),
            cuboid(4, "WALL", [3800.0, 4000.0], [200.0, 3000.0], [0.0, 2400.0]),
        ];
        let want = sorted([rect([1000, 5000], [0, 2400]), rect([2000, 3000], [900, 2100])].concat());
        assert_eq!(drawn(&p, ELEV, &room), want);

        // A box standing in the room shows only through the opening.
        let inside = [&room[..], &[cuboid(5, "FURN", [1500.0, 3000.0], [1000.0, 1500.0], [0.0, 1500.0])]].concat();
        let got = drawn(&p, ELEV, &inside);
        let extra: Vec<_> = got.iter().filter(|l| !want.contains(l)).copied().collect();
        assert_eq!(extra, [[2500, 900, 2500, 1500], [2500, 1500, 3000, 1500]]);
        assert_eq!(got.len(), want.len() + 2);
    }

    #[test]
    fn a_low_wall_in_front_hides_only_what_it_covers() {
        let p = project(vec![]);
        let tall = cuboid(1, "WALL", [0.0, 4000.0], [2000.0, 2200.0], [0.0, 2400.0]);
        let low = cuboid(2, "WALL", [1000.0, 6000.0], [0.0, 200.0], [0.0, 1000.0]);
        let want = vec![
            [1000, 0, 1000, 2400],
            [1000, 0, 7000, 0],
            [1000, 2400, 5000, 2400],
            [2000, 0, 2000, 1000],
            [2000, 1000, 7000, 1000],
            [5000, 1000, 5000, 2400],
            [7000, 0, 7000, 1000],
        ];
        assert_eq!(drawn(&p, ELEV, &[tall.clone(), low.clone()]), want);
        // The order the solids come in does not matter, and a second wall right behind adds nothing.
        let behind = cuboid(3, "OTHER", [0.0, 4000.0], [4000.0, 4200.0], [0.0, 2400.0]);
        assert_eq!(drawn(&p, ELEV, &[behind, low, tall]), want);
    }

    #[test]
    fn flush_walls_show_a_joint_only_between_layers() {
        let p = project(vec![]);
        let pair = |layer: &str| {
            [cuboid(1, "WALL", [0.0, 2000.0], [0.0, 200.0], [0.0, 2400.0]), cuboid(2, layer, [2000.0, 4000.0], [0.0, 200.0], [0.0, 2400.0])]
        };
        assert_eq!(drawn(&p, ELEV, &pair("WALL")), rect([1000, 5000], [0, 2400]));
        let two = drawn(&p, ELEV, &pair("BRICK"));
        assert!(two.contains(&[3000, 0, 3000, 2400]), "{two:?}");
        assert_eq!(two.len(), 7, "the outline breaks at the joint: {two:?}");
        // One solid's flush wall overlapping another's.
        let lap = [cuboid(1, "WALL", [0.0, 2500.0], [0.0, 200.0], [0.0, 2400.0]), cuboid(2, "WALL", [2000.0, 4000.0], [0.0, 200.0], [0.0, 2400.0])];
        assert_eq!(drawn(&p, ELEV, &lap), rect([1000, 5000], [0, 2400]));
    }

    #[test]
    fn the_view_ends_with_its_cut_and_a_cut_solid_hides_what_is_behind_it() {
        let p = project(vec![]);
        // Through the plane at y = -1000, out past the cut's end at x = 9000, and behind the viewer.
        let long = cuboid(1, "WALL", [8000.0, 12000.0], [0.0, 200.0], [0.0, 2400.0]);
        let back = cuboid(2, "WALL", [0.0, 4000.0], [-3000.0, -2000.0], [0.0, 2400.0]);
        assert_eq!(drawn(&p, ELEV, &[long, back]), [[9000, 0, 9000, 2400], [9000, 0, 10000, 0], [9000, 2400, 10000, 2400]]);
        let cut = cuboid(3, "WALL", [0.0, 200.0], [-2000.0, 3000.0], [0.0, 2400.0]);
        let hidden = cuboid(4, "WALL", [50.0, 150.0], [3500.0, 3600.0], [500.0, 900.0]);
        assert_eq!(drawn(&p, ELEV, &[cut, hidden]), Vec::<[i64; 4]>::new(), "its outline is the cut line");
    }

    #[test]
    fn a_plan_sees_from_its_cut_down_to_its_floor() {
        let p = project(vec![]);
        let solids = [
            cuboid(1, "COUNTER", [0.0, 2000.0], [0.0, 600.0], [0.0, 900.0]),
            cuboid(2, "FURN", [500.0, 700.0], [100.0, 200.0], [100.0, 300.0]),
            cuboid(3, "WALL", [5000.0, 6000.0], [0.0, 200.0], [0.0, 2400.0]),
            cuboid(4, "WALL", [0.0, 2000.0], [2000.0, 2200.0], [-2600.0, 0.0]),
            cuboid(5, "SHELF", [0.0, 2000.0], [4000.0, 4300.0], [1500.0, 1600.0]),
        ];
        assert_eq!(drawn(&p, PLAN, &solids), rect([0, 2000], [0, 600]));
    }

    #[test]
    fn a_curved_wall_gives_its_outermost_edges_and_no_chords() {
        // A half-round tower, centre (2000, 0), radius 1000, bulging to -y, straight along y = 0.
        let geometry = Polyline2 {
            start: Point2 { x: 1000.0, y: 0.0 },
            segments: vec![
                PolySegment { to: Point2 { x: 3000.0, y: 0.0 }, bulge: 1.0, corner_at_to: None },
                PolySegment { to: Point2 { x: 1000.0, y: 0.0 }, bulge: 0.0, corner_at_to: None },
            ],
            closed: true,
        };
        let mut base: Vec<Point3> = Vec::new();
        for i in 0..=12 {
            let a = std::f64::consts::PI * (1.0 + f64::from(i) / 12.0);
            base.push(Point3 { x: 2000.0 + 1000.0 * a.cos(), y: 1000.0 * a.sin(), z: 0.0 });
        }
        let e = DrawingEntity {
            id: Id(1),
            view_id: PLAN,
            role: LineRole::Cut,
            layer_id: "WALL".into(),
            geometry: EntityGeometry::Polyline { geometry },
            color_override: None,
            lineweight_override: None,
            ai_origin: None,
        };
        let p = project(vec![e]);
        assert_eq!(drawn(&p, ELEV, &[solid(1, "WALL", prism_from_loop(&base, Z, 0.0, 2400.0))]), rect([2000, 4000], [0, 2400]));
    }

    #[test]
    fn a_pitched_roof_and_a_crossing_solid_are_split_where_they_meet() {
        let p = project(vec![]);
        // A gable along x: ridge at y = 1000, z = 3000; eaves at z = 2400.
        let gable = [(0.0, 2400.0), (2000.0, 2400.0), (1000.0, 3000.0)].map(|(y, z)| Point3 { x: 0.0, y, z });
        let roof = solid(1, "ROOF", prism_from_loop(&gable, X, 0.0, 4000.0));
        // A chimney up through the slope at y 400..600: it comes out at z = 2640.
        let chimney = cuboid(2, "BRICK", [1000.0, 1500.0], [400.0, 600.0], [0.0, 4000.0]);
        let got = drawn(&p, ELEV, &[roof, chimney]);
        for l in [[2000, 2640, 2000, 4000], [2500, 2640, 2500, 4000], [1000, 3000, 2000, 3000], [2500, 3000, 5000, 3000]] {
            assert!(got.contains(&l), "{l:?} in {got:?}");
        }
    }

    #[test]
    fn keys_name_the_edge_so_a_filled_slot_stays_filled() {
        let mut p = project(vec![]);
        let wall = [cuboid(1, "WALL", [0.0, 4000.0], [0.0, 200.0], [0.0, 2400.0])];
        let lines = compute_seen_lines_for_view(&p, ELEV, &wall).expect("seen").expect("lines");
        let keys: HashSet<&str> = lines.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(keys.len(), 4);
        assert!(keys.iter().all(|k| k.starts_with("solidseen:1:20#")), "{keys:?}");
        // A post in front leaves the other keys, and cuts the top line in two.
        let post = [wall[0].clone(), cuboid(2, "POST", [1000.0, 1100.0], [-500.0, -400.0], [0.0, 3000.0])];
        let more = compute_seen_lines_for_view(&p, ELEV, &post).expect("seen").expect("lines");
        assert!(keys.iter().all(|k| more.iter().any(|l| l.key == *k)));
        let all: HashSet<&str> = more.iter().map(|l| l.key.as_str()).collect();
        assert_eq!(all.len(), more.len(), "no key twice");
        // With nothing to infer from, no view changes.
        let r = reconcile_seen_lines(&mut p, &HashSet::from([ELEV]), &mut || Id(99)).expect("sweep");
        assert!(r.result.created_entities.is_empty() && r.too_much.is_empty());
    }

    #[test]
    fn too_much_in_view_gives_nothing_and_a_big_plan_is_worked_out() {
        let p = project(vec![]);
        let grid = |n: u64, rise: f64| {
            let at = |i: u64| (f64::from((i % 45) as u32) * 200.0, f64::from((i / 45) as u32) * 200.0);
            (0..n)
                .map(|i| (i, at(i)))
                .map(|(i, (x, y))| cuboid(i + 1, "POST", [x, x + 50.0], [y, y + 50.0], [0.0, 1000.0 + rise * y]))
                .collect::<Vec<_>>()
        };
        assert!(compute_seen_lines_for_view(&p, ELEV, &grid(2001, 1.0)).expect("seen").is_none(), "solids");
        assert!(compute_seen_lines_for_view(&p, PLAN, &grid(1500, 0.0)).expect("seen").is_none(), "lines: four a post");
        let start = std::time::Instant::now();
        let n = compute_seen_lines_for_view(&p, ELEV, &grid(2000, 1.0)).expect("seen").map(|l| l.len());
        println!("elevation of 2000 posts: {n:?} lines in {:?}", start.elapsed());
        assert!(n.is_some_and(|n| n > 45));
    }
}
