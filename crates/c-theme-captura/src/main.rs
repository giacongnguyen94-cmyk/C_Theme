#![windows_subsystem = "windows"]
#![allow(dead_code)]

//! C_Theme Captura de Tela (Screenshot) — screen capture tool.
//!
//! Port of `src/captura/main.cpp`: Win32 window + Direct2D scene —
//! "Capturar" (full screen), "Seleção" (drag a region on a dimmed
//! fullscreen overlay), live preview of the captured image (drawn as
//! a Direct2D bitmap from the GDI capture), and "Salvar" writing a
//! BMP file to `%USERPROFILE%\Pictures\Capturas de Tela\` named like
//! the original ("Captura de Tela YYYY-MM-DD às HH.MM.SS.bmp").
//! Capture itself is real GDI (`BitBlt` from the screen DC +
//! `GetDIBits` into a BGRA buffer), as in the original's capture
//! path; the preview bitmap is created with
//! `ID2D1RenderTarget::CreateBitmap`.
//!
//! Gaps vs the original (kept honest, not faked):
//! - Window capture is real: the "Janela" button lists the visible
//!   top-level windows (`EnumWindows`) and captures the chosen one
//!   with `PrintWindow` (`PW_RENDERFULLCONTENT`, so Direct2D /
//!   DWM-composited content is included), falling back to a screen
//!   `BitBlt` of the window rectangle. Full-screen and region
//!   capture are the same GDI path as before.
//! - PNG is real: "Salvar" writes PNG via WIC
//!   (`IWICImagingFactory` + PNG encoder, as in the original's
//!   `EncodePng`/`SavePng`), and every capture is also copied to
//!   the clipboard as `CF_DIB` plus the registered `"PNG"` format
//!   (the original's `ToClipboard`).
//! - No "Opções" destination picker; the destination folder is fixed
//!   to the standard Screenshots folder, as the original's default.
//! - No toast/overlay notifications to the shell window.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, GENERIC_WRITE, GlobalFree, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeCaptura");
const OVERLAY_CLASS: PCWSTR = w!("CThemeCapturaOverlay");
const WINDOW_TITLE: PCWSTR = w!("Captura de Tela");
const WIDTH: i32 = 900;
const HEIGHT: i32 = 640;

// --- capture (real GDI) -------------------------------------------------------
struct Shot {
    w: u32,
    h: u32,
    bgra: Vec<u8>, // top-down BGRA, pitch = w * 4
}

fn capture_rect(x: i32, y: i32, w: i32, h: i32) -> Option<Shot> {
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(HWND::default());
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY).is_ok();
        let mut shot = None;
        if ok {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let lines = GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            if lines == h {
                shot = Some(Shot { w: w as u32, h: h as u32, bgra: buf });
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
        shot
    }
}

fn screen_size() -> (i32, i32) {
    unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        )
    }
}

fn shots_dir() -> std::path::PathBuf {
    let base = std::env::var("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Pictures").join("Capturas de Tela")
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Encode a capture as PNG with WIC (the original's `EncodePng`:
/// `IWICImagingFactory` + PNG encoder, 32bppBGRA frame) and write
/// it to `path`. Returns `true` on success.
fn encode_png(shot: &Shot, path: &std::path::Path) -> bool {
    unsafe {
        let wic: IWICImagingFactory =
            match CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
                Ok(f) => f,
                Err(_) => return false,
            };
        let wb = match wic.CreateBitmapFromMemory(
            shot.w,
            shot.h,
            &GUID_WICPixelFormat32bppBGRA,
            shot.w * 4,
            &shot.bgra,
        ) {
            Ok(b) => b,
            Err(_) => return false,
        };
        let stream = match wic.CreateStream() {
            Ok(s) => s,
            Err(_) => return false,
        };
        let pw = wide_z(&path.to_string_lossy());
        if stream.InitializeFromFilename(PCWSTR(pw.as_ptr()), GENERIC_WRITE.0).is_err() {
            return false;
        }
        let enc = match wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if enc.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut fe_opt: Option<IWICBitmapFrameEncode> = None;
        if enc.CreateNewFrame(&mut fe_opt, std::ptr::null_mut()).is_err() {
            return false;
        }
        let Some(fe) = fe_opt else {
            return false;
        };
        if fe.Initialize(None).is_err() {
            return false;
        }
        if fe.SetSize(shot.w, shot.h).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        if fe.SetPixelFormat(&mut fmt).is_err() {
            return false;
        }
        if fe.WriteSource(&wb, std::ptr::null()).is_err() {
            return false;
        }
        fe.Commit().is_ok() && enc.Commit().is_ok()
    }
}

/// Save the capture as PNG in the Screenshots folder, with the
/// original's file name (`Captura de Tela YYYY-MM-DD às
/// HH.MM.SS.png`).
fn save_png(shot: &Shot) -> Option<std::path::PathBuf> {
    let dir = shots_dir();
    let _ = std::fs::create_dir_all(&dir);
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    let mut n = 0;
    loop {
        let name = if n == 0 {
            format!(
                "Captura de Tela {:04}-{:02}-{:02} às {:02}.{:02}.{:02}.png",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
            )
        } else {
            format!(
                "Captura de Tela {:04}-{:02}-{:02} às {:02}.{:02}.{:02} {}.png",
                st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, n + 1
            )
        };
        let path = dir.join(name);
        if !path.exists() {
            if encode_png(shot, &path) {
                return Some(path);
            }
            return None;
        }
        n += 1;
    }
}

/// Copy the capture to the clipboard as `CF_DIB` plus the
/// registered `"PNG"` format (the original's `ToClipboard`).
fn copy_to_clipboard(shot: &Shot) -> bool {
    // PNG bytes first (via a temp file, then read back).
    let tmp = std::env::temp_dir().join("c-theme-captura-clipboard.png");
    let png: Vec<u8> = if encode_png(shot, &tmp) {
        std::fs::read(&tmp).unwrap_or_default()
    } else {
        Vec::new()
    };
    let _ = std::fs::remove_file(&tmp);
    let w = shot.w as i32;
    let h = shot.h as i32;
    let row_bytes = (shot.w * 4) as usize;
    unsafe {
        let mut ok = false;
        for _ in 0..10 {
            if OpenClipboard(hwnd()).is_ok() {
                ok = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !ok {
            return false;
        }
        let _ = EmptyClipboard();
        // CF_DIB: BITMAPINFOHEADER + bottom-up pixels.
        let dib_size = 40usize + row_bytes * h as usize;
        if let Ok(hdib) = GlobalAlloc(GMEM_MOVEABLE, dib_size) {
            let p = GlobalLock(hdib);
            if !p.is_null() {
                let hdr = p as *mut u8;
                std::ptr::write_bytes(hdr, 0, 40);
                std::ptr::write_unaligned(hdr as *mut u32, 40u32);
                std::ptr::write_unaligned(hdr.add(4) as *mut i32, w);
                std::ptr::write_unaligned(hdr.add(8) as *mut i32, h);
                std::ptr::write_unaligned(hdr.add(12) as *mut u16, 1);
                std::ptr::write_unaligned(hdr.add(14) as *mut u16, 32);
                std::ptr::write_unaligned(hdr.add(16) as *mut u32, 0); // BI_RGB
                std::ptr::write_unaligned(hdr.add(20) as *mut u32, (row_bytes * h as usize) as u32);
                let px = hdr.add(40);
                for row in (0..h).rev() {
                    let off = row as usize * row_bytes;
                    std::ptr::copy_nonoverlapping(
                        shot.bgra.as_ptr().add(off),
                        px.add(((h - 1 - row) as usize) * row_bytes),
                        row_bytes,
                    );
                }
                let _ = GlobalUnlock(hdib);
                if SetClipboardData(CF_DIB.0 as u32, HANDLE(hdib.0)).is_err() {
                    let _ = GlobalFree(hdib);
                }
            } else {
                let _ = GlobalFree(hdib);
            }
        }
        // Registered "PNG" format.
        if !png.is_empty() {
            let fmt = RegisterClipboardFormatW(w!("PNG"));
            if fmt != 0 {
                if let Ok(hpng) = GlobalAlloc(GMEM_MOVEABLE, png.len()) {
                    let p = GlobalLock(hpng);
                    if !p.is_null() {
                        std::ptr::copy_nonoverlapping(png.as_ptr(), p as *mut u8, png.len());
                        let _ = GlobalUnlock(hpng);
                        if SetClipboardData(fmt, HANDLE(hpng.0)).is_err() {
                            let _ = GlobalFree(hpng);
                        }
                    } else {
                        let _ = GlobalFree(hpng);
                    }
                }
            }
        }
        let _ = CloseClipboard();
        true
    }
}

// --- window capture ------------------------------------------------------------

/// Capture one top-level window with `PrintWindow`
/// (`PW_RENDERFULLCONTENT`, so DWM-composited / Direct2D content
/// is rendered into the bitmap); falls back to a screen `BitBlt`
/// of the window rectangle when `PrintWindow` fails. Returns
/// `None` for minimized windows.
fn capture_window(target: HWND) -> Option<Shot> {
    unsafe {
        if IsIconic(target).as_bool() {
            return None;
        }
        let mut rc = RECT::default();
        if GetWindowRect(target, &mut rc).is_err() {
            return None;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(HWND::default());
        if screen.is_invalid() {
            return None;
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        // `PrintWindow` lives in `Win32::Storage::Xps` in windows
        // 0.58; `PW_RENDERFULLCONTENT` (= 2) renders the full
        // composited content instead of only the client area.
        let mut ok = PrintWindow(target, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        if !ok {
            // Fallback: copy the window's screen rectangle.
            ok = BitBlt(mem, 0, 0, w, h, screen, rc.left, rc.top, SRCCOPY).is_ok();
        }
        let mut shot = None;
        if ok {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let lines = GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            if lines == h {
                shot = Some(Shot { w: w as u32, h: h as u32, bgra: buf });
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
        shot
    }
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    unsafe {
        let list = &mut *(lparam.0 as *mut Vec<(isize, String)>);
        if IsWindowVisible(hwnd).as_bool() && hwnd != GHWND && hwnd != OV_HWND {
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n > 0 {
                let title = String::from_utf16_lossy(&buf[..n as usize]);
                list.push((hwnd.0 as isize, title));
            }
        }
        BOOL::from(true)
    }
}

/// Visible top-level windows with a title, for the window picker.
fn enum_windows() -> Vec<(isize, String)> {
    let mut list: Vec<(isize, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_windows_proc), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Show the window picker (popup menu with the visible windows)
/// and capture the chosen window.
fn pick_window_and_capture() {
    let wins = enum_windows();
    if wins.is_empty() {
        if has_state() {
            state().status = "Nenhuma janela encontrada.".to_string();
            invalidate();
        }
        return;
    }
    unsafe {
        let menu = CreatePopupMenu().unwrap_or_default();
        if menu.is_invalid() {
            return;
        }
        for (i, (_, title)) in wins.iter().enumerate() {
            let label: String = title.chars().take(60).collect();
            let wlabel = wide_z(&label);
            let _ = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(wlabel.as_ptr()));
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd(), None);
        let _ = DestroyMenu(menu);
        let idx = cmd.0 as usize;
        if idx >= 1 && idx <= wins.len() {
            let target = HWND(wins[idx - 1].0 as *mut _);
            match capture_window(target) {
                Some(shot) => {
                    let title = wins[idx - 1].1.clone();
                    let copied = copy_to_clipboard(&shot);
                    if has_state() {
                        let st = state();
                        st.status = format!(
                            "Janela \"{}\" {}x{} — copiado para a área de transferência: {}.",
                            title,
                            shot.w,
                            shot.h,
                            if copied { "sim" } else { "não" }
                        );
                        st.shot = Some(shot);
                        st.shot_gen += 1;
                        invalidate();
                    }
                }
                None => {
                    if has_state() {
                        state().status = "Falha na captura da janela.".to_string();
                        invalidate();
                    }
                }
            }
        }
    }
}

// --- UI state ------------------------------------------------------------------
struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    shot: Option<Shot>,
    bitmap: Option<ID2D1Bitmap>,
    bitmap_gen: u64,
    shot_gen: u64,
    status: String,
    last_saved: String,
}

struct UiCell(UnsafeCell<Option<UiState>>);
// SAFETY: only the UI thread touches the state, like the C++ globals.
unsafe impl Sync for UiCell {}
static G: OnceLock<UiCell> = OnceLock::new();
static mut GHWND: HWND = HWND(std::ptr::null_mut());
static mut OV_HWND: HWND = HWND(std::ptr::null_mut());
static mut OV_START: POINT = POINT { x: 0, y: 0 };
static mut OV_CUR: POINT = POINT { x: 0, y: 0 };
static mut OV_DOWN: bool = false;

fn g_cell() -> &'static UnsafeCell<Option<UiState>> {
    &G.get_or_init(|| UiCell(UnsafeCell::new(None))).0
}
fn state() -> &'static mut UiState {
    unsafe { (*g_cell().get()).as_mut().expect("captura ui not initialised") }
}
fn has_state() -> bool {
    unsafe { (*g_cell().get()).is_some() }
}
fn hwnd() -> HWND {
    unsafe { GHWND }
}
fn invalidate() {
    unsafe {
        let _ = InvalidateRect(hwnd(), None, BOOL::from(false));
    }
}

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn in_rect(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}
fn text_format(st: &mut UiState, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let f = unsafe {
        st.dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )
    }
    .ok()?;
    st.fonts.insert(key, f.clone());
    Some(f)
}
fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    text: &str,
    r: &D2D_RECT_F,
    size: f32,
    bold: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, bold) else { return };
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(valign);
    }
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}
fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.FillRectangle(r, &br) };
}
fn fill_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.FillRoundedRectangle(&rr, &br) };
}
fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe {
        rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
    }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

struct Pal {
    bg: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    preview_bg: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        preview_bg: rgb(30, 30, 34),
    }
}

fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: cw as u32, height: ch as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { st.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match &st.rt {
        Some(rt) => rt.clone(),
        None => return,
    };
    // (re)create the preview bitmap when a new shot arrived
    if st.bitmap_gen != st.shot_gen {
        st.bitmap = None;
        if let Some(shot) = &st.shot {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = unsafe {
                rt.CreateBitmap(
                    D2D_SIZE_U { width: shot.w, height: shot.h },
                    Some(shot.bgra.as_ptr() as *const _),
                    shot.w * 4,
                    &props,
                )
            };
            st.bitmap = bmp.ok();
        }
        st.bitmap_gen = st.shot_gen;
    }
    let p = pal();
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&p.bg)) };
    // toolbar
    let cap = rect(16.0, 12.0, 130.0, 48.0);
    fill_rounded(&rt, &cap, 8.0, &p.accent);
    draw_text(&rt, st, "Capturar", &cap, 14.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let sel = rect(142.0, 12.0, 256.0, 48.0);
    fill_rounded(&rt, &sel, 8.0, &p.chip_bg);
    draw_text(&rt, st, "Seleção", &sel, 14.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let win = rect(268.0, 12.0, 382.0, 48.0);
    fill_rounded(&rt, &win, 8.0, &p.chip_bg);
    draw_text(&rt, st, "Janela", &win, 14.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let save = rect(394.0, 12.0, 508.0, 48.0);
    let has_shot = st.shot.is_some();
    let save_col = if has_shot { p.chip_bg } else { rgba(0, 0, 0, 0.05) };
    fill_rounded(&rt, &save, 8.0, &save_col);
    draw_text(&rt, st, "Salvar", &save, 14.0, false, if has_shot { &p.text } else { &p.sub }, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let status = st.status.clone();
    draw_text(&rt, st, &status, &rect(524.0, 12.0, cw - 16.0, 48.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_line(&rt, 16.0, 60.0, cw - 16.0, 60.0, &p.line, 1.0);
    // preview
    let pv = rect(16.0, 72.0, cw - 16.0, ch - 52.0);
    fill_rounded(&rt, &pv, 10.0, &p.preview_bg);
    if let Some(bmp) = &st.bitmap {
        if let Some(shot) = &st.shot {
            let avail_w = pv.right - pv.left - 16.0;
            let avail_h = pv.bottom - pv.top - 16.0;
            let scale = (avail_w / shot.w as f32).min(avail_h / shot.h as f32).min(1.0);
            let dw = shot.w as f32 * scale;
            let dh = shot.h as f32 * scale;
            let dx = pv.left + (avail_w - dw) / 2.0 + 8.0;
            let dy = pv.top + (avail_h - dh) / 2.0 + 8.0;
            let dest = rect(dx, dy, dx + dw, dy + dh);
            unsafe {
                let _ = rt.DrawBitmap(bmp, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
        }
    } else if st.shot.is_some() {
        draw_text(&rt, st, "Não foi possível mostrar a pré-visualização.", &pv, 14.0, false, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    } else {
        draw_text(&rt, st, "Nenhuma captura ainda — clique em Capturar ou Seleção.", &pv, 14.0, false, &rgba(255, 255, 255, 0.7), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    if !st.last_saved.is_empty() {
        draw_text(&rt, st, &format!("Salvo em: {}", st.last_saved), &rect(16.0, ch - 44.0, cw - 16.0, ch - 12.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn do_capture_full() {
    let (sw, sh) = screen_size();
    let st = state();
    match capture_rect(0, 0, sw, sh) {
        Some(shot) => {
            let copied = copy_to_clipboard(&shot);
            st.status = format!(
                "Captura {}x{} — copiado para a área de transferência: {}.",
                shot.w,
                shot.h,
                if copied { "sim" } else { "não" }
            );
            st.shot = Some(shot);
            st.shot_gen += 1;
        }
        None => st.status = "Falha na captura.".to_string(),
    }
    invalidate();
}

fn do_save() {
    let st = state();
    if let Some(shot) = &st.shot {
        match save_png(shot) {
            Some(p) => {
                st.last_saved = p.to_string_lossy().to_string();
                st.status = "Captura salva como PNG.".to_string();
            }
            None => st.status = "Falha ao salvar.".to_string(),
        }
    }
    invalidate();
}

fn open_overlay() {
    unsafe {
        let ov = OV_HWND;
        if ov.is_invalid() {
            return;
        }
        let (sw, sh) = screen_size();
        let _ = SetWindowPos(ov, HWND_TOPMOST, 0, 0, sw, sh, SWP_SHOWWINDOW);
        let _ = SetLayeredWindowAttributes(ov, COLORREF(0), 90, LWA_ALPHA);
        let _ = ShowWindow(ov, SW_SHOW);
        let _ = SetForegroundWindow(ov);
    }
}

fn on_click(x: f32, y: f32) {
    if in_rect(&rect(16.0, 12.0, 130.0, 48.0), x, y) {
        do_capture_full();
    } else if in_rect(&rect(142.0, 12.0, 256.0, 48.0), x, y) {
        open_overlay();
    } else if in_rect(&rect(268.0, 12.0, 382.0, 48.0), x, y) {
        pick_window_and_capture();
    } else if in_rect(&rect(394.0, 12.0, 508.0, 48.0), x, y) {
        do_save();
    }
}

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
        // overlay window class (fullscreen dim + drag-select)
        let owc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_CROSS)?,
            lpszClassName: OVERLAY_CLASS,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassExW(&owc);
        let hwnd0 = CreateWindowExW(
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
        GHWND = hwnd0;
        let (sw, sh) = screen_size();
        let ov = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            OVERLAY_CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            sw,
            sh,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        OV_HWND = ov;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        *g_cell().get() = Some(UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            shot: None,
            bitmap: None,
            bitmap_gen: 0,
            shot_gen: 0,
            status: "Pronto.".to_string(),
            last_saved: String::new(),
        });
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_LBUTTONDOWN => {
                let (x, y) = mouse_xy(lparam);
                OV_START = POINT { x: x as i32, y: y as i32 };
                OV_CUR = OV_START;
                OV_DOWN = true;
                let _ = SetCapture(hwnd);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if OV_DOWN {
                    let (x, y) = mouse_xy(lparam);
                    OV_CUR = POINT { x: x as i32, y: y as i32 };
                    let _ = InvalidateRect(hwnd, None, BOOL::from(false));
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if OV_DOWN {
                    OV_DOWN = false;
                    let _ = ReleaseCapture();
                    let x0 = OV_START.x.min(OV_CUR.x);
                    let y0 = OV_START.y.min(OV_CUR.y);
                    let x1 = OV_START.x.max(OV_CUR.x);
                    let y1 = OV_START.y.max(OV_CUR.y);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    if x1 - x0 >= 4 && y1 - y0 >= 4 {
                        if let Some(shot) = capture_rect(x0, y0, x1 - x0, y1 - y0) {
                            if has_state() {
                                let st = state();
                                let copied = copy_to_clipboard(&shot);
                                st.status = format!(
                                    "Seleção {}x{} — copiado para a área de transferência: {}.",
                                    shot.w,
                                    shot.h,
                                    if copied { "sim" } else { "não" }
                                );
                                st.shot = Some(shot);
                                st.shot_gen += 1;
                                invalidate();
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 as u32 == 0x1B {
                    OV_DOWN = false;
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let x0 = OV_START.x.min(OV_CUR.x);
                let y0 = OV_START.y.min(OV_CUR.y);
                let x1 = OV_START.x.max(OV_CUR.x);
                let y1 = OV_START.y.max(OV_CUR.y);
                if OV_DOWN && x1 > x0 && y1 > y0 {
                    let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FFFFFF));
                    let old_pen = SelectObject(hdc, pen);
                    let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                    let _ = Rectangle(hdc, x0, y0, x1, y1);
                    SelectObject(hdc, old_brush);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(pen);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                if has_state() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    render(hwnd);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                if has_state() {
                    let st = state();
                    if let Some(rt) = &st.rt {
                        let w = (lparam.0 as u32 & 0xffff) as u32;
                        let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                        let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                    invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if has_state() {
                    state().rt = None;
                    invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    on_click(x, y);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
