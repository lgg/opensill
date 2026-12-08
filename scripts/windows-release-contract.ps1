# The version and explicit request must agree before any release work.
function Get-OpenSillReleaseTag([string]$Version, [bool]$BundleActive, [string]$Request, [string]$Event, [string]$Message) {
    if ($Version -cnotmatch '^(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\.(0|[1-9][0-9]{0,3})\z' -or $BundleActive) {
        throw 'Invalid portable release configuration.'
    }
    $tag = 'v' + $Version
    if ($Request.Trim() -cne $tag) { throw 'Release request does not match the application version.' }
    if ($Event -ceq 'push') {
        if ($Message.TrimEnd([char[]]@([char]13,[char]10)) -cne ('release: publish portable ' + $tag)) { throw 'Unexpected release commit message.' }
    } elseif ($Event -cne 'workflow_dispatch') { throw 'Unsupported release event.' }
    return $tag
}

# Recovery authorizes only the bytes attested by the failed publication run.
function Assert-OpenSillRecovery($Request, [string]$Tag, [string]$Message) {
    if ($Request.tag -cne $Tag -or
        $Request.source -cnotmatch '^[0-9a-f]{40}\z' -or
        $Request.sha256 -cnotmatch '^[0-9A-Fa-f]{64}\z' -or
        ($Request.bytes -isnot [int] -and $Request.bytes -isnot [long]) -or $Request.bytes -lt 4096 -or $Request.bytes -gt 250MB -or
        ([string]$Request.run) -cnotmatch '^[1-9][0-9]{0,15}\z' -or
        $Message.TrimEnd([char[]]@([char]13,[char]10)) -cne ('release: recover portable ' + $Tag)) {
        throw 'Invalid portable recovery request.'
    }
}
function Test-OpenSillReleaseAsset($Asset, [string]$Name, [long]$Length, [string]$Digest) {
    return ($Asset.name -ceq $Name -and $Asset.state -ceq 'uploaded' -and
        $Asset.size -eq $Length -and $Asset.digest -ieq ('sha256:' + $Digest))
}

# Reusing a binary at a newer release revision is permitted only when the
# tracked product/build/test inputs are identical. These specific files
# are external CI orchestration and release records, not embedded UI or Rust inputs.
function Assert-OpenSillRecoveryPaths([string[]]$Paths) {
    $allowed = @(
        '.github/windows-portable-recovery-request.json',
        '.github/windows-verification-request.txt',
        '.github/workflows/windows-build.yml',
        '.github/workflows/windows-mvp.yml',
        '.github/workflows/windows-portable-preview.yml',
        'docs/WINDOWS-ACCEPTANCE.md',
        'docs/releases/v0.2.0.md',
        'scripts/publish-portable-preview.ps1',
        'scripts/test-windows-ci-monitor.ps1',
        'scripts/verify-windows-private.ps1',
        'scripts/windows-ci-monitor.ps1',
        'scripts/windows-release-contract.ps1'
    )
    foreach ($path in $Paths) {
        if ($path -cnotin $allowed) { throw 'Recovery would reuse a binary with changed product inputs.' }
    }
}
function Assert-OpenSillReleaseHead([string]$Actual,[string]$Expected) {
    if ($Expected -cnotmatch '^[0-9a-f]{40}\z' -or $Actual -cne $Expected) {
        throw 'Release revision is no longer the default branch head.'
    }
}
