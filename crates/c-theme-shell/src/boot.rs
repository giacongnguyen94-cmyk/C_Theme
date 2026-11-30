//! Port of `src/shell/boot.cpp` (`boot` namespace in `shell.h`).
//!
//! The boot splash: a fullscreen window with a progress value. The
//! window and progress state are real; the Direct2D painting is
//! stubbed.

use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW,
    SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, WINDOW_EX_STYLE, WNDCLASSW, WM_DESTROY, WM_PAINT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;
use crate::wide;

static WND: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static PROGRESS: OnceLock<Mutex<f32>> = OnceLock::new();
static DONE: AtomicBool = AtomicBool::new(false);

fn wnd() -> &'static Mutex<HWND> {
    WND.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

fn progress_state() -> &'static Mutex<f32> {
    PROGRESS.get_or_init(|| Mutex::new(0.0))
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            *wnd().lock().unwrap() = HWND::default();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `boot::Paint(h)` — Direct2D painting of the boot splash (stub).
pub fn paint(_h: HWND) {
    unimplemented!("Direct2D: boot::Paint")
}

/// `boot::Show(hi)` — show the boot splash.
pub fn show(_hi: windows::Win32::Foundation::HINSTANCE) {
    let cls = wide("ShellBoot");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: windows::Win32::Foundation::HINSTANCE::default(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let cx = GetSystemMetrics(SM_CXSCREEN);
        let cy = GetSystemMetrics(SM_CYSCREEN);
        let wnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0, 0, cx, cy,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        if let Ok(w) = wnd {
            *self::wnd().lock().unwrap() = w;
            let _ = SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER);
            let _ = ShowWindow(w, SW_SHOW);
            log_line("boot: splash visível");
        }
    }
}

/// `boot::Progress(p)` — update the boot progress (0.0–1.0).
pub fn progress(p: f32) {
    *progress_state().lock().unwrap() = p.clamp(0.0, 1.0);
    let w = *wnd().lock().unwrap();
    if w != HWND::default() {
        unsafe {
            let _ = InvalidateRect(w, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `boot::Done()` — hide the boot splash.
pub fn done() {
    DONE.store(true, Ordering::Relaxed);
    let w = *wnd().lock().unwrap();
    if w != HWND::default() {
        unsafe {
            let _ = ShowWindow(w, SW_HIDE);
            let _ = DestroyWindow(w);
        }
    }
    log_line("boot: concluído");
}

/// `boot::Preview(hi)` — preview the boot splash (stub).
pub fn preview(_hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    unimplemented!("Direct2D: boot::Preview")
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE as _UnusedEx;
