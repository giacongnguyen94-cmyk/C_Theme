//! Port of `src/finder/gfx.cpp` (`gfx` namespace in `finder.h`).
//!
//! The graphics stack: D3D11 device (hardware → WARP fallback),
//! D2D factory/device/context, DirectWrite factory, swap chain for
//! composition and the DComp target.

use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, D2D1_BITMAP_PROPERTIES,
    D2D1_BITMAP_PROPERTIES1, D2D1_BITMAP_OPTIONS_NONE, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_BITMAP_OPTIONS_TARGET,
};
// In windows 0.58 the `D2D1_*` Common types live in
// `Direct2D::Common` (`D2D1_PIXEL_FORMAT` / `D2D1_ALPHA_MODE_*` keep
// their names; `D2D1_SIZE_U` is `D2D_SIZE_U` there).
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U as D2D1_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISwapChain1, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
// In windows 0.58 the DXGI format/sample-desc/alpha-mode types live
// in `Dxgi::Common`.
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::core::Interface;

struct Gfx {
    d3d: Option<ID3D11Device>,
    d2d_device: Option<ID2D1Device>,
    dc: Option<ID2D1DeviceContext>,
    dw: Option<IDWriteFactory>,
    comp: Option<IDCompositionDevice>,
    swap: Option<IDXGISwapChain1>,
    target: Option<IDCompositionTarget>,
    visual: Option<IDCompositionVisual>,
    w: u32,
    h: u32,
}

impl Default for Gfx {
    fn default() -> Self {
        Self {
            d3d: None,
            d2d_device: None,
            dc: None,
            dw: None,
            comp: None,
            swap: None,
            target: None,
            visual: None,
            w: 0,
            h: 0,
        }
    }
}

static GFX: OnceLock<crate::Shared<Mutex<Gfx>>> = OnceLock::new();

fn gfx() -> &'static Mutex<Gfx> {
    GFX.get_or_init(|| crate::Shared(Mutex::new(Gfx::default())))
}

/// `gfx::dw()` — the shared DirectWrite factory (used by `textfield`).
pub fn dw() -> Option<IDWriteFactory> {
    gfx().lock().unwrap().dw.clone()
}

/// `gfx::d2d_device()` — the shared D2D device (used by `tahoe`).
pub fn d2d_device() -> Option<ID2D1Device> {
    gfx().lock().unwrap().d2d_device.clone()
}

/// `gfx::dc()` — the shared D2D device context.
pub fn dc() -> Option<ID2D1DeviceContext> {
    gfx().lock().unwrap().dc.clone()
}

fn create_d3d() -> Option<ID3D11Device> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    let levels = [D3D_FEATURE_LEVEL_11_0];
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut device: Option<ID3D11Device> = None;
        let r = unsafe {
            D3D11CreateDevice(
                None,
                driver,
                windows::Win32::Foundation::HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        if r.is_ok() {
            if let Some(d) = device {
                return Some(d);
            }
        }
    }
    None
}

/// `gfx::Init(hwnd)` — create the graphics stack for `hwnd`.
pub fn init(hwnd: HWND) -> bool {
    let Some(d3d) = create_d3d() else {
        return false;
    };
    let Ok(dxgi_device) = d3d.cast::<IDXGIDevice>() else {
        return false;
    };
    let Ok(factory) = (unsafe { D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }) else {
        return false;
    };
    let Ok(d2d_device) = (unsafe { factory.CreateDevice(&dxgi_device) }) else {
        return false;
    };
    let Ok(dc) = (unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE) }) else {
        return false;
    };
    let Ok(dw) = (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }) else {
        return false;
    };
    let Ok(comp) = (unsafe { DCompositionCreateDevice::<_, IDCompositionDevice>(&dxgi_device) }) else {
        return false;
    };
    let Ok(adapter) = (unsafe { dxgi_device.GetAdapter() }) else {
        return false;
    };
    let Ok(dxgi_factory) = (unsafe { adapter.GetParent::<IDXGIFactory2>() }) else {
        return false;
    };
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut r) };
    let w = (r.right - r.left).max(1) as u32;
    let h = (r.bottom - r.top).max(1) as u32;
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: w,
        Height: h,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        Stereo: false.into(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
        Flags: 0,
    };
    let Ok(d3d_iunk) = d3d.cast::<windows::core::IUnknown>() else {
        return false;
    };
    let Ok(swap) = (unsafe { dxgi_factory.CreateSwapChainForComposition(&d3d_iunk, &desc, None) }) else {
        return false;
    };
    let Ok(target) = (unsafe { comp.CreateTargetForHwnd(hwnd, true) }) else {
        return false;
    };
    let Ok(visual) = (unsafe { comp.CreateVisual() }) else {
        return false;
    };
    if let Ok(swap_iunk) = swap.cast::<windows::core::IUnknown>() {
        let _ = unsafe { visual.SetContent(&swap_iunk) };
    }
    let _ = unsafe { target.SetRoot(Some(&visual)) };
    let _ = unsafe { comp.Commit() };
    let mut g = gfx().lock().unwrap();
    g.d3d = Some(d3d);
    g.d2d_device = Some(d2d_device);
    g.dc = Some(dc);
    g.dw = Some(dw);
    g.comp = Some(comp);
    g.swap = Some(swap);
    g.target = Some(target);
    g.visual = Some(visual);
    g.w = w;
    g.h = h;
    true
}

/// `gfx::Resize(w, h)` — resize the swap chain.
pub fn resize(w: u32, h: u32) {
    let mut g = gfx().lock().unwrap();
    if w == 0 || h == 0 {
        return;
    }
    if let Some(swap) = g.swap.as_ref() {
        let _ = unsafe {
            swap.ResizeBuffers(
                0,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG(0),
            )
        };
    }
    g.w = w;
    g.h = h;
}

/// `gfx::Begin(dpi)` — begin a frame; returns the device context.
pub fn begin(dpi: f32) -> Option<ID2D1DeviceContext> {
    let g = gfx().lock().unwrap();
    let dc = g.dc.clone()?;
    let swap = g.swap.clone()?;
    let Ok(surface) = (unsafe { swap.GetBuffer::<windows::Win32::Graphics::Dxgi::IDXGISurface>(0) }) else {
        return None;
    };
    let bitmap = unsafe {
        // `CreateBitmapFromDxgiSurface` takes `*const
        // D2D1_BITMAP_PROPERTIES1` and returns `ID2D1Bitmap1` in 0.58.
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        dc.CreateBitmapFromDxgiSurface(&surface, Some(&props as *const D2D1_BITMAP_PROPERTIES1)).ok()?
    };
    unsafe {
        let img = bitmap.cast::<windows::Win32::Graphics::Direct2D::ID2D1Image>().ok();
        dc.SetTarget(img.as_ref());
        dc.SetDpi(dpi, dpi);
        dc.BeginDraw();
    }
    Some(dc)
}

/// `gfx::End(ms)` — end the frame and present; `ms` receives the
/// frame time in milliseconds.
pub fn end(ms: Option<&mut f64>) {
    let start = std::time::Instant::now();
    let (dc, swap) = {
        let g = gfx().lock().unwrap();
        (g.dc.clone(), g.swap.clone())
    };
    if let Some(dc) = dc {
        unsafe {
            let _ = dc.EndDraw(None, None);
        }
    }
    if let Some(swap) = swap {
        let _ = unsafe { swap.Present(1, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)) };
    }
    if let Some(ms) = ms {
        *ms = start.elapsed().as_secs_f64() * 1000.0;
    }
}

/// `gfx::CreateBitmapBGRA(w, h, pixels, stride)` — a D2D bitmap from
/// BGRA pixels.
pub fn create_bitmap_bgra(w: u32, h: u32, pixels: &[u8], stride: u32) -> Option<ID2D1Bitmap> {
    let dc = dc()?;
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        // `ID2D1DeviceContext::CreateBitmap` is the `BITMAP_PROPERTIES1`
        // / `ID2D1Bitmap1` variant in 0.58; the plain `D2D1_BITMAP_PROPERTIES`
        // version lives on `ID2D1RenderTarget`.
        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::CreateBitmap(
            &dc,
            D2D1_SIZE_U { width: w, height: h },
            Some(pixels.as_ptr() as *const core::ffi::c_void),
            stride,
            &props,
        )
        .ok()
    }
}

/// `gfx::Device()` — the D3D device as `IUnknown`.
pub fn device() -> Option<windows::core::IUnknown> {
    let g = gfx().lock().unwrap();
    g.d3d.as_ref().map(|d| d.cast::<windows::core::IUnknown>().ok()).flatten()
}

/// `gfx::BitmapFromTexture(texture)` — a D2D bitmap from a D3D11
/// texture.
pub fn bitmap_from_texture(texture: &windows::core::IUnknown) -> Option<ID2D1Bitmap> {
    let dc = dc()?;
    let surface = texture.cast::<windows::Win32::Graphics::Dxgi::IDXGISurface>().ok()?;
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe {
        dc.CreateBitmapFromDxgiSurface(&surface, Some(&props as *const D2D1_BITMAP_PROPERTIES1))
            .ok()?
            .cast::<ID2D1Bitmap>()
            .ok()
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE as _UnusedDriver;
pub use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL as _UnusedLevel;
pub use windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_FLAG as _UnusedFlag;
pub use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_TARGET as _UnusedTarget;
