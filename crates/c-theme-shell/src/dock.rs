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

/// `dock::Cela(w, h, px)` — the cell image for the dock (stub:
/// Direct2D cell rendering).
pub fn cela(_w: i32, _h: i32, _px: f32) {
    unimplemented!("Direct2D: dock::Cela")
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

/// `dock::MinimizeTarget(h)` — the dock cell rect for minimizing `h`
/// (stub: needs the dock layout).
pub fn minimize_target(_h: HWND) -> Option<RECT> {
    unimplemented!("Direct2D: dock::MinimizeTarget")
}

/// `dock::AppIconTarget(h)` — the dock cell rect for the app of `h`
/// (stub: needs the dock layout).
pub fn app_icon_target(_h: HWND) -> Option<RECT> {
    unimplemented!("Direct2D: dock::AppIconTarget")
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
