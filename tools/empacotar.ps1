param([switch]$SemAjustes, [switch]$SemSistema, [switch]$Atualizacao, [string]$Zip = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$bin  = Join-Path $root 'bin'
$data = Get-Date -Format 'yyyy-MM-dd'
$pkg  = Join-Path $root "dist\C_Theme"
$zip  = if ($Zip) { $Zip } else { Join-Path $root "dist\C_Theme-$data.zip" }
if ($Atualizacao) { $SemAjustes = $true }

if (Test-Path $pkg) { Remove-Item $pkg -Recurse -Force }
New-Item -ItemType Directory -Force "$pkg\bin" | Out-Null

$progs = 'C_ThemeShell.exe', 'C_ThemeFinder.exe', 'C_ThemeSettings.exe', 'C_ThemeActivityMonitor.exe', 'C_ThemeTerminal.exe',
         'C_ThemeCalculator.exe', 'C_ThemeNotes.exe', 'C_ThemeScreenshot.exe', 'C_ThemePreview.exe', 'C_ThemeReminders.exe', 'C_ThemeCalendar.exe', 'C_ThemeTextEdit.exe', 'C_ThemeClock.exe', 'C_ThemeWeather.exe', 'C_ThemeContacts.exe', 'C_ThemePhotos.exe', 'C_ThemeTimeMachine.exe', 'C_ThemeMusic.exe', 'C_ThemeQuickTime.exe', 'C_ThemeForceQuit.exe', 'C_ThemeTitleBars.exe', 'C_ThemeWindow.dll', 'C_ThemeWindow32.dll', 'C_ThemeGancho.dll', 'C_ThemeGancho32.dll',
         'DialogoMac.dll', 'DialogoMac32.dll'
if ($SemSistema) { $progs = $progs | Where-Object { $_ -notlike 'DialogoMac*' } }
$progs += 'versao.txt'
if (Test-Path "$bin\C_ThemeTroca.exe") { $progs += 'C_ThemeTroca.exe' }
foreach ($p in $progs) {
    if (Test-Path "$bin\$p") { Copy-Item "$bin\$p" "$pkg\bin\$p" } else { Write-Host "faltando: bin\$p" }
}

New-Item -ItemType Directory -Force "$pkg\tools" | Out-Null
foreach ($s in 'icones-sistema.ps1', 'icones-sistema-extra.ps1', 'dialogo-desligar.ps1', 'musica-registrar.ps1', 'quicktime-registrar.ps1', 'baixar-apple.ps1') { Copy-Item "$PSScriptRoot\$s" "$pkg\tools\$s" }
if (-not $SemSistema) {
    New-Item -ItemType Directory -Force "$pkg\bin\icones-sistema" | Out-Null
    Get-ChildItem "$bin\icones-sistema" -File | Where-Object { $_.Extension -in '.ico', '.ps1' } | Copy-Item -Destination "$pkg\bin\icones-sistema"
    Copy-Item "$PSScriptRoot\dialogo-ligar.ps1" "$pkg\tools\dialogo-ligar.ps1"
}

foreach ($pasta in 'icones', 'sons') {
    if (Test-Path "$root\$pasta") { robocopy "$root\$pasta" "$pkg\$pasta" /E /NFL /NDL /NJH /NJS /NP | Out-Null }
}
if (Test-Path "$root\cursor\Leopard") { robocopy "$root\cursor\Leopard" "$pkg\cursor-leopard\Leopard" /E /NFL /NDL /NJH /NJS /NP | Out-Null }

if (-not $Atualizacao) {
New-Item -ItemType Directory -Force "$pkg\fontes" | Out-Null
foreach ($d in (Join-Path $env:LOCALAPPDATA 'Microsoft\Windows\Fonts'), (Join-Path $env:WINDIR 'Fonts')) {
    Get-ChildItem $d -File -ErrorAction SilentlyContinue | Where-Object {
        $n = $_.Name
        $n -match '^SF' -and $_.Extension -in '.otf', '.ttf' -and $n -notmatch '^SF-Pro(-Italic)?\.ttf$' -and
        $n -notmatch '(?i)ultralight|thin|black' -and ($n -notmatch '(?i)italic' -or $n -match '^SF-Pro-Text')
    } |
        ForEach-Object { if (-not (Test-Path "$pkg\fontes\$($_.Name)")) { Copy-Item $_.FullName "$pkg\fontes\" } }
}

}

$creg = Get-ItemProperty 'HKCU:\Control Panel\Cursors'
$antes = Join-Path $env:APPDATA 'Shell\cursor-antes.txt'
if ((Split-Path (Split-Path $creg.Arrow) -Leaf) -eq 'Leopard' -and (Test-Path $antes)) {
    $creg = [pscustomobject]@{}
    foreach ($l in Get-Content $antes -Encoding utf8) { if ($l -match '^([^=]+)=(.*)$') { $creg | Add-Member -NotePropertyName $Matches[1] -NotePropertyValue $Matches[2] -Force } }
}
$arrow = $creg.Arrow
if (-not $Atualizacao -and $arrow -and (Test-Path $arrow)) {
    $cdir = Split-Path $arrow
    $nome = Split-Path $cdir -Leaf
    robocopy $cdir "$pkg\cursor\$nome" /E /NFL /NDL /NJH /NJS /NP | Out-Null
    $mapa = foreach ($papel in 'AppStarting', 'Arrow', 'Crosshair', 'Hand', 'Help', 'IBeam', 'No', 'NWPen', 'Person', 'Pin', 'SizeAll',
                               'SizeNESW', 'SizeNS', 'SizeNWSE', 'SizeWE', 'UpArrow', 'Wait') {
        $v = $creg.$papel
        if ($v -and (Split-Path $v) -eq $cdir) { "$papel=$(Split-Path $v -Leaf)" }
    }
    Set-Content -Encoding utf8 "$pkg\cursor\cursores.txt" $mapa
}

if (-not $SemAjustes) {
    $cfg = Join-Path $env:APPDATA 'Shell'
    New-Item -ItemType Directory -Force "$pkg\ajustes" | Out-Null
    $cfgs = 'ajustes.txt', 'janelas-excluidas.txt', 'dialogo.txt', 'mesa.txt'
    if ($SemSistema) { $cfgs = $cfgs | Where-Object { $_ -ne 'dialogo.txt' } }
    foreach ($f in $cfgs) {
        if (Test-Path "$cfg\$f") { Copy-Item "$cfg\$f" "$pkg\ajustes\$f" }
    }
    $aj = "$pkg\ajustes\ajustes.txt"
    if (Test-Path $aj) {
        $linhas = Get-Content $aj -Encoding utf8 | Where-Object { $_ -notmatch '^(barra_windows_monitores_antes|dock_monitor)=' }
        Set-Content $aj $linhas -Encoding utf8
    }
}

Copy-Item "$root\instalador\*" $pkg
Copy-Item "$root\LICENSE" "$pkg\LICENSE.txt"
if (Test-Path "$bin\C_ThemeSetup.exe") { Copy-Item "$bin\C_ThemeSetup.exe" "$pkg\C_ThemeSetup.exe" } else { Write-Host 'faltando: bin\C_ThemeSetup.exe' }
if (Test-Path $zip) { Remove-Item $zip }

$latin1 = [Text.Encoding]::GetEncoding(28591)
$marcas = foreach ($conta in @($env:USERNAME, (Split-Path $env:USERPROFILE -Leaf)) | Select-Object -Unique) {
    if ($conta) { $latin1.GetString([Text.Encoding]::UTF8.GetBytes($conta)); $latin1.GetString([Text.Encoding]::Unicode.GetBytes($conta)) }
}
if (-not $marcas) { throw 'checagem da conta: USERNAME e USERPROFILE vazios' }
$raizPkg = (Get-Item $pkg).FullName
$vazou = foreach ($arq in Get-ChildItem $pkg -Recurse -File -Force) {
    $rel = $arq.FullName.Substring($raizPkg.Length + 1)
    if ($rel -like 'ajustes\*') { continue }
    $texto = $latin1.GetString([IO.File]::ReadAllBytes($arq.FullName))
    foreach ($m in $marcas) { if ($texto.IndexOf($m, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $rel; break } }
}
if ($vazou) {
    Remove-Item $pkg -Recurse -Force
    throw "pacote cancelado, o nome da conta do Windows aparece em: $($vazou -join ', ')"
}
Compress-Archive -Path "$pkg\*" -DestinationPath $zip -CompressionLevel Optimal
Remove-Item $pkg -Recurse -Force
"Pronto: $zip ({0:N0} MB)" -f ((Get-Item $zip).Length / 1MB)
