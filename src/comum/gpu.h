#pragma once
#include <windows.h>
#include <dxgi1_4.h>

namespace gpu {

inline IDXGIAdapter* AdaptadorDaTela() {
    struct AbrirPorNome { WCHAR DeviceName[32]; UINT hAdapter; LUID AdapterLuid; UINT VidPnSourceId; };
    struct Fechar { UINT hAdapter; };
    using FnAbrir = LONG(APIENTRY*)(AbrirPorNome*);
    using FnFechar = LONG(APIENTRY*)(Fechar*);
    HMODULE gdi = GetModuleHandleW(L"gdi32.dll");
    if (!gdi) gdi = LoadLibraryW(L"gdi32.dll");
    auto abrir = gdi ? (FnAbrir)GetProcAddress(gdi, "D3DKMTOpenAdapterFromGdiDisplayName") : nullptr;
    auto fechar = gdi ? (FnFechar)GetProcAddress(gdi, "D3DKMTCloseAdapter") : nullptr;
    if (!abrir) return nullptr;
    MONITORINFOEXW mi{}; mi.cbSize = sizeof(mi);
    if (!GetMonitorInfoW(MonitorFromPoint({ 0, 0 }, MONITOR_DEFAULTTOPRIMARY), &mi)) return nullptr;
    AbrirPorNome a{};
    lstrcpynW(a.DeviceName, mi.szDevice, 32);
    if (abrir(&a) != 0) return nullptr;
    if (fechar) { Fechar f{ a.hAdapter }; fechar(&f); }
    HMODULE dxgi = GetModuleHandleW(L"dxgi.dll");
    if (!dxgi) dxgi = LoadLibraryW(L"dxgi.dll");
    using FnFab = HRESULT(WINAPI*)(REFIID, void**);
    auto fab = dxgi ? (FnFab)GetProcAddress(dxgi, "CreateDXGIFactory1") : nullptr;
    if (!fab) return nullptr;
    IDXGIFactory4* f4 = nullptr;
    if (FAILED(fab(__uuidof(IDXGIFactory4), (void**)&f4)) || !f4) return nullptr;
    IDXGIAdapter* ad = nullptr;
    if (FAILED(f4->EnumAdapterByLuid(a.AdapterLuid, __uuidof(IDXGIAdapter), (void**)&ad))) ad = nullptr;
    f4->Release();
    return ad;
}

template <class FnCriar>
inline HRESULT CriarNaTela(FnCriar criar, UINT flags, ID3D11Device** dev, ID3D11DeviceContext** ctx, bool* naTela = nullptr) {
    if (naTela) *naTela = false;
    if (IDXGIAdapter* ad = AdaptadorDaTela()) {
        HRESULT hr = criar(ad, D3D_DRIVER_TYPE_UNKNOWN, nullptr, flags, nullptr, 0, D3D11_SDK_VERSION, dev, nullptr, ctx);
        ad->Release();
        if (SUCCEEDED(hr)) { if (naTela) *naTela = true; return hr; }
    }
    return criar(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, flags, nullptr, 0, D3D11_SDK_VERSION, dev, nullptr, ctx);
}

inline void NomeDoAdaptador(IUnknown* dev, wchar_t* out, size_t n) {
    out[0] = 0;
    IDXGIDevice* dx = nullptr;
    if (!dev || FAILED(dev->QueryInterface(__uuidof(IDXGIDevice), (void**)&dx)) || !dx) return;
    IDXGIAdapter* ad = nullptr;
    if (SUCCEEDED(dx->GetAdapter(&ad)) && ad) {
        DXGI_ADAPTER_DESC d{};
        if (SUCCEEDED(ad->GetDesc(&d))) lstrcpynW(out, d.Description, (int)n);
        ad->Release();
    }
    dx->Release();
}

}
