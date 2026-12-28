# Writes installer\output\version.txt, the file the app reads to find updates.
#
# It ships as a release asset right next to the setup it describes. The app
# refuses the setup when the sha256 does not match, so this has to run after the
# setup is built and on the very file that gets uploaded.
#
# Run: powershell -File installer\make-version-txt.ps1
param([string]$Version = (& (Join-Path $PSScriptRoot "version.ps1")))

$ErrorActionPreference = "Stop"

$out = Join-Path $PSScriptRoot "output"
$setup = Get-Item (Join-Path $out "Cheesestrap-Setup.exe")
$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()

# builds from before 2.0.0 were numbered by date and only read `version`, this
# one is higher than any of theirs. see parse_version_txt in src\update.rs
@(
    "app=$Version"
    "version=9999-$($Version.Replace('.', '-'))"
    "file=$($setup.Name)"
    "size=$($setup.Length)"
    "sha256=$hash"
) | Set-Content (Join-Path $out "version.txt") -Encoding ascii

Get-Content (Join-Path $out "version.txt")
