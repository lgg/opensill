# Only fixed compiler codes and repository-relative Rust source locations.
# Never emit diagnostic text, arbitrary paths, assertion values or raw logs.
param([Parameter(Mandatory=$true)][string]$Log)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Log -PathType Leaf)) { exit 0 }
$code = $null
$count = 0
foreach ($line in [IO.File]::ReadLines($Log)) {
    if ($line -match '^error(?:\[(E[0-9]{4})\])?:') {
        $code = if ($Matches[1]) { $Matches[1] } else { 'ERROR' }
    } elseif ($code -and $line -match '^\s*-->\s+((?:src-tauri[\\/]src|crates[\\/]opensill-core[\\/]src)[\\/][A-Za-z0-9_]+\.rs):([0-9]{1,6}):([0-9]{1,5})\s*$') {
        $rel = $Matches[1].Replace('\','/')
        # Verify the path actually exists in this checked-out project.
        if (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $PSScriptRoot) $rel) -PathType Leaf) {
            Write-Output ("Rust diagnostic: {0} {1}:{2}:{3}" -f $code,$rel,$Matches[2],$Matches[3])
            $count++
        }
        $code = $null
        if ($count -ge 80) { break }
    }
}

# Recognize only fixed categories/codes, never echo the diagnostic itself.
$seen = @{}
foreach ($line in [IO.File]::ReadLines($Log)) {
    $labels = @()
    if ($line -match '\b(?:fatal error|error)\s+(LNK[0-9]{4})\b') { $labels += ('Linker code: ' + $Matches[1]) }
    if ($line -match '^error: linking with .+ failed') { $labels += 'Failure category: native-link' }
    if ($line -match '^error: could not compile .+') { $labels += 'Failure category: compilation' }
    if ($line -match '^error: test failed') { $labels += 'Failure category: test-execution' }
    if ($line -match '\b(?:0xC000[0-9A-Fa-f]{4}|0x8007[0-9A-Fa-f]{4})\b') { $labels += ('Windows status: ' + $Matches[0].ToUpperInvariant()) }
    if ($line -match 'no space left on device|not enough space on the disk|disk is full|os error 112\b') { $labels += 'Failure category: disk-space' }
    if ($line -match 'out of memory|not enough memory|insufficient memory|os error 8\b') { $labels += 'Failure category: memory' }
    if ($line -match 'access is denied|permission denied|os error 5\b') { $labels += 'Failure category: access-denied' }
    if ($line -match 'could not find native static library|cannot open file.*\.lib') { $labels += 'Failure category: native-library' }
    if ($line -match 'linker .+ not found|link\.exe.+not found') { $labels += 'Failure category: linker-missing' }
    if ($line -match 'failed to run custom build command') { $labels += 'Failure category: build-script' }
    if ($line -match 'failed to download|failed to fetch|failed to get .* as a dependency') { $labels += 'Failure category: dependency-fetch' }
    if ($line -match '^test ([A-Za-z0-9_]+(?:::[A-Za-z0-9_]+)*) \.\.\. FAILED$') { $labels += ('Failed test: ' + $Matches[1]) }
    if ($line -match '^test result: (FAILED|ok)\. ([0-9]{1,6}) passed; ([0-9]{1,6}) failed; ([0-9]{1,6}) ignored;') { $labels += ('Test summary: {0} {1} passed; {2} failed; {3} ignored' -f $Matches[1],$Matches[2],$Matches[3],$Matches[4]) }
    if ($line -match 'panicked at ((?:src-tauri[\\/]src|crates[\\/]opensill-core[\\/]src|src)[\\/][A-Za-z0-9_]+\.rs):([0-9]{1,6}):([0-9]{1,5})') {
        $rel = $Matches[1].Replace('\','/')
        if ($rel.StartsWith('src/')) { $rel = 'src-tauri/' + $rel }
        if (Test-Path -LiteralPath (Join-Path (Split-Path -Parent $PSScriptRoot) $rel) -PathType Leaf) { $labels += ('Test panic: {0}:{1}:{2}' -f $rel,$Matches[2],$Matches[3]) }
    }
    foreach ($label in $labels) {
        if (-not $seen.ContainsKey($label) -and $seen.Count -lt 100) { $seen[$label] = $true; Write-Output $label }
    }
}
