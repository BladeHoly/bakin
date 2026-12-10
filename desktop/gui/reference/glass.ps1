# The glass comparison (B13 (e), docs/research/2026-11-13-b13-glass.md): glass-midas' own
# components with their script (real backdrop-filter and SVG refraction, the tier WebView2 gets)
# next to the native kit, both over the same picture.
#
#   pwsh desktop/gui/reference/glass.ps1 [-Out DIR] [-Exe bakin.exe] [-WebOnly]
#
# 1. glass-stage.html (glass-midas' docs stage: grid, three lights, big text) -> stage.png, once.
# 2. `bakin --glass-board <png> --stage <png> --look <preset>` (feature `shot`): the native board,
#    its own window off screen and without focus, PrintWindow. Also writes Bakin's own backdrop
#    at the board's size (`--backdrop-out`) for the second background.
# 3. glass-board.html?bg=<png>[&glass=blur|solid][&dialog=1] in headless Edge (a throwaway profile,
#    no CDP, no window), at the same size.
# 4. `bakin-compare diff` side by side: <Out>\pair-<background>-<look>.png (native | web | diff).
#
# Generated pictures only. Needs `cargo build -p bakin --features shot` first.
param([string]$Out = (Join-Path ([IO.Path]::GetTempPath()) 'bakin-b13\e-glass'), [string]$Exe = '', [switch]$WebOnly)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$desktop = Resolve-Path (Join-Path $here '..\..')
if (-not $Exe) { $Exe = Join-Path $desktop 'target\debug\bakin.exe' }
$tool = Join-Path (Split-Path $Exe) 'bakin-compare.exe'
$edge = @("${env:ProgramFiles(x86)}\Microsoft\Edge\Application\msedge.exe", "$env:ProgramFiles\Google\Chrome\Application\chrome.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
$profile = Join-Path ([IO.Path]::GetTempPath()) 'bakin-glass-edge'
New-Item -ItemType Directory -Force $Out, $profile | Out-Null
$W = 960; $H = 540
$refUrl = 'file:///' + (($here -replace '\\', '/') -replace ' ', '%20')

function Web([string]$query, [string]$png) {
    if (Test-Path $png) { [IO.File]::Delete($png) }
    Start-Process -FilePath $edge -Wait -WindowStyle Hidden -ArgumentList @(
        '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', '--disable-extensions',
        '--allow-file-access-from-files', '--force-color-profile=srgb', "--user-data-dir=`"$profile`"",
        '--force-device-scale-factor=1', "--window-size=$W,$H", '--virtual-time-budget=3000', "--screenshot=`"$png`"",
        "$refUrl/glass-board.html?$query")
    for ($i = 0; $i -lt 60 -and -not (Test-Path $png); $i++) { Start-Sleep -Milliseconds 100 }
}

# 1. the stage (glass-midas' demo background), next to the page so it loads from file://
$stage = Join-Path $here 'stage.gen.png'
if (-not (Test-Path $stage)) {
    $tmp = Join-Path $Out 'stage.png'
    Start-Process -FilePath $edge -Wait -WindowStyle Hidden -ArgumentList @(
        '--headless=new', '--disable-gpu', '--hide-scrollbars', '--no-first-run', "--user-data-dir=`"$profile`"",
        '--force-device-scale-factor=1', "--window-size=$W,$H", "--screenshot=`"$tmp`"", "$refUrl/glass-stage.html")
    for ($i = 0; $i -lt 60 -and -not (Test-Path $tmp); $i++) { Start-Sleep -Milliseconds 100 }
    Copy-Item $tmp $stage -Force
}
$bakinBg = Join-Path $here 'backdrop.gen.png'

# 2. native boards (one window at a time, a test copy, no sound)
if (-not $WebOnly) {
    $env:BAKIN_HOME = Join-Path $Out 'home'
    $env:BAKIN_MUTE = '1'
    $env:BAKIN_NO_ANIM = '1'
    New-Item -ItemType Directory -Force $env:BAKIN_HOME | Out-Null
    foreach ($look in 'none', 'sobrio', 'original') {
        foreach ($bg in 'stage', 'bakin') {
            foreach ($d in '', '-dialog') {
                $png = Join-Path $Out "native-$bg-$look$d.png"
                $a = @('--glass-board', "`"$png`"", '--look', $look, '--size', $W, $H)
                if ($bg -eq 'stage') { $a += @('--stage', "`"$stage`"") } else { $a += @('--backdrop-out', "`"$bakinBg`"") }
                if ($d) { $a += '--dialog' }
                Start-Process -FilePath $Exe -ArgumentList $a -Wait -NoNewWindow
            }
        }
    }
}

# 3. web boards: glass-midas as it is (refraction), its blur tier and its solid tier
foreach ($bg in @(@('stage', 'stage.gen.png'), @('bakin', 'backdrop.gen.png'))) {
    foreach ($g in '', 'blur', 'solid') {
        $suffix = if ($g) { "-$g" } else { '' }
        Web "bg=$($bg[1])&glass=$g" (Join-Path $Out "web-$($bg[0])$suffix.png")
        Web "bg=$($bg[1])&glass=$g&dialog=1" (Join-Path $Out "web-$($bg[0])$suffix-dialog.png")
    }
}

# 4. pairs: native look against the glass-midas tier it follows
if (Test-Path $tool) {
    foreach ($bg in 'stage', 'bakin') {
        foreach ($p in @(@('none', ''), @('original', ''), @('sobrio', '-solid'))) {
            foreach ($d in '', '-dialog') {
                $n = Join-Path $Out "native-$bg-$($p[0])$d.png"
                $w = Join-Path $Out "web-$bg$($p[1])$d.png"
                if ((Test-Path $n) -and (Test-Path $w)) {
                    Write-Output "$bg-$($p[0])$d $(& $tool diff $n $w (Join-Path $Out "pair-$bg-$($p[0])$d.png"))"
                }
            }
        }
    }
}
