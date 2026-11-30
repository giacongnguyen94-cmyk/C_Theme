@echo off
setlocal
set "VSDIR=%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools"
if not exist "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VSDIR=%%i"
if not exist "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" (echo Visual Studio 2022 com C++ nao encontrado. & exit /b 1)
call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
cd /d "%~dp0"
if not exist bin\obj mkdir bin\obj
if not exist bin\ferramentas mkdir bin\ferramentas
powershell -NoProfile -ExecutionPolicy Bypass -File tools\versao.ps1 >nul 2>nul

set "RES=bin\obj\res"
powershell -NoProfile -ExecutionPolicy Bypass -File tools\recursos.ps1 -Out %RES% >nul || exit /b 1
for %%n in (C_ThemeShell C_ThemeFinder C_ThemeSettings C_ThemeActivityMonitor C_ThemeTerminal C_ThemeCalculator C_ThemeNotes C_ThemeScreenshot C_ThemePreview C_ThemeReminders C_ThemeCalendar C_ThemeTextEdit C_ThemeClock C_ThemeWeather C_ThemeContacts C_ThemePhotos C_ThemeTimeMachine C_ThemeMusic C_ThemeQuickTime C_ThemeForceQuit C_ThemeTitleBars C_ThemeSetup C_ThemeWindow C_ThemeWindow32 C_ThemeGancho C_ThemeGancho32) do (
  rc /nologo /fo %RES%\%%n.res %RES%\%%n.rc >nul || exit /b 1
)

set CFLAGS=/nologo /EHsc /O2 /W3 /std:c++20 /utf-8 /DUNICODE /D_UNICODE /Fo:bin\obj\
set LIBS=user32.lib gdi32.lib ole32.lib oleaut32.lib shell32.lib shlwapi.lib d2d1.lib dwrite.lib dwmapi.lib shcore.lib uuid.lib advapi32.lib
set LFLAGS=/link /SUBSYSTEM:WINDOWS /MANIFEST:EMBED %LIBS%

if /i "%1"=="dialogo" (
  cl %CFLAGS% /LD src\dialogo\dialogo.cpp /Fe:bin\DialogoMac.dll /link /IMPLIB:bin\obj\DialogoMac.lib %LIBS% || exit /b 1
  cl %CFLAGS% src\tools\dialogo_teste.cpp /Fe:bin\ferramentas\DialogoTeste.exe %LFLAGS% || exit /b 1
  exit /b 0
)

if /i "%1"=="janelas" (
  cl %CFLAGS% /LD src\janelas\macjanela.cpp src\janelas\controles.cpp %RES%\C_ThemeWindow.res /Fe:bin\C_ThemeWindow.dll /link /IMPLIB:bin\obj\C_ThemeWindow.lib %LIBS% || exit /b 1
  cl /nologo /O2 /W3 /GS- /utf-8 /DUNICODE /D_UNICODE /Brepro /Fo:bin\obj\gancho.obj /LD src\janelas\gancho.cpp %RES%\C_ThemeGancho.res /Fe:bin\C_ThemeGancho.dll /link /Brepro /NODEFAULTLIB /ENTRY:DllMain /IMPLIB:bin\obj\C_ThemeGancho.lib kernel32.lib user32.lib || exit /b 1
  call :titulos || exit /b 1
  call "%VSDIR%\VC\Auxiliary\Build\vcvarsall.bat" x86 >nul || exit /b 1
  if not exist bin\obj32 mkdir bin\obj32
  cl /nologo /EHsc /O2 /W3 /std:c++20 /utf-8 /DUNICODE /D_UNICODE /Fo:bin\obj32\ /LD src\janelas\macjanela.cpp src\janelas\controles.cpp %RES%\C_ThemeWindow32.res /Fe:bin\C_ThemeWindow32.dll /link /IMPLIB:bin\obj32\C_ThemeWindow32.lib %LIBS% || exit /b 1
  cl /nologo /O2 /W3 /GS- /utf-8 /DUNICODE /D_UNICODE /Brepro /Fo:bin\obj32\gancho.obj /LD src\janelas\gancho.cpp %RES%\C_ThemeGancho32.res /Fe:bin\C_ThemeGancho32.dll /link /Brepro /NODEFAULTLIB /ENTRY:DllMain /IMPLIB:bin\obj32\C_ThemeGancho32.lib kernel32.lib user32.lib || exit /b 1
  exit /b 0
)

if /i "%1"=="setup" (
  call :setup || exit /b 1
  exit /b 0
)

if /i "%1"=="titulos" (
  call :titulos || exit /b 1
  exit /b 0
)

if /i "%1"=="bandeja" (
  cl %CFLAGS% src\tools\bandeja_teste.cpp /Fe:bin\ferramentas\BandejaTeste.exe %LFLAGS% || exit /b 1
  exit /b 0
)

cl %CFLAGS% /c src\menu\context_menu.cpp || exit /b 1

if /i "%1"=="shell" goto shell
if /i "%1"=="ajustes" goto ajustes
if /i "%1"=="monitor" goto monitor
if /i "%1"=="terminal" goto terminal
if /i "%1"=="calculadora" goto calculadora
if /i "%1"=="notas" goto notas
if /i "%1"=="captura" goto captura
if /i "%1"=="preview" goto preview
if /i "%1"=="apps" goto apps
if /i not "%1"=="finder" (
  cl %CFLAGS% src\tools\menu_teste.cpp bin\obj\context_menu.obj /Fe:bin\ferramentas\MenuTeste.exe %LFLAGS% || exit /b 1
)
if /i not "%1"=="menu" (
  if exist src\finder\main.cpp (
    cl %CFLAGS% src\finder\*.cpp bin\obj\context_menu.obj %RES%\C_ThemeFinder.res /Fe:bin\C_ThemeFinder.exe %LFLAGS% d3d11.lib dxgi.lib dcomp.lib windowscodecs.lib || exit /b 1
  )
)
if /i not "%1"=="" exit /b 0

:ajustes
cl %CFLAGS% src\ajustes\*.cpp src\finder\gfx.cpp src\finder\shadow.cpp src\finder\textfield.cpp src\finder\tahoe.cpp bin\obj\context_menu.obj %RES%\C_ThemeSettings.res /Fe:bin\C_ThemeSettings.exe %LFLAGS% d3d11.lib dxgi.lib dcomp.lib windowscodecs.lib || exit /b 1
if /i "%1"=="ajustes" exit /b 0

:monitor
cl %CFLAGS% src\monitor\main.cpp src\finder\gfx.cpp src\finder\shadow.cpp src\finder\tahoe.cpp bin\obj\context_menu.obj %RES%\C_ThemeActivityMonitor.res /Fe:bin\C_ThemeActivityMonitor.exe %LFLAGS% windowscodecs.lib d3d11.lib dxgi.lib dcomp.lib || exit /b 1
if /i "%1"=="monitor" exit /b 0

:terminal
cl %CFLAGS% src\terminal\main.cpp bin\obj\context_menu.obj %RES%\C_ThemeTerminal.res /Fe:bin\C_ThemeTerminal.exe %LFLAGS% windowscodecs.lib || exit /b 1
if /i "%1"=="terminal" exit /b 0

:calculadora
cl %CFLAGS% src\calculadora\main.cpp bin\obj\context_menu.obj %RES%\C_ThemeCalculator.res /Fe:bin\C_ThemeCalculator.exe %LFLAGS% windowscodecs.lib || exit /b 1
if /i "%1"=="calculadora" exit /b 0

:notas
if not exist bin\obj\notas mkdir bin\obj\notas
cl %CFLAGS% /Fo:bin\obj\notas\ src\notas\*.cpp src\finder\gfx.cpp src\finder\shadow.cpp src\finder\textfield.cpp bin\obj\context_menu.obj %RES%\C_ThemeNotes.res /Fe:bin\C_ThemeNotes.exe %LFLAGS% d3d11.lib dxgi.lib dcomp.lib windowscodecs.lib imm32.lib || exit /b 1
if /i "%1"=="notas" exit /b 0

:captura
if not exist bin\obj\captura mkdir bin\obj\captura
cl %CFLAGS% /Fo:bin\obj\captura\ src\captura\main.cpp bin\obj\context_menu.obj %RES%\C_ThemeScreenshot.res /Fe:bin\C_ThemeScreenshot.exe %LFLAGS% d3d11.lib dxgi.lib windowscodecs.lib winmm.lib || exit /b 1
if /i "%1"=="captura" exit /b 0
:preview
if not exist bin\obj\preview mkdir bin\obj\preview
cl %CFLAGS% /Fo:bin\obj\preview\ src\preview\main.cpp %RES%\C_ThemePreview.res /Fe:bin\C_ThemePreview.exe %LFLAGS% windowscodecs.lib || exit /b 1
if /i "%1"=="preview" exit /b 0
:apps
if not exist bin\obj\lembretes mkdir bin\obj\lembretes
cl %CFLAGS% /Fo:bin\obj\lembretes\ src\lembretes\main.cpp %RES%\C_ThemeReminders.res /Fe:bin\C_ThemeReminders.exe %LFLAGS% || exit /b 1
if not exist bin\obj\calendario mkdir bin\obj\calendario
cl %CFLAGS% /Fo:bin\obj\calendario\ src\calendario\main.cpp %RES%\C_ThemeCalendar.res /Fe:bin\C_ThemeCalendar.exe %LFLAGS% || exit /b 1
if not exist bin\obj\textedit mkdir bin\obj\textedit
cl %CFLAGS% /Fo:bin\obj\textedit\ src\textedit\main.cpp bin\obj\context_menu.obj %RES%\C_ThemeTextEdit.res /Fe:bin\C_ThemeTextEdit.exe %LFLAGS% windowscodecs.lib || exit /b 1
if not exist bin\obj\relogio mkdir bin\obj\relogio
cl %CFLAGS% /Fo:bin\obj\relogio\ src\relogio\main.cpp %RES%\C_ThemeClock.res /Fe:bin\C_ThemeClock.exe %LFLAGS% || exit /b 1
if not exist bin\obj\clima mkdir bin\obj\clima
cl %CFLAGS% /Fo:bin\obj\clima\ src\clima\main.cpp %RES%\C_ThemeWeather.res /Fe:bin\C_ThemeWeather.exe %LFLAGS% || exit /b 1
if not exist bin\obj\contatos mkdir bin\obj\contatos
cl %CFLAGS% /Fo:bin\obj\contatos\ src\contatos\main.cpp %RES%\C_ThemeContacts.res /Fe:bin\C_ThemeContacts.exe %LFLAGS% || exit /b 1
if not exist bin\obj\fotos mkdir bin\obj\fotos
cl %CFLAGS% /Fo:bin\obj\fotos\ src\fotos\main.cpp %RES%\C_ThemePhotos.res /Fe:bin\C_ThemePhotos.exe %LFLAGS% || exit /b 1
if not exist bin\obj\timemachine mkdir bin\obj\timemachine
cl %CFLAGS% /Fo:bin\obj\timemachine\ src\timemachine\main.cpp %RES%\C_ThemeTimeMachine.res /Fe:bin\C_ThemeTimeMachine.exe %LFLAGS% || exit /b 1
if not exist bin\obj\musica mkdir bin\obj\musica
cl %CFLAGS% /Fo:bin\obj\musica\ src\musica\main.cpp %RES%\C_ThemeMusic.res /Fe:bin\C_ThemeMusic.exe %LFLAGS% || exit /b 1
if not exist bin\obj\quicktime mkdir bin\obj\quicktime
cl %CFLAGS% /Fo:bin\obj\quicktime\ src\quicktime\main.cpp %RES%\C_ThemeQuickTime.res /Fe:bin\C_ThemeQuickTime.exe %LFLAGS% || exit /b 1
if not exist bin\obj\forcar mkdir bin\obj\forcar
cl %CFLAGS% /Fo:bin\obj\forcar\ src\forcar\main.cpp %RES%\C_ThemeForceQuit.res /Fe:bin\C_ThemeForceQuit.exe %LFLAGS% version.lib || exit /b 1
if /i "%1"=="apps" exit /b 0

:shell
cl %CFLAGS% /Zi /Fd:bin\obj\shell.pdb src\shell\*.cpp bin\obj\context_menu.obj %RES%\C_ThemeShell.res /Fe:bin\C_ThemeShell.exe %LFLAGS% version.lib wlanapi.lib powrprof.lib propsys.lib windowscodecs.lib d3d11.lib dxgi.lib dcomp.lib dxguid.lib /DEBUG /OPT:REF /OPT:ICF /PDB:bin\obj\C_ThemeShell.pdb /PDBALTPATH:%%_PDB%% || exit /b 1
call :setup || exit /b 1
exit /b 0

:titulos
if not exist bin\obj\titulos mkdir bin\obj\titulos
cl %CFLAGS% /Fo:bin\obj\titulos\ src\titulos\main.cpp src\shell\janelas.cpp %RES%\C_ThemeTitleBars.res /Fe:bin\C_ThemeTitleBars.exe %LFLAGS% || exit /b 1
exit /b 0

:setup
if not exist bin\obj\setup mkdir bin\obj\setup
cl %CFLAGS% /Fo:bin\obj\setup\ src\setup\main.cpp %RES%\C_ThemeSetup.res /Fe:bin\C_ThemeSetup.exe %LFLAGS% windowscodecs.lib taskschd.lib winhttp.lib bcrypt.lib || exit /b 1
exit /b 0
