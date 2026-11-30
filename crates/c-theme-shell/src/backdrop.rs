//! Port of `src/shell/backdrop.cpp` (`backdrop` namespace in `shell.h`)
//! and `src/shell/vidro_wuc.h` (`vidro_wuc` module).
//!
//! Settings and style state are ported for real. The WinRT Composition
//! layer (host backdrop, Gaussian blur, saturation) has no direct
//! `windows`-crate equivalent in this pass and is stubbed: `Attach`
//! returns `false` (no composition attached) so callers fall back to
//! the GPU-surface path, exactly as the C++ does when composition fails.

use crate::log_line;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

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

/// `backdrop::Detach(h)` — detach composition from `h` (stub).
pub fn detach(_h: HWND) {
    // Nothing attached (see Attach).
}

/// `backdrop::Restart()` — restart composition after a theme change (stub).
pub fn restart() {
    unimplemented!("WinRT: backdrop::Restart")
}

/// `backdrop::Set(h, w, hgt, radius, tint)` — apply a style to `h` (stub).
pub fn set(_h: HWND, _w: f32, _hgt: f32, _radius: f32, _tint: D2D1_COLOR_F) {
    unimplemented!("WinRT: backdrop::Set")
}

/// `backdrop::Fade(h, opacity, scale, cx, cy)` — fade a backdrop (stub).
pub fn fade(_h: HWND, _opacity: f32, _scale: f32, _cx: f32, _cy: f32) {
    unimplemented!("WinRT: backdrop::Fade")
}

/// `backdrop::FadeAnim(h, cx, cy, escala, opac, passoMs)` — animated fade (stub).
pub fn fade_anim(_h: HWND, _cx: f32, _cy: f32, _escala: &[f32], _opac: &[f32], _passo_ms: f32) {
    unimplemented!("WinRT: backdrop::FadeAnim")
}

/// `backdrop::FadeOutAnim(h, ms)` — animated fade-out (stub).
pub fn fade_out_anim(_h: HWND, _ms: i32) {
    unimplemented!("WinRT: backdrop::FadeOutAnim")
}

/// `backdrop::ContentBegin(h, wpx, hpx, scale)` — begin drawing backdrop
/// content (stub).
pub fn content_begin(_h: HWND, _wpx: i32, _hpx: i32, _scale: f32) {
    unimplemented!("WinRT: backdrop::ContentBegin")
}

/// `backdrop::ContentEnd(h)` — end drawing backdrop content (stub).
pub fn content_end(_h: HWND) {
    unimplemented!("WinRT: backdrop::ContentEnd")
}

/// `backdrop::AfterCommit(to, msg)` — after a composition commit (stub).
pub fn after_commit(_to: HWND, _msg: u32) {
    unimplemented!("WinRT: backdrop::AfterCommit")
}

/// `backdrop::SetPieces(h, w, hgt, pieces, tint, minFrost)` — set the frost
/// pieces of `h` (stub).
pub fn set_pieces(_h: HWND, _w: f32, _hgt: f32, _pieces: &[Piece], _tint: D2D1_COLOR_F, _min_frost: f32) {
    unimplemented!("WinRT: backdrop::SetPieces")
}

/// `backdrop::Real()` — whether real composition is active.
pub fn real() -> bool {
    false
}

/// `backdrop::CaptureVisible(show)` — capture the visible backdrop (stub).
pub fn capture_visible(_show: bool) {
    unimplemented!("WinRT: backdrop::CaptureVisible")
}

/// `backdrop::AdjustAlpha(a)` — apply the reduce-transparency factor (stub:
/// exact factor lives in the WinRT composition path).
pub fn adjust_alpha(_a: f32) -> f32 {
    unimplemented!("WinRT: backdrop::AdjustAlpha")
}

/// `backdrop::AdjustTint(c)` — apply the wallpaper tint (stub: exact tint
/// math lives in the WinRT composition path).
pub fn adjust_tint(_c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    unimplemented!("WinRT: backdrop::AdjustTint")
}
