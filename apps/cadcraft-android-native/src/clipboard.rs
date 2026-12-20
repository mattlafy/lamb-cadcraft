//! LAMB (fork, T741): the app's copies and pastes through Android's clipboard.
//!
//! egui-winit's clipboard on Android is one inside the app, so its answers to `RequestPaste` are never
//! the system's. Out: every text the app copies is also sent as [`ToKotlin::ClipboardSet`]. In: a
//! `RequestPaste` (Edit ▸ Paste, the paste commands) becomes [`ToKotlin::ClipboardGet`], and Kotlin's
//! answer comes back as one `Event::Paste`; egui-winit's own `Paste` events are dropped. (Ctrl+V from
//! the keyboard reads the clipboard through the field's `paste` request, T739.) Android lets only the
//! app in front read the clipboard, which it is while the user asks for a paste.
//!
//! No JNI here: the shell sends the messages and feeds in the answers, so this is tested on any machine.

use crate::bridge::ToKotlin;

/// The most text sent to Android's clipboard. A copy travels in one Binder transaction, which fails
/// past about 1 MB; more stays on the app's own clipboard.
pub const MAX_BYTES: usize = 500_000;

/// How long an answer is taken after its request, in seconds. The app's paste waits up to 5 s for a
/// late answer (`clipboard::ANSWER_SECS` in ui-egui); one later than that would be taken for a new
/// Ctrl+V, so it is dropped well before.
pub const ANSWER_SECS: f64 = 4.0;

/// What the status line says when a copy is too large for Android's clipboard.
pub const TOO_LARGE: &str = "Copied inside CADCraft only: too large for Android's clipboard.";

/// The paste request out to Kotlin, if any.
#[derive(Debug, Default)]
pub struct Clipboard {
    next_id: u64,
    /// The request waiting for its answer, and when it was sent.
    waiting: Option<(u64, f64)>,
}

/// The message that puts `text` on Android's clipboard, or the status line's reason it stays inside.
pub fn copy(text: &str) -> Result<ToKotlin, &'static str> {
    if text.len() > MAX_BYTES { Err(TOO_LARGE) } else { Ok(ToKotlin::ClipboardSet { text: text.to_owned() }) }
}

/// Drop the `Paste` events egui-winit made from its in-app clipboard.
pub fn drop_in_app_pastes(events: &mut Vec<egui::Event>) {
    events.retain(|e| !matches!(e, egui::Event::Paste(_)));
}

impl Clipboard {
    /// The app asked for the clipboard at `now` (seconds): the message asking Kotlin for it. A request
    /// still unanswered is replaced.
    pub fn request(&mut self, now: f64) -> ToKotlin {
        let id = self.next_id;
        self.next_id += 1;
        self.waiting = Some((id, now));
        ToKotlin::ClipboardGet { id }
    }

    /// Kotlin's answer to request `id` at `now`: the `Paste` event for the app, once. An answer for
    /// another request, a second one, or one later than [`ANSWER_SECS`] gives nothing; so does an empty
    /// clipboard, and then the app pastes what it holds itself.
    pub fn answer(&mut self, id: u64, text: String, now: f64) -> Option<egui::Event> {
        let (waiting, sent) = self.waiting?;
        if waiting != id {
            return None;
        }
        self.waiting = None;
        (now - sent <= ANSWER_SECS && !text.is_empty()).then_some(egui::Event::Paste(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id_of(m: &ToKotlin) -> u64 {
        match m {
            ToKotlin::ClipboardGet { id } => *id,
            other => panic!("not a clipboardGet: {other:?}"),
        }
    }

    #[test]
    fn one_request_gives_exactly_one_paste() {
        let mut c = Clipboard::default();
        let id = id_of(&c.request(1.0));
        assert_eq!(c.answer(id, "10,20".into(), 1.1), Some(egui::Event::Paste("10,20".into())));
        assert_eq!(c.answer(id, "10,20".into(), 1.2), None, "a second answer pastes nothing");
    }

    #[test]
    fn the_in_app_answer_is_dropped() {
        let mut events = vec![egui::Event::Copy, egui::Event::Paste("in-app".into()), egui::Event::Text("a".into())];
        drop_in_app_pastes(&mut events);
        assert_eq!(events, [egui::Event::Copy, egui::Event::Text("a".into())]);
    }

    #[test]
    fn a_late_stale_or_missing_answer_pastes_nothing() {
        let mut c = Clipboard::default();
        let first = id_of(&c.request(0.0));
        // No answer came; the next request replaces it, and the first one's answer is stale.
        let second = id_of(&c.request(1.0));
        assert_ne!(first, second);
        assert_eq!(c.answer(first, "old".into(), 1.1), None);
        assert_eq!(c.answer(second, "late".into(), 1.0 + ANSWER_SECS + 0.1), None, "too late");
        assert_eq!(c.answer(second, "late".into(), 1.2), None, "and not taken afterwards");
        let third = id_of(&c.request(10.0));
        assert_eq!(c.answer(third, String::new(), 10.1), None, "an empty clipboard");
        assert_eq!(c.answer(99, "x".into(), 10.2), None, "no request out");
    }

    #[test]
    fn oversized_text_is_refused() {
        assert_eq!(copy("LINE"), Ok(ToKotlin::ClipboardSet { text: "LINE".into() }));
        assert_eq!(copy(&"x".repeat(MAX_BYTES)).map(|_| ()), Ok(()));
        assert_eq!(copy(&"x".repeat(MAX_BYTES + 1)), Err(TOO_LARGE));
        // Bytes, not characters: 'ø' is two.
        assert_eq!(copy(&"ø".repeat(MAX_BYTES / 2 + 1)), Err(TOO_LARGE));
    }
}
