"""THIRD-PARTY-NOTICES.md for what the 1.0 installer ships (PLAN-1.0 β B3/B4, QA C540): the native
app's crates and the catalogue engine's Python packages, nothing of the 0.x engine (mutagen's GPL,
Pillow, cryptography) or of WebView2."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def test_the_notices_name_what_the_10_ships():
    text = (ROOT / "THIRD-PARTY-NOTICES.md").read_text(encoding="utf-8")
    assert "## Python packages in the engine (`bakin-catalog.exe`)" in text
    assert "## Rust crates in the native app (`bakin.exe`" in text
    py = text.split("## Python packages in the engine", 1)[1].split("## Rust crates", 1)[0]
    rows = re.findall(r"(?m)^\| ([A-Za-z0-9_.-]+) \| ", py)
    assert {"requests", "ytmusicapi", "certifi"} <= set(rows)
    for gone in ("mutagen", "Pillow", "pillow", "cryptography"):
        assert gone not in rows, gone
    assert "GPL" not in py
    rust = text.split("## Rust crates", 1)[1]
    assert "| gpui-pre |" in rust and "| tauri |" not in rust and "| wry |" not in rust
    assert "WebView2" not in text


def test_the_generator_reads_the_catalogue_and_the_native_app():
    src = (ROOT / "packaging" / "notices.py").read_text(encoding="utf-8")
    assert 'requirements-catalog.txt' in src and 'APP_CRATE = "bakin"' in src
    assert '"bakin-catalog"' in src and "bakin-engine" not in src
