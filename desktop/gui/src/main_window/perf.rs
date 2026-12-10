//! What the main window tells the Development Performance Telemetry (`bakin_core::perf`, off by
//! default; Configuración › General › Desarrollo): which screen is open and how long it took to
//! paint and to fill, and how long a search takes from the last key to its results on screen.
//!
//! Screens are named from fixed lists below (never from a playlist's, folder's or artist's name:
//! those are `music.playlist`, `photos.folder`, `music.artist`…); a search is its length only.

use std::time::Instant;

use super::{music, Entry, MainWindow, Pending, View};
use crate::registry;

/// What the window is timing now.
#[derive(Default)]
pub struct Watch {
    /// The screen drawn last frame.
    screen: &'static str,
    /// A screen opened and its content not on screen yet (name, since).
    ready: Option<(&'static str, Instant)>,
    /// The last key in the search box.
    pub typed_at: Option<Instant>,
    /// A search applied (since the last key, its length), waiting for its results to paint.
    search: Option<(Instant, usize)>,
    rendered: bool,
}

const MUSIC: [(&str, &str); 11] = [
    ("queue", "music.queue"),
    ("songs", "music.songs"),
    ("favorites", "music.favorites"),
    ("artists", "music.artists"),
    ("albums", "music.albums"),
    ("top", "music.top"),
    ("recent", "music.recent"),
    ("added", "music.added"),
    ("never", "music.never"),
    ("stats", "music.stats"),
    ("deleted", "music.deleted"),
];
const PHOTOS: [(&str, &str); 3] = [("all", "photos.all"), ("favorites", "photos.favorites"), ("deleted", "photos.deleted")];
const SETTINGS: [(&str, &str); 9] = [
    ("general", "settings.general"),
    ("appearance", "settings.appearance"),
    ("wallpapers", "settings.wallpapers"),
    ("music", "settings.music"),
    ("keys", "settings.keys"),
    ("downloads", "settings.downloads"),
    ("accounts", "settings.accounts"),
    ("home", "settings.home"),
    ("usage", "settings.usage"),
];
const HUB: [(&str, &str); 4] = [("catalog", "hub.catalog"), ("spotify", "hub.spotify"), ("wallhaven", "hub.wallhaven"), ("link", "hub.link")];

fn pick(table: &[(&str, &'static str)], key: &str, other: &'static str) -> &'static str {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(other)
}

impl MainWindow {
    /// The screen on show, as a fixed name.
    pub(super) fn perf_screen(&self) -> &'static str {
        if self.welcome.is_some() {
            return "welcome";
        }
        if let Some(p) = &self.pending {
            return match p {
                Pending::Settings => pick(&SETTINGS, self.settings.as_ref().map(|s| s.section).unwrap_or("general"), "settings.other"),
                Pending::Hub { section, .. } => pick(&HUB, self.hub.as_ref().map(|h| h.section.as_ref()).unwrap_or(section.as_ref()), "hub.other"),
                Pending::News => "news",
                Pending::Update(_) => "update",
                Pending::Extension => "extension",
            };
        }
        if self.ph.viewer.is_some() && self.view == View::Photos {
            return "photos.viewer";
        }
        match self.view {
            View::Downloads => "downloads",
            View::Convert => "convert",
            View::Music => match &self.music.entry {
                Entry::View(v) => pick(&MUSIC, v, "music.other"),
                Entry::Mix(_) => "music.mix",
                Entry::Playlist(_) => "music.playlist",
                Entry::Collection(_) => "music.folder",
                Entry::Child { view, .. } => match view.as_ref() {
                    "artist" => "music.artist",
                    "album" => "music.album",
                    "radio" => "music.radio",
                    _ => "music.child",
                },
            },
            View::Photos => match &self.photos.entry {
                Entry::View(v) => pick(&PHOTOS, v, "photos.other"),
                Entry::Collection(_) => "photos.folder",
                _ => "photos.other",
            },
        }
    }

    /// Rows the screen shows (a count only).
    fn perf_rows(&self) -> usize {
        match self.view {
            View::Music => match self.music_kind() {
                music::Kind::Groups => self.mus.groups.len(),
                _ => self.mus.tracks.len(),
            },
            View::Photos => self.ph.items.len(),
            _ => 0,
        }
    }

    /// Whether what the screen waits for in the background has come (Configuración's queue
    /// settings and Consumo's numbers; the lists are read while drawing).
    fn perf_content_ready(&self) -> bool {
        match (&self.pending, self.settings.as_ref()) {
            (Some(Pending::Settings), Some(s)) => match s.section {
                "downloads" | "accounts" => s.media.is_some(),
                "usage" => !s.usage.is_empty() || self.host.usage().is_none(),
                _ => true,
            },
            _ => true,
        }
    }

    /// First thing in `render`: a new screen starts being timed (from the click or key that opened
    /// it, when there was one).
    pub(super) fn perf_before_render(&mut self) {
        if !bakin_core::perf::enabled() {
            return;
        }
        if !self.perf.rendered {
            self.perf.rendered = true;
            bakin_core::perf::startup("first_render", &[]);
        }
        let screen = self.perf_screen();
        if screen != self.perf.screen {
            let since = registry::opened_since();
            bakin_core::perf::until_paint("main", "screen", screen, since, &[]);
            self.perf.ready = Some((screen, since));
            self.perf.screen = screen;
        }
    }

    /// Last thing in `render` (its list read): the screen's content and a search's results are
    /// timed until this frame paints.
    pub(super) fn perf_after_render(&mut self) {
        if !bakin_core::perf::enabled() {
            return;
        }
        if let Some((screen, since)) = self.perf.ready {
            if self.perf_content_ready() {
                let rows = self.perf_rows() as f64;
                bakin_core::perf::until_paint("main", "ready", screen, since, &[("rows", rows)]);
                self.perf.ready = None;
            }
        }
        if let Some((typed, len)) = self.perf.search.take() {
            let name = if self.is_music() { "search.music" } else { "search.photos" };
            let rows = self.perf_rows() as f64;
            bakin_core::perf::until_paint("main", "search", name, typed, &[("len", len as f64), ("rows", rows), ("debounce_ms", super::SEARCH_DEBOUNCE_MS as f64)]);
        }
    }

    /// The search box's text became the space's search (after the debounce).
    pub(super) fn perf_search_applied(&mut self) {
        if !bakin_core::perf::enabled() {
            return;
        }
        let len = self.space().q.chars().count();
        let typed = self.perf.typed_at.take().unwrap_or_else(Instant::now);
        self.perf.search = Some((typed, len));
    }
}
