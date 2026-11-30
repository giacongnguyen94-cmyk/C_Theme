#![windows_subsystem = "windows"]

//! C_Theme Forçar Saída (Force Quit) — force-quit dialog app.
//!
//! Lists running apps and lets the user force-quit one.
//!
//! The window shell and message loop below are a real Win32 implementation
//! using the `windows` crate (they map directly from the original
//! `WinMain` / `WNDCLASSEXW` / `CreateWindowExW` / `GetMessageW` setup).
//! The per-app Direct2D scene — the app list — is still a stub
//! (`render_scene`).
//!
//! Original source: `src/forcar/main.cpp`.

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("CThemeForcar");
const WINDOW_TITLE: PCWSTR = w!("Forcar Saida");
const WIDTH: i32 = 640;
const HEIGHT: i32 = 480;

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

/// Direct2D scene for this app: the running-app list from
/// `src/forcar/main.cpp`. Stub in this pass — enumerating top-level
/// windows maps to `EnumWindows` and terminating a process to
/// `TerminateProcess`, neither of which is ported yet.
#[allow(dead_code)]
fn render_scene() {
    unimplemented!("Direct2D scene: Forcar Saida / Force Quit (src/forcar/main.cpp)");
}
