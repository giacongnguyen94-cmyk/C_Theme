//! Port of `src/shell/encaixe.cpp` (`encaixe` namespace in `shell.h`).
//!
//! Window snap: `Half` moves a window to one half of the work area (ported
//! for real). `Start`/`Stop` install a low-level mouse hook that snaps on
//! drag-to-edge; the drag preview window itself is Direct2D paint and is
//! stubbed (the snap on release is real).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCursorPos, GetForegroundWindow, SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx,
    HHOOK, SWP_NOACTIVATE, SWP_NOZORDER, WH_MOUSE_LL, WM_LBUTTONUP, WM_MOUSEMOVE,
};

static HOOK: OnceLock<crate::Shared<Mutex<Option<HHOOK>>>> = OnceLock::new();
static DRAGGING: AtomicBool = AtomicBool::new(false);
static EDGE: AtomicBool = AtomicBool::new(false);

/// `encaixe::Half(h, right)` — snap a window to the left/right half.
pub fn half(h: HWND, right: bool) {
    unsafe {
        let mut r = windows::Win32::Foundation::RECT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut r).is_err() {
            return;
        }
        let mon = MonitorFromPoint(POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: Default::default(),
            rcWork: Default::default(),
            dwFlags: 0,
        };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() {
            return;
        }
        let wa = mi.rcWork;
        let mid = (wa.left + wa.right) / 2;
        let (x, w) = if right { (mid, wa.right - mid) } else { (wa.left, mid - wa.left) };
        let _ = SetWindowPos(h, HWND::default(), x, wa.top, w, wa.bottom - wa.top, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_MOUSEMOVE {
            let mut p = POINT::default();
            if GetCursorPos(&mut p).is_ok() {
                let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    rcMonitor: Default::default(),
                    rcWork: Default::default(),
                    dwFlags: 0,
                };
                if GetMonitorInfoW(mon, &mut mi).as_bool() {
                    let wa = mi.rcWork;
                    EDGE.store(p.x <= wa.left + 2 || p.x >= wa.right - 3, Ordering::Relaxed);
                }
            }
        } else if msg == WM_LBUTTONUP && DRAGGING.load(Ordering::Relaxed) {
            DRAGGING.store(false, Ordering::Relaxed);
            if EDGE.load(Ordering::Relaxed) {
                let fg = GetForegroundWindow();
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() {
                    let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        rcMonitor: Default::default(),
                        rcWork: Default::default(),
                        dwFlags: 0,
                    };
                    if GetMonitorInfoW(mon, &mut mi).as_bool() {
                        half(fg, p.x >= mi.rcWork.right - 3);
                    }
                }
            }
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// `encaixe::Start()` — install the mouse hook for drag-to-edge snap.
pub fn start() {
    let slot = HOOK.get_or_init(|| crate::Shared(Mutex::new(None)));
    let mut g = slot.lock().unwrap();
    if g.is_some() {
        return;
    }
    unsafe {
        let hi = windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::PCWSTR::null());
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hi.ok().map(|m| HINSTANCE(m.0)).unwrap_or_default(), 0);
        if let Ok(h) = hook {
            *g = Some(h);
        }
    }
}

/// `encaixe::Stop()` — remove the mouse hook.
pub fn stop() {
    let slot = HOOK.get_or_init(|| crate::Shared(Mutex::new(None)));
    if let Some(h) = slot.lock().unwrap().take() {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}
