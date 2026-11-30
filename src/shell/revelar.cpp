#include "shell.h"
#include <UIAutomation.h>
#include <dwmapi.h>
#include <dcomp.h>
#include <shobjidl.h>
#include <algorithm>
#include <cmath>
#include <thread>

namespace {

const UINT WM_RV_CLICK = WM_APP + 80, WM_RV_FRAME = WM_APP + 81;
const int PEEK = 40;

struct Moved {
    HWND h;
    RECT from{}, to{};
    bool minimized = false;
    bool failed = false;
    bool atEdge = false;
    RECT src{};
};

HWND g_wnd;
HHOOK g_hook;
DWORD g_hookThread;
POINT g_down{};
bool g_downOnDesk;
bool g_revealed;
DWORD g_animAt;
std::vector<Moved> g_moved;
IUIAutomation* g_uia;
DWORD g_restoredAt;

bool IsDesktopWindow(HWND h) {
    HWND root = GetAncestor(h, GA_ROOT);
    wchar_t cls[32] = {}; GetClassNameW(root, cls, 32);
    return mesa::IsDeskClass(cls);
}

const UINT WM_RV_DOWN = WM_APP + 82, WM_RV_UP = WM_APP + 83;
DWORD g_worker;

LRESULT CALLBACK MouseHook(int code, WPARAM w, LPARAM l) {
    if (code == HC_ACTION && g_worker && (w == WM_LBUTTONDOWN || w == WM_LBUTTONUP)) {
        auto* m = (MSLLHOOKSTRUCT*)l;
        PostThreadMessageW(g_worker, w == WM_LBUTTONDOWN ? WM_RV_DOWN : WM_RV_UP, (m->flags & LLMHF_INJECTED) ? 1 : 0, MAKELPARAM(m->pt.x, m->pt.y));
    }
    return CallNextHookEx(g_hook, code, w, l);
}

void Worker() {
    MSG msg;
    PeekMessageW(&msg, nullptr, 0, 0, PM_NOREMOVE);
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        POINT pt{ (short)LOWORD(msg.lParam), (short)HIWORD(msg.lParam) };
        if (msg.message == WM_RV_DOWN || msg.message == WM_RV_UP) ilha::BotaoMouse(msg.message == WM_RV_DOWN, pt);
        if (msg.message == WM_RV_DOWN) {
            if (notificacoes::IsOpen()) {
                HWND at = WindowFromPoint(pt); wchar_t c[64] = {}; if (at) GetClassNameW(GetAncestor(at, GA_ROOT), c, 64);
                Log(L"clique com a Central aberta: %ld,%ld sobre %ls%ls", pt.x, pt.y, c, msg.wParam ? L" (simulado)" : L"");
            }
            g_down = pt;
            g_downOnDesk = IsDesktopWindow(WindowFromPoint(pt));
            if (g_downOnDesk && spotlight::IsOpen()) spotlight::ClickedDesktop();
        } else if (msg.message == WM_RV_UP && g_downOnDesk) {
            g_downOnDesk = false;
            if (std::abs(pt.x - g_down.x) <= 4 && std::abs(pt.y - g_down.y) <= 4)
                PostMessageW(g_wnd, WM_RV_CLICK, 0, msg.lParam);
        }
    }
}

bool EmptySpot(POINT pt) {
    {
        wchar_t c[32] = {}; GetClassNameW(GetAncestor(WindowFromPoint(pt), GA_ROOT), c, 32);
        if (!wcscmp(c, L"SequoiaMesa")) return !mesa::IconAt(pt);
    }
    if (!g_uia) return true;
    IUIAutomationElement* e = nullptr;
    if (FAILED(g_uia->ElementFromPoint(pt, &e)) || !e) return true;
    bool empty = true;
    IUIAutomationTreeWalker* tw = nullptr;
    g_uia->get_ControlViewWalker(&tw);
    IUIAutomationElement* cur = e; cur->AddRef();
    for (int depth = 0; cur && depth < 3; depth++) {
        CONTROLTYPEID t = 0; cur->get_CurrentControlType(&t);
        if (t == UIA_ListItemControlTypeId) { empty = false; break; }
        if (t == UIA_ListControlTypeId || t == UIA_PaneControlTypeId) break;
        IUIAutomationElement* parent = nullptr;
        if (tw) tw->GetParentElement(cur, &parent);
        cur->Release();
        cur = parent;
    }
    if (cur) cur->Release();
    if (tw) tw->Release();
    e->Release();
    return empty;
}

bool Wanted(HWND h, IVirtualDesktopManager* vdm) {
    if (!IsWindowVisible(h) || IsIconic(h) || apps::IsShellWindow(h)) return false;
    LONG ex = GetWindowLongW(h, GWL_EXSTYLE);
    if ((ex & WS_EX_TOOLWINDOW) && !(ex & WS_EX_APPWINDOW)) return false;
    if (ex & WS_EX_TOPMOST) return false;
    if (GetWindow(h, GW_OWNER) && !(ex & WS_EX_APPWINDOW)) return false;
    DWORD cloaked = 0; DwmGetWindowAttribute(h, DWMWA_CLOAKED, &cloaked, sizeof(cloaked));
    if (cloaked || GetWindowTextLengthW(h) == 0) return false;
    if (IsDesktopWindow(h)) return false;
    wchar_t cls[64]; GetClassNameW(h, cls, 64);
    if (!wcscmp(cls, L"Shell_TrayWnd") || !wcscmp(cls, L"Shell_SecondaryTrayWnd")) return false;
    BOOL on = TRUE;
    if (vdm && SUCCEEDED(vdm->IsWindowOnCurrentVirtualDesktop(h, &on)) && !on) return false;
    return true;
}

float Lerp(float a, float b, float k) { return a + (b - a) * k; }

enum Phase { P_IDLE, P_OUT, P_BACK, P_SETTLE_OUT, P_SETTLE_BACK };
Phase g_phase = P_IDLE;
double g_t0;
float g_dur = 0.45f;
const float RESPONSE = 0.42f, DAMPING = 0.95f;
HWND g_ov;
RECT g_ovRect{};
std::vector<HTHUMBNAIL> g_deskThumbs;
std::vector<HTHUMBNAIL> g_winThumbs;
float g_fromK = 0;

RECT At(const Moved& m, float k) {
    RECT r = m.from;
    int dx = (int)std::lround(Lerp(0, (float)(m.to.left - m.from.left), k));
    OffsetRect(&r, dx, 0);
    return r;
}

IDCompositionTarget* g_ct;
IDCompositionVisual* g_croot;
bool g_comp;
struct Photo { IDCompositionVisual* v = nullptr; IDCompositionSurface* s = nullptr; };
std::vector<Photo> g_deskP, g_winP;

void FreePhotos() {
    for (auto* list : { &g_deskP, &g_winP })
        for (auto& p : *list) { if (p.v) p.v->Release(); if (p.s) p.s->Release(); }
    g_deskP.clear(); g_winP.clear();
    if (g_croot) { g_croot->RemoveAllVisuals(); ui::Comp()->Commit(); }
}

bool CompInit() {
    if (g_ct) return true;
    IDCompositionDevice* cd = ui::Comp();
    if (!cd || FAILED(cd->CreateTargetForHwnd(g_ov, TRUE, &g_ct)) || FAILED(cd->CreateVisual(&g_croot))) { Log(L"revelar: sem compositor"); return false; }
    g_croot->SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR);
    g_ct->SetRoot(g_croot);
    return true;
}

float PhotoX(const Moved& m, float k) { return Lerp((float)m.from.left, (float)m.to.left, k) + m.src.left - g_ovRect.left; }

bool CompShow(const std::vector<HWND>& desk, float k) {
    FreePhotos();
    IDCompositionDevice* cd = ui::Comp();
    std::vector<HWND> hs; std::vector<RECT> srcs;
    for (HWND h : desk) { RECT wr; GetWindowRect(h, &wr); hs.push_back(h); srcs.push_back({ 0, 0, wr.right - wr.left, wr.bottom - wr.top }); }
    for (auto& m : g_moved) { hs.push_back(m.h); srcs.push_back(m.src); }
    double t0 = anim::Now();
    auto got = foto::Windows(hs, srcs);
    for (size_t i = 0; i < got.size(); i++)
        if (!got[i].surf) {
            for (auto& g : got) if (g.surf) g.surf->Release();
            Log(L"revelar: sem foto de uma janela; quadro a quadro");
            return false;
        }
    IDCompositionVisual* prev = nullptr;
    auto add = [&](IDCompositionSurface* surf, float x, float y) {
        Photo p; p.s = surf;
        cd->CreateVisual(&p.v);
        p.v->SetContent(surf);
        p.v->SetOffsetX(x); p.v->SetOffsetY(y);
        g_croot->AddVisual(p.v, TRUE, prev);
        prev = p.v;
        return p;
    };
    for (size_t i = 0; i < desk.size(); i++) {
        RECT wr; GetWindowRect(desk[i], &wr);
        g_deskP.push_back(add(got[i].surf, (float)(wr.left - g_ovRect.left), (float)(wr.top - g_ovRect.top)));
    }
    g_winP.assign(g_moved.size(), Photo{});
    for (int i = (int)g_moved.size() - 1; i >= 0; i--) {
        const Moved& m = g_moved[i];
        g_winP[i] = add(got[desk.size() + i].surf, PhotoX(m, k), (float)(m.from.top + m.src.top - g_ovRect.top));
    }
    cd->Commit();
    Log(L"revelar: %zu fotos em %.1f ms", hs.size(), anim::Now() - t0);
    return true;
}

void CompSlide(float k0, float k1) {
    const int K = 24;
    for (size_t i = 0; i < g_moved.size() && i < g_winP.size(); i++) {
        if (!g_winP[i].v) continue;
        std::vector<float> x(K);
        for (int k = 0; k < K; k++) {
            float s = k == K - 1 ? 1.f : std::min(1.f, anim::Spring(g_dur * k / (K - 1), RESPONSE, DAMPING));
            x[k] = PhotoX(g_moved[i], Lerp(k0, k1, s));
        }
        if (auto* a = ui::CompCurve(x, g_dur)) { g_winP[i].v->SetOffsetX(a); a->Release(); }
    }
    ui::Comp()->Commit();
}

void ClearThumbs() {
    for (auto t : g_deskThumbs) DwmUnregisterThumbnail(t);
    for (auto t : g_winThumbs) if (t) DwmUnregisterThumbnail(t);
    g_deskThumbs.clear(); g_winThumbs.clear();
}

void PlaceThumbs(float k) {
    if (g_comp) return;
    for (size_t i = 0; i < g_moved.size() && i < g_winThumbs.size(); i++) {
        if (!g_winThumbs[i]) continue;
        const Moved& m = g_moved[i];
        RECT r = At(m, k);
        RECT d{ r.left + m.src.left, r.top + m.src.top, r.left + m.src.right, r.top + m.src.bottom };
        DWM_THUMBNAIL_PROPERTIES p{};
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY;
        p.rcSource = m.src;
        p.rcDestination = { d.left - g_ovRect.left, d.top - g_ovRect.top, d.right - g_ovRect.left, d.bottom - g_ovRect.top };
        p.fVisible = TRUE; p.opacity = 255; p.fSourceClientAreaOnly = FALSE;
        DwmUpdateThumbnailProperties(g_winThumbs[i], &p);
    }
}

void ShowOverlay(float k) {
    auto alheias = shell::AlheiasNoTopo();
    struct Fim { std::vector<HWND>& a; ~Fim() { shell::DevolveAlheias(a); } } fim{ alheias };
    ClearThumbs();
    FreePhotos();
    SetWindowPos(g_ov, HWND_TOPMOST, g_ovRect.left, g_ovRect.top, g_ovRect.right - g_ovRect.left, g_ovRect.bottom - g_ovRect.top, SWP_NOACTIVATE);
    std::vector<HWND> desk;
    for (HWND h = GetTopWindow(nullptr); h; h = GetWindow(h, GW_HWNDNEXT)) {
        wchar_t cls[32] = {}; GetClassNameW(h, cls, 32);
        if (mesa::IsDeskClass(cls) && IsWindowVisible(h)) desk.push_back(h);
    }
    std::reverse(desk.begin(), desk.end());
    g_comp = shell::Setting(L"revelar_motor", L"composicao") == L"composicao" && CompInit() && CompShow(desk, k);
    if (g_comp) {
        ShowWindow(g_ov, SW_SHOWNOACTIVATE);
        dock::Raise();
        if (HWND mb = menubar::Hwnd()) SetWindowPos(mb, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        DwmFlush();
        return;
    }
    for (auto it = desk.begin(); it != desk.end(); ++it) {
        HTHUMBNAIL th = nullptr;
        if (FAILED(DwmRegisterThumbnail(g_ov, *it, &th))) continue;
        RECT wr; GetWindowRect(*it, &wr);
        DWM_THUMBNAIL_PROPERTIES p{};
        p.dwFlags = DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY;
        p.rcDestination = { wr.left - g_ovRect.left, wr.top - g_ovRect.top, wr.right - g_ovRect.left, wr.bottom - g_ovRect.top };
        p.fVisible = TRUE; p.opacity = 255;
        DwmUpdateThumbnailProperties(th, &p);
        g_deskThumbs.push_back(th);
    }
    g_winThumbs.assign(g_moved.size(), nullptr);
    for (int i = (int)g_moved.size() - 1; i >= 0; i--) {
        HTHUMBNAIL th = nullptr;
        if (SUCCEEDED(DwmRegisterThumbnail(g_ov, g_moved[i].h, &th))) g_winThumbs[i] = th;
    }
    PlaceThumbs(k);
    ShowWindow(g_ov, SW_SHOWNOACTIVATE);
    dock::Raise();
    if (HWND mb = menubar::Hwnd()) SetWindowPos(mb, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    DwmFlush();
}

void HideOverlay() {
    ShowWindow(g_ov, SW_HIDE);
    ClearThumbs();
    FreePhotos();
}

void MoveReal(float k) {
    for (auto& m : g_moved) {
        if (!IsWindow(m.h)) continue;
        RECT r = At(m, k);
        if (IsIconic(m.h)) {
            WINDOWPLACEMENT wp{ sizeof(wp) };
            if (m.atEdge && k < 0.5f && GetWindowPlacement(m.h, &wp)) {
                m.atEdge = false;
                OffsetRect(&wp.rcNormalPosition, r.left - m.to.left, 0);
                wp.flags = 0; wp.showCmd = SW_SHOWMINNOACTIVE;
                SetWindowPlacement(m.h, &wp);
            }
            continue;
        }
        bool ok = SetWindowPos(m.h, nullptr, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS) != FALSE;
        if (ok) m.atEdge = k > 0.5f;
        if (!ok && !m.failed) {
            m.failed = true;
            wchar_t t[80] = {}; GetWindowTextW(m.h, t, 80);
            Log(L"revelar: o Windows não deixou mover \"%ls\" (%lu)", t, GetLastError());
        }
    }
}

float Progress() {
    float t = (float)((anim::Now() - g_t0) / 1000.0);
    return std::min(1.f, anim::Spring(t, RESPONSE, DAMPING));
}

void Step() {
    float t = (float)((anim::Now() - g_t0) / 1000.0);
    if (g_phase == P_OUT || g_phase == P_BACK) {
        float s = Progress();
        float k = g_phase == P_OUT ? Lerp(g_fromK, 1, s) : Lerp(g_fromK, 0, s);
        PlaceThumbs(k);
        if (t >= g_dur) {
            if (g_phase == P_OUT) MoveReal(1);
            g_phase = g_phase == P_OUT ? P_SETTLE_OUT : P_SETTLE_BACK;
            g_t0 = anim::Now();
        }
        return;
    }
    if ((g_phase == P_SETTLE_OUT || g_phase == P_SETTLE_BACK) && anim::Now() - g_t0 > 70) {
        bool back = g_phase == P_SETTLE_BACK;
        HideOverlay();
        g_phase = P_IDLE;
        ui::FrameClock(g_wnd, WM_RV_FRAME, false);
        if (back) {
            g_revealed = false;
            if (!g_moved.empty() && IsWindow(g_moved.front().h)) {
                shell::LiberaFrente(); SetForegroundWindow(g_moved.front().h);
            }
            g_moved.clear();
        }
        g_restoredAt = GetTickCount();
    }
}

void Reveal() {
    MONITORINFO mi{ sizeof(mi) };
    POINT c; GetCursorPos(&c);
    HMONITOR mon = MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY);
    GetMonitorInfoW(mon, &mi);
    g_ovRect = mi.rcMonitor;
    UINT dpi = GetDpiForWindow(menubar::Hwnd() ? menubar::Hwnd() : GetDesktopWindow());
    int peek = MulDiv(PEEK, dpi ? dpi : 96, 96);
    IVirtualDesktopManager* vdm = nullptr;
    if (!mesa::Standalone())
        CoCreateInstance(CLSID_VirtualDesktopManager, nullptr, CLSCTX_ALL, IID_PPV_ARGS(&vdm));
    g_moved.clear();
    int mid = (mi.rcWork.left + mi.rcWork.right) / 2;
    std::vector<HWND> all;
    for (HWND h = GetTopWindow(nullptr); h; h = GetWindow(h, GW_HWNDNEXT))
        if (Wanted(h, vdm) && MonitorFromWindow(h, MONITOR_DEFAULTTONULL) == mon) all.push_back(h);
    if (vdm) vdm->Release();
    for (HWND h : all) {
        Moved m; m.h = h;
        GetWindowRect(h, &m.from);
        RECT vis = m.from; DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &vis, sizeof(vis));
        if (IsZoomed(h)) { RECT x; IntersectRect(&x, &vis, &mi.rcMonitor); vis = x; }
        m.src = { vis.left - m.from.left, vis.top - m.from.top, vis.right - m.from.left, vis.bottom - m.from.top };
        int left = vis.left - m.from.left, w = vis.right - vis.left;
        int cx = (vis.left + vis.right) / 2;
        int nx = cx < mid ? mi.rcWork.left - w + peek : mi.rcWork.right - peek;
        m.to = m.from;
        OffsetRect(&m.to, nx - left - m.from.left, 0);
        g_moved.push_back(m);
    }
    if (g_moved.empty()) return;
    g_revealed = true;
    g_fromK = 0;
    ShowOverlay(0);
    g_phase = P_OUT;
    g_t0 = anim::Now();
    if (g_comp) CompSlide(0, 1);
    g_animAt = GetTickCount();
    ui::FrameClock(g_wnd, WM_RV_FRAME, true);
    SetTimer(g_wnd, 9, 500, nullptr);
    Log(L"revelar: %zu janelas para as bordas", g_moved.size());
}

void Restore() {
    if (!g_revealed || g_phase == P_BACK || g_phase == P_SETTLE_BACK) return;
    float k = 1;
    if (g_phase == P_OUT) k = Lerp(g_fromK, 1, Progress());
    else if (g_phase == P_IDLE || g_phase == P_SETTLE_OUT) {
        if (g_phase == P_IDLE) ShowOverlay(1);
        k = 1;
    }
    MoveReal(0);
    g_fromK = k;
    g_phase = P_BACK;
    g_t0 = anim::Now();
    if (g_comp) CompSlide(k, 0);
    g_animAt = GetTickCount();
    ui::FrameClock(g_wnd, WM_RV_FRAME, true);
    SetTimer(g_wnd, 9, 500, nullptr);
}

LRESULT CALLBACK OverlayProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
    return DefWindowProcW(h, m, w, l);
}

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_RV_CLICK: {
        POINT pt{ (short)LOWORD(l), (short)HIWORD(l) };
        if (missioncontrol::IsOpen()) return 0;
        if (RECT r; dock::Vidro(&r)) {
            UINT d = GetDpiForWindow(dock::Fundo() ? dock::Fundo() : GetDesktopWindow());
            InflateRect(&r, MulDiv(12, d ? d : 96, 96), MulDiv(12, d ? d : 96, 96));
            if (PtInRect(&r, pt)) return 0;
        }
        if (!g_revealed) {
            std::wstring modo = shell::Setting(L"clique_mostra_mesa", L"palco");
            MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY), &mi);
            UINT dpi = GetDpiForWindow(menubar::Hwnd() ? menubar::Hwnd() : GetDesktopWindow());
            int faixa = MulDiv(100, dpi ? dpi : 96, 96);
            int lado = dock::Posicao();
            bool besideDock = lado == 1 ? pt.x < mi.rcMonitor.left + faixa : lado == 2 ? pt.x >= mi.rcMonitor.right - faixa
                                                                               : pt.y >= mi.rcMonitor.bottom - faixa;
            if (modo == L"0") return 0;
            if (modo == L"palco" && shell::Setting(L"organizador", L"0") != L"1" && !besideDock) return 0;
        }
        if (!EmptySpot(pt)) return 0;
        if (g_revealed) Restore(); else Reveal();
        return 0;
    }
    case WM_RV_FRAME: Step(); return 0;
    case WM_TIMER:
        if (w == 9) {
            if (g_phase == P_IDLE) { KillTimer(h, 9); return 0; }
            if (GetTickCount() - g_animAt > 2500) {
                Log(L"revelar: animação parada há 2,5 s (fase %d): terminando à força", (int)g_phase);
                if (g_phase == P_OUT) { MoveReal(1); g_phase = P_SETTLE_OUT; }
                else if (g_phase == P_BACK) g_phase = P_SETTLE_BACK;
                g_t0 = anim::Now() - 1000;
                Step();
                if (g_phase != P_IDLE) { HideOverlay(); g_phase = P_IDLE; ui::FrameClock(g_wnd, WM_RV_FRAME, false); }
                KillTimer(h, 9);
            }
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

void HookThread() {
    shell::ThreadDeGancho();
    g_hook =SetWindowsHookExW(WH_MOUSE_LL, MouseHook, GetModuleHandleW(nullptr), 0);
    MSG msg;
    while (GetMessageW(&msg, nullptr, 0, 0)) {}
    if (g_hook) UnhookWindowsHookEx(g_hook);
    g_hook = nullptr;
}

}

void revelar::Start() {
    if (g_wnd) return;
    if (shell::Setting(L"clique_mostra_mesa", L"palco") == L"0") return;
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = shell::inst; wc.lpszClassName = L"ShellRevelar";
    RegisterClassW(&wc);
    g_wnd = CreateWindowExW(WS_EX_TOOLWINDOW, wc.lpszClassName, L"", WS_POPUP, 0, 0, 0, 0, HWND_MESSAGE, nullptr, shell::inst, nullptr);
    WNDCLASSW oc{}; oc.lpfnWndProc = OverlayProc; oc.hInstance = shell::inst; oc.lpszClassName = L"ShellRevelarCamada";
    RegisterClassW(&oc);
    g_ov = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT, oc.lpszClassName, L"", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, shell::inst, nullptr);
    apps::ours.push_back(g_ov);
    g_dur = std::min(0.6f, anim::SpringDuration(RESPONSE, DAMPING));
    CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&g_uia));
    std::thread([] { g_worker = GetCurrentThreadId(); Worker(); }).detach();
    std::thread t([] { g_hookThread = GetCurrentThreadId(); HookThread(); });
    t.detach();
}

void revelar::Pausar(bool p) {
    if (!g_wnd) return;
    if (p) { if (DWORD t = g_hookThread) { g_hookThread = 0; PostThreadMessageW(t, WM_QUIT, 0, 0); } }
    else if (!g_hookThread) std::thread([] { g_hookThread = GetCurrentThreadId(); HookThread(); }).detach();
}

void revelar::Foreground(HWND h) {
    if (!g_revealed || !h || apps::IsShellWindow(h) || IsDesktopWindow(h)) return;
    if (g_phase == P_OUT || g_phase == P_SETTLE_OUT || GetTickCount() - g_animAt < 900) return;
    Restore();
}

bool revelar::Owns(HWND h) {
    if (!g_revealed) return false;
    for (auto& m : g_moved) if (m.h == h && m.minimized) return true;
    return false;
}

void revelar::Stop() {
    if (g_ov) HideOverlay();
    if (g_revealed) {
        for (auto& m : g_moved) {
            if (!IsWindow(m.h)) continue;
            if (m.minimized) ShowWindow(m.h, SW_SHOWMAXIMIZED);
            else SetWindowPos(m.h, nullptr, m.from.left, m.from.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        g_moved.clear();
        g_revealed = false;
    }
    if (g_hookThread) PostThreadMessageW(g_hookThread, WM_QUIT, 0, 0);
    if (g_uia) { g_uia->Release(); g_uia = nullptr; }
}
