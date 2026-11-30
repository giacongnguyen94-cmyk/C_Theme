$ErrorActionPreference = 'SilentlyContinue'
$root = Split-Path $PSScriptRoot -Parent
$f = Join-Path $root 'bin\versao.txt'
$tag = ''
if (-not $tag -and (Test-Path $f)) { $tag = (@(Get-Content $f))[0].Trim() }
if (-not $tag) { exit 0 }
$sha = (git -C $root rev-parse HEAD 2>$null)
if ($sha) { $sha = $sha.Trim() } else { $sha = '' }
Set-Content -Encoding utf8 $f @($tag, $sha, (Get-Date -Format 'yyyy-MM-dd HH:mm'))
