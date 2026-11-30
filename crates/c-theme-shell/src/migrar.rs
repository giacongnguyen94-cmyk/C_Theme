//! Port of `src/shell/migrar.cpp` (`migrar` namespace in `shell.h`).
//!
//! Migration from the old SequoiaShell: `TrocarPeloNovo` swaps the old
//! binary for the new one; `Registro` fixes old Sequoia paths in the
//! registry and renames the scheduled task via PowerShell. Both ported
//! for real (best effort, logged).

use crate::{log_line, wide};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::System::Registry::{
    RegDeleteValueW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::core::PCWSTR;

/// `migrar::TrocarPeloNovo()` — replace `SequoiaShell.exe` with the new binary.
pub fn trocar_pelo_novo() -> bool {
    let dir = crate::shell::dir();
    if dir.is_empty() {
        return false;
    }
    let old = format!("{dir}\\SequoiaShell.exe");
    let new = format!("{dir}\\C_ThemeShell.exe");
    if !std::path::Path::new(&old).exists() {
        return false;
    }
    if std::path::Path::new(&new).exists() {
        log_line("migrar: C_ThemeShell.exe já existe; SequoiaShell.exe mantido");
        return false;
    }
    match std::fs::rename(&old, &new) {
        Ok(()) => {
            log_line("migrar: SequoiaShell.exe -> C_ThemeShell.exe");
            true
        }
        Err(e) => {
            log_line(&format!("migrar: não foi possível trocar o executável ({e})"));
            false
        }
    }
}

fn fix_run_key() {
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR::from_raw(wide(RUN).as_ptr()), 0, KEY_READ | KEY_SET_VALUE, &mut hkey) != ERROR_SUCCESS {
            return;
        }
        let mut i = 0u32;
        loop {
            let mut name = vec![0u16; 256];
            let mut name_len = name.len() as u32;
            let mut data = vec![0u16; 1024];
            let mut data_len = (data.len() * 2) as u32;
            let mut ty = REG_SZ;
            let r = RegEnumValueW(hkey, i, PWSTR::from_raw(name.as_mut_ptr()), &mut name_len, None, Some(&mut ty.0), Some(data.as_mut_ptr() as *mut u8), Some(&mut data_len));
            if r != ERROR_SUCCESS {
                break;
            }
            i += 1;
            let val = crate::from_wide(&data[..(data_len as usize / 2).min(data.len())]);
            if val.contains("SequoiaShell") {
                let fixed = val.replace("SequoiaShell", "C_ThemeShell");
                let fixed_w = wide(&fixed);
                let name_s = crate::from_wide(&name[..name_len as usize]);
                let _ = RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PCWSTR::from_raw(wide(RUN).as_ptr()),
                    PCWSTR::from_raw(wide(&name_s).as_ptr()),
                    REG_SZ.0,
                    Some(fixed_w.as_ptr() as *const std::ffi::c_void),
                    (fixed_w.len() * 2) as u32,
                );
                log_line(&format!("migrar: Run\\{name_s} atualizado"));
            }
        }
        let _ = windows::Win32::System::Registry::RegCloseKey(hkey);
    }
}

/// `migrar::Registro()` — fix registry paths and rename the scheduled task.
pub fn registro() {
    fix_run_key();
    // Rename the scheduled task `SequoiaShell` -> `C_ThemeShell` via PowerShell.
    let ps = "powershell.exe";
    let cmd = "Rename-ScheduledTask -TaskName 'SequoiaShell' -NewName 'C_ThemeShell' -ErrorAction SilentlyContinue";
    crate::shell::abrir("", ps, Some(&format!("-NoProfile -WindowStyle Hidden -Command \"{cmd}\"")), None, 0);
    log_line("migrar: registro verificado; tarefa agendada renomeada (se existia)");
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
pub use windows::core::PWSTR;
