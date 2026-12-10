//! bakin-core against what Python produced (tests/fixtures/core, written by
//! make_fixtures.py; tests/test_core_parity.py checks Python still produces it).

use std::path::{Path, PathBuf};

use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("tests").join("fixtures").join("core")
}

fn load(p: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
    }
}

#[test]
fn folder_ids_match_python() {
    let ids = load(&fixtures().join("ids.json"));
    for (path, want) in ids["folder_ids"].as_object().unwrap() {
        // the fixture holds Windows paths (PureWindowsPath on the Python side)
        if cfg!(windows) {
            assert_eq!(bakin_core::ids::folder_id(Path::new(path)), want.as_str().unwrap(), "{path}");
        }
    }
}

#[test]
fn migrations_write_the_same_bytes_as_python() {
    for case in ["1", "2"] {
        let dir = fixtures().join("migrate").join(case);
        let t = tempfile::tempdir().unwrap();
        copy_dir(&dir.join("in"), t.path());
        let report = bakin_core::migrate::run(t.path()).unwrap();
        let changed: serde_json::Map<String, Value> =
            report.changed.iter().map(|(k, (a, b))| (k.clone(), serde_json::json!([a, b]))).collect();
        assert_eq!(Value::Object(changed), load(&dir.join("changed.json")), "case {case}");
        for e in std::fs::read_dir(dir.join("out")).unwrap().flatten() {
            let want = std::fs::read(e.path()).unwrap();
            let got = std::fs::read(t.path().join(e.file_name())).unwrap();
            assert_eq!(String::from_utf8_lossy(&got), String::from_utf8_lossy(&want), "case {case}: {:?}", e.file_name());
        }
        let n = |p: &Path| std::fs::read_dir(p).unwrap().count();
        assert_eq!(n(t.path()), n(&dir.join("out")), "case {case}: the same files, backups included");
    }
}

#[test]
fn meta_updates_write_the_same_bytes_as_python() {
    let dir = fixtures().join("meta");
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join(".bakin-meta.json");
    std::fs::copy(dir.join("start.json"), &path).unwrap();
    let mut m = bakin_core::meta::Meta::load(&path);
    for op in load(&dir.join("ops.json")).as_array().unwrap() {
        m.update(op[0].as_str().unwrap(), op[1].as_object().unwrap().clone());
    }
    m.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), std::fs::read_to_string(dir.join("expected.json")).unwrap());
}

/// Accepted differences (docs/QA.md › R42): lofty doesn't read WMA (ASF), so
/// such a file is listed with the defaults: no title, codec = its extension.
const NOT_READ_BY_LOFTY: [&str; 1] = ["Viejo.wma"];

#[cfg(feature = "tags")]
#[test]
fn tags_match_mutagen() {
    let dir = fixtures().join("audio");
    let want = load(&dir.join("expected.json"));
    let mut seen = 0;
    for (name, expected) in want.as_object().unwrap() {
        let got = bakin_core::tags::read(&dir.join(name));
        if NOT_READ_BY_LOFTY.contains(&name.as_str()) {
            assert_eq!((got.title.as_str(), got.duration, got.codec.as_str()), ("", None, "wma"), "{name}");
            assert_ne!(expected["title"], "", "Python reads it: the difference is real");
            continue;
        }
        assert_eq!(&got.to_json(), expected, "{name}");
        let low = expected["codec"] == "mp3" && expected["lossless"] == false;
        if low {
            assert!(got.is_low_quality(), "{name}");
        }
        seen += 1;
    }
    assert!(seen >= 8, "the fixtures are there");
}
