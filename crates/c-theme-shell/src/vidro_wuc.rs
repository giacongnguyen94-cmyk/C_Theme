//! Port of `src/shell/vidro_wuc.h` (`backdrop` namespace additions).
//!
//! WinRT Composition helpers used by the glass panels. The WinRT
//! Composition layer has no direct equivalent in this pass; all three
//! functions are stubs.

// Re-export the backdrop style types so callers of `vidro_wuc` see them.
pub use crate::backdrop::{Piece, Style};

/// `backdrop::Compositor()` — the WinRT compositor (stub).
pub fn compositor() {
    unimplemented!("WinRT: backdrop::Compositor (vidro_wuc)")
}

/// `backdrop::Frost()` — the shared frost effect (stub).
pub fn frost() {
    unimplemented!("WinRT: backdrop::Frost (vidro_wuc)")
}

/// `backdrop::FrostFor(compositor)` — a frost effect for a compositor (stub).
pub fn frost_for() {
    unimplemented!("WinRT: backdrop::FrostFor (vidro_wuc)")
}
