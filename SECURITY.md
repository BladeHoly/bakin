# Security

## Reporting a problem

Use GitHub's private vulnerability reporting on this repository («Security» ›
«Report a vulnerability»). Please don't open a public issue for it.

## What Bakin keeps

* **No passwords and no accounts.** Wallhaven works without a key (public,
  SFW and «sketchy» content only, never NSFW). An **API key is optional**
  (to list and follow your own collections): it is kept in the Windows
  Credential Manager (`bakin-wallhaven`), never in a file, a log or the
  window; it is sent only to wallhaven.cc's API (`X-API-Key`), never to its
  image servers, and the log redactor scrubs it. «Quitar la clave» deletes it.
* **Cookies only if you choose them**, for the yt-dlp presets that need them.
  Imported cookies are kept encrypted with Windows DPAPI in Bakin's data
  folder (`vault\`), tied to your Windows user. yt-dlp gets a plain copy only
  while it runs; the copy is overwritten with zeros and deleted afterwards,
  and leftovers are swept at start. Cookies never go into downloads, logs,
  error messages, backups or the window; Bakin only reads their names,
  domains and expiry to warn when they stop working.
* **Backups** (`.zip`) never carry cookies, keys, the vault or logs. Importing
  one only adds: it never deletes, never turns on the home server, online
  lookups or another download folder, and presets it brings arrive with
  cookies off. Before importing, Bakin names the folders, follows and presets
  it would add, and says when the copy comes from another version, was
  imported already or is incomplete. A copy with an entry Bakin doesn't know or
  a path that leaves its folder is refused before anything changes. Each import
  first saves a copy of what's there (`backups\before-import-*.zip`) and an
  undo journal (`backups\undo-*`, in Bakin's private data folder): «Deshacer»
  writes back only the files that import touched, inside the data folder or a
  collection's `.bakin-meta.json`.

## What leaves your PC

No telemetry is ever sent and there are no servers of Bakin's own (the optional
performance log below stays on your PC). Bakin connects only when you ask or
when you turned an option on:

* **Wallhaven** (wallhaven.cc): searches and downloads. Search thumbnails
  (`th.wallhaven.cc`) and YouTube thumbnails (`i.ytimg.com`) load straight
  into the window.
* **Sites yt-dlp supports** (YouTube, etc.): only the links you paste or pick.
  For YouTube, yt-dlp runs the site's own JavaScript challenge in **Deno**
  with no permissions (no files, no network of its own).
* **YouTube Music catalogue**: when you search or open an artist or album
  (no account).
* **Spotify**: only the public embed page of a link you paste, to read the
  track list. Spotify serves that page only to browsers, so Bakin presents a
  browser's User-Agent there; no account and no cookies.
* **MusicBrainz** and Cover Art Archive (if you turn it on): title, artist and
  length of the songs you pick, and the found release's id for its cover.
  **LRCLIB** (if you turn it on): title, artist, album and length. Both are off
  by default; where they're used, Bakin says what would be sent and asks before
  turning them on. Each request names Bakin in its User-Agent and carries
  nothing else about you (no file names, folders or accounts). MusicBrainz gets
  at most one request a second; a «busy» answer (503/429) stops the lookup and
  nothing more is asked for a minute (or as long as the site says), never
  retried in a loop. Covers found stay in memory until you apply them; lyrics
  are saved as `.lrc` files next to the song (or in Bakin's data folder).
* **GitHub**: Bakin's updates and the yt-dlp, ffmpeg and Deno downloads.

The first time Bakin opens, its welcome shows this same list; in the 1.0's
native window it's also in Configuración › General › «Qué sale de tu PC», with
each switch's state.

**«Refractar el escritorio»** (Settings › Appearance, the 1.0's native window) is off unless you
turn it on: Bakin would look at what's behind its window only to bend it in its glass. The rules
are tested in the code (`desktop/gui/src/refract.rs`): only while Bakin is in sight (never with a
game or a full-screen app in front, on the lock screen, over Remote Desktop or in game mode), the
picture stays on the graphics card and is never read back, nothing is saved or sent, and a major
update turns the switch off again. This version doesn't capture anything yet.

## «En tu casa» (the home server)

Off by default, and it opens its port only while it's on. When on, it listens
only on private network addresses (never the internet, never `0.0.0.0`) and
answers only devices that send the pairing code: 12 characters from the
system's random source, kept encrypted in the vault, never one of your
passwords, and scrubbed from logs. «Cambiar el código» locks every phone out.
Ten wrong codes in a minute make that address wait a minute; thirty from all
addresses together hold back every device that hasn't logged in before. Test
copies of Bakin (`BAKIN_HOME`) only ever listen on 127.0.0.1, and the native
app's test copies serve only when asked (`BAKIN_LAN_TEST=1`). It answers only
requests addressed to the PC's own address or name (a web page can't reach it
by pointing its own name at your PC), and a link sent from a phone can't point
at the PC itself (`127.0.0.1`, `localhost`, link-local addresses).

It speaks plain HTTP, like every Subsonic server: **use it only on a network
you trust.** Anyone on the same Wi-Fi who has the code, or captures a phone's
request, can listen to your library and send links that Bakin downloads.
Every link sent from a phone shows a Windows notification on the PC.

## Tools

yt-dlp, ffmpeg and Deno come from their projects' official GitHub releases,
checked against the SHA-256 sums published with each release before they
run, with a size cap on each download. That protects against broken or swapped downloads, not against a
compromised release upstream: Bakin trusts those projects. If a tool isn't in
Bakin's folder, the one on your `PATH` is used, and Configuración says so.

## Logs

Logs are written to `%LOCALAPPDATA%\BakinData\logs\` (`bakin.log` for the
engine, `shell.log` for the 1.0 native app), outside the repository, rotated at
2 MB with three old copies. Every log record, including third-party library
logs, panics and exception tracebacks, and the raw yt-dlp lines shown in the
window, goes through a redactor that removes session cookies (YouTube/Google
ones included), cookies.txt lines, tokens in URLs, a password inside a URL, the
pairing code and the home server's credentials, and anything shaped like
`Cookie:` or `Authorization:` headers. The same redactor (cookies in any form,
a proxy's password, `key=` and signed-URL parameters, bearer tokens, the
pairing code with or without dashes) runs on yt-dlp's lines and errors before
the window, the download history or the test probe see them.

## Development Performance Telemetry (local only)

Off by default in every build. Configuración › General › Desarrollo ›
«Telemetría de rendimiento (desarrollo)» («Development Performance Telemetry»)
turns it on for someone who wants real timings of their own Bakin; turned off,
it stops at once. While it's on, Bakin writes timings to
`%LOCALAPPDATA%\BakinData\logs\perf.jsonl` (rotated at 5 MB with three old
copies) and nowhere else: **there is no network code in it, nothing leaves the
PC**, and `tools/perfreport` only reads the file.

What a record holds: the name of an action or screen from a fixed list in
Bakin's code (`music.songs`, `settings.general`, `library.scan`…), durations,
counts and sizes (rows shown, songs in the library, MB of memory). Never song
titles, artists, albums, file names or paths, playlist or folder names, what
you search (only its length), links or URLs. The code accepts only literal
names, checks each name again on the way out and runs every line through the
log redactor; a test feeds it titles, paths and URLs and checks none comes out.
While it's off nothing is measured and the file isn't written (release.ps1
checks a fresh profile has it off and writes nothing).

## Links and the browser extension

A `bakin://` link only ever opens «Descargar» with its web link filled in (or
takes the extension's cookies); a start that carries a link does nothing else,
whatever else is on its command line. The second Bakin hands its link to the
first one over a pipe that only this Windows user can open. Only Bakin's own
extension (its fixed id) can talk to the native-messaging host.

## Installing and uninstalling

The 1.0 installer is per user (no administrator rights) and needs no WebView2.
Installing or updating never touches Bakin's data folder. Uninstalling asks
whether to delete your Bakin data too (no by default; a silent uninstall keeps
it): if you say yes, the data folder goes to the Recycle Bin, the vault with
the cookies is deleted for good, and a download or library folder inside it is
never touched. The Wallhaven key stays in the Credential Manager until you
remove it (Configuración › Cuentas). The uninstaller removes only the registry
keys and shortcuts that point at its own install. Installing into a folder that
already has things of yours never moves or deletes them: only a Bakin already
there is replaced.

## Things Bakin will not do

Circumvent MFA, CAPTCHAs, bot checks or rate limits; rotate IPs or proxies;
store passwords. When a site says to slow down (429, «not a bot» checks),
Bakin stops and waits instead of retrying.

## Updates

In-app updates are signed (minisign): Bakin checks the signature before
installing, and never installs without «Actualizar ahora» or while a download
is running. The signature has to be for the version the feed announces (an
old signed package can't come back as a new number), the helper unpacks the
exact bytes it checked, and the new Bakin has to answer that same version or
the old one comes back.

The release is built on GitHub with every action pinned to a commit and NSIS
checked file by file against pinned SHA-256 sums before it builds the
installer; nothing of the release build comes from a cache.

From 1.0 the feed offers two packages signed with the same key: the installer
(what a 0.x Bakin updates with; its updater checks the signature with the key it
already has, then runs the installer) and the native app's own package. A
tampered or cut download is refused and nothing runs. If the installer fails
halfway, the Bakin that was there stays as it was and opens again. Only the
1.0 installer and package are published; the old app is no longer built. The
only Python they carry is the catalogue engine (`engine\bakin-catalog\`:
requests and ytmusicapi), which starts only while you search the catalogue or
match a Spotify list.
