//! Offline clean-up of song titles (`bakin/tagclean.py`, PLAN 0.14.1, PLAN-1.0 U1c): proposes
//! artist / title / featuring for a library song from its tags and file name, without asking
//! any service. Downloads from YouTube Music already carry good tags; plain YouTube videos come
//! as «Artist - Song (Official Video) [id]» with the channel as artist. `propose` turns those
//! into tags; it never writes anything itself.
//!
//! The regexes are Python's, translated where Rust's `regex` has no lookaround (the video id
//! tail, the bare «feat.» part, the camel-case split of «XVEVO», the Roman numerals): each of
//! those is the same test done in code. Text rules as Python's (`casefold`, NFKC, Python's
//! `\s`/`\w`); the differences left are in docs/QA.md › C213.

use std::sync::OnceLock;

use regex::{Captures, Regex};
use serde_json::{json, Value};

use super::text::{casefold, chars_len, nfkc, py_re, strip, upper_first, ws};
use super::Song;

const NOISE_WORD: &str = concat!(
    r"official\s+(?:music\s+|lyrics?\s+|hd\s+|4k\s+)?(?:video|audio|visuali[sz]er|mv)",
    r"|(?:music\s+)?video\s+(?:oficial|official|lyrics?)|audio\s+oficial",
    r"|lyrics?(?:\s+video)?|letra(?:\s+oficial)?|con\s+letra",
    r"|video\s*clip(?:\s+oficial)?|(?:anime\s+)?music\s+video|with\s+lyrics|4k\s+upgrade|official\s+promo",
    r"|visuali[sz]er|official|video|audio|hd|hq|4k|1080p|720p|explicit|clean|m/?v",
    r"|remaster(?:ed)?\s+\d{4}|\d{4}\s+remaster(?:ed)?|remastered",
);

const QUOTES: &str = "\"'“”‘’«»";
const KEEP_UPPER: [&str; 17] =
    ["DJ", "MC", "EP", "LP", "TV", "UK", "USA", "NYC", "LA", "OK", "BTS", "ABBA", "AC", "DC", "MGMT", "UB", "R&B"];

struct Res {
    id_tail: Regex,
    split: Regex,
    jp_quote: Regex,
    track_no: Regex,
    seq_full: Regex,
    bracket_noise: Regex,
    dash_noise: Regex,
    empty_brackets: Regex,
    feat_bracket: Regex,
    feat_bare: Regex,
    feat_bare_end: Regex,
    feat_split: Regex,
    version: Regex,
    channel: Regex,
    topic: Regex,
    vevo: Regex,
    edge_junk: Regex,
    roman: Regex,
    word: Regex,
    nonword: Regex,
    the: Regex,
    artist_list: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| {
        let seq = format!(r"(?:{NOISE_WORD})(?:\s*[/,&+|-]?\s*(?:{NOISE_WORD}))*");
        Res {
            // r"\s*\[(?=[A-Za-z0-9_-]{11}\])(?![a-z]{11}\]|[A-Z][a-z]{10}\])[A-Za-z0-9_-]{11}\]\s*$":
            // the two «not a word» lookaheads are checked in `strip_id_tail`
            id_tail: py_re(r"\s*\[([A-Za-z0-9_-]{11})\]\s*$"),
            split: py_re(r"\s+([-–—|｜])\s+"),
            jp_quote: py_re(r"^(?P<a>[^「『]+?)\s*[「『](?P<t>[^」』]+)[」』]\s*(?P<rest>.*)$"),
            track_no: py_re(r"^\d{1,3}\.?$"),
            seq_full: py_re(&format!(r"(?i)\A(?:{seq})\z")),
            bracket_noise: py_re(&format!(r"(?i)\s*[(\[【]\s*(?P<n>{seq})\s*[)\]】]")),
            dash_noise: py_re(&format!(r"(?i)\s+[-–—|｜]\s+(?P<n>{seq})\s*$")),
            empty_brackets: py_re(r"\s*(?:\(\s*\)|\[\s*\]|【\s*】)"),
            feat_bracket: py_re(r"(?i)\s*[(\[]\s*(?:feat\.?|ft\.?|featuring|with)\s+(?P<who>[^)\]]+?)\s*[)\]]"),
            // r"\s+(?:feat\.?|ft\.?|featuring)\s+(?P<who>.+?)(?=\s*[(\[【]|\s+[-–—|｜]\s+|$)": the lazy
            // part ends where `feat_bare_end` first matches (see `take_feats`)
            feat_bare: py_re(r"(?i)\s+(?:feat\.?|ft\.?|featuring)\s+"),
            feat_bare_end: py_re(r"\s*[(\[【]|\s+[-–—|｜]\s+|$"),
            feat_split: py_re(r"(?i)\s*(?:,|&|\s+and\s+|\s+y\s+)\s*"),
            version: py_re(
                r"(?i)[(\[][^)\]]*\b(?:remix|live|acoustic|ac[uú]stico|en vivo|slowed|sped up|instrumental|cover|edit|extended|version|versi[oó]n|mix)\b[^)\]]*[)\]]",
            ),
            channel: py_re(r"(?i)\b(?:records|recordings|music|official|tv|channel|entertainment|lyrics)\b|vevo$"),
            topic: py_re(r"(?i)\s+-\s+topic$"),
            vevo: py_re(r"(?i)^(?P<a>.+?)\s*vevo$"),
            edge_junk: py_re(r"^[\s\-–—|｜:~·•,]+|[\s\-–—|｜:~·•,]+$"),
            // r"^(?=[IVX])X{0,3}(?:IX|IV|V?I{0,3})$": the lookahead is «not empty» (checked in code)
            roman: py_re(r"^X{0,3}(?:IX|IV|V?I{0,3})$"),
            word: py_re(r"[^\W\d_]+(?:['’][^\W\d_]+)*"),
            nonword: py_re(r"[\W_]+"),
            the: py_re(r"(?i)^\s*the\s+"),
            artist_list: py_re(r"\s*(?:,|&|;)\s*"),
        }
    })
}

/// `_norm(s)`: NFKC, casefolded, without anything but letters and digits.
fn norm(s: &str) -> String {
    res().nonword.replace_all(&casefold(&nfkc(s)), "").into_owned()
}

/// yt-dlp's trailing «[video id]» out (an 11-letter word in brackets is not an id).
fn strip_id_tail(s: &str) -> String {
    if let Some(c) = res().id_tail.captures(s) {
        let id = &c[1];
        let all_lower = id.chars().all(|c| c.is_ascii_lowercase());
        let capitalized = id.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && id.chars().skip(1).all(|c| c.is_ascii_lowercase());
        if !all_lower && !capitalized {
            let m = c.get(0).unwrap();
            return format!("{}{}", &s[..m.start()], &s[m.end()..]);
        }
    }
    s.to_string()
}

/// `_stem(name)`: the file name without extension, look-alike characters and video id.
fn stem(name: &str) -> String {
    let base = match name.rfind('.') {
        Some(i) => &name[..i],
        None => name,
    };
    let base: String = base.chars().map(|c| match c {
        '⧸' => '/',
        '＂' => '"',
        '｜' => '|',
        c => c,
    }).collect();
    ws(&strip_id_tail(&base))
}

/// `_is_upper(s)`: all cased letters uppercase, in at least two real words.
fn is_upper(s: &str) -> bool {
    let words: Vec<&str> = res()
        .word
        .find_iter(s)
        .map(|m| m.as_str())
        .filter(|w| chars_len(w) > 1 && w.to_uppercase() != w.to_lowercase())
        .collect();
    words.len() >= 2 && words.iter().all(|w| *w == w.to_uppercase())
}

/// `_title_case(s)`: «BOHEMIAN RHAPSODY» → «Bohemian Rhapsody» (DJ, AC, II… stay).
fn title_case(s: &str) -> String {
    res()
        .word
        .replace_all(s, |c: &Captures| {
            let w = &c[0];
            if chars_len(w) == 1 || KEEP_UPPER.contains(&w) || (w.starts_with(['I', 'V', 'X']) && res().roman.is_match(w)) {
                return w.to_string();
            }
            let mut it = w.chars();
            let first = it.next().map(String::from).unwrap_or_default();
            first + &it.as_str().to_lowercase()
        })
        .into_owned()
}

/// `_tidy(s)`: empty brackets, edge junk and wrapping quotes out.
fn tidy(s: &str) -> String {
    let mut s = ws(&res().empty_brackets.replace_all(s, ""));
    for _ in 0..3 {
        s = res().edge_junk.replace_all(&s, "").into_owned();
        let chars: Vec<char> = s.chars().collect();
        if chars.len() > 1 && QUOTES.contains(chars[0]) && QUOTES.contains(chars[chars.len() - 1]) {
            s = strip(&chars[1..chars.len() - 1].iter().collect::<String>()).to_string();
        }
    }
    ws(&s)
}

fn strip_noise(s: &str, removed: &mut Vec<String>) -> String {
    let out = res().bracket_noise.replace_all(s, |c: &Captures| {
        removed.push(ws(&c["n"]));
        String::new()
    });
    ws(&out)
}

fn strip_dash_noise(s: &str, removed: &mut Vec<String>) -> String {
    let mut s = s.to_string();
    loop {
        let Some(c) = res().dash_noise.captures(&s) else { return s };
        let m = c.get(0).unwrap();
        if strip(&s[..m.start()]).is_empty() {
            return s;
        }
        removed.push(ws(&c["n"]));
        s.truncate(m.start());
    }
}

fn take_feats(s: &str, feats: &mut Vec<String>) -> String {
    let r = res();
    let mut push = |who: &str| {
        feats.extend(r.feat_split.split(&ws(who)).filter(|p| !strip(p).is_empty()).map(str::to_string));
    };
    let s = r.feat_bracket.replace_all(s, |c: &Captures| {
        push(&c["who"]);
        String::new()
    });
    // the bare «feat. X»: `who` is the shortest non-empty run followed by a bracket, a dash or the end
    let s = s.as_ref();
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some(m) = r.feat_bare.find_at(s, pos) {
        let mut end = None;
        let mut from = m.end();
        // `.+?`: at least one character, never a newline
        while let Some(c) = s[from..].chars().next() {
            if c == '\n' {
                break;
            }
            from += c.len_utf8();
            if let Some(e) = r.feat_bare_end.find_at(s, from).filter(|e| e.start() == from) {
                end = Some((from, e.start()));
                break;
            }
        }
        let Some((who_end, _)) = end else {
            // no way to end the match here: Python tries the next start
            out.push_str(&s[pos..m.start() + 1]);
            pos = m.start() + 1;
            while !s.is_char_boundary(pos) {
                pos += 1;
            }
            continue;
        };
        out.push_str(&s[pos..m.start()]);
        push(&s[m.end()..who_end]);
        pos = who_end;
    }
    out.push_str(&s[pos..]);
    ws(&out)
}

/// `_clean_artist(a)`: uploader noise out of an artist value; the flag says what changed.
fn clean_artist(a: &str) -> (String, Option<&'static str>) {
    let r = res();
    let a = ws(a);
    let names: Vec<&str> = a.split(',').map(strip).collect();
    if names.len() > 1 {
        let distinct: std::collections::HashSet<String> = names.iter().map(|n| norm(n)).collect();
        if distinct.len() < names.len() {
            let mut seen = vec![];
            for n in names.iter().filter(|n| !n.is_empty()) {
                if !seen.contains(n) {
                    seen.push(*n);
                }
            }
            return (seen.join(", "), Some("dupes"));
        }
    }
    if r.topic.is_match(&a) {
        return (ws(&r.topic.replace_all(&a, "")), Some("topic"));
    }
    if let Some(c) = r.vevo.captures(&a) {
        if chars_len(&a) > 4 {
            // r"(?<=[a-z])(?=[A-Z])" → " ": a space where a lowercase letter meets an uppercase one
            let base = &c["a"];
            let mut out = String::with_capacity(base.len() + 4);
            let mut prev: Option<char> = None;
            for ch in base.chars() {
                if prev.is_some_and(|p| p.is_ascii_lowercase()) && ch.is_ascii_uppercase() {
                    out.push(' ');
                }
                out.push(ch);
                prev = Some(ch);
            }
            return (ws(&out), Some("vevo"));
        }
    }
    (a, None)
}

/// `_same_artist(left, artist)`: the left side of «X - Title» is the tagged artist.
fn same_artist(left: &str, artist: &str) -> bool {
    let r = res();
    let bare = |x: &str| norm(&r.the.replace(x, ""));
    let l = bare(left);
    std::iter::once(artist).chain(r.artist_list.split(artist).filter(|n| !n.is_empty())).any(|a| {
        let a = bare(a);
        !a.is_empty() && (l == a || l.starts_with(&a))
    })
}

fn is_bar(sep: &str) -> bool {
    sep == "|" || sep == "｜"
}

/// What `propose` suggests for a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub artist: String,
    pub title: String,
    /// The cleaned album, only when it changes.
    pub album: Option<String>,
    pub featuring: Vec<String>,
    /// "high" or "low".
    pub confidence: String,
    pub why: String,
}

impl Proposal {
    pub fn to_json(&self) -> Value {
        json!({"artist": self.artist, "title": self.title, "album": self.album, "featuring": self.featuring,
               "confidence": self.confidence, "why": self.why})
    }
}

/// `split = (body[:m.start()], body[m.end():], m.group(1))`.
fn split_of(body: &str) -> Option<(String, String, String)> {
    res().split.captures(body).map(|c| {
        let m = c.get(0).unwrap();
        (body[..m.start()].to_string(), body[m.end()..].to_string(), c[1].to_string())
    })
}

/// `propose(item)`: proposed tags for a library song, or `None` when nothing would change.
/// Reads `name`, `title`, `artist`, `album` and `uploader`.
pub fn propose(item: &Song) -> Option<Proposal> {
    let r = res();
    let cur_title = ws(&item.title);
    let cur_artist = ws(&item.artist);
    let cur_album = ws(&item.album);
    let uploader = ws(&item.uploader);
    let base = if cur_title.is_empty() { stem(&item.name) } else { cur_title.clone() };
    if base.is_empty() {
        return None;
    }

    let mut why: Vec<String> = vec![];
    let mut removed: Vec<String> = vec![];
    let mut feats: Vec<String> = vec![];
    let (tag_artist, flag) = clean_artist(&cur_artist);
    match flag {
        Some("topic") => why.push("quita «- Topic» del artista".into()),
        Some("vevo") => why.push("quita «VEVO» del artista".into()),
        Some("dupes") => why.push("quita artistas repetidos".into()),
        _ => {}
    }
    let mut channelish = !cur_artist.is_empty()
        && flag != Some("topic")
        && (flag == Some("vevo") || r.channel.is_match(&cur_artist) || (!uploader.is_empty() && norm(&cur_artist) == norm(&uploader)));

    let noiseless = strip_noise(&base, &mut removed);
    let mut body = take_feats(&noiseless, &mut feats);
    let mut split = split_of(&body);
    // «RHINO» / «ZZ Top - Gimme All Your Lovin'»: the tag is the label or the channel, the
    // title names the artist (seen on the user's library, 2026-11-07); low, for a look
    let dashless = strip_dash_noise(&body, &mut vec![]);
    let clean = r.split.captures(&dashless).map(|c| (c.get(0).unwrap().start(), c[1].to_string()));
    let label = match &clean {
        Some((start, sep)) if !cur_artist.is_empty() && !cur_title.is_empty() => {
            // `clean.start()` is an index into the dash-stripped body, used on `body` as Python does
            let left = body.get(..*start).unwrap_or(&body);
            !is_bar(sep)
                && !same_artist(left, &tag_artist)
                && !norm(&base).contains(&norm(&tag_artist))
                && !r.track_no.is_match(strip(left))
        }
        _ => false,
    };
    channelish = channelish || label;
    let mut high = true;
    let (mut artist, mut title, upper, artist_upper);

    if !cur_artist.is_empty()
        && !cur_title.is_empty()
        && (split.is_none() || !channelish || same_artist(&split.as_ref().unwrap().0, &tag_artist))
    {
        // rule 1: real tags (YouTube Music); only clean them
        artist = tag_artist.clone();
        title = body.clone();
        upper = is_upper(&cur_title);
        let inside = split.as_ref().is_some_and(|(left, _, sep)| {
            !same_artist(left, &tag_artist)
                && chars_len(&norm(&tag_artist)) > 2
                && norm(left).contains(&norm(&tag_artist))
                && !is_bar(sep)
        });
        if inside {
            // «Kanye West» / «Jay-Z & Kanye West - Song»: the title's artists are the full credit
            let (left, right, _) = split.clone().unwrap();
            artist = take_feats(&left, &mut feats);
            title = right;
            why.push("toma el crédito completo del título".into());
        } else if split.as_ref().is_some_and(|(left, _, _)| same_artist(left, &tag_artist)) {
            let (left, right, _) = split.clone().unwrap();
            let left = take_feats(&left, &mut feats);
            if flag == Some("vevo") && norm(&left) == norm(&tag_artist) {
                artist = tidy(&left);
            }
            title = right;
            why.push("quita el artista repetido del título".into());
        } else if channelish {
            high = false;
            why.push("el artista puede ser el canal".into());
        }
        artist_upper = false;
    } else {
        // rule 2: «Artist - Title» in the title (or the file name)
        upper = is_upper(&base);
        artist_upper = upper;
        if let Some((left, right, _)) = split.clone() {
            if r.track_no.is_match(strip(&left)) {
                body = right;
                why.push("quita el número de pista".into());
                split = split_of(&body);
            }
        }
        let jp = if split.is_some() { None } else { r.jp_quote.captures(&body) };
        let fallback = if tag_artist.is_empty() { clean_artist(&uploader).0 } else { tag_artist.clone() };
        if let Some((left, right, sep)) = split.clone() {
            let left = take_feats(&left, &mut feats);
            let known = if fallback.is_empty() { String::new() } else { norm(&fallback) };
            if !known.is_empty() && norm(&right) == known && norm(&left) != known {
                artist = right;
                title = left;
                high = false;
                why.push("orden dudoso: parece «Título - Artista»".into());
            } else {
                artist = left.clone();
                title = right.clone();
                why.push("separa artista y título".into());
                if label {
                    high = false;
                    why.push(format!("«{cur_artist}» parece el sello o el canal"));
                }
                if is_bar(&sep)
                    || (r.version.is_match(&left) && !r.version.is_match(&right))
                    || r.split.is_match(&strip_dash_noise(&right, &mut vec![]))
                    || chars_len(&left) > 60
                {
                    high = false;
                    why.push("separación dudosa".into());
                }
            }
        } else if let Some(jp) = jp.filter(|jp| {
            let rest = &jp["rest"];
            rest.trim_matches([' ', '-', '–', '—', '|']).is_empty()
                || r.seq_full.is_match(strip_noise(rest, &mut vec![]).trim_matches([' ', '-', '–', '—', '|']))
        }) {
            artist = jp["a"].to_string();
            title = jp["t"].to_string();
            why.push("separa artista y título".into());
        } else {
            artist = fallback.clone();
            title = body.clone();
            high = false;
            if !fallback.is_empty() && fallback != cur_artist {
                why.push("artista tomado del canal".into());
            }
        }
    }

    let t = strip_dash_noise(&title, &mut removed);
    title = tidy(&take_feats(&t, &mut feats));
    artist = tidy(&artist);
    if title.is_empty() {
        return None;
    }
    if upper {
        title = title_case(&title);
        if artist_upper {
            artist = title_case(&artist);
        }
        why.push("pasa de MAYÚSCULAS a mayúsculas iniciales".into());
    }
    let mut seen = vec![norm(&artist)];
    let mut featuring = vec![];
    for f in feats.iter().map(|f| tidy(f)) {
        if !f.is_empty() && !seen.contains(&norm(&f)) {
            seen.push(norm(&f));
            featuring.push(if upper && f == f.to_uppercase() && chars_len(&f) > 3 { title_case(&f) } else { f });
        }
    }
    if !featuring.is_empty() {
        why.push("pasa los invitados (feat.) aparte".into());
    }
    if let Some(first) = removed.first() {
        why.push(format!("quita «{first}»{}", if removed.len() > 1 { " y más" } else { "" }));
    }

    let album = if cur_album.is_empty() { String::new() } else { tidy(&strip_dash_noise(&strip_noise(&cur_album, &mut vec![]), &mut vec![])) };
    let album_out = (!album.is_empty() && album != cur_album).then_some(album);
    if artist == cur_artist && title == base && album_out.is_none() && featuring.is_empty() {
        return None;
    }
    if artist == cur_artist && title == cur_title && album_out.is_none() {
        return None;
    }
    let mut uniq: Vec<&str> = vec![];
    for w in &why {
        if !uniq.contains(&w.as_str()) {
            uniq.push(w);
        }
    }
    let reason = if uniq.is_empty() { "limpia el título".to_string() } else { uniq.join("; ") };
    Some(Proposal {
        artist,
        title,
        album: album_out,
        featuring,
        confidence: if high { "high" } else { "low" }.into(),
        why: upper_first(&reason),
    })
}

/// What the library shows for a song whose title says «Artist - Title» while its artist tag is a
/// YouTube channel or missing (QA C915: «DJ Tiesto - Welcome To Ibiza» by «UZUMAKI NARUTO
/// CSGO»): the artist and title [`propose`] splits out of the title (its rule 2, the one
/// «Limpiar títulos y artistas» offers), without touching the file. None when the tags already
/// read well or the split is doubtful (an order or a separator it isn't sure of).
pub fn shown_split(item: &Song) -> Option<(String, String)> {
    let p = propose(item)?;
    let why = p.why.to_lowercase();
    if !why.contains("separa artista y título") || why.contains("dudos") || p.artist.is_empty() || p.title.is_empty() {
        return None;
    }
    Some((p.artist, p.title))
}

/// [`shown_split`] over a list: the songs as the library shows them, and what each changed one's
/// tags really say (id → (title, artist)), for «Limpiar títulos y artistas», which works on the
/// files' own tags.
pub fn shown(songs: &mut [Song]) -> std::collections::HashMap<String, (String, String)> {
    let mut raw = std::collections::HashMap::new();
    for s in songs.iter_mut() {
        if let Some((artist, title)) = shown_split(s) {
            raw.insert(s.id.clone(), (std::mem::replace(&mut s.title, title), std::mem::replace(&mut s.artist, artist)));
        }
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "[dQw4w9WgXcQ]";

    fn item(name: &str, title: &str, artist: &str, uploader: &str) -> Song {
        Song { name: name.into(), title: title.into(), artist: artist.into(), uploader: uploader.into(), ..Song::default() }
    }

    // QA C915: the channel isn't the artist; real tags are left as they are
    #[test]
    fn the_list_shows_the_artist_of_the_title_not_the_channel() {
        let tiesto = item("x.opus", "DJ Tiesto - Welcome To Ibiza", "UZUMAKI NARUTO CSGO", "");
        assert_eq!(shown_split(&tiesto), Some(("DJ Tiesto".into(), "Welcome To Ibiza".into())));
        let violins = item("x.mp3", "F-777 - Dance of The Violins", "jojo973", "");
        assert_eq!(shown_split(&violins), Some(("F-777".into(), "Dance of The Violins".into())));
        let fine = item("x.opus", "Welcome To Ibiza", "DJ Tiesto", "");
        assert_eq!(shown_split(&fine), None);
        let mut songs = vec![Song { id: "a".into(), ..tiesto }, Song { id: "b".into(), ..fine }];
        let raw = shown(&mut songs);
        assert_eq!((songs[0].artist.as_str(), songs[0].title.as_str()), ("DJ Tiesto", "Welcome To Ibiza"));
        assert_eq!(raw.get("a"), Some(&("DJ Tiesto - Welcome To Ibiza".to_string(), "UZUMAKI NARUTO CSGO".to_string())));
        assert!(!raw.contains_key("b") && songs[1].artist == "DJ Tiesto");
    }

    fn named(name: String) -> Song {
        item(&name, "", "", "")
    }

    /// test_tagclean.py CASES: (item, artist, title, featuring, confidence)
    fn cases() -> Vec<(Song, &'static str, &'static str, Vec<&'static str>, &'static str)> {
        vec![
            // rule 2: «Artist - Title» from the file name
            (named(format!("Bad Bunny - Tití Me Preguntó (Official Video) {ID}.opus")), "Bad Bunny", "Tití Me Preguntó", vec![], "high"),
            (named(format!("Daddy Yankee - Gasolina (Video Oficial) {ID}.m4a")), "Daddy Yankee", "Gasolina", vec![], "high"),
            (named(format!("Shakira - Hips Don't Lie (Audio Oficial) {ID}.opus")), "Shakira", "Hips Don't Lie", vec![], "high"),
            (named(format!("Drake - Passionfruit (Lyrics) {ID}.mp3")), "Drake", "Passionfruit", vec![], "high"),
            (named(format!("Maná - Rayando el Sol (Letra) {ID}.opus")), "Maná", "Rayando el Sol", vec![], "high"),
            (named(format!("Artist - Song [Official Music Video] [HD] {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named(format!("Artist - Song (Official Visualizer) {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named(format!("Artist – Song (Lyric Video) {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named(format!("Artist — Song (4K) {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named(format!("Artist - Song - Official Video {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named(format!("Taylor Swift - Clean {ID}.opus")), "Taylor Swift", "Clean", vec![], "high"),
            (named(format!("Artist - \"Song\" {ID}.opus")), "Artist", "Song", vec![], "high"),
            (named("Artist - Song.flac".into()), "Artist", "Song", vec![], "high"),
            // versions stay in the title
            (named(format!("Artist - Song (Slowed + Reverb) {ID}.opus")), "Artist", "Song (Slowed + Reverb)", vec![], "high"),
            (named(format!("Artist - Song (Live at Wembley) [HD] {ID}.opus")), "Artist", "Song (Live at Wembley)", vec![], "high"),
            (named(format!("Artist - Song (Acoustic Version) (Official Audio) {ID}.opus")), "Artist", "Song (Acoustic Version)", vec![], "high"),
            (named(format!("Artist - Song (Remix) {ID}.opus")), "Artist", "Song (Remix)", vec![], "high"),
            // featuring
            (named(format!("Calvin Harris ft. Rihanna - This Is What You Came For (Official Video) {ID}.opus")),
             "Calvin Harris", "This Is What You Came For", vec!["Rihanna"], "high"),
            (named(format!("Artist - Song (feat. Other & Third) [Official Audio] {ID}.opus")), "Artist", "Song", vec!["Other", "Third"], "high"),
            (named(format!("Artist - Song (with Guest) {ID}.opus")), "Artist", "Song", vec!["Guest"], "high"),
            (named(format!("Artist - Song featuring Guest (Remix) {ID}.opus")), "Artist", "Song (Remix)", vec!["Guest"], "high"),
            (named(format!("Artist feat. Guest - Song {ID}.opus")), "Artist", "Song", vec!["Guest"], "high"),
            // Japanese
            (named(format!("米津玄師 - Lemon {ID}.opus")), "米津玄師", "Lemon", vec![], "high"),
            (named(format!("YOASOBI「夜に駆ける」 Official Music Video {ID}.opus")), "YOASOBI", "夜に駆ける", vec![], "high"),
            (named(format!("Aimer - 残響散歌 (Official Video) {ID}.opus")), "Aimer", "残響散歌", vec![], "high"),
            // all caps
            (named(format!("QUEEN - BOHEMIAN RHAPSODY (OFFICIAL VIDEO) {ID}.opus")), "Queen", "Bohemian Rhapsody", vec![], "high"),
            (named(format!("DJ SNAKE - LET ME LOVE YOU (LYRIC VIDEO) {ID}.opus")), "DJ Snake", "Let Me Love You", vec![], "high"),
            (named(format!("ROCKY II - EYE OF THE TIGER {ID}.opus")), "Rocky II", "Eye Of The Tiger", vec![], "high"),
            (named(format!("Rosalía - DESPECHÁ (Official Video) {ID}.opus")), "Rosalía", "DESPECHÁ", vec![], "high"),
            // rule 1: real tags (YouTube Music), only cleaned
            (item("x.opus", "Tití Me Preguntó", "Bad Bunny - Topic", ""), "Bad Bunny", "Tití Me Preguntó", vec![], "high"),
            (item("x.flac", "Bohemian Rhapsody - Remastered 2011", "Queen", ""), "Queen", "Bohemian Rhapsody", vec![], "high"),
            (item("x.flac", "Wish You Were Here (2011 Remastered)", "Pink Floyd", ""), "Pink Floyd", "Wish You Were Here", vec![], "high"),
            (item("x.opus", "Bad Bunny - Tití Me Preguntó (Official Video)", "BadBunnyVEVO", "BadBunnyVEVO"),
             "Bad Bunny", "Tití Me Preguntó", vec![], "high"),
            (item("x.opus", "Song (feat. Guest)", "Artist", ""), "Artist", "Song", vec!["Guest"], "high"),
            // the tag is a label: right, but for a look (2026-11-07)
            (item("x.opus", "Real Artist - Song", "Some Records", "Some Records"), "Real Artist", "Song", vec![], "low"),
            // rule 1 but the artist may be the channel
            (item("x.opus", "Me Porto Bonito", "BadBunnyVEVO", ""), "Bad Bunny", "Me Porto Bonito", vec![], "low"),
            (item("x.opus", "Song (Official Video)", "Some Records", "Some Records"), "Some Records", "Song", vec![], "low"),
            // ambiguous splits: low
            (item(&format!("Despacito - Luis Fonsi {ID}.opus"), "", "", "Luis Fonsi"), "Luis Fonsi", "Despacito", vec![], "low"),
            (named(format!("Despacito (Remix) - Luis Fonsi {ID}.opus")), "Despacito (Remix)", "Luis Fonsi", vec![], "low"),
            (named(format!("Song Title | Artist Name {ID}.opus")), "Song Title", "Artist Name", vec![], "low"),
            (named(format!("Artist - Song - Live {ID}.opus")), "Artist", "Song - Live", vec![], "low"),
            (named("01 - Intro.flac".into()), "", "Intro", vec![], "low"),
            (item(&format!("Song (Official Video) {ID}.opus"), "", "", "Some Artist - Topic"), "Some Artist", "Song", vec![], "low"),
        ]
    }

    // test_tagclean.py::test_propose (44 cases)
    #[test]
    fn propose_cases() {
        let mut bad = vec![];
        for (it, artist, title, feats, conf) in cases() {
            let Some(p) = propose(&it) else {
                bad.push(format!("{}: None", it.name));
                continue;
            };
            let got = (p.artist.as_str(), p.title.as_str(), p.featuring.iter().map(String::as_str).collect::<Vec<_>>(), p.confidence.as_str());
            if got != (artist, title, feats.clone(), conf) {
                bad.push(format!("{} / {}: {got:?} != {:?}", it.name, it.title, (artist, title, feats, conf)));
            }
            assert!(p.why.chars().next().is_some_and(char::is_uppercase), "{}", p.why);
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    // test_tagclean.py::test_nothing_to_change (9 cases)
    #[test]
    fn nothing_to_change() {
        let mut album = item("x.opus", "Tití Me Preguntó", "Bad Bunny", "");
        album.album = "Un Verano Sin Ti".into();
        for it in [
            album,
            item("x.opus", "Clean", "Taylor Swift", ""),
            item("x.opus", "夜に駆ける", "YOASOBI", ""),
            item("x.opus", "HUMBLE.", "Kendrick Lamar", ""),
            item("x.opus", "Song (Live)", "ABBA", ""),
            named(format!("Song Without Artist {ID}.opus")),
            named(format!("Rocky II Theme {ID}.opus")),
            item("Song.flac", "", "", ""),
            named(String::new()),
        ] {
            assert_eq!(propose(&it), None, "{it:?}");
        }
    }

    // test_tagclean.py::test_album_noise_and_details
    #[test]
    fn album_noise_and_details() {
        let mut it = item("x.opus", "Song", "Artist", "");
        it.album = "Song (Official Audio)".into();
        let p = propose(&it).unwrap();
        assert_eq!((p.album.as_deref(), p.title.as_str()), (Some("Song"), "Song"));
        let mut it = named(format!("Artist - Song (Official Video) {ID}.opus"));
        it.album = "Real Album".into();
        assert_eq!(propose(&it).unwrap().album, None); // nothing to clean there: left as is
        // yt-dlp's Windows-safe look-alikes in file names
        let p = propose(&named(format!("AC⧸DC - Back In Black {ID}.opus"))).unwrap();
        assert_eq!((p.artist.as_str(), p.title.as_str()), ("AC/DC", "Back In Black"));
        // an 11-letter word in brackets is not a video id
        assert_eq!(propose(&named("Artist - Song [Unreleased1].opus".into())).unwrap().title, "Song");
        assert_eq!(propose(&named("Artist - Song [Instrumentl].opus".into())).unwrap().title, "Song [Instrumentl]");
    }

    // test_tagclean.py::test_deterministic
    #[test]
    fn deterministic() {
        let it = named(format!("Calvin Harris ft. Rihanna - This Is What You Came For (Official Video) {ID}.opus"));
        let first = propose(&it);
        assert!((0..5).all(|_| propose(&it) == first));
    }

    // test_tagclean.py::test_library_cases (8 cases)
    #[test]
    fn library_cases() {
        for (artist, title, want_artist, want_title, conf) in [
            // seen on the user's library (2026-11-07): the tag is the label or the channel
            ("RHINO", "ZZ Top - Gimme All Your Lovin' (Official Music Video) [HD]", "ZZ Top", "Gimme All Your Lovin'", "low"),
            ("Song des Tages", "Madcon – Don’t Worry feat. Ray Dalton [Official Video]", "Madcon", "Don’t Worry", "low"),
            // the title's artist is one of the tagged ones, or the same with «The»
            ("bbno$, ironmouse", "bbno$ - 1-800 (ft. ironmouse)", "bbno$, ironmouse", "1-800", "high"),
            ("Black Eyed Peas", "The Black Eyed Peas - Rock That Body (Official Music Video)", "Black Eyed Peas", "Rock That Body", "high"),
            // more noise
            ("BLAKE", "BLAKE - LENGUA DE SERPIENTE [VIDEOCLIP OFICIAL]", "BLAKE", "Lengua De Serpiente", "high"),
            ("Disturbed", "Disturbed - Stupify (Official Music Video) [4K Upgrade]", "Disturbed", "Stupify", "high"),
            // the tagged artist is one of the title's
            ("Kanye West", "Jay-Z & Kanye West - No Church In The Wild ft. Frank Ocean", "Jay-Z & Kanye West", "No Church In The Wild", "high"),
            ("The Rolling Stones", "The Rolling Stones - Miss You - OFFICIAL PROMO", "The Rolling Stones", "Miss You", "high"),
        ] {
            let p = propose(&item("x.opus", title, artist, "")).unwrap_or_else(|| panic!("{title}"));
            assert_eq!((p.artist.as_str(), p.title.as_str(), p.confidence.as_str()), (want_artist, want_title, conf), "{title}");
        }
    }

    // test_tagclean.py::test_a_name_listed_twice_once
    #[test]
    fn a_name_listed_twice_once() {
        let p = propose(&item("x.opus", "Amazing Break", "TERRASPEX, Shota Horie, Shota Horie", "")).unwrap();
        assert_eq!(p.artist, "TERRASPEX, Shota Horie");
    }
}
