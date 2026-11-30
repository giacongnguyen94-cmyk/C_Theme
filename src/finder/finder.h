#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <ole2.h>
#include <d2d1_1.h>
#include <dwrite.h>
#include <string>
#include <vector>
#include <functional>
#include <cstdio>
#include <cmath>
#include <algorithm>
#include "../comum/idioma.h"

void Log(const wchar_t* fmt, ...);
void ExePath(wchar_t* out, DWORD n);
extern bool g_finderNativo;
extern bool g_finderEmbutido;

namespace gfx {
extern IDWriteFactory* dw;
bool Init(HWND hwnd);
void Resize(UINT w, UINT h);
ID2D1DeviceContext* Begin(float dpi);
void End(double* ms = nullptr);
ID2D1Bitmap* CreateBitmapBGRA(UINT w, UINT h, const void* pixels, UINT stride);
IUnknown* Device();
ID2D1Bitmap* BitmapFromTexture(IUnknown* texture);
}

namespace thumbs {
enum Kind { KIND_IMAGE, KIND_DOCUMENT, KIND_FOLDER };
struct Result {
    UINT gen;
    std::wstring key;
    UINT w, h;
    std::vector<BYTE> bgra;
    Kind kind;
};
void Start(HWND notify, UINT msg);
void SetGeneration(UINT gen);
void Request(UINT gen, const std::wstring& path, const std::wstring& key, int px);
void Stop();
}

struct TextField {
    std::wstring text;
    int caret = 0, anchor = 0;
    float scrollX = 0;
    D2D1_RECT_F lastRect{};
    float lastOffset = 0;

    void SetText(const std::wstring& t, bool selectAll);
    void Select(int from, int to) { anchor = from; caret = to; }
    bool OnKey(UINT vk, bool shift, bool ctrl);
    void OnChar(wchar_t c);
    void Draw(ID2D1DeviceContext* dc, IDWriteTextFormat* tf, D2D1_RECT_F rc, ID2D1Brush* textBrush,
              ID2D1Brush* selBrush, ID2D1Brush* caretBrush, bool showCaret, bool center);
    void Click(IDWriteTextFormat* tf, D2D1_POINT_2F pt, bool shift);

private:
    int SelMin() const { return caret < anchor ? caret : anchor; }
    int SelMax() const { return caret > anchor ? caret : anchor; }
    void EraseSelection();
    void Insert(const std::wstring& s);
};

namespace tags {
const int COUNT = 7;
extern const wchar_t* names[COUNT];
extern UINT32 colors[COUNT];
void Tema(bool tahoe, bool dark);
unsigned Read(const std::wstring& path);
bool Write(const std::wstring& path, unsigned mask);
std::vector<std::wstring> Tagged(int tag);
}

namespace shadow {
void Create(HWND main);
void SetActive(bool active);
void Update();
void Destroy();
void SetRadius(float dip);
}

namespace tahoe {
float WindowR();
int FolderColor();
bool Golden();
bool Leopard();
bool On();
bool Reduced();
D2D1_COLOR_F Tint(D2D1_COLOR_F base);
D2D1_COLOR_F Accent(bool dark);
bool Reload();
void Frame(HWND h, bool on);
void Size(HWND h, float wpx, float hpx, bool dark);
bool IsDarkTheme();
void SetPanel(HWND h, D2D1_RECT_F dip, float radiusDip);
float Radius(HWND h);
bool PushWindowClip(ID2D1DeviceContext* dc, D2D1_SIZE_F s, float radius);
ID2D1PathGeometry* Squircle(ID2D1Factory* f, D2D1_RECT_F r, float radius);
void WindowRim(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_SIZE_F s, float radius, bool dark);
void Capsule(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_RECT_F r, float radius, bool dark, float lift = 1);
void Panel(ID2D1DeviceContext* dc, ID2D1SolidColorBrush* br, D2D1_RECT_F r, float radius, bool dark);
ID2D1DeviceContext* SceneBegin(ID2D1DeviceContext* main, int slot, D2D1_SIZE_F dip, float dpi);
void SceneEnd(int slot);
const wchar_t* SceneError();
void SceneDraw(ID2D1DeviceContext* dc, int slot, D2D1_RECT_F area, float band, D2D1_COLOR_F fade = D2D1::ColorF(0, 0, 0, 0));
}

IDropTarget* CreateDropTarget(HWND hwnd);
HRESULT PasteInto(HWND hwnd, const std::wstring& folder);

struct DropSpot {
    enum Kind { NONE, FOLDER, SIDEBAR_INSERT, TAG } kind = NONE;
    std::wstring path;
    int index = -1;
    int item = -1;
    int row = -1;
    int seg = -1;
};
DropSpot DropSpotAt(POINT clientPx);
void SetDropFeedback(const DropSpot& spot);
void DropCustom(const DropSpot& spot, const std::vector<std::wstring>& paths);
void SpringLoad(const std::wstring& path);

namespace search {
int Index(const std::wstring& q, const std::wstring& folder, int max, const std::function<bool(const std::wstring&)>& onPath);
int Walk(const std::wstring& q, const std::wstring& folder, int max, const std::function<bool(const std::wstring&)>& onPath);
int Spotlight(const std::wstring& q, const std::wstring& folder, int max, const std::function<bool(const std::wstring&)>& onPath);
int Smart(int kind, int max, const std::function<bool(const std::wstring&)>& onPath);
}

namespace padrao {
bool Enabled();
bool Enable(FILE* log);
bool Disable(FILE* log);
}

namespace media {
void Init(HWND hwnd, UINT msg);
bool Open(const std::wstring& path);
void Close();
void OnEvent(DWORD ev);
const std::wstring& Path();
bool Active();
bool Ready();
bool Failed();
bool HasVideo();
UINT VideoW();
UINT VideoH();
bool Paused();
bool Ended();
double Duration();
double Time();
void Seek(double t);
bool Muted();
void SetMuted(bool m);
void TogglePlay();
bool UpdateFrame();
ID2D1Bitmap* Frame();
}

namespace info {
void Show(const std::wstring& path, HWND anchor, const std::wstring& family, bool dark, bool admin = false, int px = -2147483647 - 1, int py = 0);
}
