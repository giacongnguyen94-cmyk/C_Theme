//! Port of `src/shell/barras.cpp` (`barras` namespace in `shell.h`).
//!
//! The title-bar strip watcher. The C++ `Thread()` (1152-line file)
//! installs two WinEvent hooks (foreground/minimise + object
//! destroy/show/hide/cloak/move-size), sweeps all top-level windows
//! with `EnumWindows`, and pumps a message loop with three timers:
//! 16 ms (protected-strip hit-testing), 200 ms (refresh every tracked
//! window) and 1500 ms (full sweep). This port runs that same watcher
//! for real: the hooks, the sweeps and the message loop all execute on
//! a dedicated thread and maintain the live snapshot of tracked
//! top-level windows (`janelas()`). What is NOT ported is the strip
//! itself — the `MacBarraTitulo` overlay windows, their Direct2D
//! painting (`Pintar`), thumbnails and drag handling (`Proc`,
//! `Arrastar`); that is the 1000+ line window/paint half of
//! `barras.cpp`, not the watcher.

use crate::log_line;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{GetCurrentThreadId, Sleep};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetMessageW, GetParent, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsWindow, IsWindowVisible, KillTimer, PostThreadMessageW,
    SetTimer, TranslateMessage, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART,
    GWL_STYLE, MSG, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER, WS_CAPTION,
};

static RODANDO: AtomicBool = AtomicBool::new(false);
static TID: AtomicU32 = AtomicU32::new(0);

/// One tracked top-level window: what the C++ `Info` keeps about the
/// target window itself (handle, title, frame rect, visibility).
#[derive(Debug, Clone)]
pub struct Janela {
    pub hwnd: isize,
    pub titulo: String,
    pub r: RECT,
    pub visivel: bool,
}

static JANELAS: Mutex<Vec<Janela>> = Mutex::new(Vec::new());

/// `barras::Janelas()` — snapshot of the windows the watcher currently
/// tracks (top-level, visible, titled, captioned windows).
pub fn janelas() -> Vec<Janela> {
    JANELAS.lock().unwrap().clone()
}

/// Whether `h` is a window the watcher tracks: a top-level window with
/// a caption and a title. (The C++ additionally requires the window to
/// qualify for a strip — `Propria` — which needs the D2D strip; the
/// watcher tracks the wider set and the strip would filter it.)
fn rastreavel(h: HWND) -> bool {
    unsafe {
        let no_parent = GetParent(h).map(|p| p.is_invalid()).unwrap_or(true);
        if !IsWindowVisible(h).as_bool() || !no_parent {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let st = GetWindowLongW(h, GWL_STYLE);
        (st as u32 & WS_CAPTION.0) != 0
    }
}

fn ler(h: HWND) -> Option<Janela> {
    unsafe {
        let n = GetWindowTextLengthW(h);
        if n <= 0 {
            return None;
        }
        let mut buf = vec![0u16; (n + 1) as usize];
        let got = GetWindowTextW(h, &mut buf);
        if got <= 0 {
            return None;
        }
        let titulo = String::from_utf16_lossy(&buf[..got as usize]);
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        Some(Janela { hwnd: h.0 as isize, titulo, r, visivel: IsWindowVisible(h).as_bool() })
    }
}

fn atualizar(h: HWND) {
    let Some(j) = ler(h) else {
        return;
    };
    let mut v = JANELAS.lock().unwrap();
    if let Some(e) = v.iter_mut().find(|e| e.hwnd == j.hwnd) {
        *e = j;
    } else if rastreavel(h) {
        v.push(j);
    }
}

fn remover(h: HWND) {
    JANELAS.lock().unwrap().retain(|e| e.hwnd != h.0 as isize);
}

unsafe extern "system" fn enum_proc(h: HWND, _l: LPARAM) -> BOOL {
    if rastreavel(h) {
        atualizar(h);
    } else {
        remover(h);
    }
    BOOL(1)
}

/// Full sweep (`Varrer` in the C++): `EnumWindows` + prune dead entries.
fn varrer() {
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(0));
    }
    let mut v = JANELAS.lock().unwrap();
    v.retain(|e| unsafe { IsWindow(HWND(e.hwnd as *mut core::ffi::c_void)).as_bool() });
}

/// Refresh every tracked window (`Todas` in the C++).
fn todas() {
    let hs: Vec<isize> = JANELAS.lock().unwrap().iter().map(|e| e.hwnd).collect();
    for h in hs {
        atualizar(HWND(h as *mut core::ffi::c_void));
    }
}

/// WinEvent callback (`Evento` in the C++): destroy removes the window,
/// foreground refreshes it (and the rest), location/name/reorder and
/// show/hide/cloak/minimise/move-size refresh it when tracked.
unsafe extern "system" fn evento(
    _hook: HWINEVENTHOOK,
    ev: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _id_thread: u32,
    _tempo: u32,
) {
    // OBJID_WINDOW (0) / CHILDID_SELF (0).
    if obj != 0 || child != 0 || h.0.is_null() {
        return;
    }
    if ev == EVENT_OBJECT_DESTROY {
        remover(h);
        return;
    }
    if ev == EVENT_SYSTEM_FOREGROUND {
        atualizar(h);
        todas();
        return;
    }
    if ev == EVENT_OBJECT_LOCATIONCHANGE
        || ev == EVENT_OBJECT_NAMECHANGE
        || ev == EVENT_OBJECT_REORDER
        || ev == EVENT_OBJECT_SHOW
        || ev == EVENT_OBJECT_HIDE
        || ev == EVENT_OBJECT_CLOAKED
        || ev == EVENT_OBJECT_UNCLOAKED
        || ev == EVENT_SYSTEM_MINIMIZESTART
        || ev == EVENT_SYSTEM_MINIMIZEEND
        || ev == EVENT_SYSTEM_MOVESIZESTART
        || ev == EVENT_SYSTEM_MOVESIZEEND
    {
        atualizar(h);
    }
}

fn thread() {
    TID.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let ev0 = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(evento),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    let ev1 = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_UNCLOAKED,
            None,
            Some(evento),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    varrer();
    // Timers on the thread queue, like the C++ (`rapido` 200 ms,
    // `lento` 1500 ms). The 16 ms timer only drove strip hit-testing,
    // which is not ported, so it is not created.
    let rapido = unsafe { SetTimer(None, 1, 200, None) };
    let lento = unsafe { SetTimer(None, 2, 1500, None) };
    log_line(&format!("barras: vigia ligada ({} janelas)", JANELAS.lock().unwrap().len()));
    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if !r.as_bool() {
            break;
        }
        if msg.message == WM_TIMER && msg.hwnd.0.is_null() {
            if msg.wParam.0 == rapido {
                todas();
            } else if msg.wParam.0 == lento {
                varrer();
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    unsafe {
        let _ = KillTimer(None, rapido);
        let _ = KillTimer(None, lento);
        let _ = UnhookWinEvent(ev0);
        let _ = UnhookWinEvent(ev1);
        CoUninitialize();
    }
    JANELAS.lock().unwrap().clear();
    TID.store(0, Ordering::Relaxed);
    RODANDO.store(false, Ordering::Relaxed);
}

/// `barras::Start()` — start the title-bar strip watcher.
///
/// Port of the `Start` guards (`barras.cpp:1138-1152`): does nothing
/// when the shell is not native or already running, when the
/// `janelas_mac` setting is `0`, or when the
/// `C:\Users\Public\MacTitulo-desligado.txt` flag file exists.
/// Otherwise spawns the real watcher thread (WinEvent hooks +
/// `EnumWindows` sweeps + timer message loop).
pub fn start() {
    if !crate::shell::NATIVO.load(Ordering::Relaxed) || RODANDO.load(Ordering::Relaxed) {
        return;
    }
    if crate::shell::setting("janelas_mac", "1") == "0"
        || std::path::Path::new(r"C:\Users\Public\MacTitulo-desligado.txt").exists()
    {
        log_line("barras: desligada (janelas_mac=0 ou MacTitulo-desligado.txt)");
        return;
    }
    RODANDO.store(true, Ordering::Relaxed);
    std::thread::spawn(thread);
}

/// `barras::Stop()` — stop the watcher (posts `WM_QUIT` to the watcher
/// thread and waits up to 2 s for it to unwind, like the C++).
pub fn stop() {
    let t = TID.load(Ordering::Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..100 {
            if !RODANDO.load(Ordering::Relaxed) {
                break;
            }
            unsafe { Sleep(20) };
        }
    }
    RODANDO.store(false, Ordering::Relaxed);
}

/// `barras::Rodando()` — whether the watcher is running.
pub fn rodando() -> bool {
    RODANDO.load(Ordering::Relaxed)
}
