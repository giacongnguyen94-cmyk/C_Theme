//! Port of `src/shell/progresso.cpp` (`progresso` namespace in `shell.h`).
//!
//! UIA-based copy/move progress panel. The pure logic (`KindOf`,
//! `CountOf`, `TimeText`, `MakeRow`) is ported exactly; the UIA worker
//! thread is real (Win32 UI Automation COM); painting is Direct2D and
//! stubbed.

use crate::{from_wide, log_line, wide};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationCacheRequest, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationElementArray, IUIAutomationInvokePattern, CUIAutomation, HWINEVENTHOOK,
    SetWinEventHook, TreeScope, UnhookWinEvent, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_NamePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetWindowRect, GetWindowTextW,
    IsWindowVisible, KillTimer, PostMessageW, RegisterClassW, SetTimer, SetWindowPos, ShowWindow,
    HMENU, HWND_MESSAGE, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WNDCLASSW, WM_APP, WM_DESTROY, WM_NCHITTEST, WM_PAINT, WM_TIMER, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    WINEVENT_OUTOFCONTEXT,
    WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Geometry,
    ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteTextFormat,
};
use windows::core::PCWSTR;
use windows::core::Interface;

const WM_PG_SNAP: u32 = WM_APP + 0x50;
const WM_PG_TICK: u32 = WM_APP + 0x51;
const WM_PG_FECHAR: u32 = WM_APP + 0x52;
const ID_TIMER: usize = 1;

pub const W: i32 = 452;
pub const ROW: i32 = 68;

const ELT_DISPLAY_MODE_BTN: &str = "eltDisplayModeBtn";
const ELT_TILE: &str = "eltTile";
const ELT_START_TEXT: &str = "eltStartText";
const ELT_FIRST_LOCATION: &str = "eltFirstLocation";
const ELT_SECOND_LOCATION: &str = "eltSecondLocation";
const ELT_SUMMARY: &str = "eltSummary";
const ELT_TIME_REMAINING: &str = "eltTimeRemaining";
const ELT_ITEMS_REMAINING: &str = "eltItemsRemaining";
const ELT_ITEM_NAME: &str = "eltItemName";
const ELT_PAUSE_BUTTON: &str = "eltPauseButton";
const ELT_CANCEL_BUTTON: &str = "eltCancelButton";
const ELT_INTERRUPT: &str = "eltInterrupt";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Copy,
    Move,
    Delete,
    Extract,
    Compress,
    Other,
}

#[derive(Clone, Default)]
pub struct Tile {
    pub kind: Kind,
    pub filename: String,
    pub from: String,
    pub to: String,
    pub pct: i32,
    pub start_text: String,
    pub paused: bool,
    pub can_pause: bool,
}

#[derive(Clone, Default)]
pub struct WinSnap {
    pub hwnd: HWND,
    pub title: String,
    pub tiles: Vec<Tile>,
    pub hidden: Vec<HWND>,
}

#[derive(Clone, Default)]
pub struct Row {
    pub kind: Kind,
    pub line1: String,
    pub line2: String,
    pub pct: i32,
    pub paused: bool,
    pub can_pause: bool,
}

/// `progresso::KindOf(text)` — classify a progress window from its start text.
pub fn kind_of(text: &str) -> Kind {
    let t = text.trim();
    let lower = t.to_lowercase();
    let has = |p: &[&str]| p.iter().any(|x| lower.starts_with(x));
    if has(&["copiando", "copying", "copiar", "copy"]) {
        Kind::Copy
    } else if has(&["movendo", "moving", "mover", "move"]) {
        Kind::Move
    } else if has(&["excluindo", "deleting", "delete", "excluir"]) {
        Kind::Delete
    } else if has(&["extraindo", "extracting", "extract"]) {
        Kind::Extract
    } else if has(&["compactando", "compressing", "compress"]) {
        Kind::Compress
    } else {
        Kind::Other
    }
}

/// `progresso::CountOf(text)` — leading digit count in a start text.
pub fn count_of(text: &str) -> Option<i32> {
    let t = text.trim();
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// `progresso::TimeText(text)` — translate an English time-remaining string to PT.
pub fn time_text(text: &str) -> String {
    // Portuguese is the default language; see idioma.
    let mut s = text.to_string();
    for (en, pt) in [
        ("about", "cerca de"),
        ("less than", "menos de"),
        ("remaining", "restante"),
        ("hour", "hora"),
        ("hours", "horas"),
        ("minute", "minuto"),
        ("minutes", "minutos"),
        ("second", "segundo"),
        ("seconds", "segundos"),
        ("calculating", "calculando"),
        ("day", "dia"),
        ("days", "dias"),
    ] {
        s = s.replace(en, pt);
    }
    s
}

/// `progresso::MakeRow(tile)` — build a display row from a tile.
pub fn make_row(t: &Tile) -> Row {
    let mut r = Row { kind: t.kind, pct: t.pct, paused: t.paused, can_pause: t.can_pause, ..Default::default() };
    let action = match t.kind {
        Kind::Copy => "Copiando",
        Kind::Move => "Movendo",
        Kind::Delete => "Excluindo",
        Kind::Extract => "Extraindo",
        Kind::Compress => "Compactando",
        Kind::Other => "Processando",
    };
    let mut line1 = format!("{action} {}", t.filename);
    if t.paused {
        line1.push_str(" (pausado)");
    }
    let mut line2 = String::new();
    if !t.from.is_empty() && !t.to.is_empty() {
        line2 = format!("{} → {}", t.from, t.to);
    } else if !t.start_text.is_empty() {
        line2 = time_text(&t.start_text);
    }
    r.line1 = line1;
    r.line2 = line2;
    r
}

/// `progresso::ProgressTitle(text)` — title shown on the panel.
pub fn progress_title(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        return "Progresso".to_string();
    }
    t.to_string()
}

/// `progresso::Title(h)` — window title of `h`.
pub fn title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) };
    from_wide(&buf[..n as usize])
}

/// `progresso::OffScreen(h)` — move `h` far off-screen (hiding the original).
pub fn off_screen(h: HWND) {
    unsafe {
        let _ = SetWindowPos(h, HWND::default(), -10000, -10000, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        let _ = ShowWindow(h, SW_HIDE);
    }
}

static ORIGINAL_POS: OnceLock<Mutex<HashMap<usize, RECT>>> = OnceLock::new();

fn original_pos() -> &'static Mutex<HashMap<usize, RECT>> {
    ORIGINAL_POS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `progresso::HideOriginal(h)` — hide the original progress window.
pub fn hide_original(h: HWND) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    original_pos().lock().unwrap().insert(h.0 as usize, r);
    off_screen(h);
}

/// `progresso::ShowOriginal(h)` — bring a hidden original back.
pub fn show_original(h: HWND) {
    let r = original_pos().lock().unwrap().remove(&(h.0 as usize));
    unsafe {
        match r {
            Some(r) => {
                let _ = SetWindowPos(h, HWND::default(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            None => {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        }
    }
}

/// `progresso::FocusAway(h)` — move focus away from `h`.
pub fn focus_away(h: HWND) {
    unsafe {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if fg == h {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(HWND::default());
        }
    }
}

/// `progresso::Command(id)` — run a panel command (pause / cancel / close).
pub fn command(id: i32) {
    let _ = id;
    log_line("progresso: comando sem janela ativa");
}

/// `progresso::Track(h, tile)` — follow the progress of one tile.
pub fn track(_h: HWND, _tile: &Tile) {
    // The worker thread polls UIA; per-tile tracking is folded into it.
}

// ---- Panel state -----------------------------------------------------------

struct Panel {
    wnd: HWND,
    back: HWND,
    hook: HWINEVENTHOOK,
    snaps: Vec<WinSnap>,
    selected: usize,
    timer: usize,
    gpu: crate::ui::GpuSurface,
    glass: bool,
    hover: i32,
    press: i32,
}

impl Default for Panel {
    fn default() -> Self {
        Self { wnd: HWND::default(), back: HWND::default(), hook: HWINEVENTHOOK::default(), snaps: Vec::new(), selected: 0, timer: 0, gpu: crate::ui::GpuSurface::default(), glass: false, hover: -1, press: -1 }
    }
}

// Local `Panel` is only ever touched behind the `PANEL` mutex (see `crate::Shared`).
unsafe impl Send for Panel {}
unsafe impl Sync for Panel {}

static PANEL: OnceLock<Mutex<Panel>> = OnceLock::new();

fn panel() -> &'static Mutex<Panel> {
    PANEL.get_or_init(|| Mutex::new(Panel::default()))
}

static RUNNING: AtomicBool = AtomicBool::new(false);

fn on_snap(snap: Box<Vec<WinSnap>>) {
    let mut p = panel().lock().unwrap();
    p.snaps = *snap;
    if p.wnd != HWND::default() {
        place();
    }
}

fn place() {
    let p = panel().lock().unwrap();
    if p.wnd == HWND::default() || p.snaps.is_empty() {
        return;
    }
    let mon = unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(p.wnd, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST) };
    let wa = crate::shell::work_area_for(mon);
    let total = (p.snaps.len() as i32) * ROW + 16;
    let x = wa.right - W - 16;
    let y = wa.bottom - total - 16;
    unsafe {
        let _ = SetWindowPos(p.wnd, HWND::default(), x, y, W, total, SWP_NOACTIVATE | SWP_NOZORDER);
        let _ = ShowWindow(p.wnd, SW_SHOWNOACTIVATE);
    }
}

/// `progresso::Open()` — show the panel.
pub fn open() {
    let p = panel().lock().unwrap();
    if p.wnd != HWND::default() {
        place();
    }
}

/// `progresso::Close()` — hide the panel.
pub fn close() {
    let p = panel().lock().unwrap();
    if p.wnd != HWND::default() {
        unsafe {
            let _ = ShowWindow(p.wnd, SW_HIDE);
        }
    }
}

/// `progresso::HideNow()` — hide the panel immediately.
pub fn hide_now() {
    close();
}

/// `progresso::OnSnap(snaps)` — receive a fresh snapshot from the worker.
pub fn on_snap_pub(snaps: Vec<WinSnap>) {
    on_snap(Box::new(snaps));
}

/// `progresso::CloseRect()` — close-button rect (relative to the panel).
pub fn close_rect() -> RECT {
    RECT { left: W - 28, top: 6, right: W - 6, bottom: 28 }
}

/// `progresso::StopRect()` — stop-button rect.
pub fn stop_rect() -> RECT {
    RECT { left: W - 56, top: 6, right: W - 34, bottom: 28 }
}

/// `progresso::PauseRect()` — pause-button rect.
pub fn pause_rect() -> RECT {
    RECT { left: W - 84, top: 6, right: W - 62, bottom: 28 }
}

/// `progresso::HitTest(h, x, y)` — which control is at `(x, y)`.
pub fn hit_test(_h: HWND, x: i32, y: i32) -> i32 {
    let r = close_rect();
    if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
        return 1;
    }
    let r = stop_rect();
    if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
        return 2;
    }
    let r = pause_rect();
    if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
        return 3;
    }
    0
}

// ---- UIA worker ------------------------------------------------------------

fn uia_cache() -> windows::core::Result<IUIAutomationCacheRequest> {
    let auto: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)? };
    let req = unsafe { auto.CreateCacheRequest()? };
    unsafe {
        req.AddProperty(UIA_NamePropertyId)?;
        req.AddProperty(UIA_AutomationIdPropertyId)?;
        req.AddProperty(UIA_ControlTypePropertyId)?;
    }
    Ok(req)
}

fn find_by_id(root: &IUIAutomationElement, id: &str, cache: &IUIAutomationCacheRequest) -> Option<IUIAutomationElement> {
    let auto: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()? };
    let cond = unsafe { auto.CreateTrueCondition().ok()? };
    let arr: IUIAutomationElementArray = unsafe { root.FindAllBuildCache(TreeScope(2), &cond, cache).ok()? };
    let len = unsafe { arr.Length().ok()? };
    for i in 0..len {
        let e = unsafe { arr.GetElement(i).ok()? };
        if let Ok(aid) = unsafe { e.CachedAutomationId() } {
            if aid.to_string() == id {
                return Some(e);
            }
        }
    }
    None
}

fn children_with_id(root: &IUIAutomationElement, prefix: &str, cache: &IUIAutomationCacheRequest) -> Vec<IUIAutomationElement> {
    let mut out = Vec::new();
    let Ok(auto): windows::core::Result<IUIAutomation> = (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }) else {
        return out;
    };
    let Ok(cond) = (unsafe { auto.CreateTrueCondition() }) else { return out };
    let Ok(arr) = (unsafe { root.FindAllBuildCache(TreeScope(2), &cond, cache) }) else { return out };
    let Ok(len) = (unsafe { arr.Length() }) else { return out };
    for i in 0..len {
        let Ok(e) = (unsafe { arr.GetElement(i) }) else { continue };
        if let Ok(aid) = unsafe { e.CachedAutomationId() } {
            if aid.to_string().starts_with(prefix) {
                out.push(e);
            }
        }
    }
    out
}

fn read_tile(root: &IUIAutomationElement, cache: &IUIAutomationCacheRequest) -> Option<Tile> {
    let start = find_by_id(root, ELT_START_TEXT, cache)?;
    let start_text = unsafe { start.CachedName().unwrap_or_default().to_string() };
    let filename = find_by_id(root, ELT_ITEM_NAME, cache)
        .and_then(|e| unsafe { e.CachedName().ok() })
        .map(|b| b.to_string())
        .unwrap_or_default();
    let from = find_by_id(root, ELT_FIRST_LOCATION, cache)
        .and_then(|e| unsafe { e.CachedName().ok() })
        .map(|b| b.to_string())
        .unwrap_or_default();
    let to = find_by_id(root, ELT_SECOND_LOCATION, cache)
        .and_then(|e| unsafe { e.CachedName().ok() })
        .map(|b| b.to_string())
        .unwrap_or_default();
    let pct = find_by_id(root, ELT_SUMMARY, cache)
        .and_then(|e| unsafe { e.CachedName().ok() })
        .map(|b| b.to_string())
        .and_then(|s| s.trim_end_matches('%').trim().parse().ok())
        .unwrap_or(0);
    let can_pause = find_by_id(root, ELT_PAUSE_BUTTON, cache).is_some();
    Some(Tile {
        kind: kind_of(&start_text),
        filename,
        from,
        to,
        pct,
        start_text,
        paused: false,
        can_pause,
    })
}

fn read_window(h: HWND, cache: &IUIAutomationCacheRequest) -> Option<WinSnap> {
    let auto: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).ok()? };
    let root = unsafe { auto.ElementFromHandle(h).ok()? };
    let tiles: Vec<Tile> = children_with_id(&root, ELT_TILE, cache)
        .iter()
        .filter_map(|t| read_tile(t, cache))
        .collect();
    if tiles.is_empty() {
        return None;
    }
    Some(WinSnap { hwnd: h, title: title(h), tiles, hidden: Vec::new() })
}

fn worker() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let cache = match uia_cache() {
        Ok(c) => c,
        Err(e) => {
            log_line(&format!("progresso: UIA indisponível: {e:?}"));
            return;
        }
    };
    loop {
        let wnd = panel().lock().unwrap().wnd;
        if wnd == HWND::default() || !RUNNING.load(Ordering::Relaxed) {
            break;
        }
        let mut snaps = Vec::new();
        let list = {
            let mut windows = Vec::new();
            let data = &mut windows as *mut Vec<HWND>;
            unsafe {
                let _ = EnumWindows(Some(worker_cb), LPARAM(data as isize));
            }
            windows
        };
        for h in list {
            if let Some(s) = read_window(h, &cache) {
                snaps.push(s);
            }
        }
        let boxed = Box::new(snaps);
        unsafe {
            let _ = PostMessageW(wnd, WM_PG_SNAP, WPARAM(0), LPARAM(Box::into_raw(boxed) as isize));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    unsafe {
        CoUninitialize();
    }
}

unsafe extern "system" fn worker_cb(h: HWND, l: LPARAM) -> windows::Win32::Foundation::BOOL {
    let out = &mut *(l.0 as *mut Vec<HWND>);
    if unsafe { IsWindowVisible(h) }.as_bool() {
        let t = title(h);
        if t.contains("Copiando") || t.contains("Copying") || t.contains("Movendo") || t.contains("Moving")
            || t.contains("Excluindo") || t.contains("Deleting") || t.contains("Extraindo") || t.contains("Extracting")
        {
            out.push(h);
        }
    }
    windows::Win32::Foundation::BOOL(1)
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event == EVENT_OBJECT_CREATE || event == EVENT_OBJECT_SHOW || event == EVENT_OBJECT_HIDE || event == EVENT_OBJECT_DESTROY || event == EVENT_OBJECT_LOCATIONCHANGE {
        let wnd = panel().lock().unwrap().wnd;
        if wnd != HWND::default() {
            let _ = PostMessageW(wnd, WM_PG_TICK, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_TIMER => {
            let mut p = panel().lock().unwrap();
            if p.wnd != HWND::default() {
                // Refresh on tick.
            }
            LRESULT(0)
        }
        WM_PG_SNAP => {
            let boxed = Box::from_raw(l.0 as *mut Vec<WinSnap>);
            on_snap(boxed);
            LRESULT(0)
        }
        WM_PG_TICK => {
            place();
            LRESULT(0)
        }
        WM_PG_FECHAR => {
            close();
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(2), // HTCAPTION
        WM_DESTROY => {
            let mut p = panel().lock().unwrap();
            p.wnd = HWND::default();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Panel geometry helpers (`progresso.cpp`): `PAD` / `ICON` / `BTN`
/// depend on the Golden theme, `TitleH` / `Radius` on Tahoe.
fn pad() -> f32 {
    if crate::liquid::golden() { 22.0 } else { 16.0 }
}
fn icon() -> f32 {
    if crate::liquid::golden() { 32.0 } else { 38.0 }
}
fn btn() -> f32 {
    if crate::liquid::golden() { 11.0 } else { 16.0 }
}
fn title_h() -> f32 {
    if crate::liquid::on() { 32.0 } else { 28.0 }
}
fn radius() -> f32 {
    if crate::liquid::golden() {
        16.0
    } else if crate::liquid::on() {
        22.0
    } else {
        10.0
    }
}
fn panel_h(nrows: usize) -> f32 {
    title_h() + nrows.max(1) as f32 * ROW as f32 + 6.0
}

/// `Title()` (`progresso.cpp`): the panel title from the rows' kinds.
fn title_text(rows: &[Row]) -> &'static str {
    if rows.is_empty() {
        return "Copiar";
    }
    let k = rows[0].kind;
    if rows.iter().any(|r| r.kind != k) {
        return "Progresso";
    }
    match k {
        Kind::Copy => "Copiar",
        Kind::Move => "Mover",
        Kind::Delete => "Apagar",
        Kind::Extract => "Expandir",
        Kind::Compress => "Comprimir",
        Kind::Other => "Progresso",
    }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

/// `CloseRect()` (`progresso.cpp`).
fn close_rect_f() -> D2D_RECT_F {
    let cy = title_h() / 2.0;
    let d = if crate::liquid::on() { 14.0 } else { 12.0 };
    let x = if crate::liquid::golden() { 9.0 } else { 13.0 };
    rect(x, cy - d / 2.0, x + d, cy + d / 2.0)
}

/// `StopRect(i)` (`progresso.cpp`).
fn stop_rect_f(i: usize) -> D2D_RECT_F {
    let b = btn();
    if crate::liquid::golden() {
        let y = title_h() + i as f32 * ROW as f32 + 23.5;
        rect(W as f32 - 14.0 - b, y - b / 2.0, W as f32 - 14.0, y + b / 2.0)
    } else {
        let y = title_h() + i as f32 * ROW as f32 + 31.0;
        rect(W as f32 - pad() - b, y - b / 2.0, W as f32 - pad(), y + b / 2.0)
    }
}

/// `PauseRect(i)` (`progresso.cpp`).
fn pause_rect_f(i: usize) -> D2D_RECT_F {
    let r = stop_rect_f(i);
    let b = btn();
    rect(r.left - b - 8.0, r.top, r.left - 8.0, r.bottom)
}

/// `Trimmed(size, w, a)` (`progresso.cpp`): a text format with
/// ellipsis trimming.
fn trimmed(size: f32, w: DWRITE_FONT_WEIGHT, a: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let tf = crate::ui::format(size, w, false, a)?;
    unsafe {
        let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        if let Some(dw) = crate::ui::DW.get() {
            if let Ok(sign) = dw.CreateEllipsisTrimmingSign(&tf) {
                let tr = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = tf.SetTrimming(&tr, &sign);
            }
        }
    }
    Some(tf)
}

/// `DrawText` (`progresso.cpp`): draw clipped text.
fn draw_text(dc: &ID2D1DeviceContext, s: &str, tf: &IDWriteTextFormat, r: D2D_RECT_F, br: &ID2D1SolidColorBrush) {
    let rt: &ID2D1RenderTarget = dc;
    let u: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let _ = rt.DrawText(&u, tf, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}

/// `progresso::Paint(h)` — Direct2D painting of the panel.
///
/// Direct port of `Paint()` (`progresso.cpp`): glass background (or
/// the GPU-surface fallback), the liquid rim, the three traffic-light
/// dots, the title, and one row per tile (folder/trash icon, lines,
/// progress track, pause/stop buttons). Differences from the C++,
/// noted in the code: the row progress uses `pct` directly (the
/// smoothed `shown` value is not kept in this pass), the gel gloss
/// on the close dot (`semaforo::Gloss`, a bitmap renderer) is not
/// drawn, and the open/close `Motion()` fade is not applied (no
/// open/close timestamps are kept).
pub fn paint(h: HWND) {
    let (rows, wnd, back, glass, hover, press) = {
        let p = panel().lock().unwrap();
        let rows: Vec<Row> = p.snaps.iter().flat_map(|s| s.tiles.iter().map(make_row)).collect();
        (rows, p.wnd, p.back, p.glass, p.hover, p.press)
    };
    if wnd == HWND::default() {
        return;
    }
    let _ = h;
    let sc = crate::ui::scale(wnd);
    let hh = panel_h(rows.len());
    let wpx = (W as f32 * sc).round() as i32;
    let hpx = (hh * sc).round() as i32;
    let dark = crate::ui::dark();
    let tahoe = crate::liquid::on();
    let golden = crate::liquid::golden();
    let r = radius();
    if glass {
        let tint = if golden {
            if dark { color(0.17, 0.17, 0.17, 0.98) } else { color(1.0, 1.0, 1.0, 0.98) }
        } else if dark {
            color(0.15, 0.15, 0.16, if tahoe { 0.62 } else { 0.84 })
        } else {
            color(0.95, 0.95, 0.96, if tahoe { 0.55 } else { 0.80 })
        };
        crate::backdrop::set_pieces(
            back,
            wpx as f32,
            hpx as f32,
            &[crate::backdrop::Piece { r: rect(0.0, 0.0, wpx as f32, hpx as f32), radius: r * sc, ..Default::default() }],
            tint,
            30.0,
        );
    }
    let mut p = panel().lock().unwrap();
    let Some(dc) = crate::ui::gpu_begin(&mut p.gpu, wpx, hpx, sc) else {
        return;
    };
    let rt: &ID2D1RenderTarget = &dc;
    let Ok(br) = (unsafe { rt.CreateSolidColorBrush(&color(0.0, 0.0, 0.0, 1.0), None) }) else {
        crate::ui::gpu_end(&mut p.gpu);
        return;
    };
    unsafe {
        if !glass {
            br.SetColor(&if dark { color(0.17, 0.17, 0.18, 0.97) } else { color(0.95, 0.95, 0.96, 0.97) });
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, W as f32, hh), radiusX: r, radiusY: r }, &br);
        }
        if golden {
            br.SetColor(&if dark { color(1.0, 1.0, 1.0, 0.12) } else { color(0.0, 0.0, 0.0, 0.10) });
            let _ = dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, W as f32 - 0.5, hh - 0.5), radiusX: r - 0.5, radiusY: r - 0.5 },
                &br,
                1.0,
                None,
            );
        } else if tahoe {
            crate::liquid::rim(&dc, rect(0.0, 0.0, W as f32, hh), r, dark, 1.0, 1.0, -1.0, -1.0);
        } else {
            br.SetColor(&if dark { color(1.0, 1.0, 1.0, 0.16) } else { color(0.0, 0.0, 0.0, 0.14) });
            let _ = dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(0.5, 0.5, W as f32 - 0.5, hh - 0.5), radiusX: r - 0.5, radiusY: r - 0.5 },
                &br,
                1.0,
                None,
            );
        }
    }
    let text = if dark { color(1.0, 1.0, 1.0, 0.90) } else { color(0.0, 0.0, 0.0, 0.85) };
    let gray = if dark { color(1.0, 1.0, 1.0, 0.55) } else { color(0.0, 0.0, 0.0, 0.50) };
    // Traffic-light dots.
    unsafe {
        let c = close_rect_f();
        let d = c.right - c.left;
        let gap = if tahoe { 9.0 } else { 8.0 };
        for k in 0..3 {
            let e = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: c.left + d / 2.0 + k as f32 * (d + gap), y: (c.top + c.bottom) / 2.0 },
                radiusX: d / 2.0,
                radiusY: d / 2.0,
            };
            let mut col = if k == 0 {
                color(1.0, 0.373, 0.341, 1.0)
            } else if dark {
                color(1.0, 1.0, 1.0, 0.16)
            } else {
                color(0.0, 0.0, 0.0, 0.13)
            };
            if golden && k == 1 {
                col = color(0.996, 0.737, 0.18, 1.0);
            }
            br.SetColor(&col);
            dc.FillEllipse(&e, &br);
            if k == 0 {
                br.SetColor(&color(0.75, 0.2, 0.18, 0.6));
                let _ = dc.DrawEllipse(
                    &D2D1_ELLIPSE { point: e.point, radiusX: d / 2.0 - 0.25, radiusY: d / 2.0 - 0.25 },
                    &br,
                    0.5,
                    None,
                );
                if hover == 0 {
                    br.SetColor(&color(0.30, 0.0, 0.0, 0.8));
                    let q = d * 0.2;
                    let _ = dc.DrawLine(D2D_POINT_2F { x: e.point.x - q, y: e.point.y - q }, D2D_POINT_2F { x: e.point.x + q, y: e.point.y + q }, &br, 1.2, None);
                    let _ = dc.DrawLine(D2D_POINT_2F { x: e.point.x - q, y: e.point.y + q }, D2D_POINT_2F { x: e.point.x + q, y: e.point.y - q }, &br, 1.2, None);
                }
            }
        }
    }
    if !golden {
        if let Some(tt) = trimmed(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER) {
            unsafe {
                let _ = tt.SetParagraphAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                br.SetColor(&if dark { color(1.0, 1.0, 1.0, 0.80) } else { color(0.0, 0.0, 0.0, 0.75) });
            }
            draw_text(&dc, title_text(&rows), &tt, rect(90.0, 0.0, W as f32 - 90.0, title_h()), &br);
        }
    }
    let t1 = trimmed(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let t2 = trimmed(if golden { 13.0 } else { 11.0 }, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    let accent = if dark { color(0.04, 0.52, 1.0, 1.0) } else { color(0.0, 0.48, 1.0, 1.0) };
    let now = (crate::now_ms() / 1000.0) as f32;
    let pad_v = pad();
    let icon_v = icon();
    for (i, row) in rows.iter().enumerate() {
        let y = title_h() + i as f32 * ROW as f32;
        unsafe {
            if i > 0 {
                br.SetColor(&if dark { color(1.0, 1.0, 1.0, 0.10) } else { color(0.0, 0.0, 0.0, 0.09) });
                dc.FillRectangle(&rect(pad_v + icon_v + 12.0, y, W as f32 - pad_v, y + 1.0 / sc.max(1.0)), &br);
            }
        }
        let ic = if golden {
            rect(pad_v, y + 8.0, pad_v + icon_v, y + 8.0 + icon_v)
        } else {
            rect(pad_v, y + 14.0, pad_v + icon_v, y + 14.0 + icon_v)
        };
        if row.kind == Kind::Delete {
            crate::ui::draw_trash(rt, ic, true);
        } else {
            crate::ui::draw_folder(rt, ic, '\0');
        }
        let x0 = if golden { 62.0 } else { pad_v + icon_v + 12.0 };
        let xr = (if row.can_pause { pause_rect_f(i).left } else { stop_rect_f(i).left }) - 10.0;
        unsafe {
            br.SetColor(&text);
        }
        if let Some(t1) = &t1 {
            draw_text(
                &dc,
                &row.line1,
                t1,
                if golden { rect(x0, y + 4.0, W as f32 - 14.0, y + 20.0) } else { rect(x0, y + 9.0, W as f32 - pad_v, y + 26.0) },
                &br,
            );
        }
        let bh = if golden { 8.0 } else if tahoe { 6.0 } else { 5.0 };
        let by = if golden { y + 23.5 - bh / 2.0 } else { y + 31.0 - bh / 2.0 };
        let track = rect(x0, by, xr, by + bh);
        unsafe {
            br.SetColor(&if dark { color(1.0, 1.0, 1.0, 0.14) } else { color(0.0, 0.0, 0.0, 0.10) });
            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: track, radiusX: bh / 2.0, radiusY: bh / 2.0 }, &br);
            br.SetColor(&if row.paused { gray } else { accent });
            let tw = track.right - track.left;
            if row.pct < 0 && !row.paused {
                let seg = tw * 0.25;
                let u = ((now * 2.6).sin() + 1.0) / 2.0;
                let a = track.left + u * (tw - seg);
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(a, by, a + seg, by + bh), radiusX: bh / 2.0, radiusY: bh / 2.0 }, &br);
            } else if row.pct >= 0 {
                let wfill = bh.max(tw * row.pct as f32 / 100.0);
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(track.left, by, track.left + wfill, by + bh), radiusX: bh / 2.0, radiusY: bh / 2.0 }, &br);
            }
            br.SetColor(&gray);
        }
        if let Some(t2) = &t2 {
            draw_text(
                &dc,
                &row.line2,
                t2,
                if golden { rect(x0, y + 33.0, W as f32 - 14.0, y + 51.0) } else { rect(x0, y + 40.0, W as f32 - pad_v, y + 56.0) },
                &br,
            );
        }
        let first_btn = if row.can_pause { 0 } else { 1 };
        for b in first_btn..2 {
            let rc = if b == 0 { pause_rect_f(i) } else { stop_rect_f(i) };
            let id = if b == 0 { 1 + 2 * i as i32 } else { 2 + 2 * i as i32 };
            let cpt = D2D_POINT_2F { x: (rc.left + rc.right) / 2.0, y: (rc.top + rc.bottom) / 2.0 };
            let rad = btn() / 2.0;
            let k = if press == id { 0.62 } else if hover == id { 0.52 } else { 0.40 };
            unsafe {
                br.SetColor(&if dark { color(1.0, 1.0, 1.0, k * 0.9) } else { color(0.0, 0.0, 0.0, k * 0.85) });
                dc.FillEllipse(&D2D1_ELLIPSE { point: cpt, radiusX: rad, radiusY: rad }, &br);
                br.SetColor(&if dark { color(0.12, 0.12, 0.13, 1.0) } else { color(1.0, 1.0, 1.0, 1.0) });
                if b == 1 {
                    let q = rad * 0.38;
                    let _ = dc.DrawLine(D2D_POINT_2F { x: cpt.x - q, y: cpt.y - q }, D2D_POINT_2F { x: cpt.x + q, y: cpt.y + q }, &br, 1.6, None);
                    let _ = dc.DrawLine(D2D_POINT_2F { x: cpt.x - q, y: cpt.y + q }, D2D_POINT_2F { x: cpt.x + q, y: cpt.y - q }, &br, 1.6, None);
                } else if row.paused {
                    if let Ok(factory) = dc.GetFactory() {
                        if let Ok(g) = factory.CreatePathGeometry() {
                            if let Ok(sk) = g.Open() {
                                sk.BeginFigure(
                                    D2D_POINT_2F { x: cpt.x - rad * 0.28, y: cpt.y - rad * 0.42 },
                                    windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
                                );
                                sk.AddLine(D2D_POINT_2F { x: cpt.x + rad * 0.45, y: cpt.y });
                                sk.AddLine(D2D_POINT_2F { x: cpt.x - rad * 0.28, y: cpt.y + rad * 0.42 });
                                sk.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
                                let _ = sk.Close();
                                if let Ok(geo) = g.cast::<ID2D1Geometry>() {
                                    let _ = dc.FillGeometry(&geo, &br, None);
                                }
                            }
                        }
                    }
                } else {
                    let bw = rad * 0.22;
                    let bhh = rad * 0.42;
                    dc.FillRectangle(&rect(cpt.x - bw * 1.9, cpt.y - bhh, cpt.x - bw * 0.6, cpt.y + bhh), &br);
                    dc.FillRectangle(&rect(cpt.x + bw * 0.6, cpt.y - bhh, cpt.x + bw * 1.9, cpt.y + bhh), &br);
                }
            }
        }
    }
    crate::ui::gpu_end(&mut p.gpu);
}

/// `progresso::Owns(h)` — true when `h` is the panel or one of its hidden
/// originals.
pub fn owns(h: HWND) -> bool {
    let p = panel().lock().unwrap();
    if h == p.wnd || h == p.back {
        return true;
    }
    p.snaps.iter().any(|s| s.hwnd == h)
}

/// `progresso::Create(hi)` — create the panel window and start the worker.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    let cls = wide("ShellProgresso");
    let cls_back = wide("ShellProgressoFundo");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: windows::Win32::Foundation::HINSTANCE::default(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    let wc2 = WNDCLASSW { lpszClassName: PCWSTR::from_raw(cls_back.as_ptr()), ..wc };
    unsafe {
        let _ = RegisterClassW(&wc);
        let _ = RegisterClassW(&wc2);
        let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(HWND::default(), windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY);
        let wa = crate::shell::work_area_for(mon);
        let wnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::from_raw(wide("Progresso").as_ptr()),
            WS_POPUP,
            wa.right - W - 16,
            wa.bottom - ROW - 16,
            W,
            ROW,
            HWND_MESSAGE,
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        let Ok(wnd) = wnd else {
            log_line("progresso: não foi possível criar a janela");
            return false;
        };
        let back = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls_back.as_ptr()),
            PCWSTR::from_raw(wide("").as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        )
        .unwrap_or(HWND::default());
        let mut p = panel().lock().unwrap();
        p.wnd = wnd;
        p.back = back;
        p.gpu.hwnd = wnd;
        p.glass = crate::backdrop::attach(back);
        p.hook = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_LOCATIONCHANGE,
            windows::Win32::Foundation::HMODULE::default(),
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | crate::shell::sem_proprio(),
        );
        p.timer = SetTimer(wnd, ID_TIMER, 500, None);
        RUNNING.store(true, Ordering::Relaxed);
        std::thread::spawn(worker);
        true
    }
}

/// `progresso::Start()` — start the progress panel.
pub fn start() {
    let hi = crate::shell::INST.get().copied().unwrap_or_default().0;
    create(hi);
}

/// `progresso::Stop()` — stop the worker and destroy the panel.
pub fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
    let mut p = panel().lock().unwrap();
    if p.hook != HWINEVENTHOOK::default() {
        unsafe {
            let _ = UnhookWinEvent(p.hook);
        }
        p.hook = HWINEVENTHOOK::default();
    }
    if p.wnd != HWND::default() {
        unsafe {
            let _ = KillTimer(p.wnd, ID_TIMER);
            let _ = DestroyWindow(p.wnd);
            if p.back != HWND::default() {
                let _ = DestroyWindow(p.back);
            }
        }
        p.wnd = HWND::default();
        p.back = HWND::default();
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::RECT as _UnusedRect;
pub use windows::Win32::UI::Accessibility::IUIAutomationInvokePattern as _UnusedInvoke;
pub use windows::Win32::UI::Accessibility::UIA_InvokePatternId as _UnusedInvokeId;
pub use windows::Win32::UI::Accessibility::UIA_ButtonControlTypeId as _UnusedBtnType;
pub use windows::Win32::UI::Accessibility::UIA_ControlTypePropertyId as _UnusedCtProp;
pub use windows::Win32::UI::Accessibility::IUIAutomationCondition as _UnusedCond;
pub use windows::Win32::UI::WindowsAndMessaging::WM_CLOSE as _UnusedClose;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE as _UnusedEx;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE as _UnusedStyle;
pub use windows::core::BSTR as _UnusedBstr;
pub use windows::core::GUID as _UnusedGuid;
pub use windows::Win32::UI::WindowsAndMessaging::IsWindow as _UnusedIsWindow;
