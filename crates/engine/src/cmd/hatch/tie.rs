//! HATCHTIE (LAMB T780): the hatches a drawing came with that have no boundary object get one, so that
//! HATCHENFORCE ([`super::enforce`]) has something to keep them tied to. It runs when a drawing is opened
//! from the interface with the setting on, for the open drawings when the setting is turned on, and typed.
//!
//! Each loop without an object is linked to a closed polyline, circle or ellipse of the same shape in
//! the hatch's space, found in a table built once ([`Shapes`]), and otherwise gets a boundary drawn
//! ([`draw_boundaries`]). Loose lines that happen to make the shape are not searched for: that would
//! take too long on opening a file. As for HATCHENFORCE, only model space, the layouts and the block
//! being edited are looked at.

use std::collections::HashMap;
use std::sync::Arc;

use cadcraft_doc::{Drawing, Entity, EntityKind, EntityStore, Handle, Hatch, HatchLoop, Space};
use cadcraft_geom::{Bounds2, PolyVertex, Vec2, Vec3, shoelace};
use serde_json::{Value, json};

use super::assoc::{outline_of, same_shape};
use super::enforce::{draw_boundaries, height};
use super::{closed_loop, outline_tol};
use crate::{Result, Session};

/// The most boundaries one pass draws, and the longest it takes: they only guard the time a file
/// takes to open.
const MAX_DRAWN: usize = 20_000;
const MAX_SECONDS: f64 = 2.0;
/// Upper bound on the pairs of edges compared to see whether one loop crosses itself.
const MAX_PAIRS: usize = 4_000_000;
/// Upper bound on the objects compared with a loop in one cell of the table (copies on one another).
const MAX_ALIKE: usize = 64;
/// The bit of a loop's stored flags (DXF group 92) that says it isn't closed.
const NOT_CLOSED: i64 = 32;

struct Limits {
    drawn: usize,
    seconds: f64,
}

/// The time a pass has left. The web has no clock here, and only the count limits it.
struct Clock {
    #[cfg(not(target_arch = "wasm32"))]
    start: std::time::Instant,
    seconds: f64,
}

impl Clock {
    fn new(seconds: f64) -> Self {
        Clock {
            #[cfg(not(target_arch = "wasm32"))]
            start: std::time::Instant::now(),
            seconds,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn over(&self) -> bool {
        self.start.elapsed().as_secs_f64() >= self.seconds
    }

    #[cfg(target_arch = "wasm32")]
    fn over(&self) -> bool {
        self.seconds <= 0.0
    }
}

/// What a pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Tally {
    tied: usize,
    drawn: usize,
    left: usize,
}

impl Tally {
    /// What the command line says; `None` when there was no hatch to tie.
    fn message(self) -> Option<String> {
        let count = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        let tied = (self.tied > 0).then(|| {
            let hatches = count(self.tied, "hatch tied to its boundary", "hatches tied to their boundaries");
            format!("{hatches}; {} drawn.", count(self.drawn, "boundary", "boundaries"))
        });
        let left = (self.left > 0).then(|| count(self.left, "hatch left as it was.", "hatches left as they were."));
        let lines: Vec<String> = tied.into_iter().chain(left).collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }
}

/// HATCHTIE, on the current drawing.
pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let st = s.state_mut()?;
    let edited = st.edit_space();
    // On a copy: a drawing in which nothing was tied stays the one that was read, not a changed one.
    let mut doc = st.doc.clone();
    let tally = if waiting(&doc, &edited) {
        tie(Arc::make_mut(&mut doc), &edited, &Limits { drawn: MAX_DRAWN, seconds: MAX_SECONDS })
    } else {
        Tally::default()
    };
    if tally.tied > 0 {
        // The index that opening the file started to build is of a model space no drawing has now.
        #[cfg(not(target_arch = "wasm32"))]
        if !doc.model.same_as(&st.doc.model) {
            crate::spatial::forget_builds_of(&st.doc.model);
            let _ = crate::spatial::warm(&doc);
        }
        st.doc = doc;
    }
    let title = st.title.clone();
    let message = tally.message();
    if let Some(m) = &message {
        // Several drawings are done at once: say which.
        let named = p.get("named").and_then(Value::as_bool) == Some(true);
        s.echo(if named { format!("{title}: {m}") } else { m.clone() });
    }
    Ok(json!({ "tied": tally.tied, "drawn": tally.drawn, "left": tally.left, "message": message }))
}

/// Whether `h` has a loop without an object, or isn't associative.
fn unbound(h: &Hatch) -> bool {
    !h.associative || h.loops.iter().any(|l| l.sources.is_empty())
}

/// The spaces HATCHENFORCE draws boundaries in.
fn spaces(d: &Drawing, edited: &Space) -> Vec<Space> {
    let block = Some(edited).filter(|s| matches!(s, Space::Block(_))).cloned();
    std::iter::once(Space::Model).chain(d.layouts.iter().map(|l| Space::Paper(l.name.clone()))).chain(block).collect()
}

fn unbound_in(store: &EntityStore) -> impl Iterator<Item = (Handle, &Hatch, Vec3)> {
    store.iter().filter_map(|e| match &e.kind {
        EntityKind::Hatch(h) if unbound(h) => Some((e.handle, h, e.common.extrusion)),
        _ => None,
    })
}

fn waiting(d: &Drawing, edited: &Space) -> bool {
    spaces(d, edited).iter().filter_map(|sp| d.space(sp)).any(|st| unbound_in(st).next().is_some())
}

/// Tie the unbound hatches of `d`, within `limits`.
fn tie(d: &mut Drawing, edited: &Space, limits: &Limits) -> Tally {
    let clock = Clock::new(limits.seconds);
    let mut tally = Tally::default();
    for space in spaces(d, edited) {
        let Some(store) = d.space(&space) else { continue };
        let hatches: Vec<(Handle, Hatch, Vec3)> = unbound_in(store).map(|(handle, h, up)| (handle, h.clone(), up)).collect();
        if hatches.is_empty() {
            continue;
        }
        let Some(mut shapes) = Shapes::of(d, store, &clock) else {
            tally.left += hatches.len();
            continue;
        };
        for (handle, mut h, up) in hatches {
            let room = limits.drawn.saturating_sub(tally.drawn);
            match if clock.over() || tilted(up) { None } else { tie_one(d, &space, handle, &mut h, &mut shapes, room) } {
                Some(n) if d.modify_entity(handle, |e| e.kind = EntityKind::Hatch(h)).is_ok() => {
                    tally.tied += 1;
                    tally.drawn += n;
                }
                _ => tally.left += 1,
            }
        }
    }
    tally
}

/// Give every loop of `h` without an object one. Returns how many boundaries were drawn; `None`, and
/// `d` is as it was, when a loop can have none or more than `room` would be drawn.
fn tie_one(d: &mut Drawing, space: &Space, handle: Handle, h: &mut Hatch, shapes: &mut Shapes, room: usize) -> Option<usize> {
    if !h.associative {
        h.loops.iter_mut().for_each(|l| l.sources.clear());
    }
    let at = d.entity(handle).and_then(|e| height(e));
    let mut new: Vec<(usize, Bounds2)> = Vec::new();
    for (i, l) in h.loops.iter_mut().enumerate().filter(|(_, l)| l.sources.is_empty()) {
        let outline = Outline::of(&l.vertices)?;
        if !outline.encloses(l) {
            return None;
        }
        match shapes.find(d, space, &outline, at) {
            Some(src) => l.sources = vec![src],
            None => new.push((i, outline.bounds)),
        }
    }
    if new.is_empty() {
        h.associative = !h.loops.is_empty();
        return h.associative.then_some(0);
    }
    let n = draw_boundaries(d, handle, h, room)?;
    // A second hatch over the same area shares them.
    for (i, b) in new {
        if let Some(src) = h.loops.get(i).and_then(|l| l.sources.first()) {
            shapes.add(*src, b, at);
        }
    }
    Some(n)
}

/// Whether an object's plane is turned out of the drawing's, where its outline isn't its shape.
fn tilted(up: Vec3) -> bool {
    up.x.abs() > 1e-6 || up.y.abs() > 1e-6
}

/// A closed outline flattened finely for its size.
struct Outline {
    pts: Vec<Vec2>,
    bounds: Bounds2,
}

impl Outline {
    fn of(vs: &[PolyVertex]) -> Option<Self> {
        if vs.len() < 2 || !vs.iter().all(|v| v.p.is_finite() && v.bulge.is_finite()) {
            return None;
        }
        let pts = if vs.iter().all(|v| v.bulge == 0.0) {
            vs.iter().map(|v| v.p).collect()
        } else {
            outline_of(vs, outline_tol(Bounds2::from_points(vs.iter().map(|v| v.p))))
        };
        let bounds = Bounds2::from_points(pts.iter().copied());
        (!bounds.is_empty()).then_some(Outline { pts, bounds })
    }

    fn alike(&self, o: &Outline) -> bool {
        let flat = |o: &Outline| o.pts.iter().copied().map(PolyVertex::new).collect::<Vec<_>>();
        same_shape(&flat(self), &flat(o))
    }

    fn size(&self) -> f64 {
        self.bounds.width() + self.bounds.height()
    }

    /// Whether it is the edge of an area: closed, not crossing itself, and not flat.
    fn encloses(&self, l: &HatchLoop) -> bool {
        // From its own corner, so that an area far from the origin keeps its digits.
        let near: Vec<Vec2> = self.pts.iter().map(|p| *p - self.bounds.min).collect();
        l.boundary_flags.is_none_or(|f| f & NOT_CLOSED == 0)
            && shoelace(&near).abs() > 1e-9 * self.size().powi(2)
            && !crosses_itself(&near, 1e-9 * self.size())
    }
}

/// Whether two edges of the closed outline `pts` pass through each other by more than `eps`. Edges
/// that only touch or run along each other (an island joined to the outside by a slit) don't. An
/// outline too long to tell counts as crossing.
fn crosses_itself(pts: &[Vec2], eps: f64) -> bool {
    if pts.len() < 4 {
        return false;
    }
    let mut edges: Vec<(Vec2, Vec2)> =
        pts.iter().copied().zip(pts.iter().copied().cycle().skip(1)).map(|(a, b)| if a.x <= b.x { (a, b) } else { (b, a) }).collect();
    edges.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    // Which side of the line `a`-`b` the point `p` is on: 0 on it.
    let side = |(a, b): (Vec2, Vec2), p: Vec2| {
        let (u, v) = (b - a, p - a);
        let off = u.x * v.y - u.y * v.x;
        if off.abs() <= eps * u.len() { 0.0 } else { off.signum() }
    };
    let mut pairs = 0;
    for (i, e) in edges.iter().enumerate() {
        for f in edges.iter().skip(i + 1).take_while(|f| f.0.x <= e.1.x) {
            pairs += 1;
            if pairs > MAX_PAIRS {
                return true;
            }
            if e.0.y.max(e.1.y) < f.0.y.min(f.1.y) || f.0.y.max(f.1.y) < e.0.y.min(e.1.y) {
                continue;
            }
            if side(*e, f.0) * side(*e, f.1) < 0.0 && side(*f, e.0) * side(*f, e.1) < 0.0 {
                return true;
            }
        }
    }
    false
}

/// A cell of the table: the size of the box, by powers of two, and its lower left corner in steps of
/// a small part of that size.
type Cell = (i32, i64, i64);

/// The closed objects of one space by the box around them, so finding the ones a loop may lie on
/// doesn't look at the others.
struct Shapes {
    cells: HashMap<Cell, Vec<(Handle, Bounds2, Option<f64>)>>,
}

/// How far apart the boxes of two outlines of the same shape can be ([`same_shape`]).
fn slack(b: &Bounds2) -> f64 {
    1e-4 * (1.0 + b.width() + b.height())
}

/// The size class of a box this wide and high together.
fn level(size: f64) -> i32 {
    (1.0 + size.max(0.0)).log2().floor() as i32
}

/// The step of corners in class `level`: more than twice the slack of any box in it.
fn step(level: i32) -> f64 {
    5e-4 * f64::from(level).exp2()
}

impl Shapes {
    /// `None` when the time is over first.
    fn of(d: &Drawing, store: &EntityStore, clock: &Clock) -> Option<Self> {
        let mut shapes = Shapes { cells: HashMap::new() };
        for (i, e) in store.iter().enumerate() {
            if i % 256 == 0 && clock.over() {
                return None;
            }
            if let Some(o) = shape(d, e) {
                shapes.add(e.handle, o.bounds, height(e));
            }
        }
        Some(shapes)
    }

    fn add(&mut self, handle: Handle, b: Bounds2, at: Option<f64>) {
        let level = level(b.width() + b.height());
        let cell = (level, (b.min.x / step(level)).floor() as i64, (b.min.y / step(level)).floor() as i64);
        self.cells.entry(cell).or_default().push((handle, b, at));
    }

    /// The object with the shape of `o`: one at height `at` before the others.
    fn find(&self, d: &Drawing, space: &Space, o: &Outline, at: Option<f64>) -> Option<Handle> {
        let store = d.space(space)?;
        let (b, eps) = (&o.bounds, slack(&o.bounds));
        let mut other = None;
        for level in level(o.size() - 4.0 * eps)..=level(o.size() + 4.0 * eps) {
            let range = |v: f64| (((v - eps) / step(level)).floor() as i64)..=(((v + eps) / step(level)).floor() as i64);
            for x in range(b.min.x) {
                for y in range(b.min.y) {
                    let alike = self.cells.get(&(level, x, y)).into_iter().flatten();
                    let near = alike.filter(|(_, q, _)| q.min.dist(b.min) <= 2.0 * eps && q.max.dist(b.max) <= 2.0 * eps);
                    for (handle, _, z) in near.take(MAX_ALIKE) {
                        let level_with = match (at, *z) {
                            (Some(a), Some(z)) => (a - z).abs() <= 1e-9 * (1.0 + a.abs().max(z.abs())),
                            _ => true,
                        };
                        if !level_with && other.is_some() {
                            continue;
                        }
                        let same = store.get(*handle).and_then(|e| shape(d, e)).is_some_and(|s| s.alike(o));
                        if same && level_with {
                            return Some(*handle);
                        }
                        if same {
                            other = Some(*handle);
                        }
                    }
                }
            }
        }
        other
    }
}

/// Whether `e` is a closed polyline, a circle or a whole ellipse with the shape of `l`.
pub(super) fn outlines(d: &Drawing, e: &Entity, l: &HatchLoop) -> bool {
    shape(d, e).zip(Outline::of(&l.vertices)).is_some_and(|(e, l)| e.alike(&l))
}

/// The outline of `e` when it is a closed polyline, a circle or a whole ellipse.
fn shape(d: &Drawing, e: &Entity) -> Option<Outline> {
    if !matches!(e.kind, EntityKind::LwPolyline(_) | EntityKind::Circle(_) | EntityKind::Ellipse(_)) || tilted(e.common.extrusion) {
        return None;
    }
    Outline::of(&closed_loop(d, e)?)
}

impl Session {
    /// SETVAR or Options turned HATCHENFORCE on (`was`: it was on before): the hatches of the open
    /// drawings are tied once that command, and any it runs inside, has ended.
    pub(crate) fn hatch_enforce_set(&mut self, was: bool) {
        self.tie_hatches = self.settings.hatch_enforce && (self.tie_hatches || !was);
    }

    /// Between commands: tie the hatches of every open drawing if [`Self::hatch_enforce_set`] asked.
    pub(crate) fn tie_hatches_if_due(&mut self) {
        if !self.tie_hatches || self.running.is_some() || self.suspended.is_some() || self.lisp_groups_undo() {
            return;
        }
        self.tie_hatches = false;
        let (active, several) = (self.active, self.docs.len() > 1);
        for i in 0..self.docs.len() {
            let Some(st) = self.docs.get(i) else { break };
            if st.block_edit.is_some() {
                let title = st.title.clone();
                self.echo(format!("{title}: the Block Editor is open; HATCHTIE ties the hatches once it is closed."));
                continue;
            }
            self.active = i;
            if let Err(e) = self.execute("hatchtie", &json!({ "named": several })) {
                self.echo(e.to_string());
            }
        }
        self.active = active;
    }

    /// A drawing was opened from the interface: with HATCHENFORCE on, its unbound hatches are tied.
    pub fn tie_opened_hatches(&mut self) {
        if self.settings.hatch_enforce
            && let Err(e) = self.execute("hatchtie", &Value::Null)
        {
            self.echo(e.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::helpers::lwpoly;
    use cadcraft_doc::Common;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Vec<PolyVertex> {
        [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| PolyVertex::new(Vec2::new(x, y))).to_vec()
    }

    fn hatch(loops: Vec<Vec<PolyVertex>>) -> EntityKind {
        let mut s = Session::new();
        let r = s.execute("rectang", &json!({ "p1": [0, 0], "p2": [1, 1] })).unwrap()["handle"].clone();
        s.execute("hatch", &json!({ "handles": [r] })).unwrap();
        let mut kind = s.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Hatch(_))).unwrap().kind.clone();
        let EntityKind::Hatch(h) = &mut kind else { panic!("no hatch") };
        h.associative = false;
        h.loops = loops
            .into_iter()
            .enumerate()
            .map(|(i, vertices)| HatchLoop { vertices, outer: i == 0, boundary_flags: None, sources: Vec::new() })
            .collect();
        kind
    }

    fn all() -> Limits {
        Limits { drawn: MAX_DRAWN, seconds: 1e9 }
    }

    fn add(d: &mut Drawing, kind: EntityKind) -> Handle {
        d.add(&Space::Model, Common::default(), kind).unwrap()
    }

    #[test]
    fn the_limits_keep_what_was_done() {
        let mut d = Drawing::new_imperial();
        for i in 0..5 {
            add(&mut d, hatch(vec![rect(f64::from(i) * 10.0, 0.0, 5.0, 5.0)]));
        }
        let none = tie(&mut d.clone(), &Space::Model, &Limits { drawn: MAX_DRAWN, seconds: 0.0 });
        assert_eq!(none, Tally { tied: 0, drawn: 0, left: 5 });
        assert_eq!(none.message().unwrap(), "5 hatches left as they were.");
        let some = tie(&mut d, &Space::Model, &Limits { drawn: 3, seconds: 1e9 });
        assert_eq!(some, Tally { tied: 3, drawn: 3, left: 2 });
        assert_eq!(some.message().unwrap(), "3 hatches tied to their boundaries; 3 boundaries drawn. 2 hatches left as they were.");
        assert_eq!(d.model.len(), 8);
    }

    #[test]
    fn a_loop_that_is_open_crossing_or_flat_is_left() {
        let mut d = Drawing::new_imperial();
        let at = |ps: &[(f64, f64)]| ps.iter().map(|(x, y)| PolyVertex::new(Vec2::new(*x, *y))).collect::<Vec<_>>();
        add(&mut d, hatch(vec![at(&[(0.0, 0.0), (4.0, 4.0), (4.0, 0.0), (0.0, 3.0)])]));
        add(&mut d, hatch(vec![at(&[(1e6, 0.0), (1e6 + 4.0, 0.0), (1e6 + 8.0, 0.0)])]));
        let mut open = hatch(vec![rect(0.0, 20.0, 5.0, 5.0)]);
        if let EntityKind::Hatch(h) = &mut open {
            h.loops[0].boundary_flags = Some(1 | NOT_CLOSED);
        }
        add(&mut d, open);
        // One bad island leaves the whole hatch.
        add(&mut d, hatch(vec![rect(0.0, 40.0, 9.0, 9.0), at(&[(1.0, 41.0), (5.0, 45.0), (5.0, 41.0), (1.0, 44.0)])]));
        assert_eq!(tie(&mut d, &Space::Model, &all()), Tally { tied: 0, drawn: 0, left: 4 });
        assert_eq!(d.model.len(), 4);
        // An island joined to the outside by a slit touches itself without crossing.
        let slit =
            [(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0), (0.0, 5.0), (3.0, 5.0), (3.0, 7.0), (6.0, 7.0), (6.0, 5.0), (3.0, 5.0), (0.0, 5.0)];
        add(&mut d, hatch(vec![at(&slit)]));
        assert_eq!(tie(&mut d, &Space::Model, &all()), Tally { tied: 1, drawn: 1, left: 4 });
    }

    #[test]
    fn shapes_are_found_at_every_size_and_place_and_near_ones_are_not() {
        for (x, y, w, h) in [(0.0, 0.0, 0.01, 0.02), (-7.0, 3.0, 1.5, 1.5), (1e6, -2e6, 3000.0, 1095.999), (-0.0001, 0.0001, 1023.0, 1024.0)] {
            let mut d = Drawing::new_imperial();
            add(&mut d, lwpoly(rect(x + 0.3 * w, y, w, h), true));
            let near = slack(&Bounds2::from_points([Vec2::new(x, y), Vec2::new(x + w, y + h)])) * 0.4;
            let src = add(&mut d, lwpoly(rect(x + near, y - near, w, h), true));
            let hx = add(&mut d, hatch(vec![rect(x, y, w, h)]));
            assert_eq!(tie(&mut d, &Space::Model, &all()), Tally { tied: 1, drawn: 0, left: 0 }, "{w} x {h} at {x},{y}");
            let EntityKind::Hatch(hatch) = &d.entity(hx).unwrap().kind else { panic!("no hatch") };
            assert!(hatch.associative && hatch.loops[0].sources == [src], "{w} x {h} at {x},{y}");
        }
    }

    #[test]
    fn two_hatches_over_one_area_share_the_boundary_drawn() {
        let mut d = Drawing::new_imperial();
        add(&mut d, hatch(vec![rect(0.0, 0.0, 5.0, 5.0)]));
        add(&mut d, hatch(vec![rect(0.0, 0.0, 5.0, 5.0)]));
        assert_eq!(tie(&mut d, &Space::Model, &all()), Tally { tied: 2, drawn: 1, left: 0 });
    }
}
