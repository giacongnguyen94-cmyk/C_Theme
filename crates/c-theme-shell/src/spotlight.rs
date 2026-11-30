//! Port of `src/shell/spotlight.cpp` (`spotlight` namespace in
//! `shell.h`).
//!
//! Spotlight: window scaffolding is real; the search itself delegates
//! to `indice` and `launchpad`. The Direct2D painting is stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, RECT};

static SPOT: OnceLock<Panel> = OnceLock::new();
static MODO: OnceLock<Mutex<i32>> = OnceLock::new();

fn spot() -> &'static Panel {
    SPOT.get_or_init(|| Panel::new("ShellSpotlight"))
}

fn modo() -> &'static Mutex<i32> {
    MODO.get_or_init(|| Mutex::new(0))
}

/// `spotlight::Create(hi)` — create the Spotlight window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    spot().create("Spotlight", 680, 56)
}

/// `spotlight::Toggle()` — toggle Spotlight.
pub fn toggle() {
    spot().toggle();
}

/// `spotlight::IsOpen()` — whether Spotlight is open.
pub fn is_open() -> bool {
    spot().is_open()
}

/// `spotlight::OpenMode(mode)` — open Spotlight in a mode.
pub fn open_mode(mode: i32) {
    *modo().lock().unwrap() = mode;
    spot().show();
}

/// `spotlight::Mode()` — the current mode (internal helper).
pub fn mode() -> i32 {
    *modo().lock().unwrap()
}

/// `spotlight::Rescan()` — re-scan the search index and the apps.
pub fn rescan() {
    crate::indice::rebuild();
    crate::launchpad::rescan();
}

/// `spotlight::ClickedDesktop()` — the user clicked the desktop.
pub fn clicked_desktop() {
    spot().hide();
}

/// `spotlight::Lugar()` — the Spotlight window rect.
pub fn lugar() -> RECT {
    let Some(h) = spot().hwnd() else {
        return RECT::default();
    };
    let mut r = RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r);
    }
    r
}

/// `spotlight::LarguraCampo()` — the width of the search field
/// (panel width minus the icon padding; approximation of the C++
/// layout).
pub fn largura_campo() -> f32 {
    let r = lugar();
    (r.right - r.left - 32).max(0) as f32
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
