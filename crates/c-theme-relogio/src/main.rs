#![windows_subsystem = "windows"]

//! C_Theme Relógio — port of `src/relogio/main.cpp` (+ `mapa_mundi.inc`).
//!
//! Real Win32 window + Direct2D (`ID2D1HwndRenderTarget`) scene with the
//! four tabs of the original: Relógio Mundial (world map with the real
//! day/night terminator, city pins and analog-dial cards), Alarmes
//! (add / toggle / edit / repeat / delete, persisted), Cronômetro
//! (stopwatch with laps) and Timer (presets, start/pause/cancel).
//!
//! - City times use the real Windows time-zone database
//!   (`EnumDynamicTimeZoneInformation` +
//!   `SystemTimeToTzSpecificLocalTimeEx`); sunrise/sunset use the same
//!   solar math as the C++ (`SunTimes`).
//! - The world map is the original 1-bit 768×375 bitmap from
//!   `src/relogio/mapa_mundi.inc`, ported to `src/mapa_mundi.rs`.
//! - Alarms/cities persist in `%APPDATA%\Shell\relogio.txt` in the exact
//!   `W`/`C`/`A` format of the C++ `Save()`/`Load()`.
//! - Single instance (`C_ThemeRelogioUmaJanela` mutex); a second launch
//!   forwards the requested tab via the `C_ThemeRelogioAba` message.
//!
//! Differences from the C++ original, documented:
//! - "Outra Cidade…" searches the 34 built-in cities first, then
//!   queries `geocoding-api.open-meteo.com` over WinHTTP (like the
//!   C++ `FindCity`) and converts the IANA zone via `icu.dll`
//!   (`ucal_getWindowsTimeZoneID`, like the C++ `CityFound`); the
//!   found city is added as a custom city and persisted. If the
//!   network lookup or the conversion fails, "Cidade não
//!   encontrada." is shown.
//! - Inline text fields (city search, alarm time/label) are real child
//!   `EDIT` controls, as in the C++ `FieldOpen`, instead of the shared
//!   `app2d` field helper.

mod mapa_mundi;

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::{
    core::{s, w, PCWSTR},
    Win32::{
        Foundation::{
            GetLastError, FILETIME, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME,
            WPARAM, ERROR_ALREADY_EXISTS,
        },
        Graphics::Direct2D::{
            D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
            ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
            D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
            D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE,
            D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
        },
        Graphics::Direct2D::Common::{
            D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE,
            D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
            D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
            D2D1_PIXEL_FORMAT,
        },
        Graphics::DirectWrite::{
            DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_WEIGHT,
            DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_MEDIUM,
            DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
            DWRITE_PARAGRAPH_ALIGNMENT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_WORD_WRAPPING_WRAP,
        },
        Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, InvalidateRect, PAINTSTRUCT},
        Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC},
        Networking::WinHttp::*,
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
        System::SystemInformation::{GetLocalTime, GetSystemTime},
        System::Threading::CreateMutexW,
        System::Time::{DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx},
        UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SPACE},
        UI::Shell::{DefSubclassProc, SetWindowSubclass},
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("RelogioJanela");
const WINDOW_TITLE: PCWSTR = w!("Relógio");
const WIDTH: i32 = 1046;
const HEIGHT: i32 = 768;
const TB: f32 = 52.0;
const CUSTOM0: i32 = 1000;
const WM_CITYFOUND: u32 = WM_APP + 5;

// -- cities (CITIES + COORDS from src/relogio/main.cpp) ----------------------

struct City {
    name: &'static str,
    tz: &'static str,
    lat: f64,
    lon: f64,
}

const CITIES: &[City] = &[
    City { name: "São Paulo", tz: "E. South America Standard Time", lat: -23.55, lon: -46.63 },
    City { name: "Rio de Janeiro", tz: "E. South America Standard Time", lat: -22.91, lon: -43.17 },
    City { name: "Manaus", tz: "SA Western Standard Time", lat: -3.12, lon: -60.02 },
    City { name: "Fortaleza", tz: "SA Eastern Standard Time", lat: -3.73, lon: -38.53 },
    City { name: "Lisboa", tz: "GMT Standard Time", lat: 38.72, lon: -9.14 },
    City { name: "Londres", tz: "GMT Standard Time", lat: 51.51, lon: -0.13 },
    City { name: "Paris", tz: "Romance Standard Time", lat: 48.86, lon: 2.35 },
    City { name: "Berlim", tz: "W. Europe Standard Time", lat: 52.52, lon: 13.40 },
    City { name: "Madri", tz: "Romance Standard Time", lat: 40.42, lon: -3.70 },
    City { name: "Roma", tz: "W. Europe Standard Time", lat: 41.90, lon: 12.50 },
    City { name: "Atenas", tz: "GTB Standard Time", lat: 37.98, lon: 23.73 },
    City { name: "Istambul", tz: "Turkey Standard Time", lat: 41.01, lon: 28.98 },
    City { name: "Moscou", tz: "Russian Standard Time", lat: 55.76, lon: 37.62 },
    City { name: "Dubai", tz: "Arabian Standard Time", lat: 25.20, lon: 55.27 },
    City { name: "Mumbai", tz: "India Standard Time", lat: 19.08, lon: 72.88 },
    City { name: "Singapura", tz: "Singapore Standard Time", lat: 1.35, lon: 103.82 },
    City { name: "Pequim", tz: "China Standard Time", lat: 39.90, lon: 116.41 },
    City { name: "Tóquio", tz: "Tokyo Standard Time", lat: 35.68, lon: 139.69 },
    City { name: "Seul", tz: "Korea Standard Time", lat: 37.57, lon: 126.98 },
    City { name: "Sydney", tz: "AUS Eastern Standard Time", lat: -33.87, lon: 151.21 },
    City { name: "Auckland", tz: "New Zealand Standard Time", lat: -36.85, lon: 174.76 },
    City { name: "Honolulu", tz: "Hawaiian Standard Time", lat: 21.31, lon: -157.86 },
    City { name: "Los Angeles", tz: "Pacific Standard Time", lat: 34.05, lon: -118.24 },
    City { name: "Denver", tz: "Mountain Standard Time", lat: 39.74, lon: -104.99 },
    City { name: "Chicago", tz: "Central Standard Time", lat: 41.88, lon: -87.63 },
    City { name: "Nova York", tz: "Eastern Standard Time", lat: 40.71, lon: -74.01 },
    City { name: "Cidade do México", tz: "Central Standard Time (Mexico)", lat: 19.43, lon: -99.13 },
    City { name: "Bogotá", tz: "SA Pacific Standard Time", lat: 4.71, lon: -74.07 },
    City { name: "Buenos Aires", tz: "Argentina Standard Time", lat: -34.60, lon: -58.38 },
    City { name: "Santiago", tz: "Pacific SA Standard Time", lat: -33.45, lon: -70.67 },
    City { name: "Joanesburgo", tz: "South Africa Standard Time", lat: -26.20, lon: 28.05 },
    City { name: "Cairo", tz: "Egypt Standard Time", lat: 30.04, lon: 31.24 },
    City { name: "Nairóbi", tz: "E. Africa Standard Time", lat: -1.29, lon: 36.82 },
    City { name: "UTC", tz: "UTC", lat: 51.48, lon: 0.0 },
];

// -- small Direct2D helpers (same scaffold as the other app ports) ----------

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn dark_mode() -> bool {
    unsafe {
        let mut data: u32 = 1;
        let mut len = std::mem::size_of::<u32>() as u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut len),
        );
        r.0 == 0 && data == 0
    }
}

fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}

fn text_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let f = unsafe {
        dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )
    }
    .ok()?;
    unsafe {
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(valign);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    Some(f)
}

fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    dw: &IDWriteFactory,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
    r: D2D_RECT_F,
    color: &D2D1_COLOR_F,
) {
    let Some(fmt) = text_format(dw, size, weight, align, valign) else { return };
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, &r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}

fn text_width(dw: &IDWriteFactory, s: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> f32 {
    let Some(fmt) = text_format(dw, size, weight, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR) else {
        return s.chars().count() as f32 * size * 0.55;
    };
    let utf16: Vec<u16> = s.encode_utf16().collect();
    let Ok(layout) = (unsafe { dw.CreateTextLayout(&utf16, &fmt, 10000.0, 1000.0) }) else {
        return s.chars().count() as f32 * size * 0.55;
    };
    let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
    if unsafe { layout.GetMetrics(&mut m) }.is_err() {
        return s.chars().count() as f32 * size * 0.55;
    }
    m.width
}

fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        unsafe { rt.FillRectangle(r, &br) };
    }
}

fn fill_round(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
        unsafe { rt.FillRoundedRectangle(&rr, &br) };
    }
}

fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
        unsafe { rt.FillEllipse(&e, &br) };
    }
}

fn draw_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
        unsafe { rt.DrawEllipse(&e, &br, w, None) };
    }
}

fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        unsafe {
            rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
        }
    }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

// -- state ------------------------------------------------------------------

const H_TAB: i32 = 1;
const H_ADD: i32 = 2;
const H_WORLD: i32 = 3;
const H_ALARM: i32 = 4;
const H_ALARMTIME: i32 = 5;
const H_SWITCH: i32 = 6;
const H_SW_A: i32 = 7;
const H_SW_B: i32 = 8;
const H_TM_PRESET: i32 = 9;
const H_TM_MINUS: i32 = 10;
const H_TM_PLUS: i32 = 11;
const H_TM_A: i32 = 12;
const H_TM_B: i32 = 13;

#[derive(Clone, Copy)]
struct Hit {
    kind: i32,
    arg: i32,
    r: D2D_RECT_F,
}

#[derive(Clone)]
struct Custom {
    name: String,
    tz: String,
}

#[derive(Clone)]
struct Alarm {
    id: i32,
    hh: i32,
    mm: i32,
    on: bool,
    label: String,
    days: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum FieldKind {
    CitySearch,
    AlarmTime,
    AlarmLabel,
}

struct Field {
    hwnd: HWND,
    kind: FieldKind,
    arg: i32,
}

struct State {
    factory: Option<ID2D1Factory>,
    dw: Option<IDWriteFactory>,
    rt: Option<ID2D1HwndRenderTarget>,
    tab: usize,
    world: Vec<i32>,
    custom: Vec<Custom>,
    alarms: Vec<Alarm>,
    next_id: i32,
    sw_run: bool,
    sw_start: Instant,
    sw_acc: Duration,
    laps: Vec<u64>,
    tm_min: i32,
    tm_run: bool,
    tm_paused: bool,
    tm_end: Instant,
    tm_left: Duration,
    hits: Vec<Hit>,
    map_bitmap: Option<ID2D1Bitmap>,
    tz_cache: Vec<(String, DYNAMIC_TIME_ZONE_INFORMATION)>,
    tz_missing: Vec<String>,
    field: Option<Field>,
    field_busy: bool,
    last_alarm_min: i32,
    msg_aba: u32,
    hwnd: HWND,
}

impl State {
    fn new() -> Self {
        Self {
            factory: None,
            dw: None,
            rt: None,
            tab: 0,
            world: vec![0, 5, 25, 17],
            custom: Vec::new(),
            alarms: Vec::new(),
            next_id: 1,
            sw_run: false,
            sw_start: Instant::now(),
            sw_acc: Duration::ZERO,
            laps: Vec::new(),
            tm_min: 5,
            tm_run: false,
            tm_paused: false,
            tm_end: Instant::now(),
            tm_left: Duration::ZERO,
            hits: Vec::new(),
            map_bitmap: None,
            tz_cache: Vec::new(),
            tz_missing: Vec::new(),
            field: None,
            field_busy: false,
            last_alarm_min: -1,
            msg_aba: 0,
            hwnd: HWND::default(),
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

// `DYNAMIC_TIME_ZONE_INFORMATION` / COM objects are not `Send`/`Sync`, but
// every access happens on the single UI thread (window proc + `main`).
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}

fn data_path() -> std::path::PathBuf {
    let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    p.push("Shell");
    p.push("relogio.txt");
    p
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn save(st: &State) {
    let mut out = String::from("# Relógio do C_Theme: W = cidade do Relógio Mundial, C = cidade própria (nome, fuso do Windows), A = alarme (id, hora, minuto, ligado, nome, dias)\n");
    for c in &st.custom {
        out.push_str(&format!("C\t{}\t{}\n", esc(&c.name), c.tz));
    }
    for i in &st.world {
        out.push_str(&format!("W\t{}\n", i));
    }
    for a in &st.alarms {
        out.push_str(&format!("A\t{}\t{}\t{}\t{}\t{}\t{}\n", a.id, a.hh, a.mm, if a.on { 1 } else { 0 }, esc(&a.label), a.days));
    }
    if let Some(parent) = data_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(data_path(), out);
}

fn load(st: &mut State) {
    let text = std::fs::read_to_string(data_path()).unwrap_or_default();
    st.world.clear();
    st.alarms.clear();
    st.custom.clear();
    let mut any = false;
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() >= 3 && f[0] == "C" {
            st.custom.push(Custom { name: unesc(f[1]), tz: f[2].to_string() });
        }
    }
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() >= 2 && f[0] == "W" {
            if let Ok(i) = f[1].parse::<i32>() {
                if (0..CITIES.len() as i32).contains(&i)
                    || (CUSTOM0..CUSTOM0 + st.custom.len() as i32).contains(&i)
                {
                    st.world.push(i);
                    any = true;
                }
            }
        } else if f.len() >= 7 && f[0] == "A" {
            let id = f[1].parse().unwrap_or(0);
            st.alarms.push(Alarm {
                id,
                hh: f[2].parse().unwrap_or(0),
                mm: f[3].parse().unwrap_or(0),
                on: f[4] == "1",
                label: unesc(f[5]),
                days: f[6].parse().unwrap_or(0),
            });
            st.next_id = st.next_id.max(id + 1);
        }
    }
    if !any && st.world.is_empty() {
        st.world = vec![0, 5, 25, 17];
    }
}

// -- time zones -------------------------------------------------------------

fn tz_key_name(d: &DYNAMIC_TIME_ZONE_INFORMATION) -> String {
    let end = d.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(d.TimeZoneKeyName.len());
    String::from_utf16_lossy(&d.TimeZoneKeyName[..end])
}

fn tz_info(st: &mut State, name: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    if let Some((_, d)) = st.tz_cache.iter().find(|(n, _)| n == name) {
        return Some(*d);
    }
    if st.tz_missing.iter().any(|n| n == name) {
        return None;
    }
    let mut k: u32 = 0;
    loop {
        let mut d: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let r = unsafe { EnumDynamicTimeZoneInformation(k, &mut d) };
        if r != 0 {
            break;
        }
        k += 1;
        if tz_key_name(&d) == name {
            st.tz_cache.push((name.to_string(), d));
            return Some(d);
        }
    }
    st.tz_missing.push(name.to_string());
    None
}

fn city_tz(st: &State, i: i32) -> String {
    if i >= CUSTOM0 {
        st.custom.get((i - CUSTOM0) as usize).map(|c| c.tz.clone()).unwrap_or_default()
    } else {
        CITIES.get(i as usize).map(|c| c.tz.to_string()).unwrap_or_default()
    }
}

fn city_name(st: &State, i: i32) -> String {
    if i >= CUSTOM0 {
        st.custom.get((i - CUSTOM0) as usize).map(|c| c.name.clone()).unwrap_or_default()
    } else {
        CITIES.get(i as usize).map(|c| c.name.to_string()).unwrap_or_default()
    }
}

fn city_time(st: &mut State, i: i32) -> Option<SYSTEMTIME> {
    let name = city_tz(st, i);
    let d = tz_info(st, &name)?;
    let utc = unsafe { GetSystemTime() };
    let mut out = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&d), &utc, &mut out) }.ok()?;
    Some(out)
}

fn filetime_u64(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

fn sub_solar() -> (f64, f64) {
    let u = unsafe { GetSystemTime() };
    let mut f = FILETIME::default();
    let _ = unsafe { SystemTimeToFileTime(&u, &mut f) };
    let jan = SYSTEMTIME { wYear: u.wYear, wMonth: 1, wDayOfWeek: 0, wDay: 1, wHour: 0, wMinute: 0, wSecond: 0, wMilliseconds: 0 };
    let mut fj = FILETIME::default();
    let _ = unsafe { SystemTimeToFileTime(&jan, &mut fj) };
    let day = (filetime_u64(f).saturating_sub(filetime_u64(fj))) as f64 / 864e9;
    let decl = 23.44 * (2.0 * std::f64::consts::PI * (284.0 + day) / 365.0).sin();
    let h = u.wHour as f64 + u.wMinute as f64 / 60.0 + u.wSecond as f64 / 3600.0;
    (decl, -15.0 * (h - 12.0))
}

fn sun_times(lat: f64, lon: f64, utc_offset_h: f64) -> Option<(f64, f64)> {
    let pi = std::f64::consts::PI;
    let u = unsafe { GetSystemTime() };
    let mut fu = FILETIME::default();
    let _ = unsafe { SystemTimeToFileTime(&u, &mut fu) };
    let jan = SYSTEMTIME { wYear: u.wYear, wMonth: 1, wDayOfWeek: 0, wDay: 1, wHour: 0, wMinute: 0, wSecond: 0, wMilliseconds: 0 };
    let mut fj = FILETIME::default();
    let _ = unsafe { SystemTimeToFileTime(&jan, &mut fj) };
    let n = (filetime_u64(fu).saturating_sub(filetime_u64(fj))) as f64 / 864e9 + 1.0;
    let decl = 23.44 * (2.0 * pi * (284.0 + n) / 365.0).sin() * pi / 180.0;
    let b = 2.0 * pi * (n - 81.0) / 364.0;
    let eot = 9.87 * (2.0 * b).sin() - 7.53 * b.cos() - 1.5 * b.sin();
    let c = ((-0.83f64 * pi / 180.0).sin() - (lat * pi / 180.0).sin() * decl.sin())
        / ((lat * pi / 180.0).cos() * decl.cos());
    if c < -1.0 || c > 1.0 {
        return None;
    }
    let h0 = c.acos() * 180.0 / pi / 15.0;
    let noon = 12.0 - lon / 15.0 - eot / 60.0 + utc_offset_h;
    let rise = (noon - h0 + 48.0) % 24.0;
    let set = (noon + h0 + 48.0) % 24.0;
    Some((rise, set))
}

// -- stopwatch / timer ------------------------------------------------------

fn sw_now_ms(st: &State) -> u64 {
    let mut ms = st.sw_acc.as_millis() as u64;
    if st.sw_run {
        ms += st.sw_start.elapsed().as_millis() as u64;
    }
    ms
}

fn fmt_time(ms: u64, cs: bool) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else if cs {
        format!("{:02}:{:02},{:02}", s / 60, s % 60, ms / 10 % 100)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn tm_left_ms(st: &State) -> u64 {
    if !st.tm_run {
        return st.tm_min as u64 * 60000;
    }
    if st.tm_paused {
        return st.tm_left.as_millis() as u64;
    }
    st.tm_end.saturating_duration_since(Instant::now()).as_millis() as u64
}

// -- D2D setup --------------------------------------------------------------

fn ensure_rt(hwnd: HWND, st: &mut State) {
    if st.factory.is_none() {
        st.factory = unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok();
        st.dw = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }.ok();
    }
    if st.rt.is_some() {
        return;
    }
    let (Some(factory), Some(_)) = (st.factory.clone(), st.dw.clone()) else { return };
    let (cw, ch) = client_size(hwnd);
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
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

fn map_bitmap(rt: &ID2D1HwndRenderTarget) -> Option<ID2D1Bitmap> {
    let mut px = vec![0u8; mapa_mundi::MAPA_W * mapa_mundi::MAPA_H * 4];
    for y in 0..mapa_mundi::MAPA_H {
        for x in 0..mapa_mundi::MAPA_W {
            if mapa_mundi::MAPA_BITS[y * (mapa_mundi::MAPA_W / 8) + x / 8] & (0x80 >> (x % 8)) != 0 {
                let p = &mut px[(y * mapa_mundi::MAPA_W + x) * 4..];
                p[0] = 63;
                p[1] = 63;
                p[2] = 63;
                p[3] = 255;
            }
        }
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U { width: mapa_mundi::MAPA_W as u32, height: mapa_mundi::MAPA_H as u32 },
            Some(px.as_ptr() as *const core::ffi::c_void),
            (mapa_mundi::MAPA_W * 4) as u32,
            &props,
        )
        .ok()
    }
}

fn button(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, r: D2D_RECT_F, label: &str, kind: i32, arg: i32, bg: D2D1_COLOR_F, fg: D2D1_COLOR_F) {
    let rad = (r.bottom - r.top) / 2.0;
    fill_round(rt, &r, rad, &bg);
    draw_text(rt, dw, label, 15.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, r, &fg);
    st.hits.push(Hit { kind, arg, r });
}

// -- painting ---------------------------------------------------------------

fn paint_tabs(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, size: (f32, f32), dark: bool, text_c: D2D1_COLOR_F) {
    let tabs = ["Relógio Mundial", "Alarmes", "Cronômetro", "Timer"];
    let mut ws = [0.0f32; 4];
    let mut total = 8.0f32;
    for i in 0..4 {
        ws[i] = text_width(dw, tabs[i], 12.5, DWRITE_FONT_WEIGHT_MEDIUM) + 34.0;
        total += ws[i];
    }
    let seg = rect(size.0 / 2.0 - total / 2.0, 10.0, size.0 / 2.0 + total / 2.0, 42.0);
    let pill = if dark { rgba(255, 255, 255, 0.12) } else { rgba(0, 0, 0, 0.06) };
    fill_round(rt, &seg, 16.0, &pill);
    let mut x = seg.left + 4.0;
    for i in 0..4 {
        let r = rect(x, seg.top + 3.0, x + ws[i], seg.bottom - 3.0);
        if st.tab == i {
            fill_round(rt, &r, 13.0, &if dark { rgba(255, 255, 255, 0.14) } else { rgba(0, 0, 0, 0.08) });
        }
        draw_text(rt, dw, tabs[i], 12.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, r, &text_c);
        st.hits.push(Hit { kind: H_TAB, arg: i as i32, r });
        x += ws[i];
    }
    if st.tab <= 1 {
        let add = rect(size.0 - 44.0, 8.0, size.0 - 8.0, 44.0);
        fill_round(rt, &add, 16.0, &pill);
        draw_text(rt, dw, "+", 20.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, add, &text_c);
        st.hits.push(Hit { kind: H_ADD, arg: 0, r: add });
    }
}

fn paint_world(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, size: (f32, f32), dark: bool, text_c: D2D1_COLOR_F, gray: D2D1_COLOR_F) {
    let (w, _h) = size;
    let map_h = w * mapa_mundi::MAPA_H as f32 / mapa_mundi::MAPA_W as f32;
    let top = TB;
    fill_rect(rt, &rect(0.0, top, w, top + map_h), &rgb(0, 0, 0));
    if st.map_bitmap.is_none() {
        st.map_bitmap = map_bitmap(rt);
    }
    if let Some(b) = st.map_bitmap.clone() {
        let _ = unsafe { rt.DrawBitmap(&b, Some(&rect(0.0, top, w, top + map_h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }
    let x_of = |lon: f64| ((lon + 180.0) / 360.0 * w as f64) as f32;
    let y_of = |lat: f64| (top as f64 + (90.0 - lat) / (90.0 - mapa_mundi::MAPA_LAT_BAIXO) * map_h as f64) as f32;
    for k in 1..24 {
        fill_rect(rt, &rect(k as f32 * w / 24.0, top, k as f32 * w / 24.0 + 0.5, top + map_h), &rgba(255, 255, 255, 0.06));
    }
    // Day/night terminator (SubSolar + path geometry, like the C++).
    let (decl, slon) = sub_solar();
    let decl = if decl.abs() < 0.1 { if decl < 0.0 { -0.1 } else { 0.1 } } else { decl };
    if let Some(factory) = st.factory.clone() {
        if let (Ok(g), Ok(line)) = (unsafe { factory.CreatePathGeometry() }, unsafe { factory.CreatePathGeometry() }) {
            if let (Ok(s), Ok(ls)) = (unsafe { g.Open() }, unsafe { line.Open() }) {
                let north_lit = decl > 0.0;
                let edge = if north_lit { top + map_h } else { top };
                let n = 180;
                let pi = std::f64::consts::PI;
                for i in 0..=n {
                    let lon = -180.0 + 360.0 * i as f64 / n as f64;
                    let h_ang = (lon - slon) * pi / 180.0;
                    let lat = (-h_ang.cos() / (decl * pi / 180.0).tan()).atan() * 180.0 / pi;
                    let p = D2D_POINT_2F { x: x_of(lon), y: y_of(lat).clamp(top, top + map_h) };
                    unsafe {
                        if i == 0 {
                            s.BeginFigure(D2D_POINT_2F { x: p.x, y: edge }, D2D1_FIGURE_BEGIN_FILLED);
                            ls.BeginFigure(p, D2D1_FIGURE_BEGIN_HOLLOW);
                        }
                        s.AddLine(p);
                        if i > 0 {
                            ls.AddLine(p);
                        }
                    }
                }
                unsafe {
                    s.AddLine(D2D_POINT_2F { x: w, y: edge });
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    ls.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                let _ = unsafe { s.Close() };
                let _ = unsafe { ls.Close() };
                let clip = rect(0.0, top, w, top + map_h);
                let _ = unsafe { rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED) };
                if let Some(br) = brush(rt, &rgba(0, 0, 0, 0.6)) {
                    unsafe { rt.FillGeometry(&g, &br, None) };
                }
                if let Some(br) = brush(rt, &rgba(255, 255, 255, 0.55)) {
                    unsafe { rt.DrawGeometry(&line, &br, 1.0, None) };
                }
                unsafe { rt.PopAxisAlignedClip() };
            }
        }
    }
    let here = unsafe { GetLocalTime() };
    let world = st.world.clone();
    // Pins.
    for &i in &world {
        if i < 0 || i >= CITIES.len() as i32 {
            continue;
        }
        let Some(t) = city_time(st, i) else { continue };
        let c = &CITIES[i as usize];
        let x = x_of(c.lon);
        let y = y_of(c.lat);
        fill_ellipse(rt, x, y, 4.2, 4.2, &rgba(255, 255, 255, 0.9));
        fill_ellipse(rt, x, y, 3.2, 3.2, &rgb(255, 149, 0));
        draw_text(rt, dw, &city_name(st, i), 11.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x + 7.0, y - 9.0, x + 160.0, y + 5.0), &rgb(255, 255, 255));
        draw_text(rt, dw, &format!("{}:{:02}", t.wHour, t.wMinute), 9.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x + 7.0, y + 4.0, x + 160.0, y + 15.0), &rgba(255, 255, 255, 0.85));
    }
    // Cards with analog dials.
    let cy0 = top + map_h + 14.0;
    for (k, &i) in world.iter().enumerate() {
        if i < 0 || i >= CITIES.len() as i32 {
            continue;
        }
        let Some(t) = city_time(st, i) else { continue };
        let x0 = 14.0 + k as f32 * 184.0;
        if x0 + 170.0 > w {
            break;
        }
        let card = rect(x0, cy0, x0 + 170.0, cy0 + 196.0);
        fill_round(rt, &card, 12.0, &if dark { rgba(255, 255, 255, 0.08) } else { rgba(0, 0, 0, 0.05) });
        let day = (6..18).contains(&t.wHour);
        let c = D2D_POINT_2F { x: x0 + 85.0, y: cy0 + 72.0 };
        fill_ellipse(rt, c.x, c.y, 55.0, 55.0, &if day { rgb(255, 255, 255) } else { rgb(0, 0, 0) });
        if !day {
            draw_ellipse(rt, c.x, c.y, 55.0, 55.0, &rgba(255, 255, 255, 0.25), 0.75);
        }
        let ink = if day { rgb(0, 0, 0) } else { rgb(255, 255, 255) };
        let pi = std::f64::consts::PI;
        for n in 1..=12 {
            let a = n as f64 * pi / 6.0;
            let nx = c.x + (a.sin() * 43.0) as f32;
            let ny = c.y - (a.cos() * 43.0) as f32;
            draw_text(rt, dw, &n.to_string(), 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(nx - 10.0, ny - 8.0, nx + 10.0, ny + 8.0), &ink);
        }
        let hm = (t.wHour % 12) as f64 * pi / 6.0 + t.wMinute as f64 / 60.0 * pi / 6.0;
        let mm = (t.wMinute as f64 + t.wSecond as f64 / 60.0) * pi / 30.0;
        let ss = t.wSecond as f64 * pi / 30.0;
        draw_line(rt, c.x, c.y, c.x + (hm.sin() * 26.0) as f32, c.y - (hm.cos() * 26.0) as f32, &ink, 3.2);
        draw_line(rt, c.x, c.y, c.x + (mm.sin() * 40.0) as f32, c.y - (mm.cos() * 40.0) as f32, &ink, 2.4);
        draw_line(rt, c.x - (ss.sin() * 8.0) as f32, c.y + (ss.cos() * 8.0) as f32, c.x + (ss.sin() * 46.0) as f32, c.y - (ss.cos() * 46.0) as f32, &rgb(255, 149, 0), 1.0);
        fill_ellipse(rt, c.x, c.y, 3.0, 3.0, &rgb(255, 149, 0));
        fill_ellipse(rt, c.x, c.y, 1.4, 1.4, &if day { rgb(255, 255, 255) } else { rgb(0, 0, 0) });
        draw_text(rt, dw, &format!("{}, {}:{:02}", city_name(st, i), t.wHour, t.wMinute), 12.5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x0 + 6.0, cy0 + 136.0, x0 + 164.0, cy0 + 154.0), &text_c);
        let diff_min = {
            let mut fa = FILETIME::default();
            let mut fb = FILETIME::default();
            let _ = unsafe { SystemTimeToFileTime(&here, &mut fa) };
            let _ = unsafe { SystemTimeToFileTime(&t, &mut fb) };
            (filetime_u64(fb) as i64 - filetime_u64(fa) as i64) / 600_000_000
        };
        let dh = (diff_min + if diff_min >= 0 { 15 } else { -15 }) / 30;
        let day_s = if t.wDay == here.wDay { "Hoje" } else if diff_min > 0 { "Amanhã" } else { "Ontem" };
        let off = if dh % 2 != 0 {
            format!(", {:+} h 30", dh / 2)
        } else if dh != 0 {
            format!(", {:+} h", dh / 2)
        } else {
            String::new()
        };
        draw_text(rt, dw, &format!("{}{}", day_s, off), 12.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x0 + 6.0, cy0 + 154.0, x0 + 164.0, cy0 + 170.0), &gray);
        // Sunrise / sunset.
        {
            let utc = unsafe { GetSystemTime() };
            let mut fu = FILETIME::default();
            let mut fc = FILETIME::default();
            let _ = unsafe { SystemTimeToFileTime(&utc, &mut fu) };
            let _ = unsafe { SystemTimeToFileTime(&t, &mut fc) };
            let off_h = ((filetime_u64(fc) as i64 - filetime_u64(fu) as i64) as f64 / 36e9 * 4.0).round() / 4.0;
            let city = &CITIES[i as usize];
            if let Some((rise, set)) = sun_times(city.lat, city.lon, off_h) {
                let hm2 = |h: f64| {
                    let m = (h * 60.0).round() as i64 % 1440;
                    format!("{}:{:02}", m / 60, m % 60)
                };
                let a1 = hm2(rise);
                let a2 = hm2(set);
                let g2 = gray;
                let w1 = text_width(dw, &a1, 12.0, DWRITE_FONT_WEIGHT_REGULAR);
                let w2 = text_width(dw, &a2, 12.0, DWRITE_FONT_WEIGHT_REGULAR);
                let (gap, iw) = (14.0f32, 12.0f32);
                let total = iw + 3.0 + w1 + gap + iw + 3.0 + w2;
                let sx = x0 + 85.0 - total / 2.0;
                let yy = cy0 + 178.0;
                let sun = |x: f32, up: bool| {
                    draw_line(rt, x, yy + 4.0, x + iw, yy + 4.0, &g2, 1.1);
                    let clip = rect(x - 1.0, yy - 1.0, x + iw + 1.0, yy + 4.0);
                    let _ = unsafe { rt.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED) };
                    draw_ellipse(rt, x + iw / 2.0, yy + 4.0, 3.0, 3.0, &g2, 1.1);
                    unsafe { rt.PopAxisAlignedClip() };
                    let ax = x + iw / 2.0;
                    let (ay0, ay1) = (yy - 4.5, yy - 1.0);
                    if up {
                        draw_line(rt, ax, ay1, ax, ay0, &g2, 1.0);
                        draw_line(rt, ax - 1.8, ay0 + 1.8, ax, ay0, &g2, 1.0);
                        draw_line(rt, ax + 1.8, ay0 + 1.8, ax, ay0, &g2, 1.0);
                    } else {
                        draw_line(rt, ax, ay0, ax, ay1, &g2, 1.0);
                        draw_line(rt, ax - 1.8, ay1 - 1.8, ax, ay1, &g2, 1.0);
                        draw_line(rt, ax + 1.8, ay1 - 1.8, ax, ay1, &g2, 1.0);
                    }
                };
                sun(sx, true);
                draw_text(rt, dw, &a1, 12.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(sx + iw + 3.0, yy - 8.0, sx + iw + 3.0 + w1 + 2.0, yy + 8.0), &g2);
                let sx2 = sx + iw + 3.0 + w1 + gap;
                sun(sx2, false);
                draw_text(rt, dw, &a2, 12.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(sx2 + iw + 3.0, yy - 8.0, sx2 + iw + 3.0 + w2 + 2.0, yy + 8.0), &g2);
            }
        }
        st.hits.push(Hit { kind: H_WORLD, arg: k as i32, r: card });
    }
}

fn paint_alarms(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, size: (f32, f32), dark: bool, text_c: D2D1_COLOR_F, gray: D2D1_COLOR_F, line_c: D2D1_COLOR_F) {
    let x = 28.0f32;
    let w = size.0 - 28.0;
    let mut y = TB + 8.0;
    if st.alarms.is_empty() {
        draw_text(rt, dw, "Nenhum Alarme", 16.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(0.0, TB, size.0, size.1 * 0.6), &gray);
        return;
    }
    for (k, a) in st.alarms.clone().iter().enumerate() {
        let hm = format!("{}:{:02}", a.hh, a.mm);
        let tr = rect(x, y, x + 220.0, y + 60.0);
        draw_text(rt, dw, &hm, 44.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, tr, &if a.on { text_c } else { gray });
        let mut sub = if a.label.is_empty() { "Alarme".to_string() } else { a.label.clone() };
        if a.days == 0x7F {
            sub += ", todos os dias";
        } else if a.days == 0x3E {
            sub += ", dias de semana";
        } else if a.days == 0x41 {
            sub += ", fins de semana";
        }
        draw_text(rt, dw, &sub, 13.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, y + 56.0, w - 100.0, y + 76.0), &gray);
        st.hits.push(Hit { kind: H_ALARMTIME, arg: k as i32, r: tr });
        let sw = rect(w - 60.0, y + 26.0, w - 10.0, y + 54.0);
        fill_round(rt, &sw, 14.0, &if a.on { rgb(48, 209, 88) } else if dark { rgb(72, 72, 74) } else { rgb(229, 229, 234) });
        fill_ellipse(rt, if a.on { sw.right - 14.0 } else { sw.left + 14.0 }, (sw.top + sw.bottom) / 2.0, 12.0, 12.0, &rgb(255, 255, 255));
        st.hits.push(Hit { kind: H_SWITCH, arg: k as i32, r: sw });
        st.hits.push(Hit { kind: H_ALARM, arg: k as i32, r: rect(x, y, w - 70.0, y + 84.0) });
        fill_rect(rt, &rect(x, y + 84.0, w, y + 85.0), &line_c);
        y += 86.0;
    }
}

fn paint_stopwatch(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, size: (f32, f32), dark: bool, text_c: D2D1_COLOR_F, gray: D2D1_COLOR_F, line_c: D2D1_COLOR_F) {
    let now = sw_now_ms(st);
    draw_text(rt, dw, &fmt_time(now, true), 84.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(0.0, TB + 20.0, size.0, TB + 150.0), &text_c);
    let by = TB + 170.0;
    let cx = size.0 / 2.0;
    let running = st.sw_run;
    let btn_bg = if dark { rgb(58, 58, 60) } else { rgb(229, 229, 234) };
    button(rt, dw, st, rect(cx - 190.0, by, cx - 30.0, by + 44.0), if running { "Volta" } else { "Zerar" }, H_SW_A, 0, btn_bg, text_c);
    button(
        rt, dw, st,
        rect(cx + 30.0, by, cx + 190.0, by + 44.0),
        if running { "Parar" } else { "Iniciar" },
        H_SW_B, 0,
        if running { rgba(255, 69, 58, 0.25) } else { rgba(48, 209, 88, 0.25) },
        if running { rgb(255, 69, 58) } else { rgb(48, 209, 88) },
    );
    let mut laps = st.laps.clone();
    let done: u64 = st.laps.iter().sum();
    if now > 0 || !laps.is_empty() {
        laps.push(now.saturating_sub(done));
    }
    let mut best: Option<usize> = None;
    let mut worst: Option<usize> = None;
    if st.laps.len() >= 2 {
        for i in 0..st.laps.len() {
            if best.map_or(true, |b| st.laps[i] < st.laps[b]) {
                best = Some(i);
            }
            if worst.map_or(true, |w2| st.laps[i] > st.laps[w2]) {
                worst = Some(i);
            }
        }
    }
    let x = 28.0f32;
    let w = size.0 - 28.0;
    let mut y = by + 70.0;
    for i in (0..laps.len()).rev() {
        if y >= size.1 - 20.0 {
            break;
        }
        let c = if Some(i) == best {
            rgb(48, 209, 88)
        } else if Some(i) == worst {
            rgb(255, 69, 58)
        } else {
            text_c
        };
        draw_text(rt, dw, &format!("Volta {}", i + 1), 16.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x + 60.0, y, w, y + 34.0), &c);
        draw_text(rt, dw, &fmt_time(laps[i], true), 16.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, y, w - 60.0, y + 34.0), &c);
        fill_rect(rt, &rect(x + 60.0, y + 34.0, w - 60.0, y + 35.0), &line_c);
        y += 35.0;
    }
    let _ = gray;
}

fn paint_timer(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, size: (f32, f32), dark: bool, text_c: D2D1_COLOR_F, gray: D2D1_COLOR_F) {
    let left = tm_left_ms(st);
    let running_color = if st.tm_run && !st.tm_paused { rgb(255, 159, 10) } else { text_c };
    draw_text(rt, dw, &fmt_time(left + 999, false), 84.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(0.0, TB + 20.0, size.0, TB + 150.0), &running_color);
    let cx = size.0 / 2.0;
    let mut y = TB + 160.0;
    let btn_bg = if dark { rgb(58, 58, 60) } else { rgb(229, 229, 234) };
    if !st.tm_run {
        let presets = [1, 3, 5, 10, 15, 30, 60];
        let pw = 64.0f32;
        let px = cx - pw * 3.5 - 9.0;
        for (i, p) in presets.iter().enumerate() {
            let r = rect(px + i as f32 * (pw + 3.0), y, px + i as f32 * (pw + 3.0) + pw, y + 34.0);
            let on = st.tm_min == *p;
            fill_round(rt, &r, 8.0, &if on { rgba(255, 159, 10, 0.3) } else { btn_bg });
            let label = if *p >= 60 { format!("{} h", p / 60) } else { format!("{} min", p) };
            draw_text(rt, dw, &label, 15.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, r, &if on { rgb(255, 159, 10) } else { text_c });
            st.hits.push(Hit { kind: H_TM_PRESET, arg: *p, r });
        }
        button(rt, dw, st, rect(cx - 90.0, y + 50.0, cx - 50.0, y + 84.0), "−", H_TM_MINUS, 0, btn_bg, text_c);
        button(rt, dw, st, rect(cx + 50.0, y + 50.0, cx + 90.0, y + 84.0), "+", H_TM_PLUS, 0, btn_bg, text_c);
        draw_text(rt, dw, &format!("{} min", st.tm_min), 16.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(cx - 50.0, y + 50.0, cx + 50.0, y + 84.0), &text_c);
        y += 110.0;
    }
    button(rt, dw, st, rect(cx - 190.0, y, cx - 30.0, y + 44.0), "Cancelar", H_TM_A, 0, btn_bg, if st.tm_run { text_c } else { gray });
    let b = if !st.tm_run { "Iniciar" } else if st.tm_paused { "Retomar" } else { "Pausar" };
    button(
        rt, dw, st,
        rect(cx + 30.0, y, cx + 190.0, y + 44.0),
        b,
        H_TM_B, 0,
        if st.tm_run && !st.tm_paused { rgba(255, 159, 10, 0.25) } else { rgba(48, 209, 88, 0.25) },
        if st.tm_run && !st.tm_paused { rgb(255, 159, 10) } else { rgb(48, 209, 88) },
    );
}

fn paint(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    ensure_rt(hwnd, &mut st);
    let (Some(rt), Some(dw)) = (st.rt.clone(), st.dw.clone()) else { return };
    let dark = dark_mode();
    let size = {
        let s = unsafe { rt.GetSize() };
        (s.width, s.height)
    };
    let text_c = if dark { rgb(245, 245, 247) } else { rgb(29, 29, 31) };
    let gray = if dark { rgb(152, 152, 157) } else { rgb(134, 134, 139) };
    let line_c = if dark { rgba(255, 255, 255, 0.10) } else { rgba(0, 0, 0, 0.10) };
    let bg_c = if dark { rgb(30, 30, 30) } else { rgb(255, 255, 255) };
    st.hits.clear();
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&bg_c));
    }
    paint_tabs(&rt, &dw, &mut st, size, dark, text_c);
    fill_rect(&rt, &rect(0.0, TB - 1.0, size.0, TB), &line_c);
    match st.tab {
        0 => paint_world(&rt, &dw, &mut st, size, dark, text_c, gray),
        1 => paint_alarms(&rt, &dw, &mut st, size, dark, text_c, gray, line_c),
        2 => paint_stopwatch(&rt, &dw, &mut st, size, dark, text_c, gray, line_c),
        _ => paint_timer(&rt, &dw, &mut st, size, dark, text_c, gray),
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

// -- inline EDIT field (FieldOpen) ------------------------------------------

fn close_field(st: &mut State) {
    if let Some(f) = st.field.take() {
        unsafe {
            let _ = DestroyWindow(f.hwnd);
        }
    }
}

fn open_field(hwnd: HWND, r: D2D_RECT_F, initial: &str, kind: FieldKind, arg: i32) {
    let mut st = state().lock().unwrap();
    close_field(&mut st);
    let init: Vec<u16> = initial.encode_utf16().chain([0]).collect();
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            PCWSTR(init.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            r.left as i32,
            r.top as i32,
            (r.right - r.left) as i32,
            (r.bottom - r.top) as i32,
            hwnd,
            None,
            None,
            None,
        )
    };
    let Ok(edit) = edit else { return };
    unsafe {
        let _ = SetWindowSubclass(edit, Some(field_subclass), 1, 0);
        let _ = SetFocus(edit);
    }
    st.field = Some(Field { hwnd: edit, kind, arg });
}

unsafe extern "system" fn field_subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_KEYDOWN {
        if wparam.0 as u32 == VK_RETURN.0 as u32 {
            field_commit(true);
            return LRESULT(0);
        }
        if wparam.0 as u32 == VK_ESCAPE.0 as u32 {
            field_commit(false);
            return LRESULT(0);
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn field_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Minimal JSON string-field reader: `"key":"value"`.
fn json_str_field(body: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let i = body.find(&pat)? + pat.len();
    let rest = &body[i..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn http_get(host: &str, path: &str) -> String {
    unsafe {
        let ses = WinHttpOpen(
            w!("C_Theme-Relogio/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if ses.is_null() {
            return String::new();
        }
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let con = WinHttpConnect(ses, PCWSTR(host_w.as_ptr()), 443, 0);
        if con.is_null() {
            let _ = WinHttpCloseHandle(ses);
            return String::new();
        }
        let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let req = WinHttpOpenRequest(
            con,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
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

/// Convert an IANA time-zone id to a Windows time-zone id via
/// `icu.dll` (`ucal_getWindowsTimeZoneID`), like the C++ `CityFound`.
/// Returns `None` when `icu.dll` is missing or the id is unknown.
fn iana_to_windows_tz(iana: &str) -> Option<String> {
    type UcalFn = unsafe extern "system" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32;
    unsafe {
        let lib = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let proc = GetProcAddress(lib, s!("ucal_getWindowsTimeZoneID"))?;
        let f: UcalFn = std::mem::transmute(proc);
        let id: Vec<u16> = iana.encode_utf16().collect();
        let mut out = vec![0u16; 128];
        let mut status = 0i32;
        let n = f(id.as_ptr(), id.len() as i32, out.as_mut_ptr(), out.len() as i32, &mut status);
        if status != 0 || n <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&out[..n as usize]))
    }
}

/// Online city lookup, like the C++ `FindCity`: query
/// `geocoding-api.open-meteo.com` for the first match, convert its
/// IANA zone to a Windows zone id, and post `WM_CITYFOUND` with a
/// boxed `Custom` (or a null LPARAM when nothing is found, so the
/// UI thread can show "Cidade não encontrada.").
fn find_city_online(hwnd: HWND, query: String) {
    let hwnd_addr = hwnd.0 as usize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd_addr as *mut _);
        let enc: String = query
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
        let body = http_get("geocoding-api.open-meteo.com", &path);
        let found = (|| {
            let name = json_str_field(&body, "name")?;
            let tz = json_str_field(&body, "timezone")?;
            let win_tz = iana_to_windows_tz(&tz)?;
            Some(Custom { name, tz: win_tz })
        })();
        let lparam = match found {
            Some(c) => Box::into_raw(Box::new(c)) as isize,
            None => 0,
        };
        unsafe {
            let _ = PostMessageW(hwnd, WM_CITYFOUND, WPARAM(0), LPARAM(lparam));
        }
    });
}

/// Commit (or cancel) the inline field. `enter` false = Escape: discard.
fn field_commit(enter: bool) {
    let (kind, arg, text, hwnd) = {
        let mut st = state().lock().unwrap();
        let Some(f) = st.field.take() else { return };
        if st.field_busy {
            return;
        }
        st.field_busy = true;
        let text = field_text(f.hwnd);
        (f.kind, f.arg, text, f.hwnd)
    };
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    let mut st = state().lock().unwrap();
    st.field_busy = false;
    if !enter {
        return;
    }
    match kind {
        FieldKind::CitySearch => {
            let q = text.trim().to_lowercase();
            if q.is_empty() {
                return;
            }
            let found = CITIES.iter().position(|c| c.name.to_lowercase().contains(&q));
            match found {
                Some(i) if !st.world.contains(&(i as i32)) => {
                    st.world.push(i as i32);
                    save(&st);
                }
                Some(_) => {}
                None => {
                    drop(st);
                    let main_hwnd = state().lock().unwrap().hwnd;
                    find_city_online(main_hwnd, q);
                    return;
                }
            }
        }
        FieldKind::AlarmTime => {
            if let Some(a) = st.alarms.get_mut(arg as usize) {
                let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
                if !digits.is_empty() {
                    let (hh, mm) = if digits.len() <= 2 {
                        (digits.parse().unwrap_or(0), 0)
                    } else {
                        let (h, m) = digits.split_at(digits.len() - 2);
                        (h.parse().unwrap_or(0), m.parse().unwrap_or(0))
                    };
                    if (0..24).contains(&hh) && mm < 60 {
                        a.hh = hh;
                        a.mm = mm;
                        a.on = true;
                        save(&st);
                    }
                }
            }
        }
        FieldKind::AlarmLabel => {
            if let Some(a) = st.alarms.get_mut(arg as usize) {
                a.label = text.trim().to_string();
                save(&st);
            }
        }
    }
}

// -- menus ------------------------------------------------------------------

fn add_city_menu(hwnd: HWND) {
    let menu = unsafe { CreatePopupMenu().unwrap_or_default() };
    if menu.is_invalid() {
        return;
    }
    let st = state().lock().unwrap();
    let world = st.world.clone();
    drop(st);
    unsafe {
        let _ = AppendMenuW(menu, MF_STRING, 9999, w!("Outra Cidade…"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        for (i, c) in CITIES.iter().enumerate() {
            let flags = MF_STRING | if world.contains(&(i as i32)) { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
            let wname: Vec<u16> = c.name.encode_utf16().chain([0]).collect();
            let _ = AppendMenuW(menu, flags, i + 1, PCWSTR(wname.as_ptr()));
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        let c = cmd.0;
        if c == 9999 {
            let (w, _) = client_size(hwnd);
            open_field(hwnd, rect(w - 300.0, TB + 12.0, w - 24.0, TB + 36.0), "", FieldKind::CitySearch, 0);
        } else if (1..=CITIES.len() as i32).contains(&c) {
            let idx = c - 1;
            let mut st = state().lock().unwrap();
            if !st.world.contains(&idx) {
                st.world.push(idx);
                save(&st);
            }
        }
    }
}

fn add_alarm(hwnd: HWND) {
    let t = unsafe { GetLocalTime() };
    let mut st = state().lock().unwrap();
    let id = st.next_id;
    st.next_id += 1;
    st.alarms.push(Alarm { id, hh: (t.wHour as i32 + 1) % 24, mm: 0, on: true, label: String::new(), days: 0 });
    save(&st);
    let k = st.alarms.len() as i32 - 1;
    drop(st);
    // Open the time field over the new alarm's row.
    let r = {
        let st = state().lock().unwrap();
        st.hits.iter().find(|h| h.kind == H_ALARMTIME && h.arg == k).map(|h| h.r)
    };
    if let Some(r) = r {
        open_field(hwnd, rect(r.left, r.top + 10.0, r.left + 160.0, r.bottom - 10.0), &format!("{}:00", (t.wHour + 1) % 24), FieldKind::AlarmTime, k);
    }
}

fn alarm_menu(hwnd: HWND, k: i32) {
    let menu = unsafe { CreatePopupMenu().unwrap_or_default() };
    let rep = unsafe { CreatePopupMenu().unwrap_or_default() };
    if menu.is_invalid() || rep.is_invalid() {
        return;
    }
    let days = state().lock().unwrap().alarms.get(k as usize).map(|a| a.days).unwrap_or(0);
    unsafe {
        let _ = AppendMenuW(rep, MF_STRING | if days == 0 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 10, w!("Nunca"));
        let _ = AppendMenuW(rep, MF_STRING | if days == 0x7F { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 11, w!("Todos os Dias"));
        let _ = AppendMenuW(rep, MF_STRING | if days == 0x3E { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 12, w!("Dias de Semana"));
        let _ = AppendMenuW(rep, MF_STRING | if days == 0x41 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 13, w!("Fins de Semana"));
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Editar Hora"));
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Renomear"));
        let _ = AppendMenuW(menu, MF_POPUP, rep.0 as usize, w!("Repetir"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Apagar"));
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        let _ = DestroyMenu(rep);
        let c = cmd.0;
        match c {
            1 => {
                let r = {
                    let st = state().lock().unwrap();
                    st.hits.iter().find(|h| h.kind == H_ALARMTIME && h.arg == k).map(|h| h.r)
                };
                if let Some(r) = r {
                    let cur = state().lock().unwrap().alarms.get(k as usize).map(|a| format!("{}:{:02}", a.hh, a.mm)).unwrap_or_default();
                    open_field(hwnd, rect(r.left, r.top + 10.0, r.left + 160.0, r.bottom - 10.0), &cur, FieldKind::AlarmTime, k);
                }
            }
            2 => {
                let r = {
                    let st = state().lock().unwrap();
                    st.hits.iter().find(|h| h.kind == H_ALARM && h.arg == k).map(|h| h.r)
                };
                if let Some(r) = r {
                    let cur = state().lock().unwrap().alarms.get(k as usize).map(|a| a.label.clone()).unwrap_or_default();
                    open_field(hwnd, rect(r.left, r.top + 56.0, r.right, r.top + 76.0), &cur, FieldKind::AlarmLabel, k);
                }
            }
            3 => {
                let mut st = state().lock().unwrap();
                if (k as usize) < st.alarms.len() {
                    st.alarms.remove(k as usize);
                    save(&st);
                }
            }
            10..=13 => {
                let v = [0, 0x7F, 0x3E, 0x41][(c - 10) as usize];
                let mut st = state().lock().unwrap();
                if let Some(a) = st.alarms.get_mut(k as usize) {
                    a.days = v;
                    save(&st);
                }
            }
            _ => {}
        }
    }
}

// -- tick / alarms ----------------------------------------------------------

fn check_alarms(hwnd: HWND) {
    let t = unsafe { GetLocalTime() };
    let now = t.wHour as i32 * 60 + t.wMinute as i32;
    let mut st = state().lock().unwrap();
    if now == st.last_alarm_min {
        return;
    }
    let first = st.last_alarm_min < 0;
    st.last_alarm_min = now;
    if first {
        return;
    }
    let mut changed = false;
    let mut fire: Vec<(String, i32, i32)> = Vec::new();
    for a in st.alarms.iter_mut() {
        if !a.on || a.hh != t.wHour as i32 || a.mm != t.wMinute as i32 {
            continue;
        }
        if a.days != 0 && (a.days & (1 << t.wDayOfWeek)) == 0 {
            continue;
        }
        if a.days == 0 {
            a.on = false;
            changed = true;
        }
        fire.push((if a.label.is_empty() { "Alarme".to_string() } else { a.label.clone() }, a.hh, a.mm));
    }
    if changed {
        save(&st);
    }
    drop(st);
    for (label, hh, mm) in fire {
        unsafe {
            let _ = PlaySoundW(w!("SystemExclamation"), None, SND_ALIAS | SND_ASYNC);
            let mut fw = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG, uCount: 6, dwTimeout: 0 };
            let _ = FlashWindowEx(&mut fw);
            let msg = format!("{}\n{}:{:02}", label, hh, mm);
            let wmsg: Vec<u16> = msg.encode_utf16().chain([0]).collect();
            let _ = MessageBoxW(hwnd, PCWSTR(wmsg.as_ptr()), w!("Relógio"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
        }
    }
    if changed {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

fn tick(hwnd: HWND) {
    check_alarms(hwnd);
    let (tm_done, need) = {
        let mut st = state().lock().unwrap();
        let tm_done = st.tm_run && !st.tm_paused && tm_left_ms(&st) == 0;
        if tm_done {
            st.tm_run = false;
        }
        let need = st.sw_run || (st.tm_run && !st.tm_paused);
        (tm_done, need)
    };
    if tm_done {
        unsafe {
            let _ = PlaySoundW(w!("SystemExclamation"), None, SND_ALIAS | SND_ASYNC);
            let mut fw = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG, uCount: 6, dwTimeout: 0 };
            let _ = FlashWindowEx(&mut fw);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
            let _ = MessageBoxW(hwnd, w!("O timer terminou."), w!("Relógio"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST);
        }
    }
    // 50 ms timer; repaint at ~1 Hz when idle, every tick while running.
    static mut N: u32 = 0;
    let repaint = unsafe {
        N = N.wrapping_add(1);
        need || N % 20 == 0
    };
    if repaint {
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

// -- window proc ------------------------------------------------------------

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let msg_aba = state().lock().unwrap().msg_aba;
    if msg_aba != 0 && msg == msg_aba {
        if wparam.0 <= 3 {
            state().lock().unwrap().tab = wparam.0;
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        return LRESULT(0);
    }
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CITYFOUND => {
                let raw = lparam.0 as *mut Custom;
                if raw.is_null() {
                    let _ = MessageBoxW(None, w!("Cidade não encontrada."), w!("Relógio"), MB_OK | MB_ICONINFORMATION);
                } else {
                    let city = *Box::from_raw(raw);
                    let mut st = state().lock().unwrap();
                    let idx = match st.custom.iter().position(|c| c.name == city.name && c.tz == city.tz) {
                        Some(i) => CUSTOM0 + i as i32,
                        None => {
                            st.custom.push(city);
                            CUSTOM0 + (st.custom.len() - 1) as i32
                        }
                    };
                    if !st.world.contains(&idx) {
                        st.world.push(idx);
                        save(&st);
                    }
                    drop(st);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let st = state().lock().unwrap();
                if let Some(rt) = &st.rt {
                    let (w, h) = client_size(hwnd);
                    let _ = rt.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 });
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE | WM_TIMECHANGE => {
                let mut st = state().lock().unwrap();
                st.tz_cache.clear();
                st.tz_missing.clear();
                drop(st);
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_TIMER => {
                tick(hwnd);
                LRESULT(0)
            }
            WM_COMMAND => {
                // EN_KILLFOCUS from the inline EDIT field commits it.
                let code = ((wparam.0 >> 16) & 0xffff) as u32;
                if code == EN_KILLFOCUS {
                    let field_hwnd = HWND(lparam.0 as *mut core::ffi::c_void);
                    let is_field = state().lock().unwrap().field.as_ref().map(|f| f.hwnd == field_hwnd).unwrap_or(false);
                    if is_field {
                        field_commit(true);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_RBUTTONUP => {
                {
                    let mut st = state().lock().unwrap();
                    if st.field.is_some() {
                        close_field(&mut st);
                    }
                }
                let x = (lparam.0 & 0xffff) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
                let right = msg == WM_RBUTTONUP;
                let mut pt = POINT { x: x as i32, y: y as i32 };
                let _ = ClientToScreen(hwnd, &mut pt);
                let hit = {
                    let st = state().lock().unwrap();
                    st.hits.iter().find(|h| x >= h.r.left && x < h.r.right && y >= h.r.top && y < h.r.bottom).copied()
                };
                if let Some(hit) = hit {
                    match hit.kind {
                        H_TAB => state().lock().unwrap().tab = hit.arg as usize,
                        H_ADD => {
                            if state().lock().unwrap().tab == 0 {
                                add_city_menu(hwnd);
                            } else {
                                add_alarm(hwnd);
                            }
                        }
                        H_WORLD => {
                            if right {
                                let menu = CreatePopupMenu().unwrap_or_default();
                                if !menu.is_invalid() {
                                    let _ = AppendMenuW(menu, MF_STRING, 1, w!("Apagar"));
                                    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None);
                                    let _ = DestroyMenu(menu);
                                    if cmd.0 == 1 {
                                        let mut st = state().lock().unwrap();
                                        if (hit.arg as usize) < st.world.len() {
                                            st.world.remove(hit.arg as usize);
                                            save(&st);
                                        }
                                    }
                                }
                            }
                        }
                        H_SWITCH => {
                            let mut st = state().lock().unwrap();
                            if let Some(a) = st.alarms.get_mut(hit.arg as usize) {
                                a.on = !a.on;
                                save(&st);
                            }
                        }
                        H_ALARMTIME => {
                            if right {
                                alarm_menu(hwnd, hit.arg);
                            } else {
                                let r = hit.r;
                                let cur = state().lock().unwrap().alarms.get(hit.arg as usize).map(|a| format!("{}:{:02}", a.hh, a.mm)).unwrap_or_default();
                                open_field(hwnd, rect(r.left, r.top + 10.0, r.left + 160.0, r.bottom - 10.0), &cur, FieldKind::AlarmTime, hit.arg);
                            }
                        }
                        H_ALARM => {
                            if right {
                                alarm_menu(hwnd, hit.arg);
                            }
                        }
                        H_SW_A => {
                            let mut st = state().lock().unwrap();
                            if st.sw_run {
                                let done: u64 = st.laps.iter().sum();
                                let now = sw_now_ms(&st);
                                st.laps.push(now.saturating_sub(done));
                            } else {
                                st.sw_acc = Duration::ZERO;
                                st.laps.clear();
                            }
                        }
                        H_SW_B => {
                            let mut st = state().lock().unwrap();
                            if st.sw_run {
                                st.sw_acc = Duration::from_millis(sw_now_ms(&st));
                                st.sw_run = false;
                            } else {
                                st.sw_start = Instant::now();
                                st.sw_run = true;
                            }
                        }
                        H_TM_PRESET => state().lock().unwrap().tm_min = hit.arg,
                        H_TM_MINUS => {
                            let mut st = state().lock().unwrap();
                            st.tm_min = (st.tm_min - 1).max(1);
                        }
                        H_TM_PLUS => {
                            let mut st = state().lock().unwrap();
                            st.tm_min = (st.tm_min + 1).min(24 * 60);
                        }
                        H_TM_A => {
                            let mut st = state().lock().unwrap();
                            st.tm_run = false;
                            st.tm_paused = false;
                        }
                        H_TM_B => {
                            let mut st = state().lock().unwrap();
                            if !st.tm_run {
                                st.tm_run = true;
                                st.tm_paused = false;
                                st.tm_end = Instant::now() + Duration::from_millis(st.tm_min as u64 * 60000);
                            } else if st.tm_paused {
                                st.tm_paused = false;
                                st.tm_end = Instant::now() + st.tm_left;
                            } else {
                                st.tm_left = Duration::from_millis(tm_left_ms(&st));
                                st.tm_paused = true;
                            }
                        }
                        _ => {}
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16) & 0x8000 != 0;
                if ctrl && (b'1' as u32..=b'4' as u32).contains(&(wparam.0 as u32)) {
                    state().lock().unwrap().tab = (wparam.0 as u32 - b'1' as u32) as usize;
                    let _ = InvalidateRect(hwnd, None, false);
                    return LRESULT(0);
                }
                if ctrl && wparam.0 as u32 == 'W' as u32 {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                if wparam.0 as u32 == VK_SPACE.0 as u32 && state().lock().unwrap().tab == 2 {
                    let mut st = state().lock().unwrap();
                    if st.sw_run {
                        st.sw_acc = Duration::from_millis(sw_now_ms(&st));
                        st.sw_run = false;
                    } else {
                        st.sw_start = Instant::now();
                        st.sw_run = true;
                    }
                    drop(st);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let args: Vec<String> = std::env::args().collect();
        let joined = args.join(" ").to_lowercase();
        let mut aba: usize = 0;
        if joined.contains("alarme") {
            aba = 1;
        } else if joined.contains("cronometro") || joined.contains("cronômetro") {
            aba = 2;
        } else if joined.contains("temporizador") || joined.contains("timer") {
            aba = 3;
        }
        let msg_aba = RegisterWindowMessageW(w!("C_ThemeRelogioAba"));
        state().lock().unwrap().msg_aba = msg_aba;
        let _mutex = CreateMutexW(None, true, w!("C_ThemeRelogioUmaJanela"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(w) = FindWindowW(CLASS_NAME, None) {
                let _ = PostMessageW(w, msg_aba, WPARAM(aba), LPARAM(0));
                if IsIconic(w).as_bool() {
                    let _ = ShowWindow(w, SW_RESTORE);
                }
                let _ = SetForegroundWindow(w);
            }
            return Ok(());
        }
        {
            let mut st = state().lock().unwrap();
            load(&mut st);
            st.tab = aba;
        }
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
        let hwnd = CreateWindowExW(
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
        state().lock().unwrap().hwnd = hwnd;
        let _ = SetTimer(hwnd, 1, 50, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
