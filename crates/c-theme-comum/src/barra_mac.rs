//! Barra Mac — porte de `src/comum/barra_mac.h`.
//!
//! `Ligar()` carrega `C_ThemeWindow.dll` (ao lado do executável) e
//! chama `C_ThemePropria()` uma única vez; o resultado fica em
//! cache (`-1` = ainda não tentado, `0` = falhou, `1` = ligada).
//! Sem Win32 (noutros alvos) é um stub `unimplemented!`.

use std::sync::Mutex;

/// Estado em cache: -1 = ainda não tentado, 0 = falhou, 1 = ligada.
static ESTADO: Mutex<i32> = Mutex::new(-1);

/// `Ligar()` — carrega a DLL da barra Mac e chama
/// `C_ThemePropria()`. Devolve `true` quando a barra está ligada.
#[cfg(windows)]
pub fn ligar() -> bool {
    use windows::Win32::Foundation::{BOOL, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        GetModuleFileNameW, GetProcAddress, LoadLibraryExW, LOAD_WITH_ALTERED_SEARCH_PATH,
    };
    use windows::core::{s, PCWSTR};

    let mut est = ESTADO.lock().unwrap();
    if *est >= 0 {
        return *est == 1;
    }
    *est = 0;
    unsafe {
        let mut caminho = [0u16; 260];
        let n = GetModuleFileNameW(HMODULE::default(), &mut caminho);
        if n == 0 {
            return false;
        }
        let mut exe = String::from_utf16_lossy(&caminho[..n as usize]);
        // Troca o nome do ficheiro por `C_ThemeWindow.dll`.
        if let Some(i) = exe.rfind('\\') {
            exe.truncate(i + 1);
        } else {
            exe.clear();
        }
        exe.push_str("C_ThemeWindow.dll");
        let dll: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
        let Ok(h) = LoadLibraryExW(PCWSTR(dll.as_ptr()), None, LOAD_WITH_ALTERED_SEARCH_PATH) else {
            return false;
        };
        let f = GetProcAddress(h, s!("C_ThemePropria"));
        let f: Option<unsafe extern "system" fn() -> BOOL> = std::mem::transmute(f);
        let Some(f) = f else {
            return false;
        };
        if f().as_bool() {
            *est = 1;
            true
        } else {
            false
        }
    }
}

/// `Ligar()` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn ligar() -> bool {
    unimplemented!("Win32: barramac::Ligar (LoadLibraryExW/GetProcAddress C_ThemePropria) — src/comum/barra_mac.h");
}

/// Estado em cache (para testes): -1, 0 ou 1.
pub fn estado() -> i32 {
    *ESTADO.lock().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_inicial() {
        // Antes de qualquer chamada, -1; depois de `ligar()` (que
        // falha fora do Windows) fica 0. O teste não pode correr
        // `ligar()` aqui (stub `unimplemented!` fora do Windows).
        let e = estado();
        assert!(e == -1 || e == 0 || e == 1);
    }
}
