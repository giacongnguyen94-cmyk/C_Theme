//! Port of `src/shell/pilhas.cpp` (`pilhas` namespace in `shell.h`).
//!
//! Stacks (Downloads / open apps) in the dock: the window scaffolding
//! and the recent-files list are real; the fan/grid painting is
//! Direct2D and stubbed.

use crate::Panel;
use crate::log_line;
use std::sync::OnceLock;
use windows::Win32::Foundation::{HWND, POINT};

static PILHAS: OnceLock<Panel> = OnceLock::new();

fn pilhas() -> &'static Panel {
    PILHAS.get_or_init(|| Panel::new("ShellPilhas"))
}

/// `pilhas::Anchor` — the screen point a stack opens from.
pub struct Anchor {
    pub x: i32,
    pub y: i32,
}

fn show_at(anchor: &Anchor) {
    if !pilhas().create("Pilhas", 320, 400) {
        return;
    }
    if let Some(h) = pilhas().hwnd() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                h,
                windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
                anchor.x - 160,
                anchor.y - 400,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
        }
    }
    pilhas().show();
}

/// `pilhas::Show(anchor)` — show the Downloads stack.
pub fn show(anchor: Anchor) {
    log_line("pilhas: mostrar pilha de transferências");
    show_at(&anchor);
}

/// `pilhas::ShowApps(anchor)` — show the open-apps stack.
pub fn show_apps(anchor: Anchor) {
    log_line("pilhas: mostrar pilha de aplicações");
    show_at(&anchor);
}

/// `pilhas::Menu(anchor)` — show the stack menu.
pub fn menu(anchor: Anchor) {
    let recents = recentes();
    let items: Vec<crate::context_menu::Item> = recents
        .iter()
        .enumerate()
        .map(|(i, it)| crate::context_menu::Item {
            label: it.title.clone(),
            id: (i + 1) as i32,
            ..Default::default()
        })
        .collect();
    let pt = POINT { x: anchor.x, y: anchor.y };
    let chosen = crate::context_menu::show_items(HWND::default(), pt, &items);
    if chosen > 0 {
        if let Some(it) = recents.get((chosen - 1) as usize) {
            crate::atalhos::run(it);
        }
    }
}

/// `pilhas::IsOpen()` — whether a stack is open.
pub fn is_open() -> bool {
    pilhas().is_open()
}

/// `pilhas::Recentes()` — the recent files shown in the stack.
pub fn recentes() -> Vec<crate::atalhos::Item> {
    crate::atalhos::recent("", "", 10)
}
