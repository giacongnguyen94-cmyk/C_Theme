//! Port of `src/shell/liquid.cpp` (`liquid` namespace in `shell.h`).
//!
//! Liquid-glass state is a thin view over `backdrop::Current()`; the
//! refraction / rim painting is Direct2D and stubbed.

use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// `liquid::On()` — whether liquid glass is active.
pub fn on() -> bool {
    crate::backdrop::current().liquid
}

/// `liquid::Golden()` — whether the Golden Gate theme is active.
pub fn golden() -> bool {
    crate::backdrop::current().golden
}

/// `liquid::Leopard()` — whether the Leopard theme is active.
pub fn leopard() -> bool {
    crate::backdrop::current().leopard
}

/// `liquid::Rim(dc, r, rad, dark, strength, spec, lx, ly)` — paint a
/// liquid rim (Direct2D; stub).
pub fn rim(
    _dc: &ID2D1DeviceContext,
    _r: D2D_RECT_F,
    _rad: f32,
    _dark: bool,
    _strength: f32,
    _spec: f32,
    _lx: f32,
    _ly: f32,
) {
    unimplemented!("Direct2D: liquid::Rim")
}

/// `liquid::Tile(dc, r, rad, dark, fill)` — paint a liquid tile
/// (Direct2D; stub).
pub fn tile(_dc: &ID2D1DeviceContext, _r: D2D_RECT_F, _rad: f32, _dark: bool, _fill: f32) {
    unimplemented!("Direct2D: liquid::Tile")
}
