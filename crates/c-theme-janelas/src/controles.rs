//! Port of `src/janelas/controles.cpp` — styling of child controls
//! inside Mac-styled windows.

use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontW, HFONT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetParent, GetWindow, GetWindowLongW, SendMessageW, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
    WM_SETFONT, WS_DLGFRAME, WS_EX_DLGMODALFRAME, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
};

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

static UI_FONT: OnceLock<crate::Shared<HFONT>> = OnceLock::new();

fn ui_font() -> HFONT {
    UI_FONT.get_or_init(|| crate::Shared(unsafe {
        let face = "Segoe UI".encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        CreateFontW(
            -11, // 9pt at 96 dpi
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            windows::core::PCWSTR::from_raw(face.as_ptr()),
        )
    })).0
}

/// `controles::Style(h)` — style a child control with the UI font.
pub fn style(h: HWND) {
    let font = ui_font();
    unsafe {
        let _ = SendMessageW(h, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
}

/// `controles::Child(h)` — whether `h` is a child control.
pub fn child(h: HWND) -> bool {
    unsafe { GetParent(h) }.unwrap_or_default() != HWND::default()
}

/// `controles::Unstyle(h)` — restore the default font of a control.
pub fn unstyle(h: HWND) {
    unsafe {
        let _ = SendMessageW(h, WM_SETFONT, WPARAM(0), LPARAM(1));
    }
}

/// `controles::IsDialog(h)` — whether `h` is a dialog window.
pub fn is_dialog(h: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    if from_wide(&buf[..n as usize]) == "#32770" {
        return true;
    }
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    let ex = unsafe { GetWindowLongW(h, GWL_EXSTYLE) };
    (style & WS_DLGFRAME.0 as i32) != 0 || (ex & WS_EX_DLGMODALFRAME.0 as i32) != 0
}

/// `controles::IsAlert(h)` — whether `h` is an alert dialog (a dialog
/// owned by another window, with no min/max buttons).
pub fn is_alert(h: HWND) -> bool {
    if !is_dialog(h) {
        return false;
    }
    let owner = unsafe { GetWindow(h, GW_OWNER) }.unwrap_or_default();
    if owner == HWND::default() {
        return false;
    }
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    (style & WS_MINIMIZEBOX.0 as i32) == 0 && (style & WS_MAXIMIZEBOX.0 as i32) == 0
}
