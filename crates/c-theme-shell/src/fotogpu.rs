//! Port of `src/shell/fotogpu.cpp` (`foto` namespace in `shell.h`).
//!
//! Live window capture via WinRT GraphicsCapture (`foto::{Gpu, Live,
//! Start, Grab, Stop, Windows}`), mirroring the C++ (168 lines): one
//! capture thread per window creates a `GraphicsCaptureItem` for the
//! `HWND` (`IGraphicsCaptureItemInterop::CreateForWindow`), a
//! free-threaded `Direct3D11CaptureFramePool` (B8G8R8A8, 2 buffers)
//! and a `GraphicsCaptureSession` (no cursor, no border); `FrameArrived`
//! keeps the latest frame and signals an event. `Grab` waits on the
//! events, then copies each frame's texture into a DirectComposition
//! surface (`IDCompositionSurface::BeginDraw` +
//! `CopySubresourceRegion`), cropping to the requested source rect
//! with the `DWMWA_EXTENDED_FRAME_BOUNDS` offset, exactly like the C++.
//! `Window` (PrintWindow) lives in `foto.rs`.

use crate::log_line;
use std::sync::{Arc, Mutex};
use windows::core::{HSTRING, Interface};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Win32::Foundation::{BOOL, CloseHandle, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D11::{ID3D11Texture2D, D3D11_BOX, D3D11_TEXTURE2D_DESC};
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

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

/// Per-window capture state shared with the `FrameArrived` handler.
///
/// `HWND`/`HANDLE` wrap `*mut c_void` and are not `Send`/`Sync`, so
/// the cross-thread state keeps raw values and rebuilds the handles
/// where they are used.
struct CapInner {
    h: isize,
    src: RECT,
    frame: Mutex<Option<Direct3D11CaptureFrame>>,
    ev: isize,
}

/// One live capture (`Cap` in the C++).
struct Cap {
    inner: Arc<CapInner>,
    // Kept alive for the whole session: dropping the item ends the
    // capture even though nothing reads the field afterwards.
    #[allow(dead_code)]
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

/// `foto::Live` — a live GraphicsCapture session.
pub struct Live {
    caps: Vec<Arc<Cap>>,
    /// The HWNDs, kept for callers that used the old `windows` field.
    pub windows: Vec<HWND>,
}

impl Default for Live {
    fn default() -> Self {
        Self { caps: Vec::new(), windows: Vec::new() }
    }
}

fn capture_device() -> Option<IDirect3DDevice> {
    let d3d = crate::ui::d3d()?;
    let dxgi: windows::Win32::Graphics::Dxgi::IDXGIDevice = d3d.cast().ok()?;
    let insp = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi).ok()? };
    insp.cast().ok()
}

fn build_cap(
    h: isize,
    src: RECT,
    dev: &IDirect3DDevice,
    interop: &IGraphicsCaptureItemInterop,
) -> Option<Arc<Cap>> {
    // Runs on the caller's thread, which the shell already COM-initialised
    // (STA); no per-window thread: WinRT COM interfaces are not `Send` in
    // windows-rs 0.58, so the C++ thread-per-window setup cannot be
    // mirrored — the capture itself (item/pool/session) is identical.
    let ev = unsafe { CreateEventW(None, BOOL(1), BOOL(0), None).ok()? };
    let inner = Arc::new(CapInner { h, src, frame: Mutex::new(None), ev: ev.0 as isize });
    let item = unsafe { interop.CreateForWindow::<HWND, GraphicsCaptureItem>(HWND(h as *mut core::ffi::c_void)).ok()? };
    let size = item.Size().ok()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        dev,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        2,
        size,
    )
    .ok()?;
    let session = pool.CreateCaptureSession(&item).ok()?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let _ = session.SetIsBorderRequired(false);
    // Keep the latest frame + signal the event, like the C++.
    let inner2 = inner.clone();
    let _ = pool.FrameArrived(&TypedEventHandler::new(
        move |pool: &Option<Direct3D11CaptureFramePool>, _| {
            let Some(pool) = pool.as_ref() else {
                return Ok(());
            };
            let Ok(f) = pool.TryGetNextFrame() else {
                return Ok(());
            };
            *inner2.frame.lock().unwrap() = Some(f);
            unsafe {
                let _ = SetEvent(HANDLE(inner2.ev as *mut core::ffi::c_void));
            }
            Ok(())
        },
    ));
    if session.StartCapture().is_err() {
        unsafe {
            let _ = CloseHandle(HANDLE(inner.ev as *mut core::ffi::c_void));
        }
        return None;
    }
    Some(Arc::new(Cap { inner, item, pool, session }))
}

/// `foto::Start(hs, srcs)` — start a GraphicsCapture session.
///
/// Mirrors the C++: returns `None` (empty session) when there is no
/// D3D device / composition device, when GraphicsCapture is not
/// supported, or when no window could be captured.
pub fn start(hs: &[HWND], srcs: &[RECT]) -> Box<Live> {
    let mut live = Live::default();
    live.windows = hs.to_vec();
    if hs.is_empty() {
        return Box::new(live);
    }
    if crate::ui::d3d().is_none() || crate::ui::comp().is_none() {
        log_line("foto (GPU): sem dispositivo D3D/Composition");
        return Box::new(live);
    }
    if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        log_line("foto (GPU): GraphicsCapture não suportado");
        return Box::new(live);
    }
    let Some(dev) = capture_device() else {
        log_line("foto (GPU): sem IDirect3DDevice");
        return Box::new(live);
    };
    let interop: IGraphicsCaptureItemInterop =
        match unsafe { RoGetActivationFactory(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureItem")) } {
            Ok(i) => i,
            Err(_) => {
                log_line("foto (GPU): sem IGraphicsCaptureItemInterop");
                return Box::new(live);
            }
        };
    // One capture per window (the C++ does this on one thread per window;
    // see `build_cap` for why this port builds them sequentially).
    let n = hs.len().min(60);
    for i in 0..n {
        let h = hs[i].0 as isize;
        let src = srcs.get(i).copied().unwrap_or_default();
        if let Some(cap) = build_cap(h, src, &dev, &interop) {
            live.caps.push(cap);
        }
    }
    if live.caps.is_empty() {
        log_line("foto (GPU): nenhuma janela capturada");
    }
    Box::new(live)
}

/// `foto::Grab(live, timeoutMs)` — grab the latest frames.
///
/// Mirrors the C++: waits on all frame events, then copies each
/// frame's texture into a fresh DirectComposition surface, cropping
/// to the requested source rect.
pub fn grab(live: &mut Live, timeout_ms: i32) -> Vec<Gpu> {
    let mut out: Vec<Gpu> = live.caps.iter().map(|_| Gpu::default()).collect();
    if live.caps.is_empty() {
        return out;
    }
    let Some(d3d) = crate::ui::d3d() else { return out };
    let Some(cd) = crate::ui::comp() else { return out };
    let evs: Vec<HANDLE> = live
        .caps
        .iter()
        .map(|c| HANDLE(c.inner.ev as *mut core::ffi::c_void))
        .collect();
    unsafe {
        let _ = WaitForMultipleObjects(&evs, BOOL(1), timeout_ms.max(0) as u32);
    }
    let ctx = match unsafe { d3d.GetImmediateContext() } {
        Ok(c) => c,
        Err(_) => return out,
    };
    for (i, cap) in live.caps.iter().enumerate() {
        let frame = cap.inner.frame.lock().unwrap().clone();
        let Some(frame) = frame else { continue };
        let Ok(surface) = frame.Surface() else { continue };
        let Ok(access) = surface.cast::<IDirect3DDxgiInterfaceAccess>() else { continue };
        let Ok(tex) = (unsafe { access.GetInterface::<ID3D11Texture2D>() }) else { continue };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut desc) };
        let Ok(cs) = frame.ContentSize() else { continue };
        let hwnd = HWND(cap.inner.h as *mut core::ffi::c_void);
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(hwnd, &mut wr);
        }
        let mut s = cap.inner.src;
        let fw = (cs.Width as u32).min(desc.Width) as i32;
        let fh = (cs.Height as u32).min(desc.Height) as i32;
        if fw != wr.right - wr.left || fh != wr.bottom - wr.top {
            let mut efb = wr;
            unsafe {
                let _ = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut efb as *mut RECT as *mut core::ffi::c_void,
                    std::mem::size_of::<RECT>() as u32,
                );
            }
            s.left -= efb.left - wr.left;
            s.top -= efb.top - wr.top;
            s.right -= efb.left - wr.left;
            s.bottom -= efb.top - wr.top;
        }
        s.left = s.left.clamp(0, fw);
        s.right = s.right.clamp(0, fw);
        s.top = s.top.clamp(0, fh);
        s.bottom = s.bottom.clamp(0, fh);
        let w = (s.right - s.left) as u32;
        let h = (s.bottom - s.top) as u32;
        if w < 4 || h < 4 {
            continue;
        }
        let Ok(surf) = (unsafe {
            cd.CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
        }) else {
            continue;
        };
        let mut off = POINT::default();
        let Ok(dst) = (unsafe { surf.BeginDraw::<ID3D11Texture2D>(None, &mut off) }) else {
            continue;
        };
        let bx = D3D11_BOX {
            left: s.left as u32,
            top: s.top as u32,
            front: 0,
            right: s.right as u32,
            bottom: s.bottom as u32,
            back: 1,
        };
        unsafe {
            ctx.CopySubresourceRegion(&dst, 0, off.x as u32, off.y as u32, 0, &tex, 0, Some(&bx));
        }
        drop(dst);
        if unsafe { surf.EndDraw() }.is_err() {
            continue;
        }
        out[i] = Gpu { surf: Some(surf), w, h };
    }
    out
}

/// `foto::Stop(live)` — stop the capture session.
pub fn stop(live: Box<Live>) {
    for cap in &live.caps {
        let _ = cap.session.Close();
        let _ = cap.pool.Close();
        unsafe {
            let _ = CloseHandle(HANDLE(cap.inner.ev as *mut core::ffi::c_void));
        }
    }
}

/// `foto::Windows(hs, srcs, timeoutMs)` — capture frames for `hs`.
/// (Start + Grab + Stop in one call, like the C++.)
pub fn windows(hs: &[HWND], srcs: &[RECT], timeout_ms: i32) -> Vec<Gpu> {
    let mut live = start(hs, srcs);
    if live.caps.is_empty() {
        return hs.iter().map(|_| Gpu::default()).collect();
    }
    let mut out = grab(&mut live, timeout_ms);
    stop(live);
    out.resize_with(hs.len(), Gpu::default);
    out
}
