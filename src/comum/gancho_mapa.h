#pragma once
#include <windows.h>

#define GANCHO_MAPA L"Local\\C_ThemeGanchoMapa1"

struct GanchoMapa {
    DWORD tamanho;
    volatile LONG gen;
    wchar_t real64[520];
    wchar_t real32[520];
    wchar_t gancho32[520];
};
