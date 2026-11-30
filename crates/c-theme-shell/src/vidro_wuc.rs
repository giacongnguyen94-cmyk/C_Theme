//! Port of `src/shell/vidro_wuc.h` (`backdrop` namespace additions).
//!
//! WinRT Composition helpers used by the glass panels. These are the
//! real `backdrop::Compositor` / `Frost` / `FrostFor` from
//! `backdrop.cpp` (see `crate::backdrop`): the compositor is created
//! on first `Attach`, and the frost brush is a host-backdrop brush —
//! the C++ returns `nullptr` when `g_comp` is null, so these return
//! `None` until the compositor exists. The GaussianBlur + Saturation
//! effect-graph frost of the C++ is not ported (see the note on
//! `backdrop::frost`).

// Re-export the backdrop style types so callers of `vidro_wuc` see them.
pub use crate::backdrop::{Piece, Style};
use windows::UI::Composition::{CompositionBrush, Compositor};

/// `backdrop::Compositor()` — the WinRT compositor (`None` until the
/// first successful `Attach`, like the C++ null `Compositor`).
pub fn compositor() -> Option<Compositor> {
    crate::backdrop::compositor()
}

/// `backdrop::Frost()` — the shared frost effect (`None` when there is
/// no compositor yet, like the C++ `nullptr`).
pub fn frost() -> Option<CompositionBrush> {
    crate::backdrop::frost()
}

/// `backdrop::FrostFor(compositor)` — a frost effect for a compositor
/// (a plain host-backdrop brush, like the C++ when a compositor exists).
pub fn frost_for(comp: &Compositor) -> Option<CompositionBrush> {
    crate::backdrop::frost_for(comp)
}
