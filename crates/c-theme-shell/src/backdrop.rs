//! Port of `src/shell/backdrop.cpp` (`backdrop` namespace in `shell.h`)
//! and `src/shell/vidro_wuc.h` (`vidro_wuc` module).
//!
//! Settings and style state are ported for real, as are the pure
//! functions (`AdjustAlpha` / `AdjustTint`) and the per-window style
//! records (`Set` / `Fade` / `SetPieces`, `AfterCommit` via
//! `PostMessageW`, `CaptureVisible` via `DwmFlush`). The WinRT
//! Composition layer itself (host backdrop, Gaussian blur,
//! saturation) has no equivalent in this pass: `Attach` returns
//! `false` (no composition attached) so callers fall back to the
//! GPU-surface path, exactly as the C++ does when composition fails.

use crate::log_line;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// `backdrop::Style` — the liquid-glass style read from `ajustes.txt`.
#[derive(Clone, Debug)]
pub struct Style {
    pub liquid: bool,
    pub golden: bool,
    pub leopard: bool,
    pub tinted: bool,
    pub refraction: f32,
    pub reduce: bool,
    pub tint_k: f32,
    pub real: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { liquid: false, golden: false, leopard: false, tinted: false, refraction: 0.6, reduce: false, tint_k: 0.5, real: false }
    }
}

impl Style {
    /// `backdrop::Style::Reload()` — re-read the style from `ajustes.txt`.
    pub fn reload(&mut self) {
        let liquid = crate::shell::setting("liquid_glass", "1");
        let golden = crate::shell::setting("golden_gate", "0");
        let leopard = crate::shell::setting("leopard", "0");
        let tinted = crate::shell::setting("tingir_janelas", "0");
        let reduce = crate::shell::setting("reduzir_transparencia", "0");
        self.liquid = liquid != "0";
        self.golden = golden == "1";
        self.leopard = leopard == "1";
        self.tinted = tinted == "1";
        self.reduce = reduce == "1";
        if let Ok(r) = crate::shell::setting("refracao", "0.6").parse::<f32>() {
            self.refraction = r.clamp(0.0, 1.0);
        }
        // `backdrop::Reload()` (C++): `tintK` comes from `vidro_tinta`
        // (default 0.5) and drives `AdjustAlpha`.
        if let Ok(k) = crate::shell::setting("vidro_tinta", "0.5").parse::<f32>() {
            self.tint_k = k.clamp(0.0, 1.0);
        }
        // `backdrop::Reload()`: `real` needs live capture, which the
        // WinRT composition layer (not attached in this build — see
        // `attach`) cannot provide, so it stays `false` here.
        self.real = false;
    }
}

/// A single frost piece (window region) attached to the compositor.
#[derive(Clone, Debug)]
pub struct Piece {
    pub r: D2D_RECT_F,
    pub radius: f32,
    pub goo: bool,
    pub cap: D2D_RECT_F,
    pub cap_r: f32,
    pub circ: Vec<D2D1_ELLIPSE>,
    pub broken: u32,
}

impl Default for Piece {
    fn default() -> Self {
        Self {
            r: D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            radius: 0.0,
            goo: false,
            cap: D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            cap_r: 0.0,
            circ: Vec::new(),
            broken: 0,
        }
    }
}

static CURRENT: OnceLock<Mutex<Style>> = OnceLock::new();

fn current_lock() -> &'static Mutex<Style> {
    CURRENT.get_or_init(|| Mutex::new(Style::default()))
}

/// `backdrop::Current()` — the current style.
pub fn current() -> Style {
    current_lock().lock().unwrap().clone()
}

/// `backdrop::Reload()` — re-read the style from disk.
pub fn reload() {
    current_lock().lock().unwrap().reload();
}

/// `backdrop::Liquid()` — whether liquid glass is enabled.
pub fn liquid() -> bool {
    current_lock().lock().unwrap().liquid
}

/// `backdrop::Attach(h)` — attach WinRT composition to `h` (stub: false).
pub fn attach(_h: HWND) -> bool {
    log_line("backdrop: composição WinRT indisponível nesta build; a usar superfície GPU");
    false
}

/// `backdrop::Detach(h)` — detach composition from `h`.
pub fn detach(h: HWND) {
    // Nothing attached (see Attach); drop any recorded style state.
    entries().lock().unwrap().remove(&(h.0 as isize));
}

/// `backdrop::Restart()` — restart composition after a theme change.
///
/// The C++ resets the live-capture flags and calls `Reload()`; the
/// WinRT composition entries it would re-apply do not exist in this
/// build (`attach` returns `false`), so reloading the style is the
/// whole observable effect here.
pub fn restart() {
    log_line("backdrop: reiniciado (estilo recarregado; composição WinRT inativa)");
    reload();
}

/// `backdrop::Set(h, w, hgt, radius, tint)` — apply a style to `h`.
///
/// With no composition entry for `h` (see `attach`) the C++ returns
/// early; the geometry/tint are recorded so a later reader sees the
/// last requested style instead of the call panicking.
pub fn set(h: HWND, w: f32, hgt: f32, radius: f32, tint: D2D1_COLOR_F) {
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.w = w;
    e.h = hgt;
    e.radius = radius;
    e.tint = tint;
    e.has_set = true;
}

/// `backdrop::Fade(h, opacity, scale, cx, cy)` — fade a backdrop.
///
/// The C++ sets the root visual's opacity/scale/centre; with no
/// visual attached the values are recorded (and a later `fade_anim`
/// starts from them).
pub fn fade(h: HWND, opacity: f32, scale: f32, cx: f32, cy: f32) {
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.opacity = opacity.clamp(0.0, 1.0);
    e.scale = scale;
    e.cx = cx;
    e.cy = cy;
}

/// `backdrop::FadeAnim(h, cx, cy, escala, opac, passoMs)` — animated fade.
///
/// The C++ builds scalar/vector keyframe animations on the root
/// visual; with no visual attached the animation's end state is
/// applied directly (the same values the animation would end at).
pub fn fade_anim(h: HWND, cx: f32, cy: f32, escala: &[f32], opac: &[f32], _passo_ms: f32) {
    if escala.len() < 2 || opac.len() < 2 {
        return;
    }
    let n = escala.len().min(opac.len());
    fade(h, opac[n - 1], escala[n - 1], cx, cy);
}

/// `backdrop::FadeOutAnim(h, ms)` — animated fade-out.
///
/// The C++ animates the root visual's opacity to 0; with no visual
/// attached the end state (opacity 0) is recorded.
pub fn fade_out_anim(h: HWND, _ms: i32) {
    let mut entries = entries().lock().unwrap();
    if let Some(e) = entries.get_mut(&(h.0 as isize)) {
        e.opacity = 0.0;
    }
}

/// `backdrop::ContentBegin(h, wpx, hpx, scale)` — begin drawing backdrop
/// content.
///
/// The C++ returns a `ID2D1DeviceContext` for the composition drawing
/// surface; there is no compositor in this build, so there is no
/// surface to draw into (callers fall back to the GPU-surface path,
/// exactly as the C++ does when `ContentBegin` returns `nullptr`).
pub fn content_begin(_h: HWND, _wpx: i32, _hpx: i32, _scale: f32) {}

/// `backdrop::ContentEnd(h)` — end drawing backdrop content (no-op:
/// no content surface exists in this build).
pub fn content_end(_h: HWND) {}

/// `backdrop::AfterCommit(to, msg)` — after a composition commit.
///
/// The C++ posts `msg` to `to` once the compositor commits; with no
/// compositor it posts immediately — which is exactly the path taken
/// here.
pub fn after_commit(to: HWND, msg: u32) {
    unsafe {
        let _ = PostMessageW(to, msg, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
    }
}

/// `backdrop::SetPieces(h, w, hgt, pieces, tint, minFrost)` — set the frost
/// pieces of `h`.
///
/// With no composition entry for `h` the C++ returns early; the
/// pieces are recorded so the last requested layout is retained.
pub fn set_pieces(h: HWND, w: f32, hgt: f32, pieces: &[Piece], tint: D2D1_COLOR_F, _min_frost: f32) {
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.w = w;
    e.h = hgt;
    e.radius = 0.0;
    e.tint = tint;
    e.has_set = true;
    e.pieces = pieces.to_vec();
}

/// Per-window backdrop state recorded by `set` / `fade` / `set_pieces`
/// while no WinRT composition entry exists for the window (see
/// `attach`): the C++ functions return early for an unknown window,
/// and these records are what a later implementation (or a reader)
/// would find instead of a panic.
#[derive(Default)]
struct Entry {
    w: f32,
    h: f32,
    radius: f32,
    tint: D2D1_COLOR_F,
    has_set: bool,
    opacity: f32,
    scale: f32,
    cx: f32,
    cy: f32,
    pieces: Vec<Piece>,
}

static ENTRIES: OnceLock<Mutex<HashMap<isize, Entry>>> = OnceLock::new();

fn entries() -> &'static Mutex<HashMap<isize, Entry>> {
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `backdrop::Real()` — whether real composition is active.
pub fn real() -> bool {
    false
}

/// `backdrop::CaptureVisible(show)` — capture the visible backdrop.
///
/// The C++ also applies the capture affinity of the real-glass layer;
/// that layer does not exist here, so the real part is the `DwmFlush`
/// (the frame is presented before the capture is taken).
pub fn capture_visible(_show: bool) {
    unsafe {
        let _ = DwmFlush();
    }
}

/// `backdrop::AdjustAlpha(a)` — apply the reduce-transparency factor.
///
/// Exact port of `backdrop::AdjustAlpha` (`backdrop.cpp`): the tint
/// factor bends `a` towards 1, `reduce` forces (near-)opacity, and a
/// liquid tinted style lifts `a` by 25% of the remaining range.
pub fn adjust_alpha(a: f32) -> f32 {
    let st = current();
    if a <= 0.001 {
        return 0.0;
    }
    let mut a = a;
    if st.tint_k < 0.5 {
        a *= 2.0 * st.tint_k;
    } else {
        a += (1.0 - a) * (st.tint_k - 0.5) * 1.4;
    }
    if st.reduce {
        return if crate::shell::setting("liquid_glass", "0") == "1" {
            1.0
        } else {
            a.max(0.94)
        };
    }
    if st.liquid && st.tinted {
        a += (1.0 - a) * 0.25;
    }
    a.clamp(0.0, 1.0)
}

/// `backdrop::AdjustTint(c)` — apply the wallpaper tint.
///
/// Exact port of `backdrop::AdjustTint`: only the alpha channel is
/// adjusted (via `AdjustAlpha`); the colour channels pass through.
pub fn adjust_tint(mut c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    c.a = adjust_alpha(c.a);
    c
}
