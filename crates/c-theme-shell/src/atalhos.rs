//! Port of `src/shell/atalhos.cpp` (`atalhos` namespace in `shell.h`).
//!
//! Jump-list tasks are read from the `.customDestinations-ms` files,
//! recents from `IApplicationDocumentLists` (with Ableton / FL Studio /
//! Cubase special cases and a `Recent\*.lnk` fallback), and the media
//! session via WinRT `GlobalSystemMediaTransportControlsSessionManager`.
//! `Tasks`/`Recent` run on a worker thread with a 300 ms deadline,
//! exactly as the C++ `ComPrazo`.

use crate::{from_wide, log_line, wide};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, FILETIME, GENERIC_READ, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FindClose, FindFirstFileW, FindNextFileW, GetFileAttributesExW, GetFileAttributesW,
    GetFileSize, ReadFile, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    INVALID_FILE_ATTRIBUTES, INVALID_FILE_SIZE, OPEN_EXISTING, WIN32_FILE_ATTRIBUTE_DATA, WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, IPersistFile, IPersistStream, STGM_READ,
};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Title};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, ApplicationDocumentLists, IApplicationDocumentLists, IShellItem, IShellLinkW,
    SHCreateMemStream, SHGetKnownFolderPath, SHLoadIndirectString, ADLT_RECENT, ASSOCF_NONE,
    ASSOCSTR_EXECUTABLE, FOLDERID_LocalAppData, FOLDERID_ProgramFilesX64, FOLDERID_ProgramFilesX86,
    FOLDERID_Profile, FOLDERID_Recent, FOLDERID_RoamingAppData, FOLDERID_System, FOLDERID_Windows,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, ShellLink,
};
use windows::core::{GUID, Interface, PCWSTR, PWSTR};

/// `atalhos::Item` — one jump-list task or recent document.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub title: String,
    pub path: String,
    pub args: String,
    pub dir: String,
    pub recent: bool,
}

/// `atalhos::Media` — the current media session.
#[derive(Clone, Debug, Default)]
pub struct Media {
    pub has: bool,
    pub playing: bool,
    pub can_next: bool,
    pub can_prev: bool,
    pub title: String,
    pub artist: String,
}

const CLSID_SHELLLINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);

struct Cached {
    mt: FILETIME,
    items: Vec<Item>,
    exe: String,
}

impl Default for Cached {
    fn default() -> Self {
        Self { mt: FILETIME::default(), items: Vec::new(), exe: String::new() }
    }
}

static FILES: OnceLock<Mutex<HashMap<String, Cached>>> = OnceLock::new();

fn files() -> &'static Mutex<HashMap<String, Cached>> {
    FILES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn recent_dir() -> String {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Recent, windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0), HANDLE::default()) else {
            return String::new();
        };
        let mut len = 0usize;
        while *p.0.add(len) != 0 {
            len += 1;
        }
        let s = from_wide(std::slice::from_raw_parts(p.0 as *const u16, len));
        CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
        s
    }
}

fn known_folder(id: &GUID) -> String {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(id, windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0), HANDLE::default()) else {
            return String::new();
        };
        let mut len = 0usize;
        while *p.0.add(len) != 0 {
            len += 1;
        }
        let s = from_wide(std::slice::from_raw_parts(p.0 as *const u16, len));
        CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
        s
    }
}

fn read_custom(file: &str, c: &mut Cached) {
    c.items.clear();
    c.exe.clear();
    let Ok(f) = (unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide(file).as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    }) else {
        return;
    };
    let size = unsafe { GetFileSize(f, None) };
    if size == INVALID_FILE_SIZE || size > 4 * 1024 * 1024 {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(f);
        }
        return;
    }
    let mut b = vec![0u8; size as usize];
    let mut rd = 0u32;
    let _ = unsafe { ReadFile(f, Some(&mut b), Some(&mut rd as *mut u32), None) };
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(f);
    }
    b.truncate(rd as usize);
    let cl = CLSID_SHELLLINK.to_u128().to_le_bytes();
    let mut i = 0usize;
    while i + 16 < b.len() {
        if b[i..i + 16] != cl {
            i += 1;
            continue;
        }
        let st = unsafe { SHCreateMemStream(Some(&b[i + 16..])) };
        if let Some(st) = st {
            let sl: windows::core::Result<IShellLinkW> =
                unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) };
            if let Ok(sl) = sl {
                if let Ok(ps) = sl.cast::<IPersistStream>() {
                    if unsafe { ps.Load(&st) }.is_ok() {
                        let mut it = Item::default();
                        let mut p = [0u16; 260];
                        if unsafe { sl.GetPath(&mut p, std::ptr::null_mut(), 0) }.is_ok() {
                            it.path = from_wide(&p);
                        }
                        let mut a = [0u16; 2048];
                        if unsafe { sl.GetArguments(&mut a) }.is_ok() {
                            it.args = from_wide(&a);
                        }
                        let mut d = [0u16; 260];
                        if unsafe { sl.GetWorkingDirectory(&mut d) }.is_ok() {
                            it.dir = from_wide(&d);
                        }
                        if let Ok(pst) = sl.cast::<IPropertyStore>() {
                            if let Ok(mut v) = unsafe { pst.GetValue(&PKEY_Title) } {
                                unsafe {
                                    if v.as_raw().Anonymous.Anonymous.vt == windows::Win32::System::Variant::VT_LPWSTR.0
                                        && !v.as_raw().Anonymous.Anonymous.Anonymous.pwszVal.is_null()
                                    {
                                        let pw = v.as_raw().Anonymous.Anonymous.Anonymous.pwszVal;
                                        let mut len = 0usize;
                                        while *pw.add(len) != 0 {
                                            len += 1;
                                        }
                                        it.title = from_wide(std::slice::from_raw_parts(pw as *const u16, len));
                                    }
                                    let _ = PropVariantClear(&mut v);
                                }
                            }
                        }
                        if !it.title.is_empty() && it.title.starts_with('@') {
                            let mut out = [0u16; 256];
                            if unsafe { SHLoadIndirectString(PCWSTR::from_raw(wide(&it.title).as_ptr()), &mut out, None) }.is_ok() {
                                it.title = from_wide(&out);
                            }
                        }
                        if !it.title.is_empty() && !it.path.is_empty() {
                            if c.exe.is_empty() {
                                c.exe = it.path.to_lowercase();
                            }
                            c.items.push(it);
                        }
                    }
                }
            }
        }
        i += 1;
    }
}

fn tasks_disco(exe_path: &str) -> Vec<Item> {
    let mut out = Vec::new();
    if exe_path.is_empty() {
        return out;
    }
    let want = exe_path.to_lowercase();
    let dir = format!("{}\\CustomDestinations\\", recent_dir());
    let mut fd = WIN32_FIND_DATAW::default();
    let Ok(h) = (unsafe { FindFirstFileW(PCWSTR::from_raw(wide(&format!("{dir}*.customDestinations-ms")).as_ptr()), &mut fd) }) else {
        return out;
    };
    let mut best = FILETIME::default();
    loop {
        let file = format!("{dir}{}", from_wide(&fd.cFileName));
        let mut cache = files().lock().unwrap();
        let c = cache.entry(file.clone()).or_default();
        if c.mt.dwLowDateTime != fd.ftLastWriteTime.dwLowDateTime || c.mt.dwHighDateTime != fd.ftLastWriteTime.dwHighDateTime {
            c.mt = fd.ftLastWriteTime;
            read_custom(&file, c);
        }
        if c.exe == want && !c.items.is_empty() {
            let newer = fd.ftLastWriteTime.dwHighDateTime > best.dwHighDateTime
                || (fd.ftLastWriteTime.dwHighDateTime == best.dwHighDateTime && fd.ftLastWriteTime.dwLowDateTime > best.dwLowDateTime);
            if newer {
                best = fd.ftLastWriteTime;
                out = c.items.clone();
            }
        }
        match unsafe { FindNextFileW(h, &mut fd) } {
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    out
}

fn add_recent(out: &mut Vec<Item>, path: &str, max: i32) {
    if out.len() >= max as usize || path.is_empty() {
        return;
    }
    if out.iter().any(|o| o.path.eq_ignore_ascii_case(path)) {
        return;
    }
    if unsafe { GetFileAttributesW(PCWSTR::from_raw(wide(path).as_ptr())) } == INVALID_FILE_ATTRIBUTES {
        return;
    }
    let mut it = Item { path: path.to_string(), recent: true, ..Default::default() };
    let name = unsafe { windows::Win32::UI::Shell::PathFindFileNameW(PCWSTR::from_raw(wide(path).as_ptr())) };
    let mut name_s = unsafe {
        let mut len = 0usize;
        while *name.0.add(len) != 0 {
            len += 1;
        }
        from_wide(std::slice::from_raw_parts(name.0 as *const u16, len))
    };
    if let Some(pos) = name_s.rfind('.') {
        name_s.truncate(pos);
    }
    it.title = name_s;
    out.push(it);
}

fn ableton_recent(max: i32) -> Vec<Item> {
    let mut out = Vec::new();
    let base = format!("{}\\Ableton\\", known_folder(&FOLDERID_RoamingAppData));
    let mut fd = WIN32_FIND_DATAW::default();
    let Ok(h) = (unsafe { FindFirstFileW(PCWSTR::from_raw(wide(&format!("{base}Live *")).as_ptr()), &mut fd) }) else {
        return out;
    };
    let mut cfg = String::new();
    let mut best = FILETIME::default();
    loop {
        let c = format!("{base}{}\\Preferences\\Preferences.cfg", from_wide(&fd.cFileName));
        let mut a = WIN32_FILE_ATTRIBUTE_DATA::default();
        if unsafe { GetFileAttributesExW(PCWSTR::from_raw(wide(&c).as_ptr()), windows::Win32::Storage::FileSystem::GetFileExInfoStandard, &mut a as *mut _ as *mut std::ffi::c_void) }.is_ok() {
            let newer = a.ftLastWriteTime.dwHighDateTime > best.dwHighDateTime
                || (a.ftLastWriteTime.dwHighDateTime == best.dwHighDateTime && a.ftLastWriteTime.dwLowDateTime > best.dwLowDateTime);
            if newer {
                best = a.ftLastWriteTime;
                cfg = c;
            }
        }
        match unsafe { FindNextFileW(h, &mut fd) } {
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    if cfg.is_empty() {
        return out;
    }
    let Ok(f) = (unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide(&cfg).as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    }) else {
        return out;
    };
    let size = unsafe { GetFileSize(f, None) };
    if size == INVALID_FILE_SIZE || size > 8 * 1024 * 1024 {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(f);
        }
        return out;
    }
    let mut b = vec![0u8; size as usize];
    let mut rd = 0u32;
    let _ = unsafe { ReadFile(f, Some(&mut b), Some(&mut rd as *mut u32), None) };
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(f);
    }
    b.truncate(rd as usize);
    let pat: [u8; 8] = [b'.', 0, b'a', 0, b'l', 0, b's', 0];
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut i = 8usize;
    while i + 8 <= b.len() {
        if b[i..i + 8] != pat {
            i += 1;
            continue;
        }
        let mut st = i;
        let lim = i.saturating_sub(1040);
        while st >= 2 && st > lim {
            let c = (b[st - 2] as u16) | ((b[st - 1] as u16) << 8);
            if c < 0x20 || c == b'"' as u16 || c == b'<' as u16 || c == b'>' as u16 || c == b'|' as u16 {
                break;
            }
            st -= 2;
        }
        // Rebuild as UTF-16 text.
        let units: Vec<u16> = (st..i + 8).step_by(2).map(|k| (b[k] as u16) | ((b[k + 1] as u16) << 8)).collect();
        let mut path = String::from_utf16_lossy(&units);
        let colon = path.find(":/").or_else(|| path.find(":\\"));
        let Some(colon) = colon else {
            i += 1;
            continue;
        };
        if colon < 1 {
            i += 1;
            continue;
        }
        path = path[colon - 1..].replace('/', "\\");
        found.push((st, path));
        i += 1;
    }
    found.sort_by_key(|(pos, _)| *pos);
    for (_, path) in found {
        if out.len() >= max as usize {
            break;
        }
        add_recent(&mut out, &path, max);
    }
    out
}

fn fl_recent(max: i32) -> Vec<Item> {
    let mut out = Vec::new();
    let mut il = windows::Win32::System::Registry::HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR::from_raw(wide("Software\\Image-Line").as_ptr()), 0, KEY_READ, &mut il) } != windows::Win32::Foundation::ERROR_SUCCESS {
        return out;
    }
    let mut i = 0u32;
    loop {
        let mut sub = [0u16; 256];
        let mut n = 256u32;
        if unsafe { RegEnumKeyExW(il, i, PWSTR(sub.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None) } != windows::Win32::Foundation::ERROR_SUCCESS {
            break;
        }
        i += 1;
        let sub_s = from_wide(&sub[..n as usize]);
        if !sub_s.to_lowercase().starts_with("fl studio") {
            continue;
        }
        let mru = format!("{sub_s}\\MRU");
        for k in 0..20 {
            if out.len() >= max as usize {
                break;
            }
            let mut v = [0u16; 512];
            let mut cb = (v.len() * 2) as u32;
            let key = k.to_string();
            if unsafe {
                RegGetValueW(
                    il,
                    PCWSTR::from_raw(wide(&mru).as_ptr()),
                    PCWSTR::from_raw(wide(&key).as_ptr()),
                    RRF_RT_REG_SZ,
                    None,
                    Some(v.as_mut_ptr() as *mut std::ffi::c_void),
                    Some(&mut cb),
                )
            } == windows::Win32::Foundation::ERROR_SUCCESS
            {
                let path = from_wide(&v);
                add_recent(&mut out, &path, max);
            }
        }
    }
    unsafe {
        let _ = RegCloseKey(il);
    }
    out
}

fn cubase_recent(max: i32) -> Vec<Item> {
    let mut out = Vec::new();
    let base = format!("{}\\Steinberg\\", known_folder(&FOLDERID_RoamingAppData));
    let mut fd = WIN32_FIND_DATAW::default();
    let Ok(h) = (unsafe { FindFirstFileW(PCWSTR::from_raw(wide(&format!("{base}Cubase*")).as_ptr()), &mut fd) }) else {
        return out;
    };
    let mut xml = String::new();
    let mut best = FILETIME::default();
    loop {
        let c = format!("{base}{}\\Defaults.xml", from_wide(&fd.cFileName));
        let mut a = WIN32_FILE_ATTRIBUTE_DATA::default();
        if unsafe { GetFileAttributesExW(PCWSTR::from_raw(wide(&c).as_ptr()), windows::Win32::Storage::FileSystem::GetFileExInfoStandard, &mut a as *mut _ as *mut std::ffi::c_void) }.is_ok() {
            let newer = a.ftLastWriteTime.dwHighDateTime > best.dwHighDateTime
                || (a.ftLastWriteTime.dwHighDateTime == best.dwHighDateTime && a.ftLastWriteTime.dwLowDateTime > best.dwLowDateTime);
            if newer {
                best = a.ftLastWriteTime;
                xml = c;
            }
        }
        match unsafe { FindNextFileW(h, &mut fd) } {
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    if xml.is_empty() {
        return out;
    }
    let Ok(f) = (unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide(&xml).as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    }) else {
        return out;
    };
    let size = unsafe { GetFileSize(f, None) };
    if size == INVALID_FILE_SIZE || size > 16 * 1024 * 1024 {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(f);
        }
        return out;
    }
    let mut t = vec![0u8; size as usize];
    let mut rd = 0u32;
    let ok = unsafe { ReadFile(f, Some(&mut t), Some(&mut rd as *mut u32), None) };
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(f);
    }
    if ok.is_err() {
        rd = 0;
    }
    t.truncate(rd as usize);
    let t = String::from_utf8_lossy(&t).into_owned();
    let Some(at) = t.find("GRecentDocumentPaths") else { return out };
    let value = |from: usize, name: &str| -> (String, usize) {
        let key = format!("name=\"{name}\" value=\"");
        let Some(k) = t[from..].find(&key) else { return (String::new(), from) };
        let k = from + k + key.len();
        let Some(e) = t[k..].find('"') else { return (String::new(), k) };
        (t[k..k + e].to_string(), k + e)
    };
    let mut pos = at;
    while out.len() < max as usize {
        let (nm, e1) = value(pos, "Name");
        if nm.is_empty() {
            break;
        }
        if nm.len() < 5 || !nm.to_lowercase().ends_with(".cpr") {
            pos = e1;
            continue;
        }
        let (dir, e2) = value(e1, "Path");
        if dir.is_empty() {
            break;
        }
        pos = e2;
        let w = format!("{dir}{nm}");
        add_recent(&mut out, &w, max);
    }
    out
}

fn implicit_ids(exe: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let le = exe.to_lowercase();
    for kf in [&FOLDERID_ProgramFilesX64, &FOLDERID_ProgramFilesX86, &FOLDERID_System, &FOLDERID_Windows, &FOLDERID_LocalAppData, &FOLDERID_RoamingAppData, &FOLDERID_Profile] {
        let base = known_folder(kf);
        if base.is_empty() {
            continue;
        }
        let base_l = base.to_lowercase();
        if le.starts_with(&format!("{base_l}\\")) {
            ids.push(format!("{}{}", string_from_guid(kf), &exe[base.len()..]));
        }
    }
    ids.push(exe.to_string());
    ids
}

fn string_from_guid(id: &GUID) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { windows::Win32::System::Com::StringFromGUID2(id, &mut buf) };
    from_wide(&buf[..n as usize])
}

fn shell_recent(exe: &str, max: i32) -> Vec<Item> {
    let mut out = Vec::new();
    let dir = format!("{}\\", recent_dir());
    let mut fd = WIN32_FIND_DATAW::default();
    let Ok(h) = (unsafe { FindFirstFileW(PCWSTR::from_raw(wide(&format!("{dir}*.lnk")).as_ptr()), &mut fd) }) else {
        return out;
    };
    let mut lnks: Vec<(FILETIME, String)> = Vec::new();
    loop {
        lnks.push((fd.ftLastWriteTime, format!("{dir}{}", from_wide(&fd.cFileName))));
        match unsafe { FindNextFileW(h, &mut fd) } {
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    lnks.sort_by(|a, b| {
        let ah = (a.0.dwHighDateTime, a.0.dwLowDateTime);
        let bh = (b.0.dwHighDateTime, b.0.dwLowDateTime);
        bh.cmp(&ah)
    });
    let want = exe.to_lowercase();
    let mut ext_ok: HashMap<String, bool> = HashMap::new();
    let mut looked = 0;
    for (_, l) in lnks {
        if out.len() >= max as usize || { looked += 1; looked > 200 } {
            break;
        }
        let sl: windows::core::Result<IShellLinkW> =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) };
        let mut target = String::new();
        if let Ok(sl) = sl {
            if let Ok(pf) = sl.cast::<IPersistFile>() {
                if unsafe { pf.Load(PCWSTR::from_raw(wide(&l).as_ptr()), STGM_READ) }.is_ok() {
                    let mut p = [0u16; 260];
                    if unsafe { sl.GetPath(&mut p, std::ptr::null_mut(), 0) }.is_ok() {
                        target = from_wide(&p);
                    }
                }
            }
        }
        if target.is_empty() {
            continue;
        }
        let ext = unsafe { windows::Win32::UI::Shell::PathFindExtensionW(PCWSTR::from_raw(wide(&target).as_ptr())) };
        let ext_s = unsafe {
            if ext.0.is_null() || *ext.0 == 0 {
                continue;
            }
            let mut len = 0usize;
            while *ext.0.add(len) != 0 {
                len += 1;
            }
            from_wide(std::slice::from_raw_parts(ext.0 as *const u16, len)).to_lowercase()
        };
        let ok = *ext_ok.entry(ext_s.clone()).or_insert_with(|| {
            let mut h2 = [0u16; 260];
            let mut n = 260u32;
            let r = unsafe {
                AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, PCWSTR::from_raw(wide(&ext_s).as_ptr()), PCWSTR::null(), PWSTR::from_raw(h2.as_mut_ptr()), &mut n)
            };
            r.is_ok() && from_wide(&h2[..n as usize]).to_lowercase() == want
        });
        if ok {
            add_recent(&mut out, &target, max);
        }
    }
    out
}

fn recent_disco(aumid: &str, exe_path: &str, max: i32) -> Vec<Item> {
    let mut out = Vec::new();
    let file = unsafe { windows::Win32::UI::Shell::PathFindFileNameW(PCWSTR::from_raw(wide(exe_path).as_ptr())) };
    let file_s = unsafe {
        let mut len = 0usize;
        while *file.0.add(len) != 0 {
            len += 1;
        }
        from_wide(std::slice::from_raw_parts(file.0 as *const u16, len)).to_lowercase()
    };
    if file_s.starts_with("ableton live") {
        out = ableton_recent(max);
    } else if file_s == "fl64.exe" || file_s == "fl.exe" {
        out = fl_recent(max);
    } else if file_s.starts_with("cubase") {
        out = cubase_recent(max);
    }
    if !out.is_empty() {
        return out;
    }
    let dl: windows::core::Result<IApplicationDocumentLists> =
        unsafe { CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) };
    if let Ok(dl) = dl {
        let mut ids = Vec::new();
        if !aumid.is_empty() {
            ids.push(aumid.to_string());
        }
        if !exe_path.is_empty() {
            ids.extend(implicit_ids(exe_path));
        }
        for id in ids {
            if unsafe { dl.SetAppID(PCWSTR::from_raw(wide(&id).as_ptr())) }.is_err() {
                continue;
            }
            let Ok(arr) = (unsafe { dl.GetList::<IObjectArray>(ADLT_RECENT, max as u32) }) else { continue };
            let Ok(n) = (unsafe { arr.GetCount() }) else { continue };
            for i in 0..n {
                if let Ok(si) = unsafe { arr.GetAt::<IShellItem>(i) } {
                    let mut it = Item::default();
                    let mut p = PWSTR::null();
                    if let Ok(name) = unsafe { si.GetDisplayName(SIGDN_FILESYSPATH) } {
                        p = name;
                    }
                    if !p.is_null() {
                        let mut len = 0usize;
                        while unsafe { *p.0.add(len) } != 0 {
                            len += 1;
                        }
                        it.path = unsafe { from_wide(std::slice::from_raw_parts(p.0 as *const u16, len)) };
                        unsafe { CoTaskMemFree(Some(p.0 as *const std::ffi::c_void)) };
                    }
                    let mut nm = PWSTR::null();
                    if let Ok(name) = unsafe { si.GetDisplayName(SIGDN_NORMALDISPLAY) } {
                        nm = name;
                    }
                    if !nm.is_null() {
                        let mut len = 0usize;
                        while unsafe { *nm.0.add(len) } != 0 {
                            len += 1;
                        }
                        it.title = unsafe { from_wide(std::slice::from_raw_parts(nm.0 as *const u16, len)) };
                        unsafe { CoTaskMemFree(Some(nm.0 as *const std::ffi::c_void)) };
                    }
                    if !it.path.is_empty() && !it.title.is_empty() {
                        it.recent = true;
                        out.push(it);
                    }
                    continue;
                }
                if let Ok(sl) = unsafe { arr.GetAt::<IShellLinkW>(i) } {
                    let mut p = [0u16; 260];
                    if unsafe { sl.GetPath(&mut p, std::ptr::null_mut(), 0) }.is_ok() {
                        let path = from_wide(&p);
                        let name = unsafe { windows::Win32::UI::Shell::PathFindFileNameW(PCWSTR::from_raw(wide(&path).as_ptr())) };
                        let name_s = unsafe {
                            let mut len = 0usize;
                            while *name.0.add(len) != 0 {
                                len += 1;
                            }
                            from_wide(std::slice::from_raw_parts(name.0 as *const u16, len))
                        };
                        if !path.is_empty() {
                            out.push(Item { path, title: name_s, recent: true, ..Default::default() });
                        }
                    }
                }
            }
            if !out.is_empty() {
                log_line(&format!("atalhos: {} recentes pela identidade {id}", out.len()));
                break;
            }
        }
    }
    if out.is_empty() && !exe_path.is_empty() {
        out = shell_recent(exe_path, max);
    }
    out
}

/// `atalhos::AumidOf(h)` — the AppUserModelID of window `h`.
pub fn aumid_of(h: HWND) -> String {
    if h == HWND::default() {
        return String::new();
    }
    let mut out = String::new();
    unsafe {
        let Ok(ps): windows::core::Result<IPropertyStore> = SHGetPropertyStoreForWindow(h) else {
            return out;
        };
        if let Ok(mut v) = ps.GetValue(&PKEY_AppUserModel_ID) {
            if v.as_raw().Anonymous.Anonymous.vt == windows::Win32::System::Variant::VT_LPWSTR.0
                && !v.as_raw().Anonymous.Anonymous.Anonymous.pwszVal.is_null()
            {
                let pw = v.as_raw().Anonymous.Anonymous.Anonymous.pwszVal;
                let mut len = 0usize;
                while *pw.add(len) != 0 {
                    len += 1;
                }
                out = from_wide(std::slice::from_raw_parts(pw as *const u16, len));
            }
            let _ = PropVariantClear(&mut v);
        }
    }
    out
}

/// `atalhos::Run(it)` — launch a jump-list item.
pub fn run(it: &Item) {
    if it.recent {
        crate::shell::abrir("open", &it.path, None, None, 1);
        return;
    }
    crate::shell::abrir(
        "open",
        &it.path,
        if it.args.is_empty() { None } else { Some(&it.args) },
        if it.dir.is_empty() { None } else { Some(&it.dir) },
        1,
    );
    log_line(&format!("atalhos: \"{}\" ({} {})", it.title, it.path, it.args));
}

/// `atalhos::MediaOf(exe, aumid)` — the media session.
///
/// Port of `MediaOf` (`atalhos.cpp`): a worker thread (MTA) requests
/// the `GlobalSystemMediaTransportControlsSessionManager`, finds the
/// session whose `SourceAppUserModelId` matches `aumid` or contains
/// the exe basename, and reads playback info + media properties,
/// with an 800 ms deadline — `{}` when nothing answers in time.
pub fn media_of(exe_path: &str, aumid: &str) -> Media {
    if exe_path.is_empty() && aumid.is_empty() {
        return Media::default();
    }
    let exe_path = exe_path.to_string();
    let aumid = aumid.to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let hr = unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let m = session_media(&exe_path, &aumid);
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        let _ = tx.send(m);
    });
    match rx.recv_timeout(std::time::Duration::from_millis(800)) {
        Ok(m) => m,
        Err(_) => {
            log_line("atalhos: controles de mídia não responderam em 800 ms (menu sem eles)");
            Media::default()
        }
    }
}

fn session_of(exe_path: &str, aumid: &str) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    let mut base = exe_path.rsplit(['\\', '/']).next().unwrap_or(exe_path).to_lowercase();
    if base.len() > 4 {
        base.truncate(base.len() - 4);
    }
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.get().ok()?;
    let sessions = mgr.GetSessions().ok()?;
    let n = sessions.Size().ok()?;
    for i in 0..n {
        let Ok(s) = sessions.GetAt(i) else { continue };
        let Ok(src) = s.SourceAppUserModelId() else { continue };
        let src = src.to_string().to_lowercase();
        if (!aumid.is_empty() && src == aumid.to_lowercase()) || (!base.is_empty() && src.contains(&base)) {
            return Some(s);
        }
    }
    None
}

fn session_media(exe_path: &str, aumid: &str) -> Media {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus;
    let Some(s) = session_of(exe_path, aumid) else {
        return Media::default();
    };
    let mut m = Media { has: true, ..Default::default() };
    if let Ok(info) = s.GetPlaybackInfo() {
        if let Ok(st) = info.PlaybackStatus() {
            m.playing = st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        }
        if let Ok(c) = info.Controls() {
            m.can_next = c.IsNextEnabled().unwrap_or(false);
            m.can_prev = c.IsPreviousEnabled().unwrap_or(false);
        }
    }
    if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        m.title = p.Title().map(|t| t.to_string()).unwrap_or_default();
        m.artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
    }
    m
}

/// `atalhos::MediaCommand(exe, aumid, cmd)` — send a media command.
///
/// Port of `MediaCommand` (`atalhos.cpp`): a detached thread finds
/// the session (or the current session when no exe/aumid is given)
/// and toggles (0), skips next (1), skips previous (2) or stops
/// (anything else).
pub fn media_command(exe_path: &str, aumid: &str, cmd: i32) {
    let exe_path = exe_path.to_string();
    let aumid = aumid.to_string();
    std::thread::spawn(move || {
        use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
        let hr = unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let s = if exe_path.is_empty() && aumid.is_empty() {
            GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.get().ok())
                .and_then(|mgr| mgr.GetCurrentSession().ok())
        } else {
            session_of(&exe_path, &aumid)
        };
        if let Some(s) = s {
            let _ = match cmd {
                0 => s.TryTogglePlayPauseAsync().and_then(|op| op.get()),
                1 => s.TrySkipNextAsync().and_then(|op| op.get()),
                2 => s.TrySkipPreviousAsync().and_then(|op| op.get()),
                _ => s.TryStopAsync().and_then(|op| op.get()),
            };
        } else {
            log_line(&format!("mídia: nenhuma sessão de mídia para o comando {cmd}"));
        }
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
    });
}

fn com_prazo<F>(ler: F) -> Vec<Item>
where
    F: FnOnce() -> Vec<Item> + Send + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let r = ler();
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        let _ = tx.send(r);
    });
    match rx.recv_timeout(std::time::Duration::from_millis(300)) {
        Ok(r) => r,
        Err(_) => {
            log_line("atalhos: o disco demorou; o menu abre sem os itens do app");
            Vec::new()
        }
    }
}

/// `atalhos::Tasks(exePath)` — jump-list tasks for an exe (300 ms deadline).
pub fn tasks(exe_path: &str) -> Vec<Item> {
    let exe_path = exe_path.to_string();
    com_prazo(move || tasks_disco(&exe_path))
}

/// `atalhos::Recent(aumid, exePath, max)` — recent documents (300 ms deadline).
pub fn recent(aumid: &str, exe_path: &str, max: i32) -> Vec<Item> {
    let aumid = aumid.to_string();
    let exe_path = exe_path.to_string();
    com_prazo(move || recent_disco(&aumid, &exe_path, max))
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::BOOL as _UnusedBool;
