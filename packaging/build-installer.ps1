# Builds the native app's installer (packaging/installer/bakin.nsi, PLAN-1.0 β B3) with NSIS.
#
#   .\packaging\build-installer.ps1 -Exe <bakin.exe> -Out <Bakin_<v>_x64-setup.exe>
#       [-Version 1.0.0] [-CatalogDir <engine-dist\bakin-catalog>]
#
# * -Exe: a bakin.exe built without the test probe (refused if it carries the probe's marker).
# * -CatalogDir: the frozen catalogue engine (build-catalog.ps1's output), installed in
#   engine\bakin-catalog\ (where bakin.exe looks for it). A release always has it; a dry run may
#   leave it out (the installer then ships without the catalogue). The 0.x engine
#   (bakin-engine.exe) is never shipped again (β B3).
# * makensis: -Makensis, $env:MAKENSIS, the PATH, Tauri's copy (%LOCALAPPDATA%\tauri\NSIS) or
#   Program Files. NSIS 3.08+ (Unicode, ManifestDPIAwareness).
# Nothing is signed or uploaded here: release.ps1 does that.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Out,
    [string]$Version = '',
    [string]$CatalogDir = '',
    [string]$Makensis = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# the version's one source: the app's crate
if (-not $Version) { $Version = (Select-String -Path (Join-Path $root 'desktop\app\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value }
if ($Version -notmatch '^(\d+)\.(\d+)\.(\d+)') { throw "version $Version is not x.y.z" }
$version4 = "$($Matches[1]).$($Matches[2]).$($Matches[3]).0"

$Exe = [IO.Path]::GetFullPath($Exe)
if (-not (Test-Path $Exe)) { throw "missing $Exe" }
if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Exe)).Contains('bakin-probe/')) { throw "$Exe contains the test probe (bakin-probe/): never package it" }

# an explicit -Makensis (the release workflow's verified NSIS, get-nsis.ps1) never falls back
if ($Makensis -and -not (Test-Path $Makensis)) { throw "makensis not found at $Makensis" }
$candidates = @($Makensis, $env:MAKENSIS, (Get-Command makensis -ErrorAction SilentlyContinue).Source,
    (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'), (Join-Path $env:ProgramFiles 'NSIS\makensis.exe')) | Where-Object { $_ -and (Test-Path $_) }
$nsis = $candidates | Select-Object -First 1
if (-not $nsis) { throw 'makensis not found (install NSIS 3, or set MAKENSIS)' }

$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
Remove-Item $Out -ErrorAction SilentlyContinue
$defs = @("/DVERSION=$Version", "/DVERSION4=$version4", "/DSRCEXE=$Exe", "/DROOT=$root", "/DOUTFILE=$Out")
if ($CatalogDir) {
    $CatalogDir = [IO.Path]::GetFullPath($CatalogDir)
    if (-not (Test-Path (Join-Path $CatalogDir 'bakin-catalog.exe'))) { throw "no bakin-catalog.exe in $CatalogDir" }
    $defs += "/DCATALOGDIR=$CatalogDir"
} else {
    Write-Host 'installer: built WITHOUT the catalogue engine (only for a dry run or a test)'
}
& $nsis /V2 /INPUTCHARSET UTF8 @defs (Join-Path $PSScriptRoot 'installer\bakin.nsi')
if ($LASTEXITCODE) { throw "makensis failed ($LASTEXITCODE)" }
if (-not (Test-Path $Out)) { throw "makensis wrote no $Out" }
Write-Host "installer: $Out ($([math]::Round((Get-Item $Out).Length / 1MB, 1)) MB)"
