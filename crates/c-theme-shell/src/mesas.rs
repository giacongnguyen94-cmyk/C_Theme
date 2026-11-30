//! Port of `src/shell/mesas.cpp` (`mesas` namespace in `shell.h`).
//!
//! Virtual desktops. The public `IVirtualDesktopManager` handles the
//! `MoveWindow` fallback; switch / create / remove / move go through
//! the undocumented `IVirtualDesktopManagerInternal` COM interface,
//! which is not in the `windows` crate — the vtables are declared
//! here by hand, mirroring `mesas.cpp` exactly (same CLSIDs, IIDs,
//! method order and the `Open()` validation against the registry).
//! The interface is undocumented, so the implementation is defensive:
//! `Open()` returns `None` when the internal interface is missing or
//! disagrees with the registry, and callers fall back (or fail
//! cleanly) instead of panicking.

use crate::log_line;
use std::ffi::c_void;
use windows::Win32::Foundation::{BOOL, ERROR_SUCCESS, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_LOCAL_SERVER, IServiceProvider};
use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_BINARY, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::core::{GUID, HRESULT, IUnknown_Vtbl, Interface, PCWSTR};

const CLSID_IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const CLSID_VDM_INTERNAL: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
const IID_IVD: GUID = GUID::from_u128(0x3f07f4be_b107_441a_af0f_39d82529072c);
const IID_IVDMI: GUID = GUID::from_u128(0x53f5ca0b_158f_4124_900c_057158060b27);
const IID_IAVC: GUID = GUID::from_u128(0x1841c6d7_4f9d_42c0_af41_8747538f10e5);

/// `IVirtualDesktop` (`IVD` in `mesas.cpp`): `IUnknown` +
/// `IsViewVisible` / `GetID`.
#[repr(C)]
struct Ivd {
    lpVtbl: *const IvdVtbl,
}
#[repr(C)]
struct IvdVtbl {
    base: IUnknown_Vtbl,
    is_view_visible: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
}

/// `IVirtualDesktopManagerInternal` (`IVDMI` in `mesas.cpp`):
/// `IUnknown` + the 11 desktop methods, in order.
#[repr(C)]
struct Ivdmi {
    lpVtbl: *const IvdmiVtbl,
}
#[repr(C)]
struct IvdmiVtbl {
    base: IUnknown_Vtbl,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    move_view_to_desktop: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut Ivd) -> HRESULT,
    can_view_move_desktops: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut BOOL) -> HRESULT,
    get_current_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut Ivd) -> HRESULT,
    get_desktops: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_adjacent_desktop: unsafe extern "system" fn(*mut c_void, *mut Ivd, i32, *mut *mut Ivd) -> HRESULT,
    switch_desktop: unsafe extern "system" fn(*mut c_void, *mut Ivd) -> HRESULT,
    switch_desktop_and_move_foreground_view: unsafe extern "system" fn(*mut c_void, *mut Ivd) -> HRESULT,
    create_desktop: unsafe extern "system" fn(*mut c_void, *mut *mut Ivd) -> HRESULT,
    move_desktop: unsafe extern "system" fn(*mut c_void, *mut Ivd, i32) -> HRESULT,
    remove_desktop: unsafe extern "system" fn(*mut c_void, *mut Ivd, *mut Ivd) -> HRESULT,
}

/// `IApplicationViewCollection` (`IAVC` in `mesas.cpp`): `IUnknown` +
/// `GetViews` / `GetViewsByZOrder` / `GetViewsByAppUserModelId` /
/// `GetViewForHwnd`.
#[repr(C)]
struct Iavc {
    lpVtbl: *const IavcVtbl,
}
#[repr(C)]
struct IavcVtbl {
    base: IUnknown_Vtbl,
    get_views: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_views_by_z_order: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_views_by_app_user_model_id: unsafe extern "system" fn(*mut c_void, PCWSTR, *mut *mut c_void) -> HRESULT,
    get_view_for_hwnd: unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT,
}

unsafe fn release(p: *mut c_void, vtbl: *const IUnknown_Vtbl) {
    if !p.is_null() {
        ((*vtbl).Release)(p);
    }
}

/// Release a raw `IUnknown` by reading the vtable pointer from the
/// object itself (the first field of every COM object).
unsafe fn release_unknown(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    let vtbl = *(p as *mut *const IUnknown_Vtbl);
    ((*vtbl).Release)(p);
}

impl Ivd {
    unsafe fn release(&mut self) {
        release(self as *mut Ivd as *mut c_void, &(*self.lpVtbl).base);
    }
    unsafe fn get_id(&mut self) -> Option<GUID> {
        let mut g = GUID::zeroed();
        let hr = ((*self.lpVtbl).get_id)(self as *mut Ivd as *mut c_void, &mut g);
        if hr.is_ok() { Some(g) } else { None }
    }
}

impl Ivdmi {
    unsafe fn release(&mut self) {
        release(self as *mut Ivdmi as *mut c_void, &(*self.lpVtbl).base);
    }
}

/// `RegistryIds()` (`mesas.cpp`): the desktop GUIDs from
/// `HKCU\...\Explorer\VirtualDesktops\VirtualDesktopIDs`.
fn registry_ids() -> Vec<GUID> {
    let mut out = Vec::new();
    let mut ids = [0u8; 16 * 64];
    let mut cb = ids.len() as u32;
    let sub = crate::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
    let val = crate::wide("VirtualDesktopIDs");
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(sub.as_ptr()),
            PCWSTR::from_raw(val.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(ids.as_mut_ptr() as *mut c_void),
            Some(&mut cb),
        )
    };
    if ok != ERROR_SUCCESS {
        return out;
    }
    let mut i = 0usize;
    while i + 16 <= cb as usize {
        let b = &ids[i..i + 16];
        out.push(GUID {
            data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            data2: u16::from_le_bytes([b[4], b[5]]),
            data3: u16::from_le_bytes([b[6], b[7]]),
            data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
        });
        i += 16;
    }
    out
}

/// `Open(desks)` (`mesas.cpp`): the internal manager + the desktop
/// objects, validated against the registry (`GetCount` == registry
/// count, `GetDesktops` → `IObjectArray`, `GetAt` + `GetID` matching
/// the registry GUIDs). Returns `None` when the interface is
/// unavailable or disagrees with the registry.
fn open() -> Option<(*mut Ivdmi, Vec<*mut Ivd>)> {
    if crate::mesa::standalone() {
        return None;
    }
    unsafe {
        let sp: IServiceProvider =
            CoCreateInstance(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER).ok()?;
        let mut m: *mut Ivdmi = std::ptr::null_mut();
        let hr = (Interface::vtable(&sp).QueryService)(
            Interface::as_raw(&sp),
            &CLSID_VDM_INTERNAL,
            &IID_IVDMI,
            &mut m as *mut *mut Ivdmi as *mut *mut c_void,
        );
        drop(sp);
        if hr.is_err() || m.is_null() {
            log_line(&format!("mesas: interface interna indisponível (0x{:08X}); usando atalhos", hr.0 as u32));
            return None;
        }
        let reg = registry_ids();
        let mut n = 0u32;
        let mut arr: *mut c_void = std::ptr::null_mut();
        let mut ok = ((*(*m).lpVtbl).get_count)(m as *mut c_void, &mut n).is_ok()
            && n as usize == reg.len()
            && n > 0
            && ((*(*m).lpVtbl).get_desktops)(m as *mut c_void, &mut arr).is_ok()
            && !arr.is_null();
        let mut desks: Vec<*mut Ivd> = Vec::new();
        if ok {
            let arr_vtbl = *(arr as *mut *const windows::Win32::UI::Shell::Common::IObjectArray_Vtbl);
            let mut c = 0u32;
            ok = ((*arr_vtbl).GetCount)(arr, &mut c).is_ok() && c == n;
            let mut i = 0u32;
            while ok && i < c {
                let mut d: *mut Ivd = std::ptr::null_mut();
                if ((*arr_vtbl).GetAt)(arr, i, &IID_IVD, &mut d as *mut *mut Ivd as *mut *mut c_void).is_err()
                    || d.is_null()
                {
                    ok = false;
                    break;
                }
                match (*d).get_id() {
                    Some(g) if g == reg[i as usize] => desks.push(d),
                    _ => {
                        ok = false;
                        (*d).release();
                        break;
                    }
                }
                i += 1;
            }
            release_unknown(arr);
        }
        if !ok {
            log_line("mesas: interface interna não confere com o registro; usando atalhos");
            for d in desks {
                (*d).release();
            }
            (*m).release();
            return None;
        }
        Some((m, desks))
    }
}

fn free(m: *mut Ivdmi, desks: Vec<*mut Ivd>) {
    unsafe {
        for d in desks {
            (*d).release();
        }
        (*m).release();
    }
}

/// `mesas::Switch(index)` — switch to virtual desktop `index`.
pub fn switch(index: i32) -> bool {
    let Some((m, d)) = open() else { return false };
    let ok = unsafe {
        index >= 0
            && (index as usize) < d.len()
            && ((*(*m).lpVtbl).switch_desktop)(m as *mut c_void, d[index as usize]).is_ok()
    };
    free(m, d);
    ok
}

/// `mesas::Create()` — create a new virtual desktop.
pub fn create() -> bool {
    let Some((m, d)) = open() else { return false };
    let ok = unsafe {
        let mut nd: *mut Ivd = std::ptr::null_mut();
        let ok = ((*(*m).lpVtbl).create_desktop)(m as *mut c_void, &mut nd).is_ok() && !nd.is_null();
        if !nd.is_null() {
            (*nd).release();
        }
        ok
    };
    free(m, d);
    ok
}

/// `mesas::MoveWindow(h, index)` — move `h` to virtual desktop `index`.
///
/// First the internal interface (`GetViewForHwnd` +
/// `MoveViewToDesktop`); on failure the public
/// `IVirtualDesktopManager::MoveWindowToDesktop` with the registry
/// desktop GUID.
pub fn move_window(h: HWND, index: i32) -> bool {
    let mut ok = false;
    if let Some((m, d)) = open() {
        if index >= 0 && (index as usize) < d.len() {
            unsafe {
                let sp: IServiceProvider =
                    match CoCreateInstance(&CLSID_IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER) {
                        Ok(s) => s,
                        Err(_) => {
                            free(m, d);
                            return fallback_move(h, index);
                        }
                    };
                let mut c: *mut Iavc = std::ptr::null_mut();
                let hr = (Interface::vtable(&sp).QueryService)(
                    Interface::as_raw(&sp),
                    &IID_IAVC,
                    &IID_IAVC,
                    &mut c as *mut *mut Iavc as *mut *mut c_void,
                );
                drop(sp);
                if hr.is_ok() && !c.is_null() {
                    let mut view: *mut c_void = std::ptr::null_mut();
                    let hr = ((*(*c).lpVtbl).get_view_for_hwnd)(c as *mut c_void, h, &mut view);
                    if hr.is_ok() && !view.is_null() {
                        let hr = ((*(*m).lpVtbl).move_view_to_desktop)(
                            m as *mut c_void,
                            view,
                            d[index as usize],
                        );
                        ok = hr.is_ok();
                        release_unknown(view);
                    }
                    if !ok {
                        log_line(&format!("mesas: mover janela falhou (0x{:08X})", hr.0 as u32));
                    }
                    release(c as *mut c_void, &(*(*c).lpVtbl).base);
                }
            }
        }
        free(m, d);
    }
    if !ok {
        ok = fallback_move(h, index);
    }
    ok
}

fn fallback_move(h: HWND, index: i32) -> bool {
    let ids = registry_ids();
    if index < 0 || (index as usize) >= ids.len() {
        return false;
    }
    unsafe {
        let vdm: IVirtualDesktopManager = match CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) {
            Ok(v) => v,
            Err(_) => return false,
        };
        vdm.MoveWindowToDesktop(h, &ids[index as usize]).is_ok()
    }
}

/// `mesas::Remove(index)` — remove virtual desktop `index` (the
/// neighbouring desktop becomes the fallback).
pub fn remove(index: i32) -> bool {
    let Some((m, d)) = open() else { return false };
    let ok = unsafe {
        if index >= 0 && (index as usize) < d.len() && d.len() > 1 {
            let fallback = d[if index > 0 { (index - 1) as usize } else { 1 }];
            ((*(*m).lpVtbl).remove_desktop)(m as *mut c_void, d[index as usize], fallback).is_ok()
        } else {
            false
        }
    };
    free(m, d);
    ok
}
