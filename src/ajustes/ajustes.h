#pragma once
#include "../finder/finder.h"
#include <functional>
#include <map>
#include <memory>

namespace aj {

enum class Kind { Value, Toggle, Popup, Slider, Link, Button, Custom };

struct Ctx;

struct Row {
    Kind kind = Kind::Value;
    std::wstring label, detail;
    wchar_t icon = 0;
    UINT32 iconColor = 0;
    bool enabled = true;
    std::function<std::wstring()> value;
    std::function<bool()> get; std::function<void(bool)> set;
    std::vector<std::wstring> options;
    std::function<int()> getIdx; std::function<void(int)> setIdx;
    float min = 0, max = 1;
    std::function<float()> getF; std::function<void(float)> setF;
    std::wstring minGlyph, maxGlyph;
    bool hasDef = false; float def = 0;
    std::function<void()> click;
    std::wstring button;
    float height = 0;
    bool noLine = false;
    bool gg = false;
    std::function<D2D1_COLOR_F(int)> dot;
    std::function<void(Ctx&, D2D1_RECT_F)> draw;
    std::function<void(D2D1_POINT_2F, D2D1_RECT_F)> clickAt;
};

struct Group {
    std::wstring title, subtitle;
    std::vector<Row> rows;
    bool box = true;
};

struct Page {
    std::wstring title;
    std::vector<Group> groups;
};

using Builder = std::function<Page()>;

struct Ctx {
    ID2D1DeviceContext* dc;
    ID2D1SolidColorBrush* br;
    bool dark;
    D2D1_COLOR_F text, text2, text3, accent, line, group, control;
    IDWriteTextFormat *body, *note, *bold, *title, *glyph, *glyphSmall, *center, *noteCenter;
    IDWriteTextFormat* noteBoldCenter = nullptr;
};

void Push(const std::wstring& title, Builder b);
void Rebuild();
void Redraw();
HWND Window();
void NaInterface(std::function<void()> f);
bool Dark();
D2D1_COLOR_F Accent();
void OpenUri(const std::wstring& uri);

void Text(Ctx& c, const std::wstring& s, D2D1_RECT_F r, IDWriteTextFormat* tf, D2D1_COLOR_F col);
void Tile(Ctx& c, D2D1_RECT_F r, wchar_t glyph, UINT32 color, const std::wstring& symbol = L"");
ID2D1Bitmap* BitmapFromFile(const std::wstring& path, UINT maxPx);
int Menu(D2D1_RECT_F anchor, const std::vector<std::wstring>& opts, int cur);
void PopupBadge(Ctx& c, float cx, float cy);
void ButtonFace(Ctx& c, D2D1_RECT_F b, const std::wstring& label);

std::wstring Setting(const wchar_t* key, const wchar_t* def);
void SetSetting(const wchar_t* key, const std::wstring& v);

}

struct SideItem {
    std::wstring name;
    wchar_t glyph;
    UINT32 color;
    aj::Builder build;
    int group;
    std::wstring keywords;
    std::wstring id;
};
std::vector<SideItem>& SidebarItems();
int SidebarIndexFor(const std::wstring& idOrUri);
void OpenUpdatePage();
std::wstring SymbolFor(const std::wstring& label);

namespace sys {
float Volume();
void SetVolume(float v);
bool Muted();
void SetMuted(bool m);
float InputVolume();
void SetInputVolume(float v);
struct AudioDev { std::wstring id, name; bool isDefault; };
std::vector<AudioDev> AudioDevices(bool output);
bool SetDefaultAudio(const std::wstring& id);

struct WifiNet { std::wstring ssid; int signal; bool secure, known, connected; };
bool WifiPresent();
std::wstring WifiCurrent();
std::vector<WifiNet> WifiNetworks();
bool WifiConnect(const std::wstring& ssid, const std::wstring& password, bool secure);
void WifiDisconnect();

enum Radio { RADIO_WIFI, RADIO_BT };
int RadioState(Radio r);
void SetRadio(Radio r, bool on);

struct BtDev { std::wstring name; bool connected; ULONG cls; };
std::vector<BtDev> BluetoothDevices();

struct NetIf { std::wstring name, kind, ip; bool up; };
std::vector<NetIf> Interfaces();

int PowerMode();
void SetPowerMode(int m);
int DisplayOffMinutes();
void SetDisplayOffMinutes(int m);
int SleepMinutes();
void SetSleepMinutes(int m);
bool HasBattery(int* percent, bool* charging);

float Brightness();
void SetBrightness(float v);
struct Mode { int w, h; };
std::vector<Mode> Resolutions();
Mode CurrentResolution();
bool SetResolution(Mode m);
int RefreshRate();
std::vector<int> RefreshRates();
bool SetRefreshRate(int hz);
float ScaleFactor();

std::wstring Wallpaper();
bool SetWallpaper(const std::wstring& path);
int WallpaperFit();
void SetWallpaperFit(int pos);
std::vector<std::wstring> WallpaperChoices();

struct Info { std::wstring computer, cpu, gpu, windows, build, model, ram, user, fullName; };
const Info& About();
struct Disk { std::wstring root, label; ULONGLONG total, free; };
std::vector<Disk> Disks();

struct Startup { std::wstring name, command; bool enabled; };
std::vector<Startup> StartupItems();
void SetStartupEnabled(const std::wstring& name, bool on);

int Theme();
void SetTheme(int t);

int KeyRepeat();
void SetKeyRepeat(int v);
int KeyDelay();
void SetKeyDelay(int v);
int MouseSpeed();
void SetMouseSpeed(int v);
int DoubleClickMs();
void SetDoubleClickMs(int ms);
bool ButtonsSwapped();
void SetButtonsSwapped(bool s);
int WheelLines();
void SetWheelLines(int n);
bool SnapEnabled();
void SetSnapEnabled(bool on);

std::vector<std::wstring> LocalUsers();
std::vector<std::wstring> Printers();
std::wstring DefaultPrinter();
void SetPrinterDefault(const std::wstring& name);

ID2D1Bitmap* AccountPicture();
}
