param([switch]$Atualizar, [switch]$Silencioso)
$ErrorActionPreference = 'Stop'
$src  = $PSScriptRoot
$dest = Join-Path $env:LOCALAPPDATA 'Programs\C_Theme'
$log  = Join-Path $dest 'instalacao.log'
$velho = Join-Path $env:LOCALAPPDATA 'Programs\SequoiaShell'
$temVelho = Test-Path (Join-Path $velho 'bin\SequoiaShell.exe')

function Pergunta($texto) { if ($Silencioso) { return $true }; (Read-Host "$texto (s/n)").Trim().ToLower().StartsWith('s') }
function Sair { if (-not $Silencioso) { Read-Host 'Enter para sair' }; exit }
function Anota($linha) { Add-Content -Encoding utf8 $log ("{0:yyyy-MM-dd HH:mm:ss} {1}" -f (Get-Date), $linha) }

Write-Host ("C_Theme - " + $(if ($Atualizar) { "atualizar`n" } else { "instalador`n" }))
if (-not (Test-Path (Join-Path $src '..\bin\C_ThemeShell.exe')) -and -not (Test-Path (Join-Path $src 'bin\C_ThemeShell.exe'))) {
    Write-Host "Esta pasta é o código-fonte do C_Theme, sem os programas compilados." -ForegroundColor Yellow
    Write-Host "This folder is the C_Theme source code, without the compiled programs." -ForegroundColor Yellow
    Write-Host "`nCompile com build.cmd e rode o instalar.cmd do pacote. / Build with build.cmd and run instalar.cmd from the package."
    Sair
}
if ($Atualizar -and -not (Test-Path (Join-Path $dest 'bin\C_ThemeShell.exe')) -and -not $temVelho) {
    Write-Host "O C_Theme ainda não está instalado neste PC ($dest). Use instalar.cmd."
    Sair
}
$shellAberto = [bool](Get-Process C_ThemeShell, SequoiaShell -ErrorAction SilentlyContinue)
$build = [Environment]::OSVersion.Version.Build
if ($build -lt 22621) {
    Write-Host "Aviso: este Windows (build $build) é mais antigo que o Windows 11 22H2. Partes do Shell (vidro, captura) podem não funcionar."
    if (-not (Pergunta 'Continuar mesmo assim?')) { exit }
}

function Ajudante([string[]]$lista) {
    foreach ($e in $lista) {
        if (-not (Test-Path $e)) { continue }
        $b = [IO.File]::ReadAllBytes($e)
        foreach ($o in 0, 1) { if ([Text.Encoding]::Unicode.GetString($b, $o, $b.Length - $o).Contains('--desfazer-janelas')) { return (Resolve-Path $e).Path } }
    }
    return $null
}
$ajudante = Ajudante @((Join-Path $src '..\bin\C_ThemeShell.exe'), (Join-Path $src 'bin\C_ThemeShell.exe'), (Join-Path $dest 'bin\C_ThemeShell.exe'))
if (Get-Process C_ThemeShell, SequoiaShell -ErrorAction SilentlyContinue) {
    if (-not $Atualizar -and -not (Pergunta 'O C_Theme está aberto. Fechar para instalar a versão nova?')) { exit }
    if ($Atualizar) { Write-Host 'Fechando o C_Theme para atualizar (ele abre de novo no fim)...' }
    if ($ajudante) { Start-Process $ajudante -ArgumentList '--sair' -Wait }
    else { Write-Host 'Feche o C_Theme com Ctrl+Alt+Shift+F12. / Quit C_Theme with Ctrl+Alt+Shift+F12.' }
    for ($i = 0; $i -lt 40 -and (Get-Process C_ThemeShell, SequoiaShell -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 500 }
    if (Get-Process C_ThemeShell, SequoiaShell -ErrorAction SilentlyContinue) { Write-Host 'O Shell não fechou. Feche-o (Ctrl+Alt+Shift+F12) e rode o instalador de novo.'; Sair }
}
$barrasAbertas = [bool](Get-Process C_ThemeTitleBars -ErrorAction SilentlyContinue)
if ($barrasAbertas) {
    $tb = Join-Path $dest 'bin\C_ThemeTitleBars.exe'
    if (Test-Path $tb) { Start-Process $tb -ArgumentList '--sair' -Wait }
    for ($i = 0; $i -lt 20 -and (Get-Process C_ThemeTitleBars -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
}
$apps = 'C_ThemeFinder','C_ThemeSettings','C_ThemeActivityMonitor','C_ThemeTerminal','C_ThemeCalculator','C_ThemeNotes','C_ThemeScreenshot','C_ThemeWindow32Host',
        'C_ThemePreview','C_ThemeReminders','C_ThemeCalendar','C_ThemeTextEdit','C_ThemeClock','C_ThemeWeather','C_ThemeContacts','C_ThemePhotos',
        'C_ThemeTimeMachine','C_ThemeMusic','C_ThemeQuickTime','C_ThemeForceQuit','C_ThemeTitleBars',
        'SequoiaFinder','SequoiaSettings','SequoiaActivityMonitor','SequoiaTerminal','SequoiaCalculator','SequoiaNotes','SequoiaScreenshot','SequoiaWindow32Host'
$abertos = Get-Process $apps -ErrorAction SilentlyContinue
if ($abertos) {
    Write-Host ("Abertos: " + (($abertos | Select-Object -ExpandProperty ProcessName -Unique) -join ', '))
    if (-not (Pergunta 'Fechar esses apps?')) { exit }
    $abertos | Stop-Process -Force
    Start-Sleep 1
}

New-Item -ItemType Directory -Force $dest | Out-Null
Anota "instalando de $src"
if (Test-Path "$src\cursor-leopard\Leopard") {
    robocopy "$src\cursor-leopard\Leopard" "$dest\cursor\Leopard" /E /NFL /NDL /NJH /NJS /NP | Out-Null
    Anota 'copiado: cursor\Leopard'
}
foreach ($pasta in 'bin', 'icones', 'sons', 'tools') {
    if (Test-Path "$src\$pasta") {
        robocopy "$src\$pasta" "$dest\$pasta" /E /NFL /NDL /NJH /NJS /NP /XF *.log | Out-Null
        Anota "copiado: $pasta"
    }
}
Get-ChildItem $dest -Recurse -File | Unblock-File
Remove-Item "$dest\bin\C_ThemeWindow32Host.exe" -Force -ErrorAction SilentlyContinue
if (Test-Path "$src\C_ThemeSetup.exe") { Copy-Item "$src\C_ThemeSetup.exe" "$dest\C_ThemeSetup.exe" -Force -ErrorAction SilentlyContinue; Unblock-File "$dest\C_ThemeSetup.exe" -ErrorAction SilentlyContinue }
Write-Host "Programas copiados para $dest"

if ($temVelho) {
    $exeNovo = Join-Path $dest 'bin\C_ThemeShell.exe'
    $t = Get-ScheduledTask -TaskName 'SequoiaShell' -ErrorAction SilentlyContinue
    if ($t) {
        $a = New-ScheduledTaskAction -Execute $exeNovo -WorkingDirectory (Split-Path $exeNovo)
        Register-ScheduledTask -TaskName 'C_Theme' -Action $a -Trigger $t.Triggers -Settings $t.Settings -Principal $t.Principal `
            -Description 'Inicia o C_Theme ao entrar no Windows (desinstalar.cmd remove)' -Force | Out-Null
        Unregister-ScheduledTask -TaskName 'SequoiaShell' -Confirm:$false
        Anota 'tarefa agendada: SequoiaShell trocada por C_Theme'
    }
    $lnkVelho = Join-Path ([Environment]::GetFolderPath('Programs')) 'Sequoia Shell.lnk'
    if (Test-Path $lnkVelho) {
        Remove-Item $lnkVelho
        $ws0 = New-Object -ComObject WScript.Shell
        $l0 = $ws0.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'C_Theme.lnk'))
        $l0.TargetPath = $exeNovo; $l0.WorkingDirectory = Split-Path $exeNovo; $l0.IconLocation = "$exeNovo,0"
        $l0.Description = 'C_Theme (barra de menus e Dock do Mac)'; $l0.Save()
        Anota 'atalho: Sequoia Shell.lnk trocado por C_Theme.lnk'
    }
    Get-ChildItem (Join-Path $velho 'bin') -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -like 'Sequoia*' } | Remove-Item -Force -ErrorAction SilentlyContinue
    Anota "programas antigos (Sequoia*) removidos de $velho\bin; cursor e ícones do sistema continuam lá"
    Write-Host 'A instalação antiga (Sequoia Shell) foi trocada pelo C_Theme.'
}

$modoArq = Join-Path $dest 'modo.txt'
$modo = if (Test-Path $modoArq) { (Get-Content $modoArq -Encoding utf8 | Select-Object -First 1).Trim() } else { 'completo' }
$catalogo = @(
    'C_ThemeFinder|Finder', 'C_ThemeSettings|System Settings', 'C_ThemeActivityMonitor|Activity Monitor', 'C_ThemeTerminal|Terminal',
    'C_ThemeCalculator|Calculator', 'C_ThemeNotes|Notes', 'C_ThemeScreenshot|Screenshot', 'C_ThemePreview|Preview', 'C_ThemeReminders|Reminders',
    'C_ThemeCalendar|Calendar', 'C_ThemeTextEdit|TextEdit', 'C_ThemeClock|Clock', 'C_ThemeWeather|Weather', 'C_ThemeContacts|Contacts',
    'C_ThemePhotos|Photos', 'C_ThemeTimeMachine|Time Machine', 'C_ThemeMusic|Music', 'C_ThemeQuickTime|QuickTime Player',
    'C_ThemeForceQuit|Force Quit Applications'
) | ForEach-Object { $p = $_ -split '\|'; [pscustomobject]@{ Exe = $p[0]; Nome = $p[1] } } | Where-Object { Test-Path (Join-Path $dest "bin\$($_.Exe).exe") }
if (-not $Atualizar -and -not $Silencioso) {
    Write-Host ""
    Write-Host "O que instalar? / What to install?"
    Write-Host "  1) C_Theme completo (barra de menus, Dock, Finder...) / Full C_Theme (menu bar, Dock, Finder...)"
    Write-Host "  2) Só os apps que eu escolher / Only the apps I choose"
    Write-Host "  3) Só as barras de título do Mac nos outros programas / Only the Mac title bars on other apps"
    Write-Host "  4) Apps + barras de título / Apps + title bars"
    $r = (Read-Host "1-4 [1]").Trim()
    $modo = switch ($r) { '2' { 'apps' } '3' { 'barras' } '4' { 'apps+barras' } default { 'completo' } }
}
$completo = $modo -eq 'completo'
$escolhidos = @()
if ($modo -like 'apps*') {
    $ja = @(Get-Content $modoArq -Encoding utf8 -ErrorAction SilentlyContinue | Select-Object -Skip 1)
    if ($Atualizar -or $Silencioso) { $escolhidos = @($catalogo | Where-Object { $ja -contains $_.Exe }) }
    else {
        Write-Host ""
        for ($i = 0; $i -lt $catalogo.Count; $i++) { Write-Host ("  {0,2}) {1}" -f ($i + 1), $catalogo[$i].Nome) }
        $r = Read-Host "Números separados por vírgula, ou Enter para todos / Numbers separated by commas, or Enter for all"
        if ($r.Trim()) { $escolhidos = @($r -split '[,; ]+' | Where-Object { $_ -match '^\d+$' -and [int]$_ -ge 1 -and [int]$_ -le $catalogo.Count } | ForEach-Object { $catalogo[[int]$_ - 1] }) }
        else { $escolhidos = @($catalogo) }
    }
}
Set-Content -Encoding utf8 $modoArq (@($modo) + @($escolhidos | ForEach-Object { $_.Exe }))
Anota ("modo: $modo " + (($escolhidos | ForEach-Object { $_.Exe }) -join ','))

if ($Atualizar) {
    foreach ($r in @(@('SequoiaMusic.Audio', 'musica-registrar.ps1', 'C_ThemeMusic.exe'), @('SequoiaQuickTime.Video', 'quicktime-registrar.ps1', 'C_ThemeQuickTime.exe'))) {
        $cmdAtual = (Get-ItemProperty "HKCU:\Software\Classes\$($r[0])\shell\open\command" -ErrorAction SilentlyContinue).'(default)'
        $scr = Join-Path $dest "tools\$($r[1])"
        if ($cmdAtual -and $cmdAtual -like "*$dest\bin\*" -and (Test-Path $scr)) { & $scr -Exe (Join-Path $dest "bin\$($r[2])") | Out-Null }
    }
    Anota 'atualização concluída'
    if ($barrasAbertas) { Start-Process (Join-Path $dest 'bin\C_ThemeTitleBars.exe') -WorkingDirectory (Join-Path $dest 'bin') }
    $exe = Join-Path $dest 'bin\C_ThemeShell.exe'
    if ($shellAberto) { Start-Process $exe -WorkingDirectory (Split-Path $exe); Write-Host "`nAtualizado. O C_Theme abriu de novo." }
    elseif ($Silencioso) { Write-Host "`nAtualizado." }
    else { Write-Host "`nAtualizado."; if (Pergunta 'Abrir o C_Theme agora?') { Start-Process $exe -WorkingDirectory (Split-Path $exe) } }
    exit
}

$baixar = Join-Path $src 'tools\baixar-apple.ps1'
if (-not (Test-Path $baixar)) { $baixar = Join-Path $dest 'tools\baixar-apple.ps1' }
$apple = Join-Path $env:TEMP 'c_theme-apple'
$temFontes = [bool](Get-ChildItem "$src\fontes" -File -Include *.otf, *.ttf -Recurse -ErrorAction SilentlyContinue)
$temSons = [bool](Get-ChildItem "$dest\sons\mac" -Filter *.wav -ErrorAction SilentlyContinue)
$temCursor = [bool](Get-ChildItem "$src\cursor" -Directory -ErrorAction SilentlyContinue)
if ((Test-Path $baixar) -and -not $temFontes -and
    (Pergunta 'Baixar as fontes SF Pro e SF Mono do site da Apple (developer.apple.com/fonts; licença da Apple)?')) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File $baixar -Fontes "$apple\fontes"
}
if ($completo -and (Test-Path $baixar) -and -not $temSons -and
    (Pergunta 'Baixar os sons de alerta do macOS (github.com/extratone/macOSsystemsounds)?')) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File $baixar -Sons "$dest\sons\mac"
    Anota "sons do macOS baixados em $dest\sons\mac"
}
if ($completo -and (Test-Path $baixar) -and -not $temCursor -and
    (Pergunta 'Usar o cursor do macOS Tahoe (baixado do DeviantArt, autor jimmyxd2)?')) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File $baixar -Cursor "$apple\cursor"
}

$fontes = @(Get-ChildItem "$src\fontes" -File -Include *.otf, *.ttf -Recurse -ErrorAction SilentlyContinue) +
          @(Get-ChildItem "$apple\fontes" -File -Include *.otf, *.ttf -Recurse -ErrorAction SilentlyContinue)
if ($fontes) {
    $fdir = Join-Path $env:LOCALAPPDATA 'Microsoft\Windows\Fonts'
    $freg = 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Fonts'
    New-Item -ItemType Directory -Force $fdir | Out-Null
    if (-not (Test-Path $freg)) { New-Item -Force $freg | Out-Null }
    $n = 0
    foreach ($f in $fontes) {
        $alvo = Join-Path $fdir $f.Name
        if (-not (Test-Path $alvo)) { Copy-Item $f.FullName $alvo; Anota "fonte: $alvo" }
        $nome = "$($f.BaseName) ($(if ($f.Extension -eq '.otf') { 'OpenType' } else { 'TrueType' }))"
        if ((Get-ItemProperty $freg -Name $nome -ErrorAction SilentlyContinue).$nome -ne $alvo) {
            Set-ItemProperty $freg -Name $nome -Value $alvo
            Anota "registro: $freg | $nome = $alvo"
        }
        $n++
    }
    Write-Host "Fontes instaladas: $n"
}

$curRaiz = "$src\cursor"
if (-not (Get-ChildItem $curRaiz -Directory -ErrorAction SilentlyContinue)) { $curRaiz = "$apple\cursor" }
$cur = Get-ChildItem $curRaiz -Directory -ErrorAction SilentlyContinue | Select-Object -First 1
if ($completo -and $cur -and ($curRaiz -like "$apple*" -or (Pergunta "Usar o cursor do Mac ($($cur.Name))?"))) {
    $cdir = Join-Path $dest "cursor\$($cur.Name)"
    robocopy $cur.FullName $cdir /E /NFL /NDL /NJH /NJS /NP | Out-Null
    Get-ChildItem $cdir -File | Unblock-File
    $creg = 'HKCU:\Control Panel\Cursors'
    $mapa = Get-Content "$curRaiz\cursores.txt" -Encoding utf8
    $antes = Get-ItemProperty $creg
    foreach ($linha in $mapa) {
        if ($linha -notmatch '^([^=]+)=(.+)$') { continue }
        $papel = $Matches[1]; $arq = Join-Path $cdir $Matches[2]
        if (-not (Test-Path $arq)) { continue }
        Anota ("cursor-antes: {0}={1}" -f $papel, $antes.$papel)
        Set-ItemProperty $creg -Name $papel -Value $arq
    }
    Anota ("cursor-antes: (default)={0}" -f $antes.'(default)')
    Set-ItemProperty $creg -Name '(default)' -Value $cur.Name
    Set-ItemProperty $creg -Name 'Scheme Source' -Value 1 -Type DWord
    Anota "registro: $creg (cursor do Mac)"
    if ($ajudante = Ajudante @((Join-Path $dest 'bin\C_ThemeShell.exe'))) { Start-Process $ajudante -ArgumentList '--aplicar-cursor' -Wait }
    Write-Host 'Cursor do Mac aplicado.'
}

Remove-Item $apple -Recurse -Force -ErrorAction SilentlyContinue

if (-not $completo) {
    $menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'C_Theme'
    New-Item -ItemType Directory -Force $menu | Out-Null
    Get-ChildItem $menu -Filter *.lnk -ErrorAction SilentlyContinue | Remove-Item -Force
    Anota "menu iniciar: $menu"
    $ws = New-Object -ComObject WScript.Shell
    function Atalho($nome, $exe) {
        $l = $ws.CreateShortcut((Join-Path $menu "$nome.lnk"))
        $l.TargetPath = $exe; $l.WorkingDirectory = Split-Path $exe; $l.IconLocation = "$exe,0"; $l.Save()
    }
    if (Get-ScheduledTask -TaskName 'C_Theme' -ErrorAction SilentlyContinue) {
        Unregister-ScheduledTask -TaskName 'C_Theme' -Confirm:$false
        Anota 'tarefa agendada C_Theme removida (modo sem o Shell)'
    }
    Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'C_Theme.lnk') -ErrorAction SilentlyContinue
    foreach ($a in $escolhidos) { Atalho $a.Nome (Join-Path $dest "bin\$($a.Exe).exe") }
    if ($escolhidos) { Write-Host ("Apps no Menu Iniciar (pasta C_Theme) / Apps in the Start menu (C_Theme folder): " + (($escolhidos | ForEach-Object { $_.Nome }) -join ', ')) }
    if ($modo -like '*barras') {
        $tb = Join-Path $dest 'bin\C_ThemeTitleBars.exe'
        Atalho 'C_Theme Title Bars' $tb
        if (Pergunta 'Ligar as barras de título sozinhas toda vez que você entrar no Windows? / Start the title bars at every sign-in?') {
            $user = "$env:USERDOMAIN\$env:USERNAME"
            $action = New-ScheduledTaskAction -Execute $tb -WorkingDirectory (Split-Path $tb)
            $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
            $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
            $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
            Register-ScheduledTask -TaskName 'C_Theme Title Bars' -Action $action -Trigger $trigger -Settings $settings -Principal $principal `
                -Description 'Mac title bars on other apps, without the C_Theme Shell (desinstalar.cmd removes it)' -Force | Out-Null
            Anota 'tarefa agendada: C_Theme Title Bars (ao entrar)'
        }
        Start-Process $tb -WorkingDirectory (Split-Path $tb)
        Write-Host 'Barras de título ligadas. Desligar: C_ThemeTitleBars.exe --sair (ou desinstalar.cmd).'
        Write-Host 'Title bars are on. Turn off: C_ThemeTitleBars.exe --sair (or desinstalar.cmd).'
    }
    if (($escolhidos | Where-Object { $_.Exe -eq 'C_ThemeMusic' }) -and (Test-Path "$dest\tools\musica-registrar.ps1") -and
        (Pergunta 'Registrar o Música para abrir arquivos de áudio? / Register Music for audio files?')) {
        & (Join-Path $dest 'tools\musica-registrar.ps1') -Exe (Join-Path $dest 'bin\C_ThemeMusic.exe') -AbrirAjustes
        Anota 'Música registrado como app de áudio (desinstalar.cmd remove)'
    }
    if (($escolhidos | Where-Object { $_.Exe -eq 'C_ThemeQuickTime' }) -and (Test-Path "$dest\tools\quicktime-registrar.ps1") -and
        (Pergunta 'Registrar o QuickTime Player para abrir vídeos? / Register QuickTime Player for videos?')) {
        & (Join-Path $dest 'tools\quicktime-registrar.ps1') -Exe (Join-Path $dest 'bin\C_ThemeQuickTime.exe') -AbrirAjustes
        Anota 'QuickTime registrado como app de vídeo (desinstalar.cmd remove)'
    }
    Anota 'instalação concluída (sem o Shell)'
    Write-Host "`nPronto / Done. Desinstalar / Uninstall: desinstalar.cmd"
    Sair
}

$cfg = Join-Path $env:APPDATA 'Shell'
if (Test-Path "$src\ajustes") {
    New-Item -ItemType Directory -Force $cfg | Out-Null
    foreach ($f in Get-ChildItem "$src\ajustes" -File) {
        $alvo = Join-Path $cfg $f.Name
        if (-not (Test-Path $alvo)) { Copy-Item $f.FullName $alvo; Anota "ajuste: $alvo" }
    }
}

$ajustes = Join-Path $cfg 'ajustes.txt'
if (-not (Test-Path $ajustes)) {
    New-Item -ItemType Directory -Force $cfg | Out-Null
    Set-Content -Encoding utf8 $ajustes "explorer=fundo`nfinder_padrao=1"
    Anota "ajuste: $ajustes (padrões: explorer=fundo, finder_padrao=1)"
}
$finder = Join-Path $dest 'bin\C_ThemeFinder.exe'
if ((Get-Content $ajustes -ErrorAction SilentlyContinue) -notcontains 'finder_padrao=0') {
    Start-Process $finder -ArgumentList '--quieto', '--padrao', 'on' -Wait
    Anota 'pastas no Finder: C_ThemeFinder.exe --padrao on'
}

New-Item -ItemType Directory -Force (Join-Path $dest 'docs') | Out-Null
$tools = Join-Path $dest 'tools'
if ((Test-Path "$tools\dialogo-ligar.ps1") -and (Test-Path "$src\bin\DialogoMac.dll") -and (Pergunta 'Usar a janela de Abrir/Salvar do Mac nos programas?')) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File "$tools\dialogo-ligar.ps1" | Out-Null
    Anota 'extra: dialogo do Mac ligado (tools\dialogo-ligar.ps1)'
    Write-Host "Janela de Abrir/Salvar do Mac ligada (os programas que a usam ficam em $cfg\dialogo.txt; '*' = todos)."
}
if ((Test-Path "$tools\icones-sistema.ps1") -and (Test-Path "$src\bin\icones-sistema") -and (Pergunta 'Trocar os ícones do próprio Windows (pastas, discos, Lixeira, tipos de arquivo) pelos do Mac?')) {
    & powershell -NoProfile -ExecutionPolicy Bypass -File "$tools\icones-sistema.ps1" | Out-Null
    Anota 'extra: icones do sistema (HKCU) aplicados (tools\icones-sistema.ps1)'
    if (Pergunta 'Também nas pastas do usuário (Documentos, Downloads...) e no ícone padrão de pasta do sistema? (pede administrador)') {
        & powershell -NoProfile -ExecutionPolicy Bypass -File "$tools\icones-sistema-extra.ps1" | Out-Null
        Anota 'extra: icones das pastas e HKLM aplicados (tools\icones-sistema-extra.ps1)'
    }
    Write-Host 'Ícones do Mac aplicados (podem levar alguns segundos para aparecer).'
}

$exe = Join-Path $dest 'bin\C_ThemeShell.exe'
$lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'C_Theme.lnk'
$ws = New-Object -ComObject WScript.Shell
$l = $ws.CreateShortcut($lnk)
$l.TargetPath = $exe; $l.WorkingDirectory = Split-Path $exe; $l.IconLocation = "$exe,0"
$l.Description = 'C_Theme (barra de menus e Dock do Mac)'
$l.Save()
Anota "atalho: $lnk"
Write-Host 'Atalho "C_Theme" criado no Menu Iniciar (para fixar na barra: botão direito > Fixar na barra de tarefas)'

if (Pergunta 'Abrir o C_Theme sozinho toda vez que você entrar no Windows?') {
    $user = "$env:USERDOMAIN\$env:USERNAME"
    $action = New-ScheduledTaskAction -Execute $exe -WorkingDirectory (Split-Path $exe)
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -Priority 4 -MultipleInstances IgnoreNew
    $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName 'C_Theme' -Action $action -Trigger $trigger -Settings $settings -Principal $principal `
        -Description 'Inicia o C_Theme ao entrar no Windows (desinstalar.cmd remove)' -Force | Out-Null
    Anota 'tarefa agendada: C_Theme (ao entrar)'
    Write-Host 'Início automático ligado.'
}

$mr = Join-Path $dest 'tools\musica-registrar.ps1'
if ((Test-Path $mr) -and (Pergunta 'Registrar o Música para abrir arquivos de áudio (você escolhe como padrão nos Ajustes do Windows)?')) {
    & $mr -Exe (Join-Path $dest 'bin\C_ThemeMusic.exe') -AbrirAjustes
    Anota 'Música registrado como app de áudio (HKCU\Software\Classes\SequoiaMusic.Audio; desinstalar.cmd remove)'
}

$qr = Join-Path $dest 'tools\quicktime-registrar.ps1'
if ((Test-Path $qr) -and (Pergunta 'Registrar o QuickTime Player para abrir vídeos (você escolhe como padrão nos Ajustes do Windows)?')) {
    & $qr -Exe (Join-Path $dest 'bin\C_ThemeQuickTime.exe') -AbrirAjustes
    Anota 'QuickTime registrado como app de vídeo (HKCU\Software\Classes\SequoiaQuickTime.Video; desinstalar.cmd remove)'
}

Anota 'instalação concluída'
Write-Host "`nPronto. Saída do Shell: Ctrl+Alt+Shift+F12. Emergência (devolve o Explorador): Ctrl+Alt+Shift+F11."
if (Pergunta 'Abrir o C_Theme agora?') { Start-Process $exe -WorkingDirectory (Split-Path $exe) }
