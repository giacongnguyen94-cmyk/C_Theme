#![windows_subsystem = "windows"]

//! C_Theme Notas (Notes) — rich-text notes app with folders, styles,
//! lists, tables, checklists, attachments and undo/redo.
//!
//! The window shell and message loop below are a real Win32 implementation
//! using the `windows` crate (they map directly from the original
//! `WinMain` / `WNDCLASSEXW` / `CreateWindowExW` / `GetMessageW` setup).
//! The per-app Direct2D scene — the note list and the editor canvas —
//! is still a stub (`render_scene`); see `editor` and `dados` for what
//! each original file contains.
//!
//! Original sources: `src/notas/main.cpp`, `src/notas/editor.cpp`,
//! `src/notas/dados.cpp`, `src/notas/notas.h` (build.cmd also links
//! `src/finder/gfx.cpp`, `src/finder/shadow.cpp`,
//! `src/finder/textfield.cpp`).

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

mod dados;
mod editor;

const CLASS_NAME: PCWSTR = w!("CThemeNotas");
const WINDOW_TITLE: PCWSTR = w!("Notas");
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

/// Direct2D scene for this app: the note list and the rich-text editor
/// canvas from `src/notas/main.cpp` and `src/notas/editor.cpp`.
/// Stub in this pass — the editor is the largest single GUI surface in
/// the app set and depends on the Finder Direct2D helpers.
#[allow(dead_code)]
fn render_scene() {
    unimplemented!("Direct2D scene: Notas / Notes (src/notas/main.cpp)");
}
