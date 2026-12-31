//! Placing generated marks clear of each other and of what is drawn (LAMB T833): a mark's
//! [`Shape`] is the boxes round its texts and circles and its straight lines; [`Taken`] holds the shapes
//! already on the drawing; [`first_clear`] picks the first of a mark's places whose shape is clear of
//! them: no box nearer than the gap to another box or to a line, and no line running along another. Lines may
//! cross lines.
//!
//! [`crate::annotations`] says what each kind of mark is and where it may stand.

use cadcraft_geom::{Bounds2, Vec2};

/// How far inside a box a line has to pass to cross it, so one along its edge does not.
const EDGE: f64 = 1e-6;

/// A box, turned or upright: its middle, its unit axis, and half its size along and across it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Turned {
    pub middle: Vec2,
    pub axis: Vec2,
    pub half: Vec2,
}

impl Turned {
    /// The box round `points` whose sides are along and across `angle`; `None` for no points.
    pub(crate) fn round(points: impl IntoIterator<Item = Vec2>, angle: f64) -> Option<Turned> {
        let axis = Vec2::from_angle(angle);
        let b = Bounds2::from_points(points.into_iter().map(|p| Vec2::new(p.dot(axis), p.dot(axis.perp()))));
        (!b.is_empty()).then(|| {
            let c = b.center();
            Turned { middle: axis * c.x + axis.perp() * c.y, axis, half: Vec2::new(b.width() / 2.0, b.height() / 2.0) }
        })
    }

    pub(crate) fn upright(b: &Bounds2) -> Option<Turned> {
        Turned::round([b.min, b.max], 0.0)
    }

    pub(crate) fn circle(middle: Vec2, radius: f64) -> Turned {
        Turned { middle, axis: Vec2::X, half: Vec2::new(radius, radius) }
    }

    pub(crate) fn moved(&self, by: Vec2) -> Turned {
        Turned { middle: self.middle + by, ..*self }
    }

    /// Half the box's extent along unit `d`.
    pub(crate) fn reach(&self, d: Vec2) -> f64 {
        self.half.x * self.axis.dot(d).abs() + self.half.y * self.axis.perp().dot(d).abs()
    }

    /// The box's corners, in order round it.
    pub(crate) fn corners(&self) -> [Vec2; 4] {
        let (x, y) = (self.axis * self.half.x, self.axis.perp() * self.half.y);
        [self.middle - x - y, self.middle + x - y, self.middle + x + y, self.middle - x + y]
    }

    fn bounds(&self) -> Bounds2 {
        let r = Vec2::new(self.reach(Vec2::X), self.reach(Vec2::new(0.0, 1.0)));
        Bounds2::new(self.middle - r, self.middle + r)
    }

    /// Whether the two boxes are nearer than `gap` along every one of their sides' directions.
    pub(crate) fn meets(&self, other: &Turned, gap: f64) -> bool {
        let between = other.middle - self.middle;
        [self.axis, self.axis.perp(), other.axis, other.axis.perp()]
            .into_iter()
            .all(|d| between.dot(d).abs() < self.reach(d) + other.reach(d) + gap - EDGE)
    }

    /// The part of the segment `a`–`b` inside the box grown by `gap` on every side, as fractions of its length.
    pub(crate) fn within(&self, a: Vec2, b: Vec2, gap: f64) -> Option<(f64, f64)> {
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (d, half) in [(self.axis, self.half.x), (self.axis.perp(), self.half.y)] {
            let (p, q, half) = ((a - self.middle).dot(d), (b - self.middle).dot(d), half + gap - EDGE);
            if (q - p).abs() < 1e-12 {
                if p.abs() >= half {
                    return None;
                }
                continue;
            }
            let (u, w) = ((-half - p) / (q - p), (half - p) / (q - p));
            (t0, t1) = (t0.max(u.min(w)), t1.min(u.max(w)));
        }
        (t0 < t1).then_some((t0, t1))
    }

    /// Whether the segment `a`–`b` passes nearer than `gap` to the box, or through it.
    pub(crate) fn crossed(&self, a: Vec2, b: Vec2, gap: f64) -> bool {
        self.within(a, b, gap).is_some()
    }
}

/// Whether two segments run along each other: parallel, nearer than `gap`, side by side for more than `gap`.
fn run_along(s: &(Vec2, Vec2), t: &(Vec2, Vec2), gap: f64) -> bool {
    let u = (s.1 - s.0).normalized();
    let v = (t.1 - t.0).normalized();
    let (a, b, len) = ((t.0 - s.0).dot(u), (t.1 - s.0).dot(u), s.0.dist(s.1));
    v != Vec2::ZERO && u.cross(v).abs() < 1e-3 && (t.0 - s.0).cross(u).abs() < gap && a.max(b).min(len) - a.min(b).max(0.0) > gap
}

/// What a mark covers: a box round each text and circle, and its lines.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shape {
    pub boxes: Vec<Turned>,
    pub lines: Vec<(Vec2, Vec2)>,
}

impl Shape {
    pub(crate) fn moved(&self, by: Vec2) -> Shape {
        Shape { boxes: self.boxes.iter().map(|b| b.moved(by)).collect(), lines: self.lines.iter().map(|(a, b)| (*a + by, *b + by)).collect() }
    }

    pub(crate) fn add(&mut self, other: Shape) {
        self.boxes.extend(other.boxes);
        self.lines.extend(other.lines);
    }
}

fn line_bounds(l: &(Vec2, Vec2)) -> Bounds2 {
    Bounds2::new(l.0.min(l.1), l.0.max(l.1))
}

/// The shapes already standing, each box and line with its bounds.
#[derive(Default)]
pub(crate) struct Taken {
    boxes: Vec<(Bounds2, Turned)>,
    lines: Vec<(Bounds2, (Vec2, Vec2))>,
}

impl Taken {
    pub(crate) fn add(&mut self, s: &Shape) {
        self.boxes.extend(s.boxes.iter().map(|b| (b.bounds(), *b)));
        self.lines.extend(s.lines.iter().map(|l| (line_bounds(l), *l)));
    }

    /// How far along `a`–`b`, as a fraction, the last box standing on it or nearer than `gap` ends; 0 for none.
    pub(crate) fn past(&self, a: Vec2, b: Vec2, gap: f64) -> f64 {
        let near = line_bounds(&(a, b)).expand(gap);
        self.boxes.iter().filter(|(q, _)| q.intersects(&near)).filter_map(|(_, t)| t.within(a, b, gap)).fold(0.0, |m, t| m.max(t.1))
    }

    /// Whether every box of `s` is at least `gap` from every box standing.
    pub(crate) fn boxes_apart(&self, s: &Shape, gap: f64) -> bool {
        !s.boxes.iter().any(|b| self.boxes.iter().any(|(_, t)| b.meets(t, gap)))
    }

    /// How many times `s` meets what is standing, boxes kept `gap` from boxes and lines; counting
    /// stops at `limit`.
    pub(crate) fn met(&self, s: &Shape, gap: f64, limit: usize) -> usize {
        let boxes: Vec<(Bounds2, &Turned)> = s.boxes.iter().map(|b| (b.bounds().expand(gap), b)).collect();
        let lines: Vec<(Bounds2, &(Vec2, Vec2))> = s.lines.iter().map(|l| (line_bounds(l).expand(gap), l)).collect();
        let all = boxes.iter().map(|b| b.0).chain(lines.iter().map(|l| l.0)).fold(Bounds2::EMPTY, |a, b| a.union(&b));
        let on_boxes = self.boxes.iter().filter(|(b, _)| b.intersects(&all)).flat_map(|(tb, t)| {
            let near = boxes.iter().filter(move |(b, x)| b.intersects(tb) && x.meets(t, gap)).count();
            let through = lines.iter().filter(move |(b, l)| b.intersects(tb) && t.crossed(l.0, l.1, gap)).count();
            std::iter::repeat_n((), near + through)
        });
        let on_lines = self.lines.iter().filter(|(b, _)| b.intersects(&all)).flat_map(|(tb, l)| {
            let through = boxes.iter().filter(move |(b, x)| b.intersects(tb) && x.crossed(l.0, l.1, gap)).count();
            let along = lines.iter().filter(move |(b, x)| b.intersects(tb) && run_along(x, l, gap)).count();
            std::iter::repeat_n((), through + along)
        });
        on_boxes.chain(on_lines).take(limit).count()
    }
}

/// The first of `places` whose shape is clear of `taken`; when none is, the one meeting it the fewest
/// times, the earliest of equals. `None` only for no places.
pub(crate) fn first_clear<P>(taken: &Taken, gap: f64, places: impl IntoIterator<Item = (P, Shape)>) -> Option<(P, Shape)> {
    let mut best: Option<(usize, (P, Shape))> = None;
    for (p, s) in places {
        let limit = best.as_ref().map_or(usize::MAX, |b| b.0);
        let n = taken.met(&s, gap, limit);
        if n < limit || best.is_none() {
            best = Some((n, (p, s)));
        }
        if n == 0 {
            break;
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn block(x: f64, y: f64) -> Shape {
        Shape { boxes: vec![Turned { middle: at(x, y), axis: Vec2::X, half: at(100.0, 50.0) }], lines: Vec::new() }
    }

    fn line(a: Vec2, b: Vec2) -> Shape {
        Shape { boxes: Vec::new(), lines: vec![(a, b)] }
    }

    #[test]
    fn boxes_keep_their_gap_turned_or_not() {
        let mut taken = Taken::default();
        taken.add(&block(0.0, 0.0));
        assert_eq!(taken.met(&block(249.0, 0.0), 50.0, 9), 1);
        assert_eq!(taken.met(&block(250.0, 0.0), 50.0, 9), 0);
        // A quarter turn makes it 50 half wide; an eighth's corner points at the other box.
        let turned = |x: f64, angle: f64| Shape {
            boxes: vec![Turned { middle: at(x, 0.0), axis: Vec2::from_angle(angle), half: at(100.0, 50.0) }],
            lines: Vec::new(),
        };
        assert_eq!(taken.met(&turned(201.0, std::f64::consts::FRAC_PI_2), 50.0, 9), 0);
        assert_eq!(taken.met(&turned(199.0, std::f64::consts::FRAC_PI_2), 50.0, 9), 1);
        assert_eq!(taken.met(&turned(210.0, std::f64::consts::FRAC_PI_4), 0.0, 9), 0);
        assert_eq!(taken.met(&turned(200.0, std::f64::consts::FRAC_PI_4), 0.0, 9), 1);
    }

    #[test]
    fn a_line_crosses_a_box_but_not_along_its_edge_and_lines_cross_lines() {
        let mut taken = Taken::default();
        taken.add(&block(0.0, 0.0));
        taken.add(&line(at(500.0, -500.0), at(500.0, 500.0)));
        assert_eq!(taken.met(&line(at(-200.0, 0.0), at(200.0, 0.0)), 50.0, 9), 1);
        assert_eq!(taken.met(&line(at(-200.0, 50.0), at(200.0, 50.0)), 0.0, 9), 0);
        assert_eq!(taken.met(&line(at(110.0, 0.0), at(900.0, 0.0)), 50.0, 9), 1, "a line keeps the gap too");
        assert_eq!(taken.met(&line(at(150.0, 0.0), at(900.0, 0.0)), 50.0, 9), 0);
        assert_eq!(taken.met(&block(500.0, 0.0), 50.0, 9), 1, "a standing line through a new box");
        assert_eq!(taken.met(&line(at(530.0, -400.0), at(530.0, 900.0)), 50.0, 9), 1, "along a line");
        assert_eq!(taken.met(&line(at(530.0, 460.0), at(530.0, 900.0)), 50.0, 9), 0, "on past its end");
        assert_eq!(taken.met(&line(at(550.0, -400.0), at(550.0, 900.0)), 50.0, 9), 0, "beside it");
        assert!((taken.past(at(0.0, -1000.0), at(0.0, 1000.0), 50.0) - 0.55).abs() < 1e-6);
        assert_eq!(taken.past(at(300.0, -1000.0), at(300.0, 1000.0), 50.0), 0.0);
    }

    #[test]
    fn the_first_clear_place_wins_else_the_earliest_with_the_fewest_meetings() {
        let mut taken = Taken::default();
        for x in [0.0, 100.0, 1000.0, 2000.0] {
            taken.add(&block(x, 0.0));
        }
        let pick = |xs: &[f64]| first_clear(&taken, 50.0, xs.iter().map(|x| (*x, block(*x, 0.0)))).map(|p| p.0);
        assert_eq!(pick(&[50.0, 1000.0, 1500.0, 3000.0]), Some(1500.0));
        assert_eq!(pick(&[50.0, 1000.0, 2000.0]), Some(1000.0));
        assert_eq!(pick(&[]), None);
    }
}
