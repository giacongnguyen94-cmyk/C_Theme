#pragma once
#include "../comum/nomes.h"
#include "../comum/abrircom.h"
#define NOMINMAX
#include <windows.h>
#include <d2d1_1.h>
#include <dwrite.h>
#include <string>
#include <vector>
#include <functional>
#include <atomic>
#include "../comum/idioma.h"
#include <cstdio>

struct IDXGISwapChain1;
struct IDCompositionTarget;
struct IDCompositionVisual;
struct IDCompositionDevice;
struct IDCompositionSurface;
struct IDCompositionAnimation;
struct ID3D11Device;

void Log(const wchar_t* fmt, ...);

namespace anim {
double Now();
double Tick();
float Bezier(float t, float x1, float y1, float x2, float y2);
float Ease(float t);
float EaseInOut(float t);
float EaseOut(float t);
float Spring(float tSec, float response = 0.55f, float damping = 0.825f);
float SpringDuration(float response, float damping);
struct Panel { float fade = 1, scale = 1; bool done = true; };
Panel PanelIn(double msSinceOpen);
Panel PanelOut(double msSinceClose);
Panel CCIn(double msSinceOpen);
extern bool reduceMotion;
Panel CCOut(double msSinceClose);
const double PANEL_OUT_MS = 150;
}

namespace ui {
extern ID2D1Factory* d2d;
extern IDWriteFactory* dw;
extern std::wstring family;
extern std::wstring iconFamily;
bool Init();
bool Dark();
float Scale(HWND h);

struct Surface {
    HWND hwnd = nullptr;
    HDC mem = nullptr;
    HBITMAP dib = nullptr;
    void* bits = nullptr;
    int w = 0, h = 0;
    ID2D1DCRenderTarget* rt = nullptr;
    float scale = 1;
};
ID2D1RenderTarget* Begin(Surface& s, int w, int h, float scale);
void End(Surface& s, bool layered, POINT screenPos = { 0, 0 });
void Free(Surface& s);

struct GpuSurface {
    HWND hwnd = nullptr;
    IDXGISwapChain1* swap = nullptr;
    IDCompositionTarget* target = nullptr;
    IDCompositionVisual* visual = nullptr;
    ID2D1Bitmap1* back = nullptr;
    int w = 0, h = 0;
};
ID2D1DeviceContext* Gpu();
ID2D1DeviceContext* GpuBegin(GpuSurface& s, int w, int h, float scale);
void GpuEnd(GpuSurface& s);
void GpuFree(GpuSurface& s);
void GpuSoltarEscondida(GpuSurface& s);
void GpuOffset(GpuSurface& s, float x, float y);
void GpuScale(GpuSurface& s, float scale, float cx, float cy);
void GpuMotion(GpuSurface& s, float scale, float cx, float cy, float opacity);
void GpuMotionAnim(GpuSurface& s, float cx, float cy, const std::vector<float>& escala, const std::vector<float>& opac, float passoMs);
void GpuSlide(GpuSurface& s, float fromX, float fromY, float toX, float toY, float ms);
void FrameClock(HWND hwnd, UINT msg, bool on);
void FrameAck(HWND hwnd, UINT msg);
IDCompositionDevice* Comp();
ID3D11Device* D3D();
IDCompositionSurface* CompSurface(int w, int h, const std::function<void(ID2D1DeviceContext*)>& draw);
IDCompositionAnimation* CompCurve(const std::vector<float>& v, float durSec);

void Acrylic(HWND h, DWORD tintABGR);
IDWriteTextFormat* Format(float size, DWRITE_FONT_WEIGHT w, bool icons = false,
                          DWRITE_TEXT_ALIGNMENT a = DWRITE_TEXT_ALIGNMENT_LEADING);
IDWriteTextFormat* FormatFace(const wchar_t* face, float size, DWRITE_FONT_WEIGHT w);
float TextWidth(IDWriteTextFormat* tf, const std::wstring& s);
ID2D1Bitmap* Bitmap(ID2D1RenderTarget* rt, UINT w, UINT h, const std::vector<BYTE>& bgra);
std::wstring IconStyle();
std::wstring IconStyleKey();
D2D1_COLOR_F Accent();
void StyleIcon(UINT w, UINT h, std::vector<BYTE>& bgra, const std::wstring& style);

bool ShellImage(const std::wstring& parsingName, int px, UINT& w, UINT& h, std::vector<BYTE>& bgra, bool iconOnly);
bool ShellImageId(const std::vector<BYTE>& idList, int px, UINT& w, UINT& h, std::vector<BYTE>& bgra);
bool FileImage(const std::wstring& path, int px, UINT& w, UINT& h, std::vector<BYTE>& bgra);
void TrimToSquare(UINT& w, UINT& h, std::vector<BYTE>& bgra);
void Downscale(UINT& w, UINT& h, std::vector<BYTE>& bgra, UINT maxSide);
bool LoadPng(const std::wstring& path, UINT& w, UINT& h, std::vector<BYTE>& bgra);
bool LoadPhoto(const std::wstring& path, UINT maxSide, UINT& w, UINT& h, std::vector<BYTE>& bgra);
std::wstring PackIcon(const std::wstring& name);

void DrawFolder(ID2D1RenderTarget* rt, D2D1_RECT_F box, wchar_t glyph);
void DrawTrash(ID2D1RenderTarget* rt, D2D1_RECT_F box, bool full);
}

struct AppWin { HWND hwnd; std::wstring title; bool minimized; };
struct App {
    std::wstring id;
    std::wstring launch;
    std::wstring name;
    std::wstring exe;
    bool pinned = false;
    bool finder = false;
    bool recent = false;
    std::vector<AppWin> wins;
    UINT iw = 0, ih = 0;
    std::vector<BYTE> icon;
    bool mac = false;
    DWORD launchedAt = 0;
    DWORD abertoEm = 0;
    DWORD attentionAt = 0;
    DWORD lastActive = 0;
};
namespace apps {
extern std::vector<App> list;
extern std::vector<std::wstring> recent;
void Load(const std::wstring& finderExe);
void Save();
void Relabel();
bool Refresh();
std::wstring IdOfWindow(HWND h);
App* FindById(const std::wstring& id);
App* OfWindow(HWND h);
void EnsureIcon(App& a, int px);
void Launch(App& a, const std::wstring& args = L"");
bool LaunchNoOcclusion(const std::wstring& target, const std::wstring& args = L"", const std::wstring& exeHint = L"");
bool ActivatePackaged(const std::wstring& target, const std::wstring& args = L"");
void Activate(App& a);
void Hide(App& a);
bool IsHidden(HWND h);
bool OcultaComGenio(HWND h);
void Quit(App& a);
void SetPinned(App& a, bool pin);
bool PinPath(const std::wstring& path, int at);
bool IsProgramFile(const std::wstring& path);
void Move(int from, int to);
void ForgetRecent(const std::wstring& id);
bool OpenAtLogin(const App& a);
void SetOpenAtLogin(const App& a, bool on);
void ShowInFinder(const App& a);
bool IsAppWindow(HWND h);
bool IsShellWindow(HWND h);
bool LoneOwned(HWND h);
std::wstring PackIconByName(const std::wstring& name, const std::wstring& exe = L"");
std::wstring CustomIconDir();
std::wstring CustomIcon(const std::wstring& name, const std::wstring& exe);
bool HasCustomIcon(const std::wstring& name, const std::wstring& exe);
std::wstring NomeVisivel(const std::wstring& name, const std::wstring& exe);
void Renomear(const std::wstring& name, const std::wstring& exe);
void ChooseIcon(const std::wstring& name, const std::wstring& exe);
void RestoreIcon(const std::wstring& name, const std::wstring& exe);
void ReloadIcons();
extern std::vector<HWND> ours;
}

struct TrayIcon {
    HWND hwnd = nullptr;
    UINT uid = 0;
    GUID guid{};
    UINT callback = 0;
    UINT version = 0;
    HICON icon = nullptr;
    std::wstring tip;
    bool hidden = false;
};
namespace tray {
extern std::vector<TrayIcon> icons;
bool DoExplorer(COPYDATASTRUCT* cd, LRESULT* res);
void Start(std::function<void()> changed);
void Stop();
void SemAvisoAoSair();
void Click(int index, UINT button, POINT screenPt);
void Keepalive();
bool IsPrivacy(const TrayIcon& t);
int PrivacyBits();
}

namespace menubar {
bool Create(HINSTANCE hi);
void Update();
HWND Hwnd();
int Height();
void SetFullscreen(bool on, HMONITOR mon = nullptr, HWND janela = nullptr);
int HeightOn(HMONITOR mon);
int ReservedOn(HMONITOR mon);
bool Embaixo();
int ReservedBottom(HMONITOR mon);
int TopInset();
void Displays();
void ApplyTheme();
void SoundChanged(bool device);
bool SoundIcon(RECT* screen);
}
namespace som {
bool Create(HINSTANCE hi);
void Toggle(RECT iconScreen);
bool IsOpen();
bool HudLit();
void Key(UINT vk, bool fine);
}
namespace menus {
void Start();
void Stop();
bool VidroMsg(UINT m, WPARAM w, LPARAM l, LRESULT* res);
}
namespace dialogs {
void Start();
void Stop();
std::wstring LastSaved();
}
namespace janelas {
void Start();
void Stop();
void Foreground(HWND h);
void ManterAoReiniciar();
}
namespace barras {
void Start();
void Stop();
}
namespace sombras {
void Start();
void Stop();
}
namespace central {
struct BluetoothBattery {
    ULONGLONG address;
    std::wstring name;
    int percent;
};
void RefreshBluetoothBatteries();
std::vector<BluetoothBattery> BluetoothBatteries();
bool Create(HINSTANCE hi);
void BrilhoPasso(int dir);
bool SemBrilho();
void Toggle();
bool IsOpen();
}
namespace missioncontrol {
bool Create(HINSTANCE hi);
void Warm();
void Toggle();
void ToggleApp(const std::wstring& appId, const std::wstring& appName);
bool IsOpen();
}
namespace encaixe {
void Start();
void Stop();
void Half(HWND h, bool right);
}
namespace memoria {
void Start();
void Stop();
int Level();
bool Napping(DWORD pid);
}
namespace limites {
void Start();
void Stop();
void Maximizada(HWND h);
}
namespace pastas {
void Start();
void Stop();
}
namespace indice {
struct Hit { std::wstring path, name; bool dir; int score; };
void Start();
bool Ready();
size_t Count();
void Search(const std::wstring& foldedQuery, size_t max, const std::function<bool()>& cancelled, std::vector<Hit>& out);
}
namespace atualizacao {
void Avisar(const std::wstring& title, const std::wstring& body);
}
namespace migrar {
bool TrocarPeloNovo();
void Registro();
}
namespace alertas {
bool Create(HINSTANCE hi);
void Stop();
bool Confirm(const std::wstring& title, const std::wstring& info, const std::wstring& yes, std::function<void()> onYes, const std::wstring& icon = L"", const std::wstring& no = L"");
}
namespace progresso {
bool Create(HINSTANCE hi);
void Stop();
bool Owns(HWND h);
}
namespace spotlight {
bool Create(HINSTANCE hi);
void Toggle();
bool IsOpen();
void OpenMode(int mode);
void Rescan();
void ClickedDesktop();
RECT Lugar();
float LarguraCampo();
}
namespace dashboard {
bool Create(HINSTANCE hi);
void Toggle();
bool IsOpen();
}
namespace espacos {
bool Create(HINSTANCE hi);
void Toggle();
bool IsOpen();
}
namespace tempo {
bool Create(HINSTANCE hi);
void Enter();
bool IsOpen();
}
namespace sobre {
bool Create(HINSTANCE hi);
void Show();
}
namespace genio {
void Create(HINSTANCE hi);
void Stop();
bool Busy(HWND h);
int Phase(HWND h);
bool Restore(HWND h, RECT fromSlot);
bool OnMinRect(HWND h, RECT* out);
void Pause(DWORD ms);
}
namespace seletor {
bool Create(HINSTANCE hi);
bool IsActive();
void Step(int dir);
void Key(UINT vk);
void Release();
void IconsChanged();
}
namespace revelar {
void Start();
void Stop();
void Pausar(bool p);
void Foreground(HWND h);
bool Owns(HWND h);
}
namespace mesas {
bool Switch(int index);
bool Create();
bool Remove(int index);
bool MoveWindow(HWND h, int index);
}
namespace widgets {
std::wstring ResumoTempo();
void Create(HINSTANCE hi);
std::vector<RECT> Areas();
void EditMenu(POINT pt);
void SettingsChanged();
}
namespace mesa {
void Start(HINSTANCE hi, HWND msgWnd);
void Stop(bool restartExplorer);
void Pulse();
void NoExplorerOnExit();
void SettingsChanged();
bool TopColor(int barPx, float& r, float& g, float& b, bool baixo = false);
bool Papel(void*& key, int& w, int& h, RECT& tela, std::vector<BYTE>& px);
bool Standalone();
void WallpaperNow(const std::wstring& path);
void DepoisDoJogo();
void NeedExplorer(const std::wstring& aumid);
bool IsDeskClass(const wchar_t* cls);
bool IsDeskWindow(HWND h);
bool IconAt(POINT screen);
void WinKey(UINT vk);
bool Watchdog(const wchar_t* cmdLine);
bool IsWindowsShell();
void RunStartupApps();
}
namespace notificacoes {
bool Create(HINSTANCE hi);
void Toggle();
bool IsOpen();
bool BannerVisible();
void IconsChanged();
void Stop();
struct Widget {
    float w, h;
    std::function<void(ID2D1DeviceContext* dc, float w, float h, bool dark)> paint;
    std::function<void()> click;
};
void SetWidgets(std::vector<Widget> list, std::function<void()> onEdit);
struct Brief { std::wstring aumid, app; long long time; };
std::vector<Brief> Recentes();
}
namespace ilha {
bool Create(HINSTANCE hi);
void Reload();
void SetFullscreen(bool locked);
bool On();
bool Notificacao(const std::wstring& app, const std::wstring& title, const std::wstring& body,
                 std::function<void(ID2D1DeviceContext*, ID2D1SolidColorBrush*, D2D1_RECT_F)> icon, std::function<void()> click);
bool Volume(float level, bool mute);
void BotaoMouse(bool down, POINT pt);
void Brilho(int pct);
void CapsLock();
void PrivacidadeMudou();
void Captura(bool copiada);
int Privacidade();
}
namespace voz {
enum Tipo { V_PARCIAL, V_FINAL, V_ERRO, V_PRIVACIDADE };
void Ouvir(HWND to, UINT msg);
void Parar();
bool Ouvindo();
}
namespace siri {
bool Pronta();
void Perguntar(const std::wstring& q, bool teste = false);
void Abrir(bool teste = false);
bool Aberta();
}
namespace brilho {
void Start();
}
namespace palco {
bool On();
void Sync();
void Toggle();
void Stop();
bool Estacionada(HWND h);
void Recupera();
}
namespace quicklook {
void Toggle(const std::wstring& path, bool activate = true);
void Close();
bool IsOpen();
std::wstring Path();
}
namespace pilhas {
void Show(POINT anchorScreen);
void ShowApps(POINT anchorScreen);
void Menu(POINT anchorScreen);
bool IsOpen();
std::vector<std::wstring> Recentes(int max);
}
namespace verde {
void Show(HWND target, POINT screenPt);
}
namespace atalhos {
struct Item { std::wstring title, path, args, dir; bool recent = false; };
std::vector<Item> Tasks(const std::wstring& exePath);
std::vector<Item> Recent(const std::wstring& aumid, const std::wstring& exePath, int max = 8);
std::wstring AumidOf(HWND h);
void Run(const Item& it);
struct Media { bool has = false, playing = false, canNext = false, canPrev = false; std::wstring title, artist; };
Media MediaOf(const std::wstring& exePath, const std::wstring& aumid);
void MediaCommand(const std::wstring& exePath, const std::wstring& aumid, int cmd);
}
namespace cantos {
void Start();
bool NotaRapida();
void Pausar(bool p);
}
namespace notarapida {
void Create(HINSTANCE hi);
}

namespace bloqueio {
void Create(HINSTANCE hi);
void Lock();
bool Active();
void Fallback();
void Stop();
bool Watchdog(const wchar_t* cmdLine);
bool RenderPng(const wchar_t* cmdLine);
int Preview(HINSTANCE hi);
int SetPasswordUi(HINSTANCE hi);
}
namespace boot {
void Show(HINSTANCE hi);
void Progress(float p);
void Done();
int Preview(HINSTANCE hi);
}
namespace launchpad {
bool Create(HINSTANCE hi);
void Warm();
void Toggle();
bool IsOpen();
int Category(const std::wstring& appName);
int CategoryCount();
const wchar_t* CategoryName(int k);
void Rescan();
void IconsChanged();
bool Escondido(const std::wstring& name, const std::wstring& parsing);
bool AppDoSistema(const std::wstring& name, const std::wstring& parsing);
void Ocultar(const std::wstring& name);
}
namespace instalados {
void Start();
}
namespace dock {
bool Create(HINSTANCE hi);
void Cela(UINT w, UINT h, std::vector<BYTE>& px);
void Update();
HWND Hwnd();
HWND Fundo();
bool Vidro(RECT* screen);
int ReservedHeight();
int Posicao();
HMONITOR MonitorHandle();
void Raise();
void OpenAppsStack();
void OpenDownloadsStack();
void ReloadSettings();
void ApplyTheme();
void IconsChanged();
void SetFullscreen(bool on);
RECT MinimizeTarget(HWND h = nullptr);
RECT AppIconTarget(HWND h);
void BadgesChanged();
}

namespace backdrop {
bool Attach(HWND h);
void Detach(HWND h);
void Restart();
void Set(HWND h, float w, float hgt, float radius, D2D1_COLOR_F tint);
void Fade(HWND h, float opacity, float scale, float cx, float cy);
void FadeAnim(HWND h, float cx, float cy, const std::vector<float>& escala, const std::vector<float>& opac, float passoMs);
void FadeOutAnim(HWND h, int ms);
ID2D1DeviceContext* ContentBegin(HWND h, int wpx, int hpx, float scale);
void ContentEnd(HWND h);
void AfterCommit(HWND to, UINT msg);
struct Style {
    bool liquid = false;
    bool golden = false;
    bool leopard = false;
    bool tinted = false;
    float refraction = 0.6f;
    bool reduce = false;
    float tintK = 0.5f;
    bool real = false;
};
struct Piece {
    D2D1_RECT_F r; float radius;
    bool goo = false; D2D1_RECT_F cap{}; float capR = 0; std::vector<D2D1_ELLIPSE> circ; unsigned broken = 0;
};
void SetPieces(HWND h, float w, float hgt, const std::vector<Piece>& pieces, D2D1_COLOR_F tint, float minFrost = 0);
bool Real();
void CaptureVisible(bool show);
const Style& Current();
bool Liquid();
void Reload();
float AdjustAlpha(float a);
D2D1_COLOR_F AdjustTint(D2D1_COLOR_F c);
}
namespace liquid {
bool On();
bool Golden();
bool Leopard();
void Rim(ID2D1DeviceContext* dc, D2D1_RECT_F r, float rad, bool dark, float strength = 1, float spec = 1, float lx = -1, float ly = -1);
void Tile(ID2D1DeviceContext* dc, D2D1_RECT_F r, float rad, bool dark, float fill = 1);
}

namespace shell {
extern bool nativo;
bool SoDock();
inline void Restaurar(HWND h) { ShowWindow(h, SW_RESTORE); if (IsIconic(h)) PostMessageW(h, WM_SYSCOMMAND, SC_RESTORE, 0); }
std::vector<HWND> AlheiasNoTopo();
void DevolveAlheias(const std::vector<HWND>& v);
inline void LiberaFrente() {
    const ULONG_PTR M = 0x53484C4C;
    keybd_event(VK_MENU, 0, 0, M); keybd_event(0xE8, 0, 0, M); keybd_event(0xE8, 0, KEYEVENTF_KEYUP, M); keybd_event(VK_MENU, 0, KEYEVENTF_KEYUP, M);
}
int RodarNativo(HINSTANCE dll, const std::wstring& dirBin, const std::wstring& logPath);
void AbrirFinder(const std::wstring& args);
void AbrirFinder(const std::wstring& args);
DWORD SemProprio();
void ThreadDeGancho();
bool Nossa(HWND h);
bool PastaProtegida(const std::wstring& path);
extern HINSTANCE inst;
extern std::wstring dir;
void Quit(const wchar_t* why);
void ApplyWorkArea();
std::wstring Setting(const wchar_t* key, const wchar_t* def);
void SetSetting(const wchar_t* key, const std::wstring& value);
std::wstring Hora(const SYSTEMTIME& st, bool segundos = false, bool ampm = true);
bool Hora12();
std::wstring PastaDoApp(const std::wstring& alvo);
RECT WorkAreaFor(HMONITOR mon);
bool NaoIncomodar(HMONITOR mon);
void Sound(const wchar_t* name);
bool OpenCalculator(const std::wstring& target);
void OpenForceQuit(bool memory);
void OpenMonitor();
void OpenSettings(const std::wstring& page);
void Abrir(const wchar_t* verb, const wchar_t* file, const wchar_t* args = nullptr, const wchar_t* dir = nullptr, int show = SW_SHOWNORMAL);
void NaInterface(std::function<void()> f);
}

namespace sentinela {
void Start(HWND alvo);
extern std::atomic<UINT> ultimaMsg;
extern std::atomic<HWND> ultimaJanela;
}

namespace ampliar {
bool Start(HWND h, RECT from, RECT to, int flags, COLORREF bar);
void SecondPhoto(HWND h);
void Shown(HWND h);
bool Fechar(HWND h, LPARAM bar = 0);
}
namespace abrir {
void Open(HWND h, HWND bar = nullptr);
}
namespace foto {
bool Window(HWND h, const RECT& src, float corner, std::vector<BYTE>& bgra, UINT& w, UINT& hh);
struct Gpu { IDCompositionSurface* surf = nullptr; UINT w = 0, h = 0; };
std::vector<Gpu> Windows(const std::vector<HWND>& hs, const std::vector<RECT>& srcs, int timeoutMs = 150);
struct Live;
Live* Start(const std::vector<HWND>& hs, const std::vector<RECT>& srcs);
std::vector<Gpu> Grab(Live* live, int timeoutMs = 150);
void Stop(Live* live);
}

namespace ponteiro {
void Start();
void Stop();
void TemaLeopard(bool on);
void Pausar(bool p);
}
namespace jogo {
void Start();
void Reload();
void Foreground(HWND h);
bool Ativo();
bool VidroPausado();
void GanchoPosicao(WINEVENTPROC fn, DWORD flags);
void SoltarPosicao(WINEVENTPROC fn);
}

namespace leve {
void Start();
bool Atualizar();
bool Ativo();
}
