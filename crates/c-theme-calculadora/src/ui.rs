//! UI da calculadora — port da janela Win32/Direct2D de
//! `src/calculadora/main.cpp` (`wWinMain`, `WndProc`, `Render`, `DrawKeys`,
//! `DrawStdDisplay`, `DrawConvert`, `DrawProgDisplay`, `DrawSidebar`).
//!
//! Implementação real: `src/ui_windows.rs`, compilada só em Windows
//! (`cfg(windows)`, crate `windows`). Fora do Windows não há Win32/Direct2D,
//! por isso `run()` é um stub — o único sítio onde `unimplemented!()` é
//! legítimo nesta portagem.

#[cfg(windows)]
#[path = "ui_windows.rs"]
mod ui_windows;

#[cfg(windows)]
pub use ui_windows::run;

/// Abre a janela da calculadora (Win32/Direct2D).
///
/// Não-Windows: a UI Win32 genuinamente não pode correr aqui.
#[cfg(not(windows))]
pub fn run() {
    unimplemented!("Win32/Direct2D: calculadora UI (main.cpp WinMain/window)")
}
