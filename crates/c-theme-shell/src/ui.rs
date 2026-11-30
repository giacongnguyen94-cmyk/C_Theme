//! Port of `src/shell/ui.cpp` (`ui` namespace in `shell.h`).
//!
//! Ported for real: `Init`, `Dark`, `Scale`, `Format`, `FormatFace`,
//! `TextWidth`, `Bitmap`, `Surface` (`Begin`/`End`/`Free`), `GpuSurface`
//! (`Gpu`, `GpuBegin`, `GpuEnd`, `GpuFree`, `GpuSoltarEscondida`,
//! `GpuOffset`, `GpuScale`, `GpuMotion`, `GpuMotionAnim`, `GpuSlide`),
//! `FrameClock`/`FrameAck`, `Comp`, `D3D`, `CompSurface`, `CompCurve`,
//! `ShellImage`, `ShellImageId`, `FileImage`, `TrimToSquare`, `Downscale`,
//! `LoadPng`, `LoadPhoto`, `Acrylic`, `IconStyle` / `IconStyleKey` /
//! `StyleIcon` (incl. the `GlassIcon` pixel shader), `PackIcon`,
//! `DrawFolder` / `DrawTrash`.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, GENERIC_READ, HANDLE, HINSTANCE, HMODULE, HWND, LPARAM, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1Bitmap1, ID2D1Brush, ID2D1ColorContext, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry, ID2D1GradientStopCollection, ID2D1Image, ID2D1LinearGradientBrush,
    ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_SDK_VERSION, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionAnimation, IDCompositionDevice, IDCompositionEffectGroup,
    IDCompositionScaleTransform, IDCompositionSurface, IDCompositionVisual3,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY, AC_SRC_ALPHA, AC_SRC_OVER,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnDemand,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD, HKEY_CURRENT_USER};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Shell::{SHCreateItemFromParsingName, SHCreateItemFromIDList, IShellItemImageFactory, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, KillTimer, SetTimer, UpdateLayeredWindow, ULW_ALPHA};
use windows::core::{Interface, PCWSTR, PWSTR};

/// `ui::d2d` — shared Direct2D factory.
pub static D2D: OnceLock<ID2D1Factory1> = OnceLock::new();
/// `ui::dw` — shared DirectWrite factory.
pub static DW: OnceLock<IDWriteFactory> = OnceLock::new();
/// `ui::family` — UI font family.
pub static FAMILY: OnceLock<String> = OnceLock::new();
/// `ui::iconFamily` — icon font family.
pub static ICON_FAMILY: OnceLock<String> = OnceLock::new();

/// `ui::Init()` — create the shared D2D / DWrite factories.
pub fn init() -> bool {
    let f = unsafe { D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) };
    let Ok(f) = f else { return false };
    let _ = D2D.set(f);
    let w = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) };
    let Ok(w) = w else { return false };
    let _ = DW.set(w);
    let _ = FAMILY.set("Segoe UI".to_string());
    let _ = ICON_FAMILY.set("Segoe Fluent Icons".to_string());
    true
}

/// `ui::Dark()` — dark mode from the Personalize registry key.
pub fn dark() -> bool {
    crate::shell::reg_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        "AppsUseLightTheme",
    )
    .map(|v| v == 0)
    .unwrap_or(false)
}

/// `ui::Scale(h)` — DPI scale for a window.
pub fn scale(h: HWND) -> f32 {
    unsafe { GetDpiForWindow(h) as f32 / 96.0 }
}

/// `ui::SystemScale()` — the system DPI scale (no window yet).
pub fn system_scale() -> f32 {
    system_dpi() as f32 / 96.0
}

/// `ui::SystemDpi()` — the system DPI.
pub fn system_dpi() -> u32 {
    unsafe { GetDpiForSystem() }
}

/// `ui::Format(size, w, icons, a)` — text format in the UI font.
pub fn format(size: f32, w: DWRITE_FONT_WEIGHT, icons: bool, a: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let dw = DW.get()?;
    let family = if icons { ICON_FAMILY.get()? } else { FAMILY.get()? };
    let fam = wide(family);
    let loc = wide("pt-br");
    unsafe {
        let tf = dw
            .CreateTextFormat(
                PCWSTR::from_raw(fam.as_ptr()),
                None,
                w,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR::from_raw(loc.as_ptr()),
            )
            .ok()?;
        let _ = tf.SetTextAlignment(a);
        Some(tf)
    }
}

/// `ui::FormatFace(face, size, w)` — text format in an explicit face.
pub fn format_face(face: &str, size: f32, w: DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    let dw = DW.get()?;
    let fam = wide(face);
    let loc = wide("pt-br");
    unsafe {
        dw.CreateTextFormat(
            PCWSTR::from_raw(fam.as_ptr()),
            None,
            w,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR::from_raw(loc.as_ptr()),
        )
        .ok()
    }
}

/// `ui::TextWidth(tf, s)` — advance width of a string in a text format.
pub fn text_width(tf: &IDWriteTextFormat, s: &str) -> f32 {
    let dw = match DW.get() {
        Some(d) => d,
        None => return 0.0,
    };
    let w = wide(s);
    unsafe {
        let Ok(lay) = dw.CreateTextLayout(&w[..w.len().saturating_sub(1)], tf, 100000.0, 100.0) else {
            return 0.0;
        };
        let mut m = Default::default();
        if lay.GetMetrics(&mut m).is_ok() {
            m.width
        } else {
            0.0
        }
    }
}

/// `ui::Bitmap(rt, w, h, bgra)` — create a D2D bitmap from BGRA pixels.
pub fn bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U { width: w, height: h },
            Some(bgra.as_ptr() as *const std::ffi::c_void),
            w * 4,
            &props,
        )
        .ok()
    }
}

/// `ui::Surface` — CPU render target backed by a DIB section.
pub struct Surface {
    pub hwnd: HWND,
    pub mem: HDC,
    pub dib: HBITMAP,
    pub bits: *mut std::ffi::c_void,
    pub w: i32,
    pub h: i32,
    pub rt: Option<windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget>,
    pub scale: f32,
}

impl Default for Surface {
    fn default() -> Self {
        Self { hwnd: HWND::default(), mem: HDC::default(), dib: HBITMAP::default(), bits: std::ptr::null_mut(), w: 0, h: 0, rt: None, scale: 1.0 }
    }
}

/// `ui::Begin(s, w, h, scale)` — prepare the surface for drawing.
pub fn begin(s: &mut Surface, w: i32, h: i32, scale_v: f32) -> Option<ID2D1RenderTarget> {
    if s.w != w || s.h != h || s.rt.is_none() {
        free(s);
        s.w = w;
        s.h = h;
        s.scale = scale_v;
        unsafe {
            let screen = GetDC(HWND::default());
            let mem = CreateCompatibleDC(screen);
            if mem == HDC::default() {
                let _ = ReleaseDC(HWND::default(), screen);
                return None;
            }
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0);
            let Ok(dib) = dib else {
                let _ = DeleteDC(mem);
                let _ = ReleaseDC(HWND::default(), screen);
                return None;
            };
            let _ = SelectObject(mem, HGDIOBJ(dib.0));
            s.mem = mem;
            s.dib = dib;
            s.bits = bits;
            let _ = ReleaseDC(HWND::default(), screen);
            let f = D2D.get()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0 * scale_v,
                dpiY: 96.0 * scale_v,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = f.CreateDCRenderTarget(&props).ok()?;
            let rc = RECT { left: 0, top: 0, right: w, bottom: h };
            if rt.BindDC(mem, &rc).is_err() {
                return None;
            }
            s.rt = Some(rt.clone());
            let rt2: ID2D1RenderTarget = rt.cast().ok()?;
            unsafe {
                rt2.BeginDraw();
            }
            return Some(rt2);
        }
    }
    let rt = s.rt.as_ref()?;
    let rc = RECT { left: 0, top: 0, right: w, bottom: h };
    unsafe {
        let _ = rt.BindDC(s.mem, &rc);
        let rt2: ID2D1RenderTarget = rt.cast().ok()?;
        rt2.BeginDraw();
        Some(rt2)
    }
}

/// `ui::End(s, layered, screenPos)` — present the surface.
pub fn end(s: &mut Surface, layered: bool, screen_pos: POINT) {
    let Some(rt) = s.rt.as_ref() else { return };
    unsafe {
        let rt2: ID2D1RenderTarget = match rt.cast() {
            Ok(r) => r,
            Err(_) => return,
        };
        let _ = rt2.EndDraw(None, None);
        if layered {
            let screen = GetDC(HWND::default());
            let size = SIZE { cx: s.w, cy: s.h };
            let zero = POINT { x: 0, y: 0 };
            let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(s.hwnd, screen, Some(&screen_pos as *const POINT), Some(&size as *const SIZE), s.mem, Some(&zero as *const POINT), windows::Win32::Foundation::COLORREF(0), Some(&bf as *const BLENDFUNCTION), ULW_ALPHA);
            let _ = ReleaseDC(HWND::default(), screen);
        } else {
            let dc = GetDC(s.hwnd);
            if dc != HDC::default() {
                let _ = BitBlt(dc, 0, 0, s.w, s.h, s.mem, 0, 0, SRCCOPY);
                let _ = ReleaseDC(s.hwnd, dc);
            }
        }
    }
}

/// `ui::Free(s)` — release the surface resources.
pub fn free(s: &mut Surface) {
    if s.dib != HBITMAP::default() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(s.dib.0));
        }
        s.dib = HBITMAP::default();
    }
    if s.mem != HDC::default() {
        unsafe {
            let _ = DeleteDC(s.mem);
        }
        s.mem = HDC::default();
    }
    s.rt = None;
    s.w = 0;
    s.h = 0;
}

// ---- GPU (D3D11 / D2D / DirectComposition) shared state -------------------

static D3D: OnceLock<ID3D11Device> = OnceLock::new();
static D2D_DEV: OnceLock<ID2D1Device> = OnceLock::new();
static DCOMP: OnceLock<crate::Shared<IDCompositionDevice>> = OnceLock::new();
static GPU_DC: OnceLock<Mutex<Option<ID2D1DeviceContext>>> = OnceLock::new();

fn ensure_d3d() -> Option<ID3D11Device> {
    if let Some(d) = D3D.get() {
        return Some(d.clone());
    }
    unsafe {
        let mut dev: Option<ID3D11Device> = None;
        let hr = D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            None,
        );
        if hr.is_err() {
            let hr = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            );
            if hr.is_err() {
                return None;
            }
        }
        let dev = dev?;
        let _ = D3D.set(dev.clone());
        Some(dev)
    }
}

fn ensure_d2d_device() -> Option<ID2D1Device> {
    if let Some(d) = D2D_DEV.get() {
        return Some(d.clone());
    }
    let d3d = ensure_d3d()?;
    let dxgi: IDXGIDevice = d3d.cast().ok()?;
    let f = D2D.get()?;
    let dev = unsafe { f.CreateDevice(&dxgi) }.ok()?;
    let _ = D2D_DEV.set(dev.clone());
    Some(dev)
}

/// `ui::D3D()` — shared D3D11 device.
pub fn d3d() -> Option<ID3D11Device> {
    ensure_d3d()
}

/// `ui::Comp()` — shared DirectComposition device.
pub fn comp() -> Option<IDCompositionDevice> {
    if let Some(c) = DCOMP.get() {
        return Some(c.0.clone());
    }
    let d3d = ensure_d3d()?;
    let dxgi: IDXGIDevice = d3d.cast().ok()?;
    let c: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi).ok()? };
    let _ = DCOMP.set(crate::Shared(c.clone()));
    Some(c)
}

/// `ui::Gpu()` — shared D2D device context.
pub fn gpu() -> Option<ID2D1DeviceContext> {
    let slot = GPU_DC.get_or_init(|| Mutex::new(None));
    let mut g = slot.lock().unwrap();
    if let Some(dc) = g.as_ref() {
        return Some(dc.clone());
    }
    let dev = ensure_d2d_device()?;
    let dc = unsafe { dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }.ok()?;
    *g = Some(dc.clone());
    Some(dc)
}

/// `ui::GpuSurface` — swap-chain-backed GPU surface for a window.
pub struct GpuSurface {
    pub hwnd: HWND,
    pub swap: Option<IDXGISwapChain1>,
    pub target: Option<windows::Win32::Graphics::DirectComposition::IDCompositionTarget>,
    pub visual: Option<windows::Win32::Graphics::DirectComposition::IDCompositionVisual>,
    pub back: Option<ID2D1Bitmap1>,
    pub w: i32,
    pub h: i32,
}

impl Default for GpuSurface {
    fn default() -> Self {
        Self { hwnd: HWND::default(), swap: None, target: None, visual: None, back: None, w: 0, h: 0 }
    }
}

fn bind_backbuffer(s: &mut GpuSurface) {
    let Some(dc) = gpu() else { return };
    let Some(swap) = s.swap.as_ref() else { return };
    let Ok(surf) = (unsafe { swap.GetBuffer::<IDXGISurface>(0) }) else { return };
    let mut props: D2D1_BITMAP_PROPERTIES1 = unsafe { std::mem::zeroed() };
    props.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
    props.pixelFormat = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
    if let Ok(b) = unsafe { dc.CreateBitmapFromDxgiSurface(&surf, Some(&props as *const D2D1_BITMAP_PROPERTIES1)) } {
        let img: ID2D1Image = match b.cast() {
            Ok(i) => i,
            Err(_) => return,
        };
        unsafe { dc.SetTarget(Some(&img)); }
        s.back = Some(b);
    }
}

/// `ui::GpuBegin(s, w, h, scale)` — prepare the GPU surface for drawing.
pub fn gpu_begin(s: &mut GpuSurface, w: i32, h: i32, scale_v: f32) -> Option<ID2D1DeviceContext> {
    if s.swap.is_none() {
        let d3d = ensure_d3d()?;
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(s.hwnd, &mut rc);
        }
        let factory: IDXGIFactory2 = unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()? };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: (rc.right.max(1)) as u32,
            Height: (rc.bottom.max(1)) as u32,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: BOOL(0),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };
        let swap: IDXGISwapChain1 = unsafe {
            let d3d_unknown: windows::core::IUnknown = d3d.cast().ok()?;
            factory.CreateSwapChainForComposition(&d3d_unknown, &desc, None).ok()?
        };
        let comp = comp()?;
        let target = unsafe { comp.CreateTargetForHwnd(s.hwnd, BOOL(1)) }.ok()?;
        let visual = unsafe { comp.CreateVisual() }.ok()?;
        let swap_unknown: windows::core::IUnknown = swap.cast().ok()?;
        let _ = unsafe { visual.SetContent(&swap_unknown) };
        let _ = unsafe { target.SetRoot(&visual) };
        let _ = unsafe { comp.Commit() };
        s.swap = Some(swap);
        s.target = Some(target);
        s.visual = Some(visual);
        s.w = w;
        s.h = h;
        bind_backbuffer(s);
    } else if s.w != w || s.h != h {
        gpu_resize(s, w, h);
    }
    let dc = gpu()?;
    unsafe {
        dc.SetDpi(96.0 * scale_v, 96.0 * scale_v);
        dc.BeginDraw();
    }
    Some(dc)
}

fn gpu_resize(s: &mut GpuSurface, w: i32, h: i32) {
    let Some(swap) = s.swap.as_ref() else { return };
    if let Some(dc) = gpu() {
        unsafe { dc.SetTarget(None); }
    }
    s.back = None;
    unsafe {
        let _ = swap.ResizeBuffers(2, w.max(1) as u32, h.max(1) as u32, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0));
    }
    s.w = w;
    s.h = h;
    bind_backbuffer(s);
}

/// `ui::GpuEnd(s)` — present the GPU surface.
pub fn gpu_end(s: &mut GpuSurface) {
    let Some(dc) = gpu() else { return };
    let _ = unsafe { dc.EndDraw(None, None) };
    if let Some(swap) = s.swap.as_ref() {
        let _ = unsafe { swap.Present(1, DXGI_PRESENT(0)) };
    }
}

/// `ui::GpuFree(s)` — release the GPU surface.
pub fn gpu_free(s: &mut GpuSurface) {
    s.back = None;
    s.visual = None;
    s.target = None;
    s.swap = None;
    s.w = 0;
    s.h = 0;
}

/// `ui::GpuSoltarEscondida(s)` — release the backbuffer while hidden.
pub fn gpu_soltar_escondida(s: &mut GpuSurface) {
    if let Some(dc) = gpu() {
        unsafe { dc.SetTarget(None); }
    }
    s.back = None;
}

/// `ui::GpuOffset(s, x, y)` — move the composition visual.
pub fn gpu_offset(s: &mut GpuSurface, x: f32, y: f32) {
    if let Some(v) = s.visual.as_ref() {
        let _ = unsafe { v.SetOffsetX2(x) };
        let _ = unsafe { v.SetOffsetY2(y) };
    }
}

/// `ui::GpuScale(s, scale, cx, cy)` — scale the composition visual about a centre.
/// `IDCompositionVisual` has no centre/scale setters in windows 0.58
/// (nor in the real DComp API); the scale lives on an
/// `IDCompositionScaleTransform` attached with `SetTransform`.
pub fn gpu_scale(s: &mut GpuSurface, scale_v: f32, cx: f32, cy: f32) {
    if let Some(v) = s.visual.as_ref() {
        if let Some(comp) = comp() {
            if let Ok(t) = unsafe { comp.CreateScaleTransform() } {
                let _ = unsafe { t.SetCenterX2(cx) };
                let _ = unsafe { t.SetCenterY2(cy) };
                let _ = unsafe { t.SetScaleX2(scale_v) };
                let _ = unsafe { t.SetScaleY2(scale_v) };
                let _ = unsafe { v.SetTransform(&t) };
            }
        }
    }
}

/// `ui::GpuMotion(s, scale, cx, cy, opacity)` — scale + fade the visual.
/// Scale via an `IDCompositionScaleTransform` (see `gpu_scale`); opacity
/// via `IDCompositionVisual3::SetOpacity` (the visual itself has no
/// opacity setter in windows 0.58).
pub fn gpu_motion(s: &mut GpuSurface, scale_v: f32, cx: f32, cy: f32, opacity: f32) {
    if let Some(v) = s.visual.as_ref() {
        if let Some(comp) = comp() {
            if let Ok(t) = unsafe { comp.CreateScaleTransform() } {
                let _ = unsafe { t.SetCenterX2(cx) };
                let _ = unsafe { t.SetCenterY2(cy) };
                let _ = unsafe { t.SetScaleX2(scale_v) };
                let _ = unsafe { t.SetScaleY2(scale_v) };
                let _ = unsafe { v.SetTransform(&t) };
            }
        }
        if let Ok(v3) = v.cast::<IDCompositionVisual3>() {
            let _ = unsafe { v3.SetOpacity2(opacity) };
        }
    }
}

/// `ui::GpuMotionAnim(s, cx, cy, escala, opac, passoMs)` — animated scale/fade.
///
/// Direct port of `ui::GpuMotionAnim` (`ui.cpp`): a cubic keyframe
/// animation per segment (`AddCubic(i*dt, v[i], (v[i+1]-v[i])/dt, 0, 0)`
/// + `End`), applied to a `IDCompositionScaleTransform` (centre
/// `cx, cy`) and to the effect group's opacity.
pub fn gpu_motion_anim(s: &mut GpuSurface, cx: f32, cy: f32, escala: &[f32], opac: &[f32], passo_ms: f32) {
    let Some(v) = s.visual.as_ref() else { return };
    let Some(comp) = comp() else { return };
    if escala.len() < 2 || opac.len() < 2 {
        return;
    }
    let dt = passo_ms.max(1.0) / 1000.0;
    let curve = |vals: &[f32]| -> Option<IDCompositionAnimation> {
        let anim = unsafe { comp.CreateAnimation().ok()? };
        unsafe {
            for i in 0..vals.len() - 1 {
                let _ = anim.AddCubic(
                    i as f64 * dt as f64,
                    vals[i],
                    (vals[i + 1] - vals[i]) / dt,
                    0.0,
                    0.0,
                );
            }
            let _ = anim.End((vals.len() - 1) as f64 * dt as f64, *vals.last().unwrap());
        }
        Some(anim)
    };
    if let Ok(st) = unsafe { comp.CreateScaleTransform() } {
        let _ = unsafe { st.SetCenterX2(cx) };
        let _ = unsafe { st.SetCenterY2(cy) };
        if let Some(a) = curve(escala) {
            let _ = unsafe { st.SetScaleX(&a) };
            let _ = unsafe { st.SetScaleY(&a) };
        }
        let _ = unsafe { v.SetTransform(&st) };
    }
    if let Ok(e) = unsafe { comp.CreateEffectGroup() } {
        if let Some(a) = curve(opac) {
            let _ = unsafe { e.SetOpacity(&a) };
        }
        let _ = unsafe { v.SetEffect(&e) };
    }
    if let Some(c) = comp_opt() {
        unsafe { let _ = c.Commit(); }
    }
}

/// The shared DComp device, if already created (no creation here, so a
/// failed `comp()` call does not re-trigger device creation).
fn comp_opt() -> Option<IDCompositionDevice> {
    DCOMP.get().map(|c| c.0.clone())
}

/// `ui::GpuSlide(s, fromX, fromY, toX, toY, ms)` — animated slide.
///
/// Direct port of `ui::GpuSlide` (`ui.cpp`): one cubic
/// (`AddCubic(0, a, 3d/T, -3d/T², d/T³)` + `End(T, b)`) per axis,
/// applied to the visual's offsets; falls back to the final offsets
/// when an animation cannot be built.
pub fn gpu_slide(s: &mut GpuSurface, from_x: f32, from_y: f32, to_x: f32, to_y: f32, ms: f32) {
    let Some(v) = s.visual.as_ref() else { return };
    let Some(comp) = comp() else { return };
    let t = ms.max(1.0) / 1000.0;
    let curve = |a: f32, b: f32| -> Option<IDCompositionAnimation> {
        let anim = unsafe { comp.CreateAnimation().ok()? };
        let d = b - a;
        unsafe {
            let _ = anim.AddCubic(0.0, a, 3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t));
            let _ = anim.End(t as f64, b);
        }
        Some(anim)
    };
    match curve(from_x, to_x) {
        Some(ax) => {
            let _ = unsafe { v.SetOffsetX(&ax) };
        }
        None => {
            let _ = unsafe { v.SetOffsetX2(to_x) };
        }
    }
    match curve(from_y, to_y) {
        Some(ay) => {
            let _ = unsafe { v.SetOffsetY(&ay) };
        }
        None => {
            let _ = unsafe { v.SetOffsetY2(to_y) };
        }
    }
    if let Some(c) = comp_opt() {
        unsafe { let _ = c.Commit(); }
    }
}

/// `ui::FrameClock(hwnd, msg, on)` — ~60 Hz timer posting `msg` to `hwnd`.
/// (The C++ implementation drives this from the DWM frame clock; a 16 ms
/// timer is the equivalent scheduling used here.)
pub fn frame_clock(hwnd: HWND, msg: u32, on: bool) {
    unsafe {
        if on {
            let _ = SetTimer(hwnd, msg as usize, 16, None);
        } else {
            let _ = KillTimer(hwnd, msg as usize);
        }
    }
}

/// `ui::FrameAck(hwnd, msg)` — acknowledge a frame tick (no-op: the timer
/// re-arms itself).
pub fn frame_ack(_hwnd: HWND, _msg: u32) {}

/// `ui::CompSurface(w, h, draw)` — off-screen composition surface drawn by `draw`.
pub fn comp_surface(w: i32, h: i32, draw: &dyn Fn(&ID2D1DeviceContext)) -> Option<IDCompositionSurface> {
    let comp = comp()?;
    let surf = unsafe { comp.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED) }.ok()?;
    let dc = gpu()?;
    unsafe {
        let surface: windows::core::IUnknown = surf.BeginDraw(None, std::ptr::null_mut()).ok()?;
        let dxgi_surf: IDXGISurface = surface.cast().ok()?;
        let mut props: D2D1_BITMAP_PROPERTIES1 = std::mem::zeroed();
        props.pixelFormat = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        if let Ok(bmp) = dc.CreateBitmapFromDxgiSurface(&dxgi_surf, Some(&props as *const D2D1_BITMAP_PROPERTIES1)) {
            let img: ID2D1Image = bmp.cast().ok()?;
            unsafe { dc.SetTarget(Some(&img)); }
            dc.BeginDraw();
            draw(&dc);
            let _ = dc.EndDraw(None, None);
            unsafe { dc.SetTarget(None); }
        }
        let _ = surf.EndDraw();
    }
    let _ = unsafe { comp.Commit() };
    Some(surf)
}

/// `ui::CompCurve(v, durSec)` — DComp animation from keyframe values.
pub fn comp_curve(v: &[f32], dur_sec: f32) -> Option<IDCompositionAnimation> {
    let comp = comp()?;
    let anim = unsafe { comp.CreateAnimation() }.ok()?;
    let n = v.len();
    if n == 0 {
        return Some(anim);
    }
    let step = if n > 1 { dur_sec as f64 / (n - 1) as f64 } else { dur_sec as f64 };
    unsafe {
        for i in 0..n.saturating_sub(1) {
            let _ = anim.AddCubic(i as f64 * step, v[i], v[i], v[i + 1], v[i + 1]);
        }
    }
    Some(anim)
}

/// `ui::Acrylic(h, tintABGR)` — acrylic blur behind a window.
///
/// Port of `ui::Acrylic` (`ui.cpp`): the undocumented
/// `SetWindowCompositionAttribute` is resolved at runtime from
/// `user32.dll` and called with an `ACCENT_POLICY` (`state = 4`,
/// `ACCENT_ENABLE_ACRYLICBLURBEHIND`) whose alpha is adjusted by
/// `backdrop::AdjustAlpha`.
pub fn acrylic(h: HWND, tint_abgr: u32) {
    #[repr(C)]
    struct AccentPolicy {
        state: i32,
        flags: i32,
        gradient: u32,
        anim: i32,
    }
    #[repr(C)]
    struct WcaData {
        attr: i32,
        data: *mut std::ffi::c_void,
        size: usize,
    }
    type SetWindowCompositionAttributeFn = unsafe extern "system" fn(HWND, *mut WcaData) -> BOOL;
    unsafe {
        let Ok(user32) = GetModuleHandleW(PCWSTR::from_raw(crate::wide("user32.dll").as_ptr())) else {
            return;
        };
        let Some(far) = GetProcAddress(user32, windows::core::PCSTR::from_raw(b"SetWindowCompositionAttribute\0".as_ptr())) else {
            return;
        };
        let f: SetWindowCompositionAttributeFn = std::mem::transmute(far);
        let a = crate::backdrop::adjust_alpha(((tint_abgr >> 24) & 0xFF) as f32 / 255.0);
        let tint = (tint_abgr & 0x00FF_FFFF)
            | (((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24);
        let mut ap = AccentPolicy { state: 4, flags: 0, gradient: tint, anim: 0 };
        let mut d = WcaData { attr: 19, data: &mut ap as *mut AccentPolicy as *mut std::ffi::c_void, size: std::mem::size_of::<AccentPolicy>() };
        let _ = f(h, &mut d);
    }
}

/// Accent colour table from `ui::Accent` / `ui::StyleIcon` (`ui.cpp`):
/// setting `destaque` → 0xRRGGBB (default azul `0x007AFF`).
fn accent_rgb() -> (f32, f32, f32) {
    let d = crate::shell::setting("destaque", "azul");
    let c: u32 = match d.as_str() {
        "roxo" => 0x953D96,
        "rosa" => 0xF74F9E,
        "vermelho" => 0xE0383E,
        "laranja" => 0xF7821B,
        "amarelo" => 0xFCB827,
        "verde" => 0x62BA46,
        "grafite" => 0x8C8C8C,
        "lavanda" => 0x98A8D9,
        _ => 0x007AFF,
    };
    (
        ((c >> 16) & 255) as f32 / 255.0,
        ((c >> 8) & 255) as f32 / 255.0,
        (c & 255) as f32 / 255.0,
    )
}

/// `ui::IconStyle()` — icon-pack style name.
///
/// Port of `ui::IconStyle` (`ui.cpp`): liquid glass off → `padrao`;
/// otherwise setting `estilo_icones` (default `padrao`), with
/// `escuro` falling back to `padrao` in light mode when
/// `estilo_escuro_auto` is on.
pub fn icon_style() -> String {
    if !crate::liquid::on() {
        return "padrao".to_string();
    }
    let st = crate::shell::setting("estilo_icones", "padrao");
    if st == "escuro" && crate::shell::setting("estilo_escuro_auto", "0") == "1" && !dark() {
        return "padrao".to_string();
    }
    st
}

/// `ui::IconStyleKey()` — settings key for the icon style.
///
/// Port of `ui::IconStyleKey` (`ui.cpp`): `padrao` alone, otherwise
/// `style/destaque/e` (dark) or `style/destaque/c` (light).
pub fn icon_style_key() -> String {
    let st = icon_style();
    if st == "padrao" {
        st
    } else {
        format!("{}/{}/{}", st, crate::shell::setting("destaque", "azul"), if dark() { "e" } else { "c" })
    }
}

/// `ui::Accent()` — system accent colour.
pub fn accent() -> D2D1_COLOR_F {
    let v = crate::shell::reg_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent",
        "AccentColorMenu",
    )
    .unwrap_or(0xFF0078D4);
    let b = ((v >> 16) & 0xFF) as f32 / 255.0;
    let g = ((v >> 8) & 0xFF) as f32 / 255.0;
    let r = (v & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

/// `ui::StyleIcon(w, h, bgra, style)` — restyle an icon's pixels.
///
/// Direct port of `ui::StyleIcon` + `GlassIcon` (`ui.cpp`): the
/// `transparente` / `tingido` styles run the glass pixel shader
/// (distance transform from the alpha edge, luminance / colour-distance
/// maps, dark and light branches); `escuro` darkens light
/// backgrounds; `padrao` leaves the pixels untouched. (The
/// `transparente` / `tingido` cases inside the per-pixel loop are
/// unreachable in the C++ too — those styles return via `GlassIcon`.)
pub fn style_icon(w: u32, h: u32, bgra: &mut [u8], style: &str) {
    if style == "padrao" || style.is_empty() || (bgra.len() as u64) < w as u64 * h as u64 * 4 {
        return;
    }
    let (tr, tg, tb) = accent_rgb();
    let dark = dark();
    if style == "transparente" || style == "tingido" {
        glass_icon(w, h, bgra, style == "tingido", tr, tg, tb, dark);
        return;
    }
    let w = w as usize;
    let h = h as usize;
    let mut light_bg = false;
    if style == "escuro" {
        let mut sum = 0.0f64;
        let mut n = 0i32;
        let at = |x: usize, y: usize, sum: &mut f64, n: &mut i32| {
            let q = &bgra[(y * w + x) * 4..(y * w + x) * 4 + 4];
            if q[3] < 200 {
                return;
            }
            *sum += (0.2126 * q[2] as f64 + 0.7152 * q[1] as f64 + 0.0722 * q[0] as f64) / q[3] as f64;
            *n += 1;
        };
        let m = (w * 12 / 100).max(2);
        let mut k = m;
        while k + m < w {
            at(k, m, &mut sum, &mut n);
            at(k, h - 1 - m, &mut sum, &mut n);
            k += 1;
        }
        let mut k = m;
        while k + m < h {
            at(m, k, &mut sum, &mut n);
            at(w - 1 - m, k, &mut sum, &mut n);
            k += 1;
        }
        light_bg = n > 0 && sum / n as f64 > 0.6;
    }
    for i in 0..w * h {
        let p = &mut bgra[i * 4..i * 4 + 4];
        let a = p[3] as f32 / 255.0;
        if a <= 0.0 {
            continue;
        }
        let b = p[0] as f32 / 255.0 / a;
        let g = p[1] as f32 / 255.0 / a;
        let r = p[2] as f32 / 255.0 / a;
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        let (mut nr, mut ng, mut nb, na) = (r, g, b, a);
        if style == "escuro" {
            if !light_bg {
                continue;
            }
            let bg = ((l - 0.62) / 0.3).clamp(0.0, 1.0) * (1.0 - sat / 0.3).clamp(0.0, 1.0);
            let d = 0.13 + 0.10 * (1.0 - l);
            nr = r + (d - r) * bg;
            ng = g + (d - g) * bg;
            nb = b + (d - b) * bg;
        }
        p[0] = (nb.clamp(0.0, 1.0) * na * 255.0).round() as u8;
        p[1] = (ng.clamp(0.0, 1.0) * na * 255.0).round() as u8;
        p[2] = (nr.clamp(0.0, 1.0) * na * 255.0).round() as u8;
        p[3] = (na * 255.0).round() as u8;
    }
}

/// `GlassIcon` (`ui.cpp`) — the liquid-glass pixel shader for icon
/// PNGs: averages the border colour, builds a distance transform from
/// the alpha edge (two chamfer passes), luminance / colour-distance
/// maps, then repaints every pixel (dark branch: near-black glass;
/// light branch: white glass with rim + shadow).
#[allow(clippy::too_many_arguments)]
fn glass_icon(w: u32, h: u32, px: &mut [u8], tinted: bool, tr: f32, tg: f32, tb: f32, dark: bool) {
    let w = w as usize;
    let h = h as usize;
    let n_px = w * h;
    let (mut sr, mut sg, mut sb) = (0.0f64, 0.0f64, 0.0f64);
    let mut n = 0i32;
    let at = |x: usize, y: usize, sr: &mut f64, sg: &mut f64, sb: &mut f64, n: &mut i32| {
        let q = &px[(y * w + x) * 4..(y * w + x) * 4 + 4];
        if q[3] < 200 {
            return;
        }
        let a = q[3] as f64 / 255.0;
        *sb += q[0] as f64 / 255.0 / a;
        *sg += q[1] as f64 / 255.0 / a;
        *sr += q[2] as f64 / 255.0 / a;
        *n += 1;
    };
    let m = (w * 14 / 100).max(2);
    let mut k = m;
    while k + m < w {
        at(k, m, &mut sr, &mut sg, &mut sb, &mut n);
        at(k, h - 1 - m, &mut sr, &mut sg, &mut sb, &mut n);
        k += 1;
    }
    let mut k = m;
    while k + m < h {
        at(m, k, &mut sr, &mut sg, &mut sb, &mut n);
        at(w - 1 - m, k, &mut sr, &mut sg, &mut sb, &mut n);
        k += 1;
    }
    let (br_, bg_, bb_) = if n > 0 { (sr / n as f64, sg / n as f64, sb / n as f64) } else { (1.0, 1.0, 1.0) };
    let bg_l = 0.2126 * br_ + 0.7152 * bg_ + 0.0722 * bb_;
    const INF: f32 = 1e9;
    let mut dist = vec![0.0f32; n_px];
    for i in 0..n_px {
        dist[i] = if px[i * 4 + 3] >= 128 { INF } else { 0.0 };
    }
    // Forward chamfer pass.
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut d = dist[i];
            if d == 0.0 {
                continue;
            }
            if x > 0 {
                d = d.min(dist[y * w + x - 1] + 1.0);
            }
            if y > 0 {
                d = d.min(dist[(y - 1) * w + x] + 1.0);
            }
            if x > 0 && y > 0 {
                d = d.min(dist[(y - 1) * w + x - 1] + 1.4142);
            }
            if x + 1 < w && y > 0 {
                d = d.min(dist[(y - 1) * w + x + 1] + 1.4142);
            }
            if x == 0 || y == 0 || x + 1 == w {
                d = d.min(1.0);
            }
            dist[i] = d;
        }
    }
    // Backward chamfer pass.
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut d = dist[i];
            if d == 0.0 {
                continue;
            }
            if x + 1 < w {
                d = d.min(dist[y * w + x + 1] + 1.0);
            }
            if y + 1 < h {
                d = d.min(dist[(y + 1) * w + x] + 1.0);
            }
            if x + 1 < w && y + 1 < h {
                d = d.min(dist[(y + 1) * w + x + 1] + 1.4142);
            }
            if x > 0 && y + 1 < h {
                d = d.min(dist[(y + 1) * w + x - 1] + 1.4142);
            }
            if y + 1 == h || x == 0 {
                d = d.min(1.0);
            }
            dist[i] = d;
        }
    }
    let s = w as f32 / 128.0;
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let body_a = if tinted { if dark { 0.30 } else { 0.36 } } else if dark { 0.10 } else { 0.16 };
    let (b_r, b_g, b_b) = if tinted { (tr, tg, tb) } else { (1.0, 1.0, 1.0) };
    let mut fm = vec![0.0f32; n_px];
    let mut lm = vec![0.0f32; n_px];
    for i in 0..n_px {
        let p = &px[i * 4..i * 4 + 4];
        let a = p[3] as f32 / 255.0;
        if a <= 0.004 {
            continue;
        }
        let b = p[0] as f32 / 255.0 / a;
        let g = p[1] as f32 / 255.0 / a;
        let r = p[2] as f32 / 255.0 / a;
        lm[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let dc = ((r - br_ as f32).powi(2) + (g - bg_ as f32).powi(2) + (b - bb_ as f32).powi(2)).sqrt();
        fm[i] = ((dc - 0.10) / 0.30).clamp(0.0, 1.0);
        if tinted && bg_l < 0.62 {
            fm[i] = fm[i].max(((lm[i] - 0.62) / 0.22).clamp(0.0, 1.0));
        }
    }
    if dark {
        for i in 0..n_px {
            let p = &mut px[i * 4..i * 4 + 4];
            let a = p[3] as f32 / 255.0;
            if a <= 0.004 {
                continue;
            }
            if dist[i] == 0.0 {
                let k = if a > 0.25 { a * 0.35 } else { 0.0 };
                let v = (k * 0.8 * 255.0).round() as u8;
                p[0] = v;
                p[1] = v;
                p[2] = v;
                p[3] = (k * 255.0).round() as u8;
                continue;
            }
            let (x, y) = (i % w, i / w);
            let yy = y as f32 / h as f32;
            let (l, f, d) = (lm[i], fm[i], dist[i]);
            let (mut o_r, mut o_g, mut o_b, mut oa) = (0.06f32, 0.06f32, 0.065f32, 0.24f32);
            if tinted {
                o_r = tr * 0.30;
                o_g = tg * 0.30;
                o_b = tb * 0.30;
                oa = 0.62;
            }
            let top = 0.015 * (1.0 - yy / 0.45).clamp(0.0, 1.0);
            o_r += (1.0 - o_r) * top;
            o_g += (1.0 - o_g) * top;
            o_b += (1.0 - o_b) * top;
            let grad = 0.93 - 0.27 * yy;
            let gv = (grad * (0.58 + 0.48 * l)).clamp(0.30, 0.97);
            let (mut g_r, mut g_g, mut g_b) = (gv, gv, (gv + 0.01).min(1.0));
            if tinted {
                g_r = gv * (0.62 + 0.38 * tr);
                g_g = gv * (0.62 + 0.38 * tg);
                g_b = gv * (0.62 + 0.38 * tb);
            }
            o_r += (g_r - o_r) * f;
            o_g += (g_g - o_g) * f;
            o_b += (g_b - o_b) * f;
            oa += (0.96 - oa) * f;
            let (mut nx, mut ny) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let nl = (nx * nx + ny * ny).sqrt();
            if nl > 0.0 {
                nx /= nl;
                ny /= nl;
            }
            let key = (-(nx + ny) * 0.70711).max(0.0);
            let mut rim = if d <= 1.2 * s { 0.22 + 0.22 * key } else { 0.0 };
            rim += (-((d - 1.0).max(0.0)) / (1.0 * s)).exp() * 0.10 * key;
            rim = rim.clamp(0.0, 0.5);
            o_r += (0.85 - o_r) * rim;
            o_g += (0.85 - o_g) * rim;
            o_b += (0.87 - o_b) * rim;
            oa += (1.0 - oa) * rim * 0.6;
            oa = oa.clamp(0.0, 1.0) * a;
            p[0] = (o_b.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
            p[1] = (o_g.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
            p[2] = (o_r.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
            p[3] = (oa * 255.0).round() as u8;
        }
        return;
    }
    // Light branch.
    let sh = (2.0f32 * s).round() as i32;
    let sh = sh.max(1) as usize;
    for i in 0..n_px {
        let p = &mut px[i * 4..i * 4 + 4];
        let a = p[3] as f32 / 255.0;
        if a <= 0.004 {
            continue;
        }
        if dist[i] == 0.0 {
            let k = if a > 0.25 { a * 0.6 } else { 0.0 };
            let v = (k * 255.0).round() as u8;
            p[0] = v;
            p[1] = v;
            p[2] = v;
            p[3] = v;
            continue;
        }
        let (l, f) = (lm[i], fm[i]);
        let (x, y) = (i % w, i / w);
        let shadow = if y >= sh { fm[i - sh * w] * (1.0 - f) } else { 0.0 };
        let d = dist[i];
        let (mut nx, mut ny) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
        let nl = (nx * nx + ny * ny).sqrt();
        if nl > 0.0 {
            nx /= nl;
            ny /= nl;
        }
        let key = (-(nx + ny) * 0.70711).max(0.0);
        let fill = ((nx + ny) * 0.70711).max(0.0) * 0.5;
        let edge = (-((d - 1.0).max(0.0)) / (2.2 * s)).exp();
        let rim = ((if d <= 1.3 * s { 0.70 } else { 0.0 }) + edge * (0.30 + 0.70 * (key + fill).powf(1.5))).clamp(0.0, 1.0);
        let yy = y as f32 / h as f32;
        let top = 0.16 * (1.0 - yy / 0.55).clamp(0.0, 1.0);
        let mut oa = body_a + top;
        let (mut o_r, mut o_g, mut o_b) = (b_r, b_g, b_b);
        o_r *= 1.0 - 0.55 * shadow;
        o_g *= 1.0 - 0.55 * shadow;
        o_b *= 1.0 - 0.55 * shadow;
        oa += 0.16 * shadow;
        let gv = (0.92 + 0.16 * (l - 0.5)).clamp(0.0, 1.0);
        let ga = if tinted { 1.0 } else if dark { 0.92 } else { 0.96 };
        o_r += (gv - o_r) * f;
        o_g += (gv - o_g) * f;
        o_b += (gv - o_b) * f;
        oa += (ga - oa) * f;
        o_r += (1.0 - o_r) * rim;
        o_g += (1.0 - o_g) * rim;
        o_b += (1.0 - o_b) * rim;
        oa += (1.0 - oa) * rim * 0.9;
        oa = oa.clamp(0.0, 1.0) * a;
        p[0] = (o_b.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
        p[1] = (o_g.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
        p[2] = (o_r.clamp(0.0, 1.0) * oa * 255.0).round() as u8;
        p[3] = (oa * 255.0).round() as u8;
    }
}

// ---- image helpers ---------------------------------------------------------

fn wic_factory() -> Option<IWICImagingFactory> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

/// Load a PNG (or any WIC-decodable image) as 32bpp premultiplied BGRA pixels.
pub fn load_png_pixels(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    let f = wic_factory()?;
    let w = wide(path);
    unsafe {
        let dec = f
            .CreateDecoderFromFilename(PCWSTR::from_raw(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = f.CreateFormatConverter().ok()?;
        cv.Initialize(
            &fr,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut wpx = 0u32;
        let mut hpx = 0u32;
        cv.GetSize(&mut wpx, &mut hpx).ok()?;
        let mut px = vec![0u8; (wpx as usize) * (hpx as usize) * 4];
        cv.CopyPixels(std::ptr::null(), wpx * 4, &mut px).ok()?;
        Some((wpx, hpx, px))
    }
}

/// `ui::LoadPng(path, w, h, bgra)`.
pub fn load_png(path: &str, w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>) -> bool {
    match load_png_pixels(path) {
        Some((pw, ph, px)) => {
            *w = pw;
            *h = ph;
            *bgra = px;
            true
        }
        None => false,
    }
}

/// `ui::LoadPhoto(path, maxSide, w, h, bgra)` — load and downscale a photo.
pub fn load_photo(path: &str, max_side: u32, w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>) -> bool {
    if !load_png(path, w, h, bgra) {
        return false;
    }
    downscale(w, h, bgra, max_side);
    true
}

/// `ui::TrimToSquare(w, h, bgra)` — centre-crop to a square.
pub fn trim_to_square(w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>) {
    let side = (*w).min(*h);
    if side == 0 || (side == *w && side == *h) {
        return;
    }
    let x0 = (*w - side) / 2;
    let y0 = (*h - side) / 2;
    let mut out = vec![0u8; (side as usize) * (side as usize) * 4];
    for y in 0..side {
        let src = (((y0 + y) * *w + x0) * 4) as usize;
        let dst = ((y * side) * 4) as usize;
        out[dst..dst + (side as usize) * 4].copy_from_slice(&bgra[src..src + (side as usize) * 4]);
    }
    *w = side;
    *h = side;
    *bgra = out;
}

/// `ui::Downscale(w, h, bgra, maxSide)` — box-average downscale.
pub fn downscale(w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>, max_side: u32) {
    let m = (*w).max(*h);
    if m <= max_side || m == 0 {
        return;
    }
    let nw = ((*w as u64 * max_side as u64) / m as u64).max(1) as u32;
    let nh = ((*h as u64 * max_side as u64) / m as u64).max(1) as u32;
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    for y in 0..nh {
        for x in 0..nw {
            let sx = (x as u64 * *w as u64 / nw as u64) as usize;
            let sy = (y as u64 * *h as u64 / nh as u64) as usize;
            let src = (sy * *w as usize + sx) * 4;
            let dst = ((y * nw + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&bgra[src..src + 4]);
        }
    }
    *w = nw;
    *h = nh;
    *bgra = out;
}

fn shell_pixels(parsing_name: &str, px: i32, icon_only: bool) -> Option<(u32, u32, Vec<u8>)> {
    let w = wide(parsing_name);
    unsafe {
        let f: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR::from_raw(w.as_ptr()), None).ok()?;
        let flags = SIIGBF_RESIZETOFIT | if icon_only { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY };
        let hb = f.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
        let mut bm = BITMAP::default();
        if windows::Win32::Graphics::Gdi::GetObjectW(HGDIOBJ(hb.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut std::ffi::c_void)) == 0 {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(HGDIOBJ(hb.0));
            return None;
        }
        let wpx = bm.bmWidth as u32;
        let hpx = bm.bmHeight.unsigned_abs();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wpx as i32,
                biHeight: -(hpx as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; (wpx as usize) * (hpx as usize) * 4];
        let screen = GetDC(HWND::default());
        windows::Win32::Graphics::Gdi::GetDIBits(screen, hb, 0, hpx, Some(out.as_mut_ptr() as *mut std::ffi::c_void), &mut bi, DIB_RGB_COLORS);
        let _ = ReleaseDC(HWND::default(), screen);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(HGDIOBJ(hb.0));
        let mut any_alpha = false;
        for i in (3..out.len()).step_by(4) {
            if out[i] != 0 {
                any_alpha = true;
                break;
            }
        }
        if !any_alpha {
            for i in (3..out.len()).step_by(4) {
                out[i] = 255;
            }
        }
        Some((wpx, hpx, out))
    }
}

/// `ui::ShellImage(parsingName, px, w, h, bgra, iconOnly)`.
pub fn shell_image(parsing_name: &str, px: i32, w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>, icon_only: bool) -> bool {
    match shell_pixels(parsing_name, px, icon_only) {
        Some((pw, ph, p)) => {
            *w = pw;
            *h = ph;
            *bgra = p;
            true
        }
        None => false,
    }
}

/// `ui::ShellImageId(idList, px, w, h, bgra)` — image for a shell ID list.
pub fn shell_image_id(id_list: &[u8], px: i32, w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>) -> bool {
    if id_list.is_empty() {
        return false;
    }
    unsafe {
        let pidl = id_list.as_ptr() as *const windows::Win32::UI::Shell::Common::ITEMIDLIST;
        let f: Result<IShellItemImageFactory, _> = SHCreateItemFromIDList(pidl);
        let Ok(f) = f else { return false };
        let flags = SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY;
        let Ok(hb) = f.GetImage(SIZE { cx: px, cy: px }, flags) else { return false };
        let mut bm = BITMAP::default();
        if windows::Win32::Graphics::Gdi::GetObjectW(HGDIOBJ(hb.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut std::ffi::c_void)) == 0 {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(HGDIOBJ(hb.0));
            return false;
        }
        let wpx = bm.bmWidth as u32;
        let hpx = bm.bmHeight.unsigned_abs();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wpx as i32,
                biHeight: -(hpx as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut out = vec![0u8; (wpx as usize) * (hpx as usize) * 4];
        let screen = GetDC(HWND::default());
        windows::Win32::Graphics::Gdi::GetDIBits(screen, hb, 0, hpx, Some(out.as_mut_ptr() as *mut std::ffi::c_void), &mut bi, DIB_RGB_COLORS);
        let _ = ReleaseDC(HWND::default(), screen);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(HGDIOBJ(hb.0));
        *w = wpx;
        *h = hpx;
        *bgra = out;
        true
    }
}

/// `ui::FileImage(path, px, w, h, bgra)` — thumbnail for a file path.
pub fn file_image(path: &str, px: i32, w: &mut u32, h: &mut u32, bgra: &mut Vec<u8>) -> bool {
    shell_image(path, px, w, h, bgra, false)
}

/// `ui::PackIcon(name)` — path of a packed icon.
///
/// Port of `ui::PackIcon` (`ui.cpp`): root = parent of the shell dir
/// + `\icones`; tried in order — `leopard\`, `extra\`,
/// `goldengate\` (Golden theme), `tahoe\` (liquid glass), then the
/// `icones` setting (default `sequoia\`); `""` when nothing exists.
pub fn pack_icon(name: &str) -> String {
    let dir = crate::shell::dir();
    let root = match dir.rfind('\\') {
        Some(i) => format!("{}\\icones", &dir[..i]),
        None => format!("{dir}\\icones"),
    };
    let exists = |p: &str| -> bool {
        let w = crate::wide(p);
        unsafe { GetFileAttributesW(PCWSTR::from_raw(w.as_ptr())) != INVALID_FILE_ATTRIBUTES }
    };
    if crate::liquid::leopard() {
        let g = format!("{root}\\leopard\\{name}.png");
        if exists(&g) {
            return g;
        }
    }
    let extra = format!("{root}\\extra\\{name}.png");
    if exists(&extra) {
        return extra;
    }
    if crate::liquid::golden() {
        let g = format!("{root}\\goldengate\\{name}.png");
        if exists(&g) {
            return g;
        }
    }
    if crate::liquid::on() {
        let t = format!("{root}\\tahoe\\{name}.png");
        if exists(&t) {
            return t;
        }
    }
    let mut dir = crate::shell::setting("icones", "");
    if dir.is_empty() {
        dir = format!("{root}\\sequoia");
    }
    let p = format!("{dir}\\{name}.png");
    if exists(&p) {
        p
    } else {
        String::new()
    }
}

/// `ui::DrawFolder(rt, box, glyph)` — Direct2D folder glyph.
///
/// Direct port of `ui::DrawFolder` (`ui.cpp`): tab + body in blue,
/// a vertical gradient front, a top highlight line and the centred
/// icon-font glyph.
pub fn draw_folder(rt: &ID2D1RenderTarget, bx: D2D_RECT_F, glyph: char) {
    let s = bx.right - bx.left;
    let (x0, y0) = (bx.left, bx.top);
    let r = |a: f32, b: f32, c: f32, d: f32| D2D_RECT_F { left: x0 + a * s, top: y0 + b * s, right: x0 + c * s, bottom: y0 + d * s };
    let rad = 0.06 * s;
    unsafe {
        let Ok(br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.06, g: 0.49, b: 0.78, a: 1.0 }, None) else {
            return;
        };
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(0.03, 0.08, 0.38, 0.20), radiusX: 0.035 * s, radiusY: 0.035 * s }, &br);
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(0.03, 0.13, 0.97, 0.90), radiusX: rad, radiusY: rad }, &br);
        let front = r(0.03, 0.19, 0.97, 0.90);
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 0.32, g: 0.78, b: 0.98, a: 1.0 } },
            D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 0.14, g: 0.63, b: 0.87, a: 1.0 } },
        ];
        if let Ok(sc) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: front.top },
                endPoint: D2D_POINT_2F { x: 0.0, y: front.bottom },
            };
            if let Ok(lg) = rt.CreateLinearGradientBrush(&props, None, &sc) {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: front, radiusX: rad, radiusY: rad }, &lg);
            }
        }
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.28 });
        let _ = rt.DrawLine(
            D2D_POINT_2F { x: front.left + rad, y: front.top + 0.6 },
            D2D_POINT_2F { x: front.right - rad, y: front.top + 0.6 },
            &br,
            1.0,
            None,
        );
        if glyph != '\0' {
            if let Some(tf) = format((0.40 * s).round(), DWRITE_FONT_WEIGHT_NORMAL, true, DWRITE_TEXT_ALIGNMENT_CENTER) {
                let er = r(0.03, 0.25, 0.97, 0.86);
                br.SetColor(&D2D1_COLOR_F { r: 0.05, g: 0.42, b: 0.72, a: 0.9 });
                let mut buf = [0u16; 2];
                let units = glyph.encode_utf16(&mut buf);
                let _ = rt.DrawText(units, &tf, &er, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    }
}

/// `ui::DrawTrash(rt, box, full)` — Direct2D trash glyph.
///
/// Direct port of `ui::DrawTrash` (`ui.cpp`): a tapered can built
/// from a path geometry, slats, a rim bar, and (when `full`) two
/// crumpled-paper ellipses on top.
pub fn draw_trash(rt: &ID2D1RenderTarget, bx: D2D_RECT_F, full: bool) {
    let s = bx.right - bx.left;
    let cx = (bx.left + bx.right) / 2.0;
    let top = bx.top + 0.14 * s;
    let bottom = bx.bottom - 0.04 * s;
    let wt = 0.62 * s;
    let wb = 0.50 * s;
    unsafe {
        let Ok(factory) = rt.GetFactory() else { return };
        let Ok(g) = factory.CreatePathGeometry() else { return };
        let Ok(sk) = g.Open() else { return };
        sk.BeginFigure(D2D_POINT_2F { x: cx - wt / 2.0, y: top }, D2D1_FIGURE_BEGIN_FILLED);
        sk.AddLine(D2D_POINT_2F { x: cx + wt / 2.0, y: top });
        sk.AddLine(D2D_POINT_2F { x: cx + wb / 2.0, y: bottom });
        sk.AddLine(D2D_POINT_2F { x: cx - wb / 2.0, y: bottom });
        sk.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = sk.Close();
        let Ok(geo) = g.cast::<windows::Win32::Graphics::Direct2D::ID2D1Geometry>() else { return };
        let Ok(br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.86, g: 0.88, b: 0.90, a: 0.55 }, None) else {
            return;
        };
        if full {
            br.SetColor(&D2D1_COLOR_F { r: 0.97, g: 0.97, b: 0.96, a: 1.0 });
            rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx - 0.10 * s, y: top + 0.02 * s }, radiusX: 0.15 * s, radiusY: 0.10 * s }, &br);
            br.SetColor(&D2D1_COLOR_F { r: 0.90, g: 0.92, b: 0.95, a: 1.0 });
            rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx + 0.10 * s, y: top + 0.04 * s }, radiusX: 0.14 * s, radiusY: 0.09 * s }, &br);
            br.SetColor(&D2D1_COLOR_F { r: 0.86, g: 0.88, b: 0.90, a: 0.55 });
        }
        let _ = rt.FillGeometry(&geo, &br, None);
        br.SetColor(&D2D1_COLOR_F { r: 0.55, g: 0.58, b: 0.62, a: 0.85 });
        for k in 1..7 {
            let t = k as f32 / 7.0;
            let _ = rt.DrawLine(
                D2D_POINT_2F { x: cx - wt / 2.0 + wt * t, y: top + 0.06 * s },
                D2D_POINT_2F { x: cx - wb / 2.0 + wb * t, y: bottom - 0.02 * s },
                &br,
                (0.8f32).max(0.012 * s),
                None,
            );
        }
        let _ = rt.DrawGeometry(&geo, &br, (1.0f32).max(0.02 * s), None);
        br.SetColor(&D2D1_COLOR_F { r: 0.78, g: 0.80, b: 0.83, a: 1.0 });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: cx - wt / 2.0 - 0.03 * s, top: top - 0.035 * s, right: cx + wt / 2.0 + 0.03 * s, bottom: top + 0.035 * s },
                radiusX: 0.03 * s,
                radiusY: 0.03 * s,
            },
            &br,
        );
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::from_wide as _unused;
