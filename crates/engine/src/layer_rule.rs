//! Which layer states the app offers (LAMB fork patch 61): the standard set, or two, on or off and
//! locked or unlocked. It is the app's rule, not the drawing's: a file's frozen, no-plot and
//! new-viewport flags are read, kept and saved either way.
//!
//! Off unless the app turns it on at start; the LAMB desktop app does.

use std::sync::atomic::{AtomicBool, Ordering};

static TWO_STATE: AtomicBool = AtomicBool::new(false);

/// Turn the two-state rule on or off for the whole process.
pub fn set_two_state(on: bool) {
    TWO_STATE.store(on, Ordering::Relaxed);
}

/// Whether layers have two states only: on or off, and locked or unlocked.
pub fn two_state() -> bool {
    TWO_STATE.load(Ordering::Relaxed)
}
