#include "shell.h"
#include <shlobj.h>
#include <shlwapi.h>
#include <commctrl.h>
#include <UIAutomation.h>
#include <algorithm>
#include <atomic>
#include <mutex>
#include <set>
#include <map>
#include <thread>

namespace {

HWINEVENTHOOK g_hook, g_objHook;
struct Veil { DWORD at; bool hadLayered; };
std::map<HWND, Veil> g_veiled;
UINT_PTR g_veilTimer;
DWORD g_selfPid;
std::mutex g_mu;
std::set<HWND> g_busy;
std::map<HWND, RECT> g_origPos;
std::map<HWND, DWORD> g_finderTid;
std::map<HWND, HWND> g_finderWnd;
std::atomic<bool> g_stopping{ false };

thread_local DWORD g_textMs = 300;
std::wstring Text(HWND h) {
    wchar_t buf[2048] = {};
    SendMessageTimeoutW(h, WM_GETTEXT, 2048, (LPARAM)buf, SMTO_ABORTIFHUNG, g_textMs, nullptr);
    return buf;
}

bool Responde(HWND dlg, DWORD ms) {
    ULONGLONG fim = GetTickCount64() + ms;
    do {
        DWORD_PTR r = 0;
        if (SendMessageTimeoutW(dlg, WM_NULL, 0, 0, SMTO_NORMAL, 250, &r)) return true;
        if (!IsWindow(dlg)) return false;
        Sleep(50);
    } while (GetTickCount64() < fim);
    return false;
}

bool PoeTexto(HWND dlg, HWND edit, const std::wstring& v) {
    for (int k = 0; k < 5 && IsWindow(edit); k++) {
        Responde(dlg, 3000);
        SendMessageTimeoutW(edit, WM_SETTEXT, 0, (LPARAM)v.c_str(), SMTO_NORMAL, 3000, nullptr);
        if (Text(edit) == v) return true;
        Sleep(100);
    }
    return false;
}

HWND Item(HWND dlg, int id) {
    if (HWND c = GetDlgItem(dlg, id)) return c;
    struct Find { int id; HWND found; } f{ id, nullptr };
    EnumChildWindows(dlg, [](HWND c, LPARAM l) -> BOOL {
        auto* f = (Find*)l;
        if (GetDlgCtrlID(c) == f->id) { f->found = c; return FALSE; }
        return TRUE;
    }, (LPARAM)&f);
    return f.found;
}

void FloatCombos(HWND dlg, HWND& nameEdit, HWND& typeCombo) {
    struct F { HWND edit, type; } f{ nullptr, nullptr };
    EnumChildWindows(dlg, [](HWND c, LPARAM l) -> BOOL {
        auto* f = (F*)l;
        wchar_t cls[32] = {}, pcls[32] = {};
        GetClassNameW(c, cls, 32);
        if (wcscmp(cls, L"ComboBox")) return TRUE;
        GetClassNameW(GetParent(c), pcls, 32);
        if (wcscmp(pcls, L"FloatNotifySink")) return TRUE;
        if (HWND e = FindWindowExW(c, nullptr, L"Edit", nullptr)) { if (!f->edit) f->edit = e; }
        else if (!f->type) f->type = c;
        return TRUE;
    }, (LPARAM)&f);
    nameEdit = f.edit; typeCombo = f.type;
}

HWND TypeCombo(HWND dlg) {
    if (HWND c = Item(dlg, 1136)) return c;
    HWND e, t; FloatCombos(dlg, e, t);
    return t;
}

HWND NameEdit(HWND dlg) {
    HWND c = Item(dlg, 1148);
    if (!c) c = Item(dlg, 1152);
    if (!c) { HWND e, t; FloatCombos(dlg, e, t); return e; }
    wchar_t cls[32]; GetClassNameW(c, cls, 32);
    if (!wcscmp(cls, L"Edit")) return c;
    if (HWND cb = FindWindowExW(c, nullptr, L"ComboBox", nullptr))
        if (HWND e = FindWindowExW(cb, nullptr, L"Edit", nullptr)) return e;
    return FindWindowExW(c, nullptr, L"Edit", nullptr);
}

bool HasChildClass(HWND parent, const wchar_t* cls) {
    struct C { const wchar_t* cls; bool found; } c{ cls, false };
    EnumChildWindows(parent, [](HWND w, LPARAM p) -> BOOL {
        auto* c = (C*)p;
        wchar_t n[64]; GetClassNameW(w, n, 64);
        if (!wcscmp(n, c->cls)) { c->found = true; return FALSE; }
        return TRUE;
    }, (LPARAM)&c);
    return c.found;
}

bool IsFileDialog(HWND dlg) {
    wchar_t cls[32] = {}; GetClassNameW(dlg, cls, 32);
    if (wcscmp(cls, L"#32770")) return false;
    if (GetDlgItem(dlg, IDOK) && NameEdit(dlg) && (HasChildClass(dlg, L"DirectUIHWND") || HasChildClass(dlg, L"SHELLDLL_DefView"))) return true;
    return GetDlgItem(dlg, IDOK) && GetDlgItem(dlg, 0x3744) && HasChildClass(dlg, L"SysTreeView32");
}

HWND FolderEdit(HWND dlg) { return GetDlgItem(dlg, 0x3744); }

void Mark(HWND h, bool on) {
    if (on) SetPropW(h, L"ShellDialogoPorFora", (HANDLE)1); else RemovePropW(h, L"ShellDialogoPorFora");
    SetWindowPos(h, nullptr, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS);
}

void Unveil(HWND h) {
    auto it = g_veiled.find(h);
    if (it == g_veiled.end()) return;
    if (IsWindow(h)) Mark(h, false);
    if (IsWindow(h)) {
        SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
        if (!it->second.hadLayered) SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) & ~WS_EX_LAYERED);
    }
    g_veiled.erase(it);
}

void Veil(HWND h) {
    LONG_PTR ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
    bool had = (ex & WS_EX_LAYERED) != 0;
    if (!had && !SetWindowLongPtrW(h, GWL_EXSTYLE, ex | WS_EX_LAYERED)) return;
    if (!SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA)) { if (!had) SetWindowLongPtrW(h, GWL_EXSTYLE, ex); return; }
    g_veiled[h] = { GetTickCount(), had };
    Mark(h, true);
}

void CALLBACK VeilTimer(HWND, UINT, UINT_PTR, DWORD) {
    DWORD now = GetTickCount();
    std::vector<HWND> late;
    for (auto& [h, v] : g_veiled) {
        if (!IsWindow(h)) { late.push_back(h); continue; }
        bool busy;
        { std::lock_guard<std::mutex> lk(g_mu); busy = g_busy.count(h) > 0; }
        if (!busy && now - v.at > 700) late.push_back(h);
    }
    for (HWND h : late) Unveil(h);
    if (g_veiled.empty()) { KillTimer(nullptr, g_veilTimer); g_veilTimer = 0; }
}

std::wstring KnownFolderByName(const std::wstring& name) {
    static std::mutex mu;
    static std::map<std::wstring, std::wstring> byName;
    static bool built = false;
    std::lock_guard<std::mutex> lk(mu);
    if (!built) {
        built = true;
        HRESULT ci = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        IKnownFolderManager* km = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_KnownFolderManager, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&km))) && km) {
            KNOWNFOLDERID* ids = nullptr; UINT n = 0;
            if (SUCCEEDED(km->GetFolderIds(&ids, &n))) {
                for (UINT i = 0; i < n; i++) {
                    IKnownFolder* kf = nullptr;
                    if (FAILED(km->GetFolder(ids[i], &kf)) || !kf) continue;
                    PWSTR path = nullptr;
                    if (SUCCEEDED(kf->GetPath(0, &path)) && path) {
                        DWORD a = GetFileAttributesW(path);
                        if (a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY)) {
                            std::vector<std::wstring> nomes{ PathFindFileNameW(path) };
                            auto nome = [&](IShellItem* it) {
                                PWSTR dn = nullptr;
                                if (it && SUCCEEDED(it->GetDisplayName(SIGDN_NORMALDISPLAY, &dn)) && dn) { nomes.push_back(dn); CoTaskMemFree(dn); }
                                if (it) it->Release();
                            };
                            IShellItem* it = nullptr;
                            if (SUCCEEDED(kf->GetShellItem(0, IID_PPV_ARGS(&it)))) nome(it);
                            it = nullptr;
                            if (SUCCEEDED(SHCreateItemFromParsingName(path, nullptr, IID_PPV_ARGS(&it)))) nome(it);
                            static const std::wstring perfil = [] { wchar_t p[MAX_PATH] = {}; GetEnvironmentVariableW(L"USERPROFILE", p, MAX_PATH); return std::wstring(p); }();
                            auto doUsuario = [&](const std::wstring& p) { return !perfil.empty() && !_wcsnicmp(p.c_str(), perfil.c_str(), perfil.size()); };
                            for (auto& n : nomes) {
                                std::wstring k = n; for (auto& ch : k) ch = towlower(ch);
                                auto [pos, novo] = byName.emplace(k, path);
                                if (!novo && !doUsuario(pos->second) && doUsuario(path)) pos->second = path;
                            }
                        }
                    }
                    if (path) CoTaskMemFree(path);
                    kf->Release();
                }
                CoTaskMemFree(ids);
            }
            km->Release();
        }
        if (SUCCEEDED(ci)) CoUninitialize();
    }
    std::wstring k = name; for (auto& ch : k) ch = towlower(ch);
    auto it = byName.find(k);
    return it == byName.end() ? L"" : it->second;
}

std::wstring CurrentFolder(HWND dlg, bool* porNome = nullptr) {
    struct C { std::wstring found, name; } c;
    EnumChildWindows(dlg, [](HWND w, LPARAM p) -> BOOL {
        wchar_t cls[32]; GetClassNameW(w, cls, 32);
        if (wcscmp(cls, L"ToolbarWindow32")) return TRUE;
        std::wstring t = Text(w);
        size_t colon = t.find(L": ");
        if (colon == std::wstring::npos) return TRUE;
        std::wstring path = t.substr(colon + 2);
        DWORD a = GetFileAttributesW(path.c_str());
        if (a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY)) { ((C*)p)->found = path; return FALSE; }
        if (((C*)p)->name.empty() && !path.empty()) ((C*)p)->name = path;
        return TRUE;
    }, (LPARAM)&c);
    if (c.found.empty() && !c.name.empty()) {
        std::wstring n = c.name;
        if (size_t s = n.find_last_of(L'\\'); s != std::wstring::npos) n = n.substr(s + 1);
        c.found = KnownFolderByName(n);
        if (porNome) *porNome = true;
    }
    return c.found;
}

bool SameFolder(const std::wstring& a, const std::wstring& b);
bool EntraPelaBarra(HWND dlg, const std::wstring& dir) {
    struct C { HWND combo = nullptr; } c;
    EnumChildWindows(dlg, [](HWND w, LPARAM p) -> BOOL {
        wchar_t cls[32] = {}; GetClassNameW(w, cls, 32);
        if (wcscmp(cls, L"ComboBoxEx32")) return TRUE;
        for (HWND a = GetParent(w); a; a = GetParent(a)) {
            wchar_t pc[32] = {}; GetClassNameW(a, pc, 32);
            if (!wcscmp(pc, L"Address Band Root")) { ((C*)p)->combo = w; return FALSE; }
        }
        return TRUE;
    }, (LPARAM)&c);
    if (!c.combo) return false;
    DWORD_PTR r = 0;
    HWND edit = SendMessageTimeoutW(c.combo, CBEM_GETEDITCONTROL, 0, 0, SMTO_ABORTIFHUNG, 3000, &r) ? (HWND)r : nullptr;
    if (!edit) return false;
    SendMessageTimeoutW(edit, WM_SETTEXT, 0, (LPARAM)dir.c_str(), SMTO_ABORTIFHUNG, 3000, nullptr);
    SendMessageTimeoutW(edit, WM_KEYDOWN, VK_RETURN, 0x001C0001, SMTO_ABORTIFHUNG, 3000, nullptr);
    SendMessageTimeoutW(edit, WM_CHAR, L'\r', 0x001C0001, SMTO_ABORTIFHUNG, 3000, nullptr);
    SendMessageTimeoutW(edit, WM_KEYUP, VK_RETURN, 0xC01C0001, SMTO_ABORTIFHUNG, 3000, nullptr);
    ULONGLONG ate = GetTickCount64() + 4000;
    while (IsWindow(dlg) && GetTickCount64() < ate) {
        Sleep(40);
        if (SameFolder(CurrentFolder(dlg), dir)) return true;
    }
    return false;
}

bool SameFolder(const std::wstring& a, const std::wstring& b) {
    if (a.empty() || b.empty()) return false;
    std::wstring x = a, y = b;
    while (x.size() > 3 && x.back() == L'\\') x.pop_back();
    while (y.size() > 3 && y.back() == L'\\') y.pop_back();
    return !_wcsicmp(x.c_str(), y.c_str());
}

struct Request {
    HWND dlg, owner;
    int mode = 0;
    std::vector<std::pair<std::wstring, std::wstring>> types;
    int type = 0;
    std::wstring name, folder;
};

Request Read(HWND dlg) {
    Request r;
    r.dlg = dlg;
    r.owner = GetWindow(dlg, GW_OWNER);
    std::wstring ok = Text(GetDlgItem(dlg, IDOK));
    for (auto& ch : ok) ch = towlower(ch);
    HWND combo = TypeCombo(dlg);
    auto has = [&](std::initializer_list<const wchar_t*> ws) { for (auto w : ws) if (ok.find(w) != std::wstring::npos) return true; return false; };
    if (has({ L"salv", L"save", L"저장", L"保存", L"guard", L"enregistr", L"speicher", L"сохран", L"zapisz", L"kaydet" })) r.mode = 1;
    else if (has({ L"pasta", L"folder", L"폴더", L"フォルダー", L"文件夹", L"資料夾", L"carpeta", L"dossier", L"ordner", L"cartella", L"папк", L"klasör" }) || !combo) r.mode = 2;
    if (combo) {
        auto cb = [&](UINT m, WPARAM w, LPARAM l) -> LRESULT {
            DWORD_PTR res = 0;
            return SendMessageTimeoutW(combo, m, w, l, SMTO_ABORTIFHUNG, g_textMs, &res) ? (LRESULT)res : CB_ERR;
        };
        int n = (int)cb(CB_GETCOUNT, 0, 0);
        for (int i = 0; i < n && i < 64; i++) {
            wchar_t buf[512] = {};
            LRESULT len = cb(CB_GETLBTEXTLEN, i, 0);
            if (len < 0 || len >= 511) continue;
            cb(CB_GETLBTEXT, i, (LPARAM)buf);
            std::wstring t = buf, desc = t, spec = L"*.*";
            size_t o = t.rfind(L'('), c = t.rfind(L')');
            if (o != std::wstring::npos && c != std::wstring::npos && c > o) {
                spec = t.substr(o + 1, c - o - 1);
                desc = t.substr(0, o);
                while (!desc.empty() && desc.back() == L' ') desc.pop_back();
            }
            for (auto& ch : spec) if (ch == L',' ) ch = L';';
            r.types.push_back({ desc.empty() ? t : desc, spec });
        }
        r.type = std::max(0, (int)cb(CB_GETCURSEL, 0, 0));
    }
    if (r.mode == 0 && !Item(dlg, 1148) && !Item(dlg, 1152)) { HWND e, t; FloatCombos(dlg, e, t); if (e) r.mode = 1; }
    if (!NameEdit(dlg) && FolderEdit(dlg)) r.mode = 2;
    r.name = NameEdit(dlg) ? Text(NameEdit(dlg)) : L"";
    r.folder = CurrentFolder(dlg);
    return r;
}

std::mutex g_lastMu;
std::wstring g_lastSaved;
ULONGLONG g_lastSavedAt = 0;

void Finish(const Request& r, const std::vector<std::wstring>& paths, int type) {
    if (!IsWindow(r.dlg)) return;
    if (paths.empty()) { PostMessageW(r.dlg, WM_COMMAND, IDCANCEL, 0); return; }
    g_textMs = 2000;
    Responde(r.dlg, 10000);
    if (r.mode == 1) { std::lock_guard<std::mutex> lk(g_lastMu); g_lastSaved = paths[0]; g_lastSavedAt = GetTickCount64(); }
    if (HWND combo = TypeCombo(r.dlg); combo && type >= 0 && type != r.type) {
        SendMessageTimeoutW(combo, CB_SETCURSEL, type, 0, SMTO_NORMAL, 3000, nullptr);
        SendMessageTimeoutW(r.dlg, WM_COMMAND, MAKEWPARAM(1136, CBN_SELCHANGE), (LPARAM)combo, SMTO_NORMAL, 3000, nullptr);
    }
    HWND edit = NameEdit(r.dlg);
    if (!edit) edit = FolderEdit(r.dlg);
    std::wstring value = paths[0];
    if (paths.size() > 1) {
        std::wstring dir = paths[0].substr(0, paths[0].find_last_of(L'\\'));
        PoeTexto(r.dlg, edit, dir);
        SendMessageTimeoutW(r.dlg, WM_COMMAND, IDOK, 0, SMTO_NORMAL, 10000, nullptr);
        value.clear();
        for (auto& p : paths) value += L"\"" + std::wstring(PathFindFileNameW(p.c_str())) + L"\" ";
    } else if (r.mode != 2 && edit == NameEdit(r.dlg)) {
        size_t cut = paths[0].find_last_of(L'\\');
        std::wstring dir = cut == std::wstring::npos ? L"" : paths[0].substr(0, cut);
        if (dir.size() == 2) dir += L'\\';
        bool porNome = false;
        std::wstring atual = CurrentFolder(r.dlg, &porNome);
        bool jaNela = !porNome && SameFolder(atual, dir);
        Log(L"  original em '%ls'%ls; escolhida '%ls'", atual.c_str(), porNome ? L" (pelo nome)" : L"", dir.c_str());
        if (jaNela) value = PathFindFileNameW(paths[0].c_str());
        if (!dir.empty() && !jaNela && EntraPelaBarra(r.dlg, dir)) {
            Log(L"  original na pasta escolhida pela barra de endereço");
            value = PathFindFileNameW(paths[0].c_str());
            jaNela = true;
        }
        if (!dir.empty() && !jaNela) {
            PoeTexto(r.dlg, edit, dir);
            SendMessageTimeoutW(r.dlg, WM_COMMAND, IDOK, (LPARAM)GetDlgItem(r.dlg, IDOK), SMTO_NORMAL, 10000, nullptr);
            bool entrou = false;
            ULONGLONG ate = GetTickCount64() + 10000;
            while (IsWindow(r.dlg) && !entrou && GetTickCount64() < ate) { Sleep(40); if (Responde(r.dlg, 2000)) entrou = SameFolder(CurrentFolder(r.dlg), dir); }
            if (!IsWindow(r.dlg)) return;
            if (entrou) value = PathFindFileNameW(paths[0].c_str());
            Log(L"  original na pasta escolhida: %ls (está em '%ls')", entrou ? L"sim" : L"não (vai o caminho inteiro)", CurrentFolder(r.dlg).c_str());
        }
    }
    Responde(r.dlg, 10000);
    if (HWND e2 = NameEdit(r.dlg); e2 && e2 != edit && r.mode != 2) { Log(L"  o campo do nome mudou ao trocar de pasta"); edit = e2; }
    if (r.mode == 1 && paths.size() == 1 && value.find(L'\\') == std::wstring::npos) {
        std::wstring dir = paths[0].substr(0, paths[0].find_last_of(L'\\'));
        if (dir.size() == 2) dir += L'\\';
        std::wstring atual = CurrentFolder(r.dlg);
        if (!SameFolder(atual, dir)) { Log(L"  a original saiu da pasta escolhida ('%ls'): vai o caminho inteiro", atual.c_str()); value = paths[0]; }
    }
    bool nomeOk = PoeTexto(r.dlg, edit, value);
    if (!nomeOk) {
        Responde(r.dlg, 5000);
        if (HWND e3 = r.mode != 2 ? NameEdit(r.dlg) : nullptr; e3) edit = e3;
        nomeOk = PoeTexto(r.dlg, edit, value);
    }
    if (!nomeOk) Log(L"  o campo do nome não ficou com o escolhido ('%ls')", Text(edit).c_str());
    if (nomeOk && r.mode != 2) {
        int iguais = 0, refeitos = 0;
        for (int i = 0; i < 25 && iguais < 3 && IsWindow(r.dlg); i++) {
            Sleep(100);
            Responde(r.dlg, 2000);
            if (HWND e4 = NameEdit(r.dlg); e4 && e4 != edit) edit = e4;
            if (Text(edit) == value) { iguais++; continue; }
            iguais = 0; refeitos++;
            Log(L"  o programa trocou o nome para '%ls': escrevendo de novo", Text(edit).c_str());
            PoeTexto(r.dlg, edit, value);
        }
        if (refeitos) Log(L"  nome %ls depois de %d troca(s) do programa", iguais >= 3 ? L"firme" : L"ainda instável", refeitos);
    }
    if (!IsWindow(r.dlg)) return;
    PostMessageW(r.dlg, WM_COMMAND, IDOK, (LPARAM)GetDlgItem(r.dlg, IDOK));
    bool reenviou = false;
    for (int i = 0; i < 60 && IsWindow(r.dlg); i++) {
        Sleep(50);
        HWND pop = GetWindow(r.dlg, GW_ENABLEDPOPUP);
        if (!pop || pop == r.dlg) {
            if (r.mode == 2 && !reenviou && i >= 4 && Responde(r.dlg, 5000) && (SameFolder(CurrentFolder(r.dlg), paths[0]) || i >= 50)) {
                reenviou = true;
                Log(L"  a original entrou na pasta: confirma a pasta atual (%ls)", SameFolder(CurrentFolder(r.dlg), paths[0]) ? L"a escolhida" : L"não confirmada");
                if (edit) PoeTexto(r.dlg, edit, L"");
                PostMessageW(r.dlg, WM_COMMAND, IDOK, (LPARAM)GetDlgItem(r.dlg, IDOK));
            }
            continue;
        }
        wchar_t pcls[16] = {}; GetClassNameW(pop, pcls, 16);
        if (!wcscmp(pcls, L"#32770") && shell::Setting(L"alertas_mac", L"1") != L"0") { Log(L"  a original perguntou algo: vai para o alerta do Mac"); break; }
        RECT pr; GetWindowRect(pop, &pr);
        HMONITOR mon = MonitorFromWindow(r.owner ? r.owner : GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        MONITORINFO mi{ sizeof(mi) }; GetMonitorInfoW(mon, &mi);
        int w = pr.right - pr.left, h = pr.bottom - pr.top;
        SetWindowPos(pop, HWND_TOP, (mi.rcWork.left + mi.rcWork.right - w) / 2, (mi.rcWork.top + mi.rcWork.bottom - h) / 3, 0, 0, SWP_NOSIZE | SWP_SHOWWINDOW);
        SetLayeredWindowAttributes(pop, 0, 255, LWA_ALPHA);
        SetForegroundWindow(pop);
        Log(L"  aviso da original trazido para a tela");
        break;
    }
}

bool AllowsMultiple(HWND dlg) {
    bool multi = false;
    HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    IUIAutomation* uia = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&uia))) && uia) {
        IUIAutomationElement* root = nullptr;
        if (SUCCEEDED(uia->ElementFromHandle(dlg, &root)) && root) {
            VARIANT v; v.vt = VT_I4; v.lVal = UIA_ListControlTypeId;
            IUIAutomationCondition* cond = nullptr;
            uia->CreatePropertyCondition(UIA_ControlTypePropertyId, v, &cond);
            IUIAutomationElementArray* arr = nullptr;
            if (cond && SUCCEEDED(root->FindAll(TreeScope_Descendants, cond, &arr)) && arr) {
                int n = 0; arr->get_Length(&n);
                for (int i = 0; i < n && !multi; i++) {
                    IUIAutomationElement* e = nullptr; arr->GetElement(i, &e);
                    if (!e) continue;
                    IUIAutomationSelectionPattern* sp = nullptr;
                    if (SUCCEEDED(e->GetCurrentPatternAs(UIA_SelectionPatternId, IID_PPV_ARGS(&sp))) && sp) {
                        BOOL can = FALSE;
                        if (SUCCEEDED(sp->get_CurrentCanSelectMultiple(&can)) && can) multi = true;
                        sp->Release();
                    }
                    e->Release();
                }
                arr->Release();
            }
            if (cond) cond->Release();
            root->Release();
        }
        uia->Release();
    }
    if (SUCCEEDED(co)) CoUninitialize();
    return multi;
}

struct PedidoEmbutido { std::wstring args; int code = -1; HANDLE done = nullptr; };
PedidoEmbutido* g_pedido;
HANDLE g_evPedido;
std::mutex g_embMu;
DWORD g_embTid;
int(WINAPI* g_escolher)(const wchar_t*);

int Embutido(HWND dlg, const std::wstring& args) {
    static std::once_flag once;
    std::call_once(once, [] {
        HMODULE m = LoadLibraryW(L"MacDialogo.dll");
        g_escolher = m ? (int(WINAPI*)(const wchar_t*))GetProcAddress(m, "MacEscolher") : nullptr;
        if (!g_escolher) { Log(L"MacDialogo.dll indisponível: Abrir/Salvar por fora pelo exe"); return; }
        g_evPedido = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        std::thread([] {
            g_embTid = GetCurrentThreadId();
            OleInitialize(nullptr);
            for (;;) {
                DWORD w = MsgWaitForMultipleObjects(1, &g_evPedido, FALSE, INFINITE, QS_ALLINPUT);
                if (w == WAIT_OBJECT_0) {
                    if (PedidoEmbutido* p = g_pedido) { p->code = g_escolher(p->args.c_str()); SetEvent(p->done); }
                    continue;
                }
                MSG m;
                while (PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE)) { TranslateMessage(&m); DispatchMessageW(&m); }
            }
        }).detach();
    });
    if (!g_escolher) return -1;
    std::lock_guard<std::mutex> lk(g_embMu);
    PedidoEmbutido p;
    p.args = args;
    p.done = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    g_pedido = &p;
    SetEvent(g_evPedido);
    bool fechou = false;
    while (WaitForSingleObject(p.done, 250) == WAIT_TIMEOUT)
        if (!fechou && (!IsWindow(dlg) || g_stopping)) {
            for (HWND w = FindWindowW(L"ArquivosEscolher", nullptr); w; w = FindWindowExW(nullptr, w, L"ArquivosEscolher", nullptr))
                if (GetWindowThreadProcessId(w, nullptr) == g_embTid) PostMessageW(w, WM_CLOSE, 0, 0);
            fechou = true;
        }
    g_pedido = nullptr;
    CloseHandle(p.done);
    return p.code;
}

void LerResultado(const wchar_t* res, std::vector<std::wstring>& paths, int& type) {
    FILE* f = nullptr;
    if (_wfopen_s(&f, res, L"r, ccs=UTF-8") || !f) return;
    wchar_t line[2048];
    while (fgetws(line, 2048, f)) {
        std::wstring l = line;
        while (!l.empty() && (l.back() == L'\n' || l.back() == L'\r')) l.pop_back();
        if (l.rfind(L"tipo=", 0) == 0) type = _wtoi(l.c_str() + 5);
        else if (!l.empty()) paths.push_back(l);
    }
    fclose(f);
}

void Serve(Request r) {
    std::wstring finder = shell::dir + L"\\" EXE_FINDER;
    wchar_t tmp[MAX_PATH], res[MAX_PATH];
    GetTempPathW(MAX_PATH, tmp);
    GetTempFileNameW(tmp, L"dlg", 0, res);
    auto q = [](const std::wstring& s) {
        std::wstring r = L"\""; size_t bs = 0;
        for (wchar_t c : s) {
            if (c == L'\\') { bs++; continue; }
            if (c == L'"') { r.append(bs * 2 + 1, L'\\'); r += L'"'; bs = 0; continue; }
            r.append(bs, L'\\'); bs = 0; r += c;
        }
        r.append(bs * 2, L'\\'); r += L'"';
        return r;
    };
    std::wstring start = r.folder;
    if (start.empty()) { PWSTR d = nullptr; if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_Documents, 0, nullptr, &d))) { start = d; CoTaskMemFree(d); } }
    std::wstring cmd = q(finder) + L" " + q(start) + L" --lista --escolher " + (r.mode == 1 ? L"salvar" : r.mode == 2 ? L"pasta" : L"abrir");
    if (r.mode == 1) cmd += L" --sem-confirmar";
    if (r.mode == 0 && AllowsMultiple(r.dlg)) cmd += L" --multi";
    if (!r.types.empty() && r.mode != 2) {
        std::wstring t;
        for (auto& [d, sp] : r.types) { if (!t.empty()) t += L"||"; t += d + L"|" + sp; }
        cmd += L" --tipos " + q(t) + L" --tipo " + std::to_wstring(r.type);
    }
    if (!r.name.empty()) cmd += L" --nome " + q(r.name);
    cmd += L" --resultado " + q(res);
    if (r.owner) cmd += L" --pai " + std::to_wstring((ULONG_PTR)r.owner);
    Log(L"diálogo por fora: %ls", cmd.c_str());
    STARTUPINFOW si{ sizeof(si) };
    PROCESS_INFORMATION pi{};
    std::vector<std::wstring> paths;
    int type = -1;
    int embutido = shell::nativo ? Embutido(r.dlg, cmd.substr(q(finder).size() + 1)) : -1;
    if (embutido >= 0) Log(L"  embutido no explorer (%d)", embutido);
    HANDLE proc = nullptr; HWND spare = shell::nativo ? nullptr : FindWindowW(L"ArquivosJanela", L"\u200BArquivosReserva");
    if (spare) {
        DWORD rpid = 0; GetWindowThreadProcessId(spare, &rpid);
        proc = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, rpid);
        AllowSetForegroundWindow(rpid);
        COPYDATASTRUCT cd{ 0x41525156  , (DWORD)((cmd.size() + 1) * sizeof(wchar_t)), (void*)cmd.c_str() };
        DWORD_PTR ok = 0;
        if (proc) {
            SetLastError(0);
            LRESULT sent = SendMessageTimeoutW(spare, WM_COPYDATA, 0, (LPARAM)&cd, SMTO_ABORTIFHUNG, 3000, &ok);
            bool tarde = !sent && GetLastError() == ERROR_TIMEOUT && IsWindow(spare);
            if (tarde) Log(L"  reserva do Finder demorou; o pedido segue com ela");
            else if (!sent || !ok) { CloseHandle(proc); proc = nullptr; }
        }
        if (proc) Log(L"  pela reserva do Finder");
    }
    if (embutido < 0 && !proc && CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &si, &pi)) {
        AllowSetForegroundWindow(pi.dwProcessId);
        CloseHandle(pi.hThread);
        proc = pi.hProcess;
        spare = nullptr;
    }
    if (embutido >= 0) {
        if (embutido == 0) LerResultado(res, paths, type);
    } else if (proc) {
        { std::lock_guard<std::mutex> lk(g_mu); g_finderTid[r.dlg] = spare ? 0 : pi.dwThreadId; g_finderWnd[r.dlg] = spare; }
        while (WaitForSingleObject(proc, 250) == WAIT_TIMEOUT)
            if (!IsWindow(r.dlg)) {
                if (spare) PostMessageW(spare, WM_CLOSE, 0, 0); else PostThreadMessageW(pi.dwThreadId, WM_QUIT, 0, 0);
                break;
            }
        DWORD code = 1;
        GetExitCodeProcess(proc, &code);
        CloseHandle(proc);
        if (code == 0) {
            FILE* f = nullptr;
            if (!_wfopen_s(&f, res, L"r, ccs=UTF-8") && f) {
                wchar_t line[2048];
                while (fgetws(line, 2048, f)) {
                    std::wstring l = line;
                    while (!l.empty() && (l.back() == L'\n' || l.back() == L'\r')) l.pop_back();
                    if (l.rfind(L"tipo=", 0) == 0) type = _wtoi(l.c_str() + 5);
                    else if (!l.empty()) paths.push_back(l);
                }
                fclose(f);
            }
        }
    } else {
        SetWindowPos(r.dlg, nullptr, 100, 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        SetLayeredWindowAttributes(r.dlg, 0, 255, LWA_ALPHA);
    }
    DeleteFileW(res);
    if (g_stopping) return;
    Finish(r, paths, type);
    Log(L"  %ls", paths.empty() ? L"cancelado" : paths[0].c_str());
    std::lock_guard<std::mutex> lk(g_mu);
    g_busy.erase(r.dlg);
    g_origPos.erase(r.dlg);
    g_finderTid.erase(r.dlg);
    g_finderWnd.erase(r.dlg);
}

void CALLBACK OnDialog(HWINEVENTHOOK, DWORD ev, HWND hwnd, LONG obj, LONG child, DWORD, DWORD);

std::map<HWND, DWORD> g_recheck;
UINT_PTR g_recheckTimer;
void CALLBACK RecheckTimer(HWND, UINT, UINT_PTR, DWORD) {
    DWORD now = GetTickCount();
    std::vector<HWND> ready, gone;
    for (auto& [h, at] : g_recheck) {
        if (!IsWindow(h)) { gone.push_back(h); continue; }
        if (IsFileDialog(h)) ready.push_back(h);
        else if (now - at > 600) gone.push_back(h);
    }
    for (HWND h : gone) {
        g_recheck.erase(h);
        if (IsWindow(h)) {
            wchar_t t[80] = {}; GetWindowTextW(h, t, 80);
            Log(L"diálogos por fora: \"%ls\" não é de arquivos (nome %d, ok %d, área %d)", t, Item(h, 1148) != nullptr, GetDlgItem(h, IDOK) != nullptr,
                HasChildClass(h, L"DirectUIHWND") || HasChildClass(h, L"SHELLDLL_DefView"));
            Unveil(h);
        }
    }
    for (HWND h : ready) {
        g_recheck.erase(h);
        Log(L"diálogos por fora: reconhecida na segunda olhada");
        OnDialog(nullptr, EVENT_SYSTEM_DIALOGSTART, h, OBJID_WINDOW, CHILDID_SELF, 0, 0);
    }
    if (g_recheck.empty() && g_recheckTimer) { KillTimer(nullptr, g_recheckTimer); g_recheckTimer = 0; }
}

void CALLBACK OnDialog(HWINEVENTHOOK, DWORD ev, HWND hwnd, LONG obj, LONG child, DWORD, DWORD) {
    if (obj != OBJID_WINDOW || child != CHILDID_SELF || !hwnd) return;
    wchar_t cls[16] = {}; GetClassNameW(hwnd, cls, 16);
    if (wcscmp(cls, L"#32770")) return;
    DWORD pid = 0; GetWindowThreadProcessId(hwnd, &pid);
    if (pid == g_selfPid) return;
    {
        static std::map<DWORD, bool> picker;
        auto it = picker.find(pid);
        if (it == picker.end()) {
            bool is = false;
            if (HANDLE hp = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid)) {
                wchar_t path[MAX_PATH] = {}; DWORD n = MAX_PATH;
                if (QueryFullProcessImageNameW(hp, 0, path, &n)) is = !_wcsicmp(PathFindFileNameW(path), L"PickerHost.exe");
                CloseHandle(hp);
            }
            if (picker.size() > 512) picker.clear();
            it = picker.emplace(pid, is).first;
        }
        if (it->second) return;
    }
    if (ev == EVENT_OBJECT_CREATE) {
        if (GetKeyState(VK_SHIFT) & 0x8000) return;
        Veil(hwnd);
        if (!g_veilTimer) g_veilTimer = SetTimer(nullptr, 0, 120, VeilTimer);
        return;
    }
    if (!IsFileDialog(hwnd)) {
        if (GetDlgItem(hwnd, IDOK) && (GetDlgItem(hwnd, 1120) || GetDlgItem(hwnd, 1091) || HasChildClass(hwnd, L"DUIViewWndClassName")) && !g_recheck.count(hwnd) && !(GetKeyState(VK_SHIFT) & 0x8000)) {
            if (!g_veiled.count(hwnd)) Veil(hwnd);
            if (auto v = g_veiled.find(hwnd); v != g_veiled.end()) v->second.at = GetTickCount();
            g_recheck[hwnd] = GetTickCount();
            if (!g_recheckTimer) g_recheckTimer = SetTimer(nullptr, 0, 15, RecheckTimer);
            return;
        }
        if (!g_recheck.count(hwnd)) Unveil(hwnd);
        return;
    }
    if (GetKeyState(VK_SHIFT) & 0x8000) { Unveil(hwnd); return; }
    {
        std::lock_guard<std::mutex> lk(g_mu);
        if (g_busy.count(hwnd)) return;
        g_busy.insert(hwnd);
    }
    Request r = Read(hwnd);
    Mark(hwnd, true);
    RECT orig{}; GetWindowRect(hwnd, &orig);
    if (orig.left > -30000) { std::lock_guard<std::mutex> lk(g_mu); g_origPos[hwnd] = orig; }
    if (!SetWindowPos(hwnd, nullptr, -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE)) {
        { std::lock_guard<std::mutex> lk(g_mu); g_busy.erase(hwnd); }
        Unveil(hwnd);
        return;
    }
    std::thread(Serve, r).detach();
}

}

std::wstring dialogs::LastSaved() {
    std::lock_guard<std::mutex> lk(g_lastMu);
    return GetTickCount64() - g_lastSavedAt < 20000 ? g_lastSaved : L"";
}

void dialogs::Start() {
    if (shell::Setting(L"dialogo_por_fora", L"1") != L"1") return;
    g_selfPid = GetCurrentProcessId();
    g_hook = SetWinEventHook(EVENT_SYSTEM_DIALOGSTART, EVENT_SYSTEM_DIALOGSTART, nullptr, OnDialog, 0, 0,
                             WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    g_objHook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, nullptr, OnDialog, 0, 0,
                                WINEVENT_OUTOFCONTEXT | shell::SemProprio());
    Log(L"diálogos por fora: %ls", g_hook ? L"ok" : L"falhou");
    std::vector<HWND> open;
    EnumWindows([](HWND h, LPARAM l) -> BOOL {
        DWORD pid = 0; GetWindowThreadProcessId(h, &pid);
        if (pid != g_selfPid && IsWindowVisible(h) && IsFileDialog(h)) ((std::vector<HWND>*)l)->push_back(h);
        return TRUE;
    }, (LPARAM)&open);
    for (HWND h : open) {
        RECT r; GetWindowRect(h, &r);
        Log(L"diálogos por fora: janela de arquivos já aberta%ls", r.left <= -30000 ? L" (estava fora da tela)" : L"");
        OnDialog(nullptr, EVENT_SYSTEM_DIALOGSTART, h, OBJID_WINDOW, CHILDID_SELF, 0, 0);
    }
}

void dialogs::Stop() {
    g_stopping = true;
    if (g_hook) UnhookWinEvent(g_hook);
    if (g_objHook) UnhookWinEvent(g_objHook);
    g_hook = g_objHook = nullptr;
    std::vector<HWND> all;
    for (auto& [h, v] : g_veiled) all.push_back(h);
    for (HWND h : all) Unveil(h);
    std::lock_guard<std::mutex> lk(g_mu);
    for (HWND h : g_busy) {
        if (!IsWindow(h)) continue;
        auto p = g_origPos.find(h);
        RECT r = p != g_origPos.end() ? p->second : RECT{ 100, 100, 100, 100 };
        SetWindowPos(h, nullptr, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA);
        auto f = g_finderTid.find(h);
        if (f != g_finderTid.end() && f->second) PostThreadMessageW(f->second, WM_QUIT, 0, 0);
        auto fw = g_finderWnd.find(h);
        if (fw != g_finderWnd.end() && fw->second) PostMessageW(fw->second, WM_CLOSE, 0, 0);
    }
}
