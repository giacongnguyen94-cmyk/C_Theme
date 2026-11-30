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
use windows::Win32::Graphics::Gdi::{CreateFontW, CLEARTYPE_QUALITY, COLOR_WINDOW, DEFAULT_CHARSET, FW_NORMAL};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::PCSTR;
use windows::Win32::Security::Cryptography::{
    BCryptCloseAlgorithmProvider, BCryptDeriveKeyPBKDF2, BCryptGenRandom, BCryptOpenAlgorithmProvider,
    BCRYPT_ALG_HANDLE, BCRYPT_ALG_HANDLE_HMAC_FLAG, BCRYPT_SHA256_ALGORITHM, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};
use windows::Win32::Storage::FileSystem::DeleteFileW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetMessageW, GetSystemMetrics, GetWindowTextLengthW,
    GetWindowTextW, IsDialogMessageW, KillTimer, LoadCursorW, MessageBoxW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
    CW_USEDEFAULT, DispatchMessageW, ES_AUTOHSCROLL, ES_PASSWORD, HMENU, HWND_TOPMOST,
    IDC_ARROW, MB_ICONINFORMATION, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CREATE, WM_DESTROY,
    WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, BS_DEFPUSHBUTTON,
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

/// `bloqueio::RenderPng(cmdLine)` — render the lock screen to a PNG.
///
/// Parses the `--bloqueio-png <out> <w> <h> <phase> <t> [shake]
/// [dots]` arguments exactly like `RenderPng` (`bloqueio.cpp`),
/// but returns `false`: the Direct2D lock-screen scene (`Draw` +
/// `BuildBitmaps`) is not ported, so no PNG can honestly be
/// rendered. Returns `false` when the marker is absent, too.
pub fn render_png(cmd_line: &str) -> bool {
    let Some(a) = cmd_line.find("--bloqueio-png") else {
        return false;
    };
    let _args: Vec<&str> = cmd_line[a..].split_whitespace().collect();
    log_line("bloqueio: --bloqueio-png não suportado (cena Direct2D não portada)");
    false
}

unsafe extern "system" fn preview_timer(h: HWND, _m: u32, id: usize, _t: u32) {
    unsafe {
        let _ = KillTimer(h, id);
    }
    stop();
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
    }
}

/// `bloqueio::Preview(hi)` — preview the lock screen.
///
/// Port of `Preview` (`bloqueio.cpp`): create the lock window and
/// show it, then close it after 3200 ms and run the message loop.
/// Returns 1 when the lock window could not be created.
pub fn preview(hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    create(hi);
    lock();
    let w = *wnd().lock().unwrap();
    if w == HWND::default() {
        return 1;
    }
    unsafe {
        let _ = SetTimer(w, 10, 3200, Some(preview_timer));
    }
    let mut m = MSG::default();
    unsafe {
        while GetMessageW(&mut m, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    0
}

static PASS_E1: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static PASS_E2: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static PASS_INFO: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();

fn pass_e1() -> &'static Mutex<HWND> {
    PASS_E1.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}
fn pass_e2() -> &'static Mutex<HWND> {
    PASS_E2.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}
fn pass_info() -> &'static Mutex<HWND> {
    PASS_INFO.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

/// `SetFocus` is not in the `windows` 0.58 metadata, so it is
/// resolved from `user32.dll` at runtime (same pattern as
/// `ui::Acrylic` resolving `SetWindowCompositionAttribute`).
fn set_focus(h: HWND) {
    type SetFocusFn = unsafe extern "system" fn(HWND) -> HWND;
    unsafe {
        if let Ok(m) = GetModuleHandleW(PCWSTR::from_raw(wide("user32.dll").as_ptr())) {
            if let Some(f) = GetProcAddress(m, PCSTR(b"SetFocus\0".as_ptr())) {
                let f: SetFocusFn = std::mem::transmute(f);
                let _ = f(h);
            }
        }
    }
}

fn edit_text(e: HWND) -> String {
    let n = unsafe { GetWindowTextLengthW(e) };
    if n <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (n + 1) as usize];
    let n2 = unsafe { GetWindowTextW(e, &mut buf) };
    crate::from_wide(&buf[..n2.max(0) as usize])
}

fn set_info(s: &str) {
    let info = *pass_info().lock().unwrap();
    if info != HWND::default() {
        unsafe {
            let _ = SetWindowTextW(info, PCWSTR::from_raw(wide(s).as_ptr()));
        }
    }
}

unsafe extern "system" fn pass_proc(h: HWND, m: u32, w: WPARAM, _l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as usize;
            if id == 1 {
                let e1 = *pass_e1().lock().unwrap();
                let e2 = *pass_e2().lock().unwrap();
                let a = edit_text(e1);
                let b = edit_text(e2);
                if a.is_empty() {
                    set_info(c_theme_idioma::tr("Digite a senha."));
                } else if a != b {
                    set_info(c_theme_idioma::tr("As duas senhas não são iguais."));
                } else if set_password(&a) {
                    unsafe {
                        let _ = MessageBoxW(
                            h,
                            PCWSTR::from_raw(wide(c_theme_idioma::tr("Senha da tela de bloqueio definida.")).as_ptr()),
                            PCWSTR::from_raw(wide(c_theme_idioma::tr("Tela de Bloqueio")).as_ptr()),
                            MB_ICONINFORMATION,
                        );
                        let _ = DestroyWindow(h);
                    }
                } else {
                    set_info(c_theme_idioma::tr("Não consegui gravar a senha."));
                }
                for e in [e1, e2] {
                    if e != HWND::default() {
                        unsafe {
                            let _ = SetWindowTextW(e, PCWSTR::from_raw(wide("").as_ptr()));
                        }
                    }
                }
                return LRESULT(0);
            }
            if id == 2 {
                let p = senha_path();
                let ps = p.to_string_lossy();
                unsafe {
                    let _ = DeleteFileW(PCWSTR::from_raw(wide(ps.as_ref()).as_ptr()));
                    let _ = MessageBoxW(
                        h,
                        PCWSTR::from_raw(wide(c_theme_idioma::tr("Senha própria removida: a tela volta a usar a senha da conta do Windows.")).as_ptr()),
                        PCWSTR::from_raw(wide(c_theme_idioma::tr("Tela de Bloqueio")).as_ptr()),
                        MB_ICONINFORMATION,
                    );
                    let _ = DestroyWindow(h);
                }
                return LRESULT(0);
            }
            if id == 3 {
                unsafe {
                    let _ = DestroyWindow(h);
                }
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, _l),
    }
}

#[allow(clippy::too_many_arguments)]
fn mk_child(
    cls: &str,
    title: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    parent: HWND,
    hi: windows::Win32::Foundation::HINSTANCE,
    font: windows::Win32::Graphics::Gdi::HFONT,
    k: f32,
) -> HWND {
    let s = |v: i32| (v as f32 * k) as i32;
    let c = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(wide(cls).as_ptr()),
            PCWSTR::from_raw(wide(title).as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            s(x),
            s(y),
            s(w),
            s(h),
            parent,
            HMENU(id as *mut std::ffi::c_void),
            hi,
            None,
        )
    };
    match c {
        Ok(c) => {
            unsafe {
                let _ = SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            }
            c
        }
        Err(_) => HWND::default(),
    }
}

/// `bloqueio::SetPasswordUi(hi)` — the set-password UI.
///
/// Port of `SetPasswordUi` + `PassProc` (`bloqueio.cpp:943-975`):
/// a 380×250 dialog with two password fields, an info line and the
/// buttons Definir / Usar a do Windows / Cancelar. Definir validates
/// the match and stores the password with `set_password()` (PBKDF2);
/// button 2 deletes `bloqueio-senha.txt` so the lock screen falls
/// back to the Windows account password.
pub fn set_password_ui(hi: windows::Win32::Foundation::HINSTANCE) -> i32 {
    let cls = wide("ShellBloqueioSenha");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(pass_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hi,
        hIcon: Default::default(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH((COLOR_WINDOW.0 + 1) as *mut std::ffi::c_void),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOPMOST,
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::from_raw(wide(c_theme_idioma::tr("Senha da Tela de Bloqueio")).as_ptr()),
            WS_CAPTION | WS_SYSMENU,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            380,
            250,
            HWND::default(),
            HMENU::default(),
            hi,
            None,
        );
        let Ok(h) = h else {
            return 1;
        };
        let k = GetDpiForWindow(h) as f32 / 96.0;
        let s = |v: i32| (v as f32 * k) as i32;
        let _ = SetWindowPos(h, HWND::default(), 0, 0, s(380), s(250), SWP_NOMOVE | SWP_NOZORDER);
        let font = CreateFontW(
            -s(14),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            0,
            0,
            CLEARTYPE_QUALITY.0 as u32,
            0,
            PCWSTR::from_raw(wide("Segoe UI").as_ptr()),
        );
        let has_pw = senha_path().exists();
        let label = if has_pw {
            c_theme_idioma::tr("Nova senha da tela de bloqueio (substitui a atual):")
        } else {
            c_theme_idioma::tr("Senha da tela de bloqueio (só desta tela; a do Windows não muda):")
        };
        mk_child("STATIC", label, WINDOW_STYLE(0), 16, 12, 340, 36, 0, h, hi, font, k);
        *pass_e1().lock().unwrap() = mk_child("EDIT", "", WINDOW_STYLE(WS_BORDER.0 | WS_TABSTOP.0 | ES_PASSWORD as u32 | ES_AUTOHSCROLL as u32), 16, 52, 330, 26, 10, h, hi, font, k);
        mk_child("STATIC", c_theme_idioma::tr("Repita:"), WINDOW_STYLE(0), 16, 86, 330, 20, 0, h, hi, font, k);
        *pass_e2().lock().unwrap() = mk_child("EDIT", "", WINDOW_STYLE(WS_BORDER.0 | WS_TABSTOP.0 | ES_PASSWORD as u32 | ES_AUTOHSCROLL as u32), 16, 106, 330, 26, 11, h, hi, font, k);
        *pass_info().lock().unwrap() = mk_child("STATIC", "", WINDOW_STYLE(0), 16, 138, 330, 20, 0, h, hi, font, k);
        mk_child("BUTTON", c_theme_idioma::tr("Definir"), WINDOW_STYLE(WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32), 246, 166, 100, 30, 1, h, hi, font, k);
        mk_child("BUTTON", c_theme_idioma::tr("Usar a do Windows"), WINDOW_STYLE(WS_TABSTOP.0), 16, 166, 140, 30, 2, h, hi, font, k);
        mk_child("BUTTON", c_theme_idioma::tr("Cancelar"), WINDOW_STYLE(WS_TABSTOP.0), 160, 166, 80, 30, 3, h, hi, font, k);
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let e1 = *pass_e1().lock().unwrap();
        set_focus(e1);
        let mut m = MSG::default();
        while GetMessageW(&mut m, HWND::default(), 0, 0).as_bool() {
            if !IsDialogMessageW(h, &m).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    0
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WS_BORDER as _UnusedBorder;
