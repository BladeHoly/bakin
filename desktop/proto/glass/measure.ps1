# Z2 harness: runs each glass mode with the screen still (a static window of ours behind) and with
# something moving behind (a generated animated window of ours), and samples, from 5 s to 15 s:
# GPU % of the process and of dwm.exe (PDH «GPU Engine», all engines summed), CPU % (of the whole
# machine), and reads the app's own measure JSON (first frame, private working set, layer stats).
# Never moves the mouse, never types, never activates a window; checks that nothing stole focus.
#   pwsh desktop/proto/glass/measure.ps1 -Exe <bakin-proto-glass.exe> -Out <dir>
param([Parameter(Mandatory)] [string] $Exe, [Parameter(Mandatory)] [string] $Out, [int] $Seconds = 16)

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Fg {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr h, out int pid);
  public static int Pid() { int p; GetWindowThreadProcessId(GetForegroundWindow(), out p); return p; }
}
'@

$env:BAKIN_MUTE = '1'
New-Item -ItemType Directory -Force $Out | Out-Null
$cores = [Environment]::ProcessorCount
$dwm = (Get-Process dwm | Select-Object -First 1).Id
$runs = @(
  @{ name = 'a';         mode = 'a';      env = $null },
  @{ name = 'mica';      mode = 'mica';   env = $null },
  @{ name = 'b';         mode = 'b';      env = $null },
  @{ name = 'b-nodcomp'; mode = 'b';      env = 'GPUI_DISABLE_DIRECT_COMPOSITION' },
  @{ name = 'c';         mode = 'c';      env = $null },
  @{ name = 'c-same';    mode = 'c-same'; env = $null }
)
$rows = @()
foreach ($r in $runs) {
  foreach ($behind in 'still', 'moving', 'minimized') {
    if ($behind -eq 'minimized' -and $r.mode -ne 'c') { continue }
    $flag = @{ still = '--still'; moving = '--animate'; minimized = '--still --minimized' }[$behind]
    $json = Join-Path $Out "$($r.name)-$behind.json"
    Remove-Item $json -ErrorAction SilentlyContinue
    if ($r.env) { Set-Item "env:$($r.env)" '1' } else { Remove-Item env:GPUI_DISABLE_DIRECT_COMPOSITION -ErrorAction SilentlyContinue }
    $fgBefore = [Fg]::Pid()
    $p = Start-Process $Exe -ArgumentList "--mode $($r.mode) $flag --seconds $Seconds --measure `"$json`"" -PassThru
    Start-Sleep -Seconds 5
    $stole = ([Fg]::Pid() -eq $p.Id)
    $cpu0 = $p.TotalProcessorTime; $sw = [Diagnostics.Stopwatch]::StartNew()
    $paths = @("\GPU Engine(pid_$($p.Id)_*)\Utilization Percentage", "\GPU Engine(pid_$($dwm)_*)\Utilization Percentage")
    $sets = Get-Counter $paths -SampleInterval 1 -MaxSamples 9 -ErrorAction SilentlyContinue
    $p.Refresh(); $cpu1 = $p.TotalProcessorTime; $wall = $sw.Elapsed.TotalSeconds
    $gpuSelf = @(); $gpuDwm = @()
    foreach ($set in $sets) {
      $gpuSelf += [Math]::Min(100, ($set.CounterSamples | Where-Object { $_.Path -match "pid_$($p.Id)_" } | Measure-Object CookedValue -Sum).Sum)
      $gpuDwm  += [Math]::Min(100, ($set.CounterSamples | Where-Object { $_.Path -match "pid_$($dwm)_" } | Measure-Object CookedValue -Sum).Sum)
    }
    $p.WaitForExit(($Seconds + 15) * 1000) | Out-Null
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
    $m = if (Test-Path $json) { Get-Content $json -Raw | ConvertFrom-Json } else { $null }
    $row = [ordered]@{
      run = $r.name; behind = $behind
      gpu_self_pct = [Math]::Round(($gpuSelf | Measure-Object -Average).Average, 2)
      gpu_dwm_pct = [Math]::Round(($gpuDwm | Measure-Object -Average).Average, 2)
      cpu_pct = [Math]::Round(($cpu1 - $cpu0).TotalSeconds / $wall / $cores * 100, 2)
      cpu_pct_one_core = [Math]::Round(($cpu1 - $cpu0).TotalSeconds / $wall * 100, 2)
      private_ws_mb = $m.private_ws_mb; first_frame_ms = $m.first_frame_ms
      ui_fps = $m.steady.ui_frames_per_s; layer_draws_per_s = $m.steady.layer_draws_per_s
      layer_gated_per_s = $m.steady.layer_gated_per_s
      lag_p50 = $m.layer.lag_ms_p50; lag_p95 = $m.layer.lag_ms_p95; releases = $m.layer.releases
      layer_error = $m.layer.error; stole_focus = $stole; fg_before = $fgBefore
    }
    $rows += [pscustomobject]$row
    [pscustomobject]$row | ConvertTo-Json -Compress | Add-Content (Join-Path $Out 'results.jsonl')
    Write-Host ("{0,-10} {1,-9} gpu {2,6}% dwm {3,6}% cpu {4,5}% ws {5,6} MB ff {6,6} ms draws/s {7}" -f $r.name, $behind, $row.gpu_self_pct, $row.gpu_dwm_pct, $row.cpu_pct, $row.private_ws_mb, $row.first_frame_ms, $row.layer_draws_per_s)
  }
}
Remove-Item env:GPUI_DISABLE_DIRECT_COMPOSITION -ErrorAction SilentlyContinue
$rows | Format-Table -AutoSize | Out-String -Width 250
