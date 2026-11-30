//! Port of `src/finder/media.cpp` (`media` namespace in `finder.h`).
//!
//! Video playback: `IMFMediaEngine` + `IMFMediaEngineNotify` via
//! Media Foundation; frames are transferred into a D3D11 texture and
//! exposed as a D2D bitmap.

use crate::log_line;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineNotify, IMFMediaEngineNotify_Impl,
    MFCreateAttributes, MFCreateDXGIDeviceManager, MFStartup, CLSID_MFMediaEngineClassFactory, MF_MEDIA_ENGINE_CALLBACK,
    MF_MEDIA_ENGINE_DXGI_MANAGER, MF_MEDIA_ENGINE_EVENT, MF_MEDIA_ENGINE_EVENT_ENDED,
    MF_MEDIA_ENGINE_EVENT_ERROR, MF_MEDIA_ENGINE_EVENT_LOADEDDATA, MF_MEDIA_ENGINE_EVENT_PAUSE,
    MF_MEDIA_ENGINE_EVENT_PLAY, MF_MEDIA_ENGINE_EVENT_PLAYING, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{implement, Interface, HRESULT, BSTR};

#[implement(IMFMediaEngineNotify)]
struct Notify {
    hwnd: HWND,
    msg: u32,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    // Signature must match `IMFMediaEngineNotify_Impl` exactly in
    // 0.58: `event: u32`, `Result<()>` (not `HRESULT`).
    fn EventNotify(&self, event: u32, _param1: usize, param2: u32) -> windows::core::Result<()> {
        unsafe {
            let _ = PostMessageW(self.hwnd, self.msg, WPARAM(event as usize), LPARAM(param2 as isize));
        }
        Ok(())
    }
}

struct Media {
    hwnd: HWND,
    msg: u32,
    engine: Option<IMFMediaEngine>,
    path: String,
    failed: bool,
    ended: bool,
    // `IMFMediaEngine` has no `GetPaused` in windows 0.58 (the
    // Media Foundation engine simply does not expose a paused
    // getter), so the paused state is driven by the engine's own
    // events: `MF_MEDIA_ENGINE_EVENT_PAUSE` sets it, `PLAY` /
    // `PLAYING` clear it. `open` / `toggle_play` still update it on
    // the call sites below, but an engine-side pause (e.g. the
    // media ending or the engine stalling) is now reflected too,
    // instead of the field only mirroring local calls.
    paused: bool,
    texture: Option<ID3D11Texture2D>,
    frame: Option<ID2D1Bitmap>,
    video_w: u32,
    video_h: u32,
}

impl Default for Media {
    fn default() -> Self {
        Self {
            hwnd: HWND::default(),
            msg: 0,
            engine: None,
            path: String::new(),
            failed: false,
            ended: false,
            paused: false,
            texture: None,
            frame: None,
            video_w: 0,
            video_h: 0,
        }
    }
}

static MEDIA: OnceLock<crate::Shared<Mutex<Media>>> = OnceLock::new();

fn media() -> &'static Mutex<Media> {
    MEDIA.get_or_init(|| crate::Shared(Mutex::new(Media::default())))
}

fn create_engine(hwnd: HWND, msg: u32) -> Option<IMFMediaEngine> {
    unsafe {
        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_ALL).ok()?;
        let mut token = 0u32;
        let mut manager = None;
        if MFCreateDXGIDeviceManager(&mut token, &mut manager).is_err() {
            return None;
        }
        let manager = manager?;
        // Attach the D3D device to the manager.
        if let Some(d3d) = crate::gfx::device() {
            if let Ok(d3d11) = d3d.cast::<ID3D11Device>() {
                if let Ok(d3d_iunk) = d3d11.cast::<windows::core::IUnknown>() {
                    let _ = manager.ResetDevice(&d3d_iunk, token);
                }
            }
        }
        // `MFCreateAttributes` takes an out-param in 0.58.
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 3).ok()?;
        let attrs = attrs?;
        let manager_iunk = manager.cast::<windows::core::IUnknown>().ok()?;
        let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager_iunk);
        let notify: IMFMediaEngineNotify = Notify { hwnd, msg }.into();
        let notify_iunk = notify.cast::<windows::core::IUnknown>().ok()?;
        let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify_iunk);
        let _ = attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32);
        // `CreateInstance` returns the engine directly in 0.58.
        let engine = factory.CreateInstance(0, &attrs).ok()?;
        Some(engine)
    }
}

/// `media::Init(hwnd, msg)` — initialise Media Foundation.
pub fn init(hwnd: HWND, msg: u32) {
    unsafe {
        let _ = MFStartup(MF_VERSION, 0);
    }
    let mut m = media().lock().unwrap();
    m.hwnd = hwnd;
    m.msg = msg;
    log_line("media: Media Foundation iniciado");
}

/// `media::Open(path)` — open a media file for playback.
pub fn open(path: &str) -> bool {
    let mut m = media().lock().unwrap();
    if m.engine.is_none() {
        m.engine = create_engine(m.hwnd, m.msg);
    }
    let Some(engine) = m.engine.clone() else {
        m.failed = true;
        return false;
    };
    m.path = path.to_string();
    m.failed = false;
    m.ended = false;
    m.texture = None;
    m.frame = None;
    let url = BSTR::from(path);
    let ok = unsafe { engine.SetSource(&url).is_ok() && engine.Play().is_ok() };
    if ok {
        m.paused = false;
    }
    if !ok {
        m.failed = true;
        log_line(&format!("media: não foi possível abrir {path}"));
    }
    ok
}

/// `media::Close()` — close the current media.
pub fn close() {
    let mut m = media().lock().unwrap();
    if let Some(engine) = m.engine.as_ref() {
        unsafe {
            let _ = engine.Shutdown();
        }
    }
    m.engine = None;
    m.path.clear();
    m.texture = None;
    m.frame = None;
    m.failed = false;
    m.ended = false;
    m.paused = false;
}

/// `media::OnEvent(ev)` — handle a media-engine event.
pub fn on_event(ev: u32) {
    let mut m = media().lock().unwrap();
    if ev == MF_MEDIA_ENGINE_EVENT_LOADEDDATA.0 as u32 {
        if let Some(engine) = m.engine.as_ref() {
            // `GetNativeVideoSize` takes `*mut u32` out-params in 0.58.
            let mut w = 0u32;
            let mut h = 0u32;
            if unsafe { engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)) }.is_ok() {
                m.video_w = w;
                m.video_h = h;
            }
        }
    } else if ev == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
        m.failed = true;
    } else if ev == MF_MEDIA_ENGINE_EVENT_PAUSE.0 as u32 {
        // Engine-reported pause (see the `paused` field): the engine
        // itself says playback paused.
        m.paused = true;
    } else if ev == MF_MEDIA_ENGINE_EVENT_PLAY.0 as u32 || ev == MF_MEDIA_ENGINE_EVENT_PLAYING.0 as u32 {
        m.paused = false;
    } else if ev == MF_MEDIA_ENGINE_EVENT_ENDED.0 as u32 {
        m.ended = true;
    }
}

/// `media::Path()` — the open media path.
pub fn path() -> String {
    media().lock().unwrap().path.clone()
}

/// `media::Active()` — whether media is open.
pub fn active() -> bool {
    media().lock().unwrap().engine.is_some()
}

/// `media::Ready()` — whether the media is loaded.
pub fn ready() -> bool {
    let m = media().lock().unwrap();
    m.engine.is_some() && !m.failed
}

/// `media::Failed()` — whether the media failed to load.
pub fn failed() -> bool {
    media().lock().unwrap().failed
}

/// `media::HasVideo()` — whether the media has video.
pub fn has_video() -> bool {
    let m = media().lock().unwrap();
    m.video_w > 0 && m.video_h > 0
}

/// `media::VideoW()` — the video width.
pub fn video_w() -> u32 {
    media().lock().unwrap().video_w
}

/// `media::VideoH()` — the video height.
pub fn video_h() -> u32 {
    media().lock().unwrap().video_h
}

/// `media::Paused()` — whether playback is paused. The state is
/// driven by the engine's own `PAUSE` / `PLAY` / `PLAYING` events
/// (there is no `IMFMediaEngine::GetPaused` in windows 0.58), with
/// `open` / `toggle_play` updating it on their call sites too.
pub fn paused() -> bool {
    let m = media().lock().unwrap();
    m.engine.is_some() && m.paused
}

/// `media::Ended()` — whether playback ended.
pub fn ended() -> bool {
    media().lock().unwrap().ended
}

/// `media::Duration()` — the duration in seconds.
pub fn duration() -> f64 {
    let m = media().lock().unwrap();
    m.engine.as_ref().map(|e| unsafe { e.GetDuration() }).unwrap_or(0.0)
}

/// `media::Time()` — the current time in seconds.
pub fn time() -> f64 {
    let m = media().lock().unwrap();
    m.engine.as_ref().map(|e| unsafe { e.GetCurrentTime() }).unwrap_or(0.0)
}

/// `media::Seek(t)` — seek to `t` seconds.
pub fn seek(t: f64) {
    let m = media().lock().unwrap();
    if let Some(e) = m.engine.as_ref() {
        unsafe {
            let _ = e.SetCurrentTime(t);
        }
    }
}

/// `media::Muted()` — whether audio is muted.
pub fn muted() -> bool {
    let m = media().lock().unwrap();
    // `GetMuted` returns a plain `BOOL` in 0.58.
    m.engine.as_ref().map(|e| unsafe { e.GetMuted().as_bool() }).unwrap_or(false)
}

/// `media::SetMuted(m)` — mute/unmute.
pub fn set_muted(m: bool) {
    let media = media().lock().unwrap();
    if let Some(e) = media.engine.as_ref() {
        unsafe {
            let _ = e.SetMuted(m);
        }
    }
}

/// `media::TogglePlay()` — toggle play/pause.
pub fn toggle_play() {
    let mut m = media().lock().unwrap();
    if let Some(e) = m.engine.clone() {
        let paused = m.paused;
        unsafe {
            if paused {
                if e.Play().is_ok() {
                    m.paused = false;
                }
            } else if e.Pause().is_ok() {
                m.paused = true;
            }
        }
    }
}

/// `media::UpdateFrame()` — transfer the current video frame into the
/// D3D11 texture; returns `true` when a new frame is available.
pub fn update_frame() -> bool {
    let mut m = media().lock().unwrap();
    let Some(engine) = m.engine.clone() else {
        return false;
    };
    if m.video_w == 0 || m.video_h == 0 {
        return false;
    }
    if m.texture.is_none() {
        let Some(d3d) = crate::gfx::device() else {
            return false;
        };
        let Ok(d3d11) = d3d.cast::<ID3D11Device>() else {
            return false;
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: m.video_w,
            Height: m.video_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            CPUAccessFlags: windows::Win32::Graphics::Direct3D11::D3D11_CPU_ACCESS_FLAG(0).0 as u32,
            MiscFlags: 0,
        };
        let mut tex: Option<ID3D11Texture2D> = None;
        if unsafe { d3d11.CreateTexture2D(&desc, None, Some(&mut tex)) }.is_err() {
            return false;
        }
        m.texture = tex;
    }
    let Some(tex) = m.texture.clone() else {
        return false;
    };
    // `TransferVideoFrame` takes a raw `*const RECT` for `pdst` in 0.58.
    let ok = unsafe { engine.TransferVideoFrame(&tex, None, std::ptr::null(), None).is_ok() };
    if ok {
        m.frame = tex
            .cast::<windows::core::IUnknown>()
            .ok()
            .and_then(|i| crate::gfx::bitmap_from_texture(&i));
    }
    ok
}

/// `media::Frame()` — the current video frame as a D2D bitmap.
pub fn frame() -> Option<ID2D1Bitmap> {
    media().lock().unwrap().frame.clone()
}
