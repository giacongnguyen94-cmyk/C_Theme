//! Port of `src/shell/revelar.cpp` (`revelar` namespace in `shell.h`).
//!
//! Reveal (the desktop peek): a WinEvent hook watches for the
//! reveal gesture; the overlay itself is Direct2D and stubbed.

use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT};

static RUNNING: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static HOOK: OnceLock<crate::Shared<Mutex<HWINEVENTHOOK>>> = OnceLock::new();
static OWNS: OnceLock<crate::Shared<Mutex<Vec<HWND>>>> = OnceLock::new();

fn hook() -> &'static Mutex<HWINEVENTHOOK> {
    HOOK.get_or_init(|| crate::Shared(Mutex::new(HWINEVENTHOOK::default())))
}

fn owns_list() -> &'static Mutex<Vec<HWND>> {
    OWNS.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    // The reveal overlay is Direct2D; the hook keeps the watcher alive.
}

/// `revelar::Start()` — start the reveal watcher.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let h = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            windows::Win32::Foundation::HMODULE::default(),
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | crate::shell::sem_proprio(),
        );
        *hook().lock().unwrap() = h;
    }
    log_line("revelar: iniciado");
}

/// `revelar::Stop()` — stop the reveal watcher.
pub fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
    let mut h = hook().lock().unwrap();
    if *h != HWINEVENTHOOK::default() {
        unsafe {
            let _ = UnhookWinEvent(*h);
        }
        *h = HWINEVENTHOOK::default();
    }
}

/// `revelar::Pausar(p)` — pause/resume the reveal.
pub fn pausar(p: bool) {
    PAUSED.store(p, Ordering::Relaxed);
}

/// `revelar::Foreground(h)` — bring the reveal overlay to the front
/// for `h`.
pub fn foreground(_h: HWND) {
    if PAUSED.load(Ordering::Relaxed) {
        return;
    }
    // Overlay is Direct2D; stubbed.
}

/// `revelar::Owns(h)` — whether the reveal overlay owns `h`.
pub fn owns(h: HWND) -> bool {
    owns_list().lock().unwrap().contains(&h)
}
