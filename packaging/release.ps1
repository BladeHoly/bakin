# Build a signed Bakin release and (with -Publish) publish it for the updater.
#
#   .\packaging\release.ps1            # build + sign, writes latest.json and the installer's .sha256,
#                                      # lints and zips the browser extension; publishes nothing
#   .\packaging\release.ps1 -Publish   # also creates the GitHub release in BladeHoly/bakin-releases
#   -SkipSmoke                         # skip the UI smoke test (ui-smoke.ps1); not for real releases
#   -DryRun -Out <temp folder> -NativeExe <bakin.exe> [-CatalogDir <engine-dist\bakin-catalog>]
#                                      # the native package, the installer and the feed, into a
#                                      # temp folder, signed with a key made for this run
#                                      # (tools/updatetest sign) and checked with the native
#                                      # updater's own code and with a 0.24's (tools/updatetest
#                                      # tauri024); never the real key, never an upload (C440,
#                                      # C498, C537). Without makensis the installer is skipped.
#
# Since 1.0 (β B3) only the native app ships; the Tauri app isn't built any more. The feed
# (latest.json) carries two packages, both signed with the updater key:
# * `windows-x86_64`: Bakin_<v>_x64-setup.exe, the native installer (packaging/installer/bakin.nsi
#   through build-installer.ps1: per user, no WebView2, the catalogue engine in
#   engine\bakin-catalog\). A 0.x Tauri app updates with it through its own updater (tauri-plugin-updater runs
#   it with /P /UPDATE /R /ARGS …): it upgrades the 0.24 in place, keeps the data, and opens the
#   new Bakin (or the old one again if it failed). The download page links it by that name.
# * `windows-x86_64-zip`: Bakin_<v>_x64-native.zip, the native app's own package (bakin.exe and
#   engine\bakin-catalog\, swapped in place by bakin_core::update with a way back). A 0.x app never reads it.
#
# Before a release: bump the version everywhere (tests check they agree) and
# add a "## <version> — <date>" section on top of CHANGELOG.md.
#
# Signing key: %USERPROFILE%\.tauri\bakin-updater.key (never in the repo; this script passes its
# path to Tauri's CLI and never reads or prints it). Its password lives only in Windows Credential
# Manager (service "bakin-release", user "updater-key-password").
# BACK UP THE KEY FILE: without it no installed Bakin will accept an update.
param([switch]$Publish, [switch]$SkipSmoke, [switch]$DryRun, [string]$Out = '', [string]$NativeExe = '', [string]$CatalogDir = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$py = Join-Path $root '.venv\Scripts\python.exe'
# Releases are built by the public repo BladeHoly/bakin (.github/workflows/release.yml).
# This manual path only serves the move: the first public release is also uploaded here, to
# the old releases repo, so copies installed before the move find it (their updater looks
# here) and from then on look in BladeHoly/bakin.
$repo = 'BladeHoly/bakin-releases'
Set-Location $root

# the version's one source: the app's crate (desktop/app/Cargo.toml)
$version = (Select-String -Path (Join-Path $root 'desktop\app\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$tag = "v$version"
Write-Host "Bakin $version"

# The native app's package: bakin.exe at the root of a zip (what bakin_core::update::stage wants)
# and, when given, the frozen catalogue in engine\bakin-catalog\ (an update by zip brings it too).
function New-NativePackage([string]$Exe, [string]$Dir, [string]$Catalog = '') {
    if (-not (Test-Path $Exe)) { throw "missing $Exe" }
    $bytes = [IO.File]::ReadAllBytes($Exe)
    if ([Text.Encoding]::ASCII.GetString($bytes).Contains('bakin-probe/')) { throw "$Exe contains the test probe (bakin-probe/): never package it" }
    $stage = Join-Path $Dir 'native-stage'
    Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $stage | Out-Null
    Copy-Item $Exe (Join-Path $stage 'bakin.exe')
    $items = @(Join-Path $stage 'bakin.exe')
    if ($Catalog) {
        if (-not (Test-Path (Join-Path $Catalog 'bakin-catalog.exe'))) { throw "no bakin-catalog.exe in $Catalog" }
        New-Item -ItemType Directory -Force (Join-Path $stage 'engine') | Out-Null
        Copy-Item -Recurse $Catalog (Join-Path $stage 'engine\bakin-catalog')
        $items += Join-Path $stage 'engine'
    }
    $zip = Join-Path $Dir "Bakin_${version}_x64-native.zip"
    Remove-Item $zip -ErrorAction SilentlyContinue
    Compress-Archive -Path $items -DestinationPath $zip -CompressionLevel Optimal
    Remove-Item -Recurse -Force $stage
    return $zip
}

# The Development Performance Telemetry (bakin_core::perf, QA C906) is in every build and off by
# default: the exe runs once in a fresh test copy (its own BAKIN_HOME, BAKIN_MUTE, no
# BAKIN_TELEMETRY, the window off every monitor, then the tray only, closing by itself) and must
# leave the setting off and no logs\perf.jsonl. -Optional: an exe that doesn't start (the dry run's
# stand-in) is skipped with a line instead of failing.
function Test-TelemetryOff([string]$Exe, [switch]$Optional) {
    # never start a file that isn't a program: Windows answers a fake «MZ…» bakin.exe (the dry
    # run's test) with a modal «Unsupported 16-Bit Application» on the user's screen (QA C964)
    $b = [IO.File]::ReadAllBytes([IO.Path]::GetFullPath($Exe))
    $pe = $b.Length -ge 64 -and $b[0] -eq 0x4D -and $b[1] -eq 0x5A
    if ($pe) { $at = [BitConverter]::ToInt32($b, 0x3C); $pe = $at -gt 0 -and $at + 4 -le $b.Length -and $b[$at] -eq 0x50 -and $b[$at + 1] -eq 0x45 -and $b[$at + 2] -eq 0 -and $b[$at + 3] -eq 0 }
    if (-not $pe) {
        if ($Optional) { Write-Host 'telemetry: skipped (the exe is not a Windows program)'; return }
        throw "not a Windows program: $Exe"
    }
    $home_ = Join-Path $env:TEMP ("bakin-telemetry-off-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force $home_ | Out-Null
    try {
        $psi = [Diagnostics.ProcessStartInfo]::new([IO.Path]::GetFullPath($Exe))
        foreach ($a in @('--background', '--at', '-32000', '-32000', '--size', '900', '600', '--quit-after', '6000')) { $psi.ArgumentList.Add($a) }
        $psi.UseShellExecute = $false
        $psi.CreateNoWindow = $true
        $psi.Environment['BAKIN_HOME'] = $home_
        $psi.Environment['BAKIN_MUTE'] = '1'
        $psi.Environment['BAKIN_SAMPLE'] = '1'
        $psi.Environment['BAKIN_DRY_WALLPAPER'] = '1'
        [void]$psi.Environment.Remove('BAKIN_TELEMETRY')
        try { $p = [Diagnostics.Process]::Start($psi) } catch {
            if ($Optional) { Write-Host "telemetry: skipped (the exe doesn't start: $($_.Exception.Message))"; return }
            throw
        }
        if (-not $p.WaitForExit(45000)) { $p.Kill(); throw 'the telemetry check''s Bakin did not close by itself' }
        if (-not (Test-Path (Join-Path $home_ 'logs\shell.log'))) {
            if ($Optional) { Write-Host 'telemetry: skipped (the exe ran but is not Bakin)'; return }
            throw 'the telemetry check''s Bakin did not start (no logs\shell.log)'
        }
        $perf = Join-Path $home_ 'logs\perf.jsonl'
        if (Test-Path $perf) { throw "telemetry is on in a fresh profile: $perf was written (it must be off by default, C906)" }
        $state = Join-Path $home_ 'ui-state.json'
        if ((Test-Path $state) -and ((Get-Content $state -Raw) -match '"perf\.telemetry"\s*:\s*"on"')) { throw 'a fresh profile has the telemetry on (C906)' }
        Write-Host 'telemetry: off in a fresh profile, nothing written to perf.jsonl'
    } finally {
        Remove-Item -Recurse -Force $home_ -ErrorAction SilentlyContinue
    }
}

# The feed both updaters read: the 0.x Tauri apps take windows-x86_64 (the installer), the native
# app windows-x86_64-zip.
function Get-Platforms([string]$Setup, [string]$Zip) {
    [ordered]@{
        'windows-x86_64'     = [ordered]@{
            signature = (Get-Content "$Setup.sig" -Raw).Trim()
            url       = "https://github.com/$repo/releases/download/$tag/$(Split-Path $Setup -Leaf)"
        }
        'windows-x86_64-zip' = [ordered]@{
            signature = (Get-Content "$Zip.sig" -Raw).Trim()
            url       = "https://github.com/$repo/releases/download/$tag/$(Split-Path $Zip -Leaf)"
        }
    }
}

function Write-Feed([string]$Path, $Platforms, [string]$Notes) {
    $latest = [ordered]@{
        version   = $version
        notes     = $Notes.Trim()
        pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        platforms = $Platforms
    }
    [IO.File]::WriteAllText($Path, ($latest | ConvertTo-Json -Depth 5), [Text.UTF8Encoding]::new($false))
}

# The updater shows the user the sections newer than their version, so the
# notes carry the whole changelog.
$notes = (Get-Content CHANGELOG.md -Raw -Encoding utf8) -replace '(?sm)\A.*?(?=^## )', ''

if ($DryRun) {
    if ($Publish) { throw '-DryRun never publishes' }
    if (-not $Out -or -not $NativeExe) { throw '-DryRun needs -Out <temp folder> and -NativeExe <bakin.exe>' }
    $Out = [IO.Path]::GetFullPath($Out)
    if (-not $Out.StartsWith([IO.Path]::GetFullPath($env:TEMP), 'OrdinalIgnoreCase')) { throw "-Out must be under %TEMP% ($Out)" }
    New-Item -ItemType Directory -Force $Out | Out-Null
    $zip = New-NativePackage -Exe $NativeExe -Dir $Out -Catalog $CatalogDir
    Test-TelemetryOff $NativeExe -Optional
    # the installer: what a 0.x app updates with (windows-x86_64)
    $setup = Join-Path $Out "Bakin_${version}_x64-setup.exe"
    $haveNsis = (Get-Command makensis -ErrorAction SilentlyContinue) -or (Test-Path (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe')) -or $env:MAKENSIS
    if ($haveNsis) {
        & (Join-Path $PSScriptRoot 'build-installer.ps1') -Exe $NativeExe -Out $setup -Version $version -CatalogDir $CatalogDir
        $sha = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
        [IO.File]::WriteAllText("$setup.sha256", "$sha  $(Split-Path $setup -Leaf)`n", [Text.UTF8Encoding]::new($false))
    } else {
        Write-Host 'dry run: makensis not found, the installer was skipped (the feed has only the zip)'
    }
    # both signed with one key made for this run, as a release signs both with the updater key
    $pub = Join-Path $Out 'run-key.pub'
    $env:GOFLAGS = '-mod=mod'
    try {
        go -C (Join-Path $root 'tools\updatetest') run . sign -pub $pub $zip $(if ($haveNsis) { $setup })
        if ($LASTEXITCODE) { throw 'signing with the run key failed' }
    } finally { Remove-Item Env:GOFLAGS -ErrorAction SilentlyContinue }
    if ($haveNsis) {
        $platforms = Get-Platforms $setup $zip
    } else {
        $platforms = [ordered]@{ 'windows-x86_64-zip' = (Get-Platforms $zip $zip)['windows-x86_64-zip'] }
    }
    $latestPath = Join-Path $Out 'latest.json'
    Write-Feed $latestPath $platforms $notes
    # what a 0.24 does with this feed (tauri-plugin-updater 2.14's steps, on a loopback copy of it):
    # windows-x86_64, the signature, an exe (C537). The installer is never started here.
    if ($haveNsis) {
        $env:GOFLAGS = '-mod=mod'
        try {
            # an older 0.x (the repo says 0.24.1 until B10 bumps it to 1.0.0)
            go -C (Join-Path $root 'tools\updatetest') run . tauri024 -feed $latestPath -pub $pub -dir $Out -work (Join-Path $Out 'tauri024') -current 0.1.0
            if ($LASTEXITCODE) { throw 'a 0.24 would refuse the dry run''s feed (tools/updatetest tauri024)' }
        } finally { Remove-Item Env:GOFLAGS -ErrorAction SilentlyContinue }
    }
    # the feed and the package, read exactly as the native updater reads them
    $env:BAKIN_UPDATE_PUBKEY = (Get-Content $pub -Raw).Trim()
    Push-Location desktop
    try {
        cargo run --quiet --locked -p bakin-core --bin bakin-core-probe -- update-verify $latestPath $zip
        if ($LASTEXITCODE) { throw 'the native updater refused the dry run''s feed' }
    } finally {
        Pop-Location
        Remove-Item Env:BAKIN_UPDATE_PUBKEY -ErrorAction SilentlyContinue
    }
    Write-Host "dry run: $zip"
    if ($haveNsis) { Write-Host "installer: $setup" }
    Write-Host "manifest: $latestPath (signed with a key made for this run; nothing uploaded)"
    exit 0
}

& $py packaging\changelog.py
& $py -m pytest -q tests
if ($LASTEXITCODE) { throw 'tests failed' }
if (-not $SkipSmoke) {
    # what ships is the native app (β B3): its smoke, over the test probe
    & (Join-Path $PSScriptRoot 'ui-smoke.ps1') -Native
    if ($LASTEXITCODE) { throw 'UI smoke test failed (packaging\ui-smoke.ps1 -Native)' }
    # the installer: install, upgrade a 0.24 (also with its own updater), fail halfway, uninstall
    & (Join-Path $PSScriptRoot 'install-test.ps1')
    if ($LASTEXITCODE) { throw 'install test failed (packaging\install-test.ps1)' }
}
# The browser extension: web-ext lint (errors stop the release; skipped with
# a warning without npx or offline) and its store zip in dist\.
& (Join-Path $PSScriptRoot 'pack-extension.ps1')

if ($Publish) {
    gh release view $tag --repo $repo *> $null
    if ($LASTEXITCODE -eq 0) { throw "$tag is already published in ${repo}: bump the version first" }
}

# The catalogue engine (bakin-catalog: YouTube Music's catalogue and Spotify's names, MIT: B4),
# frozen once and shipped both in the installer and in the native zip, in engine\bakin-catalog\.
& (Join-Path $PSScriptRoot 'build-catalog.ps1')
$engine = Join-Path $root 'desktop\engine-dist\bakin-catalog'

$key = Join-Path $env:USERPROFILE '.tauri\bakin-updater.key'
if (-not (Test-Path $key)) { throw "signing key not found: $key" }
function Use-SigningKey([scriptblock]$Do) {
    # the key's path and its password only in this process's environment, only while signing
    # (tauri-cli 2.12 reads TAURI_SIGNING_PRIVATE_KEY as the key itself; the path has its own variable)
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
    $env:TAURI_SIGNING_PRIVATE_KEY_PATH = $key
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = & $py -c "import keyring; print(keyring.get_password('bakin-release', 'updater-key-password') or '', end='')"
    try { & $Do } finally {
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD, Env:TAURI_SIGNING_PRIVATE_KEY_PATH -ErrorAction SilentlyContinue
    }
}

# The native window's test probe (PLAN-1.0 A5, QA C175) never ships: the 1.0 app is built here
# without its feature (ui-smoke.ps1 -Native builds it in its own profile, target\smoke), and no
# release exe may contain the probe's marker (tests\test_probe_release.py checks the same).
# BAKIN_VERSION: the native updater's version (update.rs VERSION) is the release's.
Push-Location desktop
$env:BAKIN_VERSION = $version
try {
    cargo build --release --locked -p bakin
    if ($LASTEXITCODE) { throw 'cargo build of the 1.0 app (bakin) failed' }
} finally {
    Remove-Item Env:BAKIN_VERSION -ErrorAction SilentlyContinue
    Pop-Location
}
$exe = Join-Path $root 'desktop\target\release\bakin.exe'
if (-not (Test-Path $exe)) { throw "missing $exe" }
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($exe)).Contains('bakin-probe/')) { throw 'bakin.exe contains the test probe (bakin-probe/): never release it' }
Write-Host 'probe: not in the release exe'
Test-TelemetryOff $exe

$bundle = Join-Path $root 'desktop\target\release\bundle\native'
New-Item -ItemType Directory -Force $bundle | Out-Null

# The installer (no WebView2; upgrades a 0.24 install in place) and the native package, both with
# the frozen engine, both signed with the updater key (Tauri's CLI writes <file>.sig).
$setup = Join-Path $bundle "Bakin_${version}_x64-setup.exe"
& (Join-Path $PSScriptRoot 'build-installer.ps1') -Exe $exe -Out $setup -Version $version -CatalogDir $engine
$zip = New-NativePackage -Exe $exe -Dir $bundle -Catalog $engine
Push-Location desktop
try {
    Use-SigningKey {
        npx tauri signer sign $setup; if ($LASTEXITCODE) { throw 'signing the installer failed' }
        npx tauri signer sign $zip; if ($LASTEXITCODE) { throw 'signing the native package failed' }
    }
} finally { Pop-Location }
foreach ($f in $setup, $zip) { if (-not (Test-Path "$f.sig")) { throw "missing $f.sig" } }

# Code signing (Authenticode, PLAN 0.22.1, D11 SignPath): the installer ships unsigned on purpose
# until then; a broken signature always stops the release.
$auth = Get-AuthenticodeSignature $setup
if ($auth.Status -eq 'Valid') {
    Write-Host "signature: Valid ($($auth.SignerCertificate.Subject))"
} elseif ($auth.Status -eq 'NotSigned') {
    Write-Host 'signature: the installer is unsigned (no Authenticode until D11)'
} else {
    throw "installer has a broken signature ($($auth.Status)): $($auth.StatusMessage)"
}

# SHA-256 of the installer: printed, uploaded next to it (sha256sum format)
# and written under the release notes, for the download page.
$setupName = Split-Path $setup -Leaf
$sha256 = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$shaPath = "$setup.sha256"
[IO.File]::WriteAllText($shaPath, "$sha256  $setupName`n", [Text.UTF8Encoding]::new($false))

$latestPath = Join-Path $bundle 'latest.json'
Write-Feed $latestPath (Get-Platforms $setup $zip) $notes
Write-Host "installer: $setup ($([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB)"
Write-Host "native:    $zip"
Write-Host "sha256:    $sha256"
Write-Host "manifest:  $latestPath"

if ($Publish) {
    $section = ($notes -split '(?m)^(?=## )' | Where-Object { $_ -match "^## v?$([regex]::Escape($version))\b" } | Select-Object -First 1)
    $notesFile = Join-Path $env:TEMP "bakin-$version-notes.md"
    $body = ($section -replace '^## [^\r\n]*\r?\n', '').Trim() + "`n`n---`n`nSHA-256 de ``$setupName``:`n``$sha256``"
    [IO.File]::WriteAllText($notesFile, $body, [Text.UTF8Encoding]::new($false))
    gh release create $tag $setup $shaPath $zip $latestPath --repo $repo --title "Bakin $version" --notes-file $notesFile
    if ($LASTEXITCODE) { throw 'gh release create failed' }
    Remove-Item $notesFile
    Write-Host "published: https://github.com/$repo/releases/tag/$tag"
}
