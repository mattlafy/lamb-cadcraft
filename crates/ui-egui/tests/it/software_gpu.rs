//! The GPU tests' device. egui_kittest picks a software adapter first, which on Windows is WARP,
//! and WARP can crash the whole test process when two of its devices draw at the same time (#3828,
//! gfx-rs/wgpu#11159). So a test makes its device only in its turn and keeps the turn until the
//! device is dropped; the other tests still run in parallel. The `.wgpu()` harnesses that render
//! only when a `*_SHOTS` variable is set don't take the turn.

use std::ops::Deref;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A render state on egui_kittest's software-first adapter, made in this process's GPU turn.
/// Fields drop in order: the render state before the turn. Make it before the app, harness or
/// pipelines that use its device, so they drop first and no other test draws while it lives. A
/// canvas rebuild cancelled on a worker thread is not waited for: it may still create vertex
/// buffers on the device and release it after the turn, but it never draws.
/// One per test: the turn is not reentrant, so a second one in the same test would wait forever.
pub struct SoftwareGpu {
    rs: egui_wgpu::RenderState,
    _turn: MutexGuard<'static, ()>,
}

/// Wait for this process's font turn, and keep it until the guard is dropped. The canvas draws again
/// when the process's fonts change, so a test that expects drawn geometry to be kept holds the turn
/// for its whole length, and every test in this binary that changes fonts holds it while it does:
/// registering a font, setting FONTALT, FONTFALLBACK or a font folder, and opening a drawing by its
/// path (its folder is searched for SHX fonts).
///
/// Take it before [`render_state`], never after, so the two turns cannot wait on each other. Like
/// the GPU turn it is not reentrant.
pub fn font_turn() -> MutexGuard<'static, ()> {
    static FONTS: Mutex<()> = Mutex::new(());
    FONTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait for this process's Plot dialog turn, and keep it until the guard is dropped. PLOT and PRINT
/// start the dialog afresh in the whole process, so a test that opens it by command and one that
/// works in it over several frames each hold the turn.
pub fn plot_turn() -> MutexGuard<'static, ()> {
    static PLOT: Mutex<()> = Mutex::new(());
    PLOT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait for the turn, then make the device.
pub fn render_state() -> SoftwareGpu {
    static TURN: Mutex<()> = Mutex::new(());
    // A test that failed in its turn has dropped its render state by the time the turn is free.
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let rs = egui_kittest::wgpu::create_render_state(egui_kittest::wgpu::default_wgpu_setup(), Default::default());
    SoftwareGpu { rs, _turn: turn }
}

impl Deref for SoftwareGpu {
    type Target = egui_wgpu::RenderState;

    fn deref(&self) -> &Self::Target {
        &self.rs
    }
}
