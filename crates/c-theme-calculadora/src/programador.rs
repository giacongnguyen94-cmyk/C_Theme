//! Modo programador — port de `ProgApply`, `ProgFmt`, `ProgOpSym`,
//! `ProgPress`, `ProgCur`/`ProgSet` de `src/calculadora/main.cpp`.
//!
//! Aritmética em `u64` com semântica de `uint64_t` do C++ (overflow dá a
//! volta); divisão e módulo usam `i64` com sinal e, com divisor zero,
//! assinalam erro (`g_pErr`) e devolvem 0. Bases permitidas: 8, 10 e 16.

use crate::formatacao::{agrupar, Separadores};

/// Operação binária do modo programador (`K_ADD`…`K_XSHRY` no C++).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgOp {
    Add,
    Sub,
    Mul,
    Div,
    /// `K_PCT` no modo programador é `mod`.
    Mod,
    And,
    Or,
    Xor,
    Nor,
    /// `X<<Y`: desloca `a` por `b & 63`.
    ShlY,
    /// `X>>Y`.
    ShrY,
}

impl ProgOp {
    /// `ProgOpSym(op)` do C++.
    pub fn simbolo(self) -> &'static str {
        match self {
            ProgOp::Add => "+",
            ProgOp::Sub => "−",
            ProgOp::Mul => "×",
            ProgOp::Div => "÷",
            ProgOp::Mod => "mod",
            ProgOp::And => "AND",
            ProgOp::Or => "OR",
            ProgOp::Xor => "XOR",
            ProgOp::Nor => "NOR",
            ProgOp::ShlY => "<<",
            ProgOp::ShrY => ">>",
        }
    }
}

/// Operação unária do modo programador.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgUnario {
    /// `<< 1`.
    Shl,
    /// `>> 1`.
    Shr,
    /// Rotação à esquerda de 64 bits.
    Rol,
    /// Rotação à direita de 64 bits.
    Ror,
    /// Complemento de 2 (`0 - v`).
    Dois,
    /// Complemento de 1 (`~v`).
    Um,
    /// Troca de bytes (`_byteswap_uint64`, `flip₈`).
    BFlip,
    /// Troca de palavras de 16 bits (`flip₁₆`).
    WFlip,
}

/// `ProgApply(a, op, b)` do C++. Devolve `(resultado, erro)`; `erro` é
/// `true` só na divisão/módulo por zero.
pub fn prog_apply(a: u64, op: ProgOp, b: u64) -> (u64, bool) {
    match op {
        ProgOp::Add => (a.wrapping_add(b), false),
        ProgOp::Sub => (a.wrapping_sub(b), false),
        ProgOp::Mul => (a.wrapping_mul(b), false),
        ProgOp::Div => {
            if b == 0 {
                (0, true)
            } else {
                ((a as i64).wrapping_div(b as i64) as u64, false)
            }
        }
        ProgOp::Mod => {
            if b == 0 {
                (0, true)
            } else {
                ((a as i64).wrapping_rem(b as i64) as u64, false)
            }
        }
        ProgOp::And => (a & b, false),
        ProgOp::Or => (a | b, false),
        ProgOp::Xor => (a ^ b, false),
        ProgOp::Nor => (!(a | b), false),
        ProgOp::ShlY => (a << (b & 63), false),
        ProgOp::ShrY => (a >> (b & 63), false),
    }
}

/// Aplica uma operação unária (`K_SHL`…`K_WFLIP` em `ProgPress`).
pub fn prog_unario(op: ProgUnario, v: u64) -> u64 {
    match op {
        ProgUnario::Shl => v << 1,
        ProgUnario::Shr => v >> 1,
        ProgUnario::Rol => (v << 1) | (v >> 63),
        ProgUnario::Ror => (v >> 1) | (v << 63),
        ProgUnario::Dois => 0u64.wrapping_sub(v),
        ProgUnario::Um => !v,
        ProgUnario::BFlip => v.swap_bytes(),
        ProgUnario::WFlip => {
            (v >> 48) | ((v >> 16) & 0xFFFF_0000) | ((v << 16) & 0xFFFF_0000_0000) | (v << 48)
        }
    }
}

/// `ProgFmt(v, base)` do C++. Base 10: `i64` com sinal e agrupamento de
/// milhares; bases 8/16: maiúsculas, sem zeros à esquerda; `0` → `"0"`.
pub fn prog_fmt(v: u64, base: u32, sep: &Separadores) -> String {
    if base == 10 {
        let s = v as i64;
        let d = if s < 0 { (0u64.wrapping_sub(v)).to_string() } else { v.to_string() };
        return format!("{}{}", if s < 0 { "−" } else { "" }, agrupar(&d, sep.grupo));
    }
    if v == 0 {
        return "0".to_string();
    }
    let mut o = String::new();
    let mut x = v;
    while x != 0 {
        let d = (x % base as u64) as u32;
        o.insert(0, char::from_digit(d, base).unwrap().to_ascii_uppercase());
        x /= base as u64;
    }
    o
}

/// Estado do modo programador (`g_pAcc/g_pEntry/g_pOp/g_pEntering/g_pErr/g_base`).
#[derive(Clone, Debug)]
pub struct Programador {
    pub acc: u64,
    pub entry: u64,
    pub op: Option<ProgOp>,
    pub entering: bool,
    pub err: bool,
    /// Base de entrada: 8, 10 ou 16.
    pub base: u32,
}

impl Default for Programador {
    fn default() -> Self {
        Programador { acc: 0, entry: 0, op: None, entering: false, err: false, base: 10 }
    }
}

impl Programador {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ProgCur()`: entrada em curso ou acumulador.
    pub fn cur(&self) -> u64 {
        if self.entering {
            self.entry
        } else {
            self.acc
        }
    }

    /// `ProgSet(v)`: escreve na entrada se estiver a digitar ou houver
    /// operação pendente; caso contrário, no acumulador.
    pub fn set(&mut self, v: u64) {
        if self.entering || self.op.is_some() {
            self.entry = v;
            self.entering = true;
        } else {
            self.acc = v;
        }
    }

    /// Dígito `0..=15` (`ProgPress`); ignorado se `>= base`.
    pub fn press_digito(&mut self, d: u32) {
        if d >= self.base {
            return;
        }
        if !self.entering {
            self.entry = 0;
            self.entering = true;
            self.err = false;
        }
        self.entry = self.entry.wrapping_mul(self.base as u64).wrapping_add(d as u64);
    }

    /// Operador binário (`K_ADD`…`K_XSHRY` em `ProgPress`).
    pub fn press_op(&mut self, op: ProgOp) {
        if let Some(pendente) = self.op {
            if self.entering {
                let (r, e) = prog_apply(self.acc, pendente, self.entry);
                self.acc = r;
                if e {
                    self.err = true;
                }
            }
        } else if self.entering {
            self.acc = self.entry;
        }
        self.op = Some(op);
        self.entering = false;
    }

    /// `K_EQ` em `ProgPress`.
    pub fn equals(&mut self) {
        if let Some(pendente) = self.op {
            let b = if self.entering { self.entry } else { self.acc };
            let (r, e) = prog_apply(self.acc, pendente, b);
            self.acc = r;
            if e {
                self.err = true;
            }
            self.op = None;
        } else if self.entering {
            self.acc = self.entry;
        }
        self.entering = false;
    }

    /// `K_AC`: primeiro toque limpa a entrada (`ClearIsC`), o segundo tudo.
    pub fn clear(&mut self) {
        if self.entering && self.entry != 0 {
            self.entry = 0;
        } else {
            self.acc = 0;
            self.entry = 0;
            self.op = None;
            self.entering = false;
            self.err = false;
        }
    }

    /// `K_DEL`: divide a entrada pela base.
    pub fn del(&mut self) {
        if self.entering {
            self.entry /= self.base as u64;
        }
    }

    /// Operação unária sobre o valor corrente.
    pub fn unario(&mut self, op: ProgUnario) {
        let v = prog_unario(op, self.cur());
        self.set(v);
    }

    /// Formata o valor corrente na base seleccionada.
    pub fn fmt_cur(&self, sep: &Separadores) -> String {
        prog_fmt(self.cur(), self.base, sep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aritmetica_binaria() {
        assert_eq!(prog_apply(10, ProgOp::Add, 5), (15, false));
        assert_eq!(prog_apply(10, ProgOp::Sub, 15), (u64::MAX - 4, false)); // dá a volta
        assert_eq!(prog_apply(6, ProgOp::Mul, 7), (42, false));
        assert_eq!(prog_apply(7, ProgOp::Div, 2), (3, false));
        assert_eq!(prog_apply(7, ProgOp::Mod, 3), (1, false));
        assert_eq!(prog_apply(7, ProgOp::Div, 0), (0, true));
        assert_eq!(prog_apply(7, ProgOp::Mod, 0), (0, true));
        assert_eq!(prog_apply(-7i64 as u64, ProgOp::Div, 2), ((-3i64) as u64, false)); // divisão com sinal
    }

    #[test]
    fn bitwise_e_shifts() {
        assert_eq!(prog_apply(0b1100, ProgOp::And, 0b1010), (0b1000, false));
        assert_eq!(prog_apply(0b1100, ProgOp::Or, 0b1010), (0b1110, false));
        assert_eq!(prog_apply(0b1100, ProgOp::Xor, 0b1010), (0b0110, false));
        assert_eq!(prog_apply(0, ProgOp::Nor, 0), (u64::MAX, false));
        assert_eq!(prog_apply(1, ProgOp::ShlY, 70), (1 << 6, false)); // 70 & 63 = 6
        assert_eq!(prog_apply(64, ProgOp::ShrY, 2), (16, false));
    }

    #[test]
    fn unarios() {
        assert_eq!(prog_unario(ProgUnario::Rol, 1u64 << 63), 1);
        assert_eq!(prog_unario(ProgUnario::Ror, 1), 1u64 << 63);
        assert_eq!(prog_unario(ProgUnario::Dois, 5), (-5i64) as u64);
        assert_eq!(prog_unario(ProgUnario::Um, 0), u64::MAX);
        assert_eq!(prog_unario(ProgUnario::BFlip, 1), 0x0100_0000_0000_0000);
        assert_eq!(prog_unario(ProgUnario::WFlip, 0x1122_3344_5566_7788), 0x7788_5566_3344_1122);
    }

    #[test]
    fn formato() {
        let sep = Separadores::EN_US;
        assert_eq!(prog_fmt(255, 16, &sep), "FF");
        assert_eq!(prog_fmt(255, 8, &sep), "377");
        assert_eq!(prog_fmt(0, 16, &sep), "0");
        assert_eq!(prog_fmt(1_234_567, 10, &sep), "1,234,567");
        assert_eq!(prog_fmt((-42i64) as u64, 10, &sep), "−42");
    }

    #[test]
    fn estado_entrada_e_igual() {
        let mut p = Programador::new();
        p.press_digito(1);
        p.press_digito(2);
        assert_eq!(p.cur(), 12);
        p.press_op(ProgOp::Add);
        p.press_digito(3);
        p.equals();
        assert_eq!(p.cur(), 15);
        // Dígito inválido na base 10 é ignorado.
        p.base = 8;
        p.press_digito(9);
        assert_eq!(p.cur(), 15);
        p.press_digito(7);
        assert_eq!(p.cur(), 7);
    }
}
