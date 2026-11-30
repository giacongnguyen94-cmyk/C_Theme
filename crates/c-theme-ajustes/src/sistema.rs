//! System settings — port of `src/ajustes/sistema.cpp`
//! (`sys::` in `src/ajustes/ajustes.h`).
//!
//! Implemented for real: the "Sobre" info (`SysInfo::gather`) —
//! computer name (`GetComputerNameW`), user name (environment),
//! processor count (`GetSystemInfo`), RAM (`GlobalMemoryStatusEx`),
//! uptime (`GetTickCount64`) and battery/power
//! (`GetSystemPowerStatus`).
//!
//! NOT ported (kept honest, not faked): resolution / refresh rate /
//! scale factor (display APIs), wallpaper application, disks,
//! startup items, keyboard/mouse settings and local users /
//! printers enumeration. Those map to Win32 APIs that are not in
//! this crate's feature set; the pages that need them show the
//! stored setting or "—" instead of invented values.
//!
//! Volume/mute and brightness ARE real: volume/mute drive the
//! default audio endpoint through Core Audio
//! (`IAudioEndpointVolume`, called through the raw COM vtable
//! because `Win32_Media_Audio` is not in this crate's feature
//! set), and brightness drives the primary monitor through
//! dxva2 (`GetMonitorBrightness` / `SetMonitorBrightness`, DDC/CI).
//! Brightness returns `None` on machines whose monitor does not
//! expose DDC/CI (e.g. most laptop internal panels), in which case
//! the stored value is kept as a fallback.

use windows::core::{GUID, Interface, IUnknown};
use windows::Win32::Foundation::{POINT, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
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

// --- volume (Core Audio, via raw COM vtables) -------------------------------
// `Win32_Media_Audio` is not in this crate's feature set, so the
// Core Audio interfaces are driven through the raw `IUnknown`
// vtable (indices verified against the `windows` 0.58 generated
// `*_Vtbl` structs): `IMMDeviceEnumerator::GetDefaultAudioEndpoint`
// is index 4; `IMMDevice::Activate` is index 3;
// `IAudioEndpointVolume::SetMasterVolumeLevelScalar` is index 7,
// `GetMasterVolumeLevelScalar` is index 9, `SetMute` is index 14,
// `GetMute` is index 15. `Release` is index 2 on every interface.

const CLSID_MMDEVICE_ENUMERATOR: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_IAUDIO_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);

type GetDefaultFn = unsafe extern "system" fn(*mut core::ffi::c_void, u32, u32, *mut *mut core::ffi::c_void) -> i32;
type ActivateFn = unsafe extern "system" fn(*mut core::ffi::c_void, *const GUID, u32, *const core::ffi::c_void, *mut *mut core::ffi::c_void) -> i32;
type GetScalarFn = unsafe extern "system" fn(*mut core::ffi::c_void, *mut f32) -> i32;
type SetScalarFn = unsafe extern "system" fn(*mut core::ffi::c_void, f32, *const GUID) -> i32;
type GetMuteFn = unsafe extern "system" fn(*mut core::ffi::c_void, *mut i32) -> i32;
type SetMuteFn = unsafe extern "system" fn(*mut core::ffi::c_void, i32, *const GUID) -> i32;

/// Read the function pointer at vtable `index` of a COM object.
/// The slot is read as the function-pointer type itself, so no
/// `transmute` between differently-sized types is needed.
unsafe fn vtbl_fn<F>(raw: *mut core::ffi::c_void, index: usize) -> F {
    let vtbl = *(raw as *const *const F);
    std::ptr::read(vtbl.add(index))
}

unsafe fn release(raw: *mut core::ffi::c_void) {
    let rel: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 = vtbl_fn(raw, 2);
    let _ = rel(raw);
}

/// Run `f` with the default render endpoint's
/// `IAudioEndpointVolume` pointer. Each call does its own
/// `CoInitializeEx` / `CoUninitialize` (STA) so the caller never
/// has to hold COM initialised.
fn with_endpoint_volume<R>(f: impl FnOnce(*mut core::ffi::c_void) -> Option<R>) -> Option<R> {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return None;
        }
        let out = (|| {
            let enumerator: IUnknown = CoCreateInstance(&CLSID_MMDEVICE_ENUMERATOR, None, CLSCTX_ALL).ok()?;
            let raw_enum = Interface::as_raw(&enumerator);
            // eRender = 0, eConsole = 0.
            let get_default: GetDefaultFn = vtbl_fn(raw_enum, 4);
            let mut device: *mut core::ffi::c_void = std::ptr::null_mut();
            if get_default(raw_enum, 0, 0, &mut device) != 0 || device.is_null() {
                release(raw_enum);
                return None;
            }
            let activate: ActivateFn = vtbl_fn(device, 3);
            let mut epv: *mut core::ffi::c_void = std::ptr::null_mut();
            let hr = activate(device, &IID_IAUDIO_ENDPOINT_VOLUME, CLSCTX_ALL.0, std::ptr::null(), &mut epv);
            release(device);
            if hr != 0 || epv.is_null() {
                release(raw_enum);
                return None;
            }
            let r = f(epv);
            release(epv);
            release(raw_enum);
            r
        })();
        CoUninitialize();
        out
    }
}

/// Master volume of the default audio endpoint, 0.0..=1.0.
pub fn volume() -> Option<f32> {
    with_endpoint_volume(|epv| unsafe {
        let get: GetScalarFn = vtbl_fn(epv, 9);
        let mut v = 0.0f32;
        if get(epv, &mut v) == 0 {
            Some(v.clamp(0.0, 1.0))
        } else {
            None
        }
    })
}

/// Set the master volume of the default audio endpoint, 0.0..=1.0.
pub fn set_volume(v: f32) {
    let v = v.clamp(0.0, 1.0);
    with_endpoint_volume(|epv| unsafe {
        let set: SetScalarFn = vtbl_fn(epv, 7);
        if set(epv, v, std::ptr::null()) == 0 {
            Some(())
        } else {
            None
        }
    });
}

/// Whether the default audio endpoint is muted.
pub fn muted() -> Option<bool> {
    with_endpoint_volume(|epv| unsafe {
        let get: GetMuteFn = vtbl_fn(epv, 15);
        let mut m = 0i32;
        if get(epv, &mut m) == 0 {
            Some(m != 0)
        } else {
            None
        }
    })
}

/// Mute/unmute the default audio endpoint.
pub fn set_mute(m: bool) {
    with_endpoint_volume(|epv| unsafe {
        let set: SetMuteFn = vtbl_fn(epv, 14);
        if set(epv, if m { 1 } else { 0 }, std::ptr::null()) == 0 {
            Some(())
        } else {
            None
        }
    });
}

// --- brightness (dxva2.dll, DDC/CI physical monitors) ------------------------
// `Win32_Devices_Display` is not in this crate's feature set, so the
// dxva2 functions are declared manually (`dxva2.lib` ships in the
// xwin SDK; the C++ code uses the same functions in `WithMonitor`).

#[repr(C)]
struct PhysicalMonitor {
    h_physical: *mut core::ffi::c_void,
    desc: [u16; 128],
}

#[link(name = "dxva2")]
extern "system" {
    fn GetNumberOfPhysicalMonitorsFromHMONITOR(hmonitor: *mut core::ffi::c_void, pdwnumber: *mut u32) -> i32;
    fn GetPhysicalMonitorsFromHMONITOR(hmonitor: *mut core::ffi::c_void, dwcount: u32, parray: *mut PhysicalMonitor) -> i32;
    fn DestroyPhysicalMonitors(dwcount: u32, parray: *mut PhysicalMonitor) -> i32;
    fn GetMonitorBrightness(hmonitor: *mut core::ffi::c_void, pdwmin: *mut u32, pdwcur: *mut u32, pdwmax: *mut u32) -> i32;
    fn SetMonitorBrightness(hmonitor: *mut core::ffi::c_void, dwnew: u32) -> i32;
}

/// Run `f` with the first physical monitor of the primary display.
/// Returns `None` when the monitor does not expose DDC/CI (most
/// laptop internal panels), which the callers treat as "no real
/// brightness control on this machine".
fn with_physical_monitor<R>(f: impl FnOnce(*mut core::ffi::c_void) -> Option<R>) -> Option<R> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if hmon.0.is_null() {
            return None;
        }
        let mut n = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon.0, &mut n) == 0 || n == 0 {
            return None;
        }
        let mut mons = vec![PhysicalMonitor { h_physical: std::ptr::null_mut(), desc: [0; 128] }];
        if GetPhysicalMonitorsFromHMONITOR(hmon.0, 1, mons.as_mut_ptr()) == 0 {
            return None;
        }
        let r = f(mons[0].h_physical);
        let _ = DestroyPhysicalMonitors(1, mons.as_mut_ptr());
        r
    }
}

/// Brightness of the primary monitor, 0.0..=1.0, or `None` when the
/// monitor does not expose DDC/CI brightness.
pub fn brightness() -> Option<f32> {
    with_physical_monitor(|h| unsafe {
        let (mut mn, mut cur, mut mx) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut mn, &mut cur, &mut mx) == 0 || mx <= mn {
            return None;
        }
        Some((cur - mn) as f32 / (mx - mn) as f32)
    })
}

/// Set the brightness of the primary monitor, 0.0..=1.0. No-op when
/// the monitor does not expose DDC/CI brightness.
pub fn set_brightness(v: f32) {
    let v = v.clamp(0.0, 1.0);
    with_physical_monitor(|h| unsafe {
        let (mut mn, mut cur, mut mx) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut mn, &mut cur, &mut mx) == 0 || mx <= mn {
            return None;
        }
        let target = mn + (v * (mx - mn) as f32).round() as u32;
        if SetMonitorBrightness(h, target) == 0 {
            None
        } else {
            Some(())
        }
    });
}
