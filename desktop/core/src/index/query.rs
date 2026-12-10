//! `library.query`: the items of a list, filtered and sorted exactly like Python does it
//! (the web UI's `libFilters()`: `collections`, `kinds`, `favorites`, `tags`, `low_quality`,
//! `q`, the «Fondos» filters `orient`/`min_px`/`color`, and `sort`).
//!
//! Unicode (RYP §7 rule 4): Python's `lower()` is Rust's `to_lowercase()`; `casefold()` is
//! [`casefold`] = `to_lowercase()` plus the folds that differ (ß → ss, ẞ → ss, ς → σ, the ﬀ–ﬆ
//! ligatures). Other differences are accepted (docs/QA.md › C200).

use std::cmp::Ordering;

use serde_json::Value;

use super::Item;
use crate::imageinfo;
use crate::meta::truthy;

/// Python's `str.casefold()`, close enough for sorting and grouping.
pub fn casefold(s: &str) -> String {
    let lower = s.to_lowercase();
    if lower.is_ascii() {
        return lower;
    }
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            _ => out.push(c),
        }
    }
    out
}

/// `str(x)` of a JSON value as Python would have it after `json.loads`.
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

fn get<'a>(f: &'a Value, k: &str) -> Option<&'a Value> {
    f.get(k).filter(|v| truthy(v))
}

fn list(f: &Value, k: &str) -> Vec<String> {
    match get(f, k) {
        Some(Value::Array(a)) => a.iter().map(py_str).collect(),
        Some(Value::String(s)) => s.chars().map(String::from).collect(), // iterating a str
        _ => Vec::new(),
    }
}

/// `max(0, int(f.get("min_px") or 0))`, 0 when it isn't a number.
fn min_px(f: &Value) -> u64 {
    match get(f, "min_px") {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|x| x.trunc() as i64)).unwrap_or(0).max(0) as u64,
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0).max(0) as u64,
        Some(Value::Bool(true)) => 1,
        _ => 0,
    }
}

fn audio_text<'a>(it: &'a Item, k: &str) -> &'a str {
    match &it.audio {
        Some(a) => match k {
            "title" => &a.title,
            "artist" => &a.artist,
            "album" => &a.album,
            _ => "",
        },
        None => "",
    }
}

fn audio_num(it: &Item, k: &str) -> Option<f64> {
    let a = it.audio.as_ref()?;
    match k {
        "duration" => a.duration,
        "bitrate" => a.bitrate.map(|b| b as f64),
        _ => None,
    }
}

fn cmp_f(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The indexes of `items` that pass the filters, in the list's order.
pub fn query(items: &[Item], f: &Value) -> Vec<usize> {
    let null = Value::Null;
    let f = if f.is_object() { f } else { &null };
    let cols = list(f, "collections");
    let kinds = list(f, "kinds");
    let tags: Vec<String> = list(f, "tags").iter().map(|t| t.to_lowercase()).collect();
    let q = get(f, "q").map(py_str).unwrap_or_default().trim().to_lowercase();
    let orient = get(f, "orient").and_then(Value::as_str).filter(|o| ["landscape", "portrait", "square"].contains(o));
    let min_px = min_px(f);
    let color = get(f, "color").map(py_str).map(|c| c.trim_start_matches('#').to_lowercase()).filter(|c| !c.is_empty());
    let wp = orient.is_some() || min_px > 0 || color.is_some();
    let favorites = get(f, "favorites").is_some();
    let low_quality = get(f, "low_quality").is_some();

    let mut out: Vec<usize> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if wp {
            let Some((w, h)) = it.dims.filter(|_| it.kind == "image") else { continue };
            if orient.is_some_and(|o| imageinfo::orientation(w, h) != o) {
                continue;
            }
            if min_px > 0 && (w.min(h) as u64) < min_px {
                continue;
            }
            if let Some(c) = &color {
                if it.color.as_deref() != Some(c.as_str()) {
                    continue;
                }
            }
        }
        if !cols.is_empty() && !cols.contains(&it.col) {
            continue;
        }
        if !kinds.is_empty() && !kinds.iter().any(|k| k == it.kind) {
            continue;
        }
        if favorites && !it.fav {
            continue;
        }
        if !tags.is_empty() {
            let mine: Vec<String> = it.tags.iter().map(|t| t.to_lowercase()).collect();
            if !tags.iter().all(|t| mine.contains(t)) {
                continue;
            }
        }
        if low_quality && !it.audio.as_ref().is_some_and(|a| a.low_quality) {
            continue;
        }
        if !q.is_empty()
            && !it.name.to_lowercase().contains(&q)
            && !it.tags.iter().any(|t| t.to_lowercase().contains(&q))
            && !["title", "artist", "album"].iter().any(|k| audio_text(it, k).to_lowercase().contains(&q))
        {
            continue;
        }
        out.push(i);
    }

    let sort = get(f, "sort").map(py_str).unwrap_or_else(|| "new".into());
    let by = |a: &usize, b: &usize, key: &dyn Fn(&Item) -> (bool, f64)| {
        let (x, y) = (key(&items[*a]), key(&items[*b]));
        x.0.cmp(&y.0).then_with(|| cmp_f(x.1, y.1))
    };
    let base = sort.strip_suffix("_desc").unwrap_or(&sort).to_string();
    match sort.as_str() {
        "old" => out.sort_by(|a, b| (items[*a].mtime, &items[*a].rel).cmp(&(items[*b].mtime, &items[*b].rel))),
        "name" => out.sort_by_cached_key(|i| items[*i].name.to_lowercase()),
        "size" => out.sort_by_key(|i| std::cmp::Reverse(items[*i].size)),
        _ if ["title", "artist", "album"].contains(&base.as_str()) => {
            // empty values last (both ways); then by the rest so albums keep a stable order
            let k = base.as_str();
            let (mut full, empty): (Vec<usize>, Vec<usize>) = out.iter().partition(|&&i| !audio_text(&items[i], k).is_empty());
            let key = |i: usize| {
                let it = &items[i];
                let title = audio_text(it, "title");
                (casefold(audio_text(it, k)), casefold(audio_text(it, "album")), casefold(if title.is_empty() { &it.name } else { title }))
            };
            full.sort_by_cached_key(|&i| key(i));
            if sort.ends_with("_desc") {
                // sorted(reverse=True) keeps equal items in their order
                full = reverse_stable(full, |&i| key(i));
            }
            full.extend(empty);
            out = full;
        }
        "duration" | "bitrate" => {
            let k = sort.clone();
            out.sort_by(|a, b| by(a, b, &|it: &Item| (audio_num(it, &k).is_none(), -audio_num(it, &k).unwrap_or(0.0))))
        }
        "duration_asc" => out.sort_by(|a, b| by(a, b, &|it: &Item| (audio_num(it, "duration").is_none(), audio_num(it, "duration").unwrap_or(0.0)))),
        "bitrate_asc" => out.sort_by(|a, b| by(a, b, &|it: &Item| (audio_num(it, "bitrate").is_none(), audio_num(it, "bitrate").unwrap_or(0.0)))),
        // newest first; carousel slides keep their order
        _ => out.sort_by(|a, b| (std::cmp::Reverse(items[*a].mtime), &items[*a].rel).cmp(&(std::cmp::Reverse(items[*b].mtime), &items[*b].rel))),
    }
    out
}

/// A list sorted ascending by `key`, turned into Python's `sorted(..., reverse=True)`:
/// descending, with equal keys still in their original order.
fn reverse_stable<K: Ord>(sorted: Vec<usize>, key: impl Fn(&usize) -> K) -> Vec<usize> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut last: Option<K> = None;
    for i in sorted {
        let k = key(&i);
        if last.as_ref() == Some(&k) {
            groups.last_mut().unwrap().push(i);
        } else {
            groups.push(vec![i]);
            last = Some(k);
        }
    }
    groups.into_iter().rev().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn it(id: &str, name: &str, date: i64) -> Item {
        Item { id: id.into(), rel: id.into(), name: name.into(), kind: "image", mtime: date, ..Default::default() }
    }

    #[test]
    fn casefold_like_python() {
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(casefold("ÑANDÚ"), "ñandú");
        assert_eq!(casefold("ﬁn"), "fin");
    }

    #[test]
    fn newest_first_with_ties_by_rel_and_the_other_sorts() {
        let items = vec![it("b", "B.jpg", 5), it("a", "a.jpg", 5), it("c", "C.jpg", 9)];
        let ids = |s: &str| query(&items, &json!({"sort": s})).iter().map(|&i| items[i].id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("new"), ["c", "a", "b"]);
        assert_eq!(ids("old"), ["a", "b", "c"]);
        assert_eq!(ids("name"), ["a", "b", "c"]);
        assert_eq!(query(&items, &Value::Null).len(), 3);
        // an unknown sort is "new"
        assert_eq!(ids("whatever"), ["c", "a", "b"]);
    }

    #[test]
    fn descending_keeps_equal_keys_in_order() {
        assert_eq!(reverse_stable(vec![1, 2, 3, 4], |&i| i / 2), vec![4, 2, 3, 1]);
    }

    #[test]
    fn filters_that_python_tolerates() {
        let mut a = it("a", "Foto.jpg", 1);
        a.tags = vec!["Rosa".into()];
        let items = vec![a, it("b", "otra.png", 2)];
        assert_eq!(query(&items, &json!({"q": "  ROSA "})), [0]);
        assert_eq!(query(&items, &json!({"min_px": "abc"})).len(), 2); // not a number: no filter
        assert_eq!(query(&items, &json!({"min_px": 10})).len(), 0); // no size known: out
        assert_eq!(query(&items, &json!({"orient": "diagonal"})).len(), 2);
        assert_eq!(query(&items, &json!({"tags": ["rosa"], "kinds": ["image"]})), [0]);
    }
}
