//! Dica (tooltip) — porte de `src/comum/dica.h` (131 linhas).
//!
//! `Quer(dono, texto, escuro)` pede a dica (timer de 700 ms na
//! primeira vez, 30 ms quando já está aberta); `Tempo()` mostra-a;
//! `Esconde()` fecha-a. O tamanho e a posição são lógica pura
//! (`tamanho`/`posicao`); a medição do texto usa DirectWrite real e
//! o desenho usa Direct2D real numa janela em camadas
//! (`WS_EX_LAYERED`, `UpdateLayeredWindow`). Noutros alvos, o
//! estado é portátil e o desenho é um stub `unimplemented!`.

/// Timer da dica (0x51D1).
pub const TIMER: usize = 0x51D1;

/// Largura/altura da dica para um texto com largura `tw` (DIPs):
/// `W = ceil(tw) + 14 + 2*5`, `H = 19 + 2*5`.
pub fn tamanho(tw: f32) -> (f32, f32) {
    (tw.ceil() + 14.0 + 10.0, 19.0 + 10.0)
}

/// Posição da dica para o cursor `(cx, cy)`, escala `sc`, tamanho
/// `(w, h)` e rect de trabalho `(left, top, right, bottom)`:
/// `x = cx - round(9*sc)`, `y = cy + round(20*sc) - round(5*sc)`,
/// limitado ao rect de trabalho; vira para cima do cursor quando
/// `y + h > work.bottom`.
pub fn posicao(
    cx: f32,
    cy: f32,
    sc: f32,
    w: f32,
    h: f32,
    work: (f32, f32, f32, f32),
) -> (f32, f32) {
    let mut x = cx - (9.0 * sc).round();
    let mut y = cy + (20.0 * sc).round() - (5.0 * sc).round();
    if y + h > work.3 {
        y = cy - (5.0 * sc).round() - h;
    }
    if x + w > work.2 {
        x = work.2 - w;
    }
    if x < work.0 {
        x = work.0;
    }
    if y < work.1 {
        y = work.1;
    }
    (x, y)
}

#[cfg(windows)]
type Janela = windows::Win32::Foundation::HWND;
#[cfg(not(windows))]
type Janela = isize;

/// Estado global da dica (`S()` do C++).
#[derive(Debug, Clone, Default)]
pub struct Estado {
    /// Janela dona (recebe os pedidos).
    pub dono: Janela,
    /// Janela da dica (nula quando fechada).
    pub wnd: Janela,
    /// Há um pedido pendente?
    pub quer: bool,
    /// Texto a mostrar.
    pub mostra: String,
    /// Tema escuro?
    pub escuro: bool,
}

#[cfg(windows)]
unsafe impl Send for Estado {}

#[cfg(windows)]
fn estado() -> &'static std::sync::Mutex<Estado> {
    static E: std::sync::OnceLock<std::sync::Mutex<Estado>> = std::sync::OnceLock::new();
    E.get_or_init(|| std::sync::Mutex::new(Estado::default()))
}

/// `Esconde()` — fecha a dica.
#[cfg(windows)]
pub fn esconde() {
    use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, KillTimer};
    let mut e = estado().lock().unwrap();
    if !e.wnd.0.is_null() {
        unsafe {
            let _ = KillTimer(e.wnd, TIMER);
            let _ = DestroyWindow(e.wnd);
        }
        e.wnd = windows::Win32::Foundation::HWND::default();
    }
    e.quer = false;
    e.mostra.clear();
}

/// `Esconde()` fora do Windows: só o estado.
#[cfg(not(windows))]
pub fn esconde() {
    // Sem janela; o estado é limpo pelo chamador.
}

/// `Quer(dono, texto, escuro)` — pede a dica.
#[cfg(windows)]
pub fn quer(dono: Janela, texto: &str, escuro: bool) {
    use windows::Win32::UI::WindowsAndMessaging::SetTimer;
    let ja_aberta = {
        let mut e = estado().lock().unwrap();
        let ja = !e.wnd.0.is_null();
        e.dono = dono;
        e.mostra = texto.to_string();
        e.escuro = escuro;
        e.quer = true;
        ja
    };
    unsafe {
        let wnd = estado().lock().unwrap().wnd;
        if !wnd.0.is_null() {
            let _ = SetTimer(wnd, TIMER, if ja_aberta { 30 } else { 700 }, None);
        } else {
            // Ainda não há janela: mostra já (a janela é criada em
            // `mostra()`).
            tempo();
        }
    }
}

/// `Quer` fora do Windows: só o estado.
#[cfg(not(windows))]
pub fn quer(_dono: Janela, texto: &str, escuro: bool) {
    // O estado global não existe fora do Windows; o chamador usa
    // `tamanho`/`posicao` directamente.
    let _ = (texto, escuro);
}

/// `Tempo()` — callback do timer: mostra a dica.
#[cfg(windows)]
pub fn tempo() {
    use windows::Win32::UI::WindowsAndMessaging::KillTimer;
    {
        let e = estado().lock().unwrap();
        if !e.quer || e.mostra.is_empty() {
            return;
        }
        if !e.wnd.0.is_null() {
            unsafe {
                let _ = KillTimer(e.wnd, TIMER);
            }
        }
    }
    mostra();
}

/// `Tempo()` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn tempo() {
    unimplemented!("Win32: dica::Tempo — src/comum/dica.h");
}

/// `Fonte()` — formato DirectWrite da dica (SF Pro Text/Inter, senão
/// Segoe UI, 11.5pt, sem quebra, centrado).
#[cfg(windows)]
pub fn fonte(
    dw: &windows::Win32::Graphics::DirectWrite::IDWriteFactory,
) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextFormat> {
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_WORD_WRAPPING_NO_WRAP,
    };
    let fam = crate::fonte_cjk::dwrite::familia_preferida(dw);
    let tf = crate::fonte_cjk::dwrite::format(
        dw,
        &fam,
        None,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        11.5,
        "en-US",
    )
    .ok()?;
    unsafe {
        let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    Some(tf)
}

/// `Mostra()` — mede o texto (DirectWrite), posiciona e pinta a
/// janela em camadas (Direct2D + `UpdateLayeredWindow`).
#[cfg(windows)]
pub fn mostra() {
    use windows::Win32::Foundation::{POINT, RECT, SIZE};
    use windows::Win32::Graphics::Direct2D::{
        D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
        D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_FEATURE_LEVEL_DEFAULT,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_MEASURING_MODE_NATURAL,
        DWRITE_TEXT_METRICS,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetMonitorInfoW,
        MonitorFromPoint, SelectObject, BLENDFUNCTION, HGDIOBJ, MONITORINFOEXW, AC_SRC_ALPHA,
        AC_SRC_OVER, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, GetCursorPos, RegisterClassExW, SetWindowPos, ShowWindow,
        UpdateLayeredWindow, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, ULW_ALPHA,
        WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    let (texto, escuro, dono) = {
        let e = estado().lock().unwrap();
        (e.mostra.clone(), e.escuro, e.dono)
    };
    if texto.is_empty() {
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dw: windows::Win32::Graphics::DirectWrite::IDWriteFactory =
            match DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) {
                Ok(f) => f,
                Err(_) => return,
            };
        let Some(tf) = fonte(&dw) else { return };
        let wide: Vec<u16> = texto.encode_utf16().collect();
        let Ok(lay) = dw.CreateTextLayout(&wide, &tf, 10000.0, 10000.0) else {
            return;
        };
        let mut m = DWRITE_TEXT_METRICS::default();
        if lay.GetMetrics(&mut m).is_err() {
            return;
        }
        let (w, h) = tamanho(m.widthIncludingTrailingWhitespace);
        // Escala e rect de trabalho do monitor do cursor.
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut work = (0.0f32, 0.0f32, 1920.0f32, 1080.0f32);
        if GetMonitorInfoW(mon, &mut mi.monitorInfo as *mut _ as *mut windows::Win32::Graphics::Gdi::MONITORINFO)
            .as_bool()
        {
            let r = mi.monitorInfo.rcWork;
            work = (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
        }
        let sc = if dono.0.is_null() { 1.0 } else { GetDpiForWindow(dono) as f32 / 96.0 };
        let (x, y) = posicao(pt.x as f32, pt.y as f32, sc, w, h, work);
        // Cria a janela em camadas (uma só vez).
        let mut e = estado().lock().unwrap();
        if e.wnd.0.is_null() {
            static REG: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            REG.get_or_init(|| {
                let hi = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                    .unwrap_or_default();
                let mut gc = WNDCLASSEXW::default();
                gc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                gc.lpfnWndProc = Some(proc);
                gc.hInstance = hi.into();
                gc.lpszClassName = w!("C_ThemeDica");
                let _ = RegisterClassExW(&gc);
            });
            let hi = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                .unwrap_or_default();
            let wnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                w!("C_ThemeDica"),
                w!(""),
                WS_POPUP,
                x as i32,
                y as i32,
                w as i32,
                h as i32,
                None,
                None,
                hi,
                None,
            );
            let Ok(wnd) = wnd else { return };
            e.wnd = wnd;
        }
        let wnd = e.wnd;
        drop(e);
        let _ = SetWindowPos(wnd, None, x as i32, y as i32, w as i32, h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = ShowWindow(wnd, windows::Win32::UI::WindowsAndMessaging::SW_SHOWNOACTIVATE);
        // Pinta num bitmap 32bpp e publica com UpdateLayeredWindow.
        let hdc = match windows::Win32::Graphics::Gdi::GetDC(wnd) {
            h if h.0.is_null() => return,
            h => h,
        };
        let mem = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, w as i32, h as i32);
        let _ = SelectObject(mem, HGDIOBJ(bmp.0));
        let fac: windows::Win32::Graphics::Direct2D::ID2D1Factory =
            match D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) {
                Ok(f) => f,
                Err(_) => {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    let _ = DeleteDC(mem);
                    let _ = windows::Win32::Graphics::Gdi::ReleaseDC(wnd, hdc);
                    return;
                }
            };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * sc,
            dpiY: 96.0 * sc,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        if let Ok(dcrt) = fac.CreateDCRenderTarget(&props) {
            let rc = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            if dcrt.BindDC(mem, &rc).is_ok() {
                let Ok(br) = dcrt.CreateSolidColorBrush(
                    &windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 },
                    None,
                ) else {
                    let _ = DeleteObject(HGDIOBJ(bmp.0));
                    let _ = DeleteDC(mem);
                    let _ = windows::Win32::Graphics::Gdi::ReleaseDC(wnd, hdc);
                    return;
                };
                dcrt.BeginDraw();
                let set = |r: f32, g: f32, b: f32, a: f32| {
                    br.SetColor(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a });
                };
                use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
                use windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT;
                // 4 sombras.
                for k in 1..=4 {
                    let a = 0.06 + k as f32 * 0.015;
                    set(0.0, 0.0, 0.0, a);
                    dcrt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: k as f32 * 0.5,
                                top: k as f32 * 0.5,
                                right: w - k as f32 * 0.5,
                                bottom: h - k as f32 * 0.5,
                            },
                            radiusX: 8.0,
                            radiusY: 8.0,
                        },
                        &br,
                    );
                }
                // Corpo + borda.
                if escuro {
                    set(0.17, 0.17, 0.18, 1.0);
                } else {
                    set(0.965, 0.965, 0.96, 1.0);
                }
                dcrt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h },
                        radiusX: 8.0,
                        radiusY: 8.0,
                    },
                    &br,
                );
                set(1.0, 1.0, 1.0, if escuro { 0.16 } else { 0.25 });
                dcrt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w - 0.5, bottom: h - 0.5 },
                        radiusX: 7.5,
                        radiusY: 7.5,
                    },
                    &br,
                    1.0,
                    None,
                );
                if escuro {
                    set(0.95, 0.95, 0.95, 1.0);
                } else {
                    set(0.12, 0.12, 0.12, 1.0);
                }
                dcrt.DrawText(
                    &wide,
                    &tf,
                    &D2D_RECT_F { left: 7.0, top: 5.0, right: w - 7.0, bottom: h - 5.0 },
                    &br,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                let _ = dcrt.EndDraw(None, None);
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            wnd,
            None,
            Some(&POINT { x: x as i32, y: y as i32 }),
            Some(&SIZE { cx: w as i32, cy: h as i32 }),
            mem,
            Some(&POINT { x: 0, y: 0 }),
            windows::Win32::Foundation::COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        let _ = windows::Win32::Graphics::Gdi::ReleaseDC(wnd, hdc);
    }
}

/// `Mostra()` fora do Windows: sem Win32/Direct2D.
#[cfg(not(windows))]
pub fn mostra() {
    unimplemented!("Win32/Direct2D: dica::Mostra — src/comum/dica.h");
}

/// `Proc` — `MA_NOACTIVATE` no `WM_MOUSEACTIVATE`,
/// `HTTRANSPARENT` no `WM_NCHITTEST`.
#[cfg(windows)]
pub unsafe extern "system" fn proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, HTTRANSPARENT, MA_NOACTIVATE, WM_MOUSEACTIVATE, WM_NCHITTEST,
    };
    match msg {
        WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tamanho_casos() {
        assert_eq!(tamanho(100.0), (124.0, 29.0));
        assert_eq!(tamanho(100.4), (125.0, 29.0));
        assert_eq!(tamanho(0.0), (24.0, 29.0));
    }

    #[test]
    fn posicao_basica() {
        // Cursor (500, 500), sc 1, dica 124x29, trabalho 0..1920x1080.
        let (x, y) = posicao(500.0, 500.0, 1.0, 124.0, 29.0, (0.0, 0.0, 1920.0, 1080.0));
        assert!((x - 491.0).abs() < 1e-6);
        assert!((y - 515.0).abs() < 1e-6);
    }

    #[test]
    fn posicao_vira_para_cima() {
        // Perto do fundo: vira para cima do cursor.
        let (x, y) = posicao(500.0, 1070.0, 1.0, 124.0, 29.0, (0.0, 0.0, 1920.0, 1080.0));
        assert!((y - (1070.0 - 5.0 - 29.0)).abs() < 1e-6);
        assert!((x - 491.0).abs() < 1e-6);
    }

    #[test]
    fn posicao_limites() {
        // Perto da direita: não sai do rect de trabalho.
        let (x, _) = posicao(1900.0, 500.0, 1.0, 124.0, 29.0, (0.0, 0.0, 1920.0, 1080.0));
        assert!((x - (1920.0 - 124.0)).abs() < 1e-6);
        // Perto da esquerda.
        let (x2, _) = posicao(5.0, 500.0, 1.0, 124.0, 29.0, (0.0, 0.0, 1920.0, 1080.0));
        assert!((x2 - 0.0).abs() < 1e-6);
    }
}
