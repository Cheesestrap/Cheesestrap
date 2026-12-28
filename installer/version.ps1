# Prints the version from Cargo.toml, the one place it lives.
$ErrorActionPreference = "Stop"

$toml = Get-Content (Join-Path $PSScriptRoot "..\Cargo.toml") -Raw
if ($toml -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"') { throw "no version in Cargo.toml" }
$Matches[1]
