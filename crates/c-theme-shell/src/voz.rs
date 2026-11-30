//! Port of `src/shell/voz.cpp` (`voz` namespace in `shell.h`).
//!
//! Voice input: WinRT speech recognition has no direct mapping in
//! this pass, so the listener is stubbed.

use crate::log_line;

/// `voz::Tipo` — the kind of voice result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tipo {
    /// Partial recognition result.
    Parcial,
    /// Final recognition result.
    Final,
    /// Recognition error.
    Erro,
    /// Privacy error (microphone denied).
    Privacidade,
}

/// `voz::Ouvir(onResult)` — start listening; `onResult` receives the
/// partial/final text (stub: WinRT `SpeechRecognizer`).
pub fn ouvir(_on_result: Box<dyn Fn(Tipo, &str) + Send>) {
    log_line("voz: reconhecimento de voz não implementado nesta passagem");
    unimplemented!("WinRT: voz::Ouvir")
}

/// `voz::Parar()` — stop listening (stub).
pub fn parar() {
    log_line("voz: parar");
}

/// `voz::Ouvindo()` — whether the listener is running.
pub fn ouvindo() -> bool {
    false
}
