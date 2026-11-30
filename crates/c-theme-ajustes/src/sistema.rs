//! System settings — original `src/ajustes/sistema.cpp`.
//!
//! From `src/ajustes/ajustes.h` (`sys::`): volume/mute and audio devices,
//! power mode, display-off / sleep timers, battery, brightness,
//! resolutions / refresh rate / scale factor, wallpaper, about info,
//! disks, startup items, theme, keyboard/mouse settings, local users,
//! printers, account picture.
//! Stub in this pass: these map to Win32 system APIs (Core Audio,
//! power management, display settings, registry) that need their own
//! feature-gated implementation in a later step.

/// Placeholder for the system-settings helpers.
pub fn stub() {
    unimplemented!("Win32: ajustes sistema (src/ajustes/sistema.cpp)");
}
