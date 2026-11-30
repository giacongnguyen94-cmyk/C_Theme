#![windows_subsystem = "windows"]

//! C_Theme Títulos (Title Bars) — port of `src/titulos/main.cpp`.
//!
//! This app has no visible window of its own: it is a background helper
//! that draws macOS-style title bars (traffic-light buttons) on other
//! windows. Faithfully ported here:
//! - single instance via the `C_ThemeBarrasDeTituloUmaInstancia` mutex;
//! - `--sair` command line closes a running instance;
//! - hidden `WS_EX_TOOLWINDOW` / `WS_POPUP` message window
//!   (`C_ThemeBarrasDeTitulo`);
//! - `janelas_mac` read from `%APPDATA%\Shell\ajustes.txt`;
//! - `EVENT_SYSTEM_FOREGROUND` WinEvent hook: when the foreground window
//!   changes, a captioned top-level window is noted for title-bar
//!   handling, exactly like `OnForeground` → `janelas::Foreground(h)`;
//! - `WM_NA_INTERFACE` (`WM_APP + 60`) queue for `shell::NaInterface`;
//! - timestamped log next to the exe (`barras-titulo.log`).
//!
//! Overlay painting: `paint_title_bar_overlay` delegates to the
//! shared `c-theme-janelas-core` rlib, which renders the caption
//! strip with Direct2D into a layered overlay window owned by the
//! target (`macjanela::Paint` in `src/janelas/macjanela.cpp`, plain
//! captioned-window case). The cross-process subclassing / hook
//! injection of `janelas::Start()` (`src/shell/janelas.cpp`) is not
//! done here — this helper only paints the overlay for the window
//! the foreground hook reports.

use std::io::Write as _;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM, ERROR_ALREADY_EXISTS},
        System::LibraryLoader::GetModuleHandleW,
        System::Threading::CreateMutexW,
        UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK, WINEVENTPROC},
        UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("C_ThemeBarrasDeTitulo");
const WINDOW_TITLE: PCWSTR = w!("C_Theme Title Bars");
const WM_NA_INTERFACE: u32 = WM_APP + 60;

static LOG: OnceLock<Mutex<std::fs::File>> = OnceLock::new();
// The UI window handle as a raw pointer value (`HWND` itself is not `Send`).
static UI_HWND: AtomicIsize = AtomicIsize::new(0);
static PENDING: OnceLock<Mutex<Vec<Box<dyn FnOnce() + Send>>>> = OnceLock::new();

fn log_file() -> &'static Mutex<std::fs::File> {
    LOG.get_or_init(|| {
        let path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("barras-titulo.log")))
            .unwrap_or_else(|| std::path::PathBuf::from("barras-titulo.log"));
        let f = std::fs::File::create(path).unwrap_or_else(|_| std::fs::File::create("barras-titulo.log").unwrap());
        Mutex::new(f)
    })
}

fn log(msg: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = now.as_secs();
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    if let Ok(mut f) = log_file().lock() {
        let _ = writeln!(f, "{:02}:{:02}:{:02}.{:03} {}", h, m, s, now.subsec_millis(), msg);
        let _ = f.flush();
    }
}

/// `shell::Setting(key, def)` — read a key from `%APPDATA%\Shell\ajustes.txt`.
fn setting(key: &str, def: &str) -> String {
    let mut path = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    path.push("Shell");
    path.push("ajustes.txt");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let want = format!("{}=", key);
    let mut val = def.to_string();
    for line in text.lines() {
        let line = line.trim_end_matches(['\n', '\r']);
        if let Some(v) = line.strip_prefix(&want) {
            val = v.to_string();
        }
    }
    val
}

/// `shell::NaInterface(f)` — run `f` on the UI thread via `WM_NA_INTERFACE`.
pub fn na_interface(f: impl FnOnce() + Send + 'static) {
    let q = PENDING.get_or_init(|| Mutex::new(Vec::new()));
    q.lock().unwrap().push(Box::new(f));
    let raw = UI_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut core::ffi::c_void), WM_NA_INTERFACE, WPARAM(0), LPARAM(0));
        }
    }
}

/// The title-bar overlay painter from `src/shell/janelas.cpp`
/// (`janelas::Start()` / `macjanela::Paint`): the caption strip with
/// the traffic lights and the window title, rendered with Direct2D
/// into a layered overlay window owned by the target. Implemented in
/// the shared `c-theme-janelas-core` rlib — the `c-theme-janelas`
/// `cdylib` cannot be linked from this binary, so the paint logic
/// lives in the rlib both crates depend on. Never panics: every
/// Win32 failure inside is a silent no-op.
fn paint_title_bar_overlay(h: HWND) {
    c_theme_janelas_core::paint_title_bar_overlay(h);
}

/// `OnForeground` — a new foreground window appeared; in the C++ this
/// calls `janelas::Foreground(h)`. Here we verify it is a visible
/// captioned top-level window (the class of window the overlay applies
/// to) and hand it to the overlay painter.
unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    _id_child: i32,
    _dw_event_thread: u32,
    _dw_ms: u32,
) {
    if id_object != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let style = GetWindowLongW(h, GWL_STYLE);
    let ex = GetWindowLongW(h, GWL_EXSTYLE);
    let visible = IsWindowVisible(h).as_bool();
    let captioned = (style & WS_CAPTION.0 as i32) != 0;
    let tool = (ex & WS_EX_TOOLWINDOW.0 as i32) != 0;
    if visible && captioned && !tool {
        log("foreground: janela candidata à barra de título");
        paint_title_bar_overlay(h);
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NA_INTERFACE => {
                let jobs: Vec<Box<dyn FnOnce() + Send>> = PENDING
                    .get()
                    .map(|q| std::mem::take(&mut *q.lock().unwrap()))
                    .unwrap_or_default();
                for job in jobs {
                    job();
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_ENDSESSION => {
                if wparam.0 != 0 {
                    log("WM_ENDSESSION: a sair");
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        // `--sair`: ask a running instance to close.
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a.contains("--sair")) {
            if let Ok(h) = FindWindowW(CLASS_NAME, None) {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        // Single instance.
        let _mutex = CreateMutexW(None, true, w!("C_ThemeBarrasDeTituloUmaInstancia"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        // The C++ also exits when the Shell message window already exists.
        if FindWindowW(w!("ShellMensagens"), None).is_ok() {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        log("C_ThemeTitleBars iniciando (só as barras de título, sem o Shell)");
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
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS_NAME,
            WINDOW_TITLE,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        UI_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        if setting("janelas_mac", "1") != "1" {
            log("janelas_mac=0 no ajustes.txt: nada a fazer");
        }
        let hook: WINEVENTPROC = Some(on_foreground);
        let _hook_handle = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            hook,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        log("C_ThemeTitleBars saiu");
        // The mutex (`_mutex`) is dropped here, at process exit.
        Ok(())
    }
}
