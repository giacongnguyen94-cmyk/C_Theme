//! Port of `src/shell/dialogs.cpp` (`dialogs` namespace in `shell.h`).
//!
//! File-dialog replacement: watches for `#32770` dialogs and serves
//! them through the Finder exe (or `MacDialogo.dll`). The watch is a
//! real WinEvent hook; serving is stubbed (it shells out to the Finder
//! exe, which is a separate crate).

use crate::{from_wide, log_line};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId};
use windows::core::PCWSTR;

static RUNNING: AtomicBool = AtomicBool::new(false);
static HOOK: OnceLock<crate::Shared<Mutex<HWINEVENTHOOK>>> = OnceLock::new();
static LAST_SAVED: OnceLock<Mutex<String>> = OnceLock::new();

fn hook() -> &'static Mutex<HWINEVENTHOOK> {
    HOOK.get_or_init(|| crate::Shared(Mutex::new(HWINEVENTHOOK::default())))
}

fn last_saved() -> &'static Mutex<String> {
    LAST_SAVED.get_or_init(|| Mutex::new(String::new()))
}

fn is_file_dialog(h: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n as usize]) == "#32770"
}

fn serve(h: HWND) {
    log_line(&format!("dialogs: diálogo de ficheiro detetado (hwnd {:?}); a servir pelo Finder", h.0));
    // The real Serve shells out to C_ThemeFinder.exe with --escolher;
    // that path is stubbed here because the Finder exe is a separate
    // crate and the dialog handshake is IPC.
    unimplemented!("Win32: dialogs::Serve (handshake com C_ThemeFinder.exe)");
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
    if (event == EVENT_OBJECT_CREATE || event == EVENT_OBJECT_SHOW) && is_file_dialog(hwnd) {
        serve(hwnd);
    }
}

/// `dialogs::Start()` — start watching for file dialogs.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    unsafe {
        let h = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_SHOW,
            windows::Win32::Foundation::HMODULE::default(),
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | crate::shell::sem_proprio(),
        );
        *hook().lock().unwrap() = h;
    }
    log_line("dialogs: a vigiar diálogos de ficheiro");
}

/// `dialogs::Stop()` — stop the watcher.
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

/// `dialogs::LastSaved()` — the last path saved through a dialog.
pub fn last_saved_path() -> String {
    last_saved().lock().unwrap().clone()
}

/// `dialogs::SetLastSaved(path)` — record a saved path (internal).
pub fn set_last_saved(path: &str) {
    *last_saved().lock().unwrap() = path.to_string();
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId as _UnusedPid;
pub use windows::core::PCWSTR as _UnusedPc;
