"""PLAN-1.0 A2/A3: bakin-core (Rust) and the engine (Python) agree on the data
folder, ids, migrations, .bakin-meta.json and audio tags.

Two directions:
* the fixtures in tests/fixtures/core are what Python produces (make_fixtures.py);
  `cargo test -p bakin-core` checks Rust against them, and the first tests here
  check Python still produces them (a change on either side shows up);
* with cargo installed, the rest run bakin-core-probe (desktop/core/src/bin/probe.rs)
  next to Python on the same temporary files and compare the answers.
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from bakin import audiotags, library, migrate, paths

ROOT = Path(__file__).resolve().parents[1]
FIX = ROOT / "tests" / "fixtures" / "core"
sys.path.insert(0, str(FIX))
import make_fixtures  # noqa: E402

DESKTOP = ROOT / "desktop"
PROBE = DESKTOP / "target" / "debug" / ("bakin-core-probe" + (".exe" if os.name == "nt" else ""))
# lofty doesn't read WMA (ASF): listed without tags (docs/QA.md › R42)
NOT_READ_BY_LOFTY = {"Viejo.wma"}


# --------------------------------------------- Python still produces the fixtures

def test_tags_fixture_is_what_python_reads():
    want = json.loads((FIX / "audio" / "expected.json").read_text(encoding="utf-8"))
    got = {p.name: audiotags.read(p) for p in make_fixtures.audio_files()}
    assert got == want


def test_ids_fixture_is_what_python_computes():
    assert make_fixtures.expected_ids() == json.loads((FIX / "ids.json").read_text(encoding="utf-8"))


@pytest.mark.parametrize("case", ["1", "2"])
def test_migrate_fixture_is_what_python_writes(case, tmp_path):
    src = FIX / "migrate" / case
    shutil.copytree(src / "in", tmp_path / "x")
    changed = migrate.run(tmp_path / "x")
    assert {k: list(v) for k, v in changed.items()} == json.loads((src / "changed.json").read_text(encoding="utf-8"))
    want = {p.name: p.read_bytes() for p in (src / "out").iterdir()}
    assert {p.name: p.read_bytes() for p in (tmp_path / "x").iterdir()} == want


def test_meta_fixture_is_what_python_writes(tmp_path):
    shutil.copy(FIX / "meta" / "start.json", tmp_path / library.META_FILE)
    m = library.Meta(library.Collection("md:x", "media", "x", tmp_path))
    for rel, kw in json.loads((FIX / "meta" / "ops.json").read_text(encoding="utf-8")):
        m.update(rel, **kw)
    m.save()
    assert (tmp_path / library.META_FILE).read_bytes() == (FIX / "meta" / "expected.json").read_bytes()


# --------------------------------------------- live: Rust next to Python

@pytest.fixture(scope="module")
def probe():
    if shutil.which("cargo") is None:
        pytest.skip("cargo isn't installed: the fixtures above and `cargo test -p bakin-core` cover it")
    subprocess.run(["cargo", "build", "-q", "-p", "bakin-core", "--bin", "bakin-core-probe"], cwd=DESKTOP,
                   check=True, capture_output=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    assert PROBE.is_file()

    def run(*args, env=None, stdin=None):
        r = subprocess.run([str(PROBE), *map(str, args)], capture_output=True, env=env, input=stdin,
                           creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        assert r.returncode == 0, r.stderr.decode("utf-8", "replace")
        return r.stdout.decode("utf-8").strip()
    return run


def test_live_tags(probe):
    files = make_fixtures.audio_files()
    rust = json.loads(probe("tags", *files))
    for f in files:
        if f.name in NOT_READ_BY_LOFTY:
            assert rust[str(f)]["title"] == "" and rust[str(f)]["codec"] == "wma"
        else:
            assert rust[str(f)] == audiotags.read(f), f.name
    lines = probe("tags", "--stdin", stdin="\n".join(map(str, files)).encode("utf-8")).splitlines()
    assert [json.loads(x)["tags"] for x in lines] == [rust[str(f)] for f in files]


def test_compare_tags_script_prints_only_counts(probe):
    r = subprocess.run([sys.executable, str(ROOT / "packaging" / "compare-tags.py"), str(FIX / "audio"),
                        "--probe", str(PROBE)], capture_output=True, encoding="utf-8")
    assert r.returncode == 0, r.stdout + r.stderr
    assert "songs compared: 10" in r.stdout and "{'wma': 1}" in r.stdout
    for f in make_fixtures.audio_files():  # no names, titles or artists
        assert f.stem not in r.stdout
    for title in ("Viejo", "Suelto", "Perfecto", "Zeta", "Ventanas"):
        assert title not in r.stdout + r.stderr


def _tree(root: Path) -> None:
    """Files library.scan lists and files it skips, with a fractional mtime."""
    names = ["a.jpg", "Sub Carpeta/b ñ.PNG", "Sub Carpeta/c.opus", "deep/er/Σ.mp4", "notas.pdf", "x.tar.gz",
             "Tema.f251.webm", "Tema.webm.part", "y.part-frag3", "desktop.ini", ".hidden", "archive.txt",
             ".partial/z.mp3", ".git/config", "$RECYCLE.BIN/w.jpg", "songs/cover.jpg", "songs/tema.opus",
             "f1.mp3", "Tema.final.webm"]
    for i, n in enumerate(names):
        p = root / n
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(b"x" * (i + 1))
        os.utime(p, (1767225600.75 + i, 1767225600.75 + i))


KEYS = ("id", "col", "rel", "name", "path", "kind", "ext", "size", "mtime", "date")


@pytest.mark.parametrize("kind", ["media", "folder"])
def test_live_walk_ids_rel_and_mtime(probe, tmp_path, kind, monkeypatch):
    monkeypatch.setattr(audiotags, "info", lambda *a: {k: None for k in ("title", "artist", "album", "duration",
                                                                          "bitrate", "codec", "lossless", "yt_id")})
    root = tmp_path / "Mi Música"
    _tree(root)
    col_id = "md:Mi Música" if kind == "media" else library.folder_id(root)
    col = library.Collection(col_id, kind, root.name, root)
    py = sorted(({k: i[k] for k in KEYS} for i in library.scan(col)), key=lambda i: i["id"])
    rust = json.loads(probe("walk", col_id, kind, root))
    assert rust == py
    rels = {i["rel"] for i in py}
    assert "deep/er/Σ.mp4" in rels and "Tema.f251.webm" not in rels and ".partial/z.mp3" not in rels
    # next to a song, a picture in one of Bakin's folders is a cover, not a photo
    assert ("Sub Carpeta/b ñ.PNG" in rels) == (kind == "folder")
    assert all(i["mtime"] == 1767225600 + i["size"] - 1 for i in py)  # x.75 s truncated


def test_live_folder_ids(probe, tmp_path):
    folders = [tmp_path / "Música", tmp_path / "ÑANDÚ Σ", tmp_path]
    rust = probe("folder-id", *folders).splitlines()
    assert rust == [library.folder_id(p) for p in folders]


def test_live_migrate_matches_python(probe, tmp_path):
    for side in ("py", "rs"):
        shutil.copytree(FIX / "migrate" / "1" / "in", tmp_path / side)
        (tmp_path / side / "media.json").write_text('{"_v": 1, "presets": []}', encoding="utf-8")
    py = {k: list(v) for k, v in migrate.run(tmp_path / "py").items()}
    assert json.loads(probe("migrate", tmp_path / "rs")) == py
    read = lambda d: {p.name: p.read_bytes() for p in d.iterdir()}  # noqa: E731
    assert read(tmp_path / "rs") == read(tmp_path / "py")


def test_live_meta_matches_python(probe, tmp_path):
    for side in ("py", "rs"):
        (tmp_path / side).mkdir()
        shutil.copy(FIX / "meta" / "start.json", tmp_path / side / library.META_FILE)
    m = library.Meta(library.Collection("md:x", "media", "x", tmp_path / "py"))
    ops = json.loads((FIX / "meta" / "ops.json").read_text(encoding="utf-8")) + [["Populares/NEW_01.jpg", {"fav": False}]]
    for rel, kw in ops:
        m.update(rel, **kw)
    m.save()
    (tmp_path / "ops.json").write_text(json.dumps(ops), encoding="utf-8")
    probe("meta-update", tmp_path / "rs" / library.META_FILE, tmp_path / "ops.json")
    assert (tmp_path / "rs" / library.META_FILE).read_bytes() == (tmp_path / "py" / library.META_FILE).read_bytes()


@pytest.mark.skipif(sys.platform != "win32", reason="the data folder rules being compared are Windows'")
def test_live_data_folder_is_the_same(probe, tmp_path, monkeypatch):
    local = tmp_path / "local"
    env = {k: v for k, v in os.environ.items() if k != "BAKIN_HOME"}
    env["LOCALAPPDATA"] = str(local)
    monkeypatch.delenv("BAKIN_HOME")
    monkeypatch.setenv("LOCALAPPDATA", str(local))
    base = local / paths.WINDOWS_DATA_NAME

    def both():
        return probe("data-dir", env=env), str(paths.app_dir())
    rust, py = both()
    assert rust == py == str(base)
    moved = tmp_path / "otro disco" / "Bakin"
    moved.mkdir(parents=True)
    (base / paths.REDIRECT).write_text(f"  {moved}\n", encoding="utf-8")
    assert both() == (str(moved), str(moved))
    assert probe("redirect-missing", env=env) == paths.redirect_missing() == ""
    moved.rmdir()  # unplugged
    assert both() == (str(base), str(base))
    assert probe("redirect-missing", env=env) == paths.redirect_missing() == str(moved)
    (base / paths.REDIRECT).write_text("relativa", encoding="utf-8")
    assert both() == (str(base), str(base))
    # BAKIN_HOME wins (an empty one doesn't count)
    assert probe("data-dir", env={**env, "BAKIN_HOME": str(tmp_path / "h")}) == str(tmp_path / "h")
    assert probe("data-dir", env={**env, "BAKIN_HOME": ""}) == str(base)


@pytest.mark.skipif(sys.platform != "win32", reason="the pre-0.4 install folder is a Windows thing")
def test_live_first_run_moves_and_copies_like_python(probe, tmp_path, monkeypatch):
    monkeypatch.delenv("BAKIN_HOME")
    results = {}
    for side in ("py", "rs"):
        local = tmp_path / side
        (local / "bakin" / "logs").mkdir(parents=True)
        (local / "bakin" / "logs" / "bakin.log").write_text("x", encoding="utf-8")
        (local / "bakin" / "media.json").write_text("{}", encoding="utf-8")
        (local / "bakin" / "Bakin.exe").write_text("the app", encoding="utf-8")
        (local / "igmax").mkdir()
        (local / "igmax" / "config.toml").write_text("a = 1", encoding="utf-8")
        if side == "py":
            monkeypatch.setenv("LOCALAPPDATA", str(local))
            out = str(paths.app_dir())
        else:
            env = {k: v for k, v in os.environ.items() if k != "BAKIN_HOME"}
            out = probe("app-dir", env={**env, "LOCALAPPDATA": str(local)})
        assert out == str(local / "BakinData")
        results[side] = sorted(str(p.relative_to(local)) for p in local.rglob("*"))
    assert results["rs"] == results["py"]


# --------------------------------------------- thumbnails (PLAN-1.0 A7)

def _synthetic(w: int, h: int, seed: int):
    """Gradients and noise: never a real photo or cover."""
    from PIL import Image, ImageChops
    a = Image.linear_gradient("L").resize((w, h)).rotate(seed * 37 % 360)
    b = Image.radial_gradient("L").resize((w, h))
    noise = Image.effect_noise((w, h), 24)
    return Image.merge("RGB", (a, b, ImageChops.add(a, noise, scale=2.0)))


def _song_with_cover(src: Path, dst: Path, cover: bytes) -> Path:
    """A copy of an audio fixture with a synthetic cover in its tags (as yt-dlp embeds it)."""
    import mutagen
    from mutagen.flac import Picture
    from mutagen.id3 import APIC
    from mutagen.mp4 import MP4Cover
    shutil.copy(src, dst)
    f = mutagen.File(dst)
    if dst.suffix == ".mp3":
        f.tags.add(APIC(encoding=3, mime="image/jpeg", type=3, desc="Cover", data=cover))
    elif dst.suffix == ".flac":
        pic = Picture()
        pic.type, pic.mime, pic.data = 3, "image/jpeg", cover
        f.add_picture(pic)
    elif dst.suffix == ".m4a":
        f.tags["covr"] = [MP4Cover(cover, imageformat=MP4Cover.FORMAT_JPEG)]
    f.save()
    return dst


def _item(p: Path) -> dict:
    st = p.stat()
    ext = p.suffix[1:].lower()
    return {"path": str(p), "size": st.st_size, "mtime": int(st.st_mtime), "ext": ext,
            "kind": "audio" if ext in library.AUDIO else "image"}


def _diff(a: Path, b: Path) -> float:
    """Mean absolute difference per channel (0–255) of two pictures of the same size."""
    from PIL import Image, ImageChops, ImageStat
    with Image.open(a) as x, Image.open(b) as y:
        assert x.size == y.size, (a, x.size, y.size)
        return sum(ImageStat.Stat(ImageChops.difference(x.convert("RGB"), y.convert("RGB"))).mean) / 3


def test_live_thumbnails_match_python_and_share_the_cache(probe, tmp_path, monkeypatch):
    import io
    src = tmp_path / "src"
    src.mkdir()
    files = []
    for name, (w, h), fmt in [("ancha.jpg", (1920, 1080), "JPEG"), ("alta.jpg", (1080, 1920), "JPEG"),
                              ("4k.jpg", (3840, 2160), "JPEG"), ("chica.png", (500, 300), "PNG"),
                              ("foto.webp", (640, 480), "WEBP")]:
        _synthetic(w, h, len(files)).save(src / name, fmt, **({"quality": 92} if fmt == "JPEG" else {}))
        files.append(src / name)
    buf = io.BytesIO()
    _synthetic(1280, 720, 9).save(buf, "JPEG", quality=90)  # a 16:9 YouTube-style cover
    for fixture in ("Zeta - Viejo [aaaaaaaaaaa].mp3", "Perfecto.flac", "Ñandú – canción.m4a"):
        files.append(_song_with_cover(FIX / "audio" / fixture, src / fixture, buf.getvalue()))

    py_home, rs_home = tmp_path / "py", tmp_path / "rs"
    monkeypatch.setenv("BAKIN_HOME", str(py_home))
    for f in files:
        for px in (96, 320, 420):
            py = Path(library.thumb_file(_item(f), px))
            rs = Path(json.loads(probe("thumb", rs_home, f, px))["path"])
            # the same name in the cache, the same size, nearly the same pixels
            assert py.relative_to(py_home) == rs.relative_to(rs_home), (f.name, px)
            assert _diff(py, rs) < 4.0, (f.name, px, _diff(py, rs))

    # each side uses what the other made, untouched
    made_by_python = Path(library.thumb_file(_item(files[0]), 420))
    before = made_by_python.read_bytes()
    assert Path(json.loads(probe("thumb", py_home, files[0], 420))["path"]) == made_by_python
    assert made_by_python.read_bytes() == before
    monkeypatch.setenv("BAKIN_HOME", str(rs_home))
    made_by_rust = Path(json.loads(probe("thumb", rs_home, files[1], 320))["path"])
    assert Path(library.thumb_file(_item(files[1]), 320)) == made_by_rust

    # a song without a cover: no thumbnail on either side
    bare = FIX / "audio" / "sin tags.flac"
    assert library.thumb_file(_item(bare), 96) == ""
    assert json.loads(probe("thumb", rs_home, bare, 96))["path"] == ""
