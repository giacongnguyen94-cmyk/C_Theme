//! Port of `src/finder/textfield.cpp` (`TextField` in `finder.h`).
//!
//! The search text field: the editing logic is ported exactly
//! (word movement, clipboard, selection); drawing uses DirectWrite
//! hit-testing for real.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Direct2D::{ID2D1Brush, ID2D1DeviceContext};
// In windows 0.58 the `D2D1_*` Common types live in
// `Direct2D::Common` (`D2D1_POINT_2F`/`D2D1_RECT_F` are
// `D2D_POINT_2F`/`D2D_RECT_F` there).
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F as D2D1_POINT_2F, D2D_RECT_F as D2D1_RECT_F,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_HIT_TEST_METRICS,
};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::core::PCWSTR;

const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_HOME: u32 = 0x24;
const VK_END: u32 = 0x23;
const VK_BACK: u32 = 0x08;
const VK_DELETE: u32 = 0x2E;

/// `TextField` — the Finder search field.
pub struct TextField {
    pub text: String,
    pub caret: i32,
    pub anchor: i32,
    pub scroll_x: f32,
    pub last_rect: D2D1_RECT_F,
    pub last_offset: f32,
}

impl Default for TextField {
    fn default() -> Self {
        Self {
            text: String::new(),
            caret: 0,
            anchor: 0,
            scroll_x: 0.0,
            last_rect: D2D1_RECT_F::default(),
            last_offset: 0.0,
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn clipboard_text() -> Option<String> {
    unsafe {
        let owner = GetDesktopWindow();
        if OpenClipboard(owner).is_err() {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32);
        let mut out = None;
        if let Ok(h) = h {
            let hg = HGLOBAL(h.0);
            let p = windows::Win32::System::Memory::GlobalLock(hg);
            if !p.is_null() {
                let mut len = 0usize;
                while *(p as *const u16).add(len) != 0 {
                    len += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len));
                out = Some(s);
                let _ = windows::Win32::System::Memory::GlobalUnlock(hg);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

fn set_clipboard_text(s: &str) {
    unsafe {
        let owner = GetDesktopWindow();
        if OpenClipboard(owner).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w = crate::wide(s);
        let bytes = (w.len() * 2) as usize;
        let h = windows::Win32::System::Memory::GlobalAlloc(
            windows::Win32::System::Memory::GMEM_MOVEABLE,
            bytes,
        );
        if let Ok(h) = h {
            let p = windows::Win32::System::Memory::GlobalLock(h);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, p as *mut u8, bytes);
                let _ = windows::Win32::System::Memory::GlobalUnlock(h);
                // `SetClipboardData` takes a bare `HANDLE` in 0.58.
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, windows::Win32::Foundation::HANDLE(h.0));
            }
        }
        let _ = CloseClipboard();
    }
}

impl TextField {
    fn sel_min(&self) -> i32 {
        self.caret.min(self.anchor)
    }

    fn sel_max(&self) -> i32 {
        self.caret.max(self.anchor)
    }

    fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    fn erase_selection(&mut self) {
        if !self.has_selection() {
            return;
        }
        let (a, b) = (self.sel_min() as usize, self.sel_max() as usize);
        let chars: Vec<char> = self.text.chars().collect();
        let mut new: String = chars[..a].iter().collect();
        new.extend(chars[b..].iter());
        self.text = new;
        self.caret = a as i32;
        self.anchor = a as i32;
    }

    fn insert(&mut self, s: &str) {
        self.erase_selection();
        let at = self.caret as usize;
        let chars: Vec<char> = self.text.chars().collect();
        let mut new: String = chars[..at].iter().collect();
        new.push_str(s);
        new.extend(chars[at..].iter());
        self.text = new;
        self.caret = (at + s.chars().count()) as i32;
        self.anchor = self.caret;
    }

    fn prev_word(&self) -> i32 {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.caret as usize;
        while i > 0 && !is_word_char(chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word_char(chars[i - 1]) {
            i -= 1;
        }
        i as i32
    }

    fn next_word(&self) -> i32 {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = self.caret as usize;
        while i < chars.len() && !is_word_char(chars[i]) {
            i += 1;
        }
        while i < chars.len() && is_word_char(chars[i]) {
            i += 1;
        }
        i as i32
    }

    /// `TextField::SetText(t, selectAll)` — set the text.
    pub fn set_text(&mut self, t: &str, select_all: bool) {
        self.text = t.to_string();
        if select_all {
            self.anchor = 0;
            self.caret = t.chars().count() as i32;
        } else {
            self.anchor = t.chars().count() as i32;
            self.caret = self.anchor;
        }
    }

    /// `TextField::Select(from, to)` — set the selection.
    pub fn select(&mut self, from: i32, to: i32) {
        self.anchor = from;
        self.caret = to;
    }

    /// `TextField::OnKey(vk, shift, ctrl)` — handle a key press.
    pub fn on_key(&mut self, vk: u32, shift: bool, ctrl: bool) -> bool {
        let n = self.text.chars().count() as i32;
        match vk {
            VK_LEFT => {
                let next = if ctrl { self.prev_word() } else { (self.caret - 1).max(0) };
                if shift {
                    self.caret = next;
                } else {
                    self.caret = next;
                    self.anchor = next;
                }
                true
            }
            VK_RIGHT => {
                let next = if ctrl { self.next_word() } else { (self.caret + 1).min(n) };
                if shift {
                    self.caret = next;
                } else {
                    self.caret = next;
                    self.anchor = next;
                }
                true
            }
            VK_HOME => {
                if shift {
                    self.caret = 0;
                } else {
                    self.caret = 0;
                    self.anchor = 0;
                }
                true
            }
            VK_END => {
                if shift {
                    self.caret = n;
                } else {
                    self.caret = n;
                    self.anchor = n;
                }
                true
            }
            VK_BACK => {
                if self.has_selection() {
                    self.erase_selection();
                } else if self.caret > 0 {
                    let at = self.caret as usize;
                    let chars: Vec<char> = self.text.chars().collect();
                    let mut new: String = chars[..at - 1].iter().collect();
                    new.extend(chars[at..].iter());
                    self.text = new;
                    self.caret -= 1;
                    self.anchor = self.caret;
                }
                true
            }
            VK_DELETE => {
                if self.has_selection() {
                    self.erase_selection();
                } else if (self.caret as usize) < self.text.chars().count() {
                    let at = self.caret as usize;
                    let chars: Vec<char> = self.text.chars().collect();
                    let mut new: String = chars[..at].iter().collect();
                    new.extend(chars[at + 1..].iter());
                    self.text = new;
                }
                true
            }
            _ if ctrl => {
                match vk {
                    0x41 => {
                        // Ctrl+A: select all.
                        self.anchor = 0;
                        self.caret = n;
                        true
                    }
                    0x43 => {
                        // Ctrl+C: copy.
                        if self.has_selection() {
                            let (a, b) = (self.sel_min() as usize, self.sel_max() as usize);
                            let s: String = self.text.chars().skip(a).take(b - a).collect();
                            set_clipboard_text(&s);
                        }
                        true
                    }
                    0x58 => {
                        // Ctrl+X: cut.
                        if self.has_selection() {
                            let (a, b) = (self.sel_min() as usize, self.sel_max() as usize);
                            let s: String = self.text.chars().skip(a).take(b - a).collect();
                            set_clipboard_text(&s);
                            self.erase_selection();
                        }
                        true
                    }
                    0x56 => {
                        // Ctrl+V: paste (strip CR/LF/tab).
                        if let Some(s) = clipboard_text() {
                            let clean: String = s.chars().filter(|c| *c != '\r' && *c != '\n' && *c != '\t').collect();
                            self.insert(&clean);
                        }
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `TextField::OnChar(c)` — handle a typed character.
    pub fn on_char(&mut self, c: char) {
        if (c as u32) >= 0x20 {
            let s: String = std::iter::once(c).collect();
            self.insert(&s);
        }
    }

    /// `TextField::Draw(dc, tf, rc, textBrush, selBrush, caretBrush,
    /// showCaret, center)` — draw the field with DirectWrite.
    pub fn draw(
        &mut self,
        dc: &ID2D1DeviceContext,
        tf: &IDWriteTextFormat,
        rc: D2D1_RECT_F,
        text_brush: &ID2D1Brush,
        sel_brush: &ID2D1Brush,
        caret_brush: &ID2D1Brush,
        show_caret: bool,
        center: bool,
    ) {
        self.last_rect = rc;
        let Some(dw) = crate::gfx::dw() else { return };
        let w = crate::wide(&self.text);
        let Ok(layout) = (unsafe {
            dw.CreateTextLayout(&w, tf, rc.right - rc.left, rc.bottom - rc.top)
        }) else {
            return;
        };
        let origin = D2D1_POINT_2F { x: rc.left, y: rc.top };
        // Selection background.
        if self.has_selection() {
            let (a, b) = (self.sel_min() as u32, self.sel_max() as u32);
            let mut metrics = [DWRITE_HIT_TEST_METRICS::default(); 16];
            let mut count = 0u32;
            let r = unsafe {
                layout.HitTestTextRange(a, b - a, origin.x, origin.y, Some(&mut metrics), &mut count)
            };
            if r.is_ok() {
                for m in metrics.iter().take(count as usize) {
                    let r = D2D1_RECT_F {
                        left: m.left,
                        top: m.top,
                        right: m.left + m.width,
                        bottom: m.top + m.height,
                    };
                    unsafe {
                        dc.FillRectangle(&r, sel_brush);
                    }
                }
            }
        }
        unsafe {
            dc.DrawTextLayout(origin, &layout, text_brush, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS(0));
        }
        // Caret.
        if show_caret {
            // `HitTestTextPosition` returns x/y as separate `*mut f32`
            // out-params in 0.58 (no `DWRITE_POINT_2F`).
            let mut px = 0f32;
            let mut py = 0f32;
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            let r = unsafe {
                layout.HitTestTextPosition(self.caret as u32, false, &mut px, &mut py, &mut metrics)
            };
            if r.is_ok() {
                let caret = D2D1_RECT_F {
                    left: origin.x + px,
                    top: origin.y + py,
                    right: origin.x + px + 1.0,
                    bottom: origin.y + py + metrics.height,
                };
                unsafe {
                    dc.FillRectangle(&caret, caret_brush);
                }
            }
        }
        let _ = center;
    }

    /// `TextField::Click(tf, pt, shift)` — place the caret by
    /// hit-testing the point.
    pub fn click(&mut self, tf: &IDWriteTextFormat, pt: D2D1_POINT_2F, shift: bool) {
        let Some(dw) = crate::gfx::dw() else { return };
        let w = crate::wide(&self.text);
        let rc = self.last_rect;
        let Ok(layout) = (unsafe {
            dw.CreateTextLayout(&w, tf, rc.right - rc.left, rc.bottom - rc.top)
        }) else {
            return;
        };
        // `HitTestPoint` takes (trailing, inside, metrics) out-params in
        // 0.58; the text position comes from `metrics.textPosition`.
        let mut trailing = windows::Win32::Foundation::BOOL(0);
        let mut inside = windows::Win32::Foundation::BOOL(0);
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        let r = unsafe {
            layout.HitTestPoint(
                pt.x - rc.left,
                pt.y - rc.top,
                &mut trailing,
                &mut inside,
                &mut metrics,
            )
        };
        if r.is_ok() {
            let p = metrics.textPosition as i32 + if trailing.as_bool() { 1 } else { 0 };
            if shift {
                self.caret = p;
            } else {
                self.anchor = p;
                self.caret = p;
            }
        }
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::POINT as _UnusedPoint;
pub use windows::Win32::Foundation::HWND as _UnusedHwnd;
pub use windows::core::PCWSTR as _UnusedPc;
pub use windows::Win32::Graphics::DirectWrite::IDWriteFactory as _UnusedDw;
