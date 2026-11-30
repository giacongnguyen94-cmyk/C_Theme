//! Lógica comum ao C_Theme.
//!
//! Porte de `src/comum/*.h` (e `src/shell/anim.cpp`). A lógica pura é
//! portátil; o código Win32/Direct2D usa o crate `windows` no alvo
//! Windows e fica atrás de `#[cfg(windows)]`, com stubs `unimplemented!`
//! nos outros alvos (para `cargo test` no host continuar a compilar).

pub mod abrircom;
pub mod ajustes_arquivo;
pub mod ampliacao;
pub mod anim;
pub mod app2d;
pub mod barra_mac;
pub mod barra_video;
pub mod cidade_padrao;
pub mod composicao;
pub mod dica;
pub mod docicone;
pub mod fonte_cjk;
pub mod gancho_mapa;
pub mod gpu;
pub mod jogos;
pub mod leopard;
pub mod nomes;
pub mod pressao;
pub mod semaforo;
pub mod semaforo_mac27;
pub mod simbolos;
pub mod siri;
pub mod sombra;
pub mod squircle;
pub mod vidro;
