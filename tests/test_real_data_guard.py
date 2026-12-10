"""QA C910: no test reads or writes the user's real data folder (%LOCALAPPDATA%\\BakinData).

2026-12-07 the colour thread of a library test outlived its test: with BAKIN_HOME gone it wrote 130
pytest pictures into the user's real imageinfo.json. conftest keeps a sandbox BAKIN_HOME for the
whole session, gives every test its own LOCALAPPDATA and names the real folder in
BAKIN_REAL_DATA_GUARD, which bakin.paths (and bakin-core::paths) refuse to resolve.
"""

import os
import time
from pathlib import Path

import pytest
from PIL import Image

from bakin import imageinfo, paths, service


def test_the_suite_never_resolves_the_users_real_data_folder(tmp_path, monkeypatch):
    real = Path(os.environ["BAKIN_REAL_DATA_GUARD"])
    assert real.name == "BakinData" and os.environ["LOCALAPPDATA"] != str(real.parent)
    # a test that drops BAKIN_HOME gets its own LOCALAPPDATA, not the user's
    monkeypatch.delenv("BAKIN_HOME")
    assert paths.app_dir() == tmp_path / "localappdata" / "BakinData"
    # and anything that does reach the real one fails loudly, before reading or writing it
    monkeypatch.setenv("LOCALAPPDATA", str(real.parent))
    with pytest.raises(RuntimeError, match="real data folder"):
        paths.app_dir()
    with pytest.raises(RuntimeError, match="real data folder"):
        paths.default_dir()


def test_a_colour_thread_that_outlives_its_data_folder_writes_nowhere_else(tmp_path, monkeypatch):
    pics = tmp_path / "dl" / "Wallhaven"
    pics.mkdir(parents=True)
    (pics / ".bakin-media.json").write_text('{"preset": "Wallhaven"}', encoding="utf-8")
    for i in range(40):
        Image.new("RGB", (40, 30), (0, 102, 204)).save(pics / f"w-{i}.jpg")
    a, b = tmp_path / "a", tmp_path / "b"
    monkeypatch.setenv("BAKIN_HOME", str(a))
    service.save_settings({**service.load_settings(), "out_dir": str(tmp_path / "dl")})
    svc = service.Service()
    real_measure = imageinfo.measure_color

    def slow(*args):
        time.sleep(0.02)
        return real_measure(*args)
    monkeypatch.setattr(imageinfo, "measure_color", slow)
    svc.library_items({}, 0, 1)
    assert svc._colors_busy
    monkeypatch.setenv("BAKIN_HOME", str(b))  # the test's folder goes away mid-measure
    for _ in range(200):
        if not svc._colors_busy:
            break
        time.sleep(0.05)
    assert not svc._colors_busy and not (b / "imageinfo.json").exists()
