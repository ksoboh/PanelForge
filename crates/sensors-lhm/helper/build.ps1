# Builds the LHM helper into <Out> (default: target\debug\lhm next to panelforge.exe).
# Needs only Windows' built-in .NET Framework 4.8 compiler. LibreHardwareMonitorLib.dll and
# its dependencies come from an LHM release folder (-LhmDir); shortcut: defaults to the
# winget install, later take them from the LibreHardwareMonitorLib NuGet package.
param(
  [string]$LhmDir = "$env:LOCALAPPDATA\Microsoft\WinGet\Packages\LibreHardwareMonitor.LibreHardwareMonitor_Microsoft.Winget.Source_8wekyb3d8bbwe",
  [string]$Out = "$PSScriptRoot\..\..\..\target\debug\lhm"
)
$ErrorActionPreference = 'Stop'
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
New-Item -ItemType Directory -Force $Out | Out-Null
# Only what LibreHardwareMonitorLib needs (no LHM UI libraries).
$skip = 'Aga.Controls.dll','OxyPlot.dll','OxyPlot.WindowsForms.dll','Microsoft.Win32.TaskScheduler.dll'
Get-ChildItem $LhmDir -Filter *.dll | Where-Object { $skip -notcontains $_.Name } | Copy-Item -Destination $Out -Force
# Version resource (SignPath needs it) from the workspace version; icon from branding\ if present.
$root = Resolve-Path "$PSScriptRoot\..\..\.."
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$info = Join-Path ([IO.Path]::GetTempPath()) "PanelForgeLhm.AssemblyInfo.cs"
@"
[assembly: System.Reflection.AssemblyTitle("PanelForge sensor helper (LibreHardwareMonitor)")]
[assembly: System.Reflection.AssemblyProduct("PanelForge")]
[assembly: System.Reflection.AssemblyCompany("PanelForge contributors")]
[assembly: System.Reflection.AssemblyCopyright("Copyright (C) 2026 PanelForge contributors. GPL-3.0-or-later")]
[assembly: System.Reflection.AssemblyVersion("$version.0")]
[assembly: System.Reflection.AssemblyFileVersion("$version.0")]
[assembly: System.Reflection.AssemblyInformationalVersion("$version")]
"@ | Set-Content -Encoding ascii $info
$icon = "$root\branding\panelforge.ico"
$iconArg = if (Test-Path $icon) { "/win32icon:$icon" } else { $null }
& $csc /nologo /optimize+ /target:exe /platform:anycpu $iconArg /out:"$Out\PanelForgeLhm.exe" /r:"$Out\LibreHardwareMonitorLib.dll" "$PSScriptRoot\PanelForgeLhm.cs" $info
if ($LASTEXITCODE) { throw "csc failed" }
Copy-Item "$PSScriptRoot\PanelForgeLhm.exe.config" "$Out\" -Force
Write-Output "built $Out\PanelForgeLhm.exe"
