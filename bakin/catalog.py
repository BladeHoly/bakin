"""bakin-catalog (PLAN-1.0 B4, RYP §9): what is left of the Python engine in the 1.0. YouTube
Music's catalogue (search, an artist's / album's / playlist's page, the links to download), a
Spotify list's songs matched on YouTube Music, and reading the .csv Spotify exports.

Nothing here touches the library or the queue: the shell marks what the user already has
(«have») from its own index, and queues the links itself. Its settings come with each call
(`hourly`), not from a file. The modules it uses (`ytmusic`, `spotify`, `matching`) need only
`requests` and `ytmusicapi`: no Pillow, mutagen or cryptography, so the frozen engine is MIT.

Used by `bakin.catalog_engine` (the native app's engine) and by `bakin.service` (the Tauri app's
engine, until β B3), so both answer the same.
"""

from __future__ import annotations

import logging
import threading
from pathlib import Path
from typing import Callable

from . import matching, spotify, ytmusic
from .paths import is_inside

log = logging.getLogger("bakin.catalog")

MANY = 50  # more than this at once: still queued, and the answer says how many it was


def hourly_of(value) -> int:
    """The hour's budget a call carries (Configuración › Rendimiento: 0 = no limit, at most 1000)."""
    try:
        return max(0, min(1000, int(value)))
    except (TypeError, ValueError):
        return ytmusic.HOURLY


def answer(fn: Callable[[], dict]) -> dict:
    """A catalogue call as the window takes it: `ok`, or the error said for the user (and, for
    YouTube's «wait» or the hour's budget, `until`: when it comes back)."""
    try:
        return {"ok": True, **fn()}
    except ytmusic.Busy as exc:
        return {"ok": False, "error": str(exc), "until": exc.until, "blocked": True}
    except ytmusic.CatalogError as exc:
        log.warning("catalogue: %s (%s)", exc, exc.__cause__.__class__.__name__ if exc.__cause__ else "")
        return {"ok": False, "error": str(exc)}


def empty_hint(q: str, kind: str) -> str:
    """What to try when a search found nothing (the words as typed, nothing asked again)."""
    text = " ".join(str(q or "").split())
    if text.lower().startswith(("http://", "https://", "www.", "music.youtube", "youtu")):
        return "Eso es un enlace: pégalo en «Un enlace»."
    if len(text.split()) > 6:
        return "Nada con esas palabras. Prueba con menos: el nombre del tema y el artista."
    if kind != "songs":
        return "Nada con esas palabras. Prueba en Temas."
    return "Nada con esas palabras."


def search(q: str, kind: str = "songs", hourly=ytmusic.HOURLY) -> dict:
    def run():
        items = ytmusic.search(q, kind, hourly_of(hourly))
        out = {"items": items}
        if not items and " ".join(str(q or "").split()):
            out["hint"] = empty_hint(q, kind)
        return out
    return answer(run)


def page(kind: str, id: str, hourly=ytmusic.HOURLY) -> dict:
    """An artist's page (songs, albums) or an album's / a playlist's songs."""
    def run():
        h = hourly_of(hourly)
        if kind == "artist":
            return {"page": ytmusic.artist(str(id), h)}
        return {"page": (ytmusic.album if kind == "album" else ytmusic.playlist)(str(id), h)}
    return answer(run)


def links(items: list, hourly=ytmusic.HOURLY) -> dict:
    """What the queue downloads for the cards ticked: a song alone, an album or playlist as its
    whole list. The same link twice goes once; the same song from two sources (`same_as`) goes
    twice but is counted, so the window can say it. When YouTube asks to wait in the middle (an
    album without its list's id costs a request), what was found so far is kept and the rest is
    said: nothing is asked again."""
    h = hourly_of(hourly)
    out: list[dict] = []
    failed: list[str] = []
    seen: set[str] = set()
    repeated = versions = 0
    ids = {str(it.get("id")) for it in items or [] if isinstance(it, dict)}
    stopped = ""
    for it in items or []:
        if not isinstance(it, dict):
            continue
        if stopped:
            failed.append(stopped)
            continue
        try:
            url = ytmusic.link(it)
        except ytmusic.Busy as exc:
            stopped = str(exc)
            failed.append(stopped)
            continue
        except ytmusic.CatalogError as exc:
            failed.append(str(exc))
            continue
        if not url:
            continue
        if url in seen:
            repeated += 1
            continue
        seen.add(url)
        if it.get("same_as") and str(it["same_as"]) in ids:
            versions += 1
        out.append({"url": url, "kind": it.get("kind"), "title": str(it.get("title") or ""), "have": bool(it.get("have"))})
    return {"ok": bool(out), "links": out, "failed": failed, "repeated": repeated, "versions": versions,
            "stopped": stopped, "many": len(out) > MANY}


def read_text_file(path: str, picked: bool = False, user_dirs: Callable[[], list[Path]] | None = None) -> dict:
    """A .csv the user picked (Spotify's export), as text: only .csv, at most 5 MB, and only one
    the shell saw come out of its file dialog (`picked`, set by the shell, never by the page)
    or one in Downloads, Documents or the Desktop (SEC §1, QA C138)."""
    if user_dirs is None:
        from .paths import user_file_dirs as user_dirs
    p = Path(str(path or ""))
    if p.suffix.lower() != ".csv" or not p.is_file():
        return {"ok": False, "error": "Elige un archivo .csv."}
    if not picked and not any(is_inside(p, d) for d in user_dirs()):
        return {"ok": False, "error": "Elige un archivo .csv."}
    if p.stat().st_size > 5_000_000:
        return {"ok": False, "error": "Ese archivo es demasiado grande."}
    try:
        return {"ok": True, "text": p.read_text(encoding="utf-8-sig", errors="replace")}
    except OSError as exc:
        return {"ok": False, "error": f"No se pudo leer: {exc}"}


class SpotifyMatch:
    """A Spotify link (or an exported CSV): its songs, each looked up on YouTube Music in the
    background (`sp_track` per song, `sp_done` at the end). Only names and lengths come from
    Spotify; the downloads are YouTube's. One list at a time; half a second between searches;
    YouTube's «wait» ends it, keeping what was found."""

    def __init__(self, push: Callable[[dict], None], have: Callable[[], set] = set,
                 hourly: Callable[[], int] = lambda: ytmusic.HOURLY):
        self._push = push
        self._have = have
        self._hourly = hourly
        self._cancel = threading.Event()
        self.busy = False

    def resolve(self, url: str = "", csv_text: str = "", hourly=None) -> dict:
        if self.busy:
            return {"ok": False, "error": "Ya se están buscando los temas de otra lista."}
        try:
            data = spotify.from_csv(csv_text) if csv_text else spotify.fetch(url)
        except spotify.SpotifyError as exc:
            return {"ok": False, "error": str(exc)}
        if not data["tracks"]:
            return {"ok": False, "error": "Esa lista no tiene temas."}
        h = hourly_of(hourly) if hourly is not None else hourly_of(self._hourly())
        self._cancel.clear()
        self.busy = True
        threading.Thread(target=self._run, args=(data["tracks"], h), name="bakin-spotify", daemon=True).start()
        return {"ok": True, "name": data["name"], "kind": data["kind"], "count": len(data["tracks"]),
                "limited": data.get("limited", False), "tracks": data["tracks"]}

    def cancel(self) -> dict:
        self._cancel.set()
        return {"ok": True}

    def _run(self, tracks: list[dict], hourly: int) -> None:
        note, found = "", 0
        try:
            have = self._have()
            for n, t in enumerate(tracks):
                if self._cancel.is_set():
                    note = "Cancelado."
                    break
                try:
                    cards = ytmusic.search(matching.query(t), "songs", hourly * 3 if hourly else 0)
                except ytmusic.Busy as exc:
                    note = f"{exc} Lo encontrado hasta aquí se puede bajar igual."
                    break
                except ytmusic.CatalogError as exc:
                    self._push({"kind": "sp_track", "index": n, "error": str(exc)})
                    continue
                for c in cards:
                    c["have"] = c["id"] in have
                b = matching.best(t, cards)
                found += b["verdict"] != "no"
                self._push({"kind": "sp_track", "index": n, "count": len(tracks), **b})
                self._cancel.wait(0.5)  # gentle with YouTube
        finally:
            self.busy = False
            self._push({"kind": "sp_done", "found": found, "count": len(tracks), "note": note})


class Catalog:
    """The catalogue engine's methods (`bakin.catalog_engine`)."""

    def __init__(self, push: Callable[[dict], None] = lambda e: None):
        self._spotify = SpotifyMatch(push)

    def catalog_search(self, q: str, kind: str = "songs", hourly=ytmusic.HOURLY) -> dict:
        return search(q, kind, hourly)

    def catalog_page(self, kind: str, id: str, hourly=ytmusic.HOURLY) -> dict:
        return page(kind, id, hourly)

    def catalog_links(self, items: list, hourly=ytmusic.HOURLY) -> dict:
        return links(items, hourly)

    def spotify_resolve(self, url: str = "", csv_text: str = "", hourly=ytmusic.HOURLY) -> dict:
        return self._spotify.resolve(url, csv_text, hourly)

    def spotify_cancel(self) -> dict:
        return self._spotify.cancel()

    @staticmethod
    def read_text_file(path: str, picked: bool = False) -> dict:
        return read_text_file(path, picked)

    def busy(self) -> bool:
        return self._spotify.busy
