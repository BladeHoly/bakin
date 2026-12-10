"""External tools (bakin.tools): versions, checksums and installing, with a fake GitHub: no network.
Everything lands in the test's BAKIN_HOME."""

import hashlib
import io
import sys
import threading
import zipfile

import pytest

from bakin import tools


@pytest.mark.parametrize("out,want", [
    ("2026.10.22\n", "2026.10.22"),
    ("ffmpeg version N-121000-g1234 Copyright (c) 2000-2026\nbuilt with gcc", "N-121000-g1234"),
    ("deno 2.5.4 (stable, release, x86_64-pc-windows-msvc)\nv8 14.0", "2.5.4"),
    ("", None),
    ("\n\n", None),
])
def test_parse_version(out, want):
    assert tools._parse_version(out) == want


class Resp:
    def __init__(self, body: bytes = b"", status=200):
        self.body, self.status_code = body, status
        self.text = body.decode("utf-8", "replace")
        self.headers = {"Content-Length": str(len(body))}

    def raise_for_status(self):
        if self.status_code >= 400:
            raise tools.requests.HTTPError(str(self.status_code))

    def iter_content(self, size):
        for i in range(0, len(self.body), 4):
            yield self.body[i:i + 4]

    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


class FakeGitHub:
    """A requests.Session that serves a fixed set of URLs."""

    def __init__(self, files: dict):
        self.files, self.headers, self.asked = files, {}, []

    def get(self, url, timeout=None, stream=False):
        self.asked.append(url)
        if url not in self.files:
            return Resp(status=404)
        return Resp(self.files[url])

    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


@pytest.fixture
def github(monkeypatch):
    """Installs the fake in place of requests.Session; returns a setter for its files."""
    holder = {}

    def serve(files):
        holder["gh"] = FakeGitHub(files)
        return holder["gh"]
    monkeypatch.setattr(tools.requests, "Session", lambda: holder["gh"])
    monkeypatch.setattr(tools, "version", lambda name, refresh=False: "1.0")
    return serve


def sha(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def zipped(members: dict) -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        for name, data in members.items():
            z.writestr(name, data)
    return buf.getvalue()


def test_expected_sha_picks_the_right_line():
    t = tools.TOOLS["ffmpeg"]
    sums = f"{'a' * 64}  other.zip\n{'B' * 64}  ffmpeg-master-latest-win64-gpl.zip\n".encode()
    assert tools._expected_sha(t, FakeGitHub({t.sums_url: sums})) == "b" * 64
    with pytest.raises(tools.ToolError):  # the release lists other files only
        tools._expected_sha(t, FakeGitHub({t.sums_url: f"{'a' * 64}  other.zip\n".encode()}))
    deno = tools.TOOLS["deno"]  # its sums file holds only the hash
    assert tools._expected_sha(deno, FakeGitHub({deno.sums_url: ("C" * 64).encode()})) == "c" * 64


def test_install_a_single_exe_and_remember_its_hash(github):
    exe = b"MZ fake yt-dlp"
    t = tools.TOOLS["yt-dlp"]
    github({t.sums_url: f"{sha(exe)}  yt-dlp.exe\n".encode(), t.url: exe})
    seen = []
    assert tools.install("yt-dlp", progress=lambda d, total: seen.append((d, total))) == "1.0"
    assert tools.managed_path("yt-dlp").read_bytes() == exe
    assert seen[-1] == (len(exe), len(exe))
    assert tools._state()["yt-dlp"]["sha256"] == sha(exe)
    assert [p.name for p in tools.tools_dir().iterdir() if p.suffix == ".download"] == []
    # the same release again: nothing new; another one: an update
    github({t.sums_url: f"{sha(exe)}  yt-dlp.exe\n".encode()})
    assert tools.update_available("yt-dlp") is False
    github({t.sums_url: f"{'d' * 64}  yt-dlp.exe\n".encode()})
    assert tools.update_available("yt-dlp") is True


def test_install_from_a_zip_replaces_the_old_copy(github):
    t = tools.TOOLS["ffmpeg"]
    old = tools.managed_path("ffmpeg")
    old.parent.mkdir(parents=True)
    old.write_bytes(b"old")
    z = zipped({"ffmpeg-x/bin/ffmpeg.exe": b"new ffmpeg", "ffmpeg-x/bin/ffprobe.exe": b"new ffprobe"})
    github({t.sums_url: f"{sha(z)}  ffmpeg-master-latest-win64-gpl.zip\n".encode(), t.url: z})
    tools.install("ffmpeg")
    assert old.read_bytes() == b"new ffmpeg"
    assert tools.managed_path("ffmpeg", "ffprobe.exe").read_bytes() == b"new ffprobe"
    assert not old.parent.with_name("ffmpeg.old").exists()


def test_install_refuses_a_file_that_does_not_match(github):
    t = tools.TOOLS["yt-dlp"]
    github({t.sums_url: f"{'e' * 64}  yt-dlp.exe\n".encode(), t.url: b"tampered"})
    with pytest.raises(tools.ToolError, match="checksum"):
        tools.install("yt-dlp")
    assert not tools.managed_path("yt-dlp").exists()
    assert [p for p in tools.tools_dir().iterdir() if p.is_file() and p.suffix == ".download"] == []


def test_install_a_zip_without_the_exe_keeps_the_old_copy(github):
    t = tools.TOOLS["deno"]
    old = tools.managed_path("deno")
    old.parent.mkdir(parents=True)
    old.write_bytes(b"old deno")
    z = zipped({"README.txt": b"nothing here"})
    github({t.sums_url: sha(z).encode(), t.url: z})
    with pytest.raises(tools.ToolError, match="deno.exe"):
        tools.install("deno")
    assert old.read_bytes() == b"old deno"


def test_install_can_be_cancelled(github):
    exe = b"x" * 64
    t = tools.TOOLS["yt-dlp"]
    github({t.sums_url: f"{sha(exe)}  yt-dlp.exe\n".encode(), t.url: exe})
    stop = threading.Event()
    stop.set()
    with pytest.raises(tools.ToolError, match="cancelado"):
        tools.install("yt-dlp", cancel=stop)
    assert not tools.managed_path("yt-dlp").exists()


def test_find_prefers_bakins_copy_then_path(monkeypatch):
    monkeypatch.setattr(tools.shutil, "which", lambda exe: None)
    assert tools.find("deno") is None and tools.missing(("deno",)) == ["deno"]
    assert tools.update_available("deno") is None  # not Bakin's to update
    monkeypatch.setattr(tools.shutil, "which", lambda exe: rf"C:\bin\{exe}")
    assert tools.find("deno").name == "deno.exe" and tools.missing(("deno",)) == []
    mine = tools.managed_path("deno")
    mine.parent.mkdir(parents=True)
    mine.write_bytes(b"x")
    assert tools.find("deno") == mine


def test_version_is_cached_until_the_file_changes(monkeypatch):
    p = tools.managed_path("yt-dlp")
    p.parent.mkdir(parents=True)
    p.write_bytes(b"x")
    runs = []
    monkeypatch.setattr(tools, "run_quick", lambda cmd, timeout=20: runs.append(cmd) or "2026.10.22\n")
    assert tools.version("yt-dlp") == "2026.10.22"
    assert tools.version("yt-dlp") == "2026.10.22" and len(runs) == 1
    assert tools.version("yt-dlp", refresh=True) and len(runs) == 2
    monkeypatch.setattr(tools, "run_quick", lambda cmd, timeout=20: None)  # it didn't start
    assert tools.version("yt-dlp", refresh=True) is None


def test_status_and_mark_checked(monkeypatch):
    monkeypatch.setattr(tools.shutil, "which", lambda exe: None)
    tools.mark_checked("yt-dlp")
    st = tools.status()
    assert set(st) == {"yt-dlp", "ffmpeg", "deno"}
    assert st["yt-dlp"]["installed"] is False and st["yt-dlp"]["checked_at"]
    assert st["ffmpeg"]["size"] == "200 MB" and st["ffmpeg"]["checked_at"] is None


def test_a_broken_state_file_is_forgotten():
    tools.tools_dir().mkdir(parents=True)
    tools._state_path().write_text("{not json", encoding="utf-8")
    assert tools._state() == {}


def test_run_quick():
    assert tools.run_quick([sys.executable, "-c", "print('hola')"]).strip() == "hola"
    assert tools.run_quick([str(tools.tools_dir() / "no-such.exe")]) is None


# ------------------------------------------------------------- process hygiene (PLAN-1.0 Q4, OPT F3)

def _kernel32():
    import ctypes
    from ctypes import wintypes
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.OpenProcess.restype = wintypes.HANDLE
    k.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    k.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    k.GetPriorityClass.argtypes = [wintypes.HANDLE]
    k.CloseHandle.argtypes = [wintypes.HANDLE]
    return k


def _gone(pid: int, wait_ms: int = 10000) -> bool:
    k = _kernel32()
    h = k.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
    if not h:
        return True  # already gone
    try:
        return k.WaitForSingleObject(h, wait_ms) == 0
    finally:
        k.CloseHandle(h)


@pytest.mark.skipif(sys.platform != "win32", reason="Windows job objects")
def test_tools_and_what_they_start_die_with_the_engine():
    # the engine dying closes the job: yt-dlp (two processes) and the ffmpeg it started go with it
    import subprocess
    job = tools.Job()
    assert job.handle
    code = ("import subprocess, sys, time; c = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)']);"
            " print(c.pid, flush=True); time.sleep(60)")
    p = job.popen([sys.executable, "-c", code], stdout=subprocess.PIPE)
    grandchild = int(p.stdout.readline())
    assert p.poll() is None and not _gone(grandchild, 0)
    job.close()
    assert p.wait(timeout=10) is not None
    assert _gone(grandchild)


@pytest.mark.skipif(sys.platform != "win32", reason="Windows priority classes")
def test_game_mode_lowers_the_tools_and_brings_them_back():
    job = tools.Job()
    k = _kernel32()
    prio = lambda proc: k.GetPriorityClass(int(proc._handle))  # noqa: E731
    first = job.popen([sys.executable, "-c", "import time; time.sleep(30)"])
    try:
        job.set_low(True)
        assert prio(first) == tools.BELOW_NORMAL_PRIORITY_CLASS
        mid_game = job.popen([sys.executable, "-c", "import time; time.sleep(30)"])
        assert prio(mid_game) == tools.BELOW_NORMAL_PRIORITY_CLASS
        job.set_low(False)
        assert prio(first) == prio(mid_game) == tools.NORMAL_PRIORITY_CLASS
    finally:
        job.close()


def test_every_tool_starts_through_the_job():
    # yt-dlp and ffmpeg never start outside tools.popen (no orphans, priority in game mode)
    from pathlib import Path
    root = Path(tools.__file__).parent
    for name in ("mediadl.py", "convert.py", "loudness.py"):
        assert "subprocess.Popen(" not in (root / name).read_text(encoding="utf-8"), name

def test_a_zip_member_over_the_size_cap_is_refused(github, monkeypatch):
    # (Security review 2026-11-07, SEC §5; QA C136) a zip bomb from a compromised release can't
    # fill the disk: past MAX_MEMBER the install stops, the old copy stays, nothing is left behind
    monkeypatch.setattr(tools, "MAX_MEMBER", 1000)
    t = tools.TOOLS["ffmpeg"]
    old = tools.managed_path("ffmpeg")
    old.parent.mkdir(parents=True)
    old.write_bytes(b"old")
    z = zipped({"ffmpeg-x/bin/ffmpeg.exe": b"\0" * 5000, "ffmpeg-x/bin/ffprobe.exe": b"ok"})
    github({t.sums_url: f"{sha(z)}  ffmpeg-master-latest-win64-gpl.zip\n".encode(), t.url: z})
    with pytest.raises(tools.ToolError, match="demasiado grande"):
        tools.install("ffmpeg")
    assert old.read_bytes() == b"old"
    assert sorted(p.name for p in tools.tools_dir().iterdir()) == ["ffmpeg"]


def test_the_cap_counts_bytes_not_the_header(tmp_path, monkeypatch):
    # a header that lies about the size is still stopped by the bytes counted (or by zipfile)
    monkeypatch.setattr(tools, "MAX_MEMBER", 1000)
    zp = tmp_path / "t.zip"
    zp.write_bytes(zipped({"a.exe": b"x" * 5000}))
    with zipfile.ZipFile(zp) as z:
        z.getinfo("a.exe").file_size = 10
        with pytest.raises((tools.ToolError, zipfile.BadZipFile)):
            tools._extract_capped(z, "a.exe", tmp_path / "a.exe")
    assert not (tmp_path / "a.exe").exists() or (tmp_path / "a.exe").stat().st_size <= 1000


def test_only_the_expected_names_come_out_of_a_zip(github):
    # the name allowlist: anything else in the zip (a planted dll, a path that climbs) stays inside
    t = tools.TOOLS["deno"]
    z = zipped({"deno.exe": b"deno", "../../evil.exe": b"no", "x/evil.dll": b"no"})
    github({t.sums_url: sha(z).encode(), t.url: z})
    tools.install("deno")
    assert sorted(p.name for p in tools.managed_path("deno").parent.iterdir()) == ["deno.exe"]
    assert not (tools.tools_dir().parent / "evil.exe").exists()
