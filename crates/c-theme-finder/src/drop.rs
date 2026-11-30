//! Port of `src/finder/drop.cpp` (drop targets + `DropSpot` in
//! `finder.h`).
//!
//! The drop target is a real `IDropTarget` (via
//! `windows::core::implement`); drops are applied with
//! `SHFileOperationW` and clipboard pastes read `CF_HDROP`.

use crate::{from_wide, log_line, wide};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    RegisterDragDrop, ReleaseStgMedium, OleGetClipboard, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY,
    DROPEFFECT_MOVE, IDropTarget, IDropTarget_Impl,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragQueryFileW, SHFileOperationW, FO_COPY, FO_MOVE, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_SILENT,
    SHFILEOPSTRUCTW,
};
use windows::core::{implement, HRESULT, PCWSTR, PWSTR};

/// `DropSpot::Kind` — where a drop lands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropKind {
    None,
    Folder,
    SidebarInsert,
    Tag,
}

/// `DropSpot` — the drop location under the cursor.
pub struct DropSpot {
    pub kind: DropKind,
    pub path: String,
    pub index: i32,
    pub item: i32,
    pub row: i32,
    pub seg: i32,
}

impl Default for DropSpot {
    fn default() -> Self {
        Self { kind: DropKind::None, path: String::new(), index: -1, item: -1, row: -1, seg: -1 }
    }
}

static FEEDBACK: OnceLock<Mutex<DropSpot>> = OnceLock::new();

fn feedback() -> &'static Mutex<DropSpot> {
    FEEDBACK.get_or_init(|| Mutex::new(DropSpot::default()))
}

#[implement(IDropTarget)]
pub struct DropTarget {
    hwnd: HWND,
}

impl IDropTarget_Impl for DropTarget_Impl {
    // Signatures must match `IDropTarget_Impl` exactly in 0.58:
    // `pt: &POINTL`, `Result<()>` (not `HRESULT`).
    fn DragEnter(
        &self,
        _data: Option<&IDataObject>,
        _key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let spot = crate::finder_main::drop_spot_at(POINT { x: pt.x, y: pt.y });
        set_drop_feedback(spot);
        unsafe {
            *effect = DROPEFFECT_COPY;
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _key_state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let spot = crate::finder_main::drop_spot_at(POINT { x: pt.x, y: pt.y });
        set_drop_feedback(spot);
        unsafe {
            *effect = DROPEFFECT_COPY;
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        set_drop_feedback(DropSpot::default());
        Ok(())
    }

    fn Drop(
        &self,
        data: Option<&IDataObject>,
        _key_state: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let Some(data) = data else {
            return Err(windows::core::Error::from_hresult(HRESULT(0x80070057u32 as i32))); // E_INVALIDARG
        };
        let paths = hdrop_paths(data);
        let spot = feedback().lock().unwrap();
        let spot_path = spot.path.clone();
        let kind = spot.kind;
        drop(spot);
        if !paths.is_empty() && kind == DropKind::Folder && !spot_path.is_empty() {
            drop_custom_paths(&spot_path, &paths, false);
        }
        unsafe {
            *effect = DROPEFFECT_COPY;
        }
        Ok(())
    }
}

fn hdrop_paths(data: &IDataObject) -> Vec<String> {
    let mut paths = Vec::new();
    // `FORMATETC` fields are plain `u16`/`u32`/raw pointers in 0.58.
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    let Ok(mut medium) = (unsafe { data.GetData(&fmt) }) else {
        return paths;
    };
    let hdrop = unsafe { medium.u.hGlobal };
    let hdrop = windows::Win32::UI::Shell::HDROP(hdrop.0);
    // `DragQueryFileW` takes `Option<&mut [u16]>` in 0.58 (no length arg).
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFFFFFF, None) };
    for i in 0..count {
        let mut buf = [0u16; 1024];
        let n = unsafe { DragQueryFileW(hdrop, i, Some(&mut buf)) };
        if n > 0 {
            paths.push(from_wide(&buf[..n as usize]));
        }
    }
    unsafe {
        windows::Win32::System::Ole::ReleaseStgMedium(&mut medium);
    }
    paths
}

fn multi_string(paths: &[String]) -> Vec<u16> {
    let mut v = Vec::new();
    for p in paths {
        v.extend(p.encode_utf16());
        v.push(0);
    }
    v.push(0);
    v
}

fn drop_custom_paths(folder: &str, paths: &[String], mv: bool) -> bool {
    let from = multi_string(paths);
    let to = {
        let mut v: Vec<u16> = folder.encode_utf16().collect();
        v.push(0);
        v.push(0);
        v
    };
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: if mv { FO_MOVE } else { FO_COPY },
        pFrom: PCWSTR(from.as_ptr()),
        pTo: PCWSTR(to.as_ptr()),
        fFlags: (FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOCONFIRMMKDIR).0 as u16,
        fAnyOperationsAborted: windows::Win32::Foundation::BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 {
        log_line(&format!("drop: a operação falhou ({r}) em {folder}"));
        false
    } else {
        true
    }
}

/// `CreateDropTarget(hwnd)` — create + register the drop target.
pub fn create_drop_target(hwnd: HWND) -> Option<IDropTarget> {
    let target: IDropTarget = DropTarget { hwnd }.into();
    if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
        log_line("drop: não foi possível registar o alvo");
        return None;
    }
    Some(target)
}

/// `PasteInto(hwnd, folder)` — paste the clipboard files into
/// `folder`.
pub fn paste_into(hwnd: HWND, folder: &str) -> i32 {
    let _ = hwnd;
    let Ok(data) = (unsafe { OleGetClipboard() }) else {
        return 0x800401D0u32 as i32; // CLIPBRD_E_CANT_OPEN
    };
    let paths = hdrop_paths(&data);
    if paths.is_empty() {
        return 0;
    }
    // Preferred effect: move (2) when the clipboard says so.
    let mut mv = false;
    let fmt = FORMATETC {
        cfFormat: unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(PCWSTR::from_raw(wide("Preferred DropEffect").as_ptr())) } as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    if let Ok(mut medium) = unsafe { data.GetData(&fmt) } {
        let h = unsafe { medium.u.hGlobal };
        let p = unsafe { windows::Win32::System::Memory::GlobalLock(h) };
        if !p.is_null() {
            let effect = unsafe { *(p as *const u32) };
            mv = effect == DROPEFFECT_MOVE.0;
            unsafe {
                let _ = windows::Win32::System::Memory::GlobalUnlock(h);
            }
        }
        unsafe {
            windows::Win32::System::Ole::ReleaseStgMedium(&mut medium);
        }
    }
    if drop_custom_paths(folder, &paths, mv) {
        0
    } else {
        0x80004005u32 as i32 // E_FAIL
    }
}

/// `DropSpotAt(clientPx)` — the drop spot under a client point
/// (delegates to the main window layout).
pub fn drop_spot_at(client_px: POINT) -> DropSpot {
    crate::finder_main::drop_spot_at(client_px)
}

/// `SetDropFeedback(spot)` — set the current drop feedback.
pub fn set_drop_feedback(spot: DropSpot) {
    *feedback().lock().unwrap() = spot;
    crate::finder_main::invalidate();
}

/// `DropCustom(spot, paths)` — drop `paths` onto `spot`.
pub fn drop_custom(spot: &DropSpot, paths: &[String]) {
    if spot.kind == DropKind::Folder && !spot.path.is_empty() {
        drop_custom_paths(&spot.path, paths, false);
    }
}

/// `SpringLoad(path)` — open `path` after a 900 ms hover.
pub fn spring_load(path: &str) {
    let path = path.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(900));
        crate::finder_main::navigate(&path);
    });
}
