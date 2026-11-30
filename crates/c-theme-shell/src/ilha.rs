//! Port of `src/shell/ilha.cpp` (`ilha` namespace in `shell.h`).
//!
//! The Dynamic Island: a top-center pill that shows notifications,
//! volume, brightness, caps lock and privacy state. The show/hide
//! timing is real (4 s auto-hide); the Direct2D painting is stubbed.

use crate::Panel;
use crate::log_line;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;

static ILHA: OnceLock<Panel> = OnceLock::new();
static PRIVACIDADE: AtomicBool = AtomicBool::new(false);
static ULTIMA_MSG: OnceLock<Mutex<String>> = OnceLock::new();

fn ilha() -> &'static Panel {
    ILHA.get_or_init(|| Panel::new("ShellIlha"))
}

fn ultima_msg() -> &'static Mutex<String> {
    ULTIMA_MSG.get_or_init(|| Mutex::new(String::new()))
}

fn show_timed() {
    ilha().show();
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(4));
        ilha().hide();
    });
}

/// `ilha::Create(hi)` — create the island window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    ilha().create("Ilha", 420, 44)
}

/// `ilha::Reload()` — reload the island state.
pub fn reload() {
    log_line("ilha: recarregar");
}

/// `ilha::SetFullscreen(on)` — hide/show the island in fullscreen.
pub fn set_fullscreen(on: bool) {
    if on {
        ilha().hide();
    } else {
        ilha().show();
    }
}

/// `ilha::On()` — whether the island is enabled (setting `ilha`).
pub fn on() -> bool {
    crate::shell::setting("ilha", "1") != "0"
}

/// `ilha::Notificacao(title, body, icon)` — show a notification on the
/// island.
pub fn notificacao(title: &str, body: &str, _icon: &str) {
    *ultima_msg().lock().unwrap() = format!("{title} — {body}");
    log_line(&format!("ilha: notificação {title}"));
    show_timed();
}

/// `ilha::Volume(level, muted)` — show the volume HUD on the island.
pub fn volume(level: i32, muted: bool) {
    *ultima_msg().lock().unwrap() = if muted {
        "Volume: silenciado".to_string()
    } else {
        format!("Volume: {level}%")
    };
    show_timed();
}

/// `ilha::BotaoMouse(x, y)` — the mouse button was pressed at (x, y).
///
/// Port of `ilha::BotaoMouse` (`ilha.cpp`): posts `WM_IL_BOTAO`
/// (`WM_APP + 7`) to the island window — `wparam = 1` (button down),
/// `lparam` packing the coordinates. (The generic `Panel` window
/// procedure has no island-specific handler for it yet, so the
/// message is delivered but the island's interactive areas do not
/// react to it in this pass.)
pub fn botao_mouse(x: i32, y: i32) {
    const WM_IL_BOTAO: u32 = 0x8000 + 7;
    let Some(h) = ilha().hwnd() else { return };
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
            h,
            WM_IL_BOTAO,
            windows::Win32::Foundation::WPARAM(1),
            windows::Win32::Foundation::LPARAM(((y as u32) << 16 | (x as u32 & 0xFFFF)) as isize),
        );
    }
}

/// `ilha::Brilho(v)` — show the brightness HUD on the island.
pub fn brilho(v: i32) {
    *ultima_msg().lock().unwrap() = format!("Brilho: {v}%");
    show_timed();
}

/// `ilha::CapsLock(on)` — show the caps lock indicator on the island.
pub fn caps_lock(on: bool) {
    *ultima_msg().lock().unwrap() = if on { "Caps Lock ligado".to_string() } else { "Caps Lock desligado".to_string() };
    show_timed();
}

/// `ilha::PrivacidadeMudou()` — the mic/camera privacy state changed.
pub fn privacidade_mudou() {
    PRIVACIDADE.store(true, Ordering::Relaxed);
    log_line("ilha: privacidade mudou");
}

/// `ilha::Captura()` — show the screenshot HUD on the island.
pub fn captura() {
    *ultima_msg().lock().unwrap() = "Captura de ecrã".to_string();
    show_timed();
}

/// `ilha::Privacidade()` — whether the privacy indicator is shown.
pub fn privacidade() -> bool {
    PRIVACIDADE.load(Ordering::Relaxed)
}

/// `ilha::Hwnd()` — the island window handle (internal helper).
pub fn hwnd() -> HWND {
    ilha().hwnd().unwrap_or_default()
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
