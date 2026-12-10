"""Builds the fixtures bakin-core's music cross-tests compare against (PLAN-1.0 U1).

What Python produces is the reference: `cargo test -p bakin-core --test music_parity` reads these
files and must get the same answers and bytes; tests/test_music_parity.py checks that Python
still produces them (a change on either side shows up).

    python tests/fixtures/music/make_music_fixtures.py

* plays/in → plays/out: plays.json, skips.json and their pending files after the last merge;
* playlists/: a playlists.json, a list of edits and the file Python writes after them;
* state.json: raw player states and what `clean_state` makes of them;
* text.json: `dupes.normalize`, `dupes.groups`, `tagclean.propose` and `music.apply_rules` /
  `sort_items` over a corpus of titles (no random order: Rust's generator isn't Python's).
"""

from __future__ import annotations

import json
import shutil
import sys
import tempfile
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "tests"))

PLAYS_IN = {
    "plays.json": '{"a": {"n": 2, "last": 1700000000.5}, "b": {"n": 1, "last": 0}, "bad": 3}',
    "plays-pending.jsonl": '{"id": "a", "at": 1700000100}\n{"id": "c|Ñandú 🎵.opus", "at": 1700000200.25}\n'
                           'not json\n{"id": "b", "at": ""}\n{"at": 5}\n{"id": "a", "at": 1600000000}\n',
    "skips.json": '{"x": {"n": 1, "last": 10}}',
    "skips-pending.jsonl": '{"id": "x", "at": 5}\n{"id": "y", "at": 7.5}\n{"id": "y"}\n',
}

PLAYLISTS_IN = {"playlists": [
    {"id": "abc", "kind": "list", "ids": ["s1", "s2", "s3"], "created": 1700000000.0, "name": "Viaje",
     "updated": 1700000000.0, "extra": {"k": [1, 2]}},
    {"id": "", "name": "sin id"},
    "junk",
    {"id": "sm1", "kind": "smart", "created": 1.5, "name": "Ñandú", "updated": 2.0,
     "rules": {"match": "all", "rules": [], "sort": "new", "limit": 0}},
    {"id": "old", "kind": "list", "ids": ["s2"], "created": 1, "name": "Vieja", "updated": 1},
]}
NOW = 1_800_000_000.25
PLAYLIST_OPS = [
    ["add", "abc", ["s4", "s1", "s4", "s5"]],
    ["remove", "abc", ["s2", "zz"]],
    ["rename", "s3", "s3b"],
    ["mirror", "sm1", {"folder": "E:\\auto", "mode": "copy", "remove_ok": False, "adopt": True}],
    ["save", "abc", "  Viaje largo  ", "list", None, None, NOW],
    ["save", "sm1", "Mejores", "smart", {"match": "any", "rules": [{"field": "plays", "op": "gte", "value": "3"},
                                                                    {"field": "artist", "op": "is", "value": " Daft "}],
                                         "sort": "title", "limit": "7"}, None, NOW],
    ["save", "abc", "Viaje", "list", None, ["s9", "s8"], NOW],
    ["delete", "old"],
    ["mirror", "sm1", None],
]

STATES = [
    None,
    {"ids": ["a|1", "a|2", "a|3", 7], "order": [2, 0, 1], "pos": 9, "time": -4, "volume": 3, "repeat": "loop",
     "speed": 9, "crossfade": 40, "shuffle": 1},
    {"ids": ["x", "y"], "order": [0, 0], "pos": "1", "time": 12.5, "volume": "0.5", "speed": 0.25,
     "muted": True, "source": "Mix del día ñ", "repeat": "one"},
    {"ids": ["only"], "time": 90000, "volume": 0, "speed": 2, "crossfade": 5.9},
]

TITLES = [
    "Song (Official Video)", "Song [4K] (Lyrics)", "Song - Remastered 2009", "Song (Remix)", "Song (Live)",
    "Song (Official Live Video)", "Song [Slowed + Reverb]", "Song - Sped Up", "Canción  de   AMOR!!",
    "Song feat. Somebody", "Song (feat. Somebody) [Remix]", "Song (Part 2)", "Song feat. X - Live",
    "Straße (Audio)", "ΣΊΣΥΦΟΣ", "Ünïcödé — Tëst (Video Oficial)", "夜に駆ける", "Song ft. B - Official Audio",
    "", "  ", "(Official Video)", "Song (Taylor's Version)", "Song - 2011 Remaster", "Song (En Vivo)",
]
ARTISTS = ["Artist", "Artist, B", "Artist & B", "Artist feat. B", "Artist - Topic", "Beyoncé", "", "The Band"]
NAMES = [
    "Bad Bunny - Tití Me Preguntó (Official Video) [dQw4w9WgXcQ].opus", "Artist - Song [Unreleased1].opus",
    "Artist - Song [Instrumentl].opus", "AC⧸DC - Back In Black [dQw4w9WgXcQ].opus", "01 - Intro.flac",
    "Song Title | Artist Name [dQw4w9WgXcQ].opus", "QUEEN - BOHEMIAN RHAPSODY (OFFICIAL VIDEO) [dQw4w9WgXcQ].opus",
    "YOASOBI「夜に駆ける」 Official Music Video [dQw4w9WgXcQ].opus", "Despacito (Remix) - Luis Fonsi [dQw4w9WgXcQ].opus",
    "Artist feat. Guest - Song [dQw4w9WgXcQ].opus", "Calvin Harris ft. Rihanna - This Is What You Came For.opus",
    "ROCKY II - EYE OF THE TIGER [dQw4w9WgXcQ].opus", "x.opus", "",
]


def songs_corpus() -> list[dict]:
    """Items for dupes and the rules: titles × artists, durations close and apart, codecs."""
    out = []
    codecs = ["opus", "mp3", "aac", "flac", "vorbis", "wma"]
    for i, t in enumerate(TITLES):
        for j, a in enumerate(ARTISTS):
            n = len(out)
            out.append({"id": f"s{n}", "name": f"{a} - {t}.{codecs[n % 6]}" if (i + j) % 3 else NAMES[n % len(NAMES)],
                        "title": t if j % 4 else "", "artist": a, "album": "Álbum" if n % 2 else "",
                        "duration": None if n % 11 == 0 else 200 + (n % 4) * 0.9, "codec": codecs[n % 6],
                        "lossless": codecs[n % 6] == "flac", "bitrate": 100 + n % 7 * 30, "size": 1000 + n,
                        "mtime": 5000 - n, "fav": n % 5 == 0, "plays": n % 6, "last_played": 0 if n % 3 else 1_700_000_000 + n,
                        "date": 1_600_000_000 + (n % 9) * 86400, "rel": f"{n:03}.opus"})
    return out


RULES = [
    {"match": "all", "rules": [{"field": "artist", "op": "contains", "value": "artist"}], "sort": "plays"},
    {"match": "any", "rules": [{"field": "fav", "op": "is", "value": True}, {"field": "minutes", "op": "gte", "value": 3.4}],
     "sort": "title", "limit": 10},
    {"rules": [{"field": "played_days", "op": "not_within", "value": 30}, {"field": "codec", "op": "is", "value": "OPUS"}],
     "sort": "last_played"},
    {"rules": [{"field": "added_days", "op": "within", "value": 3}, {"field": "title", "op": "not_contains", "value": "song"}],
     "sort": "artist"},
    {"rules": [{"field": "bitrate", "op": "lte", "value": "160"}, {"field": "plays", "op": "gte", "value": 2}], "sort": "new"},
    {"rules": [{"field": "name", "op": "contains", "value": "ñ"}], "sort": "nope", "limit": -3},
]
RULES_NOW = 1_600_000_000 + 4 * 86400


def text_cases() -> dict:
    from bakin import dupes, music, tagclean
    import test_tagclean
    items = [dict(c[0]) for c in test_tagclean.CASES]
    items += [{"name": n} for n in NAMES]
    items += [{"name": "x.opus", "title": t, "artist": a, "album": t if k % 3 == 0 else "", "uploader": a if k % 2 else ""}
              for k, (t, a) in enumerate((t, a) for t in TITLES for a in ARTISTS)]
    corpus = songs_corpus()
    return {
        "normalize": [[t, dupes.normalize(t)] for t in TITLES + ARTISTS + NAMES],
        "main_artist": [[a, dupes.main_artist(a), music.main_artist(a)] for a in ARTISTS + TITLES],
        "dupes": {"items": corpus, "groups": dupes.groups(corpus)},
        "tagclean": [[it, tagclean.propose(it)] for it in items],
        "rules_now": RULES_NOW,
        "rules": [[r, [i["id"] for i in music.apply_rules(corpus, r, RULES_NOW)]] for r in RULES],
        "clean_rules": [[r, music.clean_rules(r)] for r in RULES],
    }


def run_plays(home: Path) -> None:
    """The last merge of the pending files, as Python's engine does it at start."""
    from bakin import music
    with mock.patch.dict("os.environ", {"BAKIN_HOME": str(home)}):
        music.reset_memory_cache()
        music.plays()
        music.skips()
        music.reset_memory_cache()


def run_playlists(home: Path) -> list:
    from bakin import music
    answers = []
    with mock.patch.dict("os.environ", {"BAKIN_HOME": str(home)}), mock.patch.object(music.time, "time", lambda: NOW):
        for op in PLAYLIST_OPS:
            kind, args = op[0], op[1:]
            if kind == "add":
                answers.append(music.playlist_add(*args))
            elif kind == "remove":
                answers.append(music.playlist_remove(*args))
            elif kind == "rename":
                answers.append(music.rename_ids(*args))
            elif kind == "mirror":
                answers.append(music.playlist_mirror(*args))
            elif kind == "delete":
                answers.append(music.playlist_delete(*args))
            else:
                pid, name, k, rules, ids, _now = args
                answers.append(music.playlist_save(pid or None, name, k, rules, ids)["id"])
    return answers


def write_in(folder: Path, files: dict) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    for name, text in files.items():
        (folder / name).write_text(text, encoding="utf-8")


def main() -> None:
    from bakin import music
    plays = HERE / "plays"
    shutil.rmtree(plays, ignore_errors=True)
    write_in(plays / "in", PLAYS_IN)
    with tempfile.TemporaryDirectory() as t:
        home = Path(t)
        shutil.copytree(plays / "in", home / "music")
        run_plays(home)
        shutil.copytree(home / "music", plays / "out")

    pl = HERE / "playlists"
    shutil.rmtree(pl, ignore_errors=True)
    pl.mkdir()
    (pl / "in.json").write_text(json.dumps(PLAYLISTS_IN, ensure_ascii=False), encoding="utf-8")
    (pl / "ops.json").write_text(json.dumps(PLAYLIST_OPS, ensure_ascii=False, indent=1), encoding="utf-8")
    with tempfile.TemporaryDirectory() as t:
        home = Path(t)
        (home / "music").mkdir()
        shutil.copy(pl / "in.json", home / "music" / "playlists.json")
        answers = run_playlists(home)
        shutil.copy(home / "music" / "playlists.json", pl / "out.json")
    (pl / "answers.json").write_text(json.dumps(answers), encoding="utf-8")

    (HERE / "state.json").write_text(
        json.dumps([[s, music.clean_state(s)] for s in STATES], ensure_ascii=False, indent=1), encoding="utf-8")
    (HERE / "text.json").write_text(json.dumps(text_cases(), ensure_ascii=False, indent=1), encoding="utf-8")
    print("music fixtures written to", HERE)


if __name__ == "__main__":
    main()
