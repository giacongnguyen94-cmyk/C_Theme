//! Port of `src/janelas/macjanela.cpp` (`C_ThemeWindow.dll`).
//!
//! Subclasses top-level windows and draws the Mac traffic lights +
//! title-bar overlay. The subclassing, the hung-app watcher, the
//! theme caches and the corner overlay windows are ported; the
//! Direct2D painting, the DirectComposition strip and the IAT patch
//! are stubbed.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateRoundRectRgn, GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClassNameW, GetPropW, GetWindowLongW, GetWindowRect, IsHungAppWindow,
    IsWindowVisible, RegisterWindowMessageW, SetPropW, ShowWindow,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HTCAPTION, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, MSG, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WM_NCPAINT, WM_PAINT, WM_SHOWWINDOW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_THICKFRAME,
};
use windows::core::PCWSTR;

/// The subclass id (`0x4D41434A` = "MACJ").
pub const SUBCLASS_ID: usize = 0x4D41434A;

/// The window props.
pub const PROP_MACJANELA: &str = "MacJanela";
pub const PROP_LEVE: &str = "MacJanelaLeve";

/// `Mode` — 1 = captioned window, 2 = Chromium custom bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Captioned = 1,
    Chromium = 2,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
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

static DARK_CACHE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();
static TAHOE_CACHE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();
static GOLDEN_CACHE: OnceLock<Mutex<(bool, u64)>> = OnceLock::new();
static WATCHER_ON: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// `macjanela::Init()` — start the hung-app watcher.
pub fn init() {
    vigia_travadas();
}

/// `macjanela::Dark()` — dark mode (registry, 2 s cache).
pub fn dark() -> bool {
    let mut c = DARK_CACHE.get_or_init(|| Mutex::new((false, 0))).lock().unwrap();
    if now_ms() - c.1 > 2000 {
        let v = {
            let mut v: u32 = 1;
            let mut cb = 4u32;
            let r = unsafe {
                windows::Win32::System::Registry::RegGetValueW(
                    windows::Win32::System::Registry::HKEY_CURRENT_USER,
                    PCWSTR::from_raw(wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize").as_ptr()),
                    PCWSTR::from_raw(wide("AppsUseLightTheme").as_ptr()),
                    windows::Win32::System::Registry::RRF_RT_REG_DWORD,
                    None,
                    Some(&mut v as *mut u32 as *mut core::ffi::c_void),
                    Some(&mut cb),
                )
            };
            r == windows::Win32::Foundation::ERROR_SUCCESS && v == 0
        };
        *c = (v, now_ms());
    }
    c.0
}

/// `macjanela::TemaTahoe()` — the Tahoe theme is on (3 s cache).
pub fn tema_tahoe() -> bool {
    let mut c = TAHOE_CACHE.get_or_init(|| Mutex::new((false, 0))).lock().unwrap();
    if now_ms() - c.1 > 3000 {
        let v = setting("liquid_glass", "1") != "0";
        *c = (v, now_ms());
    }
    c.0
}

/// `macjanela::TemaGolden()` — the Golden Gate theme is on (3 s cache).
pub fn tema_golden() -> bool {
    let mut c = GOLDEN_CACHE.get_or_init(|| Mutex::new((false, 0))).lock().unwrap();
    if now_ms() - c.1 > 3000 {
        let v = setting("golden_gate", "0") == "1";
        *c = (v, now_ms());
    }
    c.0
}

/// `macjanela::CornerRadius(scale)` — the corner radius in px
/// (16 tahoe / 12 else × scale).
pub fn corner_radius(scale: f32) -> f32 {
    (if tema_tahoe() { 16.0 } else { 12.0 }) * scale
}

/// `macjanela::CapColor()` — the caption colour (DWM colorization).
pub fn cap_color() -> u32 {
    let mut color = 0u32;
    let mut opaque = windows::Win32::Foundation::BOOL(0);
    unsafe {
        if DwmGetColorizationColor(&mut color, &mut opaque).is_ok() {
            return color;
        }
    }
    if dark() { 0x1E1E1E } else { 0xF5F5F5 }
}

/// `macjanela::Velha()` — whether the loaded DLL is old (the
/// `GanchoMapa` generation is 0 or the map is missing).
pub fn velha() -> bool {
    // The map lives in the gancho crate; here we approximate by
    // checking the map file directly.
    let h = unsafe {
        windows::Win32::System::Memory::OpenFileMappingW(
            windows::Win32::System::Memory::FILE_MAP_READ.0,
            false,
            PCWSTR::from_raw(wide("Local\\C_ThemeGanchoMapa1").as_ptr()),
        )
    };
    match h {
        Ok(h) => {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(h) };
            false
        }
        Err(_) => true,
    }
}

/// `macjanela::VigiaTravadas()` — the 700 ms watcher that cloaks the
/// corner overlays of hung apps.
pub fn vigia_travadas() {
    if WATCHER_ON.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        // Find the corner overlay windows and hide the ones whose
        // owner is hung.
        let mut wins: Vec<HWND> = Vec::new();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::EnumWindows(
                Some(enum_corners),
                LPARAM(&mut wins as *mut Vec<HWND> as isize),
            );
        }
        for w in wins {
            let owner = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindow(w, GW_OWNER) }.unwrap_or_default();
            if owner != HWND::default() {
                let hung = unsafe { IsHungAppWindow(owner).as_bool() };
                unsafe {
                    let _ = ShowWindow(w, if hung { windows::Win32::UI::WindowsAndMessaging::SW_HIDE } else { SW_SHOWNOACTIVATE });
                }
            }
        }
    });
}

unsafe extern "system" fn enum_corners(h: HWND, l: LPARAM) -> windows::Win32::Foundation::BOOL {
    let wins = &mut *(l.0 as *mut Vec<HWND>);
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, &mut buf);
    if from_wide(&buf[..n as usize]) == "MacJanelaCanto" {
        wins.push(h);
    }
    windows::Win32::Foundation::BOOL(1)
}

/// `macjanela::PatchIat()` — patch the `PrintWindow` IAT entry in
/// `window-wobble_*` modules (stub: PE parsing + `VirtualProtect`).
pub fn patch_iat() {
    unimplemented!("Win32: macjanela::PatchIat (PE IAT)")
}

/// `macjanela::DcIniciar()` — start the DirectComposition title-bar
/// strip (stub).
pub fn dc_iniciar(_h: HWND) {
    unimplemented!("DirectComposition: macjanela::DcIniciar")
}

/// `macjanela::DcFaixa()` — draw the title-bar strip (stub).
pub fn dc_faixa(_h: HWND) {
    unimplemented!("DirectComposition: macjanela::DcFaixa")
}

/// `macjanela::DcSoltar()` — release the title-bar strip (stub).
pub fn dc_soltar(_h: HWND) {
    unimplemented!("DirectComposition: macjanela::DcSoltar")
}

/// `macjanela::Minis()` — the DWM thumbnails (stub).
pub fn minis(_h: HWND) {
    unimplemented!("DWM: macjanela::Minis")
}

/// `macjanela::RoundRgn(w, h, radius)` — a rounded-rect region
/// (squircle approximation via `CreateRoundRectRgn`).
pub fn round_rgn(w: i32, h: i32, radius: f32) -> windows::Win32::Graphics::Gdi::HRGN {
    let r = (radius * 2.0) as i32;
    unsafe { CreateRoundRectRgn(0, 0, w, h, r, r) }
}

/// `macjanela::Paint(h)` — paint the title-bar overlay (stub:
/// Direct2D).
pub fn paint(_h: HWND) {
    unimplemented!("Direct2D: macjanela::Paint")
}

/// `macjanela::UpdateCorners(h)` — position the corner overlay
/// windows for `h` (windows real; painting stubbed).
pub fn update_corners(h: HWND) {
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(h, &mut r).is_err() {
            return;
        }
    }
    let scale = unsafe { GetDpiForWindow(h) as f32 / 96.0 };
    let rad = corner_radius(scale) as i32;
    let cls = wide("MacJanelaCanto");
    let wc = windows::Win32::UI::WindowsAndMessaging::WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(corner_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: windows::Win32::Foundation::HINSTANCE::default(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&wc);
        // Four corners; each is a small topmost tool window owned by h.
        let corners = [
            (r.left, r.top),
            (r.right - rad, r.top),
            (r.left, r.bottom - rad),
            (r.right - rad, r.bottom - rad),
        ];
        for (x, y) in corners {
            let wnd = windows::Win32::UI::WindowsAndMessaging::CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW,
                PCWSTR::from_raw(cls.as_ptr()),
                PCWSTR::null(),
                windows::Win32::UI::WindowsAndMessaging::WS_POPUP,
                x, y, rad, rad,
                h,
                windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
                windows::Win32::Foundation::HINSTANCE::default(),
                None,
            );
            if let Ok(w) = wnd {
                let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            }
        }
    }
}

unsafe extern "system" fn corner_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => LRESULT(0),
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `macjanela::ModeOf(h)` — the mode for a window (1/2).
pub fn mode_of(h: HWND) -> i32 {
    if is_chromium(h) {
        Mode::Chromium as i32
    } else {
        Mode::Captioned as i32
    }
}

fn is_chromium(h: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    if from_wide(&buf[..n as usize]) != "Chrome_WidgetWin_1" {
        return false;
    }
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    if (style & WS_THICKFRAME.0 as i32) == 0 || (style & WS_MAXIMIZEBOX.0 as i32) == 0 {
        return false;
    }
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h, &mut r).is_err() } {
        return false;
    }
    (r.right - r.left) >= 300 && (r.bottom - r.top) >= 200
}

/// `macjanela::Candidate(h)` — 1 = captioned (cap ≥ 18), 2 = Chromium,
/// 0 = not a candidate.
pub fn candidate(h: HWND) -> i32 {
    if is_chromium(h) {
        return 2;
    }
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) };
    if (style & WS_CAPTION.0 as i32) == 0 {
        return 0;
    }
    // The caption height: client top minus window top ≥ 18.
    let mut wr = RECT::default();
    let mut cr = RECT::default();
    unsafe {
        if GetWindowRect(h, &mut wr).is_err() {
            return 0;
        }
        if windows::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut cr).is_err() {
            return 0;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(h, &mut pt);
        let cap = pt.y - wr.top;
        if cap >= 18 {
            1
        } else {
            0
        }
    }
}

fn msg_desfazer() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe {
        RegisterWindowMessageW(PCWSTR::from_raw(wide("MacJanelaDesfazer").as_ptr()))
    })
}

fn msg_ampliar() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe {
        RegisterWindowMessageW(PCWSTR::from_raw(wide("MacJanelaAmpliar").as_ptr()))
    })
}

/// Traffic-light hit test: the three circles at the top-left of the
/// caption (12 px diameter, 8 px gap, starting at x=12).
fn traffic_hit(h: HWND, pt: POINT) -> Option<u32> {
    let mut wr = RECT::default();
    unsafe {
        if GetWindowRect(h, &mut wr).is_err() {
            return None;
        }
    }
    let x = pt.x - wr.left;
    let y = pt.y - wr.top;
    if y < 4 || y > 24 {
        return None;
    }
    for i in 0..3 {
        let cx = 12 + i * 20 + 6;
        if (x - cx).abs() <= 6 {
            return Some(match i {
                0 => HTCLOSE,
                1 => HTMINBUTTON,
                _ => HTMAXBUTTON,
            });
        }
    }
    None
}

unsafe extern "system" fn subclass_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match m {
        WM_NCPAINT | WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let pt = POINT { x: (l.0 & 0xFFFF) as i32, y: ((l.0 >> 16) & 0xFFFF) as i32 };
            if let Some(ht) = traffic_hit(h, pt) {
                return LRESULT(ht as isize);
            }
            DefSubclassProc(h, m, w, l)
        }
        WM_NCLBUTTONDOWN => {
            let ht = w.0 as u32;
            match ht {
                HTCLOSE => {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                HTMINBUTTON => {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                HTMAXBUTTON => {
                    let style = GetWindowLongW(h, GWL_STYLE);
                    let _ = ShowWindow(h, if (style & WS_MAXIMIZE.0 as i32) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
                }
                _ => return DefSubclassProc(h, m, w, l),
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = RemoveWindowSubclass(h, Some(subclass_proc), SUBCLASS_ID);
            DefSubclassProc(h, m, w, l)
        }
        _ => {
            if m == msg_desfazer() {
                // Undo the Mac frame.
                let _ = RemoveWindowSubclass(h, Some(subclass_proc), SUBCLASS_ID);
                return LRESULT(0);
            }
            if m == msg_ampliar() {
                let _ = ShowWindow(h, SW_MAXIMIZE);
                return LRESULT(0);
            }
            DefSubclassProc(h, m, w, l)
        }
    }
}

fn consider_subclass(h: HWND) {
    if candidate(h) == 0 {
        return;
    }
    let prop = unsafe { GetPropW(h, PCWSTR::from_raw(wide(PROP_MACJANELA).as_ptr())) };
    if prop != windows::Win32::Foundation::HANDLE::default() {
        return;
    }
    unsafe {
        let _ = SetPropW(h, PCWSTR::from_raw(wide(PROP_MACJANELA).as_ptr()), windows::Win32::Foundation::HANDLE(1 as *mut core::ffi::c_void));
        let _ = SetWindowSubclass(h, Some(subclass_proc), SUBCLASS_ID, 0);
        update_corners(h);
    }
}

/// `macjanela::OnGetMessage(code, w, l)` — the `WH_GETMESSAGE` hook
/// body; returns `true` when the message was handled.
pub fn on_get_message(code: i32, _w: WPARAM, l: LPARAM) -> bool {
    if code < 0 {
        return false;
    }
    // HC_ACTION: lParam points to a MSG.
    let msg = unsafe { &*(l.0 as *const MSG) };
    match msg.message {
        WM_SHOWWINDOW | WM_CREATE => {
            // Only top-level windows without an owner.
            let owner = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindow(msg.hwnd, GW_OWNER) }.unwrap_or_default();
            if owner == HWND::default() && unsafe { IsWindowVisible(msg.hwnd).as_bool() } {
                consider_subclass(msg.hwnd);
            }
            false
        }
        _ => false,
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Graphics::Gdi::GetMonitorInfoW as _UnusedInfo;
pub use windows::Win32::Graphics::Gdi::MONITORINFO as _UnusedMi;
pub use windows::Win32::Graphics::Gdi::MonitorFromWindow as _UnusedMon;
pub use windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY as _UnusedPrim;
pub use std::sync::atomic::AtomicU64 as _UnusedU64;
pub use windows::Win32::UI::WindowsAndMessaging::HTCAPTION as _UnusedCap;
pub use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW as _UnusedTool;
