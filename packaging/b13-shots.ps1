# B13's captures (PLAN-1.0 B13, QA C611–C616): every screen, dialog, menu and state of the native
# window at each size, in %TEMP%\bakin-b13 (never the repo). Until β B3 it also took the web/Tauri
# app beside it; that app is gone, so the run is native only. Builds the test copy once, then runs
# tools/b13shots (Go), which drives up to 5 copies at once (3 when free memory is under 6 GB or a
# run timed out) over their probe. -SkipExisting keeps what is on disk (but not what failed: -RedoLog <old output>).
# Each area writes <area>\index.json and <area>\DONE as soon as its captures are complete. Generated library and pictures only.
#
#   pwsh -File packaging/b13-shots.ps1 [-Areas a,b,c,d] [-Only <regex>] [-Par 3] [-NoBuild]
#       [-Widths 720,980,1280,1920] [-Presets sobrio,vidrio,cristal] [-Langs es,en] [-Out %TEMP%\bakin-b13]
#       [-Scaled 980s150,1280s150 [-ScaledPresets vidrio] [-ScaledLangs es]]
#
# * -Scaled: those widths again at another display scale (1280s150 = 1280 logical px at 150 %),
#   only in -ScaledPresets / -ScaledLangs: the probe's /dpi (a WM_DPICHANGED to its own
#   window: the PC's monitors stay as they are).
# * The mini's ⋯ menu is also taken while it opens (mini-menu-abriendo-tNNNN: NNNN ms after the
#   click, animations on). PrintWindow sees what the app drew, not a frame DWM stretched.
#
# * Native: `bakin --features probe` (cargo profile `smoke`, like ui-smoke.ps1 -Native) and
#   bakin-fake-ytdlp. Each run opens without focus, at the bottom of the z-order, on a second
#   monitor if there is one, with its own BAKIN_HOME and probe port; BAKIN_MUTE=1.
# * Nothing reaches the user's mouse, keyboard, focus, desktop, registry or folders (the C484
#   guard runs at the end). Build with CARGO_BUILD_JOBS=8 at BelowNormal priority.
param([string]$Areas = 'a,b,c,d', [string]$Only = '', [int]$Par = 5, [switch]$SkipExisting, [string]$RedoLog = '', [switch]$NoBuild,
    [string]$Widths = '720,980,1280,1920', [string]$Presets = 'sobrio,vidrio,cristal', [string]$Langs = 'es,en',
    [string]$Scaled = '', [string]$ScaledPresets = 'vidrio', [string]$ScaledLangs = 'es',
    [string]$Out = (Join-Path ([IO.Path]::GetTempPath()) 'bakin-b13'))
$ErrorActionPreference = 'Stop'
(Get-Process -Id $PID).PriorityClass = 'BelowNormal'
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '8' }
$root = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $root 'desktop'
$target = Join-Path $desktop 'target'

Add-Type -AssemblyName System.Windows.Forms
$screens = [System.Windows.Forms.Screen]::AllScreens
$screen = ($screens | Where-Object { -not $_.Primary } | Select-Object -First 1)
if (-not $screen) { $screen = $screens | Select-Object -First 1 }
$at = "$($screen.WorkingArea.X + 20),$($screen.WorkingArea.Y + 40)"

if (-not $NoBuild) {
    Push-Location $desktop
    try {
        cargo build --locked --profile smoke -p bakin --features probe
        if ($LASTEXITCODE) { throw 'cargo build of the native app with the probe failed' }
        cargo build --locked --profile smoke -p bakin-core --bin bakin-fake-ytdlp
        if ($LASTEXITCODE) { throw 'cargo build of bakin-fake-ytdlp failed' }
    } finally { Pop-Location }
}
$env:B13_FAKE_YTDLP = Join-Path $target 'smoke\bakin-fake-ytdlp.exe'
$env:GOFLAGS = '-mod=mod'
# native only since β B3 (the Tauri app is gone): tools/b13shots still knows the web side, unused
$args2 = @('-native', (Join-Path $target 'smoke\bakin.exe'), '-skip-web',
    '-areas', $Areas, '-par', $Par, '-at', $at, '-widths', $Widths, '-presets', $Presets, '-langs', $Langs, '-out', $Out)
if ($Only) { $args2 += @('-only', $Only) }
if ($Scaled) { $args2 += @('-scaled', $Scaled, '-scaled-presets', $ScaledPresets, '-scaled-langs', $ScaledLangs) }
if ($SkipExisting) { $args2 += '-skip-existing' }
if ($RedoLog) { $args2 += @('-redo-log', $RedoLog) }
go -C (Join-Path $root 'tools\b13shots') run . @args2
exit $LASTEXITCODE
