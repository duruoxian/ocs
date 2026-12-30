#!/usr/bin/env pwsh
$ErrorActionPreference = 'Stop'
& cargo run --quiet --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml') -- @args
exit $LASTEXITCODE
