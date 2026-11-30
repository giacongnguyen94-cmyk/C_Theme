//! Port of `src/shell/brilho.cpp` (`brilho` namespace in `shell.h`).
//!
//! The brightness watcher: WMI has no direct `windows`-crate mapping
//! in this pass, so the watcher is stubbed; brightness changes are
//! reported to the island.

use crate::log_line;

/// `brilho::Start()` — start the WMI brightness watcher (stub).
pub fn start() {
    log_line("brilho: vigia WMI não implementado nesta passagem");
    unimplemented!("Win32: brilho::Start (WMI sem mapeamento direto no windows crate)")
}
