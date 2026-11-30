#![windows_subsystem = "windows"]

//! C_Theme Ajustes (Settings) — macOS-style system settings app.
//!
//! Window with a sidebar of pages: Wi-Fi, Bluetooth, sound, display,
//! wallpaper, power, users, printers, about, …
//!
//! The window shell and message loop below are a real Win32 implementation
//! using the `windows` crate (they map directly from the original
//! `WinMain` / `WNDCLASSEXW` / `CreateWindowExW` / `GetMessageW` setup).
//! The per-app Direct2D scene — the settings pages themselves — is still a
//! stub (`render_scene`): faithfully porting the page drawing from the
//! original would require porting the whole `aj::` page system first.
//!
//! Original sources: `src/ajustes/main.cpp`, `src/ajustes/paginas.cpp`,
//! `src/ajustes/radios.cpp`, `src/ajustes/sistema.cpp`, `src/ajustes/ajustes.h`
//! (build.cmd also links `src/finder/gfx.cpp`, `src/finder/shadow.cpp`,
//! `src/finder/textfield.cpp`, `src/finder/tahoe.cpp`).

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

mod paginas;
mod radios;
mod sistema;

const CLASS_NAME: PCWSTR = w!("CThemeAjustes");
const WINDOW_TITLE: PCWSTR = w!("Ajustes");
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

/// Direct2D scene for this app: the settings pages (`aj::Page` /
/// `aj::Group` / `aj::Row` rendering from `src/ajustes/paginas.cpp`).
/// Stub in this pass — see the module docs in `paginas`, `radios`,
/// `sistema` for what each original file contains.
#[allow(dead_code)]
fn render_scene() {
    unimplemented!("Direct2D scene: Ajustes / Settings (src/ajustes/main.cpp)");
}
