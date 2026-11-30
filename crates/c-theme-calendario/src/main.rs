#![windows_subsystem = "windows"]

//! C_Theme Calendário (Calendar) — month / week / day calendar app.
//!
//! The window shell and message loop below are a real Win32 implementation
//! using the `windows` crate (they map directly from the original
//! `WinMain` / `WNDCLASSEXW` / `CreateWindowExW` / `GetMessageW` setup).
//! The per-app Direct2D scene — the calendar grid and events — is still
//! a stub (`render_scene`).
//!
//! Original source: `src/calendario/main.cpp`.

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("CThemeCalendario");
const WINDOW_TITLE: PCWSTR = w!("Calendario");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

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
        let _hwnd = CreateWindowExW(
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
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Direct2D scene for this app: the calendar grid and events from
/// `src/calendario/main.cpp`. Stub in this pass — the date math itself
/// is plain portable logic and is the first thing to port next.
#[allow(dead_code)]
fn render_scene() {
    unimplemented!("Direct2D scene: Calendario / Calendar (src/calendario/main.cpp)");
}
