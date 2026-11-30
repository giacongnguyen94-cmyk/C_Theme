#pragma once
#include <windows.h>
#include <imm.h>
#include <string>
#include <algorithm>
#pragma comment(lib, "imm32.lib")

struct Composicao {
    std::wstring atual;

    void Tira(std::wstring& texto) {
        if (!atual.empty() && texto.size() >= atual.size() && texto.compare(texto.size() - atual.size(), atual.size(), atual) == 0)
            texto.resize(texto.size() - atual.size());
        atual.clear();
    }

    bool Trata(HWND h, UINT m, LPARAM l, std::wstring& texto, bool& mudou) {
        if (m == WM_IME_STARTCOMPOSITION) { atual.clear(); return true; }
        if (m == WM_IME_ENDCOMPOSITION) {
            if (!atual.empty()) { Tira(texto); mudou = true; }
            return true;
        }
        if (m != WM_IME_COMPOSITION) return false;
        HIMC c = ImmGetContext(h);
        if (!c) return false;
        auto ler = [&](DWORD k) {
            std::wstring s;
            LONG n = ImmGetCompositionStringW(c, k, nullptr, 0);
            if (n > 0) { s.resize((size_t)n / sizeof(wchar_t)); ImmGetCompositionStringW(c, k, s.data(), (DWORD)n); }
            return s;
        };
        Tira(texto);
        if (l & GCS_RESULTSTR) texto += ler(GCS_RESULTSTR);
        if (l & GCS_COMPSTR) { atual = ler(GCS_COMPSTR); texto += atual; }
        ImmReleaseContext(h, c);
        mudou = true;
        return true;
    }

    void Cancela(HWND h, std::wstring& texto) {
        if (atual.empty()) return;
        Tira(texto);
        if (HIMC c = ImmGetContext(h)) { ImmNotifyIME(c, NI_COMPOSITIONSTR, CPS_CANCEL, 0); ImmReleaseContext(h, c); }
    }
};
