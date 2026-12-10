"""packaging/budgets.json has every budget of docs/PLAN-1.0.md §2 (PLAN-1.0 A8), each with
a number, and the 1.0's own stay warn-only until the native window measures them."""

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUDGETS = json.loads((ROOT / "packaging" / "budgets.json").read_text(encoding="utf-8"))


def _plan_keys() -> list[str]:
    text = (ROOT / "docs" / "PLAN-1.0.md").read_text(encoding="utf-8")
    section = text.split("## 2. Metas y presupuestos de la 1.0", 1)[1].split("\n## ", 1)[0]
    return re.findall(r"^\| `([a-z0-9_]+)` \|", section, flags=re.M)


def test_every_plan_budget_is_in_budgets_json():
    keys = _plan_keys()
    assert len(keys) >= 10
    for k in keys:
        assert k in BUDGETS, k
        b = BUDGETS[k]
        assert isinstance(b.get("max"), (int, float)), k
        # a 1.0 budget the current app can't measure never fails a release
        if b.get("native"):
            assert b.get("warn_only") is True, k


def test_every_budget_has_a_number():
    for k, b in BUDGETS.items():
        if k == "_":
            continue
        assert isinstance(b, dict) and isinstance(b["max"], (int, float)), k


def test_the_measure_file_answers_the_native_frame_budgets():
    # the keys desktop/core/src/measure.rs writes into measure.json
    src = (ROOT / "desktop" / "core" / "src" / "measure.rs").read_text(encoding="utf-8")
    for k in ("first_frame_ms", "idle_frames_per_min", "scroll_frame_p95_ms", "gpu_idle_pct"):
        assert BUDGETS[k]["native"] and f'"{k}"' in src, k
