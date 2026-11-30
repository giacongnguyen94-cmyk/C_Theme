//! Rich-text editor — original `src/notas/editor.cpp`.
//!
//! The API surface from `src/notas/notas.h` (`editor::`): `SetNote` /
//! `Current`, `Draw` (DirectWrite text layout over a Direct2D context),
//! `OnKey` / `OnChar`, `OnMouseDown` / `OnMouseMove`, `OnWheel`, caret
//! and focus handling, styles and attributes (`ApplyStyle`, `ToggleAttr`,
//! `SetHighlight`, `ToggleList`, `Indent`, `ToggleChecked`), tables
//! (`InsertTable`, `Table`), transforms, undo/redo, copy/paste and
//! attachments (`InsertAttachment`, `AiTake` / `AiReplace`).
//! Stub in this pass: the editor draws with DirectWrite/Direct2D and
//! depends on the Finder Direct2D helpers, which are a separate
//! workstream crate.

/// Placeholder for the rich-text editor.
pub fn stub() {
    unimplemented!("Win32/Direct2D: notas editor (src/notas/editor.cpp)");
}
