//! The player's state for a window in the same process, without JSON (PLAN-1.0 M3, OPT D6).
//!
//! The player thread writes it; any thread reads it at once, never waiting on the player:
//! atomics for what changes while a song plays (the time), a lock held for a pointer copy for
//! the song. `version` moves on every change but the time, and each [`Live::watch`] callback
//! runs then (on the player's thread: it should only wake someone up). The time needs no
//! event: a window that shows it reads [`Live::time`] when it draws (the mini, once a second).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::player::Track;

type Watcher = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Live {
    version: AtomicU64,
    playing: AtomicBool,
    waiting_output: AtomicBool,
    /// milliseconds into the song
    time_ms: AtomicU64,
    /// milliseconds; 0: unknown
    duration_ms: AtomicU64,
    /// f32 bits; 0..=1
    volume: AtomicU32,
    muted: AtomicBool,
    pos: AtomicUsize,
    count: AtomicUsize,
    track: Mutex<Option<Arc<Track>>>,
    watchers: Mutex<Vec<Watcher>>,
}

/// What [`Live::snapshot`] read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub version: u64,
    pub track: Option<Arc<Track>>,
    pub playing: bool,
    pub waiting_output: bool,
    pub time: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub muted: bool,
    pub pos: usize,
    pub count: usize,
}

/// Everything but the time, as the player knows it after a change.
pub(crate) struct Update<'a> {
    pub track: Option<&'a Track>,
    pub playing: bool,
    pub waiting_output: bool,
    pub time: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub muted: bool,
    pub pos: usize,
    pub count: usize,
}

fn ms(secs: f64) -> u64 {
    if secs.is_finite() && secs > 0.0 { (secs * 1000.0).round() as u64 } else { 0 }
}

impl Live {
    pub fn new() -> Arc<Live> {
        let live = Live::default();
        live.volume.store(0.8f32.to_bits(), Ordering::Relaxed);
        Arc::new(live)
    }

    /// Bumped on every change but the time.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// Seconds into the song playing (or where it will resume).
    pub fn time(&self) -> f64 {
        self.time_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    pub fn snapshot(&self) -> Snapshot {
        let version = self.version();
        let duration = self.duration_ms.load(Ordering::Relaxed);
        Snapshot {
            version,
            track: self.track.lock().map(|t| t.clone()).unwrap_or_default(),
            playing: self.playing(),
            waiting_output: self.waiting_output.load(Ordering::Relaxed),
            time: self.time(),
            duration: (duration > 0).then(|| duration as f64 / 1000.0),
            volume: self.volume(),
            muted: self.muted.load(Ordering::Relaxed),
            pos: self.pos.load(Ordering::Relaxed),
            count: self.count.load(Ordering::Relaxed),
        }
    }

    /// `f` runs (on the player's thread) after every change but the time.
    pub fn watch(&self, f: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut w) = self.watchers.lock() {
            w.push(Box::new(f));
        }
    }

    /// The player moved on: only the time, no version, nobody woken.
    pub(crate) fn set_time(&self, secs: f64) {
        self.time_ms.store(ms(secs), Ordering::Relaxed);
    }

    pub(crate) fn publish(&self, u: Update<'_>) {
        {
            let mut cur = self.track.lock().unwrap_or_else(|e| e.into_inner());
            let same = match (cur.as_deref(), u.track) {
                (Some(a), Some(b)) => a == b,
                (None, None) => true,
                _ => false,
            };
            if !same {
                *cur = u.track.map(|t| Arc::new(t.clone()));
            }
        }
        self.playing.store(u.playing, Ordering::Relaxed);
        self.waiting_output.store(u.waiting_output, Ordering::Relaxed);
        self.set_time(u.time);
        self.duration_ms.store(u.duration.map(ms).unwrap_or(0), Ordering::Relaxed);
        self.volume.store(u.volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.muted.store(u.muted, Ordering::Relaxed);
        self.pos.store(u.pos, Ordering::Relaxed);
        self.count.store(u.count, Ordering::Relaxed);
        self.version.fetch_add(1, Ordering::AcqRel);
        if let Ok(w) = self.watchers.lock() {
            for f in w.iter() {
                f();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Track {
        Track { id: id.into(), path: format!("C:/m/{id}.opus"), title: id.to_uppercase(), ..Track::default() }
    }

    #[test]
    fn a_change_is_read_without_the_player_and_wakes_the_watchers() {
        let live = Live::new();
        assert_eq!(live.snapshot().volume, 0.8);
        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        live.watch(move || {
            w.fetch_add(1, Ordering::Relaxed);
        });
        let t = song("a");
        live.publish(Update { track: Some(&t), playing: true, waiting_output: false, time: 1.25, duration: Some(200.0), volume: 0.5, muted: false, pos: 0, count: 3 });
        let s = live.snapshot();
        assert_eq!(s.track.as_deref().map(|t| t.title.as_str()), Some("A"));
        assert!(s.playing && s.version == 1 && s.count == 3);
        assert_eq!((s.time, s.duration, s.volume), (1.25, Some(200.0), 0.5));
        assert_eq!(woken.load(Ordering::Relaxed), 1);
        // the time alone wakes nobody and keeps the version
        live.set_time(2.5);
        assert_eq!((live.time(), live.version(), woken.load(Ordering::Relaxed)), (2.5, 1, 1));
    }

    #[test]
    fn the_same_song_keeps_its_pointer() {
        let live = Live::new();
        let t = song("a");
        fn up(t: Option<&Track>) -> Update<'_> {
            Update { track: t, playing: false, waiting_output: false, time: 0.0, duration: None, volume: 0.8, muted: false, pos: 0, count: 1 }
        }
        live.publish(up(Some(&t)));
        let first = live.snapshot().track.unwrap();
        live.publish(up(Some(&t)));
        assert!(Arc::ptr_eq(&first, &live.snapshot().track.unwrap()));
        live.publish(up(None));
        assert!(live.snapshot().track.is_none() && live.snapshot().duration.is_none());
    }
}
