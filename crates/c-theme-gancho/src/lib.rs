//! `c-theme-gancho` — Rust port of `src/janelas/gancho.cpp`
//! (`C_ThemeGancho.dll`).
//!
//! The hook trampoline: `GetMsgProc` opens the shared file mapping
//! `Local\C_ThemeGanchoMapa1` (`GanchoMapa` in `src/comum/gancho_mapa.h`),
//! reloads the real DLL (`real64`/`real32`) when the generation
//! changes, and forwards the hook call; otherwise it calls
//! `CallNextHookEx`.

use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{BOOL, HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{FILE_MAP_READ, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile};
use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process};
use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, HHOOK};
use windows::core::{PCSTR, PCWSTR};

/// `GanchoMapa` — the shared map (`src/comum/gancho_mapa.h`).
#[repr(C)]
pub struct GanchoMapa {
    pub tamanho: u32,
    pub gen: i32,
    pub real64: [u16; 520],
    pub real32: [u16; 520],
    pub gancho32: [u16; 520],
}

impl Default for GanchoMapa {
    fn default() -> Self {
        Self { tamanho: 0, gen: 0, real64: [0; 520], real32: [0; 520], gancho32: [0; 520] }
    }
}

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_mapa() -> Option<GanchoMapa> {
    unsafe {
        let h = OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR::from_raw(wide("Local\\C_ThemeGanchoMapa1").as_ptr())).ok()?;
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            return None;
        }
        let mapa = std::ptr::read_unaligned(view.Value as *const GanchoMapa);
        let _ = UnmapViewOfFile(view);
        let _ = windows::Win32::Foundation::CloseHandle(h);
        Some(mapa)
    }
}

type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

struct Cached {
    gen: i32,
    path: String,
    proc_: Option<HookProc>,
}

static CACHED: OnceLock<Mutex<Option<Cached>>> = OnceLock::new();

fn cached() -> &'static Mutex<Option<Cached>> {
    CACHED.get_or_init(|| Mutex::new(None))
}

fn real_proc() -> Option<HookProc> {
    let mapa = read_mapa()?;
    let is_wow64 = unsafe {
        let mut wow64 = BOOL(0);
        let _ = IsWow64Process(GetCurrentProcess(), &mut wow64);
        wow64.as_bool()
    };
    let real = if is_wow64 { from_wide(&mapa.real32) } else { from_wide(&mapa.real64) };
    if real.is_empty() {
        return None;
    }
    let mut c = cached().lock().unwrap();
    if let Some(c) = c.as_ref() {
        if c.gen == mapa.gen && c.path == real {
            return c.proc_;
        }
    }
    // (Re)load the real DLL.
    let proc_ = unsafe {
        let dll = LoadLibraryW(PCWSTR::from_raw(wide(&real).as_ptr())).ok()?;
        let addr = GetProcAddress(dll, PCSTR(b"GetMsgProc\0".as_ptr()))?;
        Some(std::mem::transmute::<*mut core::ffi::c_void, HookProc>(addr as *mut core::ffi::c_void))
    };
    *c = Some(Cached { gen: mapa.gen, path: real, proc_ });
    proc_
}

/// `GetMsgProc` — the `WH_GETMESSAGE` hook trampoline.
#[no_mangle]
pub unsafe extern "system" fn GetMsgProc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(proc_) = real_proc() {
        return proc_(code, wparam, lparam);
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// `DllMain` — `DLL_PROCESS_ATTACH` disables thread library calls.
#[no_mangle]
pub unsafe extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut core::ffi::c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        let _ = windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls(hinst);
    }
    BOOL(1)
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HANDLE as _UnusedHandle;
