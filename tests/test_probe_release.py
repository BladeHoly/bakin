"""The native window's test probe (PLAN-1.0 A5, QA C175) never ships.

It's compiled only with `--features probe` (never a default feature), only `ui-smoke.ps1 -Native`
asks for it, and that build goes to its own cargo profile (target/smoke), never target/release.
`release.ps1` builds the 1.0 app without it and fails if an exe contains the probe's marker; this
test checks the same on whatever release build is on disk, and that the marker really is in a
probe build (so the check can't pass by looking for the wrong thing)."""

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
TARGET = DESKTOP / "target"
PROBE_SRC = DESKTOP / "gui" / "src" / "probe" / "mod.rs"


def _marker() -> bytes:
    m = re.search(r'pub const MARKER: &str = "([^"]+)";', PROBE_SRC.read_text(encoding="utf-8"))
    assert m, "the probe's MARKER constant"
    # the release check greps for the prefix (any version of the probe)
    return m.group(1).rsplit("/", 1)[0].encode() + b"/"


def test_the_marker_is_what_release_ps1_looks_for():
    assert _marker() == b"bakin-probe/"
    release = (ROOT / "packaging" / "release.ps1").read_text(encoding="utf-8")
    assert "bakin-probe/" in release
    # the 1.0 app is built for the check without the probe
    build = re.search(r"cargo build --release[^\r\n]*-p bakin\b[^\r\n]*", release)
    assert build and "probe" not in build.group(0), build


def test_the_probe_is_never_a_default_feature():
    for manifest in (DESKTOP / "gui" / "Cargo.toml", DESKTOP / "app" / "Cargo.toml"):
        text = manifest.read_text(encoding="utf-8")
        features = text.split("[features]", 1)[1].split("\n[", 1)[0]
        default = re.search(r"^default\s*=\s*\[([^\]]*)\]", features, flags=re.M)
        assert not default or "probe" not in default.group(1), manifest
        assert re.search(r"^probe\s*=", features, flags=re.M), manifest
    lib = (DESKTOP / "gui" / "src" / "lib.rs").read_text(encoding="utf-8")
    assert re.search(r'#\[cfg\(feature = "probe"\)\]\s*pub mod probe;', lib)
    main = (DESKTOP / "app" / "src" / "main.rs").read_text(encoding="utf-8")
    for call in re.findall(r"^.*bakin_ui::probe::.*$", main, flags=re.M):
        before = main.split(call, 1)[0].rstrip().splitlines()[-1]
        assert '#[cfg(feature = "probe")]' in before, call


def test_the_smoke_builds_the_probe_away_from_release():
    smoke = (ROOT / "packaging" / "ui-smoke.ps1").read_text(encoding="utf-8")
    build = re.search(r"cargo build[^\r\n]*--features probe[^\r\n]*", smoke)
    assert build and "--profile smoke" in build.group(0), build
    assert "--release" not in build.group(0)
    cargo = (DESKTOP / "Cargo.toml").read_text(encoding="utf-8")
    assert "[profile.smoke]" in cargo


def _release_exes() -> list[Path]:
    rel = TARGET / "release"
    return [p for p in (rel / "bakin.exe", rel / "bakin-desktop.exe") if p.is_file()]


def test_no_release_exe_contains_the_probe():
    exes = _release_exes()
    if not exes:
        pytest.skip("no release build on disk (release.ps1 checks its own)")
    for exe in exes:
        assert _marker() not in exe.read_bytes(), f"{exe} contains the test probe"


def test_a_probe_build_does_contain_the_marker():
    exe = TARGET / "smoke" / "bakin.exe"
    if not exe.is_file():
        pytest.skip("no probe build on disk (ui-smoke.ps1 -Native makes one)")
    assert _marker() in exe.read_bytes()
