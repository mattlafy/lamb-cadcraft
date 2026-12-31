//! A hook for a program that draws some objects otherwise than it stores them (LAMB fork: virtual
//! corners, stored sharp and drawn rounded): it gives the drawing a file is written from, and puts
//! what it stored back once a file has been read. DXF, the DWG bridge and the recovery file all
//! write and read through it. Without a hook, files are written and read as they are.

use std::collections::HashSet;
use std::sync::OnceLock;

use cadcraft_doc::{Drawing, Handle};

/// The drawing to write in place of the open one.
pub struct SaveForm {
    pub drawing: Drawing,
    /// The objects whose geometry differs from the open drawing's. No standard DIMASSOC reference
    /// is written to them, as it would number the segments of the other geometry.
    pub rewritten: HashSet<Handle>,
}

/// The two halves of the hook.
#[derive(Clone, Copy)]
pub struct SaveFormHook {
    /// Before a write: what to write in the drawing's place, or `None` to write it as it is.
    pub before_write: fn(&Drawing) -> Option<SaveForm>,
    /// After a read, on the whole drawing.
    pub after_read: fn(&mut Drawing),
}

static HOOK: OnceLock<SaveFormHook> = OnceLock::new();

/// Register the process-global [`SaveFormHook`]. Once per process; a second call is an error.
pub fn register_save_form(hook: SaveFormHook) -> Result<(), &'static str> {
    HOOK.set(hook).map_err(|_| "a save form hook is already registered")
}

pub(crate) fn before_write(d: &Drawing) -> Option<SaveForm> {
    HOOK.get().and_then(|h| (h.before_write)(d))
}

pub(crate) fn after_read(d: &mut Drawing) {
    if let Some(h) = HOOK.get() {
        (h.after_read)(d);
    }
}
