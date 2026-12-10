//! JSON written byte for byte like Python's `json.dump(..., ensure_ascii=False)`,
//! so a file rewritten by Rust and one rewritten by Python are the same file
//! (keys in insertion order, Python's float repr, Python's escapes).
//!
//! * `indent = Some(n)`: separators `,` / `: `, one item per line;
//! * `indent = None`: separators `, ` / `: ` on one line.

use serde_json::Value;

pub fn to_string(value: &Value, indent: Option<usize>) -> String {
    let mut out = String::new();
    write(&mut out, value, indent, 0);
    out
}

/// `json.dumps(value, ensure_ascii=False, separators=(",", ":"))`: one line, no spaces
/// (`queue.json`, PLAN-1.0 Q1).
pub fn to_string_compact(value: &Value) -> String {
    let mut out = String::new();
    compact(&mut out, value);
    out
}

fn compact(out: &mut String, v: &Value) {
    match v {
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                compact(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, (k, item)) in map.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(out, k);
                out.push(':');
                compact(out, item);
            }
            out.push('}');
        }
        other => write(out, other, None, 0),
    }
}

fn write(out: &mut String, v: &Value, indent: Option<usize>, level: usize) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else {
                out.push_str(&float_repr(n.as_f64().unwrap_or(0.0)));
            }
        }
        Value::String(s) => string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                sep(out, indent, level + 1, i == 0);
                write(out, item, indent, level + 1);
            }
            close(out, indent, level);
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, item)) in map.iter().enumerate() {
                sep(out, indent, level + 1, i == 0);
                string(out, k);
                out.push_str(": ");
                write(out, item, indent, level + 1);
            }
            close(out, indent, level);
            out.push('}');
        }
    }
}

fn sep(out: &mut String, indent: Option<usize>, level: usize, first: bool) {
    match indent {
        Some(n) => {
            if !first {
                out.push(',');
            }
            out.push('\n');
            out.extend(std::iter::repeat_n(' ', n * level));
        }
        None => {
            if !first {
                out.push_str(", ");
            }
        }
    }
}

fn close(out: &mut String, indent: Option<usize>, level: usize) {
    if let Some(n) = indent {
        out.push('\n');
        out.extend(std::iter::repeat_n(' ', n * level));
    }
}

/// `json.encoder.py_encode_basestring`: only `"`, `\` and control characters are escaped.
fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Python's `repr(float)`: the shortest digits that round-trip, positional
/// for 1e-4 <= |x| < 1e16 (with ".0" when whole), else `d.ddde+XX`.
pub fn float_repr(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0.0".into() } else { "0.0".into() };
    }
    // shortest round-trip digits and the decimal exponent, from Rust's {:e}
    let sci = format!("{:e}", x);
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let neg = mant.starts_with('-');
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let sign = if neg { "-" } else { "" };
    if (-4..16).contains(&exp) {
        let point = exp + 1; // digits before the decimal point
        let s = if point <= 0 {
            format!("0.{}{}", "0".repeat((-point) as usize), digits)
        } else if point as usize >= digits.len() {
            format!("{}{}.0", digits, "0".repeat(point as usize - digits.len()))
        } else {
            format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
        };
        format!("{sign}{s}")
    } else {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits.clone() };
        let e = if exp < 0 { format!("-{:02}", -exp) } else { format!("+{:02}", exp) };
        format!("{sign}{m}e{e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn floats_like_python_repr() {
        for (x, want) in [
            (5e9, "5000000000.0"), (1.5, "1.5"), (0.1, "0.1"), (1e16, "1e+16"), (1.234e17, "1.234e+17"),
            (1e-5, "1e-05"), (0.0001, "0.0001"), (-2.5, "-2.5"), (123.0, "123.0"), (1767225600.75, "1767225600.75"),
            (9999999999999998.0, "9999999999999998.0"),
        ] {
            assert_eq!(float_repr(x), want, "{x}");
        }
    }

    #[test]
    fn layout_like_json_dump() {
        // json.dumps(v, ensure_ascii=False, indent=1)
        let v = json!({"_v": 1, "a": [], "b": {}, "c": ["ñ", "x\"\n\u{1}"], "d": {"e": null, "f": true}});
        assert_eq!(
            to_string(&v, Some(1)),
            "{\n \"_v\": 1,\n \"a\": [],\n \"b\": {},\n \"c\": [\n  \"ñ\",\n  \"x\\\"\\n\\u0001\"\n ],\n \"d\": {\n  \"e\": null,\n  \"f\": true\n }\n}"
        );
        // json.dumps(v, ensure_ascii=False)
        assert_eq!(to_string(&json!({"a": [1, 2.0], "b": "c"}), None), "{\"a\": [1, 2.0], \"b\": \"c\"}");
        // json.dumps(v, ensure_ascii=False, separators=(",", ":"))
        assert_eq!(to_string_compact(&json!({"a": [1, 2.5, {}], "b": "ñ\"", "c": {"d": null}, "e": []})),
                   "{\"a\":[1,2.5,{}],\"b\":\"ñ\\\"\",\"c\":{\"d\":null},\"e\":[]}");
    }
}
