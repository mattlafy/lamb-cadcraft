//! LAMB (fork, T739): the messages between the app and `CommandField`, the activity's hidden text field.
//!
//! Each way is one JSON object per call. Kotlin calls `nativeEvent(json)` (see `jni_glue`) with
//! [`ToRust`]; the app calls `hostCommand(json)` on the activity with [`ToKotlin`]. Carets are in UTF-16
//! units on the wire, as Android counts them, and in characters inside the app
//! ([`cadcraft_ui_egui::phone`]). Insets are in physical pixels on the wire and in points inside.
//!
//! Everything here is plain data, so it is built and tested on any machine; only `jni_glue` touches JNI.

use std::sync::Mutex;

use cadcraft_ui_egui::phone::{FieldState, HostEvent, Keyboard};
use egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};

use crate::documents::Answer;

/// A message from Kotlin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToRust {
    /// The field's whole text and caret (UTF-16 units) after an edit, and the last `rev` applied.
    Text { text: String, caret: usize, rev: u64 },
    /// A key the field does not edit with, by egui's name for it (`Tab`, `ArrowUp`, `Z`, `F2`).
    Key {
        name: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        alt: bool,
        #[serde(default)]
        shift: bool,
    },
    /// The keyboard's Send or Enter.
    Submit,
    /// Back with the keyboard hidden, or a physical Escape.
    Escape,
    /// The on-screen keyboard is now shown or hidden.
    Shown { on: bool },
    /// The clipboard's text, answering [`ToKotlin::Field`]'s `paste`.
    Paste {
        #[serde(default)]
        text: String,
    },
    /// The system bars, display cutout and keyboard together, in physical pixels.
    Insets { left: f32, top: f32, right: f32, bottom: f32 },
    /// T740: the document chosen for request `id`, copied to `path`; `writable` when it can be written back.
    Picked { id: u64, path: String, uri: String, writable: bool },
    /// T740: request `id`'s dialog was cancelled or failed.
    Cancelled { id: u64 },
    /// T740: publish `id` finished.
    Published {
        id: u64,
        ok: bool,
        #[serde(default)]
        error: String,
    },
    /// T741: the activity was paused (`onPause`); Android may stop the app from here on.
    Paused,
    /// T741: Android's clipboard text for request `id` ([`ToKotlin::ClipboardGet`]); empty when it holds none.
    Clipboard {
        id: u64,
        #[serde(default)]
        text: String,
    },
}

/// A message to Kotlin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToKotlin {
    /// What the field should hold, and what to do with the keyboard (`show`, `hide` or nothing).
    Field { text: String, caret: usize, rev: u64, keyboard: Option<String>, paste: bool },
    /// T740: `ACTION_OPEN_DOCUMENT` for request `id`; the copy goes in `dir`. `kind`: `drawing`, `pdf`, `plotstyle`, `lisp`, `pgp`.
    #[serde(rename = "pickOpen")]
    PickOpen { id: u64, kind: String, dir: String },
    /// T740: `ACTION_CREATE_DOCUMENT` named `name` for request `id`; the app writes `dir/<the name chosen>`.
    #[serde(rename = "pickSave")]
    PickSave { id: u64, name: String, dir: String },
    /// T740: copy the file at `path` over the document `uri` (mode `"wt"`), answering `published`.
    Publish { id: u64, path: String, uri: String },
    /// T741: put `text` on Android's clipboard.
    #[serde(rename = "clipboardSet")]
    ClipboardSet { text: String },
    /// T741: read Android's clipboard and answer [`ToRust::Clipboard`] with `id`.
    #[serde(rename = "clipboardGet")]
    ClipboardGet { id: u64 },
}

/// What a message from Kotlin means to the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Host(HostEvent),
    /// Safe-area insets in physical pixels, `[left, top, right, bottom]`; [`points`] makes them egui's.
    Insets([f32; 4]),
    /// T740: an answer about a document request or publish.
    Document(crate::documents::Answer),
    /// T741: the activity was paused: save now.
    Paused,
    /// T741: the clipboard's text for request `id`.
    Clipboard {
        id: u64,
        text: String,
    },
}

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

/// What `json` asks the app for; `None` (and a log line) for a malformed message or an unknown key.
pub fn parse(json: &str) -> Option<Incoming> {
    let message: ToRust = match serde_json::from_str(json) {
        Ok(m) => m,
        Err(error) => {
            log::warn!("CommandField: ignored {json:?}: {error}");
            return None;
        }
    };
    Some(match message {
        ToRust::Text { text, caret, rev } => {
            let caret = chars_from_utf16(&text, caret);
            Incoming::Host(HostEvent::Text { text, caret, rev })
        }
        ToRust::Key { name, ctrl, alt, shift } => {
            let Some(key) = Key::from_name(&name) else {
                log::warn!("CommandField: unknown key {name:?}");
                return None;
            };
            Incoming::Host(HostEvent::Key { key, modifiers: Modifiers { alt, ctrl, shift, mac_cmd: false, command: ctrl } })
        }
        ToRust::Submit => Incoming::Host(HostEvent::Submit),
        ToRust::Escape => Incoming::Host(HostEvent::Escape),
        ToRust::Shown { on } => Incoming::Host(HostEvent::Shown(on)),
        ToRust::Paste { text } => Incoming::Host(HostEvent::Paste(text)),
        ToRust::Insets { left, top, right, bottom } => Incoming::Insets([left, top, right, bottom]),
        ToRust::Picked { id, path, uri, writable } => Incoming::Document(Answer::Picked { id, path, uri, writable }),
        ToRust::Cancelled { id } => Incoming::Document(Answer::Cancelled { id }),
        ToRust::Published { id, ok, error } => Incoming::Document(Answer::Published { id, ok, error }),
        ToRust::Paused => Incoming::Paused,
        ToRust::Clipboard { id, text } => Incoming::Clipboard { id, text },
    })
}

/// Insets in physical pixels as egui's safe area in points; never negative.
pub fn points([left, top, right, bottom]: [f32; 4], pixels_per_point: f32) -> egui::SafeAreaInsets {
    let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    let p = |v: f32| if v.is_finite() { (v / ppp).max(0.0) } else { 0.0 };
    egui::SafeAreaInsets(egui::epaint::MarginF32 { left: p(left), right: p(right), top: p(top), bottom: p(bottom) })
}

/// The `field` message for `state`.
pub fn field_message(state: &FieldState) -> ToKotlin {
    let keyboard = state.keyboard.map(|k| match k {
        Keyboard::Show => "show".to_owned(),
        Keyboard::Hide => "hide".to_owned(),
    });
    ToKotlin::Field { text: state.text.clone(), caret: utf16_from_chars(&state.text, state.caret), rev: state.rev, keyboard, paste: state.paste }
}

/// The JSON to send this frame: always when it carries a request, otherwise only when it differs from
/// the last one sent.
pub fn to_send(sent: &mut Option<String>, state: &FieldState) -> Option<String> {
    let json = serde_json::to_string(&field_message(state)).ok()?;
    let request = state.keyboard.is_some() || state.paste;
    if !request && sent.as_deref() == Some(json.as_str()) {
        return None;
    }
    *sent = Some(json.clone());
    Some(json)
}

/// Messages from Kotlin, in the order they came, until the app's next frame takes them.
static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Called on Android's UI thread for each message.
pub fn push(json: String) {
    QUEUE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(json);
}

/// Everything sent since the last call, in order.
pub fn drain() -> Vec<String> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(json: &str) -> Option<HostEvent> {
        match parse(json)? {
            Incoming::Host(e) => Some(e),
            Incoming::Insets(_) | Incoming::Document(_) | Incoming::Paused | Incoming::Clipboard { .. } => None,
        }
    }

    #[test]
    fn every_message_round_trips() {
        let all = [
            ToRust::Text { text: "LINE".into(), caret: 4, rev: 3 },
            ToRust::Key { name: "Z".into(), ctrl: true, alt: false, shift: false },
            ToRust::Submit,
            ToRust::Escape,
            ToRust::Shown { on: true },
            ToRust::Paste { text: "10,20".into() },
            ToRust::Insets { left: 0.0, top: 63.0, right: 0.0, bottom: 840.0 },
            ToRust::Picked { id: 4, path: "/d/docs/0/a.dxf".into(), uri: "content://a".into(), writable: true },
            ToRust::Cancelled { id: 5 },
            ToRust::Published { id: 6, ok: false, error: "denied".into() },
            ToRust::Paused,
            ToRust::Clipboard { id: 7, text: "a\nb".into() },
        ];
        for m in all {
            let json = serde_json::to_string(&m).unwrap_or_default();
            assert_eq!(serde_json::from_str::<ToRust>(&json).ok(), Some(m), "{json}");
        }
        let field = ToKotlin::Field { text: "L".into(), caret: 1, rev: 2, keyboard: Some("show".into()), paste: false };
        let json = serde_json::to_string(&field).unwrap_or_default();
        assert_eq!(serde_json::from_str::<ToKotlin>(&json).ok(), Some(field));
        assert!(json.contains(r#""type":"field""#), "{json}");
        let open = serde_json::to_string(&ToKotlin::PickOpen { id: 1, kind: "drawing".into(), dir: "/d".into() }).unwrap_or_default();
        assert!(open.contains(r#""type":"pickOpen""#), "{open}");
        let save = serde_json::to_string(&ToKotlin::PickSave { id: 1, name: "a.pdf".into(), dir: "/d".into() }).unwrap_or_default();
        assert!(save.contains(r#""type":"pickSave""#), "{save}");
        let set = serde_json::to_string(&ToKotlin::ClipboardSet { text: "x".into() }).unwrap_or_default();
        assert_eq!(set, r#"{"type":"clipboardSet","text":"x"}"#);
        let get = serde_json::to_string(&ToKotlin::ClipboardGet { id: 2 }).unwrap_or_default();
        assert_eq!(get, r#"{"type":"clipboardGet","id":2}"#);
        assert_eq!(parse(r#"{"type":"paused"}"#), Some(Incoming::Paused));
        assert_eq!(parse(r#"{"type":"clipboard","id":2}"#), Some(Incoming::Clipboard { id: 2, text: String::new() }));
        assert_eq!(
            parse(r#"{"type":"published","id":3,"ok":true}"#),
            Some(Incoming::Document(Answer::Published { id: 3, ok: true, error: String::new() }))
        );
    }

    #[test]
    fn each_message_becomes_its_event() {
        assert_eq!(host(r#"{"type":"text","text":"LINE","caret":2,"rev":7}"#), Some(HostEvent::Text { text: "LINE".into(), caret: 2, rev: 7 }));
        let ctrl_z = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        assert_eq!(host(r#"{"type":"key","name":"Z","ctrl":true}"#), Some(HostEvent::Key { key: Key::Z, modifiers: ctrl_z }));
        assert_eq!(host(r#"{"type":"key","name":"Tab","shift":true}"#), Some(HostEvent::Key { key: Key::Tab, modifiers: Modifiers::SHIFT }));
        assert_eq!(host(r#"{"type":"key","name":"F2"}"#), Some(HostEvent::Key { key: Key::F2, modifiers: Modifiers::NONE }));
        assert_eq!(host(r#"{"type":"submit"}"#), Some(HostEvent::Submit));
        assert_eq!(host(r#"{"type":"escape"}"#), Some(HostEvent::Escape));
        assert_eq!(host(r#"{"type":"shown","on":true}"#), Some(HostEvent::Shown(true)));
        assert_eq!(host(r#"{"type":"paste"}"#), Some(HostEvent::Paste(String::new())));
    }

    #[test]
    fn a_bad_message_is_ignored() {
        for bad in [
            "",
            "not json",
            r#"{"type":"bogus"}"#,
            r#"{"text":"x"}"#,
            r#"{"type":"key","name":"Dead"}"#,
            r#"{"type":"key"}"#,
            r#"{"type":"text","text":"x","caret":-1,"rev":0}"#,
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    /// Android counts UTF-16 units; the app counts characters.
    #[test]
    fn carets_are_converted_between_utf16_units_and_characters() {
        // "ø" is one unit, "𝑥" two.
        let text = "aø𝑥b";
        let json = serde_json::to_string(&ToRust::Text { text: text.into(), caret: 4, rev: 0 }).unwrap_or_default();
        assert_eq!(host(&json), Some(HostEvent::Text { text: text.into(), caret: 3, rev: 0 }));
        let state = FieldState { text: text.into(), caret: 3, ..Default::default() };
        assert!(matches!(field_message(&state), ToKotlin::Field { caret: 4, .. }));
    }

    #[test]
    fn pixel_insets_become_points() {
        let Some(Incoming::Insets(px)) = parse(r#"{"type":"insets","left":0,"top":126,"right":10.5,"bottom":1680}"#) else {
            panic!("insets expected");
        };
        let i = points(px, 2.625);
        assert_eq!((i.0.left, i.0.top, i.0.right, i.0.bottom), (0.0, 48.0, 4.0, 640.0));
        let odd = points([-5.0, f32::NAN, 3.0, 3.0], 0.0);
        assert_eq!((odd.0.left, odd.0.top, odd.0.right), (0.0, 0.0, 3.0), "no negative, no NaN, no division by zero");
    }

    #[test]
    fn the_queue_keeps_order() {
        drain();
        for n in 0..5 {
            push(format!(r#"{{"type":"text","text":"{n}","caret":1,"rev":0}}"#));
        }
        let got: Vec<_> = drain().iter().filter_map(|j| host(j)).collect();
        let want: Vec<_> = (0..5).map(|n| HostEvent::Text { text: n.to_string(), caret: 1, rev: 0 }).collect();
        assert_eq!(got, want);
        assert!(drain().is_empty());
    }

    #[test]
    fn state_is_sent_on_change_and_with_every_request() {
        let mut sent = None;
        let state = FieldState { text: "L".into(), caret: 1, ..Default::default() };
        assert!(to_send(&mut sent, &state).is_some());
        assert!(to_send(&mut sent, &state).is_none(), "unchanged");
        let show = FieldState { keyboard: Some(Keyboard::Show), ..state.clone() };
        assert!(to_send(&mut sent, &show).is_some_and(|j| j.contains(r#""keyboard":"show""#)));
        assert!(to_send(&mut sent, &show).is_some(), "a request is sent every time");
    }
}
