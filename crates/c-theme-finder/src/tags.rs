//! Port of `src/finder/tags.cpp` (`tags` namespace in `finder.h`).
//!
//! File tags: stored in the alternate data stream
//! `path:Arquivos.Etiquetas` (mask as text) with an index file at
//! `%APPDATA%\Arquivos\etiquetas.txt` (`mask\tpath`).

use crate::{appdata_arquivos, log_line};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetFileTime, SetFileTime, FILE_ATTRIBUTE_NORMAL,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
// In windows 0.58 the drive-type constants live in
// `System::WindowsProgramming`.
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::core::PCWSTR;

/// `tags::COUNT` — the number of tags (7).
pub const COUNT: usize = 7;

/// `tags::names` — the tag names.
pub const NAMES: [&str; COUNT] = ["Vermelho", "Laranja", "Amarelo", "Verde", "Azul", "Roxo", "Cinza"];

/// `tags::colors` — the tag colours (0xRRGGBB).
pub const COLORS: [u32; COUNT] = [0xFF453A, 0xFF9F0A, 0xFFD60A, 0x30D158, 0x0A84FF, 0xBF5AF2, 0x98989D];

static TAHOE: AtomicBool = AtomicBool::new(false);
static DARK: AtomicBool = AtomicBool::new(false);
static INDEX: OnceLock<Mutex<Vec<(u32, String)>>> = OnceLock::new();

fn index() -> &'static Mutex<Vec<(u32, String)>> {
    INDEX.get_or_init(|| Mutex::new(load_index()))
}

fn index_path() -> std::path::PathBuf {
    let mut p = appdata_arquivos();
    p.push("etiquetas.txt");
    p
}

fn load_index() -> Vec<(u32, String)> {
    let Ok(text) = std::fs::read_to_string(index_path()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let (mask, path) = line.split_once('\t')?;
            let mask: u32 = mask.parse().ok()?;
            Some((mask, path.to_string()))
        })
        .collect()
}

fn save_index(entries: &[(u32, String)]) {
    let mut p = appdata_arquivos();
    let _ = std::fs::create_dir_all(&p);
    p.push("etiquetas.txt");
    let text: String = entries.iter().map(|(m, path)| format!("{m}\t{path}\n")).collect();
    let _ = std::fs::write(p, text);
}

/// `tags::Tema(tahoe, dark)` — set the tag theme variant.
pub fn tema(tahoe: bool, dark: bool) {
    TAHOE.store(tahoe, Ordering::Relaxed);
    DARK.store(dark, Ordering::Relaxed);
}

/// `tags::Supported(path)` — whether tags are supported on the drive
/// (FIXED or REMOVABLE).
pub fn supported(path: &str) -> bool {
    let root = if path.len() >= 2 && path.as_bytes()[1] == b':' {
        format!("{}:\\", &path[..1])
    } else {
        return false;
    };
    let t = unsafe { GetDriveTypeW(PCWSTR::from_raw(crate::wide(&root).as_ptr())) };
    t == DRIVE_FIXED || t == DRIVE_REMOVABLE
}

fn ads_path(path: &str) -> String {
    format!("{path}:Arquivos.Etiquetas")
}

fn file_times(path: &str) -> Option<(FILETIME, FILETIME, FILETIME)> {
    unsafe {
        let h = CreateFileW(
            PCWSTR::from_raw(crate::wide(path).as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()?;
        let mut c = FILETIME::default();
        let mut a = FILETIME::default();
        let mut m = FILETIME::default();
        let ok = GetFileTime(h, Some(&mut c), Some(&mut a), Some(&mut m)).is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(h);
        if ok {
            Some((c, a, m))
        } else {
            None
        }
    }
}

fn restore_times(path: &str, mut times: (FILETIME, FILETIME, FILETIME)) {
    unsafe {
        let Ok(h) = CreateFileW(
            PCWSTR::from_raw(crate::wide(path).as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) else {
            return;
        };
        let _ = SetFileTime(h, Some(&mut times.0), Some(&mut times.1), Some(&mut times.2));
        let _ = windows::Win32::Foundation::CloseHandle(h);
    }
}

/// `tags::Read(path)` — the tag mask for a file (0 when untagged).
pub fn read(path: &str) -> u32 {
    let Ok(text) = std::fs::read_to_string(ads_path(path)) else {
        return 0;
    };
    text.trim().parse().unwrap_or(0)
}

/// `tags::Write(path, mask)` — set the tag mask for a file
/// (preserving the file times).
pub fn write(path: &str, mask: u32) -> bool {
    let times = file_times(path);
    let ok = std::fs::write(ads_path(path), mask.to_string()).is_ok();
    if let Some(t) = times {
        restore_times(path, t);
    }
    // Keep the index in sync.
    let mut idx = index().lock().unwrap();
    idx.retain(|(_, p)| p != path);
    if mask != 0 {
        idx.push((mask, path.to_string()));
    }
    save_index(&idx);
    if !ok {
        log_line(&format!("tags: não foi possível escrever etiquetas em {path}"));
    }
    ok
}

/// `tags::Tagged(tag)` — the paths tagged with `tag`, revalidated
/// against the ADS.
pub fn tagged(tag: i32) -> Vec<String> {
    let bit = 1u32 << tag;
    let idx = index().lock().unwrap();
    idx.iter()
        .filter(|(m, _)| m & bit != 0)
        .map(|(_, p)| p.clone())
        .filter(|p| read(p) & bit != 0)
        .collect()
}
