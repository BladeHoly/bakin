"""PLAN-1.0 α6 (D1, D2, D8): the downloads in Rust next to the engine's.

* yt-dlp's arguments: for every built-in preset and template, bakin-core builds the very same
  command line as `mediadl.build_args` (the presets travel in queue.json both ways).
* Hostile titles (SEC §5, QA C137) through yt-dlp's own code with *Rust's* arguments: «..», «CON»,
  «a:b» never leave the preset's folder (the test of test_hostile_names.py, on bakin-core's side).
* The vault: what Python encrypted Rust reads, and the other way round (same DPAPI blob).

Runs bakin-core-probe (built here when cargo is installed); no network, no real downloads.
"""

import json
import os
import shutil
import subprocess
from pathlib import Path

import pytest

from bakin import mediadl, tools, vault

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
PROBE = DESKTOP / "target" / "debug" / ("bakin-core-probe" + (".exe" if os.name == "nt" else ""))
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


@pytest.fixture(scope="module")
def probe():
    if shutil.which("cargo") is None:
        pytest.skip("cargo isn't installed: `cargo test -p bakin-core` covers the Rust side")
    subprocess.run(["cargo", "build", "-q", "-p", "bakin-core", "--bin", "bakin-core-probe"], cwd=DESKTOP,
                   check=True, capture_output=True, creationflags=NO_WINDOW)

    def run(*args):
        r = subprocess.run([str(PROBE), *map(str, args)], capture_output=True, creationflags=NO_WINDOW)
        assert r.returncode == 0, r.stderr.decode("utf-8", "replace")
        return r.stdout.decode("utf-8")
    return run


def rust_args(probe, tmp_path, preset: dict, url: str, out_dir: Path) -> list[str]:
    f = tmp_path / "preset.json"
    f.write_text(json.dumps(preset, ensure_ascii=False), encoding="utf-8")
    return json.loads(probe("mediadl-args", f, url, out_dir))


def templates() -> list[str]:
    seen = list(mediadl.TEMPLATES.values()) + [p["template"] for p in mediadl.builtin_presets()]
    return list(dict.fromkeys(seen))


def test_the_same_command_line_as_the_engine(probe, tmp_path, monkeypatch):
    monkeypatch.setattr(tools, "find", lambda *a, **k: None)
    out_dir = tmp_path / "Música"
    extra = [{"section": "1:00-2:30"}, {"split_chapters": True, "mode": "video", "subtitles": "es.*,en"},
             {"rate_limit": "2M", "playlist_items": "1:10", "sponsorblock": "sponsor,selfpromo"}]
    for p in mediadl.builtin_presets() + [mediadl.new_preset("x", **kw) for kw in extra]:
        p = mediadl.clean_preset(p)
        for url in ("https://youtu.be/abcdefghijk", "https://music.youtube.com/playlist?list=LM"):
            assert rust_args(probe, tmp_path, p, url, out_dir) == mediadl.build_args(p, url, out_dir, with_cookies=False), p["id"]


def test_hostile_titles_stay_inside_the_folder_with_rusts_arguments(probe, tmp_path):
    yt_dlp = pytest.importorskip("yt_dlp")
    from test_hostile_names import HOSTILE, assert_inside, info
    for template in templates():
        out_dir = tmp_path / "Música"
        p = mediadl.clean_preset(mediadl.new_preset("P", template=template))
        a = rust_args(probe, tmp_path, p, "https://example.com/v", out_dir)
        assert "--windows-filenames" in a
        with yt_dlp.YoutubeDL({**yt_dlp.parse_options(a).ydl_opts, "quiet": True}) as ydl:
            for text in HOSTILE:
                fixed, _ = ydl.pre_process(info(text))
                assert_inside(ydl.prepare_filename(fixed), out_dir)
    # chapters too
    out_dir = tmp_path / "Videos"
    p = mediadl.clean_preset(mediadl.new_preset("P", template=mediadl.TEMPLATES["title"], split_chapters=True))
    a = rust_args(probe, tmp_path, p, "https://example.com/v", out_dir)
    with yt_dlp.YoutubeDL({**yt_dlp.parse_options(a).ydl_opts, "quiet": True}) as ydl:
        for text in HOSTILE:
            fixed, _ = ydl.pre_process(info(text))
            assert_inside(ydl.prepare_filename(fixed, "chapter"), out_dir)


def test_the_vault_both_ways(probe, tmp_path):
    from bakin.paths import app_dir
    secret = b"# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tfake-not-a-real-value\n"
    vault.put("cookies-youtube", secret)
    assert probe("vault", app_dir(), "get", "cookies-youtube").encode() == secret
    f = tmp_path / "plain.txt"
    f.write_bytes(b"from rust")
    probe("vault", app_dir(), "put", "cookies-other", f)
    assert vault.get("cookies-other") == b"from rust"
