//! Nomes dos executáveis e DLLs do C_Theme — porte de `src/comum/nomes.h`
//! (macros `EXE_*` / `DLL_*`).
//!
//! Lógica pura: só constantes. O C++ usava `wchar_t*`; aqui são `&str`
//! (UTF-8) — os nomes são todos ASCII, por isso a conversão é exata.

/// `EXE_SHELL`
pub const EXE_SHELL: &str = "C_ThemeShell.exe";
/// `EXE_FINDER`
pub const EXE_FINDER: &str = "C_ThemeFinder.exe";
/// `EXE_SETTINGS`
pub const EXE_SETTINGS: &str = "C_ThemeSettings.exe";
/// `EXE_MONITOR`
pub const EXE_MONITOR: &str = "C_ThemeActivityMonitor.exe";
/// `EXE_TERMINAL`
pub const EXE_TERMINAL: &str = "C_ThemeTerminal.exe";
/// `EXE_CALCULATOR`
pub const EXE_CALCULATOR: &str = "C_ThemeCalculator.exe";
/// `EXE_NOTES`
pub const EXE_NOTES: &str = "C_ThemeNotes.exe";
/// `EXE_SCREENSHOT`
pub const EXE_SCREENSHOT: &str = "C_ThemeScreenshot.exe";
/// `EXE_PREVIEW`
pub const EXE_PREVIEW: &str = "C_ThemePreview.exe";
/// `EXE_REMINDERS`
pub const EXE_REMINDERS: &str = "C_ThemeReminders.exe";
/// `EXE_CALENDAR`
pub const EXE_CALENDAR: &str = "C_ThemeCalendar.exe";
/// `EXE_TEXTEDIT`
pub const EXE_TEXTEDIT: &str = "C_ThemeTextEdit.exe";
/// `EXE_CLOCK`
pub const EXE_CLOCK: &str = "C_ThemeClock.exe";
/// `EXE_WEATHER`
pub const EXE_WEATHER: &str = "C_ThemeWeather.exe";
/// `EXE_CONTACTS`
pub const EXE_CONTACTS: &str = "C_ThemeContacts.exe";
/// `EXE_PHOTOS`
pub const EXE_PHOTOS: &str = "C_ThemePhotos.exe";
/// `EXE_TIMEMACHINE`
pub const EXE_TIMEMACHINE: &str = "C_ThemeTimeMachine.exe";
/// `EXE_MUSIC`
pub const EXE_MUSIC: &str = "C_ThemeMusic.exe";
/// `EXE_QUICKTIME`
pub const EXE_QUICKTIME: &str = "C_ThemeQuickTime.exe";
/// `EXE_FORCEQUIT`
pub const EXE_FORCEQUIT: &str = "C_ThemeForceQuit.exe";
/// `EXE_TITLEBARS`
pub const EXE_TITLEBARS: &str = "C_ThemeTitleBars.exe";
/// `DLL_WINDOW`
pub const DLL_WINDOW: &str = "C_ThemeWindow.dll";
/// `DLL_WINDOW32`
pub const DLL_WINDOW32: &str = "C_ThemeWindow32.dll";
/// `DLL_GANCHO`
pub const DLL_GANCHO: &str = "C_ThemeGancho.dll";
/// `DLL_GANCHO32`
pub const DLL_GANCHO32: &str = "C_ThemeGancho32.dll";

/// Todos os executáveis, na ordem do header original.
pub const TODOS_EXE: &[&str] = &[
    EXE_SHELL,
    EXE_FINDER,
    EXE_SETTINGS,
    EXE_MONITOR,
    EXE_TERMINAL,
    EXE_CALCULATOR,
    EXE_NOTES,
    EXE_SCREENSHOT,
    EXE_PREVIEW,
    EXE_REMINDERS,
    EXE_CALENDAR,
    EXE_TEXTEDIT,
    EXE_CLOCK,
    EXE_WEATHER,
    EXE_CONTACTS,
    EXE_PHOTOS,
    EXE_TIMEMACHINE,
    EXE_MUSIC,
    EXE_QUICKTIME,
    EXE_FORCEQUIT,
    EXE_TITLEBARS,
];

/// Todas as DLLs, na ordem do header original.
pub const TODAS_DLL: &[&str] = &[DLL_WINDOW, DLL_WINDOW32, DLL_GANCHO, DLL_GANCHO32];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_exatos() {
        assert_eq!(EXE_SHELL, "C_ThemeShell.exe");
        assert_eq!(EXE_MUSIC, "C_ThemeMusic.exe");
        assert_eq!(EXE_QUICKTIME, "C_ThemeQuickTime.exe");
        assert_eq!(DLL_GANCHO32, "C_ThemeGancho32.dll");
        assert_eq!(TODOS_EXE.len(), 21);
        assert_eq!(TODAS_DLL.len(), 4);
        // Sem duplicados.
        let mut v: Vec<&str> = TODOS_EXE.to_vec();
        v.sort_unstable();
        v.dedup();
        assert_eq!(v.len(), TODOS_EXE.len());
    }
}
