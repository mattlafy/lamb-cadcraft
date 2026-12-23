//! LAMB's own per-user preferences: `lamb.json`, one JSON object in CADCraft's settings folder
//! ([`cadcraft_engine::settings_dir::current`]), or in memory where there is none.
//!
//! [`get`] and [`set`] read and write one typed key. Keys this build does not know are kept. A file
//! that is not a JSON object reads as empty and stays as it is until the next [`set`].
//!
//! Keys: `companyDetails`, the company detail library's folder ([`crate::detaillib`]); `inferLines`,
//! whether a new view starts with the lines the 3D implies, ghosted ([`infer_lines`]).

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

#[cfg(not(target_arch = "wasm32"))]
const FILE: &str = "lamb.json";
#[cfg(not(target_arch = "wasm32"))]
const MAX_BYTES: usize = 256 << 10;

/// The preferences where no settings folder keeps them.
static MEMORY: LazyLock<Mutex<Map<String, Value>>> = LazyLock::new(Mutex::default);

/// Where a unit test keeps its preferences; none is in memory. Tests never see the user's folder.
#[cfg(test)]
pub(crate) mod testing {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    thread_local! {
        static DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    pub(crate) fn use_dir(dir: Option<&Path>) {
        DIR.with(|d| *d.borrow_mut() = dir.map(Path::to_path_buf));
    }

    pub(super) fn dir() -> Option<PathBuf> {
        DIR.with(|d| d.borrow().clone())
    }
}

fn dir() -> Option<PathBuf> {
    #[cfg(test)]
    return testing::dir();
    #[cfg(not(test))]
    cadcraft_engine::settings_dir::current()
}

#[cfg(not(target_arch = "wasm32"))]
fn read_all() -> Map<String, Value> {
    match dir() {
        Some(d) => {
            cadcraft_engine::capped_read::read_capped(&d.join(FILE), MAX_BYTES).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
        }
        None => MEMORY.lock().map(|m| m.clone()).unwrap_or_default(),
    }
}

#[cfg(target_arch = "wasm32")]
fn read_all() -> Map<String, Value> {
    let _ = dir();
    MEMORY.lock().map(|m| m.clone()).unwrap_or_default()
}

fn write_all(all: Map<String, Value>) -> Result<(), String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(d) = dir() {
        let path = d.join(FILE);
        let bytes = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
        return cadcraft_engine::atomic_write::write_atomic_making_folders(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()));
    }
    if let Ok(mut m) = MEMORY.lock() {
        *m = all;
    }
    Ok(())
}

/// The preference `key`; none when it is unset or not a `T`.
pub(crate) fn get<T: DeserializeOwned>(key: &str) -> Option<T> {
    read_all().remove(key).and_then(|v| serde_json::from_value(v).ok())
}

/// Sets the preference `key`, or with `None` removes it. Every other key is kept.
pub(crate) fn set<T: Serialize>(key: &str, value: Option<&T>) -> Result<(), String> {
    let mut all = read_all();
    match value {
        Some(v) => {
            all.insert(key.to_owned(), serde_json::to_value(v).map_err(|e| e.to_string())?);
        }
        None => {
            all.remove(key);
        }
    }
    write_all(all)
}

const INFER_KEY: &str = "inferLines";

/// Whether a new plan, section or elevation starts with the lines the 3D implies, ghosted. On until
/// turned off, then off in every drawing until turned on (LAMB T611).
pub(crate) fn infer_lines() -> bool {
    get(INFER_KEY).unwrap_or(true)
}

/// Turns [`infer_lines`] over, giving what it now is.
pub(crate) fn flip_infer_lines() -> Result<bool, String> {
    let on = !infer_lines();
    set(INFER_KEY, Some(&on)).map(|()| on)
}

#[cfg(test)]
mod tests {
    use super::*;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_set_keeps_unknown_keys_and_a_broken_file_waits_for_it() -> R {
        let dir = crate::testdir::TempDir::new("prefs")?;
        testing::use_dir(Some(&dir));
        let file = dir.join(FILE);
        assert_eq!(get::<String>("a"), None);
        std::fs::write(&file, r#"{"later": [1, 2], "a": 5}"#)?;
        assert_eq!(get::<String>("a"), None, "not a string");
        set("a", Some(&"x"))?;
        assert_eq!(get::<String>("a").as_deref(), Some("x"));
        assert_eq!(get::<Vec<u32>>("later"), Some(vec![1, 2]));
        set::<String>("a", None)?;
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&file)?)?, serde_json::json!({ "later": [1, 2] }));

        std::fs::write(&file, "{ broken")?;
        assert_eq!(get::<Vec<u32>>("later"), None);
        assert_eq!(std::fs::read_to_string(&file)?, "{ broken", "reading leaves it");
        set("a", Some(&"y"))?;
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&file)?)?, serde_json::json!({ "a": "y" }));
        Ok(())
    }

    #[test]
    fn without_a_settings_folder_they_last_in_memory() -> R {
        testing::use_dir(None);
        set("memoryOnly", Some(&3))?;
        assert_eq!(get::<u32>("memoryOnly"), Some(3));
        set::<u32>("memoryOnly", None)?;
        assert_eq!(get::<u32>("memoryOnly"), None);
        Ok(())
    }
}
