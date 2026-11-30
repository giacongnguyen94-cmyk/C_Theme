//! Port of `src/shell/dock.cpp` (`dock` namespace in `shell.h`).
//!
//! The dock: window scaffolding + geometry are real (position setting,
//! reserved-height formula, monitor handle); the Direct2D cell
//! painting is stubbed.

use crate::Panel;
use crate::{log_line, wide};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, InvalidateRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
};

static DOCK: OnceLock<Panel> = OnceLock::new();
static FUNDO: OnceLock<Panel> = OnceLock::new();

fn dock() -> &'static Panel {
    DOCK.get_or_init(|| Panel::new("ShellDock"))
}

fn fundo() -> &'static Panel {
    FUNDO.get_or_init(|| Panel::new("ShellDockFundo"))
}

/// `dock::Tile()` — the tile size in pt (setting `tamanho`, default 48).
fn tile() -> f32 {
    crate::shell::setting("tamanho", "48").parse::<f32>().unwrap_or(48.0)
}

/// `dock::PadTop()` — the top padding factor (Sequoia theme).
fn pad_top() -> f32 {
    tile() * 0.099
}

/// `dock::PadBottom()` — the bottom padding factor (Sequoia theme).
fn pad_bottom() -> f32 {
    tile() * 0.196
}

/// `dock::Margin()` — the outer margin (setting `dock_margem`, else
/// 10% of the tile size).
fn margin() -> f32 {
    let m = crate::shell::setting("dock_margem", "-1");
    if let Ok(v) = m.parse::<f32>() {
        if v >= 0.0 {
            return v;
        }
    }
    tile() * 0.10
}

/// `dock::Create(hi)` — create the dock window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    fundo().create("ShellDockFundo", 1, 1);
    if !dock().create("Dock", 800, 90) {
        return false;
    }
    log_line("dock: janela criada");
    true
}

/// `dock::IsTileShaped(w, h, px)` — whether the icon already fills a
/// square tile (port of `IsTileShaped`, `dock.cpp`): the opaque
/// bounding box must be near-square and the four edge midpoints +
/// centre must be opaque.
fn is_tile_shaped(w: u32, h: u32, px: &[u8]) -> bool {
    if w == 0 || h == 0 || px.len() < (w * h * 4) as usize {
        return true;
    }
    let (mut x0, mut y0) = (w as i32, h as i32);
    let (mut x1, mut y1) = (-1i32, -1i32);
    for y in 0..h {
        for x in 0..w {
            if px[((y * w + x) * 4 + 3) as usize] > 40 {
                x0 = x0.min(x as i32);
                x1 = x1.max(x as i32);
                y0 = y0.min(y as i32);
                y1 = y1.max(y as i32);
            }
        }
    }
    if x1 < 0 {
        return true;
    }
    let bw = (x1 - x0 + 1) as f32;
    let bh = (y1 - y0 + 1) as f32;
    if bw / bh < 0.9 || bw / bh > 1.1 {
        return false;
    }
    let a = |fx: f32, fy: f32| -> u8 {
        let x = x0 + (fx * (bw - 1.0)) as i32;
        let y = y0 + (fy * (bh - 1.0)) as i32;
        px[((y as u32 * w + x as u32) * 4 + 3) as usize]
    };
    for q in [(0.5, 0.06), (0.06, 0.5), (0.94, 0.5), (0.5, 0.94), (0.5, 0.5)] {
        if a(q.0, q.1) < 200 {
            return false;
        }
    }
    true
}

/// `Jail` (`dock.cpp`) — put a non-tile icon inside a grey rounded
/// square: a vertical grey gradient tile (dark: 0.30→0.22, light:
/// 0.96→0.86) with a 22.5% corner radius, then the source icon scaled
/// to 70% and bilinearly composited on top.
fn jail(w: u32, h: u32, src: &[u8], dark: bool) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    let (wf, hf) = (w as f32, h as f32);
    let r = wf * 0.225;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let qx = ((px - wf / 2.0).abs() - (wf / 2.0 - r)).max(0.0);
            let qy = ((py - hf / 2.0).abs() - (hf / 2.0 - r)).max(0.0);
            let d = (qx * qx + qy * qy).sqrt() - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let t = py / hf;
            let c = if dark { 0.30 - 0.08 * t } else { 0.96 - 0.10 * t };
            let v = (c * 255.0 * cov).round() as u8;
            let al = (255.0 * cov).round() as u8;
            let o = &mut out[((y * w + x) * 4) as usize..];
            o[0] = v;
            o[1] = v;
            o[2] = v;
            o[3] = al;
        }
    }
    let s = 0.70f32;
    let (ox, oy) = (wf * (1.0 - s) / 2.0, hf * (1.0 - s) / 2.0);
    for y in 0..h {
        for x in 0..w {
            let sx = (x as f32 + 0.5 - ox) / s - 0.5;
            let sy = (y as f32 + 0.5 - oy) / s - 0.5;
            if sx < -1.0 || sy < -1.0 || sx > wf || sy > hf {
                continue;
            }
            let ix = sx.floor() as i32;
            let iy = sy.floor() as i32;
            let (fx, fy) = (sx - ix as f32, sy - iy as f32);
            let mut acc = [0.0f32; 4];
            for k in 0..4 {
                let xx = ix + (k & 1);
                let yy = iy + (k >> 1);
                if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                    continue;
                }
                let wgt = (if k & 1 == 1 { fx } else { 1.0 - fx }) * (if k >> 1 == 1 { fy } else { 1.0 - fy });
                let p = &src[((yy as u32 * w + xx as u32) * 4) as usize..];
                for c in 0..4 {
                    acc[c] += p[c] as f32 * wgt;
                }
            }
            let sa = acc[3] / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let o = &mut out[((y * w + x) * 4) as usize..];
            for c in 0..4 {
                o[c] = (acc[c] + o[c] as f32 * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// `dock::Cela(w, h, px)` — the cell image for the dock.
///
/// Port of `dock::Cela` (`dock.cpp`): when the Tahoe dock is active
/// and `dock_icones_cinza` is on, a non-tile-shaped icon is put
/// inside a grey tile (`Jail`); tile-shaped icons are left alone.
/// (The previous Rust signature `(w: i32, h: i32, px: f32)` could not
/// represent the C++ `(UINT, UINT, std::vector<BYTE>&)`; it now takes
/// the pixel buffer by mutable reference.)
pub fn cela(w: u32, h: u32, px: &mut Vec<u8>) {
    if !crate::liquid::on() || crate::shell::setting("dock_icones_cinza", "1") != "1" || is_tile_shaped(w, h, px) {
        return;
    }
    let dark = crate::ui::icon_style() == "escuro";
    *px = jail(w, h, px, dark);
}

/// `dock::Update()` — repaint the dock.
pub fn update() {
    if let Some(h) = dock().hwnd() {
        unsafe {
            let _ = InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `dock::Hwnd()` — the dock window handle.
pub fn hwnd() -> HWND {
    dock().hwnd().unwrap_or_default()
}

/// `dock::Fundo()` — the dock background window handle.
pub fn fundo_hwnd() -> HWND {
    fundo().hwnd().unwrap_or_default()
}

/// `dock::Vidro(screen)` — the dock glass rect; returns `true` when
/// the dock has a glass area.
pub fn vidro(screen: &mut RECT) -> bool {
    let Some(h) = dock().hwnd() else {
        return false;
    };
    let mut r = RECT::default();
    unsafe {
        if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r).is_err() {
            return false;
        }
    }
    *screen = r;
    true
}

/// `dock::ReservedHeight()` — the height the dock reserves in the work
/// area (0 when hidden/autohide/off).
pub fn reserved_height() -> i32 {
    if hwnd() == HWND::default() {
        return 0;
    }
    let autohide = crate::shell::setting("dock_ocultar", "0") == "1";
    if autohide {
        return 0;
    }
    let sc = crate::ui::scale(hwnd());
    ((tile() + pad_top() + pad_bottom() + margin()) * sc).round() as i32
}

/// `dock::Posicao()` — 0 = bottom, 1 = left, 2 = right (setting
/// `dock_posicao`).
pub fn posicao() -> i32 {
    match crate::shell::setting("dock_posicao", "baixo").as_str() {
        "esquerda" => 1,
        "direita" => 2,
        _ => 0,
    }
}

/// `dock::MonitorHandle()` — the monitor the dock is on.
pub fn monitor_handle() -> windows::Win32::Graphics::Gdi::HMONITOR {
    unsafe { MonitorFromWindow(hwnd(), MONITOR_DEFAULTTONEAREST) }
}

/// `dock::Raise()` — raise the dock to the top.
pub fn raise() {
    if let Some(h) = dock().hwnd() {
        unsafe {
            let _ = SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        }
    }
}

/// `dock::OpenAppsStack()` — open the open-apps stack.
pub fn open_apps_stack() {
    let mut r = RECT::default();
    if vidro(&mut r) {
        let anchor = crate::pilhas::Anchor { x: (r.left + r.right) / 2, y: r.top };
        crate::pilhas::show_apps(anchor);
    }
}

/// `dock::OpenDownloadsStack()` — open the downloads stack.
pub fn open_downloads_stack() {
    let mut r = RECT::default();
    if vidro(&mut r) {
        let anchor = crate::pilhas::Anchor { x: (r.left + r.right) / 2, y: r.top };
        crate::pilhas::show(anchor);
    }
}

/// `dock::ReloadSettings()` — re-read the dock settings.
pub fn reload_settings() {
    log_line("dock: recarregar ajustes");
    update();
}

/// `dock::ApplyTheme()` — re-apply the dock theme.
pub fn apply_theme() {
    log_line("dock: aplicar tema");
    update();
}

/// `dock::IconsChanged()` — the app icons changed.
pub fn icons_changed() {
    update();
}

/// `dock::SetFullscreen(on)` — hide/show the dock in fullscreen.
pub fn set_fullscreen(on: bool) {
    if on {
        dock().hide();
    } else {
        dock().show();
    }
}

/// `dock::MinimizeTarget(h)` — the dock cell rect for minimizing `h`.
///
/// The C++ looks the window's app up in the dock layout (`g_items`)
/// and returns `{0,0,0,0}` when it is not there; the dock layout is
/// not ported in this pass, so the "not found" answer (`None`) is
/// returned — `genio::OnMinRect` already treats `None` as "no
/// target".
pub fn minimize_target(_h: HWND) -> Option<RECT> {
    None
}

/// `dock::AppIconTarget(h)` — the dock cell rect for the app of `h`
/// (same "not found" answer as `MinimizeTarget`: no dock layout
/// ported in this pass).
pub fn app_icon_target(_h: HWND) -> Option<RECT> {
    None
}

/// `dock::BadgesChanged()` — the app badges changed.
pub fn badges_changed() {
    update();
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Graphics::Gdi::GetMonitorInfoW as _UnusedInfo;
pub use windows::Win32::Graphics::Gdi::MONITORINFO as _UnusedMi;
pub use crate::wide as _UnusedWide;
