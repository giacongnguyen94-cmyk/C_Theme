//! Port of `src/shell/menubar.cpp` (`menubar` namespace in `shell.h`).
//!
//! The menu bar: geometry is ported exactly from the C++ source
//! (`BAR_PT`, `Height`, `HeightOn`, `ReservedOn`, `Embaixo`,
//! `ReservedBottom`, `TopInset`); the Direct2D painting is stubbed.

use crate::Panel;
use crate::{log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, InvalidateRect, MonitorFromPoint, PtInRect, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SetWindowPos, ShowWindow, HWND_TOPMOST, MONITORINFOF_PRIMARY,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
};

static BAR: OnceLock<Panel> = OnceLock::new();
static FS_ON: AtomicBool = AtomicBool::new(false);
static CABIA: OnceLock<Mutex<bool>> = OnceLock::new();

fn bar() -> &'static Panel {
    BAR.get_or_init(|| Panel::new("ShellMenuBar"))
}

fn cabia() -> &'static Mutex<bool> {
    CABIA.get_or_init(|| Mutex::new(true))
}

/// `BarExtra()` — extra height from the `barra_altura` setting
/// (`maior` +6, `menor` −3, else 0).
fn bar_extra() -> f32 {
    match crate::shell::setting("barra_altura", "padrao").as_str() {
        "maior" => 6.0,
        "menor" => -3.0,
        _ => 0.0,
    }
}

/// `BAR_PT` — the bar height in pt (liquid 30 / leopard 22 / else 26,
/// plus `BarExtra()`).
fn bar_pt() -> f32 {
    let base = if crate::liquid::on() {
        30.0
    } else if crate::liquid::leopard() {
        22.0
    } else {
        26.0
    };
    base + bar_extra()
}

/// `Desligada()` — the `barra_desligada` setting.
fn desligada() -> bool {
    crate::shell::setting("barra_desligada", "0") == "1"
}

/// `Ocultar()` — the `barra_ocultar` setting (and not `Embaixo`).
fn ocultar() -> bool {
    crate::shell::setting("barra_ocultar", "0") == "1" && !embaixo()
}

/// `AllMonitors()` — the `barra_todos_monitores` setting (default on).
fn all_monitors() -> bool {
    crate::shell::setting("barra_todos_monitores", "1") != "0"
}

fn primary_monitor() -> windows::Win32::Graphics::Gdi::HMONITOR {
    unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

/// `menubar::Create(hi)` — create the menu bar window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    if !bar().create("MenuBar", 1920, height()) {
        return false;
    }
    displays();
    log_line("menubar: janela criada");
    true
}

/// `menubar::Update()` — repaint the menu bar.
pub fn update() {
    if let Some(h) = bar().hwnd() {
        unsafe {
            let _ = InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `menubar::Hwnd()` — the menu bar window handle.
pub fn hwnd() -> HWND {
    bar().hwnd().unwrap_or_default()
}

/// `menubar::Height()` — the bar height in px on its monitor.
pub fn height() -> i32 {
    let sc = match bar().hwnd() {
        Some(h) => crate::ui::scale(h),
        None => crate::ui::system_scale(),
    };
    (bar_pt() * sc).round() as i32
}

/// `menubar::SetFullscreen(on)` — hide the bar in fullscreen.
pub fn set_fullscreen(on: bool) {
    FS_ON.store(on, Ordering::Relaxed);
    if let Some(h) = bar().hwnd() {
        unsafe {
            let _ = ShowWindow(h, if on { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
    }
}

/// `menubar::HeightOn(mon)` — the bar height in px on monitor `mon`.
pub fn height_on(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> i32 {
    let mut dx = 96u32;
    let mut dy = 96u32;
    unsafe {
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() {
            dx = crate::ui::system_dpi();
        }
    }
    (bar_pt() * dx as f32 / 96.0).round() as i32
}

/// `menubar::ReservedOn(mon)` — the height the bar reserves on `mon`.
pub fn reserved_on(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> i32 {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let prim = unsafe { GetMonitorInfoW(mon, &mut mi).as_bool() && (mi.dwFlags & MONITORINFOF_PRIMARY) != 0 };
    if desligada() {
        return 0;
    }
    if embaixo() {
        return 0;
    }
    if ocultar() {
        return 0;
    }
    if prim {
        return height();
    }
    if all_monitors() {
        height_on(mon)
    } else {
        0
    }
}

/// `menubar::Embaixo()` — whether the bar is docked at the bottom
/// (setting `barra_embaixo`, and the dock leaves ≥150pt free on each
/// side; 180pt when it did not fit before).
pub fn embaixo() -> bool {
    if crate::shell::setting("barra_embaixo", "0") != "1" || crate::liquid::leopard() {
        return false;
    }
    if crate::dock::hwnd() == HWND::default() || crate::dock::posicao() != 0 {
        return false;
    }
    let prim = primary_monitor();
    if crate::dock::monitor_handle() != prim {
        return false;
    }
    let mut v = RECT::default();
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    if crate::dock::vidro(&mut v) && !unsafe { PtInRect(&v, pt).as_bool() } && unsafe { GetMonitorInfoW(prim, &mut mi).as_bool() } {
        let sc = crate::ui::scale(crate::dock::hwnd());
        let esq = (v.left - mi.rcMonitor.left) as f32 / sc;
        let dir = (mi.rcMonitor.right - v.right) as f32 / sc;
        let mut cabia = cabia().lock().unwrap();
        let precisa = if *cabia { 150.0 } else { 180.0 };
        *cabia = esq >= precisa && dir >= precisa;
    }
    *cabia().lock().unwrap()
}

/// `menubar::ReservedBottom(mon)` — the height the bar reserves at the
/// bottom of `mon` when docked below.
pub fn reserved_bottom(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> i32 {
    if !embaixo() || mon != primary_monitor() {
        return 0;
    }
    crate::dock::reserved_height().max(height_on(mon))
}

/// `menubar::TopInset()` — the inset the bar reserves at the top
/// (0 when docked below).
pub fn top_inset() -> i32 {
    if embaixo() {
        0
    } else {
        height()
    }
}

/// `menubar::Displays()` — position the bar window(s) on the monitors.
pub fn displays() {
    let Some(h) = bar().hwnd() else {
        return;
    };
    let prim = primary_monitor();
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if unsafe { GetMonitorInfoW(prim, &mut mi).as_bool() } {
        let w = mi.rcMonitor.right - mi.rcMonitor.left;
        let y = if embaixo() { mi.rcMonitor.bottom - height() } else { mi.rcMonitor.top };
        unsafe {
            let _ = SetWindowPos(h, HWND_TOPMOST, mi.rcMonitor.left, y, w, height(), SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
    // Secondary bars (g_extras) are Direct2D windows; stubbed.
}

/// `menubar::ApplyTheme()` — re-apply the bar theme.
pub fn apply_theme() {
    update();
}

/// `menubar::SoundChanged(device)` — the sound device changed.
pub fn sound_changed(_device: &str) {
    update();
}

/// `menubar::SoundIcon(screen)` — the sound icon rect in the bar
/// (unknown layout in this pass; returns `false`).
pub fn sound_icon(_screen: &mut RECT) -> bool {
    false
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::wide as _UnusedWide;
