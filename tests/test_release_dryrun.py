"""release.ps1 -DryRun (PLAN-1.0 β B2, QA C440): the native package and the feed's
`windows-x86_64-zip` key, signed with a key made for the run and checked with the native updater's
own code; and the native installer (QA C498), signed the same way. Never the real key, never the
Tauri build, never an upload."""

import json
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest
from conftest import REAL_LOCALAPPDATA  # the user's tools, read only (C910)

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
PROBE = DESKTOP / "target" / "debug" / ("bakin-core-probe" + (".exe" if os.name == "nt" else ""))
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


@pytest.mark.skipif(sys.platform != "win32", reason="release.ps1 is Windows'")
def test_the_dry_run_packages_signs_and_the_updater_accepts_it(tmp_path):
    for tool in ("pwsh", "go", "cargo"):
        if shutil.which(tool) is None:
            pytest.skip(f"{tool} isn't installed")
    exe = tmp_path / "bakin.exe"
    exe.write_bytes(b"MZ not really an exe, but bakin.exe all the same")
    out = tmp_path / "out"
    # a stand-in for build-catalog.ps1's folder (QA C539): it rides in engine\bakin-catalog\
    catalog = tmp_path / "bakin-catalog"
    (catalog / "_internal").mkdir(parents=True)
    (catalog / "bakin-catalog.exe").write_bytes(b"MZ catalogue")
    (catalog / "_internal" / "x.pyd").write_bytes(b"pyd")
    # the build tools (NSIS, the Tauri signer) live in the real LOCALAPPDATA; Bakin's data never
    # does here (BAKIN_HOME stays the test's, C910)
    env = {**os.environ, "LOCALAPPDATA": REAL_LOCALAPPDATA}
    r = subprocess.run(["pwsh", "-NoProfile", "-File", str(ROOT / "packaging" / "release.ps1"), "-DryRun",
                        "-Out", str(out), "-NativeExe", str(exe), "-CatalogDir", str(catalog)],
                       capture_output=True, text=True, encoding="utf-8", errors="replace", creationflags=NO_WINDOW, timeout=900,
                       env=env)
    assert r.returncode == 0, r.stdout[-2000:] + r.stderr[-2000:]
    feed = json.loads((out / "latest.json").read_text(encoding="utf-8"))
    entry = feed["platforms"]["windows-x86_64-zip"]
    pkg = out / entry["url"].rsplit("/", 1)[1]
    assert pkg.is_file() and entry["signature"]
    with zipfile.ZipFile(pkg) as z:
        names = sorted(n.replace("\\", "/") for n in z.namelist() if not n.endswith("/"))
        assert names == ["bakin.exe", "engine/bakin-catalog/_internal/x.pyd", "engine/bakin-catalog/bakin-catalog.exe"], names
    assert '"swappable":true' in r.stdout
    # the native installer next to it, when NSIS is on this PC (C498), and since β B3 it is the feed's
    # windows-x86_64: what a 0.24 updates with, checked by its updater's steps (C537)
    if shutil.which("makensis") or (Path(REAL_LOCALAPPDATA) / "tauri" / "NSIS" / "makensis.exe").is_file():
        setups = list(out.glob("Bakin_*_x64-setup.exe"))
        assert len(setups) == 1, r.stdout[-2000:]
        assert Path(f"{setups[0]}.sig").is_file() and Path(f"{setups[0]}.sha256").is_file()
        assert feed["platforms"]["windows-x86_64"]["url"].endswith("/" + setups[0].name)
        assert "ok   C534" in r.stdout, r.stdout[-2000:]
    else:
        assert "windows-x86_64" not in feed["platforms"]
    # a package changed after signing is refused by the same check
    data = bytearray(pkg.read_bytes())
    data[len(data) // 2] ^= 1
    bad = out / "tampered.zip"
    bad.write_bytes(bytes(data))
    env = {**os.environ, "BAKIN_UPDATE_PUBKEY": (out / "run-key.pub").read_text(encoding="utf-8").strip()}
    v = subprocess.run([str(PROBE), "update-verify", str(out / "latest.json"), str(bad)], capture_output=True, env=env,
                       creationflags=NO_WINDOW)
    assert v.returncode != 0 and b"firma" in v.stderr


def test_ci_builds_what_release_ps1_builds():
    """β B3 (QA C538): the public repo's workflow ships the native installer and zip, never the Tauri
    app, and its feed has the same two keys as release.ps1's."""
    yml = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
    ps1 = (ROOT / "packaging" / "release.ps1").read_text(encoding="utf-8")
    for text in (yml, ps1):
        assert "tauri build" not in text and "tauri bundle" not in text
        assert "'windows-x86_64'" in text and "'windows-x86_64-zip'" in text
        assert "build-installer.ps1" in text and "-CatalogDir" in text and "bakin-catalog" in text
        assert "build-engine.ps1" not in text  # the 0.x engine (GPL, mutagen) never ships again
        assert "_x64-setup.exe" in text and "_x64-native.zip" in text and "native-setup" not in text
    assert "cargo build --release --locked -p bakin" in yml and "bakin-probe/" in yml


def test_the_dry_run_refuses_to_publish_or_leave_temp(tmp_path):
    text = (ROOT / "packaging" / "release.ps1").read_text(encoding="utf-8")
    assert "-DryRun never publishes" in text and "-Out must be under %TEMP%" in text
    # the real key's path is only handed to Tauri's CLI through the environment, never printed
    assert "Get-Content $key" not in text and "Write-Host $key" not in text
