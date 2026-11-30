//! Símbolos SVG — porte de `src/comum/simbolos.h` (130 linhas).
//!
//! `ParseSvg` lê um SVG mínimo (só `width`/`height` e um caminho
//! `d='...'` com comandos M/L/Q/Z); `LeArquivo` lê do disco;
//! `Preload` carrega todos os `*.svg` de `Dir()` numa thread em
//! segundo plano (mapa `Mutex` + estado atómico 0/1/2). `Load` e
//! `Draw` constroem/desenham a geometria Direct2D real no alvo
//! Windows. Noutros alvos são stubs `unimplemented!`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;

/// Um comando de caminho SVG (`M`/`L`/`Q`/`Z`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Comando {
    /// `M x y` — mover para.
    Move(f32, f32),
    /// `L x y` — linha para.
    Linha(f32, f32),
    /// `Q cx cy x y` — quadrática para.
    Quad(f32, f32, f32, f32),
    /// `Z` — fechar.
    Fechar,
}

/// Um símbolo SVG carregado (`SymData`).
#[derive(Debug, Clone, PartialEq)]
pub struct SymData {
    /// Largura do `viewBox` (ou do atributo `width`).
    pub w: f32,
    /// Altura.
    pub h: f32,
    /// Comandos do caminho (com `y` já invertido).
    pub comandos: Vec<Comando>,
}

/// Directório dos SVG (global, como o C++ `Dir()`).
static DIR: Mutex<String> = Mutex::new(String::new());

/// `Dir()` — directório dos SVG.
pub fn dir() -> String {
    DIR.lock().unwrap().clone()
}

/// `SetDir(d)` — define o directório dos SVG.
pub fn set_dir(d: &str) {
    *DIR.lock().unwrap() = d.to_string();
}

/// Mapa de símbolos pré-carregados (nome → dados).
static MAPA: std::sync::LazyLock<Mutex<HashMap<String, SymData>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// Estado do preload: 0 = por carregar, 1 = a carregar, 2 = pronto.
static ESTADO: AtomicI32 = AtomicI32::new(0);

/// Estado do preload (0/1/2).
pub fn estado_preload() -> i32 {
    ESTADO.load(Ordering::SeqCst)
}

/// Lê um atributo numérico (`width='...'` / `height='...'`) do texto.
fn attr(texto: &str, nome: &str) -> f32 {
    let chave = format!("{}='", nome);
    let Some(i) = texto.find(&chave) else {
        return 0.0;
    };
    let resto = &texto[i + chave.len()..];
    let fim = resto.find('\'').unwrap_or(resto.len());
    let num: String = resto[..fim].chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
    num.parse().unwrap_or(0.0)
}

/// Lê um número (float) do iterador de caracteres, saltando
/// espaços, vírgulas e quebras de linha — `Num()` do C++.
fn num(it: &mut std::iter::Peekable<std::str::Chars>) -> Option<f32> {
    while let Some(&c) = it.peek() {
        if c == ' ' || c == ',' || c == '\n' || c == '\r' || c == '\t' {
            it.next();
        } else {
            break;
        }
    }
    let mut s = String::new();
    while let Some(&c) = it.peek() {
        if c.is_ascii_digit() || c == '.' || c == '-' || c == '+' || c == 'e' || c == 'E' {
            s.push(c);
            it.next();
        } else {
            break;
        }
    }
    if s.is_empty() || s == "-" || s == "+" {
        None
    } else {
        s.parse().ok()
    }
}

/// `ParseSvg(texto)` — extrai `width`/`height` e o caminho `d='…'`.
pub fn parse_svg(texto: &str) -> Option<SymData> {
    let w = attr(texto, "width");
    let h = attr(texto, "height");
    let chave = " d='";
    let i = texto.find(chave)?;
    let resto = &texto[i + chave.len()..];
    let fim = resto.find('\'')?;
    let d = &resto[..fim];
    let mut comandos = Vec::new();
    let mut it = d.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            'M' | 'm' => {
                let (Some(nx), Some(ny)) = (num(&mut it), num(&mut it)) else { break };
                comandos.push(Comando::Move(nx, h - ny));
            }
            'L' | 'l' => {
                let (Some(nx), Some(ny)) = (num(&mut it), num(&mut it)) else { break };
                comandos.push(Comando::Linha(nx, h - ny));
            }
            'Q' | 'q' => {
                let (Some(c1x), Some(c1y), Some(nx), Some(ny)) =
                    (num(&mut it), num(&mut it), num(&mut it), num(&mut it))
                else {
                    break;
                };
                comandos.push(Comando::Quad(c1x, h - c1y, nx, h - ny));
            }
            'Z' | 'z' => {
                comandos.push(Comando::Fechar);
            }
            _ => {}
        }
    }
    if comandos.is_empty() {
        return None;
    }
    Some(SymData { w, h, comandos })
}

/// `LeArquivo(nome)` — lê `<Dir>/<nome>.svg` e faz o parse.
pub fn le_arquivo(nome: &str) -> Option<SymData> {
    let caminho = PathBuf::from(dir()).join(format!("{}.svg", nome));
    let texto = std::fs::read_to_string(&caminho).ok()?;
    parse_svg(&texto)
}

/// `LeArquivo` por caminho completo.
pub fn le_caminho(caminho: &Path) -> Option<SymData> {
    let texto = std::fs::read_to_string(caminho).ok()?;
    parse_svg(&texto)
}

/// `Preload()` — carrega todos os `*.svg` de `Dir()` numa thread
/// (estado 0→1→2). Chamadas repetidas não fazem nada.
pub fn preload() {
    if ESTADO.swap(1, Ordering::SeqCst) != 0 {
        return;
    }
    let dir = dir();
    std::thread::spawn(move || {
        let mut mapa = HashMap::new();
        if let Ok(it) = std::fs::read_dir(&dir) {
            for e in it.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "svg") {
                    if let Some(nome) = p.file_stem().and_then(|s| s.to_str()) {
                        if let Some(d) = le_caminho(&p) {
                            mapa.insert(nome.to_string(), d);
                        }
                    }
                }
            }
        }
        *MAPA.lock().unwrap() = mapa;
        ESTADO.store(2, Ordering::SeqCst);
    });
}

/// Símbolo pré-carregado (depois de `preload()` terminar).
pub fn pre_carregado(nome: &str) -> Option<SymData> {
    MAPA.lock().unwrap().get(nome).cloned()
}

// ---------------------------------------------------------------------------
// Direct2D (só no alvo Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1RenderTarget, ID2D1SolidColorBrush};
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1Factory;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1RenderTarget;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ID2D1SolidColorBrush;

/// Cache de geometrias (ponteiro da fábrica + nome → geometria).
#[cfg(windows)]
static GEOMETRIAS: std::sync::LazyLock<
    Mutex<HashMap<(usize, String), windows::Win32::Graphics::Direct2D::ID2D1Geometry>>,
> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// `Load(factory, nome)` — geometria Direct2D do símbolo (em cache).
#[cfg(windows)]
pub fn load(
    factory: &ID2D1Factory,
    nome: &str,
) -> Option<windows::Win32::Graphics::Direct2D::ID2D1Geometry> {
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F,
    };
    use windows::Win32::Graphics::Direct2D::D2D1_QUADRATIC_BEZIER_SEGMENT;
    use windows::core::Interface;
    let chave = (factory as *const ID2D1Factory as usize, nome.to_string());
    if let Some(g) = GEOMETRIAS.lock().unwrap().get(&chave) {
        return Some(g.clone());
    }
    let dados = pre_carregado(nome).or_else(|| le_arquivo(nome))?;
    let geo = unsafe { factory.CreatePathGeometry().ok()? };
    let sink = unsafe { geo.Open().ok()? };
    unsafe {
        sink.SetFillMode(windows::Win32::Graphics::Direct2D::Common::D2D1_FILL_MODE_WINDING);
        for c in &dados.comandos {
            match *c {
                Comando::Move(x, y) => {
                    sink.BeginFigure(D2D_POINT_2F { x, y }, D2D1_FIGURE_BEGIN_FILLED);
                }
                Comando::Linha(x, y) => {
                    sink.AddLine(D2D_POINT_2F { x, y });
                }
                Comando::Quad(cx, cy, x, y) => {
                    sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: cx, y: cy },
                        point2: D2D_POINT_2F { x, y },
                    });
                }
                Comando::Fechar => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            }
        }
        let _ = sink.Close();
    }
    let g: windows::Win32::Graphics::Direct2D::ID2D1Geometry = geo.cast().ok()?;
    GEOMETRIAS.lock().unwrap().insert(chave, g.clone());
    Some(g)
}

/// `Load` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn load(_factory: &ID2D1Factory, _nome: &str) -> Option<()> {
    unimplemented!("Win32/Direct2D: simbolos::Load — src/comum/simbolos.h");
}

/// `Draw(rt, nome, x, y, w, h, brush)` — desenha o símbolo centrado
/// na caixa `(x, y, w, h)`. Devolve `false` quando o símbolo não
/// existe.
#[cfg(windows)]
pub fn draw(
    rt: &ID2D1RenderTarget,
    nome: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    brush: &ID2D1SolidColorBrush,
) -> bool {
    use windows::Foundation::Numerics::Matrix3x2;
    let Ok(fac) = (unsafe { rt.GetFactory() }) else {
        return false;
    };
    let Some(geo) = load(&fac, nome) else {
        return false;
    };
    let Ok(bounds) = (unsafe { geo.GetBounds(None) }) else {
        return false;
    };
    let gw = bounds.right - bounds.left;
    let gh = bounds.bottom - bounds.top;
    if gw <= 0.0 || gh <= 0.0 {
        return false;
    }
    let k = (w / gw).min(h / gh);
    let tx = x + (w - gw * k) / 2.0 - bounds.left * k;
    let ty = y + (h - gh * k) / 2.0 - bounds.top * k;
    unsafe {
        let mut velha = Matrix3x2::default();
        rt.GetTransform(&mut velha);
        let escala = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 };
        let nova = Matrix3x2::translation(tx, ty) * escala * velha;
        rt.SetTransform(&nova);
        rt.FillGeometry(&geo, brush, None);
        rt.DrawGeometry(&geo, brush, 1.0, None);
        rt.SetTransform(&velha);
    }
    true
}

/// `Draw` fora do Windows: sem Direct2D.
#[cfg(not(windows))]
pub fn draw(
    _rt: &ID2D1RenderTarget,
    _nome: &str,
    _x: f32,
    _y: f32,
    _w: f32,
    _h: f32,
    _brush: &ID2D1SolidColorBrush,
) -> bool {
    unimplemented!("Win32/Direct2D: simbolos::Draw — src/comum/simbolos.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basico() {
        let svg = "<svg width='24' height='24' viewBox='0 0 24 24'><path d='M2 22 L22 22 L22 2 Z'/></svg>";
        let d = parse_svg(svg).unwrap();
        assert_eq!((d.w, d.h), (24.0, 24.0));
        assert_eq!(
            d.comandos,
            vec![
                Comando::Move(2.0, 2.0),
                Comando::Linha(22.0, 2.0),
                Comando::Linha(22.0, 22.0),
                Comando::Fechar,
            ]
        );
    }

    #[test]
    fn parse_quad() {
        let svg = "<svg width='10' height='10'><path d='M0 10 Q5 0 10 10'/></svg>";
        let d = parse_svg(svg).unwrap();
        assert_eq!(
            d.comandos,
            vec![Comando::Move(0.0, 0.0), Comando::Quad(5.0, 10.0, 10.0, 0.0)]
        );
    }

    #[test]
    fn parse_sem_caminho() {
        assert!(parse_svg("<svg width='10' height='10'></svg>").is_none());
        assert!(parse_svg("lixo").is_none());
    }

    #[test]
    fn le_arquivo_e_preload() {
        let dir = std::env::temp_dir().join("c-theme-simbolos-teste");
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(
            dir.join("estrela.svg"),
            "<svg width='20' height='20'><path d='M10 0 L12 8 L20 10 L12 12 L10 20 L8 12 L0 10 L8 8 Z'/></svg>",
        )
        .unwrap();
        set_dir(dir.to_str().unwrap());
        let d = le_arquivo("estrela").unwrap();
        assert_eq!((d.w, d.h), (20.0, 20.0));
        assert_eq!(d.comandos.len(), 9);
        assert!(le_arquivo("ausente").is_none());
        // Preload numa thread; espera até ficar pronto (2).
        ESTADO.store(0, Ordering::SeqCst);
        preload();
        for _ in 0..100 {
            if estado_preload() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(estado_preload(), 2);
        let p = pre_carregado("estrela").unwrap();
        assert_eq!(p.comandos.len(), 9);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
