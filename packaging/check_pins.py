"""Check that this Python has exactly the versions pinned in requirements-engine.txt.

    python -I packaging/check_pins.py packaging/requirements-engine.txt

Used by build-engine.ps1 before PyInstaller freezes the engine (PLAN-1.0 A10): the
release ships what was pinned and hash-checked, never something newer that was lying
around in the .venv. Exit 0 if all match; otherwise the list of differences."""

from __future__ import annotations

import importlib.metadata as metadata
import re
import sys

PIN = re.compile(r"(?m)^([A-Za-z0-9_.-]+)==([^\s\\]+)")


def pins(text: str) -> dict[str, str]:
    return dict(PIN.findall(text))


def differences(pinned: dict[str, str]) -> list[str]:
    bad = []
    for name, want in pinned.items():
        try:
            have = metadata.version(name)
        except metadata.PackageNotFoundError:
            have = None
        if have != want:
            bad.append(f"{name} {have or 'missing'} (pinned {want})")
    return bad


def main(path: str) -> int:
    with open(path, encoding="utf-8") as f:
        bad = differences(pins(f.read()))
    if bad:
        print("not the pinned versions: " + ", ".join(bad), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1]))
