//! Mixes and «Radio desde este tema» (`bakin/music.py`, PLAN 0.14.4, PLAN-1.0 U1b).
//!
//! Made from the user's own library and play history, the same all day (seeded with the
//! date), so a mix doesn't change each time it's opened. They learn: a song skipped often
//! weighs less, what's played at this time of day weighs more, and with few plays the daily
//! mix leans on what was added lately and the favourites. The seeded generator is Rust's
//! own ([`super::rand`]): the day Bakin switches to it, that day's mixes change once.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use super::loudness;
use super::rand::Rng;
use super::text::casefold;
use super::Song;

/// Under this many plays in all, the daily mix goes by what's new and loved, not by plays.
pub const FEW_PLAYS: i64 = 50;
/// Songs measured before the «Tranquilo» / «Intenso» mixes show up.
pub const ENERGY_MIN: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub ids: Vec<String>,
}

impl Mix {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "name": self.name, "desc": self.desc, "ids": self.ids})
    }
}

/// `_weighted(items, k, rng, weight)`: k picks without repeats, each with odds by its weight.
fn weighted<'a>(items: &[&'a Song], k: usize, rng: &mut Rng, weight: &dyn Fn(&Song) -> f64) -> Vec<&'a Song> {
    let mut pool: Vec<(&Song, f64)> = items.iter().map(|s| (*s, weight(s))).collect();
    let mut out = Vec::with_capacity(k);
    while !pool.is_empty() && out.len() < k {
        let total: f64 = pool.iter().map(|(_, w)| w).sum();
        let mut x = rng.uniform(0.0, total);
        let mut picked = None;
        for (n, (_, w)) in pool.iter().enumerate() {
            x -= w;
            if x <= 0.0 {
                picked = Some(n);
                break;
            }
        }
        let n = picked.unwrap_or(pool.len() - 1);
        out.push(pool.remove(n).0);
    }
    out
}

/// `_bucket(at)`: morning (5–12 h), afternoon (12–19 h) or night, in local time.
fn bucket(at: f64) -> &'static str {
    let h = super::local_hour(at);
    if (5..12).contains(&h) {
        "morning"
    } else if (12..19).contains(&h) {
        "afternoon"
    } else {
        "night"
    }
}

/// `main_artist(artist)`: «A, B» / «A & B» / «A feat. B» → «a» (for grouping).
pub fn main_artist(artist: &str) -> String {
    let mut a = casefold(artist);
    for sep in [",", " & ", " feat", " ft.", " x ", ";"] {
        if let Some(i) = a.find(sep) {
            a.truncate(i);
        }
    }
    super::text::strip(&a).to_string()
}

/// `_spread(chosen)`: the same artist twice in a row only when nothing else is left.
fn spread<'a>(chosen: Vec<&'a Song>) -> Vec<&'a Song> {
    let mut rest: Vec<(&Song, String)> = chosen.into_iter().map(|s| (s, main_artist(&s.artist))).collect();
    let mut out: Vec<(&Song, String)> = Vec::with_capacity(rest.len());
    while !rest.is_empty() {
        let k = match out.last() {
            None => 0,
            Some((_, last)) => rest.iter().position(|(_, a)| last.is_empty() || a != last).unwrap_or(0),
        };
        out.push(rest.remove(k));
    }
    out.into_iter().map(|(s, _)| s).collect()
}

/// `mixes(items, now, log, skipped, measured)`: the mixes worth showing (5+ songs).
/// `log` is the play log (Python reads the last 90 days), `skipped` the skip counts,
/// `measured` the loudness scan.
pub fn mixes(items: &[Song], now: f64, log: &[(String, f64)], skipped: &HashMap<String, i64>, measured: &Map<String, Value>) -> Vec<Mix> {
    let day = super::local_day(now);
    let mut out = vec![];
    let mut add = |id: String, name: String, desc: String, chosen: Vec<&Song>| {
        if chosen.len() >= 5 {
            out.push(Mix { id, name, desc, ids: chosen.iter().map(|s| s.id.clone()).collect() });
        }
    };
    let skip_n = |s: &Song| skipped.get(&s.id).copied().unwrap_or(0);

    let now_bucket = bucket(now);
    let mut at_this_hour: HashMap<&str, i64> = HashMap::new();
    for (id, at) in log {
        if bucket(*at) == now_bucket {
            *at_this_hour.entry(id.as_str()).or_insert(0) += 1;
        }
    }
    let hour = |s: &Song| *at_this_hour.get(s.id.as_str()).unwrap_or(&0) as f64;
    let all: Vec<&Song> = items.iter().collect();

    let mut rng = Rng::new(&format!("{day}daily"));
    if items.iter().map(|i| i.plays).sum::<i64>() < FEW_PLAYS {
        let mut by_date = all.clone();
        by_date.sort_by(|a, b| b.date.partial_cmp(&a.date).unwrap_or(std::cmp::Ordering::Equal));
        let newest: HashSet<&str> = by_date.iter().take(100).map(|s| s.id.as_str()).collect();
        let weight = |i: &Song| {
            (1.0 + 3.0 * i.fav as i64 as f64 + 2.0 * newest.contains(i.id.as_str()) as i64 as f64 + 2.0 * hour(i))
                / (1.0 + skip_n(i) as f64)
        };
        let chosen = weighted(&all, all.len().min(50), &mut rng, &weight);
        add("daily".into(), "Mix del día".into(),
            "Lo nuevo y tus favoritas, mezclados. Aprende de lo que escuchas y saltas.".into(), spread(chosen));
    } else {
        let loved: Vec<&Song> = all.iter().copied().filter(|i| i.plays > 0 || i.fav).collect();
        let loved_ids: HashSet<&str> = loved.iter().map(|s| s.id.as_str()).collect();
        let rest: Vec<&Song> = all.iter().copied().filter(|i| !loved_ids.contains(i.id.as_str()) && skip_n(i) < 3).collect();
        let weight = |i: &Song| (1.0 + i.plays as f64 + 4.0 * i.fav as i64 as f64 + 3.0 * hour(i)) / (1.0 + skip_n(i) as f64);
        let mut chosen = weighted(&loved, loved.len().min(35), &mut rng, &weight);
        let k = rest.len().min(50 - chosen.len());
        chosen.extend(rng.sample(&rest, k));
        rng.shuffle(&mut chosen);
        add("daily".into(), "Mix del día".into(),
            "Lo que más escuchas a esta hora, con temas que hace rato no suenan. Cambia cada día.".into(), spread(chosen));
    }

    let month = 30.0 * 86400.0;
    let forgotten: Vec<&Song> = all
        .iter()
        .copied()
        .filter(|i| (i.plays >= 2 || i.fav) && (i.last_played == 0.0 || now - i.last_played > month))
        .collect();
    let mut rng = Rng::new(&format!("{day}forgotten"));
    add("forgotten".into(), "Favoritas olvidadas".into(), "Temas que te gustaban y no escuchas hace más de un mes.".into(),
        rng.sample(&forgotten, forgotten.len().min(50)));

    let fresh: Vec<&Song> = all.iter().copied().filter(|i| i.plays <= 1 && skip_n(i) < 2).collect();
    let mut rng = Rng::new(&format!("{day}rediscover"));
    add("rediscover".into(), "Para redescubrir".into(), "Temas de tu biblioteca que casi no escuchaste.".into(),
        rng.sample(&fresh, fresh.len().min(50)));

    // the most played artists, in the order first seen (a dict in Python)
    let mut by_artist: Vec<(&str, i64)> = vec![];
    let mut index: HashMap<&str, usize> = HashMap::new();
    for i in &all {
        if !i.artist.is_empty() && i.plays != 0 {
            match index.get(i.artist.as_str()) {
                Some(&n) => by_artist[n].1 += i.plays,
                None => {
                    index.insert(i.artist.as_str(), by_artist.len());
                    by_artist.push((i.artist.as_str(), i.plays));
                }
            }
        }
    }
    let mut top: Vec<(&str, i64)> = by_artist.into_iter().filter(|(_, n)| *n >= 3).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1));
    let top: Vec<&str> = top.into_iter().take(3).map(|(a, _)| a).collect();
    for artist in &top {
        let mut rng = Rng::new(&format!("{day}radio{artist}"));
        let own: Vec<&Song> = all.iter().copied().filter(|i| i.artist == *artist).collect();
        let near: Vec<&Song> = all
            .iter()
            .copied()
            .filter(|i| i.artist != *artist && (top.contains(&i.artist.as_str()) || i.plays >= 2))
            .collect();
        let mut chosen = rng.sample(&own, own.len().min(25));
        chosen.extend(rng.sample(&near, near.len().min(25)));
        rng.shuffle(&mut chosen);
        add(format!("radio:{artist}"), format!("Radio de {artist}"),
            format!("{artist} y lo que más escuchas junto a sus temas."), chosen);
    }

    // by how it sounds (PLAN 0.20.3): the loudness scan's numbers, a calm ↔ intense axis
    let mut scored: Vec<(f64, &Song)> = all
        .iter()
        .copied()
        .filter(|i| skip_n(i) < 3)
        .filter_map(|i| loudness::energy(measured.get(&i.id)).map(|e| (e, i)))
        .collect();
    if scored.len() >= ENERGY_MIN {
        scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let third = (scored.len() / 3).max(5);
        let parts = [
            ("calm", "Tranquilo", "Lo más suave de tu biblioteca, por cómo suena.", &scored[..third]),
            ("intense", "Intenso", "Lo más enérgico de tu biblioteca, por cómo suena.", &scored[scored.len() - third..]),
        ];
        for (mid, name, desc, part) in parts {
            let mut rng = Rng::new(&format!("{day}{mid}"));
            let pool: Vec<&Song> = part.iter().map(|(_, i)| *i).collect();
            add(mid.into(), name.into(), desc.into(), spread(rng.sample(&pool, pool.len().min(50))));
        }
    }
    out
}

/// `radio(items, seed_id, now, log)`: the song, more of its artist, the artists played close
/// to it (within an hour of one of its artist's songs), then favourites. Up to 50 songs.
/// `log` is the play log (Python reads the last 365 days).
pub fn radio<'a>(items: &'a [Song], seed_id: &str, now: f64, log: &[(String, f64)]) -> Vec<&'a Song> {
    let by_id: HashMap<&str, &Song> = items.iter().map(|i| (i.id.as_str(), i)).collect();
    let Some(seed) = by_id.get(seed_id).copied() else { return vec![] };
    let artist_of = |id: &str| by_id.get(id).map(|s| main_artist(&s.artist)).unwrap_or_default();
    let artist = main_artist(&seed.artist);
    let mut near: HashMap<String, i64> = HashMap::new();
    if !artist.is_empty() {
        let mut times: Vec<f64> = log.iter().filter(|(id, _)| artist_of(id) == artist).map(|(_, at)| *at).collect();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let close_to_one = |at: f64| {
            let i = times.partition_point(|t| *t < at);
            [i.checked_sub(1), Some(i)].into_iter().flatten().filter_map(|j| times.get(j)).any(|t| (at - t).abs() < 3600.0)
        };
        for (id, at) in log {
            let other = artist_of(id);
            if !other.is_empty() && other != artist && close_to_one(*at) {
                *near.entry(other).or_insert(0) += 1;
            }
        }
    }
    let mut rng = Rng::new(&format!("{seed_id}{}", super::local_day(now)));
    let artists: Vec<String> = items.iter().map(|i| main_artist(&i.artist)).collect();
    let own: Vec<&Song> =
        items.iter().zip(&artists).filter(|(i, a)| i.id != seed_id && !artist.is_empty() && **a == artist).map(|(i, _)| i).collect();
    let close: Vec<&Song> = items.iter().zip(&artists).filter(|(_, a)| near.contains_key(a.as_str())).map(|(i, _)| i).collect();
    let loved: Vec<&Song> = items.iter().filter(|i| i.fav || i.plays >= 2).collect();
    let everything: Vec<&Song> = items.iter().collect();
    let mut chosen: Vec<&Song> = vec![seed];
    let mut seen: HashSet<&str> = HashSet::from([seed_id]);
    for (n, (pool, k)) in [(&own, 15usize), (&close, 25), (&loved, 50), (&everything, 50)].into_iter().enumerate() {
        let pick: Vec<&Song> = pool.iter().copied().filter(|i| !seen.contains(i.id.as_str())).collect();
        let is_close = n == 1;
        let weight = |i: &Song| if is_close { 1.0 + *near.get(&main_artist(&i.artist)).unwrap_or(&0) as f64 } else { 1.0 };
        let k = pick.len().min(k).min(50usize.saturating_sub(chosen.len()));
        for i in weighted(&pick, k, &mut rng, &weight) {
            chosen.push(i);
            seen.insert(i.id.as_str());
        }
        if chosen.len() >= 50 {
            break;
        }
    }
    let rest = chosen.split_off(1);
    chosen.extend(spread(rest));
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::playlists::tests::{song, DAY, NOW};

    fn none() -> (HashMap<String, i64>, Map<String, Value>) {
        (HashMap::new(), Map::new())
    }

    // test_music_views.py::test_mixes_are_stable_within_a_day_and_need_five_songs
    #[test]
    fn mixes_are_stable_within_a_day_and_need_five_songs() {
        let items: Vec<Song> = (1..41)
            .map(|i| Song {
                plays: (i % 4) as i64,
                last_played: if i % 4 != 0 { NOW - 60.0 * DAY } else { 0.0 },
                artist: if i < 10 { "A" } else { "B" }.into(),
                ..song(i)
            })
            .collect();
        let (sk, me) = none();
        let first = mixes(&items, NOW, &[], &sk, &me);
        assert_eq!(mixes(&items, NOW, &[], &sk, &me), first); // same day, same mixes
        let by_id: HashMap<&str, &Mix> = first.iter().map(|m| (m.id.as_str(), m)).collect();
        for id in ["daily", "forgotten", "rediscover"] {
            assert!(by_id.contains_key(id), "{id}");
        }
        let daily = &by_id["daily"].ids;
        assert_eq!(daily.len(), 40);
        assert_eq!(daily.iter().collect::<HashSet<_>>().len(), 40); // no repeats
        let played_a: HashSet<&str> = items.iter().filter(|i| i.artist == "A").map(|i| i.id.as_str()).collect();
        assert!(by_id["radio:A"].ids.iter().any(|i| played_a.contains(i.as_str())));
        assert!(mixes(&items[..4], NOW, &[], &sk, &me).is_empty()); // too few songs for any mix
        let tomorrow = mixes(&items, NOW + DAY, &[], &sk, &me);
        assert_ne!(&tomorrow.iter().find(|m| m.id == "daily").unwrap().ids, daily);
    }

    /// `test_mixes.songs(n)`.
    fn songs(n: usize) -> Vec<Song> {
        (0..n)
            .map(|i| Song {
                id: format!("s{i}"),
                name: format!("Artista {} - Tema {i}.opus", i % 5),
                artist: format!("Artista {}", i % 5),
                title: format!("Tema {i}"),
                date: i as f64,
                ..Song::default()
            })
            .collect()
    }

    fn daily(items: &[Song], now: f64, log: &[(String, f64)], skipped: &HashMap<String, i64>) -> Vec<String> {
        mixes(items, now, log, skipped, &Map::new()).into_iter().find(|m| m.id == "daily").unwrap().ids
    }

    fn num(id: &str) -> usize {
        id[1..].parse().unwrap()
    }

    // test_mixes.py::test_with_few_plays_the_daily_mix_leans_on_new_and_favourite_songs
    #[test]
    fn with_few_plays_the_daily_mix_leans_on_new_and_favourite_songs() {
        let mut items = songs(400);
        for i in items.iter_mut().take(20) {
            i.fav = true;
        }
        let hit = |ids: &[String]| ids.iter().filter(|x| num(x) >= 300 || num(x) < 20).count();
        // 120 of 400 songs are new or favourite (30 %): far more than that in the mix
        let picked = daily(&items, 1_800_000_000.0, &[], &HashMap::new());
        assert!(hit(&picked) > 25, "{}", hit(&picked));
        // and so on any day (Python's test looks at one day of its own generator)
        let days: Vec<usize> = (0..30).map(|d| hit(&daily(&items, 1_800_000_000.0 + d as f64 * DAY, &[], &HashMap::new()))).collect();
        assert!(days.iter().sum::<usize>() as f64 / 30.0 > 25.0, "{days:?}");
    }

    // test_mixes.py::test_skipped_songs_weigh_less
    #[test]
    fn skipped_songs_weigh_less() {
        let items = songs(200);
        let skipped: HashMap<String, i64> = (0..100).map(|i| (format!("s{i}"), 5)).collect();
        let picked = daily(&items, 1_800_000_000.0, &[], &skipped);
        assert!(picked.iter().filter(|x| num(x) < 100).count() < 15);
    }

    // test_mixes.py::test_the_mix_spreads_artists
    #[test]
    fn the_mix_spreads_artists() {
        let items = songs(300);
        let by_id: HashMap<&str, &Song> = items.iter().map(|i| (i.id.as_str(), i)).collect();
        let same = |d: usize| {
            let ids = daily(&items, 1_800_000_000.0 + d as f64 * DAY, &[], &HashMap::new());
            ids.windows(2).filter(|w| by_id[w[0].as_str()].artist == by_id[w[1].as_str()].artist).count()
        };
        assert_eq!(same(0), 0);
        // on other days too: `_spread` only repeats an artist when nothing else is left at the
        // end of the mix (Python's rule), so at most a pair or two there
        let days: Vec<usize> = (0..30).map(same).collect();
        assert!(days.iter().all(|&n| n <= 3) && days.iter().filter(|&&n| n == 0).count() >= 20, "{days:?}");
    }

    // test_mixes.py::test_what_plays_at_this_hour_weighs_more
    #[test]
    fn what_plays_at_this_hour_weighs_more() {
        use chrono::TimeZone;
        let now = chrono::Local.with_ymd_and_hms(2026, 11, 7, 22, 0, 0).single().unwrap().timestamp() as f64; // night
        let mut items = songs(300);
        for i in items.iter_mut() {
            i.plays = 1; // 300 plays: the regular mix
        }
        let night: Vec<(String, f64)> =
            (0..30).flat_map(|i| (1..4).map(move |d| (format!("s{i}"), now - 86400.0 * d as f64))).collect();
        let picked = daily(&items, now, &night, &HashMap::new());
        assert!(picked.iter().filter(|x| num(x) < 30).count() > 7); // ~3.5 by chance, ~13 expected
    }

    // test_mixes.py::test_radio_starts_with_the_song_then_its_artist_and_who_plays_near_it
    #[test]
    fn radio_starts_with_the_song_then_its_artist_and_who_plays_near_it() {
        let items = songs(200);
        let seed = &items[7]; // Artista 2
        let log = vec![("s7".to_string(), 1000.0), ("s3".to_string(), 1500.0), ("s8".to_string(), 1800.0)];
        let out = radio(&items, "s7", 2000.0, &log); // Artista 3 played close to Artista 2
        assert_eq!(out[0].id, "s7");
        assert_eq!(out.len(), 50);
        assert_eq!(out.iter().map(|i| &i.id).collect::<HashSet<_>>().len(), 50);
        let count = |a: &str| out.iter().filter(|i| i.artist == a).count();
        assert!(count(&seed.artist) >= 10);
        assert!(count("Artista 3") >= 10);
        assert!(radio(&items, "nope", 2000.0, &[]).is_empty());
    }

    #[test]
    fn calm_and_intense_need_twenty_measured_songs() {
        let items = songs(60);
        let mut measured = Map::new();
        for (n, i) in items.iter().enumerate().take(30) {
            measured.insert(i.id.clone(), json!({"lufs": -30.0 + n as f64 * 0.8}));
        }
        let got = mixes(&items, NOW, &[], &HashMap::new(), &measured);
        let calm = got.iter().find(|m| m.id == "calm").unwrap();
        assert_eq!(calm.ids.len(), 10);
        assert!(calm.ids.iter().all(|i| num(i) < 10));
        assert!(got.iter().find(|m| m.id == "intense").unwrap().ids.iter().all(|i| (20..30).contains(&num(i))));
        measured.retain(|k, _| num(k) < 19);
        assert!(!mixes(&items, NOW, &[], &HashMap::new(), &measured).iter().any(|m| m.id == "calm"));
    }

    #[test]
    fn main_artist_groups_like_python() {
        assert_eq!(main_artist("Calvin Harris, Rihanna"), "calvin harris");
        assert_eq!(main_artist("A & B"), "a");
        assert_eq!(main_artist("Drake feat. Rihanna"), "drake");
        assert_eq!(main_artist(" Daft Punk x Pharrell"), "daft punk");
        assert_eq!(main_artist(""), "");
    }
}
