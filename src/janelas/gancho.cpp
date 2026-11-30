#include <windows.h>
#include "../comum/gancho_mapa.h"

#ifndef _WIN64
#pragma comment(linker, "/EXPORT:GetMsgProc=_GetMsgProc@12")
#endif

namespace {
GanchoMapa* volatile g_mapa;
LONG g_gen;
HOOKPROC volatile g_proc;
SRWLOCK g_trava = SRWLOCK_INIT;

GanchoMapa* Mapa() {
    if (g_mapa) return g_mapa;
    HANDLE h = OpenFileMappingW(FILE_MAP_READ, FALSE, GANCHO_MAPA);
    if (!h) return nullptr;
    void* v = MapViewOfFile(h, FILE_MAP_READ, 0, 0, sizeof(GanchoMapa));
    CloseHandle(h);
    if (!v) return nullptr;
    if (((GanchoMapa*)v)->tamanho != sizeof(GanchoMapa)) { UnmapViewOfFile(v); return nullptr; }
    if (InterlockedCompareExchangePointer((PVOID volatile*)&g_mapa, v, nullptr) != nullptr) UnmapViewOfFile(v);
    return g_mapa;
}

void Atualiza(GanchoMapa* m) {
    AcquireSRWLockExclusive(&g_trava);
    LONG gen = m->gen;
    if (gen != g_gen) {
        wchar_t p[520];
#ifdef _WIN64
        lstrcpynW(p, m->real64, 520);
#else
        lstrcpynW(p, m->real32, 520);
#endif
        HMODULE dll = p[0] ? LoadLibraryW(p) : nullptr;
        g_proc = dll ? (HOOKPROC)GetProcAddress(dll, "GetMsgProc") : nullptr;
        g_gen = gen;
    }
    ReleaseSRWLockExclusive(&g_trava);
}
}

extern "C" __declspec(dllexport) LRESULT CALLBACK GetMsgProc(int code, WPARAM w, LPARAM l) {
    if (GanchoMapa* m = Mapa()) {
        if (m->gen != g_gen) Atualiza(m);
        if (HOOKPROC p = g_proc) return p(code, w, l);
    }
    return CallNextHookEx(nullptr, code, w, l);
}

BOOL WINAPI DllMain(HINSTANCE h, DWORD reason, LPVOID) {
    if (reason == DLL_PROCESS_ATTACH) DisableThreadLibraryCalls(h);
    return TRUE;
}
