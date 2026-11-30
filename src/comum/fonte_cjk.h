#pragma once
#include <windows.h>
#include <dwrite_2.h>
#include <cstdio>
#include <string>
#include <vector>

namespace cjk {

struct Prefs { std::wstring lang, font; };

inline const Prefs& ReadPrefs() {
    static Prefs p = [] {
        Prefs r;
        wchar_t ad[MAX_PATH] = {};
        if (!GetEnvironmentVariableW(L"APPDATA", ad, MAX_PATH)) return r;
        FILE* f = nullptr;
        if (_wfopen_s(&f, (std::wstring(ad) + L"\\Shell\\ajustes.txt").c_str(), L"r, ccs=UTF-8") || !f) return r;
        wchar_t line[512];
        while (fgetws(line, 512, f)) {
            std::wstring l = line;
            while (!l.empty() && (l.back() == L'\n' || l.back() == L'\r' || l.back() == L' ')) l.pop_back();
            if (!l.empty() && l[0] == 0xFEFF) l.erase(0, 1);
            if (!l.compare(0, 7, L"idioma=")) r.lang = l.substr(7, 2);
            else if (!l.compare(0, 10, L"fonte_cjk=")) r.font = l.substr(10);
        }
        fclose(f);
        return r;
    }();
    return p;
}

inline IDWriteFontFallback* Fallback(IDWriteFactory* factory) {
    static IDWriteFontFallback* fb = nullptr;
    static bool tried = false;
    if (tried) return fb;
    tried = true;
    IDWriteFactory2* f2 = nullptr;
    if (!factory || FAILED(factory->QueryInterface(__uuidof(IDWriteFactory2), (void**)&f2)) || !f2) return nullptr;
    IDWriteFontFallbackBuilder* b = nullptr;
    IDWriteFontFallback* sys = nullptr;
    if (SUCCEEDED(f2->CreateFontFallbackBuilder(&b)) && b) {
        const Prefs& p = ReadPrefs();
        const bool ko = p.lang == L"ko", ja = p.lang == L"ja", zh = p.lang == L"zh";
        auto chain = [&](std::vector<const wchar_t*> v, bool mine) {
            if (mine && !p.font.empty()) v.insert(v.begin(), p.font.c_str());
            return v;
        };
        std::vector<const wchar_t*> kr = chain({ L"Apple SD Gothic Neo", L"Pretendard", L"Pretendard Variable", L"Noto Sans KR", L"Malgun Gothic" }, ko || (!ja && !zh));
        std::vector<const wchar_t*> jp = chain({ L"Hiragino Sans", L"Hiragino Kaku Gothic ProN", L"Noto Sans JP", L"Yu Gothic UI", L"Meiryo UI" }, ja);
        std::vector<const wchar_t*> cn = chain({ L"PingFang SC", L"Noto Sans SC", L"Microsoft YaHei UI" }, zh);
        const DWRITE_UNICODE_RANGE hangul[] = {
            { 0x1100, 0x11FF }, { 0x3130, 0x318F }, { 0xA960, 0xA97F }, { 0xAC00, 0xD7AF }, { 0xD7B0, 0xD7FF }, { 0xFFA0, 0xFFDC } };
        const DWRITE_UNICODE_RANGE kana[] = { { 0x3040, 0x30FF }, { 0x31F0, 0x31FF }, { 0xFF66, 0xFF9F } };
        const DWRITE_UNICODE_RANGE han[] = {
            { 0x3000, 0x303F }, { 0x3400, 0x4DBF }, { 0x4E00, 0x9FFF }, { 0xF900, 0xFAFF }, { 0xFF00, 0xFF65 }, { 0xFFE0, 0xFFEF } };
        b->AddMapping(hangul, ARRAYSIZE(hangul), kr.data(), (UINT32)kr.size(), nullptr, L"ko-KR", nullptr, 1.0f);
        b->AddMapping(kana, ARRAYSIZE(kana), jp.data(), (UINT32)jp.size(), nullptr, L"ja-JP", nullptr, 1.0f);
        if (ko) b->AddMapping(han, ARRAYSIZE(han), kr.data(), (UINT32)kr.size(), nullptr, L"ko-KR", nullptr, 1.0f);
        else if (ja) b->AddMapping(han, ARRAYSIZE(han), jp.data(), (UINT32)jp.size(), nullptr, L"ja-JP", nullptr, 1.0f);
        else if (zh) b->AddMapping(han, ARRAYSIZE(han), cn.data(), (UINT32)cn.size(), nullptr, L"zh-CN", nullptr, 1.0f);
        if (SUCCEEDED(f2->GetSystemFontFallback(&sys)) && sys) b->AddMappings(sys);
        b->CreateFontFallback(&fb);
    }
    if (sys) sys->Release();
    if (b) b->Release();
    f2->Release();
    return fb;
}

inline void Apply(IDWriteFactory* factory, IDWriteTextFormat* tf) {
    if (!tf) return;
    IDWriteFontFallback* fb = Fallback(factory);
    if (!fb) return;
    IDWriteTextFormat1* t1 = nullptr;
    if (SUCCEEDED(tf->QueryInterface(__uuidof(IDWriteTextFormat1), (void**)&t1)) && t1) { t1->SetFontFallback(fb); t1->Release(); }
}

inline HRESULT Format(IDWriteFactory* factory, const wchar_t* family, IDWriteFontCollection* collection, DWRITE_FONT_WEIGHT weight,
                      DWRITE_FONT_STYLE style, DWRITE_FONT_STRETCH stretch, float size, const wchar_t* locale, IDWriteTextFormat** out) {
    if (!factory) return E_POINTER;
    HRESULT hr = factory->CreateTextFormat(family, collection, weight, style, stretch, size, locale, out);
    if (SUCCEEDED(hr) && out && *out) Apply(factory, *out);
    return hr;
}

}
