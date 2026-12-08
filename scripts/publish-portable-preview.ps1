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
    if ($config.bundle.active -isnot [bool] -or $config.version -isnot [string]) { throw 'Invalid portable release configuration.' }
    if ($env:GITHUB_REPOSITORY -cne 'lgg/opensill' -or $env:GITHUB_REF -cne 'refs/heads/master' -or
        $env:OPEN_SILL_RELEASE_CONFIRMED -cne 'true' -or $env:GITHUB_SHA -cnotmatch '^[0-9a-f]{40}\z') { throw 'Publication authorization missing.' }
    . (Join-Path $PSScriptRoot 'windows-release-contract.ps1')
    $null = New-Item -ItemType Directory -Path $LogDirectory -Force
    function Invoke-Private([string]$Exe,[string[]]$Arguments,[string]$Name) {
        $out = Join-Path $LogDirectory ($Name + '.out')
        $err = Join-Path $LogDirectory ($Name + '.err')
        $p = Start-Process -FilePath $Exe -ArgumentList $Arguments -WorkingDirectory $Source -NoNewWindow -Wait -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
        if ($p.ExitCode -ne 0) { throw 'Child process failed.' }
        return $out
    }
    $git = Get-Command git.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1
    $revision = Invoke-Private $git.Source @('rev-parse','HEAD') 'release-revision'
    if ([IO.File]::ReadAllText($revision).Trim() -cne $env:GITHUB_SHA) { throw 'Release revision mismatch.' }
    $message = Invoke-Private $git.Source @('show','-s','--format=%B','HEAD') 'release-message'
    $request = [IO.File]::ReadAllText((Join-Path $Source '.github/windows-portable-release-request.txt'))
    $commitMessage = [IO.File]::ReadAllText($message)
    $recover = $env:GITHUB_EVENT_NAME -ceq 'push' -and $commitMessage.StartsWith('release: recover portable ',[StringComparison]::Ordinal)
    $recovery = $null
    $releaseSource = $env:GITHUB_SHA
    $buildSource = $releaseSource
    if ($recover) {
        # Validate the ordinary version contract without accepting an unrelated tag.
        $tag = Get-OpenSillReleaseTag $config.version $config.bundle.active $request 'workflow_dispatch' ''
        $recovery = [IO.File]::ReadAllText((Join-Path $Source '.github/windows-portable-recovery-request.json')) | ConvertFrom-Json
        Assert-OpenSillRecovery $recovery $tag $commitMessage
        $buildSource = $recovery.source
    } else {
        $tag = Get-OpenSillReleaseTag $config.version $config.bundle.active $request $env:GITHUB_EVENT_NAME $commitMessage
    }
    $notesPath = Join-Path $Source ('docs/releases/' + $tag + '.md')
    $notes = [IO.File]::ReadAllText($notesPath).Trim()
    if (-not $notes -or $notes.Length -gt 12000) { throw 'Missing or oversized release notes.' }
    $headers = @{ Authorization = 'Bearer ' + $releaseToken; Accept = 'application/vnd.github+json'; 'X-GitHub-Api-Version' = '2022-11-28' }
    $api = 'https://api.github.com/repos/lgg/opensill'
    $asset = 'OpenSill-' + $tag + '-windows-x64-portable.exe'
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    function Invoke-ReleaseApi([string]$Operation,[string]$Uri,[string]$Method='Get',[hashtable]$Extra=@{},[switch]$NotFound) {
        Write-Host ('START release API: ' + $Operation)
        try {
            $result = Invoke-RestMethod -Uri $Uri -Headers $headers -Method $Method -UseBasicParsing -TimeoutSec 300 @Extra
        } catch {
            $status = 0
            if ($_.Exception.Response) { $status = [int]$_.Exception.Response.StatusCode }
            if ($NotFound -and $status -eq 404) { Write-Host ('PASS release API: ' + $Operation + ' (not found)'); return $null }
            Write-Host ('FAIL release API: {0} (HTTP {1})' -f $Operation,$status)
            throw 'GitHub release API operation failed.'
        }
        Write-Host ('PASS release API: ' + $Operation)
        return $result
    }
    function Assert-CurrentReleaseHead {
        $head = Invoke-ReleaseApi 'head' "$api/git/ref/heads/master"
        if ($head.object.type -cne 'commit') { throw 'Invalid master reference.' }
        Assert-OpenSillReleaseHead $head.object.sha $releaseSource
        Write-Host 'PASS current release revision.'
    }
    function Get-UnpublishedRelease {
        $existingTag = Invoke-ReleaseApi 'tag' "$api/git/ref/tags/$tag" -NotFound
        if ($existingTag -and ($existingTag.object.type -ne 'commit' -or $existingTag.object.sha -ne $releaseSource)) { throw 'Tag already identifies another revision.' }
        $release = Invoke-ReleaseApi 'lookup' "$api/releases/tags/$tag" -NotFound
        if (-not $release) {
            # Authenticated release listing includes drafts even when lookup by tag does not.
            for ($page = 1; $page -le 10; $page++) {
                $items = @(Invoke-ReleaseApi 'list' "$api/releases?per_page=100&page=$page")
                $matches = @($items | Where-Object { $_.tag_name -ceq $tag })
                if ($matches.Count -gt 1) { throw 'Multiple matching releases.' }
                if ($matches.Count -eq 1) { $release = $matches[0]; break }
                if ($items.Count -lt 100) { break }
                if ($page -eq 10) { throw 'Release lookup limit reached.' }
            }
        }
        if ($release -and (-not $release.draft -or $release.tag_name -cne $tag -or $release.target_commitish -cne $releaseSource)) {
            throw 'Release already exists or targets another revision; refusing overwrite.'
        }
        return $release
    }
    Assert-CurrentReleaseHead
    $null = Get-UnpublishedRelease
    if ($recover) {
        $run = Invoke-ReleaseApi 'evidence' "$api/actions/runs/$($recovery.run)"
        if ($run.head_sha -cne $buildSource -or $run.status -cne 'completed' -or $run.conclusion -cne 'failure' -or
            $run.path -ne '.github/workflows/windows-portable-preview.yml' -or $run.event -cne 'push') {
            throw 'Recovery run evidence does not match.'
        }
        Write-Host 'PASS recovery request evidence.'
        # The checkout is shallow. Fetch the exact public build revision rather
        # than relying on an old object still being present in the local cache.
        $null = Invoke-Private $git.Source @('-c','credential.helper=','fetch','--quiet','--depth=1','https://github.com/lgg/opensill.git',$buildSource) 'recovery-source'
        $changed = Invoke-Private $git.Source @('diff','--name-only','--no-renames',$buildSource,$releaseSource,'--') 'recovery-diff'
        Assert-OpenSillRecoveryPaths @([IO.File]::ReadAllLines($changed))
        Write-Host 'PASS recovery product inputs unchanged.'
    } else {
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
        $metadataFile = Invoke-Private $resolved['cargo'] @('metadata','--locked','--no-deps','--format-version','1') 'release-metadata'
        $metadata = [IO.File]::ReadAllText($metadataFile) | ConvertFrom-Json
        foreach ($name in @('opensill-core','opensill-desktop')) {
            $packages = @($metadata.packages | Where-Object { $_.name -ceq $name })
            if ($packages.Count -ne 1 -or $packages[0].version -cne $config.version) { throw 'Cargo and application versions differ.' }
        }
        Write-Host 'PASS release request and version preflight.'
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
        . (Join-Path $PSScriptRoot 'windows-ci-monitor.ps1')
        $powershell = Get-Command powershell.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1
        $verifyArgs = @('-NoProfile','-NonInteractive','-File','scripts/verify-windows-private.ps1','-PortableProfile','-Locked')
        $verifyCode = Invoke-OpenSillMonitoredProcess -Exe $powershell.Source -Arguments $verifyArgs -WorkingDirectory $Source -OutLog (Join-Path $LogDirectory 'release-verification.out') -ErrLog (Join-Path $LogDirectory 'release-verification.err') -Label verification
        if ($verifyCode -ne 0) { throw 'Release verification failed.' }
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
    }
    $phase = 'privacy-scan'
    foreach ($directory in @((Join-Path $Source 'target'),(Join-Path $Source 'target/portable'))) {
        $item = Get-Item -LiteralPath $directory -Force
        if (-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe portable cache directory.' }
    }
    $exe = Get-Item -LiteralPath (Join-Path $Source 'target/portable/opensill-desktop.exe') -Force
    if ($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Length -lt 4096 -or $exe.Length -gt 250MB) { throw 'Invalid executable.' }
    # Upload the exact private snapshot that was inspected, not a mutable cache path.
    $snapshot = Join-Path $LogDirectory 'verified-portable.exe'
    [IO.File]::Copy($exe.FullName,$snapshot,$false)
    $exe = Get-Item -LiteralPath $snapshot -Force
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
    if ($recover) {
        if ($exe.Length -ne $recovery.bytes -or $digest -ine $recovery.sha256) { throw 'Cached executable differs from attested build.' }
        Write-Host 'PASS cached portable recovery hash.'
    }
    Write-Host ('EXE SHA256: {0}' -f $digest)
    $phase = 'publish'
    Assert-CurrentReleaseHead
    $existing = Get-UnpublishedRelease
    $body = "$notes`n`nDownload the Windows x64 portable EXE and double-click to run. No installer required. Requires Microsoft Edge WebView2 Runtime. Unsigned preview; interactive acceptance is ongoing.`n`nRelease source: $releaseSource`n`nBinary built from: $buildSource`n`nSHA-256: $digest"
    if ($recover) { $body += "`n`nRecovered verified binary from run $($recovery.run). All tracked product/build/test inputs match the release revision; only explicitly permitted CI orchestration and release documentation differ." }
    function Json-Body($Value) {
        return @{ ContentType='application/json; charset=utf-8'; Body=[Text.Encoding]::UTF8.GetBytes(($Value | ConvertTo-Json -Compress)) }
    }
    if (-not $existing) {
        $payload = @{ tag_name=$tag; target_commitish=$releaseSource; name=('OpenSill ' + $tag + ' — Windows portable preview'); draft=$true; prerelease=$true; body=$body }
        $existing = Invoke-ReleaseApi 'create-draft' "$api/releases" 'Post' (Json-Body $payload)
    }
    if (-not $existing.draft -or $existing.tag_name -cne $tag -or $existing.target_commitish -cne $releaseSource) { throw 'Unexpected release state.' }
    $assets = @(Invoke-ReleaseApi 'assets' "$api/releases/$($existing.id)/assets")
    if ($assets.Count -eq 0) {
        $upload = 'https://uploads.github.com/repos/lgg/opensill/releases/' + $existing.id + '/assets?name=' + $asset
        $uploaded = Invoke-ReleaseApi 'upload' $upload 'Post' @{ ContentType='application/octet-stream'; InFile=$exe.FullName }
    } elseif ($assets.Count -eq 1 -and (Test-OpenSillReleaseAsset $assets[0] $asset $exe.Length $digest)) {
        $uploaded = $assets[0]
    } else { throw 'Conflicting draft assets; refusing overwrite.' }
    if (-not (Test-OpenSillReleaseAsset $uploaded $asset $exe.Length $digest)) { throw 'Asset upload verification failed.' }
    Assert-CurrentReleaseHead
    $published = Invoke-ReleaseApi 'publish' "$api/releases/$($existing.id)" 'Patch' (Json-Body @{draft=$false;prerelease=$true;body=$body})
    if ($published.draft -or -not $published.prerelease -or $published.tag_name -cne $tag) { throw 'Release publication verification failed.' }
    $publishedTag = Invoke-ReleaseApi 'tag' "$api/git/ref/tags/$tag"
    if ($publishedTag.object.type -cne 'commit' -or $publishedTag.object.sha -cne $releaseSource) { throw 'Published tag verification failed.' }
    Write-Host 'PASS portable preview published'
    exit 0
} catch {
    Write-Host ("BLOCKED: portable release failed at {0}." -f $phase)
    exit 1
}
