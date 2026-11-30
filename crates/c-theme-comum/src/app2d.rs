//! App2d — porte de `src/comum/app2d.h` (567 linhas).
//!
//! Núcleo de aplicações Direct2D: ajuda de texto (`esc`/`unesc`/
//! `split`), tempo local (`to_min`/`from_min`/`now_min`/`day_start`),
//! nomes de mês/dia e texto de vencimento (`month_name`/
//! `weekday_short`/`due_text`, via `c-theme-idioma`), tema
//! (`dark`, `tema_teste`), caminhos de dados (`data_path`,
//! `read_lines`/`write_lines`), cor da barra lateral (`tinted`,
//! `sidebar_color`, `wallpaper_average`), comunicação com o shell
//! (`set_app_setting`), lembrança da janela (`lembrar`) e a janela
//! principal Direct2D (`create_main`, `run`, `Contexto`).
//!
//! As funções de tempo usam a hora LOCAL no alvo Windows
//! (`TzSpecificLocalTimeToSystemTime` / `SystemTimeToTzSpecificLocalTime`,
//! como o C++ usa `mktime`/`localtime`); noutros alvos usam UTC e o
//! cálculo civil puro documentado abaixo.
//!
//! A janela usa um estado global (`ESTADO`, `Mutex<Estado>`), como
//! os globais do C++ (`wnd`, `rt`, `dw`, `family`, `BAR`, …). O
//! desenho da aplicação chega por um callback (`on_paint`), pois o
//! C++ chamava o `Paint` virtual da aplicação.

use std::path::PathBuf;

/// Escape `\`, `\t` e `\n` — `Esc` do C++.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

/// Inverso de `esc` — `Unesc` do C++.
pub fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(outro) => {
                    out.push('\\');
                    out.push(outro);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Divide por `\t` — `Split` do C++.
pub fn split(s: &str) -> Vec<&str> {
    s.split('\t').collect()
}

// ---------------------------------------------------------------------------
// Tempo (civil puro, UTC) — algoritmo de Howard Hinnant
// ---------------------------------------------------------------------------

/// Dias desde 1970-01-01 para uma data civil (`days_from_civil`).
pub fn dias_desde_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as i64;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era as i64 * 146097 + doe - 719468
}

/// Data civil para dias desde 1970-01-01 (`civil_from_days`).
pub fn civil_desde_dias(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { (y + 1) as i32 } else { y as i32 }, m, d)
}

/// Minutos desde a época para uma data/hora UTC.
pub fn to_min_utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    dias_desde_civil(y, mo, d) * 1440 + h as i64 * 60 + mi as i64
}

/// Data/hora UTC para minutos desde a época.
pub fn from_min_utc(min: i64) -> (i32, u32, u32, u32, u32) {
    let dias = min.div_euclid(1440);
    let resto = min.rem_euclid(1440);
    let (y, mo, d) = civil_desde_dias(dias);
    (y, mo, d, (resto / 60) as u32, (resto % 60) as u32)
}

/// Minutos desde a época (UTC) agora.
pub fn now_min_utc() -> i64 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    secs / 60
}

/// Início do dia (00:00) em minutos, para `min`.
pub fn day_start_utc(min: i64) -> i64 {
    min.div_euclid(1440) * 1440
}

/// Dia da semana para `min`: 0 = domingo … 6 = sábado (`tm_wday`).
pub fn weekday_of_min(min: i64) -> i32 {
    ((min.div_euclid(1440) + 4).rem_euclid(7)) as i32
}

/// `to_min` — hora LOCAL no Windows, UTC noutros alvos.
pub fn to_min(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    #[cfg(windows)]
    {
        to_min_local(y, mo, d, h, mi)
    }
    #[cfg(not(windows))]
    {
        to_min_utc(y, mo, d, h, mi)
    }
}

/// `from_min` — hora LOCAL no Windows, UTC noutros alvos.
pub fn from_min(min: i64) -> (i32, u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        from_min_local(min)
    }
    #[cfg(not(windows))]
    {
        from_min_utc(min)
    }
}

/// `now_min` — hora LOCAL no Windows, UTC noutros alvos.
pub fn now_min() -> i64 {
    #[cfg(windows)]
    {
        now_min_local()
    }
    #[cfg(not(windows))]
    {
        now_min_utc()
    }
}

/// `day_start` — início do dia LOCAL no Windows, UTC noutros alvos.
pub fn day_start(min: i64) -> i64 {
    #[cfg(windows)]
    {
        day_start_local(min)
    }
    #[cfg(not(windows))]
    {
        day_start_utc(min)
    }
}

#[cfg(windows)]
fn st_de_min(min: i64) -> windows::Win32::Foundation::SYSTEMTIME {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::FileTimeToSystemTime;
    // FILETIME: intervalos de 100 ns desde 1601-01-01.
    let ticks = (min * 60 + 11644473600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut st = SYSTEMTIME::default();
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut st);
    }
    st
}

#[cfg(windows)]
fn min_de_st(st: &windows::Win32::Foundation::SYSTEMTIME) -> i64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Time::SystemTimeToFileTime;
    let mut ft = FILETIME::default();
    unsafe {
        if SystemTimeToFileTime(st, &mut ft).is_err() {
            return 0;
        }
    }
    let ticks = ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64;
    ticks / 10_000_000 / 60 - 11644473600 / 60
}

#[cfg(windows)]
fn to_min_local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::TzSpecificLocalTimeToSystemTime;
    let local = SYSTEMTIME {
        wYear: y as u16,
        wMonth: mo as u16,
        wDay: d as u16,
        wHour: h as u16,
        wMinute: mi as u16,
        ..Default::default()
    };
    let mut utc = SYSTEMTIME::default();
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_err() {
            return to_min_utc(y, mo, d, h, mi);
        }
    }
    min_de_st(&utc)
}

#[cfg(windows)]
fn from_min_local(min: i64) -> (i32, u32, u32, u32, u32) {
    use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let utc = st_de_min(min);
    let mut local = windows::Win32::Foundation::SYSTEMTIME::default();
    unsafe {
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return from_min_utc(min);
        }
    }
    (local.wYear as i32, local.wMonth as u32, local.wDay as u32, local.wHour as u32, local.wMinute as u32)
}

#[cfg(windows)]
fn now_min_local() -> i64 {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let utc = unsafe { GetSystemTime() };
    unsafe {
        let mut local = windows::Win32::Foundation::SYSTEMTIME::default();
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return now_min_utc();
        }
        min_de_st(&local)
    }
}

#[cfg(windows)]
fn day_start_local(min: i64) -> i64 {
    let (y, mo, d, _, _) = from_min_local(min);
    to_min_local(y, mo, d, 0, 0)
}

// ---------------------------------------------------------------------------
// Nomes de mês/dia e texto de vencimento (via c-theme-idioma)
// ---------------------------------------------------------------------------

/// `MonthName(m, abrev)` — nome do mês 1..=12.
pub fn month_name(m: i32, abrev: bool) -> String {
    c_theme_idioma::month_name(m, abrev)
}

/// `WeekdayShort(d)` — nome curto do dia da semana; `d` segue a
/// convenção de `idioma::day_name`: 1 = domingo … 7 = sábado.
pub fn weekday_short(d: i32) -> String {
    c_theme_idioma::day_name(d, 1)
}

/// Texto de vencimento: "Hoje", "Amanhã", dia da semana (se < 7
/// dias) ou a data. `hoje` é o início do dia actual em minutos.
pub fn due_text(min: i64, hoje: i64) -> String {
    let d = (day_start(min) - hoje) / 1440;
    if d <= 0 {
        return c_theme_idioma::tr("Hoje").to_string();
    }
    if d == 1 {
        return c_theme_idioma::tr("Amanhã").to_string();
    }
    if d < 7 {
        // weekday_of_min: 0 = domingo; day_name: 1 = domingo.
        return weekday_short(weekday_of_min(min) + 1);
    }
    formatar_data(min, d >= 365)
}

/// Formata a data de `min`: `dd/MM` ou `dd/MM/yyyy` quando o ano é
/// diferente. No Windows usa `GetDateFormatEx` para idiomas que não
/// pt/en (como o C++); noutros alvos usa as tabelas do idioma.
pub fn formatar_data(min: i64, com_ano: bool) -> String {
    #[cfg(windows)]
    {
        if !c_theme_idioma::is_pt() && !c_theme_idioma::is_en() {
            if let Some(s) = formatar_data_windows(min, com_ano) {
                return s;
            }
        }
    }
    let (y, mo, d, _, _) = from_min(min);
    if com_ano {
        format!("{:02}/{:02}/{}", d, mo, y)
    } else {
        format!("{:02}/{:02}", d, mo)
    }
}

#[cfg(windows)]
fn formatar_data_windows(min: i64, com_ano: bool) -> Option<String> {
    use windows::Win32::Globalization::GetDateFormatEx;
    let st = st_de_min(min);
    let fmt: Vec<u16> = if com_ano {
        "dd/MM/yyyy".encode_utf16().chain(std::iter::once(0)).collect()
    } else {
        "dd/MM".encode_utf16().chain(std::iter::once(0)).collect()
    };
    let loc: Vec<u16> = c_theme_idioma::locale()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut buf = [0u16; 64];
    let n = unsafe {
        GetDateFormatEx(
            windows::core::PCWSTR(loc.as_ptr()),
            windows::Win32::Globalization::ENUM_DATE_FORMATS_FLAGS(0),
            Some(&st),
            windows::core::PCWSTR(fmt.as_ptr()),
            Some(&mut buf),
            None,
        )
    };
    if n <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..(n as usize - 1).min(63)]))
}

/// `TemaTeste(args)` — `--tema escuro` → 1, `--tema claro` → 0,
/// outro → -1.
pub fn tema_teste(args: &[String]) -> i32 {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == "--tema" {
            return match args[i + 1].as_str() {
                "escuro" => 1,
                "claro" => 0,
                _ => -1,
            };
        }
        i += 1;
    }
    -1
}

// ---------------------------------------------------------------------------
// Cores
// ---------------------------------------------------------------------------

/// Cor RGBA em floats 0..=1 (o `D2D1_COLOR_F` do C++).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Cor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Cor {
    /// `rgb(r, g, b, a)` — valores 0..=255.
    pub const fn rgb(r: f32, g: f32, b: f32, a: f32) -> Cor {
        Cor { r: r / 255.0, g: g / 255.0, b: b / 255.0, a }
    }
}

/// `Tinted(base, avg, dark)` — matemática pura: desloca `base` na
/// direcção da cor média do papel de parede (`avg`, 0..=255),
/// limitado a ±0.3 por canal, com `k` = 0.11 (escuro) ou 0.09.
pub fn tinted(base: (f32, f32, f32), avg: (f32, f32, f32), dark: bool) -> (f32, f32, f32) {
    let lum = 0.2126 * avg.0 + 0.7152 * avg.1 + 0.0722 * avg.2;
    let k = if dark { 0.11 } else { 0.09 };
    let f = |b: f32, a: f32| {
        let d = ((a - lum) / 255.0).clamp(-0.3, 0.3) * k;
        (b + d).clamp(0.0, 1.0)
    };
    (f(base.0, avg.0), f(base.1, avg.1), f(base.2, avg.2))
}

// ---------------------------------------------------------------------------
// Caminhos de dados e ficheiros de texto (portáveis)
// ---------------------------------------------------------------------------

/// `%APPDATA%\Shell` — `DataPath()` sem o nome do ficheiro.
pub fn data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("Shell");
        }
    }
    std::env::var("HOME")
        .map(|h| PathBuf::from(h).join(".config").join("Shell"))
        .unwrap_or_else(|_| PathBuf::from("Shell"))
}

/// `DataPath(name)` — `%APPDATA%\Shell\<name>`, criando o directório.
pub fn data_path(name: &str) -> PathBuf {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

/// Lê as linhas de um ficheiro de texto (sem `\r`/`\n`).
pub fn read_lines(path: &std::path::Path) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(t) => t.lines().map(|l| l.to_string()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Escreve as linhas num ficheiro de texto (substituição atómica:
/// ficheiro `.tmp` + `MoveFileExW` no Windows).
pub fn write_lines(path: &std::path::Path, lines: &[String]) -> bool {
    let texto = lines.join("\r\n");
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, texto).is_err() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};
        use windows::core::PCWSTR;
        let de: Vec<u16> = tmp.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let para: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            MoveFileExW(PCWSTR(de.as_ptr()), PCWSTR(para.as_ptr()), MOVEFILE_REPLACE_EXISTING)
                .is_ok()
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(&tmp, path).is_ok()
    }
}

/// `TintOn()` — lê `ajustes.txt` e devolve `true` se `tint=1`.
pub fn tint_on() -> bool {
    read_lines(&data_path("ajustes.txt"))
        .iter()
        .any(|l| l.trim() == "tint=1")
}

// ---------------------------------------------------------------------------
// Tema escuro / papel de parede (Win32)
// ---------------------------------------------------------------------------

/// `Dark()` — `AppsUseLightTheme == 0` no registo; o override de
/// `--tema` (`tema_teste`) tem prioridade.
#[cfg(windows)]
pub fn dark() -> bool {
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };
    use windows::core::{w, PCWSTR};
    let args: Vec<String> = std::env::args().collect();
    match tema_teste(&args) {
        1 => return true,
        0 => return false,
        _ => {}
    }
    let mut v: u32 = 1;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            PCWSTR(w!("AppsUseLightTheme").as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut core::ffi::c_void),
            Some(&mut n),
        )
    };
    if r == WIN32_ERROR(0) {
        v == 0
    } else {
        false
    }
}

/// `Dark()` fora do Windows: sem registo — segue `--tema`.
#[cfg(not(windows))]
pub fn dark() -> bool {
    let args: Vec<String> = std::env::args().collect();
    tema_teste(&args) == 1
}

/// `WallpaperAverage()` — cor média do papel de parede (WIC,
/// reduzido para 24×24). Devolve `None` se não conseguir ler.
#[cfg(windows)]
pub fn wallpaper_average() -> Option<(f32, f32, f32)> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};
    use windows::core::PCWSTR;
    unsafe {
        let mut caminho = [0u16; 260];
        let ok = SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            260,
            Some(caminho.as_mut_ptr() as *mut core::ffi::c_void),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if ok.is_err() {
            return None;
        }
        let fim = caminho.iter().position(|&c| c == 0).unwrap_or(260);
        if fim == 0 {
            return None;
        }
        let fac: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = fac
            .CreateDecoderFromFilename(PCWSTR(caminho.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let scaler = fac.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, 24, 24, WICBitmapInterpolationModeFant).ok()?;
        let conv = fac.CreateFormatConverter().ok()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut buf = vec![0u8; 24 * 24 * 4];
        conv.CopyPixels(std::ptr::null(), 24 * 4, &mut buf).ok()?;
        let (mut sr, mut sg, mut sb, mut n) = (0f64, 0f64, 0f64, 0f64);
        for px in buf.chunks_exact(4) {
            sb += px[0] as f64;
            sg += px[1] as f64;
            sr += px[2] as f64;
            n += 1.0;
        }
        if n == 0.0 {
            return None;
        }
        Some(((sr / n) as f32, (sg / n) as f32, (sb / n) as f32))
    }
}

/// `WallpaperAverage()` fora do Windows: sem papel de parede.
#[cfg(not(windows))]
pub fn wallpaper_average() -> Option<(f32, f32, f32)> {
    None
}

/// `SidebarColor()` — cor da barra lateral: base (0.94/0.95 claro,
/// 0.13/0.14 escuro) com `tinted` da média do papel de parede quando
/// `tint=1`.
pub fn sidebar_color() -> (f32, f32, f32) {
    let escuro = dark();
    let base = if escuro { (0.13, 0.13, 0.14) } else { (0.94, 0.95, 0.95) };
    if tint_on() {
        if let Some(avg) = wallpaper_average() {
            return tinted(base, avg, escuro);
        }
    }
    base
}

/// `SetAppSetting(chave, valor)` — envia `COPYDATASTRUCT`
/// (0x534A5354) ao `ShellMensagens`; se o shell não estiver, grava
/// no ficheiro e publica `ShellAjustesMudaram`.
#[cfg(windows)]
pub fn set_app_setting(chave: &str, valor: &str) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA,
    };
    use windows::core::w;
    unsafe {
        let texto = format!("{}\t{}", chave, valor);
        let wide: Vec<u16> = texto.encode_utf16().chain(std::iter::once(0)).collect();
        let shell = FindWindowW(w!("ShellMensagens"), None).unwrap_or_default();
        if !shell.0.is_null() {
            let cds = windows::Win32::System::DataExchange::COPYDATASTRUCT {
                dwData: 0x534A5354,
                cbData: (wide.len() * 2) as u32,
                lpData: wide.as_ptr() as *mut core::ffi::c_void,
            };
            let mut res = 0usize;
            let r = SendMessageTimeoutW(
                shell,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&cds as *const _ as isize),
                SMTO_ABORTIFHUNG,
                500,
                Some(&mut res),
            );
            if r.0 != 0 {
                return true;
            }
        }
        // Fallback: ficheiro + broadcast.
        let caminho = data_path("ajustes.txt");
        let mut linhas = read_lines(&caminho);
        let prefixo = format!("{}=", chave);
        linhas.retain(|l| !l.starts_with(&prefixo));
        linhas.push(format!("{}={}", chave, valor));
        let ok = write_lines(&caminho, &linhas);
        let _ = PostMessageW(
            windows::Win32::UI::WindowsAndMessaging::HWND_BROADCAST,
            windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(w!("ShellAjustesMudaram")),
            WPARAM(0),
            LPARAM(0),
        );
        ok
    }
}

/// `SetAppSetting` fora do Windows: só o ficheiro.
#[cfg(not(windows))]
pub fn set_app_setting(chave: &str, valor: &str) -> bool {
    let caminho = data_path("ajustes.txt");
    let mut linhas = read_lines(&caminho);
    let prefixo = format!("{}=", chave);
    linhas.retain(|l| !l.starts_with(&prefixo));
    linhas.push(format!("{}={}", chave, valor));
    write_lines(&caminho, &linhas)
}

/// `Lembrar(classe, x, y, w, h, max)` — grava a posição da janela
/// em `janela-<classe>.txt`.
pub fn lembrar(classe: &str, x: i32, y: i32, w: i32, h: i32, max: bool) -> bool {
    let caminho = data_path(&format!("janela-{}.txt", classe));
    write_lines(
        &caminho,
        &[format!("{}\t{}\t{}\t{}\t{}", x, y, w, h, if max { 1 } else { 0 })],
    )
}

/// `LembrarSub(classe)` — lê a posição guardada, se existir.
pub fn lembrar_sub(classe: &str) -> Option<(i32, i32, i32, i32, bool)> {
    let caminho = data_path(&format!("janela-{}.txt", classe));
    let linhas = read_lines(&caminho);
    let p = split(linhas.first()?);
    if p.len() < 5 {
        return None;
    }
    Some((
        p[0].parse().ok()?,
        p[1].parse().ok()?,
        p[2].parse().ok()?,
        p[3].parse().ok()?,
        p[4] == "1",
    ))
}

// ---------------------------------------------------------------------------
// Direct2D / janela (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{
    ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
#[cfg(windows)]
use windows::Win32::Graphics::DirectWrite::{IDWriteFactory, IDWriteTextFormat};
#[cfg(windows)]
use windows::Win32::Foundation::HWND;

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HWND;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1HwndRenderTarget;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1SolidColorBrush;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct IDWriteFactory;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct IDWriteTextFormat;

/// Um botão da barra (`BarButton`).
#[derive(Debug, Clone)]
pub struct BotaoBarra {
    /// Identificador devolvido no hit-test.
    pub id: i32,
    /// Rect em DIPs relativo à janela.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Estado do campo de edição (`Field`).
#[derive(Debug, Clone, Default)]
pub struct CampoEstado {
    /// Janela do EDIT (nula quando fechado).
    pub ativo: bool,
    /// Texto actual.
    pub texto: String,
}

/// Contexto Direct2D da janela — `d2d` do C++ (rt, dw, family, br).
/// `rt` é a interface base (`ID2D1RenderTarget`) para o desenho; o
/// `hwnd_rt` guardado serve para `Resize` (só existe no target da
/// janela).
#[cfg(windows)]
pub struct Contexto {
    /// Render target da janela (para `Resize`; `None` no alvo
    /// fora de ecrã da foto).
    pub hwnd_rt: Option<ID2D1HwndRenderTarget>,
    /// Render target (interface base) para o desenho.
    pub rt: ID2D1RenderTarget,
    /// Fábrica DirectWrite.
    pub dw: IDWriteFactory,
    /// Família de fonte (SF Pro Text > Inter > Segoe UI).
    pub family: String,
    /// Pincel principal (`hbr`).
    pub br: ID2D1SolidColorBrush,
    /// DPI da janela.
    pub dpi: f32,
    /// Escuro?
    pub escuro: bool,
}

#[cfg(windows)]
impl Contexto {
    fn cor(c: Cor) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
        windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
    }

    /// `Fmt(size, weight, align, wrap, ellipsis)` — formato de texto.
    pub fn fmt(
        &self,
        size: f32,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
        wrap: bool,
        ellipsis: bool,
    ) -> Option<IDWriteTextFormat> {
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
            DWRITE_WORD_WRAPPING_WRAP,
        };
        let tf = crate::fonte_cjk::dwrite::format(
            &self.dw,
            &self.family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            "en-US",
        )
        .ok()?;
        unsafe {
            let _ = tf.SetTextAlignment(align);
            let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = tf.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if ellipsis {
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&tf) {
                    let trim = windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING {
                        granularity: windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = tf.SetTrimming(&trim, &sign);
                }
            }
        }
        Some(tf)
    }

    /// `TextW(tf, s)` — largura do texto.
    pub fn text_w(&self, tf: &IDWriteTextFormat, s: &str) -> f32 {
        use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS;
        let wide: Vec<u16> = s.encode_utf16().collect();
        let Ok(lay) = (unsafe { self.dw.CreateTextLayout(&wide, tf, 10000.0, 10000.0) }) else {
            return 0.0;
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = lay.GetMetrics(&mut m);
        }
        m.widthIncludingTrailingWhitespace
    }

    /// `Text(tf, s, x, y, w, h, cor)` — desenha texto.
    pub fn text(&self, tf: &IDWriteTextFormat, s: &str, x: f32, y: f32, w: f32, h: f32, cor: Cor) {
        use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
        use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE;
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.br.SetColor(&Self::cor(cor));
            self.rt.DrawText(
                &wide,
                tf,
                &Self::rect(x, y, w, h),
                &self.br,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    /// `Fill(x, y, w, h, cor, rad)` — rect preenchido (arredondado
    /// se `rad > 0`).
    pub fn fill(&self, x: f32, y: f32, w: f32, h: f32, cor: Cor, rad: f32) {
        use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
        unsafe {
            self.br.SetColor(&Self::cor(cor));
            if rad > 0.0 {
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: Self::rect(x, y, w, h), radiusX: rad, radiusY: rad },
                    &self.br,
                );
            } else {
                self.rt.FillRectangle(&Self::rect(x, y, w, h), &self.br);
            }
        }
    }

    /// `Circle(cx, cy, r, cor)` — círculo preenchido.
    pub fn circle(&self, cx: f32, cy: f32, r: f32, cor: Cor) {
        use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
        use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
        unsafe {
            self.br.SetColor(&Self::cor(cor));
            self.rt.FillEllipse(
                &D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r },
                &self.br,
            );
        }
    }

    /// `GlassButton(r, fundo, borda)` — botão de vidro: 3 sombras
    /// + corpo + borda.
    pub fn glass_button(&self, x: f32, y: f32, w: f32, h: f32, fundo: Cor, borda: Cor) {
        for k in 1..=3 {
            self.fill(
                x,
                y + k as f32,
                w,
                h,
                Cor { r: 0.0, g: 0.0, b: 0.0, a: 0.05 - k as f32 * 0.01 },
                8.0,
            );
        }
        self.fill(x, y, w, h, fundo, 8.0);
        unsafe {
            use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
            self.br.SetColor(&Self::cor(borda));
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: Self::rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0),
                    radiusX: 7.5,
                    radiusY: 7.5,
                },
                &self.br,
                1.0,
                None,
            );
        }
    }

    /// `GlassField(r, fundo, borda)` — campo de vidro (sombra mais
    /// suave que o botão).
    pub fn glass_field(&self, x: f32, y: f32, w: f32, h: f32, fundo: Cor, borda: Cor) {
        self.fill(x, y + 1.0, w, h, Cor { r: 0.0, g: 0.0, b: 0.0, a: 0.04 }, 8.0);
        self.fill(x, y, w, h, fundo, 8.0);
        unsafe {
            use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
            self.br.SetColor(&Self::cor(borda));
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: Self::rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0),
                    radiusX: 7.5,
                    radiusY: 7.5,
                },
                &self.br,
                1.0,
                None,
            );
        }
    }

    /// `IconSidebar(x, y, s, cor)` — ícone "sidebar.left": usa
    /// `simbolos::Draw` quando o SVG existe, senão o vector de
    /// recurso (rect + 2 linhas).
    pub fn icon_sidebar(&self, x: f32, y: f32, s: f32, cor: Cor) {
        if crate::simbolos::draw(&self.rt, "sidebar.left", x, y, s, s, &self.br) {
            return;
        }
        unsafe {
            use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
            use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
            self.br.SetColor(&Self::cor(cor));
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: Self::rect(x, y, s, s * 0.8),
                    radiusX: s * 0.12,
                    radiusY: s * 0.12,
                },
                &self.br,
                s * 0.08,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F { x: x + s * 0.32, y: y + s * 0.08 },
                D2D_POINT_2F { x: x + s * 0.32, y: y + s * 0.72 },
                &self.br,
                s * 0.08,
                None,
            );
        }
    }

    /// `IconPlus(x, y, s, cor)` — sinal "+".
    pub fn icon_plus(&self, x: f32, y: f32, s: f32, cor: Cor) {
        use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
        unsafe {
            self.br.SetColor(&Self::cor(cor));
            let w = s * 0.09;
            self.rt.DrawLine(
                D2D_POINT_2F { x: x + s * 0.5, y },
                D2D_POINT_2F { x: x + s * 0.5, y: y + s },
                &self.br,
                w,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F { x, y: y + s * 0.5 },
                D2D_POINT_2F { x: x + s, y: y + s * 0.5 },
                &self.br,
                w,
                None,
            );
        }
    }

    /// `IconSearch(x, y, s, cor)` — lupa.
    pub fn icon_search(&self, x: f32, y: f32, s: f32, cor: Cor) {
        use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
        use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
        unsafe {
            self.br.SetColor(&Self::cor(cor));
            let r = s * 0.32;
            self.rt.DrawEllipse(
                &D2D1_ELLIPSE { point: D2D_POINT_2F { x: x + s * 0.4, y: y + s * 0.4 }, radiusX: r, radiusY: r },
                &self.br,
                s * 0.09,
                None,
            );
            self.rt.DrawLine(
                D2D_POINT_2F { x: x + s * 0.62, y: y + s * 0.62 },
                D2D_POINT_2F { x: x + s * 0.92, y: y + s * 0.92 },
                &self.br,
                s * 0.09,
                None,
            );
        }
    }

    /// `FotoTarget(w, h)` — render target fora de ecrã sobre um bitmap
    /// WIC 32bppPBGRA (o formato que o Direct2D exige para
    /// `CreateWicBitmapRenderTarget`), para capturar a janela em PNG.
    /// Devolve também o bitmap WIC, que é a fonte do codificador PNG.
    pub fn foto_target(
        &self,
        w: u32,
        h: u32,
    ) -> Option<(
        ID2D1RenderTarget,
        windows::Win32::Graphics::Imaging::IWICBitmap,
    )> {
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
        };
        use windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_PROPERTIES;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
        use windows::Win32::Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
            WICBitmapCacheOnDemand,
        };
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
        unsafe {
            let fac: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let wic = fac
                .CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)
                .ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                usage: windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: windows::Win32::Graphics::Direct2D::D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let d2d_fac = self.rt.GetFactory().ok()?;
            let alvo = d2d_fac.CreateWicBitmapRenderTarget(&wic, &props).ok()?;
            Some((alvo, wic))
        }
    }
}

/// `InRect(p, r)` — ponto dentro do rect (lógica pura).
pub fn in_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

// ---------------------------------------------------------------------------
// Estado global, janela principal e ciclo de mensagens (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
#[derive(Default)]
struct Estado {
    wnd: HWND,
    classe: String,
    titulo: String,
    w: i32,
    h: i32,
    bar: bool,
    bar_wanted: bool,
    bar_buttons: Vec<BotaoBarra>,
    foto: bool,
    campo: CampoEstado,
    campo_hwnd: HWND,
    ctx: Option<Contexto>,
    on_paint: Option<Box<dyn Fn(&mut Contexto) + Send + Sync>>,
}

// O estado global vive num `OnceLock<Mutex<…>>`; os HWND são
// `*mut c_void` (não `Send`), mas o estado só é tocado na thread da
// janela, sob o Mutex — como o `Cache` de `barra_video`.
#[cfg(windows)]
unsafe impl Send for Estado {}

#[cfg(windows)]
fn estado() -> &'static std::sync::Mutex<Estado> {
    static E: std::sync::OnceLock<std::sync::Mutex<Estado>> = std::sync::OnceLock::new();
    E.get_or_init(|| std::sync::Mutex::new(Estado::default()))
}

#[cfg(windows)]
fn criar_contexto(wnd: HWND, dpi: f32, escuro: bool) -> Option<Contexto> {
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
        D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
        D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_FEATURE_LEVEL_DEFAULT,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
    };
    use windows::Win32::Graphics::DirectWrite::DWriteCreateFactory;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::core::Interface;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let fac: windows::Win32::Graphics::Direct2D::ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let dw: IDWriteFactory =
            DWriteCreateFactory(windows::Win32::Graphics::DirectWrite::DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut rc = windows::Win32::Foundation::RECT::default();
        windows::Win32::UI::WindowsAndMessaging::GetClientRect(wnd, &mut rc).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: wnd,
            pixelSize: D2D_SIZE_U {
                width: (rc.right - rc.left).max(1) as u32,
                height: (rc.bottom - rc.top).max(1) as u32,
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = fac.CreateHwndRenderTarget(&props, &hprops).ok()?;
        let base: ID2D1RenderTarget = rt.cast().ok()?;
        let br = base
            .CreateSolidColorBrush(
                &windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                None,
            )
            .ok()?;
        let family = crate::fonte_cjk::dwrite::familia_preferida(&dw);
        Some(Contexto { hwnd_rt: Some(rt), rt: base, dw, family, br, dpi, escuro })
    }
}

/// `Init()` — DPI PMv2 + COM + fábricas (via `criar_contexto`).
#[cfg(windows)]
pub fn init() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// `CreateMain(classe, titulo, w, h, on_paint)` — regista a classe,
/// centra a janela no monitor do cursor (escala DPI), liga a barra
/// Mac quando `semaforo::aqua()`, e devolve o HWND.
#[cfg(windows)]
pub fn create_main(
    classe: &str,
    titulo: &str,
    w: i32,
    h: i32,
    on_paint: Option<Box<dyn Fn(&mut Contexto) + Send + Sync>>,
) -> Option<HWND> {
    use windows::Win32::Foundation::{HINSTANCE, POINT, RECT};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, GetCursorPos, LoadCursorW, RegisterClassExW, ShowWindow, IDC_ARROW,
        SW_SHOWNORMAL, WNDCLASSEXW, WS_EX_APPWINDOW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::PCWSTR;

    init();
    let escuro = dark();
    let (classe_w, titulo_w): (Vec<u16>, Vec<u16>) = (
        classe.encode_utf16().chain(std::iter::once(0)).collect(),
        titulo.encode_utf16().chain(std::iter::once(0)).collect(),
    );
    // Uma classe por nome (o C++ registava uma classe por aplicação).
    static REGISTRADAS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    unsafe {
        let hi = HINSTANCE(windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?.0);
        {
            let mut reg = REGISTRADAS.lock().unwrap();
            if !reg.contains(classe) {
                let mut gc = WNDCLASSEXW::default();
                gc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                gc.lpfnWndProc = Some(proc_principal);
                gc.hInstance = hi;
                gc.hCursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                gc.lpszClassName = PCWSTR(classe_w.as_ptr());
                let _ = RegisterClassExW(&gc);
                reg.insert(classe.to_string());
            }
        }
        // Centro no monitor do cursor.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        if GetMonitorInfoW(mon, &mut mi.monitorInfo as *mut _ as *mut windows::Win32::Graphics::Gdi::MONITORINFO).as_bool() {
            work = mi.monitorInfo.rcWork;
        }
        let dpi_sys = windows::Win32::UI::HiDpi::GetDpiForSystem();
        let sc = dpi_sys as f32 / 96.0;
        let ww = (w as f32 * sc) as i32;
        let hh = (h as f32 * sc) as i32;
        let x = work.left + (work.right - work.left - ww) / 2;
        let y = work.top + (work.bottom - work.top - hh) / 2;
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            PCWSTR(classe_w.as_ptr()),
            PCWSTR(titulo_w.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            ww,
            hh,
            HWND::default(),
            None,
            hi,
            None,
        )
        .ok()?;
        let dpi_real = GetDpiForWindow(hwnd);
        let _ = dpi_real;
        if escuro {
            let v: u32 = 1;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const u32 as *const core::ffi::c_void, 4);
        }
        // Subclass da janela (UnifiedSub): NCCALCSIZE + NCHITTEST.
        let _ = windows::Win32::UI::Shell::SetWindowSubclass(hwnd, Some(unified_sub), 0x55A1, 0);
        crate::barra_mac::ligar();
        let bar_wanted = crate::semaforo::aqua();
        {
            let mut e = estado().lock().unwrap();
            e.wnd = hwnd;
            e.classe = classe.to_string();
            e.titulo = titulo.to_string();
            e.w = w;
            e.h = h;
            e.bar_wanted = bar_wanted;
            e.bar = bar_wanted;
            e.on_paint = on_paint;
        }
        if let Some((_, _, _, _, max)) = lembrar_sub(classe) {
            if max {
                let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWMAXIMIZED);
            }
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        Some(hwnd)
    }
}

/// `CreateMain` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn create_main(
    _classe: &str,
    _titulo: &str,
    _w: i32,
    _h: i32,
    _on_paint: Option<Box<dyn Fn(&mut ()) + Send + Sync>>,
) -> Option<HWND> {
    unimplemented!("Win32: app2d::CreateMain — src/comum/app2d.h");
}

/// `Run()` — ciclo de mensagens; timer de foto (1800 ms) quando
/// `--foto` está presente.
#[cfg(windows)]
pub fn run() -> i32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, KillTimer, SetTimer, TranslateMessage, MSG,
    };
    const FOTO_TICK: usize = 0xF070;
    let args: Vec<String> = std::env::args().collect();
    let foto = args.iter().any(|a| a == "--foto");
    {
        let mut e = estado().lock().unwrap();
        e.foto = foto;
    }
    unsafe {
        let wnd = estado().lock().unwrap().wnd;
        if foto && !wnd.0.is_null() {
            SetTimer(wnd, FOTO_TICK, 1800, None);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if foto && !wnd.0.is_null() {
            let _ = KillTimer(wnd, FOTO_TICK);
        }
        msg.wParam.0 as i32
    }
}

/// `Run` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn run() -> i32 {
    unimplemented!("Win32: app2d::Run — src/comum/app2d.h");
}

/// `OnSize()` — redimensiona o render target guardado.
#[cfg(windows)]
pub fn on_size(w: u32, h: u32) {
    use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
    let mut e = estado().lock().unwrap();
    e.w = w as i32;
    e.h = h as i32;
    if let Some(ctx) = &mut e.ctx {
        if let Some(hwnd_rt) = &ctx.hwnd_rt {
            unsafe {
                let _ = hwnd_rt.Resize(&D2D_SIZE_U { width: w.max(1), height: h.max(1) });
            }
        }
    }
}

/// `OnDpi()` — actualiza o DPI do render target guardado.
#[cfg(windows)]
pub fn on_dpi(novo_dpi: u32) {
    let mut e = estado().lock().unwrap();
    if let Some(ctx) = &mut e.ctx {
        let d = novo_dpi as f32;
        unsafe {
            ctx.rt.SetDpi(d, d);
        }
        ctx.dpi = d;
    }
}

/// `FotoTick()` — captura a janela em PNG (`%TEMP%\C_Theme-foto.png`)
/// e fecha a janela (modo `--foto`): pinta o mesmo `on_paint` num
/// render target fora de ecrã e codifica-o com o codificador PNG WIC.
#[cfg(windows)]
pub fn foto_tick() {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatPng, IWICImagingFactory,
        WICBitmapEncoderCacheInMemory,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    use std::os::windows::ffi::OsStrExt;
    unsafe {
        let (wnd, w, h, escuro) = {
            let e = estado().lock().unwrap();
            (e.wnd, e.w.max(1), e.h.max(1), dark())
        };
        let Some(ctx) = criar_contexto(wnd, 96.0, escuro) else { return };
        let Some((alvo, wic)) = ctx.foto_target(w as u32, h as u32) else { return };
        let alvo_rt = alvo;
        let Ok(br) = alvo_rt.CreateSolidColorBrush(
            &windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
            None,
        ) else {
            return;
        };
        // Contexto fora de ecrã com a mesma fonte/fábrica DWrite.
        let mut ctx_foto = Contexto {
            hwnd_rt: None,
            rt: alvo_rt.clone(),
            dw: ctx.dw.clone(),
            family: ctx.family.clone(),
            br,
            dpi: 96.0,
            escuro,
        };
        let mut f = {
            let mut e = estado().lock().unwrap();
            e.on_paint.take()
        };
        alvo_rt.BeginDraw();
        if let Some(p) = &mut f {
            p(&mut ctx_foto);
        }
        let _ = alvo_rt.EndDraw(None, None);
        {
            let mut e = estado().lock().unwrap();
            e.on_paint = f;
        }
        let fac: IWICImagingFactory =
            match CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
                Ok(f) => f,
                Err(_) => return,
            };
        let caminho = std::env::temp_dir().join("C_Theme-foto.png");
        let wide: Vec<u16> = caminho.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let Ok(stream) = fac.CreateStream() else { return };
        if stream.InitializeFromFilename(windows::core::PCWSTR(wide.as_ptr()), 0x4000_0000).is_err() {
            return;
        }
        let Ok(enc) = fac.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) else { return };
        if enc.Initialize(&stream, WICBitmapEncoderCacheInMemory).is_err() {
            return;
        }
        let mut frame: Option<windows::Win32::Graphics::Imaging::IWICBitmapFrameEncode> = None;
        if enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).is_err() {
            return;
        }
        let Some(frame) = frame else { return };
        if frame.Initialize(None).is_err() {
            return;
        }
        if frame.SetSize(w as u32, h as u32).is_err() {
            return;
        }
        let mut pf = windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppBGRA;
        if frame.SetPixelFormat(&mut pf).is_err() {
            return;
        }
        // O WIC converte PBGRA → BGRA ao escrever a frame.
        if frame.WriteSource(&wic, std::ptr::null()).is_err() {
            return;
        }
        let _ = frame.Commit();
        let _ = enc.Commit();
        let _ = DestroyWindow(wnd);
    }
}

/// `FotoTick` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn foto_tick() {
    unimplemented!("Win32: app2d::FotoTick — src/comum/app2d.h");
}

/// `FieldOpen(h, x, y, w, texto)` — abre o campo de edição (EDIT).
#[cfg(windows)]
pub fn field_open(h: HWND, x: i32, y: i32, w: i32, texto: &str) {
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, ShowWindow, SW_SHOW, WINDOW_EX_STYLE, WS_BORDER, WS_CHILD, WS_VISIBLE,
    };
    use windows::core::{w, PCWSTR};
    unsafe {
        let wide: Vec<u16> = texto.encode_utf16().chain(std::iter::once(0)).collect();
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            PCWSTR(wide.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER,
            x,
            y,
            w,
            24,
            h,
            None,
            windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default(),
            None,
        );
        let Ok(edit) = edit else { return };
        let _ = SetWindowSubclass(edit, Some(field_proc), 0x464C44, 0);
        let _ = ShowWindow(edit, SW_SHOW);
        let mut e = estado().lock().unwrap();
        e.campo_hwnd = edit;
        e.campo.ativo = true;
        e.campo.texto = texto.to_string();
    }
}

/// `FieldEnd()` — fecha o campo de edição.
#[cfg(windows)]
pub fn field_end() {
    use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
    let mut e = estado().lock().unwrap();
    if e.campo.ativo && !e.campo_hwnd.0.is_null() {
        unsafe {
            let _ = DestroyWindow(e.campo_hwnd);
        }
        e.campo_hwnd = HWND::default();
        e.campo.ativo = false;
    }
}

/// `FieldProc` — Return/Escape e perda de foco fecham o campo.
#[cfg(windows)]
unsafe extern "system" fn field_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _ref: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KILLFOCUS};
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            if vk == VK_RETURN.0 as u32 || vk == VK_ESCAPE.0 as u32 {
                field_end();
                return windows::Win32::Foundation::LRESULT(0);
            }
        }
        WM_KILLFOCUS => {
            field_end();
            return windows::Win32::Foundation::LRESULT(0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// `UnifiedSub` — subclass da janela: `WM_NCCALCSIZE` (margem
/// quando maximizada) e `WM_NCHITTEST` (borda superior 5px + zona
/// da barra).
#[cfg(windows)]
unsafe extern "system" fn unified_sub(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _ref: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LRESULT, POINT};
    use windows::Win32::UI::Shell::DefSubclassProc;
    use windows::Win32::UI::WindowsAndMessaging::{
        HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, IsZoomed, WM_NCCALCSIZE, WM_NCHITTEST,
    };
    match msg {
        WM_NCCALCSIZE => {
            if wparam.0 != 0 && IsZoomed(hwnd).as_bool() {
                // Maximizada: encolhe 8px de cada lado para não tapar
                // a barra de tarefas; o topo fica a 0.
                let p = lparam.0 as *mut windows::Win32::UI::WindowsAndMessaging::NCCALCSIZE_PARAMS;
                if !p.is_null() {
                    (*p).rgrc[0].left += 8;
                    (*p).rgrc[0].right -= 8;
                    (*p).rgrc[0].bottom -= 8;
                }
                return LRESULT(0);
            }
        }
        WM_NCHITTEST => {
            let pt = POINT { x: (lparam.0 as i32) & 0xFFFF, y: ((lparam.0 as i32) >> 16) & 0xFFFF };
            let mut rc = windows::Win32::Foundation::RECT::default();
            if windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc).is_ok() {
                let lx = pt.x - rc.left;
                let ly = pt.y - rc.top;
                if ly < 5 && !IsZoomed(hwnd).as_bool() {
                    return LRESULT(HTTOP as isize);
                }
                let e = estado().lock().unwrap();
                if e.bar && ly < 40 {
                    for b in &e.bar_buttons {
                        if in_rect(lx as f32, ly as f32, b.x, b.y, b.w, b.h) {
                            return LRESULT(HTCLIENT as isize);
                        }
                    }
                    return LRESULT(HTCAPTION as isize);
                }
                let _ = (HTLEFT, HTRIGHT);
            }
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// Proc principal da janela (`Proc`).
#[cfg(windows)]
unsafe extern "system" fn proc_principal(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::{LRESULT, RECT};
    use windows::Win32::Foundation::D2DERR_RECREATE_TARGET;
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, IsZoomed, PostQuitMessage,
        ShowWindow, SW_SHOWMAXIMIZED, WM_DESTROY, WM_DPICHANGED, WM_PAINT, WM_SHOWWINDOW,
        WM_SIZE, WM_TIMER,
    };
    const FOTO_TICK: usize = 0xF070;
    match msg {
        WM_PAINT => {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let _hdc = BeginPaint(hwnd, &mut ps);
            let dpi = GetDpiForWindow(hwnd) as f32;
            // Reutiliza o contexto guardado; cria-o no primeiro paint.
            let (mut ctx, mut f) = {
                let mut e = estado().lock().unwrap();
                (e.ctx.take(), e.on_paint.take())
            };
            if ctx.is_none() {
                ctx = criar_contexto(hwnd, dpi, dark());
            }
            if let Some(mut ctx) = ctx {
                ctx.rt.BeginDraw();
                if let Some(p) = &mut f {
                    p(&mut ctx);
                }
                let r = ctx.rt.EndDraw(None, None);
                if let Err(e) = r {
                    if e.code() == D2DERR_RECREATE_TARGET {
                        // O render target é recriado no próximo paint.
                        let mut es = estado().lock().unwrap();
                        es.ctx = None;
                        es.on_paint = f;
                        let _ = EndPaint(hwnd, &ps);
                        return LRESULT(0);
                    }
                }
                let mut es = estado().lock().unwrap();
                es.ctx = Some(ctx);
                es.on_paint = f;
            } else {
                let mut es = estado().lock().unwrap();
                es.on_paint = f;
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 as u32) & 0xFFFF;
            let h = ((lparam.0 as u32) >> 16) & 0xFFFF;
            on_size(w, h);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 as u32) & 0xFFFF;
            on_dpi(dpi);
            LRESULT(0)
        }
        WM_SHOWWINDOW => {
            if wparam.0 != 0 {
                let e = estado().lock().unwrap();
                let classe = e.classe.clone();
                drop(e);
                if let Some((_, _, _, _, max)) = lembrar_sub(&classe) {
                    if max {
                        let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == FOTO_TICK {
                foto_tick();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rc);
            let max = IsZoomed(hwnd).as_bool();
            let e = estado().lock().unwrap();
            let classe = e.classe.clone();
            drop(e);
            let _ = lembrar(&classe, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, max);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esc_unesc() {
        let s = "a\\b\tc\nd";
        assert_eq!(esc(s), "a\\\\b\\tc\\nd");
        assert_eq!(unesc(&esc(s)), s);
        assert_eq!(unesc("x\\qy"), "x\\qy");
        assert_eq!(unesc("fim\\"), "fim\\");
    }

    #[test]
    fn split_tab() {
        assert_eq!(split("a\tb\tc"), vec!["a", "b", "c"]);
        assert_eq!(split("so"), vec!["so"]);
        assert_eq!(split(""), vec![""]);
    }

    #[test]
    fn datas_ida_e_volta() {
        for (y, m, d) in [(1970, 1, 1), (2026, 11, 30), (2000, 2, 29), (1900, 3, 1), (2024, 12, 31)] {
            let min = to_min_utc(y, m, d, 12, 34);
            let (y2, m2, d2, h2, mi2) = from_min_utc(min);
            assert_eq!((y, m, d, 12, 34), (y2, m2, d2, h2, mi2));
        }
        assert_eq!(to_min_utc(1970, 1, 1, 0, 0), 0);
        assert_eq!(from_min_utc(0), (1970, 1, 1, 0, 0));
        assert_eq!(weekday_of_min(to_min_utc(1970, 1, 1, 0, 0)), 4); // quinta
        assert_eq!(weekday_of_min(to_min_utc(2026, 11, 30, 0, 0)), 1); // segunda
    }

    #[test]
    fn dia_inicio() {
        let m = to_min_utc(2026, 11, 30, 15, 45);
        assert_eq!(day_start_utc(m), to_min_utc(2026, 11, 30, 0, 0));
        assert_eq!(day_start_utc(-1), -1440);
    }

    #[test]
    fn tema_teste_casos() {
        assert_eq!(tema_teste(&["app".into(), "--tema".into(), "escuro".into()]), 1);
        assert_eq!(tema_teste(&["app".into(), "--tema".into(), "claro".into()]), 0);
        assert_eq!(tema_teste(&["app".into(), "--tema".into(), "x".into()]), -1);
        assert_eq!(tema_teste(&["app".into()]), -1);
    }

    #[test]
    fn tinted_limites() {
        // Base cinzenta, parede neutra: quase sem desvio.
        let (r, g, b) = tinted((0.5, 0.5, 0.5), (128.0, 128.0, 128.0), false);
        assert!((r - 0.5).abs() < 0.01 && (g - 0.5).abs() < 0.01 && (b - 0.5).abs() < 0.01);
        // Parede muito vermelha puxa o vermelho para cima.
        let (r2, _, _) = tinted((0.5, 0.5, 0.5), (255.0, 0.0, 0.0), false);
        assert!(r2 > 0.5);
        // O desvio é limitado a ±0.3*k.
        let (r3, _, _) = tinted((0.5, 0.5, 0.5), (255.0, 0.0, 0.0), true);
        assert!((r3 - 0.5).abs() <= 0.11 * 0.3 + 1e-6);
    }

    #[test]
    fn in_rect_casos() {
        assert!(in_rect(5.0, 5.0, 0.0, 0.0, 10.0, 10.0));
        assert!(!in_rect(10.0, 5.0, 0.0, 0.0, 10.0, 10.0));
        assert!(!in_rect(-1.0, 5.0, 0.0, 0.0, 10.0, 10.0));
    }

    #[test]
    fn due_text_casos() {
        let hoje = day_start_utc(to_min_utc(2026, 11, 30, 0, 0));
        assert_eq!(due_text(to_min_utc(2026, 11, 30, 9, 0), hoje), c_theme_idioma::tr("Hoje"));
        assert_eq!(due_text(to_min_utc(2026, 12, 1, 9, 0), hoje), c_theme_idioma::tr("Amanhã"));
        // 2026-12-03 é quinta-feira (3 dias depois).
        let quinta = due_text(to_min_utc(2026, 12, 3, 9, 0), hoje);
        assert_eq!(quinta, weekday_short(weekday_of_min(to_min_utc(2026, 12, 3, 9, 0)) + 1));
        // Longe: data dd/MM.
        assert_eq!(due_text(to_min_utc(2027, 3, 15, 9, 0), hoje), "15/03");
        // Ano diferente: dd/MM/yyyy.
        assert_eq!(due_text(to_min_utc(2028, 1, 5, 9, 0), hoje), "05/01/2028");
    }
}
