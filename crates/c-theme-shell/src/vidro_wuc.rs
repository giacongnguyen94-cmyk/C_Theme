//! Port of `src/shell/vidro_wuc.h` (`backdrop` namespace additions).
//!
//! WinRT Composition helpers used by the glass panels. There is no
//! WinRT compositor in this build (`backdrop::attach` returns
//! `false`), so — exactly as the C++ behaves when `g_comp` is null —
//! there is no compositor to return and no frost brush to build:
//! these are no-ops, not panics.

// Re-export the backdrop style types so callers of `vidro_wuc` see them.
pub use crate::backdrop::{Piece, Style};

/// `backdrop::Compositor()` — the WinRT compositor (none in this
/// build; the C++ returns a null `Compositor` when not attached).
pub fn compositor() {}

/// `backdrop::Frost()` — the shared frost effect (none in this
/// build; the C++ returns `nullptr` when `g_comp` is null).
pub fn frost() {}

/// `backdrop::FrostFor(compositor)` — a frost effect for a compositor
/// (none in this build; the C++ returns a plain host-backdrop brush
/// only when a compositor exists).
pub fn frost_for() {}
