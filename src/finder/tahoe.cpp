#include "finder.h"
#include "../comum/squircle.h"
#include <dwmapi.h>
#include <shlobj.h>
#include <wincodec.h>
#include <DispatcherQueue.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.Composition.Desktop.h>
#include <windows.ui.composition.interop.h>
#include <windows.graphics.effects.interop.h>
#include <winrt/Windows.Graphics.Effects.h>
#include <d2d1effects.h>
#include <map>

#pragma comment(lib, "windowsapp.lib")
#pragma comment(lib, "CoreMessaging.lib")
#pragma comment(lib, "dxguid.lib")

namespace wuc = winrt::Windows::UI::Composition;
namespace abi = ABI::Windows::UI::Composition::Desktop;

namespace {
namespace abifx = ABI::Windows::Graphics::Effects;
using winrt::Windows::Graphics::Effects::IGraphicsEffect;
using winrt::Windows::Graphics::Effects::IGraphicsEffectSource;
struct Fx : winrt::implements<Fx, IGraphicsEffect, IGraphicsEffectSource, abifx::IGraphicsEffectD2D1Interop> {
    winrt::hstring name;
    GUID id;
    std::vector<std::pair<UINT, winrt::Windows::Foundation::IInspectable>> props;
    IGraphicsEffectSource src{ nullptr };
    Fx(const wchar_t* n, GUID g, IGraphicsEffectSource s) : name(n), id(g), src(std::move(s)) {}
    winrt::hstring Name() { return name; }
    void Name(winrt::hstring const& n) { name = n; }
    HRESULT __stdcall GetEffectId(GUID* g) noexcept override { *g = id; return S_OK; }
    HRESULT __stdcall GetNamedPropertyMapping(LPCWSTR, UINT*, abifx::GRAPHICS_EFFECT_PROPERTY_MAPPING*) noexcept override { return E_INVALIDARG; }
    HRESULT __stdcall GetPropertyCount(UINT* c) noexcept override { *c = (UINT)props.size(); return S_OK; }
    HRESULT __stdcall GetProperty(UINT i, ABI::Windows::Foundation::IPropertyValue** v) noexcept override {
        for (auto& [k, val] : props) if (k == i) { *v = val.as<ABI::Windows::Foundation::IPropertyValue>().detach(); return S_OK; }
        return E_INVALIDARG;
    }
    HRESULT __stdcall GetSource(UINT i, abifx::IGraphicsEffectSource** s) noexcept override {
        if (i != 0 || !src) return E_INVALIDARG;
        src.as<abifx::IGraphicsEffectSource>().copy_to(s);
        return S_OK;
    }
    HRESULT __stdcall GetSourceCount(UINT* c) noexcept override { *c = 1; return S_OK; }
};

bool g_on = false, g_reduce = false, g_tint = true, g_golden = false, g_leopard = false;
int g_folderColor = -1;
std::wstring g_accent = L"azul";
FILETIME g_stamp{};
bool g_read = false;

struct Win {
    wuc::Desktop::DesktopWindowTarget target{ nullptr };
    wuc::ContainerVisual root{ nullptr };
    wuc::CompositionRoundedRectangleGeometry geo{ nullptr };
    wuc::CompositionColorBrush tint{ nullptr };
};
winrt::Windows::System::DispatcherQueueController g_dq{ nullptr };
wuc::Compositor g_comp{ nullptr };
std::map<HWND, Win> g_wins;

std::wstring Path() {
    PWSTR p = nullptr;
    std::wstring f;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &p))) { f = std::wstring(p) + L"\\Shell\\ajustes.txt"; CoTaskMemFree(p); }
    return f;
}

bool ReadOn() {
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, Path().c_str(), L"r, ccs=UTF-8") || !fp) return false;
    bool liquid = false, reduce = false, golden = false, leo = false;
    int folder = -1;
    wchar_t line[512];
    while (fgetws(line, 512, fp)) {
        std::wstring s = line;
        while (!s.empty() && (s.back() == L'\n' || s.back() == L'\r' || s.back() == L' ')) s.pop_back();
        if (s == L"liquid_glass=1") liquid = true;
        if (s == L"reduzir_transparencia=1") reduce = true;
        if (s == L"golden_gate=1") golden = true;
        if (s == L"leopard=1") leo = true;
        if (s.rfind(L"cor_pastas=", 0) == 0) folder = _wtoi(s.c_str() + 11);
        if (s.rfind(L"destaque=", 0) == 0) g_accent = s.substr(9);
        if (s == L"tingir_janelas=0") g_tint = false;
        if (s == L"tingir_janelas=1") g_tint = true;
    }
    fclose(fp);
    g_reduce = reduce;
    g_golden = liquid && golden;
    g_leopard = !liquid && leo;
    g_folderColor = folder;
    return liquid;
}

void Dwm(HWND h, bool tahoe) {
    int corner = tahoe ? 1  : 0  ;
    DwmSetWindowAttribute(h, 33  , &corner, sizeof(corner));
    if (tahoe) {
        COLORREF none = 0xFFFFFFFE;
        DwmSetWindowAttribute(h, 34  , &none, sizeof(none));
        int bd = 1;
        DwmSetWindowAttribute(h, 38  , &bd, sizeof(bd));
        BOOL on = TRUE;
        DwmSetWindowAttribute(h, 17  , &on, sizeof(on));
    }
    DWMNCRENDERINGPOLICY pol = tahoe ? DWMNCRP_DISABLED : DWMNCRP_USEWINDOWSTYLE;
    DwmSetWindowAttribute(h, DWMWA_NCRENDERING_POLICY, &pol, sizeof(pol));
}

wuc::CompositionBrush Frost() {
    using winrt::Windows::Foundation::PropertyValue;
    try {
        auto blur = winrt::make_self<Fx>(L"fosco", CLSID_D2D1GaussianBlur, wuc::CompositionEffectSourceParameter(L"fundo"));
        blur->props = { { D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, PropertyValue::CreateSingle(16.f) },
                        { D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED) },
                        { D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD) } };
        auto sat = winrt::make_self<Fx>(L"vibra", CLSID_D2D1Saturation, blur.as<IGraphicsEffectSource>());
        sat->props = { { D2D1_SATURATION_PROP_SATURATION, PropertyValue::CreateSingle(1.65f) } };
        auto b = g_comp.CreateEffectFactory(sat.as<IGraphicsEffect>()).CreateBrush();
        b.SetSourceParameter(L"fundo", g_comp.CreateHostBackdropBrush());
        return b;
    } catch (winrt::hresult_error const& e) {
        Log(L"tahoe: fosco indisponível (0x%08X %ls)", (unsigned)e.code(), e.message().c_str());
    } catch (...) {}
    return g_comp.CreateHostBackdropBrush();
}

winrt::Windows::UI::Color Col(D2D1_COLOR_F c) {
    auto c8 = [](float v) { return (uint8_t)std::lround(std::clamp(v, 0.f, 1.f) * 255); };
    return { c8(c.a), c8(c.r), c8(c.g), c8(c.b) };
}
}

bool tahoe::Reduced() { return g_reduce; }

D2D1_COLOR_F tahoe::Accent(bool dark) {
    if (!g_read) Reload();
    static const std::pair<const wchar_t*, UINT32> cols[] = {
        { L"azul", 0x007AFF }, { L"roxo", 0x953D96 }, { L"rosa", 0xF74F9E }, { L"vermelho", 0xE0383E },
        { L"laranja", 0xF7821B }, { L"amarelo", 0xFCB827 }, { L"verde", 0x62BA46 }, { L"grafite", 0x8C8C8C }, { L"lavanda", 0x98A8D9 } };
    UINT32 c = 0x007AFF;
    for (auto& [n, v] : cols) if (g_accent == n) c = v;
    float r = ((c >> 16) & 255) / 255.f, g = ((c >> 8) & 255) / 255.f, b = (c & 255) / 255.f;
    if (dark) { r += (1 - r) * 0.22f; g += (1 - g) * 0.22f; b += (1 - b) * 0.22f; }
    return D2D1::ColorF(r, g, b, 1);
}

D2D1_COLOR_F tahoe::Tint(D2D1_COLOR_F base) {
    static std::wstring lastWp;
    static float dr, dg, db;
    static bool have;
    if (!g_on || !g_tint) return base;
    wchar_t wp[MAX_PATH] = {};
    if (!SystemParametersInfoW(SPI_GETDESKWALLPAPER, MAX_PATH, wp, 0) || !wp[0]) return base;
    if (lastWp != wp) {
        lastWp = wp; have = false;
        IWICImagingFactory* wic = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&wic)))) {
            IWICBitmapDecoder* dec = nullptr; IWICBitmapFrameDecode* fr = nullptr; IWICBitmapScaler* sc = nullptr; IWICFormatConverter* cv = nullptr;
            if (SUCCEEDED(wic->CreateDecoderFromFilename(wp, nullptr, GENERIC_READ, WICDecodeMetadataCacheOnDemand, &dec)) && SUCCEEDED(dec->GetFrame(0, &fr)) &&
                SUCCEEDED(wic->CreateBitmapScaler(&sc)) && SUCCEEDED(sc->Initialize(fr, 24, 24, WICBitmapInterpolationModeFant)) &&
                SUCCEEDED(wic->CreateFormatConverter(&cv)) &&
                SUCCEEDED(cv->Initialize(sc, GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, nullptr, 0, WICBitmapPaletteTypeCustom))) {
                std::vector<BYTE> px(24 * 24 * 4);
                if (SUCCEEDED(cv->CopyPixels(nullptr, 24 * 4, (UINT)px.size(), px.data()))) {
                    double R = 0, G = 0, B = 0;
                    for (size_t i = 0; i < px.size(); i += 4) { B += px[i]; G += px[i + 1]; R += px[i + 2]; }
                    double n = 24 * 24 * 255.0;
                    float r = (float)(R / n), g = (float)(G / n), b = (float)(B / n);
                    float lum = 0.2126f * r + 0.7152f * g + 0.0722f * b;
                    auto lim = [](float v) { return std::clamp(v, -0.35f, 0.35f); };
                    dr = lim(r - lum); dg = lim(g - lum); db = lim(b - lum);
                    have = true;
                }
            }
            if (cv) cv->Release(); if (sc) sc->Release(); if (fr) fr->Release(); if (dec) dec->Release();
            wic->Release();
        }
    }
    if (!have) return base;
    const float k = 0.10f;
    auto cl = [](float v) { return std::clamp(v, 0.f, 1.f); };
    return D2D1::ColorF(cl(base.r + dr * k), cl(base.g + dg * k), cl(base.b + db * k), base.a);
}

bool tahoe::On() {

    if (!g_read) Reload();
    return g_on;
}

bool tahoe::Reload() {
    WIN32_FILE_ATTRIBUTE_DATA fa{};
    GetFileAttributesExW(Path().c_str(), GetFileExInfoStandard, &fa);
    if (g_read && !CompareFileTime(&fa.ftLastWriteTime, &g_stamp)) return false;
    g_stamp = fa.ftLastWriteTime;
    std::wstring accWas = g_accent;
    bool was = g_on, goldWas = g_golden, leoWas = g_leopard, first = !g_read;
    int folderWas = g_folderColor;
    g_read = true;
    g_on = ReadOn();
    if (first || was != g_on || goldWas != g_golden || leoWas != g_leopard) Log(L"tema: liquid_glass=%d golden_gate=%d leopard=%d reduzir=%d (%ls)", (int)g_on, (int)g_golden, (int)g_leopard, (int)g_reduce, Path().c_str());
    return !first && (was != g_on || goldWas != g_golden || leoWas != g_leopard || accWas != g_accent || folderWas != g_folderColor);
}

void tahoe::Frame(HWND h, bool on) {
    if (!on) {
        auto it = g_wins.find(h);
        if (it != g_wins.end()) it->second.root.IsVisible(false);
        Dwm(h, false);
        return;
    }
    Dwm(h, true);
    if (g_wins.count(h)) { g_wins[h].root.IsVisible(true); return; }
    try {
        if (!g_comp) {
            if (!winrt::Windows::System::DispatcherQueue::GetForCurrentThread()) {
            DispatcherQueueOptions o{ sizeof(o), DQTYPE_THREAD_CURRENT, DQTAT_COM_NONE };
            winrt::check_hresult(CreateDispatcherQueueController(o,
                reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(winrt::put_abi(g_dq))));
            }
            g_comp = wuc::Compositor();
        }
        Win w;
        auto interop = g_comp.as<abi::ICompositorDesktopInterop>();
        winrt::check_hresult(interop->CreateDesktopWindowTarget(h, FALSE,
            reinterpret_cast<abi::IDesktopWindowTarget**>(winrt::put_abi(w.target))));
        w.root = g_comp.CreateContainerVisual();
        w.root.RelativeSizeAdjustment({ 1, 1 });
        auto blur = g_comp.CreateSpriteVisual();
        blur.RelativeSizeAdjustment({ 1, 1 });
        blur.Brush(Frost());
        auto tint = g_comp.CreateSpriteVisual();
        tint.RelativeSizeAdjustment({ 1, 1 });
        w.tint = g_comp.CreateColorBrush();
        tint.Brush(w.tint);
        w.root.Children().InsertAtTop(blur);
        w.root.Children().InsertAtTop(tint);
        w.geo = g_comp.CreateRoundedRectangleGeometry();
        w.root.Clip(g_comp.CreateGeometricClip(w.geo));
        w.target.Root(w.root);
        g_wins[h] = w;
        RECT rc; GetClientRect(h, &rc);
        Size(h, (float)rc.right, (float)rc.bottom, IsDarkTheme());
    } catch (winrt::hresult_error const& e) {
        Log(L"tahoe: vidro indisponível (0x%08X)", (unsigned)e.code());
    } catch (...) {}
}

static bool g_darkTheme = false;
bool tahoe::IsDarkTheme() { return g_darkTheme; }

void tahoe::Size(HWND h, float wpx, float hpx, bool dark) {
    g_darkTheme = dark;
    auto it = g_wins.find(h);
    if (it == g_wins.end()) return;
    (void)wpx; (void)hpx;
    try {
        float a = g_reduce ? 0.97f : dark ? 0.74f : 0.71f;
        it->second.tint.Color(Col(dark ? D2D1::ColorF(0.176f, 0.176f, 0.185f, a) : D2D1::ColorF(0.95f, 0.95f, 0.955f, a)));
    } catch (...) {}
}

void tahoe::SetPanel(HWND h, D2D1_RECT_F r, float radius) {
    auto it = g_wins.find(h);
    if (it == g_wins.end()) return;
    float k = GetDpiForWindow(h) / 96.f;
    try {
        auto& g = it->second.geo;
        if (r.right <= r.left || r.bottom <= r.top) { g.Size({ 0, 0 }); return; }
        g.Offset({ r.left * k - 1, r.top * k - 1 });
        g.Size({ (r.right - r.left) * k + 2, (r.bottom - r.top) * k + 2 });
        float rr = radius * k * 0.5f;
        g.CornerRadius({ rr, rr });
    } catch (...) {}
}

float tahoe::Radius(HWND h) { return IsZoomed(h) ? 0 : WindowR(); }
float tahoe::WindowR() { if (!g_read) Reload(); return g_golden ? 16.f : 26.f; }
bool tahoe::Golden() { if (!g_read) Reload(); return g_golden; }
bool tahoe::Leopard() { if (!g_read) Reload(); return g_leopard; }
int tahoe::FolderColor() { if (!g_read) Reload(); return g_on ? g_folderColor : -1; }

void tahoe::Capsule(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_RECT_F r, float radius, bool dark, float lift) {
    if (radius < 0) radius = (r.bottom - r.top) / 2;
    for (int i = 3; i >= 1; i--) {
        float k = i * 1.2f * lift;
        br->SetColor(D2D1::ColorF(0, 0, 0, (dark ? 0.06f : 0.035f) * lift));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left - k * 0.5f, r.top + k * 0.4f, r.right + k * 0.5f, r.bottom + k), radius + k * 0.5f, radius + k * 0.5f), br);
    }
    auto rr = D2D1::RoundedRect(r, radius, radius);
    br->SetColor(dark ? D2D1::ColorF(1, 1, 1, 0.075f) : D2D1::ColorF(1, 1, 1, 0.94f));
    dc->FillRoundedRectangle(rr, br);
    ID2D1GradientStopCollection* stops = nullptr;
    D2D1_GRADIENT_STOP gs[3] = {
        { 0, dark ? D2D1::ColorF(1, 1, 1, 0.20f) : D2D1::ColorF(0, 0, 0, 0.05f) },
        { 0.5f, dark ? D2D1::ColorF(1, 1, 1, 0.05f) : D2D1::ColorF(0, 0, 0, 0.07f) },
        { 1, dark ? D2D1::ColorF(1, 1, 1, 0.10f) : D2D1::ColorF(0, 0, 0, 0.12f) } };

    if (SUCCEEDED(dc->CreateGradientStopCollection(gs, 3, &stops))) {
        ID2D1LinearGradientBrush* lg = nullptr;
        if (SUCCEEDED(dc->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ 0, r.top }, { 0, r.bottom }), stops, &lg))) {
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left + 0.25f, r.top + 0.25f, r.right - 0.25f, r.bottom - 0.25f), radius, radius), lg, 0.6f);
            lg->Release();
        }
        stops->Release();
    }
    if (!dark) {
        br->SetColor(D2D1::ColorF(1, 1, 1, 0.9f));
        dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left + 1, r.top + 1, r.right - 1, r.bottom - 1), radius - 1, radius - 1), br, 0.6f);
    }
}

ID2D1PathGeometry* tahoe::Squircle(ID2D1Factory* f, D2D1_RECT_F r, float radius) {
    ID2D1PathGeometry* g = nullptr;
    if (FAILED(f->CreatePathGeometry(&g))) return nullptr;
    ID2D1GeometrySink* sk = nullptr;
    if (FAILED(g->Open(&sk))) { g->Release(); return nullptr; }
    SqRetangulo(sk, r, std::max(radius, 0.f));
    sk->Close(); sk->Release();
    return g;
}

static D2D1_RECT_F Grow(D2D1_RECT_F r, float d) { return { r.left - d, r.top - d, r.right + d, r.bottom + d }; }

void tahoe::Panel(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_RECT_F r, float radius, bool dark) {
    ID2D1Factory* f = nullptr; dc->GetFactory(&f);
    ID2D1PathGeometry* body = Squircle(f, r, radius);
    ID2D1PathGeometry* inner = Squircle(f, Grow(r, -0.5f), radius - 0.5f);
    ID2D1PathGeometry* outer = Squircle(f, Grow(r, 0.5f), radius + 0.5f);
    f->Release();
    D2D1_GRADIENT_STOP gs[4] = {
        { 0.00f, D2D1::ColorF(1, 1, 1, dark ? 0.34f : 0.95f) },
        { 0.25f, D2D1::ColorF(1, 1, 1, dark ? 0.08f : 0.45f) },
        { 0.75f, D2D1::ColorF(1, 1, 1, dark ? 0.05f : 0.35f) },
        { 1.00f, D2D1::ColorF(1, 1, 1, dark ? 0.22f : 0.80f) } };
    br->SetColor(D2D1::ColorF(1, 1, 1, dark ? 0.03f : 0.10f));
    if (body) dc->FillGeometry(body, br);
    ID2D1GradientStopCollection* stops = nullptr;
    if (inner && SUCCEEDED(dc->CreateGradientStopCollection(gs, 4, &stops))) {
        ID2D1LinearGradientBrush* lg = nullptr;
        if (SUCCEEDED(dc->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ r.left, r.top }, { r.right, r.bottom }), stops, &lg))) {
            dc->DrawGeometry(inner, lg, 1.0f);
            lg->Release();
        }
        stops->Release();
    }
    br->SetColor(D2D1::ColorF(0, 0, 0, dark ? 0.40f : 0.08f));
    if (outer) dc->DrawGeometry(outer, br, 1.0f);
    if (body) body->Release();
    if (inner) inner->Release();
    if (outer) outer->Release();
}

void tahoe::WindowRim(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_SIZE_F s, float radius, bool dark) {
    ID2D1Factory* f = nullptr; dc->GetFactory(&f);
    ID2D1PathGeometry* g = Squircle(f, D2D1::RectF(0.5f, 0.5f, s.width - 0.5f, s.height - 0.5f), radius - 0.5f);
    f->Release();
    if (!g) return;
    br->SetColor(dark ? D2D1::ColorF(1, 1, 1, 0.16f) : D2D1::ColorF(0, 0, 0, 0.16f));
    dc->DrawGeometry(g, br, 1);
    g->Release();
}

bool tahoe::PushWindowClip(ID2D1DeviceContext* dc, D2D1_SIZE_F s, float radius) {
    if (radius <= 0) return false;
    ID2D1Factory* f = nullptr;
    dc->GetFactory(&f);
    ID2D1PathGeometry* g = Squircle(f, D2D1::RectF(0, 0, s.width, s.height), radius);
    f->Release();
    if (!g) return false;
    dc->PushLayer(D2D1::LayerParameters1(D2D1::InfiniteRect(), g, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE), nullptr);
    g->Release();
    return true;
}

namespace {
struct Scene {
    ID2D1Device* dev = nullptr;
    ID2D1DeviceContext* dc = nullptr;
    ID2D1Bitmap1* bmp = nullptr;
    ID2D1Effect* blur = nullptr;
    UINT w = 0, h = 0;
    float dpi = 96;
    void Reset() {
        if (blur) blur->Release();
        if (bmp) bmp->Release();
        if (dc) dc->Release();
        if (dev) dev->Release();
        *this = Scene{};
    }
};
Scene g_scenes[4];
wchar_t g_sceneErr[96] = L"";
}
const wchar_t* tahoe::SceneError() { return g_sceneErr; }

ID2D1DeviceContext* tahoe::SceneBegin(ID2D1DeviceContext* main, int slot, D2D1_SIZE_F dip, float dpi) {
    if (slot < 0 || slot >= 4 || !main) return nullptr;
    Scene& s = g_scenes[slot];
    ID2D1Device* dev = nullptr;
    main->GetDevice(&dev);
    if (!dev) { wcscpy_s(g_sceneErr, L"sem dispositivo"); return nullptr; }
    if (dev != s.dev) {
        s.Reset();
        s.dev = dev; dev->AddRef();
        if (HRESULT hr = dev->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &s.dc); FAILED(hr)) { swprintf_s(g_sceneErr, L"contexto 0x%08X", (unsigned)hr); dev->Release(); s.Reset(); return nullptr; }
        if (FAILED(s.dc->CreateEffect(CLSID_D2D1GaussianBlur, &s.blur))) s.blur = nullptr;
    }
    dev->Release();
    UINT w = (UINT)std::ceil(dip.width * dpi / 96), h = (UINT)std::ceil(dip.height * dpi / 96);
    if (w < 1 || h < 1) { wcscpy_s(g_sceneErr, L"tamanho zero"); return nullptr; }
    if (!s.bmp || w != s.w || h != s.h || dpi != s.dpi) {
        if (s.bmp) { s.bmp->Release(); s.bmp = nullptr; }
        auto bp = D2D1::BitmapProperties1(D2D1_BITMAP_OPTIONS_TARGET, D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED), dpi, dpi);
        if (HRESULT hr = s.dc->CreateBitmap(D2D1::SizeU(w, h), nullptr, 0, &bp, &s.bmp); FAILED(hr)) { swprintf_s(g_sceneErr, L"bitmap 0x%08X", (unsigned)hr); return nullptr; }
        s.w = w; s.h = h; s.dpi = dpi;
    }
    s.dc->SetTarget(s.bmp);
    s.dc->SetDpi(dpi, dpi);
    s.dc->BeginDraw();
    s.dc->SetTransform(D2D1::Matrix3x2F::Identity());
    s.dc->Clear(D2D1::ColorF(0, 0, 0, 0));
    return s.dc;
}

void tahoe::SceneEnd(int slot) {
    if (slot < 0 || slot >= 4 || !g_scenes[slot].dc) return;
    g_scenes[slot].dc->EndDraw();
    g_scenes[slot].dc->SetTarget(nullptr);
}

void tahoe::SceneDraw(ID2D1DeviceContext* dc, int slot, D2D1_RECT_F area, float band, D2D1_COLOR_F fade) {
    if (slot < 0 || slot >= 4) return;
    Scene& s = g_scenes[slot];
    if (!s.bmp) return;
    float edge = area.top + band;
    auto mask = [&](std::initializer_list<D2D1_GRADIENT_STOP> st, float y0, float y1) -> ID2D1LinearGradientBrush* {
        ID2D1GradientStopCollection* sc = nullptr;
        if (FAILED(dc->CreateGradientStopCollection(st.begin(), (UINT32)st.size(), &sc))) return nullptr;
        ID2D1LinearGradientBrush* lg = nullptr;
        dc->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ 0, y0 }, { 0, y1 }), sc, &lg);
        sc->Release();
        return lg;
    };
    if (auto* m = mask({ { 0, D2D1::ColorF(0, 0, 0, 0) }, { 1, D2D1::ColorF(0, 0, 0, 1) } }, edge - band * 0.45f, edge)) {
        dc->PushLayer(D2D1::LayerParameters1(area, nullptr, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::IdentityMatrix(), 1, m), nullptr);
        dc->DrawImage(s.bmp);
        dc->PopLayer();
        m->Release();
    } else dc->DrawImage(s.bmp);
    if (!s.blur || band <= 0) return;
    s.blur->SetInput(0, s.bmp);
    s.blur->SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, 12.f);
    s.blur->SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_BORDER_MODE_HARD);
    if (auto* m = mask({ { 0, D2D1::ColorF(0, 0, 0, 0.30f) }, { 0.6f, D2D1::ColorF(0, 0, 0, 0.85f) }, { 1, D2D1::ColorF(0, 0, 0, 0) } }, area.top, edge)) {
        dc->PushLayer(D2D1::LayerParameters1(D2D1::RectF(area.left, area.top, area.right, edge), nullptr, D2D1_ANTIALIAS_MODE_ALIASED, D2D1::IdentityMatrix(), 1, m), nullptr);
        dc->DrawImage(s.blur);
        dc->PopLayer();
        m->Release();
    }
    if (fade.a > 0) {
        D2D1_COLOR_F f0 = fade, f1 = fade; f1.a = 0;
        D2D1_COLOR_F fm = fade; fm.a = fade.a * 0.85f;
        if (auto* g = mask({ { 0, f0 }, { 0.5f, fm }, { 1, f1 } }, area.top, edge)) {
            dc->FillRectangle(D2D1::RectF(area.left, area.top, area.right, edge), g);
            g->Release();
        }
    }
}
