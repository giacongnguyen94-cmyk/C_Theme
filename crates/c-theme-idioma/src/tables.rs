//! Translation tables ported from `C_Theme/src/comum/idioma_*.inc`.
//!
//! Each module holds one language as a static slice of `(portuguese, translation)`
//! pairs, in the exact order of its `.inc` file, with keys and values preserved
//! byte-for-byte (including accents, punctuation and format placeholders).
//! Portuguese itself has no table: it is the source language, so `tr()` returns
//! the key unchanged when the current language is PT.
//!
//! Entry counts (counted while porting; the `.inc` files have one entry per line
//! plus a trailing blank line): EN 1794, ES 1795, FR 1795, DE 1795, IT 1795,
//! JA 1795, ZH 1795, KO 1795, RU 1795, PL 1795, TR 1795.

pub mod de;
pub mod en;
pub mod es;
pub mod fr;
pub mod it;
pub mod ja;
pub mod ko;
pub mod pl;
pub mod ru;
pub mod tr;
pub mod zh;

use crate::Lang;

/// The translation slice for `lang`, or `None` for PT (source language).
/// Mirrors C++ `MapFor()`: PT has no map.
pub fn table_for(lang: Lang) -> Option<&'static [(&'static str, &'static str)]> {
    match lang {
        Lang::PT => None,
        Lang::EN => Some(en::TABLE),
        Lang::ES => Some(es::TABLE),
        Lang::FR => Some(fr::TABLE),
        Lang::DE => Some(de::TABLE),
        Lang::IT => Some(it::TABLE),
        Lang::JA => Some(ja::TABLE),
        Lang::ZH => Some(zh::TABLE),
        Lang::KO => Some(ko::TABLE),
        Lang::RU => Some(ru::TABLE),
        Lang::PL => Some(pl::TABLE),
        Lang::TR => Some(tr::TABLE),
    }
}
