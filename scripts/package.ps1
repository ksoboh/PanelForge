# Builds a full PanelForge release into dist\:
#   dist\PanelForge\              the app folder (what the installer puts in Program Files)
#   dist\PanelForge-portable.zip  that folder + PawnIO_setup.exe
#   dist\PanelForge-Setup.exe     one-click installer (Inno Setup 6)
# Usage (from anywhere):  powershell -ExecutionPolicy Bypass -File scripts\package.ps1
# Needs: Rust (stable, msvc), .NET SDK 8+ (only to fetch the LHM NuGet package), Inno Setup 6.
# Everything it downloads is checked against a pinned SHA-256.
param(
  [string]$LhmVersion = '0.9.6',
  [switch]$NoInstaller
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root 'dist'
$app = Join-Path $dist 'PanelForge'
$dl = Join-Path $root 'target\downloads'

# Pinned third-party binaries (bump the version AND the hash together).
$downloads = @(
  @{ Name = 'PresentMon.exe'; Url = 'https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe'
     Sha = 'b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af' },
  @{ Name = 'PawnIO_setup.exe'; Url = 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe'
     Sha = '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032' }
)

function Step($m) { Write-Host "`n== $m" -ForegroundColor Cyan }
function Run($exe) { & $exe @args; if ($LASTEXITCODE) { throw "$exe $args failed ($LASTEXITCODE)" } }

$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "PanelForge $version"

Step 'Downloads (pinned SHA-256)'
New-Item -ItemType Directory -Force $dl | Out-Null
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
foreach ($d in $downloads) {
  $f = Join-Path $dl $d.Name
  if (-not (Test-Path $f) -or (Get-FileHash $f -Algorithm SHA256).Hash -ne $d.Sha) {
    Write-Host "downloading $($d.Url)"
    Invoke-WebRequest $d.Url -OutFile $f -UseBasicParsing
  }
  $h = (Get-FileHash $f -Algorithm SHA256).Hash
  if ($h -ne $d.Sha) { Remove-Item $f; throw "$($d.Name): SHA-256 $h does not match the pinned $($d.Sha)" }
  Write-Host "ok $($d.Name)"
}

Step 'cargo build --release'
Push-Location $root
try { Run cargo build --release --locked -p panelforge } finally { Pop-Location }

Step "LibreHardwareMonitorLib $LhmVersion from NuGet"
# A throwaway net472 project: restoring it pulls LHM and all its dependencies into bin\.
$nu = Join-Path $root 'target\lhm-nuget'
Remove-Item $nu -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $nu | Out-Null
@"
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net472</TargetFramework>
    <RuntimeIdentifier>win-x64</RuntimeIdentifier>
    <CopyLocalLockFileAssemblies>true</CopyLocalLockFileAssemblies>
    <GenerateDocumentationFile>false</GenerateDocumentationFile>
  </PropertyGroup>
  <ItemGroup><PackageReference Include="LibreHardwareMonitorLib" Version="$LhmVersion" /></ItemGroup>
</Project>
"@ | Set-Content "$nu\lhm.csproj" -Encoding utf8
'class Empty {}' | Set-Content "$nu\Empty.cs" -Encoding utf8
Run dotnet build "$nu\lhm.csproj" -c Release -o "$nu\bin" --nologo -v q
Remove-Item "$nu\bin\lhm.*"   # the empty project's own output

Step 'Assemble dist\PanelForge'
Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $app | Out-Null
Copy-Item "$root\target\release\panelforge.exe", "$root\branding\panelforge.ico" $app
# console front: terminals run panelforge.com first (PATHEXT), so CLI commands wait and print
Copy-Item "$root\target\release\panelforge-console.exe" "$app\panelforge.com"
& "$root\crates\sensors-lhm\helper\build.ps1" -LhmDir "$nu\bin" -Out "$app\lhm"
Get-ChildItem "$app\lhm" -Include *.pdb, *.xml -Recurse | Remove-Item
Copy-Item "$dl\PresentMon.exe" $app
Copy-Item "$root\themes" $app -Recurse
Get-ChildItem "$app\themes" -Directory -Recurse -Filter source | Remove-Item -Recurse   # theme build sources (skull-stare-red's model is non-commercial): never shipped
Copy-Item "$root\icons" $app -Recurse
Remove-Item "$app\icons\*.py"   # icon generator: source only
Copy-Item "$root\LICENSE", "$root\LICENSE-ASSETS.md", "$root\TRADEMARK.md", "$root\THIRD-PARTY-NOTICES" $app
Push-Location $root
try {
  $crates = cargo tree -p panelforge -e normal --target x86_64-pc-windows-msvc --prefix none -f '{p}  {l}' |
    Where-Object { $_ -notmatch '^panelforge' -and $_ -notmatch '\(\*\)$' } | Sort-Object -Unique
} finally { Pop-Location }
Add-Content "$app\THIRD-PARTY-NOTICES" (($crates | ForEach-Object { "  $_" }) -join "`r`n")
New-Item -ItemType Directory -Force "$app\licenses" | Out-Null
Copy-Item "$root\crates\sensors-fps\third_party\PresentMon\LICENSE.txt" "$app\licenses\PresentMon-MIT.txt"
Copy-Item "$root\installer\licenses\*" "$app\licenses\"

Step 'PanelForge-portable.zip'
$zipDir = Join-Path $dist 'zip'
New-Item -ItemType Directory -Force $zipDir | Out-Null
Copy-Item $app $zipDir -Recurse
Copy-Item "$dl\PawnIO_setup.exe" "$zipDir\PanelForge\"
Copy-Item "$root\installer\PORTABLE-README.txt" "$zipDir\PanelForge\README.txt"
Compress-Archive "$zipDir\PanelForge" "$dist\PanelForge-portable.zip" -CompressionLevel Optimal
Remove-Item $zipDir -Recurse -Force

if (-not $NoInstaller) {
  Step 'PanelForge-Setup.exe (Inno Setup)'
  $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") |
    Where-Object { Test-Path $_ } | Select-Object -First 1
  if (-not $iscc) { throw 'Inno Setup 6 not found: winget install JRSoftware.InnoSetup' }
  Run $iscc /Q "/DAppVersion=$version" "/DSrc=$app" "/DPawnIO=$dl\PawnIO_setup.exe" "/O$dist" "$root\installer\PanelForge.iss"
}

Step 'Sizes vs SPEC budgets (download < 15 MB)'
$mb = { param($b) '{0,6:N2} MB' -f ($b / 1MB) }
$size = { param($p) (Get-ChildItem $p -Recurse -File | Measure-Object Length -Sum).Sum }
"panelforge.exe + .com " + (& $mb ((Get-Item "$app\panelforge.exe").Length + (Get-Item "$app\panelforge.com").Length))
"lhm\                  " + (& $mb (& $size "$app\lhm"))
"PresentMon.exe        " + (& $mb (Get-Item "$app\PresentMon.exe").Length)
"themes\ + icons\      " + (& $mb ((& $size "$app\themes") + (& $size "$app\icons")))
"dist\PanelForge (raw) " + (& $mb (& $size $app))
foreach ($f in 'PanelForge-portable.zip', 'PanelForge-Setup.exe') {
  $p = Join-Path $dist $f
  if (Test-Path $p) {
    $len = (Get-Item $p).Length
    $ok = if ($len -lt 15MB) { 'OK (< 15 MB)' } else { 'OVER BUDGET' }
    '{0,-22}{1}  {2}' -f $f, (& $mb $len), $ok
  }
}
