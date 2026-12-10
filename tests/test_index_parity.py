"""PLAN-1.0 α3 (I1, I3, I4, I5, R41): bakin-core::index (Rust) and the engine list the same library.

On the same synthetic folders, the engine (`service.Service`) and bakin-core-probe `lib` give the
same items, ids, pages of 60, filters, sorts, overview and «Eliminadas»; what one side writes in
`.bakin-meta.json` (favourites, tags, deletions) the other reads (the meta stays the truth); and
both use the same fake Recycle Bin (BAKIN_FAKE_BIN), never the real one.
"""

import json
import os
import shutil
import struct
import time
from pathlib import Path

import pytest
from PIL import Image

from bakin import library, service
from conftest import jpeg_bytes
from test_core_parity import FIX, NOT_READ_BY_LOFTY, probe  # noqa: F401  (probe is a fixture)

# solid colours of Wallhaven's palette: the dominant colour can't differ between PIL and Rust
COLOURS = [(0x00, 0x66, 0xcc), (0xff, 0xff, 0xff), (0x99, 0x00, 0x00), (0x77, 0xcc, 0x33), (0x00, 0x00, 0x00)]
SHAPES = [(64, 48), (48, 64), (50, 50), (80, 45), (45, 80), (60, 61)]


def build(root: Path) -> tuple[Path, Path]:
    """A download folder (Wallhaven with 130 pictures, a music folder with the audio fixtures and
    a cover) and one of the user's folders with a bit of everything."""
    dl = root / "dl"
    wh = dl / "Wallhaven"
    (wh / "Populares").mkdir(parents=True)
    (wh / ".bakin-media.json").write_text('{"preset": "Wallhaven"}', encoding="utf-8")
    base = 1767225600
    for i in range(130):
        f = wh / "Populares" / f"w-{i:03d}.jpg"
        w, h = SHAPES[i % len(SHAPES)]
        Image.new("RGB", (w, h), COLOURS[i % len(COLOURS)]).save(f, "JPEG", quality=90)
        t = base + (i * 7) % 50  # ties on the date: the rel decides
        os.utime(f, (t, t))
    music = dl / "Música"
    music.mkdir()
    (music / ".bakin-media.json").write_text('{"preset": "Música"}', encoding="utf-8")
    for p in sorted((FIX / "audio").iterdir()):
        if p.suffix != ".json" and p.name not in NOT_READ_BY_LOFTY:
            shutil.copy(p, music / p.name)
    (music / "Perfecto.jpg").write_bytes(jpeg_bytes(30, 30))  # a cover: never a photo
    mine = root / "Mis cosas"
    (mine / "viaje" / "sub").mkdir(parents=True)
    (mine / "viaje" / "playa.png").write_bytes(jpeg_bytes(300, 200))
    Image.new("RGB", (2560, 1440), (0, 102, 204)).save(mine / "ancho.png")
    Image.new("RGB", (900, 900), (255, 255, 255)).save(mine / "cuadrada.png")
    Image.new("RGB", (40, 70), (0x99, 0, 0)).save(mine / "viaje" / "sub" / "alta.webp", "WEBP")
    (mine / "clip.mp4").write_bytes(b"\0" * 2000)
    (mine / "notas.pdf").write_bytes(b"%PDF")
    (mine / "Σ ñandú.txt").write_bytes(b"x")
    (mine / ".hidden").write_bytes(b"x")
    (mine / "baja.mp3.part").write_bytes(b"x")
    for n, p in enumerate(sorted(mine.rglob("*"))):
        if p.is_file():
            os.utime(p, (base + 100 + n, base + 100 + n))
    return dl, mine


FILTERS = [
    {}, {"kinds": ["image"]}, {"kinds": ["video", "other"]}, {"kinds": ["audio"], "sort": "title"},
    {"kinds": ["audio"], "sort": "artist_desc"}, {"kinds": ["audio"], "sort": "album"}, {"kinds": ["audio"], "sort": "duration"},
    {"kinds": ["audio"], "sort": "bitrate_asc"}, {"low_quality": True}, {"orient": "landscape"},
    {"orient": "portrait", "sort": "name"}, {"orient": "square"}, {"min_px": 60}, {"q": "zeta"}, {"q": "W-01"},
    {"collections": ["md:Wallhaven"], "sort": "old"}, {"sort": "size"}, {"sort": "name"},
    {"color": "0066cc"}, {"color": "#FFFFFF", "orient": "square"}, {"color": "990000"},
]


def _page(res: dict, home: Path) -> dict:
    """An items page with the thumbnail as its place in the cache (the same key on both sides)."""
    out = dict(res)
    out["items"] = []
    for it in res["items"]:
        it = dict(it)
        t = it.pop("thumb")
        it["thumb"] = Path(t).relative_to(home).as_posix() if t else ""
        out["items"].append(it)
    return out


def _overview(ov: dict) -> dict:
    ov = json.loads(json.dumps(ov))
    for c in ov["collections"]:
        c["cover"] = bool(c["cover"])  # each side's JPEG bytes differ; both have one or neither
        # Rust also says which file the cover is (the native window draws it from its own cache,
        # B13 C678): there exactly when there is a cover
        if "cover_item" in c:
            assert bool(c.pop("cover_item")) == c["cover"]
    return ov


@pytest.fixture()
def lib(tmp_path, monkeypatch, probe):  # noqa: F811
    dl, mine = build(tmp_path)
    py_home, rs_home = tmp_path / "py", tmp_path / "rs"
    monkeypatch.setenv("BAKIN_HOME", str(py_home))
    monkeypatch.setenv("BAKIN_FAKE_BIN", str(tmp_path / "$Recycle.Bin"))
    service.save_settings({**service.load_settings(), "out_dir": str(dl)})
    rs_home.mkdir()
    (rs_home / "ui-settings.json").write_text(json.dumps({"_v": 1, "out_dir": str(dl)}), encoding="utf-8")
    ops_file = tmp_path / "ops.json"

    def rust(*ops):
        ops_file.write_text(json.dumps(list(ops)), encoding="utf-8")
        return json.loads(probe("lib", rs_home, ops_file))

    return {"dl": dl, "mine": mine, "py": py_home, "rs": rs_home, "rust": rust}


def test_the_same_items_pages_filters_and_overview(lib):
    svc = service.Service()
    assert svc.library_add_folder(str(lib["mine"]))["ok"]
    rs_add, rs_ov = lib["rust"](["library_add_folder", {"path": str(lib["mine"])}], ["library_overview", {}])
    assert rs_add == {"ok": True, "id": library.folder_id(lib["mine"].resolve())}
    assert _overview(rs_ov) == _overview(svc.library_overview())
    # the folders file, byte for byte (both wrote it the same way)
    assert (lib["rs"] / "library-folders.json").read_bytes() == (lib["py"] / "library-folders.json").read_bytes()
    # the colours: the engine works them out in the background; the probe right away
    for _ in range(400):
        if not getattr(svc, "_colors_busy", False):
            break
        time.sleep(0.05)
    ops = [["measure_colors"]]
    want = []
    for f in FILTERS:
        total = svc.library_items(f, 0, 1)["total"]
        for offset in range(0, max(total, 1), 60):
            ops.append(["library_items", {"filters": f, "offset": offset, "limit": 60}])
            want.append(_page(svc.library_items(f, offset, 60), lib["py"]))
    got = [_page(r, lib["rs"]) for r in lib["rust"](*ops)[1:]]
    assert len(got) == len(want) >= len(FILTERS) + 4  # every filter, the long lists in pages of 60
    assert sum(len(w["items"]) for w in want) > 500 and any(w["items"][0].get("width") for w in want if w["items"])
    blue = next(w for (_, p), w in zip(ops[1:], want) if p["filters"] == {"color": "0066cc"})
    assert blue["total"] == 27 and "ancho.png" in [i["name"] for i in blue["items"]]  # 26 pictures + ancho
    for (_, p), g, w in zip(ops[1:], got, want):
        assert g == w, p
    assert sum(w["total"] for w in want[:1]) == 130 + 9 + 7  # pictures, songs, the user's files
    assert lib["rust"](["library_roots"])[0] == svc.library_roots()


def test_the_meta_written_by_one_side_is_read_by_the_other(lib):
    svc = service.Service()
    items = {i["name"]: i["id"] for i in svc.library_items({"collections": ["md:Wallhaven", "md:Música"]}, 0, 120)["items"]}
    a, b, c = items["w-001.jpg"], items["w-002.jpg"], items["Onda.wav"]
    # the engine writes; Rust reads
    svc.library_set_favorite([a, c], True)
    svc.library_tag([a, b], add=["Cosplay ", "rosa"])
    filters = [{"favorites": True}, {"tags": ["cosplay"]}, {"q": "rosa"}]
    rs = lib["rust"](*[["library_items", {"filters": f, "offset": 0, "limit": 60}] for f in filters], ["library_overview", {}])
    for f, r in zip(filters, rs):
        assert _page(r, lib["rs"])["items"] and [i["id"] for i in r["items"]] == [i["id"] for i in svc.library_items(f, 0, 60)["items"]]
    assert rs[-1]["tags"] == svc.library_overview()["tags"] == [{"name": "Cosplay", "count": 2}, {"name": "rosa", "count": 2}]
    # Rust writes; the engine reads (a fresh one: it keeps its index in memory)
    lib["rust"](["library_set_favorite", {"ids": [a], "value": False}], ["library_tag", {"ids": [b], "remove": ["ROSA"], "add": ["cosplay", "nuevo"]}])
    fresh = service.Service()
    assert [i["id"] for i in fresh.library_items({"favorites": True}, 0, 60)["items"]] == [c]
    assert next(i for i in fresh.library_items({}, 0, 120)["items"] if i["id"] == b)["tags"] == ["Cosplay", "nuevo"]
    # the meta file is the same bytes as if the engine had made the same changes
    meta = (lib["dl"] / "Wallhaven" / library.META_FILE).read_bytes()
    redo = service.Service()
    redo.library_set_favorite([a], False)
    redo.library_tag([b], add=["cosplay", "nuevo"], remove=["ROSA"])
    assert (lib["dl"] / "Wallhaven" / library.META_FILE).read_bytes() == meta


def test_deleted_restored_and_forgotten_across_sides(lib):
    svc = service.Service()
    every = {i["name"]: i for i in svc.library_items({}, 0, 120)["items"]}
    every.update({i["name"]: i for i in svc.library_items({}, 120, 120)["items"]})
    pic, song = every["w-005.jpg"], every["Zeta - Viejo [aaaaaaaaaaa].mp3"]
    # the engine deletes a picture: Rust lists it the same, from the same fake bin
    assert svc.library_delete([pic["id"]])["deleted"] == 1
    assert not Path(pic["path"]).exists()
    bin_root = Path(os.environ["BAKIN_FAKE_BIN"])
    assert len(list(bin_root.glob("*/$R*"))) == 1
    (rs_deleted,) = lib["rust"](["library_deleted", {}])
    assert rs_deleted == svc.library_deleted()
    # Rust deletes the song (it keeps its YouTube id) and restores the picture
    rs_del, rs_back = lib["rust"](["library_delete", {"ids": [song["id"]]}], ["library_restore", {"ids": [pic["id"]]}])
    assert rs_del["deleted"] == 1 and rs_back == {"ok": True, "restored": 1, "failed": [], "message": "1 restaurado."}
    assert Path(pic["path"]).is_file() and not Path(song["path"]).exists()
    fresh = service.Service()
    (gone,) = fresh.library_deleted()["items"]
    assert gone["id"] == song["id"] and gone["yt_id"] == "aaaaaaaaaaa" and gone["in_recycle_bin"]
    assert lib["rust"](["library_deleted", {}])[0] == fresh.library_deleted()
    # the engine restores it; Rust forgets nothing left
    assert fresh.library_restore([song["id"]])["restored"] == 1
    (rs_forget, rs_total) = lib["rust"](["library_forget", {"ids": [song["id"]]}], ["library_items", {"filters": {}, "offset": 0, "limit": 1}])
    assert rs_forget["changed"] == 0 and rs_total["total"] == service.Service().library_items({}, 0, 1)["total"]
    assert not list(bin_root.glob("*/$*"))


def test_the_cache_is_the_shells_and_answers_the_same(lib):
    svc = service.Service()
    want = svc.library_items({"kinds": ["audio"], "sort": "title"}, 0, 60)
    first = lib["rust"](["library_items", {"filters": {"kinds": ["audio"]}, "offset": 0, "limit": 1}], ["stats"])
    assert first[1]["facts_read"] + first[1]["facts_imported"] > 0
    again = lib["rust"](["open_cached"], ["library_items", {"filters": {"kinds": ["audio"], "sort": "title"}, "offset": 0, "limit": 60}], ["stats"])
    assert again[0] is True and again[2]["facts_read"] == 0
    assert _page(again[1], lib["rs"]) == _page(want, lib["py"])
    # its own file; the engine's caches are never written by it (R41)
    assert (lib["rs"] / "cache" / "library-index.json").is_file()
    assert not (lib["rs"] / "library" / "audio-tags.json").exists() and not (lib["rs"] / "imageinfo.json").exists()


# ------------------------------------------- the engine's side, no cargo needed

def test_a_file_put_back_by_hand_leaves_the_deleted_list(tmp_path, monkeypatch):
    """A file put back by hand is noticed by the engine's scan and leaves «Eliminadas» in the meta.
    (Until β B3, BAKIN_LIB=rust left the meta to the Tauri shell's index: that mode is gone.)"""
    root = tmp_path / "dl"
    wh = root / "Wallhaven"
    wh.mkdir(parents=True)
    (wh / ".bakin-media.json").write_text('{"preset": "Wallhaven"}', encoding="utf-8")
    (wh / "a.jpg").write_bytes(jpeg_bytes(20, 20))
    meta = {"schema": 1, "items": {}, "deleted": {"a.jpg": {"at": "2026-11-09T00:00:00Z"}}}
    (wh / library.META_FILE).write_text(json.dumps(meta), encoding="utf-8")
    service.save_settings({**service.load_settings(), "out_dir": str(root)})
    assert service.Service().library_items({}, 0, 10)["total"] == 1
    assert json.loads((wh / library.META_FILE).read_text(encoding="utf-8"))["deleted"] == {}


def test_the_fake_recycle_bin_round_trips_in_the_engine(tmp_path, monkeypatch):
    """BAKIN_FAKE_BIN: the engine's delete and restore use a folder in the bin's $I/$R format."""
    bin_root = tmp_path / "bin"
    monkeypatch.setenv("BAKIN_FAKE_BIN", str(bin_root))
    root = tmp_path / "dl"
    wh = root / "Wallhaven"
    wh.mkdir(parents=True)
    (wh / ".bakin-media.json").write_text('{"preset": "Wallhaven"}', encoding="utf-8")
    (wh / "a b.jpg").write_bytes(jpeg_bytes(20, 20))
    service.save_settings({**service.load_settings(), "out_dir": str(root)})
    svc = service.Service()
    (it,) = svc.library_items({}, 0, 10)["items"]
    assert svc.library_delete([it["id"]])["ok"]
    (info,) = bin_root.glob("*/$I*")
    version, size, _when, n = struct.unpack_from("<qqqi", info.read_bytes(), 0)
    assert (version, size) == (2, it["size"]) and library._read_info(info)[0] == it["path"]
    assert svc.library_deleted()["items"][0]["in_recycle_bin"] is True
    assert svc.library_restore([it["id"]])["restored"] == 1
    assert Path(it["path"]).is_file() and not list(bin_root.glob("*/$*"))


def test_redownload_queues_and_drops_the_entry(tmp_path, monkeypatch):
    """«Volver a bajar» queues the song again and drops it from «Eliminadas»."""
    from bakin import tools
    root = tmp_path / "dl"
    music = root / "Música"
    music.mkdir(parents=True)
    (music / ".bakin-media.json").write_text('{"preset": "Música"}', encoding="utf-8")
    meta = {"schema": 1, "items": {}, "deleted": {"t.opus": {"at": "2026-11-09T00:00:00Z", "path": str(music / "t.opus"),
                                                              "size": 3, "yt_id": "dQw4w9WgXcQ"}}}
    (music / library.META_FILE).write_text(json.dumps(meta), encoding="utf-8")
    service.save_settings({**service.load_settings(), "out_dir": str(root)})
    svc = service.Service()
    monkeypatch.setattr(tools, "missing", lambda: [])
    monkeypatch.setattr(svc, "_start_media", lambda url, opts, **kw: {"ok": True})
    monkeypatch.setattr(svc, "_push_queue", lambda: None)
    res = svc.library_redownload(["md:Música|t.opus"])
    assert res["queued"] == 1 and "done_ids" not in res
    assert json.loads((music / library.META_FILE).read_text(encoding="utf-8"))["deleted"] == {}


# ------------------------------------------- QA C970: Imágenes and the music folders

def test_imagenes_never_shows_the_music_folders_on_both_sides(tmp_path, monkeypatch, probe):  # noqa: F811
    r"""The user (α·6): a 3000×3000 picture in R:\Cosas\Music\<album>\Cover showed in Imágenes.
    A music preset's folder keeps only its songs on both sides, the counts are the lists, and a
    folder the user adds to Imágenes on purpose shows there whole (engine and bakin-core alike)."""
    dl = tmp_path / "dl"
    wh = dl / "Wallhaven"
    wh.mkdir(parents=True)
    (wh / ".bakin-media.json").write_text('{"preset": "Wallhaven"}', encoding="utf-8")
    Image.new("RGB", (64, 48), COLOURS[0]).save(wh / "w-1.jpg", "JPEG", quality=90)
    music = (tmp_path / "Cosas" / "Music").resolve()
    (music / "Album" / "Cover").mkdir(parents=True)
    song = next(p for p in sorted((FIX / "audio").iterdir()) if p.suffix == ".mp3" and p.name not in NOT_READ_BY_LOFTY)
    shutil.copy(song, music / "Album" / song.name)
    Image.new("RGB", (3000, 3000), COLOURS[2]).save(music / "Album" / "Cover" / "Front.jpg", "JPEG", quality=70)
    (music / "Album" / "clip.mp4").write_bytes(b"\0" * 2000)
    pics = (tmp_path / "Fotos").resolve()
    pics.mkdir()
    Image.new("RGB", (50, 50), COLOURS[1]).save(pics / "playa.png")
    py_home, rs_home = tmp_path / "py", tmp_path / "rs"
    presets = json.dumps({"presets": [{"id": "bimusic", "name": "Música", "folder": str(music), "mode": "audio"}]})
    for home in (py_home, rs_home):
        home.mkdir()
        (home / "media.json").write_text(presets, encoding="utf-8")
    monkeypatch.setenv("BAKIN_HOME", str(py_home))
    monkeypatch.setenv("BAKIN_FAKE_BIN", str(tmp_path / "$Recycle.Bin"))
    service.save_settings({**service.load_settings(), "out_dir": str(dl)})
    (rs_home / "ui-settings.json").write_text(json.dumps({"_v": 1, "out_dir": str(dl)}), encoding="utf-8")
    ops_file = tmp_path / "ops.json"

    def rust(*ops):
        ops_file.write_text(json.dumps(list(ops)), encoding="utf-8")
        return json.loads(probe("lib", rs_home, ops_file))

    todo = {"kinds": ["image", "video", "other"]}

    def both(add: dict) -> tuple:
        svc = service.Service()
        py_add = svc.library_add_folder(add["path"], add.get("space"))
        rs_add, rs_ov, rs_all, rs_songs = rust(["library_add_folder", add], ["library_overview", {}],
                                                ["library_items", {"filters": todo, "offset": 0, "limit": 60}],
                                                ["library_items", {"filters": {"kinds": ["audio"]}, "offset": 0, "limit": 60}])
        py_ov = svc.library_overview()
        assert rs_add == py_add
        assert _overview(rs_ov) == _overview(py_ov)
        assert _page(rs_all, rs_home) == _page(svc.library_items(todo, 0, 60), py_home)
        assert [i["id"] for i in rs_songs["items"]] == [i["id"] for i in svc.library_items({"kinds": ["audio"]}, 0, 60)["items"]]
        assert rs_all["total"] == rs_ov["photos"] == py_ov["photos"]  # Imágenes' «Todo» count is its list
        return py_ov, sorted(i["name"] for i in rs_all["items"]), rs_songs["total"]

    ov, names, songs = both({"path": str(pics), "space": "photos"})
    assert names == ["playa.png", "w-1.jpg"] and songs == 1
    m = next(c for c in ov["collections"] if c["path"].lower() == str(music).lower())
    assert (m["music"], m["photos"], m["count"]) == (True, False, 1)
    # added to Imágenes on purpose: whole there, and still in Música
    ov, names, songs = both({"path": str(music), "space": "photos"})
    assert names == ["Front.jpg", "clip.mp4", "playa.png", "w-1.jpg"] and songs == 1
    m = next(c for c in ov["collections"] if c["path"].lower() == str(music).lower())
    assert (m["music"], m["photos"]) == (True, True)
