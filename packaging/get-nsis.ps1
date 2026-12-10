# NSIS for the release workflow, pinned and verified (PLAN-1.0 β B5, QA C580).
#
# Before: `choco install nsis` with no hash check, so a swapped package would have built (and,
# through the installer, run on every user's PC) whatever it liked. Now:
#   1. the archive is the one the Tauri CLI pins (tauri-apps/binary-releases nsis-3.13.zip),
#      checked against the same SHA-1 the CLI carries, with a size cap;
#   2. every extracted file must match packaging/nsis-3.13.sha256 (SHA-256), and the tree may
#      hold nothing else. Only then is makensis used.
#
#   .\packaging\get-nsis.ps1 -Dest <folder>     download, verify, print the makensis path
#   .\packaging\get-nsis.ps1 -Verify <folder>   verify an extracted NSIS tree (no network)
#   .\packaging\get-nsis.ps1 -SelfTest          offline: a good tree passes, a changed byte,
#                                               an extra DLL and a missing file are refused
param(
    [string]$Dest = '',
    [string]$Verify = '',
    [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'

$Url = 'https://github.com/tauri-apps/binary-releases/releases/download/nsis-3.13/nsis-3.13.zip'
$Sha1 = 'DB14F8AF2EA346B786C6AE19343F61AAF5E09B8E'   # the Tauri CLI's pin for this archive
$MaxBytes = 20MB
$Manifest = Join-Path $PSScriptRoot 'nsis-3.13.sha256'

function Read-Manifest {
    $map = @{}
    foreach ($line in Get-Content $Manifest -Encoding utf8) {
        if (-not $line -or $line.StartsWith('#')) { continue }
        if ($line -notmatch '^([0-9a-f]{64})  (.+)$') { throw "bad manifest line: $line" }
        $map[$Matches[2]] = $Matches[1]
    }
    if ($map.Count -lt 100) { throw "manifest too short ($($map.Count))" }
    $map
}

# Throws naming the first difference; returns the makensis path when the tree is exactly NSIS 3.13.
function Test-NsisTree([string]$root) {
    $root = (Resolve-Path $root).Path.TrimEnd('\')
    $want = Read-Manifest
    $seen = @{}
    foreach ($f in Get-ChildItem -Recurse -File -Force $root) {
        $rel = $f.FullName.Substring($root.Length + 1).Replace('\', '/')
        if (-not $want.ContainsKey($rel)) { throw "NSIS: unexpected file $rel" }
        $hash = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLower()
        if ($hash -ne $want[$rel]) { throw "NSIS: $rel does not match its SHA-256" }
        $seen[$rel] = $true
    }
    foreach ($rel in $want.Keys) { if (-not $seen.ContainsKey($rel)) { throw "NSIS: missing $rel" } }
    Join-Path $root 'makensis.exe'
}

function Invoke-SelfTest {
    $src = Join-Path $env:LOCALAPPDATA 'tauri\NSIS'
    if (-not (Test-Path (Join-Path $src 'Bin\makensis.exe'))) { Write-Host 'SKIP: no local NSIS 3.13 (Tauri CLI copy)'; return }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("bakin-nsis-selftest-" + [guid]::NewGuid().ToString('N'))
    try {
        Copy-Item -Recurse $src $tmp
        $extra = Join-Path $tmp 'Plugins\x86-unicode\additional'   # Tauri's own plugin, not NSIS's
        if (Test-Path $extra) { Remove-Item -Recurse -Force $extra }
        $null = Test-NsisTree $tmp
        Write-Host 'ok: the pinned tree passes'
        $fails = 0
        $stub = Join-Path $tmp 'Stubs\zlib-x86-unicode'
        $bytes = [IO.File]::ReadAllBytes($stub); $orig = $bytes[100]; $bytes[100] = $orig -bxor 1
        [IO.File]::WriteAllBytes($stub, $bytes)
        try { $null = Test-NsisTree $tmp; Write-Host 'FAIL: a changed stub passed'; $fails++ } catch { Write-Host "ok: changed stub refused ($_)" }
        $bytes[100] = $orig; [IO.File]::WriteAllBytes($stub, $bytes)
        Set-Content (Join-Path $tmp 'Plugins\x86-unicode\evil.dll') 'x'
        try { $null = Test-NsisTree $tmp; Write-Host 'FAIL: an extra DLL passed'; $fails++ } catch { Write-Host "ok: extra DLL refused ($_)" }
        Remove-Item (Join-Path $tmp 'Plugins\x86-unicode\evil.dll')
        Remove-Item (Join-Path $tmp 'Bin\makensis.exe')
        try { $null = Test-NsisTree $tmp; Write-Host 'FAIL: a missing makensis passed'; $fails++ } catch { Write-Host "ok: missing file refused ($_)" }
        if ($fails) { throw "get-nsis self-test: $fails failure(s)" }
        Write-Host 'get-nsis self-test: all ok'
    } finally {
        if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
    }
}

if ($SelfTest) { Invoke-SelfTest; return }
if ($Verify) { Test-NsisTree $Verify; return }
if (-not $Dest) { throw 'pass -Dest, -Verify or -SelfTest' }

$work = Join-Path ([IO.Path]::GetTempPath()) ("bakin-nsis-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force $work | Out-Null
try {
    $zip = Join-Path $work 'nsis.zip'
    Invoke-WebRequest -Uri $Url -OutFile $zip -MaximumRedirection 5 -UseBasicParsing
    $len = (Get-Item $zip).Length
    if ($len -le 0 -or $len -gt $MaxBytes) { throw "NSIS archive has an unexpected size ($len bytes)" }
    $got = (Get-FileHash $zip -Algorithm SHA1).Hash
    if ($got -ne $Sha1) { throw "NSIS archive SHA-1 mismatch ($got)" }
    $x = Join-Path $work 'x'
    Expand-Archive -LiteralPath $zip -DestinationPath $x
    $top = @(Get-ChildItem -Force $x)
    $tree = if ($top.Count -eq 1 -and $top[0].PSIsContainer) { $top[0].FullName } else { $x }
    $null = Test-NsisTree $tree
    if (Test-Path $Dest) { throw "$Dest already exists" }
    Move-Item $tree $Dest
    Test-NsisTree $Dest
} finally {
    if (Test-Path $work) { Remove-Item -Recurse -Force $work }
}
