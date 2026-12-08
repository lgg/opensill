# Forward only complete, allowlisted lines. Raw stdout and stderr stay local.
function Test-OpenSillPublicStatus([string]$Line) {
    return $Line -cmatch '^(?:(?:START|PASS) (?:ui-contract|workspace-tests|desktop-build|core-tests|desktop-check|desktop-test-check|desktop-tests)|FAIL (?:ui-contract|workspace-tests|desktop-build|core-tests|desktop-check|desktop-test-check|desktop-tests) \(exit -?[0-9]+\)|START portable build \(locked dependencies; embedded UI\)|PASS release verification|PASS portable build|PASS x64 GUI executable and embedded-path scan|EXE bytes: [0-9]+|EXE SHA256: [A-Fa-f0-9]{64}|PASS portable preview published|PASS automated Windows checks\. Interactive acceptance remains separate\.|PASS preflight: Git, Node\.js, Rust x64 MSVC, Visual C\+\+ tools detected\.|Windows SDK linker support and WebView2 runtime still require build/runtime verification\.|No installation attempted\.|Verification did not complete\. Inspect the local-only logs on the build PC\.|RUNNING (?:verification|portable-release) \([0-9]+s\)|Rust diagnostic: (?:E[0-9]{4}|ERROR) (?:src-tauri/src|crates/opensill-core/src)/[A-Za-z0-9_]+\.rs:[0-9]{1,6}:[0-9]{1,5}|Rust error codes: E[0-9]{4}(?:, E[0-9]{4})*|Linker code: LNK[0-9]{4}|Failure category: (?:native-link|compilation|test-execution|disk-space|memory|access-denied|native-library|linker-missing|build-script|dependency-fetch)|Windows status: 0X(?:C000|8007)[0-9A-F]{4}|Failed test: [A-Za-z0-9_]+(?:::[A-Za-z0-9_]+)*|Test summary: (?:FAILED|ok) [0-9]{1,6} passed; [0-9]{1,6} failed; [0-9]{1,6} ignored|Test panic: (?:src-tauri/src|crates/opensill-core/src)/[A-Za-z0-9_]+\.rs:[0-9]{1,6}:[0-9]{1,5}|BLOCKED: (?:Windows x64 is required\.|local private log location unavailable\.|Node\.js|Git|installed Rust x64 MSVC toolchain \(cargo and rustc\)|working Rust x64 MSVC toolchain|Rust documentation/test tool \(rustdoc\)|Visual Studio C\+\+ x64 Build Tools \(not detected(?: in PATH or via vswhere)?\)|Cargo\.lock missing for locked build\.|installed Rustup/MSVC toolchain not detected\.|installed Rust MSVC toolchain not found\.|at least 10 GiB free build space required\.|embedded local path detected\.|embedded machine identifier detected\.|embedded private-looking absolute path detected\.|portable release failed at (?:preflight|verification|build|privacy-scan|publish)\.))\z'
}
function Read-OpenSillCompleteLines([string]$Path) {
    $stream = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
    try {
        $reader = [IO.StreamReader]::new($stream)
        try { $content = $reader.ReadToEnd() } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
    $lines = $content.Split([char]10)
    # The final segment may still be written by the child.
    for ($i = 0; $i -lt $lines.Count - 1; $i++) {
        $lines[$i].TrimEnd([char]13)
    }
}
function Invoke-OpenSillMonitoredProcess {
    param(
        [Parameter(Mandatory=$true)][string]$Exe,
        [Parameter(Mandatory=$true)][string[]]$Arguments,
        [Parameter(Mandatory=$true)][string]$WorkingDirectory,
        [Parameter(Mandatory=$true)][string]$OutLog,
        [Parameter(Mandatory=$true)][string]$ErrLog,
        [Parameter(Mandatory=$true)][ValidateSet('verification','portable-release')][string]$Label,
        [scriptblock]$OnStatus = { param($Line) Write-Host $Line }
    )
    $process = Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $WorkingDirectory -NoNewWindow -PassThru -RedirectStandardOutput $OutLog -RedirectStandardError $ErrLog
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $lastProgress = 0
    $consumed = 0
    try {
        do {
            $done = $process.WaitForExit(1000)
            if ($done) { $process.WaitForExit() }
            $lines = $null
            try {
                $lines = @(Read-OpenSillCompleteLines $OutLog)
            } catch [IO.IOException] {
                # Retry transient sharing violations only while the child is alive.
                if ($done) { throw }
            }
            if ($null -ne $lines) {
                if ($lines.Count -lt $consumed) { throw 'Child status log was truncated.' }
                for (; $consumed -lt $lines.Count; $consumed++) {
                    if (Test-OpenSillPublicStatus $lines[$consumed]) {
                        & $OnStatus $lines[$consumed]
                        $lastProgress = [int]$clock.Elapsed.TotalSeconds
                    }
                }
            }
            $elapsed = [int]$clock.Elapsed.TotalSeconds
            if (-not $done -and $elapsed - $lastProgress -ge 30) {
                & $OnStatus ('RUNNING {0} ({1}s)' -f $Label,$elapsed)
                $lastProgress = $elapsed
            }
        } until ($done)
        return $process.ExitCode
    } finally {
        if (-not $process.HasExited) { $process.WaitForExit() }
        $process.Dispose()
    }
}
