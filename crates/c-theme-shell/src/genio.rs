//! Port of `src/shell/genio.cpp` (`genio` namespace in `shell.h`).
//!
//! The genie minimize effect: the animation state is real; the
//! DirectComposition animation itself is stubbed, so `Restore` moves
//! the window straight to its slot.

use crate::{log_line, wide};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOP, SWP_NOACTIVATE, SWP_NOZORDER};

static BUSY: OnceLock<crate::Shared<Mutex<Vec<HWND>>>> = OnceLock::new();
static PHASE: OnceLock<crate::Shared<Mutex<Vec<(HWND, i32)>>>> = OnceLock::new();
static PAUSED_UNTIL: AtomicU64 = AtomicU64::new(0);

fn busy_list() -> &'static Mutex<Vec<HWND>> {
    BUSY.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

fn phase_list() -> &'static Mutex<Vec<(HWND, i32)>> {
    PHASE.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

/// `genio::Create(hi)` — create the genie state.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) {
    log_line("genio: iniciado");
}

/// `genio::Stop()` — stop the genie effect.
pub fn stop() {
    busy_list().lock().unwrap().clear();
    phase_list().lock().unwrap().clear();
}

/// `genio::Busy(h)` — whether a genie animation is running for `h`.
pub fn busy(h: HWND) -> bool {
    busy_list().lock().unwrap().contains(&h)
}

/// `genio::Phase(h)` — the animation phase for `h` (0 = idle).
pub fn phase(h: HWND) -> i32 {
    phase_list()
        .lock()
        .unwrap()
        .iter()
        .find(|(w, _)| *w == h)
        .map(|(_, p)| *p)
        .unwrap_or(0)
}

/// `genio::Restore(h, fromSlot)` — restore `h` from its genie slot
/// (the DirectComposition morph is stubbed; the window is moved to
/// the slot directly).
pub fn restore(h: HWND, from_slot: RECT) -> bool {
    let paused_until = PAUSED_UNTIL.load(Ordering::Relaxed);
    if paused_until > 0 && crate::now_ms() < paused_until as f64 {
        return false;
    }
    unsafe {
        let _ = SetWindowPos(
            h,
            HWND_TOP,
            from_slot.left,
            from_slot.top,
            from_slot.right - from_slot.left,
            from_slot.bottom - from_slot.top,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
    busy_list().lock().unwrap().retain(|w| *w != h);
    phase_list().lock().unwrap().retain(|(w, _)| *w != h);
    crate::apps::clear_oculta_genio();
    true
}

/// `genio::OnMinRect(h, out)` — the minimize target rect for `h`.
pub fn on_min_rect(h: HWND, out: &mut RECT) -> bool {
    match crate::dock::minimize_target(h) {
        Some(r) => {
            *out = r;
            true
        }
        None => false,
    }
}

/// `genio::Pause(ms)` — pause genie animations for `ms`.
pub fn pause(ms: u32) {
    PAUSED_UNTIL.store((crate::now_ms() + ms as f64) as u64, Ordering::Relaxed);
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::wide as _UnusedWide;
