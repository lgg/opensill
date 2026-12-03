# Local-only Windows verification; does not mask GitHub's own job setup.
[CmdletBinding()]
param([switch]$PreflightOnly, [switch]$Locked)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$VerbosePreference = 'SilentlyContinue'
$DebugPreference = 'SilentlyContinue'
$env:CARGO_TERM_COLOR = 'never'
function Find-Exe([string]$Name) {
    $cmd = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase)) { return $cmd.Source }
    return $null
}
# Child output stays in local logs outside the checkout; never upload them.
function Invoke-Private([string]$Exe, [string[]]$Arguments, [string]$Stage) {
    $out = Join-Path $script:LogDirectory ($Stage + '.stdout.log')
    $err = Join-Path $script:LogDirectory ($Stage + '.stderr.log')
    # Only controlled arguments without spaces; no shell or user input.
    $p = Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $script:Root -RedirectStandardOutput $out -RedirectStandardError $err -NoNewWindow -PassThru -Wait
    return [pscustomobject]@{ Code = $p.ExitCode; Out = $out; Err = $err }
}
function Invoke-Stage([string]$Name, [string]$Exe, [string[]]$Arguments) {
    Write-Host "START $Name"
    $result = Invoke-Private $Exe $Arguments $Name
    if ($result.Code -ne 0) {
        $codes = @()
        foreach ($log in @($result.Out, $result.Err)) {
            foreach ($line in [IO.File]::ReadLines($log)) {
                if ($line -match '^\s*error\[(E[0-9]{4})\]:') { $codes += $Matches[1] }
            }
        }
        Write-Host "FAIL $Name (exit $($result.Code))"
        if ($codes.Count -gt 0) { Write-Host ('Rust error codes: ' + (($codes | Sort-Object -Unique) -join ', ')) }
        & (Join-Path $PSScriptRoot 'safe-rust-diagnostics.ps1') -Log $result.Err | ForEach-Object { Write-Host $_ }
        foreach ($line in [IO.File]::ReadLines($result.Out)) {
            if ($line -match '^test ([A-Za-z0-9_]+(?:::[A-Za-z0-9_]+)*) \.\.\. FAILED
        throw 'Verification stage failed.'
    }
    Write-Host "PASS $Name"
}
$envNames = @('RUSTUP_TOOLCHAIN','RUSTC','RUSTDOC','RUSTUP_AUTO_INSTALL')
$previous = @{}
foreach ($name in $envNames) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
try {
    if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitOperatingSystem) {
        Write-Host 'BLOCKED: Windows x64 is required.'
        exit 2
    }
    $script:Root = Split-Path -Parent $PSScriptRoot
    if (-not $env:LOCALAPPDATA) {
        Write-Host 'BLOCKED: local private log location unavailable.'
        exit 2
    }
    $script:LogDirectory = Join-Path (Join-Path $env:LOCALAPPDATA 'OpenSillBuildLogs') ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $script:LogDirectory
    $missing = @()
    $node = Find-Exe 'node.exe'
    if (-not $node) { $missing += 'Node.js' }
    if (-not (Find-Exe 'git.exe')) { $missing += 'Git' }
    $cargo = Find-Exe 'cargo.exe'
    $rustc = Find-Exe 'rustc.exe'
    $rustup = Find-Exe 'rustup.exe'
    if ($rustup) {
        # Inspect installed toolchains before invoking any Rustup proxy.
        $env:RUSTUP_AUTO_INSTALL = '0'
        $list = Invoke-Private $rustup @('toolchain','list') 'rustup-list'
        $installed = @()
        if ($list.Code -eq 0) {
            $installed = @([IO.File]::ReadLines($list.Out) | Where-Object { $_ -match '^[A-Za-z0-9._-]+-x86_64-pc-windows-msvc(?:\s|$)' })
        }
        $choice = $installed | Where-Object { $_ -match '\(.*default.*\)' } | Select-Object -First 1
        if (-not $choice) { $choice = $installed | Where-Object { $_ -match '^stable-' } | Select-Object -First 1 }
        if (-not $choice) { $choice = $installed | Select-Object -First 1 }
        $cargo = $null
        $rustc = $null
        if ($choice) {
            $toolchain = ($choice -split '\s+')[0]
            $env:RUSTUP_TOOLCHAIN = $toolchain
            $resolved = @{}
            foreach ($tool in @('cargo','rustc','rustdoc')) {
                $lookup = Invoke-Private $rustup @('which','--toolchain',$toolchain,$tool) ('rustup-which-' + $tool)
                if ($lookup.Code -eq 0) {
                    $candidate = [IO.File]::ReadAllText($lookup.Out).Trim()
                    if ($candidate.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase) -and (Test-Path -LiteralPath $candidate -PathType Leaf)) { $resolved[$tool] = $candidate }
                }
            }
            $cargo = $resolved['cargo']
            $rustc = $resolved['rustc']
            if ($resolved['rustdoc']) { $env:RUSTDOC = $resolved['rustdoc'] }
            else { $missing += 'Rust documentation/test tool (rustdoc)' }
        }
    }
    if (-not $cargo -or -not $rustc) { $missing += 'installed Rust x64 MSVC toolchain (cargo and rustc)' }
    else {
        $env:RUSTC = $rustc
        $version = Invoke-Private $rustc @('-vV') 'rustc-version'
        if ($version.Code -ne 0 -or [IO.File]::ReadAllText($version.Out) -notmatch '(?m)^host: x86_64-pc-windows-msvc\r?$') {
            $missing += 'working Rust x64 MSVC toolchain'
        }
    }
    # cl.exe is commonly absent from PATH outside a developer prompt.
    if (-not ((Find-Exe 'cl.exe') -and (Find-Exe 'link.exe'))) {
        $vswhere = Find-Exe 'vswhere.exe'
        $programFiles86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
        if (-not $vswhere -and $programFiles86) {
            $candidate = Join-Path $programFiles86 'Microsoft Visual Studio\Installer\vswhere.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { $vswhere = $candidate }
        }
        if ($vswhere) {
            $vs = Invoke-Private $vswhere @('-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationPath') 'msvc-discovery'
            if ($vs.Code -ne 0 -or -not [IO.File]::ReadAllText($vs.Out).Trim()) { $missing += 'Visual Studio C++ x64 Build Tools (not detected)' }
        } else {
            $missing += 'Visual Studio C++ x64 Build Tools (not detected in PATH or via vswhere)'
        }
    }
    if ($missing.Count -gt 0) {
        foreach ($item in $missing) { Write-Host "BLOCKED: $item" }
        Write-Host 'No installation attempted.'
        exit 2
    }
    Write-Host 'PASS preflight: Git, Node.js, Rust x64 MSVC, Visual C++ tools detected.'
    Write-Host 'Windows SDK linker support and WebView2 runtime still require build/runtime verification.'
    if ($PreflightOnly) { exit 0 }
    if ($Locked -and -not (Test-Path -LiteralPath (Join-Path $script:Root 'Cargo.lock') -PathType Leaf)) {
        Write-Host 'BLOCKED: Cargo.lock missing for locked build.'
        exit 2
    }
    $flags = @()
    if ($Locked) { $flags += '--locked' }
    Invoke-Stage 'ui-contract' $node @('tests/ui-contract.cjs')
    Invoke-Stage 'core-tests' $cargo (@('test','-p','opensill-core') + $flags)
    Invoke-Stage 'desktop-check' $cargo (@('check','-p','opensill-desktop') + $flags)
    Invoke-Stage 'desktop-tests' $cargo (@('test','-p','opensill-desktop') + $flags)
    Invoke-Stage 'desktop-build' $cargo (@('build','-p','opensill-desktop') + $flags)
    Write-Host 'PASS automated Windows checks. Interactive acceptance remains separate.'
    exit 0
} catch {
    Write-Host 'Verification did not complete. Inspect the local-only logs on the build PC.'
    exit 1
} finally {
    foreach ($name in $envNames) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
}
) { Write-Host ('Failed test: ' + $Matches[1]) }
        }
        throw 'Verification stage failed.'
    }
    Write-Host "PASS $Name"
}
$envNames = @('RUSTUP_TOOLCHAIN','RUSTC','RUSTDOC','RUSTUP_AUTO_INSTALL')
$previous = @{}
foreach ($name in $envNames) { $previous[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
try {
    if ($env:OS -ne 'Windows_NT' -or -not [Environment]::Is64BitOperatingSystem) {
        Write-Host 'BLOCKED: Windows x64 is required.'
        exit 2
    }
    $script:Root = Split-Path -Parent $PSScriptRoot
    if (-not $env:LOCALAPPDATA) {
        Write-Host 'BLOCKED: local private log location unavailable.'
        exit 2
    }
    $script:LogDirectory = Join-Path (Join-Path $env:LOCALAPPDATA 'OpenSillBuildLogs') ([Guid]::NewGuid().ToString('N'))
    $null = New-Item -ItemType Directory -Path $script:LogDirectory
    $missing = @()
    $node = Find-Exe 'node.exe'
    if (-not $node) { $missing += 'Node.js' }
    if (-not (Find-Exe 'git.exe')) { $missing += 'Git' }
    $cargo = Find-Exe 'cargo.exe'
    $rustc = Find-Exe 'rustc.exe'
    $rustup = Find-Exe 'rustup.exe'
    if ($rustup) {
        # Inspect installed toolchains before invoking any Rustup proxy.
        $env:RUSTUP_AUTO_INSTALL = '0'
        $list = Invoke-Private $rustup @('toolchain','list') 'rustup-list'
        $installed = @()
        if ($list.Code -eq 0) {
            $installed = @([IO.File]::ReadLines($list.Out) | Where-Object { $_ -match '^[A-Za-z0-9._-]+-x86_64-pc-windows-msvc(?:\s|$)' })
        }
        $choice = $installed | Where-Object { $_ -match '\(.*default.*\)' } | Select-Object -First 1
        if (-not $choice) { $choice = $installed | Where-Object { $_ -match '^stable-' } | Select-Object -First 1 }
        if (-not $choice) { $choice = $installed | Select-Object -First 1 }
        $cargo = $null
        $rustc = $null
        if ($choice) {
            $toolchain = ($choice -split '\s+')[0]
            $env:RUSTUP_TOOLCHAIN = $toolchain
            $resolved = @{}
            foreach ($tool in @('cargo','rustc','rustdoc')) {
                $lookup = Invoke-Private $rustup @('which','--toolchain',$toolchain,$tool) ('rustup-which-' + $tool)
                if ($lookup.Code -eq 0) {
                    $candidate = [IO.File]::ReadAllText($lookup.Out).Trim()
                    if ($candidate.EndsWith('.exe', [StringComparison]::OrdinalIgnoreCase) -and (Test-Path -LiteralPath $candidate -PathType Leaf)) { $resolved[$tool] = $candidate }
                }
            }
            $cargo = $resolved['cargo']
            $rustc = $resolved['rustc']
            if ($resolved['rustdoc']) { $env:RUSTDOC = $resolved['rustdoc'] }
            else { $missing += 'Rust documentation/test tool (rustdoc)' }
        }
    }
    if (-not $cargo -or -not $rustc) { $missing += 'installed Rust x64 MSVC toolchain (cargo and rustc)' }
    else {
        $env:RUSTC = $rustc
        $version = Invoke-Private $rustc @('-vV') 'rustc-version'
        if ($version.Code -ne 0 -or [IO.File]::ReadAllText($version.Out) -notmatch '(?m)^host: x86_64-pc-windows-msvc\r?$') {
            $missing += 'working Rust x64 MSVC toolchain'
        }
    }
    # cl.exe is commonly absent from PATH outside a developer prompt.
    if (-not ((Find-Exe 'cl.exe') -and (Find-Exe 'link.exe'))) {
        $vswhere = Find-Exe 'vswhere.exe'
        $programFiles86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
        if (-not $vswhere -and $programFiles86) {
            $candidate = Join-Path $programFiles86 'Microsoft Visual Studio\Installer\vswhere.exe'
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { $vswhere = $candidate }
        }
        if ($vswhere) {
            $vs = Invoke-Private $vswhere @('-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationPath') 'msvc-discovery'
            if ($vs.Code -ne 0 -or -not [IO.File]::ReadAllText($vs.Out).Trim()) { $missing += 'Visual Studio C++ x64 Build Tools (not detected)' }
        } else {
            $missing += 'Visual Studio C++ x64 Build Tools (not detected in PATH or via vswhere)'
        }
    }
    if ($missing.Count -gt 0) {
        foreach ($item in $missing) { Write-Host "BLOCKED: $item" }
        Write-Host 'No installation attempted.'
        exit 2
    }
    Write-Host 'PASS preflight: Git, Node.js, Rust x64 MSVC, Visual C++ tools detected.'
    Write-Host 'Windows SDK linker support and WebView2 runtime still require build/runtime verification.'
    if ($PreflightOnly) { exit 0 }
    if ($Locked -and -not (Test-Path -LiteralPath (Join-Path $script:Root 'Cargo.lock') -PathType Leaf)) {
        Write-Host 'BLOCKED: Cargo.lock missing for locked build.'
        exit 2
    }
    $flags = @()
    if ($Locked) { $flags += '--locked' }
    Invoke-Stage 'ui-contract' $node @('tests/ui-contract.cjs')
    Invoke-Stage 'core-tests' $cargo (@('test','-p','opensill-core') + $flags)
    Invoke-Stage 'desktop-check' $cargo (@('check','-p','opensill-desktop') + $flags)
    Invoke-Stage 'desktop-tests' $cargo (@('test','-p','opensill-desktop') + $flags)
    Invoke-Stage 'desktop-build' $cargo (@('build','-p','opensill-desktop') + $flags)
    Write-Host 'PASS automated Windows checks. Interactive acceptance remains separate.'
    exit 0
} catch {
    Write-Host 'Verification did not complete. Inspect the local-only logs on the build PC.'
    exit 1
} finally {
    foreach ($name in $envNames) { [Environment]::SetEnvironmentVariable($name, $previous[$name], 'Process') }
}
