//! Port of `src/shell/seletor.cpp` (`seletor` namespace in `shell.h`).
//!
//! The app switcher (Alt+Tab replacement): the selection state is
//! real; the Direct2D painting is stubbed.

use crate::Panel;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

static SELETOR: OnceLock<Panel> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SEL: OnceLock<Mutex<usize>> = OnceLock::new();

fn seletor() -> &'static Panel {
    SELETOR.get_or_init(|| Panel::new("ShellSeletor"))
}

fn sel() -> &'static Mutex<usize> {
    SEL.get_or_init(|| Mutex::new(0))
}

/// `seletor::Create(hi)` — create the switcher window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    seletor().create("Seletor", 700, 120)
}

/// `seletor::IsActive()` — whether the switcher is open.
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `seletor::Step(dir)` — move the selection by `dir` (±1).
pub fn step(dir: i32) {
    let apps = crate::apps::list().lock().unwrap();
    if apps.is_empty() {
        return;
    }
    let mut s = sel().lock().unwrap();
    let n = apps.len() as i32;
    let cur = *s as i32;
    let next = (cur + dir).rem_euclid(n);
    *s = next as usize;
    ACTIVE.store(true, Ordering::Relaxed);
    seletor().show();
}

/// `seletor::Key(vk)` — a key press in the switcher (stub: the key
/// handling is Direct2D-bound in the C++).
pub fn key(_vk: u32) {
    unimplemented!("Direct2D: seletor::Key")
}

/// `seletor::Release()` — close the switcher and activate the selection.
pub fn release() {
    ACTIVE.store(false, Ordering::Relaxed);
    seletor().hide();
    let apps = crate::apps::list().lock().unwrap();
    let s = *sel().lock().unwrap();
    if let Some(app) = apps.get(s) {
        crate::apps::activate(app);
    }
}

/// `seletor::IconsChanged()` — the app icons changed.
pub fn icons_changed() {
    if let Some(h) = seletor().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}
