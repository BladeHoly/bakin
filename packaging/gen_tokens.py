"""Writes desktop/gui/src/tokens.rs, the design tokens of the native (GPUI) interface (PLAN-1.0 A4).

One source, the same the web interface reads:

* glass-midas `core/tokens.js` (blur, tint, radius, space, text, status...) -> `GM_<GROUP>_<NAME>`;
* glass-midas `components/css/base.css` `:root` (ink, chip fills, frost tint) -> `GM_<NAME>`;
* Bakin's `desktop/ui/tokens.css` (`--sp-*`, `--fs-*`, `--r-*`, `--c-*`, `--hit*`, `--icon`) ->
  `SP_8`, `FS_13`, `R_16`, `C_BASE`, `HIT_MIN`...

Lengths become `f32` logical pixels (rem = 16 px), percentages `f32` factors (160% -> 1.6) and colors
`u32` 0xRRGGBBAA (what `gpui::rgba` takes). Values that aren't one of those (shadows) are skipped
and listed in the header.

    python packaging/gen_tokens.py           # write tokens.rs
    python packaging/gen_tokens.py --check   # exit 1 if tokens.rs is not current (tests/test_design.py)
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GM = ROOT / "desktop" / "ui" / "vendor" / "glass-midas"
TOKENS_JS = GM / "core" / "tokens.js"
BASE_CSS = GM / "components" / "css" / "base.css"
BAKIN_CSS = ROOT / "desktop" / "ui" / "tokens.css"
OUT = ROOT / "desktop" / "gui" / "src" / "tokens.rs"

REM = 16.0


def _const(name: str) -> str:
    return re.sub(r"[^A-Za-z0-9]+", "_", name).strip("_").upper()


def _color(v: str):
    v = v.strip()
    m = re.fullmatch(r"#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})", v)
    if m:
        h = m.group(1)
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        return int(h, 16) << 8 | 0xFF
    m = re.fullmatch(r"rgba?\(\s*(\d+)[ ,]+(\d+)[ ,]+(\d+)\s*(?:[/,]\s*([\d.]+%?))?\s*\)", v)
    if m:
        r, g, b = (int(m.group(i)) for i in (1, 2, 3))
        a = m.group(4)
        if a is None:
            alpha = 255
        elif a.endswith("%"):
            alpha = round(float(a[:-1]) / 100 * 255)
        else:
            alpha = round(float(a) * 255)
        return r << 24 | g << 16 | b << 8 | alpha
    return None


def _value(v: str):
    """(rust type, rust literal) or None."""
    v = v.strip()
    c = _color(v)
    if c is not None:
        return "u32", f"0x{c:08x}"
    m = re.fullmatch(r"(-?[\d.]+)(px|rem|%)", v)
    if m:
        n = float(m.group(1))
        unit = m.group(2)
        if unit == "rem":
            n *= REM
        elif unit == "%":
            return "f32", _f32(n / 100)
        return "f32", _f32(n)
    return None


def _f32(n: float) -> str:
    s = repr(round(n, 4))
    return s if "." in s or "e" in s else s + ".0"


def _strip_comments(s: str) -> str:
    return re.sub(r"/\*.*?\*/", "", re.sub(r"//[^\n]*", "", s), flags=re.S)


def glass_midas_tokens():
    """[(group, name, value)] from `export const tokens = {...}` in tokens.js."""
    src = TOKENS_JS.read_text(encoding="utf-8")
    body = src[src.index("export const tokens = {") :]
    body = _strip_comments(body[: body.index("\n};") + 3])
    out = []
    for group, inner in re.findall(r"(\w+)\s*:\s*\{([^}]*)\}", body):
        for name, value in re.findall(r"'?([\w-]+)'?\s*:\s*'([^']*)'", inner):
            out.append((group, name, value))
    return out


def css_root_vars(path: Path, prefix: str):
    """[(name, value)] of the custom properties in the first `:root` / `:where(:root)` block."""
    src = _strip_comments(path.read_text(encoding="utf-8"))
    m = re.search(r":(?:where\()?root\)?\s*\{(.*?)\}", src, re.S)
    return [(n, v.strip()) for n, v in re.findall(r"--(" + prefix + r"[\w-]*)\s*:\s*([^;]+);", m.group(1))]


def build() -> str:
    gm = glass_midas_tokens()
    known = {f"gm-{g}-{n}": v for g, n, v in gm}

    def resolve(v: str) -> str:
        # var(--x, fallback) -> the token's value (or the fallback)
        m = re.fullmatch(r"var\(--([\w-]+)(?:\s*,\s*(.+))?\)", v.strip())
        if m:
            return known.get(m.group(1), m.group(2) or "")
        return v

    lines = []
    skipped = []

    def emit(name: str, raw: str, doc: str):
        val = _value(resolve(raw))
        if val is None:
            skipped.append(f"{name} ({raw})")
            return
        ty, lit = val
        lines.append(f"/// `{doc}: {raw}`")
        lines.append(f"pub const {name}: {ty} = {lit};")

    lines.append("// ---- glass-midas core/tokens.js ----")
    for g, n, v in gm:
        emit(f"GM_{_const(g)}_{_const(n)}", v, f"--gm-{g}-{n}")
    lines.append("")
    lines.append("// ---- glass-midas components/css/base.css (:root) ----")
    for n, v in css_root_vars(BASE_CSS, "gm-"):
        emit(_const(n), v, f"--{n}")
    lines.append("")
    lines.append("// ---- Bakin desktop/ui/tokens.css ----")
    for n, v in css_root_vars(BAKIN_CSS, ""):
        emit(_const(n), v, f"--{n}")

    head = [
        "//! Design tokens of the native interface. **Generated** by `packaging/gen_tokens.py` from",
        "//! glass-midas (`core/tokens.js`, `components/css/base.css`) and `desktop/ui/tokens.css`:",
        "//! don't edit; change the source and run `python packaging/gen_tokens.py`",
        "//! (`tests/test_design.py` fails while this file is stale).",
        "//!",
        "//! Lengths are logical px (`f32`, rem = 16 px), percentages factors, colors 0xRRGGBBAA.",
    ]
    if skipped:
        head.append("//! Not representable as a constant (drawn by the components instead): "
                    + ", ".join(skipped) + ".")
    return "\n".join(head + ["", "#![allow(dead_code)]", ""] + lines) + "\n"


def main(argv):
    text = build()
    if "--check" in argv:
        current = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if current.replace("\r\n", "\n") != text:
            print(f"{OUT.relative_to(ROOT)} is stale: run python packaging/gen_tokens.py")
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
