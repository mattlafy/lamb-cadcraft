//! RESTOREFILLETS and RESTORECHAMFERS turn corners drawn as real arcs and cuts in the selected
//! polylines back into virtual ones (LAMB T859); APPLYCORNERS does the opposite (LAMB T860). The
//! drawn shape stays as it was.
//!
//! - `restorefillets {handles?}` (`rfillet`): every arc segment that is a fillet of its two
//!   neighbours, whether or not FILLET made it. → `{restored, polylines, skipped, message}`.
//! - `restorechamfers {handles?, distance1, distance2?}` (`rchamfer`): every straight segment
//!   between two straight ones whose set-backs from the sharp corner are the two distances, in
//!   either order. A cut doesn't say it is a corner, so the distances are required.
//! - `applycorners {handles?}` (`acorner`): the virtual corners become the arcs and cuts already
//!   drawn. A tag the geometry doesn't admit draws sharp: its vertex stays and the tag goes. →
//!   `{applied, polylines, skipped, message}`.
//!
//! `handles` absent: the current selection. Skipped and counted: anything that is no polyline, a
//! polyline with width, facing down or in a tilted plane (its tags don't draw in place), objects on
//! locked layers.
//!
//! **The test for one corner** ([`sharp_corner`]): the neighbours' full lines or circles cross at the
//! sharp point, and tagging that point must give the drawn segment back. When two arcs in a row could
//! each be the other's fillet (an S of two tangent arcs), neither is taken: nothing says which one is
//! the corner. Corners between two straight neighbours go first, then the rest, until nothing converts.
//!
//! LAMB links follow through [`crate::refillet`], dimensions on arc segments through CADCraft's
//! associativity pass. A dimension on a vertex is renumbered here ([`follow_vertices`]), or released
//! where it stands when its vertex is gone.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use cadcraft_doc::{AssocSnap, DimAssoc, Drawing, EntityKind, Handle, LwPolyline};
use cadcraft_engine::cmd::curves::is_locked;
use cadcraft_engine::cmd::machines::{SelOutcome, SelectPhase, SelectRun};
use cadcraft_engine::units::parse_distance;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use cadcraft_geom::{PolyVertex, Vec2};
use lamb_core::geometry::fillet::{apparent_curve_intersections, bulge_for_arc, curve_from_edge, resolve_virtual_corner, resolve_virtual_polyline};
use lamb_core::geometry::polyline::{ResolvedSegment, arc_from_bulge, is_arc, resolved_segments, virtual_corner_at, virtual_corner_entries};
use lamb_core::geometry::tolerance::{TOLERANCE, deg_to_rad};
use lamb_core::geometry::{Point2, PolySegment, Polyline2, VirtualCornerEntry};
use serde_json::{Value, json};

use crate::commands::{bad, other};
use crate::convert::{apply_corners, lw_to_polyline, to_polyline};
use crate::corners::{all_entities, has_width};
use crate::entitycmds::handles;
use crate::schema::{EntityData, read_entity_data, set_entity_data};

// ---------------- finding corners ----------------

/// What a command looks for.
#[derive(Clone, Copy)]
enum Find {
    Fillets,
    Chamfers { distance1: f64, distance2: f64 },
}

/// The sharp corner a drawn segment is the fillet or chamfer of.
struct Sharp {
    at: Point2,
    /// The neighbours' bulges once they run on to `at`.
    prev_bulge: f64,
    next_bulge: f64,
    entry: VirtualCornerEntry,
    /// How far the drawn segment's ends are from the ones the tag gives.
    off: f64,
}

fn dist(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Two bulges sweep the same angle, within the shared angle tolerance.
fn same_sweep(a: f64, b: f64) -> bool {
    4.0 * (a.atan() - b.atan()).abs() <= deg_to_rad(TOLERANCE.angle_deg)
}

/// The bulge of `seg`'s own line or circle between two other points of it.
fn bulge_between(seg: &ResolvedSegment, from: Point2, to: Point2) -> f64 {
    arc_from_bulge(seg.from, seg.to, seg.bulge).map_or(0.0, |arc| bulge_for_arc(arc.center, arc.ccw, from, to))
}

/// The corner `cut` replaces if `entry` describes it: where `prev` and `next` meet when they run on,
/// provided the tag there gives `cut` back.
fn sharp_corner(prev: &ResolvedSegment, cut: &ResolvedSegment, next: &ResolvedSegment, entry: VirtualCornerEntry) -> Option<Sharp> {
    let curve = |s: &ResolvedSegment| curve_from_edge(s.from, s.to, s.bulge);
    apparent_curve_intersections(&curve(prev), &curve(next)).into_iter().find_map(|at| {
        let (prev_bulge, next_bulge) = (bulge_between(prev, prev.from, at), bulge_between(next, at, next.to));
        let side = |to, bulge| PolySegment { to, bulge, corner_at_to: None };
        let corner = Polyline2 { start: prev.from, segments: vec![side(at, prev_bulge), side(next.to, next_bulge)], closed: false };
        let r = resolve_virtual_corner(&corner, 1, &entry)?;
        let off = dist(r.trim_p0, cut.from).max(dist(r.trim_p2, cut.to));
        (off <= TOLERANCE.coincidence_mm && same_sweep(r.bulge, cut.bulge)).then_some(Sharp { at, prev_bulge, next_bulge, entry, off })
    })
}

/// The segments before and after segment `k`; `None` at an open polyline's ends.
fn neighbours(poly: &Polyline2, k: usize) -> Option<(usize, usize)> {
    let n = poly.segments.len();
    if n < 3 || k >= n || (!poly.closed && (k == 0 || k + 1 == n)) {
        return None;
    }
    Some(((k + n - 1) % n, (k + 1) % n))
}

/// Segment `k` and its neighbours, if neither end of `k` is a virtual corner already.
fn around<'a>(poly: &Polyline2, segs: &'a [ResolvedSegment], k: usize) -> Option<[&'a ResolvedSegment; 3]> {
    let (p, n) = neighbours(poly, k)?;
    let tagged = |i: usize| poly.segments.get(i).is_some_and(|s| s.corner_at_to.is_some());
    if tagged(p) || tagged(k) {
        return None;
    }
    Some([segs.get(p)?, segs.get(k)?, segs.get(n)?])
}

/// The corner arc segment `k` is the fillet of. A half circle is none: its sides are parallel.
fn fillet_at(poly: &Polyline2, segs: &[ResolvedSegment], k: usize) -> Option<Sharp> {
    let [prev, cut, next] = around(poly, segs, k)?;
    if !is_arc(cut.bulge) || 4.0 * cut.bulge.atan().abs() >= PI - deg_to_rad(TOLERANCE.angle_deg) {
        return None;
    }
    let radius = arc_from_bulge(cut.from, cut.to, cut.bulge)?.radius;
    sharp_corner(prev, cut, next, VirtualCornerEntry::Fillet { radius })
}

/// The corner segment `k` stands for, under `find`; only one between two straight segments when
/// `straight`.
fn corner_at(poly: &Polyline2, segs: &[ResolvedSegment], k: usize, find: Find, straight: bool) -> Option<Sharp> {
    let [prev, cut, next] = around(poly, segs, k)?;
    let curved = is_arc(prev.bulge) || is_arc(next.bulge);
    if straight && curved {
        return None;
    }
    match find {
        Find::Fillets => {
            let found = fillet_at(poly, segs, k)?;
            let rival = |s: &ResolvedSegment| is_arc(s.bulge) && fillet_at(poly, segs, s.index).is_some();
            (!rival(prev) && !rival(next)).then_some(found)
        }
        Find::Chamfers { distance1, distance2 } => {
            if curved || is_arc(cut.bulge) {
                return None;
            }
            [(distance1, distance2), (distance2, distance1)]
                .into_iter()
                .filter_map(|(distance1, distance2)| sharp_corner(prev, cut, next, VirtualCornerEntry::Chamfer { distance1, distance2 }))
                .min_by(|a, b| a.off.total_cmp(&b.off))
        }
    }
}

/// `poly` with segment `k` replaced by the sharp corner `c` and its tag. A corner at either end of a
/// closed polyline's list becomes its first vertex, where the wrap corner is. `None` when a longer
/// neighbour would change how the tag at its other end draws.
fn with_corner(poly: &Polyline2, k: usize, c: &Sharp) -> Option<Polyline2> {
    let (p, n) = neighbours(poly, k)?;
    let count = poly.segments.len();
    let mut out = poly.clone();
    let before = out.segments.get_mut(p)?;
    *before = PolySegment { to: c.at, bulge: c.prev_bulge, corner_at_to: Some(c.entry) };
    out.segments.get_mut(n)?.bulge = c.next_bulge;
    out.segments.remove(k);
    if k == 0 || k + 1 == count {
        out.start = c.at;
    }
    let renumbered = |i: usize| if i > k { i - 1 } else { i };
    let end = |i: usize, len: usize| if poly.closed { (i + 1) % len } else { i + 1 };
    let draws_alike = |was: usize, now: usize| {
        let Some(entry) = virtual_corner_at(poly, was) else { return true };
        match (resolve_virtual_corner(poly, was, &entry), resolve_virtual_corner(&out, now, &entry)) {
            (Some(a), Some(b)) => {
                dist(a.trim_p0, b.trim_p0).max(dist(a.trim_p2, b.trim_p2)) <= TOLERANCE.coincidence_mm && same_sweep(a.bulge, b.bulge)
            }
            (None, None) => true,
            _ => false,
        }
    };
    (draws_alike(p, renumbered(p)) && draws_alike(end(n, count), end(renumbered(n), count - 1))).then_some(out)
}

/// Turns every corner `find` accepts into a virtual one; returns how many.
fn restore(poly: &mut Polyline2, find: Find) -> usize {
    let mut restored = 0;
    loop {
        let before = restored;
        for straight in [true, false] {
            let mut segs = resolved_segments(poly);
            let mut k = 0;
            while k < segs.len() {
                match corner_at(poly, &segs, k, find, straight).and_then(|c| with_corner(poly, k, &c)) {
                    Some(next) => {
                        *poly = next;
                        segs = resolved_segments(poly);
                        restored += 1;
                    }
                    None => k += 1,
                }
            }
        }
        if restored == before {
            return restored;
        }
    }
}

// ---------------- the drawing ----------------

/// One selected polyline the commands can work on.
struct Target {
    handle: Handle,
    stored: LwPolyline,
    poly: Polyline2,
    data: EntityData,
}

/// `h` as a [`Target`], its tags on `poly`; `None` for an object to skip.
fn target(s: &Session, h: Handle) -> Option<Target> {
    let e = s.doc().ok()?.entity(h)?;
    let EntityKind::LwPolyline(stored) = &e.kind else { return None };
    if has_width(e) || e.common.extrusion.z < 0.0 || is_locked(s, h) || to_polyline(e).is_err() {
        return None;
    }
    let data = read_entity_data(&e.common).ok()?;
    let mut poly = lw_to_polyline(stored, false, &mut Vec::new())?;
    apply_corners(&mut poly, &data.corners);
    Some(Target { handle: h, stored: stored.clone(), poly, data })
}

/// `poly` as `stored`'s new vertices, everything else of `stored` kept.
fn to_stored(poly: &Polyline2, stored: &LwPolyline) -> LwPolyline {
    let vertex = |p: Point2| PolyVertex::new(Vec2::new(p.x, p.y));
    let mut vertices = vec![vertex(poly.start)];
    for s in &poly.segments {
        if let Some(from) = vertices.last_mut() {
            from.bulge = s.bulge;
        }
        vertices.push(vertex(s.to));
    }
    if poly.closed {
        // The closing segment is implicit; its end repeats the first vertex.
        vertices.pop();
    } else if let (Some(end), Some(was)) = (vertices.last_mut(), stored.vertices.last()) {
        // Nothing draws it, but the last vertex may carry one.
        end.bulge = was.bulge;
    }
    LwPolyline { vertices, ..stored.clone() }
}

/// A polyline's new vertices and data.
struct Edit {
    was: LwPolyline,
    now: LwPolyline,
    data: EntityData,
}

/// Writes the edits; an empty list leaves the drawing alone, so it records no undo step.
fn write(s: &mut Session, edits: HashMap<Handle, Edit>) -> Result<()> {
    if edits.is_empty() {
        return Ok(());
    }
    // Nothing moves, so no linked line may travel: with a segment gone, the link maintenance would
    // compare a side with another one of the same number.
    s.set_travel(Vec::new());
    let d = s.doc_mut()?;
    for (h, edit) in &edits {
        let mut res = Ok(());
        d.modify_entity(*h, |e| {
            e.kind = EntityKind::LwPolyline(edit.now.clone());
            res = set_entity_data(&mut e.common, &edit.data);
        })
        .map_err(other)?;
        res.map_err(other)?;
    }
    follow_vertices(d, &edits)
}

/// Where a dimension's attachment to a vertex of an edited polyline goes: the vertex now at its
/// place, or nowhere. An attachment to an arc segment is CADCraft's to follow.
fn follow_vertex(a: &DimAssoc, edit: &Edit) -> Option<DimAssoc> {
    let index = match &a.snap {
        AssocSnap::Vertex { index } => *index,
        AssocSnap::Start => 0,
        AssocSnap::End => edit.was.vertices.len().checked_sub(1)?,
        _ => return Some(a.clone()),
    };
    let at = edit.was.vertices.get(index)?.p;
    let same = edit.now.vertices.iter().enumerate().filter(|(_, v)| v.p.near(at, 1e-6)).map(|(i, _)| i);
    let index = same.min_by_key(|i| i.abs_diff(index))?;
    Some(DimAssoc { snap: AssocSnap::Vertex { index }, ..a.clone() })
}

/// Keeps every dimension attached to a vertex of an edited polyline on that vertex, whatever its
/// number is now. Left alone, its old number would name another vertex and the dimension would jump
/// there. One outside the working set of a reference being edited in place is not written.
fn follow_vertices(d: &mut Drawing, edits: &HashMap<Handle, Edit>) -> Result<()> {
    let mut changes: Vec<(Handle, Vec<DimAssoc>)> = Vec::new();
    for e in all_entities(d) {
        let EntityKind::Dimension(dm) = &e.kind else { continue };
        if d.refedit.as_ref().is_some_and(|r| !r.is_working(e.handle)) {
            continue;
        }
        let follow = |a: &DimAssoc| match edits.get(&a.handle) {
            Some(edit) if edit.was != edit.now => follow_vertex(a, edit),
            _ => Some(a.clone()),
        };
        let assoc: Vec<DimAssoc> = dm.assoc.iter().filter_map(follow).collect();
        if assoc != dm.assoc {
            changes.push((e.handle, assoc));
        }
    }
    for (h, assoc) in changes {
        d.modify_entity(h, |e| {
            if let EntityKind::Dimension(dm) = &mut e.kind {
                dm.assoc = assoc;
            }
        })
        .map_err(other)?;
    }
    Ok(())
}

// ---------------- the commands ----------------

/// "1 fillet", "4 fillets".
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Runs `change` on every selected polyline: it returns how many corners it changed and the new
/// vertices, or `None`. Gives (corners, polylines, objects skipped).
fn edit_selected(s: &mut Session, cmd: &str, p: &Value, change: impl Fn(&mut Target) -> Option<(usize, Polyline2)>) -> Result<(usize, usize, usize)> {
    let mut seen = HashSet::new();
    let (mut corners, mut skipped, mut edits) = (0, 0, HashMap::new());
    for h in handles(cmd, s, p)? {
        if !seen.insert(h) {
            continue;
        }
        let Some(mut t) = target(s, h) else {
            skipped += 1;
            continue;
        };
        if let Some((n, poly)) = change(&mut t) {
            corners += n;
            edits.insert(t.handle, Edit { now: to_stored(&poly, &t.stored), was: t.stored, data: t.data });
        }
    }
    let polylines = edits.len();
    write(s, edits)?;
    Ok((corners, polylines, skipped))
}

fn with_skipped(message: String, skipped: usize) -> String {
    if skipped == 0 { message } else { format!("{message} {} skipped.", count(skipped, "object")) }
}

fn restore_selected(s: &mut Session, cmd: &str, p: &Value, find: Find) -> Result<Value> {
    let (restored, polylines, skipped) = edit_selected(s, cmd, p, |t| {
        let n = restore(&mut t.poly, find);
        t.data.corners = virtual_corner_entries(&t.poly);
        (n > 0).then(|| (n, t.poly.clone()))
    })?;
    let what = if matches!(find, Find::Fillets) { "fillet" } else { "chamfer" };
    let message = if restored == 0 {
        format!("No {what}s found in the selection.")
    } else {
        format!("{} restored in {}.", count(restored, what), count(polylines, "polyline"))
    };
    Ok(json!({ "restored": restored, "polylines": polylines, "skipped": skipped, "message": with_skipped(message, skipped) }))
}

/// RESTOREFILLETS.
pub(crate) fn restorefillets(s: &mut Session, p: &Value) -> Result<Value> {
    restore_selected(s, "restorefillets", p, Find::Fillets)
}

/// RESTORECHAMFERS.
pub(crate) fn restorechamfers(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "restorechamfers";
    let positive = |key: &str, v: &Value| {
        v.as_f64().filter(|d| d.is_finite() && *d > 0.0).ok_or_else(|| bad(CMD, &format!("`{key}` must be a positive distance")))
    };
    let distance1 = positive("distance1", p.get("distance1").unwrap_or(&Value::Null))?;
    let distance2 = match p.get("distance2") {
        None | Some(Value::Null) => distance1,
        Some(v) => positive("distance2", v)?,
    };
    restore_selected(s, CMD, p, Find::Chamfers { distance1, distance2 })
}

/// APPLYCORNERS.
pub(crate) fn applycorners(s: &mut Session, p: &Value) -> Result<Value> {
    let (applied, polylines, skipped) = edit_selected(s, "applycorners", p, |t| {
        let tags = std::mem::take(&mut t.data.corners);
        (!tags.is_empty()).then(|| (tags.len(), resolve_virtual_polyline(&t.poly)))
    })?;
    let message = if applied == 0 {
        "No virtual corners in the selection.".to_owned()
    } else {
        format!("{} applied in {}.", count(applied, "corner"), count(polylines, "polyline"))
    };
    Ok(json!({ "applied": applied, "polylines": polylines, "skipped": skipped, "message": with_skipped(message, skipped) }))
}

// ---------------- interactive ----------------

pub(crate) fn restorefillets_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(SelectRun::new("restorefillets", "RESTOREFILLETS")))
}

pub(crate) fn applycorners_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(SelectRun::new("applycorners", "APPLYCORNERS")))
}

/// RESTORECHAMFERS: select objects, then the two distances.
#[derive(Default)]
struct RestoreChamfers {
    sel: SelectPhase,
    picked: Option<Vec<Handle>>,
    /// The objects were picked at the prompt, so they don't stay selected afterwards.
    prompted: bool,
    first: Option<f64>,
}

impl Interactive for RestoreChamfers {
    fn name(&self) -> &'static str {
        "RESTORECHAMFERS"
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        self.sel = SelectPhase::begin(s);
        if self.sel.done {
            self.picked = Some(self.sel.picked.clone());
        }
        Ok(Step::Continue)
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match (&self.picked, self.first) {
            (None, _) => self.sel.prompt(),
            (Some(_), None) => Prompt::new("Specify first chamfer distance", Accept::NUMBER),
            (Some(_), Some(d)) => Prompt::new("Specify second chamfer distance", Accept::NUMBER).default(d.to_string()),
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(picked) = &self.picked else {
            return Ok(match self.sel.feed(s, &i)? {
                SelOutcome::More => Step::Continue,
                SelOutcome::Empty => Step::Done,
                SelOutcome::Done(hs) => {
                    self.picked = Some(hs);
                    self.prompted = true;
                    Step::Continue
                }
            });
        };
        let typed = match i {
            // Enter takes the default; the first distance has none.
            Input::Enter if self.first.is_none() => return Ok(Step::Cancel),
            Input::Enter => self.first,
            Input::Text(t) | Input::Keyword(t) => parse_distance(&t).filter(|v| v.is_finite() && *v > 0.0),
            _ => return Ok(Step::Continue),
        };
        let Some(distance) = typed else {
            s.echo("Requires a positive distance.");
            return Ok(Step::Continue);
        };
        let Some(first) = self.first else {
            self.first = Some(distance);
            return Ok(Step::Continue);
        };
        let hs: Vec<String> = picked.iter().map(|h| h.hex()).collect();
        let r = restorechamfers(s, &json!({ "handles": hs, "distance1": first, "distance2": distance }))?;
        if let Some(m) = r.get("message").and_then(Value::as_str) {
            s.echo(m.to_owned());
        }
        if self.prompted {
            s.set_selection(Vec::new());
        }
        Ok(Step::Done)
    }
}

pub(crate) fn restorechamfers_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(RestoreChamfers::default()))
}

#[cfg(test)]
mod tests {
    //! Driven through the typed commands with the observers installed. The registries are
    //! process-global: every test calls [`crate::commands::install_app`] first, which registers once.
    use cadcraft_doc::{Common, Entity, Space};
    use cadcraft_render::{Options, build};
    use lamb_core::geometry::polyline::CornerEntry;

    use super::*;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type Res<T> = std::result::Result<T, Box<dyn std::error::Error>>;

    /// tan(90° / 4): the bulge of a quarter circle.
    const Q: f64 = std::f64::consts::SQRT_2 - 1.0;

    fn session() -> Res<Session> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        Ok(s)
    }

    /// A polyline of (x, y, bulge) vertices with `corners` tagged, in its own undo step.
    fn draw(s: &mut Session, vs: &[(f64, f64, f64)], closed: bool, corners: &[CornerEntry]) -> Res<Handle> {
        let points: Vec<[f64; 2]> = vs.iter().map(|v| [v.0, v.1]).collect();
        let r = s.execute("pline", &json!({ "vertices": points, "closed": closed }))?;
        let h = Handle::parse_hex(r["handle"].as_str().ok_or("no handle")?).ok_or("bad handle")?;
        let mut res = Ok(());
        s.doc_mut()?.modify_entity(h, |e| {
            if let EntityKind::LwPolyline(pl) = &mut e.kind {
                for (v, given) in pl.vertices.iter_mut().zip(vs) {
                    v.bulge = given.2;
                }
            }
            res = set_entity_data(&mut e.common, &EntityData { corners: corners.to_vec(), ..EntityData::default() });
        })?;
        res?;
        Ok(h)
    }

    fn entity(s: &Session, h: Handle) -> Res<Entity> {
        Ok((**s.doc()?.entity(h).ok_or("no entity")?).clone())
    }

    fn stored(s: &Session, h: Handle) -> Res<LwPolyline> {
        match entity(s, h)?.kind {
            EntityKind::LwPolyline(p) => Ok(p),
            _ => Err("not a polyline".into()),
        }
    }

    /// The tags, by vertex.
    fn tags(s: &Session, h: Handle) -> Res<Vec<CornerEntry>> {
        let mut c = read_entity_data(&entity(s, h)?.common)?.corners;
        c.sort_by_key(|c| c.corner_index);
        Ok(c)
    }

    fn fillet(corner_index: usize, radius: f64) -> CornerEntry {
        CornerEntry { corner_index, entry: VirtualCornerEntry::Fillet { radius } }
    }

    fn chamfer(corner_index: usize, distance1: f64, distance2: f64) -> CornerEntry {
        CornerEntry { corner_index, entry: VirtualCornerEntry::Chamfer { distance1, distance2 } }
    }

    fn assert_vertices(s: &Session, h: Handle, want: &[(f64, f64, f64)]) -> R {
        let got: Vec<(f64, f64, f64)> = stored(s, h)?.vertices.iter().map(|v| (v.p.x, v.p.y, v.bulge)).collect();
        let alike = |a: &(f64, f64, f64), b: &(f64, f64, f64)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-9;
        assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| alike(a, b)), "{got:?}, want {want:?}");
        Ok(())
    }

    fn assert_tags(s: &Session, h: Handle, want: &[CornerEntry]) -> R {
        let got = tags(s, h)?;
        let alike = |a: &CornerEntry, b: &CornerEntry| {
            a.corner_index == b.corner_index
                && match (a.entry, b.entry) {
                    (VirtualCornerEntry::Fillet { radius: x }, VirtualCornerEntry::Fillet { radius: y }) => (x - y).abs() < 1e-6,
                    (x, y) => x == y,
                }
        };
        assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| alike(a, b)), "{got:?}, want {want:?}");
        Ok(())
    }

    /// The points the canvas paints for `h`.
    fn painted(s: &Session, h: Handle) -> Res<Vec<Vec2>> {
        let list = build(s.doc()?, &Space::Model, &Options::default());
        Ok(list.prims.iter().filter(|p| p.handle == h).flat_map(|p| list.points(p).to_vec()).collect())
    }

    fn assert_painted_alike(a: &[Vec2], b: &[Vec2]) {
        assert!(!a.is_empty() && a.len() == b.len() && a.iter().zip(b).all(|(p, q)| p.near(*q, 1e-6)), "{a:?}\n{b:?}");
    }

    /// A 200 x 100 rectangle with real fillets of 10, 20, 5 and 15, the last one at the origin
    /// and drawn by the closing segment.
    const ROUNDED: [(f64, f64, f64); 8] = [
        (15.0, 0.0, 0.0),
        (190.0, 0.0, Q),
        (200.0, 10.0, 0.0),
        (200.0, 80.0, Q),
        (180.0, 100.0, 0.0),
        (5.0, 100.0, Q),
        (0.0, 95.0, 0.0),
        (0.0, 15.0, Q),
    ];
    const SHARP: [(f64, f64, f64); 4] = [(0.0, 0.0, 0.0), (200.0, 0.0, 0.0), (200.0, 100.0, 0.0), (0.0, 100.0, 0.0)];

    fn rounded_tags() -> [CornerEntry; 4] {
        [fillet(0, 15.0), fillet(1, 10.0), fillet(2, 20.0), fillet(3, 5.0)]
    }

    #[test]
    fn four_real_fillets_become_virtual_draw_alike_and_undo_in_one_step() -> R {
        let mut s = session()?;
        let h = draw(&mut s, &ROUNDED, true, &[])?;
        let (before, drawn) = (entity(&s, h)?, painted(&s, h)?);
        let r = s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_eq!(r, json!({ "restored": 4, "polylines": 1, "skipped": 0, "message": "4 fillets restored in 1 polyline." }));
        assert_vertices(&s, h, &SHARP)?;
        assert_tags(&s, h, &rounded_tags())?;
        assert_painted_alike(&drawn, &painted(&s, h)?);
        s.undo()?;
        assert_eq!(entity(&s, h)?, before);
        Ok(())
    }

    #[test]
    fn a_first_segment_that_is_a_fillet_becomes_the_wrap_corner() -> R {
        let mut s = session()?;
        let mut turned = ROUNDED;
        turned.rotate_right(1);
        let h = draw(&mut s, &turned, true, &[])?;
        s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_vertices(&s, h, &SHARP)?;
        assert_tags(&s, h, &rounded_tags())
    }

    #[test]
    fn an_open_polyline_keeps_its_ends_and_an_earlier_tag_its_vertex() -> R {
        let mut s = session()?;
        // The tag is on (100, 100): vertex 3 before, vertex 2 after.
        let vs = [(0.0, 0.0, 0.0), (90.0, 0.0, Q), (100.0, 10.0, 0.0), (100.0, 100.0, 0.0), (0.0, 100.0, 0.0)];
        let h = draw(&mut s, &vs, false, &[fillet(3, 7.0)])?;
        let drawn = painted(&s, h)?;
        s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_vertices(&s, h, &[(0.0, 0.0, 0.0), (100.0, 0.0, 0.0), (100.0, 100.0, 0.0), (0.0, 100.0, 0.0)])?;
        assert_tags(&s, h, &[fillet(1, 10.0), fillet(2, 7.0)])?;
        assert_painted_alike(&drawn, &painted(&s, h)?);
        // An arc at an open end has only one neighbour.
        let end = draw(&mut s, &[(0.0, 0.0, 0.0), (0.0, 50.0, 0.0), (90.0, 50.0, Q), (100.0, 60.0, 0.0)], false, &[])?;
        let r = s.execute("restorefillets", &json!({ "handles": [end.hex()] }))?;
        assert_eq!(r["message"], "No fillets found in the selection.");
        Ok(())
    }

    /// A line along y = 0 meets a circle of radius 50 about the origin at (-50, 0). The fillet of
    /// radius 10 has its centre 10 above the line and 60 from the origin: (-√3500, 10).
    #[test]
    fn a_curved_neighbour_runs_on_to_the_corner() -> R {
        let mut s = session()?;
        let cx = -(3500f64.sqrt());
        // The fillet turns from straight down to straight at the origin; what is left of the big
        // arc turns through the same angle, the other way.
        let sweep = std::f64::consts::FRAC_PI_2 - (10.0 / 60f64).asin();
        let b = (sweep / 4.0).tan();
        let vs = [(-150.0, 0.0, 0.0), (cx, 0.0, b), (cx * 50.0 / 60.0, 500.0 / 60.0, -b), (0.0, 50.0, 0.0), (0.0, 150.0, 0.0)];
        let h = draw(&mut s, &vs, false, &[])?;
        let r = s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_eq!(r["restored"], 1);
        assert_vertices(&s, h, &[(-150.0, 0.0, 0.0), (-50.0, 0.0, -Q), (0.0, 50.0, 0.0), (0.0, 150.0, 0.0)])?;
        assert_tags(&s, h, &[fillet(1, 10.0)])
    }

    #[test]
    fn arcs_that_are_no_fillets_are_left_alone() -> R {
        let mut s = session()?;
        // Not tangent: a flatter arc across the corner.
        let flat = draw(&mut s, &[(0.0, 0.0, 0.0), (90.0, 0.0, 0.2), (100.0, 10.0, 0.0), (100.0, 100.0, 0.0)], false, &[])?;
        // Half circles between parallel sides.
        let slot = draw(&mut s, &[(0.0, 0.0, 0.0), (100.0, 0.0, 1.0), (100.0, 40.0, 0.0), (0.0, 40.0, 1.0)], true, &[])?;
        // An S: 45° left about (100, 10), then 45° right, both of radius 10.
        let (c, b) = (10.0 * std::f64::consts::FRAC_1_SQRT_2, (PI / 16.0).tan());
        let es = [(0.0, 0.0, 0.0), (100.0, 0.0, b), (100.0 + c, 10.0 - c, -b), (100.0 + 2.0 * c, 20.0 - 2.0 * c, 0.0), (300.0, 20.0 - 2.0 * c, 0.0)];
        let es = draw(&mut s, &es, false, &[])?;
        let hs = [flat, slot, es];
        let before: Vec<Entity> = hs.iter().map(|h| entity(&s, *h)).collect::<Res<_>>()?;
        let r = s.execute("restorefillets", &json!({ "handles": hs.map(|h| h.hex()) }))?;
        assert_eq!((&r["restored"], &r["skipped"]), (&json!(0), &json!(0)));
        for (h, was) in hs.iter().zip(&before) {
            assert_eq!(&entity(&s, *h)?, was);
        }
        Ok(())
    }

    /// Cuts of 50/75 and 75/50 (set-backs before and after the corner), one of 50/50.
    const CUT: [(f64, f64, f64); 7] =
        [(0.0, 0.0, 0.0), (350.0, 0.0, 0.0), (400.0, 75.0, 0.0), (400.0, 225.0, 0.0), (350.0, 300.0, 0.0), (50.0, 300.0, 0.0), (0.0, 250.0, 0.0)];

    #[test]
    fn restorechamfers_takes_only_the_given_distances_in_either_order() -> R {
        let mut s = session()?;
        let h = draw(&mut s, &CUT, true, &[])?;
        let wall = draw(&mut s, &[(0.0, 500.0, 0.0), (1000.0, 500.0, 0.0), (1500.0, 1300.0, 0.0), (1500.0, 3000.0, 0.0)], false, &[])?;
        let (drawn, before) = (painted(&s, h)?, entity(&s, wall)?);
        let r = s.execute("restorechamfers", &json!({ "handles": [h.hex(), wall.hex()], "distance1": 50, "distance2": 75 }))?;
        assert_eq!(r, json!({ "restored": 2, "polylines": 1, "skipped": 0, "message": "2 chamfers restored in 1 polyline." }));
        assert_vertices(&s, h, &[(0.0, 0.0, 0.0), (400.0, 0.0, 0.0), (400.0, 300.0, 0.0), (50.0, 300.0, 0.0), (0.0, 250.0, 0.0)])?;
        assert_tags(&s, h, &[chamfer(1, 50.0, 75.0), chamfer(2, 75.0, 50.0)])?;
        assert_painted_alike(&drawn, &painted(&s, h)?);
        assert_eq!(entity(&s, wall)?, before);
        // The second distance is the first one when it isn't given.
        s.execute("restorechamfers", &json!({ "handles": [h.hex()], "distance1": 50 }))?;
        assert_tags(&s, h, &[chamfer(1, 50.0, 75.0), chamfer(2, 75.0, 50.0), chamfer(3, 50.0, 50.0)])?;
        for bad in [json!({}), json!({ "distance1": 0 }), json!({ "distance1": 50, "distance2": -1 })] {
            assert!(s.execute("restorechamfers", &bad).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn others_are_skipped_and_nothing_found_leaves_no_undo_step() -> R {
        let mut s = session()?;
        let line = s.execute("line", &json!({ "points": [[0, 0], [10, 0]] }))?["handles"][0].as_str().ok_or("no line")?.to_owned();
        let wide = draw(&mut s, &ROUNDED, true, &[])?;
        s.doc_mut()?.modify_entity(wide, |e| {
            if let EntityKind::LwPolyline(p) = &mut e.kind {
                p.const_width = 2.0;
            }
        })?;
        let locked = draw(&mut s, &ROUNDED, true, &[fillet(3, 1.0)])?;
        let d = s.doc_mut()?;
        d.ensure_layer("SHUT");
        d.modify_entity(locked, |e| e.common.layer = "SHUT".into())?;
        d.layer_mut("SHUT").ok_or("no layer")?.locked = true;
        let last = draw(&mut s, &SHARP, true, &[])?;
        let hs = json!({ "handles": [line, wide.hex(), locked.hex(), last.hex()], "distance1": 50 });
        for (cmd, message) in [
            ("restorefillets", "No fillets found in the selection. 3 objects skipped."),
            ("restorechamfers", "No chamfers found in the selection. 3 objects skipped."),
            ("applycorners", "No virtual corners in the selection. 3 objects skipped."),
        ] {
            let before = s.doc()?.entity_count();
            assert_eq!(s.execute(cmd, &hs)?["message"], message);
            assert_eq!(s.doc()?.entity_count(), before);
        }
        s.undo()?;
        assert!(s.doc()?.entity(last).is_none(), "undo takes back the drawing of the last polyline");
        Ok(())
    }

    #[test]
    fn applycorners_makes_three_fillets_and_a_chamfer_real() -> R {
        let mut s = session()?;
        // The wrap corner's arc is the closing segment, so the polyline starts at its far end.
        let h = draw(&mut s, &SHARP, true, &[fillet(0, 15.0), fillet(1, 10.0), chamfer(2, 20.0, 30.0), fillet(3, 5.0)])?;
        let plain = draw(&mut s, &SHARP, true, &[])?;
        s.doc_mut()?.modify_entity(h, |e| {
            if let EntityKind::LwPolyline(p) = &mut e.kind {
                p.elevation = 7.0;
                p.plinegen = true;
            }
        })?;
        let (before, drawn, untouched) = (entity(&s, h)?, painted(&s, h)?, entity(&s, plain)?);
        let r = s.execute("applycorners", &json!({ "handles": [h.hex(), plain.hex()] }))?;
        assert_eq!(r, json!({ "applied": 4, "polylines": 1, "skipped": 0, "message": "4 corners applied in 1 polyline." }));
        let mut want = ROUNDED;
        want[3] = (200.0, 80.0, 0.0);
        want[4] = (170.0, 100.0, 0.0);
        assert_vertices(&s, h, &want)?;
        assert_tags(&s, h, &[])?;
        let now = stored(&s, h)?;
        assert_eq!((now.elevation, now.plinegen, now.closed), (7.0, true, true));
        assert_painted_alike(&drawn, &painted(&s, h)?);
        assert_eq!(entity(&s, plain)?, untouched);
        s.undo()?;
        assert_eq!(entity(&s, h)?, before, "one undo brings back the vertices and the tags");
        Ok(())
    }

    #[test]
    fn applycorners_drops_a_tag_the_geometry_does_not_admit() -> R {
        let mut s = session()?;
        let vs = [(0.0, 0.0, 0.0), (100.0, 0.0, 0.0), (100.0, 80.0, 0.0)];
        let h = draw(&mut s, &vs, false, &[fillet(1, 200.0)])?;
        assert_eq!(s.execute("applycorners", &json!({ "handles": [h.hex()] }))?["message"], "1 corner applied in 1 polyline.");
        assert_vertices(&s, h, &vs)?;
        assert_tags(&s, h, &[])
    }

    #[test]
    fn restore_and_apply_undo_each_other() -> R {
        let mut s = session()?;
        let real = draw(&mut s, &ROUNDED, true, &[])?;
        let tagged = draw(&mut s, &SHARP, true, &rounded_tags())?;
        for cmd in ["restorefillets", "applycorners"] {
            s.execute(cmd, &json!({ "handles": [real.hex()] }))?;
        }
        assert_vertices(&s, real, &ROUNDED)?;
        assert_tags(&s, real, &[])?;
        for cmd in ["applycorners", "restorefillets"] {
            s.execute(cmd, &json!({ "handles": [tagged.hex()] }))?;
        }
        assert_vertices(&s, tagged, &SHARP)?;
        assert_tags(&s, tagged, &rounded_tags())
    }

    fn dimension(s: &mut Session, p1: [f64; 2], p2: [f64; 2], at: [f64; 2]) -> Res<Handle> {
        let r = s.execute("dimlinear", &json!({ "p1": p1, "p2": p2, "at": at }))?;
        Ok(Handle::parse_hex(r["handle"].as_str().ok_or("no dimension")?).ok_or("bad handle")?)
    }

    /// The dimension's points and the vertices they are attached to.
    fn attached(s: &Session, h: Handle) -> Res<([Vec2; 2], Vec<(String, usize)>)> {
        let e = entity(s, h)?;
        let EntityKind::Dimension(dm) = &e.kind else { return Err("not a dimension".into()) };
        let vertex = |a: &DimAssoc| match a.snap {
            AssocSnap::Vertex { index } => Some((a.point.clone(), index)),
            _ => None,
        };
        Ok(([dm.p13.xy(), dm.p14.xy()], dm.assoc.iter().filter_map(vertex).collect()))
    }

    #[test]
    fn dimensions_stay_on_their_vertices_and_are_released_from_lost_ones() -> R {
        let mut s = session()?;
        let vs = [(0.0, 0.0, 0.0), (90.0, 0.0, Q), (100.0, 10.0, 0.0), (100.0, 100.0, 0.0), (0.0, 100.0, 0.0)];
        let h = draw(&mut s, &vs, false, &[])?;
        let far = dimension(&mut s, [100.0, 100.0], [0.0, 100.0], [50.0, 120.0])?;
        let near = dimension(&mut s, [0.0, 0.0], [90.0, 0.0], [45.0, -20.0])?;
        let on = |a: usize, b: usize| vec![("p13".to_owned(), a), ("p14".to_owned(), b)];
        let (far_at, near_at) = (attached(&s, far)?, attached(&s, near)?);
        assert_eq!((&far_at.1, &near_at.1), (&on(3, 4), &on(0, 1)));
        s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_eq!(attached(&s, far)?, (far_at.0, on(2, 3)));
        assert_eq!(attached(&s, near)?, (near_at.0, vec![("p13".to_owned(), 0)]), "the arc's end is no vertex now");
        s.execute("applycorners", &json!({ "handles": [h.hex()] }))?;
        assert_eq!(attached(&s, far)?, far_at);
        Ok(())
    }

    fn asked(s: &Session) -> Option<String> {
        s.current_prompt().map(|p| p.display())
    }

    #[test]
    fn the_prompts_select_and_ask_for_the_chamfer_distances() -> R {
        let mut s = session()?;
        let h = draw(&mut s, &ROUNDED, true, &[])?;
        s.start("rfillet")?;
        assert_eq!(asked(&s).as_deref(), Some("Select objects:"));
        s.input(Input::Pick(vec![h]))?;
        s.input(Input::Enter)?;
        assert!(s.running.is_none());
        assert_eq!(tags(&s, h)?.len(), 4);
        assert!(s.log.iter().any(|l| l == "4 fillets restored in 1 polyline."), "{:?}", s.log);
        s.start("acorner")?;
        s.input(Input::Pick(vec![h]))?;
        s.input(Input::Enter)?;
        assert_tags(&s, h, &[])?;
        assert!(s.log.iter().any(|l| l == "4 corners applied in 1 polyline."), "{:?}", s.log);

        let cut = draw(&mut s, &CUT, true, &[])?;
        s.start("rchamfer")?;
        s.input(Input::Pick(vec![cut]))?;
        s.input(Input::Enter)?;
        assert_eq!(asked(&s).as_deref(), Some("Specify first chamfer distance:"));
        s.input(Input::Text("0".into()))?;
        assert_eq!(asked(&s).as_deref(), Some("Specify first chamfer distance:"), "a distance is positive");
        s.input(Input::Text("50".into()))?;
        assert_eq!(asked(&s).as_deref(), Some("Specify second chamfer distance <50>:"));
        s.input(Input::Text("75".into()))?;
        assert!(s.running.is_none());
        assert_eq!(tags(&s, cut)?.len(), 2);
        assert!(s.log.iter().any(|l| l == "2 chamfers restored in 1 polyline."), "{:?}", s.log);
        s.undo()?;
        assert_vertices(&s, cut, &CUT)?;

        // With objects already selected it asks only for the distances; Enter takes the first again.
        s.set_selection(vec![cut]);
        s.start("restorechamfers")?;
        s.input(Input::Text("50".into()))?;
        s.input(Input::Enter)?;
        assert_tags(&s, cut, &[chamfer(5, 50.0, 50.0)])
    }

    #[test]
    fn a_polyline_facing_down_is_skipped() -> R {
        let mut s = session()?;
        let kind = EntityKind::LwPolyline(LwPolyline {
            vertices: ROUNDED.iter().map(|&(x, y, bulge)| PolyVertex { bulge, ..PolyVertex::new(Vec2::new(x, y)) }).collect(),
            closed: true,
            const_width: 0.0,
            elevation: 0.0,
            plinegen: false,
        });
        let common = Common { extrusion: cadcraft_geom::Vec3::new(0.0, 0.0, -1.0), ..Common::default() };
        let h = s.doc_mut()?.add(&Space::Model, common, kind)?;
        for cmd in ["restorefillets", "applycorners"] {
            assert_eq!(s.execute(cmd, &json!({ "handles": [h.hex()] }))?["skipped"], 1);
        }
        assert_vertices(&s, h, &ROUNDED)
    }

    /// `dxf` with every polyline moved by 1000 in X, its LAMB data left as it was: what a program
    /// that doesn't know the data does.
    fn moved_elsewhere(dxf: &str) -> Res<String> {
        let lines: Vec<&str> = dxf.lines().collect();
        let (mut out, mut in_polyline) = (String::new(), false);
        for pair in lines.chunks(2) {
            let [code, value] = pair else { return Err("a group code without a value".into()) };
            if code.trim() == "0" {
                in_polyline = value.trim() == "LWPOLYLINE";
            }
            let moved = if in_polyline && code.trim() == "10" { (value.trim().parse::<f64>()? + 1000.0).to_string() } else { (*value).to_owned() };
            out.push_str(&format!("{code}\n{moved}\n"));
        }
        Ok(out)
    }

    #[test]
    fn restorefillets_repairs_a_file_changed_elsewhere() -> R {
        let mut s = session()?;
        let h = draw(&mut s, &SHARP, true, &rounded_tags())?;
        let d = cadcraft_io::read_dxf(moved_elsewhere(&cadcraft_io::write_dxf(s.doc()?))?.as_bytes())?;
        assert!(d.read_notes.iter().any(|n| n.starts_with("4 corners were changed") && n.contains("RESTOREFILLETS")), "{:?}", d.read_notes);
        s.open_drawing(d, "changed", None);
        assert_tags(&s, h, &[])?;
        assert_vertices(&s, h, &ROUNDED.map(|(x, y, b)| (x + 1000.0, y, b)))?;
        s.execute("restorefillets", &json!({ "handles": [h.hex()] }))?;
        assert_vertices(&s, h, &SHARP.map(|(x, y, b)| (x + 1000.0, y, b)))?;
        assert_tags(&s, h, &rounded_tags())
    }

    #[test]
    fn applied_corners_stay_real_after_a_save() -> R {
        let mut s = session()?;
        let h = draw(&mut s, &SHARP, true, &rounded_tags())?;
        s.execute("applycorners", &json!({ "handles": [h.hex()] }))?;
        let d = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes())?;
        s.open_drawing(d, "saved", None);
        assert_vertices(&s, h, &ROUNDED)?;
        assert_tags(&s, h, &[])
    }
}
