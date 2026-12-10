"""Private application directory (outside any repository)."""

from __future__ import annotations

import os
import sys
from pathlib import Path

APP_NAME = "bakin"
# On Windows the data folder must not be %LOCALAPPDATA%\Bakin: that is the
# installer's default install folder (paths are case-insensitive there).
WINDOWS_DATA_NAME = "BakinData"


def app_dir() -> Path:
    """Per-user private directory for logs, config and non-secret caches.

    Secrets are NOT stored here in plain form: small ones go to the OS credential
    manager, big ones (cookies) to vault/, encrypted with DPAPI (vault.py).
    Override with BAKIN_HOME (used by tests).
    """
    if override := os.environ.get("BAKIN_HOME"):
        base = Path(override)
    elif sys.platform == "win32":
        base = default_dir()
        if not base.exists():
            _move_out_of_install_folder(base)
        moved = redirect_target(base)
        if moved is not None:
            return ensure_private_dir(moved)
    elif sys.platform == "darwin":
        base = Path.home() / "Library" / "Application Support" / APP_NAME
    else:
        base = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local" / "share")) / APP_NAME
    if not base.exists() and not os.environ.get("BAKIN_HOME"):
        _copy_legacy_settings(base)
    return ensure_private_dir(base)


REDIRECT = "redirect.txt"


def default_dir() -> Path:
    r"""Where Bakin's data lives unless it was moved (Windows: %LOCALAPPDATA%\BakinData)."""
    base = Path(os.environ.get("LOCALAPPDATA", Path.home())) / WINDOWS_DATA_NAME
    guard_real(base)
    return base


# The test suites (tests/conftest.py, and what they start) name the user's real data folder here:
# resolving it then fails loudly instead of writing there (QA C910: a test's background thread
# outlived its BAKIN_HOME and filled the real imageinfo.json, 2026-12-07).
REAL_DATA_GUARD = "BAKIN_REAL_DATA_GUARD"


def guard_real(base: Path) -> None:
    real = os.environ.get(REAL_DATA_GUARD)
    if not real:
        return
    if os.path.normcase(os.path.abspath(base)) == os.path.normcase(os.path.abspath(real)):
        raise RuntimeError(f"a test resolved the user's real data folder ({real}) without its own BAKIN_HOME")


def redirect_target(base: Path) -> Path | None:
    """The data folder moved elsewhere (PLAN 0.18.4): `redirect.txt` in the usual one holds its
    path. None when there's no redirect, or its folder isn't there now (a disk unplugged): then the
    usual folder is used and Bakin says so (`redirect_missing`)."""
    try:
        text = (base / REDIRECT).read_text(encoding="utf-8").strip()
    except OSError:
        return None
    target = Path(text)
    return target if text and target.is_absolute() and target.is_dir() else None


def redirect_missing() -> str:
    """The moved data folder's path when it can't be found now, else ""."""
    if os.environ.get("BAKIN_HOME") or sys.platform != "win32":
        return ""
    base = default_dir()
    try:
        text = (base / REDIRECT).read_text(encoding="utf-8").strip()
    except OSError:
        return ""
    return text if text and redirect_target(base) is None else ""


# What Bakin itself kept in %LOCALAPPDATA%\bakin before 0.4 (anything else
# there belongs to the installed app and is left alone).
_DATA_ENTRIES = ("ui-settings.json", "config.toml", "gdl-cache.sqlite3", "logs", "thumbs", "tools",
                 "library", "library-folders.json", "library-moves.json", "media.json")


def _move_out_of_install_folder(new_base: Path) -> None:
    import shutil
    old = new_base.with_name(APP_NAME)
    if not old.is_dir():
        return
    ensure_private_dir(new_base)
    for name in _DATA_ENTRIES:
        src = old / name
        if src.exists():
            try:
                os.replace(src, new_base / name)
            except OSError:
                if src.is_dir():
                    shutil.copytree(src, new_base / name, dirs_exist_ok=True)
                else:
                    shutil.copy2(src, new_base / name)
    try:
        old.rmdir()  # only if nothing else is left in it
    except OSError:
        pass


LEGACY_APP_NAME = "igmax"
_LEGACY_FILES = ("config.toml", "ui-settings.json")


def _copy_legacy_settings(new_base: Path) -> None:
    """First run after the rename: bring over non-secret settings from the
    old data folder (logs and caches are simply rebuilt)."""
    import shutil
    old = new_base.with_name(LEGACY_APP_NAME)
    if not old.is_dir():
        return
    ensure_private_dir(new_base)
    for name in _LEGACY_FILES:
        if (old / name).is_file():
            shutil.copy2(old / name, new_base / name)


def ensure_private_dir(path: Path) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    if os.name == "posix":
        os.chmod(path, 0o700)
    # On Windows, %LOCALAPPDATA% already carries a per-user ACL
    # (user, SYSTEM, Administrators); new subdirectories inherit it.
    return path


def is_inside(child: Path, parent: Path) -> bool:
    try:
        child.resolve().relative_to(parent.resolve())
        return True
    except ValueError:
        return False


def test_home() -> Path | None:
    """The test copy's folder (BAKIN_HOME), or None. A test copy never writes in the user's own
    folders: its downloads go to BAKIN_HOME/Descargas and `~` is BAKIN_HOME (QA C480)."""
    h = os.environ.get("BAKIN_HOME")
    return Path(h) if h else None


def user_home() -> Path:
    """What `~` stands for: the test copy's folder, else the user's."""
    return test_home() or Path.home()


def expand_user(p) -> Path:
    """`Path(p).expanduser()`, except that in a test copy `~` is BAKIN_HOME."""
    path = Path(str(p))
    h = test_home()
    if h is None:
        return path.expanduser()
    s = str(p)
    if s == "~" or s.startswith(("~/", "~\\")):
        return h / s[2:]
    return path


def is_private(p: Path, base: Path) -> bool:
    """`p` is inside Bakin's private data (`base`), where no download may go. A test copy's
    BAKIN_HOME/Descargas lives inside its data folder and is the one exception."""
    h = test_home()
    return is_inside(p, base) and not (h is not None and is_inside(p, h / "Descargas"))


def user_downloads_dir() -> Path:
    """The user's Downloads folder (where Windows really has it, even if moved); a test copy's
    BAKIN_HOME/Descargas."""
    if (h := test_home()) is not None:
        return h / "Descargas"
    return _known_folder("374DE290-123F-4565-9164-39C4925E467B", "Downloads")  # FOLDERID_Downloads


def user_file_dirs() -> list[Path]:
    """Downloads, Documents and Desktop (where Windows really has them, OneDrive included): where a
    file the page names without a dialog may be read from (SEC §1, QA C138)."""
    return [user_downloads_dir(),
            _known_folder("FDD39AD0-238F-46AF-ADB4-6C85480369C7", "Documents"),  # FOLDERID_Documents
            _known_folder("B4BFCC3A-DB2C-424C-B029-7FE99A87C641", "Desktop")]    # FOLDERID_Desktop


def _known_folder(guid: str, fallback: str) -> Path:
    if sys.platform == "win32":
        try:
            import ctypes
            import uuid
            from ctypes import wintypes

            class GUID(ctypes.Structure):
                _fields_ = [("data", ctypes.c_byte * 16)]

            folder_id = GUID()
            folder_id.data[:] = uuid.UUID(guid).bytes_le
            out = ctypes.c_wchar_p()
            shell32 = ctypes.windll.shell32
            if shell32.SHGetKnownFolderPath(ctypes.byref(folder_id), 0, None, ctypes.byref(out)) == 0:
                try:
                    return Path(out.value)
                finally:
                    ctypes.windll.ole32.CoTaskMemFree(out)
        except Exception:
            pass
    return Path.home() / fallback


def config_file() -> Path:
    return app_dir() / "config.toml"


def log_file() -> Path:
    return ensure_private_dir(app_dir() / "logs") / "bakin.log"
