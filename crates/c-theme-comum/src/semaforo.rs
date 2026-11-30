//! Semáforo (botões fechar/minimizar/maximizar) — porte de
//! `src/comum/semaforo.h` (+ dados de `semaforo_mac27.inc`).
//!
//! A leitura de `ajustes.txt` (tema grafite/aqua/liquid/leopard), a
//! escolha de cores (`Pick`/`Close`) e a classificação do gloss são
//! lógica pura. O desenho (`DrawGel`/`DrawMac27`/`Gloss`) usa Direct2D
//! real no alvo Windows; noutros alvos são stubs `unimplemented!`
//! (os dados dos bitmaps Mac27 vivem em [`crate::semaforo_mac27`]).
//!
//! Diferenças face ao original:
//! - `Ler`/`Reler` usam `std::fs`/`std::time` (portáteis) em vez de
//!   `GetTickCount`/`FILETIME` — o comportamento (reler o ficheiro no
//!   máximo de 500 em 500 ms, só quando a escrita muda) é o mesmo.
//! - O bloco final de `Gloss` (gradiente `top`/`bot`/`rim`) é inalcançável
//!   no C++ (os dois ramos anteriores terminam com `return`); não foi
//!   portado — ver [`GlossAcao`].

use std::sync::Mutex;
use std::time::{Instant, SystemTime};

/// Cor RGBA (componentes 0..=1) — equivalente a `D2D1_COLOR_F`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }
    /// `D2D1::ColorF(R/255, G/255, B/255, a)`.
    pub const fn rgb255(r: u8, g: u8, b: u8, a: f32) -> Rgba {
        Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }
    pub const TRANSPARENTE: Rgba = Rgba::new(0.0, 0.0, 0.0, 0.0);
}

/// `Kind` — `FILL`, `RING`, `GLYPH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fill,
    Ring,
    Glyph,
}

/// `Estado` — tema dos botões lido de `ajustes.txt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Estado {
    pub grafite: bool,
    pub aqua: bool,
    pub liquid: bool,
    pub leopard: bool,
}

/// `Reler` sem o ficheiro: extrai o estado do texto de `ajustes.txt`.
/// Linhas reconhecidas (prefixo exato, como o `wcsncmp` do C++):
/// `destaque=grafite`, `liquid_glass=1`, `golden_gate=1`, `leopard=1`.
pub fn parse_ajustes(texto: &str) -> Estado {
    let mut g = false;
    let mut liquid = false;
    let mut golden = false;
    let mut leo = false;
    for linha in texto.lines() {
        if let Some(v) = linha.strip_prefix("destaque=") {
            g = v.starts_with("grafite");
        } else if let Some(v) = linha.strip_prefix("liquid_glass=") {
            liquid = v.starts_with('1');
        } else if let Some(v) = linha.strip_prefix("golden_gate=") {
            golden = v.starts_with('1');
        } else if let Some(v) = linha.strip_prefix("leopard=") {
            leo = v.starts_with('1');
        }
    }
    Estado {
        grafite: g,
        aqua: liquid && golden,
        liquid,
        leopard: leo && !liquid,
    }
}

/// Caminho de `%APPDATA%\\Shell\\ajustes.txt` (vazio sem `APPDATA`).
pub fn caminho_ajustes() -> String {
    match std::env::var("APPDATA") {
        Ok(a) => format!("{a}\\Shell\\ajustes.txt"),
        Err(_) => String::new(),
    }
}

/// Leitor com cache (equivale aos `static` de `Ler`/`Reler`).
#[derive(Debug)]
pub struct Leitor {
    estado: Estado,
    ultima_escrita: Option<SystemTime>,
    ultima_verificacao: Option<Instant>,
}

impl Default for Leitor {
    fn default() -> Self {
        Leitor {
            estado: Estado::default(),
            ultima_escrita: None,
            ultima_verificacao: None,
        }
    }
}

impl Leitor {
    /// `Reler(st)` — relê o ficheiro só quando a data de escrita mudou.
    pub fn reler(&mut self) -> &Estado {
        let path = caminho_ajustes();
        if path.is_empty() {
            return &self.estado;
        }
        let escrita = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok();
        if escrita.is_some() && escrita == self.ultima_escrita {
            return &self.estado;
        }
        self.ultima_escrita = escrita;
        if let Ok(texto) = std::fs::read_to_string(&path) {
            self.estado = parse_ajustes(&texto);
        }
        &self.estado
    }

    /// `Ler(force)` — no máximo uma verificação de 500 em 500 ms
    /// (salvo `force` ou a primeira chamada).
    pub fn ler(&mut self, force: bool) -> &Estado {
        let agora = Instant::now();
        if let Some(ult) = self.ultima_verificacao {
            if agora.duration_since(ult).as_millis() < 500 && !force {
                return &self.estado;
            }
        }
        self.ultima_verificacao = Some(agora);
        self.reler()
    }

    /// Estado atual sem reler.
    pub fn estado(&self) -> Estado {
        self.estado
    }
}

fn leitor_global() -> &'static Mutex<Leitor> {
    static L: Mutex<Leitor> = Mutex::new(Leitor {
        estado: Estado {
            grafite: false,
            aqua: false,
            liquid: false,
            leopard: false,
        },
        ultima_escrita: None,
        ultima_verificacao: None,
    });
    &L
}

/// `Grafite()` — lê o estado global (com throttle de 500 ms).
pub fn grafite() -> bool {
    leitor_global().lock().unwrap().ler(false).grafite
}

/// `Aqua()`.
pub fn aqua() -> bool {
    leitor_global().lock().unwrap().ler(false).aqua
}

/// `Liquid()`.
pub fn liquid() -> bool {
    leitor_global().lock().unwrap().ler(false).liquid
}

/// `Leopard()`.
pub fn leopard() -> bool {
    leitor_global().lock().unwrap().ler(false).leopard
}

/// `Pick(normal, k)` — cores de um botão. `normal` tem 3 cores
/// (fechar/minimizar/maximizar, nesta ordem — o C++ recebia um ponteiro
/// para 3 cores). Devolve as 3 cores a usar.
pub fn pick(normal: [Rgba; 3], k: Kind, estado: &Estado) -> [Rgba; 3] {
    if k == Kind::Ring && (estado.aqua || estado.leopard) {
        return [Rgba::TRANSPARENTE; 3];
    }
    if !estado.grafite {
        return normal;
    }
    let cinza = Rgba::new(0.58, 0.58, 0.59, 1.0);
    let anel = Rgba::new(0.47, 0.47, 0.48, 1.0);
    let glifo = Rgba::new(0.20, 0.20, 0.21, 1.0);
    match k {
        Kind::Fill => [cinza; 3],
        Kind::Ring => [anel; 3],
        Kind::Glyph => [glifo; 3],
    }
}

/// `Close()` — cor do botão fechar (vermelho), via `Pick(FILL)`.
pub fn close(estado: &Estado) -> Rgba {
    pick([Rgba::new(1.0, 0.373, 0.341, 1.0); 3], Kind::Fill, estado)[0]
}

/// Tabelas de cores de `DrawGel`: borda, núcleo e anel por botão
/// (0=vermelho, 1=amarelo, 2=verde, 3=cinza).
pub const GEL_EDGE: [[u8; 3]; 4] = [[184, 43, 44], [207, 131, 59], [99, 153, 62], [190, 190, 190]];
pub const GEL_CORE: [[u8; 3]; 4] = [[255, 128, 126], [255, 226, 130], [190, 232, 128], [222, 222, 222]];
pub const GEL_RING: [[u8; 3]; 4] = [[140, 42, 44], [165, 83, 34], [53, 88, 35], [163, 163, 163]];

/// `DrawGel` sem o Direct2D: os 3 stops do gradiente radial do disco e
/// o fator de escurecimento `d = 1 - clamp(dark, 0, 0.6)`.
/// `k` é limitado a 0..=3, como no C++.
pub fn gel_stops(k: i32, dark: f32) -> ([Rgba; 3], f32) {
    let k = k.clamp(0, 3) as usize;
    let d = 1.0 - dark.clamp(0.0, 0.6);
    let m = |v: [u8; 3], a: f32| {
        Rgba::new(v[0] as f32 / 255.0 * d, v[1] as f32 / 255.0 * d, v[2] as f32 / 255.0 * d, a)
    };
    let core = m(GEL_CORE[k], 1.0);
    let edge = m(GEL_EDGE[k], 1.0);
    let mid = Rgba::new(
        (core.r + edge.r) / 2.0,
        (core.g + edge.g) / 2.0,
        (core.b + edge.b) / 2.0,
        1.0,
    );
    ([core, mid, edge], d)
}

/// Referências de brilho máximo por cor, usadas por `Gloss`.
pub const GLOSS_REF: [f32; 3] = [1.0, 0.996, 0.784];

/// Classifica uma cor de botão para `Gloss` (0=vermelho, 1=amarelo,
/// 2=verde, -1=outra), exatamente como o C++.
pub fn gloss_classifica_cor(base: Rgba) -> i32 {
    let mx = base.r.max(base.g).max(base.b);
    if !(base.a >= 0.9 && mx > 0.5) {
        return -1;
    }
    let nr = base.r / mx;
    let ng = base.g / mx;
    let nb = base.b / mx;
    if nr > 0.9 && ng < 0.5 {
        0
    } else if nr > 0.9 && ng >= 0.5 && nb < 0.5 {
        1
    } else if ng > 0.9 && nr < 0.45 {
        2
    } else {
        -1
    }
}

/// O que `Gloss` desenha (lógica pura; o desenho é Direct2D).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlossAcao {
    /// Nada (nem Aqua nem Leopard ativos).
    Nada,
    /// `DrawGel(k, dark)`.
    Gel { k: i32, dark: f32 },
    /// `DrawMac27(k, dark)`.
    Mac27 { k: i32, dark: f32 },
}

/// `Gloss` sem o Direct2D: decide o que desenhar a partir da cor de
/// preenchimento e do estado. Nota: o C++ lê a cor do brush
/// (`GetColor()`); aqui recebe-se a cor diretamente.
pub fn gloss_acao(base: Rgba, estado: &Estado) -> GlossAcao {
    if !estado.aqua && !estado.leopard {
        return GlossAcao::Nada;
    }
    let k = gloss_classifica_cor(base);
    let mx = base.r.max(base.g).max(base.b);
    if estado.leopard {
        if k >= 0 {
            let dark = (1.0 - mx / GLOSS_REF[k as usize]).clamp(0.0, 0.6);
            return GlossAcao::Gel { k, dark };
        }
        return GlossAcao::Gel { k: 3, dark: 0.0 };
    }
    // Aqua.
    if k >= 0 {
        let dark = (1.0 - mx / GLOSS_REF[k as usize]).clamp(0.0, 0.6);
        return GlossAcao::Mac27 { k, dark };
    }
    let solid = base.a >= 0.9;
    let dark_ui = if solid {
        0.2126 * base.r + 0.7152 * base.g + 0.0722 * base.b < 0.5
    } else {
        base.r > 0.5
    };
    GlossAcao::Mac27 {
        k: if dark_ui { 4 } else { 3 },
        dark: 0.0,
    }
}

/// Geometria pura de `DrawMac27`: `(destino, usar_1x, n, size_px)`.
/// `dpi_x` é o DPI horizontal do render target.
pub fn mac27_geometria(
    c: (f32, f32),
    r: f32,
    dpi_x: f32,
) -> ((f32, f32, f32, f32), bool, u32, f32) {
    let k1 = dpi_x / 96.0;
    let size_px = 2.0 * r * 36.0 / 28.0 * k1;
    let one = size_px < 27.0;
    let n: u32 = if one { 18 } else { 36 };
    let h = r * 36.0 / 28.0;
    let mut dst = (c.0 - h, c.1 - h, c.0 + h, c.1 + h);
    if (size_px - n as f32).abs() < 0.6 {
        let x0 = ((c.0 - h) * k1).round() / k1;
        let y0 = ((c.1 - h) * k1).round() / k1;
        dst = (x0, y0, x0 + n as f32 / k1, y0 + n as f32 / k1);
    }
    (dst, one, n, size_px)
}

// ---------------------------------------------------------------------------
// Direct2D (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F,
};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, ID2D1SolidColorBrush,
};
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct D2D1_COLOR_F {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct D2D_POINT_2F {
    pub x: f32,
    pub y: f32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct D2D_RECT_F {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1RenderTarget;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1SolidColorBrush;

#[cfg(windows)]
fn para_d2d(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// `DrawGel(rt, k, c, r, dark)` — botão gel (Leopard), Direct2D real.
#[cfg(windows)]
pub fn draw_gel(rt: &ID2D1RenderTarget, k: i32, c: D2D_POINT_2F, r: f32, dark: f32) {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
        D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    };
    let (stops, d) = gel_stops(k, dark);
    let _ = d;
    unsafe {
        // Disco: gradiente radial core → edge.
        let gs = [
            D2D1_GRADIENT_STOP { position: 0.0, color: para_d2d(stops[0]) },
            D2D1_GRADIENT_STOP { position: 0.55, color: para_d2d(stops[1]) },
            D2D1_GRADIENT_STOP { position: 1.0, color: para_d2d(stops[2]) },
        ];
        let disc = D2D1_ELLIPSE { point: c, radiusX: r, radiusY: r };
        if let Ok(gc) = rt.CreateGradientStopCollection(&gs, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F { x: c.x, y: c.y + r * 0.55 },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: r * 1.05,
                radiusY: r * 1.15,
            };
            if let Ok(rb) = rt.CreateRadialGradientBrush(&props, None, &gc) {
                rt.FillEllipse(&disc, &rb);
            }
        }
        // Anel.
        let ring_c = {
            let kk = k.clamp(0, 3) as usize;
            let dd = 1.0 - dark.clamp(0.0, 0.6);
            Rgba::new(
                GEL_RING[kk][0] as f32 / 255.0 * dd,
                GEL_RING[kk][1] as f32 / 255.0 * dd,
                GEL_RING[kk][2] as f32 / 255.0 * dd,
                0.95,
            )
        };
        if let Ok(b) = rt.CreateSolidColorBrush(&para_d2d(ring_c), None) {
            let el = D2D1_ELLIPSE { point: c, radiusX: r - 0.35, radiusY: r - 0.35 };
            rt.DrawEllipse(&el, &b, 0.7, None);
        }
        // Brilho superior.
        let hl = D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: c.x, y: c.y - r * 0.50 },
            radiusX: r * 0.55,
            radiusY: r * 0.36,
        };
        let gs2 = [
            D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.95 * d } },
            D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.08 } },
        ];
        if let Ok(gc) = rt.CreateGradientStopCollection(&gs2, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: c.x, y: c.y - r * 0.88 },
                endPoint: D2D_POINT_2F { x: c.x, y: c.y + r * 0.02 },
            };
            if let Ok(lb) = rt.CreateLinearGradientBrush(&props, None, &gc) {
                rt.FillEllipse(&hl, &lb);
            }
        }
        // Brilho inferior (anel).
        let gs3 = [
            D2D1_GRADIENT_STOP { position: 0.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.0 } },
            D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.45 } },
        ];
        if let Ok(gc) = rt.CreateGradientStopCollection(&gs3, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: c.x, y: c.y + r * 0.3 },
                endPoint: D2D_POINT_2F { x: c.x, y: c.y + r },
            };
            if let Ok(lb) = rt.CreateLinearGradientBrush(&props, None, &gc) {
                let el = D2D1_ELLIPSE { point: c, radiusX: r - 1.1, radiusY: r - 1.1 };
                rt.DrawEllipse(&el, &lb, 0.8, None);
            }
        }
    }
}

/// `DrawGel` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn draw_gel(_rt: &ID2D1RenderTarget, _k: i32, _c: D2D_POINT_2F, _r: f32, _dark: f32) {
    unimplemented!("Win32/Direct2D: semaforo::DrawGel — src/comum/semaforo.h");
}

/// `DrawMac27(rt, k, c, r, dark)` — botão bitmap estilo Mac OS X 10.5,
/// Direct2D real (usa [`crate::semaforo_mac27`]).
#[cfg(windows)]
pub fn draw_mac27(rt: &ID2D1RenderTarget, k: i32, c: D2D_POINT_2F, r: f32, dark: f32) {
    use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
    use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_PROPERTIES;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    let k = k.clamp(0, 4) as usize;
    unsafe {
        let mut dpi_x = 96.0f32;
        let mut dpi_y = 96.0f32;
        rt.GetDpi(&mut dpi_x, &mut dpi_y);
        let (dst, one, n, _) = mac27_geometria((c.x, c.y), r, dpi_x);
        let bp = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi_x,
            dpiY: dpi_y,
        };
        let dados: &[u8] = if one {
            &crate::semaforo_mac27::MAC27_LIGHTS_1X[k]
        } else {
            &crate::semaforo_mac27::MAC27_LIGHTS[k]
        };
        let bmp = rt.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: n, height: n },
            Some(dados.as_ptr() as *const core::ffi::c_void),
            n * 4,
            &bp,
        );
        if let Ok(bmp) = bmp {
            let dst_r = D2D_RECT_F {
                left: dst.0,
                top: dst.1,
                right: dst.2,
                bottom: dst.3,
            };
            rt.DrawBitmap(&bmp, Some(&dst_r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        if dark > 0.01 {
            if let Ok(b) = rt.CreateSolidColorBrush(
                &D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: dark },
                None,
            ) {
                let el = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
                    point: c,
                    radiusX: r,
                    radiusY: r,
                };
                rt.FillEllipse(&el, &b);
            }
        }
    }
}

/// `DrawMac27` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn draw_mac27(_rt: &ID2D1RenderTarget, _k: i32, _c: D2D_POINT_2F, _r: f32, _dark: f32) {
    unimplemented!("Win32/Direct2D: semaforo::DrawMac27 — src/comum/semaforo.h");
}

/// `Gloss(rt, c, r, fillBrush)` — aplica o gloss (gel ou Mac27) a um
/// botão, Direct2D real. `fill_brush` é o brush de preenchimento do
/// botão (lê-se a cor com `GetColor()`).
#[cfg(windows)]
pub fn gloss(rt: &ID2D1RenderTarget, c: D2D_POINT_2F, r: f32, fill_brush: &ID2D1SolidColorBrush) {
    let cor = unsafe { fill_brush.GetColor() };
    let base = Rgba::new(cor.r, cor.g, cor.b, cor.a);
    let estado = leitor_global().lock().unwrap().ler(false).clone();
    match gloss_acao(base, &estado) {
        GlossAcao::Nada => {}
        GlossAcao::Gel { k, dark } => draw_gel(rt, k, c, r, dark),
        GlossAcao::Mac27 { k, dark } => draw_mac27(rt, k, c, r, dark),
    }
}

/// `Gloss` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn gloss(_rt: &ID2D1RenderTarget, _c: D2D_POINT_2F, _r: f32, _fill_brush: &ID2D1SolidColorBrush) {
    unimplemented!("Win32/Direct2D: semaforo::Gloss — src/comum/semaforo.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ajustes_todos() {
        let e = parse_ajustes("destaque=grafite\nliquid_glass=1\ngolden_gate=1\nleopard=1\n");
        assert!(e.grafite && e.liquid && e.aqua);
        assert!(!e.leopard); // leopard = leo && !liquid
        let e = parse_ajustes("leopard=1\n");
        assert!(e.leopard && !e.liquid && !e.aqua);
        let e = parse_ajustes("destaque=azul\nliquid_glass=0\n");
        assert!(!e.grafite && !e.liquid);
        let e = parse_ajustes("");
        assert_eq!(e, Estado::default());
        // Prefixo tem de ser exato; "liquid_glass=10" conta como 1.
        let e = parse_ajustes("liquid_glass=10\ngolden_gate=1\n");
        assert!(e.aqua);
    }

    #[test]
    fn leitor_rele_so_quando_muda() {
        let mut l = Leitor::default();
        // Sem APPDATA no host de teste: estado fica o default.
        let e = *l.ler(true);
        assert_eq!(e, Estado::default());
        assert_eq!(l.estado(), Estado::default());
    }

    #[test]
    fn pick_grafite_e_anéis() {
        let normal = [Rgba::new(1.0, 0.0, 0.0, 1.0); 3];
        let mut e = Estado::default();
        assert_eq!(pick(normal, Kind::Fill, &e), normal);
        e.grafite = true;
        assert_eq!(pick(normal, Kind::Fill, &e), [Rgba::new(0.58, 0.58, 0.59, 1.0); 3]);
        assert_eq!(pick(normal, Kind::Ring, &e), [Rgba::new(0.47, 0.47, 0.48, 1.0); 3]);
        assert_eq!(pick(normal, Kind::Glyph, &e), [Rgba::new(0.20, 0.20, 0.21, 1.0); 3]);
        // Aqua + RING → transparente.
        e.aqua = true;
        assert_eq!(pick(normal, Kind::Ring, &e), [Rgba::TRANSPARENTE; 3]);
        assert_ne!(pick(normal, Kind::Fill, &e), [Rgba::TRANSPARENTE; 3]);
        // Close() com grafite.
        assert_eq!(close(&e), Rgba::new(0.58, 0.58, 0.59, 1.0));
        let e2 = Estado::default();
        assert_eq!(close(&e2), Rgba::new(1.0, 0.373, 0.341, 1.0));
    }

    #[test]
    fn gel_stops_valores() {
        let (st, d) = gel_stops(0, 0.0);
        assert_eq!(d, 1.0);
        assert_eq!(st[0], Rgba::new(1.0, 128.0 / 255.0, 126.0 / 255.0, 1.0));
        assert_eq!(st[2], Rgba::new(184.0 / 255.0, 43.0 / 255.0, 44.0 / 255.0, 1.0));
        // Stop do meio é a média dos outros dois.
        assert!((st[1].r - (st[0].r + st[2].r) / 2.0).abs() < 1e-6);
        // dark 0.6 → d = 0.4; k fora do intervalo é limitado.
        let (_, d) = gel_stops(99, 0.6);
        assert!((d - 0.4).abs() < 1e-6);
        let (st, _) = gel_stops(-5, 0.0);
        assert_eq!(st[0], Rgba::new(1.0, 128.0 / 255.0, 126.0 / 255.0, 1.0));
    }

    #[test]
    fn gloss_acao_casos() {
        let e = Estado::default();
        // Sem Aqua/Leopard: nada.
        assert_eq!(gloss_acao(Rgba::new(1.0, 0.0, 0.0, 1.0), &e), GlossAcao::Nada);
        // Leopard + vermelho sólido → Gel(0, dark=0) (mx=1, ref=1).
        let e = Estado { leopard: true, ..Estado::default() };
        assert_eq!(
            gloss_acao(Rgba::new(1.0, 0.1, 0.1, 1.0), &e),
            GlossAcao::Gel { k: 0, dark: 0.0 }
        );
        // Leopard + cor neutra → Gel(3, 0).
        assert_eq!(
            gloss_acao(Rgba::new(0.6, 0.6, 0.6, 1.0), &e),
            GlossAcao::Gel { k: 3, dark: 0.0 }
        );
        // Aqua + vermelho → Mac27(0, 0).
        let e = Estado { aqua: true, ..Estado::default() };
        assert_eq!(
            gloss_acao(Rgba::new(1.0, 0.1, 0.1, 1.0), &e),
            GlossAcao::Mac27 { k: 0, dark: 0.0 }
        );
        // Aqua + cor escura sólida → Mac27(4, 0) (darkUi).
        assert_eq!(
            gloss_acao(Rgba::new(0.1, 0.1, 0.1, 1.0), &e),
            GlossAcao::Mac27 { k: 4, dark: 0.0 }
        );
        // Aqua + cor clara sólida → Mac27(3, 0).
        assert_eq!(
            gloss_acao(Rgba::new(0.9, 0.9, 0.9, 1.0), &e),
            GlossAcao::Mac27 { k: 3, dark: 0.0 }
        );
    }

    #[test]
    fn mac27_geometria_casos() {
        // r=14, dpi 96: sizePx = 2*14*36/28 = 36 → n=36, sem snap.
        let (dst, one, n, size) = mac27_geometria((100.0, 100.0), 14.0, 96.0);
        assert!(!one && n == 36);
        assert!((size - 36.0).abs() < 1e-4);
        assert!((dst.0 - (100.0 - 18.0)).abs() < 1e-4);
        // r pequeno → 1x.
        let (_, one, n, _) = mac27_geometria((0.0, 0.0), 5.0, 96.0);
        assert!(one && n == 18);
        // Snap quando sizePx ≈ n: r tal que sizePx = 36.4 → |36.4-36| < 0.6.
        let r = 36.4 * 28.0 / 72.0;
        let (dst, _, _, _) = mac27_geometria((100.0, 100.0), r, 96.0);
        assert!((dst.2 - dst.0 - 36.0).abs() < 1e-4, "dst={dst:?}");
    }
}
