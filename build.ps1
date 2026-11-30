# build.ps1 — C_Theme-rs build script (PowerShell, Windows).
# Mirrors the TARGETS of the original build.cmd (same target names), but
# builds with Cargo instead of cl.exe. This script NEVER invokes cl.exe
# or rc.exe.
#
# Usage:
#   .\build.ps1 [-Target all] [-Check]
#   .\build.ps1 -Target ajustes
#   .\build.ps1 -Target apps -Check
#
# Targets (same names as build.cmd):
#   all, shell, finder, ajustes, monitor, terminal, calculadora, notas,
#   captura, preview, apps, janelas, setup, titulos, dialogo, bandeja
#
#   apps    = all app crates from build.cmd :apps
#             (lembretes, calendario, textedit, relogio, clima, contatos,
#              fotos, timemachine, musica, quicktime, forcar)
#   janelas = c-theme-janelas + c-theme-gancho + c-theme-titulos
#             (build.cmd builds the window DLLs, the hook DLLs and the
#              title bars for this target)
#   bandeja = src/tools/bandeja_teste.cpp — has no Rust crate yet, so this
#             target fails with a clear message instead of building nothing.

param(
    [ValidateSet("all", "shell", "finder", "ajustes", "monitor", "terminal",
                 "calculadora", "notas", "captura", "preview", "apps",
                 "janelas", "setup", "titulos", "dialogo", "bandeja")]
    [string]$Target = "all",
    [switch]$Check
)

$ErrorActionPreference = "Stop"
$TargetTriple = "x86_64-pc-windows-msvc"

# --- Prerequisites: cargo + the Windows MSVC target -------------------------
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error @"
ERRO: 'cargo' nao foi encontrado no PATH. / ERROR: 'cargo' was not found on PATH.
Instale o Rust com o rustup (https://rustup.rs) e tente novamente.
Install Rust with rustup (https://rustup.rs) and try again.
"@
    exit 1
}

$rustup = Get-Command rustup -ErrorAction SilentlyContinue
if ($rustup) {
    $installed = rustup target list --installed
    if ($installed -notcontains $TargetTriple) {
        Write-Error @"
ERRO: o target '$TargetTriple' nao esta instalado. / ERROR: target '$TargetTriple' is not installed.
Execute / Run: rustup target add $TargetTriple
"@
        exit 1
    }
}
else {
    Write-Warning "AVISO / WARNING: 'rustup' nao foi encontrado; nao foi possivel verificar se o target '$TargetTriple' esta instalado. Continuando com o cargo..."
}

# --- Cargo invocation --------------------------------------------------------
$CargoVerb = if ($Check) { "check" } else { "build" }

function Invoke-Cargo {
    param([string[]]$Packages)
    foreach ($pkg in $Packages) {
        Write-Host "==> cargo $CargoVerb -p $pkg --target $TargetTriple"
        if ($Check) {
            cargo check --target $TargetTriple -p $pkg
        }
        else {
            cargo build --release --target $TargetTriple -p $pkg
        }
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
}

function Invoke-CargoWorkspace {
    Write-Host "==> cargo $CargoVerb --workspace --target $TargetTriple"
    if ($Check) {
        cargo check --workspace --target $TargetTriple
    }
    else {
        cargo build --release --workspace --target $TargetTriple
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$AppCrates = @(
    "c-theme-lembretes", "c-theme-calendario", "c-theme-textedit",
    "c-theme-relogio", "c-theme-clima", "c-theme-contatos", "c-theme-fotos",
    "c-theme-timemachine", "c-theme-musica", "c-theme-quicktime",
    "c-theme-forcar"
)

switch ($Target) {
    "all"         { Invoke-CargoWorkspace }
    "shell"       { Invoke-Cargo -Packages @("c-theme-shell") }
    "finder"      { Invoke-Cargo -Packages @("c-theme-finder") }
    "ajustes"     { Invoke-Cargo -Packages @("c-theme-ajustes") }
    "monitor"     { Invoke-Cargo -Packages @("c-theme-monitor") }
    "terminal"    { Invoke-Cargo -Packages @("c-theme-terminal") }
    "calculadora" { Invoke-Cargo -Packages @("c-theme-calculadora") }
    "notas"       { Invoke-Cargo -Packages @("c-theme-notas") }
    "captura"     { Invoke-Cargo -Packages @("c-theme-captura") }
    "preview"     { Invoke-Cargo -Packages @("c-theme-preview") }
    "apps"        { Invoke-Cargo -Packages $AppCrates }
    "janelas"     { Invoke-Cargo -Packages @("c-theme-janelas", "c-theme-gancho", "c-theme-titulos") }
    "setup"       { Invoke-Cargo -Packages @("c-theme-setup") }
    "titulos"     { Invoke-Cargo -Packages @("c-theme-titulos") }
    "dialogo"     { Invoke-Cargo -Packages @("c-theme-dialogo") }
    "bandeja" {
        Write-Error @"
ERRO: o alvo 'bandeja' ainda nao foi portado para Rust. / ERROR: target 'bandeja' has not been ported to Rust yet.
Original: src/tools/bandeja_teste.cpp — nao existe crate Rust correspondente.
There is no corresponding Rust crate yet (see COVERAGE.md).
"@
        exit 1
    }
}
