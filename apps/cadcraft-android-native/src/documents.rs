//! LAMB (fork, T740): documents picked with Android's Storage Access Framework.
//!
//! The engine reads and writes real paths, and Android hands out `content://` documents. So each picked
//! document is copied by Kotlin (`Documents.kt`) into a folder of its own, `files/docs/<n>/<name>`, and
//! the app opens that path. This module keeps which local path stands for which document and puts saves
//! back:
//!
//! - **Requests.** Each dialog has its own id: [`Documents::request`] keeps the callback under it and
//!   gives the message for Kotlin; [`Documents::answer`] calls the callback of the id answered, once.
//!   An unknown id is ignored.
//! - **Write-back.** `documents.json` maps each local path to its document. [`Documents::poll`], at the
//!   end of each frame, compares every mapped file's size and modification time with the last ones seen.
//!   Saves run on the app's thread, so a changed stamp there is a finished write, and the file is
//!   published to its document. One publish per document runs at a time; a save during one queues one
//!   more. A failed publish stays pending, is retried at the next save and at the next start.
//! - **Clean-up.** At start, folders whose files are not open, not in Recent and not pending are deleted.
//!
//! Everything here is plain data and files, built and tested on any machine; `app.rs` does the sending.
//! The idea of copying picked documents into the app's folder comes from storytold/cadcraft#2068
//! (`saf.rs`), with a request id per dialog and per publish in place of its polling.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use cadcraft_ui_egui::Pick;
use serde::{Deserialize, Serialize};

use crate::bridge::ToKotlin;

/// The callback a dialog answers.
pub type Done = Box<dyn FnOnce(Option<String>) + Send>;

/// A file's size and modification time (nanoseconds since the epoch), as last seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub len: u64,
    pub modified: u128,
}

/// The stamp of the file at `path`; `None` when there is none.
pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    Some(Stamp { len: meta.len(), modified })
}

/// What Kotlin answered about a request or a publish (from `bridge::ToRust`).
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Picked { id: u64, path: String, uri: String, writable: bool },
    Cancelled { id: u64 },
    Published { id: u64, ok: bool, error: String },
}

/// What the shell does for [`Documents`]: send a message to Kotlin, or show a line in the status bar.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Send(ToKotlin),
    Status(String),
}

/// One local file and the document it stands for, as kept in `documents.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    uri: String,
    writable: bool,
    /// The file as last seen; `None` before it exists (a Save As not written yet).
    stamp: Option<Stamp>,
    /// The local file holds what the document does not yet: a publish is due, running, or failed.
    #[serde(default)]
    pending: bool,
    /// The publish running for it, and whether another save came during it.
    #[serde(skip)]
    busy: Option<u64>,
    #[serde(skip)]
    again: bool,
}

/// A dialog waiting for its answer.
struct Request {
    dir: PathBuf,
    done: Done,
}

/// The picked documents, the requests waiting for an answer and the publishes running.
pub struct Documents {
    /// The app's data folder (`files`); documents go in `docs/` inside it.
    data: PathBuf,
    next_id: u64,
    next_folder: u64,
    requests: HashMap<u64, Request>,
    map: BTreeMap<String, Entry>,
}

/// The name Kotlin gives a picked document's copy: the provider's name reduced to its last path
/// segment, with no control characters, never `.` or `..`. `Documents.kt` does the same.
pub fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == "." || clean == ".." { "document".to_owned() } else { clean.to_owned() }
}

impl Documents {
    /// The documents of the data folder `data`, as `documents.json` left them; entries whose file is
    /// gone are dropped.
    pub fn load(data: &Path) -> Self {
        let map: BTreeMap<String, Entry> =
            std::fs::read(data.join("documents.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let map = map.into_iter().filter(|(path, _)| Path::new(path).is_file()).collect();
        let next_folder = std::fs::read_dir(data.join("docs"))
            .map(|dir| dir.filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u64>().ok()).max().map_or(0, |n| n + 1))
            .unwrap_or(0);
        Documents { data: data.to_owned(), next_id: 1, next_folder, requests: HashMap::new(), map }
    }

    fn docs(&self) -> PathBuf {
        self.data.join("docs")
    }

    fn save(&self) {
        match serde_json::to_vec_pretty(&self.map) {
            Ok(json) => {
                if let Err(e) = std::fs::write(self.data.join("documents.json"), json) {
                    log::error!("Documents: documents.json not written: {e}");
                }
            }
            Err(e) => log::error!("Documents: {e}"),
        }
    }

    /// Show `pick`: the callback waits under a new id, and the message asks Kotlin for the dialog. The
    /// answer goes in a new folder of its own.
    pub fn request(&mut self, pick: &Pick, done: Done) -> ToKotlin {
        let id = self.next_id;
        self.next_id += 1;
        let dir = self.docs().join(self.next_folder.to_string());
        self.next_folder += 1;
        let dir_text = dir.to_string_lossy().into_owned();
        let message = match pick {
            Pick::Open => ToKotlin::PickOpen { id, kind: "drawing".into(), dir: dir_text },
            Pick::Pdf => ToKotlin::PickOpen { id, kind: "pdf".into(), dir: dir_text },
            Pick::PlotStyleOpen => ToKotlin::PickOpen { id, kind: "plotstyle".into(), dir: dir_text },
            Pick::Lisp(_) => ToKotlin::PickOpen { id, kind: "lisp".into(), dir: dir_text },
            Pick::Pgp(_) => ToKotlin::PickOpen { id, kind: "pgp".into(), dir: dir_text },
            Pick::Image => ToKotlin::PickOpen { id, kind: "image".into(), dir: dir_text },
            Pick::Save(name) | Pick::PlotStyleSave(name) => ToKotlin::PickSave { id, name: safe_name(name), dir: dir_text },
        };
        self.requests.insert(id, Request { dir, done });
        message
    }

    /// The document the local file `path` stands for.
    #[cfg(test)]
    fn uri_of(&self, path: &str) -> Option<&str> {
        self.map.get(path).map(|e| e.uri.as_str())
    }

    /// Act on Kotlin's answer: call a dialog's callback, or finish a publish.
    pub fn answer(&mut self, answer: Answer) -> Vec<Out> {
        match answer {
            Answer::Picked { id, path, uri, writable } => {
                let Some(Request { dir, done }) = self.requests.remove(&id) else {
                    log::warn!("Documents: no request {id}");
                    return Vec::new();
                };
                let p = Path::new(&path);
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                // Only the exact file the request allows: its own folder and a reduced name.
                if p.parent() != Some(dir.as_path()) || name != safe_name(name) {
                    log::error!("Documents: refused {path:?} outside {}", dir.display());
                    done(None);
                    return vec![Out::Status("The chosen file could not be used.".into())];
                }
                self.map.insert(path.clone(), Entry { uri, writable, stamp: stamp_of(p), pending: false, busy: None, again: false });
                self.save();
                done(Some(path));
                Vec::new()
            }
            Answer::Cancelled { id } => {
                if let Some(r) = self.requests.remove(&id) {
                    // Nothing was written into its folder.
                    let _ = std::fs::remove_dir(&r.dir);
                    (r.done)(None);
                }
                Vec::new()
            }
            Answer::Published { id, ok, error } => self.published(id, ok, &error),
        }
    }

    fn published(&mut self, id: u64, ok: bool, error: &str) -> Vec<Out> {
        let Some((path, entry)) = self.map.iter_mut().find(|(_, e)| e.busy == Some(id)) else {
            return Vec::new();
        };
        let path = path.clone();
        entry.busy = None;
        let mut out = Vec::new();
        if ok {
            entry.pending = entry.again;
        } else {
            log::error!("Documents: publish of {path} failed: {error}");
            out.push(Out::Status(format!(
                "{} was saved in the app, but the original was not updated ({error}). Use Save As to keep it elsewhere.",
                file_name(&path)
            )));
        }
        if std::mem::take(&mut entry.again) {
            out.extend(self.publish(&path));
        }
        self.save();
        out
    }

    /// Start publishing `path` to its document, or queue one more after the running one.
    fn publish(&mut self, path: &str) -> Vec<Out> {
        let id = self.next_id;
        let Some(entry) = self.map.get_mut(path) else { return Vec::new() };
        entry.pending = true;
        if !entry.writable {
            return vec![Out::Status(format!("{} is read-only: the original was not updated. Use Save As to keep your changes.", file_name(path)))];
        }
        if entry.busy.is_some() {
            entry.again = true;
            return Vec::new();
        }
        self.next_id += 1;
        entry.busy = Some(id);
        vec![Out::Send(ToKotlin::Publish { id, path: path.to_owned(), uri: entry.uri.clone() })]
    }

    /// At the end of a frame: publish each mapped file whose stamp (`stamp`, [`stamp_of`] outside
    /// tests) changed since the last look.
    pub fn poll(&mut self, stamp: impl Fn(&Path) -> Option<Stamp>) -> Vec<Out> {
        let changed: Vec<String> = self
            .map
            .iter_mut()
            .filter_map(|(path, e)| {
                let now = stamp(Path::new(path));
                (now.is_some() && now != e.stamp).then(|| {
                    e.stamp = now;
                    path.clone()
                })
            })
            .collect();
        if changed.is_empty() {
            return Vec::new();
        }
        let out = changed.iter().flat_map(|p| self.publish(p)).collect();
        self.save();
        out
    }

    /// At start: publish what a stop interrupted or a failure left, and delete the folders under
    /// `docs/` that hold nothing open (`keep`: the open drawings and Recent Files) and nothing pending.
    pub fn start(&mut self, keep: &[String]) -> Vec<Out> {
        let keep: BTreeSet<PathBuf> = keep.iter().map(PathBuf::from).collect();
        let needed = |path: &Path| keep.contains(path);
        let mut kept_dirs: BTreeSet<PathBuf> = BTreeSet::new();
        for (path, e) in &self.map {
            let p = Path::new(path);
            if (e.pending || needed(p))
                && let Some(dir) = p.parent()
            {
                kept_dirs.insert(dir.to_owned());
            }
        }
        for p in &keep {
            if let Some(dir) = p.parent() {
                kept_dirs.insert(dir.to_owned());
            }
        }
        if let Ok(dirs) = std::fs::read_dir(self.docs()) {
            for dir in dirs.filter_map(Result::ok).map(|e| e.path()) {
                if dir.is_dir()
                    && !kept_dirs.contains(&dir)
                    && let Err(e) = std::fs::remove_dir_all(&dir)
                {
                    log::warn!("Documents: {} not removed: {e}", dir.display());
                }
            }
        }
        self.map.retain(|path, _| Path::new(path).is_file());
        let pending: Vec<String> = self.map.iter().filter(|(_, e)| e.pending && e.writable).map(|(p, _)| p.clone()).collect();
        let out = pending.iter().flat_map(|p| self.publish(p)).collect();
        self.save();
        out
    }
}

fn file_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A fresh data folder.
    fn data(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cadcraft-android-docs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs")).unwrap_or_default();
        dir
    }

    /// A callback that records its answer.
    fn recorder() -> (Arc<Mutex<Vec<Option<String>>>>, Done) {
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = Arc::clone(&got);
        (got, Box::new(move |a| g.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(a)))
    }

    fn dir_of(m: &ToKotlin) -> (u64, PathBuf) {
        match m {
            ToKotlin::PickOpen { id, dir, .. } | ToKotlin::PickSave { id, dir, .. } => (*id, PathBuf::from(dir)),
            other => panic!("not a pick: {other:?}"),
        }
    }

    /// Kotlin's side of a pick: write the copy, answer with it.
    fn pick(docs: &mut Documents, m: &ToKotlin, name: &str, body: Option<&str>, writable: bool) -> String {
        let (id, dir) = dir_of(m);
        std::fs::create_dir_all(&dir).unwrap_or_default();
        let path = dir.join(name);
        if let Some(body) = body {
            std::fs::write(&path, body).unwrap_or_default();
        }
        let path = path.to_string_lossy().into_owned();
        docs.answer(Answer::Picked { id, path: path.clone(), uri: format!("content://{name}"), writable });
        path
    }

    fn publishes(out: &[Out]) -> Vec<u64> {
        out.iter().filter_map(|o| if let Out::Send(ToKotlin::Publish { id, .. }) = o { Some(*id) } else { None }).collect()
    }

    fn stamp(len: u64, modified: u128) -> Option<Stamp> {
        Some(Stamp { len, modified })
    }

    #[test]
    fn overlapping_picks_answer_their_own_callbacks() {
        let mut docs = Documents::load(&data("overlap"));
        let (a, done_a) = recorder();
        let (b, done_b) = recorder();
        let ma = docs.request(&Pick::Open, done_a);
        let mb = docs.request(&Pick::Save("plan.dwg".into()), done_b);
        assert!(matches!(&mb, ToKotlin::PickSave { name, .. } if name == "plan.dwg"));
        assert_ne!(dir_of(&ma), dir_of(&mb), "an id and a folder each");
        // The second answers first.
        let pb = pick(&mut docs, &mb, "plan.dwg", None, true);
        let pa = pick(&mut docs, &ma, "wall.dxf", Some("0\nEOF\n"), true);
        assert_eq!(*a.lock().unwrap_or_else(std::sync::PoisonError::into_inner), vec![Some(pa)]);
        assert_eq!(*b.lock().unwrap_or_else(std::sync::PoisonError::into_inner), vec![Some(pb)]);
        // A repeated or unknown id calls nothing.
        let (id, _) = dir_of(&ma);
        docs.answer(Answer::Cancelled { id });
        docs.answer(Answer::Cancelled { id: 999 });
        assert_eq!(a.lock().unwrap_or_else(std::sync::PoisonError::into_inner).len(), 1);
    }

    #[test]
    fn cancel_gives_none() {
        let mut docs = Documents::load(&data("cancel"));
        let (got, done) = recorder();
        let (id, _) = dir_of(&docs.request(&Pick::Lisp(String::new()), done));
        docs.answer(Answer::Cancelled { id });
        assert_eq!(*got.lock().unwrap_or_else(std::sync::PoisonError::into_inner), vec![None]);
    }

    #[test]
    fn a_changed_file_publishes_once_and_a_save_during_a_publish_queues_one_more() {
        let mut docs = Documents::load(&data("publish"));
        let (_, done) = recorder();
        let m = docs.request(&Pick::Open, done);
        let path = pick(&mut docs, &m, "a.dxf", Some("x"), true);
        let st = |s| move |_: &Path| s;
        assert!(docs.poll(stamp_of).is_empty(), "the copy as picked is not a save");
        let first = publishes(&docs.poll(st(stamp(2, 10))));
        assert_eq!(first.len(), 1);
        assert!(docs.poll(st(stamp(2, 10))).is_empty(), "once");
        // Two saves while it runs queue one publish, not two.
        assert!(docs.poll(st(stamp(3, 11))).is_empty());
        assert!(docs.poll(st(stamp(4, 12))).is_empty());
        let next = publishes(&docs.answer(Answer::Published { id: first[0], ok: true, error: String::new() }));
        assert_eq!(next.len(), 1);
        assert_ne!(next[0], first[0]);
        assert!(publishes(&docs.answer(Answer::Published { id: next[0], ok: true, error: String::new() })).is_empty());
        assert!(!docs.map[&path].pending);
        // An answer for no running publish changes nothing.
        assert!(docs.answer(Answer::Published { id: 77, ok: false, error: "x".into() }).is_empty());
    }

    #[test]
    fn a_failed_publish_says_so_and_is_retried_after_a_restart() {
        let dir = data("retry");
        let mut docs = Documents::load(&dir);
        let (_, done) = recorder();
        let m = docs.request(&Pick::Open, done);
        let path = pick(&mut docs, &m, "b.dwg", Some("x"), true);
        std::fs::write(&path, "xy").unwrap_or_default();
        let id = publishes(&docs.poll(stamp_of))[0];
        let out = docs.answer(Answer::Published { id, ok: false, error: "no permission".into() });
        assert!(matches!(&out[..], [Out::Status(s)] if s.contains("not updated") && s.contains("Save As")), "{out:?}");
        drop(docs);
        let mut again = Documents::load(&dir);
        let out = again.start(&[]);
        assert!(matches!(&out[..], [Out::Send(ToKotlin::Publish { path: p, uri, .. })] if *p == path && uri == "content://b.dwg"), "{out:?}");
        assert!(Path::new(&path).is_file(), "kept while pending");
    }

    #[test]
    fn a_read_only_document_is_not_published() {
        let mut docs = Documents::load(&data("readonly"));
        let (_, done) = recorder();
        let m = docs.request(&Pick::Open, done);
        pick(&mut docs, &m, "c.dxf", Some("x"), false);
        let out = docs.poll(|_| stamp(9, 9));
        assert!(matches!(&out[..], [Out::Status(s)] if s.contains("read-only") && s.contains("Save As")), "{out:?}");
    }

    #[test]
    fn a_name_cannot_leave_its_folder() {
        assert_eq!(safe_name("../../shared_prefs/x.xml"), "x.xml");
        assert_eq!(safe_name("a\\b\\..\\c.dwg"), "c.dwg");
        assert_eq!(safe_name(".."), "document");
        assert_eq!(safe_name("plan\u{0}.dxf"), "plan.dxf");
        assert_eq!(safe_name("Ground floor.dwg"), "Ground floor.dwg");
        let mut docs = Documents::load(&data("escape"));
        let (got, done) = recorder();
        let (id, dir) = dir_of(&docs.request(&Pick::Open, done));
        for bad in [dir.join("..").join("x.dxf"), dir.parent().map(|p| p.join("x.dxf")).unwrap_or_default(), dir.join("sub").join("x.dxf")] {
            let (g, d) = recorder();
            let (id, _) = dir_of(&docs.request(&Pick::Open, d));
            let out = docs.answer(Answer::Picked { id, path: bad.to_string_lossy().into_owned(), uri: "content://x".into(), writable: true });
            assert_eq!(*g.lock().unwrap_or_else(std::sync::PoisonError::into_inner), vec![None], "{bad:?}");
            assert!(!out.is_empty());
        }
        assert!(docs.map.is_empty());
        docs.answer(Answer::Cancelled { id });
        assert_eq!(*got.lock().unwrap_or_else(std::sync::PoisonError::into_inner), vec![None]);
    }

    #[test]
    fn clean_up_keeps_open_recent_and_unpublished_files() {
        let dir = data("clean");
        let mut docs = Documents::load(&dir);
        let mut paths = Vec::new();
        for name in ["open.dxf", "recent.dxf", "pending.dxf", "done.dxf"] {
            let (_, done) = recorder();
            let m = docs.request(&Pick::Open, done);
            paths.push(pick(&mut docs, &m, name, Some("x"), true));
        }
        // Not mapped at all: a folder a stopped pick left.
        std::fs::create_dir_all(dir.join("docs").join("99")).unwrap_or_default();
        // "pending.dxf" saved, its publish cut short by a stop.
        let _ = docs.poll(|p| if p.ends_with("pending.dxf") { stamp(5, 5) } else { stamp_of(p) });
        drop(docs);
        let mut docs = Documents::load(&dir);
        let out = docs.start(&[paths[0].clone(), paths[1].clone()]);
        assert_eq!(publishes(&out).len(), 1, "the pending one is retried");
        for kept in &paths[..3] {
            assert!(Path::new(kept).is_file(), "{kept}");
        }
        assert!(!Path::new(&paths[3]).exists(), "published, not open, not recent");
        assert!(!dir.join("docs").join("99").exists());
        assert!(docs.uri_of(&paths[3]).is_none());
        assert_eq!(docs.uri_of(&paths[1]), Some("content://recent.dxf"));
        // New folders never reuse one still there.
        let (_, done) = recorder();
        let (_, fresh) = dir_of(&docs.request(&Pick::Open, done));
        assert!(!fresh.exists());
    }
}
