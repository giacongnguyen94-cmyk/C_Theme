//! Port of `src/shell/mesas.cpp` (`mesas` namespace in `shell.h`).
//!
//! Virtual desktops. `MoveWindow` uses the public
//! `IVirtualDesktopManager`; switch / create / remove go through the
//! undocumented `IVirtualDesktopManagerInternal` COM interface and are
//! stubbed (the CLSID is known but the interface is not in the
//! `windows` crate).

use windows::Win32::Foundation::HWND;

/// `mesas::MoveWindow(h, index)` — stub: the public
/// `IVirtualDesktopManager` in windows 0.58 has no `GetCount` /
/// `GetDesktopByIndex` (those live on the undocumented
/// `IVirtualDesktopManagerInternal`, like `Switch` / `Create` /
/// `Remove` below), so the desktop cannot be resolved by index here.
pub fn move_window(_h: HWND, _index: i32) -> bool {
    unimplemented!("Win32: mesas::MoveWindow (IVirtualDesktopManager sem GetCount/GetDesktopByIndex no windows 0.58)")
}

/// `mesas::Switch(index)` — switch to virtual desktop `index` (stub:
/// undocumented `IVirtualDesktopManagerInternal` not in the `windows`
/// crate).
pub fn switch(_index: i32) -> bool {
    unimplemented!("COM: mesas::Switch (IVirtualDesktopManagerInternal não documentado)")
}

/// `mesas::Create()` — create a new virtual desktop (stub: undocumented).
pub fn create() -> bool {
    unimplemented!("COM: mesas::Create (IVirtualDesktopManagerInternal não documentado)")
}

/// `mesas::Remove(index)` — remove virtual desktop `index` (stub:
/// undocumented).
pub fn remove(_index: i32) -> bool {
    unimplemented!("COM: mesas::Remove (IVirtualDesktopManagerInternal não documentado)")
}
