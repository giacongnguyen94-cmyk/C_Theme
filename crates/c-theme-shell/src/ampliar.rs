//! Port of `src/shell/ampliar.cpp` (`ampliar` namespace in `shell.h`).
//!
//! The window zoom animation (DirectComposition + DWM thumbnails).
//! The overlay window and DWM thumbnail are real; the scale animation
//! itself is stubbed.

use crate::{log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, RegisterClassW, SetWindowPos,
    ShowWindow, HMENU, HWND_TOPMOST, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WM_DESTROY, WM_PAINT, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows::core::PCWSTR;

struct Zoom {
    wnd: HWND,
    thumb: isize,
    target: HWND,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { wnd: HWND::default(), thumb: 0, target: HWND::default() }
    }
}

// `Zoom` is only ever touched behind the `ZOOM` mutex (see `crate::Shared`).
unsafe impl Send for Zoom {}
unsafe impl Sync for Zoom {}

static ZOOM: OnceLock<Mutex<Zoom>> = OnceLock::new();

fn zoom() -> &'static Mutex<Zoom> {
    ZOOM.get_or_init(|| Mutex::new(Zoom::default()))
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: windows::Win32::Foundation::WPARAM, l: LPARAM) -> windows::Win32::Foundation::LRESULT {
    match m {
        WM_PAINT => windows::Win32::Foundation::LRESULT(0),
        WM_DESTROY => windows::Win32::Foundation::LRESULT(0),
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `ampliar::Start(h, from, to, flags, bar)` — begin the zoom animation
/// for `h` (overlay + DWM thumbnail real; scale animation stubbed).
pub fn start(h: HWND, from: RECT, to: RECT, _flags: i32, _bar: u32) -> bool {
    let cls = wide("ShellAmpliar");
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
        let wnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            from.left,
            from.top,
            from.right - from.left,
            from.bottom - from.top,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        let Ok(wnd) = wnd else {
            log_line("ampliar: não foi possível criar a janela");
            return false;
        };
        let Ok(thumb) = DwmRegisterThumbnail(wnd, h) else {
            let _ = DestroyWindow(wnd);
            return false;
        };
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: 0x1 | 0x2 | 0x8, // DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE
            rcDestination: RECT { left: 0, top: 0, right: to.right - to.left, bottom: to.bottom - to.top },
            rcSource: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            opacity: 255,
            fVisible: windows::Win32::Foundation::BOOL(1),
            fSourceClientAreaOnly: windows::Win32::Foundation::BOOL(0),
        };
        let _ = DwmUpdateThumbnailProperties(thumb, &props);
        let _ = SetWindowPos(wnd, HWND_TOPMOST, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = ShowWindow(wnd, SW_SHOWNOACTIVATE);
        let mut z = zoom().lock().unwrap();
        z.wnd = wnd;
        z.thumb = thumb;
        z.target = h;
        true
    }
}

/// `ampliar::SecondPhoto(h)` — take the second frame of the animation.
///
/// No-op with an explanation: the Rust `start()` shows the overlay
/// immediately and the DWM thumbnail is live, so there is no second
/// frame to capture — the C++ version operates on the unported
/// `g_anims` list.
pub fn second_photo(_h: HWND) {}

/// `ampliar::Shown(h)` — the zoomed window is now shown.
///
/// No-op with an explanation: the Rust `start()` shows the overlay
/// immediately, so there is no pending show to trigger — the C++
/// version completes an entry in the unported `g_anims` list.
pub fn shown(_h: HWND) {}

/// `ampliar::Fechar(h, bar)` — close the zoom overlay for `h`.
pub fn fechar(h: HWND, _bar: LPARAM) -> bool {
    let mut z = zoom().lock().unwrap();
    if z.target != h && z.target != HWND::default() {
        return false;
    }
    if z.thumb != 0 {
        unsafe {
            let _ = DwmUnregisterThumbnail(z.thumb);
        }
        z.thumb = 0;
    }
    if z.wnd != HWND::default() {
        unsafe {
            let _ = DestroyWindow(z.wnd);
        }
        z.wnd = HWND::default();
    }
    z.target = HWND::default();
    true
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::GetWindowRect as _UnusedRect;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE as _UnusedEx;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE as _UnusedStyle;
pub use windows::Win32::UI::WindowsAndMessaging::SW_HIDE as _UnusedHide;
