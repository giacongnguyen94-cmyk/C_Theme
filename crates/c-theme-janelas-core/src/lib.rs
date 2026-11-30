//! `c-theme-janelas-core` — shared title-bar painting (rlib).
//!
//! Extracted from `c-theme-janelas` (`macjanela::Paint` / `Paint(Info*)`
//! in `src/janelas/macjanela.cpp`) so that both consumers can link it:
//! the `c-theme-janelas` `cdylib` (which subclasses windows and paints
//! on `WM_NCPAINT` / `WM_PAINT`) and the `c-theme-titulos` binary (which
//! cannot link a `cdylib` and previously stubbed the same work with
//! `unimplemented!`).
//!
//! Two entry points, both real on Windows:
//! - [`paint`] — the traffic lights drawn with GDI into the window's
//!   own DC, at the `LightsLayout` positions (`macjanela.cpp:406-413`).
//!   This is what the subclassed window itself shows.
//! - [`paint_title_bar_overlay`] — the full overlay of the C++
//!   `Paint(Info*)` for the plain captioned-window case: a layered
//!   overlay window owned by the target, rendered with Direct2D into
//!   a 32 bpp DIB and published with `UpdateLayeredWindow` — caption
//!   fill in the DWM colorization colour, the three traffic lights
//!   (lit when the window is foreground, grey when inactive, with the
//!   gel gloss highlight and ring), and the window title in DirectWrite.
//!   The custom-colour / chunk / seta / DComp-strip branches of the
//!   C++ `Paint` need the per-window `Info` state, which is not ported,
//!   so they are not rendered here; the plain captioned case — the one
//!   `c-theme-titulos` meets on the foreground hook — is complete.
//!
//! All Win32 failures are silent no-ops (a missing factory, a dead
//! window, a failed DIB): painting must never crash the host process
//! or the title-bars helper. There is no `unimplemented!` in this crate.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    ID2D1Factory,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_POINT_2F,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_WORD_WRAPPING_NO_WRAP,
    IDWriteFactory,
};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreatePen, CreateSolidBrush, DeleteDC,
    DeleteObject, Ellipse, GetWindowDC, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HDC, HGDIOBJ, PS_SOLID,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextW, IsIconic, IsWindow, IsZoomed, RegisterClassExW, ShowWindow,
    UpdateLayeredWindow, GWL_STYLE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
};
use windows::core::{w, PCWSTR};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn settings_text() -> String {
    let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    p.push("Shell");
    p.push("ajustes.txt");
    std::fs::read_to_string(p).unwrap_or_default()
}

fn setting(key: &str, def: &str) -> String {
    for line in settings_text().lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                return v.trim().to_string();
            }
        }
    }
    def.to_string()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

static DARK_CACHE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();
static TAHOE_CACHE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();

/// `macjanela::Dark()` — dark mode (registry, 2 s cache).
fn dark() -> bool {
    let mut c = DARK_CACHE.get_or_init(|| Mutex::new((false, 0))).lock().unwrap();
    if now_ms() - c.1 > 2000 {
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let name = wide("AppsUseLightTheme");
        let mut v: u32 = 1;
        let mut cb = 4u32;
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut core::ffi::c_void),
                Some(&mut cb),
            )
        };
        let is_dark = r == windows::Win32::Foundation::ERROR_SUCCESS && v == 0;
        *c = (is_dark, now_ms());
    }
    c.0
}

/// `macjanela::TemaTahoe()` — the Tahoe theme is on (3 s cache).
fn tema_tahoe() -> bool {
    let mut c = TAHOE_CACHE.get_or_init(|| Mutex::new((false, 0))).lock().unwrap();
    if now_ms() - c.1 > 3000 {
        let v = setting("liquid_glass", "1") != "0";
        *c = (v, now_ms());
    }
    c.0
}

/// `macjanela::CapColor()` — the caption colour (DWM colorization).
fn cap_color() -> COLORREF {
    let mut color = 0u32;
    let mut opaque = BOOL(0);
    unsafe {
        if DwmGetColorizationColor(&mut color, &mut opaque).is_ok() {
            return COLORREF(color);
        }
    }
    if dark() {
        COLORREF(0x1E1E1E)
    } else {
        COLORREF(0xF5F5F5)
    }
}

fn colorref_f(c: COLORREF) -> (f32, f32, f32) {
    let v = c.0;
    (
        (v & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        ((v >> 16) & 0xFF) as f32 / 255.0,
    )
}

/// `macjanela::CornerRadius(scale)` — the corner radius in px
/// (16 tahoe / 12 else × scale).
fn corner_radius(scale: f32) -> f32 {
    (if tema_tahoe() { 16.0 } else { 12.0 }) * scale
}

/// `LightsLayout` (`macjanela.cpp:406-413`) for a plain captioned
/// window: `(lx0, pitch, radius)` in DIP. The `WinAppInset` of 4 DIP
/// applies (not custom/tool/own/unified/leopard).
fn lights_layout() -> (f32, f32, f32) {
    let lx0 = if tema_tahoe() { 16.0 } else { 19.0 } + 4.0;
    (lx0, 23.0, 7.0)
}

fn caption_h_px(h: HWND) -> i32 {
    let mut wr = RECT::default();
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetWindowRect(h, &mut wr).is_err() {
            return 28;
        }
        let _ = ClientToScreen(h, &mut pt);
    }
    (pt.y - wr.top).max(18)
}

/// Draw the three traffic lights into `dc` (GDI), at the
/// `LightsLayout` positions (`macjanela.cpp:Paint`, lights loop).
/// Colours: close `(1.0, 0.373, 0.341)`, min `(0.996, 0.737,
/// 0.18)`, max `(0.157, 0.784, 0.251)`; inactive windows get a
/// translucent grey (GDI has no alpha, so a flat grey
/// approximation). The `semaforo::Gloss` highlight is skipped —
/// the gel bitmap renderer is not ported.
pub fn draw_lights_gdi(dc: HDC, h: HWND) {
    let sc = unsafe { GetDpiForWindow(h) as f32 / 96.0 };
    let cap = caption_h_px(h) as f32;
    let (lx0, pitch, lr) = lights_layout();
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    let can = [
        true,
        (style & WS_MINIMIZEBOX.0 as i32) != 0,
        (style & WS_MAXIMIZEBOX.0 as i32) != 0,
    ];
    let active = unsafe { GetForegroundWindow() == h };
    let lit_colors: [u32; 3] = [0x0057_5FFF, 0x002E_BCFE, 0x0040_C828];
    let unlit: u32 = if dark() { 0x004F_4F4F } else { 0x00C9_C9C9 };
    let ring: u32 = if dark() { 0x002E_2E2E } else { 0x00D8_D8D8 };
    let cy = (cap / 2.0).round() as i32;
    for k in 0..3 {
        let cx = ((lx0 + k as f32 * pitch) * sc).round() as i32;
        let r = (lr * sc).round().max(1.0) as i32;
        let fill = if active && can[k] { lit_colors[k] } else { unlit };
        unsafe {
            let br = CreateSolidBrush(COLORREF(fill));
            let pen = CreatePen(PS_SOLID, 1, COLORREF(ring));
            let old_br = SelectObject(dc, HGDIOBJ(br.0));
            let old_pen = SelectObject(dc, HGDIOBJ(pen.0));
            let _ = Ellipse(dc, cx - r, cy - r, cx + r, cy + r);
            let _ = SelectObject(dc, old_br);
            let _ = SelectObject(dc, old_pen);
            let _ = DeleteObject(HGDIOBJ(br.0));
            let _ = DeleteObject(HGDIOBJ(pen.0));
        }
    }
}

/// `macjanela::Paint(h)` — paint the title-bar overlay.
///
/// The C++ `Paint(Info*)` renders the whole overlay (caption
/// fill, strip images, title text) with Direct2D into a layered
/// overlay window — that needs the unported `Info` (overlay,
/// custom colours, chunk/seta images). What is real here is the
/// part the subclassed window itself shows: the three traffic
/// lights, drawn with GDI into the window DC at the
/// `LightsLayout` positions (see `draw_lights_gdi`).
pub fn paint(h: HWND) {
    let dc = unsafe { GetWindowDC(h) };
    if dc.is_invalid() {
        return;
    }
    draw_lights_gdi(dc, h);
    unsafe {
        let _ = ReleaseDC(h, dc);
    }
}

// ---------------------------------------------------------------------------
// Layered Direct2D overlay (`paint_title_bar_overlay`)
// ---------------------------------------------------------------------------

/// Per-target overlay windows, keyed by the target `HWND` raw value.
/// Stored as raw `isize` values because `HWND` is not `Send` in
/// windows 0.58. The overlay is created owned by its target, so
/// Windows destroys it automatically when the target dies; a stale
/// map entry is detected with `IsWindow` and recreated on the next
/// paint.
static OVERLAYS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();

fn overlays() -> &'static Mutex<HashMap<isize, isize>> {
    OVERLAYS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn overlay_class() -> PCWSTR {
    w!("C_ThemeJanelaOverlay")
}

unsafe extern "system" fn overlay_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn register_overlay_class() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_proc),
            hInstance: hinst.into(),
            lpszClassName: overlay_class(),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
    });
}

/// Get (creating if needed) the layered overlay window owned by `h`.
/// Returns `None` when the window cannot be created.
fn overlay_window(h: HWND) -> Option<HWND> {
    let key = h.0 as isize;
    {
        let map = overlays().lock().unwrap();
        if let Some(&ov) = map.get(&key) {
            let ovh = HWND(ov as *mut core::ffi::c_void);
            if unsafe { IsWindow(ovh).as_bool() } {
                return Some(ovh);
            }
        }
    }
    register_overlay_class();
    let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let ov = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            overlay_class(),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            h,
            None,
            hinst,
            None,
        )
        .ok()?
    };
    overlays().lock().unwrap().insert(key, ov.0 as isize);
    Some(ov)
}

fn hide_overlay(h: HWND) {
    let key = h.0 as isize;
    let ov = overlays().lock().unwrap().get(&key).copied();
    if let Some(ov) = ov {
        unsafe {
            let _ = ShowWindow(HWND(ov as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

/// Render one caption strip into the memory DC `mem` (a 32 bpp
/// top-down DIB of `w` × `h_px` px), in DIP coordinates
/// (`W` × `H`). Mirrors the plain captioned-window branch of the C++
/// `Paint(Info*)`: caption fill, traffic lights, title text.
/// Returns `false` when a Direct2D/DirectWrite step failed, in which
/// case the caller keeps the overlay's previous frame.
#[allow(clippy::too_many_arguments)]
fn render_strip(
    mem: HDC,
    w: i32,
    h_px: i32,
    sc: f32,
    active: bool,
    is_dark: bool,
    zoomed: bool,
    title: &[u16],
) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let fac: ID2D1Factory = match D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let dw: IDWriteFactory = match DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * sc,
            dpiY: 96.0 * sc,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let Ok(dcrt) = fac.CreateDCRenderTarget(&props) else {
            return false;
        };
        let rc = RECT { left: 0, top: 0, right: w, bottom: h_px };
        if dcrt.BindDC(mem, &rc).is_err() {
            return false;
        }
        let Ok(br) = dcrt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)
        else {
            return false;
        };
        let set = |r: f32, g: f32, b: f32, a: f32| {
            br.SetColor(&D2D1_COLOR_F { r, g, b, a });
        };
        let w_dip = w as f32 / sc;
        let h_dip = h_px as f32 / sc;
        dcrt.BeginDraw();
        dcrt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
        // Caption fill (`CapColor`, rounded top corners like the C++
        // `FillRoundedRectangle(RectF(0, 0, W, H + R + 1), R, R)`).
        let (cr, cg, cb) = colorref_f(cap_color());
        set(cr, cg, cb, 1.0);
        let r = if zoomed { 0.0 } else { corner_radius(sc) / sc };
        dcrt.FillRoundedRectangle(
            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.0, top: 0.0, right: w_dip, bottom: h_dip + r + 1.0 },
                radiusX: r,
                radiusY: r,
            },
            &br,
        );
        // Traffic lights (`macjanela.cpp:Paint`, lights loop).
        let (lx0, pitch, lr) = lights_layout();
        let cy = h_dip / 2.0;
        let on: [(f32, f32, f32); 3] = [
            (1.0, 0.373, 0.341),
            (0.996, 0.737, 0.18),
            (0.157, 0.784, 0.251),
        ];
        for k in 0..3 {
            let cx = lx0 + k as f32 * pitch;
            let lit = active;
            if lit {
                let (lr_, lg, lb) = on[k];
                set(lr_, lg, lb, 1.0);
            } else if is_dark {
                set(1.0, 1.0, 1.0, 0.22);
            } else {
                set(0.0, 0.0, 0.0, 0.18);
            }
            dcrt.FillEllipse(
                &D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: lr, radiusY: lr },
                &br,
            );
            // Gel gloss highlight (`semaforo::Gloss`): a translucent
            // white ellipse on the upper half of the light.
            if lit {
                set(1.0, 1.0, 1.0, 0.45);
                dcrt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy - lr * 0.3 },
                        radiusX: lr * 0.55,
                        radiusY: lr * 0.32,
                    },
                    &br,
                );
            }
            // Ring.
            set(0.0, 0.0, 0.0, 0.12);
            dcrt.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: lr - 0.25,
                    radiusY: lr - 0.25,
                },
                &br,
                0.5,
                None,
            );
        }
        // Title text (`macjanela.cpp:Paint`: `DrawTextW(t, g_tf,
        // RectF(80, 0, W - 80, H), b)`; white/black with the
        // active/inactive alpha of the C++).
        if !title.is_empty() {
            let tf = dw.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.0,
                w!("en-US"),
            );
            if let Ok(tf) = tf {
                let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let a = if active { 0.85 } else { 0.40 };
                if is_dark {
                    set(1.0, 1.0, 1.0, a);
                } else {
                    set(0.0, 0.0, 0.0, a);
                }
                dcrt.DrawText(
                    title,
                    &tf,
                    &D2D_RECT_F { left: 80.0, top: 0.0, right: w_dip - 80.0, bottom: h_dip },
                    &br,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        dcrt.EndDraw(None, None).is_ok()
    }
}

/// `janelas::Start()` / `macjanela::Paint` as seen from
/// `c-theme-titulos`: paint the title-bar overlay for the foreground
/// window `h`.
///
/// Creates (once per target) a layered overlay window owned by `h`,
/// renders the caption strip with Direct2D into a 32 bpp DIB and
/// publishes it with `UpdateLayeredWindow` — the same mechanism as
/// the C++ `Paint(Info*)` for a plain captioned window. Minimized
/// windows and windows without a caption (`cap < 18`, the
/// `Candidate` threshold) get their overlay hidden instead. Dead
/// windows are a no-op. Never panics, never blocks on failure.
pub fn paint_title_bar_overlay(h: HWND) {
    if h.is_invalid() || unsafe { !IsWindow(h).as_bool() } {
        return;
    }
    // Minimized windows show no caption: hide the overlay.
    if unsafe { IsIconic(h).as_bool() } {
        hide_overlay(h);
        return;
    }
    let mut wr = RECT::default();
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetWindowRect(h, &mut wr).is_err() {
            return;
        }
        let _ = ClientToScreen(h, &mut pt);
    }
    let cap_h = pt.y - wr.top;
    if cap_h < 18 {
        hide_overlay(h);
        return;
    }
    let (x, y, w, h_px) = (wr.left, wr.top, wr.right - wr.left, cap_h);
    if w <= 0 || h_px <= 0 {
        hide_overlay(h);
        return;
    }
    let Some(ov) = overlay_window(h) else {
        return;
    };
    let sc = unsafe { GetDpiForWindow(h) as f32 / 96.0 };
    let active = unsafe { GetForegroundWindow() == h };
    let is_dark = dark();
    let zoomed = unsafe { IsZoomed(h).as_bool() };
    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(h, &mut title_buf) };
    let title: &[u16] = if title_len > 0 {
        &title_buf[..(title_len as usize).min(256)]
    } else {
        &[]
    };
    unsafe {
        let screen = GetWindowDC(HWND::default());
        if screen.is_invalid() {
            return;
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_invalid() {
            let _ = ReleaseDC(HWND::default(), screen);
            return;
        }
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h_px,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let bmp = match CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) => b,
            Err(_) => {
                let _ = DeleteDC(mem);
                let _ = ReleaseDC(HWND::default(), screen);
                return;
            }
        };
        let old = SelectObject(mem, HGDIOBJ(bmp.0));
        let ok = render_strip(mem, w, h_px, sc, active, is_dark, zoomed, title);
        if ok {
            let dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h_px };
            let src = POINT { x: 0, y: 0 };
            let bf = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                ov,
                screen,
                Some(&dst),
                Some(&size),
                mem,
                Some(&src),
                COLORREF(0),
                Some(&bf),
                ULW_ALPHA,
            );
            let _ = ShowWindow(ov, SW_SHOWNOACTIVATE);
        }
        let _ = SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
    }
}

/// Drop the overlay window owned by `h`, if one exists (e.g. the
/// target was subclassed away). The overlay is also destroyed
/// automatically by Windows when its owner dies.
pub fn drop_overlay(h: HWND) {
    let key = h.0 as isize;
    let ov = overlays().lock().unwrap().remove(&key);
    if let Some(ov) = ov {
        unsafe {
            let _ = DestroyWindow(HWND(ov as *mut core::ffi::c_void));
        }
    }
}
