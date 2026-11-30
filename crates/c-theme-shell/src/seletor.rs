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

/// `seletor::Key(vk)` — a key press in the switcher.
///
/// Port of `seletor::Key` (`seletor.cpp`): Escape closes without
/// committing, Left/Right move the selection, `Q` quits the selected
/// app and `H` hides it. (The C++ also erases a quit app from its
/// switcher-only list; the Rust switcher reads the shared app list,
/// which has no separate copy to erase.)
pub fn key(vk: u32) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_LEFT, VK_RIGHT};
    if vk == VK_ESCAPE.0 as u32 {
        ACTIVE.store(false, Ordering::Relaxed);
        seletor().hide();
        return;
    }
    if vk == VK_LEFT.0 as u32 {
        step(-1);
        return;
    }
    if vk == VK_RIGHT.0 as u32 {
        step(1);
        return;
    }
    if vk == b'Q' as u32 || vk == b'H' as u32 {
        let apps = crate::apps::list().lock().unwrap();
        let s = *sel().lock().unwrap();
        if let Some(app) = apps.get(s) {
            if vk == b'Q' as u32 {
                crate::apps::quit(app);
            } else {
                crate::apps::hide(app);
            }
        }
    }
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
