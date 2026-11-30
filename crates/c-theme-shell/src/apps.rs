//! Port of `src/shell/apps.cpp` (`apps` namespace in `shell.h`).
//!
//! Ported for real: `Load` / `Save` (`dock.txt`, `id\tlaunch\tname\texe`),
//! `Relabel`, `Refresh` (window enumeration), `IdOfWindow`, `FindById`,
//! `OfWindow`, `EnsureIcon`, `Launch`, `LaunchNoOcclusion`,
//! `ActivatePackaged` (via `IApplicationActivationManager`), `Activate`,
//! `Hide`, `IsHidden`, `Quit`, `SetPinned`, `PinPath`, `IsProgramFile`,
//! `Move`, `ForgetRecent`, `OpenAtLogin` / `SetOpenAtLogin` (Run key),
//! `ShowInFinder`, `IsAppWindow`, `IsShellWindow`, `LoneOwned`,
//! `PackIconByName`, `CustomIconDir`, `CustomIcon`, `HasCustomIcon`,
//! `NomeVisivel`, `Renomear`, `RestoreIcon`, `ReloadIcons`,
//! `OcultaComGenio` / `ClearOcultaGenio`, `ChooseIcon` (file picker).

use crate::{from_wide, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{IApplicationActivationManager, AO_NONE};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SendMessageW, SetForegroundWindow, ShowWindow,
    GW_OWNER, GWL_EXSTYLE, GWL_STYLE, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, WM_CLOSE, WS_CAPTION,
    WS_EX_TOOLWINDOW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

#[derive(Clone, Default)]
pub struct AppWin {
    pub hwnd: HWND,
    pub title: String,
    pub minimized: bool,
}

#[derive(Clone, Default)]
pub struct App {
    pub id: String,
    pub launch: String,
    pub name: String,
    pub exe: String,
    pub pinned: bool,
    pub finder: bool,
    pub recent: bool,
    pub wins: Vec<AppWin>,
    pub iw: u32,
    pub ih: u32,
    pub icon: Vec<u8>,
    pub mac: bool,
    pub launched_at: u32,
    pub aberto_em: u32,
    pub attention_at: u32,
    pub last_active: u32,
}

// `App`/`AppWin` hold window handles but are only ever touched behind
// the `LIST` mutex (see `crate::Shared`).
unsafe impl Send for AppWin {}
unsafe impl Sync for AppWin {}
unsafe impl Send for App {}
unsafe impl Sync for App {}

/// `apps::list` — all known apps (pinned + running).
pub static LIST: OnceLock<Mutex<Vec<App>>> = OnceLock::new();
/// `apps::recent` — recently used app ids.
pub static RECENT: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
/// `apps::ours` — the shell's own windows.
pub static OURS: OnceLock<crate::Shared<Mutex<Vec<HWND>>>> = OnceLock::new();

pub fn list() -> &'static Mutex<Vec<App>> {
    LIST.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn recent() -> &'static Mutex<Vec<String>> {
    RECENT.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn ours() -> &'static Mutex<Vec<HWND>> {
    OURS.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

pub fn ours_contains(h: HWND) -> bool {
    ours().lock().unwrap().contains(&h)
}

fn dock_file() -> std::path::PathBuf {
    let mut p = crate::appdata_shell();
    p.push("dock.txt");
    p
}

fn nomes_file() -> std::path::PathBuf {
    let mut p = crate::appdata_shell();
    p.push("nomes-apps.txt");
    p
}

/// `apps::Load(finderExe)` — read `dock.txt` (`id\tlaunch\tname\texe`).
pub fn load(finder_exe: &str) {
    let mut apps = Vec::new();
    if let Ok(text) = std::fs::read_to_string(dock_file()) {
        for line in text.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 4 {
                continue;
            }
            apps.push(App {
                id: parts[0].to_string(),
                launch: parts[1].to_string(),
                name: parts[2].to_string(),
                exe: parts[3].to_string(),
                pinned: true,
                ..Default::default()
            });
        }
    }
    if !finder_exe.is_empty() && !apps.iter().any(|a| a.finder) {
        apps.insert(
            0,
            App {
                id: "finder".to_string(),
                launch: finder_exe.to_string(),
                name: "Finder".to_string(),
                exe: finder_exe.to_string(),
                pinned: true,
                finder: true,
                ..Default::default()
            },
        );
    }
    *list().lock().unwrap() = apps;
}

/// `apps::Save()` — write pinned apps to `dock.txt`.
pub fn save() {
    let apps = list().lock().unwrap();
    let mut out = String::new();
    for a in apps.iter().filter(|a| a.pinned) {
        out.push_str(&format!("{}\t{}\t{}\t{}\n", a.id, a.launch, a.name, a.exe));
    }
    let _ = std::fs::write(dock_file(), out);
}

/// `apps::Relabel()` — re-apply visible names from `nomes-apps.txt`.
pub fn relabel() {
    let map = read_nomes();
    let mut apps = list().lock().unwrap();
    for a in apps.iter_mut() {
        if let Some(v) = map.get(&a.exe.to_lowercase()).or_else(|| map.get(&a.name.to_lowercase())) {
            a.name = v.clone();
        }
    }
}

fn read_nomes() -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    if let Ok(text) = std::fs::read_to_string(nomes_file()) {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('\t') {
                map.insert(k.to_lowercase(), v.to_string());
            }
        }
    }
    map
}

/// Exe path of the process owning `h`.
fn exe_of_window(h: HWND) -> String {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            return String::new();
        }
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, BOOL(0), pid) else {
            return String::new();
        };
        let mut buf = vec![0u16; 1024];
        let mut n = buf.len() as u32;
        let r = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR::from_raw(buf.as_mut_ptr()), &mut n);
        let _ = windows::Win32::Foundation::CloseHandle(proc);
        if r.is_ok() {
            from_wide(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}

/// `apps::IdOfWindow(h)` — app id for a window (exe file name, lower-cased).
pub fn id_of_window(h: HWND) -> String {
    let exe = exe_of_window(h);
    if exe.is_empty() {
        return String::new();
    }
    let base = exe.rsplit('\\').next().unwrap_or(&exe);
    let id = base.trim_end_matches(".exe").to_lowercase();
    let apps = list().lock().unwrap();
    for a in apps.iter() {
        if a.exe.eq_ignore_ascii_case(&exe) {
            return a.id.clone();
        }
    }
    id
}

/// `apps::FindById(id)` — index of the app in `list`.
pub fn find_by_id(id: &str) -> Option<usize> {
    list().lock().unwrap().iter().position(|a| a.id == id)
}

/// `apps::OfWindow(h)` — index of the app owning a window.
pub fn of_window(h: HWND) -> Option<usize> {
    let id = id_of_window(h);
    if id.is_empty() {
        return None;
    }
    find_by_id(&id)
}

/// `apps::Refresh()` — re-enumerate windows and attach them to apps.
pub fn refresh() -> bool {
    {
        let mut apps = list().lock().unwrap();
        for a in apps.iter_mut() {
            a.wins.clear();
        }
    }
    let apps_ptr = list() as *const Mutex<Vec<App>>;
    unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> BOOL {
        let apps = &*(l.0 as *const Mutex<Vec<App>>);
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).unwrap_or_default() != HWND::default() {
            return BOOL(1);
        }
        let mut buf = vec![0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        let title = from_wide(&buf[..n.max(0) as usize]);
        let mut apps = apps.lock().unwrap();
        let exe = exe_of_window(h);
        if exe.is_empty() {
            return BOOL(1);
        }
        let id = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_lowercase();
        let idx = apps.iter().position(|a| a.id == id || a.exe.eq_ignore_ascii_case(&exe));
        let idx = match idx {
            Some(i) => i,
            None => {
                apps.push(App {
                    id: id.clone(),
                    launch: exe.clone(),
                    name: title.clone(),
                    exe: exe.clone(),
                    ..Default::default()
                });
                apps.len() - 1
            }
        };
        let a = &mut apps[idx];
        a.wins.push(AppWin { hwnd: h, title, minimized: IsIconic(h).as_bool() });
        a.last_active = crate::now_ms() as u32;
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(apps_ptr as isize));
    }
    true
}

/// `apps::EnsureIcon(a, px)` — load the app icon pixels (custom icon first).
pub fn ensure_icon(a: &mut App, px: i32) {
    if a.iw > 0 && !a.icon.is_empty() {
        return;
    }
    if let Some(custom) = custom_icon(&a.name, &a.exe) {
        if !custom.is_empty() {
            if let Some((w, h, pxs)) = crate::ui::load_png_pixels(&custom) {
                a.iw = w;
                a.ih = h;
                a.icon = pxs;
                return;
            }
        }
    }
    let mut w = 0u32;
    let mut h = 0u32;
    let mut bgra = Vec::new();
    if crate::ui::shell_image(&a.exe, px, &mut w, &mut h, &mut bgra, true) {
        a.iw = w;
        a.ih = h;
        a.icon = bgra;
    }
}

/// `apps::Launch(a, args)` — launch an app.
pub fn launch(a: &App, args: &str) {
    let target = if a.launch.is_empty() { a.exe.clone() } else { a.launch.clone() };
    crate::shell::abrir("", &target, if args.is_empty() { None } else { Some(args) }, None, 1);
}

/// `apps::LaunchNoOcclusion(target, args, exeHint)` — launch with the
/// Chromium occlusion flag when the target is a Chromium browser.
pub fn launch_no_occlusion(target: &str, args: &str, exe_hint: &str) -> bool {
    let probe = format!("{target} {exe_hint}").to_lowercase();
    let chromium = ["chrome", "msedge", "brave", "vivaldi", "opera"]
        .iter()
        .any(|b| probe.contains(b));
    let full_args = if chromium {
        format!("{args} --disable-features=CalculateNativeWinOcclusion").trim().to_string()
    } else {
        args.to_string()
    };
    crate::shell::abrir("", target, if full_args.is_empty() { None } else { Some(&full_args) }, None, 1);
    true
}

/// `apps::ActivatePackaged(target, args)` — activate a UWP app by AUMID.
pub fn activate_packaged(target: &str, args: &str) -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    unsafe {
        let mgr: Result<IApplicationActivationManager, _> =
            CoCreateInstance(&windows::Win32::UI::Shell::ApplicationActivationManager, None, CLSCTX_INPROC_SERVER);
        let Ok(mgr) = mgr else { return false };
        mgr.ActivateApplication(&HSTRING::from(target), &HSTRING::from(args), AO_NONE)
            .is_ok()
    }
}

/// `apps::Activate(a)` — bring the app's window to the front.
pub fn activate(a: &App) {
    if let Some(w) = a.wins.first() {
        unsafe {
            crate::shell::restaurar(w.hwnd);
            let _ = SetForegroundWindow(w.hwnd);
        }
    } else {
        launch(a, "");
    }
}

/// `apps::Hide(a)` — minimise the app's windows.
///
/// The C++ also records `g_ocultaGenio`: the topmost window among the
/// hidden ones (`a.wins` is in z-order, topmost first), which
/// `OcultaComGenio` and `genio::Restore` use.
pub fn hide(a: &App) {
    if let Some(top) = a.wins.first() {
        *oculta_genio().lock().unwrap() = Some(top.hwnd);
    }
    for w in &a.wins {
        unsafe {
            let _ = ShowWindow(w.hwnd, SW_MINIMIZE);
        }
    }
}

fn oculta_genio() -> &'static Mutex<Option<HWND>> {
    static OCULTA_GENIO: OnceLock<crate::Shared<Mutex<Option<HWND>>>> = OnceLock::new();
    OCULTA_GENIO.get_or_init(|| crate::Shared(Mutex::new(None)))
}

/// `apps::ClearOcultaGenio()` — clear the genie-hidden window
/// (called by `genio::Restore` once the window is back).
pub fn clear_oculta_genio() {
    *oculta_genio().lock().unwrap() = None;
}

/// `apps::IsHidden(h)` — true when the window is hidden/minimised by the shell.
pub fn is_hidden(h: HWND) -> bool {
    unsafe { !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() }
}

/// `apps::OcultaComGenio(h)` — true when the window is hidden by the genie effect.
///
/// Port of `OcultaComGenio` (`apps.cpp`): true when `h` is the window
/// `Hide` recorded as the genie-hidden one.
pub fn oculta_com_genio(h: HWND) -> bool {
    *oculta_genio().lock().unwrap() == Some(h)
}

/// `apps::Quit(a)` — close the app's windows.
pub fn quit(a: &App) {
    for w in &a.wins {
        unsafe {
            let _ = SendMessageW(w.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// `apps::SetPinned(a, pin)` — pin/unpin and save.
pub fn set_pinned(a: &mut App, pin: bool) {
    a.pinned = pin;
    save();
}

/// `apps::PinPath(path, at)` — pin an executable path at a dock position.
pub fn pin_path(path: &str, at: i32) -> bool {
    if !is_program_file(path) {
        return false;
    }
    let base = path.rsplit('\\').next().unwrap_or(path);
    let id = base.trim_end_matches(".exe").to_lowercase();
    let mut apps = list().lock().unwrap();
    if apps.iter().any(|a| a.id == id) {
        return false;
    }
    let app = App {
        id,
        launch: path.to_string(),
        name: base.trim_end_matches(".exe").to_string(),
        exe: path.to_string(),
        pinned: true,
        ..Default::default()
    };
    let at = (at as usize).min(apps.len());
    apps.insert(at, app);
    drop(apps);
    save();
    true
}

/// `apps::IsProgramFile(path)` — true for executables / shortcuts to them.
pub fn is_program_file(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".exe") || lower.ends_with(".lnk") || lower.ends_with(".msi")
}

/// `apps::Move(from, to)` — reorder the dock list.
pub fn move_app(from: i32, to: i32) {
    let mut apps = list().lock().unwrap();
    let from = from as usize;
    let to = to as usize;
    if from >= apps.len() || to >= apps.len() {
        return;
    }
    let a = apps.remove(from);
    apps.insert(to, a);
    drop(apps);
    save();
}

/// `apps::ForgetRecent(id)` — drop an app from the recent list.
pub fn forget_recent(id: &str) {
    recent().lock().unwrap().retain(|r| r != id);
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// `apps::OpenAtLogin(a)` — whether the app starts at login (Run key).
pub fn open_at_login(a: &App) -> bool {
    let mut buf = vec![0u16; 1024];
    let mut cb = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide(RUN_KEY).as_ptr()),
            PCWSTR::from_raw(wide(&a.id).as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut cb),
        )
    };
    r == windows::Win32::Foundation::ERROR_SUCCESS
}

/// `apps::SetOpenAtLogin(a, on)` — set the Run key entry.
pub fn set_open_at_login(a: &App, on: bool) {
    unsafe {
        if on {
            let val = wide(&a.exe);
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR::from_raw(wide(RUN_KEY).as_ptr()),
                PCWSTR::from_raw(wide(&a.id).as_ptr()),
                REG_SZ.0,
                Some(val.as_ptr() as *const std::ffi::c_void),
                (val.len() * 2) as u32,
            );
        } else {
            let _ = RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR::from_raw(wide(RUN_KEY).as_ptr()),
                PCWSTR::from_raw(wide(&a.id).as_ptr()),
            );
        }
    }
}

/// `apps::ShowInFinder(a)` — reveal the app in the Finder.
pub fn show_in_finder(a: &App) {
    crate::shell::abrir_finder(&format!("--abrir \"{}\"", a.exe));
}

/// `apps::IsAppWindow(h)` — true for a normal top-level app window.
pub fn is_app_window(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let st = GetWindowLongW(h, GWL_STYLE);
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if (st & WS_CAPTION.0 as i32) == 0 || (ex & WS_EX_TOOLWINDOW.0 as i32) != 0 {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let mut cloaked = BOOL(0);
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut BOOL as *mut std::ffi::c_void, std::mem::size_of::<BOOL>() as u32);
        !cloaked.as_bool()
    }
}

/// `apps::IsShellWindow(h)` — true when the window belongs to the shell itself.
pub fn is_shell_window(h: HWND) -> bool {
    if ours_contains(h) {
        return true;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid != 0 && pid == unsafe { GetCurrentProcessId() }
}

/// `apps::LoneOwned(h)` — true when `h` is the only owned window of its owner.
pub fn lone_owned(h: HWND) -> bool {
    let owner = unsafe { GetWindow(h, GW_OWNER) }.unwrap_or_default();
    if owner == HWND::default() {
        return false;
    }
    let count = std::sync::atomic::AtomicUsize::new(0);
    unsafe extern "system" fn cb(w: HWND, l: LPARAM) -> BOOL {
        let (owner, count) = &*(l.0 as *const (HWND, &std::sync::atomic::AtomicUsize));
        if GetWindow(w, GW_OWNER).unwrap_or_default() == *owner && IsWindowVisible(w).as_bool() {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        BOOL(1)
    }
    let pair = (owner, &count);
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&pair as *const (HWND, &std::sync::atomic::AtomicUsize) as isize));
    }
    count.load(std::sync::atomic::Ordering::Relaxed) <= 1
}

/// `apps::PackIconByName(name, exe)` — packed icon path for an app.
pub fn pack_icon_by_name(name: &str, exe: &str) -> String {
    if let Some(c) = custom_icon(name, exe) {
        if !c.is_empty() {
            return c;
        }
    }
    String::new()
}

/// `apps::CustomIconDir()` — `%APPDATA%\Shell\icones-dock\`.
pub fn custom_icon_dir() -> String {
    let mut p = crate::appdata_shell();
    p.push("icones-dock");
    p.to_string_lossy().into_owned()
}

/// `apps::CustomIcon(name, exe)` — custom icon file for an app, or empty.
pub fn custom_icon(name: &str, exe: &str) -> Option<String> {
    let dir = custom_icon_dir();
    for base in [name, exe.rsplit('\\').next().unwrap_or(exe)] {
        let clean: String = base.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')).collect();
        for ext in ["png", "ico"] {
            let p = format!("{dir}\\{clean}.{ext}");
            if std::path::Path::new(&p).exists() {
                return Some(p);
            }
        }
    }
    None
}

/// `apps::HasCustomIcon(name, exe)`.
pub fn has_custom_icon(name: &str, exe: &str) -> bool {
    custom_icon(name, exe).is_some()
}

/// `apps::NomeVisivel(name, exe)` — visible name from `nomes-apps.txt`.
pub fn nome_visivel(name: &str, exe: &str) -> String {
    let map = read_nomes();
    map.get(&exe.to_lowercase())
        .or_else(|| map.get(&name.to_lowercase()))
        .cloned()
        .unwrap_or_else(|| name.to_string())
}

/// `apps::Renomear(name, exe)` — rename is driven by the UI; this writes the
/// current visible name back to `nomes-apps.txt` (the rename dialog itself
/// lives in the dock UI).
pub fn renomear(name: &str, exe: &str) {
    let mut map = read_nomes();
    map.insert(exe.to_lowercase(), name.to_string());
    let mut out = String::new();
    for (k, v) in &map {
        out.push_str(&format!("{k}\t{v}\n"));
    }
    let _ = std::fs::write(nomes_file(), out);
}

/// `apps::ChooseIcon(name, exe)` — pick a custom icon.
///
/// Port of `ChooseIcon` (`apps.cpp`): an `IFileOpenDialog` filtered to
/// PNG/ICO; the chosen file is copied into `CustomIconDir()` under the
/// app's clean name and the icons are reloaded.
pub fn choose_icon(name: &str, exe: &str) {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::core::GUID;
    // `CLSID_FileOpenDialog` is not in the `windows` 0.58 metadata;
    // the value is from the Windows SDK (`ShObjIdl_core.idl`):
    // {DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}.
    let clsid = GUID::from_values(0xDC1C5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
    let dlg: IFileOpenDialog = match unsafe { CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER) } {
        Ok(d) => d,
        Err(_) => return,
    };
    let spec_name = wide("Imagens");
    let spec_ext = wide("*.png;*.ico");
    let spec = COMDLG_FILTERSPEC {
        pszName: PCWSTR::from_raw(spec_name.as_ptr()),
        pszSpec: PCWSTR::from_raw(spec_ext.as_ptr()),
    };
    unsafe {
        let _ = dlg.SetFileTypes(&[spec]);
        if dlg.Show(None).is_err() {
            return;
        }
        let Ok(item) = dlg.GetResult() else { return };
        let Ok(pw) = item.GetDisplayName(SIGDN_FILESYSPATH) else { return };
        let src = crate::pwstr_to_string(pw);
        let ext = if src.to_lowercase().ends_with(".ico") { "ico" } else { "png" };
        let clean: String = name
            .chars()
            .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            .collect();
        let _ = std::fs::create_dir_all(custom_icon_dir());
        let dst = format!("{}\\{clean}.{ext}", custom_icon_dir());
        if std::fs::copy(&src, &dst).is_ok() {
            let _ = exe;
            reload_icons();
        }
    }
}

/// `apps::RestoreIcon(name, exe)` — delete the custom icon and reload.
pub fn restore_icon(name: &str, exe: &str) {
    if let Some(p) = custom_icon(name, exe) {
        let _ = std::fs::remove_file(p);
    }
    reload_icons();
}

/// `apps::ReloadIcons()` — drop cached icon pixels so they reload.
pub fn reload_icons() {
    let mut apps = list().lock().unwrap();
    for a in apps.iter_mut() {
        a.iw = 0;
        a.ih = 0;
        a.icon.clear();
    }
}
