//! Barra de vídeo (controlos flutuantes) — porte de `src/comum/barra_video.h`.
//!
//! O formato do timecode, o layout dos botões (hit rects) e as fórmulas
//! de volume/posição são lógica pura. O desenho (`Desenha`) e o fundo
//! borrado (`FundoBorrado`) usam Direct2D real no alvo Windows; o
//! acrílico (`Acrilico`) usa Win32 real (`SetWindowCompositionAttribute`
//! via `GetProcAddress`, como o C++). Noutros alvos são stubs
//! `unimplemented!`.

/// Retângulo 2D (DIPs) — `D2D1_RECT_F` sem dependência Direct2D.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Retangulo {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Retangulo {
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Retangulo {
        Retangulo { left, top, right, bottom }
    }
}

/// IDs dos botões (`VOL = 1, BACK, PLAY, FWD, FULL, SCRUB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitId {
    Vol = 1,
    Back,
    Play,
    Fwd,
    Full,
    Scrub,
}

/// Um hit rect — `Hit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub id: HitId,
    pub r: Retangulo,
}

/// Largura/altura de desenho da barra (`LARGURA`/`ALTURA`).
pub const LARGURA: f32 = 458.0;
/// `ALTURA`.
pub const ALTURA: f32 = 98.0;

/// Timecode `HH:MM:SS:FF` (30 fps), com `v` limitado a >= 0.
pub fn tc(v: f64) -> String {
    let v = v.max(0.0);
    let t2 = v as i64;
    let fr = ((v - t2 as f64) * 30.0) as i64;
    format!("{:02}:{:02}:{:02}:{:02}", t2 / 3600, (t2 / 60) % 60, t2 % 60, fr)
}

/// Timecode curto `M:SS`.
pub fn mss(v: f64) -> String {
    let t2 = v.max(0.0) as i64;
    format!("{}:{:02}", t2 / 60, t2 % 60)
}

/// Layout da barra — `Desenha` sem o Direct2D.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Hit rects (ordem do C++: VOL?, BACK, PLAY, FWD, FULL, SCRUB).
    pub hits: Vec<Hit>,
    /// Pista de volume (só quando cabe).
    pub vol_track: Option<Retangulo>,
    /// Barra de progresso (scrub).
    pub scrub: Retangulo,
    /// Fração do scrub (0..=1).
    pub scrub_fracao: f32,
    /// Texto da esquerda (tempo atual).
    pub tempo_esq: String,
    /// Texto da direita (duração).
    pub tempo_dir: String,
    /// `true` quando os timecodes são curtos (`M:SS`).
    pub tempo_curto: bool,
    /// Mostrar o botão AirPlay.
    pub mostrar_ar: bool,
    /// Mostrar o botão de legendas.
    pub mostrar_sub: bool,
    /// `cy` (30.5) e `cx` (W/2) — centros dos controlos.
    pub cy: f32,
    pub cx: f32,
}

/// O layout de `Desenha` para uma barra de largura `w` (a altura `H`
/// é ignorada, como no C++ — `(void)H`; o volume só é usado no
/// desenho da pista, não no layout).
pub fn layout(w: f32, _volume: f32, pos: f64, len: f64) -> Layout {
    let cy = 30.5f32;
    let cx = w / 2.0;
    let mid_l = cx - 41.0 - 11.0 - 12.0;
    let mid_r = cx + 39.0 + 11.0 + 12.0;
    let mostrar_ar = w - 124.5 - 10.0 > mid_r;
    let mostrar_sub = w - 81.0 - 10.0 > mid_r;
    let vol_r = 117.5f32.min(mid_l);
    let vol_on = vol_r - 40.5 >= 24.0;
    let mut hits = Vec::new();
    let mut vol_track = None;
    if vol_on {
        let vol = Retangulo::new(40.5, cy - 2.5, vol_r, cy + 2.5);
        vol_track = Some(vol);
        hits.push(Hit {
            id: HitId::Vol,
            r: Retangulo::new(vol.left - 6.0, cy - 12.0, vol.right + 6.0, cy + 12.0),
        });
    }
    let bx = cx - 41.0;
    let fx = cx + 39.0;
    hits.push(Hit { id: HitId::Back, r: Retangulo::new(bx - 16.0, cy - 14.0, bx + 16.0, cy + 14.0) });
    hits.push(Hit { id: HitId::Play, r: Retangulo::new(cx - 18.0, cy - 18.0, cx + 18.0, cy + 18.0) });
    hits.push(Hit { id: HitId::Fwd, r: Retangulo::new(fx - 16.0, cy - 14.0, fx + 16.0, cy + 14.0) });
    let mx = w - 26.0;
    hits.push(Hit { id: HitId::Full, r: Retangulo::new(mx - 14.0, cy - 14.0, mx + 14.0, cy + 14.0) });
    let by = 73.0f32;
    let tempo_curto = w - 113.0 - 113.5 < 120.0;
    let (tempo_esq, tempo_dir, tw) = if tempo_curto {
        (mss(pos), mss(len), 44.0f32)
    } else {
        (tc(pos), tc(len), 103.0f32)
    };
    let scrub = if tempo_curto {
        Retangulo::new(17.0 + tw + 8.0, by - 2.5, w - 17.0 - tw - 8.0, by + 2.5)
    } else {
        Retangulo::new(113.5, by - 2.5, w - 113.0, by + 2.5)
    };
    let scrub_fracao = if len > 0.0 {
        (pos / len).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    hits.push(Hit {
        id: HitId::Scrub,
        r: Retangulo::new(scrub.left, by - 12.0, scrub.right, by + 12.0),
    });
    Layout {
        hits,
        vol_track,
        scrub,
        scrub_fracao,
        tempo_esq,
        tempo_dir,
        tempo_curto,
        mostrar_ar,
        mostrar_sub,
        cy,
        cx,
    }
}

/// `VolumeEm(hit, x)` — volume 0..=1 a partir da posição do cursor
/// dentro do hit rect de volume.
pub fn volume_em(hit: Retangulo, x: f32) -> f32 {
    ((x - hit.left - 16.0) / (hit.right - hit.left - 32.0)).clamp(0.0, 1.0)
}

/// `PosicaoEm(hit, x)` — posição 0..=1 dentro do hit rect de scrub.
pub fn posicao_em(hit: Retangulo, x: f32) -> f32 {
    ((x - hit.left - 10.0) / (hit.right - hit.left - 20.0)).clamp(0.0, 1.0)
}

// ---------------------------------------------------------------------------
// Direct2D / Win32 (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{ID2D1RenderTarget, ID2D1SolidColorBrush};
#[cfg(windows)]
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1RenderTarget;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1SolidColorBrush;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct IDWriteTextFormat;

#[cfg(windows)]
fn para_d2d(r: Retangulo) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// `Desenha(rt, b, W, H, volume, playing, pos, len, tfL, tfR, hits)` —
/// desenha a barra de vídeo, Direct2D real. Devolve os hit rects.
#[cfg(windows)]
pub fn desenha(
    rt: &ID2D1RenderTarget,
    b: &ID2D1SolidColorBrush,
    w: f32,
    h: f32,
    volume: f32,
    playing: bool,
    pos: f64,
    len: f64,
    tf_l: &IDWriteTextFormat,
    tf_r: &IDWriteTextFormat,
) -> Vec<Hit> {
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_COLOR_F, D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
        D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_NONE,
        D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
        D2D1_SWEEP_DIRECTION_CLOCKWISE,
    };
    use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
    let _ = h;
    let lay = layout(w, volume, pos, len);
    let set = |r: f32, g: f32, b2: f32, a: f32| unsafe {
        b.SetColor(&D2D1_COLOR_F { r, g, b: b2, a });
    };
    unsafe {
        let fac = rt.GetFactory().ok();
        let fill = |build: &dyn Fn(&windows::Win32::Graphics::Direct2D::ID2D1GeometrySink)| {
            let Some(f) = &fac else { return };
            let Ok(g) = f.CreatePathGeometry() else { return };
            let Ok(sk) = g.Open() else { return };
            build(&sk);
            let _ = sk.Close();
            rt.FillGeometry(&g, b, None);
        };
        let stroke = |build: &dyn Fn(&windows::Win32::Graphics::Direct2D::ID2D1GeometrySink), wd: f32| {
            let Some(f) = &fac else { return };
            let Ok(g) = f.CreatePathGeometry() else { return };
            let Ok(sk) = g.Open() else { return };
            build(&sk);
            let _ = sk.Close();
            let sp = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
                endCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
                dashCap: windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND,
                lineJoin: windows::Win32::Graphics::Direct2D::D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: windows::Win32::Graphics::Direct2D::D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            let ss = f.CreateStrokeStyle(&sp, None).ok();
            rt.DrawGeometry(&g, b, wd, ss.as_ref());
        };
        let tri = |a: D2D_POINT_2F, c: D2D_POINT_2F, d: D2D_POINT_2F| {
            fill(&|sk| {
                sk.BeginFigure(a, D2D1_FIGURE_BEGIN_FILLED);
                sk.AddLine(c);
                sk.AddLine(d);
                sk.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
        };
        let knob = |x: f32, y: f32| {
            for k in (1..=3).rev() {
                set(0.0, 0.0, 0.0, 0.07);
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x - 10.0 - k as f32 * 0.4,
                            top: y - 7.5 + k as f32 * 0.4,
                            right: x + 10.0 + k as f32 * 0.4,
                            bottom: y + 7.5 + k as f32 * 0.8,
                        },
                        radiusX: 7.5 + k as f32 * 0.4,
                        radiusY: 7.5 + k as f32 * 0.4,
                    },
                    b,
                );
            }
            set(0.96, 0.96, 0.95, 1.0);
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: x - 10.0, top: y - 7.5, right: x + 10.0, bottom: y + 7.5 },
                    radiusX: 7.5,
                    radiusY: 7.5,
                },
                b,
            );
        };
        let track = |r: D2D_RECT_F, f: f32| {
            set(1.0, 1.0, 1.0, 0.26);
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 2.5, radiusY: 2.5 }, b);
            let kx = r.left + 10.0 + (r.right - r.left - 20.0) * f;
            set(1.0, 1.0, 1.0, 0.94);
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: r.left, top: r.top, right: kx, bottom: r.bottom },
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                b,
            );
            knob(kx, (r.top + r.bottom) / 2.0);
        };
        set(0.36, 0.34, 0.31, 0.52);
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.0, top: 0.0, right: w, bottom: h },
                radiusX: 22.0,
                radiusY: 22.0,
            },
            b,
        );
        set(1.0, 1.0, 1.0, 0.20);
        rt.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w - 0.5, bottom: h - 0.5 },
                radiusX: 21.5,
                radiusY: 21.5,
            },
            b,
            1.0,
            None,
        );
        let cy = lay.cy;
        let cx = lay.cx;
        let ic = (1.0f32, 1.0f32, 1.0f32, 0.86f32);
        set(ic.0, ic.1, ic.2, ic.3);
        fill(&|sk| {
            sk.BeginFigure(D2D_POINT_2F { x: 20.0, y: cy - 2.6 }, D2D1_FIGURE_BEGIN_FILLED);
            sk.AddLine(D2D_POINT_2F { x: 23.2, y: cy - 2.6 });
            sk.AddLine(D2D_POINT_2F { x: 27.5, y: cy - 6.5 });
            sk.AddLine(D2D_POINT_2F { x: 27.5, y: cy + 6.5 });
            sk.AddLine(D2D_POINT_2F { x: 23.2, y: cy + 2.6 });
            sk.AddLine(D2D_POINT_2F { x: 20.0, y: cy + 2.6 });
            sk.EndFigure(D2D1_FIGURE_END_CLOSED);
        });
        for k in 0..2 {
            if volume <= if k == 1 { 0.5 } else { 0.01 } {
                break;
            }
            let (rr, a) = if k == 1 { (6.5f32, 0.95f32) } else { (3.6f32, 0.85f32) };
            stroke(
                &|sk| {
                    sk.BeginFigure(
                        D2D_POINT_2F { x: 28.5 + rr * 0.6, y: cy - rr * a },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sk.AddArc(&D2D1_ARC_SEGMENT {
                        point: D2D_POINT_2F { x: 28.5 + rr * 0.6, y: cy + rr * a },
                        size: D2D_SIZE_F { width: rr, height: rr },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sk.EndFigure(D2D1_FIGURE_END_OPEN);
                },
                1.4,
            );
        }
        if let Some(vol) = lay.vol_track {
            track(para_d2d(vol), volume);
        }
        set(ic.0, ic.1, ic.2, ic.3);
        let bx = cx - 41.0;
        let fx = cx + 39.0;
        tri(
            D2D_POINT_2F { x: bx - 11.0, y: cy },
            D2D_POINT_2F { x: bx, y: cy - 6.5 },
            D2D_POINT_2F { x: bx, y: cy + 6.5 },
        );
        tri(
            D2D_POINT_2F { x: bx, y: cy },
            D2D_POINT_2F { x: bx + 11.0, y: cy - 6.5 },
            D2D_POINT_2F { x: bx + 11.0, y: cy + 6.5 },
        );
        tri(
            D2D_POINT_2F { x: fx + 11.0, y: cy },
            D2D_POINT_2F { x: fx, y: cy - 6.5 },
            D2D_POINT_2F { x: fx, y: cy + 6.5 },
        );
        tri(
            D2D_POINT_2F { x: fx, y: cy },
            D2D_POINT_2F { x: fx - 11.0, y: cy - 6.5 },
            D2D_POINT_2F { x: fx - 11.0, y: cy + 6.5 },
        );
        set(1.0, 1.0, 1.0, 0.94);
        if playing {
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: cx - 8.5, top: cy - 12.5, right: cx - 2.5, bottom: cy + 12.5 },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                b,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F { left: cx + 2.5, top: cy - 12.5, right: cx + 8.5, bottom: cy + 12.5 },
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                b,
            );
        } else {
            fill(&|sk| {
                sk.BeginFigure(D2D_POINT_2F { x: cx - 9.0, y: cy - 12.0 }, D2D1_FIGURE_BEGIN_FILLED);
                sk.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F { x: cx - 9.0, y: cy - 14.5 },
                    point2: D2D_POINT_2F { x: cx - 6.8, y: cy - 13.2 },
                });
                sk.AddLine(D2D_POINT_2F { x: cx + 13.0, y: cy - 1.4 });
                sk.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F { x: cx + 15.0, y: cy },
                    point2: D2D_POINT_2F { x: cx + 13.0, y: cy + 1.4 },
                });
                sk.AddLine(D2D_POINT_2F { x: cx - 6.8, y: cy + 13.2 });
                sk.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: D2D_POINT_2F { x: cx - 9.0, y: cy + 14.5 },
                    point2: D2D_POINT_2F { x: cx - 9.0, y: cy + 12.0 },
                });
                sk.EndFigure(D2D1_FIGURE_END_CLOSED);
            });
        }
        set(1.0, 1.0, 1.0, 0.78);
        let ax = w - 124.5;
        let sx = w - 81.0;
        let mx = w - 26.0;
        if lay.mostrar_ar {
            stroke(
                &|sk| {
                    sk.BeginFigure(D2D_POINT_2F { x: ax - 4.5, y: cy + 5.5 }, D2D1_FIGURE_BEGIN_HOLLOW);
                    sk.AddLine(D2D_POINT_2F { x: ax - 9.0, y: cy + 5.5 });
                    sk.AddLine(D2D_POINT_2F { x: ax - 9.0, y: cy - 7.0 });
                    sk.AddLine(D2D_POINT_2F { x: ax + 9.0, y: cy - 7.0 });
                    sk.AddLine(D2D_POINT_2F { x: ax + 9.0, y: cy + 5.5 });
                    sk.AddLine(D2D_POINT_2F { x: ax + 4.5, y: cy + 5.5 });
                    sk.EndFigure(D2D1_FIGURE_END_OPEN);
                },
                1.3,
            );
            tri(
                D2D_POINT_2F { x: ax, y: cy + 1.0 },
                D2D_POINT_2F { x: ax + 5.0, y: cy + 8.0 },
                D2D_POINT_2F { x: ax - 5.0, y: cy + 8.0 },
            );
        }
        if lay.mostrar_sub {
            stroke(
                &|sk| {
                    sk.BeginFigure(D2D_POINT_2F { x: sx - 6.0, y: cy + 5.0 }, D2D1_FIGURE_BEGIN_HOLLOW);
                    sk.AddLine(D2D_POINT_2F { x: sx - 7.0, y: cy + 5.0 });
                    sk.AddArc(&D2D1_ARC_SEGMENT {
                        point: D2D_POINT_2F { x: sx - 9.0, y: cy + 3.0 },
                        size: D2D_SIZE_F { width: 2.0, height: 2.0 },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sk.AddLine(D2D_POINT_2F { x: sx - 9.0, y: cy - 5.0 });
                    sk.AddArc(&D2D1_ARC_SEGMENT {
                        point: D2D_POINT_2F { x: sx - 7.0, y: cy - 7.0 },
                        size: D2D_SIZE_F { width: 2.0, height: 2.0 },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sk.AddLine(D2D_POINT_2F { x: sx + 7.0, y: cy - 7.0 });
                    sk.AddArc(&D2D1_ARC_SEGMENT {
                        point: D2D_POINT_2F { x: sx + 9.0, y: cy - 5.0 },
                        size: D2D_SIZE_F { width: 2.0, height: 2.0 },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sk.AddLine(D2D_POINT_2F { x: sx + 9.0, y: cy + 3.0 });
                    sk.AddArc(&D2D1_ARC_SEGMENT {
                        point: D2D_POINT_2F { x: sx + 7.0, y: cy + 5.0 },
                        size: D2D_SIZE_F { width: 2.0, height: 2.0 },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sk.AddLine(D2D_POINT_2F { x: sx - 2.0, y: cy + 5.0 });
                    sk.AddLine(D2D_POINT_2F { x: sx - 6.0, y: cy + 8.5 });
                    sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                },
                1.3,
            );
            rt.DrawLine(
                D2D_POINT_2F { x: sx - 5.0, y: cy - 1.5 },
                D2D_POINT_2F { x: sx + 5.0, y: cy - 1.5 },
                b,
                1.2,
                None,
            );
            rt.DrawLine(
                D2D_POINT_2F { x: sx - 5.0, y: cy + 1.5 },
                D2D_POINT_2F { x: sx + 2.0, y: cy + 1.5 },
                b,
                1.2,
                None,
            );
        }
        stroke(
            &|sk| {
                for o in [-3.5f32, 2.5] {
                    sk.BeginFigure(
                        D2D_POINT_2F { x: mx + o - 2.5, y: cy - 5.5 },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sk.AddLine(D2D_POINT_2F { x: mx + o + 2.5, y: cy });
                    sk.AddLine(D2D_POINT_2F { x: mx + o - 2.5, y: cy + 5.5 });
                    sk.EndFigure(D2D1_FIGURE_END_OPEN);
                }
            },
            1.4,
        );
        let by = 73.0f32;
        set(1.0, 1.0, 1.0, 0.72);
        let tw = if lay.tempo_curto { 44.0f32 } else { 103.0f32 };
        let a1: Vec<u16> = lay.tempo_esq.encode_utf16().collect();
        let a2: Vec<u16> = lay.tempo_dir.encode_utf16().collect();
        rt.DrawText(
            &a1,
            tf_l,
            &D2D_RECT_F { left: 17.0, top: by - 10.0, right: 17.0 + tw, bottom: by + 10.0 },
            b,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        rt.DrawText(
            &a2,
            tf_r,
            &D2D_RECT_F { left: w - 17.0 - tw, top: by - 10.0, right: w - 17.0, bottom: by + 10.0 },
            b,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        track(para_d2d(lay.scrub), lay.scrub_fracao);
    }
    lay.hits
}

/// `Desenha` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn desenha(
    _rt: &ID2D1RenderTarget,
    _b: &ID2D1SolidColorBrush,
    _w: f32,
    _h: f32,
    _volume: f32,
    _playing: bool,
    _pos: f64,
    _len: f64,
    _tf_l: &IDWriteTextFormat,
    _tf_r: &IDWriteTextFormat,
) -> Vec<Hit> {
    unimplemented!("Win32/Direct2D: barravideo::Desenha — src/comum/barra_video.h");
}

/// `FundoBorrado(rt, src, scr, sc, dst, rad, sigma)` — fundo desfocado
/// da janela `src` por baixo de `dst` (Win32 + Direct2D real).
#[cfg(windows)]
pub fn fundo_borrado(
    rt: &ID2D1RenderTarget,
    src: windows::Win32::Foundation::HWND,
    scr: windows::Win32::Foundation::RECT,
    sc: f32,
    dst: Retangulo,
    rad: f32,
    sigma: f32,
) -> bool {
    use std::sync::Mutex;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
        D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
        D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_PROPERTY_TYPE_FLOAT,
        D2D1_PROPERTY_TYPE_UINT32, CLSID_D2D1GaussianBlur, ID2D1DeviceContext,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_IGNORE, D2D1_BORDER_MODE_HARD, D2D1_COMPOSITE_MODE_SOURCE_OVER,
        D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_PROPERTIES;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteObject, GdiFlush, BITMAPINFO, BITMAPINFOHEADER,
        BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::core::Interface;

    struct Cache {
        mem: HDC,
        bmp: HBITMAP,
        bits: *mut core::ffi::c_void,
        bw: i32,
        bh: i32,
        last: HWND,
        at: u32,
    }
    unsafe impl Send for Cache {}
    static CACHE: Mutex<Cache> = Mutex::new(Cache {
        mem: HDC(std::ptr::null_mut()),
        bmp: HBITMAP(std::ptr::null_mut()),
        bits: std::ptr::null_mut(),
        bw: 0,
        bh: 0,
        last: HWND(std::ptr::null_mut()),
        at: 0,
    });

    unsafe {
        if src.0.is_null() || !IsWindowVisible(src).as_bool() {
            return false;
        }
        let mut wr = RECT::default();
        if GetWindowRect(src, &mut wr).is_err() {
            return false;
        }
        let ww = wr.right - wr.left;
        let wh = wr.bottom - wr.top;
        if ww <= 0 || wh <= 0 {
            return false;
        }
        let mut cache = CACHE.lock().unwrap();
        if cache.mem.0.is_null() {
            cache.mem = CreateCompatibleDC(None);
        }
        if ww != cache.bw || wh != cache.bh {
            if !cache.bmp.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(cache.bmp.0));
            }
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = ww;
            bi.bmiHeader.biHeight = -wh;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            match CreateDIBSection(None, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => {
                    cache.bmp = b;
                    cache.bits = bits;
                }
                Err(_) => {
                    cache.bw = 0;
                    cache.bh = 0;
                    return false;
                }
            }
            use windows::Win32::Graphics::Gdi::SelectObject;
            let _ = SelectObject(cache.mem, HGDIOBJ(cache.bmp.0));
            cache.bw = ww;
            cache.bh = wh;
            cache.last = HWND(std::ptr::null_mut());
        }
        let now = GetTickCount();
        if cache.last != src || now.wrapping_sub(cache.at) > 100 {
            // PW_RENDERFULLCONTENT = 2.
            if !PrintWindow(src, cache.mem, PRINT_WINDOW_FLAGS(2)).as_bool() {
                return false;
            }
            let _ = GdiFlush();
            cache.last = src;
            cache.at = now;
        }
        let x0 = (scr.left - wr.left).clamp(0, ww);
        let y0 = (scr.top - wr.top).clamp(0, wh);
        let x1 = (scr.right - wr.left).clamp(0, ww);
        let y1 = (scr.bottom - wr.top).clamp(0, wh);
        if x1 - x0 < 2 || y1 - y0 < 2 {
            return false;
        }
        let bp = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0 * sc,
            dpiY: 96.0 * sc,
        };
        let src_ptr = (cache.bits as *const u8).add(((y0 * ww + x0) * 4) as usize);
        let b = match rt.CreateBitmap(
            windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                width: (x1 - x0) as u32,
                height: (y1 - y0) as u32,
            },
            Some(src_ptr as *const core::ffi::c_void),
            (ww * 4) as u32,
            &bp,
        ) {
            Ok(b) => b,
            Err(_) => return false,
        };
        let at2 = D2D_POINT_2F {
            x: dst.left + (x0 - (scr.left - wr.left)) as f32 / sc,
            y: dst.top + (y0 - (scr.top - wr.top)) as f32 / sc,
        };
        let fac = rt.GetFactory().ok();
        let dst_r = para_d2d(dst);
        let mut ok = false;
        if let Some(f) = &fac {
            if let Ok(rg) = f.CreateRoundedRectangleGeometry(&windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: dst_r,
                radiusX: rad,
                radiusY: rad,
            }) {
                if let Ok(geo) = rg.cast::<windows::Win32::Graphics::Direct2D::ID2D1Geometry>() {
                    let params = D2D1_LAYER_PARAMETERS {
                        contentBounds: windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                            left: f32::NEG_INFINITY,
                            top: f32::NEG_INFINITY,
                            right: f32::INFINITY,
                            bottom: f32::INFINITY,
                        },
                        geometricMask: std::mem::ManuallyDrop::new(Some(geo)),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: windows::Foundation::Numerics::Matrix3x2::default(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    rt.PushLayer(&params, None);
                    if let Ok(dc) = rt.cast::<ID2D1DeviceContext>() {
                        if let Ok(fx) = dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                            if let Ok(img) = b.cast::<
                                windows::Win32::Graphics::Direct2D::ID2D1Image,
                            >() {
                                fx.SetInput(0, Some(&img), true);
                                let _ = fx.SetValue(
                                    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
                                    D2D1_PROPERTY_TYPE_FLOAT,
                                    &sigma.to_le_bytes(),
                                );
                                let _ = fx.SetValue(
                                    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
                                    D2D1_PROPERTY_TYPE_UINT32,
                                    &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes(),
                                );
                                if let Ok(out) = fx.GetOutput() {
                                    dc.DrawImage(
                                        &out,
                                        Some(&at2),
                                        None,
                                        D2D1_INTERPOLATION_MODE_LINEAR,
                                        D2D1_COMPOSITE_MODE_SOURCE_OVER,
                                    );
                                    ok = true;
                                }
                            }
                        }
                    }
                    if !ok {
                        if let Ok(reduz) = rt.CreateCompatibleRenderTarget(
                            Some(&windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F {
                                width: ((x1 - x0) as f32 / 10.0).max(1.0),
                                height: ((y1 - y0) as f32 / 10.0).max(1.0),
                            }),
                            None,
                            None,
                            windows::Win32::Graphics::Direct2D::D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                        ) {
                            reduz.BeginDraw();
                            let sz = b.GetSize();
                            reduz.DrawBitmap(
                                &b,
                                Some(&D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: (sz.width / 10.0).max(1.0),
                                    bottom: (sz.height / 10.0).max(1.0),
                                }),
                                1.0,
                                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                None,
                            );
                            let _ = reduz.EndDraw(None, None);
                            if let Ok(sb) = reduz.GetBitmap() {
                                rt.DrawBitmap(
                                    &sb,
                                    Some(&D2D_RECT_F {
                                        left: at2.x,
                                        top: at2.y,
                                        right: at2.x + sz.width,
                                        bottom: at2.y + sz.height,
                                    }),
                                    1.0,
                                    windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                                    None,
                                );
                                ok = true;
                            }
                        }
                    }
                    rt.PopLayer();
                }
            }
        }
        ok
    }
}

/// `FundoBorrado` fora do Windows: sem Win32/Direct2D.
#[cfg(not(windows))]
pub fn fundo_borrado(
    _rt: &ID2D1RenderTarget,
    _src: isize,
    _scr: (i32, i32, i32, i32),
    _sc: f32,
    _dst: Retangulo,
    _rad: f32,
    _sigma: f32,
) -> bool {
    unimplemented!("Win32/Direct2D: barravideo::FundoBorrado — src/comum/barra_video.h");
}

/// `AcrilicoProc` — `MA_NOACTIVATE` no `WM_MOUSEACTIVATE`, resto em
/// `DefWindowProcW` (só no alvo Windows).
#[cfg(windows)]
pub unsafe extern "system" fn acrilico_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, MA_NOACTIVATE, WM_MOUSEACTIVATE,
    };
    if msg == WM_MOUSEACTIVATE {
        return windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// `Acrilico(hi, owner, tint, corner)` — janela acrílica
/// (`ACCENT_ENABLE_BLURBEHIND`, estado 4) por baixo da janela dona
/// (Win32 real; `SetWindowCompositionAttribute` via `GetProcAddress`,
/// como o C++).
#[cfg(windows)]
pub fn acrilico(
    hi: windows::Win32::Foundation::HINSTANCE,
    owner: windows::Win32::Foundation::HWND,
    tint_aabb_ggrr: u32,
    corner: u32,
) -> Option<windows::Win32::Foundation::HWND> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::GetStockObject;
    use windows::Win32::Graphics::Gdi::BLACK_BRUSH;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, RegisterClassExW, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    #[repr(C)]
    struct AccentPolicy {
        state: i32,
        flags: i32,
        gradient: u32,
        anim: i32,
    }
    #[repr(C)]
    struct WcaData {
        attr: i32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WcaData) -> windows::Win32::Foundation::BOOL;

    static REG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    unsafe {
        let _ = *REG.get_or_init(|| {
            let mut gc = WNDCLASSEXW::default();
            gc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            gc.lpfnWndProc = Some(acrilico_proc);
            gc.hInstance = hi;
            gc.lpszClassName = w!("C_ThemeVidroAcrilico");
            gc.hbrBackground = windows::Win32::Graphics::Gdi::HBRUSH(GetStockObject(BLACK_BRUSH).0);
            RegisterClassExW(&gc) != 0
        });
        let g = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("C_ThemeVidroAcrilico"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            owner,
            None,
            hi,
            None,
        );
        let Ok(g) = g else { return None };
        let none: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(g, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const u32 as *const core::ffi::c_void, 4);
        let _ = DwmSetWindowAttribute(g, DWMWA_BORDER_COLOR, &none as *const u32 as *const core::ffi::c_void, 4);
        let h = GetModuleHandleW(w!("user32.dll")).ok()?;
        let f = GetProcAddress(h, windows::core::s!("SetWindowCompositionAttribute"));
        let f: Option<SetWindowCompositionAttributeFn> = std::mem::transmute(f);
        let Some(f) = f else {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(g);
            return None;
        };
        let mut ap = AccentPolicy { state: 4, flags: 0, gradient: tint_aabb_ggrr, anim: 0 };
        let mut d = WcaData { attr: 19, data: &mut ap as *mut AccentPolicy as *mut core::ffi::c_void, size: std::mem::size_of::<AccentPolicy>() };
        if !f(g, &mut d).as_bool() {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(g);
            return None;
        }
        Some(g)
    }
}

/// `Acrilico` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn acrilico(_hi: isize, _owner: isize, _tint_aabb_ggrr: u32, _corner: u32) -> Option<isize> {
    unimplemented!("Win32: barravideo::Acrilico (SetWindowCompositionAttribute) — src/comum/barra_video.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tc_e_mss() {
        assert_eq!(tc(0.0), "00:00:00:00");
        assert_eq!(tc(3661.0), "01:01:01:00");
        assert_eq!(tc(65.5), "00:01:05:15");
        assert_eq!(tc(-5.0), "00:00:00:00");
        assert_eq!(tc(0.999), "00:00:00:29");
        assert_eq!(mss(65.0), "1:05");
        assert_eq!(mss(0.0), "0:00");
        assert_eq!(mss(-3.0), "0:00");
    }

    #[test]
    fn layout_458() {
        let l = layout(LARGURA, 0.8, 30.0, 120.0);
        assert_eq!(l.cx, 229.0);
        assert_eq!(l.cy, 30.5);
        // Largura 458: timecodes longos (458 - 113 - 113.5 = 231.5 >= 120).
        assert!(!l.tempo_curto);
        assert_eq!(l.tempo_esq, "00:00:30:00");
        assert_eq!(l.tempo_dir, "00:02:00:00");
        assert!((l.scrub_fracao - 0.25).abs() < 1e-6);
        // 6 hits: VOL, BACK, PLAY, FWD, FULL, SCRUB.
        assert_eq!(l.hits.len(), 6);
        assert_eq!(l.hits[0].id, HitId::Vol);
        assert_eq!(l.hits[1].id, HitId::Back);
        assert_eq!(l.hits[2].id, HitId::Play);
        assert_eq!(l.hits[3].id, HitId::Fwd);
        assert_eq!(l.hits[4].id, HitId::Full);
        assert_eq!(l.hits[5].id, HitId::Scrub);
        // Play centrado em cx.
        let play = l.hits[2].r;
        assert!((play.left - (229.0 - 18.0)).abs() < 1e-6);
        assert!((play.right - (229.0 + 18.0)).abs() < 1e-6);
        // AirPlay e legendas cabem a 458.
        assert!(l.mostrar_ar && l.mostrar_sub);
        assert!(l.vol_track.is_some());
    }

    #[test]
    fn layout_estreito() {
        // Largura 200: sem volume, sem AirPlay/legendas, timecodes curtos.
        let l = layout(200.0, 0.5, 65.0, 120.0);
        assert!(l.tempo_curto);
        assert_eq!(l.tempo_esq, "1:05");
        assert_eq!(l.tempo_dir, "2:00");
        assert!(l.vol_track.is_none());
        assert!(!l.mostrar_ar && !l.mostrar_sub);
        assert_eq!(l.hits.len(), 5); // sem VOL
        assert_eq!(l.hits[0].id, HitId::Back);
    }

    #[test]
    fn volume_e_posicao() {
        let hit = Retangulo::new(34.5, 18.5, 123.5, 42.5);
        assert!((volume_em(hit, 34.5 + 16.0) - 0.0).abs() < 1e-6);
        assert!((volume_em(hit, 123.5 - 16.0) - 1.0).abs() < 1e-6);
        assert!((volume_em(hit, -100.0) - 0.0).abs() < 1e-6);
        let scrub = Retangulo::new(113.5, 60.5, 345.0, 85.5);
        assert!((posicao_em(scrub, 113.5 + 10.0) - 0.0).abs() < 1e-6);
        assert!((posicao_em(scrub, 345.0 - 10.0) - 1.0).abs() < 1e-6);
        assert!((posicao_em(scrub, 229.25) - 0.5).abs() < 1e-6);
    }
}
