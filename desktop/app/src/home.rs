//! «En tu casa» in the native app (PLAN 0.21; PLAN-1.0 β): `bakin_core::lan`'s server wired to
//! this binary — the library from the Rust index and music core, stars and plays written by
//! them, covers from the thumbnail cache, lyrics from bakin-media, and a link from the phone
//! straight into this binary's download queue (`lan_download` of the engine, now here).
//!
//! * The pairing code lives in the vault (`lan-code`, DPAPI), the same entry the Tauri shell's
//!   engine used: a phone paired before keeps working. It's registered with the log redactor.
//! * Off unless the user turns it on; it binds only when on. A test copy (`BAKIN_HOME`) serves
//!   only with `BAKIN_LAN_TEST=1`, and then on 127.0.0.1 only (never the network, never a
//!   firewall prompt).
//! * Every link sent from a phone shows a Windows notification on the PC (a test copy writes it
//!   to `notifications.jsonl`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bakin_core::index::Index;
use bakin_core::lan::{self, LanServer, Library, Playlist, Snapshot, Song};
use bakin_core::music::views::{Filters, Music, View};
use bakin_ui::main_window::settings_backup::HomeOps;
use serde_json::{json, Value};

pub const DEFAULT_PORT: u16 = 4533;
const VAULT_CODE: &str = "lan-code";

/// The library the phone sees: the index and the music core of the window (None: the sample
/// library; the phone sees nothing but can still send links).
pub struct NativeLibrary {
    pub data_dir: PathBuf,
    pub index: Option<Arc<Index>>,
    pub music: Option<Arc<Mutex<Music>>>,
    pub dl: Option<Arc<crate::downloads::Runtime>>,
}

struct SnapSongs(Arc<bakin_core::index::Snapshot>);

impl bakin_core::music::Library for SnapSongs {
    fn songs(&self) -> Vec<bakin_core::music::Song> {
        let mut songs: Vec<_> = self.0.items.iter().filter(|i| i.kind == "audio").filter_map(|i| bakin_core::music::Song::from_json(&Value::Object(i.to_json()))).collect();
        // the phone sees the artists the window shows (C915)
        bakin_core::music::tagclean::shown(&mut songs);
        songs
    }
}

impl NativeLibrary {
    fn path_of(&self, id: &str) -> Option<PathBuf> {
        let snap = self.index.as_ref()?.snapshot();
        snap.items.iter().find(|i| i.id == id && i.kind == "audio").map(|i| PathBuf::from(&i.path))
    }
}

impl Library for NativeLibrary {
    fn snapshot(&self) -> Result<Snapshot, String> {
        let (Some(index), Some(music)) = (&self.index, &self.music) else { return Ok(Snapshot::default()) };
        let lib = SnapSongs(index.snapshot());
        let mut m = music.lock().unwrap_or_else(|e| e.into_inner());
        let all = m.songs(&lib);
        let songs = all
            .iter()
            .map(|s| Song {
                id: s.id.clone(),
                path: PathBuf::from(&s.path),
                title: if s.title.is_empty() { Path::new(&s.name).file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default() } else { s.title.clone() },
                artist: s.artist.clone(),
                album: s.album.clone(),
                duration: s.duration.unwrap_or(0.0) as u32,
                track: None,
                year: None,
                size: s.size.unwrap_or(0.0) as u64,
                suffix: s.ext.trim_start_matches('.').to_lowercase(),
                bitrate: s.bitrate.map(|b| b as u32),
                starred: s.fav,
                plays: s.plays.max(0) as u32,
                added: s.date,
            })
            .collect();
        let playlists = m
            .playlists
            .list()
            .into_iter()
            .map(|p| {
                let ids = m.query(&lib, &Filters::default(), &View::with("playlist", &p.id)).into_iter().map(|s| s.id).collect();
                Playlist { id: p.id.clone(), name: p.name.clone(), song_ids: ids }
            })
            .collect();
        Ok(Snapshot { songs, playlists })
    }

    fn star(&self, song_id: &str, on: bool) -> Result<(), String> {
        let index = self.index.as_ref().ok_or("no library")?;
        if self.path_of(song_id).is_none() {
            return Err("unknown song".into());
        }
        index.set_favorite(&[song_id.to_string()], on);
        Ok(())
    }

    fn scrobble(&self, song_id: &str) -> Result<(), String> {
        let music = self.music.as_ref().ok_or("no library")?;
        if self.path_of(song_id).is_none() {
            return Err("unknown song".into());
        }
        music.lock().unwrap_or_else(|e| e.into_inner()).record_play(song_id);
        Ok(())
    }

    fn cover(&self, song_id: &str, size: u32) -> Option<Vec<u8>> {
        let path = self.path_of(song_id)?;
        let size = if size == 0 { 640 } else { size.clamp(64, 640) };
        let item = bakin_core::thumbs::Item::of(&path)?;
        let file = bakin_core::thumbs::thumb_file(&self.data_dir, &item, bakin_core::thumbs::Size::Fit(size)).ok()?;
        // only a file of Bakin's own cache, never a path from anywhere else
        file.starts_with(self.data_dir.join("thumbs")).then(|| std::fs::read(&file).ok()).flatten()
    }

    fn lyrics(&self, song_id: &str) -> Option<String> {
        bakin_media::lyrics::find(&self.data_dir, &self.path_of(song_id)?).filter(|t| !t.is_empty())
    }

    /// The phone's link goes straight to the queue, with that site's preset or the default one
    /// (the user's call, 2026-11-07), and the PC always says so.
    fn link(&self, url: &str) -> Result<(), String> {
        let url = url.trim();
        if !bakin_core::mediadl::is_web_url(url) {
            return Err("Eso no es un enlace.".into());
        }
        let dl = self.dl.as_ref().ok_or("Esta copia de Bakin no tiene cola de descargas.")?;
        let r = dl.start_link(url, &json!({}));
        if r["ok"].as_bool() == Some(true) {
            // a download nobody started here (security review 2026-11-07: anyone with the
            // Wi-Fi and the code could send one): always said on the PC
            let title = bakin_core::i18n::tr("Bakin: un enlace desde el teléfono").into_owned();
            let _ = bakin_core::notify::show(&self.data_dir, &title, &phone_link_body(url));
            Ok(())
        } else {
            Err(r["error"].as_str().unwrap_or("Bakin no pudo ponerlo en la cola.").to_string())
        }
    }
}

/// The notification's text: the site and the start of the path, short enough for a toast.
pub fn phone_link_body(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let short: String = rest.chars().take(60).collect();
    let dots = if rest.chars().count() > 60 { "…" } else { "" };
    format!("{} {short}{dots}", bakin_core::i18n::tr("En la cola:"))
}

/// The address the phone opens: the first one on the network; in a test copy, the loopback one.
pub fn phone_address(addrs: &[String], loopback: bool) -> Option<String> {
    addrs.iter().find(|a| !a.starts_with("127.")).cloned().or_else(|| if loopback { addrs.first().cloned() } else { None })
}

/// The pairing code from the vault (a new one when there's none, or an old 8-character one).
pub fn code(data_dir: &Path, new: bool) -> Result<String, String> {
    let have = if new { None } else { bakin_core::vault::get(data_dir, VAULT_CODE).ok().flatten().map(|b| String::from_utf8_lossy(&b).into_owned()) };
    let code = match have.filter(|c| lan::is_code(c)) {
        Some(c) => c,
        None => {
            let c = lan::new_code()?;
            bakin_core::vault::put(data_dir, VAULT_CODE, c.as_bytes()).map_err(|e| e.to_string())?;
            c
        }
    };
    // never in a log, whatever prints it: as shown, without its dashes, and in lower case (B5, C590)
    let bare = code.replace('-', "");
    for form in [code.clone(), code.to_lowercase(), bare.clone(), bare.to_lowercase()] {
        bakin_core::redact::register_secret(&form);
    }
    Ok(code)
}

pub struct AppHome {
    pub data_dir: PathBuf,
    pub lib: Arc<NativeLibrary>,
    server: Mutex<Option<LanServer>>,
    error: Mutex<Option<String>>,
    /// One switch, code change or start at a time (a double click must not start two servers
    /// or make two codes).
    op: Mutex<()>,
}

impl AppHome {
    pub fn new(data_dir: PathBuf, lib: NativeLibrary) -> Arc<AppHome> {
        Arc::new(AppHome { data_dir, lib: Arc::new(lib), server: Mutex::new(None), error: Mutex::new(None), op: Mutex::new(()) })
    }

    fn port(&self) -> u16 {
        bakin_core::settings::load(&self.data_dir).get("lan_port").and_then(Value::as_u64).filter(|p| (1024..=65535).contains(p)).map(|p| p as u16).unwrap_or(DEFAULT_PORT)
    }

    fn start(&self) -> Result<(), String> {
        if !lan::test_copy_may_serve() {
            return Err("Una copia de prueba no comparte en la red (BAKIN_LAN_TEST=1 la deja en 127.0.0.1).".into());
        }
        let port = self.port();
        let server = LanServer::start_on(port, code(&self.data_dir, false)?, self.lib.clone(), lan::loopback_only())
            .map_err(|e| format!("No se pudo abrir el puerto {port} ({e}). ¿Otro programa lo usa?"))?;
        *self.server.lock().unwrap() = Some(server);
        Ok(())
    }

    fn stop(&self) {
        if let Some(s) = self.server.lock().unwrap().take() {
            s.stop();
        }
    }

    /// At start: back on if it was on (only where it may serve).
    pub fn autostart(self: &Arc<Self>) {
        let on = bakin_core::settings::load(&self.data_dir).get("lan_enabled").and_then(Value::as_bool).unwrap_or(false);
        if on && lan::test_copy_may_serve() {
            let me = self.clone();
            std::thread::Builder::new()
                .name("bakin-lan-start".into())
                .spawn(move || {
                    let _op = me.op.lock().unwrap_or_else(|e| e.into_inner());
                    if let Err(e) = me.start() {
                        *me.error.lock().unwrap() = Some(format!("No se pudo compartir en la red de casa al arrancar: {e}"));
                    }
                })
                .ok();
        }
    }

    fn save_enabled(&self, on: bool) {
        let mut ch = serde_json::Map::new();
        ch.insert("lan_enabled".into(), json!(on));
        let _ = bakin_core::settings::set(&self.data_dir, &ch);
    }
}

impl HomeOps for AppHome {
    fn status(&self) -> Value {
        let addrs: Vec<String> = self.server.lock().unwrap().as_ref().map(|s| s.addresses().iter().map(|a| a.to_string()).collect()).unwrap_or_default();
        let running = !addrs.is_empty();
        let loopback = lan::loopback_only();
        let addr = phone_address(&addrs, loopback);
        let url = addr.as_ref().map(|a| format!("http://{a}")).unwrap_or_default();
        let code = if running { code(&self.data_dir, false).unwrap_or_default() } else { String::new() };
        json!({"running": running, "addresses": addrs, "private": addrs.iter().any(|a| !a.starts_with("127.")), "loopback": loopback,
               "url": url, "code": code, "error": self.error.lock().unwrap().clone()})
    }

    fn set(&self, on: bool) -> Value {
        let _op = self.op.lock().unwrap_or_else(|e| e.into_inner());
        // already as asked (a second click, the switch drawn late): nothing to redo
        if on == self.server.lock().unwrap().is_some() {
            drop(_op);
            self.save_enabled(on);
            return self.status();
        }
        self.stop();
        let err = if on { self.start().err() } else { None };
        // saved on only when it really started: the switch tells the truth
        self.save_enabled(on && err.is_none());
        *self.error.lock().unwrap() = err;
        self.status()
    }

    fn new_code(&self) -> Value {
        let _op = self.op.lock().unwrap_or_else(|e| e.into_inner());
        let running = self.server.lock().unwrap().is_some();
        let err = code(&self.data_dir, true).err().or_else(|| {
            if running {
                self.stop();
                self.start().err()
            } else {
                None
            }
        });
        *self.error.lock().unwrap() = err;
        self.status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C431: the code is kept (the same one each time) until «Cambiar el código».
    #[test]
    fn the_code_stays_until_changed() {
        let t = tempfile::tempdir().unwrap();
        let a = code(t.path(), false).unwrap();
        assert!(lan::is_code(&a), "{a}");
        assert_eq!(code(t.path(), false).unwrap(), a);
        let b = code(t.path(), true).unwrap();
        assert_ne!(a, b);
        assert_eq!(code(t.path(), false).unwrap(), b);
    }

    #[test]
    fn the_phone_gets_the_network_address() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(phone_address(&a(&["127.0.0.1:4533", "192.168.1.20:4533"]), false), Some("192.168.1.20:4533".into()));
        assert_eq!(phone_address(&a(&["127.0.0.1:4533"]), false), None);
        assert_eq!(phone_address(&a(&["127.0.0.1:4533"]), true), Some("127.0.0.1:4533".into()));
        assert_eq!(phone_address(&[], true), None);
    }

    #[test]
    fn the_notification_names_the_site_briefly() {
        assert!(phone_link_body("https://youtu.be/abc").ends_with(" youtu.be/abc"));
        let long = format!("https://example.com/{}", "x".repeat(200));
        assert!(phone_link_body(&long).ends_with('…') && phone_link_body(&long).chars().count() < 80);
    }

    #[test]
    fn a_link_that_isnt_one_is_refused_without_a_queue() {
        let lib = NativeLibrary { data_dir: std::env::temp_dir(), index: None, music: None, dl: None };
        assert_eq!(lib.link("javascript:alert(1)").unwrap_err(), "Eso no es un enlace.");
        assert!(lib.snapshot().unwrap().songs.is_empty());
    }
}
