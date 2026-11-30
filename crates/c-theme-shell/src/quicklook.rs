//! Port of `src/shell/quicklook.cpp` (`quicklook` namespace in
//! `shell.h`).
//!
//! Quick Look: the preview window scaffolding is real; the file
//! preview rendering is stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};

static QL: OnceLock<Panel> = OnceLock::new();
static PATH: OnceLock<Mutex<String>> = OnceLock::new();

fn ql() -> &'static Panel {
    QL.get_or_init(|| Panel::new("ShellQuickLook"))
}

fn path() -> &'static Mutex<String> {
    PATH.get_or_init(|| Mutex::new(String::new()))
}

/// `quicklook::Toggle(path)` — toggle the Quick Look preview for a file.
pub fn toggle(p: &str) {
    if ql().is_open() && *path().lock().unwrap() == p {
        close();
        return;
    }
    *path().lock().unwrap() = p.to_string();
    ql().create("Quick Look", 800, 600);
    ql().show();
}

/// `quicklook::Close()` — close the preview.
pub fn close() {
    ql().hide();
    *path().lock().unwrap() = String::new();
}

/// `quicklook::IsOpen()` — whether the preview is open.
pub fn is_open() -> bool {
    ql().is_open()
}

/// `quicklook::Path()` — the file being previewed.
pub fn path_get() -> String {
    path().lock().unwrap().clone()
}
