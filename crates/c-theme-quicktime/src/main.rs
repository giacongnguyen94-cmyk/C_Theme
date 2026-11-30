// c-theme-quicktime — video player (QuickTime Player-like).
//
// Port of `src/quicktime/main.cpp` (505 lines). The window has a black video
// area, a glass transport bar (bottom, 520x76) and a title overlay (top,
// 458x98 glass in the original) drawn as layered windows, with back-15s,
// play/pause, forward-15s, fullscreen, volume slider, scrub bar and time
// labels, auto-hiding after 2.5 s of no mouse movement.
//
// Engine difference (documented honestly): the C++ original plays video
// through `IMFPMediaPlayer` (`MFPCreateMediaPlayer` + an
// `IMFPMediaPlayerCallback` COM class). That COM callback class is not
// portable in this pass, so playback here uses the classic Windows MCI
// engine instead (`mciSendStringW`: `open` / `play` / `pause` / `seek` /
// `status position|length` / `setaudio volume`), which plays the same
// formats (mp4, mov, avi, wmv, mp3, wav) into the same video child window.
// The blurred-glass background of the bars (`barravideo::FundoBorrado`,
// from the C++ `src/shell` tree) is replaced by a translucent dark fill.

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Multimedia::mciSendStringW;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_MFEVENT: u32 = WM_APP + 5;
const MM_MCINOTIFY: u32 = 0x3B9; // MM_MCINOTIFY is not bound in windows 0.58.
const MCI_NOTIFY_SUCCESSFUL: usize = 1;

const B_VOL: i32 = 1;
const B_BACK: i32 = 2;
const B_PLAY: i32 = 3;
const B_FWD: i32 = 4;
const B_FULL: i32 = 5;
const B_SCRUB: i32 = 6;

const BAR_W: f32 = 520.0;
const BAR_H: f32 = 76.0;
const GG_W: f32 = 458.0;
const GG_TOP: f32 = 32.0;

#[derive(Clone, Copy)]
struct BarHit {
    id: i32,
    r: D2D_RECT_F,
}

struct State {
    rt: Option<ID2D1HwndRenderTarget>,
    dw: Option<IDWriteFactory>,
    tf_time: Option<IDWriteTextFormat>,
    tf_icon: Option<IDWriteTextFormat>,
    tf_icon_big: Option<IDWriteTextFormat>,
    tf_title: Option<IDWriteTextFormat>,
    tf_top: Option<IDWriteTextFormat>,
    video: Option<HWND>,
    bar: Option<HWND>,
    top: Option<HWND>,
    path: String,
    full: bool,
    ended: bool,
    ready: bool,
    no_video: bool,
    place: WINDOWPLACEMENT,
    volume: f32,
    last_move: u32,
    bar_shown: bool,
    scrubbing: bool,
    hits: Vec<BarHit>,
    hwnd_raw: isize,
}

impl State {
    fn new() -> Self {
        State {
            rt: None,
            dw: None,
            tf_time: None,
            tf_icon: None,
            tf_icon_big: None,
            tf_title: None,
            tf_top: None,
            video: None,
            bar: None,
            top: None,
            path: String::new(),
            full: false,
            ended: false,
            ready: false,
            no_video: false,
            place: WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() },
            volume: 1.0,
            last_move: 0,
            bar_shown: false,
            scrubbing: false,
            hits: Vec::new(),
            hwnd_raw: 0,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}
/// All access happens on the single UI thread.
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn w16z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let s = scale(hwnd);
    (r.right as f32 / s, r.bottom as f32 / s)
}

fn hms(s: f64) -> String {
    if !s.is_finite() || s < 0.0 {
        return "0:00".to_string();
    }
    let total = s.round() as i64;
    let (h, m, sec) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, sec)
    } else {
        format!("{}:{:02}", m, sec)
    }
}

// ---------- MCI engine ----------

fn mci(cmd: &str, ret: Option<&mut [u16]>) -> u32 {
    let c = w16z(cmd);
    unsafe { mciSendStringW(PCWSTR(c.as_ptr()), ret, HWND::default()) }
}
fn mci_with_notify(cmd: &str, hwnd: HWND) -> u32 {
    let c = w16z(cmd);
    unsafe { mciSendStringW(PCWSTR(c.as_ptr()), None, hwnd) }
}
fn mci_str(cmd: &str) -> String {
    let mut buf = [0u16; 256];
    let err = mci(cmd, Some(&mut buf));
    if err != 0 {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}
fn mci_num(cmd: &str) -> f64 {
    mci_str(cmd).trim().parse::<f64>().unwrap_or(0.0)
}

fn pos() -> f64 {
    mci_num("status qt position") / 1000.0
}
fn len() -> f64 {
    mci_num("status qt length") / 1000.0
}
fn playing() -> bool {
    mci_str("status qt mode") == "playing"
}
fn seek(s: f64) {
    let l = len();
    let s = s.clamp(0.0, l.max(0.0));
    let _ = mci(&format!("seek qt to {}", (s * 1000.0) as i64), None);
    state().lock().unwrap().ended = false;
    if playing() {
        // `seek` pauses MCI playback; resume it.
        let hwnd = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
        let _ = mci_with_notify("play qt notify", hwnd);
    }
}
fn set_volume(v: f32) {
    let v = v.clamp(0.0, 1.0);
    state().lock().unwrap().volume = v;
    let _ = mci(&format!("setaudio qt volume to {}", (v * 1000.0) as i32), None);
}
fn toggle(hwnd: HWND) {
    if playing() {
        let _ = mci("pause qt", None);
    } else {
        if state().lock().unwrap().ended {
            seek(0.0);
        }
        let _ = mci_with_notify("play qt notify", hwnd);
    }
}

fn fit_window_to_video(hwnd: HWND) {
    let src = mci_str("where qt source");
    let parts: Vec<i64> = src.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    if parts.len() < 4 || parts[2] <= 0 || parts[3] <= 0 {
        state().lock().unwrap().no_video = true;
        return;
    }
    let (mut vw, mut vh) = (parts[2] as f32, parts[3] as f32);
    state().lock().unwrap().no_video = false;
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
    }
    let max_w = (mi.rcWork.right - mi.rcWork.left) as f32 * 0.72;
    let max_h = (mi.rcWork.bottom - mi.rcWork.top) as f32 * 0.78;
    let k = (1.0f32).min(max_w / vw).min(max_h / vh);
    vw *= k;
    vh *= k;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let mut r = RECT { left: 0, top: 0, right: vw as i32, bottom: vh as i32 };
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE::default(), dpi);
    }
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2,
            mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2,
            w,
            h,
            SWP_NOZORDER,
        );
    }
}

fn open_path(hwnd: HWND, path: &str) {
    let _ = mci("close qt", None);
    {
        let mut st = state().lock().unwrap();
        st.path = path.to_string();
        st.ready = false;
        st.ended = false;
        st.no_video = false;
    }
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let name_w = w16z(&name);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(name_w.as_ptr()));
    }
    let video = state().lock().unwrap().video;
    let err = mci(&format!("open \"{}\" alias qt", path.replace('"', "\"\"")), None);
    let err = if err != 0 {
        mci(&format!("open \"{}\" type mpegvideo alias qt", path.replace('"', "\"\"")), None)
    } else {
        err
    };
    if err != 0 {
        unsafe {
            let _ = MessageBoxW(hwnd, w!("Não foi possível abrir este vídeo."), w!("QuickTime Player"), MB_OK | MB_ICONERROR);
        }
        return;
    }
    if let Some(v) = video {
        let _ = mci(&format!("window qt handle {}", v.0 as usize), None);
    }
    set_volume(state().lock().unwrap().volume);
    fit_window_to_video(hwnd);
    {
        let mut st = state().lock().unwrap();
        st.ready = true;
        if st.no_video {
            if let Some(v) = st.video {
                unsafe {
                    let _ = ShowWindow(v, SW_HIDE);
                }
            }
        } else if let Some(v) = st.video {
            unsafe {
                let _ = ShowWindow(v, SW_SHOW);
            }
        }
    }
    let _ = mci_with_notify("play qt notify", hwnd);
    unsafe {
        let path_w = w16z(path);
        SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(path_w.as_ptr() as *const c_void));
        let _ = InvalidateRect(hwnd, None, false);
    }
    poke(hwnd);
}

fn open_dialog(hwnd: HWND) {
    unsafe {
        let dlg: IFileOpenDialog = match CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) {
            Ok(d) => d,
            Err(_) => return,
        };
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("Filmes"), pszSpec: w!("*.mp4;*.mov;*.m4v;*.mkv;*.avi;*.wmv;*.webm;*.mp3;*.m4a;*.wav") },
            COMDLG_FILTERSPEC { pszName: w!("Todos"), pszSpec: w!("*.*") },
        ];
        let _ = dlg.SetFileTypes(&filters);
        if dlg.Show(hwnd).is_ok() {
            if let Ok(it) = dlg.GetResult() {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                    let mut len = 0;
                    while *p.0.add(len) != 0 {
                        len += 1;
                    }
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    if state().lock().unwrap().path.is_empty() {
                        open_path(hwnd, &s);
                    } else {
                        // A second file opens in a new window (like the C++).
                        let mut exe = [0u16; 260];
                        let n = GetModuleFileNameW(None, &mut exe);
                        let exe_path = String::from_utf16_lossy(&exe[..n as usize]);
                        let e_w = w16z(&exe_path);
                        let arg = format!("\"{}\"", s);
                        let a_w = w16z(&arg);
                        let _ = ShellExecuteW(None, w!("open"), PCWSTR(e_w.as_ptr()), PCWSTR(a_w.as_ptr()), None, SW_SHOWNORMAL);
                    }
                }
            }
        }
    }
}

// ---------- bars ----------

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn poke(hwnd: HWND) {
    state().lock().unwrap().last_move = unsafe { GetTickCount() };
    show_bar(hwnd, true);
}

fn show_bar(hwnd: HWND, on: bool) {
    let mut st = state().lock().unwrap();
    if on && st.ready {
        if !st.bar_shown {
            st.bar_shown = true;
            drop(st);
            paint_bar(hwnd);
            paint_top(hwnd);
            let (bar, top) = {
                let st = state().lock().unwrap();
                (st.bar, st.top)
            };
            unsafe {
                if let Some(b) = bar {
                    let _ = SetWindowPos(b, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                if let Some(t) = top {
                    let _ = SetWindowPos(t, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }
        } else {
            drop(st);
            paint_bar(hwnd);
            paint_top(hwnd);
        }
    } else if !on && st.bar_shown {
        st.bar_shown = false;
        let (bar, top) = (st.bar, st.top);
        drop(st);
        unsafe {
            if let Some(b) = bar {
                let _ = ShowWindow(b, SW_HIDE);
            }
            if let Some(t) = top {
                let _ = ShowWindow(t, SW_HIDE);
            }
        }
    }
}

/// Draws `content` (in DIPs) into a layered window via a D2D DC render
/// target, then presents it with `UpdateLayeredWindow`.
fn paint_layered(bar: HWND, w_px: i32, h_px: i32, sc: f32, draw: impl FnOnce(&ID2D1DCRenderTarget, &ID2D1SolidColorBrush)) {
    let st = state().lock().unwrap();
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * sc,
        dpiY: 96.0 * sc,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let rt = match unsafe { factory.CreateDCRenderTarget(&props) } {
        Ok(r) => r,
        Err(_) => return,
    };
    drop(st);
    unsafe {
        let screen = GetDC(HWND::default());
        let mem = CreateCompatibleDC(screen);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w_px,
                biHeight: -h_px,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = match CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(_) => {
                let _ = DeleteDC(mem);
                let _ = ReleaseDC(HWND::default(), screen);
                return;
            }
        };
        let old = SelectObject(mem, bmp);
        let rc = RECT { left: 0, top: 0, right: w_px, bottom: h_px };
        if rt.BindDC(mem, &rc).is_ok() {
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            if let Ok(br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None) {
                draw(&rt, &br);
            }
            let _ = rt.EndDraw(None, None);
        }
        let mut dst = POINT::default();
        let mut sz = SIZE { cx: w_px, cy: h_px };
        let mut src = POINT::default();
        let mut bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let mut wr = RECT::default();
        let _ = GetWindowRect(bar, &mut wr);
        dst.x = wr.left;
        dst.y = wr.top;
        let _ = UpdateLayeredWindow(bar, screen, Some(&dst), Some(&sz), mem, Some(&src), COLORREF(0), Some(&bf), ULW_ALPHA);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
    }
}

fn bar_rect(hwnd: HWND) -> (i32, i32, i32, i32) {
    let (cw, ch) = client_size(hwnd);
    let s = scale(hwnd);
    let w = (BAR_W.min(cw - 40.0) * s).round() as i32;
    let h = (BAR_H * s).round() as i32;
    let mut org = POINT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut org);
    }
    let x = org.x + ((cw * s) as i32 - w) / 2;
    let y = org.y + (ch * s) as i32 - h - (20.0 * s).round() as i32;
    (x, y, w, h)
}

fn paint_bar(hwnd: HWND) {
    let bar = match state().lock().unwrap().bar {
        Some(b) => b,
        None => return,
    };
    let (x, y, w_px, h_px) = bar_rect(hwnd);
    let s = scale(hwnd);
    unsafe {
        let _ = SetWindowPos(bar, None, x, y, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let st = state().lock().unwrap();
    let (tf_time, tf_icon, tf_icon_big) = (st.tf_time.clone(), st.tf_icon.clone(), st.tf_icon_big.clone());
    let (tf_time, tf_icon, tf_icon_big) = match (tf_time, tf_icon, tf_icon_big) {
        (Some(a), Some(b), Some(c)) => (a, b, c),
        _ => return,
    };
    let volume = st.volume;
    let full = st.full;
    drop(st);
    let is_playing = playing();
    let p = pos();
    let l = len();
    let w_dip = w_px as f32 / s;
    let h_dip = h_px as f32 / s;
    let mut hits: Vec<BarHit> = Vec::new();
    paint_layered(bar, w_px, h_px, s, |rt, br| { unsafe {
        let w = w_dip;
        let txt = |rt: &ID2D1DCRenderTarget, br: &ID2D1SolidColorBrush, t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, a: f32| {
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a });
            let t16 = u16s(t);
            rt.DrawText(&t16, f, &r, br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        };
        br.SetColor(&D2D1_COLOR_F { r: 0.12, g: 0.12, b: 0.13, a: 0.78 });
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, w - 0.5, h_dip - 0.5), radiusX: 14.0, radiusY: 14.0 }, br);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.14 });
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, w - 0.5, h_dip - 0.5), radiusX: 14.0, radiusY: 14.0 }, br, 1.0, None);
        let cy = 24.0f32;
        let cx = w / 2.0;
        let vg = [if volume <= 0.01 { 0xE74Fu16 } else { 0xE767 }];
        txt(rt, br, &String::from_utf16_lossy(&vg), &tf_icon, rect(10.0, cy - 12.0, 34.0, cy + 12.0), 0.85);
        let vol = rect(38.0, cy - 2.0, 108.0, cy + 2.0);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.25 });
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: vol, radiusX: 2.0, radiusY: 2.0 }, br);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.9 });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT { rect: rect(vol.left, vol.top, vol.left + (vol.right - vol.left) * volume, vol.bottom), radiusX: 2.0, radiusY: 2.0 },
            br,
        );
        hits.push(BarHit { id: B_VOL, r: rect(vol.left - 4.0, cy - 10.0, vol.right + 4.0, cy + 10.0) });
        let back = [0xED3Cu16];
        let fwd = [0xED3Du16];
        let play = [if is_playing { 0xE769u16 } else { 0xE768 }];
        let full_g = [if full { 0xE73Fu16 } else { 0xE740 }];
        let rb = rect(cx - 70.0, cy - 14.0, cx - 38.0, cy + 14.0);
        let rp = rect(cx - 18.0, cy - 16.0, cx + 18.0, cy + 16.0);
        let rf = rect(cx + 38.0, cy - 14.0, cx + 70.0, cy + 14.0);
        let rfull = rect(w - 40.0, cy - 12.0, w - 12.0, cy + 12.0);
        txt(rt, br, &String::from_utf16_lossy(&back), &tf_icon, rb, 0.9);
        txt(rt, br, &String::from_utf16_lossy(&play), &tf_icon_big, rp, 1.0);
        txt(rt, br, &String::from_utf16_lossy(&fwd), &tf_icon, rf, 0.9);
        txt(rt, br, &String::from_utf16_lossy(&full_g), &tf_icon, rfull, 0.85);
        hits.push(BarHit { id: B_BACK, r: rb });
        hits.push(BarHit { id: B_PLAY, r: rp });
        hits.push(BarHit { id: B_FWD, r: rf });
        hits.push(BarHit { id: B_FULL, r: rfull });
        let by = 56.0f32;
        txt(rt, br, &hms(p), &tf_time, rect(10.0, by - 9.0, 60.0, by + 9.0), 0.8);
        txt(rt, br, &format!("-{}", hms(l - p)), &tf_time, rect(w - 64.0, by - 9.0, w - 10.0, by + 9.0), 0.8);
        let bar_r = rect(64.0, by - 2.0, w - 68.0, by + 2.0);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.25 });
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bar_r, radiusX: 2.0, radiusY: 2.0 }, br);
        let f = if l > 0.0 { (p / l).clamp(0.0, 1.0) as f32 } else { 0.0 };
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.9 });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT { rect: rect(bar_r.left, bar_r.top, bar_r.left + (bar_r.right - bar_r.left) * f, bar_r.bottom), radiusX: 2.0, radiusY: 2.0 },
            br,
        );
        hits.push(BarHit { id: B_SCRUB, r: rect(bar_r.left, by - 10.0, bar_r.right, by + 10.0) });
    } });
    state().lock().unwrap().hits = hits;
}

fn paint_top(hwnd: HWND) {
    let top = match state().lock().unwrap().top {
        Some(t) => t,
        None => return,
    };
    let (cw, _) = client_size(hwnd);
    let s = scale(hwnd);
    let w_px = (cw * s).round() as i32;
    let h_px = (GG_TOP * s).round() as i32;
    let mut org = POINT::default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut org);
        let _ = SetWindowPos(top, None, org.x, org.y, w_px, h_px, SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let st = state().lock().unwrap();
    let tf_top = match st.tf_top.clone() {
        Some(f) => f,
        None => return,
    };
    let name = {
        let mut n = std::path::Path::new(&st.path)
            .file_name()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| st.path.clone());
        if let Some(dot) = n.rfind('.') {
            if dot > 0 {
                n.truncate(dot);
            }
        }
        n
    };
    drop(st);
    let w_dip = w_px as f32 / s;
    paint_layered(top, w_px, h_px, s, |rt, br| { unsafe {
        br.SetColor(&D2D1_COLOR_F { r: 0.12, g: 0.12, b: 0.13, a: 0.78 });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, w_dip, GG_TOP + 12.0), radiusX: 12.0, radiusY: 12.0 },
            br,
        );
        br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.18 });
        rt.FillRectangle(&rect(0.0, GG_TOP - 0.5, w_dip, GG_TOP), br);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.92 });
        let n16 = u16s(&name);
        rt.DrawText(&n16, &tf_top, &rect(16.0, 0.0, w_dip - 12.0, GG_TOP), br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    } });
}

fn scrub_to(hwnd: HWND, x: f32) {
    let hits = state().lock().unwrap().hits.clone();
    for h in hits {
        if h.id == B_SCRUB {
            let f = ((x - h.r.left) / (h.r.right - h.r.left)).clamp(0.0, 1.0);
            seek(f as f64 * len());
        }
    }
    let _ = hwnd;
}

fn bar_action(hwnd: HWND, id: i32, x: f32) {
    match id {
        B_VOL => {
            let hits = state().lock().unwrap().hits.clone();
            for h in hits {
                if h.id == B_VOL {
                    let v = ((x - h.r.left - 4.0) / (h.r.right - h.r.left - 8.0)).clamp(0.0, 1.0);
                    set_volume(v);
                }
            }
        }
        B_BACK => seek(pos() - 15.0),
        B_FWD => seek(pos() + 15.0),
        B_PLAY => toggle(hwnd),
        B_FULL => {
            unsafe {
                let _ = PostMessageW(hwnd, WM_KEYDOWN, WPARAM('F' as usize), LPARAM(1));
            }
        }
        B_SCRUB => {
            state().lock().unwrap().scrubbing = true;
            if let Some(b) = state().lock().unwrap().bar {
                unsafe {
                    let _ = SetCapture(b);
                }
            }
            scrub_to(hwnd, x);
        }
        _ => {}
    }
    paint_bar(hwnd);
}

fn set_full(hwnd: HWND, on: bool) {
    let mut st = state().lock().unwrap();
    if on == st.full {
        return;
    }
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        if on {
            let _ = GetWindowPlacement(hwnd, &mut st.place);
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            let _ = SetWindowLongW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW.0 as i32));
            let _ = SetWindowPos(hwnd, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top, SWP_FRAMECHANGED);
        } else {
            let _ = SetWindowLongW(hwnd, GWL_STYLE, style | WS_OVERLAPPEDWINDOW.0 as i32);
            let place = st.place;
            let _ = SetWindowPlacement(hwnd, &place);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
    }
    st.full = on;
    drop(st);
    poke(hwnd);
    invalidate(hwnd);
}

// ---------- fonts ----------

fn has_font(dw: &IDWriteFactory, name: &str) -> bool {
    unsafe {
        let mut fc: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut fc, false).is_err() {
            return false;
        }
        let fc = match fc {
            Some(f) => f,
            None => return false,
        };
        let w = w16z(name);
        let mut idx = 0u32;
        let mut exists = BOOL(0);
        fc.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
    }
}

fn make_fmt(dw: &IDWriteFactory, fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT, para: DWRITE_PARAGRAPH_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let fam_w = w16z(fam);
    unsafe {
        let f = dw
            .CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .ok()?;
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(para);
        Some(f)
    }
}

fn make_fonts() {
    let mut st = state().lock().unwrap();
    let dw = match st.dw.clone() {
        Some(d) => d,
        None => return,
    };
    let fam = if has_font(&dw, "SF Pro Text") { "SF Pro Text" } else { "Segoe UI" };
    let icon_fam = if has_font(&dw, "Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
    st.tf_time = make_fmt(&dw, fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_icon = make_fmt(&dw, icon_fam, 16.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_icon_big = make_fmt(&dw, icon_fam, 24.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_title = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_top = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

// ---------- main window paint ----------

fn ensure_rt(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.rt.is_some() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) as f32 };
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    };
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

fn paint_main(hwnd: HWND) {
    ensure_rt(hwnd);
    let mut st = state().lock().unwrap();
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    let (cw, ch) = client_size(hwnd);
    let no_video = st.no_video;
    let ready = st.ready;
    let path = st.path.clone();
    let tf_title = st.tf_title.clone();
    let tf_icon_big = st.tf_icon_big.clone();
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
        if no_video && ready {
            if let (Some(tf), Some(icon)) = (tf_title, tf_icon_big) {
                if let Ok(br) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.85 }, None) {
                    let note = [0xE8D6u16];
                    rt.DrawText(&note, &icon, &rect(0.0, ch / 2.0 - 80.0, cw, ch / 2.0 - 20.0), &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    let name = std::path::Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let n16 = u16s(&name);
                    rt.DrawText(&n16, &tf, &rect(20.0, ch / 2.0 - 10.0, cw - 20.0, ch / 2.0 + 30.0), &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
        }
        let _ = rt.EndDraw(None, None);
    }
    drop(st);
    let _ = hwnd;
}

// ---------- child window procs ----------

unsafe extern "system" fn video_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let main = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            FillRect(hdc, &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEMOVE => {
            poke(main);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetFocus(main);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let full = state().lock().unwrap().full;
            set_full(main, !full);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let _ = SendMessageW(main, m, w, l);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

unsafe extern "system" fn top_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, m, w, l)
}

unsafe extern "system" fn bar_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let main = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
    let s = scale(hwnd);
    match m {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            state().lock().unwrap().last_move = GetTickCount();
            if state().lock().unwrap().scrubbing {
                scrub_to(main, (l.0 & 0xFFFF) as i16 as f32 / s);
                paint_bar(main);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (l.0 & 0xFFFF) as i16 as f32 / s;
            let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / s;
            let hits = state().lock().unwrap().hits.clone();
            for ht in hits {
                if x >= ht.r.left && x < ht.r.right && y >= ht.r.top && y < ht.r.bottom {
                    bar_action(main, ht.id, x);
                    break;
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state().lock().unwrap().scrubbing {
                state().lock().unwrap().scrubbing = false;
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => LRESULT(0),
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

// ---------- main window proc ----------

unsafe extern "system" fn wnd_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            paint_main(hwnd);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            FillRect(HDC(w.0 as *mut c_void), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            LRESULT(1)
        }
        WM_SIZE => {
            let (cw, ch) = {
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                (r.right, r.bottom)
            };
            let mut st = state().lock().unwrap();
            if let Some(rt) = st.rt.clone() {
                let _ = rt.Resize(&D2D_SIZE_U { width: cw as u32, height: ch as u32 });
            }
            if let Some(v) = st.video {
                let _ = SetWindowPos(v, None, 0, 0, cw, ch, SWP_NOZORDER);
                if st.ready && !st.no_video {
                    let _ = mci(&format!("put qt destination at 0 0 {} {}", cw, ch), None);
                }
            }
            drop(st);
            if state().lock().unwrap().bar_shown {
                paint_bar(hwnd);
                paint_top(hwnd);
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOVE => {
            if state().lock().unwrap().bar_shown {
                paint_bar(hwnd);
                paint_top(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == 1 {
                let over_bar = {
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let bar = state().lock().unwrap().bar;
                    match bar {
                        Some(b) => {
                            let mut r = RECT::default();
                            let _ = GetWindowRect(b, &mut r);
                            p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
                        }
                        None => false,
                    }
                };
                let now = GetTickCount();
                let last = state().lock().unwrap().last_move;
                if playing() && !over_bar && !state().lock().unwrap().scrubbing && now.wrapping_sub(last) > 2500 {
                    show_bar(hwnd, false);
                } else if state().lock().unwrap().bar_shown {
                    paint_bar(hwnd);
                }
                if state().lock().unwrap().full && !state().lock().unwrap().bar_shown && now.wrapping_sub(last) > 2500 {
                    let _ = SetCursor(HCURSOR::default());
                }
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_MFEVENT | MM_MCINOTIFY => {
            if m == MM_MCINOTIFY && w.0 == MCI_NOTIFY_SUCCESSFUL {
                let mut st = state().lock().unwrap();
                st.ended = true;
                drop(st);
                show_bar(hwnd, true);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            match w.0 as u32 {
                v if v == VK_SPACE.0 as u32 || v == b'K' as u32 => toggle(hwnd),
                v if v == VK_LEFT.0 as u32 => seek(pos() - 5.0),
                v if v == VK_RIGHT.0 as u32 => seek(pos() + 5.0),
                v if v == VK_UP.0 as u32 => set_volume(state().lock().unwrap().volume + 0.1),
                v if v == VK_DOWN.0 as u32 => set_volume(state().lock().unwrap().volume - 0.1),
                v if v == b'F' as u32 => {
                    let full = state().lock().unwrap().full;
                    set_full(hwnd, !full);
                }
                v if v == VK_ESCAPE.0 as u32 => {
                    if state().lock().unwrap().full {
                        set_full(hwnd, false);
                    }
                }
                v if v == VK_HOME.0 as u32 => seek(0.0),
                v if v == b'O' as u32 && ctrl => open_dialog(hwnd),
                _ => {}
            }
            poke(hwnd);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (w.0 as u32 & 0xFFFF) == WA_INACTIVE {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let bar = state().lock().unwrap().bar;
                let over = match bar {
                    Some(b) => {
                        let mut r = RECT::default();
                        let _ = GetWindowRect(b, &mut r);
                        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
                    }
                    None => false,
                };
                if !over {
                    show_bar(hwnd, false);
                }
            } else {
                poke(hwnd);
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(l.0 as *mut c_void);
            let n = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            if n > 0 {
                let mut buf = vec![0u16; 512];
                let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                open_path(hwnd, &path);
            }
            DragFinish(hdrop);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = mci("close qt", None);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;
        let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?;
        state().lock().unwrap().dw = Some(dw);
        make_fonts();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("QuickTimeMacJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let wc_video = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(video_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("QuickTimeVideoJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc_video);
        let wc_bar = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(bar_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("QuickTimeBarJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc_bar);
        let wc_top = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(top_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("QuickTimeTopJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc_top);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mon = MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let w = 960;
        let h = 600;
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            w!("QuickTimeMacJanela"),
            w!("QuickTime Player"),
            WS_OVERLAPPEDWINDOW,
            mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2,
            mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2,
            w,
            h,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().hwnd_raw = hwnd.0 as isize;
        let video = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("QuickTimeVideoJanela"),
            w!(""),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            w,
            h,
            hwnd,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().video = Some(video);
        let bar = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("QuickTimeBarJanela"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            hwnd,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().bar = Some(bar);
        let top = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("QuickTimeTopJanela"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            hwnd,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().top = Some(top);

        let _ = SetTimer(hwnd, 1, 250, None);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        if let Some(f) = args.first() {
            open_path(hwnd, f);
        } else {
            open_dialog(hwnd);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
