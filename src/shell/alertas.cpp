#include "shell.h"
#include "../comum/semaforo.h"
#include <UIAutomation.h>
#include <dwmapi.h>
#include <shlwapi.h>
#include <algorithm>
#include <cmath>
#include "../comum/idioma.h"
#include "../comum/simbolos.h"

namespace {

float AlertWidth();
#define AW AlertWidth()
const float AW0 = 260, APAD = 20, AICON = 64, ABTN = 28, AGAP = 8, RADIUS = 12;
const UINT WM_AL_CHECK = WM_APP + 70, WM_AL_FRAME = WM_APP + 71;
double g_openAt;

HWND g_wnd, g_back;
HWND g_pendente; RECT g_pendentePos;
HWND g_tentando; int g_tentativas;
bool g_glass;
ui::GpuSurface g_s;
HWINEVENTHOOK g_hook;
IUIAutomation* g_uia;

struct State {
    HWND target = nullptr;
    std::function<void()> onYes;
    std::wstring title, info, yes, no;
    float titleH = 0, infoH = 0;
    int hover = -1, press = -1, focus = 1;
    D2D1_RECT_F btn[3]{};
    ID2D1Bitmap* icon = nullptr;
    UINT iw = 0, ih = 0;
    std::vector<BYTE> px;
    std::wstring iconOf;
    int idYes = 0, idNo = 0, idThird = 0;
    std::wstring third;
    bool single = false;
    bool taskDlg = false;
} g;

void SetIcon(const std::wstring& exe) {
    if (!g.px.empty() && g.iconOf == exe) return;
    if (g.icon) { g.icon->Release(); g.icon = nullptr; }
    g.px.clear(); g.iw = g.ih = 0;
    g.iconOf = exe;
    if (exe == L"sym:pc") return;
    if (exe.rfind(L"pack:", 0) == 0) {
        std::wstring png = ui::PackIcon(exe.substr(5));
        if (png.empty() || !ui::LoadPng(png, g.iw, g.ih, g.px)) ui::ShellImage(L"shell:MyComputerFolder", 128, g.iw, g.ih, g.px, true);
    } else if (exe.empty()) {
        std::wstring png = ui::PackIcon(L"trashfull@2x");
        if (png.empty() || !ui::LoadPng(png, g.iw, g.ih, g.px)) ui::ShellImage(L"shell:RecycleBinFolder", 128, g.iw, g.ih, g.px, true);
    } else if (liquid::Leopard()) {
        std::wstring nm = exe.substr(exe.find_last_of(L'\\') + 1);
        if (nm.size() > 4) nm.resize(nm.size() - 4);
        std::wstring png = apps::PackIconByName(nm, exe);
        if (png.empty() || !ui::LoadPng(png, g.iw, g.ih, g.px)) {
            png = ui::PackIcon(L"Alert Note");
            if (png.empty() || !ui::LoadPng(png, g.iw, g.ih, g.px))
                if (ui::ShellImage(exe, 128, g.iw, g.ih, g.px, true)) ui::TrimToSquare(g.iw, g.ih, g.px);
        }
    } else if (ui::ShellImage(exe, 128, g.iw, g.ih, g.px, true)) ui::TrimToSquare(g.iw, g.ih, g.px);
}

std::wstring ExeOf(HWND h) {
    DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
    HANDLE hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!hp) return L"";
    wchar_t path[MAX_PATH] = {}; DWORD n = MAX_PATH;
    QueryFullProcessImageNameW(hp, 0, path, &n);
    CloseHandle(hp);
    return path;
}

float Sc() { return ui::Scale(g_wnd); }

float TextH(const std::wstring& s, float size, DWRITE_FONT_WEIGHT w, float width) {
    if (s.empty()) return 0;
    IDWriteTextFormat* tf = ui::Format(size, w, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    if (tf) tf->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    IDWriteTextLayout* lay = nullptr; float h = 0;
    if (tf && SUCCEEDED(ui::dw->CreateTextLayout(s.c_str(), (UINT32)s.size(), tf, width, 4000, &lay))) { DWRITE_TEXT_METRICS m; lay->GetMetrics(&m); h = m.height; lay->Release(); }
    if (tf) tf->Release();
    return h;
}

void DrawIcone(ID2D1DeviceContext* dc, D2D1_RECT_F r) {
    if (g.iconOf == L"sym:pc") {
        bool dark = ui::Dark();
        D2D1_GRADIENT_STOP st[2] = { { 0, dark ? D2D1::ColorF(0.86f, 0.86f, 0.88f, 1) : D2D1::ColorF(0.62f, 0.62f, 0.65f, 1) },
                                     { 1, dark ? D2D1::ColorF(0.58f, 0.58f, 0.61f, 1) : D2D1::ColorF(0.36f, 0.36f, 0.39f, 1) } };
        ID2D1GradientStopCollection* gs = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
        if (SUCCEEDED(dc->CreateGradientStopCollection(st, 2, &gs)) &&
            SUCCEEDED(dc->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ 0, r.top }, { 0, r.bottom }), gs, &lb)))
            simbolo::Draw(dc, L"desktopcomputer", r, lb);
        if (lb) lb->Release();
        if (gs) gs->Release();
        return;
    }
    if (g.icon) dc->DrawBitmap(g.icon, r, 1, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC);
}

const float T_PAD = 20, T_TOP = 20, T_ICON = 32, T_BM = 16, T_BTN = 28, T_GAP = 6;
bool TahoeAlert() { return liquid::On(); }
int Buttons() { return g.single ? 1 : g.idThird ? 3 : 2; }
const float G_ICON = 64, G_IX = 20, G_IY = 17, G_PAD = 23, G_BTN = 27.5f, G_BM = 16, G_GAP = 8;
bool GoldenAlert() { return liquid::Golden(); }
bool GoldenWide() { return GoldenAlert() && g.idThird; }
bool LeoAlert() { return liquid::Leopard(); }
const float L_W = 420, L_TX = 104, L_TOP = 15;
float AlertWidth() { return LeoAlert() ? L_W : GoldenWide() ? 404.f : AW0; }
float AlertR() { return LeoAlert() ? 6.f : GoldenWide() ? 16.f : TahoeAlert() ? 26.f : RADIUS; }
float PanelH() {
    if (LeoAlert()) return std::max(L_TOP + 64.f, L_TOP + 2 + g.titleH + (g.infoH > 0 ? 8 + g.infoH : 0)) + 18 + 20 + 18;
    if (GoldenWide()) return std::max(120.f, 34 + g.titleH + (g.infoH > 0 ? 2 + g.infoH : 0) + 14 + 19.5f + 13);
    if (GoldenAlert()) { int n = Buttons(); int rows = n == 3 ? 3 : 1; return G_IY + G_ICON + 19 + g.titleH + (g.infoH > 0 ? 10 + g.infoH : 0) + 17 + rows * G_BTN + (rows - 1) * G_GAP + G_BM; }
    if (TahoeAlert()) { int n = Buttons(); return T_TOP + T_ICON + 12 + g.titleH + (g.infoH > 0 ? 6 + g.infoH : 0) + 18 + n * T_BTN + (n - 1) * T_GAP + T_BM; }
 return APAD + AICON + 12 + g.titleH + (g.infoH > 0 ? 6 + g.infoH : 0) + 16 + ABTN + (g.idThird ? 2 * (ABTN + AGAP) : 0) + APAD; }

HWND g_shadow;
void ShadowShow(int x, int y, int w, int h, float sc, float radius) {
    if (!g_shadow) {
        WNDCLASSW wc{}; wc.lpfnWndProc = DefWindowProcW; wc.hInstance = shell::inst; wc.lpszClassName = L"ShellAlertaSombra";
        RegisterClassW(&wc);
        g_shadow = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST, wc.lpszClassName, L"", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr, shell::inst, nullptr);
        if (g_shadow) apps::ours.push_back(g_shadow);
    }
    if (!g_shadow) return;
    const float sigma = 22 * sc, dy = 12 * sc, amount = ui::Dark() ? 0.55f : 0.30f, r = radius * sc;
    int m = (int)(70 * sc), W = w + 2 * m, H = h + 2 * m + (int)dy;
    BITMAPINFO bi{}; bi.bmiHeader = { sizeof(BITMAPINFOHEADER), W, -H, 1, 32, BI_RGB };
    void* bits = nullptr;
    HDC mem = CreateCompatibleDC(nullptr);
    HBITMAP dib = CreateDIBSection(nullptr, &bi, DIB_RGB_COLORS, &bits, nullptr, 0);
    if (!dib) { DeleteDC(mem); return; }
    HGDIOBJ old = SelectObject(mem, dib);
    auto dist = [&](float px, float py, float cx, float cy) {
        float qx = std::fabs(px - cx) - (w / 2.f - r), qy = std::fabs(py - cy) - (h / 2.f - r);
        float ox = std::max(qx, 0.f), oy = std::max(qy, 0.f);
        return std::sqrt(ox * ox + oy * oy) + std::min(std::max(qx, qy), 0.f) - r;
    };
    auto* px = (UINT32*)bits;
    float cx = m + w / 2.f, cy = m + h / 2.f;
    for (int yy = 0; yy < H; yy++)
        for (int xx = 0; xx < W; xx++) {
            float in = dist(xx + 0.5f, yy + 0.5f, cx, cy);
            if (in < -1.5f) { px[yy * W + xx] = 0; continue; }
            float d = dist(xx + 0.5f, yy + 0.5f, cx, cy + dy);
            float a = d <= 0 ? amount : amount * std::exp(-(d * d) / (2 * sigma * sigma));
            px[yy * W + xx] = (UINT32)(BYTE)std::lround(std::min(a, 1.f) * 255) << 24;
        }
    POINT pos{ x - m, y - m }, zero{ 0, 0 };
    SIZE size{ W, H };
    BLENDFUNCTION bf{ AC_SRC_OVER, 0, 255, AC_SRC_ALPHA };
    UpdateLayeredWindow(g_shadow, nullptr, &pos, &size, mem, &zero, 0, &bf, ULW_ALPHA);
    SetWindowPos(g_shadow, g_back, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SelectObject(mem, old); DeleteObject(dib); DeleteDC(mem);
}

void Paint() {
    float sc = Sc();
    int wpx = (int)std::lround(AW * sc), hpx = (int)std::lround(PanelH() * sc);
    auto* dc = ui::GpuBegin(g_s, wpx, hpx, sc);
    if (!dc) return;
    bool dark = ui::Dark();
    ID2D1SolidColorBrush* br = nullptr;
    dc->CreateSolidColorBrush(D2D1::ColorF(0, 0, 0), &br);
    float H = PanelH();
    const float R = AlertR();
    if (LeoAlert()) {
        if (!g.icon && !g.px.empty()) g.icon = ui::Bitmap(dc, g.iw, g.ih, g.px);
        br->SetColor(D2D1::ColorF(232 / 255.f, 232 / 255.f, 232 / 255.f, 1));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0, 0, AW, H), R, R), br);
        br->SetColor(D2D1::ColorF(0, 0, 0, 0.40f));
        dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.5f, 0.5f, AW - 0.5f, H - 0.5f), R - 0.5f, R - 0.5f), br, 1);
        DrawIcone(dc, D2D1::RectF(24, L_TOP, 24 + 64, L_TOP + 64));
        IDWriteTextFormat* tb = ui::FormatFace(L"Lucida Sans Unicode", 13, DWRITE_FONT_WEIGHT_BOLD);
        IDWriteTextFormat* ti = ui::FormatFace(L"Lucida Sans Unicode", 11, DWRITE_FONT_WEIGHT_NORMAL);
        for (auto* f : { tb, ti }) if (f) { f->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP); f->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR); }
        br->SetColor(D2D1::ColorF(0, 0, 0, 0.9f));
        float y = L_TOP + 2;
        if (tb) dc->DrawTextW(g.title.c_str(), (UINT32)g.title.size(), tb, D2D1::RectF(L_TX, y, AW - 20, y + g.titleH + 4), br);
        y += g.titleH + 8;
        if (ti && g.infoH > 0) dc->DrawTextW(g.info.c_str(), (UINT32)g.info.size(), ti, D2D1::RectF(L_TX, y, AW - 20, y + g.infoH + 4), br);
        IDWriteTextFormat* tbtn = ui::FormatFace(L"Lucida Sans Unicode", 13, DWRITE_FONT_WEIGHT_NORMAL);
        if (tbtn) tbtn->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        auto pill = [&](int i, D2D1_RECT_F r, bool blue) {
            g.btn[i] = r;
            bool down = g.press == i && g.hover == i;
            float rad = (r.bottom - r.top) / 2;
            br->SetColor(D2D1::ColorF(1, 1, 1, 0.6f));
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left, r.top + 1, r.right, r.bottom + 1), rad, rad), br);
            bool b = blue || down;
            D2D1_GRADIENT_STOP st[4] = { { 0, b ? D2D1::ColorF(0.66f, 0.80f, 0.98f, 1) : D2D1::ColorF(1, 1, 1, 1) },
                                         { 0.5f, b ? D2D1::ColorF(0.38f, 0.60f, 0.93f, 1) : D2D1::ColorF(0.95f, 0.95f, 0.95f, 1) },
                                         { 0.5f, b ? D2D1::ColorF(0.24f, 0.47f, 0.87f, 1) : D2D1::ColorF(0.88f, 0.88f, 0.88f, 1) },
                                         { 1, b ? D2D1::ColorF(0.58f, 0.82f, 1.0f, 1) : D2D1::ColorF(0.98f, 0.98f, 0.98f, 1) } };
            ID2D1GradientStopCollection* gs = nullptr; ID2D1LinearGradientBrush* lb = nullptr;
            if (SUCCEEDED(dc->CreateGradientStopCollection(st, 4, &gs)) &&
                SUCCEEDED(dc->CreateLinearGradientBrush(D2D1::LinearGradientBrushProperties({ 0, r.top }, { 0, r.bottom }), gs, &lb)))
                dc->FillRoundedRectangle(D2D1::RoundedRect(r, rad, rad), lb);
            if (lb) lb->Release();
            if (gs) gs->Release();
            br->SetColor(b ? D2D1::ColorF(0.12f, 0.27f, 0.58f, 0.9f) : D2D1::ColorF(0, 0, 0, 0.42f));
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left + 0.5f, r.top + 0.5f, r.right - 0.5f, r.bottom - 0.5f), rad - 0.5f, rad - 0.5f), br, 1);
            const std::wstring& lab = i == 0 ? g.no : i == 1 ? g.yes : g.third;
            br->SetColor(D2D1::ColorF(0, 0, 0, 0.9f));
            if (tbtn) dc->DrawTextW(lab.c_str(), (UINT32)lab.size(), tbtn, r, br);
        };
        auto bw = [&](const std::wstring& t) { return std::max(82.f, (tbtn ? ui::TextWidth(tbtn, t) : 60) + 32); };
        for (int i = 0; i < 3; i++) g.btn[i] = D2D1::RectF(0, 0, 0, 0);
        float by = H - 18 - 20, x = AW - 20;
        float w1 = bw(g.yes);
        pill(1, D2D1::RectF(x - w1, by, x, by + 20), true);
        x -= w1 + 12;
        if (!g.single) { float w0 = bw(g.no); pill(0, D2D1::RectF(x - w0, by, x, by + 20), false); }
        if (g.idThird) { float w2 = bw(g.third); pill(2, D2D1::RectF(L_TX, by, L_TX + w2, by + 20), false); }
        for (auto* f : { tb, ti, tbtn }) if (f) f->Release();
        br->Release();
        ui::GpuEnd(g_s);
        if (g_glass) backdrop::SetPieces(g_back, (float)wpx, (float)hpx, { { D2D1::RectF(0, 0, (float)wpx, (float)hpx), R * sc } },
                                         D2D1::ColorF(232 / 255.f, 232 / 255.f, 232 / 255.f, 1), 0.f);
        anim::Panel mo = anim::PanelIn(anim::Now() - g_openAt);
        ui::GpuMotion(g_s, mo.scale, wpx / 2.f, hpx / 2.f, mo.fade);
        if (g_glass) backdrop::Fade(g_back, mo.fade, mo.scale, wpx / 2.f, hpx / 2.f);
        return;
    }
    if (!backdrop::Liquid() || !backdrop::Real()) {
        if (liquid::On()) liquid::Rim(dc, D2D1::RectF(0, 0, AW, H), R, dark);
        else {
            br->SetColor(dark ? D2D1::ColorF(1, 1, 1, 0.14f) : D2D1::ColorF(0, 0, 0, 0.12f));
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.5f, 0.5f, AW - 0.5f, H - 0.5f), R - 0.5f, R - 0.5f), br, 1);
        }
    }
    if (!g.icon && !g.px.empty()) g.icon = ui::Bitmap(dc, g.iw, g.ih, g.px);
    if (GoldenWide()) {
        D2D1_COLOR_F text = dark ? D2D1::ColorF(1, 1, 1, 0.92f) : D2D1::ColorF(0, 0, 0, 0.88f);
        for (int k = 0; k < 3; k++) {
            D2D1_POINT_2F c{ 16.f + k * 23, 16 };
            br->SetColor(k == 1 ? D2D1::ColorF(0.996f, 0.737f, 0.18f) : (dark ? D2D1::ColorF(1, 1, 1, 0.20f) : D2D1::ColorF(0.86f, 0.86f, 0.86f)));
            dc->FillEllipse(D2D1::Ellipse(c, 7, 7), br);
            semaforo::Gloss(dc, c, 7, br);
        }
        DrawIcone(dc, D2D1::RectF(20, 36, 52, 68));
        IDWriteTextFormat* ti = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
        if (ti) ti->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        br->SetColor(text);
        float y = 34;
        if (ti) dc->DrawTextW(g.title.c_str(), (UINT32)g.title.size(), ti, D2D1::RectF(62, y, AW - 14, y + g.titleH), br);
        y += g.titleH + 2;
        if (ti && g.infoH > 0) dc->DrawTextW(g.info.c_str(), (UINT32)g.info.size(), ti, D2D1::RectF(62, y, AW - 14, y + g.infoH), br);
        IDWriteTextFormat* tbtn = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        if (tbtn) tbtn->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        const std::wstring* labels[3] = { &g.no, &g.yes, &g.third };
        const int order[3] = { 2, 0, 1 };
        float bw = 85.5f, gap = 8.5f, by = H - 13 - 19.5f, x = AW - 12.5f - 3 * bw - 2 * gap;
        for (int k = 0; k < 3; k++, x += bw + gap) {
            int i = order[k];
            D2D1_RECT_F r = D2D1::RectF(x, by, x + bw, by + 19.5f);
            g.btn[i] = r;
            bool down = g.press == i && g.hover == i;
            br->SetColor(dark ? D2D1::ColorF(1, 1, 1, down ? 0.24f : g.hover == i ? 0.18f : 0.13f) : D2D1::ColorF(0, 0, 0, down ? 0.16f : g.hover == i ? 0.12f : 0.085f));
            dc->FillRoundedRectangle(D2D1::RoundedRect(r, 5.5f, 5.5f), br);
            if (g.focus == i) {
                br->SetColor(D2D1::ColorF(0.04f, 0.52f, 1.0f, 0.55f));
                dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left - 1.5f, r.top - 1.5f, r.right + 1.5f, r.bottom + 1.5f), 7, 7), br, 3);
            }
            br->SetColor(text);
            if (tbtn) dc->DrawTextW(labels[i]->c_str(), (UINT32)labels[i]->size(), tbtn, r, br);
        }
        for (auto* f : { ti, tbtn }) if (f) f->Release();
        br->Release();
        ui::GpuEnd(g_s);
        if (g_glass) backdrop::SetPieces(g_back, (float)wpx, (float)hpx, { { D2D1::RectF(0, 0, (float)wpx, (float)hpx), 16 * sc } },
                                         dark ? D2D1::ColorF(0.16f, 0.16f, 0.17f, 0.98f) : D2D1::ColorF(1, 1, 1, 0.98f), 30.f);
        anim::Panel mo = anim::PanelIn(anim::Now() - g_openAt);
        ui::GpuMotion(g_s, mo.scale, wpx / 2.f, hpx / 2.f, mo.fade);
        if (g_glass) backdrop::Fade(g_back, mo.fade, mo.scale, wpx / 2.f, hpx / 2.f);
        return;
    }
    if (GoldenAlert()) {
        D2D1_COLOR_F text = dark ? D2D1::ColorF(1, 1, 1, 0.92f) : D2D1::ColorF(0, 0, 0, 0.88f);
        DrawIcone(dc, D2D1::RectF(G_IX, G_IY, G_IX + G_ICON, G_IY + G_ICON));
        float y = G_IY + G_ICON + 19;
        IDWriteTextFormat* tb = ui::Format(13, DWRITE_FONT_WEIGHT_BOLD, false, DWRITE_TEXT_ALIGNMENT_LEADING);
        IDWriteTextFormat* ti = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_LEADING);
        for (auto* f : { tb, ti }) if (f) f->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        br->SetColor(text);
        if (tb) dc->DrawTextW(g.title.c_str(), (UINT32)g.title.size(), tb, D2D1::RectF(G_PAD, y, AW - G_PAD, y + g.titleH), br);
        y += g.titleH + 10;
        if (ti && g.infoH > 0) dc->DrawTextW(g.info.c_str(), (UINT32)g.info.size(), ti, D2D1::RectF(G_PAD, y, AW - G_PAD, y + g.infoH), br);
        IDWriteTextFormat* tbtn = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        if (tbtn) tbtn->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        const std::wstring* labels[3] = { &g.no, &g.yes, &g.third };
        for (int i = 0; i < 3; i++) g.btn[i] = D2D1::RectF(0, 0, 0, 0);
        float bottom = H - G_BM;
        if (g.idThird) {
            const int order[3] = { 1, 2, 0 };
            for (int k = 0; k < 3; k++) { float y0 = bottom - (3 - k) * G_BTN - (2 - k) * G_GAP; g.btn[order[k]] = D2D1::RectF(G_BM, y0, AW - G_BM, y0 + G_BTN); }
        } else if (g.single) g.btn[1] = D2D1::RectF(G_BM, bottom - G_BTN, AW - G_BM, bottom);
        else {
            float bw = (AW - 2 * G_BM - G_GAP) / 2;
            g.btn[0] = D2D1::RectF(G_BM, bottom - G_BTN, G_BM + bw, bottom);
            g.btn[1] = D2D1::RectF(G_BM + bw + G_GAP, bottom - G_BTN, AW - G_BM, bottom);
        }
        for (int i = 0; i < 3; i++) {
            D2D1_RECT_F r = g.btn[i];
            if (r.right <= r.left) continue;
            bool down = g.press == i && g.hover == i;
            float a = dark ? (down ? 0.22f : g.hover == i ? 0.17f : 0.12f) : (down ? 0.14f : g.hover == i ? 0.10f : 0.07f);
            br->SetColor(dark ? D2D1::ColorF(1, 1, 1, a) : D2D1::ColorF(0, 0, 0, a));
            if (i == 1) br->SetColor(down ? D2D1::ColorF(0.0f, 0.40f, 0.86f, 1) : D2D1::ColorF(0.0f, 122 / 255.f, 1.0f, g.hover == i ? 0.92f : 1));
            dc->FillRoundedRectangle(D2D1::RoundedRect(r, G_BTN / 2, G_BTN / 2), br);
            if (g.focus == i && i != 1) {
                br->SetColor(D2D1::ColorF(0.04f, 0.52f, 1.0f, 0.55f));
                dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left - 1.5f, r.top - 1.5f, r.right + 1.5f, r.bottom + 1.5f), G_BTN / 2 + 1.5f, G_BTN / 2 + 1.5f), br, 3);
            }
            br->SetColor(i == 1 ? D2D1::ColorF(1, 1, 1, 1) : text);
            if (tbtn) dc->DrawTextW(labels[i]->c_str(), (UINT32)labels[i]->size(), tbtn, r, br);
        }
        for (auto* f : { tb, ti, tbtn }) if (f) f->Release();
        br->Release();
        ui::GpuEnd(g_s);
        if (g_glass) backdrop::SetPieces(g_back, (float)wpx, (float)hpx, { { D2D1::RectF(0, 0, (float)wpx, (float)hpx), R * sc } },
                                         dark ? D2D1::ColorF(0.16f, 0.16f, 0.17f, 0.82f) : D2D1::ColorF(0.96f, 0.95f, 0.94f, 0.80f), 30.f);
        anim::Panel mo = anim::PanelIn(anim::Now() - g_openAt);
        ui::GpuMotion(g_s, mo.scale, wpx / 2.f, hpx / 2.f, mo.fade);
        if (g_glass) backdrop::Fade(g_back, mo.fade, mo.scale, wpx / 2.f, hpx / 2.f);
        return;
    }
    if (TahoeAlert()) {
        D2D1_COLOR_F text = dark ? D2D1::ColorF(1, 1, 1, 0.92f) : D2D1::ColorF(0, 0, 0, 0.88f);
        DrawIcone(dc, D2D1::RectF(AW / 2 - T_ICON / 2, T_TOP, AW / 2 + T_ICON / 2, T_TOP + T_ICON));
        float y = T_TOP + T_ICON + 12;
        IDWriteTextFormat* tb = ui::Format(13, DWRITE_FONT_WEIGHT_BOLD, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        IDWriteTextFormat* ti = ui::Format(11, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        for (auto* f : { tb, ti }) if (f) f->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        br->SetColor(text);
        if (tb) dc->DrawTextW(g.title.c_str(), (UINT32)g.title.size(), tb, D2D1::RectF(T_PAD, y, AW - T_PAD, y + g.titleH), br);
        y += g.titleH + 6;
        if (ti && g.infoH > 0) dc->DrawTextW(g.info.c_str(), (UINT32)g.info.size(), ti, D2D1::RectF(T_PAD, y, AW - T_PAD, y + g.infoH), br);
        IDWriteTextFormat* tbtn = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
        if (tbtn) tbtn->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        int n = Buttons();
        float y0 = H - T_BM - n * T_BTN - (n - 1) * T_GAP;
        const int order[3] = { 1, 2, 0 };
        const std::wstring* labels[3] = { &g.no, &g.yes, &g.third };
        for (int i = 0; i < 3; i++) g.btn[i] = D2D1::RectF(0, 0, 0, 0);
        int row = 0;
        for (int k = 0; k < 3; k++) {
            int i = order[k];
            if ((i == 0 && g.single) || (i == 2 && !g.idThird)) continue;
            D2D1_RECT_F r = D2D1::RectF(T_BM, y0 + row * (T_BTN + T_GAP), AW - T_BM, y0 + row * (T_BTN + T_GAP) + T_BTN);
            row++;
            g.btn[i] = r;
            bool down = g.press == i && g.hover == i;
            float a = dark ? (down ? 0.22f : g.hover == i ? 0.17f : 0.13f) : (down ? 0.16f : g.hover == i ? 0.11f : 0.08f);
            br->SetColor(dark ? D2D1::ColorF(1, 1, 1, a) : D2D1::ColorF(0, 0, 0, a));
            if (i == 1) br->SetColor(down ? D2D1::ColorF(0.0f, 0.44f, 0.86f, 1) : D2D1::ColorF(0.0f, 0.525f, 1.0f, g.hover == i ? 0.92f : 1));
            dc->FillRoundedRectangle(D2D1::RoundedRect(r, T_BTN / 2, T_BTN / 2), br);
            if (g.focus == i && i != 1) {
                br->SetColor(D2D1::ColorF(0.04f, 0.52f, 1.0f, 0.55f));
                dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left - 1.5f, r.top - 1.5f, r.right + 1.5f, r.bottom + 1.5f), T_BTN / 2 + 1.5f, T_BTN / 2 + 1.5f), br, 3);
            }
            br->SetColor(i == 1 ? D2D1::ColorF(1, 1, 1, 1) : text);
            if (tbtn) dc->DrawTextW(labels[i]->c_str(), (UINT32)labels[i]->size(), tbtn, r, br);
        }
        for (auto* f : { tb, ti, tbtn }) if (f) f->Release();
        br->Release();
        ui::GpuEnd(g_s);
        if (g_glass) backdrop::SetPieces(g_back, (float)wpx, (float)hpx, { { D2D1::RectF(0, 0, (float)wpx, (float)hpx), R * sc } },
                                         dark ? D2D1::ColorF(0.16f, 0.16f, 0.17f, 0.82f) : D2D1::ColorF(0.96f, 0.96f, 0.97f, 0.86f), 30.f);
        anim::Panel mo = anim::PanelIn(anim::Now() - g_openAt);
        ui::GpuMotion(g_s, mo.scale, wpx / 2.f, hpx / 2.f, mo.fade);
        if (g_glass) backdrop::Fade(g_back, mo.fade, mo.scale, wpx / 2.f, hpx / 2.f);
        return;
    }
    float cx = AW / 2;
    DrawIcone(dc, D2D1::RectF(cx - AICON / 2, APAD, cx + AICON / 2, APAD + AICON));
    D2D1_COLOR_F text = dark ? D2D1::ColorF(1, 1, 1, 0.92f) : D2D1::ColorF(0, 0, 0, 0.86f);
    float y = APAD + AICON + 12;
    IDWriteTextFormat* tb = ui::Format(13, DWRITE_FONT_WEIGHT_BOLD, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    IDWriteTextFormat* ti = ui::Format(11, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    for (auto* f : { tb, ti }) if (f) f->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
    br->SetColor(text);
    if (tb) dc->DrawTextW(g.title.c_str(), (UINT32)g.title.size(), tb, D2D1::RectF(APAD, y, AW - APAD, y + g.titleH), br);
    y += g.titleH + 6;
    if (ti && g.infoH > 0) dc->DrawTextW(g.info.c_str(), (UINT32)g.info.size(), ti, D2D1::RectF(APAD, y, AW - APAD, y + g.infoH), br);
    y = H - APAD - ABTN;
    float bw = (AW - 2 * APAD - AGAP) / 2;
    IDWriteTextFormat* tbtn = ui::Format(13, DWRITE_FONT_WEIGHT_NORMAL, false, DWRITE_TEXT_ALIGNMENT_CENTER);
    if (tbtn) tbtn->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    const float BR = liquid::On() ? ABTN / 2 : 7.f;
    const std::wstring* labels[3] = { &g.no, &g.yes, &g.third };
    for (int i = 0; i < (g.idThird ? 3 : 2); i++) {
        D2D1_RECT_F r = D2D1::RectF(APAD + i * (bw + AGAP), y, APAD + i * (bw + AGAP) + bw, y + ABTN);
        if (g.idThird) {
            int row = i == 1 ? 0 : i == 2 ? 1 : 2;
            float y0 = H - APAD - 3 * ABTN - 2 * AGAP + row * (ABTN + AGAP);
            r = D2D1::RectF(APAD, y0, AW - APAD, y0 + ABTN);
        }
        if (g.single) {
            if (i == 0) { g.btn[0] = D2D1::RectF(0, 0, 0, 0); continue; }
            r = D2D1::RectF(APAD, y, AW - APAD, y + ABTN);
        }
        g.btn[i] = r;
        bool def = i == 1, down = g.press == i && g.hover == i;
        D2D1_COLOR_F fill = def ? D2D1::ColorF(dark ? 0.04f : 0.0f, dark ? 0.52f : 0.48f, 1.0f) : (dark ? D2D1::ColorF(1, 1, 1, 0.20f) : D2D1::ColorF(1, 1, 1, 1));
        if (down) { fill.r *= 0.85f; fill.g *= 0.85f; fill.b *= 0.85f; }
        if (!dark && !def) { br->SetColor(D2D1::ColorF(0, 0, 0, 0.12f)); dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left, r.top + 0.5f, r.right, r.bottom + 0.8f), BR, BR), br); }
        br->SetColor(fill);
        dc->FillRoundedRectangle(D2D1::RoundedRect(r, BR, BR), br);
        if (g.focus == i && !def) {
            br->SetColor(D2D1::ColorF(0.04f, 0.52f, 1.0f, 0.55f));
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(r.left - 1.5f, r.top - 1.5f, r.right + 1.5f, r.bottom + 1.5f), BR + 1.5f, BR + 1.5f), br, 3);
        }
        br->SetColor(def ? D2D1::ColorF(1, 1, 1) : text);
        if (tbtn) dc->DrawTextW(labels[i]->c_str(), (UINT32)labels[i]->size(), tbtn, r, br);
    }
    for (auto* f : { tb, ti, tbtn }) if (f) f->Release();
    br->Release();
    ui::GpuEnd(g_s);
    if (g_glass) backdrop::SetPieces(g_back, (float)wpx, (float)hpx, { { D2D1::RectF(0, 0, (float)wpx, (float)hpx), R * sc } },
                                     dark ? D2D1::ColorF(0.16f, 0.16f, 0.17f, 0.80f) : D2D1::ColorF(0.94f, 0.94f, 0.95f, 0.70f), 30.f);
    anim::Panel mo = anim::PanelIn(anim::Now() - g_openAt);
    ui::GpuMotion(g_s, mo.scale, wpx / 2.f, hpx / 2.f, mo.fade);
    if (g_glass) backdrop::Fade(g_back, mo.fade, mo.scale, wpx / 2.f, hpx / 2.f);
}

void Close() {
    if (g_shadow) ShowWindow(g_shadow, SW_HIDE);
    ShowWindow(g_wnd, SW_HIDE);
    ShowWindow(g_back, SW_HIDE);
    KillTimer(g_wnd, 1);
    g.target = nullptr;
    g.onYes = nullptr;
    g.idYes = g.idNo = g.idThird = 0;
    g.taskDlg = false;
    g.third.clear();
    g.btn[2] = D2D1::RectF(0, 0, 0, 0);
    g.single = false;
}

bool Aberto() { return g.target || g.onYes; }

void Answer(bool yes, bool third = false) {
    HWND t = g.target;
    auto onYes = g.onYes;
    int idYes = g.idYes, idNo = g.idNo, idThird = g.idThird;
    bool taskDlg = g.taskDlg;
    RECT back{}; GetWindowRect(g_wnd, &back);
    Close();
    if (onYes) { if (yes) onYes(); return; }
    if (t && IsWindow(t)) { g_pendente = t; g_pendentePos = back; SetTimer(g_wnd, 3, 1500, nullptr); }
    if (idYes) {
        int id = (third && idThird) ? idThird : (yes || !idNo) ? idYes : idNo;
        if (t && IsWindow(t)) {
            if (taskDlg) {
                PostMessageW(t, WM_USER + 102  , id, 0);
                SetTimer(g_wnd, 3, 800, nullptr);
            } else PostMessageW(t, WM_COMMAND, MAKEWPARAM(id, BN_CLICKED), (LPARAM)GetDlgItem(t, id));
        }
        return;
    }
    if (!t || !IsWindow(t) || !g_uia) return;
    IUIAutomationElement* root = nullptr;
    if (FAILED(g_uia->ElementFromHandle(t, &root)) || !root) return;
    VARIANT v; v.vt = VT_I4; v.lVal = UIA_ButtonControlTypeId;
    IUIAutomationCondition* cond = nullptr;
    g_uia->CreatePropertyCondition(UIA_ControlTypePropertyId, v, &cond);
    IUIAutomationElementArray* arr = nullptr;
    if (cond && SUCCEEDED(root->FindAll(TreeScope_Descendants, cond, &arr)) && arr) {
        int n = 0; arr->get_Length(&n);
        for (int i = 0; i < n; i++) {
            IUIAutomationElement* e = nullptr; arr->GetElement(i, &e);
            if (!e) continue;
            BSTR name = nullptr; e->get_CurrentName(&name);
            std::wstring s = name ? name : L"";
            if (name) SysFreeString(name);
            s.erase(std::remove(s.begin(), s.end(), L'&'), s.end());
            for (auto& c : s) c = towlower(c);
            bool isYes = s == L"yes" || s == L"sim" || s == L"sí" || s == L"si" || s == L"oui" || s == L"ja" || s == L"tak" || s == L"evet" || s == L"да",
                 isNo = s == L"no" || s == L"não" || s == L"nao" || s == L"non" || s == L"nein" || s == L"nie" || s == L"hayır" || s == L"нет";
            if ((yes && isYes) || (!yes && isNo)) {
                IUIAutomationInvokePattern* inv = nullptr;
                if (SUCCEEDED(e->GetCurrentPatternAs(UIA_InvokePatternId, IID_PPV_ARGS(&inv))) && inv) { inv->Invoke(); inv->Release(); }
                e->Release();
                break;
            }
            e->Release();
        }
        arr->Release();
    }
    if (cond) cond->Release();
    root->Release();
}

void Show(int cx, int cy);
void TakeMessage(HWND dlg);

bool HasDirectUI(HWND dlg) {
    bool f = false;
    EnumChildWindows(dlg, [](HWND c, LPARAM l) -> BOOL {
        wchar_t cls[32] = {}; GetClassNameW(c, cls, 32);
        if (!wcscmp(cls, L"DirectUIHWND")) { *(bool*)l = true; return FALSE; }
        return TRUE;
    }, (LPARAM)&f);
    return f;
}

void GuardaLugar(HWND dlg, const RECT& wr) {
    if (wr.left <= -30000) return;
    SetPropW(dlg, L"ShellAlertaX", (HANDLE)(INT_PTR)(wr.left + 40000));
    SetPropW(dlg, L"ShellAlertaY", (HANDLE)(INT_PTR)(wr.top + 40000));
}

void Take(HWND dlg) {
    if (g.target) return;
    std::vector<std::wstring> texts;
    EnumChildWindows(dlg, [](HWND c, LPARAM l) -> BOOL {
        wchar_t cls[16] = {}; GetClassNameW(c, cls, 16);
        if (_wcsicmp(cls, L"Static")) return TRUE;
        wchar_t b[1024] = {};
        SendMessageTimeoutW(c, WM_GETTEXT, 1024, (LPARAM)b, SMTO_ABORTIFHUNG, 200, nullptr);
        std::wstring s = b, line;
        for (wchar_t ch : s + L"\n") {
            if (ch == L'\n' || ch == L'\r') { if (!line.empty()) ((std::vector<std::wstring>*)l)->push_back(line); line.clear(); }
            else line += ch;
        }
        return TRUE;
    }, (LPARAM)&texts);
    IUIAutomationElement* root = nullptr;
    if (g_uia && FAILED(g_uia->ElementFromHandle(dlg, &root))) root = nullptr;
    VARIANT v; v.vt = VT_I4; v.lVal = UIA_TextControlTypeId;
    IUIAutomationCondition* cond = nullptr;
    if (root) g_uia->CreatePropertyCondition(UIA_ControlTypePropertyId, v, &cond);
    IUIAutomationElementArray* arr = nullptr;
    if (root && cond && SUCCEEDED(root->FindAll(TreeScope_Descendants, cond, &arr)) && arr) {
        int n = 0; arr->get_Length(&n);
        for (int i = 0; i < n; i++) {
            IUIAutomationElement* e = nullptr; arr->GetElement(i, &e);
            if (!e) continue;
            BSTR name = nullptr; e->get_CurrentName(&name);
            if (name && *name) texts.push_back(name);
            if (name) SysFreeString(name);
            e->Release();
        }
        arr->Release();
    }
    if (cond) cond->Release();
    if (root) root->Release();
    std::wstring q, file;
    wchar_t cap[128] = {}; GetWindowTextW(dlg, cap, 128);
    bool saveAs = !_wcsicmp(cap, L"Confirm Save As") || !_wcsicmp(cap, L"Confirmar Salvar como");
    bool achou = false;
    std::wstring name;
    for (auto& t : texts) {
        std::wstring l = t;
        for (auto& c : l) c = towlower(c);
        size_t at = l.find(L" already exists");
        if (at == std::wstring::npos) at = l.find(L" já existe");
        if (at == std::wstring::npos || at == 0) continue;
        name = t.substr(0, at); achou = true;
        break;
    }
    if (!achou && saveAs) {
        if (texts.empty() && (g_tentando != dlg || g_tentativas < 3)) {
            if (g_tentando != dlg) { g_tentando = dlg; g_tentativas = 0; }
            g_tentativas++;
            SetTimer(g_wnd, 2, 150, nullptr);
            return;
        }
        std::wstring last = dialogs::LastSaved();
        if (!last.empty()) name = PathFindFileNameW(last.c_str());
        achou = true;
    }
    if (achou) {
        g.title = name.empty() ? Tr(L"Já existe um item com este nome. Deseja substituí-lo?") : L"“" + name + Tr(L"” já existe. Deseja substituí-lo?");
        g.info = Tr(L"Já existe um arquivo com o mesmo nome. Substituí-lo irá sobrescrever o conteúdo atual.");
        g.yes = Tr(L"Substituir");
        g.no = Tr(L"Cancelar");
        g.target = dlg;
        g.onYes = nullptr;
        if (GetDlgItem(dlg, IDYES) && GetDlgItem(dlg, IDNO)) { g.idYes = IDYES; g.idNo = IDNO; }
        else if (HasDirectUI(dlg)) { g.idYes = IDYES; g.idNo = IDNO; g.taskDlg = true; }
        SetIcon(ExeOf(dlg));
        RECT wr; GetWindowRect(dlg, &wr);
        GuardaLugar(dlg, wr);
        SetWindowPos(dlg, nullptr, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        Show((wr.left + wr.right) / 2, (wr.top + wr.bottom) / 2);
        Log(L"alertas: confirmação de substituir no alerta do Mac (%ls%ls)", name.c_str(), g.taskDlg ? L", TaskDialog" : L"");
        return;
    }
    for (size_t i = 0; i < texts.size(); i++) {
        std::wstring l = texts[i];
        for (auto& c : l) c = towlower(c);
        if (q.empty() && (l.find(L"are you sure") != std::wstring::npos || l.find(L"tem certeza") != std::wstring::npos)) {
            q = texts[i];
            if (i + 1 < texts.size() && texts[i + 1].find(L':') == std::wstring::npos) file = texts[i + 1];
        }
    }
    if (q.empty()) {
        Log(L"alertas: confirmação não reconhecida (%zu textos%ls)", texts.size(), texts.empty() ? L"" : (L": " + texts[0].substr(0, 60)).c_str());
        return;
    }
    std::wstring lq = q;
    for (auto& c : lq) c = towlower(c);
    bool permanent = lq.find(L"permanent") != std::wstring::npos;
    bool toBin = lq.find(L"recycle bin") != std::wstring::npos || lq.find(L"lixeira") != std::wstring::npos;
    int count = 0;
    for (size_t i = 0; i < lq.size(); i++) if (iswdigit(lq[i])) { count = _wtoi(lq.c_str() + i); break; }
    std::wstring what = !file.empty() && count == 0 ? L"“" + file + L"”" : count > 1 ? Tr(L"estes ") + std::to_wstring(count) + Tr(L" itens") : Tr(L"este item");
    if (permanent) {
        g.title = Tr(L"Tem certeza de que deseja apagar ") + what + Tr(L" permanentemente?");
        g.info = Tr(L"Você não pode desfazer esta ação.");
        g.yes = Tr(L"Apagar");
    } else if (toBin) {
        g.title = Tr(L"Tem certeza de que deseja mover ") + what + Tr(L" para a Lixeira?");
        g.info = L"";
        g.yes = Tr(L"Mover para a Lixeira");
    } else {
        g.title = q;
        g.info = L"";
        g.yes = Tr(L"Sim");
    }
    g.no = Tr(L"Cancelar");
    g.target = dlg;
    g.onYes = nullptr;
    SetIcon(L"");
    RECT wr; GetWindowRect(dlg, &wr);
    GuardaLugar(dlg, wr);
    SetWindowPos(dlg, nullptr, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    Show((wr.left + wr.right) / 2, (wr.top + wr.bottom) / 2);
    Log(L"alertas: confirmação do Explorer no alerta do Mac (%ls)", g.title.c_str());
}

std::wstring Limpo(HWND c) {
    wchar_t b[1024] = {};
    SendMessageTimeoutW(c, WM_GETTEXT, 1024, (LPARAM)b, SMTO_ABORTIFHUNG, 200, nullptr);
    std::wstring s = b;
    s.erase(std::remove(s.begin(), s.end(), L'&'), s.end());
    return s;
}
std::wstring Rotulo(const std::wstring& s) {
    static const std::pair<const wchar_t*, const wchar_t*> T[] = {
        { L"ok", L"OK" }, { L"yes", L"Sim" }, { L"no", L"Não" }, { L"cancel", L"Cancelar" }, { L"retry", L"Tentar Novamente" },
        { L"try again", L"Tentar Novamente" }, { L"continue", L"Continuar" }, { L"close", L"Fechar" }, { L"ignore", L"Ignorar" }, { L"abort", L"Anular" } };
    std::wstring l = s;
    for (auto& c : l) c = towlower(c);
    for (auto& [en, pt] : T) if (l == en) return Tr(pt);
    return s;
}
void TakeMessage(HWND dlg) {
    if (g.target || !IsWindowVisible(dlg)) return;
    struct F { HWND text = nullptr; HWND btn[4]{}; int ids[4]{}; int n = 0; bool outro = false; } f;
    EnumChildWindows(dlg, [](HWND c, LPARAM l) -> BOOL {
        auto* f = (F*)l;
        wchar_t cls[32] = {}; GetClassNameW(c, cls, 32);
        int id = GetDlgCtrlID(c);
        if (!_wcsicmp(cls, L"Static")) { if (id == 0xFFFF) f->text = c; else if (id != 20) f->outro = true; }
        else if (!_wcsicmp(cls, L"Button") && ((id >= 1 && id <= 7) || id == 10 || id == 11)) { if (f->n < 4) { f->btn[f->n] = c; f->ids[f->n] = id; } f->n++; }
        else f->outro = true;
        return TRUE;
    }, (LPARAM)&f);
    if (!f.text || f.outro || f.n < 1 || f.n > 3) return;
    std::wstring texto;
    { wchar_t b[2048] = {}; SendMessageTimeoutW(f.text, WM_GETTEXT, 2048, (LPARAM)b, SMTO_ABORTIFHUNG, 200, nullptr); texto = b; }
    while (!texto.empty() && iswspace(texto.back())) texto.pop_back();
    if (texto.empty()) return;
    wchar_t cap[256] = {}; GetWindowTextW(dlg, cap, 256);
    size_t br = texto.find(L"\n\n");
    size_t skip = 2;
    if (br == std::wstring::npos) { br = texto.find(L"\r\n\r\n"); skip = 4; }
    if (br == std::wstring::npos && LeoAlert()) {
        br = texto.find(L'\n'); skip = 1;
        if (br != std::wstring::npos && br > 0 && texto[br - 1] == L'\r') { br--; skip = 2; }
    }
    if (br != std::wstring::npos) { g.title = texto.substr(0, br); g.info = texto.substr(br + skip); }
    else if (texto.size() > 140 && cap[0]) { g.title = cap; g.info = texto; }
    else { g.title = texto; g.info = L""; }
    auto afirma = [](int id) { return id == IDOK || id == IDYES || id == IDRETRY || id == 10 || id == 11; };
    int y = -1, n = -1, t = -1;
    for (int i = 0; i < f.n && y < 0; i++) if (afirma(f.ids[i])) y = i;
    if (y < 0) y = 0;
    for (int i = 0; i < f.n; i++) if (i != y && f.ids[i] == IDCANCEL) n = i;
    for (int i = 0; i < f.n && n < 0; i++) if (i != y && (f.ids[i] == IDABORT || f.ids[i] == IDNO)) n = i;
    for (int i = 0; i < f.n && n < 0; i++) if (i != y) n = i;
    for (int i = 0; i < f.n; i++) if (i != y && i != n) t = i;
    g.idYes = f.ids[y];
    g.yes = Rotulo(Limpo(f.btn[y]));
    g.single = f.n == 1;
    g.idNo = n >= 0 ? f.ids[n] : 0;
    g.no = n >= 0 ? Rotulo(Limpo(f.btn[n])) : L"";
    g.idThird = t >= 0 ? f.ids[t] : 0;
    g.third = t >= 0 ? Rotulo(Limpo(f.btn[t])) : L"";
    g.target = dlg;
    g.onYes = nullptr;
    SetIcon(ExeOf(dlg));
    RECT wr; GetWindowRect(dlg, &wr);
    GuardaLugar(dlg, wr);
    if (!SetWindowPos(dlg, nullptr, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)) {
        g.target = nullptr; g.idYes = g.idNo = 0; g.single = false;
        return;
    }
    Show((wr.left + wr.right) / 2, (wr.top + wr.bottom) / 2);
    Log(L"alertas: caixa de mensagem de %ls no alerta do Mac (%d botão(ões)): %ls", cap, f.n, g.title.substr(0, 80).c_str());
}

void Show(int cx, int cy) {
    float inner = LeoAlert() ? L_W - L_TX - 20 : GoldenWide() ? AW - 62 - 14 : GoldenAlert() ? AW - 2 * G_PAD : TahoeAlert() ? AW - 2 * T_PAD : AW - 2 * APAD;
    g.titleH = TextH(g.title, 13, GoldenWide() ? DWRITE_FONT_WEIGHT_NORMAL : DWRITE_FONT_WEIGHT_BOLD, inner);
    g.infoH = TextH(g.info, GoldenAlert() ? 13.f : 11.f, DWRITE_FONT_WEIGHT_NORMAL, inner);
    g.hover = g.press = -1;
    g.focus = 1;
    if (g.px.empty()) SetIcon(g.iconOf);
    float sc = Sc();
    int wpx = (int)std::lround(AW * sc), hpx = (int)std::lround(PanelH() * sc);
    {
        HWND own = g.target ? GetWindow(g.target, GW_OWNER) : nullptr;
        RECT orc{}; if (own) GetWindowRect(GetAncestor(own, GA_ROOT), &orc);
        if ((own && orc.left <= -30000) || !MonitorFromPoint({ cx, cy }, MONITOR_DEFAULTTONULL)) {
            MONITORINFO mi{ sizeof(mi) }; POINT c; GetCursorPos(&c);
            GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY), &mi);
            cx = (mi.rcWork.left + mi.rcWork.right) / 2; cy = mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top) / 3;
        }
    }
    int x = cx - wpx / 2, y = cy - hpx / 2;
    SetWindowPos(g_wnd, HWND_TOPMOST, x, y, wpx, hpx, SWP_NOACTIVATE);
    SetWindowPos(g_back, g_wnd, x, y, wpx, hpx, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    ShadowShow(x, y, wpx, hpx, sc, AlertR());
    g_openAt = anim::Now();
    Paint();
    ShowWindow(g_wnd, SW_SHOW);
    ui::FrameClock(g_wnd, WM_AL_FRAME, true);
    HWND fg = GetForegroundWindow();
    DWORD ft = fg ? GetWindowThreadProcessId(fg, nullptr) : 0, me = GetCurrentThreadId();
    bool att = ft && ft != me && AttachThreadInput(me, ft, TRUE);
    SetForegroundWindow(g_wnd);
    SetFocus(g_wnd);
    if (att) AttachThreadInput(me, ft, FALSE);
    if (g.target) SetTimer(g_wnd, 1, 300, nullptr);
}

}

bool alertas::Confirm(const std::wstring& title, const std::wstring& info, const std::wstring& yes, std::function<void()> onYes, const std::wstring& icon, const std::wstring& no) {
    if (g.target || g.onYes) return false;
    g.title = title; g.info = info; g.yes = yes; g.no = no.empty() ? std::wstring(Tr(L"Cancelar")) : no;
    g.onYes = std::move(onYes);
    SetIcon(icon);
    MONITORINFO mi{ sizeof(mi) };
    POINT c; GetCursorPos(&c);
    GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTOPRIMARY), &mi);
    Show((mi.rcWork.left + mi.rcWork.right) / 2, mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top) / 3);
    g.target = nullptr;
    return true;
}

namespace {

bool IsDeleteDialog(HWND h) {
    wchar_t cls[32] = {}; GetClassNameW(h, cls, 32);
    if (wcscmp(cls, L"#32770")) return false;
    wchar_t t[128] = {}; GetWindowTextW(h, t, 128);
    for (auto s : { L"Delete File", L"Delete Folder", L"Delete Multiple Items", L"Delete Shortcut",
                    L"Excluir Arquivo", L"Excluir Pasta", L"Excluir Vários Itens", L"Excluir Atalho",
                    L"Confirm Save As", L"Confirmar Salvar como", L"Confirmar Salvar Como" })
        if (!_wcsicmp(t, s)) return true;
    return false;
}

void CALLBACK OnShow(HWINEVENTHOOK, DWORD, HWND h, LONG obj, LONG, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || !h || GetAncestor(h, GA_ROOT) != h) return;
    if (IsDeleteDialog(h)) { PostMessageW(g_wnd, WM_AL_CHECK, 0, (LPARAM)h); return; }
    wchar_t cls[16] = {}; GetClassNameW(h, cls, 16);
    if (!wcscmp(cls, L"#32770") && shell::Setting(L"alertas_mac", L"1") != L"0") PostMessageW(g_wnd, WM_AL_CHECK, 1, (LPARAM)h);
}

LRESULT CALLBACK Proc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case WM_AL_CHECK: if (IsWindow((HWND)l)) { if (w == 1) TakeMessage((HWND)l); else Take((HWND)l); } return 0;
    case WM_AL_FRAME:
        if (Aberto()) Paint();
        if (!Aberto() || anim::PanelIn(anim::Now() - g_openAt).done) ui::FrameClock(h, WM_AL_FRAME, false);
        return 0;
    case WM_PAINT: { PAINTSTRUCT ps; BeginPaint(h, &ps); EndPaint(h, &ps); if (Aberto()) Paint(); return 0; }
    case WM_TIMER:
        if (w == 2) { KillTimer(h, 2); if (IsWindow(g_tentando)) Take(g_tentando); return 0; }
        if (w == 3) {
            KillTimer(h, 3);
            if (IsWindow(g_pendente)) {
                Log(L"alertas: a confirmação original não respondeu; voltou para a tela");
                SetWindowPos(g_pendente, HWND_TOP, g_pendentePos.left, g_pendentePos.top, 0, 0, SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
            }
            g_pendente = nullptr;
            return 0;
        }
        if (g.target && !IsWindow(g.target)) Close();
        return 0;
    case WM_KEYDOWN:
        if (w == VK_ESCAPE) Answer(false);
        else if (w == VK_RETURN) Answer(true);
        else if (w == VK_SPACE) { if (g.focus == 2) Answer(false, true); else Answer(g.focus == 1); }
        else if ((w == VK_TAB || w == VK_LEFT || w == VK_RIGHT || w == VK_DOWN || w == VK_UP) && !g.single) {
            if (g.idThird) g.focus = g.focus == 1 ? 2 : g.focus == 2 ? 0 : 1;
            else g.focus = 1 - g.focus;
            Paint();
        }
        return 0;
    case WM_MOUSEMOVE: case WM_LBUTTONDOWN: case WM_LBUTTONUP: {
        float sc = Sc();
        D2D1_POINT_2F p{ (short)LOWORD(l) / sc, (short)HIWORD(l) / sc };
        int hit = -1;
        for (int i = 0; i < 3; i++) if (p.x >= g.btn[i].left && p.x < g.btn[i].right && p.y >= g.btn[i].top && p.y < g.btn[i].bottom) hit = i;
        if (m == WM_LBUTTONDOWN) {
            if (hit < 0) { ReleaseCapture(); SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION, 0); return 0; }
            g.press = hit; SetCapture(h);
        } else if (m == WM_LBUTTONUP) {
            int was = g.press; g.press = -1; ReleaseCapture();
            if (was >= 0 && was == hit) { if (hit == 2) Answer(false, true); else Answer(hit == 1); return 0; }
        }
        if (hit != g.hover || m != WM_MOUSEMOVE) { g.hover = hit; Paint(); }
        return 0;
    }
    case WM_MOVE:
        if (IsWindowVisible(g_back)) {
            RECT r; GetWindowRect(h, &r); SetWindowPos(g_back, h, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            if (g_shadow && IsWindowVisible(g_shadow)) { int m = (int)(70 * Sc()); SetWindowPos(g_shadow, g_back, r.left - m, r.top - m, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
        }
        return 0;
    }
    return DefWindowProcW(h, m, w, l);
}

LRESULT CALLBACK BackProc(HWND h, UINT m, WPARAM w, LPARAM l) {
    if (m == WM_MOUSEACTIVATE) return MA_NOACTIVATE;
    return DefWindowProcW(h, m, w, l);
}

}

bool alertas::Create(HINSTANCE hi) {
    WNDCLASSW wc{}; wc.lpfnWndProc = Proc; wc.hInstance = hi; wc.lpszClassName = L"ShellAlerta"; wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    RegisterClassW(&wc);
    WNDCLASSW bc{}; bc.lpfnWndProc = BackProc; bc.hInstance = hi; bc.lpszClassName = L"ShellAlertaFundo";
    RegisterClassW(&bc);
    g_wnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, wc.lpszClassName, L"Alerta", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, hi, nullptr);
    g_back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, bc.lpszClassName, L"", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, hi, nullptr);
    if (!g_wnd || !g_back) return false;
    EnumWindows([](HWND h, LPARAM) -> BOOL {
        HANDLE x = GetPropW(h, L"ShellAlertaX"), y = GetPropW(h, L"ShellAlertaY");
        RECT r;
        if (x && y && IsWindowVisible(h) && !IsIconic(h) && GetWindowRect(h, &r) && r.left <= -30000) {
            SetWindowPos(h, HWND_TOP, (int)(INT_PTR)x - 40000, (int)(INT_PTR)y - 40000, 0, 0, SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
            Log(L"alertas: caixa deixada fora da tela por um Shell anterior voltou");
        }
        return TRUE;
    }, 0);
    g_glass = backdrop::Attach(g_back);
    if (!g_glass) {
        DestroyWindow(g_back);
        g_back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, bc.lpszClassName, L"", WS_POPUP, 0, 0, 10, 10, nullptr, nullptr, hi, nullptr);
        DWORD corner = 2; DwmSetWindowAttribute(g_back, 33, &corner, sizeof(corner));
        ui::Acrylic(g_back, ui::Dark() ? 0xE0201E1Eu : 0xE0F6F6F6u);
    } else { DWORD corner = 1; DwmSetWindowAttribute(g_back, 33, &corner, sizeof(corner)); }
    COLORREF none = 0xFFFFFFFE;
    DwmSetWindowAttribute(g_back, 34, &none, sizeof(none));
    apps::ours.push_back(g_wnd);
    apps::ours.push_back(g_back);
    g_s.hwnd = g_wnd;
    CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&g_uia));
    if (IUIAutomation2* u2 = nullptr; g_uia && SUCCEEDED(g_uia->QueryInterface(IID_PPV_ARGS(&u2)))) {
        u2->put_ConnectionTimeout(500);
        u2->put_TransactionTimeout(1000);
        u2->Release();
    }
    g_hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, nullptr, OnShow, 0, 0, WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    return true;
}

void alertas::Stop() {
    if (g_hook) { UnhookWinEvent(g_hook); g_hook = nullptr; }
    if (g.target && IsWindow(g.target)) {
        RECT r; GetWindowRect(g_wnd, &r);
        SetWindowPos(g.target, HWND_TOP, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_ASYNCWINDOWPOS);
    }
    if (g_uia) { g_uia->Release(); g_uia = nullptr; }
}
