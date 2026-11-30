//! Cantos "squircle" — porte de `src/comum/squircle.h`.
//!
//! `SqRetangulo` (Direct2D) é implementado de verdade com o crate `windows`
//! (`ID2D1GeometrySink`) no alvo Windows; noutros alvos é um stub
//! `unimplemented!` (a interface Direct2D não existe fora do Windows).
//!
//! Diferença face ao original: `PerfilSq` usava um cache `thread_local`
//! (`std::map<int, SqPerfil>`); aqui o perfil é recalculado em cada chamada
//! — comportamento idêntico, só sem o cache.

// O crate `windows` 0.58 tem `#![cfg(windows)]` no lib.rs: fora do Windows
// nem o módulo `windows::Win32` existe. Os tipos Direct2D só existem no
// alvo Windows; noutros alvos definem-se tipos stub com a mesma forma para
// `sq_retangulo` manter a assinatura e `cargo test` no host compilar.
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F as D2D1_POINT_2F,
    D2D_RECT_F as D2D1_RECT_F,
};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::ID2D1GeometrySink;
#[cfg(not(windows))]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct D2D1_RECT_F {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1GeometrySink;

/// Perfil de um canto squircle — `SqPerfil`.
#[derive(Debug, Clone, PartialEq)]
pub struct SqPerfil {
    /// Raio pedido (já quantizado a múltiplos de 1/8, como no C++).
    pub r: f32,
    /// Extensão do canto (`p = (1 + 0.6) * R`).
    pub p: f32,
    /// Coordenadas x do perfil (decrescentes, de `p` a 0).
    pub xs: Vec<f32>,
    /// Coordenadas y do perfil (crescentes, de 0 a `p`).
    pub ys: Vec<f32>,
}

impl SqPerfil {
    /// Altura `y` do perfil para um dado `dx` — interpolação linear entre
    /// os pontos amostrados; 0 quando `dx >= p`.
    pub fn yat(&self, dx: f32) -> f32 {
        if dx >= self.p {
            return 0.0;
        }
        for i in 0..self.xs.len().saturating_sub(1) {
            if dx <= self.xs[i] && dx >= self.xs[i + 1] {
                let t = if self.xs[i] == self.xs[i + 1] {
                    0.0
                } else {
                    (self.xs[i] - dx) / (self.xs[i] - self.xs[i + 1])
                };
                return self.ys[i] + t * (self.ys[i + 1] - self.ys[i]);
            }
        }
        self.p
    }

    /// Distância euclidiana mínima ao perfil (polilinha amostrada).
    pub fn dist(&self, x: f32, y: f32) -> f32 {
        let mut best = 1e9f32;
        for i in 0..self.xs.len().saturating_sub(1) {
            let ax = self.xs[i];
            let ay = self.ys[i];
            let bx = self.xs[i + 1] - ax;
            let by = self.ys[i + 1] - ay;
            let l2 = bx * bx + by * by;
            let t = if l2 > 0.0 {
                ((x - ax) * bx + (y - ay) * by) / l2
            } else {
                0.0
            }
            .clamp(0.0, 1.0);
            let ex = x - (ax + t * bx);
            let ey = y - (ay + t * by);
            best = best.min(ex * ex + ey * ey);
        }
        best.sqrt()
    }
}

/// `PerfilSq(R)` — constrói o perfil do canto: uma curva de Bézier de
/// entrada, um arco de círculo e uma curva de Bézier de saída, amostrados
/// em 16 + 10 + 16 pontos. `R` é quantizado a múltiplos de 1/8.
pub fn perfil_sq(r_in: f32) -> SqPerfil {
    let key = (r_in.max(0.0) * 8.0).round() as i32;
    let r = key as f32 / 8.0;
    let mut p_perfil = SqPerfil {
        r,
        p: 0.0,
        xs: Vec::new(),
        ys: Vec::new(),
    };
    let sm = 0.6f32;
    let deg = std::f32::consts::PI / 180.0;
    let p = (1.0 + sm) * r;
    let arc_measure = 90.0 * (1.0 - sm);
    let arc_len = (arc_measure / 2.0 * deg).sin() * r * 1.41421356;
    let alpha = (90.0 - arc_measure) / 2.0;
    let p34 = r * (alpha / 2.0 * deg).tan();
    let beta = 45.0 * sm;
    let c = p34 * (beta * deg).cos();
    let d = c * (beta * deg).tan();
    let b = (p - arc_len - c - d) / 3.0;
    let a = 2.0 * b;
    p_perfil.p = p;
    if r <= 0.0 {
        p_perfil.xs = vec![0.0, 0.0];
        p_perfil.ys = vec![0.0, 0.0];
        return p_perfil;
    }
    // Ponto do perfil: x é medido a partir de `p` (no C++: lambda `add`).
    // `fn` aninhada (sem capturas) em vez de closure, para `bez` e o arco
    // poderem partilhá-la sem conflitos de borrow.
    fn add_pt(p: f32, x: f32, y: f32, xs: &mut Vec<f32>, ys: &mut Vec<f32>) {
        xs.push(p - x);
        ys.push(y);
    }
    // Bézier cúbica amostrada em 16 segmentos (no C++: lambda `bez`).
    fn bez(
        p: f32,
        x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32,
        first: bool,
        xs: &mut Vec<f32>, ys: &mut Vec<f32>,
    ) {
        let k0 = if first { 0 } else { 1 };
        for k in k0..=16 {
            let t = k as f32 / 16.0;
            let u = 1.0 - t;
            add_pt(
                p,
                u * u * u * x0 + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * x3,
                u * u * u * y0 + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * y3,
                xs,
                ys,
            );
        }
    }
    let p3x = a + b + c;
    let p3y = d;
    let p4x = p3x + arc_len;
    let p4y = p3y + arc_len;
    bez(p, 0.0, 0.0, a, 0.0, a + b, 0.0, p3x, p3y, true, &mut p_perfil.xs, &mut p_perfil.ys);
    let cx = p - r;
    let cy = r;
    let a0 = (p3y - cy).atan2(p3x - cx);
    let a1 = (p4y - cy).atan2(p4x - cx);
    for k in 1..=10 {
        let an = a0 + (a1 - a0) * k as f32 / 10.0;
        add_pt(p, cx + r * an.cos(), cy + r * an.sin(), &mut p_perfil.xs, &mut p_perfil.ys);
    }
    bez(p, p4x, p4y, p4x + d, p4y + c, p4x + d, p4y + b + c, p4x + d, p4y + a + b + c, false, &mut p_perfil.xs, &mut p_perfil.ys);
    p_perfil
}

/// `SqRaio(r, hw, hh)` — raio limitado a `[0, min(hw, hh) / 1.6]`.
pub fn sq_raio(r: f32, hw: f32, hh: f32) -> f32 {
    0.0f32.max(r.min(hw.min(hh) / 1.6))
}

/// `SqRetangulo(sk, r, radius)` — emite o retângulo squircle no sink
/// Direct2D, exatamente como o C++ (4 cantos espelhados a partir do perfil).
pub fn sq_retangulo(sk: &ID2D1GeometrySink, r: D2D1_RECT_F, radius: f32) {
    #[cfg(windows)]
    unsafe {
        // (D2D1_FIGURE_BEGIN_FILLED / D2D1_FIGURE_END_CLOSED / D2D_POINT_2F
        // vêm do `use` de `Direct2D::Common` no topo do módulo.)
        let raio = sq_raio(radius, (r.right - r.left) / 2.0, (r.bottom - r.top) / 2.0);
        let perfil = perfil_sq(raio);
        let p = if raio > 0.0 { perfil.p } else { 0.0 };
        let n = perfil.xs.len();
        let pt = |x: f32, y: f32| D2D1_POINT_2F { x, y };
        sk.BeginFigure(pt(r.left + p, r.top), D2D1_FIGURE_BEGIN_FILLED);
        sk.AddLine(pt(r.right - p, r.top));
        for i in 0..n {
            if raio > 0.0 {
                sk.AddLine(pt(r.right - perfil.xs[i], r.top + perfil.ys[i]));
            }
        }
        sk.AddLine(pt(r.right, r.bottom - p));
        for i in 0..n {
            if raio > 0.0 {
                sk.AddLine(pt(r.right - perfil.ys[i], r.bottom - perfil.xs[i]));
            }
        }
        sk.AddLine(pt(r.left + p, r.bottom));
        for i in 0..n {
            if raio > 0.0 {
                sk.AddLine(pt(r.left + perfil.xs[i], r.bottom - perfil.ys[i]));
            }
        }
        sk.AddLine(pt(r.left, r.top + p));
        for i in 0..n {
            if raio > 0.0 {
                sk.AddLine(pt(r.left + perfil.ys[i], r.top + perfil.xs[i]));
            }
        }
        sk.EndFigure(D2D1_FIGURE_END_CLOSED);
    }
    #[cfg(not(windows))]
    {
        let _ = (sk, r, radius);
        unimplemented!("Win32/Direct2D: SqRetangulo");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_sq_zero() {
        let p = perfil_sq(0.0);
        assert_eq!(p.p, 0.0);
        assert_eq!(p.xs, vec![0.0, 0.0]);
        assert_eq!(p.ys, vec![0.0, 0.0]);
        assert_eq!(p.yat(0.0), 0.0);
    }

    #[test]
    fn perfil_sq_positivo() {
        let p = perfil_sq(8.0);
        assert!(p.p > 0.0, "p = {}", p.p);
        assert!((p.p - 1.6 * 8.0).abs() < 1e-5);
        assert!(!p.xs.is_empty());
        assert_eq!(p.xs.len(), p.ys.len());
        // O perfil começa em (p, 0) e termina em (0, p).
        assert!((p.xs[0] - p.p).abs() < 1e-5);
        assert!((p.ys[0]).abs() < 1e-5);
        assert!((p.xs[p.xs.len() - 1]).abs() < 1e-5);
        assert!((p.ys[p.ys.len() - 1] - p.p).abs() < 1e-4);
        // Yat(0) = p (último ponto) e Yat(>= p) = 0.
        assert!((p.yat(0.0) - p.p).abs() < 1e-4);
        assert_eq!(p.yat(p.p), 0.0);
        assert_eq!(p.yat(p.p + 5.0), 0.0);
    }

    #[test]
    fn sq_raio_limites() {
        assert_eq!(sq_raio(100.0, 10.0, 10.0), 10.0 / 1.6);
        assert_eq!(sq_raio(-5.0, 10.0, 10.0), 0.0);
        assert_eq!(sq_raio(3.0, 10.0, 10.0), 3.0);
        assert_eq!(sq_raio(100.0, 10.0, 4.0), 4.0 / 1.6);
    }

    #[test]
    fn dist_nao_negativa_e_zero_na_curva() {
        let p = perfil_sq(8.0);
        assert!(p.dist(100.0, 100.0) >= 0.0);
        assert!(p.dist(0.0, 0.0) >= 0.0);
        // Um ponto amostrado da curva está sobre a curva: distância ~0.
        let d = p.dist(p.xs[5], p.ys[5]);
        assert!(d < 1e-4, "dist = {d}");
    }
}
