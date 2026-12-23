//! LAMB (fork, T770): what a file held that the drawing read from it left out or shows differently.
//! OPEN, RECOVER, IMPORT and INSERT of a file put it in their reply as `losses`; the app shows it in
//! a window when a person opened the file.

use std::collections::{BTreeMap, HashSet};

use cadcraft_doc::{Attrib, Drawing, Entity, EntityKind};
use cadcraft_fonts::{BUILTIN_FONT, shx, ttf};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cmd::blocks::{object_attribs, purge};

/// A font a text style names that isn't installed.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MissingFont {
    pub font: String,
    /// The font drawn instead, when there is one.
    pub shown: Option<String>,
}

/// What reading one file lost or changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReadLoss {
    /// Records the reader left out, by the section or table they were in ([`Drawing::skipped_records`]).
    pub skipped: BTreeMap<String, usize>,
    /// What the reader says it left out or read coarsely ([`Drawing::read_notes`]).
    pub notes: Vec<String>,
    pub fonts: Vec<MissingFont>,
    /// Objects kept as read, which commands can't edit, by type.
    pub kept: BTreeMap<String, usize>,
}

impl ReadLoss {
    pub fn is_empty(&self) -> bool {
        self.skipped.is_empty() && self.notes.is_empty() && self.fonts.is_empty() && self.kept.is_empty()
    }

    /// Add it to a command's reply; nothing is added when nothing was lost.
    pub(crate) fn attach(&self, reply: &mut Value) {
        if !self.is_empty()
            && let Some(o) = reply.as_object_mut()
        {
            o.insert("losses".into(), json!(self));
        }
    }

    /// What a command's reply says was lost, if anything.
    pub fn from_reply(reply: &Value) -> Option<ReadLoss> {
        ReadLoss::deserialize(reply.get("losses")?).ok().filter(|l| !l.is_empty())
    }
}

/// The losses of files a person's INSERT read, until the app shows them.
#[derive(Clone, Debug, Default)]
pub struct InsertLosses {
    /// File path and loss, in the order the files were read. The app takes them.
    pub waiting: Vec<(String, ReadLoss)>,
    said: Vec<(String, ReadLoss)>,
}

impl InsertLosses {
    /// Keep `loss` for the app, once a session for the same file and loss.
    pub(crate) fn add(&mut self, path: &str, loss: ReadLoss) {
        let entry = (path.to_string(), loss);
        if entry.1.is_empty() || self.said.contains(&entry) {
            return;
        }
        self.said.push(entry.clone());
        self.waiting.push(entry);
    }
}

/// The losses of `d` as it was read: model space, layouts and the blocks in use, an external
/// reference's own contents left out.
pub fn of(d: &Drawing) -> ReadLoss {
    let mut found = Found::default();
    for e in d.model.iter().chain(d.layouts.iter().flat_map(|l| l.entities.iter())) {
        found.entity(e);
    }
    let used = purge::used_blocks(d);
    for b in d.blocks.values().filter(|b| b.xref_path.is_none() && !b.name.contains('|') && used.contains(&b.name.to_ascii_uppercase())) {
        for e in b.entities.iter() {
            found.entity(e);
        }
    }
    let fonts = found.fonts(d);
    ReadLoss { skipped: d.skipped_records.clone(), notes: d.read_notes.clone(), fonts, kept: found.kept }
}

/// What the objects use.
#[derive(Default)]
struct Found<'a> {
    kept: BTreeMap<String, usize>,
    text_styles: HashSet<&'a str>,
    /// Text styles dimension overrides name.
    overrides: HashSet<String>,
    dim_styles: HashSet<&'a str>,
    table_styles: HashSet<&'a str>,
}

impl<'a> Found<'a> {
    fn entity(&mut self, e: &'a Entity) {
        for a in object_attribs(e) {
            self.attrib(a);
        }
        match &e.kind {
            k if crate::select::kept_as_read(k) => {
                if let EntityKind::Unknown(u) = k {
                    let n = self.kept.entry(u.dxf_type.clone()).or_insert(0);
                    *n = n.saturating_add(1);
                }
            }
            EntityKind::Text(t) => self.style(&t.style),
            EntityKind::MText(t) => self.style(&t.style),
            EntityKind::AttDef(a) => self.attrib(a),
            EntityKind::MLeader(m) => {
                if let Some(t) = &m.text {
                    self.style(&t.style);
                }
            }
            EntityKind::Dimension(dm) => {
                let own = dm.overrides.iter().filter(|(k, _)| cadcraft_doc::DimStyle::field_name(k) == Some("textStyle"));
                let own: Vec<String> = own.filter_map(|(_, v)| purge::override_name(v)).collect();
                if own.is_empty() {
                    self.dim_styles.insert(&dm.style);
                }
                self.overrides.extend(own);
            }
            EntityKind::Tolerance(t) => {
                self.dim_styles.insert(&t.style);
            }
            EntityKind::Table(t) => {
                self.table_styles.insert(&t.style);
            }
            _ => {}
        }
    }

    fn style(&mut self, name: &'a str) {
        self.text_styles.insert(name);
    }

    fn attrib(&mut self, a: &'a Attrib) {
        self.style(&a.text.style);
        if let Some(m) = &a.multiline {
            self.style(&m.mtext.style);
        }
    }

    /// The fonts the styles in use name that aren't installed, each once.
    fn fonts(&self, d: &Drawing) -> Vec<MissingFont> {
        let mut styles: HashSet<String> = self.text_styles.iter().map(|n| n.to_ascii_lowercase()).collect();
        styles.extend(self.overrides.iter().map(|n| n.to_ascii_lowercase()));
        styles.extend(self.dim_styles.iter().filter_map(|n| d.dim_style(n)).map(|s| s.text_style.to_ascii_lowercase()));
        for t in d.table_styles.iter().filter(|t| self.table_styles.iter().any(|n| n.eq_ignore_ascii_case(&t.name))) {
            styles.extend(t.cell_styles.iter().map(|c| c.text_style.to_ascii_lowercase()));
        }
        let mut out: BTreeMap<String, MissingFont> = BTreeMap::new();
        for st in d.text_styles.iter().filter(|t| styles.contains(&t.name.to_ascii_lowercase())) {
            let (font, big) = (st.font.trim(), st.big_font.trim());
            let alt = ttf::font_alt();
            let (alt_main, alt_big) = alt.split_once(',').map_or((alt.as_str(), ""), |(a, b)| (a.trim(), b.trim()));
            if !ttf::available(font) {
                out.entry(font.to_lowercase()).or_insert_with(|| MissingFont { font: font.to_string(), shown: Some(stand_in(alt_main)) });
            }
            // A TrueType font has no big font beside it.
            if !big.is_empty() && ttf::find(font).is_none() && shx::find(big).is_none() {
                let shown = shx::find(alt_big).map(|_| alt_big.to_string());
                out.entry(big.to_lowercase()).or_insert_with(|| MissingFont { font: big.to_string(), shown });
            }
        }
        out.into_values().collect()
    }
}

/// The font drawn for one that can't be found, as [`cadcraft_fonts::TextFont::resolve_style`] picks it.
fn stand_in(alt: &str) -> String {
    if shx::find(alt).is_some() {
        return alt.to_string();
    }
    ttf::find(alt).map_or_else(|| BUILTIN_FONT.to_string(), |f| f.family_name().unwrap_or_else(|| alt.to_string()))
}

#[cfg(test)]
mod tests {
    use cadcraft_doc::{Block, Common, Insert, Space, Text, TextStyle, Unknown};

    use super::*;

    fn unknown(kind: &str) -> EntityKind {
        EntityKind::Unknown(Unknown { dxf_type: kind.into(), tags: Vec::new(), graphics: Vec::new() })
    }

    fn text(style: &str) -> EntityKind {
        let text: Text = serde_json::from_value(json!({ "insert": [0, 0, 0], "height": 1.0, "value": "A", "style": style })).unwrap();
        EntityKind::Text(text)
    }

    fn drawing() -> Drawing {
        let mut d = Drawing::new_metric();
        for (name, font) in [("USED", "no-such-font-a.ttf"), ("UNUSED", "no-such-font-b.ttf"), ("INBLOCK", "no-such-font-c.shx")] {
            d.text_styles.push(TextStyle { name: name.into(), font: font.into(), ..TextStyle::default() });
        }
        d
    }

    fn names(l: &ReadLoss) -> Vec<&str> {
        l.fonts.iter().map(|f| f.font.as_str()).collect()
    }

    #[test]
    fn a_clean_drawing_lost_nothing() {
        let mut d = Drawing::new_metric();
        d.add(&Space::Model, Common::default(), text("Standard")).unwrap();
        let l = of(&d);
        assert!(l.is_empty(), "{l:?}");
        let mut r = json!({});
        l.attach(&mut r);
        assert_eq!(r, json!({}));
        assert_eq!(ReadLoss::from_reply(&r), None);
    }

    #[test]
    fn only_what_is_in_use_is_listed() {
        let mut d = drawing();
        d.add(&Space::Model, Common::default(), text("used")).unwrap();
        d.add(&Space::Model, Common::default(), unknown("FOO")).unwrap();
        let l = of(&d);
        assert_eq!(names(&l), ["no-such-font-a.ttf"]);
        assert!(l.fonts[0].shown.is_some());
        assert_eq!(l.kept, BTreeMap::from([("FOO".to_string(), 1)]));
        let mut r = json!({});
        l.attach(&mut r);
        assert_eq!(ReadLoss::from_reply(&r), Some(l));
    }

    #[test]
    fn a_block_counts_once_it_is_inserted() {
        let mut d = drawing();
        let mut b = Block::new("B");
        for kind in [text("INBLOCK"), unknown("BAR")] {
            let handle = d.new_handle();
            b.entities.push(Entity { handle, common: Common::default(), kind });
        }
        d.blocks.insert("B".into(), std::sync::Arc::new(b));
        assert!(of(&d).is_empty());
        d.add(&Space::Model, Common::default(), EntityKind::Insert(Insert { block: "b".into(), ..Insert::default() })).unwrap();
        let l = of(&d);
        assert_eq!((names(&l), l.kept.get("BAR")), (vec!["no-such-font-c.shx"], Some(&1)));
    }

    #[test]
    fn an_inserted_file_is_told_once() {
        let mut l = InsertLosses::default();
        let loss = ReadLoss { notes: vec!["n".into()], ..ReadLoss::default() };
        l.add("a.dxf", ReadLoss::default());
        l.add("a.dxf", loss.clone());
        l.add("a.dxf", loss.clone());
        assert_eq!(std::mem::take(&mut l.waiting).len(), 1);
        l.add("a.dxf", loss.clone());
        assert!(l.waiting.is_empty());
        l.add("b.dxf", loss);
        assert_eq!(l.waiting.len(), 1);
    }
}
