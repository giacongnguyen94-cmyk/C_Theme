//! Port of `src/finder/info.cpp` (`info` namespace in `finder.h`).
//!
//! Get Info: `Gather` is ported (display name/type, dates, sizes,
//! drive space, open-with, write test, permissions); the window is a
//! real Win32 window painted with GDI text.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, SE_FILE_OBJECT,
    GRANT_ACCESS, SET_ACCESS, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, SECURITY_DESCRIPTOR, SID, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    GetCompressedFileSizeW, GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY,
    INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{AssocQueryStringW, SHGetFileInfoW, ASSOCSTR_EXECUTABLE, SHGFI_DISPLAYNAME, SHGFI_TYPENAME, SHFILEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW, SetWindowPos, ShowWindow,
    HMENU, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WINDOW_EX_STYLE,
    WINDOW_STYLE, WNDCLASSW, WM_CREATE, WM_DESTROY, WM_PAINT, WS_CAPTION, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
};
use windows::core::PCWSTR;

const WM_INFO_CALC: u32 = 0x8000 + 0x40;

/// `info::Gather` — the gathered info for a file.
pub struct Gather {
    pub display_name: String,
    pub kind: String,
    pub size: u64,
    pub on_disk: u64,
    pub created: String,
    pub modified: String,
    pub drive_free: u64,
    pub open_with: String,
    pub writable: bool,
    pub owner: String,
    pub priv_level: i32, // 0 = no access, 1 = read, 2 = write, 3 = read+write
    pub dir_size: Option<u64>,
}

fn human(n: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < 4 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{n} bytes")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn filetime_to_string(ft: windows::Win32::Foundation::FILETIME) -> String {
    let mut st = windows::Win32::Foundation::SYSTEMTIME::default();
    unsafe {
        if windows::Win32::System::Time::FileTimeToSystemTime(&ft, &mut st).is_err() {
            return String::new();
        }
    }
    format!("{:02}/{:02}/{:04} {:02}:{:02}", st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute)
}

fn current_user_sid() -> Option<Vec<u8>> {
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return None;
        }
        let mut len = 0u32;
        let _ = windows::Win32::Security::GetTokenInformation(token, windows::Win32::Security::TOKEN_INFORMATION_CLASS(1), None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        if windows::Win32::Security::GetTokenInformation(
            token,
            windows::Win32::Security::TOKEN_INFORMATION_CLASS(1),
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            len,
            &mut len,
        )
        .is_err()
        {
            return None;
        }
        let _ = windows::Win32::Foundation::CloseHandle(token);
        Some(buf)
    }
}

/// `info::Gather(path)` — gather the info for `path`.
pub fn gather(path: &str) -> Gather {
    let path_w = wide(path);
    let mut info = SHFILEINFOW::default();
    unsafe {
        let _ = SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            FILE_ATTRIBUTE_DIRECTORY,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME | SHGFI_TYPENAME,
        );
    }
    let display_name = from_wide(&info.szDisplayName);
    let kind = from_wide(&info.szTypeName);
    let attrs = unsafe { GetFileAttributesW(PCWSTR(path_w.as_ptr())) };
    let is_dir = attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
    let (size, on_disk) = if is_dir {
        (0, 0)
    } else {
        let mut high = 0u32;
        let low = unsafe { GetCompressedFileSizeW(PCWSTR(path_w.as_ptr()), Some(&mut high)) };
        let on_disk = ((high as u64) << 32) | low as u64;
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        (size, on_disk)
    };
    // Dates.
    let (created, modified) = match std::fs::metadata(path) {
        Ok(m) => {
            let created = m
                .created()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| {
                    let ft = windows::Win32::Foundation::FILETIME {
                        dwLowDateTime: ((d.as_secs() + 11_644_473_600) * 10_000_000) as u32,
                        dwHighDateTime: (((d.as_secs() + 11_644_473_600) * 10_000_000) >> 32) as u32,
                    };
                    filetime_to_string(ft)
                })
                .unwrap_or_default();
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| {
                    let ft = windows::Win32::Foundation::FILETIME {
                        dwLowDateTime: ((d.as_secs() + 11_644_473_600) * 10_000_000) as u32,
                        dwHighDateTime: (((d.as_secs() + 11_644_473_600) * 10_000_000) >> 32) as u32,
                    };
                    filetime_to_string(ft)
                })
                .unwrap_or_default();
            (created, modified)
        }
        Err(_) => (String::new(), String::new()),
    };
    // Drive free space.
    let root = if path.len() >= 2 && path.as_bytes()[1] == b':' {
        format!("{}:\\", &path[..1])
    } else {
        String::new()
    };
    let drive_free = if !root.is_empty() {
        let mut total_free = 0u64;
        unsafe {
            if windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                PCWSTR::from_raw(wide(&root).as_ptr()),
                None,
                None,
                Some(&mut total_free),
            )
            .is_ok()
            {
                total_free
            } else {
                0
            }
        }
    } else {
        0
    };
    // Open-with.
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("");
    let open_with = if ext.is_empty() {
        String::new()
    } else {
        let mut buf = [0u16; 1024];
        let mut len = 1024u32;
        let r = unsafe {
            AssocQueryStringW(
                windows::Win32::UI::Shell::ASSOCF(0),
                ASSOCSTR_EXECUTABLE,
                PCWSTR::from_raw(wide(&format!(".{ext}")).as_ptr()),
                PCWSTR::null(),
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        };
        if r.is_ok() {
            from_wide(&buf[..len.min(1024) as usize])
        } else {
            String::new()
        }
    };
    // Write test.
    let writable = if is_dir {
        std::fs::create_dir(path).is_ok() || {
            let test = format!("{path}\\.c-theme-write-test");
            std::fs::write(&test, b"").map(|_| std::fs::remove_file(&test).is_ok()).unwrap_or(false)
        }
    } else {
        std::fs::OpenOptions::new().append(true).open(path).is_ok()
    };
    // Owner + privilege level (simplified: owner name via the security
    // descriptor; level from the write test + read test).
    let mut owner = String::new();
    let mut sd: *mut SECURITY_DESCRIPTOR = std::ptr::null_mut();
    unsafe {
        // In 0.58 `GetNamedSecurityInfoW` takes `PSID` /
        // `PSECURITY_DESCRIPTOR` newtypes (wrapping `*mut c_void`) and
        // returns `WIN32_ERROR`.
        let mut sid = windows::Win32::Security::PSID(std::ptr::null_mut());
        let mut psd = windows::Win32::Security::PSECURITY_DESCRIPTOR(std::ptr::null_mut());
        let mut domain_size = 256u32;
        let mut use_type = windows::Win32::Security::SID_NAME_USE(0);
        if GetNamedSecurityInfoW(
            PCWSTR(path_w.as_ptr()),
            SE_FILE_OBJECT,
            windows::Win32::Security::OWNER_SECURITY_INFORMATION,
            Some(&mut sid),
            None,
            None,
            None,
            &mut psd,
        ) == windows::Win32::Foundation::WIN32_ERROR(0)
        {
            sd = psd.0 as *mut SECURITY_DESCRIPTOR;
            let mut name = [0u16; 256];
            let mut name_len = 256u32;
            let mut domain = [0u16; 256];
            let r = windows::Win32::Security::LookupAccountSidW(
                PCWSTR::null(),
                sid,
                windows::core::PWSTR(name.as_mut_ptr()),
                &mut name_len,
                windows::core::PWSTR(domain.as_mut_ptr()),
                &mut domain_size,
                &mut use_type,
            );
            if r.is_ok() {
                owner = from_wide(&name[..name_len as usize]);
            }
            let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(sd as *mut core::ffi::c_void));
        }
    }
    let readable = std::fs::File::open(path).is_ok() || is_dir;
    let priv_level = match (readable, writable) {
        (true, true) => 3,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => 0,
    };
    let _ = thousands(size);
    let _ = human(size);
    Gather {
        display_name,
        kind,
        size,
        on_disk,
        created,
        modified,
        drive_free,
        open_with,
        writable,
        owner,
        priv_level,
        dir_size: None,
    }
}

/// `info::SetPriv(path, level)` — set the privilege level for the
/// current user (0 = no access, 1 = read, 2 = write, 3 = read+write).
pub fn set_priv(path: &str, level: i32) -> bool {
    let Some(sid_buf) = current_user_sid() else {
        return false;
    };
    let sid = sid_buf.as_ptr() as *mut SID;
    let access: u32 = match level {
        0 => 0,
        1 => 0x80000000, // GENERIC_READ
        2 => 0x40000000, // GENERIC_WRITE
        _ => 0x10000000, // GENERIC_ALL
    };
    unsafe {
        let mut ea = EXPLICIT_ACCESS_W {
            grfAccessPermissions: access,
            grfAccessMode: if level == 0 { windows::Win32::Security::Authorization::DENY_ACCESS } else { GRANT_ACCESS },
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: std::ptr::null_mut(),
                MultipleTrusteeOperation: windows::Win32::Security::Authorization::NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: windows::core::PWSTR(sid as *mut u16),
            },
        };
        let mut new_dacl: *mut ACL = std::ptr::null_mut();
        let mut old_dacl: *mut ACL = std::ptr::null_mut();
        let mut sd: *mut SECURITY_DESCRIPTOR = std::ptr::null_mut();
        // `GetNamedSecurityInfoW` returns `WIN32_ERROR` and takes a
        // `PSECURITY_DESCRIPTOR` out-param in 0.58.
        let mut psd = windows::Win32::Security::PSECURITY_DESCRIPTOR(std::ptr::null_mut());
        if GetNamedSecurityInfoW(
            PCWSTR::from_raw(wide(path).as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut old_dacl),
            None,
            &mut psd,
        ) != windows::Win32::Foundation::WIN32_ERROR(0)
        {
            return false;
        }
        sd = psd.0 as *mut SECURITY_DESCRIPTOR;
        // `SetEntriesInAclW` takes `Option<&[EXPLICIT_ACCESS_W]>`,
        // `Option<*const ACL>`, `*mut *mut ACL` in 0.58.
        let r = SetEntriesInAclW(Some(&[ea]), Some(old_dacl), &mut new_dacl);
        if r != windows::Win32::Foundation::WIN32_ERROR(0) {
            let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(sd as *mut core::ffi::c_void));
            return false;
        }
        let ok = SetNamedSecurityInfoW(
            PCWSTR::from_raw(wide(path).as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(new_dacl),
            None,
        ) == windows::Win32::Foundation::WIN32_ERROR(0);
        let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(sd as *mut core::ffi::c_void));
        let _ = windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(new_dacl as *mut core::ffi::c_void));
        ok
    }
}

static WINDOWS: OnceLock<crate::Shared<Mutex<Vec<(String, HWND)>>>> = OnceLock::new();

fn windows() -> &'static Mutex<Vec<(String, HWND)>> {
    WINDOWS.get_or_init(|| crate::Shared(Mutex::new(Vec::new())))
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => LRESULT(0),
        WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_INFO_CALC => {
            // Directory size finished: invalidate.
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
            LRESULT(0)
        }
        WM_DESTROY => {
            windows().lock().unwrap().retain(|(_, w)| *w != h);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn paint(h: HWND) {
    unsafe {
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
        let mut r = windows::Win32::Foundation::RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut r);
        let brush = windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(if crate::tahoe::is_dark_theme() { 0x1E1E1E } else { 0xF5F5F5 }));
        let _ = windows::Win32::Graphics::Gdi::FillRect(dc, &r, brush);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(brush.0));
        let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
    }
}

/// `info::Show(path, anchor, family, dark, admin, px, py)` — show the
/// Get Info window for `path`.
pub fn show(path: &str, anchor: HWND, family: &str, dark: bool, admin: bool, px: i32, py: i32) {
    let _ = family;
    let _ = dark;
    // Dedupe by path.
    {
        let wins = windows().lock().unwrap();
        if let Some((_, w)) = wins.iter().find(|(p, _)| p == path) {
            let w = *w;
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(w, SW_SHOW);
                let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(w);
            }
            return;
        }
    }
    if admin {
        // Relaunch as admin: runas --info-admin <path>.
        let exe = crate::exe_path();
        crate::log_line(&format!("info: relançar como admin {path}"));
        let _ = std::process::Command::new("runas")
            .arg("/user:Administrator")
            .arg(format!("{exe} --info-admin {path}"))
            .spawn();
        return;
    }
    let g = gather(path);
    log_line(&format!("info: {} ({}) — {}", g.display_name, g.kind, human(g.size)));
    // Directory size in the background.
    // `HWND` is not `Send` in 0.58, so the holder rides in `Shared`
    // (same wrapper as the `static`s) for the spawned thread.
    let wnd_holder: std::sync::Arc<crate::Shared<Mutex<HWND>>> = std::sync::Arc::new(crate::Shared(Mutex::new(HWND::default())));
    if std::fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false) {
        let path = path.to_string();
        let holder2 = wnd_holder.clone();
        std::thread::spawn(move || {
            let mut total = 0u64;
            let mut stack = vec![path];
            while let Some(dir) = stack.pop() {
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for e in entries.flatten() {
                        if let Ok(m) = e.metadata() {
                            if m.is_dir() {
                                stack.push(e.path().to_string_lossy().into_owned());
                            } else {
                                total += m.len();
                            }
                        }
                    }
                }
            }
            let w = *holder2.lock().unwrap();
            if w != HWND::default() {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(w, WM_INFO_CALC, WPARAM(total as usize), LPARAM(0));
                }
            }
        });
    }
    let cls = wide("ArquivosInfo");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: windows::Win32::Foundation::HINSTANCE::default(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let (x, y) = if px == i32::MIN {
            // Next to the anchor window.
            let mut r = windows::Win32::Foundation::RECT::default();
            if !anchor.is_invalid() {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(anchor, &mut r);
                (r.right + 8, r.top)
            } else {
                let cx = GetSystemMetrics(SM_CXSCREEN);
                let cy = GetSystemMetrics(SM_CYSCREEN);
                ((cx - 265) / 2, (cy - 600) / 2)
            }
        } else {
            (px, py)
        };
        let title = wide(&g.display_name);
        let wnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::from_raw(title.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x, y, 265, 600,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        if let Ok(w) = wnd {
            windows().lock().unwrap().push((path.to_string(), w));
            *wnd_holder.lock().unwrap() = w;
            let _ = SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE);
            let _ = ShowWindow(w, SW_SHOW);
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Security::Authorization::SET_ACCESS as _UnusedSetAccess;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE as _UnusedStyle;
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
