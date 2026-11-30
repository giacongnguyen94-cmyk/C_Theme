#include "shell.h"
#include <algorithm>

namespace {

const UINT_PTR T_CANTO = 0x4341;
UINT_PTR g_timer;
UINT g_ritmo = 50;
int g_armed = -1;
DWORD g_arriveAt;
int g_pending = -1;

const wchar_t* KEYS[4] = { L"canto_se", L"canto_sd", L"canto_ie", L"canto_id" };

std::wstring ActionOf(int c) { return shell::Setting(KEYS[c], c == 3 ? L"nota" : L"nada"); }

bool FullscreenInFront(const RECT& mon) {
    HWND fg = GetForegroundWindow();
    if (!fg) return false;
    wchar_t cls[64] = {}; GetClassNameW(fg, cls, 64);
    if (mesa::IsDeskClass(cls)) return false;
    RECT r; GetWindowRect(fg, &r);
    return r.left <= mon.left && r.top <= mon.top && r.right >= mon.right && r.bottom >= mon.bottom && !(GetWindowLongW(fg, GWL_STYLE) & WS_CAPTION);
}

void Run(int c) {
    std::wstring a = ActionOf(c);
    Log(L"cantos: %ls -> %ls", KEYS[c], a.c_str());
    if (a == L"mission") missioncontrol::Toggle();
    else if (a == L"janelas") {
        HWND fg = GetForegroundWindow();
        HWND root = fg ? GetAncestor(fg, GA_ROOTOWNER) : nullptr;
        apps::Refresh();
        if (App* ap = root && !apps::IsShellWindow(root) ? apps::OfWindow(root) : nullptr) missioncontrol::ToggleApp(ap->id, ap->name);
    }
    else if (a == L"mesa") mesa::WinKey('D');
    else if (a == L"launchpad") launchpad::Toggle();
    else if (a == L"notificacoes") notificacoes::Toggle();
    else if (a == L"central") central::Toggle();
    else if (a == L"spotlight") spotlight::Toggle();
    else if (a == L"bloquear") bloqueio::Lock();
    else if (a == L"tela") PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER, 2);
}

void CALLBACK Tick(HWND, UINT, UINT_PTR, DWORD) {
    POINT p;
    if (!GetCursorPos(&p)) return;
    MONITORINFO mi{ sizeof(mi) };
    if (!GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mi)) return;
    RECT m = mi.rcMonitor;
    {
        bool perto = (p.x <= m.left + 240 || p.x >= m.right - 240) && (p.y <= m.top + 240 || p.y >= m.bottom - 240);
        UINT ms = perto || g_pending >= 0 ? 50 : 150;
        if (ms != g_ritmo && g_timer) { g_ritmo = ms; g_timer = SetTimer(nullptr, g_timer, ms, Tick); }
    }
    const int E = 2;
    bool L = p.x <= m.left + E, R = p.x >= m.right - 1 - E, T = p.y <= m.top + E, B = p.y >= m.bottom - 1 - E;
    int c = T && L ? 0 : T && R ? 1 : B && L ? 2 : B && R ? 3 : -1;
    if (c < 0) { g_armed = g_pending = -1; return; }
    if (c == g_armed) return;
    std::wstring a = ActionOf(c);
    if (a == L"nada" || a == L"nota") { g_armed = c; return; }
    if (GetAsyncKeyState(VK_LBUTTON) < 0 || GetAsyncKeyState(VK_RBUTTON) < 0 || FullscreenInFront(m)) { g_armed = c; return; }
    if (g_pending != c) { g_pending = c; g_arriveAt = GetTickCount(); return; }
    if (GetTickCount() - g_arriveAt < 120) return;
    g_armed = c; g_pending = -1;
    Run(c);
}

}

void cantos::Start() {
    g_timer = SetTimer(nullptr, T_CANTO, 50, Tick); g_ritmo = 50;
}

void cantos::Pausar(bool p) {
    if (p && g_timer) { KillTimer(nullptr, g_timer); g_timer = 0; }
    else if (!p && !g_timer) { g_timer = SetTimer(nullptr, T_CANTO, 50, Tick); g_ritmo = 50; }
}

bool cantos::NotaRapida() { return ActionOf(3) == L"nota"; }
