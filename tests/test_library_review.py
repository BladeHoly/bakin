"""The review of the native app on the user's real library (2026-12-07), engine side: the same
rules as bakin-core (ids::walk, music::views::Albums), so both list the same library.

QA C911 (half-downloaded files), C914 and C921 (compilations), C920 (a music folder's sidecars) and C970
(Imágenes never shows a music folder's pictures).
"""

from bakin import library, music


def test_half_downloads_and_sidecars_stay_out(tmp_path):
    m = tmp_path / "Music"
    (m / "fotos").mkdir(parents=True)
    files = {
        "Boyeboy - Love.m4a": b"audio",
        "Boyeboy - Love.opus": b"",          # 0 bytes: never got its data
        "Boyeboy - Love.temp.m4a": b"x",     # yt-dlp stopped while converting
        "Heresy.temp.opus": b"",
        "NCS - Song [abc].opus": b"audio",
        "NCS - Song [abc].webp": b"thumb",   # the song's thumbnail
        "cover.png": b"art",
        "Folder.JPG": b"art",
        "NCS - Song [abc].lrc": b"[00:01]x",
        "Bakin.lnk": b"lnk",
        "playa.jpg": b"photo",               # a photo the user saved here
        "notas.txt": b"",
    }
    for name, data in files.items():
        (m / name).write_bytes(data)
    (m / "fotos" / "cover.png").write_bytes(b"photo")  # no songs there: the user's
    col = library.Collection(id="dir:x", kind="folder", name="Music", root=m)
    names = sorted(it["rel"] for it in library.scan(col))
    # the pictures are a matter of the folder (C970): listed here, kept out of a music folder
    assert names == ["Boyeboy - Love.m4a", "Folder.JPG", "NCS - Song [abc].opus", "NCS - Song [abc].webp", "cover.png",
                     "fotos/cover.png", "notas.txt", "playa.jpg"]
    songs_only = sorted(it["rel"] for it in library.scan(col, "all"))
    assert songs_only == ["Boyeboy - Love.m4a", "NCS - Song [abc].opus"]
    # mostly pictures, so by what it holds it's Imágenes'; a music subfolder keeps its songs only
    assert len(library.scan(col, "content")) == 8
    assert sorted(it["rel"] for it in library.scan(col, ["fotos"])) == [n for n in names if n != "fotos/cover.png"]


def test_compilations_are_one_album_and_collaborations_stay_the_artists():
    def s(n, artist, album):
        return {"id": str(n), "artist": artist, "album": album}
    wire = "...and all the pieces matter"
    songs = [s(0, "Tom Waits", wire), s(1, "Steve Earle", "… and all the pieces matter"), s(2, "Paul Weller", wire),
             s(3, "Pablo", wire), s(4, "Kanye West", "808s & Heartbreak"), s(5, "Kanye West, Kid Cudi", "808s & Heartbreak"),
             s(6, "Kanye West feat. Mr Hudson", "808s & heartbreak"), s(7, "Queen", "Greatest Hits"),
             s(8, "ABBA", "Greatest Hits"), s(9, "Nadie", "")]
    albums = music.Albums(songs)
    keys = {albums.key(x) for x in songs}
    assert keys == {("andallthepiecesmatter", ""), ("808sheartbreak", "kanye west"), ("greatesthits", "queen"),
                    ("greatesthits", "abba"), None}
    assert albums.is_various("… And All The Pieces Matter") and not albums.is_various("Greatest Hits")
    assert [x["id"] for x in songs if music.in_album(x, "808S & HEARTBREAK", "Kanye West")] == ["4", "5", "6"]
    assert len([x for x in songs if music.in_album(x, wire, "")]) == 4


def test_compilations_need_a_folder_or_a_various_artists_tag():
    """QA C921: an album name alone doesn't make a compilation (bakin-core's twin test has the same songs)."""
    def s(n, d, artist, album, album_artist=""):
        return {"id": f"{d}/{n}", "path": "D:\\Música\\" + d.replace("/", "\\") + f"\\{n}.opus", "artist": artist,
                "album": album, "album_artist": album_artist}
    songs = [s(0, "Queen/Greatest Hits", "Queen", "Greatest Hits"), s(1, "Queen/Greatest Hits", "Queen", "Greatest Hits"),
             s(2, "ABBA/Greatest Hits", "ABBA", "Greatest Hits"), s(3, "Eagles", "Eagles", "Greatest Hits"),
             s(4, "The Wire", "Tom Waits", "...and all the pieces matter"),
             s(5, "The Wire", "Steve Earle", "… and all the pieces matter"),
             s(6, "The Wire", "Paul Weller", "...and all the pieces matter"),
             s(7, "Now/CD1", "Uno", "Now 99", "Various Artists"), s(8, "Now/CD2", "Dos", "Now 99", "VARIOS ARTISTAS"),
             s(9, "Live", "A", "Live"), s(10, "Live", "B", "Live"), s(11, "Live", "C", "Live"),
             s(12, "Queen/Live", "Queen", "Live"),
             s(13, "Kanye", "Kanye West", "808s"), s(14, "Kanye", "Kanye West feat. Mr Hudson", "808s"),
             s(15, "Kanye", "Kanye West, Kid Cudi", "808s")]
    albums = music.Albums(songs)
    cards = {}
    for x in songs:
        cards.setdefault(albums.key(x), []).append(x["id"].rsplit("/", 1)[1])
    assert cards == {
        ("greatesthits", "queen"): ["0", "1"], ("greatesthits", "abba"): ["2"], ("greatesthits", "eagles"): ["3"],
        ("andallthepiecesmatter", ""): ["4", "5", "6"], ("now99", ""): ["7", "8"],
        ("live", ""): ["9", "10", "11"], ("live", "queen"): ["12"], ("808s", "kanye west"): ["13", "14", "15"]}
    assert albums.is_various("Live") and not albums.is_various("Greatest Hits")
    # the compilation's card opens its own songs, never Queen's «Live» from another folder
    assert [x["id"] for x in songs if albums.contains(x, "LIVE", "")] == ["Live/9", "Live/10", "Live/11"]
    assert [x["id"] for x in songs if albums.contains(x, "Live", "Queen")] == ["Queen/Live/12"]
    assert music.folder_of(r"D:\Música\The Wire\4.opus") == music.folder_of("d:/música/the wire/5.opus")
    assert music.is_various_artist(" Various Artists ") and not music.is_various_artist("Various Hits")


def test_artists_sort_under_their_letters():
    """QA C927: «(Hi-DRIVERS)», «*namirin», «… And Justice» sort under their letters (bakin-core's twin)."""
    names = ["(Hi-DRIVERS)", "*namirin", "-Prey", "… And Justice", "Zoe", "ABBA", "50 Cent", "¿?"]
    assert sorted(names, key=lambda n: (music.sort_name(n), n.casefold())) == [
        "50 Cent", "ABBA", "… And Justice", "(Hi-DRIVERS)", "*namirin", "-Prey", "Zoe", "¿?"]
