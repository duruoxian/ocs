$ErrorActionPreference = 'Stop'

$asset = 'ocs-windows-x86_64.exe'
$url = "https://github.com/duruoxian/ocs/releases/latest/download/$asset"
$bin = Join-Path $HOME '.local\bin'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N'))
$exe = Join-Path $bin 'ocs.exe'

try {
    New-Item -ItemType Directory -Force -Path $bin | Out-Null
    Invoke-WebRequest -Uri $url -OutFile $tmp
    Move-Item -LiteralPath $tmp -Destination $exe -Force
} finally {
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
}

$launcher = @'
$exe = Join-Path $PSScriptRoot 'ocs.exe'
& $exe @args
exit $LASTEXITCODE
'@
Set-Content -LiteralPath (Join-Path $bin 'ocs.ps1') -Value $launcher -Encoding UTF8
$shim = @'
@echo off
"%~dp0ocs.exe" %*
'@
Set-Content -LiteralPath (Join-Path $bin 'ocs.cmd') -Value $shim -Encoding ASCII

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$parts = @($userPath -split ';' | Where-Object { $_ -ne '' })
if ($parts -notcontains $bin) {
    [Environment]::SetEnvironmentVariable('Path', (($parts + $bin) -join ';'), 'User')
    Write-Host "Installed ocs to $exe and added $bin to the user PATH. Reopen your terminal."
} else {
    Write-Host "Installed ocs to $exe."
}
Write-Host 'Requires fzf >= 0.68 and session data from opencode, Claude Code, or Codex.'
