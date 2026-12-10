# UI smoke test: builds Bakin with its test probe (`bakin --features probe`, its own cargo profile
# `smoke`, never target\release), runs it on throwaway data and checks every screen, dialog, menu,
# budget and the player over the probe (packaging\ui-smoke.mjs). Exits non-zero on any failure;
# release.ps1 runs it before every release.
#
# The copy cannot touch the installed Bakin: its windows open without focus, at the bottom of the
# z-order, on a second monitor if there is one (then off every monitor), each with its own
# BAKIN_HOME, BAKIN_MUTE=1, never registering bakin:// or hotkeys; they close at the end.
# The app opens the real library and queue by itself (β B3): the run sets BAKIN_SAMPLE=1 (the
# sample library, test copies only) and the checks on a real data folder (Imágenes, «una 0.24»,
# C530–C532) launch without it. Downloads go to bakin-fake-ytdlp (no network).
#
#   -Only <regex>   run only the checks whose name matches (an area, e.g. 'C9|C10|bandeja'
#                   or 'Configuración'); the build still happens (PLAN 0.23.3)
#   -WithUpdateTest then packaging/update-test.ps1: the native updater end to end
#   -Soak <min>     QA C1043: only the soak, the leak suite's actions round and round for that many
#                   minutes (60: the hour the roadmap asks), with the trend per hour; never in a normal run
#   -Native         accepted and ignored: the native window is the only one since β B3 (the web
#                   smoke of the Tauri app, over the Chrome DevTools Protocol, went with it)
param([string]$Only = '', [switch]$Native, [switch]$WithUpdateTest, [int]$Soak = 0)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# The user's folders guard (QA C484): a test copy must never write in the user's real Downloads,
# Music, Pictures or Videos (a smoke once made Downloads\Música). Before the run: names, sizes and
# times of what's there, top level and one level down, READ ONLY. After it: anything created,
# changed or gone fails the smoke, by name. Nothing there is ever modified or deleted.
function Get-UserFolders {
    $sf = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders'
    $dl = (Get-ItemProperty $sf -ErrorAction SilentlyContinue).'{374DE290-123F-4565-9164-39C4925E467B}'
    if (-not $dl) { $dl = Join-Path $env:USERPROFILE 'Downloads' }
    @($dl, [Environment]::GetFolderPath('MyMusic'), [Environment]::GetFolderPath('MyPictures'), [Environment]::GetFolderPath('MyVideos')) |
        Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Container) } | Select-Object -Unique
}
function Get-UserFoldersSnapshot {
    $snap = @{}
    foreach ($top in Get-UserFolders) {
        $snap[$top] = 'folder'
        foreach ($e in Get-ChildItem -LiteralPath $top -Force -ErrorAction SilentlyContinue) {
            $snap[$e.FullName] = "$($e.Length)|$($e.LastWriteTimeUtc.Ticks)"
            if ($e.PSIsContainer) {
                foreach ($c in Get-ChildItem -LiteralPath $e.FullName -Force -ErrorAction SilentlyContinue) {
                    $snap[$c.FullName] = "$($c.Length)|$($c.LastWriteTimeUtc.Ticks)"
                }
            }
        }
    }
    $snap
}
function Test-UserFoldersUntouched($before) {
    $after = Get-UserFoldersSnapshot
    $bad = @()
    foreach ($k in $after.Keys) {
        if (-not $before.ContainsKey($k)) { $bad += "created: $k" }
        elseif ($before[$k] -ne $after[$k]) { $bad += "changed: $k" }
    }
    foreach ($k in $before.Keys) { if (-not $after.ContainsKey($k)) { $bad += "gone: $k" } }
    if ($bad) {
        Write-Host ''
        Write-Host '!!! C484 FAILED: the run touched the user''s own folders (a test copy must stay in BAKIN_HOME):' -ForegroundColor Red
        $bad | Sort-Object | ForEach-Object { Write-Host "!!!   $_" -ForegroundColor Red }
        Write-Host '!!! Nothing was moved or deleted there: look and clean up by hand.' -ForegroundColor Red
        return $false
    }
    Write-Host "C484 ok: the user's Downloads, Music, Pictures and Videos are as they were ($($before.Count) entries)."
    $true
}
$userFolders = Get-UserFoldersSnapshot
# The real data folder guard (QA C910), the same way: %LOCALAPPDATA%\BakinData (and where
# redirect.txt moved it) is listed with sizes and times before and after, READ ONLY, and any change
# fails (2026-12-07 a test wrote 130 pictures into its imageinfo.json). packaging/real-data-guard.ps1
# does the listing; tools/bakincheck wraps pytest and cargo with it too.
. (Join-Path $PSScriptRoot 'real-data-guard.ps1')
$realData = Get-RealDataSnapshot

$work = Join-Path $env:TEMP ("bakin-smoke-native-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $work | Out-Null
$code = 1
try {
    Push-Location (Join-Path $root 'desktop')
    try {
        cargo build --locked --profile smoke -p bakin --features probe
        if ($LASTEXITCODE) { throw 'cargo build of the native app with the probe failed' }
        # yt-dlp's stand-in for Descargas (α6): Bakin's arguments in, yt-dlp's lines out, no network
        cargo build --locked --profile smoke -p bakin-core --bin bakin-fake-ytdlp
        if ($LASTEXITCODE) { throw 'cargo build of bakin-fake-ytdlp failed' }
        $env:BAKIN_SMOKE_FAKE_YTDLP = Join-Path $root 'desktop\target\smoke\bakin-fake-ytdlp.exe'
    } finally { Pop-Location }
    # a second monitor if there is one (games usually run on the first)
    Add-Type -AssemblyName System.Windows.Forms
    $screens = [System.Windows.Forms.Screen]::AllScreens
    $screen = ($screens | Where-Object { -not $_.Primary } | Select-Object -First 1)
    if (-not $screen) { $screen = $screens | Select-Object -First 1 }
    $env:BAKIN_SMOKE_AT = "$($screen.WorkingArea.X + 20),$($screen.WorkingArea.Y + 40)"
    $env:BAKIN_MUTE = '1'
    # off every monitor once the probe is up (QA C730): /resize to 1920 works whatever the
    # monitors are (a lone vertical 1080 one), and the window never shows over the user's work
    $env:BAKIN_PROBE_OFFSCREEN = '1'
    $vs = [System.Windows.Forms.SystemInformation]::VirtualScreen
    $env:BAKIN_SMOKE_DESKTOP = "$($vs.X),$($vs.Y),$($vs.Width),$($vs.Height)"
    # the sample library for every window that doesn't seed its own (β B3: the real one is the
    # default; the checks on a real library set BAKIN_SAMPLE=0 for their launch)
    $env:BAKIN_SAMPLE = '1'
    $env:BAKIN_LAN_LOOPBACK = '1'
    $env:BAKIN_DRY_WALLPAPER = '1'
    $env:BAKIN_DRY_MONITORS = '1920x1080,1080x1920'
    $env:RUST_BACKTRACE = '1'
    if ($Only) { $env:SMOKE_ONLY = $Only }
    if ($Soak -gt 0) { $env:BAKIN_SMOKE_SOAK_MIN = "$Soak"; if (-not $Only) { $env:SMOKE_ONLY = 'C1043' } }
    node (Join-Path $PSScriptRoot 'ui-smoke.mjs') native $work (Join-Path $root 'desktop\target\smoke\bakin.exe')
    $code = $LASTEXITCODE
    # -WithUpdateTest: an old native build updates to a newer one (update-test.ps1, QA C361–C366)
    if ($WithUpdateTest -and -not $Only) {
        pwsh -NoProfile -File (Join-Path $PSScriptRoot 'update-test.ps1')
        if ($LASTEXITCODE) { $code = 1 }
    }
    if ($code) {
        foreach ($f in Get-ChildItem $work -Filter '*-out.txt') {
            if ($f.Length) { Write-Host "--- $($f.Name)"; Get-Content $f.FullName | Select-Object -First 40 }
        }
    }
} finally {
    Remove-Item Env:SMOKE_ONLY, Env:BAKIN_SMOKE_AT, Env:BAKIN_MUTE, Env:BAKIN_PROBE_OFFSCREEN, Env:BAKIN_SMOKE_DESKTOP, Env:BAKIN_SAMPLE, Env:BAKIN_LAN_LOOPBACK, Env:BAKIN_DRY_WALLPAPER, Env:BAKIN_DRY_MONITORS, Env:RUST_BACKTRACE, Env:BAKIN_SMOKE_FAKE_YTDLP, Env:BAKIN_SMOKE_SOAK_MIN -ErrorAction SilentlyContinue
    # the windows were closed over the probe; anything left of this copy goes
    Get-Process bakin -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $root 'desktop\target\smoke\bakin.exe') } | Stop-Process -ErrorAction SilentlyContinue
    Start-Sleep 1
    if ($env:BAKIN_SMOKE_KEEP -ne '1') { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue } else { Write-Host "kept: $work" }
}
if (-not (Test-UserFoldersUntouched $userFolders)) { $code = 1 }
if (-not (Test-RealDataUntouched $realData)) { $code = 1 }
exit $code
