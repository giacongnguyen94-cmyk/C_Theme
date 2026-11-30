//! Port of `src/shell/som.cpp` (`som` namespace in `shell.h`).
//!
//! The volume HUD: the window scaffolding is real; volume changes use
//! the Core Audio API (`IAudioEndpointVolume`) for real.

use crate::Panel;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::RECT;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::core::Interface;

static SOM: OnceLock<Panel> = OnceLock::new();
static HUD_LIT: AtomicBool = AtomicBool::new(false);

fn som() -> &'static Panel {
    SOM.get_or_init(|| Panel::new("ShellSom"))
}

fn endpoint_volume() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(windows::Win32::Media::Audio::eRender, windows::Win32::Media::Audio::eConsole).ok()?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

/// `som::Create(hi)` — create the volume HUD window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    som().create("Som", 320, 90)
}

/// `som::Toggle(iconScreen)` — toggle the volume HUD near the icon.
pub fn toggle(icon_screen: RECT) {
    if som().is_open() {
        som().hide();
        HUD_LIT.store(false, Ordering::Relaxed);
        return;
    }
    if let Some(h) = som().hwnd() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                h,
                windows::Win32::UI::WindowsAndMessaging::HWND_TOPMOST,
                icon_screen.left - 140,
                icon_screen.top - 110,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE
                    | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
            );
        }
    }
    som().show();
    HUD_LIT.store(true, Ordering::Relaxed);
}

/// `som::IsOpen()` — whether the volume HUD is open.
pub fn is_open() -> bool {
    som().is_open()
}

/// `som::HudLit()` — whether the volume HUD is lit.
pub fn hud_lit() -> bool {
    HUD_LIT.load(Ordering::Relaxed)
}

/// `som::Key(vk, fine)` — a volume key press (fine = 1% steps).
pub fn key(vk: u32, fine: bool) {
    const VK_VOLUME_MUTE: u32 = 0xAD;
    const VK_VOLUME_DOWN: u32 = 0xAE;
    const VK_VOLUME_UP: u32 = 0xAF;
    let Some(vol) = endpoint_volume() else {
        return;
    };
    unsafe {
        match vk {
            VK_VOLUME_MUTE => {
                if let Ok(muted) = vol.GetMute() {
                    let _ = vol.SetMute(!muted.as_bool(), std::ptr::null());
                }
            }
            VK_VOLUME_DOWN | VK_VOLUME_UP => {
                let step = if fine { 0.01 } else { 0.02 };
                if let Ok(cur) = vol.GetMasterVolumeLevelScalar() {
                    let next = if vk == VK_VOLUME_UP { (cur + step).min(1.0) } else { (cur - step).max(0.0) };
                    let _ = vol.SetMasterVolumeLevelScalar(next, std::ptr::null());
                }
            }
            _ => {}
        }
    }
    som().show();
    HUD_LIT.store(true, Ordering::Relaxed);
}
