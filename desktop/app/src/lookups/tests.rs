//! The lookups' rules with a fake network (never the real services): nothing leaves while a
//! setting is off, a run stops on 503/429 or without a connection, matches never replace the
//! user's own tags unticked, lyrics land in the engine's files.

use std::collections::VecDeque;
use std::sync::Mutex;

use bakin_core::net::{Answer, Fetch, NetError, Request};
use serde_json::{json, Value};

use super::*;

/// Answers by URL prefix, in order; every request kept.
#[derive(Default)]
struct FakeNet {
    routes: Mutex<Vec<(String, VecDeque<Result<Answer, NetError>>)>>,
    calls: Mutex<Vec<Request>>,
}

impl FakeNet {
    fn on(self, prefix: &str, answers: Vec<Result<Answer, NetError>>) -> FakeNet {
        self.routes.lock().unwrap().push((prefix.to_string(), answers.into()));
        self
    }
    fn urls(&self) -> Vec<String> {
        self.calls.lock().unwrap().iter().map(|r| r.url.clone()).collect()
    }
}

impl Fetch for FakeNet {
    fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        Err("only request()".into())
    }
    fn request(&self, req: &Request) -> Result<Answer, NetError> {
        self.calls.lock().unwrap().push(req.clone());
        let mut routes = self.routes.lock().unwrap();
        for (p, a) in routes.iter_mut() {
            if req.url.starts_with(p.as_str()) {
                return a.pop_front().unwrap_or(Ok(Answer { status: 404, ..Answer::default() }));
            }
        }
        Ok(Answer { status: 404, ..Answer::default() })
    }
}

fn json_answer(v: Value) -> Result<Answer, NetError> {
    Ok(Answer { status: 200, content_type: "application/json".into(), retry_after: None, body: v.to_string().into_bytes() })
}

fn jpeg() -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
    v.extend(vec![1u8; 500]);
    v
}

const REL: &str = "33333333-3333-4333-8333-333333333333";

fn recording(title: &str, artist: &str, album: &str) -> Value {
    json!({"recordings": [{"id": format!("rec-{title}"), "score": 100, "title": title, "length": 200000,
        "artist-credit": [{"name": artist}],
        "releases": [{"id": REL, "title": album, "status": "Official", "date": "2001-02-03", "release-group": {"primary-type": "Album"}}]}]})
}

/// A limiter that never waits (each test its own, leaked: they're tiny).
fn free() -> &'static Limiter {
    Box::leak(Box::new(Limiter::new(0.0, Box::new(|| 0.0), Box::new(|_| {}))))
}

struct Home(tempfile::TempDir);

impl Home {
    fn new(settings: Value) -> Home {
        let d = tempfile::tempdir().unwrap();
        bakin_core::settings::set(d.path(), settings.as_object().unwrap()).unwrap();
        Home(d)
    }
    fn path(&self) -> &Path {
        self.0.path()
    }
}

fn song(id: &str, title: &str, artist: &str) -> MbSong {
    MbSong { id: id.into(), title: title.into(), artist: artist.into(), duration: Some(200.0), before: (title.into(), artist.into(), String::new()), raw: false, mtime: Some(1.0) }
}

/// Polls until nothing runs; all the events.
fn wait(l: &Lookups) -> Vec<Value> {
    let mut out = Vec::new();
    for _ in 0..500 {
        let p = l.poll();
        out.extend(p["events"].as_array().cloned().unwrap_or_default());
        if p["busy"] == false {
            out.extend(l.poll()["events"].as_array().cloned().unwrap_or_default());
            return out;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("still running: {out:?}");
}

#[test]
fn nothing_leaves_the_pc_while_the_settings_are_off() {
    let home = Home::new(json!({"musicbrainz": false, "lyrics_online": false}));
    let net = Arc::new(FakeNet::default());
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    let r = l.mb_start(vec![song("a", "Uno", "Alguien")]);
    assert_eq!((r["ok"].clone(), r["off"].clone()), (json!(false), json!(true)));
    let r = l.lyrics_fetch(LySong { id: "a".into(), title: "Uno".into(), artist: "Alguien".into(), ..LySong::default() }, false);
    assert_eq!(r["off"], true);
    assert_eq!(l.lyrics_fetch(LySong { id: "a".into(), ..LySong::default() }, true)["off"], true);
    assert!(net.urls().is_empty());
    // «Prender y buscar» turns on the same switch as Configuración
    assert_eq!(l.enable("musicbrainz")["ok"], true);
    assert!(on(home.path(), "musicbrainz") && !on(home.path(), "lyrics_online"));
    assert_eq!(l.enable("out_dir")["ok"], false);
}

#[test]
fn a_run_reports_each_song_with_its_candidates_and_keeps_the_cover() {
    let home = Home::new(json!({"musicbrainz": true}));
    let net = Arc::new(
        FakeNet::default()
            .on("https://musicbrainz.org/ws/2/recording", vec![json_answer(recording("Uno", "Alguien", "Disco")), json_answer(json!({"recordings": []})), json_answer(recording("Otro", "Persona", "Placa"))])
            .on("https://coverartarchive.org/", vec![Ok(Answer { status: 200, content_type: "image/jpeg".into(), retry_after: None, body: jpeg() })]),
    );
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    let mut mine = song("c", "Otro tema", "Yo");
    mine.before.2 = "Mi álbum".into();
    let r = l.mb_start(vec![song("a", "Uno", "Alguien"), song("b", "Nada", "Nadie"), mine]);
    assert_eq!(r, json!({"ok": true, "count": 3}));
    let ev = wait(&l);
    let res: Vec<&Value> = ev.iter().filter(|e| e["kind"] == "mb_result").collect();
    assert_eq!(res.len(), 3, "{ev:?}");
    assert_eq!(res[0]["after"], json!({"title": "Uno", "artist": "Alguien", "album": "Disco", "year": 2001}));
    assert_eq!((res[0]["cover"].clone(), res[0]["release"].clone(), res[0]["safe"].clone()), (json!(true), json!(REL), json!(true)));
    assert_eq!(res[0]["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(res[0]["mtime"], 1.0);
    assert!(res[1]["after"].is_null());
    // a match that would replace the user's own title, artist and album waits for a look
    assert_eq!(res[2]["safe"], false);
    // the release's cover was asked once and is there for «Aplicar»
    assert_eq!(net.urls().iter().filter(|u| u.contains("coverartarchive")).count(), 1);
    assert_eq!(l.cover(REL), Some(jpeg()));
    assert_eq!(ev.last().unwrap(), &json!({"kind": "mb_done", "found": 2, "count": 3, "note": ""}));
    // every request is MusicBrainz's or its covers', with Bakin's User-Agent: nothing else
    for c in net.calls.lock().unwrap().iter() {
        assert!(c.url.starts_with("https://musicbrainz.org/") || c.url.starts_with("https://coverartarchive.org/"), "{}", c.url);
        assert_eq!(c.user_agent, "Bakin/1.0.0 ( https://github.com/BladeHoly/bakin )");
        assert!(!c.url.contains("Mi%20%C3%A1lbum") && !c.url.contains(".flac"), "only title, artist and length: {}", c.url);
    }
}

#[test]
fn a_503_stops_the_run_and_holds_the_next_one() {
    let home = Home::new(json!({"musicbrainz": true}));
    let net = Arc::new(FakeNet::default().on("https://musicbrainz.org/", vec![Ok(Answer { status: 503, ..Answer::default() })]));
    let lim: &'static Limiter = Box::leak(Box::new(Limiter::new(0.0, Box::new(|| 100.0), Box::new(|_| {}))));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", lim);
    l.mb_start(vec![song("a", "Uno", "A"), song("b", "Dos", "B")]);
    let ev = wait(&l);
    assert_eq!(ev, vec![json!({"kind": "mb_done", "found": 0, "count": 2, "note": "MusicBrainz pidió esperar: prueba de nuevo en un minuto."})]);
    assert_eq!(net.urls().len(), 1, "never retried, the second song never asked");
    // a new run within the minute sends nothing
    let r = l.mb_start(vec![song("a", "Uno", "A")]);
    assert_eq!(r["ok"], false);
    assert_eq!(r["wait"], 60);
    assert_eq!(net.urls().len(), 1);
}

#[test]
fn no_connection_stops_at_once_with_the_reason() {
    let home = Home::new(json!({"musicbrainz": true}));
    let net = Arc::new(FakeNet::default().on("https://musicbrainz.org/", vec![Err(NetError::Timeout)]));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    l.mb_start((0..50).map(|i| song(&i.to_string(), "Uno", "A")).collect());
    let ev = wait(&l);
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0]["note"], "MusicBrainz tardó demasiado en responder.");
    assert_eq!(net.urls().len(), 1);
    // and a site that answers errors: three in a row stop it too
    let net = Arc::new(FakeNet::default().on("https://musicbrainz.org/", (0..10).map(|_| Ok(Answer { status: 500, ..Answer::default() })).collect()));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    l.mb_start((0..10).map(|i| song(&i.to_string(), "Uno", "A")).collect());
    let ev = wait(&l);
    assert_eq!(ev.iter().filter(|e| e.get("error").is_some()).count(), 3);
    assert_eq!(net.urls().len(), 3);
}

#[test]
fn cancel_stops_between_songs_and_one_run_at_a_time() {
    let home = Home::new(json!({"musicbrainz": true}));
    // every search answers «nothing found» (an unknown URL's 404 stops the run by itself: under load
    // the first song's 404 could come before the cancel, and the run ended with the error instead)
    let net = Arc::new(FakeNet::default().on("https://musicbrainz.org/ws/2/recording", (0..20).map(|_| json_answer(json!({"recordings": []}))).collect()));
    // a limiter that waits a little, so the run is still going when cancelled
    let lim: &'static Limiter = Box::leak(Box::new(Limiter::real()));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", lim);
    assert_eq!(l.mb_start((0..20).map(|i| song(&i.to_string(), "Uno", "A")).collect())["ok"], true);
    assert_eq!(l.mb_start(vec![song("x", "X", "Y")])["error"], "Ya se está consultando MusicBrainz.");
    l.mb_cancel();
    let ev = wait(&l);
    assert_eq!(ev.last().unwrap()["note"], "Cancelado.");
    assert!(net.urls().len() < 20);
}

#[test]
fn a_match_may_fill_in_but_never_silently_replace() {
    let hit = Hit { mbid: "x".into(), title: "Under Pressure".into(), artist: "Queen & David Bowie".into(), album: Some("Hot Space".into()), year: Some(1982), release_mbid: None };
    let mut s = song("a", "", "");
    s.before = (String::new(), String::new(), String::new());
    assert!(safe(&s, &hit), "empty tags get filled");
    s.before = ("under  pressure".into(), "QUEEN & DAVID BOWIE".into(), String::new());
    assert!(safe(&s, &hit), "same words, only the album added");
    s.before = ("Under Pressure".into(), "Queen".into(), String::new());
    assert!(!safe(&s, &hit), "the user's artist would change");
    s.raw = true;
    assert!(safe(&s, &hit), "YouTube's raw tags (Bakin's clean-up was sure) may be replaced");
}

#[test]
fn lyrics_are_saved_where_the_engine_saves_them() {
    let home = Home::new(json!({"lyrics_online": true}));
    let music = home.path().join("música");
    std::fs::create_dir_all(&music).unwrap();
    let song_path = music.join("Uno.flac");
    std::fs::write(&song_path, b"x").unwrap();
    let hit = json!({"syncedLyrics": "[00:01.00]hola", "plainLyrics": "hola", "duration": 200, "instrumental": false});
    let net = Arc::new(FakeNet::default().on("https://lrclib.net/api/get", vec![json_answer(hit)]));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    let s = LySong { id: "a".into(), path: song_path.clone(), title: "Uno".into(), artist: "Alguien".into(), album: "Disco".into(), duration: Some(200.0) };
    assert_eq!(l.lyrics_fetch(s.clone(), false), json!({"ok": true, "pending": true}));
    let ev = wait(&l);
    assert_eq!(ev, vec![json!({"ok": true, "found": true, "synced": true, "beside": true, "kind": "lyrics", "id": "a", "auto": false})]);
    // next to the song (the setting's default), as the engine writes it
    assert_eq!(std::fs::read_to_string(music.join("Uno.lrc")).unwrap(), "[00:01.00]hola");
    assert_eq!(bakin_media::lyrics::find(home.path(), &song_path).as_deref(), Some("[00:01.00]hola"));
    let c = &net.calls.lock().unwrap()[0];
    assert_eq!(c.user_agent, "Bakin/1.0.0 (https://github.com/BladeHoly/bakin)");
    assert_eq!(bakin_core::net::unquery(c.url.split_once('?').unwrap().1), "track_name=Uno&artist_name=Alguien&album_name=Disco&duration=200");
    // «Guardar la letra al lado del tema» off: Bakin's own copy
    bakin_core::settings::set(home.path(), json!({"lyrics_beside": false}).as_object().unwrap()).unwrap();
    let net = Arc::new(FakeNet::default().on("https://lrclib.net/api/get", vec![json_answer(json!({"plainLyrics": "dos", "duration": 200}))]));
    let l = Lookups::with_limiter(home.path(), net, "1.0.0", free());
    let other = music.join("Dos.flac");
    l.lyrics_fetch(LySong { id: "b".into(), path: other.clone(), ..s.clone() }, false);
    assert_eq!(wait(&l)[0]["beside"], false);
    assert_eq!(std::fs::read_to_string(bakin_media::lyrics::local_path(home.path(), &other, false)).unwrap(), "dos");
}

#[test]
fn lyrics_429_holds_and_auto_asks_each_song_once() {
    let home = Home::new(json!({"lyrics_online": true}));
    let net = Arc::new(FakeNet::default().on("https://lrclib.net/api/search", vec![Ok(Answer { status: 429, retry_after: Some(90), ..Answer::default() })]));
    let l = Lookups::with_limiter(home.path(), net.clone(), "1.0.0", free());
    let s = LySong { id: "a".into(), path: home.path().join("x.opus"), title: "Uno".into(), artist: "A".into(), album: String::new(), duration: None };
    l.lyrics_fetch(s.clone(), true);
    let ev = wait(&l);
    assert_eq!(ev[0]["error"], "LRCLIB pidió esperar 90 s.");
    // held: nothing is sent, by hand or by itself
    let r = l.lyrics_fetch(LySong { id: "b".into(), ..s.clone() }, false);
    assert_eq!(r["ok"], false);
    assert!(r["wait"].as_u64().unwrap() > 80);
    assert_eq!(l.lyrics_fetch(s, true)["asked"], true);
    assert_eq!(net.urls().len(), 1);
}

#[test]
fn lyrics_offline_is_a_clear_message() {
    let home = Home::new(json!({"lyrics_online": true}));
    let net = Arc::new(FakeNet::default().on("https://lrclib.net/", vec![Err(NetError::Offline)]));
    let l = Lookups::with_limiter(home.path(), net, "1.0.0", free());
    l.lyrics_fetch(LySong { id: "a".into(), title: "Uno".into(), artist: "A".into(), ..LySong::default() }, false);
    assert_eq!(wait(&l)[0]["error"], "No se pudo conectar con LRCLIB.");
}
