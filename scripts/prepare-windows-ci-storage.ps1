# CI-only storage preparation. Never delete personal files, other project
# caches, source files, logs, or the current compact CI profile.
param([Parameter(Mandatory=$true)][string]$Source)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'OpenSillBuilds'
$root = [IO.Path]::GetFullPath($root).TrimEnd('\')
$source = [IO.Path]::GetFullPath($Source).TrimEnd('\')
$parent = Split-Path -Parent $source
if ((Split-Path -Parent $parent) -ne $root -or (Split-Path -Leaf $source) -ne 'source' -or (Split-Path -Leaf $parent) -notmatch '^[0-9a-f]{32}$') {
    throw 'Unexpected dedicated build root.'
}
function Assert-PlainDirectory([string]$Path) {
    $item = Get-Item -LiteralPath $Path -Force
    if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Unexpected reparse point or non-directory.'
    }
}
Assert-PlainDirectory $root
Assert-PlainDirectory $parent
Assert-PlainDirectory $source
function Free-GiB {
    $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($source))
    return [math]::Floor($drive.AvailableFreeSpace / 1GB)
}
function Assert-NoReparseTree([string]$Path) {
    $dirs = New-Object 'System.Collections.Generic.Stack[string]'
    $dirs.Push($Path)
    while ($dirs.Count -gt 0) {
        $dir = $dirs.Pop()
        Assert-PlainDirectory $dir
        foreach ($entry in [IO.Directory]::EnumerateFileSystemEntries($dir)) {
            $attr = [IO.File]::GetAttributes($entry)
            if ($attr -band [IO.FileAttributes]::ReparsePoint) { throw 'Generated tree contains a reparse point.' }
            if ($attr -band [IO.FileAttributes]::Directory) { $dirs.Push($entry) }
        }
    }
}
Write-Host ('Build volume free before cleanup: {0} GiB' -f (Free-GiB))
$knownRevisions = @(
    'c101dabe761706fb455576353a7a0ec673589c45',
    '22b1ed66673e802a50416ef275afa4cd81d306a0'
)
$removed = 0
foreach ($dir in (Get-ChildItem -LiteralPath $root -Directory -Force)) {
    # Old runner-created directories are identified by their exact recorded
    # revision, or the current validated persistent checkout.
    if ($dir.Name -notmatch '^[0-9a-f]{32}$' -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)) { continue }
    $candidate = Join-Path $dir.FullName 'source'
    $revision = Join-Path $dir.FullName 'revision.out'
    if ($candidate -ne $source) {
        if (-not (Test-Path -LiteralPath $revision -PathType Leaf)) { continue }
        if ([IO.File]::ReadAllText($revision).Trim() -notin $knownRevisions) { continue }
    }
    if (-not (Test-Path -LiteralPath (Join-Path $candidate '.git') -PathType Container)) { continue }
    $target = Join-Path $candidate 'target'
    $debug = Join-Path $target 'debug'
    if (-not (Test-Path -LiteralPath $debug -PathType Container)) { continue }
    Assert-PlainDirectory $candidate
    Assert-PlainDirectory $target
    $tag = Join-Path $target 'CACHEDIR.TAG'
    if (-not (Test-Path -LiteralPath $tag -PathType Leaf)) { continue }
    if ((Get-Item -LiteralPath $tag -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
    if (-not [IO.File]::ReadAllText($tag).StartsWith('Signature: 8a477f597d28d172789f06886806bc55')) { continue }
    # The old debug profile is no longer used by CI. Only remove the
    # Cargo-generated debug subdirectory after rejecting junctions/symlinks.
    Assert-NoReparseTree $debug
    Remove-Item -LiteralPath $debug -Recurse -Force
    $removed++
}
Write-Host ('Removed obsolete OpenSill debug caches: {0}' -f $removed)
$free = Free-GiB
Write-Host ('Build volume free after cleanup: {0} GiB' -f $free)
$target = Join-Path $source 'target'
if (Test-Path -LiteralPath $target) { Assert-PlainDirectory $target }
# Conservative free-space gates; actual requirements vary by toolchain.
$required = 10
$ci = Join-Path $target 'ci'
if (Test-Path -LiteralPath $ci -PathType Container) {
    Assert-PlainDirectory $ci
    $required = 4
}
if ($free -lt $required) {
    Write-Host ('BLOCKED: insufficient build disk space ({0} GiB available; {1} GiB minimum)' -f $free,$required)
    return $false
}
return $true
