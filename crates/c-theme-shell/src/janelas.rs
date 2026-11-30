//! Port of `src/shell/janelas.cpp` (`janelas` namespace in `shell.h`).
//!
//! Injects the Mac title-bar DLL (`C_ThemeWindow.dll`) into other apps
//! via `WH_GETMESSAGE` hooks, with a 32-bit host for WoW64 processes
//! and the shared `GanchoMapa` file mapping. Ported for real. The
//! `jogos` helpers (`comum/jogos.h`) are inlined here.

use crate::{from_wide, log_line, wide};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{
    BOOL, FILETIME, HANDLE, HINSTANCE, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenIsAppContainer, TokenStatistics, TOKEN_ACCESS_MASK,
    TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_STATISTICS,
};
use windows::Win32::Storage::FileSystem::{
    CopyFileW, CreateDirectoryW, CreateFileW, FindClose, FindFirstFileW, FindNextFileW, GetFileAttributesExW,
    GetFileAttributesW, ReadFile, CREATE_NEW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    INVALID_FILE_ATTRIBUTES, OPEN_EXISTING, WIN32_FILE_ATTRIBUTE_DATA, WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, FILE_MAP_WRITE, PAGE_READWRITE,
};
use windows::Win32::System::Registry::RegOpenKeyExW;
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, GetProcessTimes,
    GetThreadTimes, IsWow64Process, OpenProcess, OpenProcessToken, OpenThread,
    QueryFullProcessImageNameW, WaitForInputIdle, WaitForSingleObject, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW,
    THREAD_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, SHQueryUserNotificationState, FOLDERID_RoamingAppData};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetAncestor, GetClassNameW, GetPropW,
    GetWindowLongW, GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    RegisterWindowMessageW, SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx, GA_ROOT,
    GWL_EXSTYLE, GWL_STYLE, HHOOK, HOOKPROC, WH_GETMESSAGE, WM_APP, WM_CLOSE, WM_NULL, WS_CAPTION,
    WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_THICKFRAME, SMTO_ABORTIFHUNG,
    HWND_MESSAGE,
};
use windows::core::{PCSTR, PCWSTR, PWSTR};

const HOST_HOOK: u32 = WM_APP + 1;
const HOST_QUIT: u32 = WM_APP + 2;
const GANCHO_MAPA: &str = "Local\\C_ThemeGanchoMapa1";

/// `GanchoMapa` — shared memory with the hook loader (`comum/gancho_mapa.h`).
#[repr(C)]
pub struct GanchoMapa {
    pub tamanho: u32,
    pub gen: i32,
    pub real64: [u16; 520],
    pub real32: [u16; 520],
    pub gancho32: [u16; 520],
}

const EXCLUDED_EXE: &[&str] = &[
    "explorer.exe", "dwm.exe", "shell.exe", "arquivos.exe", "ajustes.exe", "monitoratividade.exe", "terminal.exe", "calculadora.exe", "notas.exe",
    "c_themeshell.exe", "c_themefinder.exe", "c_themesettings.exe", "c_themeactivitymonitor.exe", "c_themeterminal.exe", "c_themecalculator.exe", "c_themenotes.exe", "c_themewindow32host.exe", "searchhost.exe", "startmenuexperiencehost.exe",
    "snippingtool.exe", "screenclippinghost.exe",
    "applicationframehost.exe", "textinputhost.exe", "lockapp.exe", "shellexperiencehost.exe", "systemsettings.exe", "taskmgr.exe",
    "steam.exe", "steamwebhelper.exe", "gameoverlayui.exe", "battle.net.exe", "agent.exe", "eadesktop.exe", "eabackgroundservice.exe",
    "origin.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "riotclientservices.exe", "riotclientux.exe", "riotclientuxrender.exe",
    "leagueclient.exe", "leagueclientux.exe", "leagueclientuxrender.exe", "league of legends.exe", "valorant.exe", "valorant-win64-shipping.exe",
    "vgc.exe", "vgtray.exe", "faceit.exe", "faceitclient.exe", "easyanticheat.exe", "easyanticheat_eos.exe", "beservice.exe",
    "beservice_x64.exe", "ubisoftconnect.exe", "upc.exe", "galaxyclient.exe", "xboxpcapp.exe", "gamebar.exe", "robloxplayerbeta.exe",
    "minecraftlauncher.exe", "javaw.exe", "rockstarlauncher.exe", "socialclubhelper.exe", "overwolf.exe", "medal.exe",
];

const EXCLUDED_PATH: &[&str] = &[
    "\\steamapps\\", "\\riot games\\", "\\epic games\\", "\\ea games\\", "\\electronic arts\\", "\\battle.net\\", "\\blizzard",
    "\\ubisoft", "\\gog galaxy\\", "\\xboxgames\\", "\\rockstar games\\", "\\easyanticheat", "\\battleye",
];

// ---- jogos.h helpers (inlined) ---------------------------------------------

fn jogos_classe_de_jogo(cls: &str) -> bool {
    matches!(cls, "UnrealWindow" | "UnityWndClass" | "SDL_app" | "GLFW30" | "Valve001" | "CryENGINE"
        | "RiotWindowClass" | "LWJGL" | "SFML_Window" | "OgreD3D11Wnd" | "TankWindowClass" | "Godot_Engine"
        | "GodotWindow" | "raylib" | "GameMaker" | "YYGameMakerYY" | "OsuWindow" | "Respawn001" | "Tarkov")
}

fn jogos_exe_proibido(exe: &str) -> bool {
    const L: &[&str] = &[
        "steam.exe", "steamwebhelper.exe", "steamservice.exe", "gameoverlayui.exe", "gameoverlayui64.exe",
        "battle.net.exe", "agent.exe", "blizzard error.exe", "eadesktop.exe", "eabackgroundservice.exe", "ealauncher.exe",
        "origin.exe", "originwebhelperservice.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "epiconlineservices.exe",
        "riotclientservices.exe", "riotclientux.exe", "riotclientuxrender.exe", "riot client.exe",
        "leagueclient.exe", "leagueclientux.exe", "leagueclientuxrender.exe", "league of legends.exe",
        "valorant.exe", "valorant-win64-shipping.exe", "vgc.exe", "vgtray.exe",
        "faceit.exe", "faceitclient.exe", "faceitservice.exe", "esportal.exe", "gamersclub.exe", "gcclient.exe",
        "easyanticheat.exe", "easyanticheat_eos.exe", "easyanticheat_setup.exe", "beservice.exe", "beservice_x64.exe",
        "belauncher.exe", "xigncode.exe", "nprotect.exe", "gameguard.exe", "ucldr_battlegrounds_gl.exe", "tslgame.exe",
        "ubisoftconnect.exe", "upc.exe", "uplaywebcore.exe", "galaxyclient.exe", "gogclient.exe",
        "xboxpcapp.exe", "gamebar.exe", "gamebarftserver.exe", "xboxappservices.exe",
        "robloxplayerbeta.exe", "robloxplayerlauncher.exe", "robloxstudiobeta.exe", "minecraftlauncher.exe", "minecraft.windows.exe",
        "javaw.exe", "rockstarlauncher.exe", "launcher.exe", "socialclubhelper.exe", "playgtav.exe", "gta5.exe",
        "overwolf.exe", "overwolfbrowser.exe", "medal.exe", "hoyoplay.exe", "launcherhoyoplay.exe", "genshinimpact.exe",
        "yuanshen.exe", "starrail.exe", "zenlesszonezero.exe", "wargaminggamecenter.exe", "wgc.exe",
        "amazongames.exe", "amazon games ui.exe", "itch.exe", "playnite.desktopapp.exe", "playnite.fullscreenapp.exe",
        "bsglauncher.exe", "escapefromtarkov.exe", "fortniteclient-win64-shipping.exe", "fortnitelauncher.exe",
        "cs2.exe", "csgo.exe", "dota2.exe", "r5apex.exe", "r5apex_dx12.exe", "overwatch.exe", "rainbowsix.exe",
        "rainbowsix_be.exe", "cod.exe", "modernwarfare.exe", "blackops6.exe", "destiny2.exe", "rustclient.exe",
        "pubg.exe", "eldenring.exe", "start_protected_game.exe", "osu!.exe", "lutris.exe",
    ];
    L.contains(&exe)
}

fn jogos_caminho_de_jogo(caminho: &str) -> bool {
    const P: &[&str] = &[
        "\\steamapps\\", "\\steam\\", "\\riot games\\", "\\epic games\\", "\\ea games\\", "\\ea app\\", "\\electronic arts\\",
        "\\origin games\\", "\\battle.net\\", "\\blizzard", "\\ubisoft", "\\gog galaxy\\", "\\gog games\\", "\\xboxgames\\",
        "\\rockstar games\\", "\\easyanticheat", "\\battleye", "\\games\\", "\\jogos\\", "\\hoyoplay\\", "\\mihoyo\\",
        "\\genshin impact", "\\wargaming", "\\amazon games\\", "\\itch\\apps\\", "\\riot vanguard\\", "\\faceit",
        "\\battlestate games\\", "\\call of duty\\", "\\overwatch\\", "\\roblox\\", "\\.minecraft\\", "\\minecraft",
        "\\microsoft.gaming", "\\windowsapps\\microsoft.xbox", "\\playnite\\", "\\heroic\\",
    ];
    P.iter().any(|p| caminho.contains(p))
}

fn jogos_existe(f: &str) -> bool {
    unsafe { GetFileAttributesW(PCWSTR::from_raw(wide(f).as_ptr())) != INVALID_FILE_ATTRIBUTES }
}

fn jogos_marcas_de_jogo(pasta: &str) -> bool {
    const F: &[&str] = &[
        "UnityPlayer.dll", "GameAssembly.dll", "steam_api64.dll", "steam_api.dll", "steamclient64.dll",
        "EOSSDK-Win64-Shipping.dll", "EOSSDK-Win32-Shipping.dll", "galaxy64.dll", "Galaxy.dll", "BEClient_x64.dll",
        "BEClient.dll", "EasyAntiCheat", "BattlEye", "EasyAntiCheat_EOS_Setup.exe", "start_protected_game.exe",
        "discord_game_sdk.dll", "bink2w64.dll", "PhysX3_x64.dll", "PhysX_64.dll", "fmodstudio.dll", "fmod.dll",
        "amd_ags_x64.dll", "nvngx_dlss.dll", "sl.interposer.dll", "xess.dll", "libxess.dll",
    ];
    F.iter().any(|f| jogos_existe(&format!("{pasta}\\{f}")))
}

fn jogos_anti_cheat_ao_lado(pasta: &str) -> bool {
    ["BEClient_x64.dll", "BEClient.dll", "EasyAntiCheat", "BattlEye", "EasyAntiCheat_EOS_Setup.exe", "start_protected_game.exe"]
        .iter()
        .any(|f| jogos_existe(&format!("{pasta}\\{f}")))
}

fn jogos_programa_nao_jogo(caminho_original: &str) -> bool {
    let c = caminho_original.to_lowercase();
    let Some(barra) = c.rfind('\\') else { return false };
    let exe = &c[barra + 1..];
    let obs = (exe == "obs64.exe" || exe == "obs32.exe" || exe == "obs.exe")
        && (c.contains("\\bin\\64bit\\") || c.contains("\\bin\\32bit\\"))
        && jogos_existe(&format!("{}\\obs.dll", &caminho_original[..barra]));
    obs && !jogos_anti_cheat_ao_lado(&caminho_original[..barra])
}

fn jogos_programa_de_jogo(caminho_original: &str) -> bool {
    if jogos_programa_nao_jogo(caminho_original) {
        return false;
    }
    let c = caminho_original.to_lowercase();
    let Some(barra) = c.rfind('\\') else { return false };
    let exe = &c[barra + 1..];
    if jogos_exe_proibido(exe) || jogos_caminho_de_jogo(&c) {
        return true;
    }
    if c.contains("\\binaries\\win64\\") || c.contains("\\binaries\\win32\\") {
        return true;
    }
    if c.contains("-shipping.exe") || c.contains("_be.exe") || c.contains("_eac.exe") {
        return true;
    }
    jogos_marcas_de_jogo(&caminho_original[..barra])
}

fn jogos_programa_chromium(caminho_original: &str) -> bool {
    let c = caminho_original.to_lowercase();
    let Some(barra) = c.rfind('\\') else { return false };
    let exe = &c[barra + 1..];
    let pasta = &caminho_original[..barra];
    const NAVEGADORES: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "opera_gx.exe",
        "chromium.exe", "thorium.exe", "arc.exe", "yandex.exe", "browser.exe"];
    if NAVEGADORES.contains(&exe) {
        return true;
    }
    let mut marcas = 0;
    for f in ["resources.pak", "chrome_100_percent.pak", "icudtl.dat", "v8_context_snapshot.bin", "snapshot_blob.bin"] {
        if jogos_existe(&format!("{pasta}\\{f}")) {
            marcas += 1;
        }
    }
    marcas >= 2
}

// ---- state -----------------------------------------------------------------

#[derive(Clone, Default)]
struct Permissao {
    ok: bool,
    chromium: bool,
    nasc: u64,
    exe: String,
}

struct State {
    dll: HMODULE,
    proc_: HOOKPROC,
    mapa_h: HANDLE,
    mapa: *mut GanchoMapa,
    ev: HWINEVENTHOOK,
    ev_create: HWINEVENTHOOK,
    hooks: HashMap<u32, HHOOK>,
    hooks32: HashSet<u32>,
    nasc: HashMap<u32, u64>,
    proc_ok: HashMap<u32, Permissao>,
    extra: Vec<String>,
    cheio: bool,
    cheio32: bool,
    manter: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            dll: HMODULE::default(),
            proc_: None,
            mapa_h: HANDLE::default(),
            mapa: std::ptr::null_mut(),
            ev: HWINEVENTHOOK::default(),
            ev_create: HWINEVENTHOOK::default(),
            hooks: HashMap::new(),
            hooks32: HashSet::new(),
            nasc: HashMap::new(),
            proc_ok: HashMap::new(),
            extra: Vec::new(),
            cheio: false,
            cheio32: false,
            manter: false,
        }
    }
}

// `mapa` is a raw pointer to shared memory; the state is only touched
// from the shell UI thread and the WinEvent callbacks, and only ever
// behind the `STATE` mutex (see `crate::Shared`).
unsafe impl Send for State {}
unsafe impl Sync for State {}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::default()))
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    from_wide(&buf[..n as usize])
}

fn login_id() -> String {
    unsafe {
        let mut t = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() {
            return String::new();
        }
        let mut ts = TOKEN_STATISTICS::default();
        let mut got = 0u32;
        let ok = GetTokenInformation(
            t,
            TokenStatistics,
            Some(&mut ts as *mut TOKEN_STATISTICS as *mut std::ffi::c_void),
            std::mem::size_of::<TOKEN_STATISTICS>() as u32,
            &mut got,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(t);
        if !ok {
            return String::new();
        }
        format!("{:08x}{:08x}", ts.AuthenticationId.HighPart as u32, ts.AuthenticationId.LowPart)
    }
}

fn gancho_falhou(tid: u32, err: u32, onde: &str, b32: bool) {
    if err != 126 {
        log_line(&format!("janelas: gancho{} falhou {onde}, thread {tid} (erro {err})", if b32 { " de 32 bits" } else { "" }));
        return;
    }
    let mut st = state().lock().unwrap();
    let cheio = if b32 { &mut st.cheio32 } else { &mut st.cheio };
    if *cheio {
        return;
    }
    *cheio = true;
    drop(st);
    log_line(&format!("janelas: tabela de DLLs de gancho do Windows cheia (erro 126, thread {tid}{}): sem novas barras até sair e entrar no Windows",
        if b32 { ", carregadora de 32 bits" } else { "" }));
    let id = login_id();
    if !id.is_empty() && crate::shell::setting("aviso_ganchos", "") == id {
        return;
    }
    crate::shell::set_setting("aviso_ganchos", &id);
    crate::atualizacao::avisar("Barras de título do Mac", "As barras de título do Mac precisam que você saia e entre de novo no Windows para voltar a aparecer nos apps.");
}

fn nasc_thread(tid: u32) -> u64 {
    unsafe {
        let Ok(th) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, BOOL(0), tid) else { return 0 };
        let mut c = FILETIME::default();
        let mut e = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        let r = GetThreadTimes(th, &mut c, &mut e, &mut k, &mut u)
            .map(|_| ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
            .unwrap_or(0);
        let _ = windows::Win32::Foundation::CloseHandle(th);
        r
    }
}

fn ja_tem(st: &mut State, tid: u32) -> bool {
    if !st.hooks.contains_key(&tid) && !st.hooks32.contains(&tid) {
        return false;
    }
    let n = nasc_thread(tid);
    if let Some(&old) = st.nasc.get(&tid) {
        if old == n {
            return true;
        }
    }
    if let Some(h) = st.hooks.remove(&tid) {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    st.hooks32.remove(&tid);
    st.nasc.remove(&tid);
    false
}

fn load_list(f: &str, criar: bool, extra: &mut Vec<String>) {
    let Ok(txt) = std::fs::read_to_string(f) else {
        if criar {
            let _ = std::fs::write(f, "# Um programa por linha (nome do .exe ou parte do caminho). Estes nunca recebem a barra de título do Mac.\n");
        }
        return;
    };
    for line in txt.lines() {
        let s = line.trim_end();
        if !s.is_empty() && !s.starts_with('#') {
            extra.push(s.to_lowercase());
        }
    }
}

fn load_extra(st: &mut State) {
    st.extra.clear();
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_RoamingAppData, windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0), HANDLE::default()) else {
            return;
        };
        // The path length is unknown; read it as a null-terminated string.
        let mut len = 0usize;
        while *p.0.add(len) != 0 {
            len += 1;
        }
        let base = format!("{}\\Shell\\", from_wide(std::slice::from_raw_parts(p.0 as *const u16, len)));
        CoTaskMemFree(Some(p.0 as *const std::ffi::c_void));
        load_list(&format!("{base}janelas-excluidas.txt"), true, &mut st.extra);
        load_list(&format!("{base}jogos.txt"), false, &mut st.extra);
    }
}

fn tela_cheia_exclusiva() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(q) => matches!(q, windows::Win32::UI::Shell::QUNS_RUNNING_D3D_FULL_SCREEN | windows::Win32::UI::Shell::QUNS_BUSY | windows::Win32::UI::Shell::QUNS_PRESENTATION_MODE),
            Err(_) => false,
        }
    }
}

fn cobre_monitor(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(h, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST);
        let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO {
            cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
        };
        if !windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() {
            return false;
        }
        r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom
    }
}

fn elevado() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        unsafe {
            let mut t = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t).is_err() {
                return false;
            }
            let mut el = TOKEN_ELEVATION::default();
            let mut got = 0u32;
            let r = GetTokenInformation(
                t,
                TokenElevation,
                Some(&mut el as *mut TOKEN_ELEVATION as *mut std::ffi::c_void),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut got,
            )
            .is_ok()
                && el.TokenIsElevated != 0;
            let _ = windows::Win32::Foundation::CloseHandle(t);
            r
        }
    })
}

fn criacao(ph: HANDLE) -> u64 {
    unsafe {
        let mut c = FILETIME::default();
        let mut e = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        if GetProcessTimes(ph, &mut c, &mut e, &mut k, &mut u).is_ok() {
            ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64
        } else {
            0
        }
    }
}

fn allowed(st: &mut State, h: HWND, pid: u32, is32: &mut bool) -> Permissao {
    unsafe {
        let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, BOOL(0), pid) else {
            if !st.proc_ok.contains_key(&pid) {
                st.proc_ok.insert(pid, Permissao::default());
                log_line(&format!("janelas: processo {pid} fora (não deu para abrir: protegido ou de administrador)"));
            }
            return Permissao::default();
        };
        let mut wow = BOOL(0);
        let _ = IsWow64Process(ph, &mut wow);
        *is32 = wow.as_bool();
        let nasc = criacao(ph);
        if let Some(r) = st.proc_ok.get(&pid).cloned() {
            if r.nasc == nasc {
                let _ = windows::Win32::Foundation::CloseHandle(ph);
                let cls = class_of(h);
                if r.ok && jogos_classe_de_jogo(&cls) {
                    if let Some(p) = st.proc_ok.get_mut(&pid) {
                        p.ok = false;
                    }
                    log_line(&format!("janelas: {} fora (janela de jogo)", r.exe));
                    return Permissao::default();
                }
                return r;
            }
        }
        let mut path = [0u16; 260];
        let mut n = 260u32;
        let _ = QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR::from_raw(path.as_mut_ptr()), &mut n);
        let path_s = from_wide(&path[..n as usize]);
        let mut container = false;
        let mut admin = false;
        let mut tok = HANDLE::default();
        if OpenProcessToken(ph, TOKEN_QUERY, &mut tok).is_ok() {
            let mut v = 0u32;
            let mut got = 0u32;
            if GetTokenInformation(tok, TokenIsAppContainer, Some(&mut v as *mut u32 as *mut std::ffi::c_void), 4, &mut got).is_ok() {
                container = v != 0;
            }
            let mut el = TOKEN_ELEVATION::default();
            if GetTokenInformation(tok, TokenElevation, Some(&mut el as *mut TOKEN_ELEVATION as *mut std::ffi::c_void), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut got).is_ok() {
                admin = el.TokenIsElevated != 0 && !elevado();
            }
            let _ = windows::Win32::Foundation::CloseHandle(tok);
        } else if windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_ACCESS_DENIED && !elevado() {
            admin = true;
        }
        let _ = windows::Win32::Foundation::CloseHandle(ph);
        let full = path_s.to_lowercase();
        let exe = full.rfind('\\').map(|i| &full[i + 1..]).unwrap_or(&full).to_string();
        let mut r = Permissao { nasc, exe: exe.clone(), ..Default::default() };
        r.ok = !full.is_empty() && !container;
        let mut por = "";
        if full.contains("\\windowsapps\\") && (full.contains("microsoft.gaming") || full.contains("xbox")) {
            r.ok = false;
            por = "Xbox";
        }
        if EXCLUDED_EXE.contains(&exe.as_str()) {
            r.ok = false;
        }
        if exe.contains("c_theme") {
            r.ok = false;
        }
        if !jogos_programa_nao_jogo(&path_s) {
            for e in EXCLUDED_PATH {
                if full.contains(e) {
                    r.ok = false;
                }
            }
        }
        if r.ok && admin {
            r.ok = false;
            por = "aberto como administrador: o gancho de um Shell sem elevação não entra";
        }
        for e in &st.extra {
            if exe == *e || full.contains(e.as_str()) {
                r.ok = false;
                por = "lista do usuário";
            }
        }
        if r.ok && jogos_programa_de_jogo(&path_s) {
            r.ok = false;
            por = "marca de jogo";
        }
        let cls = class_of(h);
        if r.ok && jogos_classe_de_jogo(&cls) {
            r.ok = false;
            por = "janela de motor de jogo";
        }
        r.chromium = r.ok && jogos_programa_chromium(&path_s);
        let stl = GetWindowLongW(h, GWL_STYLE);
        if r.ok && !r.chromium && IsWindowVisible(h).as_bool() && (stl & WS_CAPTION.0 as i32) != WS_CAPTION.0 as i32 && cobre_monitor(h) {
            r.ok = false;
            por = "tela cheia sem borda";
        }
        st.proc_ok.insert(pid, r.clone());
        if r.ok {
            log_line(&format!("janelas: barra do Mac em {}{}", exe, if r.chromium { " (Chromium/Electron)" } else { "" }));
        } else if !por.is_empty() {
            log_line(&format!("janelas: {exe} fora ({por})"));
        }
        r
    }
}

fn candidate(h: HWND) -> i32 {
    unsafe {
        if !IsWindow(h).as_bool() || GetAncestor(h, GA_ROOT) != h || !IsWindowVisible(h).as_bool() {
            return 0;
        }
        let st = GetWindowLongW(h, GWL_STYLE);
        let ex = GetWindowLongW(h, GWL_EXSTYLE);
        if (st & WS_CHILD.0 as i32) != 0 || (ex & WS_EX_TOOLWINDOW.0 as i32) != 0 {
            return 0;
        }
        let mut wr = RECT::default();
        let _ = GetWindowRect(h, &mut wr);
        let mut c = POINT::default();
        let _ = ClientToScreen(h, &mut c);
        if (st & WS_CAPTION.0 as i32) == WS_CAPTION.0 as i32 && c.y - wr.top >= 18 {
            return 1;
        }
        let cls = class_of(h);
        if cls != "Chrome_WidgetWin_1" {
            return 0;
        }
        if (st & WS_THICKFRAME.0 as i32) != 0 && (st & WS_MAXIMIZEBOX.0 as i32) != 0 && (ex & WS_EX_NOACTIVATE.0 as i32) == 0
            && wr.right - wr.left >= 300 && wr.bottom - wr.top >= 200
        {
            return 2;
        }
        0
    }
}

fn hook_thread(st: &mut State, h: HWND, tid: u32) -> Option<u32> {
    if let Some(proc_) = st.proc_ {
        let hk = unsafe { SetWindowsHookExW(WH_GETMESSAGE, Some(proc_), st.dll, tid) };
        match hk {
            Ok(hk) => {
                st.hooks.insert(tid, hk);
                st.nasc.insert(tid, nasc_thread(tid));
                unsafe {
                    let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
                }
                None
            }
            Err(e) => Some(e.code().0 as u32),
        }
    } else {
        None
    }
}

fn consider(h: HWND) {
    let mut st = state().lock().unwrap();
    let tipo = if st.proc_.is_some() { candidate(h) } else { 0 };
    if tipo == 0 {
        return;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if tid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return;
    }
    if ja_tem(&mut st, tid) {
        unsafe {
            let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
        }
        return;
    }
    if tela_cheia_exclusiva() || st.cheio {
        return;
    }
    let mut is32 = false;
    let pm = allowed(&mut st, h, pid, &mut is32);
    if !pm.ok || (tipo == 2 && !pm.chromium) {
        return;
    }
    if is32 {
        let host = unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), PCWSTR::from_raw(wide("MacJanela32Host").as_ptr()), PCWSTR::null()) };
        let Ok(host) = host else { return };
        if host == HWND::default() || st.cheio32 {
            return;
        }
        let mut r: usize = 0;
        let ok = unsafe { SendMessageTimeoutW(host, HOST_HOOK, WPARAM(tid as usize), LPARAM(h.0 as isize), SMTO_ABORTIFHUNG, 200, Some(&mut r)) };
        if ok.0 == 0 {
            return;
        }
        if r != 0 {
            let code = r as u32;
            drop(st);
            gancho_falhou(tid, code, "ao mostrar", true);
            return;
        }
        st.hooks32.insert(tid);
        st.nasc.insert(tid, nasc_thread(tid));
        return;
    }
    let err = hook_thread(&mut st, h, tid);
    if let Some(code) = err {
        drop(st);
        gancho_falhou(tid, code, "ao mostrar", false);
    }
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object == 0 && h != HWND::default() {
        consider(h);
    }
}

unsafe extern "system" fn on_create(
    _hook: HWINEVENTHOOK,
    _event: u32,
    h: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if id_object != 0 || h == HWND::default() {
        return;
    }
    let mut st = state().lock().unwrap();
    if st.proc_.is_none() || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return;
    }
    let stl = unsafe { GetWindowLongW(h, GWL_STYLE) };
    let ex = unsafe { GetWindowLongW(h, GWL_EXSTYLE) };
    if (stl & WS_CHILD.0 as i32) != 0 || (ex & (WS_EX_TOOLWINDOW.0 as i32 | WS_EX_NOACTIVATE.0 as i32)) != 0
        || !((stl & WS_CAPTION.0 as i32) == WS_CAPTION.0 as i32 || (stl & WS_THICKFRAME.0 as i32) != 0)
    {
        return;
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if tid == 0 || pid == unsafe { GetCurrentProcessId() } || ja_tem(&mut st, tid) {
        return;
    }
    if tela_cheia_exclusiva() || st.cheio {
        return;
    }
    let cls = class_of(h);
    let propria = (stl & WS_CAPTION.0 as i32) != WS_CAPTION.0 as i32;
    if propria && cls != "Chrome_WidgetWin_1" {
        return;
    }
    let mut is32 = false;
    let pm = allowed(&mut st, h, pid, &mut is32);
    if !pm.ok || (propria && !pm.chromium) {
        return;
    }
    if is32 {
        let host = unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), PCWSTR::from_raw(wide("MacJanela32Host").as_ptr()), PCWSTR::null()) };
        let Ok(host) = host else { return };
        if host == HWND::default() || st.cheio32 {
            return;
        }
        let mut r: usize = 0;
        let ok = unsafe { SendMessageTimeoutW(host, HOST_HOOK, WPARAM(tid as usize), LPARAM(h.0 as isize), SMTO_ABORTIFHUNG, 200, Some(&mut r)) };
        if ok.0 == 0 {
            return;
        }
        if r != 0 {
            let code = r as u32;
            drop(st);
            gancho_falhou(tid, code, "na criação", true);
            return;
        }
        st.hooks32.insert(tid);
        st.nasc.insert(tid, nasc_thread(tid));
        return;
    }
    let err = hook_thread(&mut st, h, tid);
    if let Some(code) = err {
        drop(st);
        gancho_falhou(tid, code, "na criação", false);
    }
}

fn copia_por_conteudo(file: &str, prefix: &str) -> String {
    let dir = crate::shell::dir();
    let copies = format!("{dir}\\obj\\mj");
    let _ = unsafe { CreateDirectoryW(PCWSTR::from_raw(wide(&format!("{dir}\\obj")).as_ptr()), None) };
    let _ = unsafe { CreateDirectoryW(PCWSTR::from_raw(wide(&copies).as_ptr()), None) };
    let src = format!("{dir}\\{file}");
    let Ok(f) = (unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide(&src).as_ptr()),
            windows::Win32::Foundation::GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    }) else {
        return String::new();
    };
    let mut hsh: u64 = 1469598103934665603;
    let mut buf = [0u8; 65536];
    loop {
        let mut n = 0u32;
        let ok = unsafe { ReadFile(f, Some(&mut buf), Some(&mut n as *mut u32), None) };
        if ok.is_err() || n == 0 {
            break;
        }
        for i in 0..n as usize {
            hsh ^= buf[i] as u64;
            hsh = hsh.wrapping_mul(1099511628211);
        }
    }
    unsafe {
        let _ = windows::Win32::Foundation::CloseHandle(f);
    }
    let name = format!("{prefix}-{hsh:016x}.dll");
    let copy = format!("{copies}\\{name}");
    if unsafe { GetFileAttributesW(PCWSTR::from_raw(wide(&copy).as_ptr())) } == INVALID_FILE_ATTRIBUTES {
        if unsafe { CopyFileW(PCWSTR::from_raw(wide(&src).as_ptr()), PCWSTR::from_raw(wide(&copy).as_ptr()), BOOL(1)) }.is_err() {
            return String::new();
        }
    }
    copy
}

fn own_copy(file: &str, prefix: &str) -> String {
    let dir = crate::shell::dir();
    let copies = format!("{dir}\\obj\\mj");
    let _ = unsafe { CreateDirectoryW(PCWSTR::from_raw(wide(&format!("{dir}\\obj")).as_ptr()), None) };
    let _ = unsafe { CreateDirectoryW(PCWSTR::from_raw(wide(&copies).as_ptr()), None) };
    let src = format!("{dir}\\{file}");
    let mut fa = WIN32_FILE_ATTRIBUTE_DATA::default();
    if unsafe { GetFileAttributesExW(PCWSTR::from_raw(wide(&src).as_ptr()), windows::Win32::Storage::FileSystem::GetFileExInfoStandard, &mut fa as *mut _ as *mut std::ffi::c_void) }.is_err() {
        return String::new();
    }
    let name = format!("{prefix}-{:08x}{:08x}.dll", fa.ftLastWriteTime.dwHighDateTime, fa.ftLastWriteTime.dwLowDateTime);
    let pattern = format!("{copies}\\{prefix}-*.dll");
    let mut fd = WIN32_FIND_DATAW::default();
    let Ok(f) = (unsafe { FindFirstFileW(PCWSTR::from_raw(wide(&pattern).as_ptr()), &mut fd) }) else {
        let copy = format!("{copies}\\{name}");
        if unsafe { GetFileAttributesW(PCWSTR::from_raw(wide(&copy).as_ptr())) } == INVALID_FILE_ATTRIBUTES {
            if unsafe { CopyFileW(PCWSTR::from_raw(wide(&src).as_ptr()), PCWSTR::from_raw(wide(&copy).as_ptr()), BOOL(1)) }.is_err() {
                return String::new();
            }
        }
        return copy;
    };
    loop {
        let cur = from_wide(&fd.cFileName);
        if !cur.eq_ignore_ascii_case(&name) {
            let _ = std::fs::remove_file(format!("{copies}\\{cur}"));
        }
        match unsafe { FindNextFileW(f, &mut fd) } {
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    unsafe {
        let _ = FindClose(f);
    }
    let copy = format!("{copies}\\{name}");
    if unsafe { GetFileAttributesW(PCWSTR::from_raw(wide(&copy).as_ptr())) } == INVALID_FILE_ATTRIBUTES {
        if unsafe { CopyFileW(PCWSTR::from_raw(wide(&src).as_ptr()), PCWSTR::from_raw(wide(&copy).as_ptr()), BOOL(1)) }.is_err() {
            return String::new();
        }
    }
    copy
}

/// `janelas::Start()` — load the title-bar DLL and hook other apps.
pub fn start() {
    {
        let st = state().lock().unwrap();
        if st.dll != HMODULE::default() {
            return;
        }
    }
    let only = unsafe { FindWindowW(PCWSTR::from_raw(wide("C_ThemeBarrasDeTitulo").as_ptr()), PCWSTR::null()) }.unwrap_or_default();
    if only != HWND::default() {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(only, Some(&mut pid));
        }
        if pid != unsafe { GetCurrentProcessId() } {
            let ph = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, BOOL(0), pid) };
            unsafe {
                let _ = PostMessageW(only, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            if let Ok(ph) = ph {
                unsafe {
                    let _ = WaitForSingleObject(ph, 3000);
                    let _ = windows::Win32::Foundation::CloseHandle(ph);
                }
            }
            log_line("janelas: C_ThemeTitleBars fechado (o Shell assume as barras)");
        }
    }
    let undo = unsafe { RegisterWindowMessageW(PCWSTR::from_raw(wide("MacJanelaDesfazer").as_ptr())) };
    if crate::shell::setting("janelas_mac", "1") != "1" {
        let data = undo as isize;
        unsafe {
            let _ = EnumWindows(Some(undo_cb), LPARAM(data));
        }
        return;
    }
    let copy = own_copy(crate::shell::nomes::DLL_WINDOW, "C_ThemeWindow");
    if copy.is_empty() {
        log_line(&format!("janelas: não deu para copiar {}", crate::shell::nomes::DLL_WINDOW));
        return;
    }
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let wow = format!("{sysroot}\\SysWOW64");
    let tem32 = std::path::Path::new(&format!("{wow}\\rundll32.exe")).exists();
    let copy32 = if tem32 { own_copy(crate::shell::nomes::DLL_WINDOW32, "C_ThemeWindow32") } else { String::new() };
    let gancho = copia_por_conteudo(crate::shell::nomes::DLL_GANCHO, "C_ThemeGancho");
    let gancho32 = if tem32 { copia_por_conteudo(crate::shell::nomes::DLL_GANCHO32, "C_ThemeGancho32") } else { String::new() };
    let mut st = state().lock().unwrap();
    if st.mapa_h == HANDLE::default() {
        let mapa_h = unsafe {
            CreateFileMappingW(
                windows::Win32::Foundation::INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                std::mem::size_of::<GanchoMapa>() as u32,
                PCWSTR::from_raw(wide(GANCHO_MAPA).as_ptr()),
            )
        };
        if let Ok(mapa_h) = mapa_h {
            st.mapa_h = mapa_h;
            let view = unsafe { MapViewOfFile(mapa_h, FILE_MAP_WRITE, 0, 0, std::mem::size_of::<GanchoMapa>()) };
            if !view.Value.is_null() {
                st.mapa = view.Value as *mut GanchoMapa;
            }
        }
    }
    if !st.mapa.is_null() && !gancho.is_empty() {
        unsafe {
            let m = &mut *st.mapa;
            m.tamanho = std::mem::size_of::<GanchoMapa>() as u32;
            let real64: Vec<u16> = wide(&copy);
            let real32: Vec<u16> = wide(&copy32);
            let gancho32w: Vec<u16> = wide(&gancho32);
            m.real64[..real64.len().min(519)].copy_from_slice(&real64[..real64.len().min(519)]);
            m.real32[..real32.len().min(519)].copy_from_slice(&real32[..real32.len().min(519)]);
            m.gancho32[..gancho32w.len().min(519)].copy_from_slice(&gancho32w[..gancho32w.len().min(519)]);
            std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
            let mut gen = m.gen + 1;
            if gen == 0 {
                gen = 1;
            }
            m.gen = gen;
        }
        let dll = unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(PCWSTR::from_raw(wide(&gancho).as_ptr())) };
        if let Ok(dll) = dll {
            st.dll = dll;
            let proc_ = unsafe { windows::Win32::System::LibraryLoader::GetProcAddress(dll, PCSTR(b"GetMsgProc\0".as_ptr())) };
            st.proc_ = proc_.map(|f| unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>(f) });
            if st.proc_.is_some() {
                let gancho_name = gancho.rfind('\\').map(|i| &gancho[i + 1..]).unwrap_or(&gancho);
                let copy_name = copy.rfind('\\').map(|i| &copy[i + 1..]).unwrap_or(&copy);
                log_line(&format!("janelas: gancho pela carregadora {gancho_name} (barras: {copy_name})"));
            }
        }
    }
    if st.proc_.is_none() {
        let dll = unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(PCWSTR::from_raw(wide(&copy).as_ptr())) };
        if let Ok(dll) = dll {
            st.dll = dll;
            let proc_ = unsafe { windows::Win32::System::LibraryLoader::GetProcAddress(dll, PCSTR(b"GetMsgProc\0".as_ptr())) };
            st.proc_ = proc_.map(|f| unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT>(f) });
            if !st.mapa.is_null() {
                unsafe {
                    let m = &mut *st.mapa;
                    m.real64[0] = 0;
                    m.gancho32[0] = 0;
                    m.gen = m.gen.wrapping_add(1);
                }
            }
            log_line(&format!("janelas: sem a carregadora {}: gancho direto (cada versão nova gasta um lugar da tabela)", crate::shell::nomes::DLL_GANCHO));
        }
    }
    if st.proc_.is_none() {
        log_line(&format!("janelas: {} não encontrada", crate::shell::nomes::DLL_WINDOW));
        return;
    }
    load_extra(&mut st);
    let copy32_clone = copy32.clone();
    let wow_clone = wow.clone();
    if tem32 && !copy32_clone.is_empty() {
        let host_exists = unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), PCWSTR::from_raw(wide("MacJanela32Host").as_ptr()), PCWSTR::null()) };
        if host_exists.map(|h| h == HWND::default()).unwrap_or(true) {
            std::thread::spawn(move || {
                let cmd = format!("\"{wow_clone}\\rundll32.exe\" \"{copy32_clone}\",C_ThemeHost");
                let mut cmd_w = wide(&cmd);
                let mut si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
                let mut pi = PROCESS_INFORMATION::default();
                let ok = unsafe {
                    CreateProcessW(
                        PCWSTR::null(),
                        PWSTR(cmd_w.as_mut_ptr()),
                        None,
                        None,
                        BOOL(0),
                        windows::Win32::System::Threading::PROCESS_CREATION_FLAGS(0),
                        None,
                        PCWSTR::null(),
                        &mut si,
                        &mut pi,
                    )
                };
                if ok.is_err() {
                    return;
                }
                unsafe {
                    let _ = WaitForInputIdle(pi.hProcess, 5000);
                    let _ = windows::Win32::Foundation::CloseHandle(pi.hProcess);
                    let _ = windows::Win32::Foundation::CloseHandle(pi.hThread);
                }
                crate::shell::na_interface(Box::new(|| {
                    let _ = unsafe { EnumWindows(Some(consider_cb), LPARAM(0)) };
                }));
            });
        }
    }
    st.ev = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            HMODULE::default(),
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    st.ev_create = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_CREATE,
            HMODULE::default(),
            Some(on_create),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    drop(st);
    unsafe {
        let _ = EnumWindows(Some(consider_cb), LPARAM(0));
    }
}

unsafe extern "system" fn consider_cb(h: HWND, _l: LPARAM) -> BOOL {
    consider(h);
    BOOL(1)
}

unsafe extern "system" fn undo_cb(h: HWND, l: LPARAM) -> BOOL {
    let undo = l.0 as u32;
    unsafe {
        if GetPropW(h, PCWSTR::from_raw(wide("MacJanela").as_ptr())) != HANDLE::default()
            || GetPropW(h, PCWSTR::from_raw(wide("MacJanelaLeve").as_ptr())) != HANDLE::default()
        {
            let _ = PostMessageW(h, undo, WPARAM(0), LPARAM(0));
        }
    }
    BOOL(1)
}

/// `janelas::Foreground(h)` — consider `h` for a Mac title bar now.
pub fn foreground(h: HWND) {
    consider(h);
}

/// `janelas::ManterAoReiniciar()` — keep the bars when restarting.
pub fn manter_ao_reiniciar() {
    state().lock().unwrap().manter = true;
}

/// `janelas::Stop()` — unhook everything (and undo the bars unless
/// restarting).
pub fn stop() {
    let mut st = state().lock().unwrap();
    if st.dll == HMODULE::default() {
        return;
    }
    if st.ev != HWINEVENTHOOK::default() {
        unsafe {
            let _ = UnhookWinEvent(st.ev);
        }
        st.ev = HWINEVENTHOOK::default();
    }
    if st.ev_create != HWINEVENTHOOK::default() {
        unsafe {
            let _ = UnhookWinEvent(st.ev_create);
        }
        st.ev_create = HWINEVENTHOOK::default();
    }
    if st.manter {
        log_line("janelas: reiniciando: as janelas ficam com a barra do Mac (o Shell novo assume)");
        for (_, hk) in st.hooks.drain() {
            unsafe {
                let _ = UnhookWindowsHookEx(hk);
            }
        }
        st.hooks32.clear();
        let host = unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), PCWSTR::from_raw(wide("MacJanela32Host").as_ptr()), PCWSTR::null()) };
        if let Ok(host) = host {
            if host != HWND::default() {
                unsafe {
                    let _ = PostMessageW(host, HOST_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
        st.proc_ = None;
        st.dll = HMODULE::default();
        return;
    }
    let undo = unsafe { RegisterWindowMessageW(PCWSTR::from_raw(wide("MacJanelaDesfazer").as_ptr())) };
    unsafe {
        let _ = EnumWindows(Some(undo_cb), LPARAM(undo as isize));
    }
    for (_, hk) in st.hooks.drain() {
        unsafe {
            let _ = UnhookWindowsHookEx(hk);
        }
    }
    st.hooks32.clear();
    st.nasc.clear();
    let host = unsafe { FindWindowExW(HWND_MESSAGE, HWND::default(), PCWSTR::from_raw(wide("MacJanela32Host").as_ptr()), PCWSTR::null()) };
    if let Ok(host) = host {
        if host != HWND::default() {
            unsafe {
                let _ = PostMessageW(host, HOST_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
    st.proc_ = None;
    st.dll = HMODULE::default();
}

/// Unused-import guard.
#[allow(unused_imports)]
pub use windows::Win32::System::Registry::RegOpenKeyExW as _UnusedReg;
pub use windows::Win32::Foundation::LRESULT as _UnusedLresult;
pub use windows::Win32::Storage::FileSystem::CREATE_NEW as _UnusedCreateNew;
pub use windows::Win32::System::Threading::GetCurrentThreadId as _UnusedTid;
pub use windows::Win32::Security::TOKEN_ACCESS_MASK as _UnusedTokMask;
