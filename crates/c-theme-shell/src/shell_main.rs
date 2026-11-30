//! Port of `src/shell/main.cpp` (`wWinMain` / `RodarNativo` / startup order).
//!
//! The full native run loop — menubar, dock, launchpad, mission control,
//! central, spotlight, alertas, sobre, seletor, som, instalados, indice,
//! revelar, ponteiro, genio, palco, widgets, notificacoes, ilha, notarapida,
//! progresso, cantos, jogo, leve, brilho, tray, mesa, menus, dialogs,
//! janelas, encaixe, memoria, pastas, limites, sombras, the low-level
//! keyboard hook thread and the `ShellMensagens` message window — is
//! orchestrated from `RodarNativo`. The per-subsystem pieces are ported in
//! their own modules; `rodar_nativo` itself is a stub in this pass because
//! the complete startup sequence (including the DWM/DirectComposition
//! surfaces of every panel) cannot be faithfully completed in one pass.
//! `rodar` below keeps the command-line modes (`--bloqueio-png`,
//! `--senha-bloqueio`, `--testar-bloqueio`, `--testar-boot`, `--depois-de`)
//! wired to the real handlers.

use crate::shell;
use windows::Win32::Foundation::{HINSTANCE, HWND};

/// Mirrors C++ `RodarNativo(HINSTANCE, dirBin, logPath)` — see module docs.
pub fn rodar_nativo() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    // Command-line modes handled before the shell starts (mirrors main.cpp).
    for (i, a) in args.iter().enumerate() {
        match a.as_str() {
            "--bloqueio-png" => {
                let _ = crate::bloqueio::render_png(&args.get(i + 1).map(|s| s.as_str()).unwrap_or(""));
                return 0;
            }
            "--senha-bloqueio" => return crate::bloqueio::set_password_ui(HINSTANCE::default()),
            "--testar-bloqueio" => return crate::bloqueio::preview(HINSTANCE::default()),
            "--testar-boot" => return crate::boot::preview(HINSTANCE::default()),
            "--depois-de" => {
                // `--depois-de <pid>`: wait for the given process, then start.
                if let Some(pid) = args.get(i + 1).and_then(|s| s.parse::<u32>().ok()) {
                    wait_for_process(pid);
                }
            }
            _ => {}
        }
    }
    // Helper modes (`--sair`, `--aplicar-cursor`, ...) are handled by the
    // ajudante and exit before the shell starts.
    if crate::ajudante::rodar(&args) {
        return 0;
    }
    shell::rodar_nativo()
}

fn wait_for_process(pid: u32) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, BOOL(0), pid) {
            let _ = WaitForSingleObject(h, u32::MAX);
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
    }
}

/// The message-window class name used by the shell (`ShellMensagens`).
pub const MENSAGENS_CLASS: &str = "ShellMensagens";

/// Message posted to the shell message window to run queued `NaInterface` closures.
pub const MSG_RUN_UI: u32 = 0x8000 + 0x50; // WM_APP + 0x50

/// Placeholder for the shell message window handle (created by `RodarNativo`).
pub static mut MSG_WND: HWND = HWND(std::ptr::null_mut());
