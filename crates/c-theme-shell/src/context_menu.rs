//! Port of `src/menu/context_menu.cpp` / `context_menu.h` (`ctxmenu`
//! namespace).
//!
//! The C++ file is shared by the shell and the finder; per the task it
//! lives here in `c-theme-shell` and is re-exported by `c-theme-finder`.
//!
//! The custom glass menu window is Direct2D and stubbed; `ShowItems`
//! is implemented with a real native Win32 popup menu (same items,
//! same result), and `Show` / `GetUIObject` / `InvokeVerb` use the real
//! shell `IContextMenu` machinery.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    IContextMenu, IShellFolder, SHBindToObject, SHCreateDefaultContextMenu, SHParseDisplayName,
    CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, DEFCONTEXTMENU, ILFindChild, CMF_NORMAL, GCS_VERBW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuStringW, TrackPopupMenuEx,
    HICON, HMENU, MF_BYPOSITION, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
};

/// `CMIC_MASK_UNICODE` (0x00004000) — the Win32 flag for Unicode verbs in
/// `CMINVOKECOMMANDINFOEX::fMask`. windows 0.58 no longer exports the
/// `CMIC_MASK_*` constants, so it is defined here from the Win32 value.
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;
use windows::core::{GUID, PCSTR, PCWSTR, PSTR};

/// `ctxmenu::Options` — init options.
#[derive(Clone, Copy, Default)]
pub struct Options {
    pub demo: bool,
    pub fade_ms: i32,
}

/// `ctxmenu::Glass` — the glass style for the custom menu window.
#[derive(Clone, Copy)]
pub struct Glass {
    pub liquid: bool,
    pub golden: bool,
    pub leopard: bool,
    pub alpha: Option<fn(f32) -> f32>,
}

impl Default for Glass {
    fn default() -> Self {
        Self { liquid: false, golden: false, leopard: false, alpha: None }
    }
}

/// `ctxmenu::Dot` — a tag dot on a menu item.
#[derive(Clone, Copy, Debug, Default)]
pub struct Dot {
    pub id: i32,
    pub rgb: u32,
    pub on: bool,
}

/// `ctxmenu::Item` — one menu item.
#[derive(Clone, Debug, Default)]
pub struct Item {
    pub label: String,
    pub id: i32,
    pub checked: bool,
    pub disabled: bool,
    pub separator: bool,
    pub shortcut: String,
    pub sub: Vec<Item>,
    pub icon: char,
    pub dots: Vec<Dot>,
    pub swatch: u32,
    pub img_px: Vec<u8>,
    pub img: u32,
}

pub const SWATCH_AUTO: u32 = 0xFE000000;

/// `ctxmenu::Result` — the outcome of `Show`.
#[derive(Clone, Debug, Default)]
pub struct Result {
    pub chosen: bool,
    pub rename: bool,
    pub verb: String,
    pub hr: i32,
    pub extra: i32,
}

static OPEN: AtomicBool = AtomicBool::new(false);
static PLAIN_NEXT: AtomicBool = AtomicBool::new(false);
static ABOVE_NEXT: AtomicBool = AtomicBool::new(false);
static EXTRA: OnceLock<Mutex<Vec<Item>>> = OnceLock::new();
static GLASS: OnceLock<Mutex<Glass>> = OnceLock::new();

fn extra() -> &'static Mutex<Vec<Item>> {
    EXTRA.get_or_init(|| Mutex::new(Vec::new()))
}

fn glass() -> &'static Mutex<Glass> {
    GLASS.get_or_init(|| Mutex::new(Glass::default()))
}

/// `ctxmenu::Init(inst, opt)` — initialise the menu module.
pub fn init(_inst: windows::Win32::Foundation::HINSTANCE, _opt: Options) {
    log_line("menu: inicializado");
}

/// `ctxmenu::ForwardOwnerMsg(msg, wp, lp, res)` — forward a message from
/// the owner window to the menu. With native popup menus there is
/// nothing to forward; returns `false`.
pub fn forward_owner_msg(_m: u32, _w: WPARAM, _l: LPARAM, _res: &mut LRESULT) -> bool {
    false
}

/// `ctxmenu::Warmup(owner, folder, file)` — pre-load the shell menu for a
/// file (real: builds the `IContextMenu` and drops it).
pub fn warmup(_owner: HWND, folder: &str, file: &str) {
    let _ = context_menu_for(folder, &[file.to_string()]);
}

/// `ctxmenu::WarmupAsync(folder, file)` — `Warmup` on a worker thread.
pub fn warmup_async(folder: &str, file: &str) {
    let folder = folder.to_string();
    let file = file.to_string();
    std::thread::spawn(move || {
        let _ = context_menu_for(&folder, &[file]);
    });
}

/// `ctxmenu::SetGlass(g)` — set the glass style for the custom menu.
pub fn set_glass(g: Glass) {
    *glass().lock().unwrap() = g;
}

/// `ctxmenu::AutoIcon(label)` — the Segoe Fluent Icons glyph for a label.
pub fn auto_icon(label: &str) -> char {
    let s = label.to_lowercase();
    let has = |k: &str| s.contains(k);
    let starts = |k: &str| s.starts_with(k);
    let g = |c: u32| char::from_u32(c).unwrap_or('\0');
    if has("nova aba") || has("new tab") { return g(0xE8A7); }
    if has("nova janela") || has("new window") { return g(0xE78B); }
    if has("todas as janelas") || has("all windows") || has("mission control") { return g(0xE7C4); }
    if has("iniciar sessão") || has("login") || has("startup") { return g(0xE7E8); }
    if has("nova pasta") || has("new folder") { return g(0xE8F4); }
    if starts("abrir com") || starts("open with") { return g(0xE7AC); }
    if has("mostrar no finder") || has("mostrar na pasta") || has("abrir local") || has("show in") { return g(0xE838); }
    if starts("abrir") || starts("open") { return g(0xE8E5); }
    if has("lixo") || has("excluir") || has("apagar") || has("delete") || has("trash") { return g(0xE74D); }
    if has("remover do dock") || has("desafixar") { return g(0xE77A); }
    if has("manter no dock") || has("fixar") { return g(0xE718); }
    if starts("sobre este") || starts("about this") { return g(0xE7F8); }
    if has("app store") || has("microsoft store") { return g(0xE719); }
    if has("informaç") || has("propriedades") || has("properties") || starts("sobre") { return g(0xE946); }
    if has("renomear") || has("rename") { return g(0xE8AC); }
    if has("comprimir") || has("compactar") || has("compress") || has("zip") { return g(0xF012); }
    if has("duplicar") || has("duplicate") { return g(0xF413); }
    if has("atalho") || has("alias") || has("shortcut") { return g(0xE71B); }
    if has("visualização rápida") || has("quick look") { return g(0xE890); }
    if starts("recortar") || starts("cut") { return g(0xE8C6); }
    if starts("copiar") || starts("copy") { return g(0xE8C8); }
    if starts("colar") || starts("paste") { return g(0xE77F); }
    if has("compartilhar") || has("share") { return g(0xE72D); }
    if has("etiqueta") || has("tag") { return g(0xE8EC); }
    if has("ações rápidas") || has("mais ações") || has("quick actions") { return g(0xE945); }
    if has("ordenar") || has("sort") { return g(0xE8CB); }
    if has("terminal") || has("prompt") || has("powershell") { return g(0xE756); }
    if has("administrador") || has("admin") { return g(0xEA18); }
    if has("papel de parede") || has("wallpaper") || has("fundo da área") { return g(0xE91B); }
    if has("configurações de tela") || has("exibição") || has("display") { return g(0xE7F4); }
    if has("personalizar") || has("personalize") || has("aparência") { return g(0xE771); }
    if has("ajustes") || has("configura") || has("preferências") || has("settings") || has("opções") { return g(0xE713); }
    if starts("encerrar") || starts("sair") || starts("quit") || has("forçar") { return g(0xE7E8); }
    if starts("fechar") || starts("close") { return g(0xE8BB); }
    if starts("ocultar") || starts("hide") { return g(0xED1A); }
    if starts("minimizar") || starts("minimize") { return g(0xE921); }
    if has("atualizar") || has("recarregar") || has("refresh") || has("reload") { return g(0xE72C); }
    if starts("desfazer") || starts("undo") { return g(0xE7A7); }
    if starts("refazer") || starts("redo") { return g(0xE7A6); }
    if has("selecionar tudo") || has("select all") { return g(0xE8B3); }
    if has("buscar") || has("procurar") || has("pesquisar") || has("search") || has("find") { return g(0xE721); }
    if has("imprimir") || has("print") { return g(0xE749); }
    if starts("salvar") || starts("save") { return g(0xE74E); }
    if starts("editar") || starts("edit") { return g(0xE70F); }
    if starts("executar") || starts("run") { return g(0xE768); }
    if starts("enviar para") || starts("send to") { return g(0xE724); }
    if starts("novo") || starts("nova") || starts("new") { return g(0xE710); }
    if has("todas as opções") || has("show more") { return g(0xE712); }
    if has("pin to") || has("fixar") { return g(0xE718); }
    if has("unpin") { return g(0xE77A); }
    if has("give access") || has("conceder acesso") || has("acesso") { return g(0xE72D); }
    if has("previous versions") || has("versões anteriores") { return g(0xE81C); }
    if has("7-zip") || has("winrar") || has("extract") || has("extrair") { return g(0xF012); }
    if has("git") || has("visual studio") || has("code") { return g(0xE943); }
    if has("vlc") || has("reprodu") || has("play") || has("media") { return g(0xE768); }
    '\0'
}

/// `ctxmenu::PlainNext()` — the next menu shows without glass.
pub fn plain_next() {
    PLAIN_NEXT.store(true, Ordering::Relaxed);
}

/// `ctxmenu::AboveNext()` — the next menu shows above the point.
pub fn above_next() {
    ABOVE_NEXT.store(true, Ordering::Relaxed);
}

/// `ctxmenu::IsOpen()` — whether a menu is currently open.
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// `ctxmenu::Close()` — close the open menu.
pub fn close() {
    OPEN.store(false, Ordering::Relaxed);
}

/// `ctxmenu::ExtraNext(items)` — extra items for the next `Show`.
pub fn extra_next(items: Vec<Item>) {
    *extra().lock().unwrap() = items;
}

fn parse_pidl(path: &str) -> Option<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> {
    unsafe {
        let mut pidl: *mut windows::Win32::UI::Shell::Common::ITEMIDLIST = std::ptr::null_mut();
        let hr = SHParseDisplayName(PCWSTR::from_raw(wide(path).as_ptr()), None, &mut pidl, 0, None);
        if hr.is_ok() && !pidl.is_null() {
            Some(pidl)
        } else {
            None
        }
    }
}

fn context_menu_for(folder: &str, paths: &[String]) -> windows::core::Result<IContextMenu> {
    unsafe {
        let folder_pidl = parse_pidl(folder).ok_or(windows::core::Error::from_win32())?;
        let psf: IShellFolder = SHBindToObject(None::<&IShellFolder>, folder_pidl, None::<&windows::Win32::System::Com::IBindCtx>)?;
        let mut rel: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> = Vec::new();
        let mut full: Vec<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> = Vec::new();
        for p in paths {
            if let Some(fp) = parse_pidl(p) {
                let child = ILFindChild(folder_pidl, fp);
                if !child.is_null() {
                    rel.push(child);
                }
                full.push(fp);
            }
        }
        let dc = DEFCONTEXTMENU {
            hwnd: HWND::default(),
            pcmcb: std::mem::ManuallyDrop::new(None),
            pidlFolder: folder_pidl,
            psf: std::mem::ManuallyDrop::new(Some(psf)),
            cidl: rel.len() as u32,
            apidl: rel.as_ptr() as *mut *mut windows::Win32::UI::Shell::Common::ITEMIDLIST,
            punkAssociationInfo: std::mem::ManuallyDrop::new(None),
            cKeys: 0,
            aKeys: std::ptr::null(),
        };
        let cm: windows::core::Result<IContextMenu> = SHCreateDefaultContextMenu(&dc);
        for p in full {
            CoTaskMemFree(Some(p as *const std::ffi::c_void));
        }
        CoTaskMemFree(Some(folder_pidl as *const std::ffi::c_void));
        cm
    }
}

/// `ctxmenu::Show(owner, pt, folder, paths, full)` — the shell context
/// menu for `paths` (real `IContextMenu`).
pub fn show(owner: HWND, pt: POINT, folder: &str, paths: &[String], _full: bool) -> Result {
    let mut out = Result::default();
    let Ok(cm) = context_menu_for(folder, paths) else {
        out.hr = -1;
        return out;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            out.hr = -1;
            return out;
        };
        let hr = cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL);
        if hr.is_err() {
            let _ = DestroyMenu(menu);
            out.hr = hr.map_or_else(|e| e.code().0, |_| 0);
            return out;
        }
        OPEN.store(true, Ordering::Relaxed);
        let id = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_NONOTIFY).0, pt.x, pt.y, owner, None).0;
        OPEN.store(false, Ordering::Relaxed);
        let _ = DestroyMenu(menu);
        if id == 0 {
            return out;
        }
        out.chosen = true;
        // Resolve the verb name for rename detection.
        let mut buf = vec![0u8; 512];
        let mut preserved = 0u32;
        if cm.GetCommandString((id - 1) as usize, GCS_VERBW, Some(&preserved as *const u32), PSTR(buf.as_mut_ptr()), 256).is_ok() {
            let units: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            out.verb = from_wide(&units);
            out.rename = out.verb.eq_ignore_ascii_case("rename");
        }
        let verb_w = wide(&out.verb);
        let mut cmd = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE,
            hwnd: owner,
            lpVerb: PCSTR::null(),
            lpParameters: PCSTR::null(),
            lpDirectory: PCSTR::null(),
            nShow: 1,
            dwHotKey: 0,
            hIcon: HANDLE::default(),
            lpTitle: PCSTR::null(),
            lpVerbW: PCWSTR::from_raw(verb_w.as_ptr()),
            lpParametersW: PCWSTR::null(),
            lpDirectoryW: PCWSTR::null(),
            lpTitleW: PCWSTR::null(),
            ptInvoke: pt,
        };
        if out.verb.is_empty() {
            // Fall back to invoking by command id.
            cmd.fMask = 0;
            cmd.lpVerb = PCSTR((id - 1) as *const u8);
            cmd.lpVerbW = PCWSTR::null();
        }
        let hr = cm.InvokeCommand(&cmd as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO);
        out.hr = hr.map_or_else(|e| e.code().0, |_| 0);
    }
    out
}

fn append_items(menu: HMENU, items: &[Item]) {
    for it in items {
        unsafe {
            if it.separator {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                continue;
            }
            if !it.sub.is_empty() {
                let Ok(sub) = CreatePopupMenu() else { continue };
                append_items(sub, &it.sub);
                let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR::from_raw(wide(&it.label).as_ptr()));
                continue;
            }
            let mut flags = MF_STRING;
            if it.checked {
                flags |= MF_CHECKED;
            }
            if it.disabled {
                flags |= MF_GRAYED | MF_DISABLED;
            }
            let _ = AppendMenuW(menu, flags, it.id as usize, PCWSTR::from_raw(wide(&it.label).as_ptr()));
        }
    }
}

/// `ctxmenu::ShowItems(owner, pt, items)` — a custom item menu (real
/// native popup menu; the glass rendering is Direct2D and stubbed).
pub fn show_items(owner: HWND, pt: POINT, items: &[Item]) -> i32 {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return 0;
    };
    append_items(menu, items);
    let above = ABOVE_NEXT.swap(false, Ordering::Relaxed);
    let _ = PLAIN_NEXT.swap(false, Ordering::Relaxed);
    let flags = TPM_RETURNCMD | TPM_NONOTIFY | if above { TPM_BOTTOMALIGN } else { windows::Win32::UI::WindowsAndMessaging::TRACK_POPUP_MENU_FLAGS(0) };
    OPEN.store(true, Ordering::Relaxed);
    let id = unsafe { TrackPopupMenuEx(menu, flags.0, pt.x, pt.y, owner, None) }.0;
    OPEN.store(false, Ordering::Relaxed);
    unsafe {
        let _ = DestroyMenu(menu);
    }
    id
}

/// `ctxmenu::GetUIObject(owner, paths, riid)` — the shell UI object for
/// `paths` (real COM).
pub fn get_ui_object(_owner: HWND, paths: &[String], riid: &GUID) -> windows::core::Result<*mut std::ffi::c_void> {
    unsafe {
        let Some(first) = paths.first() else {
            return Err(windows::core::Error::from_win32());
        };
        let folder = first.rfind('\\').map(|i| &first[..i]).unwrap_or(first);
        let folder_pidl = parse_pidl(folder).ok_or(windows::core::Error::from_win32())?;
        let psf: IShellFolder = SHBindToObject(None::<&IShellFolder>, folder_pidl, None::<&windows::Win32::System::Com::IBindCtx>)?;
        let mut rel: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> = Vec::new();
        let mut full: Vec<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> = Vec::new();
        for p in paths {
            if let Some(fp) = parse_pidl(p) {
                let child = ILFindChild(folder_pidl, fp);
                if !child.is_null() {
                    rel.push(child);
                }
                full.push(fp);
            }
        }
        // windows 0.58's `GetUIObjectOf` is generic over the interface type and
        // takes no runtime `riid`, so fetch `IUnknown` and `QueryInterface` for
        // the caller's `riid` — the same COM query the old call performed.
        let unk: windows::core::IUnknown = psf.GetUIObjectOf(HWND::default(), &rel, None)?;
        let mut out: *mut std::ffi::c_void = std::ptr::null_mut();
        let hr = unsafe { windows::core::Interface::query(&unk, riid, &mut out) };
        for p in full {
            CoTaskMemFree(Some(p as *const std::ffi::c_void));
        }
        CoTaskMemFree(Some(folder_pidl as *const std::ffi::c_void));
        if hr.is_ok() && !out.is_null() {
            Ok(out)
        } else {
            Err(windows::core::Error::from(hr))
        }
    }
}

/// `ctxmenu::InvokeVerb(owner, folder, paths, verb)` — invoke a shell
/// verb on `paths` (real COM).
pub fn invoke_verb(owner: HWND, folder: &str, paths: &[String], verb: &str) -> i32 {
    let Ok(cm) = context_menu_for(folder, paths) else {
        return -1;
    };
    unsafe {
        let verb_w = wide(verb);
        let cmd = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE,
            hwnd: owner,
            lpVerb: PCSTR::null(),
            lpParameters: PCSTR::null(),
            lpDirectory: PCSTR::null(),
            nShow: 1,
            dwHotKey: 0,
            hIcon: HANDLE::default(),
            lpTitle: PCSTR::null(),
            lpVerbW: PCWSTR::from_raw(verb_w.as_ptr()),
            lpParametersW: PCWSTR::null(),
            lpDirectoryW: PCWSTR::null(),
            lpTitleW: PCWSTR::null(),
            ptInvoke: POINT::default(),
        };
        cm.InvokeCommand(&cmd as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO).map_or_else(|e| e.code().0, |_| 0)
    }
}

/// `ctxmenu::DumpToLog(owner, path, background)` — log the shell menu for
/// `path` (real: enumerates the `IContextMenu` items).
pub fn dump_to_log(_owner: HWND, path: &str, _background: bool) -> bool {
    let folder = path.rfind('\\').map(|i| &path[..i]).unwrap_or(path);
    let Ok(cm) = context_menu_for(folder, &[path.to_string()]) else {
        return false;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return false;
        };
        if cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL).is_err() {
            let _ = DestroyMenu(menu);
            return false;
        }
        let count = GetMenuItemCount(menu);
        for i in 0..count {
            let mut buf = [0u16; 256];
            let n = GetMenuStringW(menu, i as u32, Some(&mut buf), MF_BYPOSITION);
            if n > 0 {
                log_line(&format!("menu: [{}] {}", i, from_wide(&buf[..n as usize])));
            }
        }
        let _ = DestroyMenu(menu);
    }
    true
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HANDLE as _UnusedHandle;
