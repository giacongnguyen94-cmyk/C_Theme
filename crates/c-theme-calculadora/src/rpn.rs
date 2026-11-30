//! Modo RPN — port de `Commit` e `RpnPress` de `src/calculadora/main.cpp`.
//!
//! Pilha de `f64` (`g_stack`), entrada em curso (`g_entry`/`g_entering`).
//! Operações binárias usam `Bin`, as unárias usam `Fn` (ambas em `engine`).

use crate::engine::{apply_bin, apply_fn, parse_num_token};

/// Estado RPN.
#[derive(Clone, Debug, Default)]
pub struct Rpn {
    pub stack: Vec<f64>,
    pub entry: String,
    pub entering: bool,
}

impl Rpn {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Commit()`: empilha a entrada em curso.
    pub fn commit(&mut self) {
        if !self.entering {
            return;
        }
        self.stack.push(parse_num_token(&self.entry));
        self.entry.clear();
        self.entering = false;
    }

    /// Valor corrente (`CurrentValue` em modo RPN).
    pub fn current_value(&self) -> f64 {
        if self.entering {
            parse_num_token(&self.entry)
        } else {
            self.stack.last().copied().unwrap_or(0.0)
        }
    }

    /// Dígito / ponto / expoente durante a entrada (`RpnPress`).
    pub fn press_digito(&mut self, d: u8) {
        if !self.entering {
            self.entering = true;
            self.entry.clear();
        }
        if self.entry.len() < 18 {
            if self.entry == "0" {
                self.entry.clear();
            }
            self.entry.push((b'0' + d) as char);
        }
    }

    pub fn press_ponto(&mut self) {
        if !self.entering {
            self.entering = true;
            self.entry.clear();
        }
        if !self.entry.contains('.') && !self.entry.contains('e') {
            self.entry.push_str(if self.entry.is_empty() { "0." } else { "." });
        }
    }

    pub fn press_ee(&mut self) {
        if !self.entry.is_empty() && !self.entry.contains('e') {
            self.entry.push('e');
        }
    }

    /// Operação binária (`+ − × ÷ ^ √ log`).
    pub fn bin(&mut self, op: &str) {
        self.commit();
        if self.stack.len() < 2 {
            return;
        }
        let x = self.stack.pop().unwrap();
        let y = self.stack.pop().unwrap();
        self.stack.push(apply_bin(op, y, x));
    }

    /// Operação unária (função `Fn`).
    pub fn un(&mut self, f: &str, rad: bool) {
        self.commit();
        if let Some(top) = self.stack.last_mut() {
            *top = apply_fn(f, *top, rad);
        }
    }

    /// `K_PCT` em RPN: com ≥2 elementos, `top = penúltimo * top / 100`;
    /// com 1 elemento, `top /= 100`.
    pub fn percent(&mut self) {
        self.commit();
        if self.stack.len() >= 2 {
            let n = self.stack.len();
            let top = self.stack[n - 1];
            self.stack[n - 1] = self.stack[n - 2] * top / 100.0;
        } else if let Some(top) = self.stack.last_mut() {
            *top /= 100.0;
        }
    }

    /// `K_NEG` em RPN: troca o sinal do expoente/da entrada, ou do topo.
    pub fn neg(&mut self) {
        if self.entering {
            let e = self.entry.find('e');
            let at = match e {
                Some(pos) => pos + 1,
                None => 0,
            };
            if at < self.entry.len() && self.entry.as_bytes()[at] == b'-' {
                self.entry.remove(at);
            } else {
                self.entry.insert(at, '-');
            }
        } else if let Some(top) = self.stack.last_mut() {
            *top = -*top;
        }
    }

    /// `K_EQ` (`enter`): confirma a entrada ou duplica o topo.
    pub fn enter(&mut self) {
        if self.entering {
            self.commit();
        } else if let Some(top) = self.stack.last().copied() {
            self.stack.push(top);
        }
    }

    /// `K_DEL`: apaga um carácter da entrada ou o topo da pilha.
    pub fn del(&mut self) {
        if self.entering {
            self.entry.pop();
            if self.entry.is_empty() || self.entry == "-" {
                self.entry.clear();
                self.entering = false;
            }
        } else {
            self.stack.pop();
        }
    }

    /// `K_AC`: limpa a entrada, ou a pilha.
    pub fn clear(&mut self) {
        if self.entering {
            self.entry.clear();
            self.entering = false;
        } else {
            self.stack.clear();
        }
    }

    /// `K_LP` em RPN: troca os dois elementos do topo (`x⇄y`).
    pub fn swap(&mut self) {
        self.commit();
        let n = self.stack.len();
        if n >= 2 {
            self.stack.swap(n - 1, n - 2);
        }
    }

    /// `K_RP` em RPN: `R↓` — o topo vai para o fundo da pilha.
    pub fn roll_down(&mut self) {
        self.commit();
        if self.stack.len() >= 2 {
            let x = self.stack.pop().unwrap();
            self.stack.insert(0, x);
        }
    }

    /// Empilha um valor (`K_PI`, `K_E`, `K_RAND`, `K_MR`).
    pub fn push(&mut self, v: f64) {
        self.commit();
        self.stack.push(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_basica() {
        let mut r = Rpn::new();
        r.press_digito(3);
        r.commit();
        r.press_digito(4);
        r.commit();
        r.bin("+");
        assert_eq!(r.stack, vec![7.0]);
    }

    #[test]
    fn enter_duplica_topo() {
        let mut r = Rpn::new();
        r.press_digito(5);
        r.enter();
        assert_eq!(r.stack, vec![5.0]);
        r.enter();
        assert_eq!(r.stack, vec![5.0, 5.0]);
    }

    #[test]
    fn percentagem() {
        let mut r = Rpn::new();
        r.push(200.0);
        r.push(10.0);
        r.percent();
        assert_eq!(r.stack, vec![200.0, 20.0]);
        let mut s = Rpn::new();
        s.push(50.0);
        s.percent();
        assert_eq!(s.stack, vec![0.5]);
    }

    #[test]
    fn unaria_e_swap_roll() {
        let mut r = Rpn::new();
        r.push(16.0);
        r.un("sqrt", false);
        assert_eq!(r.stack, vec![4.0]);
        r.push(9.0);
        r.swap();
        assert_eq!(r.stack, vec![9.0, 4.0]);
        r.roll_down();
        assert_eq!(r.stack, vec![4.0, 9.0]);
        r.neg();
        assert_eq!(r.stack, vec![4.0, -9.0]);
    }

    #[test]
    fn entrada_decimal_e_del() {
        let mut r = Rpn::new();
        r.press_digito(1);
        r.press_ponto();
        r.press_digito(5);
        assert!((r.current_value() - 1.5).abs() < 1e-12);
        r.del();
        assert!((r.current_value() - 1.0).abs() < 1e-12);
    }
}
