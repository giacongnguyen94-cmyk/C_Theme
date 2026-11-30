#pragma once
#include <windows.h>

namespace barramac {

inline bool Ligar() {
    static int st = -1;
    if (st >= 0) return st == 1;
    st = 0;
    wchar_t p[MAX_PATH] = {};
    DWORD n = GetModuleFileNameW(nullptr, p, MAX_PATH);
    wchar_t* s = n ? wcsrchr(p, L'\\') : nullptr;
    if (!s || (size_t)(s + 1 - p) + 20 >= MAX_PATH) return false;
    wcscpy_s(s + 1, MAX_PATH - (s + 1 - p), L"C_ThemeWindow.dll");
    HMODULE m = LoadLibraryExW(p, nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
    auto f = m ? (BOOL(WINAPI*)())GetProcAddress(m, "C_ThemePropria") : nullptr;
    if (f && f()) st = 1;
    return st == 1;
}

}
