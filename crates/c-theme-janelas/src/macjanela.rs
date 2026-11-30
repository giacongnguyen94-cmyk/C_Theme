//! Port of `src/janelas/macjanela.cpp` (`C_ThemeWindow.dll`).
//!
//! Subclasses top-level windows and draws the Mac traffic lights +
//! title-bar overlay. The subclassing, the hung-app watcher, the
//! theme caches and the corner overlay windows are ported; the
//! Direct2D painting, the DirectComposition strip and the IAT patch
//! are stubbed.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, Ellipse, GetMonitorInfoW,
    GetWindowDC, MonitorFromWindow, ReleaseDC, SelectObject, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    PS_SOLID,
};
use windows::Win32::System::Memory::VirtualProtect;
use windows::Win32::System::ProcessStatus::{K32EnumProcessModules, K32GetModuleBaseNameW};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::Interface;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClassNameW, GetForegroundWindow, GetPropW, GetWindowLongW, GetWindowRect, IsHungAppWindow,
    IsWindowVisible, RegisterWindowMessageW, SetPropW, ShowWindow,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HTCAPTION, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, MSG, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_NCHITTEST, WM_NCLBUTTONDOWN,
    WM_NCPAINT, WM_PAINT, WM_SHOWWINDOW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_MAXIMIZE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_THICKFRAME,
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

/// The original `PrintWindow` saved by `patch_iat` (as a raw
/// address; `0` = not patched yet).
static PRINT_WINDOW_ORIG: AtomicUsize = AtomicUsize::new(0);

type PrintWindowFn = unsafe extern "system" fn(HWND, HDC, u32) -> BOOL;

/// `PrintWindowNosso` — the IAT replacement (`macjanela.cpp`):
/// calls the real `PrintWindow`, then draws the traffic lights into
/// the captured image (the C++ `DesenhaNossasNaFoto` also paints the
/// strip images; those need the unported `Info`, so only the lights
/// are drawn here).
unsafe extern "system" fn print_window_nosso(h: HWND, dc: HDC, flags: u32) -> BOOL {
    let orig = PRINT_WINDOW_ORIG.load(Ordering::Relaxed);
    let ok = if orig != 0 {
        let f: PrintWindowFn = unsafe { std::mem::transmute(orig as *mut std::ffi::c_void) };
        unsafe { f(h, dc, flags) }
    } else {
        BOOL(0)
    };
    if ok.as_bool() {
        draw_lights_gdi(dc, h);
    }
    ok
}

fn read_u16(base: *const u8, off: usize) -> u16 {
    unsafe { std::ptr::read_unaligned(base.add(off) as *const u16) }
}

fn read_u32(base: *const u8, off: usize) -> u32 {
    unsafe { std::ptr::read_unaligned(base.add(off) as *const u32) }
}

fn read_u64(base: *const u8, off: usize) -> u64 {
    unsafe { std::ptr::read_unaligned(base.add(off) as *const u64) }
}

/// `PatchIat(mod)` — patch the `PrintWindow` IAT entry in one
/// module (`macjanela.cpp:PatchIat`): manual PE parsing, `user32.dll`
/// import, `PrintWindow` by name, `VirtualProtect` +
/// `InterlockedExchangePointer` to `print_window_nosso`.
fn patch_iat_module(module: windows::Win32::Foundation::HMODULE) -> bool {
    let base = module.0 as *const u8;
    if base.is_null() || read_u16(base, 0) != 0x5A4D {
        return false;
    }
    let lfanew = read_u32(base, 0x3C) as usize;
    if lfanew > 0x100000 || read_u32(base, lfanew) != 0x00004550 {
        return false;
    }
    let opt = lfanew + 24;
    let magic = read_u16(base, opt);
    let (is64, dir_off) = match magic {
        0x20B => (true, opt + 112),
        0x10B => (false, opt + 96),
        _ => return false,
    };
    let imp_rva = read_u32(base, dir_off + 4) as usize;
    if imp_rva == 0 {
        return false;
    }
    let mut done = false;
    let mut desc = imp_rva;
    loop {
        let (oft, name_rva, ft) = (
            read_u32(base, desc) as usize,
            read_u32(base, desc + 12) as usize,
            read_u32(base, desc + 16) as usize,
        );
        if oft == 0 && name_rva == 0 && ft == 0 {
            break;
        }
        desc += 20;
        let name = unsafe {
            let p = base.add(name_rva) as *const u8;
            let mut n = Vec::new();
            let mut i = 0;
            while *p.add(i) != 0 && i < 64 {
                n.push(*p.add(i));
                i += 1;
            }
            String::from_utf8_lossy(&n).into_owned()
        };
        if !name.eq_ignore_ascii_case("user32.dll") {
            continue;
        }
        let thunk_base = if oft != 0 { oft } else { ft };
        let mut idx = 0usize;
        loop {
            let (entry, addr) = if is64 {
                let e = read_u64(base, thunk_base + idx * 8);
                (e, e)
            } else {
                let e = read_u32(base, thunk_base + idx * 4) as u64;
                (e, e)
            };
            if addr == 0 {
                break;
            }
            let ordinal_flag: u64 = if is64 { 0x8000_0000_0000_0000 } else { 0x8000_0000 };
            if entry & ordinal_flag != 0 {
                idx += 1;
                continue;
            }
            let by_name = (entry & 0x7FFF_FFFF_FFFF_FFFF) as usize;
            let fname = unsafe {
                let p = base.add(by_name + 2) as *const u8;
                let mut n = Vec::new();
                let mut i = 0;
                while *p.add(i) != 0 && i < 64 {
                    n.push(*p.add(i));
                    i += 1;
                }
                String::from_utf8_lossy(&n).into_owned()
            };
            if fname == "PrintWindow" {
                let target = print_window_nosso as *const () as usize;
                if is64 {
                    let thunk = unsafe { base.add(ft + idx * 8) as *mut u64 };
                    let cur = unsafe { std::ptr::read(thunk) };
                    if cur == target as u64 {
                        return true;
                    }
                    let mut old = windows::Win32::System::Memory::PAGE_PROTECTION_FLAGS(0);
                    unsafe {
                        if VirtualProtect(thunk as *mut std::ffi::c_void, 8, windows::Win32::System::Memory::PAGE_READWRITE, &mut old).is_err() {
                            return false;
                        }
                        if PRINT_WINDOW_ORIG.load(Ordering::Relaxed) == 0 {
                            PRINT_WINDOW_ORIG.store(cur as usize, Ordering::Relaxed);
                        }
                        // A single aligned 8-byte store is atomic on
                        // x86-64; no other thread patches this thunk.
                        std::ptr::write(thunk, target as u64);
                        let mut old2 = windows::Win32::System::Memory::PAGE_PROTECTION_FLAGS(0);
                        let _ = VirtualProtect(thunk as *mut std::ffi::c_void, 8, old, &mut old2);
                    }
                } else {
                    let thunk = unsafe { base.add(ft + idx * 4) as *mut u32 };
                    let cur = unsafe { std::ptr::read(thunk) };
                    if cur == target as u32 {
                        return true;
                    }
                    let mut old = windows::Win32::System::Memory::PAGE_PROTECTION_FLAGS(0);
                    unsafe {
                        if VirtualProtect(thunk as *mut std::ffi::c_void, 4, windows::Win32::System::Memory::PAGE_READWRITE, &mut old).is_err() {
                            return false;
                        }
                        if PRINT_WINDOW_ORIG.load(Ordering::Relaxed) == 0 {
                            PRINT_WINDOW_ORIG.store(cur as usize, Ordering::Relaxed);
                        }
                        std::ptr::write(thunk, target as u32);
                        let mut old2 = windows::Win32::System::Memory::PAGE_PROTECTION_FLAGS(0);
                        let _ = VirtualProtect(thunk as *mut std::ffi::c_void, 4, old, &mut old2);
                    }
                }
                done = true;
            }
            idx += 1;
        }
    }
    done
}

/// `macjanela::PatchIat()` — patch the `PrintWindow` IAT entry in
/// `window-wobble_*` modules (`macjanela.cpp:PatchWobble` +
/// `PatchIat`): enumerates the process modules (at most once per
/// 3 s), and patches each `window-wobble_*` module in place. The
/// replacement draws the traffic lights into captured images.
pub fn patch_iat() {
    static AT: AtomicU64 = AtomicU64::new(0);
    static FEITO: AtomicBool = AtomicBool::new(false);
    if FEITO.load(Ordering::Relaxed) {
        return;
    }
    let at = AT.load(Ordering::Relaxed);
    let now = unsafe { GetTickCount() };
    if at != 0 && now.wrapping_sub(at as u32) < 3000 {
        return;
    }
    AT.store(now as u64, Ordering::Relaxed);
    let mut mods = [windows::Win32::Foundation::HMODULE::default(); 512];
    let mut need = 0u32;
    let ok = unsafe {
        K32EnumProcessModules(
            GetCurrentProcess(),
            mods.as_mut_ptr(),
            (mods.len() * std::mem::size_of::<windows::Win32::Foundation::HMODULE>()) as u32,
            &mut need,
        )
        .as_bool()
    };
    if !ok {
        return;
    }
    let count = ((need as usize) / std::mem::size_of::<windows::Win32::Foundation::HMODULE>()).min(512);
    for m in &mods[..count] {
        let mut buf = [0u16; 260];
        let n = unsafe { K32GetModuleBaseNameW(GetCurrentProcess(), *m, &mut buf) };
        if n == 0 {
            continue;
        }
        let name = from_wide(&buf[..n as usize]);
        if name.len() >= 14 && name[..14].eq_ignore_ascii_case("window-wobble_") && patch_iat_module(*m) {
            FEITO.store(true, Ordering::Relaxed);
        }
    }
}

static DC_D3D: OnceLock<crate::Shared<Mutex<Option<ID3D11Device>>>> = OnceLock::new();
static DC_DEV: OnceLock<crate::Shared<Mutex<Option<IDCompositionDevice>>>> = OnceLock::new();

fn dc_d3d() -> &'static Mutex<Option<ID3D11Device>> {
    DC_D3D.get_or_init(|| crate::Shared(Mutex::new(None)))
}

fn dc_dev() -> &'static Mutex<Option<IDCompositionDevice>> {
    DC_DEV.get_or_init(|| crate::Shared(Mutex::new(None)))
}

/// `macjanela::DcIniciar()` — start the shared DirectComposition
/// device (`macjanela.cpp:DcIniciar`): a D3D11 device (hardware,
/// WARP fallback) with BGRA support, cast to `IDXGIDevice`, then a
/// `DComposition` device. Initialised once; returns whether the
/// composition device is available.
pub fn dc_iniciar() -> bool {
    {
        let g = dc_dev().lock().unwrap();
        if g.is_some() {
            return true;
        }
    }
    let mut dev: Option<ID3D11Device> = None;
    let r = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            windows::Win32::Foundation::HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            None,
        )
    };
    if r.is_err() {
        let r = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                None,
            )
        };
        if r.is_err() {
            return false;
        }
    }
    let Some(dev) = dev else {
        return false;
    };
    let Ok(dxgi) = dev.cast::<IDXGIDevice>() else {
        return false;
    };
    let Ok(cdev) = (unsafe { DCompositionCreateDevice::<_, IDCompositionDevice>(&dxgi) }) else {
        return false;
    };
    *dc_d3d().lock().unwrap() = Some(dev);
    *dc_dev().lock().unwrap() = Some(cdev);
    true
}

/// `macjanela::DcFaixa(h)` — draw the title-bar strip.
///
/// Not implemented as a real strip: the C++ `DcFaixa(Info*, bits,
/// W, H)` needs the per-window `Info` (overlay window, DComp
/// target/visual/surface, chunk/seta rects), which is not ported —
/// the Rust `Info` does not exist yet and this signature carries
/// neither the pixel data nor the overlay. The shared composition
/// device is still initialised, so the call is a safe no-op.
pub fn dc_faixa(_h: HWND) {
    let _ = dc_iniciar();
}

/// `macjanela::DcSoltar(h)` — release the title-bar strip.
///
/// No-op: there is no per-window DComp target/visual/surface to
/// release (see `dc_faixa` — the `Info` state is not ported).
pub fn dc_soltar(_h: HWND) {}

/// `macjanela::Minis(h)` — the DWM thumbnails.
///
/// No-op: the C++ `Minis(Info*)` registers/unregisters the chunk
/// (`thGrupo`) and arrow (`thSeta`) thumbnails from the per-window
/// `Info` rects, which are not ported (see `dc_faixa`).
pub fn minis(_h: HWND) {}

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
fn draw_lights_gdi(dc: HDC, h: HWND) {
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

/// `macjanela::RoundRgn(w, h, radius)` — a rounded-rect region
/// (squircle approximation via `CreateRoundRectRgn`).
pub fn round_rgn(w: i32, h: i32, radius: f32) -> windows::Win32::Graphics::Gdi::HRGN {
    let r = (radius * 2.0) as i32;
    unsafe { CreateRoundRectRgn(0, 0, w, h, r, r) }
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
