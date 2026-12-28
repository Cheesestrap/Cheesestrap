# Writes installer\output\version.txt, the file the app reads to find updates.
#
# It ships as a release asset right next to the setup it describes. The app
# refuses the setup when the sha256 does not match, so this has to run after the
# setup is built and on the very file that gets uploaded.
#
# Run: powershell -File installer\make-version-txt.ps1 -Version 2026-10-08-1436
param([string]$Version = $env:CHEESESTRAP_VERSION)

$ErrorActionPreference = "Stop"

if (-not $Version) { throw "no version given, run stamp-version.ps1 first" }

$out = Join-Path $PSScriptRoot "output"
$setup = Get-Item (Join-Path $out "Cheesestrap-Setup-$Version-x64.exe")
$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()

@(
    "version=$Version"
    "file=$($setup.Name)"
    "size=$($setup.Length)"
    "sha256=$hash"
) | Set-Content (Join-Path $out "version.txt") -Encoding ascii

Get-Content (Join-Path $out "version.txt")
