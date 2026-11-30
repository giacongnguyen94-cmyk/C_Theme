//! Port of `src/shell/sobre.cpp` (`sobre` namespace in `shell.h`).
//!
//! The About window: window scaffolding is real; the Direct2D painting
//! is stubbed.

use crate::Panel;
use std::sync::OnceLock;

static SOBRE: OnceLock<Panel> = OnceLock::new();

fn sobre() -> &'static Panel {
    SOBRE.get_or_init(|| Panel::new("ShellSobre"))
}

/// `sobre::Create(hi)` — create the About window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    sobre().create("Sobre o C_Theme", 480, 360)
}

/// `sobre::Show()` — show the About window.
pub fn show() {
    sobre().show();
}
