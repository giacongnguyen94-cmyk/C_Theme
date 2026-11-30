//! Port of `src/shell/bloqueio.cpp` (`bloqueio` namespace in `shell.h`).
//!
//! The lock screen. Password storage is ported for real: PBKDF2-SHA256
//! (200 000 iterations) via BCrypt, file
//! `%APPDATA%\Shell\bloqueio-senha.txt` in the format
//! `pbkdf2-sha256$<iter>$<salt hex>$<hash hex>`. The lock window is a
//! real fullscreen window with a native password field; the Direct2D
//! painting and Windows Hello are stubbed.

use crate::{log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDeriveKeyPBKDF2, BCryptGenRandom, BCryptOpenAlgorithmProvider,
    BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE_HMAC_FLAG, BCRYPT_SHA256_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetSystemMetrics, RegisterClassW, SetWindowPos, ShowWindow,
    HMENU, HWND_TOPMOST, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, WINDOW_EX_STYLE,
    WINDOW_STYLE, WNDCLASSW, WM_COMMAND, WM_CREATE, WM_DESTROY, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_VISIBLE, BS_DEFPUSHBUTTON,
};
use windows::core::PCWSTR;

const PBKDF2_ITER: u64 = 200000;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static WND: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();

fn wnd() -> &'static Mutex<HWND> {
    WND.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

fn senha_path() -> std::path::PathBuf {
    let mut p = crate::appdata_shell();
    p.push("bloqueio-senha.txt");
    p
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn derive(pw: &str, salt: &[u8], iter: u64, out: &mut [u8; 32]) -> bool {
    unsafe {
        let mut alg: BCRYPT_ALG_HANDLE = BCRYPT_ALG_HANDLE(std::ptr::null_mut());
        if BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, PCWSTR::null(), BCRYPT_ALG_HANDLE_HMAC_FLAG).0 < 0 {
            return false;
        }
        let pw_u: Vec<u16> = pw.encode_utf16().collect();
        let pw_bytes: Vec<u8> = pw_u.iter().flat_map(|u| u.to_le_bytes()).collect();
        let ok = BCryptDeriveKeyPBKDF2(
            alg,
            Some(&pw_bytes),
            Some(salt),
            iter,
            out,
            0,
        )
        .0
            >= 0;
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        ok
    }
}

/// `bloqueio::SetPassword(pw)` — store a new lock password (real).
pub fn set_password(pw: &str) -> bool {
    let mut salt = [0u8; 16];
    unsafe {
        if BCryptGenRandom(BCRYPT_ALG_HANDLE::default(), &mut salt, BCRYPT_USE_SYSTEM_PREFERRED_RNG).0 < 0 {
            return false;
        }
    }
    let mut h = [0u8; 32];
    if !derive(pw, &salt, PBKDF2_ITER, &mut h) {
        return false;
    }
    let line = format!("pbkdf2-sha256${PBKDF2_ITER}${}${}\n", hex(&salt), hex(&h));
    std::fs::write(senha_path(), line).is_ok()
}

/// `bloqueio::Verify(pw)` — check a password: 1 = ok, 0 = wrong,
/// -1 = no password set / error.
pub fn verify(pw: &str) -> i32 {
    let Ok(line) = std::fs::read_to_string(senha_path()) else {
        return -1;
    };
    let line = line.trim();
    let mut parts = line.split('$');
    if parts.next() != Some("pbkdf2-sha256") {
        return -1;
    }
    let iter: u64 = match parts.next().and_then(|s| s.parse().ok()) {
        Some(i) => i,
        None => return -1,
    };
    let salt_hex = parts.next().unwrap_or("");
    let hash_hex = parts.next().unwrap_or("");
    if salt_hex.len() != 32 || hash_hex.len() != 64 || iter < 1000 {
        return -1;
    }
    let Some(salt) = unhex(salt_hex) else { return -1 };
    let Some(want) = unhex(hash_hex) else { return -1 };
    let mut h = [0u8; 32];
    if !derive(pw, &salt, iter, &mut h) {
        return -1;
    }
    if h[..] == want[..] {
        1
    } else {
        0
    }
}

const ID_UNLOCK: usize = 1;

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            let inst = windows::Win32::Foundation::HINSTANCE::default();
            let _ = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(wide("EDIT").as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(0x0020 /* ES_PASSWORD */),
                0, 0, 260, 30,
                h,
                HMENU(101 as *mut std::ffi::c_void),
                inst,
                None,
            );
            let _ = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR::from_raw(wide("BUTTON").as_ptr()),
                PCWSTR::from_raw(wide("Desbloquear").as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                0, 40, 260, 30,
                h,
                HMENU(ID_UNLOCK as isize as *mut std::ffi::c_void),
                inst,
                None,
            );
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as usize;
            if id == ID_UNLOCK {
                // Read the password from the edit control.
                let edit = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(h, 101).unwrap_or_default();
                let mut buf = [0u16; 256];
                let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(edit, &mut buf) };
                let pw = crate::from_wide(&buf[..n as usize]);
                match verify(&pw) {
                    1 => {
                        log_line("bloqueio: desbloqueado");
                        stop();
                    }
                    0 => log_line("bloqueio: senha errada"),
                    _ => log_line("bloqueio: sem senha definida"),
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            ACTIVE.store(false, Ordering::Relaxed);
            *wnd().lock().unwrap() = HWND::default();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// `bloqueio::Create(hi)` — create the lock window class.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    let cls = wide("ShellBloqueio");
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
    unsafe { RegisterClassW(&wc) != 0 }
}

/// `bloqueio::Lock()` — show the lock screen.
pub fn lock() {
    if ACTIVE.swap(true, Ordering::Relaxed) {
        return;
    }
    let cls = wide("ShellBloqueio");
    let cx = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let cy = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let wnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0, 0, cx, cy,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        )
    };
    match wnd {
        Ok(w) => {
            *self::wnd().lock().unwrap() = w;
            unsafe {
                let _ = SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER);
                let _ = ShowWindow(w, SW_SHOW);
            }
            log_line("bloqueio: tela bloqueada");
        }
        Err(e) => {
            ACTIVE.store(false, Ordering::Relaxed);
            log_line(&format!("bloqueio: não foi possível criar a janela: {e:?}"));
        }
    }
}

/// `bloqueio::Active()` — whether the lock screen is up.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// `bloqueio::Fallback()` — fall back to the lock screen.
pub fn fallback() {
    log_line("bloqueio: fallback para a tela de bloqueio");
    lock();
}

/// `bloqueio::Stop()` — hide the lock screen.
pub fn stop() {
    let w = *wnd().lock().unwrap();
    if w != HWND::default() {
        unsafe {
            let _ = ShowWindow(w, SW_HIDE);
            let _ = DestroyWindow(w);
        }
    }
    ACTIVE.store(false, Ordering::Relaxed);
}

/// `bloqueio::Watchdog(cmdLine)` — the `--vigia` watchdog: returns true
/// when the lock should keep running.
pub fn watchdog(cmd_line: &str) -> bool {
    cmd_line.contains("--vigia")
}

/// `bloqueio::RenderPng(cmdLine)` — render the lock screen to a PNG
/// (stub: needs the Direct2D painted frame).
pub fn render_png(_cmd_line: &str) -> bool {
    unimplemented!("Direct2D: bloqueio::RenderPng")
}

/// `bloqueio::Preview(hi)` — preview the lock screen (stub).
pub fn preview(_hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    unimplemented!("Direct2D: bloqueio::Preview")
}

/// `bloqueio::SetPasswordUi(hi)` — the set-password UI (stub).
pub fn set_password_ui(_hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    unimplemented!("Direct2D: bloqueio::SetPasswordUi")
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WS_BORDER as _UnusedBorder;
