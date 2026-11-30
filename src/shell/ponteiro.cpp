#include "shell.h"
#include <dwmapi.h>
#include <algorithm>
#include <cmath>
#include <deque>
#include <map>
#include <thread>
#include <atomic>

namespace {

const double WINDOW_MS = 700;
const float SENSITIVITY = 4.f;
const float MIN_DIAG = 90.f;
const float FIRST = 4.0f, STEP = 0.75f, MAXMAG = 6.0f;
const double SLOW_MS = 110;
const double HOLD_MS = 450;
const float FAST = 1.1f;
const double GROW_MS = 200, SHRINK_MS = 170;

struct Sample { double t; float x, y; };
std::deque<Sample> g_hist;
std::atomic<DWORD> g_tid;
HWND g_wnd;
float g_dpiK = 1;

struct Kind { DWORD ocr; const wchar_t* reg; LPCWSTR idc; };
const Kind KINDS[] = { { 32512, L"Arrow", IDC_ARROW }, { 32513, L"IBeam", IDC_IBEAM }, { 32649, L"Hand", IDC_HAND } };
const Kind* g_kind;
std::wstring g_file;
std::map<int, HCURSOR> g_cache;
int g_base = 32;
int g_applied = 0;

float g_mag = 1, g_from = 1, g_target = 1;
double g_animAt = 0, g_animMs = GROW_MS, g_lastShake = 0, g_lastFast = 0;
POINT g_prevPt{}; double g_prevAt = 0;

float InOutCubic(float t) { t = std::clamp(t, 0.f, 1.f); return t < 0.5f ? 4 * t * t * t : 1 - std::pow(-2 * t + 2, 3.f) / 2; }
float OutCubic(float t) { t = std::clamp(t, 0.f, 1.f); return 1 - std::pow(1 - t, 3.f); }

bool Detect(double now, float x, float y) {
    while (!g_hist.empty() && now - g_hist.front().t >= WINDOW_MS) g_hist.pop_front();
    auto same = [](float a, float b) { return (a >= -1 && b >= -1) || (a <= 1 && b <= 1); };
    if (g_hist.size() >= 2) {
        auto& p = g_hist[g_hist.size() - 2]; auto& q = g_hist.back();
        if (same(q.x - p.x, x - q.x) && same(q.y - p.y, y - q.y)) { q = { now, x, y }; return false; }
    }
    g_hist.push_back({ now, x, y });
    if (g_hist.size() < 4) return false;
    float dist = 0, l = g_hist[0].x, r = l, t = g_hist[0].y, b = t;
    for (size_t i = 1; i < g_hist.size(); i++) {
        dist += std::hypot(g_hist[i].x - g_hist[i - 1].x, g_hist[i].y - g_hist[i - 1].y);
        l = std::min(l, g_hist[i].x); r = std::max(r, g_hist[i].x); t = std::min(t, g_hist[i].y); b = std::max(b, g_hist[i].y);
    }
    float diag = std::hypot(r - l, b - t);
    if (diag < MIN_DIAG * g_dpiK) return false;
    if (dist / diag > SENSITIVITY) { g_hist.clear(); return true; }
    return false;
}

const Kind* CurrentKind() {
    CURSORINFO ci{ sizeof(ci) };
    if (!GetCursorInfo(&ci) || !(ci.flags & CURSOR_SHOWING) || !ci.hCursor) return nullptr;
    for (auto& k : KINDS) if (LoadCursorW(nullptr, k.idc) == ci.hCursor) return &k;
    return nullptr;
}

HCURSOR Load(int size) {
    auto f = g_cache.find(size);
    if (f != g_cache.end()) return f->second;
    HCURSOR c = g_file.empty()
        ? (HCURSOR)LoadImageW(nullptr, MAKEINTRESOURCEW(g_kind->ocr), IMAGE_CURSOR, size, size, 0)
        : (HCURSOR)LoadImageW(nullptr, g_file.c_str(), IMAGE_CURSOR, size, size, LR_LOADFROMFILE);
    g_cache[size] = c;
    return c;
}

void ClearCache() { for (auto& [s, c] : g_cache) if (c) DestroyCursor(c); g_cache.clear(); }

void RestoreScheme() {
    if (!g_applied) return;
    SystemParametersInfoW(SPI_SETCURSORS, 0, nullptr, 0);
    g_applied = 0;
}

void Apply(float mag) {
    if (!g_kind) return;
    int size = (int)std::lround(g_base * mag / 2) * 2;
    if (mag <= 1.001f || size <= g_base) { RestoreScheme(); return; }
    if (size == g_applied) return;
    HCURSOR c = Load(size);
    if (!c) return;
    if (SetSystemCursor(CopyCursor(c), g_kind->ocr)) g_applied = size;
}

void Begin() {
    g_kind = CurrentKind();
    if (!g_kind) return;
    wchar_t raw[MAX_PATH] = {}, path[MAX_PATH] = {}; DWORD cb = sizeof(raw);
    RegGetValueW(HKEY_CURRENT_USER, L"Control Panel\\Cursors", g_kind->reg, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, nullptr, raw, &cb);
    ExpandEnvironmentStringsW(raw, path, MAX_PATH);
    std::wstring p = path;
    bool ani = p.size() > 4 && !_wcsicmp(p.c_str() + p.size() - 4, L".ani");
    if (ani) { g_kind = nullptr; return; }
    if (p != g_file) ClearCache();
    g_file = p;
    UINT dpi = GetDpiForSystem();
    g_base = GetSystemMetricsForDpi(SM_CXCURSOR, dpi);
    if (g_base < 16) g_base = 32;
}

void Animate(double now) {
    float t = (float)((now - g_animAt) / g_animMs);
    g_mag = g_from + (g_target - g_from) * (g_target < g_from ? OutCubic(t) : InOutCubic(t));
    if (t >= 1) g_mag = g_target;
    Apply(g_mag);
}

void AnimateTo(float target, double now) {
    g_from = g_mag; g_target = target; g_animAt = now;
    g_animMs = target > g_mag ? GROW_MS : SHRINK_MS;
}

const UINT WM_PT_PAUSA = WM_APP + 0x50;

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_PT_PAUSA) {
        RAWINPUTDEVICE rid{ 0x01, 0x02, w ? (DWORD)RIDEV_REMOVE : (DWORD)RIDEV_INPUTSINK, w ? nullptr : h };
        RegisterRawInputDevices(&rid, 1, sizeof(rid));
        if (w) { g_hist.clear(); AnimateTo(1.f, anim::Now()); }
        return 0;
    }
    if (m == WM_INPUT) {
        RAWINPUT ri; UINT sz = sizeof(ri);
        if (GetRawInputData((HRAWINPUT)l, RID_INPUT, &ri, &sz, sizeof(RAWINPUTHEADER)) != (UINT)-1 && ri.header.dwType == RIM_TYPEMOUSE) {
            double now = anim::Now();
            if (GetAsyncKeyState(VK_LBUTTON) < 0 || GetAsyncKeyState(VK_RBUTTON) < 0 || GetAsyncKeyState(VK_MBUTTON) < 0) { g_hist.clear(); return 0; }
            POINT p; GetCursorPos(&p);
            if (g_prevAt <= 0 || now - g_prevAt >= 4) {
                if (g_prevAt > 0 && now - g_prevAt < 100) {
                    float v = (float)(std::hypot((double)p.x - g_prevPt.x, (double)p.y - g_prevPt.y) / (now - g_prevAt));
                    if (v > FAST * g_dpiK) g_lastFast = now;
                }
                g_prevPt = p; g_prevAt = now;
            }
            if (Detect(now, (float)p.x, (float)p.y)) {
                if (g_target <= 1.f) Begin();
                if (g_kind) {
                    float target = g_target <= 1.f ? FIRST : std::min(MAXMAG, g_target + STEP);
                    if (target != g_target) AnimateTo(target, now);
                    g_lastShake = now; g_lastFast = now;
                }
            }
        }
        return DefWindowProcW(h, m, w, l);
    }
    return DefWindowProcW(h, m, w, l);
}

void Thread() {
    g_tid = GetCurrentThreadId();
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    g_dpiK = GetDpiForSystem() / 96.f;
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = GetModuleHandleW(nullptr); wc.lpszClassName = L"ShellPonteiro";
    RegisterClassW(&wc);
    g_wnd = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, wc.hInstance, nullptr);
    RAWINPUTDEVICE rid{ 0x01, 0x02, RIDEV_INPUTSINK, g_wnd };
    if (!g_wnd || !RegisterRawInputDevices(&rid, 1, sizeof(rid))) { Log(L"ponteiro: sem raw input (%lu)", GetLastError()); return; }
    Log(L"ponteiro: sacudir para localizar ligado");
    MSG msg;
    for (;;) {
        bool busy = g_mag != g_target || g_target > 1.f;
        if (!busy) {
            if (GetMessageW(&msg, nullptr, 0, 0) <= 0) break;
            DispatchMessageW(&msg);
            continue;
        }
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) { if (msg.message == WM_QUIT) goto out; DispatchMessageW(&msg); }
        double now = anim::Now();
        if (g_target > 1.f && (now - g_lastFast > SLOW_MS || now - g_lastShake > HOLD_MS)) { AnimateTo(1.f, now); g_hist.clear(); }
        if (g_mag != g_target) { Animate(now); DwmFlush(); }
        else MsgWaitForMultipleObjects(0, nullptr, FALSE, 30, QS_ALLINPUT);
        if (g_mag == 1.f && g_target == 1.f) { RestoreScheme(); g_kind = nullptr; }
    }
out:
    RestoreScheme();
    ClearCache();
}

}

void ponteiro::Start() {
    if (shell::Setting(L"sacudir_ponteiro", L"1") != L"1") return;
    std::thread(Thread).detach();
}

void ponteiro::Pausar(bool p) { if (g_wnd) PostMessageW(g_wnd, WM_PT_PAUSA, p ? 1 : 0, 0); }

void ponteiro::Stop() {
    if (DWORD t = g_tid) PostThreadMessageW(t, WM_QUIT, 0, 0);
    SystemParametersInfoW(SPI_SETCURSORS, 0, nullptr, 0);
}

namespace {
struct Papel { const wchar_t* reg; const wchar_t* arquivo; };
const Papel LEO_CURSORES[] = {
    { L"Arrow", L"Normal Select.cur" }, { L"Help", L"Help Select.cur" }, { L"AppStarting", L"RainbowSwirl-Background.ani" },
    { L"Wait", L"RainbowSwirl-Busy.ani" }, { L"Crosshair", L"Precision Select.cur" }, { L"IBeam", L"Text Select.cur" },
    { L"NWPen", L"Handwriting.cur" }, { L"No", L"Unavailable.cur" }, { L"SizeNS", L"Vertical Resize.cur" },
    { L"SizeWE", L"Horizontal Resize.cur" }, { L"SizeNWSE", L"Diagonal Resize 1.cur" }, { L"SizeNESW", L"Diagonal Resize 2.cur" },
    { L"SizeAll", L"Move.cur" }, { L"UpArrow", L"Alternate Select.cur" }, { L"Hand", L"Link Select.cur" },
};
const wchar_t* CUR_KEY = L"Control Panel\\Cursors";
std::wstring LeoDir() { return shell::dir.substr(0, shell::dir.find_last_of(L'\\')) + L"\\cursor\\Leopard"; }
std::wstring AntesPath() {
    wchar_t ad[MAX_PATH] = {};
    GetEnvironmentVariableW(L"APPDATA", ad, MAX_PATH);
    return std::wstring(ad) + L"\\Shell\\cursor-antes.txt";
}
std::wstring LerCur(const wchar_t* nome) {
    wchar_t v[MAX_PATH * 2] = {}; DWORD cb = sizeof(v);
    if (RegGetValueW(HKEY_CURRENT_USER, CUR_KEY, nome, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND, nullptr, v, &cb) != ERROR_SUCCESS) return L"";
    return v;
}
void GravarCur(const wchar_t* nome, const std::wstring& v, bool expand = true) {
    HKEY k;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, CUR_KEY, 0, KEY_SET_VALUE, &k) != ERROR_SUCCESS) return;
    RegSetValueExW(k, nome, 0, expand ? REG_EXPAND_SZ : REG_SZ, (const BYTE*)v.c_str(), (DWORD)((v.size() + 1) * sizeof(wchar_t)));
    RegCloseKey(k);
}
}

void ponteiro::TemaLeopard(bool on) {
    std::wstring dir = LeoDir();
    std::wstring arrow = dir + L"\\Normal Select.cur";
    bool ativo = !_wcsicmp(LerCur(L"Arrow").c_str(), arrow.c_str());
    if (on) {
        if (ativo) return;
        if (GetFileAttributesW(arrow.c_str()) == INVALID_FILE_ATTRIBUTES) { Log(L"cursor do Leopard: arquivos não encontrados em %ls", dir.c_str()); return; }
        if (GetFileAttributesW(AntesPath().c_str()) == INVALID_FILE_ATTRIBUTES) {
            FILE* f = nullptr;
            if (_wfopen_s(&f, AntesPath().c_str(), L"w, ccs=UTF-8") || !f) { Log(L"cursor do Leopard: não deu para guardar o anterior"); return; }
            fwprintf(f, L"(Default)=%ls\n", LerCur(nullptr).c_str());
            for (auto& p : LEO_CURSORES) fwprintf(f, L"%ls=%ls\n", p.reg, LerCur(p.reg).c_str());
            fclose(f);
        }
        GravarCur(nullptr, L"Mac OS X Leopard", false);
        for (auto& p : LEO_CURSORES) GravarCur(p.reg, dir + L"\\" + p.arquivo);
        SystemParametersInfoW(SPI_SETCURSORS, 0, nullptr, SPIF_SENDCHANGE);
        Log(L"cursor do Leopard aplicado (o anterior em %ls)", AntesPath().c_str());
        return;
    }
    FILE* f = nullptr;
    if (_wfopen_s(&f, AntesPath().c_str(), L"r, ccs=UTF-8") || !f) return;
    std::vector<std::pair<std::wstring, std::wstring>> antes;
    wchar_t line[MAX_PATH * 2 + 64];
    while (fgetws(line, (int)std::size(line), f)) {
        std::wstring s = line;
        while (!s.empty() && (s.back() == L'\n' || s.back() == L'\r')) s.pop_back();
        size_t eq = s.find(L'=');
        if (eq != std::wstring::npos) antes.push_back({ s.substr(0, eq), s.substr(eq + 1) });
    }
    fclose(f);
    if (ativo) {
        for (auto& [k, v] : antes) GravarCur(k == L"(Default)" ? nullptr : k.c_str(), v, k != L"(Default)");
        SystemParametersInfoW(SPI_SETCURSORS, 0, nullptr, SPIF_SENDCHANGE);
        Log(L"cursor do Leopard: esquema anterior devolvido");
    }
    DeleteFileW(AntesPath().c_str());
}
