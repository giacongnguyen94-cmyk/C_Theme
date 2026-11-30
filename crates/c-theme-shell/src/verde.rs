//! Port of `src/shell/verde.cpp` (`verde` namespace in `shell.h`).
//!
//! The green-button tiling menu. Window placement (`Visible`/`Place`),
//! the tiling actions (`Executar`) and the other-window collection
//! (`Outras`) are ported for real; the panel painting is Direct2D and
//! stubbed.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, GetWindowRgnBox, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, GetPropW, GetTopWindow, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, KillTimer, PostMessageW, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, GW_HWNDNEXT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, HMENU, HWND_MESSAGE, HWND_TOPMOST,
    SW_HIDE, SW_MAXIMIZE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOMOVE, SWP_NOZORDER,
    SWP_SHOWWINDOW, WM_ACTIVATE, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_PAINT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MAXIMIZEBOX, WS_POPUP, WS_THICKFRAME, WA_INACTIVE,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteTextFormat,
};
use windows::core::PCWSTR;

// Panel geometry (from verde.cpp).
const W: f32 = 264.0;
const H: f32 = 218.0;
const M: f32 = 13.0;
const CELL_W: f32 = 54.0;
const CELL_H: f32 = 44.0;
const R: f32 = 12.0;
#[allow(dead_code)]
const Y_H1: f32 = 6.0;
const Y_P1: f32 = 32.0;
#[allow(dead_code)]
const Y_S1: f32 = 80.0;
#[allow(dead_code)]
const Y_H2: f32 = 91.0;
const Y_P2: f32 = 117.0;
#[allow(dead_code)]
const Y_S2: f32 = 165.0;
const Y_FS: f32 = 182.0;
const T_ALT: usize = 1;

struct Ico {
    name: &'static str,
    id: i32,
    r: [[f32; 4]; 4],
    n: usize,
}

const MOVE: &[Ico] = &[
    Ico { name: "Esquerda", id: 10, r: [[0.0, 0.0, 0.5, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Direita", id: 11, r: [[0.5, 0.0, 1.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Superior", id: 12, r: [[0.0, 0.0, 1.0, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Inferior", id: 13, r: [[0.0, 0.5, 1.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
];
const MOVE_ALT: &[Ico] = &[
    Ico { name: "Superior Esquerda", id: 20, r: [[0.0, 0.0, 0.5, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Superior Direita", id: 21, r: [[0.5, 0.0, 1.0, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Inferior Esquerda", id: 22, r: [[0.0, 0.5, 0.5, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Inferior Direita", id: 23, r: [[0.5, 0.5, 1.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
];
const FILL: &[Ico] = &[
    Ico { name: "Preencher", id: 1, r: [[0.0, 0.0, 1.0, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Esquerda e Direita", id: 30, r: [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0], [0.0; 4], [0.0; 4]], n: 2 },
    Ico { name: "Esquerda e Quartos", id: 31, r: [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 0.5], [0.5, 0.5, 1.0, 1.0], [0.0; 4]], n: 3 },
    Ico { name: "Quartos", id: 32, r: [[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]], n: 4 },
];
const FILL_ALT: &[Ico] = &[
    Ico { name: "Centralizar", id: 2, r: [[0.2, 0.15, 0.8, 0.85], [0.0; 4], [0.0; 4], [0.0; 4]], n: 1 },
    Ico { name: "Direita e Esquerda", id: 33, r: [[0.5, 0.0, 1.0, 1.0], [0.0, 0.0, 0.5, 1.0], [0.0; 4], [0.0; 4]], n: 2 },
    Ico { name: "Direita e Quartos", id: 34, r: [[0.5, 0.0, 1.0, 1.0], [0.0, 0.0, 0.5, 0.5], [0.0, 0.5, 0.5, 1.0], [0.0; 4]], n: 3 },
    Ico { name: "Quartos", id: 32, r: [[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]], n: 4 },
];

fn ico_at(k: i32, alt: bool) -> &'static Ico {
    if k < 4 {
        if alt { &MOVE_ALT[k as usize] } else { &MOVE[k as usize] }
    } else if alt {
        &FILL_ALT[(k - 4) as usize]
    } else {
        &FILL[(k - 4) as usize]
    }
}

fn cell_rect(k: i32) -> (f32, f32, f32, f32) {
    let gap = (W - 2.0 * M - 4.0 * CELL_W) / 3.0;
    let y = if k < 4 { Y_P1 } else { Y_P2 };
    let x = M + ((k % 4) as f32) * (CELL_W + gap);
    (x, y, x + CELL_W, y + CELL_H)
}

fn fs_rect() -> (f32, f32, f32, f32) {
    (5.0, Y_FS, W - 5.0, Y_FS + 24.0)
}

fn hit_at(px: f32, py: f32) -> i32 {
    for k in 0..8 {
        let (l, t, r, b) = cell_rect(k);
        if px >= l && px < r && py >= t && py < b {
            return k;
        }
    }
    let (l, t, r, b) = fs_rect();
    if px >= l && px < r && py >= t && py < b {
        return 8;
    }
    -1
}

/// `verde::Visible(h, wr)` — the visible rect of `h` (DWM extended frame
/// bounds, or the MacJanela region box).
pub fn visible(h: HWND, wr: &mut RECT) -> RECT {
    unsafe {
        let _ = GetWindowRect(h, wr);
    }
    let mut vis = *wr;
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vis as *mut RECT as *mut std::ffi::c_void, std::mem::size_of::<RECT>() as u32).is_err() {
            vis = *wr;
        }
        if GetPropW(h, PCWSTR::from_raw(wide("MacJanela").as_ptr())) != windows::Win32::Foundation::HANDLE::default() {
            let mut bx = RECT::default();
            if GetWindowRgnBox(h, &mut bx).0 != 0 && bx.right > bx.left {
                vis = RECT { left: wr.left + bx.left, top: wr.top + bx.top, right: wr.left + bx.right, bottom: wr.top + bx.bottom };
            }
        }
    }
    vis
}

/// `verde::Place(h, want)` — move `h` to `want`, accounting for the
/// visible-vs-window offset.
pub fn place(h: HWND, want: RECT) {
    unsafe {
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let mut wr = RECT::default();
        let vis = visible(h, &mut wr);
        let r = RECT {
            left: want.left - (vis.left - wr.left),
            top: want.top - (vis.top - wr.top),
            right: want.right + (wr.right - vis.right),
            bottom: want.bottom + (wr.bottom - vis.bottom),
        };
        let _ = SetWindowPos(h, HWND::default(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = SetForegroundWindow(h);
    }
}

/// `verde::Outras(target, n)` — up to `n` other visible top-level windows.
pub fn outras(target: HWND, n: usize) -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        let mut h = GetTopWindow(HWND::default()).unwrap_or_default();
        while h != HWND::default() && v.len() < n {
            let next = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
            let mut skip = h == target || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || GetWindow(h, GW_OWNER).unwrap_or_default() != HWND::default();
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            if (ex & (windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW.0 as i32 | WS_EX_NOACTIVATE.0 as i32)) != 0 {
                skip = true;
            }
            if (GetWindowLongW(h, GWL_STYLE) & WS_CAPTION.0 as i32) == 0 || GetWindowTextLengthW(h) == 0 {
                skip = true;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == windows::Win32::System::Threading::GetCurrentProcessId() {
                skip = true;
            }
            let mut cloaked = BOOL(0);
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut BOOL as *mut std::ffi::c_void, std::mem::size_of::<BOOL>() as u32);
            if cloaked.as_bool() {
                skip = true;
            }
            if !skip {
                v.push(h);
            }
            h = next;
        }
    }
    v
}

/// `verde::Executar(target, id)` — perform tiling action `id` on `target`.
pub fn executar(target: HWND, id: i32) {
    if id == 0 || !unsafe { IsWindow(target) }.as_bool() {
        return;
    }
    let mon = unsafe { MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    let a = mi.rcWork;
    let cx = (a.left + a.right) / 2;
    let cy = (a.top + a.bottom) / 2;
    log_line(&format!("menu verde: opção {id}"));
    match id {
        1 => {
            if unsafe { GetPropW(target, PCWSTR::from_raw(wide("MacJanela").as_ptr())) } != windows::Win32::Foundation::HANDLE::default() {
                let zoom = unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(PCWSTR::from_raw(wide("MacJanelaAmpliar").as_ptr())) };
                if unsafe { GetPropW(target, PCWSTR::from_raw(wide("MacJanelaAmpliada").as_ptr())) } == windows::Win32::Foundation::HANDLE::default() {
                    unsafe {
                        let _ = PostMessageW(target, zoom, WPARAM(0), LPARAM(0));
                    }
                }
                unsafe {
                    let _ = SetForegroundWindow(target);
                }
            } else {
                place(target, a);
            }
        }
        2 => {
            let mut wr = RECT::default();
            let v = visible(target, &mut wr);
            let w = (v.right - v.left).min(a.right - a.left);
            let hh = (v.bottom - v.top).min(a.bottom - a.top);
            place(target, RECT { left: cx - w / 2, top: cy - hh / 2, right: cx - w / 2 + w, bottom: cy - hh / 2 + hh });
        }
        10 => place(target, RECT { left: a.left, top: a.top, right: cx, bottom: a.bottom }),
        11 => place(target, RECT { left: cx, top: a.top, right: a.right, bottom: a.bottom }),
        12 => place(target, RECT { left: a.left, top: a.top, right: a.right, bottom: cy }),
        13 => place(target, RECT { left: a.left, top: cy, right: a.right, bottom: a.bottom }),
        20 => place(target, RECT { left: a.left, top: a.top, right: cx, bottom: cy }),
        21 => place(target, RECT { left: cx, top: a.top, right: a.right, bottom: cy }),
        22 => place(target, RECT { left: a.left, top: cy, right: cx, bottom: a.bottom }),
        23 => place(target, RECT { left: cx, top: cy, right: a.right, bottom: a.bottom }),
        30 | 33 => {
            let o = outras(target, 1);
            let left = id == 30;
            place(target, if left { RECT { left: a.left, top: a.top, right: cx, bottom: a.bottom } } else { RECT { left: cx, top: a.top, right: a.right, bottom: a.bottom } });
            if let Some(&w) = o.first() {
                place(w, if left { RECT { left: cx, top: a.top, right: a.right, bottom: a.bottom } } else { RECT { left: a.left, top: a.top, right: cx, bottom: a.bottom } });
            }
            unsafe {
                let _ = SetForegroundWindow(target);
            }
        }
        31 | 34 => {
            let o = outras(target, 2);
            let left = id == 31;
            place(target, if left { RECT { left: a.left, top: a.top, right: cx, bottom: a.bottom } } else { RECT { left: cx, top: a.top, right: a.right, bottom: a.bottom } });
            let (x0, x1) = if left { (cx, a.right) } else { (a.left, cx) };
            if let Some(&w) = o.first() {
                place(w, RECT { left: x0, top: a.top, right: x1, bottom: cy });
            }
            if let Some(&w) = o.get(1) {
                place(w, RECT { left: x0, top: cy, right: x1, bottom: a.bottom });
            }
            unsafe {
                let _ = SetForegroundWindow(target);
            }
        }
        32 => {
            let o = outras(target, 3);
            place(target, RECT { left: a.left, top: a.top, right: cx, bottom: cy });
            let q = [
                RECT { left: cx, top: a.top, right: a.right, bottom: cy },
                RECT { left: a.left, top: cy, right: cx, bottom: a.bottom },
                RECT { left: cx, top: cy, right: a.right, bottom: a.bottom },
            ];
            for (i, &w) in o.iter().enumerate() {
                place(w, q[i]);
            }
            unsafe {
                let _ = SetForegroundWindow(target);
            }
        }
        40 => unsafe {
            let _ = ShowWindow(target, SW_MAXIMIZE);
            let _ = SetForegroundWindow(target);
        },
        41 => place(target, RECT { left: mi.rcMonitor.left, top: a.top, right: cx, bottom: a.bottom }),
        42 => place(target, RECT { left: cx, top: a.top, right: mi.rcMonitor.right, bottom: a.bottom }),
        _ => {}
    }
}

// ---- tiling panel ----------------------------------------------------------

struct Tiling {
    wnd: HWND,
    back: HWND,
    target: HWND,
    glass: bool,
    alt: bool,
    sub: bool,
    hover: i32,
    gpu: crate::ui::GpuSurface,
}

// `Tiling` is only ever touched behind the `TILING` mutex (see `crate::Shared`).
unsafe impl Send for Tiling {}
unsafe impl Sync for Tiling {}

impl Default for Tiling {
    fn default() -> Self {
        Self { wnd: HWND::default(), back: HWND::default(), target: HWND::default(), glass: false, alt: false, sub: false, hover: -1, gpu: crate::ui::GpuSurface::default() }
    }
}

static TILING: OnceLock<Mutex<Tiling>> = OnceLock::new();

fn tiling() -> &'static Mutex<Tiling> {
    TILING.get_or_init(|| Mutex::new(Tiling::default()))
}

fn tiling_hide() {
    let mut t = tiling().lock().unwrap();
    if t.wnd != HWND::default() {
        unsafe {
            let _ = KillTimer(t.wnd, T_ALT);
            let _ = ShowWindow(t.wnd, SW_HIDE);
            let _ = ShowWindow(t.back, SW_HIDE);
        }
    }
    t.hover = -1;
    t.sub = false;
}

unsafe extern "system" fn tiling_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            tiling_paint();
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == T_ALT {
                let alt = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(VK_MENU.0 as i32) } < 0;
                let mut t = tiling().lock().unwrap();
                if alt != t.alt {
                    t.alt = alt;
                    drop(t);
                    tiling_paint();
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let sc = crate::ui::scale(h);
            let x = ((l.0 as u32 & 0xFFFF) as u16 as i16) as f32 / sc;
            let y = (((l.0 as u32 >> 16) & 0xFFFF) as u16 as i16) as f32 / sc;
            let hv = hit_at(x, y);
            let mut t = tiling().lock().unwrap();
            if hv != t.hover {
                t.hover = hv;
                let sub = hv == 8;
                drop(t);
                tiling_paint();
                if sub {
                    tiling_fullscreen_sub();
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut t = tiling().lock().unwrap();
            if t.hover != -1 && !t.sub {
                t.hover = -1;
                drop(t);
                tiling_paint();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let sc = crate::ui::scale(h);
            let x = ((l.0 as u32 & 0xFFFF) as u16 as i16) as f32 / sc;
            let y = (((l.0 as u32 >> 16) & 0xFFFF) as u16 as i16) as f32 / sc;
            let k = hit_at(x, y);
            if k == 8 {
                tiling_fullscreen_sub();
                return LRESULT(0);
            }
            if k >= 0 {
                let alt = tiling().lock().unwrap().alt;
                let id = ico_at(k, alt).id;
                tiling_hide();
                let target = tiling().lock().unwrap().target;
                executar(target, id);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if w.0 as u32 == VK_ESCAPE.0 as u32 {
                tiling_hide();
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN | WM_SYSKEYUP => {
            let alt = m == WM_SYSKEYDOWN;
            if w.0 as u32 == VK_MENU.0 as u32 {
                let mut t = tiling().lock().unwrap();
                if alt != t.alt {
                    t.alt = alt;
                    drop(t);
                    tiling_paint();
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (w.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let sub = tiling().lock().unwrap().sub;
                if !sub {
                    tiling_hide();
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

unsafe extern "system" fn tiling_back_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE {
        return LRESULT(3); // MA_NOACTIVATE
    }
    DefWindowProcW(h, m, w, l)
}

/// `tiling::Paint()` — Direct2D painting of the tiling panel.
///
/// Direct port of `Paint()` (`verde.cpp`): the glass background (or
/// the GPU-surface fallback), the liquid rim, the two section
/// headers, the 8 layout cells with their mini window diagrams, the
/// separators and the fullscreen row — then the backdrop pieces /
/// fade for the glass background window.
pub fn tiling_paint() {
    let (wnd, back, glass, alt, sub, hover) = {
        let t = tiling().lock().unwrap();
        (t.wnd, t.back, t.glass, t.alt, t.sub, t.hover)
    };
    if wnd == HWND::default() || !unsafe { IsWindowVisible(wnd) }.as_bool() {
        return;
    }
    let sc = crate::ui::scale(wnd);
    let wpx = (W * sc).round() as i32;
    let hpx = (H * sc).round() as i32;
    let mut t = tiling().lock().unwrap();
    let Some(dc) = crate::ui::gpu_begin(&mut t.gpu, wpx, hpx, sc) else {
        return;
    };
    let dark = crate::ui::dark();
    let text = if dark { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.92 } } else { D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.88 } };
    let text2 = if dark { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.55 } } else { D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.50 } };
    let accent = D2D1_COLOR_F { r: 0.0, g: 0.39, b: 0.88, a: 1.0 };
    let rt: &ID2D1RenderTarget = &dc;
    let Ok(br) = (unsafe { rt.CreateSolidColorBrush(&text, None) }) else {
        crate::ui::gpu_end(&mut t.gpu);
        return;
    };
    let rect = |l: f32, tp: f32, r: f32, b: f32| D2D_RECT_F { left: l, top: tp, right: r, bottom: b };
    let all = rect(0.0, 0.0, W, H);
    unsafe {
        if !glass {
            br.SetColor(&if dark { D2D1_COLOR_F { r: 0.17, g: 0.17, b: 0.18, a: 0.95 } } else { D2D1_COLOR_F { r: 0.96, g: 0.96, b: 0.965, a: 0.95 } });
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: all, radiusX: R, radiusY: R }, &br);
        }
        crate::liquid::rim(&dc, all, R, dark, 1.0, 1.0, -1.0, -1.0);
    }
    let tf = crate::ui::format(13.0, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
    let th = crate::ui::format(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, DWRITE_TEXT_ALIGNMENT_LEADING);
    for f in [&tf, &th] {
        if let Some(f) = f {
            unsafe {
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            }
        }
    }
    let txt = |s: &str, f: &Option<IDWriteTextFormat>, r: D2D_RECT_F, col: D2D1_COLOR_F| {
        let Some(f) = f else { return };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            br.SetColor(&col);
            let _ = rt.DrawText(&u, f, &r, &br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    };
    let h1 = if (0..4).contains(&hover) {
        c_theme_idioma::tr(ico_at(hover, alt).name).to_string()
    } else {
        c_theme_idioma::tr("Mover e Redimensionar").to_string()
    };
    let h2 = if (4..8).contains(&hover) {
        c_theme_idioma::tr(ico_at(hover, alt).name).to_string()
    } else {
        c_theme_idioma::tr("Preencher e Organizar").to_string()
    };
    txt(&h1, &th, rect(M + 1.0, Y_H1, W - M, Y_H1 + 24.0), text2);
    txt(&h2, &th, rect(M + 1.0, Y_H2, W - M, Y_H2 + 24.0), text2);
    for k in 0..8 {
        let (l, tp, r, b) = cell_rect(k);
        let c = rect(l, tp, r, b);
        let hot = hover == k;
        unsafe {
            if hot {
                br.SetColor(&if dark { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.12 } } else { D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.07 } });
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: c, radiusX: 9.0, radiusY: 9.0 }, &br);
            }
        }
        let cx = (c.left + c.right) / 2.0;
        let cy = (c.top + c.bottom) / 2.0;
        let (sw, sh) = (34.0f32, 24.0f32);
        let s = rect(cx - sw / 2.0, cy - sh / 2.0, cx + sw / 2.0, cy + sh / 2.0);
        let ic = ico_at(k, alt);
        for i in 0..ic.n {
            let q = ic.r[i];
            let mut a = rect(
                s.left + 2.5 + (sw - 5.0) * q[0],
                s.top + 2.5 + (sh - 5.0) * q[1],
                s.left + 2.5 + (sw - 5.0) * q[2],
                s.top + 2.5 + (sh - 5.0) * q[3],
            );
            a.left += 0.75;
            a.top += 0.75;
            a.right -= 0.75;
            a.bottom -= 0.75;
            unsafe {
                br.SetColor(&if hot { accent } else if i == 0 { text } else { text2 });
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: a, radiusX: 2.0, radiusY: 2.0 }, &br);
            }
        }
        unsafe {
            br.SetColor(&if hot { accent } else { text2 });
            let _ = dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: s, radiusX: 5.0, radiusY: 5.0 }, &br, 1.2, None);
        }
    }
    for y in [Y_S1, Y_S2] {
        unsafe {
            br.SetColor(&if dark { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 } } else { D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.10 } });
            dc.FillRectangle(&rect(M, y + 5.0, W - M, y + 5.0 + 1.0 / sc), &br);
        }
    }
    let (fl, ft, fr, fb) = fs_rect();
    let fs = rect(fl, ft, fr, fb);
    let fhot = hover == 8 || sub;
    unsafe {
        if fhot {
            br.SetColor(&accent);
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fs, radiusX: 8.0, radiusY: 8.0 }, &br);
        }
    }
    txt(
        c_theme_idioma::tr("Tela Cheia"),
        &tf,
        rect(M + 1.0, fs.top, W - M, fs.bottom),
        if fhot { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } } else { text },
    );
    unsafe {
        let x = W - M - 6.0;
        let y = (fs.top + fs.bottom) / 2.0;
        br.SetColor(&if fhot { D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 } } else { text });
        let _ = dc.DrawLine(D2D_POINT_2F { x: x - 2.0, y: y - 4.0 }, D2D_POINT_2F { x: x + 2.0, y }, &br, 1.5, None);
        let _ = dc.DrawLine(D2D_POINT_2F { x: x + 2.0, y }, D2D_POINT_2F { x: x - 2.0, y: y + 4.0 }, &br, 1.5, None);
    }
    crate::ui::gpu_end(&mut t.gpu);
    if glass {
        let mut tint = if dark { D2D1_COLOR_F { r: 0.165, g: 0.165, b: 0.172, a: 0.85 } } else { D2D1_COLOR_F { r: 0.96, g: 0.96, b: 0.965, a: 0.77 } };
        if crate::liquid::on() {
            tint = if dark { D2D1_COLOR_F { r: 0.17, g: 0.165, b: 0.165, a: 0.90 } } else { D2D1_COLOR_F { r: 0.95, g: 0.945, b: 0.94, a: 0.86 } };
            crate::backdrop::set_pieces(
                back,
                wpx as f32,
                hpx as f32,
                &[crate::backdrop::Piece { r: rect(0.0, 0.0, wpx as f32, hpx as f32), radius: R * sc, ..Default::default() }],
                tint,
                24.0,
            );
        } else {
            crate::backdrop::set(back, wpx as f32, hpx as f32, R * sc, tint);
        }
        crate::backdrop::fade(back, 1.0, 1.0, 0.0, 0.0);
    }
}

fn tiling_make() -> bool {
    let mut t = tiling().lock().unwrap();
    if t.wnd != HWND::default() {
        return true;
    }
    let inst = crate::shell::INST.get().copied().unwrap_or_default().0;
    let cls = wide("ShellMenuVerdeTahoe");
    let cls_back = wide("ShellMenuVerdeFundo");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(tiling_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let wc2 = WNDCLASSW { lpfnWndProc: Some(tiling_back_proc), lpszClassName: PCWSTR::from_raw(cls_back.as_ptr()), ..wc };
        let _ = RegisterClassW(&wc2);
        let wnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0, 0, 10, 10,
            HWND::default(),
            HMENU::default(),
            inst,
            None,
        );
        let back = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR::from_raw(cls_back.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0, 0, 10, 10,
            HWND::default(),
            HMENU::default(),
            inst,
            None,
        );
        match (wnd, back) {
            (Ok(wnd), Ok(back)) => {
                let c1 = 1u32;
                let none = 0xFFFFFFFEu32;
                for x in [wnd, back] {
                    let _ = DwmSetWindowAttribute(x, DWMWA_WINDOW_CORNER_PREFERENCE, &c1 as *const u32 as *const std::ffi::c_void, 4);
                    let _ = DwmSetWindowAttribute(x, DWMWA_BORDER_COLOR, &none as *const u32 as *const std::ffi::c_void, 4);
                }
                t.wnd = wnd;
                t.back = back;
                t.gpu.hwnd = wnd;
                t.glass = crate::backdrop::attach(back);
                crate::apps::ours().lock().unwrap().push(wnd);
                crate::apps::ours().lock().unwrap().push(back);
                true
            }
            _ => false,
        }
    }
}

/// `tiling::Show(target, pt)` — show the liquid tiling panel.
pub fn tiling_show(target: HWND, pt: POINT) {
    if !tiling_make() {
        return;
    }
    let (wnd, back) = {
        let mut t = tiling().lock().unwrap();
        t.target = target;
        t.hover = -1;
        t.sub = false;
        t.alt = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(VK_MENU.0 as i32) } < 0;
        (t.wnd, t.back)
    };
    let sc = crate::ui::scale(wnd);
    let wpx = (W * sc).round() as i32;
    let hpx = (H * sc).round() as i32;
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, rcMonitor: RECT::default(), rcWork: RECT::default(), dwFlags: 0 };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
    }
    let mut x = pt.x - (40.0 * sc).round() as i32;
    let mut y = pt.y + (8.0 * sc).round() as i32;
    x = x.clamp(mi.rcWork.left + 4, mi.rcWork.right - wpx - 4);
    y = y.clamp(mi.rcWork.top + 4, mi.rcWork.bottom - hpx - 4);
    unsafe {
        let _ = SetWindowPos(back, HWND_TOPMOST, x, y, wpx, hpx, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = SetWindowPos(wnd, HWND_TOPMOST, x, y, wpx, hpx, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(wnd);
        let _ = SetTimer(wnd, T_ALT, 50, None);
    }
    tiling_paint();
}

/// `tiling::Do(id)` — execute action `id` on the panel's target.
pub fn tiling_do(id: i32) {
    let target = tiling().lock().unwrap().target;
    executar(target, id);
}

/// `tiling::FullScreenSub()` — the fullscreen submenu (ctxmenu items 40-42).
pub fn tiling_fullscreen_sub() {
    let (wnd, target) = {
        let mut t = tiling().lock().unwrap();
        if t.sub || t.wnd == HWND::default() {
            return;
        }
        t.sub = true;
        (t.wnd, t.target)
    };
    tiling_paint();
    let sc = crate::ui::scale(wnd);
    let mut wr = RECT::default();
    unsafe {
        let _ = GetWindowRect(wnd, &mut wr);
    }
    let p = POINT { x: wr.right - (6.0 * sc).round() as i32, y: wr.top + ((Y_FS - 5.0) * sc).round() as i32 };
    let id = crate::context_menu::show_items(
        wnd,
        p,
        &[
            crate::context_menu::Item { label: "Tela Inteira".to_string(), id: 40, separator: false, ..Default::default() },
            crate::context_menu::Item { label: "Esquerda da Tela".to_string(), id: 41, separator: false, ..Default::default() },
            crate::context_menu::Item { label: "Direita da Tela".to_string(), id: 42, separator: false, ..Default::default() },
        ],
    );
    tiling().lock().unwrap().sub = false;
    tiling_hide();
    if id != 0 {
        executar(target, id);
    }
}

/// `tiling::Visible()` — whether the tiling panel is currently open.
pub fn tiling_visible() -> bool {
    tiling().lock().unwrap().wnd != HWND::default() && unsafe { IsWindowVisible(tiling().lock().unwrap().wnd) }.as_bool()
}

static G_OWNER: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();

fn g_owner() -> HWND {
    *G_OWNER.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap()
}

unsafe extern "system" fn owner_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mut r = LRESULT(0);
    if crate::context_menu::forward_owner_msg(m, w, l, &mut r) {
        return r;
    }
    DefWindowProcW(h, m, w, l)
}

/// `verde::Show(target, pt)` — show the green-button tiling menu.
pub fn show(target: HWND, pt: POINT) {
    if !unsafe { IsWindow(target) }.as_bool() {
        return;
    }
    if crate::liquid::on() {
        tiling_show(target, pt);
        return;
    }
    if g_owner() == HWND::default() {
        let inst = crate::shell::INST.get().copied().unwrap_or_default().0;
        let cls = wide("ShellMenuVerde");
        let wc = WNDCLASSW {
            style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
            lpfnWndProc: Some(owner_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: Default::default(),
            hCursor: Default::default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
        };
        unsafe {
            let _ = RegisterClassW(&wc);
            let wnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                PCWSTR::from_raw(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0, 0, 0, 0,
                HWND::default(),
                HMENU::default(),
                inst,
                None,
            );
            if let Ok(wnd) = wnd {
                *G_OWNER.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap() = wnd;
                crate::apps::ours().lock().unwrap().push(wnd);
            }
        }
    }
    let owner = g_owner();
    let items = [
        crate::context_menu::Item { label: "Preencher".to_string(), id: 1, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Centralizar".to_string(), id: 2, separator: false, ..Default::default() },
        crate::context_menu::Item { label: String::new(), id: 0, separator: true, ..Default::default() },
        crate::context_menu::Item { label: "Esquerda".to_string(), id: 10, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Direita".to_string(), id: 11, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Parte de Cima".to_string(), id: 12, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Parte de Baixo".to_string(), id: 13, separator: false, ..Default::default() },
        crate::context_menu::Item { label: String::new(), id: 0, separator: true, ..Default::default() },
        crate::context_menu::Item { label: "Superior Esquerdo".to_string(), id: 20, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Superior Direito".to_string(), id: 21, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Inferior Esquerdo".to_string(), id: 22, separator: false, ..Default::default() },
        crate::context_menu::Item { label: "Inferior Direito".to_string(), id: 23, separator: false, ..Default::default() },
    ];
    crate::context_menu::plain_next();
    unsafe {
        let _ = SetForegroundWindow(owner);
    }
    let id = crate::context_menu::show_items(owner, pt, &items);
    if id != 0 {
        executar(target, id);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
pub use windows::Win32::UI::WindowsAndMessaging::SW_SHOW as _UnusedShow;
pub use windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE as _UnusedMsg;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE as _UnusedNoSize;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE as _UnusedNoMove;
pub use crate::from_wide as _UnusedFromWide;
pub use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow as _UnusedFg;
