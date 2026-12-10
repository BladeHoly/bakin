//! bakin-core-probe: prints what bakin-core computes, as JSON, for the
//! Python cross-tests (tests/test_core_parity.py) and packaging/compare-tags.py.
//! Read-only except `app-dir` (creates the folder, like Python's app_dir())
//! and `migrate` / `meta-update` / `thumb` (which write only under the folder given), `queue` (its out file), and `lib`
//! (the index's cache and thumbnails in the data folder given; the library's meta files when the
//! ops change favourites, tags or deletions; `BAKIN_FAKE_BIN` for the Recycle Bin).
//!
//!   bakin-core-probe data-dir                     the data folder (no side effects)
//!   bakin-core-probe app-dir                      app_dir(), side effects included
//!   bakin-core-probe redirect-missing
//!   bakin-core-probe folder-id <path>...          one id per line
//!   bakin-core-probe walk <col-id> <media|folder> <root>
//!   bakin-core-probe migrate <base>               {"rel": [old, new]}
//!   bakin-core-probe queue <in.json> <out.json>   a queue.json loaded and saved again
//!   bakin-core-probe meta-update <meta.json> <ops.json>
//!   bakin-core-probe lib <data> <ops.json>        the library index: [[method, params], …] → [answers]
//!   bakin-core-probe tags <file>...               {"<path>": {...}}
//!   bakin-core-probe tags --stdin                 paths from stdin, one JSON line each
//!   bakin-core-probe thumb <data> <file> <px|WxH> the thumbnail's cache file, made if needed
//!   bakin-core-probe thumb-bench <reps> <file>... ms per thumbnail from the original (no cache)

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let rest = &args[1..];
    match cmd.as_str() {
        "data-dir" => println!("{}", bakin_core::paths::data_dir().display()),
        "app-dir" => match bakin_core::paths::app_dir() {
            Ok(p) => println!("{}", p.display()),
            Err(e) => fail(&e.to_string()),
        },
        "redirect-missing" => println!("{}", bakin_core::paths::redirect_missing()),
        "folder-id" => {
            for p in rest {
                println!("{}", bakin_core::ids::folder_id(Path::new(p)));
            }
        }
        "walk" => {
            let [col, kind, root] = rest else { usage() };
            let items = bakin_core::ids::walk(col, kind == "media", Path::new(root));
            println!("{}", Value::Array(items));
        }
        "migrate" => {
            let [base] = rest else { usage() };
            match bakin_core::migrate::run(Path::new(base)) {
                Ok(r) => {
                    let changed: Map<String, Value> = r.changed.into_iter().map(|(k, (a, b))| (k, json!([a, b]))).collect();
                    println!("{}", Value::Object(changed));
                }
                Err(e) => fail(&e),
            }
        }
        "queue" => {
            // a queue.json loaded and saved by bakin-core (tests/test_background.py, PLAN-1.0 Q6)
            let [src, out] = rest else { usage() };
            if let Err(e) = bakin_core::queue::Queue::load(Path::new(src)).save(Path::new(out)) {
                fail(&e.to_string());
            }
        }
        "meta-update" => {
            let [meta, ops] = rest else { usage() };
            let mut m = bakin_core::meta::Meta::load(Path::new(meta));
            let ops: Value = serde_json::from_slice(&std::fs::read(ops).unwrap_or_default()).unwrap_or(Value::Null);
            for op in ops.as_array().into_iter().flatten() {
                if let (Some(rel), Some(fields)) = (op[0].as_str(), op[1].as_object()) {
                    m.update(rel, fields.clone());
                }
            }
            if let Err(e) = m.save() {
                fail(&e.to_string());
            }
        }
        #[cfg(feature = "downloads")]
        "mediadl-args" => {
            // yt-dlp's arguments for a preset (tests/test_hostile_names.py runs them through yt-dlp)
            let [preset, url, out_dir] = rest else { usage() };
            let raw: Value = serde_json::from_slice(&std::fs::read(preset).unwrap_or_default()).unwrap_or(Value::Null);
            let p = bakin_core::mediadl::clean_preset(raw.as_object().unwrap_or(&Map::new()));
            match bakin_core::mediadl::build_args(&p, url, Path::new(out_dir), false, &bakin_core::tools::Tools::default()) {
                Ok(a) => println!("{}", json!(a)),
                Err(e) => fail(&e.0),
            }
        }
        #[cfg(feature = "downloads")]
        "vault" => {
            // the vault both ways with Python (tests/test_vault.py): same DPAPI blob
            match rest {
                [app, op, name, file] if op == "put" => {
                    if let Err(e) = bakin_core::vault::put(Path::new(app), name, &std::fs::read(file).unwrap_or_default()) {
                        fail(&e.to_string());
                    }
                }
                [app, op, name] if op == "get" => match bakin_core::vault::get(Path::new(app), name) {
                    Ok(Some(b)) => print!("{}", String::from_utf8_lossy(&b)),
                    Ok(None) => fail("none"),
                    Err(e) => fail(&e.to_string()),
                },
                _ => usage(),
            }
        }
        #[cfg(feature = "backup")]
        "backup" => {
            // the backup both ways with Python (tests/test_backup_parity.py); writes only under
            // the folders given
            use bakin_core::backup;
            let r = match rest {
                [op, data, root, dest] if op == "export" => backup::export_from(Path::new(data), Path::new(root), Path::new(dest), "9.9.9").map(|e| e.to_json()),
                [op, data, zip] if op == "inspect" => backup::inspect(Path::new(zip), Path::new(data), "9.9.9"),
                [op, data, root, zip] if op == "import" => backup::import_from(Path::new(zip), Path::new(data), Path::new(root), "9.9.9"),
                _ => usage(),
            };
            match r {
                Ok(v) => println!("{v}"),
                Err(e) => fail(&e.0),
            }
        }
        #[cfg(feature = "system")]
        "update-verify" => {
            // release.ps1 -DryRun: latest.json's native package checked exactly as the updater
            // does, with the run's public key (BAKIN_UPDATE_PUBKEY)
            let [feed, package] = rest else { usage() };
            let key = std::env::var("BAKIN_UPDATE_PUBKEY").unwrap_or_else(|_| fail("BAKIN_UPDATE_PUBKEY"));
            let rel = bakin_core::update::parse_feed(&std::fs::read_to_string(feed).unwrap_or_default()).unwrap_or_else(|e| fail(&e));
            let data = std::fs::read(package).unwrap_or_else(|e| fail(&e.to_string()));
            match bakin_core::update::verify(&data, &rel.signature, &key, &rel.version) {
                Ok(()) => println!("{}", json!({"ok": true, "version": rel.version, "swappable": rel.swappable, "url": rel.url})),
                Err(e) => fail(&e),
            }
        }
        "lib" => lib(rest),
        "tags" => tags(rest),
        "thumb" => thumb(rest),
        "thumb-bench" => thumb_bench(rest),
        _ => usage(),
    }
}

#[cfg(feature = "tags")]
fn tags(rest: &[String]) {
    let stdin = rest.iter().any(|a| a == "--stdin");
    let lines = stdin || rest.iter().any(|a| a == "--lines");
    let mut files: Vec<PathBuf> = rest.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();
    if stdin {
        // one path per line (UTF-8): no command-line length limit for a whole library
        files.extend(std::io::stdin().lines().map_while(Result::ok).filter(|l| !l.is_empty()).map(PathBuf::from));
    }
    if lines {
        // one object per line as each file is read: a big library streams
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        for f in files {
            let v = json!({"path": f.to_string_lossy(), "tags": bakin_core::tags::read(&f).to_json()});
            let _ = writeln!(out, "{v}");
        }
    } else {
        let all: Map<String, Value> =
            files.iter().map(|f| (f.to_string_lossy().into_owned(), bakin_core::tags::read(f).to_json())).collect();
        println!("{}", Value::Object(all));
    }
}

#[cfg(feature = "thumbs")]
fn parse_size(s: &str) -> bakin_core::thumbs::Size {
    use bakin_core::thumbs::Size;
    match s.split_once('x') {
        Some((w, h)) => Size::Fill(w.parse().unwrap_or_else(|_| usage()), h.parse().unwrap_or_else(|_| usage())),
        None => Size::Fit(s.parse().unwrap_or_else(|_| usage())),
    }
}

#[cfg(feature = "thumbs")]
fn thumb(rest: &[String]) {
    use bakin_core::thumbs;
    let [data, file, size] = rest else { usage() };
    let Some(item) = thumbs::Item::of(Path::new(file)) else { fail("can't read the file") };
    match thumbs::thumb_file(Path::new(data), &item, parse_size(size)) {
        Ok(p) => println!("{}", json!({"path": p.to_string_lossy()})),
        Err(e) => println!("{}", json!({"path": "", "error": e.to_string()})),
    }
}

/// Each file at each use's size from the original (an empty, temporary cache), `reps`
/// times: {"<file>": {"<size>": best ms}}, decoding + resizing + JPEG encoding.
#[cfg(feature = "thumbs")]
fn thumb_bench(rest: &[String]) {
    use bakin_core::thumbs::{self, Size};
    let Some((reps, files)) = rest.split_first() else { usage() };
    let reps: usize = reps.parse().unwrap_or_else(|_| usage());
    let tmp = tempfile::tempdir().unwrap_or_else(|e| fail(&e.to_string()));
    let sizes = [Size::Fit(36), Size::Fit(96), Size::Fill(224, 126), Size::Fit(320), Size::Fit(420)];
    let mut out = Map::new();
    for f in files {
        let Some(item) = thumbs::Item::of(Path::new(f)) else { fail("can't read the file") };
        let mut per = Map::new();
        for size in sizes {
            let mut best = f64::MAX;
            for _ in 0..reps.max(1) {
                let t0 = std::time::Instant::now();
                let img = thumbs::render(tmp.path(), &item, size, &|| false).unwrap_or_else(|e| fail(&e.to_string()));
                let data = thumbs::encode_jpeg(&img, if item.audio { 88 } else { 82 }).unwrap_or_else(|e| fail(&e.to_string()));
                std::hint::black_box(data);
                best = best.min(t0.elapsed().as_secs_f64() * 1000.0);
            }
            per.insert(size.tag(), json!((best * 100.0).round() / 100.0));
        }
        out.insert(f.clone(), Value::Object(per));
    }
    println!("{}", Value::Object(out));
}

/// The library index over a data folder (`BAKIN_FAKE_BIN` honoured): runs `[[method, params], …]`
/// (the engine's `library_*` names, plus `measure_colors`, `save_cache`, `open_cached`, `stats`)
/// and prints the answers as one JSON array.
#[cfg(feature = "index")]
fn lib(rest: &[String]) {
    use bakin_core::index::{Index, Options};
    let [data, ops] = rest else { usage() };
    let ops: Value = serde_json::from_slice(&std::fs::read(ops).unwrap_or_default()).unwrap_or(Value::Null);
    let idx = Index::new(PathBuf::from(data), Options::from_env());
    let mut out = Vec::new();
    for op in ops.as_array().into_iter().flatten() {
        let method = op[0].as_str().unwrap_or("");
        let params = op.get(1).cloned().unwrap_or(json!({}));
        out.push(match method {
            "measure_colors" => json!(idx.measure_colors(&|| false)),
            "save_cache" => {
                idx.save_cache();
                json!(true)
            }
            "open_cached" => json!(idx.open_cached()),
            "stats" => {
                let s = idx.stats();
                json!({"facts_read": s.facts_read, "facts_imported": s.facts_imported, "refreshes": s.refreshes, "last_refresh_ms": s.last_refresh_ms})
            }
            m => idx.call(m, &params).unwrap_or_else(|| fail(&format!("unknown method {m}"))),
        });
    }
    println!("{}", Value::Array(out));
}

#[cfg(not(feature = "index"))]
fn lib(_: &[String]) {
    fail("built without the index feature");
}

#[cfg(not(feature = "thumbs"))]
fn thumb(_: &[String]) {
    fail("built without the thumbs feature");
}

#[cfg(not(feature = "thumbs"))]
fn thumb_bench(_: &[String]) {
    fail("built without the thumbs feature");
}

#[cfg(not(feature = "tags"))]
fn tags(_: &[String]) {
    fail("built without the tags feature");
}

fn fail(msg: &str) -> ! {
    eprintln!("bakin-core-probe: {msg}");
    std::process::exit(1)
}

fn usage() -> ! {
    fail("usage: data-dir | app-dir | redirect-missing | folder-id <path>... | walk <col> <media|folder> <root> | migrate <base> | meta-update <meta> <ops> | lib <data> <ops> | tags [--lines] <file>... | thumb <data> <file> <px|WxH> | thumb-bench <reps> <file>...")
}
