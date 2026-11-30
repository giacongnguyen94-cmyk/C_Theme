//! Port of `src/shell/backdrop.cpp` (`backdrop` namespace in `shell.h`)
//! and `src/shell/vidro_wuc.h` (`vidro_wuc` module).
//!
//! Settings and style state are ported for real, as are the pure
//! functions (`AdjustAlpha` / `AdjustTint`) and the per-window style
//! records (`Set` / `Fade` / `SetPieces`, `AfterCommit` via
//! `PostMessageW`, `CaptureVisible` via `DwmFlush`). The WinRT
//! Composition layer is real too: `Attach` creates a
//! `DispatcherQueueController` for the calling thread, a `Compositor`,
//! and a `DesktopWindowTarget` per window with a root `ContainerVisual`
//! holding a host-backdrop `SpriteVisual` (the blur) and a tint
//! `SpriteVisual` (the colour), clipped by a rounded-rectangle
//! geometry — exactly the C++ `Attach` shape. `Frost` returns a
//! host-backdrop brush (see the note on `frost()`), `Set`/`Fade`
//! drive the real visuals, `SetPieces` builds real frost-piece
//! visuals, and `ContentBegin`/`ContentEnd` draw into a real
//! `CompositionDrawingSurface` via `ICompositionDrawingSurfaceInterop`.
//!
//! Honest gap: the C++ frost is a `CompositionEffectFactory` brush
//! built from a GaussianBlur + Saturation effect graph
//! (`MakeFrost`, recipes 0–2 in `backdrop.cpp`). That graph needs
//! custom `IGraphicsEffect` objects (the C++ defines its own
//! `BlurFx`/`SatFx` COM classes); the `windows` 0.58 crate ships no
//! built-in blur/saturation effects, so there is no effect factory
//! here — the frost brush is the plain host-backdrop brush, which is
//! exactly the C++ fallback when every recipe fails, and DWM still
//! blurs the backdrop behind the window for real.

use crate::log_line;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::core::Interface;
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionBrush, CompositionColorBrush, CompositionDrawingSurface,
    CompositionGraphicsDevice, CompositionRoundedRectangleGeometry, CompositionSurfaceBrush,
    Compositor, ContainerVisual, SpriteVisual,
};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::{BOOL, HWND, POINT};
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1Device, ID2D1DeviceContext};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
};
use windows::Win32::System::WinRT::Composition::{
    ICompositorDesktopInterop, ICompositorInterop, ICompositionDrawingSurfaceInterop,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// `backdrop::Style` — the liquid-glass style read from `ajustes.txt`.
#[derive(Clone, Debug)]
pub struct Style {
    pub liquid: bool,
    pub golden: bool,
    pub leopard: bool,
    pub tinted: bool,
    pub refraction: f32,
    pub reduce: bool,
    pub tint_k: f32,
    pub real: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { liquid: false, golden: false, leopard: false, tinted: false, refraction: 0.6, reduce: false, tint_k: 0.5, real: false }
    }
}

impl Style {
    /// `backdrop::Style::Reload()` — re-read the style from `ajustes.txt`.
    pub fn reload(&mut self) {
        let liquid = crate::shell::setting("liquid_glass", "1");
        let golden = crate::shell::setting("golden_gate", "0");
        let leopard = crate::shell::setting("leopard", "0");
        let tinted = crate::shell::setting("tingir_janelas", "0");
        let reduce = crate::shell::setting("reduzir_transparencia", "0");
        self.liquid = liquid != "0";
        self.golden = golden == "1";
        self.leopard = leopard == "1";
        self.tinted = tinted == "1";
        self.reduce = reduce == "1";
        if let Ok(r) = crate::shell::setting("refracao", "0.6").parse::<f32>() {
            self.refraction = r.clamp(0.0, 1.0);
        }
        // `backdrop::Reload()` (C++): `tintK` comes from `vidro_tinta`
        // (default 0.5) and drives `AdjustAlpha`.
        if let Ok(k) = crate::shell::setting("vidro_tinta", "0.5").parse::<f32>() {
            self.tint_k = k.clamp(0.0, 1.0);
        }
        // `backdrop::Reload()`: `real` needs the live-capture real-glass
        // layer (`rg`), which is still not ported — the WinRT compositor
        // itself is real (see `attach`), but `Real()` stays `false`.
        self.real = false;
    }
}

/// A single frost piece (window region) attached to the compositor.
#[derive(Clone, Debug)]
pub struct Piece {
    pub r: D2D_RECT_F,
    pub radius: f32,
    pub goo: bool,
    pub cap: D2D_RECT_F,
    pub cap_r: f32,
    pub circ: Vec<D2D1_ELLIPSE>,
    pub broken: u32,
}

impl Default for Piece {
    fn default() -> Self {
        Self {
            r: D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            radius: 0.0,
            goo: false,
            cap: D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            cap_r: 0.0,
            circ: Vec::new(),
            broken: 0,
        }
    }
}

static CURRENT: OnceLock<Mutex<Style>> = OnceLock::new();

fn current_lock() -> &'static Mutex<Style> {
    CURRENT.get_or_init(|| Mutex::new(Style::default()))
}

/// `backdrop::Current()` — the current style.
pub fn current() -> Style {
    current_lock().lock().unwrap().clone()
}

/// `backdrop::Reload()` — re-read the style from disk.
pub fn reload() {
    current_lock().lock().unwrap().reload();
}

/// `backdrop::Liquid()` — whether liquid glass is enabled.
pub fn liquid() -> bool {
    current_lock().lock().unwrap().liquid
}

// ---------------------------------------------------------------------------
// WinRT compositor (shared, created on first use)
// ---------------------------------------------------------------------------

static COMP: OnceLock<Mutex<Option<Compositor>>> = OnceLock::new();
static DQ: OnceLock<Mutex<Option<DispatcherQueueController>>> = OnceLock::new();
static CONTENT_GFX: OnceLock<Mutex<Option<CompositionGraphicsDevice>>> = OnceLock::new();

fn comp_lock() -> &'static Mutex<Option<Compositor>> {
    COMP.get_or_init(|| Mutex::new(None))
}

fn dq_lock() -> &'static Mutex<Option<DispatcherQueueController>> {
    DQ.get_or_init(|| Mutex::new(None))
}

/// The shared WinRT compositor, created on first use: a
/// `DispatcherQueueController` for the calling thread (like the C++,
/// `DQTYPE_THREAD_CURRENT`) and then a `Compositor`. The controller is
/// kept alive in `DQ` — dropping it would tear the queue down.
fn compositor_global() -> Option<Compositor> {
    let mut slot = comp_lock().lock().unwrap();
    if let Some(c) = slot.as_ref() {
        return Some(c.clone());
    }
    let opts = DispatcherQueueOptions {
        dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
        threadType: DQTYPE_THREAD_CURRENT,
        apartmentType: DQTAT_COM_NONE,
    };
    let dq = unsafe { CreateDispatcherQueueController(opts).ok()? };
    let comp = Compositor::new().ok()?;
    *dq_lock().lock().unwrap() = Some(dq);
    *slot = Some(comp.clone());
    Some(comp)
}

/// `backdrop::Compositor()` — the WinRT compositor (`g_comp` in the
/// C++; `None` until the first successful `Attach`).
pub fn compositor() -> Option<Compositor> {
    compositor_global()
}

fn d2d_to_color(c: D2D1_COLOR_F) -> Color {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color { A: b(c.a), R: b(c.r), G: b(c.g), B: b(c.b) }
}

/// `backdrop::Frost()` — the shared frost effect.
///
/// The C++ builds a GaussianBlur + Saturation effect-factory brush;
/// that effect graph needs custom `IGraphicsEffect` objects the
/// `windows` crate does not ship (see the module docs), so this
/// returns the plain host-backdrop brush — the C++ fallback when
/// every frost recipe fails, and a real DWM-blurred backdrop brush.
pub fn frost() -> Option<CompositionBrush> {
    let comp = compositor_global()?;
    comp.CreateHostBackdropBrush().ok()?.cast().ok()
}

/// `backdrop::FrostFor(compositor)` — a frost effect for a compositor
/// (same host-backdrop brush as `frost`, on the given compositor).
pub fn frost_for(comp: &Compositor) -> Option<CompositionBrush> {
    comp.CreateHostBackdropBrush().ok()?.cast().ok()
}

// ---------------------------------------------------------------------------
// Per-window entries
// ---------------------------------------------------------------------------

/// Per-window backdrop state: the recorded style (as before) plus the
/// real WinRT visuals once `attach` has run for the window.
struct Entry {
    w: f32,
    h: f32,
    radius: f32,
    tint: D2D1_COLOR_F,
    has_set: bool,
    opacity: f32,
    scale: f32,
    cx: f32,
    cy: f32,
    pieces: Vec<Piece>,
    target: Option<DesktopWindowTarget>,
    root: Option<ContainerVisual>,
    blur: Option<SpriteVisual>,
    tint_vis: Option<SpriteVisual>,
    tint_brush: Option<CompositionColorBrush>,
    geo: Option<CompositionRoundedRectangleGeometry>,
    #[allow(dead_code)]
    host_brush: Option<CompositionBackdropBrush>,
    content: Option<SpriteVisual>,
    content_surf: Option<CompositionDrawingSurface>,
    content_brush: Option<CompositionSurfaceBrush>,
    content_w: i32,
    content_h: i32,
    pecas: Vec<SpriteVisual>,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            w: 0.0,
            h: 0.0,
            radius: 0.0,
            tint: D2D1_COLOR_F::default(),
            has_set: false,
            opacity: 1.0,
            scale: 1.0,
            cx: 0.0,
            cy: 0.0,
            pieces: Vec::new(),
            target: None,
            root: None,
            blur: None,
            tint_vis: None,
            tint_brush: None,
            geo: None,
            host_brush: None,
            content: None,
            content_surf: None,
            content_brush: None,
            content_w: 0,
            content_h: 0,
            pecas: Vec::new(),
        }
    }
}

static ENTRIES: OnceLock<Mutex<HashMap<isize, Entry>>> = OnceLock::new();

fn entries() -> &'static Mutex<HashMap<isize, Entry>> {
    ENTRIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Apply the recorded geometry/tint/fade of `e` to its real visuals.
fn apply_entry_visuals(e: &Entry) {
    if let (Some(geo), Some(tint_brush)) = (&e.geo, &e.tint_brush) {
        let _ = geo.SetSize(Vector2 { X: e.w.max(0.0), Y: e.h.max(0.0) });
        let _ = geo.SetCornerRadius(Vector2 { X: e.radius, Y: e.radius });
        let _ = tint_brush.SetColor(d2d_to_color(e.tint));
    }
    if let Some(root) = &e.root {
        let _ = root.SetOpacity(e.opacity.clamp(0.0, 1.0));
        let _ = root.SetScale(Vector3 { X: e.scale, Y: e.scale, Z: 1.0 });
        let _ = root.SetCenterPoint(Vector3 { X: e.cx, Y: e.cy, Z: 0.0 });
    }
}

/// `backdrop::Attach(h)` — attach WinRT composition to `h`.
///
/// Mirrors the C++ `Attach`: creates the shared compositor on first
/// use, sets `DWMWA_USE_HOSTBACKDROPBRUSH`, creates a
/// `DesktopWindowTarget` with a root container visual holding a
/// host-backdrop visual and a tint visual, clipped by a rounded
/// rectangle. Returns `true` on success.
pub fn attach(h: HWND) -> bool {
    let Some(comp) = compositor_global() else {
        log_line("backdrop: sem Compositor WinRT");
        return false;
    };
    unsafe {
        let on = BOOL(1);
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            &on as *const BOOL as *const core::ffi::c_void,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
    let Ok(interop) = comp.cast::<ICompositorDesktopInterop>() else {
        return false;
    };
    let Ok(target) = (unsafe { interop.CreateDesktopWindowTarget(h, false) }) else {
        log_line("backdrop: CreateDesktopWindowTarget falhou");
        return false;
    };
    let Ok(root) = comp.CreateContainerVisual() else { return false };
    let _ = root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 });
    let Ok(blur) = comp.CreateSpriteVisual() else { return false };
    let _ = blur.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 });
    let Ok(host) = comp.CreateHostBackdropBrush() else { return false };
    let _ = blur.SetBrush(&host);
    let Ok(tint_vis) = comp.CreateSpriteVisual() else { return false };
    let _ = tint_vis.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 });
    let Ok(tint_brush) = comp.CreateColorBrush() else { return false };
    let _ = tint_vis.SetBrush(&tint_brush);
    let Ok(geo) = comp.CreateRoundedRectangleGeometry() else { return false };
    let Ok(clip) = comp.CreateGeometricClipWithGeometry(&geo) else { return false };
    let _ = root.SetClip(&clip);
    let Ok(kids) = root.Children() else { return false };
    let _ = kids.InsertAtTop(&blur);
    let _ = kids.InsertAtTop(&tint_vis);
    if target.SetRoot(&root).is_err() {
        return false;
    }
    // Merge with any style recorded by `set`/`fade` before the attach.
    let mut entries = entries().lock().unwrap();
    let mut e = entries.remove(&(h.0 as isize)).unwrap_or_default();
    e.target = Some(target);
    e.root = Some(root);
    e.blur = Some(blur);
    e.tint_vis = Some(tint_vis);
    e.tint_brush = Some(tint_brush);
    e.geo = Some(geo);
    e.host_brush = Some(host);
    apply_entry_visuals(&e);
    entries.insert(h.0 as isize, e);
    true
}

/// `backdrop::Detach(h)` — detach composition from `h` (dropping the
/// target/visuals releases the composition, like the C++ nulling the
/// target).
pub fn detach(h: HWND) {
    entries().lock().unwrap().remove(&(h.0 as isize));
}

/// `backdrop::Restart()` — restart composition after a theme change.
///
/// The C++ resets the live-capture flags, calls `Reload()`, and
/// rebuilds the frost brushes; here the style is reloaded and every
/// attached blur visual gets a fresh host-backdrop brush.
pub fn restart() {
    reload();
    if let Some(comp) = compositor_global() {
        let entries = entries().lock().unwrap();
        for e in entries.values() {
            if let (Some(blur), Ok(host)) = (&e.blur, comp.CreateHostBackdropBrush()) {
                let _ = blur.SetBrush(&host);
            }
        }
    }
    log_line("backdrop: reiniciado (estilo recarregado; composição WinRT ativa)");
}

/// `backdrop::Set(h, w, hgt, radius, tint)` — apply a style to `h`.
/// Records the geometry/tint and applies them to the real visuals
/// when the window is attached.
pub fn set(h: HWND, w: f32, hgt: f32, radius: f32, tint: D2D1_COLOR_F) {
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.w = w;
    e.h = hgt;
    e.radius = radius;
    e.tint = tint;
    e.has_set = true;
    apply_entry_visuals(e);
}

/// `backdrop::Fade(h, opacity, scale, cx, cy)` — fade a backdrop.
/// Records the values and drives the real root visual when attached.
pub fn fade(h: HWND, opacity: f32, scale: f32, cx: f32, cy: f32) {
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.opacity = opacity.clamp(0.0, 1.0);
    e.scale = scale;
    e.cx = cx;
    e.cy = cy;
    apply_entry_visuals(e);
}

/// `backdrop::FadeAnim(h, cx, cy, escala, opac, passoMs)` — animated fade.
///
/// The C++ builds scalar/vector keyframe animations on the root
/// visual; without an animation here the animation's end state is
/// applied directly (the same values the animation would end at).
pub fn fade_anim(h: HWND, cx: f32, cy: f32, escala: &[f32], opac: &[f32], _passo_ms: f32) {
    if escala.len() < 2 || opac.len() < 2 {
        return;
    }
    let n = escala.len().min(opac.len());
    fade(h, opac[n - 1], escala[n - 1], cx, cy);
}

/// `backdrop::FadeOutAnim(h, ms)` — animated fade-out (end state:
/// opacity 0, applied to the real visual).
pub fn fade_out_anim(h: HWND, _ms: i32) {
    let mut entries = entries().lock().unwrap();
    if let Some(e) = entries.get_mut(&(h.0 as isize)) {
        e.opacity = 0.0;
        apply_entry_visuals(e);
    }
}

/// `backdrop::ContentBegin(h, wpx, hpx, scale)` — begin drawing backdrop
/// content.
///
/// Returns the `ID2D1DeviceContext` for the composition drawing
/// surface (created from the shared D2D device via
/// `ICompositorInterop::CreateGraphicsDevice`), or `None` when there
/// is no attached entry / no device. Callers draw into it and then
/// call `ContentEnd`.
pub fn content_begin(h: HWND, wpx: i32, hpx: i32, _scale: f32) -> Option<ID2D1DeviceContext> {
    if wpx < 1 || hpx < 1 {
        return None;
    }
    let comp = compositor_global()?;
    let mut gfx_slot = CONTENT_GFX.get_or_init(|| Mutex::new(None)).lock().unwrap();
    if gfx_slot.is_none() {
        let dc0 = crate::ui::gpu()?;
        let dev: ID2D1Device = unsafe { dc0.GetDevice().ok()? };
        let interop: ICompositorInterop = comp.cast().ok()?;
        let gfx = unsafe { interop.CreateGraphicsDevice(&dev).ok()? };
        *gfx_slot = Some(gfx);
    }
    let gfx = gfx_slot.clone()?;
    drop(gfx_slot);
    let mut entries = entries().lock().unwrap();
    let e = entries.get_mut(&(h.0 as isize))?;
    let root = e.root.clone()?;
    if e.content.is_none() {
        let vis = comp.CreateSpriteVisual().ok()?;
        if let Ok(kids) = root.Children() {
            let _ = kids.InsertAtTop(&vis);
        }
        e.content = Some(vis);
    }
    let need_new = match &e.content_surf {
        None => true,
        Some(_) => e.content_w != wpx || e.content_h != hpx,
    };
    if need_new {
        let surf = gfx
            .CreateDrawingSurface(
                Size { Width: wpx as f32, Height: hpx as f32 },
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                DirectXAlphaMode::Premultiplied,
            )
            .ok()?;
        let brush = comp.CreateSurfaceBrushWithSurface(&surf).ok()?;
        if let Some(vis) = &e.content {
            let _ = vis.SetBrush(&brush);
        }
        e.content_surf = Some(surf);
        e.content_brush = Some(brush);
        e.content_w = wpx;
        e.content_h = hpx;
    }
    let surf = e.content_surf.clone()?;
    drop(entries);
    let interop: ICompositionDrawingSurfaceInterop = surf.cast().ok()?;
    let mut off = POINT::default();
    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut off).ok()? };
    Some(dc)
}

/// `backdrop::ContentEnd(h)` — end drawing backdrop content.
pub fn content_end(h: HWND) {
    let surf = entries().lock().unwrap().get(&(h.0 as isize)).and_then(|e| e.content_surf.clone());
    if let Some(surf) = surf {
        if let Ok(interop) = surf.cast::<ICompositionDrawingSurfaceInterop>() {
            unsafe {
                let _ = interop.EndDraw();
            }
        }
    }
}

/// `backdrop::AfterCommit(to, msg)` — after a composition commit.
///
/// The C++ posts `msg` to `to` once the compositor commits; with no
/// compositor it posts immediately — which is exactly the path taken
/// here.
pub fn after_commit(to: HWND, msg: u32) {
    unsafe {
        let _ = PostMessageW(to, msg, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
    }
}

/// `backdrop::SetPieces(h, w, hgt, pieces, tint, minFrost)` — set the frost
/// pieces of `h`.
///
/// Records the layout and builds one frost `SpriteVisual` per piece
/// (host-backdrop brush, clipped by the piece's rounded rectangle) on
/// the attached root visual.
pub fn set_pieces(h: HWND, w: f32, hgt: f32, pieces: &[Piece], tint: D2D1_COLOR_F, _min_frost: f32) {
    let comp = compositor_global();
    let mut entries = entries().lock().unwrap();
    let e = entries.entry(h.0 as isize).or_default();
    e.w = w;
    e.h = hgt;
    e.radius = 0.0;
    e.tint = tint;
    e.has_set = true;
    e.pieces = pieces.to_vec();
    if let (Some(root), Some(comp)) = (&e.root, comp.as_ref()) {
        if let Ok(kids) = root.Children() {
            for old in std::mem::take(&mut e.pecas) {
                let _ = kids.Remove(&old);
            }
            for p in pieces {
                let Ok(vis) = comp.CreateSpriteVisual() else { continue };
                let pw = (p.r.right - p.r.left).max(0.0);
                let ph = (p.r.bottom - p.r.top).max(0.0);
                let _ = vis.SetSize(Vector2 { X: pw, Y: ph });
                let _ = vis.SetOffset(Vector3 { X: p.r.left, Y: p.r.top, Z: 0.0 });
                if let Ok(brush) = comp.CreateHostBackdropBrush() {
                    let _ = vis.SetBrush(&brush);
                }
                if let Ok(geo) = comp.CreateRoundedRectangleGeometry() {
                    let _ = geo.SetSize(Vector2 { X: pw, Y: ph });
                    let _ = geo.SetCornerRadius(Vector2 { X: p.radius, Y: p.radius });
                    if let Ok(clip) = comp.CreateGeometricClipWithGeometry(&geo) {
                        let _ = vis.SetClip(&clip);
                    }
                }
                let _ = kids.InsertAtTop(&vis);
                e.pecas.push(vis);
            }
        }
    }
}

/// `backdrop::Real()` — whether real composition is active.
///
/// The C++ returns `g_style.real && rg::active` (live-capture
/// real-glass); that live-capture layer is still not ported, so this
/// stays `false` even though plain WinRT composition is attached.
pub fn real() -> bool {
    false
}

/// `backdrop::CaptureVisible(show)` — capture the visible backdrop.
///
/// The C++ also applies the capture affinity of the real-glass layer;
/// that layer does not exist here, so the real part is the `DwmFlush`
/// (the frame is presented before the capture is taken).
pub fn capture_visible(_show: bool) {
    unsafe {
        let _ = DwmFlush();
    }
}

/// `backdrop::AdjustAlpha(a)` — apply the reduce-transparency factor.
///
/// Exact port of `backdrop::AdjustAlpha` (`backdrop.cpp`): the tint
/// factor bends `a` towards 1, `reduce` forces (near-)opacity, and a
/// liquid tinted style lifts `a` by 25% of the remaining range.
pub fn adjust_alpha(a: f32) -> f32 {
    let st = current();
    if a <= 0.001 {
        return 0.0;
    }
    let mut a = a;
    if st.tint_k < 0.5 {
        a *= 2.0 * st.tint_k;
    } else {
        a += (1.0 - a) * (st.tint_k - 0.5) * 1.4;
    }
    if st.reduce {
        return if crate::shell::setting("liquid_glass", "0") == "1" {
            1.0
        } else {
            a.max(0.94)
        };
    }
    if st.liquid && st.tinted {
        a += (1.0 - a) * 0.25;
    }
    a.clamp(0.0, 1.0)
}

/// `backdrop::AdjustTint(c)` — apply the wallpaper tint.
///
/// Exact port of `backdrop::AdjustTint`: only the alpha channel is
/// adjusted (via `AdjustAlpha`); the colour channels pass through.
pub fn adjust_tint(mut c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    c.a = adjust_alpha(c.a);
    c
}
