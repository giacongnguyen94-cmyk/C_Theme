#![allow(dead_code)]
//! Note storage — port of `src/notas/dados.cpp` (`store::` in
//! `src/notas/notas.h`).
//!
//! The `Note` / `Para` / `NFolder` data model and the on-disk format:
//! one file per note folder is overkill here, so the store keeps a
//! single tab-escaped file, `%APPDATA%\Shell\notas.txt`:
//!
//! ```text
//! F\t<folder name>
//! N\t<id>\t<folder>\t<modified minutes>\t<title, escaped>
//! B\t<body line, escaped>
//! B\t<...>
//! ```
//!
//! `Load` / `SaveAllDirty` / `SaveNote` / `DeleteNoteFile` /
//! `NewNote` / `RemoveNote` / `FindFolder` / `FolderName` /
//! `Serialize` / `Deserialize` map to the functions below. The
//! original also stores per-paragraph styles, lists, tables and
//! attachments; this port stores plain-text paragraphs only — see
//! `editor.rs` for what the rich-text surface keeps as a stub.

use std::path::PathBuf;

/// One paragraph of a note (plain text in this port; the original's
/// `Para` also carries style / list / table attributes).
#[derive(Clone, Debug, Default)]
pub struct Para {
    pub text: String,
}

/// A note: id, folder, title, body paragraphs, last-modified time
/// (minutes since the Unix epoch, as in the original's `long long`).
#[derive(Clone, Debug)]
pub struct Note {
    pub id: i32,
    pub folder: String,
    pub title: String,
    pub paras: Vec<Para>,
    pub modified: i64,
}

impl Note {
    pub fn new(id: i32, folder: &str, title: &str) -> Note {
        Note { id, folder: folder.to_string(), title: title.to_string(), paras: vec![Para::default()], modified: now_minutes() }
    }
    /// Full body text, paragraphs joined with newlines.
    pub fn body_text(&self) -> String {
        self.paras.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n")
    }
    pub fn set_body_text(&mut self, text: &str) {
        self.paras = text.split('\n').map(|l| Para { text: l.to_string() }).collect();
        if self.paras.is_empty() {
            self.paras.push(Para::default());
        }
    }
    /// First non-empty line, used as the list preview.
    pub fn preview(&self) -> String {
        self.paras
            .iter()
            .map(|p| p.text.trim())
            .find(|t| !t.is_empty())
            .unwrap_or("")
            .to_string()
    }
}

/// A folder (`NFolder` in the original).
#[derive(Clone, Debug)]
pub struct NFolder {
    pub name: String,
}

pub fn now_minutes() -> i64 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st: SYSTEMTIME = unsafe { GetLocalTime() };
    // days since epoch via the civil algorithm (same as calendario)
    let (y, m, d) = (st.wYear as i64, st.wMonth as u32, st.wDay as u32);
    let yy = if m <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 1440 + st.wHour as i64 * 60 + st.wMinute as i64
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("Shell")
}

pub fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

pub fn unesc(s: &str) -> String {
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

/// `store::Serialize` — one note to lines.
pub fn serialize(note: &Note, out: &mut Vec<String>) {
    out.push(format!("N\t{}\t{}\t{}\t{}", note.id, esc(&note.folder), note.modified, esc(&note.title)));
    for p in &note.paras {
        out.push(format!("B\t{}", esc(&p.text)));
    }
}

/// `store::Deserialize` — parse the whole file into folders + notes.
pub fn deserialize(text: &str) -> (Vec<NFolder>, Vec<Note>) {
    let mut folders: Vec<NFolder> = Vec::new();
    let mut notes: Vec<Note> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() >= 2 && f[0] == "F" {
            let name = unesc(f[1]);
            if !folders.iter().any(|x| x.name == name) {
                folders.push(NFolder { name });
            }
        } else if f.len() >= 5 && f[0] == "N" {
            if let (Ok(id), Ok(modified)) = (f[1].parse(), f[3].parse()) {
                notes.push(Note {
                    id,
                    folder: unesc(f[2]),
                    modified,
                    title: unesc(f[4]),
                    paras: Vec::new(),
                });
            }
        } else if f.len() >= 2 && f[0] == "B" {
            if let Some(n) = notes.last_mut() {
                n.paras.push(Para { text: unesc(f[1]) });
            }
        }
    }
    for n in &mut notes {
        if n.paras.is_empty() {
            n.paras.push(Para::default());
        }
    }
    if folders.is_empty() {
        folders.push(NFolder { name: "Notas".to_string() });
    }
    (folders, notes)
}

/// `store::Load` — read folders + notes from disk.
pub fn load() -> (Vec<NFolder>, Vec<Note>) {
    match std::fs::read_to_string(data_dir().join("notas.txt")) {
        Ok(text) => deserialize(&text),
        Err(_) => (vec![NFolder { name: "Notas".to_string() }], Vec::new()),
    }
}

/// `store::SaveAllDirty` — write every note + folder to disk.
pub fn save_all(folders: &[NFolder], notes: &[Note]) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut out: Vec<String> = Vec::new();
    for f in folders {
        out.push(format!("F\t{}", esc(&f.name)));
    }
    for n in notes {
        serialize(n, &mut out);
    }
    let _ = std::fs::write(dir.join("notas.txt"), out.join("\n") + "\n");
}

/// `store::SaveNote` — save one note (rewrites the whole file; the
/// original writes one file per note, this store keeps one file).
pub fn save_note(folders: &[NFolder], notes: &[Note], _id: i32) {
    save_all(folders, notes);
}

/// `store::NewNote` — create a note with a fresh id.
pub fn new_note(notes: &mut Vec<Note>, folder: &str) -> i32 {
    let id = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
    notes.push(Note::new(id, folder, "Nova Nota"));
    id
}

/// `store::RemoveNote` — delete a note by id. Returns false if missing.
pub fn remove_note(notes: &mut Vec<Note>, id: i32) -> bool {
    let before = notes.len();
    notes.retain(|n| n.id != id);
    notes.len() != before
}

/// `store::DeleteNoteFile` — same as `RemoveNote` + save.
pub fn delete_note_file(folders: &[NFolder], notes: &mut Vec<Note>, id: i32) -> bool {
    let ok = remove_note(notes, id);
    if ok {
        save_all(folders, notes);
    }
    ok
}

/// `store::FindFolder` — index of a folder by name, if any.
pub fn find_folder(folders: &[NFolder], name: &str) -> Option<usize> {
    folders.iter().position(|f| f.name == name)
}

/// `store::FolderName` — folder name for a note's folder field.
pub fn folder_name(note: &Note) -> &str {
    &note.folder
}
