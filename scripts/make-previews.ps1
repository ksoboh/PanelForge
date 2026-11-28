# Regenerates the README theme previews: one GIF per theme folder in themes\, recorded with
# sample data (same values every run, no hardware needed) into docs\screenshots\<theme>.gif.
# Usage:  powershell -ExecutionPolicy Bypass -File scripts\make-previews.ps1 [-Seconds 5] [-Theme skull-stare-red]
param(
  [int]$Seconds = 5,          # short loop keeps each GIF small; the backgrounds loop every few seconds anyway
  [string]$Theme = '',        # only this theme (folder name); default all
  [int]$WarnKB = 1500         # GitHub READMEs stay fast below ~1.5 MB per image
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'docs\screenshots'
# the console front (shipped as panelforge.com): waits for the windowless panelforge.exe and prints its output
$exe = Join-Path $root 'target\release\panelforge-console.exe'

Push-Location $root
try { cargo build --release --locked -p panelforge; if ($LASTEXITCODE) { throw 'cargo build failed' } } finally { Pop-Location }
if (-not ((& $exe --help 2>&1) -match '--record')) { throw "$exe has no --record yet (Core adds it)" }

$themes = Get-ChildItem (Join-Path $root 'themes') -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'theme.toml') }
if ($Theme) { $themes = $themes | Where-Object Name -eq $Theme; if (-not $themes) { throw "no theme folder '$Theme'" } }

$failed = 0
foreach ($t in $themes) {
  $gif = Join-Path $out "$($t.Name).gif"
  & $exe --theme $t.FullName --record $gif --seconds $Seconds --sample-data
  if ($LASTEXITCODE -or -not (Test-Path $gif)) { Write-Warning "$($t.Name): recording failed"; $failed++; continue }
  $kb = [math]::Round((Get-Item $gif).Length / 1KB)
  $note = if ($kb -gt $WarnKB) { "  (over $WarnKB KB: try -Seconds 3)" } else { '' }
  '{0,-18} {1,6} KB{2}' -f $t.Name, $kb, $note
}
if ($failed) { throw "$failed theme(s) failed" }
