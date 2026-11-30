//! Port of `src/finder/padrao.cpp` (`padrao` namespace in `finder.h`).
//!
//! "Open in Finder" as the default handler: registry verbs under
//! `Software\Classes\CompressedFolder\shell` (and the legacy
//! `Directory\shell` / `Drive\shell` trees), a backup file, and the
//! Win+E handler.

use crate::{appdata_arquivos, log_line, wide};
use std::sync::OnceLock;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_READ, REG_SZ, REG_VALUE_TYPE,
};
use windows::core::PCWSTR;

const VERB: &str = "arquivos";
const BACKUP: &str = "padrao-backup.txt";

fn backup_path() -> std::path::PathBuf {
    let mut p = appdata_arquivos();
    p.push(BACKUP);
    p
}

fn reg_set(hkey: HKEY, subkey: &str, value_name: Option<&str>, data: &str) -> bool {
    let mut key = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            hkey,
            PCWSTR::from_raw(wide(subkey).as_ptr()),
            0,
            PCWSTR::null(),
            windows::Win32::System::Registry::REG_OPTION_NON_VOLATILE,
            KEY_ALL_ACCESS,
            None,
            &mut key,
            None,
        )
    };
    if r.is_err() {
        return false;
    }
    let data_w = wide(data);
    let name_buf = value_name.map(|n| wide(n));
    let name_pcwstr = name_buf
        .as_ref()
        .map(|w| PCWSTR::from_raw(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let bytes = unsafe { std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2) };
    let r = unsafe {
        RegSetValueExW(
            key,
            name_pcwstr,
            0,
            REG_SZ,
            Some(bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    r.is_ok()
}

fn reg_get(hkey: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let mut key = HKEY::default();
    let r = unsafe {
        RegOpenKeyExW(
            hkey,
            PCWSTR::from_raw(wide(subkey).as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if r.is_err() {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let mut cb = (buf.len() * 2) as u32;
    let mut ty = REG_VALUE_TYPE(0);
    let name_buf = value_name.map(|n| wide(n));
    let name_pcwstr = name_buf
        .as_ref()
        .map(|w| PCWSTR::from_raw(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let r = unsafe {
        RegQueryValueExW(
            key,
            name_pcwstr,
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut cb),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if r.is_err() {
        return None;
    }
    let n = (cb as usize / 2).min(buf.len());
    Some(crate::from_wide(&buf[..n]).trim_matches('\0').to_string())
}

fn reg_delete_tree(hkey: HKEY, subkey: &str) {
    unsafe {
        let _ = RegDeleteTreeW(hkey, PCWSTR::from_raw(wide(subkey).as_ptr()));
    }
}

fn reg_delete_value(hkey: HKEY, subkey: &str, value_name: &str) {
    let mut key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            hkey,
            PCWSTR::from_raw(wide(subkey).as_ptr()),
            0,
            KEY_ALL_ACCESS,
            &mut key,
        )
    }
    .is_err()
    {
        return;
    }
    unsafe {
        let _ = windows::Win32::System::Registry::RegDeleteValueW(
            key,
            PCWSTR::from_raw(wide(value_name).as_ptr()),
        );
        let _ = RegCloseKey(key);
    }
}

/// `padrao::Enabled()` — whether Finder is the default file browser.
pub fn enabled() -> bool {
    reg_get(
        HKEY_CURRENT_USER,
        &format!("Software\\Classes\\CompressedFolder\\shell\\{VERB}\\command"),
        None,
    )
    .map(|v| v.contains("C_ThemeFinder"))
    .unwrap_or(false)
}

/// `padrao::Enable(log)` — make Finder the default file browser.
pub fn enable() -> bool {
    let exe = crate::exe_path();
    let cmd = format!("\"{exe}\" --abrir \"%1\"");
    let mut ok = true;
    // CompressedFolder verb.
    ok &= reg_set(
        HKEY_CURRENT_USER,
        &format!("Software\\Classes\\CompressedFolder\\shell\\{VERB}"),
        None,
        "Abrir no Finder",
    );
    ok &= reg_set(
        HKEY_CURRENT_USER,
        &format!("Software\\Classes\\CompressedFolder\\shell\\{VERB}\\command"),
        None,
        &cmd,
    );
    // Directory + Drive verbs.
    for base in ["Directory\\shell", "Drive\\shell"] {
        ok &= reg_set(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\{base}\\{VERB}"),
            None,
            "Abrir no Finder",
        );
        ok &= reg_set(
            HKEY_CURRENT_USER,
            &format!("Software\\Classes\\{base}\\{VERB}\\command"),
            None,
            &cmd,
        );
    }
    // Win+E handler.
    ok &= reg_set(
        HKEY_CURRENT_USER,
        "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow\\command",
        None,
        &cmd,
    );
    // Backup the previous default command, if any.
    if let Some(prev) = reg_get(
        HKEY_CURRENT_USER,
        "Software\\Classes\\Directory\\shell\\open\\command",
        None,
    ) {
        let mut p = appdata_arquivos();
        let _ = std::fs::create_dir_all(&p);
        p.push(BACKUP);
        let _ = std::fs::write(p, prev);
    }
    if ok {
        log_line("padrao: Finder definido como navegador padrão");
    }
    ok
}

/// `padrao::Disable(log)` — restore the previous default file browser.
pub fn disable() -> bool {
    for base in [
        "Software\\Classes\\CompressedFolder\\shell",
        "Software\\Classes\\Directory\\shell",
        "Software\\Classes\\Drive\\shell",
    ] {
        reg_delete_tree(HKEY_CURRENT_USER, &format!("{base}\\{VERB}"));
    }
    reg_delete_tree(
        HKEY_CURRENT_USER,
        "Software\\Classes\\CLSID\\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\\shell\\opennewwindow",
    );
    // Restore the backup, if any.
    if let Ok(prev) = std::fs::read_to_string(backup_path()) {
        reg_set(
            HKEY_CURRENT_USER,
            "Software\\Classes\\Directory\\shell\\open\\command",
            None,
            prev.trim(),
        );
    }
    log_line("padrao: Finder removido como navegador padrão");
    true
}

/// `padrao::CleanLegacy()` — remove the old verb trees (internal).
pub fn clean_legacy() {
    for base in ["Software\\Classes\\Directory\\shell", "Software\\Classes\\Drive\\shell"] {
        reg_delete_value(HKEY_CURRENT_USER, base, VERB);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::System::Registry::RegDeleteKeyW as _UnusedDelKey;
pub use std::sync::OnceLock as _UnusedOnce;
