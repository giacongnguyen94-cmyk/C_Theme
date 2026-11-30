//! Fontes CJK (fallback DirectWrite) — porte de `src/comum/fonte_cjk.h`.
//!
//! A leitura das preferências (`idioma=`/`fonte_cjk=` de
//! `%APPDATA%\\Shell\\ajustes.txt`) e a escolha das cadeias de fallback
//! por língua são lógica pura ([`parse_prefs`]/[`cadeias`]). A construção
//! do `IDWriteFontFallback` e o `Format` usam DirectWrite real, só no
//! alvo Windows (`#[cfg(windows)]`); noutros alvos essas funções não
//! existem (a API DirectWrite não existe fora do Windows).

use std::sync::OnceLock;

/// Preferências lidas de `ajustes.txt` — `cjk::Prefs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prefs {
    /// Código de língua de 2 letras (`"ko"`/`"ja"`/`"zh"`, ou `""`).
    pub lang: String,
    /// Fonte CJK preferida do utilizador (ou `""`).
    pub font: String,
}

/// `ReadPrefs` sem o ficheiro: extrai `idioma=` (2 letras) e `fonte_cjk=`
/// do texto de `ajustes.txt`. Reproduz o C++: corta `\n`/`\r`/espaço no
/// fim de cada linha e ignora um BOM inicial.
pub fn parse_prefs(texto: &str) -> Prefs {
    let mut r = Prefs::default();
    for linha in texto.lines() {
        let mut l = linha.trim_end_matches(['\n', '\r', ' ']);
        if let Some(s) = l.strip_prefix('\u{feff}') {
            l = s;
        }
        if let Some(v) = l.strip_prefix("idioma=") {
            r.lang = v.chars().take(2).collect();
        } else if let Some(v) = l.strip_prefix("fonte_cjk=") {
            r.font = v.to_string();
        }
    }
    r
}

/// Lê `%APPDATA%\\Shell\\ajustes.txt` (UTF-8) e devolve as preferências;
/// sem ficheiro (ou sem `APPDATA`) devolve o default. Cacheado, como o
/// `static` do C++.
pub fn read_prefs() -> &'static Prefs {
    static P: OnceLock<Prefs> = OnceLock::new();
    P.get_or_init(|| {
        let mut path = match std::env::var("APPDATA") {
            Ok(a) => format!("{a}\\Shell\\ajustes.txt"),
            Err(_) => return Prefs::default(),
        };
        let _ = &mut path;
        match std::fs::read_to_string(&path) {
            Ok(t) => parse_prefs(&t),
            Err(_) => Prefs::default(),
        }
    })
}

/// As cadeias de `Fallback()`, dada a língua e a fonte preferida.
/// A fonte do utilizador vai para o início da cadeia "dele"
/// (coreana por omissão quando a língua não é `ja` nem `zh`).
/// A fonte do utilizador é devolvida como `Cow::Borrowed`, por isso a
/// struct resultante referencia-a (ver [`CadeiasComFonte`]).
pub fn cadeias_com_fonte<'a>(lang: &str, font: &'a str) -> CadeiasComFonte<'a> {
    let ko = lang == "ko";
    let ja = lang == "ja";
    let zh = lang == "zh";
    let chain = |v: Vec<&'static str>, mine: bool| -> Vec<std::borrow::Cow<'a, str>> {
        let mut out: Vec<std::borrow::Cow<'a, str>> =
            v.into_iter().map(std::borrow::Cow::Borrowed).collect();
        if mine && !font.is_empty() {
            out.insert(0, std::borrow::Cow::Borrowed(font));
        }
        out
    };
    CadeiasComFonte {
        kr: chain(
            vec![
                "Apple SD Gothic Neo",
                "Pretendard",
                "Pretendard Variable",
                "Noto Sans KR",
                "Malgun Gothic",
            ],
            ko || (!ja && !zh),
        ),
        jp: chain(
            vec![
                "Hiragino Sans",
                "Hiragino Kaku Gothic ProN",
                "Noto Sans JP",
                "Yu Gothic UI",
                "Meiryo UI",
            ],
            ja,
        ),
        cn: chain(
            vec!["PingFang SC", "Noto Sans SC", "Microsoft YaHei UI"],
            zh,
        ),
    }
}

/// Cadeias de fallback com a fonte do utilizador (ver
/// [`cadeias_com_fonte`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CadeiasComFonte<'a> {
    pub kr: Vec<std::borrow::Cow<'a, str>>,
    pub jp: Vec<std::borrow::Cow<'a, str>>,
    pub cn: Vec<std::borrow::Cow<'a, str>>,
}

/// Intervalos Unicode do C++ (`DWRITE_UNICODE_RANGE`).
pub mod ranges {
    /// Hangul (6 intervalos).
    pub const HANGUL: &[(u32, u32)] = &[
        (0x1100, 0x11FF),
        (0x3130, 0x318F),
        (0xA960, 0xA97F),
        (0xAC00, 0xD7AF),
        (0xD7B0, 0xD7FF),
        (0xFFA0, 0xFFDC),
    ];
    /// Kana (3 intervalos).
    pub const KANA: &[(u32, u32)] = &[(0x3040, 0x30FF), (0x31F0, 0x31FF), (0xFF66, 0xFF9F)];
    /// Han (6 intervalos).
    pub const HAN: &[(u32, u32)] = &[
        (0x3000, 0x303F),
        (0x3400, 0x4DBF),
        (0x4E00, 0x9FFF),
        (0xF900, 0xFAFF),
        (0xFF00, 0xFF65),
        (0xFFE0, 0xFFEF),
    ];
}

/// Locales usados nos `AddMapping` do C++.
pub const LOCALE_KO: &str = "ko-KR";
/// `ja-JP`.
pub const LOCALE_JA: &str = "ja-JP";
/// `zh-CN`.
pub const LOCALE_ZH: &str = "zh-CN";

/// DirectWrite real — só existe no alvo Windows.
#[cfg(windows)]
pub mod dwrite {
    use super::{cadeias_com_fonte, read_prefs, ranges};
    use std::sync::Mutex;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_STRETCH, DWRITE_FONT_STYLE, DWRITE_FONT_WEIGHT, DWRITE_UNICODE_RANGE,
        IDWriteFactory, IDWriteFactory2, IDWriteFontCollection, IDWriteFontFallback,
        IDWriteTextFormat, IDWriteTextFormat1,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    static FB: Mutex<Option<IDWriteFontFallback>> = Mutex::new(None);

    fn ranges_para(v: &[(u32, u32)]) -> Vec<DWRITE_UNICODE_RANGE> {
        v.iter()
            .map(|&(first, last)| DWRITE_UNICODE_RANGE { first, last })
            .collect()
    }

    fn familias<'a>(nomes: &[std::borrow::Cow<'a, str>]) -> (Vec<HSTRING>, Vec<*const u16>) {
        let hs: Vec<HSTRING> = nomes.iter().map(|n| HSTRING::from(n.as_ref())).collect();
        let ptrs: Vec<*const u16> = hs.iter().map(|h| h.as_ptr()).collect();
        (hs, ptrs)
    }

    /// `cjk::FamiliaPreferida(factory)` — "SF Pro Text" > "Inter" >
    /// "Segoe UI" (a escolha de família do `app2d::Init` do C++).
    pub fn familia_preferida(factory: &IDWriteFactory) -> String {
        use windows::core::PCWSTR;
        let mut coll: Option<IDWriteFontCollection> = None;
        unsafe {
            if factory
                .GetSystemFontCollection(&mut coll, windows::Win32::Foundation::BOOL(0))
                .is_err()
            {
                return "Segoe UI".to_string();
            }
        }
        let Some(coll) = coll else {
            return "Segoe UI".to_string();
        };
        for nome in ["SF Pro Text", "Inter"] {
            let wide: Vec<u16> = nome.encode_utf16().chain(std::iter::once(0)).collect();
            let mut idx = 0u32;
            let mut existe = windows::Win32::Foundation::BOOL(0);
            unsafe {
                if coll
                    .FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut existe)
                    .is_ok()
                    && existe.as_bool()
                {
                    return nome.to_string();
                }
            }
        }
        "Segoe UI".to_string()
    }

    /// `cjk::Fallback(factory)` — constrói o fallback CJK uma vez
    /// (cacheado num `Mutex`, como o `static` do C++).
    pub fn fallback(factory: &IDWriteFactory) -> Option<IDWriteFontFallback> {
        let mut guard = FB.lock().ok()?;
        if let Some(fb) = &*guard {
            return Some(fb.clone());
        }
        let f2: IDWriteFactory2 = factory.cast().ok()?;
        let builder = unsafe { f2.CreateFontFallbackBuilder().ok()? };
        let p = read_prefs();
        let c = cadeias_com_fonte(&p.lang, &p.font);
        let ko = p.lang == "ko";
        let ja = p.lang == "ja";
        let zh = p.lang == "zh";
        let hangul = ranges_para(ranges::HANGUL);
        let kana = ranges_para(ranges::KANA);
        let han = ranges_para(ranges::HAN);
        unsafe {
            let ko_w: Vec<u16> = super::LOCALE_KO.encode_utf16().chain(std::iter::once(0)).collect();
            let ja_w: Vec<u16> = super::LOCALE_JA.encode_utf16().chain(std::iter::once(0)).collect();
            let zh_w: Vec<u16> = super::LOCALE_ZH.encode_utf16().chain(std::iter::once(0)).collect();
            let (kr_h, kr) = familias(&c.kr);
            let _ = kr_h;
            builder
                .AddMapping(&hangul, &kr, None, PCWSTR(ko_w.as_ptr()), PCWSTR::null(), 1.0)
                .ok()?;
            let (jp_h, jp) = familias(&c.jp);
            let _ = jp_h;
            builder
                .AddMapping(&kana, &jp, None, PCWSTR(ja_w.as_ptr()), PCWSTR::null(), 1.0)
                .ok()?;
            if ko {
                builder
                    .AddMapping(&han, &kr, None, PCWSTR(ko_w.as_ptr()), PCWSTR::null(), 1.0)
                    .ok()?;
            } else if ja {
                builder
                    .AddMapping(&han, &jp, None, PCWSTR(ja_w.as_ptr()), PCWSTR::null(), 1.0)
                    .ok()?;
            } else if zh {
                let (cn_h, cn) = familias(&c.cn);
                let _ = cn_h;
                builder
                    .AddMapping(&han, &cn, None, PCWSTR(zh_w.as_ptr()), PCWSTR::null(), 1.0)
                    .ok()?;
            }
            if let Ok(sys) = f2.GetSystemFontFallback() {
                let _ = builder.AddMappings(&sys);
            }
            let fb = builder.CreateFontFallback().ok()?;
            *guard = Some(fb.clone());
            Some(fb)
        }
    }

    /// `cjk::Apply(factory, tf)` — aplica o fallback ao formato de texto.
    pub fn apply(factory: &IDWriteFactory, tf: &IDWriteTextFormat) {
        let Some(fb) = fallback(factory) else {
            return;
        };
        if let Ok(t1) = tf.cast::<IDWriteTextFormat1>() {
            unsafe {
                let _ = t1.SetFontFallback(&fb);
            }
        }
    }

    /// `cjk::Format(...)` — `CreateTextFormat` + `Apply`.
    /// Devolve `Err(())` quando a factory é nula ou a criação falha
    /// (o C++ devolvia o `HRESULT`).
    pub fn format(
        factory: &IDWriteFactory,
        family: &str,
        collection: Option<&IDWriteFontCollection>,
        weight: DWRITE_FONT_WEIGHT,
        style: DWRITE_FONT_STYLE,
        stretch: DWRITE_FONT_STRETCH,
        size: f32,
        locale: &str,
    ) -> Result<IDWriteTextFormat, ()> {
        let fam = HSTRING::from(family);
        let loc = HSTRING::from(locale);
        let tf = unsafe {
            factory
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    collection,
                    weight,
                    style,
                    stretch,
                    size,
                    PCWSTR(loc.as_ptr()),
                )
                .map_err(|_| ())?
        };
        apply(factory, &tf);
        Ok(tf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_prefs_basico() {
        let t = "idioma=ja\nfonte_cjk=Yu Gothic UI\noutra=1\n";
        let p = parse_prefs(t);
        assert_eq!(p.lang, "ja");
        assert_eq!(p.font, "Yu Gothic UI");
        // Só 2 letras de idioma; BOM inicial ignorado; espaços no fim.
        let t = "\u{feff}idioma=zh-TW   \nfonte_cjk=Noto Sans SC \n";
        let p = parse_prefs(t);
        assert_eq!(p.lang, "zh");
        assert_eq!(p.font, "Noto Sans SC");
        assert_eq!(parse_prefs(""), Prefs::default());
        assert_eq!(parse_prefs("idioma=\n"), Prefs::default());
    }

    #[test]
    fn cadeias_por_lingua() {
        // Coreano: fonte do utilizador à frente da cadeia KR e do Han.
        let c = cadeias_com_fonte("ko", "Minha Fonte");
        assert_eq!(c.kr[0].as_ref(), "Minha Fonte");
        assert_eq!(c.kr[1].as_ref(), "Apple SD Gothic Neo");
        assert_eq!(c.jp[0].as_ref(), "Hiragino Sans");
        // Japonês: fonte à frente da cadeia JP.
        let c = cadeias_com_fonte("ja", "Minha Fonte");
        assert_eq!(c.jp[0].as_ref(), "Minha Fonte");
        assert_eq!(c.kr[0].as_ref(), "Apple SD Gothic Neo");
        // Sem língua: cadeia KR leva a fonte (ko || (!ja && !zh)).
        let c = cadeias_com_fonte("", "Minha Fonte");
        assert_eq!(c.kr[0].as_ref(), "Minha Fonte");
        // Sem fonte: cadeias começam nas fontes do sistema.
        let c = cadeias_com_fonte("zh", "");
        assert_eq!(c.cn[0].as_ref(), "PingFang SC");
        assert_eq!(c.kr[0].as_ref(), "Apple SD Gothic Neo");
    }

    #[test]
    fn intervalos() {
        assert_eq!(ranges::HANGUL.len(), 6);
        assert_eq!(ranges::KANA.len(), 3);
        assert_eq!(ranges::HAN.len(), 6);
        assert!(ranges::HAN.contains(&(0x4E00, 0x9FFF)));
    }
}
