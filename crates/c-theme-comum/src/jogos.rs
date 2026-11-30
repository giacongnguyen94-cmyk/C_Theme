//! Deteção de jogos — porte de `src/comum/jogos.h`.
//!
//! As listas (executáveis, caminhos, classes de janela, marcadores de
//! ficheiro) e as comparações de strings são lógica pura. A única
//! dependência do sistema é `Existe` (ficheiro existe): no Windows usa
//! `GetFileAttributesW`; noutros alvos usa `std::path::Path::exists`
//! (só para os testes — os caminhos do C++ são caminhos Windows).
//! As funções que dependem de `Existe` têm variantes `*_com` que recebem
//! a função de existência, usadas pelos testes e pelas funções públicas.

/// `Minusculo(s)` — minúsculas (o C++ usava `towlower` por `wchar_t`).
pub fn minusculo(s: &str) -> String {
    s.to_lowercase()
}

/// Executáveis de launchers/anti-cheat que nunca são "o jogo em si"
/// (`ExeProibido`) — comparação exata, já em minúsculas.
pub const EXE_PROIBIDO: &[&str] = &[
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

/// `ExeProibido(exe)` — `exe` já em minúsculas.
pub fn exe_proibido(exe: &str) -> bool {
    EXE_PROIBIDO.contains(&exe)
}

/// Padrões de caminho de loja/jogo (`CaminhoDeJogo`) — substring.
pub const CAMINHOS_DE_JOGO: &[&str] = &[
    "\\steamapps\\", "\\steam\\", "\\riot games\\", "\\epic games\\", "\\ea games\\", "\\ea app\\", "\\electronic arts\\",
    "\\origin games\\", "\\battle.net\\", "\\blizzard", "\\ubisoft", "\\gog galaxy\\", "\\gog games\\", "\\xboxgames\\",
    "\\rockstar games\\", "\\easyanticheat", "\\battleye", "\\games\\", "\\jogos\\", "\\hoyoplay\\", "\\mihoyo\\",
    "\\genshin impact", "\\wargaming", "\\amazon games\\", "\\itch\\apps\\", "\\riot vanguard\\", "\\faceit",
    "\\battlestate games\\", "\\call of duty\\", "\\overwatch\\", "\\roblox\\", "\\.minecraft\\", "\\minecraft",
    "\\microsoft.gaming", "\\windowsapps\\microsoft.xbox", "\\playnite\\", "\\heroic\\",
];

/// `CaminhoDeJogo(caminho)` — `caminho` já em minúsculas.
pub fn caminho_de_jogo(caminho: &str) -> bool {
    CAMINHOS_DE_JOGO.iter().any(|p| caminho.contains(p))
}

/// Classes de janela de motores de jogo (`ClasseDeJogo`) — exato.
pub const CLASSES_DE_JOGO: &[&str] = &[
    "UnrealWindow", "UnityWndClass", "SDL_app", "GLFW30", "Valve001", "CryENGINE",
    "RiotWindowClass", "LWJGL", "SFML_Window", "OgreD3D11Wnd", "TankWindowClass", "Godot_Engine",
    "GodotWindow", "raylib", "GameMaker", "YYGameMakerYY", "OsuWindow", "Respawn001", "Tarkov",
];

/// `ClasseDeJogo(cls)` — comparação exata (sensível a maiúsculas,
/// como o `wcscmp` do C++).
pub fn classe_de_jogo(cls: &str) -> bool {
    CLASSES_DE_JOGO.contains(&cls)
}

/// `Existe(f)` — o ficheiro existe?
#[cfg(windows)]
pub fn existe(f: &str) -> bool {
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    use windows::core::PCWSTR;
    let wide: Vec<u16> = f.encode_utf16().chain([0]).collect();
    unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) != INVALID_FILE_ATTRIBUTES }
}

/// Fora do Windows: `Path::exists` (os caminhos do C++ são Windows, por
/// isso isto só serve para os testes com caminhos do host).
#[cfg(not(windows))]
pub fn existe(f: &str) -> bool {
    std::path::Path::new(f).exists()
}

/// Ficheiros/pastas que marcam uma pasta como sendo de um jogo
/// (`MarcasDeJogo`).
pub const MARCAS_DE_JOGO: &[&str] = &[
    "UnityPlayer.dll", "GameAssembly.dll", "steam_api64.dll", "steam_api.dll", "steamclient64.dll",
    "EOSSDK-Win64-Shipping.dll", "EOSSDK-Win32-Shipping.dll", "galaxy64.dll", "Galaxy.dll", "BEClient_x64.dll",
    "BEClient.dll", "EasyAntiCheat", "BattlEye", "EasyAntiCheat_EOS_Setup.exe", "start_protected_game.exe",
    "discord_game_sdk.dll", "bink2w64.dll", "PhysX3_x64.dll", "PhysX_64.dll", "fmodstudio.dll", "fmod.dll",
    "amd_ags_x64.dll", "nvngx_dlss.dll", "sl.interposer.dll", "xess.dll", "libxess.dll",
];

/// Ficheiros de anti-cheat (`AntiCheatAoLado`).
pub const ANTI_CHEAT: &[&str] = &[
    "BEClient_x64.dll", "BEClient.dll", "EasyAntiCheat", "BattlEye", "EasyAntiCheat_EOS_Setup.exe",
    "start_protected_game.exe",
];

fn existe_na_pasta(pasta: &str, nome: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    existe(&format!("{pasta}\\{nome}"))
}

/// `MarcasDeJogo(pasta)` com a função de existência injetada.
pub fn marcas_de_jogo_com(pasta: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    MARCAS_DE_JOGO
        .iter()
        .any(|f| existe_na_pasta(pasta, f, existe))
}

/// `MarcasDeJogo(pasta)`.
pub fn marcas_de_jogo(pasta: &str) -> bool {
    marcas_de_jogo_com(pasta, &existe)
}

/// `AntiCheatAoLado(pasta)` com a função de existência injetada.
pub fn anti_cheat_ao_lado_com(pasta: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    ANTI_CHEAT
        .iter()
        .any(|f| existe_na_pasta(pasta, f, existe))
}

/// `AntiCheatAoLado(pasta)`.
pub fn anti_cheat_ao_lado(pasta: &str) -> bool {
    anti_cheat_ao_lado_com(pasta, &existe)
}

/// `ProgramaNaoJogo(caminho)` com a função de existência injetada:
/// o OBS (`obs64.exe`/`obs32.exe`/`obs.exe` em `bin\64bit` ou
/// `bin\32bit`, com `obs.dll` ao lado) não é jogo — salvo se houver
/// anti-cheat ao lado.
pub fn programa_nao_jogo_com(caminho_original: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    let c = minusculo(caminho_original);
    let Some(barra) = c.rfind('\\') else {
        return false;
    };
    let exe = &c[barra + 1..];
    let pasta = &caminho_original[..barra];
    let obs = (exe == "obs64.exe" || exe == "obs32.exe" || exe == "obs.exe")
        && (c.contains("\\bin\\64bit\\") || c.contains("\\bin\\32bit\\"))
        && existe(&format!("{pasta}\\obs.dll"));
    obs && !anti_cheat_ao_lado_com(pasta, existe)
}

/// `ProgramaNaoJogo(caminho)`.
pub fn programa_nao_jogo(caminho_original: &str) -> bool {
    programa_nao_jogo_com(caminho_original, &existe)
}

/// `ProgramaDeJogo(caminho)` com a função de existência injetada.
pub fn programa_de_jogo_com(caminho_original: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    if programa_nao_jogo_com(caminho_original, existe) {
        return false;
    }
    let c = minusculo(caminho_original);
    let Some(barra) = c.rfind('\\') else {
        return false;
    };
    let exe = &c[barra + 1..];
    if exe_proibido(exe) || caminho_de_jogo(&c) {
        return true;
    }
    if c.contains("\\binaries\\win64\\") || c.contains("\\binaries\\win32\\") {
        return true;
    }
    if c.contains("-shipping.exe") || c.contains("_be.exe") || c.contains("_eac.exe") {
        return true;
    }
    marcas_de_jogo_com(&caminho_original[..barra], existe)
}

/// `ProgramaDeJogo(caminho)`.
pub fn programa_de_jogo(caminho_original: &str) -> bool {
    programa_de_jogo_com(caminho_original, &existe)
}

/// Executáveis de navegadores Chromium (`ProgramaChromium`).
pub const NAVEGADORES: &[&str] = &[
    "chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "opera_gx.exe",
    "chromium.exe", "thorium.exe", "arc.exe", "yandex.exe", "browser.exe",
];

/// Marcadores Chromium na pasta (precisos ≥ 2).
pub const MARCAS_CHROMIUM: &[&str] = &[
    "resources.pak", "chrome_100_percent.pak", "icudtl.dat", "v8_context_snapshot.bin", "snapshot_blob.bin",
];

/// `ProgramaChromium(caminho)` com a função de existência injetada.
pub fn programa_chromium_com(caminho_original: &str, existe: &dyn Fn(&str) -> bool) -> bool {
    let c = minusculo(caminho_original);
    let Some(barra) = c.rfind('\\') else {
        return false;
    };
    let exe = &c[barra + 1..];
    let pasta = &caminho_original[..barra];
    if NAVEGADORES.contains(&exe) {
        return true;
    }
    let marcas = MARCAS_CHROMIUM
        .iter()
        .filter(|f| existe_na_pasta(pasta, f, existe))
        .count();
    marcas >= 2
}

/// `ProgramaChromium(caminho)`.
pub fn programa_chromium(caminho_original: &str) -> bool {
    programa_chromium_com(caminho_original, &existe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn existe_set(fs: HashSet<String>) -> impl Fn(&str) -> bool {
        move |p: &str| fs.contains(p)
    }

    #[test]
    fn exe_proibido_basico() {
        assert!(exe_proibido("steam.exe"));
        assert!(exe_proibido("cs2.exe"));
        assert!(exe_proibido("valorant-win64-shipping.exe"));
        assert!(exe_proibido("blizzard error.exe"));
        assert!(!exe_proibido("notepad.exe"));
        assert!(!exe_proibido("Steam.exe")); // a lista é minúscula; o C++ compara já minúsculo
        assert_eq!(EXE_PROIBIDO.len(), 103);
    }

    #[test]
    fn caminho_e_classe() {
        assert!(caminho_de_jogo("c:\\program files\\steam\\steamapps\\common\\x\\game.exe"));
        assert!(caminho_de_jogo("d:\\jogos\\x.exe"));
        assert!(caminho_de_jogo("c:\\xboxgames\\halo\\x.exe"));
        assert!(!caminho_de_jogo("c:\\windows\\system32\\notepad.exe"));
        assert!(classe_de_jogo("UnityWndClass"));
        assert!(classe_de_jogo("UnrealWindow"));
        assert!(!classe_de_jogo("unitywndclass"));
        assert!(!classe_de_jogo("Notepad"));
    }

    #[test]
    fn programa_de_jogo_regras() {
        let nenhum = existe_set(HashSet::new());
        // Launcher proibido.
        assert!(programa_de_jogo_com("C:\\Program Files\\Steam\\steam.exe", &nenhum));
        // Caminho de jogo.
        assert!(programa_de_jogo_com("D:\\SteamLibrary\\steamapps\\common\\Game\\game.exe", &nenhum));
        // Binaries win64.
        assert!(programa_de_jogo_com("C:\\Game\\Binaries\\Win64\\ShooterGame.exe", &nenhum));
        // Sufixo -shipping.
        assert!(programa_de_jogo_com("C:\\Game\\ShooterGame-Shipping.exe", &nenhum));
        // Sufixo _be (BattlEye).
        assert!(programa_de_jogo_com("C:\\Game\\RainbowSix_BE.exe", &nenhum));
        // Nada disto: não é jogo.
        assert!(!programa_de_jogo_com("C:\\Windows\\notepad.exe", &nenhum));
        assert!(!programa_de_jogo_com("notepad.exe", &nenhum)); // sem barra
        // Marcador na pasta: UnityPlayer.dll.
        let fs: HashSet<String> =
            ["C:\\Game\\UnityPlayer.dll".to_string()].into_iter().collect();
        assert!(programa_de_jogo_com("C:\\Game\\MyGame.exe", &existe_set(fs)));
    }

    #[test]
    fn obs_nao_e_jogo() {
        // OBS com obs.dll ao lado: não é jogo.
        let fs: HashSet<String> = ["C:\\OBS\\bin\\64bit\\obs.dll".to_string()].into_iter().collect();
        assert!(programa_nao_jogo_com("C:\\OBS\\bin\\64bit\\obs64.exe", &existe_set(fs.clone())));
        assert!(!programa_de_jogo_com("C:\\OBS\\bin\\64bit\\obs64.exe", &existe_set(fs)));
        // OBS com anti-cheat ao lado: já não é "não-jogo".
        let fs2: HashSet<String> = [
            "C:\\OBS\\bin\\64bit\\obs.dll".to_string(),
            "C:\\OBS\\bin\\64bit\\BEClient_x64.dll".to_string(),
        ]
        .into_iter()
        .collect();
        assert!(!programa_nao_jogo_com("C:\\OBS\\bin\\64bit\\obs64.exe", &existe_set(fs2)));
        // OBS sem obs.dll: não é o caso especial.
        let nenhum = existe_set(HashSet::new());
        assert!(!programa_nao_jogo_com("C:\\OBS\\bin\\64bit\\obs64.exe", &nenhum));
    }

    #[test]
    fn chromium() {
        let nenhum = existe_set(HashSet::new());
        assert!(programa_chromium_com("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", &nenhum));
        assert!(programa_chromium_com("C:\\X\\msedge.exe", &nenhum));
        assert!(!programa_chromium_com("C:\\X\\notepad.exe", &nenhum));
        // 2 marcadores na pasta bastam.
        let fs: HashSet<String> = [
            "C:\\App\\resources.pak".to_string(),
            "C:\\App\\icudtl.dat".to_string(),
        ]
        .into_iter()
        .collect();
        assert!(programa_chromium_com("C:\\App\\app.exe", &existe_set(fs)));
        // Só 1 marcador não basta.
        let fs: HashSet<String> = ["C:\\App\\resources.pak".to_string()].into_iter().collect();
        assert!(!programa_chromium_com("C:\\App\\app.exe", &existe_set(fs)));
    }

    #[test]
    fn marcas_e_anticheat() {
        let fs: HashSet<String> = ["C:\\G\\steam_api64.dll".to_string()].into_iter().collect();
        assert!(marcas_de_jogo_com("C:\\G", &existe_set(fs.clone())));
        assert!(!anti_cheat_ao_lado_com("C:\\G", &existe_set(fs)));
        let fs2: HashSet<String> = ["C:\\G\\BattlEye".to_string()].into_iter().collect();
        assert!(anti_cheat_ao_lado_com("C:\\G", &existe_set(fs2)));
    }
}
