//! Pressão de memória — porte de `src/comum/pressao.h`.
//!
//! A classificação (`nivel`/`valor`) a partir de `livre` (fração de RAM
//! livre) e `commit` (fração do limite de commit usada) é lógica pura e
//! vive em [`calcular_pressao`]. A leitura dos contadores usa
//! `GlobalMemoryStatusEx` + `GetPerformanceInfo` (Win32) no alvo Windows;
//! noutros alvos [`medir_pressao`] é um stub `unimplemented!`.

/// `PressaoMemoria` — `valor` 0..=1 (0.06 mínimo), `nivel` 0 (ok), 1
/// (atenção) ou 2 (crítico), `livre` e `commit` como frações 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressaoMemoria {
    pub valor: f32,
    pub nivel: i32,
    pub livre: f64,
    pub commit: f64,
}

impl Default for PressaoMemoria {
    fn default() -> Self {
        PressaoMemoria {
            valor: 0.0,
            nivel: 0,
            livre: 1.0,
            commit: 0.0,
        }
    }
}

/// Classificação pura de `MedirPressao`, exatamente como no C++:
/// - crítico (2) se `livre < 0.05` ou `commit > 0.985` ou
///   (`commit > 0.95` e `livre < 0.25`);
/// - atenção (1) se `livre < 0.12` ou `commit > 0.88`;
/// - `valor = clamp(max((0.40 - livre)/0.40, (commit - 0.55)/0.45), 0.06, 1)`,
///   com piso 0.62 no nível 1, 0.86 no nível 2 e teto 0.58 no nível 0.
pub fn calcular_pressao(livre: f64, commit: f64) -> PressaoMemoria {
    let mut p = PressaoMemoria {
        livre,
        commit,
        ..PressaoMemoria::default()
    };
    let commit_critico = commit > 0.985 || (commit > 0.95 && livre < 0.25);
    p.nivel = if livre < 0.05 || commit_critico {
        2
    } else if livre < 0.12 || commit > 0.88 {
        1
    } else {
        0
    };
    let mut v = ((0.40 - livre) / 0.40).max((commit - 0.55) / 0.45) as f32;
    v = v.clamp(0.06, 1.0);
    if p.nivel == 1 {
        v = v.max(0.62);
    }
    if p.nivel == 2 {
        v = v.max(0.86);
    }
    if p.nivel == 0 {
        v = v.min(0.58);
    }
    p.valor = v;
    p
}

/// `MedirPressao()` — lê os contadores reais (Win32). Sem contadores
/// (falha da API ou RAM total 0) devolve o default, como o C++.
#[cfg(windows)]
pub fn medir_pressao() -> PressaoMemoria {
    use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    unsafe {
        let mut ms = MEMORYSTATUSEX::default();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms).is_err() || ms.ullTotalPhys == 0 {
            return PressaoMemoria::default();
        }
        let mut commit = 0.0f64;
        let mut pi = PERFORMANCE_INFORMATION::default();
        pi.cb = std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32;
        if GetPerformanceInfo(&mut pi, pi.cb).is_ok() && pi.CommitLimit != 0 {
            commit = pi.CommitTotal as f64 / pi.CommitLimit as f64;
        }
        calcular_pressao(
            ms.ullAvailPhys as f64 / ms.ullTotalPhys as f64,
            commit,
        )
    }
}

/// Fora do Windows não há `GlobalMemoryStatusEx`/`GetPerformanceInfo` —
/// stub (a classificação pura está em [`calcular_pressao`]).
#[cfg(not(windows))]
pub fn medir_pressao() -> PressaoMemoria {
    unimplemented!("Win32: MedirPressao (GlobalMemoryStatusEx/GetPerformanceInfo) — src/comum/pressao.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn niveis() {
        // Muita RAM livre, pouco commit: nível 0, valor com teto 0.58.
        let p = calcular_pressao(0.9, 0.1);
        assert_eq!(p.nivel, 0);
        assert!((p.valor - 0.06).abs() < 1e-6, "valor = {}", p.valor);
        // Livre 0.10 (< 0.12): nível 1, piso 0.62.
        let p = calcular_pressao(0.10, 0.5);
        assert_eq!(p.nivel, 1);
        assert!(p.valor >= 0.62, "valor = {}", p.valor);
        // Livre 0.04 (< 0.05): nível 2, piso 0.86.
        let p = calcular_pressao(0.04, 0.5);
        assert_eq!(p.nivel, 2);
        assert!(p.valor >= 0.86, "valor = {}", p.valor);
        // Commit 0.99: nível 2 por commit crítico.
        assert_eq!(calcular_pressao(0.5, 0.99).nivel, 2);
        // Commit 0.96 + livre 0.20: crítico pela combinação.
        assert_eq!(calcular_pressao(0.20, 0.96).nivel, 2);
        // Commit 0.96 + livre 0.30: só atenção (commit > 0.88).
        assert_eq!(calcular_pressao(0.30, 0.96).nivel, 1);
        // Commit 0.90: atenção.
        assert_eq!(calcular_pressao(0.5, 0.90).nivel, 1);
    }

    #[test]
    fn valor_limites() {
        // (0.40 - 0.30)/0.40 = 0.25, commit baixo: valor 0.25 no nível 0.
        let p = calcular_pressao(0.30, 0.5);
        assert_eq!(p.nivel, 0);
        assert!((p.valor - 0.25).abs() < 1e-6, "valor = {}", p.valor);
        // Commit alto empurra o valor para 1 (limitado).
        let p = calcular_pressao(0.9, 1.0);
        assert_eq!(p.nivel, 2);
        assert_eq!(p.valor, 1.0);
    }
}
