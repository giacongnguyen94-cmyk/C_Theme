//! Port of `src/finder/main.cpp` — the Finder window and file-browser
//! logic (`finder.h` globals + the main window).
//!
//! Entry reading, sorting, grouping, trash, folder watching and the
//! dialog (picker) mode are ported; the Direct2D painting is a minimal
//! GDI background + path bar.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{COLORREF, FILETIME, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, FINDEX_INFO_LEVELS, FINDEX_SEARCH_OPS, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};
use windows::Win32::UI::Shell::{
    IEnumShellItems, IShellItem, SHChangeNotifyRegister, SHCreateItemFromParsingName, SHEmptyRecycleBinW,
    SHGetFileInfoW, BHID_EnumItems, SHCNE_ALLEVENTS, SHCNF_IDLIST, SHCNRF_InterruptLevel, SHGFI_TYPENAME, SHFILEINFOW,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW, GetSystemMetrics,
    PostQuitMessage, RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage, HMENU,
    HWND_TOPMOST, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, WINDOW_EX_STYLE,
    WINDOW_STYLE, WNDCLASSW, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_PAINT, WM_SIZE,
    WS_CAPTION, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_SYSMENU,
};
use windows::core::PCWSTR;

/// Layout constants from `main.cpp`.
pub const SIDEBAR_W: i32 = 142;
pub const TOOLBAR_H: i32 = 53;

/// The media-engine event message.
pub const WM_MEDIA: u32 = 0x8000 + 0x30;
/// The folder-change message.
pub const WM_CHANGE: u32 = 0x8000 + 0x32;

/// `Entry` — one file/folder row.
pub struct Entry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: FILETIME,
    pub kind: String,
}

/// `SideEntry` — a sidebar entry.
pub struct SideEntry {
    pub title: String,
    pub path: String,
    pub kind: i32, // 0 = folder, 1 = smart folder, 2 = tag
}

/// `Column` — a column-view column.
pub struct Column {
    pub path: String,
    pub entries: Vec<Entry>,
}

/// The view mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Icons,
    List,
    Columns,
    Gallery,
}

/// The sort mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Name,
    Date,
    Size,
    Kind,
}

/// `TabState` — one tab's state.
pub struct TabState {
    pub path: String,
    pub entries: Vec<Entry>,
    pub selected: Vec<usize>,
    pub view: ViewMode,
    pub sort: SortMode,
    pub search: String,
}

impl TabState {
    fn new(path: &str) -> Self {
        Self { path: path.to_string(), entries: Vec::new(), selected: Vec::new(), view: ViewMode::Icons, sort: SortMode::Name, search: String::new() }
    }
}

/// The picker (dialog) mode arguments.
pub struct Picker {
    pub mode: String, // abrir | salvar | pasta
    pub multi: bool,
    pub no_confirm: bool,
    pub types: Vec<String>,
    pub type_index: i32,
    pub name: String,
    pub ok_label: String,
    pub ext: String,
    pub result_file: String,
    pub parent: HWND,
}

impl Default for Picker {
    fn default() -> Self {
        Self {
            mode: String::new(),
            multi: false,
            no_confirm: false,
            types: Vec::new(),
            type_index: 0,
            name: String::new(),
            ok_label: "Escolher".to_string(),
            ext: String::new(),
            result_file: String::new(),
            parent: HWND::default(),
        }
    }
}

static MAIN_WND: OnceLock<crate::Shared<Mutex<HWND>>> = OnceLock::new();
static TAB: OnceLock<Mutex<TabState>> = OnceLock::new();
static PICKER: OnceLock<crate::Shared<Mutex<Option<Picker>>>> = OnceLock::new();
static SHOW_HIDDEN: AtomicBool = AtomicBool::new(false);
static SEARCH_FIELD: OnceLock<Mutex<crate::textfield::TextField>> = OnceLock::new();
static SEARCH_ACTIVE: AtomicBool = AtomicBool::new(false);
static THUMB_CACHE: OnceLock<Mutex<Vec<crate::thumbs::Result>>> = OnceLock::new();
static SIDEBAR: OnceLock<Mutex<Vec<SideEntry>>> = OnceLock::new();

fn main_wnd() -> &'static Mutex<HWND> {
    MAIN_WND.get_or_init(|| crate::Shared(Mutex::new(HWND::default())))
}

fn tab() -> &'static Mutex<TabState> {
    TAB.get_or_init(|| Mutex::new(TabState::new("C:\\")))
}

fn picker() -> &'static Mutex<Option<Picker>> {
    PICKER.get_or_init(|| crate::Shared(Mutex::new(None)))
}

fn search_field() -> &'static Mutex<crate::textfield::TextField> {
    SEARCH_FIELD.get_or_init(|| Mutex::new(crate::textfield::TextField::default()))
}

fn thumb_cache() -> &'static Mutex<Vec<crate::thumbs::Result>> {
    THUMB_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn sidebar() -> &'static Mutex<Vec<SideEntry>> {
    SIDEBAR.get_or_init(|| {
        Mutex::new(vec![
            SideEntry { title: "Recentes".to_string(), path: String::new(), kind: 1 },
            SideEntry { title: "Documentos".to_string(), path: "Documents".to_string(), kind: 0 },
            SideEntry { title: "Transferências".to_string(), path: "Downloads".to_string(), kind: 0 },
            SideEntry { title: "Imagens".to_string(), path: "Pictures".to_string(), kind: 0 },
            SideEntry { title: "Música".to_string(), path: "Music".to_string(), kind: 0 },
            SideEntry { title: "Filmes".to_string(), path: "Videos".to_string(), kind: 0 },
        ])
    })
}

/// `IsDarkMode()` — dark mode from the Personalize key.
pub fn is_dark_mode() -> bool {
    c_theme_shell::ui::dark()
}

/// `KindName(path)` — the type name via `SHGetFileInfoW`.
pub fn kind_name(path: &str) -> String {
    let path_w = wide(path);
    let mut info = SHFILEINFOW::default();
    unsafe {
        let _ = SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME,
        );
    }
    from_wide(&info.szTypeName)
}

/// `ReadEntries(path, showHidden)` — read a folder's entries.
pub fn read_entries(path: &str, show_hidden: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    let pattern = format!("{path}\\*");
    let mut data = WIN32_FIND_DATAW::default();
    let h = unsafe {
        FindFirstFileExW(
            PCWSTR::from_raw(wide(&pattern).as_ptr()),
            FINDEX_INFO_LEVELS(0),
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            FINDEX_SEARCH_OPS(0),
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(h) = h else { return out };
    loop {
        let name = from_wide(&data.cFileName);
        if name != "." && name != ".." {
            const HIDDEN: u32 = 0x2;
            const SYSTEM: u32 = 0x4;
            const REPARSE: u32 = 0x400;
            let hidden = (data.dwFileAttributes & (HIDDEN | SYSTEM | REPARSE)) != 0;
            if show_hidden || (!hidden && !name.starts_with('.')) {
                const DIRECTORY: u32 = 0x10;
                let is_dir = (data.dwFileAttributes & DIRECTORY) != 0;
                let full = format!("{path}\\{name}");
                let size = if is_dir {
                    0
                } else {
                    ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64
                };
                out.push(Entry {
                    path: full.clone(),
                    name: name.clone(),
                    is_dir,
                    size,
                    mtime: data.ftLastWriteTime,
                    kind: if is_dir { "Pasta".to_string() } else { kind_name(&full) },
                });
            }
        }
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    out
}

/// `SortItems(entries, sort)` — sort the entries in place.
pub fn sort_items(entries: &mut [Entry], sort: SortMode) {
    match sort {
        SortMode::Name => entries.sort_by(|a, b| {
            b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        }),
        SortMode::Date => entries.sort_by(|a, b| {
            let ta = ((a.mtime.dwHighDateTime as u64) << 32) | a.mtime.dwLowDateTime as u64;
            let tb = ((b.mtime.dwHighDateTime as u64) << 32) | b.mtime.dwLowDateTime as u64;
            tb.cmp(&ta)
        }),
        SortMode::Size => entries.sort_by(|a, b| b.size.cmp(&a.size)),
        SortMode::Kind => entries.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))),
    }
}

/// `GroupOf(entry, sort)` — the group label for an entry.
pub fn group_of(e: &Entry, sort: SortMode) -> String {
    match sort {
        SortMode::Kind => e.kind.clone(),
        SortMode::Size => {
            if e.size < 1024 * 1024 {
                "Pequeno".to_string()
            } else if e.size < 100 * 1024 * 1024 {
                "Médio".to_string()
            } else {
                "Grande".to_string()
            }
        }
        SortMode::Date => {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
            let day = now - (now % 86_400);
            let ft = ((e.mtime.dwHighDateTime as u64) << 32) | e.mtime.dwLowDateTime as u64;
            let m = (ft as i64 / 10_000_000) - 11_644_473_600;
            if m >= day {
                "Hoje".to_string()
            } else if m >= day - 86_400 {
                "Ontem".to_string()
            } else if m >= day - 7 * 86_400 {
                "Semana Passada".to_string()
            } else {
                "Mais Antigo".to_string()
            }
        }
        SortMode::Name => {
            if e.is_dir {
                "Pastas".to_string()
            } else {
                "Ficheiros".to_string()
            }
        }
    }
}

/// `Navigate(path)` — navigate the current tab to `path`.
pub fn navigate(path: &str) {
    let mut t = tab().lock().unwrap();
    t.path = path.to_string();
    t.entries = read_entries(path, SHOW_HIDDEN.load(Ordering::Relaxed));
    let sort = t.sort;
    sort_items(&mut t.entries, sort);
    t.selected.clear();
    drop(t);
    watch_folder(path);
    invalidate();
    log_line(&format!("finder: navegar para {path}"));
}

/// `LoadTrash()` — load the Recycle Bin entries.
pub fn load_trash() -> Vec<Entry> {
    let mut out = Vec::new();
    let Ok(item): windows::core::Result<IShellItem> = (unsafe {
        SHCreateItemFromParsingName(
            PCWSTR::from_raw(wide("shell:::{645FF040-5081-101B-9F08-00AA002F954E}").as_ptr()),
            None,
        )
    }) else {
        return out;
    };
    let Ok(en) = (unsafe { item.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) }) else {
        return out;
    };
    loop {
        let mut items: [Option<IShellItem>; 1] = [None];
        let mut fetched = 0u32;
        if unsafe { en.Next(&mut items, Some(&mut fetched as *mut u32)) }.is_err() || fetched == 0 {
            break;
        }
        let Some(it) = items[0].take() else { break };
        let path = unsafe { it.GetDisplayName(SIGDN_FILESYSPATH).ok().map(|s| s.to_string().unwrap_or_default()).unwrap_or_default() };
        let name = unsafe { it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|s| s.to_string().unwrap_or_default()).unwrap_or_default() };
        out.push(Entry { path, name, is_dir: false, size: 0, mtime: FILETIME::default(), kind: "Lixo".to_string() });
    }
    out
}

/// `TrashVerb(path, verb)` — run a verb on a trash item.
pub fn trash_verb(path: &str, verb: &str) -> i32 {
    c_theme_shell::context_menu::invoke_verb(HWND::default(), path, &[path.to_string()], verb)
}

/// `EmptyTrash()` — empty the Recycle Bin.
pub fn empty_trash() -> bool {
    unsafe { SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), windows::Win32::UI::Shell::SHERB_NOCONFIRMATION).is_ok() }
}

/// `CopyPathnames()` — copy the selected paths to the clipboard.
pub fn copy_pathnames() {
    let t = tab().lock().unwrap();
    let paths: Vec<String> = t.selected.iter().filter_map(|i| t.entries.get(*i)).map(|e| e.path.clone()).collect();
    drop(t);
    if paths.is_empty() {
        return;
    }
    let text = paths.join("\r\n");
    unsafe {
        let owner = windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow();
        if windows::Win32::System::DataExchange::OpenClipboard(owner).is_err() {
            return;
        }
        let _ = windows::Win32::System::DataExchange::EmptyClipboard();
        let w = wide(&text);
        let bytes = w.len() * 2;
        if let Ok(h) = windows::Win32::System::Memory::GlobalAlloc(windows::Win32::System::Memory::GMEM_MOVEABLE, bytes) {
            let p = windows::Win32::System::Memory::GlobalLock(h);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, p as *mut u8, bytes);
                let _ = windows::Win32::System::Memory::GlobalUnlock(h);
                let _ = windows::Win32::System::DataExchange::SetClipboardData(
                    windows::Win32::System::Ole::CF_UNICODETEXT.0 as u32,
                    windows::Win32::Foundation::HANDLE(h.0),
                );
            }
        }
        let _ = windows::Win32::System::DataExchange::CloseClipboard();
    }
}

/// `GetInfo(path)` — show Get Info for `path`.
pub fn get_info(path: &str) {
    crate::info::show(path, HWND::default(), "", is_dark_mode(), false, i32::MIN, 0);
}

/// `PedirEtiquetas()` — request the tags for the visible entries
/// (background thread).
pub fn pedir_etiquetas() {
    let paths: Vec<String> = {
        let t = tab().lock().unwrap();
        t.entries.iter().map(|e| e.path.clone()).collect()
    };
    std::thread::spawn(move || {
        for p in paths {
            let _ = crate::tags::read(&p);
        }
    });
}

/// `WatchFolder(path)` — watch a folder for changes.
pub fn watch_folder(path: &str) {
    let wnd = *main_wnd().lock().unwrap();
    if wnd == HWND::default() {
        return;
    }
    let path_w = wide(path);
    let pidl = unsafe {
        windows::Win32::UI::Shell::ILCreateFromPathW(PCWSTR(path_w.as_ptr()))
    };
    if pidl.is_null() {
        return;
    }
    let entry = windows::Win32::UI::Shell::SHChangeNotifyEntry { pidl, fRecursive: windows::Win32::Foundation::BOOL(1) };
    unsafe {
        // `SHChangeNotifyRegister` takes a `SHCNRF_SOURCE` (not the
        // `SHCNF_*` flags) and `fevents` as plain `i32` in 0.58.
        let _ = SHChangeNotifyRegister(wnd, SHCNRF_InterruptLevel, SHCNE_ALLEVENTS.0 as i32, WM_CHANGE, 1, &entry);
        windows::Win32::UI::Shell::ILFree(Some(pidl));
    }
}

/// `DropSpotAt(clientPx)` — the drop spot under a client point.
pub fn drop_spot_at(client: POINT) -> crate::drop::DropSpot {
    // Sidebar: insert position.
    if client.x < SIDEBAR_W && client.y > TOOLBAR_H {
        let row = (client.y - TOOLBAR_H) / 28;
        return crate::drop::DropSpot { kind: crate::drop::DropKind::SidebarInsert, path: String::new(), index: row, item: -1, row, seg: -1 };
    }
    // Content: item under the point (icons view: 96×96 cells).
    let t = tab().lock().unwrap();
    let view = t.view;
    let n = t.entries.len();
    let idx = if view == ViewMode::List {
        let row = (client.y - TOOLBAR_H) / 28;
        row as usize
    } else {
        let cols = ((client.x - SIDEBAR_W) / 96).max(0);
        let rows = ((client.y - TOOLBAR_H) / 96).max(0);
        let width_cells = 6usize;
        (rows as usize) * width_cells + (cols as usize)
    };
    if idx < n {
        let e = &t.entries[idx];
        if e.is_dir {
            return crate::drop::DropSpot { kind: crate::drop::DropKind::Folder, path: e.path.clone(), index: idx as i32, item: idx as i32, row: -1, seg: -1 };
        }
    }
    crate::drop::DropSpot::default()
}

/// `Invalidate()` — repaint the main window.
pub fn invalidate() {
    let wnd = *main_wnd().lock().unwrap();
    if wnd != HWND::default() {
        unsafe {
            let _ = InvalidateRect(wnd, None, windows::Win32::Foundation::BOOL(1));
        }
    }
}

fn paint(h: HWND) {
    unsafe {
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        let dc = windows::Win32::Graphics::Gdi::BeginPaint(h, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let dark = is_dark_mode();
        let brush = windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(if dark { 0x1E1E1E } else { 0xF5F5F5 }));
        let _ = windows::Win32::Graphics::Gdi::FillRect(dc, &r, brush);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(brush.0));
        // Path bar text.
        let path = tab().lock().unwrap().path.clone();
        let mut text = wide(&path);
        let _ = windows::Win32::Graphics::Gdi::SetBkMode(dc, windows::Win32::Graphics::Gdi::TRANSPARENT);
        let _ = windows::Win32::Graphics::Gdi::SetTextColor(dc, COLORREF(if dark { 0xFFFFFF } else { 0x000000 }));
        let mut tr = RECT { left: SIDEBAR_W + 12, top: 14, right: r.right - 12, bottom: TOOLBAR_H };
        let _ = windows::Win32::Graphics::Gdi::DrawTextW(dc, &mut text, &mut tr, windows::Win32::Graphics::Gdi::DT_LEFT | windows::Win32::Graphics::Gdi::DT_VCENTER | windows::Win32::Graphics::Gdi::DT_SINGLELINE);
        let _ = windows::Win32::Graphics::Gdi::EndPaint(h, &ps);
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_CREATE => {
            *main_wnd().lock().unwrap() = h;
            let _ = crate::gfx::init(h);
            crate::shadow::create(h);
            crate::media::init(h, WM_MEDIA);
            crate::thumbs::set_target(h);
            let _ = crate::drop::create_drop_target(h);
            navigate("C:\\");
            LRESULT(0)
        }
        WM_SIZE => {
            let wpx = (l.0 & 0xFFFF) as u32;
            let hpx = ((l.0 >> 16) & 0xFFFF) as u32;
            crate::gfx::resize(wpx, hpx);
            crate::tahoe::size(h, wpx as f32, hpx as f32, is_dark_mode());
            crate::shadow::update();
            LRESULT(0)
        }
        WM_PAINT => {
            paint(h);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if SEARCH_ACTIVE.load(Ordering::Relaxed) {
                let mut f = search_field().lock().unwrap();
                let handled = f.on_key(w.0 as u32, false, false);
                if handled {
                    let mut t = tab().lock().unwrap();
                    t.search = f.text.clone();
                    drop(t);
                    invalidate();
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (w.0 & 0xFFFF) as u32;
            match id {
                1 => {
                    // Back.
                    let t = tab().lock().unwrap();
                    let p = t.path.clone();
                    drop(t);
                    if let Some(parent) = std::path::Path::new(&p).parent() {
                        navigate(&parent.to_string_lossy());
                    }
                }
                2 => {
                    // Toggle search.
                    SEARCH_ACTIVE.store(true, Ordering::Relaxed);
                    search_field().lock().unwrap().set_text("", false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHANGE => {
            let path = tab().lock().unwrap().path.clone();
            let mut t = tab().lock().unwrap();
            t.entries = read_entries(&path, SHOW_HIDDEN.load(Ordering::Relaxed));
            let sort = t.sort;
            sort_items(&mut t.entries, sort);
            drop(t);
            invalidate();
            LRESULT(0)
        }
        WM_MEDIA => {
            crate::media::on_event(w.0 as u32);
            LRESULT(0)
        }
        crate::thumbs::WM_THUMB => {
            let res = crate::thumbs::result_from_lparam(l);
            thumb_cache().lock().unwrap().push(*res);
            invalidate();
            LRESULT(0)
        }
        WM_CLOSE => {
            // Picker mode: write the result file.
            let p = picker().lock().unwrap();
            if let Some(p) = p.as_ref() {
                if !p.result_file.is_empty() {
                    let t = tab().lock().unwrap();
                    let chosen: Vec<String> = t.selected.iter().filter_map(|i| t.entries.get(*i)).map(|e| e.path.clone()).collect();
                    drop(t);
                    let mut out = format!("tipo={}\n", p.type_index);
                    for c in chosen {
                        out.push_str(&c);
                        out.push('\n');
                    }
                    let _ = std::fs::write(&p.result_file, out);
                }
            }
            drop(p);
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            crate::shadow::destroy();
            *main_wnd().lock().unwrap() = HWND::default();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn parse_args() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    let mut start: Option<String> = None;
    let mut p = Picker::default();
    let mut is_picker = false;
    while i < args.len() {
        match args[i].as_str() {
            "--escolher" => {
                is_picker = true;
                if i + 1 < args.len() {
                    p.mode = args[i + 1].clone();
                    i += 1;
                }
            }
            "--multi" => p.multi = true,
            "--sem-confirmar" => p.no_confirm = true,
            "--tipos" => {
                if i + 1 < args.len() {
                    p.types = args[i + 1].split('|').map(|s| s.to_string()).collect();
                    i += 1;
                }
            }
            "--tipo" => {
                if i + 1 < args.len() {
                    p.type_index = args[i + 1].parse().unwrap_or(0);
                    i += 1;
                }
            }
            "--nome" => {
                if i + 1 < args.len() {
                    p.name = args[i + 1].clone();
                    i += 1;
                }
            }
            "--ok" => {
                if i + 1 < args.len() {
                    p.ok_label = args[i + 1].clone();
                    i += 1;
                }
            }
            "--ext" => {
                if i + 1 < args.len() {
                    p.ext = args[i + 1].clone();
                    i += 1;
                }
            }
            "--resultado" => {
                if i + 1 < args.len() {
                    p.result_file = args[i + 1].clone();
                    i += 1;
                }
            }
            "--pai" => {
                if i + 1 < args.len() {
                    p.parent = HWND(args[i + 1].parse::<usize>().unwrap_or(0) as *mut core::ffi::c_void);
                    i += 1;
                }
            }
            "--abrir" => {
                if i + 1 < args.len() {
                    start = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--info-admin" => {
                if i + 1 < args.len() {
                    start = Some(args[i + 1].clone());
                    i += 1;
                }
            }
            "--lista" => {}
            a if !a.starts_with("--") && start.is_none() => {
                start = Some(a.to_string());
            }
            _ => {}
        }
        i += 1;
    }
    if is_picker {
        *picker().lock().unwrap() = Some(p);
    }
    if let Some(s) = start {
        tab().lock().unwrap().path = s;
    }
}

/// `run()` — the Finder entry point (`wWinMain`).
pub fn run() -> i32 {
    parse_args();
    let cls = wide("Arquivos");
    let wc = WNDCLASSW {
        style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
        lpfnWndProc: Some(wndproc),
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
        let cx = GetSystemMetrics(SM_CXSCREEN);
        let cy = GetSystemMetrics(SM_CYSCREEN);
        let w = 1100.min(cx - 40);
        let h = 700.min(cy - 40);
        let title = wide("Finder");
        let wnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR::from_raw(cls.as_ptr()),
            PCWSTR::from_raw(title.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            (cx - w) / 2, (cy - h) / 2, w, h,
            HWND::default(),
            HMENU::default(),
            windows::Win32::Foundation::HINSTANCE::default(),
            None,
        );
        let Ok(wnd) = wnd else {
            log_line("finder: não foi possível criar a janela");
            return 1;
        };
        crate::tahoe::frame(wnd, true);
        let _ = SetWindowPos(wnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE);
        let _ = ShowWindow(wnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        msg.wParam.0 as i32
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::UI::WindowsAndMessaging::WS_POPUP as _UnusedPopup;
pub use windows::Win32::UI::WindowsAndMessaging::WS_SYSMENU as _UnusedSysMenu;
pub use windows::Win32::UI::WindowsAndMessaging::WS_CAPTION as _UnusedCaption;
pub use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW as _UnusedTool;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE as _UnusedStyle;
pub use windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE as _UnusedEx;
