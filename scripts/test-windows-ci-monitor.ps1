# Exercise the actual child monitor and failure propagation.
param([Parameter(Mandatory=$true)][string]$LogDirectory)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-ci-monitor.ps1')
$ps = Get-Command powershell.exe -CommandType Application | Select-Object -First 1
$fixture = @'
[Console]::WriteLine('START workspace-tests')
[Console]::Out.Flush()
Start-Sleep -Milliseconds 1300
[Console]::Write('PASS workspace-tests')
[Console]::Out.Flush()
Start-Sleep -Milliseconds 1300
[Console]::WriteLine(' C:\private\fixture')
[Console]::WriteLine('FAIL workspace-tests (exit 7)')
[Console]::Error.WriteLine('C:\private\stderr')
exit 7
'@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($fixture))
$seen = New-Object 'System.Collections.Generic.List[string]'
$observe = { param($Line) $seen.Add($Line) }.GetNewClosure()
$code = Invoke-OpenSillMonitoredProcess -Exe $ps.Source -Arguments @('-NoProfile','-NonInteractive','-EncodedCommand',$encoded) -WorkingDirectory $PSScriptRoot -OutLog (Join-Path $LogDirectory 'monitor-test.out') -ErrLog (Join-Path $LogDirectory 'monitor-test.err') -Label verification -OnStatus $observe
if ($code -ne 7 -or ($seen -join '|') -cne 'START workspace-tests|FAIL workspace-tests (exit 7)') {
    throw 'CI monitor failed to preserve exit status or filter complete lines.'
}
if (-not (Test-OpenSillPublicStatus 'PASS portable build') -or (Test-OpenSillPublicStatus 'PASS portable build C:\private')) {
    throw 'CI monitor allowlist failed.'
}
Write-Host 'PASS CI monitor self-test.'
