#include "shell.h"
#include "../comum/simbolos.h"
#include "../comum/ajustes_arquivo.h"
#include "../comum/idioma.h"
#include "../menu/context_menu.h"
#include <shlobj.h>
#include <propkey.h>
#include <dwmapi.h>
#include <share.h>
#include <cstdarg>
#include <map>
#include <thread>
#include <atomic>
#include <mutex>
#include <condition_variable>
#include <mmsystem.h>
#pragma comment(lib, "winmm.lib")

HINSTANCE shell::inst;
std::wstring shell::dir;
bool shell::nativo;

DWORD shell::SemProprio() { return nativo ? 0 : WINEVENT_SKIPOWNPROCESS; }

void shell::ThreadDeGancho() {
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    THREAD_POWER_THROTTLING_STATE s{ THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED, 0 };
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &s, sizeof(s));
}

bool shell::Nossa(HWND h) {
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    if (pid != GetCurrentProcessId()) return false;
    if (!nativo) return true;
    return (HINSTANCE)GetWindowLongPtrW(h, GWLP_HINSTANCE) == inst || apps::IsShellWindow(h);
}

static FILE* g_log;
static HWND g_msg;
static UINT WM_SHELLHOOK;
static RECT g_origWork;
static std::vector<HWND> g_hiddenBars;
static std::map<std::wstring, std::wstring> g_settings;
static bool g_quitting;
static bool g_crashed, g_sessionEnding;

const ULONG_PTR KEY_MARK = 0x53484C4C;
const UINT WM_APP_LAUNCHPAD = WM_APP + 30, WM_APP_SETTINGS = WM_APP + 31, WM_APP_MISSION = WM_APP + 32, WM_APP_SNAP = WM_APP + 33, WM_APP_SPOTLIGHT = WM_APP + 34, WM_APP_MONITOR = WM_APP + 35, WM_APP_SWITCH = WM_APP + 36, WM_APP_SWITCH_KEY = WM_APP + 37, WM_APP_SWITCH_END = WM_APP + 38;
static std::atomic<bool> g_altTab;
static HHOOK g_kbHook;
static bool g_winDown, g_winCombo, g_winEaten, g_spaceHeld, g_tabHeld;
static DWORD g_winVk, g_winAt;
static bool g_winPassed;

static void Inject(DWORD vk, bool up) {
    INPUT in{ INPUT_KEYBOARD };
    in.ki.wVk = (WORD)vk;
    in.ki.dwFlags = (up ? KEYEVENTF_KEYUP : 0) | (vk == VK_LWIN || vk == VK_RWIN ? KEYEVENTF_EXTENDEDKEY : 0);
    in.ki.dwExtraInfo = KEY_MARK;
    SendInput(1, &in, sizeof(in));
}

const UINT WM_APP_LOCK = WM_APP + 39, WM_APP_WINKEY = WM_APP + 40, WM_APP_CAPTURA = WM_APP + 41;
static bool g_capturaExe;
const UINT WM_APP_MACKEY = WM_APP + 43;
const UINT WM_APP_EXPOSE = WM_APP + 44;
static volatile bool g_macKeys = true;
static volatile bool g_winHVoz = false;
static volatile bool g_seletorMac = true;
static volatile int g_spotAtalho = 0;
static bool g_spotSegura;
static int LeAtalhoSpot() { std::wstring v = shell::Setting(L"atalho_spotlight", L"win"); return v == L"alt" ? 1 : v == L"ctrl" ? 2 : 0; }
static DWORD g_macKeyVk;
static DWORD g_capKey;
static bool g_fullHook = true;
const UINT WM_APP_VOLUME = WM_APP + 42;
const UINT WM_APP_SIRI = WM_APP + 45;
static bool g_volumeKeys = true;

static LRESULT CALLBACK KeyHook(int code, WPARAM w, LPARAM l) {
    if (code == HC_ACTION && w == WM_KEYDOWN && ((KBDLLHOOKSTRUCT*)l)->vkCode == VK_CAPITAL) ilha::CapsLock();
    if (code == HC_ACTION && g_volumeKeys && !bloqueio::Active()) {
        auto* k = (KBDLLHOOKSTRUCT*)l;
        if (k->dwExtraInfo != KEY_MARK && (k->vkCode == VK_F14 || k->vkCode == VK_F15) && !central::SemBrilho()) {
            if (w == WM_KEYDOWN || w == WM_SYSKEYDOWN) PostMessageW(g_msg, WM_APP_VOLUME, k->vkCode, 0);
            return 1;
        }
        if (k->dwExtraInfo != KEY_MARK && (k->vkCode == VK_VOLUME_UP || k->vkCode == VK_VOLUME_DOWN || k->vkCode == VK_VOLUME_MUTE)) {
            if (w == WM_KEYDOWN || w == WM_SYSKEYDOWN) {
                bool fine = GetAsyncKeyState(VK_SHIFT) < 0 && GetAsyncKeyState(VK_MENU) < 0;
                PostMessageW(g_msg, WM_APP_VOLUME, k->vkCode, fine);
            }
            return 1;
        }
    }
    if (code == HC_ACTION && !bloqueio::Active()) {
        auto* k = (KBDLLHOOKSTRUCT*)l;
        DWORD vk = k->vkCode;
        if (g_spotAtalho && k->dwExtraInfo != KEY_MARK && vk == VK_SPACE) {
            bool down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
            bool alt = (k->flags & LLKHF_ALTDOWN) != 0, ctrl = GetAsyncKeyState(VK_CONTROL) < 0, shift = GetAsyncKeyState(VK_SHIFT) < 0;
            bool win = GetAsyncKeyState(VK_LWIN) < 0 || GetAsyncKeyState(VK_RWIN) < 0;
            bool combina = !shift && !win && (g_spotAtalho == 1 ? alt && !ctrl : ctrl && !alt);
            if (down && combina) {
                if (!g_spotSegura) {
                    if (alt) { Inject(0xE8, false); Inject(0xE8, true); }
                    PostMessageW(g_msg, WM_APP_SPOTLIGHT, 0, 0);
                }
                g_spotSegura = true;
                return 1;
            }
            if (!down && g_spotSegura) { g_spotSegura = false; return 1; }
        }
        if (k->dwExtraInfo != KEY_MARK && (vk == VK_MEDIA_PLAY_PAUSE || vk == VK_MEDIA_NEXT_TRACK || vk == VK_MEDIA_PREV_TRACK || vk == VK_MEDIA_STOP)) {
            if (w == WM_KEYDOWN || w == WM_SYSKEYDOWN) PostMessageW(g_msg, WM_APP_VOLUME, vk, 0);
            return 1;
        }
    }
    if (code == HC_ACTION && bloqueio::Active()) {
        auto* k = (KBDLLHOOKSTRUCT*)l;
        bool alt = (k->flags & LLKHF_ALTDOWN) != 0, ctrl = GetAsyncKeyState(VK_CONTROL) < 0;
        DWORD vk = k->vkCode;
        if (vk == VK_LWIN || vk == VK_RWIN || vk == VK_APPS) { g_winDown = false; return 1; }
        if ((alt && (vk == VK_TAB || vk == VK_ESCAPE || vk == VK_F4 || vk == VK_SPACE)) || (ctrl && vk == VK_ESCAPE)) return 1;
        g_altTab = false;
        return CallNextHookEx(g_kbHook, code, w, l);
    }
    if (!g_fullHook) return CallNextHookEx(g_kbHook, code, w, l);
    if (code == HC_ACTION) {
        auto* k = (KBDLLHOOKSTRUCT*)l;
        if (k->dwExtraInfo != KEY_MARK) {
            bool down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
            bool win = k->vkCode == VK_LWIN || k->vkCode == VK_RWIN;
            if (!win && g_winDown && GetAsyncKeyState(VK_LWIN) >= 0 && GetAsyncKeyState(VK_RWIN) >= 0) {
                g_winDown = false; g_capKey = 0; g_macKeyVk = 0;
            }
            if (g_altTab && k->vkCode != VK_LMENU && k->vkCode != VK_RMENU && k->vkCode != VK_MENU && GetAsyncKeyState(VK_MENU) >= 0) {
                g_altTab = false;
                PostMessageW(g_msg, WM_APP_SWITCH_END, 0, 0);
            }
            if (win) {
                auto mods = [] { return GetAsyncKeyState(VK_CONTROL) < 0 || GetAsyncKeyState(VK_SHIFT) < 0 || GetAsyncKeyState(VK_MENU) < 0; };
                if (shell::nativo) {
                    if (down) {
                        if (!g_winDown) { g_winDown = true; g_winCombo = mods(); g_winEaten = false; g_spaceHeld = false; g_tabHeld = false; g_winVk = k->vkCode; g_winAt = k->time; }
                    } else if (g_winDown) {
                        g_winDown = false;
                        if (!g_winCombo && k->time - g_winAt <= 1000) PostMessageW(g_msg, WM_APP_LAUNCHPAD, 0, 0);
                    }
                    return CallNextHookEx(g_kbHook, code, w, l);
                }
                if (down) {
                    if (!g_winDown) {
                        g_winDown = true; g_winCombo = mods(); g_winEaten = false; g_spaceHeld = false; g_tabHeld = false; g_winVk = k->vkCode; g_winAt = k->time;
                        g_winPassed = false;
                    }
                    return CallNextHookEx(g_kbHook, code, w, l);
                }
                if (g_winDown) {
                    g_winDown = false;
                    if (!g_winCombo && k->time - g_winAt <= 1000) PostMessageW(g_msg, WM_APP_LAUNCHPAD, 0, 0);
                    if (g_winPassed && !g_winEaten) return CallNextHookEx(g_kbHook, code, w, l);
                    Inject(0xE8, false); Inject(0xE8, true);
                    Inject(k->vkCode, true);
                    return 1;
                }
                return CallNextHookEx(g_kbHook, code, w, l);
            } else if (g_seletorMac && k->vkCode == VK_TAB && down && !g_winDown && GetAsyncKeyState(VK_MENU) < 0 && GetAsyncKeyState(VK_CONTROL) >= 0) {
                if (!g_altTab) { Inject(0xE8, false); Inject(0xE8, true); }
                g_altTab = true;
                PostMessageW(g_msg, WM_APP_SWITCH, GetAsyncKeyState(VK_SHIFT) < 0 ? (WPARAM)-1 : 1, 0);
                return 1;
            } else if (g_altTab && down && (k->vkCode == 'Q' || k->vkCode == 'H' || k->vkCode == VK_ESCAPE || k->vkCode == VK_LEFT || k->vkCode == VK_RIGHT)) {
                if (k->vkCode == VK_ESCAPE) g_altTab = false;
                PostMessageW(g_msg, WM_APP_SWITCH_KEY, k->vkCode, 0);
                return 1;
            } else if (g_altTab && !down && (k->vkCode == VK_LMENU || k->vkCode == VK_RMENU || k->vkCode == VK_MENU)) {
                g_altTab = false;
                PostMessageW(g_msg, WM_APP_SWITCH_END, 0, 0);
            } else if (k->vkCode == VK_ESCAPE && down && GetAsyncKeyState(VK_CONTROL) < 0 && GetAsyncKeyState(VK_SHIFT) < 0 && GetAsyncKeyState(VK_MENU) >= 0) {
                PostMessageW(g_msg, WM_APP_MONITOR, 0, 0);
                return 1;
            } else if (k->vkCode == VK_ESCAPE && down && GetAsyncKeyState(VK_CONTROL) < 0 && GetAsyncKeyState(VK_MENU) < 0 && GetAsyncKeyState(VK_SHIFT) >= 0) {
                PostMessageW(g_msg, WM_APP_MONITOR, 1, 0);
                return 1;
            } else if (k->vkCode == VK_SPACE && g_winDown && (!g_winCombo || g_winEaten) && g_spotAtalho == 0) {
                if (down && !g_spaceHeld) PostMessageW(g_msg, WM_APP_SPOTLIGHT, 0, 0);
                g_spaceHeld = down;
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (k->vkCode == VK_TAB && g_winDown && (!g_winCombo || g_winEaten)) {
                if (down && !g_tabHeld) PostMessageW(g_msg, WM_APP_MISSION, 0, 0);
                g_tabHeld = down;
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (g_winDown && down && (k->vkCode == VK_F12 || k->vkCode == VK_F8) && liquid::Leopard()) {
                static UINT openPanel = RegisterWindowMessageW(L"ShellAbrirPainel");
                PostMessageW(g_msg, openPanel, k->vkCode == VK_F12 ? 16 : 17, 0);
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (g_winDown && down && !g_winCombo && k->vkCode == 'S' && GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_CONTROL) >= 0 &&
                       GetAsyncKeyState(VK_MENU) >= 0 && siri::Pronta()) {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_SIRI, 0, 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && (k->vkCode == 'I' || k->vkCode == VK_TAB)) {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, k->vkCode == VK_TAB ? WM_APP_MISSION : WM_APP_SETTINGS, 0, 0);
                return 1;
            } else if (!shell::nativo && g_winDown && down && (k->vkCode == 'A' || k->vkCode == 'N') &&
                       GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_CONTROL) >= 0 && GetAsyncKeyState(VK_MENU) >= 0) {
                if (!g_winCombo) {
                    static UINT openPanel2 = RegisterWindowMessageW(L"ShellAbrirPainel");
                    PostMessageW(g_msg, openPanel2, k->vkCode == 'A' ? 9 : 10, 0);
                }
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (!shell::nativo && g_winDown && down && (k->vkCode == VK_LEFT || k->vkCode == VK_RIGHT) && GetAsyncKeyState(VK_CONTROL) >= 0 &&
                       GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_MENU) >= 0) {
                if (!g_winCombo) g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_SNAP, k->vkCode, 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && (k->vkCode == VK_UP || k->vkCode == VK_DOWN) &&
                       GetPropW(GetForegroundWindow(), L"MacJanela")) {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_SNAP, k->vkCode, 0);
                return 1;
            } else if (!shell::nativo && g_winDown && down && k->vkCode == 'Q' && GetAsyncKeyState(VK_CONTROL) < 0 && GetAsyncKeyState(VK_MENU) >= 0) {
                if (!g_winCombo) g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_LOCK, 0, 0);
                return 1;
            } else if (g_winDown && (k->vkCode == VK_UP || k->vkCode == VK_DOWN) && GetAsyncKeyState(VK_CONTROL) < 0 &&
                       GetAsyncKeyState(VK_MENU) >= 0 && GetAsyncKeyState(VK_SHIFT) >= 0) {
                if (down && g_macKeyVk != k->vkCode) PostMessageW(g_msg, k->vkCode == VK_UP ? WM_APP_MISSION : WM_APP_EXPOSE, 0, 0);
                g_macKeyVk = down ? k->vkCode : 0;
                if (!g_winCombo) g_winCombo = g_winEaten = true;
                return 1;
            } else if (g_macKeyVk && k->vkCode == g_macKeyVk && !down) {
                g_macKeyVk = 0;
                return 1;
            } else if (g_macKeys && g_winDown && down && (!g_winCombo || g_winEaten) && (k->vkCode == 'Q' || (k->vkCode == 'H' && !g_winHVoz) || k->vkCode == 'W') &&
                       GetAsyncKeyState(VK_CONTROL) >= 0 && GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_MENU) >= 0) {
                if (g_macKeyVk != k->vkCode) PostMessageW(g_msg, WM_APP_MACKEY, k->vkCode, 0);
                g_macKeyVk = k->vkCode;
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (g_macKeys && g_winDown && down && k->vkCode == 'F' && GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_MENU) >= 0 &&
                       [] { wchar_t c[32] = {}; HWND f = GetForegroundWindow(); return f && GetClassNameW(f, c, 32) && !wcscmp(c, L"QuickTimeJanela"); }()) {
                if (g_macKeyVk != k->vkCode) PostMessageW(GetForegroundWindow(), WM_KEYDOWN, 'F', 1);
                g_macKeyVk = k->vkCode;
                g_winCombo = g_winEaten = true;
                return 1;
            } else if (g_capKey && k->vkCode == g_capKey && !down) {
                g_capKey = 0;
                return 1;
            } else if (g_winDown && down && GetAsyncKeyState(VK_SHIFT) < 0 && GetAsyncKeyState(VK_MENU) >= 0 &&
                       (k->vkCode == '3' || k->vkCode == '4' || k->vkCode == '5' || k->vkCode == 'S') && g_capturaExe) {
                if (g_capKey != k->vkCode) {
                    g_capKey = k->vkCode;
                    Inject(0xE8, false); Inject(0xE8, true);
                    int kind = k->vkCode == 'S' ? 4 : (int)(k->vkCode - '0');
                    PostMessageW(g_msg, WM_APP_CAPTURA, kind, GetAsyncKeyState(VK_CONTROL) < 0 ? 1 : 0);
                }
                return 1;
            } else if (g_winDown && down && k->vkCode == 'S' && GetAsyncKeyState(VK_SHIFT) < 0 && GetAsyncKeyState(VK_CONTROL) >= 0 && mesa::Standalone()) {
                PostMessageW(g_msg, WM_APP_WINKEY, 'S', 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && !shell::nativo && k->vkCode == 'E' && GetAsyncKeyState(VK_SHIFT) >= 0 && GetAsyncKeyState(VK_CONTROL) >= 0) {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_WINKEY, 'E', 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && !shell::nativo && k->vkCode == 'D') {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_WINKEY, 'D', 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && mesa::Standalone() && (k->vkCode == 'E' || k->vkCode == 'R' || k->vkCode == 'D')) {
                g_winCombo = g_winEaten = true;
                PostMessageW(g_msg, WM_APP_WINKEY, k->vkCode, 0);
                return 1;
            } else if (g_winDown && down && !g_winCombo && shell::nativo) {
                g_winCombo = true;
            } else if (g_winDown && down && !g_winCombo) {
                g_winCombo = true;
                g_winPassed = true;
            }
        }
    }
    return CallNextHookEx(g_kbHook, code, w, l);
}

static void KeyThread() {
    shell::ThreadDeGancho();
    g_kbHook = SetWindowsHookExW(WH_KEYBOARD_LL, KeyHook, GetModuleHandleW(nullptr), 0);
    MSG m;
    while (GetMessageW(&m, nullptr, 0, 0)) {}
    if (g_kbHook) UnhookWindowsHookEx(g_kbHook);
}

static std::mutex g_logMx, g_logDisco;
static std::condition_variable g_logCv;
static std::wstring g_logFila;
static void LogGrava() {
    std::wstring s;
    { std::lock_guard<std::mutex> l(g_logMx); s.swap(g_logFila); }
    if (s.empty() || !g_log) return;
    std::lock_guard<std::mutex> d(g_logDisco);
    fputws(s.c_str(), g_log); fflush(g_log);
}
static void EsperaAjustes();
static void LogDescarrega() { EsperaAjustes(); LogGrava(); }

void Log(const wchar_t* fmt, ...) {
    if (!g_log) return;
    SYSTEMTIME st; GetLocalTime(&st);
    wchar_t pre[16]; swprintf_s(pre, L"%02d:%02d:%02d ", st.wHour, st.wMinute, st.wSecond);
    va_list a; va_start(a, fmt);
    va_list b; va_copy(b, a);
    int n = _vscwprintf(fmt, a);
    std::wstring linha;
    if (n > 0) { linha.resize((size_t)n + 1); vswprintf_s(linha.data(), linha.size(), fmt, b); linha.resize((size_t)n); }
    va_end(b); va_end(a);
    static std::once_flag once;
    std::call_once(once, [] {
        std::thread([] {
            for (;;) {
                { std::unique_lock<std::mutex> l(g_logMx); g_logCv.wait(l, [] { return !g_logFila.empty(); }); }
                LogGrava();
            }
        }).detach();
    });
    {
        std::lock_guard<std::mutex> l(g_logMx);
        if (g_logFila.size() < 4 * 1024 * 1024) { g_logFila += pre; g_logFila += linha; g_logFila += L'\n'; }
    }
    g_logCv.notify_one();
}

static SRWLOCK g_settingsLock = SRWLOCK_INIT;
std::wstring shell::Setting(const wchar_t* key, const wchar_t* def) {
    AcquireSRWLockShared(&g_settingsLock);
    auto it = g_settings.find(key);
    std::wstring r = it != g_settings.end() ? it->second : (def ? def : L"");
    ReleaseSRWLockShared(&g_settingsLock);
    return r;
}

static std::wstring SettingsPath() {
    PWSTR p = nullptr;
    std::wstring f;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &p))) { f = std::wstring(p) + L"\\Shell"; CoTaskMemFree(p); }
    CreateDirectoryW(f.c_str(), nullptr);
    return f + L"\\ajustes.txt";
}

static std::mutex g_ajMx;
static std::condition_variable g_ajCv;
static std::map<std::wstring, std::wstring> g_ajMapa;
static bool g_ajTem = false, g_ajOcupado = false;
static void EsperaAjustes() {
    std::unique_lock<std::mutex> l(g_ajMx);
    g_ajCv.wait_for(l, std::chrono::seconds(3), [] { return !g_ajTem && !g_ajOcupado; });
}
void shell::SetSetting(const wchar_t* key, const std::wstring& value) {
    std::map<std::wstring, std::wstring> copia;
    AcquireSRWLockExclusive(&g_settingsLock);
    g_settings[key] = value;
    copia = g_settings;
    ReleaseSRWLockExclusive(&g_settingsLock);
    { std::lock_guard<std::mutex> l(g_ajMx); g_ajMapa = std::move(copia); g_ajTem = true; }
    static std::once_flag umaVez;
    std::call_once(umaVez, [] {
        std::thread([] {
            for (;;) {
                std::map<std::wstring, std::wstring> m;
                {
                    std::unique_lock<std::mutex> l(g_ajMx);
                    g_ajCv.wait(l, [] { return g_ajTem; });
                    m.swap(g_ajMapa); g_ajTem = false; g_ajOcupado = true;
                }
                ajarq::Gravar(SettingsPath(), m);
                { std::lock_guard<std::mutex> l(g_ajMx); g_ajOcupado = false; }
                g_ajCv.notify_all();
            }
        }).detach();
    });
    g_ajCv.notify_all();
}

bool shell::OpenCalculator(const std::wstring& target) {
    std::wstring t = target;
    for (auto& c : t) c = towlower(c);
    auto ends = [&](const wchar_t* s) { size_t n = wcslen(s); return t.size() >= n && t.compare(t.size() - n, n, s) == 0; };
    bool calc = t.find(L"microsoft.windowscalculator") != std::wstring::npos || t == L"calc.exe" || t == L"calc" ||
                ends(L"\\calc.exe") || ends(L"calculatorapp.exe") || ends(L"\\calculadora.exe") || ends(L"\\c_themecalculator.exe");
    if (!calc) return false;
    std::wstring exe = shell::dir + L"\\" EXE_CALCULATOR;
    if (GetFileAttributesW(exe.c_str()) == INVALID_FILE_ATTRIBUTES) return false;
    shell::Abrir(L"open", exe.c_str());
    return true;
}

void shell::OpenMonitor() {
    std::wstring exe = shell::dir + L"\\" EXE_MONITOR;
    if (GetFileAttributesW(exe.c_str()) == INVALID_FILE_ATTRIBUTES) exe = L"taskmgr.exe";
    shell::Abrir(L"open", exe.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
}

void shell::OpenForceQuit(bool memory) {
    std::wstring exe = shell::dir + L"\\" EXE_FORCEQUIT;
    if (GetFileAttributesW(exe.c_str()) == INVALID_FILE_ATTRIBUTES) { shell::OpenMonitor(); return; }
    AllowSetForegroundWindow(ASFW_ANY);
    shell::Abrir(L"open", exe.c_str(), memory ? L"--memoria" : nullptr, nullptr, SW_SHOWNORMAL);
}

bool shell::PastaProtegida(const std::wstring& path0) {
    std::wstring p = path0;
    while (p.size() > 3 && (p.back() == L'\\' || p.back() == L'/')) p.pop_back();
    if (p.size() <= 3) return true;
    for (const KNOWNFOLDERID* id : { &FOLDERID_Profile, &FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures,
                                     &FOLDERID_Music, &FOLDERID_Videos, &FOLDERID_SkyDrive, &FOLDERID_Public, &FOLDERID_PublicDesktop,
                                     &FOLDERID_PublicDocuments, &FOLDERID_PublicDownloads, &FOLDERID_RoamingAppData, &FOLDERID_LocalAppData,
                                     &FOLDERID_Windows, &FOLDERID_ProgramFiles, &FOLDERID_ProgramFilesX86, &FOLDERID_UserProfiles }) {
        PWSTR k = nullptr;
        if (SUCCEEDED(SHGetKnownFolderPath(*id, 0, nullptr, &k)) && k) {
            bool igual = !_wcsicmp(k, p.c_str());
            CoTaskMemFree(k);
            if (igual) return true;
        }
    }
    return false;
}

void shell::Sound(const wchar_t* name) {
    std::wstring root = shell::dir.substr(0, shell::dir.find_last_of(L'\\'));
    PlaySoundW((root + L"\\sons\\mac\\" + name + L".wav").c_str(), nullptr, SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
}

void shell::OpenSettings(const std::wstring& page) {
    std::wstring args = page.empty() ? L"" : (page.rfind(L"ms-settings:", 0) == 0 ? page : L"--pagina=" + page);
    shell::Abrir(L"open", (shell::dir + L"\\" EXE_SETTINGS).c_str(), args.c_str());
}

std::wstring shell::PastaDoApp(const std::wstring& alvo) {
    auto pastaDoExe = [](std::wstring p) -> std::wstring {
        if (p.size() > 1 && p.front() == L'"') p = p.substr(1, p.find(L'"', 1) - 1);
        if (p.size() < 5 || _wcsicmp(p.c_str() + p.size() - 4, L".exe") || p.find(L":\\") == std::wstring::npos) return L"";
        size_t b = p.find_last_of(L'\\');
        return b == std::wstring::npos ? L"" : p.substr(0, b);
    };
    if (std::wstring d = pastaDoExe(alvo); !d.empty()) return d;
    std::wstring r;
    IShellItem2* it = nullptr;
    if (SUCCEEDED(SHCreateItemFromParsingName(alvo.c_str(), nullptr, IID_PPV_ARGS(&it)))) {
        PWSTR t = nullptr;
        if (SUCCEEDED(it->GetString(PKEY_Link_TargetParsingPath, &t)) && t) { r = pastaDoExe(t); CoTaskMemFree(t); }
        it->Release();
    }
    return r;
}

void shell::Abrir(const wchar_t* verb, const wchar_t* file, const wchar_t* args, const wchar_t* dir, int show) {
    if (!file) return;
    AllowSetForegroundWindow(ASFW_ANY);
    std::wstring v = verb ? verb : L"", f = file, a = args ? args : L"", d = dir ? dir : L"";
    if (d.empty() && f.size() > 4 && !_wcsicmp(f.c_str() + f.size() - 4, L".exe")) d = shell::PastaDoApp(f);
    bool temVerbo = verb != nullptr;
    std::thread([v, f, a, d, show, temVerbo] {
        HRESULT ci = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        SHELLEXECUTEINFOW se{ sizeof(se) };
        se.fMask = SEE_MASK_NOASYNC;
        se.lpVerb = temVerbo ? v.c_str() : nullptr;
        se.lpFile = f.c_str();
        se.lpParameters = a.empty() ? nullptr : a.c_str();
        se.lpDirectory = d.empty() ? nullptr : d.c_str();
        se.nShow = show;
        if (!ShellExecuteExW(&se)) Log(L"abrir: não abriu %ls (%lu)", f.c_str(), GetLastError());
        if (SUCCEEDED(ci)) CoUninitialize();
    }).detach();
}

static const UINT WM_NA_INTERFACE = WM_APP + 60;
void shell::NaInterface(std::function<void()> f) {
    auto* p = new std::function<void()>(std::move(f));
    if (!g_msg || !PostMessageW(g_msg, WM_NA_INTERFACE, 0, (LPARAM)p)) delete p;
}

static void LoadSettings() {
    EsperaAjustes();
    PWSTR p = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &p))) return;
    std::wstring f = std::wstring(p) + L"\\Shell\\ajustes.txt";
    CoTaskMemFree(p);
    std::map<std::wstring, std::wstring> novo;
    if (!ajarq::Ler(f, novo)) return;
    AcquireSRWLockExclusive(&g_settingsLock);
    g_settings.swap(novo);
    ReleaseSRWLockExclusive(&g_settingsLock);
    backdrop::Reload();
    anim::reduceMotion = shell::Setting(L"reduzir_movimento", L"0") == L"1";
}

static void HideTaskbars() {
    if (shell::nativo) return;
    EnumWindows([](HWND h, LPARAM) -> BOOL {
        wchar_t c[64]; GetClassNameW(h, c, 64);
        if ((!wcscmp(c, L"Shell_TrayWnd") || !wcscmp(c, L"Shell_SecondaryTrayWnd")) && !apps::IsShellWindow(h)) {
            if (IsWindowVisible(h)) ShowWindowAsync(h, SW_HIDE);
            if (std::find(g_hiddenBars.begin(), g_hiddenBars.end(), h) == g_hiddenBars.end()) g_hiddenBars.push_back(h);
        }
        return TRUE;
    }, 0);
}

static void CALLBACK OnBarraWindows(HWINEVENTHOOK, DWORD, HWND h, LONG obj, LONG child, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || child != CHILDID_SELF || g_quitting || shell::nativo || !h) return;
    wchar_t c[32] = {}; GetClassNameW(h, c, 32);
    if (wcscmp(c, L"Shell_TrayWnd") && wcscmp(c, L"Shell_SecondaryTrayWnd")) return;
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    if (pid == GetCurrentProcessId() || apps::IsShellWindow(h)) return;
    ShowWindowAsync(h, SW_HIDE);
    if (std::find(g_hiddenBars.begin(), g_hiddenBars.end(), h) == g_hiddenBars.end()) g_hiddenBars.push_back(h);
}

static void ShowTaskbars() {
    for (HWND h : g_hiddenBars) if (IsWindow(h)) ShowWindowAsync(h, SW_SHOWNOACTIVATE);
    g_hiddenBars.clear();
    EnumWindows([](HWND h, LPARAM) -> BOOL {
        wchar_t c[64] = {}; GetClassNameW(h, c, 64);
        if ((!wcscmp(c, L"Shell_TrayWnd") || !wcscmp(c, L"Shell_SecondaryTrayWnd")) && !apps::IsShellWindow(h) && !IsWindowVisible(h)) {
            DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
            if (pid != GetCurrentProcessId()) ShowWindowAsync(h, SW_SHOWNOACTIVATE);
        }
        return TRUE;
    }, 0);
}

static const wchar_t* MM_KEY = L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced";

static void TellExplorerTray() {
    std::thread([] {
        EnumWindows([](HWND h, LPARAM) -> BOOL {
            wchar_t c[64] = {}; GetClassNameW(h, c, 64);
            if (!wcscmp(c, L"Shell_TrayWnd") && !apps::IsShellWindow(h))
                SendMessageTimeoutW(h, WM_SETTINGCHANGE, 0, (LPARAM)L"TraySettings", SMTO_ABORTIFHUNG, 1000, nullptr);
            return TRUE;
        }, 0);
    }).detach();
}

static UINT_PTR EstadoDaBarra(bool set, UINT_PTR estado) {
    APPBARDATA d{ sizeof(d) };
    d.lParam = (LPARAM)estado;
    return SHAppBarMessage(set ? ABM_SETSTATE : ABM_GETSTATE, &d);
}
static void OcultarAutomaticoOff() {
    UINT_PTR st = EstadoDaBarra(false, 0);
    if (!(st & ABS_AUTOHIDE)) return;
    if (shell::Setting(L"barra_windows_ocultar_antes", L"").empty())
        shell::SetSetting(L"barra_windows_ocultar_antes", std::to_wstring((unsigned)st));
    EstadoDaBarra(true, st & ~(UINT_PTR)ABS_AUTOHIDE);
    Log(L"barra do Windows: ocultar automaticamente desligado enquanto o Shell roda (estado %u)", (unsigned)st);
}
static void OcultarAutomaticoRestore() {
    std::wstring before = shell::Setting(L"barra_windows_ocultar_antes", L"");
    if (before.empty()) return;
    EstadoDaBarra(true, (UINT_PTR)_wtoi(before.c_str()));
    shell::SetSetting(L"barra_windows_ocultar_antes", L"");
    Log(L"barra do Windows: ocultar automaticamente devolvido (estado %ls)", before.c_str());
}

static void SecondaryTaskbarsOff() {
    if (shell::nativo) return;
    OcultarAutomaticoOff();
    DWORD v = 0, cb = sizeof(v);
    bool had = RegGetValueW(HKEY_CURRENT_USER, MM_KEY, L"MMTaskbarEnabled", RRF_RT_REG_DWORD, nullptr, &v, &cb) == ERROR_SUCCESS;
    if (had && v == 0) return;
    if (shell::Setting(L"barra_windows_monitores_antes", L"").empty())
        shell::SetSetting(L"barra_windows_monitores_antes", had ? std::to_wstring(v) : L"x");
    DWORD zero = 0;
    if (RegSetKeyValueW(HKEY_CURRENT_USER, MM_KEY, L"MMTaskbarEnabled", REG_DWORD, &zero, sizeof(zero)) == ERROR_SUCCESS) {
        Log(L"registro: HKCU\\%ls\\MMTaskbarEnabled = 0 (antes: %ls) - barra do Windows só no monitor principal", MM_KEY, had ? std::to_wstring(v).c_str() : L"não existia");
        TellExplorerTray();
    }
}

static void SecondaryTaskbarsRestore() {
    OcultarAutomaticoRestore();
    std::wstring before = shell::Setting(L"barra_windows_monitores_antes", L"");
    if (before.empty()) return;
    if (before == L"x") RegDeleteKeyValueW(HKEY_CURRENT_USER, MM_KEY, L"MMTaskbarEnabled");
    else { DWORD v = (DWORD)_wtoi(before.c_str()); RegSetKeyValueW(HKEY_CURRENT_USER, MM_KEY, L"MMTaskbarEnabled", REG_DWORD, &v, sizeof(v)); }
    shell::SetSetting(L"barra_windows_monitores_antes", L"");
    Log(L"registro: MMTaskbarEnabled devolvido (%ls)", before == L"x" ? L"apagado, não existia" : before.c_str());
    TellExplorerTray();
}

std::vector<HWND> shell::AlheiasNoTopo() {
    std::vector<HWND> v;
    DWORD eu = GetCurrentProcessId();
    for (HWND w = GetTopWindow(nullptr); w && v.size() < 32; w = GetWindow(w, GW_HWNDNEXT)) {
        if (!(GetWindowLongW(w, GWL_EXSTYLE) & WS_EX_TOPMOST)) break;
        if (!IsWindowVisible(w)) continue;
        DWORD pid = 0; GetWindowThreadProcessId(w, &pid);
        if (pid == eu) break;
        DWORD cloak = 0; DwmGetWindowAttribute(w, DWMWA_CLOAKED, &cloak, sizeof(cloak));
        if (cloak) continue;
        wchar_t c[64] = {}; GetClassNameW(w, c, 64);
        if (!wcscmp(c, L"tooltips_class32") || !wcscmp(c, L"#32768") || !wcscmp(c, L"Shell_TrayWnd") || !wcscmp(c, L"Shell_SecondaryTrayWnd")) continue;
        RECT r; if (!GetWindowRect(w, &r) || r.right - r.left < 2 || r.bottom - r.top < 2) continue;
        v.push_back(w);
    }
    return v;
}

void shell::DevolveAlheias(const std::vector<HWND>& v) {
    for (auto it = v.rbegin(); it != v.rend(); ++it)
        if (IsWindow(*it) && IsWindowVisible(*it))
            SetWindowPos(*it, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
}

RECT shell::WorkAreaFor(HMONITOR hm) {
    MONITORINFO mi{ sizeof(mi) };
    if (!GetMonitorInfoW(hm, &mi)) return {};
    RECT want = mi.rcMonitor;
    want.top += menubar::ReservedOn(hm);
    if (hm == dock::MonitorHandle()) {
        int r = dock::ReservedHeight();
        if (dock::Posicao() == 1) want.left += r;
        else if (dock::Posicao() == 2) want.right -= r;
        else want.bottom -= std::max(r, menubar::ReservedBottom(hm));
    }
    return want;
}

void shell::ApplyWorkArea() {
    if (g_quitting) return;
    struct Ctx { HMONITOR dock; bool changed; } ctx{ dock::MonitorHandle(), false };
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR hm, HDC, LPRECT, LPARAM p) -> BOOL {
        auto* c = (Ctx*)p;
        MONITORINFO mi{ sizeof(mi) };
        if (!GetMonitorInfoW(hm, &mi)) return TRUE;
        RECT want = shell::WorkAreaFor(hm), cur = mi.rcWork;
        (void)c;
        if (EqualRect(&want, &cur)) return TRUE;
        static int times;
        Log(L"área de trabalho estava %d,%d-%d,%d; agora %d,%d-%d,%d (vez %d)", cur.left, cur.top, cur.right, cur.bottom,
            want.left, want.top, want.right, want.bottom, ++times);
        SystemParametersInfoW(SPI_SETWORKAREA, 0, &want, 0);
        c->changed = true;
        return TRUE;
    }, (LPARAM)&ctx);
    if (!ctx.changed) return;
    EnumWindows([](HWND h, LPARAM) -> BOOL {
        if (!IsWindowVisible(h) || apps::IsShellWindow(h)) return TRUE;
        wchar_t c[64]; GetClassNameW(h, c, 64);
        if (!wcscmp(c, L"Shell_TrayWnd") || !wcscmp(c, L"Shell_SecondaryTrayWnd") || mesa::IsDeskClass(c)) return TRUE;
        if (IsZoomed(h) && !palco::Estacionada(h)) SendMessageTimeoutW(h, WM_SETTINGCHANGE, SPI_SETWORKAREA, 0, SMTO_ABORTIFHUNG, 200, nullptr);
        return TRUE;
    }, 0);
}

static void Restore() {
    if (g_quitting) return;
    g_quitting = true;
    tray::Stop();
    menus::Stop();
    dialogs::Stop();
    janelas::Stop();
    encaixe::Stop();
    memoria::Stop();
    barras::Stop();
    sombras::Stop();
    alertas::Stop();
    progresso::Stop();
    if (!shell::nativo) {
        bloqueio::Stop();
        mesa::Stop(!g_crashed && !g_sessionEnding);
    } else mesa::Stop(true);
    revelar::Stop();
    ponteiro::Stop();
    palco::Stop();
    genio::Stop();
    notificacoes::Stop();
    ShowTaskbars();
    SecondaryTaskbarsRestore();
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR hm, HDC, LPRECT, LPARAM) -> BOOL {
        MONITORINFO mi{ sizeof(mi) };
        if (GetMonitorInfoW(hm, &mi) && !(mi.dwFlags & MONITORINFOF_PRIMARY)) SystemParametersInfoW(SPI_SETWORKAREA, 0, &mi.rcMonitor, 0);
        return TRUE;
    }, 0);
    SystemParametersInfoW(SPI_SETWORKAREA, 0, &g_origWork, SPIF_SENDCHANGE);
    Log(L"saindo: barra do Windows e área de trabalho devolvidas");
}

static void SaiPorInteiro() {
    static UINT capMsg = RegisterWindowMessageW(L"SequoiaCaptura");
    if (HWND w = FindWindowW(L"SequoiaCapturaMsg", nullptr)) PostMessageW(w, capMsg, 0, 0);
    if (HWND w = FindWindowW(L"ArquivosJanela", L"​ArquivosReserva"))
        PostThreadMessageW(GetWindowThreadProcessId(w, nullptr), WM_QUIT, 0, 0);
    std::wstring finder = shell::dir + L"\\" EXE_FINDER;
    if (shell::Setting(L"finder_padrao", L"1") == L"1" && GetFileAttributesW(finder.c_str()) != INVALID_FILE_ATTRIBUTES) {
        shell::SetSetting(L"finder_volta", L"1");
        std::wstring cmd = L"\"" + finder + L"\" --padrao off --quieto";
        STARTUPINFOW si{ sizeof(si) }; si.dwFlags = STARTF_USESHOWWINDOW; si.wShowWindow = SW_HIDE;
        PROCESS_INFORMATION pi{};
        if (CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, shell::dir.c_str(), &si, &pi)) {
            WaitForSingleObject(pi.hProcess, 3000);
            CloseHandle(pi.hThread); CloseHandle(pi.hProcess);
            Log(L"saindo: pastas e Win+E de volta ao Explorador (o Finder volta ao abrir o C_Theme)");
        }
    }
}

void shell::Quit(const wchar_t* why) {
    Log(L"pedido para sair: %ls", why);
    if (wcscmp(why, L"reiniciar")) SaiPorInteiro();
    pastas::Stop();
    limites::Stop();
    bloqueio::Fallback();
    Restore();
    PostQuitMessage(0);
}

static LONG WINAPI OnCrash(EXCEPTION_POINTERS* ep) {
    HMODULE mod = nullptr;
    void* at = ep->ExceptionRecord->ExceptionAddress;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, (LPCWSTR)at, &mod);
    wchar_t name[MAX_PATH] = L"?"; if (mod) GetModuleFileNameW(mod, name, MAX_PATH);
    Log(L"ERRO 0x%08X em %ls+0x%llX", ep->ExceptionRecord->ExceptionCode, name, (unsigned long long)((BYTE*)at - (BYTE*)mod));
    bloqueio::Fallback();
    g_crashed = true;
    Restore();
    return EXCEPTION_CONTINUE_SEARCH;
}

bool shell::SoDock() { static int v = -1; if (v < 0) v = shell::Setting(L"modo", L"completo") == L"dock" ? 1 : 0; return v == 1; }

static void EnsureScreenshot() {
    static DWORD lastSpawn;
    if (g_quitting || !g_capturaExe || FindWindowW(L"SequoiaCapturaMsg", nullptr)) return;
    if (lastSpawn && GetTickCount() - lastSpawn < 10000) return;
    lastSpawn = GetTickCount();
    std::wstring cmd = L"\"" + shell::dir + L"\\" EXE_SCREENSHOT L"\" /residente";
    STARTUPINFOW si{ sizeof(si) };
    PROCESS_INFORMATION pi{};
    std::thread([cmd, si, pi]() mutable {
        if (CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
            CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
            Log(L"Captura de Tela residente aberta");
        }
    }).detach();
}

static void Screenshot(int kind, bool clip) {
    static UINT msg = RegisterWindowMessageW(L"SequoiaCaptura");
    if (HWND w = FindWindowW(L"SequoiaCapturaMsg", nullptr)) {
        DWORD pid = 0; GetWindowThreadProcessId(w, &pid);
        AllowSetForegroundWindow(pid);
        PostMessageW(w, msg, kind, clip ? 1 : 0);
        return;
    }
    std::wstring args = L"/" + std::to_wstring(kind) + (clip ? L" /c" : L"");
    shell::Abrir(L"open", (shell::dir + L"\\" EXE_SCREENSHOT).c_str(), args.c_str(), nullptr, SW_SHOWNORMAL);
    Log(L"Captura de Tela aberta agora (%ls)", args.c_str());
}

void shell::AbrirFinder(const std::wstring& args) {
    if (shell::nativo) {
        HMODULE m = GetModuleHandleW(L"MacFinder.dll");
        auto pedir = m ? (BOOL(WINAPI*)(const wchar_t*))GetProcAddress(m, "FinderPedir") : nullptr;
        if (pedir && pedir(args.c_str())) { Log(L"Finder (nativo): %ls", args.c_str()); return; }
        Log(L"Finder nativo indisponível, abrindo o exe: %ls", args.c_str());
    }
    shell::Abrir(L"open", (shell::dir + L"\\" EXE_FINDER).c_str(), args.c_str(), nullptr, SW_SHOWNORMAL);
}

static void EnsureReserve() {
    if (shell::nativo) return;
    static DWORD lastSpawn;
    if (g_quitting || FindWindowW(L"ArquivosJanela", L"​ArquivosReserva")) return;
    if (lastSpawn && GetTickCount() - lastSpawn < 4000) return;
    lastSpawn = GetTickCount();
    std::wstring cmd = L"\"" + shell::dir + L"\\" EXE_FINDER L"\" --reserva";
    STARTUPINFOW si{ sizeof(si) };
    si.dwFlags = STARTF_USESHOWWINDOW; si.wShowWindow = SW_HIDE;
    PROCESS_INFORMATION pi{};
    std::thread([cmd, si, pi]() mutable {
        if (CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
            CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
            Log(L"Finder reserva preparado");
        }
    }).detach();
}

static void CALLBACK WarmPanels(HWND, UINT, UINT_PTR id, DWORD) {
    KillTimer(nullptr, id);
    missioncontrol::Warm();
    launchpad::Warm();
}

static void PreloadApps() {
    SetTimer(nullptr, 0, 4000, WarmPanels);
    std::thread([] {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        Sleep(3000);
        static const wchar_t* files[] = { EXE_SETTINGS, EXE_NOTES, EXE_CALCULATOR, EXE_TERMINAL, EXE_MONITOR, DLL_WINDOW32 };
        std::vector<char> buf(1 << 20);
        size_t total = 0;
        for (auto* f : files) {
            HANDLE h = CreateFileW((shell::dir + L"\\" + f).c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr,
                                   OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, nullptr);
            if (h == INVALID_HANDLE_VALUE) continue;
            DWORD got = 0;
            while (ReadFile(h, buf.data(), (DWORD)buf.size(), &got, nullptr) && got) total += got;
            CloseHandle(h);
        }
        Log(L"pré-carga: %zu KB dos apps no cache", total / 1024);
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
    }).detach();
}

static bool IsFullscreen(HWND fg) {
    if (!fg || !IsWindowVisible(fg) || IsIconic(fg) || apps::IsShellWindow(fg)) return false;
    if (HWND root = GetAncestor(fg, GA_ROOT); root && root != fg) {
        wchar_t rc[64] = {}; GetClassNameW(root, rc, 64);
        if (mesa::IsDeskClass(rc)) return false;
        fg = root;
        if (!IsWindowVisible(fg) || IsIconic(fg) || apps::IsShellWindow(fg)) return false;
    }
    wchar_t cls[64] = {}; GetClassNameW(fg, cls, 64);
    if (mesa::IsDeskClass(cls) || !wcscmp(cls, L"Shell_TrayWnd")) return false;
    if (IsZoomed(fg) && (GetWindowLongW(fg, GWL_STYLE) & WS_CAPTION) == WS_CAPTION) return false;
    MONITORINFO mi{ sizeof(mi) };
    if (!GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mi)) return false;
    RECT r; if (!GetWindowRect(fg, &r)) return false;
    return r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom;
}

bool shell::NaoIncomodar(HMONITOR mon) {
    QUERY_USER_NOTIFICATION_STATE q{};
    if (SUCCEEDED(SHQueryUserNotificationState(&q)) && (q == QUNS_RUNNING_D3D_FULL_SCREEN || q == QUNS_PRESENTATION_MODE || q == QUNS_BUSY))
        return true;
    HWND fg = GetForegroundWindow();
    if (!IsFullscreen(fg)) return false;
    return !mon || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == mon;
}

static HWND g_fsJanela;
static void CheckFullscreen() {
    HWND fg = GetForegroundWindow();
    bool locked = bloqueio::Active();
    bool fs = !locked && IsFullscreen(fg);
    if (fs) g_fsJanela = fg;
    else if (!locked && g_fsJanela && fg != g_fsJanela && IsWindow(g_fsJanela) && IsFullscreen(g_fsJanela)
             && (!fg || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != MonitorFromWindow(g_fsJanela, MONITOR_DEFAULTTONEAREST))) {
        fg = g_fsJanela; fs = true;
    }
    else g_fsJanela = nullptr;
    HMONITOR fm = fs ? MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) : nullptr;
    {
        static HWND visto;
        if (fs && fg != visto) {
            wchar_t c[80] = {}, t[80] = {}; GetClassNameW(fg, c, 80); GetWindowTextW(fg, t, 80);
            DWORD pid = 0; GetWindowThreadProcessId(fg, &pid);
            Log(L"tela cheia: janela %p classe '%ls' título '%ls' pid %lu estilo %08lX ex %08lX", fg, c, t, pid, GetWindowLongW(fg, GWL_STYLE), GetWindowLongW(fg, GWL_EXSTYLE));
        }
        visto = fs ? fg : nullptr;
    }
    dock::SetFullscreen(locked || (fs && fm == dock::MonitorHandle()));
    menubar::SetFullscreen(locked || fs, fm, fs ? fg : nullptr);
    ilha::SetFullscreen(locked);
}

static void CALLBACK OnWinEvent(HWINEVENTHOOK, DWORD ev, HWND h, LONG obj, LONG, DWORD, DWORD) {
    if (ev == EVENT_OBJECT_LOCATIONCHANGE && obj == OBJID_WINDOW && !shell::nativo && h && GetAncestor(h, GA_ROOT) == h) limites::Maximizada(h);
    if (ev == EVENT_OBJECT_LOCATIONCHANGE && (obj != OBJID_WINDOW || (h != GetForegroundWindow() && h != g_fsJanela))) return;
    if (ev == EVENT_SYSTEM_FOREGROUND) { revelar::Foreground(h); jogo::Foreground(h); }
    CheckFullscreen();
}

static void Changed() {
    if (apps::Refresh()) dock::Update();
    menubar::Update();
}

static void AutoAppearance() {
    if (shell::Setting(L"aparencia_auto", L"0") != L"1") return;
    SYSTEMTIME st; GetLocalTime(&st);
    DWORD want = st.wHour >= 7 && st.wHour < 19 ? 1 : 0, cur = 1, cb = sizeof(cur);
    const wchar_t* key = L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    RegGetValueW(HKEY_CURRENT_USER, key, L"AppsUseLightTheme", RRF_RT_REG_DWORD, nullptr, &cur, &cb);
    if (cur == want) return;
    RegSetKeyValueW(HKEY_CURRENT_USER, key, L"AppsUseLightTheme", REG_DWORD, &want, sizeof(want));
    RegSetKeyValueW(HKEY_CURRENT_USER, key, L"SystemUsesLightTheme", REG_DWORD, &want, sizeof(want));
    Log(L"aparência automática: %ls", want ? L"clara" : L"escura");
    std::thread([] { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, (LPARAM)L"ImmersiveColorSet", SMTO_ABORTIFHUNG, 200, nullptr); }).detach();
}

static LRESULT CALLBACK MsgProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_NA_INTERFACE) { auto* p = (std::function<void()>*)l; if (p) { (*p)(); delete p; } return 0; }
    if (m == WM_SETTINGCHANGE && w == SPI_SETWORKAREA && !g_quitting) {
        static DWORD win = 0; static int n = 0;
        DWORD now = GetTickCount();
        if (now - win > 1000) { win = now; n = 0; }
        if (++n <= 8) shell::ApplyWorkArea();
        if (n == 3) OcultarAutomaticoOff();
    }
    static UINT reload = RegisterWindowMessageW(L"ShellAjustesMudaram");
    static UINT openCC = RegisterWindowMessageW(L"ShellAbrirCentral");
    static UINT restart = RegisterWindowMessageW(L"ShellReiniciar");
    if (m == restart && restart) {
        wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
        std::wstring dir = exe; dir = dir.substr(0, dir.find_last_of(L'\\'));
        std::wstring cmd = std::wstring(L"\"") + exe + L"\" --depois-de " + std::to_wstring(GetCurrentProcessId());
        STARTUPINFOW si{ sizeof(si) }; PROCESS_INFORMATION pi{};
        if (CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, dir.c_str(), &si, &pi)) { CloseHandle(pi.hThread); CloseHandle(pi.hProcess); }
        else Log(L"reiniciar: não abriu o Shell novo (%lu)", GetLastError());
        mesa::NoExplorerOnExit();
        tray::SemAvisoAoSair();
        janelas::ManterAoReiniciar();
        shell::Quit(L"reiniciar");
        return 0;
    }
    if (m == openCC && openCC) { central::Toggle(); return 0; }
    static UINT openNC = RegisterWindowMessageW(L"ShellAbrirNotificacoes");
    if (m == openNC && openNC) { notificacoes::Toggle(); return 0; }
    static UINT openSP = RegisterWindowMessageW(L"ShellAbrirSpotlight");
    if (m == openSP && openSP) { PostMessageW(h, WM_APP_SPOTLIGHT, 0, 0); return 0; }
    static UINT openPanel = RegisterWindowMessageW(L"ShellAbrirPainel");
    if (m == openPanel && openPanel) {
        HWND fg = GetForegroundWindow();
        DWORD ft = fg ? GetWindowThreadProcessId(fg, nullptr) : 0, me = GetCurrentThreadId();
        bool att = ft && ft != me && AttachThreadInput(me, ft, TRUE);
        if (w == 1) launchpad::Toggle();
        else if (w == 2) missioncontrol::Toggle();
        else if (w >= 3 && w <= 6) spotlight::OpenMode((int)w - 2);
        else if (w == 7) spotlight::Toggle();
        else if (w == 8) sobre::Show();
        else if (w == 9) central::Toggle();
        else if (w == 10) notificacoes::Toggle();
        else if (w == 12) dock::OpenAppsStack();
        else if (w == 13) seletor::Step(1);
        else if (w == 14) seletor::Key(VK_ESCAPE);
        else if (w == 15) dock::OpenDownloadsStack();
        else if (w == 16) dashboard::Toggle();
        else if (w == 17) espacos::Toggle();
        else if (w == 18) tempo::Enter();
        else if (w == 11) {
            wchar_t p[MAX_PATH] = {}; GetEnvironmentVariableW(L"USERPROFILE", p, MAX_PATH);
            quicklook::Toggle(std::wstring(p) + L"\\Pictures\\Wallpapers macOS\\macOS 27\\macos-27-golden-4096x2160-27635.jpg");
        }
        if (att) AttachThreadInput(me, ft, FALSE);
        return 0;
    }
    if (LRESULT mr; menus::VidroMsg(m, w, l, &mr)) return mr;
    static UINT redoGlass = RegisterWindowMessageW(L"ShellReiniciarVidro");
    if (m == redoGlass && redoGlass) { backdrop::Restart(); return 1; }
    static UINT capVis = RegisterWindowMessageW(L"ShellCapturaVisivel");
    if (m == capVis && capVis) { backdrop::CaptureVisible(w != 0); return 1; }
    static UINT capDone = RegisterWindowMessageW(L"ShellCapturaFeita");
    if (m == capDone && capDone) { ilha::Captura(w != 0); return 0; }
    if (m == WM_COPYDATA && l && ((COPYDATASTRUCT*)l)->dwData == 0x4C504150  ) {
        auto* cd = (COPYDATASTRUCT*)l;
        if (!cd->lpData || cd->cbData < sizeof(wchar_t) || cd->cbData > 4096) return FALSE;
        std::wstring p((const wchar_t*)cd->lpData, cd->cbData / sizeof(wchar_t));
        while (!p.empty() && !p.back()) p.pop_back();
        mesa::WallpaperNow(p);
        return TRUE;
    }
    if (m == WM_COPYDATA && l && ((COPYDATASTRUCT*)l)->dwData == 0x514C4F4B  ) {
        auto* cd = (COPYDATASTRUCT*)l;
        if (cd->cbData > 8192) return FALSE;
        std::wstring p = cd->lpData ? std::wstring((const wchar_t*)cd->lpData, cd->cbData / sizeof(wchar_t)) : L"";
        while (!p.empty() && !p.back()) p.pop_back();
        auto* copy = new std::wstring(p);
        PostMessageW(h, WM_APP + 77, 0, (LPARAM)copy);
        return TRUE;
    }
    if (m == WM_COPYDATA && l && (((COPYDATASTRUCT*)l)->dwData == 0x49524953  || ((COPYDATASTRUCT*)l)->dwData == 0x54524953  || ((COPYDATASTRUCT*)l)->dwData == 0x41524953  || ((COPYDATASTRUCT*)l)->dwData == 0x4C495242  )) {
        auto* cd = (COPYDATASTRUCT*)l;
        if (!cd->lpData || cd->cbData < sizeof(wchar_t) || cd->cbData > 16384) return FALSE;
        std::wstring t((const wchar_t*)cd->lpData, cd->cbData / sizeof(wchar_t));
        while (!t.empty() && !t.back()) t.pop_back();
        if (cd->dwData == 0x4C495242) { ilha::Brilho(_wtoi(t.c_str())); return TRUE; }
        if (cd->dwData == 0x41524953) { PostMessageW(h, WM_APP + 79, 0, 0); return TRUE; }
        PostMessageW(h, WM_APP + 78, cd->dwData == 0x54524953, (LPARAM)new std::wstring(t));
        return TRUE;
    }
    if (m == WM_APP + 79) { siri::Abrir(true); return 0; }
    if (m == WM_APP + 78 && l) { std::unique_ptr<std::wstring> q((std::wstring*)l); siri::Perguntar(*q, w != 0); return 0; }
    if (m == WM_APP + 77 && l) {
        std::unique_ptr<std::wstring> p((std::wstring*)l);
        if (p->empty()) quicklook::Close();
        else quicklook::Toggle(*p, false);
        return 0;
    }
    if (m == WM_COPYDATA && l && ((COPYDATASTRUCT*)l)->dwData == 0x414D504C  ) {
        struct Msg { unsigned long long hwnd; RECT from, to; int flags; COLORREF cap; };
        auto* cd = (COPYDATASTRUCT*)l;
        if (cd->cbData != sizeof(Msg) || !cd->lpData) return FALSE;
        auto* mm = (Msg*)cd->lpData;
        if (shell::nativo && (mm->flags & 8)) return FALSE;
        return ampliar::Start((HWND)(UINT_PTR)mm->hwnd, mm->from, mm->to, mm->flags, mm->cap) ? TRUE : FALSE;
    }
    static UINT ampFoto = RegisterWindowMessageW(L"ShellAmpliarFoto");
    if (m == ampFoto && ampFoto) { ampliar::SecondPhoto((HWND)w); return 0; }
    static UINT iconeMudou = RegisterWindowMessageW(L"ShellIconeMudou");
    if (m == iconeMudou && iconeMudou) { apps::ReloadIcons(); Log(L"ícone próprio: Dock, Alt+Tab e Launchpad recarregados"); return 0; }
    static UINT ampPronto = RegisterWindowMessageW(L"ShellAmpliarPronto");
    if (m == ampPronto && ampPronto) { ampliar::Shown((HWND)w); return 0; }
    static UINT menuVerde = RegisterWindowMessageW(L"ShellMenuVerde");
    if (m == menuVerde && menuVerde) { verde::Show((HWND)w, POINT{ (short)LOWORD(l), (short)HIWORD(l) }); return 0; }
    static UINT jAbrir = RegisterWindowMessageW(L"ShellJanelaAbrir");
    if (m == jAbrir && jAbrir) { abrir::Open((HWND)w, (HWND)l); return 0; }
    static UINT jFechar = RegisterWindowMessageW(L"ShellJanelaFechar");
    if (m == jFechar && jFechar) return ampliar::Fechar((HWND)w, l) ? 1 : 0;
    if (m == WM_COPYDATA && l) {
        auto* cd = (COPYDATASTRUCT*)l;
        if (cd->dwData == 0x534A5354  && cd->lpData && cd->cbData >= sizeof(wchar_t)) {
            std::wstring kv((const wchar_t*)cd->lpData, cd->cbData / sizeof(wchar_t));
            while (!kv.empty() && !kv.back()) kv.pop_back();
            size_t eq = kv.find(L'=');
            if (eq != std::wstring::npos && eq > 0 && eq < 128 && kv.find(L'\n') == std::wstring::npos) {
                shell::SetSetting(kv.substr(0, eq).c_str(), kv.substr(eq + 1));
                PostMessageW(h, reload, 0, 0);
            }
            return TRUE;
        }
    }
    if (m == reload && reload) {
        g_macKeys = !shell::SoDock() && shell::Setting(L"atalhos_mac", L"1") == L"1"; g_winHVoz = shell::Setting(L"atalho_win_h", L"ocultar") == L"voz"; g_seletorMac = shell::Setting(L"seletor_mac", L"1") != L"0";
        g_spotAtalho = LeAtalhoSpot();
        static int lastLiquid = -1;
        if (lastLiquid < 0) lastLiquid = liquid::Leopard() ? 3 : liquid::Golden() ? 2 : liquid::On();
        static int lastTheme = -1;
        auto themeNow = [] { return liquid::Leopard() ? 3 : liquid::Golden() ? 2 : (int)liquid::On(); };
        if (lastTheme < 0) lastTheme = themeNow();
        LoadSettings();
        ilha::Reload();
        {
            static std::wstring lastAll = L"?";
            std::wstring all = shell::Setting(L"barra_todos_monitores", L"1");
            if (lastAll != L"?" && all != lastAll) { menubar::Displays(); dock::ReloadSettings(); }
            lastAll = all;
            static std::wstring lastBaixo = L"?";
            std::wstring baixo = shell::Setting(L"barra_embaixo", L"0");
            if (baixo != lastBaixo) { menubar::Displays(); dock::ReloadSettings(); }
            lastBaixo = baixo;
            static std::wstring lastAltura = L"?";
            std::wstring altura = shell::Setting(L"barra_altura", L"padrao");
            if (lastAltura != L"?" && altura != lastAltura) { menubar::Displays(); dock::ReloadSettings(); shell::ApplyWorkArea(); }
            lastAltura = altura;
            static std::wstring lastOcultar = L"?";
            std::wstring ocultar = shell::Setting(L"barra_ocultar", L"0");
            if (lastOcultar != L"?" && ocultar != lastOcultar) { menubar::Displays(); dock::ReloadSettings(); }
            lastOcultar = ocultar;
            static std::wstring lastLogo = L"?";
            std::wstring logo = shell::Setting(L"logo_barra", L"apple");
            if (lastLogo != L"?" && logo != lastLogo) menubar::Displays();
            lastLogo = logo;
        }
        static int lastLang = -1;
        if (lastLang < 0) lastLang = idioma::Current();
        if (int lang = idioma::FromCode(shell::Setting(L"idioma", L"en")); lang != lastLang) {
            lastLang = lang;
            idioma::Set(lang);
            apps::Relabel();
            dock::IconsChanged();
            Log(L"idioma: %ls", idioma::Code());
        }
        if ((liquid::Leopard() ? 3 : liquid::Golden() ? 2 : (int)liquid::On()) != lastLiquid) {
            lastLiquid = liquid::Leopard() ? 3 : liquid::Golden() ? 2 : liquid::On();
            for (auto& a : apps::list) { a.icon.clear(); a.iw = a.ih = 0; a.mac = false; }
            dock::IconsChanged();
            seletor::IconsChanged();
            Log(L"tema mudou: ícones do Dock e do seletor recarregados");
        }
        if (themeNow() != lastTheme) {
            lastTheme = themeNow();
            EnumWindows([](HWND w, LPARAM msg) -> BOOL {
                if (GetPropW(w, L"MacJanela")) PostMessageW(w, (UINT)msg, 0, 0);
                return TRUE;
            }, (LPARAM)reload);
            Log(L"tema: %d (janelas avisadas)", lastTheme);
            ponteiro::TemaLeopard(lastTheme == 3);
        }
        dock::ReloadSettings();
        dock::ApplyTheme();
        menubar::ApplyTheme();
        menubar::Update();
        shell::ApplyWorkArea();
        mesa::SettingsChanged();
        widgets::SettingsChanged();
        jogo::Reload();
        palco::Sync();
        if (!shell::SoDock() && !jogo::Ativo()) revelar::Start();
        return 0;
    }
    if (m == WM_SHELLHOOK && WM_SHELLHOOK) {
        switch (w & 0x7FFF) {
        case HSHELL_WINDOWCREATED: case HSHELL_WINDOWDESTROYED: case HSHELL_WINDOWACTIVATED: case HSHELL_REDRAW:
            Changed();
            if ((w & 0x7FFF) == HSHELL_REDRAW && (w & 0x8000)) {
                apps::Refresh();
                if (App* a = apps::OfWindow((HWND)l)) { a->attentionAt = GetTickCount(); dock::Update(); }
            }
            break;
        case HSHELL_GETMINRECT: {
            auto* shi = (SHELLHOOKINFO*)l;
            RECT r{};
            if (shi && genio::OnMinRect(shi->hwnd, &r)) { shi->rc = r; return TRUE; }
            r = dock::MinimizeTarget(shi ? shi->hwnd : nullptr);
            if (shi && r.right > r.left) { shi->rc = r; SetTimer(g_msg, 7, 450, nullptr); return TRUE; }
            break;
        }
        }
        return 0;
    }
    switch (m) {
    case WM_TIMER:
        if (w == 7) { KillTimer(g_msg, 7); Changed(); return 0; }
        if (w == 1) {
            static int ticks;
            if (ticks++ % 60 == 0) AutoAppearance();
            Changed(); CheckFullscreen(); HideTaskbars(); shell::ApplyWorkArea(); if (shell::Setting(L"finder_reserva", L"1") == L"1") EnsureReserve(); EnsureScreenshot();
        }
        if (w == 2) tray::Keepalive();
        if (w == 9) {
            KillTimer(g_msg, 9);
            wchar_t* p = nullptr; std::wstring desk;
            if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_Desktop, 0, nullptr, &p))) { desk = p; CoTaskMemFree(p); }
            std::wstring file;
            WIN32_FIND_DATAW fd; HANDLE fh = desk.empty() ? INVALID_HANDLE_VALUE : FindFirstFileW((desk + L"\\*").c_str(), &fd);
            if (fh != INVALID_HANDLE_VALUE) {
                do if (!(fd.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_HIDDEN))) { file = desk + L"\\" + fd.cFileName; break; }
                while (FindNextFileW(fh, &fd));
                FindClose(fh);
            }
            if (!desk.empty()) ctxmenu::WarmupAsync(desk, file);
        }
        return 0;
    case WM_HOTKEY: shell::Quit(L"atalho Ctrl+Alt+Shift+F12"); return 0;
    case WM_APP_SETTINGS: shell::OpenSettings(L""); return 0;
    case WM_APP_SNAP: {
        HWND fg = GetForegroundWindow();
        if (!fg) return 0;
        if (w == VK_LEFT || w == VK_RIGHT) {
            HWND root = GetAncestor(fg, GA_ROOT);
            if (root && !apps::IsShellWindow(root) && (GetWindowLongW(root, GWL_STYLE) & WS_THICKFRAME)) encaixe::Half(root, w == VK_RIGHT);
            return 0;
        }
        static UINT zoom = RegisterWindowMessageW(L"MacJanelaAmpliar");
        bool ampliada = GetPropW(fg, L"MacJanelaAmpliada") != nullptr;
        if (w == VK_UP) { if (!ampliada) PostMessageW(fg, zoom, 0, 0); }
        else if (ampliada) PostMessageW(fg, zoom, 0, 0);
        else ShowWindowAsync(fg, SW_MINIMIZE);
        return 0;
    }
    case WM_APP_MISSION:
        if (launchpad::IsOpen()) launchpad::Toggle();
        shell::LiberaFrente();
        missioncontrol::Toggle();
        return 0;
    case WM_APP_EXPOSE: {
        HWND fg = GetForegroundWindow();
        HWND root = fg ? GetAncestor(fg, GA_ROOTOWNER) : nullptr;
        apps::Refresh();
        App* a = root && !apps::IsShellWindow(root) ? apps::OfWindow(root) : nullptr;
        if (!a) { Log(L"Exposé do app: a janela da frente não é de um app do Dock"); return 0; }
        if (launchpad::IsOpen()) launchpad::Toggle();
        shell::LiberaFrente();
        missioncontrol::ToggleApp(a->id, a->name);
        return 0;
    }
    case WM_APP_MACKEY: {
        HWND fg = GetForegroundWindow();
        HWND root = fg ? GetAncestor(fg, GA_ROOT) : nullptr;
        if (!root || apps::IsShellWindow(root) || apps::IsShellWindow(GetAncestor(root, GA_ROOTOWNER))) return 0;
        if (w == 'W') {
            Log(L"atalho Win+W: fechando a janela %p", root);
            PostMessageW(root, WM_SYSCOMMAND, SC_CLOSE, 0);
            return 0;
        }
        apps::Refresh();
        App* a = apps::OfWindow(GetAncestor(root, GA_ROOTOWNER));
        if (!a) a = apps::OfWindow(root);
        if (!a) { Log(L"atalho Win+%lc: janela da frente sem app no Dock", (wchar_t)w); return 0; }
        if (w == 'Q') {
            if (a->finder) return 0;
            Log(L"atalho Win+Q: encerrando %ls", a->name.c_str());
            apps::Quit(*a);
        } else {
            Log(L"atalho Win+H: ocultando %ls", a->name.c_str());
            apps::Hide(*a);
        }
        dock::Update();
        return 0;
    }
    case WM_APP_LOCK:
        bloqueio::Lock();
        return 0;
    case WM_APP_MONITOR:
        if (w == 1) shell::OpenForceQuit(false); else shell::OpenMonitor();
        return 0;
    case WM_APP_SWITCH: seletor::Step((int)(INT_PTR)w); return 0;
    case WM_APP_SWITCH_KEY: seletor::Key((UINT)w); return 0;
    case WM_APP_SWITCH_END: seletor::Release(); return 0;
    case WM_APP_SIRI:
        if (launchpad::IsOpen()) launchpad::Toggle();
        if (spotlight::IsOpen()) spotlight::Toggle();
        shell::LiberaFrente();
        siri::Abrir();
        return 0;
    case WM_APP_SPOTLIGHT:
        if (launchpad::IsOpen()) launchpad::Toggle();
        shell::LiberaFrente();
        spotlight::Toggle();
        return 0;
    case WM_APP_LAUNCHPAD:
        shell::LiberaFrente();
        launchpad::Toggle();
        return 0;
    case WM_APP_WINKEY: mesa::WinKey((UINT)w); return 0;
    case WM_APP_CAPTURA: Screenshot((int)w, l != 0); return 0;
    case WM_APP_VOLUME:
        if (w == VK_F14 || w == VK_F15) { central::BrilhoPasso(w == VK_F15 ? 1 : -1); return 0; }
        if (w == VK_MEDIA_PLAY_PAUSE || w == VK_MEDIA_NEXT_TRACK || w == VK_MEDIA_PREV_TRACK || w == VK_MEDIA_STOP) {
            atalhos::MediaCommand(L"", L"", w == VK_MEDIA_NEXT_TRACK ? 1 : w == VK_MEDIA_PREV_TRACK ? 2 : w == VK_MEDIA_STOP ? 3 : 0);
            return 0;
        }
        som::Key((UINT)w, l != 0); return 0;
    case WM_SYSCOMMAND:
        if ((w & 0xFFF0) == SC_TASKLIST) {
            shell::LiberaFrente();
            launchpad::Toggle();
            return 0;
        }
        break;
    case WM_QUERYENDSESSION: return TRUE;
    case WM_ENDSESSION: if (w) { Log(L"fim da sessão do Windows"); g_sessionEnding = true; Restore(); } return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

int AjudanteRodar(const wchar_t* cmd);

void CALLBACK AvisoBetaRust(HWND, UINT, UINT_PTR id, DWORD) {
    if (shell::Setting(L"aviso_beta_rust", L"0") == L"1") { KillTimer(nullptr, id); return; }
    wchar_t ad[MAX_PATH] = {};
    GetEnvironmentVariableW(L"APPDATA", ad, MAX_PATH);
    bool jaUsou = ad[0] && GetFileAttributesW((std::wstring(ad) + L"\\Shell\\beta.txt").c_str()) != INVALID_FILE_ATTRIBUTES;
    bool temTroca = GetFileAttributesW((shell::dir + L"\\C_ThemeTroca.exe").c_str()) != INVALID_FILE_ATTRIBUTES;
    if (jaUsou || !temTroca) { KillTimer(nullptr, id); shell::SetSetting(L"aviso_beta_rust", L"1"); return; }
    KillTimer(nullptr, id);
    SetTimer(nullptr, 0, 30000, AvisoBetaRust);
    if (jogo::Ativo()) return;
    if (HWND fg = GetForegroundWindow()) {
        DWORD pid = 0; GetWindowThreadProcessId(fg, &pid);
        RECT r; MONITORINFO mi{ sizeof(mi) };
        if (pid != GetCurrentProcessId() && GetWindowRect(fg, &r) && GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mi) &&
            r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom) return;
    }
    if (!alertas::Confirm(Tr(L"O C_Theme em Rust já pode ser testado"),
                          Tr(L"Ligue a edição do C_Theme reescrita em Rust em Ajustes do Sistema > Experimental > BETA-TEST. Ela ainda está em teste e dá para voltar para esta edição a qualquer momento."),
                          Tr(L"Abrir Ajustes"), [] { shell::OpenSettings(L"experimental"); }, shell::dir + L"\\" EXE_SETTINGS, Tr(L"Agora não"))) return;
    shell::SetSetting(L"aviso_beta_rust", L"1");
    Log(L"beta: aviso da edição em Rust mostrado");
}

int WINAPI wWinMain(HINSTANCE hi, HINSTANCE, PWSTR, int) {
    if (int r = AjudanteRodar(GetCommandLineW()); r >= 0) return r;
    if (migrar::TrocarPeloNovo()) return 0;
    if (const wchar_t* a = wcsstr(GetCommandLineW(), L"--depois-de ")) {
        if (HANDLE old = OpenProcess(SYNCHRONIZE, FALSE, wcstoul(a + 12, nullptr, 10))) { WaitForSingleObject(old, 20000); CloseHandle(old); }
    }
    if (bloqueio::Watchdog(GetCommandLineW())) return 0;
    if (mesa::Watchdog(GetCommandLineW())) return 0;
    if (wcsstr(GetCommandLineW(), L"--bloqueio-png ")) {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(nullptr);
        LoadSettings();
        if (ui::Init()) bloqueio::RenderPng(GetCommandLineW());
        return 0;
    }
    if (wcsstr(GetCommandLineW(), L"--senha-bloqueio")) {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        return bloqueio::SetPasswordUi(hi);
    }
    if (wcsstr(GetCommandLineW(), L"--testar-bloqueio")) {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(nullptr);
        return ui::Init() ? bloqueio::Preview(hi) : 1;
    }
    if (wcsstr(GetCommandLineW(), L"--testar-boot")) { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); return boot::Preview(hi); }
    HANDLE single = CreateMutexW(nullptr, TRUE, L"ShellProprioUmaInstancia");
    if (GetLastError() == ERROR_ALREADY_EXISTS) {
        DWORD w = wcsstr(GetCommandLineW(), L"--depois-de ") && single ? WaitForSingleObject(single, 60000) : WAIT_TIMEOUT;
        if (w != WAIT_OBJECT_0 && w != WAIT_ABANDONED) return 0;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    shell::inst = hi;
    wchar_t exe[MAX_PATH]; GetModuleFileNameW(nullptr, exe, MAX_PATH);
    shell::dir = exe; shell::dir = shell::dir.substr(0, shell::dir.find_last_of(L'\\'));
    MoveFileExW((shell::dir + L"\\shell.log").c_str(), (shell::dir + L"\\shell-anterior.log").c_str(), MOVEFILE_REPLACE_EXISTING);
    g_log = _wfsopen((shell::dir + L"\\shell.log").c_str(), L"w, ccs=UTF-8", _SH_DENYNO);
    Log(L"Shell iniciando");
    OleInitialize(nullptr);
    ctxmenu::Init(hi, nullptr);
    if (!ui::Init()) { Log(L"erro: Direct2D/DirectWrite"); return 1; }
    LoadSettings();
    migrar::Registro();
    if (shell::Setting(L"finder_volta", L"") == L"1") {
        shell::SetSetting(L"finder_volta", L"");
        std::wstring finder = shell::dir + L"\\" EXE_FINDER;
        if (GetFileAttributesW(finder.c_str()) != INVALID_FILE_ATTRIBUTES) {
            shell::SetSetting(L"finder_padrao", L"1");
            shell::Abrir(L"open", finder.c_str(), L"--quieto --padrao on", nullptr, SW_HIDE);
            Log(L"finder: de volta depois do Desligar (finder_padrao=1, --padrao on)");
        }
    }
    boot::Show(hi);
    SetUnhandledExceptionFilter(OnCrash);
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &g_origWork, 0);

    simbolo::Dir() = shell::dir.substr(0, shell::dir.find_last_of(L'\\')) + L"\\icones\\simbolos";
    apps::Load(shell::dir + L"\\" EXE_FINDER);
    apps::Refresh();

    WNDCLASSW mc{}; mc.lpfnWndProc = MsgProc; mc.hInstance = hi; mc.lpszClassName = L"ShellMensagens";
    RegisterClassW(&mc);
    g_msg = CreateWindowExW(WS_EX_TOOLWINDOW, mc.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, hi, nullptr);
    apps::ours.push_back(g_msg);
    ChangeWindowMessageFilterEx(g_msg, RegisterWindowMessageW(L"C_ThemeMenuVidro"), MSGFLT_ALLOW, nullptr);
    boot::Progress(0.2f);

    if (!menubar::Create(hi) || !dock::Create(hi) || !launchpad::Create(hi) || !missioncontrol::Create(hi) || !central::Create(hi) || !spotlight::Create(hi) || !alertas::Create(hi) || !sobre::Create(hi) || !seletor::Create(hi) || !som::Create(hi)) { Log(L"erro criando as janelas"); Restore(); return 1; }
    const bool soDock = shell::SoDock();
    if (soDock) Log(L"modo: só Dock e barra de menus (a área de trabalho, o Alt+Tab, as pastas e as barras de título ficam com o Windows)");
    instalados::Start();
    indice::Start();
    if (!soDock) revelar::Start();
    if (!soDock) ponteiro::Start();
    ponteiro::TemaLeopard(liquid::Leopard());
    genio::Create(hi);
    palco::Recupera();
    if (!soDock) palco::Sync();
    if (!soDock) widgets::Create(hi);
    notificacoes::Create(hi);
    ilha::Create(hi);
    if (!soDock) notarapida::Create(hi);
    if (!soDock) progresso::Create(hi);
    if (!soDock) cantos::Start();
    jogo::Start();
    leve::Start();
    brilho::Start();
    boot::Progress(0.7f);
    tray::Start([] { menubar::Update(); });
    mesa::Start(hi, g_msg);
    menus::Start();
    if (!soDock) dialogs::Start();
    if (!soDock) janelas::Start();
    if (!soDock) encaixe::Start();
    if (!soDock) memoria::Start();
    if (!soDock) pastas::Start();
    limites::Start();
    if (!soDock) sombras::Start();
    HideTaskbars();
    if (!shell::nativo) SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, nullptr, OnBarraWindows, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    SecondaryTaskbarsOff();
    shell::ApplyWorkArea();

    WM_SHELLHOOK = RegisterWindowMessageW(L"SHELLHOOK");
    RegisterShellHookWindow(g_msg);
    RegisterHotKey(g_msg, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_F12);
    g_fullHook = !soDock && shell::Setting(L"tecla_windows_launchpad", L"1") == L"1";
    g_macKeys = !soDock && shell::Setting(L"atalhos_mac", L"1") == L"1"; g_winHVoz = shell::Setting(L"atalho_win_h", L"ocultar") == L"voz"; g_seletorMac = shell::Setting(L"seletor_mac", L"1") != L"0";
    g_spotAtalho = LeAtalhoSpot();
    g_capturaExe = !soDock && GetFileAttributesW((shell::dir + L"\\" EXE_SCREENSHOT).c_str()) != INVALID_FILE_ATTRIBUTES;
    if (!soDock) EnsureScreenshot();
    g_volumeKeys = shell::Setting(L"volume_mac", L"1") == L"1";
    if (g_fullHook || g_volumeKeys || (!soDock && shell::Setting(L"bloqueio", L"1") != L"0")) std::thread(KeyThread).detach();
    SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, OnWinEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
    jogo::GanchoPosicao(OnWinEvent, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    SetTimer(g_msg, 1, 1000, nullptr);
    SetTimer(g_msg, 2, 200, nullptr);
    SetTimer(g_msg, 9, 3000, nullptr);
    Log(L"pronto: %zu apps no Dock", apps::list.size());
    if (!soDock) SetTimer(nullptr, 0, 20000, AvisoBetaRust);
    boot::Done();
    mesa::RunStartupApps();
    PreloadApps();

    MSG msg;
    sentinela::Start(g_msg);
    while (GetMessageW(&msg, nullptr, 0, 0)) { mesa::Pulse(); sentinela::ultimaMsg = msg.message; sentinela::ultimaJanela = msg.hwnd; TranslateMessage(&msg); DispatchMessageW(&msg); }
    Restore();
    DeregisterShellHookWindow(g_msg);
    LogDescarrega();
    if (g_log) fflush(g_log);
    ReleaseMutex(single);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}

int shell::RodarNativo(HINSTANCE hi, const std::wstring& dirBin, const std::wstring& logPath) {
    nativo = true;
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    shell::inst = hi;
    shell::dir = dirBin;
    g_log = _wfsopen(logPath.c_str(), L"w, ccs=UTF-8", _SH_DENYNO);
    Log(L"Shell nativo iniciando dentro do explorer (pid %lu), pasta %ls", GetCurrentProcessId(), dirBin.c_str());
    OleInitialize(nullptr);
    ctxmenu::Init(hi, nullptr);
    if (!ui::Init()) { Log(L"erro: Direct2D/DirectWrite"); return 1; }
    LoadSettings();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &g_origWork, 0);

    simbolo::Dir() = shell::dir.substr(0, shell::dir.find_last_of(L'\\')) + L"\\icones\\simbolos";
    simbolo::Preload();
    apps::Load(shell::dir + L"\\" EXE_FINDER);
    apps::Refresh();

    WNDCLASSW mc{}; mc.lpfnWndProc = MsgProc; mc.hInstance = hi; mc.lpszClassName = L"ShellMensagens";
    RegisterClassW(&mc);
    g_msg = CreateWindowExW(WS_EX_TOOLWINDOW, mc.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, hi, nullptr);
    apps::ours.push_back(g_msg);
    ChangeWindowMessageFilterEx(g_msg, RegisterWindowMessageW(L"C_ThemeMenuVidro"), MSGFLT_ALLOW, nullptr);

    if (!menubar::Create(hi) || !dock::Create(hi) || !launchpad::Create(hi) || !missioncontrol::Create(hi) || !central::Create(hi) || !spotlight::Create(hi) || !alertas::Create(hi) || !sobre::Create(hi) || !seletor::Create(hi) || !som::Create(hi)) { Log(L"erro criando as janelas"); Restore(); return 1; }
    instalados::Start();
    indice::Start();
    revelar::Start();
    ponteiro::Start();
    ponteiro::TemaLeopard(liquid::Leopard());
    genio::Create(hi);
    widgets::Create(hi);
    notificacoes::Create(hi);
    ilha::Create(hi);
    notarapida::Create(hi);
    progresso::Create(hi);
    cantos::Start();
    tray::Start([] { menubar::Update(); });
    menus::Start();
    dialogs::Start();
    pastas::Start();
    if (GetFileAttributesW(L"C:\\Users\\Public\\MacMesa-desligada.txt") == INVALID_FILE_ATTRIBUTES)
        mesa::Start(hi, g_msg);
    else Log(L"MacMesa-desligada.txt: a mesa fica com o Windows");
    limites::Start();
    sombras::Start();
    if (GetFileAttributesW(L"C:\\Users\\Public\\MacInjecao-desligada.txt") == INVALID_FILE_ATTRIBUTES) janelas::Start();
    else Log(L"MacInjecao-desligada.txt: nada é carregado nos outros programas (cantos de 8 px)");
    barras::Start();
    shell::ApplyWorkArea();

    WM_SHELLHOOK = RegisterWindowMessageW(L"SHELLHOOK");
    RegisterShellHookWindow(g_msg);
    g_fullHook = shell::Setting(L"tecla_windows_launchpad", L"1") == L"1";
    g_macKeys = shell::Setting(L"atalhos_mac", L"1") == L"1"; g_winHVoz = shell::Setting(L"atalho_win_h", L"ocultar") == L"voz"; g_seletorMac = shell::Setting(L"seletor_mac", L"1") != L"0";
    g_capturaExe = GetFileAttributesW((shell::dir + L"\\" EXE_SCREENSHOT).c_str()) != INVALID_FILE_ATTRIBUTES;
    EnsureScreenshot();
    g_volumeKeys = shell::Setting(L"volume_mac", L"1") == L"1";
    if (g_fullHook || g_volumeKeys) std::thread(KeyThread).detach();
    SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, OnWinEvent, 0, 0, WINEVENT_OUTOFCONTEXT);
    jogo::GanchoPosicao(OnWinEvent, WINEVENT_OUTOFCONTEXT);
    SetTimer(g_msg, 1, 1000, nullptr);
    SetTimer(g_msg, 9, 3000, nullptr);
    Log(L"pronto (nativo): %zu apps no Dock", apps::list.size());
    PreloadApps();

    MSG msg;
    sentinela::Start(g_msg);
    while (GetMessageW(&msg, nullptr, 0, 0)) { mesa::Pulse(); sentinela::ultimaMsg = msg.message; sentinela::ultimaJanela = msg.hwnd; TranslateMessage(&msg); DispatchMessageW(&msg); }
    Restore();
    DeregisterShellHookWindow(g_msg);
    Log(L"Shell nativo encerrado");
    LogDescarrega();
    if (g_log) fflush(g_log);
    return 0;
}
