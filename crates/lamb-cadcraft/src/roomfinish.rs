//! ROOMFINISH (LAMB T801): what the drafter types for a room's floor, walls, ceiling and ceiling
//! height, listed by the room schedule ([`crate::rooms`]).
//!
//! The four are texts on the [`RoomRecord`], empty where nothing is typed and printed as typed. The
//! height is one of them: it is never read from a section, never suggested, and changes no 3D.
//!
//! `roomfinish {viewId?, at?, rooms?, floor?, walls?, ceiling?, height?}` (`rfin`): `viewId` defaults
//! to the edited plan. `at` (plan-local) takes the room whose space holds the point; `rooms` is a list
//! of that plan's room numbers instead; neither or both is refused, and so is a number no room of the
//! plan has. An absent or null text keeps what is there; an empty one or a single `-` clears it. One
//! undo step, none when nothing changes. Returns `{rooms: [{number, name, floor, walls, ceiling,
//! height}], message}`, null where a text is not set.

use cadcraft_doc::Drawing;
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::Point2;
use lamb_core::model::Id;
use serde_json::{Value, json};

use crate::commands::{bad, edited_view, id_value, other, point_param};
use crate::rooms::resolve;
use crate::schema::{LambDocument, RoomRecord, read_document, write_document};

const CMD: &str = "roomfinish";
const CLEAR: &str = "-";
const ALL: &str = "All";
/// The four texts' parameters, in the order of [`finishes`].
const KEYS: [&str; 4] = ["floor", "walls", "ceiling", "height"];
const ASKED: [&str; 4] = ["Floor", "Walls", "Ceiling", "Ceiling height"];
const NO_ROOMS: &str = "No rooms on this plan: name them with ROOM first";

/// A room's floor, walls, ceiling and ceiling height, empty where not set.
pub(crate) fn finishes(r: &RoomRecord) -> [String; 4] {
    [r.floor.clone(), r.walls.clone(), r.ceiling.clone(), r.height.clone()]
}

/// `null` for a text not set.
pub(crate) fn unset(t: &str) -> Value {
    if t.is_empty() { Value::Null } else { json!(t) }
}

/// The room of `plan` whose space holds `at`: its index in the document.
fn room_at(d: &Drawing, plan: Id, at: Point2) -> std::result::Result<usize, String> {
    resolve(d, plan, at)?.0.ok_or_else(|| "No room there: name it with ROOM first".to_owned())
}

/// The indices of `plan`'s rooms numbered in `wanted`; refused when one is no room's number.
fn numbered(doc: &LambDocument, plan: Id, wanted: &[&str]) -> std::result::Result<Vec<usize>, String> {
    let of = |r: &RoomRecord| r.plan == plan;
    if let Some(n) = wanted.iter().find(|n| !doc.rooms.iter().any(|r| of(r) && r.number == **n)) {
        return Err(format!("No room {n} on this plan"));
    }
    Ok(doc.rooms.iter().enumerate().filter(|(_, r)| of(r) && wanted.contains(&r.number.as_str())).map(|(i, _)| i).collect())
}

/// The text to store for `key`: `None` keeps what is there.
fn text_param(p: &Value, key: &str) -> Result<Option<String>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) if t.trim() == CLEAR => Ok(Some(String::new())),
        Some(Value::String(t)) => Ok(Some(t.trim().to_owned())),
        Some(_) => Err(bad(CMD, &format!("`{key}` must be a string"))),
    }
}

/// ROOMFINISH. See the module doc.
pub(crate) fn roomfinish(s: &mut Session, p: &Value) -> Result<Value> {
    let plan = match p.get("viewId") {
        None | Some(Value::Null) => edited_view(s).ok_or_else(|| other("Edit a plan first (EDITVIEW), or give `viewId`"))?,
        Some(v) => id_value(v).ok_or_else(|| bad(CMD, "`viewId` must be a view id"))?,
    };
    let mut typed: [Option<String>; 4] = Default::default();
    for (slot, key) in typed.iter_mut().zip(KEYS) {
        *slot = text_param(p, key)?;
    }
    let mut d = s.doc()?.clone();
    let mut doc = read_document(&d).map_err(other)?;
    let given = |key: &str| p.get(key).filter(|v| !v.is_null());
    let chosen = match (given("at"), given("rooms")) {
        (Some(_), None) => vec![room_at(&d, plan, point_param(CMD, p, "at")?).map_err(other)?],
        (None, Some(rooms)) => {
            let numbers: Option<Vec<&str>> = rooms.as_array().and_then(|a| a.iter().map(|n| n.as_str().map(str::trim)).collect());
            let numbers = numbers.filter(|n| !n.is_empty()).ok_or_else(|| bad(CMD, "`rooms` must be a list of room numbers"))?;
            numbered(&doc, plan, &numbers).map_err(other)?
        }
        _ => return Err(bad(CMD, "give either `at` or `rooms`")),
    };

    let mut changed = false;
    let mut done: Vec<(String, String, [String; 4])> = Vec::new();
    for i in chosen {
        let Some(r) = doc.rooms.get_mut(i) else { continue };
        for (field, text) in [&mut r.floor, &mut r.walls, &mut r.ceiling, &mut r.height].into_iter().zip(&typed) {
            if let Some(text) = text.as_ref().filter(|t| *t != field) {
                field.clone_from(text);
                changed = true;
            }
        }
        done.push((r.number.clone(), r.name.clone(), finishes(r)));
    }
    if changed {
        write_document(&mut d, &doc).map_err(other)?;
        *s.doc_mut()? = d;
    }

    let list = |texts: Vec<(&str, &str)>| {
        let one = |(asked, t): (&str, &str)| format!("{} {}", asked.to_lowercase(), if t.is_empty() { "—" } else { t });
        texts.into_iter().map(one).collect::<Vec<_>>().join(", ")
    };
    let message = match done.as_slice() {
        [(number, name, texts)] => format!("Room {number} {name}: {}", list(ASKED.into_iter().zip(texts.iter().map(String::as_str)).collect())),
        _ if !changed => format!("{} rooms: nothing changed", done.len()),
        _ => {
            let set = ASKED.into_iter().zip(&typed).filter_map(|(asked, t)| t.as_deref().map(|t| (asked, t))).collect();
            format!("{} rooms: {}", done.len(), list(set))
        }
    };
    s.echo(message.clone());
    let rooms: Vec<Value> = done
        .iter()
        .map(|(number, name, [floor, walls, ceiling, height])| {
            json!({ "number": number, "name": name, "floor": unset(floor), "walls": unset(walls), "ceiling": unset(ceiling), "height": unset(height) })
        })
        .collect();
    Ok(json!({ "rooms": rooms, "message": message }))
}

/// ROOMFINISH's interactive form, in the edited plan: `Pick a room or [All]`, then `Floor`, `Walls`,
/// `Ceiling` and `Ceiling height`, each showing what stands. Enter keeps it, `-` clears it. `All`
/// shows nothing where the rooms differ, and Enter then keeps each room's own.
#[derive(Default)]
struct RoomFinish {
    plan: Option<Id>,
    /// The command's parameters so far: `viewId`, and `at` or `rooms` once chosen.
    params: Value,
    /// What stands for each of the four prompts, once the rooms are chosen.
    current: Option<[String; 4]>,
    /// The answers so far; null keeps.
    typed: Vec<Value>,
}

impl Interactive for RoomFinish {
    fn name(&self) -> &'static str {
        CMD
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let k = self.typed.len();
        let (Some(asked), Some(current)) = (ASKED.get(k), self.current.as_ref().and_then(|c| c.get(k))) else {
            return Prompt::new("Pick a room", Accept::POINT).kw(&[ALL]);
        };
        let p = Prompt::new(*asked, Accept::TEXT);
        if current.is_empty() { p } else { p.default(current.clone()) }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let Some(plan) = edited_view(s) else {
            s.echo("ROOMFINISH needs a plan: open one from the Views palette or with EDITVIEW.");
            return Ok(Step::Done);
        };
        if !read_document(s.doc()?).map_err(other)?.rooms.iter().any(|r| r.plan == plan) {
            s.echo(NO_ROOMS);
            return Ok(Step::Done);
        }
        self.plan = Some(plan);
        self.params = json!({ "viewId": plan.0 });
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(plan) = self.plan else { return Ok(Step::Done) };
        if self.current.is_none() {
            match i {
                Input::Point(q) => {
                    let at = Point2 { x: q.x, y: q.y };
                    match room_at(s.doc()?, plan, at) {
                        Ok(i) => {
                            let doc = read_document(s.doc()?).map_err(other)?;
                            self.params["at"] = json!({ "x": at.x, "y": at.y });
                            self.current = doc.rooms.get(i).map(finishes);
                        }
                        Err(why) => s.echo(why),
                    }
                }
                Input::Keyword(k) | Input::Text(k) if k.trim().eq_ignore_ascii_case(ALL) => {
                    let doc = read_document(s.doc()?).map_err(other)?;
                    let rooms: Vec<&RoomRecord> = doc.rooms.iter().filter(|r| r.plan == plan).collect();
                    self.params["rooms"] = rooms.iter().map(|r| json!(r.number)).collect();
                    self.current = rooms.iter().map(|r| finishes(r)).reduce(|a, b| {
                        let mut both = a;
                        for (mine, theirs) in both.iter_mut().zip(&b) {
                            if mine != theirs {
                                mine.clear();
                            }
                        }
                        both
                    });
                }
                Input::Enter => return Ok(Step::Done),
                _ => {}
            }
            return Ok(Step::Continue);
        }
        self.typed.push(match i {
            Input::Enter => Value::Null,
            Input::Text(t) | Input::Keyword(t) if t.trim().is_empty() => Value::Null,
            Input::Text(t) | Input::Keyword(t) => json!(t),
            _ => return Ok(Step::Continue),
        });
        if self.typed.len() < KEYS.len() {
            return Ok(Step::Continue);
        }
        for (key, text) in KEYS.into_iter().zip(self.typed.drain(..)) {
            self.params[key] = text;
        }
        if let Err(e) = roomfinish(s, &self.params) {
            s.echo(e.to_string());
        }
        Ok(Step::Done)
    }
}

pub(crate) fn roomfinish_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::<RoomFinish>::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rooms::tests::{schedule_body, two_levels, undo_len};
    use crate::rooms::{DEFAULT_LAYOUT, ROOM_TITLE, room_rows, room_table};
    use crate::schedule::titled_on;
    use crate::schema::EXT_KEY;
    use cadcraft_doc::Table;
    use cadcraft_geom::Vec2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn table(s: &Session) -> Table {
        room_table(&room_rows(s.doc().expect("a drawing")), Point2 { x: 0.0, y: 0.0 })
    }

    fn header(s: &Session) -> Vec<String> {
        table(s).cells[1].iter().map(|c| c.text.clone()).collect()
    }

    /// The finishes of the room numbered `number`.
    fn of(s: &Session, number: &str) -> T<[String; 4]> {
        let doc = read_document(s.doc()?)?;
        Ok(finishes(doc.rooms.iter().find(|r| r.number == number).ok_or("no such room")?))
    }

    const LIVING: (f64, f64) = (2500.0, 2000.0);

    #[test]
    fn one_floor_adds_only_its_column_and_clearing_it_takes_the_column_away() -> R {
        let (mut s, _plan) = two_levels()?;
        let bare = table(&s);
        assert_eq!(header(&s), ["Number", "Name", "Level", "Area (m²)"]);
        let r = s.execute(CMD, &json!({ "at": {"x": LIVING.0, "y": LIVING.1}, "floor": " Oak boards " }))?;
        assert_eq!(r["rooms"], json!([{ "number": "101", "name": "Living", "floor": "Oak boards", "walls": null, "ceiling": null, "height": null }]));
        assert_eq!(r["message"], "Room 101 Living: floor Oak boards, walls —, ceiling —, ceiling height —");
        let t = table(&s);
        assert_eq!(header(&s), ["Number", "Name", "Level", "Area (m²)", "Floor"]);
        assert_eq!(t.cells[2..].iter().map(|r| r[4].text.as_str()).collect::<Vec<_>>(), ["Oak boards", "", "", ""]);
        assert_eq!((t.col_widths.len(), t.cells[0].len(), t.cells[0][0].merged), (5, 5, Some((1, 5))));
        s.execute(CMD, &json!({ "rooms": ["101"], "floor": "-" }))?;
        assert_eq!(table(&s), bare, "the table is as it was");
        Ok(())
    }

    #[test]
    fn a_list_of_numbers_is_one_undo_step_and_an_unknown_one_changes_nothing() -> R {
        let (mut s, _plan) = two_levels()?;
        let n = undo_len(&s)?;
        s.execute(CMD, &json!({ "rooms": ["101", "102"], "walls": "Paint", "height": "2.7 m to 3.1 m" }))?;
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        for number in ["101", "102"] {
            assert_eq!(of(&s, number)?, ["", "Paint", "", "2.7 m to 3.1 m"]);
        }
        assert_eq!(of(&s, "201")?, [""; 4]);
        s.execute(CMD, &json!({ "rooms": ["101", "102"], "walls": "Paint" }))?;
        assert_eq!(undo_len(&s)?, n + 1, "the same again changes nothing");
        let at = json!({"x": LIVING.0, "y": LIVING.1});
        for (p, why) in [
            (json!({ "rooms": ["101", "109"], "walls": "Tile" }), "109"),
            // On another plan than the edited one.
            (json!({ "rooms": ["201"], "walls": "Tile" }), "201"),
            (json!({ "rooms": [], "walls": "Tile" }), "rooms"),
            (json!({ "walls": "Tile" }), "either"),
            (json!({ "rooms": ["101"], "at": at, "walls": "Tile" }), "either"),
            (json!({ "rooms": ["101"], "height": 2700 }), "height"),
            (json!({ "at": {"x": 2500, "y": 9000}, "walls": "Tile" }), "Not inside"),
        ] {
            let e = s.execute(CMD, &p).err().ok_or("refused")?;
            assert!(e.to_string().contains(why), "{e}");
        }
        assert_eq!((undo_len(&s)?, of(&s, "101")?[1].as_str()), (n + 1, "Paint"));
        s.undo()?;
        assert_eq!((of(&s, "101")?, of(&s, "102")?), (Default::default(), Default::default()));
        Ok(())
    }

    #[test]
    fn all_shows_what_the_rooms_share_and_keeps_what_is_not_typed() -> R {
        let (mut s, _plan) = two_levels()?;
        s.execute(CMD, &json!({ "rooms": ["101"], "floor": "Oak", "walls": "Paint", "height": "2700" }))?;
        s.execute(CMD, &json!({ "rooms": ["102"], "floor": "Carpet", "walls": "Paint" }))?;
        let n = undo_len(&s)?;
        s.start("rfin")?;
        let asked = |s: &Session| s.current_prompt().map(|p| (p.message, p.default));
        assert_eq!(s.current_prompt().map(|p| p.display()).as_deref(), Some("Pick a room or [All]:"));
        s.input(Input::Keyword(ALL.into()))?;
        assert_eq!(asked(&s), Some(("Floor".into(), None)), "the rooms differ");
        s.input(Input::Enter)?;
        assert_eq!(asked(&s), Some(("Walls".into(), Some("Paint".into()))));
        s.input(Input::Enter)?;
        s.input(Input::Text("GWB, painted".into()))?;
        assert_eq!(asked(&s), Some(("Ceiling height".into(), None)));
        s.input(Input::Enter)?;
        assert!(s.current_prompt().is_none(), "done");
        assert_eq!(undo_len(&s)?, n + 1, "one undo step");
        assert_eq!(of(&s, "101")?, ["Oak", "Paint", "GWB, painted", "2700"]);
        assert_eq!(of(&s, "102")?, ["Carpet", "Paint", "GWB, painted", ""]);
        assert_eq!(of(&s, "201")?, [""; 4], "another plan's room");
        Ok(())
    }

    #[test]
    fn a_picked_room_shows_its_own_and_a_dash_clears() -> R {
        let (mut s, _plan) = two_levels()?;
        s.execute(CMD, &json!({ "rooms": ["101"], "floor": "Oak", "walls": "Paint" }))?;
        s.start(CMD)?;
        s.input(Input::Point(Vec2::new(2500.0, 9000.0)))?;
        assert_eq!(s.current_prompt().map(|p| p.keywords.len()), Some(1), "asked again");
        s.input(Input::Point(Vec2::new(1000.0, 1000.0)))?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("Oak"));
        s.input(Input::Text("-".into()))?;
        for _ in 0..3 {
            s.input(Input::Enter)?;
        }
        assert_eq!(of(&s, "101")?, ["", "Paint", "", ""]);
        Ok(())
    }

    #[test]
    fn a_plan_without_rooms_ends_the_prompts() -> R {
        crate::commands::install_app()?;
        let mut s = Session::new();
        s.new_drawing(true);
        let plan = s.execute("lambproject", &json!({}))?["viewId"].clone();
        s.execute("editview", &json!({ "viewId": plan }))?;
        s.start(CMD)?;
        assert!(s.current_prompt().is_none());
        Ok(())
    }

    #[test]
    fn unset_finishes_are_not_stored_and_set_ones_survive_a_dxf_round_trip() -> R {
        let (mut s, _plan) = two_levels()?;
        let stored = |s: &Session| -> T<Value> { Ok(s.doc()?.ext.get(EXT_KEY).ok_or("no LAMB data")?["rooms"].clone()) };
        let bare = stored(&s)?;
        for r in bare.as_array().ok_or("no rooms")? {
            let mut keys: Vec<&str> = r.as_object().ok_or("not a room")?.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(keys, ["at", "id", "name", "number", "plan"], "as saved before there were finishes");
        }
        s.execute(CMD, &json!({ "rooms": ["102"], "ceiling": "GWB", "height": "2'-8\"" }))?;
        let back = cadcraft_io::read_dxf(cadcraft_io::write_dxf(s.doc()?).as_bytes()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(read_document(&back)?.rooms, read_document(s.doc()?)?.rooms);
        s.execute(CMD, &json!({ "rooms": ["102"], "ceiling": "", "height": "" }))?;
        assert_eq!(stored(&s)?, bare);
        Ok(())
    }

    #[test]
    fn the_set_follows_a_finish_and_room_keeps_it_until_the_room_goes() -> R {
        let (mut s, _plan) = two_levels()?;
        s.execute("sheetset", &json!({}))?;
        s.execute(CMD, &json!({ "rooms": ["101"], "floor": "Oak" }))?;
        let r = s.execute("sheetset", &json!({}))?;
        assert!(r["message"].as_str().is_some_and(|m| m.contains("A603 Room Schedule updated")), "{r}");
        assert_eq!(schedule_body(&s)?[0], ["101", "Living", "Level 1", "18.2", "Oak"]);
        assert_eq!(schedule_body(&s)?[3], ["", "Total", "", "54.7", ""]);
        let r = s.execute("roomschedule", &json!({}))?;
        assert_eq!((&r["rows"][0]["floor"], &r["rows"][0]["walls"], &r["rows"][1]["floor"]), (&json!("Oak"), &Value::Null, &Value::Null));

        let at = json!({"x": LIVING.0, "y": LIVING.1});
        s.execute("room", &json!({ "at": at, "name": "Lounge", "number": "110" }))?;
        assert_eq!(of(&s, "110")?[0], "Oak");
        s.execute("room", &json!({ "at": at, "name": "" }))?;
        s.execute("room", &json!({ "at": at, "name": "Living" }))?;
        assert_eq!(of(&s, "101")?, [""; 4]);
        s.execute("sheetset", &json!({}))?;
        let (_, t) = titled_on(s.doc()?, DEFAULT_LAYOUT, ROOM_TITLE).ok_or("no schedule")?;
        assert_eq!(t.cells[1].len(), 4, "the column went with the room");
        Ok(())
    }
}
