"""The design tokens (docs/DESIGN.md): the native ones are generated from glass-midas and
desktop/ui/tokens.css. (The web stylesheets and their lint went with the Tauri app in β B3.)"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UI = ROOT / "desktop" / "ui"


def test_native_tokens_are_generated_from_the_same_source():
    """PLAN-1.0 A4: desktop/gui/src/tokens.rs is what packaging/gen_tokens.py makes from
    glass-midas and desktop/ui/tokens.css (one source)."""
    r = subprocess.run([sys.executable, str(ROOT / "packaging" / "gen_tokens.py"), "--check"], capture_output=True, text=True)
    assert r.returncode == 0, r.stdout + r.stderr
    rs = (ROOT / "desktop" / "gui" / "src" / "tokens.rs").read_text(encoding="utf-8")
    # a few values, end to end
    assert "pub const SP_8: f32 = 8.0;" in rs
    assert "pub const FS_13: f32 = 13.0;" in rs
    assert "pub const HIT_MIN: f32 = 24.0;" in rs
    assert "pub const GM_BLUR_LG: f32 = 28.0;" in rs
    assert "pub const GM_TINT_DARK: u32 = 0x14141c52;" in rs
    assert "pub const C_BASE: u32 = 0x0d0c14ff;" in rs
    # every Bakin token of tokens.css made it (or is listed as skipped)
    names = re.findall(r"--([\w-]+)\s*:", (UI / "tokens.css").read_text(encoding="utf-8"))
    for n in names:
        assert f"pub const {n.replace('-', '_').upper()}:" in rs, n
