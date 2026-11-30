//! Ícone de documento genérico — porte de `src/comum/docicone.h`.
//!
//! A extensão, a classificação de app e a escolha de glifo/cor por
//! extensão são lógica pura. O desenho do ícone (`Pixels`, WIC + Direct2D
//! real) só existe no alvo Windows; noutros alvos é um stub
//! `unimplemented!`.

/// `Ext(name)` — extensão em minúsculas, sem o ponto; `""` quando não há
/// ponto depois da última barra.
pub fn ext(name: &str) -> String {
    let dot = name.rfind('.');
    let sl = name.rfind(|c| c == '\\' || c == '/');
    match dot {
        Some(d) if sl.map_or(true, |s| d > s) => name[d + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// `IsApp(path)` — executável/instalador/atalho.
pub fn is_app(path: &str) -> bool {
    matches!(
        ext(path).as_str(),
        "exe" | "msi" | "lnk" | "url" | "appref-ms" | "scr" | "com" | "cpl"
    )
}

/// Categoria de ficheiro para o desenho do ícone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Categoria {
    /// zip/rar/7z/tar/gz/bz2/xz/cab/iso — zíper desenhado.
    Zip,
    /// Texto/código — linhas + rótulo da extensão.
    Texto,
    /// Media com glifo (áudio/vídeo/imagem) ou PDF/outro com rótulo.
    Rotulo,
}

/// `categoria(ext)` — a ramificação de `Pixels` para a extensão
/// (já em minúsculas, sem ponto).
pub fn categoria(ext: &str) -> Categoria {
    match ext {
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "cab" | "iso" => Categoria::Zip,
        "txt" | "md" | "log" | "json" | "xml" | "csv" | "ini" | "cfg" | "yaml" | "yml" | "cpp"
        | "c" | "h" | "hpp" | "py" | "js" | "ts" | "html" | "css" | "rtf" | "cmd" | "bat"
        | "ps1" | "sh" | "toml" => Categoria::Texto,
        _ => Categoria::Rotulo,
    }
}

/// Glifo (Segoe Fluent Icons) e cor para a categoria `Rotulo`:
/// `(glifo, (r, g, b))`. Áudio `0xE8D6` rosa, vídeo `0xE714` azul,
/// imagem `0xE91B` azul-claro, PDF vermelho sem glifo, resto cinzento.
pub fn glifo_para_ext(ext: &str) -> (Option<char>, (f32, f32, f32)) {
    match ext {
        "wav" | "mp3" | "flac" | "aac" | "m4a" | "ogg" | "aif" | "aiff" | "wma" | "mid"
        | "midi" | "opus" => (Some('\u{E8D6}'), (0.93, 0.27, 0.45)),
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "m4v" => {
            (Some('\u{E714}'), (0.35, 0.45, 0.95))
        }
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg"
        | "ico" => (Some('\u{E91B}'), (0.25, 0.62, 0.95)),
        "pdf" => (None, (0.86, 0.22, 0.20)),
        _ => (None, (0.45, 0.45, 0.48)),
    }
}

/// Geometria da folha — `Pixels` sem o Direct2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaginaGeom {
    /// Largura da folha (`0.74 * px`).
    pub pw: f32,
    /// Altura da folha (`0.94 * px`).
    pub ph: f32,
    /// Dobra do canto (`0.24 * pw`).
    pub fold: f32,
    /// Raio dos cantos (`max(1, 0.04 * px)`).
    pub r: f32,
    /// Retângulo da folha `(left, top, right, bottom)`.
    pub pg: (f32, f32, f32, f32),
}

/// A geometria da folha para um ícone de `px` pixels.
pub fn pagina_geometria(px: i32) -> PaginaGeom {
    let s = px as f32;
    let pw = 0.74 * s;
    let ph = 0.94 * s;
    let fold = 0.24 * pw;
    let r = 0.04f32.mul_add(s, 0.0).max(1.0);
    PaginaGeom {
        pw,
        ph,
        fold,
        r,
        pg: (s / 2.0 - pw / 2.0, s - ph, s / 2.0 + pw / 2.0, s - 0.5),
    }
}

/// `Pixels(name, px, w, h, bgra)` — desenha o ícone de documento
/// (WIC + Direct2D real, só no alvo Windows). Devolve os pixels BGRA
/// pré-multiplicados (`px * px * 4` bytes) ou `None` quando `px < 8` ou
/// a criação falha.
#[cfg(windows)]
pub fn pixels(name: &str, px: i32) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    };
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_DRAW_TEXT_OPTIONS_CLIP,
        D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
        D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
        D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1CreateFactory, ID2D1Factory,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FACTORY_TYPE_SHARED, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
        IDWriteFactory,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapCacheOnLoad,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

    if px < 8 {
        return None;
    }
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let bmp = wic
            .CreateBitmap(px as u32, px as u32, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
            .ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: windows::Win32::Graphics::Direct2D::D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = f.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
        let br = rt
            .CreateSolidColorBrush(
                &windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 1.0,
                },
                None,
            )
            .ok()?;
        let set = |r: f32, g: f32, b: f32, a: f32| {
            br.SetColor(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r, g, b, a });
        };
        let g = pagina_geometria(px);
        let s = px as f32;
        let (pg_l, pg_t, pg_r, mut pg_b) = g.pg;
        // O C++ faz `pg.bottom -= 0.8f` antes de desenhar as folhas.
        pg_b -= 0.8;
        let page = |dy: f32| -> Option<windows::Win32::Graphics::Direct2D::ID2D1PathGeometry> {
            let geo = f.CreatePathGeometry().ok()?;
            let sink = geo.Open().ok()?;
            let r = g.r;
            sink.BeginFigure(D2D_POINT_2F { x: pg_l, y: pg_t + r + dy }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: pg_l + r, y: pg_t + dy },
                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F { x: pg_r - g.fold, y: pg_t + dy });
            sink.AddLine(D2D_POINT_2F { x: pg_r, y: pg_t + g.fold + dy });
            sink.AddLine(D2D_POINT_2F { x: pg_r, y: pg_b - r + dy });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: pg_r - r, y: pg_b + dy },
                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.AddLine(D2D_POINT_2F { x: pg_l + r, y: pg_b + dy });
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: D2D_POINT_2F { x: pg_l, y: pg_b - r + dy },
                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            Some(geo)
        };
        rt.BeginDraw();
        rt.Clear(Some(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        if let Some(sh) = page(0.8) {
            set(0.0, 0.0, 0.0, 0.22);
            rt.FillGeometry(&sh, &br, None);
        }
        if let Some(body) = page(0.0) {
            set(0.985, 0.985, 0.985, 1.0);
            rt.FillGeometry(&body, &br, None);
            set(0.0, 0.0, 0.0, 0.18);
            rt.DrawGeometry(&body, &br, 0.8, None);
        }
        // Dobra do canto.
        if let Ok(tri) = f.CreatePathGeometry() {
            if let Ok(sk) = tri.Open() {
                let r = g.r;
                sk.BeginFigure(D2D_POINT_2F { x: pg_r - g.fold, y: pg_t }, D2D1_FIGURE_BEGIN_FILLED);
                sk.AddLine(D2D_POINT_2F { x: pg_r - g.fold, y: pg_t + g.fold - r });
                sk.AddArc(&D2D1_ARC_SEGMENT {
                    point: D2D_POINT_2F { x: pg_r - g.fold + r, y: pg_t + g.fold },
                    size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sk.AddLine(D2D_POINT_2F { x: pg_r, y: pg_t + g.fold });
                sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sk.Close();
                set(0.86, 0.86, 0.87, 1.0);
                rt.FillGeometry(&tri, &br, None);
                set(0.0, 0.0, 0.0, 0.18);
                rt.DrawGeometry(&tri, &br, 0.8, None);
            }
        }
        let e = ext(name);
        let mx = (pg_l + pg_r) / 2.0;
        let texto = |t: &str, fam: &str, size: f32, bold: bool, bx: D2D_RECT_F| {
            let Ok(tf) = crate::fonte_cjk::dwrite::format(
                &dw,
                fam,
                None,
                if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                "pt-br",
            ) else {
                return;
            };
            let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let wide: Vec<u16> = t.encode_utf16().collect();
            rt.DrawText(
                &wide,
                &tf,
                &bx,
                &br,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        };
        let ph = g.ph;
        let pw = g.pw;
        match categoria(&e) {
            Categoria::Zip => {
                let zw = 0.16 * pw;
                let zx = mx - zw / 2.0;
                let step = (0.05 * s).max(2.0);
                set(0.55, 0.55, 0.57, 1.0);
                let mut k = 0;
                let mut y = pg_t + step * 0.5;
                while y < pg_t + 0.55 * ph {
                    let left = k % 2 == 0;
                    rt.FillRectangle(
                        &D2D_RECT_F {
                            left: if left { zx } else { mx },
                            top: y,
                            right: if left { mx } else { zx + zw },
                            bottom: y + step * 0.55,
                        },
                        &br,
                    );
                    y += step;
                    k += 1;
                }
                let pull = D2D_RECT_F {
                    left: zx - 0.02 * s,
                    top: pg_t + 0.56 * ph,
                    right: zx + zw + 0.02 * s,
                    bottom: pg_t + 0.72 * ph,
                };
                rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: pull, radiusX: 0.02 * s, radiusY: 0.02 * s },
                    &br,
                );
            }
            Categoria::Texto => {
                set(0.62, 0.62, 0.64, 1.0);
                let lx = pg_l + 0.16 * pw;
                let lw = pw * 0.68;
                let lh = (0.018 * s).max(0.8);
                let gap = 0.065 * s;
                let mut lines = 0;
                let bottom = if e == "md" || e == "json" || e == "csv" {
                    pg_b - 0.30 * ph
                } else {
                    pg_b - 0.12 * ph
                };
                let mut y = pg_t + 0.30 * ph;
                while y < bottom {
                    let w = if lines % 4 == 3 { lw * 0.55 } else { lw };
                    rt.FillRectangle(
                        &D2D_RECT_F { left: lx, top: y, right: lx + w, bottom: y + lh },
                        &br,
                    );
                    y += gap;
                    lines += 1;
                }
                if bottom < pg_b - 0.2 * ph && s >= 28.0 {
                    let lab = e.to_uppercase();
                    set(0.50, 0.50, 0.52, 1.0);
                    texto(
                        &lab,
                        "SF Pro Text",
                        (0.13 * s).max(6.0).round(),
                        true,
                        D2D_RECT_F {
                            left: pg_l,
                            top: pg_b - 0.27 * ph,
                            right: pg_r,
                            bottom: pg_b - 0.06 * ph,
                        },
                    );
                }
            }
            Categoria::Rotulo => {
                let (glyph, gc) = glifo_para_ext(&e);
                if let Some(gl) = glyph {
                    set(gc.0, gc.1, gc.2, 1.0);
                    let mut g = String::new();
                    g.push(gl);
                    texto(
                        &g,
                        "Segoe Fluent Icons",
                        (0.34 * s).round(),
                        false,
                        D2D_RECT_F {
                            left: pg_l,
                            top: pg_t + 0.15 * ph,
                            right: pg_r,
                            bottom: pg_t + 0.65 * ph,
                        },
                    );
                }
                let label: String = e.chars().take(4).collect::<String>().to_uppercase();
                if !label.is_empty() && s >= 28.0 {
                    if glyph.is_some() {
                        set(0.50, 0.50, 0.52, 1.0);
                    } else {
                        set(gc.0, gc.1, gc.2, 1.0);
                    }
                    texto(
                        &label,
                        "SF Pro Text",
                        (0.15 * s).max(6.0).round(),
                        true,
                        if glyph.is_some() {
                            D2D_RECT_F {
                                left: pg_l,
                                top: pg_t + 0.66 * ph,
                                right: pg_r,
                                bottom: pg_t + 0.86 * ph,
                            }
                        } else {
                            D2D_RECT_F {
                                left: pg_l,
                                top: pg_t + 0.45 * ph,
                                right: pg_r,
                                bottom: pg_t + 0.75 * ph,
                            }
                        },
                    );
                }
            }
        }
        let ok = rt.EndDraw(None, None).is_ok();
        if !ok {
            return None;
        }
        let mut bgra = vec![0u8; (px * px * 4) as usize];
        bmp.CopyPixels(std::ptr::null(), (px * 4) as u32, &mut bgra).ok()?;
        Some(bgra)
    }
}

/// `Pixels` fora do Windows: sem WIC/Direct2D.
#[cfg(not(windows))]
pub fn pixels(_name: &str, _px: i32) -> Option<Vec<u8>> {
    unimplemented!("Win32/WIC/Direct2D: docicone::Pixels — src/comum/docicone.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext_casos() {
        assert_eq!(ext("C:\\Docs\\x.PDF"), "pdf");
        assert_eq!(ext("ficheiro.tar.gz"), "gz");
        assert_eq!(ext("sem_extensao"), "");
        assert_eq!(ext("C:\\dir.com\\ficheiro"), "");
        assert_eq!(ext(".bashrc"), "bashrc");
        assert!(is_app("x.exe"));
        assert!(is_app("x.LNK"));
        assert!(is_app("x.msi"));
        assert!(!is_app("x.pdf"));
        assert!(!is_app("x.txt"));
    }

    #[test]
    fn categorias_e_glifos() {
        assert_eq!(categoria("zip"), Categoria::Zip);
        assert_eq!(categoria("iso"), Categoria::Zip);
        assert_eq!(categoria("txt"), Categoria::Texto);
        assert_eq!(categoria("cpp"), Categoria::Texto);
        assert_eq!(categoria("mp3"), Categoria::Rotulo);
        assert_eq!(categoria("xyz"), Categoria::Rotulo);
        let (g, c) = glifo_para_ext("mp3");
        assert_eq!(g, Some('\u{E8D6}'));
        assert!((c.0 - 0.93).abs() < 1e-6);
        let (g, c) = glifo_para_ext("mp4");
        assert_eq!(g, Some('\u{E714}'));
        assert!((c.2 - 0.95).abs() < 1e-6);
        let (g, c) = glifo_para_ext("png");
        assert_eq!(g, Some('\u{E91B}'));
        let (g, c) = glifo_para_ext("pdf");
        assert_eq!(g, None);
        assert!((c.0 - 0.86).abs() < 1e-6);
        let (g, _) = glifo_para_ext("xyz");
        assert_eq!(g, None);
    }

    #[test]
    fn pagina_geometria_valores() {
        let g = pagina_geometria(64);
        assert!((g.pw - 0.74 * 64.0).abs() < 1e-6);
        assert!((g.ph - 0.94 * 64.0).abs() < 1e-6);
        assert!((g.fold - 0.24 * g.pw).abs() < 1e-6);
        assert!((g.r - 0.04 * 64.0).abs() < 1e-6);
        assert!((g.pg.0 - (32.0 - g.pw / 2.0)).abs() < 1e-6);
        assert!((g.pg.3 - (64.0 - 0.5)).abs() < 1e-6);
        // Raio mínimo 1.
        assert_eq!(pagina_geometria(8).r, 1.0);
    }
}
