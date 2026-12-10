"""External tools for media downloads: yt-dlp, ffmpeg (+ffprobe) and Deno.

Bakin keeps its own copies in %LOCALAPPDATA%\\bakin\\tools, downloaded from
the projects' official GitHub releases and checked against the SHA-256 the
release publishes before anything is installed. If a tool is not installed
there, one found on PATH is used instead.

yt-dlp is updated on its own schedule (YouTube changes often break it), not
with Bakin releases.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

import requests

from .paths import app_dir

CREATE_NO_WINDOW = 0x08000000
UA = "Bakin (tools updater)"
# no single exe in a tool's zip is anywhere near this (ffmpeg.exe is ~130 MB): a bigger member
# (a zip bomb from a compromised release) is refused instead of filling the disk
MAX_MEMBER = 500 * 1024 * 1024


@dataclass(frozen=True)
class Tool:
    name: str
    exes: tuple[str, ...]          # files installed; the first is the main one
    url: str                       # .exe or .zip
    sums_url: str
    sums_key: str                  # file name to look up in the sums file ("" = only hash in it)
    size_hint: str


TOOLS = {
    "yt-dlp": Tool("yt-dlp", ("yt-dlp.exe",),
                   "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
                   "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS",
                   "yt-dlp.exe", "23 MB"),
    "ffmpeg": Tool("ffmpeg", ("ffmpeg.exe", "ffprobe.exe"),
                   "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
                   "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256",
                   "ffmpeg-master-latest-win64-gpl.zip", "200 MB"),
    "deno": Tool("deno", ("deno.exe",),
                 "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
                 "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip.sha256sum",
                 "", "43 MB"),
}


class ToolError(Exception):
    pass


def tools_dir() -> Path:
    return app_dir() / "tools"


def _state_path() -> Path:
    return tools_dir() / "state.json"


def _state() -> dict:
    try:
        return json.loads(_state_path().read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def _save_state(state: dict) -> None:
    tools_dir().mkdir(parents=True, exist_ok=True)
    _state_path().write_text(json.dumps(state, indent=1), encoding="utf-8")


def managed_path(name: str, exe: str | None = None) -> Path:
    tool = TOOLS[name]
    return tools_dir() / name / (exe or tool.exes[0])


def find(name: str, exe: str | None = None) -> Path | None:
    """Bakin's copy first, then PATH."""
    p = managed_path(name, exe)
    if p.is_file():
        return p
    found = shutil.which(exe or TOOLS[name].exes[0])
    return Path(found) if found else None


def child_env() -> dict:
    """Environment for running a tool from Bakin's engine.

    yt-dlp.exe is itself a PyInstaller program: launched from Bakin's frozen
    engine it would otherwise pick up the engine's PyInstaller variables."""
    return {**os.environ, "PYINSTALLER_RESET_ENVIRONMENT": "1", "PYTHONIOENCODING": "utf-8", "PYTHONUTF8": "1"}


# ------------------------------------------------------------- process hygiene
# Every tool the engine starts (yt-dlp, ffmpeg, ffprobe…) goes into one Windows Job object
# that kills its processes when the job's last handle closes (PLAN-1.0 Q4, OPT F3): if the
# engine dies, for any reason (Bakin quit, crashed, or the shell's own job ended it), nothing
# is left downloading in the background. The shell puts the engine itself in a job too
# (engine.rs), with silent breakaway, so what the engine opens for the user (a folder, a video
# in their player, a page in the browser) is never tied to Bakin's life; only the tools are,
# here. A tool starts suspended, joins the job, and only then runs: whatever it starts in
# turn (yt-dlp.exe is two processes; yt-dlp starts ffmpeg) is in the job from its first
# instruction. While a game is in the foreground (game mode) the job's processes run at
# below-normal priority; the player never does (OPT X5: it lives in the shell).

CREATE_SUSPENDED = 0x00000004
BELOW_NORMAL_PRIORITY_CLASS = 0x00004000
NORMAL_PRIORITY_CLASS = 0x00000020
PROCESS_MODE_BACKGROUND_BEGIN = 0x00100000
PROCESS_MODE_BACKGROUND_END = 0x00200000
_JOB_KILL_ON_JOB_CLOSE = 0x00002000
_JOB_LIMIT_PRIORITY_CLASS = 0x00000020
_JOB_EXTENDED_LIMIT_INFORMATION = 9


def _kernel32():
    import ctypes
    from ctypes import wintypes
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateJobObjectW.restype = wintypes.HANDLE
    k.CreateJobObjectW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR]
    k.SetInformationJobObject.restype = wintypes.BOOL
    k.SetInformationJobObject.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD]
    k.AssignProcessToJobObject.restype = wintypes.BOOL
    k.AssignProcessToJobObject.argtypes = [wintypes.HANDLE, wintypes.HANDLE]
    k.CloseHandle.argtypes = [wintypes.HANDLE]
    k.GetCurrentProcess.restype = wintypes.HANDLE
    k.SetPriorityClass.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    k.SetPriorityClass.restype = wintypes.BOOL
    return k


def _limits_struct():
    import ctypes
    from ctypes import wintypes

    class Basic(ctypes.Structure):
        _fields_ = [("PerProcessUserTimeLimit", ctypes.c_int64), ("PerJobUserTimeLimit", ctypes.c_int64),
                    ("LimitFlags", wintypes.DWORD), ("MinimumWorkingSetSize", ctypes.c_size_t),
                    ("MaximumWorkingSetSize", ctypes.c_size_t), ("ActiveProcessLimit", wintypes.DWORD),
                    ("Affinity", ctypes.c_size_t), ("PriorityClass", wintypes.DWORD),
                    ("SchedulingClass", wintypes.DWORD)]

    class Extended(ctypes.Structure):
        _fields_ = [("BasicLimitInformation", Basic), ("IoInfo", ctypes.c_uint64 * 6),
                    ("ProcessMemoryLimit", ctypes.c_size_t), ("JobMemoryLimit", ctypes.c_size_t),
                    ("PeakProcessMemoryUsed", ctypes.c_size_t), ("PeakJobMemoryUsed", ctypes.c_size_t)]
    return Extended


class Job:
    """A kill-on-close Windows job for the engine's tools (no-op elsewhere)."""

    def __init__(self) -> None:
        self.low = False
        self.handle = None
        if os.name != "nt":
            return
        try:
            k = _kernel32()
            h = k.CreateJobObjectW(None, None)
            if not h:
                return
            self.handle = h
            self._set_limits()
        except (OSError, AttributeError):
            self.handle = None

    def _set_limits(self) -> bool:
        import ctypes
        info = _limits_struct()()
        flags = _JOB_KILL_ON_JOB_CLOSE
        if self.low:
            flags |= _JOB_LIMIT_PRIORITY_CLASS
            info.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS
        info.BasicLimitInformation.LimitFlags = flags
        return bool(_kernel32().SetInformationJobObject(self.handle, _JOB_EXTENDED_LIMIT_INFORMATION,
                                                        ctypes.byref(info), ctypes.sizeof(info)))

    def set_low(self, on: bool) -> None:
        """Below-normal priority for every process in the job (game mode), or back to normal."""
        if self.handle is None or bool(on) == self.low:
            return
        self.low = bool(on)
        if not self.low:
            # the limit forced below-normal on them; lifting it alone would leave them there
            import ctypes
            info = _limits_struct()()
            info.BasicLimitInformation.LimitFlags = _JOB_KILL_ON_JOB_CLOSE | _JOB_LIMIT_PRIORITY_CLASS
            info.BasicLimitInformation.PriorityClass = NORMAL_PRIORITY_CLASS
            _kernel32().SetInformationJobObject(self.handle, _JOB_EXTENDED_LIMIT_INFORMATION,
                                                ctypes.byref(info), ctypes.sizeof(info))
        self._set_limits()

    def popen(self, cmd: list[str], **kw) -> subprocess.Popen:
        """subprocess.Popen, with the process in this job before it runs a single instruction."""
        flags = kw.pop("creationflags", 0) | CREATE_NO_WINDOW
        if self.low:
            flags = (flags & ~0xC1E0) | BELOW_NORMAL_PRIORITY_CLASS  # one priority class only
        if self.handle is None:
            return subprocess.Popen(cmd, creationflags=flags, **kw)
        proc = subprocess.Popen(cmd, creationflags=flags | CREATE_SUSPENDED, **kw)
        handle = getattr(proc, "_handle", None)
        if handle is None:  # a test's stand-in
            return proc
        _kernel32().AssignProcessToJobObject(self.handle, int(handle))  # best effort: it still runs
        if not _resume(int(handle)):
            proc.kill()
            raise OSError("could not start the tool")
        return proc

    def close(self) -> None:
        """Ends every process in the job (what happens by itself when the engine exits)."""
        if self.handle is not None:
            _kernel32().CloseHandle(self.handle)
            self.handle = None


def _resume(handle: int) -> bool:
    """Resume a process started with CREATE_SUSPENDED (Popen keeps no thread handle)."""
    import ctypes
    from ctypes import wintypes
    ntdll = ctypes.WinDLL("ntdll")
    ntdll.NtResumeProcess.argtypes = [wintypes.HANDLE]
    ntdll.NtResumeProcess.restype = ctypes.c_long
    return ntdll.NtResumeProcess(handle) >= 0


_job: Job | None = None
_job_lock = threading.Lock()


def tools_job() -> Job:
    global _job
    with _job_lock:
        if _job is None:
            _job = Job()
        return _job


def popen(cmd: list[str], **kw) -> subprocess.Popen:
    """Start a tool: no console window, the tools' environment, stdin closed, in the job."""
    kw.setdefault("env", child_env())
    kw.setdefault("stdin", subprocess.DEVNULL)
    return tools_job().popen(cmd, **kw)


def set_game_mode(on: bool) -> None:
    """Game mode (the shell says when): tools below normal, and the engine itself in
    background mode (lower CPU, disk and memory priority), which only a process can ask
    for itself. Back to normal when the game leaves the foreground."""
    tools_job().set_low(on)
    if os.name == "nt":
        try:
            k = _kernel32()
            k.SetPriorityClass(k.GetCurrentProcess(), PROCESS_MODE_BACKGROUND_BEGIN if on else PROCESS_MODE_BACKGROUND_END)
        except (OSError, AttributeError):
            pass


def kill_tree(pid: int) -> None:
    """End a process and everything it started (yt-dlp.exe runs as two
    processes; killing only the first leaves the second holding our pipes)."""
    subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True,
                   stdin=subprocess.DEVNULL, creationflags=CREATE_NO_WINDOW)


def run_quick(cmd: list[str], timeout: float = 20) -> str | None:
    """Run a short command; never hangs past `timeout`."""
    try:
        proc = popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    except OSError:
        return None
    try:
        out, _ = proc.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        kill_tree(proc.pid)
        try:
            proc.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            pass
        return None
    return out.decode("utf-8", "replace")


def version(name: str, *, refresh: bool = False) -> str | None:
    """Tool version, cached (running the tools on every status check is slow)."""
    p = find(name)
    if p is None:
        return None
    st = _state()
    key = f"{p}|{p.stat().st_mtime_ns if p.exists() else 0}"
    cached = (st.get(name) or {})
    if not refresh and cached.get("version_key") == key and cached.get("version"):
        return cached["version"]
    args = {"yt-dlp": ["--version"], "ffmpeg": ["-version"], "deno": ["--version"]}[name]
    out = run_quick([str(p), *args])
    if out is None:
        return None
    v = _parse_version(out)
    if v:
        st.setdefault(name, {}).update(version=v, version_key=key)
        _save_state(st)
    return v


def _parse_version(out: str) -> str | None:
    first = (out.strip().splitlines() or [""])[0].strip()
    if not first:
        return None
    # "2026.10.22" / "ffmpeg version N-121... Copyright" / "deno 2.5.4 (stable, ...)"
    first = re.sub(r"^(ffmpeg version|deno)\s+", "", first)
    return first.split()[0] if first else None


def status() -> dict:
    st = _state()
    out = {}
    for name, tool in TOOLS.items():
        p = find(name)
        out[name] = {"installed": p is not None, "managed": managed_path(name).is_file(),
                     "path": str(p) if p else None, "version": version(name) if p else None,
                     "size": tool.size_hint, "checked_at": st.get(name, {}).get("checked_at")}
    return out


def _expected_sha(tool: Tool, session: requests.Session) -> str:
    r = session.get(tool.sums_url, timeout=30)
    r.raise_for_status()
    for line in r.text.splitlines():
        hexes = re.findall(r"\b[0-9a-fA-F]{64}\b", line)
        if hexes and (not tool.sums_key or line.strip().endswith(tool.sums_key)):
            return hexes[0].lower()
    raise ToolError(f"no se encontró el checksum de {tool.name} en su release")


def latest_sha(name: str) -> str:
    with requests.Session() as s:
        s.headers["User-Agent"] = UA
        return _expected_sha(TOOLS[name], s)


def update_available(name: str) -> bool | None:
    """True/False against the latest release; None if Bakin doesn't manage it."""
    st = _state().get(name) or {}
    if not managed_path(name).is_file() or not st.get("sha256"):
        return None
    return latest_sha(name) != st["sha256"]


def _extract_capped(z: zipfile.ZipFile, member: str, dest: Path) -> None:
    """One member of a tool's zip to `dest`, never more than MAX_MEMBER bytes (whatever its header
    says: the bytes are counted as they come out)."""
    if z.getinfo(member).file_size > MAX_MEMBER:
        raise ToolError(f"{member} es demasiado grande; no se instaló")
    done = 0
    with z.open(member) as src, open(dest, "wb") as out:
        while chunk := src.read(1 << 20):
            done += len(chunk)
            if done > MAX_MEMBER:
                raise ToolError(f"{member} es demasiado grande; no se instaló")
            out.write(chunk)


def install(name: str, progress: Callable[[int, int | None], None] = lambda d, t: None,
            cancel=None) -> str:
    """Download, verify (SHA-256) and install a tool. Returns its version."""
    tool = TOOLS[name]
    dest = tools_dir() / name
    tools_dir().mkdir(parents=True, exist_ok=True)
    with requests.Session() as s:
        s.headers["User-Agent"] = UA
        expected = _expected_sha(tool, s)
        fd, tmp = tempfile.mkstemp(prefix=f"{name}-", suffix=".download", dir=tools_dir())
        try:
            h = hashlib.sha256()
            with os.fdopen(fd, "wb") as fp, s.get(tool.url, stream=True, timeout=60) as r:
                r.raise_for_status()
                total = int(r.headers.get("Content-Length") or 0) or None
                done = 0
                for chunk in r.iter_content(1 << 20):
                    if cancel is not None and cancel.is_set():
                        raise ToolError("cancelado")
                    fp.write(chunk)
                    h.update(chunk)
                    done += len(chunk)
                    progress(done, total)
            if h.hexdigest() != expected:
                raise ToolError(f"el archivo descargado de {name} no coincide con su checksum oficial; no se instaló")
            staging = Path(tempfile.mkdtemp(prefix=f"{name}-", dir=tools_dir()))
            try:
                if tool.url.endswith(".zip"):
                    with zipfile.ZipFile(tmp) as z:
                        for exe in tool.exes:
                            member = next((m for m in z.namelist() if m.lower().endswith("/" + exe) or m.lower() == exe), None)
                            if member is None:
                                raise ToolError(f"{exe} no está en el paquete de {name}")
                            _extract_capped(z, member, staging / exe)
                else:
                    shutil.copyfile(tmp, staging / tool.exes[0])
                old = dest.with_name(dest.name + ".old")
                shutil.rmtree(old, ignore_errors=True)
                if dest.exists():
                    os.replace(dest, old)
                os.replace(staging, dest)
                shutil.rmtree(old, ignore_errors=True)
            finally:
                shutil.rmtree(staging, ignore_errors=True)
        finally:
            Path(tmp).unlink(missing_ok=True)
    st = _state()
    st[name] = {"sha256": expected, "installed_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                "checked_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
    _save_state(st)
    return version(name, refresh=True) or "?"


def mark_checked(name: str) -> None:
    st = _state()
    st.setdefault(name, {})["checked_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    _save_state(st)


def missing(required=("yt-dlp", "ffmpeg", "deno")) -> list[str]:
    return [n for n in required if find(n) is None]
