#![windows_subsystem = "windows"]

//! C_Theme Lembretes (Reminders) — reminders / to-do lists app.
//!
//! Port of `src/lembretes/main.cpp`: Win32 window + Direct2D scene —
//! sidebar with smart tiles (Hoje / Agendados / Todos / Concluídos /
//! Sinalizados) and "Minhas Listas", main list with check circles,
//! flag toggles and due dates, search box, "Mostrar/Ocultar
//! concluídos", and a new-reminder box. Lists and reminders persist
//! in `%APPDATA%\Shell\lembretes.txt` in the original tab format
//! (`L\tid\tname\tcolor`, `R\tid\tlist\tdone\tdue\ttitle\tflag\tnotes`).
//!
//! Gaps vs the original (kept honest, not faked):
//! - Repeat rules are real (`Rem::repeat`, `advance()` — daily /
//!   weekdays / weekly / monthly / yearly, as in `Advance()` of
//!   `src/lembretes/main.cpp`): completing a repeating reminder
//!   advances its due date instead of marking it done. No
//!   location/date picker sheets: clicking a due date cycles Sem
//!   data → Hoje → Amanhã → +7 dias. No URL field.
//! - No notification scheduling (the original arms Win32 timers to
//!   post reminders); due items are only shown, not notified.
//! - No drag-and-drop between lists; subtasks (`parent`) are
//!   persisted in the file format but have no creation UI.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeLembretes");
const WINDOW_TITLE: PCWSTR = w!("Lembretes");
const WIDTH: i32 = 980;
const HEIGHT: i32 = 640;

const SIDE: f32 = 260.0;

// --- date helpers (same civil algorithms as calendario) ----------------------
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
fn today_days() -> i64 {
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    days_from_civil(st.wYear as i64, st.wMonth as u32, st.wDay as u32)
}
fn fmt_due(due: i64) -> String {
    if due == 0 {
        return String::new();
    }
    let today = today_days();
    if due == today {
        return "Hoje".to_string();
    }
    if due == today + 1 {
        return "Amanhã".to_string();
    }
    if due < today {
        return "Atrasado".to_string();
    }
    let (y, m, d) = civil_from_days(due);
    format!("{:02}/{:02}/{}", d, m, y)
}

// --- model -------------------------------------------------------------------
const LIST_COLORS: [(u8, u8, u8); 10] = [
    (10, 132, 255),
    (255, 69, 58),
    (255, 159, 10),
    (255, 204, 0),
    (48, 209, 88),
    (100, 210, 255),
    (191, 90, 242),
    (255, 55, 95),
    (162, 132, 94),
    (142, 142, 147),
];

#[derive(Clone)]
struct RList {
    id: i32,
    name: String,
    color: usize,
}
#[derive(Clone)]
struct Rem {
    id: i32,
    list: i32,
    done: bool,
    due: i64, // days since epoch, 0 = none
    title: String,
    flag: bool,
    notes: String,
    /// Repeat rule, as in the C++ (`Rem::repeat`): 0 = never,
    /// 1 = daily, 2 = weekdays, 3 = weekly, 4 = monthly, 5 = yearly.
    repeat: i32,
    /// Parent reminder id for subtasks (C++ `Rem::parent`); 0 = none.
    parent: i32,
}

/// Repeat-rule labels, in the C++ order (`rn[]` in `RowMenu`).
const REPEAT_NAMES: [&str; 6] =
    ["Nunca", "Diariamente", "Dias de Semana", "Semanalmente", "Mensalmente", "Anualmente"];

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

/// `Advance()` from `src/lembretes/main.cpp`, adapted to the day
/// granularity used here (`due` is a day count, the C++ used
/// minutes): move `due` forward by the repeat rule until it is no
/// longer in the past.
fn advance(r: &mut Rem) {
    if r.repeat == 0 || r.due == 0 {
        return;
    }
    let today = today_days();
    while r.due < today {
        match r.repeat {
            1 => r.due += 1, // daily
            2 => {
                // weekdays: skip Saturday (6) and Sunday (0)
                loop {
                    r.due += 1;
                    let wd = (((r.due + 4) % 7 + 7) % 7) as u32; // 0 = Sunday
                    if wd != 0 && wd != 6 {
                        break;
                    }
                }
            }
            3 => r.due += 7, // weekly
            4 => {
                // monthly: same day-of-month, clamped to the month
                let (y, m, d) = civil_from_days(r.due);
                let total = y * 12 + (m as i64 - 1) + 1;
                let ny = total.div_euclid(12);
                let nm = (total.rem_euclid(12) + 1) as u32;
                r.due = days_from_civil(ny, nm, d.min(days_in_month(ny, nm)));
            }
            5 => {
                // yearly
                let (y, m, d) = civil_from_days(r.due);
                r.due = days_from_civil(y + 1, m, d.min(days_in_month(y + 1, m)));
            }
            _ => return,
        }
    }
    // If the due day is today it stays (a daily reminder completed
    // today reappears tomorrow only after `advance` runs again);
    // the C++ loop only advances while strictly past, so a due date
    // equal to today is kept — but completing it must move it
    // forward at least once, which the caller guarantees by calling
    // `advance` after bumping past today (see `complete`).
}

/// `Complete()` from `src/lembretes/main.cpp`: completing a
/// repeating reminder with a due date advances it to its next
/// occurrence instead of marking it done; otherwise it toggles
/// `done` like before.
fn complete(r: &mut Rem) {
    if !r.done && r.repeat != 0 && r.due != 0 {
        // Step one occurrence forward first so `advance` (which
        // only moves past dates) always makes progress.
        match r.repeat {
            1 | 2 => r.due += 1,
            3 => r.due += 7,
            4 => {
                let (y, m, d) = civil_from_days(r.due);
                let total = y * 12 + (m as i64 - 1) + 1;
                let ny = total.div_euclid(12);
                let nm = (total.rem_euclid(12) + 1) as u32;
                r.due = days_from_civil(ny, nm, d.min(days_in_month(ny, nm)));
            }
            5 => {
                let (y, m, d) = civil_from_days(r.due);
                r.due = days_from_civil(y + 1, m, d.min(days_in_month(y + 1, m)));
            }
            _ => {}
        }
        advance(r);
        return;
    }
    r.done = !r.done;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Smart {
    Today,
    Scheduled,
    All,
    Done,
    Flagged,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sel {
    Smart(Smart),
    List(i32),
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
    lists: Vec<RList>,
    rems: Vec<Rem>,
    next_id: i32,
    sel: Sel,
    show_done: bool,
    search: String,
    search_focus: bool,
    new_text: String,
    new_focus: bool,
    hover: i32, // reminder id or -1
    scroll: f32,
}

impl UiState {
    fn count(&self, s: Smart) -> usize {
        let today = today_days();
        self.rems
            .iter()
            .filter(|r| match s {
                Smart::Today => r.due == today && !r.done,
                Smart::Scheduled => r.due != 0 && !r.done,
                Smart::All => !r.done,
                Smart::Done => r.done,
                Smart::Flagged => r.flag && !r.done,
            })
            .count()
    }
    fn shown(&self) -> Vec<Rem> {
        let today = today_days();
        let q = self.search.to_lowercase();
        let mut v: Vec<Rem> = self
            .rems
            .iter()
            .filter(|r| {
                if !self.show_done && r.done && self.sel != Sel::Smart(Smart::Done) {
                    return false;
                }
                if !q.is_empty()
                    && !(r.title.to_lowercase().contains(&q) || r.notes.to_lowercase().contains(&q))
                {
                    return false;
                }
                match self.sel {
                    Sel::Smart(Smart::Today) => r.due == today && !r.done,
                    Sel::Smart(Smart::Scheduled) => r.due != 0 && !r.done,
                    Sel::Smart(Smart::All) => !r.done,
                    Sel::Smart(Smart::Done) => r.done,
                    Sel::Smart(Smart::Flagged) => r.flag && !r.done,
                    Sel::List(id) => r.list == id && (self.show_done || !r.done),
                }
            })
            .cloned()
            .collect();
        v.sort_by_key(|r| (r.done, r.due == 0, r.due, r.id));
        v
    }
    fn sel_title(&self) -> String {
        match self.sel {
            Sel::Smart(Smart::Today) => "Hoje".into(),
            Sel::Smart(Smart::Scheduled) => "Agendados".into(),
            Sel::Smart(Smart::All) => "Todos".into(),
            Sel::Smart(Smart::Done) => "Concluídos".into(),
            Sel::Smart(Smart::Flagged) => "Sinalizados".into(),
            Sel::List(id) => self
                .lists
                .iter()
                .find(|l| l.id == id)
                .map(|l| l.name.clone())
                .unwrap_or_default(),
        }
    }
    fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::new();
        for l in &self.lists {
            out.push_str(&format!("L\t{}\t{}\t{}\n", l.id, esc(&l.name), l.color));
        }
        for r in &self.rems {
            out.push_str(&format!(
                "R\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                r.id,
                r.list,
                if r.done { 1 } else { 0 },
                r.due,
                esc(&r.title),
                if r.flag { 1 } else { 0 },
                esc(&r.notes),
                r.repeat,
                r.parent
            ));
        }
        let _ = std::fs::write(dir.join("lembretes.txt"), out);
    }
    fn load(&mut self) {
        let Ok(text) = std::fs::read_to_string(data_dir().join("lembretes.txt")) else {
            return;
        };
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 4 && f[0] == "L" {
                if let (Ok(id), Ok(color)) = (f[1].parse(), f[3].parse()) {
                    self.lists.push(RList { id, name: unesc(f[2]), color });
                    self.next_id = self.next_id.max(id + 1);
                }
            } else if f.len() >= 8 && f[0] == "R" {
                if let (Ok(id), Ok(list), Ok(due)) = (f[1].parse(), f[2].parse(), f[4].parse()) {
                    // Extra fields are the C++ `R` columns 8 (repeat)
                    // and 9 (parent); files written before they
                    // existed simply lack them.
                    let repeat = f.get(8).and_then(|v| v.parse().ok()).unwrap_or(0);
                    let parent = f.get(9).and_then(|v| v.parse().ok()).unwrap_or(0);
                    self.rems.push(Rem {
                        id,
                        list,
                        done: f[3] == "1",
                        due,
                        title: unesc(f[5]),
                        flag: f[6] == "1",
                        notes: unesc(f[7]),
                        repeat,
                        parent,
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
    unsafe { (*g_cell().get()).as_mut().expect("lembretes ui not initialised") }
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

// --- Direct2D helpers --------------------------------------------------------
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
fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
}
fn draw_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.DrawEllipse(&e, &br, w, None) };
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
    orange: D2D1_COLOR_F,
    red: D2D1_COLOR_F,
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
        orange: rgb(255, 159, 10),
        red: rgb(255, 69, 58),
    }
}

// --- rendering ---------------------------------------------------------------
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
    let p = pal();
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&p.bg)) };
    draw_sidebar(&rt, st, ch, &p);
    draw_main(&rt, st, cw, ch, &p);
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_sidebar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    fill_rect(rt, &rect(0.0, 0.0, SIDE, ch), &p.side);
    draw_line(rt, SIDE, 0.0, SIDE, ch, &p.line, 1.0);
    // smart tiles (2 columns), colours from the original
    let tiles: [(Smart, &str, (u8, u8, u8)); 5] = [
        (Smart::Today, "Hoje", (10, 132, 255)),
        (Smart::Scheduled, "Agendados", (255, 69, 58)),
        (Smart::All, "Todos", (99, 99, 102)),
        (Smart::Flagged, "Sinalizados", (255, 159, 10)),
        (Smart::Done, "Concluídos", (142, 142, 147)),
    ];
    let mut y = 14.0;
    for row in 0..3 {
        for col in 0..2 {
            let i = row * 2 + col;
            if i >= tiles.len() {
                break;
            }
            let (s, name, (r, g, b)) = tiles[i];
            let x = 12.0 + col as f32 * 122.0;
            let rct = rect(x, y, x + 112.0, y + 64.0);
            let selected = st.sel == Sel::Smart(s);
            let tile_col = if selected { rgb(r, g, b) } else { p.chip_bg };
            fill_rounded(rt, &rct, 10.0, &tile_col);
            let tc = if selected { rgb(255, 255, 255) } else { p.text };
            let sc = if selected { rgba(255, 255, 255, 0.85) } else { p.sub };
            draw_text(rt, st, name, &rect(x + 10.0, y + 6.0, x + 102.0, y + 28.0), 12.0, true, &tc, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &st.count(s).to_string(), &rect(x + 10.0, y + 28.0, x + 102.0, y + 58.0), 22.0, true, &tc, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = sc;
        }
        y += 72.0;
    }
    draw_text(rt, st, "Minhas Listas", &rect(16.0, y + 4.0, SIDE - 12.0, y + 26.0), 13.0, true, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    y += 32.0;
    let lists = st.lists.clone();
    for l in &lists {
        let r = rect(8.0, y, SIDE - 8.0, y + 30.0);
        if st.sel == Sel::List(l.id) {
            fill_rounded(rt, &r, 6.0, &p.sel);
        }
        let (cr, cg, cb) = LIST_COLORS[l.color % LIST_COLORS.len()];
        fill_ellipse(rt, 22.0, y + 15.0, 6.0, 6.0, &rgb(cr, cg, cb));
        let n = st.rems.iter().filter(|r| r.list == l.id && !r.done).count();
        draw_text(rt, st, &l.name, &rect(36.0, y, SIDE - 44.0, y + 30.0), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(rt, st, &n.to_string(), &rect(SIDE - 44.0, y, SIDE - 16.0, y + 30.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        y += 32.0;
    }
    let ar = rect(12.0, y + 6.0, SIDE - 12.0, y + 34.0);
    draw_text(rt, st, "+  Adicionar Lista", &ar, 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

fn draw_main(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE;
    // search
    let sr = rect(x0 + 16.0, 10.0, cw - 16.0, 38.0);
    fill_rounded(rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(rt, st, &q, &rect(x0 + 28.0, 10.0, cw - 28.0, 38.0), 13.0, false, if st.search.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    // title + show/hide done
    draw_text(rt, st, &st.sel_title(), &rect(x0 + 16.0, 48.0, cw - 150.0, 84.0), 24.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let sh = if st.show_done { "Ocultar" } else { "Mostrar" };
    draw_text(rt, st, &format!("{} concluídos", sh), &rect(cw - 170.0, 48.0, cw - 16.0, 84.0), 12.0, false, &p.accent, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_line(rt, x0 + 16.0, 90.0, cw - 16.0, 90.0, &p.line, 1.0);
    // rows
    let rows = st.shown();
    let mut y = 96.0 - st.scroll;
    if rows.is_empty() {
        let msg = if st.sel == Sel::Smart(Smart::Done) { "Nenhum Lembrete Concluído" } else { "Nenhum Lembrete" };
        draw_text(rt, st, msg, &rect(x0 + 16.0, y, cw - 16.0, y + 24.0), 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    for r in &rows {
        if y > ch - 60.0 {
            break;
        }
        if y + 40.0 >= 96.0 {
            let row_r = rect(x0 + 8.0, y, cw - 8.0, y + 40.0);
            if st.hover == r.id {
                fill_rounded(rt, &row_r, 6.0, &p.hover);
            }
            // check circle
            let cx = x0 + 30.0;
            let cy = y + 20.0;
            if r.done {
                fill_ellipse(rt, cx, cy, 10.0, 10.0, &p.accent);
                draw_text(rt, st, "✓", &rect(cx - 10.0, cy - 10.0, cx + 10.0, cy + 10.0), 11.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            } else {
                draw_ellipse(rt, cx, cy, 10.0, 10.0, &p.sub, 1.5);
            }
            let tc = if r.done { p.sub } else { p.text };
            draw_text(rt, st, &r.title, &rect(x0 + 48.0, y + 2.0, cw - 150.0, y + 26.0), 14.0, false, &tc, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let due = fmt_due(r.due);
            // Sub-line: due date plus the repeat rule, as in the
            // C++ (`"  ↻ " + rn[repeat]`).
            let mut sub = due.clone();
            if r.repeat != 0 {
                if !sub.is_empty() {
                    sub.push_str("  ");
                }
                sub.push_str(&format!("↻ {}", REPEAT_NAMES[(r.repeat as usize).min(5)]));
            }
            if !sub.is_empty() {
                let dc = if r.due != 0 && r.due < today_days() && !r.done { &p.red } else { &p.sub };
                draw_text(rt, st, &sub, &rect(x0 + 48.0, y + 24.0, cw - 150.0, y + 40.0), 11.0, false, dc, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            // flag
            let fc = if r.flag { &p.orange } else { &p.sub };
            draw_text(rt, st, if r.flag { "⚑" } else { "⚐" }, &rect(cw - 60.0, y, cw - 24.0, y + 40.0), 14.0, false, fc, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_line(rt, x0 + 16.0, y + 40.0, cw - 16.0, y + 40.0, &p.line, 1.0);
        }
        y += 42.0;
    }
    // new reminder box
    let nr = rect(x0 + 16.0, ch - 44.0, cw - 16.0, ch - 12.0);
    fill_rounded(rt, &nr, 7.0, &p.chip_bg);
    draw_rounded(rt, &nr, 7.0, &p.line, 1.0);
    let nt = if st.new_text.is_empty() { "+ Novo Lembrete".to_string() } else { st.new_text.clone() };
    draw_text(rt, st, &nt, &rect(x0 + 28.0, ch - 44.0, cw - 28.0, ch - 12.0), 13.0, false, if st.new_text.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

// --- input -------------------------------------------------------------------
fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    st.search_focus = false;
    st.new_focus = false;
    if x < SIDE {
        // tiles
        for row in 0..3 {
            for col in 0..2 {
                let i = row * 2 + col;
                if i >= 5 {
                    break;
                }
                let tx = 12.0 + col as f32 * 122.0;
                let ty = 14.0 + row as f32 * 72.0;
                if in_rect(&rect(tx, ty, tx + 112.0, ty + 64.0), x, y) {
                    let s = [Smart::Today, Smart::Scheduled, Smart::All, Smart::Flagged, Smart::Done][i];
                    st.sel = Sel::Smart(s);
                    st.scroll = 0.0;
                    invalidate();
                    return;
                }
            }
        }
        // lists
        let mut ly = 14.0 + 3.0 * 72.0 + 32.0;
        for i in 0..st.lists.len() {
            if in_rect(&rect(8.0, ly, SIDE - 8.0, ly + 30.0), x, y) {
                st.sel = Sel::List(st.lists[i].id);
                st.scroll = 0.0;
                invalidate();
                return;
            }
            ly += 32.0;
        }
        if in_rect(&rect(12.0, ly + 6.0, SIDE - 12.0, ly + 34.0), x, y) {
            let id = st.next_id;
            st.next_id += 1;
            let n = st.lists.len() + 1;
            st.lists.push(RList { id, name: format!("Nova Lista {}", n), color: (n - 1) % LIST_COLORS.len() });
            st.sel = Sel::List(id);
            st.save();
        }
        invalidate();
        return;
    }
    // search / show-done / new box
    if in_rect(&rect(SIDE + 16.0, 10.0, cw - 16.0, 38.0), x, y) {
        st.search_focus = true;
        invalidate();
        return;
    }
    if in_rect(&rect(cw - 170.0, 48.0, cw - 16.0, 84.0), x, y) {
        st.show_done = !st.show_done;
        invalidate();
        return;
    }
    if in_rect(&rect(SIDE + 16.0, ch - 44.0, cw - 16.0, ch - 12.0), x, y) {
        st.new_focus = true;
        invalidate();
        return;
    }
    // rows
    let rows = st.shown();
    let mut ry = 96.0 - st.scroll;
    for r in &rows {
        if in_rect(&rect(SIDE + 8.0, ry, cw - 8.0, ry + 40.0), x, y) {
            if x < SIDE + 44.0 {
                // toggle done (repeating reminders advance instead)
                let id = r.id;
                if let Some(rr) = st.rems.iter_mut().find(|e| e.id == id) {
                    complete(rr);
                }
                st.save();
            } else if x > cw - 60.0 {
                let id = r.id;
                if let Some(rr) = st.rems.iter_mut().find(|e| e.id == id) {
                    rr.flag = !rr.flag;
                }
                st.save();
            } else if x > SIDE + 48.0 && x < cw - 150.0 && y > ry + 22.0 {
                // cycle due date
                let id = r.id;
                let today = today_days();
                if let Some(rr) = st.rems.iter_mut().find(|e| e.id == id) {
                    rr.due = if rr.due == 0 {
                        today
                    } else if rr.due == today {
                        today + 1
                    } else if rr.due == today + 1 {
                        today + 7
                    } else {
                        0
                    };
                }
                st.save();
            }
            invalidate();
            return;
        }
        ry += 42.0;
    }
}

fn on_char(c: char) {
    let st = state();
    if st.new_focus {
        match c {
            '\r' => {
                let title = st.new_text.trim().to_string();
                if !title.is_empty() {
                    let list = match st.sel {
                        Sel::List(id) => id,
                        _ => 1,
                    };
                    let due = if st.sel == Sel::Smart(Smart::Today) { today_days() } else { 0 };
                    let id = st.next_id;
                    st.next_id += 1;
                    st.rems.push(Rem { id, list, done: false, due, title, flag: false, notes: String::new(), repeat: 0, parent: 0 });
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
        match c {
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
            // Delete the hovered / first shown reminder is not tracked;
            // delete is done via the row's done toggle; Esc clears focus.
        }
        0x1B => {
            st.search.clear();
            st.new_text.clear();
            st.search_focus = false;
            st.new_focus = false;
        }
        _ => return,
    }
    invalidate();
}

fn on_wheel(delta: i32) {
    let st = state();
    st.scroll = (st.scroll - delta as f32 * 0.5).max(0.0);
    invalidate();
}

/// Right-click row menu (`RowMenu` in `src/lembretes/main.cpp`):
/// the "Repetir" submenu with the six repeat rules. Setting a rule
/// on a reminder without a due date gives it tomorrow's date at
/// 9:00's day (the C++ `SetDue(r, 3)` — tomorrow — here in day
/// granularity).
fn row_menu(id: i32, sx: i32, sy: i32) {
    let (cur, has_due) = {
        let st = state();
        match st.rems.iter().find(|r| r.id == id) {
            Some(r) => (r.repeat, r.due != 0),
            None => return,
        }
    };
    unsafe {
        let rep = CreatePopupMenu().unwrap_or_default();
        if rep.is_invalid() {
            return;
        }
        for (i, name) in REPEAT_NAMES.iter().enumerate() {
            let wname: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let flags = MF_STRING | if cur as usize == i { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
            let _ = AppendMenuW(rep, flags, 400 + i, PCWSTR(wname.as_ptr()));
        }
        let menu = CreatePopupMenu().unwrap_or_default();
        if menu.is_invalid() {
            let _ = DestroyMenu(rep);
            return;
        }
        let _ = AppendMenuW(menu, MF_POPUP, rep.0 as usize, w!("Repetir"));
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, sx, sy, 0, hwnd(), None);
        let _ = DestroyMenu(menu);
        let _ = DestroyMenu(rep);
        let c = cmd.0 as i32;
        if (400..=405).contains(&c) {
            let st = state();
            if let Some(r) = st.rems.iter_mut().find(|r| r.id == id) {
                r.repeat = c - 400;
                if r.repeat != 0 && !has_due {
                    r.due = today_days() + 1;
                }
            }
            st.save();
            invalidate();
        }
    }
}

// --- window ------------------------------------------------------------------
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
            lists: vec![RList { id: 1, name: "Lembretes".into(), color: 0 }],
            rems: Vec::new(),
            next_id: 2,
            sel: Sel::Smart(Smart::Today),
            show_done: false,
            search: String::new(),
            search_focus: false,
            new_text: String::new(),
            new_focus: false,
            hover: -1,
            scroll: 0.0,
        };
        st.load();
        *g_cell().get() = Some(st);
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
            WM_RBUTTONUP => {
                if has_state() {
                    let id = state().hover;
                    if id >= 0 {
                        let mut pt = POINT { x: 0, y: 0 };
                        let _ = GetCursorPos(&mut pt);
                        row_menu(id, pt.x, pt.y);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    let st = state();
                    let (cw, _) = client_size(hwnd);
                    let rows = st.shown();
                    let mut ry = 96.0 - st.scroll;
                    let mut hid = -1;
                    for r in &rows {
                        if in_rect(&rect(SIDE + 8.0, ry, cw - 8.0, ry + 40.0), x, y) {
                            hid = r.id;
                            break;
                        }
                        ry += 42.0;
                    }
                    if hid != st.hover {
                        st.hover = hid;
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if has_state() {
                    let delta = ((wparam.0 as u32 >> 16) as u16 as i16) as i32;
                    on_wheel(delta);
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
