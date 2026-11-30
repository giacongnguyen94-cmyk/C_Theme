//! Port of `src/shell/leve.cpp` (`leve` namespace in `shell.h`).
//!
//! Light mode: a weak PC is one with ≤ 10 GB RAM or ≤ 4 logical cores; the
//! mode also engages on battery. The `modo_leve` setting (`auto` / `1` /
//! `0`) selects the behaviour. All three functions are ported for real.

use crate::shell::{setting, set_setting};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

static ATIVO: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<()> = OnceLock::new();

fn weak_pc() -> bool {
    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let ram_gb = unsafe {
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0)
        } else {
            99.0
        }
    };
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8);
    ram_gb <= 10.0 || cores <= 4
}

fn on_battery() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut st).is_err() {
            return false;
        }
    }
    st.ACLineStatus == 0
}

/// `leve::Atualizar()` — recompute the light-mode state; returns the new state.
pub fn atualizar() -> bool {
    let mode = setting("modo_leve", "auto");
    let on = match mode.as_str() {
        "1" => true,
        "0" => false,
        _ => weak_pc() || on_battery(),
    };
    let was = ATIVO.swap(on, Ordering::Relaxed);
    if on != was {
        crate::log_line(&format!("leve: modo leve {}", if on { "ligado" } else { "desligado" }));
        // Persist the auto decision so panels can read it without recomputing.
        if mode == "auto" {
            set_setting("modo_leve_auto", if on { "1" } else { "0" });
        }
    }
    on
}

/// `leve::Start()` — compute once and watch power state in the background.
pub fn start() {
    STARTED.get_or_init(|| {
        atualizar();
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            atualizar();
        });
    });
}

/// `leve::Ativo()` — whether light mode is currently on.
pub fn ativo() -> bool {
    ATIVO.load(Ordering::Relaxed)
}
