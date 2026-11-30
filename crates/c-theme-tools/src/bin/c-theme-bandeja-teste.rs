#![windows_subsystem = "windows"]

//! `bandeja_teste` — test system-tray host ("bandeja" = tray).
//!
//! Original: `src/tools/bandeja_teste.cpp` (278 lines).
//!
//! Registers its own `Shell_TrayWnd` / `TrayNotifyWnd` classes and
//! creates a hidden tray window in place of Explorer's, so apps that
//! call `Shell_NotifyIcon` register their icons with *this* process
//! instead. `WM_COPYDATA` (`dwData == 1`) carries the 32-bit
//! `NOTIFYICONDATA` payload, which is tracked, drawn on a small
//! always-on-top bar at the top-right of the work area, and forwarded
//! to the real Explorer tray. Clicks on the bar are re-sent to the
//! owning app as the tray notification the app registered for.
//! A log is written next to the exe (`bandeja.log`, UTF-8 with BOM,
//! like the C++ `"w, ccs=UTF-8"` open).
//!
//! Real Win32 implementation using the `windows` crate; it maps
//! directly from the C++ `TrayProc` / `BarProc` / `wWinMain`.

use std::fs::File;
use std::io::Write;
use std::sync::{Mutex, OnceLock};

use c_theme_tools::{exe_dir, from_wide, get_x_lparam, wide};
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect, HGDIOBJ,
    PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TRACKMOUSEEVENT, TME_LEAVE, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETFOCUS, NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const ICON: i32 = 16;
const CELL: i32 = 28;
const BAR_H: i32 = 26;

/// `NotifyIconData32` (`bandeja_teste.cpp`): the 32-bit
/// `NOTIFYICONDATA` layout apps send over `WM_COPYDATA`, packed to
/// 4 bytes. The 64-bit `NOTIFYICONDATAW` from the `windows` crate
/// has a different layout, so the custom struct is kept.
#[repr(C, packed(4))]
#[derive(Clone, Copy)]
struct NotifyIconData32 {
    cb_size: u32,
    h_wnd: u32,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: u32,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: GUID,
    h_balloon_icon: u32,
}

impl Default for NotifyIconData32 {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[derive(Clone)]
struct Icon {
    hwnd: HWND,
    uid: u32,
    guid: GUID,
    callback: u32,
    version: u32,
    icon: Option<HICON>,
    tip: String,
    hidden: bool,
}

struct State {
    icons: Vec<Icon>,
    tray: HWND,
    bar: HWND,
    taskbar_created: u32,
    hover: i32,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

// The window procedures run only on the main thread (the thread
// that creates the windows and pumps the message loop), so sharing
// the state through a `static` is sound even though `HWND`/`HICON`
// are raw pointers.
unsafe impl Send for State {}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            icons: Vec::new(),
            tray: HWND::default(),
            bar: HWND::default(),
            taskbar_created: 0,
            hover: -1,
        })
    })
}

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

fn log_file() -> &'static Mutex<Option<File>> {
    LOG.get_or_init(|| Mutex::new(None))
}

fn log(msg: &str) {
    if let Ok(mut guard) = log_file().lock() {
        if let Some(f) = guard.as_mut() {
            let _ = writeln!(f, "{}", msg);
            let _ = f.flush();
        }
    }
}

fn find_icon_locked(s: &State, n: &NotifyIconData32) -> Option<usize> {
    let guid = n.guid_item;
    for (i, c) in s.icons.iter().enumerate() {
        if n.u_flags & NIF_GUID.0 != 0 && c.guid == guid && guid != GUID::zeroed() {
            return Some(i);
        }
        if c.hwnd == HWND(n.h_wnd as *mut std::ffi::c_void) && c.uid == n.u_id {
            return Some(i);
        }
    }
    None
}

fn apply(c: &mut Icon, n: &NotifyIconData32) {
    if n.u_flags & NIF_MESSAGE.0 != 0 {
        c.callback = n.u_callback_message;
    }
    if n.u_flags & NIF_ICON.0 != 0 {
        if let Some(old) = c.icon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        c.icon = if n.h_icon != 0 {
            unsafe { CopyIcon(HICON(n.h_icon as *mut std::ffi::c_void)).ok() }
        } else {
            None
        };
    }
    if n.u_flags & NIF_TIP.0 != 0 {
        let tip = n.sz_tip;
        c.tip = from_wide(&tip);
    }
    if n.u_flags & NIF_STATE.0 != 0 && n.dw_state_mask & NIS_HIDDEN.0 != 0 {
        c.hidden = n.dw_state & NIS_HIDDEN.0 != 0;
    }
    if n.u_flags & NIF_GUID.0 != 0 {
        c.guid = n.guid_item;
    }
}

fn visible_locked(s: &State) -> Vec<usize> {
    s.icons
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.hidden && c.icon.is_some())
        .map(|(i, _)| i)
        .collect()
}

fn layout_bar_locked(s: &mut State) {
    if s.bar.is_invalid() {
        return;
    }
    let n = visible_locked(s).len().max(1);
    let w = n as i32 * CELL + 16;
    unsafe {
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut RECT as *mut std::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        );
        let _ = SetWindowPos(
            s.bar,
            HWND_TOPMOST,
            wa.right - w - 8,
            wa.top + 6,
            w,
            BAR_H,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = InvalidateRect(s.bar, None, true);
    }
}

fn layout_bar() {
    if let Ok(mut s) = state().lock() {
        layout_bar_locked(&mut s);
    }
}

/// `OnNotify` (`bandeja_teste.cpp`).
fn on_notify(msg: u32, n: &NotifyIconData32) -> bool {
    let mut s = state().lock().unwrap();
    let found = find_icon_locked(&s, n);
    if msg == NIM_ADD.0 {
        if let Some(idx) = found {
            apply(&mut s.icons[idx], n);
        } else {
            let mut c = Icon {
                hwnd: HWND(n.h_wnd as *mut std::ffi::c_void),
                uid: n.u_id,
                guid: GUID::zeroed(),
                callback: 0,
                version: 0,
                icon: None,
                tip: String::new(),
                hidden: false,
            };
            apply(&mut c, n);
            let tip = c.tip.clone();
            s.icons.push(c);
            log(&format!("+ {} (hwnd {:08X} id {})", tip, n.h_wnd, n.u_id));
        }
    } else if msg == NIM_MODIFY.0 {
        let Some(idx) = found else { return false };
        apply(&mut s.icons[idx], n);
    } else if msg == NIM_DELETE.0 {
        let Some(idx) = found else { return false };
        let tip = s.icons[idx].tip.clone();
        log(&format!("- {}", tip));
        if let Some(ic) = s.icons[idx].icon.take() {
            unsafe {
                let _ = DestroyIcon(ic);
            }
        }
        s.icons.remove(idx);
    } else if msg == NIM_SETVERSION.0 {
        let Some(idx) = found else { return false };
        s.icons[idx].version = n.u_version;
    } else if msg == NIM_SETFOCUS.0 {
        // Nothing to do, but the message is handled.
    } else {
        return false;
    }
    layout_bar_locked(&mut s);
    true
}

/// `ExplorerTray` (`bandeja_teste.cpp`): the first `Shell_TrayWnd`
/// that is not our own.
fn explorer_tray() -> Option<HWND> {
    let tray = state().lock().ok()?.tray;
    unsafe {
        let mut h = HWND::default();
        loop {
            match FindWindowExW(None, h, w!("Shell_TrayWnd"), None) {
                Ok(found) => {
                    if found != tray {
                        return Some(found);
                    }
                    h = found;
                }
                Err(_) => return None,
            }
        }
    }
}

/// `Forward` (`bandeja_teste.cpp`).
fn forward(msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match explorer_tray() {
            Some(ex) => SendMessageW(ex, msg, wparam, lparam),
            None => LRESULT(0),
        }
    }
}

/// `SendIcon` (`bandeja_teste.cpp`).
fn send_icon(c: &Icon, ev: u32, pt: POINT) {
    let (w, l) = if c.version >= 4 {
        (
            WPARAM((((pt.y as u32 & 0xFFFF) << 16) | (pt.x as u32 & 0xFFFF)) as usize),
            LPARAM((((c.uid & 0xFFFF) << 16) | (ev & 0xFFFF)) as isize),
        )
    } else {
        (WPARAM(c.uid as usize), LPARAM(ev as isize))
    };
    unsafe {
        let _ = SendNotifyMessageW(c.hwnd, c.callback, w, l);
    }
}

/// `HitBar` (`bandeja_teste.cpp`): icon index under x, or `None`.
fn hit_bar(x: i32) -> Option<usize> {
    let vis = state().lock().ok()?.icons.iter().enumerate().filter(|(_, c)| !c.hidden && c.icon.is_some()).map(|(i, _)| i).collect::<Vec<_>>();
    if x < 8 {
        return None;
    }
    let k = (x - 8) / CELL;
    if k >= 0 && (k as usize) < vis.len() {
        Some(vis[k as usize])
    } else {
        None
    }
}

extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_COPYDATA && lparam.0 != 0 {
            let cd = &*(lparam.0 as *const COPYDATASTRUCT);
            // `dwData == 1` and at least `sizeof(DWORD) * 2 +
            // offsetof(NotifyIconData32, szTip)` (8 + 24) bytes.
            if cd.dwData == 1 && cd.cbData >= 8 + 24 {
                let base = cd.lpData as *const u8;
                let dw_message = u32::from_ne_bytes([
                    *base.add(4),
                    *base.add(5),
                    *base.add(6),
                    *base.add(7),
                ]);
                let mut n = NotifyIconData32::default();
                let want =
                    std::mem::size_of::<NotifyIconData32>().min(cd.cbData as usize - 8);
                std::ptr::copy_nonoverlapping(
                    base.add(8),
                    &mut n as *mut NotifyIconData32 as *mut u8,
                    want,
                );
                let ours = on_notify(dw_message, &n);
                let theirs = forward(msg, wparam, lparam);
                return LRESULT((ours || theirs.0 != 0) as isize);
            }
            return forward(msg, wparam, lparam);
        }
        if msg == WM_WINDOWPOSCHANGED && lparam.0 != 0 {
            let wp = &*(lparam.0 as *const WINDOWPOS);
            if wp.flags.contains(SWP_SHOWWINDOW) {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        if msg >= WM_USER || msg == WM_COMMAND || msg == WM_ACTIVATEAPP {
            return forward(msg, wparam, lparam);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn paint_bar(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let bg = CreateSolidBrush(COLORREF(0x002A2828));
        FillRect(dc, &rc, bg);
        let _ = DeleteObject(HGDIOBJ(bg.0));
        let (icons, hover) = {
            let s = state().lock().unwrap();
            (s.icons.clone(), s.hover)
        };
        let vis: Vec<usize> = icons
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.hidden && c.icon.is_some())
            .map(|(i, _)| i)
            .collect();
        for (k, &vi) in vis.iter().enumerate() {
            let x = 8 + k as i32 * CELL;
            if vi as i32 == hover {
                let hb = CreateSolidBrush(COLORREF(0x004A4646));
                let r = RECT {
                    left: x + 1,
                    top: 2,
                    right: x + CELL - 1,
                    bottom: BAR_H - 2,
                };
                FillRect(dc, &r, hb);
                let _ = DeleteObject(HGDIOBJ(hb.0));
            }
            if let Some(ic) = icons[vi].icon {
                let _ = DrawIconEx(
                    dc,
                    x + (CELL - ICON) / 2,
                    (BAR_H - ICON) / 2,
                    ic,
                    ICON,
                    ICON,
                    0,
                    None,
                    DI_NORMAL,
                );
            }
        }
        let _ = EndPaint(hwnd, &ps);
    }
}

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                paint_bar(hwnd);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let hit = hit_bar(get_x_lparam(lparam));
                let new_hover = hit.map(|i| i as i32).unwrap_or(-1);
                let changed = {
                    let mut s = state().lock().unwrap();
                    if new_hover != s.hover {
                        s.hover = new_hover;
                        let title = if new_hover >= 0 {
                            s.icons[new_hover as usize].tip.clone()
                        } else {
                            "Bandeja (teste)".to_string()
                        };
                        let title_w = wide(&title);
                        let _ = InvalidateRect(hwnd, None, false);
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                        let _ = SetWindowTextW(hwnd, PCWSTR::from_raw(title_w.as_ptr()));
                        true
                    } else {
                        false
                    }
                };
                let _ = changed;
                if let Some(idx) = hit {
                    let icon = state().lock().unwrap().icons[idx].clone();
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    send_icon(&icon, WM_MOUSEMOVE, pt);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                state().lock().unwrap().hover = -1;
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP => {
                let hit = hit_bar(get_x_lparam(lparam));
                let Some(idx) = hit else {
                    if msg == WM_RBUTTONUP {
                        let _ = DestroyWindow(hwnd);
                    }
                    return LRESULT(0);
                };
                let icon = state().lock().unwrap().icons[idx].clone();
                if !IsWindow(icon.hwnd).as_bool() {
                    let mut s = state().lock().unwrap();
                    s.icons.remove(idx);
                    layout_bar_locked(&mut s);
                    return LRESULT(0);
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(icon.hwnd, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                send_icon(&icon, msg, pt);
                if msg == WM_LBUTTONUP && icon.version >= 3 {
                    send_icon(&icon, NIN_SELECT, pt);
                }
                if msg == WM_RBUTTONUP && icon.version >= 3 {
                    send_icon(&icon, WM_CONTEXTMENU, pt);
                }
                log(&format!(
                    "clique {:X} em {} (versão {})",
                    msg, icon.tip, icon.version
                ));
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                let tray = state().lock().unwrap().tray;
                let found = FindWindowW(w!("Shell_TrayWnd"), None).ok();
                if found != Some(tray) {
                    let _ = SetWindowPos(
                        tray,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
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

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let hinstance = HINSTANCE(instance.0);

        let log_path = format!("{}\\bandeja.log", exe_dir());
        let mut log_created = File::create(&log_path).ok();
        if let Some(f) = log_created.as_mut() {
            // `"w, ccs=UTF-8"`: the C runtime writes a UTF-8 BOM.
            let _ = f.write_all(&[0xEF, 0xBB, 0xBF]);
        }
        *log_file().lock().unwrap() = log_created;

        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));

        let tc = WNDCLASSW {
            lpfnWndProc: Some(tray_proc),
            hInstance: hinstance,
            lpszClassName: w!("Shell_TrayWnd"),
            ..Default::default()
        };
        RegisterClassW(&tc);
        let tc2 = WNDCLASSW {
            lpfnWndProc: Some(tray_proc),
            hInstance: hinstance,
            lpszClassName: w!("TrayNotifyWnd"),
            ..Default::default()
        };
        RegisterClassW(&tc2);

        let mut tb = RECT {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        if let Some(ex) = explorer_tray() {
            let _ = GetWindowRect(ex, &mut tb);
        }
        let tray = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP,
            tb.left,
            tb.top,
            tb.right - tb.left,
            tb.bottom - tb.top,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();
        let _notify = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("TrayNotifyWnd"),
            None,
            WS_CHILD,
            0,
            0,
            1,
            1,
            tray,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();

        let bc = WNDCLASSW {
            lpfnWndProc: Some(bar_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("BandejaTesteBarra"),
            style: CS_DBLCLKS,
            ..Default::default()
        };
        RegisterClassW(&bc);
        let bar = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("BandejaTesteBarra"),
            w!("Bandeja (teste)"),
            WS_POPUP,
            0,
            0,
            100,
            BAR_H,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();
        let cp = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            bar,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &cp as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&cp) as u32,
        );
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(
            bar,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        );

        {
            let mut s = state().lock().unwrap();
            s.tray = tray;
            s.bar = bar;
            s.taskbar_created = taskbar_created;
        }
        layout_bar();
        let _ = SetTimer(bar, 1, 100, None);

        log("Shell_TrayWnd próprio criado; pedindo aos apps que registrem os ícones de novo");
        let _ = SendNotifyMessageW(HWND_BROADCAST, taskbar_created, WPARAM(0), LPARAM(0));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = DestroyWindow(tray);
        let _ = SendNotifyMessageW(HWND_BROADCAST, taskbar_created, WPARAM(0), LPARAM(0));
        let n = state().lock().unwrap().icons.len();
        log(&format!("encerrado ({} ícones)", n));
    }
}
