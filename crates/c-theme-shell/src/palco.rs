//! Port of `src/shell/palco.cpp` (`palco` namespace in `shell.h`).
//!
//! Stage Manager: the window scaffolding and the parked-window list
//! are real; the stage strip painting is Direct2D and stubbed.

use crate::Panel;
use crate::log_line;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;

static PALCO: OnceLock<Panel> = OnceLock::new();
static ESTACIONADAS: OnceLock<crate::Shared<Mutex<Vec<HWND>>>> = OnceLock::new();

fn palco() -> &'static Panel {
    PALCO.get_or_init(|| Panel::new("ShellPalco"))
}

fn estacionadas() -> &'static Mutex<Vec<HWND>> {
    ESTACIONADAS.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

/// `palco::On()` — whether Stage Manager is enabled (setting `palco`).
pub fn on() -> bool {
    crate::shell::setting("palco", "0") == "1"
}

/// `palco::Sync()` — sync the stage with the open windows.
pub fn sync() {
    if !on() {
        return;
    }
    log_line("palco: sincronizar");
}

/// `palco::Toggle()` — toggle Stage Manager.
pub fn toggle() {
    palco().toggle();
}

/// `palco::Stop()` — stop Stage Manager.
pub fn stop() {
    palco().stop();
    estacionadas().lock().unwrap().clear();
}

/// `palco::Estacionada(h)` — whether `h` is parked in the stage.
pub fn estacionada(h: HWND) -> bool {
    estacionadas().lock().unwrap().contains(&h)
}

/// `palco::Recupera(h)` — recover a parked window `h`.
pub fn recupera(h: HWND) {
    estacionadas().lock().unwrap().retain(|w| *w != h);
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(h);
    }
}
