//! Port of `src/shell/dashboard.cpp` (`dashboard` namespace in
//! `shell.h`).
//!
//! The dashboard panel: window scaffolding is real; the Direct2D
//! painting is stubbed.

use crate::Panel;
use std::sync::OnceLock;

static DASH: OnceLock<Panel> = OnceLock::new();

fn dash() -> &'static Panel {
    DASH.get_or_init(|| Panel::new("ShellDashboard"))
}

/// `dashboard::Create(hi)` — create the dashboard window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    dash().create("Dashboard", 1200, 800)
}

/// `dashboard::Toggle()` — toggle the dashboard.
pub fn toggle() {
    dash().toggle();
}

/// `dashboard::IsOpen()` — whether the dashboard is open.
pub fn is_open() -> bool {
    dash().is_open()
}
