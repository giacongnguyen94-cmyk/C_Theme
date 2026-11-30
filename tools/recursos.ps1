param([string]$Out = (Join-Path $PSScriptRoot '..\bin\obj\res'))
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$pack = Join-Path $PSScriptRoot '..\icones\sequoia'
New-Item -ItemType Directory -Force $Out | Out-Null

$itens = @(
    'C_ThemeShell|C_Theme (Menu Bar, Dock and Spotlight)|Launchpad.png',
    'C_ThemeFinder|Finder|Finder.png',
    'C_ThemeSettings|System Settings|Settings.png',
    'C_ThemeActivityMonitor|Activity Monitor|Activity Monitor.png',
    'C_ThemeTerminal|Terminal|Terminal.png',
    'C_ThemeCalculator|Calculator|Calculator.png',
    'C_ThemeNotes|Notes|Notes.png',
    'C_ThemeScreenshot|Screenshot|Screenshot.png',
    'C_ThemePreview|Preview|Preview.png',
    'C_ThemeReminders|Reminders|Reminders.png',
    'C_ThemeCalendar|Calendar|Calendar.png',
    'C_ThemeTextEdit|TextEdit|Textedit.png',
    'C_ThemeClock|Clock|Clock.png',
    'C_ThemeWeather|Weather|Weather.png',
    'C_ThemeMusic|Music|Music.png',
    'C_ThemeQuickTime|QuickTime Player|QuickTime Player.png',
    'C_ThemeForceQuit|Force Quit Applications|Activity Monitor.png',
    'C_ThemeContacts|Contacts|Contacts.png',
    'C_ThemePhotos|Photos|Photos.png',
    'C_ThemeTimeMachine|Time Machine|Time Machine.png',
    'C_ThemeTitleBars|C_Theme Title Bars|',
    'C_ThemeSetup|C_Theme Setup|repo:icones\logo-256.png',
    'C_ThemeWindow|C_Theme Window Frames|',
    'C_ThemeWindow32|C_Theme Window Frames (32-bit)|',
    'C_ThemeGancho|C_Theme Window Frames Loader|',
    'C_ThemeGancho32|C_Theme Window Frames Loader (32-bit)|'
)

function Make-Ico([string]$png, [string]$ico) {
    $src = [Drawing.Image]::FromFile($png)
    $frames = @()
    try {
        foreach ($s in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
            $bmp = New-Object Drawing.Bitmap $s, $s, ([Drawing.Imaging.PixelFormat]::Format32bppArgb)
            $g = [Drawing.Graphics]::FromImage($bmp)
            $g.InterpolationMode = 'HighQualityBicubic'; $g.SmoothingMode = 'HighQuality'; $g.PixelOffsetMode = 'HighQuality'; $g.CompositingQuality = 'HighQuality'
            if ($png -like '*logo*') { $g.InterpolationMode = 'NearestNeighbor'; $g.PixelOffsetMode = 'Half' }
            $g.DrawImage($src, 0, 0, $s, $s); $g.Dispose()
            $ms = New-Object IO.MemoryStream; $bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
            $frames += , @($s, $ms.ToArray())
        }
    } finally { $src.Dispose() }
    $fs = [IO.File]::Create($ico); $w = New-Object IO.BinaryWriter $fs
    $w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]$frames.Count)
    $off = 6 + 16 * $frames.Count
    foreach ($f in $frames) {
        $s = $f[0]; $d = $f[1]
        $w.Write([byte]($s % 256)); $w.Write([byte]($s % 256)); $w.Write([byte]0); $w.Write([byte]0)
        $w.Write([UInt16]1); $w.Write([UInt16]32); $w.Write([UInt32]$d.Length); $w.Write([UInt32]$off)
        $off += $d.Length
    }
    foreach ($f in $frames) { $w.Write([byte[]]$f[1]) }
    $w.Close()
}

foreach ($linha in $itens) {
    $nome, $desc, $png = $linha.Split('|')
    $ext = if ($nome -like 'C_ThemeWindow*' -or $nome -like 'C_ThemeGancho*') { 'dll' } else { 'exe' }
    $iconLine = ''
    $pngPath = if ($png -like 'repo:*') { Join-Path (Split-Path $PSScriptRoot -Parent) $png.Substring(5) } elseif ($png) { Join-Path $pack $png } else { '' }
    if ($pngPath -and (Test-Path $pngPath)) {
        $ico = Join-Path $Out "$nome.ico"
        if (!(Test-Path $ico) -or (Get-Item $ico).LastWriteTime -lt (Get-Item $pngPath).LastWriteTime) { Make-Ico $pngPath $ico }
        $iconLine = "1 ICON `"$nome.ico`""
        if ($nome -eq 'C_ThemeSetup') { $iconLine += "`r`n2 RCDATA `"" + ($pngPath -replace '\\', '\\') + "`"" }
    }
    $rc = @"
#include <winver.h>
$iconLine
VS_VERSION_INFO VERSIONINFO
FILEVERSION 1,0,0,0
PRODUCTVERSION 1,0,0,0
FILEOS VOS_NT_WINDOWS32
FILETYPE $(if ($ext -eq 'dll') { 'VFT_DLL' } else { 'VFT_APP' })
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "C_Theme"
      VALUE "LegalCopyright", "Copyright (c) 2026 C_Theme. All rights reserved."
      VALUE "FileDescription", "$desc"
      VALUE "FileVersion", "1.0.0.0"
      VALUE "InternalName", "$nome"
      VALUE "OriginalFilename", "$nome.$ext"
      VALUE "ProductName", "C_Theme"
      VALUE "ProductVersion", "1.0.0.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"@
    [IO.File]::WriteAllText((Join-Path $Out "$nome.rc"), $rc, [Text.Encoding]::ASCII)
}
Write-Host "recursos gerados em $Out"
