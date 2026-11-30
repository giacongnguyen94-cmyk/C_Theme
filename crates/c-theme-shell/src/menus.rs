//! Port of `src/shell/menus.cpp` (`menus` namespace in `shell.h`).
//!
//! Native menu (`#32768`) interception. The watch is a real WinEvent
//! hook on menu-window creation; the glass menu painting is Direct2D
//! and stubbed. `VidroMsg` routes the `C_ThemeMenuVidro` message.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_CREATE, WINEVENT_OUTOFCONTEXT};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, RegisterWindowMessageW};
use windows::core::PCWSTR;

static RUNNING: AtomicBool = AtomicBool::new(false);
static HOOK: OnceLock<crate::Shared<Mutex<HWINEVENTHOOK>>> = OnceLock::new();
static MSG: OnceLock<u32> = OnceLock::new();

fn hook() -> &'static Mutex<HWINEVENTHOOK> {
    HOOK.get_or_init(|| crate::Shared(Mutex::new(HWINEVENTHOOK::default())))
}

fn vidro_msg_id() -> u32 {
    *MSG.get_or_init(|| unsafe {
        RegisterWindowMessageW(PCWSTR::from_raw(wide("C_ThemeMenuVidro").as_ptr()))
    })
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event != EVENT_OBJECT_CREATE {
        return;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if from_wide(&buf[..n as usize]) == "#32768" {
        log_line("menus: menu nativo detetado; vidro por pintar (Direct2D)");
    }
}

/// `menus::Start()` — start intercepting native menus.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let h = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_CREATE,
            windows::Win32::Foundation::HMODULE::default(),
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | crate::shell::sem_proprio(),
        );
        *hook().lock().unwrap() = h;
    }
    log_line("menus: a vigiar menus nativos");
}

/// `menus::Stop()` — stop the interception.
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

/// `menus::VidroMsg(m, w, l, res)` — handle the `C_ThemeMenuVidro`
/// message; returns `true` when handled.
pub fn vidro_msg(m: u32, _w: WPARAM, _l: LPARAM, res: &mut LRESULT) -> bool {
    if m == vidro_msg_id() {
        *res = LRESULT(0);
        return true;
    }
    false
}
