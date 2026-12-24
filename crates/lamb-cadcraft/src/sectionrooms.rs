//! The rooms a section cuts, named in it (LAMB T802).
//!
//! [`items`] gives a placed section's labels, one per named room ([`crate::rooms`]) of a placed plan
//! that its cut line passes through: the name, the number below it, centred on the middle of the cut
//! width and [`ABOVE_FLOOR_MM`] on paper above the floor of the room's own level. They are part of the
//! section's annotation block ([`crate::annotations`]), so they follow the rooms, the walls, the cut
//! line and the view's scale, and never pick, snap or link. Elevations have none.
//!
//! The cut line is a finite line here: a room beyond its ends is not labelled. Only the first segment
//! of an offset (jogged) cut line is followed, as the cut circles do
//! ([`lamb_core::derivation::projection::vertical_basis`]).
//!
//! Cut widths are measured between wall centrelines, the space's own boundary. A room crossed more
//! than once is labelled in its longest piece alone, and not at all under [`MIN_PIECE_MM`]. A label
//! wider than its piece is the name alone, and left out when the name too is wider. Of two rooms whose
//! points are in one space, the first is named; of plans on one level holding a room of the same name
//! and number over the same width, the first gives the label.

use cadcraft_geom::Vec3;
use lamb_core::derivation::projection::{Uz, plan_global_to_local_xy, vertical_basis, vertical_uz_to_local};
use lamb_core::derivation::read::{ProjectRead, ViewKind, ViewRef};
use lamb_core::derivation::wall_spaces::{WallSides, boundary_points};
use lamb_core::geometry::Point2;
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{Id, Placement};

use crate::annotations::{CUT_TEXT_MM, Item, is_elevation, k};
use crate::heightmarks::CHAR_WIDTH;
use crate::project::DrawingProject;
use crate::rooms::{RoomTag, space_at};

/// The lowest line's baseline above the room's floor, on paper.
const ABOVE_FLOOR_MM: f64 = 8.0;
/// A room cut over less than this is not labelled.
const MIN_PIECE_MM: f64 = 300.0;

/// One plan as a section meets it.
struct CutPlan<'a> {
    id: Id,
    level: Id,
    floor: f64,
    sides: &'a WallSides,
    /// Where the cut line runs between spaces: ascending `u`, each stretch with the space it is in.
    stretches: Vec<(f64, f64, Option<usize>)>,
}

/// A room's label before it is drawn, with the stretch of `u` it names.
struct Label<'a> {
    level: Id,
    tag: &'a RoomTag,
    from: f64,
    to: f64,
}

/// Section `id`'s room labels at 1:`scale`, in `rooms`' order; `sides` has the wall sides of each plan
/// with a room ([`crate::rooms::room_tags_and_sides`]). None for any view but a placed section.
pub(crate) fn items(dp: &DrawingProject, id: Id, scale: f64, rooms: &[RoomTag], sides: &[(Id, WallSides)]) -> Vec<Item> {
    if rooms.is_empty() || is_elevation(dp, id) {
        return Vec::new();
    }
    let Some(view) = dp.view(id).filter(|v| v.kind == ViewKind::Vertical && v.placement.is_some()) else { return Vec::new() };
    let plans: Vec<CutPlan> = sides.iter().filter_map(|(plan, s)| cut_plan(dp, &view, *plan, s)).collect();
    let height = CUT_TEXT_MM * k(scale);
    let mut named: Vec<(Id, usize)> = Vec::new();
    let mut labels: Vec<Label> = Vec::new();
    let mut out = Vec::new();
    for tag in rooms {
        let Some(plan) = plans.iter().find(|p| p.id == tag.plan) else { continue };
        let Some(space) = space_at(plan.sides, tag.at).filter(|s| !named.contains(&(plan.id, *s))) else { continue };
        named.push((plan.id, space));
        let Some((from, to)) = longest(&plan.stretches, space).filter(|(a, b)| b - a >= MIN_PIECE_MM) else { continue };
        let same = |l: &Label| l.level == plan.level && l.tag.name == tag.name && l.tag.number == tag.number && l.from < to && from < l.to;
        if labels.iter().any(same) {
            continue;
        }
        let fits = |t: &str| CHAR_WIDTH * height * t.chars().count() as f64 <= to - from;
        if !fits(&tag.name) {
            continue;
        }
        let at = vertical_uz_to_local(&view, Uz { u: (from + to) / 2.0, z: plan.floor + ABOVE_FLOOR_MM * scale });
        // `Item::Text` is centred on its point both ways: half a height up puts the baseline there.
        let line = |up: f64, t: &str| Item::Text(Vec3 { x: at.x, y: at.y + (0.5 + up) * height, z: 0.0 }, t.to_owned(), height);
        if !tag.number.is_empty() && fits(&tag.number) {
            out.push(line(1.35, &tag.name));
            out.push(line(0.0, &tag.number));
        } else {
            out.push(line(0.0, &tag.name));
        }
        labels.push(Label { level: plan.level, tag, from, to });
    }
    out
}

/// How `section`'s cut line runs through placed plan `plan`, taken into the plan's own frame through
/// the global XY; `None` when the plan has no level or either view is not placed.
fn cut_plan<'a>(dp: &DrawingProject, section: &ViewRef<'_>, plan: Id, sides: &'a WallSides) -> Option<CutPlan<'a>> {
    let view = dp.view(plan)?;
    let Placement::Plan { level_id, .. } = view.placement? else { return None };
    let floor = dp.level(*level_id)?.floor_elevation.value;
    let host = section.host_view_id().and_then(|h| dp.view(h))?;
    let basis = vertical_basis(section, &host).ok()?;
    let end = Point2 { x: basis.origin_xy.x + basis.length_mm * basis.c_hat.x, y: basis.origin_xy.y + basis.length_mm * basis.c_hat.y };
    let a = plan_global_to_local_xy(&view, basis.origin_xy).ok()?;
    let b = plan_global_to_local_xy(&view, end).ok()?;
    Some(CutPlan { id: plan, level: *level_id, floor, sides, stretches: stretches(sides, a, b) })
}

/// The line `a`–`b` split wherever it meets a space's boundary: each piece's distances from `a`, and
/// the smallest space it is in. Neighbouring pieces in one space are one.
fn stretches(sides: &WallSides, a: Point2, b: Point2) -> Vec<(f64, f64, Option<usize>)> {
    let length = (b.x - a.x).hypot(b.y - a.y);
    if length <= TOLERANCE.coincidence_mm {
        return Vec::new();
    }
    let dir = Point2 { x: (b.x - a.x) / length, y: (b.y - a.y) / length };
    // A point's distance along the line and off it, left positive.
    let along = |p: Point2| ((p.x - a.x) * dir.x + (p.y - a.y) * dir.y, (p.y - a.y) * dir.x - (p.x - a.x) * dir.y);
    let mut cuts = vec![0.0, length];
    for space in &sides.spaces {
        let pts = boundary_points(space);
        for (p, q) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            let ((up, op), (uq, oq)) = (along(*p), along(*q));
            if (op > 0.0) != (oq > 0.0) {
                cuts.push(up + (uq - up) * op / (op - oq));
            }
        }
    }
    cuts.retain(|u| (0.0..=length).contains(u));
    cuts.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, f64, Option<usize>)> = Vec::new();
    for (&from, &to) in cuts.iter().zip(cuts.iter().skip(1)) {
        if to - from <= TOLERANCE.coincidence_mm {
            continue;
        }
        let mid = (from + to) / 2.0;
        let space = space_at(sides, Point2 { x: a.x + mid * dir.x, y: a.y + mid * dir.y });
        match out.last_mut() {
            Some(last) if last.2 == space => last.1 = to,
            _ => out.push((from, to, space)),
        }
    }
    out
}

/// The longest stretch in `space`, the first of equals.
fn longest(stretches: &[(f64, f64, Option<usize>)], space: usize) -> Option<(f64, f64)> {
    stretches.iter().filter(|s| s.2 == Some(space)).map(|s| (s.0, s.1)).reduce(|best, s| if s.1 - s.0 > best.1 - best.0 { s } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::settled;
    use crate::schema::{annotation_block_name, read_document};
    use cadcraft_doc::EntityKind;
    use cadcraft_engine::Session;
    use serde_json::{Value, json};

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    /// 1:50: the number's centre and the name's above a floor.
    const LOW: f64 = 8.0 * 50.0 + 125.0;
    const HIGH: f64 = LOW + 1.35 * 250.0;

    fn id(v: &Value, key: &str) -> T<Id> {
        Ok(Id(v[key].as_u64().ok_or("no id")?))
    }

    /// Draws in the edited plan the closed loop `pts` (counter-clockwise, square corners) moved `inward`.
    fn face(s: &mut Session, pts: &[[f64; 2]], inward: f64) -> R {
        if !s.doc()?.layers.iter().any(|l| l.name == "WALL-EXT") {
            s.execute("layer.new", &json!({ "name": "WALL-EXT", "current": true }))?;
        }
        let n = pts.len();
        let left = |a: [f64; 2], b: [f64; 2]| {
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
        };
        let mut loop_: Vec<[f64; 2]> = (0..n)
            .map(|i| {
                let (p, q, r) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                let (m, o) = (left(p, q), left(q, r));
                [q[0] + inward * (m[0] + o[0]), q[1] + inward * (m[1] + o[1])]
            })
            .collect();
        loop_.push(loop_[0]);
        s.execute("pline", &json!({ "vertices": loop_ }))?;
        Ok(())
    }

    /// Walls of 200 whose centrelines are the loop `pts`.
    fn walls(s: &mut Session, pts: &[[f64; 2]]) -> R {
        face(s, pts, -100.0)?;
        face(s, pts, 100.0)
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> [[f64; 2]; 4] {
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    fn room(s: &mut Session, x: f64, y: f64, name: &str) -> T<Value> {
        Ok(s.execute("room", &json!({ "at": {"x": x, "y": y}, "name": name }))?)
    }

    /// An empty project with its ground plan edited; observers installed.
    fn project() -> T<(Session, Id)> {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        crate::maintain::install(&mut s);
        let plan = id(&s.execute("lambproject", &json!({}))?, "viewId")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan))
    }

    fn section(s: &mut Session, plan: Id, from: [f64; 2], to: [f64; 2]) -> T<Id> {
        let cut = json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": from[0], "y": from[1]}, "cutTo": {"x": to[0], "y": to[1]} });
        id(&s.execute("newsectionline", &cut)?, "viewId")
    }

    /// `plan` placed anew on `level`, moved and turned.
    fn upper(s: &mut Session, name: &str, level: Id, x: f64, y: f64, rotation: f64) -> T<Id> {
        let plan = id(&s.execute("newplan", &json!({ "name": name }))?, "viewId")?;
        let t = json!({ "originX": x, "originY": y, "rotation": rotation });
        s.execute("placeview", &json!({ "viewId": plan.0, "kind": "plan", "levelId": level.0, "cutElevation": 4200, "transform": t }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(plan)
    }

    /// Ground: Living over x 0..5000 and Bed over 5000..8000, both y 0..4000. `Upper` at 3000, moved to
    /// (8000, 0) and turned a quarter left, so its (x, y) is global (8000 - y, x): Study over global
    /// x 0..6000 and Bath over 6000..8000. The section runs along y = 1000 from x = -1000 to 9000.
    fn house() -> T<(Session, Id, Id, Id)> {
        let (mut s, plan) = project()?;
        face(&mut s, &rect(0.0, 0.0, 8000.0, 4000.0), -100.0)?;
        face(&mut s, &rect(0.0, 0.0, 5000.0, 4000.0), 100.0)?;
        face(&mut s, &rect(5000.0, 0.0, 8000.0, 4000.0), 100.0)?;
        room(&mut s, 2000.0, 3000.0, "Living")?;
        room(&mut s, 7000.0, 3000.0, "Bed")?;
        let sec = section(&mut s, plan, [-1000.0, 1000.0], [9000.0, 1000.0])?;
        let l2 = id(&s.execute("level", &json!({ "mode": "create", "name": "Level 2", "floorElevationMm": 3000 }))?, "levelId")?;
        let up = upper(&mut s, "Upper", l2, 8000.0, 0.0, std::f64::consts::FRAC_PI_2)?;
        face(&mut s, &rect(0.0, 0.0, 4000.0, 8000.0), -100.0)?;
        face(&mut s, &rect(0.0, 0.0, 4000.0, 2000.0), 100.0)?;
        face(&mut s, &rect(0.0, 2000.0, 4000.0, 8000.0), 100.0)?;
        room(&mut s, 3000.0, 1000.0, "Bath")?;
        room(&mut s, 3000.0, 5000.0, "Study")?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok((s, plan, up, sec))
    }

    /// The centred texts of `view`'s annotation block, rounded to 0.1: (text, x, y).
    fn texts(s: &Session, view: Id) -> T<Vec<(String, f64, f64)>> {
        let b = s.doc()?.block(&annotation_block_name(view)).ok_or("no annotation block")?;
        let r = |x: f64| (x * 10.0).round() / 10.0;
        Ok(b.entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Text(t) if t.halign == cadcraft_doc::HAlign::Center => {
                    let at = t.align_pt.unwrap_or(t.insert);
                    Some((t.value.clone(), r(at.x), r(at.y)))
                }
                _ => None,
            })
            .collect())
    }

    fn assert_labels(s: &Session, view: Id, want: &[(&str, f64, f64)]) -> R {
        let want: Vec<_> = want.iter().map(|(t, x, y)| ((*t).to_owned(), *x, *y)).collect();
        assert_eq!(texts(s, view)?, want);
        assert!(settled(s.doc()?)?, "a second pass changes nothing");
        Ok(())
    }

    #[test]
    fn a_section_names_two_rooms_on_each_of_two_floors_one_plan_moved_and_turned() -> R {
        let (mut s, _, _, sec) = house()?;
        let want = [
            ("Living", 3500.0, HIGH),
            ("101", 3500.0, LOW),
            ("Bed", 7500.0, HIGH),
            ("102", 7500.0, LOW),
            ("Bath", 8000.0, 3000.0 + HIGH),
            ("201", 8000.0, 3000.0 + LOW),
            ("Study", 4000.0, 3000.0 + HIGH),
            ("202", 4000.0, 3000.0 + LOW),
        ];
        assert_labels(&s, sec, &want)?;
        s.execute("viewprops", &json!({ "mode": "flip", "viewId": sec.0, "flipped": true }))?;
        assert_labels(&s, sec, &want)
    }

    #[test]
    fn labels_follow_the_name_the_walls_and_the_cut_line() -> R {
        let (mut s, plan, _, sec) = house()?;
        let first = |s: &Session| -> T<(String, f64, f64)> { Ok(texts(s, sec)?.into_iter().next().ok_or("no label")?) };
        s.execute("room", &json!({ "viewId": plan.0, "at": {"x": 2000, "y": 3000}, "name": "Lounge" }))?;
        assert_eq!(first(&s)?, ("Lounge".to_owned(), 3500.0, HIGH));
        // Living's left wall out by 1000: its cut now runs from u = 0.
        s.execute("stretch", &json!({ "window": [[-500, -500], [500, 4500]], "delta": [-1000, 0] }))?;
        assert_eq!(first(&s)?, ("Lounge".to_owned(), 3000.0, HIGH));
        assert!(settled(s.doc()?)?);
        s.undo()?;
        assert_eq!(first(&s)?, ("Lounge".to_owned(), 3500.0, HIGH));
        // Past the rooms' far side (y = 4000), then back.
        s.execute("viewprops", &json!({ "mode": "cutOffset", "viewId": sec.0, "offsetMm": 3500 }))?;
        assert_labels(&s, sec, &[])?;
        s.execute("viewprops", &json!({ "mode": "cutOffset", "viewId": sec.0, "offsetMm": -3500 }))?;
        assert_eq!(texts(&s, sec)?.len(), 8);
        Ok(())
    }

    #[test]
    fn a_cut_line_that_stops_short_of_a_room_does_not_name_it() -> R {
        let (mut s, plan, _, _) = house()?;
        let short = section(&mut s, plan, [1000.0, 1000.0], [4000.0, 1000.0])?;
        assert_labels(&s, short, &[("Living", 1500.0, HIGH), ("101", 1500.0, LOW), ("Study", 1500.0, 3000.0 + HIGH), ("202", 1500.0, 3000.0 + LOW)])
    }

    #[test]
    fn an_l_shaped_room_cut_twice_is_named_once_in_the_longer_piece() -> R {
        let (mut s, plan) = project()?;
        // A U open to the top: arms over x 0..2000 and 5000..9000, joined below y = 2000.
        let u = [[0.0, 0.0], [9000.0, 0.0], [9000.0, 5000.0], [5000.0, 5000.0], [5000.0, 2000.0], [2000.0, 2000.0], [2000.0, 5000.0], [0.0, 5000.0]];
        walls(&mut s, &u)?;
        room(&mut s, 1000.0, 1000.0, "Hall")?;
        let arms = section(&mut s, plan, [0.0, 4000.0], [10000.0, 4000.0])?;
        assert_labels(&s, arms, &[("Hall", 7000.0, HIGH), ("101", 7000.0, LOW)])?;
        let base = section(&mut s, plan, [0.0, 1000.0], [10000.0, 1000.0])?;
        assert_labels(&s, base, &[("Hall", 4500.0, HIGH), ("101", 4500.0, LOW)])
    }

    #[test]
    fn a_narrow_closet_loses_its_number_then_its_label() -> R {
        let (mut s, plan) = project()?;
        walls(&mut s, &rect(0.0, 0.0, 600.0, 3000.0))?;
        // 0.9 × 250 a character: "WC" is 450 wide and "101" 675.
        room(&mut s, 300.0, 2000.0, "WC")?;
        let sec = section(&mut s, plan, [-1000.0, 1000.0], [4000.0, 1000.0])?;
        assert_labels(&s, sec, &[("WC", 1300.0, LOW)])?;
        s.execute("room", &json!({ "at": {"x": 300, "y": 2000}, "name": "Closet" }))?;
        assert_labels(&s, sec, &[])
    }

    #[test]
    fn the_same_room_on_two_plans_of_one_level_is_named_once() -> R {
        let (mut s, plan) = project()?;
        walls(&mut s, &rect(0.0, 0.0, 5000.0, 4000.0))?;
        room(&mut s, 2000.0, 3000.0, "Living")?;
        let sec = section(&mut s, plan, [0.0, 1000.0], [6000.0, 1000.0])?;
        let level = read_document(s.doc()?)?.levels.first().ok_or("no level")?.id;
        let copy = upper(&mut s, "Furniture", level, 0.0, 0.0, 0.0)?;
        walls(&mut s, &rect(0.0, 0.0, 5000.0, 4000.0))?;
        let named = |s: &mut Session, number: &str| {
            s.execute("room", &json!({ "viewId": copy.0, "at": {"x": 2000, "y": 3000}, "name": "Living", "number": number }))
        };
        named(&mut s, "101")?;
        assert_labels(&s, sec, &[("Living", 2500.0, HIGH), ("101", 2500.0, LOW)])?;
        named(&mut s, "109")?;
        assert_eq!(texts(&s, sec)?.len(), 4, "another number is another room");
        Ok(())
    }

    #[test]
    fn an_elevation_and_a_section_without_named_rooms_have_no_label() -> R {
        let (mut s, plan) = project()?;
        walls(&mut s, &rect(0.0, 0.0, 5000.0, 4000.0))?;
        let sec = section(&mut s, plan, [0.0, 1000.0], [6000.0, 1000.0])?;
        let block = |s: &Session| -> T<Option<usize>> { Ok(s.doc()?.block(&annotation_block_name(sec)).map(|b| b.entities.len())) };
        let before = block(&s)?;
        room(&mut s, 2000.0, 3000.0, "Living")?;
        assert_eq!(texts(&s, sec)?.len(), 2);
        s.execute("viewprops", &json!({ "mode": "intent", "viewId": sec.0, "intent": "elevation" }))?;
        assert_eq!(block(&s)?.unwrap_or(0), before.unwrap_or(0), "an elevation");
        s.execute("viewprops", &json!({ "mode": "intent", "viewId": sec.0, "intent": "section" }))?;
        assert_eq!(texts(&s, sec)?.len(), 2);
        s.execute("room", &json!({ "at": {"x": 2000, "y": 3000}, "name": "" }))?;
        assert_eq!(block(&s)?.unwrap_or(0), before.unwrap_or(0), "no named room");
        Ok(())
    }

    #[test]
    fn a_label_keeps_its_paper_size_and_height_at_1_100() -> R {
        let (mut s, plan) = project()?;
        walls(&mut s, &rect(0.0, 0.0, 5000.0, 4000.0))?;
        room(&mut s, 2000.0, 3000.0, "Living")?;
        let sec = section(&mut s, plan, [0.0, 1000.0], [6000.0, 1000.0])?;
        let d = s.doc()?;
        let (rooms, sides) = crate::rooms::room_tags_and_sides(d);
        let got = items(&DrawingProject::new(d)?, sec, 100.0, &rooms, &sides);
        let at = |y: f64| Vec3 { x: 2500.0, y, z: 0.0 };
        assert_eq!(got, [Item::Text(at(800.0 + 250.0 + 675.0), "Living".into(), 500.0), Item::Text(at(800.0 + 250.0), "101".into(), 500.0)]);
        Ok(())
    }
}
