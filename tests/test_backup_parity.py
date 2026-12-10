"""The backup zip both ways, Python ↔ Rust (PLAN-1.0 α7 P3, QA C425): a copy exported by the
engine opens and imports in the native app (bakin_core::backup through bakin-core-probe), and one
exported by the native app imports in the engine, with the same counts and the same result."""

import json
import os
import shutil
import subprocess
from pathlib import Path

import pytest

from bakin import backup, library, music
from bakin.paths import app_dir

from test_backup import world  # noqa: F401  (the fixture)

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
PROBE = DESKTOP / "target" / "debug" / ("bakin-core-probe" + (".exe" if os.name == "nt" else ""))
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


@pytest.fixture(scope="module")
def probe():
    if shutil.which("cargo") is None:
        pytest.skip("cargo isn't installed: `cargo test -p bakin-core backup` covers the Rust side")
    subprocess.run(["cargo", "build", "-q", "-p", "bakin-core", "--bin", "bakin-core-probe"], cwd=DESKTOP,
                   check=True, capture_output=True, creationflags=NO_WINDOW)

    def run(*args):
        r = subprocess.run([str(PROBE), "backup", *map(str, args)], capture_output=True, creationflags=NO_WINDOW)
        assert r.returncode == 0, r.stderr.decode("utf-8", "replace")
        return json.loads(r.stdout.decode("utf-8"))
    return run


def test_a_python_copy_imports_in_rust(world, probe):  # noqa: F811
    z = backup.export(world["tmp"] / "py.zip", download_root=world["root"])["path"]
    py = backup.inspect(Path(z))
    rs = probe("inspect", app_dir(), z)
    assert rs["counts"] == py["counts"] and rs["lines"] == py["lines"] and rs["review"] == py["review"]
    before = {k: v["n"] for k, v in music.plays().items()}
    shutil.rmtree(app_dir())
    music.reset_memory_cache()
    (world["mcol"].root / library.META_FILE).unlink()
    res = probe("import", app_dir(), world["root"], z)
    assert res["plays"] == 3 and res["playlists_added"] == 2 and res["folders"] == 1 and res["lyrics"] == 1
    music.reset_memory_cache()
    assert {k: v["n"] for k, v in music.plays().items()} == before
    assert library.Meta(world["mcol"]).items["a.mp3"]["fav"] is True
    mine = json.loads((app_dir() / "media.json").read_text(encoding="utf-8"))
    p = next(x for x in mine["presets"] if x["id"] == "mycookies")
    assert p["cookies_mode"] == "off" and p["cookies_file"] == "" and p["cookies_source"] == "browser"


def test_a_rust_copy_imports_in_python(world, probe):  # noqa: F811
    out = probe("export", app_dir(), world["root"], world["tmp"] / "rs.zip")
    z = Path(out["path"])
    py = backup.inspect(z)
    assert py["manifest"]["bakin_version"] == "9.9.9" and py["counts"]["plays"] == 3
    shutil.rmtree(app_dir())
    music.reset_memory_cache()
    (world["mcol"].root / library.META_FILE).unlink()
    res = backup.import_(z, download_root=world["root"])
    assert res["plays"] == 3 and res["playlists_added"] == 2 and res["folders"] == 1
    assert library.Meta(world["fcol"]).items["p.jpg"]["fav"] is True
    ui = json.loads((app_dir() / "ui-settings.json").read_text(encoding="utf-8")) if (app_dir() / "ui-settings.json").exists() else {}
    assert not {"out_dir", "musicbrainz", "lan_enabled"} & set(ui)
