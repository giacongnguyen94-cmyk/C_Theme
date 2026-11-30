#include "shell.h"
#include <atomic>

namespace {
std::atomic<bool> g_ativo{ false };
bool g_lido = false;
bool g_fraco = false;
bool g_bateria = false;
std::wstring g_modo;
HWND g_wnd;

bool PcFraco() {
    MEMORYSTATUSEX ms{ sizeof(ms) };
    GlobalMemoryStatusEx(&ms);
    SYSTEM_INFO si{}; GetNativeSystemInfo(&si);
    double gb = ms.ullTotalPhys / (1024.0 * 1024 * 1024);
    return gb <= 10.0 || si.dwNumberOfProcessors <= 4;
}

bool NaBateria() {
    SYSTEM_POWER_STATUS ps{};
    return GetSystemPowerStatus(&ps) && ps.ACLineStatus == 0;
}

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_POWERBROADCAST && w == PBT_APMPOWERSTATUSCHANGE) {
        if (leve::Atualizar()) backdrop::Reload();
        return TRUE;
    }
    return DefWindowProcW(h, m, w, l);
}
}

bool leve::Ativo() { return g_ativo; }

bool leve::Atualizar() {
    if (!g_lido) {
        g_lido = true;
        g_fraco = PcFraco();
        MEMORYSTATUSEX ms{ sizeof(ms) }; GlobalMemoryStatusEx(&ms);
        SYSTEM_INFO si{}; GetNativeSystemInfo(&si);
        Log(L"modo leve: PC com %.1f GB e %lu núcleos lógicos (%ls)", ms.ullTotalPhys / (1024.0 * 1024 * 1024), si.dwNumberOfProcessors,
            g_fraco ? L"fraco: o automático liga" : L"o automático só liga na bateria");
    }
    std::wstring modo = shell::Setting(L"modo_leve", L"auto");
    bool bat = NaBateria();
    bool on = modo == L"1" || (modo != L"0" && (g_fraco || bat));
    bool mudou = on != g_ativo.load();
    if (mudou || modo != g_modo || bat != g_bateria) {
        Log(L"modo leve: %ls (ajuste %ls, %ls)", on ? L"ligado" : L"desligado", modo.c_str(), bat ? L"na bateria" : L"na tomada");
    }
    g_modo = modo; g_bateria = bat;
    g_ativo = on;
    return mudou;
}

void leve::Start() {
    Atualizar();
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = shell::inst; wc.lpszClassName = L"ShellModoLeve";
    RegisterClassW(&wc);
    g_wnd = CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, nullptr, nullptr, shell::inst, nullptr);
}
