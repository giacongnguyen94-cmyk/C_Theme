#![windows_subsystem = "windows"]

//! C_Theme Monitor de Atividade (Activity Monitor).
//!
//! Shows running processes and CPU / memory usage in a macOS-style window.
//!
//! The window shell and message loop below are a real Win32 implementation
//! using the `windows` crate (they map directly from the original
//! `WinMain` / `WNDCLASSEXW` / `CreateWindowExW` / `GetMessageW` setup).
//! The per-app Direct2D scene — the process list and usage graphs — is
//! still a stub (`render_scene`).
//!
//! Original source: `src/monitor/main.cpp` (build.cmd also links
//! `src/finder/gfx.cpp`, `src/finder/shadow.cpp`, `src/finder/tahoe.cpp`).

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("CThemeMonitor");
const WINDOW_TITLE: PCWSTR = w!("Monitor de Atividade");
const WIDTH: i32 = 1100;
const HEIGHT: i32 = 700;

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

/// Direct2D scene for this app: the process list and CPU/memory graphs
/// from `src/monitor/main.cpp`. Stub in this pass — the process
/// enumeration maps to the Win32 Toolhelp / performance-counter APIs and
/// the list rendering to Direct2D, neither of which is ported yet.
#[allow(dead_code)]
fn render_scene() {
    unimplemented!("Direct2D scene: Monitor de Atividade (src/monitor/main.cpp)");
}
