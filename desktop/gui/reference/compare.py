"""The kit's comparison: every sample native (GPUI) next to the web (glass-midas), same state.

    cargo build -p bakin --features shot          (from desktop/)
    python desktop/gui/reference/compare.py [--only select,slider] [--shots DIR]

1. `bakin --kit-list`: the samples, their logical size and states.
2. `bakin --kit-shots DIR`: each state of each sample in Bakin's own stage window, opened off
   screen and without focus (the mouse, the keyboard and the foreground are never touched).
3. Headless Edge (or Chrome) shoots `reference/<name>.html?hover=<id>|focus=<id>` at the same
   size and scale: no window, no CDP, a throwaway profile.
4. `bakin --compose`: side by side into `reference/compare/<name>.png` (left native, right web)
   and the difference per sample into `reference/compare/diff.json`.

Generated content only (the pages and the samples are made-up names and numbers).
"""

import argparse
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
DESKTOP = HERE.parent.parent
EXE = DESKTOP / "target" / "debug" / "bakin.exe"
BROWSERS = [
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
]


def browser():
    for b in BROWSERS:
        if os.path.exists(b):
            return b
    sys.exit("no Edge or Chrome found")


def run(args, **kw):
    return subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace", **kw)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--only", default="")
    ap.add_argument("--shots", default="")
    ap.add_argument("--exe", default=str(EXE))
    ap.add_argument("--web-only", action="store_true", help="reuse the native shots in --shots")
    a = ap.parse_args()
    only = [n for n in a.only.split(",") if n]
    shots = pathlib.Path(a.shots) if a.shots else pathlib.Path(tempfile.mkdtemp(prefix="bakin-kit-"))
    shots.mkdir(parents=True, exist_ok=True)
    sel = ["--only", ",".join(only)] if only else []

    samples = [json.loads(l) for l in run([a.exe, "--kit-list"]).stdout.splitlines() if l.startswith("{")]
    samples = [s for s in samples if not only or s["name"] in only]

    scale = 1.0
    if not a.web_only:
        env = dict(os.environ, BAKIN_NO_ANIM="1")
        r = run([a.exe, "--kit-shots", str(shots), *sel], env=env, timeout=600)
        for line in r.stderr.splitlines():
            if ": scale " in line:
                scale = float(line.split(": scale ", 1)[1].split()[0])
            if "not found" in line or "could not" in line:
                print(line)
    profile = shots / "edge-profile"
    b = browser()
    for s in samples:
        for slug, target in s["states"]:
            url = (HERE / f"{s['name']}.html").as_uri()
            if target:
                url += f"?{slug}={target}"
            out = shots / f"{s['name']}-{slug}.web.png"
            out.unlink(missing_ok=True)
            run([
                b, "--headless=new", "--disable-gpu", "--no-first-run",
                "--no-default-browser-check", "--disable-extensions", "--force-color-profile=srgb",
                f"--user-data-dir={profile}", f"--force-device-scale-factor={scale}",
                f"--window-size={int(s['w'])},{int(s['h'])}", "--virtual-time-budget=1500",
                f"--screenshot={out}", url,
            ], timeout=120)
            # msedge.exe hands the work to the browser process and returns: wait for the file
            for _ in range(100):
                if out.exists() and out.stat().st_size > 0:
                    break
                time.sleep(0.1)
            time.sleep(0.2)
            if not out.exists():
                print(f"{s['name']}-{slug}: no web shot")
    shutil.rmtree(profile, ignore_errors=True)

    out_dir = HERE / "compare"
    out_dir.mkdir(exist_ok=True)
    r = run([a.exe, "--compose", str(shots), "--out", str(out_dir), *sel], timeout=600)
    results = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
    diff_file = out_dir / "diff.json"
    old = json.loads(diff_file.read_text(encoding="utf-8")) if diff_file.exists() else {}
    for res in results:
        old[res["name"]] = {k: v for k, v in res.items() if k != "name"}
    diff_file.write_text(json.dumps(dict(sorted(old.items())), indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    for res in results:
        print(f"{res['name']:<14} {res['diff_pct']:6.2f} %  (mean {res['mean_abs']:.2f})  {res['states']}")
    print(f"shots in {shots}")


if __name__ == "__main__":
    main()
