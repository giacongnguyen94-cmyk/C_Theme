//! Port of `src/shell/notificacoes.cpp` (`notificacoes` namespace in
//! `shell.h`).
//!
//! The notification center: window scaffolding and the widget/brief
//! lists are real; the Direct2D painting is stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;

static NC: OnceLock<Panel> = OnceLock::new();
static WIDGETS: OnceLock<Mutex<Vec<Widget>>> = OnceLock::new();
static RECENTES: OnceLock<Mutex<Vec<Brief>>> = OnceLock::new();
static BANNER: OnceLock<Mutex<bool>> = OnceLock::new();

fn nc() -> &'static Panel {
    NC.get_or_init(|| Panel::new("ShellNotificacoes"))
}

fn widgets() -> &'static Mutex<Vec<Widget>> {
    WIDGETS.get_or_init(|| Mutex::new(Vec::new()))
}

fn recentes() -> &'static Mutex<Vec<Brief>> {
    RECENTES.get_or_init(|| Mutex::new(Vec::new()))
}

fn banner() -> &'static Mutex<bool> {
    BANNER.get_or_init(|| Mutex::new(false))
}

/// `notificacoes::Widget` — a notification-center widget.
pub struct Widget {
    pub w: f32,
    pub h: f32,
    pub paint: Option<fn(&ID2D1DeviceContext, f32, f32, bool)>,
    pub click: Option<fn()>,
}

/// `notificacoes::Brief` — a recent notification summary.
pub struct Brief {
    pub aumid: String,
    pub app: String,
    pub time: i64,
}

/// `notificacoes::Create(hi)` — create the notification center window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    nc().create("Notificações", 380, 600)
}

/// `notificacoes::Toggle()` — toggle the notification center.
pub fn toggle() {
    nc().toggle();
}

/// `notificacoes::IsOpen()` — whether the notification center is open.
pub fn is_open() -> bool {
    nc().is_open()
}

/// `notificacoes::BannerVisible()` — whether a banner is shown.
pub fn banner_visible() -> bool {
    *banner().lock().unwrap()
}

/// `notificacoes::IconsChanged()` — the app icons changed.
pub fn icons_changed() {
    if let Some(h) = nc().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `notificacoes::Stop()` — close the notification center.
pub fn stop() {
    nc().stop();
}

/// `notificacoes::SetWidgets(widgets)` — set the widgets shown.
pub fn set_widgets(ws: Vec<Widget>) {
    *widgets().lock().unwrap() = ws;
}

/// `notificacoes::Recentes()` — the recent notification summaries.
pub fn recentes_list() -> Vec<Brief> {
    let guard = recentes().lock().unwrap();
    guard.iter().map(|b| Brief { aumid: b.aumid.clone(), app: b.app.clone(), time: b.time }).collect()
}

/// `notificacoes::Push(aumid, app, time)` — record a notification
/// (internal helper).
pub fn push(aumid: &str, app: &str, time: i64) {
    recentes().lock().unwrap().push(Brief { aumid: aumid.to_string(), app: app.to_string(), time });
}

/// `notificacoes::SetBanner(on)` — set the banner state (internal).
pub fn set_banner(on: bool) {
    *banner().lock().unwrap() = on;
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
