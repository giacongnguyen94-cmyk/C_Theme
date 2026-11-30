//! Port of `src/shell/notarapida.cpp` (`notarapida` namespace in
//! `shell.h`).
//!
//! The quick-note corner tile: the window scaffolding and the note
//! file are real; the Direct2D painting is stubbed.

use crate::Panel;
use crate::log_line;
use std::sync::OnceLock;

static NOTA: OnceLock<Panel> = OnceLock::new();

fn nota() -> &'static Panel {
    NOTA.get_or_init(|| Panel::new("ShellNotaRapida"))
}

/// `notarapida::Path()` — the quick-note file (internal helper).
pub fn path() -> std::path::PathBuf {
    let mut p = crate::appdata_shell();
    p.push("nota-rapida.txt");
    p
}

/// `notarapida::Create()` — open the quick-note tile.
pub fn create() {
    if nota().create("Nota Rápida", 320, 240) {
        log_line("notarapida: nota aberta");
    }
}

/// `notarapida::Text()` — the note text (internal helper).
pub fn text() -> String {
    std::fs::read_to_string(path()).unwrap_or_default()
}

/// `notarapida::SetText(t)` — save the note text (internal helper).
pub fn set_text(t: &str) {
    let _ = std::fs::write(path(), t);
}
