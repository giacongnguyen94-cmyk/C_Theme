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
//! - GPU, energy, disk and network columns are real: per-process
//!   GPU utilisation / GPU memory / GPU time come from PDH
//!   (`\GPU Engine(*)\Utilization Percentage`,
//!   `\GPU Engine(*)\Running Time`,
//!   `\GPU Process Memory(*)\Dedicated Usage`,
//!   `\GPU Adapter Memory(*)\Dedicated Usage`);
//!   disk bytes/ops come from `GetProcessIoCounters`; energy
//!   impact is the original's formula (`%CPU + IO MB/s * 0.5`);
//!   connections are counted with `GetExtendedTcpTable` /
//!   `GetExtendedUdpTable` (IPv4 + IPv6).
//! - No per-process "App Nap" state (the original queries
//!   `QueryProcessState` — no documented Rust binding here) and no
//!   DXGI adapter name / total VRAM (the PDH adapter counter gives
//!   used dedicated memory only).
//! - No per-process user name (needs token lookup) — the "Usuário"
//!   column shows "—".
//! - No process icons (the original draws app icons via WIC/PNG).

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, ERROR_SUCCESS, FILETIME, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO};
use windows::Win32::System::Threading::{GetProcessIoCounters, GetProcessTimes, GetSystemTimes, OpenProcess, TerminateProcess, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ};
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
    gpu: f32,
    gpu_mem: u64,
    gpu_time: u64, // running time, 100 ns ticks (PDH raw)
    engine: String,
    energy: f64,
    rd_bytes: u64,
    wr_bytes: u64,
    rd_ops: u64,
    wr_ops: u64,
    conns: u32,
}

fn ft_to_u64(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Per-process GPU data sampled from PDH.
#[derive(Default)]
struct GpuData {
    pct: f32,
    time: u64,
    mem: u64,
    engine: String,
}

fn wide_pc(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn pwstr_to_string(p: PWSTR) -> String {
    unsafe {
        if p.0.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *p.0.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len))
    }
}

/// Formatted (`PDH_FMT_DOUBLE`) counter array: (instance, value).
fn pdh_fmt_array(counter: isize) -> Vec<(String, f64)> {
    unsafe {
        let mut size = 0u32;
        let mut count = 0u32;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA
            || size == 0
        {
            return Vec::new();
        }
        let mut buf = vec![0u8; size as usize];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != ERROR_SUCCESS.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..count as usize {
            let it = &*items.add(i);
            let v = if it.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || it.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA {
                it.FmtValue.Anonymous.doubleValue
            } else {
                0.0
            };
            out.push((pwstr_to_string(it.szName), v));
        }
        out
    }
}

/// Raw counter array: (instance, first raw value).
fn pdh_raw_array(counter: isize) -> Vec<(String, i64)> {
    unsafe {
        let mut size = 0u32;
        let mut count = 0u32;
        if PdhGetRawCounterArrayW(counter, &mut size, &mut count, None) != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; size as usize];
        let items = buf.as_mut_ptr() as *mut PDH_RAW_COUNTER_ITEM_W;
        if PdhGetRawCounterArrayW(counter, &mut size, &mut count, Some(items)) != ERROR_SUCCESS.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..count as usize {
            let it = &*items.add(i);
            out.push((pwstr_to_string(it.szName), it.RawValue.FirstValue));
        }
        out
    }
}

/// GPU counter instance names look like
/// `pid_1234_luid_0x00000000_0x000030A9_phys_0_eng_0_engtype_3D`.
fn pid_of(inst: &str) -> u32 {
    inst.find("pid_")
        .and_then(|i| {
            let rest = &inst[i + 4..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().ok()
        })
        .unwrap_or(0)
}

fn eng_of(inst: &str) -> String {
    inst.find("engtype_")
        .map(|i| inst[i + 8..].to_string())
        .unwrap_or_default()
}

fn eng_name(t: &str) -> String {
    if t == "3D" {
        "3D".to_string()
    } else if let Some(rest) = t.strip_prefix("VideoDecode") {
        let _ = rest;
        "Vídeo (decodificação)".to_string()
    } else if t.starts_with("VideoEncode") {
        "Vídeo (codificação)".to_string()
    } else if t.starts_with("VideoProcessing") {
        "Processamento de vídeo".to_string()
    } else if t.starts_with("Copy") {
        "Cópia".to_string()
    } else if t.starts_with("Compute") {
        "Computação".to_string()
    } else if t.starts_with("Security") {
        "Segurança".to_string()
    } else {
        t.to_string()
    }
}

/// Count TCP + UDP sockets per pid (IPv4 + IPv6), like the
/// original's `CountConnections`.
fn count_connections() -> HashMap<u32, u32> {
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut add = |pid: u32| {
        if pid != 0 {
            *map.entry(pid).or_insert(0) += 1;
        }
    };
    unsafe {
        for fam in [2u32, 23u32] {
            // AF_INET = 2, AF_INET6 = 23.
            let mut sz = 0u32;
            let _ = GetExtendedTcpTable(None, &mut sz, BOOL::from(false), fam, TCP_TABLE_OWNER_PID_ALL, 0);
            if sz > 0 {
                let mut buf = vec![0u8; sz as usize + 4096];
                let mut sz2 = buf.len() as u32;
                if GetExtendedTcpTable(
                    Some(buf.as_mut_ptr() as *mut _),
                    &mut sz2,
                    BOOL::from(false),
                    fam,
                    TCP_TABLE_OWNER_PID_ALL,
                    0,
                ) == ERROR_SUCCESS.0
                {
                    let n = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                    let base = buf.as_ptr().add(4);
                    if fam == 2 {
                        let row = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
                        for i in 0..n {
                            let r = &*(base.add(i * row) as *const MIB_TCPROW_OWNER_PID);
                            add(r.dwOwningPid);
                        }
                    } else {
                        let row = std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
                        for i in 0..n {
                            let r = &*(base.add(i * row) as *const MIB_TCP6ROW_OWNER_PID);
                            add(r.dwOwningPid);
                        }
                    }
                }
            }
            let mut sz = 0u32;
            let _ = GetExtendedUdpTable(None, &mut sz, BOOL::from(false), fam, UDP_TABLE_OWNER_PID, 0);
            if sz > 0 {
                let mut buf = vec![0u8; sz as usize + 4096];
                let mut sz2 = buf.len() as u32;
                if GetExtendedUdpTable(
                    Some(buf.as_mut_ptr() as *mut _),
                    &mut sz2,
                    BOOL::from(false),
                    fam,
                    UDP_TABLE_OWNER_PID,
                    0,
                ) == ERROR_SUCCESS.0
                {
                    let n = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                    let base = buf.as_ptr().add(4);
                    if fam == 2 {
                        let row = std::mem::size_of::<MIB_UDPROW_OWNER_PID>();
                        for i in 0..n {
                            let r = &*(base.add(i * row) as *const MIB_UDPROW_OWNER_PID);
                            add(r.dwOwningPid);
                        }
                    } else {
                        let row = std::mem::size_of::<MIB_UDP6ROW_OWNER_PID>();
                        for i in 0..n {
                            let r = &*(base.add(i * row) as *const MIB_UDP6ROW_OWNER_PID);
                            add(r.dwOwningPid);
                        }
                    }
                }
            }
        }
    }
    map
}

fn fmt_gpu_time(ticks: u64) -> String {
    let secs = ticks / 10_000_000;
    if secs < 60 {
        format!("{} s", secs)
    } else if secs < 3600 {
        format!("{}:{:02}", secs / 60, secs % 60)
    } else {
        format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
    }
}

/// Header height: the GPU tab shows a live GPU summary line.
fn head_y(tab: usize) -> f32 {
    if tab == 5 {
        112.0
    } else {
        96.0
    }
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
    gpu_query: isize,
    gpu_util: isize,
    gpu_time_c: isize,
    gpu_mem_c: isize,
    gpu_adapt_c: isize,
    gpu_total: f64,
    gpu_used_mem: u64,
    gpu_ok: bool,
    prev_io: HashMap<u32, (u64, u64)>,
    last_sample: Option<std::time::Instant>,
}

impl UiState {
    /// Open the PDH query and add the four GPU counters. The first
    /// `PdhCollectQueryData` only seeds the counters; formatted
    /// values become valid from the second sample on.
    fn gpu_init(&mut self) {
        unsafe {
            let mut q: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != ERROR_SUCCESS.0 || q == 0 {
                return;
            }
            let add = |q: isize, path: &str| -> isize {
                let w = wide_pc(path);
                let mut c: isize = 0;
                if PdhAddEnglishCounterW(q, PCWSTR(w.as_ptr()), 0, &mut c) == ERROR_SUCCESS.0 {
                    c
                } else {
                    0
                }
            };
            self.gpu_query = q;
            self.gpu_util = add(q, "\\GPU Engine(*)\\Utilization Percentage");
            self.gpu_time_c = add(q, "\\GPU Engine(*)\\Running Time");
            self.gpu_mem_c = add(q, "\\GPU Process Memory(*)\\Dedicated Usage");
            self.gpu_adapt_c = add(q, "\\GPU Adapter Memory(*)\\Dedicated Usage");
            self.gpu_ok = self.gpu_util != 0;
        }
    }

    /// Collect the PDH GPU counters once; returns per-pid data and
    /// updates the total GPU utilisation (max engine total, like
    /// the original) and the used dedicated adapter memory.
    fn gpu_sample(&mut self) -> HashMap<u32, GpuData> {
        let mut map: HashMap<u32, GpuData> = HashMap::new();
        if self.gpu_query == 0 {
            return map;
        }
        unsafe {
            let _ = PdhCollectQueryData(self.gpu_query);
        }
        let mut engine_totals: HashMap<String, f64> = HashMap::new();
        for (inst, v) in pdh_fmt_array(self.gpu_util) {
            let pid = pid_of(&inst);
            if pid == 0 {
                continue;
            }
            let e = eng_of(&inst);
            *engine_totals.entry(e.clone()).or_insert(0.0) += v;
            let d = map.entry(pid).or_default();
            d.pct += v as f32;
            if d.engine.is_empty() {
                d.engine = eng_name(&e);
            }
        }
        self.gpu_total = engine_totals.values().cloned().fold(0.0f64, f64::max);
        for (inst, v) in pdh_raw_array(self.gpu_time_c) {
            let pid = pid_of(&inst);
            if pid != 0 {
                map.entry(pid).or_default().time += v.max(0) as u64;
            }
        }
        for (inst, v) in pdh_raw_array(self.gpu_mem_c) {
            let pid = pid_of(&inst);
            if pid != 0 {
                map.entry(pid).or_default().mem += v.max(0) as u64;
            }
        }
        self.gpu_used_mem = pdh_raw_array(self.gpu_adapt_c)
            .into_iter()
            .map(|(_, v)| v.max(0) as u64)
            .max()
            .unwrap_or(0);
        map
    }

    fn sample(&mut self) {
        let now = std::time::Instant::now();
        let elapsed = self
            .last_sample
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);
        self.last_sample = Some(now);
        let gpu = self.gpu_sample();
        let conns = count_connections();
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
        let mut new_io: HashMap<u32, (u64, u64)> = HashMap::new();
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
                        let mut rd = 0u64;
                        let mut wr = 0u64;
                        let mut rd_ops = 0u64;
                        let mut wr_ops = 0u64;
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut io = IO_COUNTERS::default();
                            if GetProcessIoCounters(h, &mut io).is_ok() {
                                rd = io.ReadTransferCount;
                                wr = io.WriteTransferCount;
                                rd_ops = io.ReadOperationCount;
                                wr_ops = io.WriteOperationCount;
                            }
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
                        // Energy impact, the original's formula:
                        // `%CPU + IO MB/s * 0.5`.
                        let (prd, pwr) = self.prev_io.get(&pid).copied().unwrap_or((0, 0));
                        let io_delta = rd.saturating_sub(prd) + wr.saturating_sub(pwr);
                        let io_mbs = if elapsed > 0.0 { io_delta as f64 / elapsed / 1_000_000.0 } else { 0.0 };
                        let energy = cpu as f64 + io_mbs * 0.5;
                        new_io.insert(pid, (rd, wr));
                        let g = gpu.get(&pid);
                        procs.push(Proc {
                            pid,
                            name,
                            threads: pe.cntThreads,
                            cpu,
                            mem,
                            gpu: g.map(|d| d.pct).unwrap_or(0.0),
                            gpu_mem: g.map(|d| d.mem).unwrap_or(0),
                            gpu_time: g.map(|d| d.time).unwrap_or(0),
                            engine: g.map(|d| d.engine.clone()).unwrap_or_default(),
                            energy,
                            rd_bytes: rd,
                            wr_bytes: wr,
                            rd_ops,
                            wr_ops,
                            conns: conns.get(&pid).copied().unwrap_or(0),
                        });
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
        }
        self.prev_proc = new_prev;
        self.prev_io = new_io;
        // sort per tab
        match self.tab {
            1 => procs.sort_by(|a, b| b.mem.cmp(&a.mem)),
            2 => procs.sort_by(|a, b| b.energy.partial_cmp(&a.energy).unwrap_or(std::cmp::Ordering::Equal)),
            3 => procs.sort_by(|a, b| (b.rd_bytes + b.wr_bytes).cmp(&(a.rd_bytes + a.wr_bytes))),
            4 => procs.sort_by(|a, b| b.conns.cmp(&a.conns)),
            5 => procs.sort_by(|a, b| b.gpu.partial_cmp(&a.gpu).unwrap_or(std::cmp::Ordering::Equal)),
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
        2 => vec![("Nome do Processo", 0.0), ("Impacto Energético", 150.0), ("% CPU", 80.0), ("% GPU", 80.0), ("PID", 70.0)],
        3 => vec![("Nome do Processo", 0.0), ("Bytes Gravados", 130.0), ("Bytes Lidos", 110.0), ("Gravações", 100.0), ("Leituras", 100.0), ("PID", 70.0)],
        4 => vec![("Nome do Processo", 0.0), ("Conexões", 100.0), ("Bytes Gravados", 130.0), ("Bytes Lidos", 110.0), ("PID", 70.0)],
        _ => vec![("Nome do Processo", 0.0), ("% GPU", 80.0), ("Tempo de GPU", 120.0), ("Memória da GPU", 140.0), ("Motor", 150.0), ("PID", 70.0)],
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
    // live GPU summary on the GPU tab
    if st.tab == 5 {
        let gpu_line = if st.gpu_ok {
            format!("GPU: {:.0}% — {} de memória dedicada em uso.", st.gpu_total, fmt_bytes(st.gpu_used_mem))
        } else {
            "Contadores de GPU (PDH) indisponíveis neste sistema.".to_string()
        };
        draw_text(&rt, st, &gpu_line, &rect(16.0, 92.0, cw - 16.0, 112.0), 11.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    // column headers
    let cols = columns(st.tab);
    let head_y = head_y(st.tab);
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
                    (2, 1) => format!("{:.1}", pr.energy),
                    (2, 2) => format!("{:.1}%", pr.cpu),
                    (2, 3) => format!("{:.1}%", pr.gpu),
                    (2, 4) => pr.pid.to_string(),
                    (3, 1) => fmt_bytes(pr.wr_bytes),
                    (3, 2) => fmt_bytes(pr.rd_bytes),
                    (3, 3) => pr.wr_ops.to_string(),
                    (3, 4) => pr.rd_ops.to_string(),
                    (3, 5) => pr.pid.to_string(),
                    (4, 1) => pr.conns.to_string(),
                    (4, 2) => fmt_bytes(pr.wr_bytes),
                    (4, 3) => fmt_bytes(pr.rd_bytes),
                    (4, 4) => pr.pid.to_string(),
                    (5, 1) => format!("{:.1}%", pr.gpu),
                    (5, 2) => fmt_gpu_time(pr.gpu_time),
                    (5, 3) => fmt_bytes(pr.gpu_mem),
                    (5, 4) => pr.engine.clone(),
                    (5, 5) => pr.pid.to_string(),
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
    let head_y = head_y(st.tab);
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
            gpu_query: 0,
            gpu_util: 0,
            gpu_time_c: 0,
            gpu_mem_c: 0,
            gpu_adapt_c: 0,
            gpu_total: 0.0,
            gpu_used_mem: 0,
            gpu_ok: false,
            prev_io: HashMap::new(),
            last_sample: None,
        };
        st.gpu_init();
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
                    let head_y = head_y(st.tab);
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
