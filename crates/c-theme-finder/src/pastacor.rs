//! Port of `src/finder/pastacor.cpp` (`pastacor` namespace in
//! `pastacor.h`).
//!
//! Folder colours: the map file, the HSL tint, the `.ico` writer
//! and the Direct2D drawing (`Draw`/`DrawInfo`/`DrawColor`) are
//! ported.

use crate::{appdata_shell, log_line, wide};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{GENERIC_READ, HWND};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    ID2D1Bitmap, ID2D1DeviceContext, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F as D2D1_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::core::{Interface, PCWSTR};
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
///
/// Exact port of `Tint` (`pastacor.cpp`): the pixels are
/// premultiplied, so each channel is divided by alpha first;
/// near-grey pixels (`S < 0.12`) are left alone; the target
/// saturation is scaled by the pixel's own saturation and the
/// lightness is nudged towards the target's lightness.
pub fn tint(bgra: &mut [u8], color: u32) {
    let (tr, tg, tb) = (
        (color & 0xFF) as f32 / 255.0,
        ((color >> 8) & 0xFF) as f32 / 255.0,
        ((color >> 16) & 0xFF) as f32 / 255.0,
    );
    let (th, ts, tl) = rgb_to_hsl(tr, tg, tb);
    let gray = ts < 0.05;
    let hue = |p: f32, q: f32, mut t: f32| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    for px in bgra.chunks_exact_mut(4) {
        let a = px[3] as f32 / 255.0;
        if a <= 0.0 {
            continue;
        }
        let (r, g, b) = (px[2] as f32 / 255.0 / a, px[1] as f32 / 255.0 / a, px[0] as f32 / 255.0 / a);
        let (h, s, l) = rgb_to_hsl(r, g, b);
        if s < 0.12 {
            continue;
        }
        let _ = h;
        let s2 = if gray { 0.04 } else { (ts * (0.6 + s * 0.5)).min(1.0) };
        let l2 = (l + (tl - 0.55) * 0.35).clamp(0.0, 1.0);
        let q = if l2 < 0.5 { l2 * (1.0 + s2) } else { l2 + s2 - l2 * s2 };
        let p = 2.0 * l2 - q;
        let (nr, ng, nb) = (hue(p, q, th + 1.0 / 3.0), hue(p, q, th), hue(p, q, th - 1.0 / 3.0));
        px[2] = (nr.clamp(0.0, 1.0) * a * 255.0).round() as u8;
        px[1] = (ng.clamp(0.0, 1.0) * a * 255.0).round() as u8;
        px[0] = (nb.clamp(0.0, 1.0) * a * 255.0).round() as u8;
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

/// `pastacor::Draw(dc, path, box, tahoe)` — draw a tinted folder.
///
/// Port of `Draw` (`pastacor.cpp`): looks the folder up in the
/// colour map and draws it via `draw_info`; returns `false` when
/// the folder has no colour entry.
pub fn draw(dc: &ID2D1DeviceContext, path: &str, bx: D2D1_RECT_F, tahoe: bool) -> bool {
    let mut info = Info::default();
    if !get(path, &mut info) {
        return false;
    }
    draw_info(dc, &info, bx, tahoe)
}

/// `pastacor::DrawInfo(dc, in, box, tahoe)` — draw a tinted folder
/// from an `Info`.
///
/// Port of `DrawInfo` (`pastacor.cpp`): the tinted `folder
/// default.png` bitmap is cached per device context (key
/// `t|<color>` / `s|<color>`), drawn with a 5% tahoe overscan, and
/// the emoji (when set and the box is at least 14 px) is drawn with
/// the colour emoji font in the `EmojiBox` area.
pub fn draw_info(dc: &ID2D1DeviceContext, info: &Info, bx: D2D1_RECT_F, tahoe: bool) -> bool {
    let bmp = tinted_bitmap(dc, info.color, tahoe);
    let Some(bmp) = bmp else {
        return false;
    };
    let s = bx.right - bx.left;
    let g = if tahoe { s * 0.05 } else { 0.0 };
    let dest = D2D1_RECT_F { left: bx.left - g, top: bx.top - g, right: bx.right + g, bottom: bx.bottom + g };
    unsafe {
        ID2D1RenderTarget::DrawBitmap(
            dc,
            &bmp,
            Some(&dest),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
    }
    if !info.emoji.is_empty() && s >= 14.0 {
        let sz = (s * 0.30).round() as i32;
        let sz = sz.max(6);
        if let Some(tf) = emoji_format(sz as f32) {
            let rt: &ID2D1RenderTarget = dc;
            if let Ok(br) = (unsafe { rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None) }) {
                let u: Vec<u16> = info.emoji.encode_utf16().collect();
                unsafe {
                    let _ = dc.DrawText(
                        &u,
                        &tf,
                        &emoji_box(bx),
                        &br,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }
    }
    true
}

/// `pastacor::DrawColor(dc, color, box, tahoe)` — draw a tinted folder
/// from a colour index.
///
/// Port of `DrawColor` (`pastacor.cpp`): returns `false` for an
/// out-of-range colour, otherwise draws via `draw_info`.
pub fn draw_color(dc: &ID2D1DeviceContext, color: i32, bx: D2D1_RECT_F, tahoe: bool) -> bool {
    if !(0..COUNT as i32).contains(&color) {
        return false;
    }
    draw_info(dc, &Info { color, emoji: String::new() }, bx, tahoe)
}

static BMPS: OnceLock<Mutex<HashMap<String, Option<ID2D1Bitmap>>>> = OnceLock::new();
static BMP_DC: OnceLock<Mutex<isize>> = OnceLock::new();

fn bmps() -> &'static Mutex<HashMap<String, Option<ID2D1Bitmap>>> {
    BMPS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bmp_dc() -> &'static Mutex<isize> {
    BMP_DC.get_or_init(|| Mutex::new(0))
}

/// `PackDir(tahoe)` — the icon pack directory (`pastacor.cpp`):
/// the exe's parent's parent + `icones\tahoe\` / `icones\sequoia\`.
fn pack_dir(tahoe: bool) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.parent()?;
    let mut p = dir.to_path_buf();
    p.push("icones");
    p.push(if tahoe { "tahoe" } else { "sequoia" });
    Some(p)
}

fn wic_factory() -> Option<IWICImagingFactory> {
    static WIC: OnceLock<crate::Shared<Option<IWICImagingFactory>>> = OnceLock::new();
    WIC.get_or_init(|| crate::Shared(unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() })).0.clone()
}

/// `LoadPng(file)` — WIC decode to 32bpp premultiplied BGRA pixels
/// (`pastacor.cpp:LoadPng`).
fn load_png(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let f = wic_factory()?;
    let w = wide(path.to_string_lossy().as_ref());
    unsafe {
        let dec = f
            .CreateDecoderFromFilename(PCWSTR::from_raw(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = f.CreateFormatConverter().ok()?;
        cv.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .ok()?;
        let (mut wpx, mut hpx) = (0u32, 0u32);
        cv.GetSize(&mut wpx, &mut hpx).ok()?;
        let mut px = vec![0u8; (wpx as usize) * (hpx as usize) * 4];
        cv.CopyPixels(std::ptr::null(), wpx * 4, &mut px).ok()?;
        Some((wpx, hpx, px))
    }
}

/// `TintedPixels(tahoe, color)` — the tinted `folder default.png`
/// pixels (`pastacor.cpp`).
fn tinted_pixels(tahoe: bool, color: i32) -> Option<(u32, u32, Vec<u8>)> {
    let mut p = pack_dir(tahoe)?;
    p.push("folder default.png");
    let (w, h, mut px) = load_png(&p)?;
    if (0..COUNT as i32).contains(&color) {
        tint(&mut px, COLORS[color as usize]);
    }
    Some((w, h, px))
}

/// The cached tinted folder bitmap for `color`, keyed `t|/s| + color`
/// and invalidated when the device context changes (`DrawInfo`).
fn tinted_bitmap(dc: &ID2D1DeviceContext, color: i32, tahoe: bool) -> Option<ID2D1Bitmap> {
    let key = format!("{}|{color}", if tahoe { "t" } else { "s" });
    let raw = dc.as_raw() as isize;
    {
        let mut cur = bmp_dc().lock().unwrap();
        if *cur != raw {
            bmps().lock().unwrap().clear();
            *cur = raw;
        }
    }
    let mut map = bmps().lock().unwrap();
    if let Some(b) = map.get(&key) {
        return b.clone();
    }
    let bmp = match tinted_pixels(tahoe, color) {
        Some((w, h, px)) => {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            unsafe {
                ID2D1RenderTarget::CreateBitmap(
                    dc,
                    D2D_SIZE_U { width: w, height: h },
                    Some(px.as_ptr() as *const std::ffi::c_void),
                    w * 4,
                    &props,
                )
                .ok()
            }
        }
        None => None,
    };
    map.insert(key, bmp.clone());
    bmp
}

/// `EmojiBox(box)` — the emoji layout rect (`pastacor.cpp:230-260`).
fn emoji_box(bx: D2D1_RECT_F) -> D2D1_RECT_F {
    let s = bx.right - bx.left;
    let cx = (bx.left + bx.right) / 2.0;
    let cy = bx.top + s * 0.56;
    let e = s * 0.40;
    D2D1_RECT_F { left: cx - e, top: cy - e / 2.0 - s * 0.05, right: cx + e, bottom: cy + e / 2.0 + s * 0.05 }
}

static EMOJI_FMTS: OnceLock<Mutex<HashMap<i32, IDWriteTextFormat>>> = OnceLock::new();

fn emoji_fmts() -> &'static Mutex<HashMap<i32, IDWriteTextFormat>> {
    EMOJI_FMTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `EmojiFormat(size)` — the centred `Segoe UI Emoji` format
/// (`pastacor.cpp:EmojiFormat`), cached per size.
fn emoji_format(size: f32) -> Option<IDWriteTextFormat> {
    let key = size as i32;
    let mut map = emoji_fmts().lock().unwrap();
    if let Some(tf) = map.get(&key) {
        return Some(tf.clone());
    }
    let dw = crate::gfx::dw().or_else(|| unsafe {
        DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED).ok()
    })?;
    let tf = unsafe {
        dw.CreateTextFormat(
            PCWSTR::from_raw(wide("Segoe UI Emoji").as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR::from_raw(wide("").as_ptr()),
        )
        .ok()?
    };
    unsafe {
        let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    map.insert(key, tf.clone());
    Some(tf)
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
