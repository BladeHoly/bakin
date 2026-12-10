"""YouTube Music's catalogue, browsed like Wallhaven (PLAN 0.15.1): search, an artist's page, an
album's or a playlist's songs. Without an account (ytmusicapi), nothing is downloaded here: the
songs picked go to the queue as links, like any other.

Polite by default: a search only when asked (Enter), results kept 10 minutes and pages a day, the
covers on disk, at most `HOURLY` catalogue requests an hour (Configuración can lift it), and a
stop of an hour when YouTube says «too many requests» or asks if we're a bot.

The pause, the hour's requests and the answers are kept on disk (`cache/`), not only in memory:
the catalogue's engine (`bakin.catalog_engine`, PLAN-1.0 B4) leaves after a minute without calls,
and coming back must neither forget YouTube's «wait» nor ask again what it already answered.

A test copy (BAKIN_HOME) never goes online: it answers from a recorded catalogue
(`BAKIN_FAKE_YTMUSIC`, or `ytmusic.json` in `BAKIN_NET_FIXTURES`), and without one every request
fails as «no connection».
"""

from __future__ import annotations

import base64
import hashlib
import io
import json
import os
import threading
import time
from collections import deque
from pathlib import Path

from .paths import app_dir

KINDS = ("songs", "albums", "artists", "playlists")
SEARCH_TTL = 600
PAGE_TTL = 86400
HOURLY = 100
COOLDOWN = 3600
TIMEOUT = 15  # seconds per request: a slow site is said as one, not waited on for half a minute
CACHE_MAX = 200
THUMB_HOSTS = (".googleusercontent.com", ".ytimg.com", ".ggpht.com")


class CatalogError(Exception):
    """Something to show the user (Spanish)."""


class Busy(CatalogError):
    """YouTube asked us to slow down, or our own hourly limit: wait until `until`."""

    def __init__(self, message: str, until: float):
        super().__init__(message)
        self.until = until


_lock = threading.Lock()
_client = None
_cache: dict[tuple, tuple[float, object]] = {}
_calls: deque[float] = deque()
_paused_until = 0.0
_loaded = False  # the pause and the hour's requests read from disk (once per data folder)


def _test_copy() -> bool:
    return bool(os.environ.get("BAKIN_HOME"))


def recorded_file() -> Path | None:
    """The recorded catalogue a test copy answers from, if any (never outside a test copy)."""
    if not _test_copy():
        return None
    fake = os.environ.get("BAKIN_FAKE_YTMUSIC")
    if fake:
        return Path(fake)
    fx = os.environ.get("BAKIN_NET_FIXTURES")
    if fx and (Path(fx) / "ytmusic.json").is_file():
        return Path(fx) / "ytmusic.json"
    return None


class _Recorded:
    """A test copy's catalogue: answers from a saved JSON, never the network. Besides the plain
    `search`/`artist`/`album`/`playlist` answers it can hold answers per query (`queries`, the
    words as typed, case and spaces aside) and per id (`artists`, `albums`, `playlists`), and
    failures (`errors`: a query or an id → `"timeout"`, `"offline"` or the error's text, like
    «HTTP 429» or YouTube's «Sign in to confirm you're not a bot»)."""

    def __init__(self, path: str | Path):
        self.data = json.loads(Path(path).read_text(encoding="utf-8"))
        self.calls = 0

    def _ask(self, key: str) -> None:
        self.calls += 1
        err = (self.data.get("errors") or {}).get(key)
        if not err:
            return
        import requests
        if err == "timeout":
            raise requests.Timeout("recorded: the site did not answer in time")
        if err == "offline":
            raise requests.ConnectionError("recorded: no connection")
        raise Exception(err)

    def _one(self, many: str, one: str, key: str, default=None):
        self._ask(key)
        got = (self.data.get(many) or {}).get(key)
        if got is not None:
            return got
        if default is not None:
            return self.data.get(one, default)
        return self.data[one]

    def search(self, q, filter, limit, ignore_spelling):
        key = " ".join(str(q).split()).casefold()
        self._ask(key)
        per_query = (self.data.get("queries") or {}).get(key)
        if per_query is not None:
            return per_query.get(filter, [])
        return self.data.get("search", {}).get(filter, [])

    def get_artist(self, browse_id):
        return self._one("artists", "artist", browse_id)

    def get_album(self, browse_id):
        return self._one("albums", "album", browse_id)

    def get_playlist(self, playlist_id, limit):
        return self._one("playlists", "playlist", playlist_id, {"title": "", "tracks": []})


def _session():
    """requests' session for ytmusicapi: a shorter timeout than its 30 s; in a test copy, one that
    never connects (the same «no connection» the user would see)."""
    import requests

    if _test_copy():
        class NoNetwork(requests.Session):
            def request(self, *a, **kw):
                raise requests.ConnectionError("a test copy never goes online")
        return NoNetwork()
    s = requests.Session()
    real = s.request
    s.request = lambda *a, **kw: real(*a, **{"timeout": TIMEOUT, **kw})  # type: ignore[method-assign]
    return s


def _yt():
    global _client
    with _lock:
        if _client is None:
            recorded = recorded_file()
            if recorded is not None:
                _client = _Recorded(recorded)
            else:
                from ytmusicapi import YTMusic
                # in English: with language="es" its parsers find no results (1.12.3)
                _client = YTMusic(requests_session=_session())
        return _client


# ------------------------------------------------------- what survives the engine leaving

def _limits_file() -> Path:
    return app_dir() / "cache" / "catalog-limits.json"


def _cache_dir() -> Path:
    return app_dir() / "cache" / "catalog"


def _write_atomic(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


def _load_limits(now: float) -> None:
    """YouTube's pause and the hour's requests from the last engine (call with `_lock` held)."""
    global _loaded, _paused_until
    if _loaded:
        return
    _loaded = True
    try:
        d = json.loads(_limits_file().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return
    if not isinstance(d, dict):
        return
    try:
        _paused_until = max(_paused_until, min(float(d.get("paused_until") or 0), now + COOLDOWN))
    except (TypeError, ValueError):
        pass
    old = [t for t in d.get("calls") or [] if isinstance(t, (int, float)) and 0 <= now - t < 3600]
    merged = sorted(set(old) | set(_calls))
    _calls.clear()
    _calls.extend(merged)


def _save_limits() -> None:
    try:
        _write_atomic(_limits_file(), json.dumps({"paused_until": _paused_until, "calls": list(_calls)}))
    except OSError:
        pass  # a full or read-only disk: the limits still hold in memory


def _disk_name(key: tuple) -> Path:
    return _cache_dir() / (hashlib.sha1(json.dumps(key, ensure_ascii=False).encode()).hexdigest() + ".json")


def _disk_get(key: tuple, ttl: int, now: float):
    try:
        d = json.loads(_disk_name(key).read_text(encoding="utf-8"))
        if list(d["key"]) == list(key) and 0 <= now - float(d["t"]) < ttl:
            return float(d["t"]), d["value"]
    except (OSError, ValueError, KeyError, TypeError):
        pass
    return None


def _disk_put(key: tuple, now: float, value) -> None:
    try:
        _write_atomic(_disk_name(key), json.dumps({"key": key, "t": now, "value": value}, ensure_ascii=False, default=str))
        files = list(_cache_dir().glob("*.json"))
        if len(files) > CACHE_MAX:  # the oldest go, like the memory's
            for f in sorted(files, key=lambda f: f.stat().st_mtime)[: len(files) - CACHE_MAX + 50]:
                f.unlink(missing_ok=True)
    except OSError:
        pass


def _spend(hourly: int, now: float) -> None:
    """One catalogue request against the hour's budget (0 = no limit)."""
    with _lock:
        _load_limits(now)
        if _paused_until > now:
            raise Busy("YouTube pidió esperar: el catálogo vuelve en un rato.", _paused_until)
        while _calls and now - _calls[0] > 3600:
            _calls.popleft()
        if hourly and len(_calls) >= hourly:
            until = _calls[0] + 3600
            raise Busy(f"Llegaste al tope de {hourly} búsquedas por hora (Configuración › Rendimiento).", until)
        _calls.append(now)
        _save_limits()


def _offline(exc: BaseException) -> bool:
    """No connection (or the site doesn't answer): not a change on YouTube's side (PLAN 0.23.4)."""
    import requests
    seen = exc
    while seen is not None:
        if isinstance(seen, (requests.ConnectionError, requests.Timeout, TimeoutError, ConnectionError)):
            return True
        seen = seen.__cause__ or seen.__context__
    return False


def _slow(exc: BaseException) -> bool:
    import requests
    seen = exc
    while seen is not None:
        if isinstance(seen, (requests.Timeout, TimeoutError)):
            return True
        seen = seen.__cause__ or seen.__context__
    return False


def _blocked(exc: Exception) -> bool:
    text = f"{exc.__class__.__name__} {exc}".lower()
    return any(w in text for w in ("429", "too many requests", "not a bot", "captcha", "sign in to confirm",
                                   "unusual traffic"))


def _ask(key: tuple, ttl: int, hourly: int, fn):
    """A cached catalogue request; YouTube's pushback pauses every request for an hour."""
    global _paused_until
    now = time.time()
    with _lock:
        hit = _cache.get(key)
        if hit and now - hit[0] < ttl:
            return hit[1]
    disk = _disk_get(key, ttl, now)
    if disk is not None:
        with _lock:
            _cache[key] = disk
        return disk[1]
    _spend(hourly, now)
    try:
        value = fn()
    except Exception as exc:  # ytmusicapi raises plain Exceptions with the HTTP status inside
        if _blocked(exc):
            with _lock:
                _paused_until = now + COOLDOWN
                _save_limits()
            raise Busy("YouTube pidió esperar: el catálogo vuelve en una hora.", _paused_until) from exc
        if _slow(exc):
            raise CatalogError("YouTube Music está tardando demasiado en responder: prueba en un rato.") from exc
        if _offline(exc):
            raise CatalogError("No se pudo conectar con YouTube Music: revisa la conexión a internet.") from exc
        raise CatalogError("YouTube Music no respondió como se esperaba. Si sigue, actualiza Bakin.") from exc
    with _lock:
        _cache[key] = (now, value)
        if len(_cache) > CACHE_MAX:  # the oldest go
            for k in sorted(_cache, key=lambda k: _cache[k][0])[:50]:
                del _cache[k]
    _disk_put(key, now, value)
    return value


def reset() -> None:  # tests
    global _client, _paused_until, _loaded
    with _lock:
        _client = None
        _cache.clear()
        _calls.clear()
        _paused_until = 0.0
        _loaded = False


# ------------------------------------------------------------------ cards

def _artists(raw) -> str:
    if isinstance(raw, list):
        return ", ".join(a.get("name", "") for a in raw if isinstance(a, dict) and a.get("name"))
    return str(raw or "")


def _thumb(raw) -> str:
    """The largest thumbnail's URL, asked at 300 px."""
    if not raw:
        return ""
    url = raw[-1].get("url", "") if isinstance(raw, list) else ""
    if "googleusercontent" in url and "=w" in url:
        url = url.split("=w")[0] + "=w300-h300-l90-rj"
    return url


def card(r: dict, kind: str | None = None) -> dict | None:
    """One result, in Bakin's words."""
    kind = kind or {"song": "song", "video": "song", "album": "album", "single": "album", "ep": "album",
                    "artist": "artist", "playlist": "playlist"}.get(str(r.get("resultType") or "").lower())
    if kind == "song" and r.get("videoId"):
        album = r.get("album")
        return {"kind": "song", "id": r["videoId"], "title": r.get("title") or "", "artist": _artists(r.get("artists")),
                "album": album.get("name") if isinstance(album, dict) else (album or ""),
                "duration": r.get("duration_seconds"), "explicit": bool(r.get("isExplicit")),
                "available": r.get("isAvailable", True) is not False,
                "official": r.get("videoType") == "MUSIC_VIDEO_TYPE_ATV", "thumb": _thumb(r.get("thumbnails"))}
    if kind == "album" and r.get("browseId"):
        return {"kind": "album", "id": r["browseId"], "title": r.get("title") or "", "artist": _artists(r.get("artists")),
                "type": r.get("type") or "Álbum", "year": r.get("year") or "", "explicit": bool(r.get("isExplicit")),
                "playlist": r.get("playlistId") or r.get("audioPlaylistId") or "", "thumb": _thumb(r.get("thumbnails"))}
    if kind == "artist" and r.get("browseId"):
        return {"kind": "artist", "id": r["browseId"], "title": r.get("artist") or r.get("title") or "",
                "thumb": _thumb(r.get("thumbnails"))}
    if kind == "playlist" and r.get("browseId"):
        pid = r["browseId"][2:] if r["browseId"].startswith("VL") else r["browseId"]
        return {"kind": "playlist", "id": pid, "title": r.get("title") or "", "artist": r.get("author") or "",
                "count": r.get("itemCount") or "", "thumb": _thumb(r.get("thumbnails"))}
    return None


def search(q: str, kind: str = "songs", hourly: int = HOURLY) -> list[dict]:
    q = " ".join(str(q or "").split())[:200]
    if not q:
        return []
    kind = kind if kind in KINDS else "songs"
    raw = _ask(("search", q.casefold(), kind), SEARCH_TTL, hourly,
               lambda: _yt().search(q, filter=kind, limit=40, ignore_spelling=False))
    one = kind[:-1]
    return mark_same([c for c in (card(r, one) for r in raw or []) if c])


_VIDEO_WORDS = ("official music video", "official video", "official audio", "official lyric video",
                "lyric video", "video oficial", "audio oficial", "video lyrics", "lyrics", "letra",
                "visualizer", "visualiser", "music video", "videoclip", "official", "oficial", "audio", "video")


def _song_key(c: dict) -> tuple:
    """A song as words: its title without «(Official Video)» and the like, its versions (a live or
    a remix is another song), its first artist."""
    from . import matching
    title = matching._norm(c.get("title") or "")
    for w in _VIDEO_WORDS:
        title = f" {title} ".replace(f" {w} ", " ").strip()
    artist = matching._norm((c.get("artist") or "").split(",")[0])
    return " ".join(title.split()), artist, tuple(sorted(matching._versions(c.get("title") or "")))


def mark_same(cards: list[dict]) -> list[dict]:
    """The same song found more than once (the album's audio, its video, a lyric video…): every
    copy but one gets `same_as` (the id of the one to prefer: the official audio if there is one).
    Nothing is hidden: the window says it and lets the user pick either."""
    groups: dict[tuple, list[dict]] = {}
    for c in cards:
        if c.get("kind") == "song" and c.get("title"):
            groups.setdefault(_song_key(c), []).append(c)
    for group in groups.values():
        if len(group) < 2:
            continue
        main = next((c for c in group if c.get("official")), group[0])
        for c in group:
            d_main, d = main.get("duration"), c.get("duration")
            if c is not main and (not d_main or not d or abs(float(d_main) - float(d)) <= 3):
                c["same_as"] = main["id"]
    return cards


def artist(browse_id: str, hourly: int = HOURLY) -> dict:
    a = _ask(("artist", browse_id), PAGE_TTL, hourly, lambda: _yt().get_artist(browse_id))
    def part(name, kind):
        sec = a.get(name) or {}
        return [c for c in (card(r, kind) for r in sec.get("results") or []) if c]
    return {"kind": "artist", "id": browse_id, "title": a.get("name") or "", "thumb": _thumb(a.get("thumbnails")),
            "subscribers": a.get("subscribers") or "", "songs": part("songs", "song"),
            "albums": part("albums", "album") + part("singles", "album"),
            "songs_list": ((a.get("songs") or {}).get("browseId") or "")}


def album(browse_id: str, hourly: int = HOURLY) -> dict:
    a = _ask(("album", browse_id), PAGE_TTL, hourly, lambda: _yt().get_album(browse_id))
    cover = _thumb(a.get("thumbnails"))
    tracks = []
    for t in a.get("tracks") or []:
        c = card({**t, "album": {"name": a.get("title")}, "thumbnails": t.get("thumbnails") or a.get("thumbnails")}, "song")
        if c:
            c["thumb"] = c["thumb"] or cover
            tracks.append(c)
    return {"kind": "album", "id": browse_id, "title": a.get("title") or "", "artist": _artists(a.get("artists")),
            "type": a.get("type") or "Álbum", "year": a.get("year") or "", "thumb": cover,
            "playlist": a.get("audioPlaylistId") or "", "tracks": tracks}


def playlist(playlist_id: str, hourly: int = HOURLY) -> dict:
    p = _ask(("playlist", playlist_id), PAGE_TTL, hourly, lambda: _yt().get_playlist(playlist_id, limit=300))
    tracks = [c for c in (card(t, "song") for t in p.get("tracks") or []) if c]
    return {"kind": "playlist", "id": playlist_id, "title": p.get("title") or "", "artist": _artists(p.get("author")),
            "thumb": _thumb(p.get("thumbnails")), "count": p.get("trackCount") or len(tracks), "tracks": tracks}


def link(item: dict) -> str:
    """What the queue downloads for a card: a song, or an album's / playlist's whole list."""
    kind, iid = item.get("kind"), str(item.get("id") or "")
    if kind == "song":
        return f"https://music.youtube.com/watch?v={iid}"
    if kind == "album":
        pl = item.get("playlist") or album(iid)["playlist"]
        return f"https://music.youtube.com/playlist?list={pl}" if pl else ""
    if kind == "playlist":
        return f"https://music.youtube.com/playlist?list={iid}"
    return ""


# ---------------------------------------------------------------- covers

def _thumbs_dir() -> Path:
    return app_dir() / "cache" / "catalog-thumbs"


def thumbs(urls: list[str], session=None) -> dict[str, str]:
    """{url: data URI} for covers (the page loads no remote images); kept on disk, fetched six at
    a time, only from YouTube's image hosts. A cover that fails is simply missing."""
    from concurrent.futures import ThreadPoolExecutor
    from urllib.parse import urlparse

    def one(url: str) -> tuple[str, str]:
        host = urlparse(url).hostname or ""
        if not url.startswith("https://") or not host.endswith(THUMB_HOSTS):
            return url, ""
        f = _thumbs_dir() / (hashlib.sha1(url.encode()).hexdigest() + ".jpg")
        try:
            if f.is_file():
                return url, "data:image/jpeg;base64," + base64.b64encode(f.read_bytes()).decode()
            import requests
            from PIL import Image
            get = (session or requests).get
            r = get(url, timeout=10)
            if r.status_code != 200 or len(r.content) > 2_000_000:
                return url, ""
            with Image.open(io.BytesIO(r.content)) as im:
                im = im.convert("RGB")
                im.thumbnail((300, 300))
                buf = io.BytesIO()
                im.save(buf, "JPEG", quality=84)
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(buf.getvalue())
            return url, "data:image/jpeg;base64," + base64.b64encode(buf.getvalue()).decode()
        except Exception:
            return url, ""

    want = list(dict.fromkeys(u for u in urls if u))[:80]
    with ThreadPoolExecutor(max_workers=6) as pool:
        return {u: d for u, d in pool.map(one, want) if d}
