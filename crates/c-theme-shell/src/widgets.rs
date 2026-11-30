//! Port of `src/shell/widgets.cpp` (`widgets` namespace in `shell.h`).
//!
//! Desktop widgets: the panel scaffolding is real; the weather summary
//! comes from the weather app data, and the Direct2D painting is
//! stubbed.

use crate::Panel;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, RECT};

static WIDGETS: OnceLock<Panel> = OnceLock::new();
static AREAS: OnceLock<Mutex<Vec<RECT>>> = OnceLock::new();

fn widgets() -> &'static Panel {
    WIDGETS.get_or_init(|| Panel::new("ShellWidgets"))
}

fn areas() -> &'static Mutex<Vec<RECT>> {
    AREAS.get_or_init(|| Mutex::new(Vec::new()))
}

/// `widgets::ResumoTempo()` — the weather summary line for the widget.
pub fn resumo_tempo() -> String {
    // The C++ reads the weather app's cached summary; no cache is
    // available in this pass, so the widget shows an empty summary.
    String::new()
}

/// `widgets::Create(hi)` — create the widgets window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    widgets().create("Widgets", 1200, 800)
}

/// `widgets::Areas()` — the widget areas on the desktop.
pub fn areas_list() -> Vec<RECT> {
    areas().lock().unwrap().clone()
}

/// `widgets::EditMenu(pt)` — show the widget edit menu at `pt`.
///
/// Port of `widgets::EditMenu` (`widgets.cpp`): nothing when there
/// are no widget areas; otherwise one item per area plus "Organizar
/// Widgets" (id 2), shown via the shared context menu. Toggling a
/// widget needs the unported widget registry, so the choice is only
/// logged here.
pub fn edit_menu(pt: windows::Win32::Foundation::POINT) {
    let areas = areas().lock().unwrap();
    if areas.is_empty() {
        return;
    }
    let mut items: Vec<crate::context_menu::Item> = areas
        .iter()
        .enumerate()
        .map(|(i, _)| crate::context_menu::Item {
            label: format!("Widget {}", i + 1),
            id: 10 + i as i32,
            ..Default::default()
        })
        .collect();
    items.push(crate::context_menu::Item {
        label: "Organizar Widgets".to_string(),
        id: 2,
        ..Default::default()
    });
    drop(areas);
    let Some(owner) = widgets().hwnd() else { return };
    let chosen = crate::context_menu::show_items(owner, pt, &items);
    if chosen != 0 {
        crate::log_line(&format!("widgets: menu escolheu {chosen} (alternância não implementada)"));
    }
}

/// `widgets::SettingsChanged()` — the widget settings changed.
pub fn settings_changed() {
    if let Some(h) = widgets().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
