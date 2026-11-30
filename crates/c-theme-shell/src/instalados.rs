//! Port of `src/shell/instalados.cpp` (`instalados` namespace in
//! `shell.h`).
//!
//! Watches the Start Menu folders and the Store registry key for new
//! installs; on change it triggers `spotlight::Rescan` /
//! `launchpad::Rescan`. The watcher is a real thread.

use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::Registry::{
    RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForMultipleObjects};
use windows::core::PCWSTR;

static RUNNING: AtomicBool = AtomicBool::new(false);

fn start_menu_paths() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = crate::shell::known_folder_path(&windows::Win32::UI::Shell::FOLDERID_StartMenu) {
        out.push(std::path::PathBuf::from(p));
    }
    if let Some(p) = crate::shell::known_folder_path(&windows::Win32::UI::Shell::FOLDERID_CommonStartMenu) {
        out.push(std::path::PathBuf::from(p));
    }
    out
}

fn watcher() {
    let mut handles: Vec<HANDLE> = Vec::new();
    let mut dirs = Vec::new();
    for p in start_menu_paths() {
        let h = unsafe {
            windows::Win32::Storage::FileSystem::FindFirstChangeNotificationW(
                PCWSTR::from_raw(crate::wide(&p.to_string_lossy()).as_ptr()),
                windows::Win32::Foundation::BOOL(1),
                windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_FILE_NAME
                    | windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE_DIR_NAME,
            )
        };
        if let Ok(h) = h {
            handles.push(h);
            dirs.push(p);
        }
    }
    let mut reg_key = windows::Win32::System::Registry::HKEY::default();
    let reg_ok = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(crate::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Appx").as_ptr()),
            0,
            KEY_NOTIFY,
            &mut reg_key,
        ) == windows::Win32::Foundation::ERROR_SUCCESS
    };
    let mut reg_event: Option<HANDLE> = None;
    if reg_ok {
        let ev = unsafe { CreateEventW(None, windows::Win32::Foundation::BOOL(0), windows::Win32::Foundation::BOOL(0), PCWSTR::null()) };
        if let Ok(ev) = ev {
            unsafe {
                let _ = RegNotifyChangeKeyValue(reg_key, windows::Win32::Foundation::BOOL(1), REG_NOTIFY_CHANGE_LAST_SET, ev, windows::Win32::Foundation::BOOL(1));
            }
            reg_event = Some(ev);
            handles.push(ev);
        }
    }
    if handles.is_empty() {
        return;
    }
    loop {
        let r = unsafe {
            WaitForMultipleObjects(&handles, windows::Win32::Foundation::BOOL(0), u32::MAX)
        };
        let idx = r.0 as usize - windows::Win32::Foundation::WAIT_OBJECT_0.0 as usize;
        if idx >= handles.len() {
            break;
        }
        log_line("instalados: mudança detetada; a atualizar índices");
        crate::spotlight::rescan();
        crate::launchpad::rescan();
        // Re-arm the watch that fired.
        if idx < dirs.len() {
            unsafe {
                let _ = windows::Win32::Storage::FileSystem::FindNextChangeNotification(handles[idx]);
            }
        } else if let Some(ev) = reg_event {
            unsafe {
                let _ = RegNotifyChangeKeyValue(reg_key, windows::Win32::Foundation::BOOL(1), REG_NOTIFY_CHANGE_LAST_SET, ev, windows::Win32::Foundation::BOOL(1));
            }
        }
        if !RUNNING.load(Ordering::Relaxed) {
            break;
        }
    }
}

/// `instalados::Start()` — start watching for new installs.
pub fn start() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(watcher);
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
