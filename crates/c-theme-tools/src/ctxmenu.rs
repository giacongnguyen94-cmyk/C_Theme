//! Stub for the `ctxmenu` module (`src/menu/context_menu.h` /
//! `src/menu/context_menu.cpp`, 1572 lines).
//!
//! `menu_teste.cpp` drives its context menu entirely through this
//! module: `ctxmenu::Show` builds the custom owner-drawn glass menu,
//! `DumpToLog` dumps it, `Warmup` pre-warms the shell extensions.
//! That module is a separate source file outside the five tools in
//! this crate, so it has NOT been ported here. The functions below
//! keep the same shape as the C++ API so `menu_teste` ports
//! faithfully, but:
//!
//! * `show` / `dump_to_log` panic with `unimplemented!` — right-click
//!   and `--dump` need the `context_menu.cpp` port first.
//! * `init` / `warmup` / `close` / `is_open` / `forward_owner_msg`
//!   are harmless no-ops: without the menu engine there is nothing
//!   to initialise, warm up, close, or forward to.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::core::HRESULT;

/// `ctxmenu::Options` (`context_menu.h`).
pub struct Options {
    pub demo: bool,
    pub fade_ms: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            demo: false,
            fade_ms: 160,
        }
    }
}

/// `ctxmenu::Result` (`context_menu.h`).
pub struct ShowResult {
    pub chosen: bool,
    pub rename: bool,
    pub verb: String,
    pub hr: HRESULT,
    pub extra: i32,
}

/// `ctxmenu::Init` — no-op stub (see module docs).
pub fn init(_inst: HINSTANCE, _opt: Options) {}

/// `ctxmenu::ForwardOwnerMsg` — no-op stub: no menu is open, so no
/// owner-draw message is ever consumed. Returns `false` like the C++
/// version does when the message is not for the menu.
pub fn forward_owner_msg(_msg: u32, _w: WPARAM, _l: LPARAM, _res: &mut LRESULT) -> bool {
    false
}

/// `ctxmenu::Warmup` — no-op stub (see module docs).
pub fn warmup(_owner: HWND, _folder: &str, _file: &str) {}

/// `ctxmenu::IsOpen` — no-op stub: the menu is never open.
pub fn is_open() -> bool {
    false
}

/// `ctxmenu::Close` — no-op stub (see module docs).
pub fn close() {}

/// `ctxmenu::Show` — the custom Explorer context menu.
///
/// NOT PORTED: needs `src/menu/context_menu.cpp` (custom owner-drawn
/// glass menu over `IContextMenu`). Right-clicking in
/// `c-theme-menu-teste` panics here until that file is ported.
pub fn show(
    _owner: HWND,
    _screen_pt: POINT,
    _folder: &str,
    _paths: &[String],
    _full: bool,
) -> ShowResult {
    unimplemented!("ctxmenu::Show — the Explorer context menu (src/menu/context_menu.cpp, 1572 lines) has not been ported to Rust yet; c-theme-menu-teste right-click needs that port");
}

/// `ctxmenu::DumpToLog` — dumps the menu for a path to the log.
///
/// NOT PORTED: needs `src/menu/context_menu.cpp`. The `--dump` mode
/// of `c-theme-menu-teste` panics here until that file is ported.
pub fn dump_to_log(_owner: HWND, _path: &str, _background: bool) -> bool {
    unimplemented!("ctxmenu::DumpToLog — the Explorer context menu (src/menu/context_menu.cpp, 1572 lines) has not been ported to Rust yet; c-theme-menu-teste --dump needs that port");
}
