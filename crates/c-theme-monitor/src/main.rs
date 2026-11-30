#![windows_subsystem = "windows"]
#![allow(dead_code)]

//! C_Theme Monitor de Atividade (Activity Monitor).
//!
//! Port of `src/monitor/main.cpp`: Win32 window + Direct2D scene —
//! tabs CPU / Memória / Energia / Disco / Rede / GPU, process table
//! with the original's per-tab columns, live CPU history graph and
//! memory-pressure bar, search, and "Encerrar Processo". Process
//! enumeration uses the Toolhelp snapshot; per-process CPU is sampled
//! for real from `GetSystemTimes` + `GetProcessTimes` deltas (1 s
//! timer); per-process memory from `GetProcessMemoryInfo`; system
//! memory from `GlobalMemoryStatusEx`.
//!
//! Gaps vs the original (kept honest, not faked):
//! - GPU %, GPU time/memory, energy impact, disk bytes and network
//!   connections need PDH / ETW / DXGI counters that are not exposed
//!   by the `windows` crate features used here: those columns show
//!   "—" and the Energia / Disco / Rede / GPU tabs say so. CPU and
//!   Memória tabs are fully live.
//! - No per-process user name (needs token lookup) — the "Usuário"
//!   column shows "—".
//! - No process icons (the original draws app icons via WIC/PNG).

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};
use windows::Win32::System::Threading::{GetProcessTimes, GetSystemTimes, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeMonitor");
const WINDOW_TITLE: PCWSTR = w!("Monitor de Atividade");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

const TB: f32 = 96.0;
const TABS: [&str; 6] = ["CPU", "Memória", "Energia", "Disco", "Rede", "GPU"];

#[derive(Clone)]
struct Proc {
    pid: u32,
    name: String,
    threads: u32,
    cpu: f32,
    mem: u64,
}

fn ft_to_u64(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    tab: usize,
    procs: Vec<Proc>,
    prev_proc: HashMap<u32, u64>,
    prev_sys: (u64, u64, u64), // idle, kernel, user
    ncpu: u32,
    cpu_hist: Vec<f32>,
    mem_total: u64,
    mem_used: u64,
    mem_load: u32,
    sel: i32,
    hover: i32,
    search: String,
    search_focus: bool,
    confirm_kill: bool,
    scroll: f32,
}

impl UiState {
    fn sample(&mut self) {
        // system times
        let mut idle = FILETIME::default();
        let mut kern = FILETIME::default();
        let mut user = FILETIME::default();
        let sys_ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kern), Some(&mut user)).is_ok() };
        let (si, sk, su) = (ft_to_u64(idle), ft_to_u64(kern), ft_to_u64(user));
        let sys_delta = if sys_ok && self.prev_sys != (0, 0, 0) {
            let total = (sk + su).saturating_sub(self.prev_sys.1 + self.prev_sys.2);
            total
        } else {
            0
        };
        let sys_cpu = if sys_ok && self.prev_sys != (0, 0, 0) && sys_delta > 0 {
            let idle_d = si.saturating_sub(self.prev_sys.0);
            100.0 * (1.0 - idle_d as f32 / sys_delta as f32)
        } else {
            0.0
        };
        self.prev_sys = (si, sk, su);
        // memory
        let mut ms = MEMORYSTATUSEX::default();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut ms).is_ok() } {
            self.mem_total = ms.ullTotalPhys;
            self.mem_used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys);
            self.mem_load = ms.dwMemoryLoad;
        }
        // processes
        let mut procs: Vec<Proc> = Vec::new();
        let mut new_prev: HashMap<u32, u64> = HashMap::new();
        unsafe {
            if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut pe = PROCESSENTRY32W::default();
                pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32FirstW(snap, &mut pe).is_ok() {
                    loop {
                        let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                        let pid = pe.th32ProcessID;
                        let mut cpu = 0.0f32;
                        let mut mem = 0u64;
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut cr = FILETIME::default();
                            let mut ex = FILETIME::default();
                            let mut k = FILETIME::default();
                            let mut u = FILETIME::default();
                            if GetProcessTimes(h, &mut cr, &mut ex, &mut k, &mut u).is_ok() {
                                let ticks = ft_to_u64(k) + ft_to_u64(u);
                                new_prev.insert(pid, ticks);
                                if let Some(prev) = self.prev_proc.get(&pid) {
                                    if sys_delta > 0 {
                                        cpu = ticks.saturating_sub(*prev) as f32 / sys_delta as f32
                                            * 100.0
                                            * self.ncpu as f32;
                                    }
                                }
                            }
                            let _ = CloseHandle(h);
                        }
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) {
                            let mut pmc = PROCESS_MEMORY_COUNTERS::default();
                            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                            if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                                mem = pmc.WorkingSetSize as u64;
                            }
                            let _ = CloseHandle(h);
                        }
                        procs.push(Proc { pid, name, threads: pe.cntThreads, cpu, mem });
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
        self.prev_proc = new_prev;
        // sort per tab
        match self.tab {
            1 => procs.sort_by(|a, b| b.mem.cmp(&a.mem)),
            _ => procs.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
        }
        self.procs = procs;
        self.cpu_hist.push(sys_cpu);
        if self.cpu_hist.len() > 60 {
            self.cpu_hist.remove(0);
        }
    }

    fn shown(&self) -> Vec<Proc> {
        let q = self.search.to_lowercase();
        self.procs
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
            .cloned()
            .collect()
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
    unsafe { (*g_cell().get()).as_mut().expect("monitor ui not initialised") }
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

fn fmt_bytes(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1 << 30) as f64)
    } else if b >= 1 << 20 {
        format!("{:.1} MB", b as f64 / (1 << 20) as f64)
    } else if b >= 1 << 10 {
        format!("{} KB", b / (1 << 10))
    } else {
        format!("{} B", b)
    }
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
    green: D2D1_COLOR_F,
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
        green: rgb(48, 209, 88),
    }
}

fn columns(tab: usize) -> Vec<(&'static str, f32)> {
    match tab {
        0 => vec![("Nome do Processo", 0.0), ("% CPU", 120.0), ("Threads", 80.0), ("PID", 70.0)],
        1 => vec![("Nome do Processo", 0.0), ("Memória", 120.0), ("Threads", 80.0), ("PID", 70.0)],
        2 => vec![("Nome do Processo", 0.0), ("Impacto Energético", 160.0), ("% CPU", 90.0), ("PID", 70.0)],
        3 => vec![("Nome do Processo", 0.0), ("Bytes Gravados", 140.0), ("Bytes Lidos", 120.0), ("PID", 70.0)],
        4 => vec![("Nome do Processo", 0.0), ("Conexões", 110.0), ("Bytes Enviados", 140.0), ("PID", 70.0)],
        _ => vec![("Nome do Processo", 0.0), ("% GPU", 90.0), ("Memória da GPU", 150.0), ("PID", 70.0)],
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
    // tab bar
    let mut tx = 16.0;
    for (i, name) in TABS.iter().enumerate() {
        let w = 92.0;
        let r = rect(tx, 10.0, tx + w, 40.0);
        if st.tab == i {
            fill_rounded(&rt, &r, 7.0, &p.accent);
        } else {
            fill_rounded(&rt, &r, 7.0, &p.chip_bg);
        }
        let tab_col = if st.tab == i { rgb(255, 255, 255) } else { p.text };
        draw_text(&rt, st, name, &r, 12.0, st.tab == i, &tab_col, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        tx += w + 6.0;
    }
    // search
    let sr = rect(cw - 216.0, 10.0, cw - 16.0, 40.0);
    fill_rounded(&rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(&rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(&rt, st, &q, &rect(cw - 204.0, 10.0, cw - 28.0, 40.0), 12.0, false, if st.search.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    // CPU history graph + memory bar
    let gx = 16.0;
    let gw = 420.0;
    let gy = 48.0;
    let gh = 40.0;
    fill_rounded(&rt, &rect(gx, gy, gx + gw, gy + gh), 6.0, &p.chip_bg);
    let hist = st.cpu_hist.clone();
    if hist.len() > 1 {
        let maxv = 100.0f32;
        for i in 1..hist.len() {
            let x0 = gx + (i - 1) as f32 / 59.0 * gw;
            let x1 = gx + i as f32 / 59.0 * gw;
            let y0 = gy + gh - (hist[i - 1] / maxv * gh).clamp(0.0, gh);
            let y1 = gy + gh - (hist[i] / maxv * gh).clamp(0.0, gh);
            draw_line(&rt, x0, y0, x1, y1, &p.accent, 1.5);
        }
    }
    let cur = hist.last().copied().unwrap_or(0.0);
    draw_text(&rt, st, &format!("CPU: {:.0}%", cur), &rect(gx + gw + 12.0, gy, gx + gw + 130.0, gy + 20.0), 12.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(&rt, st, &format!("Memória: {} / {} ({}%)", fmt_bytes(st.mem_used), fmt_bytes(st.mem_total), st.mem_load), &rect(gx + gw + 12.0, gy + 20.0, cw - 16.0, gy + 40.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    // memory pressure bar
    let bx = gx + gw + 12.0;
    let bw = (cw - 16.0 - bx).min(300.0);
    fill_rounded(&rt, &rect(bx, gy + 26.0, bx + bw, gy + 34.0), 4.0, &p.line);
    let frac = if st.mem_total > 0 { st.mem_used as f32 / st.mem_total as f32 } else { 0.0 };
    let mc = if frac > 0.9 { p.red } else if frac > 0.75 { rgb(255, 159, 10) } else { p.green };
    fill_rounded(&rt, &rect(bx, gy + 26.0, bx + bw * frac, gy + 34.0), 4.0, &mc);
    // note for counter-less tabs
    if st.tab >= 2 {
        draw_text(&rt, st, "Contadores de GPU, energia, disco e rede exigem PDH/ETW — não disponíveis nesta passagem; as colunas mostram “—”.", &rect(16.0, 92.0, cw - 16.0, 112.0), 11.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    // column headers
    let cols = columns(st.tab);
    let head_y = if st.tab >= 2 { 112.0 } else { 96.0 };
    let mut cx = 24.0;
    let total_fixed: f32 = cols.iter().skip(1).map(|c| c.1).sum();
    let name_w = cw - 24.0 - total_fixed - 16.0;
    for (i, (name, w)) in cols.iter().enumerate() {
        let cwcol = if i == 0 { name_w } else { *w };
        draw_text(&rt, st, name, &rect(cx, head_y, cx + cwcol, head_y + 22.0), 12.0, true, &p.sub, if i == 0 { DWRITE_TEXT_ALIGNMENT_LEADING } else { DWRITE_TEXT_ALIGNMENT_TRAILING }, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        cx += cwcol;
    }
    draw_line(&rt, 16.0, head_y + 24.0, cw - 16.0, head_y + 24.0, &p.line, 1.0);
    // rows
    let rows = st.shown();
    let mut y = head_y + 28.0 - st.scroll;
    let row_h = 26.0;
    for (i, pr) in rows.iter().enumerate() {
        if y > ch - 56.0 {
            break;
        }
        if y + row_h >= head_y + 28.0 {
            let r = rect(8.0, y, cw - 8.0, y + row_h);
            if st.sel == i as i32 {
                fill_rounded(&rt, &r, 5.0, &p.sel);
            } else if st.hover == i as i32 {
                fill_rounded(&rt, &r, 5.0, &p.hover);
            }
            let mut cx = 24.0;
            for (ci, (_, w)) in cols.iter().enumerate() {
                let cwcol = if ci == 0 { name_w } else { *w };
                let val = match (st.tab, ci) {
                    (_, 0) => pr.name.clone(),
                    (0, 1) => format!("{:.1}%", pr.cpu),
                    (0, 2) => pr.threads.to_string(),
                    (0, 3) => pr.pid.to_string(),
                    (1, 1) => fmt_bytes(pr.mem),
                    (1, 2) => pr.threads.to_string(),
                    (1, 3) => pr.pid.to_string(),
                    (2, 1) => "—".into(),
                    (2, 2) => format!("{:.1}%", pr.cpu),
                    (2, 3) => pr.pid.to_string(),
                    (_, 3) => pr.pid.to_string(),
                    _ => "—".into(),
                };
                draw_text(&rt, st, &val, &rect(cx, y, cx + cwcol, y + row_h), 12.0, false, &p.text, if ci == 0 { DWRITE_TEXT_ALIGNMENT_LEADING } else { DWRITE_TEXT_ALIGNMENT_TRAILING }, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                cx += cwcol;
            }
        }
        y += row_h;
    }
    // footer: kill button
    let kb = rect(cw - 190.0, ch - 44.0, cw - 16.0, ch - 12.0);
    let enabled = st.sel >= 0;
    let kb_col = if enabled { p.red } else { rgba(255, 69, 58, 0.35) };
    fill_rounded(&rt, &kb, 7.0, &kb_col);
    draw_text(&rt, st, if st.confirm_kill { "Confirmar Encerrar?" } else { "Encerrar Processo" }, &kb, 12.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(&rt, st, &format!("{} processos", st.procs.len()), &rect(16.0, ch - 44.0, 300.0, ch - 12.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    st.search_focus = false;
    st.confirm_kill = false;
    // tabs
    let mut tx = 16.0;
    for i in 0..6 {
        if in_rect(&rect(tx, 10.0, tx + 92.0, 40.0), x, y) {
            st.tab = i;
            st.sel = -1;
            st.scroll = 0.0;
            st.sample();
            invalidate();
            return;
        }
        tx += 98.0;
    }
    if in_rect(&rect(cw - 216.0, 10.0, cw - 16.0, 40.0), x, y) {
        st.search_focus = true;
        invalidate();
        return;
    }
    if in_rect(&rect(cw - 190.0, ch - 44.0, cw - 16.0, ch - 12.0), x, y) {
        if st.sel >= 0 {
            if st.confirm_kill {
                let pid = st.shown().get(st.sel as usize).map(|p| p.pid);
                if let Some(pid) = pid {
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                            let _ = TerminateProcess(h, 1);
                            let _ = CloseHandle(h);
                        }
                    }
                }
                st.confirm_kill = false;
                st.sample();
            } else {
                st.confirm_kill = true;
            }
        }
        invalidate();
        return;
    }
    let head_y = if st.tab >= 2 { 112.0 } else { 96.0 };
    let rows = st.shown();
    let mut ry = head_y + 28.0 - st.scroll;
    for i in 0..rows.len() {
        if in_rect(&rect(8.0, ry, cw - 8.0, ry + 26.0), x, y) {
            st.sel = i as i32;
            invalidate();
            return;
        }
        ry += 26.0;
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
        let mut si = SYSTEM_INFO::default();
        GetSystemInfo(&mut si);
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            tab: 0,
            procs: Vec::new(),
            prev_proc: HashMap::new(),
            prev_sys: (0, 0, 0),
            ncpu: si.dwNumberOfProcessors.max(1),
            cpu_hist: Vec::new(),
            mem_total: 0,
            mem_used: 0,
            mem_load: 0,
            sel: -1,
            hover: -1,
            search: String::new(),
            search_focus: false,
            confirm_kill: false,
            scroll: 0.0,
        };
        st.sample();
        *g_cell().get() = Some(st);
        let _ = SetTimer(hwnd0, 1, 1000, None);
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
                if has_state() {
                    state().sample();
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
            WM_MOUSEMOVE => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    let st = state();
                    let (cw, _) = client_size(hwnd);
                    let head_y = if st.tab >= 2 { 112.0 } else { 96.0 };
                    let rows = st.shown();
                    let mut ry = head_y + 28.0 - st.scroll;
                    let mut hid = -1;
                    for i in 0..rows.len() {
                        if in_rect(&rect(8.0, ry, cw - 8.0, ry + 26.0), x, y) {
                            hid = i as i32;
                            break;
                        }
                        ry += 26.0;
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
                        st.confirm_kill = false;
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

// Keep the HANDLE import used.
#[allow(dead_code)]
fn _use_handle(_h: HANDLE) {}
