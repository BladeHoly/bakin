# Runs the Z6/Z10 matrix of the list prototype one case at a time and checks, every
# 100 ms, that the prototype never becomes the foreground window (it must not steal focus).
#   pwsh desktop/proto/list/run.ps1 -Covers <dir> -Out <dir>
param(
    [Parameter(Mandatory)] [string] $Covers,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Exe = "$env:USERPROFILE\.bakin-proto-target\release\bakin-proto-list.exe",
    [string[]] $Only = @()
)
$ErrorActionPreference = 'Stop'
Add-Type -MemberDefinition @'
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(System.IntPtr h, out uint pid);
'@ -Name Fg -Namespace ProtoList

$cases = [ordered]@{
    'list-lru32-t36'    = @('mode=lru', 'cap_mb=32', 'thumb=36')
    'list-retain-t36'   = @('mode=retain', 'thumb=36')
    'list-lru32-t96'    = @('mode=lru', 'cap_mb=32', 'thumb=96')
    'list-retain-t96'   = @('mode=retain', 'thumb=96')
    'list-lru4-t96'     = @('mode=lru', 'cap_mb=4', 'thumb=96')
    'grid-lru32'        = @('mode=lru', 'cap_mb=32', 'view=grid', 'items=3000')
    'grid-lru16'        = @('mode=lru', 'cap_mb=16', 'view=grid', 'items=3000')
    'grid-retain'       = @('mode=retain', 'view=grid', 'items=3000')
    'list-retainfull-800' = @('mode=retain-full', 'items=800', 'idle_secs=5')
}
New-Item -ItemType Directory -Force $Out | Out-Null
foreach ($name in $cases.Keys) {
    if ($Only.Count -and $name -notin $Only) { continue }
    $json = Join-Path $Out "$name.json"
    Remove-Item $json -ErrorAction SilentlyContinue
    $p = Start-Process $Exe -ArgumentList (@('run', $Covers, $json, 'show=1') + $cases[$name]) -PassThru
    $stole = 0
    $t0 = Get-Date
    while (-not $p.HasExited) {
        $fgPid = 0
        [ProtoList.Fg]::GetWindowThreadProcessId([ProtoList.Fg]::GetForegroundWindow(), [ref]$fgPid) | Out-Null
        if ($fgPid -eq $p.Id) { $stole++ }
        if (((Get-Date) - $t0).TotalSeconds -gt 240) { $p.Kill(); Write-Warning "$name timed out"; break }
        Start-Sleep -Milliseconds 100
    }
    "$name : exit=$($p.ExitCode) foreground_samples_owned=$stole secs=$([int]((Get-Date) - $t0).TotalSeconds)"
    if (Test-Path $json) { Add-Content $json "`n// foreground_samples_owned=$stole" }
}
