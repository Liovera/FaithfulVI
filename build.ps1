# Builds FaithfulVI into dist\:
#   "FaithfulVI Setup <version>.exe" (embeds PlayGTAVI.exe and faithfulvi_title.dll)
# Needs Rust (MSVC toolchain, picked by rust-toolchain.toml) and Visual Studio Build Tools with C++ (linker and rc.exe).
# The version comes from Cargo.toml ([workspace.package] version).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
# The setup embeds the other two, so they go first
cargo build --release -p faithfulvi_title -p PlayGTAVI
if ($LASTEXITCODE) { throw "cargo failed on the launcher ($LASTEXITCODE)" }
cargo build --release -p installer
if ($LASTEXITCODE) { throw "cargo failed on the setup ($LASTEXITCODE)" }

$version = (Select-String Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
New-Item -ItemType Directory -Force dist | Out-Null
$out = "dist\FaithfulVI Setup $version.exe"
Copy-Item target\release\setup.exe $out -Force
Get-Item $out
