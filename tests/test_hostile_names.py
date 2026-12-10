"""Hostile titles never put a download outside its folder (Security review 2026-11-07, SEC §5;
QA C137). The names are made by yt-dlp's own code from Bakin's real arguments (`build_args`, parsed
by yt-dlp's option parser): the `--output` template after `cap_template`, `--windows-filenames` and
the `--replace-in-metadata` guard. Skipped when the yt-dlp package isn't installed (the engine
ships the exe; the dev venv has the module)."""

import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from bakin import mediadl

yt_dlp = pytest.importorskip("yt_dlp")

HOSTILE = ["..", ".", "..\\..\\x", "../../x", "x/../../..", "CON", "con.mp3", "nul.txt", "Aux ", "a:b",
           "C:\\Windows\\x", "\\\\server\\share\\x", "  ..  ", "...", "." * 120, "LPT1", "a\x00b", "<>|?*\"",
           "Normal title"]
RESERVED = {"con", "prn", "aux", "nul", *(f"com{i}" for i in range(1, 10)), *(f"lpt{i}" for i in range(1, 10))}


def info(text: str) -> dict:
    return {"id": "abc123", "title": text, "uploader": text, "playlist_title": text, "playlist_index": 1,
            "upload_date": "20260101", "ext": "opus", "extractor": "generic", "extractor_key": "Generic",
            "webpage_url": "https://example.com/v", "section_title": text, "section_number": 1}


def templates() -> list[str]:
    seen = list(mediadl.TEMPLATES.values()) + [p["template"] for p in mediadl.builtin_presets()]
    return list(dict.fromkeys(seen))


def bakin_args(template: str, out_dir: Path, **kw) -> list[str]:
    p = mediadl.clean_preset(mediadl.new_preset("P", template=template, **kw))
    return mediadl.build_args(p, "https://example.com/v", out_dir, with_cookies=False)


def ydl_for(args: list[str]):
    return yt_dlp.YoutubeDL({**yt_dlp.parse_options(args).ydl_opts, "quiet": True})


def assert_inside(name: str, out_dir: Path) -> None:
    path = Path(name)
    assert path.is_absolute(), name
    rel = path.resolve().relative_to(out_dir.resolve())  # raises when it climbed out
    for part in rel.parts:
        assert part not in ("..", "."), name
        assert part.split(".")[0].strip().lower() not in RESERVED, f"a Windows device name: {name}"
        assert not any(c in part for c in '<>:"|?*\x00'), name


def test_bakin_asks_yt_dlp_for_windows_safe_names(tmp_path):
    a = bakin_args(mediadl.TEMPLATES["artist"], tmp_path)
    assert "--windows-filenames" in a
    i = a.index("--replace-in-metadata")
    assert a[i + 1] == "title,uploader"  # only the text fields of the template: numbers would warn
    assert mediadl.safe_name_args("%(playlist_index)03d [%(id)s].%(ext)s") == []


@pytest.mark.parametrize("template", templates())
def test_hostile_titles_stay_inside_the_folder(tmp_path, template):
    out_dir = tmp_path / "Música"
    with ydl_for(bakin_args(template, out_dir)) as ydl:
        for text in HOSTILE:
            fixed, _ = ydl.pre_process(info(text))
            assert_inside(ydl.prepare_filename(fixed), out_dir)


def test_chapter_folders_too(tmp_path):
    out_dir = tmp_path / "Videos"
    args = bakin_args(mediadl.TEMPLATES["title"], out_dir, split_chapters=True)
    with ydl_for(args) as ydl:
        for text in HOSTILE:
            fixed, _ = ydl.pre_process(info(text))
            assert_inside(ydl.prepare_filename(fixed, "chapter"), out_dir)


def test_the_cli_with_a_loaded_info_json_agrees(tmp_path):
    # the same through yt-dlp's command line (what the engine runs): --load-info-json + --print
    out_dir = tmp_path / "Música"
    a = bakin_args(mediadl.TEMPLATES["artist_folder"], out_dir)
    keep = a[a.index("--output"):a.index("--output") + 2] + ["--windows-filenames"]
    i = a.index("--replace-in-metadata")
    keep += a[i:i + 4]
    for text in ("..", "..\\..\\x", "CON", "a:b"):
        j = tmp_path / "info.json"
        j.write_text(json.dumps({**info(text), "formats": [{"format_id": "0", "url": "https://example.com/a.opus",
                                                            "ext": "opus", "acodec": "opus", "vcodec": "none"}]}),
                     encoding="utf-8")
        r = subprocess.run([sys.executable, "-m", "yt_dlp", "--ignore-config", *keep,
                            "--load-info-json", str(j), "--skip-download", "--print", "filename"],
                           capture_output=True, text=True, encoding="utf-8", timeout=120,
                           env={**os.environ, "PYTHONIOENCODING": "utf-8"})  # «Música»: not the console's code page
        assert r.returncode == 0, r.stderr
        assert_inside(r.stdout.strip().splitlines()[-1], out_dir)
