//! Layered wall solids for the 3D scene (LAMB's `synthesis-rules.md` "Tier 2: detail-resolved
//! elements" and `ghosting-and-visualization.md` "partial"; LAMB T487). In a placed plan that has
//! an assembly block (the user ran ASSEMBLYPLAN), every straight run whose detail laid continuous
//! bands ([`assembly_lines`]) becomes one thin prism per gap between consecutive boundaries — the
//! run's reference face line and each laid band line — in the layer of the gap's boundary farther
//! from the reference face, extruded over the z range the run's massing already has (the
//! synthesized surfaces of its two face segments, else the solid of either face's entity). Those
//! face segments' surfaces are then replaced, and a solid is dropped once every segment of its plan
//! entity is. An arc run whose bands are all arcs (LAMB T492) does the same with concentric
//! boundaries: each strip is the ring between two consecutive arcs over the overlap of their angular
//! spans, sampled as `asmview`'s ghost face lines are. Skipped runs and runs mixing arc and straight
//! bands keep their massing; a run with no massing to take a z range from emits nothing.
//! Unreadable layered data yields no layers, never an error.
//! Each repeat copy of such a run (studs, LAMB T489) whose lines chain end to start into one closed
//! loop becomes a prism of that loop over the same z range, in its first line's layer, after the
//! run's strips; a copy that does not close stays 2D.
//! Each placed corner and jamb detail (LAMB T491) then adds, per adjoining run with a z range,
//! strips from its lines parallel to that run's reference face — an arc run's taken as its tangent at
//! the end nearer the junction (LAMB T570) — (same boundary rule, each strip over the
//! overlap of its two boundaries' extents) and a prism per closed chain of its lines (whose lines
//! bound no strip), replacing nothing.
//! A placed vertical view (section) with an assembly block (LAMB T494) does the same for its laid
//! straight runs that are not within 1° of vertical — the floors and roofs it cuts; walls cut in
//! section are left to the plan — each strip and closed repeat copy (joists) extruded along the gaze
//! over the gaze range of the plan solid either face is linked into, which is then dropped when its
//! section outline draws nothing but that run (a slab), and kept when it also draws walls. Its laid arc
//! runs (a barrel vault, a curved roof) lay as a plan's arc runs do, always, over the same gaze range.
//! Each head and sill detail placed in a section (LAMB T548) adds, on the run at its end of the
//! opening, strips and closed-chain prisms by the plan's corner and jamb rule, extruded along the gaze
//! over the host-plan opening the cut crosses (the one whose crossing is nearest that run),
//! `Authored`. Each corner detail placed in a section (LAMB T553) adds strips and closed-chain prisms
//! by the same rule over the junction's arms, extruded along the gaze over the solid gaze range of the
//! first arm that has one, replacing nothing. With no such range — nothing linked to a plan says how far
//! it reaches — a section's run or detail stays 2D (LAMB T760).
//! Each run those views lay or skip (a section's arc and off-vertical straight ones only) also records a construction
//! state on its two face segments (LAMB T493): laid → resolved, or detail-conflicted with a width
//! conflict; skipped for conflicting details → detail-conflicted; skipped otherwise → massing. A
//! run's strips take its state; corner and jamb strips are resolved.

use std::collections::{BTreeMap, BTreeSet};

use cadcraft_doc::Drawing;
use lamb_core::derivation::assembly::{AssemblyLine, Band, FaceRef, lay_bands};
use lamb_core::derivation::projection::{
    VerticalBasis, plan_local_to_global_xy, vertical_basis, vertical_gaze_dir, vertical_local_to_global3, vertical_local_to_uz,
};
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::derivation::resolve::ProvenanceKind;
use lamb_core::derivation::solids::{SolidForm, SynthesizedSolid, most_doubtful, prism_from_loop, solid_triangles};
use lamb_core::derivation::synthesis::SynthesisResult;
use lamb_core::derivation::wall_spaces::RunSides;
use lamb_core::derivation::walls::{RunCurve, WallRun};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::geometry::polyline::{point_at_param, resolved_segments};
use lamb_core::geometry::{Point2, Point3};
use lamb_core::model::Id;

use crate::assembly::{RunAssembly, assembly_lines, corner_assembly, opening_assembly};
use crate::detailtags::graph_and_sides;
use crate::project::DrawingProject;
use crate::scene::ConstructionState;
use crate::schema::assembly_block_name;

/// One layer prism of one run.
pub(crate) struct LayerStrip {
    /// The run's two face entities, `faces[0]`'s first.
    pub sources: [Id; 2],
    pub provenance: ProvenanceKind,
    pub layer: String,
    /// Its run's state; a corner or jamb strip is resolved.
    pub state: ConstructionState,
    /// Triangle list, project-global mm.
    pub triangles: Vec<Point3>,
}

/// What [`layered`] adds to and removes from a synthesis result.
#[derive(Default)]
pub(crate) struct Layered {
    pub strips: Vec<LayerStrip>,
    /// `(entity, segment)` of every face segment whose surfaces the strips replace.
    pub replaced: BTreeSet<(Id, usize)>,
    /// Indices into `SynthesisResult::solids` the strips replace.
    pub dropped_solids: BTreeSet<usize>,
    /// Each face segment `(entity, segment)` of every run laid or skipped, with its run's state (the
    /// worst, when two runs share a segment).
    pub states: BTreeMap<(Id, usize), ConstructionState>,
}

impl Layered {
    /// Records `ra`'s state on `run`'s face segments and stamps it on the strips from `first` on.
    fn record(&mut self, ra: &RunAssembly, run: &WallRun, first: usize) {
        let state = match (&ra.skipped, ra.conflict.is_some()) {
            (None, false) => ConstructionState::Resolved,
            (None, true) => ConstructionState::DetailConflicted,
            (Some(why), _) if why == "conflict" => ConstructionState::DetailConflicted,
            (Some(_), _) => ConstructionState::Massing,
        };
        for f in &run.faces {
            let slot = self.states.entry((f.from.entity_id, f.from.segment_index)).or_insert(state);
            *slot = (*slot).max(state);
        }
        for strip in self.strips.iter_mut().skip(first) {
            strip.state = state;
        }
    }
}

fn sub(a: Point2, b: Point2) -> Point2 {
    Point2 { x: a.x - b.x, y: a.y - b.y }
}

fn dot(a: Point2, b: Point2) -> f64 {
    a.x * b.x + a.y * b.y
}

/// The layered replacement of `result`'s massing for every placed plan of `p` with an assembly block.
pub(crate) fn layered(p: &DrawingProject<'_>, result: &SynthesisResult) -> Layered {
    let d = p.drawing();
    let mut out = Layered::default();
    for view in p.views().filter(|v| v.kind == ViewKind::Plan && v.transform().is_some()) {
        if d.block(&assembly_block_name(view.id)).is_none() {
            continue;
        }
        plan_strips(d, p, &view, result, &mut out);
    }
    for view in p.views().filter(|v| v.kind == ViewKind::Vertical) {
        if d.block(&assembly_block_name(view.id)).is_none() {
            continue;
        }
        let Some(host) = view.host_view_id().and_then(|h| p.view(h)) else { continue };
        if host.kind == ViewKind::Plan && host.placement.is_none() {
            continue;
        }
        section_strips(d, p, &view, &host, result, &mut out);
    }
    if out.replaced.is_empty() {
        return out;
    }
    for (i, solid) in result.solids.iter().enumerate() {
        let Some(&e) = solid.entity_ids.first() else { continue };
        let Some(n) = p.entity(e).and_then(|x| x.polyline.as_ref().map(|poly| poly.segments.len())) else { continue };
        if n > 0 && (0..n).all(|k| out.replaced.contains(&(e, k))) {
            out.dropped_solids.insert(i);
        }
    }
    out
}

/// A boundary of a run's layers: its signed offset from the reference face line (positive toward
/// the centreline) and its band line, `None` for the reference itself.
struct Boundary<'a> {
    offset: f64,
    line: Option<&'a AssemblyLine>,
}

/// A straight run's reference face line as a frame: origin `a` at its start, unit `u` along it and
/// unit `n` normal to it toward the centreline.
struct Frame {
    a: Point2,
    u: Point2,
    n: Point2,
}

impl Frame {
    /// Signed offset of `q` from the reference line, positive toward the centreline.
    fn off(&self, q: Point2) -> f64 {
        dot(sub(q, self.a), self.n)
    }

    /// Distance of `q`'s foot along the reference line from `a`.
    fn along(&self, q: Point2) -> f64 {
        dot(sub(q, self.a), self.u)
    }

    fn at(&self, t: f64, h: f64) -> Point2 {
        Point2 { x: self.a.x + self.u.x * t + self.n.x * h, y: self.a.y + self.u.y * t + self.n.y * h }
    }

    fn foot(&self, q: Point2) -> Point2 {
        let h = self.off(q);
        Point2 { x: q.x - self.n.x * h, y: q.y - self.n.y * h }
    }
}

/// The frame of straight `run`'s `face` line ([`lay_bands`] at offset 0), or `None` for an arc run
/// or a degenerate face.
fn run_frame(run: &WallRun, side: &RunSides, face: FaceRef) -> Option<Frame> {
    let RunCurve::Line { from: c0, to: c1 } = run.centreline else { return None };
    let reference = lay_bands(run, side, face, &[Band { offset: 0.0, layer: String::new() }]).ok()?;
    let reference = reference.first()?;
    let (a, b) = (reference.from, reference.to);
    let len = sub(b, a).x.hypot(sub(b, a).y);
    if len <= TOLERANCE.coincidence_mm {
        return None;
    }
    let u = Point2 { x: (b.x - a.x) / len, y: (b.y - a.y) / len };
    let mid_c = Point2 { x: (c0.x + c1.x) / 2.0, y: (c0.y + c1.y) / 2.0 };
    let mut n = Point2 { x: -u.y, y: u.x };
    if dot(sub(mid_c, a), n) < 0.0 {
        n = Point2 { x: u.y, y: -u.x };
    }
    Some(Frame { a, u, n })
}

/// An arc run's `face` frame at the end nearer `node` (LAMB T570): origin `a` at the face arc's end
/// nearer `node`, unit `u` its tangent there and unit `n` the radial normal toward the centreline.
/// `None` for a straight run or a degenerate arc.
fn arc_end_frame(run: &WallRun, side: &RunSides, face: FaceRef, node: Point2) -> Option<Frame> {
    let RunCurve::Arc { radius: centre_r, .. } = run.centreline else { return None };
    let reference = lay_bands(run, side, face, &[Band { offset: 0.0, layer: String::new() }]).ok()?;
    let reference = reference.first()?;
    let arc = reference.arc?;
    let dist = |q: Point2| (q.x - node.x).hypot(q.y - node.y);
    let a = if dist(reference.from) <= dist(reference.to) { reference.from } else { reference.to };
    let r = sub(a, arc.center);
    let len = r.x.hypot(r.y);
    if len <= TOLERANCE.coincidence_mm || (centre_r - len).abs() <= TOLERANCE.coincidence_mm {
        return None;
    }
    let out = Point2 { x: r.x / len, y: r.y / len };
    let n = if centre_r < len { Point2 { x: -out.x, y: -out.y } } else { out };
    Some(Frame { a, u: Point2 { x: -out.y, y: out.x }, n })
}

/// The z range a run's massing has, with the run's face keys and the most doubtful provenance.
struct ZRange {
    bottom: f64,
    top: f64,
    provenance: ProvenanceKind,
    keys: [(Id, usize); 2],
}

/// `run`'s z range: the synthesized surfaces of its two face segments, else the solid of either
/// face's entity; `None` when that has no height.
fn run_z(run: &WallRun, result: &SynthesisResult) -> Option<ZRange> {
    let ends = [&run.faces[0].from, &run.faces[1].from];
    let keys = ends.map(|f| (f.entity_id, f.segment_index));
    let mut zs: Vec<f64> = Vec::new();
    let mut provs: Vec<ProvenanceKind> = Vec::new();
    for s in result.surfaces.iter().filter(|s| keys.contains(&(s.entity_id, s.segment_index))) {
        zs.extend(s.triangles.iter().map(|q| q.z));
        provs.push(s.provenance);
    }
    if zs.is_empty() {
        for s in result.solids.iter().filter(|s| s.entity_ids.first().is_some_and(|e| keys.iter().any(|k| k.0 == *e))) {
            zs.extend(s.faces.iter().flatten().map(|q| q.z));
            provs.push(s.provenance);
        }
    }
    let zs: Vec<f64> = zs.into_iter().filter(|z| z.is_finite()).collect();
    let (bottom, top) = (zs.iter().copied().fold(f64::INFINITY, f64::min), zs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    if top - bottom <= TOLERANCE.coincidence_mm || !(top - bottom).is_finite() {
        return None;
    }
    Some(ZRange { bottom, top, provenance: most_doubtful(&provs), keys })
}

/// Pushes the prism of plan-local loop `local` over `z` in `layer`; false when nothing was emitted.
fn push_prism(view: &ViewRef<'_>, local: &[Point2], layer: String, z: &ZRange, out: &mut Layered) -> bool {
    let Ok(global) = local.iter().map(|&q| plan_local_to_global_xy(view, q)).collect::<Result<Vec<_>, _>>() else { return false };
    let base: Vec<Point3> = global.iter().map(|g| Point3 { x: g.x, y: g.y, z: z.bottom }).collect();
    let up = Point3 { x: 0.0, y: 0.0, z: 1.0 };
    push_extrusion(&base, up, (0.0, z.top - z.bottom), z.keys.map(|k| k.0), z.provenance, layer, out)
}

/// Pushes the prism of global loop `base` along `axis` over `range` in `layer`; false when nothing
/// was emitted.
fn push_extrusion(
    base: &[Point3],
    axis: Point3,
    range: (f64, f64),
    sources: [Id; 2],
    provenance: ProvenanceKind,
    layer: String,
    out: &mut Layered,
) -> bool {
    let faces = prism_from_loop(base, axis, range.0, range.1);
    let solid = SynthesizedSolid { entity_ids: sources.to_vec(), provenance, faces, form: SolidForm::Shell, layer_id: layer.clone() };
    let triangles = solid_triangles(&solid);
    if triangles.is_empty() {
        return false;
    }
    out.strips.push(LayerStrip { sources, provenance, layer, state: ConstructionState::Resolved, triangles });
    true
}

/// `all` sorted by offset and merged within tolerance, a band line replacing the reference it
/// coincides with.
fn merge(mut all: Vec<Boundary<'_>>) -> Vec<Boundary<'_>> {
    let tol = TOLERANCE.coincidence_mm;
    all.sort_by(|x, y| x.offset.total_cmp(&y.offset));
    let mut out: Vec<Boundary<'_>> = Vec::with_capacity(all.len());
    for bd in all {
        match out.last_mut() {
            Some(last) if (bd.offset - last.offset).abs() <= tol => {
                if last.line.is_none() {
                    *last = bd;
                }
            }
            _ => out.push(bd),
        }
    }
    out
}

fn midpoint(l: &AssemblyLine) -> Point2 {
    Point2 { x: (l.from.x + l.to.x) / 2.0, y: (l.from.y + l.to.y) / 2.0 }
}

/// The layer of a pair of consecutive boundaries — the boundary farther from the face — or `None`
/// for a pair too thin or with no band line on that side.
fn pair_layer<'a>(lo: &Boundary<'a>, hi: &Boundary<'a>) -> Option<String> {
    if hi.offset - lo.offset <= TOLERANCE.coincidence_mm {
        return None;
    }
    let far = if hi.offset.abs() >= lo.offset.abs() { hi } else { lo };
    far.line.map(|l| l.layer.clone())
}

fn plan_strips(d: &Drawing, p: &DrawingProject<'_>, view: &ViewRef<'_>, result: &SynthesisResult, out: &mut Layered) {
    let Ok(runs) = assembly_lines(d, view.id) else { return };
    let (graph, sides) = graph_and_sides(p, view.id);
    let tol = TOLERANCE.coincidence_mm;
    for ra in &runs {
        let Some(run) = graph.runs.get(ra.run) else { continue };
        let first = out.strips.len();
        'lay: {
            let (None, Some(face), Some(side), true) = (&ra.skipped, ra.face, sides.runs.get(ra.run), ra.bands > 0) else { break 'lay };
            let Some(bands) = ra.lines.get(..ra.bands) else { break 'lay };
            let loops = match run.centreline {
                RunCurve::Line { .. } => straight_loops(run, side, face, bands),
                RunCurve::Arc { radius, .. } => arc_loops(run, side, face, bands, radius),
            };
            let Some(loops) = loops else { break 'lay };
            let Some(z) = run_z(run, result) else { break 'lay };
            let mut emitted = false;
            for (ring, layer) in loops {
                emitted |= push_prism(view, &ring, layer, &z, out);
            }
            let mut start = ra.bands;
            for &count in &ra.copies {
                let Some(copy) = ra.lines.get(start..start + count) else { break };
                start += count;
                if let (Some(ring), Some(head)) = (closed_loop(copy, tol), copy.first()) {
                    push_prism(view, &ring, head.layer.clone(), &z, out);
                }
            }
            if emitted {
                out.replaced.extend(z.keys);
            }
        }
        out.record(ra, run, first);
    }

    // Placed corner and jamb details (LAMB T491): after the runs' strips, replacing nothing.
    let faces: Vec<(usize, FaceRef)> = runs.iter().filter_map(|r| r.face.map(|f| (r.run, f))).collect();
    let corners = corner_assembly(d, view.id).unwrap_or_default();
    let openings = opening_assembly(d, view.id).unwrap_or_default();
    let mut groups: Vec<(&[AssemblyLine], Vec<usize>, Point2)> = Vec::new();
    for c in corners.iter().filter(|c| c.skipped.is_none()) {
        let Some(j) = graph.junctions.get(c.junction) else { continue };
        groups.push((&c.lines, j.arms.iter().map(|a| a.run).collect(), j.point));
    }
    for o in openings.iter().filter(|o| o.skipped.is_none()) {
        let Some(b) = graph.bridges.get(o.bridge) else { continue };
        if let Some(at_b) = o.end {
            // A section's head or sill (LAMB T505): one end, all its lines.
            groups.push((&o.lines, vec![if at_b { b.b.0 } else { b.a.0 }], if at_b { b.to } else { b.from }));
            continue;
        }
        if o.lines.len() % 2 != 0 {
            continue;
        }
        let (first, second) = o.lines.split_at(o.lines.len() / 2);
        groups.push((first, vec![b.a.0], b.from));
        groups.push((second, vec![b.b.0], b.to));
    }
    let ctx = DetailCtx { view, runs: &graph.runs, sides: &sides.runs, faces: &faces, result };
    for (lines, adjoining, node) in groups {
        ctx.meshes(lines, &adjoining, node, out);
    }
}

/// A section's laid straight runs off vertical (floors and roofs) and arc runs (vaults), extruded
/// along the gaze.
fn section_strips(d: &Drawing, p: &DrawingProject<'_>, view: &ViewRef<'_>, host: &ViewRef<'_>, result: &SynthesisResult, out: &mut Layered) {
    let Ok(runs) = assembly_lines(d, view.id) else { return };
    let Ok(basis) = vertical_basis(view, host) else { return };
    let (graph, sides) = graph_and_sides(p, view.id);
    let g = vertical_gaze_dir(basis.c_hat, false);
    let axis = Point3 { x: g.x, y: g.y, z: 0.0 };
    let tol = TOLERANCE.coincidence_mm;
    let sin_vertical = 1f64.to_radians().sin();
    let lift = |ring: &[Point2]| ring.iter().map(|&q| vertical_local_to_global3(view, host, q)).collect::<Result<Vec<_>, _>>().ok();
    for ra in &runs {
        let Some(run) = graph.runs.get(ra.run) else { continue };
        // Straight runs within 1° of vertical are walls, left to the plan; arc runs always lay.
        if let RunCurve::Line { from: c0, to: c1 } = run.centreline {
            let (a, b) = (vertical_local_to_uz(view, c0), vertical_local_to_uz(view, c1));
            let len = (b.u - a.u).hypot(b.z - a.z);
            if len <= tol || (b.u - a.u).abs() / len <= sin_vertical {
                continue;
            }
        }
        let first = out.strips.len();
        'lay: {
            let (None, Some(face), Some(side), true) = (&ra.skipped, ra.face, sides.runs.get(ra.run), ra.bands > 0) else { break 'lay };
            let Some(bands) = ra.lines.get(..ra.bands) else { break 'lay };
            let loops = match run.centreline {
                RunCurve::Line { .. } => straight_loops(run, side, face, bands),
                RunCurve::Arc { radius, .. } => arc_loops(run, side, face, bands, radius),
            };
            let Some(loops) = loops else { break 'lay };
            let Some(origin) = lift(&[centreline_start(run)]).and_then(|o| o.first().copied()) else { break 'lay };
            let sources = [run.faces[0].from.entity_id, run.faces[1].from.entity_id];
            let Some((range, provenance, solid)) = gaze_span(run, result, origin, axis, tol) else { break 'lay };
            let mut emitted = false;
            for (ring, layer) in loops {
                if let Some(base) = lift(&ring) {
                    emitted |= push_extrusion(&base, axis, range, sources, provenance, layer, out);
                }
            }
            let mut start = ra.bands;
            for &count in &ra.copies {
                let Some(copy) = ra.lines.get(start..start + count) else { break };
                start += count;
                if let (Some(base), Some(head)) = (closed_loop(copy, tol).and_then(|r| lift(&r)), copy.first()) {
                    push_extrusion(&base, axis, range, sources, provenance, head.layer.clone(), out);
                }
            }
            if emitted && draws_only(p, run) {
                out.dropped_solids.insert(solid);
            }
        }
        out.record(ra, run, first);
    }

    // Placed head and sill details (LAMB T548): across the host-plan opening the cut crosses.
    let faces: Vec<(usize, FaceRef)> = runs.iter().filter_map(|r| r.face.map(|f| (r.run, f))).collect();
    let ctx = DetailCtx { view, runs: &graph.runs, sides: &sides.runs, faces: &faces, result };
    let openings = opening_assembly(d, view.id).unwrap_or_default();
    let bridges: Vec<(Point2, Point2)> = if host.kind == ViewKind::Plan && openings.iter().any(|o| o.end.is_some()) {
        let to_global = |q: Point2| plan_local_to_global_xy(host, q).ok();
        graph_and_sides(p, host.id).0.bridges.iter().filter_map(|b| Some((to_global(b.from)?, to_global(b.to)?))).collect()
    } else {
        Vec::new()
    };
    // Placed corner details (LAMB T553): over the first arm's solid gaze span, replacing nothing.
    for c in corner_assembly(d, view.id).unwrap_or_default().iter().filter(|c| c.skipped.is_none()) {
        let Some(j) = graph.junctions.get(c.junction) else { continue };
        let arms: Vec<usize> = j.arms.iter().map(|a| a.run).collect();
        let spanned = arms.iter().find_map(|&i| {
            let run = graph.runs.get(i)?;
            let origin = lift(&[centreline_start(run)])?.first().copied()?;
            gaze_span(run, result, origin, axis, tol).map(|(r, k, _)| (r, k, run.faces.each_ref().map(|f| f.from.entity_id)))
        });
        let Some((range, provenance, sources)) = spanned else { continue };
        let loops = ctx.loops(&c.lines, &arms, j.point);
        let rings = if loops.first.is_some() { loops.rings } else { Vec::new() };
        for (ring, layer) in loops.strips.into_iter().map(|(_, q, l)| (q, l)).chain(rings) {
            if let Some(base) = lift(&ring) {
                push_extrusion(&base, axis, range, sources, provenance, layer, out);
            }
        }
    }
    for o in openings.iter().filter(|o| o.skipped.is_none()) {
        let (Some(at_b), Some(b)) = (o.end, graph.bridges.get(o.bridge)) else { continue };
        let i = if at_b { b.b.0 } else { b.a.0 };
        let Some(run) = graph.runs.get(i) else { continue };
        let RunCurve::Line { from: c0, to: c1 } = run.centreline else { continue };
        let Some(origin) = lift(&[c0]).and_then(|o| o.first().copied()) else { continue };
        let along = |q: Point2| (q.x - origin.x) * axis.x + (q.y - origin.y) * axis.y;
        let mean_u = (vertical_local_to_uz(view, c0).u + vertical_local_to_uz(view, c1).u) / 2.0;
        let Some(range) = bridges
            .iter()
            .filter_map(|&(f, t)| crossing_u(&basis, f, t).map(|u| ((u - mean_u).abs(), f, t)))
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, f, t)| (along(f).min(along(t)), along(f).max(along(t))))
            .filter(|r| r.1 - r.0 > tol)
        else {
            continue;
        };
        let sources = [run.faces[0].from.entity_id, run.faces[1].from.entity_id];
        let loops = ctx.loops(&o.lines, &[i], if at_b { b.to } else { b.from });
        let rings = if loops.first.is_some() { loops.rings } else { Vec::new() };
        for (ring, layer) in loops.strips.into_iter().map(|(_, q, l)| (q, l)).chain(rings) {
            if let Some(base) = lift(&ring) {
                push_extrusion(&base, axis, range, sources, ProvenanceKind::Authored, layer, out);
            }
        }
    }
}

/// The start point of `run`'s centreline (view-local).
fn centreline_start(run: &WallRun) -> Point2 {
    match run.centreline {
        RunCurve::Line { from, .. } => from,
        RunCurve::Arc { center, radius, start_angle, .. } => {
            Point2 { x: center.x + radius * start_angle.cos(), y: center.y + radius * start_angle.sin() }
        }
    }
}

/// Do `run`'s face entities draw nothing outside its thickness, so that a solid of their shape is the
/// run alone?
fn draws_only(p: &DrawingProject<'_>, run: &WallRun) -> bool {
    let half = run.width / 2.0 + TOLERANCE.coincidence_mm;
    let offset = |q: Point2| match run.centreline {
        RunCurve::Line { from, to } => {
            let (d, v) = (sub(to, from), sub(q, from));
            (d.x * v.y - d.y * v.x).abs() / d.x.hypot(d.y)
        }
        RunCurve::Arc { center, radius, .. } => (sub(q, center).x.hypot(sub(q, center).y) - radius).abs(),
    };
    run.faces.iter().all(|f| {
        p.entity(f.from.entity_id)
            .and_then(|e| e.polyline)
            .is_some_and(|poly| resolved_segments(&poly).iter().all(|seg| [0.0, 0.5, 1.0].into_iter().all(|t| offset(point_at_param(seg, t)) <= half)))
    })
}

/// The gaze range of the solid of either of `run`'s face entities, as distances along `axis` from
/// `origin`, with its provenance and index in `result.solids`; `None` without one or when it has no
/// extent along the gaze.
fn gaze_span(run: &WallRun, result: &SynthesisResult, origin: Point3, axis: Point3, tol: f64) -> Option<((f64, f64), ProvenanceKind, usize)> {
    let sources = [run.faces[0].from.entity_id, run.faces[1].from.entity_id];
    let i = result.solids.iter().position(|s| s.entity_ids.iter().any(|e| sources.contains(e)))?;
    let s = result.solids.get(i)?;
    let along = |q: &Point3| (q.x - origin.x) * axis.x + (q.y - origin.y) * axis.y;
    let v: Vec<f64> = s.faces.iter().flatten().map(along).filter(|t| t.is_finite()).collect();
    let (lo, hi) = (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    (hi - lo > tol).then_some(((lo, hi), s.provenance, i))
}

/// Where segment `f`–`t` (global XY) crosses `basis`'s cut line, as u along it; `None` when it
/// does not, or runs parallel to it.
fn crossing_u(basis: &VerticalBasis, f: Point2, t: Point2) -> Option<f64> {
    let tol = TOLERANCE.coincidence_mm;
    let perp = Point2 { x: -basis.c_hat.y, y: basis.c_hat.x };
    let (sf, st) = (dot(sub(f, basis.origin_xy), perp), dot(sub(t, basis.origin_xy), perp));
    if (sf > tol && st > tol) || (sf < -tol && st < -tol) || (sf - st).abs() <= tol {
        return None;
    }
    let k = sf / (sf - st);
    let q = Point2 { x: f.x + (t.x - f.x) * k, y: f.y + (t.y - f.y) * k };
    let u = dot(sub(q, basis.origin_xy), basis.c_hat);
    (u >= -tol && u <= basis.length_mm + tol).then_some(u)
}

/// A straight run's layer loops (plan-local) with their layers, or `None` when its frame is
/// degenerate or a band is an arc.
fn straight_loops(run: &WallRun, side: &RunSides, face: FaceRef, bands: &[AssemblyLine]) -> Option<Vec<(Vec<Point2>, String)>> {
    let fr = run_frame(run, side, face)?;
    if bands.iter().any(|l| l.arc.is_some()) {
        return None;
    }
    let mut all: Vec<Boundary<'_>> = vec![Boundary { offset: 0.0, line: None }];
    all.extend(bands.iter().map(|l| Boundary { offset: fr.off(midpoint(l)), line: Some(l) }));
    let mut out = Vec::new();
    for pair in merge(all).windows(2) {
        let [lo, hi] = pair else { continue };
        let Some(layer) = pair_layer(lo, hi) else { continue };
        let quad = match (lo.line, hi.line) {
            (Some(l), Some(h)) => vec![l.from, l.to, h.to, h.from],
            (Some(l), None) | (None, Some(l)) => vec![l.from, l.to, fr.foot(l.to), fr.foot(l.from)],
            (None, None) => continue,
        };
        out.push((quad, layer));
    }
    Some(out)
}

/// An arc line as `(center, radius, start angle, ccw sweep ≥ 0)`, direction-free.
fn arc_of(l: &AssemblyLine) -> Option<(Point2, f64, f64, f64)> {
    let a = l.arc.as_ref()?;
    let (s, e) = if a.ccw { (l.from, l.to) } else { (l.to, l.from) };
    let ang = |q: Point2| (q.y - a.center.y).atan2(q.x - a.center.x);
    let (a0, a1) = (ang(s), ang(e));
    Some((a.center, a.radius, a0, (a1 - a0).rem_euclid(std::f64::consts::TAU)))
}

/// An arc run's layer loops (plan-local) with their layers: each pair of consecutive concentric
/// boundaries gives the ring between them over the overlap of their angular spans. `None` when a
/// band is straight or the reference face is not an arc.
fn arc_loops(run: &WallRun, side: &RunSides, face: FaceRef, bands: &[AssemblyLine], centre_r: f64) -> Option<Vec<(Vec<Point2>, String)>> {
    use crate::asmview::{GHOST_MIN_SEGMENTS, GHOST_SEGMENTS_PER_TURN};
    use std::f64::consts::{PI, TAU};
    let reference = lay_bands(run, side, face, &[Band { offset: 0.0, layer: String::new() }]).ok()?;
    let (rc, rr, ra0, rsw) = arc_of(reference.first()?)?;
    if bands.iter().any(|l| l.arc.is_none()) {
        return None;
    }
    let toward = if centre_r >= rr { 1.0 } else { -1.0 };
    let mut all: Vec<Boundary<'_>> = vec![Boundary { offset: 0.0, line: None }];
    all.extend(bands.iter().filter_map(|l| arc_of(l).map(|(_, r, ..)| Boundary { offset: (r - rr) * toward, line: Some(l) })));
    // A boundary's (center, radius, start relative to the reference start, sweep).
    let geom = |b: &Boundary<'_>| -> Option<(Point2, f64, f64, f64)> {
        match b.line {
            None => Some((rc, rr, 0.0, rsw)),
            Some(l) => {
                let (c, r, a0, sw) = arc_of(l)?;
                Some((c, r, (a0 - ra0 + PI).rem_euclid(TAU) - PI, sw))
            }
        }
    };
    let tol = TOLERANCE.coincidence_mm;
    let mut out = Vec::new();
    for pair in merge(all).windows(2) {
        let [lo, hi] = pair else { continue };
        let Some(layer) = pair_layer(lo, hi) else { continue };
        let (Some(g0), Some(g1)) = (geom(lo), geom(hi)) else { continue };
        let (t0, t1) = (g0.2.max(g1.2), (g0.2 + g0.3).min(g1.2 + g1.3));
        if (t1 - t0) * g0.1.max(g1.1) <= tol {
            continue;
        }
        let n = (((t1 - t0) / TAU * GHOST_SEGMENTS_PER_TURN).ceil() as usize).max(GHOST_MIN_SEGMENTS);
        let pts = |(c, r, ..): (Point2, f64, f64, f64)| -> Vec<Point2> {
            (0..=n)
                .map(|i| {
                    let t = ra0 + t0 + (t1 - t0) * i as f64 / n as f64;
                    Point2 { x: c.x + r * t.cos(), y: c.y + r * t.sin() }
                })
                .collect()
        };
        let (outer, inner) = if g0.1 >= g1.1 { (g0, g1) } else { (g1, g0) };
        let mut ring = pts(outer);
        ring.extend(pts(inner).into_iter().rev());
        out.push((ring, layer));
    }
    Some(out)
}

/// What placing one corner or jamb detail's meshes reads.
struct DetailCtx<'a> {
    view: &'a ViewRef<'a>,
    runs: &'a [WallRun],
    sides: &'a [RunSides],
    /// Each laid run's reference face, by run index.
    faces: &'a [(usize, FaceRef)],
    result: &'a SynthesisResult,
}

/// One placed detail's meshes as local loops: strips, each with the adjoining run it lies along, and
/// prisms of closed chains, which take the first adjoining run with a frame (`first`).
struct DetailLoops {
    strips: Vec<(usize, Vec<Point2>, String)>,
    rings: Vec<(Vec<Point2>, String)>,
    first: Option<usize>,
}

impl DetailCtx<'_> {
    /// One placed detail's loops: per `adjoining` run, `lines` parallel to its reference face — an
    /// arc run's taken as its tangent at the end nearer `node` ([`arc_end_frame`]) — as strips over
    /// the overlap of consecutive boundaries; then each closed chain of `lines`. A closed chain's
    /// lines are not strip boundaries.
    fn loops(&self, lines: &[AssemblyLine], adjoining: &[usize], node: Point2) -> DetailLoops {
        let tol = TOLERANCE.coincidence_mm;
        let sin_tol = TOLERANCE.angle_deg.to_radians().sin();
        let near = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) <= tol;
        let mut out = DetailLoops { strips: Vec::new(), rings: Vec::new(), first: None };
        let mut in_ring = vec![false; lines.len()];
        let mut start = 0;
        for k in 1..=lines.len() {
            let (Some(prev), Some(head)) = (lines.get(k - 1), lines.get(start)) else { break };
            if !near(prev.to, head.from) && lines.get(k).is_some_and(|l| near(l.from, prev.to)) {
                continue;
            }
            if let Some(ring) = lines.get(start..k).and_then(|chain| closed_loop(chain, tol)) {
                out.rings.push((ring, head.layer.clone()));
                in_ring.iter_mut().take(k).skip(start).for_each(|f| *f = true);
            }
            start = k;
        }
        for &i in adjoining {
            let (Some(run), Some(side)) = (self.runs.get(i), self.sides.get(i)) else { continue };
            let Some(&(_, face)) = self.faces.iter().find(|f| f.0 == i) else { continue };
            let Some(fr) = run_frame(run, side, face).or_else(|| arc_end_frame(run, side, face, node)) else { continue };
            let parallel = |l: &AssemblyLine| {
                let v = sub(l.to, l.from);
                let len = v.x.hypot(v.y);
                l.arc.is_none() && len > tol && (dot(v, fr.n) / len).abs() <= sin_tol
            };
            let mut all: Vec<Boundary<'_>> = vec![Boundary { offset: 0.0, line: None }];
            all.extend(
                lines.iter().zip(&in_ring).filter(|(l, r)| !**r && parallel(l)).map(|(l, _)| Boundary { offset: fr.off(midpoint(l)), line: Some(l) }),
            );
            let extent = |l: &AssemblyLine| {
                let (s, e) = (fr.along(l.from), fr.along(l.to));
                (s.min(e), s.max(e))
            };
            for pair in merge(all).windows(2) {
                let [lo, hi] = pair else { continue };
                let Some(layer) = pair_layer(lo, hi) else { continue };
                let (t0, t1) = match (lo.line, hi.line) {
                    (Some(l), Some(h)) => {
                        let (x, y) = (extent(l), extent(h));
                        (x.0.max(y.0), x.1.min(y.1))
                    }
                    (Some(l), None) | (None, Some(l)) => extent(l),
                    (None, None) => continue,
                };
                if t1 - t0 <= tol {
                    continue;
                }
                let quad = vec![fr.at(t0, lo.offset), fr.at(t1, lo.offset), fr.at(t1, hi.offset), fr.at(t0, hi.offset)];
                out.strips.push((i, quad, layer));
            }
            out.first.get_or_insert(i);
        }
        out
    }

    /// One placed detail's meshes in a plan: [`Self::loops`] over the `adjoining` runs with a z
    /// range, each strip over its run's z range and each closed chain over the first's.
    fn meshes(&self, lines: &[AssemblyLine], adjoining: &[usize], node: Point2, out: &mut Layered) {
        let with_z: Vec<usize> = adjoining.iter().copied().filter(|&i| self.runs.get(i).and_then(|r| run_z(r, self.result)).is_some()).collect();
        let loops = self.loops(lines, &with_z, node);
        let z_of = |i: usize| self.runs.get(i).and_then(|r| run_z(r, self.result));
        for (i, quad, layer) in loops.strips {
            if let Some(z) = z_of(i) {
                push_prism(self.view, &quad, layer, &z, out);
            }
        }
        let Some(z) = loops.first.and_then(z_of) else { return };
        for (ring, layer) in loops.rings {
            push_prism(self.view, &ring, layer, &z, out);
        }
    }
}

/// `lines` chained end to start into one closed loop of at least three distinct points (the closing
/// point not repeated), or `None` when they do not close or include an arc.
fn closed_loop(lines: &[AssemblyLine], tol: f64) -> Option<Vec<Point2>> {
    let near = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) <= tol;
    let first = lines.first()?;
    let mut ring = vec![first.from];
    let mut end = first.from;
    for l in lines {
        if l.arc.is_some() || !near(l.from, end) {
            return None;
        }
        if !near(l.to, l.from) {
            ring.push(l.to);
        }
        end = l.to;
    }
    if !near(end, first.from) {
        return None;
    }
    ring.pop();
    let mut distinct: Vec<Point2> = Vec::new();
    for q in &ring {
        if !distinct.iter().any(|d| near(*d, *q)) {
            distinct.push(*q);
        }
    }
    (distinct.len() >= 3).then_some(ring)
}

#[cfg(test)]
pub(crate) mod tests {
    use cadcraft_doc::Handle;
    use cadcraft_engine::Session;
    use serde_json::json;

    use crate::assembly::tests::room;
    use crate::scene::{ConstructionState, SceneMeshKind, pick, scene};
    use lamb_core::derivation::read::ProjectRead;
    use lamb_core::model::Id;

    type R = Result<(), Box<dyn std::error::Error>>;
    type T<X> = Result<X, Box<dyn std::error::Error>>;

    fn placed(tagged: bool) -> T<(Session, Id)> {
        let (mut s, plan) = room("exterior_face", tagged)?;
        place(&mut s, plan)?;
        Ok((s, plan))
    }

    pub(crate) fn plines(s: &Session, plan: Id) -> T<Vec<Handle>> {
        let d = s.doc()?;
        let b = d.block(&crate::schema::view_block_name(plan)).ok_or("no view block")?;
        Ok(b.entities.iter().filter(|e| matches!(e.kind, cadcraft_doc::EntityKind::LwPolyline(_))).map(|e| e.handle).collect())
    }

    #[test]
    fn a_laid_room_shows_as_three_layer_prisms_per_run_replacing_its_solids() -> R {
        let (mut s, plan) = placed(true)?;
        let before = scene(s.doc()?)?;
        let solids: Vec<_> = before.meshes.iter().filter(|m| m.kind == SceneMeshKind::Solid).collect();
        assert_eq!(solids.len(), 1, "the two room plines derive one wall-ring solid (even/odd nesting)");
        let zr = |ms: &[&crate::scene::SceneMesh], sc: &crate::scene::Scene| {
            let z = ms.iter().flat_map(|m| m.positions.iter()).map(|p| sc.origin[2] + f64::from(p[2]));
            (z.clone().fold(f64::INFINITY, f64::min), z.fold(f64::NEG_INFINITY, f64::max))
        };
        let (zlo, zhi) = zr(&solids, &before);

        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let sc = scene(s.doc()?)?;
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        assert_eq!(layers.len(), 12, "3 per run");
        for run in layers.chunks(3) {
            assert_eq!(run.iter().map(|m| m.layer.as_str()).collect::<Vec<_>>(), ["CLAD", "GYP", "GYP"]);
        }
        assert!(sc.meshes.iter().all(|m| m.kind != SceneMeshKind::Solid), "the plines' solids are replaced");
        let faces = plines(&s, plan)?;
        assert!(layers.iter().all(|m| m.sources.len() == 2 && m.sources.iter().all(|h| faces.contains(h)) && m.segment_index.is_none()));

        // The bottom run's CLAD: plan y −20..0, over the solids' z range.
        let y = |m: &crate::scene::SceneMesh| {
            let ys = m.positions.iter().map(|p| sc.origin[1] + f64::from(p[1]));
            (ys.clone().fold(f64::INFINITY, f64::min), ys.fold(f64::NEG_INFINITY, f64::max))
        };
        let clad = layers.iter().find(|m| m.layer == "CLAD" && y(m).1 < 1.0).ok_or("no bottom CLAD")?;
        let (ylo, yhi) = y(clad);
        assert!((ylo + 20.0).abs() < 0.01 && yhi.abs() < 0.01, "{ylo}..{yhi}");
        let (lo, hi) = zr(&[*clad], &sc);
        assert!((lo - zlo).abs() < 0.01 && (hi - zhi).abs() < 0.01, "{lo}..{hi} vs {zlo}..{zhi}");
        let gyp: Vec<_> = layers.iter().filter(|m| m.layer == "GYP" && y(m).0 > -1.0 && y(m).1 < 250.0).map(|m| y(m)).collect();
        assert_eq!(gyp.len(), 2);
        assert!(gyp.iter().any(|g| g.0.abs() < 0.01 && (g.1 - 50.0).abs() < 0.01), "{gyp:?}");
        assert!(gyp.iter().any(|g| (g.0 - 50.0).abs() < 0.01 && (g.1 - 200.0).abs() < 0.01), "{gyp:?}");

        // A ray straight down onto the bottom CLAD names the run's face handles.
        let hit = pick(&sc, [2500.0, -10.0, 100_000.0], [0.0, 0.0, -1.0]).ok_or("missed")?;
        let mesh = &sc.meshes[hit.mesh];
        assert_eq!(mesh.kind, SceneMeshKind::Layer);
        assert_eq!(mesh.layer, "CLAD");
        let mut got = hit.sources.clone();
        got.sort_by_key(|h| h.0);
        let mut want = faces.clone();
        want.sort_by_key(|h| h.0);
        assert_eq!(got, want);
        Ok(())
    }

    #[test]
    fn no_assembly_block_or_no_tag_leaves_the_scene_unchanged() -> R {
        let (s, _) = placed(true)?;
        let sc = scene(s.doc()?)?;
        assert!(sc.meshes.iter().all(|m| m.kind != SceneMeshKind::Layer));
        let synth = lamb_core::derivation::synthesis::synthesize(&crate::project::DrawingProject::new(s.doc()?)?)?;
        assert_eq!(sc.meshes.len(), synth.surfaces.len() + synth.solids.len());

        assert!(sc.meshes.iter().all(|m| m.construction.is_none()), "no assembly block, no construction state");

        let (mut s, plan) = placed(false)?;
        let before = scene(s.doc()?)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let mut after = scene(s.doc()?)?;
        assert!(after.meshes.iter().all(|m| m.kind != SceneMeshKind::Layer));
        // Every run untyped: all of it is massing still to detail.
        assert!(after.meshes.iter().all(|m| m.construction == Some(ConstructionState::Massing)));
        after.meshes.iter_mut().for_each(|m| m.construction = None);
        assert_eq!(before, after);
        Ok(())
    }

    fn states(sc: &crate::scene::Scene, kind: SceneMeshKind) -> Vec<Option<ConstructionState>> {
        sc.meshes.iter().filter(|m| m.kind == kind).map(|m| m.construction).collect()
    }

    #[test]
    fn a_fully_laid_room_is_resolved_with_no_massing_left() -> R {
        let (mut s, plan) = placed(true)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let sc = scene(s.doc()?)?;
        let layers = states(&sc, SceneMeshKind::Layer);
        assert_eq!(layers.len(), 12);
        assert!(layers.iter().all(|st| *st == Some(ConstructionState::Resolved)), "{layers:?}");
        assert!(sc.meshes.iter().all(|m| m.kind == SceneMeshKind::Layer), "no massing left");
        Ok(())
    }

    #[test]
    fn an_untyped_run_leaves_its_room_massing_partly_layered() -> R {
        // The top wall 300 thick, a class of its own with no tag: untyped.
        let (mut s, plan) = crate::assembly::tests::room("exterior_face", true)?;
        let old: Vec<String> = plines(&s, plan)?.iter().map(|h| h.hex()).collect();
        s.execute("erase", &json!({ "handles": old }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3700], [200, 3700]], "closed": true }))?;
        place(&mut s, plan)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let skipped: Vec<_> = crate::assembly::assembly_lines(s.doc()?, plan)?.into_iter().filter_map(|r| r.skipped).collect();
        assert_eq!(skipped, ["untyped"]);
        let sc = scene(s.doc()?)?;
        let layers = states(&sc, SceneMeshKind::Layer);
        assert_eq!(layers.len(), 9, "three laid runs");
        assert!(layers.iter().all(|st| *st == Some(ConstructionState::Resolved)), "{layers:?}");
        let solids = states(&sc, SceneMeshKind::Solid);
        assert_eq!(solids, [Some(ConstructionState::Massing)], "the plines' wall ring survives partly layered");
        assert!(states(&sc, SceneMeshKind::Surface).iter().all(|st| *st == Some(ConstructionState::Massing)));
        Ok(())
    }

    #[test]
    fn conflicting_details_and_width_conflicts_are_detail_conflicted() -> R {
        // A second detail D2 tagged on the bottom run beside D1: that run is skipped as "conflict",
        // and with two details in the class the rest are untyped.
        let (mut s, plan) = crate::assembly::tests::room("exterior_face", true)?;
        let d2 = Id(s.execute("newdetail", &json!({ "name": "D2" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d2.0 }))?;
        let r = drawn(&mut s, "line", json!({ "points": [[0, 0], [1000, 0]] }))?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        drawn(&mut s, "line", json!({ "points": [[0, 200], [1000, 200]] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": d2.0, "tip": {"x": 1000.0, "y": 0.0}, "bubble": {"x": 500.0, "y": -1000.0} }))?;
        place(&mut s, plan)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let mut skipped: Vec<_> = crate::assembly::assembly_lines(s.doc()?, plan)?.into_iter().filter_map(|r| r.skipped).collect();
        skipped.sort();
        assert_eq!(skipped, ["conflict", "untyped", "untyped", "untyped"]);
        let sc = scene(s.doc()?)?;
        assert!(states(&sc, SceneMeshKind::Layer).is_empty());
        assert_eq!(states(&sc, SceneMeshKind::Solid), [Some(ConstructionState::DetailConflicted)]);

        // A 210 wall under a 200 detail: every run laid with a width conflict.
        let (mut s, plan) = crate::assembly::tests::room_with("exterior_face", true, 210.0)?;
        place(&mut s, plan)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert!(crate::assembly::assembly_lines(s.doc()?, plan)?.iter().all(|r| r.skipped.is_none() && r.conflict.is_some()));
        let sc = scene(s.doc()?)?;
        let layers = states(&sc, SceneMeshKind::Layer);
        assert_eq!(layers.len(), 12);
        assert!(layers.iter().all(|st| *st == Some(ConstructionState::DetailConflicted)), "{layers:?}");
        Ok(())
    }

    fn handles(s: &Session) -> T<std::collections::HashSet<Handle>> {
        let d = s.doc()?;
        Ok(d.model.iter().map(|e| e.handle).chain(d.blocks.values().flat_map(|b| b.entities.iter().map(|e| e.handle))).collect())
    }

    fn drawn(s: &mut Session, cmd: &str, p: serde_json::Value) -> T<Handle> {
        let before = handles(s)?;
        s.execute(cmd, &p)?;
        Ok(handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("nothing drawn")?)
    }

    /// [`placed`] (tagged) with a STUD repeat in detail D1 at a 400 mm pitch — the closed stud
    /// outline, or with `open` a single stud line — then ASSEMBLYPLAN.
    fn studded(open: bool) -> T<(Session, Id)> {
        let (mut s, plan) = placed(true)?;
        add_studs(&mut s, plan, open)?;
        Ok((s, plan))
    }

    /// Adds [`studded`]'s STUD repeat to `plan`'s detail D1, then runs ASSEMBLYPLAN.
    fn add_studs(s: &mut Session, plan: Id, open: bool) -> R {
        let detail = {
            let p = crate::project::DrawingProject::new(s.doc()?)?;
            p.views().find(|v| v.kind == lamb_core::derivation::read::ViewKind::Detail).ok_or("no detail")?.id
        };
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let stud = if open {
            drawn(s, "line", json!({ "points": [[100, 50], [100, 200]] }))?
        } else {
            drawn(s, "pline", json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?
        };
        let pitch = drawn(s, "dimaligned", json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    fn range(sc: &crate::scene::Scene, m: &crate::scene::SceneMesh, axis: usize) -> (f64, f64) {
        let v = m.positions.iter().map(|p| sc.origin[axis] + f64::from(p[axis]));
        (v.clone().fold(f64::INFINITY, f64::min), v.fold(f64::NEG_INFINITY, f64::max))
    }

    #[test]
    fn each_closed_stud_copy_becomes_a_prism_over_the_strips_z_range() -> R {
        let (s, plan) = studded(false)?;
        let d = s.doc()?;
        let copies: usize = crate::assembly::assembly_lines(d, plan)?.iter().map(|r| r.copies.len()).sum();
        assert!(copies >= 4, "{copies} copies");
        let sc = scene(d)?;
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        let studs: Vec<_> = layers.iter().filter(|m| m.layer == "STUD").collect();
        assert_eq!(studs.len(), copies, "one mesh per copy");
        let faces = plines(&s, plan)?;
        assert!(studs.iter().all(|m| m.sources.len() == 2 && m.sources.iter().all(|h| faces.contains(h))));

        // The strips are T487's, unchanged.
        let (mut plain, plain_plan) = placed(true)?;
        plain.execute("assemblyplan", &json!({ "viewId": plain_plan.0 }))?;
        let base = scene(plain.doc()?)?;
        let strips: Vec<_> = layers.iter().filter(|m| m.layer != "STUD").collect();
        let want: Vec<_> = base.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        assert_eq!(strips.len(), want.len());
        let clad = strips.iter().find(|m| m.layer == "CLAD").ok_or("no CLAD")?;
        let (zlo, zhi) = range(&sc, clad, 2);
        for (a, b) in strips.iter().zip(&want) {
            assert_eq!(a.layer, b.layer);
            for k in 0..3 {
                let (x, y) = (range(&sc, a, k), range(&base, b, k));
                assert!((x.0 - y.0).abs() < 0.01 && (x.1 - y.1).abs() < 0.01, "{x:?} vs {y:?}");
            }
        }

        // The bottom run's studs: 38 mm along x, plan y 50..200, over the strips' z range.
        let bottom: Vec<_> = studs.iter().filter(|m| range(&sc, m, 1).1 < 250.0).collect();
        assert!(!bottom.is_empty());
        let first = bottom.iter().min_by(|a, b| range(&sc, a, 0).0.total_cmp(&range(&sc, b, 0).0)).ok_or("no stud")?;
        let (xlo, xhi) = range(&sc, first, 0);
        let (ylo, yhi) = range(&sc, first, 1);
        let (lo, hi) = range(&sc, first, 2);
        assert!((xhi - xlo - 38.0).abs() < 0.01, "{xlo}..{xhi}");
        assert!((ylo - 50.0).abs() < 0.01 && (yhi - 200.0).abs() < 0.01, "{ylo}..{yhi}");
        assert!((lo - zlo).abs() < 0.01 && (hi - zhi).abs() < 0.01, "{lo}..{hi} vs {zlo}..{zhi}");
        Ok(())
    }

    #[test]
    fn a_repeat_of_one_open_line_adds_no_mesh() -> R {
        let (s, plan) = studded(true)?;
        let d = s.doc()?;
        assert!(crate::assembly::assembly_lines(d, plan)?.iter().any(|r| !r.copies.is_empty()), "copies laid");
        let sc = scene(d)?;
        assert!(sc.meshes.iter().all(|m| m.layer != "STUD"));
        assert_eq!(sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).count(), 12);
        Ok(())
    }

    /// Places `plan` on a new level L1 at the origin, unless a section drawn in it already placed it
    /// (LAMB T507).
    /// Places `plan` on a level at 0 under an empty plan at 2700, which gives its walls their height.
    fn place(s: &mut Session, plan: Id) -> R {
        if crate::schema::read_document(s.doc()?)?.views.iter().any(|v| v.id() == plan && v.placement().is_some()) {
            return Ok(());
        }
        let level = Id(s.execute("level", &json!({ "mode": "create", "name": "L1", "floorElevationMm": 0 }))?["levelId"].as_u64().ok_or("no id")?);
        let t = json!({ "originX": 0.0, "originY": 0.0, "rotation": 0.0 });
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level.0, "cutElevation": 1200, "transform": t }))?;
        s.execute("newoffsetplan", &json!({ "mode": "height", "fromViewId": plan.0, "floorElevationMm": 2700 }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    /// [`placed`] (tagged) with [`corner_detail`](crate::assembly::tests::corner_detail) at every
    /// corner — with `post`, plus a closed `POST` pline (−300,50)…(−200,150) in it — then ASSEMBLYPLAN.
    fn cornered(post: bool) -> T<(Session, Id)> {
        let (mut s, plan) = placed(true)?;
        let cd = crate::assembly::tests::corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        if post {
            s.execute("editview", &json!({ "viewId": cd.0 }))?;
            s.execute("layer.new", &json!({ "name": "POST", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[-300, 50], [-200, 50], [-200, 150], [-300, 150]], "closed": true }))?;
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
        }
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    #[test]
    fn each_placed_corner_fills_its_band_over_the_arm_z_range() -> R {
        let (s, _) = cornered(false)?;
        let sc = scene(s.doc()?)?;
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        let crn: Vec<_> = layers.iter().filter(|m| m.layer.starts_with("CRN")).collect();
        assert_eq!(crn.len(), 4, "{:?}", crn.iter().map(|m| &m.layer).collect::<Vec<_>>());
        assert!(crn.iter().all(|m| m.layer == "CRN-B"));
        let clad = layers.iter().find(|m| m.layer == "CLAD").ok_or("no CLAD")?;
        let (zlo, zhi) = range(&sc, clad, 2);
        for m in &crn {
            let (x, y, z) = (range(&sc, m, 0), range(&sc, m, 1), range(&sc, m, 2));
            let (w, h) = (x.1 - x.0, y.1 - y.0);
            assert!((w - 1000.0).abs() < 0.01 && (h - 200.0).abs() < 0.01 || (w - 200.0).abs() < 0.01 && (h - 1000.0).abs() < 0.01, "{x:?} {y:?}");
            // Spans face to offset 200: one side on the outer face of the box.
            let on_face = |r: (f64, f64), hi: f64| r.0.abs() < 0.01 || (r.1 - hi).abs() < 0.01;
            if h < w {
                assert!(on_face(y, 4000.0), "{y:?}")
            } else {
                assert!(on_face(x, 5000.0), "{x:?}")
            }
            assert!((z.0 - zlo).abs() < 0.01 && (z.1 - zhi).abs() < 0.01, "{z:?} vs {zlo}..{zhi}");
            assert_eq!(m.sources.len(), 2);
        }

        // The run strips are the uncornered room's, trimmed: same count and layers.
        let (mut plain, plain_plan) = placed(true)?;
        plain.execute("assemblyplan", &json!({ "viewId": plain_plan.0 }))?;
        let base = scene(plain.doc()?)?;
        let want: Vec<_> = base.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).map(|m| m.layer.clone()).collect();
        let got: Vec<_> = layers.iter().filter(|m| !m.layer.starts_with("CRN")).map(|m| m.layer.clone()).collect();
        assert_eq!(got, want);
        let total = |sc: &crate::scene::Scene| -> f64 {
            sc.meshes
                .iter()
                .filter(|m| m.kind == SceneMeshKind::Layer && !m.layer.starts_with("CRN"))
                .map(|m| range(sc, m, 0).1 - range(sc, m, 0).0 + range(sc, m, 1).1 - range(sc, m, 1).0)
                .sum()
        };
        assert!(total(&sc) < total(&base) - 1.0, "the corners trim the run strips");
        Ok(())
    }

    #[test]
    fn a_closed_chain_in_a_corner_detail_is_one_prism_per_corner() -> R {
        let (s, _) = cornered(true)?;
        let sc = scene(s.doc()?)?;
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        let posts: Vec<_> = layers.iter().filter(|m| m.layer == "POST").collect();
        assert_eq!(posts.len(), 4);
        for m in &posts {
            let (x, y) = (range(&sc, m, 0), range(&sc, m, 1));
            assert!((x.1 - x.0 - 100.0).abs() < 0.01 && (y.1 - y.0 - 100.0).abs() < 0.01, "{x:?} {y:?}");
        }
        assert_eq!(layers.iter().filter(|m| m.layer == "CRN-B").count(), 4, "the post bounds no strip");
        Ok(())
    }

    #[test]
    fn a_jamb_detail_fills_both_jambs() -> R {
        let layered_of = |tag: bool| -> T<crate::scene::Scene> {
            let (mut s, plan) = crate::assembly::tests::window_room(false, tag)?;
            place(&mut s, plan)?;
            s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
            Ok(scene(s.doc()?)?)
        };
        let (base, sc) = (layered_of(false)?, layered_of(true)?);
        let count = |sc: &crate::scene::Scene| sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).count();
        assert_eq!(count(&sc), count(&base) + 2, "one GYP strip per jamb");
        // Each jamb's GYP band: 50 along the bottom wall beside the gap, face (y 0) to 200.
        let jambs: Vec<_> = sc
            .meshes
            .iter()
            .filter(|m| m.kind == SceneMeshKind::Layer && m.layer == "GYP")
            .map(|m| (range(&sc, m, 0), range(&sc, m, 1)))
            .filter(|(x, y)| (x.1 - x.0 - 50.0).abs() < 0.01 && y.0.abs() < 0.01 && (y.1 - 200.0).abs() < 0.01)
            .collect();
        assert_eq!(jambs.len(), 2, "{jambs:?}");
        assert!(jambs.iter().any(|(x, _)| (x.1 - 2000.0).abs() < 0.01), "{jambs:?}");
        assert!(jambs.iter().any(|(x, _)| (x.0 - 3000.0).abs() < 0.01), "{jambs:?}");
        Ok(())
    }

    /// [`d_room`](crate::assembly::tests::d_room) placed, its two plines redrawn clockwise when
    /// `cw`, with [`add_studs`]'s closed STUD repeat when `studs`, then ASSEMBLYPLAN.
    fn arc_room(cw: bool, studs: bool) -> T<(Session, Id)> {
        let (mut s, plan) = crate::assembly::tests::d_room()?;
        if cw {
            let old: Vec<String> = plines(&s, plan)?.iter().map(|h| h.hex()).collect();
            s.execute("erase", &json!({ "handles": old }))?;
            s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
            let v = |x: f64, y: f64, bulge: f64| json!({ "p": [x, y], "bulge": bulge });
            for (lo, hi, x0) in [(0.0, 2200.0, 0.0), (200.0, 2000.0, 200.0)] {
                let vs = [v(x0, hi, 0.0), v(3000.0, hi, -1.0), v(3000.0, lo, 0.0), v(x0, lo, 0.0)];
                s.execute("pline", &json!({ "vertices": vs, "closed": true }))?;
            }
        }
        place(&mut s, plan)?;
        if studs {
            add_studs(&mut s, plan, false)?;
        } else {
            s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        }
        Ok((s, plan))
    }

    /// The scene's Layer meshes on the arc run (every vertex at x ≥ 3000, some past 3100).
    fn arc_meshes(sc: &crate::scene::Scene) -> Vec<&crate::scene::SceneMesh> {
        sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer && range(sc, m, 0).0 > 2999.99 && range(sc, m, 0).1 > 3100.0).collect()
    }

    /// `m`'s vertex radii about the arc's centre (3000, 1100): (min, max).
    fn radii(sc: &crate::scene::Scene, m: &crate::scene::SceneMesh) -> (f64, f64) {
        let r = m.positions.iter().map(|p| (sc.origin[0] + f64::from(p[0]) - 3000.0).hypot(sc.origin[1] + f64::from(p[1]) - 1100.0));
        (r.clone().fold(f64::INFINITY, f64::min), r.fold(f64::NEG_INFINITY, f64::max))
    }

    #[test]
    fn a_laid_arc_run_shows_as_curved_layer_slabs_at_the_band_radii() -> R {
        let (s, _) = arc_room(false, false)?;
        let sc = scene(s.doc()?)?;
        let arcs = arc_meshes(&sc);
        let mut got: Vec<(String, f64, f64)> = arcs.iter().map(|m| (m.layer.clone(), radii(&sc, m).0, radii(&sc, m).1)).collect();
        got.sort_by(|a, b| a.1.total_cmp(&b.1));
        assert_eq!(got.len(), 3, "{got:?}");
        // Reference (exterior) face r 1100; CLAD −20 outward, GYP 50 and 200 toward the centre.
        let want = [("GYP", 900.0, 1050.0), ("GYP", 1050.0, 1100.0), ("CLAD", 1100.0, 1120.0)];
        for ((l, lo, hi), (wl, wlo, whi)) in got.iter().zip(want) {
            assert_eq!(l, wl);
            assert!((lo - wlo).abs() < 0.05 && (hi - whi).abs() < 0.05, "{got:?}");
        }
        // Smooth: a semicircle sampled at 32 segments per arc, so 33 points per side.
        let clad = arcs.iter().find(|m| m.layer == "CLAD").ok_or("no CLAD")?;
        let distinct: std::collections::BTreeSet<_> =
            clad.positions.iter().map(|p| ((p[0] * 10.0).round() as i64, (p[1] * 10.0).round() as i64)).collect();
        assert_eq!(distinct.len(), 66, "two arcs of 33 points");
        // Every run is layered, so both plines' solids — arc segment included — are replaced.
        assert!(sc.meshes.iter().all(|m| m.kind != SceneMeshKind::Solid));
        assert_eq!(sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).count(), 12);
        Ok(())
    }

    #[test]
    fn an_arc_end_frame_is_the_face_tangent_at_the_end_nearer_the_node() -> R {
        use super::{FaceRef, Point2, RunCurve, arc_end_frame, graph_and_sides, run_frame};
        let (s, plan) = crate::assembly::tests::d_room()?;
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let (graph, sides) = graph_and_sides(&p, plan);
        let i = graph.runs.iter().position(|r| matches!(r.centreline, RunCurve::Arc { .. })).ok_or("no arc run")?;
        let (run, side) = (&graph.runs[i], &sides.runs[i]);
        let (c, centre_r) = (Point2 { x: 3000.0, y: 1100.0 }, 1000.0);
        let r = |q: Point2| (q.x - c.x).hypot(q.y - c.y);
        let mut radii = Vec::new();
        for face in [FaceRef::Exterior, FaceRef::Interior] {
            for (node, top) in [(Point2 { x: 3000.0, y: -5.0 }, false), (Point2 { x: 2990.0, y: 2210.0 }, true)] {
                let fr = arc_end_frame(run, side, face, node).ok_or("no frame")?;
                let ra = r(fr.a);
                assert!((ra - 1100.0).abs() < 0.01 || (ra - 900.0).abs() < 0.01, "{ra}");
                assert!((fr.a.x - 3000.0).abs() < 0.01 && (fr.a.y > 1100.0) == top, "the end nearer the node: {:?}", (fr.a.x, fr.a.y));
                // u: unit, perpendicular to the radius at a; n: unit radial, toward the centreline.
                let rad = Point2 { x: (fr.a.x - c.x) / ra, y: (fr.a.y - c.y) / ra };
                assert!((fr.u.x.hypot(fr.u.y) - 1.0).abs() < 1e-9 && (fr.u.x * rad.x + fr.u.y * rad.y).abs() < 1e-9);
                assert!((fr.n.x.hypot(fr.n.y) - 1.0).abs() < 1e-9 && (fr.n.x * rad.y - fr.n.y * rad.x).abs() < 1e-9);
                let step = r(fr.at(0.0, 10.0));
                assert!((step - centre_r).abs() < (ra - centre_r).abs(), "{face:?}: n leads toward the centreline");
                radii.push(ra.round());
            }
        }
        radii.sort_by(f64::total_cmp);
        assert_eq!(radii, [900.0, 900.0, 1100.0, 1100.0], "outer and inner faces both framed");
        // A straight run has no arc frame (run_frame takes it), and an arc run has no run_frame.
        let j = graph.runs.iter().position(|r| matches!(r.centreline, RunCurve::Line { .. })).ok_or("no line run")?;
        assert!(arc_end_frame(&graph.runs[j], &sides.runs[j], FaceRef::Exterior, Point2 { x: 0.0, y: 0.0 }).is_none());
        assert!(run_frame(run, side, FaceRef::Exterior).is_none());
        Ok(())
    }

    #[test]
    fn a_corner_at_an_arc_arm_lays_strips_along_its_tangent_at_the_corner() -> R {
        let (mut s, plan) = crate::assembly::tests::angled_arc_room()?;
        crate::assembly::tests::corner_detail(&mut s, plan, "exterior_face", false, (3000.0, 0.0))?;
        place(&mut s, plan)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let sc = scene(s.doc()?)?;
        // The arc run's outer (reference) face: centre (cx, 1100), radius 2200; the run, and so its
        // face arc, ends at y 2090 by the top junction. The top corner sits in the arc arm's frame (its
        // CRN-B parallel to that tangent); the bottom one sits in the straight arm's, with no line
        // parallel to the arc's tangent there.
        let cx = 3000.0 - (2200.0f64.powi(2) - 1100.0f64.powi(2)).sqrt();
        let a = [cx + (2200.0f64.powi(2) - 990.0f64.powi(2)).sqrt(), 2090.0];
        let rad = [(a[0] - cx) / 2200.0, 990.0 / 2200.0];
        let (u, n) = ([-rad[1], rad[0]], [-rad[0], -rad[1]]);
        let xy = |p: &[f32; 3]| (sc.origin[0] + f64::from(p[0]) - a[0], sc.origin[1] + f64::from(p[1]) - a[1]);
        let along: Vec<_> = sc
            .meshes
            .iter()
            .filter(|m| m.kind == SceneMeshKind::Layer && m.layer.starts_with("CRN"))
            .filter(|m| m.positions.iter().all(|p| xy(p).0.hypot(xy(p).1) < 1500.0))
            .filter_map(|m| {
                let off: Vec<f64> = m.positions.iter().map(|p| xy(p).0 * n[0] + xy(p).1 * n[1]).collect();
                let t: Vec<f64> = m.positions.iter().map(|p| xy(p).0 * u[0] + xy(p).1 * u[1]).collect();
                let lo_hi = |v: &[f64]| (v.iter().copied().fold(f64::INFINITY, f64::min), v.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                let (o, tt) = (lo_hi(&off), lo_hi(&t));
                // Every vertex at offset lo or hi from the tangent line: a strip parallel to it.
                let banded = off.iter().all(|&h| (h - o.0).abs() < 0.01 || (h - o.1).abs() < 0.01);
                (banded && o.0 > -0.01 && o.1 - o.0 > 1.0 && tt.1 - tt.0 > 1.0).then_some((m.layer.clone(), o, tt))
            })
            .collect();
        assert!(!along.is_empty(), "a corner strip lies along the arc arm's tangent at the corner");
        // CRN-B's strip: from the face (offset 0) inward toward the centreline, along the tangent.
        assert!(along.iter().any(|(l, o, t)| l == "CRN-B" && o.0.abs() < 0.01 && o.1 > 150.0 && t.1 - t.0 > 500.0), "{along:?}");
        Ok(())
    }

    #[test]
    fn a_clockwise_arc_gives_the_same_slabs() -> R {
        let key = |cw: bool| -> T<Vec<(String, std::collections::BTreeSet<(i64, i64, i64)>)>> {
            let (s, _) = arc_room(cw, false)?;
            let sc = scene(s.doc()?)?;
            let mut v: Vec<_> = arc_meshes(&sc)
                .iter()
                .map(|m| {
                    let pts =
                        m.positions.iter().map(|p| (0..3).map(|k| ((sc.origin[k] + f64::from(p[k])) * 10.0).round() as i64).collect::<Vec<_>>());
                    (m.layer.clone(), pts.map(|q| (q[0], q[1], q[2])).collect())
                })
                .collect();
            v.sort();
            Ok(v)
        };
        let (ccw, cw) = (key(false)?, key(true)?);
        assert_eq!(ccw.len(), 3);
        assert_eq!(ccw, cw);
        Ok(())
    }

    #[test]
    fn closed_stud_copies_on_an_arc_run_become_prisms() -> R {
        let (s, plan) = arc_room(false, true)?;
        let d = s.doc()?;
        let p = crate::project::DrawingProject::new(d)?;
        let (graph, _) = crate::detailtags::graph_and_sides(&p, plan);
        let runs = crate::assembly::assembly_lines(d, plan)?;
        let arc = runs
            .iter()
            .find(|r| graph.runs.get(r.run).is_some_and(|w| matches!(w.centreline, lamb_core::derivation::walls::RunCurve::Arc { .. })))
            .ok_or("no arc run")?;
        assert!(!arc.copies.is_empty(), "copies laid along the arc");
        let sc = scene(d)?;
        let studs: Vec<_> = arc_meshes(&sc).into_iter().filter(|m| m.layer == "STUD").collect();
        assert_eq!(studs.len(), arc.copies.len());
        for m in &studs {
            let (lo, hi) = radii(&sc, m);
            assert!(lo > 900.0 - 2.0 && hi < 1050.0 + 2.0, "{lo}..{hi}");
        }
        Ok(())
    }

    /// The section's gaze direction in global XY.
    fn gaze(s: &Session, sec: Id) -> T<[f64; 2]> {
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let v = p.view(sec).ok_or("no section")?;
        let host = p.view(v.host_view_id().ok_or("no host")?).ok_or("no host view")?;
        let b = lamb_core::derivation::projection::vertical_basis(&v, &host)?;
        let g = lamb_core::derivation::projection::vertical_gaze_dir(b.c_hat, false);
        Ok([g.x, g.y])
    }

    /// `m`'s vertices projected on `g`, relative to `at` (global XY): (min, max).
    fn along(sc: &crate::scene::Scene, m: &crate::scene::SceneMesh, g: [f64; 2], at: [f64; 2]) -> (f64, f64) {
        let t = m.positions.iter().map(|p| (sc.origin[0] + f64::from(p[0]) - at[0]) * g[0] + (sc.origin[1] + f64::from(p[1]) - at[1]) * g[1]);
        (t.clone().fold(f64::INFINITY, f64::min), t.fold(f64::NEG_INFINITY, f64::max))
    }

    /// The global XY of section-local point `q`.
    fn global_of(s: &Session, sec: Id, q: [f64; 2]) -> T<[f64; 2]> {
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let v = p.view(sec).ok_or("no section")?;
        let host = p.view(v.host_view_id().ok_or("no host")?).ok_or("no host view")?;
        let g = lamb_core::derivation::projection::vertical_local_to_global3(&v, &host, lamb_core::geometry::Point2 { x: q[0], y: q[1] })?;
        Ok([g.x, g.y])
    }

    fn floor_handles(s: &Session, sec: Id) -> T<Vec<Handle>> {
        let d = s.doc()?;
        let b = d.block(&crate::schema::view_block_name(sec)).ok_or("no view block")?;
        Ok(b.entities.iter().filter(|e| e.common.layer == "FLOOR").map(|e| e.handle).collect())
    }

    fn plan_of(s: &Session) -> T<Id> {
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        Ok(p.views().find(|v| v.kind == lamb_core::derivation::read::ViewKind::Plan).ok_or("no plan")?.id)
    }

    /// Cuts `plan` at `z`, draws a closed cut outline in it, x over `u` and y -1000..2000, and links its
    /// right side to param `t` of segment `segment` of section line `to`, where that is at `z`.
    fn link_outline(s: &mut Session, (plan, z): (Id, f64), u: (f64, f64), to: Handle, segment: usize, t: f64) -> R {
        let d = s.doc_mut()?;
        let mut doc = crate::schema::read_document(d)?;
        for v in &mut doc.views {
            if let lamb_core::model::AnyView::Plan(v) = v
                && let Some(lamb_core::model::Placement::Plan { cut_elevation, .. }) = &mut v.placement
            {
                *cut_elevation = z;
            }
        }
        crate::schema::write_document(d, &doc)?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let h = drawn(s, "pline", json!({ "vertices": [[u.0, -1000], [u.1, -1000], [u.1, 2000], [u.0, 2000]], "closed": true }))?;
        s.execute("setrole", &json!({ "handles": [h.hex()], "role": "cut" }))?;
        let end = |h: Handle, i: usize, t: f64| json!({ "entityId": h.hex(), "segmentIndex": i, "segmentParam": t });
        s.execute("link", &json!({ "a": end(h, 1, 1.0 / 3.0), "b": end(to, segment, t) }))?;
        Ok(())
    }

    /// No Layer, Solid or Surface mesh of `sc` comes from `lines`.
    fn makes_no_3d(sc: &crate::scene::Scene, lines: &[Handle]) -> bool {
        !sc.meshes.iter().any(|m| m.sources.iter().any(|h| lines.contains(h)))
    }

    #[test]
    fn a_section_s_laid_floor_linked_to_no_plan_stays_2d() -> R {
        let (mut s, sec, _) = crate::assembly::tests::joist_section()?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let floor = crate::assembly::tests::floor_run(s.doc()?, sec)?;
        assert!(floor.bands > 0 && !floor.copies.is_empty(), "laid in 2D");
        assert!(s.doc()?.block(&crate::schema::assembly_block_name(sec)).is_some_and(|b| b.entities.iter().any(|e| e.common.layer == "GYP")));
        assert!(scene(s.doc()?)?.meshes.is_empty(), "nothing extruded");
        // The 300 detail in a 250 floor: laid with a width conflict, which its face segments keep.
        assert!(floor.conflict.is_some());
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let out = super::layered(&p, &lamb_core::derivation::synthesis::synthesize(&p)?);
        let fl = floor_handles(&s, sec)?;
        for h in &fl {
            assert_eq!(out.states.get(&(Id(h.0), 0)), Some(&ConstructionState::DetailConflicted));
        }
        Ok(())
    }

    /// A section with a cut wall and a closed `FLOOR` rectangle (u 300..4000, z 1000..1250), `SD`
    /// tagged on its underside, with no assembly yet. Returns (session, section, floor).
    fn closed_floor() -> T<(Session, Id, Handle)> {
        let (mut s, sec) = crate::assembly::tests::section_fixture(150.0, Some((-1000.0, 1500.0)), |s| {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [0, 3000]] }))?;
            s.execute("pline", &json!({ "vertices": [[300, 0], [300, 3000]] }))?;
            s.execute("layer.new", &json!({ "name": "FLOOR", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[300, 1000], [4000, 1000], [4000, 1250], [300, 1250]], "closed": true }))?;
            Ok(())
        })?;
        s.execute("outsidepoint", &json!({ "point": {"x": 2000.0, "y": 500.0} }))?;
        let sd = {
            let p = crate::project::DrawingProject::new(s.doc()?)?;
            p.views().find(|v| v.kind == lamb_core::derivation::read::ViewKind::Detail).ok_or("no detail")?.id
        };
        s.execute("detailtag", &json!({ "detailViewId": sd.0, "tip": {"x": 2000.0, "y": 1000.0}, "bubble": {"x": 2500.0, "y": 500.0} }))?;
        crate::assembly::tests::without_assembly(&mut s)?;
        let floor = *floor_handles(&s, sec)?.first().ok_or("no floor")?;
        Ok((s, sec, floor))
    }

    #[test]
    fn a_linked_section_floor_s_slabs_and_joists_cross_the_plan_outline_and_replace_its_solid() -> R {
        let (mut s, sec, floor) = closed_floor()?;
        let plan = plan_of(&s)?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        assert!(makes_no_3d(&scene(s.doc()?)?, &[floor]), "not linked yet");
        crate::assembly::tests::without_assembly(&mut s)?;

        link_outline(&mut s, (plan, 1200.0), (300.0, 4000.0), floor, 1, 0.8)?;
        let before = scene(s.doc()?)?;
        let solid = before.meshes.iter().find(|m| m.kind == SceneMeshKind::Solid && m.sources.contains(&floor)).ok_or("no floor solid")?;
        let (z, y) = (range(&before, solid, 2), range(&before, solid, 1));
        assert!(near(z, (1000.0, 1250.0)) && near(y, (-1000.0, 2000.0)), "{z:?} {y:?}");

        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let copies = crate::assembly::tests::floor_run(s.doc()?, sec)?.copies.len();
        let sc = scene(s.doc()?)?;
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer).collect();
        for m in &layers {
            assert!(m.sources.iter().all(|h| *h == floor), "only floor meshes: the cut wall run gets none");
            assert!(near(range(&sc, m, 1), y), "{:?}", range(&sc, m, 1));
            assert_eq!((m.provenance, m.construction), (solid.provenance, Some(ConstructionState::DetailConflicted)));
        }
        let mut bands: Vec<(&str, (f64, f64))> =
            layers.iter().filter(|m| m.layer != "STUD").map(|m| (m.layer.as_str(), range(&sc, m, 2))).collect();
        bands.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
        // Exterior face below (z 1000); GYP bands at offsets 50 and 300 toward the floor's top.
        assert_eq!(bands.len(), 2, "{bands:?}");
        assert!(bands.iter().zip([(1000.0, 1050.0), (1050.0, 1300.0)]).all(|(b, z)| b.0 == "GYP" && near(b.1, z)), "{bands:?}");
        // One prism per closed joist copy: 38 along u, z 1050..1200.
        let joists: Vec<_> = layers.iter().filter(|m| m.layer == "STUD").collect();
        assert!(copies > 0 && joists.len() == copies, "{} of {copies}", joists.len());
        assert!(joists.iter().all(|m| near(range(&sc, m, 2), (1050.0, 1200.0))));
        assert!(sc.meshes.iter().all(|m| m.kind != SceneMeshKind::Solid), "the floor solid is gone");
        Ok(())
    }

    #[test]
    fn a_floor_laid_in_a_linked_room_section_keeps_the_room_s_walls() -> R {
        let (mut s, sec) = crate::assembly::tests::section_wall(300.0)?;
        let plan = plan_of(&s)?;
        let sd = {
            let p = crate::project::DrawingProject::new(s.doc()?)?;
            p.views().find(|v| v.kind == lamb_core::derivation::read::ViewKind::Detail).ok_or("no detail")?.id
        };
        s.execute("detailtag", &json!({ "detailViewId": sd.0, "tip": {"x": 2000.0, "y": 0.0}, "bubble": {"x": 2500.0, "y": -500.0} }))?;
        let outer = wall_handles(&s, sec)?.first().copied().ok_or("no outline")?;
        link_outline(&mut s, (plan, 1200.0), (0.0, 4000.0), outer, 1, 0.4)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let sc = scene(s.doc()?)?;
        let floor: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer && m.layer == "GYP" && range(&sc, m, 2).1 < 400.0).collect();
        assert!(!floor.is_empty() && floor.iter().all(|m| near(range(&sc, m, 1), (-1000.0, 2000.0))), "the floor crosses the plan outline");
        assert!(sc.meshes.iter().any(|m| m.kind == SceneMeshKind::Solid && m.sources.contains(&outer)), "the walls stay");
        Ok(())
    }

    /// A section roof of two concentric semicircular arcs on `FLOOR` (radii 2000 and 2250 about
    /// section-local (2500, 0)), open or (`closed`) joined into one loop by 10 mm upright feet, one
    /// linked to a plan outline, tagged at (2000, 2000) with the outside point (−1000, 1500); then ASSEMBLYPLAN on
    /// it. Returns the scenes before and after that.
    fn vault_section(closed: bool) -> T<(Session, Id, crate::scene::Scene, crate::scene::Scene)> {
        let (mut s, sec) = crate::assembly::tests::section_fixture(2000.0, Some((-1000.0, 1500.0)), |s| {
            s.execute("layer.new", &json!({ "name": "FLOOR", "current": true }))?;
            let v = |x: f64, bulge: f64| json!({ "p": [x, 0.0], "bulge": bulge });
            if closed {
                let foot = |x: f64| json!({ "p": [x, -10.0], "bulge": 0.0 });
                let vs =
                    [v(4750.0, 1.0), v(250.0, 0.0), foot(250.0), foot(500.0), v(500.0, -1.0), v(4500.0, 0.0), foot(4500.0), foot(4750.0)];
                s.execute("pline", &json!({ "vertices": vs, "closed": true }))?;
            } else {
                s.execute("pline", &json!({ "vertices": [v(4750.0, 1.0), v(250.0, 0.0)] }))?;
                s.execute("pline", &json!({ "vertices": [v(4500.0, 1.0), v(500.0, 0.0)] }))?;
            }
            Ok(())
        })?;
        if closed {
            let (vault, plan) = (*floor_handles(&s, sec)?.first().ok_or("no vault")?, plan_of(&s)?);
            link_outline(&mut s, (plan, -5.0), (250.0, 4750.0), vault, 7, 0.5)?;
        }
        let before = scene(s.doc()?)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let after = scene(s.doc()?)?;
        Ok((s, sec, before, after))
    }

    /// `m`'s vertex radii in the section's (u, z) plane about section-local (2500, 0): (min, max).
    fn vault_radii(s: &Session, sec: Id, sc: &crate::scene::Scene, m: &crate::scene::SceneMesh) -> T<(f64, f64)> {
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let v = p.view(sec).ok_or("no section")?;
        let host = p.view(v.host_view_id().ok_or("no host")?).ok_or("no host view")?;
        let c = lamb_core::derivation::projection::vertical_local_to_global3(&v, &host, lamb_core::geometry::Point2 { x: 2500.0, y: 0.0 })?;
        let g = gaze(s, sec)?;
        let r = m.positions.iter().map(|q| {
            let (x, y, z) = (sc.origin[0] + f64::from(q[0]) - c.x, sc.origin[1] + f64::from(q[1]) - c.y, sc.origin[2] + f64::from(q[2]) - c.z);
            (-x * g[1] + y * g[0]).hypot(z)
        });
        Ok((r.clone().fold(f64::INFINITY, f64::min), r.fold(f64::NEG_INFINITY, f64::max)))
    }

    #[test]
    fn a_section_s_laid_vault_linked_to_no_plan_stays_2d() -> R {
        let (s, sec, _, sc) = vault_section(false)?;
        assert!(crate::assembly::assembly_lines(s.doc()?, sec)?.iter().any(|r| r.bands > 0), "laid in 2D");
        assert!(makes_no_3d(&sc, &floor_handles(&s, sec)?));
        // The arc run's face segments record a construction state.
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let result = lamb_core::derivation::synthesis::synthesize(&p)?;
        let out = super::layered(&p, &result);
        let (graph, _) = crate::detailtags::graph_and_sides(&p, sec);
        let run = graph.runs.iter().find(|r| matches!(r.centreline, lamb_core::derivation::walls::RunCurve::Arc { .. })).ok_or("no arc run")?;
        for f in &run.faces {
            assert!(out.states.contains_key(&(f.from.entity_id, f.from.segment_index)), "{:?}", out.states);
        }
        Ok(())
    }

    #[test]
    fn a_closed_section_vault_s_slabs_take_its_solid_s_gaze_range_and_replace_it() -> R {
        let (s, sec, before, sc) = vault_section(true)?;
        let fl = floor_handles(&s, sec)?;
        let solid =
            before.meshes.iter().find(|m| m.kind == SceneMeshKind::Solid && m.sources.iter().any(|h| fl.contains(h))).ok_or("no vault solid")?;
        let (g, at) = (gaze(&s, sec)?, global_of(&s, sec, [4750.0, 0.0])?);
        let want = along(&before, solid, g, at);
        assert!(want.1 - want.0 > 1.0);
        let layers: Vec<_> = sc.meshes.iter().filter(|m| m.kind == SceneMeshKind::Layer && m.sources.iter().any(|h| fl.contains(h))).collect();
        assert!(layers.iter().filter(|m| m.layer == "GYP").count() >= 2, "the closed vault is laid");
        for m in &layers {
            let (lo, hi) = along(&sc, m, g, at);
            assert!((lo - want.0).abs() < 0.01 && (hi - want.1).abs() < 0.01, "{lo}..{hi} vs {want:?}");
        }
        // Exterior (outer) face r 2250; GYP bands at offsets 50 and 300 toward the centre.
        let mut bands = layers.iter().filter(|m| m.layer == "GYP").map(|m| vault_radii(&s, sec, &sc, m)).collect::<T<Vec<_>>>()?;
        bands.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(near(bands[0], (1950.0, 2200.0)) && near(bands[1], (2200.0, 2250.0)), "{bands:?}");
        assert!(!sc.meshes.iter().any(|m| m.kind == SceneMeshKind::Solid && m.sources.iter().any(|h| fl.contains(h))), "the vault solid is gone");
        Ok(())
    }

    /// [`window_section`](crate::assembly::tests::window_section) with its plan placed — with
    /// `opening`, plus a 300 `WALL-EXT` plan wall along y at x 0/300 with a `WINDOW` gap y −500..500
    /// that the cut line (y 0) crosses — and, without `sill`, the sill tag erased; then ASSEMBLYPLAN
    /// on the section. Returns its scene's `(layer, x range, z range, gaze range about (150, 0),
    /// provenance)` per Layer mesh, sorted by z.
    #[allow(clippy::type_complexity)]
    fn head_sill(
        opening: bool,
        sill: bool,
    ) -> T<Vec<(String, (f64, f64), (f64, f64), (f64, f64), lamb_core::derivation::resolve::ProvenanceKind)>> {
        let (mut s, sec, st) = crate::assembly::tests::window_section(true)?;
        let plan = {
            let p = crate::project::DrawingProject::new(s.doc()?)?;
            p.views().find(|v| v.kind == lamb_core::derivation::read::ViewKind::Plan).ok_or("no plan")?.id
        };
        if opening {
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
            s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
            for (x, y0, y1) in [(0, -3000, -500), (300, -3000, -500), (0, 500, 3000), (300, 500, 3000)] {
                s.execute("pline", &json!({ "vertices": [[x, y0], [x, y1]] }))?;
            }
            s.execute("layer.current", &json!({ "name": "WINDOW" }))?;
            s.execute("pline", &json!({ "vertices": [[150, -500], [150, 500]] }))?;
            let p = crate::project::DrawingProject::new(s.doc()?)?;
            assert_eq!(crate::detailtags::graph_and_sides(&p, plan).0.bridges.len(), 1, "the plan wall has one opening");
        }
        if !sill {
            s.execute("erase", &json!({ "handles": [st.ok_or("no sill tag")?] }))?;
        }
        place(&mut s, plan)?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let sc = scene(s.doc()?)?;
        let (g, at) = (gaze(&s, sec)?, global_of(&s, sec, [150.0, 2100.0])?);
        let mut out: Vec<_> = sc
            .meshes
            .iter()
            .filter(|m| m.kind == SceneMeshKind::Layer)
            .map(|m| (m.layer.clone(), range(&sc, m, 0), range(&sc, m, 2), along(&sc, m, g, at), m.provenance))
            .collect();
        out.sort_by(|a, b| a.2.0.total_cmp(&b.2.0));
        Ok(out)
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        let tol = lamb_core::geometry::tolerance::TOLERANCE.coincidence_mm.max(0.01);
        (a.0 - b.0).abs() <= tol && (a.1 - b.1).abs() <= tol
    }

    #[test]
    fn a_sections_head_and_sill_details_crossing_no_plan_opening_stay_2d() -> R {
        let got = head_sill(false, true)?;
        assert!(got.is_empty(), "{got:?}");
        Ok(())
    }

    #[test]
    fn a_sections_head_and_sill_details_span_the_crossed_plan_openings_width() -> R {
        let got = head_sill(true, true)?;
        assert_eq!(got.len(), 2, "{got:?}");
        // The sill's GYP band (−50,200)–(0,200) placed at u 200, z 900 down to 850; the head's at z
        // 2100 up to 2150; each strip from the exterior face (u 0) to u 200.
        for (m, z) in got.iter().zip([(850.0, 900.0), (2100.0, 2150.0)]) {
            assert!(m.0 == "GYP" && near(m.1, (0.0, 200.0)) && near(m.2, z), "{m:?}");
            assert!(near(m.3, (-500.0, 500.0)), "the bridge's 1000 width: {m:?}");
            assert_eq!(m.4, lamb_core::derivation::resolve::ProvenanceKind::Authored);
        }
        Ok(())
    }

    #[test]
    fn an_untagged_sill_adds_nothing_at_the_sill() -> R {
        let got = head_sill(true, false)?;
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].0 == "GYP" && near(got[0].2, (2100.0, 2150.0)), "{got:?}");
        Ok(())
    }

    fn wall_handles(s: &Session, sec: Id) -> T<Vec<Handle>> {
        let b = s.doc()?.block(&crate::schema::view_block_name(sec)).ok_or("no view block")?;
        Ok(b.entities.iter().filter(|e| e.common.layer == "WALL-EXT").map(|e| e.handle).collect())
    }

    type Span = ((f64, f64), lamb_core::derivation::resolve::ProvenanceKind);

    /// `section_wall(300)`, with `linked` its outline linked to a plan outline and with `corner` a
    /// vertical corner detail tagged at (0, 0); then ASSEMBLYPLAN on the section. Returns the gaze range
    /// about section (0, 0) and provenance of each `CRN-*` Layer mesh, with its layer, and of the
    /// section wall's solid when it has one.
    fn section_corner(corner: bool, linked: bool) -> T<(Vec<(String, Span)>, Option<Span>)> {
        let (mut s, sec) = crate::assembly::tests::section_wall(300.0)?;
        if corner {
            crate::assembly::tests::corner_detail(&mut s, sec, "exterior_face", true, (0.0, 0.0))?;
        }
        let wall = wall_handles(&s, sec)?;
        if linked {
            let plan = plan_of(&s)?;
            link_outline(&mut s, (plan, 1200.0), (0.0, 4000.0), *wall.first().ok_or("no wall")?, 1, 0.4)?;
        }
        let (g, at) = (gaze(&s, sec)?, global_of(&s, sec, [0.0, 0.0])?);
        let before = scene(s.doc()?)?;
        let solid = before
            .meshes
            .iter()
            .find(|m| m.kind == SceneMeshKind::Solid && m.sources.iter().any(|h| wall.contains(h)))
            .map(|m| (along(&before, m, g, at), m.provenance));
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let sc = scene(s.doc()?)?;
        let got = sc
            .meshes
            .iter()
            .filter(|m| m.kind == SceneMeshKind::Layer && m.layer.starts_with("CRN-"))
            .map(|m| (m.layer.clone(), (along(&sc, m, g, at), m.provenance)))
            .collect();
        Ok((got, solid))
    }

    #[test]
    fn a_sections_corner_detail_extrudes_across_the_linked_plan_solid() -> R {
        let (none, _) = section_corner(false, true)?;
        assert!(none.is_empty(), "no corner, no corner meshes: {none:?}");
        let (none, solid) = section_corner(true, false)?;
        assert!(none.is_empty() && solid.is_none(), "linked to no plan: {none:?} {solid:?}");
        let (got, solid) = section_corner(true, true)?;
        // The plan corner rule: CRN-B (parallel to the floor-line arm) is a strip; CRN-A lies on the
        // cut wall's exterior face, so bounds none. One strip per corner the tag resolves to.
        assert!(!got.is_empty() && got.iter().all(|m| m.0 == "CRN-B"), "{got:?}");
        let want = solid.ok_or("the section wall is in a solid")?;
        assert!((want.0.1 - want.0.0 - 3000.0).abs() < 0.01, "the plan outline's depth: {want:?}");
        for (_, m) in &got {
            assert!(near(m.0, want.0), "{m:?} vs {want:?}");
            assert_eq!(m.1, want.1);
        }
        Ok(())
    }

    #[test]
    fn gaze_span_is_the_face_entitys_solid_along_the_gaze() -> R {
        let (mut s, sec) = crate::assembly::tests::section_wall(300.0)?;
        let plan = plan_of(&s)?;
        let wall = *wall_handles(&s, sec)?.first().ok_or("no wall")?;
        link_outline(&mut s, (plan, 1200.0), (0.0, 4000.0), wall, 1, 0.4)?;
        let p = crate::project::DrawingProject::new(s.doc()?)?;
        let result = lamb_core::derivation::synthesis::synthesize(&p)?;
        let v = p.view(sec).ok_or("no section")?;
        let host = p.view(v.host_view_id().ok_or("no host")?).ok_or("no host view")?;
        let b = lamb_core::derivation::projection::vertical_basis(&v, &host)?;
        let g = lamb_core::derivation::projection::vertical_gaze_dir(b.c_hat, false);
        let axis = lamb_core::geometry::Point3 { x: g.x, y: g.y, z: 0.0 };
        let origin = lamb_core::derivation::projection::vertical_local_to_global3(&v, &host, lamb_core::geometry::Point2 { x: 0.0, y: 0.0 })?;
        let (graph, _) = crate::detailtags::graph_and_sides(&p, sec);
        let tol = lamb_core::geometry::tolerance::TOLERANCE.coincidence_mm;
        let run = graph.runs.first().ok_or("no run")?;
        let (range, provenance, i) = super::gaze_span(run, &result, origin, axis, tol).ok_or("no span")?;
        let solid = result.solids.get(i).ok_or("no solid")?;
        let ids = [run.faces[0].from.entity_id, run.faces[1].from.entity_id];
        assert!(solid.entity_ids.iter().any(|e| ids.contains(e)));
        assert_eq!(provenance, solid.provenance);
        let t: Vec<f64> = solid.faces.iter().flatten().map(|q| (q.x - origin.x) * axis.x + (q.y - origin.y) * axis.y).collect();
        let want = (t.iter().copied().fold(f64::INFINITY, f64::min), t.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        assert!(near(range, want) && range.1 - range.0 > 1.0, "{range:?} vs {want:?}");
        // No solid for the run's faces → none.
        let empty = lamb_core::derivation::synthesis::SynthesisResult { solids: Vec::new(), ..result.clone() };
        assert!(super::gaze_span(run, &empty, origin, axis, tol).is_none());
        Ok(())
    }
}
