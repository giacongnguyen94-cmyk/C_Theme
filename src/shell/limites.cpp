#include "shell.h"
#include <dwmapi.h>
#include <algorithm>
#include <cmath>
#include <vector>
#include <map>
#include <set>
#include <thread>
#include <mutex>

namespace {

HWINEVENTHOOK g_move, g_show;

bool Candidate(HWND h) {
    if (!IsWindow(h) || GetAncestor(h, GA_ROOT) != h || !IsWindowVisible(h) || IsIconic(h) || IsZoomed(h)) return false;
    LONG st = GetWindowLongW(h, GWL_STYLE), ex = GetWindowLongW(h, GWL_EXSTYLE);
    if ((st & WS_CHILD) || (ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST))) return false;
    if (!(st & WS_CAPTION) && !(st & WS_THICKFRAME)) return false;
    if (shell::Nossa(h)) return false;
    if (palco::Estacionada(h)) return false;
    if (GetPropW(h, L"MacJanelaAmpliada")) return false;
    return true;
}

std::vector<HWND> g_sliding;
std::mutex g_slideMx;

void SlideThread(HWND h, RECT from, RECT to) {
    const double DUR = 180;
    double t0 = anim::Now();
    for (;;) {
        DwmFlush();
        double u = std::min(1.0, (anim::Now() - t0) / DUR);
        double e = 1 - (1 - u) * (1 - u) * (1 - u);
        auto lerp = [e](LONG a, LONG b) { return (int)std::lround(a + (b - a) * e); };
        if (!IsWindow(h) || IsZoomed(h) || IsIconic(h)) break;
        SetWindowPos(h, nullptr, lerp(from.left, to.left), lerp(from.top, to.top), lerp(from.right, to.right) - lerp(from.left, to.left),
                     lerp(from.bottom, to.bottom) - lerp(from.top, to.top), SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        if (u >= 1) break;
    }
    std::lock_guard<std::mutex> k(g_slideMx);
    g_sliding.erase(std::remove(g_sliding.begin(), g_sliding.end(), h), g_sliding.end());
}

bool InMoveSize(HWND h) {
    GUITHREADINFO gi{ sizeof(gi) };
    return GetGUIThreadInfo(GetWindowThreadProcessId(h, nullptr), &gi) && (gi.flags & GUI_INMOVESIZE) && gi.hwndMoveSize == h;
}

void Clamp(HWND h, bool naHora = false) {
    if (!Candidate(h) || InMoveSize(h)) return;
    RECT wr, vis;
    GetWindowRect(h, &wr);
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &vis, sizeof(vis)))) vis = wr;
    if (wr.left <= -30000 || wr.top <= -30000) return;
    RECT box;
    if (GetPropW(h, L"MacJanela") && GetWindowRgnBox(h, &box) != ERROR && box.right > box.left)
        vis = { wr.left + box.left, wr.top + box.top, wr.left + box.right, wr.top + box.bottom };
    MONITORINFO mi{ sizeof(mi) };
    HMONITOR hm = MonitorFromRect(&vis, MONITOR_DEFAULTTONEAREST);
    if (!GetMonitorInfoW(hm, &mi)) return;
    RECT wa = shell::WorkAreaFor(hm), mon = mi.rcMonitor;
    if (vis.left <= mon.left && vis.top <= mon.top && vis.right >= mon.right && vis.bottom >= mon.bottom) return;
    if (EqualRect(&wa, &mon)) return;
    int w = vis.right - vis.left, hh = vis.bottom - vis.top;
    if (w < 120 || hh < 80) return;
    int dy = 0, newH = hh;
    if (vis.top < wa.top) dy = wa.top - vis.top;
    else if (vis.bottom > wa.bottom) dy = -std::min(vis.bottom - wa.bottom, vis.top - wa.top);
    bool resizable = (GetWindowLongW(h, GWL_STYLE) & WS_THICKFRAME) || GetPropW(h, L"MacJanela");
    if (vis.top + dy + newH > wa.bottom && resizable) newH = wa.bottom - (vis.top + dy);
    int dx = 0, newW = w;
    if (dock::Posicao() != 0 && hm == dock::MonitorHandle()) {
        if (dock::Posicao() == 1 && vis.left < wa.left) dx = wa.left - vis.left;
        else if (dock::Posicao() == 2 && vis.right > wa.right) dx = -std::min((int)(vis.right - wa.right), std::max(0, (int)(vis.left - wa.left)));
        if (dock::Posicao() == 2 && vis.left + dx + newW > wa.right && resizable) newW = std::max(120, (int)(wa.right - (vis.left + dx)));
    }
    if (!dy && newH == hh && !dx && newW == w) return;
    {
        std::lock_guard<std::mutex> k(g_slideMx);
        if (std::find(g_sliding.begin(), g_sliding.end(), h) != g_sliding.end()) return;
        g_sliding.push_back(h);
    }
    int bt = vis.top - wr.top, bb = wr.bottom - vis.bottom;
    int bl = vis.left - wr.left, brr = wr.right - vis.right;
    RECT to{ wr.left + dx, wr.top + dy, wr.left + dx + newW + bl + brr, wr.top + dy + newH + bt + bb };
    static UINT msgMove = RegisterWindowMessageW(L"MacJanelaMover");
    DWORD_PTR ok = 0;
    if (naHora) {
        SetWindowPos(h, nullptr, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        std::lock_guard<std::mutex> k(g_slideMx);
        g_sliding.erase(std::remove(g_sliding.begin(), g_sliding.end(), h), g_sliding.end());
    } else if (!dx && newW == w && GetPropW(h, L"MacJanela") &&
        SendMessageTimeoutW(h, msgMove, (WPARAM)(INT_PTR)dy, (LPARAM)(to.bottom - to.top), SMTO_ABORTIFHUNG, 300, &ok) && ok) {
        std::lock_guard<std::mutex> k(g_slideMx);
        g_sliding.erase(std::remove(g_sliding.begin(), g_sliding.end(), h), g_sliding.end());
    } else {
        std::thread(SlideThread, h, wr, to).detach();
    }
    wchar_t cls[64] = {}; GetClassNameW(h, cls, 64);
    Log(L"limites: %ls voltando para a área%ls (dx %d, dy %d, altura %d -> %d, largura %d -> %d)", cls, naHora ? L" na hora" : L"", dx, dy, hh, newH, w, newW);
}

void CALLBACK OnMoveEnd(HWINEVENTHOOK, DWORD, HWND h, LONG obj, LONG child, DWORD, DWORD) {
    if (obj == OBJID_WINDOW && child == CHILDID_SELF) Clamp(h);
}

struct Recheck { HWND h; DWORD at; };
std::vector<Recheck> g_rechecks;
UINT_PTR g_recheckTimer;

void CALLBACK RecheckTick(HWND, UINT, UINT_PTR, DWORD) {
    DWORD now = GetTickCount();
    std::vector<HWND> due;
    for (size_t i = 0; i < g_rechecks.size();)
        if ((int)(now - g_rechecks[i].at) >= 0) { due.push_back(g_rechecks[i].h); g_rechecks.erase(g_rechecks.begin() + i); }
        else i++;
    if (g_rechecks.empty() && g_recheckTimer) { KillTimer(nullptr, g_recheckTimer); g_recheckTimer = 0; }
    for (HWND h : due) {
        if (h) Clamp(h);
        else EnumWindows([](HWND w, LPARAM) -> BOOL { if (Candidate(w)) Clamp(w); return TRUE; }, 0);
    }
}

void Later(HWND h, std::initializer_list<DWORD> delays) {
    DWORD now = GetTickCount();
    for (DWORD d : delays) g_rechecks.push_back({ h, now + d });
    if (!g_recheckTimer) g_recheckTimer = SetTimer(nullptr, 0, 150, RecheckTick);
}

void CALLBACK OnShow(HWINEVENTHOOK, DWORD, HWND h, LONG obj, LONG child, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || child != CHILDID_SELF || !Candidate(h)) return;
    if (GetPropW(h, L"ShellLimiteVisto")) return;
    SetPropW(h, L"ShellLimiteVisto", (HANDLE)1);
    Clamp(h, true);
    Later(h, { 600, 1800, 4500 });
}

}

void limites::Start() {
    if (shell::Setting(L"limitar_janelas", L"1") != L"1") return;
    if (!g_move) g_move = SetWinEventHook(EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND, nullptr, OnMoveEnd, 0, 0, WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    if (!g_show) g_show = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, nullptr, OnShow, 0, 0, WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    EnumWindows([](HWND h, LPARAM) -> BOOL { if (Candidate(h)) { SetPropW(h, L"ShellLimiteVisto", (HANDLE)1); Clamp(h); } return TRUE; }, 0);
    Later(nullptr, { 2500, 8000, 20000 });
}

void limites::Stop() {
    if (g_move) { UnhookWinEvent(g_move); g_move = nullptr; }
    if (g_show) { UnhookWinEvent(g_show); g_show = nullptr; }
    if (g_recheckTimer) { KillTimer(nullptr, g_recheckTimer); g_recheckTimer = 0; }
    g_rechecks.clear();
}

void limites::Maximizada(HWND h) {
    static std::set<HWND> feitas;
    static std::map<HWND, std::pair<RECT, int>> antes;
    if (!h) return;
    if (!IsZoomed(h) || IsIconic(h)) { feitas.erase(h); antes.erase(h); return; }
    if (!IsWindowVisible(h) || apps::IsShellWindow(h) || feitas.count(h)) return;
    if ((GetWindowLongW(h, GWL_STYLE) & WS_CAPTION) != WS_CAPTION || GetPropW(h, L"MacJanela")) return;
    HMONITOR hm = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    RECT wa = shell::WorkAreaFor(hm), wr, fb;
    if (!GetWindowRect(h, &wr)) return;
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &fb, sizeof(fb)))) fb = wr;
    UINT dpi = GetDpiForWindow(h);
    int borda = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi) + 2;
    if (fb.top >= wa.top - borda && fb.bottom <= wa.bottom + borda) return;
    if (feitas.size() > 64) feitas.clear();
    if (antes.size() > 64) antes.clear();
    static std::map<HWND, DWORD> quando;
    if (quando.size() > 64) quando.clear();
    auto& a = antes[h];
    if (a.second > 0 && EqualRect(&a.first, &wr) && GetTickCount() - quando[h] < 300) return;
    if (a.second >= 3 || (a.second > 0 && EqualRect(&a.first, &wr))) {
        feitas.insert(h);
        wchar_t c[64] = {}; GetClassNameW(h, c, 64);
        Log(L"limites: maximizada '%ls' fica onde o programa quer (insistiu)", c);
        return;
    }
    a.first = wr; a.second++;
    quando[h] = GetTickCount();
    int dl = fb.left - wr.left, dt = fb.top - wr.top, dr = wr.right - fb.right, db = wr.bottom - fb.bottom;
    SetWindowPos(h, nullptr, wa.left - dl, wa.top - dt, (wa.right - wa.left) + dl + dr, (wa.bottom - wa.top) + dt + db,
                 SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
    wchar_t c[64] = {}; GetClassNameW(h, c, 64);
    Log(L"limites: maximizada '%ls' por cima da barra/do Dock: volta para a área de trabalho", c);
}
