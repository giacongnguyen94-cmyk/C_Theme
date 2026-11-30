//! Radios / connectivity — port of `src/ajustes/radios.cpp`
//! (`sys::` in `src/ajustes/ajustes.h`).
//!
//! Implemented for real with the Win32 WLAN API:
//! `RadioState` / `SetRadio`, `WifiPresent`, `WifiNetworks` (live
//! scan via `WlanOpenHandle` / `WlanEnumInterfaces` /
//! `WlanGetAvailableNetworkList`), and the appearance radio options
//! used by the Tela page. `WifiConnect` / `WifiDisconnect` are not
//! ported (they need profile XML + `WlanConnect`, plus a password
//! sheet); the network rows are display-only.
//!
//! Bluetooth is NOT ported: `bluetooth_devices()` keeps the original
//! API shape but is an honest stub — enumerating Bluetooth devices
//! needs the `Win32_Devices_Bluetooth` feature, which is not enabled
//! in this crate.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::*;

/// On/off state of the two radios.
#[derive(Clone, Copy, Debug, Default)]
pub struct RadioState {
    pub wifi: bool,
    pub bt: bool,
}

/// `sys::SetRadio` — set one radio on/off (stored by the caller).
pub fn set_radio(state: &mut RadioState, wifi: bool, on: bool) {
    if wifi {
        state.wifi = on;
    } else {
        state.bt = on;
    }
}

#[derive(Clone, Debug)]
pub struct WifiNet {
    pub ssid: String,
    pub signal: u32, // 0..=100
    pub security: bool,
    pub connected: bool,
}

/// `sys::WifiPresent` — is there a WLAN adapter at all?
pub fn wifi_present() -> bool {
    unsafe {
        let mut negotiated: u32 = 0;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated, &mut handle) != 0 || handle.is_invalid() {
            return false;
        }
        let _ = WlanCloseHandle(handle, None);
        true
    }
}

/// `sys::WifiNetworks` — live scan of visible networks.
pub fn wifi_networks() -> Vec<WifiNet> {
    let mut out = Vec::new();
    unsafe {
        let mut negotiated: u32 = 0;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut negotiated, &mut handle) != 0 || handle.is_invalid() {
            return out;
        }
        let mut iflist: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut iflist) != 0 || iflist.is_null() {
            let _ = WlanCloseHandle(handle, None);
            return out;
        }
        let n_if = (*iflist).dwNumberOfItems as usize;
        let if_base = (*iflist).InterfaceInfo.as_ptr() as usize;
        let if_size = std::mem::size_of::<WLAN_INTERFACE_INFO>();
        for i in 0..n_if {
            let iface = &*((if_base + i * if_size) as *const WLAN_INTERFACE_INFO);
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(handle, &(*iface).InterfaceGuid, 0, None, &mut list) != 0
                || list.is_null()
            {
                continue;
            }
            let n = (*list).dwNumberOfItems as usize;
            let base = (*list).Network.as_ptr() as usize;
            let size = std::mem::size_of::<WLAN_AVAILABLE_NETWORK>();
            for j in 0..n {
                let net = &*((base + j * size) as *const WLAN_AVAILABLE_NETWORK);
                let ssid_len = (*net).dot11Ssid.uSSIDLength as usize;
                let ssid = String::from_utf8_lossy(&(*net).dot11Ssid.ucSSID[..ssid_len]).to_string();
                if ssid.is_empty() {
                    continue;
                }
                out.push(WifiNet {
                    ssid,
                    signal: (*net).wlanSignalQuality,
                    security: (*net).bSecurityEnabled.as_bool(),
                    connected: (*net).dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                });
            }
            WlanFreeMemory(list as *const _);
        }
        WlanFreeMemory(iflist as *const _);
        let _ = WlanCloseHandle(handle, None);
    }
    out.sort_by(|a, b| b.signal.cmp(&a.signal));
    out.dedup_by(|a, b| a.ssid == b.ssid);
    out
}

/// Appearance radio options for the Tela page.
pub fn appearance_options() -> [&'static str; 3] {
    ["Claro", "Escuro", "Automático"]
}

/// Bluetooth devices (`sys::BluetoothDevices` in the original).
/// Not ported: needs the `Win32_Devices_Bluetooth` feature
/// (`BluetoothFindFirstDevice`), which is not enabled here.
#[allow(dead_code)]
pub fn bluetooth_devices() -> Vec<String> {
    unimplemented!("Win32: Bluetooth enumeration (src/ajustes/radios.cpp)");
}

/// Wi-Fi connect (`sys::WifiConnect` in the original). Not ported:
/// needs profile XML + `WlanConnect` and a password sheet.
#[allow(dead_code)]
pub fn wifi_connect(_ssid: &str, _password: &str) {
    unimplemented!("Win32: WlanConnect (src/ajustes/radios.cpp)");
}
