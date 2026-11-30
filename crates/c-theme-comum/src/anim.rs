//! Animações de painel — porte de `src/shell/anim.cpp` (+ declarações em
//! `src/shell/shell.h`, namespace `anim`).
//!
//! Diferenças face ao original:
//! - `Now()`/`Tick()` usavam `QueryPerformanceCounter` /
//!   `QueryInterruptTimePrecise` (Win32). Aqui estão abstraídas atrás do
//!   trait [`Clock`]: [`SystemClock`] usa `std::time::Instant` (portátil) e
//!   [`WindowsClock`] usa as APIs Win32 reais (crate `windows`) no alvo
//!   Windows, com stub `unimplemented!` nos outros alvos.
//! - `PanelIn`/`PanelOut` recebiam o estado do vidro líquido implicitamente
//!   via `liquid::On()` (global do shell). Aqui recebem `liquid_on: bool`
//!   como parâmetro — a dependência original fica explícita.
//! - `reduceMotion` era um `bool` global; aqui é um `AtomicBool` com
//!   acessores [`reduce_motion`] / [`set_reduce_motion`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

/// Duração da animação de saída do painel (ms) — `anim::PANEL_OUT_MS`.
pub const PANEL_OUT_MS: f64 = 150.0;

/// Relógio monotónico em milissegundos, abstração de `QueryPerformanceCounter`.
pub trait Clock {
    /// Equivalente a `anim::Now()`: ms desde uma origem arbitrária, monotónico.
    fn now_ms(&self) -> f64;
    /// Equivalente a `anim::Tick()`: ms alinhados a `GetTickCount()`.
    fn tick_ms(&self) -> f64;
}

fn epoch() -> &'static Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now)
}

/// Relógio portátil baseado em `std::time::Instant`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> f64 {
        epoch().elapsed().as_secs_f64() * 1000.0
    }
    fn tick_ms(&self) -> f64 {
        // Sem Win32 não há `GetTickCount()` para alinhar; `Tick()` e `Now()`
        // partilham a mesma origem monotónica.
        self.now_ms()
    }
}

/// Relógio Win32: `QueryPerformanceCounter` / `QueryInterruptTimePrecise`
/// (implementação real no alvo Windows; stub nos outros alvos).
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsClock;

#[cfg(windows)]
impl Clock for WindowsClock {
    fn now_ms(&self) -> f64 {
        win32_clock::now_ms()
    }
    fn tick_ms(&self) -> f64 {
        win32_clock::tick_ms()
    }
}

#[cfg(not(windows))]
impl Clock for WindowsClock {
    fn now_ms(&self) -> f64 {
        unimplemented!("Win32: QueryPerformanceCounter")
    }
    fn tick_ms(&self) -> f64 {
        unimplemented!("Win32: QueryInterruptTimePrecise")
    }
}

/// Implementação Win32 de `Now()`/`Tick()` — porte direto de `anim.cpp`.
/// `QueryInterruptTimePrecise` é obtida via `GetProcAddress` em
/// `kernelbase.dll` (como no C++, para correr em Windows antigos sem ela),
/// com fallback para `GetTickCount()`.
#[cfg(windows)]
mod win32_clock {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::FARPROC;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::core::{s, w};

    /// `anim::Now()`: `QueryPerformanceCounter` / `QueryPerformanceFrequency`.
    pub fn now_ms() -> f64 {
        static FREQ: OnceLock<i64> = OnceLock::new();
        let freq = *FREQ.get_or_init(|| unsafe {
            // windows 0.58: QueryPerformanceFrequency/Counter tomam *mut i64
            // diretamente — não há LARGE_INTEGER no crate.
            let mut f: i64 = 0;
            let _ = QueryPerformanceFrequency(&mut f);
            f
        });
        unsafe {
            let mut c: i64 = 0;
            let _ = QueryPerformanceCounter(&mut c);
            c as f64 * 1000.0 / freq as f64
        }
    }

    /// Tipo de `QueryInterruptTimePrecise`: `void (WINAPI*)(PULONGLONG)`.
    type QitpFn = unsafe extern "system" fn(*mut u64);

    fn qitp() -> Option<QitpFn> {
        static FN: OnceLock<Option<QitpFn>> = OnceLock::new();
        *FN.get_or_init(|| unsafe {
            let h = GetModuleHandleW(w!("kernelbase.dll")).ok()?;
            // GetProcAddress devolve FARPROC, que em windows 0.58 já é
            // `Option<unsafe extern "system" fn() -> isize>` — não é preciso
            // `?` nem desembrulhar; transmuta-se a Option inteira (mesmo
            // tamanho/layout que `Option<QitpFn>`).
            let p = GetProcAddress(h, s!("QueryInterruptTimePrecise"));
            std::mem::transmute::<FARPROC, Option<QitpFn>>(p)
        })
    }

    /// `anim::Tick()`: `QueryInterruptTimePrecise` alinhado a `GetTickCount()`.
    pub fn tick_ms() -> f64 {
        match qitp() {
            Some(f) => unsafe {
                let mut t: u64 = 0;
                f(&mut t);
                let agora = t as f64 / 10000.0;
                static OFFSET: OnceLock<f64> = OnceLock::new();
                let offset = *OFFSET.get_or_init(|| agora - GetTickCount() as f64);
                agora - offset
            },
            None => unsafe { GetTickCount() as f64 },
        }
    }
}

/// Curva de Bézier cúbica (eixo x parametrizado por `t`).
/// Newton (6 iterações) com fallback de bisseção (30 iterações), exatamente
/// como no C++.
pub fn bezier(t: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let bx = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * x1 + 3.0 * v * u * u * x2 + u * u * u
    };
    let by = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * y1 + 3.0 * v * u * u * y2 + u * u * u
    };
    let dx = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * x1 + 6.0 * v * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let mut u = t;
    for _ in 0..6 {
        let e = bx(u) - t;
        let d = dx(u);
        if e.abs() < 1e-4 {
            break;
        }
        if d.abs() < 1e-6 {
            break;
        }
        u -= e / d;
    }
    if u < 0.0 || u > 1.0 || (bx(u) - t).abs() > 1e-3 {
        let mut lo = 0.0f32;
        let mut hi = 1.0f32;
        u = t;
        for _ in 0..30 {
            let x = bx(u);
            if (x - t).abs() < 1e-5 {
                break;
            }
            if x < t {
                lo = u;
            } else {
                hi = u;
            }
            u = (lo + hi) / 2.0;
        }
    }
    by(u)
}

/// `anim::Ease` — cubic-bezier(0.25, 0.1, 0.25, 1.0).
pub fn ease(t: f32) -> f32 {
    bezier(t, 0.25, 0.1, 0.25, 1.0)
}

/// `anim::EaseInOut` — cubic-bezier(0.42, 0, 0.58, 1).
pub fn ease_in_out(t: f32) -> f32 {
    bezier(t, 0.42, 0.0, 0.58, 1.0)
}

/// `anim::EaseOut` — cubic-bezier(0, 0, 0.58, 1).
pub fn ease_out(t: f32) -> f32 {
    bezier(t, 0.0, 0.0, 0.58, 1.0)
}

/// `anim::Spring` — mola amortecida; `response` e `damping` com os defaults
/// do C++ (0.55 / 0.825).
pub fn spring(t_sec: f32, response: f32, damping: f32) -> f32 {
    if t_sec <= 0.0 {
        return 0.0;
    }
    let w = 2.0 * std::f32::consts::PI / response;
    if damping >= 1.0 {
        return 1.0 - (1.0 + w * t_sec) * (-w * t_sec).exp();
    }
    let wd = w * (1.0 - damping * damping).sqrt();
    1.0 - (-damping * w * t_sec).exp()
        * ((wd * t_sec).cos() + damping * w / wd * (wd * t_sec).sin())
}

/// OutExpo interno do C++ (`static float OutExpo`).
fn out_expo(t: f32) -> f32 {
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2.0f32.powf(-10.0 * t)
    }
}

static REDUCE_MOTION: AtomicBool = AtomicBool::new(false);

/// Lê a flag global `anim::reduceMotion`.
pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(Ordering::Relaxed)
}

/// Escreve a flag global `anim::reduceMotion`.
pub fn set_reduce_motion(v: bool) {
    REDUCE_MOTION.store(v, Ordering::Relaxed);
}

/// Estado instantâneo de um painel animado — `anim::Panel`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Panel {
    pub fade: f32,
    pub scale: f32,
    pub done: bool,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            fade: 1.0,
            scale: 1.0,
            done: true,
        }
    }
}

/// `anim::PanelIn(msSinceOpen)`. `liquid_on` substitui a chamada a
/// `liquid::On()` do original.
pub fn panel_in(ms: f64, liquid_on: bool) -> Panel {
    let t = (ms / 1000.0) as f32;
    let mut p = Panel::default();
    if reduce_motion() {
        return p;
    }
    if liquid_on {
        p.fade = ease_out((t / 0.08).min(1.0));
        p.scale = 0.98 + 0.02 * out_expo((t / 0.30).min(1.0));
        p.done = ms >= 300.0;
        return p;
    }
    p.fade = ease((t / 0.18).min(1.0));
    p.scale = 0.96 + 0.04 * spring(t, 0.30, 0.78);
    p.done = ms >= 520.0;
    p
}

/// `anim::PanelOut(msSinceClose)`. `liquid_on` substitui `liquid::On()`.
pub fn panel_out(ms: f64, liquid_on: bool) -> Panel {
    if reduce_motion() {
        let mut p = Panel::default();
        let u = ((ms / 120.0) as f32).min(1.0);
        p.fade = 1.0 - u;
        p.done = ms >= 120.0;
        return p;
    }
    if liquid_on {
        let mut p = Panel::default();
        let u = ((ms / 100.0) as f32).min(1.0);
        p.fade = 1.0 - out_expo(u);
        p.scale = 0.98 + 0.02 * (1.0 - u);
        p.done = ms >= 100.0;
        return p;
    }
    let t = 1.0 - ((ms / PANEL_OUT_MS) as f32).min(1.0);
    let mut p = Panel::default();
    p.fade = t * t;
    p.scale = 0.96 + 0.04 * p.fade;
    p.done = ms >= PANEL_OUT_MS;
    p
}

/// `anim::CCIn(msSinceOpen)` (Control Center).
pub fn cc_in(ms: f64) -> Panel {
    let t = (ms / 1000.0) as f32;
    let mut p = Panel::default();
    p.fade = ease_out((t / 0.25).min(1.0));
    p.scale = if reduce_motion() {
        1.0
    } else {
        0.95 + 0.05 * bezier((t / 0.10).min(1.0), 0.2, 0.9, 0.3, 1.0)
    };
    p.done = ms >= 260.0;
    p
}

/// `anim::CCOut(msSinceClose)` (Control Center).
pub fn cc_out(ms: f64) -> Panel {
    let mut p = Panel::default();
    let d = if reduce_motion() { 270.0 } else { 220.0 };
    let u = ((ms / d) as f32).min(1.0);
    p.fade = 1.0 - u;
    p.scale = if reduce_motion() {
        1.0
    } else {
        1.0 - 0.12 * ease_in_out(u)
    };
    p.done = ms >= d;
    p
}

/// `anim::SpringDuration` — primeiro `t` (passo 0.01, até 4 s) em que a mola
/// fica a menos de 0.001 de 1 durante os 0.3 s seguintes; 4 s se nunca assentar.
pub fn spring_duration(response: f32, damping: f32) -> f32 {
    let mut t = 0.05f32;
    while t < 4.0 {
        let mut settled = true;
        let mut u = t;
        while u < t + 0.3 {
            if (1.0 - spring(u, response, damping)).abs() > 0.001 {
                settled = false;
                break;
            }
            u += 0.02;
        }
        if settled {
            return t;
        }
        t += 0.01;
    }
    4.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // `reduceMotion` é global ao processo; os testes que lhe mexem têm de
    // correr em série (os testes Rust correm em paralelo por omissão).
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn bezier_extremos() {
        assert_eq!(bezier(0.0, 0.25, 0.1, 0.25, 1.0), 0.0);
        assert_eq!(bezier(1.0, 0.25, 0.1, 0.25, 1.0), 1.0);
        assert_eq!(bezier(-0.5, 0.25, 0.1, 0.25, 1.0), 0.0);
        assert_eq!(bezier(1.5, 0.25, 0.1, 0.25, 1.0), 1.0);
    }

    #[test]
    fn ease_meio() {
        // cubic-bezier(0.25, 0.1, 0.25, 1) em t=0.5 ≈ 0.802 (valor conhecido).
        let v = ease(0.5);
        assert!((v - 0.802).abs() < 0.01, "ease(0.5) = {v}");
        assert!(ease(0.0) == 0.0 && ease(1.0) == 1.0);
        assert!(ease_in_out(0.5) > 0.49 && ease_in_out(0.5) < 0.51);
        assert!(ease_out(0.5) > 0.6 && ease_out(0.5) < 0.7);
    }

    #[test]
    fn spring_basico() {
        assert_eq!(spring(0.0, 0.55, 0.825), 0.0);
        assert_eq!(spring(-1.0, 0.55, 0.825), 0.0);
        // Mola subamortecida tende para 1.
        let v = spring(10.0, 0.55, 0.825);
        assert!((v - 1.0).abs() < 0.01, "spring(10s) = {v}");
        // Regime criticamente amortecido / sobreamortecido também tende para 1.
        let v2 = spring(10.0, 0.55, 1.0);
        assert!((v2 - 1.0).abs() < 0.01, "spring critico = {v2}");
    }

    #[test]
    fn panel_in_inicio() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_reduce_motion(false);
        let p = panel_in(0.0, false);
        assert_eq!(p.fade, 0.0);
        assert!(!p.done);
        let p_liq = panel_in(0.0, true);
        assert_eq!(p_liq.fade, 0.0);
        let p_fim = panel_in(600.0, false);
        assert!(p_fim.done);
        assert!((p_fim.fade - 1.0).abs() < 1e-6);
    }

    #[test]
    fn panel_out_fim() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_reduce_motion(false);
        let p = panel_out(PANEL_OUT_MS, false);
        assert!(p.done);
        assert_eq!(p.fade, 0.0);
        let p_liq = panel_out(100.0, true);
        assert!(p_liq.done);
        // reduceMotion: saída linear de 120 ms.
        set_reduce_motion(true);
        let p_rm = panel_out(120.0, false);
        assert!(p_rm.done && p_rm.fade == 0.0);
        let p_rm_meio = panel_out(60.0, false);
        assert!((p_rm_meio.fade - 0.5).abs() < 1e-6);
        set_reduce_motion(false);
    }

    #[test]
    fn cc_in_out() {
        let _guard = TEST_LOCK.lock().unwrap();
        set_reduce_motion(false);
        assert!(!cc_in(0.0).done);
        assert!(cc_in(300.0).done);
        assert!(cc_out(220.0).done);
        assert_eq!(cc_out(220.0).fade, 0.0);
    }

    #[test]
    fn spring_duration_finito() {
        let d = spring_duration(0.55, 0.825);
        assert!(d > 0.0 && d <= 4.0, "SpringDuration = {d}");
        let d2 = spring_duration(0.30, 0.78);
        assert!(d2 > 0.0 && d2 <= 4.0);
    }

    #[test]
    fn system_clock_avanca() {
        let c = SystemClock;
        let a = c.now_ms();
        let b = c.tick_ms();
        assert!(a >= 0.0 && b >= 0.0);
    }
}
