//! The main window's player (PLAN-1.0 α4 U8): `bakin_media::Player` behind
//! `bakin_ui::main_window::Playback`. The state is `Live` (read at once) plus the player's last
//! `state` event (shuffle, repeat, A–B, the timer, the source); `notice`/`error` become toasts;
//! plays and skips are written by the music core ([`Counts`]: `plays.json`, `skips.json`), not
//! the `*-pending.jsonl` lines the engine used to add up.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bakin_media::{Live, Options, Player};
use bakin_ui::main_window::player::{Lyrics, NowTrack, PlayState, Playback};
use gpui::SharedString;

use crate::library::Counts;
use serde_json::{json, Value};

type Watchers = Arc<Mutex<Vec<Box<dyn Fn() + Send + Sync>>>>;

pub struct MediaPlayback {
    player: Arc<Player>,
    live: Arc<Live>,
    data_dir: PathBuf,
    last: Arc<Mutex<Value>>,
    notices: Arc<Mutex<Vec<String>>>,
    watchers: Watchers,
}

impl MediaPlayback {
    pub fn start(data_dir: &Path, counts: Counts) -> MediaPlayback {
        let last: Arc<Mutex<Value>> = Arc::new(Mutex::new(json!({})));
        let notices: Arc<Mutex<Vec<String>>> = Arc::default();
        let watchers: Watchers = Arc::default();
        let player = {
            let (last, notices, watchers) = (last.clone(), notices.clone(), watchers.clone());
            Arc::new(Player::start_with(
                move |kind, data| {
                    match kind {
                        "played" => counts.played(data["id"].as_str().unwrap_or_default()),
                        "skipped" => counts.skipped(data["id"].as_str().unwrap_or_default()),
                        "state" => {
                            if let Ok(mut l) = last.lock() {
                                *l = data;
                            }
                        }
                        "notice" | "error" => {
                            if let Ok(mut n) = notices.lock() {
                                n.push(data["message"].as_str().unwrap_or_default().to_string());
                            }
                        }
                        _ => return,
                    }
                    if let Ok(w) = watchers.lock() {
                        for f in w.iter() {
                            f();
                        }
                    }
                },
                Options { time_events: false },
            ))
        };
        let live = player.live();
        {
            let watchers = watchers.clone();
            live.watch(move || {
                if let Ok(w) = watchers.lock() {
                    for f in w.iter() {
                        f();
                    }
                }
            });
        }
        // the state the player starts with (shuffle, repeat… from player.json)
        if let Ok(st) = player.call(json!({"cmd": "state"})) {
            if let Ok(mut l) = last.lock() {
                *l = st;
            }
        }
        MediaPlayback { player, live, data_dir: data_dir.to_path_buf(), last, notices, watchers }
    }

    /// Where the music was, on disk (quitting).
    pub fn save(&self) {
        let _ = self.player.call(json!({"cmd": "save"}));
    }

    /// The keyboard's and the mouse's media keys and Windows' media overlay (the volume flyout,
    /// the lock screen) for this player (QA C1010). The main window never had them: only
    /// `bakin --mini` (a test/dev path) made the controls, so Windows didn't know Bakin played
    /// anything and play/pause/next/previous went nowhere. Made on a thread of its own (the
    /// controls' hidden window and message loop; nothing of it on the window's thread), kept as
    /// long as the player; Windows is told the song and whether it plays on every change.
    /// Returns whether it was asked for (never in a silent test copy: its media keys are the
    /// user's).
    #[cfg(windows)]
    pub fn media_keys(&self, data_dir: &Path) -> bool {
        if !bakin_media::smtc::wanted() {
            return false;
        }
        let (player, live, dir) = (self.player.clone(), self.live.clone(), data_dir.to_path_buf());
        let _ = std::thread::Builder::new().name("bakin-media-keys-start".into()).spawn(move || {
            let p = player.clone();
            let Some(smtc) = bakin_media::smtc::Smtc::create(
                move |cmd| p.post(json!({ "cmd": cmd })),
                move |_, path| bakin_media::covers::cached_in(&dir, path).or_else(|| bakin_core::thumbs::cover(Path::new(path))),
            ) else {
                tracing::warn!("media keys: Windows' media controls aren't available");
                return;
            };
            let s = smtc.clone();
            let l = live.clone();
            live.watch(move || {
                let snap = l.snapshot();
                s.update_from(snap.track.as_deref(), snap.playing);
            });
            let snap = live.snapshot();
            smtc.update_from(snap.track.as_deref(), snap.playing);
            tracing::info!("media keys: Bakin is a media source for Windows");
            // the watcher holds a clone: the controls live as long as the player
        });
        true
    }
}

impl Playback for MediaPlayback {
    fn state(&self) -> PlayState {
        let s = self.live.snapshot();
        let mut st = PlayState {
            version: s.version,
            track: s.track.as_deref().map(|t| NowTrack {
                id: t.id.clone().into(),
                path: t.path.clone().into(),
                name: t.name.clone().into(),
                title: t.title.clone().into(),
                artist: t.artist.clone().into(),
                album: t.album.clone().into(),
                fav: t.fav,
            }),
            playing: s.playing,
            time: s.time as f32,
            duration: s.duration.unwrap_or(0.0) as f32,
            volume: s.volume,
            muted: s.muted,
            pos: s.pos,
            count: s.count,
            ..PlayState::default()
        };
        if let Ok(l) = self.last.lock() {
            st.apply_json(&l);
        }
        st
    }

    fn post(&self, cmd: Value) {
        self.player.post(cmd);
    }

    fn queue(&self) -> (Vec<Value>, usize) {
        match self.player.call(json!({"cmd": "queue"})) {
            Ok(q) => (q.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default(), q.get("pos").and_then(Value::as_u64).unwrap_or(0) as usize),
            Err(_) => (vec![], 0),
        }
    }

    fn take_notices(&self) -> Vec<String> {
        self.notices.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
    }

    fn watch(&self, f: Box<dyn Fn() + Send + Sync>) {
        if let Ok(mut w) = self.watchers.lock() {
            w.push(f);
        }
    }

    fn audio(&self) -> Value {
        let l = self.last.lock().map(|l| l.clone()).unwrap_or_default();
        json!({ "crossfade": l.get("crossfade").cloned().unwrap_or(json!(0)), "eq": l.get("eq").cloned().unwrap_or(json!({"on": false, "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]})), "device": l.get("device").cloned().unwrap_or(json!("")), "loudness": l.get("loudness").cloned().unwrap_or(json!(false)) })
    }

    fn devices(&self) -> Vec<(String, String)> {
        let Ok(v) = self.player.call(json!({"cmd": "devices"})) else { return Vec::new() };
        v.get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|d| match d {
                Value::String(s) => Some((s.clone(), s.clone())),
                o => Some((o.get("id")?.as_str()?.to_string(), o.get("name").and_then(Value::as_str).unwrap_or_default().to_string())),
            })
            .collect()
    }

    fn lyrics(&self, _id: &str, path: &str) -> Option<Lyrics> {
        let text = bakin_media::lyrics::find(&self.data_dir, Path::new(path))?;
        let lrc = bakin_media::lyrics::parse_lrc(&text);
        if !lrc.synced.is_empty() {
            return Some(Lyrics::Synced(lrc.synced.iter().map(|(t, l)| (*t as f32, SharedString::from(l.clone()))).collect()));
        }
        let plain = lrc.plain.trim();
        if plain.is_empty() {
            None
        } else if plain.eq_ignore_ascii_case("[instrumental]") {
            Some(Lyrics::Instrumental)
        } else {
            Some(Lyrics::Plain(plain.to_string().into()))
        }
    }
}
