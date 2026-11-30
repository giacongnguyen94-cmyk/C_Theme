//! Lógica comum ao C_Theme.
//!
//! Porte de `src/shell/anim.cpp`, `src/comum/ajustes_arquivo.h`,
//! `src/comum/squircle.h` e `src/comum/sombra.h`. A lógica pura é portátil;
//! o código Win32/Direct2D usa o crate `windows` no alvo Windows e fica
//! atrás de `#[cfg(windows)]`, com stubs `unimplemented!` nos outros alvos
//! (para `cargo test` no host continuar a compilar).

pub mod ajustes_arquivo;
pub mod anim;
pub mod sombra;
pub mod squircle;
