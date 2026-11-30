//! Abrir ficheiros de media no app Mac — porte de `src/comum/abrircom.h`.
//!
//! A classificação por extensão é lógica pura ([`app_mac_para`]); a
//! resolução do caminho do executável ao lado do módulo e o
//! `ShellExecuteW` são Win32 ([`app_mac_caminho`]/[`abrir_no_app_mac`],
//! reais no alvo Windows, stubs `unimplemented!` noutros alvos).

use crate::nomes::{EXE_MUSIC, EXE_QUICKTIME};

/// Extensões de áudio → `EXE_MUSIC` (ordem do C++).
pub const EXT_AUDIO: &[&str] = &[
    ".mp3", ".m4a", ".flac", ".wav", ".aac", ".ogg", ".wma", ".aif", ".aiff", ".opus",
];

/// Extensões de vídeo → `EXE_QUICKTIME` (ordem do C++).
pub const EXT_VIDEO: &[&str] = &[
    ".mp4", ".mov", ".m4v", ".mkv", ".avi", ".wmv", ".webm", ".mpg", ".mpeg", ".3gp",
];

/// Extensão de `path` (com o ponto, p. ex. `".mp3"`), ou `""` quando não
/// há ponto depois da última barra — exatamente como o C++ (`find_last_of`
/// de `'.'` vs `'\\/'`).
pub fn extensao(path: &str) -> &str {
    let dot = path.rfind('.');
    let sl = path.rfind(|c| c == '\\' || c == '/');
    match dot {
        Some(d) if sl.map_or(true, |s| d > s) => &path[d..],
        _ => "",
    }
}

/// `AppMacPara` sem o Win32: devolve o executável para a extensão
/// (`ext` com o ponto, comparação sem maiúsculas/minúsculas) ou `None`.
pub fn app_para_extensao(ext: &str) -> Option<&'static str> {
    let e = ext.to_ascii_lowercase();
    if EXT_AUDIO.contains(&e.as_str()) {
        return Some(EXE_MUSIC);
    }
    if EXT_VIDEO.contains(&e.as_str()) {
        return Some(EXE_QUICKTIME);
    }
    None
}

/// `AppMacPara` (classificação): o executável Mac para `path`, ou `None`
/// quando a extensão não é áudio nem vídeo.
pub fn app_mac_para(path: &str) -> Option<&'static str> {
    app_para_extensao(extensao(path))
}

#[cfg(windows)]
mod win32 {
    use super::app_mac_para;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{w, HSTRING, PCWSTR};

    fn exe_ao_lado(exe: &str) -> Option<String> {
        let mut me = [0u16; 260];
        let n = unsafe { GetModuleFileNameW(HMODULE::default(), &mut me) };
        if n == 0 {
            return None;
        }
        let me = String::from_utf16_lossy(&me[..n as usize]);
        let dir = me.rfind('\\').map(|i| &me[..i]).unwrap_or("");
        let full = format!("{dir}\\{exe}");
        let wide: Vec<u16> = full.encode_utf16().chain([0]).collect();
        let attr = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
        if attr == INVALID_FILE_ATTRIBUTES {
            None
        } else {
            Some(full)
        }
    }

    /// `AppMacPara(path)` completo: executável ao lado do módulo atual.
    pub fn app_mac_caminho(path: &str) -> Option<String> {
        let exe = app_mac_para(path)?;
        exe_ao_lado(exe)
    }

    /// `AbrirNoAppMac(path)` — `ShellExecuteW("open", app, "\"path\"")`;
    /// `true` quando o retorno é > 32, como no C++.
    pub fn abrir_no_app_mac(path: &str) -> bool {
        let Some(app) = app_mac_caminho(path) else {
            return false;
        };
        let app_h = HSTRING::from(&app);
        let arg = HSTRING::from(format!("\"{path}\""));
        let r = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(app_h.as_ptr()),
                PCWSTR(arg.as_ptr()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        r.0 as isize > 32
    }
}

/// `AppMacPara(path)` completo (Win32); stub noutros alvos.
#[cfg(windows)]
pub use win32::app_mac_caminho;
/// `AbrirNoAppMac(path)` (Win32); stub noutros alvos.
#[cfg(windows)]
pub use win32::abrir_no_app_mac;

#[cfg(not(windows))]
pub fn app_mac_caminho(_path: &str) -> Option<String> {
    unimplemented!("Win32: AppMacPara (GetModuleFileNameW/GetFileAttributesW) — src/comum/abrircom.h");
}

#[cfg(not(windows))]
pub fn abrir_no_app_mac(_path: &str) -> bool {
    unimplemented!("Win32: AbrirNoAppMac (ShellExecuteW) — src/comum/abrircom.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensao_casos() {
        assert_eq!(extensao("C:\\Musica\\x.mp3"), ".mp3");
        assert_eq!(extensao("x.MP4"), ".MP4");
        assert_eq!(extensao("sem_extensao"), "");
        assert_eq!(extensao("C:\\dir.com\\ficheiro"), "");
        assert_eq!(extensao("C:/a/b.mkv"), ".mkv");
        assert_eq!(extensao(".mp3"), ".mp3");
    }

    #[test]
    fn classificacao() {
        assert_eq!(app_mac_para("x.mp3"), Some(EXE_MUSIC));
        assert_eq!(app_mac_para("x.FLAC"), Some(EXE_MUSIC));
        assert_eq!(app_mac_para("x.aiff"), Some(EXE_MUSIC));
        assert_eq!(app_mac_para("x.mp4"), Some(EXE_QUICKTIME));
        assert_eq!(app_mac_para("x.MKV"), Some(EXE_QUICKTIME));
        assert_eq!(app_mac_para("x.3gp"), Some(EXE_QUICKTIME));
        assert_eq!(app_mac_para("x.txt"), None);
        assert_eq!(app_mac_para("x.exe"), None);
        assert_eq!(app_mac_para("sem_extensao"), None);
        assert_eq!(app_para_extensao(".Opus"), Some(EXE_MUSIC));
        assert_eq!(app_para_extensao(".webm"), Some(EXE_QUICKTIME));
    }
}
