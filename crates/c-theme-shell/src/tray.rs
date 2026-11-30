//! Port of `src/shell/tray.cpp` (`tray` namespace in `shell.h`).
//!
//! The shell's own `Shell_TrayWnd` intercepts `Shell_NotifyIcon`
//! traffic (`WM_COPYDATA` from Explorer) so tray icons can be drawn in
//! the island. Ported for real.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CopyIcon, CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW,
    FindWindowW, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsWindow, RegisterClassW,
    RegisterWindowMessageW, SendMessageTimeoutW, SendNotifyMessageW, SetWindowPos, ShowWindow, HICON,
    HMENU, HWND_BROADCAST, HWND_MESSAGE, HWND_TOPMOST, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SET_WINDOW_POS_FLAGS, WM_ACTIVATEAPP, WM_APP, WM_COMMAND, WM_COPYDATA, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_USER, WM_WINDOWPOSCHANGED, WINDOWPOS, WNDCLASSW,
    WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, SMTO_ABORTIFHUNG, SMTO_NORMAL,
};
use windows::core::{GUID, PCWSTR};

const WM_NATIVA_ICONE: u32 = WM_APP + 1;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETFOCUS: u32 = 3;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 32;
const NIS_HIDDEN: u32 = 1;

/// `tray::TrayIcon` — one notification-area icon.
#[derive(Clone, Default)]
pub struct TrayIcon {
    pub hwnd: HWND,
    pub uid: u32,
    pub guid: GUID,
    pub callback: u32,
    pub version: u32,
    pub icon: HICON,
    pub tip: String,
    pub hidden: bool,
}

// `TrayIcon` holds window/icon handles but is only ever touched behind
// the `ICONS` mutex (see `crate::Shared`).
unsafe impl Send for TrayIcon {}
unsafe impl Sync for TrayIcon {}

/// The 32-bit `NOTIFYICONDATA` as sent by Explorer (pack 4, 960 bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NotifyIconData32 {
    pub cb_size: u32,
    pub h_wnd: u32,
    pub u_id: u32,
    pub u_flags: u32,
    pub u_callback_message: u32,
    pub h_icon: u32,
    pub sz_tip: [u16; 128],
    pub dw_state: u32,
    pub dw_state_mask: u32,
    pub sz_info: [u16; 256],
    pub u_version: u32,
    pub sz_info_title: [u16; 64],
    pub dw_info_flags: u32,
    pub guid_item: GUID,
    pub h_balloon_icon: u32,
}

impl Default for NotifyIconData32 {
    fn default() -> Self {
        // `[u16; 64]` and larger arrays have no `Default` impl; the
        // struct is a plain wire layout, so zero it.
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ShellTrayData {
    dw_signature: u32,
    dw_message: u32,
    nid: NotifyIconData32,
}

static ICONS: OnceLock<Mutex<Vec<TrayIcon>>> = OnceLock::new();

pub fn icons() -> &'static Mutex<Vec<TrayIcon>> {
    ICONS.get_or_init(|| Mutex::new(Vec::new()))
}

static G_TRAY: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static G_NOTIFY: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static G_NATIVA: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static G_CHANGED: OnceLock<Mutex<Option<Box<dyn Fn() + Send + Sync>>>> = OnceLock::new();
static G_SEM_AVISO: OnceLock<Mutex<bool>> = OnceLock::new();
static G_AVISO_PENDENTE: OnceLock<Mutex<bool>> = OnceLock::new();
static G_AVISO_DESDE: OnceLock<Mutex<u32>> = OnceLock::new();

fn g_tray() -> HWND {
    *G_TRAY.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap()
}
fn g_notify() -> HWND {
    *G_NOTIFY.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap()
}
fn g_nativa() -> HWND {
    *G_NATIVA.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap()
}
fn set_g_tray(h: HWND) {
    *G_TRAY.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap() = h;
}
fn set_g_notify(h: HWND) {
    *G_NOTIFY.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap() = h;
}
fn set_g_nativa(h: HWND) {
    *G_NATIVA.get_or_init(|| crate::Shared(Mutex::new(HWND::default()))).lock().unwrap() = h;
}

fn changed() {
    if let Some(m) = G_CHANGED.get() {
        let g = m.lock().unwrap();
        if let Some(f) = g.as_ref() {
            f();
        }
    }
}

fn explorer_tray() -> HWND {
    let mut h = HWND::default();
    loop {
        let next = unsafe { FindWindowExW(HWND::default(), h, PCWSTR::from_raw(wide("Shell_TrayWnd").as_ptr()), PCWSTR::null()) };
        let Ok(next) = next else { return HWND::default() };
        if next == HWND::default() {
            return HWND::default();
        }
        h = next;
        if h != g_tray() {
            return h;
        }
    }
}

fn find(n: &NotifyIconData32) -> i32 {
    let icons = icons().lock().unwrap();
    for (i, c) in icons.iter().enumerate() {
        if (n.u_flags & NIF_GUID) != 0 && n.guid_item != GUID::zeroed() && c.guid == n.guid_item {
            return i as i32;
        }
        if c.hwnd == HWND(n.h_wnd as *mut std::ffi::c_void) && c.uid == n.u_id {
            return i as i32;
        }
    }
    -1
}

/// `tray::IsPrivacy(t)` — true when the icon is the privacy (camera/mic)
/// indicator (GUID `7820AE82-...`).
pub fn is_privacy(t: &TrayIcon) -> bool {
    t.guid.data1 == 0x7820AE82
}

/// `tray::PrivacyBits()` — bit 1 = mic, bit 2 = camera, from visible
/// privacy icons.
pub fn privacy_bits() -> i32 {
    let mut bits = 0;
    let icons = icons().lock().unwrap();
    for t in icons.iter() {
        if !is_privacy(t) || t.hidden {
            continue;
        }
        let s = t.tip.to_lowercase();
        let mut cam = false;
        let mut mic = false;
        for w in ["camera", "câmera", "cámara", "caméra", "kamera", "fotocamera", "камер", "カメラ", "카메라", "摄像", "相机", "webcam"] {
            if s.contains(w) {
                cam = true;
            }
        }
        for w in ["micro", "mikro", "микрофон", "マイク", "마이크", "麦克风"] {
            if s.contains(w) {
                mic = true;
            }
        }
        if !cam && !mic {
            mic = true;
        }
        bits |= (if mic { 1 } else { 0 }) | (if cam { 2 } else { 0 });
    }
    bits
}

fn apply(c: &mut TrayIcon, n: &NotifyIconData32) {
    if (n.u_flags & NIF_MESSAGE) != 0 {
        c.callback = n.u_callback_message;
    }
    if (n.u_flags & NIF_ICON) != 0 {
        if c.icon != HICON::default() {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(c.icon);
            }
        }
        c.icon = if n.h_icon != 0 {
            unsafe { CopyIcon(HICON(n.h_icon as *mut std::ffi::c_void)).unwrap_or_default() }
        } else {
            HICON::default()
        };
    }
    if (n.u_flags & NIF_TIP) != 0 {
        c.tip = from_wide(&n.sz_tip);
    }
    if (n.u_flags & NIF_STATE) != 0 && (n.dw_state_mask & NIS_HIDDEN) != 0 {
        c.hidden = (n.dw_state & NIS_HIDDEN) != 0;
    }
    if (n.u_flags & NIF_GUID) != 0 {
        c.guid = n.guid_item;
    }
}

fn on_notify(msg: u32, n: &NotifyIconData32) -> BOOL {
    let i = find(n);
    match msg {
        NIM_ADD => {
            if i >= 0 {
                let mut icons = icons().lock().unwrap();
                apply(&mut icons[i as usize], n);
            } else {
                let mut c = TrayIcon { hwnd: HWND(n.h_wnd as *mut std::ffi::c_void), uid: n.u_id, ..Default::default() };
                apply(&mut c, n);
                let cls = {
                    let mut buf = [0u16; 64];
                    let len = unsafe { GetClassNameW(c.hwnd, &mut buf) };
                    from_wide(&buf[..len as usize])
                };
                log_line(&format!("bandeja: + {cls} uid {} guid {:08X} tip \"{}\"", c.uid, c.guid.data1, c.tip));
                icons().lock().unwrap().push(c);
            }
        }
        NIM_MODIFY => {
            if i < 0 {
                return BOOL(0);
            }
            let mut icons = icons().lock().unwrap();
            apply(&mut icons[i as usize], n);
        }
        NIM_DELETE => {
            if i < 0 {
                return BOOL(0);
            }
            let mut icons = icons().lock().unwrap();
            let icon = icons[i as usize].icon;
            if icon != HICON::default() {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
                }
            }
            icons.remove(i as usize);
        }
        NIM_SETVERSION => {
            if i < 0 {
                return BOOL(0);
            }
            icons().lock().unwrap()[i as usize].version = n.u_version;
        }
        NIM_SETFOCUS => {}
        _ => return BOOL(0),
    }
    changed();
    crate::ilha::privacidade_mudou();
    BOOL(1)
}

fn forward(m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(ex) = (if explorer_tray() == HWND::default() { None } else { Some(explorer_tray()) }) else {
        return LRESULT(0);
    };
    let mut r: usize = 0;
    let ok = unsafe { SendMessageTimeoutW(ex, m, w, l, SMTO_ABORTIFHUNG | SMTO_NORMAL, 300, Some(&mut r)) };
    if ok.0 != 0 {
        LRESULT(r as isize)
    } else {
        LRESULT(0)
    }
}

fn parse_copydata(cd: *const COPYDATASTRUCT) -> Option<(u32, NotifyIconData32)> {
    unsafe {
        let cd = &*cd;
        if cd.dwData != 1 || cd.cbData < 32 {
            return None;
        }
        let td = &*(cd.lpData as *const ShellTrayData);
        let mut n = NotifyIconData32::default();
        let nbytes = std::mem::size_of::<NotifyIconData32>().min(cd.cbData as usize - 8);
        std::ptr::copy_nonoverlapping(
            &td.nid as *const NotifyIconData32 as *const u8,
            &mut n as *mut NotifyIconData32 as *mut u8,
            nbytes,
        );
        Some((td.dw_message, n))
    }
}

unsafe extern "system" fn tray_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_COPYDATA && l.0 != 0 {
        let cd = l.0 as *const COPYDATASTRUCT;
        if let Some((msg, n)) = parse_copydata(cd) {
            let ours = on_notify(msg, &n);
            let theirs = forward(m, w, l);
            return LRESULT((ours.0 != 0 || theirs.0 != 0) as isize);
        }
        return forward(m, w, l);
    }
    if m == WM_WINDOWPOSCHANGED && l.0 != 0 {
        let wp = &*(l.0 as *const WINDOWPOS);
        if (wp.flags & SWP_SHOWWINDOW) != SET_WINDOW_POS_FLAGS(0) {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    if (m >= WM_USER && m < 0xC000) || m == WM_COMMAND || m == WM_ACTIVATEAPP {
        return forward(m, w, l);
    }
    DefWindowProcW(h, m, w, l)
}

unsafe extern "system" fn nativa_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_NATIVA_ICONE && l.0 != 0 {
        let n = &*(l.0 as *const NotifyIconData32);
        return LRESULT(on_notify(w.0 as u32, n).0 as isize);
    }
    DefWindowProcW(h, m, w, l)
}

/// `tray::DoExplorer(cd, res)` — handle Explorer `WM_COPYDATA` for tray
/// icons (called from the message window in native mode).
pub fn do_explorer(cd: *const COPYDATASTRUCT, res: *mut LRESULT) -> bool {
    if cd.is_null() || g_nativa() == HWND::default() {
        return false;
    }
    let Some((msg, n)) = parse_copydata(cd) else {
        return false;
    };
    let mut r: usize = 0;
    let ok = unsafe {
        SendMessageTimeoutW(g_nativa(), WM_NATIVA_ICONE, WPARAM(msg as usize), LPARAM(&n as *const NotifyIconData32 as isize), SMTO_NORMAL, 1000, Some(&mut r))
    };
    if ok.0 == 0 {
        r = 0;
    }
    if !res.is_null() {
        unsafe {
            *res = LRESULT(r as isize);
        }
    }
    true
}

fn outro_shell_com_bandeja() -> bool {
    let mut h = HWND::default();
    loop {
        let next = unsafe { FindWindowExW(HWND::default(), h, PCWSTR::from_raw(wide("Shell_TrayWnd").as_ptr()), PCWSTR::null()) };
        let Ok(next) = next else { return false };
        if next == HWND::default() {
            return false;
        }
        h = next;
        if h == g_tray() {
            continue;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
        if pid == 0 || pid == unsafe { windows::Win32::System::Threading::GetCurrentProcessId() } {
            continue;
        }
        let ph = unsafe { windows::Win32::System::Threading::OpenProcess(windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION, BOOL(0), pid) };
        let Ok(ph) = ph else { continue };
        let mut p = [0u16; 260];
        let mut n = 260u32;
        let is_shell = unsafe {
            windows::Win32::System::Threading::QueryFullProcessImageNameW(ph, windows::Win32::System::Threading::PROCESS_NAME_WIN32, windows::core::PWSTR::from_raw(p.as_mut_ptr()), &mut n).is_ok()
                && from_wide(&p[..n as usize]).to_lowercase().contains("c_themeshell")
        };
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(ph);
        }
        if is_shell {
            return true;
        }
    }
}

fn avisar_apps() {
    *G_AVISO_PENDENTE.get_or_init(|| Mutex::new(false)).lock().unwrap() = false;
    let msg = unsafe { RegisterWindowMessageW(PCWSTR::from_raw(wide("TaskbarCreated").as_ptr())) };
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
    }
}

/// `tray::Start(changed)` — create the tray window and start intercepting.
pub fn start(changed: Box<dyn Fn() + Send + Sync>) {
    *G_CHANGED.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(changed);
    let inst = crate::shell::INST.get().copied().unwrap_or_default().0;
    if crate::shell::nativo() {
        let cls = wide("ShellBandejaNativa");
        let wc = WNDCLASSW {
            style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
            lpfnWndProc: Some(nativa_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: Default::default(),
            hCursor: Default::default(),
            hbrBackground: Default::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
        };
        unsafe {
            let _ = RegisterClassW(&wc);
            let wnd = CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(cls.as_ptr()),
                PCWSTR::null(),
                windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0),
                0, 0, 0, 0,
                HWND_MESSAGE,
                HMENU::default(),
                inst,
                None,
            );
            if let Ok(wnd) = wnd {
                set_g_nativa(wnd);
            }
            let msg = RegisterWindowMessageW(PCWSTR::from_raw(wide("TaskbarCreated").as_ptr()));
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
        log_line("bandeja (nativo): ícones pela barra do Windows");
        return;
    }
    let cls = wide("Shell_TrayWnd");
    let cls2 = wide("TrayNotifyWnd");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(tray_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let wc2 = WNDCLASSW { lpszClassName: PCWSTR::from_raw(cls2.as_ptr()), ..wc };
        let _ = RegisterClassW(&wc2);
        let mut tb = RECT { left: 0, top: 0, right: 1, bottom: 1 };
        if explorer_tray() != HWND::default() {
            let _ = GetWindowRect(explorer_tray(), &mut tb);
        }
        let wnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            tb.left, tb.top, tb.right - tb.left, tb.bottom - tb.top,
            HWND::default(),
            HMENU::default(),
            inst,
            None,
        );
        if let Ok(wnd) = wnd {
            set_g_tray(wnd);
            let notify = CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(cls2.as_ptr()),
                PCWSTR::null(),
                WS_CHILD,
                0, 0, 1, 1,
                wnd,
                HMENU::default(),
                inst,
                None,
            );
            if let Ok(notify) = notify {
                set_g_notify(notify);
            }
            crate::apps::ours().lock().unwrap().push(wnd);
        }
    }
    if outro_shell_com_bandeja() {
        *G_AVISO_PENDENTE.get_or_init(|| Mutex::new(false)).lock().unwrap() = true;
        *G_AVISO_DESDE.get_or_init(|| Mutex::new(0)).lock().unwrap() = unsafe { GetTickCount() };
        log_line("bandeja: esperando o Shell antigo fechar para chamar os ícones");
    } else {
        avisar_apps();
    }
    log_line("bandeja: Shell_TrayWnd próprio criado");
}

/// `tray::SemAvisoAoSair()` — do not re-broadcast `TaskbarCreated` on exit.
pub fn sem_aviso_ao_sair() {
    *G_SEM_AVISO.get_or_init(|| Mutex::new(false)).lock().unwrap() = true;
}

/// `tray::Stop()` — destroy the tray window.
pub fn stop() {
    if g_nativa() != HWND::default() {
        unsafe {
            let _ = DestroyWindow(g_nativa());
        }
        set_g_nativa(HWND::default());
    }
    if g_tray() == HWND::default() {
        return;
    }
    unsafe {
        let _ = DestroyWindow(g_tray());
    }
    set_g_tray(HWND::default());
    let sem = *G_SEM_AVISO.get_or_init(|| Mutex::new(false)).lock().unwrap();
    if !sem {
        let msg = unsafe { RegisterWindowMessageW(PCWSTR::from_raw(wide("TaskbarCreated").as_ptr())) };
        unsafe {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// `tray::Keepalive()` — re-assert the tray window on top and re-broadcast
/// `TaskbarCreated` when the old shell finally exits.
pub fn keepalive() {
    let pendente = *G_AVISO_PENDENTE.get_or_init(|| Mutex::new(false)).lock().unwrap();
    if pendente {
        let desde = *G_AVISO_DESDE.get_or_init(|| Mutex::new(0)).lock().unwrap();
        let now = unsafe { GetTickCount() };
        if !outro_shell_com_bandeja() || now.wrapping_sub(desde) > 15000 {
            log_line("bandeja: Shell antigo fechou, chamando os ícones");
            if g_tray() != HWND::default() {
                unsafe {
                    let _ = SetWindowPos(g_tray(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            avisar_apps();
        }
    }
    if g_tray() != HWND::default() {
        let first = unsafe { FindWindowW(PCWSTR::from_raw(wide("Shell_TrayWnd").as_ptr()), PCWSTR::null()) }.unwrap_or_default();
        if first != g_tray() {
            unsafe {
                let _ = SetWindowPos(g_tray(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

fn send_icon(c: &TrayIcon, ev: u32, pt: POINT) {
    let (w, l) = if c.version >= 4 {
        (WPARAM((((pt.y as u32) << 16) | ((pt.x as u32) & 0xFFFF)) as usize), LPARAM((((c.uid as u32) << 16) | (ev & 0xFFFF)) as isize))
    } else {
        (WPARAM(c.uid as usize), LPARAM(ev as isize))
    };
    unsafe {
        let _ = SendNotifyMessageW(c.hwnd, c.callback, w, l);
    }
}

/// `tray::Click(index, button, pt)` — forward a click to a tray icon.
pub fn click(index: i32, button: u32, pt: POINT) {
    if index < 0 {
        return;
    }
    let c = {
        let mut icons = icons().lock().unwrap();
        let Some(c) = icons.get(index as usize).cloned() else { return };
        if !unsafe { IsWindow(c.hwnd) }.as_bool() {
            icons.remove(index as usize);
            drop(icons);
            changed();
            return;
        }
        c
    };
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(c.hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
    }
    let left = button == WM_LBUTTONUP;
    send_icon(&c, if left { WM_LBUTTONDOWN } else { WM_RBUTTONDOWN }, pt);
    send_icon(&c, button, pt);
    if c.version >= 3 {
        send_icon(&c, if left { NIN_SELECT } else { 0x007B /* WM_CONTEXTMENU */ }, pt);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP as _UnusedLUp;
pub use windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP as _UnusedRUp;
