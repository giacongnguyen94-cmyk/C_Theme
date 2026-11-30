// Portions derived from stage-manager-for-windows (e1roy), MIT License, Copyright (c) 2026 Renkai.
#include "shell.h"
#include <dwmapi.h>
#include <algorithm>
#include <cmath>
#include <map>
#include <set>
#include <cstdio>
#include <shlobj.h>
#include "../comum/idioma.h"

namespace {

const UINT_PTR T_FRENTE = 1, T_REFRESH = 2, T_BORDA = 3, T_LOGO = 4;
const float STRIP_W = 190, THUMB_W = 138, THUMB_H = 92, ICON = 30, GAP = 26, LEFT = 10;
const int MAX_TILES = 6;
const DWORD ASSENTAR_MS = 1000;
const DWORD NOVA_MS = 1500;
const DWORD FECHOU_MS = 1000;

HWND g_strip;
ui::GpuSurface g_s;
HWINEVENTHOOK g_hookFrente, g_hookObj;
bool g_on;

DWORD Agora() { return GetTickCount(); }

struct Jan { HWND h; std::wstring app; DWORD pid; RECT r; bool frente; int z; };

std::wstring Classe(HWND h) { wchar_t c[128] = {}; GetClassNameW(h, c, 128); return c; }

bool Encoberta(HWND h) { DWORD c = 0; DwmGetWindowAttribute(h, DWMWA_CLOAKED, &c, sizeof(c)); return c != 0; }

RECT Moldura(HWND h) {
    RECT r{};
    if (FAILED(DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &r, sizeof(r)))) GetWindowRect(h, &r);
    return r;
}

std::map<DWORD, std::wstring> g_appDoPid;

std::wstring CaminhoDo(DWORD pid) {
    std::wstring s;
    if (HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)) {
        wchar_t b[MAX_PATH * 2]; DWORD n = MAX_PATH * 2;
        if (QueryFullProcessImageNameW(p, 0, b, &n)) s.assign(b, n);
        CloseHandle(p);
    }
    for (auto& c : s) c = (wchar_t)towupper(c);
    return s;
}

std::wstring AppDe(HWND h, const std::wstring& cls, DWORD pid) {
    if (cls == L"ApplicationFrameWindow") {
        struct C { DWORD pid, achado; } c{ pid, 0 };
        EnumChildWindows(h, [](HWND ch, LPARAM l) -> BOOL {
            auto* c = (C*)l;
            if (Classe(ch) != L"Windows.UI.Core.CoreWindow") return TRUE;
            DWORD p = 0; GetWindowThreadProcessId(ch, &p);
            if (p && p != c->pid) { c->achado = p; return FALSE; }
            return TRUE;
        }, (LPARAM)&c);
        if (!c.achado) { wchar_t t[256] = {}; GetWindowTextW(h, t, 256); std::wstring k = L"FRAME:" + std::wstring(t); for (auto& ch : k) ch = (wchar_t)towupper(ch); return k; }
        pid = c.achado;
    }
    auto it = g_appDoPid.find(pid);
    if (it != g_appDoPid.end()) return it->second;
    std::wstring k = CaminhoDo(pid);
    if (k.empty()) k = L"PID:" + std::to_wstring(pid);
    g_appDoPid[pid] = k;
    return k;
}

bool JanelaDeApp(HWND h, HWND fg, Jan* out) {
    if (!IsWindowVisible(h) || GetAncestor(h, GA_ROOT) != h || IsIconic(h)) return false;
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    if (!pid || pid == GetCurrentProcessId() || apps::IsShellWindow(h) || shell::Nossa(h)) return false;
    LONG ex = GetWindowLongW(h, GWL_EXSTYLE);
    bool appWin = (ex & WS_EX_APPWINDOW) != 0;
    if ((ex & WS_EX_TOOLWINDOW) && !appWin) return false;
    if (((ex & WS_EX_NOACTIVATE) && !appWin) || (ex & WS_EX_TOPMOST)) return false;
    if (Encoberta(h)) return false;
    std::wstring cls = Classe(h);
    static const std::set<std::wstring> fora = { L"Progman", L"WorkerW", L"Shell_TrayWnd", L"Shell_SecondaryTrayWnd", L"Windows.UI.Core.CoreWindow",
                                                 L"Windows.UI.Composition.DesktopWindowContentBridge", L"XamlExplorerHostIslandWindow" };
    if (fora.count(cls)) return false;
    wchar_t t[8] = {};
    if (!GetWindowTextW(h, t, 8)) return false;
    RECT fr = Moldura(h);
    if (fr.right - fr.left < 40 || fr.bottom - fr.top < 30) return false;
    if (out) { out->h = h; out->pid = pid; out->app = AppDe(h, cls, pid); GetWindowRect(h, &out->r); out->frente = h == fg; }
    return true;
}

bool DonoNaLista(HWND h, const std::set<HWND>& lista) {
    HWND o = GetWindow(h, GW_OWNER);
    for (int i = 0; o && i < 16; i++) { if (lista.count(o)) return true; o = GetWindow(o, GW_OWNER); }
    return false;
}

std::vector<Jan> Janelas() {
    struct C { HWND fg; std::vector<Jan> v; } c{ GetForegroundWindow(), {} };
    EnumWindows([](HWND h, LPARAM l) -> BOOL {
        auto* c = (C*)l; Jan j;
        if (JanelaDeApp(h, c->fg, &j)) c->v.push_back(j);
        return TRUE;
    }, (LPARAM)&c);
    std::set<HWND> lista; for (auto& j : c.v) lista.insert(j.h);
    std::vector<Jan> out;
    for (auto& j : c.v) if (!DonoNaLista(j.h, lista)) { j.z = (int)out.size(); out.push_back(j); }
    return out;
}

std::vector<HWND> Possuidas(HWND dono) {
    struct C { HWND dono; std::vector<HWND> v; } c{ dono, {} };
    EnumWindows([](HWND h, LPARAM l) -> BOOL {
        auto* c = (C*)l;
        if (h == c->dono || !IsWindowVisible(h)) return TRUE;
        HWND o = GetWindow(h, GW_OWNER);
        for (int i = 0; o && i < 16; i++) { if (o == c->dono) { c->v.push_back(h); break; } o = GetWindow(o, GW_OWNER); }
        return TRUE;
    }, (LPARAM)&c);
    return c.v;
}

HWND DonoRaiz(HWND h) {
    HWND r = GetAncestor(h, GA_ROOT); if (!r) r = h;
    for (int i = 0; i < 16; i++) { HWND o = GetWindow(r, GW_OWNER); if (!o || !IsWindowVisible(o)) break; r = o; }
    return r;
}

bool NaTela(const RECT& r) {
    RECT x; HMONITOR m = MonitorFromRect(&r, MONITOR_DEFAULTTONULL);
    if (!m) return false;
    MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(m, &mi);
    return IntersectRect(&x, &r, &mi.rcMonitor) != FALSE;
}
bool QuaseFora(const RECT& r) {
    LONG area = (r.right - r.left) * (r.bottom - r.top);
    if (area <= 0) return true;
    struct C { RECT r; LONGLONG vista; } c{ r, 0 };
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR m, HDC, LPRECT, LPARAM l) -> BOOL {
        auto* c = (C*)l; MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(m, &mi);
        RECT x; if (IntersectRect(&x, &c->r, &mi.rcMonitor)) c->vista += (LONGLONG)(x.right - x.left) * (x.bottom - x.top);
        return TRUE;
    }, (LPARAM)&c);
    return c.vista * 2 < area;
}
RECT Encaixa(RECT r) {
    MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST), &mi);
    RECT w = mi.rcWork; LONG W = r.right - r.left, H = r.bottom - r.top;
    LONG x = std::clamp(r.left, w.left, std::max(w.left, w.right - W)), y = std::clamp(r.top, w.top, std::max(w.top, w.bottom - H));
    return { x, y, x + W, y + H };
}
RECT NaMesa(RECT casa) {
    if (!NaTela(casa)) {
        MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(MonitorFromPoint({ 0, 0 }, MONITOR_DEFAULTTOPRIMARY), &mi);
        LONG W = casa.right - casa.left, H = casa.bottom - casa.top;
        LONG x = mi.rcWork.left + std::max(0L, (mi.rcWork.right - mi.rcWork.left - W) / 2), y = mi.rcWork.top + std::max(0L, (mi.rcWork.bottom - mi.rcWork.top - H) / 2);
        return { x, y, x + W, y + H };
    }
    return QuaseFora(casa) ? Encaixa(casa) : casa;
}

const UINT MOVER = SWP_NOREDRAW | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
const UINT VOLTAR = MOVER | SWP_FRAMECHANGED;
const LONG FOLGA = 160;

struct Vaga { RECT casa; POINT lugar; HWND dono; DWORD em; };
std::map<HWND, Vaga> g_vagas;
struct Volta { POINT para; DWORD em; int tentativas; };
std::map<HWND, Volta> g_voltando;

std::wstring Diario() {
    wchar_t* p = nullptr; std::wstring d;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_RoamingAppData, 0, nullptr, &p))) { d = p; CoTaskMemFree(p); }
    return d + L"\\Shell\\palco-estacionadas.txt";
}

void Grava() {
    std::wstring f = Diario();
    if (g_vagas.empty()) { DeleteFileW(f.c_str()); return; }
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, (f + L".tmp").c_str(), L"w") || !fp) return;
    for (auto& [h, v] : g_vagas) fprintf(fp, "%llu %ld %ld %ld %ld\n", (unsigned long long)(ULONG_PTR)h, v.casa.left, v.casa.top, v.lugar.x, v.lugar.y);
    fclose(fp);
    MoveFileExW((f + L".tmp").c_str(), f.c_str(), MOVEFILE_REPLACE_EXISTING);
}

RECT Onde(HWND h) {
    RECT r{};
    if (IsIconic(h)) { WINDOWPLACEMENT wp{ sizeof(wp) }; if (GetWindowPlacement(h, &wp)) return wp.rcNormalPosition; }
    GetWindowRect(h, &r);
    return r;
}

void Por(HWND h, POINT p, UINT flags) {
    if (IsIconic(h)) {
        WINDOWPLACEMENT wp{ sizeof(wp) };
        if (GetWindowPlacement(h, &wp)) { OffsetRect(&wp.rcNormalPosition, p.x - wp.rcNormalPosition.left, p.y - wp.rcNormalPosition.top); SetWindowPlacement(h, &wp); }
        return;
    }
    SetWindowPos(h, nullptr, p.x, p.y, 0, 0, flags);
}

POINT VagaPara(const RECT& casa) {
    RECT d{ GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), 0, 0 };
    d.right = d.left + GetSystemMetrics(SM_CXVIRTUALSCREEN); d.bottom = d.top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    LONG W = casa.right - casa.left, H = casa.bottom - casa.top;
    HMONITOR mon = MonitorFromRect(&casa, MONITOR_DEFAULTTONEAREST);
    POINT cand[4] = { { d.right + FOLGA, casa.top }, { d.left - W - FOLGA, casa.top }, { casa.left, d.bottom + FOLGA }, { casa.left, d.top - H - FOLGA } };
    for (auto& p : cand) { RECT r{ p.x, p.y, p.x + W, p.y + H }; if (MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) == mon) return p; }
    return cand[0];
}

bool EstacionaUma(HWND h, HWND dono, RECT casa, POINT lugar) {
    if (!SetWindowPos(h, nullptr, lugar.x, lugar.y, 0, 0, MOVER)) return false;
    g_vagas[h] = { casa, lugar, dono, Agora() };
    return true;
}

bool Estaciona(HWND h) {
    if (g_vagas.count(h) || !IsWindow(h) || IsIconic(h)) return false;
    RECT r; GetWindowRect(h, &r);
    if (IsRectEmpty(&r) || !NaTela(r)) return false;
    RECT casa = NaMesa(r);
    POINT lugar = VagaPara(casa);
    if (!EstacionaUma(h, nullptr, casa, lugar)) return false;
    LONG dx = lugar.x - r.left, dy = lugar.y - r.top, sx = casa.left - r.left, sy = casa.top - r.top;
    for (HWND o : Possuidas(h)) {
        if (g_vagas.count(o)) continue;
        RECT orr; GetWindowRect(o, &orr);
        if (IsRectEmpty(&orr) || !NaTela(orr)) continue;
        RECT em = orr; OffsetRect(&em, dx, dy);
        RECT oc = orr; OffsetRect(&oc, sx, sy);
        if (NaTela(em)) { oc = NaMesa(orr); EstacionaUma(o, h, oc, VagaPara(oc)); }
        else EstacionaUma(o, h, oc, { em.left, em.top });
    }
    Grava();
    return true;
}

void Manda(HWND h, POINT p) { Por(h, p, VOLTAR); g_voltando[h] = { p, Agora(), 0 }; }

POINT Alcancavel(RECT r) { if (!NaTela(r)) r = Encaixa(r); return { r.left, r.top }; }

bool Desestaciona(HWND h) {
    auto it = g_vagas.find(h);
    if (it == g_vagas.end()) return false;
    Vaga raiz = it->second;
    RECT casa = NaMesa(raiz.casa);
    LONG sx = casa.left - raiz.casa.left, sy = casa.top - raiz.casa.top;
    for (auto i = g_vagas.begin(); i != g_vagas.end();) {
        if (i->first == h || i->second.dono == h) {
            RECT c = i->second.casa; OffsetRect(&c, sx, sy);
            HWND w = i->first; i = g_vagas.erase(i);
            Manda(w, Alcancavel(c));
        } else ++i;
    }
    LONG dx = casa.left - raiz.lugar.x, dy = casa.top - raiz.lugar.y;
    for (HWND o : Possuidas(h)) { RECT r; GetWindowRect(o, &r); if (QuaseFora(r)) { OffsetRect(&r, dx, dy); Manda(o, Alcancavel(r)); } }
    return true;
}

void Traz(const std::vector<HWND>& hs, HWND frente = nullptr) {
    std::vector<HWND> casa;
    for (HWND h : hs) if (Desestaciona(h)) casa.push_back(h);
    if (casa.empty()) return;
    Grava();
    if (frente) casa.insert(casa.begin(), frente);
    for (auto it = casa.rbegin(); it != casa.rend(); ++it) {
        UINT f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW;
        if (IsHungAppWindow(*it) || !SetWindowPos(*it, HWND_TOP, 0, 0, 0, 0, f)) SetWindowPos(*it, HWND_TOP, 0, 0, 0, 0, f | SWP_ASYNCWINDOWPOS);
    }
}

bool Chegou(HWND h, POINT p) { RECT r = Onde(h); return (r.left == p.x && r.top == p.y) || !QuaseFora(r); }

void Persegue() {
    DWORD agora = Agora();
    for (auto it = g_voltando.begin(); it != g_voltando.end();) {
        HWND h = it->first; Volta& v = it->second;
        if (!IsWindow(h) || g_vagas.count(h) || Chegou(h, v.para)) { it = g_voltando.erase(it); continue; }
        if (agora - v.em < 300) { ++it; continue; }
        if (v.tentativas < 3) { Log(L"organizador: janela %p não chegou em casa; de novo", h); Por(h, v.para, VOLTAR); v.em = agora; v.tentativas++; ++it; continue; }
        RECT r = Encaixa(Onde(h)); Por(h, { r.left, r.top }, VOLTAR);
        Log(L"organizador: janela %p não voltou para casa; encaixada na tela", h);
        it = g_voltando.erase(it);
    }
}

std::vector<HWND> Fugidas() {
    std::vector<HWND> fug; bool mudou = false;
    for (auto it = g_vagas.begin(); it != g_vagas.end();) {
        HWND h = it->first; Vaga& v = it->second;
        if (!IsWindow(h)) { it = g_vagas.erase(it); mudou = true; continue; }
        if (Agora() - v.em < 1000) { ++it; continue; }
        RECT r; GetWindowRect(h, &r);
        if ((r.left == v.lugar.x && r.top == v.lugar.y) || IsIconic(h)) { ++it; continue; }
        if (QuaseFora(r)) { v.lugar = { r.left, r.top }; mudou = true; ++it; continue; }
        Log(L"organizador: janela %p voltou sozinha para a tela", h);
        bool raiz = !v.dono;
        it = g_vagas.erase(it); mudou = true;
        if (raiz && NaTela(r)) fug.push_back(h);
    }
    if (mudou) Grava();
    return fug;
}

void TrazTodas() {
    for (auto& [h, v] : g_vagas) if (IsWindow(h)) { RECT c = NaMesa(v.casa); Manda(h, { c.left, c.top }); RedrawWindow(h, nullptr, nullptr, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN); }
    g_vagas.clear();
    Grava();
    DWORD t0 = Agora(); bool reenviou = false;
    while (!g_voltando.empty() && Agora() - t0 < 1000) {
        for (auto it = g_voltando.begin(); it != g_voltando.end();) { if (!IsWindow(it->first) || Chegou(it->first, it->second.para)) it = g_voltando.erase(it); else ++it; }
        if (!reenviou && Agora() - t0 > 500) { reenviou = true; for (auto& [h, v] : g_voltando) Por(h, v.para, VOLTAR); }
        Sleep(20);
    }
    for (auto& [h, v] : g_voltando) { RECT r = Encaixa(Onde(h)); Por(h, { r.left, r.top }, VOLTAR); }
    g_voltando.clear();
}

using Grupo = std::vector<std::wstring>;
std::vector<std::wstring> g_palco;
std::vector<Grupo> g_grupos;
std::wstring g_acima;
std::vector<std::wstring> g_recentes;
DWORD g_trocouEm;

bool NoPalco(const std::wstring& a) { return std::find(g_palco.begin(), g_palco.end(), a) != g_palco.end(); }
bool Contem(const Grupo& g, const std::wstring& a) { return std::find(g.begin(), g.end(), a) != g.end(); }
int GrupoDe(const std::wstring& a) { for (int i = 0; i < (int)g_grupos.size(); i++) if (Contem(g_grupos[i], a)) return i; return -1; }
bool Assentando() { return Agora() - g_trocouEm < ASSENTAR_MS; }
int VeioDe() { if (g_acima.empty()) return 0; return GrupoDe(g_acima) + 1; }

template <class F> void Tira(F sai) {
    for (auto& g : g_grupos) g.erase(std::remove_if(g.begin(), g.end(), sai), g.end());
    g_grupos.erase(std::remove_if(g_grupos.begin(), g_grupos.end(), [](const Grupo& g) { return g.empty(); }), g_grupos.end());
}

Grupo GrupoCompleto(const std::wstring& a) {
    if (NoPalco(a)) return g_palco;
    int i = GrupoDe(a);
    return i >= 0 ? g_grupos[i] : Grupo{ a };
}

void FaixaCom(const std::vector<std::wstring>& presentes) {
    auto ausente = [&](const std::wstring& a) { return std::find(presentes.begin(), presentes.end(), a) == presentes.end(); };
    Tira(ausente);
    g_recentes.erase(std::remove_if(g_recentes.begin(), g_recentes.end(), ausente), g_recentes.end());
    std::vector<Grupo> novos;
    for (auto& a : presentes) {
        if (GrupoDe(a) >= 0 || NoPalco(a)) continue;
        if (std::none_of(novos.begin(), novos.end(), [&](const Grupo& g) { return g[0] == a; })) novos.push_back({ a });
    }
    g_grupos.insert(g_grupos.begin(), novos.begin(), novos.end());
}

void Troca(const std::vector<std::wstring>& prox) {
    auto vem = [&](const std::wstring& a) { return std::find(prox.begin(), prox.end(), a) != prox.end(); };
    std::vector<std::wstring> saindo;
    for (auto& a : g_palco) if (!vem(a)) saindo.push_back(a);
    int vaga = -1;
    for (int i = 0; i < (int)g_grupos.size() && vaga < 0; i++) if (std::any_of(g_grupos[i].begin(), g_grupos[i].end(), vem)) vaga = i;
    std::wstring acima = g_acima;
    if (std::none_of(g_palco.begin(), g_palco.end(), vem)) { acima.clear(); if (vaga > 0) acima = g_grupos[vaga - 1][0]; }
    if (!saindo.empty()) {
        if (vaga < 0) vaga = VeioDe();
        g_grupos.insert(g_grupos.begin() + std::min(vaga, (int)g_grupos.size()), saindo);
        for (auto& a : saindo) g_recentes.erase(std::remove(g_recentes.begin(), g_recentes.end(), a), g_recentes.end());
        g_recentes.insert(g_recentes.begin(), saindo.begin(), saindo.end());
    }
    Tira(vem);
    g_palco = prox;
    g_acima = acima;
    g_trocouEm = Agora();
}

void Sai(const std::wstring& a) {
    if (!NoPalco(a)) return;
    g_palco.erase(std::remove(g_palco.begin(), g_palco.end(), a), g_palco.end());
    Tira([&](const std::wstring& x) { return x == a; });
    g_grupos.insert(g_grupos.begin(), Grupo{ a });
    g_recentes.erase(std::remove(g_recentes.begin(), g_recentes.end(), a), g_recentes.end());
}

Grupo Anterior() {
    for (auto& a : g_recentes) { if (NoPalco(a)) continue; int i = GrupoDe(a); if (i >= 0) return g_grupos[i]; }
    return {};
}

std::vector<Jan> g_jan;
std::map<HWND, DWORD> g_vista;
HWND g_fg, g_fgPendente; int g_fgTentativas;
struct { HWND h; DWORD em; bool on; } g_fechou{};
bool g_ocupado;

HMONITOR Principal() { return MonitorFromPoint({ 0, 0 }, MONITOR_DEFAULTTOPRIMARY); }

bool NoPrincipal(const Jan& j) {
    auto it = g_vagas.find(j.h);
    RECT r = it != g_vagas.end() ? it->second.casa : j.r;
    return MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) == Principal();
}

void Lista() {
    g_jan.clear();
    for (auto& j : Janelas()) if (NoPrincipal(j)) g_jan.push_back(j);
    DWORD agora = Agora();
    std::set<HWND> vivas;
    for (auto& j : g_jan) { vivas.insert(j.h); g_vista.emplace(j.h, agora); }
    for (auto it = g_vista.begin(); it != g_vista.end();) it = vivas.count(it->first) ? std::next(it) : g_vista.erase(it);
}

const Jan* AchaJan(HWND h) { for (auto& j : g_jan) if (j.h == h) return &j; return nullptr; }
bool Estacionada(HWND h) { return g_vagas.count(h) != 0; }

std::vector<std::wstring> AppsPresentes() {
    std::vector<std::wstring> v;
    for (auto& j : g_jan) if (std::find(v.begin(), v.end(), j.app) == v.end()) v.push_back(j.app);
    return v;
}

void Pinta();

void TrocaPalco(std::vector<std::wstring> prox, HWND foco, bool ativar) {
    if (g_ocupado) return;
    g_ocupado = true;
    Lista();
    auto vem = [&](const std::wstring& a) { return std::find(prox.begin(), prox.end(), a) != prox.end(); };
    std::vector<HWND> saem, entram;
    for (auto& j : g_jan) {
        if (vem(j.app)) { if (Estacionada(j.h)) entram.push_back(j.h); }
        else if (!Estacionada(j.h)) saem.push_back(j.h);
    }
    if (ativar && !foco) for (auto& j : g_jan) if (vem(j.app)) { foco = j.h; break; }
    if (foco) { auto it = std::find(entram.begin(), entram.end(), foco); if (it != entram.end()) std::rotate(entram.begin(), it, it + 1); }
    Traz(entram);
    for (HWND h : saem) if (h != foco) Estaciona(h);
    Troca(prox);
    if (ativar && foco) { shell::LiberaFrente(); SetForegroundWindow(foco); }
    std::wstring nomes; for (auto& a : prox) { App* ap = nullptr; for (auto& j : g_jan) if (j.app == a) { ap = apps::OfWindow(j.h); break; } nomes += (nomes.empty() ? L"" : L", ") + (ap ? ap->name : a); }
    Log(L"organizador: no palco %ls (%zu saem, %zu entram, %zu estacionadas)", nomes.c_str(), saem.size(), entram.size(), g_vagas.size());
    g_ocupado = false;
    Pinta();
}

void Atualiza() {
    if (!g_on || g_ocupado) return;
    Persegue();
    Lista();
    for (HWND h : Fugidas()) {
        const Jan* j = AchaJan(h);
        if (j && h != GetForegroundWindow() && !NoPalco(j->app)) Estaciona(h);
    }
    DWORD agora = Agora();
    std::set<std::wstring> visiveis;
    for (auto& j : g_jan) if (!Estacionada(j.h)) visiveis.insert(j.app);
    if (!Assentando()) {
        std::vector<std::wstring> foram;
        for (auto& a : g_palco) if (!visiveis.count(a)) foram.push_back(a);
        for (auto& a : foram) Sai(a);
        if (!foram.empty() && g_palco.empty()) {
            HWND fg = DonoRaiz(GetForegroundWindow());
            const Jan* jf = AchaJan(fg);
            if (!jf || Estacionada(jf->h)) {
                Grupo ant = Anterior();
                if (!ant.empty()) { FaixaCom(AppsPresentes()); TrocaPalco(ant, nullptr, true); return; }
            }
        }
    }
    if (!Assentando()) {
        HWND fg = DonoRaiz(GetForegroundWindow());
        for (auto& j : g_jan)
            if (!NoPalco(j.app) && !Estacionada(j.h) && j.h != fg && agora - g_vista[j.h] > NOVA_MS) Estaciona(j.h);
    }
    FaixaCom(AppsPresentes());
    Pinta();
}

void AssentaFrente() {
    HWND h = g_fgPendente;
    if (HWND fg = GetForegroundWindow(); h && fg && fg != h) h = g_fgPendente = fg;
    if (!h || g_ocupado || !g_on) return;
    HWND raiz = DonoRaiz(h);
    Lista();
    const Jan* j = AchaJan(raiz);
    if (!j) {
        if (++g_fgTentativas < 6 && IsWindow(h)) SetTimer(g_strip, T_FRENTE, 70, nullptr);
        else g_fgPendente = nullptr;
        return;
    }
    g_fgPendente = nullptr;
    if (NoPalco(j->app)) {
        g_fechou.on = false;
        if (Estacionada(j->h)) { Traz({ j->h }); Pinta(); }
        return;
    }
    if (g_fechou.on && Agora() - g_fechou.em < FECHOU_MS) {
        for (auto& o : g_jan)
            if (o.h != g_fechou.h && !Estacionada(o.h) && NoPalco(o.app)) { g_fechou.on = false; shell::LiberaFrente(); SetForegroundWindow(o.h); return; }
    }
    g_fechou.on = false;
    TrocaPalco(GrupoCompleto(j->app), j->h, false);
}

void CALLBACK NaFrente(HWINEVENTHOOK, DWORD, HWND h, LONG obj, LONG, DWORD, DWORD) {
    if (!g_on || !g_strip || obj != OBJID_WINDOW || !h) return;
    if (mesa::IsDeskWindow(h) || apps::IsShellWindow(h)) return;
    g_fgPendente = h; g_fgTentativas = 0;
    SetTimer(g_strip, T_FRENTE, 70, nullptr);
}

void CALLBACK NoObjeto(HWINEVENTHOOK, DWORD ev, HWND h, LONG obj, LONG, DWORD, DWORD) {
    if (!g_on || !g_strip || obj != OBJID_WINDOW || !h) return;
    if (ev == EVENT_OBJECT_DESTROY || ev == EVENT_OBJECT_HIDE) {
        if (const Jan* j = AchaJan(h)) if (!Estacionada(h) && NoPalco(j->app)) g_fechou = { h, Agora(), true };
    } else if (GetAncestor(h, GA_ROOT) != h) return;
    SetTimer(g_strip, T_LOGO, 120, nullptr);
}

std::map<HWND, HTHUMBNAIL> g_thumbs;
struct Tile { int grupo; HWND win; std::vector<App*> apps; D2D1_RECT_F thumb, icon; };
std::vector<Tile> g_tiles;
int g_hover = -1;
bool g_raised = false;
std::map<std::wstring, ID2D1Bitmap*> g_icons;

float Sc() { return ui::Scale(g_strip); }

RECT AreaPrincipal() { MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(Principal(), &mi); return mi.rcWork; }

void ClearThumbs() { for (auto& [h, t] : g_thumbs) DwmUnregisterThumbnail(t); g_thumbs.clear(); }

void PlaceStrip() {
    RECT wa = AreaPrincipal();
    int w = (int)std::lround(STRIP_W * Sc());
    HWND desk = nullptr;
    for (HWND x = GetWindow(GetDesktopWindow(), GW_CHILD); x; x = GetWindow(x, GW_HWNDNEXT)) if (mesa::IsDeskWindow(x)) desk = x;
    HWND after = desk ? GetWindow(desk, GW_HWNDPREV) : HWND_BOTTOM;
    if (after == g_strip) after = nullptr;
    RECT cur{}; GetWindowRect(g_strip, &cur);
    bool mesmoRet = cur.left == wa.left && cur.top == wa.top && cur.right - cur.left == w && cur.bottom - cur.top == wa.bottom - wa.top;
    bool ordemOk = after ? GetWindow(g_strip, GW_HWNDPREV) == after : true;
    if (mesmoRet && ordemOk && IsWindowVisible(g_strip)) return;
    SetWindowPos(g_strip, after ? after : HWND_BOTTOM, wa.left, wa.top, w, wa.bottom - wa.top, SWP_NOACTIVATE | SWP_SHOWWINDOW | (after ? 0 : SWP_NOZORDER));
}

void Pinta() {
    if (!g_strip || !g_on) return;
    float sc = Sc();
    RECT wr; GetWindowRect(g_strip, &wr);
    int wpx = wr.right - wr.left, hpx = wr.bottom - wr.top;
    g_tiles.clear();
    for (int gi = 0; gi < (int)g_grupos.size() && (int)g_tiles.size() < MAX_TILES; gi++) {
        Tile t{ gi, nullptr, {} };
        for (auto& a : g_grupos[gi])
            for (auto& j : g_jan) if (j.app == a) {
                if (!t.win) t.win = j.h;
                if (App* ap = apps::OfWindow(j.h)) if (std::find(t.apps.begin(), t.apps.end(), ap) == t.apps.end()) t.apps.push_back(ap);
                break;
            }
        if (t.win) g_tiles.push_back(t);
    }
    float H = hpx / sc, total = g_tiles.size() * THUMB_H + (g_tiles.empty() ? 0 : (g_tiles.size() - 1) * GAP);
    float y = std::max(16.f, (H - total) / 2);
    for (auto& t : g_tiles) {
        t.thumb = D2D1::RectF(LEFT + 22, y, LEFT + 22 + THUMB_W, y + THUMB_H);
        t.icon = D2D1::RectF(LEFT, y + THUMB_H - ICON + 8, LEFT + ICON, y + THUMB_H + 8);
        y += THUMB_H + GAP;
    }
    std::map<HWND, HTHUMBNAIL> keep;
    for (int i = 0; i < (int)g_tiles.size(); i++) {
        auto& t = g_tiles[i];
        HTHUMBNAIL th = nullptr;
        auto f = g_thumbs.find(t.win);
        if (f != g_thumbs.end()) { th = f->second; g_thumbs.erase(f); }
        else if (FAILED(DwmRegisterThumbnail(g_strip, t.win, &th))) th = nullptr;
        if (!th) continue;
        SIZE src{}; DwmQueryThumbnailSourceSize(th, &src);
        float bw = t.thumb.right - t.thumb.left, bh = t.thumb.bottom - t.thumb.top;
        float k = src.cx > 0 && src.cy > 0 ? std::min(bw / src.cx, bh / src.cy) : 1;
        float w = src.cx > 0 ? src.cx * k : bw, h = src.cy > 0 ? src.cy * k : bh;
        float cx = t.thumb.left + bw / 2, cy = t.thumb.top + bh / 2;
        float grow = i == g_hover ? 1.06f : 1.f;
        w *= grow; h *= grow;
        DWM_THUMBNAIL_PROPERTIES tp{};
        tp.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY;
        tp.rcDestination = { (LONG)std::lround((cx - w / 2) * sc), (LONG)std::lround((cy - h / 2) * sc), (LONG)std::lround((cx + w / 2) * sc), (LONG)std::lround((cy + h / 2) * sc) };
        tp.fVisible = TRUE; tp.opacity = 255; tp.fSourceClientAreaOnly = FALSE;
        DwmUpdateThumbnailProperties(th, &tp);
        keep[t.win] = th;
    }
    ClearThumbs();
    g_thumbs = keep;
    ID2D1DeviceContext* dc = ui::GpuBegin(g_s, wpx, hpx, sc);
    if (!dc) return;
    for (auto& t : g_tiles) {
        float dx = 0;
        for (App* a : t.apps) {
            ID2D1Bitmap*& b = g_icons[a->id];
            if (!b) { apps::EnsureIcon(*a, (int)std::lround(ICON * 2 * sc)); b = ui::Bitmap(dc, a->iw, a->ih, a->icon); }
            if (b) dc->DrawBitmap(b, D2D1::RectF(t.icon.left + dx, t.icon.top, t.icon.right + dx, t.icon.bottom), 1, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
            dx += ICON * 0.7f;
        }
    }
    ui::GpuEnd(g_s);
    if (!g_raised) PlaceStrip();
}

int HitTile(LPARAM l) {
    float sc = Sc(), x = (short)LOWORD(l) / sc, y = (short)HIWORD(l) / sc;
    for (int i = 0; i < (int)g_tiles.size(); i++) {
        auto& t = g_tiles[i];
        if ((x >= t.thumb.left && x < t.thumb.right && y >= t.thumb.top && y < t.thumb.bottom) ||
            (x >= t.icon.left && x < t.icon.right + ICON && y >= t.icon.top && y < t.icon.bottom)) return i;
    }
    return -1;
}

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_TIMER:
        if (w == T_FRENTE) { KillTimer(h, T_FRENTE); AssentaFrente(); }
        else if (w == T_LOGO) { KillTimer(h, T_LOGO); if (!g_raised) Atualiza(); }
        else if (w == T_REFRESH) { if (!g_raised) Atualiza(); else Persegue(); }
        else if (w == T_BORDA) {
            POINT c; GetCursorPos(&c);
            RECT wa = AreaPrincipal(), sr; GetWindowRect(h, &sr);
            bool edge = c.x <= wa.left + 1 && c.y >= wa.top && c.y < wa.bottom && GetAsyncKeyState(VK_LBUTTON) >= 0;
            if (!g_raised && edge && !g_tiles.empty()) { g_raised = true; SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            else if (g_raised && !PtInRect(&sr, c)) { g_raised = false; SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); PlaceStrip(); }
        }
        return 0;
    case WM_NCHITTEST: {
        POINT p{ (short)LOWORD(l), (short)HIWORD(l) }; ScreenToClient(h, &p);
        return HitTile(MAKELPARAM(p.x, p.y)) >= 0 ? HTCLIENT : HTTRANSPARENT;
    }
    case WM_MOUSEACTIVATE: return MA_NOACTIVATE;
    case WM_MOUSEMOVE: {
        int i = HitTile(l);
        if (i != g_hover) { g_hover = i; Pinta(); }
        TRACKMOUSEEVENT t{ sizeof(t), TME_LEAVE, h, 0 }; TrackMouseEvent(&t);
        return 0;
    }
    case WM_MOUSELEAVE: if (g_hover >= 0) { g_hover = -1; Pinta(); } return 0;
    case WM_LBUTTONUP: {
        int i = HitTile(l);
        if (i < 0 || g_tiles[i].grupo >= (int)g_grupos.size()) return 0;
        Grupo g = g_grupos[g_tiles[i].grupo];
        std::vector<std::wstring> prox = g;
        if (w & MK_SHIFT) { prox = g_palco; for (auto& a : g) if (!NoPalco(a)) prox.push_back(a); }
        g_raised = false;
        TrocaPalco(prox, g_tiles[i].win, true);
        return 0;
    }
    case WM_DPICHANGED: case WM_DISPLAYCHANGE: Atualiza(); return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

void TurnOn() {
    if (g_on) return;
    HINSTANCE hi = GetModuleHandleW(nullptr);
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = hi; wc.lpszClassName = L"ShellOrganizador"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassW(&wc);
    g_strip = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, wc.lpszClassName, L"", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, hi, nullptr);
    if (!g_strip) return;
    g_s.hwnd = g_strip;
    apps::ours.push_back(g_strip);
    g_on = true;
    g_palco.clear(); g_grupos.clear(); g_recentes.clear(); g_acima.clear(); g_vista.clear(); g_raised = false;
    Lista();
    if (const Jan* j = AchaJan(DonoRaiz(GetForegroundWindow()))) g_palco = { j->app };
    g_trocouEm = 0;
    for (auto& [h, t] : g_vista) t = 0;
    g_hookFrente = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, nullptr, NaFrente, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    g_hookObj = SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, nullptr, NoObjeto, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    SetTimer(g_strip, T_REFRESH, 1500, nullptr);
    SetTimer(g_strip, T_BORDA, 100, nullptr);
    Log(L"organizador: ligado (motor do stage-manager-for-windows: janelas estacionadas fora da tela)");
    Atualiza();
}

void TurnOff() {
    if (!g_on) return;
    g_on = false;
    if (g_hookFrente) { UnhookWinEvent(g_hookFrente); g_hookFrente = nullptr; }
    if (g_hookObj) { UnhookWinEvent(g_hookObj); g_hookObj = nullptr; }
    ClearThumbs();
    for (auto& [id, b] : g_icons) if (b) b->Release();
    g_icons.clear();
    ui::GpuFree(g_s);
    if (g_strip) { apps::ours.erase(std::remove(apps::ours.begin(), apps::ours.end(), g_strip), apps::ours.end()); DestroyWindow(g_strip); g_strip = nullptr; }
    size_t n = g_vagas.size();
    TrazTodas();
    g_palco.clear(); g_grupos.clear(); g_recentes.clear(); g_tiles.clear(); g_jan.clear();
    Log(L"organizador: desligado (%zu janelas de volta)", n);
}

}

bool palco::On() { return g_on; }
void palco::Sync() { if (shell::Setting(L"organizador", L"0") == L"1") TurnOn(); else TurnOff(); }
void palco::Toggle() { shell::SetSetting(L"organizador", g_on ? L"0" : L"1"); Sync(); }
void palco::Stop() { TurnOff(); }
bool palco::Estacionada(HWND h) { return g_vagas.count(h) != 0; }

void palco::Recupera() {
    std::wstring f = Diario();
    FILE* fp = nullptr;
    if (_wfopen_s(&fp, f.c_str(), L"r") || !fp) return;
    unsigned long long hv; long hx, hy, sx, sy; int n = 0;
    while (fscanf_s(fp, "%llu %ld %ld %ld %ld", &hv, &hx, &hy, &sx, &sy) == 5) {
        HWND h = (HWND)(ULONG_PTR)hv;
        if (!IsWindow(h)) continue;
        RECT r = Onde(h);
        if ((r.left != sx || r.top != sy) && !QuaseFora(r)) continue;
        RECT casa{ hx, hy, hx + (r.right - r.left), hy + (r.bottom - r.top) };
        casa = NaMesa(casa);
        Por(h, { casa.left, casa.top }, VOLTAR);
        RedrawWindow(h, nullptr, nullptr, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
        n++;
    }
    fclose(fp);
    DeleteFileW(f.c_str());
    if (n) Log(L"organizador: %d janelas estacionadas por uma execução anterior voltaram para a tela", n);
}
