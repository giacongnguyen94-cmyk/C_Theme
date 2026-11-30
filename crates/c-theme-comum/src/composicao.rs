//! Composição IME — porte de `src/comum/composicao.h`.
//!
//! A máquina de estados (`atual` + remover o texto composto do fim de
//! `texto`) é lógica pura ([`Composicao::tira`]/[`Composicao::compor`]/
//! [`Composicao::inicio`]/[`Composicao::fim`]). A leitura das strings de
//! composição usa IMM32 (`ImmGetContext`/`ImmGetCompositionStringW`) no
//! alvo Windows ([`Composicao::trata`]/[`Composicao::cancela`]); noutros
//! alvos são stubs `unimplemented!`.

/// `WM_IME_STARTCOMPOSITION` (0x010D).
pub const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
/// `WM_IME_ENDCOMPOSITION` (0x010E).
pub const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
/// `WM_IME_COMPOSITION` (0x010F).
pub const WM_IME_COMPOSITION: u32 = 0x010F;
/// `GCS_COMPSTR` (0x0008).
pub const GCS_COMPSTR: u32 = 0x0008;
/// `GCS_RESULTSTR` (0x0800).
pub const GCS_RESULTSTR: u32 = 0x0800;

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM};
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HWND(pub isize);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LPARAM(pub isize);

/// `Composicao` — texto de composição IME em curso (`atual`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Composicao {
    /// Texto composto atual (ainda não confirmado).
    pub atual: String,
}

impl Composicao {
    /// `Tira(texto)` — remove `atual` do fim de `texto` (se lá estiver)
    /// e limpa `atual`.
    pub fn tira(&mut self, texto: &mut String) {
        if !self.atual.is_empty()
            && texto.len() >= self.atual.len()
            && texto.ends_with(self.atual.as_str())
        {
            texto.truncate(texto.len() - self.atual.len());
        }
        self.atual.clear();
    }

    /// Núcleo puro do ramo `WM_IME_COMPOSITION` de `Trata`: remove o
    /// composto anterior, anexa `resultado` (se houver) e o novo composto
    /// `composto` (se houver), marcando-o como `atual`. Devolve `true`
    /// (`mudou`), como o C++.
    ///
    /// Nota: o C++ trabalha com `std::wstring` (UTF-16); aqui as strings
    /// são UTF-8 — `ends_with`/slices são por bytes UTF-8, mas como o
    /// corte é sempre numa fronteira de `atual`, o resultado é idêntico.
    pub fn compor(
        &mut self,
        texto: &mut String,
        resultado: &str,
        composto: Option<&str>,
    ) -> bool {
        self.tira(texto);
        texto.push_str(resultado);
        if let Some(c) = composto {
            self.atual = c.to_string();
            texto.push_str(&self.atual);
        }
        true
    }

    /// Ramo `WM_IME_STARTCOMPOSITION` de `Trata`: limpa `atual`.
    /// Devolve `true` (mensagem tratada).
    pub fn inicio(&mut self) -> bool {
        self.atual.clear();
        true
    }

    /// Ramo `WM_IME_ENDCOMPOSITION` de `Trata`: remove o composto de
    /// `texto` se ainda lá estiver. Devolve `mudou`.
    pub fn fim(&mut self, texto: &mut String) -> bool {
        if self.atual.is_empty() {
            return true;
        }
        self.tira(texto);
        true
    }

    /// `Trata(h, m, l, texto, mudou)` completo (Win32): lê as strings de
    /// composição via IMM32 e aplica o núcleo puro. Devolve
    /// `(tratada, mudou)`.
    #[cfg(windows)]
    pub fn trata(&mut self, h: HWND, m: u32, l: LPARAM, texto: &mut String) -> (bool, bool) {
        use windows::Win32::UI::Input::Ime::{
            ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, GCS_COMPSTR as GCS_C,
            GCS_RESULTSTR as GCS_R, IME_COMPOSITION_STRING,
        };
        if m == WM_IME_STARTCOMPOSITION {
            return (self.inicio(), false);
        }
        if m == WM_IME_ENDCOMPOSITION {
            let mudou = !self.atual.is_empty();
            self.fim(texto);
            return (true, mudou);
        }
        if m != WM_IME_COMPOSITION {
            return (false, false);
        }
        unsafe {
            let c = ImmGetContext(h);
            if c.is_invalid() {
                return (false, false);
            }
            let ler = |k: IME_COMPOSITION_STRING| -> String {
                let n = ImmGetCompositionStringW(c, k, None, 0);
                if n > 0 {
                    let mut buf = vec![0u16; (n as usize) / 2];
                    ImmGetCompositionStringW(c, k, Some(buf.as_mut_ptr() as *mut core::ffi::c_void), n as u32);
                    String::from_utf16_lossy(&buf)
                } else {
                    String::new()
                }
            };
            let flags = l.0 as u32;
            let resultado = if flags & GCS_RESULTSTR != 0 {
                ler(GCS_R)
            } else {
                String::new()
            };
            let composto = if flags & GCS_COMPSTR != 0 {
                Some(ler(GCS_C))
            } else {
                None
            };
            let _ = ImmReleaseContext(h, c);
            let mudou = self.compor(texto, &resultado, composto.as_deref());
            (true, mudou)
        }
    }

    /// `Trata` fora do Windows: sem IMM32.
    #[cfg(not(windows))]
    pub fn trata(&mut self, _h: HWND, _m: u32, _l: LPARAM, _texto: &mut String) -> (bool, bool) {
        unimplemented!("Win32: Composicao::Trata (ImmGetContext/ImmGetCompositionStringW) — src/comum/composicao.h");
    }

    /// `Cancela(h, texto)` (Win32): remove o composto e cancela-o no IME
    /// (`ImmNotifyIME(NI_COMPOSITIONSTR, CPS_CANCEL)`).
    #[cfg(windows)]
    pub fn cancela(&mut self, h: HWND, texto: &mut String) {
        use windows::Win32::UI::Input::Ime::{
            ImmGetContext, ImmNotifyIME, ImmReleaseContext, CPS_CANCEL, NI_COMPOSITIONSTR,
        };
        if self.atual.is_empty() {
            return;
        }
        self.tira(texto);
        unsafe {
            let c = ImmGetContext(h);
            if !c.is_invalid() {
                let _ = ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
                let _ = ImmReleaseContext(h, c);
            }
        }
    }

    /// `Cancela` fora do Windows: sem IMM32.
    #[cfg(not(windows))]
    pub fn cancela(&mut self, _h: HWND, _texto: &mut String) {
        unimplemented!("Win32: Composicao::Cancela (ImmNotifyIME) — src/comum/composicao.h");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tira_so_o_sufixo() {
        let mut c = Composicao { atual: "か".into() };
        let mut t = "abcか".to_string();
        c.tira(&mut t);
        assert_eq!(t, "abc");
        assert!(c.atual.is_empty());
        // `atual` a meio do texto não é removido.
        let mut c = Composicao { atual: "か".into() };
        let mut t = "かabc".to_string();
        c.tira(&mut t);
        assert_eq!(t, "かabc");
        assert!(c.atual.is_empty());
        // Texto mais curto que `atual`: nada a remover.
        let mut c = Composicao { atual: "abcdef".into() };
        let mut t = "ab".to_string();
        c.tira(&mut t);
        assert_eq!(t, "ab");
    }

    #[test]
    fn fluxo_composicao() {
        let mut c = Composicao::default();
        let mut t = "Olá ".to_string();
        // START limpa.
        assert!(c.inicio());
        // COMPSTR "に" — aparece no fim do texto.
        assert!(c.compor(&mut t, "", Some("に")));
        assert_eq!(t, "Olá に");
        // Novo COMPSTR substitui o anterior.
        assert!(c.compor(&mut t, "", Some("にほ")));
        assert_eq!(t, "Olá にほ");
        // RESULTSTR confirma: o composto sai e o resultado entra.
        c.compor(&mut t, "にほん", None);
        assert_eq!(t, "Olá にほん");
        assert!(c.atual.is_empty());
        // END sem composto: nada a remover.
        assert!(c.fim(&mut t));
        assert_eq!(t, "Olá にほん");
    }

    #[test]
    fn fim_remove_composto() {
        let mut c = Composicao::default();
        let mut t = "ab".to_string();
        c.compor(&mut t, "", Some("xy"));
        assert_eq!(t, "abxy");
        assert!(c.fim(&mut t));
        assert_eq!(t, "ab");
        assert!(c.atual.is_empty());
    }
}
