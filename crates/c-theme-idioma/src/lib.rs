//! Port of `C_Theme/src/comum/idioma.h` (plus the `idioma_*.inc` tables in
//! `src/tables/`).
//!
//! Faithful port notes:
//! - `Lang`, `Info`, `K_INFO` and `K_MENU_ORDER` keep the C++ order and values.
//! - `current()` lazily reads `%APPDATA%\Shell\ajustes.txt` (`idioma=` line),
//!   exactly like C++ `ReadFile()`; on hosts without `APPDATA` it returns EN.
//! - `lookup()` / `tr()` / `tr_pick()` keep the C++ fallback chain: current
//!   language map, then the EN map, then the key itself.
//! - `date_pattern()`, `compass()` and `decimal_comma()` are portable tables
//!   copied verbatim from `idioma.h`.
//! - `month_name()` / `day_name()` use the `windows` crate (`GetLocaleInfoEx`)
//!   on Windows and English names elsewhere; ZH/JA/KO month names are the
//!   numeric `N月` / `N월` forms on every platform, as in the C++.
//! - `date()` formats with a small portable pattern formatter (tokens `yyyy`,
//!   `yy`, `MMMM`, `MMM`, `MM`, `M`, `dddd`, `ddd`, `dd`, `d`, quoted literals)
//!   fed by `month_name()` / `day_name()`, instead of `GetDateFormatEx`.
//!   For every pattern in the table this produces the same output as the
//!   Win32 call, and it keeps the date path testable on non-Windows hosts.
//! - `cap()` uppercases the first character via `LCMapStringEx` on Windows
//!   and via Rust Unicode case mapping elsewhere.
//!
//! Entry counts per language (see `src/tables.rs`): EN 1794, ES 1795, FR 1795,
//! DE 1795, IT 1795, JA 1795, ZH 1795, KO 1795, RU 1795, PL 1795, TR 1795.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub mod tables;

/// Language identifiers, in the same order as the C++ `enum Lang`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lang {
    PT = 0,
    EN = 1,
    ES = 2,
    FR = 3,
    DE = 4,
    IT = 5,
    JA = 6,
    ZH = 7,
    KO = 8,
    RU = 9,
    PL = 10,
    TR = 11,
}

impl Lang {
    /// Number of languages (`COUNT` in C++).
    pub const COUNT: usize = 12;

    /// Convert a `0..COUNT` index to a language; out-of-range values map to EN,
    /// matching the C++ fallback behaviour.
    pub fn from_index(i: usize) -> Lang {
        match i {
            0 => Lang::PT,
            1 => Lang::EN,
            2 => Lang::ES,
            3 => Lang::FR,
            4 => Lang::DE,
            5 => Lang::IT,
            6 => Lang::JA,
            7 => Lang::ZH,
            8 => Lang::KO,
            9 => Lang::RU,
            10 => Lang::PL,
            11 => Lang::TR,
            _ => Lang::EN,
        }
    }

    /// Index of this language (`0..COUNT`), as in the C++ enum.
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Per-language metadata, mirroring C++ `struct Info`.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    /// Two-letter code (`"pt"`, `"en"`, ...).
    pub code: &'static str,
    /// BCP 47 locale used for Win32 locale calls (`"pt-BR"`, `"en-US"`, ...).
    pub locale: &'static str,
    /// Native name shown in the language menu.
    pub native: &'static str,
}

/// `kInfo` from `idioma.h`, in `Lang` order.
pub static K_INFO: [Info; Lang::COUNT] = [
    Info { code: "pt", locale: "pt-BR", native: "Português (Brasil)" },
    Info { code: "en", locale: "en-US", native: "English" },
    Info { code: "es", locale: "es-ES", native: "Español" },
    Info { code: "fr", locale: "fr-FR", native: "Français" },
    Info { code: "de", locale: "de-DE", native: "Deutsch" },
    Info { code: "it", locale: "it-IT", native: "Italiano" },
    Info { code: "ja", locale: "ja-JP", native: "日本語" },
    Info { code: "zh", locale: "zh-CN", native: "简体中文" },
    Info { code: "ko", locale: "ko-KR", native: "한국어" },
    Info { code: "ru", locale: "ru-RU", native: "Русский" },
    Info { code: "pl", locale: "pl-PL", native: "Polski" },
    Info { code: "tr", locale: "tr-TR", native: "Türkçe" },
];

/// `kMenuOrder` from `idioma.h`: the order languages appear in the menu.
pub static K_MENU_ORDER: [Lang; Lang::COUNT] = [
    Lang::EN,
    Lang::PT,
    Lang::ES,
    Lang::FR,
    Lang::DE,
    Lang::IT,
    Lang::PL,
    Lang::RU,
    Lang::TR,
    Lang::JA,
    Lang::KO,
    Lang::ZH,
];

/// Current language index; `-1` means "not read yet" (C++ `g_lang = -1`).
static G_LANG: Mutex<i32> = Mutex::new(-1);

fn lock_lang() -> std::sync::MutexGuard<'static, i32> {
    G_LANG.lock().unwrap_or_else(|e| e.into_inner())
}

/// `FromCode()`: match the first two characters (lowercased) against the
/// language codes; anything else (including a too-short code) is EN.
pub fn from_code(code: &str) -> Lang {
    let mut it = code.chars();
    let (Some(a), Some(b)) = (it.next(), it.next()) else {
        return Lang::EN;
    };
    let a = a.to_lowercase().next().unwrap_or(a);
    let b = b.to_lowercase().next().unwrap_or(b);
    for (i, info) in K_INFO.iter().enumerate() {
        let mut ic = info.code.chars();
        if ic.next() == Some(a) && ic.next() == Some(b) {
            return Lang::from_index(i);
        }
    }
    Lang::EN
}

/// `ReadFile()`: reads `%APPDATA%\Shell\ajustes.txt` (UTF-8) and takes the
/// language from the last `idioma=` line; EN when the file, the variable or
/// the value is missing. Portable: on non-Windows hosts `APPDATA` is normally
/// unset, so this returns EN.
pub fn read_file() -> Lang {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Lang::EN;
    };
    let path = std::path::Path::new(&appdata)
        .join("Shell")
        .join("ajustes.txt");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Lang::EN;
    };
    let mut lang = Lang::EN;
    for line in text.lines() {
        if let Some(code) = line.strip_prefix("idioma=") {
            lang = from_code(code);
        }
    }
    lang
}

/// `Current()`: the current language, reading the settings file on first use.
pub fn current() -> Lang {
    let mut g = lock_lang();
    let v = *g;
    if (0..Lang::COUNT as i32).contains(&v) {
        Lang::from_index(v as usize)
    } else {
        let lang = read_file();
        *g = lang.index() as i32;
        lang
    }
}

/// `Code()`: two-letter code of the current language.
pub fn code() -> &'static str {
    K_INFO[current().index()].code
}

/// `Locale()`: BCP 47 locale of the current language.
pub fn locale() -> &'static str {
    K_INFO[current().index()].locale
}

/// `En()`: whether the current language is English.
pub fn is_en() -> bool {
    current() == Lang::EN
}

/// `Pt()`: whether the current language is Portuguese.
pub fn is_pt() -> bool {
    current() == Lang::PT
}

/// `Set(int)`: set the current language by index; out-of-range becomes EN.
pub fn set_index(lang: i32) {
    let v = if (0..Lang::COUNT as i32).contains(&lang) {
        lang
    } else {
        Lang::EN.index() as i32
    };
    *lock_lang() = v;
}

/// `Set(Lang)`: set the current language.
pub fn set(lang: Lang) {
    set_index(lang.index() as i32);
}

/// `SetCode()`: set the current language from a code string.
pub fn set_code(code: &str) {
    set(from_code(code));
}

/// `Reload()`: forget the current language so the next `current()` re-reads
/// the settings file.
pub fn reload() {
    *lock_lang() = -1;
}

/// Build a lookup map from a static table. C++ `Build()` uses
/// `unordered_map::emplace`, so the *first* entry wins on duplicate keys;
/// `entry().or_insert()` mirrors that.
fn build_map(table: &[(&'static str, &'static str)]) -> HashMap<&'static str, &'static str> {
    let mut m = HashMap::with_capacity(table.len() * 2);
    for &(pt, tr) in table {
        m.entry(pt).or_insert(tr);
    }
    m
}

macro_rules! define_map {
    ($name:ident, $table:expr) => {
        fn $name() -> &'static HashMap<&'static str, &'static str> {
            static M: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
            M.get_or_init(|| build_map($table))
        }
    };
}

define_map!(map_en_table, tables::en::TABLE);
define_map!(map_es_table, tables::es::TABLE);
define_map!(map_fr_table, tables::fr::TABLE);
define_map!(map_de_table, tables::de::TABLE);
define_map!(map_it_table, tables::it::TABLE);
define_map!(map_ja_table, tables::ja::TABLE);
define_map!(map_zh_table, tables::zh::TABLE);
define_map!(map_ko_table, tables::ko::TABLE);
define_map!(map_ru_table, tables::ru::TABLE);
define_map!(map_pl_table, tables::pl::TABLE);
define_map!(map_tr_table, tables::tr::TABLE);

/// `MapEn()`: the English translation map.
pub fn map_en() -> &'static HashMap<&'static str, &'static str> {
    map_en_table()
}

/// `MapEs()`: the Spanish translation map.
pub fn map_es() -> &'static HashMap<&'static str, &'static str> {
    map_es_table()
}

/// `MapFr()`: the French translation map.
pub fn map_fr() -> &'static HashMap<&'static str, &'static str> {
    map_fr_table()
}

/// `MapDe()`: the German translation map.
pub fn map_de() -> &'static HashMap<&'static str, &'static str> {
    map_de_table()
}

/// `MapIt()`: the Italian translation map.
pub fn map_it() -> &'static HashMap<&'static str, &'static str> {
    map_it_table()
}

/// `MapJa()`: the Japanese translation map.
pub fn map_ja() -> &'static HashMap<&'static str, &'static str> {
    map_ja_table()
}

/// `MapZh()`: the Chinese translation map.
pub fn map_zh() -> &'static HashMap<&'static str, &'static str> {
    map_zh_table()
}

/// `MapKo()`: the Korean translation map.
pub fn map_ko() -> &'static HashMap<&'static str, &'static str> {
    map_ko_table()
}

/// `MapRu()`: the Russian translation map.
pub fn map_ru() -> &'static HashMap<&'static str, &'static str> {
    map_ru_table()
}

/// `MapPl()`: the Polish translation map.
pub fn map_pl() -> &'static HashMap<&'static str, &'static str> {
    map_pl_table()
}

/// `MapTr()`: the Turkish translation map.
pub fn map_tr() -> &'static HashMap<&'static str, &'static str> {
    map_tr_table()
}

/// `MapFor()`: the map for a language, or `None` for PT (source language).
pub fn map_for(lang: Lang) -> Option<&'static HashMap<&'static str, &'static str>> {
    match lang {
        Lang::PT => None,
        Lang::EN => Some(map_en()),
        Lang::ES => Some(map_es()),
        Lang::FR => Some(map_fr()),
        Lang::DE => Some(map_de()),
        Lang::IT => Some(map_it()),
        Lang::JA => Some(map_ja()),
        Lang::ZH => Some(map_zh()),
        Lang::KO => Some(map_ko()),
        Lang::RU => Some(map_ru()),
        Lang::PL => Some(map_pl()),
        Lang::TR => Some(map_tr()),
    }
}

/// `Map()`: the default map, which in C++ is the English map.
pub fn map() -> &'static HashMap<&'static str, &'static str> {
    map_en()
}

/// `Lookup()`: translate a Portuguese key in the current language, falling
/// back to the EN map. Returns `None` for PT, and when no map has the key
/// (callers then use the key itself).
pub fn lookup(pt: &str) -> Option<&'static str> {
    let l = current();
    if l == Lang::PT {
        return None;
    }
    if let Some(m) = map_for(l) {
        if let Some(t) = m.get(pt) {
            return Some(t);
        }
    }
    if l != Lang::EN {
        if let Some(t) = map_en().get(pt) {
            return Some(t);
        }
    }
    None
}

/// `Tr()`: translate a Portuguese string; unchanged for PT or when untranslated.
pub fn tr(pt: &str) -> &str {
    if is_pt() {
        return pt;
    }
    lookup(pt).unwrap_or(pt)
}

/// `TrPick()`: translate a `pt`/`en` pair. PT returns `pt`, EN returns `en`;
/// other languages look up the composite `pt|en` key, then the plain `pt` key
/// when the EN map confirms `pt` maps to `en`; otherwise `en`.
pub fn tr_pick<'a>(pt: &'a str, en: &'a str) -> &'a str {
    let l = current();
    if l == Lang::PT {
        return pt;
    }
    if l == Lang::EN {
        return en;
    }
    let Some(m) = map_for(l) else {
        return en;
    };
    let key = format!("{pt}|{en}");
    if let Some(t) = m.get(key.as_str()) {
        return t;
    }
    if let Some(e) = map_en().get(pt) {
        if *e == en {
            if let Some(t) = m.get(pt) {
                return t;
            }
        }
    }
    en
}

/// Date format kinds (`enum DateKind` in C++).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateKind {
    /// `D_WEEKDAY_LONG`: full weekday + date.
    WeekdayLong = 0,
    /// `D_WEEKDAY_SHORT`: abbreviated weekday + date.
    WeekdayShort = 1,
    /// `D_LONG`: full date.
    Long = 2,
    /// `D_MONTH_YEAR`: month + year.
    MonthYear = 3,
    /// `D_SHORT`: short date.
    Short = 4,
}

/// `DatePattern()`: the `GetDateFormatEx` pattern for a kind in the current
/// language, copied verbatim from `idioma.h` (rows in `Lang` order).
pub fn date_pattern(kind: DateKind) -> &'static str {
    const P: [[&str; 5]; Lang::COUNT] = [
        ["dddd, d 'de' MMMM", "ddd d 'de' MMM", "d 'de' MMMM 'de' yyyy", "MMMM 'de' yyyy", "d 'de' MMM 'de' yyyy"],
        ["dddd, MMMM d", "ddd MMM d", "MMMM d, yyyy", "MMMM yyyy", "MMM d, yyyy"],
        ["dddd, d 'de' MMMM", "ddd d MMM", "d 'de' MMMM 'de' yyyy", "MMMM 'de' yyyy", "d MMM yyyy"],
        ["dddd d MMMM", "ddd d MMM", "d MMMM yyyy", "MMMM yyyy", "d MMM yyyy"],
        ["dddd, d. MMMM", "ddd d. MMM", "d. MMMM yyyy", "MMMM yyyy", "d. MMM yyyy"],
        ["dddd d MMMM", "ddd d MMM", "d MMMM yyyy", "MMMM yyyy", "d MMM yyyy"],
        ["M'月'd'日' dddd", "M'月'd'日'(ddd)", "yyyy'年'M'月'd'日'", "yyyy'年'M'月'", "yyyy/MM/dd"],
        ["M'月'd'日' dddd", "M'月'd'日' ddd", "yyyy'年'M'月'd'日'", "yyyy'年'M'月'", "yyyy'年'M'月'd'日'"],
        ["M'월' d'일' dddd", "M'월' d'일' (ddd)", "yyyy'년' M'월' d'일'", "yyyy'년' M'월'", "yyyy. M. d."],
        ["dddd, d MMMM", "ddd, d MMM", "d MMMM yyyy 'г.'", "MMMM yyyy", "d MMM yyyy 'г.'"],
        ["dddd, d MMMM", "ddd, d MMM", "d MMMM yyyy", "MMMM yyyy", "d MMM yyyy"],
        ["d MMMM dddd", "d MMM ddd", "d MMMM yyyy", "MMMM yyyy", "d MMM yyyy"],
    ];
    P[current().index()][kind as usize]
}

/// `Compass()`: the N/E/S/W letters for the current language; `k & 3`
/// selects North/East/South/West, exactly as in C++.
pub fn compass(k: i32) -> &'static str {
    const C: [[&str; 4]; Lang::COUNT] = [
        ["N", "L", "S", "O"],
        ["N", "E", "S", "W"],
        ["N", "E", "S", "O"],
        ["N", "E", "S", "O"],
        ["N", "O", "S", "W"],
        ["N", "E", "S", "O"],
        ["北", "東", "南", "西"],
        ["北", "东", "南", "西"],
        ["북", "동", "남", "서"],
        ["С", "В", "Ю", "З"],
        ["N", "E", "S", "W"],
        ["K", "D", "G", "B"],
    ];
    C[current().index()][(k & 3) as usize]
}

/// `DecimalComma()`: whether the current language writes decimals with a comma
/// (all except EN, JA, ZH and KO).
pub fn decimal_comma() -> bool {
    !matches!(current(), Lang::EN | Lang::JA | Lang::ZH | Lang::KO)
}

/// Date/time fields, mirroring Win32 `SYSTEMTIME` (`day_of_week`: 0 = Sunday,
/// as in `SYSTEMTIME.wDayOfWeek`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateParts {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub day_of_week: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

/// `Cap()`: uppercase the first character of `s`, as C++ does with
/// `LCMapStringEx(..., LCMAP_UPPERCASE, ..., 1, ..., 1, ...)`. On Windows this
/// calls the Win32 API; elsewhere Rust Unicode case mapping is used. When the
/// uppercase mapping would expand to more than one character (e.g. `ß` ->
/// `SS`) the string is left unchanged, matching the one-character Win32 call.
pub fn cap(s: &str) -> String {
    #[cfg(windows)]
    {
        cap_windows(s)
    }
    #[cfg(not(windows))]
    {
        cap_portable(s)
    }
}

#[cfg(not(windows))]
fn cap_portable(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut up = first.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => {
            let mut out = String::with_capacity(s.len());
            out.push(u);
            out.push_str(chars.as_str());
            out
        }
        // Expands to several characters (or none): the one-char Win32 call
        // would fail, leaving the string unchanged.
        _ => s.to_string(),
    }
}

/// English month/day names, used only as the non-Windows fallback for
/// `month_name()` / `day_name()` (the real names come from `GetLocaleInfoEx`
/// on Windows).
#[cfg(not(windows))]
const MONTHS_EN: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December",
];
#[cfg(not(windows))]
const MONTHS_EN_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
#[cfg(not(windows))]
const DAYS_EN: [&str; 7] = [
    "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday",
];
#[cfg(not(windows))]
const DAYS_EN_ABBR: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
#[cfg(not(windows))]
const DAYS_EN_SHORTEST: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/// `MonthName()`: month name for month `m` (1-based; wrapped like C++).
/// ZH/JA return `N月`, KO returns `N월` on every platform; other languages
/// use `GetLocaleInfoEx` on Windows and English names elsewhere.
pub fn month_name(m: i32, abrev: bool) -> String {
    let m = ((m - 1).rem_euclid(12)) as usize;
    match current() {
        Lang::ZH | Lang::JA => format!("{}月", m + 1),
        Lang::KO => format!("{}월", m + 1),
        _ => {
            #[cfg(windows)]
            {
                locale_month_name(m, abrev)
            }
            #[cfg(not(windows))]
            {
                if abrev {
                    MONTHS_EN_ABBR[m].to_string()
                } else {
                    MONTHS_EN[m].to_string()
                }
            }
        }
    }
}

/// `DayName()`: weekday name. `d` follows the C++ convention (the value is
/// normalised with `((d % 7) + 7) % 7` and then shifted by `(d + 6) % 7`
/// before indexing the locale's day names, so `d = 1` is Sunday). `forma` is
/// 0 = full, 1 = abbreviated, anything else = shortest, as in C++.
pub fn day_name(d: i32, forma: i32) -> String {
    let d = d.rem_euclid(7);
    let i = ((d + 6) % 7) as usize;
    #[cfg(windows)]
    {
        locale_day_name(i, forma)
    }
    #[cfg(not(windows))]
    {
        match forma {
            0 => DAYS_EN[i].to_string(),
            1 => DAYS_EN_ABBR[i].to_string(),
            _ => DAYS_EN_SHORTEST[i].to_string(),
        }
    }
}

#[cfg(windows)]
fn locale_name_utf16() -> Vec<u16> {
    K_INFO[current().index()]
        .locale
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// Thin wrapper over Win32 `GetLocaleInfoEx` with an 80-wide buffer, as in C++.
#[cfg(windows)]
fn get_locale_info(lc_type: u32) -> String {
    use windows::Win32::Globalization::GetLocaleInfoEx;
    use windows::core::PCWSTR;
    let locale = locale_name_utf16();
    let mut buf = [0u16; 80];
    let n = unsafe {
        GetLocaleInfoEx(
            PCWSTR::from_raw(locale.as_ptr()),
            lc_type,
            Some(&mut buf),
        )
    };
    if n <= 0 {
        return String::new();
    }
    // The returned count includes the terminating NUL.
    let len = (n as usize).saturating_sub(1).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(windows)]
fn locale_month_name(m: usize, abrev: bool) -> String {
    use windows::Win32::Globalization::{LOCALE_SABBREVMONTHNAME1, LOCALE_SMONTHNAME1};
    let base = if abrev {
        LOCALE_SABBREVMONTHNAME1
    } else {
        LOCALE_SMONTHNAME1
    };
    get_locale_info(base + m as u32)
}

#[cfg(windows)]
fn locale_day_name(i: usize, forma: i32) -> String {
    use windows::Win32::Globalization::{
        LOCALE_SABBREVDAYNAME1, LOCALE_SDAYNAME1, LOCALE_SSHORTESTDAYNAME1,
    };
    let base = if forma == 0 {
        LOCALE_SDAYNAME1
    } else if forma == 1 {
        LOCALE_SABBREVDAYNAME1
    } else {
        LOCALE_SSHORTESTDAYNAME1
    };
    get_locale_info(base + i as u32)
}

#[cfg(windows)]
fn cap_windows(s: &str) -> String {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Globalization::{LCMapStringEx, LCMAP_UPPERCASE};
    use windows::core::PCWSTR;
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    // The C++ call maps exactly one UTF-16 unit; an astral character (two
    // units) cannot be mapped that way, so leave the string unchanged.
    if first.len_utf16() != 1 {
        return s.to_string();
    }
    let rest = chars.as_str();
    let locale = locale_name_utf16();
    let src = [first as u16];
    let mut dst = [0u16; 1];
    let n = unsafe {
        LCMapStringEx(
            PCWSTR::from_raw(locale.as_ptr()),
            LCMAP_UPPERCASE,
            &src,
            Some(&mut dst),
            None,
            None,
            LPARAM(0),
        )
    };
    if n == 1 {
        let mut out = String::new();
        if let Some(c) = char::decode_utf16([dst[0]].into_iter())
            .next()
            .and_then(|r| r.ok())
        {
            out.push(c);
        }
        out.push_str(rest);
        out
    } else {
        s.to_string()
    }
}

/// Format a `DatePattern()` pattern. Implements the tokens used by the table
/// (`yyyy`, `yy`, `MMMM`, `MMM`, `MM`, `M`, `dddd`, `ddd`, `dd`, `d`) and
/// single-quoted literals (`''` is a literal quote); anything else is copied
/// verbatim. Month/weekday names come from `month_name()` / `day_name()`.
fn format_date_pattern(pattern: &str, st: &DateParts) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    let mut in_quote = false;
    while let Some(c) = chars.next() {
        if in_quote {
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    in_quote = false;
                }
            } else {
                out.push(c);
            }
            continue;
        }
        match c {
            '\'' => {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else {
                    in_quote = true;
                }
            }
            'y' => {
                let mut n = 1;
                while chars.peek() == Some(&'y') {
                    chars.next();
                    n += 1;
                }
                if n >= 4 {
                    out.push_str(&format!("{:04}", st.year));
                } else if n == 2 {
                    out.push_str(&format!("{:02}", st.year % 100));
                } else {
                    out.push_str(&st.year.to_string());
                }
            }
            'M' => {
                let mut n = 1;
                while chars.peek() == Some(&'M') {
                    chars.next();
                    n += 1;
                }
                match n {
                    1 => out.push_str(&st.month.to_string()),
                    2 => out.push_str(&format!("{:02}", st.month)),
                    3 => out.push_str(&month_name(st.month as i32, true)),
                    _ => out.push_str(&month_name(st.month as i32, false)),
                }
            }
            'd' => {
                let mut n = 1;
                while chars.peek() == Some(&'d') {
                    chars.next();
                    n += 1;
                }
                // `day_name()` takes the C++ convention value: SYSTEMTIME
                // weekday (0 = Sunday) + 1, wrapped.
                let cpp_day = (st.day_of_week as i32 + 1) % 7;
                match n {
                    1 => out.push_str(&st.day.to_string()),
                    2 => out.push_str(&format!("{:02}", st.day)),
                    3 => out.push_str(&day_name(cpp_day, 1)),
                    _ => out.push_str(&day_name(cpp_day, 0)),
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// `Date()`: format a date with the current language's pattern for `kind`.
pub fn date(st: &DateParts, kind: DateKind) -> String {
    format_date_pattern(date_pattern(kind), st)
}

/// `DateTime()`: `Date()` plus the translated `" às "` separator and `HH:MM`.
pub fn date_time(st: &DateParts, kind: DateKind) -> String {
    let time = format!("{:02}:{:02}", st.hour, st.minute);
    let mut sep = tr(" às ").to_string();
    if sep.is_empty() {
        sep = " ".to_string();
    }
    format!("{}{}{}", date(st, kind), sep, time)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::MutexGuard;

    /// Serialises tests: they share the global current language.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lang_lock() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn from_code_basics() {
        let _g = lang_lock();
        assert_eq!(from_code("pt"), Lang::PT);
        assert_eq!(from_code("pt-BR"), Lang::PT);
        assert_eq!(from_code("xx"), Lang::EN);
        assert_eq!(from_code("EN"), Lang::EN);
        assert_eq!(from_code("en"), Lang::EN);
        assert_eq!(from_code("es"), Lang::ES);
        assert_eq!(from_code("ja"), Lang::JA);
        assert_eq!(from_code("zh"), Lang::ZH);
        assert_eq!(from_code(""), Lang::EN);
        assert_eq!(from_code("e"), Lang::EN);
    }

    #[test]
    fn info_table() {
        let _g = lang_lock();
        assert_eq!(K_INFO.len(), 12);
        assert_eq!(Lang::COUNT, 12);
        assert_eq!(K_INFO[Lang::PT.index()].code, "pt");
        assert_eq!(K_INFO[Lang::PT.index()].locale, "pt-BR");
        assert_eq!(K_INFO[Lang::PT.index()].native, "Português (Brasil)");
        assert_eq!(K_INFO[Lang::EN.index()].code, "en");
        assert_eq!(K_INFO[Lang::JA.index()].native, "日本語");
        assert_eq!(K_INFO[Lang::ZH.index()].native, "简体中文");
        assert_eq!(K_INFO[Lang::TR.index()].locale, "tr-TR");
        assert_eq!(K_MENU_ORDER[0], Lang::EN);
        assert_eq!(K_MENU_ORDER[1], Lang::PT);
        assert_eq!(K_MENU_ORDER[11], Lang::ZH);
    }

    #[test]
    fn set_and_current() {
        let _g = lang_lock();
        set(Lang::FR);
        assert_eq!(current(), Lang::FR);
        assert_eq!(code(), "fr");
        assert_eq!(locale(), "fr-FR");
        assert!(!is_en());
        assert!(!is_pt());
        set_code("de");
        assert_eq!(current(), Lang::DE);
        set_index(99);
        assert_eq!(current(), Lang::EN);
        set_index(-3);
        assert_eq!(current(), Lang::EN);
        reload();
        // No APPDATA on a plain host: reload falls back to EN.
        assert_eq!(current(), Lang::EN);
        set(Lang::PT);
        assert!(is_pt());
    }

    #[test]
    fn tr_returns_pt_when_pt() {
        let _g = lang_lock();
        set(Lang::PT);
        assert_eq!(tr("Cancelar"), "Cancelar");
        assert_eq!(tr("Qualquer coisa"), "Qualquer coisa");
        assert_eq!(tr_pick("Cancelar", "Cancel"), "Cancelar");
    }

    #[test]
    fn tr_pick_en() {
        let _g = lang_lock();
        set(Lang::EN);
        assert_eq!(tr_pick("Cancelar", "Cancel"), "Cancel");
    }

    #[test]
    fn decimal_comma_values() {
        let _g = lang_lock();
        set(Lang::EN);
        assert!(!decimal_comma());
        set(Lang::JA);
        assert!(!decimal_comma());
        set(Lang::ZH);
        assert!(!decimal_comma());
        set(Lang::KO);
        assert!(!decimal_comma());
        set(Lang::PT);
        assert!(decimal_comma());
        set(Lang::DE);
        assert!(decimal_comma());
        set(Lang::FR);
        assert!(decimal_comma());
    }

    #[test]
    fn compass_values() {
        let _g = lang_lock();
        set(Lang::EN);
        assert_eq!(compass(0), "N");
        assert_eq!(compass(1), "E");
        assert_eq!(compass(2), "S");
        assert_eq!(compass(3), "W");
        assert_eq!(compass(4), "N");
        set(Lang::PT);
        assert_eq!(compass(1), "L");
        assert_eq!(compass(3), "O");
        set(Lang::JA);
        assert_eq!(compass(0), "北");
        assert_eq!(compass(1), "東");
        set(Lang::TR);
        assert_eq!(compass(0), "K");
        assert_eq!(compass(1), "D");
        assert_eq!(compass(2), "G");
        assert_eq!(compass(3), "B");
        set(Lang::RU);
        assert_eq!(compass(0), "С");
        assert_eq!(compass(3), "З");
    }

    #[test]
    fn date_patterns() {
        let _g = lang_lock();
        set(Lang::PT);
        assert_eq!(date_pattern(DateKind::Long), "d 'de' MMMM 'de' yyyy");
        assert_eq!(date_pattern(DateKind::Short), "d 'de' MMM 'de' yyyy");
        set(Lang::EN);
        assert_eq!(date_pattern(DateKind::Long), "MMMM d, yyyy");
        set(Lang::JA);
        assert_eq!(date_pattern(DateKind::Short), "yyyy/MM/dd");
        set(Lang::KO);
        assert_eq!(date_pattern(DateKind::Short), "yyyy. M. d.");
        set(Lang::RU);
        assert_eq!(date_pattern(DateKind::Long), "d MMMM yyyy 'г.'");
    }

    #[test]
    fn month_name_numeric_languages() {
        let _g = lang_lock();
        set(Lang::ZH);
        assert_eq!(month_name(3, false), "3月");
        assert_eq!(month_name(12, true), "12月");
        set(Lang::JA);
        assert_eq!(month_name(1, false), "1月");
        set(Lang::KO);
        assert_eq!(month_name(5, false), "5월");
        // Wrapping, as in C++: month 13 == January, month 0 == December.
        assert_eq!(month_name(13, false), "1월");
        assert_eq!(month_name(0, false), "12월");
    }

    #[test]
    fn cap_first_char() {
        let _g = lang_lock();
        assert_eq!(cap("abc"), "Abc");
        assert_eq!(cap(""), "");
        assert_eq!(cap("éclair"), "Éclair");
        assert_eq!(cap("already"), "Already");
    }

    #[test]
    fn date_and_datetime_portable() {
        let _g = lang_lock();
        set(Lang::EN);
        // 5 March 2026, a Thursday (day_of_week 4, Sunday = 0).
        let st = DateParts {
            year: 2026,
            month: 3,
            day: 5,
            day_of_week: 4,
            hour: 9,
            minute: 7,
            second: 0,
        };
        assert_eq!(date(&st, DateKind::Long), "March 5, 2026");
        assert_eq!(date(&st, DateKind::WeekdayLong), "Thursday, March 5");
        assert_eq!(date(&st, DateKind::WeekdayShort), "Thu Mar 5");
        assert_eq!(date(&st, DateKind::Short), "Mar 5, 2026");
        assert_eq!(date_time(&st, DateKind::Long), "March 5, 2026 at 09:07");
    }

    #[test]
    fn lookups_per_language() {
        let _g = lang_lock();
        // (language, Portuguese key, expected translation), each verified
        // against its `idioma_*.inc` file while porting.
        let cases: &[(Lang, &str, &str)] = &[
            (Lang::EN, "Cancelar", "Cancel"),
            (Lang::EN, "Sim", "Yes"),
            (Lang::EN, "Não", "No"),
            (Lang::EN, "Abrir", "Open"),
            (Lang::EN, "Fechar", "Close"),
            (Lang::EN, "Salvar", "Save"),
            (Lang::ES, "Cancelar", "Cancelar"),
            (Lang::ES, "Sim", "Sí"),
            (Lang::ES, "Abrir", "Abrir"),
            (Lang::ES, "Fechar", "Cerrar"),
            (Lang::ES, "Salvar", "Guardar"),
            (Lang::FR, "Cancelar", "Annuler"),
            (Lang::FR, "Sim", "Oui"),
            (Lang::FR, "Abrir", "Ouvrir"),
            (Lang::FR, "Fechar", "Fermer"),
            (Lang::FR, "Salvar", "Enregistrer"),
            (Lang::DE, "Cancelar", "Abbrechen"),
            (Lang::DE, "Sim", "Ja"),
            (Lang::DE, "Abrir", "Öffnen"),
            (Lang::DE, "Fechar", "Schließen"),
            (Lang::DE, "Salvar", "Sichern"),
            (Lang::IT, "Cancelar", "Annulla"),
            (Lang::IT, "Sim", "Sì"),
            (Lang::IT, "Abrir", "Apri"),
            (Lang::IT, "Fechar", "Chiudi"),
            (Lang::IT, "Salvar", "Salva"),
            (Lang::JA, "Cancelar", "キャンセル"),
            (Lang::JA, "Sim", "はい"),
            (Lang::JA, "Abrir", "開く"),
            (Lang::JA, "Fechar", "閉じる"),
            (Lang::JA, "Salvar", "保存"),
            (Lang::ZH, "Cancelar", "取消"),
            (Lang::ZH, "Sim", "是"),
            (Lang::ZH, "Abrir", "打开"),
            (Lang::ZH, "Fechar", "关闭"),
            (Lang::ZH, "Salvar", "存储"),
            (Lang::KO, "Cancelar", "취소"),
            (Lang::KO, "Sim", "예"),
            (Lang::KO, "Abrir", "열기"),
            (Lang::KO, "Fechar", "닫기"),
            (Lang::KO, "Salvar", "저장"),
            (Lang::RU, "Cancelar", "Отменить"),
            (Lang::RU, "Sim", "Да"),
            (Lang::RU, "Abrir", "Открыть"),
            (Lang::RU, "Fechar", "Закрыть"),
            (Lang::RU, "Salvar", "Сохранить"),
            (Lang::PL, "Cancelar", "Anuluj"),
            (Lang::PL, "Sim", "Tak"),
            (Lang::PL, "Abrir", "Otwórz"),
            (Lang::PL, "Fechar", "Zamknij"),
            (Lang::PL, "Salvar", "Zachowaj"),
            (Lang::TR, "Cancelar", "Vazgeç"),
            (Lang::TR, "Sim", "Evet"),
            (Lang::TR, "Abrir", "Aç"),
            (Lang::TR, "Fechar", "Kapat"),
            (Lang::TR, "Salvar", "Kaydet"),
        ];
        for &(lang, key, expected) in cases {
            set(lang);
            assert_eq!(tr(key), expected, "{lang:?} tr({key:?})");
        }
    }

    #[test]
    fn fallback_to_en_when_key_missing() {
        let _g = lang_lock();
        // Present in the EN table, absent from the ES table (verified while
        // porting): ES falls back to the EN translation.
        set(Lang::EN);
        assert_eq!(
            tr("Instalar atualizações automaticamente"),
            "Install updates automatically"
        );
        set(Lang::ES);
        assert_eq!(
            tr("Instalar atualizações automaticamente"),
            "Install updates automatically"
        );
        // A key in no map at all returns the key itself.
        set(Lang::DE);
        assert_eq!(tr("Chave que não existe"), "Chave que não existe");
    }

    #[test]
    fn table_entry_counts() {
        let _g = lang_lock();
        assert_eq!(tables::en::TABLE.len(), 1794);
        assert_eq!(tables::es::TABLE.len(), 1795);
        assert_eq!(tables::fr::TABLE.len(), 1795);
        assert_eq!(tables::de::TABLE.len(), 1795);
        assert_eq!(tables::it::TABLE.len(), 1795);
        assert_eq!(tables::ja::TABLE.len(), 1795);
        assert_eq!(tables::zh::TABLE.len(), 1795);
        assert_eq!(tables::ko::TABLE.len(), 1795);
        assert_eq!(tables::ru::TABLE.len(), 1795);
        assert_eq!(tables::pl::TABLE.len(), 1795);
        assert_eq!(tables::tr::TABLE.len(), 1795);
    }
}
