//! Radios / connectivity — port of `src/ajustes/radios.cpp`
//! (`sys::` in `src/ajustes/ajustes.h`) and the Wi-Fi / Bluetooth
//! helpers in `src/ajustes/sistema.cpp`.
//!
//! Implemented for real with the Win32 WLAN and Bluetooth APIs:
//! `RadioState` / `SetRadio`, `WifiPresent`, `WifiNetworks` (live
//! scan via `WlanOpenHandle` / `WlanEnumInterfaces` /
//! `WlanGetAvailableNetworkList`), `WifiConnect` (profile XML +
//! `WlanSetProfile` + `WlanConnect`; a secure network with no saved
//! profile prompts for its password with a small modal Win32 dialog
//! built from an in-memory dialog template, mirroring the original
//! `AskText` password sheet in `paginas.cpp`), and
//! `BluetoothDevices` (live enumeration via
//! `BluetoothFindFirstDevice` / `BluetoothFindNextDevice`,
//! returning remembered / authenticated devices, connected first —
//! exactly like the original).
//!
//! A machine with no Bluetooth radio simply yields an empty list;
//! nothing here panics on missing hardware.

use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
    BluetoothFindFirstDevice, BluetoothFindNextDevice,
};
use windows::Win32::Foundation::{HANDLE, HINSTANCE, HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, DLGTEMPLATE, DS_CENTER, DS_MODALFRAME,
    DialogBoxIndirectParamW, ES_AUTOHSCROLL, ES_PASSWORD, EndDialog, GetDlgItemTextW,
    GetWindowLongPtrW, IDOK, IDCANCEL, SetWindowLongPtrW, WINDOW_LONG_PTR_INDEX, WM_CLOSE,
    WM_COMMAND, WM_INITDIALOG, WS_BORDER, WS_CAPTION, WS_CHILD, WS_POPUP, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{GUID, PCWSTR};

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

/// Decode a NUL-terminated UTF-16 Windows string.
fn utf16_z(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// One Bluetooth device (`sys::BtDev` in the original), plus its
/// address — the original only surfaced name / connected / class,
/// the address comes from the same `BLUETOOTH_DEVICE_INFO`.
#[derive(Clone, Debug)]
pub struct BtDev {
    pub name: String,
    pub address: String, // "AA:BB:CC:DD:EE:FF"
    pub connected: bool,
    pub class: u32,
}

/// `sys::BluetoothDevices` — remembered / authenticated devices
/// from the real Bluetooth stack (`BluetoothFindFirstDevice` /
/// `BluetoothFindNextDevice`, `bluetoothapis.dll`).
/// Returns an empty list when there is no Bluetooth radio or no
/// device — never panics.
pub fn bluetooth_devices() -> Vec<BtDev> {
    let mut out: Vec<BtDev> = Vec::new();
    unsafe {
        let mut params = BLUETOOTH_DEVICE_SEARCH_PARAMS::default();
        params.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32;
        params.fReturnAuthenticated = TRUE;
        params.fReturnRemembered = TRUE;
        params.fReturnConnected = TRUE;
        // `fIssueInquiry` stays FALSE, like the original: return the
        // cached paired / remembered devices, no fresh inquiry.
        let mut info = BLUETOOTH_DEVICE_INFO::default();
        info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        let Ok(find) = BluetoothFindFirstDevice(&params, &mut info) else {
            return out;
        };
        loop {
            if info.fRemembered.as_bool() || info.fAuthenticated.as_bool() {
                // `BLUETOOTH_ADDRESS` stores the bytes little-endian;
                // display most-significant byte first.
                let b = info.Address.Anonymous.rgBytes;
                out.push(BtDev {
                    name: utf16_z(&info.szName),
                    address: format!(
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                        b[5], b[4], b[3], b[2], b[1], b[0]
                    ),
                    connected: info.fConnected.as_bool(),
                    class: info.ulClassofDevice,
                });
            }
            info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    // Connected devices first, like the original.
    out.sort_by(|a, b| b.connected.cmp(&a.connected));
    out
}

// ---------------------------------------------------------------------
// Wi-Fi connect
// ---------------------------------------------------------------------

/// An open WLAN client handle plus the first interface — the
/// original's `Wlan()` / `WlanIf()` pair. Closes the handle on drop.
struct WlanSession {
    handle: HANDLE,
    guid: GUID,
}

impl WlanSession {
    fn open() -> Option<Self> {
        unsafe {
            let mut negotiated: u32 = 0;
            let mut handle = HANDLE::default();
            if WlanOpenHandle(2, None, &mut negotiated, &mut handle) != 0 || handle.is_invalid() {
                return None;
            }
            let mut iflist: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut iflist) != 0 || iflist.is_null() {
                let _ = WlanCloseHandle(handle, None);
                return None;
            }
            if (*iflist).dwNumberOfItems == 0 {
                WlanFreeMemory(iflist as *const _);
                let _ = WlanCloseHandle(handle, None);
                return None;
            }
            let guid = (*iflist).InterfaceInfo[0].InterfaceGuid;
            WlanFreeMemory(iflist as *const _);
            Some(WlanSession { handle, guid })
        }
    }
}

impl Drop for WlanSession {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.handle, None);
        }
    }
}

/// One visible network, with the profile / auth details
/// `wifi_connect` needs (the original kept these in the
/// `g_wifiProfile` / `g_wifiAuth` maps filled by `WifiNetworks`).
struct ScannedNet {
    ssid: String,
    profile: Option<String>,
    auth: DOT11_AUTH_ALGORITHM,
    secure: bool,
}

fn available_networks(handle: HANDLE, guid: &GUID) -> Vec<ScannedNet> {
    let mut out = Vec::new();
    unsafe {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        if WlanGetAvailableNetworkList(handle, guid, 0, None, &mut list) != 0 || list.is_null() {
            return out;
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
            let has_profile = (*net).dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
            out.push(ScannedNet {
                ssid,
                profile: if has_profile {
                    let p = utf16_z(&(*net).strProfileName);
                    if p.is_empty() { None } else { Some(p) }
                } else {
                    None
                },
                auth: (*net).dot11DefaultAuthAlgorithm,
                secure: (*net).bSecurityEnabled.as_bool(),
            });
        }
        WlanFreeMemory(list as *const _);
    }
    out
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Profile-XML `<authentication>` value for an auth algorithm,
/// mirroring the original (`WPA3SAE` / `WPAPSK` / `WPA2PSK`).
fn auth_name(auth: DOT11_AUTH_ALGORITHM, secure: bool) -> &'static str {
    if !secure {
        "open"
    } else if auth == DOT11_AUTH_ALGO_WPA3_SAE {
        "WPA3SAE"
    } else if auth == DOT11_AUTH_ALGO_WPA_PSK {
        "WPAPSK"
    } else {
        // RSNA_PSK (the default) and everything else: WPA2-PSK.
        "WPA2PSK"
    }
}

/// Connect using an already-saved profile name.
fn wlan_connect_profile(session: &WlanSession, profile: &str) -> bool {
    let profile_w: Vec<u16> = profile.encode_utf16().chain(std::iter::once(0)).collect();
    let params = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(profile_w.as_ptr()),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: dot11_BSS_type_infrastructure,
        dwFlags: 0,
    };
    unsafe { WlanConnect(session.handle, &session.guid, &params, None) == 0 }
}

/// Build (or overwrite) the profile XML for `ssid` and connect.
/// Mirrors `sys::WifiConnect` in `src/ajustes/sistema.cpp`.
fn wlan_connect_new_profile(
    session: &WlanSession,
    ssid: &str,
    password: &str,
    auth: DOT11_AUTH_ALGORITHM,
    secure: bool,
) -> bool {
    let auth = auth_name(auth, secure);
    let enc = if secure { "AES" } else { "none" };
    let mut xml = format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{0}</name><SSIDConfig><SSID><name>{0}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{1}</authentication><encryption>{2}</encryption><useOneX>false</useOneX></authEncryption>",
        xml_escape(ssid),
        auth,
        enc
    );
    if secure {
        xml.push_str(&format!(
            "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            xml_escape(password)
        ));
    }
    xml.push_str("</security></MSM></WLANProfile>");
    let xml_w: Vec<u16> = xml.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut reason: u32 = 0;
        if WlanSetProfile(
            session.handle,
            &session.guid,
            0,
            PCWSTR(xml_w.as_ptr()),
            PCWSTR::null(),
            TRUE,
            None,
            &mut reason,
        ) != 0
        {
            return false;
        }
    }
    wlan_connect_profile(session, ssid)
}

// --- Wi-Fi password dialog (in-memory dialog template) -------------

/// Where the password dialog hands its result back: the dialog
/// procedure has no closure, so the buffer travels in `DWLP_USER`.
struct PwdCapture {
    text: [u16; 128],
    len: usize,
}

const PWD_EDIT_ID: i32 = 101;
/// `DWLP_USER` is not bound by `windows` 0.58; its documented value.
const DWLP_USER_INDEX: WINDOW_LONG_PTR_INDEX = WINDOW_LONG_PTR_INDEX(8);

unsafe extern "system" fn wifi_password_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(hwnd, DWLP_USER_INDEX, lparam.0);
            1
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            if id == IDOK.0 {
                let cap = GetWindowLongPtrW(hwnd, DWLP_USER_INDEX) as *mut PwdCapture;
                if !cap.is_null() {
                    let n = GetDlgItemTextW(hwnd, PWD_EDIT_ID, &mut (*cap).text);
                    (*cap).len = n as usize;
                }
                let _ = EndDialog(hwnd, 1);
                1
            } else if id == IDCANCEL.0 {
                let _ = EndDialog(hwnd, 0);
                1
            } else {
                0
            }
        }
        WM_CLOSE => {
            let _ = EndDialog(hwnd, 0);
            1
        }
        _ => 0,
    }
}

fn tpl_u32(buf: &mut Vec<u16>, v: u32) {
    buf.push((v & 0xFFFF) as u16);
    buf.push((v >> 16) as u16);
}

fn tpl_str(buf: &mut Vec<u16>, s: &str) {
    buf.extend(s.encode_utf16());
    buf.push(0);
}

/// Align the buffer to a DWORD boundary, as dialog templates require.
fn tpl_align(buf: &mut Vec<u16>) {
    while buf.len() % 2 != 0 {
        buf.push(0);
    }
}

/// One `DLGITEMTEMPLATE` entry: style, position, id, predefined
/// control class atom (`0x0080` button, `0x0081` edit, `0x0082`
/// static), text, and no creation data.
#[allow(clippy::too_many_arguments)]
fn tpl_item(
    buf: &mut Vec<u16>,
    style: u32,
    x: i16,
    y: i16,
    cx: i16,
    cy: i16,
    id: u16,
    class_atom: u16,
    text: &str,
) {
    tpl_align(buf);
    tpl_u32(buf, style);
    tpl_u32(buf, 0); // dwExtendedStyle
    buf.push(x as u16);
    buf.push(y as u16);
    buf.push(cx as u16);
    buf.push(cy as u16);
    buf.push(id);
    buf.push(0xFFFF);
    buf.push(class_atom);
    tpl_str(buf, text);
    buf.push(0); // no creation data
}

/// Ask the user for a Wi-Fi password with a small modal dialog
/// built from an in-memory template (no .rc resource — this crate
/// has none). Returns `None` when the user cancels or leaves the
/// password empty.
fn prompt_wifi_password(ssid: &str) -> Option<String> {
    let mut tpl: Vec<u16> = Vec::new();
    let style = WS_POPUP.0
        | WS_VISIBLE.0
        | WS_CAPTION.0
        | WS_SYSMENU.0
        | DS_MODALFRAME as u32
        | DS_CENTER as u32;
    tpl_u32(&mut tpl, style);
    tpl_u32(&mut tpl, 0); // dwExtendedStyle
    tpl.push(4); // cdit
    tpl.push(0); // x
    tpl.push(0); // y
    tpl.push(210); // cx (dialog units)
    tpl.push(62); // cy
    tpl.push(0); // menu: none
    tpl.push(0); // class: default dialog class
    tpl_str(&mut tpl, "Wi-Fi");
    tpl_item(
        &mut tpl,
        WS_CHILD.0 | WS_VISIBLE.0,
        7,
        7,
        196,
        12,
        0xFFFF,
        0x0082, // STATIC
        &format!("Senha da rede Wi-Fi “{ssid}”:"),
    );
    tpl_item(
        &mut tpl,
        WS_CHILD.0 | WS_VISIBLE.0 | WS_BORDER.0 | WS_TABSTOP.0 | ES_PASSWORD as u32 | ES_AUTOHSCROLL as u32,
        7,
        22,
        196,
        14,
        PWD_EDIT_ID as u16,
        0x0081, // EDIT
        "",
    );
    tpl_item(
        &mut tpl,
        WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
        93,
        42,
        50,
        14,
        IDOK.0 as u16,
        0x0080, // BUTTON
        "Conectar",
    );
    tpl_item(
        &mut tpl,
        WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
        149,
        42,
        54,
        14,
        IDCANCEL.0 as u16,
        0x0080, // BUTTON
        "Cancelar",
    );

    let mut cap = PwdCapture { text: [0; 128], len: 0 };
    let hinstance =
        unsafe { GetModuleHandleW(PCWSTR::null()) }.map(|m| HINSTANCE(m.0)).unwrap_or_default();
    let ret = unsafe {
        DialogBoxIndirectParamW(
            hinstance,
            tpl.as_ptr() as *const DLGTEMPLATE,
            HWND::default(),
            Some(wifi_password_proc),
            LPARAM(&mut cap as *mut PwdCapture as isize),
        )
    };
    if ret == 1 && cap.len > 0 {
        Some(String::from_utf16_lossy(&cap.text[..cap.len]))
    } else {
        None
    }
}

/// `sys::WifiConnect` — connect to `ssid`, building a profile from
/// XML when needed. Returns `true` when `WlanConnect` accepts the
/// request (the connection itself completes asynchronously).
///
/// Mirrors the original (`src/ajustes/sistema.cpp`): a known profile
/// is reused when no password is given; otherwise a profile is built
/// from the network's auth algorithm (WPA2-PSK by default) and set
/// with `WlanSetProfile`. A secure network with no saved profile and
/// no password prompts for the password first, like the original's
/// `AskText` sheet in `paginas.cpp`.
pub fn wifi_connect(ssid: &str, password: &str) -> bool {
    if ssid.is_empty() {
        return false;
    }
    let Some(session) = WlanSession::open() else {
        return false;
    };
    let nets = available_networks(session.handle, &session.guid);
    let found = nets.iter().find(|n| n.ssid == ssid);
    let password: String = if password.is_empty() {
        if let Some(net) = found {
            // Saved profile: connect with it, no password needed.
            if let Some(profile) = &net.profile {
                return wlan_connect_profile(&session, profile);
            }
            // Open network: an empty-password profile is enough.
            if !net.secure {
                return wlan_connect_new_profile(&session, ssid, "", net.auth, false);
            }
        }
        // Secure network, no saved profile, no password: ask.
        match prompt_wifi_password(ssid) {
            Some(pw) if !pw.is_empty() => pw,
            _ => return false,
        }
    } else {
        password.to_string()
    };
    let (auth, secure) = match found {
        Some(net) => (net.auth, net.secure),
        // SSID not in the scan: assume WPA2-PSK, like the original
        // did for unknown networks.
        None => (DOT11_AUTH_ALGO_RSNA_PSK, true),
    };
    wlan_connect_new_profile(&session, ssid, &password, auth, secure)
}
