//! Port of `src/shell/memoria.cpp` (`memoria` namespace in `shell.h`).
//!
//! App Nap via `SetProcessInformation` power throttling; memory pressure
//! from `GlobalMemoryStatusEx`. All functions are ported for real.

use crate::log_line;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32First, Process32Next, PROCESSENTRY32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, SetProcessInformation, PROCESS_INFORMATION_CLASS,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

static RUNNING: AtomicBool = AtomicBool::new(false);
static LEVEL: AtomicI32 = AtomicI32::new(0);

/// `memoria::Level()` — memory pressure 0 (ok) .. 3 (critical).
pub fn level() -> i32 {
    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let load = unsafe {
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            ms.dwMemoryLoad
        } else {
            0
        }
    };
    let l = if load < 60 {
        0
    } else if load < 75 {
        1
    } else if load < 90 {
        2
    } else {
        3
    };
    LEVEL.store(l, Ordering::Relaxed);
    l
}

/// `memoria::Napping(pid)` — apply App Nap (power throttling) to a process.
pub fn napping(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, windows::Win32::Foundation::BOOL(0), pid) else {
            return false;
        };
        // PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION
        let state = PROCESS_POWER_THROTTLING_STATE { Version: 1, ControlMask: 0x1 | 0x4, StateMask: 0x1 | 0x4 };
        let ok = SetProcessInformation(
            h,
            windows::Win32::System::Threading::ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok();
        let _ = CloseHandle(h);
        ok
    }
}

/// `memoria::Start()` — watch memory pressure and nap background processes.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        while RUNNING.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_secs(30));
            if level() >= 2 {
                nap_background();
            }
        }
    });
}

/// `memoria::Stop()` — stop the watcher.
pub fn stop() {
    RUNNING.store(false, Ordering::Relaxed);
}

fn nap_background() {
    let fg_pid = unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        pid
    };
    let me = unsafe { GetCurrentProcessId() };
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut pe = PROCESSENTRY32 { dwSize: std::mem::size_of::<PROCESSENTRY32>() as u32, ..Default::default() };
        if Process32First(snap, &mut pe).is_ok() {
            loop {
                let pid = pe.th32ProcessID;
                if pid != me && pid != fg_pid && pid > 4 {
                    if napping(pid) {
                        log_line(&format!("memoria: App Nap no pid {pid}"));
                    }
                }
                if Process32Next(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
}
