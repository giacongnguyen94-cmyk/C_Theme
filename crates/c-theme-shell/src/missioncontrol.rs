//! Port of `src/shell/missioncontrol.cpp` (`missioncontrol` namespace
//! in `shell.h`).
//!
//! Mission Control: window scaffolding is real; the window-thumbnail
//! grid painting is Direct2D and stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};

static MC: OnceLock<Panel> = OnceLock::new();
static FILTRO: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn mc() -> &'static Panel {
    MC.get_or_init(|| Panel::new("ShellMissionControl"))
}

fn filtro() -> &'static Mutex<Option<String>> {
    FILTRO.get_or_init(|| Mutex::new(None))
}

/// `missioncontrol::Create(hi)` — create the Mission Control window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    mc().create("Mission Control", 1200, 800)
}

/// `missioncontrol::Warm()` — preload the window list.
pub fn warm() {
    crate::apps::refresh();
}

/// `missioncontrol::Toggle()` — toggle Mission Control.
pub fn toggle() {
    mc().toggle();
}

/// `missioncontrol::ToggleApp(appId)` — toggle Mission Control filtered
/// to one app.
pub fn toggle_app(app_id: &str) {
    *filtro().lock().unwrap() = Some(app_id.to_string());
    mc().toggle();
}

/// `missioncontrol::IsOpen()` — whether Mission Control is open.
pub fn is_open() -> bool {
    mc().is_open()
}

/// `missioncontrol::Filter()` — the app filter, if any (internal).
pub fn filter() -> Option<String> {
    filtro().lock().unwrap().clone()
}
