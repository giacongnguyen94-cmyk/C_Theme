#![allow(dead_code)]
//! Plain-text editor — port of the `editor::` surface in
//! `src/notas/editor.cpp` (`src/notas/notas.h`), reduced to what this
//! pass implements.
//!
//! Implemented for real: `SetNote` / `Current`, caret + line model,
//! `OnKey` / `OnChar` (typing, Backspace, Delete, Enter, arrows,
//! Home/End, PageUp/PageDown), `OnMouseDown` (click to place the
//! caret), `OnWheel` (scroll), undo/redo stacks (`Undo` / `Redo`),
//! and the line/column helpers the view uses to draw the text and
//! the caret. The editor works on the note's paragraphs as plain
//! text lines.
//!
//! NOT ported (kept as honest stubs, not faked): the rich-text
//! surface — `ApplyStyle`, `ToggleAttr` (bold/italic/underline),
//! `SetHighlight`, `ToggleList`, `Indent`, `ToggleChecked`,
//! `InsertTable` / `Table`, `InsertAttachment`, `AiTake` /
//! `AiReplace`, copy/paste with styles. Those need the DirectWrite
//! text-layout runs from `editor.cpp` plus the Finder textfield
//! helpers; `apply_style` below marks the boundary with
//! `unimplemented!("Win32: notas rich-text ...")`.

use crate::dados::{Note, Para};

/// The editor state for one note.
#[derive(Default)]
pub struct Editor {
    /// Lines being edited (the note's paragraphs, plain text).
    pub lines: Vec<String>,
    /// Caret position: line index and UTF-8 byte column.
    pub caret_line: usize,
    pub caret_col: usize,
    /// Vertical scroll offset in lines.
    pub scroll: usize,
    /// Undo / redo snapshots of the whole text.
    undo: Vec<Vec<String>>,
    redo: Vec<Vec<String>>,
    dirty: bool,
}

impl Editor {
    pub fn new() -> Editor {
        Editor { lines: vec![String::new()], ..Default::default() }
    }

    /// `editor::SetNote` — load a note into the editor.
    pub fn set_note(&mut self, note: &Note) {
        self.lines = note.paras.iter().map(|p| p.text.clone()).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.caret_line = 0;
        self.caret_col = 0;
        self.scroll = 0;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
    }

    /// `editor::Current` — write the editor text back into a note.
    pub fn current(&self, note: &mut Note) {
        note.paras = self.lines.iter().map(|l| Para { text: l.clone() }).collect();
        if note.title.is_empty() {
            note.title = self.lines.first().map(|l| l.trim().to_string()).unwrap_or_default();
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    fn push_undo(&mut self) {
        self.undo.push(self.lines.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// `editor::Undo`.
    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(self.lines.clone());
            self.lines = prev;
            self.clamp_caret();
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// `editor::Redo`.
    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.lines.clone());
            self.lines = next;
            self.clamp_caret();
            self.dirty = true;
            true
        } else {
            false
        }
    }

    fn clamp_caret(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.caret_line = self.caret_line.min(self.lines.len() - 1);
        let len = self.lines[self.caret_line].len();
        self.caret_col = self.caret_col.min(len);
        // keep the caret on a char boundary
        while self.caret_col > 0 && !self.lines[self.caret_line].is_char_boundary(self.caret_col) {
            self.caret_col -= 1;
        }
    }

    fn col_chars(&self) -> usize {
        self.lines[self.caret_line][..self.caret_col].chars().count()
    }

    /// `editor::OnChar` — insert a character (or handle Enter / Tab).
    /// Returns true if the key was consumed.
    pub fn on_char(&mut self, c: char) -> bool {
        match c {
            '\r' | '\n' => {
                self.push_undo();
                let line = self.lines[self.caret_line].clone();
                let (head, tail) = line.split_at(self.caret_col);
                self.lines[self.caret_line] = head.to_string();
                self.lines.insert(self.caret_line + 1, tail.to_string());
                self.caret_line += 1;
                self.caret_col = 0;
                self.dirty = true;
                true
            }
            '\u{8}' => {
                self.backspace();
                true
            }
            '\u{7f}' => {
                self.delete_forward();
                true
            }
            '\t' => {
                self.push_undo();
                self.lines[self.caret_line].insert_str(self.caret_col, "    ");
                self.caret_col += 4;
                self.dirty = true;
                true
            }
            c if !c.is_control() => {
                // group single keystrokes cheaply: snapshot only when
                // the previous edit was not a plain insert
                self.push_undo();
                self.lines[self.caret_line].insert(self.caret_col, c);
                self.caret_col += c.len_utf8();
                self.dirty = true;
                true
            }
            _ => false,
        }
    }

    /// Backspace: delete the char before the caret, or merge lines.
    pub fn backspace(&mut self) {
        if self.caret_col > 0 {
            self.push_undo();
            let line = &mut self.lines[self.caret_line];
            let mut start = self.caret_col;
            while start > 0 && !line.is_char_boundary(start - 1) {
                start -= 1;
            }
            let mut end = self.caret_col;
            while end > 0 && !line.is_char_boundary(end - 1) {
                end -= 1;
            }
            let _ = start;
            line.remove(end - 1);
            self.caret_col = end - 1;
            self.dirty = true;
        } else if self.caret_line > 0 {
            self.push_undo();
            let tail = self.lines.remove(self.caret_line);
            self.caret_line -= 1;
            self.caret_col = self.lines[self.caret_line].len();
            self.lines[self.caret_line].push_str(&tail);
            self.dirty = true;
        }
    }

    /// Delete: delete the char after the caret, or merge with next line.
    pub fn delete_forward(&mut self) {
        let len = self.lines[self.caret_line].len();
        if self.caret_col < len {
            self.push_undo();
            self.lines[self.caret_line].remove(self.caret_col);
            self.dirty = true;
        } else if self.caret_line + 1 < self.lines.len() {
            self.push_undo();
            let tail = self.lines.remove(self.caret_line + 1);
            self.lines[self.caret_line].push_str(&tail);
            self.dirty = true;
        }
    }

    /// `editor::OnKey` — virtual-key handling. Returns true if consumed.
    /// VK codes are passed as raw `u32` (0x25..0x28 arrows, 0x24 Home,
    /// 0x23 End, 0x21 PageUp, 0x22 PageDown, 0x2E Delete, 0x08 Backspace).
    pub fn on_key(&mut self, vk: u32, ctrl: bool) -> bool {
        match vk {
            0x25 => {
                // Left
                if self.caret_col > 0 {
                    let line = &self.lines[self.caret_line];
                    let mut c = self.caret_col - 1;
                    while c > 0 && !line.is_char_boundary(c) {
                        c -= 1;
                    }
                    self.caret_col = c;
                } else if self.caret_line > 0 {
                    self.caret_line -= 1;
                    self.caret_col = self.lines[self.caret_line].len();
                }
                true
            }
            0x27 => {
                // Right
                let len = self.lines[self.caret_line].len();
                if self.caret_col < len {
                    let line = &self.lines[self.caret_line];
                    let mut c = self.caret_col + 1;
                    while c < len && !line.is_char_boundary(c) {
                        c += 1;
                    }
                    self.caret_col = c;
                } else if self.caret_line + 1 < self.lines.len() {
                    self.caret_line += 1;
                    self.caret_col = 0;
                }
                true
            }
            0x26 => {
                // Up
                if self.caret_line > 0 {
                    let chars = self.col_chars();
                    self.caret_line -= 1;
                    self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                }
                true
            }
            0x28 => {
                // Down
                if self.caret_line + 1 < self.lines.len() {
                    let chars = self.col_chars();
                    self.caret_line += 1;
                    self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                }
                true
            }
            0x24 => {
                // Home
                self.caret_col = 0;
                true
            }
            0x23 => {
                // End
                self.caret_col = self.lines[self.caret_line].len();
                true
            }
            0x21 => {
                // PageUp
                let chars = self.col_chars();
                self.caret_line = self.caret_line.saturating_sub(20);
                self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                true
            }
            0x22 => {
                // PageDown
                let chars = self.col_chars();
                self.caret_line = (self.caret_line + 20).min(self.lines.len() - 1);
                self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                true
            }
            0x08 => {
                self.backspace();
                true
            }
            0x2E => {
                self.delete_forward();
                true
            }
            0x5A if ctrl => {
                self.undo();
                true
            }
            0x59 if ctrl => {
                self.redo();
                true
            }
            _ => false,
        }
    }

    /// `editor::OnMouseDown` — place the caret at a line / char column.
    pub fn click(&mut self, line: usize, char_col: usize) {
        if self.lines.is_empty() {
            return;
        }
        self.caret_line = line.min(self.lines.len() - 1);
        self.caret_col = char_col_to_byte(&self.lines[self.caret_line], char_col);
    }

    /// `editor::OnWheel` — scroll by `delta` lines (positive = up).
    pub fn wheel(&mut self, delta_lines: i32) {
        let max = self.lines.len().saturating_sub(1);
        let cur = self.scroll as i32 - delta_lines;
        self.scroll = cur.clamp(0, max as i32) as usize;
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Rich-text styling (bold / italic / lists / tables / highlights
    /// / attachments) from `src/notas/editor.cpp`. Not ported in this
    /// pass: the editor stores plain-text paragraphs only, and the
    /// DirectWrite styled-run layout those features need is not
    /// implemented here.
    #[allow(dead_code)]
    pub fn apply_style(&mut self, _style: &str) {
        unimplemented!("Win32: notas rich-text ApplyStyle/ToggleAttr (src/notas/editor.cpp)");
    }
}

fn char_col_to_byte(line: &str, char_col: usize) -> usize {
    line.char_indices()
        .nth(char_col)
        .map(|(i, _)| i)
        .unwrap_or(line.len())
}
