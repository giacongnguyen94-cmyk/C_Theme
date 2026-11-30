//! `c-theme-finder` — Rust port of the C_Theme Finder
//! (`src/finder/*.cpp`, `src/finder/finder.h`, `src/finder/pastacor.h`).
//!
//! Mirrored original files and their status:
//!
//! | Original | Status |
//! |---|---|
//! | `finder/main.cpp` (`finder_main`) | Path/sort/read-entry logic ported; window procedure and Direct2D painting stubbed |
//! | `finder/search.cpp` | `Walk`/`Spotlight` ported; `Index` (ADO) and `Smart` ported where mapped |
//! | `finder/textfield.cpp` | Pure logic ported |
//! | `finder/tags.cpp` | Ported (ADS + index file) |
//! | `finder/pastacor.cpp` | Map + tint + icon writing ported |
//! | `finder/padrao.cpp` | Ported (registry verbs) |
//! | `finder/tahoe.cpp` | Settings/state ported; WinRT Composition frame stubbed |
//! | `finder/gfx.cpp` | D3D11/D2D/DComp device setup ported |
//! | `finder/info.cpp` | `Gather` ported; window painting stubbed |
//! | `finder/shadow.cpp` | Layered shadow window ported |
//! | `finder/drop.cpp` | `IDropTarget` ported via `windows::core::implement` |
//! | `finder/media.cpp` | Media Foundation engine ported |
//! | `finder/thumbs.cpp` | Worker pool + `IShellItemImageFactory` ported |
//! | `src/menu/context_menu.cpp` | Re-exported from `c-theme-shell` (shared file) |
//!
//! The C++ `finder.h` globals `g_finderNativo` / `g_finderEmbutido`
//! are `AtomicBool`s here; `ExePath` / `Log` are `exe_path` /
//! `log_line`.

pub mod drop;
pub mod finder_main;
pub mod gfx;
pub mod info;
pub mod media;
pub mod padrao;
pub mod pastacor;
pub mod search;
pub mod shadow;
pub mod tags;
pub mod tahoe;
pub mod textfield;
pub mod thumbs;

/// The shared context menu (`src/menu/context_menu.cpp`), re-exported
/// from `c-theme-shell`.
pub use c_theme_shell::context_menu;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// A `Send` + `Sync` wrapper for values held in `static`s.
///
/// In windows 0.52 the Win32 handle types (`HWND`, …) and COM
/// interfaces were `Send` + `Sync`; in windows 0.58 they wrap
/// `*mut c_void` / `NonNull<c_void>` and lost both markers, so a
/// `static OnceLock<Mutex<HWND>>` no longer compiles. Every `Shared`
/// value in this crate is only ever touched behind a `Mutex` — exactly
/// the sharing contract the 0.52 code relied on — so the wrapper
/// restores it. It is transparent (`Deref`/`DerefMut`) and changes
/// nothing at runtime. (Same wrapper as `c-theme-shell`'s `Shared`.)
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

/// `g_finderNativo` — the Finder runs as the native file browser.
pub static G_FINDER_NATIVO: AtomicBool = AtomicBool::new(false);
/// `g_finderEmbutido` — the Finder runs embedded (dialog host).
pub static G_FINDER_EMBUTIDO: AtomicBool = AtomicBool::new(false);

/// Encode a Rust `&str` as a NUL-terminated UTF-16 `Vec<u16>`.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decode a UTF-16 slice (stopping at the first NUL) to a Rust `String`.
pub fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn log_file() -> &'static Mutex<Option<std::fs::File>> {
    static LOG: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let path = {
            let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
            p.push("Shell");
            p.push("finder.log");
            p
        };
        let f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
        Mutex::new(f)
    })
}

/// `Log(fmt, ...)` — append a line to `%APPDATA%\Shell\finder.log`.
pub fn log_line(msg: &str) {
    use std::io::Write;
    let now = chrono_time();
    if let Some(f) = log_file().lock().unwrap().as_mut() {
        let _ = writeln!(f, "{now} {msg}");
    }
}

fn chrono_time() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}")
}

/// `ExePath(out, n)` — the path of this executable.
pub fn exe_path() -> String {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The Finder app-data directory (`%APPDATA%\Arquivos`).
pub fn appdata_arquivos() -> std::path::PathBuf {
    let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    p.push("Arquivos");
    p
}

/// The shell app-data directory (`%APPDATA%\Shell`).
pub fn appdata_shell() -> std::path::PathBuf {
    let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    p.push("Shell");
    p
}

/// Entry point used by the `c-theme-finder` binary.
pub fn run() -> i32 {
    finder_main::run()
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use std::sync::atomic::Ordering as _UnusedOrdering;
