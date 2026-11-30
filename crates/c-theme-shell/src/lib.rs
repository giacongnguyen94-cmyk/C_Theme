//! `c-theme-shell` — Rust port of `C_Theme/src/shell/*.cpp` (+ `src/menu/context_menu.cpp`).
//!
//! Original files mirrored here (one Rust module per C++ file; `anim` lives in
//! `c-theme-comum` and is intentionally skipped):
//!
//! | C++ file | Rust module | Status |
//! |---|---|---|
//! | `shell.h` / `main.cpp` | `shell`, `shell_main`, `ajudante` | mostly ported; `RodarNativo` stub |
//! | `abrir.cpp` | `abrir` | stub (DWM thumbnail animation) |
//! | `ajudante.cpp` | `ajudante` | ported (CLI helper modes) |
//! | `alertas.cpp` | `alertas` | stub (Direct2D confirm dialogs) |
//! | `ampliar.cpp` | `ampliar` | stub (DirectComposition zoom) |
//! | `apps.cpp` | `apps` | ported (dock list, icons, launch) |
//! | `atalhos.cpp` | `atalhos` | partial (jump lists stubbed, WinRT media stubbed) |
//! | `atualizacao.cpp` | `atualizacao` | stub (WinRT toast) |
//! | `backdrop.cpp` | `backdrop`, `vidro_wuc` | settings/state ported; WinRT Composition real (Compositor + DesktopWindowTarget + host-backdrop brush; GaussianBlur/Saturation effect-graph frost not ported) |
//! | `barras.cpp` | `barras` | watcher thread real (WinEvent hooks + EnumWindows sweeps + timers); strip windows/D2D paint not ported |
//! | `bloqueio.cpp` | `bloqueio` | stub (lock-screen paint / PBKDF2) |
//! | `boot.cpp` | `boot` | stub (splash paint) |
//! | `brilho.cpp` | `brilho` | stub (WMI brightness watcher) |
//! | `cantos.cpp` | `cantos` | stub (hot corners) |
//! | `central.cpp` | `central` | window scaffolding ported; paint stubbed |
//! | `dashboard.cpp` | `dashboard` | window scaffolding ported; paint stubbed |
//! | `dialogs.cpp` | `dialogs` | stub (file-dialog replacement) |
//! | `dock.cpp` | `dock` | window scaffolding ported; paint stubbed |
//! | `encaixe.cpp` | `encaixe` | ported (snap) |
//! | `espacos.cpp` | `espacos` | window scaffolding ported; paint stubbed |
//! | `foto.cpp` | `foto` | ported (PrintWindow capture) |
//! | `fotogpu.cpp` | `fotogpu` | ported (WinRT GraphicsCapture: item/pool/session + DComp surface copy) |
//! | `genio.cpp` | `genio` | stub (genie minimise effect) |
//! | `ilha.cpp` | `ilha` | window scaffolding ported; paint stubbed |
//! | `indice.cpp` | `indice` | ported (search over `indice.db`) |
//! | `instalados.cpp` | `instalados` | ported (Start Menu / Store watcher) |
//! | `janelas.cpp` | `janelas` | ported (window hook install) |
//! | `jogo.cpp` | `jogo` | ported (game detection) |
//! | `launchpad.cpp` | `launchpad` | window scaffolding ported; paint stubbed |
//! | `leve.cpp` | `leve` | ported (light mode detection) |
//! | `limites.cpp` | `limites` | ported (window clamping) |
//! | `liquid.cpp` | `liquid` | ported (state); `Rim`/`Tile` stubbed (Direct2D) |
//! | `memoria.cpp` | `memoria` | ported (App Nap / memory pressure) |
//! | `menubar.cpp` | `menubar` | window scaffolding ported; paint stubbed |
//! | `menus.cpp` | `menus` | stub (native menu interception) |
//! | `mesa.cpp` | `mesa` | partial (desktop/wallpaper helpers ported) |
//! | `mesas.cpp` | `mesas` | partial (`MoveWindow` via public `IVirtualDesktopManager`; switch/create/remove stubbed — undocumented COM) |
//! | `migrar.cpp` | `migrar` | ported (registry / scheduled-task migration) |
//! | `missioncontrol.cpp` | `missioncontrol` | window scaffolding ported; paint stubbed |
//! | `notarapida.cpp` | `notarapida` | stub |
//! | `notificacoes.cpp` | `notificacoes` | window scaffolding ported; paint stubbed |
//! | `palco.cpp` | `palco` | stub |
//! | `pastas.cpp` | `pastas` | ported (Explorer replacement watcher) |
//! | `pilhas.cpp` | `pilhas` | stub |
//! | `ponteiro.cpp` | `ponteiro` | ported (shake-to-locate + Leopard cursors) |
//! | `progresso.cpp` | `progresso` | ported (UIA progress logic); paint stubbed |
//! | `quicklook.cpp` | `quicklook` | stub |
//! | `revelar.cpp` | `revelar` | stub |
//! | `seletor.cpp` | `seletor` | window scaffolding ported; paint stubbed |
//! | `sentinela.cpp` | `sentinela` | ported (watchdog loop; stack walk stubbed) |
//! | `siri.cpp` | `siri` | stub |
//! | `sobre.cpp` | `sobre` | window scaffolding ported; paint stubbed |
//! | `som.cpp` | `som` | window scaffolding ported; paint stubbed |
//! | `sombras.cpp` | `sombras` | stub |
//! | `spotlight.cpp` | `spotlight` | window scaffolding ported; paint stubbed |
//! | `tempo.cpp` | `tempo` | window scaffolding ported; paint stubbed |
//! | `tray.cpp` | `tray` | partial (tray icon bookkeeping) |
//! | `ui.cpp` | `ui` | ported (D2D/DWrite/GPU surfaces, image helpers) |
//! | `verde.cpp` | `verde` | ported (green-button tiling menu) |
//! | `vidro_wuc.h` | `vidro_wuc` | ported (real Compositor/Frost via `backdrop`; effect-graph frost not ported) |
//! | `voz.cpp` | `voz` | stub (speech recognition) |
//! | `widgets.cpp` | `widgets` | window scaffolding ported; paint stubbed |
//! | `src/menu/context_menu.cpp` | `context_menu` | ported (shell context-menu plumbing); paint stubbed |

#![allow(dead_code)]

pub mod abrir;
pub mod ajudante;
pub mod alertas;
pub mod ampliar;
pub mod apps;
pub mod atalhos;
pub mod atualizacao;
pub mod backdrop;
pub mod barras;
pub mod bloqueio;
pub mod boot;
pub mod brilho;
pub mod cantos;
pub mod central;
pub mod context_menu;
pub mod dashboard;
pub mod dialogs;
pub mod dock;
pub mod encaixe;
pub mod espacos;
pub mod foto;
pub mod fotogpu;
pub mod genio;
pub mod ilha;
pub mod indice;
pub mod instalados;
pub mod janelas;
pub mod jogo;
pub mod launchpad;
pub mod leve;
pub mod limites;
pub mod liquid;
pub mod memoria;
pub mod menubar;
pub mod menus;
pub mod mesa;
pub mod mesas;
pub mod migrar;
pub mod missioncontrol;
pub mod notarapida;
pub mod notificacoes;
pub mod palco;
pub mod pastas;
pub mod pilhas;
pub mod ponteiro;
pub mod progresso;
pub mod quicklook;
pub mod revelar;
pub mod seletor;
pub mod sentinela;
pub mod shell;
pub mod shell_main;
pub mod siri;
pub mod sobre;
pub mod som;
pub mod sombras;
pub mod spotlight;
pub mod tempo;
pub mod tray;
pub mod ui;
pub mod verde;
pub mod vidro_wuc;
pub mod voz;
pub mod widgets;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, SHGetKnownFolderPath};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindowVisible, RegisterClassW,
    ShowWindow, HMENU, SW_HIDE, SW_SHOW, WNDCLASSW, WINDOW_EX_STYLE, WINDOW_STYLE, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Monotonic clock origin for `now_ms` (mirrors C++ `anim::Now`, ms since start).
static START: OnceLock<Instant> = OnceLock::new();

/// Milliseconds since process start (monotonic).
pub fn now_ms() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Encode a Rust `&str` as a NUL-terminated UTF-16 buffer for Win32 calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decode a NUL-terminated UTF-16 slice to a Rust `String` (lossy).
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Decode a `PWSTR` returned by a Win32 call (frees it with `CoTaskMemFree`).
pub unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = String::from_utf16_lossy(p.as_wide());
    windows::Win32::System::Com::CoTaskMemFree(Some(p.as_ptr() as *const std::ffi::c_void));
    s
}

/// `%APPDATA%\Shell` directory (created on demand by callers that write there).
pub fn appdata_shell() -> PathBuf {
    unsafe {
        if let Ok(out) = SHGetKnownFolderPath(
            &FOLDERID_RoamingAppData,
            windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0),
            windows::Win32::Foundation::HANDLE::default(),
        ) {
            let mut p = PathBuf::from(pwstr_to_string(out));
            p.push("Shell");
            return p;
        }
    }
    PathBuf::from("Shell")
}

/// `%APPDATA%\Shell\ajustes.txt` — the shared settings file.
pub fn settings_path() -> PathBuf {
    let mut p = appdata_shell();
    p.push("ajustes.txt");
    p
}

/// Append a line to `%APPDATA%\Shell\shell.log` (best effort; mirrors C++ `Log`).
pub fn log_line(msg: &str) {
    use std::io::Write;
    static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    let slot = LOG.get_or_init(|| {
        let mut p = appdata_shell();
        let _ = std::fs::create_dir_all(&p);
        p.push("shell.log");
        std::fs::OpenOptions::new().create(true).append(true).open(p).ok().map(Mutex::new)
    });
    if let Some(f) = slot {
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{msg}");
            let _ = f.flush();
        }
    }
}

/// Format a `SYSTEMTIME`-like tuple as the C++ `shell::Hora` does (HH:MM[:SS]).
pub fn hora_format(h: u16, m: u16, s: u16, segundos: bool, ampm: bool, hora12: bool) -> String {
    if hora12 {
        let ap = if h < 12 { "AM" } else { "PM" };
        let hh = h % 12;
        let hh = if hh == 0 { 12 } else { hh };
        if segundos {
            format!("{hh:02}:{m:02}:{s:02}{}", if ampm { format!(" {ap}") } else { String::new() })
        } else {
            format!("{hh:02}:{m:02}{}", if ampm { format!(" {ap}") } else { String::new() })
        }
    } else if segundos {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// Generic window procedure used by the simple panel windows: everything is
/// passed to `DefWindowProcW`. Panels whose paint is ported register their own
/// procedure instead.
pub extern "system" fn panel_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Register a window class with the generic panel procedure (best effort).
pub fn register_panel_class(class_name: &str, hinstance: windows::Win32::Foundation::HINSTANCE) -> bool {
    let name = wide(class_name);
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(panel_wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(name.as_ptr()),
    };
    unsafe { RegisterClassW(&wc) != 0 }
}

/// A `Send` + `Sync` wrapper for values held in `static`s.
///
/// In windows 0.52 the Win32 handle types (`HWND`, `HINSTANCE`, `HHOOK`,
/// `HWINEVENTHOOK`, …) were `isize` wrappers and `Send` + `Sync`; in
/// windows 0.58 they wrap `*mut c_void` and lost both markers, so a
/// `static OnceLock<Mutex<HWND>>` no longer compiles. Every `Shared`
/// value in this crate is a plain handle (or a COM pointer) that is
/// only ever touched behind a `Mutex` — exactly the sharing contract
/// the 0.52 code relied on — so the wrapper restores it. It is
/// transparent (`Deref`/`DerefMut`) and changes nothing at runtime.
#[derive(Clone, Copy, Default, Debug)]
pub struct Shared<T>(pub T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}
impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}
impl<T> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

/// Minimal per-panel state: the window handle plus the helpers every
/// `Create`/`Toggle`/`IsOpen`/`Stop` pair in `shell.h` needs. Paint-heavy
/// panels use this scaffolding and keep their Direct2D paint stubbed.
pub struct Panel {
    pub hwnd: Mutex<Option<HWND>>,
    pub class_name: &'static str,
}

// `Panel` only touches its `HWND` behind its `Mutex` (see `Shared`
// above); the 0.52 code shared panels between threads the same way.
unsafe impl Send for Panel {}
unsafe impl Sync for Panel {}

impl Panel {
    pub const fn new(class_name: &'static str) -> Self {
        Self { hwnd: Mutex::new(None), class_name }
    }

    /// Register the class and create a hidden popup window; returns `true` on success.
    pub fn create(&self, title: &str, w: i32, h: i32) -> bool {
        if self.hwnd().is_some() {
            return true;
        }
        unsafe {
            let Ok(hi) = GetModuleHandleW(PCWSTR::null()) else { return false };
            register_panel_class(self.class_name, windows::Win32::Foundation::HINSTANCE(hi.0));
            let cls = wide(self.class_name);
            let ttl = wide(title);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(cls.as_ptr()),
                PCWSTR::from_raw(ttl.as_ptr()),
                WS_POPUP,
                0,
                0,
                w,
                h,
                HWND::default(),
                HMENU::default(),
                hi,
                None,
            );
            match hwnd {
                Ok(h) => {
                    *self.hwnd.lock().unwrap() = Some(h);
                    true
                }
                Err(_) => false,
            }
        }
    }

    pub fn hwnd(&self) -> Option<HWND> {
        *self.hwnd.lock().unwrap()
    }

    pub fn is_open(&self) -> bool {
        self.hwnd().map(|h| unsafe { IsWindowVisible(h).as_bool() }).unwrap_or(false)
    }

    pub fn toggle(&self) {
        if let Some(h) = self.hwnd() {
            unsafe {
                let _ = ShowWindow(h, if self.is_open() { SW_HIDE } else { SW_SHOW });
            }
        }
    }

    pub fn show(&self) {
        if let Some(h) = self.hwnd() {
            unsafe {
                let _ = ShowWindow(h, SW_SHOW);
            }
        }
    }

    pub fn hide(&self) {
        if let Some(h) = self.hwnd() {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }

    pub fn stop(&self) {
        if let Some(h) = self.hwnd.lock().unwrap().take() {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// Entry point used by the `c-theme-shell` binary: initialise globals and run
/// the native shell loop (see `shell_main`).
pub fn run() -> i32 {
    shell_main::rodar_nativo()
}

/// Re-export the `HSTRING` helper so modules can build `PCWSTR`s from `String`s.
pub fn hstring(s: &str) -> HSTRING {
    HSTRING::from(s)
}

/// `BOOL` helper: `true` for any non-zero `BOOL`.
pub fn bool_of(b: BOOL) -> bool {
    b.as_bool()
}
