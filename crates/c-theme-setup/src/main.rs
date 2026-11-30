#![windows_subsystem = "windows"]

//! C_Theme Setup — port of `src/setup/main.cpp`.
//!
//! Real Win32 window + Direct2D (`ID2D1HwndRenderTarget`) installer wizard:
//! sidebar with the install steps, traffic-light buttons, and the pages
//! Introdução → Tipo de Instalação → Apps → Instalação (progresso real) →
//! Resumo, plus the "já instalado" home page and the uninstall flow.
//! The work phase runs on a worker thread and really copies the package
//! trees (`bin`, `icones`, `sons`, `tools`) into `%LOCALAPPDATA%\C_Theme`,
//! writes `modo.txt`, installs session fonts and registers the uninstall
//! key (`HKCU\...\Uninstall\C_Theme`).
//!
//! Differences from the C++ original, documented:
//! - The window is `WS_POPUP` (the C++ used `WS_POPUP | WS_CAPTION |
//!   WS_SYSMENU | WS_MINIMIZEBOX` with a custom frame); dragging is done
//!   via `WM_NCHITTEST` returning `HTCAPTION` over the top bar, and the
//!   traffic lights close/minimize the window.
//! - The logo bitmap (`PaintLogo`) is replaced by a drawn placeholder
//!   glyph: the C++ loaded it from a package asset that is not part of
//!   this port.
//! - Skipped in the work phase (recorded in the install log
//!   `%LOCALAPPDATA%\C_Theme\setup.log`): Mac cursor registry swap,
//!   Start-menu shortcuts and the Explorer restart. Autostart and file
//!   associations ARE real now (see below).
//!
//! Autostart / associations (real, registry):
//! - Autostart writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//!   (`C_Theme` → `"<dest>\bin\C_ThemeShell.exe"`, or `C_Theme Title Bars`
//!   → `C_ThemeTitleBars.exe` in bars-only modes); the value is deleted
//!   when the box is off and on uninstall. Note: the C++ original used a
//!   Task Scheduler logon task instead; the Run key is the mechanism this
//!   port was asked to use and is what Windows itself documents for
//!   per-user autostart.
//! - File associations register the C++ ProgIDs `SequoiaMusic.Audio` /
//!   `SequoiaQuickTime.Video` under `HKCU\Software\Classes` (DefaultIcon,
//!   `shell\open\command`, `Applications\<exe>` + `SupportedTypes`,
//!   `OpenWithProgids` per extension, Capabilities +
//!   `RegisteredApplications`), exactly like the C++ `AssocRegister`;
//!   uninstall undoes all of it (`AssocUndo`).

use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Direct2D::{
            D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1SolidColorBrush,
            D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
            D2D1_FEATURE_LEVEL_DEFAULT, D2D1_HWND_RENDER_TARGET_PROPERTIES,
            D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
            D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
        },
        Graphics::Direct2D::Common::{
            D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F,
            D2D1_PIXEL_FORMAT,
        },
        Graphics::DirectWrite::{
            DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_WEIGHT,
            DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_WORD_WRAPPING_WRAP,
        },
        Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Graphics::Gdi::{AddFontResourceExW, BeginPaint, EndPaint, InvalidateRect, ScreenToClient, FR_PRIVATE, PAINTSTRUCT},
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        System::LibraryLoader::GetModuleHandleW,
        System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
            RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD,
            REG_NONE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
            RegGetValueW,
        },
        UI::Input::KeyboardAndMouse::VK_ESCAPE,
        UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST},
        UI::WindowsAndMessaging::*,
    },
};

const W: f32 = 800.0;
const H: f32 = 560.0;
const TB: f32 = 40.0;
const SIDE: f32 = 230.0;
const BOTTOM: f32 = 64.0;
const CLASS_NAME: PCWSTR = w!("CThemeSetup");
const WINDOW_TITLE: PCWSTR = w!("Instalar o C_Theme");

// -- helpers (same Direct2D scaffold as the other app ports) ---------------

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

fn c_hex(hex: u32) -> D2D1_COLOR_F {
    rgb(((hex >> 16) & 0xff) as u8, ((hex >> 8) & 0xff) as u8, (hex & 0xff) as u8)
}

fn c_hex_a(hex: u32, a: f32) -> D2D1_COLOR_F {
    rgba(((hex >> 16) & 0xff) as u8, ((hex >> 8) & 0xff) as u8, (hex & 0xff) as u8, a)
}

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn dark_mode() -> bool {
    unsafe {
        let mut data: u32 = 1;
        let mut len = std::mem::size_of::<u32>() as u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut len),
        );
        r.0 == 0 && data == 0
    }
}

fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}

fn text_format(
    dw: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let f = unsafe {
        dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!(""),
        )
    }
    .ok()?;
    unsafe {
        let _ = f.SetTextAlignment(align);
        let _ = f.SetParagraphAlignment(valign);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    }
    Some(f)
}

fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    dw: &IDWriteFactory,
    s: &str,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
    r: D2D_RECT_F,
    color: &D2D1_COLOR_F,
) {
    let Some(fmt) = text_format(dw, size, weight, align, valign) else { return };
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, &r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}

/// Rough wrapped-text height, like `TextH()` in the C++.
fn text_h(s: &str, width: f32, size: f32) -> f32 {
    let per_line = (width / (size * 0.5)).max(1.0) as usize;
    let mut lines = 0usize;
    for para in s.split('\n') {
        lines += (para.chars().count().max(1) + per_line - 1) / per_line;
    }
    lines as f32 * size * 1.35
}

fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        unsafe { rt.FillRectangle(r, &br) };
    }
}

fn fill_round(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
        unsafe { rt.FillRoundedRectangle(&rr, &br) };
    }
}

fn stroke_round(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
        unsafe { rt.DrawRoundedRectangle(&rr, &br, w, None) };
    }
}

fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    if let Some(br) = brush(rt, color) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
        unsafe { rt.FillEllipse(&e, &br) };
    }
}

fn draw_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
        unsafe { rt.DrawEllipse(&e, &br, w, None) };
    }
}

fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    if let Some(br) = brush(rt, color) {
        unsafe {
            rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
        }
    }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left).max(1) as f32, (rc.bottom - rc.top).max(1) as f32)
}

// -- model ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Intro,
    Home,
    Type,
    Apps,
    Work,
    Done,
    Uninst,
    Error,
}

#[derive(Clone, Copy, PartialEq)]
enum Flow {
    Install,
    Update,
    Modify,
    Uninstall,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Full,
    Apps,
    Bars,
    AppsBars,
}

impl Mode {
    fn id(self) -> &'static str {
        match self {
            Mode::Full => "completo",
            Mode::Apps => "apps",
            Mode::Bars => "barras",
            Mode::AppsBars => "apps-barras",
        }
    }
}

#[derive(Clone)]
struct Choices {
    mode: Mode,
    autostart: bool,
    cursor: bool,
    fonts: bool,
    assoc: bool,
    launch: bool,
    del_settings: bool,
    clean_cache: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self { mode: Mode::Full, autostart: true, cursor: true, fonts: true, assoc: false, launch: true, del_settings: false, clean_cache: false }
    }
}

#[derive(Clone)]
struct AppInfo {
    exe: &'static str,
    name: &'static str,
    on: bool,
}

const APPS: &[(&str, &str)] = &[
    ("C_ThemeFinder", "Finder"),
    ("C_ThemeSettings", "System Settings"),
    ("C_ThemeActivityMonitor", "Activity Monitor"),
    ("C_ThemeTerminal", "Terminal"),
    ("C_ThemeCalculator", "Calculator"),
    ("C_ThemeNotes", "Notes"),
    ("C_ThemeScreenshot", "Screenshot"),
    ("C_ThemePreview", "Preview"),
    ("C_ThemeReminders", "Reminders"),
    ("C_ThemeCalendar", "Calendar"),
    ("C_ThemeTextEdit", "TextEdit"),
    ("C_ThemeClock", "Clock"),
    ("C_ThemeWeather", "Weather"),
    ("C_ThemeContacts", "Contacts"),
    ("C_ThemePhotos", "Photos"),
    ("C_ThemeTimeMachine", "Time Machine"),
    ("C_ThemeMusic", "Music"),
    ("C_ThemeQuickTime", "QuickTime Player"),
    ("C_ThemeForceQuit", "Force Quit Applications"),
];

#[derive(Clone, Copy)]
struct Hit {
    id: i32,
    r: D2D_RECT_F,
}

const B_CLOSE: i32 = 1;
const B_MIN: i32 = 2;
const B_NEXT: i32 = 3;
const B_BACK: i32 = 4;
const B_HOME0: i32 = 10;
const B_MODE0: i32 = 20;
const B_CHK0: i32 = 30;
const B_APP0: i32 = 100;
const B_ALL: i32 = 200;
const B_NONE: i32 = 201;

struct WorkState {
    progress: f32,
    status: String,
    error: String,
    done: bool,
    ok: bool,
    log: Vec<String>,
}

struct Job {
    src: PathBuf,
    dest: PathBuf,
    ch: Choices,
    apps: Vec<AppInfo>,
    update: bool,
    uninstall: bool,
}

struct State {
    factory: Option<ID2D1Factory>,
    dw: Option<IDWriteFactory>,
    rt: Option<ID2D1HwndRenderTarget>,
    page: Page,
    flow: Flow,
    installed: bool,
    from_pkg: bool,
    pkg_ver: String,
    inst_ver: String,
    src: PathBuf,
    dest: PathBuf,
    ch: Choices,
    home_sel: i32,
    apps: Vec<AppInfo>,
    hits: Vec<Hit>,
    hover: i32,
    busy: bool,
    work: Option<Arc<Mutex<WorkState>>>,
    error: String,
    // Main window handle as a raw value (`HWND` is not `Send`).
    hwnd_raw: isize,
}

impl State {
    fn new() -> Self {
        Self {
            factory: None,
            dw: None,
            rt: None,
            page: Page::Intro,
            flow: Flow::Install,
            installed: false,
            from_pkg: false,
            pkg_ver: String::new(),
            inst_ver: String::new(),
            src: PathBuf::new(),
            dest: PathBuf::new(),
            ch: Choices { assoc: assoc_installed(), ..Choices::default() },
            home_sel: 1,
            apps: APPS.iter().map(|(e, n)| AppInfo { exe: e, name: n, on: true }).collect(),
            hits: Vec::new(),
            hover: 0,
            busy: false,
            work: None,
            error: String::new(),
            hwnd_raw: 0,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

// `ID2D1*` COM objects are not `Send`/`Sync`, but every access happens on
// the single UI thread (window proc + `main`).
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}

fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()
}

fn read_lines(p: &PathBuf) -> Vec<String> {
    std::fs::read_to_string(p).unwrap_or_default().lines().map(|s| s.to_string()).collect()
}

fn version_of(dir: &PathBuf) -> String {
    read_lines(&dir.join("bin").join("versao.txt")).into_iter().find(|l| !l.trim().is_empty()).unwrap_or_default()
}

// -- registry helpers -------------------------------------------------------

fn reg_set_str(key: HKEY, sub: &str, name: Option<&str>, value: &str) -> bool {
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    let mut hkey = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            key,
            PCWSTR(sub_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if r.0 != 0 {
        return false;
    }
    let name_w: Vec<u16> = name.map(|n| n.encode_utf16().chain([0]).collect()).unwrap_or_default();
    let val_w: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(val_w.as_ptr() as *const u8, val_w.len() * 2) };
    let ok = unsafe {
        RegSetValueExW(
            hkey,
            if name.is_some() { PCWSTR(name_w.as_ptr()) } else { PCWSTR::null() },
            0,
            REG_SZ,
            Some(bytes),
        )
    }
    .0 == 0;
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok
}

fn reg_del_value(key: HKEY, sub: &str, name: &str) {
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(key, PCWSTR(sub_w.as_ptr()), 0, KEY_WRITE, &mut hkey).0 == 0 {
            let name_w: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_set_none(key: HKEY, sub: &str, name: &str) {
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(key, PCWSTR(sub_w.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None).0 == 0 {
            let name_w: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let _ = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_NONE, None);
            let _ = RegCloseKey(hkey);
        }
    }
}

fn reg_key_exists(key: HKEY, sub: &str) -> bool {
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(key, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).0 == 0 {
            let _ = RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

fn reg_get_str(key: HKEY, sub: &str, name: Option<&str>) -> String {
    let mut buf = [0u16; 2048];
    let mut n = (buf.len() * 2) as u32;
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    let name_w: Vec<u16> = name.map(|s| s.encode_utf16().chain([0]).collect()).unwrap_or_default();
    let r = unsafe {
        RegGetValueW(
            key,
            PCWSTR(sub_w.as_ptr()),
            if name.is_some() { PCWSTR(name_w.as_ptr()) } else { PCWSTR::null() },
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            Some(&mut n),
        )
    };
    if r.0 != 0 {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

// -- autostart (Run key) + file associations ("Abrir com") ------------------
// Port of the C++ `TaskLogon`/`TaskDelete` intent and `AssocRegister`/
// `AssocUndo` (`src/setup/main.cpp`): autostart via the per-user Run key
// (see the module docs for why the Run key replaces the C++ Task
// Scheduler task here), associations via `HKCU\Software\Classes`.

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// `(value name, exe)` for the autostart entry of a mode: full installs
/// start the Shell, bars-only modes start the title-bars host, apps-only
/// installs have no autostart entry (like the C++).
fn autostart_target(mode: Mode) -> Option<(&'static str, &'static str)> {
    match mode {
        Mode::Full => Some(("C_Theme", "C_ThemeShell.exe")),
        Mode::Bars | Mode::AppsBars => Some(("C_Theme Title Bars", "C_ThemeTitleBars.exe")),
        Mode::Apps => None,
    }
}

/// `Autostart(enable)` — set or remove the Run-key entry for `mode`.
/// Returns `true` when the registry ended in the requested state.
fn autostart_set(dest: &PathBuf, mode: Mode, enable: bool) -> bool {
    match autostart_target(mode) {
        Some((name, exe)) => {
            if enable {
                let exe_path = dest.join("bin").join(exe);
                reg_set_str(HKEY_CURRENT_USER, RUN_KEY, Some(name), &format!("\"{}\"", exe_path.to_string_lossy()))
            } else {
                reg_del_value(HKEY_CURRENT_USER, RUN_KEY, name);
                true
            }
        }
        None => {
            // Apps-only mode: no autostart entry must remain.
            reg_del_value(HKEY_CURRENT_USER, RUN_KEY, "C_Theme");
            reg_del_value(HKEY_CURRENT_USER, RUN_KEY, "C_Theme Title Bars");
            true
        }
    }
}

fn autostart_remove_all() {
    reg_del_value(HKEY_CURRENT_USER, RUN_KEY, "C_Theme");
    reg_del_value(HKEY_CURRENT_USER, RUN_KEY, "C_Theme Title Bars");
}

struct Assoc {
    exe_name: &'static str,
    prog: &'static str,
    type_name: &'static str,
    app: &'static str,
    cap_key: &'static str,
    reg_name: &'static str,
    exts: &'static [&'static str],
}

/// The C++ `ASSOC` table (`src/setup/main.cpp`), verbatim.
const ASSOC: &[Assoc] = &[
    Assoc {
        exe_name: "C_ThemeMusic.exe",
        prog: "SequoiaMusic.Audio",
        type_name: "Audio File",
        app: "Music",
        cap_key: "Software\\SequoiaShell\\Musica\\Capabilities",
        reg_name: "C_Theme Music",
        exts: &[".mp3", ".m4a", ".flac", ".wav", ".aac", ".ogg", ".wma", ".aif", ".aiff", ".opus"],
    },
    Assoc {
        exe_name: "C_ThemeQuickTime.exe",
        prog: "SequoiaQuickTime.Video",
        type_name: "Movie",
        app: "QuickTime Player",
        cap_key: "Software\\SequoiaShell\\QuickTime\\Capabilities",
        reg_name: "C_Theme QuickTime Player",
        exts: &[".mp4", ".mov", ".m4v", ".mkv", ".avi", ".wmv", ".webm", ".mpg", ".mpeg", ".3gp"],
    },
];

/// `AssocRegister(a)` — the C++ function, verbatim in effect.
fn assoc_register(dest: &PathBuf, a: &Assoc) {
    let exe = dest.join("bin").join(a.exe_name);
    let exe_s = exe.to_string_lossy();
    let cmd = format!("\"{}\" \"%1\"", exe_s);
    let cls = "Software\\Classes\\";
    reg_set_str(HKEY_CURRENT_USER, &format!("{}{}", cls, a.prog), None, a.type_name);
    reg_set_str(HKEY_CURRENT_USER, &format!("{}{}", cls, a.prog), Some("FriendlyTypeName"), a.type_name);
    reg_set_str(HKEY_CURRENT_USER, &format!("{}{}\\DefaultIcon", cls, a.prog), None, &format!("\"{}\",0", exe_s));
    reg_set_str(HKEY_CURRENT_USER, &format!("{}{}\\shell\\open\\command", cls, a.prog), None, &cmd);
    let ap = format!("{}Applications\\{}", cls, a.exe_name);
    reg_set_str(HKEY_CURRENT_USER, &ap, Some("FriendlyAppName"), a.app);
    reg_set_str(HKEY_CURRENT_USER, &format!("{}\\shell\\open\\command", ap), None, &cmd);
    reg_set_str(HKEY_CURRENT_USER, a.cap_key, Some("ApplicationName"), a.app);
    reg_set_str(HKEY_CURRENT_USER, a.cap_key, Some("ApplicationDescription"), &format!("{} (C_Theme)", a.app));
    reg_set_str(HKEY_CURRENT_USER, a.cap_key, Some("ApplicationIcon"), &format!("\"{}\",0", exe_s));
    for e in a.exts {
        reg_set_none(HKEY_CURRENT_USER, &format!("{}{}\\OpenWithProgids", cls, e), a.prog);
        reg_set_str(HKEY_CURRENT_USER, &format!("{}\\SupportedTypes", ap), Some(e), "");
        reg_set_str(HKEY_CURRENT_USER, &format!("{}\\FileAssociations", a.cap_key), Some(e), a.prog);
    }
    for old in ["Música (Sequoia)", "QuickTime Player (Sequoia)"] {
        reg_del_value(HKEY_CURRENT_USER, "Software\\RegisteredApplications", old);
    }
    reg_set_str(HKEY_CURRENT_USER, "Software\\RegisteredApplications", Some(a.reg_name), a.cap_key);
}

/// `AssocUndo(a)` — the C++ function, verbatim in effect.
fn assoc_undo(a: &Assoc) {
    let cls = "Software\\Classes\\";
    for e in a.exts {
        reg_del_value(HKEY_CURRENT_USER, &format!("{}{}\\OpenWithProgids", cls, e), a.prog);
    }
    unsafe {
        let sub: Vec<u16> = format!("{}{}", cls, a.prog).encode_utf16().chain([0]).collect();
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()));
        let sub: Vec<u16> = format!("{}Applications\\{}", cls, a.exe_name).encode_utf16().chain([0]).collect();
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()));
    }
    reg_del_value(HKEY_CURRENT_USER, "Software\\RegisteredApplications", a.reg_name);
    for old in ["Música (Sequoia)", "QuickTime Player (Sequoia)"] {
        reg_del_value(HKEY_CURRENT_USER, "Software\\RegisteredApplications", old);
    }
    // `Parent(capKey)`: `Software\SequoiaShell\Musica` / `...\QuickTime`.
    if let Some(p) = a.cap_key.rfind('\\') {
        let sub: Vec<u16> = a.cap_key[..p].encode_utf16().chain([0]).collect();
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()));
        }
    }
}

/// Whether any association is currently registered (the C++ initial
/// checkbox state: `assoc = !RegOpenKeyExW(SequoiaMusic.Audio)` is
/// inverted there because the box means "add"; here `true` means the
/// ProgID key exists, i.e. the apps are already in "Open with").
fn assoc_installed() -> bool {
    reg_key_exists(HKEY_CURRENT_USER, "Software\\Classes\\SequoiaMusic.Audio")
}

/// Whether `a` was previously registered pointing at `dest` (the C++
/// update path re-registers only associations that already point here).
fn assoc_points_at(dest: &PathBuf, a: &Assoc) -> bool {
    let cmd = reg_get_str(
        HKEY_CURRENT_USER,
        &format!("Software\\Classes\\{}\\shell\\open\\command", a.prog),
        None,
    );
    let want = dest.join("bin").to_string_lossy().to_lowercase();
    !cmd.is_empty() && cmd.to_lowercase().contains(&want)
}
fn reg_set_dword(key: HKEY, sub: &str, name: &str, value: u32) -> bool {
    let sub_w: Vec<u16> = sub.encode_utf16().chain([0]).collect();
    let mut hkey = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(key, PCWSTR(sub_w.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None)
    };
    if r.0 != 0 {
        return false;
    }
    let name_w: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let ok = unsafe {
        RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_DWORD, Some(&value.to_ne_bytes()))
    }
    .0 == 0;
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    ok
}

// -- work thread ------------------------------------------------------------

fn collect_files(dir: &PathBuf, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn copy_tree(src: &PathBuf, dest: &PathBuf, work: &Arc<Mutex<WorkState>>, p0: f32, p1: f32) -> u32 {
    let mut files = Vec::new();
    collect_files(src, &mut files);
    let total: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok().map(|m| m.len())).sum();
    let mut done: u64 = 0;
    let mut fails = 0u32;
    for (i, f) in files.iter().enumerate() {
        let rel = f.strip_prefix(src).unwrap_or(f.as_path());
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if i % 8 == 0 {
            let mut w = work.lock().unwrap();
            w.status = format!("Copiando {}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        }
        match std::fs::copy(f, &target) {
            Ok(_) => {
                done += std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
            }
            Err(_) => fails += 1,
        }
        if total > 0 {
            work.lock().unwrap().progress = p0 + (p1 - p0) * (done as f32 / total as f32);
        }
    }
    fails
}

fn do_install(job: Job, work: Arc<Mutex<WorkState>>) {
    let mut fails = 0u32;
    let mut log: Vec<String> = Vec::new();
    {
        let mut w = work.lock().unwrap();
        w.progress = 0.02;
        w.status = "Preparando…".to_string();
    }
    let _ = std::fs::create_dir_all(&job.dest);
    log.push(format!("{} de {} (C_ThemeSetup)", if job.update { "atualizando" } else { "instalando" }, job.src.display()));
    // Copy the package trees.
    for d in ["bin", "icones", "sons", "tools"] {
        let s = job.src.join(d);
        if s.is_dir() {
            fails += copy_tree(&s, &job.dest.join(d), &work, 0.02, 0.72);
        }
    }
    let leopard = job.src.join("cursor-leopard").join("Leopard");
    if leopard.is_dir() {
        fails += copy_tree(&leopard, &job.dest.join("cursor").join("Leopard"), &work, 0.72, 0.74);
    }
    // Setup exe itself.
    let setup_src = job.src.join("C_ThemeSetup.exe");
    let setup_dst = job.dest.join("C_ThemeSetup.exe");
    if setup_src.exists() {
        if std::fs::copy(&setup_src, &setup_dst).is_err() {
            fails += 1;
        }
    } else if let Ok(self_exe) = std::env::current_exe() {
        if self_exe != setup_dst {
            let _ = std::fs::copy(&self_exe, &setup_dst);
        }
    }
    // In Apps modes, remove the apps the user did not pick.
    let apps_mode = job.ch.mode == Mode::Apps || job.ch.mode == Mode::AppsBars;
    if apps_mode {
        for a in &job.apps {
            if !a.on {
                let _ = std::fs::remove_file(job.dest.join("bin").join(format!("{}.exe", a.exe)));
            }
        }
    }
    // modo.txt
    {
        let mut t = format!("{}\r\n", job.ch.mode.id());
        if apps_mode {
            for a in &job.apps {
                if a.on {
                    t.push_str(a.exe);
                    t.push_str("\r\n");
                }
            }
        }
        if std::fs::write(job.dest.join("modo.txt"), t).is_err() {
            fails += 1;
        }
    }
    // Fonts (session install).
    if job.ch.fonts {
        let fonts_dir = job.src.join("fontes");
        if fonts_dir.is_dir() {
            work.lock().unwrap().status = "Instalando as fontes…".to_string();
            let dest_fonts = job.dest.join("fontes");
            let _ = std::fs::create_dir_all(&dest_fonts);
            if let Ok(rd) = std::fs::read_dir(&fonts_dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if ext == "ttf" || ext == "otf" {
                        let target = dest_fonts.join(e.file_name());
                        if std::fs::copy(&p, &target).is_ok() {
                            let w: Vec<u16> = target.as_os_str().encode_wide().chain([0]).collect();
                            unsafe {
                                let _ = AddFontResourceExW(PCWSTR(w.as_ptr()), FR_PRIVATE, None);
                            }
                        }
                    }
                }
            }
        }
    }
    work.lock().unwrap().progress = 0.86;
    // Uninstall registry key.
    let setup = job.dest.join("C_ThemeSetup.exe");
    let uninst = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\C_Theme";
    reg_set_str(HKEY_CURRENT_USER, uninst, Some("DisplayName"), "C_Theme");
    reg_set_str(HKEY_CURRENT_USER, uninst, Some("DisplayVersion"), &version_of(&job.dest));
    reg_set_str(HKEY_CURRENT_USER, uninst, Some("InstallLocation"), &job.dest.to_string_lossy());
    reg_set_str(
        HKEY_CURRENT_USER,
        uninst,
        Some("UninstallString"),
        &format!("\"{}\" --desinstalar", setup.to_string_lossy()),
    );
    let total_size: u64 = {
        let mut files = Vec::new();
        collect_files(&job.dest, &mut files);
        files.iter().filter_map(|f| std::fs::metadata(f).ok().map(|m| m.len())).sum()
    };
    reg_set_dword(HKEY_CURRENT_USER, uninst, "EstimatedSize", (total_size / 1024) as u32);
    // Autostart (Run key) + file associations — real registry writes.
    if job.update {
        // Update: re-register only the associations that already point
        // at this install (the C++ update path), leave autostart alone.
        for a in ASSOC {
            if assoc_points_at(&job.dest, a) {
                assoc_register(&job.dest, a);
                log.push(format!("associação atualizada: {} (Abrir com)", a.app));
            }
        }
    } else {
        let full = job.ch.mode == Mode::Full;
        let apps = job.ch.mode == Mode::Apps || job.ch.mode == Mode::AppsBars;
        if autostart_set(&job.dest, job.ch.mode, job.ch.autostart) {
            log.push(if job.ch.autostart {
                "início automático: chave Run registada".to_string()
            } else {
                "início automático: chave Run removida".to_string()
            });
        } else {
            log.push("início automático: FALHOU a escrita da chave Run".to_string());
            fails += 1;
        }
        if job.ch.assoc {
            for a in ASSOC {
                let want = full
                    || (apps && job.apps.iter().any(|x| x.on && format!("{}.exe", x.exe) == a.exe_name));
                if want && job.dest.join("bin").join(a.exe_name).exists() {
                    assoc_register(&job.dest, a);
                    log.push(format!("associação registada: {} (Abrir com)", a.app));
                }
            }
            unsafe {
                SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
            }
        }
    }
    log.push("não portado nesta passagem: cursor do Mac, atalhos do Menu Iniciar, reinício do Explorer".to_string());
    let _ = std::fs::write(job.dest.join("setup.log"), log.join("\n"));
    let mut w = work.lock().unwrap();
    w.progress = 1.0;
    w.status = "Pronto.".to_string();
    w.ok = fails == 0;
    if fails > 0 {
        w.error = format!("{} arquivo(s) não puderam ser copiados.", fails);
    }
    w.done = true;
}

fn do_uninstall(job: Job, work: Arc<Mutex<WorkState>>) {
    work.lock().unwrap().progress = 0.03;
    work.lock().unwrap().status = "Removendo o início automático e os atalhos…".to_string();
    let self_exe = std::env::current_exe().unwrap_or_default();
    let self_in_dest = self_exe.starts_with(&job.dest);
    // Remove the installed trees (never the directory the running exe is in).
    for d in ["bin", "icones", "sons", "tools", "cursor", "fontes"] {
        work.lock().unwrap().progress = 0.25;
        if d == "bin" && self_in_dest {
            continue;
        }
        let _ = std::fs::remove_dir_all(job.dest.join(d));
    }
    work.lock().unwrap().progress = 0.5;
    let _ = std::fs::remove_file(job.dest.join("modo.txt"));
    let _ = std::fs::remove_file(job.dest.join("C_ThemeSetup.exe"));
    let _ = std::fs::remove_file(job.dest.join("setup.log"));
    if job.ch.del_settings {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            let shell = appdata.join("Shell");
            for f in ["ajustes.txt", "relogio.txt", "modo.txt", "barras-titulo.log"] {
                let _ = std::fs::remove_file(shell.join(f));
            }
        }
    }
    if job.ch.clean_cache {
        let cache = local_app_data().join("IconCache.db");
        let _ = std::fs::remove_file(cache);
    }
    work.lock().unwrap().progress = 0.7;
    unsafe {
        let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\C_Theme".encode_utf16().chain([0]).collect();
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()));
    }
    // Undo autostart + associations (the C++ uninstall removes the
    // scheduled task and calls `AssocUndo` for both ProgIDs).
    autostart_remove_all();
    for a in ASSOC {
        assoc_undo(a);
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    let mut w = work.lock().unwrap();
    w.progress = 1.0;
    w.status = "Pronto.".to_string();
    w.ok = true;
    w.done = true;
}

fn start_work(uninstall: bool) {
    let mut st = state().lock().unwrap();
    if st.busy {
        return;
    }
    let job = Job {
        src: st.src.clone(),
        dest: st.dest.clone(),
        ch: st.ch.clone(),
        apps: st.apps.clone(),
        update: st.flow == Flow::Update,
        uninstall,
    };
    let work = Arc::new(Mutex::new(WorkState {
        progress: 0.0,
        status: "Preparando…".to_string(),
        error: String::new(),
        done: false,
        ok: false,
        log: Vec::new(),
    }));
    st.work = Some(work.clone());
    st.busy = true;
    st.page = Page::Work;
    drop(st);
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if uninstall {
            do_uninstall(job, work);
        } else {
            do_install(job, work);
        }
    });
}

// -- painting ---------------------------------------------------------------

fn ensure_rt(hwnd: HWND, st: &mut State) {
    if st.factory.is_none() {
        st.factory = unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok();
        st.dw = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }.ok();
    }
    if st.rt.is_some() {
        return;
    }
    let (Some(factory), Some(_)) = (st.factory.clone(), st.dw.clone()) else { return };
    let (cw, ch) = client_size(hwnd);
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: 96.0,
        dpiY: 96.0,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
        hwnd,
        pixelSize: D2D_SIZE_U { width: cw as u32, height: ch as u32 },
        presentOptions: D2D1_PRESENT_OPTIONS_NONE,
    };
    if let Ok(rt) = unsafe { factory.CreateHwndRenderTarget(&props, &hprops) } {
        st.rt = Some(rt);
    }
}

struct Ctx<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    dw: &'a IDWriteFactory,
    dark: bool,
    fg: D2D1_COLOR_F,
    fg2: D2D1_COLOR_F,
}

impl<'a> Ctx<'a> {
    fn accent(&self) -> D2D1_COLOR_F {
        rgb(10, 132, 255)
    }
    fn text(&self, s: &str, r: D2D_RECT_F, size: f32, col: D2D1_COLOR_F, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT, vcenter: bool) {
        draw_text(
            self.rt,
            self.dw,
            s,
            size,
            weight,
            align,
            if vcenter { DWRITE_PARAGRAPH_ALIGNMENT_CENTER } else { DWRITE_PARAGRAPH_ALIGNMENT_NEAR },
            r,
            &col,
        );
    }
    fn fill(&self, r: D2D_RECT_F, rad: f32, col: D2D1_COLOR_F) {
        fill_round(self.rt, &r, rad, &col);
    }
    fn check(&self, x: f32, y: f32, s: f32, col: D2D1_COLOR_F, w: f32) {
        draw_line(self.rt, x - s / 2.0, y, x, y + s / 2.0, &col, w);
        draw_line(self.rt, x, y + s / 2.0, x + s / 2.0, y - s / 2.0, &col, w);
    }
    fn button(&self, hits: &mut Vec<Hit>, hover: i32, r: D2D_RECT_F, label: &str, id: i32, primary: bool, enabled: bool) {
        let hov = hover == id;
        if primary {
            self.fill(r, 6.0, self.accent());
            self.text(label, r, 13.0, rgb(255, 255, 255), DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, true);
        } else {
            let bg = if self.dark {
                c_hex_a(0xFFFFFF, if hov { 0.17 } else { 0.12 })
            } else if hov {
                c_hex(0xE6E6EA)
            } else {
                rgb(255, 255, 255)
            };
            self.fill(r, 6.0, bg);
            self.text(
                label,
                r,
                13.0,
                if enabled { self.fg } else { self.fg2 },
                DWRITE_FONT_WEIGHT_REGULAR,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            );
        }
        hits.push(Hit { id, r });
    }
    fn checkbox(&self, hits: &mut Vec<Hit>, x: f32, y: f32, label: &str, on: bool, id: i32, width: f32) {
        let bx = rect(x, y, x + 20.0, y + 20.0);
        if on {
            self.fill(bx, 4.0, self.accent());
            self.check(x + 10.0, y + 10.0, 10.0, rgb(255, 255, 255), 1.8);
        } else {
            self.fill(bx, 4.0, if self.dark { c_hex_a(0xFFFFFF, 0.08) } else { rgb(255, 255, 255) });
            stroke_round(self.rt, &bx, 4.0, &if self.dark { c_hex_a(0xFFFFFF, 0.3) } else { c_hex_a(0x000000, 0.25) }, 1.0);
        }
        self.text(label, rect(x + 26.0, y, x + width, y + 20.0), 13.0, self.fg, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, true);
        hits.push(Hit { id, r: rect(x, y, x + width, y + 20.0) });
    }
    fn radio_card(&self, hits: &mut Vec<Hit>, hover: i32, r: D2D_RECT_F, title: &str, desc: &str, on: bool, id: i32) {
        let hov = hover == id;
        let bg = if on {
            if self.dark { c_hex_a(0x0A84FF, 0.18) } else { c_hex_a(0x0A84FF, 0.08) }
        } else if self.dark {
            c_hex_a(0xFFFFFF, if hov { 0.08 } else { 0.04 })
        } else if hov {
            c_hex(0xF5F5F7)
        } else {
            rgb(255, 255, 255)
        };
        self.fill(r, 10.0, bg);
        // Radio dot.
        let cx = r.left + 20.0;
        let cy = r.top + 24.0;
        if on {
            fill_ellipse(self.rt, cx, cy, 8.0, 8.0, &self.accent());
            fill_ellipse(self.rt, cx, cy, 3.5, 3.5, &rgb(255, 255, 255));
        } else {
            draw_ellipse(self.rt, cx, cy, 8.0, 8.0, &self.fg2, 1.5);
        }
        self.text(title, rect(r.left + 40.0, r.top + 11.0, r.right - 12.0, r.top + 32.0), 14.0, self.fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
        self.text(desc, rect(r.left + 40.0, r.top + 32.0, r.right - 14.0, r.bottom - 6.0), 12.0, self.fg2, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
        hits.push(Hit { id, r });
    }
}

fn steps_for(st: &State) -> (Vec<String>, usize) {
    let mut s: Vec<String> = Vec::new();
    let mut cur = 0usize;
    match st.flow {
        Flow::Uninstall => {
            s = vec!["Desinstalar".into(), "Remoção".into(), "Resumo".into()];
            cur = match st.page {
                Page::Uninst => 0,
                Page::Work => 1,
                _ => 2,
            };
        }
        Flow::Update => {
            s = vec!["Atualização".into(), "Instalação".into(), "Resumo".into()];
            cur = match st.page {
                Page::Home => 0,
                Page::Work => 1,
                _ => 2,
            };
        }
        _ => {
            s = vec!["Introdução".into(), "Tipo de Instalação".into()];
            let apps = st.ch.mode == Mode::Apps || st.ch.mode == Mode::AppsBars;
            if apps {
                s.push("Apps".into());
            }
            s.push("Instalação".into());
            s.push("Resumo".into());
            cur = match st.page {
                Page::Intro | Page::Home => 0,
                Page::Type => 1,
                Page::Apps => 2,
                Page::Work => {
                    if apps {
                        3
                    } else {
                        2
                    }
                }
                _ => s.len() - 1,
            };
        }
    }
    (s, cur)
}

fn paint(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    ensure_rt(hwnd, &mut st);
    let (Some(rt), Some(dw)) = (st.rt.clone(), st.dw.clone()) else { return };
    let dark = dark_mode();
    let fg = if dark { rgb(245, 245, 247) } else { rgb(29, 29, 31) };
    let fg2 = if dark { rgb(152, 152, 157) } else { rgb(134, 134, 139) };
    let ctx = Ctx { rt: &rt, dw: &dw, dark, fg, fg2 };
    st.hits.clear();
    let hover = st.hover;
    let mut hits = std::mem::take(&mut st.hits);
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&if dark { c_hex(0x232325) } else { c_hex(0xECECEE) }));
    }
    // Traffic lights.
    let over_lights = st.hover == B_CLOSE || st.hover == B_MIN;
    fill_ellipse(&rt, 22.0, TB / 2.0, 6.5, 6.5, &c_hex(0xFF5F57));
    hits.push(Hit { id: B_CLOSE, r: rect(14.0, 10.0, 30.0, 30.0) });
    fill_ellipse(&rt, 42.0, TB / 2.0, 6.5, 6.5, &c_hex(0xFEBC2E));
    hits.push(Hit { id: B_MIN, r: rect(34.0, 10.0, 50.0, 30.0) });
    let off = if dark { c_hex_a(0xFFFFFF, 0.18) } else { c_hex_a(0x000000, 0.14) };
    fill_ellipse(&rt, 62.0, TB / 2.0, 6.5, 6.5, &off);
    if over_lights {
        draw_line(&rt, 19.5, 17.5, 24.5, 22.5, &c_hex_a(0x4D0000, 0.7), 1.2);
        draw_line(&rt, 24.5, 17.5, 19.5, 22.5, &c_hex_a(0x4D0000, 0.7), 1.2);
        draw_line(&rt, 39.0, 20.0, 45.0, 20.0, &c_hex_a(0x5A3A00, 0.7), 1.2);
    }
    let title = match st.flow {
        Flow::Uninstall => "Desinstalar o C_Theme",
        Flow::Update => "Atualizar o C_Theme",
        _ => "Instalar o C_Theme",
    };
    ctx.text(title, rect(0.0, 0.0, W, TB), 13.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true);
    // Logo placeholder (see module docs).
    let logo = rect(SIDE / 2.0 - 40.0, TB + 22.0, SIDE / 2.0 + 40.0, TB + 102.0);
    fill_round(&rt, &logo, 18.0, &ctx.accent());
    ctx.text("C", logo, 44.0, rgb(255, 255, 255), DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true);
    // Steps sidebar.
    let (steps, cur) = steps_for(&st);
    let mut y = TB + 130.0;
    for (i, step) in steps.iter().enumerate() {
        let done = i < cur || (st.page == Page::Done && i == cur && st.work.as_ref().map(|w| w.lock().unwrap().ok).unwrap_or(false));
        let now = i == cur;
        let dot = if now && !done {
            ctx.accent()
        } else if done {
            if dark { c_hex_a(0xFFFFFF, 0.45) } else { c_hex(0x8E8E93) }
        } else {
            fg2
        };
        if now && !done || done {
            fill_ellipse(&rt, 36.0, y + 10.0, 5.0, 5.0, &dot);
        } else {
            draw_ellipse(&rt, 36.0, y + 10.0, 4.5, 4.5, &dot, 1.2);
        }
        ctx.text(step, rect(52.0, y, SIDE - 8.0, y + 20.0), 13.0, if now { fg } else { fg2 }, if now { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_REGULAR }, DWRITE_TEXT_ALIGNMENT_LEADING, true);
        y += 30.0;
    }
    // Content card.
    let c = rect(SIDE + 6.0, TB + 8.0, W - 22.0, H - BOTTOM);
    ctx.fill(c, 10.0, if dark { c_hex(0x1C1C1E) } else { rgb(255, 255, 255) });
    stroke_round(&rt, &c, 10.0, &if dark { c_hex_a(0xFFFFFF, 0.08) } else { c_hex_a(0x000000, 0.08) }, 1.0);
    let l = c.left + 30.0;
    let rr = c.right - 30.0;
    let mut yy = c.top + 26.0;
    let mut next = "Continuar".to_string();
    let mut back = "Voltar".to_string();
    let mut show_back = true;
    let mut next_on = true;

    match st.page {
        Page::Intro => {
            ctx.text("Bem-vindo ao instalador do C_Theme", rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            for (para, size, col) in [
                ("O C_Theme traz o macOS para o Windows 11: barra de menus, Dock, Finder, Spotlight, Central de Controle e Liquid Glass, em C++ nativo.", 13.5f32, fg),
                ("Você vai escolher se instala o C_Theme completo, só os apps ou só as barras de título do Mac. Tudo fica só para o seu usuário, sem administrador, e dá para desfazer depois em Aplicativos instalados.", 13.5, fg),
            ] {
                let h = text_h(para, rr - l, size);
                ctx.text(para, rect(l, yy, rr, yy + h + 4.0), size, col, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
                yy += h + 12.0;
            }
            if !st.pkg_ver.is_empty() {
                ctx.text(&format!("Versão: {}", st.pkg_ver), rect(l, yy, rr, yy + 20.0), 12.0, fg2, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
                yy += 24.0;
            }
            let legal = "O C_Theme é gratuito para uso pessoal e não comercial. O código-fonte está disponível para consulta, mas não é de código aberto. © 2026 C_Theme. Todos os direitos reservados. Apple, macOS e os nomes e ícones relacionados são da Apple Inc.; este projeto não é afiliado à Apple.";
            let h = text_h(legal, rr - l, 11.5);
            ctx.text(legal, rect(l, yy, rr, yy + h + 4.0), 11.5, fg2, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            show_back = false;
        }
        Page::Home => {
            ctx.text(&format!("C_Theme {}", st.inst_ver), rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            let para = "O C_Theme já está instalado neste PC. O que você quer fazer?";
            let h = text_h(para, rr - l, 13.5);
            ctx.text(para, rect(l, yy, rr, yy + h + 4.0), 13.5, fg, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += h + 16.0;
            let pkg_upd = st.from_pkg && !st.pkg_ver.is_empty() && st.pkg_ver != st.inst_ver;
            if pkg_upd {
                ctx.radio_card(&mut hits, hover, rect(l, yy, rr, yy + 64.0), &format!("Atualizar para {}", st.pkg_ver), "Troca os programas por estes, com os seus ajustes e escolhas mantidos.", st.home_sel == 0, B_HOME0);
                yy += 76.0;
            }
            ctx.radio_card(&mut hits, hover, rect(l, yy, rr, yy + 64.0), "Mudar o que está instalado", "C_Theme completo, só os apps ou só as barras de título.", st.home_sel == 1, B_HOME0 + 1);
            yy += 76.0;
            ctx.radio_card(&mut hits, hover, rect(l, yy, rr, yy + 64.0), "Desinstalar o C_Theme", "Remove tudo e devolve o visual do Windows.", st.home_sel == 2, B_HOME0 + 2);
            show_back = false;
        }
        Page::Type => {
            ctx.text("Tipo de instalação", rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            let modes = [
                ("C_Theme completo", "Barra de menus, Dock, Finder, Spotlight e todos os apps, no lugar da barra de tarefas."),
                ("Só os apps", "Os apps que você escolher, no Menu Iniciar. A sua barra de tarefas fica como está."),
                ("Só as barras de título do Mac", "Os botões e a barra do Mac nas janelas dos outros programas."),
                ("Apps e barras de título", "Os dois juntos, sem trocar a barra de tarefas."),
            ];
            let cw = (rr - l - 12.0) / 2.0;
            for (i, (t, d)) in modes.iter().enumerate() {
                let x = l + (i % 2) as f32 * (cw + 12.0);
                let y2 = yy + (i / 2) as f32 * 96.0;
                let mode = [Mode::Full, Mode::Apps, Mode::Bars, Mode::AppsBars][i];
                ctx.radio_card(&mut hits, hover, rect(x, y2, x + cw, y2 + 86.0), t, d, st.ch.mode == mode, B_MODE0 + i as i32);
            }
            yy += 202.0;
            let full = st.ch.mode == Mode::Full;
            let bars = st.ch.mode == Mode::Bars || st.ch.mode == Mode::AppsBars;
            if full || bars {
                ctx.checkbox(&mut hits, l, yy, if full { "Abrir o C_Theme ao entrar no Windows" } else { "Ligar as barras de título ao entrar no Windows" }, st.ch.autostart, B_CHK0, rr - l);
                yy += 28.0;
            }
            if full {
                ctx.checkbox(&mut hits, l, yy, "Usar o cursor do Mac", st.ch.cursor, B_CHK0 + 1, rr - l);
                yy += 28.0;
            }
            ctx.checkbox(&mut hits, l, yy, "Instalar as fontes SF Pro (o visual fica igual ao do Mac)", st.ch.fonts, B_CHK0 + 2, rr - l);
            yy += 28.0;
            if st.ch.mode != Mode::Bars {
                ctx.checkbox(&mut hits, l, yy, "Pôr o Música e o QuickTime em \"Abrir com\"", st.ch.assoc, B_CHK0 + 3, rr - l);
                yy += 28.0;
            }
            back = "Voltar".to_string();
        }
        Page::Apps => {
            ctx.text("Escolha os apps", rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            let cw = (rr - l) / 2.0;
            let mut n = 0usize;
            for (i, a) in st.apps.clone().iter().enumerate() {
                if !st.src.join("bin").join(format!("{}.exe", a.exe)).exists() && st.from_pkg {
                    continue;
                }
                let x = l + (n % 2) as f32 * cw;
                let y2 = yy + (n / 2) as f32 * 27.0;
                ctx.checkbox(&mut hits, x, y2, a.name, a.on, B_APP0 + i as i32, cw - 10.0);
                n += 1;
            }
            yy += ((n + 1) / 2) as f32 * 27.0 + 8.0;
            ctx.button(&mut hits, hover, rect(l, yy, l + 140.0, yy + 26.0), "Marcar todos", B_ALL, false, true);
            ctx.button(&mut hits, hover, rect(l + 150.0, yy, l + 290.0, yy + 26.0), "Desmarcar todos", B_NONE, false, true);
            next_on = st.apps.iter().any(|a| a.on);
            next = "Instalar".to_string();
        }
        Page::Uninst => {
            ctx.text("Desinstalar o C_Theme", rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            let para = "O C_Theme vai ser fechado e removido: programas, atalhos, início automático, fontes e cursor que ele colocou. A barra de tarefas e as janelas voltam ao visual do Windows.";
            let h = text_h(para, rr - l, 13.5);
            ctx.text(para, rect(l, yy, rr, yy + h + 4.0), 13.5, fg, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += h + 16.0;
            ctx.checkbox(&mut hits, l, yy, "Apagar também os meus ajustes do C_Theme (notas, lembretes, eventos e contatos ficam)", st.ch.del_settings, B_CHK0 + 4, rr - l);
            yy += 46.0;
            ctx.checkbox(&mut hits, l, yy, "Limpar o cache de ícones do Windows (a área de trabalho pisca)", st.ch.clean_cache, B_CHK0 + 5, rr - l);
            next = "Desinstalar".to_string();
            show_back = st.installed && st.flow == Flow::Uninstall;
        }
        Page::Work => {
            let heading = match st.flow {
                Flow::Uninstall => "Desinstalando…",
                Flow::Update => "Atualizando…",
                _ => "Instalando…",
            };
            ctx.text(heading, rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 40.0;
            let bar = rect(l, yy, rr, yy + 8.0);
            ctx.fill(bar, 4.0, if dark { c_hex_a(0xFFFFFF, 0.1) } else { c_hex_a(0x000000, 0.08) });
            let p = st.work.as_ref().map(|w| w.lock().unwrap().progress.clamp(0.0, 1.0)).unwrap_or(0.0);
            if p > 0.0 {
                ctx.fill(rect(l, yy, l + (rr - l) * p, yy + 8.0), 4.0, ctx.accent());
            }
            yy += 20.0;
            let status = st.work.as_ref().map(|w| w.lock().unwrap().status.clone()).unwrap_or_default();
            ctx.text(&status, rect(l, yy, rr, yy + 20.0), 12.5, fg2, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            next_on = false;
            show_back = false;
        }
        Page::Done => {
            let ok = st.work.as_ref().map(|w| w.lock().unwrap().ok).unwrap_or(false);
            let cx = (l + rr) / 2.0;
            yy += 20.0;
            fill_ellipse(&rt, cx, yy + 34.0, 34.0, 34.0, &if ok { rgb(48, 209, 88) } else { rgb(255, 69, 58) });
            if ok {
                ctx.check(cx, yy + 34.0, 34.0, rgb(255, 255, 255), 4.5);
            } else {
                draw_line(&rt, cx - 10.0, yy + 24.0, cx + 10.0, yy + 44.0, &rgb(255, 255, 255), 4.5);
                draw_line(&rt, cx + 10.0, yy + 24.0, cx - 10.0, yy + 44.0, &rgb(255, 255, 255), 4.5);
            }
            yy += 90.0;
            let heading = if !ok {
                "Não deu certo".to_string()
            } else if st.flow == Flow::Uninstall {
                "O C_Theme foi desinstalado.".to_string()
            } else if st.flow == Flow::Update {
                "O C_Theme foi atualizado.".to_string()
            } else {
                "A instalação foi concluída.".to_string()
            };
            ctx.text(&heading, rect(l, yy, rr, yy + 30.0), 20.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, false);
            yy += 40.0;
            let sub = if !ok {
                st.work.as_ref().map(|w| {
                    let w = w.lock().unwrap();
                    if w.error.is_empty() { w.status.clone() } else { w.error.clone() }
                }).unwrap_or_default()
            } else if st.flow == Flow::Uninstall {
                st.work.as_ref().map(|w| w.lock().unwrap().status.clone()).unwrap_or_default()
            } else if st.ch.mode == Mode::Full || st.flow == Flow::Update {
                "Para sair do C_Theme: Ctrl+Alt+Shift+F12\nEmergência (devolve o Explorador): Ctrl+Alt+Shift+F11".to_string()
            } else {
                "Os apps estão no Menu Iniciar, na pasta C_Theme.".to_string()
            };
            let sh = text_h(&sub, rr - l, 13.0);
            ctx.text(&sub, rect(l, yy, rr, yy + sh + 4.0), 13.0, fg2, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_CENTER, false);
            yy += sh + 16.0;
            if ok && st.flow != Flow::Uninstall && (st.ch.mode == Mode::Full || st.ch.mode == Mode::Bars || st.ch.mode == Mode::AppsBars) {
                let lbl = if st.ch.mode == Mode::Full { "Abrir o C_Theme agora" } else { "Ligar as barras de título agora" };
                ctx.checkbox(&mut hits, cx - 130.0, yy, lbl, st.ch.launch, B_CHK0 + 6, 260.0);
            }
            next = "Fechar".to_string();
            show_back = false;
        }
        Page::Error => {
            ctx.text("Não dá para instalar daqui", rect(l, yy, rr, yy + 34.0), 22.0, fg, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            yy += 44.0;
            let e = st.error.clone();
            let h = text_h(&e, rr - l, 13.5);
            ctx.text(&e, rect(l, yy, rr, yy + h + 4.0), 13.5, fg, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_TEXT_ALIGNMENT_LEADING, false);
            next = "Fechar".to_string();
            show_back = false;
        }
    }
    let by = H - BOTTOM + 18.0;
    let busy = st.busy;
    ctx.button(&mut hits, hover, rect(W - 22.0 - 120.0, by, W - 22.0, by + 30.0), &next, B_NEXT, true, next_on && !busy);
    if show_back && !busy {
        ctx.button(&mut hits, hover, rect(W - 22.0 - 250.0, by, W - 22.0 - 130.0, by + 30.0), &back, B_BACK, false, true);
    }
    st.hits = hits;
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn close_main_window() {
    let raw = state().lock().unwrap().hwnd_raw;
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut core::ffi::c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn next_page() {
    let mut st = state().lock().unwrap();
    match st.page {
        Page::Intro => {
            st.flow = Flow::Install;
            st.page = Page::Type;
        }
        Page::Home => {
            if st.home_sel == 0 {
                st.flow = Flow::Update;
                drop(st);
                start_work(false);
                return;
            } else if st.home_sel == 1 {
                st.flow = Flow::Modify;
                st.page = Page::Type;
                // Restore the saved mode / app choices.
                let lines = read_lines(&st.dest.join("modo.txt"));
                if let Some(first) = lines.first() {
                    for (i, id) in ["completo", "apps", "barras", "apps-barras"].iter().enumerate() {
                        if first.trim() == *id {
                            st.ch.mode = [Mode::Full, Mode::Apps, Mode::Bars, Mode::AppsBars][i];
                        }
                    }
                    for a in st.apps.iter_mut() {
                        a.on = lines.iter().skip(1).any(|l| l.trim() == a.exe);
                    }
                }
            } else {
                st.flow = Flow::Uninstall;
                st.page = Page::Uninst;
            }
        }
        Page::Type => {
            if st.ch.mode == Mode::Apps || st.ch.mode == Mode::AppsBars {
                st.page = Page::Apps;
            } else {
                drop(st);
                start_work(false);
                return;
            }
        }
        Page::Apps => {
            drop(st);
            start_work(false);
            return;
        }
        Page::Uninst => {
            drop(st);
            start_work(true);
            return;
        }
        Page::Done => {
            let (ok, flow, mode, launch, dest) = (st.work.as_ref().map(|w| w.lock().unwrap().ok).unwrap_or(false), st.flow, st.ch.mode, st.ch.launch, st.dest.clone());
            drop(st);
            if ok && flow != Flow::Uninstall && launch {
                let target = if mode == Mode::Full || flow == Flow::Update {
                    dest.join("bin").join("C_ThemeShell.exe")
                } else {
                    dest.join("bin").join("C_ThemeTitleBars.exe")
                };
                if target.exists() {
                    let _ = std::process::Command::new(target).spawn();
                }
            }
            unsafe {
                close_main_window();
            }
            return;
        }
        Page::Error => {
            drop(st);
            unsafe {
                close_main_window();
            }
            return;
        }
        _ => {}
    }
    drop(st);
}

fn back_page() {
    let mut st = state().lock().unwrap();
    match st.page {
        Page::Type => {
            st.page = if st.installed { Page::Home } else { Page::Intro };
        }
        Page::Apps => st.page = Page::Type,
        Page::Uninst => {
            if st.installed {
                st.page = Page::Home;
                st.flow = Flow::Install;
            }
        }
        _ => {}
    }
}

fn click(id: i32, hwnd: HWND) {
    let mut st = state().lock().unwrap();
    match id {
        B_CLOSE => {
            if !st.busy {
                drop(st);
                unsafe {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
        B_MIN => {
            drop(st);
            unsafe {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            }
            return;
        }
        B_NEXT => {
            drop(st);
            next_page();
            return;
        }
        B_BACK => {
            drop(st);
            back_page();
            return;
        }
        B_ALL | B_NONE => {
            let on = id == B_ALL;
            for a in st.apps.iter_mut() {
                a.on = on;
            }
        }
        _ if (B_MODE0..B_MODE0 + 4).contains(&id) => {
            let before = st.ch.mode;
            st.ch.mode = [Mode::Full, Mode::Apps, Mode::Bars, Mode::AppsBars][(id - B_MODE0) as usize];
            if before != st.ch.mode {
                st.ch.autostart = st.ch.mode == Mode::Full || st.ch.mode == Mode::Bars || st.ch.mode == Mode::AppsBars;
            }
        }
        _ if (B_HOME0..B_HOME0 + 3).contains(&id) => st.home_sel = id - B_HOME0,
        _ if (B_APP0..B_APP0 + 100).contains(&id) => {
            if let Some(a) = st.apps.get_mut((id - B_APP0) as usize) {
                a.on = !a.on;
            }
        }
        _ if id == B_CHK0 => st.ch.autostart = !st.ch.autostart,
        _ if id == B_CHK0 + 1 => st.ch.cursor = !st.ch.cursor,
        _ if id == B_CHK0 + 2 => st.ch.fonts = !st.ch.fonts,
        _ if id == B_CHK0 + 3 => st.ch.assoc = !st.ch.assoc,
        _ if id == B_CHK0 + 4 => st.ch.del_settings = !st.ch.del_settings,
        _ if id == B_CHK0 + 5 => st.ch.clean_cache = !st.ch.clean_cache,
        _ if id == B_CHK0 + 6 => st.ch.launch = !st.ch.launch,
        _ => {}
    }
    drop(st);
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn hit_at(x: f32, y: f32) -> i32 {
    let st = state().lock().unwrap();
    for h in st.hits.iter().rev() {
        if x >= h.r.left && x < h.r.right && y >= h.r.top && y < h.r.bottom {
            return h.id;
        }
    }
    0
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                paint(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                let st = state().lock().unwrap();
                if let Some(rt) = &st.rt {
                    let (w, h) = client_size(hwnd);
                    let _ = rt.Resize(&D2D_SIZE_U { width: w as u32, height: h as u32 });
                }
                LRESULT(0)
            }
            WM_NCHITTEST => {
                // Custom frame: the top bar drags the window, except over the
                // traffic lights, which stay clickable client area.
                let x = (lparam.0 & 0xffff) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
                let mut pt = POINT { x: x as i32, y: y as i32 };
                let _ = ScreenToClient(hwnd, &mut pt);
                let (cx, cy) = (pt.x as f32, pt.y as f32);
                if cy < TB && !((cx - 22.0).hypot(cy - TB / 2.0) < 12.0 || (cx - 42.0).hypot(cy - TB / 2.0) < 12.0) {
                    LRESULT(HTCAPTION as isize)
                } else {
                    LRESULT(HTCLIENT as isize)
                }
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xffff) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
                let id = hit_at(x, y);
                let mut st = state().lock().unwrap();
                if st.hover != id {
                    st.hover = id;
                    drop(st);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xffff) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32;
                let id = hit_at(x, y);
                if id != 0 {
                    click(id, hwnd);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                let done = {
                    let st = state().lock().unwrap();
                    let done = st.work.as_ref().map(|w| w.lock().unwrap().done).unwrap_or(false);
                    if done && st.page == Page::Work {
                        drop(st);
                        let mut st = state().lock().unwrap();
                        st.page = Page::Done;
                        st.busy = false;
                        drop(st);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }
                    done
                };
                if state().lock().unwrap().busy {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                let _ = done;
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 as u32 == VK_ESCAPE.0 as u32 && !state().lock().unwrap().busy {
                    let _ = DestroyWindow(hwnd);
                }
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

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let args: Vec<String> = std::env::args().collect();
        let uninstall_arg = args.iter().any(|a| a.contains("--desinstalar"));
        let exe = std::env::current_exe().unwrap_or_default();
        let exe_dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let dest = local_app_data().join("C_Theme");
        // Package source: the dir holding bin\versao.txt (exe dir, then parent).
        let (src, from_pkg) = if exe_dir.join("bin").join("versao.txt").exists() {
            (exe_dir.clone(), true)
        } else if let Some(parent) = exe_dir.parent() {
            if parent.join("bin").join("versao.txt").exists() {
                (parent.to_path_buf(), true)
            } else {
                (exe_dir.clone(), false)
            }
        } else {
            (exe_dir.clone(), false)
        };
        let installed = dest.join("modo.txt").exists() || dest.join("bin").join("C_ThemeShell.exe").exists();
        {
            let mut st = state().lock().unwrap();
            st.src = src;
            st.dest = dest;
            st.from_pkg = from_pkg;
            st.installed = installed;
            st.pkg_ver = version_of(&st.src);
            st.inst_ver = version_of(&st.dest);
            if uninstall_arg {
                st.flow = Flow::Uninstall;
                st.page = Page::Uninst;
            } else if installed {
                st.page = Page::Home;
            } else if !from_pkg {
                st.page = Page::Error;
                st.error = "Não foi encontrado o pacote do C_Theme (bin\\versao.txt) junto a este instalador. Execute o instalador a partir da pasta do pacote.".to_string();
            } else {
                st.page = Page::Intro;
            }
        }
        let instance = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            WINDOW_TITLE,
            WS_POPUP | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            W as i32,
            H as i32,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        let _ = SetTimer(hwnd, 1, 50, None);
        state().lock().unwrap().hwnd_raw = hwnd.0 as isize;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
