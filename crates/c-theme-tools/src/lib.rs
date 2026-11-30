//! Shared helpers for the `c-theme-tools` test-tool binaries.
//!
//! Small UTF-16 / Win32 helpers used by more than one binary, so the
//! five tools do not each reinvent them.

pub mod ctxmenu;

use windows::Win32::Foundation::{HMODULE, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::core::PWSTR;

/// UTF-16, NUL-terminated (for Win32 `PCWSTR` parameters).
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 without a terminator (for `DrawTextW`, which takes a slice).
pub fn wide_no_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Decode a UTF-16 slice, stopping at the first NUL.
pub fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

/// Read a NUL-terminated UTF-16 string from a raw `PWSTR`.
/// Returns an empty string for a null pointer.
///
/// # Safety
/// `p` must point to a valid NUL-terminated UTF-16 string, or be null.
pub unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.0.add(len) != 0 {
        len += 1;
    }
    from_wide(std::slice::from_raw_parts(p.0, len))
}

/// Directory containing the current executable, without a trailing `\`.
pub fn exe_dir() -> String {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(HMODULE::default(), &mut buf) };
    let path = from_wide(&buf[..n as usize]);
    match path.rfind('\\') {
        Some(i) => path[..i].to_string(),
        None => path,
    }
}

/// `GET_X_LPARAM(l)`: the signed low word of an `LPARAM`.
pub fn get_x_lparam(l: LPARAM) -> i32 {
    (l.0 as u16) as i16 as i32
}

/// `GET_Y_LPARAM(l)`: the signed high word of an `LPARAM`.
pub fn get_y_lparam(l: LPARAM) -> i32 {
    ((l.0 >> 16) as u16) as i16 as i32
}

/// `GET_WHEEL_DELTA_WPARAM(w)`: the signed high word of a `WPARAM`.
pub fn get_wheel_delta_wparam(w: WPARAM) -> i32 {
    ((w.0 >> 16) as u16) as i16 as i32
}
