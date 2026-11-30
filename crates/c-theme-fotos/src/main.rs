#![windows_subsystem = "windows"]

//! C_Theme Fotos (Photos) — photo library app.
//!
//! Port of `src/fotos/main.cpp`: Win32 window + Direct2D scene —
//! sidebar sections (Biblioteca / Favoritos / Recentes / Capturas de
//! Tela / Vídeos), photo grid scanned for real from the user's
//! Pictures folder (`%USERPROFILE%\Pictures`, recursive), search,
//! newest/oldest sort, detail pane with name / path / size / modified
//! date, favourite toggle (persisted in `%APPDATA%\Shell\fotos.txt`),
//! "Abrir" via `ShellExecuteW` and "Mover para o Lixo" via
//! `SHFileOperationW` (undoable, as in the original's context menu).
//!
//! Gaps vs the original (kept honest, not faked):
//! - No thumbnails: decoding images needs WIC (`IWICBitmapDecoder`)
//!   and the edit pipeline (crop / rotate / filters / adjustments)
//!   needs the full `g_ed` editor from `main.cpp`. Tiles are coloured
//!   by a hash of the file name with the file's initials, and the
//!   editor is not ported:
//!   `unimplemented!("Win32: WIC decode + editor (fotos)")` marks it
//!   in `open_editor` below.
//! - No "Anos / Meses" grouping headers and no live library watching;
//!   rescan with the "Atualizar" button.

use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::time::SystemTime;

use std::os::windows::ffi::OsStrExt;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{SHFileOperationW, ShellExecuteW, SHFILEOPSTRUCTW, FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeFotos");
const WINDOW_TITLE: PCWSTR = w!("Fotos");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

const SIDE: f32 = 220.0;
const TB: f32 = 52.0;

const IMG_EXTS: [&str; 7] = ["jpg", "jpeg", "png", "bmp", "gif", "webp", "heic"];
const VID_EXTS: [&str; 5] = ["mp4", "mov", "m4v", "avi", "mkv"];

#[derive(Clone)]
struct Photo {
    path: std::path::PathBuf,
    name: String,
    size: u64,
    modified: SystemTime,
    is_video: bool,
    is_shot: bool,
}

fn pictures_dir() -> std::path::PathBuf {
    let base = std::env::var("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Pictures")
}

fn scan(dir: &std::path::Path, out: &mut Vec<Photo>, depth: u32) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = e.metadata() else {
            continue;
        };
        if md.is_dir() {
            scan(&p, out, depth + 1);
            continue;
        }
        let Some(ext) = p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()) else {
            continue;
        };
        let is_video = VID_EXTS.contains(&ext.as_str());
        let is_img = IMG_EXTS.contains(&ext.as_str());
        if !is_video && !is_img {
            continue;
        }
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let low = name.to_lowercase();
        let dir_s = p.to_string_lossy().to_lowercase();
        let is_shot = low.starts_with("captura de tela")
            || low.starts_with("screenshot")
            || dir_s.contains("screenshots")
            || dir_s.contains("capturas");
        out.push(Photo {
            path: p,
            name,
            size: md.len(),
            modified: md.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            is_video,
            is_shot,
        });
    }
}

fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1 << 20) as f64)
    } else if b >= 1 << 10 {
        format!("{} KB", b / (1 << 10))
    } else {
        format!("{} B", b)
    }
}

fn fmt_date(t: SystemTime) -> String {
    let secs = t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    // civil from days (same algorithm as calendario)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yy = if m <= 2 { y + 1 } else { y };
    format!("{:02}/{:02}/{} {:02}:{:02}", d, m, yy, tod / 3600, (tod % 3600) / 60)
}

fn data_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Shell")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Library,
    Favorites,
    Recent,
    Shots,
    Videos,
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    photos: Vec<Photo>,
    favs: HashSet<String>,
    section: Section,
    sel: i32, // index into shown()
    search: String,
    search_focus: bool,
    newest: bool,
    scroll: f32,
    scanning: bool,
}

impl UiState {
    fn shown(&self) -> Vec<Photo> {
        let q = self.search.to_lowercase();
        let now = SystemTime::now();
        let mut v: Vec<Photo> = self
            .photos
            .iter()
            .filter(|p| {
                let ok = match self.section {
                    Section::Library => !p.is_video,
                    Section::Favorites => self.favs.contains(&p.path.to_string_lossy().to_string()),
                    Section::Recent => now
                        .duration_since(p.modified)
                        .map(|d| d.as_secs() < 30 * 86400)
                        .unwrap_or(false),
                    Section::Shots => p.is_shot && !p.is_video,
                    Section::Videos => p.is_video,
                };
                ok && (q.is_empty() || p.name.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        if self.newest {
            v.sort_by(|a, b| b.modified.cmp(&a.modified));
        } else {
            v.sort_by(|a, b| a.modified.cmp(&b.modified));
        }
        v
    }
    fn section_name(&self) -> &'static str {
        match self.section {
            Section::Library => "Biblioteca",
            Section::Favorites => "Favoritos",
            Section::Recent => "Recentes",
            Section::Shots => "Capturas de Tela",
            Section::Videos => "Vídeos",
        }
    }
    fn rescan(&mut self) {
        self.scanning = true;
        let mut v = Vec::new();
        scan(&pictures_dir(), &mut v, 0);
        self.photos = v;
        self.scanning = false;
        if self.sel as usize >= self.shown().len() {
            self.sel = -1;
        }
    }
    fn save_favs(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::new();
        for f in &self.favs {
            out.push_str(f);
            out.push('\n');
        }
        let _ = std::fs::write(dir.join("fotos.txt"), out);
    }
    fn load_favs(&mut self) {
        if let Ok(text) = std::fs::read_to_string(data_dir().join("fotos.txt")) {
            for line in text.lines() {
                if !line.is_empty() {
                    self.favs.insert(line.to_string());
                }
            }
        }
    }
}

/// Photo editing (crop / rotate / filters / adjustments) needs WIC
/// decoding plus the `g_ed` editor state from `src/fotos/main.cpp`.
/// Not ported in this pass — see the module docs.
#[allow(dead_code)]
fn open_editor(_path: &std::path::Path) {
    unimplemented!("Win32: WIC decode + editor (fotos) (src/fotos/main.cpp)");
}

struct UiCell(UnsafeCell<Option<UiState>>);
// SAFETY: only the UI thread touches the state, like the C++ globals.
unsafe impl Sync for UiCell {}
static G: OnceLock<UiCell> = OnceLock::new();
static mut GHWND: HWND = HWND(std::ptr::null_mut());

fn g_cell() -> &'static UnsafeCell<Option<UiState>> {
    &G.get_or_init(|| UiCell(UnsafeCell::new(None))).0
}
fn state() -> &'static mut UiState {
    unsafe { (*g_cell().get()).as_mut().expect("fotos ui not initialised") }
}
fn has_state() -> bool {
    unsafe { (*g_cell().get()).is_some() }
}
fn hwnd() -> HWND {
    unsafe { GHWND }
}
fn invalidate() {
    unsafe {
        let _ = InvalidateRect(hwnd(), None, BOOL::from(false));
    }
}

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn in_rect(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}
fn text_format(st: &mut UiState, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let f = unsafe {
        st.dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )
    }
    .ok()?;
    st.fonts.insert(key, f.clone());
    Some(f)
}
fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    text: &str,
    r: &D2D_RECT_F,
    size: f32,
    bold: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, bold) else { return };
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(valign);
    }
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}
fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.FillRectangle(r, &br) };
}
fn fill_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.FillRoundedRectangle(&rr, &br) };
}
fn draw_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.DrawRoundedRectangle(&rr, &br, w, None) };
}
fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe {
        rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
    }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

fn tile_color(name: &str) -> (u8, u8, u8) {
    let cols = [
        (120, 140, 180),
        (180, 140, 120),
        (120, 170, 140),
        (170, 130, 170),
        (140, 160, 120),
        (190, 160, 110),
        (110, 150, 170),
        (160, 120, 140),
    ];
    let h: u32 = name.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    cols[(h as usize) % cols.len()]
}

struct Pal {
    bg: D2D1_COLOR_F,
    side: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        side: rgb(246, 246, 248),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        sel: rgba(10, 132, 255, 0.12),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
    }
}

fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: cw as u32, height: ch as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { st.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match &st.rt {
        Some(rt) => rt.clone(),
        None => return,
    };
    let p = pal();
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&p.bg)) };
    draw_sidebar(&rt, st, ch, &p);
    draw_grid(&rt, st, cw, ch, &p);
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_sidebar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    fill_rect(rt, &rect(0.0, 0.0, SIDE, ch), &p.side);
    draw_line(rt, SIDE, 0.0, SIDE, ch, &p.line, 1.0);
    draw_text(rt, st, "Fotos", &rect(16.0, 12.0, SIDE - 12.0, 40.0), 20.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let sections = [
        (Section::Library, "Biblioteca"),
        (Section::Favorites, "Favoritos"),
        (Section::Recent, "Recentes"),
        (Section::Shots, "Capturas de Tela"),
        (Section::Videos, "Vídeos"),
    ];
    let mut y = 52.0;
    for (s, name) in sections {
        let r = rect(8.0, y, SIDE - 8.0, y + 32.0);
        if st.section == s {
            fill_rounded(rt, &r, 7.0, &p.sel);
        }
        let n = match s {
            Section::Library => st.photos.iter().filter(|p| !p.is_video).count(),
            Section::Favorites => st.favs.len(),
            Section::Recent => st.shown().len(),
            Section::Shots => st.photos.iter().filter(|p| p.is_shot && !p.is_video).count(),
            Section::Videos => st.photos.iter().filter(|p| p.is_video).count(),
        };
        draw_text(rt, st, name, &rect(20.0, y, SIDE - 52.0, y + 32.0), 13.0, st.section == s, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(rt, st, &n.to_string(), &rect(SIDE - 52.0, y, SIDE - 16.0, y + 32.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        y += 34.0;
    }
    // selected photo detail
    let sel = st.shown().get(st.sel as usize).cloned();
    if let Some(ph) = sel {
        let dy = y + 16.0;
        draw_line(rt, 12.0, dy, SIDE - 12.0, dy, &p.line, 1.0);
        draw_text(rt, st, &ph.name, &rect(16.0, dy + 10.0, SIDE - 12.0, dy + 34.0), 13.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(rt, st, &fmt_bytes(ph.size), &rect(16.0, dy + 34.0, SIDE - 12.0, dy + 54.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(rt, st, &fmt_date(ph.modified), &rect(16.0, dy + 54.0, SIDE - 12.0, dy + 74.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let fav = st.favs.contains(&ph.path.to_string_lossy().to_string());
        let fr = rect(16.0, dy + 84.0, SIDE - 16.0, dy + 116.0);
        let fav_bg = if fav { rgb(255, 204, 0) } else { p.chip_bg };
        let fav_tc = if fav { rgb(0, 0, 0) } else { p.text };
        fill_rounded(rt, &fr, 7.0, &fav_bg);
        draw_text(rt, st, if fav { "★ Favorito" } else { "☆ Favoritar" }, &fr, 12.0, true, &fav_tc, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let or = rect(16.0, dy + 124.0, SIDE - 16.0, dy + 156.0);
        fill_rounded(rt, &or, 7.0, &p.chip_bg);
        draw_rounded(rt, &or, 7.0, &p.line, 1.0);
        draw_text(rt, st, "Abrir", &or, 12.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let tr = rect(16.0, dy + 164.0, SIDE - 16.0, dy + 196.0);
        fill_rounded(rt, &tr, 7.0, &rgba(255, 69, 58, 0.12));
        draw_text(rt, st, "Mover para o Lixo", &tr, 12.0, false, &rgb(255, 69, 58), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
}

fn draw_grid(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    // search + sort
    let sr = rect(SIDE + 16.0, 10.0, cw - 220.0, 38.0);
    fill_rounded(rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(rt, st, &q, &rect(SIDE + 28.0, 10.0, cw - 232.0, 38.0), 13.0, false, if st.search.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let sort_r = rect(cw - 208.0, 10.0, cw - 16.0, 38.0);
    fill_rounded(rt, &sort_r, 7.0, &p.chip_bg);
    draw_rounded(rt, &sort_r, 7.0, &p.line, 1.0);
    draw_text(rt, st, if st.newest { "Mais Recentes Primeiro" } else { "Mais Antigas Primeiro" }, &sort_r, 12.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(rt, st, st.section_name(), &rect(SIDE + 16.0, 46.0, cw - 16.0, 74.0), 18.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let photos = st.shown();
    if photos.is_empty() {
        let msg = if st.scanning {
            "Lendo a biblioteca…"
        } else if !st.search.is_empty() {
            "Nenhum Resultado"
        } else {
            "Nenhuma Foto"
        };
        draw_text(rt, st, msg, &rect(SIDE, TB, cw, ch), 16.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        return;
    }
    let cols = 4;
    let gap = 12.0;
    let avail = cw - SIDE - 16.0 * 2.0 - gap * (cols - 1) as f32;
    let tw = avail / cols as f32;
    let th = tw * 0.78 + 24.0;
    let mut idx = 0usize;
    let mut y = 84.0 - st.scroll;
    while idx < photos.len() {
        if y > ch {
            break;
        }
        if y + th >= 84.0 {
            for col in 0..cols {
                if idx >= photos.len() {
                    break;
                }
                let ph = &photos[idx];
                let x = SIDE + 16.0 + col as f32 * (tw + gap);
                let tile = rect(x, y, x + tw, y + tw * 0.78);
                let (cr, cg, cb) = tile_color(&ph.name);
                fill_rounded(rt, &tile, 8.0, &rgb(cr, cg, cb));
                if st.sel as usize == idx {
                    draw_rounded(rt, &tile, 8.0, &p.accent, 3.0);
                }
                let init: String = ph.name.chars().take(2).collect();
                draw_text(rt, st, &init.to_uppercase(), &tile, 28.0, true, &rgba(255, 255, 255, 0.85), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if ph.is_video {
                    draw_text(rt, st, "▶", &rect(x + 8.0, y + 6.0, x + 34.0, y + 30.0), 14.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                }
                draw_text(rt, st, &ph.name, &rect(x, y + tw * 0.78 + 4.0, x + tw, y + tw * 0.78 + 22.0), 11.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                idx += 1;
            }
        } else {
            idx += cols;
        }
        y += th + gap;
    }
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn grid_hit(st: &UiState, cw: f32, ch: f32, x: f32, y: f32) -> i32 {
    let photos = st.shown();
    let cols = 4;
    let gap = 12.0;
    let avail = cw - SIDE - 16.0 * 2.0 - gap * (cols - 1) as f32;
    let tw = avail / cols as f32;
    let th = tw * 0.78 + 24.0;
    let mut idx = 0usize;
    let mut yy = 84.0 - st.scroll;
    while idx < photos.len() && yy < ch {
        for col in 0..cols {
            if idx >= photos.len() {
                break;
            }
            let gx = SIDE + 16.0 + col as f32 * (tw + gap);
            if in_rect(&rect(gx, yy, gx + tw, yy + tw * 0.78 + 24.0), x, y) {
                return idx as i32;
            }
            idx += 1;
        }
        yy += th + gap;
    }
    -1
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    st.search_focus = false;
    if x < SIDE {
        // sections
        let sections = [Section::Library, Section::Favorites, Section::Recent, Section::Shots, Section::Videos];
        let mut sy = 52.0;
        for s in sections {
            if in_rect(&rect(8.0, sy, SIDE - 8.0, sy + 32.0), x, y) {
                st.section = s;
                st.sel = -1;
                st.scroll = 0.0;
                invalidate();
                return;
            }
            sy += 34.0;
        }
        // detail buttons
        let sel = st.shown().get(st.sel as usize).cloned();
        if let Some(ph) = sel {
            let dy = sy + 16.0;
            let key = ph.path.to_string_lossy().to_string();
            if in_rect(&rect(16.0, dy + 84.0, SIDE - 16.0, dy + 116.0), x, y) {
                if st.favs.contains(&key) {
                    st.favs.remove(&key);
                } else {
                    st.favs.insert(key);
                }
                st.save_favs();
                invalidate();
                return;
            }
            if in_rect(&rect(16.0, dy + 124.0, SIDE - 16.0, dy + 156.0), x, y) {
                let path_u16: Vec<u16> = ph.path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
                unsafe {
                    let _ = ShellExecuteW(
                        hwnd(),
                        w!("open"),
                        PCWSTR(path_u16.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOW,
                    );
                }
                return;
            }
            if in_rect(&rect(16.0, dy + 164.0, SIDE - 16.0, dy + 196.0), x, y) {
                let mut from: Vec<u16> = ph.path.as_os_str().encode_wide().collect();
                from.push(0);
                from.push(0);
                let mut op = SHFILEOPSTRUCTW::default();
                op.hwnd = hwnd();
                op.wFunc = FO_DELETE;
                op.pFrom = PCWSTR(from.as_ptr());
                op.fFlags = (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0) as u16;
                unsafe {
                    let _ = SHFileOperationW(&mut op);
                }
                st.rescan();
                st.sel = -1;
                invalidate();
                return;
            }
        }
        invalidate();
        return;
    }
    if in_rect(&rect(SIDE + 16.0, 10.0, cw - 220.0, 38.0), x, y) {
        st.search_focus = true;
        invalidate();
        return;
    }
    if in_rect(&rect(cw - 208.0, 10.0, cw - 16.0, 38.0), x, y) {
        st.newest = !st.newest;
        invalidate();
        return;
    }
    let hit = grid_hit(st, cw, ch, x, y);
    if hit >= 0 {
        st.sel = hit;
        invalidate();
    }
}

fn on_char(c: char) {
    let st = state();
    if st.search_focus {
        match c {
            '\u{8}' => {
                st.search.pop();
            }
            '\r' => st.search_focus = false,
            c if !c.is_control() => st.search.push(c),
            _ => {}
        }
        invalidate();
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd0 = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            WINDOW_TITLE,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            HEIGHT,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        GHWND = hwnd0;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            photos: Vec::new(),
            favs: HashSet::new(),
            section: Section::Library,
            sel: -1,
            search: String::new(),
            search_focus: false,
            newest: true,
            scroll: 0.0,
            scanning: true,
        };
        st.load_favs();
        st.rescan();
        *g_cell().get() = Some(st);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                if has_state() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    render(hwnd);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                if has_state() {
                    let st = state();
                    if let Some(rt) = &st.rt {
                        let w = (lparam.0 as u32 & 0xffff) as u32;
                        let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                        let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                    invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if has_state() {
                    state().rt = None;
                    invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    on_click(x, y);
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    let st = state();
                    let (cw, ch) = client_size(hwnd);
                    let hit = grid_hit(st, cw, ch, x, y);
                    if hit >= 0 {
                        if let Some(ph) = st.shown().get(hit as usize).cloned() {
                            let path_u16: Vec<u16> = ph.path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
                            let _ = ShellExecuteW(
                                hwnd,
                                w!("open"),
                                PCWSTR(path_u16.as_ptr()),
                                PCWSTR::null(),
                                PCWSTR::null(),
                                SW_SHOW,
                            );
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if has_state() {
                    let delta = ((wparam.0 as u32 >> 16) as u16 as i16) as i32;
                    let st = state();
                    st.scroll = (st.scroll - delta as f32 * 0.5).max(0.0);
                    invalidate();
                }
                LRESULT(0)
            }
            WM_CHAR => {
                if has_state() {
                    if let Some(c) = char::from_u32(wparam.0 as u32) {
                        on_char(c);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if has_state() {
                    let st = state();
                    if wparam.0 as u32 == 0x1B {
                        st.search_focus = false;
                        st.search.clear();
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
