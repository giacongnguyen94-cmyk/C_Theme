//! Port of `src/finder/search.cpp` (`search` namespace in `finder.h`).
//!
//! `Walk` (recursive file walk) and `Smart` (smart folders) are
//! ported; `Spotlight` delegates to the shell's shared index
//! (`%APPDATA%\Shell\indice.db`); `Index` uses ADO
//! (`Search.CollatorDSO`), which has no `windows`-crate mapping and
//! is stubbed.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, FINDEX_INFO_LEVELS, FINDEX_SEARCH_OPS, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

/// The callback type for search results: return `false` to stop.
pub type OnPath = dyn Fn(&str) -> bool;

fn is_hidden_or_system(d: &WIN32_FIND_DATAW) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    (d.dwFileAttributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT)) != 0
}

fn name_of(d: &WIN32_FIND_DATAW) -> String {
    from_wide(&d.cFileName)
}

fn str_str_i(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// `search::Walk(q, folder, max, onPath)` — recursive walk search.
pub fn walk(q: &str, folder: &str, max: i32, on_path: &OnPath) -> i32 {
    let mut found = 0i32;
    walk_into(q, folder, max, &mut found, on_path);
    found
}

fn walk_into(q: &str, folder: &str, max: i32, found: &mut i32, on_path: &OnPath) {
    if *found >= max {
        return;
    }
    let pattern = format!("{folder}\\*");
    let mut data = WIN32_FIND_DATAW::default();
    let h = unsafe {
        FindFirstFileExW(
            PCWSTR::from_raw(wide(&pattern).as_ptr()),
            FINDEX_INFO_LEVELS(0),
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            FINDEX_SEARCH_OPS(0),
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(h) = h else { return };
    loop {
        let name = name_of(&data);
        if name != "." && name != ".." && !name.starts_with('.') && !is_hidden_or_system(&data) {
            let path = format!("{folder}\\{name}");
            const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
            let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
            if is_dir {
                if str_str_i(&name, q) {
                    if !on_path(&path) {
                        break;
                    }
                    *found += 1;
                    if *found >= max {
                        break;
                    }
                }
                walk_into(q, &path, max, found, on_path);
            } else if str_str_i(&name, q) {
                if !on_path(&path) {
                    break;
                }
                *found += 1;
            }
        }
        if *found >= max {
            break;
        }
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
}

/// `search::Spotlight(q, folder, max, onPath)` — search the shared
/// index (`%APPDATA%\Shell\indice.db`), filtered to `folder` when set.
pub fn spotlight(q: &str, folder: &str, max: i32, on_path: &OnPath) -> i32 {
    let mut hits = Vec::new();
    let cancelled = AtomicBool::new(false);
    c_theme_shell::indice::search(q, max as usize, &|| cancelled.load(Ordering::Relaxed), &mut hits);
    let mut n = 0i32;
    for hit in hits {
        if !folder.is_empty() && !hit.path.to_lowercase().starts_with(&folder.to_lowercase()) {
            continue;
        }
        if !on_path(&hit.path) {
            break;
        }
        n += 1;
    }
    n
}

/// `search::Index(q, folder, max, onPath)` — Windows Search index
/// (stub: ADO `Search.CollatorDSO` has no `windows`-crate mapping).
pub fn index(_q: &str, _folder: &str, _max: i32, _on_path: &OnPath) -> i32 {
    log_line("search: Index (ADO) não implementado nesta passagem");
    unimplemented!("COM: search::Index (ADO Search.CollatorDSO)")
}

/// Smart-folder kinds for `Smart`.
pub const SMART_HOJE: i32 = 0;
pub const SMART_ONTEM: i32 = 1;
pub const SMART_SEMANA: i32 = 2;
pub const SMART_IMAGENS: i32 = 3;
pub const SMART_FILMES: i32 = 4;
pub const SMART_DOCUMENTOS: i32 = 5;

fn filetime_to_unix(ft: FILETIME) -> i64 {
    let v = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (v as i64 / 10_000_000) - 11_644_473_600
}

fn smart_match(kind: i32, name: &str, is_dir: bool, mtime: FILETIME) -> bool {
    if is_dir {
        return false;
    }
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day_start = now - (now % 86_400);
    let m = filetime_to_unix(mtime);
    match kind {
        SMART_HOJE => m >= day_start,
        SMART_ONTEM => m >= day_start - 86_400 && m < day_start,
        SMART_SEMANA => m >= day_start - 7 * 86_400 && m < day_start - 86_400,
        SMART_IMAGENS => matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg"),
        SMART_FILMES => matches!(ext, "mp4" | "mov" | "mkv" | "avi" | "m4v" | "webm"),
        SMART_DOCUMENTOS => matches!(ext, "pdf" | "doc" | "docx" | "txt" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx" | "md"),
        _ => false,
    }
}

/// `search::Smart(kind, max, onPath)` — a smart folder listing.
pub fn smart(kind: i32, max: i32, on_path: &OnPath) -> i32 {
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default();
    let home = home.to_string_lossy().into_owned();
    let mut found = 0i32;
    smart_walk(kind, &home, max, &mut found, on_path);
    found
}

fn smart_walk(kind: i32, folder: &str, max: i32, found: &mut i32, on_path: &OnPath) {
    if *found >= max {
        return;
    }
    let pattern = format!("{folder}\\*");
    let mut data = WIN32_FIND_DATAW::default();
    let h = unsafe {
        FindFirstFileExW(
            PCWSTR::from_raw(wide(&pattern).as_ptr()),
            FINDEX_INFO_LEVELS(0),
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            FINDEX_SEARCH_OPS(0),
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(h) = h else { return };
    loop {
        let name = name_of(&data);
        if name != "." && name != ".." && !name.starts_with('.') && !is_hidden_or_system(&data) {
            let path = format!("{folder}\\{name}");
            const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
            let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
            if is_dir {
                smart_walk(kind, &path, max, found, on_path);
            } else if smart_match(kind, &name, is_dir, data.ftLastWriteTime) {
                if !on_path(&path) {
                    break;
                }
                *found += 1;
            }
        }
        if *found >= max {
            break;
        }
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HANDLE as _UnusedHandle;
