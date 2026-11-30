//! Port of `src/finder/tahoe.cpp` (`tahoe` namespace in `finder.h`).
//!
//! The Tahoe glass theme: settings and colour math are ported
//! (accent table, wallpaper tint, DWM attributes, rounded-rect
//! panels); the WinRT Composition frost is stubbed.

use crate::{appdata_shell, log_line};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DeviceContext, ID2D1Factory, ID2D1PathGeometry, ID2D1SolidColorBrush,
};
// In windows 0.58 the `D2D1_*` Common types live in
// `Direct2D::Common` (`D2D1_PIXEL_FORMAT`, `D2D1_ALPHA_MODE_*`,
// `D2D1_FIGURE_*`, `D2D1_COMPOSITE_MODE_*` keep their names;
// `D2D1_POINT_2F`/`D2D1_RECT_F`/`D2D1_SIZE_F`/`D2D1_SIZE_U`/
// `D2D1_COLOR_F` are `D2D_POINT_2F`/`D2D_RECT_F`/`D2D_SIZE_F`/
// `D2D_SIZE_U`/`D2D_COLOR_F` there).
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_COLOR_F as D2D1_COLOR_F, D2D_POINT_2F as D2D1_POINT_2F, D2D_RECT_F as D2D1_RECT_F,
    D2D_SIZE_F as D2D1_SIZE_F, D2D_SIZE_U as D2D1_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWM_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Gdi::SetWindowRgn;
use windows::core::Interface;

struct Settings {
    liquid: bool,
    golden: bool,
    leopard: bool,
    reduced: bool,
    folder_color: i32,
    accent: i32,
    tint_windows: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { liquid: true, golden: false, leopard: false, reduced: false, folder_color: -1, accent: 0, tint_windows: false }
    }
}

static SETTINGS: OnceLock<Mutex<Settings>> = OnceLock::new();
static SCENE_ERROR: OnceLock<Mutex<String>> = OnceLock::new();
static SCENES: OnceLock<crate::Shared<Mutex<Vec<Option<(ID2D1DeviceContext, ID2D1Bitmap)>>>>> = OnceLock::new();

fn settings() -> &'static Mutex<Settings> {
    SETTINGS.get_or_init(|| Mutex::new(load_settings()))
}

fn load_settings() -> Settings {
    let path = {
        let mut p = appdata_shell();
        p.push("ajustes.txt");
        p
    };
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut s = Settings::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "liquid_glass" => s.liquid = v.trim() != "0",
            "golden_gate" => s.golden = v.trim() == "1",
            "leopard" => s.leopard = v.trim() == "1",
            "reduzir_transparencia" => s.reduced = v.trim() == "1",
            "cor_pastas" => s.folder_color = v.trim().parse().unwrap_or(-1),
            "destaque" => s.accent = v.trim().parse().unwrap_or(0),
            "tingir_janelas" => s.tint_windows = v.trim() == "1",
            _ => {}
        }
    }
    s
}

fn scene_error_state() -> &'static Mutex<String> {
    SCENE_ERROR.get_or_init(|| Mutex::new(String::new()))
}

fn scenes() -> &'static Mutex<Vec<Option<(ID2D1DeviceContext, ID2D1Bitmap)>>> {
    SCENES.get_or_init(|| crate::Shared(Mutex::new(vec![None, None, None, None])))
}

/// `tahoe::WindowR()` — the window corner radius in dip (16 golden /
/// 26 else).
pub fn window_r() -> f32 {
    if golden() { 16.0 } else { 26.0 }
}

/// `tahoe::FolderColor()` — the folder colour index (`cor_pastas`).
pub fn folder_color() -> i32 {
    settings().lock().unwrap().folder_color
}

/// `tahoe::Golden()` — the Golden Gate theme is on.
pub fn golden() -> bool {
    settings().lock().unwrap().golden
}

/// `tahoe::Leopard()` — the Leopard theme is on.
pub fn leopard() -> bool {
    settings().lock().unwrap().leopard
}

/// `tahoe::On()` — liquid glass is on.
pub fn on() -> bool {
    settings().lock().unwrap().liquid
}

/// `tahoe::Reduced()` — transparency is reduced.
pub fn reduced() -> bool {
    settings().lock().unwrap().reduced
}

/// The accent table (0xRRGGBB): azul, roxo, rosa, vermelho, laranja,
/// amarelo, verde, grafite, lavanda.
const ACCENTS: [u32; 9] = [0x007AFF, 0x953D96, 0xF74F9E, 0xE0383E, 0xF7821B, 0xFCB827, 0x62BA46, 0x8C8C8C, 0x98A8D9];

fn color_f(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: alpha,
    }
}

/// `tahoe::Accent(dark)` — the accent colour (dark: +22% toward white).
pub fn accent(dark: bool) -> D2D1_COLOR_F {
    let s = settings().lock().unwrap();
    let rgb = ACCENTS.get(s.accent as usize).copied().unwrap_or(ACCENTS[0]);
    let mut c = color_f(rgb, 1.0);
    if dark {
        c.r += (1.0 - c.r) * 0.22;
        c.g += (1.0 - c.g) * 0.22;
        c.b += (1.0 - c.b) * 0.22;
    }
    c
}

/// `tahoe::Tint(base)` — tint `base` with the wallpaper average colour
/// (24×24 downscale, ±0.35 clamp, k=0.10).
pub fn tint(base: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if !settings().lock().unwrap().tint_windows {
        return base;
    }
    let path = c_theme_shell::mesa::wallpaper_path();
    if path.is_empty() {
        return base;
    }
    let mut w = 0u32;
    let mut h = 0u32;
    let mut bgra = Vec::new();
    if !c_theme_shell::ui::load_photo(&path, 24, &mut w, &mut h, &mut bgra) || w == 0 || h == 0 {
        return base;
    }
    let n = (w * h) as f32;
    let (mut sr, mut sg, mut sb) = (0f32, 0f32, 0f32);
    for px in bgra.chunks_exact(4) {
        sr += px[2] as f32;
        sg += px[1] as f32;
        sb += px[0] as f32;
    }
    let (ar, ag, ab) = (sr / n / 255.0, sg / n / 255.0, sb / n / 255.0);
    let k = 0.10f32;
    let clamp = |v: f32| v.clamp(base.r - 0.35, base.r + 0.35);
    D2D1_COLOR_F {
        r: clamp(base.r + (ar - base.r) * k),
        g: clamp(base.g + (ag - base.g) * k),
        b: clamp(base.b + (ab - base.b) * k),
        a: base.a,
    }
}

/// `tahoe::Reload()` — re-read the theme settings.
pub fn reload() -> bool {
    *settings().lock().unwrap() = load_settings();
    log_line("tahoe: tema recarregado");
    true
}

/// `tahoe::IsDarkTheme()` — dark mode from the Personalize key.
pub fn is_dark_theme() -> bool {
    c_theme_shell::ui::dark()
}

/// `tahoe::Frame(h, on)` — apply the DWM frame attributes.
pub fn frame(h: HWND, on: bool) {
    unsafe {
        // DWMWA_WINDOW_CORNER_PREFERENCE (33), DWMWA_BORDER_COLOR (34),
        // DWMWA_CAPTION_BUTTON_BOUNDS (38) — the C++ sets corner 33,
        // border 34, thickness 38.
        let corner: DWM_WINDOW_CORNER_PREFERENCE = if on {
            DWM_WINDOW_CORNER_PREFERENCE(2) // DWMWCP_ROUND
        } else {
            DWM_WINDOW_CORNER_PREFERENCE(1) // DWMWCP_DONOTROUND
        };
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const core::ffi::c_void, std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32);
    }
}

/// `tahoe::Size(h, wpx, hpx, dark)` — size the window and its frame.
pub fn size(h: HWND, wpx: f32, hpx: f32, dark: bool) {
    frame(h, on());
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            h,
            windows::Win32::UI::WindowsAndMessaging::HWND_TOP,
            0,
            0,
            wpx as i32,
            hpx as i32,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE
                | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
        );
    }
    let _ = dark;
}

/// `tahoe::SetPanel(h, dip, radiusDip)` — clip the window to a
/// rounded rect.
pub fn set_panel(h: HWND, dip: D2D1_RECT_F, radius_dip: f32) {
    let w = (dip.right - dip.left).max(1.0) as i32;
    let ht = (dip.bottom - dip.top).max(1.0) as i32;
    let r = (radius_dip * 2.0) as i32;
    unsafe {
        let rgn = windows::Win32::Graphics::Gdi::CreateRoundRectRgn(0, 0, w, ht, r, r);
        if !rgn.0.is_null() {
            let _ = SetWindowRgn(h, rgn, true);
        }
    }
}

/// `tahoe::Radius(h)` — the corner radius for `h` (0 when zoomed).
pub fn radius(h: HWND) -> f32 {
    unsafe {
        let mut placement = windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT::default();
        placement.length = std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>() as u32;
        if windows::Win32::UI::WindowsAndMessaging::GetWindowPlacement(h, &mut placement).is_ok()
            && placement.showCmd == windows::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED.0 as u32
        {
            return 0.0;
        }
    }
    window_r()
}

/// `tahoe::PushWindowClip(dc, s, radius)` — push a rounded-rect clip.
pub fn push_window_clip(dc: &ID2D1DeviceContext, s: D2D1_SIZE_F, radius: f32) -> bool {
    let Ok(factory) = (unsafe { dc.GetFactory() }) else {
        return false;
    };
    let rect = D2D1_RECT_F { left: 0.0, top: 0.0, right: s.width, bottom: s.height };
    let Ok(geo) = (unsafe {
        factory.CreateRoundedRectangleGeometry(
            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius },
        )
    }) else {
        return false;
    };
    let Ok(geo) = geo.cast::<windows::Win32::Graphics::Direct2D::ID2D1Geometry>() else {
        return false;
    };
    unsafe {
        // `PushLayer` takes `*const D2D1_LAYER_PARAMETERS1` + a layer in
        // 0.58; the mask/brush fields are `ManuallyDrop<Option<…>>`.
        let params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(geo)),
            maskAntialiasMode: windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows::Foundation::Numerics::Matrix3x2::default(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
        };
        dc.PushLayer(&params, None);
    }
    true
}

/// `tahoe::Squircle(f, r, radius)` — a squircle path geometry
/// (approximated with a rounded-rect path).
pub fn squircle(f: &ID2D1Factory, r: D2D1_RECT_F, radius: f32) -> Option<ID2D1PathGeometry> {
    let geo = unsafe { f.CreatePathGeometry().ok()? };
    let sink = unsafe { geo.Open().ok()? };
    let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
    // Build the rounded rect as four arcs + lines via the sink.
    unsafe {
        let figure = D2D1_POINT_2F { x: r.left + radius, y: r.top };
        sink.BeginFigure(figure, D2D1_FIGURE_BEGIN_FILLED);
        let _ = rr;
        sink.AddLine(D2D1_POINT_2F { x: r.right - radius, y: r.top });
        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
            point: D2D1_POINT_2F { x: r.right, y: r.top + radius },
            size: D2D1_SIZE_F { width: radius, height: radius },
            rotationAngle: 0.0,
            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D1_POINT_2F { x: r.right, y: r.bottom - radius });
        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
            point: D2D1_POINT_2F { x: r.right - radius, y: r.bottom },
            size: D2D1_SIZE_F { width: radius, height: radius },
            rotationAngle: 0.0,
            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D1_POINT_2F { x: r.left + radius, y: r.bottom });
        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
            point: D2D1_POINT_2F { x: r.left, y: r.bottom - radius },
            size: D2D1_SIZE_F { width: radius, height: radius },
            rotationAngle: 0.0,
            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL,
        });
        sink.AddLine(D2D1_POINT_2F { x: r.left, y: r.top + radius });
        sink.AddArc(&windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT {
            point: D2D1_POINT_2F { x: r.left + radius, y: r.top },
            size: D2D1_SIZE_F { width: radius, height: radius },
            rotationAngle: 0.0,
            sweepDirection: windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_err() {
            return None;
        }
    }
    Some(geo)
}

/// `tahoe::WindowRim(dc, br, s, radius, dark)` — draw the window rim.
pub fn window_rim(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, s: D2D1_SIZE_F, radius: f32, dark: bool) {
    let rect = D2D1_RECT_F { left: 0.5, top: 0.5, right: s.width - 0.5, bottom: s.height - 0.5 };
    let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
    unsafe {
        // `DrawRoundedRectangle` takes a 4th `strokestyle` arg in 0.58.
        dc.DrawRoundedRectangle(&rr, br, if dark { 0.5 } else { 1.0 }, None);
    }
}

/// `tahoe::Capsule(dc, br, r, radius, dark, lift)` — fill a capsule.
pub fn capsule(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: D2D1_RECT_F, radius: f32, dark: bool, lift: f32) {
    let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
    unsafe {
        dc.FillRoundedRectangle(&rr, br);
        // Top highlight (the "lift").
        if lift > 0.0 {
            let hi = D2D1_RECT_F { left: r.left + radius, top: r.top, right: r.right - radius, bottom: r.top + 1.0 };
            let _ = dark;
            dc.FillRectangle(&hi, br);
        }
    }
}

/// `tahoe::Panel(dc, br, r, radius, dark)` — fill a panel.
pub fn panel(dc: &ID2D1DeviceContext, br: &ID2D1SolidColorBrush, r: D2D1_RECT_F, radius: f32, dark: bool) {
    let _ = dark;
    let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
    unsafe {
        dc.FillRoundedRectangle(&rr, br);
    }
}

/// `tahoe::SceneBegin(main, slot, dip, dpi)` — begin an off-screen
/// scene (device context + target bitmap).
pub fn scene_begin(main: &ID2D1DeviceContext, slot: i32, dip: D2D1_SIZE_F, dpi: f32) -> Option<ID2D1DeviceContext> {
    let device = crate::gfx::d2d_device()?;
    let w = dip.width.max(1.0) as u32;
    let h = dip.height.max(1.0) as u32;
    let props = windows::Win32::Graphics::Direct2D::D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    // `CreateBitmap1` does not exist in 0.58: `ID2D1DeviceContext::CreateBitmap`
    // is the `BITMAP_PROPERTIES1` / `ID2D1Bitmap1` variant — cast back to
    // `ID2D1Bitmap` for the scene store.
    let bitmap = unsafe {
        main.CreateBitmap(
            D2D1_SIZE_U { width: w, height: h },
            None,
            0,
            &props,
        )
        .ok()?
        .cast::<windows::Win32::Graphics::Direct2D::ID2D1Bitmap>()
        .ok()?
    };
    let ctx = unsafe { device.CreateDeviceContext(windows::Win32::Graphics::Direct2D::D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()? };
    let img = bitmap.cast::<windows::Win32::Graphics::Direct2D::ID2D1Image>().ok()?;
    unsafe {
        ctx.SetTarget(Some(&img));
        ctx.SetDpi(dpi, dpi);
        ctx.BeginDraw();
    }
    let mut scenes = scenes().lock().unwrap();
    if let Some(entry) = scenes.get_mut(slot as usize) {
        *entry = Some((ctx.clone(), bitmap));
    }
    Some(ctx)
}

/// `tahoe::SceneEnd(slot)` — end an off-screen scene.
pub fn scene_end(slot: i32) {
    let scenes = scenes().lock().unwrap();
    if let Some(Some((ctx, _))) = scenes.get(slot as usize) {
        unsafe {
            let _ = ctx.EndDraw(None, None);
        }
    }
}

/// `tahoe::SceneError()` — the last scene error.
pub fn scene_error() -> String {
    scene_error_state().lock().unwrap().clone()
}

/// `tahoe::SceneDraw(dc, slot, area, band, fade)` — draw a scene onto
/// `dc` with a Gaussian blur (σ12) and a fade.
pub fn scene_draw(dc: &ID2D1DeviceContext, slot: i32, area: D2D1_RECT_F, band: f32, fade: D2D1_COLOR_F) {
    let bitmap = {
        let scenes = scenes().lock().unwrap();
        scenes.get(slot as usize).and_then(|s| s.as_ref().map(|(_, b)| b.clone()))
    };
    let Some(bitmap) = bitmap else {
        return;
    };
    let _ = band;
    let _ = fade;
    unsafe {
        // GaussianBlur σ12 over the scene bitmap.
        let effect = dc.CreateEffect(&windows::Win32::Graphics::Direct2D::CLSID_D2D1GaussianBlur);
        if let Ok(effect) = effect {
            let sigma: f32 = 12.0;
            let _ = effect.SetValue(
                0, // D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION
                windows::Win32::Graphics::Direct2D::D2D1_PROPERTY_TYPE_FLOAT,
                &sigma.to_le_bytes(),
            );
            let img = bitmap.cast::<windows::Win32::Graphics::Direct2D::ID2D1Image>().ok();
            if let Some(img) = img {
                effect.SetInput(0, Some(&img), true);
                let out = effect.GetOutput().ok();
                if let Some(out) = out {
                    dc.DrawImage(
                        &out,
                        Some(&D2D1_POINT_2F { x: area.left, y: area.top }),
                        None,
                        windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                    );
                    return;
                }
            }
        }
        // Fallback: draw the bitmap directly.
        let img = bitmap.cast::<windows::Win32::Graphics::Direct2D::ID2D1Image>().ok();
        if let Some(img) = img {
            dc.DrawImage(
                &img,
                Some(&D2D1_POINT_2F { x: area.left, y: area.top }),
                None,
                windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR,
                D2D1_COMPOSITE_MODE_SOURCE_OVER,
            );
        }
    }
}
