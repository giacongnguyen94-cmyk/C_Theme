//! Port of `src/shell/espacos.cpp` (`espacos` namespace in `shell.h`).
//!
//! The Spaces panel: window scaffolding is real; the Direct2D painting
//! is stubbed.

use crate::Panel;
use std::sync::OnceLock;

static ESPACOS: OnceLock<Panel> = OnceLock::new();

fn espacos() -> &'static Panel {
    ESPACOS.get_or_init(|| Panel::new("ShellEspacos"))
}

/// `espacos::Create(hi)` — create the Spaces window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    espacos().create("Espaços", 1200, 800)
}

/// `espacos::Toggle()` — toggle Spaces.
pub fn toggle() {
    espacos().toggle();
}

/// `espacos::IsOpen()` — whether Spaces is open.
pub fn is_open() -> bool {
    espacos().is_open()
}
