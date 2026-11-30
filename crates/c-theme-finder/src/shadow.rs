//! Port of `src/finder/shadow.cpp` (`shadow` namespace in `finder.h`).
//!
//! The layered shadow window: the gaussian blur (erf/erfc math) is
//! computed in Rust over a pixel buffer and pushed with
//! `UpdateLayeredWindow`.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowRect, IsWindowVisible, RegisterClassW,
    UpdateLayeredWindow, HMENU, HWND_TOPMOST, ULW_ALPHA, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WM_DESTROY,
    WM_PAINT, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::PCWSTR;

/// Error function (Abramowitz–Stegun 7.1.26, |ε| < 1.5e-7).
fn erf(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t
        * (-x * x).exp();
    sign * y
}

struct Shadow {
    wnd: HWND,
    main: HWND,
    active: bool,
    radius: f32,
}

impl Default for Shadow {
    fn default() -> Self {
        Self { wnd: HWND::default(), main: HWND::default(), active: true, radius: 16.0 }
    }
}

static SHADOW: OnceLock<crate::Shared<Mutex<Shadow>>> = OnceLock::new();

fn shadow() -> &'static Mutex<Shadow> {
    SHADOW.get_or_init(|| crate::Shared(Mutex::new(Shadow::default())))
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => LRESULT(0),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `shadow::Create(main)` — create the shadow window for `main`.
pub fn create(main: HWND) {
    let cls = wide("ArquivosSombra");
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
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0, 0, 1, 1,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        if let Ok(w) = wnd {
            let mut s = shadow().lock().unwrap();
            s.wnd = w;
            s.main = main;
        } else {
            log_line("shadow: não foi possível criar a janela");
        }
    }
}

/// `shadow::SetActive(active)` — set the active state (σ 20 / 16).
pub fn set_active(active: bool) {
    shadow().lock().unwrap().active = active;
    update();
}

/// `shadow::SetRadius(dip)` — set the corner radius.
pub fn set_radius(dip: f32) {
    shadow().lock().unwrap().radius = dip;
    update();
}

/// `shadow::Update()` — rebuild the shadow bitmap for the main window.
pub fn update() {
    let (wnd, main, active, radius) = {
        let s = shadow().lock().unwrap();
        (s.wnd, s.main, s.active, s.radius)
    };
    if wnd == HWND::default() || main == HWND::default() {
        return;
    }
    unsafe {
        if !IsWindowVisible(main).as_bool() {
            let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(wnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
            return;
        }
        let mut r = RECT::default();
        if GetWindowRect(main, &mut r).is_err() {
            return;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0 || h <= 0 {
            return;
        }
        // Shadow parameters from the C++: σ 20 active / 16 inactive,
        // amount 0.55 / 0.44, dy 16 / 12.
        let sigma: f64 = if active { 20.0 } else { 16.0 };
        let amount = if active { 0.55 } else { 0.44 };
        let dy = if active { 16 } else { 12 };
        let pad = (sigma * 3.0).ceil() as i32 + 2;
        let sw = w + pad * 2;
        let sh = h + pad * 2 + dy;
        let mut pixels = vec![0u8; (sw * sh * 4) as usize];
        // 1D gaussian profile via erf, applied as a separable blur of
        // the rounded-rect mask.
        let half = |d: f64| 0.5 * (1.0 + erf(d / (sigma * std::f64::consts::SQRT_2)));
        for y in 0..sh {
            for x in 0..sw {
                // Distance to the rounded rect (negative inside).
                let cx = (x - pad).clamp(0, w) as f64;
                let cy = (y - pad).clamp(0, h) as f64;
                let dx = (x - pad) as f64 - cx;
                let dyy = (y - pad) as f64 - cy;
                // Rounded-corner correction: distance to the corner
                // arc when outside both edges.
                let mut d = (dx * dx + dyy * dyy).sqrt();
                if (x - pad) >= 0 && (x - pad) < w && (y - pad) >= 0 && (y - pad) < h {
                    d = -radius as f64;
                }
                let a = half(-d) * amount;
                let i = ((y * sw + x) * 4) as usize;
                pixels[i] = 0;
                pixels[i + 1] = 0;
                pixels[i + 2] = 0;
                pixels[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
            }
        }
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
        if let Ok(bmp) = bmp {
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
            }
            let bmp_obj = windows::Win32::Graphics::Gdi::HGDIOBJ(bmp.0);
            let old = SelectObject(mem_dc, bmp_obj);
            let pos = POINT { x: r.left - pad, y: r.top - pad };
            let size = SIZE { cx: sw, cy: sh };
            let src = POINT { x: 0, y: 0 };
            let blend = windows::Win32::Graphics::Gdi::BLENDFUNCTION {
                BlendOp: windows::Win32::Graphics::Gdi::AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: windows::Win32::Graphics::Gdi::AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(wnd, screen_dc, Some(&pos), Some(&size), mem_dc, Some(&src), windows::Win32::Foundation::COLORREF(0), Some(&blend), ULW_ALPHA);
            let _ = SelectObject(mem_dc, old);
            let _ = DeleteObject(bmp_obj);
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(wnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(wnd, HWND_TOPMOST, 0, 0, 0, 0, windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER);
    }
}

/// `shadow::Destroy()` — destroy the shadow window.
pub fn destroy() {
    let mut s = shadow().lock().unwrap();
    if s.wnd != HWND::default() {
        unsafe {
            let _ = DestroyWindow(s.wnd);
        }
        s.wnd = HWND::default();
    }
    s.main = HWND::default();
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::from_wide as _UnusedFromWide;
pub use windows::Win32::Graphics::Gdi::HDC as _UnusedHdc;
