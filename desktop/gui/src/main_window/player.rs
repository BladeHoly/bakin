//! The player, as the main window sees it (PLAN-1.0 α4 U8): [`Playback`]. The app wires
//! `bakin_media::Player` (its [`Live`](bakin_media) state read at once, commands posted, never
//! waited on the UI thread); [`SamplePlayback`] is the same player on paper, for the sample
//! library, the smoke and the layer-1 tests: it keeps a queue and obeys the same JSON commands
//! (`load`, `toggle`, `skip_secs`, `set {shuffle, shuffle_mode, repeat, ab, sleep}`…), without
//! a sound and without a file.

use std::sync::{Arc, Mutex};

use gpui::SharedString;
use serde_json::{json, Value};

use crate::bakin::player_bar::{Repeat, ShuffleKind};

/// The song playing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowTrack {
    pub id: SharedString,
    pub path: SharedString,
    pub name: SharedString,
    pub title: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    pub fav: bool,
}

impl NowTrack {
    pub fn from_json(t: &Value) -> NowTrack {
        let s = |k: &str| SharedString::from(t.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        NowTrack { id: s("id"), path: s("path"), name: s("name"), title: s("title"), artist: s("artist"), album: s("album"), fav: t.get("fav").and_then(Value::as_bool).unwrap_or(false) }
    }
    /// The title, the file's name or its stem (`title_of`).
    pub fn shown_title(&self) -> SharedString {
        if !self.title.trim().is_empty() {
            return self.title.clone();
        }
        let base = if self.name.is_empty() { self.path.rsplit(['\\', '/']).next().unwrap_or("").to_string() } else { self.name.to_string() };
        match base.rfind('.') {
            Some(i) if i > 0 => base[..i].to_string().into(),
            _ => base.into(),
        }
    }
    /// «{artist} · {album}», or the file's name (`#pl-sub`).
    pub fn subtitle(&self) -> SharedString {
        let parts: Vec<&str> = [self.artist.as_ref(), self.album.as_ref()].into_iter().filter(|s| !s.trim().is_empty()).collect();
        if parts.is_empty() { self.name.clone() } else { parts.join(" · ").into() }
    }
}

/// The sleep timer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sleep {
    #[default]
    Off,
    /// «Al terminar el tema».
    End,
    /// Stops at this unix time.
    At(f64),
}

/// Everything the bar draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayState {
    /// Moves on every change but the time.
    pub version: u64,
    pub track: Option<NowTrack>,
    pub playing: bool,
    pub time: f32,
    pub duration: f32,
    pub volume: f32,
    pub muted: bool,
    pub pos: usize,
    pub count: usize,
    pub shuffle: bool,
    pub shuffle_kind: Option<ShuffleKind>,
    pub repeat: Option<Repeat>,
    pub ab: Option<(f32, f32)>,
    pub sleep: Sleep,
    pub source: SharedString,
}

impl PlayState {
    /// `kind` from the player's `shuffle_mode`.
    pub fn kind_of(mode: &str) -> ShuffleKind {
        match mode {
            "smart" => ShuffleKind::Smart,
            "album" => ShuffleKind::Album,
            "artist" => ShuffleKind::Artist,
            _ => ShuffleKind::Random,
        }
    }
    pub fn mode_of(k: ShuffleKind) -> &'static str {
        match k {
            ShuffleKind::Random => "random",
            ShuffleKind::Smart => "smart",
            ShuffleKind::Album => "album",
            ShuffleKind::Artist => "artist",
        }
    }
    pub fn repeat_of(v: &str) -> Repeat {
        match v {
            "all" => Repeat::All,
            "one" => Repeat::One,
            _ => Repeat::Off,
        }
    }
    pub fn repeat_name(r: Repeat) -> &'static str {
        match r {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }
    /// The player's `state` JSON (the parts the window keeps that `Live` doesn't carry).
    pub fn apply_json(&mut self, st: &Value) {
        if let Some(b) = st.get("shuffle").and_then(Value::as_bool) {
            self.shuffle = b;
        }
        if let Some(m) = st.get("shuffle_mode").and_then(Value::as_str) {
            self.shuffle_kind = Some(Self::kind_of(m));
        }
        if let Some(r) = st.get("repeat").and_then(Value::as_str) {
            self.repeat = Some(Self::repeat_of(r));
        }
        self.ab = st.get("ab").and_then(Value::as_array).and_then(|a| Some((a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32)));
        self.sleep = match st.get("sleep") {
            Some(Value::String(s)) if s == "end" => Sleep::End,
            Some(v) => v.as_f64().map(Sleep::At).unwrap_or(Sleep::Off),
            None => Sleep::Off,
        };
        if let Some(s) = st.get("source").and_then(Value::as_str) {
            self.source = s.to_string().into();
        }
    }
}

/// The player for the main window. `state` answers at once; `queue` may wait on the player (call
/// it off the UI thread); `post` never waits.
pub trait Playback: Send + Sync + 'static {
    fn state(&self) -> PlayState;
    fn post(&self, cmd: Value);
    /// The queue in its playing order (`queue` command): tracks as JSON, and where it is.
    fn queue(&self) -> (Vec<Value>, usize);
    /// Toasts the player asked for (`notice` / `error`, R26), oldest first.
    fn take_notices(&self) -> Vec<String>;
    /// `f` runs (on any thread) after every change but the time: wake the window.
    fn watch(&self, f: Box<dyn Fn() + Send + Sync>);
    /// The song's lyrics: synced lines (seconds, text) or plain text; None without.
    fn lyrics(&self, _id: &str, _path: &str) -> Option<Lyrics> {
        None
    }
    /// The audio settings the player keeps (Configuración › Música): `crossfade` (s), `eq`
    /// (`on`, `gains`), `device` ("" = Windows' default).
    fn audio(&self) -> Value {
        json!({})
    }
    /// The audio outputs: (id, name); Windows' default isn't in the list.
    fn devices(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lyrics {
    Synced(Vec<(f32, SharedString)>),
    Plain(SharedString),
    Instrumental,
}

// ------------------------------------------------------------------ the sample player

#[derive(Default)]
struct Inner {
    /// What `set` was given for the audio (crossfade, eq, device, loudness).
    audio: Value,
    tracks: Vec<Value>,
    state: PlayState,
    notices: Vec<String>,
    watchers: Vec<Box<dyn Fn() + Send + Sync>>,
    /// Every command, in order (layer-1 tests).
    log: Vec<Value>,
}

/// The player on paper (no sound, no file): a queue, a position, the toggles. Time moves only
/// when told (`seek`, `skip_secs`), so tests and screenshots are the same every run.
#[derive(Default, Clone)]
pub struct SamplePlayback(Arc<Mutex<Inner>>);

impl SamplePlayback {
    pub fn new() -> SamplePlayback {
        let p = SamplePlayback::default();
        if let Ok(mut i) = p.0.lock() {
            i.state.volume = 0.8;
            i.state.repeat = Some(Repeat::Off);
            i.state.shuffle_kind = Some(ShuffleKind::Random);
        }
        p
    }
    /// The commands received, in order.
    pub fn log(&self) -> Vec<Value> {
        self.0.lock().map(|i| i.log.clone()).unwrap_or_default()
    }
    pub fn notice(&self, text: &str) {
        if let Ok(mut i) = self.0.lock() {
            i.notices.push(text.to_string());
        }
        self.wake();
    }
    fn wake(&self) {
        if let Ok(i) = self.0.lock() {
            for w in &i.watchers {
                w();
            }
        }
    }
    fn current(i: &mut Inner) {
        let t = i.tracks.get(i.state.pos).cloned();
        i.state.track = t.as_ref().map(NowTrack::from_json);
        i.state.duration = t.as_ref().and_then(|t| t.get("duration")).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        i.state.count = i.tracks.len();
    }
}

impl Playback for SamplePlayback {
    fn state(&self) -> PlayState {
        self.0.lock().map(|i| i.state.clone()).unwrap_or_default()
    }

    fn post(&self, cmd: Value) {
        {
            let Ok(mut i) = self.0.lock() else { return };
            i.log.push(cmd.clone());
            let num = |k: &str| cmd.get(k).and_then(Value::as_f64);
            let at = |k: &str| cmd.get(k).and_then(Value::as_u64).map(|v| v as usize);
            match cmd.get("cmd").and_then(Value::as_str).unwrap_or("") {
                "load" => {
                    i.tracks = cmd.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default();
                    i.state.pos = at("start").unwrap_or(0).min(i.tracks.len().saturating_sub(1));
                    i.state.playing = cmd.get("play").and_then(Value::as_bool).unwrap_or(true) && !i.tracks.is_empty();
                    i.state.time = 0.0;
                    i.state.source = cmd.get("source").and_then(Value::as_str).unwrap_or("").to_string().into();
                    Self::current(&mut i);
                }
                "enqueue" => {
                    let new = cmd.get("tracks").and_then(Value::as_array).cloned().unwrap_or_default();
                    let at = (i.state.pos + 1).min(i.tracks.len());
                    for (k, t) in new.into_iter().enumerate() {
                        i.tracks.insert(at + k, t);
                    }
                    Self::current(&mut i);
                }
                "toggle" => i.state.playing = !i.state.playing && !i.tracks.is_empty(),
                "play" => i.state.playing = !i.tracks.is_empty(),
                "pause" => i.state.playing = false,
                "next" => {
                    if i.state.pos + 1 < i.tracks.len() {
                        i.state.pos += 1;
                        i.state.time = 0.0;
                    }
                    Self::current(&mut i);
                }
                "prev" => {
                    if i.state.time > 3.0 {
                        i.state.time = 0.0;
                    } else if i.state.pos > 0 {
                        i.state.pos -= 1;
                    }
                    Self::current(&mut i);
                }
                "jump" => {
                    if let Some(p) = at("pos").filter(|p| *p < i.tracks.len()) {
                        i.state.pos = p;
                        i.state.time = 0.0;
                        i.state.playing = true;
                    }
                    Self::current(&mut i);
                }
                "seek" => i.state.time = (num("time").unwrap_or(0.0) as f32).clamp(0.0, i.state.duration.max(0.0)),
                "skip_secs" => i.state.time = (i.state.time + num("secs").unwrap_or(0.0) as f32).clamp(0.0, i.state.duration.max(0.0)),
                "remove" => {
                    if let Some(p) = at("pos").filter(|p| *p < i.tracks.len() && *p != i.state.pos) {
                        i.tracks.remove(p);
                        if p < i.state.pos {
                            i.state.pos -= 1;
                        }
                    }
                    Self::current(&mut i);
                }
                "clear_after" => {
                    let keep = i.state.pos + 1;
                    i.tracks.truncate(keep);
                    Self::current(&mut i);
                }
                "move" => {
                    if let (Some(f), Some(t)) = (at("from"), at("to")) {
                        if f < i.tracks.len() && t < i.tracks.len() && f > i.state.pos && t > i.state.pos {
                            let x = i.tracks.remove(f);
                            i.tracks.insert(t, x);
                        }
                    }
                }
                "fav" => {
                    let id = cmd.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                    let v = cmd.get("value").and_then(Value::as_bool).unwrap_or(false);
                    for t in i.tracks.iter_mut().filter(|t| t.get("id").and_then(Value::as_str) == Some(&id)) {
                        t["fav"] = json!(v);
                    }
                    Self::current(&mut i);
                }
                "set" => {
                    if !i.audio.is_object() {
                        i.audio = json!({"crossfade": 0, "eq": {"on": false, "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]}, "device": "", "loudness": false});
                    }
                    for k in ["crossfade", "eq", "device", "loudness"] {
                        if let Some(v) = cmd.get(k) {
                            i.audio[k] = v.clone();
                        }
                    }
                    if let Some(v) = num("volume") {
                        i.state.volume = v.clamp(0.0, 1.0) as f32;
                        i.state.muted = false;
                    }
                    if let Some(m) = cmd.get("muted").and_then(Value::as_bool) {
                        i.state.muted = m;
                    }
                    let mut st = json!({});
                    for k in ["shuffle", "shuffle_mode", "repeat", "source"] {
                        if let Some(v) = cmd.get(k) {
                            st[k] = v.clone();
                        }
                    }
                    // `ab` and `sleep` are replaced whole when given
                    st["ab"] = if cmd.get("ab").is_some() { cmd["ab"].clone() } else { i.state.ab.map(|(a, b)| json!([a, b])).unwrap_or(Value::Null) };
                    if let Some(ab) = st["ab"].as_array() {
                        if ab.len() == 2 && ab[1].as_f64() <= ab[0].as_f64() {
                            st["ab"] = Value::Null;
                        }
                    }
                    st["sleep"] = match cmd.get("sleep") {
                        Some(Value::String(s)) if s == "end" => json!("end"),
                        Some(v) => v.as_f64().filter(|m| *m > 0.0).map(|m| json!(bakin_core::music::now() + m * 60.0)).unwrap_or(Value::Null),
                        None => match i.state.sleep {
                            Sleep::Off => Value::Null,
                            Sleep::End => json!("end"),
                            Sleep::At(t) => json!(t),
                        },
                    };
                    i.state.apply_json(&st);
                }
                _ => {}
            }
            i.state.version += 1;
        }
        self.wake();
    }

    fn queue(&self) -> (Vec<Value>, usize) {
        self.0.lock().map(|i| (i.tracks.clone(), i.state.pos)).unwrap_or_default()
    }

    fn take_notices(&self) -> Vec<String> {
        self.0.lock().map(|mut i| std::mem::take(&mut i.notices)).unwrap_or_default()
    }

    fn watch(&self, f: Box<dyn Fn() + Send + Sync>) {
        if let Ok(mut i) = self.0.lock() {
            i.watchers.push(f);
        }
    }

    fn audio(&self) -> Value {
        self.0.lock().ok().map(|i| i.audio.clone()).filter(Value::is_object).unwrap_or_else(|| json!({"crossfade": 0, "eq": {"on": false, "gains": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]}, "device": ""}))
    }

    fn devices(&self) -> Vec<(String, String)> {
        // two made-up outputs, so Configuración's list can be tried (no sound card is touched)
        vec![("sample-1".into(), "Parlantes de muestra".into()), ("sample-2".into(), "Auriculares de muestra".into())]
    }

    fn lyrics(&self, id: &str, _path: &str) -> Option<Lyrics> {
        // the sample songs: every third one has synced lyrics, the next plain ones, one instrumental
        let n: usize = id.trim_start_matches('s').parse().ok()?;
        match n % 6 {
            0 | 3 => Some(Lyrics::Synced(crate::bakin::sample::lyrics())),
            1 => Some(Lyrics::Plain("Una letra sin tiempos\nque se lee de corrido".into())),
            4 => Some(Lyrics::Instrumental),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str) -> Value {
        json!({"id": id, "path": format!("D:/m/{id}.mp3"), "title": id.to_uppercase(), "duration": 200.0})
    }

    #[test]
    fn the_sample_player_keeps_a_queue_like_the_real_one() {
        let p = SamplePlayback::new();
        p.post(json!({"cmd": "load", "tracks": [t("a"), t("b"), t("c"), t("d")], "start": 1, "source": "Todo"}));
        let s = p.state();
        assert_eq!((s.pos, s.count, s.playing), (1, 4, true));
        assert_eq!(s.track.unwrap().title.as_ref(), "B");
        p.post(json!({"cmd": "skip_secs", "secs": 10}));
        assert_eq!(p.state().time, 10.0);
        // a move never touches what plays or what came before it
        p.post(json!({"cmd": "move", "from": 3, "to": 2}));
        let ids: Vec<String> = p.queue().0.iter().map(|t| t["id"].as_str().unwrap().to_string()).collect();
        assert_eq!(ids, ["a", "b", "d", "c"]);
        p.post(json!({"cmd": "move", "from": 0, "to": 3}));
        assert_eq!(p.queue().0[0]["id"], "a");
        p.post(json!({"cmd": "set", "shuffle": true, "shuffle_mode": "album", "repeat": "one", "ab": [10.0, 30.0], "sleep": "end"}));
        let s = p.state();
        assert!(s.shuffle && s.shuffle_kind == Some(ShuffleKind::Album) && s.repeat == Some(Repeat::One));
        assert_eq!((s.ab, s.sleep), (Some((10.0, 30.0)), Sleep::End));
        // B before A clears it
        p.post(json!({"cmd": "set", "ab": [30.0, 10.0]}));
        assert_eq!(p.state().ab, None);
        p.post(json!({"cmd": "clear_after"}));
        assert_eq!(p.state().count, 2);
    }

    #[test]
    fn a_track_without_tags_shows_its_name() {
        let n = NowTrack::from_json(&json!({"path": r"D:\m\algo bueno.flac"}));
        assert_eq!(n.shown_title().as_ref(), "algo bueno");
        let n = NowTrack::from_json(&json!({"name": "x.mp3", "artist": "A", "album": "B"}));
        assert_eq!(n.subtitle().as_ref(), "A · B");
    }
}
