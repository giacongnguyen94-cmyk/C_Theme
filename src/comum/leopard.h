#pragma once
#include <d2d1.h>
#include "semaforo.h"
#include <map>
#include <string>
#include <cwctype>

namespace leopard {

inline bool On() { return semaforo::Leopard(); }

inline void Metal(ID2D1RenderTarget* rt, D2D1_RECT_F r, bool active, bool dark, bool top = true, float rTop = 0) {
    if (!rt || r.bottom <= r.top || r.right <= r.left) return;
    auto G = [](float v, float a = 1) { return D2D1::ColorF(v, v, v, a); };
    D2D1_COLOR_F c0, c1, edge;
    float hl = active ? 220 / 255.f : 241 / 255.f;
    if (dark) { c0 = G(active ? 0.36f : 0.30f); c1 = G(active ? 0.22f : 0.24f); edge = G(0.06f); hl = 0.42f; }
    else if (active) { c0 = G(197 / 255.f); c1 = G(150 / 255.f); edge = G(64 / 255.f); }
    else { c0 = G(233 / 255.f); c1 = G(207 / 255.f); edge = G(135 / 255.f); }
    if (!top && !dark) {
        c0 = G(active ? 190 / 255.f : 228 / 255.f); c1 = G(active ? 150 / 255.f : 207 / 255.f); hl = active ? 214 / 255.f : 238 / 255.f;
    }
    ID2D1Factory* f = nullptr; rt->GetFactory(&f);
    ID2D1Geometry* shape = nullptr;
    if (rTop > 0.5f && f) {
        ID2D1PathGeometry* g = nullptr;
        if (SUCCEEDED(f->CreatePathGeometry(&g))) {
            ID2D1GeometrySink* sk = nullptr;
            if (SUCCEEDED(g->Open(&sk))) {
                float R = rTop;
                sk->BeginFigure({ r.left, r.bottom }, D2D1_FIGURE_BEGIN_FILLED);
                sk->AddLine({ r.left, r.top + R });
                sk->AddArc(D2D1::ArcSegment({ r.left + R, r.top }, { R, R }, 0, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
                sk->AddLine({ r.right - R, r.top });
                sk->AddArc(D2D1::ArcSegment({ r.right, r.top + R }, { R, R }, 0, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
                sk->AddLine({ r.right, r.bottom });
                sk->EndFigure(D2D1_FIGURE_END_CLOSED);
                sk->Close(); sk->Release();
                shape = g;
            } else g->Release();
        }
    }
    D2D1_GRADIENT_STOP st[2] = { { 0, c0 }, { 1, c1 } };
    ID2D1GradientStopCollection* gs = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
    if (SUCCEEDED(rt->CreateGradientStopCollection(st, 2, &gs)) &&
        SUCCEEDED(rt->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ 0, r.top }, { 0, r.bottom }), gs, &lb))) {
        if (shape) rt->FillGeometry(shape, lb); else rt->FillRectangle(r, lb);
    }
    if (lb) lb->Release();
    if (gs) gs->Release();
    float dpx = 96, dpy = 96; rt->GetDpi(&dpx, &dpy);
    float px = 96.f / dpx;
    ID2D1SolidColorBrush* b = nullptr;
    if (SUCCEEDED(rt->CreateSolidColorBrush(G(hl), &b))) {
        rt->FillRectangle(D2D1::RectF(r.left + (top ? rTop * 0.7f : 0), r.top + (top ? 0 : px), r.right - (top ? rTop * 0.7f : 0), r.top + (top ? px : 2 * px)), b);
        b->SetColor(edge);
        if (top) rt->FillRectangle(D2D1::RectF(r.left, r.bottom - px, r.right, r.bottom), b);
        else rt->FillRectangle(D2D1::RectF(r.left, r.top, r.right, r.top + px), b);
        b->Release();
    }
    if (shape) shape->Release();
    if (f) f->Release();
}

inline D2D1_COLOR_F Sidebar(bool active, bool dark) {
    if (dark) return D2D1::ColorF(0.17f, 0.18f, 0.20f, 1);
    return active ? D2D1::ColorF(214 / 255.f, 221 / 255.f, 229 / 255.f, 1) : D2D1::ColorF(232 / 255.f, 232 / 255.f, 232 / 255.f, 1);
}

inline std::wstring DocIcon(const std::wstring& name) {
    const wchar_t* d = wcsrchr(name.c_str(), L'.');
    std::wstring x = d ? d + 1 : L"";
    for (auto& c : x) c = towlower(c);
    static const std::map<std::wstring, const wchar_t*> m = {
        { L"txt", L"doc texto" }, { L"md", L"doc texto" }, { L"ini", L"doc texto" }, { L"cfg", L"doc texto" }, { L"toml", L"doc texto" },
        { L"json", L"doc texto" }, { L"yaml", L"doc texto" }, { L"yml", L"doc texto" }, { L"csv", L"doc planilha" }, { L"log", L"doc log" },
        { L"pdf", L"doc pdf" }, { L"doc", L"doc word" }, { L"docx", L"doc word" }, { L"rtf", L"doc rich" }, { L"odt", L"doc word" },
        { L"xls", L"doc planilha" }, { L"xlsx", L"doc planilha" }, { L"ods", L"doc planilha" },
        { L"ppt", L"doc apresentacao" }, { L"pptx", L"doc apresentacao" }, { L"key", L"doc apresentacao" },
        { L"zip", L"doc zip" }, { L"rar", L"doc zip" }, { L"7z", L"doc zip" }, { L"tar", L"doc zip" }, { L"gz", L"doc zip" },
        { L"mp3", L"doc audio" }, { L"wav", L"doc audio" }, { L"flac", L"doc audio" }, { L"m4a", L"doc audio" }, { L"ogg", L"doc audio" },
        { L"aif", L"doc audio" }, { L"aiff", L"doc audio" }, { L"mid", L"doc audio" }, { L"midi", L"doc audio" },
        { L"html", L"doc html" }, { L"htm", L"doc html" }, { L"xml", L"doc xml" }, { L"js", L"doc script" }, { L"ps1", L"doc script" },
        { L"sh", L"doc script" }, { L"bat", L"doc script" }, { L"cmd", L"doc script" }, { L"py", L"doc python" }, { L"c", L"doc c" },
        { L"h", L"doc c" }, { L"cpp", L"doc cpp" }, { L"hpp", L"doc cpp" }, { L"cs", L"doc cpp" }, { L"java", L"doc java" },
        { L"iso", L"doc disco" }, { L"img", L"doc disco" }, { L"ttf", L"doc fonte" }, { L"otf", L"doc fonte" },
        { L"dll", L"doc exe" }, { L"sys", L"doc exe" },
    };
    auto it = m.find(x);
    if (it != m.end()) return it->second;
    static const wchar_t* media[] = { L"png", L"jpg", L"jpeg", L"gif", L"bmp", L"webp", L"heic", L"tif", L"tiff", L"ico", L"svg",
                                      L"mp4", L"mov", L"mkv", L"avi", L"wmv", L"webm", L"m4v", L"exe", L"msi", L"lnk", L"url", L"appref-ms" };
    for (auto* mm : media) if (x == mm) return L"";
    return L"doc generico";
}

}
