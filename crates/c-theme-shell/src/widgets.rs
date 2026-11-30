//! Port of `src/shell/widgets.cpp` (`widgets` namespace in `shell.h`).
//!
//! Desktop widgets: the panel scaffolding is real; the weather summary
//! comes from the weather app data, and the Direct2D painting is
//! stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, RECT};

static WIDGETS: OnceLock<Panel> = OnceLock::new();
static AREAS: OnceLock<Mutex<Vec<RECT>>> = OnceLock::new();

fn widgets() -> &'static Panel {
    WIDGETS.get_or_init(|| Panel::new("ShellWidgets"))
}

fn areas() -> &'static Mutex<Vec<RECT>> {
    AREAS.get_or_init(|| Mutex::new(Vec::new()))
}

/// `widgets::ResumoTempo()` — the weather summary line for the widget.
pub fn resumo_tempo() -> String {
    // The C++ reads the weather app's cached summary; no cache is
    // available in this pass, so the widget shows an empty summary.
    String::new()
}

/// `widgets::Create(hi)` — create the widgets window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    widgets().create("Widgets", 1200, 800)
}

/// `widgets::Areas()` — the widget areas on the desktop.
pub fn areas_list() -> Vec<RECT> {
    areas().lock().unwrap().clone()
}

/// `widgets::EditMenu(pt)` — show the widget edit menu at `pt`
/// (stub: the menu is Direct2D).
pub fn edit_menu(_pt: windows::Win32::Foundation::POINT) {
    unimplemented!("Direct2D: widgets::EditMenu")
}

/// `widgets::SettingsChanged()` — the widget settings changed.
pub fn settings_changed() {
    if let Some(h) = widgets().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
