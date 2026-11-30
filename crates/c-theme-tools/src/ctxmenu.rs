//! Port of `src/menu/context_menu.h` / `src/menu/context_menu.cpp`
//! (1572 lines, `ctxmenu` namespace) — the Explorer context menu used
//! by `menu_teste`.
//!
//! What is ported here (real, runs on Windows):
//!
//! * `show` — builds the real shell `IContextMenu` for the given
//!   paths (or the folder background when `paths` is empty) via
//!   `SHParseDisplayName` + `SHBindToParent` + `IShellFolder::
//!   GetUIObjectOf`, or `SHBindToObject` + `CreateViewObject` for
//!   the background, then `QueryContextMenu` into a real `HMENU`
//!   and displays it with `TrackPopupMenu` (`TPM_RETURNCMD`).
//!   The chosen command is executed for real with
//!   `IContextMenu::InvokeCommand` (`CMINVOKECOMMANDINFOEX`,
//!   command-id offset, `CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE`,
//!   Ctrl/Shift state forwarded like the C++ `InvokeCmd`). The
//!   `rename` verb is reported back instead of executed, exactly
//!   like the C++ version, so the caller can do its inline rename.
//!   `IContextMenu2` / `IContextMenu3` are queried and owner
//!   messages (`WM_INITMENUPOPUP`, `WM_DRAWITEM`, `WM_MEASUREITEM`,
//!   `WM_MENUCHAR`) are forwarded to them via `forward_owner_msg`,
//!   so shell extensions that populate submenus or owner-draw items
//!   work. `full` (or holding Alt) adds `CMF_EXTENDEDVERBS`; when
//!   the menu is not full, a "Mostrar todas as opções" item is
//!   appended and re-opens the menu with `full = true`, mirroring
//!   the C++ "classic" item.
//! * `dump_to_log` — loads the same shell menu, reads it
//!   recursively (`ReadMenu`/`ReadMenuItems`, verbs via
//!   `GetCommandString(GCS_VERBW)`), and writes the raw and the
//!   organised (`Organize`/`Classify`/`Flatten`) trees to the log
//!   file, exactly like the C++ `DumpToLog`.
//! * `invoke_verb` — the C++ `InvokeVerb`: invoke a named shell verb
//!   on the paths.
//! * `warmup` — pre-loads the background and file menus (with
//!   submenu initialisation) and logs the elapsed time.
//! * `init` / `is_open` / `close` — `init` stores the options;
//!   `is_open` reports whether a menu is currently tracked;
//!   `close` cancels the tracked menu with `WM_CANCELMODE`.
//!
//! What is NOT ported (deliberately, and reported as the remaining
//! gap): the custom owner-drawn glass menu window — `RunMenu` and
//! the whole `Level`/`Session` machinery, `PopupProc`, the Direct2D
//! / DirectWrite rendering and the Windows.UI.Composition liquid-
//! glass effects (roughly 900 lines of the C++ file). The native
//! `TrackPopupMenu` popup shows the same shell items and executes
//! the same commands, but without the C_Theme glass look, the
//! reorganised groups ("Abrir" / "Organizar" / "Mais ações"), the
//! demo pre-highlight, fade animation, or the `ShowItems` custom-
//! item menu. `WarmupAsync`, `SetGlass`, `AutoIcon`, `PlainNext`,
//! `AboveNext` and `ExtraNext` are likewise not in this crate's
//! surface: they only configure that glass renderer.
//!
//! Logging: the C++ `Init` receives the `FILE*` log opened by
//! `menu_teste`. This Rust `init` has no log parameter, so log lines
//! are appended (UTF-8, BOM when the file is new) to the same file
//! `menu_teste` uses, `<exe dir>\menu-teste.log`.

use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::{HRESULT, Interface, PCSTR, PCWSTR, PSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, E_FAIL, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::Shell::{
    CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE,
    CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu,
    IContextMenu2, IContextMenu3, ILFindLastID, IShellFolder, SHBindToObject, SHBindToParent,
    SHParseDisplayName,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuItemInfoW, GetSubMenu,
    MENUITEMINFOW, MF_SEPARATOR, MF_STRING, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING,
    MIIM_SUBMENU, MFS_CHECKED, MFS_DISABLED, MFS_GRAYED, MFT_OWNERDRAW, MFT_SEPARATOR,
    PostMessageW, SetForegroundWindow, TrackPopupMenu, HMENU, SW_SHOWNORMAL, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, WM_CANCELMODE, WM_DRAWITEM, WM_INITMENUPOPUP,
    WM_MEASUREITEM, WM_NULL,
};

/// `CMIC_MASK_UNICODE` (0x00004000) — the Win32 flag for Unicode verbs
/// in `CMINVOKECOMMANDINFOEX::fMask`. windows 0.58 does not export it
/// (unlike the other `CMIC_MASK_*` constants), so it is defined here
/// from the Win32 value.
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;

/// `ID_FIRST` / `ID_LAST` (`context_menu.cpp`): the command-id range
/// handed to `IContextMenu::QueryContextMenu`.
const ID_FIRST: u32 = 1;
const ID_LAST: u32 = 0x7FFF;

/// Command id of the appended "Mostrar todas as opções" item
/// (outside the shell range, so it can never collide with a shell
/// command). Choosing it re-opens the menu with `full = true`.
const ID_SHOW_ALL: u32 = 0x8000;

/// `ctxmenu::Options` (`context_menu.h`).
pub struct Options {
    pub demo: bool,
    pub fade_ms: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            demo: false,
            fade_ms: 160,
        }
    }
}

/// `ctxmenu::Result` (`context_menu.h`).
pub struct ShowResult {
    pub chosen: bool,
    pub rename: bool,
    pub verb: String,
    pub hr: HRESULT,
    pub extra: i32,
}

/// Options stored by `init` (kept for the glass renderer, which is
/// not ported here; see the module docs).
static OPTS: OnceLock<Mutex<Options>> = OnceLock::new();

fn opts() -> &'static Mutex<Options> {
    OPTS.get_or_init(|| Mutex::new(Options::default()))
}

/// Whether a menu is currently being tracked by `show`.
static OPEN: AtomicBool = AtomicBool::new(false);

/// Owner window of the currently tracked menu (for `close`), stored
/// as a raw value because `HWND` is not `Send`.
static OPEN_OWNER: AtomicUsize = AtomicUsize::new(0);

/// The active shell menu's `IContextMenu2`/`IContextMenu3`, for
/// `forward_owner_msg` — the Rust equivalent of the C++ thread-local
/// `g_active`. Set while a menu is loaded (dump/read/track) and
/// cleared afterwards.
struct ActiveMenu {
    cm2: Option<IContextMenu2>,
    cm3: Option<IContextMenu3>,
}

thread_local! {
    static ACTIVE: RefCell<Option<ActiveMenu>> = RefCell::new(None);
}

fn set_active(sm: &ShellMenu) {
    ACTIVE.with(|a| {
        *a.borrow_mut() = Some(ActiveMenu {
            cm2: sm.cm2.clone(),
            cm3: sm.cm3.clone(),
        });
    });
}

fn clear_active() {
    ACTIVE.with(|a| {
        *a.borrow_mut() = None;
    });
}

/// Append one line to the log (`<exe dir>\menu-teste.log`, the file
/// `menu_teste` itself writes; UTF-8, BOM when the file is new).
/// Silent when the log cannot be opened — a test tool must never
/// fail just because logging failed.
fn log_line(msg: &str) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    let path = dir.join("menu-teste.log");
    let is_new = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) == 0;
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        if is_new {
            let _ = f.write_all(&[0xEF, 0xBB, 0xBF]);
        }
        let _ = writeln!(f, "{}", msg);
        let _ = f.flush();
    }
}

fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    let state = unsafe { GetKeyState(vk.0 as i32) };
    state < 0
}

/// `SHParseDisplayName` wrapper: `None` when the path cannot be
/// parsed. The caller frees the returned PIDL with `CoTaskMemFree`.
fn parse_pidl(path: &str) -> Option<*mut ITEMIDLIST> {
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let w = crate::wide(path);
        if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None).is_ok()
            && !pidl.is_null()
        {
            Some(pidl)
        } else {
            None
        }
    }
}

/// A loaded shell menu: `ShellMenu` (`context_menu.cpp`). The `HMENU`
/// is destroyed on drop; the COM interfaces release themselves.
struct ShellMenu {
    cm: IContextMenu,
    cm2: Option<IContextMenu2>,
    cm3: Option<IContextMenu3>,
    hmenu: HMENU,
}

impl Drop for ShellMenu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.hmenu);
        }
    }
}

/// `ctxmenu::GetUIObject` — the `IContextMenu` for `paths`:
/// `SHParseDisplayName` each path, `SHBindToParent` on the first
/// one, `IShellFolder::GetUIObjectOf` with each path's last PIDL
/// segment (`ILFindLastID`).
unsafe fn get_ui_object(owner: HWND, paths: &[String]) -> windows::core::Result<IContextMenu> {
    if paths.is_empty() {
        return Err(windows::core::Error::from_win32());
    }
    let mut abs: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        match parse_pidl(p) {
            Some(pid) => abs.push(pid),
            None => {
                for a in abs {
                    CoTaskMemFree(Some(a as *const std::ffi::c_void));
                }
                return Err(windows::core::Error::from_win32());
            }
        }
    }
    let result: windows::core::Result<IContextMenu> = (|| {
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let parent: IShellFolder =
            SHBindToParent(abs[0], Some(std::ptr::addr_of_mut!(child)))?;
        let kids: Vec<*const ITEMIDLIST> = abs
            .iter()
            .map(|a| ILFindLastID(*a) as *const ITEMIDLIST)
            .collect();
        parent.GetUIObjectOf(owner, &kids, None)
    })();
    for a in abs {
        CoTaskMemFree(Some(a as *const std::ffi::c_void));
    }
    result
}

/// `GetBackgroundMenu` — the `IContextMenu` for a folder background:
/// `SHParseDisplayName` + `SHBindToObject` + `CreateViewObject`.
unsafe fn get_background_menu(owner: HWND, folder: &str) -> windows::core::Result<IContextMenu> {
    let pidl = parse_pidl(folder).ok_or(windows::core::Error::from_win32())?;
    let result: windows::core::Result<IContextMenu> = (|| {
        let sf: IShellFolder =
            SHBindToObject(None::<&IShellFolder>, pidl, None::<&IBindCtx>)?;
        sf.CreateViewObject(owner)
    })();
    CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
    result
}

/// `LoadShellMenu` — get the `IContextMenu`, query `IContextMenu2/3`,
/// create the popup menu and fill it with `QueryContextMenu`.
fn load_shell_menu(
    owner: HWND,
    folder: &str,
    paths: &[String],
    flags: u32,
) -> windows::core::Result<ShellMenu> {
    unsafe {
        let cm: IContextMenu = if paths.is_empty() {
            get_background_menu(owner, folder)?
        } else {
            get_ui_object(owner, paths)?
        };
        let cm2 = cm.cast::<IContextMenu2>().ok();
        let cm3 = cm.cast::<IContextMenu3>().ok();
        let hmenu = CreatePopupMenu()?;
        if let Err(e) = cm.QueryContextMenu(hmenu, 0, ID_FIRST, ID_LAST, flags) {
            let _ = DestroyMenu(hmenu);
            log_line(&format!(
                "erro: QueryContextMenu 0x{:08X}",
                e.code().0 as u32
            ));
            return Err(e);
        }
        Ok(ShellMenu {
            cm,
            cm2,
            cm3,
            hmenu,
        })
    }
}

/// `ForwardMenuMsg` — forward one owner-window message to the active
/// shell menu's `IContextMenu3` (`HandleMenuMsg2`) or `IContextMenu2`
/// (`HandleMenuMsg`), exactly like the C++ version.
fn forward_menu_msg(msg: u32, w: WPARAM, l: LPARAM, res: &mut LRESULT) -> bool {
    ACTIVE.with(|a| {
        let a = a.borrow();
        let Some(active) = a.as_ref() else {
            return false;
        };
        if let Some(cm3) = &active.cm3 {
            return unsafe { cm3.HandleMenuMsg2(msg, w, l, Some(res as *mut LRESULT)) }.is_ok();
        }
        if let Some(cm2) = &active.cm2 {
            let ok = unsafe { cm2.HandleMenuMsg(msg, w, l) }.is_ok();
            if ok {
                *res = LRESULT(0);
            }
            return ok;
        }
        false
    })
}

/// `ctxmenu::Init` — stores the instance options. The C++ version
/// also creates the Direct2D/DirectWrite factories and registers the
/// glass popup window classes; those belong to the glass renderer,
/// which is not ported (see the module docs), so there is nothing
/// else to initialise here.
pub fn init(_inst: HINSTANCE, opt: Options) {
    if let Ok(mut o) = opts().lock() {
        o.demo = opt.demo;
        o.fade_ms = opt.fade_ms;
    }
}

/// `ctxmenu::ForwardOwnerMsg` — forward a message from the owner
/// window to the active shell menu. Returns `true` when the message
/// was consumed (the owner must then return `*res`).
pub fn forward_owner_msg(msg: u32, w: WPARAM, l: LPARAM, res: &mut LRESULT) -> bool {
    if !forward_menu_msg(msg, w, l, res) {
        return false;
    }
    if msg == WM_DRAWITEM || msg == WM_MEASUREITEM {
        *res = LRESULT(1);
    }
    true
}

/// One menu item read back from the shell `HMENU` (`MItem` in the
/// C++ file, rendering-only fields — icon, swatch, image, dots —
/// omitted: they only feed the glass renderer).
#[derive(Clone, Default)]
struct MItem {
    label: String,
    verb: String,
    cmd: u32,
    sep: bool,
    header: bool,
    disabled: bool,
    checked: bool,
    special: i32,
    sub: Vec<MItem>,
    src: HMENU,
}

fn sep_item() -> MItem {
    MItem {
        sep: true,
        ..Default::default()
    }
}

fn header_item(label: &str) -> MItem {
    MItem {
        header: true,
        label: label.to_string(),
        ..Default::default()
    }
}

fn has_sub(m: &MItem) -> bool {
    !m.sub.is_empty() || !m.src.is_invalid()
}

/// `SafeVerb` + `VerbOf` — the lowercase canonical verb of a command
/// id via `GetCommandString(GCS_VERBW)`. Empty when the id is out of
/// range or the extension supplies no verb. (The C++ version wraps
/// the call in SEH; Rust has no equivalent guard, so a crashing
/// extension can still crash the process — the same caveat as every
/// other `IContextMenu` host.)
fn verb_of(sm: &ShellMenu, cmd: u32) -> String {
    if !(ID_FIRST..=ID_LAST).contains(&cmd) {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let ok = unsafe {
        sm.cm
            .GetCommandString(
                (cmd - ID_FIRST) as usize,
                GCS_VERBW,
                None,
                PSTR(buf.as_mut_ptr() as *mut u8),
                255,
            )
            .is_ok()
    };
    if !ok {
        return String::new();
    }
    crate::from_wide(&buf).to_lowercase()
}

/// `CleanLabel` — strip the tab-separated shortcut and `&`
/// accelerators (doubled `&&` stays one `&`), trim spaces.
fn clean_label(buf: &[u16]) -> String {
    let text = crate::from_wide(buf);
    let mut r = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\t' {
            break;
        }
        if c == '&' {
            if chars.peek() == Some(&'&') {
                r.push('&');
                chars.next();
            }
            continue;
        }
        r.push(c);
    }
    r.trim_matches(' ').to_string()
}

/// `InitSubmenus` — forward `WM_INITMENUPOPUP` to every submenu so
/// shell extensions populate their lazy submenus before the menu is
/// read. (The C++ `PumpUntilStable` that follows it never runs — its
/// loop condition `elapsed < 0` is false on entry — so it is not
/// ported.)
fn init_submenus(h: HMENU, depth: i32, all: &mut Vec<HMENU>) {
    let n = unsafe { GetMenuItemCount(h) };
    for i in 0..n {
        let sub = unsafe { GetSubMenu(h, i) };
        if sub.is_invalid() {
            continue;
        }
        let mut r = LRESULT(0);
        let _ = forward_menu_msg(
            WM_INITMENUPOPUP,
            WPARAM(sub.0 as usize),
            LPARAM(i as isize),
            &mut r,
        );
        all.push(sub);
        if depth < 4 {
            init_submenus(sub, depth + 1, all);
        }
    }
}

/// `ReadMenuItems` — read the items of one `HMENU` (recursing into
/// submenus to depth 4), skipping owner-draw items with no text
/// (counted in `no_text`) and empty/disabled-only submenus.
fn read_menu_items(sm: &ShellMenu, h: HMENU, depth: i32, no_text: &mut i32) -> Vec<MItem> {
    let mut out: Vec<MItem> = Vec::new();
    let n = unsafe { GetMenuItemCount(h) };
    for i in 0..n {
        let mut buf = [0u16; 512];
        let mut mi = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING,
            dwTypeData: PWSTR(buf.as_mut_ptr()),
            cch: 511,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(h, i as u32, BOOL(1), &mut mi) }.is_err() {
            continue;
        }
        if mi.fType.0 & MFT_SEPARATOR.0 != 0 {
            out.push(sep_item());
            continue;
        }
        let owner_draw = mi.fType.0 & MFT_OWNERDRAW.0 != 0;
        let mut it = MItem::default();
        it.label = if owner_draw {
            String::new()
        } else {
            clean_label(&buf)
        };
        it.disabled = mi.fState.0 & (MFS_DISABLED.0 | MFS_GRAYED.0) != 0;
        it.checked = mi.fState.0 & MFS_CHECKED.0 != 0;
        if !mi.hSubMenu.is_invalid() {
            it.src = mi.hSubMenu;
            if depth < 4 {
                it.sub = read_menu_items(sm, mi.hSubMenu, depth + 1, no_text);
            }
            let any_readable = it.sub.iter().any(|c| !c.sep);
            let any_enabled = it.sub.iter().any(|c| !c.sep && !c.disabled);
            let sub_count = unsafe { GetMenuItemCount(mi.hSubMenu) };
            let drop = if any_readable {
                !any_enabled
            } else {
                sub_count == 0
            };
            if drop {
                continue;
            }
        } else {
            it.cmd = mi.wID;
            it.verb = verb_of(sm, it.cmd);
        }
        if it.label.is_empty() {
            *no_text += 1;
            log_line(&format!(
                "  aviso: item sem texto (id={} verbo={} ownerdraw={})",
                it.cmd,
                it.verb,
                if owner_draw { 1 } else { 0 }
            ));
            continue;
        }
        out.push(it);
    }
    out
}

/// `ReadMenu` — initialise submenus, then read the top menu.
fn read_menu(sm: &ShellMenu, h: HMENU, depth: i32, no_text: &mut i32) -> Vec<MItem> {
    let t0 = std::time::Instant::now();
    let mut subs: Vec<HMENU> = Vec::new();
    init_submenus(h, depth, &mut subs);
    let out = read_menu_items(sm, h, depth, no_text);
    log_line(&format!(
        "  leitura do menu: {} ms ({} submenus)",
        t0.elapsed().as_millis(),
        subs.len()
    ));
    out
}

/// `CleanSeps` — drop leading/duplicate separators and trailing
/// separators/headers.
fn clean_seps(v: &mut Vec<MItem>) {
    let mut r: Vec<MItem> = Vec::new();
    for m in v.drain(..) {
        if m.sep && (r.is_empty() || r.last().map_or(false, |b| b.sep || b.header)) {
            continue;
        }
        r.push(m);
    }
    while matches!(r.last(), Some(b) if b.sep || b.header) {
        r.pop();
    }
    *v = r;
}

fn flatten_into(dst: &mut Vec<MItem>, src: &[MItem]) {
    for m in src {
        if !m.sub.is_empty() {
            dst.push(sep_item());
            dst.push(header_item(&m.label));
            flatten_into(dst, &m.sub);
            dst.push(sep_item());
        } else {
            dst.push(m.clone());
        }
    }
}

/// `Flatten` — submenus become a separator, a header line and their
/// flattened children.
fn flatten(src: &[MItem]) -> Vec<MItem> {
    let mut r = Vec::new();
    flatten_into(&mut r, src);
    clean_seps(&mut r);
    r
}

fn starts_with_ci(s: &str, p: &str) -> bool {
    s.to_lowercase().starts_with(&p.to_lowercase())
}

const G_OPEN: usize = 0;
const G_ORG: usize = 1;
const G_MORE: usize = 2;

/// `Classify` — which group an item belongs to and its rank inside
/// the group (same verb tables as the C++ version).
fn classify(m: &MItem) -> (usize, i32) {
    const OPEN: &[(&str, i32)] = &[
        ("open", 0),
        ("opennewwindow", 1),
        ("opennewtab", 1),
        ("opennewprocess", 1),
        ("explore", 2),
        ("runas", 3),
        ("openas", 4),
        ("edit", 5),
        ("print", 6),
        ("play", 7),
        ("preview", 8),
    ];
    const ORG: &[(&str, i32)] = &[
        ("cut", 0),
        ("copy", 1),
        ("paste", 2),
        ("pastelink", 3),
        ("copyaspath", 4),
        ("link", 5),
        ("rename", 6),
        ("delete", 8),
        ("properties", 9),
    ];
    for (v, r) in OPEN {
        if m.verb == *v {
            return (G_OPEN, *r);
        }
    }
    for (v, r) in ORG {
        if m.verb == *v {
            return (G_ORG, *r);
        }
    }
    if has_sub(m) {
        if starts_with_ci(&m.label, "Novo") || starts_with_ci(&m.label, "New") {
            return (G_OPEN, -1);
        }
        if starts_with_ci(&m.label, "Abrir com") || starts_with_ci(&m.label, "Open with") {
            return (G_OPEN, 4);
        }
        if starts_with_ci(&m.label, "Enviar para") || starts_with_ci(&m.label, "Send to") {
            return (G_ORG, 7);
        }
    }
    (G_MORE, 50)
}

/// `Organize` — group the raw items (open / organise / more),
/// flattening submenu contents, folding the overflow of "more"
/// into a "Mais ações" box, and appending the "Mostrar todas as
/// opções" classic item.
fn organize(raw: &[MItem]) -> Vec<MItem> {
    struct R {
        it: MItem,
        g: usize,
        rank: i32,
    }
    let mut rs: Vec<R> = Vec::new();
    for m in raw {
        if m.sep || m.header {
            continue;
        }
        let mut it = m.clone();
        if !it.sub.is_empty() {
            it.sub = flatten(&it.sub);
        }
        let (g, rank) = classify(&it);
        rs.push(R { it, g, rank });
    }
    // `sort_by` is stable, like the C++ `stable_sort`.
    rs.sort_by(|a, b| (a.g, a.rank).cmp(&(b.g, b.rank)));
    let mut groups: [Vec<MItem>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for r in rs {
        groups[r.g].push(r.it);
    }

    let mut more = std::mem::take(&mut groups[G_MORE]);
    if more.len() > 6 {
        let mut keep: Vec<MItem> = Vec::new();
        let mut rest: Vec<MItem> = Vec::new();
        for m in more {
            if has_sub(&m) && keep.len() < 4 {
                keep.push(m);
            } else if !m.sub.is_empty() {
                rest.push(sep_item());
                rest.push(header_item(&m.label));
                for c in m.sub {
                    rest.push(c);
                }
                rest.push(sep_item());
            } else {
                rest.push(m);
            }
        }
        clean_seps(&mut rest);
        let mut b = MItem::default();
        b.label = "Mais ações".to_string();
        b.sub = rest;
        keep.push(b);
        more = keep;
    }
    groups[G_MORE] = more;

    let mut classic = MItem::default();
    classic.label = "Mostrar todas as opções".to_string();
    classic.special = 1;
    groups[G_ORG].push(classic);

    let mut out: Vec<MItem> = Vec::new();
    for g in groups {
        if g.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(sep_item());
        }
        for m in g {
            out.push(m);
        }
    }
    out
}

/// `FullList` — the raw list with every submenu flattened.
fn full_list(raw: &[MItem]) -> Vec<MItem> {
    let mut out: Vec<MItem> = Vec::new();
    for m in raw {
        out.push(m.clone());
        if !m.sub.is_empty() {
            let last = out.len() - 1;
            out[last].sub = flatten(&m.sub);
        }
    }
    clean_seps(&mut out);
    out
}

/// `DumpTree` — write one item tree to the log.
fn dump_tree(v: &[MItem], d: usize) {
    let pad = " ".repeat(d * 2 + 2);
    for m in v {
        if m.sep {
            log_line(&format!("{}----", pad));
        } else if m.header {
            log_line(&format!("{}[{}]", pad, m.label));
        } else {
            log_line(&format!(
                "{}{}{}{}   {{verbo={} id={}}}",
                pad,
                m.label,
                if has_sub(m) { "  ›" } else { "" },
                if m.disabled { " (desativado)" } else { "" },
                m.verb,
                m.cmd
            ));
        }
        if !m.sub.is_empty() {
            dump_tree(&m.sub, d + 1);
        }
    }
}

/// `InvokeCmd` — invoke a command by id offset
/// (`MAKEINTRESOURCEA(cmd - ID_FIRST)`), with the click point and
/// the Ctrl/Shift state, exactly like the C++ version.
fn invoke_cmd(owner: HWND, sm: &ShellMenu, cmd: u32, pt: POINT, folder: &str) -> HRESULT {
    unsafe {
        let folder_w = crate::wide(folder);
        let off = cmd - ID_FIRST;
        let ici = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE
                | CMIC_MASK_PTINVOKE
                | if key_down(VK_CONTROL) {
                    CMIC_MASK_CONTROL_DOWN
                } else {
                    0
                }
                | if key_down(VK_SHIFT) {
                    CMIC_MASK_SHIFT_DOWN
                } else {
                    0
                },
            hwnd: owner,
            lpVerb: PCSTR(off as *const u8),
            lpParameters: PCSTR::null(),
            lpDirectory: PCSTR::null(),
            nShow: SW_SHOWNORMAL.0,
            dwHotKey: 0,
            hIcon: HANDLE::default(),
            lpTitle: PCSTR::null(),
            lpVerbW: PCWSTR(off as *const u16),
            lpParametersW: PCWSTR::null(),
            lpDirectoryW: PCWSTR(folder_w.as_ptr()),
            lpTitleW: PCWSTR::null(),
            ptInvoke: pt,
        };
        sm.cm
            .InvokeCommand(&ici as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)
            .map_or_else(|e| e.code(), |_| HRESULT(0))
    }
}

/// `ctxmenu::Warmup` — pre-load the background menu for `folder` and
/// the file menu for `file` (with submenu initialisation), and log
/// the elapsed time.
pub fn warmup(owner: HWND, folder: &str, file: &str) {
    let t0 = std::time::Instant::now();
    if let Ok(sm) = load_shell_menu(owner, folder, &[], CMF_NORMAL) {
        set_active(&sm);
        let mut subs = Vec::new();
        init_submenus(sm.hmenu, 0, &mut subs);
        clear_active();
    }
    if !file.is_empty() {
        if let Ok(sm) = load_shell_menu(
            owner,
            folder,
            &[file.to_string()],
            CMF_NORMAL | CMF_CANRENAME,
        ) {
            set_active(&sm);
            let mut subs = Vec::new();
            init_submenus(sm.hmenu, 0, &mut subs);
            clear_active();
        }
    }
    log_line(&format!(
        "menus pré-carregados em {} ms",
        t0.elapsed().as_millis()
    ));
}

/// `ctxmenu::IsOpen` — whether a menu is currently tracked.
pub fn is_open() -> bool {
    OPEN.load(Ordering::SeqCst)
}

/// `ctxmenu::Close` — cancel the tracked menu, if any
/// (`WM_CANCELMODE` to its owner).
pub fn close() {
    OPEN.store(false, Ordering::SeqCst);
    let raw = OPEN_OWNER.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(raw as *mut std::ffi::c_void),
                WM_CANCELMODE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// `ctxmenu::Show` — the Explorer context menu for `paths` in
/// `folder` (background menu when `paths` is empty).
///
/// The shell menu is loaded, read back and logged (raw + organised
/// trees, like the C++ version), then shown as a real native popup
/// with `TrackPopupMenu`. The chosen command is executed for real;
/// `rename` is reported back (`rename = true`, `hr = S_OK`) so the
/// caller can do its inline rename, exactly like the C++ version.
/// Returns `chosen = false` when the menu is dismissed or the shell
/// menu cannot be loaded (`hr` then carries the failure).
pub fn show(
    owner: HWND,
    screen_pt: POINT,
    folder: &str,
    paths: &[String],
    full: bool,
) -> ShowResult {
    let mut res = ShowResult {
        chosen: false,
        rename: false,
        verb: String::new(),
        hr: HRESULT(0),
        extra: 0,
    };
    let bg = paths.is_empty();
    let mut flags = CMF_NORMAL | if bg { 0 } else { CMF_CANRENAME };
    if full || key_down(VK_MENU) {
        flags |= CMF_EXTENDEDVERBS;
    }
    let t0 = std::time::Instant::now();
    let sm = match load_shell_menu(owner, folder, paths, flags) {
        Ok(sm) => sm,
        Err(e) => {
            log_line(&format!(
                "erro: IContextMenu 0x{:08X} para {}",
                e.code().0 as u32,
                if bg { folder } else { &paths[0] }
            ));
            res.hr = e.code();
            return res;
        }
    };
    log_line(&format!(
        "  QueryContextMenu: {} ms",
        t0.elapsed().as_millis()
    ));
    set_active(&sm);
    let mut no_text = 0;
    log_line(&format!(
        "--- menu de {} ({} itens){}{}",
        if bg { folder } else { &paths[0] },
        paths.len(),
        if bg { " (fundo)" } else { "" },
        if full { " (todas as opções)" } else { "" }
    ));
    let raw = read_menu(&sm, sm.hmenu, 0, &mut no_text);
    dump_tree(&raw, 0);
    // The organised view is logged for diagnosis; the native popup
    // below shows the real shell menu, which the shell itself orders.
    log_line("== organizado ==");
    dump_tree(&if full { full_list(&raw) } else { organize(&raw) }, 0);
    if !full {
        unsafe {
            if GetMenuItemCount(sm.hmenu) > 0 {
                let _ = AppendMenuW(sm.hmenu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            let label = crate::wide("Mostrar todas as opções");
            let _ = AppendMenuW(
                sm.hmenu,
                MF_STRING,
                ID_SHOW_ALL as usize,
                PCWSTR(label.as_ptr()),
            );
        }
    }
    OPEN.store(true, Ordering::SeqCst);
    OPEN_OWNER.store(owner.0 as usize, Ordering::SeqCst);
    let picked = unsafe {
        // `SetForegroundWindow` + a trailing `WM_NULL` is the
        // documented `TrackPopupMenu` pairing: without it the menu
        // can fail to dismiss on the first outside click.
        let _ = SetForegroundWindow(owner);
        let picked = TrackPopupMenu(
            sm.hmenu,
            TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON,
            screen_pt.x,
            screen_pt.y,
            0,
            owner,
            None,
        )
        .0;
        let _ = PostMessageW(owner, WM_NULL, WPARAM(0), LPARAM(0));
        picked
    };
    OPEN.store(false, Ordering::SeqCst);
    clear_active();
    OPEN_OWNER.store(0, Ordering::SeqCst);
    let cmd = picked as u32;
    if picked == 0 {
        return res;
    }
    if cmd == ID_SHOW_ALL {
        return show(owner, screen_pt, folder, paths, true);
    }
    if !(ID_FIRST..=ID_LAST).contains(&cmd) {
        return res;
    }
    res.chosen = true;
    res.verb = verb_of(&sm, cmd);
    if res.verb == "rename" && !bg {
        res.rename = true;
    } else {
        res.hr = invoke_cmd(owner, &sm, cmd, screen_pt, folder);
        log_line(&format!(
            "Executado: {} (id {}) → {} 0x{:08X}",
            if res.verb.is_empty() {
                "(sem verbo)"
            } else {
                &res.verb
            },
            cmd,
            if res.hr.is_ok() { "OK" } else { "erro" },
            res.hr.0 as u32
        ));
    }
    res
}

/// `ctxmenu::DumpToLog` — load the shell menu for `path` (background
/// menu when `background`) and write the raw and organised trees to
/// the log. Returns `false` when the shell menu cannot be loaded.
pub fn dump_to_log(owner: HWND, path: &str, background: bool) -> bool {
    let paths: Vec<String> = if background {
        Vec::new()
    } else {
        vec![path.to_string()]
    };
    let Ok(sm) = load_shell_menu(
        owner,
        path,
        &paths,
        CMF_NORMAL | if background { 0 } else { CMF_CANRENAME },
    ) else {
        return false;
    };
    set_active(&sm);
    let mut no_text = 0;
    log_line(&format!(
        "--- dump de {}{}",
        path,
        if background { " (fundo)" } else { "" }
    ));
    let raw = read_menu(&sm, sm.hmenu, 0, &mut no_text);
    log_line(&format!(
        "== original ({} no topo, {} sem texto) ==",
        raw.len(),
        no_text
    ));
    dump_tree(&raw, 0);
    log_line("== organizado ==");
    dump_tree(&organize(&raw), 0);
    clear_active();
    true
}

/// `ctxmenu::InvokeVerb` — invoke a named shell verb (e.g. `"open"`,
/// `"properties"`) on `paths` in `folder`. Returns the `HRESULT` of
/// the invocation (`E_FAIL` when the shell menu cannot be loaded).
pub fn invoke_verb(owner: HWND, folder: &str, paths: &[String], verb: &str) -> HRESULT {
    let Ok(sm) = load_shell_menu(owner, folder, paths, CMF_NORMAL | CMF_CANRENAME) else {
        return E_FAIL;
    };
    unsafe {
        let verb_a: Vec<u8> = verb.bytes().chain(std::iter::once(0)).collect();
        let verb_w = crate::wide(verb);
        let folder_w = crate::wide(folder);
        let ici = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE,
            hwnd: owner,
            lpVerb: PCSTR(verb_a.as_ptr()),
            lpParameters: PCSTR::null(),
            lpDirectory: PCSTR::null(),
            nShow: SW_SHOWNORMAL.0,
            dwHotKey: 0,
            hIcon: HANDLE::default(),
            lpTitle: PCSTR::null(),
            lpVerbW: PCWSTR(verb_w.as_ptr()),
            lpParametersW: PCWSTR::null(),
            lpDirectoryW: PCWSTR(folder_w.as_ptr()),
            lpTitleW: PCWSTR::null(),
            ptInvoke: POINT::default(),
        };
        let hr = sm
            .cm
            .InvokeCommand(&ici as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)
            .map_or_else(|e| e.code(), |_| HRESULT(0));
        log_line(&format!(
            "Executado (atalho): {} → 0x{:08X}",
            verb,
            hr.0 as u32
        ));
        hr
    }
}
