//! Port of `src/shell/mesa.cpp` (`mesa` namespace in `shell.h`).
//!
//! The desktop: the desktop window, wallpaper sampling, startup apps
//! and the Explorer replacement logic. Window and registry work is
//! real; the Direct2D desktop painting is stubbed.

use crate::Panel;
use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Registry::{RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE};
use windows::Win32::UI::Shell::ShellExecuteExW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetClassNameW, GetWindowRect, SendMessageW, SetWindowPos, ShowWindow, SW_HIDE,
    SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_ACTION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
use windows::core::PCWSTR;

static MESA: OnceLock<Panel> = OnceLock::new();
static MSG_WND: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static NO_EXPLORER_ON_EXIT: AtomicBool = AtomicBool::new(false);

fn mesa() -> &'static Panel {
    MESA.get_or_init(|| Panel::new("ShellMesa"))
}

fn msg_wnd() -> &'static Mutex<HWND> {
    MSG_WND.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

/// `mesa::Start(hi, msgWnd)` — create the desktop window.
pub fn start(_hi: windows::Win32::Foundation::HINSTANCE, wnd: HWND) {
    *msg_wnd().lock().unwrap() = wnd;
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (w, h) = unsafe {
        if GetMonitorInfoW(windows::Win32::Graphics::Gdi::MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut mi).as_bool() {
            (mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top)
        } else {
            (1920, 1080)
        }
    };
    mesa().create("Mesa", w, h);
    log_line("mesa: janela da área de trabalho criada");
}

/// `mesa::Stop(restartExplorer)` — close the desktop window.
pub fn stop(restart_explorer: bool) {
    mesa().stop();
    if restart_explorer && !NO_EXPLORER_ON_EXIT.load(Ordering::Relaxed) {
        crate::shell::abrir("open", "explorer.exe", None, None, 1);
    }
}

/// `mesa::Pulse()` — repaint the desktop.
pub fn pulse() {
    if let Some(h) = mesa().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `mesa::NoExplorerOnExit()` — do not restart Explorer on exit.
pub fn no_explorer_on_exit() {
    NO_EXPLORER_ON_EXIT.store(true, Ordering::Relaxed);
}

/// `mesa::SettingsChanged()` — the desktop settings changed.
pub fn settings_changed() {
    pulse();
}

/// `mesa::WallpaperPath()` — the current wallpaper path from the
/// registry (internal helper).
pub fn wallpaper_path() -> String {
    crate::shell::reg_string(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Wallpapers",
        "BackgroundHistoryPath0",
    )
    .or_else(|| {
        // The classic wallpaper value.
        crate::shell::reg_string("Control Panel\\Desktop", "WallPaper")
    })
    .unwrap_or_default()
}

/// `mesa::TopColor(barPx, r, g, b, baixo)` — the average colour of the
/// top `barPx` rows of the wallpaper (bottom rows when `baixo`).
pub fn top_color(bar_px: i32, r: &mut f32, g: &mut f32, b: &mut f32, baixo: bool) -> bool {
    let path = wallpaper_path();
    if path.is_empty() {
        return false;
    }
    let mut w = 0u32;
    let mut h = 0u32;
    let mut bgra = Vec::new();
    if !crate::ui::load_photo(&path, 256, &mut w, &mut h, &mut bgra) {
        return false;
    }
    if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
        return false;
    }
    let rows = (bar_px as u32).min(h) as usize;
    let start_row = if baixo { (h as usize).saturating_sub(rows) } else { 0 };
    let mut sr = 0u64;
    let mut sg = 0u64;
    let mut sb = 0u64;
    let mut n = 0u64;
    for y in start_row..start_row + rows {
        for x in 0..w as usize {
            let i = (y * w as usize + x) * 4;
            sb += bgra[i] as u64;
            sg += bgra[i + 1] as u64;
            sr += bgra[i + 2] as u64;
            n += 1;
        }
    }
    if n == 0 {
        return false;
    }
    *r = sr as f32 / n as f32 / 255.0;
    *g = sg as f32 / n as f32 / 255.0;
    *b = sb as f32 / n as f32 / 255.0;
    true
}

/// `mesa::Papel(key, w, h, tela, px)` — the wallpaper pixels (BGRA)
/// plus its size and the screen rect; `key` is an opaque cache key.
pub fn papel(key: &mut usize, w: &mut i32, h: &mut i32, tela: &mut RECT, px: &mut Vec<u8>) -> bool {
    let path = wallpaper_path();
    if path.is_empty() {
        return false;
    }
    let mut pw = 0u32;
    let mut ph = 0u32;
    let mut bgra = Vec::new();
    if !crate::ui::load_photo(&path, 1920, &mut pw, &mut ph, &mut bgra) {
        return false;
    }
    *key = {
        let mut hash: usize = 146959;
        for b in path.as_bytes() {
            hash ^= *b as usize;
            hash = hash.wrapping_mul(1099511628211);
        }
        hash
    };
    *w = pw as i32;
    *h = ph as i32;
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let mon = windows::Win32::Graphics::Gdi::MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            *tela = mi.rcMonitor;
        }
    }
    *px = bgra;
    true
}

/// `mesa::Standalone()` — whether the shell runs without Explorer.
pub fn standalone() -> bool {
    // No explorer.exe process running.
    unsafe {
        let snap = windows::Win32::System::Diagnostics::ToolHelp::CreateToolhelp32Snapshot(
            windows::Win32::System::Diagnostics::ToolHelp::TH32CS_SNAPPROCESS,
            0,
        );
        let Ok(snap) = snap else { return false };
        let mut pe = windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W::default();
        pe.dwSize = std::mem::size_of::<windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W>() as u32;
        let mut found = false;
        if windows::Win32::System::Diagnostics::ToolHelp::Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let name = from_wide(&pe.szExeFile);
                if name.eq_ignore_ascii_case("explorer.exe") {
                    found = true;
                    break;
                }
                if !windows::Win32::System::Diagnostics::ToolHelp::Process32NextW(snap, &mut pe).is_ok() {
                    break;
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
        !found
    }
}

/// `mesa::WallpaperNow(path)` — set the wallpaper now.
pub fn wallpaper_now(path: &str) {
    let p = wide(path);
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            SYSTEM_PARAMETERS_INFO_ACTION(20), // SPI_SETDESKWALLPAPER
            0,
            Some(p.as_ptr() as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0x1 | 0x2), // SPIF_UPDATEINIFILE | SPIF_SENDCHANGE
        );
    }
}

/// `mesa::DepoisDoJogo()` — restore the desktop after a game exits.
pub fn depois_do_jogo() {
    crate::shell::apply_work_area();
    pulse();
}

/// `mesa::NeedExplorer(aumid)` — launch Explorer for the given AUMID.
pub fn need_explorer(aumid: &str) {
    crate::apps::activate_packaged(aumid, "");
}

/// `mesa::IsDeskClass(cls)` — whether a class is a desktop window class.
pub fn is_desk_class(cls: &str) -> bool {
    matches!(cls, "Progman" | "WorkerW" | "SHELLDLL_DefView")
}

/// `mesa::IsDeskWindow(h)` — whether `h` is a desktop window.
pub fn is_desk_window(h: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    is_desk_class(&from_wide(&buf[..n as usize]))
}

/// `mesa::IconAt(screen)` — whether a desktop icon is at `screen`.
pub fn icon_at(screen: POINT) -> bool {
    const LVM_HITTEST: u32 = 0x1012; // LVM_FIRST + 18
    // Desktop list view: Progman -> SHELLDLL_DefView -> SysListView32.
    let progman = unsafe { FindWindowW(PCWSTR::from_raw(wide("Progman").as_ptr()), PCWSTR::null()) }.unwrap_or_default();
    if progman == HWND::default() {
        return false;
    }
    let def_view = unsafe {
        FindWindowExW(progman, HWND::default(), PCWSTR::from_raw(wide("SHELLDLL_DefView").as_ptr()), PCWSTR::null())
    };
    let Ok(def_view) = def_view else { return false };
    let list = unsafe {
        FindWindowExW(def_view, HWND::default(), PCWSTR::from_raw(wide("SysListView32").as_ptr()), PCWSTR::null())
    };
    let Ok(list) = list else { return false };
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(list, &mut r).is_err() {
            return false;
        }
    }
    #[repr(C)]
    struct LvHitTest {
        pt: POINT,
        flags: u32,
        item: i32,
        sub_item: i32,
        group: i32,
    }
    let mut hit = LvHitTest {
        pt: POINT { x: screen.x - r.left, y: screen.y - r.top },
        flags: 0,
        item: -1,
        sub_item: 0,
        group: 0,
    };
    let res = unsafe {
        SendMessageW(list, LVM_HITTEST, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(&mut hit as *mut LvHitTest as isize))
    };
    res.0 != -1
}

/// `mesa::WinKey(vk)` — a Win+key shortcut (stub: the key map lives in
/// the C++ hook; the mapping was not in the header).
pub fn win_key(_vk: u32) {
    unimplemented!("Win32: mesa::WinKey")
}

/// `mesa::Watchdog(cmdLine)` — the `--vigia` watchdog: returns true
/// when the desktop should keep running.
pub fn watchdog(cmd_line: &str) -> bool {
    cmd_line.contains("--vigia")
}

/// `mesa::IsWindowsShell()` — whether C_ThemeShell is the Windows shell
/// (Winlogon `Shell` value).
pub fn is_windows_shell() -> bool {
    let shell = crate::shell::reg_string_hk(
        HKEY_LOCAL_MACHINE,
        "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon",
        "Shell",
    )
    .or_else(|| {
        crate::shell::reg_string_hk(
            HKEY_CURRENT_USER,
            "Software\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon",
            "Shell",
        )
    })
    .unwrap_or_default();
    shell.to_lowercase().contains("c_themeshell")
}

/// `mesa::RunStartupApps()` — launch the apps in the Run key.
pub fn run_startup_apps() {
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run").as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return;
        }
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 256];
            let mut name_len = 256u32;
            let mut ty = REG_VALUE_TYPE(0);
            let mut data = [0u16; 1024];
            let mut data_len = 2048u32;
            let r = RegEnumValueW(
                key,
                i,
                windows::core::PWSTR(name.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut ty.0),
                Some(data.as_mut_ptr() as *mut u8),
                Some(&mut data_len),
            );
            if r.is_err() {
                break;
            }
            let value = from_wide(&data[..(data_len / 2).min(1024) as usize]);
            let value = value.trim_matches('\0').trim();
            if !value.is_empty() {
                log_line(&format!("mesa: arranque {}", value));
                crate::shell::abrir("open", value, None, None, 1);
            }
            i += 1;
        }
        let _ = windows::Win32::System::Registry::RegCloseKey(key);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::Shell::ShellExecuteExW as _UnusedShellExec;
pub use windows::Win32::UI::WindowsAndMessaging::SetWindowPos as _UnusedSetPos;
pub use windows::Win32::UI::WindowsAndMessaging::ShowWindow as _UnusedShow;
pub use windows::Win32::UI::WindowsAndMessaging::SW_HIDE as _UnusedHide;
pub use windows::Win32::UI::WindowsAndMessaging::SW_SHOW as _UnusedShow2;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE as _UnusedAct;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE as _UnusedMove;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE as _UnusedSize;
pub use windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER as _UnusedOrder;
