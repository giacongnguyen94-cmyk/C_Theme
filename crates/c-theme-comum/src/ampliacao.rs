//! Ampliação — porte de `src/comum/ampliacao.h`.
//!
//! Ampliar a janela (zoom) com animação: `Alternar` maximiza/restaura
//! com subclass, cloak do DWM e temporizadores; `Verde` segue o botão
//! verde (hover de 650 ms); `AbrirMostrar`/`AbrirSeg`/`AbrirPronto`
//! animam a janela ao abrir. A zona verde e as condições de animação
//! são lógica pura (`zona_verde`/`pode_animar`); o resto usa Win32
//! real no alvo Windows. Noutros alvos são stubs `unimplemented!`.

/// Timer de segurança (0x4D4B) — desliga o cloak se a animação falhar.
pub const T_SAFETY: usize = 0x4D4B;
/// Timer da foto (0x4D4C).
pub const T_PHOTO: usize = 0x4D4C;
/// ID da subclass da janela (0x414D504C = "AMPL").
pub const SUBCLASS: usize = 0x414D504C;
/// Timer do botão verde (0x4D4F).
pub const T_VERDE: usize = 0x4D4F;
/// ID da subclass de abertura (0x41425249 = "ABRI").
pub const SUB_ABRIR: usize = 0x41425249;
/// Timer de abertura (0x4D4D).
pub const T_ABRIR: usize = 0x4D4D;
/// Timer de abertura, segunda fase (0x4D4E).
pub const T_ABRIR_SEG: usize = 0x4D4E;

/// `ZonaVerde(x, y, sc)` — ponto na zona do botão verde: x entre
/// 54k e 84k, y entre 0 e 52k (DIPs escalados por `sc`).
pub fn zona_verde(x: i32, y: i32, sc: f32) -> bool {
    let x = x as f32;
    let y = y as f32;
    x >= 54.0 * sc && x <= 84.0 * sc && y >= 0.0 && y <= 52.0 * sc
}

/// Condições de `AnimaJanela` (puras).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CondicoesAnima {
    /// A janela está maximizada?
    pub zoomed: bool,
    /// A janela está minimizada?
    pub iconic: bool,
    /// O botão esquerdo do rato está premido?
    pub botao_esq: bool,
    /// Largura da janela.
    pub largura: i32,
    /// Altura da janela.
    pub altura: i32,
    /// O `ShellMensagens` existe?
    pub shell_existe: bool,
}

/// `AnimaJanela` (condições puras): não maximizada nem minimizada,
/// sem botão esquerdo, tamanho >= 200×120, ShellMensagens existe.
pub fn pode_animar(c: &CondicoesAnima) -> bool {
    !c.zoomed && !c.iconic && !c.botao_esq && c.largura >= 200 && c.altura >= 120 && c.shell_existe
}

#[cfg(windows)]
type Janela = windows::Win32::Foundation::HWND;
#[cfg(not(windows))]
type Janela = isize;

/// `Visivel(hwnd)` — rect da janela (`DWMWA_EXTENDED_FRAME_BOUNDS`,
/// senão `GetWindowRect`). Devolve `(left, top, right, bottom)`.
#[cfg(windows)]
pub fn visivel(hwnd: Janela) -> (i32, i32, i32, i32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut core::ffi::c_void, std::mem::size_of::<RECT>() as u32).is_ok() {
            return (r.left, r.top, r.right, r.bottom);
        }
        if GetWindowRect(hwnd, &mut r).is_ok() {
            return (r.left, r.top, r.right, r.bottom);
        }
        (0, 0, 0, 0)
    }
}

/// `Visivel` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn visivel(_hwnd: Janela) -> (i32, i32, i32, i32) {
    unimplemented!("Win32: ampliacao::Visivel (DwmGetWindowAttribute) — src/comum/ampliacao.h");
}

/// `Janela()` — a janela `ShellMensagens` (nula quando o shell não
/// está a correr).
#[cfg(windows)]
pub fn janela_shell() -> Janela {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    unsafe { FindWindowW(w!("ShellMensagens"), None).unwrap_or_default() }
}

/// `Janela()` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn janela_shell() -> Janela {
    unimplemented!("Win32: ampliacao::Janela (FindWindowW ShellMensagens) — src/comum/ampliacao.h");
}

/// `Mostrar(hwnd)` — tira o cloak, redesenha, força o frame e avisa
/// o shell (`ShellAmpliarPronto`).
#[cfg(windows)]
pub fn mostrar(hwnd: Janela) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_INVALIDATE, RDW_UPDATENOW};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, PostMessageW, RegisterWindowMessageW, SetWindowPos, SWP_FRAMECHANGED,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    use windows::core::w;
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, T_SAFETY);
        let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, T_PHOTO);
        let off: u32 = 0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &off as *const u32 as *const core::ffi::c_void, 4);
        let _ = RedrawWindow(hwnd, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        let msg = RegisterWindowMessageW(w!("ShellAmpliarPronto"));
        let shell = FindWindowW(w!("ShellMensagens"), None).unwrap_or_default();
        if !shell.0.is_null() {
            let _ = PostMessageW(shell, msg, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
        }
    }
}

/// `Mostrar` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn mostrar(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Mostrar — src/comum/ampliacao.h");
}

/// `Seguranca(hwnd)` — callback do timer de segurança: tira o cloak
/// se a animação não terminou.
#[cfg(windows)]
pub fn seguranca(hwnd: Janela) {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    unsafe {
        let _ = KillTimer(hwnd, T_SAFETY);
        let off: u32 = 0;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &off as *const u32 as *const core::ffi::c_void, 4);
    }
}

/// `Seguranca` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn seguranca(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Seguranca — src/comum/ampliacao.h");
}

/// `Foto(hwnd)` — callback do timer da foto: redesenha a janela.
#[cfg(windows)]
pub fn foto(hwnd: Janela) {
    use windows::Win32::Graphics::Gdi::{RedrawWindow, RDW_INVALIDATE, RDW_UPDATENOW};
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    unsafe {
        let _ = KillTimer(hwnd, T_PHOTO);
        let _ = RedrawWindow(hwnd, None, None, RDW_INVALIDATE | RDW_UPDATENOW);
    }
}

/// `Foto` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn foto(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Foto — src/comum/ampliacao.h");
}

/// `VerdeTick(hwnd)` — callback do timer do botão verde: se o
/// cursor continua na zona verde, alterna o zoom.
#[cfg(windows)]
pub fn verde_tick(hwnd: Janela) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, KillTimer};
    unsafe {
        let _ = KillTimer(hwnd, T_VERDE);
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        let mut rc = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let sc = GetDpiForWindow(hwnd) as f32 / 96.0;
        if zona_verde(pt.x - rc.left, pt.y - rc.top, sc) {
            alternar(hwnd);
        }
    }
}

/// `VerdeTick` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn verde_tick(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::VerdeTick — src/comum/ampliacao.h");
}

/// `Verde(hwnd)` — quando o cursor entra na zona verde, arma o
/// timer de 650 ms.
#[cfg(windows)]
pub fn verde(hwnd: Janela) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, SetTimer};
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        let mut rc = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let sc = GetDpiForWindow(hwnd) as f32 / 96.0;
        if zona_verde(pt.x - rc.left, pt.y - rc.top, sc) {
            let _ = SetTimer(hwnd, T_VERDE, 650, None);
        }
    }
}

/// `Verde` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn verde(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Verde — src/comum/ampliacao.h");
}

/// `Alternar(hwnd)` — maximiza/restaura com animação: subclass,
/// `DWMWA_TRANSITIONS_FORCEDISABLED`, `COPYDATASTRUCT` 0x414D504C
/// ao `ShellMensagens` (400 ms), cloak + `T_SAFETY` (1500 ms) e
/// `T_PHOTO` (40 ms).
#[cfg(windows)]
pub fn alternar(hwnd: Janela) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED};
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsZoomed, SendMessageTimeoutW, SetTimer, ShowWindow, SMTO_ABORTIFHUNG,
        SW_MAXIMIZE, SW_RESTORE, WM_COPYDATA,
    };
    use windows::core::w;
    unsafe {
        let zoomed = IsZoomed(hwnd).as_bool();
        let _ = SetWindowSubclass(hwnd, Some(sub), SUBCLASS, 0);
        let v: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &v as *const u32 as *const core::ffi::c_void, 4);
        // Avisa o shell (COPYDATASTRUCT 0x414D504C = "AMPL").
        let shell = FindWindowW(w!("ShellMensagens"), None).unwrap_or_default();
        if !shell.0.is_null() {
            let cds = windows::Win32::System::DataExchange::COPYDATASTRUCT {
                dwData: SUBCLASS,
                cbData: 0,
                lpData: std::ptr::null_mut(),
            };
            let mut res = 0usize;
            let _ = SendMessageTimeoutW(
                shell,
                WM_COPYDATA,
                WPARAM(hwnd.0 as usize),
                LPARAM(&cds as *const _ as isize),
                SMTO_ABORTIFHUNG,
                400,
                Some(&mut res),
            );
        }
        let on: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const u32 as *const core::ffi::c_void, 4);
        let _ = SetTimer(hwnd, T_SAFETY, 1500, None);
        let _ = ShowWindow(hwnd, if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
        let _ = SetTimer(hwnd, T_PHOTO, 40, None);
    }
}

/// `Alternar` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn alternar(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Alternar — src/comum/ampliacao.h");
}

/// `Sub` — subclass da janela ampliada: quando a posição muda,
/// mostra a janela e remove a subclass.
#[cfg(windows)]
pub unsafe extern "system" fn sub(
    hwnd: Janela,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _ref: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_WINDOWPOSCHANGED;
    if msg == WM_WINDOWPOSCHANGED {
        mostrar(hwnd);
        let _ = RemoveWindowSubclass(hwnd, Some(sub), SUBCLASS);
        return windows::Win32::Foundation::LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// `AbrirMostrar(hwnd)` — mostra a janela ao abrir (sem cloak).
#[cfg(windows)]
pub fn abrir_mostrar(hwnd: Janela) {
    mostrar(hwnd);
}

/// `AbrirMostrar` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn abrir_mostrar(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::AbrirMostrar — src/comum/ampliacao.h");
}

/// `AbrirSeg(hwnd)` — segunda fase da abertura: tira o cloak e
/// avisa o shell.
#[cfg(windows)]
pub fn abrir_seg(hwnd: Janela) {
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    unsafe {
        let _ = KillTimer(hwnd, T_ABRIR_SEG);
    }
    mostrar(hwnd);
}

/// `AbrirSeg` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn abrir_seg(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::AbrirSeg — src/comum/ampliacao.h");
}

/// `AbrirPronto(hwnd)` — fim da animação de abertura.
#[cfg(windows)]
pub fn abrir_pronto(hwnd: Janela) {
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    unsafe {
        let _ = KillTimer(hwnd, T_ABRIR);
        let _ = KillTimer(hwnd, T_ABRIR_SEG);
    }
    mostrar(hwnd);
}

/// `AbrirPronto` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn abrir_pronto(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::AbrirPronto — src/comum/ampliacao.h");
}

/// `AnimaJanela(hwnd)` — anima a janela ao abrir quando as
/// condições (`pode_animar`) se verificam: subclass de abertura,
/// cloak e timers `T_ABRIR`/`T_ABRIR_SEG`.
#[cfg(windows)]
pub fn anima_janela(hwnd: Janela) -> bool {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsIconic, IsZoomed, SetTimer,
    };
    unsafe {
        let mut rc = windows::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return false;
        }
        let cond = CondicoesAnima {
            zoomed: IsZoomed(hwnd).as_bool(),
            iconic: IsIconic(hwnd).as_bool(),
            botao_esq: GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0,
            largura: rc.right - rc.left,
            altura: rc.bottom - rc.top,
            shell_existe: !janela_shell().0.is_null(),
        };
        if !pode_animar(&cond) {
            return false;
        }
        let _ = SetWindowSubclass(hwnd, Some(sub_abrir), SUB_ABRIR, 0);
        let on: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &on as *const u32 as *const core::ffi::c_void, 4);
        let _ = SetTimer(hwnd, T_ABRIR, 40, None);
        let _ = SetTimer(hwnd, T_ABRIR_SEG, 400, None);
        true
    }
}

/// `AnimaJanela` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn anima_janela(_hwnd: Janela) -> bool {
    unimplemented!("Win32: ampliacao::AnimaJanela — src/comum/ampliacao.h");
}

/// `SubAbrir` — subclass de abertura: quando a posição muda, termina
/// a animação e remove a subclass.
#[cfg(windows)]
pub unsafe extern "system" fn sub_abrir(
    hwnd: Janela,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _ref: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::WM_WINDOWPOSCHANGED;
    if msg == WM_WINDOWPOSCHANGED {
        abrir_pronto(hwnd);
        let _ = RemoveWindowSubclass(hwnd, Some(sub_abrir), SUB_ABRIR);
        return windows::Win32::Foundation::LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// `Revelar(hwnd)` — revela a janela (tira o cloak e mostra).
#[cfg(windows)]
pub fn revelar(hwnd: Janela) {
    use windows::Win32::UI::WindowsAndMessaging::ShowWindow;
    mostrar(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL);
    }
}

/// `Revelar` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn revelar(_hwnd: Janela) {
    unimplemented!("Win32: ampliacao::Revelar — src/comum/ampliacao.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zona_verde_casos() {
        assert!(zona_verde(60, 10, 1.0));
        assert!(zona_verde(54, 0, 1.0));
        assert!(zona_verde(84, 52, 1.0));
        assert!(!zona_verde(53, 10, 1.0));
        assert!(!zona_verde(85, 10, 1.0));
        assert!(!zona_verde(60, 53, 1.0));
        // Escala 2: zona 108..168, 0..104.
        assert!(zona_verde(120, 50, 2.0));
        assert!(!zona_verde(60, 50, 2.0));
    }

    #[test]
    fn pode_animar_casos() {
        let base = CondicoesAnima {
            zoomed: false,
            iconic: false,
            botao_esq: false,
            largura: 400,
            altura: 300,
            shell_existe: true,
        };
        assert!(pode_animar(&base));
        assert!(!pode_animar(&CondicoesAnima { zoomed: true, ..base }));
        assert!(!pode_animar(&CondicoesAnima { iconic: true, ..base }));
        assert!(!pode_animar(&CondicoesAnima { botao_esq: true, ..base }));
        assert!(!pode_animar(&CondicoesAnima { largura: 199, ..base }));
        assert!(!pode_animar(&CondicoesAnima { altura: 119, ..base }));
        assert!(!pode_animar(&CondicoesAnima { shell_existe: false, ..base }));
        // Limite exacto: 200x120 anima.
        assert!(pode_animar(&CondicoesAnima { largura: 200, altura: 120, ..base }));
    }
}
