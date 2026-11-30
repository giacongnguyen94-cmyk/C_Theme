#pragma once
#include <windows.h>
#include <cstdio>
#include <map>
#include <string>

namespace ajarq {

inline bool LerLinha(FILE* f, std::wstring& s) {
    s.clear();
    wchar_t buf[1024];
    bool leu = false;
    while (fgetws(buf, (int)(sizeof(buf) / sizeof(buf[0])), f)) {
        leu = true;
        s += buf;
        if (!s.empty() && s.back() == L'\n') break;
    }
    while (!s.empty() && (s.back() == L'\n' || s.back() == L'\r')) s.pop_back();
    return leu;
}

inline bool Ler(const std::wstring& path, std::map<std::wstring, std::wstring>& out) {
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, path.c_str(), L"r, ccs=UTF-8") || !fp) return false;
    std::wstring s;
    while (LerLinha(fp, s)) {
        while (!s.empty() && s.back() == L' ') s.pop_back();
        size_t eq = s.find(L'=');
        if (eq != std::wstring::npos && !s.empty() && s[0] != L'#') out[s.substr(0, eq)] = s.substr(eq + 1);
    }
    fclose(fp);
    return true;
}

inline bool Gravar(const std::wstring& path, const std::map<std::wstring, std::wstring>& m) {
    std::wstring tmp = path + L".tmp";
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, tmp.c_str(), L"w, ccs=UTF-8") || !fp) return false;
    for (auto& [k, v] : m) fwprintf(fp, L"%ls=%ls\n", k.c_str(), v.c_str());
    bool ok = fflush(fp) == 0;
    fclose(fp);
    if (!ok) { DeleteFileW(tmp.c_str()); return false; }
    for (int i = 0; i < 5; i++) {
        if (MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
        Sleep(10);
    }
    DeleteFileW(tmp.c_str());
    if (_wfopen_s(&fp, path.c_str(), L"w, ccs=UTF-8") || !fp) return false;
    for (auto& [k, v] : m) fwprintf(fp, L"%ls=%ls\n", k.c_str(), v.c_str());
    fclose(fp);
    return true;
}

inline bool GravarTexto(const std::wstring& path, const std::wstring& texto) {
    std::wstring tmp = path + L".tmp";
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, tmp.c_str(), L"w, ccs=UTF-8") || !fp) return false;
    fputws(texto.c_str(), fp);
    bool ok = fflush(fp) == 0;
    fclose(fp);
    if (!ok) { DeleteFileW(tmp.c_str()); return false; }
    for (int i = 0; i < 5; i++) {
        if (MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
        Sleep(10);
    }
    DeleteFileW(tmp.c_str());
    return false;
}

}
