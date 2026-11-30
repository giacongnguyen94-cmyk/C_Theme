#![windows_subsystem = "windows"]

//! C_Theme Clima (Weather) — weather app.
//!
//! Port of `src/clima/main.cpp`: Win32 window + Direct2D scene —
//! sidebar with the place list ("Meu Local" first) and search, main
//! area with the sky gradient, big temperature, condition text,
//! max/min, cards (Sensação / Vento / Umidade), hourly strip and a
//! 10-day forecast. Data comes for real from Open-Meteo
//! (`api.open-meteo.com` forecast, `geocoding-api.open-meteo.com`
//! search) over WinHttp on a background thread, exactly like the
//! original (`HttpGet` + `PostMessageW(WM_DATA)`), with a small
//! hand-written JSON reader for the fields used. Places persist in
//! `%APPDATA%\Shell\clima.txt` (`C\tname\tlat\tlon`); "Meu Local"
//! defaults to London (51.5072, -0.1276), the original's default
//! from `src/comum/cidade_padrao.h` when no timezone matches.
//!
//! Gaps vs the original (kept honest, not faked):
//! - Weather icons are drawn for real with Direct2D vector shapes
//!   (sun / moon / cloud / rain / snow / fog / storm, day and
//!   night variants) next to the temperature, in the hourly strip
//!   and in the 10-day forecast.
//! - "Meu Local" is a real location: at startup a background thread
//!   tries the WinRT `Geolocator` (`RequestAccessAsync` +
//!   `GetGeopositionAsync`) and falls back to IP geolocation
//!   (`ip-api.com`); London stays the default if both fail.
//! - No sunrise/sunset display (the fields are fetched but not drawn).

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::{AsyncStatus, IAsyncInfo};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeClima");
const WINDOW_TITLE: PCWSTR = w!("Clima");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

const SIDE: f32 = 240.0;
const WM_DATA: u32 = WM_APP + 1;
const WM_SEARCH: u32 = WM_APP + 2;
const WM_GEO: u32 = WM_APP + 3;

// --- weather model -----------------------------------------------------------
#[derive(Clone, Default)]
struct Hour {
    time: i64,
    temp: f64,
    code: i32,
    is_day: bool,
}
#[derive(Clone, Default)]
struct DayF {
    time: i64,
    hi: f64,
    lo: f64,
    code: i32,
}
#[derive(Clone, Default)]
struct Wx {
    ok: bool,
    temp: f64,
    feels: f64,
    humidity: f64,
    wind: f64,
    code: i32,
    is_day: bool,
    hi: f64,
    lo: f64,
    hours: Vec<Hour>,
    days: Vec<DayF>,
}
#[derive(Clone)]
struct Place {
    name: String,
    lat: String,
    lon: String,
    wx: Wx,
    loading: bool,
}

fn cond_text(c: i32) -> &'static str {
    if c == 0 {
        "Céu Limpo"
    } else if c <= 2 {
        "Parcialmente Nublado"
    } else if c == 3 {
        "Nublado"
    } else if c == 45 || c == 48 {
        "Neblina"
    } else if (51..=57).contains(&c) {
        "Garoa"
    } else if (61..=67).contains(&c) || (80..=82).contains(&c) {
        "Chuva"
    } else if (71..=77).contains(&c) || c == 85 || c == 86 {
        "Neve"
    } else if c >= 95 {
        "Tempestade"
    } else {
        ""
    }
}

// --- tiny JSON reader ---------------------------------------------------------
fn num_after(body: &str, from: usize, key: &str) -> Option<f64> {
    let pat = format!("\"{}\":", key);
    let i = body[from..].find(&pat)? + from + pat.len();
    let rest = &body[i..];
    let mut end = 0;
    for (j, ch) in rest.char_indices() {
        if ch.is_ascii_digit() || ch == '-' || ch == '.' || ch == 'e' || ch == 'E' || ch == '+' {
            end = j + ch.len_utf8();
        } else {
            break;
        }
    }
    rest[..end].parse().ok()
}
fn num_array(body: &str, from: usize, key: &str) -> Vec<f64> {
    let pat = format!("\"{}\":[", key);
    let Some(i) = body[from..].find(&pat).map(|x| x + from + pat.len()) else {
        return Vec::new();
    };
    let rest = &body[i..];
    let end = rest.find(']').unwrap_or(0);
    rest[..end]
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect()
}
fn str_after(body: &str, from: usize, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let i = body[from..].find(&pat)? + from + pat.len();
    let rest = &body[i..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn parse_forecast(body: &str) -> Wx {
    let mut w = Wx::default();
    let Some(cur) = body.find("\"current\":{").map(|i| i + 11) else {
        return w;
    };
    w.temp = num_after(body, cur, "temperature_2m").unwrap_or(f64::NAN);
    w.feels = num_after(body, cur, "apparent_temperature").unwrap_or(f64::NAN);
    w.humidity = num_after(body, cur, "relative_humidity_2m").unwrap_or(f64::NAN);
    w.wind = num_after(body, cur, "wind_speed_10m").unwrap_or(f64::NAN);
    w.code = num_after(body, cur, "weather_code").unwrap_or(0.0) as i32;
    w.is_day = num_after(body, cur, "is_day").unwrap_or(1.0) > 0.5;
    let Some(hr) = body.find("\"hourly\":{").map(|i| i + 10) else {
        return w;
    };
    let times = num_array(body, hr, "time");
    let temps = num_array(body, hr, "temperature_2m");
    let codes = num_array(body, hr, "weather_code");
    let days = num_array(body, hr, "is_day");
    for i in 0..times.len().min(temps.len()).min(codes.len()) {
        w.hours.push(Hour {
            time: times[i] as i64,
            temp: temps[i],
            code: codes[i] as i32,
            is_day: days.get(i).copied().unwrap_or(1.0) > 0.5,
        });
    }
    let Some(dy) = body.find("\"daily\":{").map(|i| i + 9) else {
        return w;
    };
    let dtimes = num_array(body, dy, "time");
    let dcodes = num_array(body, dy, "weather_code");
    let his = num_array(body, dy, "temperature_2m_max");
    let los = num_array(body, dy, "temperature_2m_min");
    for i in 0..dtimes.len().min(dcodes.len()).min(his.len()).min(los.len()) {
        w.days.push(DayF { time: dtimes[i] as i64, hi: his[i], lo: los[i], code: dcodes[i] as i32 });
    }
    if let Some(d0) = w.days.first() {
        w.hi = d0.hi;
        w.lo = d0.lo;
    }
    w.ok = !w.temp.is_nan();
    w
}

// --- WinHttp ------------------------------------------------------------------
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn http_get(host: &str, path: &str, secure: bool) -> String {
    unsafe {
        let ses = WinHttpOpen(
            w!("C_Theme-Clima/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if ses.is_null() {
            return String::new();
        }
        let host_w = wide(host);
        let con = WinHttpConnect(ses, PCWSTR(host_w.as_ptr()), if secure { 443 } else { 80 }, 0);
        if con.is_null() {
            let _ = WinHttpCloseHandle(ses);
            return String::new();
        }
        let path_w = wide(path);
        let req = WinHttpOpenRequest(
            con,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) },
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(con);
            let _ = WinHttpCloseHandle(ses);
            return String::new();
        }
        let mut out = Vec::new();
        if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok()
        {
            let mut buf = vec![0u8; 8192];
            loop {
                let mut read: u32 = 0;
                if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).is_err() || read == 0 {
                    break;
                }
                out.extend_from_slice(&buf[..read as usize]);
            }
        }
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(con);
        let _ = WinHttpCloseHandle(ses);
        String::from_utf8_lossy(&out).to_string()
    }
}

fn fetch_forecast(hwnd: HWND, idx: usize, lat: String, lon: String) {
    let hwnd_addr = hwnd.0 as usize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_addr as *mut _);
        let path = format!(
            "/v1/forecast?latitude={}&longitude={}&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m&hourly=temperature_2m,weather_code,is_day&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset&timezone=auto&forecast_days=10&timeformat=unixtime",
            lat, lon
        );
        let body = http_get("api.open-meteo.com", &path, true);
        let wx = parse_forecast(&body);
        let raw = Box::into_raw(Box::new(wx));
        unsafe {
            let _ = PostMessageW(hwnd, WM_DATA, WPARAM(idx), LPARAM(raw as isize));
        }
    });
}

fn search_place(hwnd: HWND, q: String) {
    let hwnd_addr = hwnd.0 as usize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_addr as *mut _);
        let enc: String = q
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' {
                    (b as char).to_string()
                } else {
                    format!("%{:02X}", b)
                }
            })
            .collect();
        let path = format!("/v1/search?count=1&language=pt&name={}", enc);
        let body = http_get("geocoding-api.open-meteo.com", &path, true);
        let mut place = Place { name: String::new(), lat: String::new(), lon: String::new(), wx: Wx::default(), loading: false };
        if body.contains("\"results\"") {
            if let (Some(la), Some(lo)) = (num_after(&body, 0, "latitude"), num_after(&body, 0, "longitude")) {
                place.lat = format!("{:.4}", la);
                place.lon = format!("{:.4}", lo);
                place.name = str_after(&body, 0, "name").unwrap_or_default();
            }
        }
        let raw = Box::into_raw(Box::new(place));
        unsafe {
            let _ = PostMessageW(hwnd, WM_SEARCH, WPARAM(0), LPARAM(raw as isize));
        }
    });
}

/// Locate "Meu Local" once at startup: first try the WinRT
/// `Geolocator` (the system permission prompt is shown by
/// `RequestAccessAsync`), falling back to IP geolocation
/// (`ip-api.com`, plain HTTP — the free endpoint has no HTTPS).
/// The result is posted to the UI thread as `WM_GEO` with a boxed
/// `(lat, lon, city)`; nothing is posted when both fail.
fn locate(hwnd: HWND) {
    let hwnd_addr = hwnd.0 as usize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_addr as *mut _);
        let mut found: Option<(f64, f64, String)> = None;
        unsafe {
            if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                if let Ok(op) = Geolocator::RequestAccessAsync() {
                    // Poll the async operation (up to ~10 s).
                    let mut access = GeolocationAccessStatus::Unspecified;
                    for _ in 0..100 {
                        match op.Status() {
                            Ok(s) if s.0 == AsyncStatus::Completed.0 => {
                                if let Ok(a) = op.GetResults() {
                                    access = a;
                                }
                                break;
                            }
                            Ok(s) if s.0 == AsyncStatus::Error.0 || s.0 == AsyncStatus::Canceled.0 => break,
                            _ => std::thread::sleep(std::time::Duration::from_millis(100)),
                        }
                    }
                    if access.0 == GeolocationAccessStatus::Allowed.0 {
                        if let Ok(loc) = Geolocator::new() {
                            if let Ok(op) = loc.GetGeopositionAsync() {
                                for _ in 0..100 {
                                    match op.Status() {
                                        Ok(s) if s.0 == AsyncStatus::Completed.0 => break,
                                        Ok(s) if s.0 == AsyncStatus::Error.0 || s.0 == AsyncStatus::Canceled.0 => break,
                                        _ => std::thread::sleep(std::time::Duration::from_millis(100)),
                                    }
                                }
                                if let Ok(pos) = op.GetResults() {
                                    if let Ok(coord) = pos.Coordinate() {
                                        if let Ok(point) = coord.Point() {
                                            if let Ok(p) = point.Position() {
                                                found = Some((p.Latitude, p.Longitude, String::new()));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                RoUninitialize();
            }
        }
        if found.is_none() {
            let body = http_get("ip-api.com", "/json/?fields=status,lat,lon,city", false);
            if body.contains("\"status\":\"success\"") {
                if let (Some(la), Some(lo)) = (num_after(&body, 0, "lat"), num_after(&body, 0, "lon")) {
                    found = Some((la, lo, str_after(&body, 0, "city").unwrap_or_default()));
                }
            }
        }
        if let Some((la, lo, city)) = found {
            let raw = Box::into_raw(Box::new((la, lo, city)));
            unsafe {
                let _ = PostMessageW(hwnd, WM_GEO, WPARAM(0), LPARAM(raw as isize));
            }
        }
    });
}

// --- persistence --------------------------------------------------------------
fn data_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Shell")
}
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t")
}
fn unesc(s: &str) -> String {
    s.replace("\\t", "\t").replace("\\\\", "\\")
}

// --- UI state ------------------------------------------------------------------
struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    places: Vec<Place>,
    sel: usize,
    search: String,
    search_focus: bool,
    status: String,
}

impl UiState {
    fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::from("# Cidades do Clima (nome, latitude, longitude); a primeira vem dos Ajustes\n");
        for p in self.places.iter().skip(1) {
            out.push_str(&format!("C\t{}\t{}\t{}\n", esc(&p.name), p.lat, p.lon));
        }
        let _ = std::fs::write(dir.join("clima.txt"), out);
    }
    fn load(&mut self) {
        if let Ok(text) = std::fs::read_to_string(data_dir().join("clima.txt")) {
            for line in text.lines() {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 4 && f[0] == "C" {
                    self.places.push(Place { name: unesc(f[1]), lat: f[2].to_string(), lon: f[3].to_string(), wx: Wx::default(), loading: false });
                }
            }
        }
    }
}

struct UiCell(UnsafeCell<Option<UiState>>);
// SAFETY: only the UI thread touches the state, like the C++ globals.
unsafe impl Sync for UiCell {}
static G: OnceLock<UiCell> = OnceLock::new();
static mut GHWND: HWND = HWND(std::ptr::null_mut());

fn g_cell() -> &'static UnsafeCell<Option<UiState>> {
    &G.get_or_init(|| UiCell(UnsafeCell::new(None))).0
}
fn state() -> &'static mut UiState {
    unsafe { (*g_cell().get()).as_mut().expect("clima ui not initialised") }
}
fn has_state() -> bool {
    unsafe { (*g_cell().get()).is_some() }
}
fn hwnd() -> HWND {
    unsafe { GHWND }
}
fn invalidate() {
    unsafe {
        let _ = InvalidateRect(hwnd(), None, BOOL::from(false));
    }
}

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn in_rect(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}
fn text_format(st: &mut UiState, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let f = unsafe {
        st.dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )
    }
    .ok()?;
    st.fonts.insert(key, f.clone());
    Some(f)
}
fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    text: &str,
    r: &D2D_RECT_F,
    size: f32,
    bold: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, bold) else { return };
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(valign);
    }
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}
fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.FillRectangle(r, &br) };
}
fn fill_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.FillRoundedRectangle(&rr, &br) };
}
fn draw_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.DrawRoundedRectangle(&rr, &br, w, None) };
}
fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe {
        rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
    }
}
fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
}
fn fill_poly(rt: &ID2D1HwndRenderTarget, st: &mut UiState, pts: &[D2D_POINT_2F], color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let Ok(geo) = (unsafe { st.factory.CreatePathGeometry() }) else { return };
    let Ok(sink) = (unsafe { geo.Open() }) else { return };
    if let Some((first, rest)) = pts.split_first() {
        unsafe {
            sink.BeginFigure(*first, D2D1_FIGURE_BEGIN_FILLED);
            for p in rest {
                sink.AddLine(*p);
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
    }
    let _ = unsafe { sink.Close() };
    unsafe { rt.FillGeometry(&geo, &br, None) };
}

fn draw_cloud(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, s: f32, color: &D2D1_COLOR_F) {
    // Three overlapping ellipses + a base rect merge into a cloud.
    fill_ellipse(rt, cx - 0.20 * s, cy - 0.02 * s, 0.24 * s, 0.20 * s, color);
    fill_ellipse(rt, cx + 0.06 * s, cy - 0.14 * s, 0.26 * s, 0.24 * s, color);
    fill_ellipse(rt, cx + 0.28 * s, cy + 0.02 * s, 0.20 * s, 0.16 * s, color);
    fill_rect(rt, &rect(cx - 0.42 * s, cy - 0.02 * s, cx + 0.46 * s, cy + 0.20 * s), color);
}
fn draw_sun(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, s: f32, color: &D2D1_COLOR_F) {
    fill_ellipse(rt, cx, cy, 0.26 * s, 0.26 * s, color);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::PI / 4.0;
        let (dx, dy) = (a.cos(), a.sin());
        draw_line(rt, cx + dx * 0.36 * s, cy + dy * 0.36 * s, cx + dx * 0.50 * s, cy + dy * 0.50 * s, color, (s * 0.07).max(1.5));
    }
}
fn draw_moon(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, s: f32, color: &D2D1_COLOR_F, bg: &D2D1_COLOR_F) {
    // Crescent: a filled disc with a background-coloured disc cut out.
    fill_ellipse(rt, cx, cy, 0.28 * s, 0.28 * s, color);
    fill_ellipse(rt, cx + 0.14 * s, cy - 0.10 * s, 0.26 * s, 0.26 * s, bg);
}

/// Vector weather icon for a WMO weather code, drawn with Direct2D
/// shapes. `s` is the icon's bounding-box size; `bg` is the colour
/// behind the icon (only used to cut the moon crescent).
fn draw_wx_icon(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    code: i32,
    is_day: bool,
    cx: f32,
    cy: f32,
    s: f32,
    color: &D2D1_COLOR_F,
    bg: &D2D1_COLOR_F,
) {
    let rain = (51..=67).contains(&code) || (80..=82).contains(&code);
    let snow = (71..=77).contains(&code) || code == 85 || code == 86;
    let fog = code == 45 || code == 48;
    let storm = code >= 95;
    match code {
        0 => {
            if is_day {
                draw_sun(rt, cx, cy, s, color);
            } else {
                draw_moon(rt, cx, cy, s, color, bg);
            }
        }
        1 => {
            // Partly cloudy: small sun/moon top-right + cloud.
            if is_day {
                draw_sun(rt, cx + 0.28 * s, cy - 0.26 * s, s * 0.55, color);
            } else {
                draw_moon(rt, cx + 0.28 * s, cy - 0.26 * s, s * 0.55, color, bg);
            }
            draw_cloud(rt, cx - 0.06 * s, cy + 0.10 * s, s * 0.8, color);
        }
        _ => {
            draw_cloud(rt, cx, cy - 0.08 * s, s, color);
            if rain {
                for i in 0..3 {
                    let dx = (i as f32 - 1.0) * 0.24 * s;
                    draw_line(rt, cx + dx, cy + 0.24 * s, cx + dx - 0.06 * s, cy + 0.42 * s, color, (s * 0.07).max(1.5));
                }
            } else if snow {
                for i in 0..3 {
                    let dx = (i as f32 - 1.0) * 0.26 * s;
                    fill_ellipse(rt, cx + dx, cy + 0.32 * s, 0.05 * s, 0.05 * s, color);
                }
            } else if fog {
                for i in 0..3 {
                    let yy = cy + (0.22 + i as f32 * 0.10) * s;
                    draw_line(rt, cx - 0.34 * s, yy, cx + 0.34 * s, yy, color, (s * 0.05).max(1.0));
                }
            } else if storm {
                let pts = [
                    D2D_POINT_2F { x: cx + 0.08 * s, y: cy + 0.16 * s },
                    D2D_POINT_2F { x: cx - 0.10 * s, y: cy + 0.46 * s },
                    D2D_POINT_2F { x: cx + 0.04 * s, y: cy + 0.46 * s },
                    D2D_POINT_2F { x: cx - 0.06 * s, y: cy + 0.72 * s },
                    D2D_POINT_2F { x: cx + 0.16 * s, y: cy + 0.40 * s },
                    D2D_POINT_2F { x: cx + 0.02 * s, y: cy + 0.40 * s },
                ];
                fill_poly(rt, st, &pts, color);
            }
        }
    }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

fn sky_colors(w: &Wx) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let cloudy = w.code >= 3;
    let rain = w.code >= 51;
    if !w.is_day {
        (rgb(16, 24, 48), rgb(38, 48, 80))
    } else if rain {
        (rgb(70, 84, 104), rgb(110, 124, 140))
    } else if cloudy {
        (rgb(92, 120, 150), rgb(140, 160, 182))
    } else {
        (rgb(56, 130, 200), rgb(120, 180, 230))
    }
}

fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: cw as u32, height: ch as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { st.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match &st.rt {
        Some(rt) => rt.clone(),
        None => return,
    };
    let white = rgb(255, 255, 255);
    let dim = rgba(255, 255, 255, 0.75);
    let sub_dark = rgba(0, 0, 0, 0.55);
    let line = rgba(0, 0, 0, 0.10);
    let side_bg = rgb(246, 246, 248);
    let text = rgb(28, 28, 30);
    let accent = rgb(10, 132, 255);
    let sel_bg = rgba(10, 132, 255, 0.12);
    unsafe { rt.BeginDraw() };
    // sky
    let place = st.places.get(st.sel).cloned().unwrap_or(Place { name: "—".into(), lat: String::new(), lon: String::new(), wx: Wx::default(), loading: false });
    let (sky_a, sky_b) = sky_colors(&place.wx);
    fill_rect(&rt, &rect(0.0, 0.0, cw, ch), &sky_a);
    fill_rect(&rt, &rect(0.0, ch * 0.45, cw, ch), &sky_b);
    // sidebar
    fill_rect(&rt, &rect(0.0, 0.0, SIDE, ch), &side_bg);
    draw_line(&rt, SIDE, 0.0, SIDE, ch, &line, 1.0);
    let sr = rect(12.0, 12.0, SIDE - 12.0, 40.0);
    fill_rounded(&rt, &sr, 7.0, &rgb(255, 255, 255));
    draw_rounded(&rt, &sr, 7.0, &line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(&rt, st, &q, &rect(24.0, 12.0, SIDE - 20.0, 40.0), 13.0, false, if st.search.is_empty() { &sub_dark } else { &text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut y = 56.0;
    let places = st.places.clone();
    for (i, p) in places.iter().enumerate() {
        let r = rect(8.0, y, SIDE - 8.0, y + 46.0);
        if st.sel == i {
            fill_rounded(&rt, &r, 8.0, &sel_bg);
        }
        let name = if i == 0 { "Meu Local".to_string() } else { p.name.clone() };
        draw_text(&rt, st, &name, &rect(20.0, y + 4.0, SIDE - 88.0, y + 26.0), 14.0, st.sel == i, &text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let temp = if p.wx.ok {
            format!("{}°", p.wx.temp.round() as i32)
        } else if p.loading {
            "…".to_string()
        } else {
            "—".to_string()
        };
        draw_text(&rt, st, &temp, &rect(SIDE - 56.0, y + 4.0, SIDE - 16.0, y + 26.0), 14.0, false, &text, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        if p.wx.ok {
            draw_wx_icon(&rt, st, p.wx.code, p.wx.is_day, SIDE - 72.0, y + 23.0, 20.0, &text, &side_bg);
        }
        if !p.wx.ok && !p.loading {
            draw_text(&rt, st, "sem dados", &rect(20.0, y + 24.0, SIDE - 16.0, y + 42.0), 11.0, false, &sub_dark, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else {
            draw_text(&rt, st, cond_text(p.wx.code), &rect(20.0, y + 24.0, SIDE - 16.0, y + 42.0), 11.0, false, &sub_dark, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        y += 48.0;
    }
    if !st.status.is_empty() {
        let status = st.status.clone();
        draw_text(&rt, st, &status, &rect(16.0, ch - 36.0, SIDE - 16.0, ch - 12.0), 11.0, false, &sub_dark, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    // main
    let x0 = SIDE + 28.0;
    if !place.wx.ok {
        draw_text(&rt, st, if place.loading { "Carregando…" } else { "Sem conexão com o serviço do tempo." }, &rect(x0, 120.0, cw - 28.0, 160.0), 16.0, false, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(&rt, st, &place.name, &rect(x0, 160.0, cw - 28.0, 190.0), 20.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = unsafe { rt.EndDraw(None, None) };
        return;
    }
    let w = &place.wx;
    draw_wx_icon(&rt, st, w.code, w.is_day, cw - 110.0, 92.0, 110.0, &white, &sky_a);
    draw_text(&rt, st, &format!("{}°", w.temp.round() as i32), &rect(x0, 30.0, cw - 28.0, 130.0), 72.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    draw_text(&rt, st, cond_text(w.code), &rect(x0, 128.0, cw - 28.0, 158.0), 18.0, false, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(&rt, st, &place.name, &rect(x0, 158.0, cw - 28.0, 188.0), 20.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(&rt, st, &format!("Máx.: {}°  Mín.: {}°", w.hi.round() as i32, w.lo.round() as i32), &rect(x0, 188.0, cw - 28.0, 212.0), 13.0, false, &dim, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    // cards row
    let card_y = 232.0;
    let card_w = (cw - x0 - 28.0 - 2.0 * 12.0) / 3.0;
    let cards = [
        ("SENSAÇÃO", format!("{}°", w.feels.round() as i32), if w.feels < w.temp - 1.0 { "O vento deixa mais frio do que a temperatura real." } else if w.feels > w.temp + 1.0 { "A umidade deixa mais quente do que a temperatura real." } else { "Parecida com a temperatura real." }.to_string()),
        ("VENTO", format!("{:.0} km/h", w.wind), "Velocidade do vento a 10 m.".to_string()),
        ("UMIDADE", format!("{:.0}%", w.humidity), "Umidade relativa do ar.".to_string()),
    ];
    for (i, (head, val, sub)) in cards.iter().enumerate() {
        let cx = x0 + i as f32 * (card_w + 12.0);
        let r = rect(cx, card_y, cx + card_w, card_y + 110.0);
        fill_rounded(&rt, &r, 12.0, &rgba(255, 255, 255, 0.16));
        draw_text(&rt, st, head, &rect(cx + 14.0, card_y + 10.0, cx + card_w - 14.0, card_y + 28.0), 11.0, true, &dim, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(&rt, st, val, &rect(cx + 14.0, card_y + 30.0, cx + card_w - 14.0, card_y + 66.0), 26.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(&rt, st, sub, &rect(cx + 14.0, card_y + 68.0, cx + card_w - 14.0, card_y + 104.0), 11.0, false, &dim, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    }
    // hourly strip
    let hy = card_y + 130.0;
    draw_text(&rt, st, "Condições", &rect(x0, hy, cw - 28.0, hy + 22.0), 14.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(&rt, st, "Temperatura (°C)", &rect(x0, hy + 22.0, cw - 28.0, hy + 40.0), 11.0, false, &dim, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let n = w.hours.len().min(12);
    if n > 0 {
        let colw = (cw - x0 - 28.0) / n as f32;
        for i in 0..n {
            let h = &w.hours[i];
            let hx = x0 + i as f32 * colw;
            let hh = ((h.time / 3600) % 24 + 24) % 24;
            let label = if i == 0 { "Agora".to_string() } else { format!("{:02}h", hh) };
            draw_wx_icon(&rt, st, h.code, h.is_day, hx + colw / 2.0, hy + 54.0, 18.0, &white, &sky_b);
            draw_text(&rt, st, &label, &rect(hx, hy + 66.0, hx + colw, hy + 82.0), 11.0, false, &white, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(&rt, st, &format!("{}°", h.temp.round() as i32), &rect(hx, hy + 82.0, hx + colw, hy + 102.0), 14.0, true, &white, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(&rt, st, cond_text(h.code), &rect(hx, hy + 102.0, hx + colw, hy + 118.0), 10.0, false, &dim, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        }
    }
    // 10-day forecast
    let fy = hy + 132.0;
    draw_text(&rt, st, "Previsão para 10 dias", &rect(x0, fy, cw - 28.0, fy + 22.0), 14.0, true, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut dy = fy + 26.0;
    let days = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];
    for d in w.days.iter().take(10) {
        if dy > ch - 20.0 {
            break;
        }
        let wd = (((d.time / 86400) + 4) % 7 + 7) % 7;
        draw_text(&rt, st, days[wd as usize], &rect(x0, dy, x0 + 60.0, dy + 20.0), 12.0, false, &white, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_wx_icon(&rt, st, d.code, w.is_day, x0 + 84.0, dy + 10.0, 16.0, &white, &sky_b);
        draw_text(&rt, st, cond_text(d.code), &rect(x0 + 108.0, dy, x0 + 300.0, dy + 20.0), 12.0, false, &dim, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(&rt, st, &format!("{}°", d.lo.round() as i32), &rect(x0 + 310.0, dy, x0 + 360.0, dy + 20.0), 12.0, false, &dim, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        // range bar
        let bar_x = x0 + 370.0;
        let bar_w = (cw - 28.0 - bar_x - 60.0).max(40.0);
        let lo_f = (((d.lo + 10.0) / 50.0).clamp(0.0, 1.0)) as f32;
        let hi_f = (((d.hi + 10.0) / 50.0).clamp(0.0, 1.0)) as f32;
        fill_rounded(&rt, &rect(bar_x, dy + 7.0, bar_x + bar_w, dy + 13.0), 3.0, &rgba(255, 255, 255, 0.25));
        fill_rounded(&rt, &rect(bar_x + bar_w * lo_f, dy + 7.0, bar_x + bar_w * hi_f, dy + 13.0), 3.0, &rgba(255, 204, 0, 0.9));
        draw_text(&rt, st, &format!("{}°", d.hi.round() as i32), &rect(cw - 80.0, dy, cw - 28.0, dy + 20.0), 12.0, true, &white, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        dy += 22.0;
    }
    let _ = accent;
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    if x < SIDE {
        if in_rect(&rect(12.0, 12.0, SIDE - 12.0, 40.0), x, y) {
            st.search_focus = true;
            invalidate();
            return;
        }
        let mut py = 56.0;
        for i in 0..st.places.len() {
            if in_rect(&rect(8.0, py, SIDE - 8.0, py + 46.0), x, y) {
                st.sel = i;
                let (lat, lon) = (st.places[i].lat.clone(), st.places[i].lon.clone());
                if !st.places[i].wx.ok && !st.places[i].loading {
                    st.places[i].loading = true;
                    fetch_forecast(hwnd(), i, lat, lon);
                }
                invalidate();
                return;
            }
            py += 48.0;
        }
    }
    st.search_focus = false;
    invalidate();
}

fn on_char(c: char) {
    let st = state();
    if st.search_focus {
        match c {
            '\u{8}' => {
                st.search.pop();
            }
            '\r' => {
                let q = st.search.trim().to_string();
                st.search_focus = false;
                if !q.is_empty() {
                    st.status = "Procurando…".to_string();
                    search_place(hwnd(), q);
                    st.search.clear();
                }
            }
            c if !c.is_control() => st.search.push(c),
            _ => {}
        }
        invalidate();
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd0 = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            WINDOW_TITLE,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            HEIGHT,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        GHWND = hwnd0;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            places: vec![Place { name: "London".into(), lat: "51.5072".into(), lon: "-0.1276".into(), wx: Wx::default(), loading: true }],
            sel: 0,
            search: String::new(),
            search_focus: false,
            status: String::new(),
        };
        st.load();
        *g_cell().get() = Some(st);
        {
            let st = state();
            let (lat, lon) = (st.places[0].lat.clone(), st.places[0].lon.clone());
            fetch_forecast(hwnd0, 0, lat, lon);
        }
        // "Meu Local": try the real GPS first (WinRT Geolocator),
        // with an IP-geolocation fallback; London stays the default
        // if both fail.
        locate(hwnd0);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_GEO => {
                if has_state() {
                    let raw = lparam.0 as *mut (f64, f64, String);
                    if !raw.is_null() {
                        let (la, lo, city) = *Box::from_raw(raw);
                        let st = state();
                        if !st.places.is_empty() {
                            st.places[0].lat = format!("{:.4}", la);
                            st.places[0].lon = format!("{:.4}", lo);
                            if !city.is_empty() {
                                st.places[0].name = city;
                            }
                            st.places[0].wx = Wx::default();
                            st.places[0].loading = true;
                            let (lat, lon) = (st.places[0].lat.clone(), st.places[0].lon.clone());
                            fetch_forecast(hwnd, 0, lat, lon);
                        }
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_DATA => {
                if has_state() {
                    let idx = wparam.0;
                    let raw = lparam.0 as *mut Wx;
                    if !raw.is_null() {
                        let wx = *Box::from_raw(raw);
                        let st = state();
                        if let Some(p) = st.places.get_mut(idx) {
                            p.wx = wx;
                            p.loading = false;
                        }
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_SEARCH => {
                if has_state() {
                    let raw = lparam.0 as *mut Place;
                    if !raw.is_null() {
                        let place = *Box::from_raw(raw);
                        let st = state();
                        if !place.name.is_empty() {
                            st.places.push(place);
                            let idx = st.places.len() - 1;
                            st.sel = idx;
                            let (lat, lon) = (st.places[idx].lat.clone(), st.places[idx].lon.clone());
                            st.places[idx].loading = true;
                            st.status = String::new();
                            st.save();
                            fetch_forecast(hwnd, idx, lat, lon);
                        } else {
                            st.status = "Cidade não encontrada.".to_string();
                        }
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                if has_state() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    render(hwnd);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                if has_state() {
                    state().save();
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                if has_state() {
                    let st = state();
                    if let Some(rt) = &st.rt {
                        let w = (lparam.0 as u32 & 0xffff) as u32;
                        let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                        let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                    invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if has_state() {
                    state().rt = None;
                    invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    on_click(x, y);
                }
                LRESULT(0)
            }
            WM_CHAR => {
                if has_state() {
                    if let Some(c) = char::from_u32(wparam.0 as u32) {
                        on_char(c);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if has_state() {
                    let st = state();
                    if wparam.0 as u32 == 0x1B {
                        st.search_focus = false;
                        st.search.clear();
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
