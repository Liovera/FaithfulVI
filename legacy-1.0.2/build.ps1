# Builds mods\liovera_title.dll and PlayGTAVI.exe (into the game folder) and "Liovera GTA VI Launcher Setup <version>.exe"
# (the setup, with the files it installs embedded). C# uses the .NET Framework compiler built into Windows; the mod needs MSVC.
$root = Split-Path $PSScriptRoot
$fw = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319"

$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'MSVC (Visual Studio Build Tools with C++) is needed for the mod DLL' }
New-Item -ItemType Directory -Force "$root\mods" | Out-Null
cmd /c "`"$vs\VC\Auxiliary\Build\vcvars64.bat`" >nul 2>&1 && rc /nologo /i `"$root`" /fo `"$env:TEMP\liovera_title.res`" `"$PSScriptRoot\liovera_title.rc`" && cl /nologo /O2 /W3 /MT /LD `"$PSScriptRoot\liovera_title.c`" `"$env:TEMP\liovera_title.res`" user32.lib /Fo`"$env:TEMP\\`" /Fe`"$root\mods\liovera_title.dll`" /link /NOIMPLIB /NOEXP"
if ($LASTEXITCODE) { throw "cl failed on liovera_title ($LASTEXITCODE)" }

& "$fw\csc.exe" /nologo /codepage:65001 /target:winexe /optimize "/out:$root\PlayGTAVI.exe" "/win32icon:$root\VI_logo.ico" "$PSScriptRoot\PlayGTAVI.cs"
if ($LASTEXITCODE) { throw "csc failed on PlayGTAVI ($LASTEXITCODE)" }

$version = '1.0.2'  # keep in sync with the assembly attributes in Setup.cs and PlayGTAVI.cs
$out = Join-Path $root "Liovera GTA VI Launcher Setup $version.exe"
& "$fw\csc.exe" /nologo /codepage:65001 /target:winexe /optimize "/out:$out" `
    "/win32icon:$root\VI_logo.ico" /r:Microsoft.CSharp.dll /r:System.Core.dll /r:System.Xaml.dll `
    "/r:$fw\WPF\PresentationFramework.dll" "/r:$fw\WPF\PresentationCore.dll" "/r:$fw\WPF\WindowsBase.dll" `
    "/resource:$PSScriptRoot\discord_presence.ps1,discord_presence.ps1" "/resource:$root\VI_logo.ico,VI_logo.ico" `
    "/resource:$root\PlayGTAVI.exe,PlayGTAVI.exe" "/resource:$root\mods\liovera_title.dll,liovera_title.dll" `
    "$PSScriptRoot\Setup.cs"
if ($LASTEXITCODE) { throw "csc failed on setup ($LASTEXITCODE)" }
Get-Item "$root\mods\liovera_title.dll", "$root\PlayGTAVI.exe", $out
