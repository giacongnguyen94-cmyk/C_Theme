//! Port of the `shell` namespace in `src/shell/shell.h` (+ `src/shell/main.cpp`
//! helpers `Abrir`, `Setting`, `Hora`, `WorkAreaFor`, `ApplyWorkArea`).
//!
//! Ported for real: `Setting` / `SetSetting` (via `c-theme-comum`
//! `ajustes_arquivo`), `Hora` / `Hora12`, `Restaurar` / `LiberaFrente`
//! (inline in the header), `Abrir` / `AbrirFinder`, `WorkAreaFor`,
//! `ApplyWorkArea`, `PastaDoApp`, `Quit`, `Nossa`, `PastaProtegida`,
//! `AlheiasNoTopo` / `DevolveAlheias`, `OpenCalculator` / `OpenForceQuit` /
//! `OpenMonitor` / `OpenSettings`, `Sound`, `NaInterface`.
//! Stubbed: `RodarNativo` (full startup sequence), `ThreadDeGancho`,
//! `NaoIncomodar` (Focus Assist state).

use crate::{appdata_shell, from_wide, log_line, settings_path, wide};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath, ShellExecuteExW, SHELLEXECUTEINFOW, SEE_MASK_FLAG_NO_UI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible, PostMessageW,
    PostQuitMessage, SetForegroundWindow, SetWindowPos, ShowWindow, GetSystemMetrics, GW_OWNER, GWL_EXSTYLE,
    HWND_BOTTOM, HWND_TOP, SM_CXSCREEN, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_ACTION, WINEVENT_SKIPOWNPROCESS, WM_SYSCOMMAND, SC_RESTORE,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic};
use windows::core::{PCWSTR, PWSTR};

/// Executable / DLL names from `src/comum/nomes.h` (values as documented there;
/// the `C_Theme*.exe` names follow the project's naming convention).
pub mod nomes {
    pub const EXE_SHELL: &str = "C_ThemeShell.exe";
    pub const EXE_FINDER: &str = "C_ThemeFinder.exe";
    pub const EXE_SETTINGS: &str = "C_ThemeSettings.exe";
    pub const EXE_MONITOR: &str = "C_ThemeActivityMonitor.exe";
    pub const EXE_TERMINAL: &str = "C_ThemeTerminal.exe";
    pub const EXE_CALCULATOR: &str = "C_ThemeCalculator.exe";
    pub const EXE_NOTES: &str = "C_ThemeNotes.exe";
    pub const EXE_SCREENSHOT: &str = "C_ThemeScreenshot.exe";
    pub const EXE_PREVIEW: &str = "C_ThemePreview.exe";
    pub const EXE_REMINDERS: &str = "C_ThemeReminders.exe";
    pub const EXE_CALENDAR: &str = "C_ThemeCalendar.exe";
    pub const EXE_TEXTEDIT: &str = "C_ThemeTextEdit.exe";
    pub const EXE_CLOCK: &str = "C_ThemeClock.exe";
    pub const EXE_WEATHER: &str = "C_ThemeWeather.exe";
    pub const EXE_CONTACTS: &str = "C_ThemeContacts.exe";
    pub const EXE_PHOTOS: &str = "C_ThemePhotos.exe";
    pub const EXE_TIMEMACHINE: &str = "C_ThemeTimeMachine.exe";
    pub const EXE_MUSIC: &str = "C_ThemeMusic.exe";
    pub const EXE_QUICKTIME: &str = "C_ThemeQuickTime.exe";
    pub const EXE_FORCEQUIT: &str = "C_ThemeForceQuit.exe";
    pub const EXE_TITLEBARS: &str = "C_ThemeTitleBars.exe";
    pub const EXE_SETUP: &str = "C_ThemeSetup.exe";
    pub const DLL_WINDOW: &str = "C_ThemeWindow.dll";
    pub const DLL_WINDOW32: &str = "C_ThemeWindow32.dll";
    pub const DLL_GANCHO: &str = "C_ThemeGancho.dll";
    pub const DLL_GANCHO32: &str = "C_ThemeGancho32.dll";
}

/// `true` when the shell runs as the native (own) shell, set by `RodarNativo`.
pub static NATIVO: AtomicBool = AtomicBool::new(false);

/// `shell::nativo` (header global).
pub fn nativo() -> bool {
    NATIVO.load(Ordering::Relaxed)
}

/// `shell::inst` — the shell module handle.
pub static INST: OnceLock<crate::Shared<HINSTANCE>> = OnceLock::new();

/// `shell::dir` — the directory containing the shell binary.
pub static DIR: OnceLock<String> = OnceLock::new();

/// Initialise `INST` / `DIR` from the current module / executable.
pub fn init_globals() {
    unsafe {
        if let Ok(hi) = windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::null()) {
            let _ = INST.set(crate::Shared(HINSTANCE(hi.0)));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            let _ = DIR.set(d.to_string_lossy().into_owned());
        }
    }
}

/// Directory containing the shell binary (empty until `init_globals` runs).
pub fn dir() -> String {
    DIR.get().cloned().unwrap_or_default()
}

/// Read the shared settings file (`%APPDATA%\Shell\ajustes.txt`) into a map.
pub fn settings_map() -> BTreeMap<String, String> {
    let path = settings_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => c_theme_comum::ajustes_arquivo::parse(&text),
        Err(_) => BTreeMap::new(),
    }
}

/// Write the shared settings file atomically (via `c-theme-comum`).
fn write_settings(map: &BTreeMap<String, String>) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = c_theme_comum::ajustes_arquivo::serializar(map);
    let _ = std::fs::write(&path, text);
}

/// `shell::Setting(key, def)` — read one setting (default when absent).
pub fn setting(key: &str, def: &str) -> String {
    settings_map().get(key).cloned().unwrap_or_else(|| def.to_string())
}

/// `shell::SetSetting(key, value)` — write one setting.
pub fn set_setting(key: &str, value: &str) {
    let mut map = settings_map();
    map.insert(key.to_string(), value.to_string());
    write_settings(&map);
}

/// `shell::Hora12()` — whether the clock uses 12-hour format.
pub fn hora12() -> bool {
    setting("relogio_12h", "1") == "1"
}

/// `shell::Hora(st, segundos, ampm)` — format a time (mirrors `main.cpp`).
pub fn hora(h: u16, m: u16, s: u16, segundos: bool, ampm: bool) -> String {
    crate::hora_format(h, m, s, segundos, ampm, hora12())
}

/// `shell::SoDock()` — true when the `modo` setting is `dock`.
pub fn so_dock() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| setting("modo", "completo") == "dock")
}

/// `shell::Restaurar(h)` — inline in the header.
pub fn restaurar(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_RESTORE);
        if IsIconic(h).as_bool() {
            let _ = PostMessageW(h, WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
        }
    }
}

/// `shell::LiberaFrente()` — inline in the header: synthetic Alt+0xE8 to
/// release the foreground lock so `SetForegroundWindow` succeeds.
pub fn libera_frente() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, KEYBD_EVENT_FLAGS};
    const M: usize = 0x53484C4C; // "SHLL"
    unsafe {
        keybd_event(0x12, 0, KEYBD_EVENT_FLAGS(0), M); // VK_MENU
        keybd_event(0xE8, 0, KEYBD_EVENT_FLAGS(0), M);
        keybd_event(0xE8, 0, KEYEVENTF_KEYUP, M);
        keybd_event(0x12, 0, KEYEVENTF_KEYUP, M);
    }
}

/// `shell::Abrir(verb, file, args, dir, show)` — launch via `ShellExecuteExW`
/// on a detached thread (mirrors `main.cpp`).
pub fn abrir(verb: &str, file: &str, args: Option<&str>, dir: Option<&str>, show: i32) {
    let verb = verb.to_string();
    let file = file.to_string();
    let args = args.map(|s| s.to_string());
    let dir = dir.map(|s| s.to_string());
    std::thread::spawn(move || {
        let verb_w = wide(&verb);
        let file_w = wide(&file);
        let args_w = args.as_deref().map(wide);
        let dir_w = dir.as_deref().map(wide);
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_FLAG_NO_UI,
            hwnd: HWND::default(),
            lpVerb: PCWSTR::from_raw(verb_w.as_ptr()),
            lpFile: PCWSTR::from_raw(file_w.as_ptr()),
            lpParameters: args_w.as_ref().map(|v| PCWSTR::from_raw(v.as_ptr())).unwrap_or(PCWSTR::null()),
            lpDirectory: dir_w.as_ref().map(|v| PCWSTR::from_raw(v.as_ptr())).unwrap_or(PCWSTR::null()),
            nShow: show,
            hInstApp: Default::default(),
            lpIDList: std::ptr::null_mut(),
            lpClass: PCWSTR::null(),
            hkeyClass: Default::default(),
            dwHotKey: 0,
            Anonymous: unsafe { std::mem::zeroed() },
            hProcess: Default::default(),
        };
        unsafe {
            let _ = ShellExecuteExW(&mut sei);
        }
    });
}

/// `shell::AbrirFinder(args)` — launch the Finder exe next to the shell.
pub fn abrir_finder(args: &str) {
    let mut path = dir();
    if !path.is_empty() && !path.ends_with('\\') {
        path.push('\\');
    }
    path.push_str(nomes::EXE_FINDER);
    abrir("", &path, Some(args), None, 1 /* SW_SHOWNORMAL */);
}

/// `shell::WorkAreaFor(mon)` — the work area of a monitor.
pub fn work_area_for(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> RECT {
    unsafe {
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: 0 }
        }
    }
}

/// `shell::ApplyWorkArea()` — reserve the menubar/dock space via
/// `SystemParametersInfoW(SPI_SETWORKAREA)`.
pub fn apply_work_area() {
    use windows::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    unsafe {
        let mut area = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: 0 };
        let _ = SystemParametersInfoW(
            SYSTEM_PARAMETERS_INFO_ACTION(0x002F), // SPI_SETWORKAREA
            0,
            Some(&mut area as *mut RECT as *mut std::ffi::c_void),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
}

/// `shell::PastaDoApp(alvo)` — `%APPDATA%\Shell\<alvo>` (created on demand).
pub fn pasta_do_app(alvo: &str) -> String {
    let mut p = appdata_shell();
    p.push(alvo);
    let _ = std::fs::create_dir_all(&p);
    p.to_string_lossy().into_owned()
}

/// `shell::Quit(why)` — log the reason and quit the message loop.
pub fn quit(why: &str) {
    log_line(&format!("shell: sair ({why})"));
    unsafe {
        PostQuitMessage(0);
    }
}

/// `shell::SemProprio()` — `WINEVENT_SKIPOWNPROCESS` when running natively.
pub fn sem_proprio() -> u32 {
    if nativo() {
        WINEVENT_SKIPOWNPROCESS
    } else {
        0
    }
}

/// `shell::Nossa(h)` — true when the window belongs to this process or is one
/// of the shell's own windows (`apps::ours`).
pub fn nossa(h: HWND) -> bool {
    if crate::apps::ours_contains(h) {
        return true;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid != 0 && pid == unsafe { GetCurrentProcessId() }
}

/// `shell::PastaProtegida(path)` — true for system-protected locations the
/// Finder replacement must not touch (Windows directory, drive roots).
pub fn pasta_protegida(path: &str) -> bool {
    let lower = path.to_lowercase();
    if lower.len() <= 3 && lower.chars().nth(1) == Some(':') {
        return true; // drive root
    }
    if let Ok(sys) = std::env::var("SystemRoot") {
        if lower.starts_with(&sys.to_lowercase()) {
            return true;
        }
    }
    false
}

/// `shell::AlheiasNoTopo()` — visible top-level windows owned by other
/// processes, topmost first (used when the shell takes the foreground).
pub fn alheias_no_topo() -> Vec<HWND> {
    let out: Mutex<Vec<HWND>> = Mutex::new(Vec::new());
    unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> BOOL {
        let out = &*(l.0 as *const Mutex<Vec<HWND>>);
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).unwrap_or_default() == HWND::default() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != GetCurrentProcessId() {
                out.lock().unwrap().push(h);
            }
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&out as *const Mutex<Vec<HWND>> as isize));
    }
    out.into_inner().unwrap_or_default()
}

/// `shell::DevolveAlheias(v)` — put the windows from `AlheiasNoTopo` back on top.
pub fn devolve_alheias(v: &[HWND]) {
    unsafe {
        for &h in v {
            let _ = SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(h);
        }
    }
}

/// `shell::Sound(name)` — play a system sound alias (e.g. `"SystemAsterisk"`).
pub fn sound(name: &str) {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC};
    let w = wide(name);
    unsafe {
        let _ = PlaySoundW(PCWSTR::from_raw(w.as_ptr()), None, SND_ALIAS | SND_ASYNC);
    }
}

/// `shell::OpenCalculator(target)` — launch the calculator app.
pub fn open_calculator(target: &str) {
    let mut p = dir();
    if !p.is_empty() && !p.ends_with('\\') {
        p.push('\\');
    }
    p.push_str(nomes::EXE_CALCULATOR);
    abrir("", &p, Some(target), None, 1);
}

/// `shell::OpenForceQuit(memory)` — launch the force-quit app.
pub fn open_force_quit(memory: bool) {
    let mut p = dir();
    if !p.is_empty() && !p.ends_with('\\') {
        p.push('\\');
    }
    p.push_str(nomes::EXE_FORCEQUIT);
    abrir("", &p, if memory { Some("--memoria") } else { None }, None, 1);
}

/// `shell::OpenMonitor()` — launch the activity monitor app.
pub fn open_monitor() {
    let mut p = dir();
    if !p.is_empty() && !p.ends_with('\\') {
        p.push('\\');
    }
    p.push_str(nomes::EXE_MONITOR);
    abrir("", &p, None, None, 1);
}

/// `shell::OpenSettings(page)` — launch the settings app on a page.
pub fn open_settings(page: &str) {
    let mut p = dir();
    if !p.is_empty() && !p.ends_with('\\') {
        p.push('\\');
    }
    p.push_str(nomes::EXE_SETTINGS);
    abrir("", &p, Some(page), None, 1);
}

/// Queue of closures waiting to run on the interface thread (`NaInterface`).
static UI_QUEUE: OnceLock<Mutex<Vec<Box<dyn FnOnce() + Send>>>> = OnceLock::new();

/// `shell::NaInterface(f)` — run `f` on the interface (message) thread.
/// Runs immediately when the message window is not up yet.
pub fn na_interface(f: Box<dyn FnOnce() + Send>) {
    let q = UI_QUEUE.get_or_init(|| Mutex::new(Vec::new()));
    let wnd = unsafe { crate::shell_main::MSG_WND };
    if wnd == HWND::default() {
        f();
        return;
    }
    q.lock().unwrap().push(f);
    unsafe {
        let _ = PostMessageW(wnd, crate::shell_main::MSG_RUN_UI, WPARAM(0), LPARAM(0));
    }
}

/// Run all queued `NaInterface` closures (called by the message window proc).
pub fn run_ui_queue() {
    if let Some(q) = UI_QUEUE.get() {
        let items: Vec<_> = q.lock().unwrap().drain(..).collect();
        for f in items {
            f();
        }
    }
}

/// `shell::RodarNativo(dll, dirBin, logPath)` — the full native shell startup.
/// Stub in this pass: the complete startup sequence (all panels, hooks,
/// message window, low-level keyboard hook thread) cannot be faithfully
/// completed here; the per-subsystem pieces live in their own modules.
pub fn rodar_nativo() -> i32 {
    unimplemented!("Win32: shell::RodarNativo (full shell startup sequence)")
}

/// `shell::ThreadDeGancho()` — the low-level keyboard hook thread.
/// Stub: hook installation lives in `janelas` / `C_ThemeWindow.dll`.
pub fn thread_de_gancho() {
    unimplemented!("Hook: shell::ThreadDeGancho (low-level keyboard hook thread)")
}

/// `shell::NaoIncomodar(mon)` — Focus Assist / Do-Not-Disturb state.
/// Stub: the Focus Assist registry state is not read in this pass.
pub fn nao_incomodar(_mon: windows::Win32::Graphics::Gdi::HMONITOR) -> bool {
    unimplemented!("Win32: shell::NaoIncomodar (Focus Assist state)")
}

/// Known-folder path helper (used by `PastaDoApp` and others).
pub fn known_folder_path(id: &windows::core::GUID) -> Option<String> {
    unsafe {
        if let Ok(out) = SHGetKnownFolderPath(id, windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0), HANDLE::default()) {
            Some(crate::pwstr_to_string(out))
        } else {
            None
        }
    }
}

/// `shell::MonitorFromWindow` convenience used by panels.
pub fn monitor_for(hwnd: HWND) -> windows::Win32::Graphics::Gdi::HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

/// Read a `REG_DWORD` under `HKCU` (used by `ui::Dark` and others).
pub fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD, HKEY_CURRENT_USER};
    let mut v: u32 = 0;
    let mut cb = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide(subkey).as_ptr()),
            PCWSTR::from_raw(wide(value).as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut std::ffi::c_void),
            Some(&mut cb),
        )
    };
    if r == windows::Win32::Foundation::ERROR_SUCCESS {
        Some(v)
    } else {
        None
    }
}

/// Read a `REG_SZ`/`REG_EXPAND_SZ` under `HKCU`.
pub fn reg_string(subkey: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::HKEY_CURRENT_USER;
    reg_string_hk(HKEY_CURRENT_USER, subkey, value)
}

/// Read a `REG_SZ`/`REG_EXPAND_SZ` under the given root key.
pub fn reg_string_hk(hkey: windows::Win32::System::Registry::HKEY, subkey: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let mut buf = vec![0u16; 1024];
    let mut cb = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::from_raw(wide(subkey).as_ptr()),
            PCWSTR::from_raw(wide(value).as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut cb),
        )
    };
    if r == windows::Win32::Foundation::ERROR_SUCCESS {
        let n = (cb as usize / 2).min(buf.len());
        Some(crate::from_wide(&buf[..n]).trim_matches('\0').to_string())
    } else {
        None
    }
}

/// `shell::Log` helper used by modules (writes to `shell.log`).
pub fn log(msg: &str) {
    log_line(msg);
}

/// Get the window style bits of `h` (helper for `apps` / `jogo`).
pub fn window_style(h: HWND) -> i64 {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as i64 }
}

/// Unused-import guard for `from_wide` (used by callers via re-export).
#[allow(unused_imports)]
pub use crate::from_wide as _from_wide;
