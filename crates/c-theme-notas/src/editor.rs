#![allow(dead_code)]
//! Plain-text editor with the original's rich-text model — port of
//! the `editor::` surface in `src/notas/editor.cpp`
//! (`src/notas/notas.h`).
//!
//! The original is NOT a RichEdit control: it is a custom DirectWrite
//! editor whose model is per-character attribute bytes (`at`: bold /
//! italic / underline / strikethrough in bits 0-3, highlight colour
//! 1-5 in bits 4-6) plus per-paragraph style (title / heading /
//! subheading / body / mono), list kind (bullet / dash / number /
//! check), indent 0-8, checklist state and table rows (`K_ROW`,
//! tab-separated cells). This file ports that model faithfully:
//! `lines` holds the text, `attrs` the per-character bytes and
//! `meta` the per-paragraph fields, all round-tripped through
//! `Note` / `Para` (`set_note` / `current`), so styles survive
//! note switches inside the app. The on-disk format still stores
//! plain text only (see `dados.rs`), so styles do not yet survive a
//! save/reload.
//!
//! `apply_style` is the real entry point: it parses a style name
//! and applies it to the current selection (or, with no selection,
//! to the pending typing attributes, exactly like the original's
//! `ToggleAttr` / `SetHighlight`). When a real RichEdit control is
//! attached with `attach_richedit`, the same style is also driven
//! into it with the genuine Win32 messages — `EM_SETCHARFORMAT` /
//! `CHARFORMAT2W` for bold/italic/underline/strikethrough, size and
//! highlight, `EM_SETPARAFORMAT` / `PARAFORMAT2` for lists,
//! alignment and indent, `EM_INSERTTABLE` for tables — using the
//! same call shapes as `c-theme-textedit`. No style on the
//! `apply_style` path panics with `unimplemented!()`: styles the
//! RichEdit has no native equivalent for (dash lists, checklists,
//! table row/column ops) are still applied to the model and reported
//! as such by `apply_style_to_richedit` returning `false`.

use crate::dados::{self, Note, Para};

#[cfg(windows)]
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
#[cfg(windows)]
use windows::Win32::UI::Controls::RichEdit::{
    CFE_AUTOBACKCOLOR, CFE_AUTOCOLOR, CFE_BOLD, CFE_EFFECTS, CFE_ITALIC, CFE_STRIKEOUT,
    CFE_UNDERLINE, CFM_ALL2, CFM_BACKCOLOR, CFM_BOLD, CFM_COLOR, CFM_FACE, CFM_ITALIC,
    CFM_MASK, CFM_SIZE, CFM_STRIKEOUT, CFM_UNDERLINE, CHARFORMAT2W, CHARRANGE,
    EM_EXSETSEL, EM_GETCHARFORMAT, EM_GETPARAFORMAT, EM_INSERTTABLE, EM_SETCHARFORMAT,
    EM_SETPARAFORMAT, PARAFORMAT2, PARAFORMAT_NUMBERING, PFA_CENTER, PFA_JUSTIFY, PFA_LEFT,
    PFA_RIGHT, PFM_ALIGNMENT, PFM_NUMBERING, PFM_OFFSET, PFM_STARTINDENT, PFN_ARABIC,
    PFN_BULLET, SCF_SELECTION, TABLECELLPARMS, TABLEROWPARMS,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

/// Table operations (`TableOp` in `src/notas/notas.h`).
const T_ADD_ROW: u8 = 0;
const T_ADD_COL: u8 = 1;
const T_DEL_ROW: u8 = 2;
const T_DEL_COL: u8 = 3;
const T_TO_TEXT: u8 = 4;

/// Alignment values stored in `ParaMeta::align`.
const ALIGN_LEFT: u8 = 0;
const ALIGN_CENTER: u8 = 1;
const ALIGN_RIGHT: u8 = 2;
const ALIGN_JUSTIFY: u8 = 3;

/// Font sizes in points for the paragraph styles (`SM` in
/// `src/notas/editor.cpp`): title 24, heading 18, subheading 14,
/// body 13, mono 12.
fn style_size_pt(style: u8) -> i32 {
    match style {
        dados::S_TITLE => 24,
        dados::S_HEADING => 18,
        dados::S_SUBHEADING => 14,
        dados::S_MONO => 12,
        _ => 13,
    }
}

/// One parsed `apply_style` command.
enum StyleCmd {
    ToggleAttr(u8),
    ParaStyle(u8),
    ToggleList(u8),
    Highlight(u8),
    Indent(i32),
    ToggleChecked,
    InsertTable(usize, usize),
    TableOp(u8),
    Align(u8),
    Clear,
}

fn parse_style(style: &str) -> Option<StyleCmd> {
    let s = style.trim().to_ascii_lowercase();
    let s = s.as_str();
    let cmd = match s {
        "bold" | "toggle-bold" => StyleCmd::ToggleAttr(dados::A_BOLD),
        "italic" | "toggle-italic" => StyleCmd::ToggleAttr(dados::A_ITALIC),
        "underline" | "toggle-underline" => StyleCmd::ToggleAttr(dados::A_UNDER),
        "strike" | "strikethrough" | "toggle-strike" | "toggle-strikethrough" => {
            StyleCmd::ToggleAttr(dados::A_STRIKE)
        }
        "title" => StyleCmd::ParaStyle(dados::S_TITLE),
        "heading" => StyleCmd::ParaStyle(dados::S_HEADING),
        "subheading" => StyleCmd::ParaStyle(dados::S_SUBHEADING),
        "body" => StyleCmd::ParaStyle(dados::S_BODY),
        "mono" | "monospace" | "code" => StyleCmd::ParaStyle(dados::S_MONO),
        "bullet" | "list-bullet" => StyleCmd::ToggleList(dados::L_BULLET),
        "dash" | "list-dash" => StyleCmd::ToggleList(dados::L_DASH),
        "number" | "numbered" | "list-number" | "ordered" => {
            StyleCmd::ToggleList(dados::L_NUMBER)
        }
        "check" | "checklist" | "list-check" => StyleCmd::ToggleList(dados::L_CHECK),
        "list-none" | "no-list" | "list-off" => StyleCmd::ToggleList(dados::L_NONE),
        "highlight-none" | "highlight-0" | "no-highlight" => StyleCmd::Highlight(0),
        "indent" => StyleCmd::Indent(1),
        "outdent" | "dedent" => StyleCmd::Indent(-1),
        "toggle-checked" | "toggle-check" | "check-toggle" => StyleCmd::ToggleChecked,
        "table" | "insert-table" => StyleCmd::InsertTable(2, 2),
        "table-add-row" => StyleCmd::TableOp(T_ADD_ROW),
        "table-add-col" => StyleCmd::TableOp(T_ADD_COL),
        "table-del-row" => StyleCmd::TableOp(T_DEL_ROW),
        "table-del-col" => StyleCmd::TableOp(T_DEL_COL),
        "table-to-text" => StyleCmd::TableOp(T_TO_TEXT),
        "clear" | "clear-formatting" | "clear-format" => StyleCmd::Clear,
        "align-left" | "left" => StyleCmd::Align(ALIGN_LEFT),
        "align-center" | "center" => StyleCmd::Align(ALIGN_CENTER),
        "align-right" | "right" => StyleCmd::Align(ALIGN_RIGHT),
        "align-justify" | "justify" => StyleCmd::Align(ALIGN_JUSTIFY),
        _ => return parse_style_params(s),
    };
    Some(cmd)
}

fn parse_style_params(s: &str) -> Option<StyleCmd> {
    if let Some(n) = s.strip_prefix("highlight-") {
        if let Ok(h) = n.parse::<u8>() {
            if (1..=dados::HI_COUNT as u8).contains(&h) {
                return Some(StyleCmd::Highlight(h));
            }
        }
        return None;
    }
    if let Some(rest) = s.strip_prefix("table:").or_else(|| s.strip_prefix("insert-table:")) {
        let (r, c) = rest.split_once(['x', 'X'])?;
        let rows = r.trim().parse::<usize>().ok()?;
        let cols = c.trim().parse::<usize>().ok()?;
        if rows >= 1 && cols >= 1 {
            return Some(StyleCmd::InsertTable(rows, cols));
        }
    }
    None
}

/// Per-paragraph rich-text fields, parallel to `Editor::lines`.
#[derive(Clone, Debug)]
struct ParaMeta {
    style: u8,
    list: u8,
    indent: u8,
    checked: bool,
    collapsed: bool,
    kind: u8,
    /// Attachment path, only meaningful when `kind == K_FILE`.
    src: String,
    /// Alignment (editor-local; the original has none): 0 left,
    /// 1 center, 2 right, 3 justify. Applied to an attached
    /// RichEdit via `PARAFORMAT2`; not stored in `Para`.
    align: u8,
}

impl Default for ParaMeta {
    fn default() -> ParaMeta {
        ParaMeta {
            style: dados::S_BODY,
            list: dados::L_NONE,
            indent: 0,
            checked: false,
            collapsed: false,
            kind: dados::K_TEXT,
            src: String::new(),
            align: ALIGN_LEFT,
        }
    }
}

impl ParaMeta {
    fn from_para(p: &Para) -> ParaMeta {
        ParaMeta {
            style: p.style,
            list: p.list,
            indent: p.indent.min(8),
            checked: p.checked,
            collapsed: p.collapsed,
            kind: p.kind,
            src: p.src.clone(),
            align: ALIGN_LEFT,
        }
    }

    fn to_para(&self, text: String, at: Vec<u8>) -> Para {
        Para {
            text,
            at,
            style: self.style,
            list: self.list,
            indent: self.indent,
            checked: self.checked,
            collapsed: self.collapsed,
            kind: self.kind,
            src: self.src.clone(),
        }
    }
}

/// One undo/redo snapshot: text plus the rich-text state.
#[derive(Clone)]
struct Snapshot {
    lines: Vec<String>,
    attrs: Vec<Vec<u8>>,
    meta: Vec<ParaMeta>,
    caret_line: usize,
    caret_col: usize,
    anchor_line: usize,
    anchor_col: usize,
}

/// The editor state for one note.
#[derive(Default)]
pub struct Editor {
    /// Lines being edited (the note's paragraphs, plain text).
    pub lines: Vec<String>,
    /// Per-character attribute bytes, parallel to `lines`, indexed
    /// by character position (`A_BOLD` / `A_ITALIC` / `A_UNDER` /
    /// `A_STRIKE`, highlight index in bits 4-6).
    attrs: Vec<Vec<u8>>,
    /// Per-paragraph style / list / indent / table fields.
    meta: Vec<ParaMeta>,
    /// Caret position: line index and UTF-8 byte column.
    pub caret_line: usize,
    pub caret_col: usize,
    /// Selection anchor: line index and UTF-8 byte column. The
    /// selection is caret..anchor; equal positions mean no selection.
    anchor_line: usize,
    anchor_col: usize,
    /// Pending attributes for subsequently typed text, set by
    /// toggling an attribute with no selection (`typing` /
    /// `typingSet` in the original).
    typing_attr: u8,
    typing_set: bool,
    /// Vertical scroll offset in lines.
    pub scroll: usize,
    /// Undo / redo snapshots of the whole text and rich-text state.
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    dirty: bool,
    /// Real RichEdit control this editor is attached to, if any,
    /// stored as its raw address: `HWND` is a raw pointer and not
    /// `Send`, and `Editor` lives in the `Sync` `UiCell` static in
    /// `main.rs`. Styles applied here are also driven into it with
    /// `EM_SETCHARFORMAT` / `EM_SETPARAFORMAT` / `EM_INSERTTABLE`.
    /// The crate's own window is a custom Direct2D editor (like the
    /// original), so this is `None` unless a host attaches one.
    #[cfg(windows)]
    richedit: Option<usize>,
}

impl Editor {
    pub fn new() -> Editor {
        Editor {
            lines: vec![String::new()],
            attrs: vec![Vec::new()],
            meta: vec![ParaMeta::default()],
            ..Default::default()
        }
    }

    /// `editor::SetNote` — load a note into the editor.
    pub fn set_note(&mut self, note: &Note) {
        self.lines = note.paras.iter().map(|p| p.text.clone()).collect();
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.attrs = note
            .paras
            .iter()
            .map(|p| {
                let n = p.text.chars().count();
                let mut at = p.at.clone();
                at.resize(n, 0);
                at
            })
            .collect();
        if self.attrs.is_empty() {
            self.attrs.push(Vec::new());
        }
        self.meta = note.paras.iter().map(ParaMeta::from_para).collect();
        if self.meta.is_empty() {
            self.meta.push(ParaMeta::default());
        }
        self.caret_line = 0;
        self.caret_col = 0;
        self.anchor_line = 0;
        self.anchor_col = 0;
        self.typing_attr = 0;
        self.typing_set = false;
        self.scroll = 0;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
    }

    /// `editor::Current` — write the editor text (with its
    /// rich-text attributes) back into a note.
    pub fn current(&self, note: &mut Note) {
        self.normalize_check();
        note.paras = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                self.meta[i].to_para(l.clone(), self.attrs[i].clone())
            })
            .collect();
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

    /// Safety net: keep `attrs` / `meta` parallel to `lines`
    /// (pad attribute bytes with 0, truncate extras).
    fn normalize(&mut self) {
        let n = self.lines.len();
        self.attrs.resize_with(n, Vec::new);
        self.meta.resize_with(n, ParaMeta::default);
        for i in 0..n {
            let chars = self.lines[i].chars().count();
            self.attrs[i].resize(chars, 0);
        }
    }

    fn normalize_check(&self) {
        debug_assert_eq!(self.attrs.len(), self.lines.len());
        debug_assert_eq!(self.meta.len(), self.lines.len());
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            lines: self.lines.clone(),
            attrs: self.attrs.clone(),
            meta: self.meta.clone(),
            caret_line: self.caret_line,
            caret_col: self.caret_col,
            anchor_line: self.anchor_line,
            anchor_col: self.anchor_col,
        }
    }

    fn restore(&mut self, s: Snapshot) {
        self.lines = s.lines;
        self.attrs = s.attrs;
        self.meta = s.meta;
        self.caret_line = s.caret_line;
        self.caret_col = s.caret_col;
        self.anchor_line = s.anchor_line;
        self.anchor_col = s.anchor_col;
        self.clamp_caret();
    }

    fn push_undo(&mut self) {
        self.undo.push(self.snapshot());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// `editor::Undo`.
    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(prev);
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// `editor::Redo`.
    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(next);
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
        self.normalize();
        self.caret_line = self.caret_line.min(self.lines.len() - 1);
        let len = self.lines[self.caret_line].len();
        self.caret_col = self.caret_col.min(len);
        // keep the caret on a char boundary
        while self.caret_col > 0 && !self.lines[self.caret_line].is_char_boundary(self.caret_col) {
            self.caret_col -= 1;
        }
        self.anchor_line = self.anchor_line.min(self.lines.len() - 1);
        let alen = self.lines[self.anchor_line].len();
        self.anchor_col = self.anchor_col.min(alen);
        while self.anchor_col > 0 && !self.lines[self.anchor_line].is_char_boundary(self.anchor_col)
        {
            self.anchor_col -= 1;
        }
    }

    fn col_chars(&self) -> usize {
        self.lines[self.caret_line][..self.caret_col].chars().count()
    }

    /// Byte column -> character column within a line.
    fn byte_to_char(&self, line: usize, byte_col: usize) -> usize {
        self.lines[line][..byte_col.min(self.lines[line].len())]
            .chars()
            .count()
    }

    /// Character column -> byte column within a line.
    fn char_to_byte(&self, line: usize, char_col: usize) -> usize {
        char_col_to_byte(&self.lines[line], char_col)
    }

    /// Collapse the selection to the caret.
    fn collapse_selection(&mut self) {
        self.anchor_line = self.caret_line;
        self.anchor_col = self.caret_col;
    }

    /// `AttrAtCaret` — the attributes newly typed text gets: the
    /// pending typing attributes if set, else the attributes of the
    /// character before the caret, else the first character's.
    fn attr_at_caret(&self) -> u8 {
        if self.typing_set {
            return self.typing_attr;
        }
        let line = self.caret_line;
        let ch = self.byte_to_char(line, self.caret_col);
        if ch > 0 {
            self.attrs[line].get(ch - 1).copied().unwrap_or(0)
        } else {
            self.attrs[line].first().copied().unwrap_or(0)
        }
    }

    /// `editor::HasSelection`.
    pub fn has_selection(&self) -> bool {
        self.caret_line != self.anchor_line || self.caret_col != self.anchor_col
    }

    /// Ordered selection ends as ((line, char_col), (line, char_col)).
    fn sel_ordered(&self) -> Option<((usize, usize), (usize, usize))> {
        if !self.has_selection() {
            return None;
        }
        let c = (self.caret_line, self.byte_to_char(self.caret_line, self.caret_col));
        let a = (
            self.anchor_line,
            self.byte_to_char(self.anchor_line, self.anchor_col),
        );
        Some(if c <= a { (c, a) } else { (a, c) })
    }

    /// `SelParas` — the paragraph range a paragraph-level command
    /// touches: the lines the selection spans, not counting a final
    /// line the selection only touches at column 0; the caret line
    /// when there is no selection.
    fn sel_para_range(&self) -> (usize, usize) {
        match self.sel_ordered() {
            Some(((sl, _), (el, ec))) => {
                let mut b = el;
                if ec == 0 && el > sl {
                    b = el - 1;
                }
                (sl, b)
            }
            None => (self.caret_line, self.caret_line),
        }
    }

    /// `editor::SelectAll`.
    pub fn select_all(&mut self) {
        if self.lines.is_empty() {
            return;
        }
        self.anchor_line = 0;
        self.anchor_col = 0;
        self.caret_line = self.lines.len() - 1;
        self.caret_col = self.lines[self.caret_line].len();
    }

    /// Set the selection explicitly (byte columns, clamped).
    pub fn set_selection(&mut self, a_line: usize, a_col: usize, b_line: usize, b_col: usize) {
        if self.lines.is_empty() {
            return;
        }
        self.anchor_line = a_line.min(self.lines.len() - 1);
        self.anchor_col = a_col.min(self.lines[self.anchor_line].len());
        self.caret_line = b_line.min(self.lines.len() - 1);
        self.caret_col = b_col.min(self.lines[self.caret_line].len());
        self.clamp_caret();
    }

    /// Move the caret, keeping the anchor (shift-click / drag).
    pub fn select_to(&mut self, line: usize, char_col: usize) {
        if self.lines.is_empty() {
            return;
        }
        self.caret_line = line.min(self.lines.len() - 1);
        self.caret_col = char_col_to_byte(&self.lines[self.caret_line], char_col);
    }

    /// Selected text, paragraphs joined with `\n`.
    pub fn selected_text(&self) -> String {
        let Some(((sl, sc), (el, ec))) = self.sel_ordered() else {
            return String::new();
        };
        let mut out = String::new();
        for line in sl..=el {
            if line > sl {
                out.push('\n');
            }
            let from = if line == sl { sc } else { 0 };
            let to = if line == el { ec } else { self.lines[line].chars().count() };
            out.extend(self.lines[line].chars().skip(from).take(to - from));
        }
        out
    }
}

impl Editor {
    /// Split the line at the caret's character column, like the
    /// original's `SplitPara`: the new paragraph inherits list and
    /// indent, a heading style is demoted to body, and the caret
    /// moves to the start of the new paragraph.
    fn split_line(&mut self, line: usize, char_col: usize) {
        let byte = self.char_to_byte(line, char_col);
        let tail = self.lines[line][byte..].to_string();
        let tail_attrs = self.attrs[line][char_col..].to_vec();
        self.lines[line].truncate(byte);
        self.attrs[line].truncate(char_col);
        let mut m = self.meta[line].clone();
        if m.style <= dados::S_SUBHEADING {
            m.style = dados::S_BODY;
        }
        m.checked = false;
        m.collapsed = false;
        m.kind = dados::K_TEXT;
        m.src = String::new();
        self.lines.insert(line + 1, tail);
        self.attrs.insert(line + 1, tail_attrs);
        self.meta.insert(line + 1, m);
        self.caret_line = line + 1;
        self.caret_col = 0;
        self.collapse_selection();
    }

    /// Delete the selection, if any. Returns true when something
    /// was deleted. Mirrors the original's `DeleteRange` for text
    /// paragraphs (head of the first + tail of the last merged).
    fn delete_selection(&mut self) -> bool {
        let Some(((sl, sc), (el, ec))) = self.sel_ordered() else {
            return false;
        };
        if sl == el {
            let sb = self.char_to_byte(sl, sc);
            let eb = self.char_to_byte(sl, ec);
            self.lines[sl].replace_range(sb..eb, "");
            self.attrs[sl].drain(sc..ec);
        } else {
            let eb = self.char_to_byte(el, ec);
            let tail = self.lines[el][eb..].to_string();
            let tail_attrs = self.attrs[el][ec..].to_vec();
            let sb = self.char_to_byte(sl, sc);
            self.lines[sl].truncate(sb);
            self.attrs[sl].truncate(sc);
            self.lines[sl].push_str(&tail);
            self.attrs[sl].extend_from_slice(&tail_attrs);
            self.lines.drain(sl + 1..=el);
            self.attrs.drain(sl + 1..=el);
            self.meta.drain(sl + 1..=el);
        }
        self.caret_line = sl;
        self.caret_col = self.char_to_byte(sl, sc);
        self.collapse_selection();
        self.typing_set = false;
        true
    }

    /// `editor::OnChar` — insert a character (or handle Enter / Tab).
    /// Returns true if the key was consumed.
    pub fn on_char(&mut self, c: char) -> bool {
        match c {
            '\r' | '\n' => {
                self.push_undo();
                // Enter on a file / table-row paragraph without a
                // selection: insert a new paragraph / row below.
                if !self.has_selection()
                    && (self.meta[self.caret_line].kind == dados::K_FILE
                        || self.meta[self.caret_line].kind == dados::K_ROW)
                {
                    let i = self.caret_line;
                    if self.meta[i].kind == dados::K_FILE {
                        self.lines.insert(i + 1, String::new());
                        self.attrs.insert(i + 1, Vec::new());
                        self.meta.insert(i + 1, ParaMeta::default());
                    } else {
                        let empty = self.lines[i].chars().all(|c| c == '\t');
                        let prev_row =
                            i > 0 && self.meta[i - 1].kind == dados::K_ROW;
                        let next_row = i + 1 < self.lines.len()
                            && self.meta[i + 1].kind == dados::K_ROW;
                        if empty && !next_row && prev_row {
                            self.meta[i].kind = dados::K_TEXT;
                            self.lines[i].clear();
                            self.attrs[i].clear();
                        } else {
                            let cols = self.table_cols(i);
                            let row = "\t".repeat(cols.saturating_sub(1));
                            let mut m = ParaMeta::default();
                            m.kind = dados::K_ROW;
                            self.lines.insert(i + 1, row.clone());
                            self.attrs.insert(i + 1, vec![0; row.chars().count()]);
                            self.meta.insert(i + 1, m);
                        }
                    }
                    self.caret_line = i + 1;
                    self.caret_col = 0;
                    self.collapse_selection();
                    self.typing_set = false;
                    self.dirty = true;
                    return true;
                }
                self.delete_selection();
                let i = self.caret_line;
                if self.meta[i].list != dados::L_NONE && self.lines[i].is_empty() {
                    // Empty list item + Enter: dedent, then drop the list.
                    if self.meta[i].indent > 0 {
                        self.meta[i].indent -= 1;
                    } else {
                        self.meta[i].list = dados::L_NONE;
                    }
                } else if self.byte_to_char(i, self.caret_col) == 0 && !self.lines[i].is_empty() {
                    // Caret at the start of a non-empty paragraph:
                    // insert a copy of it above.
                    let mut m = self.meta[i].clone();
                    m.checked = false;
                    m.collapsed = false;
                    self.lines.insert(i, String::new());
                    self.attrs.insert(i, Vec::new());
                    self.meta.insert(i, m);
                    self.caret_line = i + 1;
                    self.caret_col = 0;
                    self.collapse_selection();
                } else {
                    let ch = self.byte_to_char(i, self.caret_col);
                    self.split_line(i, ch);
                }
                self.typing_set = false;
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
                self.delete_selection();
                let attr = self.attr_at_caret();
                let ch = self.byte_to_char(self.caret_line, self.caret_col);
                self.lines[self.caret_line].insert_str(self.caret_col, "    ");
                for k in 0..4 {
                    self.attrs[self.caret_line].insert(ch + k, attr);
                }
                self.caret_col += 4;
                self.collapse_selection();
                self.dirty = true;
                true
            }
            c if !c.is_control() => {
                // Markdown-style auto-list: typing a space at the end
                // of a line that is exactly `*`, `-`, `1.` or `[]`
                // turns the paragraph into that list kind.
                if c == ' '
                    && !self.has_selection()
                    && self.meta[self.caret_line].kind == dados::K_TEXT
                    && self.meta[self.caret_line].list == dados::L_NONE
                    && self.meta[self.caret_line].style != dados::S_MONO
                    && self.byte_to_char(self.caret_line, self.caret_col)
                        == self.lines[self.caret_line].chars().count()
                {
                    let kind = match self.lines[self.caret_line].as_str() {
                        "*" | "\u{2022}" => Some(dados::L_BULLET),
                        "-" | "\u{2013}" => Some(dados::L_DASH),
                        "1." | "1)" => Some(dados::L_NUMBER),
                        "[]" | "[ ]" => Some(dados::L_CHECK),
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        self.push_undo();
                        let i = self.caret_line;
                        self.lines[i].clear();
                        self.attrs[i].clear();
                        self.meta[i].list = kind;
                        if self.meta[i].style <= dados::S_SUBHEADING {
                            self.meta[i].style = dados::S_BODY;
                        }
                        self.caret_col = 0;
                        self.collapse_selection();
                        self.dirty = true;
                        return true;
                    }
                }
                // Typing into a file paragraph inserts a text
                // paragraph below it first.
                if !self.has_selection() && self.meta[self.caret_line].kind == dados::K_FILE {
                    self.push_undo();
                    let i = self.caret_line;
                    self.lines.insert(i + 1, String::new());
                    self.attrs.insert(i + 1, Vec::new());
                    self.meta.insert(i + 1, ParaMeta::default());
                    self.caret_line = i + 1;
                    self.caret_col = 0;
                    self.collapse_selection();
                }
                let attr = self.attr_at_caret();
                self.push_undo();
                self.delete_selection();
                let ch = self.byte_to_char(self.caret_line, self.caret_col);
                self.lines[self.caret_line].insert(self.caret_col, c);
                self.attrs[self.caret_line].insert(ch, attr);
                // Like the original, the pending typing attributes
                // keep the value just typed with.
                self.typing_attr = attr;
                self.caret_col += c.len_utf8();
                self.collapse_selection();
                self.dirty = true;
                true
            }
            _ => false,
        }
    }

    /// Backspace: delete the char before the caret, or merge lines.
    pub fn backspace(&mut self) {
        if self.has_selection() {
            self.push_undo();
            self.delete_selection();
            self.dirty = true;
            return;
        }
        let ch = self.byte_to_char(self.caret_line, self.caret_col);
        if ch > 0 {
            self.push_undo();
            let prev_start = self.lines[self.caret_line][..self.caret_col]
                .char_indices()
                .last()
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.lines[self.caret_line].remove(prev_start);
            self.attrs[self.caret_line].remove(ch - 1);
            self.caret_col = prev_start;
            self.collapse_selection();
            self.dirty = true;
        } else if self.caret_line > 0 {
            self.push_undo();
            let tail = self.lines.remove(self.caret_line);
            let tail_attrs = self.attrs.remove(self.caret_line);
            self.meta.remove(self.caret_line);
            self.caret_line -= 1;
            self.caret_col = self.lines[self.caret_line].len();
            self.lines[self.caret_line].push_str(&tail);
            self.attrs[self.caret_line].extend_from_slice(&tail_attrs);
            self.collapse_selection();
            self.dirty = true;
        }
    }

    /// Delete: delete the char after the caret, or merge with next line.
    pub fn delete_forward(&mut self) {
        if self.has_selection() {
            self.push_undo();
            self.delete_selection();
            self.dirty = true;
            return;
        }
        let len = self.lines[self.caret_line].len();
        if self.caret_col < len {
            self.push_undo();
            let ch = self.byte_to_char(self.caret_line, self.caret_col);
            self.lines[self.caret_line].remove(self.caret_col);
            self.attrs[self.caret_line].remove(ch);
            self.collapse_selection();
            self.dirty = true;
        } else if self.caret_line + 1 < self.lines.len() {
            self.push_undo();
            let tail = self.lines.remove(self.caret_line + 1);
            let tail_attrs = self.attrs.remove(self.caret_line + 1);
            self.meta.remove(self.caret_line + 1);
            self.lines[self.caret_line].push_str(&tail);
            self.attrs[self.caret_line].extend_from_slice(&tail_attrs);
            self.collapse_selection();
            self.dirty = true;
        }
    }

    /// `editor::OnKey` — virtual-key handling. Returns true if consumed.
    /// VK codes are passed as raw `u32` (0x25..0x28 arrows, 0x24 Home,
    /// 0x23 End, 0x21 PageUp, 0x22 PageDown, 0x2E Delete, 0x08 Backspace).
    /// Plain caret moves collapse the selection (like the original's
    /// `move()` helper, which also clears the pending typing attrs).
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
                self.collapse_selection();
                self.typing_set = false;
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
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x26 => {
                // Up
                if self.caret_line > 0 {
                    let chars = self.col_chars();
                    self.caret_line -= 1;
                    self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                }
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x28 => {
                // Down
                if self.caret_line + 1 < self.lines.len() {
                    let chars = self.col_chars();
                    self.caret_line += 1;
                    self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                }
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x24 => {
                // Home
                self.caret_col = 0;
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x23 => {
                // End
                self.caret_col = self.lines[self.caret_line].len();
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x21 => {
                // PageUp
                let chars = self.col_chars();
                self.caret_line = self.caret_line.saturating_sub(20);
                self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                self.collapse_selection();
                self.typing_set = false;
                true
            }
            0x22 => {
                // PageDown
                let chars = self.col_chars();
                self.caret_line = (self.caret_line + 20).min(self.lines.len() - 1);
                self.caret_col = char_col_to_byte(&self.lines[self.caret_line], chars);
                self.collapse_selection();
                self.typing_set = false;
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
        self.collapse_selection();
        self.typing_set = false;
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

    /// Number of columns of the table the paragraph `i` belongs to
    /// (`TableCols` in the original): the widest row of the
    /// contiguous `K_ROW` block, counting tab-separated cells.
    fn table_cols(&self, i: usize) -> usize {
        let (a, b) = self.table_block(i);
        let mut n = 1;
        for k in a..=b {
            n = n.max(self.lines[k].chars().filter(|&c| c == '\t').count() + 1);
        }
        n
    }

    /// Contiguous `K_ROW` block containing paragraph `i`.
    fn table_block(&self, i: usize) -> (usize, usize) {
        let mut a = i;
        while a > 0 && self.meta[a - 1].kind == dados::K_ROW {
            a -= 1;
        }
        let mut b = i;
        while b + 1 < self.lines.len() && self.meta[b + 1].kind == dados::K_ROW {
            b += 1;
        }
        (a, b)
    }
}

fn char_col_to_byte(line: &str, char_col: usize) -> usize {
    line.char_indices()
        .nth(char_col)
        .map(|(i, _)| i)
        .unwrap_or(line.len())
}

/// Character column where cell `col` starts in a tab-separated row.
fn cell_start_chars(text: &str, col: usize) -> usize {
    let mut byte = 0;
    for _ in 0..col {
        match text[byte..].find('\t') {
            Some(off) => byte += off + 1,
            None => return text.chars().count(),
        }
    }
    text[..byte].chars().count()
}

/// Character column where cell `col` ends (the tab after it, or the
/// end of the row) in a tab-separated row.
fn cell_end_chars(text: &str, col: usize) -> usize {
    let start = cell_start_chars(text, col);
    let start_byte = char_col_to_byte(text, start);
    match text[start_byte..].find('\t') {
        Some(off) => text[..start_byte + off].chars().count(),
        None => text.chars().count(),
    }
}

impl Editor {
    /// `editor::ApplyStyle` + `ToggleAttr` + `SetHighlight` +
    /// `ToggleList` + `Indent` + `ToggleChecked` + `InsertTable` /
    /// `Table`, dispatched by style name. Applies to the current
    /// selection, or to the pending typing attributes when there is
    /// no selection (like the original). Returns true when the name
    /// was recognised and applied; unknown names return false
    /// instead of panicking. When a RichEdit is attached, the same
    /// style is also driven into it (best effort).
    pub fn apply_style(&mut self, style: &str) -> bool {
        let Some(cmd) = parse_style(style) else {
            return false;
        };
        self.normalize();
        let applied = match cmd {
            StyleCmd::ToggleAttr(flag) => {
                self.toggle_attr(flag);
                true
            }
            StyleCmd::ParaStyle(s) => {
                self.apply_para_style(s);
                true
            }
            StyleCmd::ToggleList(kind) => {
                self.toggle_list(kind);
                true
            }
            StyleCmd::Highlight(h) => {
                self.set_highlight(h);
                true
            }
            StyleCmd::Indent(d) => {
                self.indent_by(d);
                true
            }
            StyleCmd::ToggleChecked => {
                self.toggle_checked();
                true
            }
            StyleCmd::InsertTable(rows, cols) => self.insert_table(rows, cols),
            StyleCmd::TableOp(op) => self.table_op(op),
            StyleCmd::Align(a) => {
                let (p, q) = self.sel_para_range();
                self.push_undo();
                for i in p..=q {
                    self.meta[i].align = a;
                }
                self.dirty = true;
                true
            }
            StyleCmd::Clear => {
                self.clear_formatting();
                true
            }
        };
        #[cfg(windows)]
        if applied {
            if let Some(hwnd) = self.attached_richedit() {
                let _ = self.apply_style_to_richedit(hwnd, style);
            }
        }
        applied
    }

    /// `editor::ToggleAttr` — toggle one attribute bit on the
    /// selection (clearing it when every selected character already
    /// has it, else setting it); with no selection, flip the
    /// pending typing attributes instead.
    fn toggle_attr(&mut self, flag: u8) {
        if !self.has_selection() {
            self.typing_attr = self.attr_at_caret() ^ flag;
            self.typing_set = true;
            return;
        }
        self.push_undo();
        let ((sl, sc), (el, ec)) = self.sel_ordered().unwrap();
        let mut all = true;
        'scan: for line in sl..=el {
            let from = if line == sl { sc } else { 0 };
            let to = if line == el { ec } else { self.attrs[line].len() };
            for &a in &self.attrs[line][from..to] {
                if (a & flag) == 0 {
                    all = false;
                    break 'scan;
                }
            }
        }
        for line in sl..=el {
            let from = if line == sl { sc } else { 0 };
            let to = if line == el { ec } else { self.attrs[line].len() };
            for a in &mut self.attrs[line][from..to] {
                if all {
                    *a &= !flag;
                } else {
                    *a |= flag;
                }
            }
        }
        self.dirty = true;
    }

    /// `editor::SetHighlight` — set (or clear, `h == 0`) the
    /// highlight colour of the selection; with no selection, set
    /// the pending typing attributes instead.
    fn set_highlight(&mut self, h: u8) {
        if !self.has_selection() {
            self.typing_attr = dados::with_hi(self.attr_at_caret(), h);
            self.typing_set = true;
            return;
        }
        self.push_undo();
        let ((sl, sc), (el, ec)) = self.sel_ordered().unwrap();
        for line in sl..=el {
            let from = if line == sl { sc } else { 0 };
            let to = if line == el { ec } else { self.attrs[line].len() };
            for a in &mut self.attrs[line][from..to] {
                *a = dados::with_hi(*a, h);
            }
        }
        self.dirty = true;
    }

    /// `editor::ApplyStyle` — set the paragraph style of every
    /// paragraph the selection touches (the caret paragraph when
    /// there is no selection). Heading styles un-collapse.
    fn apply_para_style(&mut self, style: u8) {
        let (a, b) = self.sel_para_range();
        self.push_undo();
        for i in a..=b {
            self.meta[i].style = style;
            if style > dados::S_SUBHEADING {
                self.meta[i].collapsed = false;
            }
        }
        self.dirty = true;
    }

    /// `editor::ToggleList` — toggle a list kind on every text
    /// paragraph the selection touches (clearing it when all of
    /// them already have it). `L_NONE` clears the list outright.
    fn toggle_list(&mut self, kind: u8) {
        let (a, b) = self.sel_para_range();
        let all = kind != dados::L_NONE
            && (a..=b).all(|i| self.meta[i].list == kind);
        self.push_undo();
        for i in a..=b {
            if self.meta[i].kind != dados::K_TEXT {
                continue;
            }
            self.meta[i].list = if all || kind == dados::L_NONE {
                dados::L_NONE
            } else {
                kind
            };
            if !all && kind != dados::L_NONE && self.meta[i].style != dados::S_MONO {
                if self.meta[i].style <= dados::S_SUBHEADING && self.lines[i].is_empty() {
                    self.meta[i].style = dados::S_BODY;
                }
            }
            self.meta[i].checked = false;
        }
        self.dirty = true;
    }

    /// `editor::Indent` — indent (`d > 0`) or outdent, clamped 0..=8.
    fn indent_by(&mut self, d: i32) {
        let (a, b) = self.sel_para_range();
        self.push_undo();
        for i in a..=b {
            self.meta[i].indent = (self.meta[i].indent as i32 + d).clamp(0, 8) as u8;
        }
        self.dirty = true;
    }

    /// `editor::ToggleChecked` — flip the checkbox of every
    /// checklist paragraph the selection touches.
    fn toggle_checked(&mut self) {
        let (a, b) = self.sel_para_range();
        self.push_undo();
        for i in a..=b {
            if self.meta[i].list == dados::L_CHECK {
                self.meta[i].checked = !self.meta[i].checked;
            }
        }
        self.dirty = true;
    }

    /// Clear the character attributes (bold / italic / underline /
    /// strikethrough / highlight) of the selection, or of the
    /// pending typing attributes when there is no selection.
    fn clear_formatting(&mut self) {
        if !self.has_selection() {
            self.typing_attr = 0;
            self.typing_set = true;
            return;
        }
        self.push_undo();
        let ((sl, sc), (el, ec)) = self.sel_ordered().unwrap();
        for line in sl..=el {
            let from = if line == sl { sc } else { 0 };
            let to = if line == el { ec } else { self.attrs[line].len() };
            for a in &mut self.attrs[line][from..to] {
                *a = 0;
            }
        }
        self.dirty = true;
    }

    /// `editor::InsertTable` — insert a `rows` x `cols` table at the
    /// caret, as `K_ROW` paragraphs with tab-separated cells,
    /// exactly like the original (an empty text paragraph is
    /// replaced; the caret paragraph is split when the caret is in
    /// the middle of its text; a text paragraph always follows the
    /// table). The caret lands at the first cell.
    pub fn insert_table(&mut self, rows: usize, cols: usize) -> bool {
        let rows = rows.clamp(1, 20);
        let cols = cols.clamp(1, 10);
        self.push_undo();
        self.delete_selection();
        let i = self.caret_line;
        let row_text = "\t".repeat(cols - 1);
        let row_attrs = vec![0u8; cols - 1];
        let mut row_meta = ParaMeta::default();
        row_meta.kind = dados::K_ROW;
        let first: usize;
        if self.meta[i].kind == dados::K_TEXT && self.lines[i].is_empty() {
            self.lines[i] = row_text.clone();
            self.attrs[i] = row_attrs.clone();
            self.meta[i] = row_meta.clone();
            first = i;
            for k in 1..rows {
                self.lines.insert(first + k, row_text.clone());
                self.attrs.insert(first + k, row_attrs.clone());
                self.meta.insert(first + k, row_meta.clone());
            }
        } else {
            if self.meta[i].kind == dados::K_TEXT {
                let ch = self.byte_to_char(i, self.caret_col);
                let len = self.lines[i].chars().count();
                if ch > 0 && ch < len {
                    self.split_line(i, ch);
                    first = i + 1;
                } else if ch == 0 && !self.lines[i].is_empty() {
                    first = i;
                } else {
                    first = i + 1;
                }
            } else {
                first = i + 1;
            }
            for k in 0..rows {
                self.lines.insert(first + k, row_text.clone());
                self.attrs.insert(first + k, row_attrs.clone());
                self.meta.insert(first + k, row_meta.clone());
            }
        }
        let last = first + rows - 1;
        if last + 1 >= self.lines.len() || self.meta[last + 1].kind != dados::K_TEXT {
            self.lines.insert(last + 1, String::new());
            self.attrs.insert(last + 1, Vec::new());
            self.meta.insert(last + 1, ParaMeta::default());
        }
        self.caret_line = first;
        self.caret_col = 0;
        self.collapse_selection();
        self.typing_set = false;
        self.dirty = true;
        true
    }

    /// `editor::Table` — row/column operations on the table the
    /// caret is in. Returns false (and changes nothing) when the
    /// caret is not in a table.
    pub fn table_op(&mut self, op: u8) -> bool {
        if self.meta[self.caret_line].kind != dados::K_ROW {
            return false;
        }
        let (a, b) = self.table_block(self.caret_line);
        let col = self.lines[self.caret_line][..self.caret_col]
            .chars()
            .filter(|&c| c == '\t')
            .count();
        let cols = self.table_cols(self.caret_line);
        if op == T_DEL_COL && cols <= 1 {
            return false;
        }
        self.push_undo();
        self.collapse_selection();
        match op {
            T_ADD_ROW => {
                let row = "\t".repeat(cols.saturating_sub(1));
                let mut m = ParaMeta::default();
                m.kind = dados::K_ROW;
                let at = self.caret_line;
                self.lines.insert(at + 1, row.clone());
                self.attrs.insert(at + 1, vec![0; row.chars().count()]);
                self.meta.insert(at + 1, m);
                self.caret_line = at + 1;
                self.caret_col = 0;
            }
            T_ADD_COL => {
                for i in a..=b {
                    while self.lines[i].chars().filter(|&c| c == '\t').count() < cols - 1 {
                        self.lines[i].push('\t');
                        self.attrs[i].push(0);
                    }
                    let e = cell_end_chars(&self.lines[i], col);
                    let eb = char_col_to_byte(&self.lines[i], e);
                    self.lines[i].insert(eb, '\t');
                    self.attrs[i].insert(e, 0);
                }
                let e = cell_end_chars(&self.lines[self.caret_line], col);
                let n = self.lines[self.caret_line].chars().count();
                self.caret_col =
                    char_col_to_byte(&self.lines[self.caret_line], (e + 1).min(n));
            }
            T_DEL_ROW => {
                if a == b {
                    self.meta[a].kind = dados::K_TEXT;
                    self.lines[a].clear();
                    self.attrs[a].clear();
                    self.caret_line = a;
                    self.caret_col = 0;
                } else {
                    let at = self.caret_line;
                    self.lines.remove(at);
                    self.attrs.remove(at);
                    self.meta.remove(at);
                    self.caret_line = at.min(b - 1);
                    self.caret_col = 0;
                }
            }
            T_DEL_COL => {
                for i in a..=b {
                    let n = self.lines[i].chars().count();
                    let mut s = cell_start_chars(&self.lines[i], col);
                    let mut e = cell_end_chars(&self.lines[i], col);
                    if s > n {
                        continue;
                    }
                    if e < n {
                        e += 1;
                    } else if s > 0 {
                        s -= 1;
                    }
                    let sb = char_col_to_byte(&self.lines[i], s);
                    let eb = char_col_to_byte(&self.lines[i], e);
                    self.lines[i].replace_range(sb..eb, "");
                    self.attrs[i].drain(s..e);
                }
                self.caret_col = 0;
            }
            _ => {
                // T_TO_TEXT (and anything else): convert the table
                // back to plain text paragraphs.
                for i in a..=b {
                    self.meta[i].kind = dados::K_TEXT;
                }
            }
        }
        self.collapse_selection();
        self.dirty = true;
        true
    }

    /// `editor::CurrentStyle`.
    pub fn current_style(&self) -> u8 {
        self.meta[self.caret_line].style
    }

    /// `editor::CurrentList`.
    pub fn current_list(&self) -> u8 {
        self.meta[self.caret_line].list
    }

    /// `editor::CurrentAttrs` — the attributes at the start of the
    /// selection, or at the caret.
    pub fn current_attrs(&self) -> u8 {
        if let Some(((sl, sc), _)) = self.sel_ordered() {
            self.attrs[sl].get(sc).copied().unwrap_or(0)
        } else {
            self.attr_at_caret()
        }
    }

    /// Attribute byte of one character (0 when out of range).
    pub fn attr_at(&self, line: usize, char_col: usize) -> u8 {
        self.attrs
            .get(line)
            .and_then(|a| a.get(char_col))
            .copied()
            .unwrap_or(0)
    }

    /// Paragraph style of one line (`S_BODY` when out of range).
    pub fn style_at(&self, line: usize) -> u8 {
        self.meta.get(line).map(|m| m.style).unwrap_or(dados::S_BODY)
    }

    /// List kind of one line (`L_NONE` when out of range).
    pub fn list_at(&self, line: usize) -> u8 {
        self.meta.get(line).map(|m| m.list).unwrap_or(dados::L_NONE)
    }

    /// Indent level of one line (0 when out of range).
    pub fn indent_at(&self, line: usize) -> u8 {
        self.meta.get(line).map(|m| m.indent).unwrap_or(0)
    }

    /// Checklist state of one line (false when out of range).
    pub fn checked_at(&self, line: usize) -> bool {
        self.meta.get(line).map(|m| m.checked).unwrap_or(false)
    }

    /// Paragraph kind of one line (`K_TEXT` when out of range).
    pub fn kind_at(&self, line: usize) -> u8 {
        self.meta.get(line).map(|m| m.kind).unwrap_or(dados::K_TEXT)
    }
}

/// Highlight colours (light theme) from `HiBack` / `HiText` in
/// `src/notas/editor.cpp`, as `COLORREF` (0x00BBGGRR) pairs of
/// (background, text): purple, pink, orange, teal, blue.
#[cfg(windows)]
const HI_COLORS: [(COLORREF, COLORREF); dados::HI_COUNT] = [
    (COLORREF(0xFA6BB0), COLORREF(0xD9458C)),
    (COLORREF(0x8C4DFF), COLORREF(0x732EDB)),
    (COLORREF(0x2694FF), COLORREF(0x006BD9)),
    (COLORREF(0xB8D133), COLORREF(0x7A8C00)),
    (COLORREF(0xFF9940), COLORREF(0xE67300)),
];

/// The real RichEdit side of `apply_style`: the same styles driven
/// into a genuine RichEdit control with the Win32 messages, using
/// the call shapes already proven in `c-theme-textedit`.
#[cfg(windows)]
impl Editor {
    /// Attach a real RichEdit control (`MSFTEDIT_CLASS`,
    /// `RICHEDIT50W`). Styles applied with `apply_style` are then
    /// also sent to it. The crate's own window is a custom
    /// Direct2D editor (like the original, which never used
    /// RichEdit), so nothing attaches one by default.
    pub fn attach_richedit(&mut self, hwnd: HWND) {
        self.richedit = Some(hwnd.0 as usize);
    }

    pub fn detach_richedit(&mut self) {
        self.richedit = None;
    }

    pub fn attached_richedit(&self) -> Option<HWND> {
        self.richedit.map(|a| HWND(a as *mut core::ffi::c_void))
    }

    fn cf2() -> CHARFORMAT2W {
        let mut cf = CHARFORMAT2W::default();
        cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
        cf
    }

    fn pf2() -> PARAFORMAT2 {
        let mut pf = PARAFORMAT2::default();
        pf.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
        pf
    }

    fn set_face(cf: &mut CHARFORMAT2W, face: &str) {
        for (i, u) in face.encode_utf16().take(31).enumerate() {
            cf.Base.szFaceName[i] = u;
        }
    }

    fn send(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) {
        unsafe {
            SendMessageW(hwnd, msg, w, l);
        }
    }

    /// Absolute UTF-16 offsets of the model selection, assuming the
    /// RichEdit holds the same text with `\r\n` line breaks
    /// (2 units per break). `None` when there is no selection, in
    /// which case the RichEdit's own caret/selection is left alone
    /// (an empty selection still sets the typing format there).
    fn selection_utf16_range(&self) -> Option<(i32, i32)> {
        let ((sl, sc), (el, ec)) = self.sel_ordered()?;
        let abs = |line: usize, cc: usize| -> i32 {
            let mut n: i32 = 0;
            for l in 0..line {
                n += self.lines[l].encode_utf16().count() as i32 + 2;
            }
            n += self.lines[line]
                .chars()
                .take(cc)
                .map(|c| c.len_utf16() as i32)
                .sum::<i32>();
            n
        };
        Some((abs(sl, sc), abs(el, ec)))
    }

    /// Drive one parsed style into a real RichEdit control.
    /// Returns false for styles RichEdit has no native equivalent
    /// for — dash lists, checklists, checklist toggling and table
    /// row/column ops (those still apply to the editor model).
    /// Also false for unknown style names.
    pub fn apply_style_to_richedit(&self, hwnd: HWND, style: &str) -> bool {
        let Some(cmd) = parse_style(style) else {
            return false;
        };
        // Mirror the model selection in the RichEdit first, so the
        // formatting lands on the same text.
        if let Some((min, max)) = self.selection_utf16_range() {
            let chrg = CHARRANGE { cpMin: min, cpMax: max };
            Self::send(
                hwnd,
                EM_EXSETSEL,
                WPARAM(0),
                LPARAM(&chrg as *const CHARRANGE as isize),
            );
        }
        match cmd {
            StyleCmd::ToggleAttr(flag) => {
                let (mask, eff) = match flag {
                    dados::A_BOLD => (CFM_BOLD, CFE_BOLD),
                    dados::A_ITALIC => (CFM_ITALIC, CFE_ITALIC),
                    dados::A_UNDER => (CFM_UNDERLINE, CFE_UNDERLINE),
                    _ => (CFM_STRIKEOUT, CFE_STRIKEOUT),
                };
                let mut cur = Self::cf2();
                cur.Base.dwMask = CFM_ALL2;
                unsafe {
                    SendMessageW(
                        hwnd,
                        EM_GETCHARFORMAT,
                        WPARAM(SCF_SELECTION as usize),
                        LPARAM(&mut cur as *mut CHARFORMAT2W as isize),
                    );
                }
                let on = (cur.Base.dwMask.0 & mask.0) != 0
                    && (cur.Base.dwEffects.0 & eff.0) != 0;
                let mut n = Self::cf2();
                n.Base.dwMask = mask;
                n.Base.dwEffects = if on { CFE_EFFECTS(0) } else { eff };
                Self::send(
                    hwnd,
                    EM_SETCHARFORMAT,
                    WPARAM(SCF_SELECTION as usize),
                    LPARAM(&n as *const CHARFORMAT2W as isize),
                );
                true
            }
            StyleCmd::ParaStyle(s) => {
                // Paragraph styles are size + weight + face:
                // title 24pt bold, heading 18pt bold, subheading
                // 14pt bold, body 13pt, mono 12pt Consolas.
                let mut cf = Self::cf2();
                cf.Base.dwMask = CFM_SIZE | CFM_BOLD | CFM_FACE;
                cf.Base.yHeight = style_size_pt(s) * 20;
                cf.Base.dwEffects = if s == dados::S_TITLE
                    || s == dados::S_HEADING
                    || s == dados::S_SUBHEADING
                {
                    CFE_BOLD
                } else {
                    CFE_EFFECTS(0)
                };
                Self::set_face(
                    &mut cf,
                    if s == dados::S_MONO { "Consolas" } else { "Segoe UI" },
                );
                Self::send(
                    hwnd,
                    EM_SETCHARFORMAT,
                    WPARAM(SCF_SELECTION as usize),
                    LPARAM(&cf as *const CHARFORMAT2W as isize),
                );
                true
            }
            StyleCmd::ToggleList(kind) => {
                let target = match kind {
                    dados::L_BULLET => Some(PFN_BULLET),
                    dados::L_NUMBER => Some(PFN_ARABIC),
                    dados::L_NONE => Some(PARAFORMAT_NUMBERING(0)),
                    // Dash and checklist have no native RichEdit
                    // numbering style.
                    _ => None,
                };
                let Some(target) = target else {
                    return false;
                };
                let mut cur = Self::pf2();
                cur.Base.dwMask = PFM_NUMBERING;
                unsafe {
                    SendMessageW(
                        hwnd,
                        EM_GETPARAFORMAT,
                        WPARAM(0),
                        LPARAM(&mut cur as *mut PARAFORMAT2 as isize),
                    );
                }
                let mut pf = Self::pf2();
                pf.Base.dwMask = PFM_NUMBERING | PFM_OFFSET;
                if cur.Base.wNumbering == target && target.0 != 0 {
                    pf.Base.wNumbering = PARAFORMAT_NUMBERING(0);
                    pf.Base.dxOffset = 0;
                } else {
                    pf.Base.wNumbering = target;
                    pf.Base.dxOffset = if target.0 != 0 { 360 } else { 0 };
                }
                Self::send(
                    hwnd,
                    EM_SETPARAFORMAT,
                    WPARAM(0),
                    LPARAM(&pf as *const PARAFORMAT2 as isize),
                );
                true
            }
            StyleCmd::Highlight(h) => {
                let mut cf = Self::cf2();
                cf.Base.dwMask = CFM_BACKCOLOR | CFM_COLOR;
                if h == 0 {
                    cf.Base.dwEffects =
                        CFE_EFFECTS(CFE_AUTOBACKCOLOR.0 | CFE_AUTOCOLOR.0);
                } else {
                    let (back, text) = HI_COLORS[(h - 1) as usize];
                    cf.crBackColor = back;
                    cf.Base.crTextColor = text;
                }
                Self::send(
                    hwnd,
                    EM_SETCHARFORMAT,
                    WPARAM(SCF_SELECTION as usize),
                    LPARAM(&cf as *const CHARFORMAT2W as isize),
                );
                true
            }
            StyleCmd::Indent(d) => {
                let mut cur = Self::pf2();
                cur.Base.dwMask = PFM_STARTINDENT;
                unsafe {
                    SendMessageW(
                        hwnd,
                        EM_GETPARAFORMAT,
                        WPARAM(0),
                        LPARAM(&mut cur as *mut PARAFORMAT2 as isize),
                    );
                }
                let mut pf = Self::pf2();
                pf.Base.dwMask = PFM_STARTINDENT;
                // 390 twips = the original's 26-DIP indent step.
                pf.Base.dxStartIndent = (cur.Base.dxStartIndent + d * 390).max(0);
                Self::send(
                    hwnd,
                    EM_SETPARAFORMAT,
                    WPARAM(0),
                    LPARAM(&pf as *const PARAFORMAT2 as isize),
                );
                true
            }
            StyleCmd::Align(a) => {
                let mut pf = Self::pf2();
                pf.Base.dwMask = PFM_ALIGNMENT;
                pf.Base.wAlignment = match a {
                    ALIGN_CENTER => PFA_CENTER,
                    ALIGN_RIGHT => PFA_RIGHT,
                    ALIGN_JUSTIFY => PFA_JUSTIFY,
                    _ => PFA_LEFT,
                };
                Self::send(
                    hwnd,
                    EM_SETPARAFORMAT,
                    WPARAM(0),
                    LPARAM(&pf as *const PARAFORMAT2 as isize),
                );
                true
            }
            StyleCmd::InsertTable(rows, cols) => {
                let rows = rows.clamp(1, 20) as u8;
                let cols = cols.clamp(1, 10) as u8;
                let trp = TABLEROWPARMS {
                    cbRow: std::mem::size_of::<TABLEROWPARMS>() as u8,
                    cbCell: std::mem::size_of::<TABLECELLPARMS>() as u8,
                    cCell: cols,
                    cRow: rows,
                    ..Default::default()
                };
                let cells =
                    vec![TABLECELLPARMS { dxWidth: 1440, ..Default::default() }; cols as usize];
                Self::send(
                    hwnd,
                    EM_INSERTTABLE,
                    WPARAM(&trp as *const TABLEROWPARMS as usize),
                    LPARAM(cells.as_ptr() as isize),
                );
                true
            }
            StyleCmd::ToggleChecked | StyleCmd::TableOp(_) => false,
            StyleCmd::Clear => {
                let mut cf = Self::cf2();
                cf.Base.dwMask = CFM_MASK(
                    CFM_BOLD.0
                        | CFM_ITALIC.0
                        | CFM_UNDERLINE.0
                        | CFM_STRIKEOUT.0
                        | CFM_COLOR.0
                        | CFM_BACKCOLOR.0,
                );
                cf.Base.dwEffects =
                    CFE_EFFECTS(CFE_AUTOBACKCOLOR.0 | CFE_AUTOCOLOR.0);
                Self::send(
                    hwnd,
                    EM_SETCHARFORMAT,
                    WPARAM(SCF_SELECTION as usize),
                    LPARAM(&cf as *const CHARFORMAT2W as isize),
                );
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dados::Note;

    fn editor_with(text: &str) -> Editor {
        let mut n = Note::new(1, "f", "t");
        n.set_body_text(text);
        let mut ed = Editor::new();
        ed.set_note(&n);
        ed
    }

    #[test]
    fn bold_toggles_on_selection() {
        let mut ed = editor_with("hello world");
        ed.set_selection(0, 0, 0, 5);
        assert!(ed.apply_style("bold"));
        assert_eq!(ed.attr_at(0, 0), dados::A_BOLD);
        assert_eq!(ed.attr_at(0, 4), dados::A_BOLD);
        assert_eq!(ed.attr_at(0, 5), 0);
        assert!(ed.apply_style("bold"));
        assert_eq!(ed.attr_at(0, 0), 0);
    }

    #[test]
    fn bold_without_selection_sets_typing_attr() {
        let mut ed = editor_with("hello");
        ed.click(0, 0);
        assert!(ed.apply_style("bold"));
        assert!(ed.on_char('x'));
        assert_eq!(ed.attr_at(0, 0), dados::A_BOLD);
        assert_eq!(ed.attr_at(0, 1), 0);
    }

    #[test]
    fn para_style_and_list_toggle() {
        let mut ed = editor_with("hello");
        assert!(ed.apply_style("title"));
        assert_eq!(ed.style_at(0), dados::S_TITLE);
        assert!(ed.apply_style("bullet"));
        assert_eq!(ed.list_at(0), dados::L_BULLET);
        assert!(ed.apply_style("bullet"));
        assert_eq!(ed.list_at(0), dados::L_NONE);
        assert!(ed.apply_style("body"));
        assert_eq!(ed.style_at(0), dados::S_BODY);
    }

    #[test]
    fn highlight_sets_and_clears() {
        let mut ed = editor_with("hello");
        ed.select_all();
        assert!(ed.apply_style("highlight-2"));
        assert_eq!(dados::hi_of(ed.attr_at(0, 0)), 2);
        assert!(ed.apply_style("highlight-none"));
        assert_eq!(dados::hi_of(ed.attr_at(0, 0)), 0);
        assert!(!ed.apply_style("highlight-9"));
    }

    #[test]
    fn insert_table_creates_rows() {
        let mut ed = editor_with("");
        assert!(ed.apply_style("table:2x3"));
        assert_eq!(ed.line_count(), 3);
        assert_eq!(ed.kind_at(0), dados::K_ROW);
        assert_eq!(ed.kind_at(1), dados::K_ROW);
        assert_eq!(ed.kind_at(2), dados::K_TEXT);
        assert_eq!(ed.lines[0], "\t\t");
        assert!(ed.apply_style("table-add-row"));
        assert_eq!(ed.line_count(), 4);
        assert_eq!(ed.kind_at(2), dados::K_ROW);
    }

    #[test]
    fn indent_clamps() {
        let mut ed = editor_with("hello");
        assert!(ed.apply_style("indent"));
        assert_eq!(ed.indent_at(0), 1);
        assert!(ed.apply_style("outdent"));
        assert_eq!(ed.indent_at(0), 0);
        assert!(ed.apply_style("outdent"));
        assert_eq!(ed.indent_at(0), 0);
    }

    #[test]
    fn checklist_toggle() {
        let mut ed = editor_with("task");
        assert!(ed.apply_style("checklist"));
        assert_eq!(ed.list_at(0), dados::L_CHECK);
        assert!(!ed.checked_at(0));
        assert!(ed.apply_style("toggle-checked"));
        assert!(ed.checked_at(0));
    }

    #[test]
    fn unknown_style_is_rejected_not_panicked() {
        let mut ed = editor_with("hello");
        assert!(!ed.apply_style("sparkles"));
        assert!(!ed.apply_style(""));
    }

    #[test]
    fn undo_restores_attrs() {
        let mut ed = editor_with("hello");
        ed.set_selection(0, 0, 0, 5);
        assert!(ed.apply_style("italic"));
        assert_eq!(ed.attr_at(0, 0), dados::A_ITALIC);
        assert!(ed.undo());
        assert_eq!(ed.attr_at(0, 0), 0);
    }

    #[test]
    fn styles_round_trip_through_note() {
        let mut ed = editor_with("hello world");
        ed.set_selection(0, 0, 0, 5);
        assert!(ed.apply_style("bold"));
        assert!(ed.apply_style("heading"));
        let mut n = Note::new(1, "f", "t");
        ed.current(&mut n);
        let mut ed2 = Editor::new();
        ed2.set_note(&n);
        assert_eq!(ed2.attr_at(0, 0), dados::A_BOLD);
        assert_eq!(ed2.style_at(0), dados::S_HEADING);
    }
}
