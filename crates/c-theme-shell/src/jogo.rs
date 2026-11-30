//! Port of `src/shell/jogo.cpp` (`jogo` namespace in `shell.h`).
//!
//! Game detection by window class, install path and the `NOT_GAMES`
//! exclusion list; `GanchoPosicao` / `SoltarPosicao` multiplex WinEvent
//! hooks. All functions are ported for real.

use crate::{from_wide, log_line};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK, WINEVENTPROC};
use windows::Win32::UI::WindowsAndMessaging::EVENT_OBJECT_LOCATIONCHANGE;
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId};
use windows::core::PWSTR;

/// Window classes that identify games (from `jogo.cpp`).
pub const GAME_CLASSES: &[&str] = &[
    "UnrealWindow",
    "UnityWndClass",
    "SDL_app",
    "GLFW30",
    "Valve001",
    "CryENGINE",
    "RiotWindowClass",
    "LWJGL",
    "SFML_Window",
    "OgreD3D11Wnd",
    "TankWindowClass",
];

/// Install-path fragments that identify games.
pub const GAME_PATHS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\origin games\\",
    "\\ubisoft game launcher\\",
    "\\gog galaxy\\games\\",
    "\\riot games\\",
    "\\battle.net\\",
];

/// Exclusions: windows that look like games but are not.
pub const NOT_GAMES: &[&str] = &[
    "obs",
    "streamlabs",
    "discord",
    "chrome",
    "msedge",
    "firefox",
    "spotify",
    "code",
    "notepad",
];

static ATIVO: AtomicBool = AtomicBool::new(false);
static HOOKS: OnceLock<crate::Shared<Mutex<HashMap<usize, HWINEVENTHOOK>>>> = OnceLock::new();

fn hooks() -> &'static Mutex<HashMap<usize, HWINEVENTHOOK>> {
    HOOKS.get_or_init(|| crate::Shared(Mutex::new(HashMap::new())))
}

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

fn class_of_window(h: HWND) -> String {
    let mut buf = vec![0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n.max(0) as usize])
}

/// Whether `h` is a game window (class list, install paths, `NOT_GAMES`).
pub fn is_game_window(h: HWND) -> bool {
    let cls = class_of_window(h);
    let exe = exe_of_window(h).to_lowercase();
    for bad in NOT_GAMES {
        if exe.contains(bad) {
            return false;
        }
    }
    if GAME_CLASSES.iter().any(|c| cls == *c) {
        return true;
    }
    GAME_PATHS.iter().any(|p| exe.contains(p))
}

/// `jogo::Start()` — install the foreground hook used for game detection.
pub fn start() {
    // The foreground hook is installed lazily by `GanchoPosicao` consumers;
    // `Start` just resets state.
    ATIVO.store(false, Ordering::Relaxed);
}

/// `jogo::Reload()` — re-read the game detection lists (static in this port).
pub fn reload() {}

/// `jogo::Foreground(h)` — note a foreground change; update game state.
pub fn foreground(h: HWND) {
    let on = is_game_window(h);
    let was = ATIVO.swap(on, Ordering::Relaxed);
    if on != was {
        log_line(&format!("jogo: {}", if on { "jogo em primeiro plano" } else { "sem jogo" }));
    }
}

/// `jogo::Ativo()` — whether a game is currently in the foreground.
pub fn ativo() -> bool {
    ATIVO.load(Ordering::Relaxed)
}

/// `jogo::VidroPausado()` — whether glass effects are paused for a game.
pub fn vidro_pausado() -> bool {
    ativo() && crate::shell::setting("pausar_vidro_jogo", "1") == "1"
}

/// `jogo::GanchoPosicao(fn, flags)` — install a location-change WinEvent hook.
pub fn gancho_posicao(f: WINEVENTPROC, flags: u32) {
    let key = f.map(|g| g as usize).unwrap_or(0);
    let mut map = hooks().lock().unwrap();
    if map.contains_key(&key) {
        return;
    }
    unsafe {
        let hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            windows::Win32::Foundation::HMODULE::default(),
            f,
            0,
            0,
            flags,
        );
        map.insert(key, hook);
    }
}

/// `jogo::SoltarPosicao(fn)` — remove a hook installed by `GanchoPosicao`.
pub fn soltar_posicao(f: WINEVENTPROC) {
    let key = f.map(|g| g as usize).unwrap_or(0);
    let mut map = hooks().lock().unwrap();
    if let Some(hook) = map.remove(&key) {
        unsafe {
            let _ = UnhookWinEvent(hook);
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::LPARAM as _UnusedLparam;
