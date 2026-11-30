//! Port of `src/shell/ponteiro.cpp` (`ponteiro` namespace in `shell.h`).
//!
//! Shake-to-locate the pointer (raw-input mouse tracking + cursor
//! magnification) and the Leopard cursor theme (registry scheme save /
//! restore). All functions are ported for real.

use crate::{from_wide, log_line, wide};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi, SetThreadDpiAwarenessContext};
use windows::Win32::System::Registry::{
    RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ,
    RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CopyIcon, CreateWindowExW, DefWindowProcW, DestroyCursor, DispatchMessageW, GetCursorInfo,
    GetMessageW, LoadCursorW, LoadImageW, MsgWaitForMultipleObjects,
    PeekMessageW, PostThreadMessageW, RegisterClassW, SetSystemCursor, SystemParametersInfoW, SYSTEM_CURSOR_ID,
    TranslateMessage, CURSORINFO, CURSOR_SHOWING, HCURSOR, HICON, HMENU,
    HWND_MESSAGE, IMAGE_CURSOR, LR_LOADFROMFILE, QS_ALLINPUT, SM_CXCURSOR, SPI_SETCURSORS,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WNDCLASSW, WM_INPUT, WM_QUIT,
};
use windows::core::{PCWSTR, PWSTR};

const WINDOW_MS: f64 = 700.0;
const SENSITIVITY: f32 = 4.0;
const MIN_DIAG: f32 = 90.0;
const FIRST: f32 = 4.0;
const STEP: f32 = 0.75;
const MAXMAG: f32 = 6.0;
const SLOW_MS: f64 = 110.0;
const HOLD_MS: f64 = 450.0;
const FAST: f32 = 1.1;
const GROW_MS: f64 = 200.0;
const SHRINK_MS: f64 = 170.0;
const WM_PT_PAUSA: u32 = 0x8000 + 0x50;

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    x: f32,
    y: f32,
}

struct Kind {
    ocr: u32,
    reg: &'static str,
    idc: PCWSTR,
}

const KINDS: &[Kind] = &[
    Kind { ocr: 32512, reg: "Arrow", idc: windows::Win32::UI::WindowsAndMessaging::IDC_ARROW },
    Kind { ocr: 32513, reg: "IBeam", idc: windows::Win32::UI::WindowsAndMessaging::IDC_IBEAM },
    Kind { ocr: 32649, reg: "Hand", idc: windows::Win32::UI::WindowsAndMessaging::IDC_HAND },
];

struct State {
    hist: VecDeque<Sample>,
    tid: u32,
    wnd: HWND,
    dpi_k: f32,
    kind: Option<usize>,
    file: String,
    cache: std::collections::HashMap<i32, HCURSOR>,
    base: i32,
    applied: i32,
    mag: f32,
    from: f32,
    target: f32,
    anim_at: f64,
    anim_ms: f64,
    last_shake: f64,
    last_fast: f64,
    prev_pt: POINT,
    prev_at: f64,
}

// `State` is only ever touched behind the `STATE` mutex (see `crate::Shared`).
unsafe impl Send for State {}
unsafe impl Sync for State {}

impl Default for State {
    fn default() -> Self {
        Self {
            hist: VecDeque::new(),
            tid: 0,
            wnd: HWND::default(),
            dpi_k: 1.0,
            kind: None,
            file: String::new(),
            cache: Default::default(),
            base: 32,
            applied: 0,
            mag: 1.0,
            from: 1.0,
            target: 1.0,
            anim_at: 0.0,
            anim_ms: GROW_MS,
            last_shake: 0.0,
            last_fast: 0.0,
            prev_pt: POINT::default(),
            prev_at: 0.0,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powf(3.0) / 2.0
    }
}

fn out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powf(3.0)
}

fn detect(now: f64, x: f32, y: f32, st: &mut State) -> bool {
    while let Some(f) = st.hist.front() {
        if now - f.t >= WINDOW_MS {
            st.hist.pop_front();
        } else {
            break;
        }
    }
    let same = |a: f32, b: f32| (a >= -1.0 && b >= -1.0) || (a <= 1.0 && b <= 1.0);
    if st.hist.len() >= 2 {
        let p = st.hist[st.hist.len() - 2];
        let q = st.hist[st.hist.len() - 1];
        if same(q.x - p.x, x - q.x) && same(q.y - p.y, y - q.y) {
            let last = st.hist.len() - 1;
            st.hist[last] = Sample { t: now, x, y };
            return false;
        }
    }
    st.hist.push_back(Sample { t: now, x, y });
    if st.hist.len() < 4 {
        return false;
    }
    let mut dist = 0.0f32;
    let (mut l, mut r, mut t, mut b) = (st.hist[0].x, st.hist[0].x, st.hist[0].y, st.hist[0].y);
    for i in 1..st.hist.len() {
        dist += ((st.hist[i].x - st.hist[i - 1].x).powi(2) + (st.hist[i].y - st.hist[i - 1].y).powi(2)).sqrt();
        l = l.min(st.hist[i].x);
        r = r.max(st.hist[i].x);
        t = t.min(st.hist[i].y);
        b = b.max(st.hist[i].y);
    }
    let diag = ((r - l).powi(2) + (b - t).powi(2)).sqrt();
    if diag < MIN_DIAG * st.dpi_k {
        return false;
    }
    if dist / diag > SENSITIVITY {
        st.hist.clear();
        return true;
    }
    false
}

fn current_kind() -> Option<usize> {
    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() || (ci.flags.0 & CURSOR_SHOWING.0) == 0 || ci.hCursor == HCURSOR::default() {
            return None;
        }
        for (i, k) in KINDS.iter().enumerate() {
            if let Ok(c) = LoadCursorW(HINSTANCE::default(), k.idc) {
                if c == ci.hCursor {
                    return Some(i);
                }
            }
        }
    }
    None
}

fn load_cursor(size: i32, st: &mut State) -> HCURSOR {
    if let Some(&c) = st.cache.get(&size) {
        return c;
    }
    let k = match st.kind {
        Some(i) => &KINDS[i],
        None => return HCURSOR::default(),
    };
    let c = unsafe {
        if st.file.is_empty() {
            LoadImageW(
                HINSTANCE::default(),
                PCWSTR(k.ocr as *const u16),
                IMAGE_CURSOR,
                size,
                size,
                windows::Win32::UI::WindowsAndMessaging::IMAGE_FLAGS(0),
            )
        } else {
            LoadImageW(
                HINSTANCE::default(),
                PCWSTR::from_raw(wide(&st.file).as_ptr()),
                IMAGE_CURSOR,
                size,
                size,
                LR_LOADFROMFILE,
            )
        }
    };
    let c = c.map(|h| HCURSOR(h.0)).unwrap_or_default();
    st.cache.insert(size, c);
    c
}

fn clear_cache(st: &mut State) {
    for (_, c) in st.cache.drain() {
        if c != HCURSOR::default() {
            unsafe {
                let _ = DestroyCursor(c);
            }
        }
    }
}

fn restore_scheme(st: &mut State) {
    if st.applied == 0 {
        return;
    }
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    st.applied = 0;
}

fn apply(mag: f32, st: &mut State) {
    if st.kind.is_none() {
        return;
    }
    let size = ((st.base as f32 * mag / 2.0).round() as i32) * 2;
    if mag <= 1.001 || size <= st.base {
        restore_scheme(st);
        return;
    }
    if size == st.applied {
        return;
    }
    let c = load_cursor(size, st);
    if c == HCURSOR::default() {
        return;
    }
    let ocr = KINDS[st.kind.unwrap()].ocr;
    unsafe {
        // `CopyCursor` does not exist in windows 0.58; it is documented as
        // equivalent to `CopyIcon` for cursors (both are opaque handle wrappers).
        let copy_icon = unsafe { CopyIcon(std::mem::transmute::<HCURSOR, HICON>(c)) };
        if let Ok(copy) = copy_icon {
            let copy: HCURSOR = unsafe { std::mem::transmute(copy) };
            if SetSystemCursor(copy, SYSTEM_CURSOR_ID(ocr)).is_ok() {
                st.applied = size;
            }
        }
    }
}

fn expand_env(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) => {
                let name = &after[..b];
                out.push_str(&std::env::var(name).unwrap_or_default());
                rest = &after[b + 1..];
            }
            None => {
                out.push_str(&rest[a..]);
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

fn begin(st: &mut State) {
    st.kind = current_kind();
    let Some(ki) = st.kind else { return };
    let k = &KINDS[ki];
    let mut raw = vec![0u16; 260];
    let mut cb = (raw.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide("Control Panel\\Cursors").as_ptr()),
            PCWSTR::from_raw(wide(k.reg).as_ptr()),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            None,
            Some(raw.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut cb),
        )
    };
    if r != windows::Win32::Foundation::ERROR_SUCCESS {
        st.kind = None;
        return;
    }
    let path = expand_env(&from_wide(&raw));
    let lower = path.to_lowercase();
    if lower.len() > 4 && lower.ends_with(".ani") {
        st.kind = None;
        return;
    }
    if path != st.file {
        clear_cache(st);
    }
    st.file = path;
    let dpi = unsafe { GetDpiForSystem() };
    let mut base = unsafe { GetSystemMetricsForDpi(SM_CXCURSOR, dpi) };
    if base < 16 {
        base = 32;
    }
    st.base = base;
}

fn animate(now: f64, st: &mut State) {
    let t = ((now - st.anim_at) / st.anim_ms) as f32;
    st.mag = st.from + (st.target - st.from) * if st.target < st.from { out_cubic(t) } else { in_out_cubic(t) };
    if t >= 1.0 {
        st.mag = st.target;
    }
    apply(st.mag, st);
}

fn animate_to(target: f32, now: f64, st: &mut State) {
    st.from = st.mag;
    st.target = target;
    st.anim_at = now;
    st.anim_ms = if target > st.mag { GROW_MS } else { SHRINK_MS };
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_PT_PAUSA {
        let rid = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: if w.0 != 0 { RIDEV_REMOVE } else { RIDEV_INPUTSINK },
            hwndTarget: if w.0 != 0 { HWND::default() } else { h },
        };
        let _ = RegisterRawInputDevices(&[rid], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        if w.0 != 0 {
            let mut st = state().lock().unwrap();
            st.hist.clear();
            animate_to(1.0, crate::now_ms(), &mut st);
        }
        return LRESULT(0);
    }
    if m == WM_INPUT {
        let mut ri: RAWINPUT = unsafe { std::mem::zeroed() };
        let mut sz = std::mem::size_of::<RAWINPUT>() as u32;
        let got = GetRawInputData(
            HRAWINPUT(l.0 as *mut std::ffi::c_void),
            RID_INPUT,
            Some(&mut ri as *mut RAWINPUT as *mut std::ffi::c_void),
            &mut sz,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if got != u32::MAX && ri.header.dwType == RIM_TYPEMOUSE.0 {
            let now = crate::now_ms();
            let lb = unsafe { GetAsyncKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON.0 as i32) };
            let rb = unsafe { GetAsyncKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON.0 as i32) };
            let mb = unsafe { GetAsyncKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_MBUTTON.0 as i32) };
            let mut st = state().lock().unwrap();
            if lb < 0 || rb < 0 || mb < 0 {
                st.hist.clear();
                return DefWindowProcW(h, m, w, l);
            }
            let mut p = POINT::default();
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_ok() {
                if st.prev_at <= 0.0 || now - st.prev_at >= 4.0 {
                    if st.prev_at > 0.0 && now - st.prev_at < 100.0 {
                        let v = (((p.x - st.prev_pt.x) as f64).powi(2) + ((p.y - st.prev_pt.y) as f64).powi(2)).sqrt() / (now - st.prev_at);
                        if v as f32 > FAST * st.dpi_k {
                            st.last_fast = now;
                        }
                    }
                    st.prev_pt = p;
                    st.prev_at = now;
                }
                if detect(now, p.x as f32, p.y as f32, &mut st) {
                    if st.target <= 1.0 {
                        begin(&mut st);
                    }
                    if st.kind.is_some() {
                        let target = if st.target <= 1.0 { FIRST } else { (st.target + STEP).min(MAXMAG) };
                        if target != st.target {
                            animate_to(target, now, &mut st);
                        }
                        st.last_shake = now;
                        st.last_fast = now;
                    }
                }
            }
        }
        return DefWindowProcW(h, m, w, l);
    }
    DefWindowProcW(h, m, w, l)
}

fn thread_main() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    {
        let mut st = state().lock().unwrap();
        st.tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        st.dpi_k = unsafe { GetDpiForSystem() } as f32 / 96.0;
    }
    let cls = wide("ShellPonteiro");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: windows::Win32::Foundation::HINSTANCE::default(),
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: PCWSTR::from_raw(cls.as_ptr()),
    };
    unsafe {
        let _ = RegisterClassW(&wc);
        let wnd = CreateWindowExW(
            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            HMENU::default(),
            HINSTANCE::default(),
            None,
        );
        let Ok(wnd) = wnd else {
            log_line("ponteiro: não foi possível criar a janela de mensagens");
            return;
        };
        {
            let mut st = state().lock().unwrap();
            st.wnd = wnd;
        }
        let rid = RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: RIDEV_INPUTSINK, hwndTarget: wnd };
        if RegisterRawInputDevices(&[rid], std::mem::size_of::<RAWINPUTDEVICE>() as u32).is_err() {
            log_line("ponteiro: sem raw input");
            return;
        }
        log_line("ponteiro: sacudir para localizar ligado");
        let mut msg = Default::default();
        loop {
            let (busy, mag, target) = {
                let st = state().lock().unwrap();
                (st.mag != st.target || st.target > 1.0, st.mag, st.target)
            };
            let _ = (mag, target);
            if !busy {
                if GetMessageW(&mut msg, HWND::default(), 0, 0).0 <= 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, windows::Win32::UI::WindowsAndMessaging::PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    let mut st = state().lock().unwrap();
                    restore_scheme(&mut st);
                    clear_cache(&mut st);
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let now = crate::now_ms();
            let mut st = state().lock().unwrap();
            if st.target > 1.0 && (now - st.last_fast > SLOW_MS || now - st.last_shake > HOLD_MS) {
                animate_to(1.0, now, &mut st);
                st.hist.clear();
            }
            if st.mag != st.target {
                animate(now, &mut st);
                let _ = DwmFlush();
            } else {
                drop(st);
                let _ = MsgWaitForMultipleObjects(None, BOOL(0), 30, QS_ALLINPUT);
                let mut st = state().lock().unwrap();
                if st.mag == 1.0 && st.target == 1.0 {
                    restore_scheme(&mut st);
                    st.kind = None;
                }
            }
        }
        let mut st = state().lock().unwrap();
        restore_scheme(&mut st);
        clear_cache(&mut st);
    }
}

/// `ponteiro::Start()` — start the shake-to-locate thread (when enabled).
pub fn start() {
    if crate::shell::setting("sacudir_ponteiro", "1") != "1" {
        return;
    }
    std::thread::spawn(thread_main);
}

/// `ponteiro::Stop()` — stop the thread and restore the cursor scheme.
pub fn stop() {
    let tid = state().lock().unwrap().tid;
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

/// `ponteiro::Pausar(p)` — pause/resume shake detection.
pub fn pausar(p: bool) {
    let wnd = state().lock().unwrap().wnd;
    if wnd != HWND::default() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(wnd, WM_PT_PAUSA, WPARAM(p as usize), LPARAM(0));
        }
    }
}

// ---- Leopard cursor theme --------------------------------------------------

struct Papel {
    reg: &'static str,
    arquivo: &'static str,
}

const LEO_CURSORES: &[Papel] = &[
    Papel { reg: "Arrow", arquivo: "Normal Select.cur" },
    Papel { reg: "Help", arquivo: "Help Select.cur" },
    Papel { reg: "AppStarting", arquivo: "RainbowSwirl-Background.ani" },
    Papel { reg: "Wait", arquivo: "RainbowSwirl-Busy.ani" },
    Papel { reg: "Crosshair", arquivo: "Precision Select.cur" },
    Papel { reg: "IBeam", arquivo: "Text Select.cur" },
    Papel { reg: "NWPen", arquivo: "Handwriting.cur" },
    Papel { reg: "No", arquivo: "Unavailable.cur" },
    Papel { reg: "SizeNS", arquivo: "Vertical Resize.cur" },
    Papel { reg: "SizeWE", arquivo: "Horizontal Resize.cur" },
    Papel { reg: "SizeNWSE", arquivo: "Diagonal Resize 1.cur" },
    Papel { reg: "SizeNESW", arquivo: "Diagonal Resize 2.cur" },
    Papel { reg: "SizeAll", arquivo: "Move.cur" },
    Papel { reg: "UpArrow", arquivo: "Alternate Select.cur" },
    Papel { reg: "Hand", arquivo: "Link Select.cur" },
];

const CUR_KEY: &str = "Control Panel\\Cursors";

fn leo_dir() -> String {
    let dir = crate::shell::dir();
    let base = dir.rfind('\\').map(|i| &dir[..i]).unwrap_or(&dir);
    format!("{base}\\cursor\\Leopard")
}

fn antes_path() -> std::path::PathBuf {
    let mut p = crate::appdata_shell();
    p.push("cursor-antes.txt");
    p
}

fn ler_cur(nome: Option<&str>) -> String {
    let mut v = vec![0u16; 1024];
    let mut cb = (v.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide(CUR_KEY).as_ptr()),
            nome.map(|n| PCWSTR::from_raw(wide(n).as_ptr())).unwrap_or(PCWSTR::null()),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
            None,
            Some(v.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut cb),
        )
    };
    if r != windows::Win32::Foundation::ERROR_SUCCESS {
        return String::new();
    }
    from_wide(&v)
}

fn gravar_cur(nome: Option<&str>, v: &str, expand: bool) {
    unsafe {
        let mut k = windows::Win32::System::Registry::HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR::from_raw(wide(CUR_KEY).as_ptr()), 0, KEY_SET_VALUE, &mut k) != windows::Win32::Foundation::ERROR_SUCCESS {
            return;
        }
        let w = wide(v);
        let _ = RegSetValueExW(
            k,
            nome.map(|n| PCWSTR::from_raw(wide(n).as_ptr())).unwrap_or(PCWSTR::null()),
            0,
            if expand { REG_EXPAND_SZ } else { REG_SZ },
            Some(unsafe { std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2) }),
        );
        let _ = windows::Win32::System::Registry::RegCloseKey(k);
    }
}

/// `ponteiro::TemaLeopard(on)` — apply / remove the Leopard cursor theme.
pub fn tema_leopard(on: bool) {
    let dir = leo_dir();
    let arrow = format!("{dir}\\Normal Select.cur");
    let ativo = ler_cur(Some("Arrow")).eq_ignore_ascii_case(&arrow);
    if on {
        if ativo {
            return;
        }
        if !std::path::Path::new(&arrow).exists() {
            log_line(&format!("cursor do Leopard: arquivos não encontrados em {dir}"));
            return;
        }
        if !antes_path().exists() {
            let mut txt = format!("(Default)={}\n", ler_cur(None));
            for p in LEO_CURSORES {
                txt.push_str(&format!("{}={}\n", p.reg, ler_cur(Some(p.reg))));
            }
            if std::fs::write(antes_path(), txt).is_err() {
                log_line("cursor do Leopard: não deu para guardar o anterior");
                return;
            }
        }
        gravar_cur(None, "Mac OS X Leopard", false);
        for p in LEO_CURSORES {
            gravar_cur(Some(p.reg), &format!("{dir}\\{}", p.arquivo), true);
        }
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                None,
                windows::Win32::UI::WindowsAndMessaging::SPIF_SENDCHANGE,
            );
        }
        log_line(&format!("cursor do Leopard aplicado (o anterior em {:?})", antes_path()));
        return;
    }
    let Ok(txt) = std::fs::read_to_string(antes_path()) else { return };
    let mut antes: Vec<(String, String)> = Vec::new();
    for line in txt.lines() {
        if let Some((k, v)) = line.split_once('=') {
            antes.push((k.to_string(), v.to_string()));
        }
    }
    if ativo {
        for (k, v) in &antes {
            if k == "(Default)" {
                gravar_cur(None, v, false);
            } else {
                gravar_cur(Some(k), v, true);
            }
        }
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                None,
                windows::Win32::UI::WindowsAndMessaging::SPIF_SENDCHANGE,
            );
        }
        log_line("cursor do Leopard: esquema anterior devolvido");
    }
    let _ = std::fs::remove_file(antes_path());
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::BOOL as _UnusedBool;
pub use windows::Win32::UI::Input::HRAWINPUT as _UnusedHraw;
