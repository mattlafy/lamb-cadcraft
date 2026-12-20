//! LAMB (fork, T734): the page's hidden text field, as data.
//!
//! `index.html` (with `?mobile=1`) keeps one hidden `<input>` that raises the phone's keyboard and
//! receives what is typed; everything else — the key toolbar, the command bar, modifiers, editing —
//! is the app's ([`cadcraft_ui_egui::phone`]). The two talk over two DOM `CustomEvent`s on the
//! document, whose details are JSON objects:
//!
//! - `cadcraft-field`, page → app: `{type, text, caret, rev, key, ctrl, alt, shift, shown}`, where
//!   `type` is `text`, `key`, `submit`, `escape`, `shown` or `paste`. `caret` is the field's
//!   `selectionStart`, in UTF-16 units as the DOM counts them; [`parse`] makes it characters.
//! - `cadcraft-field-state`, app → page: `{text, caret, rev, keyboard, paste, focusRects,
//!   keepFocus}`, sent only when it changes or carries a one-shot request. `caret` is in UTF-16
//!   units, `keyboard` is `"show"`, `"hide"` or `null`, and rectangles are `[x, y, w, h]` in CSS px
//!   relative to the canvas.
//!
//! This module is the conversion only, so it is tested on the host.

use cadcraft_ui_egui::phone::{FieldState, HostEvent, Keyboard};
use egui::{Key, Modifiers, Rect};
use serde_json::{Value, json};

/// The characters before the `units`-th UTF-16 unit of `text`.
fn chars_from_utf16(text: &str, units: usize) -> usize {
    let mut seen = 0;
    text.chars()
        .take_while(|c| {
            seen += c.len_utf16();
            seen <= units
        })
        .count()
}

/// The UTF-16 units before the `chars`-th character of `text`.
fn utf16_from_chars(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

/// What a `cadcraft-field` event's detail asks for, or `None` for an unknown type or key.
pub fn parse(detail: &Value) -> Option<HostEvent> {
    let text = || detail.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
    let flag = |name: &str| detail.get(name).and_then(Value::as_bool).unwrap_or(false);
    match detail.get("type")?.as_str()? {
        "text" => {
            let text = text();
            let units = detail.get("caret").and_then(Value::as_u64).map_or(usize::MAX, |c| usize::try_from(c).unwrap_or(usize::MAX));
            let caret = chars_from_utf16(&text, units);
            let rev = detail.get("rev").and_then(Value::as_u64).unwrap_or(0);
            Some(HostEvent::Text { text, caret, rev })
        }
        "key" => {
            let key = Key::from_name(detail.get("key")?.as_str()?)?;
            let ctrl = flag("ctrl");
            Some(HostEvent::Key { key, modifiers: Modifiers { alt: flag("alt"), ctrl, shift: flag("shift"), mac_cmd: false, command: ctrl } })
        }
        "submit" => Some(HostEvent::Submit),
        "escape" => Some(HostEvent::Escape),
        "shown" => Some(HostEvent::Shown(flag("shown"))),
        "paste" => Some(HostEvent::Paste(text())),
        _ => None,
    }
}

/// `r` as `[x, y, w, h]` in CSS px, `zoom` being egui's zoom factor (CSS px per point).
fn css_rect(r: &Rect, zoom: f32) -> [f32; 4] {
    [r.min.x, r.min.y, r.width(), r.height()].map(|v| v * zoom)
}

/// A `cadcraft-field-state` event's detail.
pub fn state_detail(state: &FieldState, zoom: f32) -> Value {
    let keyboard = state.keyboard.map(|k| match k {
        Keyboard::Show => "show",
        Keyboard::Hide => "hide",
    });
    let rects = |rects: &[Rect]| rects.iter().map(|r| css_rect(r, zoom)).collect::<Vec<_>>();
    json!({
        "text": state.text,
        "caret": utf16_from_chars(&state.text, state.caret),
        "rev": state.rev,
        "keyboard": keyboard,
        "paste": state.paste,
        "focusRects": rects(&state.focus_rects),
        "keepFocus": rects(&state.keep_focus),
    })
}

/// The detail to send this frame: one with a request in it always, any other only when it differs
/// from the last one sent.
pub fn to_send(sent: &mut Option<String>, state: &FieldState, zoom: f32) -> Option<String> {
    let detail = state_detail(state, zoom).to_string();
    let request = state.keyboard.is_some() || state.paste;
    if !request && sent.as_deref() == Some(detail.as_str()) {
        return None;
    }
    *sent = Some(detail.clone());
    Some(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn event(detail: Value) -> Option<HostEvent> {
        parse(&detail)
    }

    #[test]
    fn each_event_type_parses() {
        assert_eq!(
            event(json!({"type": "text", "text": "LINE", "caret": 2, "rev": 7})),
            Some(HostEvent::Text { text: "LINE".into(), caret: 2, rev: 7 })
        );
        let ctrl_z = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        assert_eq!(event(json!({"type": "key", "key": "z", "ctrl": true})), Some(HostEvent::Key { key: Key::Z, modifiers: ctrl_z }));
        assert_eq!(event(json!({"type": "key", "key": "Tab", "shift": true})), Some(HostEvent::Key { key: Key::Tab, modifiers: Modifiers::SHIFT }));
        assert_eq!(event(json!({"type": "key", "key": "ArrowUp"})), Some(HostEvent::Key { key: Key::ArrowUp, modifiers: Modifiers::NONE }));
        assert_eq!(event(json!({"type": "key", "key": "7", "alt": true})), Some(HostEvent::Key { key: Key::Num7, modifiers: Modifiers::ALT }));
        assert_eq!(event(json!({"type": "submit"})), Some(HostEvent::Submit));
        assert_eq!(event(json!({"type": "escape"})), Some(HostEvent::Escape));
        assert_eq!(event(json!({"type": "shown", "shown": true})), Some(HostEvent::Shown(true)));
        assert_eq!(event(json!({"type": "shown"})), Some(HostEvent::Shown(false)));
        assert_eq!(event(json!({"type": "paste", "text": "10,20"})), Some(HostEvent::Paste("10,20".into())));
        // A refused clipboard read answers with empty text, or none.
        assert_eq!(event(json!({"type": "paste"})), Some(HostEvent::Paste(String::new())));
    }

    #[test]
    fn an_unknown_type_or_key_is_ignored() {
        assert_eq!(event(json!({"type": "bogus"})), None);
        assert_eq!(event(json!({"text": "x"})), None);
        assert_eq!(event(json!({"type": "key", "key": "Dead"})), None);
        assert_eq!(event(json!({"type": "key"})), None);
        assert_eq!(event(json!("text")), None);
    }

    /// The DOM counts UTF-16 units; the app counts characters.
    #[test]
    fn the_caret_is_converted_between_utf16_units_and_characters() {
        // "ø" is one unit, "𝑥" two.
        let text = "aø𝑥b";
        assert_eq!(event(json!({"type": "text", "text": text, "caret": 4, "rev": 0})), Some(HostEvent::Text { text: text.into(), caret: 3, rev: 0 }));
        // A caret in the middle of a surrogate pair stays before it.
        assert_eq!(chars_from_utf16(text, 3), 2);
        // No caret: at the end.
        assert_eq!(event(json!({"type": "text", "text": text})), Some(HostEvent::Text { text: text.into(), caret: 4, rev: 0 }));
        let state = FieldState { text: text.into(), caret: 3, ..Default::default() };
        assert_eq!(state_detail(&state, 1.0)["caret"], 4);
    }

    #[test]
    fn rectangles_scale_with_the_zoom_factor() {
        let state = FieldState {
            keyboard: Some(Keyboard::Show),
            focus_rects: vec![Rect::from_min_size(pos2(10.0, 20.0), vec2(30.0, 40.0))],
            keep_focus: vec![Rect::from_min_size(pos2(0.0, 100.0), vec2(200.0, 50.0))],
            ..Default::default()
        };
        let detail = state_detail(&state, 2.0);
        assert_eq!(detail["focusRects"], json!([[20.0, 40.0, 60.0, 80.0]]));
        assert_eq!(detail["keepFocus"], json!([[0.0, 200.0, 400.0, 100.0]]));
        assert_eq!(detail["keyboard"], "show");
        assert_eq!(state_detail(&FieldState::default(), 1.0)["keyboard"], Value::Null);
    }

    #[test]
    fn state_is_sent_on_change_and_requests_always() {
        let mut sent = None;
        let plain = FieldState { text: "L".into(), caret: 1, rev: 1, ..Default::default() };
        assert!(to_send(&mut sent, &plain, 1.0).is_some());
        assert!(to_send(&mut sent, &plain, 1.0).is_none());
        let typed = FieldState { text: "LI".into(), caret: 2, rev: 2, ..plain.clone() };
        assert!(to_send(&mut sent, &typed, 1.0).is_some());
        // Two requests in a row are both sent.
        let paste = FieldState { paste: true, ..typed.clone() };
        assert!(to_send(&mut sent, &paste, 1.0).is_some());
        assert!(to_send(&mut sent, &paste, 1.0).is_some());
        let hide = FieldState { keyboard: Some(Keyboard::Hide), ..typed.clone() };
        assert!(to_send(&mut sent, &hide, 1.0).is_some());
        assert!(to_send(&mut sent, &hide, 1.0).is_some());
        assert!(to_send(&mut sent, &typed, 1.0).is_some());
        assert!(to_send(&mut sent, &typed, 1.0).is_none());
    }
}
