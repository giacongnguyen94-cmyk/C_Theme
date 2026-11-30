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

/// `central::BluetoothBatteries()` — Bluetooth device batteries
/// (stub: WinRT `BluetoothLEDevice` enumeration).
pub fn bluetooth_batteries() -> Vec<BluetoothBattery> {
    unimplemented!("WinRT: central::BluetoothBatteries")
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use std::sync::Mutex as _UnusedMutex;
