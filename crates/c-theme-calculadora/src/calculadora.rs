//! Máquina de estados da calculadora — port de `StdPress`, `StdEquals`,
//! `RpnPress` (delegado a `rpn`), `ProgPress` (delegado a `programador`),
//! `Press`, `CharKey`, `Paste`, `CurrentValue`, `ClearIsC`, `FuncName`,
//! `SetMode`, `SaveSettings`/`LoadSettings` e `UseHistory` de
//! `src/calculadora/main.cpp`.
//!
//! Isto é lógica pura (sem janelas): a UI (`ui.rs`) apenas traduz
//! cliques/teclas em `KeyId` e chama `press`.

use crate::conversions::{converter_por_indices, CATEGORIAS};
use crate::engine::{
    apply_bin, eval_tokens, eval_tokens_raw, has_operation, Token, TokenKind, E, PI,
};
use crate::formatacao::{plain_num, Separadores};
use crate::historico::Historico;
use crate::programador::{ProgOp, ProgUnario, Programador};
use crate::rpn::Rpn;

/// `enum Mode` do C++.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Modo {
    #[default]
    Basica,
    Cientifica,
    Programador,
}

/// `enum KeyId` do C++ (os dígitos 0–15 são `KeyId::Digito(n)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyId {
    Digito(u8),
    Ponto,
    Somar,
    Subtrair,
    Multiplicar,
    Dividir,
    Igual,
    Limpar,
    Apagar,
    Percentagem,
    Negar,
    AbreParenteses,
    FechaParenteses,
    MemLimpar,
    MemSomar,
    MemSubtrair,
    MemLer,
    Segunda,
    Quadrado,
    Cubo,
    Potencia,
    Exp,
    DezX,
    Inverso,
    RaizQuadrada,
    RaizCubica,
    RaizY,
    Ln,
    Log10,
    Factorial,
    Seno,
    Cosseno,
    Tangente,
    ConstE,
    Ee,
    Aleatorio,
    SenoH,
    CossenoH,
    TangenteH,
    Pi,
    Rad,
    And,
    Or,
    Xor,
    Nor,
    Shl,
    Shr,
    XShlY,
    XShrY,
    Rol,
    Ror,
    Dois,
    Um,
    ZeroZero,
    Ff,
    BFlip,
    WFlip,
}

impl KeyId {
    /// Número do `KeyId` no C++ (`K_0 = 0` … `K_WFLIP = 71`).
    pub fn id(self) -> i32 {
        match self {
            KeyId::Digito(n) => n as i32,
            KeyId::Ponto => 16,
            KeyId::Somar => 17,
            KeyId::Subtrair => 18,
            KeyId::Multiplicar => 19,
            KeyId::Dividir => 20,
            KeyId::Igual => 21,
            KeyId::Limpar => 22,
            KeyId::Apagar => 23,
            KeyId::Percentagem => 24,
            KeyId::Negar => 25,
            KeyId::AbreParenteses => 26,
            KeyId::FechaParenteses => 27,
            KeyId::MemLimpar => 28,
            KeyId::MemSomar => 29,
            KeyId::MemSubtrair => 30,
            KeyId::MemLer => 31,
            KeyId::Segunda => 32,
            KeyId::Quadrado => 33,
            KeyId::Cubo => 34,
            KeyId::Potencia => 35,
            KeyId::Exp => 36,
            KeyId::DezX => 37,
            KeyId::Inverso => 38,
            KeyId::RaizQuadrada => 39,
            KeyId::RaizCubica => 40,
            KeyId::RaizY => 41,
            KeyId::Ln => 42,
            KeyId::Log10 => 43,
            KeyId::Factorial => 44,
            KeyId::Seno => 45,
            KeyId::Cosseno => 46,
            KeyId::Tangente => 47,
            KeyId::ConstE => 48,
            KeyId::Ee => 49,
            KeyId::Aleatorio => 50,
            KeyId::SenoH => 51,
            KeyId::CossenoH => 52,
            KeyId::TangenteH => 53,
            KeyId::Pi => 54,
            KeyId::Rad => 55,
            KeyId::And => 56,
            KeyId::Or => 57,
            KeyId::Xor => 58,
            KeyId::Nor => 59,
            KeyId::Shl => 60,
            KeyId::Shr => 61,
            KeyId::XShlY => 62,
            KeyId::XShrY => 63,
            KeyId::Rol => 64,
            KeyId::Ror => 65,
            KeyId::Dois => 66,
            KeyId::Um => 67,
            KeyId::ZeroZero => 68,
            KeyId::Ff => 69,
            KeyId::BFlip => 70,
            KeyId::WFlip => 71,
        }
    }

    pub fn from_id(id: i32) -> Option<KeyId> {
        Some(match id {
            0..=15 => KeyId::Digito(id as u8),
            16 => KeyId::Ponto,
            17 => KeyId::Somar,
            18 => KeyId::Subtrair,
            19 => KeyId::Multiplicar,
            20 => KeyId::Dividir,
            21 => KeyId::Igual,
            22 => KeyId::Limpar,
            23 => KeyId::Apagar,
            24 => KeyId::Percentagem,
            25 => KeyId::Negar,
            26 => KeyId::AbreParenteses,
            27 => KeyId::FechaParenteses,
            28 => KeyId::MemLimpar,
            29 => KeyId::MemSomar,
            30 => KeyId::MemSubtrair,
            31 => KeyId::MemLer,
            32 => KeyId::Segunda,
            33 => KeyId::Quadrado,
            34 => KeyId::Cubo,
            35 => KeyId::Potencia,
            36 => KeyId::Exp,
            37 => KeyId::DezX,
            38 => KeyId::Inverso,
            39 => KeyId::RaizQuadrada,
            40 => KeyId::RaizCubica,
            41 => KeyId::RaizY,
            42 => KeyId::Ln,
            43 => KeyId::Log10,
            44 => KeyId::Factorial,
            45 => KeyId::Seno,
            46 => KeyId::Cosseno,
            47 => KeyId::Tangente,
            48 => KeyId::ConstE,
            49 => KeyId::Ee,
            50 => KeyId::Aleatorio,
            51 => KeyId::SenoH,
            52 => KeyId::CossenoH,
            53 => KeyId::TangenteH,
            54 => KeyId::Pi,
            55 => KeyId::Rad,
            56 => KeyId::And,
            57 => KeyId::Or,
            58 => KeyId::Xor,
            59 => KeyId::Nor,
            60 => KeyId::Shl,
            61 => KeyId::Shr,
            62 => KeyId::XShlY,
            63 => KeyId::XShrY,
            64 => KeyId::Rol,
            65 => KeyId::Ror,
            66 => KeyId::Dois,
            67 => KeyId::Um,
            68 => KeyId::ZeroZero,
            69 => KeyId::Ff,
            70 => KeyId::BFlip,
            71 => KeyId::WFlip,
            _ => return None,
        })
    }
}

/// Configuração persistida (`calculadora.txt`, `SaveSettings`/`LoadSettings`).
/// Chaves: `modo`, `x`, `y`, `larg_cientifica`, `alt_cientifica`, `rpn`,
/// `converter`, `historico`, `radianos`, `base`, `conv_cat`, `conv_de`,
/// `conv_para`. A leitura/escrita do ficheiro é da UI; aqui fica só o
/// formato `chave=valor`.
#[derive(Clone, Debug, PartialEq)]
pub struct Configuracao {
    pub modo: Modo,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub larg_cientifica: i32,
    pub alt_cientifica: i32,
    pub rpn: bool,
    pub converter: bool,
    pub historico: bool,
    pub radianos: bool,
    pub base: u32,
    pub conv_cat: usize,
    pub conv_de: usize,
    pub conv_para: usize,
}

impl Default for Configuracao {
    fn default() -> Self {
        Configuracao {
            modo: Modo::Basica,
            x: None,
            y: None,
            larg_cientifica: 572,
            alt_cientifica: 347,
            rpn: false,
            converter: false,
            historico: false,
            radianos: false,
            base: 10,
            conv_cat: 0,
            conv_de: 1,
            conv_para: 4,
        }
    }
}

impl Configuracao {
    /// Serializa no formato `chave=valor` do C++.
    pub fn to_kv(&self) -> String {
        let modo = match self.modo {
            Modo::Basica => "basica",
            Modo::Cientifica => "cientifica",
            Modo::Programador => "programador",
        };
        format!(
            "modo={modo}\nx={}\ny={}\nlarg_cientifica={}\nalt_cientifica={}\nrpn={}\nconverter={}\nhistorico={}\nradianos={}\nbase={}\nconv_cat={}\nconv_de={}\nconv_para={}\n",
            self.x.map(|v| v.to_string()).unwrap_or_else(|| i32::MIN.to_string()),
            self.y.map(|v| v.to_string()).unwrap_or_else(|| i32::MIN.to_string()),
            self.larg_cientifica,
            self.alt_cientifica,
            self.rpn as i32,
            self.converter as i32,
            self.historico as i32,
            self.radianos as i32,
            self.base,
            self.conv_cat,
            self.conv_de,
            self.conv_para,
        )
    }

    /// Lê o formato `chave=valor` (valores em falta usam os padrões do C++).
    pub fn from_kv(text: &str) -> Self {
        let mut cfg = Configuracao::default();
        let get = |k: &str| -> Option<String> {
            text.lines().find_map(|l| {
                let (kk, vv) = l.split_once('=')?;
                if kk == k {
                    Some(vv.to_string())
                } else {
                    None
                }
            })
        };
        if let Some(m) = get("modo") {
            cfg.modo = match m.as_str() {
                "cientifica" => Modo::Cientifica,
                "programador" => Modo::Programador,
                _ => Modo::Basica,
            };
        }
        let get_i = |k: &str, def: i32| -> i32 {
            get(k).and_then(|v| v.parse().ok()).unwrap_or(def)
        };
        let x = get_i("x", i32::MIN);
        let y = get_i("y", i32::MIN);
        cfg.x = if x == i32::MIN { None } else { Some(x) };
        cfg.y = if y == i32::MIN { None } else { Some(y) };
        cfg.larg_cientifica = get_i("larg_cientifica", 572).max(480);
        cfg.alt_cientifica = get_i("alt_cientifica", 347).max(300);
        cfg.rpn = get_i("rpn", 0) != 0;
        cfg.converter = get_i("converter", 0) != 0;
        cfg.historico = get_i("historico", 0) != 0;
        cfg.radianos = get_i("radianos", 0) != 0;
        cfg.base = match get_i("base", 10) {
            8 | 16 => get_i("base", 10) as u32,
            _ => 10,
        };
        cfg.conv_cat = (get_i("conv_cat", 0) as usize).clamp(0, CATEGORIAS.len() - 1);
        let n = CATEGORIAS[cfg.conv_cat].unidades.len();
        cfg.conv_de = (get_i("conv_de", 1) as usize).clamp(0, n - 1);
        cfg.conv_para = (get_i("conv_para", 4.min(n as i32 - 1)) as usize).clamp(0, n - 1);
        cfg
    }
}

fn tok(kind: TokenKind, text: &str) -> Token {
    Token::new(kind, text)
}

/// Estado completo da calculadora (as variáveis globais `g_*` do C++).
#[derive(Clone, Debug)]
pub struct Calculadora {
    pub modo: Modo,
    pub rpn: bool,
    pub converter: bool,
    pub sidebar: bool,
    pub rad: bool,
    pub second: bool,
    pub toks: Vec<Token>,
    pub done: bool,
    pub done_expr: Vec<Token>,
    pub ans: f64,
    pub rep_op: Option<String>,
    pub rep_val: f64,
    pub rep_ok: bool,
    pub mem: f64,
    pub rpn_state: Rpn,
    pub prog: Programador,
    pub hist: Historico,
    pub conv_cat: usize,
    pub conv_from: usize,
    pub conv_to: usize,
    pub sep: Separadores,
    rng: u64,
}

impl Default for Calculadora {
    fn default() -> Self {
        Calculadora {
            modo: Modo::Basica,
            rpn: false,
            converter: false,
            sidebar: false,
            rad: false,
            second: false,
            toks: Vec::new(),
            done: false,
            done_expr: Vec::new(),
            ans: 0.0,
            rep_op: None,
            rep_val: 0.0,
            rep_ok: false,
            mem: 0.0,
            rpn_state: Rpn::new(),
            prog: Programador::new(),
            hist: Historico::new(),
            conv_cat: 0,
            conv_from: 1,
            conv_to: 4,
            sep: Separadores::default(),
            rng: 0x9E37_79B9_7F4A_7C15,
        }
    }
}

impl Calculadora {
    pub fn new() -> Self {
        Self::default()
    }

    /// Aplica uma `Configuracao` carregada (modo, rpn, radianos, base, conversão).
    pub fn apply_config(&mut self, cfg: &Configuracao) {
        self.modo = cfg.modo;
        self.rpn = cfg.rpn;
        self.converter = cfg.converter;
        self.sidebar = cfg.historico;
        self.rad = cfg.radianos;
        self.prog.base = cfg.base;
        self.conv_cat = cfg.conv_cat;
        self.conv_from = cfg.conv_de;
        self.conv_to = cfg.conv_para;
    }

    pub fn config(&self) -> Configuracao {
        Configuracao {
            modo: self.modo,
            x: None,
            y: None,
            larg_cientifica: 572,
            alt_cientifica: 347,
            rpn: self.rpn,
            converter: self.converter,
            historico: self.sidebar,
            radianos: self.rad,
            base: self.prog.base,
            conv_cat: self.conv_cat,
            conv_de: self.conv_from,
            conv_para: self.conv_to,
        }
    }

    /// Aleatório uniforme em `[0, 1)` (`std::uniform_real_distribution` no C++).
    /// xorshift64* semeado com o tempo — sem dependências externas.
    pub fn rand(&mut self) -> f64 {
        if self.rng == 0 {
            self.rng = 0x9E37_79B9_7F4A_7C15;
        }
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let v = self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D);
        ((v >> 11) as f64) / ((1u64 << 53) as f64)
    }

    // -- helpers de StdPress -------------------------------------------------

    fn ends_operand(&self) -> bool {
        match self.toks.last() {
            None => false,
            Some(t) => match t.kind {
                TokenKind::Num => t.text != "-",
                TokenKind::Val | TokenKind::Const | TokenKind::Rp | TokenKind::Post => true,
                _ => false,
            },
        }
    }

    fn inner_open(&self) -> Option<usize> {
        let mut d = 0i32;
        for i in (0..self.toks.len()).rev() {
            match self.toks[i].kind {
                TokenKind::Rp => d += 1,
                TokenKind::Lp => {
                    if d == 0 {
                        return Some(i);
                    }
                    d -= 1;
                }
                _ => {}
            }
        }
        None
    }

    fn close_hidden(&mut self) {
        if let Some(i) = self.inner_open() {
            if self.toks[i].hidden && self.ends_operand() {
                self.toks.push(tok(TokenKind::Rp, ")").hidden(true));
            }
        }
    }

    fn operand_start(&self, end: usize) -> usize {
        let mut i = end;
        while i > 0 && self.toks[i - 1].kind == TokenKind::Post {
            i -= 1;
        }
        if i == 0 {
            return 0;
        }
        i -= 1;
        if self.toks[i].kind == TokenKind::Rp {
            let mut d = 0i32;
            loop {
                match self.toks[i].kind {
                    TokenKind::Rp => d += 1,
                    TokenKind::Lp => {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                if i == 0 {
                    break;
                }
                i -= 1;
            }
            if i > 0 && self.toks[i - 1].kind == TokenKind::Func {
                i -= 1;
            }
        }
        if i > 0 && matches!(self.toks[i - 1].kind, TokenKind::Pow | TokenKind::YRoot | TokenKind::LogY) {
            return self.operand_start(i - 1);
        }
        i
    }

    fn wrap(&mut self, mut before: Vec<Token>, hidden: bool) {
        let s = self.operand_start(self.toks.len());
        before.push(tok(TokenKind::Lp, "(").hidden(hidden));
        self.toks.splice(s..s, before);
        self.toks.push(tok(TokenKind::Rp, ")").hidden(hidden));
    }

    fn from_ans(&mut self) {
        if !self.done {
            return;
        }
        self.toks.clear();
        if self.ans.is_finite() {
            self.toks.push(Token::val(self.ans));
        }
        self.done = false;
    }

    fn fresh(&mut self) {
        if self.done {
            self.toks.clear();
            self.done = false;
        }
    }

    /// `ClearIsC()` do C++.
    pub fn clear_is_c(&self) -> bool {
        if self.modo == Modo::Programador {
            return self.prog.entering && self.prog.entry != 0;
        }
        if self.rpn {
            return self.rpn_state.entering;
        }
        !self.done && !self.toks.is_empty()
    }

    /// `FuncName(id)` do C++ (com `2nd`).
    pub fn func_name(&self, id: KeyId) -> &'static str {
        let s = self.second;
        match id {
            KeyId::Seno => {
                if s {
                    "asin"
                } else {
                    "sin"
                }
            }
            KeyId::Cosseno => {
                if s {
                    "acos"
                } else {
                    "cos"
                }
            }
            KeyId::Tangente => {
                if s {
                    "atan"
                } else {
                    "tan"
                }
            }
            KeyId::SenoH => {
                if s {
                    "asinh"
                } else {
                    "sinh"
                }
            }
            KeyId::CossenoH => {
                if s {
                    "acosh"
                } else {
                    "cosh"
                }
            }
            KeyId::TangenteH => {
                if s {
                    "atanh"
                } else {
                    "tanh"
                }
            }
            KeyId::Ln => "ln",
            KeyId::Log10 => {
                if s {
                    "log2"
                } else {
                    "log10"
                }
            }
            KeyId::RaizQuadrada => "sqrt",
            KeyId::RaizCubica => "cbrt",
            _ => "",
        }
    }

    /// `CurrentValue()` do C++.
    pub fn current_value(&self) -> f64 {
        if self.modo == Modo::Programador {
            return (self.prog.cur() as i64) as f64;
        }
        if self.rpn {
            return self.rpn_state.current_value();
        }
        if self.done {
            return self.ans;
        }
        if !self.toks.is_empty() {
            if let Ok(v) = eval_tokens(&self.toks, self.rad) {
                return v;
            }
        }
        0.0
    }

    /// `ConvertValue(CurrentValue())` do C++.
    pub fn convert_value(&self, v: f64) -> f64 {
        converter_por_indices(v, self.conv_cat, self.conv_from, self.conv_to).unwrap_or(f64::NAN)
    }

    // -- StdEquals -----------------------------------------------------------

    fn inner_open_in(t: &[Token]) -> Option<usize> {
        let mut d = 0i32;
        for i in (0..t.len()).rev() {
            match t[i].kind {
                TokenKind::Rp => d += 1,
                TokenKind::Lp => {
                    if d == 0 {
                        return Some(i);
                    }
                    d -= 1;
                }
                _ => {}
            }
        }
        None
    }

    /// `StdEquals()` do C++, incluindo a repetição do último `=` .
    pub fn std_equals(&mut self) {
        if self.done {
            if !self.rep_ok || !self.ans.is_finite() {
                return;
            }
            let op = self.rep_op.clone().unwrap_or_default();
            let e = vec![Token::val(self.ans), tok(TokenKind::Op, &op), Token::val(self.rep_val)];
            self.ans = apply_bin(&op, self.ans, self.rep_val);
            self.done_expr = e.clone();
            self.hist.push(e, self.ans);
            return;
        }
        if self.toks.is_empty() {
            return;
        }
        let out = eval_tokens_raw(&self.toks, self.rad);
        self.rep_ok = false;
        let mut d = 0i32;
        for i in (0..self.toks.len()).rev() {
            match self.toks[i].kind {
                TokenKind::Rp => d += 1,
                TokenKind::Lp => d -= 1,
                TokenKind::Op if d == 0 && i > 0 => {
                    let rest = &self.toks[i + 1..];
                    if let Ok(rv) = eval_tokens(rest, self.rad) {
                        self.rep_ok = true;
                        self.rep_op = Some(self.toks[i].text.clone());
                        self.rep_val = rv;
                    }
                    break;
                }
                _ => {}
            }
        }
        let mut e: Vec<Token> = self.toks.clone();
        while matches!(e.last().map(|t| t.kind), Some(TokenKind::Op | TokenKind::Neg)) {
            e.pop();
        }
        while let Some(i) = Self::inner_open_in(&e) {
            let hidden = e[i].hidden;
            e.push(tok(TokenKind::Rp, ")").hidden(hidden));
        }
        self.done_expr = e.clone();
        self.ans = if out.ok { out.value } else { f64::NAN };
        self.done = true;
        self.toks.clear();
        self.hist.push(e, self.ans);
    }

    // -- StdPress ------------------------------------------------------------

    fn std_press(&mut self, id: KeyId) {
        if let KeyId::Digito(n) = id {
            if n > 9 {
                return;
            }
            self.fresh();
            let d = (b'0' + n) as char;
            if let Some(last) = self.toks.last_mut() {
                if last.kind == TokenKind::Num {
                    let digits = last.text.chars().filter(|c| c.is_ascii_digit()).count();
                    if digits >= 16 {
                        return;
                    }
                    if last.text == "0" {
                        last.text = d.to_string();
                    } else if last.text == "-0" {
                        last.text = format!("-{d}");
                    } else {
                        last.text.push(d);
                    }
                    return;
                }
            }
            self.toks.push(tok(TokenKind::Num, &d.to_string()));
            return;
        }
        match id {
            KeyId::Ponto => {
                self.fresh();
                if let Some(last) = self.toks.last_mut() {
                    if last.kind == TokenKind::Num {
                        if !last.text.contains('.') && !last.text.contains('e') {
                            last.text.push('.');
                        }
                        return;
                    }
                }
                self.toks.push(tok(TokenKind::Num, "0."));
            }
            KeyId::Ee => {
                if let Some(last) = self.toks.last_mut() {
                    if last.kind == TokenKind::Num && !last.text.contains('e') {
                        last.text.push('e');
                    }
                }
            }
            KeyId::Somar | KeyId::Subtrair | KeyId::Multiplicar | KeyId::Dividir => {
                let op = match id {
                    KeyId::Somar => "+",
                    KeyId::Subtrair => "−",
                    KeyId::Multiplicar => "×",
                    _ => "÷",
                };
                self.from_ans();
                if self.toks.is_empty() {
                    if id == KeyId::Subtrair {
                        self.toks.push(tok(TokenKind::Neg, ""));
                        return;
                    }
                    self.toks.push(tok(TokenKind::Num, "0"));
                }
                let b_kind = self.toks.last().unwrap().kind;
                if b_kind == TokenKind::Num && self.toks.last().unwrap().text.ends_with('e') {
                    if id == KeyId::Subtrair {
                        self.toks.last_mut().unwrap().text.push('-');
                    }
                    return;
                }
                if b_kind == TokenKind::Op {
                    self.toks.last_mut().unwrap().text = op.to_string();
                    return;
                }
                if b_kind == TokenKind::Neg {
                    if id != KeyId::Subtrair {
                        self.toks.pop();
                    }
                    return;
                }
                if matches!(b_kind, TokenKind::Lp | TokenKind::Pow | TokenKind::YRoot | TokenKind::LogY | TokenKind::Func) {
                    if id == KeyId::Subtrair {
                        self.toks.push(tok(TokenKind::Neg, ""));
                    }
                    return;
                }
                self.close_hidden();
                self.toks.push(tok(TokenKind::Op, op));
            }
            KeyId::Igual => self.std_equals(),
            KeyId::Limpar => {
                if self.clear_is_c() {
                    self.toks.clear();
                    return;
                }
                self.toks.clear();
                self.done = false;
                self.ans = 0.0;
                self.done_expr.clear();
                self.rep_ok = false;
            }
            KeyId::Apagar => {
                if self.done {
                    if !self.ans.is_finite() {
                        self.done = false;
                        self.toks.clear();
                        return;
                    }
                    let s = plain_num(self.ans);
                    if s.contains('e') {
                        return;
                    }
                    self.toks = vec![tok(TokenKind::Num, &s)];
                    self.done = false;
                }
                if self.toks.is_empty() {
                    return;
                }
                let b_kind = self.toks.last().unwrap().kind;
                if b_kind == TokenKind::Num {
                    let last = self.toks.last_mut().unwrap();
                    last.text.pop();
                    if last.text.is_empty() || last.text == "-" {
                        self.toks.pop();
                    }
                } else if b_kind == TokenKind::Lp {
                    let hid = self.toks.last().unwrap().hidden;
                    self.toks.pop();
                    if let Some(prev) = self.toks.last() {
                        if prev.kind == TokenKind::Func || (hid && prev.kind == TokenKind::Pow) {
                            self.toks.pop();
                        }
                    }
                } else {
                    self.toks.pop();
                }
            }
            KeyId::Percentagem | KeyId::Quadrado | KeyId::Cubo | KeyId::Inverso | KeyId::Factorial => {
                self.from_ans();
                if !self.ends_operand() {
                    return;
                }
                let p = match id {
                    KeyId::Percentagem => "%",
                    KeyId::Quadrado => "²",
                    KeyId::Cubo => "³",
                    KeyId::Inverso => "⁻¹",
                    _ => "!",
                };
                self.toks.push(tok(TokenKind::Post, p));
            }
            KeyId::Negar => {
                self.from_ans();
                if self.toks.is_empty() {
                    self.toks.push(tok(TokenKind::Neg, ""));
                    return;
                }
                let b_kind = self.toks.last().unwrap().kind;
                if b_kind == TokenKind::Num && self.toks.last().unwrap().text.contains('e') {
                    let last = self.toks.last_mut().unwrap();
                    let e = last.text.find('e').unwrap();
                    if e + 1 < last.text.len() && last.text.as_bytes()[e + 1] == b'-' {
                        last.text.remove(e + 1);
                    } else {
                        last.text.insert(e + 1, '-');
                    }
                    return;
                }
                if !self.ends_operand() {
                    if b_kind == TokenKind::Neg {
                        self.toks.pop();
                    } else {
                        self.toks.push(tok(TokenKind::Neg, ""));
                    }
                    return;
                }
                if b_kind == TokenKind::Val {
                    let v = self.toks.last().unwrap().value;
                    self.toks.last_mut().unwrap().value = -v;
                    return;
                }
                let s = self.operand_start(self.toks.len());
                if s > 0 && self.toks[s - 1].kind == TokenKind::Neg {
                    self.toks.remove(s - 1);
                } else {
                    self.toks.insert(s, tok(TokenKind::Neg, ""));
                }
            }
            KeyId::AbreParenteses => {
                self.fresh();
                self.toks.push(tok(TokenKind::Lp, "("));
            }
            KeyId::FechaParenteses => {
                let Some(i) = self.inner_open() else { return };
                if !self.ends_operand() {
                    return;
                }
                let hidden = self.toks[i].hidden;
                self.toks.push(tok(TokenKind::Rp, ")").hidden(hidden));
            }
            KeyId::Seno | KeyId::Cosseno | KeyId::Tangente | KeyId::SenoH | KeyId::CossenoH
            | KeyId::TangenteH | KeyId::Ln | KeyId::Log10 | KeyId::RaizQuadrada | KeyId::RaizCubica => {
                if id == KeyId::Ln && self.second {
                    self.from_ans();
                    if self.ends_operand() {
                        self.toks.push(tok(TokenKind::LogY, ""));
                    }
                    return;
                }
                self.from_ans();
                let f = tok(TokenKind::Func, self.func_name(id));
                if self.ends_operand() {
                    self.wrap(vec![f], false);
                } else {
                    self.toks.push(f);
                    self.toks.push(tok(TokenKind::Lp, "("));
                }
            }
            KeyId::Potencia => {
                self.from_ans();
                if self.ends_operand() {
                    self.toks.push(tok(TokenKind::Pow, ""));
                    self.toks.push(tok(TokenKind::Lp, "(").hidden(true));
                }
            }
            KeyId::RaizY => {
                self.from_ans();
                if self.ends_operand() {
                    self.toks.push(tok(TokenKind::YRoot, ""));
                }
            }
            KeyId::Exp | KeyId::DezX => {
                if id == KeyId::Exp && self.second {
                    self.from_ans();
                    if self.ends_operand() {
                        self.toks.push(tok(TokenKind::Pow, ""));
                        self.toks.push(tok(TokenKind::Lp, "(").hidden(true));
                    }
                    return;
                }
                let base = if id == KeyId::Exp {
                    tok(TokenKind::Const, "e")
                } else {
                    Token::val(if self.second { 2.0 } else { 10.0 })
                };
                self.from_ans();
                if self.ends_operand() {
                    self.wrap(vec![base, tok(TokenKind::Pow, "")], true);
                } else {
                    self.toks.push(base);
                    self.toks.push(tok(TokenKind::Pow, ""));
                    self.toks.push(tok(TokenKind::Lp, "(").hidden(true));
                }
            }
            KeyId::Pi => {
                self.fresh();
                self.toks.push(tok(TokenKind::Const, "π"));
            }
            KeyId::ConstE => {
                self.fresh();
                self.toks.push(tok(TokenKind::Const, "e"));
            }
            KeyId::Aleatorio => {
                self.fresh();
                let v = self.rand();
                self.toks.push(Token::val(v));
            }
            KeyId::MemLimpar => self.mem = 0.0,
            KeyId::MemSomar => self.mem += self.current_value(),
            KeyId::MemSubtrair => self.mem -= self.current_value(),
            KeyId::MemLer => {
                self.fresh();
                self.toks.push(Token::val(self.mem));
            }
            _ => {}
        }
    }

    // -- RPN / Programador (delegam para os módulos) -------------------------

    fn rpn_press(&mut self, id: KeyId) {
        match id {
            KeyId::Digito(n) if n <= 9 => self.rpn_state.press_digito(n),
            KeyId::Ponto => self.rpn_state.press_ponto(),
            KeyId::Ee => self.rpn_state.press_ee(),
            KeyId::Igual => self.rpn_state.enter(),
            KeyId::Somar => self.rpn_state.bin("+"),
            KeyId::Subtrair => self.rpn_state.bin("−"),
            KeyId::Multiplicar => self.rpn_state.bin("×"),
            KeyId::Dividir => self.rpn_state.bin("÷"),
            KeyId::Potencia => self.rpn_state.bin("^"),
            KeyId::RaizY => self.rpn_state.bin("√"),
            KeyId::Quadrado => self.rpn_state.un("²", self.rad),
            KeyId::Cubo => self.rpn_state.un("³", self.rad),
            KeyId::Inverso => self.rpn_state.un("⁻¹", self.rad),
            KeyId::Factorial => self.rpn_state.un("!", self.rad),
            KeyId::Exp => {
                if self.second {
                    self.rpn_state.bin("^");
                } else {
                    self.rpn_state.un("exp", self.rad);
                }
            }
            KeyId::DezX => self.rpn_state.un(if self.second { "exp2" } else { "exp10" }, self.rad),
            KeyId::Ln => {
                if self.second {
                    self.rpn_state.bin("log");
                } else {
                    self.rpn_state.un("ln", self.rad);
                }
            }
            KeyId::Seno | KeyId::Cosseno | KeyId::Tangente | KeyId::SenoH | KeyId::CossenoH
            | KeyId::TangenteH | KeyId::Log10 | KeyId::RaizQuadrada | KeyId::RaizCubica => {
                let f = self.func_name(id);
                self.rpn_state.un(f, self.rad);
            }
            KeyId::Percentagem => self.rpn_state.percent(),
            KeyId::Negar => self.rpn_state.neg(),
            KeyId::Apagar => self.rpn_state.del(),
            KeyId::Limpar => self.rpn_state.clear(),
            KeyId::AbreParenteses => self.rpn_state.swap(),
            KeyId::FechaParenteses => self.rpn_state.roll_down(),
            KeyId::Pi => self.rpn_state.push(PI),
            KeyId::ConstE => self.rpn_state.push(E),
            KeyId::Aleatorio => {
                let v = self.rand();
                self.rpn_state.push(v);
            }
            KeyId::MemLimpar => self.mem = 0.0,
            KeyId::MemSomar => self.mem += self.current_value(),
            KeyId::MemSubtrair => self.mem -= self.current_value(),
            KeyId::MemLer => {
                let v = self.mem;
                self.rpn_state.push(v);
            }
            _ => {}
        }
    }

    fn prog_press(&mut self, id: KeyId) {
        match id {
            KeyId::Digito(n) => self.prog.press_digito(n as u32),
            KeyId::ZeroZero => {
                self.prog.press_digito(0);
                self.prog.press_digito(0);
            }
            KeyId::Ff => {
                if self.prog.base == 16 {
                    self.prog.press_digito(15);
                    self.prog.press_digito(15);
                }
            }
            KeyId::Somar => self.prog.press_op(ProgOp::Add),
            KeyId::Subtrair => self.prog.press_op(ProgOp::Sub),
            KeyId::Multiplicar => self.prog.press_op(ProgOp::Mul),
            KeyId::Dividir => self.prog.press_op(ProgOp::Div),
            KeyId::Percentagem => self.prog.press_op(ProgOp::Mod),
            KeyId::And => self.prog.press_op(ProgOp::And),
            KeyId::Or => self.prog.press_op(ProgOp::Or),
            KeyId::Xor => self.prog.press_op(ProgOp::Xor),
            KeyId::Nor => self.prog.press_op(ProgOp::Nor),
            KeyId::XShlY => self.prog.press_op(ProgOp::ShlY),
            KeyId::XShrY => self.prog.press_op(ProgOp::ShrY),
            KeyId::Igual => self.prog.equals(),
            KeyId::Limpar => self.prog.clear(),
            KeyId::Apagar => self.prog.del(),
            KeyId::Shl => self.prog.unario(ProgUnario::Shl),
            KeyId::Shr => self.prog.unario(ProgUnario::Shr),
            KeyId::Rol => self.prog.unario(ProgUnario::Rol),
            KeyId::Ror => self.prog.unario(ProgUnario::Ror),
            KeyId::Dois => self.prog.unario(ProgUnario::Dois),
            KeyId::Um => self.prog.unario(ProgUnario::Um),
            KeyId::BFlip => self.prog.unario(ProgUnario::BFlip),
            KeyId::WFlip => self.prog.unario(ProgUnario::WFlip),
            _ => {}
        }
    }

    // -- Press / modo / teclado ----------------------------------------------

    /// `Press(id)` do C++.
    pub fn press(&mut self, id: KeyId) {
        if id == KeyId::Segunda {
            self.second = !self.second;
            return;
        }
        if id == KeyId::Rad {
            self.rad = !self.rad;
            return;
        }
        if self.modo == Modo::Programador {
            self.prog_press(id);
        } else if self.rpn {
            self.rpn_press(id);
        } else {
            self.std_press(id);
        }
    }

    /// `SetMode(m)` do C++ (conversão do valor corrente entre modos).
    pub fn set_modo(&mut self, m: Modo) {
        if m == self.modo {
            return;
        }
        if m == Modo::Programador {
            let v = self.current_value();
            self.prog.acc = if v.is_finite() {
                (v.clamp(-9.2e18, 9.2e18).round() as i64) as u64
            } else {
                0
            };
            self.prog.entry = 0;
            self.prog.op = None;
            self.prog.entering = false;
            self.prog.err = false;
        } else if self.modo == Modo::Programador {
            self.toks.clear();
            self.done_expr.clear();
            self.done = true;
            self.ans = (self.prog.cur() as i64) as f64;
            self.rpn_state.stack.clear();
            self.rpn_state.entering = false;
            if self.rpn {
                self.rpn_state.stack.push(self.ans);
            }
        }
        self.modo = m;
        self.second = false;
    }

    /// `CharKey(c)` do C++: carácter do teclado → tecla (ou `None`).
    pub fn char_key(&self, c: char) -> Option<KeyId> {
        if self.modo == Modo::Programador {
            if ('0'..='9').contains(&c) {
                return Some(KeyId::Digito(c as u8 - b'0'));
            }
            if ('a'..='f').contains(&c) {
                return Some(KeyId::Digito(10 + c as u8 - b'a'));
            }
            if ('A'..='F').contains(&c) {
                return Some(KeyId::Digito(10 + c as u8 - b'A'));
            }
            return match c {
                '+' => Some(KeyId::Somar),
                '-' => Some(KeyId::Subtrair),
                '*' => Some(KeyId::Multiplicar),
                '/' => Some(KeyId::Dividir),
                '%' => Some(KeyId::Percentagem),
                '&' => Some(KeyId::And),
                '|' => Some(KeyId::Or),
                '^' => Some(KeyId::Xor),
                '~' => Some(KeyId::Um),
                '<' => Some(KeyId::Shl),
                '>' => Some(KeyId::Shr),
                '=' | '\r' => Some(KeyId::Igual),
                _ => None,
            };
        }
        if ('0'..='9').contains(&c) {
            return Some(KeyId::Digito(c as u8 - b'0'));
        }
        if c == self.sep.decimal || c == '.' || c == ',' {
            return Some(KeyId::Ponto);
        }
        match c {
            '+' => Some(KeyId::Somar),
            '-' | '−' => Some(KeyId::Subtrair),
            '*' | 'x' | 'X' | '×' => Some(KeyId::Multiplicar),
            '/' | '÷' => Some(KeyId::Dividir),
            '%' => Some(KeyId::Percentagem),
            '=' | '\r' => Some(KeyId::Igual),
            'c' | 'C' => Some(KeyId::Limpar),
            '(' if self.modo == Modo::Cientifica => Some(KeyId::AbreParenteses),
            ')' if self.modo == Modo::Cientifica => Some(KeyId::FechaParenteses),
            '^' if self.modo == Modo::Cientifica => Some(KeyId::Potencia),
            '!' if self.modo == Modo::Cientifica => Some(KeyId::Factorial),
            'π' | 'p' if self.modo == Modo::Cientifica => Some(KeyId::Pi),
            'e' if self.modo == Modo::Cientifica => Some(KeyId::ConstE),
            'E' if self.modo == Modo::Cientifica => Some(KeyId::Ee),
            _ => None,
        }
    }

    /// `Paste()` do C++: cola texto (máx. 200 caracteres), ignorando o
    /// separador de milhares e tratando `e` após dígito como expoente.
    pub fn paste(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().take(200).collect();
        for (i, c) in chars.iter().enumerate() {
            if *c == self.sep.grupo && self.sep.grupo != self.sep.decimal && self.modo != Modo::Programador {
                continue;
            }
            if (*c == 'e' || *c == 'E')
                && self.modo != Modo::Programador
                && i > 0
                && chars[i - 1].is_ascii_digit()
            {
                self.press(KeyId::Ee);
                continue;
            }
            if let Some(k) = self.char_key(*c) {
                if k != KeyId::Igual && k != KeyId::Limpar {
                    self.press(k);
                }
            }
        }
    }

    /// `UseHistory(i)` do C++: reutiliza um item do histórico.
    pub fn use_history(&mut self, i: usize) {
        let Some(h) = self.hist.itens.get(i).cloned() else { return };
        if self.modo == Modo::Programador {
            self.prog.entry = if h.valor.is_finite() { h.valor.round() as i64 as u64 } else { 0 };
            self.prog.entering = true;
            return;
        }
        if self.rpn {
            self.rpn_state.commit();
            self.rpn_state.stack.push(h.valor);
            return;
        }
        self.done_expr = h.toks;
        self.ans = h.valor;
        self.done = true;
        self.toks.clear();
        self.rep_ok = false;
    }

    /// Texto a copiar (`CopyText`/`PlainNum` no C++).
    pub fn copy_text(&self) -> String {
        if self.modo == Modo::Programador {
            let mut s = self.prog.fmt_cur(&self.sep);
            s.retain(|c| c != self.sep.grupo);
            return s.replace('−', "-");
        }
        let v = self.current_value();
        if !v.is_finite() {
            return String::new();
        }
        plain_num(v)
    }

    /// `HasOperation(g_toks)`.
    pub fn has_operation(&self) -> bool {
        has_operation(&self.toks)
    }

    /// Avaliação parcial da expressão em curso (pré-visualização cinzenta).
    pub fn preview(&self) -> Option<f64> {
        if self.has_operation() {
            eval_tokens(&self.toks, self.rad).ok()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::eval_str;

    fn press_seq(c: &mut Calculadora, ids: &[KeyId]) {
        for id in ids {
            c.press(*id);
        }
    }

    #[test]
    fn tecla_2_mais_3_vezes_4() {
        let mut c = Calculadora::new();
        press_seq(
            &mut c,
            &[
                KeyId::Digito(2),
                KeyId::Somar,
                KeyId::Digito(3),
                KeyId::Multiplicar,
                KeyId::Digito(4),
                KeyId::Igual,
            ],
        );
        assert!((c.ans - 14.0).abs() < 1e-12);
        assert!(c.done);
        assert_eq!(c.hist.len(), 1);
    }

    #[test]
    fn igual_repetido() {
        let mut c = Calculadora::new();
        press_seq(&mut c, &[KeyId::Digito(2), KeyId::Somar, KeyId::Digito(3), KeyId::Igual]);
        assert_eq!(c.ans, 5.0);
        c.press(KeyId::Igual);
        assert_eq!(c.ans, 8.0);
        c.press(KeyId::Igual);
        assert_eq!(c.ans, 11.0);
    }

    #[test]
    fn divisao_por_zero_mostra_erro() {
        let mut c = Calculadora::new();
        press_seq(&mut c, &[KeyId::Digito(1), KeyId::Dividir, KeyId::Digito(0), KeyId::Igual]);
        assert!(c.ans.is_nan());
        assert_eq!(c.copy_text(), "");
    }

    #[test]
    fn funcao_envolve_operando() {
        // `9` depois `√` envolve: sqrt(9) = 3.
        let mut c = Calculadora::new();
        c.set_modo(Modo::Cientifica);
        press_seq(&mut c, &[KeyId::Digito(9), KeyId::RaizQuadrada, KeyId::Igual]);
        assert!((c.ans - 3.0).abs() < 1e-12);
    }

    #[test]
    fn memoria_e_historico() {
        let mut c = Calculadora::new();
        press_seq(&mut c, &[KeyId::Digito(5), KeyId::MemSomar]);
        assert_eq!(c.mem, 5.0);
        c.press(KeyId::Limpar);
        c.press(KeyId::MemLer);
        c.press(KeyId::Igual);
        assert_eq!(c.ans, 5.0);
        c.use_history(0);
        assert_eq!(c.ans, 5.0);
    }

    #[test]
    fn paste_e_char_key() {
        let mut c = Calculadora::new();
        c.set_modo(Modo::Cientifica);
        c.paste("12+3");
        c.press(KeyId::Igual);
        assert_eq!(c.ans, 15.0);
        assert_eq!(c.char_key('π'), Some(KeyId::Pi));
        assert_eq!(c.char_key('z'), None);
        // Em modo básico, '(' não é aceite.
        let b = Calculadora::new();
        assert_eq!(b.char_key('('), None);
    }

    #[test]
    fn configuracao_roundtrip() {
        let mut cfg = Configuracao::default();
        cfg.modo = Modo::Cientifica;
        cfg.rpn = true;
        cfg.conv_cat = 2;
        cfg.conv_de = 0;
        cfg.conv_para = 1;
        let texto = cfg.to_kv();
        let lido = Configuracao::from_kv(&texto);
        assert_eq!(lido, cfg);
        // Valores fora do intervalo são limitados como em LoadSettings.
        let lido2 = Configuracao::from_kv("conv_cat=99\nconv_de=99\nconv_para=99\nbase=7\n");
        assert_eq!(lido2.conv_cat, CATEGORIAS.len() - 1);
        assert_eq!(lido2.base, 10);
    }

    #[test]
    fn modo_programador_via_teclas() {
        let mut c = Calculadora::new();
        c.set_modo(Modo::Programador);
        press_seq(&mut c, &[KeyId::Digito(1), KeyId::Digito(0), KeyId::Somar, KeyId::Digito(5), KeyId::Igual]);
        assert_eq!(c.prog.cur(), 15);
        assert_eq!(c.copy_text(), "15");
        // Voltar ao modo básico converte o valor.
        c.set_modo(Modo::Basica);
        assert_eq!(c.ans, 15.0);
    }

    #[test]
    fn rpn_via_teclas() {
        let mut c = Calculadora::new();
        c.rpn = true;
        press_seq(&mut c, &[KeyId::Digito(3), KeyId::Igual, KeyId::Digito(4), KeyId::Igual, KeyId::Somar]);
        assert_eq!(c.rpn_state.stack, vec![7.0]);
    }

    #[test]
    fn eval_str_sanity() {
        assert!((eval_str("2+3*4").unwrap() - 14.0).abs() < 1e-12);
    }
}
