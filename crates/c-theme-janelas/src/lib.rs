//! `c-theme-janelas` — Rust port of `src/janelas/macjanela.cpp` and
//! `src/janelas/controles.cpp` (`C_ThemeWindow.dll`).
//!
//! The DLL subclasses top-level windows and draws the Mac traffic
//! lights + title-bar overlay. The subclassing, the 32-bit host and
//! the corner overlay windows are ported; the Direct2D painting and
//! the DirectComposition strip are stubbed.
//!
//! Exports: `GetMsgProc` (the `WH_GETMESSAGE` hook), `C_ThemeHost`
//! (the `rundll32` entry for the 32-bit host), `DllMain`.

pub mod controles;
pub mod macjanela;

use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetMessageW, HHOOK, HMENU, HWND_MESSAGE,
    MSG, PostQuitMessage, RegisterClassW, SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx,
    WH_GETMESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WM_APP, WM_DESTROY, WS_POPUP,
};
use windows::core::PCWSTR;

const HOST_HOOK: u32 = WM_APP + 1;
const HOST_QUIT: u32 = WM_APP + 2;

/// A `Send` + `Sync` wrapper for values held in `static`s — same
/// pattern as `c-theme-shell`'s `crate::Shared`: in windows 0.58 the
/// Win32 handle types (`HINSTANCE`, `HHOOK`, …) wrap `*mut c_void`
/// and lost `Send` + `Sync`, so a `static OnceLock<Mutex<HINSTANCE>>`
/// no longer compiles. Every `Shared` value here is a plain handle
/// only ever touched behind a `Mutex`, so the wrapper restores the
/// sharing contract the 0.52 code relied on. Transparent
/// (`Deref`/`DerefMut`); changes nothing at runtime.
#[derive(Clone, Copy, Default, Debug)]
pub struct Shared<T>(pub T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}
impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

static DLL_HINST: OnceLock<Shared<Mutex<HINSTANCE>>> = OnceLock::new();
static HOST_HOOK_H: OnceLock<Shared<Mutex<HHOOK>>> = OnceLock::new();

fn dll_hinst() -> &'static Mutex<HINSTANCE> {
    DLL_HINST.get_or_init(|| Shared(Mutex::new(HINSTANCE::default())))
}

fn host_hook() -> &'static Mutex<HHOOK> {
    HOST_HOOK_H.get_or_init(|| Shared(Mutex::new(HHOOK::default())))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `GetMsgProc` — the `WH_GETMESSAGE` hook (exported).
#[no_mangle]
pub unsafe extern "system" fn GetMsgProc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = macjanela::on_get_message(code, wparam, lparam);
    if handled {
        return LRESULT(0);
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

unsafe extern "system" fn host_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        HOST_HOOK => {
            // wParam = thread id to hook.
            let tid = w.0 as u32;
            let hinst = *dll_hinst().lock().unwrap();
            let hook = SetWindowsHookExW(
                WH_GETMESSAGE,
                Some(GetMsgProc),
                windows::Win32::Foundation::HMODULE(hinst.0),
                tid,
            );
            if let Ok(hook) = hook {
                *host_hook().lock().unwrap() = hook;
            }
            LRESULT(0)
        }
        HOST_QUIT => {
            let mut hook = host_hook().lock().unwrap();
            if *hook != HHOOK::default() {
                let _ = UnhookWindowsHookEx(*hook);
                *hook = HHOOK::default();
            }
            let _ = DestroyWindow(h);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `C_ThemeHost` — the `rundll32` entry for the 32-bit host
/// (`rundll32.exe "<dll>",C_ThemeHost`).
#[no_mangle]
pub unsafe extern "system" fn C_ThemeHost(_hwnd: HWND, hinst: HINSTANCE, _cmdline: windows::core::PCSTR, _show: i32) {
    *dll_hinst().lock().unwrap() = hinst;
    let cls = wide("MacJanela32Host");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(host_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    let _ = RegisterClassW(&wc);
    let wnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR::from_raw(cls.as_ptr()),
        PCWSTR::null(),
        WS_POPUP,
        0, 0, 0, 0,
        HWND_MESSAGE,
        HMENU::default(),
        hinst,
        None,
    );
    if wnd.is_err() {
        return;
    }
    let _ = ShowWindow(wnd.unwrap(), windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
        let _ = TranslateMessage(&msg);
        let _ = windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
    }
}

/// `DllMain` — `DLL_PROCESS_ATTACH` disables thread library calls.
#[no_mangle]
pub unsafe extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut core::ffi::c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        let _ = DisableThreadLibraryCalls(hinst);
        *dll_hinst().lock().unwrap() = hinst;
        macjanela::init();
    }
    BOOL(1)
}
