# The native installer's test (PLAN-1.0 β B3, QA C485–C495): installs, upgrades a fake 0.24,
# survives a failed and a cut install, reinstalls, follows an install moved by hand and uninstalls,
# keeping or deleting the data, all SILENTLY inside one folder under %TEMP%.
#
#   pwsh -File packaging/install-test.ps1 [-Exe <bakin.exe>] [-Setup <setup.exe>] [-Keep]
#
# * -Exe: a bakin.exe without the probe (default desktop\target\debug\bakin.exe, built
#   with `cargo build -p bakin` if missing); the installer is built around it unless -Setup.
# * Everything runs with the installer's test switch /TESTROOT=<%TEMP%\bakin-install-test-…>:
#   registry keys under HKCU\Software\BakinTest\<that folder's name>\Software\…, Start menu,
#   desktop, taskbar pins and %LOCALAPPDATA% as folders inside it, data in <it>\home
#   (BAKIN_HOME), the Recycle Bin faked (BAKIN_FAKE_BIN). Bakin is never started.
# * It NEVER installs into C:\Bakin or %LOCALAPPDATA%\Programs\Bakin, never writes the real
#   HKCU\Software\Classes\bakin, Run, native-messaging or AUMID keys, and never touches the
#   installed Bakin: those are read (never printed) before and after, and must be equal (C494).
param([string]$Exe = '', [string]$Setup = '', [switch]$Keep)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$failures = [Collections.Generic.List[string]]::new()
function Check([string]$name, [scriptblock]$body) {
    try {
        $bad = @(& $body | Where-Object { $_ })
    } catch { $bad = @("error: $($_.Exception.Message)") }
    if ($bad.Count) { $failures.Add("$name — $($bad -join ' · ')"); Write-Host "FAIL $name — $($bad -join ' · ')" }
    else { Write-Host "ok   $name" }
}

# ---------------------------------------------------------------- the real state (read only)
$realKeys = @(
    'Software\Classes\bakin', 'Software\Classes\bakin\shell\open\command',
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\Bakin', 'Software\BladeHoly\Bakin',
    'Software\Classes\AppUserModelId\dev.bakin.desktop',
    'Software\Google\Chrome\NativeMessagingHosts\dev.bakin.cookies', 'Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\dev.bakin.cookies',
    'Software\Microsoft\Edge\NativeMessagingHosts\dev.bakin.cookies', 'Software\Chromium\NativeMessagingHosts\dev.bakin.cookies',
    'Software\Mozilla\NativeMessagingHosts\dev.bakin.cookies')
function Real-State {
    $parts = foreach ($k in $realKeys) { (Get-ItemProperty "HKCU:\$k" -ErrorAction SilentlyContinue | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress) }
    $parts += (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).Bakin
    # and the user's own folders (the smokes' C484 guard): names and times, never contents
    foreach ($k in 'MyMusic', 'MyPictures', 'MyVideos') { $parts += (Get-ChildItem ([Environment]::GetFolderPath($k)) -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)@$($_.LastWriteTimeUtc.Ticks)" }) -join ',' }
    $parts += (Get-ChildItem (Join-Path $env:USERPROFILE 'Downloads') -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)@$($_.LastWriteTimeUtc.Ticks)" }) -join ','
    foreach ($p in 'C:\Bakin', (Join-Path $env:LOCALAPPDATA 'Programs\Bakin'), (Join-Path ([Environment]::GetFolderPath('Programs')) 'Bakin.lnk'), (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Bakin.lnk')) {
        $parts += if (Test-Path $p) { (Get-ChildItem $p -Force -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)@$($_.LastWriteTimeUtc.Ticks)" }) -join ',' } else { "none:$p" }
    }
    $sha = [Security.Cryptography.SHA256]::Create()
    [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes(($parts -join "`n"))))
}
$realBefore = Real-State

# ---------------------------------------------------------------- the run's folder and builds
$root = Join-Path ([IO.Path]::GetFullPath($env:TEMP)) ("bakin-install-test-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
foreach ($forbidden in 'C:\Bakin', (Join-Path $env:LOCALAPPDATA 'Programs\Bakin')) {
    if ($root.StartsWith($forbidden, 'OrdinalIgnoreCase')) { throw "refusing to test inside $forbidden" }
}
$leaf = Split-Path $root -Leaf
$regRoot = "HKCU:\Software\BakinTest\$leaf"
$reg = "$regRoot\Software"
New-Item -ItemType Directory -Force $root | Out-Null
Write-Host "install test in $root"

if (-not $Setup) {
    if (-not $Exe) {
        $Exe = Join-Path $repo 'desktop\target\debug\bakin.exe'
        if (-not (Test-Path $Exe)) {
            Push-Location (Join-Path $repo 'desktop')
            $env:CARGO_BUILD_JOBS = '3'
            try { cmd /c start '""' /belownormal /b /wait cargo build -p bakin; if ($LASTEXITCODE) { throw 'cargo build -p bakin failed' } } finally { Pop-Location }
        }
    }
    $Setup = Join-Path $root 'Bakin_test_x64-setup.exe'
    # a stand-in for build-catalog.ps1's folder (QA C539): the installer lays it in engine\bakin-catalog\
    $catalog = Join-Path $root 'catalog-src\bakin-catalog'
    New-Item -ItemType Directory -Force "$catalog\_internal" | Out-Null
    'MZ catalogue' | Set-Content "$catalog\bakin-catalog.exe"
    'pyd' | Set-Content "$catalog\_internal\x.pyd"
    & (Join-Path $PSScriptRoot 'build-installer.ps1') -Exe $Exe -Out $Setup -Version '1.0.0' -CatalogDir $catalog
    if ($LASTEXITCODE) { throw 'build-installer.ps1 failed' }
}
$Setup = [IO.Path]::GetFullPath($Setup)
$env:BAKIN_FAKE_BIN = Join-Path $root 'bin'
$env:BAKIN_MUTE = '1'

function Setup-Run([string[]]$Arguments) {
    $p = Start-Process -FilePath $Setup -ArgumentList $Arguments -Wait -PassThru -WindowStyle Hidden
    return $p.ExitCode
}
# The uninstaller copies itself to %TEMP% and runs from there: wait until it's done.
# (Its exit code is the copy's to know; the checks look at what it did.)
function Uninstall-Run([string]$Dir, [string[]]$Arguments) {
    $p = Start-Process -FilePath (Join-Path $Dir 'uninstall.exe') -ArgumentList $Arguments -Wait -PassThru -WindowStyle Hidden
    for ($i = 0; $i -lt 600; $i++) {
        $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -like 'Un_*' })
        if (-not $running.Count -and ($i -gt 20 -or -not (Test-Path (Join-Path $Dir 'uninstall.exe')))) { break }
        Start-Sleep -Milliseconds 100
    }
    return $p.ExitCode
}
function Reg([string]$Sub, [string]$Name = '(default)') { (Get-ItemProperty "$reg\$Sub" -ErrorAction SilentlyContinue).$Name }
function Tree-Hash([string]$Dir) {
    if (-not (Test-Path $Dir)) { return 'none' }
    (Get-ChildItem $Dir -Recurse -File -Force | Sort-Object FullName | ForEach-Object { "$($_.FullName.Substring($Dir.Length))=$((Get-FileHash $_.FullName).Hash)" }) -join ';'
}
function Lnk([string]$Path, [string]$Target) {
    New-Item -ItemType Directory -Force (Split-Path $Path) | Out-Null
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($Path); $s.TargetPath = $Target; $s.Save()
}
function Lnk-Target([string]$Path) { if (Test-Path $Path) { (New-Object -ComObject WScript.Shell).CreateShortcut($Path).TargetPath } }
function Lnk-Aumid([string]$Path) {
    if (-not (Test-Path $Path)) { return $null }
    $f = (New-Object -ComObject Shell.Application).NameSpace((Split-Path $Path)).ParseName((Split-Path $Path -Leaf))
    $f.ExtendedProperty('System.AppUserModel.ID')
}
# C892/C893: the sizes of an exe's first icon group (RT_GROUP_ICON), read from its resources
# without running it; the set tools/geniconset builds from the user's art
$iconSizes = '16,20,24,32,40,48,64,128,256'
Add-Type -Namespace BakinTest -Name Res -MemberDefinition @'
[DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] public static extern IntPtr LoadLibraryExW(string f, IntPtr h, uint flags);
[DllImport("kernel32")] public static extern bool FreeLibrary(IntPtr h);
public delegate bool EnumNames(IntPtr m, IntPtr type, IntPtr name, IntPtr p);
[DllImport("kernel32")] public static extern bool EnumResourceNamesW(IntPtr m, IntPtr type, EnumNames cb, IntPtr p);
[DllImport("kernel32")] public static extern IntPtr FindResourceW(IntPtr m, IntPtr name, IntPtr type);
[DllImport("kernel32")] public static extern IntPtr LoadResource(IntPtr m, IntPtr r);
[DllImport("kernel32")] public static extern IntPtr LockResource(IntPtr r);
[DllImport("kernel32")] public static extern uint SizeofResource(IntPtr m, IntPtr r);
public static string IconSizes(string file) {
    IntPtr m = LoadLibraryExW(file, IntPtr.Zero, 0x22);  // as an image resource, data file
    if (m == IntPtr.Zero) return "";
    try {
        IntPtr first = IntPtr.Zero; bool isId = false; ushort id = 0; string name = null;
        EnumResourceNamesW(m, (IntPtr)14, (h, t, n, p) => { if (((long)n >> 16) == 0) { isId = true; id = (ushort)(long)n; } else { name = Marshal.PtrToStringUni(n); } return false; }, IntPtr.Zero);
        IntPtr res = isId ? FindResourceW(m, (IntPtr)id, (IntPtr)14) : (name == null ? IntPtr.Zero : FindResourceW(m, Marshal.StringToHGlobalUni(name), (IntPtr)14));
        if (res == IntPtr.Zero) return "";
        IntPtr data = LockResource(LoadResource(m, res));
        int count = Marshal.ReadInt16(data, 4);
        var sizes = new System.Collections.Generic.List<int>();
        for (int i = 0; i < count; i++) { int w = Marshal.ReadByte(data, 6 + 14 * i); sizes.Add(w == 0 ? 256 : w); }
        sizes.Sort();
        return string.Join(",", sizes);
    } finally { FreeLibrary(m); }
}
'@
Check 'C893 el instalador con el ícono de Bakin' {
    $s = [BakinTest.Res]::IconSizes($Setup)
    if ($s -ne $iconSizes) { "tamaños $s" }
}
$nmKeys = 'Google\Chrome', 'BraveSoftware\Brave-Browser', 'Microsoft\Edge', 'Chromium', 'Mozilla' | ForEach-Object { "$_\NativeMessagingHosts\dev.bakin.cookies" }
$sysKeys = @('Classes\bakin', 'Classes\AppUserModelId\dev.bakin.desktop', 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin', 'BladeHoly\Bakin') + $nmKeys
function Installed-Problems([string]$Dir) {
    foreach ($f in 'bakin.exe', 'uninstall.exe', 'bakin.png', 'LICENSE.txt', 'THIRD-PARTY-NOTICES.md', 'extension\manifest.json', 'native-host\chromium.json', 'native-host\firefox.json') {
        if (-not (Test-Path (Join-Path $Dir $f))) { "falta $f" }
    }
    foreach ($f in 'bakin-desktop.exe', '.install-new', '.install-old') { if (Test-Path (Join-Path $Dir $f)) { "sobra $f" } }
    # C539: the catalogue engine where bakin.exe looks for it, and nothing of the 0.x engine
    if ($catalog) {
        foreach ($f in 'engine\bakin-catalog\bakin-catalog.exe', 'engine\bakin-catalog\_internal\x.pyd') { if (-not (Test-Path (Join-Path $Dir $f))) { "falta $f" } }
        if (Test-Path (Join-Path $Dir 'engine\bakin-engine.exe')) { 'quedó el motor de la 0.x (bakin-engine.exe)' }
    }
    $m = Get-Content (Join-Path $Dir 'native-host\chromium.json') -Raw -ErrorAction SilentlyContinue | ConvertFrom-Json
    if ($m.path -ne '..\bakin.exe' -or $m.allowed_origins[0] -notlike 'chrome-extension://*') { "manifiesto: $($m | ConvertTo-Json -Compress)" }
    if ((Reg 'Classes\bakin\shell\open\command') -ne "`"$Dir\bakin.exe`" `"%1`"") { "bakin:// → $(Reg 'Classes\bakin\shell\open\command')" }
    if ((Reg 'Classes\bakin' 'URL Protocol') -ne '') { 'bakin:// sin «URL Protocol»' }
    if ((Reg 'Classes\AppUserModelId\dev.bakin.desktop' 'IconUri') -ne "$Dir\bakin.png") { 'AUMID sin ícono' }
    # C892/C893: the user's icon in the exe (windows, taskbar, shortcuts, Aplicaciones), the
    # uninstaller and bakin.png (the notifications' icon)
    foreach ($f in 'bakin.exe', 'uninstall.exe') {
        $s = [BakinTest.Res]::IconSizes((Join-Path $Dir $f))
        if ($s -ne $iconSizes) { "$f sin el ícono de Bakin ($s)" }
    }
    if (Test-Path (Join-Path $Dir 'bakin.png')) {
        if ((Get-FileHash (Join-Path $Dir 'bakin.png')).Hash -ne (Get-FileHash (Join-Path $repo 'assets\brand\icons\128x128.png')).Hash) { 'bakin.png no es el ícono de 128 px' }
    }
    foreach ($k in $nmKeys) { if ((Reg $k) -notlike "$Dir\native-host\*.json") { "$k → $(Reg $k)" } }
    if ((Reg 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin' 'DisplayVersion') -ne '1.0.0') { 'Aplicaciones: versión' }
    if ((Reg 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin' 'MainBinaryName') -ne 'bakin.exe') { 'Aplicaciones: MainBinaryName' }
    if ((Reg 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin' 'UninstallString') -ne "`"$Dir\uninstall.exe`"") { 'Aplicaciones: UninstallString' }
    if ((Reg 'BladeHoly\Bakin') -ne $Dir) { "carpeta registrada: $(Reg 'BladeHoly\Bakin')" }
    $lnk = Join-Path $root 'StartMenu\Bakin.lnk'
    if ((Lnk-Target $lnk) -ne "$Dir\bakin.exe") { "menú Inicio → $(Lnk-Target $lnk)" }
    if ((Lnk-Aumid $lnk) -ne 'dev.bakin.desktop') { "menú Inicio sin AUMID ($(Lnk-Aumid $lnk))" }
    if (Test-Path $lnk) {
        $icon = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk).IconLocation
        if ($icon -ne "$Dir\bakin.exe,0") { "menú Inicio: ícono $icon" }
    }
}
function Removed-Problems([string]$Dir) {
    if (Test-Path $Dir) { "quedó la carpeta: $((Get-ChildItem $Dir -Force -Recurse | ForEach-Object Name) -join ',')" }
    foreach ($k in $sysKeys) { if (Test-Path "$reg\$k") { "quedó $k" } }
    if ($null -ne (Reg 'Microsoft\Windows\CurrentVersion\Run' 'Bakin')) { 'quedó Run\Bakin' }
    foreach ($l in 'StartMenu\Bakin.lnk', 'Desktop\Bakin.lnk', 'Pinned\Bakin.lnk') { if (Test-Path (Join-Path $root $l)) { "quedó $l" } }
}

# A fake 0.24 (Tauri) install with its keys, and the user's data
$old = Join-Path $root 'Programs\Bakin'
$home_ = Join-Path $root 'home'
$localData = Join-Path $root 'LocalAppData'
function Make-Old024 {
    New-Item -ItemType Directory -Force "$old\engine\_internal", "$old\extension", "$old\licenses" | Out-Null
    'old tauri shell' | Set-Content "$old\bakin-desktop.exe"
    'old engine' | Set-Content "$old\engine\bakin-engine.exe"
    'old pyd' | Set-Content "$old\engine\_internal\x.pyd"
    '{"old": true}' | Set-Content "$old\extension\manifest.json"
    'gpl' | Set-Content "$old\licenses\GPL-2.0.txt"
    'old uninstaller' | Set-Content "$old\uninstall.exe"
    'mit' | Set-Content "$old\LICENSE.txt"
    $u = "$reg\Microsoft\Windows\CurrentVersion\Uninstall\Bakin"
    New-Item -Force $u | Out-Null
    @{ MainBinaryName = 'bakin-desktop.exe'; DisplayName = 'Bakin'; DisplayVersion = '0.24.1'; Publisher = 'BladeHoly'; InstallLocation = "`"$old`""; UninstallString = "`"$old\uninstall.exe`"" }.GetEnumerator() | ForEach-Object { New-ItemProperty $u -Name $_.Key -Value $_.Value -Force | Out-Null }
    New-Item -Force "$reg\BladeHoly\Bakin" | Out-Null
    Set-ItemProperty "$reg\BladeHoly\Bakin" -Name '(default)' -Value $old
    New-Item -Force "$reg\Classes\bakin\shell\open\command" | Out-Null
    Set-ItemProperty "$reg\Classes\bakin\shell\open\command" -Name '(default)' -Value "`"$old\bakin-desktop.exe`" `"%1`""
    New-Item -Force "$reg\Microsoft\Windows\CurrentVersion\Run" | Out-Null
    New-ItemProperty "$reg\Microsoft\Windows\CurrentVersion\Run" -Name 'Bakin' -Value "`"$old\bakin-desktop.exe`" --background" -Force | Out-Null
    foreach ($k in $nmKeys) { New-Item -Force "$reg\$k" | Out-Null; Set-ItemProperty "$reg\$k" -Name '(default)' -Value "$localData\BakinData\native-host\chromium.json" }
    Lnk (Join-Path $root 'StartMenu\Bakin.lnk') "$old\bakin-desktop.exe"
    Lnk (Join-Path $root 'Desktop\Bakin.lnk') "$old\bakin-desktop.exe"
    Lnk (Join-Path $root 'Pinned\Bakin.lnk') "$old\bakin-desktop.exe"
    New-Item -ItemType Directory -Force "$localData\dev.bakin.desktop\EBWebView\Default" | Out-Null
    'webview cache' | Set-Content "$localData\dev.bakin.desktop\EBWebView\Default\Cache"
    # the data (never touched while installing): settings, vault, hotkeys, a legacy manifest
    New-Item -ItemType Directory -Force "$home_\vault", "$home_\logs", "$localData\BakinData\native-host" | Out-Null
    '{"lang": "es"}' | Set-Content "$home_\ui-settings.json"
    '{"play_pause": "Ctrl+Alt+P"}' | Set-Content "$home_\hotkeys.json"
    'dpapi blob' | Set-Content "$home_\vault\cookies.bin"
    'log' | Set-Content "$home_\logs\bakin.log"
    '{"path": "old"}' | Set-Content "$localData\BakinData\native-host\chromium.json"
}

try {
    # ------------------------------------------------------------ C495: the test switch can't escape
    Check 'C495 instalador: /TESTROOT fuera de %TEMP% o una carpeta fuera de él no instalan nada' {
        $outside = Join-Path ([IO.Path]::GetPathRoot($env:TEMP)) "bakin-not-temp-$leaf"
        $code = Setup-Run @('/S', "/TESTROOT=$outside", "/D=$outside\Bakin")
        if ($code -ne 5) { "fuera de TEMP: código $code" }
        if (Test-Path $outside) { 'escribió fuera de TEMP'; Remove-Item -Recurse -Force $outside }
        $code = Setup-Run @('/S', "/TESTROOT=$root", "/D=$env:TEMP\bakin-escape-$leaf")
        if ($code -ne 5) { "carpeta fuera de la raíz: código $code" }
        if (Test-Path "$env:TEMP\bakin-escape-$leaf") { 'instaló fuera de la raíz'; Remove-Item -Recurse -Force "$env:TEMP\bakin-escape-$leaf" }
    }

    # ------------------------------------------------------------ C594: a folder of the user's
    Check 'C594 instalador: instalar en una carpeta con cosas del usuario (una «extension», un LICENSE.txt) nunca las mueve ni las borra' {
        $docs = Join-Path $root 'Docs'
        New-Item -ItemType Directory -Force (Join-Path $docs 'extension') | Out-Null
        Set-Content (Join-Path $docs 'extension\keep.txt') 'mío'
        Set-Content (Join-Path $docs 'LICENSE.txt') 'mi licencia'
        $code = Setup-Run @('/S', "/TESTROOT=$root", "/D=$docs")
        if (-not (Test-Path (Join-Path $docs 'extension\keep.txt'))) { 'borró extension\keep.txt' }
        elseif ((Get-Content (Join-Path $docs 'extension\keep.txt')) -ne 'mío') { 'cambió extension\keep.txt' }
        if ((Get-Content (Join-Path $docs 'LICENSE.txt') -ErrorAction SilentlyContinue) -ne 'mi licencia') { 'pisó o borró LICENSE.txt' }
        if (Test-Path (Join-Path $docs '.install-old')) { 'dejó .install-old' }
        if ($code -eq 0 -and (Test-Path (Join-Path $docs 'uninstall.exe'))) {
            Uninstall-Run $docs @('/S') | Out-Null
            if (-not (Test-Path (Join-Path $docs 'extension\keep.txt'))) { 'el desinstalador borró extension\keep.txt' }
        }
    }

    # ------------------------------------------------------------ C485: a first install
    $fresh = Join-Path $root 'Fresh\Bakin'
    Check 'C485 instalador: instalación nueva, por usuario: exe, menú Inicio con AUMID, Aplicaciones, bakin://, extensión, sin WebView2' {
        $code = Setup-Run @('/S', "/TESTROOT=$root", "/D=$fresh")
        if ($code -ne 0) { "código $code" }
        Installed-Problems $fresh
        if ($null -ne (Reg 'Microsoft\Windows\CurrentVersion\Run' 'Bakin')) { 'prendió «Iniciar con Windows» solo' }
        if (Test-Path (Join-Path $root 'Desktop\Bakin.lnk')) { 'un acceso directo en el escritorio sin pedirlo' }
        if (Select-String -Path (Join-Path $repo 'packaging\installer\bakin.nsi') -Pattern 'WebView2|EdgeUpdate|MicrosoftEdgeWebview2Setup' -SimpleMatch:$false | Where-Object { $_.Line -notmatch '^\s*;' -and $_.Line -notmatch 'WebView2 profile' }) { 'el instalador menciona el instalador de WebView2' }
    }
    Check 'C493 desinstalador: en silencio guarda los datos; quita archivos, claves y accesos de esta instalación' {
        New-Item -ItemType Directory -Force $home_ | Out-Null
        '{"lang": "es"}' | Set-Content "$home_\ui-settings.json"
        $before = Tree-Hash $home_
        $code = Uninstall-Run $fresh @('/S')
        if ($code -ne 0) { "código $code" }
        Removed-Problems $fresh
        if ((Tree-Hash $home_) -ne $before) { 'tocó los datos' }
        Remove-Item -Recurse -Force $home_
    }

    # ------------------------------------------------------------ C486: upgrading 0.24 in place
    Make-Old024
    $dataBefore = (Tree-Hash $home_) + (Tree-Hash "$localData\BakinData")
    Check 'C486 instalador: actualiza un 0.24 en su lugar; los datos quedan, lo viejo se va y todo apunta a bakin.exe' {
        $code = Setup-Run @('/S', "/TESTROOT=$root")
        if ($code -ne 0) { "código $code" }
        Installed-Problems $old
        if (Test-Path "$old\engine\_internal\x.pyd") { 'quedó el motor viejo' }
        if ((Get-Content "$old\extension\manifest.json" -Raw) -match '"old"') { 'la extensión vieja quedó' }
        if ((Get-Content "$old\uninstall.exe" -Raw -ErrorAction SilentlyContinue) -match 'old uninstaller') { 'el desinstalador viejo quedó' }
        if ((Tree-Hash $home_) + (Tree-Hash "$localData\BakinData") -ne $dataBefore) { 'cambió los datos del usuario' }
        if (Test-Path "$localData\dev.bakin.desktop") { 'quedó el perfil de WebView2 de la app vieja' }
        foreach ($l in 'Desktop\Bakin.lnk', 'Pinned\Bakin.lnk') {
            if ((Lnk-Target (Join-Path $root $l)) -ne "$old\bakin.exe") { "$l → $(Lnk-Target (Join-Path $root $l))" }
        }
        if ((Reg 'Microsoft\Windows\CurrentVersion\Run' 'Bakin') -ne "`"$old\bakin.exe`" --background") { "Iniciar con Windows → $(Reg 'Microsoft\Windows\CurrentVersion\Run' 'Bakin')" }
    }

    Check 'C539 instalador: trae el motor del catálogo en engine\bakin-catalog\ (donde lo busca bakin.exe) y no deja el motor de la 0.24' {
        if (-not $catalog) { return 'sin -CatalogDir (corrida con -Setup)' }
        foreach ($f in 'engine\bakin-catalog\bakin-catalog.exe', 'engine\bakin-catalog\_internal\x.pyd') { if (-not (Test-Path (Join-Path $old $f))) { "falta $f" } }
        foreach ($f in 'engine\bakin-engine.exe', 'engine\_internal') { if (Test-Path (Join-Path $old $f)) { "quedó $f de la 0.24" } }
        if ((Get-Content (Join-Path $old 'engine\bakin-catalog\bakin-catalog.exe') -Raw) -notmatch 'MZ catalogue') { 'el catálogo no es el del instalador' }
    }

    # ------------------------------------------------------------ C487: a failed install changes nothing
    Check 'C487 instalador: si falla a mitad (un archivo en uso, sin lugar para copiar) Bakin queda como estaba' {
        Set-ItemProperty "$reg\Microsoft\Windows\CurrentVersion\Uninstall\Bakin" -Name DisplayVersion -Value '0.0.1-marca'
        $exeHash = (Get-FileHash "$old\bakin.exe").Hash
        $lock = [IO.File]::Open("$old\bakin.png", 'Open', 'Read', 'None')
        try { $code = Setup-Run @('/S', "/TESTROOT=$root") } finally { $lock.Dispose() }
        if ($code -eq 0) { 'con un archivo en uso dijo que salió bien' }
        if ((Get-FileHash "$old\bakin.exe").Hash -ne $exeHash) { 'cambió bakin.exe igual' }
        if ((Reg 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin' 'DisplayVersion') -ne '0.0.1-marca') { 'escribió el registro igual' }
        foreach ($f in '.install-new', '.install-old') { if (Test-Path "$old\$f") { "quedó $f" } }
        if (-not (Test-Path "$old\bakin.png")) { 'perdió un archivo al volver atrás' }
        # no room to unpack: the staging folder can't be made
        'x' | Set-Content "$old\.install-new"
        $code = Setup-Run @('/S', "/TESTROOT=$root")
        Remove-Item -Force "$old\.install-new"
        if ($code -eq 0) { 'sin poder desempacar dijo que salió bien' }
        if ((Get-FileHash "$old\bakin.exe").Hash -ne $exeHash) { 'sin poder desempacar tocó bakin.exe' }
    }

    # ------------------------------------------------------------ C489: a cut install is finished
    Check 'C489 instalador: una instalación cortada (luz, cuelgue) se termina o se deshace al volver a correrlo' {
        New-Item -ItemType Directory -Force "$old\.install-old", "$old\.install-new" | Out-Null
        Move-Item "$old\bakin.exe" "$old\.install-old\bakin.exe"
        'half' | Set-Content "$old\.install-new\bakin.exe"
        $code = Setup-Run @('/S', "/TESTROOT=$root")
        if ($code -ne 0) { "código $code" }
        Installed-Problems $old
    }

    # ------------------------------------------------------------ C490: reinstalling the same version
    Check 'C490 instalador: reinstalar la misma versión repara sin duplicar ni tocar datos' {
        Remove-Item -Force "$old\bakin.png"
        $code = Setup-Run @('/S', "/TESTROOT=$root")
        if ($code -ne 0) { "código $code" }
        Installed-Problems $old
        if ((Tree-Hash $home_) + (Tree-Hash "$localData\BakinData") -ne $dataBefore) { 'cambió los datos del usuario' }
        $lnks = Get-ChildItem (Join-Path $root 'StartMenu') -Filter '*.lnk'
        if ($lnks.Count -ne 1) { "accesos en el menú Inicio: $($lnks.Name -join ',')" }
    }

    # ------------------------------------------------------------ C491: an install moved by hand
    $moved = Join-Path $root 'Moved\Bakin'
    $default = Join-Path $localData 'Programs\Bakin'
    Check 'C491 instalador: Bakin movido a mano: se instala en la carpeta de siempre y la copia movida queda; cada desinstalador quita solo lo suyo' {
        New-Item -ItemType Directory -Force (Split-Path $moved) | Out-Null
        Move-Item $old $moved
        $code = Setup-Run @('/S', "/TESTROOT=$root")
        if ($code -ne 0) { "código $code" }
        Installed-Problems $default
        if (-not (Test-Path "$moved\bakin.exe")) { 'tocó la copia movida' }
        # the moved copy's uninstaller: its files go, the registered install's keys stay
        $code = Uninstall-Run $moved @('/S')
        if ($code -ne 0) { "desinstalar la copia movida: código $code" }
        if (Test-Path "$moved\bakin.exe") { 'la copia movida no se desinstaló' }
        Installed-Problems $default | ForEach-Object { "después de desinstalar la copia movida: $_" }
    }

    # ------------------------------------------------------------ C492: uninstalling and deleting the data
    Check 'C492 desinstalador: con /DELETEDATA los datos van a la Papelera (la bóveda se borra) y una carpeta de descargas adentro queda' {
        New-Item -ItemType Directory -Force "$home_\Descargas\Música" | Out-Null
        'music' | Set-Content "$home_\Descargas\Música\tema.mp3"
        @{ out_dir = "$home_\Descargas"; lang = 'es' } | ConvertTo-Json | Set-Content "$home_\ui-settings.json"
        $code = Uninstall-Run $default @('/S', '/DELETEDATA')
        if ($code -ne 0) { "código $code" }
        Removed-Problems $default
        if (-not (Test-Path "$home_\Descargas\Música\tema.mp3")) { 'borró la música del usuario' }
        foreach ($f in 'vault', 'hotkeys.json', 'logs') { if (Test-Path "$home_\$f") { "quedó $f" } }
        if (-not (Get-ChildItem $env:BAKIN_FAKE_BIN -Recurse -Filter '$R*.json' -ErrorAction SilentlyContinue)) { 'los ajustes no fueron a la Papelera' }
        if (Get-ChildItem $env:BAKIN_FAKE_BIN -Recurse -Filter 'cookies.bin' -ErrorAction SilentlyContinue) { 'la bóveda fue a la Papelera en vez de borrarse' }
        if (-not (Test-Path "$localData\BakinData\native-host\chromium.json")) { 'tocó una carpeta de datos que no es la de esta copia' }
    }

    # ------------------------------------------------------------ C534–C536: the 0.24's own updater
    # A 0.24 user presses «Actualizar ahora»: tauri-plugin-updater 2.14 reads latest.json's
    # windows-x86_64 (the 1.0 installer since β B3), checks its signature, starts it with
    # /P /UPDATE /R /ARGS <its args> and quits. tools/updatetest tauri024 is that client, against a
    # loopback server and a key made for the run; the installer gets the test's /TESTROOT too.
    $tauriArgs = @('/P', '/UPDATE', '/R', '/ARGS', '--background', "/TESTROOT=$root")
    $wouldRun = Join-Path $root 'would-run.txt'
    Make-Old024
    'old icon' | Set-Content "$old\bakin.png"
    $dataBefore = (Tree-Hash $home_) + (Tree-Hash "$localData\BakinData")
    Check 'C536 instalador: si la actualización desde la 0.24 falla a mitad, la 0.24 queda como estaba y vuelve a abrir (con sus argumentos)' {
        Remove-Item $wouldRun -ErrorAction SilentlyContinue
        $exeHash = (Get-FileHash "$old\bakin-desktop.exe").Hash
        $lock = [IO.File]::Open("$old\bakin.png", 'Open', 'Read', 'None')
        try { $code = Setup-Run $tauriArgs } finally { $lock.Dispose() }
        if ($code -eq 0) { 'con un archivo en uso dijo que salió bien' }
        if ((Get-FileHash "$old\bakin-desktop.exe" -ErrorAction SilentlyContinue).Hash -ne $exeHash) { 'la 0.24 no quedó como estaba' }
        if (Test-Path "$old\bakin.exe") { 'quedó medio bakin.exe nuevo' }
        if ((Reg 'Microsoft\Windows\CurrentVersion\Uninstall\Bakin' 'MainBinaryName') -ne 'bakin-desktop.exe') { 'cambió el registro igual' }
        $again = Get-Content $wouldRun -Raw -ErrorAction SilentlyContinue
        if ($again -ne "`"$old\bakin-desktop.exe`" --background") { "no volvió a abrir la 0.24: $again" }
        if ((Tree-Hash $home_) + (Tree-Hash "$localData\BakinData") -ne $dataBefore) { 'cambió los datos del usuario' }
    }
    Check 'C534 instalador: la 0.24 se actualiza a la 1.0 con su propio updater (feed, firma, /P /UPDATE /R /ARGS) y la 1.0 abre con sus argumentos' {
        Remove-Item $wouldRun -ErrorAction SilentlyContinue
        $env:GOFLAGS = '-mod=mod'
        try {
            $out = go -C (Join-Path $repo 'tools\updatetest') run . tauri024 -setup $Setup -work (Join-Path $root 'tauri024') -run -args '--background' -extra "/TESTROOT=$root" 2>&1
        } finally { Remove-Item Env:GOFLAGS -ErrorAction SilentlyContinue }
        $out | ForEach-Object { Write-Host "     $_" }
        if ($LASTEXITCODE) { "el cliente del 0.24: código $LASTEXITCODE" }
        if ((Get-Content (Join-Path $root 'tauri024\installer-exit.txt') -ErrorAction SilentlyContinue) -ne '0') { 'el instalador no terminó bien' }
        Installed-Problems $old
        $started = Get-Content $wouldRun -Raw -ErrorAction SilentlyContinue
        if ($started -ne "`"$old\bakin.exe`" --background") { "después de actualizar abriría: $started" }
        if ((Tree-Hash $home_) + (Tree-Hash "$localData\BakinData") -ne $dataBefore) { 'cambió los datos del usuario' }
        foreach ($l in 'StartMenu\Bakin.lnk', 'Desktop\Bakin.lnk', 'Pinned\Bakin.lnk') {
            if ((Lnk-Target (Join-Path $root $l)) -ne "$old\bakin.exe") { "$l (anclado) → $(Lnk-Target (Join-Path $root $l))" }
        }
    }
} finally {
    Check 'C494 instalador: la prueba no tocó el Bakin instalado, las claves reales (Classes\bakin, Run, extensión, AUMID, Aplicaciones) ni Descargas, Música, Imágenes o Videos' {
        if ((Real-State) -ne $realBefore) { 'el estado real cambió' }
    }
    if (-not $Keep) {
        Remove-Item -Recurse -Force $regRoot -ErrorAction SilentlyContinue
        if (-not (Get-ChildItem 'HKCU:\Software\BakinTest' -ErrorAction SilentlyContinue)) { Remove-Item 'HKCU:\Software\BakinTest' -ErrorAction SilentlyContinue }
        Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
    } else { Write-Host "kept: $root and $regRoot" }
    Remove-Item Env:BAKIN_FAKE_BIN, Env:BAKIN_MUTE -ErrorAction SilentlyContinue
}
if ($failures.Count) { Write-Host "`ninstall test: $($failures.Count) falla(s)"; exit 1 }
Write-Host "`ninstall test: todo bien"
