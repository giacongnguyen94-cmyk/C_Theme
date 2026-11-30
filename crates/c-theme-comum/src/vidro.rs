//! Vidro (bordas de vidro líquido e "gosma") — porte de `src/comum/vidro.h`.
//!
//! A luz que segue o cursor (`LuzSegue`), a geometria da gosma e os
//! parâmetros da borda são lógica pura. O desenho (`Borda`/`Gosma`) usa
//! Direct2D real no alvo Windows; noutros alvos são stubs
//! `unimplemented!`.

/// `LuzSegue` — luz que persegue o cursor com mola criticamente
/// amortecida (w = 2π/0.3), como no C++.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuzSegue {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
}

impl Default for LuzSegue {
    fn default() -> Self {
        LuzSegue { x: -1.0, y: -1.0, vx: 0.0, vy: 0.0 }
    }
}

impl LuzSegue {
    /// `Passo(tx, ty, dtSec)` — avança a luz para o alvo. Devolve `true`
    /// enquanto estiver a mover-se. `dt` é limitado a [0, 0.05] e
    /// integrado em 4 sub-passos, como no C++.
    pub fn passo(&mut self, tx: f32, ty: f32, dt_sec: f32) -> bool {
        if tx < 0.0 || ty < 0.0 {
            self.x = -1.0;
            self.y = -1.0;
            self.vx = 0.0;
            self.vy = 0.0;
            return false;
        }
        if self.x < 0.0 || self.y < 0.0 {
            self.x = tx;
            self.y = ty;
            self.vx = 0.0;
            self.vy = 0.0;
            return false;
        }
        let w = 2.0 * std::f32::consts::PI / 0.3;
        let dt_sec = dt_sec.clamp(0.0, 0.05);
        for _ in 0..4 {
            let h = dt_sec / 4.0;
            let ax = w * w * (tx - self.x) - 2.0 * w * self.vx;
            let ay = w * w * (ty - self.y) - 2.0 * w * self.vy;
            self.vx += ax * h;
            self.vy += ay * h;
            self.x += self.vx * h;
            self.y += self.vy * h;
        }
        let moving = (tx - self.x).abs() > 0.3
            || (ty - self.y).abs() > 0.3
            || self.vx.abs() > 2.0
            || self.vy.abs() > 2.0;
        if !moving {
            self.x = tx;
            self.y = ty;
            self.vx = 0.0;
            self.vy = 0.0;
        }
        moving
    }
}

/// `GosmaRompe(raio)` — distância máxima para a gosma ligar dois
/// círculos: `0.28 * raio`.
pub fn gosma_rompe(raio: f32) -> f32 {
    0.28 * raio
}

/// Uma elipse (ponto + raios) — `D2D1_ELLIPSE` sem dependência Direct2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elipse {
    pub x: f32,
    pub y: f32,
    pub rx: f32,
    pub ry: f32,
}

/// A ponte de gosma entre dois círculos — os pontos da figura
/// (quadráticas de Bézier) que `Gosma` une à geometria.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GosmaPonte {
    /// `(ax, cy - ay)` — início da figura.
    pub inicio: (f32, f32),
    /// Controlo da 1ª quadrática.
    pub ctrl1: (f32, f32),
    /// `(bx, cy - by)` — fim da 1ª quadrática.
    pub fim1: (f32, f32),
    /// `(bx, cy + by)` — fim da linha.
    pub fim2: (f32, f32),
    /// Controlo da 2ª quadrática.
    pub ctrl2: (f32, f32),
    /// `(ax, cy + ay)` — fim da 2ª quadrática.
    pub fim3: (f32, f32),
}

/// `Gosma` sem o Direct2D: a ponte entre `prev` e `c` (círculo atual),
/// ou `None` quando não há ponte (círculo demasiado pequeno, longe
/// demais, à esquerda, ou quebrado — `broken & (1 << i) != 0`).
/// `cy` é o centro vertical da cápsula.
pub fn gosma_ponte(prev: Elipse, c: Elipse, cy: f32, i: u32, broken: u32) -> Option<GosmaPonte> {
    if c.rx < 0.5 || c.ry < 0.5 {
        return None;
    }
    let m = prev.ry.min(c.ry);
    let gap = (c.x - c.rx) - (prev.x + prev.rx);
    let g = gosma_rompe(m);
    if !(gap < g && c.x > prev.x && (broken & (1u32 << i)) == 0) {
        return None;
    }
    let k = (1.0 - gap / g).clamp(0.0, 4.0);
    let h = m * (0.05 + 0.28 * k).clamp(0.0, 0.92);
    let ax = prev.x + prev.rx * 0.35;
    let bx = c.x - c.rx * 0.35;
    if !(bx > ax) {
        return None;
    }
    let mx = (ax + bx) / 2.0;
    let ay = prev.ry * 0.937;
    let by = c.ry * 0.937;
    Some(GosmaPonte {
        inicio: (ax, cy - ay),
        ctrl1: (mx, cy - h),
        fim1: (bx, cy - by),
        fim2: (bx, cy + by),
        ctrl2: (mx, cy + h),
        fim3: (ax, cy + ay),
    })
}

/// Parâmetros de luz da borda — `Borda` sem o Direct2D.
/// Devolve `(kx, ky, ux, uy)`: origem e direção da luz (para o canto
/// iluminado), com `(lx, ly)` na gama 0..=1 quando dados (posição da luz
/// normalizada) ou o default diagonal (-1, -1 → canto superior esquerdo).
pub fn borda_luz(
    r: (f32, f32, f32, f32),
    lx: f32,
    ly: f32,
) -> (f32, f32, f32, f32) {
    let (left, top, right, bottom) = r;
    let w = right - left;
    let h = bottom - top;
    if lx >= 0.0 && ly >= 0.0 {
        let cx = (left + right) / 2.0;
        let cy = (top + bottom) / 2.0;
        let vx = (lx - 0.5) * w;
        let vy = (ly - 0.5) * h;
        let len = (vx * vx + vy * vy).sqrt();
        let (ux, uy) = if len > 0.5 {
            (-vx / len, -vy / len)
        } else {
            (0.70711, 0.70711)
        };
        (cx - ux * (w / 2.0), cy - uy * (h / 2.0), ux, uy)
    } else {
        (left, top, 0.70711, 0.70711)
    }
}

/// `span` da borda: `min(w,h)*0.5 + max(w,h)*0.18`.
pub fn borda_span(w: f32, h: f32) -> f32 {
    w.min(h) * 0.5 + w.max(h) * 0.18
}

/// `gain` da borda: `(dark ? 0.75 : 0.95) * k`.
pub fn borda_gain(dark: bool, k: f32) -> f32 {
    (if dark { 0.75 } else { 0.95 }) * k
}

// ---------------------------------------------------------------------------
// Direct2D (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1Geometry, ID2D1RenderTarget};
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
pub struct ID2D1Factory;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1Geometry;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1RenderTarget;

#[cfg(windows)]
fn cor(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

/// `Borda(rt, r, rad, px, dark, k, clara, spec, lx, ly)` — borda de
/// vidro com brilho de canto e luz ambiente, Direct2D real.
#[cfg(windows)]
pub fn borda(
    rt: &ID2D1RenderTarget,
    r: D2D_RECT_F,
    rad: f32,
    px: f32,
    dark: bool,
    k: f32,
    clara: bool,
    spec: f32,
    lx: f32,
    ly: f32,
) {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
        D2D1_ROUNDED_RECT,
    };
    use windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
    if r.right - r.left < 4.0 || r.bottom - r.top < 4.0 {
        return;
    }
    unsafe {
        let rr = |i: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: r.left + i,
                top: r.top + i,
                right: r.right - i,
                bottom: r.bottom - i,
            },
            radiusX: (rad - i).max(0.0),
            radiusY: (rad - i).max(0.0),
        };
        if !clara {
            if let Ok(line) = rt.CreateSolidColorBrush(
                &cor(0.0, 0.0, 0.0, (if dark { 0.30 } else { 0.10 }) * k),
                None,
            ) {
                let i = 0.5 * px;
                rt.DrawRoundedRectangle(&rr(i), &line, px, None);
            }
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let span = borda_span(w, h);
        let gain = borda_gain(dark, k);
        let (kx, ky, ux, uy) = borda_luz((r.left, r.top, r.right, r.bottom), lx, ly);
        let d = span / 1.41421;
        let canto = |x0: f32, y0: f32, x1: f32, y1: f32, a: f32| {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: cor(1.0, 1.0, 1.0, a) },
                D2D1_GRADIENT_STOP { position: 0.45, color: cor(1.0, 1.0, 1.0, a * 0.28) },
                D2D1_GRADIENT_STOP { position: 1.0, color: cor(1.0, 1.0, 1.0, 0.0) },
            ];
            let gs = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok();
            let Some(gs) = gs else { return None };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: x0, y: y0 },
                endPoint: D2D_POINT_2F { x: x1, y: y1 },
            };
            rt.CreateLinearGradientBrush(&props, None, &gs).ok()
        };
        let cx = (r.left + r.right) / 2.0;
        let cy = (r.top + r.bottom) / 2.0;
        let lit = if spec > 0.001 {
            canto(kx, ky, kx + ux * d, ky + uy * d, 0.42 * gain * spec)
        } else {
            None
        };
        let bx = 2.0 * cx - kx;
        let by = 2.0 * cy - ky;
        let back = if spec > 0.001 {
            canto(bx, by, bx - ux * d, by - uy * d, 0.20 * gain * spec)
        } else {
            None
        };
        for i in 0..2 {
            let inset = (1.0 + i as f32) * px;
            let a = if i == 0 { 0.85 } else { 0.10 };
            let rect = rr(inset);
            if let Some(l) = &lit {
                l.SetOpacity(a);
                rt.DrawRoundedRectangle(&rect, l, px, None);
            }
            if let Some(b) = &back {
                b.SetOpacity(a);
                rt.DrawRoundedRectangle(&rect, b, px, None);
            }
        }
        let amb_a = (if clara {
            if dark { 0.24 } else { 0.42 }
        } else if dark {
            0.16
        } else {
            0.22
        }) * k;
        if let Ok(amb) = rt.CreateSolidColorBrush(&cor(1.0, 1.0, 1.0, amb_a), None) {
            rt.DrawRoundedRectangle(&rr(1.0 * px), &amb, px, None);
        }
    }
}

/// `Borda` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn borda(
    _rt: &ID2D1RenderTarget,
    _r: D2D_RECT_F,
    _rad: f32,
    _px: f32,
    _dark: bool,
    _k: f32,
    _clara: bool,
    _spec: f32,
    _lx: f32,
    _ly: f32,
) {
    unimplemented!("Win32/Direct2D: vidro::Borda — src/comum/vidro.h");
}

/// `Gosma(f, cap, capR, cs, n, broken)` — cápsula com círculos unidos
/// por pontes de gosma, Direct2D real. `cs` são as elipses (o C++
/// recebia ponteiro + `n`).
#[cfg(windows)]
pub fn gosma(
    f: &ID2D1Factory,
    cap: D2D_RECT_F,
    cap_r: f32,
    cs: &[windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE],
    broken: u32,
) -> Option<ID2D1Geometry> {
    use windows::Win32::Graphics::Direct2D::{
        D2D1_COMBINE_MODE_UNION, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F,
    };
    use windows::core::Interface;
    unsafe {
        let rr_geo = f
            .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                rect: cap,
                radiusX: cap_r,
                radiusY: cap_r,
            })
            .ok()?;
        let mut acc: ID2D1Geometry = rr_geo.cast().ok()?;
        let cy = (cap.top + cap.bottom) / 2.0;
        let mut prev = Elipse { x: cap.right - cap_r, y: cy, rx: cap_r, ry: cap_r };
        for (i, c) in cs.iter().enumerate() {
            if c.radiusX < 0.5 || c.radiusY < 0.5 {
                continue;
            }
            let eg = f.CreateEllipseGeometry(c).ok();
            let mut unir = |g: ID2D1Geometry| {
                if let Ok(p) = f.CreatePathGeometry() {
                    if let Ok(s) = p.Open() {
                        if acc.CombineWithGeometry(&g, D2D1_COMBINE_MODE_UNION, None, 0.2, &s).is_ok() {
                            let _ = s.Close();
                            if let Ok(np) = p.cast::<ID2D1Geometry>() {
                                acc = np;
                            }
                        }
                    }
                }
            };
            if let Some(eg) = eg {
                if let Ok(g) = eg.cast::<ID2D1Geometry>() {
                    unir(g);
                }
            }
            let cur = Elipse { x: c.point.x, y: c.point.y, rx: c.radiusX, ry: c.radiusY };
            if let Some(p) = gosma_ponte(prev, cur, cy, i as u32, broken) {
                if let Ok(bp) = f.CreatePathGeometry() {
                    if let Ok(s) = bp.Open() {
                        s.BeginFigure(
                            D2D_POINT_2F { x: p.inicio.0, y: p.inicio.1 },
                            D2D1_FIGURE_BEGIN_FILLED,
                        );
                        s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: D2D_POINT_2F { x: p.ctrl1.0, y: p.ctrl1.1 },
                            point2: D2D_POINT_2F { x: p.fim1.0, y: p.fim1.1 },
                        });
                        s.AddLine(D2D_POINT_2F { x: p.fim2.0, y: p.fim2.1 });
                        s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                            point1: D2D_POINT_2F { x: p.ctrl2.0, y: p.ctrl2.1 },
                            point2: D2D_POINT_2F { x: p.fim3.0, y: p.fim3.1 },
                        });
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = s.Close();
                        if let Ok(g) = bp.cast::<ID2D1Geometry>() {
                            unir(g);
                        }
                    }
                }
            }
            prev = cur;
        }
        Some(acc)
    }
}

/// `Gosma` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn gosma(
    _f: &ID2D1Factory,
    _cap: D2D_RECT_F,
    _cap_r: f32,
    _cs: &[Elipse],
    _broken: u32,
) -> Option<ID2D1Geometry> {
    unimplemented!("Win32/Direct2D: vidro::Gosma — src/comum/vidro.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luz_segue_basico() {
        let mut l = LuzSegue::default();
        // Primeiro passo: salta para o alvo, sem movimento.
        assert!(!l.passo(10.0, 20.0, 0.016));
        assert_eq!((l.x, l.y), (10.0, 20.0));
        // Alvo inválido: desliga.
        assert!(!l.passo(-1.0, 5.0, 0.016));
        assert_eq!(l.x, -1.0);
        // Perseguição: move-se e acaba por assentar.
        let mut l = LuzSegue::default();
        l.passo(0.0, 0.0, 0.016);
        let mut moveu = false;
        for _ in 0..200 {
            if l.passo(100.0, 0.0, 0.016) {
                moveu = true;
            } else {
                break;
            }
        }
        assert!(moveu);
        assert!((l.x - 100.0).abs() < 0.5, "x = {}", l.x);
        assert_eq!(l.vx, 0.0);
    }

    #[test]
    fn gosma_rompe_e_ponte() {
        assert!((gosma_rompe(10.0) - 2.8).abs() < 1e-6);
        let prev = Elipse { x: 0.0, y: 0.0, rx: 10.0, ry: 10.0 };
        let perto = Elipse { x: 21.0, y: 0.0, rx: 10.0, ry: 10.0 };
        // gap = (21-10) - (0+10) = 1 < 2.8 → há ponte.
        let p = gosma_ponte(prev, perto, 0.0, 0, 0).expect("ponte");
        assert!(p.inicio.0 < p.fim1.0);
        // Longe: sem ponte.
        let longe = Elipse { x: 40.0, y: 0.0, rx: 10.0, ry: 10.0 };
        assert!(gosma_ponte(prev, longe, 0.0, 0, 0).is_none());
        // Quebrado: sem ponte.
        assert!(gosma_ponte(prev, perto, 0.0, 0, 1).is_none());
        // À esquerda: sem ponte.
        let esq = Elipse { x: -21.0, y: 0.0, rx: 10.0, ry: 10.0 };
        assert!(gosma_ponte(prev, esq, 0.0, 0, 0).is_none());
        // Círculo demasiado pequeno: sem ponte.
        let peq = Elipse { x: 21.0, y: 0.0, rx: 0.4, ry: 0.4 };
        assert!(gosma_ponte(prev, peq, 0.0, 0, 0).is_none());
    }

    #[test]
    fn borda_parametros() {
        assert!((borda_span(100.0, 50.0) - (25.0 + 18.0)).abs() < 1e-6);
        assert!((borda_gain(true, 1.0) - 0.75).abs() < 1e-6);
        assert!((borda_gain(false, 2.0) - 1.9).abs() < 1e-6);
        // Default: canto superior esquerdo.
        let (kx, ky, ux, uy) = borda_luz((0.0, 0.0, 100.0, 50.0), -1.0, -1.0);
        assert_eq!((kx, ky), (0.0, 0.0));
        assert!((ux - 0.70711).abs() < 1e-5);
        // Luz no centro: direção diagonal (len <= 0.5).
        let (kx, ky, _, _) = borda_luz((0.0, 0.0, 100.0, 50.0), 0.5, 0.5);
        assert!((kx - (50.0 - 0.70711 * 50.0)).abs() < 1e-4, "kx={kx}");
        assert!((ky - (25.0 - 0.70711 * 25.0)).abs() < 1e-4, "ky={ky}");
        // Luz à direita: a origem vai para a borda direita (perto da
        // luz) e a direcção aponta para a esquerda.
        let (kx, _, ux, _) = borda_luz((0.0, 0.0, 100.0, 50.0), 1.0, 0.5);
        assert!(ux < 0.0 && (kx - 100.0).abs() < 1e-4, "kx={kx} ux={ux}");
    }
}
