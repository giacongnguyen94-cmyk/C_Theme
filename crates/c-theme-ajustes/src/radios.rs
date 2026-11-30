//! Radios / connectivity — original `src/ajustes/radios.cpp`.
//!
//! From `src/ajustes/ajustes.h` (`sys::`): `RadioState` / `SetRadio`
//! (`RADIO_WIFI`, `RADIO_BT`), Wi-Fi scan/connect (`WifiPresent`,
//! `WifiCurrent`, `WifiNetworks`, `WifiConnect`, `WifiDisconnect`) and
//! Bluetooth devices (`BluetoothDevices`).
//! Stub in this pass: these map to the Win32 WLAN and Bluetooth APIs,
//! which are not in the enabled `windows`-crate feature set and would need
//! their own feature-gated implementation.

/// Placeholder for the Wi-Fi / Bluetooth radio helpers.
pub fn stub() {
    unimplemented!("Win32: ajustes radios (src/ajustes/radios.cpp)");
}
