"""The Development Performance Telemetry (bakin_core::perf) is in every build and off by default
(QA C903, C906): release.ps1 runs the exe once in a fresh test copy, without BAKIN_TELEMETRY, and
fails if the setting is on or logs/perf.jsonl was written; it never sends anything anywhere (no
network code in the module)."""

import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "packaging" / "release.ps1"
PERF = ROOT / "desktop" / "core" / "src" / "perf.rs"


def test_release_ps1_checks_a_fresh_profile_has_it_off():
    text = RELEASE.read_text(encoding="utf-8")
    body = text.split("function Test-TelemetryOff", 1)[1].split("\n}\n", 1)[0]
    assert "BAKIN_HOME" in body and "BAKIN_MUTE" in body
    assert "Remove('BAKIN_TELEMETRY')" in body
    assert "perf.jsonl" in body and "perf\\.telemetry" in body
    # the window off every monitor, then the tray only, closing by itself
    assert "--background" in body and "-32000" in body and "--quit-after" in body
    # the real release always runs it after its build; the dry run when its exe starts
    after_build = text.split("cargo build --release --locked -p bakin", 1)[1]
    assert re.search(r"^Test-TelemetryOff \$exe\s*$", after_build, flags=re.M)
    dry = text.split("if ($DryRun) {", 1)[1].split("exit 0", 1)[0]
    assert "Test-TelemetryOff $NativeExe -Optional" in dry


def test_the_module_has_no_network_code_and_is_off_by_default():
    code = PERF.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0]
    lines = "\n".join(l for l in code.splitlines() if not l.strip().startswith("//"))
    for word in ("std::net", "TcpStream", "UdpSocket", "http", "reqwest", "WinHttp", "crate::net", "Command"):
        assert word not in lines, word
    assert "static ON: AtomicBool = AtomicBool::new(false);" in code
    assert 'pub const PREF: &str = "perf.telemetry";' in code
