//! Tema "Leopard" (metal escovado estilo Mac OS X 10.5) — porte de
//! `src/comum/leopard.h`.
//!
//! A escolha de cores do metal, a cor da sidebar e o ícone de documento
//! por extensão são lógica pura. O desenho do metal (`Metal`) usa
//! Direct2D real no alvo Windows; noutros alvos é um stub
//! `unimplemented!`.

use crate::semaforo::Rgba;

/// `On()` — delega para `semaforo::Leopard()`.
pub fn on() -> bool {
    crate::semaforo::leopard()
}

/// Cores do metal — `Metal` sem o Direct2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MetalCores {
    /// Gradiente superior.
    pub c0: Rgba,
    /// Gradiente inferior.
    pub c1: Rgba,
    /// Borda.
    pub edge: Rgba,
    /// Brilho superior (`hl`).
    pub hl: f32,
}

/// As cores de `Metal(rt, r, active, dark, top, rTop)` — exatamente a
/// lógica do C++ (valores em tons de cinzento, `G(v, a=1)`).
pub fn metal_cores(active: bool, dark: bool, top: bool) -> MetalCores {
    let g = |v: f32| Rgba::new(v, v, v, 1.0);
    let mut hl = if active { 220.0 / 255.0 } else { 241.0 / 255.0 };
    let (c0, c1, edge);
    if dark {
        c0 = g(if active { 0.36 } else { 0.30 });
        c1 = g(if active { 0.22 } else { 0.24 });
        edge = g(0.06);
        hl = 0.42;
    } else if active {
        c0 = g(197.0 / 255.0);
        c1 = g(150.0 / 255.0);
        edge = g(64.0 / 255.0);
    } else {
        c0 = g(233.0 / 255.0);
        c1 = g(207.0 / 255.0);
        edge = g(135.0 / 255.0);
    }
    let (mut c0, mut c1) = (c0, c1);
    if !top && !dark {
        c0 = g(if active { 190.0 / 255.0 } else { 228.0 / 255.0 });
        c1 = g(if active { 150.0 / 255.0 } else { 207.0 / 255.0 });
        hl = if active { 214.0 / 255.0 } else { 238.0 / 255.0 };
    }
    MetalCores { c0, c1, edge, hl }
}

/// `Sidebar(active, dark)` — cor da barra lateral.
pub fn sidebar(active: bool, dark: bool) -> Rgba {
    if dark {
        return Rgba::new(0.17, 0.18, 0.20, 1.0);
    }
    if active {
        Rgba::new(214.0 / 255.0, 221.0 / 255.0, 229.0 / 255.0, 1.0)
    } else {
        Rgba::new(232.0 / 255.0, 232.0 / 255.0, 232.0 / 255.0, 1.0)
    }
}

/// `DocIcon(name)` — nome do ícone de documento para a extensão do
/// ficheiro (`""` = usar o ícone real do ficheiro: media/executáveis;
/// `"doc generico"` = resto). Comparação sem maiúsculas/minúsculas.
pub fn doc_icon(name: &str) -> &'static str {
    let ext = match name.rfind('.') {
        Some(i) => name[i + 1..].to_ascii_lowercase(),
        None => String::new(),
    };
    let x = ext.as_str();
    let m: &[(&str, &str)] = &[
        ("txt", "doc texto"), ("md", "doc texto"), ("ini", "doc texto"), ("cfg", "doc texto"), ("toml", "doc texto"),
        ("json", "doc texto"), ("yaml", "doc texto"), ("yml", "doc texto"), ("csv", "doc planilha"), ("log", "doc log"),
        ("pdf", "doc pdf"), ("doc", "doc word"), ("docx", "doc word"), ("rtf", "doc rich"), ("odt", "doc word"),
        ("xls", "doc planilha"), ("xlsx", "doc planilha"), ("ods", "doc planilha"),
        ("ppt", "doc apresentacao"), ("pptx", "doc apresentacao"), ("key", "doc apresentacao"),
        ("zip", "doc zip"), ("rar", "doc zip"), ("7z", "doc zip"), ("tar", "doc zip"), ("gz", "doc zip"),
        ("mp3", "doc audio"), ("wav", "doc audio"), ("flac", "doc audio"), ("m4a", "doc audio"), ("ogg", "doc audio"),
        ("aif", "doc audio"), ("aiff", "doc audio"), ("mid", "doc audio"), ("midi", "doc audio"),
        ("html", "doc html"), ("htm", "doc html"), ("xml", "doc xml"), ("js", "doc script"), ("ps1", "doc script"),
        ("sh", "doc script"), ("bat", "doc script"), ("cmd", "doc script"), ("py", "doc python"), ("c", "doc c"),
        ("h", "doc c"), ("cpp", "doc cpp"), ("hpp", "doc cpp"), ("cs", "doc cpp"), ("java", "doc java"),
        ("iso", "doc disco"), ("img", "doc disco"), ("ttf", "doc fonte"), ("otf", "doc fonte"),
        ("dll", "doc exe"), ("sys", "doc exe"),
    ];
    for (e, icone) in m {
        if *e == x {
            return icone;
        }
    }
    const MEDIA: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "bmp", "webp", "heic", "tif", "tiff", "ico", "svg",
        "mp4", "mov", "mkv", "avi", "wmv", "webm", "m4v", "exe", "msi", "lnk", "url", "appref-ms",
    ];
    if MEDIA.contains(&x) {
        return "";
    }
    "doc generico"
}

// ---------------------------------------------------------------------------
// Direct2D (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F,
};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;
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

#[cfg(windows)]
fn para_d2d(c: Rgba) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

/// `Metal(rt, r, active, dark, top, rTop)` — gradiente metálico com
/// brilho superior e borda, Direct2D real.
#[cfg(windows)]
pub fn metal(rt: &ID2D1RenderTarget, r: D2D_RECT_F, active: bool, dark: bool, top: bool, r_top: f32) {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ARC_SIZE_SMALL, D2D1_ARC_SEGMENT, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
        D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    };
    use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
    if r.bottom <= r.top || r.right <= r.left {
        return;
    }
    let cores = metal_cores(active, dark, top);
    unsafe {
        use windows::core::Interface;
        let mut shape: Option<windows::Win32::Graphics::Direct2D::ID2D1Geometry> = None;
        if r_top > 0.5 {
            if let Ok(f) = rt.GetFactory() {
                if let Ok(g) = f.CreatePathGeometry() {
                    if let Ok(sk) = g.Open() {
                        let rad = r_top;
                        sk.BeginFigure(D2D_POINT_2F { x: r.left, y: r.bottom }, D2D1_FIGURE_BEGIN_FILLED);
                        sk.AddLine(D2D_POINT_2F { x: r.left, y: r.top + rad });
                        sk.AddArc(&D2D1_ARC_SEGMENT {
                            point: D2D_POINT_2F { x: r.left + rad, y: r.top },
                            size: D2D_SIZE_F { width: rad, height: rad },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sk.AddLine(D2D_POINT_2F { x: r.right - rad, y: r.top });
                        sk.AddArc(&D2D1_ARC_SEGMENT {
                            point: D2D_POINT_2F { x: r.right, y: r.top + rad },
                            size: D2D_SIZE_F { width: rad, height: rad },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: D2D1_ARC_SIZE_SMALL,
                        });
                        sk.AddLine(D2D_POINT_2F { x: r.right, y: r.bottom });
                        sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sk.Close();
                        shape = g.cast().ok();
                    }
                }
            }
        }
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: para_d2d(cores.c0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: para_d2d(cores.c1) },
        ];
        if let Ok(gs) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: r.top },
                endPoint: D2D_POINT_2F { x: 0.0, y: r.bottom },
            };
            if let Ok(lb) = rt.CreateLinearGradientBrush(&props, None, &gs) {
                match &shape {
                    Some(g) => rt.FillGeometry(g, &lb, None),
                    None => rt.FillRectangle(&r, &lb),
                }
            }
        }
        let mut dpx = 96.0f32;
        let mut dpy = 96.0f32;
        rt.GetDpi(&mut dpx, &mut dpy);
        let px = 96.0 / dpx;
        if let Ok(b) = rt.CreateSolidColorBrush(&para_d2d(Rgba::new(cores.hl, cores.hl, cores.hl, 1.0)), None) {
            let hi = D2D_RECT_F {
                left: r.left + if top { r_top * 0.7 } else { 0.0 },
                top: r.top + if top { 0.0 } else { px },
                right: r.right - if top { r_top * 0.7 } else { 0.0 },
                bottom: r.top + if top { px } else { 2.0 * px },
            };
            rt.FillRectangle(&hi, &b);
            b.SetColor(&para_d2d(cores.edge));
            if top {
                let e = D2D_RECT_F { left: r.left, top: r.bottom - px, right: r.right, bottom: r.bottom };
                rt.FillRectangle(&e, &b);
            } else {
                let e = D2D_RECT_F { left: r.left, top: r.top, right: r.right, bottom: r.top + px };
                rt.FillRectangle(&e, &b);
            }
        }
    }
}

/// `Metal` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn metal(_rt: &ID2D1RenderTarget, _r: D2D_RECT_F, _active: bool, _dark: bool, _top: bool, _r_top: f32) {
    unimplemented!("Win32/Direct2D: leopard::Metal — src/comum/leopard.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metal_cores_valores() {
        // Ativo claro: 197/150/64, hl 220/255.
        let c = metal_cores(true, false, true);
        assert!((c.c0.r - 197.0 / 255.0).abs() < 1e-6);
        assert!((c.c1.r - 150.0 / 255.0).abs() < 1e-6);
        assert!((c.edge.r - 64.0 / 255.0).abs() < 1e-6);
        assert!((c.hl - 220.0 / 255.0).abs() < 1e-6);
        // Inativo claro: 233/207/135, hl 241/255.
        let c = metal_cores(false, false, true);
        assert!((c.c0.r - 233.0 / 255.0).abs() < 1e-6);
        assert!((c.hl - 241.0 / 255.0).abs() < 1e-6);
        // Escuro ativo: 0.36/0.22/0.06, hl 0.42.
        let c = metal_cores(true, true, true);
        assert!((c.c0.r - 0.36).abs() < 1e-6);
        assert!((c.c1.r - 0.22).abs() < 1e-6);
        assert!((c.edge.r - 0.06).abs() < 1e-6);
        assert!((c.hl - 0.42).abs() < 1e-6);
        // Escuro inativo: 0.30/0.24.
        let c = metal_cores(false, true, true);
        assert!((c.c0.r - 0.30).abs() < 1e-6);
        // Fundo (!top) claro ativo: 190/150, hl 214/255.
        let c = metal_cores(true, false, false);
        assert!((c.c0.r - 190.0 / 255.0).abs() < 1e-6);
        assert!((c.hl - 214.0 / 255.0).abs() < 1e-6);
        // Fundo escuro não muda as cores (só !dark entra no ramo).
        let c = metal_cores(true, true, false);
        assert!((c.c0.r - 0.36).abs() < 1e-6);
    }

    #[test]
    fn sidebar_valores() {
        assert_eq!(sidebar(true, true), Rgba::new(0.17, 0.18, 0.20, 1.0));
        assert_eq!(sidebar(false, true), Rgba::new(0.17, 0.18, 0.20, 1.0));
        assert_eq!(sidebar(true, false), Rgba::new(214.0 / 255.0, 221.0 / 255.0, 229.0 / 255.0, 1.0));
        assert_eq!(sidebar(false, false), Rgba::new(232.0 / 255.0, 232.0 / 255.0, 232.0 / 255.0, 1.0));
    }

    #[test]
    fn doc_icon_casos() {
        assert_eq!(doc_icon("relatorio.pdf"), "doc pdf");
        assert_eq!(doc_icon("notas.TXT"), "doc texto");
        assert_eq!(doc_icon("foto.png"), "");
        assert_eq!(doc_icon("video.mp4"), "");
        assert_eq!(doc_icon("app.exe"), "");
        assert_eq!(doc_icon("x.zip"), "doc zip");
        assert_eq!(doc_icon("main.cpp"), "doc cpp");
        assert_eq!(doc_icon("script.py"), "doc python");
        assert_eq!(doc_icon("fonte.ttf"), "doc fonte");
        assert_eq!(doc_icon("coisa.xyz"), "doc generico");
        assert_eq!(doc_icon("sem_extensao"), "doc generico");
        assert_eq!(doc_icon("planilha.xlsx"), "doc planilha");
        assert_eq!(doc_icon("apresentacao.key"), "doc apresentacao");
    }
}
