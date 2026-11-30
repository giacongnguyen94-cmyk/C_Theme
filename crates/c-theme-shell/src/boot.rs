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
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_IMMEDIATELY, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT, ID2D1HwndRenderTarget,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::Win32::UI::HiDpi::GetDpiForWindow;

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

use windows::core::PCWSTR;
use crate::wide;
use std::collections::HashMap;

/// Cached `ID2D1HwndRenderTarget` per boot window (`Draw` in
/// `boot.cpp` keeps one per `Win`).
static TARGETS: OnceLock<Mutex<HashMap<isize, ID2D1HwndRenderTarget>>> = OnceLock::new();

fn targets() -> &'static Mutex<HashMap<isize, ID2D1HwndRenderTarget>> {
    TARGETS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `boot::Paint(h)` — Direct2D painting of the boot splash.
///
/// Port of `Draw` (`boot.cpp`): a cached `HwndRenderTarget` per
/// window, black clear, and the centred progress bar (track
/// `(0.24, 0.24, 0.25)`, fill `(0.96, 0.96, 0.96)`, 220×6 DIP at
/// the DPI scale). The Apple logo geometry (`simbolo::Load`) is not
/// ported, so the logo is skipped — the bar is the whole content
/// here.
pub fn paint(h: HWND) {
    let mut rc = windows::Win32::Foundation::RECT::default();
    unsafe {
        if GetClientRect(h, &mut rc).is_err() {
            return;
        }
    }
    let mut map = targets().lock().unwrap();
    let rt = match map.get(&(h.0 as isize)) {
        Some(rt) => rt.clone(),
        None => {
            let Ok(factory) = (unsafe { D2D1CreateFactory::<windows::Win32::Graphics::Direct2D::ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }) else {
                return;
            };
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: windows::Win32::Graphics::Direct2D::D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: h,
                pixelSize: D2D_SIZE_U { width: rc.right.max(0) as u32, height: rc.bottom.max(0) as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            };
            let Ok(rt) = (unsafe { factory.CreateHwndRenderTarget(&props, &hprops) }) else {
                return;
            };
            map.insert(h.0 as isize, rt.clone());
            rt
        }
    };
    drop(map);
    let s = unsafe { GetDpiForWindow(h) } as f32 / 96.0;
    let (w, hh) = (rc.right as f32, rc.bottom as f32);
    let shown = *progress_state().lock().unwrap();
    unsafe {
        rt.BeginDraw();
        let black = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
        rt.Clear(Some(&black as *const D2D1_COLOR_F));
        if let Ok(br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.96, g: 0.96, b: 0.96, a: 1.0 }, None) {
            let cy = hh / 2.0 - 40.0 * s;
            let bw = 220.0 * s;
            let bh = (5.0f32).max((6.0 * s).round());
            let bx = (w / 2.0 - bw / 2.0).round();
            let by = (cy + 145.0 * s).round();
            let r = bh / 2.0;
            br.SetColor(&D2D1_COLOR_F { r: 0.24, g: 0.24, b: 0.25, a: 1.0 });
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bx, top: by, right: bx + bw, bottom: by + bh }, radiusX: r, radiusY: r }, &br);
            let fw = bh.max(bw * shown);
            br.SetColor(&D2D1_COLOR_F { r: 0.96, g: 0.96, b: 0.96, a: 1.0 });
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: bx, top: by, right: bx + fw, bottom: by + bh }, radiusX: r, radiusY: r }, &br);
        }
        if let Err(e) = rt.EndDraw(None, None) {
            if e.code() == windows::Win32::Foundation::D2DERR_RECREATE_TARGET {
                targets().lock().unwrap().remove(&(h.0 as isize));
            }
        }
    }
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

/// `boot::Preview(hi)` — preview the boot splash.
///
/// Port of `Preview` (`boot.cpp`): show the splash, step the
/// progress through `{700ms: 0.08, 1300: 0.25, 1800: 0.3, 3200:
/// 0.55, 3400: 1.0}`, then finish. Returns 1 when the splash could
/// not be shown.
pub fn preview(hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    show(hi);
    if *wnd().lock().unwrap() == HWND::default() {
        return 1;
    }
    let start = std::time::Instant::now();
    for (ms, p) in [(700u64, 0.08f32), (1300, 0.25), (1800, 0.3), (3200, 0.55), (3400, 1.0)] {
        let el = start.elapsed().as_millis() as u64;
        if ms > el {
            std::thread::sleep(std::time::Duration::from_millis(ms - el));
        }
        progress(p);
    }
    done();
    0
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE as _UnusedEx;
