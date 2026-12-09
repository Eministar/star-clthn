# Prints the release notes for a tag: the matching section of CHANGELOG.md
# ("## v0.2.1" or "## [0.2.1]"), otherwise the commit subjects since the previous tag.
param([Parameter(Mandatory)][string]$Tag)
$root = Split-Path $PSScriptRoot -Parent
$ver = $Tag -replace '^v', ''
$log = Join-Path $root 'CHANGELOG.md'
if (Test-Path $log) {
  $lines = Get-Content $log
  $start = -1
  for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match "^##\s+\[?v?$([regex]::Escape($ver))\]?(\s|$)") { $start = $i + 1; break }
  }
  if ($start -ge 0) {
    $out = @()
    for ($i = $start; $i -lt $lines.Count -and $lines[$i] -notmatch '^##\s'; $i++) { $out += $lines[$i] }
    $text = ($out -join "`n").Trim()
    if ($text) { $text; exit 0 }
  }
}
$prev = git describe --tags --abbrev=0 "$Tag^" 2>$null
$range = if ($prev) { "$prev..$Tag" } else { $Tag }
"## Neuerungen"
git log --no-merges --pretty=format:'- %s' $range
