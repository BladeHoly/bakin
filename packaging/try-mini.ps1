# The 1.0's «Modo mínimo» as a separate copy, for the user to try by eye (PLAN-1.0 α2, D4).
#
#   .\packaging\try-mini.ps1 -Music 'D:\Música'      builds `bakin` (release) and opens the mini
#   .\packaging\try-mini.ps1 -Music ... -NoBuild     the last build as it is
#   .\packaging\try-mini.ps1 -Reset                   forgets the copy's data (its folder only)
#
# The copy never touches the installed Bakin: its own data folder (BAKIN_HOME, below), its own
# exe (desktop\target\release\bakin.exe). The music folder is only read (tags,
# covers in the tags, audio); nothing is written there. With sound: close the installed Bakin
# first (one owner of the media keys and of the music at a time; the script stops if it runs).
# The tray icon «Salir de Bakin» closes the copy.
param([string]$Music = '', [switch]$NoBuild, [switch]$Reset, [switch]$Force)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$home_ = Join-Path $env:LOCALAPPDATA 'BakinMiniTry'
$exe = Join-Path $root 'desktop\target\release\bakin.exe'

if ($Reset) {
    if (Test-Path $home_) { Remove-Item -Recurse -Force $home_ }
    Write-Host "Copy's data deleted: $home_"
    exit 0
}
$installed = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -in 'Bakin', 'bakin-desktop' -and $_.Path -ne $exe }
if ($installed -and -not $Force) {
    Write-Host 'The installed Bakin is running: close it from its tray icon first (or -Force to run both, the media keys then go to one of them).'
    exit 1
}
if (-not $NoBuild) {
    Push-Location (Join-Path $root 'desktop')
    try {
        cargo build --release -p bakin
        if ($LASTEXITCODE) { throw 'cargo build of bakin failed' }
    } finally { Pop-Location }
}
New-Item -ItemType Directory -Force $home_ | Out-Null
$line = '--mini'
if ($Music) {
    if (-not (Test-Path -LiteralPath $Music -PathType Container)) { throw "Not a folder: $Music" }
    # quoted for the command line (a trailing \ would escape the quote)
    $line += ' --music "' + $Music.TrimEnd('\') + '"'
}
$env:BAKIN_HOME = $home_
try {
    Start-Process -FilePath $exe -ArgumentList $line | Out-Null
} finally {
    Remove-Item Env:BAKIN_HOME -ErrorAction SilentlyContinue
}
Write-Host "Mini open (data: $home_). The tray icon › «Salir de Bakin» closes it."
