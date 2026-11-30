//! Port of `src/finder/search.cpp` (`search` namespace in `finder.h`).
//!
//! `Walk` (recursive file walk) and `Smart` (smart folders) are
//! ported; `Spotlight` delegates to the shell's shared index
//! (`%APPDATA%\Shell\indice.db`); `Index` uses ADO
//! (`Search.CollatorDSO`), which has no `windows`-crate mapping and
//! is stubbed.

use crate::{from_wide, log_line, wide};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, FINDEX_INFO_LEVELS, FINDEX_SEARCH_OPS, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CLSCTX_INPROC_SERVER, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, IDispatch,
};
use windows::Win32::System::Variant::{VT_BOOL, VT_BSTR, VT_DISPATCH};
use windows::core::{BSTR, GUID, VARIANT, PCWSTR};

/// The callback type for search results: return `false` to stop.
pub type OnPath = dyn Fn(&str) -> bool;

fn is_hidden_or_system(d: &WIN32_FIND_DATAW) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    (d.dwFileAttributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT)) != 0
}

fn name_of(d: &WIN32_FIND_DATAW) -> String {
    from_wide(&d.cFileName)
}

fn str_str_i(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

/// `search::Walk(q, folder, max, onPath)` — recursive walk search.
pub fn walk(q: &str, folder: &str, max: i32, on_path: &OnPath) -> i32 {
    let mut found = 0i32;
    walk_into(q, folder, max, &mut found, on_path);
    found
}

fn walk_into(q: &str, folder: &str, max: i32, found: &mut i32, on_path: &OnPath) {
    if *found >= max {
        return;
    }
    let pattern = format!("{folder}\\*");
    let mut data = WIN32_FIND_DATAW::default();
    let h = unsafe {
        FindFirstFileExW(
            PCWSTR::from_raw(wide(&pattern).as_ptr()),
            FINDEX_INFO_LEVELS(0),
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            FINDEX_SEARCH_OPS(0),
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(h) = h else { return };
    loop {
        let name = name_of(&data);
        if name != "." && name != ".." && !name.starts_with('.') && !is_hidden_or_system(&data) {
            let path = format!("{folder}\\{name}");
            const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
            let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
            if is_dir {
                if str_str_i(&name, q) {
                    if !on_path(&path) {
                        break;
                    }
                    *found += 1;
                    if *found >= max {
                        break;
                    }
                }
                walk_into(q, &path, max, found, on_path);
            } else if str_str_i(&name, q) {
                if !on_path(&path) {
                    break;
                }
                *found += 1;
            }
        }
        if *found >= max {
            break;
        }
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
}

/// `search::Spotlight(q, folder, max, onPath)` — search the shared
/// index (`%APPDATA%\Shell\indice.db`), filtered to `folder` when set.
pub fn spotlight(q: &str, folder: &str, max: i32, on_path: &OnPath) -> i32 {
    let mut hits = Vec::new();
    let cancelled = AtomicBool::new(false);
    c_theme_shell::indice::search(q, max as usize, &|| cancelled.load(Ordering::Relaxed), &mut hits);
    let mut n = 0i32;
    for hit in hits {
        if !folder.is_empty() && !hit.path.to_lowercase().starts_with(&folder.to_lowercase()) {
            continue;
        }
        if !on_path(&hit.path) {
            break;
        }
        n += 1;
    }
    n
}

/// `search::Index(q, folder, max, onPath)` — Windows Search index.
///
/// Port of `Index` (`search.cpp:86-124`): ADO `Search.CollatorDSO`
/// via `IDispatch` (the `windows` crate has no ADO types, so the
/// calls go through runtime `GetIDsOfNames`/`Invoke` — no hardcoded
/// DISPIDs): `Connection.Open("Provider=Search.CollatorDSO;Extended
/// Properties='Application=Windows';")`, `Recordset.Open(sql,
/// connection, adOpenForwardOnly=0, adLockReadOnly=1, adCmdText=1)`,
/// then `EOF` / `Fields.Item(0).Value` (`VT_BSTR` `file:` URLs) /
/// `MoveNext`. Returns `-1` on failure (or the hit count when some
/// rows were already collected).
pub fn index(q: &str, folder: &str, max: i32, on_path: &OnPath) -> i32 {
    let sql = index_sql(q, folder, max);
    let con = match ado_connection() {
        Some(c) => c,
        None => return -1,
    };
    let rs = match ado_recordset(&con, &sql) {
        Some(r) => r,
        None => {
            let _ = disp_call(&con, "Close", &mut []);
            return -1;
        }
    };
    let mut n = 0i32;
    loop {
        if ado_eof(&rs) {
            break;
        }
        if let Some(p) = ado_first_url(&rs) {
            n += 1;
            if !on_path(&p) {
                break;
            }
        }
        if disp_call(&rs, "MoveNext", &mut []).is_none() {
            break;
        }
    }
    let _ = disp_call(&rs, "Close", &mut []);
    let _ = disp_call(&con, "Close", &mut []);
    n
}

/// `LikeEscape(q)` — escape `'`, `%`, `_`, `[` for `LIKE`
/// (`search.cpp:7-15`).
fn like_escape(q: &str) -> String {
    let mut o = String::new();
    for c in q.chars() {
        match c {
            '\'' => o.push_str("''"),
            '%' | '_' | '[' => {
                o.push('[');
                o.push(c);
                o.push(']');
            }
            _ => o.push(c),
        }
    }
    o
}

/// `ContainsTerm(q)` — the query reduced to alphanumerics and
/// spaces, trailing spaces trimmed (`search.cpp:17-22`).
fn contains_term(q: &str) -> String {
    let mut o: String = q.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    while o.ends_with(' ') {
        o.pop();
    }
    o
}

fn index_sql(q: &str, folder: &str, max: i32) -> String {
    let mut sql = format!("SELECT TOP {max} System.ItemUrl FROM SystemIndex WHERE (System.FileName LIKE '%{}%'", like_escape(q));
    let ct = contains_term(q);
    if !ct.is_empty() {
        sql.push_str(&format!(" OR CONTAINS(System.Search.Contents, '\"{ct}*\"')"));
    }
    sql.push(')');
    if !folder.is_empty() {
        let mut f: String = folder.chars().map(|c| if c == '\\' { '/' } else { c }).collect();
        if !f.ends_with('/') {
            f.push('/');
        }
        f = f.replace('\'', "''");
        sql.push_str(&format!(" AND SCOPE='file:{f}'"));
    }
    sql
}

/// The ADO CLSIDs (`adoint.h` / `adoguids.h`):
/// `CLSID_CADOConnection` and `CLSID_CADORecordset`.
fn ado_clsid(data1: u32) -> GUID {
    GUID::from_values(data1, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x6D, 0x2E, 0xA4])
}

fn disp_id(d: &IDispatch, name: &str) -> Option<i32> {
    let w = wide(name);
    let pcw = PCWSTR::from_raw(w.as_ptr());
    let mut dispid = 0i32;
    unsafe {
        d.GetIDsOfNames(&GUID::zeroed(), &pcw, 1, 0, &mut dispid).ok()?;
    }
    Some(dispid)
}

/// `IDispatch::Invoke` of a property getter; `None` on failure.
fn disp_get(d: &IDispatch, name: &str) -> Option<VARIANT> {
    let dispid = disp_id(d, name)?;
    let params = DISPPARAMS::default();
    let mut result = VARIANT::default();
    unsafe {
        d.Invoke(dispid, &GUID::zeroed(), 0, DISPATCH_PROPERTYGET, &params, Some(&mut result), None, None).ok()?;
    }
    Some(result)
}

/// `IDispatch::Invoke` of a method; `args` are given in call order
/// (reversed for the COM `DISPPARAMS` convention). `None` on failure.
fn disp_call(d: &IDispatch, name: &str, args: &mut [VARIANT]) -> Option<VARIANT> {
    args.reverse();
    let dispid = disp_id(d, name)?;
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        rgdispidNamedArgs: std::ptr::null_mut(),
        cArgs: args.len() as u32,
        cNamedArgs: 0,
    };
    let mut result = VARIANT::default();
    unsafe {
        d.Invoke(dispid, &GUID::zeroed(), 0, DISPATCH_METHOD, &params, Some(&mut result), None, None).ok()?;
    }
    Some(result)
}

/// A `VARIANT` holding an `IDispatch` pointer (`VT_DISPATCH`).
fn disp_variant(d: &IDispatch) -> VARIANT {
    use windows::core::Interface;
    let mut raw: windows::core::imp::VARIANT = unsafe { std::mem::zeroed() };
    unsafe {
        raw.Anonymous.Anonymous.vt = VT_DISPATCH.0;
        raw.Anonymous.Anonymous.Anonymous.pdispVal = d.as_raw();
        VARIANT::from_raw(raw)
    }
}

/// A `VARIANT` read back as an `IDispatch` (`VT_DISPATCH`). Takes
/// the `VARIANT` by value: the `VARIANT` owns the reference, so it
/// is forgotten here and the returned `IDispatch` takes ownership
/// of it (the `VARIANT`'s `Drop` would otherwise release it again).
fn variant_dispatch(v: VARIANT) -> Option<IDispatch> {
    use windows::core::Interface;
    // Union field reads on the raw `VARIANT` need `unsafe`.
    let (vt, p) = unsafe {
        let raw = v.as_raw();
        (raw.Anonymous.Anonymous.vt, raw.Anonymous.Anonymous.Anonymous.pdispVal)
    };
    if vt != VT_DISPATCH.0 {
        return None;
    }
    if p.is_null() {
        return None;
    }
    std::mem::forget(v);
    Some(unsafe { IDispatch::from_raw(p) })
}

fn ado_connection() -> Option<IDispatch> {
    let con: IDispatch = unsafe {
        CoCreateInstance(&ado_clsid(0x00000514), None, CLSCTX_INPROC_SERVER).ok()?
    };
    let mut args = [
        VARIANT::from(BSTR::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")),
        VARIANT::from(BSTR::from("")),
        VARIANT::from(BSTR::from("")),
        VARIANT::from(-1i32),
    ];
    disp_call(&con, "Open", &mut args)?;
    Some(con)
}

fn ado_recordset(con: &IDispatch, sql: &str) -> Option<IDispatch> {
    let rs: IDispatch = unsafe {
        CoCreateInstance(&ado_clsid(0x00000535), None, CLSCTX_INPROC_SERVER).ok()?
    };
    let mut args = [
        VARIANT::from(BSTR::from(sql)),
        disp_variant(con),
        VARIANT::from(0i32),
        VARIANT::from(1i32),
        VARIANT::from(1i32),
    ];
    disp_call(&rs, "Open", &mut args)?;
    Some(rs)
}

fn ado_eof(rs: &IDispatch) -> bool {
    let Some(v) = disp_get(rs, "EOF") else {
        return true;
    };
    let (vt, b) = unsafe {
        let raw = v.as_raw();
        (raw.Anonymous.Anonymous.vt, raw.Anonymous.Anonymous.Anonymous.boolVal)
    };
    if vt == VT_BOOL.0 {
        b != 0
    } else {
        true
    }
}

/// `Fields.Item(0).Value` as a `file:` path, if it is a `VT_BSTR`.
fn ado_first_url(rs: &IDispatch) -> Option<String> {
    let fields = disp_get(rs, "Fields")?;
    let fields = variant_dispatch(fields)?;
    let mut args = [VARIANT::from(0i32)];
    let field = disp_call(&fields, "Item", &mut args)?;
    let field = variant_dispatch(field)?;
    let v = disp_get(&field, "Value")?;
    let (vt, bstr) = unsafe {
        let raw = v.as_raw();
        (raw.Anonymous.Anonymous.vt, raw.Anonymous.Anonymous.Anonymous.bstrVal)
    };
    if vt != VT_BSTR.0 {
        return None;
    }
    // The `BSTR` is borrowed from the `VARIANT` (no ownership
    // transfer); read it as a null-terminated wide string.
    let url = unsafe {
        if bstr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *bstr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(bstr, len))
    };
    let p = url.strip_prefix("file:")?;
    Some(p.replace('/', "\\"))
}

/// Smart-folder kinds for `Smart`.
pub const SMART_HOJE: i32 = 0;
pub const SMART_ONTEM: i32 = 1;
pub const SMART_SEMANA: i32 = 2;
pub const SMART_IMAGENS: i32 = 3;
pub const SMART_FILMES: i32 = 4;
pub const SMART_DOCUMENTOS: i32 = 5;

fn filetime_to_unix(ft: FILETIME) -> i64 {
    let v = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    (v as i64 / 10_000_000) - 11_644_473_600
}

fn smart_match(kind: i32, name: &str, is_dir: bool, mtime: FILETIME) -> bool {
    if is_dir {
        return false;
    }
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let day_start = now - (now % 86_400);
    let m = filetime_to_unix(mtime);
    match kind {
        SMART_HOJE => m >= day_start,
        SMART_ONTEM => m >= day_start - 86_400 && m < day_start,
        SMART_SEMANA => m >= day_start - 7 * 86_400 && m < day_start - 86_400,
        SMART_IMAGENS => matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg"),
        SMART_FILMES => matches!(ext, "mp4" | "mov" | "mkv" | "avi" | "m4v" | "webm"),
        SMART_DOCUMENTOS => matches!(ext, "pdf" | "doc" | "docx" | "txt" | "rtf" | "xls" | "xlsx" | "ppt" | "pptx" | "md"),
        _ => false,
    }
}

/// `search::Smart(kind, max, onPath)` — a smart folder listing.
pub fn smart(kind: i32, max: i32, on_path: &OnPath) -> i32 {
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default();
    let home = home.to_string_lossy().into_owned();
    let mut found = 0i32;
    smart_walk(kind, &home, max, &mut found, on_path);
    found
}

fn smart_walk(kind: i32, folder: &str, max: i32, found: &mut i32, on_path: &OnPath) {
    if *found >= max {
        return;
    }
    let pattern = format!("{folder}\\*");
    let mut data = WIN32_FIND_DATAW::default();
    let h = unsafe {
        FindFirstFileExW(
            PCWSTR::from_raw(wide(&pattern).as_ptr()),
            FINDEX_INFO_LEVELS(0),
            &mut data as *mut WIN32_FIND_DATAW as *mut core::ffi::c_void,
            FINDEX_SEARCH_OPS(0),
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(h) = h else { return };
    loop {
        let name = name_of(&data);
        if name != "." && name != ".." && !name.starts_with('.') && !is_hidden_or_system(&data) {
            let path = format!("{folder}\\{name}");
            const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
            let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
            if is_dir {
                smart_walk(kind, &path, max, found, on_path);
            } else if smart_match(kind, &name, is_dir, data.ftLastWriteTime) {
                if !on_path(&path) {
                    break;
                }
                *found += 1;
            }
        }
        if *found >= max {
            break;
        }
        if unsafe { FindNextFileW(h, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::Foundation::HANDLE as _UnusedHandle;
