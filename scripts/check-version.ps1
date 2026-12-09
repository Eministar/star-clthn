# Fails if the tag (v0.2.1) does not match the versions in tauri.conf.json,
# app/package.json and the Cargo workspace.
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$want = $Tag -replace '^v', ''
$conf = (Get-Content "$root/app/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$pkg = (Get-Content "$root/app/package.json" -Raw | ConvertFrom-Json).version
$cargo = (Select-String -Path "$root/Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$bad = @()
if ($conf -ne $want) { $bad += "tauri.conf.json: $conf" }
if ($pkg -ne $want) { $bad += "app/package.json: $pkg" }
if ($cargo -ne $want) { $bad += "Cargo.toml: $cargo" }
if ($bad.Count) {
  Write-Error "Tag $Tag passt nicht zur Version ($want erwartet): $($bad -join ', '). Version mit scripts/set-version.ps1 setzen."
  exit 1
}
Write-Host "Version $want ok"
