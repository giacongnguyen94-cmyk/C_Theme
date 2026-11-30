//! Port of `src/shell/launchpad.cpp` (`launchpad` namespace in
//! `shell.h`).
//!
//! The Launchpad grid: category classification is ported exactly from
//! the C++ keyword table; the window scaffolding is real; the icon
//! grid painting is Direct2D and stubbed.

use crate::Panel;
use crate::log_line;
use std::sync::{Mutex, OnceLock};

static LAUNCHPAD: OnceLock<Panel> = OnceLock::new();
static ESCONDIDOS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn launchpad() -> &'static Panel {
    LAUNCHPAD.get_or_init(|| Panel::new("ShellLaunchpad"))
}

fn escondidos() -> &'static Mutex<Vec<String>> {
    ESCONDIDOS.get_or_init(|| {
        let list = crate::shell::setting("launchpad_ocultos", "");
        Mutex::new(list.split(',').filter(|s| !s.is_empty()).map(|s| s.to_string()).collect())
    })
}

/// The nine Launchpad categories, in C++ order.
pub const CATEGORIAS: [&str; 9] = [
    "Todos",
    "Produtividade",
    "Criatividade",
    "Utilitários",
    "Desenvolvimento",
    "Entretenimento",
    "Social",
    "Jogos",
    "Outros",
];

/// `launchpad::Category(name)` — the category index for an app name
/// (case-insensitive substring match on `" " + name + " "`; default
/// is the last category, `Outros`).
pub fn category(name: &str) -> i32 {
    let n = format!(" {} ", name.to_lowercase());
    const KW: &[&[&str]] = &[
        &[],
        &["word", "excel", "powerpoint", "outlook", "notion", "notas", "calendar", "mail", "acrobat", "pdf", "todo", "zoom", "chrome", "edge", "firefox", "navegador"],
        &["photoshop", "blender", "gimp", "ableton", "fl studio", "audacity", "figma", "canva", "capcut", "cubase"],
        &["terminal", "powershell", "calculadora", "monitor", "ajustes", "7-zip", "finder", "notepad", "captura", "relógio", "defender", "onedrive", "vpn"],
        &["visual studio", "vs code", "git", "python", "node", "docker", "claude", "cursor", "unity", "unreal", "godot"],
        &["spotify", "netflix", "youtube", "vlc", "música", "twitch", "disney", "plex", "kindle", "podcast"],
        &["discord", "whatsapp", "telegram", "instagram", "facebook", "slack", "reddit"],
        &["steam", "epic games", "xbox", "game", "jogo", "minecraft", "roblox", "riot", "valorant", "fortnite"],
        &[],
    ];
    for (i, kws) in KW.iter().enumerate().skip(1) {
        if kws.iter().any(|k| n.contains(k)) {
            return i as i32;
        }
    }
    (CATEGORIAS.len() - 1) as i32
}

/// `launchpad::CategoryCount()` — the number of categories (9).
pub fn category_count() -> i32 {
    CATEGORIAS.len() as i32
}

/// `launchpad::CategoryName(i)` — the name of category `i`.
pub fn category_name(i: i32) -> &'static str {
    CATEGORIAS.get(i as usize).copied().unwrap_or("Outros")
}

/// `launchpad::Create(hi)` — create the Launchpad window.
pub fn create(_hi: windows::Win32::Foundation::HINSTANCE) -> bool {
    launchpad().create("Launchpad", 1200, 800)
}

/// `launchpad::Warm()` — preload the app icons.
pub fn warm() {
    crate::apps::refresh();
}

/// `launchpad::Toggle()` — toggle the Launchpad.
pub fn toggle() {
    launchpad().toggle();
}

/// `launchpad::IsOpen()` — whether the Launchpad is open.
pub fn is_open() -> bool {
    launchpad().is_open()
}

/// `launchpad::Rescan()` — re-scan the installed apps.
pub fn rescan() {
    crate::apps::refresh();
    if let Some(h) = launchpad().hwnd() {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(h, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

/// `launchpad::IconsChanged()` — the app icons changed.
pub fn icons_changed() {
    rescan();
}

/// `launchpad::Escondido(appId)` — whether the app is hidden in the
/// Launchpad (setting `launchpad_ocultos`, comma-separated ids).
pub fn escondido(app_id: &str) -> bool {
    escondidos().lock().unwrap().iter().any(|id| id == app_id)
}

/// `launchpad::AppDoSistema(appId)` — whether the app is a system app
/// (one of the C_Theme apps).
pub fn app_do_sistema(app_id: &str) -> bool {
    let exe = app_id.to_lowercase();
    const SYS: &[&str] = &[
        "c_themeshell.exe", "c_themefinder.exe", "c_themesetup.exe", "c_themeactivitymonitor.exe",
        "c_themeterminal.exe", "c_themecalculator.exe", "c_themenotes.exe", "c_themescreenshot.exe",
        "c_themepreview.exe", "c_themereminders.exe", "c_themecalendar.exe", "c_themetextedit.exe",
        "c_themeclock.exe", "c_themeweather.exe", "c_themecontacts.exe", "c_themephotos.exe",
        "c_themetimemachine.exe", "c_thememusic.exe", "c_themequicktime.exe", "c_themeforcequit.exe",
        "c_themetitlebars.exe",
    ];
    SYS.iter().any(|s| exe.contains(s))
}

/// `launchpad::Ocultar(appId, hide)` — hide/show an app in the
/// Launchpad.
pub fn ocultar(app_id: &str, hide: bool) {
    let mut list = escondidos().lock().unwrap();
    if hide {
        if !list.iter().any(|id| id == app_id) {
            list.push(app_id.to_string());
        }
    } else {
        list.retain(|id| id != app_id);
    }
    let joined = list.join(",");
    crate::shell::set_setting("launchpad_ocultos", &joined);
    log_line(&format!("launchpad: ocultar {app_id} = {hide}"));
}
