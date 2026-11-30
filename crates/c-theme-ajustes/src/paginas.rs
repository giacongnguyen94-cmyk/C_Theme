//! Settings pages — original `src/ajustes/paginas.cpp`.
//!
//! The page system from `src/ajustes/ajustes.h` (`aj::Page` / `aj::Group` /
//! `aj::Row` builders: `Push`, `Rebuild`, `Redraw`, `SidebarItems`,
//! `SidebarIndexFor`, `OpenUpdatePage`) draws every settings page with
//! Direct2D. That drawing cannot be faithfully completed in this pass:
//! it depends on the Finder Direct2D helpers (`gfx`, `shadow`,
//! `textfield`, `tahoe`), which are a separate workstream crate.
//! The window shell in `main.rs` is real; the page rendering is a stub.

/// Placeholder for the settings-page builders.
pub fn stub() {
    unimplemented!("Win32/Direct2D: ajustes paginas (src/ajustes/paginas.cpp)");
}
