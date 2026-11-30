// c-theme-preview — image viewer with markup (macOS Preview-like).
//
// Port of `src/preview/main.cpp` (1101 lines). Images are decoded with WIC
// to 32bppPBGRA pixels, drawn with Direct2D, with fit/zoom/pan, 90° rotation
// (display transform; baked into the pixels on export), folder navigation,
// drag-and-drop, an open dialog, and a markup bar (pen, highlighter,
// rectangle, oval, arrow, text via a child EDIT, signature capture saved to
// `%APPDATA%\Shell\assinatura.txt`, crop) with PNG/JPEG export that bakes
// the annotations in via a WIC bitmap render target. Print goes through the
// shell `print` verb, exactly like the C++ original.
//
// PDF files ARE rendered, on a background thread through the WinRT API
// `Windows.Data.Pdf.PdfDocument` (`LoadFromFileAsync` +
// `RenderToStreamAsync` into an in-memory stream, decoded with WIC to
// 32bppPBGRA pixels), exactly like the C++ original. Page sizes arrive
// via `WM_PV_INFO`, rendered pages via `WM_PV_PAGE`; visible pages
// without a bitmap yet request a render at their displayed width.

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{mpsc, Mutex, OnceLock};
use windows::core::{w, GUID, HSTRING, Interface, PCWSTR};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::InMemoryRandomAccessStream;
use windows::UI::Color;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, GENERIC_READ, GENERIC_WRITE, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::Win32::System::Environment::GetEnvironmentVariableW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::WindowsAndMessaging::*;

const TOOLH: f32 = 52.0;
const MB: f32 = 42.0;
const GAP: f32 = 18.0;
const MARGIN: f32 = 24.0;
const WM_PV_ASK: u32 = WM_APP + 1;
const WM_PV_COMMIT_TEXT: u32 = WM_APP + 9;
/// Posted by the PDF thread with `Box<PdfInfo>` (page sizes / error).
const WM_PV_INFO: u32 = WM_APP + 10;
/// Posted by the PDF thread with `Box<PdfPageResult>` (rendered pixels).
const WM_PV_PAGE: u32 = WM_APP + 11;

const B_ROT: i32 = 0;
const B_OUT: i32 = 1;
const B_IN: i32 = 2;
const B_FIT: i32 = 3;
const B_PRINT: i32 = 4;
const B_MARK: i32 = 5;
const B_EXPORT: i32 = 6;
const B_SIDE: i32 = 7;

const T_PEN: i32 = 0;
const T_HILITE: i32 = 1;
const T_RECT: i32 = 2;
const T_OVAL: i32 = 3;
const T_ARROW: i32 = 4;
const T_TEXT: i32 = 5;
const T_SIGN: i32 = 6;
const T_CROP: i32 = 7;

const COLORS: [D2D1_COLOR_F; 7] = [
    D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
    D2D1_COLOR_F { r: 1.0, g: 0.23, b: 0.19, a: 1.0 },
    D2D1_COLOR_F { r: 1.0, g: 0.58, b: 0.0, a: 1.0 },
    D2D1_COLOR_F { r: 1.0, g: 0.8, b: 0.0, a: 1.0 },
    D2D1_COLOR_F { r: 0.2, g: 0.78, b: 0.35, a: 1.0 },
    D2D1_COLOR_F { r: 0.0, g: 0.48, b: 1.0, a: 1.0 },
    D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
];

#[derive(Clone)]
struct Page {
    w: f32,
    h: f32,
    bmp: Option<ID2D1Bitmap>,
}

#[derive(Clone)]
struct Ann {
    page: usize,
    tool: i32,
    col: D2D1_COLOR_F,
    pts: Vec<D2D_POINT_2F>,
    text: String,
}

struct Btn {
    glyph: u16,
    tip: &'static str,
    id: i32,
    r: D2D_RECT_F,
}

#[derive(Clone, Copy)]
struct MBtn {
    kind: i32,
    arg: i32,
    r: D2D_RECT_F,
}

struct State {
    rt: Option<ID2D1RenderTarget>,
    hrt: Option<ID2D1HwndRenderTarget>,
    wic_rt: Option<ID2D1RenderTarget>,
    wic_bmp: Option<IWICBitmap>,
    dw: Option<IDWriteFactory>,
    wic: Option<IWICImagingFactory>,
    tf_title: Option<IDWriteTextFormat>,
    tf_sub: Option<IDWriteTextFormat>,
    tf_icon: Option<IDWriteTextFormat>,
    tf_empty: Option<IDWriteTextFormat>,
    pages: Vec<Page>,
    path: String,
    error: String,
    is_pdf: bool,
    gen: i32,
    fit: bool,
    zoom: f32,
    rot: i32,
    sx: f32,
    sy: f32,
    dragging: bool,
    drag_at: POINT,
    drag_sx: f32,
    drag_sy: f32,
    hover_btn: i32,
    btns: Vec<Btn>,
    markup: bool,
    tool: i32,
    color: usize,
    anns: Vec<Ann>,
    cur: Option<Ann>,
    drawing: bool,
    dirty: bool,
    img_px: Vec<u8>,
    img_w: u32,
    img_h: u32,
    sign: Vec<Vec<D2D_POINT_2F>>,
    sign_capture: bool,
    sign_from: usize,
    text_edit: Option<HWND>,
    text_at: D2D_POINT_2F,
    text_page: i32,
    mbtns: Vec<MBtn>,
    list: Vec<String>,
    foto_path: String,
    hwnd_raw: isize,
    /// PDF: last requested render width (device px) per page, so `paint`
    /// only re-requests a page when its displayed width changed.
    pdf_req: HashMap<usize, u32>,
}

impl State {
    fn new() -> Self {
        State {
            rt: None,
            hrt: None,
            wic_rt: None,
            wic_bmp: None,
            dw: None,
            wic: None,
            tf_title: None,
            tf_sub: None,
            tf_icon: None,
            tf_empty: None,
            pages: Vec::new(),
            path: String::new(),
            error: String::new(),
            is_pdf: false,
            gen: 0,
            fit: true,
            zoom: 1.0,
            rot: 0,
            sx: 0.0,
            sy: 0.0,
            dragging: false,
            drag_at: POINT::default(),
            drag_sx: 0.0,
            drag_sy: 0.0,
            hover_btn: -1,
            btns: Vec::new(),
            markup: false,
            tool: T_PEN,
            color: 1,
            anns: Vec::new(),
            cur: None,
            drawing: false,
            dirty: false,
            img_px: Vec::new(),
            img_w: 0,
            img_h: 0,
            sign: Vec::new(),
            sign_capture: false,
            sign_from: 0,
            text_edit: None,
            text_at: D2D_POINT_2F { x: 0.0, y: 0.0 },
            text_page: -1,
            mbtns: Vec::new(),
            list: Vec::new(),
            foto_path: String::new(),
            hwnd_raw: 0,
            pdf_req: HashMap::new(),
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}
/// All access happens on the single UI thread.
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn w16z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn dark_mode() -> bool {
    unsafe {
        let mut data = 1u32;
        let mut len = 4u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut len),
        );
        r.0 == 0 && data == 0
    }
}

fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}

fn tb(st: &State) -> f32 {
    if st.markup { TOOLH + MB } else { TOOLH }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let s = scale(hwnd);
    (r.right as f32 / s, r.bottom as f32 / s)
}

fn is_pdf_path(p: &str) -> bool {
    p.rsplit('.').next().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false)
}
fn is_image_path(p: &str) -> bool {
    matches!(
        p.rsplit('.').next().map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("png") | Some("jpg") | Some("jpeg") | Some("gif") | Some("bmp") | Some("tif") | Some("tiff") | Some("webp") | Some("heic") | Some("ico")
    )
}

// ---------- WIC decode ----------

fn decode_file(wic: &IWICImagingFactory, path: &str) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let path_w = w16z(path);
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(path_w.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(
            &fr,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        fr.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((w, h, px))
    }
}

fn make_bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, px: &[u8]) -> Option<ID2D1Bitmap> {
    unsafe {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        rt.CreateBitmap(
            D2D_SIZE_U { width: w, height: h },
            Some(px.as_ptr() as *const c_void),
            w * 4,
            &props,
        )
        .ok()
    }
}

// ---------- PDF (WinRT Windows.Data.Pdf) ----------
//
// Port of the C++ `PdfThread` (`src/preview/main.cpp`): a background
// MTA thread owns the `PdfDocument`; the UI thread sends it jobs over
// an `mpsc` channel and gets results back via `PostMessageW`
// (`WM_PV_INFO` / `WM_PV_PAGE`, heap-boxed payloads).

struct PdfInfo {
    gen: i32,
    sizes: Vec<(f32, f32)>,
    error: String,
}

struct PdfPageResult {
    gen: i32,
    page: usize,
    w: u32,
    h: u32,
    px: Vec<u8>,
}

enum PdfJob {
    Load { gen: i32, path: String },
    Render { gen: i32, page: usize, width: u32 },
}

static PDF_TX: OnceLock<Mutex<Option<mpsc::Sender<PdfJob>>>> = OnceLock::new();

fn pdf_tx() -> &'static Mutex<Option<mpsc::Sender<PdfJob>>> {
    PDF_TX.get_or_init(|| Mutex::new(None))
}

/// Start the PDF thread once (idempotent) and return the job sender.
fn pdf_ensure_thread(hwnd: HWND) -> Option<mpsc::Sender<PdfJob>> {
    let mut slot = pdf_tx().lock().unwrap();
    if let Some(tx) = slot.as_ref() {
        return Some(tx.clone());
    }
    let (tx, rx) = mpsc::channel::<PdfJob>();
    *slot = Some(tx.clone());
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || pdf_thread(hwnd_raw, rx));
    Some(tx)
}

fn pdf_send(job: PdfJob) {
    if let Some(tx) = pdf_tx().lock().unwrap().as_ref() {
        let _ = tx.send(job);
    }
}

/// `DecodeStream` from the C++: WIC-decode an `IStream` (here the PNG
/// bytes a `PdfPage` rendered into an in-memory stream) to 32bppPBGRA.
fn decode_stream(wic: &IWICImagingFactory, st: &windows::Win32::System::Com::IStream) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let dec = wic.CreateDecoderFromStream(st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(
            &fr,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        fr.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        Some((w, h, px))
    }
}

fn pdf_thread(hwnd_raw: isize, rx: mpsc::Receiver<PdfJob>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let wic: Option<IWICImagingFactory> = unsafe {
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()
    };
    let mut doc: Option<PdfDocument> = None;
    let mut doc_gen: i32 = -1;
    while let Ok(job) = rx.recv() {
        match job {
            PdfJob::Load { gen, path } => {
                doc_gen = gen;
                doc = None;
                let mut info = PdfInfo { gen, sizes: Vec::new(), error: String::new() };
                let loaded: Result<PdfDocument, windows::core::Error> = (|| {
                    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&path))?.get()?;
                    PdfDocument::LoadFromFileAsync(&file)?.get()
                })();
                match loaded {
                    Ok(d) => {
                        if let Ok(n) = d.PageCount() {
                            for i in 0..n {
                                if let Ok(page) = d.GetPage(i) {
                                    if let Ok(s) = page.Size() {
                                        info.sizes.push((s.Width, s.Height));
                                    }
                                }
                            }
                        }
                        doc = Some(d);
                    }
                    Err(e) => {
                        // 0x8007052B / ERROR_INVALID_PASSWORD: password-protected.
                        info.error = if e.code().0 == 0x8007052Bu32 as i32 || e.code().0 == 0x80070056u32 as i32 {
                            "O PDF tem senha.".to_string()
                        } else {
                            "Não foi possível abrir o PDF.".to_string()
                        };
                    }
                }
                let raw = Box::into_raw(Box::new(info));
                unsafe {
                    if PostMessageW(hwnd, WM_PV_INFO, WPARAM(0), LPARAM(raw as isize)).is_err() {
                        let _ = Box::from_raw(raw);
                    }
                }
            }
            PdfJob::Render { gen, page, width } => {
                let Some(d) = doc.as_ref() else { continue };
                if gen != doc_gen {
                    continue;
                }
                let Ok(n) = d.PageCount() else { continue };
                if page >= n as usize {
                    continue;
                }
                let Ok(pg) = d.GetPage(page as u32) else { continue };
                let rendered: Option<(u32, u32, Vec<u8>)> = (|| {
                    let ms = InMemoryRandomAccessStream::new().ok()?;
                    let opt = PdfPageRenderOptions::new().ok()?;
                    let _ = opt.SetDestinationWidth(width);
                    let _ = opt.SetBackgroundColor(Color { A: 255, R: 255, G: 255, B: 255 });
                    pg.RenderWithOptionsToStreamAsync(&ms, &opt).ok()?.get().ok()?;
                    let _ = ms.Seek(0).ok()?;
                    let st: windows::Win32::System::Com::IStream =
                        unsafe { CreateStreamOverRandomAccessStream(&ms).ok()? };
                    let wic = wic.as_ref()?;
                    decode_stream(wic, &st)
                })();
                if let Some((w, h, px)) = rendered {
                    let raw = Box::into_raw(Box::new(PdfPageResult { gen, page, w, h, px }));
                    unsafe {
                        if PostMessageW(hwnd, WM_PV_PAGE, WPARAM(0), LPARAM(raw as isize)).is_err() {
                            let _ = Box::from_raw(raw);
                        }
                    }
                }
            }
        }
    }
}

// ---------- layout / zoom ----------

fn view_size(st: &State, hwnd: HWND) -> (f32, f32) {
    let (w, h) = client_size(hwnd);
    (w, h - tb(st))
}

fn fit_zoom(st: &State, hwnd: HWND) -> f32 {
    if st.pages.is_empty() {
        return 1.0;
    }
    let (vw, vh) = view_size(st, hwnd);
    let mut max_w = 0.0f32;
    for p in &st.pages {
        let sw = !st.is_pdf && (st.rot & 1) != 0;
        max_w = max_w.max(if sw { p.h } else { p.w });
    }
    let p0 = &st.pages[0];
    let sw = !st.is_pdf && (st.rot & 1) != 0;
    let first_h = if sw { p0.w } else { p0.h };
    let zw = (vw - 2.0 * MARGIN) / max_w.max(1.0);
    if st.is_pdf {
        return zw.max(0.05);
    }
    let zh = (vh - 2.0 * MARGIN) / first_h.max(1.0);
    zw.min(zh).max(0.01)
}

fn zoom(st: &State, hwnd: HWND) -> f32 {
    if st.fit {
        if st.is_pdf {
            fit_zoom(st, hwnd)
        } else {
            fit_zoom(st, hwnd).min(1.0)
        }
    } else {
        st.zoom
    }
}

/// Returns (placements, total_w, total_h): each placement is (page_idx, rect)
/// in content coordinates (y starts at MARGIN).
fn layout(st: &State, hwnd: HWND) -> (Vec<(usize, D2D_RECT_F)>, f32, f32) {
    let z = zoom(st, hwnd);
    let mut out = Vec::new();
    let mut y = MARGIN;
    let mut total_w = 0.0f32;
    for (i, p) in st.pages.iter().enumerate() {
        let sw = !st.is_pdf && (st.rot & 1) != 0;
        let w = (if sw { p.h } else { p.w }) * z;
        let h = (if sw { p.w } else { p.h }) * z;
        out.push((i, rect(0.0, y, w, y + h)));
        total_w = total_w.max(w);
        y += h + GAP;
    }
    let total_h = if out.is_empty() { 0.0 } else { y - GAP + MARGIN };
    (out, total_w + 2.0 * MARGIN, total_h)
}

fn clamp_scroll(st: &mut State, hwnd: HWND) {
    let (_, tw, th) = layout(st, hwnd);
    let (vw, vh) = view_size(st, hwnd);
    st.sx = st.sx.clamp(0.0, (tw - vw).max(0.0));
    st.sy = st.sy.clamp(0.0, (th - vh).max(0.0));
}

fn set_zoom(st: &mut State, hwnd: HWND, z: f32, anchor: Option<(f32, f32)>) {
    let old = zoom(st, hwnd);
    let z = z.clamp(0.05, 16.0);
    let (vw, vh) = view_size(st, hwnd);
    let sc = scale(hwnd);
    let (ax, ay) = match anchor {
        Some((x, y)) => (x / sc, y / sc - tb(st)),
        None => (vw / 2.0, vh / 2.0),
    };
    let cx = (st.sx + ax) / old;
    let cy = (st.sy + ay) / old;
    st.fit = false;
    st.zoom = z;
    st.sx = cx * z - ax;
    st.sy = cy * z - ay;
    clamp_scroll(st, hwnd);
}

fn page_rect(st: &State, hwnd: HWND, idx: usize) -> Option<D2D_RECT_F> {
    let (vw, _) = view_size(st, hwnd);
    let (pl, tw, _) = layout(st, hwnd);
    let off_x = if tw < vw { (vw - tw) / 2.0 } else { -st.sx };
    let off_y = tb(st) - st.sy;
    for (i, r) in pl {
        if i == idx {
            let w = r.right - r.left;
            let left = off_x + MARGIN + (tw - 2.0 * MARGIN - w) / 2.0;
            return Some(rect(left, off_y + r.top, left + w, off_y + r.bottom));
        }
    }
    None
}

fn page_at(st: &State, hwnd: HWND, x: f32, y: f32) -> (i32, D2D_POINT_2F) {
    let z = zoom(st, hwnd);
    for i in 0..st.pages.len() {
        if let Some(r) = page_rect(st, hwnd, i) {
            if x >= r.left && x < r.right && y >= r.top && y < r.bottom {
                return (i as i32, pt((x - r.left) / z, (y - r.top) / z));
            }
        }
    }
    (-1, pt(0.0, 0.0))
}

fn current_page(st: &State, hwnd: HWND) -> usize {
    let (pl, _, _) = layout(st, hwnd);
    let (_, vh) = view_size(st, hwnd);
    let mid = st.sy + vh / 3.0;
    for (i, r) in &pl {
        if r.bottom + GAP >= mid {
            return *i;
        }
    }
    pl.last().map(|(i, _)| *i).unwrap_or(0)
}

// ---------- open / navigation ----------

fn open_path(hwnd: HWND, path: &str) {
    let mut st = state().lock().unwrap();
    st.pages.clear();
    st.path = path.to_string();
    st.error.clear();
    st.gen += 1;
    st.fit = true;
    st.rot = 0;
    st.sx = 0.0;
    st.sy = 0.0;
    st.is_pdf = is_pdf_path(path);
    st.anns.clear();
    st.dirty = false;
    st.img_px.clear();
    let title = if path.is_empty() {
        "Pré-Visualização".to_string()
    } else {
        std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string())
    };
    let title_w = w16z(&title);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
    }
    if st.is_pdf {
        // Real PDF rendering on the background thread (see the PDF
        // section above): sizes arrive via WM_PV_INFO, pixels via
        // WM_PV_PAGE. Until then the empty state shows "Abrindo…".
        st.error.clear();
        st.pdf_req.clear();
        let gen = st.gen;
        drop(st);
        pdf_ensure_thread(hwnd);
        pdf_send(PdfJob::Load { gen, path: path.to_string() });
        unsafe {
            let _ = InvalidateRect(hwnd, None, false);
        }
        return;
    }
    let wic = st.wic.clone();
    let rt = st.rt.clone();
    match wic.and_then(|w| decode_file(&w, path)) {
        Some((w, h, px)) => {
            st.img_px = px.clone();
            st.img_w = w;
            st.img_h = h;
            let bmp = rt.and_then(|r| make_bitmap(&r, w, h, &px));
            st.pages.push(Page { w: w as f32, h: h as f32, bmp });
        }
        None => {
            st.error = "Não foi possível abrir este arquivo.".to_string();
        }
    }
    drop(st);
    unsafe {
        let path_w = w16z(path);
        SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(path_w.as_ptr() as *const c_void));
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn load_list(path: &str) {
    if let Ok(text) = std::fs::read_to_string(path) {
        let mut st = state().lock().unwrap();
        for line in text.lines() {
            let l = line.trim_end_matches(['\n', '\r']).trim_start_matches('\u{feff}');
            if !l.is_empty() {
                st.list.push(l.to_string());
            }
        }
    }
}

fn neighbor(hwnd: HWND, dir: i32) {
    let (path, list) = {
        let st = state().lock().unwrap();
        (st.path.clone(), st.list.clone())
    };
    if path.is_empty() {
        return;
    }
    if !list.is_empty() {
        if let Some(pos) = list.iter().position(|x| x.eq_ignore_ascii_case(&path)) {
            if list.len() > 1 {
                let i = (pos as i32 + dir + list.len() as i32).rem_euclid(list.len() as i32) as usize;
                open_path(hwnd, &list[i]);
                return;
            }
        }
    }
    let folder = match std::path::Path::new(&path).parent() {
        Some(p) => p.to_path_buf(),
        None => return,
    };
    let mut files: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_file() {
                let s = p.to_string_lossy().into_owned();
                if is_image_path(&s) {
                    files.push(s);
                }
            }
        }
    }
    files.sort_by(|a, b| {
        let aw = w16z(a);
        let bw = w16z(b);
        unsafe { StrCmpLogicalW(PCWSTR(aw.as_ptr()), PCWSTR(bw.as_ptr())) }.cmp(&0)
    });
    if let Some(pos) = files.iter().position(|x| x.eq_ignore_ascii_case(&path)) {
        if files.len() >= 2 {
            let i = (pos as i32 + dir).rem_euclid(files.len() as i32) as usize;
            open_path(hwnd, &files[i]);
        }
    }
}

// ---------- annotations ----------

fn rot_matrix(angle_deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    let mut m = Matrix3x2::default();
    unsafe { D2D1MakeRotateMatrix(angle_deg, pt(cx, cy), &mut m) };
    m
}
fn mul_m(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

fn draw_ann(rt: &ID2D1RenderTarget, dw: &IDWriteFactory, factory: &ID2D1Factory, a: &Ann, r: D2D_RECT_F, z: f32) {
    if a.pts.is_empty() {
        return;
    }
    unsafe {
        let mut col = a.col;
        if a.tool == T_HILITE {
            col.a = 0.35;
        }
        let b = match rt.CreateSolidColorBrush(&col, None) {
            Ok(b) => b,
            Err(_) => return,
        };
        let p = |q: D2D_POINT_2F| pt(r.left + q.x * z, r.top + q.y * z);
        let round = factory
            .CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )
            .ok();
        let w = (if a.tool == T_HILITE { 16.0 } else if a.tool == T_SIGN { 2.2 } else { 3.0 }) * z;
        if a.tool == T_PEN || a.tool == T_HILITE || a.tool == T_SIGN {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(sink) = g.Open() {
                    sink.BeginFigure(p(a.pts[0]), D2D1_FIGURE_BEGIN_HOLLOW);
                    for q in &a.pts[1..] {
                        sink.AddLine(p(*q));
                    }
                    if a.pts.len() == 1 {
                        sink.AddLine(pt(p(a.pts[0]).x + 0.1, p(a.pts[0]).y));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    rt.DrawGeometry(&g, &b, w, round.as_ref());
                }
            }
        } else if a.pts.len() >= 2 {
            let p0 = p(a.pts[0]);
            let p1 = p(*a.pts.last().unwrap());
            let rr = rect(p0.x.min(p1.x), p0.y.min(p1.y), p0.x.max(p1.x), p0.y.max(p1.y));
            match a.tool {
                T_RECT => rt.DrawRectangle(&rr, &b, w, None),
                T_OVAL => rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt((rr.left + rr.right) / 2.0, (rr.top + rr.bottom) / 2.0),
                        radiusX: (rr.right - rr.left) / 2.0,
                        radiusY: (rr.bottom - rr.top) / 2.0,
                    },
                    &b,
                    w,
                    None,
                ),
                T_ARROW => {
                    rt.DrawLine(p0, p1, &b, w, round.as_ref());
                    let ang = (p1.y - p0.y).atan2(p1.x - p0.x);
                    let l = 14.0 * z;
                    for s in [0.5f32, -0.5] {
                        rt.DrawLine(
                            p1,
                            pt(p1.x - l * (ang + s).cos(), p1.y - l * (ang + s).sin()),
                            &b,
                            w,
                            round.as_ref(),
                        );
                    }
                }
                T_CROP => {
                    if let Ok(dim) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.45 }, None) {
                        rt.FillRectangle(&rect(r.left, r.top, r.right, rr.top), &dim);
                        rt.FillRectangle(&rect(r.left, rr.bottom, r.right, r.bottom), &dim);
                        rt.FillRectangle(&rect(r.left, rr.top, rr.left, rr.bottom), &dim);
                        rt.FillRectangle(&rect(rr.right, rr.top, r.right, rr.bottom), &dim);
                    }
                    b.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
                    rt.DrawRectangle(&rr, &b, 1.5, None);
                }
                _ => {}
            }
        }
        if a.tool == T_TEXT && !a.text.is_empty() {
            let fam = w16z("Helvetica");
            let size = (18.0 * z).max(1.0);
            let fmt = dw
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
                .ok()
                .or_else(|| {
                    let fam2 = w16z("Arial");
                    dw.CreateTextFormat(
                        PCWSTR(fam2.as_ptr()),
                        None,
                        DWRITE_FONT_WEIGHT_NORMAL,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        size,
                        w!(""),
                    )
                    .ok()
                });
            if let Some(f) = fmt {
                let p0 = p(a.pts[0]);
                let t = u16s(&a.text);
                rt.DrawText(
                    &t,
                    &f,
                    &rect(p0.x, p0.y, p0.x + 4000.0, p0.y + 400.0),
                    &b,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
}

fn rebuild_bitmap(st: &mut State) {
    if st.pages.is_empty() || st.img_px.is_empty() {
        return;
    }
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    let bmp = make_bitmap(&rt, st.img_w, st.img_h, &st.img_px);
    st.pages[0].w = st.img_w as f32;
    st.pages[0].h = st.img_h as f32;
    st.pages[0].bmp = bmp;
}

fn bake_rotation(st: &mut State) {
    if st.is_pdf || st.rot == 0 || st.img_px.is_empty() {
        return;
    }
    for _ in 0..st.rot {
        let w = st.img_w as usize;
        let h = st.img_h as usize;
        let mut o = vec![0u8; st.img_px.len()];
        for y in 0..h {
            for x in 0..w {
                let src = ((y * w + x) * 4) as usize;
                let dst = ((x * h + (h - 1 - y)) * 4) as usize;
                o[dst..dst + 4].copy_from_slice(&st.img_px[src..src + 4]);
            }
        }
        st.img_px = o;
        std::mem::swap(&mut st.img_w, &mut st.img_h);
    }
    st.rot = 0;
    rebuild_bitmap(st);
}

fn apply_crop(st: &mut State, a: D2D_POINT_2F, b: D2D_POINT_2F) {
    if st.is_pdf || st.img_px.is_empty() {
        return;
    }
    let x0 = a.x.min(b.x).clamp(0.0, st.img_w as f32) as usize;
    let y0 = a.y.min(b.y).clamp(0.0, st.img_h as f32) as usize;
    let x1 = a.x.max(b.x).clamp(0.0, st.img_w as f32) as usize;
    let y1 = a.y.max(b.y).clamp(0.0, st.img_h as f32) as usize;
    if x1 - x0 < 8 || y1 - y0 < 8 {
        return;
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let mut o = vec![0u8; w * h * 4];
    let src_w = st.img_w as usize;
    for y in 0..h {
        let src = (((y0 + y) * src_w + x0) * 4) as usize;
        o[y * w * 4..(y + 1) * w * 4].copy_from_slice(&st.img_px[src..src + w * 4]);
    }
    st.img_px = o;
    st.img_w = w as u32;
    st.img_h = h as u32;
    for an in &mut st.anns {
        for p in &mut an.pts {
            p.x -= x0 as f32;
            p.y -= y0 as f32;
        }
    }
    rebuild_bitmap(st);
    st.dirty = true;
    st.fit = true;
}

fn appdata_shell() -> std::path::PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { GetEnvironmentVariableW(w!("APPDATA"), Some(&mut buf)) };
    let s = String::from_utf16_lossy(&buf[..n as usize]);
    std::path::PathBuf::from(s).join("Shell")
}

fn sign_file() -> std::path::PathBuf {
    appdata_shell().join("assinatura.txt")
}

fn load_sign(st: &mut State) {
    st.sign.clear();
    if let Ok(text) = std::fs::read_to_string(sign_file()) {
        for line in text.lines() {
            let mut stroke = Vec::new();
            for tok in line.split_whitespace() {
                let mut it = tok.split(',');
                if let (Some(x), Some(y)) = (it.next(), it.next()) {
                    if let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>()) {
                        stroke.push(pt(x, y));
                    }
                }
            }
            if !stroke.is_empty() {
                st.sign.push(stroke);
            }
        }
    }
}

fn save_sign(st: &mut State, strokes: &[Vec<D2D_POINT_2F>]) {
    let mut x0 = f32::MAX;
    let mut y0 = f32::MAX;
    let mut x1 = f32::MIN;
    for s in strokes {
        for p in s {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
        }
    }
    let w = (x1 - x0).max(1.0);
    let _ = std::fs::create_dir_all(appdata_shell());
    let mut out = String::new();
    st.sign.clear();
    for s in strokes {
        let mut n = Vec::new();
        for p in s {
            let q = pt((p.x - x0) / w, (p.y - y0) / w);
            n.push(q);
            out.push_str(&format!("{:.4},{:.4} ", q.x, q.y));
        }
        out.push('\n');
        st.sign.push(n);
    }
    let _ = std::fs::write(sign_file(), out);
}

fn end_sign_capture(st: &mut State) {
    if !st.sign_capture {
        return;
    }
    st.sign_capture = false;
    let strokes: Vec<Vec<D2D_POINT_2F>> = st.anns[st.sign_from..]
        .iter()
        .filter(|a| a.tool == T_SIGN)
        .map(|a| a.pts.clone())
        .collect();
    if !strokes.is_empty() {
        save_sign(st, &strokes);
    }
}

fn set_markup(hwnd: HWND, on: bool) {
    let mut st = state().lock().unwrap();
    if on == st.markup {
        return;
    }
    commit_text(&mut st);
    end_sign_capture(&mut st);
    st.markup = on;
    if on {
        bake_rotation(&mut st);
        load_sign(&mut st);
    }
    clamp_scroll(&mut st, hwnd);
    drop(st);
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

// ---------- text annotation (child EDIT) ----------

unsafe extern "system" fn text_subclass(
    hwnd: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match m {
        WM_KEYDOWN => {
            if w.0 as u32 == VK_RETURN.0 as u32 || w.0 as u32 == VK_ESCAPE.0 as u32 {
                if w.0 as u32 == VK_ESCAPE.0 as u32 {
                    let _ = SetWindowTextW(hwnd, w!(""));
                }
                let raw = state().lock().unwrap().hwnd_raw;
                let _ = PostMessageW(HWND(raw as *mut c_void), WM_PV_COMMIT_TEXT, WPARAM(0), LPARAM(0));
                return LRESULT(0);
            }
        }
        WM_CHAR => {
            if w.0 == 13 || w.0 == 27 {
                return LRESULT(0);
            }
        }
        WM_KILLFOCUS => {
            let raw = state().lock().unwrap().hwnd_raw;
            let _ = PostMessageW(HWND(raw as *mut c_void), WM_PV_COMMIT_TEXT, WPARAM(0), LPARAM(0));
        }
        _ => {}
    }
    DefSubclassProc(hwnd, m, w, l)
}

fn commit_text(st: &mut State) {
    let edit = match st.text_edit.take() {
        Some(h) => h,
        None => return,
    };
    let mut buf = [0u16; 1024];
    let n = unsafe { GetWindowTextW(edit, &mut buf) };
    let text = String::from_utf16_lossy(&buf[..n as usize]);
    unsafe {
        let _ = DestroyWindow(edit);
    }
    if !text.is_empty() && st.text_page >= 0 {
        st.anns.push(Ann {
            page: st.text_page as usize,
            tool: T_TEXT,
            col: COLORS[st.color],
            pts: vec![st.text_at],
            text,
        });
        st.dirty = true;
    }
}

fn start_text(hwnd: HWND, page: i32, at: D2D_POINT_2F, sx: f32, sy: f32) {
    let mut st = state().lock().unwrap();
    commit_text(&mut st);
    st.text_page = page;
    st.text_at = at;
    let sc = scale(hwnd);
    let z = zoom(&st, hwnd);
    let font = unsafe {
        CreateFontW(
            -((18.0 * z * sc).round() as i32),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            0,
            0,
            CLEARTYPE_QUALITY.0 as u32,
            0,
            w!("Arial"),
        )
    };
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            (sx * sc) as i32,
            (sy * sc) as i32,
            (320.0 * sc) as i32,
            (18.0 * z * sc * 1.5 + 6.0) as i32,
            hwnd,
            None,
            HINSTANCE(GetModuleHandleW(None).map(|h| h.0).unwrap_or(std::ptr::null_mut())),
            None,
        )
    };
    if let Ok(edit) = edit {
        unsafe {
            let _ = SendMessageW(edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
            let _ = SetWindowSubclass(edit, Some(text_subclass), 1, 0);
            let _ = SetFocus(edit);
        }
        st.text_edit = Some(edit);
    }
}

// ---------- export ----------

fn export(hwnd: HWND) {
    let st = state().lock().unwrap();
    if st.pages.is_empty() {
        return;
    }
    let page = if st.is_pdf { current_page(&st, hwnd) } else { 0 };
    let pg_w = st.pages[page].w;
    let (w, h) = (st.img_w, st.img_h);
    if st.img_px.is_empty() || w == 0 || h == 0 {
        drop(st);
        unsafe {
            let _ = MessageBoxW(hwnd, w!("A página ainda está carregando."), w!("Pré-Visualização"), MB_OK);
        }
        return;
    }
    let mut st = st;
    if !st.is_pdf && st.rot != 0 {
        bake_rotation(&mut st);
    }
    let src_px = st.img_px.clone();
    let anns: Vec<Ann> = st.anns.iter().filter(|a| a.page == page).cloned().collect();
    let path = st.path.clone();
    let wic = st.wic.clone();
    let dw = st.dw.clone();
    drop(st);
    let wic = match wic {
        Some(w) => w,
        None => return,
    };
    unsafe {
        let dlg: IFileSaveDialog = match CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) {
            Ok(d) => d,
            Err(_) => return,
        };
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("PNG"), pszSpec: w!("*.png") },
            COMDLG_FILTERSPEC { pszName: w!("JPEG"), pszSpec: w!("*.jpg") },
        ];
        let _ = dlg.SetFileTypes(&filters);
        let _ = dlg.SetDefaultExtension(w!("png"));
        let mut base = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "imagem".to_string());
        if let Some(dot) = base.rfind('.') {
            base.truncate(dot);
        }
        let name = format!("{} (editado)", base);
        let name_w = w16z(&name);
        let _ = dlg.SetFileName(PCWSTR(name_w.as_ptr()));
        let out = if dlg.Show(hwnd).is_ok() {
            match dlg.GetResult() {
                Ok(it) => match it.GetDisplayName(SIGDN_FILESYSPATH) {
                    Ok(p) => {
                        let mut len = 0;
                        while *p.0.add(len) != 0 {
                            len += 1;
                        }
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                        CoTaskMemFree(Some(p.0 as *const c_void));
                        s
                    }
                    Err(_) => String::new(),
                },
                Err(_) => String::new(),
            }
        } else {
            String::new()
        };
        if out.is_empty() {
            return;
        }
        let jpg = out.rsplit('.').next().map(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")).unwrap_or(false);
        let ok = (|| -> bool {
            let wb = match wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad) {
                Ok(b) => b,
                Err(_) => return false,
            };
            let factory = match D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) {
                Ok(f) => f,
                Err(_) => return false,
            };
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = match factory.CreateWicBitmapRenderTarget(&wb, &props) {
                Ok(r) => r,
                Err(_) => return false,
            };
            let img = match make_bitmap(&rt, w, h, &src_px) {
                Some(b) => b,
                None => return false,
            };
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if jpg { 1.0 } else { 0.0 } }));
            rt.DrawBitmap(&img, Some(&rect(0.0, 0.0, w as f32, h as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            let z = w as f32 / pg_w.max(1.0);
            if let Some(dw) = &dw {
                for a in &anns {
                    draw_ann(&rt, dw, &factory, a, rect(0.0, 0.0, w as f32, h as f32), z);
                }
            }
            if rt.EndDraw(None, None).is_err() {
                return false;
            }
            let stream = match wic.CreateStream() {
                Ok(s) => s,
                Err(_) => return false,
            };
            let out_w = w16z(&out);
            if stream.InitializeFromFilename(PCWSTR(out_w.as_ptr()), GENERIC_WRITE.0).is_err() {
                return false;
            }
            let enc = match wic.CreateEncoder(if jpg { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng }, std::ptr::null()) {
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
            let fmt: GUID = if jpg { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
            if fe.SetSize(w, h).is_err() {
                return false;
            }
            let mut fmt2 = fmt;
            if fe.SetPixelFormat(&mut fmt2).is_err() {
                return false;
            }
            let cv = match wic.CreateFormatConverter() {
                Ok(c) => c,
                Err(_) => return false,
            };
            if cv.Initialize(&wb, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).is_err() {
                return false;
            }
            if fe.WriteSource(&cv, std::ptr::null()).is_err() {
                return false;
            }
            fe.Commit().is_ok() && enc.Commit().is_ok()
        })();
        if ok {
            let mut st = state().lock().unwrap();
            st.dirty = false;
        } else {
            let _ = MessageBoxW(hwnd, w!("Não foi possível exportar."), w!("Pré-Visualização"), MB_OK | MB_ICONERROR);
        }
    }
}

fn open_dialog(hwnd: HWND) {
    unsafe {
        let dlg: IFileOpenDialog = match CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) {
            Ok(d) => d,
            Err(_) => return,
        };
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("Imagens e PDF"), pszSpec: w!("*.pdf;*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.tif;*.tiff;*.webp;*.heic;*.ico") },
            COMDLG_FILTERSPEC { pszName: w!("Todos"), pszSpec: w!("*.*") },
        ];
        let _ = dlg.SetFileTypes(&filters);
        if dlg.Show(hwnd).is_ok() {
            if let Ok(it) = dlg.GetResult() {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                    let mut len = 0;
                    while *p.0.add(len) != 0 {
                        len += 1;
                    }
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    open_path(hwnd, &s);
                }
            }
        }
    }
}

fn action(hwnd: HWND, id: i32) {
    if id == B_SIDE {
        return; // Sidebar only exists for multi-page PDFs, which are not rendered.
    }
    let has_pages = state().lock().unwrap().pages.len() > 0;
    if !has_pages {
        return;
    }
    match id {
        B_ROT => {
            let mut st = state().lock().unwrap();
            if !st.is_pdf {
                st.rot = (st.rot + 3) % 4;
                clamp_scroll(&mut st, hwnd);
            }
            drop(st);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        B_OUT => {
            let mut st = state().lock().unwrap();
            let z = zoom(&st, hwnd) / 1.25;
            set_zoom(&mut st, hwnd, z, None);
            drop(st);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        B_IN => {
            let mut st = state().lock().unwrap();
            let z = zoom(&st, hwnd) * 1.25;
            set_zoom(&mut st, hwnd, z, None);
            drop(st);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        B_FIT => {
            let mut st = state().lock().unwrap();
            st.fit = true;
            st.sx = 0.0;
            st.sy = 0.0;
            clamp_scroll(&mut st, hwnd);
            drop(st);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        B_PRINT => {
            let path = state().lock().unwrap().path.clone();
            let p_w = w16z(&path);
            unsafe {
                let _ = ShellExecuteW(hwnd, w!("print"), PCWSTR(p_w.as_ptr()), None, None, SW_SHOWNORMAL);
            }
        }
        B_MARK => {
            let on = !state().lock().unwrap().markup;
            set_markup(hwnd, on);
        }
        B_EXPORT => export(hwnd),
        _ => {}
    }
}

// ---------- fonts / resources ----------

fn has_font(dw: &IDWriteFactory, name: &str) -> bool {
    unsafe {
        let mut fc: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut fc, false).is_err() {
            return false;
        }
        let fc = match fc {
            Some(f) => f,
            None => return false,
        };
        let w = w16z(name);
        let mut idx = 0u32;
        let mut exists = BOOL(0);
        fc.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool()
    }
}

fn make_fmt(dw: &IDWriteFactory, fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT, para: DWRITE_PARAGRAPH_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let fam_w = w16z(fam);
    unsafe {
        let f = dw
            .CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .ok()?;
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(para);
        Some(f)
    }
}

fn make_fonts(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    let dw = match st.dw.clone() {
        Some(d) => d,
        None => return,
    };
    let fam = if has_font(&dw, "SF Pro Text") {
        "SF Pro Text"
    } else if has_font(&dw, "Inter") {
        "Inter"
    } else {
        "Segoe UI"
    };
    let icon_fam = if has_font(&dw, "Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
    st.tf_title = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_sub = make_fmt(&dw, fam, 11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_icon = make_fmt(&dw, icon_fam, 15.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.tf_empty = make_fmt(&dw, fam, 14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    if let Some(f) = &st.tf_empty {
        let _ = unsafe { f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP) };
    }
    if let Some(f) = &st.tf_title {
        unsafe {
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            if let Ok(e) = dw.CreateEllipsisTrimmingSign(f) {
                let _ = f.SetTrimming(&trim, Some(&e));
            }
        }
    }
    drop(st);
    let _ = hwnd;
}

fn ensure_rt(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.rt.is_some() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) as f32 };
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    if !st.foto_path.is_empty() {
        // Screenshot mode (`--foto`): render into a WIC bitmap so the
        // caller can save a PNG of the window contents.
        let wic = match st.wic.clone() {
            Some(w) => w,
            None => return,
        };
        let (w, h) = {
            let mut r = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &mut r);
            }
            (r.right.max(1), r.bottom.max(1))
        };
        if let Ok(bmp) = unsafe { wic.CreateBitmap(w as u32, h as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad) } {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            if let Ok(rt) = unsafe { factory.CreateWicBitmapRenderTarget(&bmp, &props) } {
                st.wic_bmp = Some(bmp);
                st.wic_rt = Some(rt.clone());
                st.rt = Some(rt);
            }
        }
        return;
    }
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    };
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    if let Ok(hrt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        let rt: ID2D1RenderTarget = match hrt.cast() {
            Ok(r) => r,
            Err(_) => return,
        };
        st.hrt = Some(hrt);
        st.rt = Some(rt);
    }
}

fn drop_res(st: &mut State) {
    for p in &mut st.pages {
        p.bmp = None;
    }
    st.rt = None;
    st.hrt = None;
    st.wic_rt = None;
    st.wic_bmp = None;
}

// ---------- paint ----------

fn paint(hwnd: HWND) {
    ensure_rt(hwnd);
    let mut st = state().lock().unwrap();
    if st.dw.is_none() {
        if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
            st.dw = Some(dw);
            drop(st);
            make_fonts(hwnd);
            st = state().lock().unwrap();
        } else {
            return;
        }
    }
    if st.tf_title.is_none() {
        drop(st);
        make_fonts(hwnd);
        st = state().lock().unwrap();
    }
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    let (tf_title, tf_sub, tf_icon, tf_empty) = match (st.tf_title.clone(), st.tf_sub.clone(), st.tf_icon.clone(), st.tf_empty.clone()) {
        (Some(a), Some(b), Some(c), Some(d)) => (a, b, c, d),
        _ => return,
    };
    let dark = dark_mode();
    let (vw, vh) = view_size(&st, hwnd);
    let (cw, _) = client_size(hwnd);
    let z = zoom(&st, hwnd);
    let sc = scale(hwnd);
    let tbh = tb(&st);
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    let dw = st.dw.clone().unwrap();

    unsafe {
        rt.BeginDraw();
        let mut br = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }, None).unwrap();
        rt.Clear(Some(&if dark { D2D1_COLOR_F { r: 0.118, g: 0.118, b: 0.122, a: 1.0 } } else { D2D1_COLOR_F { r: 0.89, g: 0.89, b: 0.90, a: 1.0 } }));
        let (pl, tw, _) = layout(&st, hwnd);
        let off_x = if tw < vw { (vw - tw) / 2.0 } else { -st.sx };
        let off_y = tbh - st.sy;
        rt.PushAxisAlignedClip(&rect(0.0, tbh, vw, tbh + vh), D2D1_ANTIALIAS_MODE_ALIASED);
        for (idx, pr) in &pl {
            let mut r = rect(
                off_x + MARGIN + (tw - 2.0 * MARGIN - (pr.right - pr.left)) / 2.0,
                off_y + pr.top,
                0.0,
                off_y + pr.bottom,
            );
            r.right = r.left + (pr.right - pr.left);
            if r.bottom < tbh - 200.0 || r.top > tbh + vh + 200.0 {
                continue;
            }
            if st.is_pdf && st.pages[*idx].bmp.is_none() {
                // Ask the PDF thread to render this page at its displayed
                // width (device px); re-request only if the width changed.
                let wpx = ((pr.right - pr.left) * scale(hwnd)).max(1.0) as u32;
                if st.pdf_req.get(idx).copied() != Some(wpx) {
                    st.pdf_req.insert(*idx, wpx);
                    let gen = st.gen;
                    let page = *idx;
                    // `pdf_send` only takes the channel lock; the render
                    // itself happens on the PDF thread.
                    drop(st);
                    pdf_send(PdfJob::Render { gen, page, width: wpx });
                    st = state().lock().unwrap();
                }
            }
            let pg = &st.pages[*idx];
            if let Some(bmp) = &pg.bmp {
                let c = pt((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                let mut old = Matrix3x2::default();
                rt.GetTransform(&mut old);
                let mut dst = r;
                if !st.is_pdf && st.rot != 0 {
                    let rot = rot_matrix(90.0 * st.rot as f32, c.x, c.y);
                    rt.SetTransform(&mul_m(rot, old));
                    if (st.rot & 1) != 0 {
                        let hw = (r.bottom - r.top) / 2.0;
                        let hh = (r.right - r.left) / 2.0;
                        dst = rect(c.x - hw, c.y - hh, c.x + hw, c.y + hh);
                    }
                }
                rt.DrawBitmap(bmp, Some(&dst), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                rt.SetTransform(&old);
            }
            let anns: Vec<Ann> = st.anns.iter().filter(|a| a.page == *idx).cloned().collect();
            for a in &anns {
                draw_ann(&rt, &dw, &factory, a, r, z);
            }
            if st.drawing {
                if let Some(cur) = &st.cur {
                    if cur.page == *idx {
                        draw_ann(&rt, &dw, &factory, cur, r, z);
                    }
                }
            }
        }
        rt.PopAxisAlignedClip();
        // Empty / error state.
        if st.pages.is_empty() {
            let t = if !st.error.is_empty() {
                st.error.clone()
            } else if st.path.is_empty() {
                "Abra uma imagem ou um PDF (Ctrl+O) ou solte um arquivo aqui.".to_string()
            } else {
                "Abrindo…".to_string()
            };
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.5 } else { 0.0 } });
            if !dark {
                br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.5 });
            }
            let t16 = u16s(&t);
            rt.DrawText(
                &t16,
                &tf_empty,
                &rect(20.0, tbh, cw - 20.0, tbh + vh),
                &br,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        // Toolbar.
        br.SetColor(&if dark { D2D1_COLOR_F { r: 0.17, g: 0.17, b: 0.18, a: 1.0 } } else { D2D1_COLOR_F { r: 0.965, g: 0.965, b: 0.965, a: 1.0 } });
        rt.FillRectangle(&rect(0.0, 0.0, cw, TOOLH), &br);
        br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if dark { 0.6 } else { 0.14 } });
        rt.DrawLine(pt(0.0, TOOLH - 0.5), pt(cw, TOOLH - 0.5), &br, 1.0, None);
        let name = if st.path.is_empty() {
            "Pré-Visualização".to_string()
        } else {
            std::path::Path::new(&st.path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| st.path.clone())
        };
        let mut sub = String::new();
        if st.is_pdf && !st.pages.is_empty() {
            sub = format!("Página {} de {}", current_page(&st, hwnd) + 1, st.pages.len());
        } else if !st.pages.is_empty() {
            sub = format!("{} × {}", st.pages[0].w as i32, st.pages[0].h as i32);
        }
        if !st.fit || !st.pages.is_empty() {
            if !st.pages.is_empty() {
                sub.push_str(&format!("   {}%", (zoom(&st, hwnd) * 100.0).round() as i32));
            }
        }
        // Buttons (glass capsules, unified style).
        st.btns = vec![
            Btn { glyph: 0xE70F, tip: "Marcar", id: B_MARK, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE78C, tip: "Exportar", id: B_EXPORT, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE7AD, tip: "Girar", id: B_ROT, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE71F, tip: "Reduzir", id: B_OUT, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE8A3, tip: "Ampliar", id: B_IN, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE9A6, tip: "Ajustar", id: B_FIT, r: rect(0.0, 0.0, 0.0, 0.0) },
            Btn { glyph: 0xE749, tip: "Imprimir", id: B_PRINT, r: rect(0.0, 0.0, 0.0, 0.0) },
        ];
        let glass = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: D2D_RECT_F, dark: bool| {
            let rad = (r.bottom - r.top) / 2.0;
            for k in (1..=3).rev() {
                br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if dark { 0.10 } else { 0.035 } });
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(r.left - k as f32 * 0.5, r.top + k as f32 * 0.6, r.right + k as f32 * 0.5, r.bottom + k as f32 * 1.1),
                        radiusX: rad + k as f32,
                        radiusY: rad + k as f32,
                    },
                    br,
                );
            }
            br.SetColor(&if dark { D2D1_COLOR_F { r: 0.24, g: 0.24, b: 0.245, a: 1.0 } } else { D2D1_COLOR_F { r: 0.985, g: 0.985, b: 0.985, a: 1.0 } });
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, br);
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.13 } else { 0.0 } });
            if !dark {
                br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.09 });
            }
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rect(r.left + 0.25, r.top + 0.25, r.right - 0.25, r.bottom - 0.25),
                    radiusX: rad - 0.25,
                    radiusY: rad - 0.25,
                },
                br,
                0.5,
                None,
            );
        };
        let mut bx = cw - 8.0;
        let order = [6usize, 1, 2, 0];
        for &k in &order {
            let r = rect(bx - 36.0, 8.0, bx, 44.0);
            glass(&rt, &br, r, dark);
            st.btns[k].r = r;
            bx -= 36.0 + 8.0;
        }
        let cap = rect(bx - 108.0, 8.0, bx, 44.0);
        glass(&rt, &br, cap, dark);
        st.btns[3].r = rect(cap.left + 2.0, 8.0, cap.left + 36.0, 44.0);
        st.btns[5].r = rect(cap.left + 37.0, 8.0, cap.left + 71.0, 44.0);
        st.btns[4].r = rect(cap.left + 72.0, 8.0, cap.left + 106.0, 44.0);
        bx = cap.left - 8.0;
        for i in 0..st.btns.len() {
            let (r, id, glyph) = (st.btns[i].r, st.btns[i].id, st.btns[i].glyph);
            if i as i32 == st.hover_btn || (id == B_MARK && st.markup) {
                br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.12 } else { 0.0 } });
                if !dark {
                    br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.06 });
                }
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 18.0, radiusY: 18.0 }, &br);
            }
            let off = (id == B_ROT && st.is_pdf) || st.pages.is_empty();
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { if off { 0.3 } else { 0.88 } } else { 0.0 } });
            if !dark {
                br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if off { 0.25 } else { 0.8 } });
            }
            let g16 = [glyph];
            rt.DrawText(&g16, &tf_icon, &r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.92 } else { 0.0 } });
        if !dark {
            br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.88 });
        }
        let tx = 96.0f32;
        let name16 = u16s(&name);
        rt.DrawText(&name16, &tf_title, &rect(tx, 8.0, bx - 10.0, 28.0), &br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.5 } else { 0.0 } });
        if !dark {
            br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.5 });
        }
        let sub16 = u16s(&sub);
        rt.DrawText(&sub16, &tf_sub, &rect(tx, 28.0, bx - 10.0, 46.0), &br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        // Markup bar.
        st.mbtns.clear();
        if st.markup {
            br.SetColor(&if dark { D2D1_COLOR_F { r: 0.21, g: 0.21, b: 0.22, a: 1.0 } } else { D2D1_COLOR_F { r: 0.93, g: 0.93, b: 0.94, a: 1.0 } });
            rt.FillRectangle(&rect(0.0, TOOLH, cw, TOOLH + MB), &br);
            br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if dark { 0.6 } else { 0.12 } });
            rt.DrawLine(pt(0.0, TOOLH + MB - 0.5), pt(cw, TOOLH + MB - 0.5), &br, 1.0, None);
            let tools: [(i32, u16); 8] = [
                (T_PEN, 0xE76D),
                (T_HILITE, 0xE7E6),
                (T_RECT, 0xE739),
                (T_OVAL, 0xEA3A),
                (T_ARROW, 0xE72A),
                (T_TEXT, 0xE8D2),
                (T_SIGN, 0xEE56),
                (T_CROP, 0xE7A8),
            ];
            let mut x = 14.0f32;
            let cy = TOOLH + MB / 2.0;
            for (tool, glyph) in tools {
                if tool == T_CROP && st.is_pdf {
                    continue;
                }
                let r = rect(x, cy - 14.0, x + 32.0, cy + 14.0);
                if st.tool == tool {
                    br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.18 } else { 0.0 } });
                    if !dark {
                        br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.10 });
                    }
                    rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 6.0, radiusY: 6.0 }, &br);
                }
                br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.85 } else { 0.0 } });
                if !dark {
                    br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.75 });
                }
                let g16 = [glyph];
                rt.DrawText(&g16, &tf_icon, &r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                st.mbtns.push(MBtn { kind: 0, arg: tool, r });
                x += 36.0;
            }
            x += 14.0;
            for i in 0..7 {
                let c = pt(x + 11.0, cy);
                br.SetColor(&COLORS[i]);
                rt.FillEllipse(&D2D1_ELLIPSE { point: c, radiusX: 9.0, radiusY: 9.0 }, &br);
                br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.3 } else { 0.0 } });
                if !dark {
                    br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.25 });
                }
                rt.DrawEllipse(&D2D1_ELLIPSE { point: c, radiusX: 9.0, radiusY: 9.0 }, &br, 1.0, None);
                if i == st.color {
                    br.SetColor(&D2D1_COLOR_F { r: 0.04, g: 0.52, b: 1.0, a: 1.0 });
                    rt.DrawEllipse(&D2D1_ELLIPSE { point: c, radiusX: 12.5, radiusY: 12.5 }, &br, 2.0, None);
                }
                st.mbtns.push(MBtn { kind: 1, arg: i as i32, r: rect(x, cy - 12.0, x + 22.0, cy + 12.0) });
                x += 28.0;
            }
            x += 14.0;
            let u = rect(x, cy - 14.0, x + 32.0, cy + 14.0);
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { if st.anns.is_empty() { 0.3 } else { 0.85 } } else { 0.0 } });
            if !dark {
                br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: if st.anns.is_empty() { 0.25 } else { 0.75 } });
            }
            let ug = [0xE7A7u16];
            rt.DrawText(&ug, &tf_icon, &u, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            st.mbtns.push(MBtn { kind: 2, arg: 0, r: u });
            if st.tool == T_SIGN {
                let tip = if st.sign.is_empty() || st.sign_capture {
                    "Desenhe a assinatura na página; ela fica guardada."
                } else {
                    "Clique na página para pôr a assinatura. Botão direito: desenhar outra."
                };
                br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if dark { 0.55 } else { 0.0 } });
                if !dark {
                    br.SetColor(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.55 });
                }
                let tip16 = u16s(tip);
                rt.DrawText(&tip16, &tf_sub, &rect(u.right + 16.0, TOOLH, cw - 100.0, TOOLH + MB), &br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            }
            let ok = rect(cw - 84.0, cy - 13.0, cw - 14.0, cy + 13.0);
            br.SetColor(&D2D1_COLOR_F { r: 0.04, g: 0.52, b: 1.0, a: 1.0 });
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ok, radiusX: 6.0, radiusY: 6.0 }, &br);
            br.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
            let ok16 = [b'O' as u16, b'K' as u16];
            rt.DrawText(&ok16, &tf_empty, &ok, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            st.mbtns.push(MBtn { kind: 3, arg: 0, r: ok });
        }
        if let Err(e) = rt.EndDraw(None, None) {
            if e.code().0 == 0x8899000C_u32 as i32 {
                drop_res(&mut st);
            }
        }
    }
    let _ = sc;
}

// ---------- window procedure ----------

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn save_foto_png(hwnd: HWND) {
    let st = state().lock().unwrap();
    let bmp = match st.wic_bmp.clone() {
        Some(b) => b,
        None => return,
    };
    let wic = match st.wic.clone() {
        Some(w) => w,
        None => return,
    };
    let path = st.foto_path.clone();
    drop(st);
    unsafe {
        let mut w = 0u32;
        let mut h = 0u32;
        if bmp.GetSize(&mut w, &mut h).is_err() {
            return;
        }
        let stream = match wic.CreateStream() {
            Ok(s) => s,
            Err(_) => return,
        };
        let path_w = w16z(&path);
        if stream.InitializeFromFilename(PCWSTR(path_w.as_ptr()), GENERIC_WRITE.0).is_err() {
            return;
        }
        let enc = match wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) {
            Ok(e) => e,
            Err(_) => return,
        };
        if enc.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
            return;
        }
        let mut fe_opt: Option<IWICBitmapFrameEncode> = None;
        if enc.CreateNewFrame(&mut fe_opt, std::ptr::null_mut()).is_err() {
            return;
        }
        let fe = match fe_opt {
            Some(f) => f,
            None => return,
        };
        if fe.Initialize(None).is_err() {
            return;
        }
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        let _ = fe.SetSize(w, h);
        let _ = fe.SetPixelFormat(&mut fmt);
        let _ = fe.WriteSource(&bmp, std::ptr::null());
        let _ = fe.Commit();
        let _ = enc.Commit();
    }
    let _ = hwnd;
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCCALCSIZE => {
            if w.0 != 0 {
                let p = l.0 as *mut NCCALCSIZE_PARAMS;
                let top = (*p).rgrc[0].top;
                let r = DefWindowProcW(hwnd, m, w, l);
                (*p).rgrc[0].top = top;
                if IsZoomed(hwnd).as_bool() {
                    let dpi = GetDpiForWindow(hwnd);
                    (*p).rgrc[0].top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                }
                return r;
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_NCHITTEST => {
            let r = DefWindowProcW(hwnd, m, w, l);
            if r.0 as u32 != HTCLIENT {
                return r;
            }
            let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: ((l.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut p);
            let s = scale(hwnd);
            let x = p.x as f32 / s;
            let y = p.y as f32 / s;
            if !IsZoomed(hwnd).as_bool() && p.y < (5.0 * s) as i32 {
                return LRESULT(HTTOP as isize);
            }
            let tbh = tb(&state().lock().unwrap());
            if y >= tbh || x < 84.0 {
                return LRESULT(HTCLIENT as isize);
            }
            for b in &state().lock().unwrap().btns {
                if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                    return LRESULT(HTCLIENT as isize);
                }
            }
            LRESULT(HTCAPTION as isize)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            paint(hwnd);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let mut st = state().lock().unwrap();
            if let Some(hrt) = st.hrt.clone() {
                let wpx = (l.0 as u32 & 0xFFFF) as u32;
                let hpx = ((l.0 as u32 >> 16) & 0xFFFF) as u32;
                let _ = hrt.Resize(&D2D_SIZE_U { width: wpx, height: hpx });
            }
            drop(st);
            let mut st = state().lock().unwrap();
            clamp_scroll(&mut st, hwnd);
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = l.0 as *const RECT;
            let _ = SetWindowPos(
                hwnd,
                None,
                (*r).left,
                (*r).top,
                (*r).right - (*r).left,
                (*r).bottom - (*r).top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if let Some(hrt) = state().lock().unwrap().hrt.clone() {
                let _ = hrt.SetDpi((w.0 as u32 >> 16) as f32, (w.0 as u32 >> 16) as f32);
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PV_INFO => {
            let boxed = unsafe { Box::from_raw(l.0 as *mut PdfInfo) };
            let mut st = state().lock().unwrap();
            if boxed.gen == st.gen && st.is_pdf {
                if !boxed.error.is_empty() {
                    st.error = boxed.error;
                } else {
                    st.pages = boxed
                        .sizes
                        .iter()
                        .map(|&(w, h)| Page { w, h, bmp: None })
                        .collect();
                    st.pdf_req.clear();
                }
            }
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PV_PAGE => {
            let boxed = unsafe { Box::from_raw(l.0 as *mut PdfPageResult) };
            let mut st = state().lock().unwrap();
            if boxed.gen == st.gen && st.is_pdf && boxed.page < st.pages.len() {
                let rt = st.rt.clone();
                let bmp = rt.and_then(|r| make_bitmap(&r, boxed.w, boxed.h, &boxed.px));
                st.pages[boxed.page].bmp = bmp;
            }
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_PV_ASK => {
            open_dialog(hwnd);
            LRESULT(0)
        }
        WM_PV_COMMIT_TEXT => {
            let mut st = state().lock().unwrap();
            commit_text(&mut st);
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == 1 {
                // Screenshot mode: save the rendered window as PNG and close.
                paint(hwnd);
                save_foto_png(hwnd);
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = (w.0 as i32 >> 16) as i16 as i32;
            let mut st = state().lock().unwrap();
            if m == WM_MOUSEHWHEEL {
                st.sx += -(delta as f32) * 0.5;
            } else {
                st.sy += -(delta as f32) * 0.5;
            }
            clamp_scroll(&mut st, hwnd);
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let sc = scale(hwnd);
            let x = px as f32 / sc;
            let y = py as f32 / sc;
            let mut st = state().lock().unwrap();
            // Toolbar buttons.
            if y < TOOLH {
                for b in &st.btns {
                    if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                        let id = b.id;
                        drop(st);
                        action(hwnd, id);
                        return LRESULT(0);
                    }
                }
            }
            // Markup bar buttons.
            if st.markup && y >= TOOLH && y < TOOLH + MB {
                for b in st.mbtns.clone() {
                    if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                        match b.kind {
                            0 => {
                                if st.tool == T_SIGN && b.arg != T_SIGN {
                                    end_sign_capture(&mut st);
                                }
                                st.tool = b.arg;
                            }
                            1 => st.color = b.arg as usize,
                            2 => {
                                if !st.anns.is_empty() {
                                    st.anns.pop();
                                    st.dirty = true;
                                }
                            }
                            3 => {
                                drop(st);
                                set_markup(hwnd, false);
                                return LRESULT(0);
                            }
                            _ => {}
                        }
                        drop(st);
                        invalidate(hwnd);
                        return LRESULT(0);
                    }
                }
            }
            if st.markup && y > tb(&st) {
                commit_text(&mut st);
                let (pg, at) = page_at(&st, hwnd, x, y);
                if st.tool == T_TEXT {
                    drop(st);
                    start_text(hwnd, pg, at, x, y - 10.0);
                    return LRESULT(0);
                }
                if st.tool == T_SIGN && !st.sign.is_empty() && !st.sign_capture {
                    // Stamp the saved signature on the page.
                    let sw = 120.0f32;
                    for s in st.sign.clone() {
                        let mut a = Ann { page: pg.max(0) as usize, tool: T_SIGN, col: COLORS[0], pts: Vec::new(), text: String::new() };
                        for q in s {
                            a.pts.push(pt(at.x + q.x * sw, at.y + q.y * sw - sw * 0.15));
                        }
                        st.anns.push(a);
                    }
                    st.dirty = true;
                    drop(st);
                    invalidate(hwnd);
                    return LRESULT(0);
                }
                if pg >= 0 {
                    if st.tool == T_SIGN && !st.sign_capture {
                        st.sign_capture = true;
                        st.sign_from = st.anns.len();
                    }
                    let col = if st.tool == T_SIGN {
                        COLORS[0]
                    } else if st.tool == T_HILITE && st.color == 0 {
                        COLORS[3]
                    } else {
                        COLORS[st.color]
                    };
                    st.cur = Some(Ann { page: pg as usize, tool: st.tool, col, pts: vec![at], text: String::new() });
                    st.drawing = true;
                    st.drag_at = POINT { x: px, y: py };
                    st.drag_sx = st.sx;
                    st.drag_sy = st.sy;
                }
            } else if y > tb(&st) && !st.pages.is_empty() {
                st.dragging = true;
                st.drag_at = POINT { x: px, y: py };
                st.drag_sx = st.sx;
                st.drag_sy = st.sy;
                let _ = SetCapture(hwnd);
            }
            drop(st);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let sc = scale(hwnd);
            let x = px as f32 / sc;
            let y = py as f32 / sc;
            let mut st = state().lock().unwrap();
            let mut hover = -1;
            if y < TOOLH {
                for (i, b) in st.btns.iter().enumerate() {
                    if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                        hover = i as i32;
                    }
                }
            }
            if hover != st.hover_btn {
                st.hover_btn = hover;
                drop(st);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if st.drawing {
                let (pg, at) = page_at(&st, hwnd, x, y);
                if let Some(cur) = &mut st.cur {
                    if pg == cur.page as i32 {
                        match cur.tool {
                            T_PEN | T_HILITE | T_SIGN => cur.pts.push(at),
                            _ => {
                                if cur.pts.len() == 1 {
                                    cur.pts.push(at);
                                } else {
                                    *cur.pts.last_mut().unwrap() = at;
                                }
                            }
                        }
                    }
                }
                drop(st);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if st.dragging {
                st.sx = st.drag_sx - (px - st.drag_at.x) as f32 / sc;
                st.sy = st.drag_sy - (py - st.drag_at.y) as f32 / sc;
                clamp_scroll(&mut st, hwnd);
                drop(st);
                invalidate(hwnd);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut st = state().lock().unwrap();
            if st.hover_btn >= 0 {
                st.hover_btn = -1;
                drop(st);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut st = state().lock().unwrap();
            if st.drawing {
                st.drawing = false;
                if let Some(cur) = st.cur.take() {
                    if cur.tool == T_CROP {
                        if cur.pts.len() >= 2 {
                            let (a, b) = (cur.pts[0], *cur.pts.last().unwrap());
                            apply_crop(&mut st, a, b);
                        }
                    } else if cur.tool == T_SIGN && st.sign_capture {
                        // Keep the strokes; EndSignCapture saves them when
                        // the tool changes or markup closes.
                        st.anns.push(cur);
                    } else {
                        st.anns.push(cur);
                        st.dirty = true;
                    }
                }
                drop(st);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if st.dragging {
                st.dragging = false;
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mut st = state().lock().unwrap();
            if st.markup && st.tool == T_SIGN {
                st.sign.clear();
                st.sign_capture = false;
                drop(st);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let tbh = tb(&state().lock().unwrap());
            if (py as f32 / scale(hwnd)) <= tbh || state().lock().unwrap().markup {
                return LRESULT(0);
            }
            // Double-click toggles fit zoom.
            let mut st = state().lock().unwrap();
            if st.fit {
                let z = zoom(&st, hwnd) * 2.0;
                set_zoom(&mut st, hwnd, z, None);
            } else {
                st.fit = true;
                st.sx = 0.0;
                st.sy = 0.0;
                clamp_scroll(&mut st, hwnd);
            }
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (l.0 as u32 & 0xFFFF) as u32 == HTCLIENT {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let y = p.y as f32 / scale(hwnd);
                let st = state().lock().unwrap();
                let cursor = if y > tb(&st) && !st.pages.is_empty() {
                    if st.markup {
                        if st.tool == T_TEXT { IDC_IBEAM } else { IDC_CROSS }
                    } else {
                        IDC_HAND
                    }
                } else {
                    IDC_ARROW
                };
                let c = LoadCursorW(None, cursor).unwrap();
                SetCursor(c);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if ctrl {
                match w.0 as u32 {
                    79 => {
                        // Ctrl+O
                        open_dialog(hwnd);
                        return LRESULT(0);
                    }
                    90 => {
                        // Ctrl+Z: undo last annotation
                        let mut st = state().lock().unwrap();
                        if st.markup && !st.anns.is_empty() {
                            st.anns.pop();
                            st.dirty = true;
                            drop(st);
                            invalidate(hwnd);
                        }
                        return LRESULT(0);
                    }
                    65 => {
                        if shift {
                            let on = !state().lock().unwrap().markup;
                            set_markup(hwnd, on);
                            return LRESULT(0);
                        }
                    }
                    _ => {}
                }
            }
            let vk = w.0 as u32;
            let mut st = state().lock().unwrap();
            let (_, vh) = view_size(&st, hwnd);
            match vk {
                v if v == VK_OEM_PLUS.0 as u32 || v == VK_ADD.0 as u32 => {
                    drop(st);
                    action(hwnd, B_IN);
                }
                v if v == VK_OEM_MINUS.0 as u32 || v == VK_SUBTRACT.0 as u32 => {
                    drop(st);
                    action(hwnd, B_OUT);
                }
                v if v == 48 || v == VK_NUMPAD0.0 as u32 => {
                    let z = zoom(&st, hwnd);
                    let _ = z;
                    set_zoom(&mut st, hwnd, 1.0, None);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_LEFT.0 as u32 => {
                    drop(st);
                    neighbor(hwnd, -1);
                }
                v if v == VK_RIGHT.0 as u32 => {
                    drop(st);
                    neighbor(hwnd, 1);
                }
                v if v == VK_UP.0 as u32 => {
                    st.sy -= 60.0;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_DOWN.0 as u32 => {
                    st.sy += 60.0;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_SPACE.0 as u32 => {
                    st.sy += if shift { -vh * 0.9 } else { vh * 0.9 };
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_PRIOR.0 as u32 => {
                    st.sy -= vh * 0.9;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_NEXT.0 as u32 => {
                    st.sy += vh * 0.9;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_HOME.0 as u32 => {
                    st.sy = 0.0;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_END.0 as u32 => {
                    let (_, _, th) = layout(&st, hwnd);
                    st.sy = th;
                    clamp_scroll(&mut st, hwnd);
                    drop(st);
                    invalidate(hwnd);
                }
                v if v == VK_ESCAPE.0 as u32 => {
                    if !st.fit {
                        drop(st);
                        action(hwnd, B_FIT);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(l.0 as *mut c_void);
            let n = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            if n > 0 {
                let mut buf = vec![0u16; 512];
                let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                open_path(hwnd, &path);
            }
            DragFinish(hdrop);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?;
        state().lock().unwrap().wic = Some(wic);
        state().lock().unwrap().dw = Some(dw);
        make_fonts(HWND::default());

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("PreVisualizacaoJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mon = MonitorFromPoint(cur, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work_w = mi.rcWork.right - mi.rcWork.left;
        let work_h = mi.rcWork.bottom - mi.rcWork.top;
        let w = (work_w * 7 / 10).min(1400);
        let h = work_h * 8 / 10;
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            w!("PreVisualizacaoJanela"),
            w!("Pré-Visualização"),
            WS_OVERLAPPEDWINDOW,
            mi.rcWork.left + (work_w - w) / 2,
            mi.rcWork.top + (work_h - h) / 2,
            w,
            h,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().hwnd_raw = hwnd.0 as isize;
        let dark = BOOL(if dark_mode() { 1 } else { 0 });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const c_void, 4);
        let _ = SetPropW(hwnd, w!("C_ThemeBarraUnificada"), HANDLE(52 as *mut c_void));
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);

        // Arguments: [--foto <png>] [--lista <file>] [file]
        let mut foto = String::new();
        let mut lista = String::new();
        let mut first: Option<String> = None;
        let mut args = std::env::args_os().skip(1);
        while let Some(a) = args.next() {
            let s = a.to_string_lossy().into_owned();
            if s == "--foto" {
                if let Some(v) = args.next() {
                    foto = v.to_string_lossy().into_owned();
                }
            } else if s == "--lista" {
                if let Some(v) = args.next() {
                    lista = v.to_string_lossy().into_owned();
                }
            } else if first.is_none() {
                first = Some(s);
            }
        }
        if !lista.is_empty() {
            load_list(&lista);
            let _ = DeleteFileW(PCWSTR(w16z(&lista).as_ptr()));
        }
        if !foto.is_empty() {
            state().lock().unwrap().foto_path = foto.clone();
            ensure_rt(hwnd);
            let _ = SetTimer(hwnd, 1, 2500, None);
        }
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = UpdateWindow(hwnd);
        if let Some(f) = first {
            if f != "--foto" {
                open_path(hwnd, &f);
            }
        } else if foto.is_empty() {
            let _ = PostMessageW(hwnd, WM_PV_ASK, WPARAM(0), LPARAM(0));
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
