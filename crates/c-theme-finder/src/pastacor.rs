//! Port of `src/finder/pastacor.cpp` (`pastacor` namespace in
//! `pastacor.h`).
//!
//! Folder colours: the map file, the HSL tint and the `.ico` writer
//! are ported; the Direct2D drawing (`Draw`/`DrawInfo`/`DrawColor`)
//! is stubbed.

use crate::{appdata_shell, log_line};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
// In windows 0.58 the `D2D1_*` Common types live in
// `Direct2D::Common` (`D2D1_RECT_F` is `D2D_RECT_F` there).
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F as D2D1_RECT_F;
use windows::Win32::UI::Shell::{
    SHChangeNotify, SHGetSetFolderCustomSettings, FCS_FORCEWRITE, FCSM_ICONFILE, SHCNE_UPDATEITEM,
    SHCNF_PATHW, SHFOLDERCUSTOMSETTINGS,
};

/// `pastacor::COUNT` — the number of folder colours (9).
pub const COUNT: usize = 9;

/// `pastacor::colors` — the folder colours (COLORREF, 0x00BBGGRR).
pub const COLORS: [u32; COUNT] = [
    0x3A45FF, 0x0A9FFF, 0x0AD6FF, 0x58D130, 0xFFD264, 0xFF840A, 0xF25ABF, 0x5F37FF, 0x93938E,
];

/// `pastacor::names` — the colour names.
pub const NAMES: [&str; COUNT] = ["Vermelho", "Laranja", "Amarelo", "Verde", "Menta", "Azul", "Roxo", "Rosa", "Cinza"];

/// `pastacor::Info` — the colour + emoji for a folder.
pub struct Info {
    pub color: i32,
    pub emoji: String,
}

impl Default for Info {
    fn default() -> Self {
        Self { color: -1, emoji: String::new() }
    }
}

static MAP: OnceLock<Mutex<Vec<(String, Info)>>> = OnceLock::new();

fn map() -> &'static Mutex<Vec<(String, Info)>> {
    MAP.get_or_init(|| Mutex::new(load_map()))
}

fn map_path() -> std::path::PathBuf {
    let mut p = appdata_shell();
    p.push("pastas-cor.txt");
    p
}

fn load_map() -> Vec<(String, Info)> {
    let Ok(text) = std::fs::read_to_string(map_path()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let path = parts.next()?.to_string();
            let color: i32 = parts.next()?.parse().ok()?;
            let emoji = parts.next().unwrap_or("").to_string();
            Some((path, Info { color, emoji }))
        })
        .collect()
}

fn save_map(entries: &[(String, Info)]) {
    let mut p = appdata_shell();
    let _ = std::fs::create_dir_all(&p);
    p.push("pastas-cor.txt");
    let text: String = entries
        .iter()
        .map(|(path, info)| format!("{}\t{}\t{}\n", path, info.color, info.emoji))
        .collect();
    let _ = std::fs::write(p, text);
}

/// `pastacor::Get(path, out)` — the colour info for a folder.
pub fn get(path: &str, out: &mut Info) -> bool {
    let m = map().lock().unwrap();
    match m.iter().find(|(p, _)| p == path) {
        Some((_, info)) => {
            out.color = info.color;
            out.emoji = info.emoji.clone();
            true
        }
        None => false,
    }
}

/// `pastacor::Set(path, color, emoji, tahoe)` — set a folder colour
/// (and apply the tinted system icon).
pub fn set(path: &str, color: i32, emoji: &str, tahoe: bool) {
    {
        let mut m = map().lock().unwrap();
        m.retain(|(p, _)| p != path);
        m.push((path.to_string(), Info { color, emoji: emoji.to_string() }));
        save_map(&m);
    }
    apply_system_icon(path, color, tahoe);
}

/// `pastacor::Emojis()` — the 20 folder emojis.
pub fn emojis() -> Vec<&'static str> {
    vec![
        "⭐", "❤️", "🎵", "🎧", "🎬", "📷", "💼", "📚", "📝", "💻", "🎮", "🏠", "✈️", "💡", "🔒", "🎨",
        "💰", "🧾", "📦", "⚙️",
    ]
}

/// `pastacor::Tint(bgra, color)` — recolour BGRA pixels by HSL shift
/// towards `color` (COLORREF).
pub fn tint(bgra: &mut [u8], color: u32) {
    let (tr, tg, tb) = (
        (color & 0xFF) as f32 / 255.0,
        ((color >> 8) & 0xFF) as f32 / 255.0,
        ((color >> 16) & 0xFF) as f32 / 255.0,
    );
    let (th, _ts, _tl) = rgb_to_hsl(tr, tg, tb);
    for px in bgra.chunks_exact_mut(4) {
        let (r, g, b) = (px[2] as f32 / 255.0, px[1] as f32 / 255.0, px[0] as f32 / 255.0);
        let (h, s, l) = rgb_to_hsl(r, g, b);
        // Keep the pixel's saturation/lightness, take the target hue.
        let (nr, ng, nb) = hsl_to_rgb(th, s, l);
        let _ = h;
        px[2] = (nr * 255.0).round() as u8;
        px[1] = (ng * 255.0).round() as u8;
        px[0] = (nb * 255.0).round() as u8;
    }
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s == 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |t: f32| {
        let mut t = t;
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0))
}

/// `pastacor::WriteIco(path, png)` — write a 256×256 `.ico` file
/// containing a PNG (ICO header + PNG data).
pub fn write_ico(path: &str, png: &[u8]) -> bool {
    let mut ico = Vec::with_capacity(png.len() + 22);
    ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved, type 1, count 1
    ico.push(0); // width 256
    ico.push(0); // height 256
    ico.push(0); // colours
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
    ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // offset
    ico.extend_from_slice(png);
    match std::fs::write(path, ico) {
        Ok(()) => true,
        Err(e) => {
            log_line(&format!("pastacor: não foi possível escrever {path}: {e}"));
            false
        }
    }
}

/// `pastacor::ApplySystemIcon(path, color, tahoe)` — apply the tinted
/// folder icon via `SHGetSetFolderCustomSettings`.
pub fn apply_system_icon(path: &str, color: i32, tahoe: bool) {
    if color < 0 || color >= COUNT as i32 {
        return;
    }
    let _ = tahoe;
    let mut ico = appdata_shell();
    ico.push("icones");
    ico.push(format!("pasta-{color}.ico"));
    let ico_str = ico.to_string_lossy().into_owned();
    let path_w = crate::wide(path);
    let ico_w = crate::wide(&ico_str);
    // `SHFOLDERSETTINGS` does not exist in windows 0.58; the real
    // struct for `SHGetSetFolderCustomSettings` is
    // `SHFOLDERCUSTOMSETTINGS` (same fields used here).
    let mut settings = SHFOLDERCUSTOMSETTINGS {
        dwSize: std::mem::size_of::<SHFOLDERCUSTOMSETTINGS>() as u32,
        dwMask: FCSM_ICONFILE,
        pszIconFile: windows::core::PWSTR(ico_w.as_ptr() as *mut u16),
        cchIconFile: ico_w.len() as u32,
        iIconIndex: 0,
        ..Default::default()
    };
    unsafe {
        // Signature order in windows 0.58: (settings, path, flags).
        let _ = SHGetSetFolderCustomSettings(
            &mut settings,
            windows::core::PCWSTR(path_w.as_ptr()),
            FCS_FORCEWRITE,
        );
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(path_w.as_ptr() as *const core::ffi::c_void), None);
    }
}

/// `pastacor::Draw(dc, path, box, tahoe)` — draw a tinted folder
/// (stub: Direct2D).
pub fn draw(_dc: &ID2D1DeviceContext, _path: &str, _box: D2D1_RECT_F, _tahoe: bool) -> bool {
    unimplemented!("Direct2D: pastacor::Draw")
}

/// `pastacor::DrawInfo(dc, in, box, tahoe)` — draw a tinted folder
/// from an `Info` (stub: Direct2D).
pub fn draw_info(_dc: &ID2D1DeviceContext, _info: &Info, _box: D2D1_RECT_F, _tahoe: bool) -> bool {
    unimplemented!("Direct2D: pastacor::DrawInfo")
}

/// `pastacor::DrawColor(dc, color, box, tahoe)` — draw a tinted folder
/// from a colour index (stub: Direct2D).
pub fn draw_color(_dc: &ID2D1DeviceContext, _color: i32, _box: D2D1_RECT_F, _tahoe: bool) -> bool {
    unimplemented!("Direct2D: pastacor::DrawColor")
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
