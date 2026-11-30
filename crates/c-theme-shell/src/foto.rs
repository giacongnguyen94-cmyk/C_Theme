//! Port of `src/shell/foto.cpp` (`foto` namespace in `shell.h`).
//!
//! `Window` (screenshot of one window via `PrintWindow`) is ported for
//! real. The GPU capture path (`Gpu` / `Live` / `Start` / `Grab` /
//! `Stop` / `Windows`) lives in `fotogpu.rs`.

use crate::{log_line, wide};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC,
};
use windows::Win32::Storage::Xps::{PrintWindow, PW_CLIENTONLY};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

/// `foto::Window(h, src, corner, bgra, w, hh)` — screenshot of window `h`
/// (region `src`) as BGRA pixels. Returns `true` on success.
pub fn window(h: HWND, src: &RECT, _corner: f32, bgra: &mut Vec<u8>, w: &mut u32, hh: &mut u32) -> bool {
    unsafe {
        let mut wr = RECT::default();
        if GetWindowRect(h, &mut wr).is_err() {
            return false;
        }
        let wpx = (src.right - src.left).max(1);
        let hpx = (src.bottom - src.top).max(1);
        let dc = windows::Win32::Graphics::Gdi::GetDC(h);
        if dc == HDC::default() {
            return false;
        }
        let mem = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, wpx, hpx);
        if bmp.is_invalid() {
            let _ = DeleteDC(mem);
            let _ = windows::Win32::Graphics::Gdi::ReleaseDC(h, dc);
            return false;
        }
        let old = SelectObject(mem, windows::Win32::Graphics::Gdi::HGDIOBJ(bmp.0));
        let ok = PrintWindow(h, mem, PW_CLIENTONLY).as_bool();
        SelectObject(mem, old);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: wpx,
                biHeight: -hpx,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (wpx * hpx * 4) as usize];
        let lines = GetDIBits(mem, bmp, 0, hpx as u32, Some(pixels.as_mut_ptr() as *mut std::ffi::c_void), &mut bi, DIB_RGB_COLORS);
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(h, dc);
        if !ok || lines == 0 {
            log_line("foto: PrintWindow falhou");
            return false;
        }
        *w = wpx as u32;
        *hh = hpx as u32;
        *bgra = pixels;
        true
    }
}

/// `foto::ClientRect(h)` — client rect of `h`.
pub fn client_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(h, &mut r);
    }
    r
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::wide as _UnusedWide;
