# Packs the Windows build into an unsigned MSIX for the Microsoft Store.
# Run after `cargo tauri build` and stage_sidecars.py on Windows. The Store
# signs the package with the identity Partner Center assigns, so -Name and
# -Publisher must be the values from Partner Center > Product identity.
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [string]$Name = "Hutch.Preview",
  [string]$Publisher = "CN=Hutch Preview",
  [string]$PublisherDisplay = "Hutch",
  [string]$OutDir = "target/release/bundle/msix"
)
$ErrorActionPreference = "Stop"

if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Version must look like 0.1.0, not $Version" }
$packageVersion = "$Version.0"
$root = Resolve-Path (Join-Path $PSScriptRoot "../..")
$triple = "x86_64-pc-windows-msvc"
$binaries = Join-Path $root "clients/desktop/src-tauri/binaries"

$makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" |
  Sort-Object FullName | Select-Object -Last 1
if (-not $makeappx) { throw "makeappx.exe was not found; install the Windows SDK" }

$layout = Join-Path $root "target/msix-layout"
if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
New-Item -ItemType Directory -Force -Path (Join-Path $layout "engine"), (Join-Path $layout "Assets") | Out-Null

Copy-Item (Join-Path $root "target/release/hutch-desktop.exe") (Join-Path $layout "Hutch.exe")
foreach ($sidecar in "hutch-daemon", "hutch-tui") {
  Copy-Item (Join-Path $binaries "$sidecar-$triple.exe") (Join-Path $layout "$sidecar.exe")
}
# The practice helper is a binary of the desktop crate, built beside it.
Copy-Item (Join-Path $root "target/release/hutch-practice-acp.exe") (Join-Path $layout "hutch-practice-acp.exe")
$engine = Get-ChildItem (Join-Path $binaries "engine") -Filter "zeroclaw-*"
if ($engine.Count -ne 1) { throw "expected one pinned engine archive in binaries/engine, found $($engine.Count)" }
Copy-Item $engine.FullName (Join-Path $layout "engine")
Copy-Item (Join-Path $root "packaging/msix/Assets/*.png") (Join-Path $layout "Assets")

$manifest = Get-Content (Join-Path $root "packaging/msix/AppxManifest.xml") -Raw
$manifest = $manifest.Replace("@@NAME@@", $Name).Replace("@@PUBLISHER@@", $Publisher)
$manifest = $manifest.Replace("@@VERSION@@", $packageVersion).Replace("@@PUBLISHER_DISPLAY@@", $PublisherDisplay)
Set-Content -Path (Join-Path $layout "AppxManifest.xml") -Value $manifest -Encoding UTF8

New-Item -ItemType Directory -Force -Path (Join-Path $root $OutDir) | Out-Null
$output = Join-Path $root "$OutDir/Hutch_${Version}_x64.msix"
& $makeappx.FullName pack /d $layout /p $output /o
if ($LASTEXITCODE -ne 0) { throw "makeappx failed with exit code $LASTEXITCODE" }
Write-Output $output
