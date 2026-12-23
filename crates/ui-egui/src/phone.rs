//! LAMB (fork, T737): the phone layout's key toolbar, and the interface that joins the app to the
//! hidden text field a host types into.
//!
//! The interface is data both ways and is polled; there are no callbacks. Each frame a host:
//!
//! 1. gives [`CadApp::phone_event`] what its field and on-screen keyboard did, and asks egui for a
//!    repaint when there was anything;
//! 2. calls [`CadApp::phone_hook`] first in its `raw_input_hook`, before [`CadApp::touch_hook`];
//! 3. after [`CadApp::ui`] takes [`CadApp::take_field_state`] and applies it to its field.
//!
//! The text belongs to the app. [`FieldState::rev`] goes up whenever the app's text or caret is not
//! what the field holds; the host writes the field only for a new `rev`, and stamps its events with
//! the last one it applied. A [`HostEvent::Text`] with an older one was typed into text the app has
//! replaced, and is dropped.

use std::collections::VecDeque;

use egui::{Event, Key, Modifiers, Rect, Sense, Stroke, SurrenderFocusOn, pos2, vec2};

use crate::CadApp;
use crate::theme::Tokens;

/// What a host's hidden text field and on-screen keyboard did.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// The field's whole text and its caret (in characters, not bytes or UTF-16 units) after an
    /// edit, and the last [`FieldState::rev`] the host applied.
    Text { text: String, caret: usize, rev: u64 },
    /// A key or chord the field does not edit with: Tab, the arrows, Ctrl and Alt chords.
    Key { key: Key, modifiers: Modifiers },
    /// The keyboard's Enter, Send or Done.
    Submit,
    /// Escape, or the system's Back.
    Escape,
    /// The on-screen keyboard is now shown or hidden, whoever did it.
    Shown(bool),
    /// The system clipboard's text, the answer to [`FieldState::paste`]; empty when it can't be read.
    Paste(String),
}

/// What the host is asked to do with its on-screen keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    Show,
    Hide,
}

/// What a host applies to its field after a frame. Rectangles are in egui points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldState {
    pub text: String,
    /// In characters.
    pub caret: usize,
    pub rev: u64,
    /// One-shot: given once for each request.
    pub keyboard: Option<Keyboard>,
    /// One-shot: the host reads the system clipboard and answers with [`HostEvent::Paste`].
    pub paste: bool,
    /// Where a tap opens the keyboard: a host that needs a real gesture for that focuses its field
    /// on a press inside one.
    pub focus_rects: Vec<Rect>,
    /// Where a touch must not move the host's own focus.
    pub keep_focus: Vec<Rect>,
}

/// What the field holds before the text typed into an egui text box, so that a Backspace there has
/// something to erase.
const SEED: &str = "\u{200B}";

/// The toolbar's keys, in drawing order: two rows of seven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cap {
    Key(Key),
    Ctrl,
    Alt,
    Shift,
    Keyboard,
}

/// Each key with its cap and its accessible name.
const CAPS: [[(Cap, &str, &str); 7]; 2] = [
    [
        (Cap::Key(Key::Escape), "Esc", "Escape"),
        (Cap::Key(Key::Tab), "Tab", "Tab"),
        (Cap::Ctrl, "Ctrl", "Ctrl"),
        (Cap::Alt, "Alt", "Alt"),
        (Cap::Shift, "Shift", "Shift"),
        (Cap::Key(Key::Backspace), "⌫", "Backspace"),
        (Cap::Key(Key::Delete), "Del", "Delete Key"),
    ],
    [
        (Cap::Key(Key::Enter), "↵", "Enter Key"),
        (Cap::Key(Key::ArrowLeft), "←", "Left Arrow"),
        (Cap::Key(Key::ArrowUp), "↑", "Up Arrow"),
        (Cap::Key(Key::ArrowDown), "↓", "Down Arrow"),
        (Cap::Key(Key::ArrowRight), "→", "Right Arrow"),
        (Cap::Key(Key::Space), "Space", "Space Bar"),
        (Cap::Keyboard, "⌨", "Keyboard"),
    ],
];

const CAP_H: f32 = 38.0;
const GAP: f32 = 4.0;
/// LAMB (fork, T746): the narrowest key that one row of all the keys may have.
const ONE_ROW_MIN_W: f32 = 40.0;

/// LAMB (fork, T746): below this many points of height the phone layout is cramped — in landscape
/// with the on-screen keyboard open — and keeps only the drawing, its command line and one row of keys.
pub(crate) const CRAMPED_H: f32 = 320.0;

/// Whether the phone layout is cramped now: the bars and the mobile panels give their room to the
/// drawing. A rule on height, so a short split-screen window gets it too.
pub(crate) fn cramped(app: &CadApp, ctx: &egui::Context) -> bool {
    app.phone_layout() && ctx.content_rect().height() < CRAMPED_H
}

/// LAMB (fork, T750): the room between a dialog and the edges of the phone's content rect.
const DIALOG_GAP: f32 = 8.0;
/// LAMB (fork, T750): the widest a dialog gets on a phone held sideways, about its desktop width.
const DIALOG_MAX_W: f32 = 480.0;

/// LAMB (fork, T750): `window` as the phone layout shows it: inside the content rect, which ends
/// where the on-screen keyboard starts, as tall as its contents, and scrolling when they do not fit.
/// Off the phone layout it is returned unchanged. Its contents end with [`follow_focus`].
pub(crate) fn fit_window<'a>(app_is_phone: bool, ctx: &egui::Context, window: egui::Window<'a>) -> egui::Window<'a> {
    if !app_is_phone {
        return window;
    }
    let room = ctx.content_rect().shrink(DIALOG_GAP);
    let size = vec2(room.width().min(DIALOG_MAX_W), room.height());
    // The minimum gives the contents all the room again after the keyboard closes (egui keeps the
    // smaller size otherwise); the window still takes only what they use.
    window.auto_sized().vscroll(true).constrain_to(room).min_size(size).max_size(size)
}

/// LAMB (fork, T750): when the screen gets shorter, scroll the window `ui` is in to the text being
/// edited in it. Called after the window's last widget; does nothing where nothing scrolls.
pub(crate) fn follow_focus(app_is_phone: bool, ui: &egui::Ui) {
    if !app_is_phone {
        return;
    }
    let ctx = ui.ctx();
    let height = ctx.content_rect().height();
    let key = egui::Id::unique("cc_phone_dialog_height").with(ui.layer_id().id);
    let before: Option<f32> = ctx.data_mut(|d| {
        let before = d.get_temp(key);
        d.insert_temp(key, height);
        before
    });
    if before.is_none_or(|b| height >= b) || !ctx.text_edit_focused() {
        return;
    }
    let Some(field) = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)) else { return };
    if field.layer_id == ui.layer_id() {
        // A field of many lines may be taller than the window: its caret is what must show.
        let caret = ctx.output(|o| o.ime.as_ref().map(|ime| ime.cursor_rect)).filter(|c| field.rect.intersects(*c));
        ui.scroll_to_rect(caret.unwrap_or(field.rect), None);
    }
}

/// LAMB (fork, T750): `width` for the contents of a dialog framed by `frame`, or what the phone's
/// screen leaves for them when that is less.
pub(crate) fn fit_width(app_is_phone: bool, ctx: &egui::Context, frame: &egui::Frame, width: f32) -> f32 {
    if app_is_phone { width.min(ctx.content_rect().width() - 2.0 * DIALOG_GAP - frame.total_margin().sum().x).max(0.0) } else { width }
}

/// LAMB (fork, T750): the height the phone's screen leaves for the contents of a dialog framed by `frame`.
pub(crate) fn dialog_height(ctx: &egui::Context, frame: &egui::Frame) -> f32 {
    (ctx.content_rect().height() - 2.0 * DIALOG_GAP - frame.total_margin().sum().y).max(0.0)
}

/// LAMB (fork, T784): a list and the details of what is chosen in it. Off the phone layout `desktop`
/// places the two ([`beside`], [`columns`]); on a phone the list, as tall as [`list_height`] lets it
/// be, is above the details, and both have the window's width. Both work on `state`.
pub(crate) fn panes<S, L, D>(
    app_is_phone: bool,
    ui: &mut egui::Ui,
    state: &mut S,
    list: L,
    details: D,
    desktop: impl FnOnce(&mut egui::Ui, &mut S, L, D),
) where
    L: FnOnce(&mut egui::Ui, &mut S),
    D: FnOnce(&mut egui::Ui, &mut S),
{
    if app_is_phone {
        list(ui, state);
        ui.add_space(6.0);
        details(ui, state);
    } else {
        desktop(ui, state, list, details);
    }
}

/// LAMB (fork, T784): [`panes`] off the phone: the list, then the details' own columns, in one row.
pub(crate) fn beside<S>(ui: &mut egui::Ui, state: &mut S, list: impl FnOnce(&mut egui::Ui, &mut S), details: impl FnOnce(&mut egui::Ui, &mut S)) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| list(ui, state));
        details(ui, state);
    });
}

/// LAMB (fork, T784): [`panes`] off the phone: two columns of one width.
pub(crate) fn columns<S>(ui: &mut egui::Ui, state: &mut S, list: impl FnOnce(&mut egui::Ui, &mut S), details: impl FnOnce(&mut egui::Ui, &mut S)) {
    ui.columns(2, |cols| {
        let [left, right] = cols else { return };
        list(left, state);
        details(right, state);
    });
}

/// LAMB (fork, T784): how tall a list that scrolls by itself gets: `height`, or a third of a phone's screen.
pub(crate) fn list_height(app_is_phone: bool, ctx: &egui::Context, height: f32) -> f32 {
    if app_is_phone { ctx.content_rect().height() / 3.0 } else { height }
}

/// LAMB (fork, T784): a part of a dialog that scrolls by itself in `scroll`, except on a phone, where
/// the window scrolls as a whole.
pub(crate) fn part(app_is_phone: bool, ui: &mut egui::Ui, scroll: egui::ScrollArea, add: impl FnOnce(&mut egui::Ui)) {
    if app_is_phone {
        ui.vertical(add);
    } else {
        scroll.show(ui, add);
    }
}

/// LAMB (fork, T784): the rows of `grid`, each a label and its field; on a phone the field is under its label.
pub(crate) fn rows(app_is_phone: bool, ui: &mut egui::Ui, grid: egui::Grid, add: impl FnOnce(&mut egui::Ui)) {
    if app_is_phone {
        ui.vertical(add);
    } else {
        grid.show(ui, add);
    }
}

/// LAMB (fork, T784): a column of buttons, or as many beside each other as a phone's screen takes.
pub(crate) fn buttons(app_is_phone: bool, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    if app_is_phone {
        ui.horizontal_wrapped(add);
    } else {
        ui.vertical(add);
    }
}

/// Something to handle at the next [`CadApp::phone_hook`], in the order it came.
#[derive(Debug)]
enum Item {
    Host(HostEvent),
    /// A tap on one of the toolbar's keys.
    Tap(Key),
}

/// The key toolbar, and what is known of the host's field.
#[derive(Default)]
pub struct PhoneState {
    /// Whether the host's field also types into egui's text boxes; off where the host's egui backend
    /// does that itself, as eframe's does in a browser.
    pub serves_widgets: bool,
    queue: VecDeque<Item>,
    /// Events went into the raw input and no UI pass has read them yet. The command line's text
    /// waits for that: it is set directly, and would overtake them.
    in_flight: bool,
    /// The text box the field types into; `None` is the command line.
    widget: Option<egui::Id>,
    /// What the field should hold: the command line's text, or [`SEED`] and what was typed into
    /// `widget` since.
    text: String,
    caret: usize,
    /// The text and caret the host's field holds once it has applied `rev`.
    host: (String, usize),
    rev: u64,
    /// The toolbar's one-shot modifiers.
    ctrl: bool,
    alt: bool,
    shift: bool,
    shown: bool,
    /// `shown` as the last frame ended: a host may open the keyboard on the very press of ⌨.
    shown_last_frame: bool,
    /// `shown_last_frame` as ⌨ was pressed.
    shown_at_press: Option<bool>,
    keyboard: Option<Keyboard>,
    paste: bool,
    /// The text box last seen with the keyboard, to notice when that changes.
    text_box: Option<egui::Id>,
    /// The widget kept focused through a tap on the toolbar.
    kept: Option<egui::Id>,
    toolbar: Option<Rect>,
    /// Where the toolbar's keys that open the keyboard are.
    opening: Vec<Rect>,
}

impl PhoneState {
    /// Ask the host to show or hide its keyboard; the last request in a frame counts.
    pub(crate) fn ask(&mut self, keyboard: Keyboard) {
        self.keyboard = Some(keyboard);
    }

    /// LAMB (fork, T750): the caret in the command line's text `buffer`, in characters; `None` while
    /// the field types elsewhere or has not taken `buffer` in yet.
    pub(crate) fn command_caret(&self, buffer: &str) -> Option<usize> {
        (self.widget.is_none() && self.text == buffer).then(|| self.caret.min(buffer.chars().count()))
    }

    /// A frame's input is about to be read.
    pub(crate) fn frame_begin(&mut self) {
        self.in_flight = false;
    }

    fn sticky(&self) -> Modifiers {
        Modifiers { alt: self.alt, ctrl: self.ctrl, shift: self.shift, mac_cmd: false, command: self.ctrl }
    }

    fn clear_sticky(&mut self) {
        (self.ctrl, self.alt, self.shift) = (false, false, false);
    }

    /// Put `key` into the frame's input, and spend the toolbar's modifiers on it. Ctrl+C, Ctrl+X and
    /// Ctrl+V are clipboard events to the app, never key presses; with Shift they are keys.
    fn press(&mut self, raw: &mut egui::RawInput, key: Key, modifiers: Modifiers) {
        let modifiers = modifiers | self.sticky();
        self.clear_sticky();
        self.in_flight = true;
        if modifiers.command && !modifiers.alt && !modifiers.shift {
            match key {
                Key::C => return raw.events.push(Event::Copy),
                Key::X => return raw.events.push(Event::Cut),
                Key::V => {
                    self.paste = true;
                    return;
                }
                _ => {}
            }
        }
        raw.events.extend(stroke(key, modifiers));
    }
}

/// `key` pressed and let go: a key left down would make its next press a repeat.
fn stroke(key: Key, modifiers: Modifiers) -> [Event; 2] {
    [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers })
}

/// The input that makes the change from `old` to `new` in the focused text box: a Backspace for each
/// character gone from the end, then the new ones as one text.
pub fn edit_events(old: &str, new: &str) -> Vec<Event> {
    let same = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
    let mut events: Vec<Event> = (same..old.chars().count()).flat_map(|_| stroke(Key::Backspace, Modifiers::NONE)).collect();
    let text: String = new.chars().skip(same).filter(|c| !SEED.contains(*c)).collect();
    if !text.is_empty() {
        events.push(Event::Text(text));
    }
    events
}

/// The key whose ASCII letter or digit `new` has and `old` has not, when that is the only change.
fn typed_key(old: &str, new: &str) -> Option<Key> {
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    if new.len() != old.len() + 1 {
        return None;
    }
    let same = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let typed = new.get(same).filter(|c| c.is_ascii_alphanumeric())?;
    (old.get(same..) == new.get(same + 1..)).then(|| Key::from_name(&typed.to_ascii_uppercase().to_string())).flatten()
}

impl CadApp {
    /// Take in what the host's field or keyboard did, for the next [`Self::phone_hook`].
    pub fn phone_event(&mut self, e: HostEvent) {
        match e {
            HostEvent::Shown(on) => self.phone.shown = on,
            e => self.phone.queue.push_back(Item::Host(e)),
        }
    }

    /// Apply the host's events and the toolbar's taps: text goes to the command line or the focused
    /// text box, keys into this frame's input. The first thing in a host's `raw_input_hook`.
    /// [`Self::raw_input_hook`] calls it as well, so the toolbar works on a host that does not.
    pub fn phone_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if raw.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        self.sync_field(ctx);
        while let Some(item) = self.phone.queue.pop_front() {
            if self.phone.in_flight && self.sets_command_text(ctx, &item) {
                self.phone.queue.push_front(item);
                ctx.request_repaint();
                break;
            }
            match item {
                Item::Host(HostEvent::Text { text, caret, rev }) => self.field_text(ctx, raw, text, caret, rev),
                Item::Host(HostEvent::Key { key, modifiers }) => {
                    self.phone.press(raw, key, modifiers);
                    self.reseed();
                }
                Item::Host(HostEvent::Submit) | Item::Tap(Key::Enter) => self.phone_enter(ctx, raw),
                Item::Host(HostEvent::Escape) | Item::Tap(Key::Escape) => {
                    self.phone.clear_sticky();
                    self.phone.press(raw, Key::Escape, Modifiers::NONE);
                    self.phone.ask(Keyboard::Hide);
                }
                Item::Host(HostEvent::Paste(text)) => {
                    raw.events.push(Event::Paste(text));
                    self.phone.in_flight = true;
                }
                Item::Host(HostEvent::Shown(on)) => self.phone.shown = on,
                Item::Tap(key) => self.toolbar_key(ctx, raw, key),
            }
            self.sync_field(ctx);
        }
    }

    /// What the host's field should show and do now. `keyboard` and `paste` are given once.
    pub fn take_field_state(&mut self, ctx: &egui::Context) -> FieldState {
        self.sync_field(ctx);
        let text_box = ctx.memory(|m| m.focused()).filter(|_| ctx.text_edit_focused());
        if self.phone.text_box != text_box {
            if self.phone.serves_widgets {
                // What a tap or a key asked for in this frame stands.
                let change = if text_box.is_some() { Keyboard::Show } else { Keyboard::Hide };
                self.phone.keyboard.get_or_insert(change);
            }
            self.phone.text_box = text_box;
        }
        let mut state = FieldState {
            text: self.phone.text.clone(),
            caret: self.phone.caret,
            rev: self.phone.rev,
            keyboard: self.phone.keyboard.take(),
            paste: std::mem::take(&mut self.phone.paste),
            ..Default::default()
        };
        if self.phone_layout() {
            state.keep_focus.extend(self.phone.toolbar);
            state.focus_rects.clone_from(&self.phone.opening);
            // Under a dialog or a menu a tap there is not the command line's.
            if self.shows_drawing() && !crate::framework::overlay_open(self, ctx) {
                state.focus_rects.extend(self.cmd.tap_rect);
                state.focus_rects.extend(&self.cmd.value_boxes);
            }
        }
        state
    }

    /// Whether `item` changes the command line's text directly, rather than through the frame's input.
    fn sets_command_text(&self, ctx: &egui::Context, item: &Item) -> bool {
        match item {
            Item::Host(HostEvent::Text { .. }) => self.phone.widget.is_none(),
            Item::Tap(Key::Backspace | Key::Delete | Key::ArrowLeft | Key::ArrowRight | Key::Space) => !crate::framework::widget_has_keyboard(ctx),
            _ => false,
        }
    }

    /// Follow the text the field stands for, and raise `rev` when the host's field differs from it.
    fn sync_field(&mut self, ctx: &egui::Context) {
        let phone = &mut self.phone;
        let widget = ctx.memory(|m| m.focused()).filter(|_| phone.serves_widgets && crate::framework::widget_has_keyboard(ctx));
        if widget.is_some() {
            if phone.widget != widget {
                (phone.text, phone.caret) = (SEED.into(), 1);
            }
        } else if phone.text != self.cmd.buffer {
            phone.text.clone_from(&self.cmd.buffer);
            phone.caret = phone.text.chars().count();
        }
        phone.widget = widget;
        if phone.host.0 != phone.text || phone.host.1 != phone.caret {
            phone.host = (phone.text.clone(), phone.caret);
            phone.rev += 1;
        }
    }

    /// The field starts over after a key that may have moved the text box's caret.
    fn reseed(&mut self) {
        if self.phone.widget.is_some() {
            (self.phone.text, self.phone.caret) = (SEED.into(), 1);
        }
    }

    /// The host's field now holds `text`.
    fn field_text(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput, text: String, caret: usize, rev: u64) {
        if rev < self.phone.rev {
            return;
        }
        let caret = caret.min(text.chars().count());
        let before = std::mem::replace(&mut self.phone.host, (text.clone(), caret)).0;
        if (self.phone.ctrl || self.phone.alt)
            && let Some(key) = typed_key(&before, &text)
        {
            // The app's text stays; the field, which has the letter, gets it back with a new `rev`.
            self.phone.press(raw, key, Modifiers::NONE);
            return;
        }
        if self.phone.widget.is_none() {
            self.phone.text.clone_from(&text);
            self.phone.caret = caret;
            crate::cmdline::set_live_text(self, text);
            ctx.request_repaint();
            return;
        }
        let events = edit_events(&before, &text);
        self.phone.in_flight |= !events.is_empty();
        raw.events.extend(events);
        if text.starts_with(SEED) {
            (self.phone.text, self.phone.caret) = (text, caret);
        } else {
            self.reseed();
        }
    }

    /// Enter: the command line takes its text and the keyboard goes; a text box just gets the key.
    fn phone_enter(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if crate::framework::widget_has_keyboard(ctx) {
            self.phone.press(raw, Key::Enter, Modifiers::NONE);
            self.reseed();
        } else {
            self.phone.clear_sticky();
            self.phone.press(raw, Key::Enter, Modifiers::NONE);
            self.phone.ask(Keyboard::Hide);
        }
    }

    /// A tap on one of the toolbar's keys other than Esc and ↵.
    fn toolbar_key(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput, key: Key) {
        if crate::framework::widget_has_keyboard(ctx) {
            let chord = self.phone.ctrl || self.phone.alt;
            self.phone.press(raw, key, Modifiers::NONE);
            if key == Key::Space && !chord {
                raw.events.push(Event::Text(" ".into()));
            }
            self.reseed();
            return;
        }
        let mut text: Vec<char> = self.phone.text.chars().collect();
        let mut caret = self.phone.caret.min(text.len());
        match key {
            Key::Backspace if caret > 0 => {
                caret -= 1;
                text.remove(caret);
            }
            Key::Delete if caret < text.len() => {
                text.remove(caret);
            }
            Key::ArrowLeft => caret = caret.saturating_sub(1),
            Key::ArrowRight => caret = (caret + 1).min(text.len()),
            Key::Space => {
                text.insert(caret, ' ');
                caret += 1;
            }
            Key::Backspace | Key::Delete => {}
            _ => return self.phone.press(raw, key, Modifiers::NONE),
        }
        self.phone.clear_sticky();
        let text: String = text.into_iter().collect();
        self.phone.text.clone_from(&text);
        self.phone.caret = caret;
        if self.cmd.buffer != text {
            crate::cmdline::set_live_text(self, text);
        }
    }
}

/// The key toolbar, the lowest bottom panel of the phone layout.
pub(crate) fn toolbar(app: &mut CadApp, ui: &mut egui::Ui) {
    let t = Tokens::get();
    let keys = CAPS.len() * CAPS[0].len();
    let one_row = cramped(app, ui.ctx()) && ui.available_width() >= keys as f32 * (ONE_ROW_MIN_W + GAP) + GAP;
    let per_row = if one_row { keys } else { CAPS[0].len() };
    let rows = keys.div_ceil(per_row);
    let height = rows as f32 * (CAP_H + GAP) + GAP;
    let shown = egui::Panel::bottom("cc_phone_keys").exact_size(height).frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        let area = ui.max_rect();
        keep_focus(app, ui.ctx(), area);
        app.phone.opening.clear();
        let columns = per_row as f32;
        let w = (area.width() - GAP * (columns + 1.0)) / columns;
        for (i, &(cap, label, name)) in CAPS.iter().flatten().enumerate() {
            let (row, column) = (i / per_row, i % per_row);
            let min = pos2(area.left() + GAP + (w + GAP) * column as f32, area.top() + GAP + (CAP_H + GAP) * row as f32);
            show_cap(app, ui, Rect::from_min_size(min, vec2(w, CAP_H)), cap, label, name);
        }
    });
    app.phone.toolbar = Some(shown.response.rect);
    app.phone.shown_last_frame = app.phone.shown;
}

/// One key of the toolbar. Not focusable: Tab never lands on it, and a tap leaves the focus alone.
fn show_cap(app: &mut CadApp, ui: &egui::Ui, r: Rect, cap: Cap, label: &str, name: &str) {
    let t = Tokens::get();
    let resp = ui.interact(r, ui.scope_id().with(("cap", name)), Sense::CLICK);
    let phone = &mut app.phone;
    if cap == Cap::Keyboard && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.any_pressed()) {
        phone.shown_at_press = Some(phone.shown_last_frame);
    }
    if resp.clicked() {
        match cap {
            Cap::Key(key) => {
                phone.queue.push_back(Item::Tap(key));
                ui.ctx().request_repaint();
            }
            Cap::Ctrl => phone.ctrl = !phone.ctrl,
            Cap::Alt => phone.alt = !phone.alt,
            Cap::Shift => phone.shift = !phone.shift,
            Cap::Keyboard => {
                let shown = phone.shown_at_press.take().unwrap_or(phone.shown_last_frame);
                phone.ask(if shown { Keyboard::Hide } else { Keyboard::Show });
            }
        }
        if (cap == Cap::Ctrl && phone.ctrl) || (cap == Cap::Alt && phone.alt) {
            phone.ask(Keyboard::Show);
        }
    }
    let on = match cap {
        Cap::Ctrl => Some(phone.ctrl),
        Cap::Alt => Some(phone.alt),
        Cap::Shift => Some(phone.shift),
        Cap::Key(_) | Cap::Keyboard => None,
    };
    if matches!(cap, Cap::Ctrl | Cap::Alt) || (cap == Cap::Keyboard && !phone.shown) {
        phone.opening.push(r);
    }
    let p = ui.painter();
    let fill = match on {
        Some(true) => t.select_bg,
        _ if resp.is_pointer_button_down_on() => t.control_hover,
        _ => t.control,
    };
    p.rect_filled(r, 4.0, fill);
    p.rect_stroke(r, 4.0, Stroke::new(1.0, if on == Some(true) { t.accent } else { t.border }), egui::StrokeKind::Inside);
    paint_label(p, r.center(), label, t.text);
    crate::icons::describe_control(ui, &resp, name, on, false);
}

/// A key's cap at `c`. The symbols are drawn: no bundled font has them all.
fn paint_label(p: &egui::Painter, c: egui::Pos2, label: &str, color: egui::Color32) {
    let stroke = Stroke::new(1.5, color);
    let line = |points: &[(f32, f32)]| p.line(points.iter().map(|&(x, y)| c + vec2(x, y)).collect(), stroke);
    match label {
        "←" => {
            line(&[(8.0, 0.0), (-8.0, 0.0)]);
            line(&[(-3.0, -5.0), (-8.0, 0.0), (-3.0, 5.0)]);
        }
        "→" => {
            line(&[(-8.0, 0.0), (8.0, 0.0)]);
            line(&[(3.0, -5.0), (8.0, 0.0), (3.0, 5.0)]);
        }
        "↑" => {
            line(&[(0.0, 8.0), (0.0, -8.0)]);
            line(&[(-5.0, -3.0), (0.0, -8.0), (5.0, -3.0)]);
        }
        "↓" => {
            line(&[(0.0, -8.0), (0.0, 8.0)]);
            line(&[(-5.0, 3.0), (0.0, 8.0), (5.0, 3.0)]);
        }
        "↵" => {
            line(&[(8.0, -6.0), (8.0, 2.0), (-8.0, 2.0)]);
            line(&[(-3.0, -3.0), (-8.0, 2.0), (-3.0, 7.0)]);
        }
        "⌫" => {
            line(&[(-11.0, 0.0), (-5.0, -7.0), (10.0, -7.0), (10.0, 7.0), (-5.0, 7.0), (-11.0, 0.0)]);
            line(&[(-1.0, -3.0), (5.0, 3.0)]);
            line(&[(-1.0, 3.0), (5.0, -3.0)]);
        }
        "⌨" => {
            line(&[(-11.0, -7.0), (11.0, -7.0), (11.0, 7.0), (-11.0, 7.0), (-11.0, -7.0)]);
            for y in [-3.0, 0.5] {
                for x in [-7.0, -3.5, 0.0, 3.5, 7.0] {
                    p.circle_filled(c + vec2(x, y), 1.0, color);
                }
            }
            line(&[(-4.0, 4.0), (4.0, 4.0)]);
        }
        text => {
            p.text(c, egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(14.0), color);
        }
    }
}

/// While a tap is on the toolbar the focused widget does not give its focus up for it. The toolbar
/// is drawn before the widget is, so this is in time for the frame the tap ends in.
fn keep_focus(app: &mut CadApp, ctx: &egui::Context, area: Rect) {
    let on_toolbar = ctx.input(|i| {
        let p = &i.pointer;
        (p.any_down() || p.any_released()) && p.press_origin().or(p.interact_pos()).is_some_and(|at| area.contains(at))
    });
    if on_toolbar {
        app.phone.kept = ctx.memory(|m| m.focused());
        if let Some(id) = app.phone.kept {
            ctx.memory_mut(|m| m.set_focus_surrender(id, SurrenderFocusOn::Never));
        }
    } else if let Some(id) = app.phone.kept.take() {
        let usual = ctx.options(|o| o.input_options.surrender_focus_on);
        ctx.memory_mut(|m| m.set_focus_surrender(id, usual));
    }
}

#[cfg(test)]
mod tests {
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;

    /// The app as a host runs it: each frame's events go through the hooks first.
    struct Host(Harness<'static, CadApp>);

    impl Host {
        fn new(width: f32) -> Host {
            Host::sized(vec2(width, 760.0))
        }

        fn sized(size: egui::Vec2) -> Host {
            let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
            app.set_phone_default(true);
            let mut h = Harness::builder().with_context_setup(crate::framework::install_headless).with_size(size).build_ui_state(
                |ui, app: &mut CadApp| {
                    app.logic(&ui.ctx().clone());
                    app.ui(ui);
                },
                app,
            );
            h.run_steps(5);
            let mut host = Host(h);
            host.state();
            host
        }

        fn app(&mut self) -> &mut CadApp {
            self.0.state_mut()
        }

        fn frame(&mut self, events: Vec<Event>) {
            let ctx = self.0.ctx.clone();
            let mut raw = egui::RawInput { events, ..Default::default() };
            let app = self.0.state_mut();
            app.phone_hook(&ctx, &mut raw);
            app.touch_hook(&ctx, &mut raw);
            app.raw_input_hook(&ctx, &mut raw);
            app.before_input(&ctx);
            // Not `Harness::event`, which gives every event a frame of its own.
            self.0.input_mut().events.extend(raw.events);
            self.0.run_steps(1);
        }

        fn state(&mut self) -> FieldState {
            let ctx = self.0.ctx.clone();
            self.app().take_field_state(&ctx)
        }

        /// The field holds `text` with the caret at its end, typed over revision `rev`.
        fn typed(&mut self, text: &str, rev: u64) {
            self.app().phone_event(HostEvent::Text { text: text.into(), caret: text.chars().count(), rev });
        }

        fn button(&mut self, at: egui::Pos2, pressed: bool) {
            let button = Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(at), button]);
        }

        fn at(&self, name: &str) -> egui::Pos2 {
            let toolbar = self.0.state().phone.toolbar.unwrap();
            self.0.query_all_by_label(name).map(|n| n.rect().center()).find(|p| toolbar.contains(*p)).unwrap_or_else(|| panic!("no key {name}"))
        }

        /// A tap, and the frame its key arrives in.
        fn tap(&mut self, name: &str) {
            let at = self.at(name);
            self.button(at, true);
            self.button(at, false);
            self.frame(Vec::new());
        }

        fn prompt(&self) -> Option<String> {
            self.0.state().session.current_prompt().map(|p| p.message)
        }

        /// Find and Replace with the keyboard in its first text box.
        fn find_box(&mut self) {
            self.app().ui.dialog = Some("find".into());
            self.0.run_steps(3);
            let at = self.0.get_all_by_role(Role::TextInput).next().unwrap().rect().center();
            self.button(at, true);
            self.button(at, false);
            self.frame(Vec::new());
            assert!(self.0.ctx.text_edit_focused());
        }

        fn found(&self) -> String {
            self.0.get_all_by_role(Role::TextInput).next().unwrap().value().unwrap_or_default()
        }
    }

    fn pressed(events: &[Event]) -> Vec<Key> {
        events.iter().filter_map(|e| if let Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }).collect()
    }

    fn texts(events: &[Event]) -> Vec<&str> {
        events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()
    }

    #[test]
    fn a_field_edit_becomes_backspaces_and_one_text() {
        for (old, new, backspaces, text) in [
            ("\u{200B}", "\u{200B}ab", 0, vec!["ab"]),
            ("\u{200B}teh", "\u{200B}the ", 2, vec!["he "]),
            ("\u{200B}añb", "\u{200B}a", 2, vec![]),
            ("\u{200B}abc", "\u{200B}axbc", 2, vec!["xbc"]),
            ("\u{200B}", "", 1, vec![]),
            ("\u{200B}a", "\u{200B}a", 0, vec![]),
        ] {
            let events = edit_events(old, new);
            assert_eq!((pressed(&events), texts(&events)), (vec![Key::Backspace; backspaces], text), "{old:?} -> {new:?}");
        }
    }

    #[test]
    fn a_typed_distance_and_submit_answer_the_prompt_in_one_frame() {
        let mut h = Host::new(1000.0);
        h.app().start("offset");
        assert_eq!(h.prompt().as_deref(), Some("Specify offset distance"));
        let rev = h.state().rev;
        h.typed("50", rev);
        h.typed("500", rev);
        h.app().phone_event(HostEvent::Submit);
        // Typed before the host heard of the Enter: it is for text that is gone.
        h.typed("5007", rev);
        h.frame(Vec::new());
        assert_eq!(h.prompt().as_deref(), Some("Select object to offset"));
        let state = h.state();
        assert_eq!((state.text.as_str(), state.caret, state.keyboard), ("", 0, Some(Keyboard::Hide)));
        assert!(state.rev > rev);
        h.frame(Vec::new());
        assert_eq!(h.app().cmd.buffer, "", "the stale text is dropped");
        assert_eq!(h.state().keyboard, None, "asked once");
    }

    #[test]
    fn two_answers_in_one_batch_keep_their_order() {
        let mut h = Host::new(1000.0);
        h.app().start("line");
        let rev = h.state().rev;
        h.typed("1,2", rev);
        h.app().phone_event(HostEvent::Submit);
        // A host that cleared its own field and already knows the next revision.
        h.typed("3,4", rev + 1);
        h.app().phone_event(HostEvent::Submit);
        for _ in 0..3 {
            h.frame(Vec::new());
        }
        assert_eq!(h.app().session.last_point, cadcraft_geom::Vec2::new(4.0, 6.0), "the second is measured from the first");
    }

    #[test]
    fn only_the_apps_own_changes_raise_the_revision() {
        let mut h = Host::new(1000.0);
        let rev = h.state().rev;
        h.typed("li", rev);
        h.frame(Vec::new());
        assert_eq!((h.app().cmd.buffer.clone(), h.state().rev), ("li".into(), rev), "the host's own text is not echoed");
        h.app().phone_event(HostEvent::Escape);
        h.frame(Vec::new());
        let state = h.state();
        assert_eq!((state.text.as_str(), state.rev, state.keyboard), ("", rev + 1, Some(Keyboard::Hide)));
        h.typed("lin", rev);
        h.frame(Vec::new());
        assert_eq!(h.app().cmd.buffer, "", "an older revision is dropped");
        h.typed("c", rev + 1);
        h.frame(Vec::new());
        assert_eq!(h.app().cmd.buffer, "c");
    }

    #[test]
    fn ctrl_then_a_letter_is_one_shortcut_and_leaves_the_text_alone() {
        let mut h = Host::new(1000.0);
        h.app().run("line", serde_json::json!({"points": [[0, 0], [10, 0]]})).unwrap();
        let drawing = |h: &mut Host| h.app().session.doc().unwrap().clone();
        let with_line = drawing(&mut h);
        h.app().run("ui.shortcuts", serde_json::json!({"set": {"ortho": "Cmd+K"}})).unwrap();
        let ortho = h.app().session.settings.orthomode;
        let rev = h.state().rev;
        h.typed("ab", rev);
        h.frame(Vec::new());
        h.tap("Ctrl");
        assert_eq!(h.state().keyboard, Some(Keyboard::Show));
        assert!(h.app().phone.ctrl);
        h.app().phone_event(HostEvent::Text { text: "akb".into(), caret: 2, rev });
        h.frame(Vec::new());
        assert_eq!(h.app().session.settings.orthomode, !ortho, "Ctrl+K");
        assert!(!h.app().phone.ctrl, "spent");
        let state = h.state();
        assert_eq!((h.app().cmd.buffer.clone(), state.text, state.rev), ("ab".into(), "ab".into(), rev + 1));
        h.typed("abk", rev + 1);
        h.frame(Vec::new());
        let app = h.app();
        assert_eq!((app.cmd.buffer.as_str(), app.session.settings.orthomode), ("abk", !ortho), "the next letter is text");

        // Ctrl+Z undoes. The letter never reaches the text, which a command's shortcut then clears as
        // it does from a keyboard.
        h.tap("Ctrl");
        h.typed("abkz", rev + 1);
        let ctx = h.0.ctx.clone();
        let mut raw = egui::RawInput::default();
        h.app().phone_hook(&ctx, &mut raw);
        assert_eq!(pressed(&raw.events), [Key::Z]);
        assert_eq!(h.app().cmd.buffer, "abk");
        h.0.input_mut().events.extend(raw.events);
        h.0.run_steps(1);
        assert_ne!(drawing(&mut h), with_line);
    }

    #[test]
    fn one_key_spends_all_three_modifiers_and_shift_alone_types() {
        let mut h = Host::new(1000.0);
        for name in ["Ctrl", "Alt", "Shift"] {
            h.tap(name);
        }
        assert_eq!(h.app().phone.sticky(), Modifiers { alt: true, ctrl: true, shift: true, mac_cmd: false, command: true });
        h.tap("Tab");
        assert!(!h.app().phone.sticky().any());
        h.tap("Shift");
        let rev = h.state().rev;
        h.typed("c", rev);
        h.frame(Vec::new());
        assert_eq!(h.app().cmd.buffer, "c");
        h.tap("Shift");
        assert!(!h.app().phone.sticky().any(), "a second tap turns it off");
    }

    #[test]
    fn clipboard_chords_are_clipboard_events() {
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let mut phone = PhoneState::default();
        let mut raw = egui::RawInput::default();
        phone.press(&mut raw, Key::C, ctrl);
        phone.press(&mut raw, Key::X, ctrl);
        assert_eq!(raw.events, [Event::Copy, Event::Cut]);
        raw.events.clear();
        phone.press(&mut raw, Key::V, ctrl);
        assert!(raw.events.is_empty());
        assert!(phone.paste);
        phone.press(&mut raw, Key::C, ctrl | Modifiers::SHIFT);
        assert_eq!(pressed(&raw.events), [Key::C], "COPYBASE is a key");

        let mut h = Host::new(1000.0);
        h.find_box();
        h.app().phone_event(HostEvent::Key { key: Key::V, modifiers: ctrl });
        h.frame(Vec::new());
        assert!(h.state().paste);
        assert!(!h.state().paste, "asked once");
        h.app().phone_event(HostEvent::Paste("wall".into()));
        h.frame(Vec::new());
        assert_eq!(h.found(), "wall");
    }

    #[test]
    fn the_keyboard_key_acts_on_what_was_shown_before_the_press() {
        let mut h = Host::new(1000.0);
        let at = h.at("Keyboard");
        let opens = |state: &FieldState| state.focus_rects.iter().any(|r| r.contains(at));
        assert!(opens(&h.state()));
        // The host focuses its field on the press itself, so its keyboard is up by the release.
        h.app().phone_event(HostEvent::Shown(true));
        h.button(at, true);
        h.button(at, false);
        let state = h.state();
        assert_eq!(state.keyboard, Some(Keyboard::Show));
        assert!(!opens(&state), "a tap there hides it now");
        h.tap("Keyboard");
        assert_eq!(h.state().keyboard, Some(Keyboard::Hide));
    }

    #[test]
    fn the_edit_keys_work_at_the_caret() {
        let mut h = Host::new(1000.0);
        let rev = h.state().rev;
        h.typed("abc", rev);
        h.frame(Vec::new());
        let mut last = rev;
        for (key, text, caret) in [
            ("Left Arrow", "abc", 2),
            ("Backspace", "ac", 1),
            ("Space Bar", "a c", 2),
            ("Delete Key", "a ", 2),
            ("Left Arrow", "a ", 1),
            ("Right Arrow", "a ", 2),
        ] {
            h.tap(key);
            let state = h.state();
            assert_eq!((h.app().cmd.buffer.clone(), state.text, state.caret), (text.into(), text.into(), caret), "{key}");
            assert_eq!(state.rev, last + 1, "{key}");
            last = state.rev;
        }
        h.tap("Escape");
        assert_eq!(h.app().cmd.buffer, "");
        // Tab reaches the command line: it completes the command's name.
        let rev = h.state().rev;
        h.typed("offse", rev);
        h.frame(Vec::new());
        h.tap("Tab");
        assert_eq!(h.app().cmd.buffer.to_ascii_lowercase(), "offset");
        h.tap("Enter Key");
        assert_eq!(h.prompt().as_deref(), Some("Specify offset distance"));
    }

    #[test]
    fn fourteen_keys_fit_a_phone_and_the_drawing_ends_above_them() {
        let mut h = Host::new(360.0);
        let toolbar = h.app().phone.toolbar.unwrap();
        assert_eq!((toolbar.left(), toolbar.right(), toolbar.bottom()), (8.0, 352.0, 752.0), "all the window but the harness's margin");
        let mut rects: Vec<Rect> = Vec::new();
        for (_, _, name) in CAPS.iter().flatten() {
            let at = h.at(name);
            let r = h.0.query_all_by_label(name).map(|n| n.rect()).find(|r| r.contains(at) && toolbar.contains(at)).unwrap();
            assert!(toolbar.contains_rect(r) && (r.height() - CAP_H).abs() < 0.01 && r.width() > 40.0, "{name}: {r:?}");
            assert!(rects.iter().all(|other| !other.intersects(r)), "{name} overlaps");
            rects.push(r);
        }
        assert_eq!(rects.len(), 14);
        let canvas = h.app().canvas.rect.unwrap();
        assert!(canvas.bottom() <= toolbar.top(), "{canvas:?} above {toolbar:?}");
        let state = h.state();
        assert_eq!(state.keep_focus, [toolbar]);
        assert!(state.focus_rects.contains(&h.app().cmd.tap_rect.unwrap()));
        h.app().set_phone_default(false);
        h.frame(Vec::new());
        let state = h.state();
        assert!(state.keep_focus.is_empty() && state.focus_rects.is_empty());
        assert!(h.app().canvas.rect.unwrap().bottom() > canvas.bottom());
    }

    /// The toolbar's keys, by name, with their rectangles.
    fn key_rects(h: &mut Host) -> Vec<Rect> {
        let toolbar = h.app().phone.toolbar.unwrap();
        let mut rects: Vec<Rect> = Vec::new();
        for (_, _, name) in CAPS.iter().flatten() {
            let at = h.at(name);
            let r = h.0.query_all_by_label(name).map(|n| n.rect()).find(|r| r.contains(at) && toolbar.contains(at)).unwrap();
            assert!(toolbar.contains_rect(r) && r.width() >= ONE_ROW_MIN_W, "{name}: {r:?}");
            assert!(rects.iter().all(|other| !other.intersects(r)), "{name} overlaps");
            rects.push(r);
        }
        rects
    }

    #[test]
    fn a_short_window_keeps_the_drawing_and_one_row_of_keys() {
        // Landscape with the keyboard open: about 125 points of height.
        let mut h = Host::sized(vec2(900.0, 150.0));
        h.app().session.cmdline("line 0,0").unwrap();
        h.frame(Vec::new());
        assert!(cramped(h.0.state(), &h.0.ctx.clone()));
        let rects = key_rects(&mut h);
        assert!(rects.iter().all(|r| (r.top() - rects[0].top()).abs() < 0.01), "one row: {rects:?}");
        let toolbar = h.app().phone.toolbar.unwrap();
        assert!((toolbar.height() - (CAP_H + 2.0 * GAP)).abs() < 0.01, "{toolbar:?}");
        let canvas = h.app().canvas.rect.unwrap();
        assert!(canvas.bottom() <= toolbar.top() && canvas.height() >= 60.0, "{canvas:?} above {toolbar:?}");
        assert!(canvas.top() < 20.0, "no bars above the drawing: {canvas:?}");
        for hidden in ["Tools", "Layers", "Properties", "Pan"] {
            assert!(h.0.query_all_by_label(hidden).next().is_none(), "{hidden} is hidden");
        }
        assert!(h.app().cmd.tap_rect.is_some_and(|r| canvas.contains_rect(r)), "the command line stays");

        // The room comes back, and so does everything.
        h.0.set_size(vec2(900.0, 400.0));
        h.0.run_steps(3);
        assert!(!cramped(h.0.state(), &h.0.ctx.clone()));
        let rects = key_rects(&mut h);
        assert_eq!(rects.iter().filter(|r| (r.top() - rects[0].top()).abs() < 0.01).count(), 7, "two rows");
        assert!(h.0.query_all_by_label("Tools").next().is_some());
        assert!(h.app().canvas.rect.unwrap().top() > canvas.top() + 20.0, "bars above the drawing again");
    }

    #[test]
    fn a_tap_on_the_command_bar_or_a_value_box_asks_for_the_keyboard() {
        let mut h = Host::new(1000.0);
        let bar = h.app().cmd.tap_rect.unwrap();
        h.button(bar.center(), true);
        h.button(bar.center(), false);
        assert_eq!(h.state().keyboard, Some(Keyboard::Show));
        let chevron = pos2(bar.right() + 10.0, bar.center().y);
        h.button(chevron, true);
        h.button(chevron, false);
        assert_eq!(h.state().keyboard, None, "the history toggle only opens the history");

        h.app().session.settings.dynmode = true;
        h.app().session.cmdline("line 0,0").unwrap();
        let middle = h.app().canvas.rect.unwrap().center();
        h.frame(vec![Event::PointerMoved(middle)]);
        h.frame(Vec::new());
        let boxes = h.app().cmd.value_boxes.clone();
        assert!(!boxes.is_empty() && boxes.iter().all(|r| h.state().focus_rects.contains(r)));
        crate::cmdline::focus_value_box(h.app(), 1);
        assert_eq!(h.state().keyboard, Some(Keyboard::Show));
    }

    #[test]
    fn a_tap_edits_the_focused_text_box_and_leaves_it_focused() {
        // Also on a host that types into egui text boxes itself.
        for serves in [false, true] {
            let mut h = Host::new(1000.0);
            h.app().phone.serves_widgets = serves;
            h.find_box();
            h.frame(vec![Event::Text("walls".into())]);
            let focused = h.0.ctx.memory(|m| m.focused());
            let keeps = |h: &Host, key: &str| assert_eq!(h.0.ctx.memory(|m| m.focused()), focused, "{key}");
            h.tap("Backspace");
            assert_eq!(h.found(), "wall", "one character");
            keeps(&h, "Backspace");
            h.tap("Left Arrow");
            h.tap("Space Bar");
            assert_eq!(h.found(), "wal l");
            h.tap("Delete Key");
            assert_eq!(h.found(), "wal ");
            h.tap("Keyboard");
            keeps(&h, "Keyboard");
            assert_eq!(h.app().cmd.buffer, "");
            // A click on the drawing takes the focus as before.
            let at = h.app().cmd.tap_rect.unwrap().center();
            h.button(at, true);
            h.button(at, false);
            assert_ne!(h.0.ctx.memory(|m| m.focused()), focused);
        }
    }

    #[test]
    fn the_field_types_into_a_text_box_when_the_host_serves_them() {
        let mut h = Host::new(1000.0);
        h.app().phone.serves_widgets = true;
        h.find_box();
        let state = h.state();
        assert_eq!((state.text.as_str(), state.caret, state.keyboard), (SEED, 1, Some(Keyboard::Show)));
        let rev = state.rev;
        h.typed("\u{200B}teh", rev);
        h.typed("\u{200B}the", rev);
        h.frame(Vec::new());
        assert_eq!((h.found().as_str(), h.state().rev), ("the", rev), "the host's own text is not echoed");
        h.app().phone_event(HostEvent::Text { text: String::new(), caret: 0, rev });
        h.frame(Vec::new());
        let state = h.state();
        assert_eq!((state.text.as_str(), state.rev), (SEED, rev + 1), "the lost seed is put back");
        assert_eq!(h.found(), "");
        assert_eq!(h.app().cmd.buffer, "");

        h.typed("\u{200B}z", rev + 1);
        h.frame(Vec::new());
        h.app().phone.ctrl = true;
        h.typed("\u{200B}za", rev + 1);
        h.frame(Vec::new());
        assert_eq!((h.found().as_str(), h.state().rev), ("z", rev + 2), "Ctrl+A types nothing");
        h.app().phone_event(HostEvent::Escape);
        h.frame(Vec::new());
        h.frame(Vec::new());
        let state = h.state();
        assert_eq!((state.text.as_str(), state.keyboard), ("", Some(Keyboard::Hide)), "back on the command line");
    }
}
