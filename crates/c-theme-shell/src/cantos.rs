//! Port of `src/shell/cantos.cpp` (`cantos` namespace in `shell.h`).
//!
//! Hot corners: a low-level mouse hook watches the screen corners;
//! the corner actions are real (top-right = quick note, others stubbed
//! to their panel toggles).

use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetSystemMetrics, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK, SM_CXSCREEN,
    SM_CYSCREEN, WH_MOUSE_LL, WM_MOUSEMOVE,
};

static RUNNING: AtomicBool = AtomicBool::new(false);
static HOOK: OnceLock<crate::Shared<std::sync::Mutex<HHOOK>>> = OnceLock::new();
static PAUSED: AtomicBool = AtomicBool::new(false);
static LAST_CORNER: OnceLock<std::sync::Mutex<i32>> = OnceLock::new();

fn hook() -> &'static std::sync::Mutex<HHOOK> {
    HOOK.get_or_init(|| crate::Shared(std::sync::Mutex::new(HHOOK::default())))
}

fn last_corner() -> &'static std::sync::Mutex<i32> {
    LAST_CORNER.get_or_init(|| std::sync::Mutex::new(-1))
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 && w.0 as u32 == WM_MOUSEMOVE && !PAUSED.load(Ordering::Relaxed) {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let cx = GetSystemMetrics(SM_CXSCREEN);
        let cy = GetSystemMetrics(SM_CYSCREEN);
        let margin = 4;
        let corner = if pt.x <= margin && pt.y <= margin {
            0
        } else if pt.x >= cx - margin && pt.y <= margin {
            1
        } else {
            -1
        };
        let mut last = last_corner().lock().unwrap();
        if corner != *last {
            *last = corner;
            match corner {
                0 => crate::missioncontrol::toggle(),
                1 => crate::notarapida::create(),
                _ => {}
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, w, l)
}

/// `cantos::Start()` — start the hot-corner watcher.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let h = SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(mouse_proc),
            windows::Win32::Foundation::HMODULE::default(),
            0,
        );
        if let Ok(h) = h {
            *hook().lock().unwrap() = h;
        }
    }
    log_line("cantos: cantos quentes ativos");
}

/// `cantos::NotaRapida()` — open the quick note (top-right corner).
pub fn nota_rapida() {
    crate::notarapida::create();
}

/// `cantos::Pausar(p)` — pause/resume the hot corners.
pub fn pausar(p: bool) {
    PAUSED.store(p, Ordering::Relaxed);
}

/// `cantos::Stop()` — stop the watcher (internal helper).
pub fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
    let mut h = hook().lock().unwrap();
    if *h != HHOOK::default() {
        unsafe {
            let _ = UnhookWindowsHookEx(*h);
        }
        *h = HHOOK::default();
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
