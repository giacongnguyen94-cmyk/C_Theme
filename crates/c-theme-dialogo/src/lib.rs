//! `c-theme-dialogo` — Rust port of `src/dialogo/dialogo.cpp`
//! (`DialogoMac.dll`).
//!
//! A COM wrapper around the real `comdlg32.dll` file dialog: `Wrap`
//! implements `IFileOpenDialog`, `IFileSaveDialog` and `IFileDialog2`,
//! delegating everything to the real dialog except `Show`, which runs
//! `C_ThemeFinder.exe` in picker mode and returns the chosen paths.
//!
//! CLSIDs: Open `{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}`, Save
//! `{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}`.
//!
//! `MacEscolher` is only exported by the `DIALOGO_NATIVO` variant in
//! the C++; this crate is the standard variant, so it is not exported
//! here.

use std::sync::Mutex;
use windows::Win32::Foundation::{BOOL, HINSTANCE, HMODULE, HWND, WAIT_FAILED, WAIT_OBJECT_0};
use windows::Win32::System::Com::{
    CoCreateInstance, IClassFactory, IClassFactory_Impl, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Shell::{
    IFileDialog, IFileDialog2, IFileDialogEvents, IFileOpenDialog, IFileSaveDialog, IShellItemFilter,
    IFileDialog_Impl, IFileDialog2_Impl, IFileOpenDialog_Impl, IFileSaveDialog_Impl, IModalWindow_Impl,
    IFileOperationProgressSink, IShellItem, IShellItemArray, ILFree, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHParseDisplayName, FDAP, FILEOPENDIALOGOPTIONS,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::Shell::Common::{COMDLG_FILTERSPEC, ITEMIDLIST};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyDescriptionList, IPropertyStore};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT,
    WM_QUIT,
};
use windows::core::{implement, Interface, GUID, HRESULT, PCSTR, PCWSTR, PWSTR};

const CLSID_OPEN: GUID = GUID::from_values(0xDC1C5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
const CLSID_SAVE: GUID = GUID::from_values(0xC0B4E2F3, 0xBA21, 0x4773, [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B]);

const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_ALLOWMULTISELECT: u32 = 0x200;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(w: &[u16]) -> String {
    let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..end])
}

fn pcwstr_to_string(p: PCWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0usize;
        while *p.0.add(len) != 0 {
            len += 1;
        }
        from_wide(std::slice::from_raw_parts(p.0, len))
    }
}

/// `Allowed()` — whether this process may use the Finder picker.
/// Blocks `arquivos.exe`/`c_themefinder.exe`; the allow-list is
/// `%APPDATA%\Shell\dialogo.txt` (`*` or exe names; missing file →
/// only `dialogoteste.exe`).
pub fn allowed() -> bool {
    let exe = {
        let mut buf = [0u16; 1024];
        let n = unsafe { GetModuleFileNameW(HMODULE::default(), &mut buf) };
        from_wide(&buf[..n as usize]).to_lowercase()
    };
    if exe.contains("arquivos") || exe.contains("c_themefinder") {
        return false;
    }
    let name = exe.rsplit('\\').next().unwrap_or("").to_string();
    let mut p = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
    p.push("Shell");
    p.push("dialogo.txt");
    let Ok(text) = std::fs::read_to_string(p) else {
        return name == "dialogoteste.exe";
    };
    text.lines().any(|l| {
        let l = l.trim().to_lowercase();
        l == "*" || l == name
    })
}

fn finder_exe_path() -> String {
    // Next to this DLL.
    let dll = unsafe { GetModuleHandleW(PCWSTR::from_raw(wide("DialogoMac.dll").as_ptr())) }.unwrap_or_default();
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(dll, &mut buf) };
    let mut path = from_wide(&buf[..n as usize]);
    if let Some(i) = path.rfind('\\') {
        path.truncate(i + 1);
        path.push_str("C_ThemeFinder.exe");
    } else {
        path = "C_ThemeFinder.exe".to_string();
    }
    path
}

struct WrapState {
    save: bool,
    inner_open: Option<IFileOpenDialog>,
    inner_save: Option<IFileSaveDialog>,
    file_types: Vec<(String, String)>,
    file_type_index: u32,
    file_name: String,
    title: String,
    ok_label: String,
    default_ext: String,
    default_folder: String,
    options: FILEOPENDIALOGOPTIONS,
    result_paths: Vec<String>,
    result_type: u32,
}

impl WrapState {
    fn new(save: bool) -> Self {
        Self {
            save,
            inner_open: None,
            inner_save: None,
            file_types: Vec::new(),
            file_type_index: 0,
            file_name: String::new(),
            title: String::new(),
            ok_label: String::new(),
            default_ext: String::new(),
            default_folder: String::new(),
            options: FILEOPENDIALOGOPTIONS(0),
            result_paths: Vec::new(),
            result_type: 0,
        }
    }

    fn inner(&mut self) -> Option<IFileDialog> {
        if self.save {
            if self.inner_save.is_none() {
                self.inner_save = unsafe { CoCreateInstance(&CLSID_SAVE, None, CLSCTX_INPROC_SERVER).ok() };
            }
            self.inner_save.as_ref().and_then(|d| d.cast::<IFileDialog>().ok())
        } else {
            if self.inner_open.is_none() {
                self.inner_open = unsafe { CoCreateInstance(&CLSID_OPEN, None, CLSCTX_INPROC_SERVER).ok() };
            }
            self.inner_open.as_ref().and_then(|d| d.cast::<IFileDialog>().ok())
        }
    }
}

#[implement(IFileOpenDialog, IFileSaveDialog, IFileDialog2)]
struct Wrap {
    state: Mutex<WrapState>,
}

impl Wrap {
    fn new(save: bool) -> Self {
        Self { state: Mutex::new(WrapState::new(save)) }
    }

    fn show_finder(&self, owner: HWND) -> HRESULT {
        let mut st = self.state.lock().unwrap();
        let mode = if st.options.0 & FOS_PICKFOLDERS != 0 {
            "pasta"
        } else if st.save {
            "salvar"
        } else {
            "abrir"
        };
        let start = if st.default_folder.is_empty() { "C:\\".to_string() } else { st.default_folder.clone() };
        let mut args = format!("\"{start}\" --lista --escolher {mode}");
        if st.options.0 & FOS_ALLOWMULTISELECT != 0 {
            args.push_str(" --multi");
        }
        if !st.file_types.is_empty() {
            let tipos: Vec<String> = st.file_types.iter().map(|(n, s)| format!("{n}|{s}")).collect();
            args.push_str(&format!(" --tipos \"{}\"", tipos.join(";")));
        }
        if st.file_type_index > 0 {
            args.push_str(&format!(" --tipo {}", st.file_type_index));
        }
        if !st.file_name.is_empty() {
            args.push_str(&format!(" --nome \"{}\"", st.file_name));
        }
        if !st.ok_label.is_empty() {
            args.push_str(&format!(" --ok \"{}\"", st.ok_label));
        }
        if !st.default_ext.is_empty() {
            args.push_str(&format!(" --ext \"{}\"", st.default_ext));
        }
        let result_file = {
            let mut p = std::env::temp_dir();
            p.push(format!("C_ThemeDialogo-{}.txt", std::process::id()));
            p.to_string_lossy().into_owned()
        };
        args.push_str(&format!(" --resultado \"{result_file}\""));
        if owner != HWND::default() {
            args.push_str(&format!(" --pai {}", owner.0 as usize));
        }
        let finder = finder_exe_path();
        let cmdline = format!("\"{finder}\" {args}");
        let mut cmd_w = wide(&cmdline);
        let mut si = STARTUPINFOW::default();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi = PROCESS_INFORMATION::default();
        let ok = unsafe {
            CreateProcessW(
                PCWSTR::from_raw(wide(&finder).as_ptr()),
                PWSTR(cmd_w.as_mut_ptr()),
                None,
                None,
                BOOL(0),
                windows::Win32::System::Threading::CREATE_NO_WINDOW,
                None,
                None,
                &si,
                &mut pi,
            )
        };
        if ok.is_err() {
            return HRESULT(0x80070002u32 as i32); // ERROR_FILE_NOT_FOUND
        }
        // Wait with a message pump (MsgWaitForMultipleObjects).
        let handles = [pi.hProcess];
        loop {
            let r = unsafe { MsgWaitForMultipleObjects(Some(&handles), BOOL(0), u32::MAX, QS_ALLINPUT) };
            if r == WAIT_OBJECT_0 {
                break; // WAIT_OBJECT_0: the Finder exited.
            }
            // Message arrived: pump it.
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    let _ = DispatchMessageW(&msg);
                }
            }
            if r == WAIT_FAILED {
                break;
            }
        }
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(pi.hProcess);
            let _ = windows::Win32::Foundation::CloseHandle(pi.hThread);
        }
        // Parse the result file: `tipo=N` + paths.
        let Ok(text) = std::fs::read_to_string(&result_file) else {
            return HRESULT(0x800704C7u32 as i32); // ERROR_CANCELLED
        };
        let _ = std::fs::remove_file(&result_file);
        let mut lines = text.lines();
        let mut tipo = 0u32;
        if let Some(first) = lines.next() {
            if let Some(v) = first.strip_prefix("tipo=") {
                tipo = v.parse().unwrap_or(0);
            }
        }
        let paths: Vec<String> = lines.filter(|l| !l.is_empty()).map(|l| l.to_string()).collect();
        if paths.is_empty() {
            return HRESULT(0x800704C7u32 as i32); // ERROR_CANCELLED
        }
        st.result_paths = paths;
        st.result_type = tipo;
        HRESULT(0)
    }

    fn result_item(&self) -> Option<IShellItem> {
        let st = self.state.lock().unwrap();
        let first = st.result_paths.first()?;
        unsafe { SHCreateItemFromParsingName(PCWSTR::from_raw(wide(first).as_ptr()), None).ok() }
    }

    fn result_array(&self) -> Option<IShellItemArray> {
        let st = self.state.lock().unwrap();
        let mut pidls: Vec<*const ITEMIDLIST> = Vec::new();
        let mut owned: Vec<*mut ITEMIDLIST> = Vec::new();
        for p in &st.result_paths {
            let mut pidl = std::ptr::null_mut();
            if unsafe { SHParseDisplayName(PCWSTR::from_raw(wide(p).as_ptr()), None, &mut pidl, 0, None).is_ok() } {
                pidls.push(pidl);
                owned.push(pidl);
            }
        }
        let arr = unsafe { SHCreateShellItemArrayFromIDLists(&pidls).ok() };
        for pidl in owned {
            unsafe {
                ILFree(Some(pidl as *const ITEMIDLIST));
            }
        }
        arr
    }
}

/// `E_FAIL` as a `windows::core::Result` error (the old code returned
/// `HRESULT(0x80004005)` directly; the 0.58 `_Impl` traits return `Result`).
fn e_fail<T>() -> windows::core::Result<T> {
    Err(windows::core::Error::from_hresult(HRESULT(0x80004005u32 as i32)))
}

impl IModalWindow_Impl for Wrap_Impl {
    fn Show(&self, hwndowner: HWND) -> windows::core::Result<()> {
        if !allowed() {
            let mut st = self.state.lock().unwrap();
            if let Some(inner) = st.inner() {
                drop(st);
                return unsafe { inner.Show(hwndowner) };
            }
            return e_fail();
        }
        self.show_finder(hwndowner).ok()
    }
}

impl IFileDialog_Impl for Wrap_Impl {
    fn SetFileTypes(&self, cfiletypes: u32, rgfilterspec: *const COMDLG_FILTERSPEC) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.file_types.clear();
        if !rgfilterspec.is_null() {
            for i in 0..cfiletypes as usize {
                let spec = unsafe { &*rgfilterspec.add(i) };
                st.file_types.push((pcwstr_to_string(spec.pszName), pcwstr_to_string(spec.pszSpec)));
            }
        }
        if let Some(inner) = st.inner() {
            let specs = if rgfilterspec.is_null() {
                &[][..]
            } else {
                unsafe { std::slice::from_raw_parts(rgfilterspec, cfiletypes as usize) }
            };
            return unsafe { inner.SetFileTypes(specs) };
        }
        Ok(())
    }

    fn SetFileTypeIndex(&self, ifiletype: u32) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.file_type_index = ifiletype;
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetFileTypeIndex(ifiletype) };
        }
        Ok(())
    }

    fn GetFileTypeIndex(&self) -> windows::core::Result<u32> {
        let st = self.state.lock().unwrap();
        Ok(st.file_type_index)
    }

    fn Advise(&self, pfde: Option<&IFileDialogEvents>) -> windows::core::Result<u32> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.Advise(pfde) };
        }
        Ok(0)
    }

    fn Unadvise(&self, dwcookie: u32) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.Unadvise(dwcookie) };
        }
        Ok(())
    }

    fn SetOptions(&self, fos: FILEOPENDIALOGOPTIONS) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.options = fos;
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetOptions(fos) };
        }
        Ok(())
    }

    fn GetOptions(&self) -> windows::core::Result<FILEOPENDIALOGOPTIONS> {
        let st = self.state.lock().unwrap();
        Ok(st.options)
    }

    fn SetDefaultFolder(&self, psi: Option<&IShellItem>) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(psi) = psi {
            if let Ok(name) = unsafe { psi.GetDisplayName(SIGDN_FILESYSPATH) } {
                st.default_folder = unsafe { name.to_string() }.unwrap_or_default();
            }
        }
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetDefaultFolder(psi) };
        }
        Ok(())
    }

    fn SetFolder(&self, psi: Option<&IShellItem>) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(psi) = psi {
            if let Ok(name) = unsafe { psi.GetDisplayName(SIGDN_FILESYSPATH) } {
                st.default_folder = unsafe { name.to_string() }.unwrap_or_default();
            }
        }
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetFolder(psi) };
        }
        Ok(())
    }

    fn GetFolder(&self) -> windows::core::Result<IShellItem> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.GetFolder() };
        }
        e_fail()
    }

    fn GetCurrentSelection(&self) -> windows::core::Result<IShellItem> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.GetCurrentSelection() };
        }
        e_fail()
    }

    fn SetFileName(&self, pszname: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.file_name = pcwstr_to_string(*pszname);
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetFileName(*pszname) };
        }
        Ok(())
    }

    fn GetFileName(&self) -> windows::core::Result<PWSTR> {
        let st = self.state.lock().unwrap();
        let w = wide(&st.file_name);
        unsafe {
            let mem = windows::Win32::System::Com::CoTaskMemAlloc((w.len() * 2) as usize);
            if mem.is_null() {
                return Err(windows::core::Error::from_hresult(HRESULT(0x8007000Eu32 as i32))); // E_OUTOFMEMORY
            }
            std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, mem as *mut u8, w.len() * 2);
            Ok(PWSTR(mem as *mut u16))
        }
    }

    fn SetTitle(&self, psztitle: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.title = pcwstr_to_string(*psztitle);
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetTitle(*psztitle) };
        }
        Ok(())
    }

    fn SetOkButtonLabel(&self, psztext: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.ok_label = pcwstr_to_string(*psztext);
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetOkButtonLabel(*psztext) };
        }
        Ok(())
    }

    fn SetFileNameLabel(&self, pszlabel: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetFileNameLabel(*pszlabel) };
        }
        Ok(())
    }

    fn GetResult(&self) -> windows::core::Result<IShellItem> {
        if let Some(item) = self.result_item() {
            return Ok(item);
        }
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.GetResult() };
        }
        e_fail()
    }

    fn AddPlace(&self, psi: Option<&IShellItem>, fdap: FDAP) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.AddPlace(psi, fdap) };
        }
        Ok(())
    }

    fn SetDefaultExtension(&self, pszdefaultextension: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        st.default_ext = pcwstr_to_string(*pszdefaultextension);
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetDefaultExtension(*pszdefaultextension) };
        }
        Ok(())
    }

    fn Close(&self, hr: HRESULT) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.Close(hr) };
        }
        Ok(())
    }

    fn SetClientGuid(&self, guid: *const GUID) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetClientGuid(guid) };
        }
        Ok(())
    }

    fn ClearClientData(&self) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.ClearClientData() };
        }
        Ok(())
    }

    fn SetFilter(&self, pfilter: Option<&IShellItemFilter>) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            return unsafe { inner.SetFilter(pfilter) };
        }
        Ok(())
    }
}

impl IFileOpenDialog_Impl for Wrap_Impl {
    fn GetResults(&self) -> windows::core::Result<IShellItemArray> {
        if let Some(arr) = self.result_array() {
            return Ok(arr);
        }
        let st = self.state.lock().unwrap();
        if let Some(open) = st.inner_open.clone() {
            return unsafe { open.GetResults() };
        }
        e_fail()
    }

    fn GetSelectedItems(&self) -> windows::core::Result<IShellItemArray> {
        if let Some(arr) = self.result_array() {
            return Ok(arr);
        }
        let st = self.state.lock().unwrap();
        if let Some(open) = st.inner_open.clone() {
            return unsafe { open.GetSelectedItems() };
        }
        e_fail()
    }
}

impl IFileSaveDialog_Impl for Wrap_Impl {
    fn SetSaveAsItem(&self, psi: Option<&IShellItem>) -> windows::core::Result<()> {
        let st = self.state.lock().unwrap();
        if let Some(inner) = st.inner_save.clone() {
            return unsafe { inner.SetSaveAsItem(psi) };
        }
        Ok(())
    }

    fn SetProperties(&self, pstore: Option<&IPropertyStore>) -> windows::core::Result<()> {
        let st = self.state.lock().unwrap();
        if let Some(inner) = st.inner_save.clone() {
            return unsafe { inner.SetProperties(pstore) };
        }
        Ok(())
    }

    fn SetCollectedProperties(&self, plist: Option<&IPropertyDescriptionList>, fappenddefault: BOOL) -> windows::core::Result<()> {
        let st = self.state.lock().unwrap();
        if let Some(inner) = st.inner_save.clone() {
            return unsafe { inner.SetCollectedProperties(plist, fappenddefault) };
        }
        Ok(())
    }

    fn GetProperties(&self) -> windows::core::Result<IPropertyStore> {
        let st = self.state.lock().unwrap();
        if let Some(inner) = st.inner_save.clone() {
            return unsafe { inner.GetProperties() };
        }
        e_fail()
    }

    fn ApplyProperties(&self, psi: Option<&IShellItem>, pstore: Option<&IPropertyStore>, hwnd: HWND, psink: Option<&IFileOperationProgressSink>) -> windows::core::Result<()> {
        let st = self.state.lock().unwrap();
        if let Some(inner) = st.inner_save.clone() {
            return unsafe { inner.ApplyProperties(psi, pstore, hwnd, psink) };
        }
        Ok(())
    }
}

impl IFileDialog2_Impl for Wrap_Impl {
    fn SetCancelButtonLabel(&self, pszlabel: &PCWSTR) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            if let Ok(d) = inner.cast::<IFileDialog2>() {
                return unsafe { d.SetCancelButtonLabel(*pszlabel) };
            }
        }
        Ok(())
    }

    fn SetNavigationRoot(&self, psi: Option<&IShellItem>) -> windows::core::Result<()> {
        let mut st = self.state.lock().unwrap();
        if let Some(inner) = st.inner() {
            if let Ok(d) = inner.cast::<IFileDialog2>() {
                return unsafe { d.SetNavigationRoot(psi) };
            }
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory {
    save: bool,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, punkouter: Option<&windows::core::IUnknown>, riid: *const GUID, ppvobject: *mut *mut core::ffi::c_void) -> windows::core::Result<()> {
        if punkouter.is_some() {
            return Err(windows::core::Error::from_hresult(HRESULT(0x80040110u32 as i32))); // CLASS_E_NOAGGREGATION
        }
        let wrap: windows::core::IUnknown = Wrap::new(self.save).into();
        unsafe { wrap.query(riid, ppvobject) }.ok()
    }

    fn LockServer(&self, _flock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

type DllGetClassObjectFn = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut core::ffi::c_void) -> HRESULT;

fn real_dll_get_class_object(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> HRESULT {
    unsafe {
        let dll = LoadLibraryW(PCWSTR::from_raw(wide("comdlg32.dll").as_ptr())).ok()
            .or_else(|| windows::Win32::System::LibraryLoader::GetModuleHandleW(PCWSTR::from_raw(wide("comdlg32.dll").as_ptr())).ok());
        let Some(dll) = dll else {
            return HRESULT(0x80040154u32 as i32); // REGDB_E_CLASSNOTREG
        };
        let Some(addr) = GetProcAddress(dll, PCSTR(b"DllGetClassObject\0".as_ptr())) else {
            return HRESULT(0x80040154u32 as i32);
        };
        let f: DllGetClassObjectFn = std::mem::transmute(addr);
        f(rclsid, riid, ppv)
    }
}

/// `DllGetClassObject` — the Open/Save CLSIDs when allowed, else the
/// real `comdlg32.dll` factory.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut core::ffi::c_void) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return HRESULT(0x80070057u32 as i32); // E_INVALIDARG
    }
    let clsid = &*rclsid;
    if (*clsid == CLSID_OPEN || *clsid == CLSID_SAVE) && allowed() {
        let factory: IClassFactory = Factory { save: *clsid == CLSID_SAVE }.into();
        return unsafe { factory.query(riid, ppv) };
    }
    real_dll_get_class_object(rclsid, riid, ppv)
}

/// `DllCanUnloadNow` — always `S_FALSE` (the C++ never unloads).
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    HRESULT(1) // S_FALSE
}

/// `DllMain` — `DLL_PROCESS_ATTACH` disables thread library calls.
#[no_mangle]
pub unsafe extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut core::ffi::c_void) -> BOOL {
    const DLL_PROCESS_ATTACH: u32 = 1;
    if reason == DLL_PROCESS_ATTACH {
        let _ = DisableThreadLibraryCalls(hinst);
    }
    BOOL(1)
}
