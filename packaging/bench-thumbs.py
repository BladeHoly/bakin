"""Thumbnails: Rust (bakin-core::thumbs) vs Python (PIL, library.thumb_file's steps),
on synthetic pictures only (gradients and noise, made here; never a real photo or cover).

    python packaging/bench-thumbs.py [--reps 5] [--probe path\\to\\bakin-core-probe.exe]

Without --probe it builds the release probe (`cargo build --release -p bakin-core`).
One thread each, best of --reps, from the original every time (an empty cache):
decode (scaled while decoding for JPEG), resize, encode the JPEG. Prints a table in ms.
"""

from __future__ import annotations

import argparse
import io
import json
import os
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT / "desktop"
EXE = "bakin-core-probe" + (".exe" if os.name == "nt" else "")

# name, size, format (Wallhaven 4K, a 1080p photo, a YouTube cover, a square cover, PNG, WebP)
PICTURES = [
    ("wall-4k.jpg", (3840, 2160), "JPEG"),
    ("foto-1080p.jpg", (1920, 1080), "JPEG"),
    ("tapa-yt.jpg", (1280, 720), "JPEG"),
    ("tapa-640.jpg", (640, 640), "JPEG"),
    ("captura.png", (1920, 1080), "PNG"),
    ("foto.webp", (1920, 1080), "WEBP"),
]
SIZES = ["36", "96", "224x126", "320", "420"]


def synthetic(w: int, h: int, seed: int) -> Image.Image:
    a = Image.linear_gradient("L").resize((w, h)).rotate(seed * 37 % 360)
    b = Image.radial_gradient("L").resize((w, h))
    noise = Image.effect_noise((w, h), 24 + seed)
    return Image.merge("RGB", (a, ImageChops.add(b, noise, scale=1.5), ImageChops.add(a, noise, scale=2.0)))


def pil_thumb(path: Path, size: str) -> bytes:
    """library.thumb_file's steps; a WxH tile is cut to its shape like bakin-core's Fill."""
    w, _, h = size.partition("x")
    tw, th = int(w), int(h or w)
    with Image.open(path) as im:
        im.draft("RGB", (tw * 2, th * 2))
        im = im.convert("RGB")
        if h:
            sw, sh = im.size
            if sw * th > sh * tw:
                cw = round(sh * tw / th)
                im = im.crop(((sw - cw) // 2, 0, (sw - cw) // 2 + cw, sh))
            else:
                ch = round(sw * th / tw)
                im = im.crop((0, (sh - ch) // 2, sw, (sh - ch) // 2 + ch))
            im = im.resize((tw, th), Image.Resampling.BICUBIC, reducing_gap=2.0)
        else:
            im.thumbnail((tw, tw))
        buf = io.BytesIO()
        im.save(buf, "JPEG", quality=82)
    return buf.getvalue()


def best_ms(fn, reps: int) -> float:
    best = float("inf")
    for _ in range(reps):
        t0 = time.perf_counter()
        fn()
        best = min(best, (time.perf_counter() - t0) * 1000)
    return round(best, 2)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--probe", type=Path)
    a = ap.parse_args()
    probe = a.probe
    if probe is None:
        subprocess.run(["cargo", "build", "--release", "-q", "-p", "bakin-core", "--bin", "bakin-core-probe"],
                       cwd=DESKTOP, check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        probe = DESKTOP / "target" / "release" / EXE
    with tempfile.TemporaryDirectory(prefix="bakin-bench-") as tmp:
        files = []
        for i, (name, (w, h), fmt) in enumerate(PICTURES):
            p = Path(tmp) / name
            synthetic(w, h, i).save(p, fmt, **({"quality": 92} if fmt in ("JPEG", "WEBP") else {}))
            files.append(p)
        py = {p.name: {s: best_ms(lambda: pil_thumb(p, s), a.reps) for s in SIZES} for p in files}
        r = subprocess.run([str(probe), "thumb-bench", str(a.reps), *map(str, files)], capture_output=True,
                           check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        rs = {Path(k).name: v for k, v in json.loads(r.stdout).items()}
    import PIL
    print(f"ms per thumbnail, best of {a.reps}, one thread (PIL {PIL.__version__} vs bakin-core release)")
    print(f"{'picture':<16}" + "".join(f"{s:>20}" for s in SIZES))
    for name in py:
        cells = "".join(f"{py[name][s]:>8} → {rs[name][s]:<6}({py[name][s] / max(rs[name][s], 0.01):>4.1f}×)" for s in SIZES)
        print(f"{name:<16}{cells}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
