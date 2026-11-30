//! Port of `src/shell/pastas.cpp` (`pastas` namespace in `shell.h`).
//!
//! Replaces Explorer (`CabinetWClass`) windows with Finder. The
//! watcher is a real WinEvent hook.

use crate::{from_wide, log_line};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::VT_I4;
use windows::core::VARIANT;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    IFolderView, IPersistFolder2, IShellBrowser, IShellWindows, SHGetPathFromIDListW, ShellWindows,
};
use windows::core::Interface;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindowThreadProcessId, PostMessageW, EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT, WM_CLOSE,
};
use windows::core::PCWSTR;

static RUNNING: AtomicBool = AtomicBool::new(false);
static HOOK: OnceLock<crate::Shared<Mutex<HWINEVENTHOOK>>> = OnceLock::new();

fn hook() -> &'static Mutex<HWINEVENTHOOK> {
    HOOK.get_or_init(|| crate::Shared(Mutex::new(HWINEVENTHOOK::default())))
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n as usize])
}

fn is_cabinet(h: HWND) -> bool {
    class_of(h) == "CabinetWClass"
}

fn replace_with_finder(h: HWND) {
    let exe = crate::shell::dir();
    let finder = exe.replace("C_ThemeShell.exe", "C_ThemeFinder.exe");
    let path = pasta_explorer(h);
    log_line(&format!("pastas: a substituir o Explorer por Finder ({path})"));
    crate::shell::abrir("", &finder, Some(&format!("\"{path}\"")), None, 1);
    unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// The folder path shown by an Explorer (`CabinetWClass`) window, via the
/// `IShellWindows` COM enumeration (mirrors `pastas.cpp`).
fn pasta_explorer(h: HWND) -> String {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(windows_) = CoCreateInstance::<Option<&windows::core::IUnknown>, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else {
            return String::new();
        };
        let Ok(count) = windows_.Count() else { return String::new() };
        for i in 0..count {
            let mut raw: windows::core::imp::VARIANT = unsafe { std::mem::zeroed() };
            raw.Anonymous.Anonymous.vt = VT_I4.0;
            raw.Anonymous.Anonymous.Anonymous.lVal = i;
            let idx = unsafe { VARIANT::from_raw(raw) };
            let Ok(disp) = windows_.Item(&idx) else { continue };
            let Ok(browser) = disp.cast::<IShellBrowser>() else { continue };
            let Ok(phwnd) = browser.GetWindow() else { continue };
            if phwnd != h {
                continue;
            }
            let Ok(view) = browser.QueryActiveShellView() else { continue };
            let Ok(fv) = view.cast::<IFolderView>() else { continue };
            let Ok(persist) = fv.GetFolder::<IPersistFolder2>() else { continue };
            let Ok(pidl) = persist.GetCurFolder() else { continue };
            let mut buf = [0u16; 260];
            let path = if SHGetPathFromIDListW(pidl, &mut buf).as_bool() {
                from_wide(&buf)
            } else {
                String::new()
            };
            CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
            return path;
        }
        String::new()
    }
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
    if event == EVENT_OBJECT_SHOW && is_cabinet(hwnd) {
        replace_with_finder(hwnd);
    }
}

/// `pastas::Start()` — start replacing Explorer windows with Finder.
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
    log_line("pastas: a vigiar janelas do Explorer");
}

/// `pastas::Stop()` — stop the watcher.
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

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId as _UnusedPid;
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
