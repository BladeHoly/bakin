# The real data folder guard (QA C910): no test suite or smoke may read into or write the user's
# real %LOCALAPPDATA%\BakinData (2026-12-07 a pytest thread wrote 130 pictures into its
# imageinfo.json, and an agent's run left 7 songs in library\audio-tags.json).
#
# Dot-source it (ui-smoke.ps1 does, next to the C484 guard), or run it:
#   pwsh -File packaging/real-data-guard.ps1 -Save <file>    list the folder into <file>
#   pwsh -File packaging/real-data-guard.ps1 -Check <file>   compare with it; exit 1 on a change
# Only names, sizes and times are read; nothing there is ever opened, modified or deleted.
#
# While the user's own Bakin runs (not a test copy from a build folder) it keeps changing its
# state files as they play music, so those are left out of the comparison and the guard says so;
# the engine's caches (imageinfo.json, library\…) and anything new are still checked.
param([string]$Save = '', [string]$Check = '')

function Get-RealDataFolders {
    $local = $env:LOCALAPPDATA
    if (-not $local) { $local = Join-Path $env:USERPROFILE 'AppData\Local' }
    $base = Join-Path $local 'BakinData'
    $out = @($base)
    $redirect = Join-Path $base 'redirect.txt'
    if (Test-Path -LiteralPath $redirect -PathType Leaf) {
        $moved = (Get-Content -LiteralPath $redirect -Raw -ErrorAction SilentlyContinue)
        if ($moved) { $moved = $moved.Trim() }
        if ($moved -and [IO.Path]::IsPathRooted($moved) -and (Test-Path -LiteralPath $moved -PathType Container)) { $out += $moved }
    }
    $out | Where-Object { Test-Path -LiteralPath $_ -PathType Container }
}

function Get-RealDataSnapshot {
    $snap = @{}
    foreach ($top in Get-RealDataFolders) {
        $snap[$top] = 'folder'
        foreach ($e in Get-ChildItem -LiteralPath $top -Force -Recurse -File -ErrorAction SilentlyContinue) {
            $snap[$e.FullName] = "$($e.Length)|$($e.LastWriteTimeUtc.Ticks)"
        }
    }
    $snap
}

# The user's own Bakin (installed, not a build or test copy) is running.
function Test-UsersBakinRunning {
    [bool](Get-Process bakin -ErrorAction SilentlyContinue | Where-Object {
        -not $_.Path -or $_.Path -notmatch '\\(target|worktrees|Temp)\\' })
}

# What a running Bakin rewrites by itself while the user listens (relative to the data folder).
$script:LiveState = '^(ui-state\.json|ui-settings\.json|queue\.json|mini\.json|library-folders\.json|wallpapers\.json|media\.json|follows\.json|hotkeys\.json|(cache|logs|music|thumbs|wallpapers|native-host)\\.*|.*\.tmp)$'

function Test-RealDataUntouched($before) {
    $after = Get-RealDataSnapshot
    $live = Test-UsersBakinRunning
    $tops = @(Get-RealDataFolders)
    $isLive = {
        param($k)
        if (-not $live) { return $false }
        foreach ($t in $tops) {
            if ($k.StartsWith($t + '\', [StringComparison]::OrdinalIgnoreCase)) {
                return $k.Substring($t.Length + 1) -match $script:LiveState
            }
        }
        $false
    }
    $bad = @(); $skipped = 0
    foreach ($k in $after.Keys) {
        if (-not $before.ContainsKey($k)) { if (& $isLive $k) { $skipped++ } else { $bad += "created: $k" } }
        elseif ($before[$k] -ne $after[$k]) { if (& $isLive $k) { $skipped++ } else { $bad += "changed: $k" } }
    }
    foreach ($k in $before.Keys) { if (-not $after.ContainsKey($k)) { if (& $isLive $k) { $skipped++ } else { $bad += "gone: $k" } } }
    if ($bad) {
        Write-Host ''
        Write-Host '!!! C910 FAILED: the run touched the user''s real BakinData (tests must use their own BAKIN_HOME):' -ForegroundColor Red
        $bad | Sort-Object | ForEach-Object { Write-Host "!!!   $_" -ForegroundColor Red }
        Write-Host '!!! Nothing was moved or deleted there: look and clean up by hand (with a backup).' -ForegroundColor Red
        return $false
    }
    $note = if ($live) { " (your Bakin is running: $skipped change(s) to its own state files not counted)" } else { '' }
    Write-Host "C910 ok: the user's real BakinData is as it was ($($before.Count) entries)$note."
    $true
}

if ($Save) {
    Get-RealDataSnapshot | ConvertTo-Json -Compress | Set-Content -LiteralPath $Save -Encoding utf8
    exit 0
}
if ($Check) {
    $h = @{}
    (Get-Content -LiteralPath $Check -Raw | ConvertFrom-Json).PSObject.Properties | ForEach-Object { $h[$_.Name] = $_.Value }
    if (Test-RealDataUntouched $h) { exit 0 } else { exit 1 }
}
