//! bakin-music-probe: the music core (bakin_core::music) next to Python, for
//! tests/test_music_parity.py. Every command takes the data folder (or the mirror folder)
//! explicitly and writes only there; JSON in (files or stdin), JSON out.
//!
//!   plays <data>                              plays.json and skips.json after the pending merge
//!   record-play <data> <id> <now>             one play at <now>
//!   move-plays <data> <old> <new>
//!   play-log <data>                           [[id, at], ...]
//!   state-save <data>                         stdin: the raw state; prints the cleaned one
//!   playlists <data> <ops.json>               ops: [["add", pid, [ids]], ["remove", pid, [ids]],
//!                                             ["rename", old, new], ["mirror", pid, conf|null],
//!                                             ["delete", pid], ["save", pid, name, kind, rules, ids|null, now]]
//!   view <data> <songs.json> <filters.json> <now>   ids of the list (filters as library_items gets them)
//!   overview|mixes <data> <songs.json> <now>
//!   groups <data> <songs.json> <by> <now>
//!   stats <data> <songs.json> <span> <now>
//!   dupes <items.json>                        dupes.groups
//!   tagclean                                  stdin: JSON lines of items; one proposal (or null) per line
//!   tags-apply <data> <changes.json> <now>    tagfix.apply with lofty (cover: hex)
//!   tags-undo <data>                          tagfix.undo of the last batch
//!   tags-snapshot <file>...                   {"<path>": snapshot}
//!   mirror-plan <folder> <songs.json> <mode> <adopt 0|1> [forbidden...]
//!   mirror-sync <folder> <bin> <songs.json> <mode> <adopt 0|1> [forbidden...]   plan + apply; removals
//!                                             are moved into <bin> (never the Recycle Bin)
//!   tr <es|en> <text> [k=v...]                the text in that language, vars filled in

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use bakin_core::music::mirror;
use bakin_core::music::store::Store;
use bakin_core::music::tagfix::{Change, TagFix};
use bakin_core::music::tagwrite::LoftyTagger;
use bakin_core::music::views::{Filters, Music, View};
use bakin_core::music::{dupes, tagclean, Song};
use serde_json::{json, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let out = match (cmd.as_str(), rest.as_slice()) {
        ("plays", [data]) => {
            let mut s = Store::open(Path::new(data));
            let plays = s.plays().clone();
            json!({"plays": plays, "skips": s.skips()})
        }
        ("record-play", [data, id, now]) => {
            let c = Store::open(Path::new(data)).record_play(id, num(now));
            json!({"n": c.n, "last": c.last})
        }
        ("move-plays", [data, old, new]) => {
            Store::open(Path::new(data)).move_plays(old, new);
            json!(true)
        }
        ("play-log", [data]) => json!(Store::open(Path::new(data)).play_log(0.0)),
        ("state-save", [data]) => {
            let raw: Value = serde_json::from_reader(std::io::stdin()).unwrap_or(Value::Null);
            match Store::open(Path::new(data)).save_state(&raw) {
                Ok(s) => Value::Object(s),
                Err(e) => fail(&e.to_string()),
            }
        }
        ("playlists", [data, ops]) => playlists(Path::new(data), &load(ops)),
        ("view", [data, songs, filters, now]) => {
            let f = load(filters);
            let mut m = music(data, now);
            let view = View::from_json(f.get("music").unwrap_or(&Value::Null));
            let ids: Vec<String> = m.query(&songs_of(songs), &Filters::from_json(&f), &view).into_iter().map(|s| s.id).collect();
            json!(ids)
        }
        ("overview", [data, songs, now]) => music(data, now).overview(&songs_of(songs)),
        ("mixes", [data, songs, now]) => {
            let mut m = music(data, now);
            let all = m.songs(&songs_of(songs));
            json!(m.mixes(&all).iter().map(|x| x.to_json()).collect::<Vec<_>>())
        }
        ("groups", [data, songs, by, now]) => json!(music(data, now).groups(&songs_of(songs), by, &Filters::default())),
        ("stats", [data, songs, span, now]) => music(data, now).stats(&songs_of(songs), span),
        ("dupes", [items]) => {
            let items = load(items);
            json!(dupes::groups_json(items.as_array().map(Vec::as_slice).unwrap_or(&[])).iter().map(|g| g.to_json()).collect::<Vec<_>>())
        }
        ("tagclean", []) => {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut text).unwrap_or_default();
            let out: Vec<Value> = text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    let v: Value = serde_json::from_str(l).unwrap_or(Value::Null);
                    let s = Song::from_json(&json!({"id": "x", "name": v.get("name"), "title": v.get("title"),
                                                    "artist": v.get("artist"), "album": v.get("album"), "uploader": v.get("uploader")}))
                    .unwrap_or_default();
                    tagclean::propose(&s).map(|p| p.to_json()).unwrap_or(Value::Null)
                })
                .collect();
            json!(out)
        }
        ("tags-apply", [data, changes, now]) => {
            let changes: Vec<Change> = load(changes)
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let s = |k: &str| c.get(k).and_then(Value::as_str).map(str::to_string);
                    Change {
                        id: c["id"].clone(),
                        path: s("path").unwrap_or_default(),
                        title: s("title"),
                        artist: s("artist"),
                        album: s("album"),
                        year: s("year"),
                        cover: s("cover").map(|h| hex(&h)),
                    }
                })
                .collect();
            TagFix::open(Path::new(data)).apply(&LoftyTagger, &changes, &HashSet::new(), num(now)).to_json()
        }
        ("tags-undo", [data]) => TagFix::open(Path::new(data)).undo(&LoftyTagger, None).to_json(),
        ("tags-snapshot", files) => {
            use bakin_core::music::tagfix::Tagger;
            let mut m = serde_json::Map::new();
            for f in files {
                let v = LoftyTagger.snapshot(Path::new(f)).map(Value::Object).unwrap_or_else(|e| json!({"error": e.message()}));
                m.insert(f.to_string(), v);
            }
            Value::Object(m)
        }
        ("mirror-plan", [folder, songs, mode, adopt, forbidden @ ..]) => {
            let forbidden: Vec<PathBuf> = forbidden.iter().map(PathBuf::from).collect();
            match mirror::plan(&songs_of(songs), Path::new(folder), mode, &forbidden, *adopt == "1") {
                Ok(p) => p.to_json(),
                Err(e) => json!({"error": e.0}),
            }
        }
        ("mirror-sync", [folder, bin, songs, mode, adopt, forbidden @ ..]) => {
            let forbidden: Vec<PathBuf> = forbidden.iter().map(PathBuf::from).collect();
            let folder = Path::new(folder);
            let p = match mirror::plan(&songs_of(songs), folder, mode, &forbidden, *adopt == "1") {
                Ok(p) => p,
                Err(e) => fail(&e.0),
            };
            let bin = PathBuf::from(bin);
            let mut trash = |paths: &[PathBuf]| {
                std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
                for p in paths {
                    std::fs::rename(p, bin.join(p.file_name().unwrap_or_default())).map_err(|e| e.to_string())?;
                }
                Ok(())
            };
            match mirror::apply(&p, folder, &mut trash, &mut |_, _, _| {}, &|| false) {
                Ok(r) => json!({"plan": p.to_json(), "result": r.to_json()}),
                Err(e) => fail(&e.0),
            }
        }
        ("tr", [lang, text, vars @ ..]) => {
            use bakin_core::i18n;
            let lang = if *lang == "en" { i18n::Lang::En } else { i18n::Lang::Es };
            let pairs: Vec<(&str, &str)> = vars.iter().filter_map(|kv| kv.split_once('=')).collect();
            let dyn_vars: Vec<(&str, &dyn std::fmt::Display)> = pairs.iter().map(|(k, v)| (*k, v as &dyn std::fmt::Display)).collect();
            json!(i18n::fill(&i18n::tr_in(lang, text), &dyn_vars))
        }
        _ => usage(),
    };
    println!("{out}");
}

fn music(data: &str, now: &str) -> Music {
    let now = num(now);
    Music::with_clock(Path::new(data), move || now)
}

fn playlists(data: &Path, ops: &Value) -> Value {
    let pls = bakin_core::music::playlists::Playlists::open(data);
    let ids = |v: &Value| v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or_default().to_string()).collect::<Vec<_>>()).unwrap_or_default();
    let mut answers = vec![];
    for op in ops.as_array().into_iter().flatten() {
        let s = |i: usize| op.get(i).and_then(Value::as_str).unwrap_or_default().to_string();
        let a = match s(0).as_str() {
            "add" => json!(pls.add(&s(1), &ids(&op[2])).map_err(|e| e.to_string()).ok()),
            "remove" => json!(pls.remove(&s(1), &ids(&op[2]))),
            "rename" => {
                pls.rename_ids(&s(1), &s(2));
                json!(null)
            }
            "mirror" => json!(pls.set_mirror(&s(1), op.get(2).and_then(Value::as_object).cloned())),
            "delete" => json!(pls.delete(&s(1))),
            "save" => {
                let list = op.get(5).filter(|v| v.is_array()).map(ids);
                let pid = s(1);
                let r = pls.save((!pid.is_empty()).then_some(pid.as_str()), &s(2), &s(3), op.get(4), list.as_deref(), num(&op[6].to_string()));
                json!(r.map(|p| p.id).ok())
            }
            other => fail(&format!("unknown op {other}")),
        };
        answers.push(a);
    }
    json!(answers)
}

fn songs_of(path: &str) -> Vec<Song> {
    load(path).as_array().into_iter().flatten().filter_map(Song::from_json).collect()
}

fn load(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")))).unwrap_or_else(|e| fail(&format!("{path}: {e}")))
}

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| fail(&format!("not a number: {s}")))
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

fn fail(msg: &str) -> ! {
    eprintln!("bakin-music-probe: {msg}");
    std::process::exit(1)
}

fn usage() -> ! {
    fail("see the commands at the top of src/bin/music_probe.rs")
}
