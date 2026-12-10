"""Shared fixtures."""

import atexit
import io
import os
import shutil
import tempfile
import threading
from pathlib import Path

import pytest
from PIL import Image

from bakin import redact

# QA C910: no test may ever read or write the user's real data folder (%LOCALAPPDATA%\BakinData).
# 2026-12-07 a colour thread of test_index_parity outlived its test: with BAKIN_HOME gone it wrote
# 130 pytest pictures into the real imageinfo.json. So, for the whole session:
# * BAKIN_HOME always names a sandbox, also between tests (what a test sets is undone back to it);
# * the real folder is named in BAKIN_REAL_DATA_GUARD: bakin.paths and bakin-core::paths (the
#   probes the tests start inherit it) fail loudly if anything resolves it.
REAL_LOCALAPPDATA = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
os.environ["BAKIN_REAL_DATA_GUARD"] = str(Path(REAL_LOCALAPPDATA) / "BakinData")
_SESSION_HOME = tempfile.mkdtemp(prefix="bakin-pytest-home-")
os.environ["BAKIN_HOME"] = _SESSION_HOME
atexit.register(shutil.rmtree, _SESSION_HOME, True)


@pytest.fixture(autouse=True)
def _isolate(tmp_path, monkeypatch):
    monkeypatch.setenv("BAKIN_HOME", str(tmp_path / "apphome"))
    # a test that drops BAKIN_HOME on purpose resolves a LOCALAPPDATA of its own, never the user's
    monkeypatch.setenv("LOCALAPPDATA", str(tmp_path / "localappdata"))
    redact.clear_secrets()
    # never the real Windows Credential Manager: a dict per test
    from bakin import credstore, wallhaven
    vault: dict[str, str] = {}
    monkeypatch.setattr(credstore, "get", lambda t: vault.get(t))
    monkeypatch.setattr(credstore, "put", lambda t, s, user="Bakin": vault.__setitem__(t, s))
    monkeypatch.setattr(credstore, "delete", lambda t: vault.pop(t, None))
    wallhaven.forget_key_cache()
    # module caches keyed by ids that repeat between tests (each test has its own BAKIN_HOME)
    from bakin import audiotags, music
    music.reset_memory_cache()
    audiotags.reset_memory_cache()
    # every Service a test makes is wound down when it ends: its scheduler, timers and worker read
    # BAKIN_HOME when they act, and one left running wrote into the next test's data folder
    # (test_follow_only_new_marks_existing_as_seen failed now and then)
    from bakin import service
    made = []
    real_init = service.Service.__init__

    def tracked(self, *a, **kw):
        real_init(self, *a, **kw)
        made.append(self)
    monkeypatch.setattr(service.Service, "__init__", tracked)
    yield
    for s in made:
        s._closing = True
        s._cancel.set()
        for t in list(getattr(s, "_mirror_timers", {}).values()):
            t.cancel()
        w = getattr(s, "_worker", None)
        if w is not None and w.is_alive():
            w.join(timeout=5)
    # the engine's background threads (colours, loudness, MusicBrainz…) end with their test, while
    # its BAKIN_HOME is still set (C910)
    for s in made:
        for ev in ("_mb_cancel", "_loud_cancel"):
            if getattr(s, ev, None) is not None:
                getattr(s, ev).set()
    for t in threading.enumerate():
        if t.name in ("bakin-colors", "bakin-loudness", "bakin-musicbrainz") and t.is_alive():
            t.join(timeout=10)
    wallhaven.forget_key_cache()
    redact.clear_secrets()


def jpeg_bytes(w, h, color=(120, 30, 200)) -> bytes:
    buf = io.BytesIO()
    Image.new("RGB", (w, h), color).save(buf, "JPEG", quality=80)
    return buf.getvalue()
