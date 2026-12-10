"""bakin-catalog (PLAN-1.0 B4): the native app's engine, only the catalogue. On a recorded catalogue
(tests/fixtures/catalog, read as BAKIN_NET_FIXTURES): never the network.

What the user wants from «Buscar música»: find a song, an album, an artist or a playlist, see what
they already have, tick many and queue them. The cases around it: nothing found, a typo, the same
song from many sources, a slow or blocked site, many at once."""

import json
import os
import subprocess
import sys
import time
from pathlib import Path

import pytest

from bakin import catalog, catalog_engine, service, tools, ytmusic

FIXTURES = Path(__file__).parent / "fixtures" / "catalog"
ROOT = Path(__file__).resolve().parents[1]


@pytest.fixture
def recorded(monkeypatch):
    monkeypatch.delenv("BAKIN_FAKE_YTMUSIC", raising=False)
    monkeypatch.setenv("BAKIN_NET_FIXTURES", str(FIXTURES))
    ytmusic.reset()
    yield
    ytmusic.reset()


def calls() -> int:
    return ytmusic._client.calls if ytmusic._client is not None else 0


# ------------------------------------------------------------------ the engine itself

def test_the_engine_answers_only_the_catalogue():
    assert catalog_engine.METHODS == {"catalog_search", "catalog_page", "catalog_links",
                                      "spotify_resolve", "spotify_cancel", "read_text_file"}
    for m in catalog_engine.METHODS:
        assert callable(getattr(catalog.Catalog, m))


def test_the_engine_needs_no_pillow_mutagen_cryptography_nor_the_old_service():
    code = ("import sys, bakin.catalog_engine; "
            "bad = sorted({m.split('.')[0] for m in sys.modules} & {'PIL', 'mutagen', 'cryptography'}); "
            "bad += [m for m in sys.modules if m in ('bakin.service', 'bakin.migrate', 'bakin.mediadl', 'bakin.library')]; "
            "print(bad)")
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, cwd=ROOT, check=True)
    assert out.stdout.strip() == "[]"


def engine(*requests_, env=None, home=None):
    """Runs `python -m bakin.catalog_engine` with these requests; its answers by id, and its events."""
    e = {**os.environ, "BAKIN_NET_FIXTURES": str(FIXTURES), **(env or {})}
    e.pop("BAKIN_FAKE_YTMUSIC", None)
    if home:
        e["BAKIN_HOME"] = str(home)
    text = "".join(json.dumps(r) + "\n" for r in requests_)
    out = subprocess.run([sys.executable, "-X", "utf8", "-m", "bakin.catalog_engine"], input=text, capture_output=True,
                         text=True, encoding="utf-8", cwd=ROOT, env=e, timeout=60)
    lines = [json.loads(x) for x in out.stdout.splitlines() if x.strip()]
    assert lines and lines[0].get("ready") and lines[0].get("engine") == "catalog", out.stderr
    return {m["id"]: m for m in lines if "id" in m}, [m["event"] for m in lines if "event" in m]


def test_protocol_and_unknown_methods(tmp_path):
    got, _ = engine({"id": 1, "method": "start", "params": {}}, {"id": 2, "method": "catalog_search", "params": {"q": "luna clara"}},
                    {"id": 3, "method": "catalog_search", "params": {"nope": 1}}, home=tmp_path)
    assert "unknown method" in got[1]["error"]
    assert got[2]["result"]["ok"] and got[2]["result"]["items"][0]["id"] == "aaaaaaaaaa1"
    assert "bad arguments" in got[3]["error"]


# ------------------------------------------------------- the same answers as the old engine

CASES = [("luna clara", k) for k in ytmusic.KINDS] + [("luna clrara", "songs"), ("zzqx nada", "albums")]


@pytest.mark.parametrize("q,kind", CASES)
def test_search_matches_the_old_engine(recorded, monkeypatch, tmp_path, q, kind):
    monkeypatch.setattr(tools, "missing", lambda required=None: [])
    monkeypatch.setattr(service.Service, "_ensure_worker", lambda self: None)
    monkeypatch.setattr(service.Service, "_have_ids", lambda self: set())
    old = service.Service().catalog_search(q, kind)
    ytmusic.reset()
    new = catalog.Catalog().catalog_search(q, kind, 100)
    for c in old.get("items", []):
        assert c.pop("have", False) is False
    assert new == old


@pytest.mark.parametrize("kind,iid", [("artist", "UC_luna"), ("album", "MPREb_faro"), ("playlist", "PL_mareas")])
def test_pages_match_the_old_engine(recorded, monkeypatch, kind, iid):
    monkeypatch.setattr(tools, "missing", lambda required=None: [])
    monkeypatch.setattr(service.Service, "_ensure_worker", lambda self: None)
    monkeypatch.setattr(service.Service, "_have_ids", lambda self: set())
    old = service.Service().catalog_page(kind, iid)
    ytmusic.reset()
    new = catalog.Catalog().catalog_page(kind, iid)
    for c in old["page"].get("songs", []) + old["page"].get("tracks", []):
        c.pop("have", None)
    assert new == old and new["ok"]


def test_the_engine_process_answers_like_in_process(tmp_path, recorded):
    got, _ = engine(*[{"id": n, "method": "catalog_search", "params": {"q": q, "kind": k, "hourly": 100}} for n, (q, k) in enumerate(CASES)],
                    home=tmp_path / "proc")
    for n, (q, k) in enumerate(CASES):
        ytmusic.reset()
        assert got[n]["result"] == catalog.search(q, k, 100), (q, k)


# ------------------------------------------------------------------ the specifics

def test_a_search_finds_each_kind(recorded):
    c = catalog.Catalog()
    songs = c.catalog_search("luna clara")["items"]
    assert [s["id"] for s in songs] == ["aaaaaaaaaa1", "aaaaaaaaaa2", "aaaaaaaaaa3", "aaaaaaaaaa4"]
    assert songs[0]["official"] and songs[0]["thumb"].endswith("=w300-h300-l90-rj") and songs[3]["available"] is False
    assert songs[3]["artist"] == "Luna Clara, Coro Norte"
    albums = c.catalog_search("luna clara", "albums")["items"]
    assert [(a["id"], a["playlist"]) for a in albums] == [("MPREb_faro", "OLAK5uy_faro"), ("MPREb_sinlista", "")]
    assert c.catalog_search("luna clara", "artists")["items"][0]["id"] == "UC_luna"
    assert c.catalog_search("luna clara", "playlists")["items"][0]["id"] == "PL_mareas"


def test_nothing_found_says_what_to_try(recorded):
    c = catalog.Catalog()
    r = c.catalog_search("zzqx nada")
    assert r["ok"] and r["items"] == [] and r["hint"] == "Nada con esas palabras."
    assert "Temas" in c.catalog_search("zzqx nada", "albums")["hint"]
    assert "enlace" in catalog.empty_hint("https://music.youtube.com/watch?v=x", "songs")
    assert "menos" in catalog.empty_hint("una dos tres cuatro cinco seis siete", "songs")
    asked = calls()
    assert c.catalog_search("   ") == {"ok": True, "items": []} and calls() == asked  # nothing asked


def test_a_typo_finds_what_youtube_corrects(recorded):
    """YouTube Music corrects the spelling itself (ignore_spelling=False): the typo's answer is
    the right words' first result, with nothing asked twice."""
    c = catalog.Catalog()
    assert c.catalog_search("Luna  CLRARA")["items"][0]["id"] == "aaaaaaaaaa1"
    c.catalog_search("luna clrara")
    assert calls() == 1  # the same words (case and spaces aside): from the cache


def test_the_same_song_from_many_sources_is_marked_never_hidden(recorded):
    songs = catalog.Catalog().catalog_search("luna clara")["items"]
    by = {s["id"]: s for s in songs}
    assert len(songs) == 4                                   # every source is still there
    assert by["aaaaaaaaaa2"]["same_as"] == "aaaaaaaaaa1"     # the video: the album's audio is preferred
    assert "same_as" not in by["aaaaaaaaaa1"]
    assert "same_as" not in by["aaaaaaaaaa3"]                # a live version is another song
    assert "same_as" not in by["aaaaaaaaaa4"]


def test_mark_same_prefers_the_official_audio_and_minds_the_length():
    cards = [{"kind": "song", "id": "v", "title": "Tema (Video Oficial)", "artist": "A", "duration": 200, "official": False},
             {"kind": "song", "id": "o", "title": "Tema", "artist": "A", "duration": 201, "official": True},
             {"kind": "song", "id": "x", "title": "Tema", "artist": "A", "duration": 320, "official": False},
             {"kind": "song", "id": "b", "title": "Tema", "artist": "B", "duration": 200, "official": False}]
    ytmusic.mark_same(cards)
    assert [c.get("same_as") for c in cards] == ["o", None, None, None]  # 2 min longer: an extended cut


def test_youtubes_429_stops_the_catalogue_for_an_hour_even_after_the_engine_leaves(recorded):
    c = catalog.Catalog()
    r = c.catalog_search("bloqueo")
    assert not r["ok"] and r["blocked"] and r["until"] > time.time() + 3500 and "esperar" in r["error"]
    asked = calls()
    assert c.catalog_search("luna clara")["blocked"] and calls() == asked  # nothing asked while paused
    ytmusic.reset()  # the engine left after a minute; a new one starts
    r = catalog.Catalog().catalog_search("luna clara")
    assert r["blocked"] and calls() == 0  # it remembers YouTube's «wait»: no request at all


def test_a_bot_check_is_a_stop_too(recorded):
    r = catalog.Catalog().catalog_search("robot")
    assert r["blocked"] and "esperar" in r["error"]


def test_a_stop_survives_a_new_engine_process(tmp_path):
    got, _ = engine({"id": 1, "method": "catalog_search", "params": {"q": "bloqueo"}}, home=tmp_path)
    assert got[1]["result"]["blocked"]
    got, _ = engine({"id": 1, "method": "catalog_search", "params": {"q": "luna clara"}}, home=tmp_path)
    assert got[1]["result"]["blocked"] and not got[1]["result"]["ok"]


def test_slow_and_offline_are_said_plainly_and_do_not_pause(recorded):
    c = catalog.Catalog()
    slow = c.catalog_search("lento")
    assert not slow["ok"] and "tardando" in slow["error"] and "blocked" not in slow
    off = c.catalog_search("sin red")
    assert "conectar" in off["error"] and "blocked" not in off
    assert c.catalog_search("luna clara")["ok"]  # the catalogue keeps working


def test_the_hourly_budget_comes_with_the_call(recorded):
    c = catalog.Catalog()
    assert c.catalog_search("luna clara", "songs", hourly=2)["ok"]
    assert c.catalog_search("luna clara", "albums", hourly=2)["ok"]
    r = c.catalog_search("luna clara", "artists", hourly=2)
    assert r["blocked"] and "2 búsquedas por hora" in r["error"]
    assert c.catalog_search("luna clara", "artists", hourly=0)["ok"]  # 0 = no limit
    assert catalog.hourly_of("5000") == 1000 and catalog.hourly_of("x") == ytmusic.HOURLY


def test_answers_are_kept_on_disk_like_in_memory(recorded):
    catalog.Catalog().catalog_search("luna clara")
    catalog.Catalog().catalog_page("album", "MPREb_faro")
    ytmusic.reset()  # a new engine: memory gone
    assert catalog.Catalog().catalog_search("luna clara")["items"][0]["id"] == "aaaaaaaaaa1"
    assert catalog.Catalog().catalog_page("album", "MPREb_faro")["page"]["title"] == "Faro"
    assert calls() == 0  # both from disk


def test_the_disk_cache_expires_and_stays_small(recorded, monkeypatch):
    catalog.Catalog().catalog_search("luna clara")
    ytmusic.reset()
    real = time.time
    monkeypatch.setattr(time, "time", lambda: real() + ytmusic.SEARCH_TTL + 1)
    catalog.Catalog().catalog_search("luna clara")
    assert calls() == 1  # 10 minutes later a search is asked again
    monkeypatch.setattr(ytmusic, "CACHE_MAX", 3)
    for q in ("a", "b", "c", "d"):
        catalog.Catalog().catalog_search(q)
    assert len(list(ytmusic._cache_dir().glob("*.json"))) <= 3


def test_many_at_once_queue_once_each(recorded):
    items = [{"kind": "song", "id": "aaaaaaaaaa1"}, {"kind": "song", "id": "aaaaaaaaaa1"},
             {"kind": "song", "id": "aaaaaaaaaa2", "same_as": "aaaaaaaaaa1"},
             {"kind": "album", "id": "MPREb_faro", "playlist": "OLAK5uy_faro"},
             {"kind": "album", "id": "MPREb_sinlista"},  # its list's id costs one request
             {"kind": "playlist", "id": "PL_mareas"}, {"kind": "artist", "id": "UC_luna"}]
    r = catalog.Catalog().catalog_links(items)
    assert [x["url"] for x in r["links"]] == [
        "https://music.youtube.com/watch?v=aaaaaaaaaa1", "https://music.youtube.com/watch?v=aaaaaaaaaa2",
        "https://music.youtube.com/playlist?list=OLAK5uy_faro", "https://music.youtube.com/playlist?list=OLAK5uy_bruma",
        "https://music.youtube.com/playlist?list=PL_mareas"]
    assert r["repeated"] == 1 and r["versions"] == 1 and r["ok"] and not r["failed"] and not r["many"]
    many = catalog.links([{"kind": "song", "id": f"s{n:010d}"} for n in range(catalog.MANY + 1)])
    assert many["many"] and len(many["links"]) == catalog.MANY + 1  # said, never refused


def test_a_stop_in_the_middle_keeps_what_was_found(recorded, monkeypatch):
    monkeypatch.setattr(ytmusic, "_paused_until", 0.0)
    items = [{"kind": "song", "id": "aaaaaaaaaa1"}, {"kind": "album", "id": "MPREb_sinlista"},
             {"kind": "song", "id": "aaaaaaaaaa4"}]
    catalog.Catalog().catalog_search("bloqueo")  # YouTube says «wait»
    r = catalog.Catalog().catalog_links(items)
    assert [x["url"] for x in r["links"]] == ["https://music.youtube.com/watch?v=aaaaaaaaaa1"]
    assert r["stopped"] and len(r["failed"]) == 2  # the album and everything after: not asked


def test_spotify_list_from_recorded_pages(recorded):
    events = []
    c = catalog.Catalog(push=events.append)
    r = c.spotify_resolve("https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy", hourly=0)
    assert r["ok"] and r["count"] == 2 and r["name"] == "Disco de prueba"
    for _ in range(100):
        if any(e["kind"] == "sp_done" for e in events):
            break
        time.sleep(0.05)
    tracks = [e for e in events if e["kind"] == "sp_track"]
    assert [e["verdict"] for e in tracks] == ["sure", "doubt"]  # a remix found as the plain song: asked, never taken
    assert tracks[0]["match"]["id"] == "bbbbbbbbbb1" and tracks[0]["match"]["have"] is False
    assert not c.busy()
    assert "conectar" in c.spotify_resolve("https://open.spotify.com/album/0000000000000000000000")["error"]


def test_a_test_copy_never_goes_online(monkeypatch):
    monkeypatch.delenv("BAKIN_FAKE_YTMUSIC", raising=False)
    monkeypatch.delenv("BAKIN_NET_FIXTURES", raising=False)
    ytmusic.reset()
    try:
        r = catalog.Catalog().catalog_search("luna clara")
        assert not r["ok"] and "conectar" in r["error"]
    finally:
        ytmusic.reset()


def test_the_csv_reader_is_the_same_for_both_engines(tmp_path):
    g = tmp_path / "x.csv"
    g.write_text("Track Name,Artist Name(s)\nA,B\n", encoding="utf-8")
    assert catalog.Catalog.read_text_file(str(g), picked=True) == service.Service.read_text_file(str(g), picked=True)
    assert not catalog.Catalog.read_text_file(str(g))["ok"]  # not picked, not in the user's folders


def _blocks(name: str) -> dict[str, set[str]]:
    """{package: {pin line, its hashes}} of a requirements file."""
    import re
    text = (ROOT / "packaging" / name).read_text(encoding="utf-8")
    out = {}
    for block in re.split(r"(?m)^(?=[A-Za-z0-9])", text):
        m = re.match(r"([A-Za-z0-9_.-]+)==(\S+)", block)
        if m:
            out[m.group(1)] = {m.group(2)} | set(re.findall(r"--hash=(sha256:[0-9a-f]+)", block))
    return out


def test_the_frozen_catalog_ships_the_engines_pins_minus_the_gpl_and_pillow():
    cat, eng = _blocks("requirements-catalog.txt"), _blocks("requirements-engine.txt")
    assert set(cat) == {"certifi", "charset-normalizer", "idna", "requests", "urllib3", "ytmusicapi"}
    assert all(cat[k] == eng[k] and len(cat[k]) > 1 for k in cat)  # same version, same hashes


def test_the_old_engine_answers_the_native_calls_too(recorded, monkeypatch):
    """A native Bakin that finds only bakin-engine.exe (the fallback) gets the same answers."""
    from bakin import sidecar
    monkeypatch.setattr(tools, "missing", lambda required=None: [])
    monkeypatch.setattr(service.Service, "_ensure_worker", lambda self: None)
    assert catalog_engine.METHODS <= sidecar.METHODS
    items = [{"kind": "song", "id": "aaaaaaaaaa1"}, {"kind": "album", "id": "MPREb_sinlista"}]
    old = service.Service().catalog_links(items, hourly=0)
    ytmusic.reset()
    assert old == catalog.Catalog().catalog_links(items, hourly=0)
    assert service.Service().catalog_search("luna clara", "songs", hourly=0)["ok"]
