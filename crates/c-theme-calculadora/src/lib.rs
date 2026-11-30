//! `c-theme-calculadora` — port Rust da Calculadora de `C_Theme`
//! (`src/calculadora/main.cpp`).
//!
//! Motor puro (sem UI, sem dependências além de `std`):
//! - [`engine`]: tokens, tokenizer, parser/avaliador (`Fn`/`Bin`/`Eval`),
//!   serialização de tokens;
//! - [`conversions`]: as 9 categorias / 55 unidades de `CATS`;
//! - [`formatacao`]: `FormatNum`/`FormatTyped`/`PlainNum`;
//! - [`programador`]: modo programador (`ProgApply`/`ProgFmt`);
//! - [`rpn`]: modo RPN (`RpnPress`);
//! - [`historico`]: histórico de 200 itens;
//! - [`calculadora`]: máquina de estados (`StdPress`/`StdEquals`/`Press`,
//!   `CharKey`, `Paste`, configurações `calculadora.txt`).
//!
//! A UI Win32/Direct2D vive em [`ui`] (`src/ui_windows.rs`, só no Windows);
//! fora do Windows, `ui::run()` é um stub `unimplemented!()` — a janela
//! Win32 genuinamente não existe noutros sistemas.

pub mod calculadora;
pub mod conversions;
pub mod engine;
pub mod formatacao;
pub mod historico;
pub mod programador;
pub mod rpn;
pub mod ui;

pub use calculadora::{Calculadora, KeyId, Modo};
pub use engine::{eval_str, CalcError, Token, TokenKind};
