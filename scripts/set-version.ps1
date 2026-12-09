# Sets the app version everywhere: .\scripts\set-version.ps1 0.2.1
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') { Write-Error "Ungültige Version: $Version"; exit 1 }
$root = Split-Path $PSScriptRoot -Parent
function Set-JsonVersion($path) {
  $text = Get-Content $path -Raw
  $new = [regex]::Replace($text, '("version"\s*:\s*")[^"]+(")', "`${1}$Version`${2}", 1)
  [IO.File]::WriteAllText($path, $new)
}
Set-JsonVersion "$root/app/src-tauri/tauri.conf.json"
Set-JsonVersion "$root/app/package.json"
$cargo = "$root/Cargo.toml"
$text = Get-Content $cargo -Raw
$text = [regex]::Replace($text, '(?m)^(version\s*=\s*")[^"]+(")', "`${1}$Version`${2}", 1)
[IO.File]::WriteAllText($cargo, $text)
Push-Location "$root/app"; npm install --package-lock-only --no-audit --no-fund | Out-Null; Pop-Location
cargo update --workspace --offline 2>$null | Out-Null
Write-Host "Version auf $Version gesetzt. Danach: git commit, git tag v$Version, git push --follow-tags"
