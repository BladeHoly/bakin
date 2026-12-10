"""Supply chain (PLAN-1.0 A10, SEC §6): the engine's Python dependencies pinned with hashes and
installed only that way, audits in CI, and GitHub Actions pinned by commit SHA."""

import importlib.util
import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PINS = ROOT / "packaging" / "requirements-engine.txt"
WORKFLOW = ROOT / ".github" / "workflows" / "release.yml"


def _check_pins():
    spec = importlib.util.spec_from_file_location("check_pins", ROOT / "packaging" / "check_pins.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _norm(name: str) -> str:
    return re.sub(r"[-_.]+", "-", name).lower()


def test_every_engine_dependency_is_pinned_with_hashes():
    text = PINS.read_text(encoding="utf-8")
    pinned = {_norm(n): v for n, v in _check_pins().pins(text).items()}
    deps = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["dependencies"]
    for dep in deps:
        assert _norm(re.match(r"[A-Za-z0-9_.-]+", dep).group()) in pinned, dep
    # requests' own dependencies too: nothing resolved at build time
    assert {"certifi", "charset-normalizer", "idna", "urllib3"} <= set(pinned)
    # every pin carries at least one sha256 (pip refuses the file otherwise, but say which)
    starts = [m.start() for m in re.finditer(r"(?m)^[A-Za-z0-9_.-]+==", text)]
    assert len(starts) == len(pinned)
    for a, b in zip(starts, starts[1:] + [len(text)]):
        assert re.search(r"--hash=sha256:[0-9a-f]{64}", text[a:b]), text[a:b].splitlines()[0]


def test_the_pins_parse_and_this_python_has_them():
    mod = _check_pins()
    assert mod.pins("requests==2.34.2 \\\n    --hash=sha256:ab\n# x==1\n") == {"requests": "2.34.2"}
    assert mod.differences({"surely-not-installed-bakin": "1.0"}) == ["surely-not-installed-bakin missing (pinned 1.0)"]


def test_ci_installs_only_hash_checked_and_audits():
    yml = WORKFLOW.read_text(encoding="utf-8")
    assert yml.count("--require-hashes --no-deps -r packaging\\requirements-engine.txt") == 2  # test and build
    assert "pip install --upgrade pip" not in yml and 'pip install -e ".[test]"' not in yml
    assert "pip-audit\" --require-hashes --disable-pip -r packaging\\requirements-engine.txt" in yml
    # nothing ignored since β B3 took Tauri (and its Linux-only glib advisory) out
    assert "          cargo audit\n" in yml and "cargo audit --ignore" not in yml
    build_engine = (ROOT / "packaging" / "build-engine.ps1").read_text(encoding="utf-8-sig")
    assert "--require-hashes --no-deps -r $pins" in build_engine and "check_pins.py" in build_engine


def test_actions_are_pinned_by_commit_sha():
    uses = re.findall(r"^\s*(?:- )?uses:\s*(\S+)(.*)$", WORKFLOW.read_text(encoding="utf-8"), re.M)
    assert uses
    for ref, comment in uses:
        assert re.fullmatch(r"[\w.-]+/[\w.-]+@[0-9a-f]{40}", ref), ref
        assert re.match(r"\s+# \S", comment), f"{ref}: say which tag it is"
