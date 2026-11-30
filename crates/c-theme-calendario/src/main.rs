#![windows_subsystem = "windows"]

//! C_Theme Calendário (Calendar) — month / week / day / year calendar app.
//!
//! Port of `src/calendario/main.cpp`: Win32 window + Direct2D scene
//! (toolbar with Hoje / prev-next / view switcher, sidebar with the
//! calendar list, month grid with event chips, week columns, day hour
//! list and year mini-months). Events and calendars persist in
//! `%APPDATA%\Shell\calendario.txt` in the original tab format
//! (`E\tid\tstart\tend\tallDay\ttitle\tcolor\tnotes\tcal`,
//! `C\tid\tname\tcolor\ton`).
//!
//! Gaps vs the original (kept honest, not faked):
//! - Holiday download is real (WinHttp to `date.nager.at`, the
//!   Nager.Date public-holidays API, cached in
//!   `%APPDATA%\Shell\feriados.txt` as `H` lines, shown as the
//!   "Feriados" calendar, exactly like `RequestHolidays()` in
//!   `src/calendario/main.cpp`); the country comes from
//!   `GetUserDefaultGeoName`.
//! - No drag-to-create / drag-to-move events and no event editor sheet:
//!   new events are created by typing in the sidebar box and pressing
//!   Enter (all-day, on the selected day); Delete removes the selected
//!   event. The text field from `src/finder/textfield.cpp` is replaced
//!   by plain `WM_CHAR` input.
//! - No first-day-of-week locale setting; weeks start on Sunday.

use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Globalization::GetUserDefaultGeoName;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeCalendario");
const WINDOW_TITLE: PCWSTR = w!("Calendario");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

/// "Feriados" calendar id, as in the C++ (`HOL_CAL = -5`).
const HOL_CAL: i32 = -5;
/// `WM_HOLIDAYS` from the C++ (`WM_APP + 6`).
const WM_HOLIDAYS: u32 = WM_APP + 6;

const SIDE: f32 = 220.0;
const TB: f32 = 56.0;

// ---------------------------------------------------------------------------
// date math (Howard Hinnant's civil algorithms; days since 1970-01-01)
// ---------------------------------------------------------------------------

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 0 = Sunday .. 6 = Saturday.
fn weekday(z: i64) -> u32 {
    (((z + 4) % 7 + 7) % 7) as u32
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

const MONTHS: [&str; 12] = [
    "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro",
    "outubro", "novembro", "dezembro",
];
const DOWS: [&str; 7] = ["dom", "seg", "ter", "qua", "qui", "sex", "sáb"];

fn today_days() -> i64 {
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    days_from_civil(st.wYear as i64, st.wMonth as u32, st.wDay as u32)
}

fn fmt_time(mins: i64) -> String {
    let h = ((mins / 60) % 24 + 24) % 24;
    let m = ((mins % 60) + 60) % 60;
    format!("{:02}:{:02}", h, m)
}

fn fmt_day_short(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    format!("{} de {} de {}", d, MONTHS[(m - 1) as usize], y)
}

// ---------------------------------------------------------------------------
// model
// ---------------------------------------------------------------------------

const CAL_COLORS: [(u8, u8, u8); 7] = [
    (10, 132, 255),
    (255, 69, 58),
    (255, 159, 10),
    (48, 209, 88),
    (191, 90, 242),
    (255, 204, 0),
    (162, 132, 94),
];

#[derive(Clone)]
struct Cal {
    id: i32,
    name: String,
    color: usize,
    on: bool,
}

#[derive(Clone)]
struct Ev {
    id: i32,
    start: i64, // minutes since epoch
    end: i64,
    all_day: bool,
    title: String,
    color: usize,
    notes: String,
    cal: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Day,
    Week,
    Month,
    Year,
}

fn data_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Shell")
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    view: View,
    anchor: i64, // a day inside the visible month/week/day
    sel_day: i64,
    sel_ev: i32,
    events: Vec<Ev>,
    cals: Vec<Cal>,
    next_id: i32,
    hover_day: i64,
    new_text: String,
    new_focus: bool,
    search: String,
    search_focus: bool,
    /// ISO country code for holidays (`GetUserDefaultGeoName`, as
    /// in the C++; empty = holidays unavailable).
    hol_cc: String,
    /// Whether the "Feriados" calendar is shown (`S\tferiados` line).
    hol_on: bool,
    /// Years already fetched (or in flight) from the holiday API.
    hol_years: HashSet<i32>,
    /// Next holiday event id (negative, counting down from -1000,
    /// as in the C++ `g_holNextId`); holiday events are never saved
    /// to `calendario.txt`.
    hol_next_id: i32,
}

impl UiState {
    fn cal_on(&self, id: i32) -> bool {
        self.cals.iter().find(|c| c.id == id).map(|c| c.on).unwrap_or(true)
    }
    fn cal_color(&self, ev: &Ev) -> (u8, u8, u8) {
        if let Some(c) = self.cals.iter().find(|c| c.id == ev.cal) {
            CAL_COLORS[c.color % CAL_COLORS.len()]
        } else {
            CAL_COLORS[ev.color % CAL_COLORS.len()]
        }
    }
    fn visible_events(&self) -> Vec<Ev> {
        self.events
            .iter()
            .filter(|e| {
                if self.search.is_empty() {
                    self.cal_on(e.cal)
                } else {
                    self.cal_on(e.cal)
                        && (e.title.to_lowercase().contains(&self.search.to_lowercase())
                            || e.notes.to_lowercase().contains(&self.search.to_lowercase()))
                }
            })
            .cloned()
            .collect()
    }
    fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::new();
        // The "Feriados" on/off state, as in the C++ (`S\tferiados`).
        out.push_str(&format!("S\tferiados\t{}\n", if self.hol_on { 1 } else { 0 }));
        for c in &self.cals {
            // The "Feriados" calendar itself is derived from the
            // country, not persisted (as in the C++).
            if c.id == HOL_CAL {
                continue;
            }
            out.push_str(&format!(
                "C\t{}\t{}\t{}\t{}\n",
                c.id,
                esc(&c.name),
                c.color,
                if c.on { 1 } else { 0 }
            ));
        }
        for e in &self.events {
            // Holiday events (negative ids) live only in the
            // `feriados.txt` cache, never in `calendario.txt`.
            if e.id < 0 {
                continue;
            }
            out.push_str(&format!(
                "E\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                e.id,
                e.start,
                e.end,
                if e.all_day { 1 } else { 0 },
                esc(&e.title),
                e.color,
                esc(&e.notes),
                e.cal
            ));
        }
        let _ = std::fs::write(dir.join("calendario.txt"), out);
    }
    fn load(&mut self) {
        let Ok(text) = std::fs::read_to_string(data_dir().join("calendario.txt")) else {
            return;
        };
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 3 && f[0] == "S" && f[1] == "feriados" {
                self.hol_on = f[2] != "0";
            } else if f.len() >= 5 && f[0] == "C" {
                if let (Ok(id), Ok(color)) = (f[1].parse(), f[3].parse()) {
                    self.cals.push(Cal { id, name: unesc(f[2]), color, on: f[4] == "1" });
                    self.next_id = self.next_id.max(id + 1);
                }
            } else if f.len() >= 9 && f[0] == "E" {
                if let (Ok(id), Ok(start), Ok(end), Ok(color), Ok(cal)) =
                    (f[1].parse(), f[2].parse(), f[3].parse(), f[6].parse(), f[8].parse())
                {
                    self.events.push(Ev {
                        id,
                        start,
                        end,
                        all_day: f[4] == "1",
                        title: unesc(f[5]),
                        color,
                        notes: unesc(f[7]),
                        cal,
                    });
                    self.next_id = self.next_id.max(id + 1);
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
    unsafe { (*g_cell().get()).as_mut().expect("calendario ui not initialised") }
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

// ---------------------------------------------------------------------------
// holidays — port of `RequestHolidays` / `HolidaysArrived` /
// `LoadHolidayCache` in `src/calendario/main.cpp` (Nager.Date
// `GET /api/v3/PublicHolidays/{year}/{cc}` over WinHttp, cached in
// `feriados.txt` as `H` lines).
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct HolDay {
    y: i64,
    m: u32,
    d: u32,
    name: String,
}

fn hol_file() -> std::path::PathBuf {
    data_dir().join("feriados.txt")
}

fn add_holiday(st: &mut UiState, hd: &HolDay) {
    let start = days_from_civil(hd.y, hd.m, hd.d) * 1440;
    if st.events.iter().any(|e| e.cal == HOL_CAL && e.start == start && e.title == hd.name) {
        return;
    }
    let id = st.hol_next_id;
    st.hol_next_id -= 1;
    st.events.push(Ev {
        id,
        start,
        end: start + 1440,
        all_day: true,
        title: hd.name.clone(),
        color: 1,
        notes: String::new(),
        cal: HOL_CAL,
    });
}

fn load_holiday_cache(st: &mut UiState) {
    let Ok(text) = std::fs::read_to_string(hol_file()) else {
        return;
    };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() < 5 || f[0] != "H" || f[1] != st.hol_cc {
            continue;
        }
        let Ok(year) = f[2].parse::<i32>() else {
            continue;
        };
        st.hol_years.insert(year);
        let Ok(v) = f[3].parse::<i64>() else {
            continue;
        };
        if v > 0 {
            add_holiday(
                st,
                &HolDay { y: v / 10000, m: ((v / 100) % 100) as u32, d: (v % 100) as u32, name: unesc(f[4]) },
            );
        }
    }
}

/// Read a JSON string value for `"key":"..."` starting the search at
/// `from`; returns the decoded value and the index just past the
/// closing quote. Handles `\uXXXX` escapes like the C++ `JsonStr`.
fn json_str(body: &str, from: usize, key: &str) -> Option<(String, usize)> {
    let pat = format!("\"{}\":\"", key);
    let start = body[from..].find(&pat)? + from + pat.len();
    let b = body.as_bytes();
    let mut out = String::new();
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'"' => return Some((out, i + 1)),
            b'\\' if i + 1 < b.len() => {
                let c = b[i + 1];
                if c == b'u' && i + 5 < b.len() {
                    if let Ok(n) = u32::from_str_radix(&body[i + 2..i + 6], 16) {
                        if let Some(ch) = char::from_u32(n) {
                            out.push(ch);
                        }
                    }
                    i += 6;
                } else {
                    out.push(if c == b'n' { ' ' } else { c as char });
                    i += 2;
                }
            }
            _ => {
                let ch = body[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

fn http_get_holidays(host: &str, path: &str) -> (u32, String) {
    unsafe {
        let ses = WinHttpOpen(
            w!("C_Theme-Calendar/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if ses.is_null() {
            return (0, String::new());
        }
        let _ = WinHttpSetTimeouts(ses, 5000, 5000, 8000, 8000);
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let con = WinHttpConnect(ses, PCWSTR(host_w.as_ptr()), 443, 0);
        if con.is_null() {
            let _ = WinHttpCloseHandle(ses);
            return (0, String::new());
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
            return (0, String::new());
        }
        let mut status = 0u32;
        let mut out = Vec::new();
        if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok()
        {
            let mut sz = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut _),
                &mut sz,
                std::ptr::null_mut(),
            );
            if status == 200 {
                let mut buf = vec![0u8; 8192];
                loop {
                    let mut read: u32 = 0;
                    if WinHttpReadData(req, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read).is_err()
                        || read == 0
                    {
                        break;
                    }
                    out.extend_from_slice(&buf[..read as usize]);
                    if out.len() > 256 * 1024 {
                        break;
                    }
                }
            }
        }
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(con);
        let _ = WinHttpCloseHandle(ses);
        (status, String::from_utf8_lossy(&out).to_string())
    }
}

/// `RequestHolidays(year)` from the C++: fetch the year's public
/// holidays for the user's country on a background thread and post
/// the result back as `WM_HOLIDAYS`.
fn request_holidays(year: i32) {
    let st = state();
    if st.hol_cc.is_empty() || !st.hol_on || year < 1970 || st.hol_years.contains(&year) {
        return;
    }
    st.hol_years.insert(year);
    let cc = st.hol_cc.clone();
    let haddr = hwnd().0 as usize;
    std::thread::spawn(move || {
        let hwnd = HWND(haddr as *mut _);
        let path = format!("/api/v3/PublicHolidays/{}/{}", year, cc);
        let (status, body) = http_get_holidays("date.nager.at", &path);
        let ok = status == 200 && !body.is_empty();
        let mut list: Vec<HolDay> = Vec::new();
        if ok {
            let mut p = 0usize;
            loop {
                let Some((d, np)) = json_str(&body, p, "date") else {
                    break;
                };
                if d.len() < 10 {
                    break;
                }
                let Some((n, np2)) = json_str(&body, np, "localName") else {
                    break;
                };
                let (y, m, dd) = (
                    d[0..4].parse::<i64>().unwrap_or(0),
                    d[5..7].parse::<u32>().unwrap_or(0),
                    d[8..10].parse::<u32>().unwrap_or(0),
                );
                if y > 0 && (1..=12).contains(&m) && (1..=31).contains(&dd) {
                    list.push(HolDay { y, m, d: dd, name: n });
                }
                p = np2;
            }
        }
        let raw = Box::into_raw(Box::new(list));
        unsafe {
            let wp = if ok { year } else { -year };
            let _ = PostMessageW(hwnd, WM_HOLIDAYS, WPARAM(wp as isize as usize), LPARAM(raw as isize));
        }
    });
}

/// `HolidaysArrived(year, list)` from the C++: on failure drop the
/// year from the fetched set (so it can be retried); on success
/// append the holidays to the `feriados.txt` cache and add them as
/// events of the "Feriados" calendar.
fn holidays_arrived(year: i32, list: Vec<HolDay>) {
    let st = state();
    if year < 0 {
        st.hol_years.remove(&-year);
        invalidate();
        return;
    }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut lines: Vec<String> =
        std::fs::read_to_string(hol_file()).unwrap_or_default().lines().map(|s| s.to_string()).collect();
    if lines.is_empty() {
        lines.push("# Feriados baixados pelo Calendário do C_Theme (Nager.Date): H, país, ano, aaaammdd, nome".to_string());
    }
    lines.push(format!("H\t{}\t{}\t0\t", st.hol_cc, year));
    for hd in &list {
        lines.push(format!(
            "H\t{}\t{}\t{:04}{:02}{:02}\t{}",
            st.hol_cc,
            year,
            hd.y,
            hd.m,
            hd.d,
            esc(&hd.name)
        ));
    }
    let _ = std::fs::write(hol_file(), lines.join("\n") + "\n");
    for hd in &list {
        add_holiday(st, hd);
    }
    invalidate();
}

/// Request the anchor year (and the next one in December), as the
/// C++ does on start / when the "Feriados" calendar is turned on.
fn maybe_request_holidays() {
    let (year, dec) = {
        let st = state();
        let (y, m, _) = civil_from_days(st.anchor);
        (y as i32, m == 12)
    };
    request_holidays(year);
    if dec {
        request_holidays(year + 1);
    }
}

// ---------------------------------------------------------------------------
// Direct2D helpers
// ---------------------------------------------------------------------------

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
        rt.DrawText(
            &utf16,
            &fmt,
            r,
            &br,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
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
fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
}
fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe {
        rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
    }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

// ---------------------------------------------------------------------------
// palette / layout
// ---------------------------------------------------------------------------

struct Pal {
    bg: D2D1_COLOR_F,
    side: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    today: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        side: rgb(246, 246, 248),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        hover: rgba(0, 0, 0, 0.05),
        sel: rgba(10, 132, 255, 0.12),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        today: rgb(255, 59, 48),
    }
}

fn month_title(anchor: i64) -> String {
    let (y, m, _) = civil_from_days(anchor);
    format!("{} de {}", MONTHS[(m - 1) as usize], y)
}

fn shift_month(anchor: i64, delta: i32) -> i64 {
    let (mut y, mut m, d) = civil_from_days(anchor);
    let total = y * 12 + (m as i64 - 1) + delta as i64;
    y = total.div_euclid(12);
    m = (total.rem_euclid(12) + 1) as u32;
    let d = d.min(days_in_month(y, m));
    days_from_civil(y, m, d)
}

// ---------------------------------------------------------------------------
// rendering
// ---------------------------------------------------------------------------

fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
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
    let p = pal();
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&p.bg)) };
    draw_toolbar(&rt, st, cw, &p);
    draw_sidebar(&rt, st, ch, &p);
    match st.view {
        View::Month => draw_month(&rt, st, cw, ch, &p),
        View::Week => draw_week(&rt, st, cw, ch, &p),
        View::Day => draw_day(&rt, st, cw, ch, &p),
        View::Year => draw_year(&rt, st, cw, ch, &p),
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_toolbar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, p: &Pal) {
    fill_rect(rt, &rect(SIDE, 0.0, cw, TB), &p.chip_bg);
    draw_line(rt, SIDE, TB, cw, TB, &p.line, 1.0);
    fill_rounded(rt, &rect(SIDE + 12.0, 12.0, SIDE + 72.0, 44.0), 7.0, &p.sel);
    draw_text(
        rt,
        st,
        "Hoje",
        &rect(SIDE + 12.0, 12.0, SIDE + 72.0, 44.0),
        13.0,
        true,
        &p.accent,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    draw_text(
        rt,
        st,
        "<",
        &rect(SIDE + 84.0, 12.0, SIDE + 112.0, 44.0),
        16.0,
        true,
        &p.text,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    draw_text(
        rt,
        st,
        ">",
        &rect(SIDE + 112.0, 12.0, SIDE + 140.0, 44.0),
        16.0,
        true,
        &p.text,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    let title = match st.view {
        View::Month | View::Year => month_title(st.anchor),
        View::Week => {
            let (y, m, d) = civil_from_days(st.anchor - weekday(st.anchor) as i64);
            format!("Semana de {} de {} de {}", d, MONTHS[(m - 1) as usize], y)
        }
        View::Day => fmt_day_short(st.anchor),
    };
    draw_text(
        rt,
        st,
        &title,
        &rect(SIDE + 152.0, 8.0, cw - 260.0, 48.0),
        20.0,
        true,
        &p.text,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    let names = ["Dia", "Semana", "Mês", "Ano"];
    let views = [View::Day, View::Week, View::Month, View::Year];
    let x0 = cw - 248.0;
    fill_rounded(rt, &rect(x0, 12.0, cw - 12.0, 44.0), 7.0, &p.bg);
    for (i, name) in names.iter().enumerate() {
        let x = x0 + i as f32 * 59.0;
        if st.view == views[i] {
            fill_rounded(rt, &rect(x + 2.0, 14.0, x + 57.0, 42.0), 6.0, &p.chip_bg);
        }
        draw_text(
            rt,
            st,
            name,
            &rect(x, 12.0, x + 59.0, 44.0),
            12.0,
            st.view == views[i],
            &p.text,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
}

fn draw_sidebar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    fill_rect(rt, &rect(0.0, 0.0, SIDE, ch), &p.side);
    draw_line(rt, SIDE, 0.0, SIDE, ch, &p.line, 1.0);
    let sr = rect(12.0, 12.0, SIDE - 12.0, 40.0);
    fill_rounded(rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(
        rt,
        st,
        &q,
        &rect(24.0, 12.0, SIDE - 20.0, 40.0),
        13.0,
        false,
        if st.search.is_empty() { &p.sub } else { &p.text },
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    draw_text(
        rt,
        st,
        "Calendários",
        &rect(16.0, 54.0, SIDE - 12.0, 76.0),
        13.0,
        true,
        &p.sub,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    let mut y = 80.0;
    let cals = st.cals.clone();
    for cal in &cals {
        let r = rect(8.0, y, SIDE - 8.0, y + 30.0);
        if cal.on {
            fill_rounded(rt, &r, 6.0, &p.hover);
        }
        let (cr, cg, cb) = CAL_COLORS[cal.color % CAL_COLORS.len()];
        fill_ellipse(rt, 22.0, y + 15.0, 6.0, 6.0, &rgb(cr, cg, cb));
        draw_text(
            rt,
            st,
            &cal.name,
            &rect(36.0, y, SIDE - 16.0, y + 30.0),
            13.0,
            false,
            &p.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 32.0;
    }
    let dy = y + 12.0;
    draw_line(rt, 12.0, dy, SIDE - 12.0, dy, &p.line, 1.0);
    draw_text(
        rt,
        st,
        &fmt_day_short(st.sel_day),
        &rect(16.0, dy + 8.0, SIDE - 12.0, dy + 30.0),
        13.0,
        true,
        &p.text,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    let mut ey = dy + 34.0;
    let day_start = st.sel_day * 1440;
    let day_end = day_start + 1440;
    let evs: Vec<Ev> = st
        .visible_events()
        .into_iter()
        .filter(|e| e.start < day_end && e.end > day_start)
        .collect();
    if evs.is_empty() {
        draw_text(
            rt,
            st,
            "Nenhum evento",
            &rect(16.0, ey, SIDE - 12.0, ey + 22.0),
            12.0,
            false,
            &p.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
    for ev in &evs {
        let r = rect(12.0, ey, SIDE - 12.0, ey + 30.0);
        if st.sel_ev == ev.id {
            fill_rounded(rt, &r, 6.0, &p.sel);
        }
        let (cr, cg, cb) = st.cal_color(ev);
        fill_rounded(rt, &rect(16.0, ey + 8.0, 20.0, ey + 22.0), 2.0, &rgb(cr, cg, cb));
        let label = if ev.all_day {
            ev.title.clone()
        } else {
            format!("{} {}", fmt_time(ev.start), ev.title)
        };
        draw_text(
            rt,
            st,
            &label,
            &rect(26.0, ey, SIDE - 16.0, ey + 30.0),
            12.0,
            false,
            &p.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        ey += 32.0;
        if ey > ch - 90.0 {
            break;
        }
    }
    let nr = rect(12.0, ch - 44.0, SIDE - 12.0, ch - 12.0);
    fill_rounded(rt, &nr, 7.0, &p.chip_bg);
    draw_rounded(rt, &nr, 7.0, &p.line, 1.0);
    let nt = if st.new_text.is_empty() { "+ Novo evento".to_string() } else { st.new_text.clone() };
    draw_text(
        rt,
        st,
        &nt,
        &rect(22.0, ch - 44.0, SIDE - 20.0, ch - 12.0),
        12.0,
        false,
        if st.new_text.is_empty() { &p.sub } else { &p.text },
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
}

fn month_grid(anchor: i64) -> i64 {
    let (y, m, _) = civil_from_days(anchor);
    let first = days_from_civil(y, m, 1);
    first - weekday(first) as i64
}

fn draw_month(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE;
    let w = cw - SIDE;
    let colw = w / 7.0;
    for i in 0..7 {
        draw_text(
            rt,
            st,
            DOWS[i],
            &rect(x0 + i as f32 * colw, TB, x0 + (i + 1) as f32 * colw, TB + 28.0),
            12.0,
            true,
            &p.sub,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
    let grid_start = month_grid(st.anchor);
    let top = TB + 28.0;
    let rowh = (ch - top) / 6.0;
    let today = today_days();
    let evs = st.visible_events();
    for cell in 0..42 {
        let day = grid_start + cell as i64;
        let col = cell % 7;
        let row = cell / 7;
        let r = rect(
            x0 + col as f32 * colw,
            top + row as f32 * rowh,
            x0 + (col + 1) as f32 * colw,
            top + (row + 1) as f32 * rowh,
        );
        draw_line(rt, r.left, r.top, r.right, r.top, &p.line, 1.0);
        draw_line(rt, r.left, r.top, r.left, r.bottom, &p.line, 1.0);
        let (_, m, d) = civil_from_days(day);
        let (_, am, _) = civil_from_days(st.anchor);
        let in_month = m == am;
        if day == st.sel_day {
            fill_rect(rt, &rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), &p.sel);
        } else if day == st.hover_day {
            fill_rect(rt, &rect(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), &p.hover);
        }
        let num_color = if !in_month {
            &p.sub
        } else if day == today {
            &p.today
        } else {
            &p.text
        };
        if day == today {
            fill_ellipse(rt, r.left + 20.0, r.top + 16.0, 12.0, 12.0, &p.today);
            draw_text(
                rt,
                st,
                &d.to_string(),
                &rect(r.left + 6.0, r.top + 4.0, r.left + 34.0, r.top + 28.0),
                13.0,
                true,
                &rgb(255, 255, 255),
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        } else {
            draw_text(
                rt,
                st,
                &d.to_string(),
                &rect(r.left + 8.0, r.top + 4.0, r.left + 40.0, r.top + 28.0),
                13.0,
                false,
                num_color,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
        let day_start = day * 1440;
        let day_end = day_start + 1440;
        let mut cy = r.top + 30.0;
        let mut shown = 0;
        let mut extra = 0;
        for ev in evs.iter() {
            if ev.start < day_end && ev.end > day_start {
                if shown < 3 {
                    let (cr, cg, cb) = st.cal_color(ev);
                    let cr2 = rect(r.left + 6.0, cy, r.right - 6.0, cy + 18.0);
                    fill_rounded(rt, &cr2, 4.0, &rgba(cr, cg, cb, 0.18));
                    fill_rounded(rt, &rect(r.left + 6.0, cy, r.left + 9.0, cy + 18.0), 2.0, &rgb(cr, cg, cb));
                    draw_text(
                        rt,
                        st,
                        &ev.title,
                        &rect(r.left + 13.0, cy, r.right - 8.0, cy + 18.0),
                        11.0,
                        false,
                        &p.text,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    );
                    cy += 20.0;
                    shown += 1;
                } else {
                    extra += 1;
                }
            }
        }
        if extra > 0 {
            draw_text(
                rt,
                st,
                &format!("+{} mais", extra),
                &rect(r.left + 8.0, cy, r.right - 8.0, cy + 16.0),
                11.0,
                false,
                &p.sub,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
    }
}

fn draw_week(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE;
    let w = cw - SIDE;
    let colw = w / 7.0;
    let start = st.anchor - weekday(st.anchor) as i64;
    let today = today_days();
    let top = TB + 8.0;
    for i in 0..7 {
        let day = start + i as i64;
        let (_, _, d) = civil_from_days(day);
        let r = rect(x0 + i as f32 * colw, top, x0 + (i + 1) as f32 * colw, top + 34.0);
        if day == st.sel_day {
            fill_rounded(rt, &r, 6.0, &p.sel);
        }
        draw_text(
            rt,
            st,
            &format!("{} {}", DOWS[i], d),
            &r,
            13.0,
            day == today,
            if day == today { &p.today } else { &p.text },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        draw_line(rt, r.left, top + 36.0, r.left, ch, &p.line, 1.0);
    }
    let day_start = start * 1440;
    let evs = st.visible_events();
    let mut y = top + 44.0;
    for ev in evs.iter() {
        if ev.start >= day_start && ev.start < day_start + 7 * 1440 {
            let (cr, cg, cb) = st.cal_color(ev);
            let col = ((ev.start / 1440) - start) as f32;
            let r = rect(x0 + col * colw + 4.0, y, x0 + (col + 1.0) * colw - 4.0, y + 26.0);
            fill_rounded(rt, &r, 5.0, &rgba(cr, cg, cb, 0.20));
            draw_text(
                rt,
                st,
                &ev.title,
                &rect(r.left + 8.0, y, r.right - 8.0, y + 26.0),
                12.0,
                false,
                &p.text,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
            y += 30.0;
            if y > ch - 40.0 {
                break;
            }
        }
    }
    if y == top + 44.0 {
        draw_text(
            rt,
            st,
            "Nenhum evento nesta semana",
            &rect(x0 + 16.0, y, cw - 16.0, y + 24.0),
            13.0,
            false,
            &p.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
}

fn draw_day(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE + 16.0;
    let day_start = st.anchor * 1440;
    let mut y = TB + 12.0;
    draw_text(
        rt,
        st,
        &fmt_day_short(st.anchor),
        &rect(x0, y, cw - 16.0, y + 26.0),
        16.0,
        true,
        &p.text,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    y += 34.0;
    let evs: Vec<Ev> = st
        .visible_events()
        .into_iter()
        .filter(|e| e.start < day_start + 1440 && e.end > day_start)
        .collect();
    if evs.is_empty() {
        draw_text(
            rt,
            st,
            "Nenhum evento neste dia",
            &rect(x0, y, cw - 16.0, y + 24.0),
            13.0,
            false,
            &p.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
    for ev in &evs {
        let (cr, cg, cb) = st.cal_color(ev);
        let r = rect(x0, y, cw - 24.0, y + 44.0);
        fill_rounded(rt, &r, 8.0, &p.chip_bg);
        fill_rounded(rt, &rect(x0, y, x0 + 5.0, y + 44.0), 3.0, &rgb(cr, cg, cb));
        let when = if ev.all_day {
            "Dia inteiro".to_string()
        } else {
            format!("{} – {}", fmt_time(ev.start), fmt_time(ev.end))
        };
        draw_text(
            rt,
            st,
            &ev.title,
            &rect(x0 + 16.0, y + 4.0, cw - 40.0, y + 26.0),
            14.0,
            true,
            &p.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        draw_text(
            rt,
            st,
            &when,
            &rect(x0 + 16.0, y + 24.0, cw - 40.0, y + 42.0),
            12.0,
            false,
            &p.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        y += 52.0;
        if y > ch - 60.0 {
            break;
        }
    }
}

fn draw_year(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let (y, _, _) = civil_from_days(st.anchor);
    let x0 = SIDE + 16.0;
    let cols = 4;
    let cw2 = (cw - x0 - 16.0) / cols as f32;
    let ch2 = (ch - TB - 16.0) / 3.0;
    let evs = st.visible_events();
    for m in 1..=12u32 {
        let col = (m - 1) % 4;
        let row = (m - 1) / 4;
        let mx = x0 + col as f32 * cw2;
        let my = TB + 8.0 + row as f32 * ch2;
        draw_text(
            rt,
            st,
            &format!("{} {}", MONTHS[(m - 1) as usize], y),
            &rect(mx, my, mx + cw2 - 12.0, my + 22.0),
            13.0,
            true,
            &p.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        let first = days_from_civil(y, m, 1);
        let start = first - weekday(first) as i64;
        let cellw = (cw2 - 16.0) / 7.0;
        let cellh = 16.0;
        let today = today_days();
        for cell in 0..42 {
            let day = start + cell as i64;
            let (_, mm, d) = civil_from_days(day);
            if mm != m {
                continue;
            }
            let cx = mx + (cell % 7) as f32 * cellw;
            let cy = my + 26.0 + (cell / 7) as f32 * cellh;
            let has = evs.iter().any(|e| e.start / 1440 <= day && e.end / 1440 > day);
            if has {
                fill_ellipse(rt, cx + cellw / 2.0, cy + 7.0, 7.0, 7.0, &p.sel);
            }
            if day == today {
                fill_ellipse(rt, cx + cellw / 2.0, cy + 7.0, 7.0, 7.0, &p.today);
            }
            draw_text(
                rt,
                st,
                &d.to_string(),
                &rect(cx, cy, cx + cellw, cy + 14.0),
                9.0,
                false,
                if day == st.sel_day { &p.accent } else { &p.text },
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// input
// ---------------------------------------------------------------------------

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    if y < TB && x > SIDE {
        if in_rect(&rect(SIDE + 12.0, 12.0, SIDE + 72.0, 44.0), x, y) {
            st.anchor = today_days();
            st.sel_day = today_days();
        } else if in_rect(&rect(SIDE + 84.0, 12.0, SIDE + 112.0, 44.0), x, y) {
            st.anchor = match st.view {
                View::Month | View::Year => shift_month(st.anchor, -1),
                View::Week => st.anchor - 7,
                View::Day => st.anchor - 1,
            };
        } else if in_rect(&rect(SIDE + 112.0, 12.0, SIDE + 140.0, 44.0), x, y) {
            st.anchor = match st.view {
                View::Month | View::Year => shift_month(st.anchor, 1),
                View::Week => st.anchor + 7,
                View::Day => st.anchor + 1,
            };
        } else {
            let names = [View::Day, View::Week, View::Month, View::Year];
            let x0 = cw - 248.0;
            for i in 0..4 {
                if in_rect(&rect(x0 + i as f32 * 59.0, 12.0, x0 + (i + 1) as f32 * 59.0, 44.0), x, y) {
                    st.view = names[i];
                }
            }
        }
        drop(st);
        maybe_request_holidays();
        invalidate();
        return;
    }
    if x < SIDE {
        st.search_focus = in_rect(&rect(12.0, 12.0, SIDE - 12.0, 40.0), x, y);
        st.new_focus = in_rect(&rect(12.0, ch - 44.0, SIDE - 12.0, ch - 12.0), x, y);
        let mut cy = 80.0;
        let mut hol_turned_on = false;
        for i in 0..st.cals.len() {
            if in_rect(&rect(8.0, cy, SIDE - 8.0, cy + 30.0), x, y) {
                st.cals[i].on = !st.cals[i].on;
                if st.cals[i].id == HOL_CAL {
                    st.hol_on = st.cals[i].on;
                    hol_turned_on = st.hol_on;
                }
                st.save();
            }
            cy += 32.0;
        }
        if hol_turned_on {
            drop(st);
            maybe_request_holidays();
            invalidate();
            return;
        }
        let day_start = st.sel_day * 1440;
        let day_end = day_start + 1440;
        let mut ey = cy + 12.0 + 34.0;
        let evs: Vec<Ev> = st
            .visible_events()
            .into_iter()
            .filter(|e| e.start < day_end && e.end > day_start)
            .collect();
        for ev in &evs {
            if in_rect(&rect(12.0, ey, SIDE - 12.0, ey + 30.0), x, y) {
                st.sel_ev = ev.id;
            }
            ey += 32.0;
        }
        invalidate();
        return;
    }
    st.search_focus = false;
    st.new_focus = false;
    if st.view == View::Month {
        let grid_start = month_grid(st.anchor);
        let top = TB + 28.0;
        let colw = (cw - SIDE) / 7.0;
        let rowh = (ch - top) / 6.0;
        if x >= SIDE && y >= top {
            let col = ((x - SIDE) / colw) as i64;
            let row = ((y - top) / rowh) as i64;
            if (0..7).contains(&col) && (0..6).contains(&row) {
                st.sel_day = grid_start + row * 7 + col;
                st.anchor = st.sel_day;
                st.sel_ev = -1;
            }
        }
    } else if st.view == View::Week {
        let colw = (cw - SIDE) / 7.0;
        if x >= SIDE && y >= TB {
            let start = st.anchor - weekday(st.anchor) as i64;
            let col = ((x - SIDE) / colw) as i64;
            if (0..7).contains(&col) {
                st.sel_day = start + col;
                st.anchor = st.sel_day;
            }
        }
    } else if st.view == View::Year {
        let (yy, _, _) = civil_from_days(st.anchor);
        let x0 = SIDE + 16.0;
        let cw2 = (cw - x0 - 16.0) / 4.0;
        let ch2 = (ch - TB - 16.0) / 3.0;
        for m in 1..=12u32 {
            let col = (m - 1) % 4;
            let row = (m - 1) / 4;
            let mx = x0 + col as f32 * cw2;
            let my = TB + 8.0 + row as f32 * ch2;
            if x >= mx && x < mx + cw2 && y >= my + 26.0 && y < my + 26.0 + 6.0 * 16.0 {
                let first = days_from_civil(yy, m, 1);
                let start = first - weekday(first) as i64;
                let cellw = (cw2 - 16.0) / 7.0;
                let c = ((x - mx) / cellw) as i64;
                let r = ((y - (my + 26.0)) / 16.0) as i64;
                if (0..7).contains(&c) && (0..6).contains(&r) {
                    let day = start + r * 7 + c;
                    let (_, mm, _) = civil_from_days(day);
                    if mm == m {
                        st.sel_day = day;
                        st.anchor = day;
                        st.view = View::Month;
                    }
                }
            }
        }
    }
    invalidate();
}

fn on_char(ch: char) {
    let st = state();
    if st.new_focus {
        match ch {
            '\r' => {
                let title = st.new_text.trim().to_string();
                if !title.is_empty() {
                    let id = st.next_id;
                    st.next_id += 1;
                    let day = st.sel_day * 1440;
                    st.events.push(Ev {
                        id,
                        start: day,
                        end: day + 1440,
                        all_day: true,
                        title,
                        color: 0,
                        notes: String::new(),
                        cal: 1,
                    });
                    st.new_text.clear();
                    st.save();
                }
            }
            '\u{8}' => {
                st.new_text.pop();
            }
            c if !c.is_control() => st.new_text.push(c),
            _ => {}
        }
    } else if st.search_focus {
        match ch {
            '\u{8}' => {
                st.search.pop();
            }
            '\r' => st.search_focus = false,
            c if !c.is_control() => st.search.push(c),
            _ => {}
        }
    }
    invalidate();
}

fn on_keydown(vk: u32) {
    let st = state();
    match vk {
        0x2E => {
            if st.sel_ev >= 0 {
                st.events.retain(|e| e.id != st.sel_ev);
                st.sel_ev = -1;
                st.save();
            }
        }
        0x25 => st.sel_day -= 1,
        0x27 => st.sel_day += 1,
        0x26 => st.sel_day -= 7,
        0x28 => st.sel_day += 7,
        0x1B => {
            st.search.clear();
            st.new_text.clear();
            st.search_focus = false;
            st.new_focus = false;
        }
        _ => return,
    }
    st.anchor = st.sel_day;
    invalidate();
}

// ---------------------------------------------------------------------------
// window
// ---------------------------------------------------------------------------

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
        let today = today_days();
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            view: View::Month,
            anchor: today,
            sel_day: today,
            sel_ev: -1,
            events: Vec::new(),
            cals: vec![
                Cal { id: 1, name: "Pessoal".into(), color: 0, on: true },
                Cal { id: 2, name: "Trabalho".into(), color: 2, on: true },
                Cal { id: 3, name: "Família".into(), color: 3, on: true },
            ],
            next_id: 4,
            hover_day: i64::MIN,
            new_text: String::new(),
            new_focus: false,
            search: String::new(),
            search_focus: false,
            hol_cc: String::new(),
            hol_on: true,
            hol_years: HashSet::new(),
            hol_next_id: -1000,
        };
        st.load();
        // Holiday country, as in the C++ (`GetUserDefaultGeoName`).
        let mut cc_buf = [0u16; 8];
        let n = unsafe { GetUserDefaultGeoName(&mut cc_buf) };
        if n == 2 {
            st.hol_cc = String::from_utf16_lossy(&cc_buf[..2]);
        }
        if !st.hol_cc.is_empty() {
            st.cals.push(Cal { id: HOL_CAL, name: "Feriados".into(), color: 1, on: st.hol_on });
        }
        load_holiday_cache(&mut st);
        *g_cell().get() = Some(st);
        maybe_request_holidays();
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
            WM_PAINT => {
                if has_state() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    render(hwnd);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_HOLIDAYS => {
                if has_state() {
                    let year = wparam.0 as isize as i32;
                    let raw = lparam.0 as *mut Vec<HolDay>;
                    if !raw.is_null() {
                        let list = *unsafe { Box::from_raw(raw) };
                        holidays_arrived(year, list);
                    }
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
            WM_MOUSEMOVE => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    let st = state();
                    if st.view == View::Month {
                        let (cw, ch) = client_size(hwnd);
                        let grid_start = month_grid(st.anchor);
                        let top = TB + 28.0;
                        let colw = (cw - SIDE) / 7.0;
                        let rowh = (ch - top) / 6.0;
                        if x >= SIDE && y >= top {
                            let col = ((x - SIDE) / colw) as i64;
                            let row = ((y - top) / rowh) as i64;
                            if (0..7).contains(&col) && (0..6).contains(&row) {
                                let d = grid_start + row * 7 + col;
                                if d != st.hover_day {
                                    st.hover_day = d;
                                    invalidate();
                                }
                            }
                        }
                    }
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
                    on_keydown(wparam.0 as u32);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
