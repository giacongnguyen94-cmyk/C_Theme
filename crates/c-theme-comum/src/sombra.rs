//! Sombra de janela — porte de `src/comum/sombra.h` (namespace `sombra`).
//!
//! A matemática pura (parâmetros da sombra e alfa por pixel, com `erf`) é
//! portátil e vive em [`shadow_params`]/[`alpha_at`]. A gestão da janela em
//! camadas ([`Sombra`]) é implementada de verdade com o crate `windows` no
//! alvo Windows; noutros alvos os métodos são stubs `unimplemented!`.
//!
//! Diferenças face ao original:
//! - `std::erf` (float, da libm) é substituído por [`erf`], aproximação de
//!   Abramowitz–Stegun 7.1.26 em `f64` (|ε| ≤ 1.5e-7) — mais precisa que a
//!   versão float do C++.
//! - `Destroy()` põe `bits` a nulo (o C++ deixava o ponteiro pendurado).

use std::ffi::c_void;

// O crate `windows` 0.58 tem `#![cfg(windows)]` no lib.rs: fora do Windows
// nem o módulo `windows::Win32` existe. Por isso os tipos Win32 usados na
// struct `Sombra` têm aliases portáteis em `#[cfg(not(windows))]` (mesma
// forma/construtores, para `cargo test` no host Linux compilar); no alvo
// Windows usam-se os tipos reais do crate `windows`.
#[cfg(windows)]
use windows::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT, SIZE};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::{HBITMAP, HDC};
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HWND(pub isize);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HDC(pub isize);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HBITMAP(pub isize);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HINSTANCE(pub isize);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// `erf(x)` — função erro, aproximação de Abramowitz–Stegun 7.1.26.
/// O Rust std não tem `erf`.
pub fn erf(x: f64) -> f64 {
    // Casos exatos: a aproximação polinomial dá ~1e-9 em x=0 e perde
    // precisão para |x| grande; o original (std::erf) devolve 0 e ±1.
    if x == 0.0 {
        return 0.0;
    }
    if x >= 6.0 {
        return 1.0;
    }
    if x <= -6.0 {
        return -1.0;
    }
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-x * x).exp();
    sign * y
}

/// Parâmetros da sombra — exatamente a lógica de `Sombra::Rebuild`:
/// devolve `(sigma, amount, dy)` em função de `active` (janela ativa),
/// `tahoe` (tema Liquid Glass) e `dark`, com `scale` (DPI/96).
pub fn shadow_params(active: bool, tahoe: bool, dark: bool, scale: f32) -> (f32, f32, f32) {
    let mut sigma = (if active { 20.0 } else { 16.0 }) * scale;
    let mut amount = if active { 0.50 } else { 0.42 };
    let mut dy = (if active { 16.0 } else { 12.0 }) * scale;
    if tahoe {
        if active {
            sigma = (if dark { 19.5 } else { 20.0 }) * scale;
            amount = if dark { 0.69 } else { 0.43 };
            dy = (if dark { 18.0 } else { 17.0 }) * scale;
        } else {
            sigma = (if dark { 16.0 } else { 15.0 }) * scale;
            amount = if dark { 0.62 } else { 0.42 };
            dy = (if dark { 12.0 } else { 10.0 }) * scale;
        }
    }
    (sigma, amount, dy)
}

/// Alfa da sombra (0..=1) num pixel `(x, y)` para uma janela com cantos
/// `(left, top)-(right, bottom)` — a mesma conta por pixel de
/// `Sombra::Rebuild` (cobertura gaussiana via `erf`, pesada por `amount`).
pub fn alpha_at(
    x: f32,
    y: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    sigma: f32,
    amount: f32,
) -> f32 {
    let k = 1.0f64 / (sigma as f64 * std::f64::consts::SQRT_2);
    let ax = 0.5
        * (erf((x as f64 + 0.5 - left as f64) * k)
            - erf((x as f64 + 0.5 - right as f64) * k));
    let ay = 0.5
        * (erf((y as f64 + 0.5 - top as f64) * k)
            - erf((y as f64 + 0.5 - bottom as f64) * k));
    (amount as f64 * ax * ay).clamp(0.0, 1.0) as f32
}

/// Janela de sombra em camadas (`WS_EX_LAYERED`, transparente a cliques) —
/// `sombra::Sombra`. Os handles são os tipos Win32 (`HWND`, `HDC`,
/// `HBITMAP`); `bits` aponta para os pixels do DIB de 32 bits (só o alfa é
/// usado, no byte alto).
pub struct Sombra {
    pub wnd: HWND,
    pub owner: HWND,
    pub mem: HDC,
    pub dib: HBITMAP,
    pub bits: *mut c_void,
    pub last: SIZE,
    pub last_active: bool,
    pub tahoe: bool,
    pub dark: bool,
    pub last_tahoe: bool,
    pub last_dark: bool,
    pub sent: bool,
}

#[cfg(windows)]
impl Default for Sombra {
    fn default() -> Self {
        Sombra {
            wnd: HWND(std::ptr::null_mut()),
            owner: HWND(std::ptr::null_mut()),
            mem: HDC(std::ptr::null_mut()),
            dib: HBITMAP(std::ptr::null_mut()),
            bits: std::ptr::null_mut(),
            last: SIZE::default(),
            last_active: true,
            tahoe: false,
            dark: true,
            last_tahoe: false,
            last_dark: true,
            sent: false,
        }
    }
}

/// Nos outros alvos os handles stub são `isize`, por isso o nulo é `0`.
#[cfg(not(windows))]
impl Default for Sombra {
    fn default() -> Self {
        Sombra {
            wnd: HWND(0),
            owner: HWND(0),
            mem: HDC(0),
            dib: HBITMAP(0),
            bits: std::ptr::null_mut(),
            last: SIZE::default(),
            last_active: true,
            tahoe: false,
            dark: true,
            last_tahoe: false,
            last_dark: true,
            sent: false,
        }
    }
}

/// `sombra::Proc` — a janela de sombra é transparente a cliques
/// (`HTTRANSPARENT`); o resto vai para `DefWindowProcW`.
#[cfg(windows)]
unsafe extern "system" fn sombra_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, HTTRANSPARENT, WM_NCHITTEST};
    if msg == WM_NCHITTEST {
        return windows::Win32::Foundation::LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

impl Sombra {
    /// `Sombra::Create(ownerWnd, inst, cls)` — regista a classe (se ainda não
    /// existir) e cria a janela em camadas `WS_POPUP` 1x1.
    pub fn create(&mut self, owner_wnd: HWND, inst: HINSTANCE, cls: &str) -> bool {
        #[cfg(windows)]
        {
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, GetClassInfoExW, RegisterClassExW, WNDCLASSEXW,
                WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
            };
            use windows::core::{HSTRING, PCWSTR, w};
            self.owner = owner_wnd;
            let cls_h = HSTRING::from(cls);
            let cls_pcw = PCWSTR(cls_h.as_ptr());
            unsafe {
                let mut wc = WNDCLASSEXW::default();
                wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                if GetClassInfoExW(inst, cls_pcw, &mut wc).is_err() {
                    let mut wc2 = WNDCLASSEXW::default();
                    wc2.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                    wc2.lpfnWndProc = Some(sombra_proc);
                    wc2.hInstance = inst;
                    wc2.lpszClassName = cls_pcw;
                    RegisterClassExW(&wc2);
                }
                self.wnd = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    cls_pcw,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    inst,
                    None,
                )
                .unwrap_or(HWND(std::ptr::null_mut()));
                self.wnd != HWND(std::ptr::null_mut())
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (owner_wnd, inst, cls);
            unimplemented!("Win32: sombra::Sombra::Create");
        }
    }

    /// `Sombra::Rebuild(w, h, win, scale, active)` — (re)cria o DIB e pinta
    /// a sombra gaussiana; o interior da janela (margem de 12 px) fica a 0.
    pub fn rebuild(&mut self, w: i32, h: i32, win: RECT, scale: f32, active: bool) {
        #[cfg(windows)]
        {
            use windows::Win32::Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
                DeleteObject, DIB_RGB_COLORS, HGDIOBJ, SelectObject,
            };
            use std::ptr::null_mut;
            unsafe {
                if self.dib != HBITMAP(std::ptr::null_mut()) {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                    self.dib = HBITMAP(std::ptr::null_mut());
                }
                if self.mem == HDC(std::ptr::null_mut()) {
                    self.mem = CreateCompatibleDC(None);
                }
                let mut bi = BITMAPINFO::default();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h;
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                bi.bmiHeader.biCompression = BI_RGB.0;
                let mut bits: *mut c_void = null_mut();
                match CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    Ok(dib) => {
                        self.dib = dib;
                        self.bits = bits;
                    }
                    Err(_) => return,
                }
                let _ = SelectObject(self.mem, HGDIOBJ(self.dib.0));
                let (sigma, amount, dy) = shadow_params(active, self.tahoe, self.dark, scale);
                let l = win.left as f32;
                let r = win.right as f32;
                let t = win.top as f32 + dy;
                let b = win.bottom as f32 + dy;
                let k = 1.0f32 / (sigma * std::f32::consts::SQRT_2);
                let mut ax = vec![0.0f32; w as usize];
                let mut ay = vec![0.0f32; h as usize];
                for x in 0..w {
                    ax[x as usize] = 0.5
                        * (erf(((x as f32 + 0.5 - l) * k) as f64)
                            - erf(((x as f32 + 0.5 - r) * k) as f64)) as f32;
                }
                for y in 0..h {
                    ay[y as usize] = 0.5
                        * (erf(((y as f32 + 0.5 - t) * k) as f64)
                            - erf(((y as f32 + 0.5 - b) * k) as f64)) as f32;
                }
                let px = self.bits as *mut u32;
                for y in 0..h {
                    let row_inside = y >= win.top + 12 && y < win.bottom - 12;
                    for x in 0..w {
                        let idx = (y * w + x) as usize;
                        if row_inside && x >= win.left + 12 && x < win.right - 12 {
                            *px.add(idx) = 0;
                            continue;
                        }
                        let a = amount * ax[x as usize] * ay[y as usize];
                        *px.add(idx) = ((a.min(1.0) * 255.0).round() as u32) << 24;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (w, h, win, scale, active);
            unimplemented!("Win32: sombra::Sombra::Rebuild");
        }
    }

    /// `Sombra::Update(active, visible)` — posiciona/atualiza a sombra atrás
    /// da janela dona; esconde-a quando a dona está oculta, minimizada,
    /// maximizada ou em ecrã inteiro.
    pub fn update(&mut self, active: bool, visible: Option<&RECT>) {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::COLORREF;
            use windows::Win32::Graphics::Dwm::{
                DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS,
            };
            use windows::Win32::Graphics::Gdi::{
                AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITORINFO,
                MonitorFromWindow, MONITOR_DEFAULTTONEAREST,
            };
            use windows::Win32::UI::HiDpi::GetDpiForWindow;
            use windows::Win32::UI::WindowsAndMessaging::{
                GetWindowRect, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SetWindowPos,
                ShowWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
                ULW_ALPHA, UpdateLayeredWindow, UPDATE_LAYERED_WINDOW_FLAGS,
            };
            unsafe {
                if self.wnd == HWND(std::ptr::null_mut()) {
                    return;
                }
                if !IsWindow(self.owner).as_bool()
                    || !IsWindowVisible(self.owner).as_bool()
                    || IsIconic(self.owner).as_bool()
                    || IsZoomed(self.owner).as_bool()
                {
                    let _ = ShowWindow(self.wnd, SW_HIDE);
                    return;
                }
                let mut vis = RECT::default();
                if let Some(v) = visible {
                    vis = *v;
                } else if DwmGetWindowAttribute(
                    self.owner,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut vis as *mut RECT as *mut c_void,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_err()
                {
                    let _ = GetWindowRect(self.owner, &mut vis);
                }
                let mut mi = MONITORINFO::default();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(
                    MonitorFromWindow(self.owner, MONITOR_DEFAULTTONEAREST),
                    &mut mi,
                )
                .as_bool()
                    && vis.left <= mi.rcMonitor.left
                    && vis.top <= mi.rcMonitor.top
                    && vis.right >= mi.rcMonitor.right
                    && vis.bottom >= mi.rcMonitor.bottom
                {
                    let _ = ShowWindow(self.wnd, SW_HIDE);
                    return;
                }
                let mut scale = GetDpiForWindow(self.owner) as f32 / 96.0;
                if scale <= 0.0 {
                    scale = 1.0;
                }
                let m = (64.0 * scale) as i32;
                let mb = (90.0 * scale) as i32;
                let r = RECT {
                    left: vis.left - m,
                    top: vis.top - m,
                    right: vis.right + m,
                    bottom: vis.bottom + mb,
                };
                let size = SIZE {
                    cx: r.right - r.left,
                    cy: r.bottom - r.top,
                };
                if size.cx <= 0 || size.cy <= 0 || size.cx > 16384 || size.cy > 16384 {
                    return;
                }
                if size.cx != self.last.cx
                    || size.cy != self.last.cy
                    || active != self.last_active
                    || self.tahoe != self.last_tahoe
                    || (self.tahoe && self.dark != self.last_dark)
                    || self.dib == HBITMAP(std::ptr::null_mut())
                {
                    self.last_tahoe = self.tahoe;
                    self.last_dark = self.dark;
                    self.sent = false;
                    let win = RECT {
                        left: m,
                        top: m,
                        right: m + (vis.right - vis.left),
                        bottom: m + (vis.bottom - vis.top),
                    };
                    self.rebuild(size.cx, size.cy, win, scale, active);
                    self.last = size;
                    self.last_active = active;
                }
                if self.dib == HBITMAP(std::ptr::null_mut()) {
                    return;
                }
                let pos = POINT { x: r.left, y: r.top };
                let zero = POINT { x: 0, y: 0 };
                let bf = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                if self.sent {
                    let _ = UpdateLayeredWindow(
                        self.wnd,
                        HDC(std::ptr::null_mut()),
                        Some(&pos),
                        None,
                        HDC(std::ptr::null_mut()),
                        None,
                        COLORREF(0),
                        None,
                        UPDATE_LAYERED_WINDOW_FLAGS(0),
                    );
                } else {
                    self.sent = UpdateLayeredWindow(
                        self.wnd,
                        HDC(std::ptr::null_mut()),
                        Some(&pos),
                        Some(&size),
                        self.mem,
                        Some(&zero),
                        COLORREF(0),
                        Some(&bf),
                        ULW_ALPHA,
                    )
                    .is_ok();
                }
                let _ = SetWindowPos(
                    self.wnd,
                    self.owner,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (active, visible);
            unimplemented!("Win32: sombra::Sombra::Update");
        }
    }

    /// `Sombra::Destroy()` — destrói a janela e liberta DIB e DC.
    pub fn destroy(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, HGDIOBJ};
            use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
            unsafe {
                if self.wnd != HWND(std::ptr::null_mut()) {
                    let _ = DestroyWindow(self.wnd);
                }
                if self.dib != HBITMAP(std::ptr::null_mut()) {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                if self.mem != HDC(std::ptr::null_mut()) {
                    let _ = DeleteDC(self.mem);
                }
                self.wnd = HWND(std::ptr::null_mut());
                self.dib = HBITMAP(std::ptr::null_mut());
                self.mem = HDC(std::ptr::null_mut());
                self.bits = std::ptr::null_mut();
                self.last = SIZE::default();
                self.sent = false;
            }
        }
        #[cfg(not(windows))]
        {
            unimplemented!("Win32: sombra::Sombra::Destroy");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erf_basico() {
        assert_eq!(erf(0.0), 0.0);
        assert!((erf(1.0) - 0.84270079).abs() < 1e-6, "erf(1) = {}", erf(1.0));
        assert!((erf(-1.0) + 0.84270079).abs() < 1e-6);
        assert!((erf(3.0) - 0.9999779).abs() < 1e-6, "erf(3) = {}", erf(3.0));
        assert!((erf(10.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn shadow_params_valores() {
        // Ativa, sem Tahoe, escala 1: sigma 20, amount 0.50, dy 16.
        assert_eq!(shadow_params(true, false, true, 1.0), (20.0, 0.50, 16.0));
        // Inativa, sem Tahoe: 16 / 0.42 / 12.
        assert_eq!(shadow_params(false, false, true, 1.0), (16.0, 0.42, 12.0));
        // Tahoe escuro ativo: 19.5 / 0.69 / 18; escala 2 duplica sigma e dy.
        assert_eq!(shadow_params(true, true, true, 2.0), (39.0, 0.69, 36.0));
        // Tahoe claro inativo: 15 / 0.42 / 10.
        assert_eq!(shadow_params(false, true, false, 1.0), (15.0, 0.42, 10.0));
        // Tahoe escuro inativo: 16 / 0.62 / 12.
        assert_eq!(shadow_params(false, true, true, 1.0), (16.0, 0.62, 12.0));
    }

    #[test]
    fn alpha_at_intervalo_e_centro() {
        let (sigma, amount, _dy) = shadow_params(true, false, true, 1.0);
        // Centro de uma janela grande: alfa ≈ amount.
        let centro = alpha_at(100.0, 100.0, 0.0, 200.0, 0.0, 200.0, sigma, amount);
        assert!((centro - amount).abs() < 0.01, "centro = {centro}");
        // Longe da janela: alfa ~0. Dentro de [0, 1] em qualquer caso.
        for (x, y) in [(-50.0, 100.0), (100.0, -50.0), (500.0, 500.0), (0.0, 0.0)] {
            let a = alpha_at(x, y, 0.0, 200.0, 0.0, 200.0, sigma, amount);
            assert!((0.0..=1.0).contains(&a), "alpha({x}, {y}) = {a}");
        }
        assert!(alpha_at(-500.0, 100.0, 0.0, 200.0, 0.0, 200.0, sigma, amount) < 0.001);
    }

    #[test]
    fn sombra_default() {
        let s = Sombra::default();
        #[cfg(not(windows))]
        assert_eq!(s.wnd, HWND(0));
        #[cfg(windows)]
        assert!(s.wnd.0.is_null());
        assert!(s.last_active);
        assert!(s.dark);
        assert!(!s.tahoe);
        assert!(!s.sent);
    }
}
