//! Port of `src/shell/barras.cpp` (`barras` namespace in `shell.h`).
//!
//! The title-bar strip watcher. The bar drawing lives in
//! `c-theme-janelas` (`macjanela`); this module only starts/stops the
//! watcher, which is stubbed here because the strip state is owned by
//! the DLL.

/// `barras::Start()` — start the title-bar strip watcher (stub).
pub fn start() {
    unimplemented!("Win32: barras::Start (o estado vive em C_ThemeWindow.dll)")
}

/// `barras::Stop()` — stop the watcher (stub).
pub fn stop() {
    unimplemented!("Win32: barras::Stop (o estado vive em C_ThemeWindow.dll)")
}
