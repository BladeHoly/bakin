"""Compare the audio tags Python (mutagen, bakin/audiotags.py) and Rust (lofty,
bakin-core) read from a music folder (PLAN-1.0 A3, QA R42).

READ-ONLY: files are only opened for reading; nothing is written anywhere (not
even Bakin's tag cache: it calls audiotags.read, not audiotags.info). Prints
only counts: no titles, artists or file names.

    cargo build --release -p bakin-core --bin bakin-core-probe   (once, in desktop\\)
    .venv\\Scripts\\python packaging\\compare-tags.py "R:\\Cosas\\Music"

Options: --limit N (only the first N songs), --probe PATH (another build).
Exit code 0 when the only differences are the accepted ones (files lofty
doesn't read, e.g. WMA), 1 otherwise.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

FIELDS = ("title", "artist", "album", "duration", "bitrate", "codec", "lossless", "yt_id")


def find_probe() -> Path | None:
    exe = "bakin-core-probe" + (".exe" if os.name == "nt" else "")
    for profile in ("release", "debug"):
        p = ROOT / "desktop" / "target" / profile / exe
        if p.is_file():
            return p
    return None


def songs(folder: Path, limit: int | None) -> list[Path]:
    """The audio files library.scan would list (same skip rules)."""
    from bakin import library
    out: list[Path] = []
    for base, dirs, names in os.walk(folder):
        dirs[:] = sorted(d for d in dirs if d.lower() not in library.SKIP_DIRS and not d.startswith("."))
        for name in sorted(names):
            if name.lower() in library.SKIP_FILES or name.startswith(".") or name.lower().endswith(library.SKIP_SUFFIXES):
                continue
            if library.kind_of(Path(name).suffix[1:]) == "audio":
                out.append(Path(base) / name)
                if limit and len(out) >= limit:
                    return out
    return out


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("folder", type=Path)
    ap.add_argument("--limit", type=int, default=None)
    ap.add_argument("--probe", type=Path, default=None)
    a = ap.parse_args()
    if not a.folder.is_dir():
        print("not a folder", file=sys.stderr)
        return 2
    probe = a.probe or find_probe()
    if probe is None:
        print("bakin-core-probe not built: run `cargo build --release -p bakin-core --bin bakin-core-probe` "
              "in desktop\\ first", file=sys.stderr)
        return 2
    from bakin import audiotags

    files = songs(a.folder, a.limit)
    print(f"songs: {len(files)}", file=sys.stderr)
    proc = subprocess.run([str(probe), "tags", "--stdin"], input="\n".join(map(str, files)).encode("utf-8"),
                          capture_output=True, check=True, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    rust = [json.loads(line)["tags"] for line in proc.stdout.decode("utf-8").splitlines()]
    if len(rust) != len(files):
        print("the probe answered for a different number of files", file=sys.stderr)
        return 2

    diff: Counter[str] = Counter()
    by_ext: Counter[str] = Counter()
    not_read_by_lofty: Counter[str] = Counter()
    small_duration = 0
    errors = 0
    for n, (f, r) in enumerate(zip(files, rust), 1):
        if n % 500 == 0:
            print(f"  {n}/{len(files)}", file=sys.stderr)
        try:
            p = audiotags.read(f)
        except Exception:
            errors += 1
            continue
        ext = f.suffix[1:].lower()
        if r["duration"] is None and p["duration"] is not None and r["codec"] == ext:
            not_read_by_lofty[ext] += 1  # accepted: listed without tags (R42)
            continue
        fields = [k for k in FIELDS if p[k] != r[k]]
        if fields == ["duration"] and abs((p["duration"] or 0) - (r["duration"] or 0)) <= 0.1:
            small_duration += 1
            fields = []
        for k in fields:
            diff[k] += 1
        if fields:
            by_ext[ext] += 1

    total_diff = sum(by_ext.values())
    print(f"songs compared: {len(files)}")
    print(f"identical: {len(files) - total_diff - sum(not_read_by_lofty.values()) - errors}")
    print(f"duration off by <= 0.1 s only (counted as identical): {small_duration}")
    print(f"not read by lofty (accepted, listed without tags): {dict(not_read_by_lofty) or 0}")
    print(f"Python couldn't read: {errors}")
    print(f"songs with differences: {total_diff}")
    for k in FIELDS:
        if diff[k]:
            print(f"  {k}: {diff[k]}")
    if by_ext:
        print("  by extension: " + ", ".join(f"{e}: {c}" for e, c in by_ext.most_common()))
    return 1 if total_diff else 0


if __name__ == "__main__":
    sys.exit(main())
