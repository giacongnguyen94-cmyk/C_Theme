//! Port of `src/shell/sentinela.cpp` (`sentinela` namespace in `shell.h`).
//!
//! UI-thread watchdog: periodically pings the target window with
//! `SendMessageTimeoutW`; a hung window is logged. The stack walk
//! (`RtlLookupFunctionEntry` / `RtlVirtualUnwind`) is stubbed — it cannot be
//! completed faithfully in this pass. The watchdog loop itself is real.

use crate::log_line;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL,
};
use windows::Win32::Foundation::{LPARAM, WPARAM};

/// `sentinela::ultimaMsg` — last message seen on the watched thread.
pub static ULTIMA_MSG: AtomicU32 = AtomicU32::new(0);
/// `sentinela::ultimaJanela` — last window seen on the watched thread.
pub static ULTIMA_JANELA: AtomicIsize = AtomicIsize::new(0);

static RUNNING: OnceLock<AtomicBool> = OnceLock::new();

/// `sentinela::Start(alvo)` — start watching `alvo` (the UI window).
pub fn start(alvo: HWND) {
    let running = RUNNING.get_or_init(|| AtomicBool::new(false));
    if running.swap(true, Ordering::Relaxed) {
        return;
    }
    let alvo_raw = alvo.0 as isize;
    std::thread::spawn(move || {
        let alvo = HWND(alvo_raw as *mut std::ffi::c_void);
        let mut hung_streak = 0u32;
        loop {
            if !RUNNING.get().map(|r| r.load(Ordering::Relaxed)).unwrap_or(false) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            let r = unsafe {
                SendMessageTimeoutW(alvo, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, None)
            };
            if r.0 == 0 {
                hung_streak += 1;
                if hung_streak == 4 {
                    log_line(&format!(
                        "sentinela: janela {:p} sem resposta há 1 s (última msg {}, última janela {:#x})",
                        alvo.0 as *const (),
                        ULTIMA_MSG.load(Ordering::Relaxed),
                        ULTIMA_JANELA.load(Ordering::Relaxed)
                    ));
                    // Stack walk (RtlLookupFunctionEntry / RtlVirtualUnwind):
                    // stub — see module docs.
                    log_line("sentinela: pilha de chamadas não disponível nesta passagem");
                }
            } else {
                hung_streak = 0;
            }
        }
    });
}

/// Stop the watchdog (called by the shell shutdown path).
pub fn stop() {
    if let Some(r) = RUNNING.get() {
        r.store(false, Ordering::Relaxed);
    }
}
