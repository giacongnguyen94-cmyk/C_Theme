#![windows_subsystem = "windows"]

//! C_Theme Notas (Notes) — notes app with folders and a text editor.
//!
//! Port of `src/notas/main.cpp` (window, sidebar, note list, editor
//! canvas) with the store in `dados.rs` (`src/notas/dados.cpp`) and
//! the editor in `editor.rs` (`src/notas/editor.cpp`). Win32 window +
//! Direct2D scene: folder sidebar, note list with search, editor
//! pane with title field, caret, undo/redo (Ctrl+Z / Ctrl+Y) and
//! auto-save to `%APPDATA%\Shell\notas.txt`.
//!
//! Gaps vs the original (kept honest, not faked):
//! - The editor is plain text: rich-text styles, lists, tables,
//!   checklists, highlights, attachments and AI actions from
//!   `editor.cpp` are not ported — see `editor::apply_style`.
//! - No sketch/drawing canvas, no gallery view, no drag-and-drop
//!   between folders, no rename sheet: folders are created with
//!   "+ Nova Pasta" and notes move via the folder row click in the
//!   note list header (not implemented — notes keep their folder).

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

mod dados;
mod editor;

use dados::{NFolder, Note};
use editor::Editor;

const CLASS_NAME: PCWSTR = w!("CThemeNotas");
const WINDOW_TITLE: PCWSTR = w!("Notas");
const WIDTH: i32 = 1024;
const HEIGHT: i32 = 640;

const SIDE_W: f32 = 214.0;
const LIST_W: f32 = 300.0;

fn fmt_when(mins: i64) -> String {
    let days = mins.div_euclid(1440);
    let tod = mins.rem_euclid(1440);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yy = if m <= 2 { y + 1 } else { y };
    format!("{:02}/{:02}/{} {:02}:{:02}", d, m, yy, tod / 60, tod % 60)
}

struct UiState {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, bool, bool), IDWriteTextFormat>,
    folders: Vec<NFolder>,
    notes: Vec<Note>,
    folder: String,
    sel: i32,
    ed: Editor,
    search: String,
    search_focus: bool,
    title_focus: bool,
    scroll_list: f32,
    caret_on: bool,
}

impl UiState {
    fn shown(&self) -> Vec<Note> {
        let q = self.search.to_lowercase();
        let mut v: Vec<Note> = self
            .notes
            .iter()
            .filter(|n| {
                n.folder == self.folder
                    && (q.is_empty()
                        || n.title.to_lowercase().contains(&q)
                        || n.body_text().to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        v.sort_by(|a, b| b.modified.cmp(&a.modified));
        v
    }
    fn selected_mut(&mut self) -> Option<&mut Note> {
        let sel = self.sel;
        self.notes.iter_mut().find(|n| n.id == sel)
    }
    fn flush_editor(&mut self) {
        let UiState { ed, notes, folders, sel, .. } = self;
        if ed.is_dirty() {
            if let Some(n) = notes.iter_mut().find(|n| n.id == *sel) {
                ed.current(n);
                n.modified = dados::now_minutes();
            }
            ed.clear_dirty();
            dados::save_all(folders, notes);
        }
    }
    fn select(&mut self, id: i32) {
        self.flush_editor();
        self.sel = id;
        if let Some(n) = self.notes.iter().find(|n| n.id == id) {
            self.ed.set_note(n);
        }
        self.title_focus = false;
    }
    fn save(&self) {
        dados::save_all(&self.folders, &self.notes);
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
    unsafe { (*g_cell().get()).as_mut().expect("notas ui not initialised") }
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
fn text_format(st: &mut UiState, size: f32, bold: bool, mono: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, bold, mono);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
    let family = if mono { w!("Consolas") } else { w!("Segoe UI") };
    let f = unsafe {
        st.dw.CreateTextFormat(
            family,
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
    mono: bool,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
    valign: DWRITE_PARAGRAPH_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, bold, mono) else { return };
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
/// Width of `text` in the editor's mono font (for caret placement).
fn text_width(st: &mut UiState, text: &str, size: f32) -> f32 {
    let Some(fmt) = text_format(st, size, false, true) else { return 0.0 };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let Ok(layout) = (unsafe { st.dw.CreateTextLayout(&utf16, &fmt, 10000.0, 100.0) }) else {
        return 0.0;
    };
    let mut m = DWRITE_TEXT_METRICS::default();
    let _ = unsafe { layout.GetMetrics(&mut m) };
    m.width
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
    list_bg: D2D1_COLOR_F,
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    sel: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    chip_bg: D2D1_COLOR_F,
    yellow: D2D1_COLOR_F,
}
fn pal() -> Pal {
    Pal {
        bg: rgb(255, 255, 255),
        side: rgb(246, 246, 248),
        list_bg: rgb(250, 250, 252),
        text: rgb(28, 28, 30),
        sub: rgba(0, 0, 0, 0.55),
        line: rgba(0, 0, 0, 0.10),
        sel: rgba(255, 204, 0, 0.25),
        accent: rgb(10, 132, 255),
        chip_bg: rgb(255, 255, 255),
        yellow: rgb(255, 204, 0),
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
    draw_folders(&rt, st, ch, &p);
    draw_list(&rt, st, ch, &p);
    draw_editor(&rt, st, cw, ch, &p);
    let _ = unsafe { rt.EndDraw(None, None) };
}

fn draw_folders(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    fill_rect(rt, &rect(0.0, 0.0, SIDE_W, ch), &p.side);
    draw_line(rt, SIDE_W, 0.0, SIDE_W, ch, &p.line, 1.0);
    draw_text(rt, st, "Pastas", &rect(16.0, 12.0, SIDE_W - 12.0, 40.0), 15.0, true, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let mut y = 48.0;
    let folders = st.folders.clone();
    for f in &folders {
        let r = rect(8.0, y, SIDE_W - 8.0, y + 32.0);
        if st.folder == f.name {
            fill_rounded(rt, &r, 7.0, &p.sel);
        }
        let n = st.notes.iter().filter(|n| n.folder == f.name).count();
        draw_text(rt, st, &f.name, &rect(20.0, y, SIDE_W - 48.0, y + 32.0), 13.0, st.folder == f.name, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        draw_text(rt, st, &n.to_string(), &rect(SIDE_W - 48.0, y, SIDE_W - 16.0, y + 32.0), 12.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        y += 34.0;
    }
    let ar = rect(12.0, y + 6.0, SIDE_W - 12.0, y + 34.0);
    draw_text(rt, st, "+ Nova Pasta", &ar, 13.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

fn draw_list(rt: &ID2D1HwndRenderTarget, st: &mut UiState, ch: f32, p: &Pal) {
    let x0 = SIDE_W;
    fill_rect(rt, &rect(x0, 0.0, x0 + LIST_W, ch), &p.list_bg);
    draw_line(rt, x0 + LIST_W, 0.0, x0 + LIST_W, ch, &p.line, 1.0);
    let sr = rect(x0 + 12.0, 12.0, x0 + LIST_W - 12.0, 40.0);
    fill_rounded(rt, &sr, 7.0, &p.chip_bg);
    draw_rounded(rt, &sr, 7.0, &p.line, 1.0);
    let q = if st.search.is_empty() { "Buscar".to_string() } else { st.search.clone() };
    draw_text(rt, st, &q, &rect(x0 + 24.0, 12.0, x0 + LIST_W - 20.0, 40.0), 13.0, false, false, if st.search.is_empty() { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    let list = st.shown();
    let mut y = 52.0 - st.scroll_list;
    if list.is_empty() {
        draw_text(rt, st, "Nenhuma Nota", &rect(x0 + 16.0, y, x0 + LIST_W - 16.0, y + 24.0), 13.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    for n in &list {
        if y > ch - 60.0 {
            break;
        }
        if y + 64.0 >= 52.0 {
            let r = rect(x0 + 8.0, y, x0 + LIST_W - 8.0, y + 64.0);
            if st.sel == n.id {
                fill_rounded(rt, &r, 8.0, &p.sel);
            }
            let title = if n.title.is_empty() { "Sem Título".to_string() } else { n.title.clone() };
            draw_text(rt, st, &title, &rect(x0 + 20.0, y + 6.0, x0 + LIST_W - 16.0, y + 28.0), 14.0, true, false, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &fmt_when(n.modified), &rect(x0 + 20.0, y + 28.0, x0 + LIST_W - 16.0, y + 46.0), 11.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            draw_text(rt, st, &n.preview(), &rect(x0 + 20.0, y + 44.0, x0 + LIST_W - 16.0, y + 62.0), 12.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        y += 66.0;
    }
    let nr = rect(x0 + 12.0, ch - 44.0, x0 + LIST_W - 12.0, ch - 12.0);
    fill_rounded(rt, &nr, 7.0, &p.yellow);
    draw_text(rt, st, "+ Nova Nota", &nr, 13.0, true, false, &rgb(0, 0, 0), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
}

fn draw_editor(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, p: &Pal) {
    let x0 = SIDE_W + LIST_W;
    let Some(n) = st.notes.iter().find(|n| n.id == st.sel).cloned() else {
        draw_text(rt, st, "Nenhuma Nota Selecionada", &rect(x0, 0.0, cw, ch), 16.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        return;
    };
    // title
    let tr = rect(x0 + 28.0, 16.0, cw - 120.0, 56.0);
    let title = if n.title.is_empty() && !st.title_focus { "Título".to_string() } else { n.title.clone() };
    draw_text(rt, st, &title, &tr, 24.0, true, false, if n.title.is_empty() && !st.title_focus { &p.sub } else { &p.text }, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    if st.title_focus {
        draw_line(rt, tr.left, tr.bottom, tr.right, tr.bottom, &p.accent, 1.5);
    }
    // delete button
    let dr = rect(cw - 108.0, 20.0, cw - 16.0, 52.0);
    fill_rounded(rt, &dr, 7.0, &rgba(255, 69, 58, 0.12));
    draw_text(rt, st, "Apagar", &dr, 12.0, true, false, &rgb(255, 69, 58), DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_text(rt, st, &fmt_when(n.modified), &rect(x0 + 28.0, 58.0, cw - 16.0, 78.0), 11.0, false, false, &p.sub, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    draw_line(rt, x0 + 28.0, 84.0, cw - 28.0, 84.0, &p.line, 1.0);
    // body lines (mono)
    let line_h = 22.0;
    let mut y = 96.0;
    let start = st.ed.scroll;
    let end = (start + ((ch - 96.0) / line_h) as usize + 1).min(st.ed.lines.len());
    for i in start..end {
        let line = st.ed.lines[i].clone();
        draw_text(rt, st, &line, &rect(x0 + 28.0, y, cw - 28.0, y + line_h), 14.0, false, true, &p.text, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        y += line_h;
    }
    // caret
    if st.caret_on && !st.title_focus {
        let cl = st.ed.caret_line;
        if cl >= start && cl < end {
            let cy = 96.0 + (cl - start) as f32 * line_h;
            let prefix: String = st.ed.lines[cl].chars().take(st.ed.lines[cl][..st.ed.caret_col].chars().count()).collect();
            let cx = x0 + 28.0 + text_width(st, &prefix, 14.0);
            fill_rect(rt, &rect(cx, cy + 2.0, cx + 2.0, cy + line_h - 2.0), &p.accent);
        }
    }
}

fn mouse_xy(lparam: LPARAM) -> (f32, f32) {
    let v = lparam.0 as u32;
    (((v & 0xffff) as u16 as i16) as f32, (((v >> 16) & 0xffff) as u16 as i16) as f32)
}

fn on_click(x: f32, y: f32) {
    let st = state();
    let (cw, ch) = client_size(hwnd());
    st.search_focus = false;
    st.title_focus = false;
    if x < SIDE_W {
        let mut fy = 48.0;
        for i in 0..st.folders.len() {
            if in_rect(&rect(8.0, fy, SIDE_W - 8.0, fy + 32.0), x, y) {
                st.folder = st.folders[i].name.clone();
                st.sel = -1;
                st.scroll_list = 0.0;
                if let Some(n) = st.shown().first() {
                    let id = n.id;
                    st.select(id);
                }
                invalidate();
                return;
            }
            fy += 34.0;
        }
        if in_rect(&rect(12.0, fy + 6.0, SIDE_W - 12.0, fy + 34.0), x, y) {
            let name = format!("Nova Pasta {}", st.folders.len() + 1);
            st.folders.push(NFolder { name: name.clone() });
            st.folder = name;
            st.save();
        }
        invalidate();
        return;
    }
    let x0 = SIDE_W;
    if x < x0 + LIST_W {
        if in_rect(&rect(x0 + 12.0, 12.0, x0 + LIST_W - 12.0, 40.0), x, y) {
            st.search_focus = true;
            invalidate();
            return;
        }
        if in_rect(&rect(x0 + 12.0, ch - 44.0, x0 + LIST_W - 12.0, ch - 12.0), x, y) {
            let folder = st.folder.clone();
            let id = dados::new_note(&mut st.notes, &folder);
            st.save();
            st.select(id);
            st.title_focus = true;
            invalidate();
            return;
        }
        let list = st.shown();
        let mut ly = 52.0 - st.scroll_list;
        for n in &list {
            if in_rect(&rect(x0 + 8.0, ly, x0 + LIST_W - 8.0, ly + 64.0), x, y) {
                let id = n.id;
                st.select(id);
                invalidate();
                return;
            }
            ly += 66.0;
        }
        invalidate();
        return;
    }
    // editor area
    if in_rect(&rect(cw - 108.0, 20.0, cw - 16.0, 52.0), x, y) {
        let id = st.sel;
        st.flush_editor();
        dados::delete_note_file(&st.folders, &mut st.notes, id);
        st.sel = -1;
        if let Some(n) = st.shown().first() {
            let nid = n.id;
            st.select(nid);
        }
        invalidate();
        return;
    }
    let ex0 = SIDE_W + LIST_W;
    if in_rect(&rect(ex0 + 28.0, 16.0, cw - 120.0, 56.0), x, y) {
        st.title_focus = true;
        invalidate();
        return;
    }
    if y >= 96.0 {
        let line_h = 22.0;
        let line = st.ed.scroll + ((y - 96.0) / line_h) as usize;
        // estimate char column from x using mono advance
        let rel = (x - (ex0 + 28.0)).max(0.0);
        let approx = (rel / 8.4) as usize;
        st.ed.click(line, approx);
        st.caret_on = true;
        invalidate();
    }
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
    if st.title_focus {
        let mut done = false;
        if let Some(n) = st.selected_mut() {
            match c {
                '\r' => done = true,
                '\u{8}' => {
                    n.title.pop();
                }
                c if !c.is_control() => n.title.push(c),
                _ => {}
            }
            n.modified = dados::now_minutes();
        }
        if done {
            st.title_focus = false;
        }
        st.save();
        invalidate();
        return;
    }
    match c {
        '\u{1a}' => {
            st.ed.undo();
        }
        '\u{19}' => {
            st.ed.redo();
        }
        _ => {
            st.ed.on_char(c);
        }
    }
    if st.ed.is_dirty() {
        let id = st.sel;
        if let Some(n) = st.notes.iter_mut().find(|n| n.id == id) {
            st.ed.current(n);
            n.modified = dados::now_minutes();
        }
        st.ed.clear_dirty();
        st.save();
    }
    st.caret_on = true;
    invalidate();
}

fn on_keydown(vk: u32) {
    let st = state();
    match vk {
        0x1B => {
            st.title_focus = false;
            st.search_focus = false;
            st.search.clear();
        }
        _ => {
            st.ed.on_key(vk, false);
        }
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
        let (folders, notes) = dados::load();
        let mut st = UiState {
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            folders,
            notes,
            folder: "Notas".to_string(),
            sel: -1,
            ed: Editor::new(),
            search: String::new(),
            search_focus: false,
            title_focus: false,
            scroll_list: 0.0,
            caret_on: true,
        };
        if let Some(n) = st.shown().first() {
            let id = n.id;
            st.select(id);
        }
        *g_cell().get() = Some(st);
        let _ = SetTimer(hwnd0, 1, 530, None);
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
                    state().flush_editor();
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
            WM_TIMER => {
                if has_state() {
                    let st = state();
                    st.caret_on = !st.caret_on;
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
                    let (x, y) = (0.0f32, 0.0f32);
                    let _ = (x, y);
                    // wheel over the editor scrolls the editor, else the list
                    let mut pt = POINT { x: 0, y: 0 };
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    if (pt.x as f32) > SIDE_W + LIST_W {
                        st.ed.wheel(delta / 120);
                    } else {
                        st.scroll_list = (st.scroll_list - delta as f32 * 0.5).max(0.0);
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
                    on_keydown(wparam.0 as u32);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
