# Run explicitly in a Windows development environment. Never installs tools,
# creates CI jobs, or launches the interactive application.
[CmdletBinding()]
param([switch]$Locked)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows is required for native verification.' }
foreach ($tool in @('cargo', 'rustc', 'node')) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        throw "$tool is unavailable. Use the existing development toolchain; this script does not install it."
    }
}
function Invoke-Checked {
    param([string]$Program, [string[]]$Arguments)
    Write-Host ''
    Write-Host "> $Program $($Arguments -join ' ')"
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program exited with code $LASTEXITCODE" }
}
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ($Locked -and -not (Test-Path 'Cargo.lock')) { throw 'Cargo.lock is required for -Locked.' }
    $cargoFlags = @()
    if ($Locked) { $cargoFlags += '--locked' }
    $osInfo = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    Write-Host "Windows build $($osInfo.CurrentBuildNumber), version $($osInfo.DisplayVersion)"
    if ($osInfo.CurrentBuildNumber -ne '19045') { Write-Warning 'The MVP acceptance target is Windows 10 22H2 (19045); verify separately on that target.' }
    Invoke-Checked 'rustc' @('-vV')
    Invoke-Checked 'cargo' @('--version')
    Invoke-Checked 'node' @('--version')
    Invoke-Checked 'node' @('tests/ui-contract.cjs')
    Invoke-Checked 'cargo' (@('test', '-p', 'opensill-core') + $cargoFlags)
    Invoke-Checked 'cargo' (@('check', '-p', 'opensill-desktop') + $cargoFlags)
    Invoke-Checked 'cargo' (@('test', '-p', 'opensill-desktop') + $cargoFlags)
    Invoke-Checked 'cargo' (@('build', '-p', 'opensill-desktop') + $cargoFlags)
    Write-Host ''
    Write-Host 'Local source checks and debug build completed. Interactive Windows acceptance is separate.'
}
finally {
    Pop-Location
}
