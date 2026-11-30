//! System settings — port of `src/ajustes/sistema.cpp`
//! (`sys::` in `src/ajustes/ajustes.h`).
//!
//! Implemented for real: the "Sobre" info (`SysInfo::gather`) —
//! computer name (`GetComputerNameW`), user name (environment),
//! processor count (`GetSystemInfo`), RAM (`GlobalMemoryStatusEx`),
//! uptime (`GetTickCount64`) and battery/power
//! (`GetSystemPowerStatus`).
//!
//! NOT ported (kept honest, not faked): volume/mute and audio
//! devices (Core Audio `IAudioEndpointVolume` — the Som page stores
//! the slider value only), brightness / resolution / refresh rate /
//! scale factor (display APIs), wallpaper application, disks,
//! startup items, keyboard/mouse settings and local users /
//! printers enumeration. Those map to Win32 APIs that are not in
//! this crate's feature set; the pages that need them show the
//! stored setting or "—" instead of invented values.

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};
use windows::Win32::System::WindowsProgramming::GetComputerNameW;
use windows::core::PWSTR;

/// About-this-computer info for the Sobre / Bateria / Usuários pages.
#[derive(Clone, Debug, Default)]
pub struct SysInfo {
    pub computer: String,
    pub user: String,
    pub processors: u32,
    pub ram_total_gb: f64,
    pub ram_avail_gb: f64,
    pub uptime_hours: f64,
    /// Battery percent, 0..=100, or 255 when unknown / no battery.
    pub battery_percent: u32,
    /// true when plugged into AC power.
    pub on_ac: bool,
}

pub fn gather() -> SysInfo {
    let mut computer = String::new();
    unsafe {
        let mut buf = vec![0u16; 256];
        let mut n = buf.len() as u32;
        if GetComputerNameW(PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
            computer = String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    let mut si = SYSTEM_INFO::default();
    unsafe {
        GetSystemInfo(&mut si);
    }
    let mut ms = MEMORYSTATUSEX::default();
    ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let (ram_total, ram_avail) = if unsafe { GlobalMemoryStatusEx(&mut ms).is_ok() } {
        (ms.ullTotalPhys as f64 / (1u64 << 30) as f64, ms.ullAvailPhys as f64 / (1u64 << 30) as f64)
    } else {
        (0.0, 0.0)
    };
    let mut ps = SYSTEM_POWER_STATUS::default();
    let (battery_percent, on_ac) = if unsafe { GetSystemPowerStatus(&mut ps).is_ok() } {
        (ps.BatteryLifePercent as u32, ps.ACLineStatus == 1)
    } else {
        (255, false)
    };
    SysInfo {
        computer,
        user: std::env::var("USERNAME").unwrap_or_default(),
        processors: si.dwNumberOfProcessors,
        ram_total_gb: ram_total,
        ram_avail_gb: ram_avail,
        uptime_hours: unsafe { GetTickCount64() } as f64 / 3_600_000.0,
        battery_percent,
        on_ac,
    }
}

/// Resolve a `sys:` info key to its display value.
pub fn sys_value(info: &SysInfo, key: &str) -> String {
    match key {
        "sys:computer" => {
            if info.computer.is_empty() {
                "—".to_string()
            } else {
                info.computer.clone()
            }
        }
        "sys:user" => {
            if info.user.is_empty() {
                "—".to_string()
            } else {
                info.user.clone()
            }
        }
        "sys:cpus" => format!("{} processadores", info.processors),
        "sys:ram" => format!("{:.1} GB ({:.1} GB livres)", info.ram_total_gb, info.ram_avail_gb),
        "sys:uptime" => {
            let h = info.uptime_hours;
            if h < 1.0 {
                format!("{:.0} minutos", h * 60.0)
            } else if h < 24.0 {
                format!("{:.1} horas", h)
            } else {
                format!("{:.1} dias", h / 24.0)
            }
        }
        "sys:battery" => {
            if info.battery_percent == 255 {
                "Sem bateria".to_string()
            } else {
                format!("{}%", info.battery_percent)
            }
        }
        "sys:power" => {
            if info.on_ac {
                "Ligado à corrente".to_string()
            } else {
                "A bateria".to_string()
            }
        }
        _ => "—".to_string(),
    }
}

/// Current local time, for file naming / logging helpers.
pub fn local_time() -> SYSTEMTIME {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    unsafe { GetLocalTime() }
}
