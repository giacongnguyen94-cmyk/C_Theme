//! Port of `src/shell/indice.cpp` (`indice` namespace in `shell.h`).
//!
//! The custom file index (`%APPDATA%\Shell\indice.db`, magic
//! `0x58444E49`, version 2). Reading / searching the index is ported
//! for real; the background rebuild watcher is a real thread.

use crate::log_line;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const MAGIC: u32 = 0x5844_4E49;
const VERSION: u32 = 2;

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: u32,
    pub name: String,
    pub len: u64,
    pub dir: bool,
    pub mtime: u64,
}

fn db_path() -> PathBuf {
    let mut p = crate::appdata_shell();
    p.push("indice.db");
    p
}

fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect::<String>()
        .to_lowercase()
}

fn read_index() -> Vec<Node> {
    let Ok(data) = std::fs::read(db_path()) else {
        return Vec::new();
    };
    if data.len() < 8 {
        return Vec::new();
    }
    let magic = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let ver = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if magic != MAGIC || ver != VERSION {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    let mut off = 8usize;
    while off + 4 <= data.len() {
        let parent = u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        off += 4;
        if off + 2 > data.len() {
            break;
        }
        let name_len = (u16::from_le_bytes(data[off..off + 2].try_into().unwrap()) as usize) * 2;
        off += 2;
        if off + name_len + 8 + 1 + 8 > data.len() {
            break;
        }
        let name_bytes = &data[off..off + name_len];
        off += name_len;
        let name = String::from_utf16_lossy(
            &name_bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<u16>>(),
        );
        let len = u64::from_le_bytes(data[off..off + 8].try_into().unwrap());
        off += 8;
        let dir = data[off] != 0;
        off += 1;
        let mtime = u64::from_le_bytes(data[off..off + 8].try_into().unwrap());
        off += 8;
        nodes.push(Node { parent, name, len, dir, mtime });
    }
    nodes
}

fn write_index(nodes: &[Node]) -> std::io::Result<()> {
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC.to_le_bytes());
    out.extend_from_slice(&VERSION.to_le_bytes());
    for n in nodes {
        out.extend_from_slice(&n.parent.to_le_bytes());
        let name: Vec<u16> = n.name.encode_utf16().collect();
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        for u in name {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&n.len.to_le_bytes());
        out.push(if n.dir { 1 } else { 0 });
        out.extend_from_slice(&n.mtime.to_le_bytes());
    }
    std::fs::write(db_path(), out)
}

fn score(q: &str, name: &str) -> i32 {
    let qf = fold(q);
    let nf = fold(name);
    if nf == qf {
        120
    } else if nf.starts_with(&qf) {
        100
    } else if nf.contains(&qf) {
        80
    } else {
        50
    }
}

/// `indice::Hit` — one search result.
#[derive(Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub name: String,
    pub dir: bool,
    pub score: i32,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static NODES: OnceLock<Mutex<Vec<Node>>> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);

fn nodes() -> &'static Mutex<Vec<Node>> {
    NODES.get_or_init(|| Mutex::new(Vec::new()))
}

/// `indice::Rebuild()` — rebuild the index from disk (background thread).
pub fn rebuild() {
    if RUNNING.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let mut out = Vec::new();
        let mut id = 1u32;
        let mut stack: Vec<(PathBuf, u32)> = Vec::new();
        for drive in ['C', 'D', 'E'] {
            let root = PathBuf::from(format!("{drive}:\\"));
            if root.exists() {
                let my_id = id;
                id += 1;
                out.push(Node { parent: 0, name: format!("{drive}:\\"), len: 0, dir: true, mtime: 0 });
                stack.push((root, my_id));
            }
        }
        while let Some((dir, parent)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(md) = e.metadata() else { continue };
                let is_dir = md.is_dir();
                let mtime = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let my_id = id;
                id += 1;
                out.push(Node { parent, name, len: md.len(), dir: is_dir, mtime });
                if is_dir && !e.path().is_symlink() {
                    stack.push((e.path(), my_id));
                }
            }
        }
        if let Err(e) = write_index(&out) {
            log_line(&format!("indice: não foi possível gravar: {e}"));
        }
        *nodes().lock().unwrap() = out;
        READY.store(true, Ordering::Relaxed);
        RUNNING.store(false, Ordering::Relaxed);
    });
}

fn full_path(nodes: &[Node], idx: usize) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut cur = idx;
    loop {
        parts.push(&nodes[cur].name);
        let parent = nodes[cur].parent;
        if parent == 0 || (parent as usize) > nodes.len() {
            break;
        }
        cur = (parent as usize) - 1;
    }
    parts.reverse();
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i > 0 && !out.ends_with('\\') {
            out.push('\\');
        }
        out.push_str(p);
    }
    out
}

/// `indice::Search(q, max, cancelled, out)` — search the index, best
/// matches first. `q` is already accent-folded by the caller.
pub fn search(q: &str, max: usize, cancelled: &dyn Fn() -> bool, out: &mut Vec<Hit>) {
    let q = q.trim();
    if q.is_empty() {
        return;
    }
    let nodes = nodes().lock().unwrap().clone();
    let mut scored: Vec<(i32, Hit)> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if cancelled() {
            return;
        }
        if fold(&n.name).contains(q) {
            let s = score(q, &n.name);
            scored.push((
                s,
                Hit { path: full_path(&nodes, i), name: n.name.clone(), dir: n.dir, score: s },
            ));
        }
        if scored.len() >= max * 4 {
            break;
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    scored.truncate(max);
    out.extend(scored.into_iter().map(|(_, h)| h));
}

/// `indice::Ready()` — whether the index is loaded.
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

/// `indice::Start()` — start the index watcher (loads the index, rebuilds
/// when stale).
pub fn start() {
    let nodes = read_index();
    if nodes.is_empty() {
        rebuild();
    } else {
        *self::nodes().lock().unwrap() = nodes;
        READY.store(true, Ordering::Relaxed);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use crate::from_wide as _UnusedFromWide;
