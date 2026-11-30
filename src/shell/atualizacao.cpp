#include "shell.h"
#include "../comum/idioma.h"
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Data.Xml.Dom.h>
#include <winrt/Windows.UI.Notifications.h>
#include <string>

namespace {

const wchar_t* AUMID = L"C_Theme.Atualizacao";

std::wstring Root() { return shell::dir.substr(0, shell::dir.find_last_of(L'\\')); }

void Registrar() {
    std::wstring key = std::wstring(L"Software\\Classes\\AppUserModelId\\") + AUMID;
    HKEY k = nullptr;
    DWORD disp = 0;
    if (RegCreateKeyExW(HKEY_CURRENT_USER, key.c_str(), 0, nullptr, 0, KEY_SET_VALUE, nullptr, &k, &disp)) return;
    std::wstring name = Tr(L"Ajustes do Sistema");
    RegSetValueExW(k, L"DisplayName", 0, REG_SZ, (const BYTE*)name.c_str(), (DWORD)((name.size() + 1) * sizeof(wchar_t)));
    std::wstring icon = Root() + L"\\icones\\tahoe\\Settings.png";
    if (GetFileAttributesW(icon.c_str()) != INVALID_FILE_ATTRIBUTES)
        RegSetValueExW(k, L"IconUri", 0, REG_SZ, (const BYTE*)icon.c_str(), (DWORD)((icon.size() + 1) * sizeof(wchar_t)));
    RegCloseKey(k);
    if (disp == REG_CREATED_NEW_KEY) Log(L"registro: criada HKCU\\%ls (remetente dos avisos)", key.c_str());
}

std::wstring Xml(const std::wstring& s) {
    std::wstring o;
    for (wchar_t c : s) {
        if (c == L'&') o += L"&amp;"; else if (c == L'<') o += L"&lt;"; else if (c == L'>') o += L"&gt;"; else if (c == L'"') o += L"&quot;"; else o += c;
    }
    return o;
}

}

void atualizacao::Avisar(const std::wstring& title, const std::wstring& body) {
    Registrar();
    std::wstring xml = L"<toast launch=\"aviso\"><visual><binding template=\"ToastGeneric\"><text>" + Xml(title) +
                       L"</text><text>" + Xml(body) + L"</text></binding></visual></toast>";
    try {
        winrt::Windows::Data::Xml::Dom::XmlDocument doc;
        doc.LoadXml(xml);
        winrt::Windows::UI::Notifications::ToastNotificationManager::CreateToastNotifier(AUMID).Show(winrt::Windows::UI::Notifications::ToastNotification(doc));
        Log(L"aviso do C_Theme: %ls", title.c_str());
    } catch (winrt::hresult_error const& e) {
        Log(L"aviso do C_Theme: notificação recusada (0x%08X %ls)", (unsigned)e.code(), e.message().c_str());
    } catch (...) {}
}
