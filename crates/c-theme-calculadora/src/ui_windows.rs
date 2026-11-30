//! UI Win32/Direct2D da calculadora — port de `wWinMain`, `WndProc`,
//! `Render`, `DrawKeys`, `DrawStdDisplay`, `DrawConvert`, `DrawProgDisplay`
//! e `DrawSidebar` de `src/calculadora/main.cpp`.
//!
//! Compilado só em Windows (`cfg(windows)`, crate `windows` 0.52).
//! A lógica (teclas, avaliação, conversões, histórico, configurações) vive
//! nos módulos puros; aqui fica só a janela, o desenho Direct2D/DirectWrite
//! e a tradução rato/teclado → `KeyId`.
//!
//! Simplificações face ao original, documentadas (não são stubs vazios):
//! - Sem tema "Leopard" (variante macOS do original) nem gradientes
//!   metálicos; paletas claro/escuro do `Colors()`.
//! - Sem ícone WIC (`PackIcon`) — não há nenhum asset de ícone no repo.
//! - Área de transferência (Copiar/Colar), menus de contexto (`ModeMenu`,
//!   `UnitMenu`, `HistoryMenu`) e atributos DWM (modo escuro, cor da
//!   borda, cantos arredondados) são reais; os menus são Win32 simples
//!   (`CreatePopupMenu` / `TrackPopupMenu`) em vez do `ctxmenu` do
//!   original, que desenhava menus próprios.
//! - O brilho das teclas (`Tick` / `g_glow`) é real: a tecla fica a 1.0
//!   ao premir e decai `dt / 0.25` num temporizador de 16 ms.
//! - Medição de texto usa `DrawText` com alinhamento em vez de
//!   `IDWriteTextLayout`/`FitRuns` com encolhimento exacto.

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, InvalidateRect, HBRUSH, PAINTSTRUCT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::calculadora::{Calculadora, Configuracao, KeyId, Modo};
use crate::conversions::CATEGORIAS;
use crate::engine::render_tokens_plain;
use crate::formatacao::{format_num, format_typed, plain_num, Separadores};
use crate::historico::Historico;
use crate::programador::prog_fmt;

const TB: f32 = 52.0;
const SBW: f32 = 220.0;
const CONV_H: f32 = 44.0;
const HIST_H: f32 = 54.0;

/// `WM_MOUSELEAVE` (0x02A3) vive em `Win32::UI::Controls` no windows 0.52,
/// não em `WindowsAndMessaging`; definido localmente para não puxar essa feature.
const WM_MOUSELEAVE: u32 = 0x02A3;

fn rgb(r: u8, g: u8, b: u8) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: 1.0 }
}

fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

/// Paleta (`struct Pal` / `Colors()` do C++, sem a variante Leopard).
#[derive(Clone, Copy)]
struct Pal {
    bg: D2D1_COLOR_F,
    key: [D2D1_COLOR_F; 4],
    text: D2D1_COLOR_F,
    sub: D2D1_COLOR_F,
    sidebar: D2D1_COLOR_F,
    line: D2D1_COLOR_F,
    hover: D2D1_COLOR_F,
    disabled: D2D1_COLOR_F,
}

fn colors(dark: bool) -> Pal {
    if dark {
        Pal {
            bg: rgb(36, 41, 45),
            key: [rgb(48, 52, 55), rgb(70, 74, 76), rgb(113, 117, 119), rgb(255, 139, 0)],
            text: rgb(236, 237, 237),
            sub: rgba(255, 255, 255, 0.52),
            sidebar: rgb(29, 33, 36),
            line: rgba(255, 255, 255, 0.09),
            hover: rgba(255, 255, 255, 0.07),
            disabled: rgba(255, 255, 255, 0.28),
        }
    } else {
        Pal {
            bg: rgb(232, 233, 235),
            key: [rgb(246, 246, 247), rgb(255, 255, 255), rgb(206, 208, 211), rgb(255, 139, 0)],
            text: rgb(29, 29, 31),
            sub: rgba(0, 0, 0, 0.45),
            sidebar: rgb(222, 223, 226),
            line: rgba(0, 0, 0, 0.09),
            hover: rgba(0, 0, 0, 0.05),
            disabled: rgba(0, 0, 0, 0.25),
        }
    }
}

/// `struct KeyDef` do C++.
#[derive(Clone, Copy)]
struct KeyDef {
    id: KeyId,
    col: i32,
    row: i32,
    style: i32, // S_FN=0, S_NUM=1, S_TOP=2, S_OP=3
}

/// Alvo de rato (`struct Target` do C++).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Target {
    Key(usize),
    SideBtn,
    ModeBtn,
    Hist(usize),
    Conv(usize),
    Bit(usize),
    Base(usize),
}

/// Estado da janela (as variáveis globais `g_*` do C++ que pertencem à UI).
/// Acedido só pela thread da UI, como os globais do original.
struct UiState {
    calc: Calculadora,
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1HwndRenderTarget>,
    fonts: HashMap<(i32, i32), IDWriteTextFormat>,
    hover: Option<Target>,
    down: Option<Target>,
    dark: bool,
    sci_w: f32,
    sci_h: f32,
    /// Brilho das teclas (`g_glow` do C++): tecla → intensidade 0..=1.
    glow: HashMap<KeyId, f32>,
    glow_last: std::time::Instant,
}

/// Estado global da UI, só acedido pela thread da UI (como os globais do
/// original). `OnceLock` em vez de `static mut`: evita as referências a
/// `static mut` (`static_mut_refs`, erro na edition 2024). `UiState` não é
/// `Send` (interfaces COM do windows 0.52), por isso o `Sync` é declarado
/// aqui — seguro porque só a thread da UI toca no estado.
struct UiCell(UnsafeCell<Option<UiState>>);

// SAFETY: só a thread da UI acede ao estado, como os globais do original.
unsafe impl Sync for UiCell {}

static G: OnceLock<UiCell> = OnceLock::new();
static mut GHWND: HWND = HWND(0);

fn g_cell() -> &'static UnsafeCell<Option<UiState>> {
    &G.get_or_init(|| UiCell(UnsafeCell::new(None))).0
}

fn state() -> &'static mut UiState {
    // SAFETY: só a thread da UI toca no estado, como os globais do original.
    unsafe { (*g_cell().get()).as_mut().expect("ui da calculadora não inicializada") }
}

fn has_state() -> bool {
    // SAFETY: só a thread da UI toca no estado, como os globais do original.
    unsafe { (*g_cell().get()).is_some() }
}

fn hwnd() -> HWND {
    unsafe { GHWND }
}

fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    base.join("Shell")
}

fn load_all(calc: &mut Calculadora) -> (f32, f32) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut sci_w = 572.0f32;
    let mut sci_h = 347.0f32;
    if let Ok(t) = std::fs::read_to_string(dir.join("calculadora.txt")) {
        let cfg = Configuracao::from_kv(&t);
        sci_w = cfg.larg_cientifica as f32;
        sci_h = cfg.alt_cientifica as f32;
        calc.apply_config(&cfg);
    }
    if let Ok(t) = std::fs::read_to_string(dir.join("calculadora-historico.txt")) {
        calc.hist = Historico::from_text(&t);
    }
    (sci_w, sci_h)
}

fn save_all(st: &UiState) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut cfg = st.calc.config();
    cfg.larg_cientifica = st.sci_w as i32;
    cfg.alt_cientifica = st.sci_h as i32;
    let _ = std::fs::write(dir.join("calculadora.txt"), cfg.to_kv());
    let _ = std::fs::write(dir.join("calculadora-historico.txt"), st.calc.hist.to_text());
}

// -- geometria (ContentSize / BuildKeys / KeyRect do C++) --------------------

fn side(st: &UiState) -> f32 {
    if st.calc.sidebar {
        SBW
    } else {
        0.0
    }
}

fn conv_on(st: &UiState) -> bool {
    st.calc.converter && st.calc.modo != Modo::Programador
}

fn content_size(st: &UiState) -> (f32, f32) {
    let conv = if conv_on(st) { CONV_H } else { 0.0 };
    match st.calc.modo {
        Modo::Basica => (229.0, 405.0 + conv),
        Modo::Cientifica => (st.sci_w, st.sci_h + conv),
        Modo::Programador => (572.0, 442.0),
    }
}

fn keys_top(st: &UiState) -> f32 {
    let base = match st.calc.modo {
        Modo::Basica => 132.0,
        Modo::Cientifica => 113.0,
        Modo::Programador => 206.0,
    };
    base + if conv_on(st) { CONV_H } else { 0.0 }
}

fn build_keys(modo: Modo) -> Vec<KeyDef> {
    let mut keys: Vec<KeyDef> = Vec::new();
    // Teclado numérico (keypad do C++).
    let keypad = |keys: &mut Vec<KeyDef>, c0: i32, prog: bool| {
        let mut add = |id: KeyId, c: i32, r: i32, s: i32| keys.push(KeyDef { id, col: c, row: r, style: s });
        add(KeyId::Apagar, c0, 0, 2);
        add(KeyId::Limpar, c0 + 1, 0, 2);
        add(KeyId::Percentagem, c0 + 2, 0, 2);
        add(KeyId::Dividir, c0 + 3, 0, 3);
        add(KeyId::Digito(7), c0, 1, 1);
        add(KeyId::Digito(8), c0 + 1, 1, 1);
        add(KeyId::Digito(9), c0 + 2, 1, 1);
        add(KeyId::Multiplicar, c0 + 3, 1, 3);
        add(KeyId::Digito(4), c0, 2, 1);
        add(KeyId::Digito(5), c0 + 1, 2, 1);
        add(KeyId::Digito(6), c0 + 2, 2, 1);
        add(KeyId::Subtrair, c0 + 3, 2, 3);
        add(KeyId::Digito(1), c0, 3, 1);
        add(KeyId::Digito(2), c0 + 1, 3, 1);
        add(KeyId::Digito(3), c0 + 2, 3, 1);
        add(KeyId::Somar, c0 + 3, 3, 3);
        if prog {
            add(KeyId::BFlip, c0, 4, 1);
            add(KeyId::Digito(0), c0 + 1, 4, 1);
            add(KeyId::WFlip, c0 + 2, 4, 1);
        } else {
            add(KeyId::Negar, c0, 4, 1);
            add(KeyId::Digito(0), c0 + 1, 4, 1);
            add(KeyId::Ponto, c0 + 2, 4, 1);
        }
        add(KeyId::Igual, c0 + 3, 4, 3);
    };
    match modo {
        Modo::Basica => {
            keypad(&mut keys, 0, false);
            return keys;
        }
        Modo::Cientifica => {
            let fns: [[KeyId; 6]; 5] = [
                [KeyId::AbreParenteses, KeyId::FechaParenteses, KeyId::MemLimpar, KeyId::MemSomar, KeyId::MemSubtrair, KeyId::MemLer],
                [KeyId::Segunda, KeyId::Quadrado, KeyId::Cubo, KeyId::Potencia, KeyId::Exp, KeyId::DezX],
                [KeyId::Inverso, KeyId::RaizQuadrada, KeyId::RaizCubica, KeyId::RaizY, KeyId::Ln, KeyId::Log10],
                [KeyId::Factorial, KeyId::Seno, KeyId::Cosseno, KeyId::Tangente, KeyId::ConstE, KeyId::Ee],
                [KeyId::Aleatorio, KeyId::SenoH, KeyId::CossenoH, KeyId::TangenteH, KeyId::Pi, KeyId::Rad],
            ];
            for r in 0..5 {
                for c in 0..6 {
                    keys.push(KeyDef { id: fns[r][c], col: c as i32, row: r as i32, style: 0 });
                }
            }
            keypad(&mut keys, 6, false);
            return keys;
        }
        Modo::Programador => {
            let fns: [[KeyId; 4]; 5] = [
                [KeyId::And, KeyId::Or, KeyId::Digito(14), KeyId::Digito(15)],
                [KeyId::Nor, KeyId::Xor, KeyId::Digito(12), KeyId::Digito(13)],
                [KeyId::Shl, KeyId::Shr, KeyId::Digito(10), KeyId::Digito(11)],
                [KeyId::XShlY, KeyId::XShrY, KeyId::Ff, KeyId::ZeroZero],
                [KeyId::Dois, KeyId::Um, KeyId::Rol, KeyId::Ror],
            ];
            for r in 0..5 {
                for c in 0..4 {
                    let id = fns[r][c];
                    let s = if c >= 2 && matches!(id, KeyId::Digito(_)) { 1 } else { 0 };
                    keys.push(KeyDef { id, col: c as i32, row: r as i32, style: s });
                }
            }
            keypad(&mut keys, 4, true);
            return keys;
        }
    }
}

fn key_rect(k: &KeyDef, st: &UiState, cw: f32, ch: f32) -> D2D_RECT_F {
    let x0 = side(st);
    let w = cw - x0;
    let h = ch;
    let top = keys_top(st);
    if st.calc.modo == Modo::Basica {
        let d = 47.5f32;
        let cx = x0 + 34.5 + 53.5 * k.col as f32;
        let cy = top + d / 2.0 + 53.1 * k.row as f32;
        return D2D_RECT_F { left: cx - d / 2.0, top: cy - d / 2.0, right: cx + d / 2.0, bottom: cy + d / 2.0 };
    }
    let cols = if st.calc.modo == Modo::Cientifica { 10 } else { 8 };
    let mx = 13.0f32;
    let gx = 11.5f32;
    let gy = 5.0f32;
    let bottom = 10.5f32;
    let kw = (w - 2.0 * mx - gx * (cols - 1) as f32) / cols as f32;
    let kh = (h - bottom - top - gy * 4.0) / 5.0;
    let x = x0 + mx + k.col as f32 * (kw + gx);
    let y = top + k.row as f32 * (kh + gy);
    D2D_RECT_F { left: x, top: y, right: x + kw, bottom: y + kh }
}

fn key_enabled(id: KeyId, st: &UiState) -> bool {
    if st.calc.modo != Modo::Programador {
        return true;
    }
    if let KeyId::Digito(n) = id {
        return (n as u32) < st.calc.prog.base;
    }
    if id == KeyId::Ff {
        return st.calc.prog.base == 16;
    }
    true
}

/// `KeyLabel(id)` do C++ (texto simples; os sobrescritos do original
/// `Markup` são aqui caracteres Unicode: `x²`, `sin⁻¹`, …).
fn key_label(id: KeyId, st: &UiState) -> String {
    let c = &st.calc;
    if let KeyId::Digito(n) = id {
        return if n < 10 {
            ((b'0' + n) as char).to_string()
        } else {
            ((b'A' + n - 10) as char).to_string()
        };
    }
    let s = c.second;
    match id {
        KeyId::Somar => "+".to_string(),
        KeyId::Subtrair => "−".to_string(),
        KeyId::Multiplicar => "×".to_string(),
        KeyId::Dividir => "÷".to_string(),
        KeyId::Apagar => "⌫".to_string(),
        KeyId::Ponto => c.sep.decimal.to_string(),
        KeyId::Limpar => {
            if c.clear_is_c() {
                "C".to_string()
            } else {
                "AC".to_string()
            }
        }
        KeyId::Percentagem => {
            if c.modo == Modo::Programador {
                "mod".to_string()
            } else {
                "%".to_string()
            }
        }
        KeyId::Negar => "+/-".to_string(),
        KeyId::Igual => {
            if c.rpn && c.modo != Modo::Programador {
                "enter".to_string()
            } else {
                "=".to_string()
            }
        }
        KeyId::AbreParenteses => {
            if c.rpn {
                "x⇄y".to_string()
            } else {
                "(".to_string()
            }
        }
        KeyId::FechaParenteses => {
            if c.rpn {
                "R↓".to_string()
            } else {
                ")".to_string()
            }
        }
        KeyId::MemLimpar => "mc".to_string(),
        KeyId::MemSomar => "m+".to_string(),
        KeyId::MemSubtrair => "m-".to_string(),
        KeyId::MemLer => "mr".to_string(),
        KeyId::Segunda => "2nd".to_string(),
        KeyId::Quadrado => "x²".to_string(),
        KeyId::Cubo => "x³".to_string(),
        KeyId::Potencia => "xʸ".to_string(),
        KeyId::Exp => {
            if s {
                "yˣ".to_string()
            } else {
                "eˣ".to_string()
            }
        }
        KeyId::DezX => {
            if s {
                "2ˣ".to_string()
            } else {
                "10ˣ".to_string()
            }
        }
        KeyId::Inverso => "1/x".to_string(),
        KeyId::RaizQuadrada => "²√x".to_string(),
        KeyId::RaizCubica => "³√x".to_string(),
        KeyId::RaizY => "ʸ√x".to_string(),
        KeyId::Ln => {
            if s {
                "log_y".to_string()
            } else {
                "ln".to_string()
            }
        }
        KeyId::Log10 => {
            if s {
                "log₂".to_string()
            } else {
                "log₁₀".to_string()
            }
        }
        KeyId::Factorial => "x!".to_string(),
        KeyId::Seno => {
            if s {
                "sin⁻¹".to_string()
            } else {
                "sin".to_string()
            }
        }
        KeyId::Cosseno => {
            if s {
                "cos⁻¹".to_string()
            } else {
                "cos".to_string()
            }
        }
        KeyId::Tangente => {
            if s {
                "tan⁻¹".to_string()
            } else {
                "tan".to_string()
            }
        }
        KeyId::SenoH => {
            if s {
                "sinh⁻¹".to_string()
            } else {
                "sinh".to_string()
            }
        }
        KeyId::CossenoH => {
            if s {
                "cosh⁻¹".to_string()
            } else {
                "cosh".to_string()
            }
        }
        KeyId::TangenteH => {
            if s {
                "tanh⁻¹".to_string()
            } else {
                "tanh".to_string()
            }
        }
        KeyId::ConstE => "e".to_string(),
        KeyId::Ee => "EE".to_string(),
        KeyId::Aleatorio => "Rand".to_string(),
        KeyId::Pi => "π".to_string(),
        KeyId::Rad => {
            if c.rad {
                "Deg".to_string()
            } else {
                "Rad".to_string()
            }
        }
        KeyId::And => "AND".to_string(),
        KeyId::Or => "OR".to_string(),
        KeyId::Xor => "XOR".to_string(),
        KeyId::Nor => "NOR".to_string(),
        KeyId::Shl => "<<".to_string(),
        KeyId::Shr => ">>".to_string(),
        KeyId::XShlY => "X<<Y".to_string(),
        KeyId::XShrY => "X>>Y".to_string(),
        KeyId::Rol => "RoL".to_string(),
        KeyId::Ror => "RoR".to_string(),
        KeyId::Dois => "2's".to_string(),
        KeyId::Um => "1's".to_string(),
        KeyId::ZeroZero => "00".to_string(),
        KeyId::Ff => "FF".to_string(),
        KeyId::BFlip => "flip₈".to_string(),
        KeyId::WFlip => "flip₁₆".to_string(),
        _ => String::new(),
    }
}

// -- desenho Direct2D/DirectWrite -------------------------------------------

fn brush(rt: &ID2D1HwndRenderTarget, color: &D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(color, None).ok() }
}

fn text_format(st: &mut UiState, size: f32, weight: DWRITE_FONT_WEIGHT) -> Option<IDWriteTextFormat> {
    let key = ((size * 10.0) as i32, weight.0);
    if let Some(f) = st.fonts.get(&key) {
        return Some(f.clone());
    }
    let f = unsafe {
        st.dw.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )
    }
    .ok()?;
    st.fonts.insert(key, f.clone());
    Some(f)
}

fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    st: &mut UiState,
    text: &str,
    rect: &D2D_RECT_F,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    color: &D2D1_COLOR_F,
    align: DWRITE_TEXT_ALIGNMENT,
) {
    let Some(fmt) = text_format(st, size, weight) else { return };
    unsafe {
        let _ = fmt.SetTextAlignment(align);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    }
    let Some(br) = brush(rt, color) else { return };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        rt.DrawText(
            &utf16,
            &fmt,
            rect,
            &br,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

fn fill_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.FillRoundedRectangle(&rr, &br) };
}

fn draw_rounded(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, radius: f32, color: &D2D1_COLOR_F, width: f32) {
    let Some(br) = brush(rt, color) else { return };
    let rr = D2D1_ROUNDED_RECT { rect: *r, radiusX: radius, radiusY: radius };
    unsafe { rt.DrawRoundedRectangle(&rr, &br, width, None) };
}

fn fill_rect(rt: &ID2D1HwndRenderTarget, r: &D2D_RECT_F, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    unsafe { rt.FillRectangle(r, &br) };
}

fn fill_ellipse(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, rx: f32, ry: f32, color: &D2D1_COLOR_F) {
    let Some(br) = brush(rt, color) else { return };
    let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rx, radiusY: ry };
    unsafe { rt.FillEllipse(&e, &br) };
}

fn client_size(hwnd: HWND) -> (f32, f32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32)
}

fn side_btn_center(st: &UiState) -> (f32, f32) {
    let x = side(st) + if st.calc.modo == Modo::Basica { 123.5 } else { 105.5 };
    (x, 26.0)
}

fn mode_btn_center(st: &UiState, cw: f32) -> (f32, f32) {
    let _ = st;
    (cw - 26.5, 26.0)
}

fn conv_mid(st: &UiState) -> f32 {
    TB + (keys_top(st) - 4.0 - TB) / 2.0
}

/// `ConvUnitRect(which)` do C++ (a largura usa uma estimativa de texto).
fn conv_unit_rect(st: &UiState, cw: f32, which: usize) -> D2D_RECT_F {
    let cat = &CATEGORIAS[st.calc.conv_cat];
    let u = &cat.unidades[if which == 0 { st.calc.conv_from } else { st.calc.conv_to }];
    let w = u.simbolo.chars().count() as f32 * 9.0 + 30.0;
    let right = cw - 13.0;
    let mid = conv_mid(st);
    let cy = if which == 0 {
        TB + (mid - TB) / 2.0 + 4.0
    } else {
        mid + (keys_top(st) - 4.0 - mid) / 2.0 + 2.0
    };
    D2D_RECT_F { left: right - w, top: cy - 12.0, right, bottom: cy + 12.0 }
}

fn bit_rect(st: &UiState, cw: f32, b: i32) -> D2D_RECT_F {
    let left = side(st) + 13.0;
    let right = cw - 13.0;
    let row = if b >= 32 { 0 } else { 1 };
    let pos = 31 - (b % 32);
    let gw = (right - left) / 8.0;
    let cw_ = (gw - 12.0) / 4.0;
    let x = left + (pos / 4) as f32 * gw + (pos % 4) as f32 * cw_;
    let y = 114.0 + row as f32 * 32.0;
    D2D_RECT_F { left: x, top: y, right: x + cw_, bottom: y + 18.0 }
}

fn base_rect(st: &UiState, i: i32) -> D2D_RECT_F {
    let x = side(st) + 13.0 + i as f32 * 40.0;
    D2D_RECT_F { left: x, top: 180.0, right: x + 36.0, bottom: 200.0 }
}

fn draw_sidebar(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, pal: &Pal) {
    if !st.calc.sidebar {
        return;
    }
    fill_rect(rt, &D2D_RECT_F { left: 0.0, top: 0.0, right: SBW, bottom: ch }, &pal.sidebar);
    fill_rect(rt, &D2D_RECT_F { left: SBW - 0.5, top: 0.0, right: SBW, bottom: ch }, &pal.line);
    if st.calc.hist.is_empty() {
        draw_text(
            rt,
            st,
            "Sem Histórico",
            &D2D_RECT_F { left: 0.0, top: ch / 2.0 - 20.0, right: SBW, bottom: ch / 2.0 + 20.0 },
            13.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            &pal.sub,
            DWRITE_TEXT_ALIGNMENT_CENTER,
        );
        return;
    }
    // Copiar os dados primeiro: desenhar pede `&mut UiState` (cache de fontes).
    let rows: Vec<(String, f64)> = st
        .calc
        .hist
        .itens
        .iter()
        .map(|h| (render_tokens_plain(&h.toks), h.valor))
        .collect();
    for (i, (expr, valor)) in rows.iter().enumerate() {
        let y = TB + 4.0 + i as f32 * HIST_H;
        if y + HIST_H < TB || y > ch {
            continue;
        }
        draw_text(
            rt,
            st,
            expr,
            &D2D_RECT_F { left: 18.0, top: y, right: SBW - 8.0, bottom: y + 19.0 },
            13.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            &pal.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        draw_text(
            rt,
            st,
            &format_num(*valor, 12, true, &Separadores::default()),
            &D2D_RECT_F { left: 18.0, top: y + 22.0, right: SBW - 8.0, bottom: y + 46.0 },
            19.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            &pal.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
    }
    let _ = cw;
}

fn draw_display(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, pal: &Pal) {
    let left = side(st) + 14.0;
    let right = cw - 13.0;
    let basic = st.calc.modo == Modo::Basica;
    let (grey_size, big_size, grey_base, big_base) = if basic {
        (21.0, 32.0, 80.0, 118.0)
    } else {
        (17.0, 27.0, 68.0, 101.0)
    };
    let sig = if basic { 10 } else { 15 };

    if st.calc.modo == Modo::Programador {
        let v = st.calc.prog.cur();
        let big = if st.calc.prog.err {
            "Erro".to_string()
        } else {
            prog_fmt(v, st.calc.prog.base, &Separadores::default())
        };
        draw_text(
            rt,
            st,
            &big,
            &D2D_RECT_F { left, top: big_base - 32.0, right, bottom: big_base + 10.0 },
            big_size,
            DWRITE_FONT_WEIGHT_NORMAL,
            &pal.text,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        );
        for (i, base) in [16, 10, 8].iter().enumerate() {
            let nome = match base {
                16 => "HEX",
                10 => "DEC",
                _ => "OCT",
            };
            let txt = format!("{nome}  {}", prog_fmt(v, *base, &Separadores::default()));
            draw_text(
                rt,
                st,
                &txt,
                &D2D_RECT_F { left, top: 54.0 + i as f32 * 16.0, right, bottom: 70.0 + i as f32 * 16.0 },
                11.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                &pal.sub,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        // Bits (64) como texto, uma linha por grupo de 32.
        let mut bits = String::new();
        for b in (0..64).rev() {
            bits.push(if (v >> b) & 1 == 1 { '1' } else { '0' });
            if b % 8 == 0 && b > 0 {
                bits.push(' ');
            }
        }
        draw_text(
            rt,
            st,
            &bits,
            &D2D_RECT_F { left, top: 118.0, right, bottom: 136.0 },
            13.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            &pal.text,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        return;
    }

    if conv_on(st) {
        let cat = &CATEGORIAS[st.calc.conv_cat];
        let cur = st.calc.current_value();
        let from_txt = if !st.calc.rpn && !st.calc.done && !st.calc.toks.is_empty() {
            render_tokens_plain(&st.calc.toks)
        } else {
            format_num(cur, 10, true, &Separadores::default())
        };
        let to_txt = format_num(st.calc.convert_value(cur), 10, true, &Separadores::default());
        draw_text(
            rt,
            st,
            cat.nome,
            &D2D_RECT_F { left: side(st) + 14.0, top: TB - 6.0, right: cw - 13.0, bottom: TB + 10.0 },
            11.0,
            DWRITE_FONT_WEIGHT_MEDIUM,
            &pal.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        for which in 0..2 {
            let ur = conv_unit_rect(st, cw, which);
            fill_rounded(rt, &ur, 12.0, &pal.key[0]);
            let u = &cat.unidades[if which == 0 { st.calc.conv_from } else { st.calc.conv_to }];
            draw_text(
                rt,
                st,
                u.simbolo,
                &D2D_RECT_F { left: ur.left + 10.0, top: ur.top, right: ur.right, bottom: ur.bottom },
                14.0,
                DWRITE_FONT_WEIGHT_MEDIUM,
                &pal.text,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            let txt = if which == 0 { &from_txt } else { &to_txt };
            draw_text(
                rt,
                st,
                txt,
                &D2D_RECT_F { left, top: ur.top - 10.0, right: ur.left - 10.0, bottom: ur.bottom + 10.0 },
                30.0,
                DWRITE_FONT_WEIGHT_NORMAL,
                &pal.text,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
            );
        }
        return;
    }

    // Visor normal (DrawStdDisplay).
    let (grey, big) = if st.calc.rpn {
        let grey = if st.calc.rpn_state.stack.len() >= if st.calc.rpn_state.entering { 1 } else { 2 } {
            let idx = st.calc.rpn_state.stack.len() - if st.calc.rpn_state.entering { 1 } else { 2 };
            format_num(st.calc.rpn_state.stack[idx], sig, true, &Separadores::default())
        } else {
            String::new()
        };
        let big = if st.calc.rpn_state.entering {
            format_typed(&st.calc.rpn_state.entry, &Separadores::default())
        } else {
            format_num(st.calc.rpn_state.stack.last().copied().unwrap_or(0.0), sig, true, &Separadores::default())
        };
        (grey, big)
    } else if st.calc.done {
        (render_tokens_plain(&st.calc.done_expr), format_num(st.calc.ans, sig, true, &Separadores::default()))
    } else if st.calc.toks.is_empty() {
        (String::new(), format_num(0.0, sig, true, &Separadores::default()))
    } else {
        let grey = match st.calc.preview() {
            Some(v) => format_num(v, sig, true, &Separadores::default()),
            None => String::new(),
        };
        (grey, render_tokens_plain(&st.calc.toks))
    };
    if !grey.is_empty() {
        draw_text(
            rt,
            st,
            &grey,
            &D2D_RECT_F { left, top: grey_base - grey_size, right, bottom: grey_base + 4.0 },
            grey_size,
            DWRITE_FONT_WEIGHT_NORMAL,
            &pal.sub,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        );
    }
    draw_text(
        rt,
        st,
        &big,
        &D2D_RECT_F { left: left + if st.calc.rad && !basic { 34.0 } else { 0.0 }, top: big_base - big_size, right, bottom: big_base + 6.0 },
        big_size,
        DWRITE_FONT_WEIGHT_NORMAL,
        &pal.text,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
    );
    if st.calc.rad && !basic {
        draw_text(
            rt,
            st,
            "Rad",
            &D2D_RECT_F { left, top: big_base - 13.0, right: left + 34.0, bottom: big_base + 6.0 },
            13.0,
            DWRITE_FONT_WEIGHT_NORMAL,
            &pal.sub,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
    }
}

fn draw_keys(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, ch: f32, pal: &Pal) {
    let keys = build_keys(st.calc.modo);
    for (i, k) in keys.iter().enumerate() {
        let r = key_rect(k, st, cw, ch);
        let mut style = k.style;
        if k.id == KeyId::Segunda && st.calc.second {
            style = 2;
        }
        if st.calc.modo == Modo::Programador && k.id == KeyId::Igual {
            style = 3;
        }
        let en = key_enabled(k.id, st);
        let mut c = pal.key[style as usize];
        if st.hover == Some(Target::Key(i)) && en {
            c = pal.hover;
        }
        // Brilho (`g_glow` do C++): mistura em direcção ao branco
        // (modo escuro ou tecla de operador) ou ao preto.
        if let Some(g) = st.glow.get(&k.id) {
            if *g > 0.0 {
                let toward = if st.dark || style == 3 { rgb(255, 255, 255) } else { rgb(0, 0, 0) };
                let f = *g * if style == 3 { 0.4 } else if st.dark { 0.32 } else { 0.14 };
                c = mix(c, toward, f);
            }
        }
        let rad = ((r.right - r.left).min(r.bottom - r.top)) / 2.0;
        fill_rounded(rt, &r, rad, &c);
        if st.down == Some(Target::Key(i)) {
            draw_rounded(rt, &r, rad, &pal.text, 1.5);
        }
        let lab = key_label(k.id, st);
        let size = if st.calc.modo == Modo::Basica {
            if matches!(k.id, KeyId::Digito(_) | KeyId::Ponto) { 23.0 } else { 20.0 }
        } else if lab.len() > 4 {
            14.0
        } else {
            16.5
        };
        let tc = if !en {
            pal.disabled
        } else if style == 3 {
            rgb(255, 255, 255)
        } else {
            pal.text
        };
        draw_text(rt, st, &lab, &r, size, DWRITE_FONT_WEIGHT_NORMAL, &tc, DWRITE_TEXT_ALIGNMENT_CENTER);
    }
}

fn draw_round_buttons(rt: &ID2D1HwndRenderTarget, st: &mut UiState, cw: f32, pal: &Pal) {
    let (sx, sy) = side_btn_center(st);
    let (mx, my) = mode_btn_center(st, cw);
    let on = st.calc.sidebar;
    fill_ellipse(rt, sx, sy, 18.0, 18.0, if on { &pal.key[2] } else { &pal.key[0] });
    fill_ellipse(rt, mx, my, 18.0, 18.0, &pal.key[0]);
    draw_text(
        rt,
        st,
        "≡",
        &D2D_RECT_F { left: sx - 18.0, top: sy - 18.0, right: sx + 18.0, bottom: sy + 18.0 },
        16.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        &pal.text,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
    draw_text(
        rt,
        st,
        "▦",
        &D2D_RECT_F { left: mx - 18.0, top: my - 18.0, right: mx + 18.0, bottom: my + 18.0 },
        14.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        &pal.text,
        DWRITE_TEXT_ALIGNMENT_CENTER,
    );
    // Bases do modo programador.
    if st.calc.modo == Modo::Programador {
        for (i, b) in [8, 10, 16].iter().enumerate() {
            let r = base_rect(st, i as i32);
            let sel = st.calc.prog.base == *b as u32;
            fill_rounded(rt, &r, 10.0, if sel { &pal.key[2] } else { &pal.key[0] });
            draw_text(
                rt,
                st,
                &b.to_string(),
                &r,
                12.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                &pal.text,
                DWRITE_TEXT_ALIGNMENT_CENTER,
            );
        }
    }
}

/// `Render()` do C++.
fn render(hwnd: HWND) {
    let st = state();
    let (cw, ch) = client_size(hwnd);
    if st.rt.is_none() {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: cw as u32, height: ch as u32 },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        match unsafe { st.factory.CreateHwndRenderTarget(&props, &hprops) } {
            Ok(rt) => {
                unsafe { rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE) };
                st.rt = Some(rt);
            }
            Err(_) => return,
        }
    }
    let rt = match &st.rt {
        Some(rt) => rt.clone(),
        None => return,
    };
    let pal = colors(st.dark);
    unsafe { rt.BeginDraw() };
    unsafe { rt.Clear(Some(&pal.bg)) };
    draw_sidebar(&rt, st, cw, ch, &pal);
    draw_display(&rt, st, cw, &pal);
    draw_keys(&rt, st, cw, ch, &pal);
    draw_round_buttons(&rt, st, cw, &pal);
    let _ = unsafe { rt.EndDraw(None, None) };
}

// -- hit-testing e acções (HitTarget / PressKey do C++) ----------------------

fn in_rect(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn in_circle(cx: f32, cy: f32, r: f32, x: f32, y: f32) -> bool {
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= r * r
}

fn hit_target(st: &UiState, cw: f32, ch: f32, x: f32, y: f32) -> Option<Target> {
    let (sx, sy) = side_btn_center(st);
    if in_circle(sx, sy, 18.0, x, y) {
        return Some(Target::SideBtn);
    }
    let (mx, my) = mode_btn_center(st, cw);
    if in_circle(mx, my, 18.0, x, y) {
        return Some(Target::ModeBtn);
    }
    if st.calc.sidebar && x < SBW && y >= TB {
        let idx = ((y - TB - 4.0) / HIST_H).floor() as usize;
        if idx < st.calc.hist.len() {
            return Some(Target::Hist(idx));
        }
    }
    let keys = build_keys(st.calc.modo);
    for (i, k) in keys.iter().enumerate() {
        if in_rect(&key_rect(k, st, cw, ch), x, y) {
            return Some(Target::Key(i));
        }
    }
    if conv_on(st) {
        for w in 0..2 {
            if in_rect(&conv_unit_rect(st, cw, w), x, y) {
                return Some(Target::Conv(w));
            }
        }
        let mid = conv_mid(st);
        if in_circle(side(st) + 26.0, mid + 2.0, 14.0, x, y) {
            return Some(Target::Conv(2));
        }
    }
    if st.calc.modo == Modo::Programador {
        for b in 0..64 {
            if in_rect(&bit_rect(st, cw, b), x, y) {
                return Some(Target::Bit(b as usize));
            }
        }
        for i in 0..3 {
            if in_rect(&base_rect(st, i), x, y) {
                return Some(Target::Base(i as usize));
            }
        }
    }
    None
}

/// Executa a acção de um alvo clicado (o `PressKey` + ramos de `WndProc`).
/// Devolve `true` quando a janela precisa de `apply_layout()` — a chamada
/// é feita pelo chamador, depois de largar o `&mut UiState`, para não haver
/// dois `&mut` para o mesmo estado global.
fn activate_target(st: &mut UiState, target: Target, cw: f32, ch: f32) -> bool {
    let mut layout = false;
    match target {
        Target::Key(i) => {
            let keys = build_keys(st.calc.modo);
            if let Some(k) = keys.get(i) {
                if key_enabled(k.id, st) {
                    st.calc.press(k.id);
                }
            }
        }
        Target::SideBtn => {
            st.calc.sidebar = !st.calc.sidebar;
            layout = true;
        }
        Target::ModeBtn => {
            layout = mode_menu(st, cw);
        }
        Target::Hist(i) => {
            st.calc.use_history(i);
        }
        Target::Conv(which) => {
            if which == 2 {
                std::mem::swap(&mut st.calc.conv_from, &mut st.calc.conv_to);
                save_all(st);
            } else {
                unit_menu(st, which, cw);
            }
        }
        Target::Bit(b) => {
            let v = st.calc.prog.cur() ^ (1u64 << b);
            st.calc.prog.set(v);
        }
        Target::Base(i) => {
            st.calc.prog.base = [8, 10, 16][i];
            save_all(st);
        }
    }
    let _ = (cw, ch);
    layout
}

/// `ApplyLayout()` do C++ (redimensiona a janela ao conteúdo).
fn apply_layout() {
    let st = state();
    let (w, h) = content_size(st);
    let scale = (unsafe { GetDpiForWindow(hwnd()) }) as f32 / 96.0;
    let ww = ((w + side(st)) * scale).round() as i32;
    let hh = (h * scale).round() as i32;
    unsafe {
        let _ = SetWindowPos(hwnd(), HWND::default(), 0, 0, ww, hh, SWP_NOMOVE | SWP_NOZORDER);
    }
    save_all(st);
    invalidate();
}

fn invalidate() {
    unsafe {
        let _ = InvalidateRect(hwnd(), None, BOOL::from(false));
    }
}

fn scale() -> f32 {
    (unsafe { GetDpiForWindow(hwnd()) }) as f32 / 96.0
}

fn mouse_point(lparam: LPARAM) -> (f32, f32) {
    let s = scale();
    let raw = lparam.0 as i32;
    let x = ((raw << 16) >> 16) as f32 / s;
    let y = (raw >> 16) as f32 / s;
    (x, y)
}

// -- área de transferência, menus e brilho (Copy/Paste, ModeMenu, UnitMenu,
//    HistoryMenu, Flash/Tick do C++) -----------------------------------------

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, f: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * f,
        g: a.g + (b.g - a.g) * f,
        b: a.b + (b.b - a.b) * f,
        a: a.a + (b.a - a.a) * f,
    }
}

/// `Copy(text)` do C++: texto Unicode para a área de transferência.
fn copy_to_clipboard(text: &str) {
    unsafe {
        if OpenClipboard(hwnd()).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w = wide_z(text);
        let bytes = w.len() * 2;
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let p = GlobalLock(h);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, p as *mut u8, bytes);
                let _ = GlobalUnlock(h);
                // No windows 0.52 `HGLOBAL` envolve um ponteiro e
                // `HANDLE` um `isize`.
                let _ = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(h.0 as isize));
            }
        }
        let _ = CloseClipboard();
    }
}

/// `Paste()` do C++ (só a leitura da área de transferência; o
/// `Calculadora::paste` faz o resto).
fn paste_from_clipboard() -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd()).is_err() {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let hg = HGLOBAL(h.0 as *mut _);
        let p = GlobalLock(hg);
        let mut out = None;
        if !p.is_null() {
            let mut len = 0usize;
            while *(p as *const u16).add(len) != 0 {
                len += 1;
            }
            out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len)));
            let _ = GlobalUnlock(hg);
        }
        let _ = CloseClipboard();
        out
    }
}

fn menu_item(menu: HMENU, label: &str, id: usize, checked: bool, disabled: bool) {
    let wlabel = wide_z(label);
    let flags = MF_STRING
        | if checked { MF_CHECKED } else { MENU_ITEM_FLAGS(0) }
        | if disabled { MF_DISABLED } else { MENU_ITEM_FLAGS(0) };
    unsafe {
        let _ = AppendMenuW(menu, flags, id, PCWSTR(wlabel.as_ptr()));
    }
}

fn menu_separator(menu: HMENU) {
    unsafe {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    }
}

/// `ModeMenu` do C++ (menu Win32 simples; o original desenhava o
/// menu com `ctxmenu`). Devolve `true` quando o modo/conversor mudou
/// e a janela precisa de `apply_layout()`.
fn mode_menu(st: &mut UiState, cw: f32) -> bool {
    let menu = match unsafe { CreatePopupMenu() } {
        Ok(m) => m,
        Err(_) => return false,
    };
    let cur = st.calc.modo;
    menu_item(menu, "Básica\tCtrl+1", 1, cur == Modo::Basica, false);
    menu_item(menu, "Científica\tCtrl+2", 2, cur == Modo::Cientifica, false);
    menu_item(menu, "Programador\tCtrl+3", 3, cur == Modo::Programador, false);
    menu_separator(menu);
    menu_item(menu, "Converter", 4, st.calc.converter && cur != Modo::Programador, cur == Modo::Programador);
    menu_item(menu, "Modo RPN\tCtrl+R", 5, st.calc.rpn && cur != Modo::Programador, cur == Modo::Programador);
    menu_separator(menu);
    menu_item(menu, "Notas Matemáticas…", 6, false, true);
    let (mx, my) = mode_btn_center(st, cw);
    let sc = scale();
    let mut pt = POINT { x: ((mx + 18.0 - 196.0) * sc).round() as i32, y: ((my + 18.0 + 6.0) * sc).round() as i32 };
    let mut layout = false;
    unsafe {
        let _ = ClientToScreen(hwnd(), &mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd(), None);
        let _ = DestroyMenu(menu);
        match cmd.0 {
            1 => {
                st.calc.set_modo(Modo::Basica);
                layout = true;
            }
            2 => {
                st.calc.set_modo(Modo::Cientifica);
                layout = true;
            }
            3 => {
                st.calc.set_modo(Modo::Programador);
                layout = true;
            }
            4 => {
                st.calc.converter = !st.calc.converter;
                layout = true;
            }
            5 => {
                // Igual ao atalho Ctrl+R já existente.
                st.calc.rpn = !st.calc.rpn;
                st.calc.rpn_state.stack.clear();
                st.calc.rpn_state.entering = false;
                st.calc.toks.clear();
                st.calc.done = false;
                save_all(st);
            }
            _ => {}
        }
        if layout {
            save_all(st);
        }
    }
    layout
}

/// `UnitMenu(which)` do C++: submenus por categoria, id `1 + c*100 + u`.
fn unit_menu(st: &mut UiState, which: usize, cw: f32) {
    let menu = match unsafe { CreatePopupMenu() } {
        Ok(m) => m,
        Err(_) => return,
    };
    let cur = if which == 0 { st.calc.conv_from } else { st.calc.conv_to };
    for (c, cat) in CATEGORIAS.iter().enumerate() {
        let sub = match unsafe { CreatePopupMenu() } {
            Ok(m) => m,
            Err(_) => continue,
        };
        for (u, unit) in cat.unidades.iter().enumerate() {
            let label = format!("{} ({})", unit.nome, unit.simbolo);
            menu_item(sub, &label, 1 + c * 100 + u, c == st.calc.conv_cat && u == cur, false);
        }
        let wcat = wide_z(cat.nome);
        let flags = MF_POPUP | if c == st.calc.conv_cat { MF_CHECKED } else { MENU_ITEM_FLAGS(0) };
        unsafe {
            let _ = AppendMenuW(menu, flags, sub.0 as usize, PCWSTR(wcat.as_ptr()));
        }
    }
    let r = conv_unit_rect(st, cw, which);
    let sc = scale();
    let mut pt = POINT { x: (r.left * sc).round() as i32, y: ((r.bottom + 4.0) * sc).round() as i32 };
    unsafe {
        let _ = ClientToScreen(hwnd(), &mut pt);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd(), None);
        let _ = DestroyMenu(menu);
        let id = cmd.0;
        if id > 0 {
            let c = ((id - 1) / 100) as usize;
            let u = ((id - 1) % 100) as usize;
            if c < CATEGORIAS.len() && u < CATEGORIAS[c].unidades.len() {
                if c != st.calc.conv_cat {
                    st.calc.conv_cat = c;
                    let other = if u == 0 { 1 } else { 0 };
                    if which == 0 {
                        st.calc.conv_from = u;
                        st.calc.conv_to = other;
                    } else {
                        st.calc.conv_to = u;
                        st.calc.conv_from = other;
                    }
                } else if which == 0 {
                    st.calc.conv_from = u;
                } else {
                    st.calc.conv_to = u;
                }
                save_all(st);
            }
        }
    }
}

/// `HistoryMenu(i, screen)` do C++.
fn history_menu(st: &mut UiState, i: i32, pt: POINT) {
    let menu = match unsafe { CreatePopupMenu() } {
        Ok(m) => m,
        Err(_) => return,
    };
    let has = i >= 0;
    menu_item(menu, "Copiar Resultado", 1, false, !has);
    menu_item(menu, "Copiar Expressão", 2, false, !has);
    menu_item(menu, "Apagar", 3, false, !has);
    menu_separator(menu);
    menu_item(menu, "Limpar Histórico", 4, false, st.calc.hist.is_empty());
    let cmd = unsafe { TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd(), None) };
    unsafe {
        let _ = DestroyMenu(menu);
    }
    match cmd.0 {
        1 | 2 if has => {
            if let Some(h) = st.calc.hist.itens.get(i as usize).cloned() {
                if cmd.0 == 1 {
                    copy_to_clipboard(&plain_num(h.valor));
                } else {
                    copy_to_clipboard(&render_tokens_plain(&h.toks));
                }
            }
        }
        3 if has => {
            st.calc.hist.itens.remove(i as usize);
            save_all(st);
        }
        4 => {
            st.calc.hist.itens.clear();
            save_all(st);
        }
        _ => {}
    }
    invalidate();
}

/// Menu Copiar/Colar do visor (o C++ mostra-o no `WM_NCRBUTTONUP`).
fn copy_paste_menu(pt: POINT) {
    let menu = match unsafe { CreatePopupMenu() } {
        Ok(m) => m,
        Err(_) => return,
    };
    menu_item(menu, "Copiar\tCtrl+C", 1, false, false);
    menu_item(menu, "Colar\tCtrl+V", 2, false, false);
    let cmd = unsafe { TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd(), None) };
    unsafe {
        let _ = DestroyMenu(menu);
    }
    match cmd.0 {
        1 => copy_to_clipboard(&state().calc.copy_text()),
        2 => {
            if let Some(t) = paste_from_clipboard() {
                state().calc.paste(&t);
                invalidate();
            }
        }
        _ => {}
    }
}

// -- WndProc -----------------------------------------------------------------

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Aceder ao estado global fora do `match` para não o pedir em cada ramo.
    let have_state = has_state();
    match msg {
        WM_PAINT => {
            if have_state {
                let mut ps = PAINTSTRUCT::default();
                unsafe { BeginPaint(hwnd, &mut ps) };
                render(hwnd);
                unsafe { EndPaint(hwnd, &ps) };
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_CLOSE => {
            if have_state {
                save_all(state());
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            if have_state {
                let st = state();
                if let Some(rt) = &st.rt {
                    let w = (lparam.0 as u32 & 0xffff) as u32;
                    let h = ((lparam.0 as u32 >> 16) & 0xffff) as u32;
                    let _ = rt.Resize(&D2D_SIZE_U { width: w, height: h });
                }
                // Modo científico redimensionável (WM_SIZE do C++).
                if st.calc.modo == Modo::Cientifica {
                    let (cw, ch) = client_size(hwnd);
                    let nw = cw - side(st);
                    let nh = ch - if conv_on(st) { CONV_H } else { 0.0 };
                    if (nw - st.sci_w).abs() > 1.0 || (nh - st.sci_h).abs() > 1.0 {
                        st.sci_w = nw.max(480.0);
                        st.sci_h = nh.max(300.0);
                    }
                }
                invalidate();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if have_state {
                state().rt = None;
                invalidate();
            }
            LRESULT(0)
        }
        WM_TIMER => {
            // `Tick()` do C++: o brilho decai `dt / 0.25`.
            if have_state {
                let st = state();
                let dt = st.glow_last.elapsed().as_secs_f32();
                st.glow_last = std::time::Instant::now();
                let mut any = false;
                st.glow.retain(|_, v| {
                    *v -= dt / 0.25;
                    if *v > 0.0 {
                        any = true;
                        true
                    } else {
                        false
                    }
                });
                if !any {
                    unsafe { let _ = KillTimer(hwnd, 1); };
                }
                invalidate();
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            if have_state {
                let st = state();
                let (w, h) = content_size(st);
                let sc = scale();
                let mm = lparam.0 as *mut MINMAXINFO;
                if !mm.is_null() {
                    let wp = ((w + side(st)) * sc).round() as i32;
                    let hp = (h * sc).round() as i32;
                    if st.calc.modo == Modo::Cientifica {
                        (*mm).ptMinTrackSize = POINT { x: ((480.0 + side(st)) * sc).round() as i32, y: ((300.0 + if conv_on(st) { CONV_H } else { 0.0 }) * sc).round() as i32 };
                    } else {
                        (*mm).ptMinTrackSize = POINT { x: wp, y: hp };
                        (*mm).ptMaxTrackSize = POINT { x: wp, y: hp };
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if have_state {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                if ctrl {
                    match wparam.0 as u8 {
                        b'C' => {
                            copy_to_clipboard(&state().calc.copy_text());
                        }
                        b'V' => {
                            if let Some(t) = paste_from_clipboard() {
                                state().calc.paste(&t);
                            }
                        }
                        b'1' => {
                            state().calc.set_modo(Modo::Basica);
                            apply_layout();
                        }
                        b'2' => {
                            state().calc.set_modo(Modo::Cientifica);
                            apply_layout();
                        }
                        b'3' => {
                            state().calc.set_modo(Modo::Programador);
                            apply_layout();
                        }
                        b'R' => {
                            let st = state();
                            if st.calc.modo != Modo::Programador {
                                st.calc.rpn = !st.calc.rpn;
                                st.calc.rpn_state.stack.clear();
                                st.calc.rpn_state.entering = false;
                                st.calc.toks.clear();
                                st.calc.done = false;
                            }
                            save_all(state());
                        }
                        b'S' => {
                            let v = !state().calc.sidebar;
                            state().calc.sidebar = v;
                            apply_layout();
                        }
                        b'W' | b'Q' => {
                            let _ = unsafe { DestroyWindow(hwnd) };
                        }
                        _ => {}
                    }
                    invalidate();
                    return LRESULT(0);
                }
                let k = match wparam.0 as u16 {
                    x if x == VK_ESCAPE.0 => Some(KeyId::Limpar),
                    x if x == VK_BACK.0 => Some(KeyId::Apagar),
                    x if x == VK_DELETE.0 => Some(KeyId::Limpar),
                    x if x == VK_RETURN.0 => Some(KeyId::Igual),
                    _ => None,
                };
                if let Some(k) = k {
                    state().calc.press(k);
                    invalidate();
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if have_state {
                let c = char::from_u32(wparam.0 as u32).unwrap_or('\0');
                if c >= ' ' && c != '\u{7f}' {
                    if let Some(k) = state().calc.char_key(c) {
                        state().calc.press(k);
                        invalidate();
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if have_state {
                let (x, y) = mouse_point(lparam);
                let (cw, ch) = client_size(hwnd);
                let tg = hit_target(state(), cw, ch, x, y);
                if tg != state().hover {
                    state().hover = tg;
                    invalidate();
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if have_state && state().hover.is_some() {
                state().hover = None;
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if have_state {
                let (x, y) = mouse_point(lparam);
                let (cw, ch) = client_size(hwnd);
                let tg = hit_target(state(), cw, ch, x, y);
                // `Flash(id)` do C++: a tecla fica com brilho 1.0
                // enquanto está premida.
                if let Some(Target::Key(i)) = tg {
                    let keys = build_keys(state().calc.modo);
                    if let Some(k) = keys.get(i) {
                        if key_enabled(k.id, state()) {
                            state().glow.insert(k.id, 1.0);
                        }
                    }
                }
                state().down = tg;
                invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if have_state {
                let (x, y) = mouse_point(lparam);
                let (cw, ch) = client_size(hwnd);
                let tg = hit_target(state(), cw, ch, x, y);
                let down = state().down;
                state().down = None;
                if down.is_some() && down == tg {
                    let was_key = matches!(tg, Some(Target::Key(_)));
                    let needs_layout = match tg {
                        Some(t) => activate_target(state(), t, cw, ch),
                        None => false,
                    };
                    if was_key {
                        // Ao largar a tecla começa o decaimento do brilho.
                        let st = state();
                        st.glow_last = std::time::Instant::now();
                        unsafe { SetTimer(hwnd, 1, 16, None) };
                    }
                    if needs_layout {
                        apply_layout();
                    }
                    invalidate();
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            if have_state {
                let (x, y) = mouse_point(lparam);
                let (cw, ch) = client_size(hwnd);
                let mut pt = POINT { x: (x * scale()) as i32, y: (y * scale()) as i32 };
                unsafe {
                    let _ = ClientToScreen(hwnd, &mut pt);
                }
                if state().calc.sidebar && x < SBW && y >= TB {
                    let tg = hit_target(state(), cw, ch, x, y);
                    let idx = match tg {
                        Some(Target::Hist(i)) => i as i32,
                        _ => -1,
                    };
                    history_menu(state(), idx, pt);
                } else {
                    copy_paste_menu(pt);
                }
                invalidate();
            }
            LRESULT(0)
        }
        WM_NCRBUTTONUP => {
            if have_state {
                // `lparam` já vem em coordenadas de ecrã.
                let x = ((lparam.0 as u32 & 0xffff) as u16 as i16) as i32;
                let y = (((lparam.0 as u32 >> 16) & 0xffff) as u16 as i16) as i32;
                copy_paste_menu(POINT { x, y });
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

// -- arranque (wWinMain) ------------------------------------------------------

/// Abre a janela da calculadora e corre o ciclo de mensagens.
/// Port de `wWinMain` (sem o mutex de instância única nem o log em ficheiro).
pub fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
        .expect("Direct2D: D2D1CreateFactory");
    let dw: IDWriteFactory =
        unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("DirectWrite: DWriteCreateFactory");

    let mut calc = Calculadora::new();
    let (sci_w, sci_h) = load_all(&mut calc);
    unsafe {
        *g_cell().get() = Some(UiState {
            calc,
            factory,
            dw,
            rt: None,
            fonts: HashMap::new(),
            hover: None,
            down: None,
            dark: true,
            sci_w,
            sci_h,
            glow: HashMap::new(),
            glow_last: std::time::Instant::now(),
        });
    }

    let hinstance = HINSTANCE(unsafe { GetModuleHandleW(None) }.expect("GetModuleHandleW").0);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: HICON::default(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or(HCURSOR::default()),
        hbrBackground: HBRUSH::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: w!("CalculadoraJanela"),
        hIconSm: HICON::default(),
    };
    if unsafe { RegisterClassExW(&wc) } == 0 {
        return;
    }

    let (cw, ch) = content_size(state());
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let side = side(state());
    let w = (cw + side).round() as i32;
    let h = ch.round() as i32;
    let x = (sw - w) / 2;
    let y = (sh - h) / 2;
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("CalculadoraJanela"),
            w!("Calculadora"),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX,
            x,
            y,
            w,
            h,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )
    };
    if hwnd.0 == 0 {
        return;
    }
    unsafe { GHWND = hwnd };
    // Atributos DWM do original (2054–2057): modo escuro (20), cor da
    // borda (34) e cantos arredondados (33 = 2). O cloak (13) era
    // transitório no arranque do C++ e não se aplica aqui.
    unsafe {
        let dark = BOOL(if state().dark { 1 } else { 0 });
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const std::ffi::c_void, 4);
        // COLORREF: RGB(70,74,78) / RGB(196,196,200).
        let border: u32 = if state().dark { 0x004E4A46 } else { 0x00C8C4C4 };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const u32 as *const std::ffi::c_void, 4);
        let corner: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const i32 as *const std::ffi::c_void, 4);
    }
    unsafe { ShowWindow(hwnd, SW_SHOWNORMAL) };
    apply_layout();

    let mut msg = MSG::default();
    loop {
        let ret = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
        if ret.0 == 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if has_state() {
        save_all(state());
    }
    unsafe { CoUninitialize() };
}
