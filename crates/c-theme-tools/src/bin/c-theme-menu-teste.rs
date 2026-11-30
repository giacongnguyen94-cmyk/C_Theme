#![windows_subsystem = "windows"]

//! `menu_teste` — test bench for the Explorer context menu.
//!
//! Original: `src/tools/menu_teste.cpp` (368 lines).
//!
//! A simple file-list window: it lists a folder (Desktop by
//! default, or the path given on the command line), with per-item
//! shell icons, DPI-aware fonts, inline rename (F2), keyboard
//! navigation, back-navigation (Backspace), drag-and-drop of a
//! folder onto the window, and right-click to open the context
//! menu. `--dump <pasta> [--bg]` dumps the menu to the log and
//! exits; `--demo <pasta> [--quente]` opens the menu automatically
//! once for a screenshot/demo. A log is appended next to the exe
//! (`menu-teste.log`, UTF-8).
//!
//! Real Win32 implementation using the `windows` crate — folder
//! enumeration, painting, rename, navigation and drag-and-drop are
//! all ported. One part is a stub (see `c_theme_tools::ctxmenu`):
//! the context menu itself lives in `src/menu/context_menu.cpp`
//! (1572 lines), a separate module outside this crate's scope, so
//! right-click and `--dump` panic with `unimplemented!` until that
//! file is ported.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

use c_theme_tools::{
    ctxmenu, exe_dir, from_wide, get_wheel_delta_wparam, get_x_lparam, get_y_lparam,
    pwstr_to_string, wide, wide_no_nul,
};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    COLORREF, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
    InvalidateRect, ScreenToClient, SelectObject, SetBkMode, SetTextColor, UpdateWindow,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_PATH_ELLIPSIS, DT_SINGLELINE, DT_VCENTER, HBRUSH, HGDIOBJ,
    HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT, WHITE_BRUSH,
};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileW, FindNextFileW, GetFileAttributesW, MoveFileW,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::WindowsProgramming::MulDiv;
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_BACK, VK_DOWN, VK_ESCAPE, VK_F2, VK_F5, VK_RETURN, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::Shell::{
    DragFinish, DragQueryFileW, SHGetFileInfoW, SHGetKnownFolderPath, ShellExecuteW,
    StrCmpLogicalW, FOLDERID_Desktop, HDROP, KNOWN_FOLDER_FLAG, SHFILEINFOW, SHGFI_ICON,
    SHGFI_SMALLICON,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
struct Entry {
    name: String,
    path: String,
    dir: bool,
    icon: Option<HICON>,
}

struct State {
    inst: HINSTANCE,
    main: HWND,
    folder: String,
    status: String,
    entries: Vec<Entry>,
    scroll: i32,
    sel: i32,
    font_main: HFONT,
    font_bold: HFONT,
    scale: f32,
    edit: HWND,
    edit_row: i32,
    edit_old: WNDPROC,
    demo: bool,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

// The window procedures run only on the main thread (the thread
// that creates the window and pumps the message loop), so sharing
// the state through a `static` is sound even though `HWND`/`HFONT`/
// `HICON` are raw pointers.
unsafe impl Send for State {}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        Mutex::new(State {
            inst: HINSTANCE::default(),
            main: HWND::default(),
            folder: String::new(),
            status: "Pronto.".to_string(),
            entries: Vec::new(),
            scroll: 0,
            sel: -1,
            font_main: HFONT::default(),
            font_bold: HFONT::default(),
            scale: 1.0,
            edit: HWND::default(),
            edit_row: -1,
            edit_old: None,
            demo: false,
        })
    })
}

static LOG: OnceLock<Mutex<Option<File>>> = OnceLock::new();

fn log_file() -> &'static Mutex<Option<File>> {
    LOG.get_or_init(|| Mutex::new(None))
}

fn log(msg: &str) {
    if let Ok(mut guard) = log_file().lock() {
        if let Some(f) = guard.as_mut() {
            let _ = writeln!(f, "{}", msg);
            let _ = f.flush();
        }
    }
}

/// `S` (`menu_teste.cpp`): DPI-scaled pixels.
fn s(v: f32) -> i32 {
    let ms = state().lock().unwrap().scale;
    (v * ms + 0.5) as i32
}

fn header_h() -> i32 {
    s(62.0)
}
fn row_h() -> i32 {
    s(26.0)
}
fn status_h() -> i32 {
    s(26.0)
}

/// `MakeFonts` (`menu_teste.cpp`).
fn make_fonts(hwnd: HWND) {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let mut st = state().lock().unwrap();
    if !st.font_main.is_invalid() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(st.font_main.0));
        }
    }
    if !st.font_bold.is_invalid() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(st.font_bold.0));
        }
    }
    st.scale = dpi as f32 / 96.0;
    st.font_main = unsafe {
        CreateFontW(
            -MulDiv(9, dpi as i32, 72),
            0,
            0,
            0,
            400, // FW_NORMAL
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            w!("Segoe UI"),
        )
    };
    st.font_bold = unsafe {
        CreateFontW(
            -MulDiv(10, dpi as i32, 72),
            0,
            0,
            0,
            600, // FW_SEMIBOLD
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            w!("Segoe UI"),
        )
    };
}

/// `LoadFolder` (`menu_teste.cpp`).
fn load_folder(folder: &str, select_name: &str) {
    {
        let mut st = state().lock().unwrap();
        for e in &st.entries {
            if let Some(ic) = e.icon {
                unsafe {
                    let _ = DestroyIcon(ic);
                }
            }
        }
        st.entries.clear();
        let mut f = folder.to_string();
        while f.chars().count() > 3 && f.ends_with('\\') {
            f.pop();
        }
        st.folder = f.clone();
        let pattern = format!("{}\\*", f);
        let pattern_w = wide(&pattern);
        let mut fd = WIN32_FIND_DATAW::default();
        if let Ok(handle) =
            unsafe { FindFirstFileW(PCWSTR::from_raw(pattern_w.as_ptr()), &mut fd) }
        {
            loop {
                let name = from_wide(&fd.cFileName);
                if name != "."
                    && name != ".."
                    && (fd.dwFileAttributes & FILE_ATTRIBUTE_HIDDEN.0) == 0
                {
                    let p = format!(
                        "{}{}{}",
                        f,
                        if f.ends_with('\\') { "" } else { "\\" },
                        name
                    );
                    let dir = (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                    st.entries.push(Entry {
                        name,
                        path: p,
                        dir,
                        icon: None,
                    });
                }
                match unsafe { FindNextFileW(handle, &mut fd) } {
                    Ok(()) => continue,
                    Err(_) => break,
                }
            }
            let _ = unsafe { FindClose(handle) };
        }
        st.entries.sort_by(|a, b| {
            if a.dir != b.dir {
                return b.dir.cmp(&a.dir);
            }
            let aw = wide(&a.name);
            let bw = wide(&b.name);
            unsafe {
                StrCmpLogicalW(
                    PCWSTR::from_raw(aw.as_ptr()),
                    PCWSTR::from_raw(bw.as_ptr()),
                )
            }
            .cmp(&0)
        });
        for i in 0..st.entries.len().min(500) {
            let path = st.entries[i].path.clone();
            let path_w = wide(&path);
            let mut sfi = SHFILEINFOW::default();
            let got = unsafe {
                SHGetFileInfoW(
                    PCWSTR::from_raw(path_w.as_ptr()),
                    windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                    Some(&mut sfi),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICON | SHGFI_SMALLICON,
                )
            };
            if got != 0 {
                st.entries[i].icon = Some(sfi.hIcon);
            }
        }
        st.sel = -1;
        st.scroll = 0;
        if !select_name.is_empty() {
            for (i, e) in st.entries.iter().enumerate() {
                if e.name.to_lowercase() == select_name.to_lowercase() {
                    st.sel = i as i32;
                    break;
                }
            }
        }
    }
    let main = state().lock().unwrap().main;
    if !main.is_invalid() {
        unsafe {
            let _ = InvalidateRect(main, None, false);
        }
    }
}

/// `Reload` (`menu_teste.cpp`).
fn reload() {
    let (keep, sc, folder) = {
        let st = state().lock().unwrap();
        (
            if st.sel >= 0 && (st.sel as usize) < st.entries.len() {
                st.entries[st.sel as usize].name.clone()
            } else {
                String::new()
            },
            st.scroll,
            st.folder.clone(),
        )
    };
    load_folder(&folder, &keep);
    let mut st = state().lock().unwrap();
    st.scroll = sc.min((st.entries.len() as i32 - 1).max(0));
}

/// `VisibleRows` (`menu_teste.cpp`).
fn visible_rows(hwnd: HWND) -> i32 {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    ((rc.bottom - header_h() - status_h()) / row_h()).max(1)
}

/// `RowAt` (`menu_teste.cpp`).
fn row_at(hwnd: HWND, y: i32) -> i32 {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    if y < header_h() || y >= rc.bottom - status_h() {
        return -1;
    }
    let st = state().lock().unwrap();
    let i = (y - header_h()) / row_h() + st.scroll;
    if i < st.entries.len() as i32 {
        i
    } else {
        -1
    }
}

/// `EnsureVisible` (`menu_teste.cpp`).
fn ensure_visible(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.sel < 0 {
        return;
    }
    let vis = {
        let mut rc = RECT::default();
        let _ = unsafe { GetClientRect(hwnd, &mut rc) };
        ((rc.bottom - header_h() - status_h()) / row_h()).max(1)
    };
    if st.sel < st.scroll {
        st.scroll = st.sel;
    }
    if st.sel >= st.scroll + vis {
        st.scroll = st.sel - vis + 1;
    }
}

/// `SetStatus` (`menu_teste.cpp`).
fn set_status(s: &str) {
    log(s);
    let main = {
        let mut st = state().lock().unwrap();
        st.status = s.to_string();
        st.main
    };
    if !main.is_invalid() {
        unsafe {
            let _ = InvalidateRect(main, None, false);
        }
    }
}

fn invalidate_main() {
    let main = state().lock().unwrap().main;
    if !main.is_invalid() {
        unsafe {
            let _ = InvalidateRect(main, None, false);
        }
    }
}

/// `PaintMain` (`menu_teste.cpp`): double-buffered GDI paint.
fn paint_main(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, rc.right, rc.bottom);
        let old_bmp = SelectObject(mem, HGDIOBJ(bmp.0));
        FillRect(mem, &rc, HBRUSH(GetStockObject(WHITE_BRUSH).0));
        let _ = SetBkMode(mem, TRANSPARENT);

        let (font_main, font_bold, folder, status, entries, sel, scroll, edit, edit_row) = {
            let st = state().lock().unwrap();
            (
                st.font_main,
                st.font_bold,
                st.folder.clone(),
                st.status.clone(),
                st.entries.clone(),
                st.sel,
                st.scroll,
                st.edit,
                st.edit_row,
            )
        };

        let old_font = SelectObject(mem, HGDIOBJ(font_bold.0));
        let _ = SetTextColor(mem, COLORREF(0x001E1E1E)); // RGB(30, 30, 30)
        let mut r = RECT {
            left: s(14.0),
            top: s(8.0),
            right: rc.right - s(14.0),
            bottom: s(32.0),
        };
        let mut folder_w = wide_no_nul(&folder);
        DrawTextW(
            mem,
            &mut folder_w,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | DT_PATH_ELLIPSIS | DT_NOPREFIX,
        );
        let _ = SelectObject(mem, HGDIOBJ(font_main.0));
        let _ = SetTextColor(mem, COLORREF(0x00787878)); // RGB(120, 120, 120)
        let mut r = RECT {
            left: s(14.0),
            top: s(32.0),
            right: rc.right - s(14.0),
            bottom: s(54.0),
        };
        let mut hint = wide_no_nul("Clique direito: menu novo  ·  Alt+clique direito: com itens extras  ·  Shift+clique direito: todas as opções  ·  Duplo clique: abrir  ·  Backspace: voltar  ·  Arraste uma pasta para cá");
        DrawTextW(
            mem,
            &mut hint,
            &mut r,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        let line = RECT {
            left: 0,
            top: header_h() - 1,
            right: rc.right,
            bottom: header_h(),
        };
        let lb = CreateSolidBrush(COLORREF(0x00E4E4E4)); // RGB(228, 228, 228)
        FillRect(mem, &line, lb);

        let rh = row_h();
        let mut y = header_h();
        let sel_b = CreateSolidBrush(COLORREF(0x00FFE8D6)); // RGB(214, 232, 255)
        let mut i = scroll;
        while i < entries.len() as i32 && y < rc.bottom - status_h() {
            let e = &entries[i as usize];
            if i == sel {
                let sr = RECT {
                    left: s(6.0),
                    top: y + 1,
                    right: rc.right - s(6.0),
                    bottom: y + rh - 1,
                };
                FillRect(mem, &sr, sel_b);
            }
            if let Some(ic) = e.icon {
                let _ = DrawIconEx(
                    mem,
                    s(14.0),
                    y + (rh - s(16.0)) / 2,
                    ic,
                    s(16.0),
                    s(16.0),
                    0,
                    None,
                    DI_NORMAL,
                );
            }
            if edit.is_invalid() || i != edit_row {
                let _ = SetTextColor(mem, COLORREF(0x001E1E1E));
                let mut tr = RECT {
                    left: s(40.0),
                    top: y,
                    right: rc.right - s(14.0),
                    bottom: y + rh,
                };
                let mut name_w = wide_no_nul(&e.name);
                DrawTextW(
                    mem,
                    &mut name_w,
                    &mut tr,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            i += 1;
            y += rh;
        }
        if entries.is_empty() {
            let _ = SetTextColor(mem, COLORREF(0x00969696)); // RGB(150, 150, 150)
            let mut er = RECT {
                left: s(14.0),
                top: header_h() + s(10.0),
                right: rc.right,
                bottom: header_h() + s(40.0),
            };
            let mut empty = wide_no_nul(
                "(pasta vazia — clique direito aqui testa o menu do fundo da pasta)",
            );
            DrawTextW(mem, &mut empty, &mut er, DT_SINGLELINE | DT_NOPREFIX);
        }
        let st_rect = RECT {
            left: 0,
            top: rc.bottom - status_h(),
            right: rc.right,
            bottom: rc.bottom,
        };
        let sb = CreateSolidBrush(COLORREF(0x00F5F5F5)); // RGB(245, 245, 245)
        FillRect(mem, &st_rect, sb);
        let _ = SetTextColor(mem, COLORREF(0x005A5A5A)); // RGB(90, 90, 90)
        let mut st = RECT {
            left: st_rect.left + s(14.0),
            top: st_rect.top,
            right: st_rect.right - s(14.0),
            bottom: st_rect.bottom,
        };
        let mut status_w = wide_no_nul(&status);
        DrawTextW(
            mem,
            &mut status_w,
            &mut st,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        let _ = BitBlt(hdc, 0, 0, rc.right, rc.bottom, mem, 0, 0, SRCCOPY);
        let _ = SelectObject(mem, old_font);
        let _ = SelectObject(mem, old_bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteObject(HGDIOBJ(lb.0));
        let _ = DeleteObject(HGDIOBJ(sel_b.0));
        let _ = DeleteObject(HGDIOBJ(sb.0));
        let _ = DeleteDC(mem);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// `EditProc` (`menu_teste.cpp`): subclass proc for the rename edit.
extern "system" fn edit_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_KEYDOWN
            && (wparam.0 == VK_RETURN.0 as usize || wparam.0 == VK_ESCAPE.0 as usize)
        {
            if let Ok(parent) = GetParent(hwnd) {
                let _ = PostMessageW(
                    parent,
                    WM_APP + 2,
                    WPARAM(if wparam.0 == VK_RETURN.0 as usize { 1 } else { 0 }),
                    LPARAM(0),
                );
            }
            return LRESULT(0);
        }
        if msg == WM_CHAR && (wparam.0 == '\r' as usize || wparam.0 == 27) {
            return LRESULT(0);
        }
        if msg == WM_KILLFOCUS {
            if let Ok(parent) = GetParent(hwnd) {
                let _ = PostMessageW(parent, WM_APP + 2, WPARAM(1), LPARAM(0));
            }
        }
        let old = state().lock().unwrap().edit_old;
        CallWindowProcW(old, hwnd, msg, wparam, lparam)
    }
}

/// `StartRename` (`menu_teste.cpp`).
fn start_rename(hwnd: HWND, row: i32) {
    if row < 0 {
        return;
    }
    {
        let mut st = state().lock().unwrap();
        st.sel = row;
    }
    ensure_visible(hwnd);
    let (name, dir, scroll, font_main, inst) = {
        let st = state().lock().unwrap();
        (
            st.entries[row as usize].name.clone(),
            st.entries[row as usize].dir,
            st.scroll,
            st.font_main,
            st.inst,
        )
    };
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    let y = header_h() + (row - scroll) * row_h();
    let name_w = wide(&name);
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            PCWSTR::from_raw(name_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(128), // ES_AUTOHSCROLL
            s(36.0),
            y + s(2.0),
            rc.right - s(50.0),
            row_h() - s(4.0),
            hwnd,
            HMENU::default(),
            inst,
            None,
        )
    }
    .unwrap_or_default();
    if edit.is_invalid() {
        return;
    }
    unsafe {
        let _ = SendMessageW(edit, WM_SETFONT, WPARAM(font_main.0 as usize), LPARAM(1));
        let new_proc: WNDPROC = Some(edit_proc);
        let old = SetWindowLongPtrW(
            edit,
            GWLP_WNDPROC,
            std::mem::transmute::<WNDPROC, isize>(new_proc),
        );
        let dot = name.rfind('.');
        let sel_end: isize = if !dir && dot.map(|d| d > 0).unwrap_or(false) {
            dot.unwrap() as isize
        } else {
            -1
        };
        let _ = SendMessageW(edit, EM_SETSEL, WPARAM(0), LPARAM(sel_end));
        let _ = SetFocus(edit);
        let mut st = state().lock().unwrap();
        st.edit = edit;
        st.edit_row = row;
        st.edit_old = std::mem::transmute::<isize, WNDPROC>(old);
    }
    invalidate_main();
}

/// `EndRename` (`menu_teste.cpp`).
fn end_rename(ok: bool) {
    let edit = {
        let mut st = state().lock().unwrap();
        let e = st.edit;
        st.edit = HWND::default();
        e
    };
    if edit.is_invalid() {
        return;
    }
    let mut buf = [0u16; 260];
    let _ = unsafe { GetWindowTextW(edit, &mut buf) };
    let new_name = from_wide(&buf);
    let main = state().lock().unwrap().main;
    let _ = unsafe { SetFocus(main) };
    let _ = unsafe { DestroyWindow(edit) };
    let row = {
        let mut st = state().lock().unwrap();
        let r = st.edit_row;
        st.edit_row = -1;
        r
    };
    if ok && row >= 0 {
        let (old_name, old_path, folder) = {
            let st = state().lock().unwrap();
            if row as usize >= st.entries.len() {
                invalidate_main();
                return;
            }
            (
                st.entries[row as usize].name.clone(),
                st.entries[row as usize].path.clone(),
                st.folder.clone(),
            )
        };
        if !new_name.is_empty() && old_name != new_name {
            let to = format!("{}\\{}", folder, new_name);
            let to_w = wide(&to);
            let from_w = wide(&old_path);
            match unsafe {
                MoveFileW(
                    PCWSTR::from_raw(from_w.as_ptr()),
                    PCWSTR::from_raw(to_w.as_ptr()),
                )
            } {
                Ok(()) => {
                    set_status(&format!("Renomeado para {}", new_name));
                    load_folder(&folder, &new_name);
                    return;
                }
                Err(_) => {
                    let code = unsafe { GetLastError() };
                    set_status(&format!("Falha ao renomear (erro {})", code.0));
                }
            }
        }
    }
    invalidate_main();
}

/// `ShowContext` (`menu_teste.cpp`).
///
/// The menu itself is `ctxmenu::show` — a stub until
/// `src/menu/context_menu.cpp` is ported (see `c_theme_tools::ctxmenu`).
fn show_context(hwnd: HWND, pt: POINT, row: i32, full: bool) {
    let (folder, paths) = {
        let st = state().lock().unwrap();
        (
            st.folder.clone(),
            if row >= 0 && (row as usize) < st.entries.len() {
                vec![st.entries[row as usize].path.clone()]
            } else {
                Vec::new()
            },
        )
    };
    let r = ctxmenu::show(hwnd, pt, &folder, &paths, full);
    if r.hr.is_err() && !r.chosen {
        set_status("Não consegui obter o menu");
        return;
    }
    if !r.chosen {
        return;
    }
    if r.rename {
        start_rename(hwnd, row);
        set_status("Executado: rename (edição no lugar)");
        return;
    }
    let verb = if r.verb.is_empty() {
        "(sem verbo)".to_string()
    } else {
        r.verb.clone()
    };
    let ok = if r.hr.is_ok() { "OK" } else { "erro" };
    set_status(&format!(
        "Executado: {} → {} 0x{:08X}",
        verb,
        ok,
        r.hr.0 as u32
    ));
    unsafe {
        let _ = SetTimer(hwnd, 7, 700, None);
        let _ = SetTimer(hwnd, 8, 2500, None);
    }
}

/// `OpenEntry` (`menu_teste.cpp`).
fn open_entry(i: i32) {
    let (dir, path, folder) = {
        let st = state().lock().unwrap();
        if i < 0 || (i as usize) >= st.entries.len() {
            return;
        }
        let e = &st.entries[i as usize];
        (e.dir, e.path.clone(), st.folder.clone())
    };
    if dir {
        load_folder(&path, "");
        let new_folder = state().lock().unwrap().folder.clone();
        set_status(&format!("Pasta: {}", new_folder));
    } else {
        let main = state().lock().unwrap().main;
        let path_w = wide(&path);
        let folder_w = wide(&folder);
        unsafe {
            let _ = ShellExecuteW(
                main,
                None,
                PCWSTR::from_raw(path_w.as_ptr()),
                None,
                PCWSTR::from_raw(folder_w.as_ptr()),
                SW_SHOWNORMAL,
            );
        }
    }
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => {
                let mut r = LRESULT(0);
                if ctxmenu::forward_owner_msg(msg, wparam, lparam, &mut r) {
                    return r;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATEAPP => {
                if wparam.0 == 0 {
                    ctxmenu::close();
                }
                let editing = !state().lock().unwrap().edit.is_invalid();
                if wparam.0 != 0 && !ctxmenu::is_open() && !editing {
                    reload();
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_PAINT => {
                paint_main(hwnd);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                invalidate_main();
                LRESULT(0)
            }
            WM_DPICHANGED => {
                make_fonts(hwnd);
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let _ = SetFocus(hwnd);
                let i = row_at(hwnd, get_y_lparam(lparam));
                let mut st = state().lock().unwrap();
                if i != st.sel {
                    st.sel = i;
                    drop(st);
                    invalidate_main();
                }
                LRESULT(0)
            }
            WM_LBUTTONDBLCLK => {
                open_entry(row_at(hwnd, get_y_lparam(lparam)));
                LRESULT(0)
            }
            WM_CONTEXTMENU => {
                let x = get_x_lparam(lparam);
                let y = get_y_lparam(lparam);
                let (pt, row) = if x == -1 && y == -1 {
                    let (sel, scroll) = {
                        let st = state().lock().unwrap();
                        (st.sel, st.scroll)
                    };
                    let mut pt = POINT {
                        x: s(60.0),
                        y: if sel >= 0 {
                            header_h() + (sel - scroll) * row_h() + row_h()
                        } else {
                            header_h() + s(10.0)
                        },
                    };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    (pt, sel)
                } else {
                    let pt = POINT { x, y };
                    let mut c = pt;
                    let _ = ScreenToClient(hwnd, &mut c);
                    (pt, row_at(hwnd, c.y))
                };
                {
                    let mut st = state().lock().unwrap();
                    st.sel = row;
                }
                invalidate_main();
                let _ = UpdateWindow(hwnd);
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                show_context(hwnd, pt, row, shift);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let vis = visible_rows(hwnd);
                let mut st = state().lock().unwrap();
                st.scroll -= get_wheel_delta_wparam(wparam) / WHEEL_DELTA as i32 * 3;
                st.scroll = st.scroll.clamp(0, (st.entries.len() as i32 - vis).max(0));
                drop(st);
                invalidate_main();
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == VK_BACK.0 {
                    let (folder, len) = {
                        let st = state().lock().unwrap();
                        (st.folder.clone(), st.folder.chars().count())
                    };
                    if len > 3 {
                        if let Some(k) = folder.rfind('\\') {
                            let child = folder[k + 1..].to_string();
                            let mut p = folder[..k].to_string();
                            if p.chars().count() == 2 {
                                p.push('\\');
                            }
                            load_folder(&p, &child);
                        }
                    }
                    return LRESULT(0);
                }
                if vk == VK_F5.0 {
                    reload();
                    return LRESULT(0);
                }
                if vk == VK_F2.0 {
                    let sel = state().lock().unwrap().sel;
                    start_rename(hwnd, sel);
                    return LRESULT(0);
                }
                if vk == VK_RETURN.0 {
                    let sel = state().lock().unwrap().sel;
                    open_entry(sel);
                    return LRESULT(0);
                }
                if vk == VK_DOWN.0 {
                    let mut st = state().lock().unwrap();
                    if st.sel + 1 < st.entries.len() as i32 {
                        st.sel += 1;
                    }
                    drop(st);
                    ensure_visible(hwnd);
                    invalidate_main();
                    return LRESULT(0);
                }
                if vk == VK_UP.0 {
                    let mut st = state().lock().unwrap();
                    if st.sel > 0 {
                        st.sel -= 1;
                    }
                    drop(st);
                    ensure_visible(hwnd);
                    invalidate_main();
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
                let mut buf = [0u16; 260];
                let n = DragQueryFileW(hdrop, 0, Some(&mut buf));
                DragFinish(hdrop);
                if n > 0 {
                    let p = from_wide(&buf[..n as usize]);
                    let p_w = wide(&p);
                    let a = GetFileAttributesW(PCWSTR::from_raw(p_w.as_ptr()));
                    if a != INVALID_FILE_ATTRIBUTES
                        && (a & FILE_ATTRIBUTE_DIRECTORY.0) != 0
                    {
                        load_folder(&p, "");
                    } else if let Some(k) = p.rfind('\\') {
                        let dir = p[..k].to_string();
                        let name = p[k + 1..].to_string();
                        load_folder(&dir, &name);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == 7 || wparam.0 == 8 {
                    let _ = KillTimer(hwnd, wparam.0);
                    if state().lock().unwrap().edit.is_invalid() {
                        reload();
                    }
                }
                if wparam.0 == 9 {
                    let _ = KillTimer(hwnd, 9);
                    let mut pt = POINT {
                        x: s(120.0),
                        y: header_h() + row_h() / 2,
                    };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    let sel = {
                        let mut st = state().lock().unwrap();
                        st.sel = if st.entries.is_empty() { -1 } else { 0 };
                        st.sel
                    };
                    let _ = SetTimer(hwnd, 10, 1500, None);
                    show_context(hwnd, pt, sel, false);
                    let _ = DestroyWindow(hwnd);
                }
                if wparam.0 == 10 {
                    let _ = KillTimer(hwnd, 10);
                    ctxmenu::close();
                }
                LRESULT(0)
            }
            WM_APP_PLUS_2 => {
                end_rename(wparam.0 != 0);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// `WM_APP + 2`, the rename-commit message (`menu_teste.cpp`).
const WM_APP_PLUS_2: u32 = WM_APP + 2;

fn real_main() -> i32 {
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let hinstance = HINSTANCE(instance.0);
        state().lock().unwrap().inst = hinstance;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);

        let log_path = format!("{}\\menu-teste.log", exe_dir());
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .ok();
        if let Some(f) = f.as_mut() {
            // `"a, ccs=UTF-8"`: a BOM is written when the file is new.
            if f.metadata().map(|m| m.len()).unwrap_or(0) == 0 {
                let _ = f.write_all(&[0xEF, 0xBB, 0xBF]);
            }
        }
        *log_file().lock().unwrap() = f;

        let args: Vec<String> = std::env::args_os()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let dump = args.len() >= 3 && args[1] == "--dump";
        let dump_bg = dump && args.len() >= 4 && args[3] == "--bg";
        let demo = args.len() >= 3 && args[1] == "--demo";
        state().lock().unwrap().demo = demo;
        let mut opt = ctxmenu::Options::default();
        opt.demo = demo;
        if demo {
            opt.fade_ms = 1500;
        }
        ctxmenu::init(hinstance, opt);

        let mut start = String::new();
        if dump || demo {
            start = args[2].clone();
        } else if args.len() >= 2 {
            start = args[1].clone();
        } else if let Ok(p) =
            SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), None)
        {
            start = pwstr_to_string(p);
            CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
        }

        let t = GetLocalTime();
        log(&format!(
            "\n===== {:04}-{:02}-{:02} {:02}:{:02}:{:02}  {}",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            if dump { "(dump)" } else { "" }
        ));

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpfnWndProc: Some(main_proc),
            lpszClassName: w!("MenuTesteMain"),
            style: CS_DBLCLKS,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let main = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            w!("MenuTesteMain"),
            w!("MenuTeste — bancada do menu de contexto"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            820,
            560,
            None,
            None,
            hinstance,
            None,
        )
        .unwrap_or_default();
        state().lock().unwrap().main = main;
        make_fonts(main);
        {
            let mut r = RECT::default();
            let _ = GetWindowRect(main, &mut r);
            let _ = SetWindowPos(
                main,
                HWND::default(),
                0,
                0,
                s(820.0),
                s(560.0),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }

        if dump {
            let rc = ctxmenu::dump_to_log(main, &start, dump_bg);
            return if rc { 0 } else { 1 };
        }

        load_folder(&start, "");
        let _ = ShowWindow(main, SW_SHOWNORMAL);
        let _ = UpdateWindow(main);
        if demo {
            let _ = SetForegroundWindow(main);
            let (folder, first) = {
                let st = state().lock().unwrap();
                (
                    st.folder.clone(),
                    st.entries.first().map(|e| e.path.clone()),
                )
            };
            for a in 3..args.len() {
                if args[a] == "--quente" {
                    if let Some(first) = &first {
                        ctxmenu::warmup(main, &folder, first);
                    }
                }
            }
            let _ = SetTimer(main, 9, 800, None);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        OleUninitialize();
        0
    }
}

fn main() {
    std::process::exit(real_main());
}
