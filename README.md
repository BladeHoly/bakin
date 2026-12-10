# Bakin

> **En español:** Bakin es una app para Windows 10 y 11 que junta tu música y
> tus fondos de pantalla: baja fondos de Wallhaven, música y video de los sitios
> que soporta yt-dlp, y los reproduce y ordena en tu PC, sin cuentas ni nube.
> Descarga: [Releases](https://github.com/BladeHoly/bakin/releases/latest).

Your music and wallpaper library on your PC (Windows 10 and 11).

* **Wallpapers** from [wallhaven.cc](https://wallhaven.cc) through its public
  API: search by tags, pick for each monitor (vertical ones too), download
  with their tags. SFW by default, «sketchy» only when asked, never NSFW.
* **Music and video** from any site [yt-dlp](https://github.com/yt-dlp/yt-dlp)
  supports, with presets, a queue, a daily limit and download hours; a
  YouTube Music catalogue to browse and pick from.
* **A library** of what Bakin downloads plus your own folders: favourites,
  tags, a Recycle-Bin-safe delete, and conversions (images, audio, video).
* **Bakin Música**: a native player (Rust), playlists, mixes, even volume,
  an equalizer, synced lyrics, a mini player, and «En tu casa» to listen from
  your phone on the home network.

The interface is in Spanish and English.

## Download

Windows 10 and 11 (64-bit): the installer of the
[latest release](https://github.com/BladeHoly/bakin/releases/latest).
Earlier versions (0.4–0.13), from before the code was opened, are in
[BladeHoly/bakin-releases](https://github.com/BladeHoly/bakin-releases/releases).
Installed copies update themselves, after asking.

Releases are built by this repository's public workflow and, once SignPath
Foundation accepts the project, signed through it: see
[Open source and code signing](#open-source-and-code-signing).

## Layout

* `desktop/` — the app, in Rust: `app` (the `bakin` binary), `core` (library,
  downloads, updater, «En tu casa», no UI), `gui` (the interface, on GPUI) and
  `media` (the player, media keys, covers and lyrics). `desktop/ui` only keeps
  data the build reads: glass-midas's tokens, the English table (`i18n/en.js`),
  `tokens.css` and the changelog Bakin shows in «Novedades».
* `bakin/` — Python: `catalog_engine.py` is `bakin-catalog`, the small helper
  that answers YouTube Music's catalogue and Spotify's track names; the rest is
  the 0.x engine, kept as the reference the Rust port is tested against.
* `packaging/` — the native installer (`installer/bakin.nsi`), the catalogue
  freeze, the UI smoke test, the release script, third-party notices.
* `tools/` — Go tools for development and tests (the icon set, the English
  table, the update test).
* `docs/` — architecture notes and QA scenarios.
* `.github/workflows/release.yml` — the build that produces every release.

## Develop

```powershell
python -m venv .venv; .venv\Scripts\pip install -e .[test]
.venv\Scripts\python -m pytest
cd desktop; cargo test --workspace
$env:BAKIN_HOME = "$env:TEMP\bakin-dev"; $env:BAKIN_MUTE = '1'; cargo run -p bakin   # a copy with its own data
```

The UI smoke test (`pwsh -File packaging\ui-smoke.ps1`) builds Bakin with its
test probe and drives a throwaway copy of it (its own data folder, muted), never
your installed Bakin.

## Build

On Windows 10/11 with Python 3.11 or newer, stable Rust, NSIS 3.08+ and Visual
Studio Build Tools («Desktop development with C++»):

```powershell
python -m venv .venv
.venv\Scripts\pip install -e . pyinstaller
.\packaging\build-bootloader.ps1   # PyInstaller's bootloader, built locally
.\packaging\build-catalog.ps1      # the catalogue helper: desktop\engine-dist\bakin-catalog
.venv\Scripts\python packaging\notices.py   # THIRD-PARTY-NOTICES.md
cd desktop; cargo build --release -p bakin; cd ..
.\packaging\build-installer.ps1 -Exe desktop\target\release\bakin.exe `
    -Out desktop\target\release\Bakin-setup.exe -CatalogDir desktop\engine-dist\bakin-catalog
```

No WebView2 and no Node.js are needed to build or run Bakin (the release
signs updates with the Tauri CLI's signer only: `desktop/package.json`).

Published versions are not built on anyone's PC: the public
[`release.yml`](.github/workflows/release.yml) workflow builds them on
GitHub's runners and leaves a draft release that a person reviews and
publishes.

## License

Bakin's source code is under the **MIT** license ([`LICENSE`](LICENSE)), and
so is everything in the installer that is built from it: `bakin.exe` and the
catalogue helper (`bakin-catalog.exe`, which carries no GPL package).
PyInstaller's bootloader inside the helper is GPL-2.0-or-later with its
exception for programs under any license. Every dependency's license is in
[`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md), which is also installed
with the app. yt-dlp, ffmpeg and deno don't ship with Bakin: they are
downloaded from their official releases on your PC when needed.
## Open source and code signing

<!-- Pending SignPath Foundation's acceptance: when it arrives, move the
next line out of this comment and delete the «pending» line below it.
Free code signing provided by SignPath.io, certificate by SignPath Foundation
-->
*Code signing: application pending with SignPath Foundation.*

Code signing policy:

* Only versions built by this repository's public
  [`release.yml`](.github/workflows/release.yml) workflow, on GitHub's
  runners, from this repository's code, are signed.
* Roles — **Committer**, **Reviewer** and **Approver**:
  [BladeHoly](https://github.com/BladeHoly). Every signing request is
  approved by a person, and the workflow only leaves a draft release.
* Besides Authenticode, in-app updates carry their own signature (minisign),
  which Bakin verifies before installing.

## Privacy

Bakin has no accounts, no servers of its own and sends no telemetry (an
optional performance log for development, off by default, stays on your PC:
see SECURITY.md). It only
connects when you ask it to or when you turned the option on:

* **Wallhaven** (wallhaven.cc): wallpaper searches and downloads; the API
  key, if you set one, only goes to its API.
* **Music and video sites** yt-dlp supports (YouTube, etc.): only the links
  you paste or pick.
* **YouTube Music catalogue**: when you search or open an artist or album.
* **Spotify**: only the public page of a link you paste, to read the track
  list.
* **MusicBrainz** and Cover Art Archive (if you turn it on): title, artist and
  length, to complete tags and covers.
* **LRCLIB** (if you turn it on): title, artist, album and length, for lyrics.
* **GitHub**: checking for Bakin updates and downloading yt-dlp, ffmpeg and
  deno.
* **«En tu casa»**: the server for listening from other devices only opens on
  your home network, and only when you turn it on.

Nothing else leaves your PC. See also [`SECURITY.md`](SECURITY.md) and the
extension's policy ([`extension/PRIVACY.md`](extension/PRIVACY.md)).
