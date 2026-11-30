#include "shell.h"
#include "../comum/pressao.h"
#include "../comum/nomes.h"
#include <dwmapi.h>
#include <tlhelp32.h>
#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <d3d11.h>
#include <dxgi1_3.h>
#include <algorithm>
#include <map>
#include <set>
#include <string>
#include <vector>

ID3D11Device* BackdropD3D();
ID3D11Device* GenioD3D();

namespace {

const UINT_PTR T_MEM = 0x4D454D;
const DWORD NAP_AFTER = 30000;
const DWORD HELPERS_EVERY = 300000;

struct Nap {
    std::wstring exe;
    DWORD hiddenSince = 0;
    DWORD retryAt = 0;
    bool napped = false;
    PROCESS_POWER_THROTTLING_STATE before{};
    bool hadBefore = false;
};

std::map<DWORD, Nap> g_procs;
HWINEVENTHOOK g_ev;
int g_level;
DWORD g_lastForceQuit, g_lastHelpers, g_startedAt;
IMMDeviceEnumerator* g_mm;

std::wstring Lower(std::wstring s) { for (auto& c : s) c = (wchar_t)towlower(c); return s; }

std::wstring ExeOf(DWORD pid) {
    std::wstring r;
    if (HANDLE h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)) {
        wchar_t p[MAX_PATH]; DWORD n = MAX_PATH;
        if (QueryFullProcessImageNameW(h, 0, p, &n)) { r = p; r = r.substr(r.find_last_of(L'\\') + 1); }
        CloseHandle(h);
    }
    return Lower(r);
}

const DWORD EXE_CACHE_MS = 120000;
std::map<DWORD, std::pair<std::wstring, DWORD>> g_exeCache;

std::wstring ExeOfCached(DWORD pid, DWORD now) {
    auto it = g_exeCache.find(pid);
    if (it != g_exeCache.end() && now - it->second.second < EXE_CACHE_MS) return it->second.first;
    std::wstring e = ExeOf(pid);
    if (!e.empty()) g_exeCache[pid] = { e, now };
    else if (it != g_exeCache.end()) g_exeCache.erase(it);
    return e;
}

bool NapOn() { return shell::Setting(L"app_nap", L"1") != L"0"; }

bool Excluded(const std::wstring& exe) {
    static const wchar_t* always[] = { L"c_themeshell.exe", L"c_themewindow32host.exe", L"explorer.exe", L"dwm.exe", L"searchhost.exe",
                                       L"startmenuexperiencehost.exe", L"shellexperiencehost.exe", L"textinputhost.exe", L"applicationframehost.exe",
                                       L"lockapp.exe", L"taskmgr.exe", L"obs64.exe", L"obs32.exe" };
    for (auto* a : always) if (exe == a) return true;
    std::wstring list = Lower(shell::Setting(L"app_nap_excluir", L"ableton*,audiocore*,insightful*,workpuls*,claude.exe"));
    size_t i = 0;
    while (i <= list.size()) {
        size_t j = list.find(L',', i); if (j == std::wstring::npos) j = list.size();
        std::wstring one = list.substr(i, j - i);
        while (!one.empty() && one.front() == L' ') one.erase(0, 1);
        while (!one.empty() && one.back() == L' ') one.pop_back();
        if (!one.empty()) {
            if (one.back() == L'*') { if (exe.rfind(one.substr(0, one.size() - 1), 0) == 0) return true; }
            else if (exe == one || exe == one + L".exe") return true;
        }
        i = j + 1;
    }
    return false;
}

const DWORD AUDIO_DEVS_MS = 60000;
std::map<std::wstring, IAudioSessionManager2*> g_audioMan;
DWORD g_audioDevsAt;

void AudioDevices() {
    for (auto& [_, m] : g_audioMan) m->Release();
    g_audioMan.clear();
    if (!g_mm) CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&g_mm));
    if (!g_mm) return;
    for (EDataFlow flow : { eRender, eCapture }) {
        IMMDeviceCollection* col = nullptr;
        if (FAILED(g_mm->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &col)) || !col) continue;
        UINT n = 0; col->GetCount(&n);
        for (UINT d = 0; d < n; d++) {
            IMMDevice* dev = nullptr;
            if (FAILED(col->Item(d, &dev)) || !dev) continue;
            LPWSTR id = nullptr;
            if (SUCCEEDED(dev->GetId(&id)) && id) {
                if (!g_audioMan.count(id)) {
                    IAudioSessionManager2* man = nullptr;
                    if (SUCCEEDED(dev->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, (void**)&man)) && man) g_audioMan[id] = man;
                }
                CoTaskMemFree(id);
            }
            dev->Release();
        }
        col->Release();
    }
}

std::set<DWORD> AudioPids(DWORD now) {
    std::set<DWORD> r;
    if (!g_mm || !g_audioDevsAt || now - g_audioDevsAt > AUDIO_DEVS_MS) { AudioDevices(); g_audioDevsAt = now; }
    for (auto& [_, man] : g_audioMan) {
        IAudioSessionEnumerator* en = nullptr;
        if (FAILED(man->GetSessionEnumerator(&en)) || !en) continue;
        int cnt = 0; en->GetCount(&cnt);
        for (int s = 0; s < cnt; s++) {
            IAudioSessionControl* c = nullptr;
            if (FAILED(en->GetSession(s, &c)) || !c) continue;
            AudioSessionState st;
            IAudioSessionControl2* c2 = nullptr;
            if (SUCCEEDED(c->GetState(&st)) && st == AudioSessionStateActive && SUCCEEDED(c->QueryInterface(IID_PPV_ARGS(&c2))) && c2) {
                DWORD pid = 0; c2->GetProcessId(&pid);
                if (pid) r.insert(pid);
            }
            if (c2) c2->Release();
            c->Release();
        }
        en->Release();
    }
    return r;
}

bool SetThrottle(DWORD pid, bool on, Nap& n) {
    HANDLE h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, FALSE, pid);
    if (!h) return false;
    bool ok;
    if (on) {
        PROCESS_POWER_THROTTLING_STATE cur{ PROCESS_POWER_THROTTLING_CURRENT_VERSION };
        n.hadBefore = GetProcessInformation(h, ProcessPowerThrottling, &cur, sizeof(cur)) != FALSE;
        n.before = cur;
        if (n.hadBefore && (cur.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED)) { CloseHandle(h); return false; }
        PROCESS_POWER_THROTTLING_STATE s{ PROCESS_POWER_THROTTLING_CURRENT_VERSION };
        s.ControlMask = s.StateMask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        ok = SetProcessInformation(h, ProcessPowerThrottling, &s, sizeof(s)) != FALSE;
    } else {
        PROCESS_POWER_THROTTLING_STATE s{ PROCESS_POWER_THROTTLING_CURRENT_VERSION };
        if (n.hadBefore) { s.ControlMask = n.before.ControlMask; s.StateMask = n.before.StateMask; }
        ok = SetProcessInformation(h, ProcessPowerThrottling, &s, sizeof(s)) != FALSE;
    }
    CloseHandle(h);
    return ok;
}

void Wake(DWORD pid, const wchar_t* why) {
    auto it = g_procs.find(pid);
    if (it == g_procs.end()) return;
    it->second.hiddenSince = 0;
    if (!it->second.napped) return;
    SetThrottle(pid, false, it->second);
    it->second.napped = false;
    Log(L"memoria: %ls acordou (%ls)", it->second.exe.c_str(), why);
}

void Trim(DWORD pid) {
    if (HANDLE h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)) {
        SetProcessWorkingSetSizeEx(h, (SIZE_T)-1, (SIZE_T)-1, 0);
        CloseHandle(h);
    }
}

void TrimGpu(ID3D11Device* d) {
    if (!d) return;
    IDXGIDevice3* dx = nullptr;
    if (SUCCEEDED(d->QueryInterface(IID_PPV_ARGS(&dx))) && dx) { dx->Trim(); dx->Release(); }
}

bool Covered(HRGN covered, const RECT& r) {
    HRGN me = CreateRectRgnIndirect(&r);
    int k = CombineRgn(me, me, covered, RGN_DIFF);
    DeleteObject(me);
    return k == NULLREGION;
}

struct Scan { std::map<DWORD, bool> any, visible; HRGN covered; RECT desk; DWORD self; };

BOOL CALLBACK ScanWin(HWND h, LPARAM l) {
    Scan& s = *(Scan*)l;
    if (!IsWindowVisible(h)) return TRUE;
    BOOL cloaked = FALSE; DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloaked, sizeof(cloaked));
    LONG st = GetWindowLongW(h, GWL_STYLE), ex = GetWindowLongW(h, GWL_EXSTYLE);
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    if (pid == s.self) return TRUE;
    bool app = (st & WS_CAPTION) == WS_CAPTION || (ex & WS_EX_APPWINDOW);
    if (ex & WS_EX_TOOLWINDOW) app = false;
    bool iconic = IsIconic(h) != FALSE;
    RECT r{};
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof(r)))) GetWindowRect(h, &r);
    RECT on{};
    bool onScreen = IntersectRect(&on, &r, &s.desk) != FALSE;
    if (app) {
        s.any[pid];
        if (!cloaked && !iconic && onScreen && !Covered(s.covered, on)) s.visible[pid] = true;
    }
    if (!cloaked && !iconic && onScreen && !((ex & WS_EX_LAYERED) && (ex & WS_EX_TRANSPARENT)) && (r.right - r.left) > 80 && (r.bottom - r.top) > 80) {
        HRGN add = CreateRectRgnIndirect(&on);
        CombineRgn(s.covered, s.covered, add, RGN_OR);
        DeleteObject(add);
    }
    return TRUE;
}

void NapTick(DWORD now) {
    if (!NapOn()) {
        for (auto& [pid, n] : g_procs) if (n.napped) { SetThrottle(pid, false, n); n.napped = false; }
        g_procs.clear();
        return;
    }
    Scan s{};
    s.self = GetCurrentProcessId();
    s.covered = CreateRectRgn(0, 0, 0, 0);
    s.desk = { GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
               GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN) };
    EnumWindows(ScanWin, (LPARAM)&s);
    DeleteObject(s.covered);
    DWORD fgPid = 0; GetWindowThreadProcessId(GetForegroundWindow(), &fgPid);
    std::set<DWORD> audio = AudioPids(now);

    for (auto it = g_procs.begin(); it != g_procs.end();) {
        if (s.any.count(it->first)) { ++it; continue; }
        if (it->second.napped && SetThrottle(it->first, false, it->second)) Log(L"memoria: %ls acordou (sem janela)", it->second.exe.c_str());
        it = g_procs.erase(it);
    }

    std::set<std::wstring> soundExe, shownExe;
    for (DWORD a : audio) { std::wstring e = ExeOfCached(a, now); if (!e.empty()) soundExe.insert(Lower(e)); }
    for (auto& [pid, _] : s.any) {
        auto [it, fresh] = g_procs.try_emplace(pid);
        Nap& n = it->second;
        if (fresh) n.exe = ExeOf(pid);
        if (s.visible.count(pid) || pid == fgPid) shownExe.insert(Lower(n.exe));
    }
    for (auto& [pid, _] : s.any) {
        Nap& n = g_procs[pid];
        std::wstring le = Lower(n.exe);
        bool sound = audio.count(pid) || soundExe.count(le);
        bool awake = s.visible.count(pid) || pid == fgPid || shownExe.count(le) || sound || n.exe.empty() || Excluded(n.exe);
        if (awake) { if (n.napped) Wake(pid, sound ? L"som" : L"à vista"); n.hiddenSince = 0; continue; }
        if (!n.hiddenSince) n.hiddenSince = now ? now : 1;
        if (!n.napped && now - n.hiddenSince >= NAP_AFTER && (!n.retryAt || (int)(now - n.retryAt) >= 0)) {
            if (SetThrottle(pid, true, n)) { n.napped = true; Log(L"memoria: soneca para %ls (%u)", n.exe.c_str(), pid); }
            else n.retryAt = now + 600000;
        }
    }
}

void Purge(const wchar_t* why) {
    TrimGpu(ui::D3D());
    TrimGpu(BackdropD3D());
    TrimGpu(GenioD3D());
    int n = 0;
    for (auto& [pid, p] : g_procs) if (p.napped) { Trim(pid); n++; }
    for (const wchar_t* cls : { L"SequoiaCapturaMsg" }) if (HWND w = FindWindowW(cls, nullptr)) { DWORD pid = 0; GetWindowThreadProcessId(w, &pid); Trim(pid); }
    if (HWND w = FindWindowW(L"ArquivosJanela", L"​ArquivosReserva")) { DWORD pid = 0; GetWindowThreadProcessId(w, &pid); Trim(pid); }
    Log(L"memoria: liberada (%ls; %d apps em soneca compactados)", why, n);
}

void HelpersTick(DWORD now) {
    if (now - g_startedAt < 90000 || now - g_lastHelpers < HELPERS_EVERY) return;
    g_lastHelpers = now;
    if (HWND w = FindWindowW(L"SequoiaCapturaMsg", nullptr)) { DWORD pid = 0; GetWindowThreadProcessId(w, &pid); Trim(pid); }
    if (HWND w = FindWindowW(L"ArquivosJanela", L"​ArquivosReserva")) { DWORD pid = 0; GetWindowThreadProcessId(w, &pid); Trim(pid); }
}

void CALLBACK Tick(HWND, UINT, UINT_PTR, DWORD) {
    DWORD now = GetTickCount();
    PressaoMemoria p = MedirPressao();
    if (p.nivel != g_level) {
        Log(L"memoria: pressão %ls (disponível %.0f%%, commit %.0f%%)", p.nivel == 2 ? L"crítica" : p.nivel == 1 ? L"alta" : L"normal", p.livre * 100, p.commit * 100);
        static DWORD ultimaLimpeza;
        if (p.nivel > g_level && (p.nivel == 2 || !ultimaLimpeza || now - ultimaLimpeza >= 60000)) {
            ultimaLimpeza = now | 1;
            Purge(p.nivel == 2 ? L"pressão crítica" : L"pressão alta");
        }
        if (p.nivel == 2 && shell::Setting(L"aviso_memoria", L"0") == L"1" && (!g_lastForceQuit || now - g_lastForceQuit > 600000)) { g_lastForceQuit = now; shell::OpenForceQuit(true); }
        g_level = p.nivel;
    }
    static int k;
    if (++k % 2 == 0) NapTick(now);
    HelpersTick(now);
}

void CALLBACK OnEvent(HWINEVENTHOOK, DWORD ev, HWND h, LONG obj, LONG, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || !h || (ev != EVENT_SYSTEM_FOREGROUND && ev != EVENT_SYSTEM_MINIMIZEEND)) return;
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    if (pid) Wake(pid, L"veio para a frente");
}

}

namespace memoria {

void Start() {
    g_startedAt = GetTickCount();
    g_level = MedirPressao().nivel;
    SetTimer(nullptr, T_MEM, 2000, Tick);
    g_ev = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, nullptr, OnEvent, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    Log(L"memoria: ligado (pressão %ls; soneca de apps %ls)", g_level == 2 ? L"crítica" : g_level == 1 ? L"alta" : L"normal", NapOn() ? L"ligada" : L"desligada");
}

void Stop() {
    if (g_ev) { UnhookWinEvent(g_ev); g_ev = nullptr; }
    int n = 0;
    for (auto& [pid, p] : g_procs) if (p.napped) { SetThrottle(pid, false, p); p.napped = false; n++; }
    g_procs.clear();
    for (auto& [_, m] : g_audioMan) m->Release();
    g_audioMan.clear();
    g_audioDevsAt = 0;
    g_exeCache.clear();
    if (g_mm) { g_mm->Release(); g_mm = nullptr; }
    if (n) Log(L"memoria: %d apps acordados ao sair", n);
}

int Level() { return g_level; }

bool Napping(DWORD pid) { auto it = g_procs.find(pid); return it != g_procs.end() && it->second.napped; }

}
