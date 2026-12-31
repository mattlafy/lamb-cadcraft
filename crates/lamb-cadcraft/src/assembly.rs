//! Assembly lines for a plan or section view (LAMB's `docs/07-architecture/cadcraft-integration.md` §10
//! "Generation", steps 1, 2 and 4; LAMB T369): for each wall run whose edge
//! detail resolves ([`resolve_view_details`]) to a detail with a face reference
//! ([`detail_reference`]), that detail's continuous bands laid along the run on its matching face
//! (lamb-core's [`detail_bands`] and [`lay_bands`]). Computed on demand by [`assembly_lines`];
//! `assemblyplan {viewId}` ([`write_assembly_block`], LAMB T371) writes them as LINEs into the
//! block [`assembly_block_name`]`(plan)`, replacing its contents, in one undo step — an arc run's
//! bands (LAMB T389) as ARCs, written counter-clockwise (a clockwise band with its ends swapped).
//! Each laid run
//! also carries its width conflict (lamb-core's [`width_conflict`], LAMB T375): reported by
//! ASSEMBLYPLAN and by the read-only `wallconflicts {viewId}`. Each of the detail's repeats
//! ([`detail_repeats`], LAMB T380) is arrayed at its pitch along the run too (lamb-core's
//! [`lay_repeat`]), every straight segment of its members kept on the member's layer; on an arc
//! run (LAMB T392) the copies are spaced by arc length along the reference face and each segment
//! is written as a straight chord. Once a plan
//! has its block, [`assembly_observer`] (LAMB T381) keeps it equal to [`assembly_lines`] after every
//! command, inside that command's undo step; a plan without the block gets none. A plan listed in
//! the document's `mitre_plans` (`assemblyplan {viewId, mitre}`, LAMB T385; §10 step 3) has every
//! band end at a two-arm junction with no corner detail (`Untyped` or `Conflict`) moved onto that
//! junction's bisector (lamb-core's [`junction_bisector`], [`mitre_end`]), and at such a T junction
//! the branch run's band ends butted onto the through run's face on its side (lamb-core's
//! [`tee_butt`], LAMB T472) — onto its face circle when the through run is an arc (lamb-core's
//! [`tee_face_circle`], [`end_on_circle`], LAMB T583); repeats are not mitred.
//! The project's stud grid ([`crate::studgrid`], LAMB T458, T463) lays each straight run's repeat whose
//! pitch is near the grid's on that grid's lines — every plan run, and a section's runs along its cut line.
//! At each L or T junction a corner tag resolves to (§10 step 3, LAMB T461, T481), [`corner_assembly`]
//! places the corner detail once from its exterior- or interior-face reference (lamb-core's
//! [`place_corner`]; a T's reference on the through run's face opposite the branch); the block holds the run lines,
//! then the corner lines in junction order. A placed corner owns the region around its junction
//! (LAMB T462): on each straight arm's run, band lines are clipped to start at the corner's reach
//! (lamb-core's [`corner_reach`], [`trim_to_reach`]; dropped when wholly inside) and every repeat
//! copy with a line end inside the reach is dropped whole. On an arc arm's run (LAMB T571) the reach
//! is an angle about the arc's centre (lamb-core's [`corner_arc_reach`]) and [`trim_arc_run`] moves
//! each band's junction end along its own circle to it. Before that trim, each stud-move point
//! ([`crate::studgrid`], LAMB T464) shifts its run's nearest repeat copy along the run onto itself.
//! A structural-centre detail (LAMB T476) is laid from the exterior face, its farthest band there;
//! a grid detail (LAMB T477) from the exterior face too, its reference on the run's nearest parallel
//! `datum` line within the wall ([`run_grid_offset`]) — on an arc run its concentric `datum` arc (LAMB T582).
//! At each opening bridge an opening tag resolves to (LAMB T486), [`opening_assembly`] places the
//! jamb detail at both jambs (lamb-core's [`place_opening`], mirrored at the second); each jamb's run
//! is trimmed back to the detail's reach there ([`jamb_reach`]) as at a corner — on an arc run an
//! angle ([`jamb_arc_reach`], [`trim_arc_run`]; LAMB T581). In a section each
//! end — head, sill — resolves and places on its own (LAMB T505, lamb-core's [`place_opening_end`]).
//! A wall's free end — in a plan, or a wall's free top or base in a section (LAMB T709) — whose
//! termination tag resolves (LAMB T617) takes its detail as one jamb ([`end_assembly`], lamb-core's [`place_run_end`]) and trims its run the same way. The block
//! holds the run lines, then the corners', then the openings', then the free ends', then one
//! non-associative HATCH per [`BandHatch`] (LAMB T642): a detail's hatch with one straight-edged loop
//! spanning two bands, laid as a strip between those bands' final, trimmed lines on each straight
//! run. Hatches are not members: nothing counts them as lines. Not carried: a hatch that does not
//! reach two bands (the reference line is a band only when it is a drawn face, below), has several loops or a curved edge, or is a
//! repeat member; and none on an arc run. A HATCH that is itself a repeat member (LAMB T692) is laid
//! with every copy of its repeat on a straight run ([`RunAssembly::copy_hatches`]) when its loops
//! are straight-edged and every vertex lies within the along-extent of the repeat's member lines:
//! its vertices map by the copy's own map, its angle turns with the mapped first edge (never
//! mirrored), and stud moves and trims carry it with its copy; these follow each run's band strips
//! in the block. Arc runs carry none. A corner, jamb or end detail (LAMB T691) carries every
//! HATCH of its block whose loops have only straight edges and that is not a repeat member, placed
//! by exactly the map that places that detail's lines (a jamb's mirror placement mirrors the loop)
//! with its pattern angle turned to the mapped direction, never mirrored; these follow the band
//! strips in the block, in the order corners, openings, ends.
//!
//! A face reference that shares its layer with another line of the detail is a **drawn face** of
//! that layer ([`drawn_faces`], LAMB T809): it is laid like the detail's other lines — an edge
//! detail's as a band at offset 0 ([`edge_bands`]), an anchored detail's arms with its lines
//! ([`junction_members`]). Any other reference is a construction line and is never laid.
//! Not the AI-line sweep in [`crate::sweeps`].

use std::sync::Arc;

use cadcraft_doc::{Arc as ArcEntity, Block, Common, Drawing, Entity, EntityKind, Hatch, HatchLoop, Insert, Line, Space};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result as EngineResult, Session, Step};
use cadcraft_geom::{PolyVertex, Vec2, Vec3, norm_angle};
use lamb_core::derivation::assembly::{
    AssemblyLine, Band, DetailFrame, FaceRef, WidthConflict, arc_delta, arc_end, arm_direction, corner_arc_reach, corner_reach, detail_bands,
    detail_frame, end_on_circle, jamb_arc_reach, jamb_reach, junction_bisector, lay_bands, lay_repeat, mitre_end, place_corner, place_corner_x,
    place_opening, place_opening_end, place_run_end, tee_butt, tee_face_circle, trim_to_reach, width_conflict, x_corner, x_quadrant,
};
use lamb_core::derivation::detail_tags::{EndLevel, RunDetail};
use lamb_core::derivation::issues::{Issue, IssueKind};
use lamb_core::derivation::wall_junctions::RunEnd;
use lamb_core::derivation::wall_openings::OpeningBridge;
use lamb_core::derivation::walls::{RunCurve, WallRun};
use lamb_core::geometry::Point2;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::AnyView;
use lamb_core::model::Id;
use serde_json::{Value, json};

use crate::commands::{id_value, other};
use crate::convert::to_polyline;
use crate::detailref::{DetailRef, DetailRefKind, detail_reference};
use crate::detailtags::{
    attach_junction, bridge_upper, edited_wall_view, graph_and_sides, resolve_view_details, resolve_view_ends, resolve_view_opening_ends,
    resolve_view_openings, run_end_point, tags_in, view_detail_tags, view_direction,
};
use crate::project::DrawingProject;
use crate::repeats::{detail_repeats, repeat_members};
use crate::schema::{StockSize, assembly_block_name, read_document, view_block_name, write_document};
use crate::stocksize;

/// One wall run's assembly: the detail it resolved to (if any), the laid lines, and why it was
/// skipped when `lines` is empty for a reason.
#[derive(Clone, Debug, PartialEq)]
pub struct RunAssembly {
    /// Index into the plan's wall-graph runs.
    pub run: usize,
    pub detail: Option<Id>,
    pub lines: Vec<AssemblyLine>,
    /// `lines[..bands]` are the continuous bands; the rest are repeat copies.
    pub bands: usize,
    /// The line count of each repeat copy, in order, after the bands: `bands + copies.iter().sum()
    /// == lines.len()`.
    pub copies: Vec<usize>,
    /// `lines[0]` is the detail's reference laid as a drawn face ([`drawn_faces`]), not one of its
    /// other lines (LAMB T816).
    pub face_band: bool,
    pub skipped: Option<String>,
    /// The detail is thicker or thinner than the drawn wall; `None` when they agree or the run was
    /// skipped.
    pub conflict: Option<WidthConflict>,
    /// The run face the detail was laid from; `None` when the run was skipped.
    pub face: Option<FaceRef>,
    /// The detail's hatches between two bands, laid along this run; none on an arc run.
    pub hatches: Vec<BandHatch>,
    /// Indexed like `copies` (LAMB T692): each copy's placed repeat-member hatches with their layers
    /// — loops filled, `associative: false`, no sources; empty when its repeat has no hatch member
    /// or the run is an arc. A missing trailing entry reads as empty.
    pub copy_hatches: Vec<Vec<(String, Hatch)>>,
}

impl RunAssembly {
    /// `lines` without the reference's drawn face: those that can be a framing member (LAMB T816).
    pub fn member_lines(&self) -> &[AssemblyLine] {
        self.lines.get(usize::from(self.face_band)..).unwrap_or_default()
    }
}

/// The lines of `placements` placements of one detail, laid one after another with the same count
/// each, without the drawn faces that end each: its last `faces` (LAMB T816).
fn without_faces(lines: &[AssemblyLine], faces: usize, placements: usize) -> Vec<AssemblyLine> {
    let each = (lines.len() / placements.max(1)).max(1);
    lines.chunks(each).flat_map(|p| p.iter().take(p.len().saturating_sub(faces))).cloned().collect()
}

/// A placed corner, jamb or end detail: its lines, its hatches with their layers, and how many lines
/// at the end of each placement are the reference's drawn faces.
type PlacedDetail = (Vec<AssemblyLine>, Vec<(String, Hatch)>, usize);

/// A detail's hatch laid along a run as a strip between two of its bands.
#[derive(Clone, Debug, PartialEq)]
pub struct BandHatch {
    /// Indexes into the run's `lines[..bands]`.
    pub from_band: usize,
    pub to_band: usize,
    pub layer: String,
    /// The pattern, with its angle and origin mapped onto the run. `loops` is empty: [`laid_hatch`]
    /// fills it from the bands' final lines.
    pub hatch: Hatch,
}

/// The hatches in `detail`'s block, outside repeat members, with one loop of straight edges whose
/// extent along `frame.into` runs between two `bands`' offsets (each within
/// `TOLERANCE.coincidence_mm`). `angle` turns by the rotation from `frame.along` to straight `run`'s
/// direction and `origin` becomes the point of the run where `frame.origin` lands.
fn band_hatches(
    d: &Drawing,
    detail: Id,
    run: &WallRun,
    sides: &lamb_core::derivation::wall_spaces::RunSides,
    face: FaceRef,
    frame: &DetailFrame,
    bands: &[Band],
) -> Result<Vec<BandHatch>, String> {
    let Some(block) = d.block(&view_block_name(detail)) else { return Ok(Vec::new()) };
    let repeated = repeat_members(d, detail)?;
    let band_at = |offset: f64| bands.iter().position(|b| (b.offset - offset).abs() <= TOLERANCE.coincidence_mm);
    let mut mapped_frame = None;
    let mut out = Vec::new();
    for e in block.entities.iter().filter(|e| !repeated.contains(&e.handle)) {
        let EntityKind::Hatch(h) = &e.kind else { continue };
        let [only] = h.loops.as_slice() else { continue };
        if only.vertices.iter().any(|v| v.bulge != 0.0) {
            continue;
        }
        let offset = |v: &PolyVertex| (v.p.x - frame.origin.x) * frame.into.x + (v.p.y - frame.origin.y) * frame.into.y;
        let low = only.vertices.iter().map(offset).fold(f64::INFINITY, f64::min);
        let high = only.vertices.iter().map(offset).fold(f64::NEG_INFINITY, f64::max);
        let (Some(from_band), Some(to_band)) = (band_at(low), band_at(high)) else { continue };
        if from_band == to_band {
            continue;
        }
        if mapped_frame.is_none() {
            mapped_frame = lay_bands(run, sides, face, &[Band { offset: 0.0, layer: String::new() }])?.into_iter().next();
        }
        let Some(mapped) = &mapped_frame else { continue };
        let turn = (mapped.to.y - mapped.from.y).atan2(mapped.to.x - mapped.from.x) - frame.along.y.atan2(frame.along.x);
        out.push(BandHatch {
            from_band,
            to_band,
            layer: e.common.layer.clone(),
            hatch: Hatch {
                loops: Vec::new(),
                associative: false,
                angle: norm_angle(h.angle + turn),
                origin: Vec2::new(mapped.from.x, mapped.from.y),
                ..h.clone()
            },
        });
    }
    Ok(out)
}

/// The HATCH `h` is written as: one loop around its two bands' final `lines`, in an order that does
/// not self-cross when the bands point opposite ways. `None` when an index is out of range.
fn laid_hatch(lines: &[AssemblyLine], h: &BandHatch) -> Option<Hatch> {
    let (a, b) = (lines.get(h.from_band)?, lines.get(h.to_band)?);
    let same_way = (a.to.x - a.from.x) * (b.to.x - b.from.x) + (a.to.y - a.from.y) * (b.to.y - b.from.y) >= 0.0;
    let (c, e) = if same_way { (b.to, b.from) } else { (b.from, b.to) };
    let vertices = [a.from, a.to, c, e].iter().map(|p| PolyVertex::new(Vec2::new(p.x, p.y))).collect();
    Some(Hatch { loops: vec![HatchLoop { vertices, outer: true, boundary_flags: None, sources: Vec::new() }], ..h.hatch.clone() })
}

/// Every hatch written to a view's assembly block, in write order, with its layer: the runs' band
/// strips, then the corners', openings' and free ends' placed hatches.
fn block_hatches_of<'a>(
    runs: &'a [RunAssembly],
    corners: &'a [CornerAssembly],
    openings: &'a [OpeningAssembly],
    ends: &'a [EndAssembly],
) -> impl Iterator<Item = (&'a str, Hatch)> {
    let placed = corners
        .iter()
        .flat_map(|c| &c.hatches)
        .chain(openings.iter().flat_map(|o| &o.hatches))
        .chain(ends.iter().flat_map(|e| &e.hatches))
        .map(|(layer, h)| (layer.as_str(), h.clone()));
    runs.iter()
        .flat_map(|r| {
            let strips = r.hatches.iter().filter_map(|h| Some((h.layer.as_str(), laid_hatch(r.lines.get(..r.bands)?, h)?)));
            strips.chain(r.copy_hatches.iter().flatten().map(|(layer, h)| (layer.as_str(), h.clone())))
        })
        .chain(placed)
}

/// The HATCH members of `members` in `detail`'s block (LAMB T692) a straight run carries with every
/// copy of their repeat, with their layers: each whose loops have only straight edges, whose first
/// loop has two distinct first vertices, and whose every vertex lies within the along-extent
/// (`frame.along` from `frame.origin`, ± `TOLERANCE.coincidence_mm`) of the repeat's member lines
/// `segments` — so laying its vertices changes neither the copy count nor the grid shift.
fn repeat_hatches(
    d: &Drawing,
    detail: Id,
    members: &[cadcraft_doc::Handle],
    frame: &DetailFrame,
    segments: &[(Point2, Point2, String)],
) -> Vec<(String, Hatch)> {
    let Some(block) = d.block(&view_block_name(detail)) else { return Vec::new() };
    let t = |x: f64, y: f64| (x - frame.origin.x) * frame.along.x + (y - frame.origin.y) * frame.along.y;
    let ts = || segments.iter().flat_map(|(a, b, _)| [t(a.x, a.y), t(b.x, b.y)]);
    let tol = TOLERANCE.coincidence_mm;
    let (lo, hi) = (ts().fold(f64::INFINITY, f64::min) - tol, ts().fold(f64::NEG_INFINITY, f64::max) + tol);
    block
        .entities
        .iter()
        .filter(|e| members.contains(&e.handle))
        .filter_map(|e| {
            let EntityKind::Hatch(h) = &e.kind else { return None };
            let vs = || h.loops.iter().flat_map(|l| &l.vertices);
            if vs().any(|v| v.bulge != 0.0 || !(lo..=hi).contains(&t(v.p.x, v.p.y))) {
                return None;
            }
            let first = h.loops.first()?;
            let (a, b) = (first.vertices.first()?, first.vertices.get(1)?);
            ((a.p.x - b.p.x).hypot(a.p.y - b.p.y) > tol).then(|| (e.common.layer.clone(), h.clone()))
        })
        .collect()
}

/// One copy's placed `hatches` from its mapped loop `points` (every loop vertex of every hatch, in
/// order, as zero-length lines): loops of the mapped vertices, `angle` turned by the mapped first
/// edge's direction less the source first edge's, `origin` the first mapped vertex,
/// `associative: false`, no sources.
fn copy_hatch(hatches: &[(String, Hatch)], points: &[AssemblyLine]) -> Vec<(String, Hatch)> {
    let mut at = points.iter().map(|l| l.from);
    let mut out = Vec::new();
    for (layer, h) in hatches {
        let mut loops = Vec::new();
        for l in &h.loops {
            let mut vertices = Vec::new();
            for v in &l.vertices {
                let Some(p) = at.next() else { return out };
                vertices.push(PolyVertex { p: Vec2::new(p.x, p.y), ..*v });
            }
            loops.push(HatchLoop { vertices, outer: l.outer, boundary_flags: None, sources: Vec::new() });
        }
        let src = h.loops.first().map(|l| l.vertices.as_slice()).unwrap_or_default();
        let dst = loops.first().map(|l| l.vertices.as_slice()).unwrap_or_default();
        let ([s0, s1, ..], [m0, m1, ..]) = (src, dst) else { continue };
        let turn = (m1.p.y - m0.p.y).atan2(m1.p.x - m0.p.x) - (s1.p.y - s0.p.y).atan2(s1.p.x - s0.p.x);
        let origin = m0.p;
        out.push((layer.clone(), Hatch { loops, associative: false, angle: norm_angle(h.angle + turn), origin, ..h.clone() }));
    }
    out
}

/// The hatches a corner, jamb or end placement of `detail` carries (LAMB T691), with their layers:
/// every HATCH in its block outside repeat members whose loops all have straight edges.
fn junction_hatches(d: &Drawing, detail: Id) -> Result<Vec<(String, Hatch)>, String> {
    let Some(block) = d.block(&view_block_name(detail)) else { return Ok(Vec::new()) };
    let repeated = repeat_members(d, detail)?;
    Ok(block
        .entities
        .iter()
        .filter(|e| !repeated.contains(&e.handle))
        .filter_map(|e| match &e.kind {
            EntityKind::Hatch(h) if h.loops.iter().all(|l| l.vertices.iter().all(|v| v.bulge == 0.0)) => Some((e.common.layer.clone(), h.clone())),
            _ => None,
        })
        .collect())
}

/// The points of `hatches` a placer maps, as one zero-length segment `(p, p, layer)` each, appended
/// after a detail's member lines so the hatches land by exactly the map that places those lines:
/// per hatch, every loop vertex in loop order, then its `origin`, then `origin + (cos angle, sin
/// angle)`. lamb-core's `detail_frame` ignores segments no longer than
/// `TOLERANCE.coincidence_mm`, so they leave the frame as it was; [`junction_placement`] is given
/// the member lines alone.
fn hatch_points(hatches: &[(String, Hatch)]) -> Vec<(Point2, Point2, String)> {
    let mut out = Vec::new();
    for (layer, h) in hatches {
        let mut push = |x: f64, y: f64| out.push((Point2 { x, y }, Point2 { x, y }, layer.clone()));
        for v in h.loops.iter().flat_map(|l| &l.vertices) {
            push(v.p.x, v.p.y);
        }
        push(h.origin.x, h.origin.y);
        push(h.origin.x + h.angle.cos(), h.origin.y + h.angle.sin());
    }
    out
}

/// Splits one placement of member lines followed by [`hatch_points`]`(hatches)` into the placed
/// lines (the first `members`) and the placed hatches: loops of the mapped vertices (flags and
/// order kept — a mirror reverses winding), `origin` the mapped origin, `angle` the mapped
/// direction's, `associative: false`, no sources.
fn split_placed(mut placed: Vec<AssemblyLine>, members: usize, hatches: &[(String, Hatch)]) -> (Vec<AssemblyLine>, Vec<(String, Hatch)>) {
    let points: Vec<Point2> = placed.split_off(members.min(placed.len())).into_iter().map(|l| l.from).collect();
    let mut at = points.iter();
    let mut out = Vec::new();
    for (layer, h) in hatches {
        let mut next = || at.next().copied();
        let mut loops = Vec::new();
        for l in &h.loops {
            let mut vertices = Vec::new();
            for v in &l.vertices {
                let Some(p) = next() else { return (placed, out) };
                vertices.push(PolyVertex { p: Vec2::new(p.x, p.y), ..*v });
            }
            loops.push(HatchLoop { vertices, outer: l.outer, boundary_flags: None, sources: Vec::new() });
        }
        let (Some(o), Some(u)) = (next(), next()) else { return (placed, out) };
        let angle = norm_angle((u.y - o.y).atan2(u.x - o.x));
        out.push((layer.clone(), Hatch { loops, associative: false, angle, origin: Vec2::new(o.x, o.y), ..h.clone() }));
    }
    (placed, out)
}

/// Every entity in `detail`'s block except `reference` and repeat members ([`crate::repeats`]) that
/// is one straight open segment, with its layer.
pub(crate) fn detail_lines(d: &Drawing, detail: Id, reference: &[cadcraft_doc::Handle]) -> Result<Vec<(Point2, Point2, String)>, String> {
    let Some(block) = d.block(&view_block_name(detail)) else { return Ok(Vec::new()) };
    let repeated = repeat_members(d, detail)?;
    Ok(block
        .entities
        .iter()
        .filter(|e| !reference.contains(&e.handle) && !repeated.contains(&e.handle))
        .filter_map(|e| {
            let poly = to_polyline(e).ok()?.polyline;
            match poly.segments.as_slice() {
                [seg] if !poly.closed && seg.bulge == 0.0 => Some((poly.start, seg.to, e.common.layer.clone())),
                _ => None,
            }
        })
        .collect())
}

/// The reference `r` of `detail` as lines to lay, one per arm that is a drawn face (LAMB T809): `r`
/// is an exterior- or interior-face reference and another of the detail's non-repeat `lines` is on
/// the arm's layer (any case; the arm takes that line's spelling) — for a one-line reference, one
/// that is a band ([`detail_bands`]). An arm already drawn over by a line of its layer is left out.
/// Empty for a reference alone on its layer and for every structural-centre or grid reference.
fn drawn_faces(d: &Drawing, detail: Id, r: &DetailRef, lines: &[(Point2, Point2, String)]) -> Vec<(Point2, Point2, String)> {
    if !matches!(r.kind, DetailRefKind::ExteriorFace | DetailRefKind::InteriorFace) {
        return Vec::new();
    }
    let Some(block) = d.block(&view_block_name(detail)) else { return Vec::new() };
    let layers: Vec<String> = match r.corner {
        Some(_) => lines.iter().map(|l| l.2.clone()).collect(),
        None => detail_bands((r.from, r.to), lines).unwrap_or_default().into_iter().map(|b| b.layer).collect(),
    };
    let mut arms = vec![(r.handle, r.from, r.to)];
    arms.extend(r.corner.map(|c| (c.handle.unwrap_or(r.handle), r.to, c.end)));
    let near = |a: Point2, b: Point2| (a.x - b.x).hypot(a.y - b.y) <= TOLERANCE.coincidence_mm;
    arms.into_iter()
        .filter_map(|(handle, from, to)| {
            let own = &block.entities.iter().find(|e| e.handle == handle)?.common.layer;
            let layer = layers.iter().find(|l| l.eq_ignore_ascii_case(own))?.clone();
            let drawn = lines.iter().any(|(a, b, l)| *l == layer && ((near(*a, from) && near(*b, to)) || (near(*a, to) && near(*b, from))));
            (!drawn).then_some((from, to, layer))
        })
        .collect()
}

/// The bands an edge detail lays from `reference` (its reference `r`, moved for a grid or
/// structural centre by [`laid_reference`]): [`detail_bands`] of `lines`, with a one-line drawn face
/// ([`drawn_faces`]) first, at offset 0, unless its layer already has a band there; and whether that
/// face is in them.
fn edge_bands(
    d: &Drawing,
    detail: Id,
    r: &DetailRef,
    reference: (Point2, Point2),
    lines: &[(Point2, Point2, String)],
) -> Result<(Vec<Band>, bool), String> {
    let mut bands = detail_bands(reference, lines)?;
    if r.corner.is_none()
        && let Some((_, _, layer)) = drawn_faces(d, detail, r, lines).into_iter().next()
        && !bands.iter().any(|b| b.offset.abs() <= TOLERANCE.coincidence_mm && b.layer == layer)
    {
        bands.insert(0, Band { offset: 0.0, layer });
        return Ok((bands, true));
    }
    Ok((bands, false))
}

/// One layer of an edge detail's build-up (LAMB T688): the gap between two neighbouring lines across
/// the wall, or several merged ([`detail_layers`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DetailLayer {
    /// The CAD layer; empty for a cavity (LAMB T830).
    pub layer: String,
    /// The layer's smaller offset, mm from the reference face.
    pub offset: f64,
    /// Across the wall, mm; 0 only in a detail whose lines all lie at one offset.
    pub thickness: f64,
}

impl DetailLayer {
    /// `<whole mm> <name>`, or the name alone at zero thickness; a cavity's name is `cavity`,
    /// whatever `name` is.
    pub fn text(&self, name: &str) -> String {
        let name = if self.layer.is_empty() { "cavity" } else { name };
        if self.thickness.round() == 0.0 { name.to_owned() } else { format!("{:.0} {name}", self.thickness) }
    }
}

/// The build-up of the edge detail `detail` (LAMB T688, T823), smallest offset first: the gaps
/// between its bands ([`edge_bands`] over `detail_lines`), as [`band_layers`] names them, so one
/// layer may be listed twice; the drawing's stock sizes say which layers are sheets (LAMB T847). A corner reference is `Err("corner detail")`; no reference is an
/// error too.
pub fn detail_layers(d: &Drawing, detail: Id) -> Result<Vec<DetailLayer>, String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    if r.corner.is_some() {
        return Err("corner detail".to_owned());
    }
    let lines = detail_lines(d, detail, &r.handles())?;
    let sizes = read_document(d).map_err(|e| e.to_string())?.stock_sizes;
    let sheets = |layer: &str, gaps: &[DetailLayer]| are_sheets(stocksize::size_of(&sizes, layer), gaps);
    Ok(band_layers(edge_bands(d, detail, &r, (r.from, r.to), &lines)?.0, sheets))
}

/// Whether `e` draws a closed outline: one that is closed, or ends where it starts.
pub(crate) fn is_outline(e: &Entity) -> bool {
    let Ok(poly) = to_polyline(e).map(|c| c.polyline) else { return false };
    let near = |p: Point2| (p.x - poly.start.x).hypot(p.y - poly.start.y) <= TOLERANCE.coincidence_mm;
    let ends_at_start = poly.segments.len() > 1 && poly.segments.last().is_some_and(|s| near(s.to));
    poly.closed || ends_at_start
}

/// The build-up along the face arm (`from → to`) of the corner detail `detail` and the arm's frame (LAMB
/// T865), read as [`detail_layers`] reads an edge detail's, with the bends of an open polyline taken
/// apart: a layer's line may turn the corner. Closed outlines are members, not bands. No reference,
/// no bands or an ambiguous wall side is an error.
pub(crate) fn face_arm_layers(d: &Drawing, detail: Id) -> Result<(DetailFrame, Vec<DetailLayer>), String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    let block = d.block(&view_block_name(detail)).ok_or("detail has no block")?;
    let (reference, repeated) = (r.handles(), repeat_members(d, detail)?);
    let open: Vec<cadcraft_doc::Handle> = block
        .entities
        .iter()
        .filter(|e| !reference.contains(&e.handle) && !repeated.contains(&e.handle) && !is_outline(e))
        .map(|e| e.handle)
        .collect();
    let lines = member_segments(d, detail, &open);
    let frame = detail_frame((r.from, r.to), &lines)?;
    let sizes = read_document(d).map_err(|e| e.to_string())?.stock_sizes;
    let sheets = |layer: &str, gaps: &[DetailLayer]| are_sheets(stocksize::size_of(&sizes, layer), gaps);
    let arm = DetailRef { corner: None, ..r };
    Ok((frame, band_layers(edge_bands(d, detail, &arm, (r.from, r.to), &lines)?.0, sheets)))
}

/// The thickest that equal neighbouring gaps on a layer with no stock size may be and still be
/// boards, mm (LAMB T847).
const MAX_BOARD_MM: f64 = 30.0;

/// Whether the neighbouring `gaps` on one layer bought in `size` are sheets face to face, not one
/// member with lines inside it (LAMB T847): bought in sheets they are, by length they are not, and
/// with no size they are when equal and each at most [`MAX_BOARD_MM`].
fn are_sheets(size: Option<StockSize>, gaps: &[DetailLayer]) -> bool {
    match size {
        Some(StockSize::Sheet { .. }) => true,
        Some(StockSize::Stick { .. }) => false,
        None => {
            let (thin, thick) = gaps.iter().fold((f64::INFINITY, 0.0_f64), |(lo, hi), g| (lo.min(g.thickness), hi.max(g.thickness)));
            thick - thin <= TOLERANCE.coincidence_mm && thick <= MAX_BOARD_MM + TOLERANCE.coincidence_mm
        }
    }
}

/// One offset across the wall and the layers with a line there; none for a bare reference.
struct BandPosition {
    offset: f64,
    layers: Vec<String>,
}

/// The layers `bands` bound, smallest offset first (LAMB T823). Bands within
/// `TOLERANCE.coincidence_mm` are one position; the reference (offset 0) is one too, unless it is
/// bare and the lines either side of it share a layer. Each gap between neighbouring positions is
/// one layer: one with a line at both ends (of several, the one with
/// fewest lines at the next positions either way), else that of the line closing it, the end farther from
/// the reference (of several there, one without a line at the next position out, whose own gap that
/// is). Where every layer at the closing end goes on to the next position, that end is a near face
/// and the gap before it is a cavity (LAMB T830), listed with an empty layer and never merged; but
/// a gap as thick as the one beyond is another sheet of the closing layer, and a gap from a bare
/// reference belongs to the closing layer. Neighbouring gaps on one layer with only that layer's lines
/// between them merge, unless `sheets` says of the layer and those gaps that they are boards face to
/// face (LAMB T847). Bands all at one position are listed with thickness 0.
fn band_layers(mut bands: Vec<Band>, sheets: impl Fn(&str, &[DetailLayer]) -> bool) -> Vec<DetailLayer> {
    bands.sort_by(|a, b| a.offset.total_cmp(&b.offset).then_with(|| a.layer.cmp(&b.layer)));
    let mut at: Vec<BandPosition> = Vec::new();
    for b in &bands {
        match at.last_mut().filter(|p| b.offset - p.offset <= TOLERANCE.coincidence_mm) {
            Some(p) if p.layers.contains(&b.layer) => {}
            Some(p) => p.layers.push(b.layer.clone()),
            None => at.push(BandPosition { offset: b.offset, layers: vec![b.layer.clone()] }),
        }
    }
    if at.len() < 2 {
        return bands.into_iter().map(|b| DetailLayer { layer: b.layer, offset: b.offset, thickness: 0.0 }).collect();
    }
    // Of several layers at both ends of the gap after `i`, the one with fewest lines at the positions
    // next to it: gypsum on both faces of a stud is at both of the stud's, and has its own gaps.
    let owner = |at: &[BandPosition], i: usize| {
        let (a, b) = (at.get(i)?, at.get(i + 1)?);
        let beside = [i.checked_sub(1).and_then(|j| at.get(j)), at.get(i + 2)];
        let elsewhere = |l: &&String| beside.iter().flatten().filter(|p| p.layers.contains(l)).count();
        a.layers.iter().filter(|l| b.layers.contains(l)).min_by_key(elsewhere).cloned()
    };
    if !at.iter().any(|p| p.offset.abs() <= TOLERANCE.coincidence_mm) {
        let i = at.partition_point(|p| p.offset < 0.0);
        let across = i.checked_sub(1).and_then(|j| at.get(j)).zip(at.get(i)).is_some_and(|(a, b)| a.layers.iter().any(|l| b.layers.contains(l)));
        if !across {
            at.insert(i, BandPosition { offset: 0.0, layers: Vec::new() });
        }
    }
    // The gaps, those on one layer with nothing else between them together.
    let mut groups: Vec<Vec<DetailLayer>> = Vec::new();
    for (i, pair) in at.windows(2).enumerate() {
        let [a, b] = pair else { continue };
        // The end that closes the gap, and the position past it.
        let (near, closing, next) = if a.offset + b.offset >= 0.0 { (a, b, at.get(i + 2)) } else { (b, a, i.checked_sub(1).and_then(|j| at.get(j))) };
        let ends_here = |l: &&String| !next.is_some_and(|n| n.layers.contains(l));
        let same_sheet = |n: &BandPosition| ((n.offset - closing.offset).abs() - (b.offset - a.offset)).abs() <= TOLERANCE.coincidence_mm;
        let cavity = !near.layers.is_empty() && next.is_some_and(|n| !same_sheet(n));
        let layer = owner(&at, i)
            .or_else(|| closing.layers.iter().find(ends_here).cloned())
            .or_else(|| if cavity { Some(String::new()) } else { closing.layers.first().cloned() });
        let Some(layer) = layer else { continue };
        let joined = a.layers == [layer.as_str()];
        let gap = DetailLayer { layer, offset: a.offset, thickness: b.offset - a.offset };
        match groups.last_mut().filter(|g| joined && g.last().is_some_and(|l| l.layer == gap.layer)) {
            Some(g) => g.push(gap),
            None => groups.push(vec![gap]),
        }
    }
    let mut out: Vec<DetailLayer> = Vec::new();
    for gaps in groups {
        match gaps.as_slice() {
            [first, .., last] if !sheets(&first.layer, &gaps) => {
                out.push(DetailLayer { thickness: last.offset + last.thickness - first.offset, ..first.clone() });
            }
            _ => out.extend(gaps),
        }
    }
    out
}

/// Every straight segment of the `members` of `detail`'s block (each through [`to_polyline`], open
/// or closed; bulged segments and entities it refuses are skipped), with the member's layer.
fn member_segments(d: &Drawing, detail: Id, members: &[cadcraft_doc::Handle]) -> Vec<(Point2, Point2, String)> {
    let Some(block) = d.block(&view_block_name(detail)) else { return Vec::new() };
    let mut out = Vec::new();
    for e in block.entities.iter().filter(|e| members.contains(&e.handle)) {
        let Ok(c) = to_polyline(e) else { continue };
        let poly = c.polyline;
        let mut at = poly.start;
        for seg in &poly.segments {
            if seg.bulge == 0.0 {
                out.push((at, seg.to, e.common.layer.clone()));
            }
            at = seg.to;
        }
        if poly.closed && at != poly.start {
            out.push((at, poly.start, e.common.layer.clone()));
        }
    }
    out
}

/// How far beyond a run's half-width a `datum` line may sit and still be that run's grid line
/// (LAMB T477).
const GRID_REACH_MM: f64 = 50.0;

/// The signed distance `h` from `run`'s centreline, toward the side `outside_left` names, of the
/// run's grid line (LAMB T477): on a straight run, the straight `datum`-role segment in `view`
/// parallel to the run (within `TOLERANCE.angle_deg`), overlapping its along-extent and within
/// `width/2 +` [`GRID_REACH_MM`] of the centreline, nearest it. On an arc run (LAMB T582), the
/// `datum` arc segment concentric with it (centre within `TOLERANCE.grouping_mm`), sharing more
/// than `TOLERANCE.angle_deg` of its angular span and with radius within that reach of the
/// centreline's, `h` the radius difference toward the outside. Straight datum segments never match
/// an arc run, nor arcs a straight one. Two at the same distance on opposite sides are ambiguous.
fn run_grid_offset(d: &Drawing, view: Id, run: &WallRun, outside_left: bool) -> Result<f64, String> {
    use lamb_core::derivation::read::ProjectRead;
    let (from, to) = match run.centreline {
        RunCurve::Line { from, to } => (from, to),
        RunCurve::Arc { center, radius, start_angle, sweep } => {
            return arc_grid_offset(d, view, run, outside_left, (center, radius, start_angle, sweep));
        }
    };
    let len = (to.x - from.x).hypot(to.y - from.y);
    if len <= TOLERANCE.coincidence_mm {
        return Err("no grid line on the run".into());
    }
    let u = Point2 { x: (to.x - from.x) / len, y: (to.y - from.y) / len };
    let out = if outside_left { Point2 { x: -u.y, y: u.x } } else { Point2 { x: u.y, y: -u.x } };
    let max_sin = TOLERANCE.angle_deg.to_radians().sin();
    let reach = run.width / 2.0 + GRID_REACH_MM;
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let mut found: Vec<f64> = Vec::new();
    for e in p.entities(view) {
        if p.role_of(&e) != lamb_core::model::entities::LineRole::Datum {
            continue;
        }
        let Some(poly) = e.polyline.as_deref() else { continue };
        let mut at = poly.start;
        for seg in &poly.segments {
            let (a, b) = (at, seg.to);
            at = seg.to;
            if seg.bulge != 0.0 {
                continue;
            }
            let (lx, ly) = (b.x - a.x, b.y - a.y);
            let l = lx.hypot(ly);
            if l <= TOLERANCE.coincidence_mm || (u.x * ly - u.y * lx).abs() / l > max_sin {
                continue;
            }
            let along = |q: Point2| (q.x - from.x) * u.x + (q.y - from.y) * u.y;
            let (ta, tb) = (along(a), along(b));
            if ta.min(tb).max(0.0) >= ta.max(tb).min(len) {
                continue;
            }
            let (mx, my) = ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            let h = (mx - from.x) * out.x + (my - from.y) * out.y;
            if h.abs() <= reach {
                found.push(h);
            }
        }
    }
    nearest_grid(found)
}

/// The nearest of the candidate grid offsets `found`, or why none is the run's grid line.
fn nearest_grid(mut found: Vec<f64>) -> Result<f64, String> {
    found.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
    match found.as_slice() {
        [] => Err("no grid line on the run".into()),
        [h, rest @ ..] => {
            let tie = rest.iter().any(|k| (k.abs() - h.abs()).abs() <= TOLERANCE.coincidence_mm && (k - h).abs() > TOLERANCE.coincidence_mm);
            if tie { Err("ambiguous grid line".into()) } else { Ok(*h) }
        }
    }
}

/// [`run_grid_offset`] on an arc run whose centreline is `(center, radius, start_angle, sweep)`.
fn arc_grid_offset(d: &Drawing, view: Id, run: &WallRun, outside_left: bool, arc: (Point2, f64, f64, f64)) -> Result<f64, String> {
    use lamb_core::derivation::read::ProjectRead;
    use std::f64::consts::TAU;
    let (center, radius, start_angle, sweep) = arc;
    let o = if outside_left == (sweep > 0.0) { -1.0 } else { 1.0 };
    // The run's span as a counter-clockwise interval [lo, lo + span].
    let (lo, span) = if sweep > 0.0 { (start_angle, sweep) } else { (start_angle + sweep, -sweep) };
    let reach = run.width / 2.0 + GRID_REACH_MM;
    let min_overlap = TOLERANCE.angle_deg.to_radians();
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let mut found: Vec<f64> = Vec::new();
    for e in p.entities(view) {
        if p.role_of(&e) != lamb_core::model::entities::LineRole::Datum {
            continue;
        }
        let Some(poly) = e.polyline.as_deref() else { continue };
        let mut at = poly.start;
        for seg in &poly.segments {
            let (a, b) = (at, seg.to);
            at = seg.to;
            let Some(g) = lamb_core::geometry::polyline::arc_from_bulge(a, b, seg.bulge) else { continue };
            if (g.center.x - center.x).hypot(g.center.y - center.y) > TOLERANCE.grouping_mm {
                continue;
            }
            let (g_lo, g_span) = if g.ccw {
                (g.start_angle, (g.end_angle - g.start_angle).rem_euclid(TAU))
            } else {
                (g.end_angle, (g.start_angle - g.end_angle).rem_euclid(TAU))
            };
            let rel = (g_lo - lo).rem_euclid(TAU);
            let shared = (span.min(rel + g_span) - rel).max(0.0) + span.min(rel + g_span - TAU).max(0.0);
            if shared <= min_overlap {
                continue;
            }
            let h = o * (g.radius - radius);
            if h.abs() <= reach {
                found.push(h);
            }
        }
    }
    nearest_grid(found)
}

/// The reference line and run face `run_lines` lays a detail from. A face reference is itself; a
/// structural-centre reference (LAMB T476) is moved across onto the detail's farthest band, on
/// [`detail_frame`]'s wall side, and laid from the exterior face — that band then sits on the face
/// and the frame turns toward the interior. A tie is [`detail_frame`]'s ambiguity error. A grid
/// reference (LAMB T477) is moved against the wall side by `s = width/2 − h` ([`run_grid_offset`])
/// and laid from the exterior face, so the reference line lands on the run's grid line — on an arc
/// run (LAMB T582) its concentric datum arc, the shift being in the detail's own space.
fn laid_reference(
    d: &Drawing,
    view: Id,
    run: &WallRun,
    sides: &lamb_core::derivation::wall_spaces::RunSides,
    r: &DetailRef,
    lines: &[(Point2, Point2, String)],
) -> Result<((Point2, Point2), FaceRef), String> {
    match r.kind {
        DetailRefKind::ExteriorFace => Ok(((r.from, r.to), FaceRef::Exterior)),
        DetailRefKind::InteriorFace => Ok(((r.from, r.to), FaceRef::Interior)),
        DetailRefKind::Grid => {
            let outside_left = lamb_core::derivation::wall_spaces::outside_on_left(sides).ok_or("no single exterior side")?;
            let s = run.width / 2.0 - run_grid_offset(d, view, run, outside_left)?;
            let frame = detail_frame((r.from, r.to), lines)?;
            let shift = |p: Point2| Point2 { x: p.x - frame.into.x * s, y: p.y - frame.into.y * s };
            let laid = (shift(r.from), shift(r.to));
            if detail_frame(laid, lines).map(|f| f.into) != Ok(frame.into) {
                return Err("grid offset flips the detail's wall side".into());
            }
            Ok((laid, FaceRef::Exterior))
        }
        DetailRefKind::StructuralCentre => {
            let frame = detail_frame((r.from, r.to), lines)?;
            let far = detail_bands((r.from, r.to), lines)?.iter().map(|b| b.offset).fold(0.0, f64::max);
            let shift = |p: Point2| Point2 { x: p.x + frame.into.x * far, y: p.y + frame.into.y * far };
            Ok(((shift(r.from), shift(r.to)), FaceRef::Exterior))
        }
    }
}

/// One run's lines from `detail` (bands, then each repeat's copies), how many of them are bands, the
/// line count of each copy, its width conflict, the face it was laid from, its band hatches, each
/// copy's repeat-member hatches ([`repeat_hatches`], straight runs only) and whether the first band is
/// the reference's drawn face, or why not.
#[allow(clippy::type_complexity)]
fn run_lines(
    d: &Drawing,
    view: Id,
    detail: Id,
    run: &lamb_core::derivation::walls::WallRun,
    sides: &lamb_core::derivation::wall_spaces::RunSides,
) -> Result<(Vec<AssemblyLine>, usize, Vec<usize>, Option<WidthConflict>, FaceRef, Vec<BandHatch>, Vec<Vec<(String, Hatch)>>, bool), String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    let lines = detail_lines(d, detail, &r.handles())?;
    let (reference, face) = laid_reference(d, view, run, sides, &r, &lines)?;
    let (bands, face_band) = edge_bands(d, detail, &r, reference, &lines)?;
    let frame = detail_frame(reference, &lines)?;
    let mut laid = lay_bands(run, sides, face, &bands)?;
    let n = laid.len();
    let grid = crate::studgrid::run_grid(d, view, run);
    let straight = matches!(run.centreline, RunCurve::Line { .. });
    let mut copies = Vec::new();
    let mut copy_hatches = Vec::new();
    for rep in detail_repeats(d, detail)? {
        let members = member_segments(d, detail, &rep.members);
        if members.is_empty() {
            continue;
        }
        let hatches = if straight { repeat_hatches(d, detail, &rep.members, &frame, &members) } else { Vec::new() };
        let mut with_points = members.clone();
        for (layer, h) in &hatches {
            for v in h.loops.iter().flat_map(|l| &l.vertices) {
                let p = Point2 { x: v.p.x, y: v.p.y };
                with_points.push((p, p, layer.clone()));
            }
        }
        let copy = lay_repeat(run, sides, face, &frame, &with_points, rep.pitch, grid.as_ref())?;
        for c in copy.chunks_exact(with_points.len()) {
            laid.extend_from_slice(&c[..members.len()]);
            copies.push(members.len());
            copy_hatches.push(copy_hatch(&hatches, &c[members.len()..]));
        }
    }
    move_studs(&mut laid[n..], &copies, &mut copy_hatches, run, &crate::studgrid::stud_moves(d, view, run));
    let hatches = match run.centreline {
        RunCurve::Arc { .. } => Vec::new(),
        RunCurve::Line { .. } => band_hatches(d, detail, run, sides, face, &frame, &bands)?,
    };
    Ok((laid, n, copies, width_conflict(run, face, &bands), face, hatches, copy_hatches, face_band))
}

/// LAMB T464: each stud-move point, in order, shifts the not-yet-moved repeat copy whose centre
/// along straight `run` is nearest it (ties → the lower index) so that its centre sits at the point.
/// `lines` are the copies' lines, `copies` their line counts; a moved copy's `hatches` entry (indexed
/// like `copies`) moves with it. Arc runs or no copies: inert.
fn move_studs(lines: &mut [AssemblyLine], copies: &[usize], hatches: &mut [Vec<(String, Hatch)>], run: &WallRun, moves: &[Point2]) {
    let RunCurve::Line { from, to } = run.centreline else { return };
    let len = (to.x - from.x).hypot(to.y - from.y);
    if len <= 0.0 || moves.is_empty() {
        return;
    }
    let u = Point2 { x: (to.x - from.x) / len, y: (to.y - from.y) / len };
    let along = |p: Point2| (p.x - from.x) * u.x + (p.y - from.y) * u.y;
    let mut ranges = Vec::with_capacity(copies.len());
    let mut at = 0;
    for &c in copies {
        ranges.push((at.min(lines.len()), (at + c).min(lines.len())));
        at += c;
    }
    let centre = |ls: &[AssemblyLine]| {
        let ts = ls.iter().flat_map(|l| [along(l.from), along(l.to)]);
        (ts.clone().fold(f64::INFINITY, f64::min) + ts.fold(f64::NEG_INFINITY, f64::max)) / 2.0
    };
    let mut moved = vec![false; ranges.len()];
    for &q in moves {
        let t_p = along(q);
        let best = ranges
            .iter()
            .enumerate()
            .filter(|&(i, &(a, b))| !moved[i] && b > a)
            .map(|(i, &(a, b))| (i, centre(&lines[a..b])))
            .min_by(|x, y| (x.1 - t_p).abs().total_cmp(&(y.1 - t_p).abs()).then(x.0.cmp(&y.0)));
        let Some((i, t_c)) = best else { continue };
        moved[i] = true;
        let (dx, dy) = ((t_p - t_c) * u.x, (t_p - t_c) * u.y);
        let (a, b) = ranges[i];
        for l in &mut lines[a..b] {
            l.from = Point2 { x: l.from.x + dx, y: l.from.y + dy };
            l.to = Point2 { x: l.to.x + dx, y: l.to.y + dy };
        }
        for (_, h) in hatches.get_mut(i).into_iter().flatten() {
            h.origin = Vec2::new(h.origin.x + dx, h.origin.y + dy);
            for v in h.loops.iter_mut().flat_map(|l| &mut l.vertices) {
                v.p = Vec2::new(v.p.x + dx, v.p.y + dy);
            }
        }
    }
}

/// Every run of `plan`'s wall graph, in graph order, with its detail's bands laid along it — mitred
/// at undetailed two-arm junctions, and butted at undetailed T junctions, when `plan` is in the document's `mitre_plans`.
pub fn assembly_lines(d: &Drawing, plan: Id) -> Result<Vec<RunAssembly>, String> {
    let (details, corners) = resolve_view_details(d, plan)?;
    let mitre = read_document(d).map_err(|e| e.to_string())?.mitre_plans.contains(&plan);
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let (graph, sides) = graph_and_sides(&p, plan);
    let mut runs: Vec<RunAssembly> = graph
        .runs
        .iter()
        .zip(&sides.runs)
        .zip(&details)
        .enumerate()
        .map(|(i, ((run, side), resolved))| {
            let skip = |why: &str, detail: Option<Id>| RunAssembly {
                run: i,
                detail,
                lines: Vec::new(),
                bands: 0,
                copies: Vec::new(),
                face_band: false,
                skipped: Some(why.into()),
                conflict: None,
                face: None,
                hatches: Vec::new(),
                copy_hatches: Vec::new(),
            };
            let id = match resolved {
                RunDetail::Tagged(id) | RunDetail::Spread(id) | RunDetail::Gap(id) => id,
                RunDetail::Conflict => return skip("conflict", None),
                RunDetail::Untyped => return skip("untyped", None),
            };
            let Ok(detail) = id.parse::<u64>().map(Id) else { return skip("detail id is not a number", None) };
            match run_lines(d, plan, detail, run, side) {
                Ok((lines, bands, copies, conflict, face, hatches, copy_hatches, face_band)) => RunAssembly {
                    run: i,
                    detail: Some(detail),
                    lines,
                    bands,
                    copies,
                    face_band,
                    skipped: None,
                    conflict,
                    face: Some(face),
                    hatches,
                    copy_hatches,
                },
                Err(e) => skip(&e, Some(detail)),
            }
        })
        .collect();
    if mitre {
        for (j, corner) in graph.junctions.iter().zip(&corners) {
            if !matches!(corner, RunDetail::Untyped | RunDetail::Conflict) {
                continue;
            }
            if let Some(bisector) = junction_bisector(j) {
                for arm in &j.arms {
                    let Some(r) = runs.get_mut(arm.run).filter(|r| r.skipped.is_none()) else { continue };
                    let n = r.bands;
                    for l in &mut r.lines[..n] {
                        mitre_end(l, arm.end, j.point, bisector);
                    }
                }
            } else if let Some((b, point, dir)) = tee_butt(j, &graph.runs) {
                let arm = &j.arms[b];
                let Some(r) = runs.get_mut(arm.run).filter(|r| r.skipped.is_none()) else { continue };
                let n = r.bands;
                let circle = tee_face_circle(j, &graph.runs);
                for l in &mut r.lines[..n] {
                    match circle {
                        Some((center, radius)) => end_on_circle(l, arm.end, center, radius),
                        None => mitre_end(l, arm.end, point, dir),
                    }
                }
            }
        }
    }
    // A placed detail trims its runs as far as its member lines reach: its reference's drawn faces may
    // be longer, and would take studs out of the run beside it (LAMB T816).
    for c in corner_assembly(d, plan)?.iter().filter(|c| c.skipped.is_none()) {
        let Some(j) = graph.junctions.get(c.junction) else { continue };
        let lines = c.member_lines();
        for (i, reach) in corner_reach(j, &graph.runs, &lines).into_iter().enumerate() {
            let Some(u) = arm_direction(j, &graph.runs, i).filter(|_| reach > 0.0) else { continue };
            let Some(r) = runs.get_mut(j.arms[i].run).filter(|r| r.skipped.is_none()) else { continue };
            trim_run(r, j.point, u, reach);
        }
        for (i, reach) in corner_arc_reach(j, &graph.runs, &lines).into_iter().enumerate() {
            let arm = &j.arms[i];
            let Some((center, end, toward)) = graph.runs.get(arm.run).and_then(|run| arc_end(run, arm.end)).filter(|_| reach > 0.0) else { continue };
            let Some(r) = runs.get_mut(arm.run).filter(|r| r.skipped.is_none()) else { continue };
            trim_arc_run(r, center, end, toward, reach);
        }
    }
    for o in opening_assembly(d, plan)?.iter().filter(|o| o.skipped.is_none()) {
        let Some(b) = graph.bridges.get(o.bridge) else { continue };
        let lines = o.member_lines();
        let half = lines.len() / 2;
        let ends: Vec<((usize, RunEnd), Point2, &[AssemblyLine])> = match o.end {
            None => vec![(b.a, b.from, &lines[..half]), (b.b, b.to, &lines[half..])],
            Some(false) => vec![(b.a, b.from, &lines[..])],
            Some(true) => vec![(b.b, b.to, &lines[..])],
        };
        for (key, point, lines) in ends {
            trim_jamb(&mut runs, &graph.runs, key, point, lines);
        }
    }
    for e in end_assembly(d, plan)?.iter().filter(|e| e.skipped.is_none()) {
        let Some(&(i, end)) = graph.free_ends.get(e.end) else { continue };
        let Some(run) = graph.runs.get(i) else { continue };
        trim_jamb(&mut runs, &graph.runs, (i, end), run_end_point(&run.centreline, end), &e.member_lines());
    }
    Ok(runs)
}

/// Trims run `key.0`'s laid lines back to a jamb-placed detail's reach at its `key.1` end, `point`
/// being that end's centreline point — an opening jamb's or a free end's (LAMB T617).
fn trim_jamb(runs: &mut [RunAssembly], graph_runs: &[WallRun], (i, end): (usize, RunEnd), point: Point2, lines: &[AssemblyLine]) {
    if let Some((center, a, toward)) = graph_runs.get(i).and_then(|run| arc_end(run, end)) {
        let reach = jamb_arc_reach(&graph_runs[i], end, lines);
        if let Some(r) = runs.get_mut(i).filter(|r| r.skipped.is_none() && reach > 0.0) {
            trim_arc_run(r, center, a, toward, reach);
        }
        return;
    }
    let Some(RunCurve::Line { from, to }) = graph_runs.get(i).map(|r| r.centreline) else { return };
    let len = (to.x - from.x).hypot(to.y - from.y);
    if len <= 0.0 {
        return;
    }
    let s = if end == RunEnd::End { 1.0 } else { -1.0 };
    let t = Point2 { x: s * (to.x - from.x) / len, y: s * (to.y - from.y) / len };
    let reach = jamb_reach(point, t, lines);
    if let Some(r) = runs.get_mut(i).filter(|r| r.skipped.is_none() && reach > 0.0) {
        trim_run(r, point, Point2 { x: -t.x, y: -t.y }, reach);
    }
}

/// Clips `r`'s band lines to `reach` along `u` from `node` ([`trim_to_reach`], dropping those wholly
/// inside, with any hatch between them) and drops every repeat copy with a line end inside it, with
/// its hatches.
fn trim_run(r: &mut RunAssembly, node: Point2, u: Point2, reach: f64) {
    let limit = reach - TOLERANCE.coincidence_mm;
    let inside = |p: Point2| (p.x - node.x) * u.x + (p.y - node.y) * u.y < limit;
    let mut rest = r.lines.split_off(r.bands);
    let mut kept = Vec::with_capacity(r.lines.len());
    r.lines.retain_mut(|l| {
        let keep = trim_to_reach(l, node, u, reach);
        kept.push(keep);
        keep
    });
    r.bands = r.lines.len();
    r.face_band &= kept.first().is_some_and(|k| *k);
    let kept_index = |band: usize| kept.get(band).copied().unwrap_or(false).then(|| kept.iter().take(band).filter(|k| **k).count());
    r.hatches.retain_mut(|h| match (kept_index(h.from_band), kept_index(h.to_band)) {
        (Some(from), Some(to)) => {
            h.from_band = from;
            h.to_band = to;
            true
        }
        _ => false,
    });
    let mut copies = Vec::new();
    let mut copy_hatches = Vec::new();
    let mut hatches = std::mem::take(&mut r.copy_hatches).into_iter();
    for n in std::mem::take(&mut r.copies) {
        let copy: Vec<AssemblyLine> = rest.drain(..n.min(rest.len())).collect();
        let h = hatches.next().unwrap_or_default();
        if !copy.iter().any(|l| inside(l.from) || inside(l.to)) {
            r.lines.extend(copy);
            copies.push(n);
            copy_hatches.push(h);
        }
    }
    r.lines.extend(rest);
    r.copies = copies;
    r.copy_hatches = copy_hatches;
}

/// The angular [`trim_run`] for an arc run (LAMB T571): angles are about `center` from the run's
/// junction end at `end_angle`, positive in the `toward` (±1) sense into the run. Each arc band
/// line's end nearer that end, if inside `reach`, moves along its own circle to `end_angle +
/// toward·reach`; a band whose span would fall to `TOLERANCE.angle_deg` or less is dropped. Every
/// repeat copy with a line end inside the reached sector is dropped whole.
fn trim_arc_run(r: &mut RunAssembly, center: Point2, end_angle: f64, toward: f64, reach: f64) {
    use std::f64::consts::TAU;
    let tol = TOLERANCE.angle_deg.to_radians();
    let delta = |p: Point2| arc_delta(center, end_angle, toward, p);
    let at = |radius: f64| {
        let a = end_angle + toward * reach;
        Point2 { x: center.x + radius * a.cos(), y: center.y + radius * a.sin() }
    };
    let mut rest = r.lines.split_off(r.bands);
    let keep = |l: &mut AssemblyLine| {
        let Some(arc) = l.arc else { return true };
        let ang = |p: Point2| (p.y - center.y).atan2(p.x - center.x);
        let span = if arc.ccw { ang(l.to) - ang(l.from) } else { ang(l.from) - ang(l.to) }.rem_euclid(TAU);
        let (df, dt) = (delta(l.from), delta(l.to));
        let from_near = df.abs() <= dt.abs();
        let near = if from_near { df } else { dt };
        if near >= reach - tol {
            return true;
        }
        if span - (reach - near) <= tol {
            return false;
        }
        let q = at(arc.radius);
        if from_near {
            l.from = q;
        } else {
            l.to = q;
        }
        true
    };
    let mut kept = Vec::with_capacity(r.lines.len());
    r.lines.retain_mut(|l| {
        let k = keep(l);
        kept.push(k);
        k
    });
    r.bands = r.lines.len();
    r.face_band &= kept.first().is_some_and(|k| *k);
    let inside = |p: Point2| {
        let d = delta(p);
        d > -reach && d < reach - tol
    };
    let mut copies = Vec::new();
    let mut copy_hatches = Vec::new();
    let mut hatches = std::mem::take(&mut r.copy_hatches).into_iter();
    for n in std::mem::take(&mut r.copies) {
        let copy: Vec<AssemblyLine> = rest.drain(..n.min(rest.len())).collect();
        let h = hatches.next().unwrap_or_default();
        if !copy.iter().any(|l| inside(l.from) || inside(l.to)) {
            r.lines.extend(copy);
            copies.push(n);
            copy_hatches.push(h);
        }
    }
    r.lines.extend(rest);
    r.copies = copies;
    r.copy_hatches = copy_hatches;
}

/// One junction's placed corner detail, or why it was not placed.
#[derive(Clone, Debug, PartialEq)]
pub struct CornerAssembly {
    /// Index into the view's wall-graph junctions.
    pub junction: usize,
    pub detail: Option<Id>,
    pub lines: Vec<AssemblyLine>,
    /// How many lines at the end of `lines` are the reference's drawn faces ([`drawn_faces`], LAMB T816).
    pub faces: usize,
    /// The detail's hatches placed with its lines (LAMB T691), with their layers; empty when skipped.
    pub hatches: Vec<(String, Hatch)>,
    pub skipped: Option<String>,
}

impl CornerAssembly {
    /// `lines` without the reference's drawn faces: those that can be a framing member (LAMB T816).
    pub fn member_lines(&self) -> Vec<AssemblyLine> {
        without_faces(&self.lines, self.faces, 1)
    }
}

/// The face, per-arm insets and `outward` flag a corner or jamb detail is placed with
/// ([`place_corner`], [`place_opening`]; LAMB T490), mirroring [`laid_reference`]'s edge rule.
/// `arms` names each arm's run (`None`: inset 0). A face reference is that face, no insets. A
/// structural-centre reference is laid from the exterior face with every inset the detail's
/// farthest band offset, outward — that band then sits on each arm's exterior face. A grid
/// reference is laid from the exterior face with each arm inset `width/2 − h`
/// ([`run_grid_offset`]), so the reference lands on that arm's grid line — an arc arm's its
/// concentric datum arc (LAMB T582).
fn junction_placement(
    d: &Drawing,
    view: Id,
    r: &DetailRef,
    lines: &[(Point2, Point2, String)],
    arms: &[Option<usize>],
    runs: &[WallRun],
    sides: &[lamb_core::derivation::wall_spaces::RunSides],
) -> Result<(FaceRef, Vec<f64>, bool), String> {
    match r.kind {
        DetailRefKind::ExteriorFace => Ok((FaceRef::Exterior, Vec::new(), false)),
        DetailRefKind::InteriorFace => Ok((FaceRef::Interior, Vec::new(), false)),
        DetailRefKind::StructuralCentre => {
            let far = detail_bands((r.from, r.to), lines)?.iter().map(|b| b.offset).fold(0.0, f64::max);
            Ok((FaceRef::Exterior, vec![far; arms.len()], true))
        }
        DetailRefKind::Grid => {
            let mut insets = Vec::new();
            for arm in arms {
                let Some(i) = *arm else {
                    insets.push(0.0);
                    continue;
                };
                let run = runs.get(i).ok_or("junction arm names no run")?;
                let side = sides.get(i).ok_or("junction arm has no sides")?;
                let outside_left = lamb_core::derivation::wall_spaces::outside_on_left(side).ok_or("no single exterior side")?;
                insets.push(run.width / 2.0 - run_grid_offset(d, view, run, outside_left)?);
            }
            Ok((FaceRef::Exterior, insets, false))
        }
    }
}

/// The lines a corner, jamb or end placement of `detail` lays: every straight segment of its block
/// except the reference `r`, which alone decide the frame and the insets, and the reference's arms
/// that are drawn faces ([`drawn_faces`]), placed after them.
#[allow(clippy::type_complexity)]
fn junction_members(d: &Drawing, detail: Id, r: &DetailRef) -> Result<(Vec<(Point2, Point2, String)>, Vec<(Point2, Point2, String)>), String> {
    let block = d.block(&view_block_name(detail)).ok_or("detail has no block")?;
    let reference = r.handles();
    let repeated = repeat_members(d, detail)?;
    let mut others: Vec<cadcraft_doc::Handle> = block.entities.iter().map(|e| e.handle).filter(|h| !reference.contains(h)).collect();
    let lines = member_segments(d, detail, &others);
    others.retain(|h| !repeated.contains(h));
    let faces = drawn_faces(d, detail, r, &member_segments(d, detail, &others));
    Ok((lines, faces))
}

/// One corner detail's lines placed at junction `j`, or why not. At a four-arm (X) junction the
/// detail lays as an L in `quadrant` ([`place_corner_x`], LAMB T587), whose two arms alone take the
/// reference's insets; the quadrant's faces are the reference face whatever kind it names.
#[allow(clippy::too_many_arguments)]
fn corner_lines(
    d: &Drawing,
    view: Id,
    detail: Id,
    j: &lamb_core::derivation::wall_junctions::Junction,
    quadrant: Option<usize>,
    runs: &[WallRun],
    sides: &[lamb_core::derivation::wall_spaces::RunSides],
) -> Result<PlacedDetail, String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    let (lines, faces) = junction_members(d, detail, &r)?;
    let (members, drawn) = (lines.len() + faces.len(), faces.len());
    let hatches = junction_hatches(d, detail)?;
    let all: Vec<_> = lines.iter().cloned().chain(faces).chain(hatch_points(&hatches)).collect();
    if j.arms.len() == 4 {
        let k = quadrant.ok_or("pick the quadrant's corner, not the crossing")?;
        let (l, quadrant_sides) = x_corner(j, k, runs, sides)?;
        let arms = [Some(l.arms[0].run), Some(l.arms[1].run)];
        let (_, insets, outward) = junction_placement(d, view, &r, &lines, &arms, runs, &quadrant_sides)?;
        let inset = |i: usize| insets.get(i).copied().unwrap_or(0.0);
        let placed = place_corner_x(j, k, runs, sides, (r.from, r.to), &all, [inset(0), inset(1)], outward)?;
        let (placed, hatches) = split_placed(placed, members, &hatches);
        return Ok((placed, hatches, drawn));
    }
    // A T's branch arm carries no reference, so it needs no grid line.
    let branch = if j.arms.len() == 3 { lamb_core::derivation::assembly::tee_butt(j, runs).map(|(b, _, _)| b) } else { None };
    let arms: Vec<Option<usize>> = j.arms.iter().enumerate().map(|(k, a)| (Some(k) != branch).then_some(a.run)).collect();
    let (face, insets, outward) = junction_placement(d, view, &r, &lines, &arms, runs, sides)?;
    let placed = place_corner(j, runs, sides, face, (r.from, r.to), &all, &insets, outward)?;
    let (placed, hatches) = split_placed(placed, members, &hatches);
    Ok((placed, hatches, drawn))
}

/// Every junction of `view`'s wall graph whose corner detail resolves (`Tagged`, `Spread` or
/// `Gap`), in junction order, with that detail placed there ([`place_corner`]); a failure is the
/// entry's `skipped` reason, never an error of the view. At a four-arm (X) junction the detail
/// lays in the quadrant its tag tip sits in ([`x_quadrant`], LAMB T587): the junction's own corner
/// tag naming that detail, else — a spread or gap X — the first corner tag in block order naming it
/// at an X junction of the view.
pub fn corner_assembly(d: &Drawing, view: Id) -> Result<Vec<CornerAssembly>, String> {
    let (_, corners) = resolve_view_details(d, view)?;
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let (graph, sides) = graph_and_sides(&p, view);
    // Every corner tag attached to a junction: (junction, tip, detail id).
    let corner_tags: Vec<(usize, Point2, String)> = tags_in(d, view)?
        .into_iter()
        .filter(|(_, _, t)| t.corner)
        .filter_map(|(_, tip, t)| attach_junction(&graph, tip).map(|i| (i, tip, t.detail_view_id.0.to_string())))
        .collect();
    let quadrant_of = |i: usize, id: &str| {
        let own = corner_tags.iter().find(|t| t.0 == i && t.2 == id);
        let tag = own.or_else(|| corner_tags.iter().find(|t| t.2 == id && graph.junctions.get(t.0).is_some_and(|j| j.arms.len() == 4)))?;
        x_quadrant(graph.junctions.get(tag.0)?, tag.1)
    };
    let mut out = Vec::new();
    for (i, (j, corner)) in graph.junctions.iter().zip(&corners).enumerate() {
        let id = match corner {
            RunDetail::Tagged(id) | RunDetail::Spread(id) | RunDetail::Gap(id) => id,
            RunDetail::Conflict | RunDetail::Untyped => continue,
        };
        let skip = |why: String, detail: Option<Id>| CornerAssembly {
            junction: i,
            detail,
            lines: Vec::new(),
            faces: 0,
            hatches: Vec::new(),
            skipped: Some(why),
        };
        let Ok(detail) = id.parse::<u64>().map(Id) else {
            out.push(skip("detail id is not a number".into(), None));
            continue;
        };
        let quadrant = if j.arms.len() == 4 { quadrant_of(i, id) } else { None };
        out.push(match corner_lines(d, view, detail, j, quadrant, &graph.runs, &sides.runs) {
            Ok((lines, hatches, faces)) => CornerAssembly { junction: i, detail: Some(detail), lines, faces, hatches, skipped: None },
            Err(e) => skip(e, Some(detail)),
        });
    }
    Ok(out)
}

/// One opening bridge's placed jamb detail, or why it was not placed (LAMB T486).
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningAssembly {
    /// Index into the view's wall-graph bridges.
    pub bridge: usize,
    pub detail: Option<Id>,
    /// `None`: both jambs (a plan) — jamb `a`'s lines, then jamb `b`'s, the same count each.
    /// `Some(at_b)`: that end only — a section's head or sill (LAMB T505).
    pub end: Option<bool>,
    pub lines: Vec<AssemblyLine>,
    /// How many lines at the end of each jamb's are the reference's drawn faces ([`drawn_faces`], LAMB T816).
    pub faces: usize,
    /// The detail's hatches placed with its lines (LAMB T691), with their layers — in a plan jamb
    /// `a`'s, then jamb `b`'s; empty when skipped.
    pub hatches: Vec<(String, Hatch)>,
    pub skipped: Option<String>,
}

impl OpeningAssembly {
    /// `lines` without the reference's drawn faces: those that can be a framing member (LAMB T816).
    pub fn member_lines(&self) -> Vec<AssemblyLine> {
        without_faces(&self.lines, self.faces, if self.end.is_none() { 2 } else { 1 })
    }
}

/// One opening detail's lines placed at both jambs of `bridge`, a's then b's — or with `end:
/// Some(at_b)` at that end only — or why not.
fn opening_lines(
    d: &Drawing,
    view: Id,
    detail: Id,
    bridge: &OpeningBridge,
    end: Option<bool>,
    runs: &[WallRun],
    sides: &[lamb_core::derivation::wall_spaces::RunSides],
) -> Result<PlacedDetail, String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    let (lines, faces) = junction_members(d, detail, &r)?;
    let (members, drawn) = (lines.len() + faces.len(), faces.len());
    let hatches = junction_hatches(d, detail)?;
    let all: Vec<_> = lines.iter().cloned().chain(faces).chain(hatch_points(&hatches)).collect();
    let (face, insets, outward) = junction_placement(d, view, &r, &lines, &[Some(bridge.a.0), Some(bridge.b.0)], runs, sides)?;
    match end {
        None => {
            let [a, b] = place_opening(bridge, runs, sides, face, (r.from, r.to), &all, &insets, outward)?;
            let (mut lines_a, mut hatches_a) = split_placed(a, members, &hatches);
            let (lines_b, hatches_b) = split_placed(b, members, &hatches);
            lines_a.extend(lines_b);
            hatches_a.extend(hatches_b);
            Ok((lines_a, hatches_a, drawn))
        }
        Some(at_b) => {
            let inset = insets.get(usize::from(at_b)).copied().unwrap_or(0.0);
            let placed = place_opening_end(bridge, at_b, runs, sides, face, (r.from, r.to), &all, inset, outward)?;
            let (placed, hatches) = split_placed(placed, members, &hatches);
            Ok((placed, hatches, drawn))
        }
    }
}

/// Every opening bridge of `view`'s wall graph whose opening detail resolves (`Tagged`, `Spread` or
/// `Gap`), in bridge order, with that detail placed at both jambs ([`place_opening`]); a failure is
/// the entry's `skipped` reason, never an error of the view. In a vertical view each bridge end
/// resolves on its own ([`resolve_view_opening_ends`]) and has its own entry, a's before b's.
pub fn opening_assembly(d: &Drawing, view: Id) -> Result<Vec<OpeningAssembly>, String> {
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let (graph, sides) = graph_and_sides(&p, view);
    let resolved: Vec<(usize, Option<bool>, RunDetail)> = if view_direction(d, view) == lamb_core::model::CutDirection::Vertical {
        resolve_view_opening_ends(d, view)?.into_iter().enumerate().flat_map(|(i, [a, b])| [(i, Some(false), a), (i, Some(true), b)]).collect()
    } else {
        resolve_view_openings(d, view)?.into_iter().enumerate().map(|(i, o)| (i, None, o)).collect()
    };
    let mut out = Vec::new();
    for (i, end, opening) in resolved {
        let Some(b) = graph.bridges.get(i) else { continue };
        let id = match &opening {
            RunDetail::Tagged(id) | RunDetail::Spread(id) | RunDetail::Gap(id) => id,
            RunDetail::Conflict | RunDetail::Untyped => continue,
        };
        let skip = |why: String, detail: Option<Id>| OpeningAssembly {
            bridge: i,
            detail,
            end,
            lines: Vec::new(),
            faces: 0,
            hatches: Vec::new(),
            skipped: Some(why),
        };
        let Ok(detail) = id.parse::<u64>().map(Id) else {
            out.push(skip("detail id is not a number".into(), None));
            continue;
        };
        out.push(match opening_lines(d, view, detail, b, end, &graph.runs, &sides.runs) {
            Ok((lines, hatches, faces)) => OpeningAssembly { bridge: i, detail: Some(detail), end, lines, faces, hatches, skipped: None },
            Err(e) => skip(e, Some(detail)),
        });
    }
    Ok(out)
}

/// One free end's placed termination detail, or why it was not placed (LAMB T617).
#[derive(Clone, Debug, PartialEq)]
pub struct EndAssembly {
    /// Index into the view's wall-graph free ends.
    pub end: usize,
    pub detail: Option<Id>,
    pub lines: Vec<AssemblyLine>,
    /// How many lines at the end of `lines` are the reference's drawn faces ([`drawn_faces`], LAMB T816).
    pub faces: usize,
    /// The detail's hatches placed with its lines (LAMB T691), with their layers; empty when skipped.
    pub hatches: Vec<(String, Hatch)>,
    pub skipped: Option<String>,
}

impl EndAssembly {
    /// `lines` without the reference's drawn faces: those that can be a framing member (LAMB T816).
    pub fn member_lines(&self) -> Vec<AssemblyLine> {
        without_faces(&self.lines, self.faces, 1)
    }
}

/// One termination detail's lines placed at free end `(i, end)` as one jamb ([`place_run_end`]).
fn end_lines(
    d: &Drawing,
    view: Id,
    detail: Id,
    (i, end): (usize, RunEnd),
    runs: &[WallRun],
    sides: &[lamb_core::derivation::wall_spaces::RunSides],
) -> Result<PlacedDetail, String> {
    let r = detail_reference(d, detail)?.ok_or("detail has no reference line")?;
    let (lines, faces) = junction_members(d, detail, &r)?;
    let (members, drawn) = (lines.len() + faces.len(), faces.len());
    let hatches = junction_hatches(d, detail)?;
    let all: Vec<_> = lines.iter().cloned().chain(faces).chain(hatch_points(&hatches)).collect();
    let (face, insets, outward) = junction_placement(d, view, &r, &lines, &[Some(i)], runs, sides)?;
    let run = runs.get(i).ok_or("the free end names no run")?;
    let side = sides.get(i).ok_or("the free end's run has no sides")?;
    let placed = place_run_end(run, side, end, face, (r.from, r.to), &all, insets.first().copied().unwrap_or(0.0), outward)?;
    let (placed, hatches) = split_placed(placed, members, &hatches);
    Ok((placed, hatches, drawn))
}

/// Every free end of a plan or section `view`'s wall graph whose termination detail resolves
/// ([`resolve_view_ends`]), in free-end order, with that detail placed there as one jamb; a failure
/// is the entry's `skipped` reason, never an error of the view.
pub fn end_assembly(d: &Drawing, view: Id) -> Result<Vec<EndAssembly>, String> {
    let resolved = resolve_view_ends(d, view)?;
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let (graph, sides) = graph_and_sides(&p, view);
    let mut out = Vec::new();
    for (i, (key, x)) in graph.free_ends.iter().zip(&resolved).enumerate() {
        let id = match x {
            RunDetail::Tagged(id) | RunDetail::Spread(id) | RunDetail::Gap(id) => id,
            RunDetail::Conflict | RunDetail::Untyped => continue,
        };
        let skip =
            |why: String, detail: Option<Id>| EndAssembly { end: i, detail, lines: Vec::new(), faces: 0, hatches: Vec::new(), skipped: Some(why) };
        let Ok(detail) = id.parse::<u64>().map(Id) else {
            out.push(skip("detail id is not a number".into(), None));
            continue;
        };
        out.push(match end_lines(d, view, detail, *key, &graph.runs, &sides.runs) {
            Ok((lines, hatches, faces)) => EndAssembly { end: i, detail: Some(detail), lines, faces, hatches, skipped: None },
            Err(e) => skip(e, Some(detail)),
        });
    }
    Ok(out)
}

/// Every line written to a view's assembly block, in write order: the runs' lines, then the
/// corners', then the openings', then the free ends'.
fn block_lines_of<'a>(
    runs: &'a [RunAssembly],
    corners: &'a [CornerAssembly],
    openings: &'a [OpeningAssembly],
    ends: &'a [EndAssembly],
) -> impl Iterator<Item = &'a AssemblyLine> {
    runs.iter()
        .flat_map(|r| &r.lines)
        .chain(corners.iter().flat_map(|c| &c.lines))
        .chain(openings.iter().flat_map(|o| &o.lines))
        .chain(ends.iter().flat_map(|e| &e.lines))
}

/// The midpoint of a run's centreline: a line's mean of ends, an arc's point at half its sweep.
pub(crate) fn run_midpoint(run: &WallRun) -> Point2 {
    match run.centreline {
        RunCurve::Line { from, to } => Point2 { x: (from.x + to.x) / 2.0, y: (from.y + to.y) / 2.0 },
        RunCurve::Arc { center, radius, start_angle, sweep } => {
            let a = start_angle + sweep / 2.0;
            Point2 { x: center.x + radius * a.cos(), y: center.y + radius * a.sin() }
        }
    }
}

/// The face entity ids of `runs`, deduped, sorted by display string.
pub(crate) fn face_ids<'a>(runs: impl IntoIterator<Item = &'a WallRun>) -> Vec<Id> {
    let mut ids: Vec<Id> = runs.into_iter().flat_map(|r| r.faces.iter().map(|f| f.from.entity_id)).collect();
    ids.sort_by_cached_key(Id::to_string);
    ids.dedup();
    ids
}

/// The assembly plans' own gaps as RESOLVE issues (§10): for every plan or section view that has an assembly
/// block, in document view order, each laid run's width conflict (by run), then each junction with
/// no corner detail that has a laid arm (by junction), then — only in a view with an opening tag,
/// LAMB T486 — each opening bridge with no opening detail that has a laid run on either side (by
/// bridge), then each run that got no detail — any skip reason, LAMB T471 (by run). Locations are
/// view-local.
pub(crate) fn wall_issues(d: &Drawing) -> Result<Vec<Issue>, String> {
    let doc = read_document(d).map_err(|e| e.to_string())?;
    let p = DrawingProject::new(d).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for v in doc.views.iter().filter(|v| matches!(v, AnyView::Plan(_) | AnyView::Vertical(_))) {
        let plan = v.id();
        if d.block(&assembly_block_name(plan)).is_none() {
            continue;
        }
        let runs = assembly_lines(d, plan)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let (_, corners) = resolve_view_details(d, plan)?;
        let mitred = doc.mitre_plans.contains(&plan);
        let issue = |kind: IssueKind, id: String, location: Point2, entity_ids: Vec<Id>, note: String| Issue {
            id,
            kind,
            view_id: plan,
            location,
            entity_ids,
            priority: kind.priority(),
            note,
        };
        for r in runs.iter().filter(|r| r.skipped.is_none()) {
            let (Some(c), Some(run)) = (r.conflict, graph.runs.get(r.run)) else { continue };
            out.push(issue(
                IssueKind::WidthConflict,
                format!("width_conflict:{plan}:{}", r.run),
                run_midpoint(run),
                face_ids([run]),
                format!("Wall run {}: {}", r.run, c.text()),
            ));
        }
        for (j, (junction, corner)) in graph.junctions.iter().zip(&corners).enumerate() {
            if !matches!(corner, RunDetail::Untyped | RunDetail::Conflict) {
                continue;
            }
            if !junction.arms.iter().any(|a| runs.get(a.run).is_some_and(|r| r.skipped.is_none())) {
                continue;
            }
            let cut = junction_bisector(junction).is_some() || tee_butt(junction, &graph.runs).is_some();
            let suffix = if mitred && cut { " (mitred)" } else { "" };
            out.push(issue(
                IssueKind::UndetailedCorner,
                format!("undetailed_corner:{plan}:{j}"),
                junction.point,
                face_ids(junction.arms.iter().filter_map(|a| graph.runs.get(a.run))),
                format!("Corner at ({:.0}, {:.0}) has no corner detail{suffix}", junction.point.x, junction.point.y),
            ));
        }
        let tags = view_detail_tags(d, plan)?;
        if !tags.opening_ends.is_empty() {
            // A section's heads and sills (LAMB T505), each end on its own.
            let upper = bridge_upper(&graph);
            for (i, (b, ends)) in graph.bridges.iter().zip(resolve_view_opening_ends(d, plan)?).enumerate() {
                for (at_b, opening) in [false, true].into_iter().zip(ends) {
                    if !matches!(opening, RunDetail::Untyped | RunDetail::Conflict) {
                        continue;
                    }
                    let (run, point) = if at_b { (b.b.0, b.to) } else { (b.a.0, b.from) };
                    if !runs.get(run).is_some_and(|r| r.skipped.is_none()) {
                        continue;
                    }
                    let level = match upper.get(i).copied().flatten() {
                        Some(a_up) if a_up != at_b => EndLevel::Upper,
                        Some(_) => EndLevel::Lower,
                        None => EndLevel::Level,
                    };
                    let word = match level {
                        EndLevel::Upper => "head",
                        EndLevel::Lower => "sill",
                        EndLevel::Level => "end",
                    };
                    out.push(issue(
                        IssueKind::UndetailedOpening,
                        format!("undetailed_opening:{plan}:{i}:{}", if at_b { "b" } else { "a" }),
                        point,
                        b.opening_entity_ids.clone(),
                        format!("Opening {word} at ({:.0}, {:.0}) has no opening detail", point.x, point.y),
                    ));
                }
            }
        }
        if !tags.openings.is_empty() {
            for (i, (b, opening)) in graph.bridges.iter().zip(resolve_view_openings(d, plan)?).enumerate() {
                if !matches!(opening, RunDetail::Untyped | RunDetail::Conflict) {
                    continue;
                }
                if ![b.a.0, b.b.0].iter().any(|&r| runs.get(r).is_some_and(|r| r.skipped.is_none())) {
                    continue;
                }
                let mid = Point2 { x: (b.from.x + b.to.x) / 2.0, y: (b.from.y + b.to.y) / 2.0 };
                out.push(issue(
                    IssueKind::UndetailedOpening,
                    format!("undetailed_opening:{plan}:{i}"),
                    mid,
                    b.opening_entity_ids.clone(),
                    format!("Opening at ({:.0}, {:.0}) has no opening detail", mid.x, mid.y),
                ));
            }
        }
        for r in &runs {
            let (Some(why), Some(run)) = (&r.skipped, graph.runs.get(r.run)) else { continue };
            out.push(issue(
                IssueKind::UndetailedRun,
                format!("undetailed_run:{plan}:{}", r.run),
                run_midpoint(run),
                face_ids([run]),
                format!("Wall run {} has no detail ({why})", r.run),
            ));
        }
    }
    Ok(out)
}

/// `Ok` when `view` names a plan or section view — the views ASSEMBLYPLAN, WALLCONFLICTS, WALLFIT and
/// WALLRUN accept.
pub(crate) fn check_wall_view(d: &Drawing, view: Id) -> Result<(), String> {
    let doc = read_document(d).map_err(|e| e.to_string())?;
    match doc.views.iter().find(|v| v.id() == view) {
        None => Err("No such view".into()),
        Some(AnyView::Plan(_) | AnyView::Vertical(_)) => Ok(()),
        Some(_) => Err("Not a plan or section view".into()),
    }
}

/// The entity an assembly line is written as: a LINE, or for an arc line an ARC, counter-clockwise
/// from `start` to `end` (a clockwise span's ends swapped).
fn line_entity(l: &AssemblyLine) -> EntityKind {
    let Some(arc) = l.arc else {
        return EntityKind::Line(Line { a: Vec2::new(l.from.x, l.from.y).to3(0.0), b: Vec2::new(l.to.x, l.to.y).to3(0.0) });
    };
    let angle = |p: Point2| (p.y - arc.center.y).atan2(p.x - arc.center.x);
    let (a, b) = if arc.ccw { (l.from, l.to) } else { (l.to, l.from) };
    EntityKind::Arc(ArcEntity { center: Vec2::new(arc.center.x, arc.center.y).to3(0.0), radius: arc.radius, start: angle(a), end: angle(b) })
}

/// Replaces the block [`assembly_block_name`]`(plan)` with one LINE or ARC ([`line_entity`]) per
/// line of `runs`, then of `corners`, then of `openings`, then of `ends`, then one HATCH per
/// [`BandHatch`] of `runs`, then the placed hatches of `corners`, `openings` and `ends`.
fn replace_block(
    d: &mut Drawing,
    plan: Id,
    runs: &[RunAssembly],
    corners: &[CornerAssembly],
    openings: &[OpeningAssembly],
    ends: &[EndAssembly],
) -> Result<(), String> {
    let name = assembly_block_name(plan);
    d.blocks.insert(name.clone(), Arc::new(Block::new(&name)));
    let space = Space::Block(name);
    for l in block_lines_of(runs, corners, openings, ends) {
        let common = Common { layer: l.layer.clone(), ..Common::default() };
        d.add(&space, common, line_entity(l)).map_err(|e| e.to_string())?;
    }
    for (layer, hatch) in block_hatches_of(runs, corners, openings, ends) {
        let common = Common { layer: layer.to_string(), ..Common::default() };
        d.add(&space, common, EntityKind::Hatch(hatch)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The block's canonical model-space INSERT (like a view's, `views::create_view`): on its own
/// layer named after the block, at the origin, scale 1. Added only when model space has no INSERT
/// of the block; identity is the block name, no handle is stored.
fn ensure_assembly_insert(d: &mut Drawing, plan: Id) {
    let name = assembly_block_name(plan);
    if d.model.iter().any(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == name)) {
        return;
    }
    d.ensure_layer(&name);
    let insert = Insert {
        clip: None,
        block: name.clone(),
        insert: Vec3::ZERO,
        scale: Vec3::new(1.0, 1.0, 1.0),
        rotation: 0.0,
        attribs: Vec::new(),
        cols: 1,
        rows: 1,
        col_spacing: 0.0,
        row_spacing: 0.0,
    };
    let handle = d.new_handle();
    d.model.push(Entity { handle, common: Common { layer: name, ..Common::default() }, kind: EntityKind::Insert(insert) });
}

/// Replaces the block [`assembly_block_name`]`(plan)` with one LINE per laid assembly line and
/// placed corner and opening line (an empty block when nothing is laid), and gives it its model-space INSERT on
/// its own layer when it has none. `plan` must be a plan or section view; nothing is touched on
/// error.
#[allow(clippy::type_complexity)]
pub fn write_assembly_block(
    d: &mut Drawing,
    plan: Id,
) -> Result<(Vec<RunAssembly>, Vec<CornerAssembly>, Vec<OpeningAssembly>, Vec<EndAssembly>), String> {
    check_wall_view(d, plan)?;
    let runs = assembly_lines(d, plan)?;
    let corners = corner_assembly(d, plan)?;
    let openings = opening_assembly(d, plan)?;
    let ends = end_assembly(d, plan)?;
    replace_block(d, plan, &runs, &corners, &openings, &ends)?;
    ensure_assembly_insert(d, plan);
    Ok((runs, corners, openings, ends))
}

/// `true` when `block` holds exactly the lines of `runs`, `corners`, `openings` then `ends`, in write order: same count, each pair on
/// the same layer and of the same kind ([`line_entity`]) — a LINE's ends within
/// [`TOLERANCE`]`.coincidence_mm`; an ARC's centre and radius within that, its start and end angles
/// within `TOLERANCE.angle_deg` — then every hatch ([`block_hatches_of`]): each on the same layer with the same pattern,
/// solidity and scale, its angle within `TOLERANCE.angle_deg` and its loop vertices within
/// `coincidence_mm`.
fn block_matches(block: &Block, runs: &[RunAssembly], corners: &[CornerAssembly], openings: &[OpeningAssembly], ends: &[EndAssembly]) -> bool {
    let tol = TOLERANCE.coincidence_mm;
    let near = |p: cadcraft_geom::Vec3, q: cadcraft_geom::Vec3| (p.x - q.x).hypot(p.y - q.y) <= tol;
    let same_angle = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(std::f64::consts::TAU);
        d.min(std::f64::consts::TAU - d) <= TOLERANCE.angle_deg.to_radians()
    };
    let mut got = block.entities.iter();
    for l in block_lines_of(runs, corners, openings, ends) {
        let Some(e) = got.next() else { return false };
        if e.common.layer != l.layer {
            return false;
        }
        let ok = match (&e.kind, line_entity(l)) {
            (EntityKind::Line(got), EntityKind::Line(w)) => near(got.a, w.a) && near(got.b, w.b),
            (EntityKind::Arc(got), EntityKind::Arc(w)) => {
                near(got.center, w.center) && (got.radius - w.radius).abs() <= tol && same_angle(got.start, w.start) && same_angle(got.end, w.end)
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    for (layer, w) in block_hatches_of(runs, corners, openings, ends) {
        let Some(e) = got.next() else { return false };
        let EntityKind::Hatch(h) = &e.kind else { return false };
        let same_loops = h.loops.len() == w.loops.len()
            && h.loops.iter().zip(&w.loops).all(|(a, b)| {
                a.vertices.len() == b.vertices.len() && a.vertices.iter().zip(&b.vertices).all(|(p, q)| (p.p.x - q.p.x).hypot(p.p.y - q.p.y) <= tol)
            });
        if e.common.layer != layer
            || h.pattern != w.pattern
            || h.solid != w.solid
            || h.scale != w.scale
            || !same_angle(h.angle, w.angle)
            || !same_loops
        {
            return false;
        }
    }
    got.next().is_none()
}

/// `true` when `view`'s assembly block exists and equals its derivation ([`assembly_lines`] then
/// [`corner_assembly`], [`opening_assembly`]); `false` when it differs, is missing, or the view does
/// not derive.
pub(crate) fn block_matches_view(d: &Drawing, view: Id) -> bool {
    let Some(block) = d.block(&assembly_block_name(view)) else { return false };
    match (assembly_lines(d, view), corner_assembly(d, view), opening_assembly(d, view), end_assembly(d, view)) {
        (Ok(runs), Ok(corners), Ok(openings), Ok(ends)) => block_matches(block, &runs, &corners, &openings, &ends),
        _ => false,
    }
}

/// The after-command observer: every plan or section view whose assembly block exists gets it rewritten when
/// it no longer equals [`assembly_lines`]; the drawing is written back only when some block
/// changed. A plan whose derivation fails is echoed and its block left as it was.
pub fn assembly_observer(s: &mut Session, _before: &Arc<Drawing>) {
    let mut rewrite = Vec::new();
    let mut errors = Vec::new();
    {
        let Ok(d) = s.doc() else { return };
        let Ok(doc) = read_document(d) else { return };
        for v in doc.views.iter().filter(|v| matches!(v, AnyView::Plan(_) | AnyView::Vertical(_))) {
            let plan = v.id();
            let Some(block) = d.block(&assembly_block_name(plan)) else { continue };
            match assembly_lines(d, plan).and_then(|runs| Ok((runs, corner_assembly(d, plan)?, opening_assembly(d, plan)?, end_assembly(d, plan)?))) {
                Ok((runs, corners, openings, ends)) if !block_matches(block, &runs, &corners, &openings, &ends) => {
                    rewrite.push((plan, runs, corners, openings, ends))
                }
                Ok(_) => {}
                Err(e) => errors.push(e),
            }
        }
    }
    for e in errors {
        s.echo(format!("LAMB assembly: {e}"));
    }
    if rewrite.is_empty() {
        return;
    }
    let Ok(current) = s.doc() else { return };
    let mut after = current.clone();
    for (plan, runs, corners, openings, ends) in &rewrite {
        if let Err(e) = replace_block(&mut after, *plan, runs, corners, openings, ends) {
            s.echo(format!("LAMB assembly: {e}"));
            return;
        }
    }
    if let Ok(d) = s.doc_mut() {
        *d = after;
    }
}

/// The runs' width conflicts as `[{run, delta, toward, text}]`, in run order.
fn conflicts_json(runs: &[RunAssembly]) -> Vec<Value> {
    runs.iter().filter_map(|r| r.conflict.map(|c| json!({ "run": r.run, "delta": c.delta, "toward": c.toward.name(), "text": c.text() }))).collect()
}

/// ASSEMBLYPLAN `{viewId, mitre?}`: [`write_assembly_block`] for that plan; a given `mitre` first
/// adds the plan to (or removes it from) the document's `mitre_plans`, in the same undo step. Returns
/// `{block, lines, corners, openings, skipped: [{run, reason} | {junction, reason} | {bridge, reason}],
/// conflicts: [{run, delta, toward, text}]}` — `lines` counting run, corner and opening lines,
/// `corners` and `openings` the placed corner and opening details.
pub fn assemblyplan(s: &mut Session, p: &Value) -> EngineResult<Value> {
    let plan = p.get("viewId").and_then(id_value).ok_or_else(|| other("No such view"))?;
    // Validate before `doc_mut`: touching the drawing on a refusal would still record an undo step.
    let mitre = match p.get("mitre") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(other("mitre must be true or false")),
    };
    check_wall_view(s.doc()?, plan).map_err(other)?;
    let mut doc = read_document(s.doc()?).map_err(|e| other(e.to_string()))?;
    let flag_changes = mitre.is_some_and(|m| m != doc.mitre_plans.contains(&plan));
    if let (true, Some(m)) = (flag_changes, mitre) {
        doc.mitre_plans.retain(|v| *v != plan);
        if m {
            doc.mitre_plans.push(plan);
        }
    }
    let d = s.doc_mut()?;
    if flag_changes {
        write_document(d, &doc).map_err(|e| other(e.to_string()))?;
    }
    let (runs, corners, openings, ends) = write_assembly_block(d, plan).map_err(other)?;
    let lines = block_lines_of(&runs, &corners, &openings, &ends).count();
    let mut skipped: Vec<Value> = runs.iter().filter_map(|r| r.skipped.as_ref().map(|why| json!({ "run": r.run, "reason": why }))).collect();
    let run_skips = skipped.len();
    skipped.extend(corners.iter().filter_map(|c| c.skipped.as_ref().map(|why| json!({ "junction": c.junction, "reason": why }))));
    skipped.extend(openings.iter().filter_map(|o| o.skipped.as_ref().map(|why| json!({ "bridge": o.bridge, "reason": why }))));
    skipped.extend(ends.iter().filter_map(|e| e.skipped.as_ref().map(|why| json!({ "end": e.end, "reason": why }))));
    let placed = corners.iter().filter(|c| c.skipped.is_none()).count();
    let opened = openings.iter().filter(|o| o.skipped.is_none()).count();
    s.echo(format!("{lines} assembly lines, {run_skips} runs skipped, {placed} corners placed"));
    Ok(json!({
        "block": assembly_block_name(plan),
        "lines": lines,
        "corners": placed,
        "openings": opened,
        "skipped": skipped,
        "conflicts": conflicts_json(&runs),
    }))
}

/// WALLCONFLICTS `{viewId}`: the plan's width conflicts, computed without writing anything.
/// Returns `{conflicts: [{run, delta, toward, text}]}`.
pub fn wallconflicts(s: &mut Session, p: &Value) -> EngineResult<Value> {
    let plan = p.get("viewId").and_then(id_value).ok_or_else(|| other("No such view"))?;
    let d = s.doc()?;
    check_wall_view(d, plan).map_err(other)?;
    let conflicts = conflicts_json(&assembly_lines(d, plan).map_err(other)?);
    s.echo(format!("{} width conflicts", conflicts.len()));
    Ok(json!({ "conflicts": conflicts }))
}

/// ASSEMBLYPLAN's interactive form, on the edited plan or section view: one Yes/No prompt for mitring, Enter
/// keeping the plan's current setting.
struct AssemblyPlanM;

fn mitred(s: &Session, plan: Id) -> bool {
    s.doc().ok().and_then(|d| read_document(d).ok()).is_some_and(|doc| doc.mitre_plans.contains(&plan))
}

impl Interactive for AssemblyPlanM {
    fn name(&self) -> &'static str {
        "assemblyplan"
    }
    fn prompt(&self, s: &Session) -> Prompt {
        let current = edited_wall_view(s).is_ok_and(|plan| mitred(s, plan));
        Prompt::new("Mitre corners that have no corner detail?", Accept::TEXT)
            .kw(&["Yes", "No"])
            .default(if current { "Yes" } else { "No" }.to_owned())
    }
    fn begin(&mut self, s: &mut Session) -> EngineResult<Step> {
        s.echo("ASSEMBLYPLAN: lays each wall's detail along it (studs, sheathing, layers) as a derived plan you can view with ASSEMBLYVIEW.");
        Ok(if crate::wallrun::wall_view_or_refuse(s, "ASSEMBLYPLAN").is_some() { Step::Continue } else { Step::Done })
    }
    fn input(&mut self, s: &mut Session, i: Input) -> EngineResult<Step> {
        let mitre = match i {
            Input::Cancel => return Ok(Step::Cancel),
            Input::Enter => None,
            Input::Text(t) | Input::Keyword(t) => match t.trim().to_ascii_lowercase().as_str() {
                "y" | "yes" => Some(true),
                "n" | "no" => Some(false),
                _ => {
                    s.echo("Yes or No");
                    return Ok(Step::Continue);
                }
            },
            _ => return Ok(Step::Continue),
        };
        let plan = edited_wall_view(s).map_err(other)?;
        let mut p = json!({ "viewId": plan.0 });
        if let Some(m) = mitre {
            p["mitre"] = json!(m);
        }
        match assemblyplan(s, &p) {
            Ok(r) => {
                let skipped = r["skipped"].as_array().map_or(0, |v| v.iter().filter(|x| x.get("run").is_some()).count());
                let conflicts = r["conflicts"].as_array().map_or(0, Vec::len);
                s.echo(format!("Assembly plan: {} lines, {skipped} runs skipped, {conflicts} width conflicts", r["lines"]));
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
}

pub(crate) fn assemblyplan_machine(_s: &Session) -> EngineResult<Box<dyn Interactive>> {
    Ok(Box::new(AssemblyPlanM))
}

/// WALLCONFLICTS' interactive form: no prompt; the edited view's conflicts, one line each.
struct WallConflictsM;

impl Interactive for WallConflictsM {
    fn name(&self) -> &'static str {
        "wallconflicts"
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        Prompt::new("Wall conflicts", Accept::TEXT)
    }
    fn begin(&mut self, s: &mut Session) -> EngineResult<Step> {
        s.echo("WALLCONFLICTS: lists walls whose drawn width differs from their detail.");
        let Some(plan) = crate::wallrun::wall_view_or_refuse(s, "WALLCONFLICTS") else { return Ok(Step::Done) };
        match wallconflicts(s, &json!({ "viewId": plan.0 })) {
            Ok(r) => {
                let list = r["conflicts"].as_array().cloned().unwrap_or_default();
                if list.is_empty() {
                    s.echo("No width conflicts: every detailed wall matches its detail.");
                }
                for c in list {
                    s.echo(format!("Run {}: {}", c["run"], c["text"].as_str().unwrap_or_default()));
                }
            }
            Err(e) => s.echo(e.to_string()),
        }
        Ok(Step::Done)
    }
    fn input(&mut self, _s: &mut Session, _i: Input) -> EngineResult<Step> {
        Ok(Step::Done)
    }
}

pub(crate) fn wallconflicts_machine(_s: &Session) -> EngineResult<Box<dyn Interactive>> {
    Ok(Box::new(WallConflictsM))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cadcraft_doc::Handle;
    use cadcraft_engine::Session;
    use serde_json::json;
    use std::collections::HashSet;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn all_handles(s: &Session) -> T<HashSet<Handle>> {
        let d = s.doc()?;
        Ok(d.model.iter().map(|e| e.handle).chain(d.blocks.values().flat_map(|b| b.entities.iter().map(|e| e.handle))).collect())
    }

    pub(crate) fn line(s: &mut Session, a: [f64; 2], b: [f64; 2]) -> T<Handle> {
        let before = all_handles(s)?;
        s.execute("line", &json!({ "points": [a, b] }))?;
        Ok(all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("line not drawn")?)
    }

    /// An anchored (jamb, head/sill or end) detail's corner reference of `kind` on the current layer
    /// (LAMB T683): the face arm (−1000,0)→(0,0) ending at the jamb corner, then the return arm
    /// (0,0)→(0,200) across the wall. Returns the polyline's handle.
    pub(crate) fn jamb_ref(s: &mut Session, kind: &str) -> T<Handle> {
        let before = all_handles(s)?;
        s.execute("pline", &json!({ "vertices": [[-1000.0, 0.0], [0.0, 0.0], [0.0, 200.0]] }))?;
        let r = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("pline not drawn")?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": kind }))?;
        Ok(r)
    }

    /// `detailtags.rs`'s room: a plan with a closed 5000 × 4000 room of 200 mm walls on `WALL-EXT`
    /// (outer face 0..5000 × 0..4000) and a detail `D1` holding a reference (0,0)–(1000,0) of
    /// `kind` and bands at y = −20 (`CLAD`), 50 and 200 (`GYP`). With `tagged`, one edge tag on the
    /// bottom wall. Returns (session, plan).
    pub(crate) fn room(kind: &str, tagged: bool) -> T<(Session, Id)> {
        room_with(kind, tagged, 200.0)
    }

    /// [`room`] with the inner face `inner` mm inside the outer one (the wall `inner` thick).
    pub(crate) fn room_with(kind: &str, tagged: bool, inner: f64) -> T<(Session, Id)> {
        room_on("WALL-EXT", false, kind, tagged, inner)
    }

    /// [`room_with`] with its walls on `layer` (`0` is the drawing's own) — as two closed
    /// polylines, or with `exploded` as eight LINEs end to end (LAMB T681).
    pub(crate) fn room_on(layer: &str, exploded: bool, kind: &str, tagged: bool, inner: f64) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": kind }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        if layer == "0" {
            s.execute("layer.current", &json!({ "name": "0" }))?;
        } else {
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
        }
        let (a, b, c) = (inner, 5000.0 - inner, 4000.0 - inner);
        for ring in [[[0.0, 0.0], [5000.0, 0.0], [5000.0, 4000.0], [0.0, 4000.0]], [[a, a], [b, a], [b, c], [a, c]]] {
            if exploded {
                for i in 0..4 {
                    line(&mut s, ring[i], ring[(i + 1) % 4])?;
                }
            } else {
                s.execute("pline", &json!({ "vertices": ring, "closed": true }))?;
            }
        }
        if tagged {
            s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
            s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
            without_assembly(&mut s)?;
        }
        Ok((s, plan))
    }

    /// [`room`] with its walls tagged `D1` and split by 100 mm `WALL-INT` partitions into a T: one up the
    /// middle (x 3000..3100) and one from its east face (y 2000..2100) to the right-hand wall. `D2`, with
    /// bands `GYP2` at 13 and `STUD2` at 87 from its face, is tagged on the lower half of the upright one, its bubble to
    /// the left. With `joined`, the walls' inner face is cut where a partition meets it; without, it runs past.
    /// Returns (session, plan).
    pub(crate) fn partitions(joined: bool) -> T<(Session, Id)> {
        let (mut s, plan) = room("exterior_face", true)?;
        let detail = s.execute("newdetail", &json!({ "name": "D2" }))?["viewId"].as_u64().ok_or("no id")?;
        s.execute("editview", &json!({ "viewId": detail }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        for (layer, y) in [("GYP2", 13.0), ("STUD2", 87.0)] {
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
            line(&mut s, [0.0, y], [1000.0, y])?;
        }
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-INT", "current": true }))?;
        if joined {
            let block = s.doc()?.block(&view_block_name(plan)).ok_or("no block")?;
            let inner = block
                .entities
                .iter()
                .find(|e| matches!(&e.kind, EntityKind::LwPolyline(pl) if pl.vertices.first().is_some_and(|v| v.p.x == 200.0)))
                .ok_or("no inner face")?
                .handle;
            s.execute("erase", &json!({ "handles": [inner.hex()] }))?;
            s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
            s.execute("line", &json!({ "points": [[3000, 200], [200, 200], [200, 3800], [3000, 3800]] }))?;
            s.execute("line", &json!({ "points": [[3100, 200], [4800, 200], [4800, 2000]] }))?;
            s.execute("line", &json!({ "points": [[4800, 2100], [4800, 3800], [3100, 3800]] }))?;
            s.execute("layer.current", &json!({ "name": "WALL-INT" }))?;
        }
        line(&mut s, [3000.0, 200.0], [3000.0, 3800.0])?;
        line(&mut s, [3100.0, 200.0], [3100.0, 2000.0])?;
        line(&mut s, [3100.0, 2100.0], [3100.0, 3800.0])?;
        line(&mut s, [3100.0, 2000.0], [4800.0, 2000.0])?;
        line(&mut s, [3100.0, 2100.0], [4800.0, 2100.0])?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail, "tip": {"x": 3000.0, "y": 1000.0}, "bubble": {"x": 2000.0, "y": 1000.0} }))?;
        without_assembly(&mut s)?;
        Ok((s, plan))
    }

    /// Where `layer`'s bands lie in `runs`: `(upright, x or y)`, sorted, each once per run.
    fn band_places(runs: &[RunAssembly], layer: &str) -> Vec<(bool, i64)> {
        let mut out: Vec<(bool, i64)> = runs
            .iter()
            .flat_map(|r| &r.lines)
            .filter(|l| l.layer == layer)
            .map(|l| {
                let upright = (l.from.x - l.to.x).abs() < 1.0;
                (upright, if upright { l.from.x } else { l.from.y }.round() as i64)
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// LAMB T845: a tag's side stops at a T, and a wall between two rooms has no outside of its own, so
    /// every partition but the tagged one was skipped with `no single exterior side`.
    #[test]
    fn one_tagged_partition_frames_every_partition_of_its_class() -> R {
        for joined in [true, false] {
            let (mut s, plan) = partitions(joined)?;
            let runs = assembly_lines(s.doc()?, plan)?;
            let skipped: Vec<_> = runs.iter().map(|r| &r.skipped).collect();
            assert_eq!(runs.len(), if joined { 10 } else { 7 }, "{skipped:?}");
            assert!(skipped.iter().all(|r| r.is_none()), "joined {joined}: {skipped:?}");
            // The upright wall keeps the tag's side past the T; the other faces lower y.
            assert_eq!(band_places(&runs, "GYP2"), [(false, 2013), (true, 3013), (true, 3013)]);
            // The tag's flip turns its whole wall, and that wall only.
            let tag = tags_in(s.doc()?, plan)?.last().ok_or("no tag")?.0;
            s.execute("detailflip", &json!({ "handle": tag.hex() }))?;
            assert_eq!(band_places(&assembly_lines(s.doc()?, plan)?, "GYP2"), [(false, 2013), (true, 3087), (true, 3087)]);
        }
        Ok(())
    }

    /// Removes every assembly block and its model-space INSERT, outside any undo step: the state
    /// of a tagged plan before its first ASSEMBLYPLAN, which a view's first DETAILTAG now skips
    /// (LAMB T590 writes the block with that tag).
    pub(crate) fn without_assembly(s: &mut Session) -> T<()> {
        let d = s.doc_mut()?;
        let names: Vec<String> = d.blocks.keys().filter(|k| k.starts_with("LAMB_ASSEMBLY_")).cloned().collect();
        for n in &names {
            d.blocks.remove(n);
        }
        let inserts: Vec<Handle> =
            d.model.iter().filter(|e| matches!(&e.kind, EntityKind::Insert(i) if names.contains(&i.block))).map(|e| e.handle).collect();
        for h in inserts {
            d.model.remove(h);
        }
        d.layers.retain(|l| !names.contains(&l.name));
        Ok(())
    }

    fn horizontal(a: &RunAssembly) -> Option<Vec<(f64, String)>> {
        let mut ys: Vec<(f64, String)> = Vec::new();
        for l in &a.lines {
            if (l.from.y - l.to.y).abs() > 1e-9 {
                return None;
            }
            ys.push(((l.from.y * 1e6).round() / 1e6, l.layer.clone()));
        }
        Some(ys)
    }

    #[test]
    fn a_face_detail_lays_its_bands_along_every_run_from_the_exterior_face() -> R {
        let (s, plan) = room("exterior_face", true)?;
        let d = s.doc()?;
        let runs = assembly_lines(d, plan)?;
        assert_eq!(runs.len(), 4);
        assert!(runs.iter().all(|r| r.skipped.is_none() && r.lines.len() == 3 && r.detail.is_some()), "{runs:?}");

        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let layers = |ys: &[(f64, String)]| ys.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>();
        let mut bottom = None;
        let mut top = None;
        for r in &runs {
            let Some(ys) = horizontal(r) else { continue };
            let lamb_core::derivation::walls::RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
            for l in &r.lines {
                assert_eq!((l.from.x, l.to.x), (from.x, to.x), "spans the centreline's x extent");
            }
            if from.y < 2000.0 { bottom = Some(ys) } else { top = Some(ys) }
        }
        let (bottom, top) = (bottom.ok_or("no bottom run")?, top.ok_or("no top run")?);
        assert_eq!(bottom.iter().map(|y| y.0).collect::<Vec<_>>(), [-20.0, 50.0, 200.0]);
        assert_eq!(layers(&bottom), ["CLAD", "GYP", "GYP"]);
        assert_eq!(top.iter().map(|y| y.0).collect::<Vec<_>>(), [4020.0, 3950.0, 3800.0]);
        assert_eq!(layers(&top), ["CLAD", "GYP", "GYP"]);
        Ok(())
    }

    #[test]
    fn no_tag_skips_every_run() -> R {
        let (s, plan) = room("exterior_face", false)?;
        let runs = assembly_lines(s.doc()?, plan)?;
        assert_eq!(runs.len(), 4);
        assert!(runs.iter().all(|r| r.lines.is_empty() && r.detail.is_none() && r.skipped.as_deref() == Some("untyped")), "{runs:?}");
        Ok(())
    }

    /// [`room_with`]`("grid", true, 220.0)` plus a `datum` line across the plan at each y in `ys`.
    fn grid_room(ys: &[f64]) -> T<(Session, Id)> {
        let (mut s, plan) = room_with("grid", true, 220.0)?;
        for &y in ys {
            let h = line(&mut s, [0.0, y], [5000.0, y])?;
            s.execute("setrole", &json!({ "handles": [format!("{:X}", h.0)], "role": "datum" }))?;
        }
        Ok((s, plan))
    }

    #[test]
    fn a_grid_detail_lays_its_reference_on_the_runs_datum_line() -> R {
        let (s, plan) = grid_room(&[20.0])?;
        let (ys, conflict) = bottom_run(&s, plan)?;
        assert_eq!(ys, [(0.0, "CLAD".to_string()), (70.0, "GYP".to_string()), (220.0, "GYP".to_string())]);
        assert_eq!(conflict, None, "220 detail in a 220 wall");
        let runs = assembly_lines(s.doc()?, plan)?;
        assert_eq!(runs.len(), 4);
        assert_eq!(runs.iter().filter(|r| r.skipped.is_none() && r.lines.len() == 3).count(), 1, "{runs:?}");
        let rest = runs.iter().filter(|r| r.lines.is_empty()).collect::<Vec<_>>();
        assert_eq!(rest.len(), 3, "{runs:?}");
        assert!(rest.iter().all(|r| r.detail.is_some() && r.skipped.as_deref() == Some("no grid line on the run")), "{runs:?}");
        Ok(())
    }

    #[test]
    fn a_grid_detail_without_one_nearest_datum_line_in_reach_is_skipped() -> R {
        let bottom_skip = |ys: &[f64]| -> T<Option<String>> {
            let (s, plan) = grid_room(ys)?;
            let d = s.doc()?;
            let p = DrawingProject::new(d)?;
            let (graph, _) = graph_and_sides(&p, plan);
            for r in assembly_lines(d, plan)? {
                let RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
                if from.y < 2000.0 && (from.y - to.y).abs() < 1e-9 {
                    assert!(r.lines.is_empty(), "{r:?}");
                    return Ok(r.skipped);
                }
            }
            Err("no bottom run".into())
        };
        assert_eq!(bottom_skip(&[300.0])?.as_deref(), Some("no grid line on the run"));
        assert_eq!(bottom_skip(&[10.0, 210.0])?.as_deref(), Some("ambiguous grid line"));
        Ok(())
    }

    /// The horizontal bottom run's band ys and layers, and its width conflict.
    fn bottom_run(s: &Session, plan: Id) -> T<(Vec<(f64, String)>, Option<WidthConflict>)> {
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        for r in assembly_lines(d, plan)? {
            let RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
            if from.y < 2000.0 && (from.y - to.y).abs() < 1e-9 {
                let ys = horizontal(&RunAssembly { lines: r.lines[..r.bands].to_vec(), ..r.clone() }).ok_or("not horizontal")?;
                return Ok((ys, r.conflict));
            }
        }
        Err("no bottom run".into())
    }

    #[test]
    fn a_structural_centre_detail_lays_its_farthest_band_on_the_exterior_face() -> R {
        let (s, plan) = room_with("structural_centre", true, 220.0)?;
        let runs = assembly_lines(s.doc()?, plan)?;
        assert_eq!(runs.len(), 4);
        assert!(runs.iter().all(|r| r.skipped.is_none() && r.lines.len() == 3), "{runs:?}");
        let (ys, conflict) = bottom_run(&s, plan)?;
        assert_eq!(ys, [(0.0, "GYP".to_string()), (150.0, "GYP".to_string()), (220.0, "CLAD".to_string())]);
        assert_eq!(conflict, None, "220 detail in a 220 wall");

        let (s, plan) = room_with("structural_centre", true, 200.0)?;
        let (_, conflict) = bottom_run(&s, plan)?;
        let c = conflict.ok_or("no conflict")?;
        assert!((c.delta - 20.0).abs() < 1e-9, "{c:?}");
        Ok(())
    }

    #[test]
    fn a_structural_centre_detail_whose_far_bands_tie_is_skipped_as_ambiguous() -> R {
        let (mut s, plan) = room("structural_centre", true)?;
        let d1 = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": d1.0 }))?;
        line(&mut s, [0.0, -200.0], [1000.0, -200.0])?;
        let d2 = Id(s.execute("newdetail", &json!({ "name": "D2" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d2.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        line(&mut s, [0.0, 30.0], [1000.0, 30.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("detailtag", &json!({ "detailViewId": d2.0, "tip": {"x": 2500.0, "y": 4000.0}, "bubble": {"x": 2500.0, "y": 5000.0} }))?;
        let runs = assembly_lines(s.doc()?, plan)?;
        let of = |id: Id| runs.iter().filter(move |r| r.detail == Some(id)).collect::<Vec<_>>();
        assert_eq!(of(d1).len(), 1, "{runs:?}");
        assert!(of(d1)[0].lines.is_empty() && of(d1)[0].skipped.as_deref().is_some_and(|w| w.contains("ambiguous")), "{runs:?}");
        assert_eq!(of(d2).len(), 1, "{runs:?}");
        // Its reference shares its band's layer, so it is laid too (LAMB T809).
        assert!(of(d2)[0].skipped.is_none() && of(d2)[0].lines.len() == 2, "{runs:?}");
        Ok(())
    }

    /// The along positions (x of each STUD line start on the bottom run) of a stud repeat tagged on
    /// [`room`]'s detail of `kind`.
    fn bottom_stud_xs(kind: &str) -> T<Vec<f64>> {
        let (mut s, plan) = room(kind, true)?;
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        for r in assembly_lines(d, plan)? {
            let RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
            if from.y < 2000.0 && (from.y - to.y).abs() < 1e-9 {
                assert!(r.lines.len() > r.bands, "no copies: {r:?}");
                return Ok(r.lines[r.bands..].iter().map(|l| (l.from.x.min(l.to.x) * 1e6).round() / 1e6).collect());
            }
        }
        Err("no bottom run".into())
    }

    #[test]
    fn a_repeat_on_a_structural_centre_detail_lays_at_the_exterior_face_details_along_positions() -> R {
        let mut centre = bottom_stud_xs("structural_centre")?;
        let mut face = bottom_stud_xs("exterior_face")?;
        centre.sort_by(f64::total_cmp);
        face.sort_by(f64::total_cmp);
        assert_eq!(centre, face);
        Ok(())
    }

    fn block_lines(s: &Session, name: &str) -> T<Option<Vec<(f64, f64, String)>>> {
        let d = s.doc()?;
        let Some(b) = d.block(name) else { return Ok(None) };
        let mut v = Vec::new();
        for e in b.entities.iter() {
            let EntityKind::Line(l) = &e.kind else { return Err(format!("not a LINE: {:?}", e.kind).into()) };
            v.push((l.a.y, l.b.y, e.common.layer.clone()));
        }
        Ok(Some(v))
    }

    #[test]
    fn assemblyplan_writes_the_laid_lines_into_the_plans_assembly_block_replacing_it() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let name = assembly_block_name(plan);
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(r, json!({ "block": name, "lines": 12, "corners": 0, "openings": 0, "skipped": [], "conflicts": [] }));
        let lines = block_lines(&s, &name)?.ok_or("no block")?;
        assert_eq!(lines.len(), 12);
        assert!(lines.iter().all(|(_, _, l)| l == "CLAD" || l == "GYP"), "{lines:?}");
        let mut bottom: Vec<f64> = lines.iter().filter(|(a, b, _)| a == b && *a < 1000.0).map(|(a, _, _)| (a * 1e6).round() / 1e6).collect();
        bottom.sort_by(f64::total_cmp);
        assert_eq!(bottom, [-20.0, 50.0, 200.0]);
        let views_before = read_document(s.doc()?)?.views.len();

        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(block_lines(&s, &name)?.ok_or("no block")?.len(), 12, "replaced, not appended");
        assert_eq!(read_document(s.doc()?)?.views.len(), views_before, "not a view");

        s.undo()?;
        assert_eq!(block_lines(&s, &name)?.map(|v| v.len()), Some(12), "undo the second run");
        s.undo()?;
        assert_eq!(block_lines(&s, &name)?, None, "undo the first run");
        Ok(())
    }

    #[test]
    fn assemblyplan_refuses_a_detail_view_and_an_unknown_id_without_touching_the_drawing() -> R {
        let (mut s, _plan) = room("exterior_face", true)?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        let blocks = s.doc()?.blocks.len();
        let e = s.execute("assemblyplan", &json!({ "viewId": detail.0 })).err().ok_or("detail accepted")?;
        assert!(e.to_string().contains("Not a plan or section view"), "{e}");
        let e = s.execute("assemblyplan", &json!({ "viewId": 999_999 })).err().ok_or("unknown accepted")?;
        assert!(e.to_string().contains("No such view"), "{e}");
        assert_eq!(s.doc()?.blocks.len(), blocks);
        assert!(s.doc()?.blocks.keys().all(|k| !k.starts_with("LAMB_ASSEMBLY_")));
        Ok(())
    }

    #[test]
    fn assemblyplan_arrays_a_repeat_at_its_pitch_along_each_run() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;

        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let runs = assembly_lines(d, plan)?;
        assert_eq!(runs.len(), 4);
        let r6 = |v: f64| (v * 1e6).round() / 1e6;
        let mut total = 0;
        let mut saw_bottom = false;
        for r in &runs {
            let lamb_core::derivation::walls::RunCurve::Line { from, to } = graph.runs[r.run].centreline else { return Err("arc run".into()) };
            let len = (to.x - from.x).hypot(to.y - from.y);
            let copies = ((len - 138.0) / 400.0).floor() as usize + 1;
            assert_eq!(r.lines.len(), 3 + 4 * copies, "run {}: {r:?}", r.run);
            assert_eq!(r.lines[..3].iter().map(|l| l.layer.as_str()).collect::<Vec<_>>(), ["CLAD", "GYP", "GYP"]);
            assert!(r.lines[3..].iter().all(|l| l.layer == "STUD"));
            total += r.lines.len();
            if from.y < 2000.0 && (from.y - to.y).abs() < 1e-9 {
                saw_bottom = true;
                // Exterior face at y = 0: the stud's first edge sits 50 into the wall, 100 along.
                let first = &r.lines[3];
                let dir = (to.x - from.x) / len;
                assert_eq!((r6(first.from.x), r6(first.from.y), r6(first.to.y)), (r6(from.x + dir * 100.0), 50.0, 50.0));
            }
        }
        assert!(saw_bottom, "no bottom run");

        let n = undo_len(&s)?;
        let out = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(out["lines"].as_u64(), Some(total as u64), "{out}");
        let name = assembly_block_name(plan);
        let lines = block_lines(&s, &name)?.ok_or("no block")?;
        assert_eq!(lines.len(), total);
        assert_eq!(lines.iter().filter(|(_, _, l)| l == "STUD").count(), total - 12);
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        s.undo()?;
        assert_eq!(block_lines(&s, &name)?, None, "one undo removes it all");
        Ok(())
    }

    fn detail_id(s: &Session) -> T<Id> {
        Ok(read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id())
    }

    #[test]
    fn the_assembly_block_regenerates_in_the_same_undo_step_as_a_detail_edit() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let name = assembly_block_name(plan);
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(block_lines(&s, &name)?.map(|v| v.len()), Some(12));

        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        let n = undo_len(&s)?;
        line(&mut s, [0.0, 100.0], [1000.0, 100.0])?;
        assert_eq!(undo_len(&s)?, n + 1);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let lines = block_lines(&s, &name)?.ok_or("no block")?;
        assert_eq!(lines.len(), 16, "no further ASSEMBLYPLAN");
        assert_eq!(lines.iter().filter(|(a, b, l)| l == "GYP" && a == b && (*a - 100.0).abs() < 1e-6).count(), 1, "{lines:?}");

        while undo_len(&s)? > n {
            s.undo()?;
        }
        assert_eq!(block_lines(&s, &name)?.map(|v| v.len()), Some(12), "regeneration rode the line's step");
        Ok(())
    }

    #[test]
    fn a_plan_without_an_assembly_block_gets_none_and_unrelated_edits_leave_the_block_alone() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [0.0, 100.0], [1000.0, 100.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        line(&mut s, [0.0, -3000.0], [1000.0, -3000.0])?;
        assert!(s.doc()?.blocks.keys().all(|k| !k.starts_with("LAMB_ASSEMBLY_")));

        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let name = assembly_block_name(plan);
        let block = s.doc()?.block(&name).ok_or("no block")?.clone();
        s.execute("editview", &json!({ "viewId": null }))?;
        s.execute("layer.new", &json!({ "name": "NOTES", "current": true }))?;
        line(&mut s, [90_000.0, 90_000.0], [91_000.0, 90_000.0])?;
        assert!(Arc::ptr_eq(&block, s.doc()?.block(&name).ok_or("no block")?), "unrelated command left the block untouched");
        Ok(())
    }

    #[test]
    fn erasing_the_detail_tag_empties_the_block_but_keeps_it() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let name = assembly_block_name(plan);
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let d = s.doc()?;
        let tags: Vec<String> = d
            .model
            .iter()
            .chain(d.blocks.values().flat_map(|b| b.entities.iter()))
            .filter(|e| e.common.layer == "TAGS")
            .map(|e| e.handle.hex())
            .collect();
        assert!(!tags.is_empty(), "no tag entities");
        s.execute("erase", &json!({ "handles": tags }))?;
        assert!(assembly_lines(s.doc()?, plan)?.iter().all(|r| r.skipped.as_deref() == Some("untyped")));
        assert_eq!(block_lines(&s, &name)?, Some(Vec::new()));
        Ok(())
    }

    /// Model-space INSERTs of `block`: (handle, layer).
    pub(crate) fn model_inserts(d: &Drawing, block: &str) -> Vec<(Handle, String)> {
        d.model.iter().filter(|e| matches!(&e.kind, EntityKind::Insert(i) if i.block == block)).map(|e| (e.handle, e.common.layer.clone())).collect()
    }

    #[test]
    fn assemblyplan_gives_the_block_one_model_space_insert_on_its_own_layer() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let name = assembly_block_name(plan);
        let n = undo_len(&s)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let ins = model_inserts(s.doc()?, &name);
        assert_eq!(ins.len(), 1, "{ins:?}");
        assert_eq!(ins[0].1, name);
        assert!(s.doc()?.layers.iter().any(|l| l.name == name));
        let EntityKind::Insert(i) = &s.doc()?.model.iter().find(|e| e.handle == ins[0].0).ok_or("gone")?.kind else {
            return Err("not an insert".into());
        };
        assert_eq!((i.insert, i.scale, i.rotation, i.cols, i.rows), (Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 0.0, 1, 1));

        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(model_inserts(s.doc()?, &name).len(), 1, "a second ASSEMBLYPLAN keeps one");
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [0.0, 100.0], [1000.0, 100.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        assert_eq!(block_lines(&s, &name)?.map(|v| v.len()), Some(16), "observer regenerated");
        assert_eq!(model_inserts(s.doc()?, &name), ins, "the observer keeps the same insert");

        // DXF keeps the insert and its layer.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        let kept = model_inserts(&back, &name);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(kept[0].1, name);
        assert!(back.block(&name).is_some());

        s.execute("erase", &json!({ "handles": [ins[0].0.hex()] }))?;
        assert!(model_inserts(s.doc()?, &name).is_empty());
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(model_inserts(s.doc()?, &name).len(), 1, "erased insert restored");

        while undo_len(&s)? > n + 1 {
            s.undo()?;
        }
        assert_eq!(model_inserts(s.doc()?, &name).len(), 1);
        s.undo()?;
        let d = s.doc()?;
        assert!(d.block(&name).is_none() && model_inserts(d, &name).is_empty(), "one undo removes block and insert");
        assert!(!d.layers.iter().any(|l| l.name == name), "and the layer");
        Ok(())
    }

    pub(crate) fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    #[test]
    fn a_wall_thicker_than_its_detail_reports_a_conflict_on_every_run() -> R {
        let (mut s, plan) = room_with("exterior_face", true, 210.0)?;
        let n = undo_len(&s)?;
        let r = s.execute("wallconflicts", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n, "read-only: no undo step");
        let c = r["conflicts"].as_array().ok_or("no conflicts")?;
        assert_eq!(c.len(), 4, "{r}");
        for x in c {
            assert!((x["delta"].as_f64().ok_or("no delta")? + 10.0).abs() < 1e-9, "{x}");
            assert_eq!(x["toward"], "interior");
            assert_eq!(x["text"], "-10.0mm toward interior");
        }
        let a = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(a["conflicts"], r["conflicts"]);

        let (mut s, plan) = room_with("exterior_face", true, 200.0)?;
        assert_eq!(s.execute("wallconflicts", &json!({ "viewId": plan.0 }))?, json!({ "conflicts": [] }));
        Ok(())
    }

    #[test]
    fn wall_issues_list_each_undetailed_run_after_the_corners() -> R {
        let (mut s, plan) = room("exterior_face", false)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let list = wall_issues(s.doc()?)?;
        assert_eq!(list.len(), 4, "{list:?}");
        let p = DrawingProject::new(s.doc()?)?;
        let (graph, _) = graph_and_sides(&p, plan);
        for (i, u) in list.iter().enumerate() {
            assert_eq!(u.kind, IssueKind::UndetailedRun);
            assert_eq!(u.id, format!("undetailed_run:{plan}:{i}"));
            assert_eq!(u.priority, 7);
            assert_eq!(u.note, format!("Wall run {i} has no detail (untyped)"));
            assert_eq!(u.entity_ids.len(), 2, "{u:?}");
            assert_eq!(u.location, run_midpoint(&graph.runs[i]));
        }
        assert_eq!(serde_json::to_value(&list[0])?["kind"], "undetailed_run");

        let (mut s, plan) = room("exterior_face", true)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert!(wall_issues(s.doc()?)?.iter().all(|i| i.kind != IssueKind::UndetailedRun), "fully tagged room");
        Ok(())
    }

    #[test]
    fn two_different_edge_tags_list_the_runs_between_them() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let d2 = Id(s.execute("newdetail", &json!({ "name": "D2" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": d2.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        line(&mut s, [0.0, 30.0], [1000.0, 30.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("detailtag", &json!({ "detailViewId": d2.0, "tip": {"x": 2500.0, "y": 4000.0}, "bubble": {"x": 2500.0, "y": 5000.0} }))?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let runs = assembly_lines(s.doc()?, plan)?;
        let skipped: Vec<usize> = runs.iter().filter(|r| r.skipped.is_some()).map(|r| r.run).collect();
        assert_eq!(skipped.len(), 2, "the two side walls: {runs:?}");
        let all = wall_issues(s.doc()?)?;
        assert!(all.iter().any(|i| i.kind == IssueKind::UndetailedCorner), "{all:?}");
        let first_run = all.iter().position(|i| i.kind == IssueKind::UndetailedRun).ok_or("no run issue")?;
        assert!(all[first_run..].iter().all(|i| i.kind == IssueKind::UndetailedRun), "runs come after the corners: {all:?}");
        let listed: Vec<String> = all.into_iter().filter(|i| i.kind == IssueKind::UndetailedRun).map(|i| i.id).collect();
        assert_eq!(listed, skipped.iter().map(|i| format!("undetailed_run:{plan}:{i}")).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn wall_issues_list_each_plans_width_conflicts_then_undetailed_corners() -> R {
        let (mut s, plan) = room_with("exterior_face", true, 210.0)?;
        assert!(wall_issues(s.doc()?)?.is_empty(), "no assembly block, no issues");
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let list = wall_issues(s.doc()?)?;
        assert_eq!(list.len(), 8, "{list:?}");
        let p = DrawingProject::new(s.doc()?)?;
        let (graph, _) = graph_and_sides(&p, plan);
        for (i, w) in list[..4].iter().enumerate() {
            assert_eq!(w.kind, IssueKind::WidthConflict);
            assert_eq!(w.id, format!("width_conflict:{plan}:{i}"));
            assert_eq!(w.view_id, plan);
            assert_eq!(w.priority, 5);
            assert!(w.note.starts_with(&format!("Wall run {i}: -10.0mm toward ")), "{}", w.note);
            assert_eq!(w.entity_ids.len(), 2, "{w:?}");
            assert_eq!(w.location, run_midpoint(&graph.runs[i]));
        }
        for (j, c) in list[4..].iter().enumerate() {
            assert_eq!(c.kind, IssueKind::UndetailedCorner);
            assert_eq!(c.id, format!("undetailed_corner:{plan}:{j}"));
            assert_eq!(c.priority, 6);
            assert_eq!(c.location, graph.junctions[j].point);
            assert!(c.note.starts_with("Corner at (") && c.note.ends_with(") has no corner detail"), "{}", c.note);
            assert!(!c.entity_ids.is_empty());
        }
        let v = serde_json::to_value(&list[0])?;
        assert_eq!(v["kind"], "width_conflict");
        assert_eq!(serde_json::to_value(&list[4])?["kind"], "undetailed_corner");

        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        let list = wall_issues(s.doc()?)?;
        assert_eq!(list.len(), 8);
        assert!(list[4..].iter().all(|c| c.note.ends_with(") has no corner detail (mitred)")), "{list:?}");
        assert!(list[..4].iter().all(|w| !w.note.ends_with("(mitred)")));
        Ok(())
    }

    #[test]
    fn wallconflicts_refuses_a_detail_view_and_an_unknown_id() -> R {
        let (mut s, _plan) = room("exterior_face", true)?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        let n = undo_len(&s)?;
        let e = s.execute("wallconflicts", &json!({ "viewId": detail.0 })).err().ok_or("detail accepted")?;
        assert!(e.to_string().contains("Not a plan or section view"), "{e}");
        let e = s.execute("wallconflicts", &json!({ "viewId": 999_999 })).err().ok_or("unknown accepted")?;
        assert!(e.to_string().contains("No such view"), "{e}");
        assert_eq!(undo_len(&s)?, n);
        Ok(())
    }

    fn r6(v: f64) -> f64 {
        (v * 1e6).round() / 1e6
    }

    /// Each band of the run whose centreline is horizontal at `y` (within 1 mm): (band y, min x,
    /// max x), in lay order.
    fn horizontal_spans(runs: &[RunAssembly], graph: &lamb_core::derivation::wall_junctions::WallGraph, y: f64) -> T<Vec<(f64, f64, f64)>> {
        for r in runs {
            let lamb_core::derivation::walls::RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
            if (from.y - y).abs() < 1.0 && (to.y - y).abs() < 1.0 {
                return Ok(r.lines[..r.bands].iter().map(|l| (r6(l.from.y), r6(l.from.x.min(l.to.x)), r6(l.from.x.max(l.to.x)))).collect());
            }
        }
        Err(format!("no run at y = {y}").into())
    }

    fn block_xy(s: &Session, name: &str) -> T<Vec<(f64, f64, f64, f64, String)>> {
        let b = s.doc()?.block(name).ok_or("no block")?;
        let mut v = Vec::new();
        for e in b.entities.iter() {
            let EntityKind::Line(l) = &e.kind else { return Err("not a LINE".into()) };
            v.push((r6(l.a.x), r6(l.a.y), r6(l.b.x), r6(l.b.y), e.common.layer.clone()));
        }
        Ok(v)
    }

    /// A plan with a D-shaped room of 200 mm walls: straight bottom, left and top faces and a
    /// semicircular right end about (3000, 1100) — outer face radius 1100, inner 900, so the arc
    /// run's centreline has radius 1000 — and [`room`]'s exterior-face detail tagged on the bottom.
    pub(crate) fn d_room() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let v = |x: f64, y: f64, bulge: f64| json!({ "p": [x, y], "bulge": bulge });
        s.execute(
            "pline",
            &json!({ "vertices": [v(0.0, 0.0, 0.0), v(3000.0, 0.0, 1.0), v(3000.0, 2200.0, 0.0), v(0.0, 2200.0, 0.0)], "closed": true }),
        )?;
        s.execute(
            "pline",
            &json!({ "vertices": [v(200.0, 200.0, 0.0), v(3000.0, 200.0, 1.0), v(3000.0, 2000.0, 0.0), v(200.0, 2000.0, 0.0)], "closed": true }),
        )?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 1500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, plan))
    }

    #[test]
    fn an_arc_run_gets_its_bands_as_concentric_arcs_in_the_block() -> R {
        let (mut s, plan) = d_room()?;
        crate::maintain::install(&mut s);
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let arcs = graph.runs.iter().filter(|r| matches!(r.centreline, lamb_core::derivation::walls::RunCurve::Arc { .. })).count();
        assert_eq!(arcs, 1, "{:?}", graph.runs.iter().map(|r| &r.centreline).collect::<Vec<_>>());
        let runs = assembly_lines(d, plan)?;
        assert!(runs.iter().all(|r| r.skipped.is_none() && r.lines.len() == 3), "{runs:?}");

        let name = assembly_block_name(plan);
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let b = s.doc()?.block(&name).ok_or("no block")?.clone();
        let mut got_arcs: Vec<(f64, String, f64, f64)> = Vec::new();
        let mut lines = 0;
        for e in b.entities.iter() {
            match &e.kind {
                EntityKind::Arc(a) => {
                    assert_eq!((r6(a.center.x), r6(a.center.y)), (3000.0, 1100.0), "{a:?}");
                    got_arcs.push((r6(a.radius), e.common.layer.clone(), r6(a.start.to_degrees()), r6(a.end.to_degrees())));
                }
                EntityKind::Line(_) => lines += 1,
                k => return Err(format!("unexpected {k:?}").into()),
            }
        }
        assert_eq!(lines, runs.len() * 3 - 3, "straight runs keep LINEs");
        got_arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = |r: f64, l: &str| (r, l.to_string(), -90.0, 90.0);
        assert_eq!(got_arcs, [half(900.0, "GYP"), half(1050.0, "GYP"), half(1120.0, "CLAD")]);

        // A second ASSEMBLYPLAN and an unrelated edit leave the block as it is.
        assert!(block_matches(&b, &assembly_lines(s.doc()?, plan)?, &[], &[], &[]));
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let b = s.doc()?.block(&name).ok_or("no block")?.clone();
        assert!(block_matches(&b, &assembly_lines(s.doc()?, plan)?, &[], &[], &[]));
        s.execute("editview", &json!({ "viewId": null }))?;
        s.execute("layer.new", &json!({ "name": "NOTES", "current": true }))?;
        line(&mut s, [90_000.0, 90_000.0], [91_000.0, 90_000.0])?;
        assert!(Arc::ptr_eq(&b, s.doc()?.block(&name).ok_or("no block")?), "observer saw no difference");
        Ok(())
    }

    #[test]
    fn a_repeat_arrays_along_an_arc_run_as_chords() -> R {
        let (mut s, plan) = d_room()?;
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        crate::maintain::install(&mut s);

        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let runs = assembly_lines(d, plan)?;
        let arc =
            runs.iter().find(|r| matches!(graph.runs[r.run].centreline, lamb_core::derivation::walls::RunCurve::Arc { .. })).ok_or("no arc run")?;
        assert_eq!(arc.bands, 3);
        assert!(arc.lines[..3].iter().all(|l| l.arc.is_some()), "bands stay arcs");
        assert_eq!(arc.lines.len(), 3 + 9 * 4, "{arc:?}");
        for l in &arc.lines[3..] {
            assert!(l.arc.is_none() && l.layer == "STUD", "{l:?}");
            for pt in [l.from, l.to] {
                let r = r6((pt.x - 3000.0).hypot(pt.y - 1100.0));
                assert!(r == 1050.0 || r == 900.0, "{pt:?} at {r}");
            }
        }

        let name = assembly_block_name(plan);
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let b = s.doc()?.block(&name).ok_or("no block")?.clone();
        let total: usize = runs.iter().map(|r| r.lines.len()).sum();
        assert_eq!(b.entities.len(), total);
        let arcs = b.entities.iter().filter(|e| matches!(e.kind, EntityKind::Arc(_))).count();
        assert_eq!(arcs, 3, "only the bands are ARCs; the chords are LINEs");
        assert!(block_matches(&b, &assembly_lines(s.doc()?, plan)?, &[], &[], &[]));
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let b2 = s.doc()?.block(&name).ok_or("no block")?.clone();
        assert!(block_matches(&b2, &assembly_lines(s.doc()?, plan)?, &[], &[], &[]));
        assert_eq!(b2.entities.len(), total);
        Ok(())
    }

    #[test]
    fn block_matches_tells_an_arc_from_a_line_and_a_clockwise_arc_is_written_swapped() {
        let cw = AssemblyLine {
            from: Point2 { x: 0.0, y: 1000.0 },
            to: Point2 { x: 1000.0, y: 0.0 },
            layer: "A".into(),
            arc: Some(lamb_core::derivation::assembly::ArcSpan { center: Point2 { x: 0.0, y: 0.0 }, radius: 1000.0, ccw: false }),
        };
        let EntityKind::Arc(a) = line_entity(&cw) else { panic!("not an arc") };
        assert_eq!((r6(a.start.to_degrees()), r6(a.end.to_degrees())), (0.0, 90.0));
        let run = |l: AssemblyLine| RunAssembly {
            run: 0,
            detail: None,
            lines: vec![l],
            bands: 1,
            copies: vec![],
            face_band: false,
            skipped: None,
            conflict: None,
            face: None,
            hatches: vec![],
            copy_hatches: vec![],
        };
        let mut block = Block::new("X");
        block.entities.push(Entity {
            handle: cadcraft_doc::Handle(1),
            common: Common { layer: "A".into(), ..Common::default() },
            kind: line_entity(&cw),
        });
        assert!(block_matches(&block, &[run(cw.clone())], &[], &[], &[]));
        let straight = AssemblyLine { arc: None, ..cw.clone() };
        assert!(!block_matches(&block, &[run(straight)], &[], &[], &[]), "a LINE where an ARC is");
        let bigger = AssemblyLine { arc: Some(lamb_core::derivation::assembly::ArcSpan { radius: 1001.0, ..cw.arc.unwrap() }), ..cw };
        assert!(!block_matches(&block, &[run(bigger)], &[], &[], &[]));
    }

    #[test]
    fn mitre_moves_band_ends_at_undetailed_l_corners_onto_the_bisector() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        assert_eq!(r["lines"], 12, "{r}");
        assert_eq!(read_document(s.doc()?)?.mitre_plans, [plan]);
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let runs = assembly_lines(d, plan)?;
        assert_eq!(horizontal_spans(&runs, &graph, 100.0)?, [(-20.0, -20.0, 5020.0), (50.0, 50.0, 4950.0), (200.0, 200.0, 4800.0)]);
        assert_eq!(horizontal_spans(&runs, &graph, 3900.0)?, [(4020.0, -20.0, 5020.0), (3950.0, 50.0, 4950.0), (3800.0, 200.0, 4800.0)]);
        // The left run's bands meet the bottom ones on y = x.
        let mut met = 0;
        for r in &runs {
            let lamb_core::derivation::walls::RunCurve::Line { from, to } = graph.runs[r.run].centreline else { continue };
            if (from.x - 100.0).abs() < 1.0 && (to.x - 100.0).abs() < 1.0 {
                for l in &r.lines[..r.bands] {
                    let low = if l.from.y < l.to.y { l.from } else { l.to };
                    assert!((low.x - low.y).abs() < 1e-6, "{l:?}");
                    met += 1;
                }
            }
        }
        assert_eq!(met, 3);
        // The block holds the mitred lines.
        let block = block_xy(&s, &assembly_block_name(plan))?;
        assert!(block.iter().any(|l| l.1 == -20.0 && l.0.min(l.2) == -20.0 && l.0.max(l.2) == 5020.0), "{block:?}");

        // Without the option, a fresh fixture spans the centreline's x extent, as before.
        let (s, plan) = room("exterior_face", true)?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        assert_eq!(
            horizontal_spans(&assembly_lines(d, plan)?, &graph, 100.0)?,
            [(-20.0, 200.0, 4800.0), (50.0, 200.0, 4800.0), (200.0, 200.0, 4800.0)]
        );
        Ok(())
    }

    /// [`room`]'s detail and tag, but with an annex of 200 mm walls built onto the main room's east
    /// wall (outer face x = 5000): its bottom wall rises at 15° from (5000, 1000) to x = 6500, its
    /// top wall is horizontal at y = 2800..3000. The east wall's run is split into exterior, shared
    /// and exterior parts, and both annex walls are T branches with a single exterior side — the
    /// bottom one skewed, so its unmitred bands end on a cut square to the branch, not on the face.
    /// (A partition inside the room is no fixture for this: a run with a space on both sides lays no
    /// face detail, and a square branch's run already ends on the through run's face.)
    pub(crate) fn t_plan() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let tan = 15f64.to_radians().tan();
        let outer = [
            [0.0, 0.0],
            [5000.0, 0.0],
            [5000.0, 1000.0],
            [6500.0, 1000.0 + 1500.0 * tan],
            [6500.0, 3000.0],
            [5000.0, 3000.0],
            [5000.0, 4000.0],
            [0.0, 4000.0],
        ];
        s.execute("pline", &json!({ "vertices": outer, "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[200, 200], [4800, 200], [4800, 3800], [200, 3800]], "closed": true }))?;
        let k = 1000.0 + 200.0 / 15f64.to_radians().cos();
        let annex = [[5000.0, k], [6300.0, k + 1300.0 * tan], [6300.0, 2800.0], [5000.0, 2800.0]];
        s.execute("pline", &json!({ "vertices": annex, "closed": true }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, plan))
    }

    /// The T junctions of `graph` with their branch run and branch end.
    pub(crate) fn tees(
        graph: &lamb_core::derivation::wall_junctions::WallGraph,
    ) -> Vec<(Point2, usize, lamb_core::derivation::wall_junctions::RunEnd)> {
        graph.junctions.iter().filter_map(|j| tee_butt(j, &graph.runs).map(|(b, _, _)| (j.point, j.arms[b].run, j.arms[b].end))).collect()
    }

    /// The x of each band line's end at `end`.
    fn end_xs(a: &RunAssembly, end: lamb_core::derivation::wall_junctions::RunEnd) -> Vec<f64> {
        use lamb_core::derivation::wall_junctions::RunEnd;
        a.lines[..a.bands].iter().map(|l| r6(if end == RunEnd::Start { l.from.x } else { l.to.x })).collect()
    }

    #[test]
    fn mitre_butts_a_t_branch_s_bands_into_the_through_run_s_face() -> R {
        let (s, plan) = t_plan()?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let off = assembly_lines(d, plan)?;
        let tees = tees(&graph);
        assert_eq!(tees.len(), 2, "{:?}", graph.junctions);
        for &(_, run, _) in &tees {
            assert!(off[run].skipped.is_none() && off[run].bands == 3, "{:?}", off[run]);
        }
        // Unmitred, the skewed branch's bands end on a cut square to it, not on the face.
        let skewed = tees.iter().find(|t| end_xs(&off[t.1], t.2).iter().any(|x| (x - 5000.0).abs() > 1.0)).ok_or("no skewed branch")?;

        let (mut s, plan) = t_plan()?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        let d = s.doc()?;
        let on = assembly_lines(d, plan)?;
        for &(_, run, end) in &tees {
            assert_eq!(end_xs(&on[run], end), [5000.0; 3], "butted on the face x = 5000: {:?}", on[run]);
        }
        assert_ne!(on[skewed.1].lines, off[skewed.1].lines);
        // The through runs' band ends at the T nodes are as with mitre off.
        let branch_runs: Vec<usize> = tees.iter().map(|t| t.1).collect();
        for i in (0..graph.runs.len()).filter(|i| !branch_runs.contains(i)) {
            let near = |a: &RunAssembly| -> Vec<(f64, f64)> {
                a.lines[..a.bands]
                    .iter()
                    .flat_map(|l| [l.from, l.to])
                    .filter(|q| tees.iter().any(|t| (q.x - t.0.x).abs() < 300.0 && (q.y - t.0.y).abs() < 300.0))
                    .map(|q| (r6(q.x), r6(q.y)))
                    .collect()
            };
            assert_eq!(near(&on[i]), near(&off[i]), "run {i}");
        }
        // RESOLVE's notes: the T corners and the L corners read "(mitred)".
        let corners: Vec<Issue> = wall_issues(d)?.into_iter().filter(|c| c.kind == IssueKind::UndetailedCorner).collect();
        for t in &tees {
            let c = corners.iter().find(|c| c.location == t.0).ok_or("no T issue")?;
            assert!(c.note.ends_with("(mitred)"), "{}", c.note);
        }
        assert!(corners.iter().all(|c| c.note.ends_with("(mitred)")), "{corners:?}");
        // Mitre off again leaves the branches as they were.
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": false }))?;
        let back = assembly_lines(s.doc()?, plan)?;
        for &(_, run, _) in &tees {
            assert_eq!(back[run].lines, off[run].lines);
        }
        Ok(())
    }

    #[test]
    fn corner_tagged_junctions_stay_unmitred_and_mitre_false_or_undo_restores() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        // Two different corner details on the bottom corners: those two junctions are tagged; the
        // top two see both details across their gap and resolve to a conflict, still undetailed.
        let d1 = Id(s.execute("newdetail", &json!({ "name": "D0" }))?["viewId"].as_u64().ok_or("no id")?);
        let d2 = Id(s.execute("newdetail", &json!({ "name": "D2" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        for (detail, tip) in [(d1, (0.0, 0.0)), (d2, (5000.0, 0.0))] {
            s.execute("detailtag", &json!({ "detailViewId": detail.0, "corner": true, "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": tip.0 - 1000.0, "y": tip.1 - 1000.0} }))?;
        }
        without_assembly(&mut s)?;
        let (_, corners) = resolve_view_details(s.doc()?, plan)?;
        assert_eq!(corners.iter().filter(|c| matches!(c, RunDetail::Tagged(_))).count(), 2, "{corners:?}");
        assert_eq!(corners.iter().filter(|c| matches!(c, RunDetail::Conflict | RunDetail::Untyped)).count(), 2, "{corners:?}");
        let unmitred = {
            s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
            let b = block_xy(&s, &assembly_block_name(plan))?;
            s.undo()?;
            b
        };

        let name = assembly_block_name(plan);
        let n = undo_len(&s)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        assert_eq!(undo_len(&s)?, n + 1, "flag and block in one undo step");
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let runs = assembly_lines(d, plan)?;
        assert_eq!(
            horizontal_spans(&runs, &graph, 100.0)?,
            [(-20.0, 200.0, 4800.0), (50.0, 200.0, 4800.0), (200.0, 200.0, 4800.0)],
            "tagged corners"
        );
        assert_eq!(
            horizontal_spans(&runs, &graph, 3900.0)?,
            [(4020.0, -20.0, 5020.0), (3950.0, 50.0, 4950.0), (3800.0, 200.0, 4800.0)],
            "untagged corners"
        );
        let mitred = block_xy(&s, &name)?;
        assert_ne!(mitred, unmitred);

        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": false }))?;
        assert_eq!(block_xy(&s, &name)?, unmitred);
        assert!(read_document(s.doc()?)?.mitre_plans.is_empty());
        s.undo()?;
        assert_eq!(block_xy(&s, &name)?, mitred, "undo restores the mitred block");
        assert_eq!(read_document(s.doc()?)?.mitre_plans, [plan]);
        s.undo()?;
        assert!(s.doc()?.block(&name).is_none());
        assert!(read_document(s.doc()?)?.mitre_plans.is_empty(), "undo removes the flag too");

        let e = s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": "yes" })).err().ok_or("accepted a string")?;
        assert!(e.to_string().contains("mitre must be"), "{e}");
        Ok(())
    }

    #[test]
    fn an_unrelated_edit_keeps_the_mitred_block() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        let name = assembly_block_name(plan);
        let block = s.doc()?.block(&name).ok_or("no block")?.clone();
        s.execute("editview", &json!({ "viewId": null }))?;
        s.execute("layer.new", &json!({ "name": "NOTES", "current": true }))?;
        line(&mut s, [90_000.0, 90_000.0], [91_000.0, 90_000.0])?;
        assert!(Arc::ptr_eq(&block, s.doc()?.block(&name).ok_or("no block")?), "observer saw no difference");
        // Omitting `mitre` keeps the option.
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(read_document(s.doc()?)?.mitre_plans, [plan]);
        Ok(())
    }
    fn prompt_default(s: &Session) -> Option<String> {
        s.current_prompt().and_then(|p| p.default)
    }

    #[test]
    fn the_interactive_assemblyplan_matches_the_parameter_form_and_keeps_or_sets_mitre() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let name = assembly_block_name(plan);
        let n = undo_len(&s)?;
        s.start("assemblyplan")?;
        let p = s.current_prompt().ok_or("no prompt")?;
        assert_eq!(p.display(), "Mitre corners that have no corner detail? [Yes/No] <No>:");
        s.input(Input::Enter)?;
        assert!(s.running.is_none());
        assert_eq!(undo_len(&s)?, n + 1);
        assert!(s.log.iter().any(|l| l == "Assembly plan: 12 lines, 0 runs skipped, 0 width conflicts"), "{:?}", s.log);
        let interactive = block_xy(&s, &name)?;
        assert!(read_document(s.doc()?)?.mitre_plans.is_empty(), "Enter keeps the setting");
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(block_xy(&s, &name)?, interactive);

        s.start("assemblyplan")?;
        s.input(Input::Text("x".into()))?;
        assert!(s.running.is_some(), "re-asks");
        assert!(s.log.iter().any(|l| l == "Yes or No"), "{:?}", s.log);
        s.input(Input::Text("Y".into()))?;
        assert!(s.running.is_none());
        assert_eq!(read_document(s.doc()?)?.mitre_plans, [plan]);
        let mitred = block_xy(&s, &name)?;
        assert_ne!(mitred, interactive);
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        assert_eq!(block_xy(&s, &name)?, mitred);

        s.start("assemblyplan")?;
        assert_eq!(prompt_default(&s).as_deref(), Some("Yes"));
        s.input(Input::Enter)?;
        assert_eq!(read_document(s.doc()?)?.mitre_plans, [plan], "Enter keeps Yes");
        assert_eq!(block_xy(&s, &name)?, mitred);
        Ok(())
    }

    #[test]
    fn the_interactive_wallconflicts_lists_each_conflict_without_an_undo_step() -> R {
        let (mut s, _plan) = room_with("exterior_face", true, 210.0)?;
        let n = undo_len(&s)?;
        s.log.clear();
        s.start("wallconflicts")?;
        assert!(s.running.is_none());
        assert_eq!(undo_len(&s)?, n);
        let lines: Vec<&String> = s.log.iter().filter(|l| l.starts_with("Run ")).collect();
        assert_eq!(lines.len(), 4, "{:?}", s.log);
        assert!(lines.iter().all(|l| l.ends_with(": -10.0mm toward interior")), "{lines:?}");

        let (mut s, _plan) = room_with("exterior_face", true, 200.0)?;
        s.start("wallconflicts")?;
        assert!(s.log.iter().any(|l| l == "No width conflicts: every detailed wall matches its detail."), "{:?}", s.log);
        Ok(())
    }

    #[test]
    fn the_interactive_forms_refuse_without_an_edited_plan_and_change_nothing() -> R {
        let (mut s, _plan) = room_with("exterior_face", true, 210.0)?;
        let detail = detail_id(&s)?;
        for edit in [json!({ "viewId": detail.0 }), json!({})] {
            s.execute("editview", &edit)?;
            if edit == json!({}) {
                assert_eq!(crate::detailtags::edited_plan(&s), Err("Edit a plan view first (EDITVIEW)".to_owned()));
                assert_eq!(edited_wall_view(&s), Err("Edit a plan or section view first (EDITVIEW)".to_owned()));
            }
            for cmd in ["assemblyplan", "wallconflicts", "wallfit"] {
                edited_wall_view(&s).err().ok_or("a plan is edited")?;
                let why = crate::wallrun::needs_wall_view(&cmd.to_ascii_uppercase());
                let before = s.doc()?.clone();
                let n = undo_len(&s)?;
                s.log.clear();
                s.start(cmd)?;
                assert!(s.running.is_none(), "{cmd}");
                assert!(s.log.contains(&why), "{cmd}: {:?}", s.log);
                assert_eq!(undo_len(&s)?, n, "{cmd}");
                assert_eq!(*s.doc()?, before, "{cmd}");
            }
        }
        Ok(())
    }
    /// `detailtags.rs`'s section fixture: a plan with section `A-A`, edited, holding two vertical
    /// `WALL-EXT` faces (u 0 and `inner`, z 0..3000) and two horizontal `FLOOR` faces (z 1000 and
    /// 1250, u `inner`..4000), all SETROLE cut; and a vertical detail `SD` with an exterior-face
    /// reference (0,0)–(1000,0), a `GYP` band at y = 50 and a `STUD` repeat (38 × 150 at x 100, pitch
    /// 400), edge-tagged on the wall. Returns (session, section).
    pub(crate) fn section_wall(inner: f64) -> T<(Session, Id)> {
        section_fixture(inner / 2.0, None, |s| {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
            s.execute(
                "pline",
                &json!({ "vertices": [[inner, 250.0], [4000.0 - inner, 250.0], [4000.0 - inner, 2750.0], [inner, 2750.0]], "closed": true }),
            )?;
            Ok(())
        })
    }

    /// LAMB T681: a room on any layer its tag sits on is detailed like one on `WALL-EXT` — as
    /// polylines or exploded into LINEs.
    #[test]
    fn a_room_on_any_tagged_layer_takes_the_detail_and_lays_its_bands() -> R {
        for (layer, exploded) in [("WALL-EXT", false), ("A-WALL", false), ("A-WALL", true), ("0", true)] {
            let (s, plan) = room_on(layer, exploded, "exterior_face", true, 200.0)?;
            let (runs, _) = resolve_view_details(s.doc()?, plan)?;
            assert_eq!(runs.len(), 4, "{layer} exploded={exploded}");
            assert!(runs.iter().all(|r| !matches!(r, RunDetail::Untyped)), "{layer} exploded={exploded}: {runs:?}");
            let laid = assembly_lines(s.doc()?, plan)?;
            assert_eq!(laid.iter().map(|r| r.bands).collect::<Vec<_>>(), vec![3; 4], "{layer} exploded={exploded}");
        }
        Ok(())
    }

    /// LAMB T681: a section whose cut faces are on layer `0` takes a section detail tagged on a face.
    #[test]
    fn a_section_with_cut_faces_on_layer_0_takes_its_detail() -> R {
        let (s, sec) = section_fixture(0.0, None, |s| {
            s.execute("layer.current", &json!({ "name": "0" }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]], "closed": true }))?;
            s.execute("pline", &json!({ "vertices": [[300, 250], [3700, 250], [3700, 2750], [300, 2750]], "closed": true }))?;
            Ok(())
        })?;
        let (runs, _) = resolve_view_details(s.doc()?, sec)?;
        assert!(runs.iter().any(|r| matches!(r, RunDetail::Tagged(_))), "{runs:?}");
        assert!(crate::detailtags::view_detail_tags(s.doc()?, sec)?.unattached.is_empty());
        Ok(())
    }

    /// `section_wall`'s plan, section and `SD` detail with the section's cut faces drawn by `faces`,
    /// an `outsidepoint` at `outside` if given, and `SD` edge-tagged at (`tip_u`, 2000).
    pub(crate) fn section_fixture(tip_u: f64, outside: Option<(f64, f64)>, faces: impl FnOnce(&mut Session) -> R) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let sd = Id(s.execute("newdetail", &json!({ "name": "SD", "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sd.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 300.0], [1000.0, 300.0])?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [500, 0], "at": [300, -300] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let r =
            s.execute("newsectionline", &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": 0}, "cutTo": {"x": 5000, "y": 0} }))?;
        let sec = Id(r["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        faces(&mut s)?;
        let hs: Vec<String> = s.doc()?.block(&view_block_name(sec)).ok_or("no block")?.entities.iter().map(|e| e.handle.hex()).collect();
        s.execute("setrole", &json!({ "handles": hs, "role": "cut" }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        if let Some((x, y)) = outside {
            s.execute("outsidepoint", &json!({ "point": {"x": x, "y": y} }))?;
        }
        s.execute("detailtag", &json!({ "detailViewId": sd.0, "tip": {"x": tip_u, "y": 2000.0}, "bubble": {"x": -1000.0, "y": 2500.0} }))?;
        without_assembly(&mut s)?;
        Ok((s, sec))
    }

    /// T456's open section: a `WALL-EXT` pair at u 0/300 (z 0..3000) and a `FLOOR` pair at z
    /// 1000/1250 from the wall's inner face to u 4000 — a structure that doesn't close.
    fn open_section(outside: Option<(f64, f64)>) -> T<(Session, Id)> {
        section_fixture(150.0, outside, |s| {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [0, 3000]] }))?;
            s.execute("pline", &json!({ "vertices": [[300, 0], [300, 3000]] }))?;
            s.execute("layer.new", &json!({ "name": "FLOOR", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[300, 1000], [4000, 1000]] }))?;
            s.execute("pline", &json!({ "vertices": [[300, 1250], [4000, 1250]] }))?;
            Ok(())
        })
    }

    #[test]
    fn an_open_section_takes_its_exterior_side_from_the_tag_s_bubble_or_an_outside_point() -> R {
        // Without a point the tag's bubble (u -1000) gives the wall run the same side (LAMB T615).
        let (s, sec) = open_section(None)?;
        let tagged = section_left_run(&s, sec)?;
        let bare = assembly_lines(s.doc()?, sec)?;
        let r = bare.iter().find(|r| r.run == tagged).ok_or("no tagged run")?;
        assert_eq!((r.skipped.as_deref(), r.conflict), (None, None), "{r:?}");
        let bare = r.clone();

        // With the point at u -1000: the bands are measured from the wall's u 0 face.
        let (mut s, sec) = open_section(Some((-1000.0, 1500.0)))?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, sec);
        let tagged = section_left_run(&s, sec)?;
        let runs = assembly_lines(d, sec)?;
        let r = runs.iter().find(|r| r.run == tagged).ok_or("no tagged run")?;
        assert_eq!((r.skipped.as_deref(), r.conflict), (None, None), "{r:?}");
        assert_eq!(r.lines, bare.lines);
        let RunCurve::Line { from, to } = graph.runs[tagged].centreline else { return Err("arc run".into()) };
        let len = (to.x - from.x).hypot(to.y - from.y);
        let copies = ((len - 138.0) / 400.0).floor() as usize + 1;
        assert_eq!((r.bands, r.lines.len()), (2, 2 + 4 * copies), "{r:?}");
        let mut us: Vec<f64> = r.lines[..2].iter().map(|l| r6(l.from.x)).collect();
        us.sort_by(f64::total_cmp);
        assert_eq!(us, [50.0, 300.0]);
        assert!(r.lines[2..].iter().all(|l| l.layer == "STUD"));
        let total: usize = runs.iter().map(|r| r.lines.len()).sum();
        let out = s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        assert_eq!(out["lines"].as_u64(), Some(total as u64), "{out}");
        assert_eq!(s.doc()?.block(&assembly_block_name(sec)).ok_or("no block")?.entities.len(), total);
        Ok(())
    }

    /// LAMB T826: a floor between two storeys stops the lower left wall's tag, and the upper storey's
    /// outside walls are laid too, every band measured from the outer face.
    #[test]
    fn a_two_storey_section_lays_every_outside_wall_from_its_outer_face() -> R {
        let (mut s, sec) = section_fixture(150.0, None, |s| {
            let rects = [("FLOOR", 0, 2700, 5000, 3000), ("WALL-EXT", 0, 0, 300, 2700), ("WALL-EXT", 4700, 0, 5000, 2700)];
            for (layer, u0, z0, u1, z1) in rects.into_iter().chain([("WALL-EXT", 0, 3000, 300, 5700), ("WALL-EXT", 4700, 3000, 5000, 5700)]) {
                let cmd = if s.doc()?.layers.iter().any(|l| l.name == layer) { "layer.current" } else { "layer.new" };
                s.execute(cmd, &json!({ "name": layer, "current": true }))?;
                s.execute("pline", &json!({ "vertices": [[u0, z0], [u1, z0], [u1, z1], [u0, z1]], "closed": true }))?;
            }
            Ok(())
        })?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, sec);
        let mut outer = Vec::new();
        for r in assembly_lines(d, sec)? {
            let RunCurve::Line { from, to } = graph.runs[r.run].centreline else { return Err("arc run".into()) };
            if (from.x - to.x).abs() > 1e-6 {
                continue;
            }
            assert_eq!((r.skipped.as_deref(), r.bands), (None, 2), "wall at u {} z {}", from.x, from.y);
            // `SD`'s first line is 50 mm in from the exterior face, its second on the interior one.
            let mut us: Vec<f64> = r.lines[..2].iter().map(|l| r6(l.from.x)).collect();
            us.sort_by(f64::total_cmp);
            outer.push((us, from.y.min(to.y) > 2700.0));
        }
        outer.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.1.cmp(&b.1)));
        let (left, right) = (vec![50.0, 300.0], vec![4700.0, 4950.0]);
        assert_eq!(outer, [(left.clone(), false), (left, true), (right.clone(), false), (right, true)]);
        // The laid block holds the upper storey's bands.
        let block = d.block(&assembly_block_name(sec)).ok_or("no block")?;
        for u in [50.0, 4950.0] {
            let laid = block
                .entities
                .iter()
                .any(|e| matches!(&e.kind, EntityKind::Line(l) if r6(l.a.x) == u && r6(l.b.x) == u && l.a.y.max(l.b.y) > 5000.0));
            assert!(laid, "no upper band at u {u}");
        }
        Ok(())
    }

    #[test]
    fn a_section_detail_lays_its_bands_and_repeats_along_the_section_s_cut_wall() -> R {
        let (mut s, sec) = section_wall(300.0)?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, sec);
        let runs = assembly_lines(d, sec)?;
        let tagged = section_left_run(&s, sec)?;
        let r = runs.iter().find(|r| r.run == tagged).ok_or("no tagged run")?;
        assert_eq!((r.skipped.as_deref(), r.conflict), (None, None), "{r:?}");
        let RunCurve::Line { from, to } = graph.runs[tagged].centreline else { return Err("arc run".into()) };
        let len = (to.x - from.x).hypot(to.y - from.y);
        let copies = ((len - 138.0) / 400.0).floor() as usize + 1;
        assert_eq!((r.bands, r.lines.len()), (2, 2 + 4 * copies), "{r:?}");
        // Exterior face at u = 0: the bands at u 50 and 300, along the run's z extent.
        let mut us: Vec<f64> = r.lines[..2].iter().map(|l| r6(l.from.x)).collect();
        us.sort_by(f64::total_cmp);
        assert_eq!(us, [50.0, 300.0]);
        for l in &r.lines[..2] {
            assert_eq!((r6(l.from.x), l.layer.as_str()), (r6(l.to.x), "GYP"));
            let (lo, hi) = (l.from.y.min(l.to.y), l.from.y.max(l.to.y));
            assert_eq!((r6(lo), r6(hi)), (r6(from.y.min(to.y)), r6(from.y.max(to.y))));
        }
        assert!(r.lines[2..].iter().all(|l| l.layer == "STUD"));
        let total: usize = runs.iter().map(|r| r.lines.len()).sum();

        let n = undo_len(&s)?;
        let out = s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        assert_eq!(out["lines"].as_u64(), Some(total as u64), "{out}");
        assert!(total > 0);
        let name = assembly_block_name(sec);
        assert_eq!(s.doc()?.block(&name).ok_or("no block")?.entities.len(), total);
        assert_eq!(model_inserts(s.doc()?, &name).len(), 1);
        assert_eq!(undo_len(&s)?, n + 1);
        Ok(())
    }

    /// T463's joists: [`open_section`] with its host plan placed at a rotated, moved transform, an
    /// outside point below the floor and `SD` also tagged on the floor, so the floor run lays the
    /// stud repeat (pitch 400) as joists. Returns (session, section, plan), editing the section.
    pub(crate) fn joist_section() -> T<(Session, Id, Id)> {
        let (mut s, sec) = open_section(Some((-1000.0, 1500.0)))?;
        s.execute("outsidepoint", &json!({ "point": {"x": 2000.0, "y": 500.0} }))?;
        let doc = read_document(s.doc()?)?;
        let sd = doc.views.iter().find(|v| v.name() == "SD").ok_or("no SD")?.id();
        let plan = doc.views.iter().find(|v| matches!(v, AnyView::Plan(_))).ok_or("no plan")?.id();
        s.execute("detailtag", &json!({ "detailViewId": sd.0, "tip": {"x": 2000.0, "y": 1000.0}, "bubble": {"x": 2500.0, "y": 500.0} }))?;
        let moved = lamb_core::geometry::Transform2D { origin_x: 1000.0, origin_y: 500.0, rotation: 0.25 };
        crate::studgrid::tests::place(&mut s, plan, moved)?;
        Ok((s, sec, plan))
    }

    /// The section's floor run (horizontal centreline) and its laid assembly.
    pub(crate) fn floor_run(d: &Drawing, sec: Id) -> T<RunAssembly> {
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, sec);
        let i = graph
            .runs
            .iter()
            .position(|r| matches!(r.centreline, RunCurve::Line { from, to } if (from.y - to.y).abs() < 1e-9))
            .ok_or("no floor run")?;
        Ok(assembly_lines(d, sec)?.into_iter().find(|r| r.run == i).ok_or("floor run not laid")?)
    }

    #[test]
    fn a_section_s_joists_take_the_project_grid_and_its_cut_walls_do_not() -> R {
        let (mut s, sec, plan) = joist_section()?;
        let wall = section_left_run(&s, sec)?;
        let wall_lines =
            |d: &Drawing| -> T<Vec<AssemblyLine>> { Ok(assembly_lines(d, sec)?.into_iter().find(|r| r.run == wall).ok_or("no wall run")?.lines) };
        let (wall_before, floor_before) = (wall_lines(s.doc()?)?, floor_run(s.doc()?, sec)?);
        assert_eq!(floor_before.skipped, None, "{floor_before:?}");
        assert!(floor_before.lines.len() > floor_before.bands, "the floor lays joists");

        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("studgrid", &json!({ "point": {"x": 13.0, "y": 7.0}, "pitch": 400 }))?;
        let d = s.doc()?;
        assert_eq!(wall_lines(d)?, wall_before, "a wall cut in section never takes the grid");
        let floor = floor_run(d, sec)?;
        assert_ne!(floor.lines, floor_before.lines, "the joists moved onto the grid");
        let (g, pitch) = crate::studgrid::project_grid(d).ok_or("no grid")?;
        let p = DrawingProject::new(d)?;
        use lamb_core::derivation::read::ProjectRead;
        let (v, host) = (p.view(sec).ok_or("no section")?, p.view(plan).ok_or("no plan")?);
        let basis = lamb_core::derivation::projection::vertical_basis(&v, &host)?;
        let u0 = lamb_core::derivation::projection::project_to_u(&basis, g);
        let copies: Vec<&[AssemblyLine]> = floor.lines[floor.bands..].chunks(4).collect();
        assert!(!copies.is_empty());
        for c in copies {
            let xs = c.iter().flat_map(|l| [l.from.x, l.to.x]);
            let (lo, hi) = (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max));
            let u = lamb_core::derivation::projection::vertical_local_to_uz(&v, Point2 { x: (lo + hi) / 2.0, y: 1125.0 }).u;
            let m = (u - u0).rem_euclid(pitch);
            assert!(m < 1e-6 || pitch - m < 1e-6, "joist at u {u} off the grid through u {u0}");
        }
        Ok(())
    }

    #[test]
    fn a_stud_move_point_on_a_section_s_floor_run_moves_one_joist() -> R {
        let (mut s, sec, plan) = joist_section()?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("studgrid", &json!({ "point": {"x": 13.0, "y": 7.0}, "pitch": 400 }))?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        let centres = |d: &Drawing| -> T<Vec<f64>> {
            let f = floor_run(d, sec)?;
            let mut xs: Vec<f64> = f.lines[f.bands..]
                .chunks(4)
                .map(|c| {
                    let xs = c.iter().flat_map(|l| [l.from.x, l.to.x]);
                    let (lo, hi) = (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max));
                    ((lo + hi) / 2.0 * 1e6).round() / 1e6
                })
                .collect();
            xs.sort_by(f64::total_cmp);
            Ok(xs)
        };
        let before = centres(s.doc()?)?;
        assert!(before.len() > 2);
        let y = {
            let p = DrawingProject::new(s.doc()?)?;
            let (graph, _) = graph_and_sides(&p, sec);
            graph
                .runs
                .iter()
                .find_map(|r| match r.centreline {
                    RunCurve::Line { from, to } if (from.y - to.y).abs() < 1e-9 => Some(from.y),
                    _ => None,
                })
                .ok_or("no floor run")?
        };
        let x0 = before[before.len() / 2];
        s.execute("studmove", &json!({ "point": {"x": x0 + 60.0, "y": y} }))?;
        let after = centres(s.doc()?)?;
        let mut want: Vec<f64> = before.iter().copied().filter(|&x| x != x0).chain([((x0 + 60.0) * 1e6).round() / 1e6]).collect();
        want.sort_by(f64::total_cmp);
        assert_eq!(after, want);
        Ok(())
    }

    #[test]
    fn moving_the_grid_in_a_plan_relays_a_section_s_block_in_that_undo_step() -> R {
        let (mut s, sec, plan) = joist_section()?;
        crate::maintain::install(&mut s);
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let h = s.execute("studgrid", &json!({ "point": {"x": 13.0, "y": 7.0}, "pitch": 400 }))?["handle"].as_str().ok_or("no handle")?.to_owned();
        let name = assembly_block_name(sec);
        let before = s.doc()?.block(&name).ok_or("no block")?.clone();
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": [h], "delta": [100, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let d = s.doc()?;
        let block = d.block(&name).ok_or("no block")?;
        assert!(!Arc::ptr_eq(&before, block), "rewritten");
        assert!(block_matches(block, &assembly_lines(d, sec)?, &corner_assembly(d, sec)?, &opening_assembly(d, sec)?, &end_assembly(d, sec)?));
        s.undo()?;
        assert_eq!(**s.doc()?.block(&name).ok_or("no block")?, *before, "undo restores the section's block");
        Ok(())
    }

    /// The section's run whose centreline is vertical near u = 0 (the tagged wall).
    fn section_left_run(s: &Session, sec: Id) -> T<usize> {
        let p = DrawingProject::new(s.doc()?)?;
        let (graph, _) = graph_and_sides(&p, sec);
        graph
            .runs
            .iter()
            .position(|r| matches!(r.centreline, RunCurve::Line { from, to } if from.x < 1000.0 && (from.x - to.x).abs() < 1e-9))
            .ok_or_else(|| "no left wall run".into())
    }

    #[test]
    fn moving_a_section_face_rewrites_the_section_s_assembly_block_in_the_same_undo_step() -> R {
        let (mut s, sec) = section_wall(300.0)?;
        crate::maintain::install(&mut s);
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let name = assembly_block_name(sec);
        let before = s.doc()?.block(&name).ok_or("no block")?.clone();
        let outer = s
            .doc()?
            .block(&view_block_name(sec))
            .ok_or("no section block")?
            .entities
            .iter()
            .find(|e| e.common.layer == "WALL-EXT" && to_polyline(e).is_ok_and(|c| c.polyline.start.x == 0.0 && c.polyline.start.y == 0.0))
            .ok_or("no outer face")?
            .handle;
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": [outer.hex()], "delta": [-20, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let d = s.doc()?;
        let block = d.block(&name).ok_or("no block")?;
        assert!(!Arc::ptr_eq(&before, block), "rewritten");
        assert!(block_matches(block, &assembly_lines(d, sec)?, &corner_assembly(d, sec)?, &opening_assembly(d, sec)?, &end_assembly(d, sec)?));
        // The exterior face moved to u = −20: the GYP bands sit at u 30 and 280.
        let mut us: Vec<f64> = block
            .entities
            .iter()
            .filter(|e| e.common.layer == "GYP")
            .filter_map(|e| if let EntityKind::Line(l) = &e.kind { Some(r6(l.a.x)) } else { None })
            .collect();
        us.sort_by(f64::total_cmp);
        us.dedup();
        assert!(us.contains(&30.0) && us.contains(&280.0), "{us:?}");

        s.undo()?;
        assert_eq!(undo_len(&s)?, n);
        assert!(Arc::ptr_eq(&before, s.doc()?.block(&name).ok_or("no block")?), "undo restores the block");
        Ok(())
    }

    #[test]
    fn wallconflicts_and_resolve_report_a_section_s_width_mismatch() -> R {
        let (mut s, sec) = section_wall(310.0)?;
        let left = section_left_run(&s, sec)?;
        let n = undo_len(&s)?;
        let r = s.execute("wallconflicts", &json!({ "viewId": sec.0 }))?;
        assert_eq!(undo_len(&s)?, n, "read-only");
        let c = r["conflicts"].as_array().ok_or("no conflicts")?;
        let mine = c.iter().find(|x| x["run"].as_u64() == Some(left as u64)).ok_or("no conflict on the tagged wall")?;
        assert_eq!(mine["text"], "-10.0mm toward interior", "{r}");

        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let r = s.execute("resolve", &json!({}))?;
        let id = format!("width_conflict:{sec}:{left}");
        let issue = r["issues"].as_array().ok_or("no issues")?.iter().find(|i| i["id"] == json!(id)).ok_or("not in RESOLVE")?;
        assert_eq!(issue["viewId"], json!(sec.0));
        assert!(issue["note"].as_str().is_some_and(|n| n.ends_with("-10.0mm toward interior")), "{issue}");
        Ok(())
    }

    #[test]
    fn wallrun_names_a_section_wall_and_wallfit_fits_it() -> R {
        let (mut s, sec) = section_wall(310.0)?;
        let left = section_left_run(&s, sec)?;
        let r = s.execute("wallrun", &json!({ "viewId": sec.0, "point": {"x": 155, "y": 1500} }))?;
        assert_eq!(r["run"].as_u64(), Some(left as u64), "{r}");
        assert_eq!((r["detail"]["state"].as_str(), r["detail"]["name"].as_str()), (Some("tagged"), Some("SD")), "{r}");
        assert_eq!(r["conflict"], "-10.0mm toward interior");

        let n = undo_len(&s)?;
        let r = s.execute("wallfit", &json!({ "viewId": sec.0 }))?;
        assert!(r["fitted"].as_array().is_some_and(|f| f.contains(&json!(left))), "{r}");
        assert_eq!(undo_len(&s)?, n + 1);
        Ok(())
    }

    /// A corner detail `CD` (vertical when `vertical`): a corner reference polyline (−1000,0)→(0,0)→(0,1000) of `kind`, a
    /// `CRN-A` line (0,0)–(0,1000) and a `CRN-B` band (−1000,200)–(0,200) putting the wall side at
    /// +y; corner-tagged at `tip` in `view`, which is edited afterwards.
    pub(crate) fn corner_detail(s: &mut Session, view: Id, kind: &str, vertical: bool, tip: (f64, f64)) -> T<Id> {
        let mut p = json!({ "name": "CD" });
        if vertical {
            p["cutDirection"] = json!("vertical");
        }
        let cd = Id(s.execute("newdetail", &p)?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        let before = all_handles(s)?;
        s.execute("pline", &json!({ "vertices": [[-1000.0, 0.0], [0.0, 0.0], [0.0, 1000.0]] }))?;
        let r = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("pline not drawn")?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": kind }))?;
        s.execute("layer.new", &json!({ "name": "CRN-A", "current": true }))?;
        line(s, [0.0, 0.0], [0.0, 1000.0])?;
        s.execute("layer.new", &json!({ "name": "CRN-B", "current": true }))?;
        line(s, [-1000.0, 200.0], [0.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute(
            "detailtag",
            &json!({ "detailViewId": cd.0, "corner": true, "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": tip.0 - 1000.0, "y": tip.1 - 1000.0} }),
        )?;
        without_assembly(s)?;
        Ok(cd)
    }

    /// The corner lines of `corners` as rounded tuples with layers, in write order.
    fn corner_xy(corners: &[CornerAssembly]) -> Vec<(f64, f64, f64, f64, String)> {
        corners.iter().flat_map(|c| &c.lines).map(|l| (r6(l.from.x), r6(l.from.y), r6(l.to.x), r6(l.to.y), l.layer.clone())).collect()
    }

    #[test]
    fn a_corner_detail_is_placed_at_each_corner_it_resolves_to_after_the_run_lines() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let n = undo_len(&s)?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert_eq!((r["corners"].as_u64(), r["lines"].as_u64(), r["skipped"].clone()), (Some(4), Some(20), json!([])), "{r}");
        let corners = corner_assembly(s.doc()?, plan)?;
        assert_eq!(corners.len(), 4);
        assert!(corners.iter().all(|c| c.detail == Some(cd) && c.skipped.is_none() && c.lines.len() == 2), "{corners:?}");
        // Each corner's CRN-A line starts at its outer corner and runs 1000 along a box face.
        let outer = [(0.0, 0.0), (5000.0, 0.0), (5000.0, 4000.0), (0.0, 4000.0)];
        let mut seen = Vec::new();
        for l in corner_xy(&corners).iter().filter(|l| l.4 == "CRN-A") {
            assert!(outer.contains(&(l.0, l.1)), "{l:?}");
            assert_eq!((l.2 - l.0).hypot(l.3 - l.1), 1000.0, "{l:?}");
            assert!((l.0 == l.2 && (l.0 == 0.0 || l.0 == 5000.0)) || (l.1 == l.3 && (l.1 == 0.0 || l.1 == 4000.0)), "on a face: {l:?}");
            seen.push((l.0, l.1));
        }
        seen.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(seen, [(0.0, 0.0), (0.0, 4000.0), (5000.0, 0.0), (5000.0, 4000.0)]);
        // The bottom-left corner exactly: the reference runs down the left face to (0,0).
        let all = corner_xy(&corners);
        assert!(all.contains(&(0.0, 0.0, 1000.0, 0.0, "CRN-A".into())), "{all:?}");
        assert!(all.contains(&(200.0, 1000.0, 200.0, 0.0, "CRN-B".into())), "{all:?}");
        // Every corner reaches 900 from its node along each arm: the bands start there (T462).
        assert_trimmed(s.doc()?, plan)?;
        let runs = assembly_lines(s.doc()?, plan)?;
        let bottom: Vec<_> = runs.iter().flat_map(|r| &r.lines[..r.bands]).filter(|l| l.from.y == l.to.y && l.from.y < 300.0).collect();
        assert_eq!(bottom.len(), 3, "{bottom:?}");
        assert!(bottom.iter().all(|l| r6(l.from.x.min(l.to.x)) == 1000.0 && r6(l.from.x.max(l.to.x)) == 4000.0), "{bottom:?}");
        // The block: the 12 run lines, then the corner lines in junction order.
        let block = block_xy(&s, &assembly_block_name(plan))?;
        assert_eq!(block.len(), 20);
        assert!(block[..12].iter().all(|l| l.4 == "CLAD" || l.4 == "GYP"), "{block:?}");
        assert_eq!(block[12..], all[..]);

        // MOVE the wall's faces 20 left: the corners re-place in that undo step.
        let faces: Vec<String> = s
            .doc()?
            .block(&view_block_name(plan))
            .ok_or("no plan block")?
            .entities
            .iter()
            .filter(|e| e.common.layer == "WALL-EXT")
            .map(|e| e.handle.hex())
            .collect();
        assert_eq!(faces.len(), 2);
        let before = s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?.clone();
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": faces, "delta": [-20, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let block = block_xy(&s, &assembly_block_name(plan))?;
        assert!(block.contains(&(-20.0, 0.0, 980.0, 0.0, "CRN-A".into())), "{block:?}");
        assert!(block.iter().any(|l| l.4 == "CRN-A" && l.0 == 4980.0 && l.1 == 0.0), "{block:?}");
        assert_eq!(block.len(), 20);
        assert_trimmed(s.doc()?, plan)?;
        assert!(block_matches(
            s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?,
            &assembly_lines(s.doc()?, plan)?,
            &corner_assembly(s.doc()?, plan)?,
            &opening_assembly(s.doc()?, plan)?,
            &end_assembly(s.doc()?, plan)?
        ));
        s.undo()?;
        assert!(Arc::ptr_eq(&before, s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?), "undo restores the block");
        Ok(())
    }

    #[test]
    fn a_structural_centre_corner_detail_puts_its_farthest_band_on_the_exterior_faces() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        corner_detail(&mut s, plan, "structural_centre", false, (0.0, 0.0))?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert_eq!(corners.len(), 4);
        assert!(corners.iter().all(|c| c.skipped.is_none() && c.lines.len() == 2), "{corners:?}");
        let all = corner_xy(&corners);
        let on_face = |x: f64, y: f64| x == 0.0 || x == 5000.0 || y == 0.0 || y == 4000.0;
        for l in all.iter().filter(|l| l.4 == "CRN-B") {
            assert!(on_face(l.0, l.1) && on_face(l.2, l.3) && (l.0 == l.2 || l.1 == l.3), "on an exterior face line: {l:?}");
        }
        let mut starts: Vec<_> = all.iter().filter(|l| l.4 == "CRN-A").map(|l| (l.0, l.1)).collect();
        starts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(starts, [(200.0, 200.0), (200.0, 3800.0), (4800.0, 200.0), (4800.0, 3800.0)], "{all:?}");
        Ok(())
    }

    #[test]
    fn a_grid_corner_detail_is_placed_at_the_grid_lines_crossings() -> R {
        let (mut s, plan) = grid_room(&[20.0, 3980.0])?;
        corner_detail(&mut s, plan, "grid", false, (0.0, 0.0))?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert_eq!(corners.len(), 4);
        assert!(corners.iter().all(|c| c.skipped.as_deref() == Some("no grid line on the run")), "{corners:?}");
        s.execute("layer.current", &json!({ "name": "0" }))?;
        for x in [20.0, 4980.0] {
            let h = line(&mut s, [x, 0.0], [x, 4000.0])?;
            s.execute("setrole", &json!({ "handles": [h.hex()], "role": "datum" }))?;
        }
        let corners = corner_assembly(s.doc()?, plan)?;
        assert!(corners.iter().all(|c| c.skipped.is_none() && c.lines.len() == 2), "{corners:?}");
        let all = corner_xy(&corners);
        let mut starts: Vec<_> = all.iter().filter(|l| l.4 == "CRN-A").map(|l| (l.0, l.1)).collect();
        starts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(starts, [(20.0, 20.0), (20.0, 3980.0), (4980.0, 20.0), (4980.0, 3980.0)], "{all:?}");
        Ok(())
    }

    #[test]
    fn an_interior_face_corner_detail_is_placed_at_each_inner_corner() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        corner_detail(&mut s, plan, "interior_face", false, (0.0, 0.0))?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!((r["corners"].as_u64(), r["skipped"].clone()), (Some(4), json!([])), "{r}");
        let all = corner_xy(&corner_assembly(s.doc()?, plan)?);
        let mut inner: Vec<_> = all.iter().filter(|l| l.4 == "CRN-A").map(|l| (l.0, l.1)).collect();
        inner.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(inner, [(200.0, 200.0), (200.0, 3800.0), (4800.0, 200.0), (4800.0, 3800.0)], "{all:?}");
        // Bottom-left: the reference runs along the bottom inner face to (200,200), the wall side
        // toward the exterior.
        assert!(all.contains(&(200.0, 200.0, 200.0, -800.0, "CRN-A".into())), "{all:?}");
        assert!(all.contains(&(1200.0, 0.0, 200.0, 0.0, "CRN-B".into())), "{all:?}");
        assert_trimmed(s.doc()?, plan)?;
        Ok(())
    }

    #[test]
    fn a_t_corner_detail_sits_on_the_through_run_s_far_face_at_the_foot_of_the_branch() -> R {
        let (mut s, plan) = t_plan()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        let tees = tees(&graph);
        assert_eq!(tees.len(), 2);
        // An exterior-face T detail: the far face (x = 4800) is the room's interior face.
        let (mut s2, plan2) = t_plan()?;
        corner_detail(&mut s2, plan2, "exterior_face", false, (tees[0].0.x, tees[0].0.y))?;
        let at_tee = |c: &CornerAssembly| tees.iter().any(|t| graph.junctions[c.junction].point == t.0);
        let ext = corner_assembly(s2.doc()?, plan2)?;
        assert!(ext.iter().any(at_tee), "{ext:?}");
        assert!(
            ext.iter().filter(|c| at_tee(c)).all(|c| c.skipped.as_deref() == Some("the detail's reference face is on the branch side")),
            "{ext:?}"
        );

        corner_detail(&mut s, plan, "interior_face", false, (tees[0].0.x, tees[0].0.y))?;
        let n = undo_len(&s)?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let corners = corner_assembly(s.doc()?, plan)?;
        let placed: Vec<_> = corners.iter().filter(|c| at_tee(c)).collect();
        assert!(!placed.is_empty(), "{corners:?}");
        for c in &placed {
            assert!(c.skipped.is_none(), "{c:?}");
            let foot = (4800.0, r6(graph.junctions[c.junction].point.y));
            let crn_a = c.lines.iter().find(|l| l.layer == "CRN-A").ok_or("no CRN-A")?;
            assert_eq!((r6(crn_a.from.x), r6(crn_a.from.y)), foot, "{c:?}");
            assert_eq!(r6(crn_a.to.x), 4800.0 + 1000.0, "the wall side is toward the branch: {c:?}");
        }
        let skipped = r["skipped"].as_array().ok_or("no skipped")?;
        assert!(skipped.iter().all(|x| !placed.iter().any(|c| x["junction"].as_u64() == Some(c.junction as u64))), "{r}");
        assert_eq!(r["corners"].as_u64(), Some(corners.iter().filter(|c| c.skipped.is_none()).count() as u64), "{r}");
        // The branch and both through runs' bands start at the corner's reach.
        assert_trimmed(s.doc()?, plan)?;
        assert!(trims_something(s.doc()?, plan)?, "no band was clipped at a corner");
        s.undo()?;
        assert!(s.doc()?.block(&assembly_block_name(plan)).is_none(), "undo removes the block");
        Ok(())
    }

    /// Two rows of `cols` 5000 x 4000 rooms: a 200 mm outer wall and 200 mm interior walls
    /// crossing at (5000·i, 4000) — X junctions — with [`room`]'s edge detail tagged on the bottom.
    fn x_plan(cols: usize) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let w = 5000.0 * cols as f64;
        s.execute("pline", &json!({ "vertices": [[0.0, 0.0], [w, 0.0], [w, 8000.0], [0.0, 8000.0]], "closed": true }))?;
        for c in 0..cols {
            let (x0, x1) = (5000.0 * c as f64, 5000.0 * (c + 1) as f64);
            let (l, r) = (if c == 0 { x0 + 200.0 } else { x0 + 100.0 }, if c + 1 == cols { x1 - 200.0 } else { x1 - 100.0 });
            for (b, t) in [(200.0, 3900.0), (4100.0, 7800.0)] {
                s.execute("pline", &json!({ "vertices": [[l, b], [r, b], [r, t], [l, t]], "closed": true }))?;
            }
        }
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, plan))
    }

    #[test]
    fn a_corner_detail_tagged_at_an_x_junction_lays_in_the_tag_s_quadrant() -> R {
        // (tip, the reference's corner at each X) — the tag in the north-east quadrant, then south-west.
        for (tip, want) in [((5080.0, 4080.0), [(5100.0, 4100.0), (10100.0, 4100.0)]), ((4920.0, 3920.0), [(4900.0, 3900.0), (9900.0, 3900.0)])] {
            let (mut s, plan) = x_plan(3)?;
            let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
            let xs: Vec<usize> = (0..graph.junctions.len()).filter(|&i| graph.junctions[i].arms.len() == 4).collect();
            assert_eq!(
                xs.iter().map(|&i| (r6(graph.junctions[i].point.x), r6(graph.junctions[i].point.y))).collect::<Vec<_>>(),
                [(5000.0, 4000.0), (10000.0, 4000.0)]
            );
            let cd = corner_detail(&mut s, plan, "exterior_face", false, tip)?;
            let corners = corner_assembly(s.doc()?, plan)?;
            for (&i, c) in xs.iter().zip(want) {
                let a = corners.iter().find(|a| a.junction == i).ok_or(format!("X {i} not resolved: {corners:?}"))?;
                assert_eq!((a.detail, a.skipped.as_deref()), (Some(cd), None), "{a:?}");
                let crn_a = a.lines.iter().find(|l| l.layer == "CRN-A").ok_or("no CRN-A")?;
                assert_eq!((r6(crn_a.from.x), r6(crn_a.from.y)), c, "the reference ends on the quadrant's face corner: {a:?}");
            }
            let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
            assert!(
                r["skipped"].as_array().ok_or("no skipped")?.iter().all(|x| !xs.iter().any(|&i| x["junction"].as_u64() == Some(i as u64))),
                "{r}"
            );
        }
        // A tip on the node picks no quadrant.
        let (mut s, plan) = x_plan(2)?;
        corner_detail(&mut s, plan, "exterior_face", false, (5000.0, 4000.0))?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert!(corners.iter().any(|c| c.skipped.as_deref() == Some("pick the quadrant's corner, not the crossing")), "{corners:?}");
        Ok(())
    }

    #[test]
    fn a_section_places_a_corner_detail_at_its_tagged_junction() -> R {
        let (mut s, sec) = section_wall(300.0)?;
        corner_detail(&mut s, sec, "exterior_face", true, (0.0, 0.0))?;
        let corners = corner_assembly(s.doc()?, sec)?;
        assert!(!corners.is_empty(), "no corner resolved");
        let placed: Vec<_> = corners.iter().filter(|c| c.skipped.is_none()).collect();
        assert!(!placed.is_empty(), "{corners:?}");
        let all = corner_xy(&corners);
        assert!(all.iter().any(|l| l.4 == "CRN-A" && (l.0, l.1) == (0.0, 0.0)), "{all:?}");
        let runs: usize = assembly_lines(s.doc()?, sec)?.iter().map(|r| r.lines.len()).sum();
        let r = s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        assert_eq!(r["corners"].as_u64(), Some(placed.len() as u64), "{r}");
        assert_eq!(r["lines"].as_u64(), Some((runs + all.len()) as u64), "{r}");
        assert_trimmed(s.doc()?, sec)?;
        assert!(trims_something(s.doc()?, sec)?, "no section band was clipped at a corner");

        // MOVE the outer face: the trimmed block re-lays in that one undo step.
        crate::maintain::install(&mut s);
        let outer = s
            .doc()?
            .block(&view_block_name(sec))
            .ok_or("no section block")?
            .entities
            .iter()
            .find(|e| e.common.layer == "WALL-EXT" && to_polyline(e).is_ok_and(|c| c.polyline.start.x == 0.0 && c.polyline.start.y == 0.0))
            .ok_or("no outer face")?
            .handle;
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": [outer.hex()], "delta": [-20, 0] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let d = s.doc()?;
        assert!(block_matches(
            d.block(&assembly_block_name(sec)).ok_or("no block")?,
            &assembly_lines(d, sec)?,
            &corner_assembly(d, sec)?,
            &opening_assembly(d, sec)?,
            &end_assembly(d, sec)?
        ));
        assert_trimmed(d, sec)?;
        Ok(())
    }

    /// The along-arm distances of `l`'s ends from junction `j`'s node into arm `i`, or `None` for an
    /// arc arm.
    fn along(j: &lamb_core::derivation::wall_junctions::Junction, runs: &[WallRun], i: usize, l: &AssemblyLine) -> Option<[f64; 2]> {
        let u = arm_direction(j, runs, i)?;
        let a = |p: Point2| (p.x - j.point.x) * u.x + (p.y - j.point.y) * u.y;
        Some([a(l.from), a(l.to)])
    }

    /// Every placed corner of `view` with each arm's reach: no line end (band or repeat copy) of that
    /// arm's run lies inside the reach, and each run's `copies` sum to its repeat lines.
    fn assert_trimmed(d: &Drawing, view: Id) -> R {
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, view);
        let runs = assembly_lines(d, view)?;
        for r in &runs {
            assert_eq!(r.bands + r.copies.iter().sum::<usize>(), r.lines.len(), "run {}", r.run);
        }
        for c in corner_assembly(d, view)?.iter().filter(|c| c.skipped.is_none()) {
            let j = &graph.junctions[c.junction];
            for (i, reach) in corner_reach(j, &graph.runs, &c.lines).into_iter().enumerate() {
                for l in &runs[j.arms[i].run].lines {
                    let Some(a) = along(j, &graph.runs, i, l) else { continue };
                    assert!(a.iter().all(|a| *a >= reach - TOLERANCE.coincidence_mm), "junction {} arm {i} reach {reach}: {l:?}", c.junction);
                }
            }
        }
        Ok(())
    }

    /// A plan room of 200 mm walls whose right wall is a 60° arc about (1094.74, 1100) — outer face
    /// radius 2200 through (3000,0) and (3000,2200), inner 2000 — meeting the straight bottom and
    /// top walls at an angle, the bottom tagged with [`room`]'s exterior-face detail.
    pub(crate) fn angled_arc_room() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": format!("{:X}", r.0), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let cx = 3000.0 - (2200.0f64.powi(2) - 1100.0f64.powi(2)).sqrt();
        let half_in = (900.0f64 / 2000.0).asin();
        let xi = cx + 2000.0 * half_in.cos();
        let v = |x: f64, y: f64, bulge: f64| json!({ "p": [x, y], "bulge": bulge });
        let (bo, bi) = ((30.0f64.to_radians() / 2.0).tan(), (half_in / 2.0).tan());
        s.execute(
            "pline",
            &json!({ "vertices": [v(0.0, 0.0, 0.0), v(3000.0, 0.0, bo), v(3000.0, 2200.0, 0.0), v(0.0, 2200.0, 0.0)], "closed": true }),
        )?;
        s.execute(
            "pline",
            &json!({ "vertices": [v(200.0, 200.0, 0.0), v(xi, 200.0, bi), v(xi, 2000.0, 0.0), v(200.0, 2000.0, 0.0)], "closed": true }),
        )?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 1500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, plan))
    }

    /// [`angled_arc_room`] with an annex of 200 mm walls built outside its arc wall: horizontal
    /// bottom and top walls (outer faces y 600 and 1600, inner 800 and 1400) whose wall-side ends lie
    /// on the arc's outer face circle, and a far wall at x 4600..4800. The arc run splits into
    /// exterior / shared / exterior parts and both annex walls are T branches onto it. Returns
    /// (session, plan, centre).
    fn arc_t_plan() -> T<(Session, Id, Point2)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let c = Point2 { x: 3000.0 - (2200.0f64.powi(2) - 1100.0f64.powi(2)).sqrt(), y: 1100.0 };
        let ang = |y: f64| ((y - c.y) / 2200.0).asin();
        let on = |y: f64| [c.x + 2200.0 * ang(y).cos(), y];
        let bulge = |from: f64, to: f64| ((to - from) / 4.0).tan();
        let half_in = (900.0f64 / 2000.0).asin();
        let xi = c.x + 2000.0 * half_in.cos();
        let v = |p: [f64; 2], bulge: f64| json!({ "p": p, "bulge": bulge });
        let a30 = 30.0f64.to_radians();
        let outer = [
            v([0.0, 0.0], 0.0),
            v([3000.0, 0.0], bulge(-a30, ang(600.0))),
            v(on(600.0), 0.0),
            v([4800.0, 600.0], 0.0),
            v([4800.0, 1600.0], 0.0),
            v(on(1600.0), bulge(ang(1600.0), a30)),
            v([3000.0, 2200.0], 0.0),
            v([0.0, 2200.0], 0.0),
        ];
        s.execute("pline", &json!({ "vertices": outer, "closed": true }))?;
        let bi = (half_in / 2.0).tan();
        s.execute(
            "pline",
            &json!({ "vertices": [v([200.0, 200.0], 0.0), v([xi, 200.0], bi), v([xi, 2000.0], 0.0), v([200.0, 2000.0], 0.0)], "closed": true }),
        )?;
        let annex = [v(on(800.0), 0.0), v([4600.0, 800.0], 0.0), v([4600.0, 1400.0], 0.0), v(on(1400.0), bulge(ang(1400.0), ang(800.0)))];
        s.execute("pline", &json!({ "vertices": annex, "closed": true }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 1500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        Ok((s, plan, c))
    }

    #[test]
    fn a_t_corner_detail_on_an_arc_through_run_sits_on_its_far_face_circle() -> R {
        let (mut s, plan, centre) = arc_t_plan()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        let tees = tees(&graph);
        assert_eq!(tees.len(), 2, "{:?}", graph.junctions);
        let at_tee = |c: &CornerAssembly| tees.iter().any(|t| graph.junctions[c.junction].point == t.0);
        // An exterior-face T detail: the annex (the branch side) is outside the arc's outer face.
        let (mut s2, plan2, _) = arc_t_plan()?;
        corner_detail(&mut s2, plan2, "exterior_face", false, (tees[0].0.x, tees[0].0.y))?;
        let ext = corner_assembly(s2.doc()?, plan2)?;
        assert!(ext.iter().any(at_tee), "{ext:?}");
        assert!(
            ext.iter().filter(|c| at_tee(c)).all(|c| c.skipped.as_deref() == Some("the detail's reference face is on the branch side")),
            "{ext:?}"
        );

        // Both T's: the detail's tangent turns the same way about the centre at each, so it
        // reaches into the banded (exterior) through arc at one T and the unbanded one at the other.
        // A detail shorter than the through arcs (each ~500 mm), so their bands are clipped, not
        // dropped: reference (−300, 0)→(0, 0), CRN-A up 300, CRN-B 300 long 200 into the wall.
        let before = assembly_lines(s.doc()?, plan)?;
        let cd = Id(s.execute("newdetail", &json!({ "name": "CD" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        let pre = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[-300.0, 0.0], [0.0, 0.0], [0.0, 300.0]] }))?;
        let rl = all_handles(&s)?.into_iter().find(|h| !pre.contains(h)).ok_or("pline not drawn")?;
        s.execute("detailref", &json!({ "handle": rl.hex(), "kind": "interior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CRN-A", "current": true }))?;
        line(&mut s, [0.0, 0.0], [0.0, 300.0])?;
        s.execute("layer.new", &json!({ "name": "CRN-B", "current": true }))?;
        line(&mut s, [-300.0, 200.0], [0.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        for t in &tees {
            let (x, y) = (t.0.x, t.0.y);
            s.execute(
                "detailtag",
                &json!({ "detailViewId": cd.0, "corner": true, "tip": {"x": x, "y": y}, "bubble": {"x": x - 1000.0, "y": y + 1000.0} }),
            )?;
        }
        without_assembly(&mut s)?;
        let n = undo_len(&s)?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let corners = corner_assembly(s.doc()?, plan)?;
        let placed: Vec<_> = corners.iter().filter(|c| at_tee(c)).collect();
        assert_eq!(placed.len(), 2, "{corners:?}");
        let d = |p: Point2| (p.x - centre.x).hypot(p.y - centre.y);
        for c in &placed {
            assert!(c.skipped.is_none(), "{c:?}");
            let node = graph.junctions[c.junction].point;
            let u = Point2 { x: (node.x - centre.x) / d(node), y: (node.y - centre.y) / d(node) };
            let crn_a = c.lines.iter().find(|l| l.layer == "CRN-A").ok_or("no CRN-A")?;
            // From the inner face circle (radius 2000), radially from the node.
            assert!((d(crn_a.from) - 2000.0).abs() < 1e-6, "{c:?}");
            assert!(((crn_a.from.x - centre.x) * u.y - (crn_a.from.y - centre.y) * u.x).abs() < 1e-6, "{c:?}");
            // The wall side is toward the branch: radially outward 300.
            assert!((d(crn_a.to) - 2300.0).abs() < 1e-6, "{c:?}");
            // CRN-B runs along the tangent there, 200 into the wall.
            let crn_b = c.lines.iter().find(|l| l.layer == "CRN-B").ok_or("no CRN-B")?;
            let (bx, by) = (crn_b.to.x - crn_b.from.x, crn_b.to.y - crn_b.from.y);
            assert!((bx * u.x + by * u.y).abs() < 1e-6 && (bx.hypot(by) - 300.0).abs() < 1e-6, "{c:?}");
            assert!((crn_b.to.x - crn_a.from.x - 200.0 * u.x).abs() < 1e-6 && (crn_b.to.y - crn_a.from.y - 200.0 * u.y).abs() < 1e-6, "{c:?}");
        }
        let skipped = r["skipped"].as_array().ok_or("no skipped")?;
        assert!(skipped.iter().all(|x| !placed.iter().any(|c| x["junction"].as_u64() == Some(c.junction as u64))), "{r}");
        // The through arcs' bands end at the corner's angular reach.
        let runs = assembly_lines(s.doc()?, plan)?;
        let mut reached = 0;
        for c in &placed {
            let j = &graph.junctions[c.junction];
            for (i, reach) in corner_arc_reach(j, &graph.runs, &c.lines).into_iter().enumerate() {
                let Some((ctr, end, toward)) = arc_end(&graph.runs[j.arms[i].run], j.arms[i].end) else { continue };
                let a = &runs[j.arms[i].run];
                // The arc between the two T's divides two spaces and lays no bands.
                if reach <= 0.0 || a.skipped.is_some() {
                    continue;
                }
                assert_eq!(before[j.arms[i].run].bands, a.bands, "arm {i}'s bands are clipped, not dropped");
                reached += 1;
                for l in &a.lines[..a.bands] {
                    for q in [l.from, l.to] {
                        assert!(arc_delta(ctr, end, toward, q) >= reach - TOLERANCE.angle_deg.to_radians(), "arm {i} reach {reach}: {l:?}");
                    }
                }
                assert!(
                    a.lines[..a.bands].iter().any(|l| [l.from, l.to].iter().any(|q| (arc_delta(ctr, end, toward, *q) - reach).abs() < 1e-9)),
                    "no band of arm {i} ends at the reach"
                );
            }
        }
        assert_eq!(reached, 1, "one T's exterior through arc is trimmed");
        s.undo()?;
        assert!(s.doc()?.block(&assembly_block_name(plan)).is_none(), "undo removes the block");
        Ok(())
    }

    #[test]
    fn mitre_butts_a_t_branch_s_bands_onto_an_arc_through_run_s_face_circle() -> R {
        let (mut s, plan, c) = arc_t_plan()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        let tees = tees(&graph);
        assert_eq!(tees.len(), 2, "{:?}", graph.junctions);
        let off = assembly_lines(s.doc()?, plan)?;
        for &(_, run, _) in &tees {
            assert!(off[run].skipped.is_none() && off[run].bands == 3, "{:?}", off[run]);
        }
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        let d = s.doc()?;
        let on = assembly_lines(d, plan)?;
        for (j, &(node, run, end)) in graph.junctions.iter().filter(|j| tee_butt(j, &graph.runs).is_some()).zip(&tees) {
            let (_, point, dir) = tee_butt(j, &graph.runs).ok_or("no butt")?;
            let (centre, radius) = tee_face_circle(j, &graph.runs).ok_or("not an arc T")?;
            assert!((centre.x - c.x).abs() < 1.0 && (centre.y - c.y).abs() < 1.0 && (radius - 2200.0).abs() < 1e-6, "{centre:?} {radius}");
            let a = &on[run];
            let ends: Vec<Point2> = a.lines[..a.bands].iter().map(|l| if end == RunEnd::Start { l.from } else { l.to }).collect();
            for (k, q) in ends.iter().enumerate() {
                let r = (q.x - centre.x).hypot(q.y - centre.y);
                assert!((r - radius).abs() < 1e-6, "T at {node:?}, band {k}: {q:?} at {r}");
                let off_tangent = ((q.x - point.x) * dir.y - (q.y - point.y) * dir.x).abs();
                if k != 1 {
                    assert!(off_tangent > 0.1, "T at {node:?}, band {k} on the tangent: {off_tangent}");
                }
            }
            assert_ne!(on[run].lines, off[run].lines);
        }
        let corners: Vec<Issue> = wall_issues(d)?.into_iter().filter(|c| c.kind == IssueKind::UndetailedCorner).collect();
        for t in &tees {
            let c = corners.iter().find(|c| c.location == t.0).ok_or("no T issue")?;
            assert!(c.note.ends_with("(mitred)"), "{}", c.note);
        }
        Ok(())
    }

    /// [`angled_arc_room`] with a 20° gap in the middle of its arc wall (±10° about the circle's
    /// centre height), a straight `WINDOW` chord across it on the centreline circle and the jamb
    /// detail `JD` of [`window_room`] tagged on it. Returns (session, plan, centre).
    fn arc_window_room() -> T<(Session, Id, Point2)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        let jd = Id(s.execute("newdetail", &json!({ "name": "JD" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": jd.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        jamb_ref(&mut s, "exterior_face")?;
        s.execute("layer.new", &json!({ "name": "JAMB", "current": true }))?;
        line(&mut s, [-50.0, 0.0], [-50.0, 200.0])?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [-50.0, 200.0], [0.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let c = Point2 { x: 3000.0 - (2200.0f64.powi(2) - 1100.0f64.powi(2)).sqrt(), y: 1100.0 };
        let at = |r: f64, a: f64| [c.x + r * a.cos(), c.y + r * a.sin()];
        let g = 10.0f64.to_radians();
        let half_in = (900.0f64 / 2000.0).asin();
        let v = |p: [f64; 2], bulge: f64| json!({ "p": p, "bulge": bulge });
        for (r, half, corner) in [(2200.0, 30.0f64.to_radians(), 0.0), (2000.0, half_in, 200.0)] {
            let b = ((half - g) / 4.0).tan();
            let (top, bot) = (at(r, half), at(r, -half));
            s.execute(
                "pline",
                &json!({ "vertices": [v(at(r, g), b), v(top, 0.0), v([corner, 2200.0 - corner], 0.0), v([corner, corner], 0.0), v(bot, b), v(at(r, -g), 0.0)] }),
            )?;
        }
        s.execute("layer.new", &json!({ "name": "WINDOW", "current": true }))?;
        line(&mut s, at(2100.0, -g), at(2100.0, g))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 1500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        let tip = at(2100.0 * g.cos(), 0.0);
        s.execute(
            "detailtag",
            &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": tip[0], "y": tip[1]}, "bubble": {"x": tip[0] + 500.0, "y": tip[1] - 500.0} }),
        )?;
        Ok((s, plan, c))
    }

    #[test]
    fn an_opening_detail_across_a_gap_in_an_arc_wall_is_placed_at_both_arc_jambs_and_trims_the_arc_bands() -> R {
        let (mut s, plan, center) = arc_window_room()?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!((r["openings"].as_u64(), r["skipped"].clone()), (Some(1), json!([])), "{r}");
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        let openings = opening_assembly(d, plan)?;
        let [o] = openings.as_slice() else { return Err(format!("{openings:?}").into()) };
        assert!(o.skipped.is_none() && o.end.is_none() && o.lines.len() == 4, "{o:?}");
        let b = &graph.bridges[o.bridge];
        // Each JAMB line runs radially 200 into the wall from the outer face, 50 back from its jamb.
        let ang = |p: Point2| (p.y - center.y).atan2(p.x - center.x);
        let rad = |p: Point2| (p.x - center.x).hypot(p.y - center.y);
        let g = 10.0f64.to_radians();
        let mut signs = Vec::new();
        for l in o.lines.iter().filter(|l| l.layer == "JAMB") {
            assert!((rad(l.from) - 2200.0f64.hypot(50.0)).abs() < 1e-6 && (rad(l.to) - 2000.0f64.hypot(50.0)).abs() < 1e-6, "{l:?}");
            assert!((ang(l.from).abs() - (g + (50.0f64 / 2200.0).atan())).abs() < 1e-9, "{l:?}");
            signs.push(ang(l.from).signum());
        }
        signs.sort_by(f64::total_cmp);
        assert_eq!(signs, [-1.0, 1.0], "{o:?}");
        // Both arc pieces' bands stop at the jamb detail's reach.
        let runs = assembly_lines(d, plan)?;
        let half = o.lines.len() / 2;
        for ((i, end), lines) in [(b.a, &o.lines[..half]), (b.b, &o.lines[half..])] {
            let reach = jamb_arc_reach(&graph.runs[i], end, lines);
            assert!((reach - (50.0f64 / 2000.0).atan()).abs() < 1e-9, "run {i}: {reach}");
            let (c, a, toward) = arc_end(&graph.runs[i], end).ok_or("not an arc run")?;
            let ra = &runs[i];
            assert!(ra.skipped.is_none() && ra.bands == 3, "{ra:?}");
            for l in &ra.lines[..ra.bands] {
                assert!(l.arc.is_some());
                let near = arc_delta(c, a, toward, l.from).min(arc_delta(c, a, toward, l.to));
                assert!((near - reach).abs() < 1e-9, "run {i} reach {reach}: {l:?} at {near}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_corner_detail_at_an_angled_arc_junction_is_placed_and_the_arc_bands_stop_at_its_reach() -> R {
        let (mut s, plan) = angled_arc_room()?;
        corner_detail(&mut s, plan, "exterior_face", false, (3000.0, 0.0))?;
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        let arc = graph.runs.iter().position(|r| matches!(r.centreline, RunCurve::Arc { .. })).ok_or("no arc run")?;
        let corners = corner_assembly(d, plan)?;
        let at_arc: Vec<_> = corners.iter().filter(|c| graph.junctions[c.junction].arms.iter().any(|a| a.run == arc)).collect();
        assert!(!at_arc.is_empty(), "{corners:?}");
        assert!(at_arc.iter().all(|c| c.skipped.is_none() && c.lines.len() == 2), "{at_arc:?}");
        // The bottom-right corner sits at the faces' crossing, the outer vertex (3000,0).
        let all = corner_xy(&corners);
        assert!(all.iter().any(|l| l.4 == "CRN-A" && l.0 == 3000.0 && l.1 == 0.0), "{all:?}");
        let runs = assembly_lines(d, plan)?;
        let ra = &runs[arc];
        assert_eq!((ra.skipped.clone(), ra.bands), (None, 3), "{ra:?}");
        for c in &at_arc {
            let j = &graph.junctions[c.junction];
            let i = j.arms.iter().position(|a| a.run == arc).ok_or("no arm")?;
            let reach = corner_arc_reach(j, &graph.runs, &c.lines)[i];
            assert!(reach > 0.0, "junction {}", c.junction);
            let (center, end, toward) = arc_end(&graph.runs[arc], j.arms[i].end).ok_or("not an arc")?;
            for l in &ra.lines[..ra.bands] {
                assert!(l.arc.is_some());
                let near = arc_delta(center, end, toward, l.from).min(arc_delta(center, end, toward, l.to));
                assert!((near - reach).abs() < 1e-9, "junction {} reach {reach}: {l:?} at {near}", c.junction);
            }
        }
        Ok(())
    }

    /// [`angled_arc_room`] with a 200 mm grid-reference detail `GD` (reference y 0, `CLAD` −20, `GYP`
    /// 50 and 180) tagged on its arc wall, and a `datum` arc for each `(centre offset in x, radius)`
    /// in `datums`, spanning the arc wall's ±30°. Returns (session, plan, the arc's centre).
    fn arc_grid_room(datums: &[(f64, f64)]) -> T<(Session, Id, Point2)> {
        let (mut s, plan) = angled_arc_room()?;
        let gd = Id(s.execute("newdetail", &json!({ "name": "GD" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": gd.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "grid" }))?;
        s.execute("layer.current", &json!({ "name": "CLAD" }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 180.0], [1000.0, 180.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        let c = Point2 { x: 3000.0 - (2200.0f64.powi(2) - 1100.0f64.powi(2)).sqrt(), y: 1100.0 };
        let tip = [c.x + 2200.0, c.y];
        s.execute("detailtag", &json!({ "detailViewId": gd.0, "tip": {"x": tip[0], "y": tip[1]}, "bubble": {"x": tip[0] + 1000.0, "y": tip[1]} }))?;
        let a = 30.0f64.to_radians();
        let b = (a / 2.0).tan();
        for &(dx, rd) in datums {
            let at = |t: f64| [c.x + dx + rd * t.cos(), c.y + rd * t.sin()];
            let before = all_handles(&s)?;
            s.execute("pline", &json!({ "vertices": [{ "p": at(-a), "bulge": b }, { "p": at(a), "bulge": 0.0 }] }))?;
            let h = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no datum arc")?;
            s.execute("setrole", &json!({ "handles": [h.hex()], "role": "datum" }))?;
        }
        Ok((s, plan, c))
    }

    /// The arc run's assembly in `plan`.
    fn arc_run(s: &Session, plan: Id) -> T<RunAssembly> {
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        let arc = graph.runs.iter().position(|r| matches!(r.centreline, RunCurve::Arc { .. })).ok_or("no arc run")?;
        Ok(assembly_lines(d, plan)?.swap_remove(arc))
    }

    #[test]
    fn a_grid_detail_on_an_arc_run_lays_its_reference_on_the_concentric_datum_arc() -> R {
        // Centreline radius 2100; the datum arc 50 toward the outside: h = 50, s = 100 − 50 = 50.
        let (s, plan, c) = arc_grid_room(&[(0.0, 2150.0)])?;
        let ra = arc_run(&s, plan)?;
        assert_eq!((ra.skipped.clone(), ra.bands), (None, 3), "{ra:?}");
        let mut radii: Vec<(f64, String)> = Vec::new();
        for l in &ra.lines[..ra.bands] {
            let span = l.arc.ok_or("not an arc band")?;
            assert!((span.center.x - c.x).abs() < 1e-6 && (span.center.y - c.y).abs() < 1e-6, "{l:?}");
            let rad = |p: Point2| (p.x - c.x).hypot(p.y - c.y);
            assert!((rad(l.from) - span.radius).abs() < 1e-6 && (rad(l.to) - span.radius).abs() < 1e-6, "{l:?}");
            radii.push(((span.radius * 1e6).round() / 1e6, l.layer.clone()));
        }
        radii.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Each band 50 further in than an exterior-face lay: CLAD 2200 − (−20 + 50), GYP 2200 − 100, 2200 − 230.
        assert_eq!(radii, [(2170.0, "CLAD".to_string()), (2100.0, "GYP".to_string()), (1970.0, "GYP".to_string())]);
        Ok(())
    }

    #[test]
    fn a_grid_detail_on_an_arc_run_without_one_concentric_datum_arc_in_reach_is_skipped() -> R {
        let skip = |datums: &[(f64, f64)]| -> T<Option<String>> {
            let (s, plan, _) = arc_grid_room(datums)?;
            let ra = arc_run(&s, plan)?;
            assert!(ra.lines.is_empty(), "{ra:?}");
            Ok(ra.skipped)
        };
        assert_eq!(skip(&[(200.0, 2150.0)])?.as_deref(), Some("no grid line on the run"), "another centre");
        assert_eq!(skip(&[(0.0, 2300.0)])?.as_deref(), Some("no grid line on the run"), "beyond reach");
        assert_eq!(skip(&[(0.0, 2050.0), (0.0, 2150.0)])?.as_deref(), Some("ambiguous grid line"));
        Ok(())
    }

    #[test]
    fn a_grid_corner_detail_at_an_arc_junction_takes_the_arc_arms_inset_from_its_datum_arc() -> R {
        let (mut s, plan, c) = arc_grid_room(&[(0.0, 2150.0)])?;
        // The bottom wall (faces y 0 and 200) gets its grid line at y 50.
        let h = line(&mut s, [-500.0, 50.0], [3500.0, 50.0])?;
        s.execute("setrole", &json!({ "handles": [h.hex()], "role": "datum" }))?;
        corner_detail(&mut s, plan, "grid", false, (3000.0, 0.0))?;
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        let corners = corner_assembly(d, plan)?;
        let c0 = corners
            .iter()
            .find(|k| {
                let p = graph.junctions[k.junction].point;
                (p.x - 3000.0).abs() < 200.0 && p.y < 200.0
            })
            .ok_or("no bottom-right corner")?;
        assert!(c0.skipped.is_none() && c0.lines.len() == 2, "{c0:?}");
        // The reference tip lands where the two grid lines cross: y 50 on the radius-2150 circle.
        let tip = Point2 { x: c.x + (2150.0f64.powi(2) - 1050.0f64.powi(2)).sqrt(), y: 50.0 };
        let a = c0.lines.iter().find(|l| l.layer == "CRN-A").ok_or("no CRN-A")?;
        let near = |p: Point2| (p.x - tip.x).hypot(p.y - tip.y) < 1e-6;
        assert!(near(a.from) || near(a.to), "{tip:?}: {a:?}");
        Ok(())
    }

    /// Whether some band end of `view` sits exactly at a placed corner's reach — the trim clipped it.
    fn trims_something(d: &Drawing, view: Id) -> T<bool> {
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, view);
        let runs = assembly_lines(d, view)?;
        for c in corner_assembly(d, view)?.iter().filter(|c| c.skipped.is_none()) {
            let j = &graph.junctions[c.junction];
            for (i, reach) in corner_reach(j, &graph.runs, &c.lines).into_iter().enumerate() {
                let r = &runs[j.arms[i].run];
                let at_reach = |l: &AssemblyLine| along(j, &graph.runs, i, l).is_some_and(|a| a.iter().any(|a| (a - reach).abs() < 1e-6));
                if reach > 0.0 && r.lines[..r.bands].iter().any(at_reach) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// `room` with a 38-wide closed stud repeated at `pitch` in its detail (T458's stud room).
    fn stud_room(pitch: f64) -> T<(Session, Id)> {
        let (mut s, plan) = room("exterior_face", true)?;
        let detail = read_document(s.doc()?)?.views.iter().find(|v| matches!(v, AnyView::Detail(_))).ok_or("no detail")?.id();
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let before = all_handles(&s)?;
        s.execute("pline", &json!({ "vertices": [[100, 50], [138, 50], [138, 200], [100, 200]], "closed": true }))?;
        let stud = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [100.0 + pitch, 0], "at": [300, -300] }))?;
        let dim = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": dim.hex(), "handles": [stud.hex()] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    /// Each run's repeat copies as rounded line tuples, per copy.
    fn copies_of(runs: &[RunAssembly]) -> Vec<Vec<Vec<(f64, f64, f64, f64)>>> {
        runs.iter()
            .map(|r| {
                let mut at = r.bands;
                r.copies
                    .iter()
                    .map(|n| {
                        let c = r.lines[at..at + n].iter().map(|l| (r6(l.from.x), r6(l.from.y), r6(l.to.x), r6(l.to.y))).collect();
                        at += n;
                        c
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_placed_corner_drops_the_stud_copies_inside_its_reach_and_keeps_the_rest() -> R {
        let (mut s, plan) = stud_room(406.4)?;
        let plain = assembly_lines(s.doc()?, plan)?;
        assert!(plain.iter().all(|r| r.skipped.is_none() && !r.copies.is_empty() && r.copies.iter().all(|n| *n == 4)), "{plain:?}");
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let d = s.doc()?;
        assert_trimmed(d, plan)?;
        // Every corner reaches 900 from its node (100 in from each outer face) along both arms, so a
        // copy is kept exactly when each of its points has x in 1000..4000 (bottom and top runs) or
        // y in 1000..3000 (side runs); kept copies are unchanged.
        let ok = |x: f64, y: f64| (1000.0 - 1e-6..=4000.0 + 1e-6).contains(&x) || (1000.0 - 1e-6..=3000.0 + 1e-6).contains(&y);
        let want: Vec<Vec<_>> =
            copies_of(&plain).into_iter().map(|run| run.into_iter().filter(|c| c.iter().all(|v| ok(v.0, v.1) && ok(v.2, v.3))).collect()).collect();
        let got = copies_of(&assembly_lines(d, plan)?);
        assert_eq!(got, want);
        assert!(got.iter().zip(copies_of(&plain)).all(|(g, p)| !g.is_empty() && g.len() < p.len()), "every run lost copies at its corners");
        Ok(())
    }

    /// A plan whose 200 mm `WALL-EXT` room (outer face 0..5000 × 0..4000) has a 1000 mm gap in the
    /// bottom wall (x 2000..3000) spanned by a `WINDOW` line at y 100, [`room`]'s detail `D1`
    /// edge-tagged on the bottom wall, and a jamb detail `JD` — an exterior-face reference
    /// (−1000,0)–(0,0), one `JAMB` line (−50,0)–(−50,200) across the wall 50 back from its `to` end,
    /// and a `GYP` band (−50,200)–(0,200) giving it a wall side — corner-tagged at the window when `opening_tag`. With `extra`, the left wall has a window
    /// gap too (y 1500..2500, same class) and the top wall is 300 thick with its own window gap (x
    /// 2000..3000) and its own `D1` edge tag. Returns (session, plan).
    pub(crate) fn window_room(extra: bool, opening_tag: bool) -> T<(Session, Id)> {
        window_room_with(extra, opening_tag, "exterior_face")
    }

    /// [`window_room`] with the jamb detail `JD`'s reference of `jamb_kind`.
    fn window_room_with(extra: bool, opening_tag: bool, jamb_kind: &str) -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": "exterior_face" }))?;
        s.execute("layer.new", &json!({ "name": "CLAD", "current": true }))?;
        line(&mut s, [0.0, -20.0], [1000.0, -20.0])?;
        s.execute("layer.new", &json!({ "name": "GYP", "current": true }))?;
        line(&mut s, [0.0, 50.0], [1000.0, 50.0])?;
        line(&mut s, [0.0, 200.0], [1000.0, 200.0])?;
        let jd = Id(s.execute("newdetail", &json!({ "name": "JD" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": jd.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        jamb_ref(&mut s, jamb_kind)?;
        s.execute("layer.new", &json!({ "name": "JAMB", "current": true }))?;
        line(&mut s, [-50.0, 0.0], [-50.0, 200.0])?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [-50.0, 200.0], [0.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        let plines: Vec<Value> = if extra {
            vec![
                json!([[2000, 0], [0, 0], [0, 1500]]),
                json!([[0, 2500], [0, 4000], [2000, 4000]]),
                json!([[3000, 4000], [5000, 4000], [5000, 0], [3000, 0]]),
                json!([[2000, 200], [200, 200], [200, 1500]]),
                json!([[200, 2500], [200, 3700], [2000, 3700]]),
                json!([[3000, 3700], [4800, 3700], [4800, 200], [3000, 200]]),
            ]
        } else {
            vec![
                json!([[2000, 0], [0, 0], [0, 4000], [5000, 4000], [5000, 0], [3000, 0]]),
                json!([[2000, 200], [200, 200], [200, 3800], [4800, 3800], [4800, 200], [3000, 200]]),
            ]
        };
        for v in plines {
            s.execute("pline", &json!({ "vertices": v }))?;
        }
        s.execute("layer.new", &json!({ "name": "WINDOW", "current": true }))?;
        line(&mut s, [2000.0, 100.0], [3000.0, 100.0])?;
        if extra {
            line(&mut s, [100.0, 1500.0], [100.0, 2500.0])?;
            line(&mut s, [2000.0, 3850.0], [3000.0, 3850.0])?;
        }
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        let tag = |s: &mut Session, id: Id, corner: bool, tip: (f64, f64)| {
            s.execute(
                "detailtag",
                &json!({ "detailViewId": id.0, "corner": corner, "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": tip.0 - 500.0, "y": tip.1 - 500.0} }),
            )
        };
        tag(&mut s, detail, false, (1000.0, 0.0))?;
        if extra {
            tag(&mut s, detail, false, (1000.0, 4000.0))?;
        }
        if opening_tag {
            tag(&mut s, jd, true, (2500.0, 100.0))?;
        }
        Ok((s, plan))
    }

    /// The x extent of each run's band lines lying along the bottom wall (|y| < 300).
    fn bottom_band_extents(runs: &[RunAssembly]) -> Vec<(f64, f64)> {
        runs.iter()
            .filter_map(|r| {
                let ls: Vec<_> = r.lines[..r.bands].iter().filter(|l| l.from.y == l.to.y && l.from.y.abs() < 300.0).collect();
                let xs = ls.iter().flat_map(|l| [l.from.x, l.to.x]);
                (!ls.is_empty()).then(|| (r6(xs.clone().fold(f64::INFINITY, f64::min)), r6(xs.fold(f64::NEG_INFINITY, f64::max))))
            })
            .collect()
    }

    #[test]
    fn an_opening_detail_is_laid_at_both_jambs_and_trims_the_runs_bands() -> R {
        let (mut s, plan) = window_room(false, true)?;
        crate::maintain::install(&mut s);
        let tags = view_detail_tags(s.doc()?, plan)?;
        assert_eq!((tags.openings.len(), tags.corners.len(), tags.unattached.len()), (1, 0, 0), "{tags:?}");
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!((r["openings"].as_u64(), r["skipped"].clone()), (Some(1), json!([])), "{r}");
        let block = block_xy(&s, &assembly_block_name(plan))?;
        let jambs: Vec<_> = block.iter().filter(|l| l.4 == "JAMB").cloned().collect();
        assert_eq!(jambs, [(1950.0, 0.0, 1950.0, 200.0, "JAMB".into()), (3050.0, 0.0, 3050.0, 200.0, "JAMB".into())], "{block:?}");
        assert_eq!(
            block[block.len() - 4..].iter().map(|l| l.4.as_str()).collect::<Vec<_>>(),
            ["JAMB", "GYP", "JAMB", "GYP"],
            "openings written last"
        );
        let mut ext = bottom_band_extents(&assembly_lines(s.doc()?, plan)?);
        ext.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!((ext.len(), ext[0].1, ext[1].0), (2, 1950.0, 3050.0), "each run's bands end 50 short of its jamb: {ext:?}");

        // MOVE the wall's faces 20 down: the jamb details re-place in that undo step.
        let faces: Vec<String> = s
            .doc()?
            .block(&view_block_name(plan))
            .ok_or("no plan block")?
            .entities
            .iter()
            .filter(|e| e.common.layer == "WALL-EXT")
            .map(|e| e.handle.hex())
            .collect();
        let before = s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?.clone();
        let n = undo_len(&s)?;
        s.execute("move", &json!({ "handles": faces, "delta": [0, -20] }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let block = block_xy(&s, &assembly_block_name(plan))?;
        let jambs: Vec<_> = block.iter().filter(|l| l.4 == "JAMB").cloned().collect();
        assert_eq!(jambs, [(1950.0, -20.0, 1950.0, 180.0, "JAMB".into()), (3050.0, -20.0, 3050.0, 180.0, "JAMB".into())], "{block:?}");
        let d = s.doc()?;
        let b = d.block(&assembly_block_name(plan)).ok_or("no block")?;
        assert!(block_matches(b, &assembly_lines(d, plan)?, &corner_assembly(d, plan)?, &opening_assembly(d, plan)?, &end_assembly(d, plan)?));
        s.undo()?;
        assert!(Arc::ptr_eq(&before, s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?), "undo restores the block");
        Ok(())
    }

    #[test]
    fn a_structural_centre_jamb_detail_puts_its_farthest_band_on_the_exterior_face_at_both_jambs() -> R {
        let (mut s, plan) = window_room_with(false, true, "structural_centre")?;
        let r = s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!((r["openings"].as_u64(), r["skipped"].clone()), (Some(1), json!([])), "{r}");
        let all: Vec<_> = opening_assembly(s.doc()?, plan)?
            .iter()
            .flat_map(|o| o.lines.clone())
            .map(|l| (r6(l.from.x), r6(l.from.y), r6(l.to.x), r6(l.to.y), l.layer))
            .collect();
        // The reference sits on the interior face (200 in), the GYP band turned out onto y = 0.
        assert_eq!(
            all,
            [
                (1950.0, 200.0, 1950.0, 0.0, "JAMB".into()),
                (1950.0, 0.0, 2000.0, 0.0, "GYP".into()),
                (3050.0, 200.0, 3050.0, 0.0, "JAMB".into()),
                (3050.0, 0.0, 3000.0, 0.0, "GYP".into()),
            ]
        );
        let mut ext = bottom_band_extents(&assembly_lines(s.doc()?, plan)?);
        ext.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!((ext.len(), ext[0].1, ext[1].0), (2, 1950.0, 3050.0), "bands trimmed to the jambs: {ext:?}");
        Ok(())
    }

    #[test]
    fn an_opening_detail_spreads_to_a_same_class_wall_s_window_only() -> R {
        let (s, plan) = window_room(true, true)?;
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        assert_eq!(graph.bridges.len(), 3);
        let resolved = resolve_view_openings(d, plan)?;
        let at = |y: f64| graph.bridges.iter().position(|b| (b.from.y + b.to.y) / 2.0 == y).ok_or("no bridge");
        let (bottom, top) = (at(100.0)?, at(3850.0)?);
        let left = (0..3).find(|i| *i != bottom && *i != top).ok_or("no left bridge")?;
        assert!(matches!(resolved[bottom], RunDetail::Tagged(_)), "{resolved:?}");
        assert!(matches!(resolved[left], RunDetail::Spread(_)), "{resolved:?}");
        assert_eq!(resolved[top], RunDetail::Untyped, "a 300 wall's window is another class");
        let placed: Vec<_> = opening_assembly(d, plan)?.iter().map(|o| (o.bridge, o.lines.len(), o.skipped.is_none())).collect();
        let mut want = vec![(bottom, 4, true), (left, 4, true)];
        want.sort();
        assert_eq!(placed, want);
        Ok(())
    }

    #[test]
    fn resolve_lists_an_untyped_opening_only_in_a_view_with_an_opening_tag() -> R {
        let (mut s, plan) = window_room(true, true)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let list = wall_issues(s.doc()?)?;
        let opens: Vec<_> = list.iter().filter(|i| i.kind == IssueKind::UndetailedOpening).collect();
        assert_eq!(opens.len(), 1, "{list:?}");
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        let top = graph.bridges.iter().position(|b| (b.from.y + b.to.y) / 2.0 == 3850.0).ok_or("no top bridge")?;
        let o = opens[0];
        assert_eq!(o.id, format!("undetailed_opening:{plan}:{top}"));
        assert_eq!((o.priority, o.location), (6, Point2 { x: 2500.0, y: 3850.0 }));
        assert_eq!(o.note, "Opening at (2500, 3850) has no opening detail");
        assert_eq!(o.entity_ids, graph.bridges[top].opening_entity_ids);
        assert_eq!(serde_json::to_value(o)?["kind"], "undetailed_opening");
        let pos = list.iter().position(|i| i.kind == IssueKind::UndetailedOpening).ok_or("missing")?;
        assert!(list[..pos].iter().all(|i| i.kind != IssueKind::UndetailedRun), "{list:?}");
        assert!(list[pos..].iter().all(|i| i.kind != IssueKind::UndetailedCorner), "{list:?}");

        let (mut s, plan) = window_room(true, false)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert!(wall_issues(s.doc()?)?.iter().all(|i| i.kind != IssueKind::UndetailedOpening), "no opening tag, no opening issues");
        Ok(())
    }

    /// A section through a window (LAMB T505): a 300 mm `WALL-EXT` wall cut below the sill (z
    /// 0..900) and above the head (z 2100..3000), u 0 the exterior face (an outside point beside each run), a `WINDOW` line across the
    /// gap, `SD` edge-tagged on the lower run, and two vertical opening details drawn like `JD` —
    /// `H` on layer `HEAD`, `S` on layer `SILL` — corner-tagged near the head and near the sill (S
    /// only when `sill`). Returns (session, section, S's tag handle).
    pub(crate) fn window_section(sill: bool) -> T<(Session, Id, Option<String>)> {
        let (mut s, sec) = section_fixture(150.0, Some((-1000.0, 450.0)), |s| {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
            for (u, z0, z1) in [(0, 0, 900), (300, 0, 900), (0, 2100, 3000), (300, 2100, 3000)] {
                s.execute("pline", &json!({ "vertices": [[u, z0], [u, z1]] }))?;
            }
            s.execute("layer.new", &json!({ "name": "WINDOW", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[150, 900], [150, 2100]] }))?;
            Ok(())
        })?;
        let detail = |s: &mut Session, name: &str, layer: &str| -> T<Id> {
            let id = Id(s.execute("newdetail", &json!({ "name": name, "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?);
            s.execute("editview", &json!({ "viewId": id.0 }))?;
            s.execute("layer.current", &json!({ "name": "0" }))?;
            jamb_ref(s, "exterior_face")?;
            s.execute("layer.new", &json!({ "name": layer, "current": true }))?;
            line(s, [-50.0, 0.0], [-50.0, 200.0])?;
            s.execute("layer.current", &json!({ "name": "GYP" }))?;
            line(s, [-50.0, 200.0], [0.0, 200.0])?;
            Ok(id)
        };
        s.execute("outsidepoint", &json!({ "point": {"x": -1000, "y": 2550} }))?;
        let h = detail(&mut s, "H", "HEAD")?;
        let sd = detail(&mut s, "S", "SILL")?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        let tag = |s: &mut Session, id: Id, z: f64| -> T<String> {
            let r =
                s.execute("detailtag", &json!({ "detailViewId": id.0, "corner": true, "tip": {"x": 150, "y": z}, "bubble": {"x": 1500, "y": z} }))?;
            Ok(r["handle"].as_str().ok_or("no handle")?.to_owned())
        };
        tag(&mut s, h, 2050.0)?;
        let st = if sill { Some(tag(&mut s, sd, 950.0)?) } else { None };
        Ok((s, sec, st))
    }

    #[test]
    fn a_section_s_head_and_sill_take_their_own_details() -> R {
        let (mut s, sec, _) = window_section(true)?;
        let tags = view_detail_tags(s.doc()?, sec)?;
        assert_eq!((tags.openings.len(), tags.opening_ends.len(), tags.unattached.len()), (0, 2, 0), "{tags:?}");
        let r = s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        assert_eq!(r["skipped"], json!([]), "{r}");
        let block = block_xy(&s, &assembly_block_name(sec))?;
        let of = |layer: &str| block.iter().filter(|l| l.4 == layer).map(|l| (l.0, l.1, l.2, l.3)).collect::<Vec<_>>();
        assert_eq!(of("HEAD"), [(0.0, 2150.0, 200.0, 2150.0)], "H at the head only: {block:?}");
        assert_eq!(of("SILL"), [(0.0, 850.0, 200.0, 850.0)], "S at the sill only: {block:?}");
        assert!(resolve_view_openings(s.doc()?, sec)?.iter().all(|o| *o == RunDetail::Untyped), "nothing lays twice");

        // Each run's bands stop 50 short of its end of the opening.
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, sec);
        let runs = assembly_lines(d, sec)?;
        let z_span = |r: &RunAssembly| {
            let zs = r.lines[..r.bands].iter().flat_map(|l| [l.from.y, l.to.y]);
            (r6(zs.clone().fold(f64::INFINITY, f64::min)), r6(zs.fold(f64::NEG_INFINITY, f64::max)))
        };
        let lower = runs.iter().find(|r| run_midpoint(&graph.runs[r.run]).y < 1500.0).ok_or("no lower run")?;
        let upper = runs.iter().find(|r| run_midpoint(&graph.runs[r.run]).y > 1500.0).ok_or("no upper run")?;
        assert_eq!((z_span(lower).1, z_span(upper).0), (850.0, 2150.0), "{runs:?}");
        assert!(block_matches(
            d.block(&assembly_block_name(sec)).ok_or("no block")?,
            &runs,
            &corner_assembly(d, sec)?,
            &opening_assembly(d, sec)?,
            &end_assembly(d, sec)?
        ));

        let r = s.execute("detailtags", &json!({ "viewId": sec.0 }))?;
        assert_eq!(
            r["openingEnds"],
            json!([{ "kind": "tagged", "detail": r["openingEnds"][0]["detail"] }, { "kind": "tagged", "detail": r["openingEnds"][1]["detail"] }]),
            "{r}"
        );
        assert!(r["message"].as_str().is_some_and(|m| m.contains("2 opening ends: 2 tagged")), "{r}");
        Ok(())
    }

    #[test]
    fn an_untagged_sill_is_the_only_undetailed_opening_end() -> R {
        let (mut s, sec, st) = window_section(true)?;
        s.execute("erase", &json!({ "handles": [st.ok_or("no sill tag")?] }))?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let block = block_xy(&s, &assembly_block_name(sec))?;
        assert!(block.iter().all(|l| l.4 != "SILL") && block.iter().any(|l| l.4 == "HEAD"), "{block:?}");
        let list = wall_issues(s.doc()?)?;
        let opens: Vec<_> = list.iter().filter(|i| i.kind == IssueKind::UndetailedOpening).collect();
        assert_eq!(opens.len(), 1, "{list:?}");
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, sec);
        let b = &graph.bridges[0];
        let (end, point) = if b.from.y < b.to.y { ("a", b.from) } else { ("b", b.to) };
        assert_eq!(opens[0].id, format!("undetailed_opening:{sec}:0:{end}"));
        assert_eq!(opens[0].location, point);
        assert_eq!(opens[0].note, format!("Opening sill at ({:.0}, {:.0}) has no opening detail", point.x, point.y));
        Ok(())
    }

    /// [`window_room`] with its WINDOW line erased: the 1000 mm gap in the bottom wall leaves two
    /// free ends, (2000, 100) and (3000, 100), both 200 mm exterior. Returns (session, plan, JD).
    pub(crate) fn gap_room() -> T<(Session, Id, Id)> {
        let (mut s, plan) = window_room(false, false)?;
        let block = s.doc()?.block(&view_block_name(plan)).ok_or("no plan block")?;
        let win: Vec<String> = block.entities.iter().filter(|e| e.common.layer == "WINDOW").map(|e| e.handle.hex()).collect();
        s.execute("erase", &json!({ "handles": win }))?;
        let doc = read_document(s.doc()?)?;
        let jd = doc.views.iter().find(|v| v.name() == "JD").ok_or("no JD")?.id();
        Ok((s, plan, jd))
    }

    fn line_set(lines: &[AssemblyLine]) -> Vec<(f64, f64, f64, f64, String)> {
        let mut v: Vec<_> = lines.iter().map(|l| (r6(l.from.x), r6(l.from.y), r6(l.to.x), r6(l.to.y), l.layer.clone())).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    #[test]
    fn a_termination_at_a_free_end_is_laid_as_the_jamb_of_an_equivalent_bridge_and_spreads() -> R {
        let (mut s, plan, jd) = gap_room()?;
        crate::maintain::install(&mut s);
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        assert_eq!((graph.bridges.len(), graph.free_ends.len()), (0, 2), "{:?}", graph.free_ends);
        let n = undo_len(&s)?;
        let before = s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?.clone();
        let r =
            s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 2000, "y": 100}, "bubble": {"x": 1500, "y": -400} }))?;
        assert_eq!(r["attached"], json!({ "end": 0 }), "{r}");
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let ends = resolve_view_ends(s.doc()?, plan)?;
        assert_eq!(ends, [RunDetail::Tagged(jd.0.to_string()), RunDetail::Spread(jd.0.to_string())]);
        let placed = end_assembly(s.doc()?, plan)?;
        assert!(placed.len() == 2 && placed.iter().all(|e| e.skipped.is_none() && e.detail == Some(jd)), "{placed:?}");
        let laid: Vec<AssemblyLine> = placed.iter().flat_map(|e| e.lines.clone()).collect();

        // The same detail on the same gap closed by a window: identical lines at the two jambs.
        let (w, wplan) = window_room(false, true)?;
        let jambs: Vec<AssemblyLine> = opening_assembly(w.doc()?, wplan)?.into_iter().flat_map(|o| o.lines).collect();
        assert_eq!(line_set(&laid), line_set(&jambs));
        assert!(line_set(&laid).contains(&(1950.0, 0.0, 1950.0, 200.0, "JAMB".into())), "{laid:?}");

        // The block holds them, last, and each run's bands stop at the detail's reach as at a jamb.
        let d = s.doc()?;
        let b = d.block(&assembly_block_name(plan)).ok_or("no block")?;
        assert!(block_matches(b, &assembly_lines(d, plan)?, &corner_assembly(d, plan)?, &opening_assembly(d, plan)?, &placed));
        let block = block_xy(&s, &assembly_block_name(plan))?;
        assert_eq!(block[block.len() - 4..].iter().map(|l| l.4.as_str()).collect::<Vec<_>>(), ["JAMB", "GYP", "JAMB", "GYP"]);
        let mut ext = bottom_band_extents(&assembly_lines(s.doc()?, plan)?);
        ext.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!((ext.len(), ext[0].1, ext[1].0), (2, 1950.0, 3050.0), "{ext:?}");

        // Undo of the tag removes them in one step.
        s.undo()?;
        assert_eq!(**s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?, *before);
        assert!(end_assembly(s.doc()?, plan)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_termination_does_not_spread_to_a_free_end_of_another_width() -> R {
        let (mut s, plan, jd) = gap_room()?;
        // A free-standing 90 mm partition stub: two more free ends, of another class.
        s.execute("layer.new", &json!({ "name": "WALL-INT", "current": true }))?;
        line(&mut s, [2000.0, 1500.0], [2000.0, 2500.0])?;
        line(&mut s, [2090.0, 1500.0], [2090.0, 2500.0])?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 3000, "y": 100}, "bubble": {"x": 3500, "y": -400} }))?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, plan);
        let ends = resolve_view_ends(s.doc()?, plan)?;
        assert_eq!(ends.len(), 4, "{:?}", graph.free_ends);
        let of_width = |w: i64| -> Vec<&RunDetail> {
            graph.free_ends.iter().zip(&ends).filter(|((r, _), _)| graph.runs[*r].width.round() as i64 == w).map(|(_, x)| x).collect()
        };
        assert!(of_width(200).iter().all(|x| matches!(x, RunDetail::Tagged(_) | RunDetail::Spread(_))), "{ends:?}");
        assert!(of_width(90).len() == 2 && of_width(90).iter().all(|x| **x == RunDetail::Untyped), "{ends:?}");
        Ok(())
    }

    /// A section with one free-standing 300 mm `WALL-EXT` wall (u 0/300, z 0..2700, u 0 exterior) and
    /// a vertical termination detail `T` drawn like `JD` on layer `TOP`, editing the section with
    /// `TAGS` current. Returns (session, section, T).
    pub(crate) fn free_wall_section() -> T<(Session, Id, Id)> {
        let (mut s, sec) = section_fixture(150.0, Some((-1000.0, 1350.0)), |s| {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
            s.execute("pline", &json!({ "vertices": [[0, 0], [0, 2700]] }))?;
            s.execute("pline", &json!({ "vertices": [[300, 0], [300, 2700]] }))?;
            Ok(())
        })?;
        let t = Id(s.execute("newdetail", &json!({ "name": "T", "cutDirection": "vertical" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": t.0 }))?;
        s.execute("layer.current", &json!({ "name": "0" }))?;
        jamb_ref(&mut s, "exterior_face")?;
        s.execute("layer.new", &json!({ "name": "TOP", "current": true }))?;
        line(&mut s, [-50.0, 0.0], [-50.0, 200.0])?;
        s.execute("layer.current", &json!({ "name": "GYP" }))?;
        line(&mut s, [-50.0, 200.0], [0.0, 200.0])?;
        s.execute("editview", &json!({ "viewId": sec.0 }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        Ok((s, sec, t))
    }

    #[test]
    fn a_section_wall_s_free_top_takes_a_termination_and_its_base_does_not() -> R {
        let (mut s, sec, t) = free_wall_section()?;
        crate::maintain::install(&mut s);
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(s.doc()?)?, sec);
        assert_eq!((graph.runs.len(), graph.free_ends.len()), (1, 2), "{:?}", graph.free_ends);
        let top = graph.free_ends.iter().position(|&(r, e)| run_end_point(&graph.runs[r].centreline, e).y > 2699.0).ok_or("no top")?;
        let n = undo_len(&s)?;
        let before = s.doc()?.block(&assembly_block_name(sec)).ok_or("no block")?.clone();
        let r =
            s.execute("detailtag", &json!({ "detailViewId": t.0, "corner": true, "tip": {"x": 150, "y": 2700}, "bubble": {"x": 1500, "y": 3200} }))?;
        assert_eq!(r["attached"], json!({ "end": top }), "{r}");
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        let ends = resolve_view_ends(s.doc()?, sec)?;
        assert_eq!(ends[top], RunDetail::Tagged(t.0.to_string()));
        assert_eq!(ends[1 - top], RunDetail::Untyped, "a top's termination never spreads to a base");

        let placed = end_assembly(s.doc()?, sec)?;
        assert!(placed.len() == 1 && placed[0].skipped.is_none() && placed[0].detail == Some(t), "{placed:?}");
        let tops: Vec<&AssemblyLine> = placed[0].lines.iter().filter(|l| l.layer == "TOP").collect();
        assert_eq!(tops.len(), 1, "{placed:?}");
        assert!(placed[0].lines.iter().all(|l| l.from.y > 2400.0 && l.to.y > 2400.0), "laid at the top: {placed:?}");
        let d = s.doc()?;
        let b = d.block(&assembly_block_name(sec)).ok_or("no block")?;
        assert!(block_matches(b, &assembly_lines(d, sec)?, &corner_assembly(d, sec)?, &opening_assembly(d, sec)?, &placed));
        assert!(block_xy(&s, &assembly_block_name(sec))?.iter().any(|l| l.4 == "TOP"));

        // Undo of the tag removes them in one step.
        s.undo()?;
        assert_eq!(**s.doc()?.block(&assembly_block_name(sec)).ok_or("no block")?, *before);
        assert!(end_assembly(s.doc()?, sec)?.is_empty());
        Ok(())
    }

    /// Into `view`: bands at y = `y0` and `y1` on `FACE`, and on `INSUL` a rectangle x 100..400 between
    /// `h0` and `h1` hatched `ANSI31` at `angle` degrees. Back in `plan`. Returns the hatch's handle.
    fn strip_in(s: &mut Session, view: Id, plan: Id, (y0, y1): (f64, f64), (h0, h1): (f64, f64), angle: f64) -> T<String> {
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        s.execute("layer.new", &json!({ "name": "FACE", "current": true }))?;
        line(s, [0.0, y0], [1000.0, y0])?;
        line(s, [0.0, y1], [1000.0, y1])?;
        s.execute("layer.new", &json!({ "name": "INSUL", "current": true }))?;
        let before = all_handles(s)?;
        s.execute("pline", &json!({ "vertices": [[100.0, h0], [400.0, h0], [400.0, h1], [100.0, h1]], "closed": true }))?;
        let edge = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no boundary")?;
        let r = s.execute("hatch", &json!({ "handles": [edge.hex()], "pattern": "ANSI31", "angle": angle }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(r["handle"].as_str().ok_or("no hatch")?.to_string())
    }

    /// [`strip_in`] the first detail: bands at 0 and 100, hatched between them.
    fn strip(s: &mut Session, plan: Id, angle: f64) -> T<String> {
        let detail = detail_id(s)?;
        strip_in(s, detail, plan, (0.0, 100.0), (0.0, 100.0), angle)
    }

    /// The assembly block's hatches, with their layers.
    fn block_hatches(s: &Session, name: &str) -> T<Vec<(String, Hatch)>> {
        let b = s.doc()?.block(name).ok_or("no block")?;
        Ok(b.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Hatch(h) => Some((e.common.layer.clone(), h.clone())),
                _ => None,
            })
            .collect())
    }

    fn loop_points(h: &Hatch) -> Vec<(f64, f64)> {
        h.loops.iter().flat_map(|l| &l.vertices).map(|v| (r6(v.p.x), r6(v.p.y))).collect()
    }

    /// The hatches lying wholly within y 0..100: the bottom wall's strips.
    fn bottom_strips(s: &Session, name: &str) -> T<Vec<Vec<(f64, f64)>>> {
        Ok(block_hatches(s, name)?.iter().map(|(_, h)| loop_points(h)).filter(|p| p.iter().all(|q| (0.0..=100.0).contains(&q.1))).collect())
    }

    fn straight_runs(s: &Session, plan: Id) -> T<Vec<(Point2, Point2, RunAssembly)>> {
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let mut out = Vec::new();
        for r in assembly_lines(d, plan)? {
            if let RunCurve::Line { from, to } = graph.runs[r.run].centreline {
                out.push((from, to, r));
            }
        }
        Ok(out)
    }

    fn hatch_defaults() -> Hatch {
        Hatch {
            pattern: String::new(),
            solid: false,
            loops: vec![],
            scale: 1.0,
            angle: 0.0,
            associative: false,
            style: 0,
            elevation: 0.0,
            gradient: None,
            origin: Vec2::new(0.0, 0.0),
            background: None,
            pattern_lines: vec![],
            pixel_size: Default::default(),
        }
    }

    #[test]
    fn a_hatch_between_two_bands_is_laid_as_a_strip_on_each_run_between_the_mitred_ends() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        strip(&mut s, plan, 0.0)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
        let name = assembly_block_name(plan);
        let hatches = block_hatches(&s, &name)?;
        assert_eq!(hatches.len(), 4, "one per run");
        for (layer, h) in &hatches {
            assert_eq!((layer.as_str(), h.pattern.as_str(), h.solid, h.associative), ("INSUL", "ANSI31", false, false));
            assert_eq!(h.loops.len(), 1);
            assert_eq!(h.loops[0].vertices.len(), 4);
            assert!(h.loops[0].outer && h.loops[0].sources.is_empty());
        }
        let bottom = bottom_strips(&s, &name)?;
        assert_eq!(bottom.len(), 1, "{bottom:?}");
        let mut got = bottom[0].clone();
        got.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        assert_eq!(got, [(0.0, 0.0), (100.0, 100.0), (4900.0, 100.0), (5000.0, 0.0)], "on the mitres");
        // Around the strip, not across it: the bands' ends in loop order.
        let p = &bottom[0];
        assert!(p[0].1 == p[1].1 && p[2].1 == p[3].1 && (p[1].0 - p[2].0).abs() == 100.0, "{p:?}");
        // The lines come first.
        let b = s.doc()?.block(&name).ok_or("no block")?;
        let kinds: Vec<bool> = b.entities.iter().map(|e| matches!(e.kind, EntityKind::Hatch(_))).collect();
        assert_eq!(kinds.iter().filter(|h| !**h).count(), 20, "5 bands on 4 runs");
        assert!(kinds[..20].iter().all(|h| !*h));
        Ok(())
    }

    #[test]
    fn a_strip_ends_on_the_bands_trimmed_at_a_corner_detail() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        strip(&mut s, plan, 0.0)?;
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let name = assembly_block_name(plan);
        assert_eq!(block_hatches(&s, &name)?.len(), 4);
        let bottom = bottom_strips(&s, &name)?;
        assert_eq!(bottom.len(), 1, "{bottom:?}");
        let (_, _, run) = straight_runs(&s, plan)?
            .into_iter()
            .find(|(from, to, _)| (from.y - 100.0).abs() < 1.0 && (to.y - 100.0).abs() < 1.0)
            .ok_or("no bottom run")?;
        let (f, t) = (run.hatches[0].from_band, run.hatches[0].to_band);
        let (a, b) = (&run.lines[f], &run.lines[t]);
        let want = [a.from, a.to, b.to, b.from].map(|p| (r6(p.x), r6(p.y)));
        assert_eq!(bottom[0], want);
        let left = bottom[0].iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        assert!(left > 100.0, "trimmed past the untrimmed end: {:?}", bottom[0]);
        Ok(())
    }

    #[test]
    fn a_run_s_drawn_face_is_no_member_line_and_a_trim_that_drops_it_drops_no_other() {
        let band = |x: f64, y: f64| AssemblyLine { from: Point2 { x: 0.0, y }, to: Point2 { x, y }, layer: "A".into(), arc: None };
        for face in [500.0, 50.0] {
            let mut r = RunAssembly {
                run: 0,
                detail: None,
                lines: vec![band(face, 0.0), band(400.0, 10.0)],
                bands: 2,
                copies: vec![],
                face_band: true,
                skipped: None,
                conflict: None,
                face: None,
                hatches: vec![],
                copy_hatches: vec![],
            };
            assert_eq!(r.member_lines(), [band(400.0, 10.0)]);
            trim_run(&mut r, Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 0.0 }, 100.0);
            assert_eq!(r.face_band, face > 100.0);
            assert_eq!(r.member_lines().len(), 1, "{r:?}");
            assert!(r.member_lines().iter().all(|l| l.from.y == 10.0), "{r:?}");
        }
    }

    #[test]
    fn a_band_a_trim_drops_takes_its_strip_with_it_and_the_rest_keep_their_bands() {
        let band = |x: f64, y: f64| AssemblyLine { from: Point2 { x: 0.0, y }, to: Point2 { x, y }, layer: "A".into(), arc: None };
        let hatch = |from_band, to_band| BandHatch { from_band, to_band, layer: "H".into(), hatch: hatch_defaults() };
        let mut r = RunAssembly {
            run: 0,
            detail: None,
            lines: vec![band(50.0, 0.0), band(500.0, 10.0), band(500.0, 20.0)],
            bands: 3,
            copies: vec![],
            face_band: false,
            skipped: None,
            conflict: None,
            face: None,
            hatches: vec![hatch(0, 1), hatch(1, 2)],
            copy_hatches: Vec::new(),
        };
        trim_run(&mut r, Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 0.0 }, 100.0);
        assert_eq!(r.bands, 2);
        assert_eq!(r.hatches.iter().map(|h| (h.from_band, h.to_band)).collect::<Vec<_>>(), [(0, 1)]);
    }

    #[test]
    fn opposed_bands_are_looped_without_crossing() {
        let a = AssemblyLine { from: Point2 { x: 0.0, y: 0.0 }, to: Point2 { x: 10.0, y: 0.0 }, layer: "A".into(), arc: None };
        let b = AssemblyLine { from: Point2 { x: 10.0, y: 5.0 }, to: Point2 { x: 0.0, y: 5.0 }, layer: "A".into(), arc: None };
        let h = BandHatch { from_band: 0, to_band: 1, layer: "H".into(), hatch: hatch_defaults() };
        let laid = laid_hatch(&[a, b], &h).expect("both bands exist");
        assert_eq!(loop_points(&laid), [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)]);
        assert_eq!(laid_hatch(&[], &h), None);
    }

    #[test]
    fn each_piece_of_a_wall_split_by_an_opening_gets_its_own_strip() -> R {
        for opening_tag in [false, true] {
            let (mut s, plan) = window_room(false, opening_tag)?;
            let doc = read_document(s.doc()?)?;
            let d1 = doc.views.iter().find(|v| v.name() == "D1").ok_or("no D1")?.id();
            strip_in(&mut s, d1, plan, (0.0, 100.0), (0.0, 100.0), 0.0)?;
            s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
            let bottom = bottom_strips(&s, &assembly_block_name(plan))?;
            assert_eq!(bottom.len(), 2, "{bottom:?}");
            for p in &bottom {
                let (lo, hi) = (p.iter().map(|q| q.0).fold(f64::INFINITY, f64::min), p.iter().map(|q| q.0).fold(f64::NEG_INFINITY, f64::max));
                assert!(hi <= 2000.0 || lo >= 3000.0, "across the opening: {p:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn a_strip_s_pattern_turns_with_the_wall() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        strip(&mut s, plan, 30.0)?;
        let angle_of = |dir: fn(Point2, Point2) -> bool, s: &Session| -> T<f64> {
            let (_, _, r) = straight_runs(s, plan)?.into_iter().find(|(f, t, _)| dir(*f, *t)).ok_or("no such run")?;
            Ok(r.hatches.first().ok_or("no hatch")?.hatch.angle)
        };
        let x = angle_of(|f, t| (f.y - t.y).abs() < 1.0, &s)?;
        let y = angle_of(|f, t| (f.x - t.x).abs() < 1.0, &s)?;
        let mod_half_turn = |a: f64| r6(a.rem_euclid(std::f64::consts::PI).to_degrees());
        assert_eq!(mod_half_turn(x), 30.0);
        assert_eq!(mod_half_turn(y), 120.0);
        Ok(())
    }

    #[test]
    fn a_hatch_short_of_two_bands_is_not_carried() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let detail = detail_id(&s)?;
        strip_in(&mut s, detail, plan, (0.0, 100.0), (100.0, 150.0), 0.0)?;
        assert!(straight_runs(&s, plan)?.iter().all(|(_, _, r)| r.skipped.is_none() && r.hatches.is_empty()));
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert!(block_hatches(&s, &assembly_block_name(plan))?.is_empty());
        Ok(())
    }

    #[test]
    fn an_arc_run_carries_no_strip_and_its_straight_runs_do() -> R {
        let (mut s, plan) = d_room()?;
        let detail = detail_id(&s)?;
        strip_in(&mut s, detail, plan, (0.0, 100.0), (0.0, 100.0), 0.0)?;
        let d = s.doc()?;
        let p = DrawingProject::new(d)?;
        let (graph, _) = graph_and_sides(&p, plan);
        let mut arcs = 0;
        for r in &assembly_lines(d, plan)? {
            if matches!(graph.runs[r.run].centreline, RunCurve::Arc { .. }) {
                arcs += 1;
                assert!(r.hatches.is_empty(), "{r:?}");
            } else {
                assert_eq!(r.hatches.len(), 1, "{r:?}");
            }
        }
        assert_eq!(arcs, 1);
        Ok(())
    }

    #[test]
    fn a_section_s_cut_wall_gets_the_strip_too() -> R {
        let (mut s, sec) = section_wall(300.0)?;
        let doc = read_document(s.doc()?)?;
        let sd = doc.views.iter().find(|v| v.name() == "SD").ok_or("no SD")?.id();
        strip_in(&mut s, sd, sec, (10.0, 100.0), (10.0, 100.0), 0.0)?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let got = block_hatches(&s, &assembly_block_name(sec))?;
        assert!(!got.is_empty());
        assert!(got.iter().all(|(l, h)| l == "INSUL" && h.loops[0].vertices.len() == 4));
        assert_eq!(got.len(), assembly_lines(s.doc()?, sec)?.iter().map(|r| r.hatches.len()).sum::<usize>());
        Ok(())
    }

    #[test]
    fn the_block_s_strips_follow_the_detail_and_nothing_else_rewrites_them() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let hatch = strip(&mut s, plan, 0.0)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let name = assembly_block_name(plan);
        assert!(block_matches_view(s.doc()?, plan));

        // An unrelated command leaves the block, and so its handles, alone.
        let block = s.doc()?.block(&name).ok_or("no block")?.clone();
        s.execute("editview", &json!({ "viewId": null }))?;
        s.execute("layer.new", &json!({ "name": "NOTES", "current": true }))?;
        line(&mut s, [90_000.0, 90_000.0], [91_000.0, 90_000.0])?;
        assert!(Arc::ptr_eq(&block, s.doc()?.block(&name).ok_or("no block")?), "unrelated command left the block untouched");

        // DXF leaves nothing to rewrite.
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        assert!(block_matches_view(&back, plan), "DXF round trip");

        // Editing the detail's hatch reaches the block in that step.
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let n = undo_len(&s)?;
        s.execute("hatchedit", &json!({ "handles": [hatch.clone()], "pattern": "ANSI37" }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        assert!(block_hatches(&s, &name)?.iter().all(|(_, h)| h.pattern == "ANSI37"));
        s.execute("hatchedit", &json!({ "handles": [hatch], "scale": 3 }))?;
        assert!(block_hatches(&s, &name)?.iter().all(|(_, h)| h.scale == 3.0));
        s.undo()?;
        s.undo()?;
        assert!(block_hatches(&s, &name)?.iter().all(|(_, h)| h.pattern == "ANSI31"), "regeneration rode the edit's step");
        Ok(())
    }

    /// Into `view`: on `INSUL`, a closed polyline through `vertices` hatched `ANSI31` at `angle`
    /// degrees. Back in `back`. Returns the hatch's handle (LAMB T691).
    fn hatch_in(s: &mut Session, view: Id, back: Id, vertices: Value, angle: f64) -> T<String> {
        s.execute("editview", &json!({ "viewId": view.0 }))?;
        if s.execute("layer.new", &json!({ "name": "INSUL", "current": true })).is_err() {
            s.execute("layer.current", &json!({ "name": "INSUL" }))?;
        }
        let before = all_handles(s)?;
        s.execute("pline", &json!({ "vertices": vertices, "closed": true }))?;
        let edge = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no boundary")?;
        let r = s.execute("hatch", &json!({ "handles": [edge.hex()], "pattern": "ANSI31", "angle": angle }))?;
        s.execute("editview", &json!({ "viewId": back.0 }))?;
        Ok(r["handle"].as_str().ok_or("no hatch")?.to_string())
    }

    fn degrees(a: f64) -> f64 {
        r6(a.rem_euclid(std::f64::consts::TAU).to_degrees())
    }

    #[test]
    fn a_corner_detail_s_hatch_is_placed_at_every_corner_with_its_angle_turned() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        hatch_in(&mut s, cd, plan, json!([[-300, 100], [-100, 100], [-100, 150], [-300, 150]]), 30.0)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert_eq!(corners.len(), 4);
        assert!(corners.iter().all(|c| c.hatches.len() == 1), "{corners:?}");
        let got = block_hatches(&s, &assembly_block_name(plan))?;
        assert_eq!(got.len(), 4, "one per placed corner");
        assert!(got.iter().all(|(l, h)| l == "INSUL" && h.pattern == "ANSI31" && !h.associative && h.loops[0].sources.is_empty()));
        // The bottom-left corner maps the detail's (x, y) to (y, -x): a quarter turn clockwise.
        let (_, bl) = got.iter().find(|(_, h)| loop_points(h).iter().all(|p| p.0 < 1000.0 && p.1 < 1000.0)).ok_or("no bottom-left hatch")?;
        assert_eq!(loop_points(bl), [(100.0, 300.0), (100.0, 100.0), (150.0, 100.0), (150.0, 300.0)]);
        assert_eq!(degrees(bl.angle), 300.0);
        // Hatches follow every line, and lines never include them.
        let b = s.doc()?.block(&assembly_block_name(plan)).ok_or("no block")?;
        let first = b.entities.iter().position(|e| matches!(e.kind, EntityKind::Hatch(_))).ok_or("no hatch")?;
        assert!(b.entities.iter().skip(first).all(|e| matches!(e.kind, EntityKind::Hatch(_))));
        assert_eq!(first, block_lines_of(&assembly_lines(s.doc()?, plan)?, &corners, &[], &[]).count());
        Ok(())
    }

    #[test]
    fn a_plan_jamb_detail_s_hatch_is_placed_at_both_jambs_the_second_mirrored() -> R {
        let (mut s, plan) = window_room(false, true)?;
        let jd = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "JD").ok_or("no JD")?.id();
        hatch_in(&mut s, jd, plan, json!([[-40, 50], [-10, 50], [-10, 150], [-40, 150]]), 30.0)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let openings = opening_assembly(s.doc()?, plan)?;
        assert_eq!(openings.len(), 1);
        let hs = &openings[0].hatches;
        assert_eq!(hs.len(), 2, "{hs:?}");
        assert_eq!(loop_points(&hs[0].1), [(1960.0, 50.0), (1990.0, 50.0), (1990.0, 150.0), (1960.0, 150.0)]);
        assert_eq!(loop_points(&hs[1].1), [(3040.0, 50.0), (3010.0, 50.0), (3010.0, 150.0), (3040.0, 150.0)], "the mirror image");
        assert_eq!((degrees(hs[0].1.angle), degrees(hs[1].1.angle)), (30.0, 150.0));
        assert_eq!(block_hatches(&s, &assembly_block_name(plan))?, *hs);
        Ok(())
    }

    #[test]
    fn a_section_head_detail_s_hatch_is_placed_once() -> R {
        let (mut s, sec, _) = window_section(true)?;
        let h = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "H").ok_or("no H")?.id();
        hatch_in(&mut s, h, sec, json!([[-40, 50], [-10, 50], [-10, 150], [-40, 150]]), 0.0)?;
        s.execute("assemblyplan", &json!({ "viewId": sec.0 }))?;
        let got = block_hatches(&s, &assembly_block_name(sec))?;
        let placed: usize = opening_assembly(s.doc()?, sec)?.iter().map(|o| o.hatches.len()).sum();
        assert_eq!((got.len(), placed), (1, 1), "{got:?}");
        assert!(loop_points(&got[0].1).iter().all(|p| p.1 > 2100.0), "at the head: {got:?}");
        Ok(())
    }

    #[test]
    fn a_free_end_detail_s_hatch_is_placed_as_at_a_jamb() -> R {
        let (mut s, plan, jd) = gap_room()?;
        hatch_in(&mut s, jd, plan, json!([[-40, 50], [-10, 50], [-10, 150], [-40, 150]]), 30.0)?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 2000, "y": 100}, "bubble": {"x": 1500, "y": -400} }))?;
        let ends = end_assembly(s.doc()?, plan)?;
        assert!(ends.len() == 2 && ends.iter().all(|e| e.hatches.len() == 1), "{ends:?}");
        let mut got: Vec<_> = ends.iter().map(|e| loop_points(&e.hatches[0].1)).collect();
        got.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        assert_eq!(
            got,
            [
                vec![(1960.0, 50.0), (1990.0, 50.0), (1990.0, 150.0), (1960.0, 150.0)],
                vec![(3040.0, 50.0), (3010.0, 50.0), (3010.0, 150.0), (3040.0, 150.0)]
            ]
        );
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        assert_eq!(block_hatches(&s, &assembly_block_name(plan))?.len(), 2);
        Ok(())
    }

    #[test]
    fn an_arc_edged_or_repeat_member_hatch_is_not_carried_nor_a_skipped_corner_s() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        hatch_in(&mut s, cd, plan, json!([[-300, 100], [-100, 100], [-100, 150], [-300, 150]]), 0.0)?;
        hatch_in(&mut s, cd, plan, json!([[-300, 300], {"p": [-100, 300], "bulge": 0.5}, [-100, 400], [-300, 400]]), 0.0)?;
        let member = hatch_in(&mut s, cd, plan, json!([[-300, 500], [-100, 500], [-100, 600], [-300, 600]]), 0.0)?;
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        let before = all_handles(&s)?;
        s.execute("dimaligned", &json!({ "p1": [-300, 500], "p2": [-300, 900], "at": [-600, 700] }))?;
        let pitch = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [member] }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert!(corners.len() == 4 && corners.iter().all(|c| c.skipped.is_none() && c.hatches.len() == 1), "{corners:?}");
        assert!(corners.iter().all(|c| loop_points(&c.hatches[0].1).len() == 4));

        // A grid corner detail with no datum line is skipped, and carries nothing.
        let (mut s, plan) = room("exterior_face", true)?;
        let cd = corner_detail(&mut s, plan, "grid", false, (0.0, 0.0))?;
        hatch_in(&mut s, cd, plan, json!([[-300, 100], [-100, 100], [-100, 150], [-300, 150]]), 0.0)?;
        let corners = corner_assembly(s.doc()?, plan)?;
        assert!(!corners.is_empty() && corners.iter().all(|c| c.skipped.is_some() && c.hatches.is_empty()), "{corners:?}");
        Ok(())
    }

    /// HATCHENFORCE leaves the band and detail hatches LAMB writes in its own blocks alone (LAMB T564).
    #[test]
    fn hatch_enforcement_leaves_the_assembly_block_s_hatches_as_they_are() -> R {
        let run = |on: bool| -> T<(Vec<(String, Hatch)>, usize)> {
            let (mut s, plan) = room("exterior_face", true)?;
            s.settings.hatch_enforce = on;
            crate::maintain::install(&mut s);
            let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
            hatch_in(&mut s, cd, plan, json!([[-300, 100], [-100, 100], [-100, 150], [-300, 150]]), 0.0)?;
            s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
            s.execute("line", &json!({ "points": [[9000, 9000], [9500, 9000]] }))?;
            let name = assembly_block_name(plan);
            assert!(block_matches_view(s.doc()?, plan));
            Ok((block_hatches(&s, &name)?, s.doc()?.block(&name).ok_or("no block")?.entities.len()))
        };
        let (off, on) = (run(false)?, run(true)?);
        assert_eq!(off.0.len(), 4);
        assert_eq!(on, off);
        Ok(())
    }

    #[test]
    fn hatchedit_of_a_corner_detail_s_hatch_rewrites_the_block_in_its_step() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let hatch = hatch_in(&mut s, cd, plan, json!([[-300, 100], [-100, 100], [-100, 150], [-300, 150]]), 0.0)?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let name = assembly_block_name(plan);
        assert!(block_matches_view(s.doc()?, plan));
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        assert!(block_matches_view(&back, plan), "DXF round trip");
        s.execute("editview", &json!({ "viewId": cd.0 }))?;
        let n = undo_len(&s)?;
        s.execute("hatchedit", &json!({ "handles": [hatch], "scale": 3 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let got = block_hatches(&s, &name)?;
        assert!(got.len() == 4 && got.iter().all(|(_, h)| h.scale == 3.0), "{got:?}");
        assert!(block_matches_view(s.doc()?, plan));
        s.undo()?;
        assert!(block_hatches(&s, &name)?.iter().all(|(_, h)| h.scale == 1.0), "undo restores");
        Ok(())
    }

    /// Into the first detail of `(s, plan)`: a 38-wide closed stud on `STUD`, hatched `ANSI31` at 0°,
    /// repeated at `pitch` together with its hatch, plus each of `extra` (closed vertex lists) hatched
    /// and its hatch alone added to the repeat. Back in `plan`. Returns the stud hatch's handle.
    fn hatched_studs(s: &mut Session, plan: Id, pitch: f64, extra: &[Value]) -> T<String> {
        let detail = detail_id(s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        let mut members = Vec::new();
        let mut stud_hatch = String::new();
        for (i, v) in std::iter::once(json!([[100, 50], [138, 50], [138, 200], [100, 200]])).chain(extra.iter().cloned()).enumerate() {
            let before = all_handles(s)?;
            s.execute("pline", &json!({ "vertices": v, "closed": true }))?;
            let edge = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no stud")?;
            let r = s.execute("hatch", &json!({ "handles": [edge.hex()], "pattern": "ANSI31", "angle": 0.0 }))?;
            let h = r["handle"].as_str().ok_or("no hatch")?.to_string();
            if i == 0 {
                members.push(edge.hex());
                stud_hatch = h.clone();
            }
            members.push(h);
        }
        let before = all_handles(s)?;
        s.execute("dimaligned", &json!({ "p1": [100, 0], "p2": [100.0 + pitch, 0], "at": [300, -300] }))?;
        let dim = all_handles(s)?.into_iter().find(|h| !before.contains(h)).ok_or("no dimension")?;
        s.execute("repeat", &json!({ "dimension": dim.hex(), "handles": members }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(stud_hatch)
    }

    /// Every run's `copy_hatches` is aligned with `copies`, and each copy's one hatch loops exactly
    /// over its copy's line ends, with its angle the mapped first edge's direction (source edge along
    /// +x, pattern 0°) and its origin the first loop vertex.
    fn assert_copy_hatches_follow(runs: &[RunAssembly]) -> R {
        let sorted = |mut v: Vec<(f64, f64)>| {
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            v.dedup();
            v
        };
        for r in runs {
            assert_eq!(r.copy_hatches.len(), r.copies.len(), "run {}", r.run);
            let mut at = r.bands;
            for (n, hs) in r.copies.iter().zip(&r.copy_hatches) {
                let [(layer, h)] = hs.as_slice() else { return Err(format!("run {}: {hs:?}", r.run).into()) };
                assert_eq!((layer.as_str(), h.associative), ("STUD", false));
                let want = sorted(r.lines[at..at + n].iter().flat_map(|l| [l.from, l.to]).map(|p| (r6(p.x), r6(p.y))).collect());
                assert_eq!(sorted(loop_points(h)), want, "run {}", r.run);
                let v = &h.loops[0].vertices;
                assert_eq!(degrees(h.angle), degrees((v[1].p.y - v[0].p.y).atan2(v[1].p.x - v[0].p.x)), "run {}", r.run);
                assert_eq!((r6(h.origin.x), r6(h.origin.y)), (r6(v[0].p.x), r6(v[0].p.y)));
                at += n;
            }
        }
        Ok(())
    }

    #[test]
    fn a_hatched_stud_repeat_lays_one_hatch_per_copy_turned_with_each_run() -> R {
        let (plain, _) = stud_room(406.4)?;
        let (mut s, plan) = room("exterior_face", true)?;
        hatched_studs(&mut s, plan, 406.4, &[])?;
        let runs = assembly_lines(s.doc()?, plan)?;
        let before = assembly_lines(plain.doc()?, plan)?;
        // The hatch adds no lines and changes no copy: the BOM is unchanged.
        assert_eq!(copies_of(&runs), copies_of(&before));
        let shape = |rs: &[RunAssembly]| rs.iter().map(|r| (r.bands, r.copies.clone())).collect::<Vec<_>>();
        assert_eq!(shape(&runs), shape(&before));
        assert_eq!(crate::bom::bom_rows(s.doc()?), crate::bom::bom_rows(plain.doc()?));
        assert!(runs.iter().all(|r| !r.copies.is_empty()), "{runs:?}");
        assert_copy_hatches_follow(&runs)?;
        let mut angles: Vec<f64> = runs.iter().map(|r| degrees(r.copy_hatches[0][0].1.angle)).collect();
        angles.sort_by(f64::total_cmp);
        angles.dedup();
        assert!(angles.len() >= 2, "angles turn with the runs: {angles:?}");
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let total: usize = runs.iter().map(|r| r.copies.len()).sum();
        assert_eq!(block_hatches(&s, &assembly_block_name(plan))?.len(), total);
        assert!(block_matches_view(s.doc()?, plan));
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        assert!(block_matches_view(&back, plan), "DXF round trip");
        Ok(())
    }

    #[test]
    fn a_stud_move_and_a_corner_s_reach_carry_each_copy_s_hatch_with_it() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        hatched_studs(&mut s, plan, 406.4, &[])?;
        let before = assembly_lines(s.doc()?, plan)?;
        s.execute("studmove", &json!({ "point": {"x": 2030.0, "y": 100.0} }))?;
        let moved = assembly_lines(s.doc()?, plan)?;
        assert_ne!(copies_of(&moved), copies_of(&before), "a copy moved");
        assert_copy_hatches_follow(&moved)?;
        corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let trimmed = assembly_lines(s.doc()?, plan)?;
        assert!(trimmed.iter().zip(&moved).all(|(t, m)| t.copies.len() < m.copies.len()), "corners drop copies");
        assert_copy_hatches_follow(&trimmed)?;
        Ok(())
    }

    #[test]
    fn an_arc_run_gets_copies_but_no_copy_hatches() -> R {
        let (mut s, plan) = d_room()?;
        hatched_studs(&mut s, plan, 400.0, &[])?;
        let d = s.doc()?;
        let (graph, _) = graph_and_sides(&DrawingProject::new(d)?, plan);
        let runs = assembly_lines(d, plan)?;
        let arc = runs.iter().find(|r| matches!(graph.runs[r.run].centreline, RunCurve::Arc { .. })).ok_or("no arc run")?;
        assert!(!arc.copies.is_empty() && arc.copy_hatches.iter().all(Vec::is_empty), "{arc:?}");
        assert!(runs.iter().any(|r| r.copy_hatches.iter().any(|h| !h.is_empty())), "straight runs carry them");
        Ok(())
    }

    #[test]
    fn a_member_hatch_past_the_member_lines_is_not_carried_and_the_copy_count_holds() -> R {
        let (plain, _) = stud_room(406.4)?;
        let (mut s, plan) = room("exterior_face", true)?;
        hatched_studs(&mut s, plan, 406.4, &[json!([[60, 60], [180, 60], [180, 90], [60, 90]])])?;
        let runs = assembly_lines(s.doc()?, plan)?;
        assert_eq!(copies_of(&runs), copies_of(&assembly_lines(plain.doc()?, plan)?));
        // Only the stud's own hatch is laid with each copy.
        assert_copy_hatches_follow(&runs)?;
        Ok(())
    }

    #[test]
    fn hatchedit_of_a_stud_hatch_rewrites_every_copy_in_its_step() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        crate::maintain::install(&mut s);
        let hatch = hatched_studs(&mut s, plan, 406.4, &[])?;
        s.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let name = assembly_block_name(plan);
        let detail = detail_id(&s)?;
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        let n = undo_len(&s)?;
        s.execute("hatchedit", &json!({ "handles": [hatch], "scale": 3 }))?;
        assert_eq!(undo_len(&s)?, n + 1);
        let got = block_hatches(&s, &name)?;
        assert!(!got.is_empty() && got.iter().all(|(_, h)| h.scale == 3.0), "{got:?}");
        assert!(block_matches_view(s.doc()?, plan));
        Ok(())
    }

    /// Moves `detail`'s reference onto `layer`.
    pub(crate) fn relayer_reference(s: &mut Session, detail: Id, layer: &str) -> R {
        let r = detail_reference(s.doc()?, detail)?.ok_or("no reference")?;
        let hs: Vec<String> = r.handles().iter().map(|h| h.hex()).collect();
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("properties.set", &json!({ "handles": hs, "layer": layer }))?;
        Ok(())
    }

    /// A tagged room of 160 mm walls (outer face 0..5000 × 0..4000) whose detail `D1` has its
    /// reference of `kind` at y = 0 on `on`, a line at 20 on `CLAD` and `STUD` lines at 20 and 160
    /// (LAMB T809). Returns (session, plan, D1).
    pub(crate) fn clad_room(kind: &str, on: &str) -> T<(Session, Id, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = Id(s.execute("newplan", &json!({ "name": "Ground" }))?["viewId"].as_u64().ok_or("no id")?);
        let detail = Id(s.execute("newdetail", &json!({ "name": "D1" }))?["viewId"].as_u64().ok_or("no id")?);
        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        for n in ["REF", "STUD", "WALL-EXT", "TAGS", "CLAD"] {
            s.execute("layer.new", &json!({ "name": n, "current": true }))?;
        }
        line(&mut s, [0.0, 20.0], [1000.0, 20.0])?;
        s.execute("layer.current", &json!({ "name": "STUD" }))?;
        line(&mut s, [0.0, 20.0], [1000.0, 20.0])?;
        line(&mut s, [0.0, 160.0], [1000.0, 160.0])?;
        s.execute("layer.current", &json!({ "name": on }))?;
        let r = line(&mut s, [0.0, 0.0], [1000.0, 0.0])?;
        s.execute("detailref", &json!({ "handle": r.hex(), "kind": kind }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.current", &json!({ "name": "WALL-EXT" }))?;
        s.execute("pline", &json!({ "vertices": [[0, 0], [5000, 0], [5000, 4000], [0, 4000]], "closed": true }))?;
        s.execute("pline", &json!({ "vertices": [[160, 160], [4840, 160], [4840, 3840], [160, 3840]], "closed": true }))?;
        s.execute("layer.current", &json!({ "name": "TAGS" }))?;
        s.execute("detailtag", &json!({ "detailViewId": detail.0, "tip": {"x": 2500.0, "y": 0.0}, "bubble": {"x": 1500.0, "y": -1000.0} }))?;
        without_assembly(&mut s)?;
        Ok((s, plan, detail))
    }

    fn build_up(s: &Session, detail: Id) -> T<Vec<(String, f64, f64)>> {
        Ok(detail_layers(s.doc()?, detail)?.into_iter().map(|l| (l.layer, l.offset, l.thickness)).collect())
    }

    fn layers_of(bands: &[(f64, &str)]) -> Vec<(String, f64, f64)> {
        layers_bought(bands, None)
    }

    /// [`layers_of`] with every layer bought in `size`.
    fn layers_bought(bands: &[(f64, &str)], size: Option<StockSize>) -> Vec<(String, f64, f64)> {
        let bands = bands.iter().map(|(offset, l)| Band { offset: *offset, layer: (*l).to_owned() }).collect();
        band_layers(bands, |_, gaps| are_sheets(size, gaps)).into_iter().map(|l| (l.layer, l.offset, l.thickness)).collect()
    }

    fn expect(layers: &[(&str, f64, f64)]) -> Vec<(String, f64, f64)> {
        layers.iter().map(|(l, o, t)| ((*l).to_owned(), *o, *t)).collect()
    }

    #[test]
    fn a_layer_drawn_with_its_closing_line_has_its_thickness() {
        let wall = expect(&[("SIDING", 0.0, 19.0), ("SHEATHING", 19.0, 11.0), ("STUD", 30.0, 140.0), ("GYPSUM", 170.0, 13.0)]);
        assert_eq!(layers_of(&[(19.0, "SIDING"), (30.0, "SHEATHING"), (170.0, "STUD"), (183.0, "GYPSUM")]), wall);
        let both = [
            (0.0, "SIDING"),
            (19.0, "SIDING"),
            (19.0, "SHEATHING"),
            (30.0, "SHEATHING"),
            (30.0, "STUD"),
            (170.0, "STUD"),
            (170.0, "GYPSUM"),
            (183.0, "GYPSUM"),
        ];
        assert_eq!(layers_of(&both), wall);

        let partition = expect(&[("GYPSUM", 0.0, 13.0), ("STUD", 13.0, 89.0), ("GYPSUM", 102.0, 13.0)]);
        assert_eq!(layers_of(&[(13.0, "GYPSUM"), (102.0, "STUD"), (115.0, "GYPSUM")]), partition);
        let both = [(0.0, "GYPSUM"), (13.0, "GYPSUM"), (13.0, "STUD"), (102.0, "STUD"), (102.0, "GYPSUM"), (115.0, "GYPSUM")];
        assert_eq!(layers_of(&both), partition);
    }

    #[test]
    fn layers_outside_the_reference_are_closed_outward_and_listed_first() {
        assert_eq!(
            layers_of(&[(-30.0, "SIDING"), (-11.0, "SHEATHING"), (140.0, "STUD"), (153.0, "GYPSUM")]),
            expect(&[("SIDING", -30.0, 19.0), ("SHEATHING", -11.0, 11.0), ("STUD", 0.0, 140.0), ("GYPSUM", 140.0, 13.0)])
        );
        // A bare centre line does not split the layer it runs through.
        assert_eq!(
            layers_of(&[(-83.0, "GYPSUM"), (-70.0, "STUD"), (70.0, "STUD"), (83.0, "GYPSUM")]),
            expect(&[("GYPSUM", -83.0, 13.0), ("STUD", -70.0, 140.0), ("GYPSUM", 70.0, 13.0)])
        );
    }

    #[test]
    fn an_undrawn_gap_before_a_layer_with_both_faces_is_a_cavity() {
        let wall = [(90.0, "BRICK"), (115.0, "SHEATHING"), (126.0, "SHEATHING"), (266.0, "STUD"), (279.0, "GYPSUM")];
        assert_eq!(
            layers_of(&wall),
            expect(&[("BRICK", 0.0, 90.0), ("", 90.0, 25.0), ("SHEATHING", 115.0, 11.0), ("STUD", 126.0, 140.0), ("GYPSUM", 266.0, 13.0)])
        );
        let outward = wall.map(|(o, l)| (-o, l));
        assert_eq!(
            layers_of(&outward),
            expect(&[("GYPSUM", -279.0, 13.0), ("STUD", -266.0, 140.0), ("SHEATHING", -126.0, 11.0), ("", -115.0, 25.0), ("BRICK", -90.0, 90.0)])
        );
        // From the inside face the brick has both its lines.
        assert_eq!(
            layers_of(&[(13.0, "GYPSUM"), (153.0, "STUD"), (164.0, "SHEATHING"), (189.0, "BRICK"), (279.0, "BRICK")]),
            expect(&[("GYPSUM", 0.0, 13.0), ("STUD", 13.0, 140.0), ("SHEATHING", 153.0, 11.0), ("", 164.0, 25.0), ("BRICK", 189.0, 90.0)])
        );
        // A cavity on a layer of its own reads by that layer's name.
        assert_eq!(
            layers_of(&[(90.0, "BRICK"), (115.0, "AIR"), (115.0, "SHEATHING"), (126.0, "SHEATHING")]),
            expect(&[("BRICK", 0.0, 90.0), ("AIR", 90.0, 25.0), ("SHEATHING", 115.0, 11.0)])
        );
        // As thick as the gap beyond, it is another sheet of the same layer.
        assert_eq!(
            layers_of(&[(140.0, "STUD"), (153.0, "GYPSUM"), (166.0, "GYPSUM")]),
            expect(&[("STUD", 0.0, 140.0), ("GYPSUM", 140.0, 13.0), ("GYPSUM", 153.0, 13.0)])
        );
        // From a bare reference it belongs to the layer that follows.
        assert_eq!(layers_of(&[(50.0, "GYPSUM"), (200.0, "GYPSUM")]), expect(&[("GYPSUM", 0.0, 200.0)]));
    }

    #[test]
    fn gaps_on_one_layer_merge_unless_another_layer_has_a_line_between_them() {
        assert_eq!(layers_of(&[(0.0, "STUD"), (70.0, "STUD"), (140.0, "STUD")]), expect(&[("STUD", 0.0, 140.0)]));
        assert_eq!(layers_of(&[(0.0, "STUD"), (70.0, "STUD"), (70.0, "PLY"), (140.0, "STUD")]), expect(&[("STUD", 0.0, 70.0), ("STUD", 70.0, 70.0)]));
        assert_eq!(layers_of(&[(20.0, "STUD")]), expect(&[("STUD", 20.0, 0.0)]));
    }

    #[test]
    fn neighbouring_gaps_on_one_layer_are_boards_by_its_stock_size_else_when_equal_and_thin() {
        let sheet = Some(StockSize::Sheet { width_mm: 1220.0, height_mm: 2440.0 });
        let stick = Some(StockSize::Stick { length_mm: 3660.0 });
        let lines = |at: &[f64]| at.iter().map(|o| (*o, "B")).collect::<Vec<_>>();
        let boards = |at: &[f64]| at.windows(2).map(|w| ("B".to_owned(), w[0], w[1] - w[0])).collect::<Vec<_>>();
        let one = |at: &[f64]| expect(&[("B", 0.0, at[at.len() - 1])]);
        // (lines, whether they are boards with no stock size)
        for (at, thin) in [
            (&[0.0, 13.0, 26.0][..], true),
            (&[0.0, 13.0, 26.0, 39.0], true),
            (&[0.0, 30.0, 60.0], true),
            (&[0.0, 31.0, 62.0], false),
            (&[0.0, 13.0, 29.0], false),
            (&[0.0, 13.0, 26.0, 42.0], false),
            (&[0.0, 70.0, 140.0], false),
        ] {
            let bands = lines(at);
            assert_eq!(layers_bought(&bands, None), if thin { boards(at) } else { one(at) }, "{at:?}, no size");
            assert_eq!(layers_bought(&bands, sheet), boards(at), "{at:?}, sheets");
            assert_eq!(layers_bought(&bands, stick), one(at), "{at:?}, by length");
        }
        // Closed outward, on the far side of a bare reference.
        assert_eq!(layers_of(&[(-26.0, "B"), (-13.0, "B")]), expect(&[("B", -26.0, 13.0), ("B", -13.0, 13.0)]));
        // A layer bought in sheets keeps its undrawn cavity.
        assert_eq!(
            layers_bought(&[(90.0, "BRICK"), (115.0, "B"), (126.0, "B"), (137.0, "B")], sheet),
            expect(&[("BRICK", 0.0, 90.0), ("", 90.0, 25.0), ("B", 115.0, 11.0), ("B", 126.0, 11.0)])
        );
    }

    #[test]
    fn an_exterior_reference_on_its_cladding_s_layer_is_laid_on_every_exterior_face_and_measured() -> R {
        let (s, plan, detail) = clad_room("exterior_face", "CLAD")?;
        assert_eq!(build_up(&s, detail)?, [("CLAD".into(), 0.0, 20.0), ("STUD".into(), 20.0, 140.0)]);
        let runs = assembly_lines(s.doc()?, plan)?;
        assert_eq!(runs.len(), 4);
        assert!(runs.iter().all(|r| r.bands == 4 && r.conflict.is_none()), "{runs:?}");
        // Each run's first band lies on one side of the outer rectangle.
        let mut sides: Vec<(f64, f64)> = runs
            .iter()
            .filter_map(|r| r.lines.first())
            .filter(|l| l.layer == "CLAD")
            .map(|l| if l.from.y == l.to.y { (-1.0, r6(l.from.y)) } else { (r6(l.from.x), -1.0) })
            .collect();
        sides.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(sides, [(-1.0, 0.0), (-1.0, 4000.0), (0.0, -1.0), (5000.0, -1.0)]);
        let (ys, _) = bottom_run(&s, plan)?;
        assert_eq!(ys, [(0.0, "CLAD".to_string()), (20.0, "CLAD".to_string()), (20.0, "STUD".to_string()), (160.0, "STUD".to_string())]);
        Ok(())
    }

    #[test]
    fn an_interior_reference_on_its_layer_is_laid_on_the_inside_face() -> R {
        let (s, plan, detail) = clad_room("interior_face", "CLAD")?;
        assert_eq!(build_up(&s, detail)?, [("CLAD".into(), 0.0, 20.0), ("STUD".into(), 20.0, 140.0)]);
        let (ys, conflict) = bottom_run(&s, plan)?;
        let mut ys: Vec<(i64, String)> = ys.into_iter().map(|(y, l)| (y.round() as i64, l)).collect();
        ys.sort();
        assert_eq!(ys, [(0, "STUD".to_string()), (140, "CLAD".to_string()), (140, "STUD".to_string()), (160, "CLAD".to_string())]);
        assert_eq!(conflict, None);
        Ok(())
    }

    #[test]
    fn a_reference_alone_on_its_layer_or_on_a_centre_or_grid_line_stays_a_construction_line() -> R {
        for (kind, on) in [("exterior_face", "REF"), ("interior_face", "REF"), ("structural_centre", "CLAD"), ("grid", "CLAD")] {
            let (s, plan, detail) = clad_room(kind, on)?;
            assert_eq!(build_up(&s, detail)?, [("CLAD".into(), 0.0, 20.0), ("STUD".into(), 20.0, 140.0)], "{kind} on {on}");
            let runs = assembly_lines(s.doc()?, plan)?;
            // The room has no grid line, so a grid detail lays nothing.
            let bands = if kind == "grid" { 0 } else { 3 };
            assert!(runs.len() == 4 && runs.iter().all(|r| r.bands == bands && r.lines.len() == bands), "{kind} on {on}: {runs:?}");
        }
        // On a grid line it is not laid either.
        let (mut s, plan) = grid_room(&[20.0])?;
        let before = assembly_lines(s.doc()?, plan)?;
        let detail = detail_id(&s)?;
        relayer_reference(&mut s, detail, "CLAD")?;
        assert_eq!(assembly_lines(s.doc()?, plan)?, before);
        Ok(())
    }

    #[test]
    fn a_reference_s_layer_is_matched_without_case_and_a_line_drawn_over_it_is_not_doubled() -> R {
        let (mut s, plan, detail) = clad_room("exterior_face", "CLAD")?;
        let r = detail_reference(s.doc()?, detail)?.ok_or("no reference")?;
        let lines = detail_lines(s.doc()?, detail, &r.handles())?;
        let lower: Vec<_> = lines.iter().map(|(a, b, l)| (*a, *b, l.to_lowercase())).collect();
        assert_eq!(drawn_faces(s.doc()?, detail, &r, &lower), [(r.from, r.to, "clad".to_string())]);

        s.execute("editview", &json!({ "viewId": detail.0 }))?;
        s.execute("layer.current", &json!({ "name": "CLAD" }))?;
        line(&mut s, [100.0, 0.0], [900.0, 0.0])?;
        let runs = assembly_lines(s.doc()?, plan)?;
        assert!(runs.iter().all(|r| r.bands == 4), "{runs:?}");
        Ok(())
    }

    #[test]
    fn a_hatch_from_a_drawn_face_to_the_next_line_is_laid_on_each_run() -> R {
        for (on, strips) in [("CLAD", 4), ("REF", 0)] {
            let (mut s, plan, detail) = clad_room("exterior_face", on)?;
            s.execute("editview", &json!({ "viewId": detail.0 }))?;
            let before = all_handles(&s)?;
            s.execute("pline", &json!({ "vertices": [[100, 0], [400, 0], [400, 20], [100, 20]], "closed": true }))?;
            let edge = all_handles(&s)?.into_iter().find(|h| !before.contains(h)).ok_or("no boundary")?;
            s.execute("hatch", &json!({ "handles": [edge.hex()], "pattern": "ANSI31" }))?;
            s.execute("editview", &json!({ "viewId": plan.0 }))?;
            s.execute("assemblyplan", &json!({ "viewId": plan.0, "mitre": true }))?;
            let name = assembly_block_name(plan);
            assert_eq!(block_hatches(&s, &name)?.len(), strips, "{on}");
            if strips > 0 {
                let mut got = bottom_strips(&s, &name)?.concat();
                got.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                assert_eq!(got, [(0.0, 0.0), (20.0, 20.0), (4980.0, 20.0), (5000.0, 0.0)], "on the mitres");
            }
        }
        Ok(())
    }

    #[test]
    fn a_corner_detail_s_arms_on_a_line_s_layer_are_laid_on_the_exterior_faces() -> R {
        let (mut s, plan) = room("exterior_face", true)?;
        let cd = corner_detail(&mut s, plan, "exterior_face", false, (0.0, 0.0))?;
        let before = corner_assembly(s.doc()?, plan)?;
        relayer_reference(&mut s, cd, "CRN-B")?;
        let after = corner_assembly(s.doc()?, plan)?;
        assert_eq!(after.len(), 4);
        for (a, b) in after.iter().zip(&before) {
            assert!(a.skipped.is_none() && a.lines.len() == 4, "{a:?}");
            assert_eq!(a.lines[..2], b.lines[..], "the other lines keep their places");
            for l in &a.lines[2..] {
                let on = |p: f64, q: f64, far: f64| r6(p) == r6(q) && (r6(p) == 0.0 || r6(p) == far);
                assert!(l.layer == "CRN-B" && (on(l.from.x, l.to.x, 5000.0) || on(l.from.y, l.to.y, 4000.0)), "{l:?}");
            }
        }
        let all = corner_xy(&after);
        assert!(all.contains(&(0.0, 1000.0, 0.0, 0.0, "CRN-B".into())), "{all:?}");
        assert!(all.contains(&(0.0, 0.0, 1000.0, 0.0, "CRN-B".into())), "{all:?}");
        Ok(())
    }

    #[test]
    fn a_jamb_and_an_end_detail_s_arms_on_a_line_s_layer_are_laid() -> R {
        let want = [
            (1000.0, 0.0, 2000.0, 0.0, "GYP".to_string()),
            (2000.0, 0.0, 2000.0, 200.0, "GYP".to_string()),
            (3000.0, 0.0, 3000.0, 200.0, "GYP".to_string()),
            (4000.0, 0.0, 3000.0, 0.0, "GYP".to_string()),
        ];
        let (mut s, plan) = window_room(false, true)?;
        let jd = read_document(s.doc()?)?.views.iter().find(|v| v.name() == "JD").ok_or("no JD")?.id();
        assert_eq!(opening_assembly(s.doc()?, plan)?.iter().map(|o| o.lines.len()).sum::<usize>(), 4);
        relayer_reference(&mut s, jd, "GYP")?;
        let jambs: Vec<AssemblyLine> = opening_assembly(s.doc()?, plan)?.into_iter().flat_map(|o| o.lines).collect();
        assert_eq!(jambs.len(), 8, "{jambs:?}");
        let got = line_set(&jambs);
        assert!(want.iter().all(|w| got.contains(w)), "{got:?}");

        let (mut s, plan, jd) = gap_room()?;
        s.execute("detailtag", &json!({ "detailViewId": jd.0, "corner": true, "tip": {"x": 2000, "y": 100}, "bubble": {"x": 1500, "y": -400} }))?;
        relayer_reference(&mut s, jd, "GYP")?;
        let ends: Vec<AssemblyLine> = end_assembly(s.doc()?, plan)?.into_iter().flat_map(|e| e.lines).collect();
        assert_eq!(line_set(&ends), got, "as at a jamb");
        Ok(())
    }
}
