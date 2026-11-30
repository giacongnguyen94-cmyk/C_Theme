// c-theme-terminal — macOS-style terminal emulator (ConPTY + PowerShell/cmd).
//
// Port of `src/terminal/main.cpp` (948 lines). The window is frameless
// (custom title bar with the three traffic lights), the grid is drawn with
// Direct2D/DirectWrite, and the shell runs in a real Windows pseudo-console
// (`CreatePseudoConsole` + `CreateProcessW` with
// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`), exactly like the C++ original:
// PowerShell by default (`--cmd` switches to `cmd.exe`), `--pasta <dir>`
// sets the start directory, `--executar <comando>` runs a command inside
// PowerShell. Output arrives on a reader thread and is fed into a VT parser
// (`Screen::feed`) that understands the sequences a real shell emits
// (SGR colours incl. 256/RGB, cursor movement, erase, scroll regions,
// alternate screen, OSC 0/2 title, OSC 9;9 cwd).
//
// Honest gaps vs. the original:
// * `ampliacao` (zoom animation) and `semaforo` (traffic-light gloss) are
//   helpers from the C++ `src/shell` tree; the lights are drawn here with
//   plain ellipses and the zoom toggle is a plain maximize/restore.
// * `ctxmenu::ShowItems` (custom dark context menu) is replaced by a plain
//   Win32 popup menu with the same items.
// * The window icon (`PackIcon` loading `icones\sequoia\Terminal.png`) is
//   not ported; the class uses the default icon.
// * The C++ `terminal.log` file is not written.

#![windows_subsystem = "windows"]
#![allow(non_snake_case)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, ShellExecuteW, FOLDERID_Profile, KNOWN_FOLDER_FLAG};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::Security::SECURITY_ATTRIBUTES;

const TITLE_H: f32 = 28.0;
const PAD_X: f32 = 5.0;
const PAD_Y: f32 = 4.0;
const FONT_PT: f32 = 12.0;
const SCROLLBACK: usize = 10000;
const WM_TERM_OUTPUT: u32 = WM_APP + 1;
const WM_TERM_EXIT: u32 = WM_APP + 2;

const ANSI: [u32; 16] = [
    0x000000, 0x990000, 0x00A600, 0x999900, 0x0000B2, 0xB200B2, 0x00A6B2, 0xBFBFBF,
    0x666666, 0xE50000, 0x00D900, 0xE5E500, 0x0000FF, 0xE500E5, 0x00E5E5, 0xE5E5E5,
];
const DEF_FG: u32 = 0xF2F2F2;
const DEF_BG: u32 = 0x1E1E1E;
/// "default" colour marker: the high byte distinguishes the encoding.
const F_DEFAULT: u32 = 0xFF000000;

const A_BOLD: u8 = 1;
const A_UNDER: u8 = 2;
const A_INV: u8 = 4;
const A_ITAL: u8 = 8;
const A_DIM: u8 = 16;
const A_WIDE2: u8 = 32;

#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    fg: u32,
    bg: u32,
    attr: u8,
}
impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', fg: F_DEFAULT, bg: F_DEFAULT, attr: 0 }
    }
}
type Line = Vec<Cell>;

fn blank_line(cols: usize) -> Line {
    vec![Cell::default(); cols]
}

fn palette256(i: i32) -> u32 {
    if i < 16 {
        return ANSI[i as usize];
    }
    if i < 232 {
        let i = i - 16;
        let r = i / 36;
        let g = (i / 6) % 6;
        let b = i % 6;
        let f = |x: i32| if x == 0 { 0 } else { 55 + x * 40 };
        return ((f(r) << 16) | (f(g) << 8) | f(b)) as u32;
    }
    let v = 8 + (i - 232) * 10;
    ((v << 16) | (v << 8) | v) as u32
}

/// Resolve an encoded colour: `0xFF000000` = default, `0x01xxxxxx` = palette
/// index, `0x02xxxxxx` = RGB, otherwise a plain ANSI 0..15 index.
fn resolve(c: u32, fg: bool) -> u32 {
    if c == F_DEFAULT {
        return if fg { DEF_FG } else { DEF_BG };
    }
    if (c & 0xFF000000) == 0x02000000 {
        return c & 0xFFFFFF;
    }
    if (c & 0xFF000000) == 0x01000000 {
        return palette256((c & 255) as i32);
    }
    ANSI[(c & 15) as usize]
}

fn char_width(ch: char) -> usize {
    let cp = ch as u32;
    match cp {
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1FAFF
        | 0x20000..=0x2FFFF => 2,
        _ => 1,
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.' || ch == '/'
}

#[derive(Clone, Copy, PartialEq)]
enum Parse {
    Ground,
    Esc,
    Csi,
    Osc,
    OscEsc,
    Charset,
}

struct Screen {
    cols: usize,
    rows: usize,
    main: Vec<Line>,
    alt: Vec<Line>,
    use_alt: bool,
    history: VecDeque<Line>,
    cx: usize,
    cy: usize,
    saved_x: usize,
    saved_y: usize,
    pending_wrap: bool,
    cursor_visible: bool,
    auto_wrap: bool,
    app_cursor: bool,
    bracketed_paste: bool,
    top: usize,
    bottom: usize,
    pen: Cell,
    title: String,
    cwd: String,
    // VT parser state.
    parse: Parse,
    csi_params: Vec<i32>,
    csi_cur: i32,
    csi_private: bool,
    csi_inter: u8,
    osc_buf: Vec<u8>,
    utf8_buf: Vec<u8>,
    /// Replies the shell asked for (DSR / DA); drained by the UI thread.
    reply: Vec<u8>,
}

impl Screen {
    fn new(cols: usize, rows: usize) -> Self {
        Screen {
            cols,
            rows,
            main: vec![blank_line(cols); rows],
            alt: vec![blank_line(cols); rows],
            use_alt: false,
            history: VecDeque::new(),
            cx: 0,
            cy: 0,
            saved_x: 0,
            saved_y: 0,
            pending_wrap: false,
            cursor_visible: true,
            auto_wrap: true,
            app_cursor: false,
            bracketed_paste: false,
            top: 0,
            bottom: rows.saturating_sub(1),
            pen: Cell::default(),
            title: String::new(),
            cwd: String::new(),
            parse: Parse::Ground,
            csi_params: Vec::new(),
            csi_cur: -1,
            csi_private: false,
            csi_inter: 0,
            osc_buf: Vec::new(),
            utf8_buf: Vec::new(),
            reply: Vec::new(),
        }
    }

    fn buf(&mut self) -> &mut Vec<Line> {
        if self.use_alt { &mut self.alt } else { &mut self.main }
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        if cols == self.cols && rows == self.rows {
            return;
        }
        for ln in self.main.iter_mut().chain(self.alt.iter_mut()) {
            ln.resize(cols, Cell::default());
        }
        self.main.resize_with(rows, || blank_line(cols));
        self.alt.resize_with(rows, || blank_line(cols));
        self.cols = cols;
        self.rows = rows;
        self.bottom = rows.saturating_sub(1);
        self.top = 0;
        self.cx = self.cx.min(cols.saturating_sub(1));
        self.cy = self.cy.min(rows.saturating_sub(1));
    }

    fn scroll_up(&mut self, n: usize) {
        let n = n.min(self.bottom.saturating_sub(self.top) + 1);
        for _ in 0..n {
            let top = self.top;
            let line = if top == 0 && !self.use_alt {
                let l = self.buf()[top].clone();
                self.history.push_back(l);
                if self.history.len() > SCROLLBACK {
                    self.history.pop_front();
                }
                blank_line(self.cols)
            } else {
                blank_line(self.cols)
            };
            let (top, bottom) = (self.top, self.bottom);
            let b = self.buf();
            b.remove(top);
            b.insert(bottom, line);
        }
    }

    fn scroll_down(&mut self, n: usize) {
        let n = n.min(self.bottom.saturating_sub(self.top) + 1);
        for _ in 0..n {
            let (top, bottom, cols) = (self.top, self.bottom, self.cols);
            let b = self.buf();
            b.remove(bottom);
            b.insert(top, blank_line(cols));
        }
    }

    fn line_feed(&mut self) {
        self.pending_wrap = false;
        if self.cy == self.bottom {
            self.scroll_up(1);
        } else if self.cy + 1 < self.rows {
            self.cy += 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        if self.pending_wrap {
            if self.auto_wrap {
                self.cx = 0;
                self.line_feed();
            }
            self.pending_wrap = false;
        }
        if ch == '\n' {
            self.line_feed();
            return;
        }
        if ch == '\r' {
            self.cx = 0;
            return;
        }
        if ch == '\x07' || ch == '\x08' {
            if ch == '\x08' {
                self.cx = self.cx.saturating_sub(1);
            }
            return;
        }
        if ch == '\t' {
            let next = (self.cx / 8 + 1) * 8;
            self.cx = next.min(self.cols.saturating_sub(1));
            return;
        }
        if (ch as u32) < 0x20 {
            return;
        }
        let w = char_width(ch);
        if self.cx >= self.cols {
            self.cx = self.cols - 1;
        }
        let mut cell = self.pen;
        cell.ch = ch;
        let (cy, cx) = (self.cy, self.cx);
        if w == 2 && cx + 1 >= self.cols {
            self.buf()[cy][cx] = cell;
            self.pending_wrap = true;
            return;
        }
        self.buf()[cy][cx] = cell;
        if w == 2 {
            let mut cont = self.pen;
            cont.ch = ' ';
            cont.attr |= A_WIDE2;
            self.buf()[cy][cx + 1] = cont;
            self.cx += 2;
        } else {
            self.cx += 1;
        }
        if self.cx >= self.cols {
            self.cx = self.cols - 1;
            self.pending_wrap = true;
        }
    }

    fn csi_param(&self, i: usize, def: i32) -> i32 {
        match self.csi_params.get(i) {
            Some(&v) if v >= 0 => v,
            _ => def,
        }
    }

    fn apply_sgr(&mut self) {
        let mut params: Vec<i32> = self.csi_params.clone();
        if params.is_empty() {
            params.push(0);
        }
        let mut i = 0;
        while i < params.len() {
            let p = params[i];
            match p {
                0 => self.pen = Cell::default(),
                1 => self.pen.attr |= A_BOLD,
                2 => self.pen.attr |= A_DIM,
                3 => self.pen.attr |= A_ITAL,
                4 => self.pen.attr |= A_UNDER,
                7 => self.pen.attr |= A_INV,
                22 => self.pen.attr &= !(A_BOLD | A_DIM),
                23 => self.pen.attr &= !A_ITAL,
                24 => self.pen.attr &= !A_UNDER,
                27 => self.pen.attr &= !A_INV,
                30..=37 => self.pen.fg = (p - 30) as u32,
                38 => {
                    if i + 2 < params.len() && params[i + 1] == 5 {
                        self.pen.fg = 0x01000000 | (params[i + 2] as u32 & 255);
                        i += 2;
                    } else if i + 4 < params.len() && params[i + 1] == 2 {
                        self.pen.fg = 0x02000000
                            | (((params[i + 2] as u32 & 255) << 16)
                                | ((params[i + 3] as u32 & 255) << 8)
                                | (params[i + 4] as u32 & 255));
                        i += 4;
                    }
                }
                39 => self.pen.fg = F_DEFAULT,
                40..=47 => self.pen.bg = (p - 40) as u32,
                48 => {
                    if i + 2 < params.len() && params[i + 1] == 5 {
                        self.pen.bg = 0x01000000 | (params[i + 2] as u32 & 255);
                        i += 2;
                    } else if i + 4 < params.len() && params[i + 1] == 2 {
                        self.pen.bg = 0x02000000
                            | (((params[i + 2] as u32 & 255) << 16)
                                | ((params[i + 3] as u32 & 255) << 8)
                                | (params[i + 4] as u32 & 255));
                        i += 4;
                    }
                }
                49 => self.pen.bg = F_DEFAULT,
                90..=97 => self.pen.fg = (p - 90 + 8) as u32,
                100..=107 => self.pen.bg = (p - 100 + 8) as u32,
                _ => {}
            }
            i += 1;
        }
    }

    fn exec_csi(&mut self, fin: u8) {
        let p = |s: &Screen, i: usize, d: i32| s.csi_param(i, d);
        match fin {
            b'A' => self.cy = self.cy.saturating_sub(p(self, 0, 1) as usize),
            b'B' => self.cy = (self.cy + p(self, 0, 1) as usize).min(self.rows - 1),
            b'C' => {
                self.cx = (self.cx + p(self, 0, 1) as usize).min(self.cols - 1);
                self.pending_wrap = false;
            }
            b'D' => {
                self.cx = self.cx.saturating_sub(p(self, 0, 1) as usize);
                self.pending_wrap = false;
            }
            b'E' => {
                self.cy = (self.cy + p(self, 0, 1) as usize).min(self.rows - 1);
                self.cx = 0;
            }
            b'F' => {
                self.cy = self.cy.saturating_sub(p(self, 0, 1) as usize);
                self.cx = 0;
            }
            b'G' | b'`' => {
                self.cx = (p(self, 0, 1) - 1).clamp(0, self.cols as i32 - 1) as usize;
                self.pending_wrap = false;
            }
            b'H' | b'f' => {
                self.cy = (p(self, 0, 1) - 1).clamp(0, self.rows as i32 - 1) as usize;
                self.cx = (p(self, 1, 1) - 1).clamp(0, self.cols as i32 - 1) as usize;
                self.pending_wrap = false;
            }
            b'd' => {
                self.cy = (p(self, 0, 1) - 1).clamp(0, self.rows as i32 - 1) as usize;
            }
            b'J' => {
                let mode = p(self, 0, 0);
                match mode {
                    2 | 3 => {
                        let cols = self.cols;
                        for ln in self.buf().iter_mut() {
                            *ln = blank_line(cols);
                        }
                        if mode == 3 {
                            self.history.clear();
                        }
                        self.cx = 0;
                        self.cy = 0;
                    }
                    1 => {
                        for y in 0..=self.cy {
                            let upto = if y == self.cy { self.cx + 1 } else { self.cols };
                            for x in 0..upto.min(self.cols) {
                                self.buf()[y][x] = Cell::default();
                            }
                        }
                    }
                    _ => {
                        for y in self.cy..self.rows {
                            let from = if y == self.cy { self.cx } else { 0 };
                            for x in from..self.cols {
                                self.buf()[y][x] = Cell::default();
                            }
                        }
                    }
                }
                self.pending_wrap = false;
            }
            b'K' => {
                let mode = p(self, 0, 0);
                let (from, to) = match mode {
                    1 => (0, self.cx + 1),
                    2 => (0, self.cols),
                    _ => (self.cx, self.cols),
                };
                let cy = self.cy;
                for x in from..to.min(self.cols) {
                    self.buf()[cy][x] = Cell::default();
                }
            }
            b'S' => self.scroll_up(p(self, 0, 1) as usize),
            b'T' => self.scroll_down(p(self, 0, 1) as usize),
            b'X' => {
                let n = p(self, 0, 1) as usize;
                let (cy, cx, cols) = (self.cy, self.cx, self.cols);
                for x in cx..(cx + n).min(cols) {
                    self.buf()[cy][x] = Cell::default();
                }
            }
            b'@' => {
                let n = p(self, 0, 1) as usize;
                let (cy, cx, cols) = (self.cy, self.cx, self.cols);
                for _ in 0..n {
                    self.buf()[cy].remove(cols - 1);
                    self.buf()[cy].insert(cx, Cell::default());
                }
            }
            b'P' => {
                let n = p(self, 0, 1) as usize;
                let (cy, cx, cols) = (self.cy, self.cx, self.cols);
                for _ in 0..n {
                    self.buf()[cy].remove(cx.min(cols - 1));
                    self.buf()[cy].push(Cell::default());
                }
            }
            b'L' => {
                let n = p(self, 0, 1) as usize;
                let (cy, bottom, cols) = (self.cy, self.bottom, self.cols);
                for _ in 0..n {
                    self.buf().remove(bottom);
                    self.buf().insert(cy, blank_line(cols));
                }
            }
            b'M' => {
                let n = p(self, 0, 1) as usize;
                let (cy, bottom, cols) = (self.cy, self.bottom, self.cols);
                for _ in 0..n {
                    self.buf().remove(cy);
                    self.buf().insert(bottom, blank_line(cols));
                }
            }
            b'r' => {
                let top = (p(self, 0, 1) as usize).saturating_sub(1).min(self.rows - 1);
                let bottom = (p(self, 1, self.rows as i32) as usize)
                    .saturating_sub(1)
                    .min(self.rows - 1);
                if top < bottom {
                    self.top = top;
                    self.bottom = bottom;
                    self.cx = 0;
                    self.cy = 0;
                }
            }
            b's' => {
                self.saved_x = self.cx;
                self.saved_y = self.cy;
            }
            b'u' => {
                self.cx = self.saved_x.min(self.cols - 1);
                self.cy = self.saved_y.min(self.rows - 1);
                self.pending_wrap = false;
            }
            b'm' => self.apply_sgr(),
            b'c' => {
                // DA: answer "VT100 with Advanced Video Option".
                self.reply.extend_from_slice(b"\x1b[?1;2c");
            }
            b'n' => {
                if p(self, 0, 0) == 6 {
                    let s = format!("\x1b[{};{}R", self.cy + 1, self.cx + 1);
                    self.reply.extend_from_slice(s.as_bytes());
                }
            }
            b'h' | b'l' => {
                let set = fin == b'h';
                for &mode in self.csi_params.clone().iter() {
                    match (self.csi_private, mode) {
                        (true, 1) => self.app_cursor = set,
                        (true, 7) => self.auto_wrap = set,
                        (true, 25) => self.cursor_visible = set,
                        (true, 2004) => self.bracketed_paste = set,
                        (true, 47) | (true, 1047) | (true, 1049) => {
                            if set != self.use_alt {
                                self.use_alt = set;
                                if set {
                                    self.alt = vec![blank_line(self.cols); self.rows];
                                }
                                self.cx = 0;
                                self.cy = 0;
                                self.pending_wrap = false;
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn exec_osc(&mut self) {
        let text = String::from_utf8_lossy(&self.osc_buf).into_owned();
        let mut parts = text.splitn(2, ';');
        let code = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        match code {
            "0" | "2" => self.title = rest.to_string(),
            "9" => {
                // OSC 9;9;<path> — ConPTY / PowerShell prompt cwd report.
                if let Some(path) = rest.strip_prefix("9;") {
                    self.cwd = path.to_string();
                }
            }
            _ => {}
        }
    }

    fn feed_byte(&mut self, b: u8) {
        match self.parse {
            Parse::Ground => match b {
                0x1B => self.parse = Parse::Esc,
                0x07 => {}
                _ => {
                    if b < 0x20 {
                        self.put_char(b as char);
                    } else {
                        self.utf8_buf.push(b);
                        let need = if self.utf8_buf[0] >= 0xF0 {
                            4
                        } else if self.utf8_buf[0] >= 0xE0 {
                            3
                        } else if self.utf8_buf[0] >= 0xC0 {
                            2
                        } else {
                            1
                        };
                        if self.utf8_buf.len() >= need || b < 0x80 {
                            let decoded: Vec<char> = match std::str::from_utf8(&self.utf8_buf) {
                                Ok(s) => s.chars().collect(),
                                Err(_) => self.utf8_buf.last().map(|&l| vec![l as char]).unwrap_or_default(),
                            };
                            self.utf8_buf.clear();
                            for ch in decoded {
                                self.put_char(ch);
                            }
                        }
                    }
                }
            },
            Parse::Esc => {
                self.parse = Parse::Ground;
                match b {
                    b'[' => {
                        self.csi_params.clear();
                        self.csi_cur = -1;
                        self.csi_private = false;
                        self.csi_inter = 0;
                        self.parse = Parse::Csi;
                    }
                    b']' => {
                        self.osc_buf.clear();
                        self.parse = Parse::Osc;
                    }
                    b'(' | b')' | b'*' | b'+' => self.parse = Parse::Charset,
                    b'7' => {
                        self.saved_x = self.cx;
                        self.saved_y = self.cy;
                    }
                    b'8' => {
                        self.cx = self.saved_x.min(self.cols - 1);
                        self.cy = self.saved_y.min(self.rows - 1);
                    }
                    b'c' => {
                        let (cols, rows) = (self.cols, self.rows);
                        *self = Screen::new(cols, rows);
                    }
                    b'D' => self.line_feed(),
                    b'E' => {
                        self.cx = 0;
                        self.line_feed();
                    }
                    b'M' => {
                        if self.cy == self.top {
                            self.scroll_down(1);
                        } else {
                            self.cy = self.cy.saturating_sub(1);
                        }
                    }
                    _ => {}
                }
            }
            Parse::Csi => match b {
                b'0'..=b'9' => {
                    if self.csi_cur < 0 {
                        self.csi_cur = 0;
                    }
                    self.csi_cur = self.csi_cur * 10 + (b - b'0') as i32;
                }
                b';' => {
                    self.csi_params.push(self.csi_cur);
                    self.csi_cur = -1;
                }
                b'?' => self.csi_private = true,
                b' ' | b'!' | b'"' | b'#' | b'$' | b'\'' | b'%' | b'&' | b'(' | b')' | b'*' | b'+' | b',' | b'-' | b'.' | b'/' => {
                    self.csi_inter = b;
                }
                0x40..=0x7E => {
                    self.csi_params.push(self.csi_cur);
                    self.exec_csi(b);
                    self.parse = Parse::Ground;
                }
                _ => {}
            },
            Parse::Osc => match b {
                0x07 => {
                    self.exec_osc();
                    self.parse = Parse::Ground;
                }
                0x1B => self.parse = Parse::OscEsc,
                _ => self.osc_buf.push(b),
            },
            Parse::OscEsc => {
                if b == b'\\' {
                    self.exec_osc();
                }
                self.parse = Parse::Ground;
            }
            Parse::Charset => {
                self.parse = Parse::Ground;
            }
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.feed_byte(b);
        }
    }
}

// ---------- shared state ----------

struct State {
    rt: Option<ID2D1HwndRenderTarget>,
    dw: Option<IDWriteFactory>,
    tf_mono: Option<IDWriteTextFormat>,
    tf_mono_b: Option<IDWriteTextFormat>,
    tf_title: Option<IDWriteTextFormat>,
    cw: f32,
    ch: f32,
    base: f32,
    scr: Screen,
    view: usize,
    selecting: bool,
    has_sel: bool,
    sel_a: POINT,
    sel_b: POINT,
    active: bool,
    hover_lights: bool,
    shown: bool,
    cursor_on: bool,
    pc: Option<HPCON>,
    in_write: Option<HANDLE>,
    out_read: Option<HANDLE>,
    proc: Option<HANDLE>,
    is_cmd: bool,
    shell_name: String,
    run: String,
    start_dir: String,
    out_buf: Vec<u8>,
    out_posted: bool,
    hwnd_raw: isize,
    high_surrogate: u16,
}

impl State {
    fn new() -> Self {
        State {
            rt: None,
            dw: None,
            tf_mono: None,
            tf_mono_b: None,
            tf_title: None,
            cw: 7.0,
            ch: 15.0,
            base: 12.0,
            scr: Screen::new(80, 24),
            view: 0,
            selecting: false,
            has_sel: false,
            sel_a: POINT::default(),
            sel_b: POINT::default(),
            active: true,
            hover_lights: false,
            shown: false,
            cursor_on: true,
            pc: None,
            in_write: None,
            out_read: None,
            proc: None,
            is_cmd: false,
            shell_name: "powershell".to_string(),
            run: String::new(),
            start_dir: String::new(),
            out_buf: Vec::new(),
            out_posted: false,
            hwnd_raw: 0,
            high_surrogate: 0,
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();
fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}
/// All access happens on the single UI thread (plus the ConPTY reader thread,
/// which only touches `out_buf`/`out_posted` through this same mutex).
unsafe impl Send for State {}
unsafe impl Sync for State {}

fn rgb(v: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((v >> 16) & 255) as f32 / 255.0,
        g: ((v >> 8) & 255) as f32 / 255.0,
        b: (v & 255) as f32 / 255.0,
        a,
    }
}
fn colorf(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x0, top: y0, right: x1, bottom: y1 }
}
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}
fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let s = scale(hwnd);
    (r.right as f32 / s, r.bottom as f32 / s)
}

fn title_text(st: &State) -> String {
    let mut dir = st.scr.cwd.clone();
    while dir.len() > 3 && (dir.ends_with('\\') || dir.ends_with('/')) {
        dir.pop();
    }
    let name = if dir.is_empty() {
        String::new()
    } else if dir.len() <= 3 {
        dir.clone()
    } else {
        dir.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    };
    let prefix = if name.is_empty() { String::new() } else { format!("{} — ", name) };
    format!("{}{} — {}×{}", prefix, st.shell_name, st.scr.cols, st.scr.rows)
}

fn hist_count(st: &State) -> usize {
    if st.scr.use_alt { 0 } else { st.scr.history.len() }
}

fn line_at<'a>(st: &'a State, abs: usize) -> Option<&'a Line> {
    let h = hist_count(st);
    if abs < h {
        return st.scr.history.get(abs);
    }
    let abs = abs - h;
    let buf = if st.scr.use_alt { &st.scr.alt } else { &st.scr.main };
    buf.get(abs)
}

fn selected(st: &State, abs_row: usize, col: usize) -> bool {
    if !st.has_sel {
        return false;
    }
    let (mut a, mut b) = (st.sel_a, st.sel_b);
    if a.y > b.y || (a.y == b.y && a.x > b.x) {
        std::mem::swap(&mut a, &mut b);
    }
    let (ay, by) = (a.y as usize, b.y as usize);
    if abs_row < ay || abs_row > by {
        return false;
    }
    if abs_row == ay && col < a.x as usize {
        return false;
    }
    if abs_row == by && col >= b.x as usize {
        return false;
    }
    true
}

fn cols_for(st: &State, w: f32) -> usize {
    (((w - 2.0 * PAD_X - 6.0) / st.cw) as i32).max(20) as usize
}
fn rows_for(st: &State, h: f32) -> usize {
    (((h - TITLE_H - 2.0 * PAD_Y) / st.ch) as i32).max(5) as usize
}

fn apply_size(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    let (w, h) = client_size(hwnd);
    let c = cols_for(&st, w);
    let r = rows_for(&st, h);
    if c == st.scr.cols && r == st.scr.rows {
        return;
    }
    st.scr.resize(c, r);
    if let Some(pc) = st.pc {
        let _ = unsafe { ResizePseudoConsole(pc, COORD { X: c as i16, Y: r as i16 }) };
    }
    let t = u16s(&title_text(&st));
    drop(st);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(t.as_ptr()));
    }
}

fn send_bytes(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let st = state().lock().unwrap();
    if let Some(h) = st.in_write {
        let mut written = 0u32;
        let _ = unsafe { WriteFile(h, Some(bytes), Some(&mut written), None) };
    }
}
fn send_str(s: &str) {
    send_bytes(s.as_bytes());
}

fn selection_text(st: &State) -> String {
    let (mut a, mut b) = (st.sel_a, st.sel_b);
    if a.y > b.y || (a.y == b.y && a.x > b.x) {
        std::mem::swap(&mut a, &mut b);
    }
    let mut out = String::new();
    for r in a.y..=b.y {
        if let Some(ln) = line_at(st, r as usize) {
            let from = if r == a.y { a.x as usize } else { 0 };
            let to = if r == b.y { b.x as usize } else { ln.len() };
            let mut line = String::new();
            for c in from..to.min(ln.len()) {
                let cl = ln[c];
                if cl.attr & A_WIDE2 != 0 {
                    continue;
                }
                line.push(cl.ch);
            }
            if r != b.y {
                while line.ends_with(' ') {
                    line.pop();
                }
            }
            out.push_str(&line);
        }
        if r != b.y {
            out.push_str("\r\n");
        }
    }
    out
}

fn copy_selection(hwnd: HWND) {
    let st = state().lock().unwrap();
    if !st.has_sel {
        return;
    }
    let t = selection_text(&st);
    drop(st);
    if t.is_empty() {
        return;
    }
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let n = (t.len() + 1) * 2;
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, n) {
            let p = GlobalLock(h);
            if !p.is_null() {
                let w: Vec<u16> = t.encode_utf16().chain(std::iter::once(0)).collect();
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const c_void, p, n);
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(h.0));
            }
        }
        let _ = CloseClipboard();
    }
}

fn paste(hwnd: HWND) {
    let text = unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let mut t = String::new();
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            if !h.0.is_null() {
                let p = GlobalLock(HGLOBAL(h.0));
                if !p.is_null() {
                    let mut len = 0;
                    let u = p as *const u16;
                    while *u.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(u, len);
                    t = String::from_utf16_lossy(slice);
                    let _ = GlobalUnlock(HGLOBAL(h.0));
                }
            }
        }
        let _ = CloseClipboard();
        t
    };
    if text.is_empty() {
        return;
    }
    let mut clean = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' && chars.peek() == Some(&'\n') {
            continue;
        }
        clean.push(if c == '\n' { '\r' } else { c });
    }
    let bracketed = state().lock().unwrap().scr.bracketed_paste;
    if bracketed {
        send_str(&format!("\x1b[200~{}\x1b[201~", clean));
    } else {
        send_str(&clean);
    }
    state().lock().unwrap().view = 0;
}

fn new_window(cmd: bool) {
    let mut exe = [0u16; 260];
    let n = unsafe { GetModuleFileNameW(None, &mut exe) };
    let exe_path = String::from_utf16_lossy(&exe[..n as usize]);
    let cwd = state().lock().unwrap().scr.cwd.clone();
    let mut args = if cmd { "--cmd".to_string() } else { String::new() };
    if !cwd.is_empty() {
        args.push_str(&format!(" --pasta \"{}\"", cwd));
    }
    let exe_w: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(exe_w.as_ptr()),
            PCWSTR(args_w.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn toggle_maximize(hwnd: HWND) {
    unsafe {
        if IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
}

// ---------- shell (ConPTY) ----------

fn start_shell(hwnd: HWND, start_dir: &str, cols: usize, rows: usize) -> bool {
    let (is_cmd, run) = {
        let st = state().lock().unwrap();
        (st.is_cmd, st.run.clone())
    };
    unsafe {
        let mut in_read = HANDLE::default();
        let mut in_write = HANDLE::default();
        let mut out_read = HANDLE::default();
        let mut out_write = HANDLE::default();
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: std::ptr::null_mut(), bInheritHandle: BOOL(0) };
        if CreatePipe(&mut in_read, &mut in_write, Some(&sa), 0).is_err()
            || CreatePipe(&mut out_read, &mut out_write, Some(&sa), 0).is_err()
        {
            return false;
        }
        let pc = match CreatePseudoConsole(COORD { X: cols as i16, Y: rows as i16 }, in_read, out_write, 0) {
            Ok(pc) => pc,
            Err(_) => {
                let _ = CloseHandle(in_read);
                let _ = CloseHandle(out_write);
                let _ = CloseHandle(in_write);
                let _ = CloseHandle(out_read);
                return false;
            }
        };
        let _ = CloseHandle(in_read);
        let _ = CloseHandle(out_write);

        let mut size: usize = 0;
        let _ = InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST::default(), 1, 0, &mut size);
        let mut attrs = vec![0u8; size];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(attrs.as_mut_ptr() as *mut c_void);
        if InitializeProcThreadAttributeList(list, 1, 0, &mut size).is_err() {
            ClosePseudoConsole(pc);
            return false;
        }
        let pc_val = pc;
        let _ = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            Some(&pc_val as *const HPCON as *const c_void),
            std::mem::size_of::<HPCON>(),
            None,
            None,
        );

        let (cmd, env_block): (String, Option<Vec<u16>>) = if is_cmd {
            // cmd.exe with a PROMPT that reports the cwd (OSC 9;9) like the
            // C++ original, built from the current environment.
            let mut block: Vec<u16> = Vec::new();
            for (k, v) in std::env::vars_os() {
                let ks = k.to_string_lossy();
                if ks.eq_ignore_ascii_case("PROMPT") {
                    continue;
                }
                let entry = format!("{}={}", ks, v.to_string_lossy());
                block.extend(entry.encode_utf16());
                block.push(0);
            }
            let pr = "PROMPT=$E]9;9;$P$E\\$P$G";
            block.extend(pr.encode_utf16());
            block.push(0);
            block.push(0);
            ("cmd.exe".to_string(), Some(block))
        } else {
            let mut c = String::from(
                "powershell.exe -NoLogo -NoExit -Command \"$__p = $function:prompt; function global:prompt { $l = $executionContext.SessionState.Path.CurrentLocation; [char]27 + ']9;9;' + $l.ProviderPath + [char]27 + '\\\\' + (& $__p) }\"",
            );
            if !run.is_empty() {
                let q: String = run.chars().flat_map(|ch| if ch == '\'' { vec!['\'', '\''] } else { vec![ch] }).collect();
                c.push_str(&format!("; Set-ExecutionPolicy -Scope Process Bypass -Force; & '{}'", q));
            }
            c.push('"');
            (c, None)
        };

        let mut cmd_w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        let mut si = STARTUPINFOEXW::default();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = list;
        let mut pi = PROCESS_INFORMATION::default();
        let dir_w: Vec<u16> = if start_dir.is_empty() {
            Vec::new()
        } else {
            start_dir.encode_utf16().chain(std::iter::once(0)).collect()
        };
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | if env_block.is_some() { CREATE_UNICODE_ENVIRONMENT } else { PROCESS_CREATION_FLAGS(0) };
        let env_ptr = env_block.as_ref().map(|b| b.as_ptr() as *const c_void);
        let ok = CreateProcessW(
            None,
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            false,
            flags,
            env_ptr,
            if dir_w.is_empty() { PCWSTR::null() } else { PCWSTR(dir_w.as_ptr()) },
            &si.StartupInfo,
            &mut pi,
        );
        let _ = DeleteProcThreadAttributeList(list);
        if ok.is_err() {
            ClosePseudoConsole(pc);
            let _ = CloseHandle(in_write);
            let _ = CloseHandle(out_read);
            return false;
        }
        let _ = CloseHandle(pi.hThread);
        {
            let mut st = state().lock().unwrap();
            st.pc = Some(pc);
            st.in_write = Some(in_write);
            st.out_read = Some(out_read);
            st.proc = Some(pi.hProcess);
            st.shell_name = if is_cmd { "cmd".to_string() } else { "powershell".to_string() };
        }
        // Reader thread: pump ConPTY output into the shared buffer.
        // (`HANDLE` is not `Send`, so the raw value crosses the thread.)
        let out_read_raw = out_read.0 as isize;
        let hwnd_raw = hwnd.0 as isize;
        std::thread::spawn(move || {
            let out_read_h = HANDLE(out_read_raw as *mut c_void);
            let mut buf = [0u8; 16384];
            loop {
                let mut n = 0u32;
                let r = unsafe { ReadFile(out_read_h, Some(&mut buf), Some(&mut n), None) };
                if r.is_err() || n == 0 {
                    break;
                }
                let mut st = state().lock().unwrap();
                st.out_buf.extend_from_slice(&buf[..n as usize]);
                if !st.out_posted {
                    st.out_posted = true;
                    let hwnd = HWND(hwnd_raw as *mut c_void);
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_TERM_OUTPUT, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
        // Waiter thread: close the window when the shell exits.
        let proc_raw = pi.hProcess.0 as isize;
        std::thread::spawn(move || {
            let proc_h = HANDLE(proc_raw as *mut c_void);
            unsafe {
                let _ = WaitForSingleObject(proc_h, INFINITE);
                let hwnd = HWND(hwnd_raw as *mut c_void);
                let _ = PostMessageW(hwnd, WM_TERM_EXIT, WPARAM(0), LPARAM(0));
            }
        });
        true
    }
}

// ---------- fonts ----------

fn pick_font(dw: &IDWriteFactory, names: &[&str], def: &str) -> String {
    unsafe {
        let mut fc: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut fc, false).is_ok() {
            if let Some(fc) = fc {
                for name in names {
                    let w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                    let mut idx = 0u32;
                    let mut exists = BOOL(0);
                    if fc.FindFamilyName(PCWSTR(w.as_ptr()), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                        return name.to_string();
                    }
                }
            }
        }
    }
    def.to_string()
}

fn make_fonts(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    let dw = match st.dw.clone() {
        Some(d) => d,
        None => return,
    };
    let mono = pick_font(&dw, &["SF Mono", "Menlo", "Cascadia Mono", "Consolas"], "Consolas");
    let ui = pick_font(&dw, &["SF Pro Text", "Inter", "Segoe UI Variable Text"], "Segoe UI");
    let mk = |dw: &IDWriteFactory, fam: &str, size: f32, weight: DWRITE_FONT_WEIGHT| -> Option<IDWriteTextFormat> {
        let fam_w: Vec<u16> = fam.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            dw.CreateTextFormat(
                PCWSTR(fam_w.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("pt-br"),
            )
            .ok()
        }
    };
    let mono_size = FONT_PT * 96.0 / 72.0;
    if let Some(f) = mk(&dw, &mono, mono_size, DWRITE_FONT_WEIGHT_NORMAL) {
        let _ = unsafe { f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
        st.tf_mono = Some(f);
    }
    if let Some(f) = mk(&dw, &mono, mono_size, DWRITE_FONT_WEIGHT_BOLD) {
        let _ = unsafe { f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
        st.tf_mono_b = Some(f);
    }
    if let Some(f) = mk(&dw, &ui, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD) {
        let _ = unsafe { f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER) };
        st.tf_title = Some(f);
    }
    // Measure the cell size from "MMMMMMMMMM".
    if let Some(tf) = st.tf_mono.clone() {
        let text: Vec<u16> = "MMMMMMMMMM".encode_utf16().collect();
        if let Ok(layout) = unsafe { dw.CreateTextLayout(&text, &tf, 1000.0, 100.0) } {
            let mut m = DWRITE_TEXT_METRICS::default();
            if unsafe { layout.GetMetrics(&mut m) }.is_ok() {
                st.cw = m.widthIncludingTrailingWhitespace / 10.0;
                st.ch = m.height.ceil();
            }
            let mut lm = DWRITE_LINE_METRICS::default();
            let mut cnt = 0u32;
            if unsafe { layout.GetLineMetrics(Some(std::slice::from_mut(&mut lm)), &mut cnt) }.is_ok() {
                st.base = lm.baseline;
            }
        }
    }
    drop(st);
    let _ = hwnd;
}

// ---------- rendering ----------

fn render(hwnd: HWND) {
    let mut st = state().lock().unwrap();
    if st.rt.is_none() {
        let (w, h) = {
            let mut r = RECT::default();
            unsafe {
                let _ = GetClientRect(hwnd, &mut r);
            }
            (r.right, r.bottom)
        };
        let dpi = unsafe { GetDpiForWindow(hwnd) as f32 };
        let f = match unsafe {
            D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
        } {
            Ok(f) => f,
            Err(_) => return,
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: dpi,
            dpiY: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: w as u32, height: h as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { f.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match st.rt.clone() {
        Some(r) => r,
        None => return,
    };
    if st.dw.is_none() {
        if let Ok(dw) = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) } {
            st.dw = Some(dw);
            drop(st);
            make_fonts(hwnd);
            st = state().lock().unwrap();
        } else {
            return;
        }
    }
    if st.tf_mono.is_none() {
        drop(st);
        make_fonts(hwnd);
        st = state().lock().unwrap();
    }
    let (tf_mono, tf_mono_b, tf_title) = (st.tf_mono.clone(), st.tf_mono_b.clone(), st.tf_title.clone());
    let (tf_mono, tf_mono_b, tf_title) = match (tf_mono, tf_mono_b, tf_title) {
        (Some(a), Some(b), Some(c)) => (a, b, c),
        _ => return,
    };
    let (sw, sh) = client_size(hwnd);
    let cw = st.cw;
    let ch = st.ch;
    let base = st.base;
    let hist = hist_count(&st);
    let first_abs = hist.saturating_sub(st.view);
    let x0 = PAD_X;
    let y0 = TITLE_H + PAD_Y;
    let active = st.active;
    let hover_lights = st.hover_lights;
    let view = st.view;
    let cursor_on = st.cursor_on;

    unsafe {
        rt.BeginDraw();
        let mut br = rt.CreateSolidColorBrush(&rgb(DEF_BG, 1.0), None).unwrap();
        rt.Clear(Some(&rgb(DEF_BG, 1.0)));
        // Grid (clipped to below the title bar).
        rt.PushAxisAlignedClip(&rect(0.0, TITLE_H, sw, sh), D2D1_ANTIALIAS_MODE_ALIASED);
        for r in 0..st.scr.rows {
            let ln = match line_at(&st, first_abs + r) {
                Some(l) => l,
                None => continue,
            };
            let y = y0 + r as f32 * ch;
            let n = ln.len().min(st.scr.cols);
            // Background runs.
            let mut c = 0;
            while c < n {
                let cl = ln[c];
                let sel = selected(&st, first_abs + r, c);
                let bg = if cl.attr & A_INV != 0 { resolve(cl.fg, true) } else { resolve(cl.bg, false) };
                let mut e = c + 1;
                while e < n {
                    let d = ln[e];
                    let b2 = if d.attr & A_INV != 0 { resolve(d.fg, true) } else { resolve(d.bg, false) };
                    if b2 != bg || selected(&st, first_abs + r, e) != sel {
                        break;
                    }
                    e += 1;
                }
                if sel {
                    br.SetColor(&colorf(0.30, 0.45, 0.75, if active { 0.85 } else { 1.0 }));
                    if !active {
                        br.SetColor(&colorf(1.0, 1.0, 1.0, 0.20));
                    }
                    rt.FillRectangle(&rect(x0 + c as f32 * cw, y, x0 + e as f32 * cw, y + ch), &br);
                } else if bg != DEF_BG {
                    br.SetColor(&rgb(bg, 1.0));
                    rt.FillRectangle(&rect(x0 + c as f32 * cw, y, x0 + e as f32 * cw, y + ch), &br);
                }
                c = e;
            }
            // Foreground runs.
            let mut c = 0;
            while c < n {
                let cl = ln[c];
                if cl.attr & A_WIDE2 != 0 {
                    c += 1;
                    continue;
                }
                let mut fg = if cl.attr & A_INV != 0 { resolve(cl.bg, false) } else { resolve(cl.fg, true) };
                if cl.attr & A_BOLD != 0 && cl.fg != F_DEFAULT && (cl.fg & 0xFF000000) == 0 && cl.fg < 8 {
                    fg = ANSI[(cl.fg + 8) as usize];
                }
                let at = cl.attr & (A_BOLD | A_UNDER | A_DIM | A_ITAL);
                let mut run = String::new();
                let mut e = c;
                while e < n {
                    let d = ln[e];
                    if d.attr & A_WIDE2 != 0 {
                        e += 1;
                        continue;
                    }
                    let mut f2 = if d.attr & A_INV != 0 { resolve(d.bg, false) } else { resolve(d.fg, true) };
                    if d.attr & A_BOLD != 0 && d.fg != F_DEFAULT && (d.fg & 0xFF000000) == 0 && d.fg < 8 {
                        f2 = ANSI[(d.fg + 8) as usize];
                    }
                    if f2 != fg || (d.attr & (A_BOLD | A_UNDER | A_DIM | A_ITAL)) != at {
                        break;
                    }
                    if char_width(d.ch) == 2 {
                        if e > c {
                            break;
                        }
                    }
                    run.push(d.ch);
                    e += 1;
                    if char_width(d.ch) == 2 {
                        break;
                    }
                }
                if !run.trim().is_empty() {
                    br.SetColor(&rgb(fg, if at & A_DIM != 0 { 0.6 } else { 1.0 }));
                    let w16 = u16s(&run);
                    let fmt = if at & A_BOLD != 0 { &tf_mono_b } else { &tf_mono };
                    rt.DrawText(
                        &w16,
                        fmt,
                        &rect(x0 + c as f32 * cw, y, x0 + (e + 2) as f32 * cw, y + ch),
                        &br,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if at & A_UNDER != 0 {
                    br.SetColor(&rgb(fg, 1.0));
                    rt.DrawLine(
                        pt(x0 + c as f32 * cw, y + base + 1.5),
                        pt(x0 + e as f32 * cw, y + base + 1.5),
                        &br,
                        1.0,
                        None,
                    );
                }
                c = e.max(c + 1);
            }
        }
        // Cursor.
        if st.scr.cursor_visible && view == 0 && cursor_on {
            let cx = x0 + st.scr.cx as f32 * cw;
            let cy = y0 + st.scr.cy as f32 * ch;
            br.SetColor(&colorf(0.62, 0.62, 0.62, 1.0));
            if active {
                rt.FillRectangle(&rect(cx, cy, cx + cw, cy + ch), &br);
            } else {
                rt.DrawRectangle(&rect(cx + 0.5, cy + 0.5, cx + cw - 0.5, cy + ch - 0.5), &br, 1.0, None);
            }
            if active {
                if let Some(ln) = line_at(&st, hist + st.scr.cy) {
                    if st.scr.cx < ln.len() {
                        let ch2 = ln[st.scr.cx].ch;
                        if ch2 != ' ' && (ch2 as u32) < 0x10000 {
                            let w16 = [ch2 as u16];
                            br.SetColor(&rgb(DEF_BG, 1.0));
                            rt.DrawText(
                                &w16,
                                &tf_mono,
                                &rect(cx, cy, cx + cw * 2.0, cy + ch),
                                &br,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
            }
        }
        // Scrollbar when scrolled back.
        if view > 0 && hist > 0 {
            let h = sh - TITLE_H;
            let total = (hist + st.scr.rows) as f32;
            let th = (h * st.scr.rows as f32 / total).max(24.0);
            let ty = TITLE_H + (h - th) * (1.0 - view as f32 / hist as f32);
            br.SetColor(&colorf(1.0, 1.0, 1.0, 0.35));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(sw - 9.0, ty + 2.0, sw - 3.0, ty + th - 2.0), radiusX: 3.0, radiusY: 3.0 },
                &br,
            );
        }
        rt.PopAxisAlignedClip();
        // Title bar.
        br.SetColor(&if active { colorf(0.22, 0.22, 0.23, 1.0) } else { colorf(0.17, 0.17, 0.175, 1.0) });
        rt.FillRectangle(&rect(0.0, 0.0, sw, TITLE_H), &br);
        br.SetColor(&colorf(0.0, 0.0, 0.0, 0.55));
        rt.DrawLine(pt(0.0, TITLE_H - 0.5), pt(sw, TITLE_H - 0.5), &br, 1.0, None);
        let fill_c = [
            colorf(1.0, 0.373, 0.345, 1.0),
            colorf(0.996, 0.737, 0.180, 1.0),
            colorf(0.157, 0.784, 0.251, 1.0),
        ];
        let ring_c = [
            colorf(0.886, 0.275, 0.247, 1.0),
            colorf(0.882, 0.631, 0.086, 1.0),
            colorf(0.071, 0.675, 0.157, 1.0),
        ];
        let glyph_c = [
            colorf(0.302, 0.0, 0.0, 1.0),
            colorf(0.6, 0.341, 0.0, 1.0),
            colorf(0.0, 0.396, 0.0, 1.0),
        ];
        let lit = active || hover_lights;
        for k in 0..3 {
            let cx = 19.0 + k as f32 * 23.0;
            let cy = TITLE_H / 2.0;
            br.SetColor(&if lit { fill_c[k] } else { colorf(0.30, 0.30, 0.31, 1.0) });
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 7.0, radiusY: 7.0 }, &br);
            br.SetColor(&if lit { ring_c[k] } else { colorf(0.0, 0.0, 0.0, 0.3) });
            rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 6.75, radiusY: 6.75 }, &br, 0.5, None);
            if !hover_lights {
                continue;
            }
            br.SetColor(&glyph_c[k]);
            match k {
                0 => {
                    rt.DrawLine(pt(cx - 2.5, cy - 2.5), pt(cx + 2.5, cy + 2.5), &br, 1.1, None);
                    rt.DrawLine(pt(cx - 2.5, cy + 2.5), pt(cx + 2.5, cy - 2.5), &br, 1.1, None);
                }
                1 => {
                    rt.DrawLine(pt(cx - 3.3, cy), pt(cx + 3.3, cy), &br, 1.2, None);
                }
                _ => {
                    rt.DrawLine(pt(cx - 3.0, cy), pt(cx + 3.0, cy), &br, 1.2, None);
                    rt.DrawLine(pt(cx, cy - 3.0), pt(cx, cy + 3.0), &br, 1.2, None);
                }
            }
        }
        // Title text (with a little folder glyph when a cwd is known).
        let t = title_text(&st);
        let mut tw = 0.0f32;
        let t16 = u16s(&t);
        if let Ok(layout) = st.dw.as_ref().unwrap().CreateTextLayout(&t16, &tf_title, 4000.0, TITLE_H) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                tw = m.widthIncludingTrailingWhitespace;
            }
        }
        let folder = !st.scr.cwd.is_empty();
        let total = tw + if folder { 22.0 } else { 0.0 };
        let mut tx = (sw - total) / 2.0;
        if tx < 84.0 {
            tx = 84.0;
        }
        if folder {
            let fx = tx;
            let fy = TITLE_H / 2.0 - 7.0;
            br.SetColor(&colorf(0.20, 0.56, 0.90, 1.0));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(fx, fy, fx + 7.0, fy + 4.0), radiusX: 1.2, radiusY: 1.2 },
                &br,
            );
            br.SetColor(&colorf(0.33, 0.69, 0.97, 1.0));
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(fx, fy + 2.2, fx + 16.0, fy + 13.5), radiusX: 1.8, radiusY: 1.8 },
                &br,
            );
            br.SetColor(&colorf(0.18, 0.48, 0.80, 1.0));
            rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(fx + 8.0, fy + 8.2), radiusX: 2.4, radiusY: 2.4 }, &br, 1.0, None);
            tx += 22.0;
        }
        br.SetColor(&colorf(1.0, 1.0, 1.0, if active { 0.72 } else { 0.40 }));
        rt.DrawText(
            &t16,
            &tf_title,
            &rect(tx, 0.0, sw - 10.0, TITLE_H),
            &br,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        let end = rt.EndDraw(None, None);
        // D2DERR_RECREATE_TARGET (0x8899000C) is not bound in windows 0.58.
        if let Err(e) = end {
            if e.code() == HRESULT(0x8899000C_u32 as i32) {
                st.rt = None;
            }
        }
    }
    if !st.shown {
        st.shown = true;
        let cloak = BOOL(0);
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &cloak as *const BOOL as *const c_void, 4);
        }
    }
}

fn invalidate(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn cell_at(st: &State, px: i32, py: i32, hwnd: HWND) -> POINT {
    let sc = scale(hwnd);
    let x = px as f32 / sc - PAD_X;
    let y = py as f32 / sc - TITLE_H - PAD_Y;
    let col = ((x / st.cw).round() as i32).clamp(0, st.scr.cols as i32);
    let mut row = (y / st.ch).floor() as i32;
    row = row.clamp(0, st.scr.rows as i32 - 1);
    POINT { x: col, y: hist_count(st) as i32 - st.view as i32 + row }
}

// ---------- input ----------

fn special_key(hwnd: HWND, vk: u32) -> bool {
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
    let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
    let st_mod = 1 + if shift { 1 } else { 0 } + if alt { 2 } else { 0 } + if ctrl { 4 } else { 0 };
    let csi = |base: &str, fin: char| {
        if st_mod > 1 {
            send_str(&format!("\x1b[1;{}{}", st_mod, fin));
        } else {
            send_str(base);
        }
    };
    let tilde = |n: i32| {
        if st_mod > 1 {
            send_str(&format!("\x1b[{};{}~", n, st_mod));
        } else {
            send_str(&format!("\x1b[{}~", n));
        }
    };
    let app_cursor = state().lock().unwrap().scr.app_cursor;
    if ctrl && shift {
        match vk as u16 {
            67 => {
                copy_selection(hwnd);
                return true;
            }
            86 => {
                paste(hwnd);
                return true;
            }
            65 => {
                let mut st = state().lock().unwrap();
                st.has_sel = true;
                st.sel_a = POINT { x: 0, y: 0 };
                st.sel_b = POINT { x: st.scr.cols as i32, y: (hist_count(&st) + st.scr.rows - 1) as i32 };
                invalidate(hwnd);
                return true;
            }
            78 => {
                let is_cmd = state().lock().unwrap().is_cmd;
                new_window(is_cmd);
                return true;
            }
            87 => {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                return true;
            }
            _ => {}
        }
    }
    if ctrl && vk == b'K' as u32 && !shift {
        let mut st = state().lock().unwrap();
        st.scr.history.clear();
        st.view = 0;
        send_str("\x0c");
        return true;
    }
    if shift && (vk == VK_PRIOR.0 as u32 || vk == VK_NEXT.0 as u32) {
        let mut st = state().lock().unwrap();
        let delta = if vk == VK_PRIOR.0 as u32 { st.scr.rows as i32 - 1 } else { -(st.scr.rows as i32 - 1) };
        st.view = (st.view as i32 + delta).clamp(0, hist_count(&st) as i32) as usize;
        invalidate(hwnd);
        return true;
    }
    match vk {
        v if v == VK_UP.0 as u32 => {
            if app_cursor { send_str("\x1bOA") } else { csi("\x1b[A", 'A') }
            true
        }
        v if v == VK_DOWN.0 as u32 => {
            if app_cursor { send_str("\x1bOB") } else { csi("\x1b[B", 'B') }
            true
        }
        v if v == VK_RIGHT.0 as u32 => {
            if app_cursor { send_str("\x1bOC") } else { csi("\x1b[C", 'C') }
            true
        }
        v if v == VK_LEFT.0 as u32 => {
            if app_cursor { send_str("\x1bOD") } else { csi("\x1b[D", 'D') }
            true
        }
        v if v == VK_HOME.0 as u32 => {
            csi("\x1b[H", 'H');
            true
        }
        v if v == VK_END.0 as u32 => {
            csi("\x1b[F", 'F');
            true
        }
        v if v == VK_INSERT.0 as u32 => {
            tilde(2);
            true
        }
        v if v == VK_DELETE.0 as u32 => {
            tilde(3);
            true
        }
        v if v == VK_PRIOR.0 as u32 => {
            tilde(5);
            true
        }
        v if v == VK_NEXT.0 as u32 => {
            tilde(6);
            true
        }
        v if v == VK_F1.0 as u32 => {
            csi("\x1bOP", 'P');
            true
        }
        v if v == VK_F2.0 as u32 => {
            csi("\x1bOQ", 'Q');
            true
        }
        v if v == VK_F3.0 as u32 => {
            csi("\x1bOR", 'R');
            true
        }
        v if v == VK_F4.0 as u32 => {
            csi("\x1bOS", 'S');
            true
        }
        v if v == VK_F5.0 as u32 => {
            tilde(15);
            true
        }
        v if v == VK_F6.0 as u32 => {
            tilde(17);
            true
        }
        v if v == VK_F7.0 as u32 => {
            tilde(18);
            true
        }
        v if v == VK_F8.0 as u32 => {
            tilde(19);
            true
        }
        v if v == VK_F9.0 as u32 => {
            tilde(20);
            true
        }
        v if v == VK_F10.0 as u32 => {
            tilde(21);
            true
        }
        v if v == VK_F11.0 as u32 => {
            tilde(23);
            true
        }
        v if v == VK_F12.0 as u32 => {
            tilde(24);
            true
        }
        v if v == VK_TAB.0 as u32 => {
            if shift {
                send_str("\x1b[Z");
                return true;
            }
            false
        }
        _ => {
            if ctrl && vk == VK_SPACE.0 as u32 {
                send_bytes(&[0]);
                return true;
            }
            false
        }
    }
}

fn context_menu(hwnd: HWND, screen_pt: POINT) {
    let (has_sel, cwd_empty) = {
        let st = state().lock().unwrap();
        (st.has_sel, st.scr.cwd.is_empty())
    };
    unsafe {
        let menu = match CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => return,
        };
        let add = |text: &str, id: usize, dis: bool| {
            let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let flags = MENU_ITEM_FLAGS(if dis { MF_GRAYED.0 } else { MF_STRING.0 });
            let _ = AppendMenuW(menu, flags, id, PCWSTR(w.as_ptr()));
        };
        add("Copiar", 1, !has_sel);
        add("Colar", 2, false);
        add("Selecionar Tudo", 3, false);
        let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(MF_SEPARATOR.0), 0, PCWSTR::null());
        add("Limpar Rolagem", 4, false);
        let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(MF_SEPARATOR.0), 0, PCWSTR::null());
        add("Nova Janela com o PowerShell", 5, false);
        add("Nova Janela com o Prompt de Comando", 6, false);
        let _ = AppendMenuW(menu, MENU_ITEM_FLAGS(MF_SEPARATOR.0), 0, PCWSTR::null());
        add("Abrir Pasta no Finder", 7, cwd_empty);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_LEFTALIGN | TPM_TOPALIGN, screen_pt.x, screen_pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
        let id = cmd.0;
        match id {
            1 => copy_selection(hwnd),
            2 => paste(hwnd),
            3 => {
                let mut st = state().lock().unwrap();
                st.has_sel = true;
                st.sel_a = POINT { x: 0, y: 0 };
                st.sel_b = POINT { x: st.scr.cols as i32, y: (hist_count(&st) + st.scr.rows - 1) as i32 };
            }
            4 => {
                let mut st = state().lock().unwrap();
                st.scr.history.clear();
                st.view = 0;
            }
            5 => new_window(false),
            6 => new_window(true),
            7 => {
                let cwd = state().lock().unwrap().scr.cwd.clone();
                let exe = {
                    let mut buf = [0u16; 260];
                    let n = GetModuleFileNameW(None, &mut buf);
                    let p = String::from_utf16_lossy(&buf[..n as usize]);
                    std::path::PathBuf::from(p).parent().map(|d| d.to_path_buf())
                };
                let finder = exe.map(|d| d.join("C_ThemeFinder.exe"));
                let target = match finder {
                    Some(f) if f.exists() => f.to_string_lossy().into_owned(),
                    _ => "explorer.exe".to_string(),
                };
                let t_w: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
                let arg = format!("\"{}\"", cwd);
                let a_w: Vec<u16> = arg.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = ShellExecuteW(None, w!("open"), PCWSTR(t_w.as_ptr()), PCWSTR(a_w.as_ptr()), None, SW_SHOWNORMAL);
            }
            _ => {}
        }
        invalidate(hwnd);
    }
}

fn hit_test_nc(hwnd: HWND, l: LPARAM) -> LRESULT {
    let x = (l.0 & 0xFFFF) as i16 as i32;
    let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
    let mut p = POINT { x, y };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut p);
    }
    let sc = scale(hwnd);
    let (w, h) = {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        (r.right, r.bottom)
    };
    let border = (8.0 * sc) as i32;
    let top = p.y < border;
    let bottom = p.y >= h - border;
    let left = p.x < border;
    let right = p.x >= w - border;
    let code = if top && left {
        HTTOPLEFT
    } else if top && right {
        HTTOPRIGHT
    } else if bottom && left {
        HTBOTTOMLEFT
    } else if bottom && right {
        HTBOTTOMRIGHT
    } else if top {
        HTTOP
    } else if bottom {
        HTBOTTOM
    } else if left {
        HTLEFT
    } else if right {
        HTRIGHT
    } else if (p.y as f32) < TITLE_H * sc {
        HTCAPTION
    } else {
        HTCLIENT
    };
    LRESULT(code as isize)
}

// ---------- window procedure ----------

unsafe extern "system" fn wnd_proc(hwnd: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_NCCALCSIZE => {
            if w.0 != 0 {
                if IsZoomed(hwnd).as_bool() {
                    let params = l.0 as *mut NCCALCSIZE_PARAMS;
                    let dpi = GetDpiForWindow(hwnd);
                    let fx = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let fy = GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    (*params).rgrc[0].left += fx;
                    (*params).rgrc[0].right -= fx;
                    (*params).rgrc[0].top += fy;
                    (*params).rgrc[0].bottom -= fy;
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_NCHITTEST => hit_test_nc(hwnd, l),
        WM_NCLBUTTONDBLCLK => {
            if w.0 as u32 == HTCAPTION {
                toggle_maximize(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_GETMINMAXINFO => {
            let sc = scale(hwnd);
            let mmi = l.0 as *mut MINMAXINFO;
            (*mmi).ptMinTrackSize = POINT { x: (320.0 * sc) as i32, y: (160.0 * sc) as i32 };
            LRESULT(0)
        }
        WM_SIZE => {
            let mut st = state().lock().unwrap();
            if let Some(rt) = st.rt.clone() {
                let wpx = (l.0 as u32 & 0xFFFF) as u32;
                let hpx = ((l.0 as u32 >> 16) & 0xFFFF) as u32;
                let _ = rt.Resize(&D2D_SIZE_U { width: wpx, height: hpx });
            }
            drop(st);
            if state().lock().unwrap().scr.cols > 0 {
                apply_size(hwnd);
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = l.0 as *const RECT;
            state().lock().unwrap().rt = None;
            let _ = SetWindowPos(
                hwnd,
                None,
                (*r).left,
                (*r).top,
                (*r).right - (*r).left,
                (*r).bottom - (*r).top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(hwnd, &mut ps);
            render(hwnd);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            state().lock().unwrap().active = (w.0 as u32 & 0xFFFF) != WA_INACTIVE;
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == 1 {
                let mut st = state().lock().unwrap();
                st.cursor_on = !st.cursor_on;
                if st.view == 0 {
                    drop(st);
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_TERM_OUTPUT => {
            let chunk = {
                let mut st = state().lock().unwrap();
                let c = std::mem::take(&mut st.out_buf);
                st.out_posted = false;
                c
            };
            let before = state().lock().unwrap().scr.cwd.clone();
            let hist_before = hist_count(&state().lock().unwrap());
            {
                let mut st = state().lock().unwrap();
                st.scr.feed(&chunk);
                let reply = std::mem::take(&mut st.scr.reply);
                drop(st);
                if !reply.is_empty() {
                    send_bytes(&reply);
                }
            }
            {
                let mut st = state().lock().unwrap();
                if st.view > 0 {
                    st.view = (hist_count(&st)).min(st.view + (st.scr.history.len() - hist_before));
                }
            }
            if state().lock().unwrap().scr.cwd != before {
                let t = u16s(&title_text(&state().lock().unwrap()));
                let _ = SetWindowTextW(hwnd, PCWSTR(t.as_ptr()));
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_TERM_EXIT => {
            DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_CHAR => {
            let c = (w.0 & 0xFFFF) as u32;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if ctrl && shift && c < 32 {
                return LRESULT(0);
            }
            {
                let mut st = state().lock().unwrap();
                st.has_sel = false;
                st.view = 0;
            }
            let high = state().lock().unwrap().high_surrogate;
            if (0xD800..=0xDBFF).contains(&c) {
                state().lock().unwrap().high_surrogate = c as u16;
                return LRESULT(0);
            }
            if (0xDC00..=0xDFFF).contains(&c) && high != 0 {
                state().lock().unwrap().high_surrogate = 0;
                let cp = 0x10000 + (((high as u32 - 0xD800) << 10) | (c - 0xDC00));
                if let Some(ch) = char::from_u32(cp) {
                    send_str(&ch.to_string());
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            if c == 0x08 {
                send_bytes(&[0x7F]);
                invalidate(hwnd);
                return LRESULT(0);
            }
            if let Some(ch) = char::from_u32(c) {
                send_str(&ch.to_string());
            }
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_SYSCHAR => {
            let c = (w.0 & 0xFFFF) as u32;
            if let Some(ch) = char::from_u32(c) {
                send_str(&format!("\x1b{}", ch));
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if w.0 as u32 == VK_F4.0 as u32 && GetKeyState(VK_MENU.0 as i32) < 0 {
                return DefWindowProcW(hwnd, m, w, l);
            }
            if special_key(hwnd, w.0 as u32) {
                if w.0 as u32 != VK_PRIOR.0 as u32 && w.0 as u32 != VK_NEXT.0 as u32 {
                    state().lock().unwrap().view = 0;
                }
                invalidate(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_MOUSEWHEEL => {
            let delta = (w.0 as i32 >> 16) as i16 as i32;
            let lines = delta / 120 * 3;
            let mut st = state().lock().unwrap();
            if st.scr.use_alt {
                let app = st.scr.app_cursor;
                drop(st);
                for _ in 0..lines.abs() {
                    send_str(if lines > 0 { if app { "\x1bOA" } else { "\x1b[A" } } else { if app { "\x1bOB" } else { "\x1b[B" } });
                }
                return LRESULT(0);
            }
            st.view = (st.view as i32 + lines).clamp(0, hist_count(&st) as i32) as usize;
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let sc = scale(hwnd);
            let xd = px as f32 / sc;
            let yd = py as f32 / sc;
            if yd < TITLE_H {
                for k in 0..3 {
                    let cx = 19.0 + k as f32 * 23.0;
                    let cy = TITLE_H / 2.0;
                    if (xd - cx) * (xd - cx) + (yd - cy) * (yd - cy) < 81.0 {
                        match k {
                            0 => {
                                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                            1 => {
                                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                            }
                            _ => toggle_maximize(hwnd),
                        }
                        return LRESULT(0);
                    }
                }
            }
            let mut st = state().lock().unwrap();
            let cell = cell_at(&st, px, py, hwnd);
            st.selecting = true;
            st.has_sel = false;
            st.sel_a = cell;
            st.sel_b = cell;
            drop(st);
            let _ = SetCapture(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut st = state().lock().unwrap();
            let cell = cell_at(&st, px, py, hwnd);
            if let Some(ln) = line_at(&st, cell.y as usize) {
                let mut a = cell.x as usize;
                let mut b = cell.x as usize;
                while a > 0 && a <= ln.len() && is_word_char(ln[a - 1].ch) {
                    a -= 1;
                }
                while b < ln.len() && is_word_char(ln[b].ch) {
                    b += 1;
                }
                st.has_sel = true;
                st.sel_a = POINT { x: a as i32, y: cell.y };
                st.sel_b = POINT { x: b as i32, y: cell.y };
            }
            drop(st);
            invalidate(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let sc = scale(hwnd);
            let xd = px as f32 / sc;
            let yd = py as f32 / sc;
            let mut st = state().lock().unwrap();
            let hover = yd < TITLE_H && (0..3).any(|k| {
                let cx = 19.0 + k as f32 * 23.0;
                let cy = TITLE_H / 2.0;
                (xd - cx) * (xd - cx) + (yd - cy) * (yd - cy) < 81.0
            });
            if hover != st.hover_lights {
                st.hover_lights = hover;
                drop(st);
                invalidate(hwnd);
            } else {
                let selecting = st.selecting;
                if selecting {
                    let cell = cell_at(&st, px, py, hwnd);
                    st.sel_b = cell;
                    st.has_sel = st.sel_a != st.sel_b;
                    drop(st);
                    invalidate(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut st = state().lock().unwrap();
            if st.hover_lights {
                st.hover_lights = false;
                drop(st);
                invalidate(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut st = state().lock().unwrap();
            if st.selecting {
                st.selecting = false;
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let px = (l.0 & 0xFFFF) as i16 as i32;
            let py = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut p = POINT { x: px, y: py };
            let _ = ClientToScreen(hwnd, &mut p);
            context_menu(hwnd, p);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (l.0 as u32 & 0xFFFF) as u32 == HTCLIENT {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let _ = ScreenToClient(hwnd, &mut p);
                let below = p.y as f32 / scale(hwnd) >= TITLE_H;
                let cursor = LoadCursorW(None, if below { IDC_IBEAM } else { IDC_ARROW }).unwrap();
                SetCursor(cursor);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, m, w, l)
        }
        WM_DESTROY => {
            let mut st = state().lock().unwrap();
            if let Some(pc) = st.pc.take() {
                ClosePseudoConsole(pc);
            }
            if let Some(proc) = st.proc.take() {
                let _ = TerminateProcess(proc, 0);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, m, w, l),
    }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let instance = GetModuleHandleW(None)?;
        // Arguments: --cmd, --pasta <dir>, --executar <cmd>, or a bare path.
        let mut is_cmd = false;
        let mut start = String::new();
        let mut run = String::new();
        let mut args = std::env::args_os().skip(1);
        while let Some(a) = args.next() {
            let s = a.to_string_lossy().into_owned();
            if s.eq_ignore_ascii_case("--cmd") {
                is_cmd = true;
            } else if s.eq_ignore_ascii_case("--pasta") {
                if let Some(v) = args.next() {
                    start = v.to_string_lossy().into_owned();
                }
            } else if s.eq_ignore_ascii_case("--executar") {
                if let Some(v) = args.next() {
                    run = v.to_string_lossy().into_owned();
                }
            } else if !s.starts_with('-') {
                start = s;
            }
        }
        while start.ends_with('"') {
            start.pop();
        }
        if start.is_empty() {
            if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Profile, KNOWN_FOLDER_FLAG(0), None) {
                let mut len = 0;
                while *p.0.add(len) != 0 {
                    len += 1;
                }
                start = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
        }
        {
            let mut st = state().lock().unwrap();
            st.is_cmd = is_cmd;
            st.run = run;
            st.start_dir = start.clone();
            st.scr.cwd = start.clone();
        }
        // Factories + fonts before creating the window (like the C++).
        let dw = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED)?;
        state().lock().unwrap().dw = Some(dw);
        make_fonts(HWND::default());

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: HINSTANCE(instance.0),
            hCursor: LoadCursorW(None, IDC_IBEAM)?,
            lpszClassName: w!("TerminalMacJanela"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let mon = MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let mut dx = 96u32;
        let mut dy = 96u32;
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let sc = dx as f32 / 96.0;
        let (cw, ch) = {
            let st = state().lock().unwrap();
            (st.cw, st.ch)
        };
        let w = ((80.0 * cw + 2.0 * PAD_X + 6.0) * sc).ceil() as i32;
        let hgt = ((24.0 * ch + TITLE_H + 2.0 * PAD_Y) * sc).ceil() as i32;
        let mut x = (mi.rcWork.left + mi.rcWork.right - w) / 2;
        let mut y = mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - hgt) / 3;
        let mut others = 0;
        let mut o = FindWindowW(w!("TerminalMacJanela"), None).ok();
        while let Some(h) = o {
            others += 1;
            o = FindWindowExW(None, h, w!("TerminalMacJanela"), None).ok();
        }
        x += others * (22.0 * sc) as i32;
        y += others * (22.0 * sc) as i32;

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("TerminalMacJanela"),
            w!("Terminal"),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            w,
            hgt,
            None,
            None,
            HINSTANCE(instance.0),
            None,
        )?;
        state().lock().unwrap().hwnd_raw = hwnd.0 as isize;
        let cloak = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &cloak as *const BOOL as *const c_void, 4);
        let dm = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dm as *const BOOL as *const c_void, 4);
        let border: u32 = 0x5C5858;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const u32 as *const c_void, 4);
        let mg = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &mg);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        apply_size(hwnd);
        let (cols, rows) = {
            let st = state().lock().unwrap();
            (st.scr.cols, st.scr.rows)
        };
        if !start_shell(hwnd, &start, cols, rows) {
            let _ = MessageBoxW(hwnd, w!("Não foi possível abrir o shell."), w!("Terminal"), MB_ICONERROR);
            return Ok(());
        }
        let t = u16s(&title_text(&state().lock().unwrap()));
        let _ = SetWindowTextW(hwnd, PCWSTR(t.as_ptr()));
        let _ = SetTimer(hwnd, 1, 530, None);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
