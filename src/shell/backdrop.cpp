#include "shell.h"
#include "../menu/context_menu.h"
#include "../comum/vidro.h"
#include <dwmapi.h>
#include <d2d1effects.h>
#include <DispatcherQueue.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Graphics.Effects.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <windows.ui.composition.interop.h>
#include <windows.graphics.effects.interop.h>
#include <d3d11_4.h>
#include <dxgi1_4.h>
#include "../comum/gpu.h"
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <mutex>
#include <thread>
#include <atomic>
#include <random>
#include <map>
#include <chrono>
#include <vector>
#include <string>
#include <algorithm>
#include <cmath>

#pragma comment(lib, "windowsapp.lib")
#pragma comment(lib, "CoreMessaging.lib")
#pragma comment(lib, "dxguid.lib")

namespace wuc = winrt::Windows::UI::Composition;
namespace wfn = winrt::Windows::Foundation::Numerics;
namespace abi = ABI::Windows::UI::Composition::Desktop;
namespace abifx = ABI::Windows::Graphics::Effects;
using winrt::Windows::Graphics::Effects::IGraphicsEffect;
using winrt::Windows::Graphics::Effects::IGraphicsEffectSource;

namespace {

struct AffineFx : winrt::implements<AffineFx, IGraphicsEffect, IGraphicsEffectSource, abifx::IGraphicsEffectD2D1Interop> {
    winrt::hstring name{ L"lente" };
    IGraphicsEffectSource src{ nullptr };
    explicit AffineFx(IGraphicsEffectSource s) : src(std::move(s)) {}
    winrt::hstring Name() { return name; }
    void Name(winrt::hstring const& n) { name = n; }

    HRESULT __stdcall GetEffectId(GUID* id) noexcept override { *id = CLSID_D2D12DAffineTransform; return S_OK; }
    HRESULT __stdcall GetNamedPropertyMapping(LPCWSTR n, UINT* index, abifx::GRAPHICS_EFFECT_PROPERTY_MAPPING* map) noexcept override {
        if (_wcsicmp(n, L"TransformMatrix")) return E_INVALIDARG;
        *index = D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX;
        *map = abifx::GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        return S_OK;
    }
    HRESULT __stdcall GetPropertyCount(UINT* c) noexcept override { *c = 4; return S_OK; }
    HRESULT __stdcall GetProperty(UINT i, ABI::Windows::Foundation::IPropertyValue** v) noexcept override {
        using winrt::Windows::Foundation::PropertyValue;
        try {
            winrt::Windows::Foundation::IInspectable p;
            switch (i) {
            case D2D1_2DAFFINETRANSFORM_PROP_INTERPOLATION_MODE: p = PropertyValue::CreateUInt32(D2D1_2DAFFINETRANSFORM_INTERPOLATION_MODE_LINEAR); break;
            case D2D1_2DAFFINETRANSFORM_PROP_BORDER_MODE: p = PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD); break;
            case D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX: { float m[6] = { 1, 0, 0, 1, 0, 0 }; p = PropertyValue::CreateSingleArray(m); break; }
            case D2D1_2DAFFINETRANSFORM_PROP_SHARPNESS: p = PropertyValue::CreateSingle(0.f); break;
            default: return E_INVALIDARG;
            }
            *v = p.as<ABI::Windows::Foundation::IPropertyValue>().detach();
            return S_OK;
        } catch (...) { return E_FAIL; }
    }
    HRESULT __stdcall GetSource(UINT i, abifx::IGraphicsEffectSource** s) noexcept override {
        if (i != 0 || !src) return E_INVALIDARG;
        src.as<abifx::IGraphicsEffectSource>().copy_to(s);
        return S_OK;
    }
    HRESULT __stdcall GetSourceCount(UINT* c) noexcept override { *c = 1; return S_OK; }
};

const float FROST = 16.f;
const float VIBRANCE = 1.65f;
struct BlurFx : winrt::implements<BlurFx, IGraphicsEffect, IGraphicsEffectSource, abifx::IGraphicsEffectD2D1Interop> {
    winrt::hstring name{ L"fosco" };
    IGraphicsEffectSource src{ nullptr };
    explicit BlurFx(IGraphicsEffectSource s) : src(std::move(s)) {}
    winrt::hstring Name() { return name; }
    void Name(winrt::hstring const& n) { name = n; }
    HRESULT __stdcall GetEffectId(GUID* id) noexcept override { *id = CLSID_D2D1GaussianBlur; return S_OK; }
    HRESULT __stdcall GetNamedPropertyMapping(LPCWSTR, UINT*, abifx::GRAPHICS_EFFECT_PROPERTY_MAPPING*) noexcept override { return E_INVALIDARG; }
    HRESULT __stdcall GetPropertyCount(UINT* c) noexcept override { *c = 3; return S_OK; }
    HRESULT __stdcall GetProperty(UINT i, ABI::Windows::Foundation::IPropertyValue** v) noexcept override {
        using winrt::Windows::Foundation::PropertyValue;
        try {
            winrt::Windows::Foundation::IInspectable p;
            switch (i) {
            case D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION: p = PropertyValue::CreateSingle(FROST); break;
            case D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION: p = PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED); break;
            case D2D1_GAUSSIANBLUR_PROP_BORDER_MODE: p = PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD); break;
            default: return E_INVALIDARG;
            }
            *v = p.as<ABI::Windows::Foundation::IPropertyValue>().detach();
            return S_OK;
        } catch (...) { return E_FAIL; }
    }
    HRESULT __stdcall GetSource(UINT i, abifx::IGraphicsEffectSource** s) noexcept override {
        if (i != 0 || !src) return E_INVALIDARG;
        src.as<abifx::IGraphicsEffectSource>().copy_to(s);
        return S_OK;
    }
    HRESULT __stdcall GetSourceCount(UINT* c) noexcept override { *c = 1; return S_OK; }
};

struct SatFx : winrt::implements<SatFx, IGraphicsEffect, IGraphicsEffectSource, abifx::IGraphicsEffectD2D1Interop> {
    winrt::hstring name{ L"vibra" };
    IGraphicsEffectSource src{ nullptr };
    explicit SatFx(IGraphicsEffectSource s) : src(std::move(s)) {}
    winrt::hstring Name() { return name; }
    void Name(winrt::hstring const& n) { name = n; }
    HRESULT __stdcall GetEffectId(GUID* id) noexcept override { *id = CLSID_D2D1Saturation; return S_OK; }
    HRESULT __stdcall GetNamedPropertyMapping(LPCWSTR, UINT*, abifx::GRAPHICS_EFFECT_PROPERTY_MAPPING*) noexcept override { return E_INVALIDARG; }
    HRESULT __stdcall GetPropertyCount(UINT* c) noexcept override { *c = 1; return S_OK; }
    HRESULT __stdcall GetProperty(UINT i, ABI::Windows::Foundation::IPropertyValue** v) noexcept override {
        if (i != D2D1_SATURATION_PROP_SATURATION) return E_INVALIDARG;
        try {
            *v = winrt::Windows::Foundation::PropertyValue::CreateSingle(VIBRANCE).as<ABI::Windows::Foundation::IPropertyValue>().detach();
            return S_OK;
        } catch (...) { return E_FAIL; }
    }
    HRESULT __stdcall GetSource(UINT i, abifx::IGraphicsEffectSource** s) noexcept override {
        if (i != 0 || !src) return E_INVALIDARG;
        src.as<abifx::IGraphicsEffectSource>().copy_to(s);
        return S_OK;
    }
    HRESULT __stdcall GetSourceCount(UINT* c) noexcept override { *c = 1; return S_OK; }
};

const int LENS = 3;

struct Entry {
    HWND hwnd = nullptr;
    wuc::Desktop::DesktopWindowTarget target{ nullptr };
    wuc::ContainerVisual root{ nullptr };
    wuc::SpriteVisual blur{ nullptr };
    wuc::SpriteVisual tint{ nullptr };
    wuc::CompositionRoundedRectangleGeometry geo{ nullptr };
    wuc::CompositionColorBrush tintBrush{ nullptr };
    bool liquidBuilt = false;
    wuc::SpriteVisual lens[LENS]{ nullptr, nullptr, nullptr };
    wuc::CompositionEffectBrush lensBrush[LENS]{ nullptr, nullptr, nullptr };
    wuc::CompositionRoundedRectangleGeometry lensGeo[LENS]{ nullptr, nullptr, nullptr };
    wuc::CompositionBrush baseBrush{ nullptr };
    wuc::CompositionBrush hostBrush{ nullptr };
    wuc::CompositionRoundedRectangleGeometry baseGeo{ nullptr };
    wuc::CompositionGeometricClip baseClip{ nullptr };
    wuc::SpriteVisual sheen{ nullptr };
    wuc::CompositionLinearGradientBrush sheenBrush{ nullptr };
    wuc::ShapeVisual rim{ nullptr };
    std::vector<std::pair<wuc::CompositionRoundedRectangleGeometry, float>> rimGeo;
    std::wstring rimKey;
    float w = 0, h = 0, radius = 0;
    D2D1_COLOR_F tintIn{};
    bool hasSet = false;
    wuc::CompositionDrawingSurface surf{ nullptr };
    wuc::CompositionSurfaceBrush surfBrush{ nullptr };
    int surfW = 0, surfH = 0;
    bool real = false;
    std::vector<backdrop::Piece> pieces;
    std::vector<wuc::SpriteVisual> pecasFosco;
    D2D1_COLOR_F pieceTint{};
    float pieceFrost = 0;
    RECT lastRect{};
    wuc::SpriteVisual content{ nullptr };
    wuc::CompositionDrawingSurface contentSurf{ nullptr };
    int contentW = 0, contentH = 0;
    ID2D1DeviceContext* contentDc = nullptr;
};

winrt::Windows::System::DispatcherQueueController g_dq{ nullptr };
wuc::Compositor g_comp{ nullptr };
wuc::CompositionEffectFactory g_lensFactory{ nullptr };
bool g_lensFailed = false;
std::map<HWND, Entry> g_entries;
backdrop::Style g_style;

std::vector<wuc::CompositionEffectFactory> g_frostFx;
int g_frostOk = -1;
bool g_leveFosco = false;

wuc::CompositionBrush MakeFrost() {
    if (g_frostFx.empty() && g_frostOk == -1) {
        auto src = [] { return wuc::CompositionEffectSourceParameter(L"fundo"); };
        auto add = [&](IGraphicsEffect fx) {
            try { g_frostFx.push_back(g_comp.CreateEffectFactory(fx)); }
            catch (winrt::hresult_error const& e) { Log(L"liquid glass: receita recusada (0x%08X %ls)", (unsigned)e.code(), e.message().c_str()); g_frostFx.push_back(nullptr); }
        };
        add(winrt::make<SatFx>(winrt::make<BlurFx>(src())));
        add(winrt::make<BlurFx>(src()));
        add(winrt::make<SatFx>(src()));
    }
    if (g_frostOk != -2) {
        int ini = std::max(g_frostOk, 0);
        if (g_leveFosco) ini = std::max(ini, 2);
        for (int i = ini; i < (int)g_frostFx.size(); i++) {
            if (!g_frostFx[i]) continue;
            try {
                auto b = g_frostFx[i].CreateBrush();
                b.SetSourceParameter(L"fundo", g_comp.CreateHostBackdropBrush());
                if (g_frostOk != i && !g_leveFosco) { Log(L"liquid glass: vidro com a receita %d (0 = fosco + vibrância)", i); g_frostOk = i; }
                return b;
            } catch (winrt::hresult_error const& e) {
                Log(L"liquid glass: receita %d falhou (0x%08X %ls)", i, (unsigned)e.code(), e.message().c_str());
            }
        }
        if (!g_leveFosco) g_frostOk = -2;
    }
    return g_comp.CreateHostBackdropBrush();
}

winrt::Windows::UI::Color Col(float r, float g, float b, float a) {
    auto c8 = [](float v) { return (uint8_t)std::lround(std::clamp(v, 0.f, 1.f) * 255); };
    return { c8(a), c8(r), c8(g), c8(b) };
}

void AddStop(wuc::CompositionGradientBrush const& b, float off, winrt::Windows::UI::Color c) {
    b.ColorStops().Append(g_comp.CreateColorGradientStop(off, c));
}

void BuildLiquid(Entry& e) {
    if (e.liquidBuilt) return;
    e.liquidBuilt = true;
    auto kids = e.root.Children();
    e.baseBrush = MakeFrost();
    e.baseGeo = g_comp.CreateRoundedRectangleGeometry();
    e.baseClip = g_comp.CreateGeometricClip(e.baseGeo);
    e.sheen = g_comp.CreateSpriteVisual();
    e.sheenBrush = g_comp.CreateLinearGradientBrush();
    e.sheenBrush.StartPoint({ 0, 0 });
    e.sheenBrush.EndPoint({ 0, 1 });
    e.sheen.Brush(e.sheenBrush);
    kids.InsertAbove(e.sheen, e.tint);
    e.rim = g_comp.CreateShapeVisual();
    e.rim.RelativeSizeAdjustment({ 1, 1 });
    kids.InsertAtTop(e.rim);
}

void SetLiquidVisible(Entry& e, bool on) {
    if (!e.liquidBuilt) return;
    for (auto& l : e.lens) if (l) l.IsVisible(on);
    e.sheen.IsVisible(on);
    e.rim.IsVisible(on);
    e.blur.Clip(nullptr);
    if (e.baseBrush && e.hostBrush) e.blur.Brush(on ? e.baseBrush : e.hostBrush);
}

namespace rg { void Use(Entry& e, bool want); void Redraw(Entry& e); void SetActive(bool on); extern bool active; extern bool semCaptura; }

void PecasSemReal(Entry& e, bool ativo) {
    if (!ativo) {
        for (auto& v : e.pecasFosco) v.IsVisible(false);
        if (e.blur) e.blur.IsVisible(true);
        return;
    }
    auto kids = e.root.Children();
    while (e.pecasFosco.size() < e.pieces.size() * 2) {
        auto v = g_comp.CreateSpriteVisual();
        kids.InsertAbove(v, e.pecasFosco.empty() ? e.blur : e.pecasFosco.back());
        e.pecasFosco.push_back(v);
    }
    D2D1_COLOR_F pt = backdrop::AdjustTint(e.pieceTint);
    for (size_t i = 0; i < e.pecasFosco.size(); i++) {
        auto& v = e.pecasFosco[i];
        size_t k = i / 2;
        if (k >= e.pieces.size()) { v.IsVisible(false); continue; }
        const auto& pc = e.pieces[k];
        float pw = pc.r.right - pc.r.left, ph = pc.r.bottom - pc.r.top;
        v.Offset({ pc.r.left, pc.r.top, 0 });
        v.Size({ pw, ph });
        auto geo = g_comp.CreateRoundedRectangleGeometry();
        geo.Size({ pw, ph });
        geo.CornerRadius({ pc.radius, pc.radius });
        v.Clip(g_comp.CreateGeometricClip(geo));
        if (i % 2 == 0) v.Brush(e.blur.Brush());
        else v.Brush(g_comp.CreateColorBrush(Col(pt.r, pt.g, pt.b, pt.a)));
        v.IsVisible(true);
    }
    e.blur.IsVisible(false);
}

void Apply(Entry& e) {
    if (!e.hasSet) return;
    const auto& st = g_style;
    float w = e.w, hgt = e.h, radius = e.radius;
    bool dark = ui::Dark();
    e.geo.Size({ w, hgt });
    e.geo.CornerRadius({ radius, radius });

    D2D1_COLOR_F t = backdrop::AdjustTint(e.tintIn);
    e.tintBrush.Color(Col(t.r, t.g, t.b, t.a));

    bool liquid = st.liquid && !st.reduce;
    PecasSemReal(e, false);
    if (!liquid) {
        SetLiquidVisible(e, false); rg::Use(e, false);
        if (!e.pieces.empty() && !std::any_of(e.pieces.begin(), e.pieces.end(), [](const backdrop::Piece& p) { return p.goo; }))
            PecasSemReal(e, true);
        return;
    }
    BuildLiquid(e);
    SetLiquidVisible(e, true);
    rg::Use(e, st.real);
    if (!e.pieces.empty()) {
        e.tintBrush.Color(Col(0, 0, 0, 0));
        e.sheen.IsVisible(false);
        e.rim.IsVisible(false);
        e.geo.CornerRadius({ 0, 0 });
        if (!e.real && e.pieces.size() == 1 && !e.pieces[0].goo) {
            const auto& p = e.pieces[0];
            if (p.r.left <= 1 && p.r.top <= 1 && p.r.right >= e.w - 1 && p.r.bottom >= e.h - 1) {
                e.geo.CornerRadius({ p.radius, p.radius });
                D2D1_COLOR_F pt = backdrop::AdjustTint(e.pieceTint);
                e.tintBrush.Color(Col(pt.r, pt.g, pt.b, pt.a));
            } else PecasSemReal(e, true);
        } else if (!e.real && !std::any_of(e.pieces.begin(), e.pieces.end(), [](const backdrop::Piece& p) { return p.goo; })) PecasSemReal(e, true);
        return;
    }

    float px = GetDpiForWindow(e.hwnd) / 96.f;
    if (px <= 0) px = 1;
    float band = std::min({ std::max(radius, 8 * px) * 0.95f, std::min(w, hgt) * 0.24f, 22 * px });
    float k = std::clamp(st.refraction, 0.f, 1.f);

    bool clear = !st.tinted;
    wchar_t key[160];
    swprintf_s(key, L"%d%d%d%.2f%.2f%.2f", (int)dark, (int)clear, (int)st.real, k, std::round(band * 2) / 2, px);
    if (e.rimKey != key) {
        e.rimKey = key;
        float sheenA = 0;
        e.sheenBrush.ColorStops().Clear();
        AddStop(e.sheenBrush, 0, Col(1, 1, 1, sheenA));
        AddStop(e.sheenBrush, 1, Col(1, 1, 1, 0));

        auto shapes = e.rim.Shapes();
        shapes.Clear();
        e.rimGeo.clear();
        auto add = [&](float inset, float thick, wuc::CompositionBrush const& brush) {
            auto g = g_comp.CreateRoundedRectangleGeometry();
            auto s = g_comp.CreateSpriteShape(g);
            s.StrokeBrush(brush);
            s.StrokeThickness(thick);
            shapes.Append(s);
            e.rimGeo.push_back({ g, inset });
        };
        add(0.5f * px, 1 * px, g_comp.CreateColorBrush(Col(0, 0, 0, st.real ? (dark ? 0.18f : 0.03f) : (dark ? 0.38f : 0.10f))));
        auto spec = g_comp.CreateLinearGradientBrush();
        spec.StartPoint({ 0, 0 });
        spec.EndPoint({ 0, 1 });
        float hi = dark ? 0.24f : 0.42f, lo = dark ? 0.06f : 0.12f;
        if (st.real) { hi *= 0.3f; lo *= 0.3f; }
        AddStop(spec, 0.00f, Col(1, 1, 1, hi));
        AddStop(spec, 0.35f, Col(1, 1, 1, lo));
        AddStop(spec, 0.65f, Col(1, 1, 1, lo));
        AddStop(spec, 1.00f, Col(1, 1, 1, hi * 0.75f));
        add(0.5f * px, 1.0f * px, spec);
        const int GLOW = 0;
        float gw = band / GLOW;
        for (int i = 0; i < GLOW; i++) {
            float a = (dark ? 0.03f : 0.08f) * (1 - (float)i / GLOW) * (0.5f + 0.5f * k);
            auto gb = g_comp.CreateLinearGradientBrush();
            gb.StartPoint({ 0, 0 });
            gb.EndPoint({ 0, 1 });
            AddStop(gb, 0, Col(1, 1, 1, a));
            AddStop(gb, 0.5f, Col(1, 1, 1, a * 0.35f));
            AddStop(gb, 1, Col(1, 1, 1, a * 0.75f));
            add(2.5f * px + gw * (i + 0.5f), gw, gb);
        }
    }
    e.sheen.Size({ w, hgt * 0.55f });
    for (auto& [g, inset] : e.rimGeo) {
        g.Offset({ inset, inset });
        g.Size({ std::max(0.f, w - 2 * inset), std::max(0.f, hgt - 2 * inset) });
        float r = std::max(0.f, radius - inset);
        g.CornerRadius({ r, r });
    }
}

namespace rg {
namespace wgc = winrt::Windows::Graphics::Capture;
namespace wd3 = winrt::Windows::Graphics::DirectX::Direct3D11;
const UINT WM_RG_FRAME = WM_APP + 140;
const UINT_PTR T_RG = 1;
bool tried, ok, active;
ID3D11Device* d3d;
ID3D11DeviceContext* ctx;
ID2D1Factory1* fac;
ID2D1Device* d2d;
ID2D1DeviceContext* util;
wuc::CompositionGraphicsDevice gfx{ nullptr };
wd3::IDirect3DDevice wdev{ nullptr };
wgc::GraphicsCaptureItem item{ nullptr };
wgc::Direct3D11CaptureFramePool pool{ nullptr };
wgc::GraphicsCaptureSession sess{ nullptr };
std::mutex mx;
wgc::Direct3D11CaptureFrame latest{ nullptr };
std::atomic<bool> posted{ false };
ID3D11Texture2D* tex;
ID2D1Bitmap1* screen;
UINT texW, texH;
RECT mon{};
HWND msgWnd;
bool showInCapture;
std::atomic<bool> capDirty{ false };
std::atomic<bool> allDirty{ true };
bool g_fingeMesaPreta = false;
std::atomic<bool> frameDirty{ false };
double lastFrameCompose = 0;
std::vector<RECT> lastDirty;
bool g_busy;
DWORD lastTry;
ID2D1Bitmap* noise;
std::map<std::wstring, ID2D1Bitmap*> maps;

void Redraw(Entry& e);
void Poll(bool refresh = true);
std::mutex areasMx;
std::vector<RECT> areasSnap;
std::atomic<int> st_frames, st_composes, st_redraws, st_skipped;
std::atomic<int> st_fora;
std::atomic<bool> g_semRitmo{ false };
double st_msSoma, st_msMax;
std::map<std::wstring, int> st_frameBy;
std::atomic<bool> st_nonDesk{ true };
std::mutex st_mx;
void Dump();
double CapturasMb(size_t& n);
std::wstring Ritmos();

void ApplyAffinity() {
    DWORD me = GetCurrentProcessId();
    EnumWindows([](HWND h, LPARAM p) -> BOOL {
        DWORD pid = 0, tid = GetWindowThreadProcessId(h, &pid);
        if (pid != (DWORD)p || tid != GetCurrentThreadId()) return TRUE;
        wchar_t c[64] = {}; GetClassNameW(h, c, 64);
        if (!wcscmp(c, L"SequoiaMesa")) return TRUE;
        DWORD want = 0  ;
        DWORD cur = 0;
        if (GetWindowDisplayAffinity(h, &cur) && cur != want) {
            if (!SetWindowDisplayAffinity(h, want)) Log(L"vidro real: não deu para esconder %ls da captura (%lu)", c, GetLastError());
        }
        return TRUE;
    }, (LPARAM)me);
}

LRESULT CALLBACK MsgProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    static UINT capVis = RegisterWindowMessageW(L"ShellCapturaVisivel");
    static UINT dumpMsg = RegisterWindowMessageW(L"ShellVidroFoto");
    if (m == dumpMsg && dumpMsg) { Dump(); return 1; }
    static UINT fingePreta = RegisterWindowMessageW(L"ShellVidroMesaPreta");
    if (m == fingePreta && fingePreta) { g_fingeMesaPreta = w != 0; allDirty = true; capDirty = true; return 1; }
    if (m == WM_RG_FRAME) {
        posted = false;
        if (w == 1) frameDirty = true; else capDirty = true;
        static double last = 0;
        bool soPapel = w == 1 && !capDirty && !st_nonDesk.load();
        double gap = soPapel ? 33.0 : 15.5;
        if (anim::Now() - last >= gap) { last = anim::Now(); st_nonDesk = false; Poll(w != 1); }
        else SetTimer(h, T_RG + 1, soPapel ? 33 : 16, nullptr);
        return 0;
    }
    if (m == WM_TIMER && w == T_RG + 1) {
        KillTimer(h, T_RG + 1);
        st_nonDesk = false;
        Poll(false);
        if (frameDirty || capDirty) SetTimer(h, T_RG + 1, 16, nullptr);
        return 0;
    }
    if (m == WM_TIMER && w == T_RG && g_busy) return 0;
    if (m == WM_TIMER && w == T_RG) {
        if (semCaptura && active) {
            Log(L"vidro real: nenhuma janela pôde ser capturada (fundo preto); voltando ao vidro fosco até o Shell reiniciar");
            g_style.real = false;
            SetActive(false);
            return 0;
        }
        static int tick = 0;
        if (tick++ % 8 == 0) ApplyAffinity();
        if (tick % 40 == 0) {
            std::wstring by;
            { std::lock_guard<std::mutex> lk(st_mx); for (auto& [k, v] : st_frameBy) by += k + L"=" + std::to_wstring(v) + L" "; st_frameBy.clear(); }
            int nm = st_composes.exchange(0);
            Log(L"vidro real: 10 s: %d quadros (atrás das peças: %ls; %d ignorados, mudança longe do vidro), %d montagens (média %.2f ms, máx %.1f ms), %d redesenhos de peça; capturas: %ls; %d quadros de janelas fora do vidro",
                st_frames.exchange(0), by.c_str(), st_skipped.exchange(0), nm, nm ? st_msSoma / nm : 0.0, st_msMax, st_redraws.exchange(0), Ritmos().c_str(), st_fora.exchange(0));
            st_msSoma = st_msMax = 0;
            if (tick % 240 == 0) {
                size_t nCaps = 0;
                double capMb = CapturasMb(nCaps);
                double usoMb = -1;
                winrt::com_ptr<IDXGIDevice> dx; winrt::com_ptr<IDXGIAdapter> ad; winrt::com_ptr<IDXGIAdapter3> a3;
                if (d3d && SUCCEEDED(d3d->QueryInterface(IID_PPV_ARGS(dx.put()))) && SUCCEEDED(dx->GetAdapter(ad.put())) && (a3 = ad.try_as<IDXGIAdapter3>())) {
                    DXGI_QUERY_VIDEO_MEMORY_INFO vi{};
                    if (SUCCEEDED(a3->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &vi))) usoMb = vi.CurrentUsage / (1024.0 * 1024);
                }
                Log(L"vidro real: %zu capturas segurando ~%.0f MB; memória de vídeo do Shell nesta placa: %.0f MB", nCaps, capMb, usoMb);
            }
        }
        Poll(true);
        for (auto& [hh, e] : g_entries) {
            if (!e.real || !IsWindowVisible(e.hwnd)) continue;
            RECT r; GetWindowRect(e.hwnd, &r);
            if (memcmp(&r, &e.lastRect, sizeof(r))) Redraw(e);
        }
        return 0;
    }
    if (m == capVis && capVis) return 1;
    return DefWindowProcW(h, m, w, l);
}

const auto FMT = winrt::Windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized;
struct WinCap {
    HWND h = nullptr;
    wgc::GraphicsCaptureItem item{ nullptr };
    wgc::Direct3D11CaptureFramePool pool{ nullptr };
    wgc::GraphicsCaptureSession session{ nullptr };
    std::mutex m;
    wgc::Direct3D11CaptureFrame frame{ nullptr };
    winrt::Windows::Graphics::SizeInt32 size{};
    RECT rect{};
    std::atomic<bool> relevant{ true };
    std::atomic<bool> fresh{ true };
    bool mesa = false;
    int preto = -1;
    int ritmo = 0;
    ULONGLONG toqueAt = GetTickCount64();
    void Close() {
        wgc::GraphicsCaptureSession s{ nullptr }; wgc::Direct3D11CaptureFramePool p{ nullptr };
        wgc::Direct3D11CaptureFrame f{ nullptr };
        { std::lock_guard<std::mutex> lk(m); s = std::move(session); p = std::move(pool); session = nullptr; pool = nullptr; f = std::move(frame); frame = nullptr; }
        if (!s && !p && !f) return;
        std::thread([s = std::move(s), p = std::move(p), f = std::move(f)]() mutable {
            try { if (s) s.Close(); } catch (...) {}
            try { if (p) p.Close(); } catch (...) {}
            try { if (f) f.Close(); } catch (...) {}
        }).detach();
    }
};
std::vector<std::shared_ptr<WinCap>> caps;
std::map<HWND, DWORD> capFailed;
std::wstring Ritmos() {
    int cheio = 0, dez = 0, quatro = 0;
    for (auto& c : caps) (c->ritmo == 0 ? cheio : c->ritmo == 100 ? dez : quatro)++;
    return std::to_wstring(cheio) + L" cheio, " + std::to_wstring(dez) + L" a 10/s, " + std::to_wstring(quatro) + L" a 4/s";
}
double CapturasMb(size_t& n) {
    double mb = 0;
    for (auto& c : caps) mb += 2.0 * c->size.Width * c->size.Height * 4 / (1024 * 1024);
    n = caps.size();
    return mb;
}
ID2D1Bitmap1* target;

bool Cloaked(HWND h) { DWORD c = 0; DwmGetWindowAttribute(h, DWMWA_CLOAKED, &c, sizeof(c)); return c != 0; }
RECT Bounds(HWND h) {
    RECT r{};
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof(r)))) GetWindowRect(h, &r);
    return r;
}

std::shared_ptr<WinCap> StartCap(HWND h) {
    auto c = std::make_shared<WinCap>();
    c->h = h;
    {
        wchar_t cl[48] = {}; GetClassNameW(h, cl, 48);
        c->mesa = !wcscmp(cl, L"SequoiaMesa") || !wcscmp(cl, L"Progman") || !wcscmp(cl, L"WorkerW");
    }
    try {
        auto interop = winrt::get_activation_factory<wgc::GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
        winrt::check_hresult(interop->CreateForWindow(h, winrt::guid_of<wgc::GraphicsCaptureItem>(), winrt::put_abi(c->item)));
        c->size = c->item.Size();
        c->pool = wgc::Direct3D11CaptureFramePool::CreateFreeThreaded(wdev, FMT, 2, c->size);
        c->session = c->pool.CreateCaptureSession(c->item);
        try { c->session.IsCursorCaptureEnabled(false); } catch (...) {}
        try { c->session.IsBorderRequired(false); } catch (...) {}
        try { c->session.DirtyRegionMode(wgc::GraphicsCaptureDirtyRegionMode::ReportOnly); } catch (...) {}
        std::weak_ptr<WinCap> wk = c;
        c->pool.FrameArrived([wk](wgc::Direct3D11CaptureFramePool const& pl, auto&&) {
            auto c = wk.lock();
            if (!c) return;
            auto f = pl.TryGetNextFrame();
            if (!f) return;
            auto cs = f.ContentSize();
            wgc::Direct3D11CaptureFrame old{ nullptr };
            { std::lock_guard<std::mutex> lk(c->m); old = c->frame; c->frame = f; }
            if (old) old.Close();
            if (cs.Width != c->size.Width || cs.Height != c->size.Height) {
                c->size = cs;
                try { pl.Recreate(wdev, FMT, 2, cs); } catch (...) {}
            }
            auto ritmo = [&c](int ms) {
                if (g_semRitmo) ms = 0;
                if (ms == c->ritmo) return;
                wgc::GraphicsCaptureSession s{ nullptr };
                { std::lock_guard<std::mutex> lk(c->m); s = c->session; }
                if (!s) return;
                try { s.MinUpdateInterval(std::chrono::milliseconds(ms)); } catch (...) {}
                c->ritmo = ms;
            };
            const ULONGLONG agora = GetTickCount64();
            if (!c->relevant) { ritmo(250); st_fora++; }
            st_frames++;
            if (c->relevant) {
                bool touches = true;
                try {
                    auto dr = f.DirtyRegions();
                    if (dr && dr.Size() > 0) {
                        RECT wr; GetWindowRect(c->h, &wr);
                        if (cs.Width != wr.right - wr.left || cs.Height != wr.bottom - wr.top) wr = Bounds(c->h);
                        LONG ox = wr.left - mon.left, oy = wr.top - mon.top;
                        std::lock_guard<std::mutex> lk(areasMx);
                        touches = areasSnap.empty();
                        for (auto r : dr) {
                            RECT d{ ox + r.X, oy + r.Y, ox + r.X + r.Width, oy + r.Y + r.Height }, x;
                            for (auto& a : areasSnap) if (IntersectRect(&x, &d, &a)) { touches = true; break; }
                            if (touches) break;
                        }
                    }
                } catch (...) {}
                if (touches) c->toqueAt = agora;
                ritmo(agora - c->toqueAt < 1000 ? 0 : 100);
                if (!touches) { st_skipped++; return; }
            }
            c->fresh = true;
            if (c->relevant) {
                wchar_t cl[48] = {}; GetClassNameW(c->h, cl, 48);
                if (wcscmp(cl, L"Progman") && wcscmp(cl, L"WorkerW") && wcscmp(cl, L"SequoiaMesa")) st_nonDesk = true;
                std::lock_guard<std::mutex> lk(st_mx); st_frameBy[cl]++;
            }
            if (c->relevant && !posted.exchange(true)) PostMessageW(msgWnd, WM_RG_FRAME, 1, 0);
        });
        c->session.StartCapture();
        return c;
    } catch (...) {
        return nullptr;
    }
}

void StopCaps() {
    for (auto& c : caps) c->Close();
    caps.clear();
}

std::mutex readyMx;
std::vector<std::pair<HWND, std::shared_ptr<WinCap>>> ready;
std::vector<HWND> pending;

winrt::com_ptr<ID2D1Bitmap1> g_papel;
std::vector<RECT> GlassAreas();
bool capJaFuncionou = false;
bool appRecusada = false;

void RefreshWindows() {
    {
        static DWORD semCaps = 0;
        if (!caps.empty() || capFailed.empty() || (g_papel && !appRecusada)) semCaps = 0;
        else if (!semCaps) semCaps = GetTickCount();
        else if (GetTickCount() - semCaps > 3000 && !capJaFuncionou) semCaptura = true;
    }
    std::vector<std::pair<HWND, std::shared_ptr<WinCap>>> got;
    { std::lock_guard<std::mutex> lk(readyMx); got.swap(ready); }
    for (auto& [h, c] : got) {
        pending.erase(std::remove(pending.begin(), pending.end(), h), pending.end());
        if (!c) {
            if (!capFailed.count(h)) { wchar_t cl[64] = {}; GetClassNameW(h, cl, 64); Log(L"vidro real: captura recusada para %ls", cl); }
            {
                wchar_t cl[64] = {}; GetClassNameW(h, cl, 64);
                if (wcscmp(cl, L"SequoiaMesa") && wcscmp(cl, L"Progman") && wcscmp(cl, L"WorkerW") && wcscmp(cl, L"Shell_TrayWnd") &&
                    wcscmp(cl, L"Shell_SecondaryTrayWnd")) appRecusada = true;
                if (!capJaFuncionou && !g_papel && (!wcscmp(cl, L"SequoiaMesa") || !wcscmp(cl, L"Progman") || !wcscmp(cl, L"WorkerW"))) semCaptura = true;
            }
            capFailed[h] = GetTickCount();
        }
    }
    std::vector<HWND> want;
    bool anyGlass = false;
    for (auto& [hh, e] : g_entries) if (e.real && IsWindowVisible(e.hwnd)) { anyGlass = true; break; }
    if (anyGlass) {
        auto areas = GlassAreas();
        struct Ctx { std::vector<HWND>* out; DWORD me; HRGN covered; HRGN tmp; HRGN screen; bool afterMesa; const std::vector<RECT>* areas; } cx{ &want, GetCurrentProcessId(),
            CreateRectRgn(0, 0, 0, 0), CreateRectRgn(0, 0, 0, 0), CreateRectRgnIndirect(&mon), false, &areas };
        EnumWindows([](HWND h, LPARAM lp) -> BOOL {
            auto* cx = (Ctx*)lp;
            if (!IsWindowVisible(h) || IsIconic(h) || Cloaked(h)) return TRUE;
            DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
            if (cx->afterMesa) {
                wchar_t c[32] = {}; GetClassNameW(h, c, 32);
                if (!wcscmp(c, L"Progman") || !wcscmp(c, L"WorkerW")) { cx->out->push_back(h); return FALSE; }
                return TRUE;
            }
            bool mesa = false;
            if (pid == cx->me) {
                wchar_t c[32] = {}; GetClassNameW(h, c, 32);
                if (wcscmp(c, L"SequoiaMesa")) return TRUE;
                mesa = true;
            }
            if (cx->out->size() >= 10 && !mesa) return TRUE;
            LONG_PTR ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            if ((ex & WS_EX_TRANSPARENT) || ((ex & WS_EX_LAYERED) && (ex & WS_EX_NOACTIVATE))) return TRUE;
            RECT r = Bounds(h), x;
            if (r.right - r.left < 2 || r.bottom - r.top < 2 || !IntersectRect(&x, &r, &mon)) return TRUE;
            if (!mesa && cx->out->size() >= 6) {
                RECT b = r; OffsetRect(&b, -mon.left, -mon.top);
                bool aparece = false;
                for (auto& a : *cx->areas) {
                    RECT y;
                    if (!IntersectRect(&y, &b, &a)) continue;
                    OffsetRect(&y, mon.left, mon.top);
                    SetRectRgn(cx->tmp, y.left, y.top, y.right, y.bottom);
                    if (CombineRgn(cx->tmp, cx->tmp, cx->covered, RGN_DIFF) != NULLREGION) { aparece = true; break; }
                }
                if (!aparece) return TRUE;
            }
            if (!(ex & WS_EX_LAYERED)) {
                SetRectRgn(cx->tmp, r.left, r.top, r.right, r.bottom);
                CombineRgn(cx->covered, cx->covered, cx->tmp, RGN_OR);
            }
            cx->out->push_back(h);
            if (mesa && (ex & WS_EX_LAYERED)) { cx->afterMesa = true; return TRUE; }
            return !mesa;
        }, (LPARAM)&cx);
        DeleteObject(cx.covered); DeleteObject(cx.tmp); DeleteObject(cx.screen);
        std::reverse(want.begin(), want.end());
    }
    bool changed = false;
    std::vector<std::shared_ptr<WinCap>> next;
    std::vector<HWND> toStart;
    for (HWND h : want) {
        std::shared_ptr<WinCap> c;
        for (auto& o : caps) if (o->h == h) { c = o; break; }
        if (!c) for (auto& [gh, gc] : got) if (gh == h && gc) { c = gc; changed = true; break; }
        if (!c) {
            auto f = capFailed.find(h);
            bool failedRecently = f != capFailed.end() && GetTickCount() - f->second < 5000;
            if (!failedRecently && std::find(pending.begin(), pending.end(), h) == pending.end()) { pending.push_back(h); toStart.push_back(h); }
            continue;
        }
        RECT wr; GetWindowRect(h, &wr);
        if (!EqualRect(&wr, &c->rect)) changed = true;
        next.push_back(c);
    }
    for (auto& [gh, gc] : got) if (gc && std::find(next.begin(), next.end(), gc) == next.end()) gc->Close();
    for (auto& o : caps) if (std::find(next.begin(), next.end(), o) == next.end()) { o->Close(); changed = true; }
    if (!changed) for (size_t i = 0; i < next.size(); i++) if (i >= caps.size() || next[i] != caps[i]) { changed = true; break; }
    caps = next;
    if (changed) { capDirty = true; allDirty = true; }
    if (capFailed.size() > 256) capFailed.clear();
    if (!toStart.empty()) {
        std::thread([toStart] {
            winrt::init_apartment(winrt::apartment_type::multi_threaded);
            for (HWND h : toStart) {
                auto c = StartCap(h);
                { std::lock_guard<std::mutex> lk(readyMx); ready.emplace_back(h, c); }
                if (!posted.exchange(true)) PostMessageW(msgWnd, WM_RG_FRAME, 0, 0);
            }
            winrt::uninit_apartment();
        }).detach();
    }
}

const LONG COMPOSE_MARGIN = 64;
std::vector<RECT> composed;
bool CoveredByFullscreen(HWND piece) {
    static DWORD at; static HWND lastFg, lastPiece; static bool lastRes;
    HWND fg = GetForegroundWindow();
    if (GetTickCount() - at < 100 && fg == lastFg && piece == lastPiece) return lastRes;
    at = GetTickCount(); lastFg = fg; lastPiece = piece;
    lastRes = false;
    if (!fg || fg == piece || !IsWindowVisible(fg) || IsIconic(fg) || Cloaked(fg)) return false;
    DWORD pid = 0; GetWindowThreadProcessId(fg, &pid);
    if (pid == GetCurrentProcessId()) return false;
    if (GetWindowLongW(piece, GWL_EXSTYLE) & WS_EX_TOPMOST && !(GetWindowLongW(fg, GWL_EXSTYLE) & WS_EX_TOPMOST)) return false;
    MONITORINFO mi{ sizeof(mi) };
    if (!GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mi)) return false;
    RECT r; GetWindowRect(fg, &r);
    if (r.left > mi.rcMonitor.left || r.top > mi.rcMonitor.top || r.right < mi.rcMonitor.right || r.bottom < mi.rcMonitor.bottom) return false;
    RECT pr; GetWindowRect(piece, &pr);
    RECT x; if (!IntersectRect(&x, &pr, &mi.rcMonitor) || !EqualRect(&x, &pr)) return false;
    for (HWND w = GetWindow(piece, GW_HWNDPREV); w; w = GetWindow(w, GW_HWNDPREV)) if (w == fg) { lastRes = true; break; }
    return lastRes;
}
LONG MarginFor(const Entry& e, const RECT& r) {
    float px = GetDpiForWindow(e.hwnd) / 96.f;
    if (px <= 0) px = 1;
    float H = (float)std::min(r.right - r.left, r.bottom - r.top);
    if (!e.pieces.empty()) {
        H = 0;
        for (auto& p : e.pieces) H = std::max(H, std::min(p.r.right - p.r.left, p.r.bottom - p.r.top));
    }
    const float k = std::clamp(g_style.refraction, 0.f, 1.f);
    const float dmax = std::min(H * 0.8f, 60 * px) * (0.4f + 1.0f * k);
    const float sigma = std::max(0.6f + 11.f * g_style.tintK, e.pieceFrost) * px;
    return std::clamp((LONG)std::ceil(3 * sigma + dmax + 4), (LONG)8, COMPOSE_MARGIN);
}
std::vector<RECT> GlassAreas() {
    std::vector<RECT> v;
    RECT all{ 0, 0, (LONG)texW, (LONG)texH };
    for (auto& [hh, e] : g_entries) {
        if (!e.real || !IsWindowVisible(e.hwnd) || CoveredByFullscreen(e.hwnd)) continue;
        RECT r; GetWindowRect(e.hwnd, &r);
        OffsetRect(&r, -mon.left, -mon.top);
        const LONG mg = MarginFor(e, r);
        InflateRect(&r, mg, mg);
        if (!IntersectRect(&r, &r, &all)) continue;
        bool merged = false;
        for (auto& o : v) { RECT x; if (IntersectRect(&x, &o, &r)) { UnionRect(&o, &o, &r); merged = true; break; } }
        if (!merged) v.push_back(r);
    }
    return v;
}
bool Inside(const RECT& r, const std::vector<RECT>& areas) {
    for (auto& a : areas) { RECT x; if (IntersectRect(&x, &r, &a) && EqualRect(&x, &r)) return true; }
    return false;
}
bool Composed(HWND h) {
    RECT r; GetWindowRect(h, &r);
    OffsetRect(&r, -mon.left, -mon.top);
    RECT all{ 0, 0, (LONG)texW, (LONG)texH };
    IntersectRect(&r, &r, &all);
    return IsRectEmpty(&r) || Inside(r, composed);
}

RECT g_papelTela{};
void* g_papelKey = nullptr;
void PapelAtual() {
    int w = 0, h = 0;
    std::vector<BYTE> px;
    void* key = g_papelKey;
    RECT tela{};
    if (!mesa::Papel(key, w, h, tela, px)) { g_papel = nullptr; g_papelKey = nullptr; return; }
    g_papelTela = tela;
    if (key == g_papelKey && g_papel) return;
    g_papel = nullptr;
    auto bp = D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_NONE, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
    if (SUCCEEDED(util->CreateBitmap(D2D1::SizeU(w, h), px.data(), w * 4, &bp, g_papel.put()))) {
        g_papelKey = key;
        allDirty = true;
        Log(L"vidro real: papel de parede da mesa por baixo do fundo (%dx%d)", w, h);
    } else g_papelKey = nullptr;
}
bool QuadroPreto(ID3D11Texture2D* t, UINT w, UINT h) {
    if (!t || w < 8 || h < 8) return false;
    D3D11_TEXTURE2D_DESC d{}; t->GetDesc(&d);
    D3D11_TEXTURE2D_DESC s{}; s.Width = 9; s.Height = 1; s.MipLevels = 1; s.ArraySize = 1; s.Format = d.Format;
    s.SampleDesc.Count = 1; s.Usage = D3D11_USAGE_STAGING; s.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    winrt::com_ptr<ID3D11Texture2D> st;
    if (FAILED(d3d->CreateTexture2D(&s, nullptr, st.put()))) return false;
    for (UINT i = 0; i < 9; i++) {
        UINT x = w * (1 + i % 3 * 2) / 6, y = h * (1 + i / 3 * 2) / 6;
        D3D11_BOX b{ x, y, 0, x + 1, y + 1, 1 };
        ctx->CopySubresourceRegion(st.get(), 0, i, 0, 0, t, 0, &b);
    }
    D3D11_MAPPED_SUBRESOURCE m{};
    if (FAILED(ctx->Map(st.get(), 0, D3D11_MAP_READ, 0, &m))) return false;
    bool preto = true;
    for (UINT i = 0; i < 9 && preto; i++) {
        const BYTE* p = (const BYTE*)m.pData + i * 4;
        preto = p[0] < 6 && p[1] < 6 && p[2] < 6;
    }
    ctx->Unmap(st.get(), 0);
    return preto;
}

void Compose() {
    if (!target) return;
    std::vector<RECT> areas = GlassAreas();
    composed = areas;
    { std::lock_guard<std::mutex> lk(areasMx); areasSnap = areas; }
    for (auto& c : caps) {
        RECT b = Bounds(c->h), x;
        OffsetRect(&b, -mon.left, -mon.top);
        bool rel = false;
        for (auto& a : areas) if (IntersectRect(&x, &b, &a)) { rel = true; break; }
        c->relevant = rel;
    }
    if (areas.empty()) return;
    if (!allDirty) {
        bool any = false;
        for (auto& c : caps) {
            if (!c->fresh) continue;
            RECT b = Bounds(c->h), x;
            OffsetRect(&b, -mon.left, -mon.top);
            for (auto& a : areas) if (IntersectRect(&x, &b, &a)) { any = true; break; }
            if (any) break;
        }
        if (!any) { for (auto& c : caps) c->fresh = false; lastDirty.clear(); return; }
    }
    std::vector<std::unique_lock<std::mutex>> locks;
    for (auto& c : caps) locks.emplace_back(c->m);
    util->SetTarget(target);
    util->BeginDraw();
    util->SetTransform(D2D1::Matrix3x2F::Identity());
    std::vector<winrt::com_ptr<ID2D1Bitmap1>> keep;
    PapelAtual();
    bool all = allDirty.exchange(false);
    lastDirty.clear();
    for (auto& area : areas) {
    if (!all) {
        bool d = false;
        for (auto& c : caps) {
            if (!c->fresh) continue;
            RECT b = Bounds(c->h), x;
            OffsetRect(&b, -mon.left, -mon.top);
            if (IntersectRect(&x, &b, &area)) { d = true; break; }
        }
        if (!d) continue;
    }
    lastDirty.push_back(area);
    util->PushAxisAlignedClip(D2D1::RectF((float)area.left, (float)area.top, (float)area.right, (float)area.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
    util->Clear(D2D1::ColorF(0, 0, 0, 1));
    if (g_papel) {
        auto sz = g_papel->GetPixelSize();
        float x = (float)(g_papelTela.left - mon.left), y = (float)(g_papelTela.top - mon.top);
        util->DrawBitmap(g_papel.get(), D2D1::RectF(x, y, x + sz.width, y + sz.height), 1, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
    }
    for (auto& c : caps) {
        if (!c->frame) continue;
        {
            RECT b = Bounds(c->h), x;
            OffsetRect(&b, -mon.left, -mon.top);
            if (!IntersectRect(&x, &b, &area)) { GetWindowRect(c->h, &c->rect); continue; }
        }
        try {
            auto access = c->frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
            winrt::com_ptr<IDXGISurface> sf;
            winrt::check_hresult(access->GetInterface(IID_PPV_ARGS(sf.put())));
            auto cs = c->frame.ContentSize();
            if (c->mesa && g_papel) {
                if (c->fresh || c->preto < 0) {
                    int antes = c->preto;
                    c->preto = sf.try_as<ID3D11Texture2D>() ? (QuadroPreto(sf.as<ID3D11Texture2D>().get(), cs.Width, cs.Height) ? 1 : 0) : 0;
                    if (c->preto != antes && c->preto == 1) {
                        wchar_t cl[48] = {}; GetClassNameW(c->h, cl, 48);
                        Log(L"vidro real: a captura de %ls veio preta; vale o papel de parede", cl);
                    }
                }
                if (c->preto == 1 || g_fingeMesaPreta) { c->rect = Bounds(c->h); continue; }
            }
            winrt::com_ptr<ID2D1Bitmap1> bmp;
            auto bp = D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_NONE, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
            winrt::check_hresult(util->CreateBitmapFromDxgiSurface(sf.get(), &bp, bmp.put()));
            RECT wr; GetWindowRect(c->h, &wr);
            RECT at = wr;
            if (cs.Width != wr.right - wr.left || cs.Height != wr.bottom - wr.top) at = Bounds(c->h);
            float x = (float)(at.left - mon.left), y = (float)(at.top - mon.top);
            util->DrawBitmap(bmp.get(), D2D1::RectF(x, y, x + cs.Width, y + cs.Height), 1, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                             D2D1::RectF(0, 0, (float)cs.Width, (float)cs.Height));
            keep.push_back(bmp);
            c->rect = wr;
        } catch (...) {}
    }
    util->PopAxisAlignedClip();
    }
    for (auto& c : caps) c->fresh = false;
    HRESULT hr = util->EndDraw();
    util->SetTarget(nullptr);
    {
        static DWORD vazio = 0;
        if (!keep.empty()) { vazio = 0; capJaFuncionou = true; }
        else if (g_papel && !appRecusada) vazio = 0;
        else if (!vazio) vazio = GetTickCount();
        else if (GetTickCount() - vazio > 3000 && !capJaFuncionou) semCaptura = true;
    }
    static size_t lastN = (size_t)-1;
    if (caps.size() != lastN || FAILED(hr)) {
        lastN = caps.size();
        Log(L"vidro real: fundo com %zu janelas (%zu com quadro, desenho 0x%08X)", lastN, keep.size(), (unsigned)hr);
    }
}

void CALLBACK OnWinChange(HWINEVENTHOOK, DWORD ev, HWND h, LONG obj, LONG child, DWORD, DWORD) {
    if (!active || !h) return;
    if (ev != EVENT_SYSTEM_FOREGROUND && (obj != OBJID_WINDOW || child != CHILDID_SELF || GetAncestor(h, GA_ROOT) != h)) return;
    if (!posted.exchange(true)) PostMessageW(msgWnd, WM_RG_FRAME, 0, 0);
}

void SaveTex(ID3D11Texture2D* src, UINT w, UINT h, const std::wstring& path) {
    D3D11_TEXTURE2D_DESC d{}; src->GetDesc(&d);
    d.Usage = D3D11_USAGE_STAGING; d.BindFlags = 0; d.CPUAccessFlags = D3D11_CPU_ACCESS_READ; d.MiscFlags = 0;
    winrt::com_ptr<ID3D11Texture2D> st;
    if (FAILED(d3d->CreateTexture2D(&d, nullptr, st.put()))) return;
    ctx->CopyResource(st.get(), src);
    D3D11_MAPPED_SUBRESOURCE ms{};
    if (FAILED(ctx->Map(st.get(), 0, D3D11_MAP_READ, 0, &ms))) return;
    w = std::min(w, d.Width); h = std::min(h, d.Height);
    BITMAPFILEHEADER fh{}; BITMAPINFOHEADER ih{ sizeof(ih), (LONG)w, -(LONG)h, 1, 32, BI_RGB };
    fh.bfType = 0x4D42; fh.bfOffBits = sizeof(fh) + sizeof(ih); fh.bfSize = fh.bfOffBits + w * h * 4;
    FILE* f = nullptr;
    if (!_wfopen_s(&f, path.c_str(), L"wb") && f) {
        fwrite(&fh, sizeof(fh), 1, f); fwrite(&ih, sizeof(ih), 1, f);
        for (UINT y = 0; y < h; y++) fwrite((BYTE*)ms.pData + (size_t)y * ms.RowPitch, 4, w, f);
        fclose(f);
    }
    ctx->Unmap(st.get(), 0);
}

void Dump() {
    wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
    std::wstring dir = exe; dir = dir.substr(0, dir.find_last_of(L'\\'));
    if (tex) SaveTex(tex, texW, texH, dir + L"\\vidro-fundo.bmp");
    FILE* lf = nullptr; _wfopen_s(&lf, (dir + L"\\vidro-lista.txt").c_str(), L"w, ccs=UTF-8");
    int i = 0;
    for (auto& c : caps) {
        wchar_t cl[64] = {}; GetClassNameW(c->h, cl, 64);
        RECT wr; GetWindowRect(c->h, &wr);
        std::lock_guard<std::mutex> lk(c->m);
        int fw = 0, fh = 0;
        if (c->frame) {
            try {
                auto cs = c->frame.ContentSize(); fw = cs.Width; fh = cs.Height;
                auto access = c->frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
                winrt::com_ptr<ID3D11Texture2D> t;
                if (SUCCEEDED(access->GetInterface(IID_PPV_ARGS(t.put())))) SaveTex(t.get(), fw, fh, dir + L"\\vidro-" + std::to_wstring(i) + L".bmp");
            } catch (...) {}
        }
        if (lf) fwprintf(lf, L"%d %ls %ld,%ld-%ld,%ld quadro %dx%d\n", i, cl, wr.left, wr.top, wr.right, wr.bottom, fw, fh);
        i++;
    }
    if (lf) fclose(lf);
    Log(L"vidro real: diagnóstico gravado (%d janelas)", i);
}

void Poll(bool refresh) {
    static HWINEVENTHOOK fg = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, OnWinChange, 0, 0, WINEVENT_OUTOFCONTEXT);
    static HWINEVENTHOOK ch = SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER, nullptr, OnWinChange, 0, 0, WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    static bool mv = (jogo::GanchoPosicao(OnWinChange, WINEVENT_OUTOFCONTEXT | shell::SemProprio()), true);
    (void)fg; (void)ch; (void)mv;
    if (g_busy) { capDirty = true; return; }
    g_busy = true;
    struct Done { ~Done() { g_busy = false; } } done;
    double t0 = anim::Now();
    if (refresh) RefreshWindows();
    {
        for (auto& a : GlassAreas()) if (!Inside(a, composed)) { capDirty = true; allDirty = true; break; }
    }
    bool go = capDirty.exchange(false);
    if (!go && frameDirty && anim::Now() - lastFrameCompose >= 15) go = true;
    if (!go) return;
    frameDirty = false;
    lastFrameCompose = anim::Now();
    st_composes++;
    Compose();
    for (auto& [hh, e] : g_entries) {
        if (!e.real || !IsWindowVisible(e.hwnd)) continue;
        RECT r; GetWindowRect(e.hwnd, &r);
        OffsetRect(&r, -mon.left, -mon.top);
        bool d = false;
        for (auto& a : lastDirty) { RECT x; if (IntersectRect(&x, &r, &a)) { d = true; break; } }
        if (d) Redraw(e);
    }
    static int slow = 0;
    double ms = anim::Now() - t0;
    st_msSoma += ms; st_msMax = std::max(st_msMax, ms);
    if (ms > 12 && slow++ < 20) Log(L"vidro real: montagem lenta, %.1f ms", ms);
}

bool Init() {
    if (ok) return true;
    if (tried && GetTickCount() - lastTry < 10000) return false;
    tried = true; lastTry = GetTickCount();
    try {
        if (!wgc::GraphicsCaptureSession::IsSupported()) { Log(L"vidro real: captura de janelas indisponível"); return false; }
        if (!d3d) {
            HRESULT hr = gpu::CriarNaTela(D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, &d3d, &ctx);
            if (FAILED(hr)) { Log(L"vidro real: D3D11 0x%08X", (unsigned)hr); return false; }
            if (ID3D11Multithread* mt = nullptr; SUCCEEDED(d3d->QueryInterface(IID_PPV_ARGS(&mt)))) { mt->SetMultithreadProtected(TRUE); mt->Release(); }
            winrt::com_ptr<IDXGIDevice> dx; d3d->QueryInterface(IID_PPV_ARGS(dx.put()));
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1), nullptr, (void**)&fac);
            winrt::check_hresult(fac->CreateDevice(dx.get(), &d2d));
            winrt::check_hresult(d2d->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &util));
            auto ci = g_comp.as<ABI::Windows::UI::Composition::ICompositorInterop>();
            winrt::check_hresult(ci->CreateGraphicsDevice(d2d, reinterpret_cast<ABI::Windows::UI::Composition::ICompositionGraphicsDevice**>(winrt::put_abi(gfx))));
            winrt::com_ptr<::IInspectable> insp;
            winrt::check_hresult(CreateDirect3D11DeviceFromDXGIDevice(dx.get(), insp.put()));
            wdev = insp.as<wd3::IDirect3DDevice>();
            const UINT N = 128;
            std::vector<UINT32> px(N * N);
            std::mt19937 rnd(7);
            for (auto& p : px) { BYTE v = (BYTE)(rnd() & 255); p = 0xFF000000u | (v << 16) | (v << 8) | v; }
            util->CreateBitmap(D2D1::SizeU(N, N), px.data(), N * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &noise);
            WNDCLASSW wc{}; wc.lpfnWndProc = MsgProc; wc.hInstance = GetModuleHandleW(nullptr); wc.lpszClassName = L"ShellVidroMsg";
            RegisterClassW(&wc);
            msgWnd = CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"ShellVidroMsg", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, wc.hInstance, nullptr);
        }
        HMONITOR hm = MonitorFromPoint({ 0, 0 }, MONITOR_DEFAULTTOPRIMARY);
        MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(hm, &mi); mon = mi.rcMonitor;
        texW = mon.right - mon.left; texH = mon.bottom - mon.top;
        D3D11_TEXTURE2D_DESC nd{};
        nd.Width = texW; nd.Height = texH; nd.MipLevels = 1; nd.ArraySize = 1; nd.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        nd.SampleDesc.Count = 1; nd.Usage = D3D11_USAGE_DEFAULT; nd.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET;
        winrt::check_hresult(d3d->CreateTexture2D(&nd, nullptr, &tex));
        winrt::com_ptr<IDXGISurface> sf; tex->QueryInterface(IID_PPV_ARGS(sf.put()));
        auto bp = D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_NONE, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE));
        winrt::check_hresult(util->CreateBitmapFromDxgiSurface(sf.get(), &bp, &screen));
        auto tp = D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_TARGET, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED));
        winrt::check_hresult(util->CreateBitmapFromDxgiSurface(sf.get(), &tp, &target));
        ok = true;
        Log(L"vidro real: pronto (montado pelas janelas, %ux%u)", texW, texH);
    } catch (winrt::hresult_error const& e) {
        Log(L"vidro real: indisponível (0x%08X %ls)", (unsigned)e.code(), e.message().c_str());
        ok = false;
    } catch (...) { ok = false; }
    return ok;
}

bool semCaptura = false;
void SetActive(bool on) {
    if (on && semCaptura) return;
    if (on && !Init()) return;
    if (!ok || on == active) return;
    active = on;
    try {
        if (on) { SetTimer(msgWnd, T_RG, 250, nullptr); SetTimer(msgWnd, T_RG + 1, 16, nullptr); }
        else { KillTimer(msgWnd, T_RG); KillTimer(msgWnd, T_RG + 1); StopCaps(); }
    } catch (...) {}
    ApplyAffinity();
    Log(L"vidro real: %ls", on ? L"ligado" : L"desligado");
    for (auto& [hh, e] : g_entries) { try { Apply(e); } catch (...) {} }
}

float SnellAt(float t) {
    static float lut[257];
    static bool init = false;
    if (!init) {
        const float n = 1.5f, SLOPE = 2.5f;
        float mx = 0;
        for (int i = 0; i <= 256; i++) {
            float x = std::max(i / 256.f, 1e-4f);
            float u = 1 - x;
            float slope = u * u * u / std::pow(std::max(1e-6f, 1 - u * u * u * u), 0.75f) * SLOPE;
            float th = std::atan(slope);
            float tr = std::asin(std::sin(th) / n);
            lut[i] = std::tan(th - tr);
            mx = std::max(mx, lut[i]);
        }
        for (auto& v : lut) v = mx > 0 ? v / mx : 0;
        init = true;
    }
    float f = std::clamp(t, 0.f, 1.f) * 256;
    int i = std::min(255, (int)f);
    return lut[i] + (lut[i + 1] - lut[i]) * (f - i);
}

std::map<std::wstring, ID2D1Bitmap*> specs;
ID2D1Bitmap* SpecFor(int w, int h, float rad, float px, bool dark) {
    wchar_t key[96];
    swprintf_s(key, L"%d|%d|%.1f|%.2f|%d", w, h, rad, px, (int)dark);
    auto it = specs.find(key);
    if (it != specs.end()) return it->second;
    if (specs.size() > 48) { for (auto& [k, b] : specs) if (b) b->Release(); specs.clear(); }
    std::vector<UINT32> out((size_t)w * h);
    float hx = w / 2.f, hy = h / 2.f, r = std::min({ rad, hx, hy });
    float band = std::clamp(std::min(w, h) * 0.08f, 2 * px, 6 * px);
    const float Lx = 0.f, Ly = -1.f;
    float gain = dark ? 0.80f : 0.85f;
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            float px_ = x + 0.5f - hx, py = y + 0.5f - hy;
            float ax = std::fabs(px_), ay = std::fabs(py);
            float qx = ax - (hx - r), qy = ay - (hy - r);
            float sdf, nx, ny;
            if (qx > 0 && qy > 0) {
                float l = std::sqrt(qx * qx + qy * qy);
                sdf = l - r;
                nx = l > 0 ? qx / l : 0.7071f; ny = l > 0 ? qy / l : 0.7071f;
            } else if (qx > qy) { sdf = qx - r; nx = 1; ny = 0; }
            else { sdf = qy - r; nx = 0; ny = 1; }
            if (px_ < 0) nx = -nx;
            if (py < 0) ny = -ny;
            float cov = std::clamp(0.5f - sdf, 0.f, 1.f);
            if (cov <= 0) continue;
            float d = std::max(0.f, -sdf);
            if (d > band) continue;
            float soft = 1 - d / band; soft *= soft * soft;
            float edge = 0.8f * std::exp(-d / (0.55f * px)) + 0.16f * soft;
            float a = nx * Lx + ny * Ly;
            float ang = 0.04f + 0.85f * std::pow(std::max(a, 0.f), 2.f) + 1.0f * std::pow(std::max(-a, 0.f), 2.f);
            float al = std::clamp(cov * edge * ang * gain, 0.f, 1.f);
            BYTE v = (BYTE)std::lround(al * 255);
            out[(size_t)y * w + x] = ((UINT32)v << 24) | ((UINT32)v << 16) | ((UINT32)v << 8) | v;
        }
    }
    ID2D1Bitmap* b = nullptr;
    util->CreateBitmap(D2D1::SizeU(w, h), out.data(), w * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &b);
    specs[key] = b;
    return b;
}

ID2D1Bitmap* MapFor(int w, int h, float rad, float bezel, float dmax, float scale) {
    wchar_t key[96];
    swprintf_s(key, L"%d|%d|%.1f|%.1f|%.1f", w, h, rad, bezel, dmax);
    auto it = maps.find(key);
    if (it != maps.end()) return it->second;
    if (maps.size() > 64) { for (auto& [k, b] : maps) if (b) b->Release(); maps.clear(); }
    std::vector<UINT32> px((size_t)w * h);
    float hx = w / 2.f, hy = h / 2.f, r = std::min({ rad, hx, hy });
    for (int y = 0; y < h; y++) {
        for (int x = 0; x < w; x++) {
            float px_ = x + 0.5f - hx, py = y + 0.5f - hy;
            float ax = std::fabs(px_), ay = std::fabs(py);
            float qx = ax - (hx - r), qy = ay - (hy - r);
            float sdf, nx, ny;
            if (qx > 0 && qy > 0) {
                float l = std::sqrt(qx * qx + qy * qy);
                sdf = l - r;
                nx = l > 0 ? qx / l : 0.7071f; ny = l > 0 ? qy / l : 0.7071f;
            } else if (qx > qy) { sdf = qx - r; nx = 1; ny = 0; }
            else { sdf = qy - r; nx = 0; ny = 1; }
            if (px_ < 0) nx = -nx;
            if (py < 0) ny = -ny;
            float t = std::clamp(-sdf / bezel, 0.f, 1.f);
            float mag = dmax * SnellAt(t);
            float dx = -nx * mag, dy = -ny * mag;
            BYTE R = (BYTE)std::clamp((int)std::lround((0.5f + dx / scale) * 255), 0, 255);
            BYTE G = (BYTE)std::clamp((int)std::lround((0.5f + dy / scale) * 255), 0, 255);
            px[(size_t)y * w + x] = 0xFF000000u | (R << 16) | (G << 8) | 128;
        }
    }
    ID2D1Bitmap* b = nullptr;
    util->CreateBitmap(D2D1::SizeU(w, h), px.data(), w * 4, D2D1::BitmapProperties(D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED)), &b);
    maps[key] = b;
    return b;
}

struct FxCache { ID2D1DeviceContext* dc = nullptr; ID2D1Effect* e[10]{}; } g_fx;
ID2D1Effect* Fx(ID2D1DeviceContext* dc, int i, REFCLSID id) {
    if (g_fx.dc != dc) {
        for (auto& e : g_fx.e) if (e) { e->Release(); e = nullptr; }
        if (g_fx.dc) g_fx.dc->Release();
        g_fx.dc = dc; dc->AddRef();
    }
    if (!g_fx.e[i]) dc->CreateEffect(id, &g_fx.e[i]);
    return g_fx.e[i];
}

void DrawPiece(ID2D1DeviceContext* dc, float ox, float oy, float sx, float sy, float w, float h, float rad, float px, D2D1_COLOR_F tint, bool withTint, float minFrost = 0) {
    const auto& st = g_style;
    float k = std::clamp(st.refraction, 0.f, 1.f);
    float H = std::min(w, h);
    float bezel = std::clamp(H * 0.25f, 4 * px, 20 * px);
    float dmax = std::min(H * 0.8f, 60 * px) * (0.4f + 1.0f * k);
    float scale = 2 * dmax + 2;
    float sigma = std::max(0.6f + 11.f * st.tintK, minFrost) * px;
    float m = 3 * sigma + dmax + 2;
    ID2D1Effect *crop = Fx(dc, 0, CLSID_D2D1Crop), *blur = Fx(dc, 1, CLSID_D2D1GaussianBlur), *sat = Fx(dc, 2, CLSID_D2D1Saturation),
                *disp = Fx(dc, 3, CLSID_D2D1DisplacementMap), *mapT = Fx(dc, 4, CLSID_D2D12DAffineTransform);
    const int STEP = 32;
    int mw = (int)std::ceil(w), mh = (int)std::ceil(h);
    int qw = mw > 2 * STEP ? (mw + STEP - 1) / STEP * STEP : mw, qh = mh > 2 * STEP ? (mh + STEP - 1) / STEP * STEP : mh;
    ID2D1Bitmap* map = MapFor(qw, qh, rad, bezel, dmax, scale);
    if (crop && blur && sat && disp && mapT && map) {
        crop->SetInput(0, screen);
        crop->SetValue(D2D1_CROP_PROP_RECT, D2D1::Vector4F(sx - m, sy - m, sx + w + m, sy + h + m));
        crop->SetValue(D2D1_CROP_PROP_BORDER_MODE, D2D1_BORDER_MODE_HARD);
        blur->SetInputEffect(0, crop);
        blur->SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, std::max(0.01f, sigma));
        blur->SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_BORDER_MODE_HARD);
        sat->SetInputEffect(0, blur);
        sat->SetValue(D2D1_SATURATION_PROP_SATURATION, 1.8f);
        mapT->SetInput(0, map);
        mapT->SetValue(D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX, D2D1::Matrix3x2F::Scale((float)mw / qw, (float)mh / qh) * D2D1::Matrix3x2F::Translation(sx, sy));
        disp->SetInputEffect(0, sat);
        disp->SetInputEffect(1, mapT);
        disp->SetValue(D2D1_DISPLACEMENTMAP_PROP_SCALE, scale);
        disp->SetValue(D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT, D2D1_CHANNEL_SELECTOR_R);
        disp->SetValue(D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT, D2D1_CHANNEL_SELECTOR_G);
        static int cromatico = -1;
        if (cromatico < 0) cromatico = shell::Setting(L"vidro_cromatico", L"1") != L"0";
        ID2D1Effect *d2 = cromatico ? Fx(dc, 5, CLSID_D2D1DisplacementMap) : nullptr, *d3 = cromatico ? Fx(dc, 6, CLSID_D2D1DisplacementMap) : nullptr,
                    *m1 = cromatico ? Fx(dc, 7, CLSID_D2D1ColorMatrix) : nullptr, *m2 = cromatico ? Fx(dc, 8, CLSID_D2D1ColorMatrix) : nullptr,
                    *m3 = cromatico ? Fx(dc, 9, CLSID_D2D1ColorMatrix) : nullptr;
        if (cromatico && d2 && d3 && m1 && m2 && m3) {
            const float K = 0.10f;
            ID2D1Effect* ds[3] = { disp, d2, d3 };
            float sc3[3] = { scale * (1 + K), scale, scale * (1 - K) };
            ID2D1Effect* ms[3] = { m1, m2, m3 };
            for (int k = 0; k < 3; k++) {
                if (k) {
                    ds[k]->SetInputEffect(0, sat);
                    ds[k]->SetInputEffect(1, mapT);
                    ds[k]->SetValue(D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT, D2D1_CHANNEL_SELECTOR_R);
                    ds[k]->SetValue(D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT, D2D1_CHANNEL_SELECTOR_G);
                }
                ds[k]->SetValue(D2D1_DISPLACEMENTMAP_PROP_SCALE, sc3[k]);
                D2D1_MATRIX_5X4_F cm{};
                if (k == 0) cm._11 = 1; else if (k == 1) cm._22 = 1; else cm._33 = 1;
                cm._44 = 1.f / 3.f;
                ms[k]->SetInputEffect(0, ds[k]);
                ms[k]->SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX, cm);
                ms[k]->SetValue(D2D1_COLORMATRIX_PROP_ALPHA_MODE, D2D1_COLORMATRIX_ALPHA_MODE_STRAIGHT);
                dc->DrawImage(ms[k], D2D1::Point2F(ox, oy), D2D1::RectF(sx, sy, sx + w, sy + h), D2D1_INTERPOLATION_MODE_LINEAR,
                              k == 0 ? D2D1_COMPOSITE_MODE_SOURCE_OVER : D2D1_COMPOSITE_MODE_PLUS);
            }
        } else dc->DrawImage(disp, D2D1::Point2F(ox, oy), D2D1::RectF(sx, sy, sx + w, sy + h), D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
    }
    if (withTint) {
        ID2D1SolidColorBrush* b = nullptr;
        D2D1_COLOR_F t = backdrop::AdjustTint(tint);
        if (minFrost > 0) t.a = std::max(t.a, tint.a * std::min(1.f, 0.70f + 0.6f * g_style.tintK));
        dc->CreateSolidColorBrush(t, &b);
        if (b) { dc->FillRectangle(D2D1::RectF(ox, oy, ox + w, oy + h), b); b->Release(); }
    }
    {
        ID2D1SolidColorBrush* v = nullptr;
        dc->CreateSolidColorBrush(D2D1::ColorF(1, 1, 1, 0.05f * std::min(1.f, 2 * g_style.tintK)), &v);
        if (v) { dc->FillRectangle(D2D1::RectF(ox, oy, ox + w, oy + h), v); v->Release(); }
    }
    if (noise) {
        ID2D1BitmapBrush* nb = nullptr;
        dc->CreateBitmapBrush(noise, D2D1::BitmapBrushProperties(D2D1_EXTEND_MODE_WRAP, D2D1_EXTEND_MODE_WRAP), D2D1::BrushProperties(0.025f), &nb);
        if (nb) { dc->FillRectangle(D2D1::RectF(ox, oy, ox + w, oy + h), nb); nb->Release(); }
    }
    if (ID2D1Bitmap* sp = withTint ? nullptr : SpecFor((int)std::ceil(w), (int)std::ceil(h), rad, px, ui::Dark()))
        dc->DrawBitmap(sp, D2D1::RectF(ox, oy, ox + std::ceil(w), oy + std::ceil(h)), 1, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
}

void Redraw(Entry& e) {
    st_redraws++;
    if (!active || !screen || !e.surf) return;
    if (CoveredByFullscreen(e.hwnd)) return;
    if (!g_busy && IsWindowVisible(e.hwnd) && !Composed(e.hwnd)) { capDirty = true; allDirty = true; Poll(); return; }
    RECT r; GetWindowRect(e.hwnd, &r);
    e.lastRect = r;
    float px = GetDpiForWindow(e.hwnd) / 96.f;
    if (px <= 0) px = 1;
    auto si = e.surf.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>();
    ID2D1DeviceContext* dc = nullptr;
    POINT off{};
    if (FAILED(si->BeginDraw(nullptr, __uuidof(ID2D1DeviceContext), (void**)&dc, &off)) || !dc) return;
    dc->Clear(D2D1::ColorF(0, 0, 0, 0));
    float wx = (float)(r.left - mon.left), wy = (float)(r.top - mon.top);
    if (e.pieces.empty()) {
        DrawPiece(dc, (float)off.x, (float)off.y, wx, wy, e.w, e.h, e.radius, px, e.tintIn, false);
    } else {
        ID2D1Factory* f = nullptr; dc->GetFactory(&f);
        for (auto& p : e.pieces) {
            float pw = p.r.right - p.r.left, ph = p.r.bottom - p.r.top;
            ID2D1Geometry* g = nullptr;
            if (p.goo) {
                std::vector<D2D1_ELLIPSE> cs = p.circ;
                for (auto& c : cs) { c.point.x += off.x; c.point.y += off.y; }
                g = vidro::Gosma(f, D2D1::RectF(off.x + p.cap.left, off.y + p.cap.top, off.x + p.cap.right, off.y + p.cap.bottom), p.capR, cs.data(), (int)cs.size(), p.broken);
            } else {
                ID2D1RoundedRectangleGeometry* rg = nullptr;
                f->CreateRoundedRectangleGeometry(D2D1::RoundedRect(D2D1::RectF(off.x + p.r.left, off.y + p.r.top, off.x + p.r.right, off.y + p.r.bottom), p.radius, p.radius), &rg);
                g = rg;
            }
            if (!g) continue;
            dc->PushLayer(D2D1::LayerParameters1(D2D1::InfiniteRect(), g, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE), nullptr);
            DrawPiece(dc, off.x + p.r.left, off.y + p.r.top, wx + p.r.left, wy + p.r.top, pw, ph, p.radius, px, e.pieceTint, true, e.pieceFrost);
            dc->PopLayer();
            g->Release();
        }
        if (f) f->Release();
    }
    dc->Release();
    si->EndDraw();
}

void Use(Entry& e, bool want) {
    want = want && ok && active;
    if (want && e.w >= 1 && e.h >= 1) {
        int W = (int)std::ceil(e.w), H = (int)std::ceil(e.h);
        try {
            if (!e.surf) {
                e.surf = gfx.CreateDrawingSurface({ (float)W, (float)H }, winrt::Windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized,
                                                  winrt::Windows::Graphics::DirectX::DirectXAlphaMode::Premultiplied);
                e.surfBrush = g_comp.CreateSurfaceBrush(e.surf);
                e.surfBrush.Stretch(wuc::CompositionStretch::None);
                e.surfBrush.HorizontalAlignmentRatio(0);
                e.surfBrush.VerticalAlignmentRatio(0);
                e.surfW = W; e.surfH = H;
            } else if (W > e.surfW || H > e.surfH) {
                int nw = std::max(W, e.surfW), nh = std::max(H, e.surfH);
                e.surf.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>()->Resize({ nw, nh });
                e.surfW = nw; e.surfH = nh;
            }
            e.blur.Brush(e.surfBrush);
            e.real = true;
            Redraw(e);
            return;
        } catch (...) {}
    }
    if (e.real && e.blur) {
        try { e.blur.Brush(backdrop::Liquid() && e.baseBrush ? e.baseBrush : e.hostBrush); } catch (...) {}
    }
    e.real = false;
}
}

}

const backdrop::Style& backdrop::Current() { return g_style; }
bool backdrop::Liquid() { return g_style.liquid && !g_style.reduce; }

void backdrop::Restart() {
    Log(L"vidro real: reiniciado pelo usuário (estava %ls%ls)", rg::active ? L"ligado" : L"desligado", rg::semCaptura ? L", desistido" : L"");
    rg::semCaptura = false;
    rg::capJaFuncionou = false;
    rg::capFailed.clear();
    rg::appRecusada = false;
    if (rg::active) rg::SetActive(false);
    Reload();
}

void backdrop::Reload() {
    Style s;
    s.liquid = shell::Setting(L"liquid_glass", L"0") == L"1";
    s.tinted = shell::Setting(L"liquid_estilo", L"nitido") == L"tingido";
    s.golden = s.liquid && shell::Setting(L"golden_gate", L"0") == L"1";
    s.leopard = !s.liquid && shell::Setting(L"leopard", L"0") == L"1";
    s.refraction = (float)_wtof(shell::Setting(L"liquid_refracao", L"0.6").c_str());
    s.reduce = shell::Setting(L"reduzir_transparencia", L"0") == L"1";
    s.tintK = (float)_wtof(shell::Setting(L"vidro_tinta", L"0.5").c_str());
    s.refraction = std::clamp(s.refraction, 0.f, 1.f);
    s.tintK = std::clamp(s.tintK, 0.f, 1.f);
    s.real = s.liquid && !s.reduce && shell::Setting(L"vidro_real", L"1") == L"1" && !rg::semCaptura;
    if (jogo::VidroPausado()) s.real = false;
    rg::g_semRitmo = shell::Setting(L"vidro_ritmo", L"1") == L"0";
    leve::Atualizar();
    bool leveMudou = g_leveFosco != leve::Ativo();
    g_leveFosco = leve::Ativo();
    if (g_leveFosco) s.real = false;
    {
        bool pedido = s.liquid && !s.reduce && shell::Setting(L"vidro_real", L"1") == L"1";
        static int ultimo = -1;
        int motivo = !pedido || s.real ? 0 : rg::semCaptura ? 1 : jogo::VidroPausado() ? 2 : 3;
        if (motivo != ultimo && motivo)
            Log(L"vidro real: ligado nos ajustes, mas fica fosco (%ls)",
                motivo == 1 ? L"a captura de janelas falhou nesta sessão" : motivo == 2 ? L"modo jogo" : L"modo leve ligado");
        ultimo = motivo;
    }
    {
        DWORD v = 1, n = sizeof(v);
        bool semTransp = RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                                      L"EnableTransparency", RRF_RT_REG_DWORD, nullptr, &v, &n) == ERROR_SUCCESS && v == 0;
        static int ultimoT = -1;
        if ((int)semTransp != ultimoT && semTransp) Log(L"vidro: \"Efeitos de transparência\" do Windows está desligado: o fosco fica sólido");
        ultimoT = semTransp;
    }
    if (leveMudou && g_comp)
        for (auto& [h, e] : g_entries) if (e.liquidBuilt) { try { e.baseBrush = MakeFrost(); } catch (...) {} }
    g_style = s;
    if (g_comp) rg::SetActive(s.real);
    ctxmenu::Glass mg;
    mg.liquid = s.liquid && !s.reduce;
    mg.golden = s.golden;
    mg.leopard = s.leopard;
    mg.alpha = [](float a) {
        const auto& st = g_style;
        if (st.tintK < 0.5f) a *= 0.25f + 1.5f * st.tintK;
        else a += (1 - a) * (st.tintK - 0.5f) * 1.4f;
        if (st.reduce) return std::max(a, 0.97f);
        if (st.liquid) a = st.tinted ? a + (1 - a) * 0.3f : a * 0.72f;
        return std::clamp(a, 0.f, 1.f);
    };
    ctxmenu::SetGlass(mg);
    for (auto& [h, e] : g_entries) {
        try { Apply(e); }
        catch (winrt::hresult_error const& x) { Log(L"vidro: erro ao reaplicar (0x%08X %ls)", (unsigned)x.code(), x.message().c_str()); }
        catch (...) { Log(L"vidro: erro ao reaplicar"); }
    }
    Log(L"vidro: liquid=%d estilo=%ls refração=%.2f reduzir=%d tinta=%.2f real=%d (%d janelas)", (int)s.liquid, s.tinted ? L"tingido" : L"nítido",
        s.refraction, (int)s.reduce, s.tintK, (int)s.real, (int)g_entries.size());
}

float backdrop::AdjustAlpha(float a) {
    const auto& st = g_style;
    if (a <= 0.001f) return 0.f;
    if (st.tintK < 0.5f) a *= 2 * st.tintK;
    else a += (1 - a) * (st.tintK - 0.5f) * 1.4f;
    if (st.reduce) return shell::Setting(L"liquid_glass", L"0") == L"1" ? 1.f : std::max(a, 0.94f);
    if (st.liquid && st.tinted) a = a + (1 - a) * 0.25f;

    return std::clamp(a, 0.f, 1.f);
}

D2D1_COLOR_F backdrop::AdjustTint(D2D1_COLOR_F c) {
    c.a = AdjustAlpha(c.a);
    return c;
}

bool backdrop::Attach(HWND h) {
    try {
        if (!g_comp) {
            DispatcherQueueOptions o{ sizeof(o), DQTYPE_THREAD_CURRENT, DQTAT_COM_NONE };
            winrt::check_hresult(CreateDispatcherQueueController(o,
                reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(winrt::put_abi(g_dq))));
            g_comp = wuc::Compositor();
        }
        BOOL on = TRUE;
        DwmSetWindowAttribute(h, 17  , &on, sizeof(on));
        Entry e;
        e.hwnd = h;
        auto interop = g_comp.as<abi::ICompositorDesktopInterop>();
        winrt::check_hresult(interop->CreateDesktopWindowTarget(h, FALSE,
            reinterpret_cast<abi::IDesktopWindowTarget**>(winrt::put_abi(e.target))));
        e.root = g_comp.CreateContainerVisual();
        e.root.RelativeSizeAdjustment({ 1, 1 });
        e.blur = g_comp.CreateSpriteVisual();
        e.blur.RelativeSizeAdjustment({ 1, 1 });
        e.hostBrush = g_comp.CreateHostBackdropBrush();
        e.blur.Brush(e.hostBrush);

        e.tint = g_comp.CreateSpriteVisual();
        e.tint.RelativeSizeAdjustment({ 1, 1 });
        e.tintBrush = g_comp.CreateColorBrush();
        e.tint.Brush(e.tintBrush);
        e.root.Children().InsertAtTop(e.blur);
        e.root.Children().InsertAtTop(e.tint);
        e.geo = g_comp.CreateRoundedRectangleGeometry();
        e.root.Clip(g_comp.CreateGeometricClip(e.geo));
        e.target.Root(e.root);
        g_entries[h] = e;
        if (g_style.real && !rg::active) rg::SetActive(true);
        return true;
    } catch (...) {
        return false;
    }
}

namespace { wuc::CompositionGraphicsDevice g_contentGfx{ nullptr }; }

ID2D1DeviceContext* backdrop::ContentBegin(HWND h, int wpx, int hpx, float scale) {
    auto it = g_entries.find(h);
    if (it == g_entries.end() || !g_comp || wpx < 1 || hpx < 1) return nullptr;
    auto& e = it->second;
    try {
        if (!g_contentGfx) {
            ID2D1DeviceContext* ui0 = ui::Gpu();
            if (!ui0) return nullptr;
            ID2D1Device* dev = nullptr;
            ui0->GetDevice(&dev);
            if (!dev) return nullptr;
            auto ci = g_comp.as<ABI::Windows::UI::Composition::ICompositorInterop>();
            HRESULT hr = ci->CreateGraphicsDevice(dev, reinterpret_cast<ABI::Windows::UI::Composition::ICompositionGraphicsDevice**>(winrt::put_abi(g_contentGfx)));
            dev->Release();
            winrt::check_hresult(hr);
        }
        if (!e.content) {
            e.content = g_comp.CreateSpriteVisual();
            e.root.Children().InsertAtTop(e.content);
        }
        if (!e.contentSurf) {
            e.contentSurf = g_contentGfx.CreateDrawingSurface({ (float)wpx, (float)hpx }, winrt::Windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized,
                                                               winrt::Windows::Graphics::DirectX::DirectXAlphaMode::Premultiplied);
            auto b = g_comp.CreateSurfaceBrush(e.contentSurf);
            b.Stretch(wuc::CompositionStretch::None);
            b.HorizontalAlignmentRatio(0);
            b.VerticalAlignmentRatio(0);
            e.content.Brush(b);
            e.contentW = wpx; e.contentH = hpx;
        } else if (wpx > e.contentW || hpx > e.contentH) {
            e.contentW = std::max(wpx, e.contentW); e.contentH = std::max(hpx, e.contentH);
            e.contentSurf.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>()->Resize({ e.contentW, e.contentH });
        }
        e.content.Size({ (float)e.contentW, (float)e.contentH });
        auto si = e.contentSurf.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>();
        ID2D1DeviceContext* dc = nullptr;
        POINT off{};
        winrt::check_hresult(si->BeginDraw(nullptr, __uuidof(ID2D1DeviceContext), (void**)&dc, &off));
        dc->SetDpi(96 * scale, 96 * scale);
        dc->SetTransform(D2D1::Matrix3x2F::Translation(off.x / scale, off.y / scale));
        dc->Clear(D2D1::ColorF(0, 0, 0, 0));
        dc->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        e.contentDc = dc;
        return dc;
    } catch (winrt::hresult_error const& ex) {
        static int n;
        if (n++ < 3) Log(L"vidro: conteúdo junto indisponível (0x%08X %ls)", (unsigned)ex.code(), ex.message().c_str());
    } catch (...) {}
    return nullptr;
}

void backdrop::ContentEnd(HWND h) {
    auto it = g_entries.find(h);
    if (it == g_entries.end() || !it->second.contentSurf) return;
    try { it->second.contentSurf.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>()->EndDraw(); } catch (...) {}
    if (it->second.contentDc) { it->second.contentDc->Release(); it->second.contentDc = nullptr; }
}

void backdrop::Fade(HWND h, float opacity, float scale, float cx, float cy) {
    auto it = g_entries.find(h);
    if (it == g_entries.end()) return;
    auto& e = it->second;
    try { e.root.StopAnimation(L"Opacity"); e.root.StopAnimation(L"Scale"); } catch (...) {}
    e.root.Opacity(std::clamp(opacity, 0.f, 1.f));
    e.root.CenterPoint({ cx, cy, 0 });
    e.root.Scale({ scale, scale, 1 });
}

void backdrop::FadeAnim(HWND h, float cx, float cy, const std::vector<float>& escala, const std::vector<float>& opac, float passoMs) {
    auto it = g_entries.find(h);
    if (it == g_entries.end() || escala.size() < 2 || opac.size() < 2) return;
    auto& e = it->second;
    try {
        e.root.CenterPoint({ cx, cy, 0 });
        auto lin = g_comp.CreateLinearEasingFunction();
        auto o = g_comp.CreateScalarKeyFrameAnimation();
        auto sv = g_comp.CreateVector3KeyFrameAnimation();
        size_t n = std::min(escala.size(), opac.size());
        for (size_t i = 0; i < n; i++) {
            float p = (float)i / (float)(n - 1);
            o.InsertKeyFrame(p, std::clamp(opac[i], 0.f, 1.f), lin);
            sv.InsertKeyFrame(p, { escala[i], escala[i], 1 }, lin);
        }
        auto dur = std::chrono::milliseconds(std::max(1, (int)std::lround((n - 1) * passoMs)));
        o.Duration(dur); sv.Duration(dur);
        e.root.StartAnimation(L"Opacity", o);
        e.root.StartAnimation(L"Scale", sv);
    } catch (...) {
        Fade(h, opac.back(), escala.back(), cx, cy);
    }
}

void backdrop::FadeOutAnim(HWND h, int ms) {
    auto it = g_entries.find(h);
    if (it == g_entries.end()) return;
    try {
        auto a = g_comp.CreateScalarKeyFrameAnimation();
        a.InsertKeyFrame(1.f, 0.f, g_comp.CreateCubicBezierEasingFunction({ 0.3f, 0.f }, { 0.6f, 1.f }));
        a.Duration(std::chrono::milliseconds(std::max(1, ms)));
        it->second.root.StartAnimation(L"Opacity", a);
    } catch (...) {
        it->second.root.Opacity(0);
    }
}

void backdrop::Set(HWND h, float w, float hgt, float radius, D2D1_COLOR_F tint) {
    auto it = g_entries.find(h);
    if (it == g_entries.end()) return;
    auto& e = it->second;
    bool same = e.hasSet && e.w == w && e.h == hgt && e.radius == radius && !memcmp(&e.tintIn, &tint, sizeof(tint));
    if (same) {
        if (e.real) try { rg::Redraw(e); } catch (...) {}
        return;
    }
    e.pieces.clear();

    bool sizeOnly = e.hasSet && !memcmp(&e.tintIn, &tint, sizeof(tint)) && e.radius == radius;
    e.w = w; e.h = hgt; e.radius = radius; e.tintIn = tint; e.hasSet = true;
    try {
        if (sizeOnly && !(g_style.liquid && !g_style.reduce)) {
            e.geo.Size({ w, hgt });
            return;
        }
        Apply(e);
    } catch (...) {}
}

#include "vidro_wuc.h"

winrt::Windows::UI::Composition::Compositor backdrop::Compositor() { return g_comp; }

winrt::Windows::UI::Composition::CompositionBrush backdrop::Frost() {
    if (!g_comp) return nullptr;
    return MakeFrost();
}

winrt::Windows::UI::Composition::CompositionBrush backdrop::FrostFor(winrt::Windows::UI::Composition::Compositor const& c) {
    static std::map<void*, wuc::CompositionEffectFactory> fx;
    if (!c) return nullptr;
    try {
        auto it = fx.find(winrt::get_abi(c));
        if (it == fx.end())
            it = fx.emplace(winrt::get_abi(c), c.CreateEffectFactory(winrt::make<SatFx>(winrt::make<BlurFx>(wuc::CompositionEffectSourceParameter(L"fundo"))))).first;
        auto f = it->second;
        auto b = f.CreateBrush();
        b.SetSourceParameter(L"fundo", c.CreateHostBackdropBrush());
        return b;
    } catch (winrt::hresult_error const& e) {
        Log(L"liquid glass: fosco indisponível neste compositor (0x%08X %ls)", (unsigned)e.code(), e.message().c_str());
    } catch (...) {}
    return c.CreateHostBackdropBrush();
}

bool backdrop::Real() { return g_style.real && rg::active; }

void backdrop::Detach(HWND h) {
    auto it = g_entries.find(h);
    if (it == g_entries.end()) return;
    try { it->second.target = nullptr; } catch (...) {}
    g_entries.erase(it);
}

void backdrop::AfterCommit(HWND to, UINT msg) {
    try {
        if (g_comp) {
            g_comp.RequestCommitAsync().Completed([to, msg](auto&&, auto&&) { PostMessageW(to, msg, 0, 0); });
            return;
        }
    } catch (...) {}
    PostMessageW(to, msg, 0, 0);
}

void backdrop::CaptureVisible(bool show) {
    rg::showInCapture = show;
    rg::ApplyAffinity();
    DwmFlush();
}

void backdrop::SetPieces(HWND h, float w, float hgt, const std::vector<Piece>& pieces, D2D1_COLOR_F tint, float minFrost) {
    auto it = g_entries.find(h);
    if (it == g_entries.end()) return;
    auto& e = it->second;
    bool same = e.hasSet && e.w == w && e.h == hgt && e.pieces.size() == pieces.size() && !memcmp(&e.pieceTint, &tint, sizeof(tint)) &&
                std::equal(pieces.begin(), pieces.end(), e.pieces.begin(), [](const Piece& a, const Piece& b) {
                    return !memcmp(&a.r, &b.r, sizeof(a.r)) && a.radius == b.radius && a.goo == b.goo && !memcmp(&a.cap, &b.cap, sizeof(a.cap)) &&
                           a.capR == b.capR && a.broken == b.broken && a.circ.size() == b.circ.size() &&
                           (a.circ.empty() || !memcmp(a.circ.data(), b.circ.data(), a.circ.size() * sizeof(D2D1_ELLIPSE)));
                });
    if (same) {
        if (e.real) try { rg::Redraw(e); } catch (...) {}
        return;
    }
    e.w = w; e.h = hgt; e.radius = 0; e.tintIn = D2D1::ColorF(0, 0, 0, 0); e.hasSet = true;
    e.pieces = pieces;
    e.pieceTint = tint;
    e.pieceFrost = minFrost;
    try { Apply(e); } catch (...) {}
}

ID3D11Device* BackdropD3D() { return rg::d3d; }
