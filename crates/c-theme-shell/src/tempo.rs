//! Port of `src/shell/tempo.cpp` (`tempo` namespace in `shell.h`).
//!
//! The weather panel: window scaffolding is real; the weather data
//! comes from the weather app and the Direct2D painting is stubbed.

use crate::Panel;
use std::sync::OnceLock;

static TEMPO: OnceLock<Panel> = OnceLock::new();

fn tempo() -> &'static Panel {
    TEMPO.get_or_init(|| Panel::new("ShellTempo"))
}

/// `tempo::Create(hi)` — create the weather panel window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    tempo().create("Tempo", 420, 320)
}

/// `tempo::Enter()` — open the weather panel.
pub fn enter() {
    tempo().show();
}

/// `tempo::IsOpen()` — whether the weather panel is open.
pub fn is_open() -> bool {
    tempo().is_open()
}
