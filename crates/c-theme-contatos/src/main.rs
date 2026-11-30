#![windows_subsystem = "windows"]

//! C_Theme Contatos (Contacts) — address book app.
//!
//! Port of `src/contatos/main.cpp`: Win32 window + Direct2D scene —
//! sidebar with search and the contact list, detail card with avatar
//! initials and editable fields (name, phone, e-mail, company,
//! address, birthday, notes), "+ Novo Contato" and "Apagar Contato".
//! Contacts persist in `%APPDATA%\Shell\contatos.txt` in the original
//! tab format (`P\tid\tname\tphone\temail\tcompany\taddress\tbirthday\tnotes`).
//!
//! Gaps vs the original (kept honest, not faked):
//! - vCard import/export is real (`import_vcf` / `export_vcf`,
//!   `BEGIN:VCARD` 3.0 parser/writer ported from
//!   `src/contatos/main.cpp`, with the `IFileDialog` `.vcf` picker);
//!   the on-disk format above is the app's own format, as in the
//!   original's `Save`/`Load`.
//! - No photo avatars (the original loads contact photos via WIC);
//!   avatars are coloured initials.
//! - No "Compartilhar Contato" sheet; fields are edited inline with
//!   the keyboard (click a field, type, Tab/Enter moves on).

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS_NAME: PCWSTR = w!("CThemeContatos");
const WINDOW_TITLE: PCWSTR = w!("Contatos");
const WIDTH: i32 = 980;
const HEIGHT: i32 = 640;

const SIDE: f32 = 280.0;

#[derive(Clone)]
struct Contact {
    id: i32,
    name: String,
    phone: String,
    email: String,
    company: String,
    address: String,
    birthday: String,
    notes: String,
}

impl Contact {
    fn display_name(&self) -> String {
        if self.name.is_empty() {
            "Sem Nome".to_string()
        } else {
            self.name.clone()
        }
    }
    fn initials(&self) -> String {
        let name = self.display_name();
        let mut it = name.split_whitespace();
        let a = it.next().unwrap_or("?").chars().next().unwrap_or('?');
        let b = it.next().map(|w| w.chars().next().unwrap_or(' ')).unwrap_or(' ');
        if b == ' ' {
            a.to_string()
        } else {
            format!("{}{}", a, b)
        }
    }
}

const AV_COLORS: [(u8, u8, u8); 8] = [
    (10, 132, 255),
    (255, 69, 58),
    (255, 159, 10),
    (48, 209, 88),
    (191, 90, 242),
    (100, 210, 255),
    (255, 55, 95),
    (142, 142, 147),
];

fn data_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    base.join("Shell")
}
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Editable field index: 0 name, 1 phone, 2 email, 3 company, 4 address, 5 birthday, 6 notes.
fn field_mut(c: &mut Contact, f: usize) -> &mut String {
    match f {
        0 => &mut c.name,
        1 => &mut c.phone,
        2 => &mut c.email,
        3 => &mut c.company,
        4 => &mut c.address,
        5 => &mut c.birthday,
        _ => &mut c.notes,
    }
}
fn field_ref(c: &Contact, f: usize) -> &str {
    match f {
        0 => &c.name,
        1 => &c.phone,
        2 => &c.email,
        3 => &c.company,
        4 => &c.address,
        5 => &c.birthday,
        _ => &c.notes,
    }
}

// --- vCard import/export (port of `PickFile` / `ImportVcf` /
// `ExportVcf` in `src/contatos/main.cpp`, vCard 3.0) -----------------

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `.vcf` file picker (`IFileDialog`, as in the C++).
fn pick_vcf_file(save: bool) -> Option<String> {
    unsafe {
        let spec = [COMDLG_FILTERSPEC { pszName: w!("vCard (.vcf)"), pszSpec: w!("*.vcf") }];
        let path = if save {
            let dlg: IFileSaveDialog =
                CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = dlg.SetFileTypes(&spec);
            let _ = dlg.SetDefaultExtension(w!("vcf"));
            let name = wide_z("Contatos");
            let _ = dlg.SetFileName(PCWSTR(name.as_ptr()));
            if dlg.Show(hwnd()).is_err() {
                return None;
            }
            let it = dlg.GetResult().ok()?;
            it.GetDisplayName(SIGDN_FILESYSPATH).ok()?
        } else {
            let dlg: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = dlg.SetFileTypes(&spec);
            if dlg.Show(hwnd()).is_err() {
                return None;
            }
            let it = dlg.GetResult().ok()?;
            it.GetDisplayName(SIGDN_FILESYSPATH).ok()?
        };
        let mut len = 0;
        while *path.0.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(path.0, len));
        CoTaskMemFree(Some(path.0 as *const core::ffi::c_void));
        Some(s)
    }
}

/// vCard value unescaping (C++ `VUnesc`): `\n` becomes a space,
/// any other `\x` becomes `x`.
fn vunesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push(' '),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// vCard value escaping (C++ `ExportVcf`'s `e()`): escape `,`, `;`,
/// `\` and encode newlines as `\n`.
fn vesc(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            ',' | ';' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

fn read_vcf_text(path: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Some(String::from_utf16_lossy(&u16s))
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Some(String::from_utf8_lossy(&bytes[3..]).into_owned())
    } else {
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Import contacts from a `.vcf` file chosen by the user; returns
/// the number of contacts imported.
fn import_vcf() -> Option<usize> {
    let path = pick_vcf_file(false)?;
    let text = read_vcf_text(&path)?;
    // Unfold continuation lines (a line starting with a space or
    // tab continues the previous one, minus its first character).
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines() {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if !l.is_empty() && (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            let last = lines.last_mut().unwrap();
            last.push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    let st = state();
    let mut n = 0usize;
    let mut cur = Contact {
        id: 0,
        name: String::new(),
        phone: String::new(),
        email: String::new(),
        company: String::new(),
        address: String::new(),
        birthday: String::new(),
        notes: String::new(),
    };
    let mut in_card = false;
    for l in &lines {
        let Some(c) = l.find(':') else { continue };
        let (key_full, val) = (&l[..c], vunesc(&l[c + 1..]));
        let key = key_full.split(';').next().unwrap_or("").to_uppercase();
        match key.as_str() {
            "BEGIN" => {
                cur = Contact {
                    id: 0,
                    name: String::new(),
                    phone: String::new(),
                    email: String::new(),
                    company: String::new(),
                    address: String::new(),
                    birthday: String::new(),
                    notes: String::new(),
                };
                in_card = true;
            }
            "END" if in_card => {
                in_card = false;
                if !cur.name.is_empty() || !cur.phone.is_empty() || !cur.email.is_empty() {
                    cur.id = st.next_id;
                    st.next_id += 1;
                    st.contacts.push(cur.clone());
                    n += 1;
                }
            }
            _ if !in_card => {}
            "FN" => cur.name = val,
            "N" if cur.name.is_empty() => {
                // `N:Family;Given;...` → "Given Family".
                let parts: Vec<&str> = val.split(';').collect();
                let fam = parts.first().copied().unwrap_or("");
                let giv = parts.get(1).copied().unwrap_or("");
                cur.name = format!("{} {}", giv, fam).trim().to_string();
            }
            "ORG" => cur.company = val.split(';').next().unwrap_or("").to_string(),
            "TEL" if cur.phone.is_empty() => cur.phone = val,
            "EMAIL" if cur.email.is_empty() => cur.email = val,
            "ADR" if cur.address.is_empty() => {
                let a: String = val.chars().map(|ch| if ch == ';' { ' ' } else { ch }).collect();
                cur.address = a.split_whitespace().collect::<Vec<_>>().join(" ");
            }
            "BDAY" => cur.birthday = val,
            "NOTE" => cur.notes = val,
            _ => {}
        }
    }
    st.save();
    Some(n)
}

/// Export contacts to a `.vcf` file chosen by the user: the
/// selected contact only when `only` is `Some(id)`, all contacts
/// otherwise. Returns the number of contacts written.
fn export_vcf(only: Option<i32>) -> Option<usize> {
    let path = pick_vcf_file(true)?;
    let st = state();
    let mut out: Vec<String> = Vec::new();
    let mut n = 0usize;
    for c in &st.contacts {
        if let Some(id) = only {
            if c.id != id {
                continue;
            }
        }
        out.push("BEGIN:VCARD".to_string());
        out.push("VERSION:3.0".to_string());
        out.push(format!("FN:{}", vesc(&c.name)));
        if !c.company.is_empty() {
            out.push(format!("ORG:{}", vesc(&c.company)));
        }
        if !c.phone.is_empty() {
            out.push(format!("TEL;TYPE=CELL:{}", vesc(&c.phone)));
        }
        if !c.email.is_empty() {
            out.push(format!("EMAIL:{}", vesc(&c.email)));
        }
        if !c.address.is_empty() {
            out.push(format!("ADR:;;{};;;;", vesc(&c.address)));
        }
        if !c.birthday.is_empty() {
            out.push(format!("BDAY:{}", vesc(&c.birthday)));
        }
        if !c.notes.is_empty() {
            out.push(format!("NOTE:{}", vesc(&c.notes)));
        }
        out.push("END:VCARD".to_string());
        n += 1;
    }
    std::fs::write(&path, out.join("\n")).ok()?;
    Some(n)
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool), IDWriteTextFormat>,
    contacts: Vec<Contact>,
    next_id: i32,
    sel: i32,
    search: String,
    search_focus: bool,
    edit_field: i32, // -1 = none
    scroll: f32,
}

impl UiState {
    fn shown(&self) -> Vec<Contact> {
        let q = self.search.to_lowercase();
        let mut v: Vec<Contact> = self
            .contacts
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || c.phone.contains(&q)
                    || c.email.to_lowercase().contains(&q)
                    || c.company.to_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        v.sort_by(|a, b| a.display_name().to_lowercase().cmp(&b.display_name().to_lowercase()));
        v
    }
    fn selected(&self) -> Option<&Contact> {
        self.contacts.iter().find(|c| c.id == self.sel)
    }
    fn save(&self) {
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let mut out = String::new();
        for c in &self.contacts {
            out.push_str(&format!(
                "P\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                c.id,
                esc(&c.name),
                esc(&c.phone),
                esc(&c.email),
                esc(&c.company),
                esc(&c.address),
                esc(&c.birthday),
                esc(&c.notes)
            ));
        }
        let _ = std::fs::write(dir.join("contatos.txt"), out);
    }
    fn load(&mut self) {
        let Ok(text) = std::fs::read_to_string(data_dir().join("contatos.txt")) else {
            return;
        };
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 9 && f[0] == "P" {
                if let Ok(id) = f[1].parse() {
                    self.contacts.push(Contact {
                        id,
                        name: unesc(f[2]),
                        phone: unesc(f[3]),
                        email: unesc(f[4]),
                        company: unesc(f[5]),
                        address: unesc(f[6]),
                        birthday: unesc(f[7]),
                        notes: unesc(f[8]),
                    });
                    self.next_id = self.next_id.max(id + 1);
                }
            }
        }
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
    unsafe { (*g_cell().get()).as_mut().expect("contatos ui not initialised") }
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
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    red: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(242, 242, 247),
        side: rgb(246, 246, 248),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        sel: rgba(10, 132, 255, 0.12),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        red: rgb(255, 69, 58),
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
    draw_sidebar(&rt, st, ch, &p);
    draw_detail(&rt, st, cw, ch, &p);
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
    let list = st.shown();
    let mut y = 52.0 - st.scroll;
    if list.is_empty() {
        draw_text(rt, st, "Nenhum Contato", &rect(16.0, y, SIDE - 16.0, y + 24.0), 13.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    for c in &list {
        if y > ch - 60.0 {
            break;
        }
        if y + 52.0 >= 52.0 {
            let r = rect(8.0, y, SIDE - 8.0, y + 52.0);
            if st.sel == c.id {
                fill_rounded(rt, &r, 8.0, &p.sel);
            }
            let (cr, cg, cb) = AV_COLORS[(c.id as usize) % AV_COLORS.len()];
            fill_ellipse(rt, 28.0, y + 26.0, 17.0, 17.0, &rgb(cr, cg, cb));
            draw_text(rt, st, &c.initials(), &rect(11.0, y + 9.0, 45.0, y + 43.0), 12.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &c.display_name(), &rect(52.0, y + 6.0, SIDE - 16.0, y + 28.0), 14.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let sub = if !c.phone.is_empty() { c.phone.clone() } else { c.email.clone() };
            draw_text(rt, st, &sub, &rect(52.0, y + 28.0, SIDE - 16.0, y + 48.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        y += 54.0;
    }
    let nr = rect(12.0, ch - 44.0, SIDE - 12.0, ch - 12.0);
    fill_rounded(rt, &nr, 7.0, &p.accent);
    draw_text(rt, st, "+ Novo Contato", &nr, 13.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

fn field_rects(cw: f32) -> [(usize, &'static str, D2D_RECT_F); 7] {
    let x0 = SIDE + 40.0;
    let w = cw - SIDE - 80.0;
    [
        (0, "Nome", rect(x0, 176.0, x0 + w, 214.0)),
        (1, "Telefone", rect(x0, 224.0, x0 + w, 262.0)),
        (2, "E-mail", rect(x0, 272.0, x0 + w, 310.0)),
        (3, "Empresa", rect(x0, 320.0, x0 + w, 358.0)),
        (4, "Endereço", rect(x0, 368.0, x0 + w, 406.0)),
        (5, "Aniversário", rect(x0, 416.0, x0 + w, 454.0)),
        (6, "Notas", rect(x0, 464.0, x0 + w, 540.0)),
    ]
}

fn draw_detail(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let Some(c) = st.selected().cloned() else {
        draw_text(rt, st, "Nenhum Cartão Selecionado", &rect(SIDE, 0.0, cw, ch), 16.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        return;
    };
    let x0 = SIDE + 40.0;
    let (cr, cg, cb) = AV_COLORS[(c.id as usize) % AV_COLORS.len()];
    fill_ellipse(rt, x0 + 44.0, 92.0, 44.0, 44.0, &rgb(cr, cg, cb));
    draw_text(rt, st, &c.initials(), &rect(x0, 48.0, x0 + 88.0, 136.0), 28.0, true, &rgb(255, 255, 255), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(rt, st, &c.display_name(), &rect(x0 + 104.0, 56.0, cw - 40.0, 100.0), 26.0, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    if !c.company.is_empty() {
        draw_text(rt, st, &c.company, &rect(x0 + 104.0, 100.0, cw - 40.0, 126.0), 14.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    for (idx, label, r) in field_rects(cw) {
        draw_text(rt, st, label, &rect(r.left, r.top - 18.0, r.right, r.top), 11.0, true, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let editing = st.edit_field as usize == idx;
        fill_rounded(rt, &r, 7.0, &p.chip_bg);
        if editing {
            draw_rounded(rt, &r, 7.0, &p.accent, 1.5);
        } else {
            draw_rounded(rt, &r, 7.0, &p.line, 1.0);
        }
        let v = field_ref(&c, idx);
        let shown = if v.is_empty() && !editing { label.to_string() } else { v.to_string() };
        draw_text(rt, st, &shown, &rect(r.left + 12.0, r.top, r.right - 12.0, r.bottom), 13.0, false, if v.is_empty() && !editing { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    // footer buttons: delete / export selected as vCard / import vCard
    draw_text(rt, st, "Clique num campo para editar. Enter avança, Esc termina. Ctrl+I importa, Ctrl+E exporta todos.", &rect(x0, ch - 84.0, cw - 40.0, ch - 60.0), 12.0, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let dr = rect(x0, ch - 52.0, x0 + 180.0, ch - 16.0);
    fill_rounded(rt, &dr, 7.0, &rgba(255, 69, 58, 0.12));
    draw_text(rt, st, "Apagar Contato", &dr, 13.0, true, &p.red, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let er = rect(x0 + 196.0, ch - 52.0, x0 + 376.0, ch - 16.0);
    fill_rounded(rt, &er, 7.0, &p.chip_bg);
    draw_text(rt, st, "Exportar vCard", &er, 13.0, true, &p.accent, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let ir = rect(x0 + 392.0, ch - 52.0, x0 + 572.0, ch - 16.0);
    fill_rounded(rt, &ir, 7.0, &p.chip_bg);
    draw_text(rt, st, "Importar vCard", &ir, 13.0, true, &p.accent, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    st.search_focus = false;
    if x < SIDE {
        if in_rect(&rect(12.0, 12.0, SIDE - 12.0, 40.0), x, y) {
            st.search_focus = true;
            st.edit_field = -1;
            invalidate();
            return;
        }
        if in_rect(&rect(12.0, ch - 44.0, SIDE - 12.0, ch - 12.0), x, y) {
            let id = st.next_id;
            st.next_id += 1;
            st.contacts.push(Contact { id, name: String::new(), phone: String::new(), email: String::new(), company: String::new(), address: String::new(), birthday: String::new(), notes: String::new() });
            st.sel = id;
            st.edit_field = 0;
            st.save();
            invalidate();
            return;
        }
        let list = st.shown();
        let mut ly = 52.0 - st.scroll;
        for c in &list {
            if in_rect(&rect(8.0, ly, SIDE - 8.0, ly + 52.0), x, y) {
                st.sel = c.id;
                st.edit_field = -1;
                invalidate();
                return;
            }
            ly += 54.0;
        }
        st.edit_field = -1;
        invalidate();
        return;
    }
    // delete / export / import buttons
    let x0 = SIDE + 40.0;
    if in_rect(&rect(x0, ch - 52.0, x0 + 180.0, ch - 16.0), x, y) {
        let id = st.sel;
        st.contacts.retain(|c| c.id != id);
        st.sel = st.contacts.first().map(|c| c.id).unwrap_or(-1);
        st.edit_field = -1;
        st.save();
        invalidate();
        return;
    }
    if in_rect(&rect(x0 + 196.0, ch - 52.0, x0 + 376.0, ch - 16.0), x, y) {
        let sel = st.sel;
        drop(st);
        if export_vcf(Some(sel)).is_some() {
            invalidate();
        }
        return;
    }
    if in_rect(&rect(x0 + 392.0, ch - 52.0, x0 + 572.0, ch - 16.0), x, y) {
        drop(st);
        if let Some(n) = import_vcf() {
            let msg = format!("{} contatos importados.", n);
            let wmsg = wide_z(&msg);
            let wtitle = wide_z("Contatos");
            unsafe {
                let _ = MessageBoxW(hwnd(), PCWSTR(wmsg.as_ptr()), PCWSTR(wtitle.as_ptr()), MB_OK | MB_ICONINFORMATION);
            }
            invalidate();
        }
        return;
    }
    let mut hit = -1;
    for (idx, _, r) in field_rects(cw) {
        if in_rect(&r, x, y) {
            hit = idx as i32;
        }
    }
    st.edit_field = hit;
    invalidate();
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
        return;
    }
    if st.edit_field >= 0 {
        let f = st.edit_field as usize;
        let sel = st.sel;
        if let Some(ct) = st.contacts.iter_mut().find(|c| c.id == sel) {
            match c {
                '\r' => {
                    st.edit_field = if f + 1 < 7 { f as i32 + 1 } else { -1 };
                }
                '\u{8}' => {
                    field_mut(ct, f).pop();
                }
                '\t' => {
                    st.edit_field = if f + 1 < 7 { f as i32 + 1 } else { -1 };
                }
                c if !c.is_control() => field_mut(ct, f).push(c),
                _ => {}
            }
            st.save();
        }
        invalidate();
    }
}

fn on_keydown(vk: u32) {
    let st = state();
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    if ctrl && vk == b'I' as u32 {
        drop(st);
        if import_vcf().is_some() {
            invalidate();
        }
        return;
    }
    if ctrl && vk == b'E' as u32 {
        drop(st);
        let _ = export_vcf(None);
        return;
    }
    match vk {
        0x1B => {
            st.edit_field = -1;
            st.search_focus = false;
            st.search.clear();
        }
        _ => return,
    }
    invalidate();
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
            contacts: Vec::new(),
            next_id: 1,
            sel: -1,
            search: String::new(),
            search_focus: false,
            edit_field: -1,
            scroll: 0.0,
        };
        st.load();
        if let Some(c) = st.contacts.first() {
            st.sel = c.id;
        }
        *g_cell().get() = Some(st);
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
            WM_MOUSEWHEEL => {
                if has_state() {
                    let delta = ((wparam.0 as u32 >> 16) as u16 as i16) as i32;
                    let st = state();
                    st.scroll = (st.scroll - delta as f32 * 0.5).max(0.0);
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
                    on_keydown(wparam.0 as u32);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
