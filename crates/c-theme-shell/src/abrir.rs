//! Port of `src/shell/abrir.cpp` (`abrir` namespace in `shell.h`).
//!
//! The window-open animation (DWM thumbnail + DirectComposition).
//! The animation itself is DirectComposition and stubbed.

use windows::Win32::Foundation::HWND;

/// `abrir::Open(h, bar)` — play the window-open animation for `h`
/// (stub: DirectComposition animation).
pub fn open(_h: HWND, _bar: HWND) {
    unimplemented!("DirectComposition: abrir::Open")
}
