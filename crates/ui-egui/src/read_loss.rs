//! LAMB (fork, T770): the window that says what a file lost or changed when a person opened,
//! imported or inserted it. A file read whole shows none, and neither do programmatic calls
//! (`engine.execute`, the control channel, MCP, scripts): they get `warnings` and `losses`.

use std::collections::BTreeMap;

use cadcraft_engine::cmd::file::read_loss::ReadLoss;
use egui::{RichText, vec2};
use serde_json::Value;

use crate::CadApp;
use crate::theme::Tokens;

/// Rows shown in each list; the file decides how many there are.
const MAX_LISTED: usize = 8;
/// Characters of a name shown; the file chooses these too.
const MAX_NAME_CHARS: usize = 40;
/// Lines shown before the lists scroll.
const MAX_LINES: f32 = 10.0;

/// A file's losses waiting to be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    file: String,
    loss: ReadLoss,
    /// The frame it first showed in, whose keys were pressed for something else.
    shown: Option<u64>,
}

fn short(name: &str) -> String {
    let mut s: String = name.chars().take(MAX_NAME_CHARS).collect();
    if name.chars().nth(MAX_NAME_CHARS).is_some() {
        s.push('…');
    }
    s
}

fn skipped_line(kind: &str, n: usize) -> String {
    let n = n as u64;
    match kind {
        "ENTITIES" => crate::i18n::count(n, "{n} object that could not be read", "{n} objects that could not be read"),
        "BLOCKS" => crate::i18n::count(n, "{n} object in a block that could not be read", "{n} objects in blocks that could not be read"),
        "BLOCK" => crate::i18n::count(n, "{n} block defined twice: the later one is used", "{n} blocks defined twice: the later ones are used"),
        "LAYER" => crate::i18n::count(n, "{n} layer without a usable name", "{n} layers without a usable name"),
        "LTYPE" => crate::i18n::count(n, "{n} linetype without a usable name", "{n} linetypes without a usable name"),
        "STYLE" => crate::i18n::count(n, "{n} text style without a usable name", "{n} text styles without a usable name"),
        "DIMSTYLE" => crate::i18n::count(n, "{n} dimension style without a usable name", "{n} dimension styles without a usable name"),
        "(no section)" => crate::i18n::count(n, "{n} record outside the file's sections", "{n} records outside the file's sections"),
        _ => format!("{} × {n}", short(kind)),
    }
}

fn counted(kinds: &BTreeMap<String, usize>) -> impl Iterator<Item = String> + '_ {
    kinds.iter().map(|(kind, n)| format!("{} × {n}", short(kind)))
}

impl Pending {
    pub fn title(&self) -> String {
        crate::tf!("{file}: some things changed", file = short(&self.file))
    }

    /// The lists that hold something: a heading and its rows, all of them.
    fn lists(&self) -> Vec<(&'static str, Vec<String>)> {
        let l = &self.loss;
        let left_out = l.skipped.iter().map(|(kind, n)| skipped_line(kind, *n)).chain(l.notes.iter().cloned()).collect();
        let fonts = l.fonts.iter().map(|f| match &f.shown {
            Some(shown) => crate::tf!("{font}, shown in {other}", font = short(&f.font), other = short(shown)),
            None => short(&f.font),
        });
        let lists =
            [("Left out", left_out), ("Shown in another font", fonts.collect()), ("Kept, but cannot be edited here", counted(&l.kept).collect())];
        lists.into_iter().filter(|(_, rows): &(&str, Vec<String>)| !rows.is_empty()).collect()
    }

    /// [`Self::lists`] as the window shows them: headings in the interface language, long lists cut.
    pub fn sections(&self) -> Vec<(String, Vec<String>)> {
        let cut = |mut rows: Vec<String>| {
            let more = rows.len().saturating_sub(MAX_LISTED);
            if more > 0 {
                rows.truncate(MAX_LISTED);
                rows.push(crate::tf!("and {count} more", count = more));
            }
            rows
        };
        self.lists().into_iter().map(|(heading, rows)| (crate::i18n::t(heading).to_string(), cut(rows))).collect()
    }
}

impl CadApp {
    /// Show what `reply` (OPEN's, RECOVER's or IMPORT's) says the file at `path` lost, if anything.
    pub(crate) fn note_read_loss(&mut self, path: &str, reply: &Value) {
        if let Some(loss) = ReadLoss::from_reply(reply) {
            self.queue_read_loss(path, loss);
        }
    }

    fn queue_read_loss(&mut self, path: &str, loss: ReadLoss) {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
        // The command already said the reader's notes; the rest goes to the command line here.
        let rest = Pending { file: file.clone(), loss: ReadLoss { notes: Vec::new(), ..loss.clone() }, shown: None };
        for (heading, rows) in rest.sections() {
            self.session.echo(format!("{heading}: {}", rows.join("; ")));
        }
        self.read_loss.push(Pending { file, loss, shown: None });
    }

    /// The losses on screen: the first ones, unless another question comes first.
    pub fn read_loss_shown(&self) -> Option<&Pending> {
        let behind = self.shows_question() || self.ui.dialog.as_deref() == Some("authoring");
        self.read_loss.first().filter(|_| !behind)
    }
}

/// The window, while a file's losses wait to be read. OK, Enter and Escape close it.
pub fn prompt(app: &mut CadApp, ctx: &egui::Context) {
    // INSERT reads its file before it asks where to put it: the window waits for the command's end.
    if app.session.running.is_none() {
        for (path, loss) in std::mem::take(&mut app.session.insert_losses.waiting) {
            app.queue_read_loss(&path, loss);
        }
    }
    let Some(pending) = app.read_loss_shown().cloned() else { return };
    let frame_nr = ctx.cumulative_frame_nr();
    let first = pending.shown.is_none_or(|f| f == frame_nr);
    if let Some(p) = app.read_loss.first_mut() {
        p.shown.get_or_insert(frame_nr);
    }
    let phone = app.phone_layout();
    let mut close = false;
    let lists = |ui: &mut egui::Ui| {
        for (heading, rows) in pending.sections() {
            ui.label(RichText::new(heading).strong());
            for row in rows {
                ui.label(row);
            }
            ui.add_space(4.0);
        }
    };
    let mut footer = |ui: &mut egui::Ui| {
        ui.add_space(6.0);
        let ok = egui::Button::new(RichText::new(crate::tl!("OK")).color(Tokens::get().text)).fill(Tokens::get().accent).min_size(vec2(96.0, 22.0));
        let ok = ui.add(ok);
        // The keyboard is the button's while the window is up, so Enter doesn't repeat a command.
        if !ok.has_focus() {
            ok.request_focus();
        }
        let key = crate::framework::escape_pressed(ui.ctx()) || ui.input(|i| i.key_pressed(egui::Key::Enter));
        close = !first && (ok.clicked() || key);
    };
    if phone {
        let window = egui::Window::new(pending.title()).id(egui::Id::unique("cc_read_loss")).collapsible(false).resizable(false);
        crate::phone::fit_window(phone, ctx, window).show(ctx, |ui| {
            lists(ui);
            footer(ui);
        });
    } else {
        crate::modal::instant(ctx, egui::Id::unique("cc_read_loss_prompt")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(pending.title()).strong());
            ui.add_space(4.0);
            let line = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical().max_height(MAX_LINES * line).auto_shrink([false, true]).show(ui, lists);
            ui.vertical_centered(|ui| footer(ui));
        });
    }
    if close {
        app.read_loss.remove(0);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_and_names_are_cut() {
        let kept = (0..20).map(|i| (format!("{i:02}{}", "X".repeat(500)), 3)).collect();
        let p = Pending { file: "f".repeat(300), loss: ReadLoss { kept, ..ReadLoss::default() }, shown: None };
        let sections = p.sections();
        assert_eq!(sections.len(), 1);
        let rows = &sections[0].1;
        assert_eq!(rows.len(), MAX_LISTED + 1);
        assert_eq!(rows[MAX_LISTED], "and 12 more");
        assert!(rows.iter().all(|r| r.chars().count() < 50) && p.title().chars().count() < 80);
    }
}
