// c-theme-textedit — plain / rich text editor (macOS TextEdit-like).
//
// Port of `src/textedit/main.cpp` (581 lines). The document surface is a
// real RichEdit 5.0 control (`MSFTEDIT_CLASS`, "RICHEDIT50W") with
// `EM_STREAMIN`/`EM_STREAMOUT` file I/O (plain UTF-8 `.txt` or `.rtf`),
// and the toolbar + ruler are drawn with Direct2D on the main window:
// title row, B/I/U/S pills, colour swatch, clear-format, font / style /
// size popups, alignment segmented control, bullet list, line spacing, and
// a ruler with ticks and markers. Shortcuts: Ctrl+N/O/S/Shift+S/W,
// Ctrl+B/I/U, Ctrl+T (plain/rich toggle, Shift+Ctrl+T), Ctrl+plus/minus
// for the font size.
//
// Honest gaps vs. the original: the context menus (`ctxmenu::ShowItems`,
// the custom dark menu from `src/menu/context_menu.cpp`) are replaced by
// plain Win32 popup menus with the same items; the screenshot mode
// (`--foto`) is real — 1.5 s after showing, the window is captured
// with `PrintWindow` (which includes the RichEdit child, so the PNG
// has better fidelity than the original's offscreen-D2D-only render)
// and saved as PNG via WIC, then the window closes; the traffic-light
// gloss and the unified-bar helpers (`semaforo`, `app2d`) come from
// the C++ `src/shell` tree and are drawn here as plain ellipses / a
// plain frameless title row.

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, GENERIC_WRITE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, LoadLibraryW};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::WindowsAndMessaging::*;

const TBAR: f32 = 40.0;
const G_TITLE: f32 = 32.0;
const G_ROW_Y: f32 = 50.0;
const G_RULER0: f32 = 68.0;
const G_RULER1: f32 = 100.0;

const B_FONT: i32 = 1;
#[allow(dead_code)]
const B_SMALLER: i32 = 2;
const B_SIZE: i32 = 3;
#[allow(dead_code)]
const B_BIGGER: i32 = 4;
const B_COLOR: i32 = 5;
const B_BOLD: i32 = 6;
const B_ITALIC: i32 = 7;
const B_UNDER: i32 = 8;
const B_LEFT: i32 = 9;
const B_CENTER: i32 = 10;
const B_RIGHT: i32 = 11;
const B_JUST: i32 = 12;
const B_LIST: i32 = 13;
const B_STRIKE: i32 = 14;
const B_CLEAR: i32 = 15;
const B_STYLE: i32 = 16;
const B_SPACING: i32 = 17;

const SIZE_STEPS: [i32; 12] = [9, 10, 11, 12, 13, 14, 18, 24, 36, 48, 64, 72];

#[derive(Clone, Copy)]
struct Btn {
    id: i32,
    r: D2D_RECT_F,
}

struct State {
    rt: Option<ID2D1HwndRenderTarget>,
    dw: Option<IDWriteFactory>,
    tf_title_g: Option<IDWriteTextFormat>,
    tf_ctl: Option<IDWriteTextFormat>,
    tf_ctl_b: Option<IDWriteTextFormat>,
    tf_ctl_i: Option<IDWriteTextFormat>,
    tf_ruler: Option<IDWriteTextFormat>,
    tf_b: Option<IDWriteTextFormat>,
    tf_i: Option<IDWriteTextFormat>,
    tf_u: Option<IDWriteTextFormat>,
    edit: Option<HWND>,
    path: String,
    plain: bool,
    btns: Vec<Btn>,
    hover: i32,
    spacing: f32,
    hwnd_raw: isize,
    /// `--foto <path>` screenshot destination, if any.
    foto: Option<String>,
}

impl State {
    fn new() -> Self {
        State {
            rt: None,
            dw: None,
            tf_title_g: None,
            tf_ctl: None,
            tf_ctl_b: None,
            tf_ctl_i: None,
            tf_ruler: None,
            tf_b: None,
            tf_i: None,
            tf_u: None,
            edit: None,
            path: String::new(),
            plain: false,
            btns: Vec::new(),
            hover: -1,
            spacing: 1.0,
            hwnd_raw: 0,
            foto: None,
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

/// Encode top-down 32bpp BGRA pixels as PNG with WIC.
fn encode_png_bytes(bgra: &[u8], w: i32, h: i32, path: &str) -> bool {
    unsafe {
        let wic: IWICImagingFactory = match CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
            Ok(f) => f,
            Err(_) => return false,
        };
        let wb = match wic.CreateBitmapFromMemory(w as u32, h as u32, &GUID_WICPixelFormat32bppBGRA, (w * 4) as u32, bgra) {
            Ok(b) => b,
            Err(_) => return false,
        };
        let stream = match wic.CreateStream() {
            Ok(s) => s,
            Err(_) => return false,
        };
        let pw = w16z(path);
        if stream.InitializeFromFilename(PCWSTR(pw.as_ptr()), GENERIC_WRITE.0).is_err() {
            return false;
        }
        let enc = match wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) {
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
        let Some(fe) = fe_opt else {
            return false;
        };
        if fe.Initialize(None).is_err() {
            return false;
        }
        if fe.SetSize(w as u32, h as u32).is_err() {
            return false;
        }
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        if fe.SetPixelFormat(&mut fmt).is_err() {
            return false;
        }
        if fe.WriteSource(&wb, std::ptr::null()).is_err() {
            return false;
        }
        fe.Commit().is_ok() && enc.Commit().is_ok()
    }
}

/// Capture the whole window (including the RichEdit child, via
/// `PrintWindow` with `PW_RENDERFULLCONTENT`) and save it as PNG.
/// Falls back to a screen `BitBlt` of the window rectangle.
fn capture_window_png(hwnd: HWND, path: &str) -> bool {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return false;
        }
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 0 || h <= 0 {
            return false;
        }
        let screen = GetDC(HWND::default());
        if screen.is_invalid() {
            return false;
        }
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        let mut ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool();
        if !ok {
            ok = BitBlt(mem, 0, 0, w, h, screen, rc.left, rc.top, SRCCOPY).is_ok();
        }
        let mut done = false;
        if ok {
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut buf = vec![0u8; (w * h * 4) as usize];
            let lines = GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            if lines == h {
                done = encode_png_bytes(&buf, w, h, path);
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem);
        let _ = ReleaseDC(HWND::default(), screen);
        done
    }
}
fn rgb(r: u32, g: u32, b: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn rgbv(v: u32, a: f32) -> D2D1_COLOR_F {
    rgb((v >> 16) & 255, (v >> 8) & 255, v & 255, a)
}
fn colorf(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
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
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let s = scale(hwnd);
    (r.right as f32 / s, r.bottom as f32 / s)
}
fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}
fn edit_hwnd() -> Option<HWND> {
    state().lock().unwrap().edit
}
fn edit_top(st: &State) -> f32 {
    if st.plain { G_TITLE } else { G_RULER1 }
}

fn send_edit(msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match edit_hwnd() {
        Some(e) => unsafe { SendMessageW(e, msg, w, l) },
        None => LRESULT(0),
    }
}

fn cf2() -> CHARFORMAT2W {
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    cf
}
fn pf2() -> PARAFORMAT2 {
    let mut pf = PARAFORMAT2::default();
    pf.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
    pf
}

// ---------- RichEdit helpers ----------

fn cur_char() -> CHARFORMAT2W {
    let mut cf = cf2();
    cf.Base.dwMask = CFM_ALL2;
    if let Some(e) = edit_hwnd() {
        unsafe {
            let _ = SendMessageW(e, EM_GETCHARFORMAT, WPARAM(SCF_SELECTION as usize), LPARAM(&mut cf as *mut CHARFORMAT2W as isize));
        }
    }
    cf
}
fn cur_para() -> PARAFORMAT2 {
    let mut pf = pf2();
    pf.Base.dwMask = PFM_ALIGNMENT | PFM_NUMBERING;
    if let Some(e) = edit_hwnd() {
        unsafe {
            let _ = SendMessageW(e, EM_GETPARAFORMAT, WPARAM(0), LPARAM(&mut pf as *mut PARAFORMAT2 as isize));
        }
    }
    pf
}
fn set_char(cf: &CHARFORMAT2W) {
    if let Some(e) = edit_hwnd() {
        unsafe {
            let _ = SendMessageW(e, EM_SETCHARFORMAT, WPARAM(SCF_SELECTION as usize), LPARAM(cf as *const CHARFORMAT2W as isize));
            let _ = SetFocus(e);
        }
    }
    let hwnd = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
    invalidate(hwnd);
}
fn toggle(mask: u32, eff: u32) {
    let cf = cur_char();
    let on = (cf.Base.dwMask.0 & mask) != 0 && (cf.Base.dwEffects.0 & eff) != 0;
    let mut n = cf2();
    n.Base.dwMask = CFM_MASK(mask);
    n.Base.dwEffects = CFE_EFFECTS(if on { 0 } else { eff });
    set_char(&n);
}
fn align(a: PARAFORMAT_ALIGNMENT) {
    let mut pf = pf2();
    pf.Base.dwMask = PFM_ALIGNMENT;
    pf.Base.wAlignment = a;
    if let Some(e) = edit_hwnd() {
        unsafe {
            let _ = SendMessageW(e, EM_SETPARAFORMAT, WPARAM(0), LPARAM(&pf as *const PARAFORMAT2 as isize));
            let _ = SetFocus(e);
        }
    }
    let hwnd = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
    invalidate(hwnd);
}
fn size_step(dir: i32) {
    let cf = cur_char();
    let pt = if cf.Base.yHeight > 0 { cf.Base.yHeight / 20 } else { 12 };
    let next = if dir > 0 {
        SIZE_STEPS.iter().copied().find(|&s| s > pt).unwrap_or(72)
    } else {
        SIZE_STEPS.iter().copied().rev().find(|&s| s < pt).unwrap_or(9)
    };
    let mut n = cf2();
    n.Base.dwMask = CFM_SIZE;
    n.Base.yHeight = next * 20;
    set_char(&n);
}

fn apply_theme(hwnd: HWND) {
    let dark = dark_mode();
    let _ = send_edit(
        EM_SETBKGNDCOLOR,
        WPARAM(0),
        LPARAM(if dark { 0x1E1E1E } else { 0xFFFFFF } as isize),
    );
    let mut cf = cf2();
    cf.Base.dwMask = CFM_COLOR;
    cf.Base.crTextColor = COLORREF(if dark { 0xEBEBEB } else { 0x141414 });
    let _ = send_edit(EM_SETCHARFORMAT, WPARAM(SCF_DEFAULT as usize), LPARAM(&cf as *const CHARFORMAT2W as isize));
    let _ = hwnd;
}

fn set_title(hwnd: HWND) {
    let st = state().lock().unwrap();
    let name = if st.path.is_empty() {
        "Sem Título".to_string()
    } else {
        std::path::Path::new(&st.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| st.path.clone())
    };
    let modified = send_edit(EM_GETMODIFY, WPARAM(0), LPARAM(0)).0 != 0;
    let title = if modified { format!("{} — Editado", name) } else { name };
    let t = w16z(&title);
    drop(st);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(t.as_ptr()));
    }
}

fn layout(hwnd: HWND) {
    let st = state().lock().unwrap();
    let edit = match st.edit {
        Some(e) => e,
        None => return,
    };
    let top = edit_top(&st) * scale(hwnd);
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right, r.bottom)
    };
    drop(st);
    unsafe {
        let _ = SetWindowPos(edit, None, 0, top as i32, w, h - top as i32, SWP_NOZORDER);
        let fr = RECT { left: 8, top: 6, right: w - 8, bottom: h - top as i32 - 6 };
        let _ = SendMessageW(edit, EM_SETRECT, WPARAM(0), LPARAM(&fr as *const RECT as isize));
    }
}

// ---------- file I/O (EDITSTREAM) ----------

struct LoadCtx {
    data: Vec<u8>,
    pos: usize,
}
unsafe extern "system" fn load_cb(cookie: usize, pb: *mut u8, cb: i32, pcb: *mut i32) -> u32 {
    let ctx = &mut *(cookie as *mut LoadCtx);
    let n = (ctx.data.len() - ctx.pos).min(cb as usize);
    if n > 0 {
        std::ptr::copy_nonoverlapping(ctx.data.as_ptr().add(ctx.pos), pb, n);
        ctx.pos += n;
    }
    *pcb = n as i32;
    0
}
struct SaveCtx {
    data: Vec<u8>,
}
unsafe extern "system" fn save_cb(cookie: usize, pb: *mut u8, cb: i32, pcb: *mut i32) -> u32 {
    let ctx = &mut *(cookie as *mut SaveCtx);
    let n = cb as usize;
    ctx.data.extend_from_slice(std::slice::from_raw_parts(pb, n));
    *pcb = cb;
    0
}

fn is_rtf(p: &str) -> bool {
    p.rsplit('.').next().map(|e| e.eq_ignore_ascii_case("rtf")).unwrap_or(false)
}

fn load_file(hwnd: HWND, p: &str) -> bool {
    let data = match std::fs::read(p) {
        Ok(d) => d,
        Err(_) => return false,
    };
    let plain = !is_rtf(p);
    let edit = match edit_hwnd() {
        Some(e) => e,
        None => return false,
    };
    let mut ctx = Box::new(LoadCtx { data, pos: 0 });
    let fmt: u32 = if plain { SF_TEXT | SF_USECODEPAGE | (65001 << 16) } else { SF_RTF };
    unsafe {
        let _ = SendMessageW(edit, EM_SETTEXTMODE, WPARAM(if plain { TM_PLAINTEXT.0 as usize } else { TM_RICHTEXT.0 as usize }), LPARAM(0));
        let es = EDITSTREAM {
            dwCookie: &mut *ctx as *mut LoadCtx as usize,
            dwError: 0,
            pfnCallback: Some(load_cb),
        };
        let _ = SendMessageW(edit, EM_STREAMIN, WPARAM(fmt as usize), LPARAM(&es as *const EDITSTREAM as isize));
        let _ = SendMessageW(edit, EM_SETMODIFY, WPARAM(0), LPARAM(0));
    }
    drop(ctx);
    {
        let mut st = state().lock().unwrap();
        st.path = p.to_string();
        st.plain = plain;
    }
    apply_theme(hwnd);
    layout(hwnd);
    set_title(hwnd);
    true
}

fn save_to(hwnd: HWND, p: &str) -> bool {
    let edit = match edit_hwnd() {
        Some(e) => e,
        None => return false,
    };
    let rtf = is_rtf(p);
    let mut ctx = Box::new(SaveCtx { data: Vec::new() });
    let fmt: u32 = if rtf { SF_RTF } else { SF_TEXT | SF_USECODEPAGE | (65001 << 16) };
    let ok = unsafe {
        let es = EDITSTREAM {
            dwCookie: &mut *ctx as *mut SaveCtx as usize,
            dwError: 0,
            pfnCallback: Some(save_cb),
        };
        let _ = SendMessageW(edit, EM_STREAMOUT, WPARAM(fmt as usize), LPARAM(&es as *const EDITSTREAM as isize));
        std::fs::write(p, &ctx.data).is_ok()
    };
    drop(ctx);
    if ok {
        let mut st = state().lock().unwrap();
        st.path = p.to_string();
        drop(st);
        let _ = send_edit(EM_SETMODIFY, WPARAM(0), LPARAM(0));
        set_title(hwnd);
    }
    ok
}

fn save_as(hwnd: HWND) -> bool {
    let plain = state().lock().unwrap().plain;
    unsafe {
        let dlg: IFileSaveDialog = match CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) {
            Ok(d) => d,
            Err(_) => return false,
        };
        let txt = [COMDLG_FILTERSPEC { pszName: w!("Texto"), pszSpec: w!("*.txt") }];
        let rtf = [
            COMDLG_FILTERSPEC { pszName: w!("Rich Text"), pszSpec: w!("*.rtf") },
            COMDLG_FILTERSPEC { pszName: w!("Texto"), pszSpec: w!("*.txt") },
        ];
        let _ = dlg.SetFileTypes(if plain { &txt } else { &rtf });
        let _ = dlg.SetDefaultExtension(if plain { w!("txt") } else { w!("rtf") });
        let cur = state().lock().unwrap().path.clone();
        let base = if cur.is_empty() {
            "Sem Título".to_string()
        } else {
            std::path::Path::new(&cur)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let b_w = w16z(&base);
        let _ = dlg.SetFileName(PCWSTR(b_w.as_ptr()));
        if dlg.Show(hwnd).is_ok() {
            if let Ok(it) = dlg.GetResult() {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) {
                    let mut len = 0;
                    while *p.0.add(len) != 0 {
                        len += 1;
                    }
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                    CoTaskMemFree(Some(p.0 as *const c_void));
                    return save_to(hwnd, &s);
                }
            }
        }
        false
    }
}

fn save(hwnd: HWND) -> bool {
    let path = state().lock().unwrap().path.clone();
    if path.is_empty() {
        save_as(hwnd)
    } else {
        save_to(hwnd, &path)
    }
}

fn open_dialog(hwnd: HWND) {
    unsafe {
        let dlg: IFileOpenDialog = match CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) {
            Ok(d) => d,
            Err(_) => return,
        };
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("Documentos"), pszSpec: w!("*.rtf;*.txt") },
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
                    if !load_file(hwnd, &s) {
                        let _ = MessageBoxW(hwnd, w!("Não foi possível abrir o documento."), w!("TextEdit"), MB_OK | MB_ICONERROR);
                    }
                }
            }
        }
    }
}

fn can_close(hwnd: HWND) -> bool {
    if send_edit(EM_GETMODIFY, WPARAM(0), LPARAM(0)).0 == 0 {
        return true;
    }
    let st = state().lock().unwrap();
    let name = if st.path.is_empty() {
        "Sem Título".to_string()
    } else {
        std::path::Path::new(&st.path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    drop(st);
    let msg = format!("Deseja salvar as alterações no documento “{}” antes de fechar?", name);
    let m_w = w16z(&msg);
    let r = unsafe { MessageBoxW(hwnd, PCWSTR(m_w.as_ptr()), w!("TextEdit"), MB_YESNOCANCEL | MB_ICONQUESTION) };
    match r {
        MESSAGEBOX_RESULT(6) => save(hwnd), // IDYES
        MESSAGEBOX_RESULT(7) => true,      // IDNO
        _ => false,
    }
}

fn toggle_plain(hwnd: HWND) {
    let edit = match edit_hwnd() {
        Some(e) => e,
        None => return,
    };
    let mut st = state().lock().unwrap();
    if !st.plain {
        let mut buf = [0u16; 0];
        let n = unsafe { GetWindowTextLengthW(edit) } as usize;
        let mut text = vec![0u16; n + 1];
        let _ = buf;
        let got = unsafe { GetWindowTextW(edit, &mut text) } as usize;
        let t = String::from_utf16_lossy(&text[..got]);
        unsafe {
            let _ = SetWindowTextW(edit, w!(""));
            let _ = SendMessageW(edit, EM_SETTEXTMODE, WPARAM(TM_PLAINTEXT.0 as usize), LPARAM(0));
            let t_w = w16z(&t);
            let _ = SetWindowTextW(edit, PCWSTR(t_w.as_ptr()));
        }
        st.plain = true;
    } else {
        let n = unsafe { GetWindowTextLengthW(edit) } as usize;
        let mut text = vec![0u16; n + 1];
        let got = unsafe { GetWindowTextW(edit, &mut text) } as usize;
        let t = String::from_utf16_lossy(&text[..got]);
        unsafe {
            let _ = SetWindowTextW(edit, w!(""));
            let _ = SendMessageW(edit, EM_SETTEXTMODE, WPARAM(TM_RICHTEXT.0 as usize), LPARAM(0));
            let t_w = w16z(&t);
            let _ = SetWindowTextW(edit, PCWSTR(t_w.as_ptr()));
        }
        st.plain = false;
    }
    if !st.path.is_empty() {
        let p = st.path.clone();
        let plain = st.plain;
        let mut new_p = p.clone();
        if let Some(dot) = new_p.rfind('.') {
            new_p.truncate(dot);
            new_p.push_str(if plain { ".txt" } else { ".rtf" });
        }
        st.path = new_p;
    }
    let _ = send_edit(EM_SETMODIFY, WPARAM(1), LPARAM(0));
    drop(st);
    layout(hwnd);
    set_title(hwnd);
    invalidate(hwnd);
}

// ---------- popup menus ----------

fn track_menu(hwnd: HWND, x: i32, y: i32, items: &[(i32, &str, bool)]) -> i32 {
    unsafe {
        let menu = match CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => return 0,
        };
        for (id, label, checked) in items {
            if *label == "-" {
                let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(MF_SEPARATOR.0), 0, PCWSTR::null());
                continue;
            }
            let w = w16z(label);
            let mut flags = MF_STRING.0;
            if *checked {
                flags |= MF_CHECKED.0;
            }
            let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(flags), *id as usize, PCWSTR(w.as_ptr()));
        }
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN, x, y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        cmd.0
    }
}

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

fn font_menu(hwnd: HWND, scr: POINT) {
    let fonts = ["Helvetica", "SF Pro Text", "Arial", "Georgia", "Times New Roman", "Courier New", "Menlo", "Segoe UI", "Verdana"];
    let cf = cur_char();
    let cur_face = String::from_utf16_lossy(&cf.Base.szFaceName).trim_end_matches('\0').to_string();
    let dw = state().lock().unwrap().dw.clone();
    let mut items: Vec<(i32, String, bool)> = Vec::new();
    let mut id = 1;
    for f in fonts {
        let available = dw.as_ref().map(|d| has_font(d, f)).unwrap_or(true);
        if available {
            items.push((id, f.to_string(), cur_face.eq_ignore_ascii_case(f)));
        }
        id += 1;
    }
    let refs: Vec<(i32, &str, bool)> = items.iter().map(|(i, s, c)| (*i, s.as_str(), *c)).collect();
    let c = track_menu(hwnd, scr.x, scr.y, &refs);
    if c > 0 {
        let mut n = cf2();
        n.Base.dwMask = CFM_FACE;
        let face = fonts[(c - 1) as usize];
        let fw: Vec<u16> = face.encode_utf16().collect();
        n.Base.szFaceName[..fw.len()].copy_from_slice(&fw);
        set_char(&n);
    }
}

fn color_menu(hwnd: HWND, scr: POINT) {
    let cols: [(&str, u32); 10] = [
        ("Automática", 0xFFFFFFFF),
        ("Preto", 0x000000),
        ("Cinza", 0x938E8E),
        ("Vermelho", 0x303BFF),
        ("Laranja", 0x0095FF),
        ("Amarelo", 0x00CCFF),
        ("Verde", 0x59C734),
        ("Azul", 0xFF7A00),
        ("Roxo", 0xDE52AF),
        ("Rosa", 0x552DFF),
    ];
    let mut items: Vec<(i32, String, bool)> = Vec::new();
    for (i, (name, _)) in cols.iter().enumerate() {
        items.push((i as i32 + 1, name.to_string(), false));
        if i == 0 {
            items.push((0, "-".to_string(), false));
        }
    }
    let refs: Vec<(i32, &str, bool)> = items.iter().map(|(i, s, c)| (*i, s.as_str(), *c)).collect();
    let c = track_menu(hwnd, scr.x, scr.y, &refs);
    if c > 0 {
        let mut n = cf2();
        n.Base.dwMask = CFM_COLOR;
        let col = cols[(c - 1) as usize].1;
        if col == 0xFFFFFFFF {
            n.Base.dwEffects = CFE_AUTOCOLOR;
        } else {
            // Stored as 0xBBGGRR (COLORREF layout).
            n.Base.crTextColor = COLORREF(col);
        }
        set_char(&n);
    }
}

fn style_menu(hwnd: HWND, scr: POINT) {
    let cf = cur_char();
    let b = (cf.Base.dwMask.0 & CFM_BOLD.0) != 0 && (cf.Base.dwEffects.0 & CFE_BOLD.0) != 0;
    let it = (cf.Base.dwMask.0 & CFM_ITALIC.0) != 0 && (cf.Base.dwEffects.0 & CFE_ITALIC.0) != 0;
    let cur = if b && it { 4 } else if it { 3 } else if b { 2 } else { 1 };
    let items = [
        (1, "Normal", cur == 1),
        (2, "Negrito", cur == 2),
        (3, "Itálico", cur == 3),
        (4, "Negrito Itálico", cur == 4),
    ];
    let c = track_menu(hwnd, scr.x, scr.y, &items);
    if c > 0 {
        let mut n = cf2();
        n.Base.dwMask = CFM_BOLD | CFM_ITALIC;
        n.Base.dwEffects = (if c == 2 || c == 4 { CFE_BOLD } else { CFE_EFFECTS(0) }) | (if c >= 3 { CFE_ITALIC } else { CFE_EFFECTS(0) });
        set_char(&n);
    }
}

fn size_menu(hwnd: HWND, scr: POINT) {
    let cf = cur_char();
    let pt = if cf.Base.yHeight > 0 { cf.Base.yHeight / 20 } else { 12 };
    let items: Vec<(i32, String, bool)> = SIZE_STEPS
        .iter()
        .enumerate()
        .map(|(i, s)| (i as i32 + 1, s.to_string(), *s == pt))
        .collect();
    let refs: Vec<(i32, &str, bool)> = items.iter().map(|(i, s, c)| (*i, s.as_str(), *c)).collect();
    let c = track_menu(hwnd, scr.x, scr.y, &refs);
    if c > 0 {
        let mut n = cf2();
        n.Base.dwMask = CFM_SIZE;
        n.Base.yHeight = SIZE_STEPS[(c - 1) as usize] * 20;
        set_char(&n);
    }
}

fn spacing_menu(hwnd: HWND, scr: POINT) {
    let v = [1.0f32, 1.15, 1.5, 2.0];
    let cur = state().lock().unwrap().spacing;
    let items: Vec<(i32, String, bool)> = v
        .iter()
        .enumerate()
        .map(|(i, x)| (i as i32 + 1, if i == 1 { format!("{:.2}", x) } else { format!("{:.1}", x) }, cur == *x))
        .collect();
    let refs: Vec<(i32, &str, bool)> = items.iter().map(|(i, s, c)| (*i, s.as_str(), *c)).collect();
    let c = track_menu(hwnd, scr.x, scr.y, &refs);
    if c > 0 {
        state().lock().unwrap().spacing = v[(c - 1) as usize];
        let mut n = pf2();
        n.Base.dwMask = PFM_LINESPACING;
        n.bLineSpacingRule = 5;
        n.dyLineSpacing = (v[(c - 1) as usize] * 20.0).round() as i32;
        let _ = send_edit(EM_SETPARAFORMAT, WPARAM(0), LPARAM(&n as *const PARAFORMAT2 as isize));
        if let Some(e) = edit_hwnd() {
            unsafe {
                let _ = SetFocus(e);
            }
        }
        let hwnd2 = HWND(state().lock().unwrap().hwnd_raw as *mut c_void);
        invalidate(hwnd2);
    }
}

fn action(hwnd: HWND, id: i32, scr: POINT) {
    match id {
        B_FONT => font_menu(hwnd, scr),
        B_COLOR => color_menu(hwnd, scr),
        B_BOLD => toggle(CFM_BOLD.0, CFE_BOLD.0),
        B_ITALIC => toggle(CFM_ITALIC.0, CFE_ITALIC.0),
        B_UNDER => toggle(CFM_UNDERLINE.0, CFE_UNDERLINE.0),
        B_LEFT => align(PFA_LEFT),
        B_CENTER => align(PFA_CENTER),
        B_RIGHT => align(PFA_RIGHT),
        B_JUST => align(PFA_JUSTIFY),
        B_STRIKE => toggle(CFM_STRIKEOUT.0, CFE_STRIKEOUT.0),
        B_CLEAR => {
            let mut n = cf2();
            n.Base.dwMask = CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_COLOR;
            n.Base.dwEffects = CFE_AUTOCOLOR;
            set_char(&n);
        }
        B_STYLE => style_menu(hwnd, scr),
        B_SIZE => size_menu(hwnd, scr),
        B_SPACING => spacing_menu(hwnd, scr),
        B_LIST => {
            let pf = cur_para();
            let mut n = pf2();
            n.Base.dwMask = PFM_NUMBERING | PFM_OFFSET;
            n.Base.wNumbering = if pf.Base.wNumbering.0 != 0 { PARAFORMAT_NUMBERING(0) } else { PFN_BULLET };
            n.Base.dxOffset = if n.Base.wNumbering.0 != 0 { 360 } else { 0 };
            let _ = send_edit(EM_SETPARAFORMAT, WPARAM(0), LPARAM(&n as *const PARAFORMAT2 as isize));
            if let Some(e) = edit_hwnd() {
                unsafe {
                    let _ = SetFocus(e);
                }
            }
            invalidate(hwnd);
        }
        _ => {}
    }
}

// ---------- fonts / paint ----------

fn make_fmt(dw: &IDWriteFactory, fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT, style: DWRITE_FONT_STYLE, align: DWRITE_TEXT_ALIGNMENT) -> Option<IDWriteTextFormat> {
    let fam_w = w16z(fam);
    unsafe {
        let f = dw
            .CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                weight,
                style,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
            .ok()?;
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        Some(f)
    }
}

fn make_fonts() {
    let mut st = state().lock().unwrap();
    let dw = match st.dw.clone() {
        Some(d) => d,
        None => return,
    };
    let fam = if has_font(&dw, "SF Pro Text") { "SF Pro Text" } else { "Segoe UI" };
    st.tf_title_g = make_fmt(&dw, fam, 13.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_ctl = make_fmt(&dw, fam, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_ctl_b = make_fmt(&dw, fam, 12.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_ctl_i = make_fmt(&dw, fam, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_ruler = make_fmt(&dw, fam, 9.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING);
    st.tf_b = make_fmt(&dw, "Georgia", 14.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_i = make_fmt(&dw, "Georgia", 14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_ITALIC, DWRITE_TEXT_ALIGNMENT_CENTER);
    st.tf_u = make_fmt(&dw, "Georgia", 14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
}

fn ensure_rt(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.rt.is_some() {
        return;
    }
    let dpi = unsafe { GetDpiForWindow(hwnd) as f32 };
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right.max(1), r.bottom.max(1))
    };
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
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
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

fn paint(hwnd: HWND) {
    ensure_rt(hwnd);
    let mut st = state().lock().unwrap();
    if st.dw.is_none() {
        if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
            st.dw = Some(dw);
            drop(st);
            make_fonts();
            st = state().lock().unwrap();
        } else {
            return;
        }
    }
    if st.tf_ctl.is_none() {
        drop(st);
        make_fonts();
        st = state().lock().unwrap();
    }
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    let (tf_title_g, tf_ctl, tf_ctl_b, tf_ctl_i, tf_ruler, tf_b, tf_i, tf_u) = match (
        st.tf_title_g.clone(),
        st.tf_ctl.clone(),
        st.tf_ctl_b.clone(),
        st.tf_ctl_i.clone(),
        st.tf_ruler.clone(),
        st.tf_b.clone(),
        st.tf_i.clone(),
        st.tf_u.clone(),
    ) {
        (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f), Some(g), Some(h)) => (a, b, c, d, e, f, g, h),
        _ => return,
    };
    let dark = dark_mode();
    let (sw, _) = client_size(hwnd);
    let plain = st.plain;
    let hover = st.hover;
    let spacing = st.spacing;
    let bg = if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) };
    let text = if dark { rgb(235, 235, 235, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let pill = if dark { colorf(1.0, 1.0, 1.0, 0.10) } else { colorf(0.0, 0.0, 0.0, 0.075) };
    let gray = if dark { rgb(160, 160, 165, 1.0) } else { rgb(120, 120, 124, 1.0) };
    let sep = if dark { colorf(1.0, 1.0, 1.0, 0.10) } else { colorf(0.0, 0.0, 0.0, 0.10) };
    let cf = cur_char();
    let pf = cur_para();
    let factory = match unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) } {
        Ok(f) => f,
        Err(_) => return,
    };
    st.btns.clear();
    unsafe {
        rt.BeginDraw();
        let mut br = rt.CreateSolidColorBrush(&colorf(0.0, 0.0, 0.0, 1.0), None).unwrap();
        rt.Clear(Some(&bg));
        let fill = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: D2D_RECT_F, c: D2D1_COLOR_F, rad: f32| {
            br.SetColor(&c);
            if rad > 0.0 {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, br);
            } else {
                rt.FillRectangle(&r, br);
            }
        };
        let draw_text = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            br.SetColor(&c);
            let t16 = u16s(t);
            rt.DrawText(&t16, f, &r, br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        };
        // Traffic lights.
        let fill_c = [colorf(1.0, 0.373, 0.345, 1.0), colorf(0.996, 0.737, 0.180, 1.0), colorf(0.157, 0.784, 0.251, 1.0)];
        for k in 0..3 {
            let cx = 19.0 + k as f32 * 23.0;
            let cy = 16.0;
            br.SetColor(&fill_c[k]);
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.0, radiusY: 7.0 }, &br);
        }
        // Doc icon + title.
        let x = 88.0f32;
        let cy = 16.0f32;
        let ic = rect(x, cy - 8.0, x + 12.0, cy + 8.0);
        fill(&rt, &br, ic, if dark { rgb(230, 230, 230, 1.0) } else { rgb(250, 250, 250, 1.0) }, 1.5);
        br.SetColor(&if dark { colorf(1.0, 1.0, 1.0, 0.4) } else { colorf(0.0, 0.0, 0.0, 0.35) });
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ic, radiusX: 1.5, radiusY: 1.5 }, &br, 0.75, None);
        for i in 0..4 {
            fill(&rt, &br, rect(x + 2.5, cy - 4.5 + i as f32 * 3.0, x + 9.5, cy - 3.8 + i as f32 * 3.0), rgb(120, 120, 120, 1.0), 0.0);
        }
        let mut title_buf = [0u16; 512];
        let tn = GetWindowTextW(hwnd, &mut title_buf);
        let title = String::from_utf16_lossy(&title_buf[..tn as usize]);
        draw_text(&rt, &br, &title, &tf_title_g, rect(x + 18.0, 0.0, sw - 20.0, G_TITLE), if dark { colorf(1.0, 1.0, 1.0, 0.55) } else { colorf(0.0, 0.0, 0.0, 0.55) });
        if plain {
            fill(&rt, &br, rect(0.0, G_TITLE - 0.5, sw, G_TITLE), sep, 0.0);
            let _ = rt.EndDraw(None, None);
            return;
        }
        let y0 = G_ROW_Y - 10.0;
        let y1 = G_ROW_Y + 10.0;
        // B/I/U/S pills.
        let on = [
            (cf.Base.dwMask.0 & CFM_BOLD.0) != 0 && (cf.Base.dwEffects.0 & CFE_BOLD.0) != 0,
            (cf.Base.dwMask.0 & CFM_ITALIC.0) != 0 && (cf.Base.dwEffects.0 & CFE_ITALIC.0) != 0,
            (cf.Base.dwMask.0 & CFM_UNDERLINE.0) != 0 && (cf.Base.dwEffects.0 & CFE_UNDERLINE.0) != 0,
            (cf.Base.dwMask.0 & CFM_STRIKEOUT.0) != 0 && (cf.Base.dwEffects.0 & CFE_STRIKEOUT.0) != 0,
        ];
        let lab = ["B", "I", "U", "S"];
        let fm = [&tf_b, &tf_i, &tf_u, &tf_ctl];
        let ids = [B_BOLD, B_ITALIC, B_UNDER, B_STRIKE];
        fill(&rt, &br, rect(8.0, y0, 93.0, y1), pill, 6.0);
        for i in 0..4 {
            let c = rect(8.0 + i as f32 * 21.25, y0, 8.0 + (i as f32 + 1.0) * 21.25, y1);
            if on[i] {
                fill(&rt, &br, rect(c.left + 2.0, y0 + 2.0, c.right - 2.0, y1 - 2.0), if dark { colorf(1.0, 1.0, 1.0, 0.22) } else { colorf(0.0, 0.0, 0.0, 0.14) }, 4.0);
            }
            draw_text(&rt, &br, lab[i], fm[i], c, text);
            if i == 2 {
                fill(&rt, &br, rect(c.left + 7.5, G_ROW_Y + 5.5, c.right - 7.5, G_ROW_Y + 6.3), text, 0.0);
            }
            if i == 3 {
                fill(&rt, &br, rect(c.left + 6.5, G_ROW_Y + 0.2, c.right - 6.5, G_ROW_Y + 1.0), text, 0.0);
            }
            if i > 0 {
                fill(&rt, &br, rect(c.left - 0.5, y0 + 5.0, c.left, y1 - 5.0), sep, 0.0);
            }
            st.btns.push(Btn { id: ids[i], r: c });
        }
        // Colour swatch.
        let cc: u32 = if (cf.Base.dwEffects.0 & CFE_AUTOCOLOR.0) != 0 || (cf.Base.dwMask.0 & CFM_COLOR.0) == 0 {
            if dark { 0xEBEBEB } else { 0x000000 }
        } else {
            cf.Base.crTextColor.0
        };
        let swatch = rect(99.0, y0, 118.0, y1);
        fill(&rt, &br, swatch, rgbv(cc, 1.0), 5.0);
        br.SetColor(&sep);
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: swatch, radiusX: 5.0, radiusY: 5.0 }, &br, 0.5, None);
        st.btns.push(Btn { id: B_COLOR, r: swatch });
        // Clear format.
        let clear_r = rect(123.0, y0, 144.0, y1);
        fill(&rt, &br, clear_r, if dark { colorf(1.0, 1.0, 1.0, 0.06) } else { colorf(1.0, 1.0, 1.0, 1.0) }, 6.0);
        br.SetColor(&sep);
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: clear_r, radiusX: 6.0, radiusY: 6.0 }, &br, 0.75, None);
        draw_text(&rt, &br, "A", &tf_i, clear_r, gray);
        br.SetColor(&rgbv(0xFF3B30, 1.0));
        rt.DrawLine(pt(clear_r.left + 5.0, clear_r.bottom - 4.0), pt(clear_r.right - 5.0, clear_r.top + 4.0), &br, 1.1, None);
        st.btns.push(Btn { id: B_CLEAR, r: clear_r });
        // Popups: font, style, size.
        let chevron = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, x: f32, y: f32, c: D2D1_COLOR_F, updown: bool| {
            br.SetColor(&c);
            if updown {
                rt.DrawLine(pt(x - 3.5, y - 1.5), pt(x, y - 5.0), br, 1.3, None);
                rt.DrawLine(pt(x, y - 5.0), pt(x + 3.5, y - 1.5), br, 1.3, None);
                rt.DrawLine(pt(x - 3.5, y + 1.5), pt(x, y + 5.0), br, 1.3, None);
                rt.DrawLine(pt(x, y + 5.0), pt(x + 3.5, y + 1.5), br, 1.3, None);
            } else {
                rt.DrawLine(pt(x - 4.0, y - 2.0), pt(x, y + 2.0), br, 1.4, None);
                rt.DrawLine(pt(x, y + 2.0), pt(x + 4.0, y - 2.0), br, 1.4, None);
            }
        };
        let face = String::from_utf16_lossy(&cf.Base.szFaceName).trim_end_matches('\0').to_string();
        let face = if face.is_empty() { "Helvetica".to_string() } else { face };
        let popup = |rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, r: D2D_RECT_F, label: &str, chev: &dyn Fn(&ID2D1RenderTarget, &ID2D1SolidColorBrush, f32, f32, D2D1_COLOR_F, bool)| {
            fill(rt, br, r, pill, 6.0);
            draw_text(rt, br, label, &tf_ctl, rect(r.left + 10.0, r.top, r.right - 18.0, r.bottom), text);
            chev(rt, br, r.right - 10.0, G_ROW_Y, text, true);
        };
        popup(&rt, &br, rect(149.0, y0, 228.0, y1), &face, &chevron);
        st.btns.push(Btn { id: B_FONT, r: rect(149.0, y0, 228.0, y1) });
        let b_on = on[0];
        let it_on = on[1];
        let style = if b_on && it_on { "Negrito Itálico" } else if b_on { "Negrito" } else if it_on { "Itálico" } else { "Normal" };
        popup(&rt, &br, rect(234.0, y0, 312.0, y1), style, &chevron);
        st.btns.push(Btn { id: B_STYLE, r: rect(234.0, y0, 312.0, y1) });
        let size_r = rect(318.0, y0, 369.0, y1);
        fill(&rt, &br, size_r, if dark { colorf(1.0, 1.0, 1.0, 0.06) } else { colorf(1.0, 1.0, 1.0, 1.0) }, 6.0);
        br.SetColor(&if dark { colorf(1.0, 1.0, 1.0, 0.18) } else { colorf(0.0, 0.0, 0.0, 0.16) });
        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: size_r, radiusX: 6.0, radiusY: 6.0 }, &br, 0.75, None);
        draw_text(&rt, &br, &(if cf.Base.yHeight > 0 { cf.Base.yHeight / 20 } else { 12 }).to_string(), &tf_ctl, rect(size_r.left + 6.0, size_r.top, size_r.right - 22.0, size_r.bottom), text);
        let a = rect(size_r.right - 21.0, size_r.top + 3.0, size_r.right - 3.0, size_r.bottom - 3.0);
        fill(&rt, &br, a, pill, 4.0);
        chevron(&rt, &br, (a.left + a.right) / 2.0, G_ROW_Y, text, false);
        st.btns.push(Btn { id: B_SIZE, r: size_r });
        // Alignment segmented control.
        let align_r = rect(374.0, y0, 469.0, y1);
        fill(&rt, &br, align_r, pill, 6.0);
        let cur = if pf.Base.wAlignment == PFA_CENTER { 1 } else if pf.Base.wAlignment == PFA_RIGHT { 2 } else if pf.Base.wAlignment == PFA_JUSTIFY { 3 } else { 0 };
        let align_ids = [B_LEFT, B_CENTER, B_RIGHT, B_JUST];
        let aw = (align_r.right - align_r.left) / 4.0;
        for i in 0..4 {
            let c = rect(align_r.left + i as f32 * aw, y0, align_r.left + (i as f32 + 1.0) * aw, y1);
            let is_on = i == cur;
            if is_on {
                fill(&rt, &br, c, rgbv(0x0A84FF, 1.0), 6.0);
            } else if i > 0 && i != cur + 1 {
                fill(&rt, &br, rect(c.left - 0.5, y0 + 5.0, c.left, y1 - 5.0), sep, 0.0);
            }
            let cx = (c.left + c.right) / 2.0;
            let cy = G_ROW_Y;
            br.SetColor(&if is_on { colorf(1.0, 1.0, 1.0, 1.0) } else { text });
            for k in 0..4 {
                let w = if k % 2 == 1 { if i == 3 { 16.0 } else { 10.0 } } else { 16.0 };
                let y = cy - 4.5 + k as f32 * 3.0;
                let x0 = if i == 1 { cx - w / 2.0 } else if i == 2 { cx + 8.0 - w } else { cx - 8.0 };
                rt.DrawLine(pt(x0, y), pt(x0 + w, y), &br, 1.1, None);
            }
            st.btns.push(Btn { id: align_ids[i], r: c });
        }
        // List button.
        let list_r = rect(475.0, y0, 520.0, y1);
        let list_on = pf.Base.wNumbering.0 != 0;
        fill(&rt, &br, list_r, if list_on { if dark { colorf(1.0, 1.0, 1.0, 0.22) } else { colorf(0.0, 0.0, 0.0, 0.14) } } else { pill }, 6.0);
        br.SetColor(&text);
        for i in 0..3 {
            let y = G_ROW_Y - 4.0 + i as f32 * 4.0;
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(list_r.left + 11.0, y), radiusX: 1.1, radiusY: 1.1 }, &br);
            rt.DrawLine(pt(list_r.left + 14.5, y), pt(list_r.left + 23.0, y), &br, 1.1, None);
        }
        chevron(&rt, &br, list_r.right - 11.0, G_ROW_Y, text, false);
        st.btns.push(Btn { id: B_LIST, r: list_r });
        // Spacing.
        let sp_r = rect(525.5, y0, 576.5, y1);
        fill(&rt, &br, sp_r, pill, 6.0);
        draw_text(&rt, &br, &format!("{:.1}", spacing), &tf_ctl, rect(sp_r.left + 6.0, sp_r.top, sp_r.right - 22.0, sp_r.bottom), text);
        chevron(&rt, &br, sp_r.right - 11.5, G_ROW_Y, text, true);
        st.btns.push(Btn { id: B_SPACING, r: sp_r });
        // Hover highlight.
        if hover >= 0 {
            if let Some(b) = st.btns.get(hover as usize) {
                br.SetColor(&if dark { colorf(1.0, 1.0, 1.0, 0.08) } else { colorf(0.0, 0.0, 0.0, 0.05) });
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: b.r, radiusX: 6.0, radiusY: 6.0 }, &br);
            }
        }
        // Ruler.
        fill(&rt, &br, rect(0.0, G_RULER0 - 0.5, sw, G_RULER0), sep, 0.0);
        let tick = if dark { rgb(170, 170, 170, 1.0) } else { rgb(140, 140, 140, 1.0) };
        let x0 = 5.0f32;
        let base = G_RULER1 - 13.0;
        fill(&rt, &br, rect(0.0, base, sw, base + 0.75), tick, 0.0);
        let mut k = 0;
        while x0 + k as f32 * 9.0 < sw {
            let x = x0 + k as f32 * 9.0;
            let h = if k % 8 == 0 { 9.0 } else if k % 4 == 0 { 5.0 } else { 3.0 };
            fill(&rt, &br, rect(x, base, x + 0.75, base + h), tick, 0.0);
            if k % 8 == 0 {
                draw_text(&rt, &br, &(k / 8).to_string(), &tf_ruler, rect(x + 2.0, base + 1.0, x + 30.0, base + 11.0), text);
            }
            k += 1;
        }
        // Ruler markers (decorative, like the original's tab markers).
        br.SetColor(&if dark { rgb(150, 150, 150, 1.0) } else { rgb(110, 110, 110, 1.0) });
        for k in 1..=13 {
            let x = x0 + k as f32 * 36.0 + 1.0;
            if x >= sw - 20.0 {
                break;
            }
            let y = G_RULER0 + 10.0;
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(sink) = g.Open() {
                    sink.BeginFigure(pt(x - 1.0, y - 5.0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(x + 5.0, y));
                    sink.AddLine(pt(x - 1.0, y + 5.0));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    rt.FillGeometry(&g, &br, None);
                }
            }
        }
        fill(&rt, &br, rect(x0 - 4.0, G_RULER0 + 7.0, x0 + 4.0, G_RULER0 + 8.5), br.GetColor(), 0.0);
        for (x, y) in [(x0, G_RULER0 + 9.0), (sw - 10.0, G_RULER0 + 9.0)] {
            if let Ok(g) = factory.CreatePathGeometry() {
                if let Ok(sink) = g.Open() {
                    if x == x0 {
                        sink.BeginFigure(pt(x - 4.0, y), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(pt(x + 4.0, y));
                        sink.AddLine(pt(x, y + 5.0));
                    } else {
                        sink.BeginFigure(pt(x - 5.0, y - 1.0), D2D1_FIGURE_BEGIN_FILLED);
                        sink.AddLine(pt(x + 5.0, y - 1.0));
                        sink.AddLine(pt(x, y + 5.0));
                    }
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    rt.FillGeometry(&g, &br, None);
                }
            }
        }
        fill(&rt, &br, rect(0.0, G_RULER1 - 0.75, sw, G_RULER1), sep, 0.0);
        let _ = rt.EndDraw(None, None);
    }
}

// ---------- window procedure ----------

unsafe extern "system" fn wnd_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCCALCSIZE => {
            if w.0 != 0 {
                if IsZoomed(hwnd).as_bool() {
                    let params = l.0 as *mut NCCALCSIZE_PARAMS;
                    let dpi = GetDpiForWindow(hwnd);
                    let fx = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let fy = GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    (*params).rgrc[0].left += fx;
                    (*params).rgrc[0].right -= fx;
                    (*params).rgrc[0].top += fy;
                    (*params).rgrc[0].bottom -= fy;
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_NCHITTEST => {
            let mut p = POINT { x: (l.0 & 0xFFFF) as i16 as i32, y: ((l.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut p);
            let sc = scale(hwnd);
            let mut r = RECT::default();
            let _ = GetClientRect(hwnd, &mut r);
            let border = (8.0 * sc) as i32;
            let top = p.y < border;
            let bottom = p.y >= r.bottom - border;
            let left = p.x < border;
            let right = p.x >= r.right - border;
            if top && left {
                return LRESULT(HTTOPLEFT as isize);
            }
            if top && right {
                return LRESULT(HTTOPRIGHT as isize);
            }
            if bottom && left {
                return LRESULT(HTBOTTOMLEFT as isize);
            }
            if bottom && right {
                return LRESULT(HTBOTTOMRIGHT as isize);
            }
            if top {
                return LRESULT(HTTOP as isize);
            }
            if bottom {
                return LRESULT(HTBOTTOM as isize);
            }
            if left {
                return LRESULT(HTLEFT as isize);
            }
            if right {
                return LRESULT(HTRIGHT as isize);
            }
            let y = p.y as f32 / sc;
            if y < G_TITLE {
                // Traffic lights are client clicks.
                let x = p.x as f32 / sc;
                for k in 0..3 {
                    let cx = 19.0 + k as f32 * 23.0;
                    if (x - cx) * (x - cx) + (y - 16.0) * (y - 16.0) < 81.0 {
                        return LRESULT(HTCLIENT as isize);
                    }
                }
                return LRESULT(HTCAPTION as isize);
            }
            LRESULT(HTCLIENT as isize)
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
            if let Some(rt) = st.rt.clone() {
                let wpx = (l.0 as u32 & 0xFFFF) as u32;
                let hpx = ((l.0 as u32 >> 16) & 0xFFFF) as u32;
                let _ = rt.Resize(&D2D_SIZE_U { width: wpx, height: hpx });
            }
            drop(st);
            layout(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = l.0 as *const RECT;
            let _ = SetWindowPos(hwnd, None, (*r).left, (*r).top, (*r).right - (*r).left, (*r).bottom - (*r).top, SWP_NOZORDER | SWP_NOACTIVATE);
            layout(hwnd);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            if let Some(e) = edit_hwnd() {
                let _ = SetFocus(e);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let sc = scale(hwnd);
            let mmi = l.0 as *mut MINMAXINFO;
            let mut wr = RECT::default();
            let mut cr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            let _ = GetClientRect(hwnd, &mut cr);
            (*mmi).ptMinTrackSize.x = (*mmi).ptMinTrackSize.x.max((586.0 * sc) as i32 + (wr.right - wr.left) - cr.right);
            (*mmi).ptMinTrackSize.y = (*mmi).ptMinTrackSize.y.max((200.0 * sc) as i32);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            apply_theme(hwnd);
            invalidate(hwnd);
            if let Some(e) = edit_hwnd() {
                let _ = InvalidateRect(e, None, true);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, 1);
            let path = state().lock().unwrap().foto.clone();
            if let Some(path) = path {
                capture_window_png(hwnd, &path);
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_NOTIFY => {
            let n = l.0 as *const NMHDR;
            if (*n).code == EN_SELCHANGE {
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let edit = edit_hwnd();
            if (l.0 as *mut c_void) == edit.map(|e| e.0).unwrap_or(std::ptr::null_mut()) && (w.0 as u32 >> 16) == EN_CHANGE {
                set_title(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let sc = scale(hwnd);
            let x = (l.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            let mut hv = -1;
            for (i, b) in state().lock().unwrap().btns.iter().enumerate() {
                if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                    hv = i as i32;
                }
            }
            let mut st = state().lock().unwrap();
            if hv != st.hover {
                st.hover = hv;
                drop(st);
                invalidate(hwnd);
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut st = state().lock().unwrap();
            if st.hover >= 0 {
                st.hover = -1;
                drop(st);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let sc = scale(hwnd);
            let x = (l.0 & 0xFFFF) as i16 as f32 / sc;
            let y = ((l.0 >> 16) & 0xFFFF) as i16 as f32 / sc;
            if y < G_TITLE {
                for k in 0..3 {
                    let cx = 19.0 + k as f32 * 23.0;
                    if (x - cx) * (x - cx) + (y - 16.0) * (y - 16.0) < 81.0 {
                        match k {
                            0 => {
                                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            1 => {
                                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                            }
                            _ => {
                                if IsZoomed(hwnd).as_bool() {
                                    let _ = ShowWindow(hwnd, SW_RESTORE);
                                } else {
                                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                                }
                            }
                        }
                        return LRESULT(0);
                    }
                }
            }
            for b in state().lock().unwrap().btns.clone() {
                if x >= b.r.left && x < b.r.right && y >= b.r.top && y < b.r.bottom {
                    let mut scr = POINT { x: (b.r.left * sc) as i32, y: (b.r.bottom * sc) as i32 };
                    let _ = ClientToScreen(hwnd, &mut scr);
                    action(hwnd, b.id, scr);
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if can_close(hwnd) {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(l.0 as *mut c_void);
            let n = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            if n > 0 {
                let mut buf = vec![0u16; 512];
                let len = DragQueryFileW(hdrop, 0, Some(&mut buf));
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                if !load_file(hwnd, &path) {
                    let _ = MessageBoxW(hwnd, w!("Não foi possível abrir o documento."), w!("TextEdit"), MB_OK | MB_ICONERROR);
                }
            }
            DragFinish(hdrop);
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
        let _ = LoadLibraryW(w!("Msftedit.dll"))?;
        let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?;
        state().lock().unwrap().dw = Some(dw.clone());
        make_fonts();

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("TextEditJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mon = MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let w = 760;
        let h = 860.min(mi.rcWork.bottom - mi.rcWork.top - 40);
        let hwnd = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            w!("TextEditJanela"),
            w!("Sem Título"),
            WS_OVERLAPPEDWINDOW,
            mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2,
            mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2,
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

        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            MSFTEDIT_CLASS,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_NOHIDESEL as u32 | ES_WANTRETURN as u32),
            0,
            0,
            10,
            10,
            hwnd,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().edit = Some(edit);
        let _ = SendMessageW(edit, EM_SETEVENTMASK, WPARAM(0), LPARAM((ENM_SELCHANGE | ENM_CHANGE) as isize));
        let _ = SendMessageW(edit, EM_EXLIMITTEXT, WPARAM(0), LPARAM(0x7FFFFFFE));
        let _ = SendMessageW(edit, EM_SETTYPOGRAPHYOPTIONS, WPARAM(TO_ADVANCEDTYPOGRAPHY as usize), LPARAM(TO_ADVANCEDTYPOGRAPHY as isize));
        {
            let mut cf = cf2();
            cf.Base.dwMask = CFM_FACE | CFM_SIZE;
            let face = if has_font(&dw, "Helvetica") { "Helvetica" } else { "Arial" };
            let fw: Vec<u16> = face.encode_utf16().collect();
            cf.Base.szFaceName[..fw.len()].copy_from_slice(&fw);
            cf.Base.yHeight = 12 * 20;
            let _ = SendMessageW(edit, EM_SETCHARFORMAT, WPARAM(SCF_ALL as usize), LPARAM(&cf as *const CHARFORMAT2W as isize));
        }
        apply_theme(hwnd);
        let _ = SendMessageW(edit, EM_SETMODIFY, WPARAM(0), LPARAM(0));
        DragAcceptFiles(edit, false);

        let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        // `--foto <path>`: screenshot mode — like the original's
        // `FotoTick`, wait 1.5 s for the window to paint, then
        // capture the window to PNG and close.
        let foto = args.windows(2).find(|w| w[0] == "--foto").map(|w| w[1].clone());
        if let Some(path) = &foto {
            state().lock().unwrap().foto = Some(path.clone());
        }
        if let Some(f) = args.first() {
            if f != "--foto" && !load_file(hwnd, f) {
                let _ = MessageBoxW(hwnd, w!("Não foi possível abrir o documento."), w!("TextEdit"), MB_OK | MB_ICONERROR);
            }
        }
        layout(hwnd);
        set_title(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetFocus(edit);
        if foto.is_some() {
            let _ = SetTimer(hwnd, 1, 1500, None);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_KEYDOWN && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                let mut handled = true;
                match msg.wParam.0 as u32 {
                    83 => {
                        if shift {
                            save_as(hwnd);
                        } else {
                            save(hwnd);
                        }
                    }
                    79 => open_dialog(hwnd),
                    78 => {
                        let mut exe = [0u16; 260];
                        let n = GetModuleFileNameW(None, &mut exe);
                        let e_w = w16z(&String::from_utf16_lossy(&exe[..n as usize]));
                        let _ = ShellExecuteW(None, w!("open"), PCWSTR(e_w.as_ptr()), None, None, SW_SHOWNORMAL);
                    }
                    87 => {
                        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    66 => {
                        if !state().lock().unwrap().plain {
                            toggle(CFM_BOLD.0, CFE_BOLD.0);
                        }
                    }
                    73 => {
                        if !state().lock().unwrap().plain {
                            toggle(CFM_ITALIC.0, CFE_ITALIC.0);
                        }
                    }
                    85 => {
                        if !state().lock().unwrap().plain {
                            toggle(CFM_UNDERLINE.0, CFE_UNDERLINE.0);
                        }
                    }
                    84 => {
                        if shift {
                            toggle_plain(hwnd);
                        } else {
                            handled = false;
                        }
                    }
                    v if v == VK_OEM_PLUS.0 as u32 => {
                        if !state().lock().unwrap().plain {
                            size_step(1);
                        }
                    }
                    v if v == VK_OEM_MINUS.0 as u32 => {
                        if !state().lock().unwrap().plain {
                            size_step(-1);
                        }
                    }
                    _ => handled = false,
                }
                if handled {
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
