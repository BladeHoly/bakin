"""Builds the fixtures bakin-core's cross-tests compare against (PLAN-1.0 A2, A3).

What Python produces is the reference: `cargo test -p bakin-core` reads these
files and must get the same answers; tests/test_core_parity.py checks that
Python still produces them (so a change on either side shows up).

    python tests/fixtures/core/make_fixtures.py [path\\to\\ffmpeg.exe]

ffmpeg is only needed to rebuild the audio files (the same way test_music.py
makes its songs: a 1 s sine with tags); without it the audio files already in
the folder are kept and only the expected JSON is rewritten.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT))

AUDIO = HERE / "audio"
MIGRATE = HERE / "migrate"
META = HERE / "meta"

# name, encoder args, tags (ffmpeg -metadata)
SONGS = [
    ("Zeta - Viejo [aaaaaaaaaaa].mp3", ["-c:a", "libmp3lame", "-b:a", "128k"],
     {"title": "Viejo", "artist": "Zeta", "album": "Uno"}),
    ("sin id.mp3", ["-c:a", "libmp3lame", "-b:a", "128k"],
     {"title": "Suelto", "artist": "Alfa", "comment": "https://www.youtube.com/watch?v=bbbbbbbbbbb"}),
    ("Nuevo [ccccccccccc].opus", ["-c:a", "libopus", "-b:a", "160k"],
     {"title": "Nuevo", "artist": "Beta", "album": "Dos"}),
    ("Perfecto.flac", ["-c:a", "flac"], {"title": "Perfecto", "artist": "Gamma"}),
    ("sin tags.flac", ["-c:a", "flac"], {}),
    ("Ñandú – canción.m4a", ["-c:a", "aac", "-b:a", "96k"],
     {"title": "Canción ñ ß", "album_artist": "Ñandú", "album": "Ríos"}),
    ("Vorbis.ogg", ["-c:a", "libvorbis", "-q:a", "3"], {"title": "Ogg", "artist": "Delta", "album": "Tres"}),
    ("Onda.wav", ["-c:a", "pcm_s16le"], {"title": "Onda", "artist": "Epsilon"}),
    ("Viejo.wma", ["-c:a", "wmav2", "-b:a", "128k"], {"title": "Ventanas", "artist": "Zeta"}),
]
JUNK = ("notas.mp3", b"not audio")


def make_audio(ffmpeg: Path) -> None:
    AUDIO.mkdir(parents=True, exist_ok=True)
    for name, codec, tags in SONGS:
        args = [str(ffmpeg), "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi",
                "-i", "sine=frequency=500:duration=1", "-ac", "1", "-map_metadata", "-1"]
        args += ["-ar", "48000" if name.endswith(".opus") else "44100"]
        args += codec + ["-fflags", "+bitexact", "-flags:a", "+bitexact"]
        for k, v in tags.items():
            args += ["-metadata", f"{k}={v}"]
        subprocess.run(args + [str(AUDIO / name)], check=True, capture_output=True,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    (AUDIO / JUNK[0]).write_bytes(JUNK[1])


def audio_files() -> list[Path]:
    return sorted(p for p in AUDIO.iterdir() if p.is_file() and p.suffix != ".json")


def expected_tags() -> dict:
    from bakin import audiotags
    return {p.name: audiotags.read(p) for p in audio_files()}


# ---------------------------------------------------------------- ids

FOLDER_PATHS = [r"C:\Música", r"D:\Fotos\ÑANDÚ", r"E:\\", r"\\server\share\Música Σ",
                "C:/Música/", r"R:\Cosas\Music"]


def expected_ids() -> dict:
    from bakin import library
    from pathlib import PureWindowsPath
    folders = {p: "dir:" + __import__("hashlib").sha1(str(PureWindowsPath(p)).lower().encode()).hexdigest()[:12]
               for p in FOLDER_PATHS}
    # folder_id itself on this platform (Windows: the same as PureWindowsPath)
    if sys.platform == "win32":
        assert all(library.folder_id(Path(p)) == v for p, v in folders.items())
    return {"folder_ids": folders}


# ---------------------------------------------------------------- migrate

MIGRATE_IN = {
    "ui-settings.json": {"out_dir": "D:\\Bajadas", "wallhaven_user": "someone", "musicbrainz": True, "lang": "es"},
    "queue.json": {"items": [{"kind": "media", "title": "x «ñ»", "mode": "download", "url": "https://soundcloud.com/a/b",
                              "preset": "mine", "root": "D:\\Bajadas", "retry_on_partial": False, "added": 1767225600.75},
                             {"kind": "retired", "title": "@someone", "mode": "download", "target": "someone"},
                             "not a job"],
                   "paused": True, "paused_until": 5e9, "reason": "límite", "scope": "media"},
    "follows.json": {"follows": [{"id": "a1", "url": "https://example.com/someone/", "kind": "retired",
                                  "title": "@someone", "every_hours": 24, "last_check": 0, "enabled": True},
                                 {"id": "b2", "url": "https://soundcloud.com/a", "kind": "media", "preset": "mine",
                                  "title": "soundcloud.com/a", "every_hours": 24, "last_check": 1.5e-05,
                                  "enabled": True},
                                 {"id": "c3", "url": "https://wallhaven.cc/x", "title": "sin kind"}]},
}
# a second case: a pause over every lane, a reason that isn't text
MIGRATE_IN_2 = {
    "queue.json": {"paused": 1, "reason": 429, "scope": "nope", "paused_until": None, "items": []},
}


def expected_migrate() -> None:
    from bakin import migrate
    for case, files in (("1", MIGRATE_IN), ("2", MIGRATE_IN_2)):
        src = MIGRATE / case / "in"
        out = MIGRATE / case / "out"
        shutil.rmtree(MIGRATE / case, ignore_errors=True)
        src.mkdir(parents=True)
        for rel, data in files.items():
            (src / rel).write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
        shutil.copytree(src, out)
        changed = migrate.run(out)
        (MIGRATE / case / "changed.json").write_text(json.dumps({k: list(v) for k, v in changed.items()}), encoding="utf-8")


# ---------------------------------------------------------------- meta

META_START = {"schema": 1, "items": {"Populares/NEW_01.jpg": {"fav": True, "tags": ["Cosplay"]},
                                     "viejo.jpg": {"fav": True}},
              "deleted": {"borrado.jpg": {"at": "2026-11-07T00:00:00Z", "size": 12}}}
META_OPS = [
    ["Populares/NEW_01.jpg", {"tags": ["Cosplay", "rosa «ñ»"]}],
    ["viejo.jpg", {"fav": False}],
    ["nuevo/ß.png", {"fav": True, "tags": []}],
    ["nuevo/x.png", {"tags": ["a\"b\\c\n"]}],
]


def expected_meta() -> None:
    from bakin import library
    META.mkdir(parents=True, exist_ok=True)
    (META / "start.json").write_text(json.dumps(META_START, ensure_ascii=False), encoding="utf-8")
    (META / "ops.json").write_text(json.dumps(META_OPS, ensure_ascii=False), encoding="utf-8")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        shutil.copy(META / "start.json", root / library.META_FILE)
        col = library.Collection("md:x", "media", "x", root)
        m = library.Meta(col)
        for rel, kw in META_OPS:
            m.update(rel, **kw)
        m.save()
        shutil.copy(root / library.META_FILE, META / "expected.json")


def main() -> None:
    os.environ.setdefault("BAKIN_HOME", tempfile.mkdtemp(prefix="bakin-fixtures-"))
    if len(sys.argv) > 1:
        make_audio(Path(sys.argv[1]))
    (AUDIO / "expected.json").write_text(json.dumps(expected_tags(), ensure_ascii=False, indent=1), encoding="utf-8")
    (HERE / "ids.json").write_text(json.dumps(expected_ids(), ensure_ascii=False, indent=1), encoding="utf-8")
    expected_migrate()
    expected_meta()
    print("fixtures written in", HERE)


if __name__ == "__main__":
    main()
