"""PLAN-1.0 U1/U11: the music core in Rust (bakin-core `music`, `i18n`) and the engine agree.

Two directions, as tests/test_core_parity.py does for the core:
* the fixtures in tests/fixtures/music are what Python produces (make_music_fixtures.py); `cargo test
  -p bakin-core --test music_parity` checks Rust against them, and the first tests here check
  Python still produces them;
* with cargo installed, the rest run bakin-music-probe (desktop/core/src/bin/music_probe.rs) next to
  Python on the same files, both ways: what Rust writes Python reads unchanged, and the other way
  round (plays, the player's state, playlists, tag changes and their undo, mirror folders).

Not compared: anything drawn with the seeded generator (mixes, «Radio», the «random» sort). Rust's
isn't Mersenne Twister: the day Bakin switches, that day's mixes change once (docs/QA.md › C212).
Only their shape is compared.
"""

import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

import pytest

from bakin import audiotags, mirror, music, service, tagfix

ROOT = Path(__file__).resolve().parents[1]
FIX = ROOT / "tests" / "fixtures" / "music"
AUDIO = ROOT / "tests" / "fixtures" / "core" / "audio"
sys.path.insert(0, str(FIX))
import make_music_fixtures  # noqa: E402

DESKTOP = ROOT / "desktop"
PROBE = DESKTOP / "target" / "debug" / ("bakin-music-probe" + (".exe" if os.name == "nt" else ""))
NOW = 1_800_000_000.0
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def home() -> Path:
    p = Path(os.environ["BAKIN_HOME"])
    p.mkdir(parents=True, exist_ok=True)
    return p


# --------------------------------------------- Python still produces the fixtures

def test_plays_fixture_is_what_python_writes(tmp_path):
    shutil.copytree(FIX / "plays" / "in", tmp_path / "music")
    make_music_fixtures.run_plays(tmp_path)
    got = {p.name: p.read_bytes() for p in (tmp_path / "music").iterdir()}
    assert got == {p.name: p.read_bytes() for p in (FIX / "plays" / "out").iterdir()}


def test_playlists_fixture_is_what_python_writes(tmp_path):
    (tmp_path / "music").mkdir()
    shutil.copy(FIX / "playlists" / "in.json", tmp_path / "music" / "playlists.json")
    answers = make_music_fixtures.run_playlists(tmp_path)
    assert answers == json.loads((FIX / "playlists" / "answers.json").read_text(encoding="utf-8"))
    assert (tmp_path / "music" / "playlists.json").read_bytes() == (FIX / "playlists" / "out.json").read_bytes()


def test_state_and_text_fixtures_are_what_python_computes():
    want = json.loads((FIX / "state.json").read_text(encoding="utf-8"))
    assert [[s, music.clean_state(s)] for s in make_music_fixtures.STATES] == want
    text = json.loads(json.dumps(make_music_fixtures.text_cases(), ensure_ascii=False))
    assert text == json.loads((FIX / "text.json").read_text(encoding="utf-8"))


# --------------------------------------------- live: Rust next to Python

@pytest.fixture(scope="module")
def probe():
    if shutil.which("cargo") is None:
        pytest.skip("cargo isn't installed: the fixtures above and `cargo test -p bakin-core` cover it")
    subprocess.run(["cargo", "build", "-q", "-p", "bakin-core", "--bin", "bakin-music-probe"], cwd=DESKTOP,
                   check=True, capture_output=True, creationflags=NO_WINDOW)
    assert PROBE.is_file()

    def run(*args, stdin=None):
        r = subprocess.run([str(PROBE), *map(str, args)], capture_output=True, input=stdin, creationflags=NO_WINDOW)
        assert r.returncode == 0, r.stderr.decode("utf-8", "replace")
        return json.loads(r.stdout.decode("utf-8"))
    return run


def _write(path: Path, data) -> Path:
    path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    return path


def test_live_plays_both_ways(probe, tmp_path, monkeypatch):
    # Python counts, Rust reads; Rust counts the same, the files are the same bytes
    clock = iter([NOW, NOW + 60.25, NOW + 120.5])
    monkeypatch.setattr(music.time, "time", lambda: next(clock))
    for i in ("c|Uno.opus", "c|Ñandú 🎵.opus", "c|Uno.opus"):
        music.record_play(i)
    music.move_plays("c|Uno.opus", "c|Uno.flac")
    py_home = home()
    rust = probe("plays", py_home)
    assert rust["plays"] == music.plays()
    assert [tuple(x) for x in probe("play-log", py_home)] == music.play_log()

    rs_home = tmp_path / "rs"
    for at, i in ((NOW, "c|Uno.opus"), (NOW + 60.25, "c|Ñandú 🎵.opus"), (NOW + 120.5, "c|Uno.opus")):
        probe("record-play", rs_home, i, at)
    probe("move-plays", rs_home, "c|Uno.opus", "c|Uno.flac")
    for name in ("plays.json", "plays-log.jsonl"):
        assert (rs_home / "music" / name).read_bytes() == (py_home / "music" / name).read_bytes(), name
    music.reset_memory_cache()
    monkeypatch.setenv("BAKIN_HOME", str(rs_home))
    assert music.plays()["c|Uno.flac"]["n"] == 2  # Python reads what Rust wrote


def test_live_player_state_same_bytes(probe, tmp_path):
    for raw in make_music_fixtures.STATES:
        music.save_state(raw)
        probe("state-save", tmp_path, stdin=json.dumps(raw).encode())
        assert (tmp_path / "music" / "player.json").read_bytes() == (home() / "music" / "player.json").read_bytes()
        assert music.load_state() == music.clean_state(raw)


def test_live_playlists_rust_writes_python_reads(probe, monkeypatch):
    monkeypatch.setattr(music.time, "time", lambda: NOW)
    pl = music.playlist_save(None, "Viaje", "list", ids=["a", "b"])
    ops = [["add", pl["id"], ["c", "a"]], ["save", "", "Lo mejor", "smart",
                                          {"rules": [{"field": "plays", "op": "gte", "value": 3}]}, None, NOW],
           ["mirror", pl["id"], {"folder": "E:\\auto", "mode": "copy"}]]
    answers = probe("playlists", home(), _write(home() / "ops.json", ops))
    assert answers[0] == 1
    lists = {p["name"]: p for p in music.playlists()}
    assert lists["Viaje"]["ids"] == ["a", "b", "c"] and lists["Viaje"]["mirror"]["mode"] == "copy"
    smart = lists["Lo mejor"]
    assert smart["id"] == answers[1] and len(smart["id"]) == 10 and smart["kind"] == "smart"
    assert smart["rules"]["rules"][0]["value"] == 3.0 and "ids" not in smart and smart["created"] == NOW
    music.playlist_add(pl["id"], ["d"])  # and Python keeps writing the file Rust wrote
    assert probe("playlists", home(), _write(home() / "ops.json", [["remove", pl["id"], ["d"]]])) == [1]


def _library():
    """The corpus of make_music_fixtures as library items (what Service._lib_index lists)."""
    items = []
    for it in make_music_fixtures.songs_corpus():
        it = dict(it)
        for k in ("plays", "last_played"):
            it.pop(k)
        items.append({**it, "col": "c", "kind": "audio", "ext": it["name"].rsplit(".", 1)[-1] if "." in it["name"] else "",
                      "path": f"C:/m/{it['rel']}", "tags": ["rock"] if it["fav"] else [], "low_quality": it["codec"] == "mp3"})
    return items


@pytest.fixture
def svc(monkeypatch):
    s = service.Service()
    items = _library()
    monkeypatch.setattr(s, "_lib_index", lambda refresh=False: {"items": {"c": items}})
    monkeypatch.setattr(music.time, "time", lambda: NOW)
    for n, it in enumerate(items[:40]):
        for _ in range(n % 4):
            music.record_play(it["id"])
    return s, items


def test_live_views_overview_groups_and_stats(probe, svc, tmp_path):
    s, items = svc
    songs = _write(tmp_path / "songs.json", items)
    pl = music.playlist_save(None, "Viaje", "list", ids=[items[5]["id"], "gone|x", items[2]["id"]])
    smart = music.playlist_save(None, "Alfa", "smart", rules={"rules": [{"field": "artist", "op": "contains", "value": "b"}],
                                                              "sort": "artist", "limit": 30})
    views = [{"view": v} for v in ("songs", "top", "recent", "never", "favorites", "added")]
    views += [{"view": "artist", "value": "ARTIST"}, {"view": "album", "value": "álbum", "artist": "the band"},
              {"view": "playlist", "value": pl["id"]}, {"view": "playlist", "value": smart["id"]},
              {"view": "playlist", "value": "nope"}, {"view": "queue", "ids": [items[9]["id"], "x", items[1]["id"]]},
              {"view": "rules", "rules": make_music_fixtures.RULES[1]}]
    filters = [{}, {"q": "song"}, {"favorites": True, "sort": "title_desc"}, {"sort": "duration"}, {"sort": "artist"},
               {"tags": ["ROCK"], "sort": "old"}, {"low_quality": True, "sort": "bitrate_asc"}, {"sort": "name"}]
    for v in views:
        for f in filters:
            want = [i["id"] for i in s._query({**f, "music": v})]
            got = probe("view", home(), songs, _write(tmp_path / "f.json", {**f, "music": v}), NOW)
            assert got == want, (v, f)

    ov_py, ov_rs = s.music_overview(), probe("overview", home(), songs, NOW)
    mix_shape = lambda ov: {m["id"]: m["count"] for m in ov.pop("mixes")}  # noqa: E731
    assert mix_shape(ov_rs) == mix_shape(ov_py)  # same mixes and sizes; the songs drawn differ (C212)
    assert ov_rs == ov_py
    for by in ("artist", "album"):
        assert probe("groups", home(), songs, by, NOW) == s.music_groups(by)["groups"]
    log = [(it["id"], NOW - 86400 * (n % 9) - 3600 * n) for n, it in enumerate(items[:60])]
    (home() / "music" / "plays-log.jsonl").write_text("".join(json.dumps({"id": i, "at": at}) + "\n" for i, at in log),
                                                     encoding="utf-8")
    for span in ("week", "month", "year", "all"):
        assert probe("stats", home(), songs, span, NOW) == s.music_stats(span), span


def test_live_mixes_and_radio_have_pythons_shape(probe, svc, tmp_path):
    s, items = svc
    rust = probe("mixes", home(), _write(tmp_path / "songs.json", items), NOW)
    songs = s._query({"music": {"view": "songs"}})
    py = music.mixes(songs, NOW)
    assert [(m["id"], m["name"], m["desc"], len(m["ids"])) for m in rust] == \
           [(m["id"], m["name"], m["desc"], len(m["ids"])) for m in py]
    every = {i["id"] for i in items}
    assert all(set(m["ids"]) <= every and len(set(m["ids"])) == len(m["ids"]) for m in rust)
    radio = probe("view", home(), tmp_path / "songs.json",
                  _write(tmp_path / "f.json", {"music": {"view": "radio", "value": items[3]["id"]}}), NOW)
    py_radio = [i["id"] for i in s._query({"music": {"view": "radio", "value": items[3]["id"]}})]
    assert radio[0] == py_radio[0] == items[3]["id"] and len(radio) == len(py_radio)


def _audio_copies(dest: Path) -> list[Path]:
    dest.mkdir(parents=True, exist_ok=True)
    out = []
    for p in sorted(AUDIO.iterdir()):
        if p.suffix.lower() in (".mp3", ".opus", ".flac", ".m4a", ".ogg") and p.name != "notas.mp3":
            out.append(Path(shutil.copy(p, dest / p.name)))
    return out


JPEG = bytes([0xFF, 0xD8, 0xFF, 0xE0]) + b"fake jpeg" * 20


def test_live_tag_snapshots_match(probe, tmp_path):
    files = _audio_copies(tmp_path / "a")
    rust = probe("tags-snapshot", *files)
    for f in files:
        assert rust[str(f)] == audiotags.snapshot(f), f.name


def test_live_python_batch_undone_by_rust_and_back(probe, tmp_path):
    files = _audio_copies(tmp_path / "a")
    before = {f: (audiotags.snapshot(f), audiotags.cover(f)) for f in files}
    changes = [{"id": n, "path": str(f), "title": "Tití Me Preguntó", "artist": "米津玄師", "album": "",
                **({"cover": JPEG} if n % 2 else {})} for n, f in enumerate(files)]
    res = tagfix.apply(changes)
    assert res["done"] == list(range(len(files)))
    assert probe("tags-undo", home())["done"] == list(reversed(range(len(files))))  # Rust undoes Python's batch
    for f in files:
        assert (audiotags.snapshot(f), audiotags.cover(f)) == before[f], f.name
    assert tagfix.last_batch() is None  # the lines Rust rewrote say «undone» for Python

    # and Rust's batch, undone by Python
    rust_changes = [{"id": f.name, "path": str(f), "title": "Otro ñ", **({"cover": JPEG.hex()} if n % 2 == 0 else {})}
                    for n, f in enumerate(files)]
    res = probe("tags-apply", home(), _write(tmp_path / "ch.json", rust_changes), NOW)
    assert res["done"] == [f.name for f in files] and res["batch"]
    assert all(audiotags.snapshot(f)["title"] == "Otro ñ" for f in files)
    assert tagfix.last_batch() == {"batch": res["batch"], "at": NOW, "count": len(files)}
    assert tagfix.undo()["done"] == [f.name for f in reversed(files)]
    for f in files:
        assert (audiotags.snapshot(f), audiotags.cover(f)) == before[f], f.name


def _mirror_songs(lib: Path) -> list[dict]:
    lib.mkdir(parents=True, exist_ok=True)
    out = []
    for n, (rel, title, artist) in enumerate([("Ñandú.mp3", "Canción", "Él"), ("x/b.mp3", None, None),
                                             ("y/b.mp3", "Solo título", None), ("c.flac", "C", "Z")]):
        p = lib / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(bytes([65 + n]) * (100 + n))
        st = p.stat()
        out.append({"id": f"c|{rel}", "path": str(p), "name": p.name, "size": st.st_size, "mtime": int(st.st_mtime),
                    "title": title, "artist": artist, "duration": 215.7 if n == 0 else None})
    return out


def test_live_mirror_folders_both_ways(probe, tmp_path):
    lib = tmp_path / "Music"
    songs = _mirror_songs(lib)
    songs_json = _write(tmp_path / "songs.json", songs)
    py_dir, rs_dir = tmp_path / "py", tmp_path / "rs"
    mirror.apply(mirror.plan(songs, py_dir, forbidden=[lib]), py_dir, lambda ps: None)
    probe("mirror-sync", rs_dir, tmp_path / "bin", songs_json, "copy", 0, lib)

    # each side sees the other's folder as done
    rust_plan = probe("mirror-plan", py_dir, songs_json, "copy", 0, lib)
    assert not (rust_plan["copy"] or rust_plan["update"] or rust_plan["remove"] or rust_plan["m3u8_changed"])
    assert mirror.is_empty(mirror.plan(songs, rs_dir, forbidden=[lib]))
    # the same files and manifest (but for the time it was written)
    assert (rs_dir / "playlist.m3u8").read_bytes() == (py_dir / "playlist.m3u8").read_bytes()
    strip = lambda d: {k: v for k, v in json.loads((d / mirror.MANIFEST).read_text(encoding="utf-8")).items()  # noqa: E731
                       if k != "updated"}
    assert strip(rs_dir) == strip(py_dir)
    lines = lambda d: [l for l in (d / mirror.MANIFEST).read_text(encoding="utf-8").splitlines() if '"updated"' not in l]  # noqa: E731
    assert lines(rs_dir) == lines(py_dir)

    # removing: Rust plans what Python would, on a folder Python keeps
    rust_plan = probe("mirror-plan", py_dir, _write(tmp_path / "s2.json", songs[1:]), "copy", 0, lib)
    py_plan = mirror.plan(songs[1:], py_dir, forbidden=[lib])
    assert rust_plan["remove"] == py_plan["remove"] and rust_plan["first_removal"] == py_plan["first_removal"] is True
    res = probe("mirror-sync", py_dir, tmp_path / "bin", tmp_path / "s2.json", "copy", 0, lib)
    assert res["result"]["removed"] == 1 and (tmp_path / "bin" / "Ñandú.mp3").exists()
    assert mirror.read_manifest(py_dir)["removals"] == 1 and not mirror.first_removal(py_dir)
    assert mirror.is_empty(mirror.plan(songs[1:], py_dir, forbidden=[lib]))


def test_live_texts_are_the_pages(probe):
    js = (DESKTOP / "ui" / "i18n" / "en.js").read_text(encoding="utf-8")
    en = json.loads(js[js.index("{"):js.rindex("}") + 1])
    for es in ("Abrir Bakin", "Ya escuchaste todo", "Copia guardada: {path}", "texto sin traducir"):
        assert probe("tr", "en", es) == en.get(es, es)
        assert probe("tr", "es", es) == es
    assert probe("tr", "en", "hoy quedan {left}", "left=3") == "3 left today"
