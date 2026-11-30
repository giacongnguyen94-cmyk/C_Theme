//! Port of `src/shell/abrir.cpp` (`abrir` namespace in `shell.h`).
//!
//! The window-open animation (DWM thumbnail + DirectComposition).
//! The `Frame`/`Worker` animation loop is not ported, so `Open`
//! does the simplified reveal from `abrir.cpp:142-172`: when the
//! animation does not apply the window is simply shown; otherwise a
//! fullscreen transparent overlay carries a live DWM thumbnail of
//! the window for ~300 ms while the real window appears.

use crate::{log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWM_THUMBNAIL_PROPERTIES,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, GetWindowRect, IsWindow, RegisterClassW,
    SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::PCWSTR;

unsafe extern "system" fn proc(h: HWND, m: u32, w: windows::Win32::Foundation::WPARAM, l: LPARAM) -> windows::Win32::Foundation::LRESULT {
    match m {
        windows::Win32::UI::WindowsAndMessaging::WM_PAINT | windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
            windows::Win32::Foundation::LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

static OVERLAY: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();

fn overlay() -> &'static Mutex<HWND> {
    OVERLAY.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

/// `abrir::Open(h, bar)` — play the window-open animation for `h`.
///
/// Simplified port of `Open` (`abrir.cpp:142-172`) without the
/// `Frame`/`Worker` animation loop: the window is shown directly
/// when animations are off, reduced motion is on, the window is
/// small, or `progresso` owns it; otherwise a fullscreen overlay
/// shows a live DWM thumbnail of the window (and of `bar`) for
/// ~300 ms while the real window appears.
pub fn open(h: HWND, bar: HWND) {
    let show = || crate::shell::restaurar(h);
    if c_theme_comum::anim::reduce_motion() {
        show();
        return;
    }
    let on = crate::shell::setting("animar_janelas", "1") == "1";
    let mut wr = RECT::default();
    if !on || unsafe { !IsWindow(h).as_bool() } || unsafe { GetWindowRect(h, &mut wr).is_err() } {
        show();
        return;
    }
    if crate::progresso::owns(h) {
        show();
        return;
    }
    let mut vis = wr;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vis as *mut RECT as *mut std::ffi::c_void, std::mem::size_of::<RECT>() as u32);
    }
    if vis.right - vis.left < 120 || vis.bottom - vis.top < 80 {
        show();
        return;
    }
    let cls = wide("ShellAbrir");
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
    let ov = unsafe {
        let _ = RegisterClassW(&wc);
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let cx = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let cy = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            x,
            y,
            cx,
            cy,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        )
    };
    let Ok(ov) = ov else {
        show();
        return;
    };
    let thumb = unsafe { DwmRegisterThumbnail(ov, h) };
    let Ok(thumb) = thumb else {
        unsafe {
            let _ = DestroyWindow(ov);
        }
        log_line("abrir: sem miniatura");
        show();
        return;
    };
    let mut bar_thumb: isize = 0;
    if !bar.is_invalid() {
        unsafe {
            if IsWindow(bar).as_bool() {
                if let Ok(t) = DwmRegisterThumbnail(ov, bar) {
                    bar_thumb = t;
                }
            }
        }
    }
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: 0x1 | 0x2 | 0x8,
        rcDestination: RECT { left: vis.left, top: vis.top, right: vis.right, bottom: vis.bottom },
        rcSource: RECT { left: vis.left - wr.left, top: vis.top - wr.top, right: vis.right - wr.left, bottom: vis.bottom - wr.top },
        opacity: 255,
        fVisible: BOOL(1),
        fSourceClientAreaOnly: BOOL(0),
    };
    unsafe {
        let _ = DwmUpdateThumbnailProperties(thumb, &props);
        let _ = SetWindowPos(ov, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = ShowWindow(ov, SW_SHOWNOACTIVATE);
    }
    *overlay().lock().unwrap() = ov;
    show();
    log_line(&format!("abrir: {}x{}", vis.right - vis.left, vis.bottom - vis.top));
    // `HWND` is not `Send` in windows 0.58, so only its raw address
    // crosses into the cleanup thread.
    let ov_raw = ov.0 as usize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let ov = HWND(ov_raw as *mut std::ffi::c_void);
        unsafe {
            let _ = DwmUnregisterThumbnail(thumb);
            if bar_thumb != 0 {
                let _ = DwmUnregisterThumbnail(bar_thumb);
            }
            let _ = ShowWindow(ov, SW_HIDE);
            let _ = DestroyWindow(ov);
        }
        *overlay().lock().unwrap() = HWND::default();
    });
}
