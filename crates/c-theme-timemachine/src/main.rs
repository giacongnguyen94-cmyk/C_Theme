#![windows_subsystem = "windows"]

//! C_Theme Time Machine — port of `src/timemachine/main.cpp`.
//!
//! Real Win32 window + Direct2D (`ID2D1HwndRenderTarget`) scene, mirroring
//! the original `Paint()`: title, backup toggle switch, status rows
//! (disco de backup / último backup / estado / frequência) and the four
//! action buttons. State comes from the real Windows File History API
//! (`IFhConfigMgr`, `FhService*` in `Win32::Storage::FileHistory`); when
//! File History is unavailable the UI shows the original's
//! "não está disponível" branch instead of inventing data.
//!
//! Differences from the C++ original, documented:
//! - The app icon is loaded from `icones\sequoia\Time Machine.png` next to
//!   the install dir when present (WIC); otherwise a drawn clock glyph is
//!   used in its place — the C++ drew nothing when the PNG was missing.
//! - "Restaurar Arquivos…" opens `FileHistory.exe` via `ShellExecuteW`
//!   (the C++ posted to the Shell window when running under Leopard mode).

use std::os::windows::ffi::OsStrExt;
use std::sync::{Mutex, OnceLock};

use windows::{
    core::{w, Interface, GUID, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Direct2D::{
            D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
            ID2D1SolidColorBrush, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
            D2D1_FEATURE_LEVEL_DEFAULT, D2D1_HWND_RENDER_TARGET_PROPERTIES,
            D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
            D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
        },
        Graphics::Direct2D::Common::{
            D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F,
            D2D1_PIXEL_FORMAT,
        },
        Graphics::DirectWrite::{
            DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_WEIGHT,
            DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
            DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_WORD_WRAPPING_WRAP,
        },
        Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
            WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
        },
        Storage::FileHistory::*,
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        },
        System::LibraryLoader::GetModuleHandleW,
        System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
        UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL},
        UI::Shell::ShellExecuteW,
        UI::WindowsAndMessaging::*,
    },
};

const CLASS_NAME: PCWSTR = w!("TimeMachineJanela");
const WINDOW_TITLE: PCWSTR = w!("Time Machine");
const WIDTH: i32 = 780;
const HEIGHT: i32 = 470;

// -- small Direct2D helpers -------------------------------------------------

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn dark_mode() -> bool {
    unsafe {
        let mut data: u32 = 1;
        let mut len = std::mem::size_of::<u32>() as u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut len),
        );
        r.0 == 0 && data == 0
    }
}

fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}

fn text_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let f = unsafe {
        dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )
    }
    .ok()?;
    unsafe {
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(valign);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    Some(f)
}

fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    dw: &IDWriteFactory,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
    r: D2D_RECT_F,
    color: &D2D1_COLOR_F,
) {
    let Some(fmt) = text_format(dw, size, weight, align, valign) else { return };
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &utf16,
            &fmt,
            &r,
            &br,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        unsafe { rt.FillRectangle(r, &br) };
    }
}

fn fill_round(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
        unsafe { rt.FillRoundedRectangle(&rr, &br) };
    }
}

fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
        unsafe { rt.FillEllipse(&e, &br) };
    }
}

fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        unsafe {
            rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
        }
    }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

// -- app state --------------------------------------------------------------

const H_TOGGLE: i32 = 1;
const H_DISK: i32 = 2;
const H_NOW: i32 = 3;
const H_RESTORE: i32 = 4;
const H_OPTIONS: i32 = 5;

#[derive(Clone, Copy)]
struct Hit {
    kind: i32,
    r: D2D_RECT_F,
}

struct State {
    factory: Option<ID2D1Factory>,
    dw: Option<IDWriteFactory>,
    rt: Option<ID2D1HwndRenderTarget>,
    cfg: Option<IFhConfigMgr>,
    has_config: bool,
    status: FH_BACKUP_STATUS,
    target: String,
    target_url: String,
    until: String,
    state_text: String,
    freq: u64,
    msg: String,
    hits: Vec<Hit>,
    icon: Option<ID2D1Bitmap>,
    icon_tried: bool,
}

impl State {
    fn new() -> Self {
        Self {
            factory: None,
            dw: None,
            rt: None,
            cfg: None,
            has_config: false,
            status: FH_STATUS_DISABLED,
            target: String::new(),
            target_url: String::new(),
            until: String::new(),
            state_text: String::new(),
            freq: 3600,
            msg: String::new(),
            hits: Vec::new(),
            icon: None,
            icon_tried: false,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

// `windows-core` COM interfaces are not `Send`/`Sync`, but every access to
// this state happens on the single UI thread (window proc + `main`), so
// sharing it through the static is sound; the `Mutex` is only re-entrancy
// protection for nested window-proc calls.
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}

fn state_text_for(s: u32) -> String {
    match s {
        FH_STATE_OFF => "Desligado".to_string(),
        FH_STATE_DISABLED_BY_GP => "Desligado pela política do sistema".to_string(),
        FH_STATE_FATAL_CONFIG_ERROR => "Erro na configuração".to_string(),
        FH_STATE_TARGET_ACCESS_DENIED => "Sem acesso ao disco de backup".to_string(),
        FH_STATE_TARGET_FULL | FH_STATE_TARGET_FULL_RETENTION_MAX => {
            "O disco de backup está cheio".to_string()
        }
        FH_STATE_TARGET_LOW_SPACE => "Pouco espaço no disco de backup".to_string(),
        FH_STATE_TARGET_ABSENT => "O disco de backup não está conectado".to_string(),
        FH_STATE_TOO_MUCH_BEHIND => "Os backups estão atrasados".to_string(),
        FH_STATE_NO_ERROR => "Tudo em dia".to_string(),
        FH_STATE_RUNNING => "Fazendo backup…".to_string(),
        FH_STATE_BACKUP_NOT_SUPPORTED => "Backup não suportado neste disco".to_string(),
        _ => String::new(),
    }
}

/// `Refresh()` — re-read File History configuration into the state.
fn refresh(st: &mut State) {
    st.target.clear();
    st.target_url.clear();
    st.until.clear();
    st.state_text.clear();
    let Some(cfg) = st.cfg.clone() else { return };
    st.has_config = unsafe { cfg.LoadConfiguration().is_ok() };
    if !st.has_config {
        return;
    }
    if let Ok(s) = unsafe { cfg.GetBackupStatus() } {
        st.status = s;
    }
    if let Ok(t) = unsafe { cfg.GetDefaultTarget() } {
        if let Ok(s) = unsafe { t.GetStringProperty(FH_TARGET_NAME) } {
            st.target = s.to_string();
        }
        if let Ok(s) = unsafe { t.GetStringProperty(FH_TARGET_URL) } {
            st.target_url = s.to_string();
        }
    }
    let mut prot: u32 = 0;
    let mut until = windows::core::BSTR::new();
    if unsafe { cfg.QueryProtectionStatus(&mut prot, &mut until) }.is_ok() {
        st.state_text = state_text_for(prot);
        if !until.is_empty() {
            st.until = until.to_string();
        }
    }
    if let Ok(f) = unsafe { cfg.GetLocalPolicy(FH_FREQUENCY) } {
        if f != 0 {
            st.freq = f;
        }
    }
}

fn reload_service() {
    if let Ok(p) = unsafe { FhServiceOpenPipe(true) } {
        let _ = unsafe { FhServiceReloadConfiguration(p) };
        let _ = unsafe { FhServiceClosePipe(p) };
    }
}

/// `LoadIcon()` — the Time Machine PNG next to the install dir, via WIC.
fn load_icon(rt: &ID2D1HwndRenderTarget) -> Option<ID2D1Bitmap> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.parent()?; // <install>\bin\C_ThemeTimeMachine.exe -> <install>
    let png = dir.join("icones").join("sequoia").join("Time Machine.png");
    let path: Vec<u16> = png.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic
            .CreateDecoderFromFilename(
                PCWSTR(path.as_ptr()),
                None,
                windows::Win32::Foundation::GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let src = conv.cast::<windows::Win32::Graphics::Imaging::IWICBitmapSource>().ok()?;
        rt.CreateBitmapFromWicBitmap(&src, None).ok()
    }
}

fn ensure_rt(hwnd: HWND, st: &mut State) {
    if st.factory.is_none() {
        st.factory =
            unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .ok();
        st.dw = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }.ok();
    }
    if st.rt.is_some() {
        return;
    }
    let (Some(factory), Some(_)) = (st.factory.clone(), st.dw.clone()) else { return };
    let (cw, ch) = client_size(hwnd);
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
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

fn button(rt: &ID2D1HwndRenderTarget, dw: &IDWriteFactory, st: &mut State, r: D2D_RECT_F, label: &str, kind: i32, primary: bool, dark: bool) {
    let bg = if primary {
        rgb(10, 132, 255)
    } else if dark {
        rgb(72, 72, 74)
    } else {
        rgb(229, 229, 234)
    };
    let fg = if primary {
        rgb(255, 255, 255)
    } else if dark {
        rgb(245, 245, 247)
    } else {
        rgb(29, 29, 31)
    };
    fill_round(rt, &r, 7.0, &bg);
    draw_text(rt, dw, label, 13.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, r, &fg);
    st.hits.push(Hit { kind, r });
}

fn paint(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    ensure_rt(hwnd, &mut st);
    let (Some(rt), Some(dw)) = (st.rt.clone(), st.dw.clone()) else { return };
    let dark = dark_mode();
    let size = unsafe { rt.GetSize() };
    let text_c = if dark { rgb(245, 245, 247) } else { rgb(29, 29, 31) };
    let gray = if dark { rgb(152, 152, 157) } else { rgb(134, 134, 139) };
    let line_c = if dark { rgba(255, 255, 255, 0.10) } else { rgba(0, 0, 0, 0.10) };
    let bg_c = if dark { rgb(36, 36, 38) } else { rgb(242, 242, 245) };

    st.hits.clear();
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&bg_c));
    }
    // Icon (WIC PNG when present, drawn clock glyph as fallback).
    if !st.icon_tried {
        st.icon = load_icon(&rt);
        st.icon_tried = true;
    }
    if let Some(icon) = st.icon.clone() {
        let _ = unsafe {
            rt.DrawBitmap(&icon, Some(&rect(36.0, 40.0, 196.0, 200.0)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None)
        };
    } else {
        fill_ellipse(&rt, 116.0, 120.0, 62.0, 62.0, &rgb(10, 132, 255));
        fill_ellipse(&rt, 116.0, 120.0, 54.0, 54.0, &rgb(255, 255, 255));
        draw_line(&rt, 116.0, 120.0, 116.0, 84.0, &rgb(29, 29, 31), 4.0);
        draw_line(&rt, 116.0, 120.0, 142.0, 120.0, &rgb(29, 29, 31), 4.0);
        fill_ellipse(&rt, 116.0, 120.0, 4.0, 4.0, &rgb(255, 149, 0));
    }
    let x = 230.0f32;
    let wright = size.width - 30.0;
    draw_text(&rt, &dw, "Time Machine", 26.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, 34.0, wright, 70.0), &text_c);

    if st.cfg.is_none() {
        draw_text(&rt, &dw, "O Histórico de Arquivos do Windows não está disponível neste computador.", 14.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, 80.0, wright, 110.0), &gray);
        let _ = unsafe { rt.EndDraw(None, None) };
        return;
    }
    if !st.has_config {
        draw_text(&rt, &dw, "Os backups ainda não foram configurados.", 14.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, 80.0, wright, 110.0), &gray);
        button(&rt, &dw, &mut st, rect(x, 124.0, x + 220.0, 156.0), "Escolher Disco de Backup…", H_DISK, true, dark);
        if !st.msg.is_empty() {
            let m = st.msg.clone();
            draw_text(&rt, &dw, &m, 12.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, 170.0, wright, 190.0), &rgb(255, 69, 58));
        }
        let _ = unsafe { rt.EndDraw(None, None) };
        return;
    }
    let on = st.status == FH_STATUS_ENABLED;
    let sw = rect(wright - 50.0, 80.0, wright, 108.0);
    let sw_bg = if on { rgb(48, 209, 88) } else if dark { rgb(72, 72, 74) } else { rgb(209, 209, 214) };
    fill_round(&rt, &sw, 14.0, &sw_bg);
    let knob_x = if on { sw.right - 14.0 } else { sw.left + 14.0 };
    fill_ellipse(&rt, knob_x, (sw.top + sw.bottom) / 2.0, 12.0, 12.0, &rgb(255, 255, 255));
    st.hits.push(Hit { kind: H_TOGGLE, r: sw });
    draw_text(&rt, &dw, "Fazer backup automaticamente", 14.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, rect(x, 80.0, wright - 60.0, 108.0), &text_c);

    let mut y = 126.0f32;
    let rows: Vec<(String, String)> = {
        let target = if st.target.is_empty() {
            "Nenhum".to_string()
        } else if st.target_url.is_empty() {
            st.target.clone()
        } else {
            format!("{}  ({})", st.target, st.target_url)
        };
        let until = if st.until.is_empty() { "Nenhum".to_string() } else { st.until.clone() };
        let freq = if st.freq < 3600 {
            format!("A cada {} minutos", st.freq / 60)
        } else if st.freq < 86400 {
            if st.freq == 3600 { "A cada hora".to_string() } else { format!("A cada {} horas", st.freq / 3600) }
        } else {
            "Diariamente".to_string()
        };
        vec![
            ("Disco de backup".to_string(), target),
            ("Último backup".to_string(), until),
            ("Estado".to_string(), st.state_text.clone()),
            ("Frequência".to_string(), freq),
        ]
    };
    for (label, value) in &rows {
        fill_rect(&rt, &rect(x, y - 6.0, wright, y - 5.0), &line_c);
        draw_text(&rt, &dw, label, 13.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, y, x + 170.0, y + 26.0), &gray);
        draw_text(&rt, &dw, value, 14.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x + 180.0, y, wright, y + 26.0), &text_c);
        y += 40.0;
    }
    y += 10.0;
    let mut bx = x;
    button(&rt, &dw, &mut st, rect(bx, y, bx + 190.0, y + 32.0), "Fazer Backup Agora", H_NOW, true, dark);
    bx += 200.0;
    button(&rt, &dw, &mut st, rect(bx, y, bx + 190.0, y + 32.0), "Restaurar Arquivos…", H_RESTORE, false, dark);
    y += 44.0;
    bx = x;
    button(&rt, &dw, &mut st, rect(bx, y, bx + 190.0, y + 32.0), "Escolher Disco…", H_DISK, false, dark);
    bx += 200.0;
    button(&rt, &dw, &mut st, rect(bx, y, bx + 190.0, y + 32.0), "Opções…", H_OPTIONS, false, dark);
    if !st.msg.is_empty() {
        let m = st.msg.clone();
        draw_text(&rt, &dw, &m, 12.0, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, rect(x, y + 44.0, wright, y + 64.0), &gray);
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn choose_disk(hwnd: HWND) {
    // Popup menu of non-system drives, like `ChooseDisk()` in the C++.
    let mask = unsafe { GetLogicalDrives() };
    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let mut roots: Vec<String> = Vec::new();
    let mut labels: Vec<Vec<u16>> = Vec::new();
    let menu = unsafe { CreatePopupMenu().unwrap_or_default() };
    if menu.is_invalid() {
        return;
    }
    for d in 0..26u32 {
        if mask & (1 << d) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + d as u8) as char);
        if root.eq_ignore_ascii_case(&format!("{}\\", sys_drive)) {
            continue;
        }
        let root_w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        if drive_type != DRIVE_REMOVABLE && drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOTE {
            continue;
        }
        let item = format!("{}  (disco)", root);
        let witem: Vec<u16> = item.encode_utf16().chain([0]).collect();
        unsafe {
            let _ = AppendMenuW(menu, MF_STRING, roots.len() + 1, PCWSTR(witem.as_ptr()));
        }
        labels.push(witem);
        roots.push(root);
    }
    if roots.is_empty() {
        unsafe {
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("Nenhum outro disco encontrado"));
        }
    }
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        if cmd.0 <= 0 || (cmd.0 as usize) > roots.len() {
            return;
        }
        let root = roots[(cmd.0 - 1) as usize].clone();
        let mut st = state().lock().unwrap();
        let Some(cfg) = st.cfg.clone() else { return };
        if !st.has_config {
            if unsafe { cfg.CreateDefaultConfiguration(true) }.is_err() {
                st.msg = "Não foi possível criar a configuração do Histórico de Arquivos.".to_string();
                return;
            }
            st.has_config = true;
        }
        let url = windows::core::BSTR::from(root.as_str());
        let vr = unsafe { cfg.ValidateTarget(&url) }.unwrap_or_default();
        if vr != FH_VALID_TARGET && vr != FH_CURRENT_DEFAULT {
            st.msg = if vr == FH_TARGET_PART_OF_LIBRARY {
                "Esse disco faz parte das pastas protegidas; escolha outro.".to_string()
            } else {
                "Esse disco não pode ser usado para backup.".to_string()
            };
            return;
        }
        let name = windows::core::BSTR::from(root.as_str());
        match unsafe { cfg.ProvisionAndSetNewTarget(&url, &name) } {
            Ok(()) => {
                let _ = unsafe { cfg.SetBackupStatus(FH_STATUS_ENABLED) };
                let _ = unsafe { cfg.SaveConfiguration() };
                st.msg = "Disco escolhido. O primeiro backup começa em instantes.".to_string();
            }
            Err(_) => st.msg = "Não foi possível usar esse disco.".to_string(),
        }
        drop(st);
        reload_service();
        let mut st = state().lock().unwrap();
        refresh(&mut st);
    }
}

fn options_menu(hwnd: HWND) {
    let freqs: [u64; 9] = [600, 900, 1200, 1800, 3600, 3 * 3600, 6 * 3600, 12 * 3600, 86400];
    let names = ["10 minutos", "15 minutos", "20 minutos", "30 minutos", "1 hora", "3 horas", "6 horas", "12 horas", "Diariamente"];
    let menu = unsafe { CreatePopupMenu().unwrap_or_default() };
    let fq = unsafe { CreatePopupMenu().unwrap_or_default() };
    let keep = unsafe { CreatePopupMenu().unwrap_or_default() };
    if menu.is_invalid() || fq.is_invalid() || keep.is_invalid() {
        return;
    }
    let cur_freq = state().lock().unwrap().freq;
    let mut name_ws: Vec<Vec<u16>> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let flags = MF_STRING | if cur_freq == freqs[i] { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
        let wname: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe {
            let _ = AppendMenuW(fq, flags, 10 + i, PCWSTR(wname.as_ptr()));
        }
        name_ws.push(wname);
    }
    let (ret, age) = {
        let st = state().lock().unwrap();
        let Some(cfg) = st.cfg.clone() else { return };
        let ret = unsafe { cfg.GetLocalPolicy(FH_RETENTION_TYPE) }.unwrap_or(0);
        let age = unsafe { cfg.GetLocalPolicy(FH_RETENTION_AGE) }.unwrap_or(0);
        (ret, age)
    };
    unsafe {
        let _ = AppendMenuW(keep, MF_STRING | if ret == FH_RETENTION_UNLIMITED.0 as u64 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 30, w!("Para sempre"));
        let _ = AppendMenuW(keep, MF_STRING | if ret == FH_RETENTION_AGE_BASED.0 as u64 && age == 30 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 31, w!("1 mês"));
        let _ = AppendMenuW(keep, MF_STRING | if ret == FH_RETENTION_AGE_BASED.0 as u64 && age == 365 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 32, w!("1 ano"));
        let _ = AppendMenuW(keep, MF_STRING | if ret == FH_RETENTION_AGE_BASED.0 as u64 && age == 730 { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }, 33, w!("2 anos"));
        let _ = AppendMenuW(menu, MF_POPUP, fq.0 as usize, w!("Fazer backup"));
        let _ = AppendMenuW(menu, MF_POPUP, keep.0 as usize, w!("Manter os backups"));
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        let _ = DestroyMenu(fq);
        let _ = DestroyMenu(keep);
        let c = cmd.0;
        if c == 0 {
            return;
        }
        let mut st = state().lock().unwrap();
        let Some(cfg) = st.cfg.clone() else { return };
        if (10..19).contains(&c) {
            let _ = unsafe { cfg.SetLocalPolicy(FH_FREQUENCY, freqs[(c - 10) as usize]) };
        } else if c == 30 {
            let _ = unsafe { cfg.SetLocalPolicy(FH_RETENTION_TYPE, FH_RETENTION_UNLIMITED.0 as u64) };
        } else if (31..=33).contains(&c) {
            let _ = unsafe { cfg.SetLocalPolicy(FH_RETENTION_TYPE, FH_RETENTION_AGE_BASED.0 as u64) };
            let _ = unsafe { cfg.SetLocalPolicy(FH_RETENTION_AGE, if c == 31 { 30 } else if c == 32 { 365 } else { 730 }) };
        }
        let _ = unsafe { cfg.SaveConfiguration() };
        drop(st);
        reload_service();
        let mut st = state().lock().unwrap();
        refresh(&mut st);
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                let st = state().lock().unwrap();
                if let Some(rt) = &st.rt {
                    let (w, h) = client_size(hwnd);
                    let _ = rt.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 });
                }
                LRESULT(0)
            }
            WM_SETTINGCHANGE => {
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_TIMER => {
                let mut st = state().lock().unwrap();
                refresh(&mut st);
                drop(st);
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xffff) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
                let hit = {
                    let st = state().lock().unwrap();
                    st.hits.iter().find(|h| x >= h.r.left && x < h.r.right && y >= h.r.top && y < h.r.bottom).copied()
                };
                if let Some(hit) = hit {
                    match hit.kind {
                        H_TOGGLE => {
                            let mut st = state().lock().unwrap();
                            if let Some(cfg) = st.cfg.clone() {
                                let next = if st.status == FH_STATUS_ENABLED { FH_STATUS_DISABLED } else { FH_STATUS_ENABLED };
                                let _ = cfg.SetBackupStatus(next);
                                let _ = cfg.SaveConfiguration();
                            }
                            drop(st);
                            reload_service();
                            let mut st = state().lock().unwrap();
                            refresh(&mut st);
                        }
                        H_DISK => choose_disk(hwnd),
                        H_NOW => {
                            let msg = match unsafe { FhServiceOpenPipe(true) } {
                                Ok(p) => {
                                    let r = unsafe { FhServiceStartBackup(p, false) };
                                    let _ = unsafe { FhServiceClosePipe(p) };
                                    if r.is_ok() { "Backup iniciado.".to_string() } else { "Não foi possível iniciar o backup (o disco está conectado?).".to_string() }
                                }
                                Err(_) => "O serviço do Histórico de Arquivos não respondeu.".to_string(),
                            };
                            state().lock().unwrap().msg = msg;
                            let _ = SetTimer(hwnd, 1, 3000, None);
                        }
                        H_RESTORE => {
                            let _ = ShellExecuteW(None, w!("open"), w!("FileHistory.exe"), None, None, SW_SHOWNORMAL);
                        }
                        H_OPTIONS => options_menu(hwnd),
                        _ => {}
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if (GetKeyState(VK_CONTROL.0 as i32) as u16) & 0x8000 != 0 && wparam.0 as u32 == 'W' as u32 {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        // `IFhConfigMgr` — the real File History configuration object.
        // `FhConfigMgr` is the coclass GUID in `Win32::Storage::FileHistory`.
        let cfg: windows::core::Result<IFhConfigMgr> =
            CoCreateInstance(&FhConfigMgr as *const GUID, None, CLSCTX_INPROC_SERVER);
        {
            let mut st = state().lock().unwrap();
            st.cfg = cfg.ok();
            refresh(&mut st);
        }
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
        let hwnd = CreateWindowExW(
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
        let _ = SetTimer(hwnd, 1, 10000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
