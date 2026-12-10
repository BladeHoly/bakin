# The update test (PLAN-1.0 β B7, QA C361–C366): an old native build updates to a newer one,
# both as test copies in temp folders, from a fixture server on 127.0.0.1 with a key made for the
# run. Never the real feed, never Bakin's release key, never C:\Bakin or the user's Bakin.
#
#   pwsh -File packaging/update-test.ps1            build both (smoke profile + probe) and run
#   pwsh -File packaging/update-test.ps1 -Only C362 one scenario
#
# The two builds differ only in BAKIN_VERSION (compiled in: update.rs VERSION). The next smoke
# build compiles the app again with its usual version.
param([string]$Only = '', [string]$Old = '0.9.0', [string]$New = '0.9.1')
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path $env:TEMP ("bakin-update-test-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $work | Out-Null
$exe = Join-Path $root 'desktop\target\smoke\bakin.exe'
$code = 1
try {
    Push-Location (Join-Path $root 'desktop')
    try {
        foreach ($v in @($Old, $New)) {
            $env:BAKIN_VERSION = $v
            cargo build --locked --profile smoke -p bakin --features probe
            if ($LASTEXITCODE) { throw "cargo build of the native app ($v) failed" }
            New-Item -ItemType Directory -Force (Join-Path $work $v) | Out-Null
            Copy-Item $exe (Join-Path $work "$v\bakin.exe")
        }
    } finally {
        Remove-Item Env:BAKIN_VERSION -ErrorAction SilentlyContinue
        Pop-Location
    }
    $go = @('-C', (Join-Path $root 'tools\updatetest'), 'run', '.', 'e2e', '-old', (Join-Path $work "$Old\bakin.exe"), '-new', (Join-Path $work "$New\bakin.exe"), '-work', (Join-Path $work 'run'))
    if ($Only) { $go += @('-only', $Only) }
    $env:GOFLAGS = '-mod=mod'
    go @go
    $code = $LASTEXITCODE
} finally {
    Remove-Item Env:GOFLAGS -ErrorAction SilentlyContinue
    Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($work, 'OrdinalIgnoreCase') } | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep 1
    if ($env:BAKIN_SMOKE_KEEP -ne '1') { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue } else { Write-Host "kept: $work" }
}
exit $code
