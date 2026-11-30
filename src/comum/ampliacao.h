#pragma once
#include <windows.h>
#include <dwmapi.h>
#include <commctrl.h>
#pragma comment(lib, "comctl32.lib")
#pragma comment(lib, "dwmapi.lib")

namespace ampliacao {

const UINT_PTR T_SAFETY = 0x4D4B, T_PHOTO = 0x4D4C, SUBCLASS = 0x414D504C;

inline RECT Visivel(HWND h) {
    RECT r;
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof(r)))) GetWindowRect(h, &r);
    return r;
}

inline void Mostrar(HWND h) {
    KillTimer(h, T_SAFETY);
    BOOL off = FALSE; DwmSetWindowAttribute(h, DWMWA_CLOAK, &off, sizeof(off));
    RedrawWindow(h, nullptr, nullptr, RDW_FRAME | RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
    SetWindowPos(h, nullptr, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    static UINT pronto = RegisterWindowMessageW(L"ShellAmpliarPronto");
    if (HWND s = FindWindowW(L"ShellMensagens", nullptr)) PostMessageW(s, pronto, (WPARAM)h, 0);
}

inline void CALLBACK Seguranca(HWND h, UINT, UINT_PTR, DWORD) { Mostrar(h); }
inline void CALLBACK Foto(HWND h, UINT, UINT_PTR id, DWORD) {
    KillTimer(h, id);
    static UINT msg = RegisterWindowMessageW(L"ShellAmpliarFoto");
    if (HWND s = FindWindowW(L"ShellMensagens", nullptr)) PostMessageW(s, msg, (WPARAM)h, 0);
}

inline LRESULT CALLBACK Sub(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR) {
    static UINT msg = RegisterWindowMessageW(L"MacJanelaMostrar");
    if (m == msg && msg) { Mostrar(h); return 1; }
    return DefSubclassProc(h, m, w, l);
}

const UINT_PTR T_VERDE = 0x4D4F;
inline void CALLBACK VerdeTick(HWND h, UINT, UINT_PTR id, DWORD) {
    KillTimer(h, id);
    if (!RemovePropW(h, L"MacVerdeEspera") || GetAsyncKeyState(VK_LBUTTON) < 0) return;
    POINT c; GetCursorPos(&c);
    POINT p = c; ScreenToClient(h, &p);
    float k = GetDpiForWindow(h) / 96.f; if (k <= 0) k = 1;
    if (p.x < 54 * k || p.x > 84 * k || p.y < 0 || p.y > 52 * k) return;
    static UINT msg = RegisterWindowMessageW(L"ShellMenuVerde");
    if (HWND sh = FindWindowW(L"ShellMensagens", nullptr)) PostMessageW(sh, msg, (WPARAM)h, MAKELPARAM(c.x, c.y + 14));
}
inline void Verde(HWND h, bool over) {
    if (over) { if (!GetPropW(h, L"MacVerdeEspera")) { SetPropW(h, L"MacVerdeEspera", (HANDLE)1); SetTimer(h, T_VERDE, 650, VerdeTick); } }
    else if (RemovePropW(h, L"MacVerdeEspera")) KillTimer(h, T_VERDE);
}

inline void Alternar(HWND h) {
    Verde(h, false);
    int cmd = IsZoomed(h) ? SW_RESTORE : SW_MAXIMIZE;
    SetWindowSubclass(h, Sub, SUBCLASS, 0);
    BOOL noAnim = TRUE;
    DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &noAnim, sizeof(noAnim));
    RECT from = Visivel(h);
    struct Msg { unsigned long long hwnd; RECT from, to; int flags; COLORREF cap; } m{ (unsigned long long)(UINT_PTR)h, from, from, 4, RGB(0, 0, 0) };
    HWND sh = FindWindowW(L"ShellMensagens", nullptr);
    COPYDATASTRUCT cd{ 0x414D504C  , sizeof(m), &m };
    DWORD_PTR ok = 0;
    bool anim = sh && IsWindowVisible(h) && !IsIconic(h) &&
                SendMessageTimeoutW(sh, WM_COPYDATA, (WPARAM)h, (LPARAM)&cd, SMTO_ABORTIFHUNG, 400, &ok) && ok;
    if (anim) {
        BOOL on = TRUE; DwmSetWindowAttribute(h, DWMWA_CLOAK, &on, sizeof(on));
        SetTimer(h, T_SAFETY, 1500, Seguranca);
    }
    ShowWindow(h, cmd);
    if (anim) {
        UpdateWindow(h);
        SetTimer(h, T_PHOTO, 40, Foto);
    }
}

const UINT_PTR SUB_ABRIR = 0x41425249, T_ABRIR = 0x4D4D, T_ABRIR_SEG = 0x4D4E;

inline void AbrirMostrar(HWND h) {
    KillTimer(h, T_ABRIR); KillTimer(h, T_ABRIR_SEG);
    RemovePropW(h, L"MacJanelaAbrindoAvisou");
    if (!RemovePropW(h, L"MacJanelaAbrindo")) return;
    BOOL off = FALSE; DwmSetWindowAttribute(h, DWMWA_CLOAK, &off, sizeof(off));
    SetWindowPos(h, nullptr, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
}
inline void CALLBACK AbrirSeg(HWND h, UINT, UINT_PTR, DWORD) { AbrirMostrar(h); }
inline void CALLBACK AbrirPronto(HWND h, UINT, UINT_PTR id, DWORD) {
    KillTimer(h, id);
    if (!GetPropW(h, L"MacJanelaAbrindo") || GetPropW(h, L"MacJanelaAbrindoAvisou")) return;
    SetPropW(h, L"MacJanelaAbrindoAvisou", (HANDLE)1);
    DwmFlush();
    static UINT msg = RegisterWindowMessageW(L"ShellJanelaAbrir");
    HWND sh = FindWindowW(L"ShellMensagens", nullptr);
    if (!sh || !PostMessageW(sh, msg, (WPARAM)h, 0)) AbrirMostrar(h);
}
inline bool AnimaJanela(HWND h) {
    if (IsZoomed(h) || IsIconic(h) || GetAsyncKeyState(VK_LBUTTON) < 0) return false;
    RECT r; GetWindowRect(h, &r);
    if (r.right - r.left < 200 || r.bottom - r.top < 120) return false;
    return FindWindowW(L"ShellMensagens", nullptr) != nullptr;
}
inline LRESULT CALLBACK SubAbrir(HWND h, UINT m, WPARAM w, LPARAM l, UINT_PTR, DWORD_PTR) {
    static UINT abriu = RegisterWindowMessageW(L"MacJanelaAbriu");
    if (m == abriu && abriu) { AbrirMostrar(h); return 1; }
    bool showing = (m == WM_SHOWWINDOW && w) ||
                   (m == WM_WINDOWPOSCHANGING && l && (((WINDOWPOS*)l)->flags & SWP_SHOWWINDOW) && !IsWindowVisible(h));
    if (showing && !GetPropW(h, L"MacJanelaAbrindo") && AnimaJanela(h)) {
        BOOL on = TRUE, already = FALSE;
        DwmGetWindowAttribute(h, DWMWA_CLOAKED, &already, sizeof(already));
        if (SUCCEEDED(DwmSetWindowAttribute(h, DWMWA_CLOAK, &on, sizeof(on)))) {
            SetPropW(h, L"MacJanelaAbrindo", (HANDLE)1);
            SetTimer(h, T_ABRIR, already ? 400 : 250, AbrirPronto);
            SetTimer(h, T_ABRIR_SEG, 1200, AbrirSeg);
        }
    }
    if (m == WM_PAINT && GetPropW(h, L"MacJanelaAbrindo") && !GetPropW(h, L"MacJanelaAbrindoAvisou")) {
        LRESULT r = DefSubclassProc(h, m, w, l);
        SetTimer(h, T_ABRIR, 16, AbrirPronto);
        return r;
    }
    if (m == WM_WINDOWPOSCHANGING && l && (((WINDOWPOS*)l)->flags & SWP_HIDEWINDOW) && IsWindowVisible(h) && !IsIconic(h) &&
        !GetPropW(h, L"MacJanelaAbrindo")) {
        BOOL cl = FALSE;
        if (!(SUCCEEDED(DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cl, sizeof(cl))) && cl)) {
            static UINT msg = RegisterWindowMessageW(L"ShellJanelaFechar");
            DWORD_PTR ok = 0;
            if (HWND sh = FindWindowW(L"ShellMensagens", nullptr)) SendMessageTimeoutW(sh, msg, (WPARAM)h, 0, SMTO_ABORTIFHUNG, 150, &ok);
        }
    }
    if (m == WM_NCDESTROY) RemoveWindowSubclass(h, SubAbrir, SUB_ABRIR);
    return DefSubclassProc(h, m, w, l);
}
inline void Janela(HWND h) { if (h) SetWindowSubclass(h, SubAbrir, SUB_ABRIR, 0); }
inline void Revelar(HWND h) {
    if (GetPropW(h, L"MacJanelaAbrindo")) { if (!GetPropW(h, L"MacJanelaAbrindoAvisou")) AbrirPronto(h, 0, T_ABRIR, 0); return; }
    BOOL off = FALSE; DwmSetWindowAttribute(h, DWMWA_CLOAK, &off, sizeof(off));
}

}
