//! Port of `src/shell/fotogpu.cpp` (`foto` namespace in `shell.h`).
//!
//! Live window capture via WinRT GraphicsCapture (`foto::{Gpu, Live,
//! Start, Grab, Stop, Windows}`). The WinRT GraphicsCapture session
//! has no direct equivalent in this pass and is stubbed; `Window`
//! (PrintWindow) lives in `foto.rs`.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;

/// `foto::Gpu` — one captured frame as a DirectComposition surface.
pub struct Gpu {
    pub surf: Option<IDCompositionSurface>,
    pub w: u32,
    pub h: u32,
}

impl Default for Gpu {
    fn default() -> Self {
        Self { surf: None, w: 0, h: 0 }
    }
}

/// `foto::Live` — a live GraphicsCapture session.
pub struct Live {
    pub windows: Vec<HWND>,
}

impl Default for Live {
    fn default() -> Self {
        Self { windows: Vec::new() }
    }
}

/// `foto::Windows(hs, srcs, timeoutMs)` — capture frames for `hs` (stub).
pub fn windows(_hs: &[HWND], _srcs: &[RECT], _timeout_ms: i32) -> Vec<Gpu> {
    unimplemented!("WinRT: foto::Windows (GraphicsCapture)")
}

/// `foto::Start(hs, srcs)` — start a GraphicsCapture session (stub).
pub fn start(_hs: &[HWND], _srcs: &[RECT]) -> Box<Live> {
    unimplemented!("WinRT: foto::Start (GraphicsCapture)")
}

/// `foto::Grab(live, timeoutMs)` — grab the latest frames (stub).
pub fn grab(_live: &mut Live, _timeout_ms: i32) -> Vec<Gpu> {
    unimplemented!("WinRT: foto::Grab (GraphicsCapture)")
}

/// `foto::Stop(live)` — stop the capture session (stub).
pub fn stop(_live: Box<Live>) {
    unimplemented!("WinRT: foto::Stop (GraphicsCapture)")
}
