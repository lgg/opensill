# Publish one unsigned, installer-free Windows preview; fail closed on privacy.
param([Parameter(Mandatory=$true)][string]$Source,[Parameter(Mandatory=$true)][string]$LogDirectory)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$phase = 'preflight'
try {
    # Keep release authorization out of the compiler/build-script environment.
    $releaseToken = $env:GH_TOKEN
    Remove-Item Env:\GH_TOKEN -ErrorAction SilentlyContinue
    if (-not $releaseToken) { throw 'Release authorization unavailable.' }
    $Source = [IO.Path]::GetFullPath($Source)
    $config = Get-Content -LiteralPath (Join-Path $Source 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json
    if ($config.version -ne '0.2.0' -or $config.bundle.active -ne $false) { throw 'Unexpected portable release configuration.' }
    if ($env:GITHUB_EVENT_NAME -eq 'push' -and [IO.File]::ReadAllText((Join-Path $Source '.github/windows-portable-release-request.txt')).Trim() -ne 'v0.2.0') { throw 'Unexpected release request.' }
    $null = New-Item -ItemType Directory -Path $LogDirectory -Force
    function Invoke-Private([string]$Exe,[string[]]$Arguments,[string]$Name) {
        $out = Join-Path $LogDirectory ($Name + '.out')
        $err = Join-Path $LogDirectory ($Name + '.err')
        $p = Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $Source -NoNewWindow -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
        if ($p.ExitCode -ne 0) { throw 'Child process failed.' }
        return $out
    }
    $env:RUSTUP_AUTO_INSTALL = '0'
    $env:CARGO_TERM_COLOR = 'never'
    $rustup = Get-Command rustup.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $rustup) { Write-Host 'BLOCKED: installed Rustup/MSVC toolchain not detected.'; exit 2 }
    $list = Invoke-Private $rustup.Source @('toolchain','list') 'toolchains'
    $choices = @([IO.File]::ReadAllLines($list) | Where-Object { $_ -match '^[A-Za-z0-9._-]+-x86_64-pc-windows-msvc(?:\s|$)' })
    $choice = $choices | Where-Object { $_ -match '\(.*default.*\)' } | Select-Object -First 1
    if (-not $choice) { $choice = $choices | Where-Object { $_ -match '^stable-' } | Select-Object -First 1 }
    if (-not $choice) { $choice = $choices | Select-Object -First 1 }
    if (-not $choice) { Write-Host 'BLOCKED: installed Rust MSVC toolchain not found.'; exit 2 }
    $toolchain = ($choice -split '\s+')[0]
    $env:RUSTUP_TOOLCHAIN = $toolchain
    $resolved = @{}
    foreach ($tool in @('cargo','rustc')) {
        $path = Invoke-Private $rustup.Source @('which','--toolchain',$toolchain,$tool) ('which-' + $tool)
        $resolved[$tool] = [IO.File]::ReadAllText($path).Trim()
        if (-not (Test-Path -LiteralPath $resolved[$tool] -PathType Leaf)) { throw 'Installed tool unavailable.' }
    }
    $env:RUSTC = $resolved['rustc']
    $env:CARGO_TARGET_DIR = Join-Path $Source 'target'
    $free = [math]::Floor(([IO.DriveInfo]::new([IO.Path]::GetPathRoot($Source))).AvailableFreeSpace / 1GB)
    if ($free -lt 10) { Write-Host 'BLOCKED: at least 10 GiB free build space required.'; exit 2 }
    $roots = @(
        @($env:USERPROFILE,'/build/user'),
        @($env:LOCALAPPDATA,'/build/local'),
        @($env:APPDATA,'/build/appdata'),
        @($env:TEMP,'/build/temp'),
        @($env:TMP,'/build/temp'),
        @($env:CARGO_HOME,'/build/cargo'),
        @($env:RUSTUP_HOME,'/build/rustup'),
        @($env:RUNNER_TEMP,'/build/runner-temp'),
        @($env:RUNNER_WORKSPACE,'/build/runner'),
        @($Source,'/build/opensill')
    )
    $flags = @()
    foreach ($pair in $roots) {
        $from = [string]$pair[0]
        if (-not $from -or $from.Length -lt 4) { continue }
        foreach ($variant in @($from,$from.Replace('\','/'),$from.Replace('/','\')) | Select-Object -Unique) {
            $flags += ('--remap-path-prefix=' + $variant.TrimEnd('\','/') + '=' + $pair[1])
        }
    }
    # Encoded flags preserve spaces in local paths. Never print these flags.
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $phase = 'verification'
    $powershell = Get-Command powershell.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1
    $verifyOut = Join-Path $LogDirectory 'release-verification.out'
    try {
        $null = Invoke-Private $powershell.Source @('-NoProfile','-NonInteractive','-File','scripts/verify-windows-private.ps1','-CiProfile','-Locked') 'release-verification'
    } finally {
        if (Test-Path -LiteralPath $verifyOut -PathType Leaf) {
            foreach ($line in [IO.File]::ReadLines($verifyOut)) {
                if ($line -match '^(?:START|PASS) (?:ui-contract|core-tests|desktop-check|desktop-test-check|desktop-tests|desktop-build)$' -or
                    $line -match '^FAIL (?:ui-contract|core-tests|desktop-check|desktop-test-check|desktop-tests|desktop-build) \(exit -?[0-9]+\)$' -or
                    $line -eq 'PASS automated Windows checks. Interactive acceptance remains separate.') { Write-Host $line }
            }
        }
    }
    Write-Host 'PASS release verification'
    $phase = 'build'
    Write-Host 'START portable build (locked dependencies; embedded UI)'
    try {
        $null = Invoke-Private $resolved['cargo'] @('build','--locked','--profile','portable','-p','opensill-desktop','--features','custom-protocol') 'portable-build'
    } catch {
        $err = Join-Path $LogDirectory 'portable-build.err'
        if (Test-Path -LiteralPath $err) {
            & (Join-Path $Source 'scripts/safe-rust-diagnostics.ps1') -Log $err | ForEach-Object { Write-Host $_ }
        }
        throw 'Portable build failed.'
    }
    Write-Host 'PASS portable build'
    $phase = 'privacy-scan'
    $exe = Get-Item -LiteralPath (Join-Path $Source 'target/portable/opensill-desktop.exe') -Force
    if ($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Length -lt 4096 -or $exe.Length -gt 250MB) { throw 'Invalid executable.' }
    $bytes = [IO.File]::ReadAllBytes($exe.FullName)
    if ($bytes[0] -ne 77 -or $bytes[1] -ne 90) { throw 'Invalid MZ header.' }
    $pe = [BitConverter]::ToInt32($bytes,60)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 96) -or [BitConverter]::ToUInt32($bytes,$pe) -ne 0x4550 -or
        [BitConverter]::ToUInt16($bytes,$pe+4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes,$pe+24) -ne 0x20b -or
        [BitConverter]::ToUInt16($bytes,$pe+24+68) -ne 2) { throw 'Expected x64 GUI executable.' }
    $texts = @([Text.Encoding]::GetEncoding(28591).GetString($bytes),[Text.Encoding]::UTF8.GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes),[Text.Encoding]::Unicode.GetString($bytes,1,$bytes.Length-1))
    # Scan both narrow and wide strings for real machine paths and identifiers.
    # Do not output the matched text or offsets.
    $needles = @($env:USERPROFILE,$env:LOCALAPPDATA,$env:APPDATA,$env:TEMP,$env:TMP,$env:CARGO_HOME,$env:RUSTUP_HOME,$env:RUNNER_TEMP,$env:RUNNER_WORKSPACE,$env:GITHUB_WORKSPACE,$Source)
    foreach ($needle in $needles) {
        if (-not $needle -or $needle.Length -lt 5) { continue }
        foreach ($variant in @($needle,$needle.Replace('\','/'),$needle.Replace('/','\')) | Select-Object -Unique) {
            foreach ($value in $texts) {
                if ($value.IndexOf($variant,[StringComparison]::OrdinalIgnoreCase) -ge 0) { Write-Host 'BLOCKED: embedded local path detected.'; exit 3 }
            }
        }
    }
    foreach ($identifier in @($env:USERNAME,$env:COMPUTERNAME)) {
        if (-not $identifier -or $identifier.Length -lt 3) { continue }
        $pattern = '(?i)(?<![A-Za-z0-9_-])' + [regex]::Escape($identifier) + '(?![A-Za-z0-9_-])'
        foreach ($value in $texts) {
            if ([regex]::IsMatch($value,$pattern)) { Write-Host 'BLOCKED: embedded machine identifier detected.'; exit 3 }
        }
    }
    foreach ($value in $texts) {
        if ($value -match '(?i)[a-z]:[\\/](?:Users[\\/]|Documents and Settings[\\/]|[^\\/\x00-\x1f]{1,120}[\\/](?:_work|\.cargo|\.rustup|OpenSillBuilds)[\\/])') {
            Write-Host 'BLOCKED: embedded private-looking absolute path detected.'; exit 3
        }
    }
    Write-Host 'PASS x64 GUI executable and embedded-path scan'
    Write-Host ('EXE bytes: {0}' -f $exe.Length)
    $digest = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
    Write-Host ('EXE SHA256: {0}' -f $digest)
    $phase = 'publish'
    if (-not $releaseToken -or $env:GITHUB_REPOSITORY -ne 'lgg/opensill' -or $env:GITHUB_SHA -notmatch '^[0-9a-f]{40}$') { throw 'Publication authorization missing.' }
    $headers = @{ Authorization = 'Bearer ' + $releaseToken; Accept = 'application/vnd.github+json'; 'X-GitHub-Api-Version' = '2022-11-28' }
    $api = 'https://api.github.com/repos/lgg/opensill'
    $tag = 'v' + $config.version
    $asset = 'OpenSill-' + $tag + '-windows-x64-portable.exe'
    $existing = $null
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $existingTag = $null
    try { $existingTag = Invoke-RestMethod -Uri "$api/git/ref/tags/$tag" -Headers $headers -Method Get -UseBasicParsing } catch {
        if (-not $_.Exception.Response -or [int]$_.Exception.Response.StatusCode -ne 404) { throw }
    }
    if ($existingTag -and ($existingTag.object.type -ne 'commit' -or $existingTag.object.sha -ne $env:GITHUB_SHA)) { throw 'Tag already identifies another revision.' }
    try { $existing = Invoke-RestMethod -Uri "$api/releases/tags/$tag" -Headers $headers -Method Get -UseBasicParsing } catch {
        if (-not $_.Exception.Response -or [int]$_.Exception.Response.StatusCode -ne 404) { throw }
    }
    if ($existing -and -not $existing.draft) { throw 'Release already published; refusing overwrite.' }
    if (-not $existing) {
        $payload = @{ tag_name=$tag; target_commitish=$env:GITHUB_SHA; name='OpenSill v0.2.0 — Windows portable preview'; draft=$true; prerelease=$true; body="Windows x64 portable preview. Redesigned glass-inspired adaptive panel: five ranked contextual actions, More and Tools disclosure, live media and call suggestions, local icons, slim overflow scrollbars and reserved desktop space by default for new profiles. Existing saved overlay/auto-hide choices are preserved; enable Reserve desktop space in Settings to switch an existing profile. Download the portable EXE and double-click to run. No installer required. Requires Microsoft Edge WebView2 Runtime. Unsigned preview; interactive acceptance is ongoing. Settings are stored in the user's application data directory. Final licensing terms are pending.`n`nSource: $($env:GITHUB_SHA)`n`nSHA-256: $digest" }
        $existing = Invoke-RestMethod -Uri "$api/releases" -Headers $headers -Method Post -ContentType 'application/json' -Body ($payload | ConvertTo-Json -Compress) -UseBasicParsing
    }
    if (-not $existing.draft -or $existing.tag_name -ne $tag -or $existing.target_commitish -ne $env:GITHUB_SHA) { throw 'Unexpected release state.' }
    $assets = Invoke-RestMethod -Uri "$api/releases/$($existing.id)/assets" -Headers $headers -Method Get -UseBasicParsing
    if ($assets -and $assets.Count -gt 0) { throw 'Draft already contains assets; refusing overwrite.' }
    $upload = 'https://uploads.github.com/repos/lgg/opensill/releases/' + $existing.id + '/assets?name=' + $asset
    $uploaded = Invoke-RestMethod -Uri $upload -Headers $headers -Method Post -ContentType 'application/octet-stream' -InFile $exe.FullName -UseBasicParsing -TimeoutSec 300
    if ($uploaded.name -ne $asset -or $uploaded.state -ne 'uploaded' -or $uploaded.size -ne $exe.Length) { throw 'Asset upload verification failed.' }
    $published = Invoke-RestMethod -Uri "$api/releases/$($existing.id)" -Headers $headers -Method Patch -ContentType 'application/json' -Body '{"draft":false,"prerelease":true}' -UseBasicParsing
    if ($published.draft -or -not $published.prerelease -or $published.tag_name -ne $tag) { throw 'Release publication verification failed.' }
    Write-Host 'PASS portable preview published'
    exit 0
} catch {
    Write-Host ("BLOCKED: portable release failed at {0}." -f $phase)
    exit 1
}
