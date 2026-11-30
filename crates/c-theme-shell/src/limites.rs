//! Port of `src/shell/limites.cpp` (`limites` namespace in `shell.h`).
//!
//! Clamp windows into the monitor work area; `Maximizada` keeps maximised
//! windows filling the work area. All functions are ported for real.

use crate::shell::work_area_for;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{EVENT_OBJECT_LOCATIONCHANGE, WINEVENT_OUTOFCONTEXT};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER};

static HOOK: OnceLock<crate::Shared<Mutex<Option<HWINEVENTHOOK>>>> = OnceLock::new();
static GUARD: AtomicBool = AtomicBool::new(false);

fn clamp_to_work_area(h: HWND) {
    if GUARD.swap(true, Ordering::Relaxed) {
        return;
    }
    let done = (|| {
        if unsafe { !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || IsZoomed(h).as_bool() } {
            return;
        }
        let mut r = RECT::default();
        unsafe {
            if GetWindowRect(h, &mut r).is_err() {
                return;
            }
        }
        let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        unsafe {
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return;
            }
        }
        let wa = mi.rcWork;
        let w = r.right - r.left;
        let hgt = r.bottom - r.top;
        let mut x = r.left;
        let mut y = r.top;
        if x < wa.left {
            x = wa.left;
        }
        if y < wa.top {
            y = wa.top;
        }
        if x + w > wa.right {
            x = wa.right - w;
        }
        if y + hgt > wa.bottom {
            y = wa.bottom - hgt;
        }
        if x != r.left || y != r.top {
            unsafe {
                let _ = SetWindowPos(h, HWND::default(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    })();
    GUARD.store(false, Ordering::Relaxed);
    let _ = done;
}

unsafe extern "system" fn on_location(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    clamp_to_work_area(hwnd);
}

/// `limites::Start()` — install the location-change hook that clamps windows.
pub fn start() {
    let slot = HOOK.get_or_init(|| crate::Shared(Mutex::new(None)));
    let mut g = slot.lock().unwrap();
    if g.is_some() {
        return;
    }
    unsafe {
        let hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            windows::Win32::Foundation::HMODULE::default(),
            Some(on_location),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | crate::shell::sem_proprio(),
        );
        *g = Some(hook);
    }
}

/// `limites::Stop()` — remove the hook.
pub fn stop() {
    let slot = HOOK.get_or_init(|| crate::Shared(Mutex::new(None)));
    if let Some(hook) = slot.lock().unwrap().take() {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
}

/// `limites::Maximizada(h)` — make a maximised window fill the work area.
pub fn maximizada(h: HWND) {
    if !unsafe { IsZoomed(h).as_bool() } {
        return;
    }
    let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let wa = work_area_for(mon);
    unsafe {
        let _ = SetWindowPos(
            h,
            HWND::default(),
            wa.left,
            wa.top,
            wa.right - wa.left,
            wa.bottom - wa.top,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
