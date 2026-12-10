"""The library: what Bakin downloaded plus any folders the user adds.

Collections
* every folder Bakin downloads into (music presets, Wallhaven: "md:<folder>");
* every folder the user adds ("dir:<hash of its path>"), any file type.

Favourites and tags live in a small JSON file per collection: inside the
folder for Bakin's own (so they travel when the downloads are moved) and in
Bakin's private data folder for the user's own folders (so Bakin never
writes into them).

Deleting sends files to the Windows Recycle Bin, never deletes them outright:
on a drive without a Recycle Bin (network, some removable drives) Bakin
refuses. Restoring puts the file back from the Recycle Bin.
"""

from __future__ import annotations

import base64
import ctypes
import hashlib
import io
import json
import os
import re
import struct
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

from .paths import app_dir, expand_user, is_inside

IMAGE = {"jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "avif", "heic", "heif", "jfif"}
VIDEO = {"mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mpg", "mpeg", "3gp"}
AUDIO = {"mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff"}
KINDS = ("image", "video", "audio", "other")
THUMBABLE = {"jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "jfif"}

META_FILE = ".bakin-meta.json"
SKIP_DIRS = {".partial", "$recycle.bin", "system volume information"}
SKIP_FILES = {META_FILE, "desktop.ini", "thumbs.db", "archive.txt"}
SKIP_SUFFIXES = (".tmp", ".part", ".ytdl", ".temp")
THUMB_PX = 420
MAX_TAGS = 30


def kind_of(ext: str) -> str:
    ext = ext.lower()
    return "image" if ext in IMAGE else "video" if ext in VIDEO else "audio" if ext in AUDIO else "other"


# ------------------------------------------------------------- collections

@dataclass(frozen=True)
class Collection:
    id: str
    kind: str        # "media" | "folder"
    name: str
    root: Path

    @property
    def meta_path(self) -> Path:
        if self.kind == "media":
            return self.root / META_FILE
        return app_dir() / "library" / f"{self.id.split(':', 1)[1]}.json"


def folder_id(path: Path) -> str:
    return "dir:" + hashlib.sha1(str(path).lower().encode("utf-8")).hexdigest()[:12]


def _folders_file() -> Path:
    return app_dir() / "library-folders.json"


def user_folders() -> list[Path]:
    try:
        data = json.loads(_folders_file().read_text(encoding="utf-8"))
        return [Path(p) for p in data.get("folders", []) if isinstance(p, str)]
    except (OSError, ValueError, AttributeError):
        return []


def _folders_data() -> dict:
    try:
        data = json.loads(_folders_file().read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def save_user_folders(folders: list[Path]) -> None:
    data = _folders_data()
    _atomic_json(_folders_file(), {**data, "folders": [str(p) for p in folders]})


def sync_preset_folders(download_root: Path, presets: list[dict]) -> list[str]:
    """Music/video presets that save outside the download folder: show those
    folders in the library too. Each is added once; if the user removes it
    from the library it is not added back."""
    data = _folders_data()
    offered = {str(x).lower() for x in data.get("offered", [])}
    added = []
    for preset in presets:
        f = expand_user(str(preset.get("folder") or ""))
        if not f.is_absolute() or not f.is_dir():
            continue
        f = f.resolve()
        if str(f).lower() in offered:
            continue
        offered.add(str(f).lower())
        if check_new_folder(f, download_root) is None:
            save_user_folders(user_folders() + [f])
            added.append(str(f))
    data = _folders_data()
    _atomic_json(_folders_file(), {**data, "offered": sorted(offered)})
    return added


# -------------------------------------------------------- Música and Imágenes
# QA C970 (the user's decision, 2026-12-07): Imágenes never scans the music folders. A music
# preset's folder and everything under it, and a folder the user added from Música, keep only
# their songs; a folder the user added from Imágenes always shows whole. One added before Bakin
# remembered where goes by what it holds. bakin-core's index::Spaces does the same.

PHOTO_FOLDERS, MUSIC_FOLDERS = "photo_folders", "music_folders"


def _space_list(data: dict, key: str) -> set[str]:
    return {str(p).lower() for p in data.get(key) or [] if isinstance(p, str)}


def mark_folder_space(folder: Path, photos: bool) -> None:
    """The user added `folder` from Imágenes (`photos`) or from Música."""
    data = _folders_data()
    key = PHOTO_FOLDERS if photos else MUSIC_FOLDERS
    _atomic_json(_folders_file(), {**data, key: sorted(_space_list(data, key) | {str(folder).lower()})})


def forget_folder_space(gone: list[Path]) -> None:
    if not gone:
        return
    data = _folders_data()
    drop = {str(p).lower() for p in gone}
    for key in (PHOTO_FOLDERS, MUSIC_FOLDERS):
        if key in data:
            data[key] = sorted(_space_list(data, key) - drop)
    _atomic_json(_folders_file(), data)


def music_roots(download_root: Path) -> list[Path]:
    """The folders the music presets download into (media.json's presets in audio mode, relative
    ones inside the download folder), resolved; before any preset, «Música» there."""
    try:
        presets = json.loads((app_dir() / "media.json").read_text(encoding="utf-8")).get("presets")
    except (OSError, ValueError, AttributeError):
        presets = None
    if not isinstance(presets, list) or not presets:
        presets = [{"folder": "Música", "mode": "audio"}]
    out: list[Path] = []
    for p in presets:
        if not isinstance(p, dict) or (p.get("mode") or "audio") != "audio":
            continue
        folder = str(p.get("folder") or "").strip() or "Música"
        f = expand_user(folder)
        f = (f if f.is_absolute() else download_root / f).resolve()
        if is_inside(download_root, f):  # never the download folder itself (Wallhaven, Videos)
            continue
        if str(f).lower() not in {str(o).lower() for o in out}:
            out.append(f)
    return out


class Spaces:
    def __init__(self, download_root: Path):
        data = _folders_data()
        self.photos = _space_list(data, PHOTO_FOLDERS)
        self.music = _space_list(data, MUSIC_FOLDERS)
        self.roots = music_roots(download_root)

    def music_root(self, col: Collection) -> bool:
        """A music preset's folder (or one under it), or added from Música."""
        return str(col.root).lower() in self.music or any(is_inside(col.root, r) for r in self.roots)

    def music_part(self, col: Collection):
        """None (every file shows), "all" (only the songs), a list of subfolders (rel prefixes,
        lower case: only their songs) or "content" (all of it when songs are most of it)."""
        key = str(col.root).lower()
        if key in self.photos:
            return None
        if self.music_root(col):
            return "all"
        dirs = [r.relative_to(col.root).as_posix().lower() for r in self.roots
                if is_inside(r, col.root) and r.resolve() != col.root.resolve()]
        if dirs:
            return dirs
        return "content"  # Wallhaven's and Videos never have a song; an old Bakin music folder does


def keep_for_spaces(part, entries: list) -> tuple[list, bool]:
    """Keeps of a collection's files (rel, kind, …) what its music part lets Imágenes see, and
    whether the whole collection is Música's."""
    if part is None:
        return entries, False
    if part == "all":
        return [e for e in entries if e["kind"] == "audio"], True
    if part == "content":
        if sum(1 for e in entries if e["kind"] == "audio") * 2 > len(entries):
            return [e for e in entries if e["kind"] == "audio"], True
        return entries, False
    return [e for e in entries if e["kind"] == "audio"
            or not any(e["rel"].lower().startswith(d + "/") for d in part)], False


def collections(download_root: Path) -> list[Collection]:
    from .relocate import accounts
    out = []
    for d in accounts(download_root):
        out.append(Collection(f"md:{d.name}", "media", d.name, d))  # a preset's or Wallhaven's folder
    for p in user_folders():
        out.append(Collection(folder_id(p), "folder", p.name or str(p), p))
    return out


def check_new_folder(path: Path, download_root: Path) -> str | None:
    if not path.is_absolute():
        return "Usa una ruta completa."
    if not path.is_dir():
        return "Esa carpeta no existe."
    if is_inside(path, app_dir()) or is_inside(app_dir(), path):
        return "Esa carpeta contiene los datos privados de Bakin."
    if is_inside(path, download_root) or is_inside(download_root, path):
        return "Esa carpeta se superpone con la carpeta de descargas, que ya está en la biblioteca."
    for other in user_folders():
        if is_inside(path, other) or is_inside(other, path):
            return f"Se superpone con {other}, que ya está en la biblioteca."
    return None


# -------------------------------------------------------------------- meta

def _atomic_json(path: Path, data) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=path.name, suffix=".tmp", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fp:
            json.dump(data, fp, ensure_ascii=False, indent=1)
        os.replace(tmp, path)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise


class Meta:
    """Favourites, tags and deletions of one collection, keyed by relative path."""

    def __init__(self, col: Collection):
        self.path = col.meta_path
        try:
            data = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            data = {}
        self.items: dict[str, dict] = data.get("items") or {}
        self.deleted: dict[str, dict] = data.get("deleted") or {}

    def get(self, rel: str) -> dict:
        return self.items.get(rel) or {}

    def update(self, rel: str, **kw) -> None:
        rec = {**self.get(rel), **kw}
        rec = {k: v for k, v in rec.items() if v}  # drop fav=False / tags=[]
        if rec:
            self.items[rel] = rec
        else:
            self.items.pop(rel, None)

    def save(self) -> None:
        _atomic_json(self.path, {"schema": 1, "items": self.items, "deleted": self.deleted})


def clean_tag(tag: str) -> str:
    return " ".join(str(tag).split())[:40]


# -------------------------------------------------------------------- scan

def scan(col: Collection, part=None) -> list[dict]:
    """Every file of a collection, with its favourite and tags; `part` is what of it is Música's
    only (`Spaces.music_part`, C970)."""
    return scan_spaced(col, part)[0]


def scan_spaced(col: Collection, part=None) -> tuple[list[dict], bool]:
    """`scan`, and whether the whole collection is Música's (only its songs kept)."""
    if not col.root.is_dir():
        return [], False
    meta = Meta(col)
    found = []
    for base, dirs, names in os.walk(col.root):
        dirs[:] = [d for d in dirs if d.lower() not in SKIP_DIRS and not d.startswith(".")]
        # in one of Bakin's music or video folders every picture is a cover (yt-dlp's, kept while a
        # song downloads, or left behind when it was renamed, cancelled or failed), never a photo:
        # one stayed in Imágenes for good (2026-11-07). Wallhaven's folder has no songs: shown.
        music_here = _has_media(names)
        covers_only = col.kind == "media" and music_here
        for name in names:
            if covers_only and Path(name).suffix[1:].lower() in IMAGE:
                continue
            if _belongs_to_music(Path(name).suffix[1:].lower(), music_here):
                continue
            if name.lower() in SKIP_FILES or name.startswith(".") or name.lower().endswith(SKIP_SUFFIXES) \
                    or ".part-frag" in name or re.search(r"\.f\d+\.\w+$", name) \
                    or re.search(r"\.temp\.\w+$", name, re.I):  # yt-dlp's half-converted file (C911)
                continue
            p = Path(base) / name
            try:
                st = p.stat()
            except OSError:
                continue
            if st.st_size == 0 and kind_of(p.suffix[1:]) != "other":  # a download with no data (C911)
                continue
            found.append({"p": p, "st": st, "name": name, "rel": p.relative_to(col.root).as_posix(),
                          "kind": kind_of(p.suffix[1:].lower())})
    found, whole = keep_for_spaces(part, found)
    items = []
    changed = False
    for e in found:
        p, st, name, rel = e["p"], e["st"], e["name"], e["rel"]
        if rel in meta.deleted:  # put back by hand (e.g. from the Recycle Bin)
            meta.deleted.pop(rel)
            changed = True
        ext = p.suffix[1:].lower()
        m = meta.get(rel)
        item = {"id": f"{col.id}|{rel}", "col": col.id, "rel": rel, "name": name,
                "path": str(p), "kind": kind_of(ext), "ext": ext, "size": st.st_size,
                "mtime": int(st.st_mtime), "date": int(st.st_mtime),
                "fav": bool(m.get("fav")), "tags": list(m.get("tags") or [])}
        if item["kind"] == "image" and ext in THUMBABLE:
            from . import imageinfo
            d = imageinfo.dims(item["path"], item["size"], item["mtime"])
            if d:
                item["width"], item["height"] = d
        if item["kind"] == "audio":
            from . import audiotags
            a = audiotags.info(item["path"], item["size"], item["mtime"])
            item.update(title=a["title"], artist=a["artist"], album=a["album"],
                        album_artist=a.get("album_artist") or "", duration=a["duration"],
                        bitrate=a["bitrate"], codec=a["codec"], lossless=a["lossless"], yt_id=a["yt_id"],
                        low_quality=audiotags.is_low_quality(a))
        items.append(item)
    if changed:
        meta.save()
    from . import audiotags, imageinfo
    audiotags.flush()
    imageinfo.flush()
    return items, whole


# What a folder with songs or videos keeps next to them that isn't the user's (QA C920).
# bakin-core's ids::belongs_to_music does the same.
MUSIC_SIDECARS = {"lrc", "cue", "nfo", "m3u", "m3u8", "pls", "log", "sfv"}


def _belongs_to_music(ext: str, music_here: bool) -> bool:
    """Left out of a folder: a shortcut anywhere; where there are songs or videos, their sidecars
    (lyrics, cue sheets, playlists). Pictures next to songs are a matter of the folder (C970,
    which replaced C920's «covers named like a song»): `Spaces`."""
    if ext in ("lnk", "url"):
        return True
    return music_here and ext in MUSIC_SIDECARS


def _has_media(names: list[str]) -> bool:
    """A folder with songs or videos in it, finished or still downloading («Tema.opus»,
    «Tema.webm.part», «Tema.f251.webm.part»)."""
    for name in names:
        exts = name.lower().split(".")[1:]
        if any(e in AUDIO or e in VIDEO or e in ("part", "ytdl") for e in exts):
            return True
    return False


def query(items: list[dict], f: dict) -> list[dict]:
    cols = set(f.get("collections") or [])
    kinds = set(f.get("kinds") or [])
    tags = [t.lower() for t in (f.get("tags") or [])]
    q = str(f.get("q") or "").strip().lower()
    # «Fondos» filters (PLAN 0.13.3): only images whose size is known
    orient = f.get("orient") if f.get("orient") in ("landscape", "portrait", "square") else None
    try:
        min_px = max(0, int(f.get("min_px") or 0))
    except (TypeError, ValueError):
        min_px = 0
    color = str(f.get("color") or "").lstrip("#").lower() or None
    if orient or min_px or color:
        from . import imageinfo
    out = []
    for it in items:
        if orient or min_px or color:
            w, h = it.get("width"), it.get("height")
            if it["kind"] != "image" or not w:
                continue
            if orient and imageinfo.orientation(w, h) != orient:
                continue
            if min_px and min(w, h) < min_px:
                continue
            if color and imageinfo.color(it["path"], it["size"], it["mtime"]) != color:
                continue
        if cols and it["col"] not in cols:
            continue
        if kinds and it["kind"] not in kinds:
            continue
        if f.get("favorites") and not it["fav"]:
            continue
        if tags:
            mine = {t.lower() for t in it["tags"]}
            if not all(t in mine for t in tags):
                continue
        if f.get("low_quality") and not it.get("low_quality"):
            continue
        if q and q not in it["name"].lower() and not any(q in t.lower() for t in it["tags"])                 and not any(q in str(it.get(k) or "").lower() for k in ("title", "artist", "album")):
            continue
        out.append(it)
    sort = f.get("sort") or "new"
    if sort == "old":
        out.sort(key=lambda i: (i["date"], i["rel"]))
    elif sort == "name":
        out.sort(key=lambda i: i["name"].lower())
    elif sort == "size":
        out.sort(key=lambda i: -i["size"])
    elif sort.removesuffix("_desc") in ("title", "artist", "album"):
        # Empty values last (both ways); then by the rest so albums keep a stable order.
        k = sort.removesuffix("_desc")

        def key(i):
            v = str(i.get(k) or "").casefold()
            return (v, str(i.get("album") or "").casefold(), str(i.get("title") or i["name"]).casefold())
        full = sorted((i for i in out if str(i.get(k) or "")), key=key, reverse=sort.endswith("_desc"))
        out[:] = full + [i for i in out if not str(i.get(k) or "")]
    elif sort in ("duration", "bitrate"):
        out.sort(key=lambda i, k=sort: (i.get(k) is None, -(i.get(k) or 0)))
    elif sort == "duration_asc":
        out.sort(key=lambda i: (i.get("duration") is None, i.get("duration") or 0))
    elif sort == "bitrate_asc":
        out.sort(key=lambda i: (i.get("bitrate") is None, i.get("bitrate") or 0))
    else:  # newest first; carousel slides keep their order
        out.sort(key=lambda i: (-i["date"], i["rel"]))
    return out


# ------------------------------------------------------------------ thumbs

def thumb_path(item: dict, px: int = THUMB_PX) -> Path:
    """Where an item's preview at `px` is cached (the shell reads the same, covers.rs)."""
    key = hashlib.sha1(f"{item['path']}|{item['size']}|{item['mtime']}|{px}".encode("utf-8")).hexdigest()
    return app_dir() / "thumbs" / key[:2] / f"{key}.jpg"


def thumb(item: dict, size: int = THUMB_PX) -> str:
    """Cached JPEG preview (data URI) of an image, or of the cover art
    embedded in an audio file; "" otherwise. Cached under Bakin's private
    data folder; the original is only read."""
    path = thumb_file(item, size)
    if not path:
        return ""
    try:
        return "data:image/jpeg;base64," + base64.b64encode(Path(path).read_bytes()).decode()
    except OSError:
        return ""


def thumb_file(item: dict, size: int = THUMB_PX) -> str:
    """The same preview as a file in the cache (made if needed), for the page to load through the
    shell's asset: protocol (PLAN 0.17.1: thousands of base64 previews in the list's JSON weighed
    on the window's memory); "" if there's none."""
    audio = item.get("kind") == "audio"
    if item["ext"] not in THUMBABLE and not audio:
        return ""
    cached = lambda px: thumb_path(item, px)  # noqa: E731
    cache = cached(size)
    if cache.is_file():
        return str(cache)
    try:
        from PIL import Image
        # a bigger preview already made (covers are cached at 320 px, photos at THUMB_PX)
        bigger = next((c for c in (cached(px) for px in (320, THUMB_PX) if px > size) if c.is_file()), None)
        if bigger is not None:
            src = bigger  # a bigger preview is already made: shrinking it is quick
        elif audio:
            from . import audiotags
            art = audiotags.cover(Path(item["path"]))
            if not art:
                raise ValueError("no cover")
            src = io.BytesIO(art)
        else:
            src = item["path"]
        with Image.open(src) as im:
            im.draft("RGB", (size * 2, size * 2))
            im = im.convert("RGB")
            if audio:  # YouTube thumbnails are 16:9 with bars: keep the square middle
                w, h = im.size
                if w > h * 1.2:
                    im = im.crop(((w - h) // 2, 0, (w + h) // 2, h))
            im.thumbnail((size, size))
            buf = io.BytesIO()
            im.save(buf, "JPEG", quality=88 if audio else 82)
        data = buf.getvalue()
    except Exception:
        return ""
    try:
        cache.parent.mkdir(parents=True, exist_ok=True)
        cache.write_bytes(data)
    except OSError:
        return ""
    return str(cache)


# ------------------------------------------------------------ recycle bin

class RecycleError(Exception):
    pass


def _drive_has_recycle_bin(path: Path) -> bool:
    if os.name != "nt":
        return False
    drive = path.drive
    if not drive or drive.startswith("\\\\"):
        return False  # network share: deleting there is permanent
    return ctypes.windll.kernel32.GetDriveTypeW(drive + "\\") == 3  # DRIVE_FIXED


class _SHFILEOPSTRUCTW(ctypes.Structure):
    _fields_ = [("hwnd", ctypes.c_void_p), ("wFunc", ctypes.c_uint), ("pFrom", ctypes.c_wchar_p),
                ("pTo", ctypes.c_wchar_p), ("fFlags", ctypes.c_ushort),
                ("fAnyOperationsAborted", ctypes.c_int), ("hNameMappings", ctypes.c_void_p),
                ("lpszProgressTitle", ctypes.c_wchar_p)]


def _fake_bin() -> Path | None:
    """BAKIN_FAKE_BIN (tests, the smoke): a folder that plays the Recycle Bin, in its $I/$R format
    (the shell's bakin-core::trash reads and writes the same), so the real one is never touched."""
    v = os.environ.get("BAKIN_FAKE_BIN")
    return Path(v) if v else None


def _send_to_fake_bin(path: Path, bin_root: Path) -> None:
    sid = bin_root / "S-1-5-21-bakin-fake"
    sid.mkdir(parents=True, exist_ok=True)
    n = time.time_ns()
    while (sid / f"$R{n % 0xFFFFFF:06X}{path.suffix}").exists() or (sid / f"$I{n % 0xFFFFFF:06X}{path.suffix}").exists():
        n += 1
    name = f"{n % 0xFFFFFF:06X}{path.suffix}"
    filetime = time.time_ns() // 100 + 116444736000000000
    info = struct.pack("<qqqi", 2, path.stat().st_size, filetime, len(str(path)) + 1)
    (sid / f"$I{name}").write_bytes(info + (str(path) + "\0").encode("utf-16-le"))
    try:
        os.replace(path, sid / f"$R{name}")
    except OSError:
        (sid / f"$I{name}").unlink(missing_ok=True)
        raise RecycleError("no se pudo mover a la Papelera de prueba") from None


def send_to_recycle_bin(path: Path) -> None:
    """Move one file to the Recycle Bin. Raises RecycleError, never deletes outright."""
    fake = _fake_bin()
    if fake is not None:
        _send_to_fake_bin(path, fake)
        return
    if not _drive_has_recycle_bin(path):
        raise RecycleError("esta unidad no tiene Papelera de reciclaje; no se borró")
    FO_DELETE = 3
    flags = 0x40 | 0x10 | 0x04 | 0x400 | 0x4000  # ALLOWUNDO, NOCONFIRMATION, SILENT, NOERRORUI, WANTNUKEWARNING
    op = _SHFILEOPSTRUCTW(None, FO_DELETE, str(path) + "\0", None, flags, 0, None, None)
    rc = ctypes.windll.shell32.SHFileOperationW(ctypes.byref(op))
    if rc or op.fAnyOperationsAborted:
        raise RecycleError(f"Windows no pudo enviarlo a la Papelera (código {rc})")
    if path.exists():
        raise RecycleError("sigue en su lugar")


def _read_info(i_file: Path) -> tuple[str, int] | None:
    """Original path and deletion time from a Recycle Bin $I file."""
    try:
        raw = i_file.read_bytes()
        version, _size, deleted = struct.unpack_from("<qqq", raw, 0)
        if version == 2:
            (n,) = struct.unpack_from("<i", raw, 24)
            original = raw[28:28 + 2 * n].decode("utf-16-le")
        elif version == 1:
            original = raw[24:24 + 520].decode("utf-16-le")
        else:
            return None
    except (OSError, struct.error, UnicodeDecodeError):
        return None
    return original.split("\0", 1)[0], deleted


def recycle_bin_index(bin_root: Path) -> dict[str, Path]:
    """Every file in a drive's Recycle Bin by its original path (lower case),
    the most recently deleted one if several. Read once for a whole list:
    looking each file up on its own read the bin once per file."""
    best: dict[str, tuple[int, Path]] = {}
    try:
        sids = [d for d in bin_root.iterdir() if d.is_dir()]
    except OSError:
        return {}
    for sid in sids:
        try:
            infos = list(sid.glob("$I*"))
        except OSError:
            continue  # another user's bin
        for info in infos:
            parsed = _read_info(info)
            if not parsed:
                continue
            key = parsed[0].lower()
            if key in best and best[key][0] >= parsed[1]:
                continue
            data = info.with_name("$R" + info.name[2:])
            if data.exists():
                best[key] = (parsed[1], data)
    return {k: v[1] for k, v in best.items()}


def bin_root_of(original: Path) -> Path:
    """The Recycle Bin of the drive a file was on (tests point it elsewhere)."""
    return _fake_bin() or Path(original.drive + "\\$Recycle.Bin")


def find_in_recycle_bin(original: Path, bin_root: Path | None = None) -> Path | None:
    """The $R file holding `original`, the most recently deleted one if several."""
    bin_root = bin_root or bin_root_of(original)
    return recycle_bin_index(bin_root).get(str(original).lower())


def restore_from_recycle_bin(original: Path, bin_root: Path | None = None) -> None:
    if original.exists():
        raise RecycleError("ya hay un archivo en esa ubicación")
    data = find_in_recycle_bin(original, bin_root)
    if data is None:
        raise RecycleError("ya no está en la Papelera de Windows (¿se vació?)")
    original.parent.mkdir(parents=True, exist_ok=True)
    os.rename(data, original)
    data.with_name("$I" + data.name[2:]).unlink(missing_ok=True)


def delete_items(col: Collection, rels: list[str]) -> tuple[list[str], list[dict]]:
    """Send files to the Recycle Bin and remember them. Returns (done, failed)."""
    done, failed = [], []
    meta = Meta(col)
    for rel in rels:
        p = resolve(col, rel)
        if p is None or not p.is_file():
            failed.append({"rel": rel, "reason": "no se encontró"})
            continue
        size = p.stat().st_size
        try:
            send_to_recycle_bin(p)
        except RecycleError as exc:
            failed.append({"rel": rel, "reason": str(exc)})
            continue
        meta.deleted[rel] = {"at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                             "path": str(p), "size": size}
        done.append(rel)
    if done:
        meta.save()
    return done, failed


def resolve(col: Collection, rel: str) -> Path | None:
    rel = str(rel)
    if not rel or rel.startswith(("/", "\\")) or ":" in rel or ".." in Path(rel).parts:
        return None
    p = col.root / rel
    return p if is_inside(p, col.root) else None
