//! Port of `src/shell/fotogpu.cpp` (`foto` namespace in `shell.h`).
//!
//! Live window capture via WinRT GraphicsCapture (`foto::{Gpu, Live,
//! Start, Grab, Stop, Windows}`). The WinRT GraphicsCapture session
//! has no direct equivalent in this pass and is stubbed; `Window`
//! (PrintWindow) lives in `foto.rs`.

use crate::log_line;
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

/// `foto::Windows(hs, srcs, timeoutMs)` — capture frames for `hs`.
///
/// The WinRT GraphicsCapture session (`fotogpu.cpp`, 168 lines) is
/// not ported; returns one default (empty) frame per window instead
/// of panicking, so callers that only check the frame count keep
/// working.
pub fn windows(hs: &[HWND], _srcs: &[RECT], _timeout_ms: i32) -> Vec<Gpu> {
    log_line("foto: GraphicsCapture não portado (frames vazios)");
    hs.iter().map(|_| Gpu::default()).collect()
}

/// `foto::Start(hs, srcs)` — start a GraphicsCapture session.
///
/// Not ported (see `windows`): returns an empty session instead of
/// panicking.
pub fn start(_hs: &[HWND], _srcs: &[RECT]) -> Box<Live> {
    log_line("foto: GraphicsCapture não portado (sessão vazia)");
    Box::default()
}

/// `foto::Grab(live, timeoutMs)` — grab the latest frames.
///
/// Not ported (see `windows`): returns no frames instead of
/// panicking.
pub fn grab(_live: &mut Live, _timeout_ms: i32) -> Vec<Gpu> {
    Vec::new()
}

/// `foto::Stop(live)` — stop the capture session.
///
/// Not ported (see `windows`): dropping the session is all there is
/// to do.
pub fn stop(_live: Box<Live>) {}
