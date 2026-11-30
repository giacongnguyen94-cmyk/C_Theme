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
use windows::core::PCWSTR;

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
    let mut r = Row { pct: t.pct, paused: t.paused, can_pause: t.can_pause, ..Default::default() };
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
}

impl Default for Panel {
    fn default() -> Self {
        Self { wnd: HWND::default(), back: HWND::default(), hook: HWINEVENTHOOK::default(), snaps: Vec::new(), selected: 0, timer: 0 }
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

/// `progresso::Paint(h)` — Direct2D painting of the panel (stub).
pub fn paint(_h: HWND) {
    unimplemented!("Direct2D: progresso::Paint")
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
