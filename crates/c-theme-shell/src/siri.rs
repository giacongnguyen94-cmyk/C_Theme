//! Port of `src/shell/siri.cpp` (`siri` namespace in `shell.h`).
//!
//! The voice assistant panel: WinRT speech has no direct mapping in
//! this pass, so the assistant is stubbed.

use crate::log_line;

/// `siri::Pronta()` — whether the assistant is ready.
pub fn pronta() -> bool {
    false
}

/// `siri::Perguntar(texto)` — ask the assistant.
///
/// The 809-line assistant panel and its AI backend (`comum/siri.h`)
/// are not ported, so this logs and returns: panicking here would
/// break the caller for a feature that cannot run yet.
pub fn perguntar(texto: &str) {
    log_line(&format!("siri: pergunta ignorada (assistente não portado): {texto}"));
}

/// `siri::Abrir()` — open the assistant panel.
///
/// Not ported (see `perguntar`): logs and returns instead of
/// panicking.
pub fn abrir() {
    log_line("siri: painel do assistente não portado");
}

/// `siri::Aberta()` — whether the assistant panel is open.
pub fn aberta() -> bool {
    false
}
