//! Duplicate songs in the music library, without acoustic fingerprints (`bakin/dupes.py`,
//! PLAN 0.14.3, PLAN-1.0 U1c).
//!
//! Two songs are the same when their normalized title and main artist match and their
//! durations are within [`DURATION_TOLERANCE`] seconds. "Normalized" drops what YouTube adds
//! to a title ((Official Video), [4K], (Lyrics), feat. parts, accents, case, punctuation) but
//! keeps the words that make a different recording (remix, live, acoustic…), so "Song" and
//! "Song (Remix)" are never duplicates. Inside a group the copies go best first
//! ([`quality_rank`]): lossless > Opus > AAC/Vorbis > MP3 > other, whatever the bitrate; then
//! bitrate, size and date. Pure functions; nothing is read or written here.
//!
//! Text rules as Python's (`casefold` + NFKD without combining marks; `\w` without marks):
//! the few differences are in docs/QA.md › C213.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

use super::text::{fold_accents, py_re, strip};
use super::Song;

pub const DURATION_TOLERANCE: f64 = 2.0;
pub const LOSSLESS: [&str; 5] = ["flac", "alac", "pcm", "wav", "aiff"];

struct Res {
    version_words: Regex,
    noise_words: Regex,
    feat: Regex,
    feat_until_dash: Regex,
    dash_or_end: Regex,
    bracket: Regex,
    punct: Regex,
    id_suffix: Regex,
    artist_split: Regex,
    topic: Regex,
    dash_split: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| Res {
        version_words: py_re(
            r"\b(remix|rmx|live|en vivo|acoustic|acustico|acustica|instrumental|slowed|reverb|sped up|speed up|nightcore|cover|edit|extended|demo|karaoke|8d|mashup|bootleg)\b",
        ),
        noise_words: py_re(
            r"\b(official|oficial|video|videoclip|clip|audio|lyrics?|letra|visuali[sz]er|hd|hq|4k|1080p|720p|remaster(ed)?|remasterizado|explicit|clean|mv|m v|music video|color coded|subtitulado|sub espanol|mono|stereo|(19|20)\d\d)\b",
        ),
        feat: py_re(r"\b(feat|ft|featuring)\b\.?.*$"),
        // r"\b(?:feat|ft|featuring)\b\.?.*?(?=\s-\s|$)": Rust has no lookahead, so the start
        // is found here and the end (the next " - " or the end) by `dash_or_end`
        feat_until_dash: py_re(r"\b(?:feat|ft|featuring)\b\.?"),
        dash_or_end: py_re(r"\s-\s|$"),
        bracket: py_re(r"[(\[{（【]([^)\]}）】]*)[)\]}）】]"),
        punct: py_re(r"[\W_]+"),
        id_suffix: py_re(r"\s*\[[A-Za-z0-9_-]{11}\]\s*$"),
        artist_split: py_re(r"\s*(?:,|;|&|\bfeat\b\.?|\bft\b\.?|\bfeaturing\b)\s*"),
        topic: py_re(r"\s+-\s+topic$"),
        dash_split: py_re(r"\s+-\s+"),
    })
}

/// `" ".join(PUNCT.sub(" ", s).split())`.
fn words(s: &str) -> String {
    res().punct.replace_all(s, " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `VERSION_WORDS.findall(words)`.
fn versions(words: &str) -> Vec<&str> {
    res().version_words.captures_iter(words).filter_map(|c| c.get(1)).map(|m| m.as_str()).collect()
}

fn clean_bracket(inner: &str) -> String {
    let inner = res().feat.replace(strip(inner), "").into_owned();
    let w = strip(&res().punct.replace_all(&inner, " ")).to_string();
    if w.is_empty() {
        return " ".into();
    }
    let v = versions(&w);
    if !v.is_empty() {
        return format!(" {} ", v.join(" "));
    }
    if res().noise_words.is_match(&w) {
        return " ".into();
    }
    format!(" {inner} ") // unknown content ("Part 2", "Taylor's Version"): keep
}

/// `FEAT_UNTIL_DASH.sub(" ", s)`: a feat. part up to the next " - " (or the end) becomes a space.
fn drop_feat_until_dash(s: &str) -> String {
    let r = res();
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while let Some(m) = r.feat_until_dash.find_at(s, pos) {
        // the lazy `.*?` stops at the first place where " - " or the end follows
        let end = r.dash_or_end.find_at(s, m.end()).map(|e| e.start()).unwrap_or(s.len());
        out.push_str(&s[pos..m.start()]);
        out.push(' ');
        pos = end; // > m.start(): the start always holds a word
        if pos >= s.len() {
            break;
        }
    }
    out.push_str(&s[pos..]);
    out
}

/// `normalize(text)`: a title or artist reduced to what identifies the recording.
pub fn normalize(text: &str) -> String {
    let r = res();
    let s = fold_accents(text);
    let s = r.bracket.replace_all(&s, |c: &regex::Captures| clean_bracket(&c[1])).into_owned();
    let s = drop_feat_until_dash(&s);
    // " - Remastered 2009", " - Official Video": trailing dash parts that are only noise
    let parts: Vec<&str> = r.dash_split.split(&s).collect();
    let mut kept: Vec<String> = vec![parts[0].to_string()];
    for p in &parts[1..] {
        let w = strip(&r.punct.replace_all(p, " ")).to_string();
        if r.version_words.is_match(&w) {
            kept.push(versions(&w).join(" "));
        } else if w.is_empty() || r.noise_words.is_match(&w) {
            continue;
        } else {
            kept.push(p.to_string());
        }
    }
    words(&kept.join(" "))
}

/// `_strict(text)`: only case, accents and punctuation folded (when a duration is missing).
fn strict(text: &str) -> String {
    words(&fold_accents(text))
}

/// `_from_name(name)`: (artist, title) from "Artist - Title [abcdefghijk].opus".
fn from_name(name: &str) -> (String, String) {
    let stem = match name.rfind('.') {
        Some(i) => &name[..i],
        None => name,
    };
    let stem = res().id_suffix.replace(stem, "");
    let stem = strip(&stem);
    match stem.split_once(" - ") {
        Some((a, t)) => (strip(a).to_string(), strip(t).to_string()),
        None => (String::new(), stem.to_string()),
    }
}

fn artist_title(it: &Song) -> (String, String) {
    let mut title = strip(&it.title).to_string();
    let mut artist = strip(&it.artist).to_string();
    if title.is_empty() || artist.is_empty() {
        let (fa, ft) = from_name(&it.name);
        if title.is_empty() {
            title = ft;
        }
        if artist.is_empty() {
            artist = fa;
        }
    }
    (artist, title)
}

/// `main_artist(artist)`: the first artist of "A, B & C feat. D", normalized.
pub fn main_artist(artist: &str) -> String {
    let r = res();
    let a = fold_accents(artist);
    let a = r.topic.replace(strip(&a), "").into_owned();
    let first = if a.is_empty() { "" } else { r.artist_split.splitn(&a, 2).next().unwrap_or("") };
    normalize(if first.is_empty() { &a } else { first })
}

/// `quality_rank(item)`: bigger is better, (format tier, bitrate, size, mtime).
pub fn quality_rank(it: &Song) -> (u8, f64, f64, f64) {
    let codec = it.codec.to_lowercase();
    let tier = if it.lossless || LOSSLESS.contains(&codec.as_str()) {
        4
    } else {
        match codec.as_str() {
            "opus" => 3,
            "aac" | "vorbis" => 2,
            "mp3" => 1,
            _ => 0,
        }
    };
    (tier, it.bitrate.unwrap_or(0.0), it.size.unwrap_or(0.0), it.mtime.unwrap_or(0.0))
}

fn best_first(items: &mut [&Song]) {
    items.sort_by(|a, b| {
        let (qa, qb) = (quality_rank(a), quality_rank(b));
        qb.0.cmp(&qa.0)
            .then(qb.1.total_cmp(&qa.1))
            .then(qb.2.total_cmp(&qa.2))
            .then(qb.3.total_cmp(&qa.3))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn duration(it: &Song) -> Option<f64> {
    it.duration.filter(|d| *d > 0.0)
}

/// `_split_by_duration`: clusters where every pair is within the tolerance (no chaining).
fn split_by_duration<'a>(mut items: Vec<&'a Song>) -> Vec<Vec<&'a Song>> {
    items.sort_by(|a, b| duration(a).unwrap_or(0.0).total_cmp(&duration(b).unwrap_or(0.0)).then_with(|| a.id.cmp(&b.id)));
    let mut out: Vec<Vec<&Song>> = vec![];
    for it in items {
        match out.last_mut() {
            Some(c) if duration(it).unwrap_or(0.0) - duration(c[0]).unwrap_or(0.0) <= DURATION_TOLERANCE + 1e-9 => c.push(it),
            _ => out.push(vec![it]),
        }
    }
    out
}

/// A group of copies of one song.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: String,
    pub best: String,
    /// Ids, best first.
    pub items: Vec<String>,
    pub why: String,
    pub sure: bool,
}

impl Group {
    pub fn to_json(&self) -> Value {
        json!({"key": self.key, "best": self.best, "items": self.items, "why": self.why, "sure": self.sure})
    }
}

/// `groups(items)`: groups of 2+ songs that are the same, sorted by artist and title.
pub fn groups(items: &[Song]) -> Vec<Group> {
    // buckets in the order first seen (a dict in Python), each member with its strict key
    let mut order: Vec<(String, String)> = vec![];
    let mut buckets: HashMap<(String, String), Vec<(&Song, String)>> = HashMap::new();
    for it in items {
        let (artist, title) = artist_title(it);
        let t = normalize(&title);
        if t.is_empty() {
            continue;
        }
        let key = (main_artist(&artist), t);
        let strict_key = format!("{}|{}", strict(&artist), strict(&title));
        let b = buckets.entry(key.clone()).or_default();
        if b.is_empty() {
            order.push(key);
        }
        b.push((it, strict_key));
    }

    let mut result: Vec<((String, String, usize), Group)> = vec![];
    for key in order {
        let members = &buckets[&key];
        if members.len() < 2 {
            continue;
        }
        let (a, t) = &key;
        let strict_of = |s: &Song| members.iter().find(|(m, _)| std::ptr::eq(*m, s)).map(|(_, k)| k.as_str()).unwrap_or("");
        let timed: Vec<&Song> = members.iter().filter(|(m, _)| duration(m).is_some()).map(|(m, _)| *m).collect();
        let mut untimed: Vec<&Song> = members.iter().filter(|(m, _)| duration(m).is_none()).map(|(m, _)| *m).collect();
        untimed.sort_by(|x, y| x.id.cmp(&y.id));
        let mut clusters: Vec<(Vec<&Song>, bool)> = split_by_duration(timed).into_iter().map(|c| (c, true)).collect();
        let mut loose: Vec<(String, Vec<&Song>)> = vec![];
        for it in untimed {
            // without a duration the tags must match exactly (case and accents aside)
            let k = strict_of(it);
            if let Some(home) = clusters.iter_mut().find(|(c, _)| c.iter().any(|o| strict_of(o) == k)) {
                home.0.push(it);
                home.1 = false;
            } else if let Some(l) = loose.iter_mut().find(|(lk, _)| lk == k) {
                l.1.push(it);
            } else {
                loose.push((k.to_string(), vec![it]));
            }
        }
        loose.sort_by(|x, y| x.0.cmp(&y.0));
        clusters.extend(loose.into_iter().map(|(_, v)| (v, false)));
        let mut n = 0;
        for (mut c, sure) in clusters {
            if c.len() < 2 {
                continue;
            }
            best_first(&mut c);
            let ids: Vec<String> = c.iter().map(|s| s.id.clone()).collect();
            result.push((
                (a.clone(), t.clone(), n),
                Group {
                    key: if n > 0 { format!("{a}|{t}|{n}") } else { format!("{a}|{t}") },
                    best: ids[0].clone(),
                    items: ids,
                    why: if sure { "Mismo título, artista y duración" } else { "Mismo título y artista (sin duración para comparar)" }
                        .into(),
                    sure,
                },
            ));
            n += 1;
        }
    }
    result.sort_by(|x, y| x.0.cmp(&y.0));
    result.into_iter().map(|(_, g)| g).collect()
}

/// `groups()` over the JSON items Python passes (anything that isn't a song with an id is skipped).
pub fn groups_json(items: &[Value]) -> Vec<Group> {
    let songs: Vec<Song> = items.iter().filter_map(Song::from_json).collect();
    groups(&songs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `test_dupes.song(id, ...)`.
    struct S {
        s: Song,
    }

    fn song(id: &str) -> S {
        S {
            s: Song {
                id: id.into(),
                name: "Artist - Song.opus".into(),
                title: "Song".into(),
                artist: "Artist".into(),
                duration: Some(200.0),
                codec: "opus".into(),
                bitrate: Some(160.0),
                size: Some(4_000_000.0),
                mtime: Some(1000.0),
                ..Song::default()
            },
        }
    }

    impl S {
        fn title(mut self, t: &str) -> S {
            self.s.title = t.into();
            self.rename()
        }
        fn artist(mut self, a: &str) -> S {
            self.s.artist = a.into();
            self.rename()
        }
        fn codec(mut self, c: &str) -> S {
            self.s.codec = c.into();
            self.s.lossless = ["flac", "alac", "pcm"].contains(&c);
            self.rename()
        }
        fn rename(mut self) -> S {
            self.s.name = format!("{} - {}.{}", self.s.artist, self.s.title, self.s.codec);
            self
        }
        fn name(mut self, n: &str) -> S {
            self.s.name = n.into();
            self
        }
        fn duration(mut self, d: Option<f64>) -> S {
            self.s.duration = d;
            self
        }
        fn bitrate(mut self, b: Option<f64>) -> S {
            self.s.bitrate = b;
            self
        }
        fn size(mut self, b: Option<f64>) -> S {
            self.s.size = b;
            self
        }
        fn mtime(mut self, b: Option<f64>) -> S {
            self.s.mtime = b;
            self
        }
        fn lossless(mut self, l: bool) -> S {
            self.s.lossless = l;
            self
        }
    }

    fn g(v: Vec<S>) -> Vec<Group> {
        groups(&v.into_iter().map(|s| s.s).collect::<Vec<_>>())
    }

    fn ids(gs: &[Group]) -> Vec<Vec<&str>> {
        gs.iter().map(|g| g.items.iter().map(String::as_str).collect()).collect()
    }

    // ------------------------------------------------------------ normalize

    #[test]
    fn normalize_drops_upload_noise() {
        for t in ["Song (Official Video)", "Song [4K] (Lyrics)", "Song (Audio)", "Song (Remastered 2009)",
                  "Song - Remastered 2009", "Song (Video Oficial)"] {
            assert_eq!(normalize(t), "song", "{t}");
        }
    }

    #[test]
    fn normalize_keeps_version_words() {
        assert_eq!(normalize("Song (Remix)"), "song remix");
        assert_eq!(normalize("Song (Live)"), "song live");
        assert_eq!(normalize("Song (Official Live Video)"), "song live");
        assert_eq!(normalize("Song (Acoustic Version)"), "song acoustic");
        assert_eq!(normalize("Song [Slowed + Reverb]"), "song slowed reverb");
        assert_eq!(normalize("Song - Sped Up"), "song sped up");
        for w in ["Instrumental", "Cover", "Radio Edit", "Extended Mix", "Demo", "Karaoke", "Nightcore"] {
            assert_ne!(normalize(&format!("Song ({w})")), "song", "{w}");
        }
    }

    #[test]
    fn normalize_accents_case_punctuation_feat() {
        assert_eq!(normalize("Canción  de   AMOR!!"), "cancion de amor");
        assert_eq!(normalize("Song feat. Somebody"), "song");
        assert_eq!(normalize("Song (ft. Somebody)"), "song");
        assert_eq!(normalize("Song (feat. Somebody) [Remix]"), "song remix");
        assert_eq!(normalize("Song (Part 2)"), "song part 2"); // unknown brackets are kept
        assert_eq!(normalize("Song feat. X - Live"), "song live"); // the feat. part stops at the dash
    }

    // ------------------------------------------------------------ quality

    #[test]
    fn quality_tier_beats_bitrate() {
        let r = |s: S| quality_rank(&s.s);
        let flac = r(song("f").codec("flac").bitrate(Some(900.0)));
        let opus = r(song("o").codec("opus").bitrate(Some(130.0)));
        let aac = r(song("a").codec("aac").bitrate(Some(256.0)));
        let vorbis = r(song("v").codec("vorbis").bitrate(Some(192.0)));
        let mp3 = r(song("m").codec("mp3").bitrate(Some(320.0)));
        let other = r(song("x").codec("wma").bitrate(Some(999.0)));
        let gt = |a: (u8, f64, f64, f64), b: (u8, f64, f64, f64)| a.partial_cmp(&b) == Some(std::cmp::Ordering::Greater);
        assert!(gt(flac, opus) && gt(opus, aac) && gt(aac, mp3) && gt(mp3, other));
        assert!(gt(vorbis, mp3) && gt(opus, vorbis));
        assert!(gt(r(song("l").codec("weird").lossless(true)), opus));
    }

    #[test]
    fn quality_same_codec_bitrate_then_size_then_date() {
        let r = |s: S| quality_rank(&s.s);
        assert!(r(song("a").bitrate(Some(160.0))) > r(song("b").bitrate(Some(130.0))));
        assert!(r(song("a").size(Some(5.0))) > r(song("b").size(Some(4.0))));
        assert!(r(song("a").mtime(Some(2000.0))) > r(song("b").mtime(Some(1000.0))));
        assert_eq!(r(song("a").bitrate(None).size(None).mtime(None)), (3, 0.0, 0.0, 0.0));
    }

    // ------------------------------------------------------------ groups

    #[test]
    fn exact_dupes_in_different_formats() {
        let gs = g(vec![
            song("mp3").codec("mp3").bitrate(Some(320.0)),
            song("opus").codec("opus").bitrate(Some(160.0)),
            song("m4a").codec("aac").bitrate(Some(128.0)),
            song("other").title("Other"),
        ]);
        assert_eq!(gs.len(), 1);
        assert_eq!(gs[0].items, ["opus", "m4a", "mp3"]);
        assert_eq!(gs[0].best, "opus");
        assert!(gs[0].sure);
        assert_eq!(gs[0].why, "Mismo título, artista y duración");
        assert_eq!(gs[0].key, "artist|song");
    }

    #[test]
    fn lossless_is_best() {
        assert_eq!(g(vec![song("o"), song("f").codec("flac").bitrate(Some(1000.0))])[0].best, "f");
    }

    #[test]
    fn remix_and_live_are_not_dupes() {
        let gs = g(vec![song("a"), song("b").title("Song (Remix)"), song("c").title("Song (Live)"),
                        song("d").title("Song (Official Video)")]);
        assert_eq!(ids(&gs), [["a", "d"]]);
    }

    #[test]
    fn feat_differences_grouped() {
        let gs = g(vec![
            song("a").title("Song (feat. B)").artist("Artist, B"),
            song("b").title("Song").artist("Artist & B"),
            song("c").title("Song ft. B").artist("Artist feat. B"),
            song("d").title("Song").artist("Artist - Topic"),
        ]);
        assert_eq!(ids(&gs), [["a", "b", "c", "d"]]);
    }

    #[test]
    fn accents_and_case_grouped() {
        let gs = g(vec![song("a").title("Canción").artist("Beyoncé"), song("b").title("CANCION").artist("beyonce")]);
        assert_eq!(ids(&gs), [["a", "b"]]);
    }

    #[test]
    fn duration_tolerance() {
        assert_eq!(ids(&g(vec![song("a").duration(Some(200.0)), song("b").duration(Some(201.5))])), [["a", "b"]]);
        assert!(g(vec![song("a").duration(Some(200.0)), song("b").duration(Some(204.0))]).is_empty());
    }

    #[test]
    fn chain_is_split() {
        // A~B and B~C but A and C are 5 s apart: never one group
        let gs = g(vec![song("a").duration(Some(200.0)), song("b").duration(Some(202.0)),
                        song("c").duration(Some(205.0)), song("d").duration(Some(206.0))]);
        assert_eq!(ids(&gs), [["a", "b"], ["c", "d"]]);
        assert_eq!((gs[0].key.as_str(), gs[1].key.as_str()), ("artist|song", "artist|song|1"));
    }

    #[test]
    fn missing_durations_need_exact_tags_and_are_not_sure() {
        let gs = g(vec![song("a").duration(Some(200.0)), song("b").duration(None).codec("mp3")]);
        assert_eq!(ids(&gs), [["a", "b"]]);
        assert!(!gs[0].sure && gs[0].why.contains("sin duración"));
        // only the normalized title matches: not enough without a duration
        assert!(g(vec![song("a"), song("b").title("Song (Official Video)").duration(None)]).is_empty());
        let gs = g(vec![song("a").duration(None), song("b").duration(None).codec("mp3")]);
        assert_eq!(ids(&gs), [["a", "b"]]);
        assert!(!gs[0].sure);
    }

    #[test]
    fn empty_tags_fall_back_to_file_name() {
        let gs = g(vec![
            song("a").title("").artist("").name("Artist - Song [dQw4w9WgXcQ].opus"),
            song("b").title("Song").artist("Artist").codec("mp3"),
            song("c").title("").artist("").name("Artist - Song (Official Video).m4a").codec("aac").name("Artist - Song (Official Video).m4a"),
            song("d").title("").artist("").name("Untitled.mp3").codec("mp3").name("Untitled.mp3"),
        ]);
        assert_eq!(ids(&gs), [["a", "c", "b"]]);
    }

    #[test]
    fn different_artists_not_grouped_and_sorted_by_artist_then_title() {
        let gs = g(vec![
            song("z1").artist("Zeta").title("Alpha"), song("z2").artist("Zeta").title("Alpha"),
            song("a1").artist("Abba").title("Waterloo"), song("a2").artist("Abba").title("Waterloo"),
            song("a3").artist("Abba").title("Mamma Mia"), song("a4").artist("Abba").title("Mamma Mia"),
            song("x").artist("Other").title("Alpha"),
        ]);
        assert_eq!(ids(&gs), [["a3", "a4"], ["a1", "a2"], ["z1", "z2"]]);
    }

    #[test]
    fn singletons_and_bad_items_ignored() {
        assert!(groups(&[]).is_empty());
        assert!(g(vec![song("a")]).is_empty());
        let one = song("a").title("").name("").s;
        assert!(groups_json(&[json!({"id": null}), json!("junk"), one.to_json()]).is_empty());
    }

    #[test]
    fn deterministic_regardless_of_input_order() {
        let items: Vec<Song> = (0..80)
            .map(|i| {
                song(&format!("s{i}"))
                    .title(&format!("T{}", i % 7))
                    .artist(&format!("A{}", i % 3))
                    .duration(Some(200.0 + (i % 5) as f64 * 0.7))
                    .codec(["opus", "mp3", "aac", "flac"][i % 4])
                    .bitrate(Some(100.0 + i as f64))
                    .s
            })
            .collect();
        let first = groups(&items);
        assert!(!first.is_empty());
        for seed in 0..5 {
            let mut shuffled = items.clone();
            super::super::rand::Rng::new(&seed.to_string()).shuffle(&mut shuffled);
            assert_eq!(groups(&shuffled), first);
        }
    }

    #[test]
    fn performance_10000_songs() {
        let mut rng = super::super::rand::Rng::new("1");
        let items: Vec<Song> = (0..10_000)
            .map(|i| {
                let k = if i % 3 != 0 { i / 2 } else { i };
                song(&format!("id{i}"))
                    .title(&format!("Song number {k} (Official Video)"))
                    .artist(&format!("Artist {}, Guest", k % 900))
                    .duration(Some(120.0 + (k % 200) as f64 + rng.random()))
                    .codec(["opus", "mp3", "aac"][rng.below(3)])
                    .s
            })
            .collect();
        let t = std::time::Instant::now();
        let gs = groups(&items);
        // Python's budget is 1 s; a debug build gets more room (release is far under it)
        let budget = if cfg!(debug_assertions) { 10.0 } else { 1.0 };
        assert!(t.elapsed().as_secs_f64() < budget, "{:?}", t.elapsed());
        assert!(!gs.is_empty() && gs.iter().all(|g| g.items.len() >= 2));
    }
}
