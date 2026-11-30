#pragma once
#include <windows.h>
#include <cstdio>
#include <string>
#include <vector>

namespace ctxmenu {

struct Options {
    bool demo = false;
    int fadeMs = 160;
};

void Init(HINSTANCE inst, FILE* log, Options opt = {});

bool ForwardOwnerMsg(UINT msg, WPARAM wp, LPARAM lp, LRESULT* res);

void Warmup(HWND owner, const std::wstring& folder, const std::wstring& file);
void WarmupAsync(const std::wstring& folder, const std::wstring& file);

struct Glass {
    bool liquid = false;
    bool golden = false;
    bool leopard = false;
    float (*alpha)(float) = nullptr;
};
void SetGlass(const Glass& g);
wchar_t AutoIcon(const std::wstring& label);
void PlainNext();
void AboveNext();

bool IsOpen();
void Close();

struct Result {
    bool chosen = false;
    bool rename = false;
    std::wstring verb;
    HRESULT hr = S_OK;
    int extra = 0;
};

Result Show(HWND owner, POINT screenPt, const std::wstring& folder,
            const std::vector<std::wstring>& paths, bool full);

struct Dot { int id = 0; UINT32 rgb = 0; bool on = false; };
struct Item {
    std::wstring label;
    int id = 0;
    bool checked = false, disabled = false, separator = false;
    std::wstring shortcut;
    std::vector<Item> sub;
    wchar_t icon = 0;
    std::vector<Dot> dots;
    UINT32 swatch = 0;
    std::vector<BYTE> imgPx;
    UINT img = 0;
};
const UINT32 SWATCH_AUTO = 0xFE000000;
int ShowItems(HWND owner, POINT screenPt, const std::vector<Item>& items);
void ExtraNext(const std::vector<Item>& items);

HRESULT GetUIObject(HWND owner, const std::vector<std::wstring>& paths, REFIID riid, void** out);

HRESULT InvokeVerb(HWND owner, const std::wstring& folder, const std::vector<std::wstring>& paths, const char* verb);

bool DumpToLog(HWND owner, const std::wstring& path, bool background);

}
