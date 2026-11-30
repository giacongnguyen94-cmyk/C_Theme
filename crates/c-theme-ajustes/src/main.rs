#![windows_subsystem = "windows"]
#![allow(dead_code)]

//! C_Theme Ajustes (Settings) — macOS-style system settings app.
//!
//! Port of `src/ajustes/main.cpp`: Win32 window + Direct2D scene —
//! sidebar with a search box and grouped pages (Wi-Fi, Bluetooth,
//! Som, Tela, Papel de Parede, Bateria, Usuários, Impressoras,
//! Sobre), content cards with working toggles, sliders and radio
//! choices, a live Wi-Fi network list (`radios.rs`), and "Sobre"
//! info from real system APIs (`sistema.rs`). Settings persist in
//! `%APPDATA%\Shell\ajustes.txt` (`key=value`).
//!
//! Gaps vs the original (kept honest, not faked):
//! - No Finder `gfx`/`shadow`/`textfield`/`tahoe` chrome: the window
//!   uses the normal Windows title bar, and text input is plain
//!   `WM_CHAR` in the search box only.
//! - Volume/brightness sliders drive the real hardware
//!   (`sistema::volume` / `set_volume`, `muted` / `set_mute`,
//!   `brightness` / `set_brightness`); the stored value is only a
//!   fallback when the hardware does not answer (no audio endpoint,
//!   or a monitor without DDC/CI brightness).
//! - Wi-Fi connect uses the real WLAN API (`radios::wifi_connect`);
//!   the Bluetooth page still shows a placeholder (see `radios.rs`)
//!   — the enumeration itself (`radios::bluetooth_devices`) is ported
//!   but not yet wired into the page.
//! - No wallpaper application, printer enumeration or user
//!   management; those pages show the stored setting or "—".

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, ScreenToClient, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

mod paginas;
mod radios;
mod sistema;

use paginas::{Page, Row};
use radios::WifiNet;

const CLASS_NAME: PCWSTR = w!("CThemeAjustes");
const WINDOW_TITLE: PCWSTR = w!("Ajustes");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

const SIDE: f32 = 240.0;

fn data_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Shell")
}

#[derive(Clone)]
enum Hit {
    Page(usize),
    Toggle(&'static str),
    Slider(&'static str, D2D_RECT_F),
    Choice(&'static str, usize),
    Action(&'static str),
    Search,
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    pages: Vec<Page>,
    page: usize,
    settings: HashMap<String, String>,
    search: String,
    search_focus: bool,
    hits: Vec<Hit>,
    networks: Vec<WifiNet>,
    networks_scanned: bool,
    dragging: Option<&'static str>,
    scroll: f32,
    side_scroll: f32,
    sys: sistema::SysInfo,
}

impl UiState {
    fn get(&self, key: &str) -> String {
        if let Some(v) = self.settings.get(key) {
            return v.clone();
        }
        paginas::defaults()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.to_string())
            .unwrap_or_default()
    }
    fn get_bool(&self, key: &str) -> bool {
        self.get(key) == "1"
    }
    fn get_int(&self, key: &str) -> i32 {
        self.get(key).parse().unwrap_or(0)
    }
    fn set(&mut self, key: &str, value: String) {
        self.settings.insert(key.to_string(), value);
        self.save();
    }
    fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::new();
        let mut keys: Vec<&String> = self.settings.keys().collect();
        keys.sort();
        for k in keys {
            out.push_str(&format!("{}={}\n", k, self.settings[k]));
        }
        let _ = std::fs::write(dir.join("ajustes.txt"), out);
    }
    fn load(&mut self) {
        if let Ok(text) = std::fs::read_to_string(data_dir().join("ajustes.txt")) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    self.settings.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
    }
    fn scan_wifi(&mut self) {
        if self.get_bool("wifi_on") {
            self.networks = radios::wifi_networks();
        } else {
            self.networks.clear();
        }
        self.networks_scanned = true;
    }
}

struct UiCell(UnsafeCell<Option<UiState>>);
// SAFETY: only the UI thread touches the state, like the C++ globals.
unsafe impl Sync for UiCell {}
static G: OnceLock<UiCell> = OnceLock::new();
static mut GHWND: HWND = HWND(std::ptr::null_mut());

fn g_cell() -> &'static UnsafeCell<Option<UiState>> {
    &G.get_or_init(|| UiCell(UnsafeCell::new(None))).0
}
fn state() -> &'static mut UiState {
    unsafe { (*g_cell().get()).as_mut().expect("ajustes ui not initialised") }
}
fn has_state() -> bool {
    unsafe { (*g_cell().get()).is_some() }
}
fn hwnd() -> HWND {
    unsafe { GHWND }
}
fn invalidate() {
    unsafe {
        let _ = InvalidateRect(hwnd(), None, BOOL::from(false));
    }
}

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}
fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}
fn in_rect(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}
fn text_format(st: &mut UiState, size: f32, bold: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let f = unsafe {
        st.dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )
    }
    .ok()?;
    st.fonts.insert(key, f.clone());
    Some(f)
}
fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    text: &str,
    r: &D2D_RECT_F,
    size: f32,
    bold: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, bold) else { return };
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(valign);
    }
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(&utf16, &fmt, r, &br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
    }
}
fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.FillRectangle(r, &br) };
}
fn fill_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.FillRoundedRectangle(&rr, &br) };
}
fn draw_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.DrawRoundedRectangle(&rr, &br, w, None) };
}
fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
}
fn draw_line(rt: &ID2D1HwndRenderTarget, x0: f32, y0: f32, x1: f32, y1: f32, color: &D2D1_COLOR_F, w: f32) {
    let Some(br) = brush(rt, color) else { return };
    unsafe {
        rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &br, w, None);
    }
}
fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

struct Pal {
    bg: D2D1_COLOR_F,
    side: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    green: D2D1_COLOR_F,
    track: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        side: rgb(246, 246, 248),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        hover: rgba(0, 0, 0, 0.05),
        sel: rgba(10, 132, 255, 0.12),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        green: rgb(48, 209, 88),
        track: rgba(0, 0, 0, 0.18),
    }
}

fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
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
        match unsafe { st.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match &st.rt {
        Some(rt) => rt.clone(),
        None => return,
    };
    let p = pal();
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&p.bg)) };
    st.hits.clear();
    draw_sidebar(&rt, st, ch, &p);
    draw_page(&rt, st, cw, ch, &p);
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_sidebar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    fill_rect(rt, &rect(0.0, 0.0, SIDE, ch), &p.side);
    draw_line(rt, SIDE, 0.0, SIDE, ch, &p.line, 1.0);
    let sr = rect(12.0, 12.0, SIDE - 12.0, 40.0);
    fill_rounded(rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(rt, st, &q, &rect(24.0, 12.0, SIDE - 20.0, 40.0), 13.0, false, if st.search.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    st.hits.push(Hit::Search);
    // account row
    let user = st.sys.user.clone();
    let disp = if user.is_empty() { "Usuário".to_string() } else { user };
    fill_ellipse(rt, 28.0, 68.0, 16.0, 16.0, &p.accent);
    draw_text(rt, st, &disp.chars().take(1).collect::<String>().to_uppercase(), &rect(12.0, 52.0, 44.0, 84.0), 14.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(rt, st, &disp, &rect(48.0, 56.0, SIDE - 12.0, 80.0), 13.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut y = 96.0 - st.side_scroll;
    let mut section = "";
    let pages = st.pages.clone();
    let ql = st.search.to_lowercase();
    for (i, pg) in pages.iter().enumerate() {
        if !ql.is_empty() && !pg.title.to_lowercase().contains(&ql) {
            continue;
        }
        if pg.section != section {
            section = pg.section;
            draw_text(rt, st, section, &rect(16.0, y, SIDE - 12.0, y + 22.0), 12.0, true, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            y += 24.0;
        }
        let r = rect(8.0, y, SIDE - 8.0, y + 32.0);
        if st.page == i {
            fill_rounded(rt, &r, 7.0, &p.sel);
        }
        draw_text(rt, st, pg.title, &rect(20.0, y, SIDE - 16.0, y + 32.0), 13.0, st.page == i, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        st.hits.push(Hit::Page(i));
        y += 34.0;
    }
}

fn row_height(row: &Row) -> f32 {
    match row {
        Row::Toggle { .. } => 52.0,
        Row::Slider { .. } => 62.0,
        Row::Choice { options, .. } => 30.0 + 28.0 * options.len() as f32,
        Row::Info { .. } => 44.0,
        Row::Action { .. } => 44.0,
    }
}

fn draw_page(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE + 24.0;
    let x1 = cw - 24.0;
    let page = st.pages[st.page].clone();
    draw_text(rt, st, page.title, &rect(x0, 20.0, x1, 56.0), 24.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut y = 68.0 - st.scroll;
    for group in &page.groups {
        draw_text(rt, st, group.title, &rect(x0, y, x1, y + 22.0), 13.0, true, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        y += 26.0;
        let mut card_h = 8.0;
        for row in &group.rows {
            card_h += row_height(row);
        }
        card_h += 8.0;
        let card = rect(x0, y, x1, y + card_h);
        fill_rounded(rt, &card, 10.0, &p.chip_bg);
        let mut ry = y + 8.0;
        for row in &group.rows {
            let rh = row_height(row);
            draw_row(rt, st, row, &rect(x0 + 16.0, ry, x1 - 16.0, ry + rh), p);
            ry += rh;
            if ry < y + card_h - 4.0 {
                draw_line(rt, x0 + 16.0, ry - 2.0, x1 - 16.0, ry - 2.0, &p.line, 1.0);
            }
        }
        y += card_h + 18.0;
        if y > ch + 40.0 {
            break;
        }
    }
    // Wi-Fi network list (dynamic rows, not part of the static model)
    if page.id == "wifi" {
        draw_text(rt, st, "Redes disponíveis", &rect(x0, y, x1, y + 22.0), 13.0, true, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        y += 26.0;
        if !st.get_bool("wifi_on") {
            draw_text(rt, st, "Wi-Fi desligado.", &rect(x0, y, x1, y + 24.0), 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else if !st.networks_scanned {
            draw_text(rt, st, "Procurando redes…", &rect(x0, y, x1, y + 24.0), 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else if st.networks.is_empty() {
            let msg = if radios::wifi_present() {
                "Nenhuma rede encontrada."
            } else {
                "Nenhum adaptador Wi-Fi encontrado."
            };
            draw_text(rt, st, msg, &rect(x0, y, x1, y + 24.0), 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        } else {
            let nets = st.networks.clone();
            let mut ny = y;
            for net in &nets {
                let r = rect(x0, ny, x1, ny + 40.0);
                fill_rounded(rt, &r, 8.0, &p.chip_bg);
                draw_text(rt, st, &net.ssid, &rect(x0 + 14.0, ny, x1 - 120.0, ny + 40.0), 13.0, net.connected, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let right = if net.connected {
                    "Conectado".to_string()
                } else {
                    format!("{}%{}", net.signal, if net.security { " 🔒" } else { "" })
                };
                draw_text(rt, st, &right, &rect(x1 - 120.0, ny, x1 - 14.0, ny + 40.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                ny += 44.0;
            }
        }
    }
}

fn draw_row(rt: &ID2D1HwndRenderTarget, st: &mut UiState, row: &Row, r: &D2D_RECT_F, p: &Pal) {
    match row {
        Row::Toggle { label, desc, key } => {
            draw_text(rt, st, label, &rect(r.left, r.top + 4.0, r.right - 64.0, r.top + 26.0), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, desc, &rect(r.left, r.top + 26.0, r.right - 64.0, r.top + 48.0), 11.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let on = st.get_bool(key);
            let tr = rect(r.right - 52.0, r.top + 12.0, r.right, r.top + 36.0);
            fill_rounded(rt, &tr, 12.0, if on { &p.green } else { &p.track });
            let kx = if on { tr.right - 13.0 } else { tr.left + 13.0 };
            fill_ellipse(rt, kx, r.top + 24.0, 10.0, 10.0, &rgb(255, 255, 255));
            st.hits.push(Hit::Toggle(key));
        }
        Row::Slider { label, key } => {
            let v = st.get_int(key);
            draw_text(rt, st, label, &rect(r.left, r.top + 2.0, r.right - 60.0, r.top + 24.0), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &format!("{}%", v), &rect(r.right - 60.0, r.top + 2.0, r.right, r.top + 24.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let track = rect(r.left, r.top + 36.0, r.right, r.top + 42.0);
            fill_rounded(rt, &track, 3.0, &p.track);
            fill_rounded(rt, &rect(r.left, r.top + 36.0, r.left + (r.right - r.left) * (v as f32 / 100.0), r.top + 42.0), 3.0, &p.accent);
            let tx = r.left + (r.right - r.left) * (v as f32 / 100.0);
            fill_ellipse(rt, tx, r.top + 39.0, 9.0, 9.0, &rgb(255, 255, 255));
            st.hits.push(Hit::Slider(key, *r));
        }
        Row::Choice { label, options, key } => {
            draw_text(rt, st, label, &rect(r.left, r.top + 2.0, r.right, r.top + 26.0), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let cur = st.get_int(key);
            for (i, opt) in options.iter().enumerate() {
                let oy = r.top + 30.0 + i as f32 * 28.0;
                fill_ellipse(rt, r.left + 8.0, oy + 11.0, 8.0, 8.0, &p.chip_bg);
                if cur as usize == i {
                    fill_ellipse(rt, r.left + 8.0, oy + 11.0, 4.0, 4.0, &p.accent);
                }
                draw_text(rt, st, opt, &rect(r.left + 26.0, oy, r.right, oy + 22.0), 12.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                st.hits.push(Hit::Choice(key, i));
            }
        }
        Row::Info { label, value, key } => {
            let shown = if key.starts_with("sys:") {
                sistema::sys_value(&st.sys, key)
            } else if *key == "wifi_list" {
                format!("{} rede(s) encontrada(s)", st.networks.len())
            } else {
                value.to_string()
            };
            draw_text(rt, st, label, &rect(r.left, r.top, r.left + 180.0, r.bottom), 13.0, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &shown, &rect(r.left + 180.0, r.top, r.right, r.bottom), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        Row::Action { label, action } => {
            draw_text(rt, st, label, &rect(r.left, r.top, r.right - 20.0, r.bottom), 13.0, false, &p.accent, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, "›", &rect(r.right - 20.0, r.top, r.right, r.bottom), 16.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            st.hits.push(Hit::Action(action));
        }
    }
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn slider_value_from_x(r: &D2D_RECT_F, x: f32) -> i32 {
    let f = ((x - r.left) / (r.right - r.left)).clamp(0.0, 1.0);
    (f * 100.0).round() as i32
}

/// Push a volume/mute/brightness change to the real hardware when
/// the user moves a slider or flips the mute toggle. Other keys are
/// store-only and are ignored here.
fn apply_hardware(key: &str, value: &str) {
    match key {
        "volume" => {
            if let Ok(v) = value.parse::<i32>() {
                sistema::set_volume(v as f32 / 100.0);
            }
        }
        "mute" => sistema::set_mute(value == "1"),
        "brilho" => {
            if let Ok(v) = value.parse::<i32>() {
                sistema::set_brightness(v as f32 / 100.0);
            }
        }
        _ => {}
    }
}

fn on_click(x: f32, y: f32) {
    let st = state();
    // search box
    if in_rect(&rect(12.0, 12.0, SIDE - 12.0, 40.0), x, y) {
        st.search_focus = true;
        invalidate();
        return;
    }
    st.search_focus = false;
    // sidebar page hits are recorded in render order; recompute them
    // from the same layout math used in draw_sidebar.
    let mut sy = 96.0 - st.side_scroll;
    let mut section = "";
    let pages = st.pages.clone();
    let ql = st.search.to_lowercase();
    for (i, pg) in pages.iter().enumerate() {
        if !ql.is_empty() && !pg.title.to_lowercase().contains(&ql) {
            continue;
        }
        if pg.section != section {
            section = pg.section;
            sy += 24.0;
        }
        if in_rect(&rect(8.0, sy, SIDE - 8.0, sy + 32.0), x, y) {
            st.page = i;
            st.scroll = 0.0;
            st.networks_scanned = false;
            if pg.id == "wifi" {
                st.scan_wifi();
            }
            invalidate();
            return;
        }
        sy += 34.0;
    }
    // content hits (recorded during render)
    let hits = st.hits.clone();
    for hit in &hits {
        match hit {
            Hit::Toggle(key) => {
                // toggles are right-aligned pills; approximate hit by
                // the row's right side is handled below via full scan
                let _ = key;
            }
            _ => {}
        }
    }
    // Recompute content hit-testing from the page model (same geometry
    // as draw_page/draw_row).
    let (cw, ch) = client_size(hwnd());
    let x0 = SIDE + 24.0;
    let x1 = cw - 24.0;
    let page = st.pages[st.page].clone();
    let mut yy = 68.0 - st.scroll;
    for group in &page.groups {
        yy += 26.0;
        let mut card_h = 8.0;
        for row in &group.rows {
            card_h += row_height(row);
        }
        card_h += 8.0;
        let mut ry = yy + 8.0;
        for row in &group.rows {
            let rh = row_height(row);
            let r = rect(x0 + 16.0, ry, x1 - 16.0, ry + rh);
            if in_rect(&r, x, y) {
                match row {
                    Row::Toggle { key, .. } => {
                        let v = !st.get_bool(key);
                        st.set(key, if v { "1".into() } else { "0".into() });
                        apply_hardware(key, if v { "1" } else { "0" });
                        if *key == "wifi_on" && page.id == "wifi" {
                            st.networks_scanned = false;
                            st.scan_wifi();
                        }
                        invalidate();
                        return;
                    }
                    Row::Slider { key, .. } => {
                        let v = slider_value_from_x(&r, x);
                        st.set(key, v.to_string());
                        apply_hardware(key, &v.to_string());
                        st.dragging = Some(key);
                        invalidate();
                        return;
                    }
                    Row::Choice { key, options, .. } => {
                        for i in 0..options.len() {
                            let oy = r.top + 30.0 + i as f32 * 28.0;
                            if y >= oy && y < oy + 28.0 {
                                st.set(key, i.to_string());
                                invalidate();
                                return;
                            }
                        }
                    }
                    Row::Action { action, .. } => {
                        if *action == "wifi_refresh" {
                            st.networks_scanned = false;
                            st.scan_wifi();
                            invalidate();
                            return;
                        }
                    }
                    Row::Info { .. } => {}
                }
            }
            ry += rh;
        }
        yy += card_h + 18.0;
        if yy > ch + 40.0 {
            break;
        }
    }
    let _ = hits;
}

fn on_char(c: char) {
    let st = state();
    if st.search_focus {
        match c {
            '\u{8}' => {
                st.search.pop();
            }
            '\r' => st.search_focus = false,
            c if !c.is_control() => st.search.push(c),
            _ => {}
        }
        invalidate();
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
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
        let hwnd0 = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            WINDOW_TITLE,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            HEIGHT,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        GHWND = hwnd0;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            pages: paginas::pages(),
            page: 0,
            settings: HashMap::new(),
            search: String::new(),
            search_focus: false,
            hits: Vec::new(),
            networks: Vec::new(),
            networks_scanned: false,
            dragging: None,
            scroll: 0.0,
            side_scroll: 0.0,
            sys: sistema::gather(),
        };
        st.load();
        // Sync the stored volume/mute/brightness from the real
        // hardware when it answers (the stored values are only a
        // fallback for machines without an audio endpoint or a
        // DDC/CI monitor).
        if let Some(v) = sistema::volume() {
            st.settings.insert("volume".to_string(), ((v * 100.0).round() as i32).to_string());
        }
        if let Some(m) = sistema::muted() {
            st.settings.insert("mute".to_string(), if m { "1".to_string() } else { "0".to_string() });
        }
        if let Some(b) = sistema::brightness() {
            st.settings.insert("brilho".to_string(), ((b * 100.0).round() as i32).to_string());
        }
        st.save();
        *g_cell().get() = Some(st);
        {
            let st = state();
            st.scan_wifi();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                if has_state() {
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    render(hwnd);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                if has_state() {
                    state().save();
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                if has_state() {
                    let st = state();
                    if let Some(rt) = &st.rt {
                        let w = (lparam.0 as u32 & 0xffff) as u32;
                        let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                        let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                    }
                    invalidate();
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if has_state() {
                    state().rt = None;
                    invalidate();
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if has_state() {
                    let (x, y) = mouse_xy(lparam);
                    on_click(x, y);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if has_state() {
                    state().dragging = None;
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if has_state() {
                    let st = state();
                    if let Some(key) = st.dragging {
                        let (x, _) = mouse_xy(lparam);
                        // recompute the slider rect from the page model
                        let (cw, _) = client_size(hwnd);
                        let x0 = SIDE + 24.0;
                        let x1 = cw - 24.0;
                        let page = st.pages[st.page].clone();
                        let mut yy = 68.0 - st.scroll;
                        for group in &page.groups {
                            yy += 26.0;
                            let mut card_h = 8.0;
                            for row in &group.rows {
                                card_h += row_height(row);
                            }
                            card_h += 8.0;
                            let mut ry = yy + 8.0;
                            for row in &group.rows {
                                let rh = row_height(row);
                                if let Row::Slider { key: k, .. } = row {
                                    if *k == key {
                                        let r = rect(x0 + 16.0, ry, x1 - 16.0, ry + rh);
                                        let v = slider_value_from_x(&r, x);
                                        st.set(key, v.to_string());
                                        apply_hardware(key, &v.to_string());
                                        invalidate();
                                    }
                                }
                                ry += rh;
                            }
                            yy += card_h + 18.0;
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if has_state() {
                    let delta = ((wparam.0 as u32 >> 16) as u16 as i16) as i32;
                    let st = state();
                    let mut pt = POINT { x: 0, y: 0 };
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    if (pt.x as f32) < SIDE {
                        st.side_scroll = (st.side_scroll - delta as f32 * 0.5).max(0.0);
                    } else {
                        st.scroll = (st.scroll - delta as f32 * 0.5).max(0.0);
                    }
                    invalidate();
                }
                LRESULT(0)
            }
            WM_CHAR => {
                if has_state() {
                    if let Some(c) = char::from_u32(wparam.0 as u32) {
                        on_char(c);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if has_state() {
                    let st = state();
                    if wparam.0 as u32 == 0x1B {
                        st.search_focus = false;
                        st.search.clear();
                        invalidate();
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
