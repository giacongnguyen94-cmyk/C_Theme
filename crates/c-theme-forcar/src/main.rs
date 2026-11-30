#![windows_subsystem = "windows"]

//! C_Theme Forçar Saída (Force Quit) — force-quit dialog app.
//!
//! Port of `src/forcar/main.cpp`: Win32 window + Direct2D scene — the
//! list of running applications (enumerated for real with the Toolhelp
//! snapshot, `CreateToolhelp32Snapshot` / `Process32FirstW` /
//! `Process32NextW`), the friendly C_Theme display names from the
//! original's table, the "Forçar Encerrar" button and the confirmation
//! sheet ("Deseja forçar o encerramento de …? Você perderá as
//! alterações não salvas."). Termination uses `OpenProcess` +
//! `TerminateProcess`, as in the original.
//!
//! Gaps vs the original (kept honest, not faked):
//! - No "memory pressure" mode (the original shows a different sheet
//!   when the system is out of memory); this build always shows the
//!   normal mode. No `SequoiaForcarEncerrarModo` broadcast handling.
//! - No app icons (the original draws each app's icon from its PNG);
//!   rows show a coloured initial instead.
//! - The original lists only GUI apps; this build lists every process
//!   in the snapshot, with the C_Theme apps named first via the
//!   original's mapping table.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeForcar");
const WINDOW_TITLE: PCWSTR = w!("Forçar Encerrar Aplicativos");
const WIDTH: i32 = 560;
const HEIGHT: i32 = 560;

/// Friendly names for the C_Theme apps, from the original's table.
const KNOWN: &[(&str, &str)] = &[
    ("c_themefinder.exe", "Finder"),
    ("c_themesettings.exe", "Ajustes do Sistema"),
    ("c_themeactivitymonitor.exe", "Monitor de Atividade"),
    ("c_themeterminal.exe", "Terminal"),
    ("c_themecalculator.exe", "Calculadora"),
    ("c_themenotes.exe", "Notas"),
    ("c_themescreenshot.exe", "Captura de Tela"),
    ("c_themepreview.exe", "Pré-Visualização"),
    ("c_themereminders.exe", "Lembretes"),
    ("c_themecalendar.exe", "Calendário"),
    ("c_themetextedit.exe", "TextEdit"),
    ("c_themeclock.exe", "Relógio"),
    ("c_themeweather.exe", "Clima"),
    ("c_themecontacts.exe", "Contatos"),
    ("c_themephotos.exe", "Fotos"),
    ("c_themetimemachine.exe", "Time Machine"),
    ("c_thememusic.exe", "Música"),
    ("c_themequicktime.exe", "QuickTime Player"),
    ("arquivos.exe", "Finder"),
    ("shell.exe", "Dock"),
    ("ajustes.exe", "Ajustes do Sistema"),
    ("monitoratividade.exe", "Monitor de Atividade"),
];

#[derive(Clone)]
struct Proc {
    pid: u32,
    exe: String,
    display: String,
    threads: u32,
}

fn snapshot_processes() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut pe = PROCESSENTRY32W::default();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let exe = String::from_utf16_lossy(&pe.szExeFile[..end]);
                let display = KNOWN
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&exe))
                    .map(|(_, d)| d.to_string())
                    .unwrap_or_else(|| exe.clone());
                out.push(Proc { pid: pe.th32ProcessID, exe, display, threads: pe.cntThreads });
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    // C_Theme apps first, then the rest alphabetically.
    out.sort_by(|a, b| {
        let ka = KNOWN.iter().any(|(k, _)| k.eq_ignore_ascii_case(&a.exe));
        let kb = KNOWN.iter().any(|(k, _)| k.eq_ignore_ascii_case(&b.exe));
        kb.cmp(&ka).then(a.display.to_lowercase().cmp(&b.display.to_lowercase()))
    });
    out
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    procs: Vec<Proc>,
    sel: i32, // index into procs, -1 = none
    hover: i32,
    sheet: bool,   // confirmation sheet open
    failed: bool,  // termination failed (e.g. admin process)
    scroll: f32,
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
    unsafe { (*g_cell().get()).as_mut().expect("forcar ui not initialised") }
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
fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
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

struct Pal {
    bg: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    red: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        hover: rgba(0, 0, 0, 0.05),
        sel: rgba(10, 132, 255, 0.12),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        red: rgb(255, 69, 58),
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
    draw_text(&rt, st, "Se um aplicativo não responder por algum tempo, selecione o nome dele e clique em Forçar Encerrar.", &rect(24.0, 14.0, cw - 24.0, 58.0), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    draw_line(&rt, 24.0, 62.0, cw - 24.0, 62.0, &p.line, 1.0);
    let mut y = 70.0 - st.scroll;
    let procs = st.procs.clone();
    for (i, pr) in procs.iter().enumerate() {
        if y > ch - 110.0 {
            break;
        }
        if y + 44.0 >= 70.0 {
            let r = rect(16.0, y, cw - 16.0, y + 44.0);
            if st.sel as usize == i {
                fill_rounded(&rt, &r, 8.0, &p.sel);
            } else if st.hover == i as i32 {
                fill_rounded(&rt, &r, 8.0, &p.hover);
            }
            let hue = (pr.pid % 8) as usize;
            let cols = [
                (10, 132, 255),
                (255, 69, 58),
                (255, 159, 10),
                (48, 209, 88),
                (191, 90, 242),
                (100, 210, 255),
                (255, 55, 95),
                (142, 142, 147),
            ];
            let (cr, cg, cb) = cols[hue];
            fill_ellipse(&rt, 40.0, y + 22.0, 15.0, 15.0, &rgb(cr, cg, cb));
            let init = pr.display.chars().next().unwrap_or('?').to_string();
            draw_text(&rt, st, &init, &rect(25.0, y + 7.0, 55.0, y + 37.0), 14.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(&rt, st, &pr.display, &rect(64.0, y + 4.0, cw - 120.0, y + 26.0), 14.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(&rt, st, &format!("{} · PID {} · {} threads", pr.exe, pr.pid, pr.threads), &rect(64.0, y + 24.0, cw - 120.0, y + 42.0), 11.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        y += 46.0;
    }
    // footer
    draw_line(&rt, 24.0, ch - 96.0, cw - 24.0, ch - 96.0, &p.line, 1.0);
    draw_text(&rt, st, "Você pode abrir esta janela pressionando Ctrl + Alt + Esc.", &rect(24.0, ch - 88.0, cw - 24.0, ch - 62.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let btn = rect(cw - 190.0, ch - 56.0, cw - 24.0, ch - 20.0);
    let enabled = st.sel >= 0 && !st.sheet;
    let btn_col = if enabled { p.accent } else { rgba(10, 132, 255, 0.35) };
    fill_rounded(&rt, &btn, 7.0, &btn_col);
    draw_text(&rt, st, "Forçar Encerrar", &btn, 13.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let rb = rect(24.0, ch - 56.0, 150.0, ch - 20.0);
    fill_rounded(&rt, &rb, 7.0, &p.chip_bg);
    draw_rounded(&rt, &rb, 7.0, &p.line, 1.0);
    draw_text(&rt, st, "Atualizar", &rb, 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    if st.sheet {
        // confirmation sheet
        let sh = rect(60.0, ch / 2.0 - 90.0, cw - 60.0, ch / 2.0 + 90.0);
        fill_rounded(&rt, &sh, 12.0, &p.chip_bg);
        draw_rounded(&rt, &sh, 12.0, &p.line, 1.0);
        let target = st.procs.get(st.sel as usize).map(|p| p.display.clone()).unwrap_or_default();
        if st.failed {
            draw_text(&rt, st, &format!("Não foi possível forçar o encerramento de “{}”.", target), &rect(sh.left + 20.0, sh.top + 16.0, sh.right - 20.0, sh.top + 44.0), 14.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            draw_text(&rt, st, "O aplicativo pode estar rodando como administrador.", &rect(sh.left + 20.0, sh.top + 48.0, sh.right - 20.0, sh.top + 76.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let ok = rect(sh.right - 120.0, sh.bottom - 52.0, sh.right - 20.0, sh.bottom - 16.0);
            fill_rounded(&rt, &ok, 7.0, &p.accent);
            draw_text(&rt, st, "OK", &ok, 13.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else {
            draw_text(&rt, st, &format!("Deseja forçar o encerramento de “{}”?", target), &rect(sh.left + 20.0, sh.top + 16.0, sh.right - 20.0, sh.top + 44.0), 14.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            draw_text(&rt, st, "Você perderá as alterações não salvas.", &rect(sh.left + 20.0, sh.top + 48.0, sh.right - 20.0, sh.top + 76.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let cancel = rect(sh.right - 240.0, sh.bottom - 52.0, sh.right - 132.0, sh.bottom - 16.0);
            let okb = rect(sh.right - 120.0, sh.bottom - 52.0, sh.right - 20.0, sh.bottom - 16.0);
            fill_rounded(&rt, &cancel, 7.0, &p.bg);
            draw_text(&rt, st, "Cancelar", &cancel, 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            fill_rounded(&rt, &okb, 7.0, &p.red);
            draw_text(&rt, st, "Forçar Encerrar", &okb, 12.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
    }
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn refresh() {
    let st = state();
    st.procs = snapshot_processes();
    if st.sel as usize >= st.procs.len() {
        st.sel = -1;
    }
    invalidate();
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    if st.sheet {
        let sh = rect(60.0, ch / 2.0 - 90.0, cw - 60.0, ch / 2.0 + 90.0);
        if st.failed {
            if in_rect(&rect(sh.right - 120.0, sh.bottom - 52.0, sh.right - 20.0, sh.bottom - 16.0), x, y) {
                st.sheet = false;
                st.failed = false;
                refresh();
            }
            invalidate();
            return;
        }
        if in_rect(&rect(sh.right - 240.0, sh.bottom - 52.0, sh.right - 132.0, sh.bottom - 16.0), x, y) {
            st.sheet = false;
            invalidate();
            return;
        }
        if in_rect(&rect(sh.right - 120.0, sh.bottom - 52.0, sh.right - 20.0, sh.bottom - 16.0), x, y) {
            let pid = st.procs.get(st.sel as usize).map(|p| p.pid);
            let mut ok = false;
            if let Some(pid) = pid {
                unsafe {
                    if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                        ok = TerminateProcess(h, 1).is_ok();
                        let _ = CloseHandle(h);
                    }
                }
            }
            if ok {
                st.sheet = false;
                refresh();
            } else {
                st.failed = true;
            }
            invalidate();
            return;
        }
        return;
    }
    if in_rect(&rect(24.0, ch - 56.0, 150.0, ch - 20.0), x, y) {
        refresh();
        return;
    }
    if in_rect(&rect(cw - 190.0, ch - 56.0, cw - 24.0, ch - 20.0), x, y) {
        if st.sel >= 0 {
            st.sheet = true;
            st.failed = false;
        }
        invalidate();
        return;
    }
    let mut ry = 70.0 - st.scroll;
    for i in 0..st.procs.len() {
        if in_rect(&rect(16.0, ry, cw - 16.0, ry + 44.0), x, y) {
            st.sel = i as i32;
            invalidate();
            return;
        }
        ry += 46.0;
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
        *g_cell().get() = Some(UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            procs: snapshot_processes(),
            sel: -1,
            hover: -1,
            sheet: false,
            failed: false,
            scroll: 0.0,
        });
        let _ = SetTimer(hwnd0, 1, 3000, None);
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
            WM_TIMER => {
                if has_state() && !state().sheet {
                    refresh();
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
            WM_MOUSEMOVE => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    let st = state();
                    let (cw, _) = client_size(hwnd);
                    let mut ry = 70.0 - st.scroll;
                    let mut hid = -1;
                    for i in 0..st.procs.len() {
                        if in_rect(&rect(16.0, ry, cw - 16.0, ry + 44.0), x, y) {
                            hid = i as i32;
                            break;
                        }
                        ry += 46.0;
                    }
                    if hid != st.hover {
                        st.hover = hid;
                        invalidate();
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
            WM_KEYDOWN => {
                if has_state() {
                    let st = state();
                    match wparam.0 as u32 {
                        0x1B => {
                            st.sheet = false;
                            st.failed = false;
                            invalidate();
                        }
                        0x26 => {
                            st.sel = (st.sel - 1).max(0);
                            invalidate();
                        }
                        0x28 => {
                            st.sel = (st.sel + 1).min(st.procs.len() as i32 - 1);
                            invalidate();
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// Keep the HANDLE import used (snapshot handle type) even where only
// referenced through the Toolhelp API above.
#[allow(dead_code)]
fn _use_handle(_h: HANDLE) {}
