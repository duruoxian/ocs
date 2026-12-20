#!/usr/bin/env pwsh
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'target\release\ocs.exe'
if (-not (Test-Path -LiteralPath $exe)) {
    Write-Error 'Rust binary not found. Build it first with: cargo build --release'
    exit 1
}
& $exe @args
exit $LASTEXITCODE
