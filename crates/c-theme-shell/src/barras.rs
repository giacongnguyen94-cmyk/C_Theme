//! Port of `src/shell/barras.cpp` (`barras` namespace in `shell.h`).
//!
//! The title-bar strip watcher. The strip `Thread` itself is the
//! 1152-line `barras.cpp` and is not ported, so `Start` applies the
//! C++ guards and records the running state, and `Stop` clears it;
//! the watcher thread just does not run in this build.

use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};

static RODANDO: AtomicBool = AtomicBool::new(false);

/// `barras::Start()` — start the title-bar strip watcher.
///
/// Port of the `Start` guards (`barras.cpp:1138-1152`): does nothing
/// when the shell is not native or already running, when the
/// `janelas_mac` setting is `0`, or when the
/// `C:\Users\Public\MacTitulo-desligado.txt` flag file exists. The
/// watcher thread itself is not ported, so this only marks the
/// watcher as running and logs that.
pub fn start() {
    if !crate::shell::NATIVO.load(Ordering::Relaxed) || RODANDO.load(Ordering::Relaxed) {
        return;
    }
    if crate::shell::setting("janelas_mac", "1") == "0"
        || std::path::Path::new(r"C:\Users\Public\MacTitulo-desligado.txt").exists()
    {
        log_line("barras: desligada (janelas_mac=0 ou MacTitulo-desligado.txt)");
        return;
    }
    RODANDO.store(true, Ordering::Relaxed);
    log_line("barras: thread de vigia não portada (só o estado é registado)");
}

/// `barras::Stop()` — stop the watcher.
pub fn stop() {
    RODANDO.store(false, Ordering::Relaxed);
}

/// `barras::Rodando()` — whether the watcher is marked running.
pub fn rodando() -> bool {
    RODANDO.load(Ordering::Relaxed)
}
