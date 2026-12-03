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
