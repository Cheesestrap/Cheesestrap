# Full local release build: compile, wrap in a setup.
#
# Run from anywhere:
#   powershell -ExecutionPolicy Bypass -File installer\build-release.ps1
#
# The version comes from Cargo.toml.

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$version = & (Join-Path $PSScriptRoot "version.ps1")

Write-Host "== building the app =="
Push-Location $root
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "cargo build failed" }

Write-Host "== building the setup =="
$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) {
    $iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
}
if (-not (Test-Path $iscc)) { Pop-Location; throw "ISCC.exe not found" }

# nothing from an earlier build may end up in version.txt
$out = Join-Path $PSScriptRoot "output"
Remove-Item (Join-Path $out "*.exe") -Force -ErrorAction SilentlyContinue

& $iscc /Qp "/DMyAppVersion=$version" (Join-Path $PSScriptRoot "Cheesestrap.iss")
if ($LASTEXITCODE -ne 0) { Pop-Location; throw "ISCC failed" }
Pop-Location

& (Join-Path $PSScriptRoot "make-version-txt.ps1") -Version $version

Get-ChildItem (Join-Path $PSScriptRoot "output") -Filter "*.exe" |
    ForEach-Object { Write-Host "built $($_.Name) $([math]::Round($_.Length / 1MB, 1))MB" }