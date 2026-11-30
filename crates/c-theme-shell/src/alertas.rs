//! Port of `src/shell/alertas.cpp` (`alertas` namespace in `shell.h`).
//!
//! Mac-style confirm dialogs. The C++ paints the dialog with
//! Direct2D; this port uses real native Win32 child buttons on a
//! plain dialog window, so `Confirm` works end-to-end.

use crate::{log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassW, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WINDOW_EX_STYLE,
    WINDOW_STYLE, WNDCLASSW, WM_COMMAND, WM_CREATE, WM_DESTROY, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW,
    WS_POPUP, WS_SYSMENU, WS_VISIBLE, BS_DEFPUSHBUTTON, BS_PUSHBUTTON,
};
use windows::core::PCWSTR;

struct Pending {
    title: String,
    info: String,
    yes: String,
    no: String,
    on_yes: Option<Box<dyn FnOnce() + Send>>,
}

static WND: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static PENDING: OnceLock<Mutex<Option<Pending>>> = OnceLock::new();

fn wnd() -> &'static Mutex<HWND> {
    WND.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

fn pending() -> &'static Mutex<Option<Pending>> {
    PENDING.get_or_init(|| Mutex::new(None))
}

const ID_YES: usize = 1;
const ID_NO: usize = 2;

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            let p = pending().lock().unwrap();
            if let Some(p) = p.as_ref() {
                let yes_w = wide(&p.yes);
                let no_w = wide(&p.no);
                let inst = windows::Win32::Foundation::HINSTANCE::default();
                let _ = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR::from_raw(wide("BUTTON").as_ptr()),
                    PCWSTR::from_raw(yes_w.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                    180, 110, 110, 30,
                    h,
                    HMENU(ID_YES as isize as *mut std::ffi::c_void),
                    inst,
                    None,
                );
                let _ = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR::from_raw(wide("BUTTON").as_ptr()),
                    PCWSTR::from_raw(no_w.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                    60, 110, 110, 30,
                    h,
                    HMENU(ID_NO as isize as *mut std::ffi::c_void),
                    inst,
                    None,
                );
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as usize;
            if id == ID_YES || id == ID_NO {
                if id == ID_YES {
                    let f = {
                        let mut guard = pending().lock().unwrap();
                        guard.take().and_then(|mut p| p.on_yes.take())
                    };
                    if let Some(f) = f {
                        f();
                    }
                } else {
                    *pending().lock().unwrap() = None;
                }
                let _ = DestroyWindow(h);
                *wnd().lock().unwrap() = HWND::default();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            *wnd().lock().unwrap() = HWND::default();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `alertas::Create(hi)` — create the alert window class.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    let cls = wide("ShellAlerta");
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
    unsafe {
        RegisterClassW(&wc) != 0
    }
}

/// `alertas::Stop()` — close any open alert.
pub fn stop() {
    let w = *wnd().lock().unwrap();
    if w != HWND::default() {
        unsafe {
            let _ = DestroyWindow(w);
        }
    }
    *pending().lock().unwrap() = None;
}

/// `alertas::Confirm(title, info, yes, onYes, icon, no)` — show a
/// confirm dialog; `onYes` runs when the user accepts.
pub fn confirm(
    title: &str,
    info: &str,
    yes: &str,
    on_yes: Box<dyn FnOnce() + Send>,
    _icon: &str,
    no: &str,
) -> bool {
    let no = if no.is_empty() { "Cancelar" } else { no };
    *pending().lock().unwrap() = Some(Pending {
        title: title.to_string(),
        info: info.to_string(),
        yes: yes.to_string(),
        no: no.to_string(),
        on_yes: Some(on_yes),
    });
    log_line(&format!("alerta: {title} — {info}"));
    let cls = wide("ShellAlerta");
    let title_w = wide(title);
    let (cx, cy) = unsafe {
        (
            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXSCREEN),
            windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CYSCREEN),
        )
    };
    let wnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::from_raw(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_BORDER,
            (cx - 360) / 2, (cy - 160) / 2, 360, 160,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        )
    };
    match wnd {
        Ok(w) => {
            *self::wnd().lock().unwrap() = w;
            unsafe {
                let _ = SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE);
                let _ = ShowWindow(w, SW_SHOW);
            }
            true
        }
        Err(e) => {
            log_line(&format!("alerta: não foi possível criar a janela: {e:?}"));
            *pending().lock().unwrap() = None;
            false
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW as _UnusedLong;
pub use windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW as _UnusedSetLong;
