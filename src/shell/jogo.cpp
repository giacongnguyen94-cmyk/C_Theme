#include "shell.h"
#include <shlobj.h>
#include <shellapi.h>
#include <atomic>

namespace {

std::atomic<bool> g_on{ false };
bool g_frente = false;
bool g_enabled = true;
DWORD g_pid = 0;
int g_gone = 0;
std::wstring g_name;
std::vector<std::wstring> g_extra;

const wchar_t* CLASSES[] = { L"UnrealWindow", L"UnityWndClass", L"SDL_app", L"GLFW30", L"Valve001", L"CryENGINE", L"RiotWindowClass",
                             L"LWJGL", L"SFML_Window", L"OgreD3D11Wnd", L"TankWindowClass" };
const wchar_t* PATHS[] = { L"\\steamapps\\common\\", L"\\epic games\\", L"\\riot games\\", L"\\xboxgames\\", L"\\ea games\\",
                           L"\\electronic arts\\", L"\\ubisoft game launcher\\games\\", L"\\gog galaxy\\games\\", L"\\rockstar games\\",
                           L"\\call of duty\\", L"\\overwatch\\" };
const wchar_t* NOT_GAMES[] = { L"chrome.exe", L"msedge.exe", L"firefox.exe", L"opera.exe", L"brave.exe", L"vivaldi.exe", L"vlc.exe",
                               L"mpc-hc64.exe", L"mpc-be64.exe", L"mpv.exe", L"potplayermini64.exe", L"powerpnt.exe", L"obs64.exe",
                               L"steam.exe", L"steamwebhelper.exe", L"epicgameslauncher.exe", L"explorer.exe", L"applicationframehost.exe",
                               L"riot client.exe", L"riotclientux.exe", L"riotclientuxrender.exe", L"riotclientservices.exe",
                               L"eadesktop.exe", L"ealauncher.exe", L"upc.exe", L"ubisoftconnect.exe", L"battle.net.exe",
                               L"galaxyclient.exe", L"rockstarlauncher.exe", L"epicwebhelper.exe", L"hoyoplay.exe" };

std::wstring Lower(std::wstring s) { for (auto& c : s) c = towlower(c); return s; }

void LoadExtra() {
    g_extra.clear();
    PWSTR p = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &p))) return;
    std::wstring f = std::wstring(p) + L"\\Shell\\jogos.txt";
    CoTaskMemFree(p);
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, f.c_str(), L"r, ccs=UTF-8") || !fp) return;
    wchar_t line[512];
    while (fgetws(line, 512, fp)) {
        std::wstring s = line;
        while (!s.empty() && iswspace(s.back())) s.pop_back();
        if (!s.empty() && s[0] != L'#') g_extra.push_back(Lower(s));
    }
    fclose(fp);
}

std::wstring ExePath(DWORD pid) {
    HANDLE ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!ph) return L"";
    wchar_t path[MAX_PATH] = {}; DWORD n = MAX_PATH;
    QueryFullProcessImageNameW(ph, 0, path, &n);
    CloseHandle(ph);
    return Lower(path);
}

bool CoversMonitor(HWND h) {
    MONITORINFO mi{ sizeof(mi) };
    if (!GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mi)) return false;
    RECT r; if (!GetWindowRect(h, &r)) return false;
    return r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom;
}

bool IsGame(HWND fg, DWORD pid, std::wstring& exe, const wchar_t*& why) {
    if (!fg || !pid || pid == GetCurrentProcessId() || apps::IsShellWindow(fg)) return false;
    wchar_t cls[64] = {}; GetClassNameW(fg, cls, 64);
    if (mesa::IsDeskClass(cls)) return false;
    std::wstring path = ExePath(pid);
    exe = path.substr(path.find_last_of(L'\\') + 1);
    if (exe.empty() || exe.find(L"c_theme") != std::wstring::npos) return false;
    for (auto n : NOT_GAMES) if (exe == n) return false;
    for (auto& e : g_extra) if (exe == e || path.find(e) != std::wstring::npos) { why = L"jogos.txt"; return true; }
    for (auto c : CLASSES) if (!wcscmp(cls, c)) { why = L"motor de jogo"; return true; }
    for (auto p : PATHS) if (path.find(p) != std::wstring::npos) { why = L"pasta de jogos"; return true; }
    QUERY_USER_NOTIFICATION_STATE q{};
    if (SUCCEEDED(SHQueryUserNotificationState(&q)) && q == QUNS_RUNNING_D3D_FULL_SCREEN && CoversMonitor(fg)) { why = L"Direct3D em tela cheia"; return true; }
    return false;
}

bool HasWindow(DWORD pid) {
    struct C { DWORD pid; bool found; } c{ pid, false };
    EnumWindows([](HWND h, LPARAM l) -> BOOL {
        auto* c = (C*)l;
        DWORD p = 0; GetWindowThreadProcessId(h, &p);
        if (p == c->pid && IsWindowVisible(h)) { c->found = true; return FALSE; }
        return TRUE;
    }, (LPARAM)&c);
    return c.found;
}

struct Gancho { WINEVENTPROC fn; DWORD flags; };
std::vector<Gancho> g_ganchos;
HWINEVENTHOOK g_posicao;
DWORD g_posicaoFlags;
unsigned g_avisos, g_deJanela;
void CALLBACK Posicao(HWINEVENTHOOK hk, DWORD ev, HWND h, LONG obj, LONG child, DWORD tid, DWORD t) {
    g_avisos++;
    if (obj != OBJID_WINDOW || !h) return;
    g_deJanela++;
    static const DWORD eu = GetCurrentProcessId();
    int proprio = -1;
    auto lista = g_ganchos;
    for (auto& g : lista) {
        if ((g.flags & WINEVENT_SKIPOWNPROCESS) && !(g_posicaoFlags & WINEVENT_SKIPOWNPROCESS)) {
            if (proprio < 0) { DWORD pid = 0; GetWindowThreadProcessId(h, &pid); proprio = pid == eu; }
            if (proprio) continue;
        }
        g.fn(hk, ev, h, obj, child, tid, t);
    }
}
void Ganchos(bool on) {
    if (g_posicao) { UnhookWinEvent(g_posicao); g_posicao = nullptr; }
    if (!on || g_ganchos.empty()) return;
    bool todosSemProprio = true;
    for (auto& g : g_ganchos) if (!(g.flags & WINEVENT_SKIPOWNPROCESS)) todosSemProprio = false;
    g_posicaoFlags = WINEVENT_OUTOFCONTEXT | (todosSemProprio ? WINEVENT_SKIPOWNPROCESS : 0);
    g_posicao = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, nullptr, Posicao, 0, 0, g_posicaoFlags);
}

void Eco(bool on) {
    SetPriorityClass(GetCurrentProcess(), on ? BELOW_NORMAL_PRIORITY_CLASS : NORMAL_PRIORITY_CLASS);
    PROCESS_POWER_THROTTLING_STATE s{ PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
                                      on ? (ULONG)PROCESS_POWER_THROTTLING_EXECUTION_SPEED : 0UL };
    SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s, sizeof(s));
}

void Apply(bool on) {
    g_on = on;
    g_frente = on;
    Log(on ? L"modo jogo: ligado (%ls, pid %lu)" : L"modo jogo: desligado (%ls fechou)", g_name.c_str(), g_pid);
    backdrop::Reload();
    ponteiro::Pausar(on);
    revelar::Pausar(on);
    cantos::Pausar(on);
    Ganchos(!on);
    Eco(on);
    if (!on) mesa::DepoisDoJogo();
}

void Check(HWND fg) {
    if (!g_enabled) return;
    if (g_on) {
        DWORD fp = 0; GetWindowThreadProcessId(fg, &fp);
        bool frente = fp == g_pid;
        if (frente != g_frente) { g_frente = frente; backdrop::Reload(); }
        if (HasWindow(g_pid)) { g_gone = 0; return; }
        if (++g_gone < 2) return;
        Apply(false);
        g_pid = 0; g_gone = 0;
        return;
    }
    DWORD pid = 0; GetWindowThreadProcessId(fg, &pid);
    std::wstring exe; const wchar_t* why = L"";
    if (!IsGame(fg, pid, exe, why)) return;
    g_pid = pid; g_name = exe; g_gone = 0;
    Log(L"modo jogo: %ls detectado (%ls)", exe.c_str(), why);
    Apply(true);
}

void CALLBACK Tick(HWND, UINT, UINT_PTR, DWORD) {
    Check(GetForegroundWindow());
    static int n = 0;
    if (++n % 30 == 0 && g_avisos) {
        Log(L"posição: %u avisos em 60 s, %u de janela repassados a %zu (antes cada um chegava %zu vezes)", g_avisos, g_deJanela, g_ganchos.size(), g_ganchos.size());
        g_avisos = g_deJanela = 0;
    }
}

}

void jogo::Start() {
    Reload();
    SetTimer(nullptr, 0, 2000, Tick);
}

void jogo::Reload() {
    bool was = g_enabled;
    g_enabled = shell::Setting(L"modo_jogo", L"1") != L"0";
    LoadExtra();
    if (was && !g_enabled && g_on) { Apply(false); g_pid = 0; }
}

void jogo::Foreground(HWND h) { Check(h); }

void jogo::GanchoPosicao(WINEVENTPROC fn, DWORD flags) {
    g_ganchos.push_back({ fn, flags });
    Ganchos(!g_on);
}
void jogo::SoltarPosicao(WINEVENTPROC fn) {
    for (size_t i = 0; i < g_ganchos.size(); i++)
        if (g_ganchos[i].fn == fn) { g_ganchos.erase(g_ganchos.begin() + i); Ganchos(!g_on); return; }
}
bool jogo::Ativo() { return g_on; }
bool jogo::VidroPausado() { return g_on && g_frente; }
