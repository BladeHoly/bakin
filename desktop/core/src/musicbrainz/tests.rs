//! tests/test_musicbrainz.py, case by case: recorded (hand-written) JSON and a fake fetcher;
//! never the network.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::net::{Answer, DirFetch, Fetch, NetError, Request};

const RELEASE: &str = "33333333-3333-4333-8333-333333333333";

fn fixture(name: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/musicbrainz").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn search() -> Value {
    fixture("recording_search.json")
}

fn jpeg() -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0];
    v.extend(vec![0u8; 1000]);
    v
}

/// The answers in order, and every request made.
#[derive(Default)]
struct FakeNet {
    answers: Mutex<VecDeque<Result<Answer, NetError>>>,
    calls: Mutex<Vec<Request>>,
}

impl FakeNet {
    fn new(answers: Vec<Result<Answer, NetError>>) -> FakeNet {
        FakeNet { answers: Mutex::new(answers.into()), calls: Mutex::default() }
    }
    fn calls(&self) -> Vec<Request> {
        self.calls.lock().unwrap().clone()
    }
}

impl Fetch for FakeNet {
    fn get(&self, _: &str, _: &mut dyn FnMut(&[u8], Option<u64>) -> Result<(), String>) -> Result<(), String> {
        Err("only request()".into())
    }
    fn request(&self, req: &Request) -> Result<Answer, NetError> {
        self.calls.lock().unwrap().push(req.clone());
        self.answers.lock().unwrap().pop_front().expect("an answer left")
    }
}

fn ok(data: &Value) -> Result<Answer, NetError> {
    Ok(Answer { status: 200, content_type: "application/json".into(), retry_after: None, body: data.to_string().into_bytes() })
}

fn status(n: u16) -> Result<Answer, NetError> {
    Ok(Answer { status: n, ..Answer::default() })
}

fn picture(ctype: &str, body: Vec<u8>) -> Result<Answer, NetError> {
    Ok(Answer { status: 200, content_type: ctype.into(), retry_after: None, body })
}

/// A clock that only moves when slept (the fixture `fake_limiter`).
#[derive(Clone, Default)]
struct FakeClock {
    now: Arc<Mutex<f64>>,
    slept: Arc<Mutex<Vec<f64>>>,
}

impl FakeClock {
    fn limiter(&self) -> Limiter {
        let (a, b, c) = (self.now.clone(), self.now.clone(), self.slept.clone());
        Limiter::new(
            MIN_GAP,
            Box::new(move || *a.lock().unwrap()),
            Box::new(move |s| {
                *b.lock().unwrap() += s;
                c.lock().unwrap().push(s);
            }),
        )
    }
    fn advance(&self, s: f64) {
        *self.now.lock().unwrap() += s;
    }
    fn slept(&self) -> Vec<f64> {
        self.slept.lock().unwrap().clone()
    }
}

fn client<'a>(net: &'a FakeNet, lim: &'a Limiter) -> MusicBrainz<'a> {
    MusicBrainz { fetch: net, limiter: lim, user_agent: user_agent("1.0.0") }
}

fn lookup(answers: Vec<Result<Answer, NetError>>, title: &str, artist: &str, d: Option<f64>) -> Result<Option<Hit>, MbError> {
    let net = FakeNet::new(answers);
    let lim = FakeClock::default().limiter();
    client(&net, &lim).lookup(title, artist, d)
}

// ---------------------------------------------------------------------------- query

#[test]
fn query_plain_with_duration() {
    assert_eq!(build_query("Under Pressure", "Queen", Some(248.4)), r#"recording:"Under Pressure" AND artist:"Queen" AND dur:[245400 TO 251400]"#);
}

#[test]
fn query_without_duration_and_whitespace() {
    assert_eq!(build_query("  Under\tPressure ", "Queen", None), r#"recording:"Under Pressure" AND artist:"Queen""#);
    assert!(!build_query("x", "y", Some(0.0)).contains("dur:"));
    assert!(!build_query("x", "y", Some(f64::NAN)).contains("dur:"));
}

#[test]
fn query_low_duration_never_negative() {
    assert!(build_query("x", "y", Some(1.0)).ends_with("dur:[0 TO 4000]"));
}

#[test]
fn query_escapes_lucene_and_quotes() {
    let q = build_query(r#"Say "Hi" (Remix) [feat. A/B]"#, r"AC/DC & Co! ~*?:^\", None);
    assert_eq!(q, r#"recording:"Say \"Hi\" \(Remix\) \[feat. A\/B\]" AND artist:"AC\/DC \& Co\! \~\*\?\:\^\\""#);
    let inner = &q["recording:\"".len()..q.find("\" AND artist").unwrap()];
    assert!(!inner.replace("\\\"", "").contains('"'));
}

#[test]
fn lookup_request_shape() {
    let net = FakeNet::new(vec![ok(&search())]);
    let lim = FakeClock::default().limiter();
    client(&net, &lim).lookup("Under Pressure", "Queen", Some(248.0)).unwrap();
    let c = &net.calls()[0];
    let (base, q) = c.url.split_once('?').unwrap();
    assert_eq!(base, "https://musicbrainz.org/ws/2/recording");
    assert_eq!(crate::net::unquery(q), r#"query=recording:"Under Pressure" AND artist:"Queen" AND dur:[245000 TO 251000]&fmt=json&limit=5"#);
    assert_eq!(c.user_agent, "Bakin/1.0.0 ( https://github.com/BladeHoly/bakin )");
    assert_eq!(c.accept, "application/json");
    assert!(c.timeout_ms > 0);
}

#[test]
fn lookup_skips_request_without_title_or_artist() {
    let net = FakeNet::new(vec![]);
    let lim = FakeClock::default().limiter();
    assert_eq!(client(&net, &lim).lookup("", "Queen", Some(200.0)), Ok(None));
    assert_eq!(client(&net, &lim).lookup("Song", "  ", Some(200.0)), Ok(None));
    assert!(net.calls().is_empty());
}

// ----------------------------------------------------------------------- acceptance

#[test]
fn lookup_best_match() {
    let r = lookup(vec![ok(&search())], "Under Pressure", "Queen", Some(248.0)).unwrap().unwrap();
    assert_eq!(
        r.to_json(),
        json!({"mbid": "b1a9c0e9-d987-4042-ae91-78d6a3267d69", "title": "Under Pressure", "artist": "Queen & David Bowie", "album": "Hot Space", "year": 1982, "release_mbid": RELEASE})
    );
}

#[test]
fn duration_outside_slack_falls_to_next_good_result() {
    let r = lookup(vec![ok(&search())], "Under Pressure", "Queen", Some(236.5)).unwrap().unwrap();
    assert_eq!(r.mbid, "c2c2c2c2-0000-4000-8000-00000000000c");
    assert_eq!((r.album.as_deref(), r.artist.as_str()), (Some("Live Magic"), "Queen"));
}

#[test]
fn duration_exactly_at_slack_accepted_and_beyond_rejected() {
    let mut data = search();
    data["recordings"] = json!([data["recordings"][0].clone()]);
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", Some(251.0)).unwrap().is_some());
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", Some(251.001)).unwrap().is_none());
}

#[test]
fn no_duration_takes_top_score() {
    let r = lookup(vec![ok(&search())], "Under Pressure", "Queen", None).unwrap().unwrap();
    assert_eq!(r.mbid, "b1a9c0e9-d987-4042-ae91-78d6a3267d69");
}

#[test]
fn low_score_rejected() {
    let mut data = search();
    data["recordings"] = json!([data["recordings"][2].clone()]); // score 62
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", None).unwrap().is_none());
    data["recordings"][0]["score"] = json!(89);
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", None).unwrap().is_none());
    data["recordings"][0]["score"] = json!("90"); // older servers send it as a string
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", None).unwrap().is_some());
}

#[test]
fn missing_length_rejected_when_duration_known() {
    let mut data = search();
    let mut rec = data["recordings"][0].clone();
    rec.as_object_mut().unwrap().remove("length");
    data["recordings"] = json!([rec]);
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", Some(248.0)).unwrap().is_none());
    assert!(lookup(vec![ok(&data)], "Under Pressure", "Queen", None).unwrap().is_some());
}

#[test]
fn no_results_is_none() {
    assert_eq!(lookup(vec![ok(&fixture("recording_empty.json"))], "Nada", "Nadie", Some(100.0)), Ok(None));
}

#[test]
fn recording_without_releases() {
    let data = json!({"recordings": [{"id": "x-1", "score": 100, "title": "T", "length": 100000, "first-release-date": "2004-02", "artist-credit": [{"name": "A", "joinphrase": ""}]}]});
    let r = lookup(vec![ok(&data)], "T", "A", Some(100.0)).unwrap().unwrap();
    assert_eq!(r.to_json(), json!({"mbid": "x-1", "title": "T", "artist": "A", "album": null, "year": 2004, "release_mbid": null}));
}

#[test]
fn several_candidates_best_first_each_once() {
    // the studio take and the live one (score 95) both fit without a length; the 62 never does
    let all = candidates(search().get("recordings"), None);
    assert_eq!(all.iter().map(|h| h.mbid.as_str()).collect::<Vec<_>>(), vec!["b1a9c0e9-d987-4042-ae91-78d6a3267d69", "c2c2c2c2-0000-4000-8000-00000000000c"]);
    // the same recording twice is offered once
    let mut data = search();
    let first = data["recordings"][0].clone();
    data["recordings"].as_array_mut().unwrap().push(first);
    assert_eq!(candidates(data.get("recordings"), None).len(), 2);
}

// -------------------------------------------------------------------------- releases

#[test]
fn best_release_order() {
    let s = search();
    let rels = s["recordings"][0]["releases"].clone();
    assert_eq!(best_release(Some(&rels)).unwrap()["id"], RELEASE);
    let without: Vec<Value> = rels.as_array().unwrap().iter().filter(|r| r["title"] != "Hot Space").cloned().collect();
    assert_eq!(best_release(Some(&json!(without))).unwrap()["id"], "22222222-2222-4222-8222-222222222222");
    let two = json!([rels[0].clone(), rels[3].clone()]);
    assert_eq!(best_release(Some(&two)).unwrap()["id"], "11111111-1111-4111-8111-111111111111");
    let a = json!({"id": "a", "title": "A", "status": "Official", "release-group": {"primary-type": "Album"}});
    let b = json!({"id": "b", "title": "B", "status": "Official", "release-group": {"primary-type": "Album"}, "date": "2001"});
    assert_eq!(best_release(Some(&json!([a, b]))).unwrap()["id"], "b");
    assert!(best_release(Some(&json!([]))).is_none());
}

#[test]
fn artist_credit_joining() {
    assert_eq!(join_credit(Some(&json!([{"name": "A", "joinphrase": " feat. "}, {"name": "B", "joinphrase": " & "}, {"name": "C"}]))), "A feat. B & C");
    assert_eq!(join_credit(Some(&json!([{"name": "Ye", "artist": {"name": "Kanye West"}}]))), "Ye");
    assert_eq!(join_credit(Some(&json!([{"artist": {"name": "Björk"}}]))), "Björk");
    assert_eq!(join_credit(None), "");
}

// --------------------------------------------------------------------------- limiter

#[test]
fn limiter_spaces_requests() {
    let fc = FakeClock::default();
    let lim = fc.limiter();
    let empty = fixture("recording_empty.json");
    let net = FakeNet::new(vec![ok(&empty), ok(&empty), ok(&empty)]);
    for _ in 0..3 {
        client(&net, &lim).lookup("a", "b", None).unwrap();
    }
    assert_eq!(fc.slept(), vec![1.0, 1.0]);
}

#[test]
fn limiter_no_wait_after_gap() {
    let fc = FakeClock::default();
    let lim = fc.limiter();
    lim.wait().unwrap();
    fc.advance(5.0);
    lim.wait().unwrap();
    fc.advance(0.4);
    lim.wait().unwrap();
    let s = fc.slept();
    assert_eq!(s.len(), 1);
    assert!((s[0] - 0.6).abs() < 1e-9);
}

#[test]
fn limiter_shared_across_threads() {
    let fc = FakeClock::default();
    let lim = Arc::new(fc.limiter());
    let stamps = Arc::new(Mutex::new(Vec::new()));
    let hs: Vec<_> = (0..6)
        .map(|_| {
            let (lim, stamps, now) = (lim.clone(), stamps.clone(), fc.now.clone());
            std::thread::spawn(move || {
                lim.wait().unwrap();
                stamps.lock().unwrap().push(*now.lock().unwrap());
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let mut s = stamps.lock().unwrap().clone();
    s.sort_by(f64::total_cmp);
    assert!(s.windows(2).all(|w| w[1] - w[0] >= 1.0 - 1e-9), "{s:?}");
}

#[test]
fn cover_uses_the_same_limiter() {
    let fc = FakeClock::default();
    let lim = fc.limiter();
    let net = FakeNet::new(vec![ok(&fixture("recording_empty.json")), picture("image/jpeg", jpeg())]);
    let mb = client(&net, &lim);
    mb.lookup("a", "b", None).unwrap();
    mb.cover(RELEASE).unwrap();
    assert_eq!(fc.slept(), vec![1.0]);
}

// ---------------------------------------------------------------------------- errors

#[test]
fn busy_503_and_429_hold_every_request_for_a_minute() {
    for n in [503, 429] {
        let fc = FakeClock::default();
        let lim = fc.limiter();
        let net = FakeNet::new(vec![status(n), ok(&search())]);
        let mb = client(&net, &lim);
        let e = mb.lookup("a", "b", None).unwrap_err();
        assert!(matches!(e, MbError::Busy { secs: 60 }), "{e:?}");
        assert_eq!(e.message(), "MusicBrainz pidió esperar");
        // not retried, and nothing at all is sent while held: covers included
        assert!(matches!(mb.lookup("Under Pressure", "Queen", None), Err(MbError::Busy { .. })));
        assert!(matches!(mb.cover(RELEASE), Err(MbError::Busy { .. })));
        assert_eq!(net.calls().len(), 1);
        fc.advance(61.0);
        assert!(mb.lookup("Under Pressure", "Queen", None).unwrap().is_some());
        assert_eq!(net.calls().len(), 2);
    }
    // a cover's 503 too
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![status(503)]);
    assert!(matches!(client(&net, &lim).cover(RELEASE), Err(MbError::Busy { .. })));
}

#[test]
fn a_longer_retry_after_is_honoured() {
    let fc = FakeClock::default();
    let lim = fc.limiter();
    let net = FakeNet::new(vec![Ok(Answer { status: 503, retry_after: Some(120), ..Answer::default() })]);
    assert!(matches!(client(&net, &lim).lookup("a", "b", None), Err(MbError::Busy { secs: 120 })));
    fc.advance(90.0);
    assert_eq!(lim.held(), 30);
}

#[test]
fn network_errors() {
    let e = lookup(vec![Err(NetError::Offline)], "a", "b", None).unwrap_err();
    assert_eq!(e, MbError::Offline("No se pudo conectar con MusicBrainz.".into()));
    let e = lookup(vec![Err(NetError::Timeout)], "a", "b", None).unwrap_err();
    assert!(e.message().contains("tardó"), "{e:?}");
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![Err(NetError::Offline)]);
    assert!(client(&net, &lim).cover(RELEASE).unwrap_err().message().contains("No se pudo conectar"));
}

#[test]
fn bad_status_and_bad_json() {
    assert!(lookup(vec![status(500)], "a", "b", None).unwrap_err().message().contains("500"));
    let bad = Ok(Answer { status: 200, body: b"<html>".to_vec(), ..Answer::default() });
    assert!(lookup(vec![bad], "a", "b", None).unwrap_err().message().contains("no se entiende"));
}

// ----------------------------------------------------------------------------- cover

#[test]
fn cover_ok() {
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![picture("image/jpeg", jpeg())]);
    assert_eq!(client(&net, &lim).cover(RELEASE).unwrap(), Some(jpeg()));
    let c = &net.calls()[0];
    assert_eq!(c.url, format!("https://coverartarchive.org/release/{RELEASE}/front-500"));
    assert!(c.user_agent.starts_with("Bakin/"));
    assert_eq!(c.cap, COVER_MAX);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(vec![0u8; 1000]);
    let net = FakeNet::new(vec![picture("image/png", png.clone())]);
    assert_eq!(client(&net, &lim).cover(&RELEASE.to_uppercase()).unwrap(), Some(png));
}

#[test]
fn cover_404_is_none_and_other_error_fails() {
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![status(404), status(500)]);
    assert_eq!(client(&net, &lim).cover(RELEASE), Ok(None));
    assert!(client(&net, &lim).cover(RELEASE).unwrap_err().message().contains("500"));
}

#[test]
fn cover_rejects_wrong_type() {
    let lim = FakeClock::default().limiter();
    for a in [picture("image/gif", jpeg()), picture("", jpeg()), picture("image/jpeg", b"<html>".to_vec())] {
        let net = FakeNet::new(vec![a]);
        assert_eq!(client(&net, &lim).cover(RELEASE), Ok(None));
    }
}

#[test]
fn cover_size_cap() {
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![Err(NetError::TooBig)]);
    assert_eq!(client(&net, &lim).cover(RELEASE), Ok(None));
}

#[test]
fn cover_invalid_mbid_sends_nothing() {
    let lim = FakeClock::default().limiter();
    let net = FakeNet::new(vec![]);
    for bad in ["", "../../etc", "33333333-3333-4333-8333-33333333333g"] {
        assert_eq!(client(&net, &lim).cover(bad), Ok(None));
    }
    assert!(net.calls().is_empty());
}

// --------------------------------------------------------------------- the fixtures

/// A test copy's `BAKIN_NET_FIXTURES`: recorded answers by URL and query, every request logged.
#[test]
fn the_fixture_folder_answers_by_url_and_query_and_logs_each_request() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("search.json"), search().to_string()).unwrap();
    std::fs::write(dir.path().join("cover.jpg"), jpeg()).unwrap();
    let routes = json!([
        {"url": "https://musicbrainz.org/ws/2/recording", "has": ["recording:\"Under Pressure\""], "file": "search.json"},
        {"url": "https://musicbrainz.org/ws/2/recording", "has": ["Ocupado"], "status": 503},
        {"url": "https://musicbrainz.org/ws/2/recording", "has": ["Sin red"], "error": "offline"},
        {"url": format!("https://coverartarchive.org/release/{RELEASE}/front-500"), "file": "cover.jpg", "content_type": "image/jpeg"}
    ]);
    std::fs::write(dir.path().join("lookups.json"), routes.to_string()).unwrap();
    let net = DirFetch { root: dir.path().to_path_buf() };
    let fc = FakeClock::default();
    let lim = fc.limiter();
    let mb = MusicBrainz { fetch: &net, limiter: &lim, user_agent: user_agent("1.0.0") };
    assert_eq!(mb.lookup("Under Pressure", "Queen", Some(248.0)).unwrap().unwrap().release_mbid.as_deref(), Some(RELEASE));
    assert_eq!(mb.cover(RELEASE).unwrap(), Some(jpeg()));
    assert_eq!(mb.lookup("Otra", "Nadie", None), Err(MbError::Failed("MusicBrainz respondió con un error (404).".into())));
    assert!(matches!(mb.lookup("Sin red", "X", None), Err(MbError::Offline(_))));
    assert!(matches!(mb.lookup("Ocupado", "X", None), Err(MbError::Busy { .. })));
    let log: Vec<Value> = std::fs::read_to_string(dir.path().join("requests.jsonl")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(log.len(), 5);
    assert_eq!(log[1]["url"], format!("https://coverartarchive.org/release/{RELEASE}/front-500"));
    assert!(log[0]["query"].as_str().unwrap().contains("artist:\"Queen\""));
    assert!(log.iter().all(|l| l["user_agent"] == "Bakin/1.0.0 ( https://github.com/BladeHoly/bakin )"));
    // other hosts are refused before anything is logged
    assert_eq!(net.request(&Request { url: "https://example.com/x".into(), user_agent: String::new(), accept: "", timeout_ms: 1, cap: 1 }), Err(NetError::NotAllowed));
}

#[test]
fn query_strings_round_trip() {
    let q = crate::net::query(&[("query", "recording:\"Ñandú & co\" AND dur:[1 TO 2]"), ("fmt", "json")]);
    assert!(!q.contains(' ') && !q.contains('"') && q.matches('&').count() == 1, "{q}");
    assert_eq!(crate::net::unquery(&q), "query=recording:\"Ñandú & co\" AND dur:[1 TO 2]&fmt=json");
    assert_eq!(crate::net::unquery("a+b%2"), "a b%2");
}
