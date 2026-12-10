# Freeze bakin-catalog (bakin.catalog_engine: YouTube Music's catalogue, Spotify's names) into
# desktop/engine-dist/bakin-catalog/ for the native app (PLAN-1.0 B4, RYP §9). The
# native binary looks for it next to bakin.exe as engine\bakin-catalog\bakin-catalog.exe.
# Run from the project root:
#   .\packaging\build-catalog.ps1
# Only requests + ytmusicapi (+ certifi, idna, urllib3, charset-normalizer): no Pillow, mutagen
# or cryptography, so this binary is MIT like the rest of the native app (the Tauri app's
# bakin-engine.exe, built by build-engine.ps1, keeps mutagen and its GPL until β B3).
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$py = Join-Path $root ".venv\Scripts\python.exe"

# exactly the pinned, hash-checked dependencies (PLAN-1.0 A10, SEC §6)
$pins = Join-Path $root 'packaging\requirements-catalog.txt'
& $py -m pip install --disable-pip-version-check -q --require-hashes --no-deps -r $pins
if ($LASTEXITCODE -ne 0) { throw "pip could not install packaging\requirements-catalog.txt with its hashes" }
& $py -I (Join-Path $root 'packaging\check_pins.py') $pins
if ($LASTEXITCODE -ne 0) { throw 'The .venv does not match packaging\requirements-catalog.txt' }

# only with the bootloader compiled here (build-bootloader.ps1), like the engine
$boot = & $py -c "import PyInstaller, os; print(os.path.join(os.path.dirname(PyInstaller.__file__), 'bootloader', 'Windows-64bit-intel'))"
$markerPath = Join-Path $boot 'bakin-bootloader.json'
if (-not (Test-Path $markerPath)) { throw 'Stock PyInstaller bootloader: run .\packaging\build-bootloader.ps1 first' }
$marker = Get-Content $markerPath -Raw | ConvertFrom-Json
if ((Get-FileHash (Join-Path $boot 'run.exe') -Algorithm SHA256).Hash.ToLower() -ne $marker.files.'run.exe') {
    throw 'PyInstaller bootloader changed (upgrade?): run .\packaging\build-bootloader.ps1 again'
}

$version = if ($env:BAKIN_VERSION) { $env:BAKIN_VERSION } else { & $py -I -c "import sys; sys.path.insert(0, r'$root'); import bakin; print(bakin.__version__)" }
$v = (($version -replace '-.*$', '').Split('.') + @('0')) -join ', '
$versionFile = Join-Path $root 'build\catalog-version.txt'
New-Item -ItemType Directory -Force (Split-Path $versionFile) | Out-Null
@"
VSVersionInfo(
  ffi=FixedFileInfo(filevers=($v), prodvers=($v), mask=0x3f, flags=0x0, OS=0x40004, fileType=0x1, subtype=0x0, date=(0, 0)),
  kids=[
    StringFileInfo([StringTable('040904B0', [
      StringStruct('CompanyName', 'BladeHoly'),
      StringStruct('FileDescription', 'Bakin (catálogo)'),
      StringStruct('FileVersion', '$version'),
      StringStruct('InternalName', 'bakin-catalog'),
      StringStruct('OriginalFilename', 'bakin-catalog.exe'),
      StringStruct('ProductName', 'Bakin'),
      StringStruct('ProductVersion', '$version')])]),
    VarFileInfo([VarStruct('Translation', [0x0409, 1200])])
  ]
)
"@ | Set-Content -Encoding utf8 $versionFile

& $py -m PyInstaller `
    --noconfirm --clean `
    --name bakin-catalog `
    --icon (Join-Path $root 'assets\brand\icons\bakin.ico') `
    --version-file $versionFile `
    --onedir `
    --console `
    --collect-data certifi `
    --collect-data ytmusicapi `
    --exclude-module PIL --exclude-module mutagen `
    --exclude-module cryptography --exclude-module OpenSSL --exclude-module urllib3.contrib.pyopenssl `
    --exclude-module tkinter --exclude-module sv_ttk --exclude-module pytest `
    --exclude-module webview --exclude-module pythonnet --exclude-module clr_loader --exclude-module playwright `
    --distpath desktop\engine-dist `
    --workpath build\pyinstaller `
    --specpath build\pyinstaller `
    packaging\catalog_entry.py
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed ($LASTEXITCODE)" }

# nothing GPL may have slipped in (mutagen was the reason the old engine was GPL-2.0+)
$dist = Join-Path $root 'desktop\engine-dist\bakin-catalog'
$bad = Get-ChildItem -Recurse $dist | Where-Object { $_.Name -match '^(mutagen|PIL|cryptography)' }
if ($bad) { throw "bakin-catalog carries $($bad[0].Name): it must stay MIT" }
$mb = [math]::Round(((Get-ChildItem -Recurse $dist | Measure-Object Length -Sum).Sum / 1MB), 1)
# --console is deliberate: the window starts it with CREATE_NO_WINDOW and stdin/stdout stay pipes
Write-Host "catalog: $dist\bakin-catalog.exe ($mb MB on disk)"
