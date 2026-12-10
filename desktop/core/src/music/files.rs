//! Reading and writing the music files the way `bakin/music.py` and `tagfix.py` do, so a
//! file written by one side is read unchanged by the other (and is the same bytes):
//!
//! * `read_dict`: `json.loads(...)` of a whole file, `{}` when missing, unreadable or not a dict;
//! * `write_dict`: `json.dump(data, fp, ensure_ascii=False)` through a temporary file
//!   (`crate::write_json_atomic`, compact: no newlines to translate);
//! * `append_line` / `write_lines`: JSON Lines written in text mode, so each line ends in CRLF
//!   on Windows, like Python's `open(p, "a")`;
//! * `json_ascii`: `json.dumps(v)` with its default `ensure_ascii=True` (`plays-log.jsonl`).

use std::io::Write;
use std::path::Path;

use serde_json::{Map, Value};

use crate::pyjson;

pub const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

pub fn read_dict(path: &Path) -> Map<String, Value> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

pub fn write_dict(path: &Path, data: &Map<String, Value>) -> std::io::Result<()> {
    crate::write_json_atomic(path, &Value::Object(data.clone()), None)
}

/// `json.dumps(v, ensure_ascii=False)`.
pub fn json(v: &Value) -> String {
    pyjson::to_string(v, None)
}

/// `json.dumps(v)`: everything outside printable ASCII as `\uXXXX` (surrogate pairs above
/// U+FFFF, lowercase hex), like `py_encode_basestring_ascii`.
pub fn json_ascii(v: &Value) -> String {
    let text = pyjson::to_string(v, None);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let n = c as u32;
        if (0x20..0x7f).contains(&n) || c == '\n' {
            out.push(c);
        } else if n > 0xffff {
            let v = n - 0x10000;
            out.push_str(&format!("\\u{:04x}\\u{:04x}", 0xd800 + (v >> 10), 0xdc00 + (v & 0x3ff)));
        } else {
            out.push_str(&format!("\\u{n:04x}"));
        }
    }
    out
}

/// One line appended to a JSON Lines file (the folder is made if needed).
pub fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(format!("{line}{NEWLINE}").as_bytes())
}

/// The lines of a text file, as `read_text().splitlines()` sees a JSON Lines file
/// (`None` when it can't be read).
pub fn lines(path: &Path) -> Option<Vec<String>> {
    let text = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&text);
    Some(text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).filter(|l| !l.is_empty()).collect())
}

/// A number as Python's `float(x)` takes it (numbers and numeric strings).
pub fn py_float(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => crate::music::text::strip(s).parse::<f64>().ok(),
        _ => None,
    }
}

/// `int(x)` for what JSON holds (truncated toward zero); `None` when Python would raise.
pub fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::Bool(b) => Some(*b as i64),
        Value::String(s) => crate::music::text::strip(s).parse::<i64>().ok(),
        _ => None,
    }
}

/// Python's truthiness of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

/// `str(v)` for an id (a string as is; a number the way Python prints it).
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        other => json(other),
    }
}

/// A float as JSON (Python writes `time.time()` and friends as floats).
pub fn float(x: f64) -> Value {
    serde_json::Number::from_f64(x).map(Value::Number).unwrap_or(Value::Null)
}

/// Python's `round(x, ndigits)` (correctly rounded, ties to even).
pub fn py_round(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

/// Python's `max(a, b)` for two JSON numbers: the first unless the second is bigger
/// (so the type of the one kept is kept too).
pub fn py_max(a: &Value, b: &Value) -> Value {
    let (x, y) = (py_float(a).unwrap_or(0.0), py_float(b).unwrap_or(0.0));
    if y > x { b.clone() } else { a.clone() }
}

/// Write `data` to `path` through a temporary file in the same folder, without any newline
/// translation (Python's `_atomic_write` of bytes in mirror.py).
pub fn write_bytes_atomic(path: &Path, data: &[u8], prefix: &str, suffix: &str) -> std::io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut tmp = tempfile::Builder::new().prefix(prefix).suffix(suffix).tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ascii_json_like_python() {
        // json.dumps({"id": "c|Ñandú 🎵.opus", "at": 5.0})
        assert_eq!(
            json_ascii(&json!({"id": "c|Ñandú 🎵.opus", "at": 5.0})),
            // (the escapes spelled with `b` so no editor turns them back into the letters)
            format!(r#"{{"id": "c|{b}u00d1and{b}u00fa {b}ud83c{b}udfb5.opus", "at": 5.0}}"#, b = '\\')
        );
        assert_eq!(json_ascii(&json!("\u{7f}")), r#""\u007f""#);
    }

    #[test]
    fn numbers_like_python() {
        assert_eq!(py_round(1800000000.15, 1), 1800000000.2);
        assert_eq!(py_round(0.25, 1), 0.2);
        assert_eq!(py_int(&json!(" 12 ")), Some(12));
        assert_eq!(py_int(&json!(2.9)), Some(2));
        assert_eq!(py_float(&json!("5")), Some(5.0));
        assert_eq!(py_max(&json!(0), &json!(0.0)), json!(0));
        assert_eq!(py_max(&json!(1), &json!(2.5)), json!(2.5));
    }
}
