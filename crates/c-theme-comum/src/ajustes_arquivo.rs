//! Leitura/gravação de ficheiros de ajustes `chave=valor` — porte de
//! `src/comum/ajustes_arquivo.h` (namespace `ajarq`).
//!
//! Diferenças face ao original:
//! - O original trabalha com `std::wstring` (UTF-16) e `FILE*` com
//!   `ccs=UTF-8`. Aqui tudo é `String`/`&str` UTF-8.
//! - A lógica de parse/serialização vive em [`parse`] / [`serializar`],
//!   operando sobre `&str` (sem ficheiros), para ser testável e portátil.
//! - Os wrappers de ficheiro ([`ler_arquivo`], [`gravar_arquivo`],
//!   [`gravar_texto_arquivo`]) usam `std::fs` com escrita atómica via
//!   `.tmp` + rename — a intenção do C++ (`MoveFileExW` +
//!   `MOVEFILE_REPLACE_EXISTING`, com fallback para escrita direta em
//!   `Gravar`), sem as APIs Win32 (`MoveFileExW`/`DeleteFileW`/`Sleep`).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

/// Parse de texto `chave=valor`, com a semântica exata de `ajarq::Ler`:
/// - cada linha perde o `\r`/`\n` final (aqui: `str::lines`);
/// - retiram-se os espaços à direita (`' '`, não outros whitespace);
/// - linhas sem `'='` são ignoradas;
/// - linhas que começam por `'#'` são ignoradas (comentários);
/// - a divisão é no PRIMEIRO `'='`; a chave é o texto antes e o valor o
///   texto depois, sem mais trims;
/// - chaves repetidas: a última vence (atribuição em `std::map`).
pub fn parse(texto: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for linha in texto.lines() {
        // `lines()` já remove \r\n; o C++ (LerLinha) faz o mesmo.
        let s = linha.trim_end_matches(' ');
        let Some(eq) = s.find('=') else { continue };
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        out.insert(s[..eq].to_string(), s[eq + 1..].to_string());
    }
    out
}

/// Serialização — semântica de `ajarq::Gravar`: uma linha `chave=valor\n`
/// por entrada, ordenada por chave (ordem do `BTreeMap`, igual à do
/// `std::map` do original).
pub fn serializar(m: &BTreeMap<String, String>) -> String {
    let mut s = String::new();
    for (k, v) in m {
        s.push_str(k);
        s.push('=');
        s.push_str(v);
        s.push('\n');
    }
    s
}

/// `ajarq::Ler` — lê um ficheiro UTF-8 e faz parse. Devolve `Ok(None)` se o
/// ficheiro não existir (o C++ devolve `false` quando não consegue abrir).
pub fn ler_arquivo(path: &Path) -> io::Result<Option<BTreeMap<String, String>>> {
    match fs::read_to_string(path) {
        Ok(texto) => Ok(Some(parse(&texto))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Escrita atómica via `<path>.tmp` + rename, como `Gravar`/`GravarTexto`.
/// Em caso de falha do rename, faz fallback para escrita direta no destino
/// (o comportamento de `Gravar`; `GravarTexto` no original devolve `false`
/// nesse caso — ver [`gravar_texto_arquivo`]).
fn gravar_atomico(path: &Path, conteudo: &str, fallback_direto: bool) -> io::Result<()> {
    // O original usa simplesmente `path + ".tmp"`.
    let tmp = {
        let mut s = path.as_os_str().to_owned();
        s.push(".tmp");
        std::path::PathBuf::from(s)
    };
    fs::write(&tmp, conteudo)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            // `MoveFileExW` com retries no original; aqui tenta-se a escrita
            // direta como fallback de `Gravar`.
            let _ = fs::remove_file(&tmp);
            if fallback_direto {
                fs::write(path, conteudo)
            } else {
                Err(e)
            }
        }
    }
}

/// `ajarq::Gravar` — grava o mapa com escrita atómica e fallback direto.
pub fn gravar_arquivo(path: &Path, m: &BTreeMap<String, String>) -> io::Result<()> {
    gravar_atomico(path, &serializar(m), true)
}

/// `ajarq::GravarTexto` — grava texto livre com escrita atómica; sem
/// fallback direto (o original devolve `false` se o rename falhar).
pub fn gravar_texto_arquivo(path: &Path, texto: &str) -> io::Result<()> {
    gravar_atomico(path, texto, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basico_e_round_trip() {
        let texto = "tema=escuro\nvolume=80\nidioma=pt\n";
        let m = parse(texto);
        assert_eq!(m.get("tema").map(String::as_str), Some("escuro"));
        assert_eq!(m.get("volume").map(String::as_str), Some("80"));
        // A serialização sai ordenada por chave (BTreeMap, como std::map),
        // por isso o round-trip não preserva a ordem original das linhas.
        assert_eq!(serializar(&m), "idioma=pt\ntema=escuro\nvolume=80\n");
    }

    #[test]
    fn parse_ordenacao() {
        // BTreeMap ordena como std::map: a serialização sai ordenada
        // mesmo que a entrada não esteja.
        let m = parse("z=1\na=2\nm=3\n");
        assert_eq!(serializar(&m), "a=2\nm=3\nz=1\n");
    }

    #[test]
    fn parse_comentarios_e_sem_igual() {
        let m = parse("# comentario=ignorado\nchave=valor\nlinha sem igual\n#outro\n");
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("chave").map(String::as_str), Some("valor"));
    }

    #[test]
    fn parse_espacos_finais_e_valor_com_igual() {
        // Espaços à direita são retirados; '=' dentro do valor é preservado.
        let m = parse("chave=valor com espacos   \na=b=c\n");
        assert_eq!(m.get("chave").map(String::as_str), Some("valor com espacos"));
        assert_eq!(m.get("a").map(String::as_str), Some("b=c"));
    }

    #[test]
    fn parse_chave_repetida_ultima_vence() {
        let m = parse("k=1\nk=2\n");
        assert_eq!(m.get("k").map(String::as_str), Some("2"));
    }

    #[test]
    fn parse_linhas_vazias_e_crlf() {
        let m = parse("\r\nk=v\r\n\r\n");
        assert_eq!(m.len(), 1);
        assert_eq!(m.get("k").map(String::as_str), Some("v"));
    }

    #[test]
    fn round_trip_ficheiro() {
        let dir = std::env::temp_dir().join("c-theme-comum-teste-ajustes");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("ajustes.txt");
        let mut m = BTreeMap::new();
        m.insert("tema".to_string(), "claro".to_string());
        m.insert("volume".to_string(), "42".to_string());
        gravar_arquivo(&path, &m).unwrap();
        let lido = ler_arquivo(&path).unwrap().unwrap();
        assert_eq!(lido, m);
        // Ficheiro inexistente -> None.
        assert!(ler_arquivo(&dir.join("nao-existe.txt")).unwrap().is_none());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
    }
}
