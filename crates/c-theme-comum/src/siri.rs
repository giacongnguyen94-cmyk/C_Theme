//! Siri — porte de `src/comum/siri.h` (400 linhas).
//!
//! Cliente de IA (Gemini, OpenAI, Anthropic, Ollama, Groq, …) e
//! CLIs locais (Codex, Claude Code). A tabela de provedores, o
//! escape/leitura JSON mínima (`jstr`/`jle`), a construção dos
//! corpos de pedido, a filtragem de modelos e as instruções são
//! lógica pura. O HTTP usa WinHttp real, as chaves usam DPAPI real
//! (`CryptProtectData`/`CryptUnprotectData`) e os CLIs usam um job
//! object com pipes (Win32 real). Noutros alvos são stubs
//! `unimplemented!`.

use std::path::PathBuf;

/// Formato da API do provedor (`Formato`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formato {
    Nada,
    Gemini,
    OpenAI,
    Anthropic,
    Ollama,
    Cli,
}

/// Um provedor de IA (`Provedor`).
#[derive(Debug, Clone, Copy)]
pub struct Provedor {
    /// Nome apresentado.
    pub nome: &'static str,
    /// Formato da API.
    pub fmt: Formato,
    /// Anfitrião (vazio para CLI local).
    pub host: &'static str,
    /// Caminho do pedido de geração.
    pub caminho: &'static str,
    /// Caminho da lista de modelos.
    pub caminho_modelos: &'static str,
    /// Porta (443 = HTTPS).
    pub porta: u16,
    /// Precisa de chave de API?
    pub precisa_chave: bool,
    /// Modelo preferido.
    pub preferido: &'static str,
    /// Modelos conhecidos.
    pub modelos: &'static [&'static str],
    /// Site do provedor.
    pub site: &'static str,
    /// Comando CLI (só quando `fmt == Cli`).
    pub cli: &'static str,
}

/// A tabela de provedores — `Provedores()` do C++, na mesma ordem.
pub fn provedores() -> [Provedor; 13] {
    [
        Provedor {
            nome: "Desligada",
            fmt: Formato::Nada,
            host: "",
            caminho: "",
            caminho_modelos: "",
            porta: 0,
            precisa_chave: false,
            preferido: "",
            modelos: &[],
            site: "",
            cli: "",
        },
        Provedor {
            nome: "Google Gemini",
            fmt: Formato::Gemini,
            host: "generativelanguage.googleapis.com",
            caminho: "/v1beta/models/{m}:generateContent",
            caminho_modelos: "/v1beta/models",
            porta: 443,
            precisa_chave: true,
            preferido: "gemini-flash-latest",
            modelos: &[
                "gemini-flash-latest",
                "gemini-3.8-flash",
                "gemini-flash-lite-latest",
                "gemini-pro-latest",
            ],
            site: "https://aistudio.google.com/apikey",
            cli: "",
        },
        Provedor {
            nome: "Groq",
            fmt: Formato::OpenAI,
            host: "api.groq.com",
            caminho: "/openai/v1/chat/completions",
            caminho_modelos: "/openai/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "llama-3.3-70b-versatile",
            modelos: &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
            site: "https://console.groq.com/keys",
            cli: "",
        },
        Provedor {
            nome: "OpenAI",
            fmt: Formato::OpenAI,
            host: "api.openai.com",
            caminho: "/v1/chat/completions",
            caminho_modelos: "/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "gpt-5-mini",
            modelos: &["gpt-5-mini", "gpt-5", "gpt-4o-mini"],
            site: "https://platform.openai.com/api-keys",
            cli: "",
        },
        Provedor {
            nome: "Ollama",
            fmt: Formato::Ollama,
            host: "localhost",
            caminho: "/api/chat",
            caminho_modelos: "/api/tags",
            porta: 11434,
            precisa_chave: false,
            preferido: "llama3.1",
            modelos: &["llama3.1", "qwen2.5", "mistral"],
            site: "https://ollama.com",
            cli: "",
        },
        Provedor {
            nome: "Anthropic Claude",
            fmt: Formato::Anthropic,
            host: "api.anthropic.com",
            caminho: "/v1/messages",
            caminho_modelos: "/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "claude-sonnet-4-5",
            modelos: &["claude-sonnet-4-5", "claude-opus-4-1", "claude-haiku-3-5"],
            site: "https://console.anthropic.com/settings/keys",
            cli: "",
        },
        Provedor {
            nome: "OpenRouter",
            fmt: Formato::OpenAI,
            host: "openrouter.ai",
            caminho: "/api/v1/chat/completions",
            caminho_modelos: "/api/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "openai/gpt-5-mini",
            modelos: &["openai/gpt-5-mini", "anthropic/claude-sonnet-4-5"],
            site: "https://openrouter.ai/keys",
            cli: "",
        },
        Provedor {
            nome: "Mistral",
            fmt: Formato::OpenAI,
            host: "api.mistral.ai",
            caminho: "/v1/chat/completions",
            caminho_modelos: "/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "mistral-medium-latest",
            modelos: &["mistral-medium-latest", "mistral-small-latest"],
            site: "https://console.mistral.ai/api-keys",
            cli: "",
        },
        Provedor {
            nome: "DeepSeek",
            fmt: Formato::OpenAI,
            host: "api.deepseek.com",
            caminho: "/v1/chat/completions",
            caminho_modelos: "/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "deepseek-chat",
            modelos: &["deepseek-chat", "deepseek-reasoner"],
            site: "https://platform.deepseek.com/api_keys",
            cli: "",
        },
        Provedor {
            nome: "xAI Grok",
            fmt: Formato::OpenAI,
            host: "api.x.ai",
            caminho: "/v1/chat/completions",
            caminho_modelos: "/v1/models",
            porta: 443,
            precisa_chave: true,
            preferido: "grok-4",
            modelos: &["grok-4", "grok-3-mini"],
            site: "https://console.x.ai",
            cli: "",
        },
        Provedor {
            nome: "LM Studio",
            fmt: Formato::OpenAI,
            host: "localhost",
            caminho: "/v1/chat/completions",
            caminho_modelos: "/v1/models",
            porta: 1234,
            precisa_chave: false,
            preferido: "",
            modelos: &[],
            site: "https://lmstudio.ai",
            cli: "",
        },
        Provedor {
            nome: "Codex (local)",
            fmt: Formato::Cli,
            host: "",
            caminho: "",
            caminho_modelos: "",
            porta: 0,
            precisa_chave: false,
            preferido: "",
            modelos: &[],
            site: "",
            cli: "codex exec --skip-git-repo-check --sandbox read-only --color never --output-last-message ultima.txt -",
        },
        Provedor {
            nome: "Claude Code (local)",
            fmt: Formato::Cli,
            host: "",
            caminho: "",
            caminho_modelos: "",
            porta: 0,
            precisa_chave: false,
            preferido: "",
            modelos: &[],
            site: "",
            cli: "claude -p",
        },
    ]
}

/// `ChaveMascarada(k)` — "••••" + últimos 4 caracteres.
pub fn chave_mascarada(k: &str) -> String {
    let ultimos: String = k.chars().rev().take(4).collect::<String>().chars().rev().collect();
    format!("••••{}", ultimos)
}

/// `Utf8(wide)` — UTF-16 → UTF-8 (com perda, como o C++).
pub fn utf8(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide)
}

/// `Wide(s)` — UTF-8 → UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `JStr(s)` — escape JSON de uma string.
pub fn jstr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// `JLe(s, chave, de)` — leitor mínimo de um campo string JSON:
/// procura `"chave"` a partir de `de`, salta espaços, `:`, `"`, lê
/// os escapes (incluindo `\uXXXX`) e devolve `(valor, fim)` — o
/// índice a seguir à aspa de fecho. `\r` é ignorado dentro do valor.
pub fn jle(s: &str, chave: &str, de: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let alvo = format!("\"{}\"", chave);
    let mut i = de;
    loop {
        // Procura o nome do campo (comparação por bytes para não
        // cortar um carácter UTF-8 a meio).
        let mut j = i;
        let mut achou = None;
        while j + alvo.len() <= b.len() {
            if &b[j..j + alvo.len()] == alvo.as_bytes() {
                achou = Some(j);
                break;
            }
            j += 1;
        }
        let pos = achou?;
        let mut k = pos + alvo.len();
        while k < b.len() && (b[k] == b' ' || b[k] == b'\t' || b[k] == b'\n' || b[k] == b'\r') {
            k += 1;
        }
        if k >= b.len() || b[k] != b':' {
            i = pos + 1;
            continue;
        }
        k += 1;
        while k < b.len() && (b[k] == b' ' || b[k] == b'\t' || b[k] == b'\n' || b[k] == b'\r') {
            k += 1;
        }
        if k >= b.len() || b[k] != b'"' {
            i = pos + 1;
            continue;
        }
        k += 1;
        let mut out = String::new();
        let mut k2 = k;
        while k2 < b.len() {
            match b[k2] {
                b'"' => return Some((out, k2 + 1)),
                b'\\' => {
                    k2 += 1;
                    if k2 >= b.len() {
                        break;
                    }
                    match b[k2] {
                        b'n' => out.push('\n'),
                        b'r' => {}
                        b't' => out.push('\t'),
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'u' => {
                            let hex = s.get(k2 + 1..k2 + 5)?;
                            let cp = u32::from_str_radix(hex, 16).ok()?;
                            // Par substituto UTF-16.
                            if (0xD800..0xDC00).contains(&cp) {
                                if s.get(k2 + 5..k2 + 7) == Some("\\u") {
                                    let hex2 = s.get(k2 + 7..k2 + 11)?;
                                    let lo = u32::from_str_radix(hex2, 16).ok()?;
                                    let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                    k2 += 10;
                                } else {
                                    out.push('\u{FFFD}');
                                    k2 += 4;
                                }
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                                k2 += 4;
                            }
                        }
                        _ => {}
                    }
                    k2 += 1;
                }
                _ => {
                    // Copia o carácter UTF-8 completo.
                    let resto = &s[k2..];
                    let c = resto.chars().next()?;
                    out.push(c);
                    k2 += c.len_utf8();
                }
            }
        }
        return None;
    }
}

/// `ErroDoServico(corpo)` — extrai a mensagem de erro de um corpo
/// JSON: quando `"error"` é uma string devolve-a; quando é um
/// objecto, devolve a sua `"message"`.
pub fn erro_do_servico(corpo: &str) -> Option<String> {
    let pos = corpo.find("\"error\"")?;
    if let Some((m, _)) = jle(corpo, "error", pos) {
        if !m.is_empty() {
            return Some(m);
        }
    }
    if let Some((m, _)) = jle(corpo, "message", pos) {
        if !m.is_empty() {
            return Some(m);
        }
    }
    None
}

/// `Cabecalhos(pv, chave)` — cabeçalhos HTTP do pedido.
pub fn cabecalhos(pv: &Provedor, chave: &str) -> Vec<(String, String)> {
    let mut h = vec![("Content-Type".to_string(), "application/json".to_string())];
    match pv.fmt {
        Formato::Gemini => {
            h.push(("x-goog-api-key".to_string(), chave.to_string()));
        }
        Formato::Anthropic => {
            h.push(("x-api-key".to_string(), chave.to_string()));
            h.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
        }
        _ => {
            if !chave.is_empty() {
                h.push(("Authorization".to_string(), format!("Bearer {}", chave)));
            }
        }
    }
    h
}

/// `CorpoRequisicao(fmt, modelo, sistema, pedido)` — corpo JSON do
/// pedido de geração.
pub fn corpo_requisicao(fmt: Formato, modelo: &str, sistema: &str, pedido: &str) -> String {
    match fmt {
        Formato::Gemini => format!(
            "{{\"systemInstruction\":{{\"parts\":[{{\"text\":\"{}\"}}]}},\"contents\":[{{\"parts\":[{{\"text\":\"{}\"}}]}}]}}",
            jstr(sistema),
            jstr(pedido)
        ),
        Formato::Anthropic => format!(
            "{{\"model\":\"{}\",\"max_tokens\":4096,\"system\":\"{}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
            jstr(modelo),
            jstr(sistema),
            jstr(pedido)
        ),
        Formato::Ollama => format!(
            "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"system\",\"content\":\"{}\"}},{{\"role\":\"user\",\"content\":\"{}\"}}],\"stream\":false}}",
            jstr(modelo),
            jstr(sistema),
            jstr(pedido)
        ),
        _ => format!(
            "{{\"model\":\"{}\",\"messages\":[{{\"role\":\"system\",\"content\":\"{}\"}},{{\"role\":\"user\",\"content\":\"{}\"}}]}}",
            jstr(modelo),
            jstr(sistema),
            jstr(pedido)
        ),
    }
}

/// `PrecisaTrocarModelo(status, erro)` — o erro indica que o modelo
/// não existe ou a quota esgotou (trocar de modelo e tentar de novo).
pub fn precisa_trocar_modelo(status: u16, erro: &str) -> bool {
    let e = erro.to_lowercase();
    if status == 429 {
        return e.contains("quota");
    }
    if status == 400 || status == 404 {
        return e.contains("not found")
            || e.contains("no longer")
            || e.contains("does not exist")
            || e.contains("model");
    }
    false
}

/// Modelos a excluir da lista (`FiltrarModelos`).
pub const EXCLUIR_MODELO: &[&str] = &[
    "embed", "whisper", "tts", "dall-e", "image", "audio", "realtime", "moderation",
    "transcribe", "search", "aqa", "imagen", "veo", "guard", "vision-", "computer-use",
    "native-audio", "live", "robotics", "banana", "customtools",
];

/// `FiltrarModelos(modelos, prov_idx, preferido)` — exclui modelos
/// não conversacionais, exige `gemini|gemma` no Gemini e o prefixo
/// `gpt|o|chatgpt` no OpenAI (índice 3), remove duplicados, ordena
/// de forma descendente e põe o preferido em primeiro (salvo se for
/// uma variante lite/preview/exp/thinking).
pub fn filtrar_modelos(modelos: &[String], prov_idx: usize, preferido: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in modelos {
        let baixo = m.to_lowercase();
        if EXCLUIR_MODELO.iter().any(|x| baixo.contains(x)) {
            continue;
        }
        if prov_idx == 1 && !(baixo.contains("gemini") || baixo.contains("gemma")) {
            continue;
        }
        if prov_idx == 3
            && !(baixo.starts_with("gpt") || baixo.starts_with('o') || baixo.starts_with("chatgpt"))
        {
            continue;
        }
        if !out.contains(m) {
            out.push(m.clone());
        }
    }
    out.sort_by(|a, b| b.cmp(a));
    if !preferido.is_empty() {
        let pb = preferido.to_lowercase();
        if !pb.contains("lite") && !pb.contains("preview") && !pb.contains("exp") && !pb.contains("thinking") {
            if let Some(i) = out.iter().position(|m| m == preferido) {
                let p = out.remove(i);
                out.insert(0, p);
            }
        }
    }
    out
}

/// `%APPDATA%\Shell\siri-instrucoes.txt`.
pub fn arquivo_instrucoes() -> PathBuf {
    crate::app2d::data_path("siri-instrucoes.txt")
}

/// `Instrucoes()` — lê as instruções do utilizador (linhas `#` e o
/// BOM são ignorados; limite de 8000 caracteres; espaços cortados).
pub fn instrucoes() -> String {
    match std::fs::read_to_string(arquivo_instrucoes()) {
        Ok(t) => {
            let t = t.strip_prefix('\u{FEFF}').unwrap_or(&t);
            let mut out = String::new();
            for l in t.lines() {
                if l.trim_start().starts_with('#') {
                    continue;
                }
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(l);
                if out.len() >= 8000 {
                    break;
                }
            }
            out.trim().to_string()
        }
        Err(_) => String::new(),
    }
}

/// `ComInstrucoes(sistema)` — sistema + instruções do utilizador.
pub fn com_instrucoes(sistema: &str) -> String {
    let inst = instrucoes();
    if inst.is_empty() {
        sistema.to_string()
    } else {
        format!("{}\n\n{}", sistema, inst)
    }
}

// ---------------------------------------------------------------------------
// Chaves (DPAPI), HTTP (WinHttp) e CLI (job object) — só no Windows
// ---------------------------------------------------------------------------

/// Resultado de `gera`.
#[derive(Debug, Clone, Default)]
pub struct Gerado {
    /// Texto da resposta.
    pub texto: String,
    /// Mensagem de erro (quando `erro != 0`).
    pub msg: String,
    /// 0 = ok; 1 = provedor inválido; 2 = sem chave; 3 = sem
    /// ligação; 4 = erro HTTP; 5 = falha do CLI.
    pub erro: i32,
}

/// `ArquivoChave(prov)` — `%APPDATA%\Shell\siri-chave.bin` (prov 0)
/// ou `siri-chave-{prov}.bin`.
#[cfg(windows)]
pub fn arquivo_chave(prov: usize) -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_RoamingAppData, KF_FLAG_DEFAULT};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KF_FLAG_DEFAULT, None) {
            if !p.is_null() {
                let mut len = 0usize;
                while *p.0.add(len) != 0 {
                    len += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.0, len));
                CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
                let nome = if prov == 0 {
                    "siri-chave.bin".to_string()
                } else {
                    format!("siri-chave-{}.bin", prov)
                };
                return PathBuf::from(s).join("Shell").join(nome);
            }
        }
    }
    crate::app2d::data_path("siri-chave.bin")
}

/// `ArquivoChave` fora do Windows: caminho de dados portátil.
#[cfg(not(windows))]
pub fn arquivo_chave(_prov: usize) -> PathBuf {
    crate::app2d::data_path("siri-chave.bin")
}

/// `GravaChave(prov, chave)` — DPAPI (`CryptProtectData`,
/// "C_Theme Siri", `CRYPTPROTECT_UI_FORBIDDEN`); chave vazia
/// apaga o ficheiro.
#[cfg(windows)]
pub fn grava_chave(prov: usize, chave: &str) -> bool {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };
    use windows::core::w;
    let caminho = arquivo_chave(prov);
    if chave.is_empty() {
        let _ = std::fs::remove_file(&caminho);
        return true;
    }
    unsafe {
        let dados = chave.as_bytes();
        let entrada = CRYPT_INTEGER_BLOB {
            cbData: dados.len() as u32,
            pbData: dados.as_ptr() as *mut u8,
        };
        let mut saida = CRYPT_INTEGER_BLOB::default();
        let desc = w!("C_Theme Siri");
        if CryptProtectData(
            &entrada,
            desc,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut saida,
        )
        .is_err()
        {
            return false;
        }
        let bytes = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize);
        let ok = std::fs::write(&caminho, bytes).is_ok();
        let _ = LocalFree(HLOCAL(saida.pbData as *mut core::ffi::c_void));
        ok
    }
}

/// `GravaChave` fora do Windows: sem DPAPI.
#[cfg(not(windows))]
pub fn grava_chave(_prov: usize, _chave: &str) -> bool {
    unimplemented!("Win32/DPAPI: siri::GravaChave (CryptProtectData) — src/comum/siri.h");
}

/// `LeChave(prov)` — lê e desencripta a chave (DPAPI).
#[cfg(windows)]
pub fn le_chave(prov: usize) -> String {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
    };
    let caminho = arquivo_chave(prov);
    let dados = match std::fs::read(&caminho) {
        Ok(d) if d.len() < 65536 => d,
        _ => return String::new(),
    };
    unsafe {
        let entrada = CRYPT_INTEGER_BLOB {
            cbData: dados.len() as u32,
            pbData: dados.as_ptr() as *mut u8,
        };
        let mut saida = CRYPT_INTEGER_BLOB::default();
        if CryptUnprotectData(&entrada, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida)
            .is_err()
        {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize);
        let s = String::from_utf8_lossy(bytes).into_owned();
        let _ = LocalFree(HLOCAL(saida.pbData as *mut core::ffi::c_void));
        s
    }
}

/// `LeChave` fora do Windows: sem DPAPI.
#[cfg(not(windows))]
pub fn le_chave(_prov: usize) -> String {
    unimplemented!("Win32/DPAPI: siri::LeChave (CryptUnprotectData) — src/comum/siri.h");
}

/// `Http(pv, metodo, caminho, cabecalhos, corpo, espera_ms)` —
/// pedido WinHttp. Devolve `(status, corpo)` ou o `GetLastError`.
#[cfg(windows)]
pub fn http(
    pv: &Provedor,
    metodo: &str,
    caminho: &str,
    cabecalhos: &[(String, String)],
    corpo: &str,
    espera_ms: i32,
) -> Result<(u16, String), u32> {
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
        WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    };
    use windows::core::{w, PCWSTR};
    unsafe {
        let sessao = WinHttpOpen(
            w!("C_Theme-Siri/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if sessao.is_null() {
            return Err(GetLastError().0);
        }
        let erro = |sessao: *mut core::ffi::c_void| -> u32 {
            let e = GetLastError().0;
            let _ = WinHttpCloseHandle(sessao);
            e
        };
        let host: Vec<u16> = pv.host.encode_utf16().chain(std::iter::once(0)).collect();
        let conexao = WinHttpConnect(sessao, PCWSTR(host.as_ptr()), pv.porta, 0);
        if conexao.is_null() {
            return Err(erro(sessao));
        }
        let verbo: Vec<u16> = metodo.encode_utf16().chain(std::iter::once(0)).collect();
        let alvo: Vec<u16> = caminho.encode_utf16().chain(std::iter::once(0)).collect();
        let flags = if pv.porta == 443 { WINHTTP_FLAG_SECURE } else {
            windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let req = WinHttpOpenRequest(
            conexao,
            PCWSTR(verbo.as_ptr()),
            PCWSTR(alvo.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if req.is_null() {
            let _ = WinHttpCloseHandle(conexao);
            return Err(erro(sessao));
        }
        let _ = WinHttpSetTimeouts(req, 10000, 10000, 15000, espera_ms);
        let mut cab_txt = String::new();
        for (k, v) in cabecalhos {
            cab_txt.push_str(&format!("{}: {}\r\n", k, v));
        }
        let cab_w: Vec<u16> = cab_txt.encode_utf16().collect();
        let corpo_b = corpo.as_bytes();
        let r = WinHttpSendRequest(
            req,
            Some(&cab_w),
            if corpo_b.is_empty() { None } else { Some(corpo_b.as_ptr() as *const core::ffi::c_void) },
            corpo_b.len() as u32,
            corpo_b.len() as u32,
            0,
        );
        if r.is_err() {
            let e = GetLastError().0;
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conexao);
            let _ = WinHttpCloseHandle(sessao);
            return Err(e);
        }
        if WinHttpReceiveResponse(req, std::ptr::null_mut()).is_err() {
            let e = GetLastError().0;
            let _ = WinHttpCloseHandle(req);
            let _ = WinHttpCloseHandle(conexao);
            let _ = WinHttpCloseHandle(sessao);
            return Err(e);
        }
        let mut status: u32 = 0;
        let mut tam = 4u32;
        let mut idx = 0u32;
        let _ = WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut core::ffi::c_void),
            &mut tam,
            &mut idx,
        );
        let mut saida = Vec::new();
        loop {
            let mut disp: u32 = 0;
            if WinHttpQueryDataAvailable(req, &mut disp).is_err() || disp == 0 {
                break;
            }
            let mut buf = vec![0u8; disp as usize];
            let mut lidos: u32 = 0;
            if WinHttpReadData(req, buf.as_mut_ptr() as *mut core::ffi::c_void, disp, &mut lidos).is_err() {
                break;
            }
            saida.extend_from_slice(&buf[..lidos as usize]);
            if saida.len() > 8 * 1024 * 1024 {
                break;
            }
        }
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conexao);
        let _ = WinHttpCloseHandle(sessao);
        Ok((status as u16, String::from_utf8_lossy(&saida).into_owned()))
    }
}

/// `Http` fora do Windows: sem WinHttp.
#[cfg(not(windows))]
pub fn http(
    _pv: &Provedor,
    _metodo: &str,
    _caminho: &str,
    _cabecalhos: &[(String, String)],
    _corpo: &str,
    _espera_ms: i32,
) -> Result<(u16, String), u32> {
    unimplemented!("Win32/WinHttp: siri::Http — src/comum/siri.h");
}

/// `ListaModelos(p, erro)` — lista de modelos do provedor.
#[cfg(windows)]
pub fn lista_modelos(p: usize, erro: &mut String) -> Vec<String> {
    let lista = provedores();
    let Some(pv) = lista.get(p) else {
        *erro = "Provedor inválido".to_string();
        return Vec::new();
    };
    if pv.fmt == Formato::Cli {
        if pv.preferido.is_empty() {
            return Vec::new();
        }
        return vec![pv.preferido.to_string()];
    }
    if pv.fmt == Formato::Nada || pv.caminho_modelos.is_empty() {
        return Vec::new();
    }
    let chave = le_chave(p);
    let cab = cabecalhos(pv, &chave);
    let (status, corpo) = match http(pv, "GET", pv.caminho_modelos, &cab, "", 15000) {
        Ok(r) => r,
        Err(e) => {
            *erro = format!("Sem ligação ({})", e);
            return Vec::new();
        }
    };
    if status != 200 {
        *erro = erro_do_servico(&corpo).unwrap_or_else(|| format!("HTTP {}", status));
        return Vec::new();
    }
    // Extrai todos os "id" (OpenAI/Gemini) ou "name" (Ollama).
    let mut ids = Vec::new();
    let mut de = 0;
    while let Some((id, fim)) = jle(&corpo, "id", de) {
        ids.push(id);
        de = fim;
    }
    if ids.is_empty() {
        let mut de = 0;
        while let Some((id, fim)) = jle(&corpo, "name", de) {
            // Ollama: "name": "llama3.1:latest" → tira o ":latest".
            let base = id.split(':').next().unwrap_or(&id).to_string();
            ids.push(base);
            de = fim;
        }
    }
    // Gemini devolve "models/gemini-..." — tira o prefixo.
    let ids: Vec<String> = ids
        .iter()
        .map(|m| m.strip_prefix("models/").unwrap_or(m).to_string())
        .collect();
    filtrar_modelos(&ids, p, pv.preferido)
}

/// `ListaModelos` fora do Windows: sem WinHttp.
#[cfg(not(windows))]
pub fn lista_modelos(_p: usize, _erro: &mut String) -> Vec<String> {
    unimplemented!("Win32/WinHttp: siri::ListaModelos — src/comum/siri.h");
}

/// Extrai o texto da resposta JSON de geração, por formato.
fn extrair_texto(fmt: Formato, corpo: &str) -> Option<String> {
    match fmt {
        Formato::Gemini => {
            let pos = corpo.find("\"candidates\"")?;
            jle(corpo, "text", pos).map(|(t, _)| t)
        }
        Formato::Anthropic => {
            let pos = corpo.find("\"content\"")?;
            jle(corpo, "text", pos).map(|(t, _)| t)
        }
        _ => {
            let pos = corpo.find("\"message\"")?;
            jle(corpo, "content", pos).map(|(t, _)| t)
        }
    }
}

/// `Gera(p, modelo, sistema, pedido)` — gera uma resposta.
#[cfg(windows)]
pub fn gera(p: usize, modelo: &str, sistema: &str, pedido: &str) -> Gerado {
    let lista = provedores();
    let Some(pv) = lista.get(p) else {
        return Gerado { texto: String::new(), msg: "Provedor inválido".to_string(), erro: 1 };
    };
    if pv.fmt == Formato::Nada {
        return Gerado { texto: String::new(), msg: "Siri desligada".to_string(), erro: 1 };
    }
    let sistema = com_instrucoes(sistema);
    if pv.fmt == Formato::Cli {
        let dir = std::env::temp_dir().join("C_Theme-Siri");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_file(dir.join("ultima.txt"));
        match roda_cli(pv.cli, pedido, &|| false) {
            Some(t) if !t.trim().is_empty() => {
                return Gerado { texto: t.trim().to_string(), msg: String::new(), erro: 0 };
            }
            _ => {
                return Gerado { texto: String::new(), msg: "Falha do CLI".to_string(), erro: 5 };
            }
        }
    }
    let chave = if pv.precisa_chave { le_chave(p) } else { String::new() };
    if pv.precisa_chave && chave.is_empty() {
        return Gerado { texto: String::new(), msg: "Sem chave de API".to_string(), erro: 2 };
    }
    let mut modelo_atual = if modelo.is_empty() { pv.preferido.to_string() } else { modelo.to_string() };
    let cab = cabecalhos(pv, &chave);
    for _tentativa in 0..3 {
        let caminho = pv.caminho.replace("{m}", &modelo_atual);
        let corpo = corpo_requisicao(pv.fmt, &modelo_atual, &sistema, pedido);
        let (status, resp) = match http(pv, "POST", &caminho, &cab, &corpo, 60000) {
            Ok(r) => r,
            Err(e) => {
                return Gerado { texto: String::new(), msg: format!("Sem ligação ({})", e), erro: 3 };
            }
        };
        if status == 200 {
            if let Some(t) = extrair_texto(pv.fmt, &resp) {
                return Gerado { texto: t, msg: String::new(), erro: 0 };
            }
            return Gerado {
                texto: String::new(),
                msg: erro_do_servico(&resp).unwrap_or_else(|| "Resposta sem texto".to_string()),
                erro: 4,
            };
        }
        let erro_msg = erro_do_servico(&resp).unwrap_or_else(|| format!("HTTP {}", status));
        if status == 503 || status == 500 || status == 529 {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            continue;
        }
        if precisa_trocar_modelo(status, &erro_msg) {
            let mut e2 = String::new();
            let modelos = lista_modelos(p, &mut e2);
            if let Some(alt) = modelos.into_iter().find(|m| *m != modelo_atual) {
                modelo_atual = alt;
                continue;
            }
        }
        return Gerado { texto: String::new(), msg: erro_msg, erro: 4 };
    }
    Gerado { texto: String::new(), msg: "Sem resposta do serviço".to_string(), erro: 4 }
}

/// `Gera` fora do Windows: sem WinHttp.
#[cfg(not(windows))]
pub fn gera(_p: usize, _modelo: &str, _sistema: &str, _pedido: &str) -> Gerado {
    unimplemented!("Win32/WinHttp: siri::Gera — src/comum/siri.h");
}

/// `RodaCli(comando, pergunta, cancelado)` — corre um CLI local
/// (`cmd.exe /d /c <comando>`) num job object (`KILL_ON_JOB_CLOSE`)
/// com a pergunta no stdin, limite de 180 s, e devolve o conteúdo
/// de `%TEMP%\C_Theme-Siri\ultima.txt`.
#[cfg(windows)]
pub fn roda_cli(comando: &str, pergunta: &str, cancelado: &dyn Fn() -> bool) -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Pipes::CreatePipe;
    use windows::Win32::System::Threading::{
        CreateProcessW, ResumeThread, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED,
        PROCESS_INFORMATION, STARTUPINFOW, STARTF_USESTDHANDLES,
    };
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::Storage::FileSystem::WriteFile;
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows::core::{PCWSTR, PWSTR};

    unsafe {
        let dir = std::env::temp_dir().join("C_Theme-Siri");
        let _ = std::fs::create_dir_all(&dir);
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: windows::Win32::Foundation::BOOL(1),
        };
        let mut h_in_r = HANDLE::default();
        let mut h_in_w = HANDLE::default();
        if CreatePipe(&mut h_in_r, &mut h_in_w, Some(&sa), 0).is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        let _ = SetHandleInformation(h_in_w, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT);
        let _ = SetHandleInformation(h_in_r, HANDLE_FLAG_INHERIT.0, windows::Win32::Foundation::HANDLE_FLAGS(0));
        let cmd = format!("cmd.exe /d /c {}", comando);
        let mut cmd_w: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
        use std::os::windows::ffi::OsStrExt;
        let dir_w: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // stdout/stderr do filho: os do processo pai (o resultado vai
        // para ultima.txt; o C++ também não consumia a saída).
        let out = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
        let err = GetStdHandle(STD_ERROR_HANDLE).unwrap_or_default();
        let mut si = STARTUPINFOW::default();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.dwFlags = STARTF_USESTDHANDLES;
        si.hStdInput = h_in_r;
        si.hStdOutput = out;
        si.hStdError = err;
        let mut pi = PROCESS_INFORMATION::default();
        let ok = CreateProcessW(
            None,
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            true,
            CREATE_NO_WINDOW | CREATE_SUSPENDED,
            None,
            PCWSTR(dir_w.as_ptr()),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(h_in_r);
        if ok.is_err() {
            let _ = CloseHandle(h_in_w);
            let _ = CloseHandle(job);
            return None;
        }
        let _ = AssignProcessToJobObject(job, pi.hProcess);
        let dados = pergunta.as_bytes();
        let mut escritos: u32 = 0;
        let _ = WriteFile(h_in_w, Some(dados), Some(&mut escritos), None);
        let _ = CloseHandle(h_in_w);
        let _ = ResumeThread(pi.hThread);
        let inicio = GetTickCount();
        loop {
            let w = WaitForSingleObject(pi.hProcess, 100);
            if w == WAIT_OBJECT_0 {
                break;
            }
            if cancelado() || GetTickCount().wrapping_sub(inicio) > 180_000 {
                let _ = TerminateJobObject(job, 1);
                break;
            }
        }
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        let _ = CloseHandle(job);
        let txt = std::fs::read_to_string(dir.join("ultima.txt")).ok()?;
        if txt.trim().is_empty() {
            None
        } else {
            Some(txt)
        }
    }
}

/// `RodaCli` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn roda_cli(_comando: &str, _pergunta: &str, _cancelado: &dyn Fn() -> bool) -> Option<String> {
    unimplemented!("Win32: siri::RodaCli (CreateProcessW/job object) — src/comum/siri.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_provedores() {
        let p = provedores();
        assert_eq!(p.len(), 13);
        assert_eq!(p[0].nome, "Desligada");
        assert_eq!(p[1].nome, "Google Gemini");
        assert_eq!(p[1].fmt, Formato::Gemini);
        assert_eq!(p[1].host, "generativelanguage.googleapis.com");
        assert_eq!(p[1].preferido, "gemini-flash-latest");
        assert_eq!(p[3].nome, "OpenAI");
        assert_eq!(p[4].porta, 11434);
        assert_eq!(p[10].porta, 1234);
        assert_eq!(p[11].fmt, Formato::Cli);
        assert!(p[11].cli.contains("codex exec"));
        assert_eq!(p[12].fmt, Formato::Cli);
        assert_eq!(p[12].cli, "claude -p");
    }

    #[test]
    fn mascara() {
        assert_eq!(chave_mascarada("sk-abcdef1234"), "••••1234");
        assert_eq!(chave_mascarada("ab"), "••••ab");
        assert_eq!(chave_mascarada(""), "••••");
    }

    #[test]
    fn jstr_e_jle() {
        let s = "a\"b\nc\\d\te\x01f";
        let e = jstr(s);
        assert_eq!(e, "a\\\"b\\nc\\\\d\\te\\u0001f");
        let json = r#"{"model":"gpt-5","text":"olá \"mundo\"\n","n":3}"#;
        assert_eq!(jle(json, "model", 0), Some(("gpt-5".to_string(), 16)));
        assert_eq!(jle(json, "text", 0), Some(("olá \"mundo\"\n".to_string(), 42)));
        assert_eq!(jle(json, "n", 0), None);
        assert_eq!(jle(json, "ausente", 0), None);
        // \uXXXX e par substituto.
        let json2 = r#"{"t":"Aé😀"}"#;
        assert_eq!(jle(json2, "t", 0).map(|(v, _)| v), Some("Aé😀".to_string()));
    }

    #[test]
    fn erro_do_servico_casos() {
        let corpo = r#"{"error":{"message":"quota exceeded","type":"x"}}"#;
        assert_eq!(erro_do_servico(corpo), Some("quota exceeded".to_string()));
        let corpo2 = r#"{"error":"bad key"}"#;
        assert_eq!(erro_do_servico(corpo2), Some("bad key".to_string()));
        assert_eq!(erro_do_servico(r#"{"ok":true}"#), None);
    }

    #[test]
    fn cabecalhos_por_formato() {
        let p = provedores();
        let g = cabecalhos(&p[1], "CHAVE");
        assert!(g.iter().any(|(k, v)| k == "x-goog-api-key" && v == "CHAVE"));
        assert!(!g.iter().any(|(k, _)| k == "Authorization"));
        let a = cabecalhos(&p[5], "K");
        assert!(a.iter().any(|(k, v)| k == "x-api-key" && v == "K"));
        assert!(a.iter().any(|(k, v)| k == "anthropic-version" && v == "2023-06-01"));
        let o = cabecalhos(&p[3], "K");
        assert!(o.iter().any(|(k, v)| k == "Authorization" && v == "Bearer K"));
    }

    #[test]
    fn corpo_por_formato() {
        let g = corpo_requisicao(Formato::Gemini, "m", "sys", "pedido");
        assert!(g.contains("systemInstruction") && g.contains("\"text\":\"pedido\""));
        let a = corpo_requisicao(Formato::Anthropic, "claude", "sys", "pedido");
        assert!(a.contains("\"max_tokens\":4096") && a.contains("\"system\":\"sys\""));
        let o = corpo_requisicao(Formato::Ollama, "llama3.1", "sys", "pedido");
        assert!(o.contains("\"stream\":false"));
        let x = corpo_requisicao(Formato::OpenAI, "gpt-5", "sys", "pedido");
        assert!(!x.contains("stream") && x.contains("\"role\":\"system\""));
    }

    #[test]
    fn trocar_modelo() {
        assert!(precisa_trocar_modelo(429, "Quota exceeded for model"));
        assert!(!precisa_trocar_modelo(429, "rate limited"));
        assert!(precisa_trocar_modelo(404, "Model not found"));
        assert!(precisa_trocar_modelo(400, "model does not exist"));
        assert!(!precisa_trocar_modelo(400, "bad request"));
        assert!(!precisa_trocar_modelo(500, "internal"));
    }

    #[test]
    fn filtrar() {
        let modelos = vec![
            "gpt-5".to_string(),
            "gpt-5-mini".to_string(),
            "whisper-1".to_string(),
            "gpt-5".to_string(),
            "dall-e-3".to_string(),
        ];
        let f = filtrar_modelos(&modelos, 3, "gpt-5-mini");
        assert_eq!(f, vec!["gpt-5-mini".to_string(), "gpt-5".to_string()]);
        let g = filtrar_modelos(
            &["gemini-flash-latest".to_string(), "imagen-3".to_string(), "gemma-3".to_string()],
            1,
            "gemini-flash-latest",
        );
        assert_eq!(g, vec!["gemini-flash-latest".to_string(), "gemma-3".to_string()]);
    }

    #[test]
    fn extrair_texto_casos() {
        let gem = r#"{"candidates":[{"content":{"parts":[{"text":"oi"}]}}]}"#;
        assert_eq!(extrair_texto(Formato::Gemini, gem), Some("oi".to_string()));
        let ant = r#"{"content":[{"type":"text","text":"olá"}]}"#;
        assert_eq!(extrair_texto(Formato::Anthropic, ant), Some("olá".to_string()));
        let oai = r#"{"choices":[{"message":{"content":"hey"}}]}"#;
        assert_eq!(extrair_texto(Formato::OpenAI, oai), Some("hey".to_string()));
        assert_eq!(extrair_texto(Formato::OpenAI, r#"{"x":1}"#), None);
    }
}
