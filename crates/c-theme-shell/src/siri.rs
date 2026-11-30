//! Port of `src/shell/siri.cpp` (`siri` namespace in `shell.h`).
//!
//! The voice assistant panel: WinRT speech has no direct mapping in
//! this pass, so the assistant is stubbed.

use crate::log_line;

/// `siri::Pronta()` — whether the assistant is ready.
pub fn pronta() -> bool {
    false
}

/// `siri::Perguntar(texto)` — ask the assistant (stub: WinRT speech).
pub fn perguntar(_texto: &str) {
    log_line("siri: assistente de voz não implementado nesta passagem");
    unimplemented!("WinRT: siri::Perguntar")
}

/// `siri::Abrir()` — open the assistant panel (stub).
pub fn abrir() {
    unimplemented!("WinRT: siri::Abrir")
}

/// `siri::Aberta()` — whether the assistant panel is open.
pub fn aberta() -> bool {
    false
}
