//! Motor puro da calculadora — port de `Fn`, `YRoot`, `Bin`, `Parser` e `Eval`
//! de `src/calculadora/main.cpp` (linhas ~40–430 do original).
//!
//! Diferenças em relação ao C++ (documentadas, não inventadas):
//! - O original **não tem tokenizer de cadeia**: os tokens são construídos
//!   tecla a tecla por `StdPress`/`Press`. O `tokenize` aqui é entrada nova
//!   do lado Rust, modelada em `Paste`/`CharKey`: o separador decimal e o
//!   de milhares vêm do locale (`Separadores`); o carácter de milhares é
//!   ignorado e o decimal vira `.` interno; `e`/`E` após dígito é expoente,
//!   `e` isolado é a constante de Euler; `x`/`X` é multiplicação.
//! - `eval` devolve `Result<f64, CalcError>`. O C++ devolvia `bool` + `NaN`
//!   (divisão por zero, domínio inválido e `tan(90°)` produzem `NaN` e o
//!   visor mostra `"Erro"`). Para preservar essa semântica sem perder a
//!   informação, `eval_tokens_raw` devolve o trio fiel `(ok, valor, erro)`
//!   e `eval` mapeia: sintaxe → `CalcError::Syntax`, `NaN` por divisão
//!   por zero → `DivByZero`, `NaN` de domínio → `Domain`, infinito → `Overflow`.
//!
//! Precedência (fiel ao `Parser` original):
//! ```text
//! Expr   := Term (('+' | '−') Term)*            // %: b.pct => a * b
//! Term   := Unary (('×' | '÷') Unary | Unary)*  // multiplicação implícita
//! Unary  := '−' Unary | Power                   // negação ANTES da potência:
//!                                                 // −2^2 = (−2)^2 = 4
//! Power  := Postfix (('^' | '√' | log_y) Unary)? // associativo à direita:
//!                                                 // 2^3^2 = 2^(3^2) = 512
//! Postfix:= Primary (('%' | '²' | '³' | '⁻¹' | '!'))*
//! Primary:= número | valor | 'π' | 'e' | '(' Expr ')'? | função Primary
//! ```
//! Notas: parêntese de fecho em falta é tolerado (`(2+3` = 5); função
//! aplica-se a um único `Primary` (`sin 30`, `sin(30)`, `sqrt 9`); `2π`,
//! `2(3)`, `3sin(30)` são multiplicação implícita.

use crate::formatacao::Separadores;

pub const PI: f64 = 3.14159265358979323846;
pub const E: f64 = 2.71828182845904523536;

/// Erros do avaliador. `Syntax`/`Empty` correspondem a `Eval` devolver
/// `false` no C++; os restantes correspondem a um `NaN`/infinito que o
/// visor original exibia como `"Erro"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    /// Expressão vazia (após o corte de tokens finais do `Eval`).
    Empty,
    /// Erro de sintaxe (token inesperado, operandos em falta, etc.).
    Syntax(String),
    /// Nome de função desconhecido (o original só tem as de `Fn`).
    UnknownFunction(String),
    /// Categoria de conversão desconhecida.
    UnknownCategory(String),
    /// Unidade de conversão desconhecida.
    UnknownUnit(String),
    /// Divisão por zero (`Bin`/`Term` devolvem `NaN` no C++).
    DivByZero,
    /// Argumento fora do domínio (`sqrt(-1)`, `log(0)`, `asin(2)`, `tan(90°)`…).
    Domain(String),
    /// Resultado infinito a partir de entradas finitas (`10^400`, `exp(1000)`…).
    Overflow,
    /// Resultado não finito sem causa mais específica registada.
    NotFinite,
}

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CalcError::Empty => write!(f, "expressão vazia"),
            CalcError::Syntax(s) => write!(f, "erro de sintaxe: {s}"),
            CalcError::UnknownFunction(s) => write!(f, "função desconhecida: {s}"),
            CalcError::UnknownCategory(s) => write!(f, "categoria desconhecida: {s}"),
            CalcError::UnknownUnit(s) => write!(f, "unidade desconhecida: {s}"),
            CalcError::DivByZero => write!(f, "divisão por zero"),
            CalcError::Domain(s) => write!(f, "fora do domínio: {s}"),
            CalcError::Overflow => write!(f, "overflow"),
            CalcError::NotFinite => write!(f, "resultado não finito"),
        }
    }
}

impl std::error::Error for CalcError {}

/// `enum TK` do C++.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// Número digitado (`T_NUM`, texto em `text`, ex. `"12.5"`, `"1e-3"`).
    Num,
    /// Valor já calculado / memória / aleatório (`T_VAL`, em `value`).
    Val,
    /// Constante `π` ou `e` (`T_CONST`, nome em `text`).
    Const,
    /// Operador binário `+ − × ÷` (`T_OP`, símbolo em `text`).
    Op,
    /// Menos unário (`T_NEG`).
    Neg,
    /// `(` (`T_LP`).
    Lp,
    /// `)` (`T_RP`).
    Rp,
    /// Função prefixa (`T_FUNC`, nome em `text`).
    Func,
    /// Operador pós-fixo `% ² ³ ⁻¹ !` (`T_POST`, símbolo em `text`).
    Post,
    /// Potência `^` (`T_POW`).
    Pow,
    /// Raiz de índice y (`T_YROOT`).
    YRoot,
    /// Logaritmo de base y (`T_LOGY`).
    LogY,
}

/// `struct Tok` do C++.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    /// Texto do token (número, símbolo do operador, nome da função/constante).
    pub text: String,
    /// Valor (`T_VAL`); 0 nos restantes.
    pub value: f64,
    /// Parêntese oculto inserido por `Wrap`/`Pow` (`hidden` no C++).
    pub hidden: bool,
}

impl Token {
    pub fn new(kind: TokenKind, text: &str) -> Self {
        Token { kind, text: text.to_string(), value: 0.0, hidden: false }
    }
    pub fn val(value: f64) -> Self {
        Token { kind: TokenKind::Val, text: String::new(), value, hidden: false }
    }
    pub fn num(text: &str) -> Self {
        Token::new(TokenKind::Num, text)
    }
    pub fn op(text: &str) -> Self {
        Token::new(TokenKind::Op, text)
    }
    pub fn func(name: &str) -> Self {
        Token::new(TokenKind::Func, name)
    }
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
}

/// Converte o texto de um `T_NUM` em `f64`, como `wcstod` no C++.
/// `"1e"` (expoente sem dígitos) vale `1`, como em `wcstod`.
pub fn parse_num_token(s: &str) -> f64 {
    if let Ok(v) = s.parse::<f64>() {
        return v;
    }
    let t = s.trim_end_matches('e').trim_end_matches("e-").trim_end_matches("e+");
    t.parse::<f64>().unwrap_or(0.0)
}

/// Função gama (Lanczos, g=7) — o std do Rust não tem `tgamma`.
/// Usada pelo factorial `!`: `tgamma(x + 1)` no C++.
pub fn gamma(z: f64) -> f64 {
    const P: [f64; 9] = [
        0.99999999999980993,
        676.5203681218851,
        -1259.1392167224028,
        771.32342877765313,
        -176.61502916214059,
        12.507343278686905,
        -0.13857109526572012,
        9.9843695780195716e-6,
        1.5056327351493116e-7,
    ];
    if z < 0.5 {
        return std::f64::consts::PI / ((std::f64::consts::PI * z).sin() * gamma(1.0 - z));
    }
    let z = z - 1.0;
    let mut x = P[0];
    for (i, p) in P.iter().enumerate().skip(1) {
        x += p / (z + i as f64);
    }
    let t = z + 7.5;
    (2.0 * std::f64::consts::PI).sqrt() * t.powf(z + 0.5) * (-t).exp() * x
}

/// `Fn(f, x)` do C++ (`g_rad` = `rad`).
/// Devolve `NaN` fora do domínio, tal como o original; resultados finitos
/// com `|r| < 1e-15` são zerados, como no C++.
pub fn apply_fn(f: &str, x: f64, rad: bool) -> f64 {
    let to_rad = if rad { 1.0 } else { PI / 180.0 };
    let from_rad = if rad { 1.0 } else { 180.0 / PI };
    let r = match f {
        "sin" => (x * to_rad).sin(),
        "cos" => (x * to_rad).cos(),
        "tan" => {
            let t = (x * to_rad).tan();
            if !rad && (x.abs() - 90.0) % 180.0 == 0.0 {
                f64::NAN
            } else {
                t
            }
        }
        "asin" => x.asin() * from_rad,
        "acos" => x.acos() * from_rad,
        "atan" => x.atan() * from_rad,
        "sinh" => x.sinh(),
        "cosh" => x.cosh(),
        "tanh" => x.tanh(),
        "asinh" => x.asinh(),
        "acosh" => x.acosh(),
        "atanh" => x.atanh(),
        "ln" => {
            if x > 0.0 {
                x.ln()
            } else {
                f64::NAN
            }
        }
        "log10" => {
            if x > 0.0 {
                x.log10()
            } else {
                f64::NAN
            }
        }
        "log2" => {
            if x > 0.0 {
                x.log2()
            } else {
                f64::NAN
            }
        }
        "sqrt" => {
            if x >= 0.0 {
                x.sqrt()
            } else {
                f64::NAN
            }
        }
        "cbrt" => x.cbrt(),
        "exp" => x.exp(),
        "exp10" => 10f64.powf(x),
        "exp2" => 2f64.powf(x),
        "!" => {
            if x < 0.0 && x == x.floor() {
                f64::NAN
            } else {
                gamma(x + 1.0)
            }
        }
        "²" => x * x,
        "³" => x * x * x,
        "⁻¹" => 1.0 / x,
        "%" => x / 100.0,
        _ => f64::NAN,
    };
    if r.is_finite() && r.abs() < 1e-15 {
        0.0
    } else {
        r
    }
}

/// Nomes de função aceites por `Fn` (sem os pós-fixos, que são `T_POST`).
pub const FUNCOES: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh",
    "atanh", "ln", "log10", "log2", "sqrt", "cbrt", "exp", "exp10", "exp2",
];

/// `YRoot(x, y)` do C++: raiz de índice `y`, com o caso especial de
/// radicando negativo e índice ímpar.
pub fn y_root(x: f64, y: f64) -> f64 {
    if x < 0.0 && y.abs() % 2.0 == 1.0 {
        -(-x).powf(1.0 / y)
    } else {
        x.powf(1.0 / y)
    }
}

/// `Bin(op, a, b)` do C++. `op` é `"+"`, `"−"`, `"×"`, `"÷"`, `"^"`,
/// `"√"` (y-root: `YRoot(a, b)`) ou `"log"` (`log(a)/log(b)`).
/// Divisão por zero devolve `NaN`, como no C++.
pub fn apply_bin(op: &str, a: f64, b: f64) -> f64 {
    match op {
        "+" => a + b,
        "−" => a - b,
        "×" => a * b,
        "÷" => {
            if b == 0.0 {
                f64::NAN
            } else {
                a / b
            }
        }
        "^" => a.powf(b),
        "√" => y_root(a, b),
        "log" => a.ln() / b.ln(),
        _ => f64::NAN,
    }
}

// ---------------------------------------------------------------------------
// Tokenizer (entrada nova do lado Rust; ver o cabeçalho do módulo).
// ---------------------------------------------------------------------------

fn ultimo_e_operando(toks: &[Token]) -> bool {
    matches!(
        toks.last().map(|t| t.kind),
        Some(TokenKind::Num | TokenKind::Val | TokenKind::Const | TokenKind::Rp | TokenKind::Post)
    )
}

fn contexto_unario(toks: &[Token]) -> bool {
    match toks.last().map(|t| t.kind) {
        None => true,
        Some(TokenKind::Op | TokenKind::Neg | TokenKind::Lp | TokenKind::Pow | TokenKind::YRoot | TokenKind::LogY | TokenKind::Func) => true,
        _ => false,
    }
}

/// Converte uma expressão em texto em tokens (`T_NUM`/`T_OP`/…).
/// Separadores de locale: o carácter de milhares é ignorado (como em
/// `Paste`), o decimal vira `.` interno.
pub fn tokenize(input: &str, sep: &Separadores) -> Result<Vec<Token>, CalcError> {
    let chars: Vec<char> = input.chars().collect();
    let mut toks: Vec<Token> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // Número: dígitos, separador decimal, expoente `e±ddd`.
        if c.is_ascii_digit() || (c == sep.decimal && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) {
            let mut s = String::new();
            if c == sep.decimal {
                s.push_str("0.");
                i += 1;
            }
            let mut viu_ponto = c == sep.decimal;
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() {
                    s.push(d);
                    i += 1;
                } else if d == sep.decimal && !viu_ponto {
                    s.push('.');
                    viu_ponto = true;
                    i += 1;
                } else if d == sep.grupo {
                    i += 1; // milhares ignorado, como em Paste
                } else {
                    break;
                }
            }
            // Expoente: `e` seguido de dígitos ou de sinal+dígitos.
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    s.push('e');
                    i += 1;
                    if i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
                        s.push(chars[i]);
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        s.push(chars[i]);
                        i += 1;
                    }
                }
            }
            toks.push(Token::num(&s));
            continue;
        }
        // Separador de milhares isolado: ignorado (Paste).
        if c == sep.grupo {
            i += 1;
            continue;
        }
        // Separador decimal isolado (ex. `,5`): número `0.5`.
        if c == sep.decimal {
            toks.push(Token::num("0."));
            i += 1;
            continue;
        }
        match c {
            '(' => {
                toks.push(Token::new(TokenKind::Lp, "("));
                i += 1;
            }
            ')' => {
                toks.push(Token::new(TokenKind::Rp, ")"));
                i += 1;
            }
            '+' | '*' | '/' | 'x' | 'X' | '×' | '÷' => {
                // `0` antes do operador só no início ou logo após `(` /
                // função (operando em falta no início da expressão, como
                // StdPress com a expressão vazia). Após um operador binário
                // NÃO se insere `0`: `2++3` fica com dois T_OP seguidos e
                // o Parser do C++ marca erro de sintaxe (Primary em T_OP).
                let falta_operando = match toks.last().map(|t| t.kind) {
                    None | Some(TokenKind::Lp | TokenKind::Func) => true,
                    _ => false,
                };
                if falta_operando {
                    toks.push(Token::num("0"));
                }
                let op = match c {
                    '+' => "+",
                    '*' | 'x' | 'X' | '×' => "×",
                    _ => "÷",
                };
                toks.push(Token::op(op));
                i += 1;
            }
            '-' | '−' => {
                if contexto_unario(&toks) {
                    toks.push(Token::new(TokenKind::Neg, ""));
                } else {
                    toks.push(Token::op("−"));
                }
                i += 1;
            }
            '^' => {
                toks.push(Token::new(TokenKind::Pow, ""));
                i += 1;
            }
            '%' => {
                toks.push(Token::new(TokenKind::Post, "%"));
                i += 1;
            }
            '!' => {
                toks.push(Token::new(TokenKind::Post, "!"));
                i += 1;
            }
            '²' => {
                toks.push(Token::new(TokenKind::Post, "²"));
                i += 1;
            }
            '³' => {
                toks.push(Token::new(TokenKind::Post, "³"));
                i += 1;
            }
            '⁻' => {
                // `⁻¹` (U+207B U+00B9).
                if i + 1 < chars.len() && chars[i + 1] == '¹' {
                    toks.push(Token::new(TokenKind::Post, "⁻¹"));
                    i += 2;
                } else {
                    return Err(CalcError::Syntax(format!("carácter inesperado '{c}'")));
                }
            }
            '√' => {
                if ultimo_e_operando(&toks) {
                    toks.push(Token::new(TokenKind::YRoot, ""));
                } else {
                    toks.push(Token::func("sqrt"));
                }
                i += 1;
            }
            'π' => {
                toks.push(Token::new(TokenKind::Const, "π"));
                i += 1;
            }
            _ if c.is_ascii_alphabetic() => {
                let mut j = i;
                let mut nome = String::new();
                while j < chars.len() && chars[j].is_ascii_alphabetic() {
                    nome.push(chars[j]);
                    j += 1;
                }
                // Só log10/log2/exp10/exp2 têm dígitos no nome; `sin30`
                // é `sin` seguido do número 30.
                if (nome == "log" || nome == "exp") && j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        nome.push(chars[j]);
                        j += 1;
                    }
                }
                let minusculo = nome.to_ascii_lowercase();
                match minusculo.as_str() {
                    "pi" => toks.push(Token::new(TokenKind::Const, "π")),
                    "e" => toks.push(Token::new(TokenKind::Const, "e")),
                    _ if FUNCOES.contains(&minusculo.as_str()) => {
                        toks.push(Token::func(&minusculo))
                    }
                    _ => return Err(CalcError::UnknownFunction(nome)),
                }
                i = j;
            }
            _ => return Err(CalcError::Syntax(format!("carácter inesperado '{c}'"))),
        }
    }
    Ok(toks)
}

// ---------------------------------------------------------------------------
// Parser / Eval
// ---------------------------------------------------------------------------

/// Resultado fiel de `Eval`: `ok` é o `bool` do C++, `value` é o `out`
/// (possivelmente `NaN`/infinito) e `error` é a causa registada, se alguma.
#[derive(Clone, Debug)]
pub struct EvalOutcome {
    pub ok: bool,
    pub value: f64,
    pub error: Option<CalcError>,
}

struct V {
    v: f64,
    pct: bool,
}

/// `struct Parser` do C++.
pub struct Parser<'a> {
    t: &'a [Token],
    i: usize,
    err: bool,
    first_error: Option<CalcError>,
    rad: bool,
}

impl<'a> Parser<'a> {
    pub fn new(toks: &'a [Token], rad: bool) -> Self {
        Parser { t: toks, i: 0, err: false, first_error: None, rad }
    }

    fn at(&self, k: TokenKind) -> bool {
        self.i < self.t.len() && self.t[self.i].kind == k
    }

    fn at_op(&self, a: &str, b: &str) -> bool {
        self.at(TokenKind::Op) && (self.t[self.i].text == a || self.t[self.i].text == b)
    }

    fn starts_primary(&self) -> bool {
        if self.i >= self.t.len() {
            return false;
        }
        matches!(
            self.t[self.i].kind,
            TokenKind::Num | TokenKind::Val | TokenKind::Const | TokenKind::Lp | TokenKind::Func | TokenKind::Neg
        )
    }

    fn note(&mut self, v: f64, nome: &str) {
        if self.first_error.is_none() {
            if v.is_nan() {
                self.first_error = Some(CalcError::Domain(nome.to_string()));
            } else if v.is_infinite() {
                self.first_error = Some(CalcError::Overflow);
            }
        }
    }

    fn func(&mut self, f: &str, x: f64) -> f64 {
        let r = apply_fn(f, x, self.rad);
        self.note(r, f);
        r
    }

    fn expr(&mut self) -> V {
        let mut a = self.term();
        while self.at_op("+", "−") {
            let plus = self.t[self.i].text == "+";
            self.i += 1;
            let b = self.term();
            let bv = if b.pct { a.v * b.v } else { b.v };
            a = V { v: if plus { a.v + bv } else { a.v - bv }, pct: false };
        }
        a
    }

    fn term(&mut self) -> V {
        let mut a = self.unary();
        loop {
            if self.at_op("×", "÷") {
                let mul = self.t[self.i].text == "×";
                self.i += 1;
                let b = self.unary();
                if !mul && b.v == 0.0 {
                    if self.first_error.is_none() {
                        self.first_error = Some(CalcError::DivByZero);
                    }
                    a = V { v: f64::NAN, pct: false };
                } else {
                    a = V { v: if mul { a.v * b.v } else { a.v / b.v }, pct: false };
                }
            } else if self.starts_primary() {
                let b = self.unary();
                a = V { v: a.v * b.v, pct: false };
            } else {
                break;
            }
        }
        a
    }

    fn unary(&mut self) -> V {
        if self.at(TokenKind::Neg) {
            self.i += 1;
            let a = self.unary();
            return V { v: -a.v, pct: a.pct };
        }
        self.power()
    }

    fn power(&mut self) -> V {
        let mut a = self.postfix();
        if self.at(TokenKind::Pow) || self.at(TokenKind::YRoot) || self.at(TokenKind::LogY) {
            let k = self.t[self.i].kind;
            self.i += 1;
            let b = self.unary();
            let r = match k {
                TokenKind::Pow => a.v.powf(b.v),
                TokenKind::YRoot => y_root(a.v, b.v),
                _ => a.v.ln() / b.v.ln(),
            };
            self.note(r, "pow");
            a = V { v: r, pct: false };
        }
        a
    }

    fn postfix(&mut self) -> V {
        let mut a = self.primary();
        while self.at(TokenKind::Post) {
            let s = self.t[self.i].text.clone();
            self.i += 1;
            a.v = self.func(&s, a.v);
            a.pct = s == "%";
        }
        a
    }

    fn primary(&mut self) -> V {
        if self.i >= self.t.len() {
            self.err = true;
            return V { v: 0.0, pct: false };
        }
        let k = self.t[self.i].clone();
        match k.kind {
            TokenKind::Num => {
                self.i += 1;
                V { v: parse_num_token(&k.text), pct: false }
            }
            TokenKind::Val => {
                self.i += 1;
                V { v: k.value, pct: false }
            }
            TokenKind::Const => {
                self.i += 1;
                V { v: if k.text == "π" { PI } else { E }, pct: false }
            }
            TokenKind::Lp => {
                self.i += 1;
                let a = self.expr();
                if self.at(TokenKind::Rp) {
                    self.i += 1;
                }
                V { v: a.v, pct: false }
            }
            TokenKind::Func => {
                let f = k.text.clone();
                self.i += 1;
                let a = self.primary();
                V { v: self.func(&f, a.v), pct: false }
            }
            _ => {
                self.err = true;
                self.i += 1;
                V { v: 0.0, pct: false }
            }
        }
    }
}

/// `Eval(t, out)` do C++, incluindo o corte de tokens finais
/// (operador, `T_NEG`, potência, função ou `(` pendentes, e número `"-"`).
pub fn eval_tokens_raw(toks: &[Token], rad: bool) -> EvalOutcome {
    let mut t: Vec<Token> = toks.to_vec();
    loop {
        if t.is_empty() {
            return EvalOutcome { ok: false, value: 0.0, error: Some(CalcError::Empty) };
        }
        let k = t.last().unwrap().kind;
        if matches!(
            k,
            TokenKind::Op | TokenKind::Neg | TokenKind::Pow | TokenKind::YRoot | TokenKind::LogY | TokenKind::Func
        ) {
            t.pop();
            continue;
        }
        if k == TokenKind::Lp {
            t.pop();
            continue;
        }
        if k == TokenKind::Num && (t.last().unwrap().text == "-" || t.last().unwrap().text.is_empty()) {
            t.pop();
            continue;
        }
        break;
    }
    let mut p = Parser::new(&t, rad);
    let v = p.expr();
    while p.i < t.len() && t[p.i].kind == TokenKind::Rp {
        p.i += 1;
    }
    if p.err || p.i < t.len() {
        return EvalOutcome { ok: false, value: 0.0, error: Some(CalcError::Syntax("tokens por consumir".to_string())) };
    }
    EvalOutcome { ok: true, value: v.v, error: p.first_error }
}

/// `Eval` como `Result`: erro de sintaxe, ou o primeiro erro de domínio/
/// divisão por zero / overflow registado durante a avaliação.
pub fn eval_tokens(toks: &[Token], rad: bool) -> Result<f64, CalcError> {
    let out = eval_tokens_raw(toks, rad);
    if !out.ok {
        return Err(out.error.unwrap_or(CalcError::Syntax("expressão inválida".to_string())));
    }
    if let Some(e) = out.error {
        return Err(e);
    }
    if !out.value.is_finite() {
        return Err(CalcError::NotFinite);
    }
    Ok(out.value)
}

/// Avalia uma expressão em texto, em graus (`g_rad = false`, o padrão).
pub fn eval_str(expr: &str) -> Result<f64, CalcError> {
    eval_str_rad(expr, false)
}

/// Avalia uma expressão em texto; `rad = true` usa radianos (`g_rad`).
pub fn eval_str_rad(expr: &str, rad: bool) -> Result<f64, CalcError> {
    let toks = tokenize(expr, &Separadores::default())?;
    eval_tokens(&toks, rad)
}

/// `HasOperation(t)` do C++: há algum token além de número/valor/negação.
pub fn has_operation(toks: &[Token]) -> bool {
    if toks.len() < 2 {
        return false;
    }
    toks.iter().any(|k| !matches!(k.kind, TokenKind::Num | TokenKind::Val | TokenKind::Neg))
}

/// Representação simples dos tokens para o visor / cópia
/// (equivalente textual de `RenderToks`/`PlainOf`, sem formatação DirectWrite).
pub fn render_tokens_plain(toks: &[Token]) -> String {
    let mut out = String::new();
    for k in toks {
        match k.kind {
            TokenKind::Num => out.push_str(&k.text),
            TokenKind::Val => out.push_str(&crate::formatacao::format_num(k.value, 12, false, &Separadores::default())),
            TokenKind::Const => out.push_str(&k.text),
            TokenKind::Op => out.push_str(&k.text),
            TokenKind::Neg => out.push('−'),
            TokenKind::Lp => out.push('('),
            TokenKind::Rp => out.push(')'),
            TokenKind::Func => out.push_str(&k.text),
            TokenKind::Post => out.push_str(&k.text),
            TokenKind::Pow => out.push('^'),
            TokenKind::YRoot => out.push_str("ʸ√"),
            TokenKind::LogY => out.push_str("log_y"),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Serialização de tokens — `SerializeToks`/`ParseToks` do C++.
// Formato: `%d\x1F%d\x1F<valor>\x1F<texto>\x1E` por token. O C++ usa `%.17g`
// para o valor; aqui usa-se a forma mais curta que faz round-trip exacto
// em `f64` (o valor lido de volta é idêntico; só a grafia difere).
// ---------------------------------------------------------------------------

pub fn serialize_tokens(toks: &[Token]) -> String {
    let mut o = String::new();
    for k in toks {
        o.push_str(&format!("{}\x1F{}\x1F{}\x1F", k.kind as i32, if k.hidden { 1 } else { 0 }, k.value));
        o.push_str(&k.text);
        o.push('\x1E');
    }
    o
}

pub fn parse_tokens(s: &str) -> Vec<Token> {
    let mut t = Vec::new();
    for part in s.split('\x1E') {
        if part.is_empty() {
            continue;
        }
        let mut f = part.splitn(4, '\x1F');
        let kind_s = f.next().unwrap_or("");
        let hidden_s = f.next().unwrap_or("");
        let val_s = f.next().unwrap_or("");
        let text = f.next().unwrap_or("");
        let kind_n: i32 = kind_s.parse().unwrap_or(-1);
        let kind = match kind_n {
            0 => TokenKind::Num,
            1 => TokenKind::Val,
            2 => TokenKind::Const,
            3 => TokenKind::Op,
            4 => TokenKind::Neg,
            5 => TokenKind::Lp,
            6 => TokenKind::Rp,
            7 => TokenKind::Func,
            8 => TokenKind::Post,
            9 => TokenKind::Pow,
            10 => TokenKind::YRoot,
            11 => TokenKind::LogY,
            _ => continue,
        };
        t.push(Token {
            kind,
            text: text.to_string(),
            value: val_s.parse().unwrap_or(0.0),
            hidden: hidden_s == "1",
        });
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aprox(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn precedencia_e_parenteses() {
        aprox(eval_str("2+3*4").unwrap(), 14.0);
        aprox(eval_str("(2+3)*4").unwrap(), 20.0);
        aprox(eval_str("10-2-3").unwrap(), 5.0);
        aprox(eval_str("2*3+4*5").unwrap(), 26.0);
        aprox(eval_str("100/10/2").unwrap(), 5.0);
    }

    #[test]
    fn menos_unario_e_potencia() {
        aprox(eval_str("-3+5").unwrap(), 2.0);
        aprox(eval_str("2*-3").unwrap(), -6.0);
        aprox(eval_str("--5").unwrap(), 5.0);
        // Como no C++: Unary() nega o resultado de Power(), por isso
        // −2^2 = −(2^2) = −4 (e não (−2)^2).
        aprox(eval_str("-2^2").unwrap(), -4.0);
        aprox(eval_str("2^-2").unwrap(), 0.25);
        // Potência associativa à direita.
        aprox(eval_str("2^3^2").unwrap(), 512.0);
    }

    #[test]
    fn divisao_por_zero() {
        assert_eq!(eval_str("1/0"), Err(CalcError::DivByZero));
        assert_eq!(eval_str("0/0"), Err(CalcError::DivByZero));
        // Fiel ao C++: Eval devolve ok=true com NaN.
        let raw = eval_tokens_raw(&tokenize("1/0", &Separadores::default()).unwrap(), false);
        assert!(raw.ok && raw.value.is_nan());
    }

    #[test]
    fn funcoes_trigonometricas_graus() {
        aprox(eval_str("sin(30)").unwrap(), 0.5);
        aprox(eval_str("cos(60)").unwrap(), 0.5);
        aprox(eval_str("tan(45)").unwrap(), 1.0);
        aprox(eval_str("asin(1)").unwrap(), 90.0);
        aprox(eval_str("acos(0)").unwrap(), 90.0);
        aprox(eval_str("atan(1)").unwrap(), 45.0);
        aprox(eval_str("sin(90)").unwrap(), 1.0);
        // Em radianos.
        aprox(eval_str_rad("sin(1.5707963267948966)", true).unwrap(), 1.0);
        aprox(eval_str_rad("cos(0)", true).unwrap(), 1.0);
    }

    #[test]
    fn funcoes_hiperbolicas_e_inversas() {
        aprox(eval_str("sinh(0)").unwrap(), 0.0);
        aprox(eval_str("cosh(0)").unwrap(), 1.0);
        aprox(eval_str("tanh(0)").unwrap(), 0.0);
        aprox(eval_str("asinh(0)").unwrap(), 0.0);
        aprox(eval_str("acosh(1)").unwrap(), 0.0);
        aprox(eval_str("atanh(0)").unwrap(), 0.0);
        aprox(eval_str("sinh(1)").unwrap(), 1.1752011936438014);
    }

    #[test]
    fn logaritmos_e_exponenciais() {
        aprox(eval_str("ln(e)").unwrap(), 1.0);
        aprox(eval_str("log10(100)").unwrap(), 2.0);
        aprox(eval_str("log2(8)").unwrap(), 3.0);
        aprox(eval_str("exp(0)").unwrap(), 1.0);
        aprox(eval_str("exp10(2)").unwrap(), 100.0);
        aprox(eval_str("exp2(3)").unwrap(), 8.0);
        aprox(eval_str("exp(1)").unwrap(), E);
    }

    #[test]
    fn raizes_e_factorial() {
        aprox(eval_str("sqrt(16)").unwrap(), 4.0);
        aprox(eval_str("cbrt(-8)").unwrap(), -2.0);
        aprox(eval_str("cbrt(27)").unwrap(), 3.0);
        aprox(eval_str("5!").unwrap(), 120.0);
        aprox(eval_str("0!").unwrap(), 1.0);
        aprox(eval_str("0.5!").unwrap(), 0.886226925452758);
        aprox(eval_str("3!+1").unwrap(), 7.0);
    }

    #[test]
    fn posfixos_quadrado_cubo_inverso() {
        aprox(eval_str("3²").unwrap(), 9.0);
        aprox(eval_str("2³").unwrap(), 8.0);
        aprox(eval_str("4⁻¹").unwrap(), 0.25);
        aprox(eval_str("4^-1").unwrap(), 0.25);
    }

    #[test]
    fn percentagem() {
        aprox(eval_str("50%").unwrap(), 0.5);
        aprox(eval_str("200+10%").unwrap(), 220.0);
        aprox(eval_str("200-10%").unwrap(), 180.0);
        aprox(eval_str("50%*2").unwrap(), 1.0);
    }

    #[test]
    fn constantes() {
        aprox(eval_str("pi").unwrap(), PI);
        aprox(eval_str("π").unwrap(), PI);
        aprox(eval_str("e").unwrap(), E);
        aprox(eval_str("2pi").unwrap(), 2.0 * PI);
        aprox(eval_str("e^2").unwrap(), E * E);
    }

    #[test]
    fn funcoes_aninhadas_e_multiplicacao_implicita() {
        aprox(eval_str("sqrt(sqrt(16))").unwrap(), 2.0);
        aprox(eval_str("sin(30)+cos(60)").unwrap(), 1.0);
        aprox(eval_str("ln(exp(2))").unwrap(), 2.0);
        aprox(eval_str("2(3+1)").unwrap(), 8.0);
        aprox(eval_str("3sin(30)").unwrap(), 1.5);
        aprox(eval_str("sin30").unwrap(), 0.5); // função sem parênteses
        aprox(eval_str("2pi").unwrap(), 2.0 * PI);
    }

    #[test]
    fn raiz_indice_e_log_base() {
        // `8 √ 3` = raiz cúbica de 8 (YRoot binário).
        aprox(eval_str("8√3").unwrap(), 2.0);
        aprox(eval_str("27√3").unwrap(), 3.0);
        // log_y binário via tokens: log_10(100) = 2.
        let toks = vec![Token::num("100"), Token::new(TokenKind::LogY, ""), Token::num("10")];
        aprox(eval_tokens(&toks, false).unwrap(), 2.0);
    }

    #[test]
    fn erros_de_sintaxe_e_dominio() {
        assert!(matches!(eval_str("2++3"), Err(CalcError::Syntax(_))));
        assert!(matches!(eval_str("abc"), Err(CalcError::UnknownFunction(_))));
        assert!(matches!(eval_str("sin"), Err(CalcError::Empty)));
        assert!(matches!(eval_str(""), Err(CalcError::Empty)));
        assert!(matches!(eval_str("sqrt(-1)"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("log10(0)"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("ln(-5)"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("asin(2)"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("tan(90)"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("(-1)!"), Err(CalcError::Domain(_))));
        assert!(matches!(eval_str("10^400"), Err(CalcError::Overflow)));
    }

    #[test]
    fn parentese_em_falta_e_operador_final_sao_tolerados() {
        // Como no Eval do C++: `(` sem fecho e operador final são cortados
        // — o corte só remove o operador final, `2+3*` fica `2+3` = 5.
        aprox(eval_str("(2+3").unwrap(), 5.0);
        aprox(eval_str("2+").unwrap(), 2.0);
        aprox(eval_str("2+3*").unwrap(), 5.0);
    }

    #[test]
    fn numeros_com_expoente_e_separadores() {
        aprox(eval_str("1e3+2").unwrap(), 1002.0);
        aprox(eval_str("1.5e-3*1000").unwrap(), 1.5);
        aprox(eval_str("1,000+1").unwrap(), 1001.0); // ',' = milhares em en-US
        aprox(eval_str(".5*2").unwrap(), 1.0);
    }

    #[test]
    fn serialize_parse_tokens_roundtrip() {
        let toks = tokenize("2+3*sin(30)", &Separadores::default()).unwrap();
        let s = serialize_tokens(&toks);
        let back = parse_tokens(&s);
        assert_eq!(back.len(), toks.len());
        assert_eq!(back[0], toks[0]);
        aprox(eval_tokens(&back, false).unwrap(), 3.5);
    }
}
