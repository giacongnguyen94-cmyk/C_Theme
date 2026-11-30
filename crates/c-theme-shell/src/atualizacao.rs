//! Port of `src/shell/atualizacao.cpp` (`atualizacao` namespace in
//! `shell.h`).
//!
//! Update toasts use WinRT toast notifications, which have no direct
//! equivalent in this pass. `Avisar` records the notification in the
//! shell log so the message is never silently lost.

use crate::log_line;

/// `atualizacao::Avisar(title, body)` — show an update toast (WinRT
/// toast stubbed; the message is logged).
pub fn avisar(title: &str, body: &str) {
    log_line(&format!("atualização: {title} — {body}"));
}
