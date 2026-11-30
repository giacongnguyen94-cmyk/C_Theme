#![windows_subsystem = "windows"]

//! `dialogo_teste` — test driver for the native file dialog.
//!
//! Original: `src/tools/dialogo_teste.cpp` (59 lines).
//!
//! Usage: `c-theme-dialogo-teste [abrir|salvar|pasta|multi]`
//! (default `abrir`). Opens the real `IFileDialog` (open or save),
//! writes the dialog result — HRESULTs and the chosen path(s) — to
//! `dialogo-teste.txt` next to the exe (UTF-8 with BOM, like the
//! C++ `"w, ccs=UTF-8"` open).
//!
//! Real Win32/COM implementation using the `windows` crate. Note the
//! C++ prints HRESULTs with a `0x` prefix followed by *decimal*
//! digits (`"criar: 0x" + to_wstring((unsigned)hr)`); that quirk is
//! reproduced here so the output file matches the original byte for
//! byte in shape.
//!
//! `CLSID_FileOpenDialog` / `CLSID_FileSaveDialog` are not exposed by
//! the `windows` 0.58 crate, so the well-known GUID values are
//! spelled out (same values as `c-theme-dialogo`'s `CLSID_OPEN` /
//! `CLSID_SAVE`).

use c_theme_tools::{exe_dir, pwstr_to_string, wide};
use windows::core::{w, GUID, Interface, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    IFileDialog, IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS;

const CLSID_FILE_OPEN_DIALOG: GUID =
    GUID::from_values(0xDC1C5A9C, 0xE88A, 0x4DDE, [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7]);
const CLSID_FILE_SAVE_DIALOG: GUID =
    GUID::from_values(0xC0B4E2F3, 0xBA21, 0x4773, [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B]);

/// `FOS_PICKFOLDERS` (0x20) and `FOS_ALLOWMULTISELECT` (0x200),
/// as in `c-theme-dialogo`.
const FOS_PICKFOLDERS: u32 = 0x20;
const FOS_ALLOWMULTISELECT: u32 = 0x200;

fn item_path(item: &IShellItem) -> Option<String> {
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr_to_string(p);
        CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
        Some(s)
    }
}

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let mut mode = args.first().cloned().unwrap_or_else(|| "abrir".to_string());
        mode = mode
            .trim_matches(|c| c == ' ' || c == '"')
            .to_string();
        let save = mode == "salvar";

        let clsid = if save {
            &CLSID_FILE_SAVE_DIALOG
        } else {
            &CLSID_FILE_OPEN_DIALOG
        };
        // The C++ asks for `IID_IFileSaveDialog` for the save dialog
        // and `IID_IFileOpenDialog` for the open dialog; asking for
        // `IFileDialog` here yields the same object through its base
        // interface.
        let dlg: windows::core::Result<IFileDialog> =
            CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER);

        let mut out = String::new();
        match dlg {
            Err(e) => {
                out += &format!("criar: 0x{}\n", e.code().0 as u32);
            }
            Ok(d) => {
                out += "criar: 0x0\n";
                let types: [(&str, &str); 3] = [
                    ("Documentos de texto", "*.txt;*.md"),
                    ("Imagens", "*.png;*.jpg"),
                    ("Todos os arquivos", "*.*"),
                ];
                let name_bufs: Vec<Vec<u16>> =
                    types.iter().map(|t| wide(t.0)).collect();
                let spec_bufs: Vec<Vec<u16>> =
                    types.iter().map(|t| wide(t.1)).collect();
                let specs: Vec<COMDLG_FILTERSPEC> = (0..3)
                    .map(|i| COMDLG_FILTERSPEC {
                        pszName: PCWSTR::from_raw(name_bufs[i].as_ptr()),
                        pszSpec: PCWSTR::from_raw(spec_bufs[i].as_ptr()),
                    })
                    .collect();
                let _ = d.SetFileTypes(&specs);
                let _ = d.SetFileTypeIndex(1);
                if let Ok(o) = d.GetOptions() {
                    let mut bits = o.0;
                    if mode == "pasta" {
                        bits |= FOS_PICKFOLDERS;
                    }
                    if mode == "multi" {
                        bits |= FOS_ALLOWMULTISELECT;
                    }
                    let _ = d.SetOptions(FILEOPENDIALOGOPTIONS(bits));
                }
                if save {
                    let _ = d.SetFileName(w!("Sem título"));
                    let _ = d.SetDefaultExtension(w!("txt"));
                }
                let owner = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("DialogoTeste"),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    200,
                    200,
                    400,
                    200,
                    HWND::default(),
                    HMENU::default(),
                    HINSTANCE::default(),
                    None,
                )
                .unwrap_or_default();
                match d.Show(owner) {
                    Err(e) => {
                        out += &format!("show: 0x{}\n", e.code().0 as u32);
                    }
                    Ok(()) => {
                        out += "show: 0x0\n";
                        if mode == "multi" {
                            if let Ok(od) = d.cast::<IFileOpenDialog>() {
                                if let Ok(arr) = od.GetResults() {
                                    if let Ok(n) = arr.GetCount() {
                                        for i in 0..n {
                                            if let Ok(it) = arr.GetItemAt(i) {
                                                if let Some(p) = item_path(&it) {
                                                    out += &format!("resultado: {}\n", p);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        } else if let Ok(it) = d.GetResult() {
                            if let Some(p) = item_path(&it) {
                                out += &format!("resultado: {}\n", p);
                            }
                        }
                        if let Ok(ti) = d.GetFileTypeIndex() {
                            out += &format!("tipo: {}\n", ti);
                        }
                    }
                }
                let _ = DestroyWindow(owner);
            }
        }
        let path = format!("{}\\dialogo-teste.txt", exe_dir());
        // `"w, ccs=UTF-8"`: the C runtime writes a UTF-8 BOM.
        let _ = std::fs::write(&path, format!("\u{FEFF}{}", out));
        CoUninitialize();
    }
}
