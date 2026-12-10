//! The music core against what Python produced (tests/fixtures/music, written by its
//! make_music_fixtures.py; tests/test_music_parity.py checks Python still produces it and runs
//! bakin-music-probe next to Python on live files, both ways).
#![cfg(feature = "music")]

use std::path::{Path, PathBuf};

use bakin_core::music::playlists::{apply_rules, Playlists, Rules};
use bakin_core::music::store::{clean_state, Store};
use bakin_core::music::{dupes, mixes, tagclean, Song};
use serde_json::{json, Value};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/music")
}

fn load(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// Python wrote these on Windows (text mode: CRLF); elsewhere Rust writes LF.
fn text(p: &Path) -> String {
    let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    if cfg!(windows) { t } else { t.replace("\r\n", "\n") }
}

#[test]
fn the_last_merge_of_pending_plays_writes_pythons_bytes() {
    let t = tempfile::tempdir().unwrap();
    let music = t.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    for e in std::fs::read_dir(fixtures().join("plays/in")).unwrap().flatten() {
        std::fs::copy(e.path(), music.join(e.file_name())).unwrap();
    }
    let mut s = Store::open(t.path());
    s.plays();
    s.skips();
    let out = fixtures().join("plays/out");
    let mut want: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let mut got: Vec<String> = std::fs::read_dir(&music).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    want.sort();
    got.sort();
    assert_eq!(got, want, "the pending files are gone, nothing else appears");
    for name in want {
        assert_eq!(std::fs::read_to_string(music.join(&name)).unwrap(), text(&out.join(&name)), "{name}");
    }
}

#[test]
fn playlist_edits_write_pythons_bytes() {
    let dir = fixtures().join("playlists");
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(t.path().join("music")).unwrap();
    std::fs::copy(dir.join("in.json"), t.path().join("music/playlists.json")).unwrap();
    let pls = Playlists::open(t.path());
    let ids = |v: &Value| v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
    let mut answers = vec![];
    for op in load(&dir.join("ops.json")).as_array().unwrap() {
        let s = |i: usize| op[i].as_str().unwrap_or_default().to_string();
        answers.push(match s(0).as_str() {
            "add" => json!(pls.add(&s(1), &ids(&op[2])).unwrap()),
            "remove" => json!(pls.remove(&s(1), &ids(&op[2]))),
            "rename" => {
                pls.rename_ids(&s(1), &s(2));
                Value::Null
            }
            "mirror" => json!(pls.set_mirror(&s(1), op[2].as_object().cloned())),
            "delete" => json!(pls.delete(&s(1))),
            _ => {
                let list = op[5].is_array().then(|| ids(&op[5]));
                json!(pls.save(Some(&s(1)), &s(2), &s(3), Some(&op[4]), list.as_deref(), op[6].as_f64().unwrap()).unwrap().id)
            }
        });
    }
    assert_eq!(Value::Array(answers), load(&dir.join("answers.json")));
    assert_eq!(text(&t.path().join("music/playlists.json")), text(&dir.join("out.json")));
}

#[test]
fn player_states_are_cleaned_like_python() {
    for pair in load(&fixtures().join("state.json")).as_array().unwrap() {
        assert_eq!(Value::Object(clean_state(&pair[0])), pair[1], "{}", pair[0]);
        // and the same types: 0 stays 0, 0.8 stays 0.8
        let got = bakin_core::pyjson::to_string(&Value::Object(clean_state(&pair[0])), None);
        assert_eq!(got, bakin_core::pyjson::to_string(&pair[1], None), "{}", pair[0]);
    }
}

#[test]
fn text_rules_match_python() {
    let cases = load(&fixtures().join("text.json"));
    for c in cases["normalize"].as_array().unwrap() {
        assert_eq!(dupes::normalize(c[0].as_str().unwrap()), c[1].as_str().unwrap(), "{}", c[0]);
    }
    for c in cases["main_artist"].as_array().unwrap() {
        let a = c[0].as_str().unwrap();
        assert_eq!(dupes::main_artist(a), c[1].as_str().unwrap(), "dupes: {a}");
        assert_eq!(mixes::main_artist(a), c[2].as_str().unwrap(), "music: {a}");
    }
    let groups: Vec<Value> = dupes::groups_json(cases["dupes"]["items"].as_array().unwrap()).iter().map(|g| g.to_json()).collect();
    assert_eq!(Value::Array(groups), cases["dupes"]["groups"]);
    let mut bad = vec![];
    for c in cases["tagclean"].as_array().unwrap() {
        let mut item = c[0].clone();
        item["id"] = json!("x");
        let got = tagclean::propose(&Song::from_json(&item).unwrap()).map(|p| p.to_json()).unwrap_or(Value::Null);
        if got != c[1] {
            bad.push(format!("{}\n  rust:   {got}\n  python: {}", c[0], c[1]));
        }
    }
    assert!(bad.is_empty(), "{} of {} differ:\n{}", bad.len(), cases["tagclean"].as_array().unwrap().len(), bad.join("\n"));
    let corpus: Vec<Song> = cases["dupes"]["items"].as_array().unwrap().iter().filter_map(Song::from_json).collect();
    let now = cases["rules_now"].as_f64().unwrap();
    for c in cases["rules"].as_array().unwrap() {
        let got: Vec<String> = apply_rules(&corpus, &c[0], now).into_iter().map(|s| s.id).collect();
        assert_eq!(json!(got), c[1], "{}", c[0]);
    }
    for c in cases["clean_rules"].as_array().unwrap() {
        assert_eq!(Rules::clean(&c[0]).to_json(), c[1], "{}", c[0]);
    }
}
