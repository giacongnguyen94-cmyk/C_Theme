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
//! - No thumbnails: decoding images for the grid needs WIC
//!   (`IWICBitmapDecoder`) on a background thread; tiles are coloured
//!   by a hash of the file name with the file's initials.
//! - The photo editor IS ported (`open_editor` below): WIC decode
//!   with EXIF orientation, Direct2D preview, the original's four
//!   adjustments (Luz / Contraste / Saturação / Calor), its eight
//!   filters, 90° rotation, drag-to-crop, and save-as-JPEG-copy
//!   (`"<nome> (editada).jpg"`).
//! - No "Anos / Meses" grouping headers and no live library watching;
//!   rescan with the "Atualizar" button.

use std::cell::UnsafeCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::SystemTime;

use std::os::windows::ffi::OsStrExt;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, GENERIC_READ, GENERIC_WRITE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VT_UI2;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL};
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

/// Photo editor — port of the `g_ed` editor in `src/fotos/main.cpp`.
///
/// A separate modal Win32 window (its own message loop, like a dialog)
/// so the main library window needs no rewiring: WIC decodes the file
/// to 32bppPBGRA pixels (with the EXIF orientation tag 274 applied
/// through `IWICBitmapFlipRotator`, as in `LoadFull`), a downscaled
/// preview (long side ≤ 1600 px) is drawn with Direct2D, and the
/// original's edits are applied to the pixels: four sliders
/// (Luz / Contraste / Saturação / Calor, −1..1), eight filters
/// (Original / Vívido / Dramático / Quente / Frio / Mono / Prata /
/// Noir), 90° rotation, drag-to-crop, "Restaurar Original" (reload
/// from disk), and "Salvar Cópia" which crops + adjusts the
/// full-resolution pixels and encodes them back with the WIC JPEG
/// encoder as `"<nome> (editada).jpg"`. Esc closes, Ctrl+S saves.
/// Returns `true` when a copy was saved (so the caller can rescan
/// the library). Non-image files are ignored, exactly like the
/// original's `EditOpen`.
const ED_CLASS: PCWSTR = w!("CThemeFotosEditor");
const ED_PANEL: f32 = 270.0;
const ED_FILTERS: [&str; 8] = ["Original", "Vívido", "Dramático", "Quente", "Frio", "Mono", "Prata", "Noir"];
const ED_SLIDER_NAMES: [&str; 4] = ["Luz", "Contraste", "Saturação", "Calor"];

#[derive(Clone, Copy, PartialEq)]
enum EdKind {
    Slider(usize),
    Filter(usize),
    Rotate,
    Crop,
    Reset,
    Cancel,
    Save,
}

#[derive(Clone, Copy)]
struct EdHit {
    kind: EdKind,
    r: D2D_RECT_F,
}

struct Editor {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    wic: IWICImagingFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    path: std::path::PathBuf,
    full: Vec<u8>,
    fw: u32,
    fh: u32,
    prev: Vec<u8>,
    pw: u32,
    ph: u32,
    bmp: Option<ID2D1Bitmap>,
    light: f32,
    contrast: f32,
    sat: f32,
    warm: f32,
    filter: usize,
    crop_mode: bool,
    cropping: bool,
    c0: (f32, f32),
    c1: (f32, f32),
    crop: Option<D2D_RECT_F>, // normalised (0..1) rect in preview/full pixels
    drag: i32,                // slider index being dragged, or -1
    img_rect: D2D_RECT_F,
    hits: Vec<EdHit>,
    saved: bool,
}

struct EdCell(UnsafeCell<Option<Editor>>);
// SAFETY: only the UI thread touches the editor state, like `G` above.
// `IWICImagingFactory` (an `IUnknown` wrapper) is neither `Send` nor
// `Sync` on its own, so both are asserted here, as the main window
// does for its own statics.
unsafe impl Sync for EdCell {}
unsafe impl Send for EdCell {}
static ED_G: OnceLock<EdCell> = OnceLock::new();
static mut ED_HWND: HWND = HWND(std::ptr::null_mut());

fn ed_cell() -> &'static UnsafeCell<Option<Editor>> {
    &ED_G.get_or_init(|| EdCell(UnsafeCell::new(None))).0
}
fn ed_state() -> &'static mut Editor {
    unsafe { (*ed_cell().get()).as_mut().expect("fotos editor not initialised") }
}
fn ed_has() -> bool {
    unsafe { (*ed_cell().get()).is_some() }
}
fn ed_hwnd() -> HWND {
    unsafe { ED_HWND }
}
fn ed_invalidate() {
    unsafe {
        let _ = InvalidateRect(ed_hwnd(), None, BOOL::from(false));
    }
}

fn w16z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// WIC decode to 32bppPBGRA pixels, applying the EXIF orientation
/// (tag 274) via `IWICBitmapFlipRotator`, like `LoadFull` in the C++.
fn ed_load_full(wic: &IWICImagingFactory, path: &std::path::Path) -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        let pw = w16z(&path.to_string_lossy());
        let dec = wic
            .CreateDecoderFromFilename(PCWSTR(pw.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let mut orient: u16 = 1;
        if let Ok(qr) = frame.GetMetadataQueryReader() {
            for name in [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")] {
                let mut pv: windows::core::PROPVARIANT = std::mem::zeroed();
                if qr.GetMetadataByName(name, &mut pv).is_ok() {
                    if pv.as_raw().Anonymous.Anonymous.vt == VT_UI2.0 {
                        orient = pv.as_raw().Anonymous.Anonymous.Anonymous.uiVal;
                    }
                    let _ = PropVariantClear(&mut pv as *mut _);
                    break;
                }
            }
        }
        let transform = match orient {
            3 => WICBitmapTransformRotate180,
            6 => WICBitmapTransformRotate90,
            8 => WICBitmapTransformRotate270,
            _ => WICBitmapTransformRotate0,
        };
        let cv = wic.CreateFormatConverter().ok()?;
        if transform != WICBitmapTransformRotate0 {
            let rot = wic.CreateBitmapFlipRotator().ok()?;
            rot.Initialize(&frame, transform).ok()?;
            cv.Initialize(&rot, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
                .ok()?;
        } else {
            cv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
                .ok()?;
        }
        let mut w = 0u32;
        let mut h = 0u32;
        cv.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((px, w, h))
    }
}

/// Nearest-neighbour downscale so the preview's long side is ≤ 1600 px
/// (`MakePreview` in the C++).
fn ed_make_preview(ed: &mut Editor) {
    let k = (1600.0f32 / ed.fw.max(ed.fh) as f32).min(1.0);
    ed.pw = ((ed.fw as f32 * k) as u32).max(1);
    ed.ph = ((ed.fh as f32 * k) as u32).max(1);
    ed.prev = vec![0u8; (ed.pw as usize) * (ed.ph as usize) * 4];
    for y in 0..ed.ph {
        let sy = ((y as f32 / k) as u32).min(ed.fh - 1);
        for x in 0..ed.pw {
            let sx = ((x as f32 / k) as u32).min(ed.fw - 1);
            let s = (sy as usize * ed.fw as usize + sx as usize) * 4;
            let d = (y as usize * ed.pw as usize + x as usize) * 4;
            ed.prev[d..d + 4].copy_from_slice(&ed.full[s..s + 4]);
        }
    }
}

/// Slider values with the active filter's offsets applied (`Params`).
fn ed_params(ed: &Editor) -> (f32, f32, f32, f32) {
    let (mut e, mut c, mut s, mut w) = (ed.light, ed.contrast, ed.sat, ed.warm);
    match ed.filter {
        1 => {
            s += 0.35;
            c += 0.15;
        }
        2 => {
            c += 0.4;
            e -= 0.1;
            s -= 0.1;
        }
        3 => w += 0.6,
        4 => w -= 0.6,
        5 => s = -1.0,
        6 => {
            s = -1.0;
            c += 0.2;
            e += 0.05;
        }
        7 => {
            s = -1.0;
            c += 0.6;
            e -= 0.15;
        }
        _ => {}
    }
    (e, c, s, w)
}

/// Per-pixel adjustment on BGRA bytes (`Adjust` in the C++): exposure
/// `2^light`, contrast around mid-grey, saturation around luma, then a
/// warm shift (red up, blue down). Alpha is forced opaque.
fn ed_adjust(px: &mut [u8], light: f32, contrast: f32, sat: f32, warm: f32) {
    let ex = 2.0f32.powf(light);
    let ck = 1.0 + contrast.clamp(-0.6, 1.2);
    let sk = 1.0 + sat.clamp(-1.0, 1.0);
    let mut lut = [0u8; 256];
    for i in 0..256 {
        let mut v = i as f32 / 255.0 * ex;
        v = (v - 0.5) * ck + 0.5;
        lut[i] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    for p in px.chunks_exact_mut(4) {
        let b = lut[p[0] as usize] as f32 / 255.0;
        let g = lut[p[1] as usize] as f32 / 255.0;
        let r = lut[p[2] as usize] as f32 / 255.0;
        let l = 0.299 * r + 0.587 * g + 0.114 * b;
        let mut r2 = l + (r - l) * sk;
        let g2 = l + (g - l) * sk;
        let mut b2 = l + (b - l) * sk;
        r2 += warm * 0.08;
        b2 -= warm * 0.08;
        p[0] = (b2.clamp(0.0, 1.0) * 255.0).round() as u8;
        p[1] = (g2.clamp(0.0, 1.0) * 255.0).round() as u8;
        p[2] = (r2.clamp(0.0, 1.0) * 255.0).round() as u8;
        p[3] = 255;
    }
}

/// 90° rotation of BGRA pixels, same index mapping as `Rot90` in the C++.
fn ed_rot90(px: &mut Vec<u8>, w: &mut u32, h: &mut u32) {
    let (ow, oh) = (*w, *h);
    let mut o = vec![0u8; px.len()];
    for y in 0..oh {
        for x in 0..ow {
            let s = ((y * ow + x) as usize) * 4;
            let d = (((ow - 1 - x) * oh + y) as usize) * 4;
            o[d..d + 4].copy_from_slice(&px[s..s + 4]);
        }
    }
    *px = o;
    *w = oh;
    *h = ow;
}

/// Rebuild the preview bitmap from the (adjusted) preview pixels.
fn ed_refresh(ed: &mut Editor) {
    ed.bmp = None;
    let Some(rt) = ed.rt.clone() else { return };
    let mut p = ed.prev.clone();
    let (e, c, s, w) = ed_params(ed);
    ed_adjust(&mut p, e, c, s, w);
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    ed.bmp = unsafe {
        rt.CreateBitmap(
            D2D_SIZE_U { width: ed.pw, height: ed.ph },
            Some(p.as_ptr() as *const c_void),
            ed.pw * 4,
            &props,
        )
    }
    .ok();
    ed_invalidate();
}

/// Reload the file from disk and reset every edit (`Restaurar Original`
/// re-opens the file in the C++).
fn ed_reload(ed: &mut Editor) -> bool {
    let wic = ed.wic.clone();
    let Some((full, fw, fh)) = ed_load_full(&wic, &ed.path) else {
        return false;
    };
    ed.full = full;
    ed.fw = fw;
    ed.fh = fh;
    ed.light = 0.0;
    ed.contrast = 0.0;
    ed.sat = 0.0;
    ed.warm = 0.0;
    ed.filter = 0;
    ed.crop = None;
    ed.crop_mode = false;
    ed.cropping = false;
    ed.drag = -1;
    ed_make_preview(ed);
    ed_refresh(ed);
    true
}

/// Encode BGRA pixels as JPEG with the WIC encoder (24bppBGR frame).
fn ed_save_jpeg(wic: &IWICImagingFactory, out: &str, px: &[u8], w: u32, h: u32) -> bool {
    unsafe {
        let wb = match wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, px) {
            Ok(b) => b,
            Err(_) => return false,
        };
        let stream = match wic.CreateStream() {
            Ok(s) => s,
            Err(_) => return false,
        };
        let ow = w16z(out);
        if stream.InitializeFromFilename(PCWSTR(ow.as_ptr()), GENERIC_WRITE.0).is_err() {
            return false;
        }
        let enc = match wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()) {
            Ok(e) => e,
            Err(_) => return false,
        };
        if enc.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return false;
        }
        let mut fe_opt: Option<IWICBitmapFrameEncode> = None;
        if enc.CreateNewFrame(&mut fe_opt, std::ptr::null_mut()).is_err() {
            return false;
        }
        let fe = match fe_opt {
            Some(f) => f,
            None => return false,
        };
        if fe.Initialize(None).is_err() {
            return false;
        }
        if fe.SetSize(w, h).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        if fe.SetPixelFormat(&mut fmt).is_err() {
            return false;
        }
        let cv = match wic.CreateFormatConverter() {
            Ok(c) => c,
            Err(_) => return false,
        };
        if cv
            .Initialize(&wb, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .is_err()
        {
            return false;
        }
        if fe.WriteSource(&cv, std::ptr::null()).is_err() {
            return false;
        }
        fe.Commit().is_ok() && enc.Commit().is_ok()
    }
}

/// Crop + adjust the full-resolution pixels and save a JPEG copy next
/// to the original (`EditSave` in the C++). Returns `true` on success.
fn ed_save(ed: &mut Editor) -> bool {
    let mut px = ed.full.clone();
    let (mut w, mut h) = (ed.fw, ed.fh);
    if let Some(c) = ed.crop {
        let x0 = ((c.left * w as f32) as u32).min(w);
        let y0 = ((c.top * h as f32) as u32).min(h);
        let x1 = ((c.right * w as f32) as u32).min(w).max(x0 + 1);
        let y1 = ((c.bottom * h as f32) as u32).min(h).max(y0 + 1);
        let cw = x1 - x0;
        let ch = y1 - y0;
        let mut o = vec![0u8; (cw as usize) * (ch as usize) * 4];
        for y in 0..ch {
            let s = (((y0 + y) * w + x0) as usize) * 4;
            let d = ((y * cw) as usize) * 4;
            o[d..d + (cw as usize) * 4].copy_from_slice(&px[s..s + (cw as usize) * 4]);
        }
        px = o;
        w = cw;
        h = ch;
    }
    let (e, c, s, wm) = ed_params(ed);
    ed_adjust(&mut px, e, c, s, wm);
    let stem = ed.path.with_extension("");
    let stem_s = stem.to_string_lossy().to_string();
    let mut out_s = format!("{} (editada).jpg", stem_s);
    for k in 2..100 {
        if !std::path::Path::new(&out_s).exists() {
            break;
        }
        out_s = format!("{} (editada) {}.jpg", stem_s, k);
    }
    let ok = ed_save_jpeg(&ed.wic.clone(), &out_s, &px, w, h);
    if !ok {
        unsafe {
            let _ = MessageBoxW(ed_hwnd(), w!("Não foi possível salvar a foto."), w!("Fotos"), MB_OK | MB_ICONERROR);
        }
        return false;
    }
    ed.saved = true;
    true
}

fn ed_text_format(ed: &mut Editor, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold);
    if let Some(f) = ed.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let f = unsafe {
        ed.dw.CreateTextFormat(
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
    ed.fonts.insert(key, f.clone());
    Some(f)
}

fn ed_draw_text(
    rt: &ID2D1HwndRenderTarget,
    ed: &mut Editor,
    text: &str,
    r: &D2D_RECT_F,
    size: f32,
    bold: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = ed_text_format(ed, size, bold) else { return };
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

fn ed_draw_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.DrawRectangle(r, &br, w, None) };
}

fn ed_circle(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rad: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let el = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rad, radiusY: rad };
    unsafe { rt.FillEllipse(&el, &br) };
}

fn ed_render(hwnd: HWND) {
    let ed = ed_state();
    let (cw, ch) = client_size(hwnd);
    if ed.rt.is_none() {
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
        match unsafe { ed.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                ed.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match ed.rt.clone() {
        Some(rt) => rt,
        None => return,
    };
    if ed.bmp.is_none() {
        ed_refresh(ed);
    }
    let bmp = ed.bmp.clone();
    ed.hits.clear();
    let text_c = rgb(245, 245, 247);
    let gray = rgb(152, 152, 157);
    let yellow = rgb(255, 204, 0);
    let black = rgb(0, 0, 0);
    let btn = rgb(58, 58, 60);
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&rgb(18, 18, 18))) };
    // Image area (mirrors PaintEditor: 20px margin, panel on the right).
    let aw = cw - ED_PANEL - 40.0;
    let ah = ch - 90.0;
    if let Some(bmp) = &bmp {
        if ed.pw > 0 && ed.ph > 0 && aw > 0.0 && ah > 0.0 {
            let k = (aw / ed.pw as f32).min(ah / ed.ph as f32);
            let w = ed.pw as f32 * k;
            let h = ed.ph as f32 * k;
            let x = 20.0 + (aw - w) / 2.0;
            let y = 60.0 + (ah - h) / 2.0;
            let img_rect = rect(x, y, x + w, y + h);
            unsafe {
                rt.DrawBitmap(bmp, Some(&img_rect), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            ed.img_rect = img_rect;
            // Crop overlay: dim outside the rect, yellow frame.
            let crop_scr = if ed.cropping {
                Some(rect(
                    ed.c0.0.min(ed.c1.0),
                    ed.c0.1.min(ed.c1.1),
                    ed.c0.0.max(ed.c1.0),
                    ed.c0.1.max(ed.c1.1),
                ))
            } else {
                ed.crop.map(|c| {
                    rect(
                        img_rect.left + c.left * (img_rect.right - img_rect.left),
                        img_rect.top + c.top * (img_rect.bottom - img_rect.top),
                        img_rect.left + c.right * (img_rect.right - img_rect.left),
                        img_rect.top + c.bottom * (img_rect.bottom - img_rect.top),
                    )
                })
            };
            if let Some(c) = crop_scr {
                let dim = rgba(0, 0, 0, 0.55);
                fill_rect(&rt, &rect(img_rect.left, img_rect.top, img_rect.right, c.top), &dim);
                fill_rect(&rt, &rect(img_rect.left, c.bottom, img_rect.right, img_rect.bottom), &dim);
                fill_rect(&rt, &rect(img_rect.left, c.top, c.left, c.bottom), &dim);
                fill_rect(&rt, &rect(c.right, c.top, img_rect.right, c.bottom), &dim);
                ed_draw_rect(&rt, &c, &yellow, 2.0);
            }
        }
    }
    // Top bar.
    let cancel = rect(20.0, 14.0, 120.0, 42.0);
    fill_rounded(&rt, &cancel, 7.0, &btn);
    ed_draw_text(&rt, ed, "Cancelar", &cancel, 13.0, false, &text_c, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    ed.hits.push(EdHit { kind: EdKind::Cancel, r: cancel });
    let save = rect(cw - 160.0, 14.0, cw - 20.0, 42.0);
    fill_rounded(&rt, &save, 7.0, &yellow);
    ed_draw_text(&rt, ed, "Salvar Cópia", &save, 13.0, true, &black, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    ed.hits.push(EdHit { kind: EdKind::Save, r: save });
    let fname = ed
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    ed_draw_text(
        &rt,
        ed,
        &fname,
        &rect(140.0, 14.0, cw - 180.0, 42.0),
        12.0,
        false,
        &gray,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    // Right panel.
    let px = cw - ED_PANEL;
    let mut y = 60.0;
    ed_draw_text(&rt, ed, "Ajustar", &rect(px, y, cw - 20.0, y + 24.0), 17.0, true, &text_c, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    y += 34.0;
    let vals = [ed.light, ed.contrast, ed.sat, ed.warm];
    for i in 0..4 {
        ed_draw_text(&rt, ed, ED_SLIDER_NAMES[i], &rect(px, y, cw - 20.0, y + 20.0), 13.0, false, &text_c, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let tr = rect(px, y + 26.0, cw - 30.0, y + 30.0);
        fill_rounded(&rt, &tr, 2.0, &rgb(72, 72, 74));
        let mid = (tr.left + tr.right) / 2.0;
        let kx = mid + vals[i] * (tr.right - tr.left) / 2.0;
        fill_rect(&rt, &rect(mid.min(kx), tr.top, mid.max(kx), tr.bottom), &yellow);
        ed_circle(&rt, kx, (tr.top + tr.bottom) / 2.0, 7.0, &rgb(255, 255, 255));
        ed.hits.push(EdHit { kind: EdKind::Slider(i), r: rect(tr.left - 8.0, tr.top - 12.0, tr.right + 8.0, tr.bottom + 12.0) });
        y += 50.0;
    }
    y += 6.0;
    ed_draw_text(&rt, ed, "Filtros", &rect(px, y, cw - 20.0, y + 24.0), 17.0, true, &text_c, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    y += 32.0;
    for i in 0..8 {
        let r = rect(px + (i % 2) as f32 * 120.0, y + (i / 2) as f32 * 36.0, px + (i % 2) as f32 * 120.0 + 112.0, y + (i / 2) as f32 * 36.0 + 30.0);
        let on = ed.filter == i;
        fill_rounded(&rt, &r, 7.0, if on { &yellow } else { &btn });
        ed_draw_text(
            &rt,
            ed,
            ED_FILTERS[i],
            &r,
            13.0,
            false,
            if on { &black } else { &text_c },
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
        ed.hits.push(EdHit { kind: EdKind::Filter(i), r });
    }
    y += 4.0 * 36.0 + 14.0;
    let rot = rect(px, y, px + 112.0, y + 32.0);
    fill_rounded(&rt, &rot, 7.0, &btn);
    ed_draw_text(&rt, ed, "Girar", &rot, 13.0, false, &text_c, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    ed.hits.push(EdHit { kind: EdKind::Rotate, r: rot });
    let crop_b = rect(px + 120.0, y, px + 232.0, y + 32.0);
    let crop_on = ed.crop_mode;
    fill_rounded(&rt, &crop_b, 7.0, if crop_on { &yellow } else { &btn });
    ed_draw_text(
        &rt,
        ed,
        "Recortar",
        &crop_b,
        13.0,
        false,
        if crop_on { &black } else { &text_c },
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    );
    ed.hits.push(EdHit { kind: EdKind::Crop, r: crop_b });
    let reset = rect(px, y + 40.0, px + 232.0, y + 72.0);
    fill_rounded(&rt, &reset, 7.0, &btn);
    ed_draw_text(&rt, ed, "Restaurar Original", &reset, 13.0, false, &text_c, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    ed.hits.push(EdHit { kind: EdKind::Reset, r: reset });
    if ed.crop_mode {
        ed_draw_text(
            &rt,
            ed,
            "Arraste sobre a foto para escolher o recorte.",
            &rect(px, y + 80.0, cw - 10.0, y + 100.0),
            12.0,
            false,
            &gray,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        );
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn ed_slider_to(ed: &mut Editor, i: usize, x: f32) {
    let Some(h) = ed.hits.iter().find(|h| h.kind == EdKind::Slider(i)) else {
        return;
    };
    let l = h.r.left + 8.0;
    let r = h.r.right - 8.0;
    if r <= l {
        return;
    }
    let mut v = ((x - l) / (r - l)) * 2.0 - 1.0;
    v = v.clamp(-1.0, 1.0);
    if v.abs() < 0.04 {
        v = 0.0;
    }
    match i {
        0 => ed.light = v,
        1 => ed.contrast = v,
        2 => ed.sat = v,
        _ => ed.warm = v,
    }
    ed_refresh(ed);
}

fn ed_mouse(m: u32, x: f32, y: f32) {
    let ed = ed_state();
    if m == WM_LBUTTONDOWN {
        let mut hit: Option<EdKind> = None;
        for h in &ed.hits {
            if in_rect(&h.r, x, y) {
                hit = Some(h.kind);
                break;
            }
        }
        if let Some(kind) = hit {
            match kind {
                EdKind::Slider(i) => {
                    ed.drag = i as i32;
                    unsafe {
                        let _ = SetCapture(ed_hwnd());
                    }
                    ed_slider_to(ed, i, x);
                }
                EdKind::Filter(i) => {
                    ed.filter = i;
                    ed_refresh(ed);
                }
                EdKind::Rotate => {
                    ed_rot90(&mut ed.full, &mut ed.fw, &mut ed.fh);
                    ed_rot90(&mut ed.prev, &mut ed.pw, &mut ed.ph);
                    ed.crop = None;
                    ed_refresh(ed);
                }
                EdKind::Crop => {
                    ed.crop_mode = !ed.crop_mode;
                    ed_invalidate();
                }
                EdKind::Reset => {
                    if ed_reload(ed) {
                        ed_invalidate();
                    }
                }
                EdKind::Cancel => unsafe {
                    let _ = DestroyWindow(ed_hwnd());
                },
                EdKind::Save => {
                    if ed_save(ed) {
                        unsafe {
                            let _ = DestroyWindow(ed_hwnd());
                        }
                    }
                }
            }
            return;
        }
        if ed.crop_mode && in_rect(&ed.img_rect, x, y) {
            ed.cropping = true;
            ed.c0 = (x, y);
            ed.c1 = (x, y);
            unsafe {
                let _ = SetCapture(ed_hwnd());
            }
        }
        return;
    }
    if m == WM_MOUSEMOVE {
        if ed.drag >= 0 {
            let i = ed.drag as usize;
            ed_slider_to(ed, i, x);
        }
        if ed.cropping {
            let ir = ed.img_rect;
            ed.c1 = (x.clamp(ir.left, ir.right), y.clamp(ir.top, ir.bottom));
            ed_invalidate();
        }
        return;
    }
    if m == WM_LBUTTONUP {
        if ed.drag >= 0 {
            ed.drag = -1;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if ed.cropping {
            ed.cropping = false;
            unsafe {
                let _ = ReleaseCapture();
            }
            let ir = ed.img_rect;
            let w = ir.right - ir.left;
            let h = ir.bottom - ir.top;
            if w > 0.0 && h > 0.0 {
                let c = rect(
                    (ed.c0.0.min(ed.c1.0) - ir.left) / w,
                    (ed.c0.1.min(ed.c1.1) - ir.top) / h,
                    (ed.c0.0.max(ed.c1.0) - ir.left) / w,
                    (ed.c0.1.max(ed.c1.1) - ir.top) / h,
                );
                if c.right - c.left > 0.03 && c.bottom - c.top > 0.03 {
                    ed.crop = Some(c);
                }
            }
            ed_invalidate();
        }
    }
}

extern "system" fn editor_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                if ed_has() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    ed_render(hwnd);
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
                if ed_has() {
                    let ed = ed_state();
                    if let Some(rt) = &ed.rt {
                        let w = (lparam.0 as u32 & 0xffff) as u32;
                        let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                        let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                    ed_invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if ed_has() {
                    ed_state().rt = None;
                    ed_invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                if ed_has() {
                    let (x, y) = mouse_xy(lparam);
                    ed_mouse(msg, x, y);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if ed_has() {
                    if wparam.0 as u32 == 0x1B {
                        let _ = DestroyWindow(hwnd);
                    } else if wparam.0 as u32 == 0x53 && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                        let ed = ed_state();
                        if ed_save(ed) {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn open_editor(path: &std::path::Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
    if !IMG_EXTS.contains(&ext.as_str()) {
        return false;
    }
    if ed_has() {
        return false;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(_) => return false,
        };
        let wic: IWICImagingFactory = match CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let (full, fw, fh) = match ed_load_full(&wic, path) {
            Some(v) => v,
            None => {
                let _ = MessageBoxW(hwnd(), w!("Não foi possível abrir a foto para editar."), w!("Fotos"), MB_OK | MB_ICONERROR);
                return false;
            }
        };
        let factory: ID2D1Factory = match D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let dw: IDWriteFactory = match DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let mut ed = Editor {
            factory,
            dw,
            wic,
            rt: None,
            fonts: HashMap::new(),
            path: path.to_path_buf(),
            full,
            fw,
            fh,
            prev: Vec::new(),
            pw: 0,
            ph: 0,
            bmp: None,
            light: 0.0,
            contrast: 0.0,
            sat: 0.0,
            warm: 0.0,
            filter: 0,
            crop_mode: false,
            cropping: false,
            c0: (0.0, 0.0),
            c1: (0.0, 0.0),
            crop: None,
            drag: -1,
            img_rect: rect(0.0, 0.0, 0.0, 0.0),
            hits: Vec::new(),
            saved: false,
        };
        ed_make_preview(&mut ed);
        *ed_cell().get() = Some(ed);
        let title = format!(
            "Editar — {}",
            path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Foto".to_string())
        );
        let title_w = w16z(&title);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(editor_wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: ED_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
        let ehwnd = match CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            ED_CLASS,
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1100,
            720,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        ) {
            Ok(h) => h,
            Err(_) => {
                *ed_cell().get() = None;
                return false;
            }
        };
        ED_HWND = ehwnd;
        // Modal: disable the library window while the editor is open.
        let parent = hwnd();
        if !parent.0.is_null() {
            let _ = EnableWindow(parent, BOOL::from(false));
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !parent.0.is_null() {
            let _ = EnableWindow(parent, BOOL::from(true));
        }
        let saved = ed_state().saved;
        *ed_cell().get() = None;
        saved
    }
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
        let er = rect(16.0, dy + 164.0, SIDE - 16.0, dy + 196.0);
        fill_rounded(rt, &er, 7.0, &p.chip_bg);
        draw_rounded(rt, &er, 7.0, &p.line, 1.0);
        draw_text(rt, st, "Editar", &er, 12.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let tr = rect(16.0, dy + 204.0, SIDE - 16.0, dy + 236.0);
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

/// Returns the photo to open in the editor, if the "Editar" button was hit.
/// The editor runs after this returns so the `UiState` borrow is released
/// before its nested message loop dispatches main-window messages.
fn on_click(x: f32, y: f32) -> Option<std::path::PathBuf> {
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
                return None;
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
                return None;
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
                return None;
            }
            if in_rect(&rect(16.0, dy + 164.0, SIDE - 16.0, dy + 196.0), x, y) {
                return Some(ph.path);
            }
            if in_rect(&rect(16.0, dy + 204.0, SIDE - 16.0, dy + 236.0), x, y) {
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
                return None;
            }
        }
        invalidate();
        return None;
    }
    if in_rect(&rect(SIDE + 16.0, 10.0, cw - 220.0, 38.0), x, y) {
        st.search_focus = true;
        invalidate();
        return None;
    }
    if in_rect(&rect(cw - 208.0, 10.0, cw - 16.0, 38.0), x, y) {
        st.newest = !st.newest;
        invalidate();
        return None;
    }
    let hit = grid_hit(st, cw, ch, x, y);
    if hit >= 0 {
        st.sel = hit;
        invalidate();
    }
    None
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
                    if let Some(p) = on_click(x, y) {
                        if open_editor(&p) {
                            state().rescan();
                            invalidate();
                        }
                    }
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
                    if wparam.0 as u32 == 0x1B {
                        let st = state();
                        st.search_focus = false;
                        st.search.clear();
                        invalidate();
                    } else if wparam.0 as u32 == 0x45 && !state().search_focus {
                        // 'E' opens the editor for the selected photo (C++ original).
                        let sel_path = state().shown().get(state().sel as usize).cloned().map(|p| p.path);
                        if let Some(p) = sel_path {
                            if open_editor(&p) {
                                state().rescan();
                                invalidate();
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
