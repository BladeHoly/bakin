"""bakin-catalog: the native app's engine (PLAN-1.0 B4, RYP §9). JSON lines over stdin/stdout,
the same protocol as `bakin.sidecar`, with only the catalogue's methods.

    python -m bakin.catalog_engine        (frozen: bakin-catalog.exe)

  in : {"id": 7, "method": "catalog_search", "params": {"q": "...", "kind": "songs", "hourly": 100}}
  out: {"id": 7, "result": {...}}  or  {"id": 7, "error": "..."}
  out: {"event": {...}}            a Spotify list's songs as they are matched
  out: {"ready": true, "version": "x.y.z", "engine": "catalog"} once, at start-up

The shell starts it the first time the user searches the catalogue or pastes a Spotify link, and
ends it after a minute without calls. It reads no settings file (they come with each call), runs no
migrations and touches neither the library nor the queue. Requests are never logged; stdout
carries nothing but protocol lines. Exits when stdin closes.
"""

from __future__ import annotations

import json
import logging
import sys
import threading

from . import __version__, redact
from .catalog import Catalog

METHODS = frozenset({
    "catalog_search", "catalog_page", "catalog_links",
    "spotify_resolve", "spotify_cancel", "read_text_file",
})

log = logging.getLogger("bakin.catalog_engine")


class Channel:
    """Serialised protocol output on the real stdout."""

    def __init__(self, stream):
        self._stream = stream
        self._lock = threading.Lock()

    def send(self, obj: dict) -> None:
        line = json.dumps(obj, ensure_ascii=False, default=str)
        with self._lock:
            self._stream.write(line + "\n")
            self._stream.flush()


def handle(catalog: Catalog, channel: Channel, request: dict) -> None:
    rid = request.get("id")
    method = request.get("method")
    params = request.get("params") or {}
    if method not in METHODS or not isinstance(params, dict):
        channel.send({"id": rid, "error": f"unknown method: {method!r}"})
        return
    if method == "read_text_file":
        params = {k: v for k, v in params.items() if k in ("path", "picked")}
    try:
        channel.send({"id": rid, "result": getattr(catalog, method)(**params)})
    except TypeError:
        channel.send({"id": rid, "error": f"bad arguments for {method}"})
    except Exception as exc:
        log.error("%s failed:\n%s", method, redact.format_exception_redacted(exc))
        channel.send({"id": rid, "error": redact.redact(f"{exc.__class__.__name__}: {exc}")})


def serve(stdin, stdout) -> None:
    channel = Channel(stdout)
    catalog = Catalog(push=lambda payload: channel.send({"event": payload}))
    channel.send({"ready": True, "version": __version__, "engine": "catalog"})
    in_flight: list[threading.Thread] = []
    for line in stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except ValueError:
            continue
        if not isinstance(request, dict):
            continue
        # each request on its own thread: a slow search must not hold back a cancel
        t = threading.Thread(target=handle, args=(catalog, channel, request), daemon=True)
        t.start()
        in_flight = [x for x in in_flight if x.is_alive()] + [t]
    catalog.spotify_cancel()
    for t in in_flight:
        t.join(timeout=5)


def log_path():
    from .paths import log_file
    return log_file().with_name("bakin-catalog.log")


def main() -> int:
    stdin = sys.stdin
    stdin.reconfigure(encoding="utf-8")
    proto = sys.stdout
    proto.reconfigure(encoding="utf-8", newline="\n")
    sys.stdout = sys.stderr  # stray prints must never corrupt the protocol
    redact.setup_logging(log_path())
    redact.install_excepthook()
    serve(stdin, proto)
    return 0


if __name__ == "__main__":
    sys.exit(main())
