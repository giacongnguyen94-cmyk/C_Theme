//! Port of `src/shell/sombras.cpp` (`sombras` namespace in `shell.h`).
//!
//! Per-window shadow windows, rendered by `sombra::Sombra` in
//! `c-theme-comum` (real on Windows). `Start` installs the WinEvent
//! hooks (`EVENT_SYSTEM_FOREGROUND`, minimize start/end, destroy/hide)
//! plus the `jogo::GanchoPosicao` location hook and enumerates the
//! existing windows; `Handle` creates/destroys/updates one shadow
//! per eligible top-level window, exactly like the C++.

use crate::log_line;
use c_theme_comum::sombra::Sombra;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HMODULE, HWND, LPARAM, RECT};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::Accessibility::{
    SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK, WINEVENTPROC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetPropW, GetWindowLongW, GetWindowRect, GetWindowTextLengthW,
    IsIconic, IsWindow, IsWindowVisible, IsZoomed, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOT, GA_ROOTOWNER,
    GWL_EXSTYLE, GWL_STYLE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_CAPTION, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_THICKFRAME,
};

static SHADOWS: OnceLock<crate::Shared<Mutex<HashMap<isize, Sombra>>>> = OnceLock::new();
static HOOKS: OnceLock<crate::Shared<Mutex<[HWINEVENTHOOK; 4]>>> = OnceLock::new();

fn shadows() -> &'static Mutex<HashMap<isize, Sombra>> {
    SHADOWS.get_or_init(|| crate::Shared(Mutex::new(HashMap::new())))
}

fn hooks() -> &'static Mutex<[HWINEVENTHOOK; 4]> {
    HOOKS.get_or_init(|| crate::Shared(Mutex::new([HWINEVENTHOOK::default(); 4])))
}

const EXCLUDED_CLASSES: [&str; 11] = [
    "Shell_TrayWnd",
    "ArquivosJanela",
    "AjustesJanela",
    "MonitorAtividadeJanela",
    "TerminalMacJanela",
    "CalculadoraJanela",
    "NotasJanela",
    "NotasRapidaJanela",
    "MacJanelaBarra",
    "ShellBloqueio",
    "ShellBoot",
];

/// `Eligible(h)` — whether `h` gets a shadow (`sombras.cpp:29-68`).
fn eligible(h: HWND) -> bool {
    unsafe {
        if !IsWindow(h).as_bool() {
            return false;
        }
        if GetAncestor(h, GA_ROOT) != h || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || IsZoomed(h).as_bool() {
            return false;
        }
        let prop = crate::wide("MacJanela");
        if crate::apps::is_shell_window(h) || GetPropW(h, PCWSTR::from_raw(prop.as_ptr())).0 != std::ptr::null_mut() {
            return false;
        }
        let st = GetWindowLongW(h, GWL_STYLE);
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if (ex as u32 & WS_EX_TOOLWINDOW.0) != 0 || (ex as u32 & WS_EX_LAYERED.0) != 0 || (ex as u32 & WS_EX_TRANSPARENT.0) != 0 {
            return false;
        }
        if (st as u32 & WS_THICKFRAME.0) == 0 && (st as u32 & WS_CAPTION.0) != WS_CAPTION.0 {
            return false;
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut std::ffi::c_void, std::mem::size_of::<u32>() as u32).is_ok() && cloaked != 0 {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        let cls = crate::from_wide(&buf[..n.max(0) as usize]);
        if crate::mesa::is_desk_class(&cls) {
            return false;
        }
        if crate::jogo::is_game_window(h) {
            return false;
        }
        if EXCLUDED_CLASSES.contains(&cls.as_str()) {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        r.right - r.left >= 200 && r.bottom - r.top >= 120
    }
}

/// `Active(h)` — whether `h` shares the foreground window's root
/// owner (`sombras.cpp:70`).
fn active(h: HWND) -> bool {
    unsafe {
        let f = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        !f.is_invalid() && GetAncestor(f, GA_ROOTOWNER) == GetAncestor(h, GA_ROOTOWNER)
    }
}

/// `Handle(h)` — create / update / destroy the shadow for `h`.
fn handle(h: HWND) {
    let mut map = shadows().lock().unwrap();
    if !eligible(h) {
        if let Some(mut s) = map.remove(&(h.0 as isize)) {
            s.destroy();
        }
        return;
    }
    let entry = map.entry(h.0 as isize).or_insert_with(Sombra::default);
    let created = entry.wnd == HWND::default();
    if created {
        let inst = crate::shell::INST.get().copied().unwrap_or_default().0;
        if !entry.create(h, inst, "ShellSombra") {
            map.remove(&(h.0 as isize));
            return;
        }
    }
    entry.tahoe = crate::liquid::on();
    entry.dark = crate::ui::dark();
    entry.update(active(h), None);
}

fn update_all() {
    let keys: Vec<isize> = shadows().lock().unwrap().keys().copied().collect();
    for k in keys {
        handle(HWND(k as *mut std::ffi::c_void));
    }
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    ev: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _tid: u32,
    _t: u32,
) {
    // OBJID_WINDOW == 0, CHILDID_SELF == 0.
    if obj != 0 || child != 0 || h.is_invalid() {
        return;
    }
    if ev == EVENT_SYSTEM_FOREGROUND {
        handle(h);
        update_all();
        return;
    }
    if ev == EVENT_OBJECT_DESTROY {
        let mut map = shadows().lock().unwrap();
        if let Some(mut s) = map.remove(&(h.0 as isize)) {
            s.destroy();
        }
        return;
    }
    unsafe {
        if GetAncestor(h, GA_ROOT) != h {
            return;
        }
    }
    handle(h);
}

unsafe extern "system" fn enum_cb(h: HWND, _l: LPARAM) -> BOOL {
    handle(h);
    BOOL(1)
}

/// `sombras::Start()` — start the per-window shadows.
///
/// Port of `Start` (`sombras.cpp:109-117`): honours the
/// `sombras_mac` setting, installs the three WinEvent hook ranges
/// plus the position hook, and enumerates the current windows.
pub fn start() {
    if crate::shell::setting("sombras_mac", "1") != "1" {
        return;
    }
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let cb: WINEVENTPROC = Some(on_event);
    let mut hk = hooks().lock().unwrap();
    unsafe {
        hk[0] = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, HMODULE::default(), cb, 0, 0, flags);
        hk[1] = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, HMODULE::default(), cb, 0, 0, flags);
        hk[2] = SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, HMODULE::default(), cb, 0, 0, flags);
    }
    drop(hk);
    crate::jogo::gancho_posicao(cb, flags);
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(0));
    }
    log_line("sombras: iniciado");
}

/// `sombras::Stop()` — stop the shadows.
pub fn stop() {
    let mut hk = hooks().lock().unwrap();
    for h in hk.iter_mut() {
        if h.0 != std::ptr::null_mut() {
            unsafe {
                let _ = UnhookWinEvent(*h);
            }
            *h = HWINEVENTHOOK::default();
        }
    }
    drop(hk);
    crate::jogo::soltar_posicao(Some(on_event));
    let mut map = shadows().lock().unwrap();
    for (_, mut s) in map.drain() {
        s.destroy();
    }
}
