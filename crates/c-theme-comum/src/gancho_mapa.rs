//! Mapa partilhado do gancho — porte de `src/comum/gancho_mapa.h`.
//!
//! Lógica pura: só o layout da struct partilhada via memória mapeada
//! (`Local\\C_ThemeGanchoMapa1`) entre o shell (64 bits) e o gancho
//! (32/64 bits). `#[repr(C)]` reproduz o layout do C++ exatamente
//! (`DWORD` + `LONG` + 3 × `wchar_t[520]`).

/// Nome do file mapping — `GANCHO_MAPA`.
pub const GANCHO_MAPA: &str = r"Local\C_ThemeGanchoMapa1";

/// `GanchoMapa` — o bloco partilhado. Os campos `wchar_t[520]` são
/// `u16[520]` (UTF-16, como no Windows); `gen` é volátil no C++
/// (`volatile LONG`) — quem lê/escreve deve usar acessos atómicos ou
/// `read_volatile`/`write_volatile`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GanchoMapa {
    /// Tamanho do bloco.
    pub tamanho: u32,
    /// Geração (incrementada a cada atualização).
    pub gen: i32,
    /// Caminho real do executável 64 bits (UTF-16, terminado em NUL).
    pub real64: [u16; 520],
    /// Caminho real do executável 32 bits (UTF-16, terminado em NUL).
    pub real32: [u16; 520],
    /// Caminho do gancho 32 bits (UTF-16, terminado em NUL).
    pub gancho32: [u16; 520],
}

impl Default for GanchoMapa {
    fn default() -> Self {
        GanchoMapa {
            tamanho: std::mem::size_of::<GanchoMapa>() as u32,
            gen: 0,
            real64: [0; 520],
            real32: [0; 520],
            gancho32: [0; 520],
        }
    }
}

impl GanchoMapa {
    /// Lê um dos campos UTF-16 até ao primeiro NUL, como `String`.
    /// Perdas (`from_utf16_lossy`) só acontecem com dados corrompidos.
    pub fn campo_str(campo: &[u16; 520]) -> String {
        let fim = campo.iter().position(|&c| c == 0).unwrap_or(campo.len());
        String::from_utf16_lossy(&campo[..fim])
    }

    /// Escreve `s` (UTF-16) num campo, truncado a 519 caracteres + NUL.
    pub fn set_campo(campo: &mut [u16; 520], s: &str) {
        let mut i = 0;
        for c in s.encode_utf16() {
            if i >= 519 {
                break;
            }
            campo[i] = c;
            i += 1;
        }
        campo[i] = 0;
    }

    /// `real64` como `String`.
    pub fn real64_str(&self) -> String {
        Self::campo_str(&self.real64)
    }

    /// `real32` como `String`.
    pub fn real32_str(&self) -> String {
        Self::campo_str(&self.real32)
    }

    /// `gancho32` como `String`.
    pub fn gancho32_str(&self) -> String {
        Self::campo_str(&self.gancho32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_igual_ao_cpp() {
        // 4 (DWORD) + 4 (LONG) + 3 * 520 * 2 (wchar_t) = 3128.
        assert_eq!(std::mem::size_of::<GanchoMapa>(), 3128);
        assert_eq!(std::mem::offset_of!(GanchoMapa, tamanho), 0);
        assert_eq!(std::mem::offset_of!(GanchoMapa, gen), 4);
        assert_eq!(std::mem::offset_of!(GanchoMapa, real64), 8);
        assert_eq!(std::mem::offset_of!(GanchoMapa, real32), 8 + 1040);
        assert_eq!(std::mem::offset_of!(GanchoMapa, gancho32), 8 + 2080);
        assert_eq!(GANCHO_MAPA, r"Local\C_ThemeGanchoMapa1");
    }

    #[test]
    fn campo_utf16_ida_e_volta() {
        let mut g = GanchoMapa::default();
        assert_eq!(g.tamanho, 3128);
        GanchoMapa::set_campo(&mut g.real64, "C:\\Apps\\C_ThemeShell.exe");
        assert_eq!(g.real64_str(), "C:\\Apps\\C_ThemeShell.exe");
        assert_eq!(g.real32_str(), "");
        // Trunca a 519 caracteres.
        let longo = "x".repeat(600);
        GanchoMapa::set_campo(&mut g.gancho32, &longo);
        assert_eq!(g.gancho32_str().len(), 519);
    }
}
