//! Port of `src/shell/central.cpp` (`central` namespace in `shell.h`).
//!
//! The control center panel. The window scaffolding is real; the
//! brightness step uses the physical-monitor API (`GetMonitorBrightness`
//! / `SetMonitorBrightness`) instead of WMI. Bluetooth batteries come
//! from WinRT in the C++ and are stubbed here.

use crate::Panel;
use crate::log_line;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};

static CENTRAL: OnceLock<Panel> = OnceLock::new();

fn central() -> &'static Panel {
    CENTRAL.get_or_init(|| Panel::new("ShellCentral"))
}

/// `central::BluetoothBattery` — a Bluetooth device battery.
pub struct BluetoothBattery {
    pub address: u64,
    pub name: String,
    pub percent: i32,
}

/// `central::Create(hi)` — create the control center window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    central().create("Central de Controlo", 380, 480)
}

/// `central::BrilhoPasso(delta)` — step the screen brightness by
/// `delta` (0–100 scale) and return the new level.
pub fn brilho_passo(delta: i32) -> i32 {
    let h = central().hwnd().unwrap_or_default();
    let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY) };
    unsafe {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err() || count == 0 {
            return -1;
        }
        let mut mons = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(mon, &mut mons).is_err() {
            return -1;
        }
        let mut min = 0u32;
        let mut cur = 0u32;
        let mut max = 0u32;
        let ok = GetMonitorBrightness(mons[0].hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0;
        let mut level = if ok { cur as i32 } else { 50 };
        if ok {
            let next = (level + delta).clamp(min as i32, max as i32);
            if SetMonitorBrightness(mons[0].hPhysicalMonitor, next as u32) != 0 {
                level = next;
            }
        }
        let _ = DestroyPhysicalMonitors(&mut mons);
        level
    }
}

/// `central::SemBrilho()` — whether no brightness control is available.
pub fn sem_brilho() -> bool {
    let mon = unsafe { MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY) };
    unsafe {
        let mut count = 0u32;
        GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err() || count == 0
    }
}

/// `central::Toggle()` — toggle the control center.
pub fn toggle() {
    central().toggle();
}

/// `central::IsOpen()` — whether the control center is open.
pub fn is_open() -> bool {
    central().is_open()
}

/// `central::BluetoothBatteries()` — Bluetooth device batteries.
///
/// Direct port of `ReadWindowsBluetoothBatteries` (`central.cpp`):
/// cfgmgr32 enumeration over the `BTHENUM` / `BTHLE` enumerators,
/// reading the battery / address / name device properties
/// (`DEVPROPKEY`s from the C++). Devices must be started and not
/// disconnected, the battery byte must be ≤ 100 and the address 12
/// hex digits. Only LE devices are added with a name (the C++ adds
/// classic devices only when they were already found by its WinRT
/// pass, which is itself an empty stub — see `AddBluetoothDevices`).
pub fn bluetooth_batteries() -> Vec<BluetoothBattery> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Get_DevNode_PropertyW,
        CM_Get_DevNode_Status, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR,
        CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
        DN_DEVICE_DISCONNECTED, DN_STARTED,
    };
    use windows::Win32::Devices::Properties::{DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPKEY};
    use windows::core::{GUID, PCWSTR};

    struct Bt {
        address: u64,
        name: String,
        battery: i32,
    }
    let battery_key = DEVPROPKEY {
        fmtid: GUID::from_values(0x104ea319, 0x6ee2, 0x4701, [0xbd, 0x47, 0x8d, 0xdb, 0xf4, 0x25, 0xbb, 0xe5]),
        pid: 2,
    };
    let address_key = DEVPROPKEY {
        fmtid: GUID::from_values(0x2bd67d8b, 0x8beb, 0x48d5, [0x87, 0xe0, 0x6c, 0xda, 0x34, 0x28, 0x04, 0x0a]),
        pid: 1,
    };
    let name_key = DEVPROPKEY {
        fmtid: GUID::from_values(0xb725f130, 0x47ef, 0x101a, [0xa5, 0xf1, 0x02, 0x60, 0x8c, 0x9e, 0xeb, 0xac]),
        pid: 10,
    };
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut devices: Vec<Bt> = Vec::new();
    unsafe {
        for enumerator in ["BTHENUM", "BTHLE"] {
            let le = enumerator == "BTHLE";
            let en = crate::wide(enumerator);
            let mut count = 0u32;
            if CM_Get_Device_ID_List_SizeW(&mut count, PCWSTR::from_raw(en.as_ptr()), flags) != CR_SUCCESS || count <= 1 {
                continue;
            }
            let mut ids = vec![0u16; count as usize];
            if CM_Get_Device_ID_ListW(PCWSTR::from_raw(en.as_ptr()), &mut ids, flags) != CR_SUCCESS {
                continue;
            }
            let mut off = 0usize;
            while off < ids.len() && ids[off] != 0 {
                let end = ids[off..].iter().position(|&c| c == 0).map(|p| off + p).unwrap_or(ids.len());
                let id = &ids[off..end];
                let mut node = 0u32;
                if CM_Locate_DevNodeW(&mut node, PCWSTR::from_raw(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS {
                    let mut status = windows::Win32::Devices::DeviceAndDriverInstallation::CM_DEVNODE_STATUS_FLAGS(0);
                    let mut problem = windows::Win32::Devices::DeviceAndDriverInstallation::CM_PROB(0);
                    if CM_Get_DevNode_Status(&mut status, &mut problem, node, 0) == CR_SUCCESS
                        && (status.0 & DN_STARTED.0) != 0
                        && (status.0 & DN_DEVICE_DISCONNECTED.0) == 0
                    {
                        let mut level = 0u8;
                        let mut ptype = windows::Win32::Devices::Properties::DEVPROPTYPE(0);
                        let mut size = std::mem::size_of::<u8>() as u32;
                        if CM_Get_DevNode_PropertyW(node, &battery_key, &mut ptype, Some(&mut level as *mut u8), &mut size, 0) == CR_SUCCESS
                            && ptype == DEVPROP_TYPE_BYTE
                            && size == std::mem::size_of::<u8>() as u32
                            && level <= 100
                        {
                            let mut text = [0u16; 32];
                            size = (text.len() * 2) as u32;
                            if CM_Get_DevNode_PropertyW(node, &address_key, &mut ptype, Some(text.as_mut_ptr() as *mut u8), &mut size, 0) == CR_SUCCESS
                                && ptype == DEVPROP_TYPE_STRING
                            {
                                let addr_s = crate::from_wide(&text);
                                if addr_s.len() == 12 {
                                    if let Ok(address) = u64::from_str_radix(&addr_s, 16) {
                                        if address != 0 {
                                            if let Some(found) = devices.iter_mut().find(|d| d.address == address) {
                                                if le {
                                                    found.battery = level as i32;
                                                }
                                            } else if le {
                                                let mut name = [0u16; 256];
                                                size = (name.len() * 2) as u32;
                                                if CM_Get_DevNode_PropertyW(node, &name_key, &mut ptype, Some(name.as_mut_ptr() as *mut u8), &mut size, 0) == CR_SUCCESS
                                                    && ptype == DEVPROP_TYPE_STRING
                                                {
                                                    let name = crate::from_wide(&name);
                                                    if !name.is_empty() {
                                                        devices.push(Bt { address, name, battery: level as i32 });
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                off = end + 1;
            }
        }
    }
    devices
        .into_iter()
        .map(|d| BluetoothBattery { address: d.address, name: d.name, percent: d.battery })
        .collect()
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use std::sync::Mutex as _UnusedMutex;
