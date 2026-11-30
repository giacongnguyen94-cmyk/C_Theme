//! Histórico — port de `HistItem`, `g_hist`, `AddHistory`, `SaveHistory` e
//! `LoadHistory` de `src/calculadora/main.cpp`.
//!
//! O histórico guarda no máximo 200 itens, o mais recente primeiro.
//! O formato de ficheiro é `valor\t<tokens serializados>\n` por linha
//! (`calculadora-historico.txt`); a serialização dos tokens vive em `engine`.

use crate::engine::{parse_tokens, serialize_tokens, Token};

/// `struct HistItem` do C++.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemHistorico {
    pub toks: Vec<Token>,
    pub valor: f64,
}

/// Histórico (`g_hist`), o mais recente primeiro, no máximo 200 itens.
#[derive(Clone, Debug, Default)]
pub struct Historico {
    pub itens: Vec<ItemHistorico>,
}

impl Historico {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.itens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.itens.is_empty()
    }

    /// `AddHistory`: insere no início e corta aos 200.
    pub fn push(&mut self, toks: Vec<Token>, valor: f64) {
        self.itens.insert(0, ItemHistorico { toks, valor });
        if self.itens.len() > 200 {
            self.itens.truncate(200);
        }
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.itens.len() {
            self.itens.remove(i);
        }
    }

    pub fn clear(&mut self) {
        self.itens.clear();
    }

    /// `SaveHistory`: uma linha `valor\t<toks>` por item.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for h in &self.itens {
            out.push_str(&format!("{}\t{}\n", h.valor, serialize_tokens(&h.toks)));
        }
        out
    }

    /// `LoadHistory`: lê o formato de `to_text` (linhas inválidas ignoradas).
    pub fn from_text(text: &str) -> Self {
        let mut h = Historico::new();
        for line in text.lines() {
            let line = line.trim_end_matches(['\n', '\r']);
            let Some(tab) = line.find('\t') else { continue };
            let Ok(valor) = line[..tab].parse::<f64>() else { continue };
            h.itens.push(ItemHistorico { toks: parse_tokens(&line[tab + 1..]), valor });
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{tokenize, TokenKind};
    use crate::formatacao::Separadores;

    #[test]
    fn push_limite_200() {
        let mut h = Historico::new();
        for i in 0..250 {
            h.push(vec![Token::num("1")], i as f64);
        }
        assert_eq!(h.len(), 200);
        assert_eq!(h.itens[0].valor, 249.0);
    }

    #[test]
    fn texto_roundtrip() {
        let toks = tokenize("2+3*4", &Separadores::default()).unwrap();
        let mut h = Historico::new();
        h.push(toks, 14.0);
        let texto = h.to_text();
        let lido = Historico::from_text(&texto);
        assert_eq!(lido.len(), 1);
        assert_eq!(lido.itens[0].valor, 14.0);
        assert_eq!(lido.itens[0].toks[0].kind, TokenKind::Num);
    }
}
