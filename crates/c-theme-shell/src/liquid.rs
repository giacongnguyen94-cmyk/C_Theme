//! Port of `src/shell/liquid.cpp` (`liquid` namespace in `shell.h`).
//!
//! Liquid-glass state is a thin view over `backdrop::Current()`; the
//! rim painting is a direct port of `vidro::Borda`
//! (`src/comum/vidro.h`), and `Tile` follows `liquid.cpp` exactly.

use windows::Win32::Graphics::Direct2D::{
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    ID2D1DeviceContext, ID2D1GradientStopCollection, ID2D1LinearGradientBrush, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F};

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

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn rr(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }
}

fn solid(dc: &ID2D1DeviceContext, c: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    // `ID2D1DeviceContext` has its own 6-arg `CreateGradientStopCollection`
    // which shadows the render-target one; go through the base interface
    // explicitly for all brush/gradient creation.
    let rt: &ID2D1RenderTarget = dc;
    unsafe { rt.CreateSolidColorBrush(&c, None).ok() }
}

/// `vidro::Borda` (`src/comum/vidro.h`) — the liquid-glass rim: a dark
/// hairline, two diagonal white gradient strokes (lit / back, from the
/// light position `lx, ly` in 0..1, default top-left) and a soft
/// ambient white stroke. `px` is the stroke width in px.
fn borda(
    dc: &ID2D1DeviceContext,
    r: D2D_RECT_F,
    rad: f32,
    px: f32,
    dark: bool,
    k: f32,
    clara: bool,
    spec: f32,
    lx: f32,
    ly: f32,
) {
    if r.right - r.left < 4.0 || r.bottom - r.top < 4.0 {
        return;
    }
    unsafe {
        if !clara {
            if let Some(line) = solid(dc, color(0.0, 0.0, 0.0, (if dark { 0.30 } else { 0.10 }) * k)) {
                let inset = 0.5 * px;
                let rad = (rad - inset).max(0.0);
                dc.DrawRoundedRectangle(
                    &rr(
                        D2D_RECT_F { left: r.left + inset, top: r.top + inset, right: r.right - inset, bottom: r.bottom - inset },
                        rad,
                    ),
                    &line,
                    px,
                    None,
                );
            }
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let span = w.min(h) * 0.5 + w.max(h) * 0.18;
        let gain = (if dark { 0.75 } else { 0.95 }) * k;
        let corner = |x0: f32, y0: f32, x1: f32, y1: f32, a: f32| -> Option<ID2D1LinearGradientBrush> {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: color(1.0, 1.0, 1.0, a) },
                D2D1_GRADIENT_STOP { position: 0.45, color: color(1.0, 1.0, 1.0, a * 0.28) },
                D2D1_GRADIENT_STOP { position: 1.0, color: color(1.0, 1.0, 1.0, 0.0) },
            ];
            let rt: &ID2D1RenderTarget = dc;
            let sc: ID2D1GradientStopCollection =
                rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: x0, y: y0 },
                endPoint: D2D_POINT_2F { x: x1, y: y1 },
            };
            rt.CreateLinearGradientBrush(&props, None, &sc).ok()
        };
        let d = span / 1.41421;
        let (mut kx, mut ky, mut ux, mut uy) = (r.left, r.top, 1.0f32, 1.0f32);
        if lx >= 0.0 && ly >= 0.0 {
            let cx = (r.left + r.right) / 2.0;
            let cy = (r.top + r.bottom) / 2.0;
            let vx = (lx - 0.5) * w;
            let vy = (ly - 0.5) * h;
            let len = (vx * vx + vy * vy).sqrt();
            if len > 0.5 {
                ux = -vx / len;
                uy = -vy / len;
            } else {
                ux = 0.70711;
                uy = 0.70711;
            }
            kx = cx - ux * (w / 2.0);
            ky = cy - uy * (h / 2.0);
        } else {
            ux = 0.70711;
            uy = 0.70711;
        }
        let lit = if spec > 0.001 { corner(kx, ky, kx + ux * d, ky + uy * d, 0.42 * gain * spec) } else { None };
        let bx = 2.0 * ((r.left + r.right) / 2.0) - kx;
        let by = 2.0 * ((r.top + r.bottom) / 2.0) - ky;
        let back = if spec > 0.001 { corner(bx, by, bx - ux * d, by - uy * d, 0.20 * gain * spec) } else { None };
        for i in 0..2 {
            let inset = (1.0 + i as f32) * px;
            let a = if i == 0 { 0.85 } else { 0.10 };
            let rad = (rad - inset).max(0.0);
            let rect = D2D_RECT_F { left: r.left + inset, top: r.top + inset, right: r.right - inset, bottom: r.bottom - inset };
            if let Some(lit) = &lit {
                lit.SetOpacity(a);
                dc.DrawRoundedRectangle(&rr(rect, rad), lit, px, None);
            }
            if let Some(back) = &back {
                back.SetOpacity(a);
                dc.DrawRoundedRectangle(&rr(rect, rad), back, px, None);
            }
        }
        let amb_a = (if clara { if dark { 0.24 } else { 0.42 } } else if dark { 0.16 } else { 0.22 }) * k;
        if let Some(amb) = solid(dc, color(1.0, 1.0, 1.0, amb_a)) {
            let inset = 1.0 * px;
            let rad = (rad - inset).max(0.0);
            dc.DrawRoundedRectangle(
                &rr(
                    D2D_RECT_F { left: r.left + inset, top: r.top + inset, right: r.right - inset, bottom: r.bottom - inset },
                    rad,
                ),
                &amb,
                px,
                None,
            );
        }
    }
}

/// `liquid::Rim(dc, r, rad, dark, strength, spec, lx, ly)` — paint a
/// liquid rim (`liquid.cpp` calls `vidro::Borda` with `px = 1` and
/// `clara = true`).
pub fn rim(
    dc: &ID2D1DeviceContext,
    r: D2D_RECT_F,
    rad: f32,
    dark: bool,
    strength: f32,
    spec: f32,
    lx: f32,
    ly: f32,
) {
    borda(dc, r, rad, 1.0, dark, strength, true, spec, lx, ly);
}

/// `liquid::Tile(dc, r, rad, dark, fill)` — paint a liquid tile
/// (`liquid.cpp`): a translucent white fill, a (transparent) vertical
/// gradient pass, then the rim at strength 0.8.
pub fn tile(dc: &ID2D1DeviceContext, r: D2D_RECT_F, rad: f32, dark: bool, fill: f32) {
    unsafe {
        let a = (if dark { 0.10 } else { 0.42 }) * fill;
        if let Some(br) = solid(dc, color(1.0, 1.0, 1.0, a)) {
            dc.FillRoundedRectangle(&rr(r, rad), &br);
        }
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(1.0, 1.0, 1.0, 0.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(1.0, 1.0, 1.0, 0.0) },
        ];
        let rt: &ID2D1RenderTarget = dc;
        if let Ok(sc) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: r.top },
                endPoint: D2D_POINT_2F { x: 0.0, y: r.top + (r.bottom - r.top) * 0.6 },
            };
            if let Ok(lg) = rt.CreateLinearGradientBrush(&props, None, &sc) {
                dc.FillRoundedRectangle(&rr(r, rad), &lg);
            }
        }
    }
    rim(dc, r, rad, dark, 0.8, 1.0, -1.0, -1.0);
}
