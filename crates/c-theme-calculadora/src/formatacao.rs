//! Formatação de números — port de `FormatNum`, `FormatTyped`, `PlainNum`,
//! `Group` e `ConvFormat` de `src/calculadora/main.cpp`.
//!
//! Regras do original (locale pt-BR por omissão em `Separadores::padrao_pt_br`,
//! mas o `main.cpp` lê o locale do Windows: `g_dec` = separador decimal,
//! `g_grp` = separador de milhares):
//! - valores não finitos → `"Erro"`;
//! - `0` → `"0"`;
//! - notação fixa quando `-8 <= expoente < sig`, com
//!   `dec = clamp(sig - 1 - ex, 0, 17)` casas decimais e zeros à direita
//!   cortados; caso contrário notação científica `m e ±exp` sem zeros à
//!   esquerda no expoente e sem `+`;
//! - o sinal negativo é `−` (U+2212, `MINUS SIGN`), não `-` ASCII;
//! - a parte inteira é agrupada de 3 em 3 com o separador de milhares.

/// Separadores de locale (decimal e milhares).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Separadores {
    /// Separador decimal (`g_dec` no C++). Ex.: `'.'` (en-US) ou `','` (pt-BR).
    pub decimal: char,
    /// Separador de milhares (`g_grp` no C++). Ex.: `','` (en-US) ou `'.'` (pt-BR).
    pub grupo: char,
}

impl Separadores {
    /// Locale en-US / C: decimal `.`, milhares `,`.
    pub const EN_US: Separadores = Separadores { decimal: '.', grupo: ',' };
    /// Locale pt-BR: decimal `,`, milhares `.`.
    pub const PT_BR: Separadores = Separadores { decimal: ',', grupo: '.' };
}

impl Default for Separadores {
    fn default() -> Self {
        Separadores::EN_US
    }
}

/// Agrupa os dígitos da parte inteira de 3 em 3 (`Group` no C++).
pub fn agrupar(digitos: &str, grupo: char) -> String {
    let mut out = String::new();
    let n = digitos.chars().count();
    for (i, c) in digitos.chars().enumerate() {
        out.push(c);
        let resto = n - 1 - i;
        if resto > 0 && resto % 3 == 0 {
            out.push(grupo);
        }
    }
    out
}

fn localizar(s: &str, agrupar_int: bool, sep: &Separadores) -> String {
    let (ip, fp) = match s.find('.') {
        Some(dot) => (&s[..dot], &s[dot + 1..]),
        None => (s, ""),
    };
    let fp = fp.trim_end_matches('0');
    let mut out = if agrupar_int { agrupar(ip, sep.grupo) } else { ip.to_string() };
    if !fp.is_empty() {
        out.push(sep.decimal);
        out.push_str(fp);
    }
    out
}

/// `FormatNum(v, sig, group)` do C++.
pub fn format_num(v: f64, sig: i32, agrupar_int: bool, sep: &Separadores) -> String {
    if !v.is_finite() {
        return "Erro".to_string();
    }
    if v == 0.0 {
        return "0".to_string();
    }
    let a = v.abs();
    let ex = a.log10().floor() as i32;
    let sinal = if v < 0.0 { "−" } else { "" };
    if ex < sig && ex >= -8 {
        let dec = (sig - 1 - ex).clamp(0, 17) as usize;
        let s = format!("{a:.dec$}", dec = dec);
        let loc = localizar(&s, agrupar_int, sep);
        if loc != "0" {
            return format!("{sinal}{loc}");
        }
        // Cai para notação científica se o arredondamento deu "0".
    }
    let prec = (sig - 5).max(1) as usize;
    let s = format!("{a:.prec$e}", prec = prec);
    let (mant, exp_txt) = match s.find('e') {
        Some(e) => (&s[..e], &s[e + 1..]),
        None => (s.as_str(), "0"),
    };
    let exp: i32 = exp_txt.parse().unwrap_or(0);
    let m = localizar(mant, agrupar_int, sep);
    format!("{sinal}{m}e{}{}", if exp < 0 { "−" } else { "" }, exp.abs())
}

/// `FormatNum(v, sig)` com os separadores padrão (en-US).
pub fn format_num_padrao(v: f64, sig: i32) -> String {
    format_num(v, sig, true, &Separadores::default())
}

/// `ConvFormat(v)` do C++: `FormatNum(v, 10)` agrupado.
pub fn format_conversao(v: f64) -> String {
    format_num(v, 10, true, &Separadores::default())
}

/// `PlainNum(v)` do C++: `FormatNum(v, 15, false)` com `−` trocado por `-`.
pub fn plain_num(v: f64) -> String {
    format_num(v, 15, false, &Separadores::default()).replace('−', "-")
}

/// `FormatTyped(s)` do C++: formata a cadeia digitada (entrada em curso).
/// Troca o `-` inicial por `−`, agrupa a parte inteira e usa o separador
/// decimal do locale; o expoente `e` é preservado, com `-` trocado por `−`.
pub fn format_typed(s: &str, sep: &Separadores) -> String {
    let (sinal, corpo) = match s.strip_prefix('-') {
        Some(resto) => ("−", resto),
        None => ("", s),
    };
    let (mant, exp) = match corpo.find('e') {
        Some(e) => (&corpo[..e], Some(&corpo[e + 1..])),
        None => (corpo, None),
    };
    let (ip, fp) = match mant.find('.') {
        Some(dot) => (&mant[..dot], Some(&mant[dot + 1..])),
        None => (mant, None),
    };
    let mut out = format!("{sinal}{}", agrupar(if ip.is_empty() { "0" } else { ip }, sep.grupo));
    if let Some(fp) = fp {
        out.push(sep.decimal);
        out.push_str(fp);
    }
    if let Some(exp) = exp {
        out.push('e');
        for c in exp.chars() {
            out.push(if c == '-' { '−' } else { c });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_e_infinito() {
        assert_eq!(format_num(0.0, 10, true, &Separadores::EN_US), "0");
        assert_eq!(format_num(f64::NAN, 10, true, &Separadores::EN_US), "Erro");
        assert_eq!(format_num(f64::INFINITY, 10, true, &Separadores::EN_US), "Erro");
        assert_eq!(format_num(f64::NEG_INFINITY, 10, true, &Separadores::EN_US), "Erro");
    }

    #[test]
    fn agrupamento_e_decimal() {
        assert_eq!(format_num(1_234_567.89, 10, true, &Separadores::EN_US), "1,234,567.89");
        assert_eq!(format_num(1_234_567.89, 10, true, &Separadores::PT_BR), "1.234.567,89");
        assert_eq!(format_num(1234.5, 10, false, &Separadores::EN_US), "1234.5");
        assert_eq!(format_num(-42.0, 10, true, &Separadores::EN_US), "−42");
    }

    #[test]
    fn notacao_cientifica() {
        // ex = 20 >= sig 10 -> científica, mantissa com max(1, sig-5)=5 casas.
        assert_eq!(format_num(1e20, 10, true, &Separadores::EN_US), "1e20");
        assert_eq!(format_num(1.5e-9, 10, true, &Separadores::EN_US), "1.5e−9");
        // ex = -5 está em [-8, sig): notação fixa.
        assert_eq!(format_num(0.00001, 10, true, &Separadores::EN_US), "0.00001");
    }

    #[test]
    fn plain_num_troca_sinal() {
        assert_eq!(plain_num(-12.5), "-12.5");
        assert_eq!(plain_num(3.0), "3");
    }

    #[test]
    fn format_typed_basico() {
        assert_eq!(format_typed("-1234.5", &Separadores::EN_US), "−1,234.5");
        assert_eq!(format_typed("1e-3", &Separadores::EN_US), "1e−3");
        assert_eq!(format_typed("0.", &Separadores::EN_US), "0.");
    }
}
