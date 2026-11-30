//! Port of `src/finder/thumbs.cpp` (`thumbs` namespace in `finder.h`).
//!
//! Thumbnails: a worker pool (2–4 threads) renders via
//! `IShellItemImageFactory`; results are posted to the main window
//! as `LPARAM Result*`.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, SelectObject, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, COINIT_APARTMENTTHREADED, CLSCTX_INPROC_SERVER, STGM};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{Interface, PCWSTR};

/// The message the main window receives with a thumbnail result.
pub const WM_THUMB: u32 = WM_APP + 0x31;

/// `thumbs::Kind` — the thumbnail kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Image,
    Document,
    Folder,
}

/// `thumbs::Result` — a rendered thumbnail.
pub struct Result {
    pub gen: u32,
    pub key: String,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    pub kind: Kind,
}

struct Req {
    gen: u32,
    path: String,
    key: String,
    px: i32,
}

struct Pool {
    tx: Sender<Req>,
    target: HWND,
}

static POOL: OnceLock<crate::Shared<Mutex<Option<Pool>>>> = OnceLock::new();
static GEN: AtomicU64 = AtomicU64::new(1);

fn pool() -> &'static Mutex<Option<Pool>> {
    POOL.get_or_init(|| crate::Shared(Mutex::new(None)))
}

fn icon_only_ext(path: &str) -> bool {
    let lower = path.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    matches!(ext, "exe" | "msi" | "lnk" | "url" | "appref-ms" | "scr" | "com")
}

fn is_lnk_folder(path: &str) -> bool {
    if !path.to_lowercase().ends_with(".lnk") {
        return false;
    }
    unsafe {
        // `CoCreateInstance` takes 2 generics <P0, T> in 0.58 (same
        // idiom as `c-theme-shell`'s `pastas.rs`).
        let Ok(link) = CoCreateInstance::<Option<&windows::core::IUnknown>, windows::Win32::UI::Shell::IShellLinkW>(
            &windows::Win32::UI::Shell::ShellLink,
            None,
            CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        let Ok(persist) = link.cast::<windows::Win32::System::Com::IPersistFile>() else {
            return false;
        };
        if persist.Load(PCWSTR::from_raw(wide(path).as_ptr()), STGM(0x00000020) /* STGM_READ */).is_err() {
            return false;
        }
        let mut buf = [0u16; 1024];
        if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
            return false;
        }
        let target = from_wide(&buf);
        if target.is_empty() {
            return false;
        }
        let attrs = windows::Win32::Storage::FileSystem::GetFileAttributesW(PCWSTR::from_raw(wide(&target).as_ptr()));
        (attrs & 0x10) != 0 && attrs != windows::Win32::Storage::FileSystem::INVALID_FILE_ATTRIBUTES
    }
}

fn bitmap_to_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(HGDIOBJ(hbmp.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut core::ffi::c_void)) == 0 {
            return None;
        }
        let w = bm.bmWidth;
        let h = bm.bmHeight;
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(windows::Win32::Graphics::Gdi::HDC::default());
        let old = SelectObject(dc, HGDIOBJ(hbmp.0));
        let lines = GetDIBits(dc, hbmp, 0, h as u32, Some(pixels.as_mut_ptr() as *mut core::ffi::c_void), &mut bmi, DIB_RGB_COLORS);
        let _ = SelectObject(dc, old);
        let _ = DeleteDC(dc);
        if lines == 0 {
            return None;
        }
        Some((w as u32, h as u32, pixels))
    }
}

fn render(req: &Req) -> Option<Result> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR::from_raw(wide(&req.path).as_ptr()), None).ok()?;
        let flags = if icon_only_ext(&req.path) { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY };
        let hbmp = item
            .GetImage(SIZE { cx: req.px, cy: req.px }, flags)
            .ok()?;
        let (w, h, bgra) = bitmap_to_bgra(hbmp)?;
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let kind = if is_lnk_folder(&req.path) {
            Kind::Folder
        } else if icon_only_ext(&req.path) {
            Kind::Document
        } else {
            Kind::Image
        };
        Some(Result { gen: req.gen, key: req.key.clone(), w, h, bgra, kind })
    }
}

/// `thumbs::SetTarget(hwnd)` — the window that receives `WM_THUMB`.
pub fn set_target(hwnd: HWND) {
    let mut p = pool().lock().unwrap();
    if p.is_none() {
        let (tx, rx) = channel::<Req>();
        let rx = std::sync::Arc::new(Mutex::new(rx));
        let threads = (std::thread::available_parallelism().map(|n| n.get() / 2).unwrap_or(2)).clamp(2, 4);
        for _ in 0..threads {
            let rx = rx.clone();
            std::thread::spawn(move || loop {
                let req = {
                    let guard = rx.lock().unwrap();
                    guard.recv()
                };
                let Ok(req) = req else { break };
                if let Some(res) = render(&req) {
                    let boxed = Box::new(res);
                    let ptr = Box::into_raw(boxed);
                    let target = pool().lock().unwrap().as_ref().map(|p| p.target).unwrap_or_default();
                    if target != HWND::default() {
                        unsafe {
                            let _ = PostMessageW(target, WM_THUMB, WPARAM(0), LPARAM(ptr as isize));
                        }
                    } else {
                        let _ = unsafe { Box::from_raw(ptr) };
                    }
                }
            });
        }
        *p = Some(Pool { tx, target: hwnd });
    } else if let Some(p) = p.as_mut() {
        p.target = hwnd;
    }
}

/// `thumbs::Request(gen, path, key, px)` — queue a thumbnail.
pub fn request(gen: u32, path: &str, key: &str, px: i32) {
    let p = pool().lock().unwrap();
    if let Some(p) = p.as_ref() {
        let _ = p.tx.send(Req { gen, path: path.to_string(), key: key.to_string(), px });
    }
}

/// `thumbs::NextGen()` — the next generation counter (internal).
pub fn next_gen() -> u32 {
    GEN.fetch_add(1, Ordering::Relaxed) as u32
}

/// `thumbs::ResultFromLParam(l)` — take ownership of a `WM_THUMB`
/// result (posted by a worker).
pub fn result_from_lparam(l: LPARAM) -> Box<Result> {
    unsafe { Box::from_raw(l.0 as *mut Result) }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::log_line as _UnusedLog;
