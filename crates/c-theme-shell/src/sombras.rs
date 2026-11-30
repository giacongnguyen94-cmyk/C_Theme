//! Port of `src/shell/sombras.cpp` (`sombras` namespace in `shell.h`).
//!
//! Per-window shadow windows. The shadow rendering lives in
//! `comum/sombra.h` (`Sombra` class), which has no Rust port in
//! `c-theme-comum` yet, so Start/Stop are stubbed.

/// `sombras::Start()` — start the per-window shadows (stub).
pub fn start() {
    unimplemented!("Win32: sombras::Start (comum/sombra.h sem port em c-theme-comum)")
}

/// `sombras::Stop()` — stop the shadows (stub).
pub fn stop() {
    unimplemented!("Win32: sombras::Stop (comum/sombra.h sem port em c-theme-comum)")
}
