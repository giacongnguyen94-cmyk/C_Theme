//! Port of `src/shell/ajudante.cpp` (`AjudanteRodar`, declared in `main.cpp`).
//!
//! Helper CLI modes run by a second shell process:
//! `--sair` (quit the running shell), `--aplicar-cursor` (re-apply the
//! cursor scheme), `--avisar-icones` (broadcast icon changes),
//! `--desfazer-janelas` (restore windows the shell moved),
//! `--avisar-pasta <path>` (notify a folder change).
//! All five are ported for real.

use crate::{log_line, wide};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNE_UPDATEDIR, SHCNF_IDLIST, SHCNF_PATHW};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SendMessageTimeoutW, ShowWindow, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_RESTORE, WM_CLOSE, WM_SETTINGCHANGE,
};
use windows::core::PCWSTR;

/// `AjudanteRodar(args)` — handle a helper mode; returns `true` when one was
/// handled (the caller then exits without starting the shell).
pub fn rodar(args: &[String]) -> bool {
    for (i, a) in args.iter().enumerate() {
        match a.as_str() {
            "--sair" => {
                sair();
                return true;
            }
            "--aplicar-cursor" => {
                aplicar_cursor();
                return true;
            }
            "--avisar-icones" => {
                avisar_icones();
                return true;
            }
            "--desfazer-janelas" => {
                desfazer_janelas();
                return true;
            }
            "--avisar-pasta" => {
                if let Some(p) = args.get(i + 1) {
                    avisar_pasta(p);
                }
                return true;
            }
            _ => {}
        }
    }
    false
}

fn sair() {
    unsafe {
        let cls = wide(crate::shell_main::MENSAGENS_CLASS);
        let w = FindWindowW(PCWSTR::from_raw(cls.as_ptr()), PCWSTR::null()).unwrap_or_default();
        if w != HWND::default() {
            let _ = PostMessageW(w, WM_CLOSE, WPARAM(0), LPARAM(0));
            log_line("ajudante: --sair enviado");
        } else {
            log_line("ajudante: --sair (shell não está a correr)");
        }
    }
}

fn aplicar_cursor() {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_SETCURSORS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_SETCURSORS,
            0,
            None,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    log_line("ajudante: --aplicar-cursor");
}

fn avisar_icones() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        let env = wide("Environment");
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(env.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            2000,
            None,
        );
    }
    log_line("ajudante: --avisar-icones");
}

fn desfazer_janelas() {
    unsafe extern "system" fn cb(h: HWND, _l: LPARAM) -> BOOL {
        if IsWindowVisible(h).as_bool() && IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(0));
    }
    log_line("ajudante: --desfazer-janelas");
}

fn avisar_pasta(path: &str) {
    let w = wide(path);
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEDIR,
            SHCNF_PATHW,
            Some(w.as_ptr() as *const std::ffi::c_void),
            None,
        );
    }
    log_line(&format!("ajudante: --avisar-pasta {path}"));
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId as _unused;
