"""The interface's English (PLAN 0.22.3, U11): Spanish is the source and
desktop/ui/i18n/en.js maps each Spanish text to English; tools/geni18n turns it
into bakin-core's table (i18n_en.rs, checked by cargo test). Here: the table is
valid, keeps the placeholders and the spaces at the ends, and nothing speaks in
«vos». (Until β B3 this also checked the web pages' tr() texts against it; the
pages are gone: «every window text has its English» is desktop/gui/tests/ui_text_english.rs.)
"""
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
UI = ROOT / "desktop" / "ui"


def load_en() -> dict:
    text = (UI / "i18n" / "en.js").read_text(encoding="utf-8")
    return json.loads(text[text.index("{"):text.rindex("}") + 1])


def test_en_is_valid():
    en = load_en()
    assert en and all(isinstance(k, str) and k.strip() for k in en)
    assert all(isinstance(v, str) and v.strip() for v in en.values())


def test_placeholders_match():
    bad = [k for k, v in load_en().items()
           if set(re.findall(r"\{(\w+)\}", k)) != set(re.findall(r"\{(\w+)\}", v))]
    assert not bad, bad


def test_spaces_at_the_ends_match():
    # «… · {n} ya estaban» is glued to another text: the English keeps the same edges
    bad = [k for k, v in load_en().items() if (k[:1] == " ") != (v[:1] == " ") or (k[-1:] == " ") != (v[-1:] == " ")]
    assert not bad, bad


def test_lang_setting():
    from bakin import service
    assert service.DEFAULT_SETTINGS["lang"] == "es"  # Spanish unless chosen (an English Windows too)
    check = service.Service.SETTABLE["lang"]
    assert [check(v) for v in ("es", "en", "auto", "fr", None)] == ["es", "en", "auto", "es", "es"]


# Imperatives and verbs in «vos» (pulido 2026-11-07, R35: the interface talks in «tú»).
_VOSEO_WORDS = {
    "arrastrá", "usá", "apretá", "probá", "tocá", "pegá", "elegí", "mirá", "abrí", "poné", "hacé",
    "escribí", "volvé", "esperá", "conectá", "instalá", "cerrá", "buscá", "agregá", "activá",
    "revisá", "copiá", "guardá", "dejá", "importá", "cambiá", "intentá", "tenés", "querés",
    "podés", "necesitás", "acá", "fijate", "usala", "usalo", "elegila", "probalo",
}


def test_texts_speak_in_tu_not_vos():
    files = [UI / "i18n" / "en.js", ROOT / "desktop" / "core" / "pwa" / "index.html",
             # the home server and the backup moved to bakin-core (β part 3)
                         ROOT / "desktop" / "core" / "src" / "lan.rs", ROOT / "desktop" / "core" / "src" / "backup.rs",
                         ROOT / "desktop" / "gui" / "src" / "main_window" / "settings_backup.rs",
                         ROOT / "desktop" / "app" / "src" / "home.rs",
                         *sorted((ROOT / "desktop" / "media" / "src").glob("*.rs")),
                         *sorted((ROOT / "desktop" / "gui" / "src" / "mini").glob("*.rs")),
                         ROOT / "desktop" / "app" / "src" / "mini.rs",
                         *sorted((ROOT / "bakin").glob("*.py"))]
    found = []
    for f in files:
        for n, line in enumerate(f.read_text(encoding="utf-8").splitlines(), 1):
            for w in re.findall(r"[A-Za-záéíóúñ]+", line):
                if w.lower() in _VOSEO_WORDS:
                    found.append(f"{f.relative_to(ROOT)}:{n}: {w}")
    assert not found, "voseo in the interface:\n" + "\n".join(found)


def test_scripts_parse():
    # a stray newline inside a string literal broke a whole page once (2026-11-07): en.js is still
    # JavaScript (geni18n reads it), and so is the extension
    import shutil
    import subprocess
    node = shutil.which("node")
    if not node:
        import pytest
        pytest.skip("node not installed")
    for f in [UI / "i18n" / "en.js", ROOT / "extension" / "background.js"]:
        r = subprocess.run([node, "--check", str(f)], capture_output=True, text=True)
        assert r.returncode == 0, f"{f.name}: {r.stderr.strip()[:400]}"
