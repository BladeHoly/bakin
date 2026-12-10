"""Files the page names (Security review 2026-11-07, SEC §1; QA C138): the engine reads a .csv only
when the shell saw it come out of its dialog or it sits in Downloads/Documents/Desktop; a playlist is
written only as .m3u8; cookies are imported only from a small text file. Fake data only, in tmp."""

import time

import pytest

from bakin import mediadl, paths, service, tools, vault

FAKE = (
    "# Netscape HTTP Cookie File\n"
    f".youtube.com\tTRUE\t/\tTRUE\t{int(time.time()) + 86400 * 30}\tSID\tfake-not-a-real-value\n"
)


@pytest.fixture
def user_dirs(monkeypatch, tmp_path):
    dirs = [tmp_path / "Downloads", tmp_path / "Documents", tmp_path / "Desktop"]
    for d in dirs:
        d.mkdir()
    monkeypatch.setattr(paths, "user_file_dirs", lambda: dirs)
    return dirs


def csv(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("Track Name,Artist Name(s)\nA,B\n", encoding="utf-8")
    return str(path)


def test_a_csv_is_read_from_the_users_folders_or_when_the_shell_vouches(user_dirs, tmp_path):
    read = service.Service.read_text_file
    assert read(csv(user_dirs[0] / "spotify.csv"))["ok"]
    assert read(csv(user_dirs[2] / "sub" / "x.csv"))["ok"]
    elsewhere = csv(tmp_path / "AppData" / "x.csv")
    assert not read(elsewhere)["ok"]
    assert read(elsewhere, picked=True)["ok"]               # the dialog returned it
    assert not read(csv(user_dirs[0] / ".." / "AppData" / "y.csv"))["ok"]  # no climbing out
    (user_dirs[0] / "x.txt").write_text("no", encoding="utf-8")
    assert not read(str(user_dirs[0] / "x.txt"), picked=True)["ok"]


def test_the_known_folders_are_real_paths():
    got = paths.user_file_dirs()
    assert len(got) == 3 and all(p.is_absolute() for p in got)


def test_a_playlist_is_written_only_as_m3u8(monkeypatch, tmp_path):
    from bakin import music
    monkeypatch.setattr(tools, "missing", lambda required=None: [])
    monkeypatch.setattr(service.Service, "_ensure_worker", lambda self: None)
    monkeypatch.setattr(music, "playlist", lambda pid: {"id": pid, "name": "x"})
    monkeypatch.setattr(service.Service, "_query", lambda self, q: [])
    svc = service.Service()
    for bad in ("evil.bat", "evil.lnk", "x.m3u8.cmd", "evil.m3u"):
        assert svc.music_playlist_export("p", str(tmp_path / bad))["ok"] is False
        assert not (tmp_path / bad).exists()
    out = svc.music_playlist_export("p", str(tmp_path / "viaje"))
    assert out["ok"] and out["path"].endswith("viaje.m3u8")
    assert svc.music_playlist_export("p", str(tmp_path / "Viaje.M3U8"))["ok"]


@pytest.fixture
def svc(monkeypatch, tmp_path):
    monkeypatch.setattr(tools, "missing", lambda required=None: [])
    monkeypatch.setattr(service.Service, "_ensure_worker", lambda self: None)
    service.save_settings({**service.load_settings(), "out_dir": str(tmp_path / "dl")})
    return service.Service()


def test_cookies_come_only_from_a_small_text_file(svc, tmp_path, monkeypatch):
    seen = []
    real = mediadl.cookies_file_status
    monkeypatch.setattr(mediadl, "cookies_file_status", lambda p: seen.append(p) or real(p))
    big = tmp_path / "big.txt"
    big.write_bytes(FAKE.encode() + b"#" * 2_100_000)
    assert "demasiado grande" in svc.cookies_import(str(big))["error"]
    binary = tmp_path / "NTUSER.DAT"
    binary.write_bytes(b"regf\0\0\x01\x02" + FAKE.encode())
    assert "no es un cookies.txt" in svc.cookies_import(str(binary))["error"]
    assert seen == []  # neither was even parsed as cookies
    assert vault.get(mediadl.VAULT_COOKIES) is None
    good = tmp_path / "cookies.txt"
    good.write_text(FAKE + "# caf\xe9\n", encoding="latin-1")  # Latin-1 values are still text
    assert svc.cookies_import(str(good))["ok"]
