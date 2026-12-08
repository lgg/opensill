# Exercise the actual child monitor and failure propagation.
param([Parameter(Mandatory=$true)][string]$LogDirectory)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-ci-monitor.ps1')
$ps = Get-Command powershell.exe -CommandType Application | Select-Object -First 1
$ack = Join-Path $LogDirectory 'monitor-test.ack'
if (Test-Path -LiteralPath $ack) { throw 'Monitor fixture already exists.' }
$ackEncoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($ack))
$fixture = @'
[Console]::WriteLine('START workspace-tests')
[Console]::Out.Flush()
$ack = [Text.Encoding]::Unicode.GetString([Convert]::FromBase64String('__ACK__'))
$clock = [Diagnostics.Stopwatch]::StartNew()
while (-not [IO.File]::Exists($ack) -and $clock.Elapsed.TotalSeconds -lt 15) {
    Start-Sleep -Milliseconds 100
}
if (-not [IO.File]::Exists($ack)) { exit 8 }
[Console]::Write('PASS workspace-tests')
[Console]::Out.Flush()
Start-Sleep -Milliseconds 1300
[Console]::WriteLine(' C:\private\fixture')
[Console]::WriteLine('FAIL workspace-tests (exit 7)')
[Console]::Error.WriteLine('C:\private\stderr')
[Console]::Write('PASS portable build')
[Console]::Out.Flush()
exit 7
'@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($fixture.Replace('__ACK__',$ackEncoded)))
$seen = New-Object 'System.Collections.Generic.List[string]'
$observe = {
    param($Line)
    $seen.Add($Line)
    if ($Line -ceq 'START workspace-tests') { [IO.File]::WriteAllText($ack,'observed') }
}.GetNewClosure()
$code = Invoke-OpenSillMonitoredProcess -Exe $ps.Source -Arguments @('-NoProfile','-NonInteractive','-EncodedCommand',$encoded) -WorkingDirectory $PSScriptRoot -OutLog (Join-Path $LogDirectory 'monitor-test.out') -ErrLog (Join-Path $LogDirectory 'monitor-test.err') -Label verification -OnStatus $observe
if ($code -ne 7 -or -not [IO.File]::Exists($ack) -or ($seen -join '|') -cne 'START workspace-tests|FAIL workspace-tests (exit 7)') {
    throw 'CI monitor failed to preserve exit status or filter complete lines.'
}
if (-not (Test-OpenSillPublicStatus 'PASS portable build') -or (Test-OpenSillPublicStatus 'PASS portable build C:\private')) {
    throw 'CI monitor allowlist failed.'
}
. (Join-Path $PSScriptRoot 'windows-release-contract.ps1')
if ((Get-OpenSillReleaseTag '1.2.3' $false 'v1.2.3' 'push' 'release: publish portable v1.2.3') -cne 'v1.2.3') { throw 'Release version contract failed.' }
if ((Get-OpenSillReleaseTag '2.0.0' $false 'v2.0.0' 'workflow_dispatch' '') -cne 'v2.0.0') { throw 'Manual release version contract failed.' }
foreach ($case in @(
    @{ V='1.2.3'; B=$false; R='v1.2.4'; E='push'; M='release: publish portable v1.2.3' },
    @{ V='1.2.3'; B=$true; R='v1.2.3'; E='push'; M='release: publish portable v1.2.3' },
    @{ V='1.2.3'; B=$false; R='v1.2.3'; E='push'; M='release: publish portable v1.2.3 extra' },
    @{ V='1.2.3'; B=$false; R='v1.2.3'; E='pull_request'; M='release: publish portable v1.2.3' },
    @{ V='../1'; B=$false; R='v../1'; E='workflow_dispatch'; M='' }
)) {
    $rejected = $false
    try { $null = Get-OpenSillReleaseTag $case.V $case.B $case.R $case.E $case.M } catch { $rejected = $true }
    if (-not $rejected) { throw 'Unsafe release request accepted.' }
}
$recovery = [pscustomobject]@{tag='v1.2.3';source=('a'*40);sha256=('b'*64);bytes=4096;run=1234}
Assert-OpenSillRecovery $recovery 'v1.2.3' 'release: recover portable v1.2.3'
$rejected = $false
try { Assert-OpenSillRecovery $recovery 'v1.2.4' 'release: recover portable v1.2.4' } catch { $rejected = $true }
if (-not $rejected) { throw 'Mismatched recovery version accepted.' }
foreach ($bad in @(
    [pscustomobject]@{tag='v1.2.3';source=('a'*39);sha256=('b'*64);bytes=4096;run=1234},
    [pscustomobject]@{tag='v1.2.3';source=('a'*40);sha256=('b'*63);bytes=4096;run=1234},
    [pscustomobject]@{tag='v1.2.3';source=('a'*40);sha256=('b'*64);bytes=1;run=1234},
    [pscustomobject]@{tag='v1.2.3';source=('a'*40);sha256=('b'*64);bytes=4096;run='invalid'}
)) {
    $rejected = $false
    try { Assert-OpenSillRecovery $bad 'v1.2.3' 'release: recover portable v1.2.3' } catch { $rejected = $true }
    if (-not $rejected) { throw 'Invalid recovery evidence accepted.' }
}
$asset = [pscustomobject]@{name='portable.exe';state='uploaded';size=4096;digest=('sha256:' + ('b'*64))}
if (-not (Test-OpenSillReleaseAsset $asset 'portable.exe' 4096 ('b'*64))) { throw 'Exact release asset rejected.' }
if (Test-OpenSillReleaseAsset $asset 'portable.exe' 4096 ('c'*64)) { throw 'Wrong asset digest accepted.' }
Assert-OpenSillRecoveryPaths @('.github/workflows/windows-build.yml','docs/WINDOWS-ACCEPTANCE.md','scripts/publish-portable-preview.ps1')
Assert-OpenSillRecoveryPaths @()
foreach ($path in @('Cargo.lock','Cargo.toml','src-tauri/build.rs','ui/style.css','tests/ui-contract.cjs','scripts/new-build-input.ps1','.github/workflows/unknown.yml','docs/ROADMAP.md')) {
    $rejected = $false
    try { Assert-OpenSillRecoveryPaths @($path) } catch { $rejected = $true }
    if (-not $rejected) { throw 'Changed product or unapproved path accepted for recovery.' }
}
Assert-OpenSillReleaseHead ('a'*40) ('a'*40)
$rejected = $false
try { Assert-OpenSillReleaseHead ('b'*40) ('a'*40) } catch { $rejected = $true }
if (-not $rejected) { throw 'Stale release revision accepted.' }
Write-Host 'PASS CI monitor and release request self-tests.'
