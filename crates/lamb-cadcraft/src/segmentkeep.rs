//! Records that name a line's segment by its number keep it when a command renumbers the segments
//! (LAMB T870, T875).
//!
//! A ceiling plan, an explicit grid name and a height or slope mark each store an entity and a segment
//! index. PEDIT and the vertex grips, FILLET, RESTOREFILLETS, RESTORECHAMFERS, APPLYCORNERS, TRIM, BREAK,
//! JOIN and EXPLODE give the same segment another number or another line. [`kept_segment`] finds it
//! again; [`crate::ceilingplan`] uses it for ceiling plans and [`segment_observer`] for the other two.
//! Links have their own steps ([`crate::revertex`], [`crate::refillet`]), which follow a point.
//!
//! A segment that is gone from a line that is still there takes its grid name or mark with it, which is
//! echoed: the name or mark never passes to another segment. A height mark alone stays when its point,
//! a corner say, is still on the line. Undo brings back both.

use std::sync::Arc;

use cadcraft_doc::{Drawing, Handle};
use cadcraft_engine::Session;
use lamb_core::geometry::Point2;
use lamb_core::geometry::polyline::{ResolvedSegment, closest_point_on_segment, is_arc, point_at_param, resolved_segments};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::Id;

use crate::ceilingplan::{line_of, view_holding};
use crate::maintain::{is_reordered, polyline_of};
use crate::refillet::on_carrier;
use crate::schema::{EXT_KEY, HeightMarkKind, LambDocument, SchemaError, read_document, view_block_name, write_document};

/// Where a segment is once a command has run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Kept {
    /// Under the same number of the same line, or the whole line is gone.
    Same,
    /// Now segment `index` of `entity_id`, the point followed at parameter `t` of it.
    On { entity_id: Id, index: usize, t: f64 },
    /// The line is there without it.
    Lost,
}

/// Whether `piece` lies along `old`, both straight or both on one circle, and shares more than an end with it.
fn lies_on(old: &ResolvedSegment, piece: &ResolvedSegment) -> bool {
    let tol = TOLERANCE.coincidence_mm;
    if !on_carrier(old, piece) {
        return false;
    }
    if is_arc(old.bulge) {
        let middle_on = |a: &ResolvedSegment, b: &ResolvedSegment| closest_point_on_segment(b, point_at_param(a, 0.5)).distance <= tol;
        return middle_on(old, piece) || middle_on(piece, old);
    }
    let len = (old.to.x - old.from.x).hypot(old.to.y - old.from.y);
    closest_point_on_segment(piece, point_at_param(old, 0.5)).distance < len / 2.0 - tol
}

/// Where segment `index` of `id` is once a command has turned `before` into `after`. A line moved or
/// stretched keeps its segments' places. When the command added, removed or re-ordered vertices, or
/// replaced the line (TRIM, BREAK, JOIN, EXPLODE), it is the piece in the same view that lies on the old
/// segment, the nearest to the point at `t` of it. With `by_point`, a segment of the line itself that holds
/// that point will do when no piece lies on the old one.
pub(crate) fn kept_segment(before: &Drawing, after: &Drawing, doc: &LambDocument, (id, index): (Id, usize), t: f64, by_point: bool) -> Kept {
    let (stored, stands) = (before.entity(Handle(id.0)), after.entity(Handle(id.0)));
    if stored.zip(stands).is_some_and(|(b, a)| Arc::ptr_eq(b, a)) {
        return Kept::Same;
    }
    let Some(was) = line_of(before, id) else { return Kept::Same };
    let now = line_of(after, id);
    if now.as_ref().is_some_and(|now| *now == was || (now.segments.len() == was.segments.len() && !is_reordered(&was, now))) {
        return Kept::Same;
    }
    let Some(old) = resolved_segments(&was).into_iter().nth(index) else { return Kept::Same };
    let own: Vec<ResolvedSegment> = now.iter().flat_map(resolved_segments).collect();
    let mut pieces: Vec<(Id, ResolvedSegment)> = own.iter().map(|seg| (id, *seg)).collect();
    if let Some(block) = view_holding(before, doc, id).and_then(|v| after.block(&view_block_name(v.id()))) {
        let edited = block.entities.iter().filter(|e| e.handle.0 != id.0 && before.entity(e.handle).is_none_or(|b| !Arc::ptr_eq(b, e)));
        for e in edited {
            let segments = polyline_of(e).ok().flatten().map(|p| resolved_segments(&p)).unwrap_or_default();
            pieces.extend(segments.into_iter().map(|seg| (Id(e.handle.0), seg)));
        }
    }
    let at: Point2 = point_at_param(&old, t);
    let away = |seg: &ResolvedSegment| closest_point_on_segment(seg, at).distance;
    let nearest = pieces.iter().filter(|(_, seg)| lies_on(&old, seg)).min_by(|a, b| away(&a.1).total_cmp(&away(&b.1))).copied();
    let holding = || own.iter().find(|&seg| by_point && away(seg) <= TOLERANCE.coincidence_mm).map(|seg| (id, *seg));
    match nearest.or_else(holding) {
        Some((entity_id, seg)) => Kept::On { entity_id, index: seg.index, t: closest_point_on_segment(&seg, at).t },
        None if now.is_some() => Kept::Lost,
        None => Kept::Same,
    }
}

/// `after`'s document with its grid names and marks on their own segments, and what to echo. `None` when
/// none of them changed.
fn follow(before: &Drawing, after: &Drawing) -> Result<Option<(LambDocument, Vec<String>)>, SchemaError> {
    // Few drawings have either, and reading the document takes the whole slot.
    let has = |key: &str| after.ext.get(EXT_KEY).is_some_and(|slot| slot.get(key).is_some());
    if !has("gridNames") && !has("heightMarks") {
        return Ok(None);
    }
    let mut doc = read_document(after)?;
    let (mut names, mut marks) = (doc.grid_names.clone(), doc.height_marks.clone());
    let mut said = Vec::new();
    names.retain_mut(|r| match kept_segment(before, after, &doc, (r.entity_id, r.segment_index), 0.5, false) {
        Kept::Same => true,
        Kept::On { entity_id, index, .. } => {
            (r.entity_id, r.segment_index) = (entity_id, index);
            true
        }
        Kept::Lost => {
            said.push(format!("Grid name {} removed: the segment that carried it is gone.", r.name));
            false
        }
    });
    marks.retain_mut(|m| {
        let height = m.kind == HeightMarkKind::Height;
        match kept_segment(before, after, &doc, (m.entity_id, m.segment_index), m.t, height) {
            Kept::Same => true,
            Kept::On { entity_id, index, t } => {
                (m.entity_id, m.segment_index, m.t) = (entity_id, index, t);
                true
            }
            Kept::Lost => {
                said.push(format!("{} mark removed: the segment it was on is gone.", if height { "Height" } else { "Slope" }));
                false
            }
        }
    });
    if names == doc.grid_names && marks == doc.height_marks {
        return Ok(None);
    }
    doc.grid_names = names;
    doc.height_marks = marks;
    Ok(Some((doc, said)))
}

/// The after-command observer: grid names and height marks are on their own segments again when the
/// command that renumbered them ends, in its undo step. It runs before [`crate::maintain::link_observer`]
/// and [`crate::annotations::annotation_observer`], which draws them.
pub(crate) fn segment_observer(s: &mut Session, before: &Arc<Drawing>) {
    let found = match s.doc() {
        Ok(after) => follow(before, after),
        Err(_) => return,
    };
    let written = match found {
        Ok(None) => return,
        Ok(Some((doc, said))) => {
            s.doc_mut().map_err(|e| e.to_string()).and_then(|d| write_document(d, &doc).map_err(|e| e.to_string())).map(|()| said)
        }
        Err(e) => Err(e.to_string()),
    };
    match written {
        Ok(said) => said.into_iter().for_each(|line| s.echo(line)),
        Err(e) => s.echo(format!("LAMB grid names and height marks: {e}")),
    }
}
