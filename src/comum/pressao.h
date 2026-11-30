#pragma once
#include <windows.h>
#include <psapi.h>
#include <algorithm>

struct PressaoMemoria {
    float valor = 0;
    int nivel = 0;
    double livre = 1, commit = 0;
};

inline PressaoMemoria MedirPressao() {
    PressaoMemoria p;
    MEMORYSTATUSEX ms{ sizeof(ms) };
    if (!GlobalMemoryStatusEx(&ms) || !ms.ullTotalPhys) return p;
    PERFORMANCE_INFORMATION pi{ sizeof(pi) };
    if (GetPerformanceInfo(&pi, sizeof(pi)) && pi.CommitLimit) p.commit = (double)pi.CommitTotal / (double)pi.CommitLimit;
    p.livre = (double)ms.ullAvailPhys / (double)ms.ullTotalPhys;
    bool commitCritico = p.commit > 0.985 || (p.commit > 0.95 && p.livre < 0.25);
    p.nivel = (p.livre < 0.05 || commitCritico) ? 2 : (p.livre < 0.12 || p.commit > 0.88) ? 1 : 0;
    float v = (float)std::max((0.40 - p.livre) / 0.40, (p.commit - 0.55) / 0.45);
    v = std::clamp(v, 0.06f, 1.f);
    if (p.nivel == 1) v = std::max(v, 0.62f);
    if (p.nivel == 2) v = std::max(v, 0.86f);
    if (p.nivel == 0) v = std::min(v, 0.58f);
    p.valor = v;
    return p;
}
