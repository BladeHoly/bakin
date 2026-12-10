//! The Música screen inside the main window (PLAN-1.0 α4 U5–U10, PAR §5, §7–§10): the state and
//! what the user does; [`super::music_view`] draws it, [`super::music_dialogs`] its dialogs.
//!
//! * The list (U5): every song of the place on screen, loaded whole and drawn virtually
//!   (`gpui::list`: only the rows near the view exist; covers through the 16 MB LRU at the size
//!   drawn, never an original). The header is its first item (it scrolls with the list, like the
//!   web's). It's read again when what it shows changes (the place, the search, the sort,
//!   «Baja calidad») and in place, keeping the scroll, after an action (C81).
//! * Grouped and special views (U6): Artistas/Álbumes (cards, «← Artistas»), Estadísticas, Cola
//!   (from the song playing, ✕/Supr, drag or Alt ↑/↓ to reorder, «Vaciar lo que sigue»), Radio.
//! * Actions and menus (U7): «▶ Reproducir», «Aleatorio ⌄» (4 kinds), «Baja calidad», ⋯; the
//!   row's menu with the selection bar's very names; the selection bar (Ctrl A / Supr / Esc).
//! * The player bar (U8) and the lyrics panel (U9) over [`Playback`].
//!
//! Nothing here waits on the player: its state is read at once; the queue is fetched off the UI
//! thread when Cola is on screen.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{px, Context, Focusable, ListAlignment, ListState, Pixels, Point, SharedString, Window};
use serde_json::{json, Value};

use super::music_data::{sort_key, MusicGroup, MusicQuery, MusicTrack, Stats};
use super::player::{Lyrics, PlayState, Sleep};
use super::{t, Entry, MainWindow, View};
use crate::bakin::player_bar::{PlayerAction, Repeat, ShuffleKind};
use crate::bakin::queue::QueueEdit;
use crate::bakin::{MusicRow, SortColumn, SortOrder};
use crate::components::Toasts;

/// `bakin.compact`, `bakin.skip`, `bakin.ly-asked`, `bakin.lowq` (ui-state.json keys).
pub const PREF_COMPACT: &str = "compact";
pub const PREF_SKIP: &str = "skip";
pub const PREF_LY_ASKED: &str = "ly-asked";

/// The row's menu, the ⋯ menus, the kinds of shuffle, «Repetir un tramo».
#[derive(Clone, Debug, PartialEq)]
pub enum MusicMenu {
    Row { at: Point<Pixels>, id: SharedString },
    More,
    ShuffleKinds,
    SelMore,
    /// ⤨'s right click.
    PlayerShuffle(Point<Pixels>),
    /// The progress bar's right click: at this second.
    Ab(Point<Pixels>, f32),
    /// «Espejo ✓»'s menu.
    Mirror,
}

/// A toast's action (`toast(…, {action})`).
#[derive(Clone, Debug, PartialEq)]
pub enum ToastAction {
    /// «Deshacer» a delete: restore these.
    Restore(Vec<String>),
    /// «Deshacer» a playlist's delete: put it back.
    RestorePlaylist(Value),
    /// «Deshacer» a title clean-up.
    UndoTags,
    /// «Buscar siempre» (the lyrics' one-time question).
    LyricsAlways,
    /// Imágenes' «Deshacer» a delete of many: the photos back from «Eliminadas» (`ids`) and the
    /// wallpapers back from the Recycle Bin (`paths`), at once.
    UndoPhotos { ids: Vec<String>, paths: Vec<String> },
    /// «Ver» on «Bajando…» / «Siguiendo…»: Descargas (dl_dialogs.rs).
    ShowDownloads,
    /// «Abrir carpeta» on a job's «Listo»: the newest folder (`open_dir`).
    OpenDownloadsFolder,
    /// «Ver» on «Listo: {n} fondos nuevos»: Imágenes.
    ShowPhotos,
}

/// Where the list is: what [`MusicState::loaded`] remembers to know when to read it again.
#[derive(Clone, Debug, PartialEq)]
pub struct ListKey {
    pub entry: Entry,
    pub q: SharedString,
    pub sort: Option<(SortColumn, SortOrder)>,
    pub low_quality: bool,
    pub queue_version: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Songs,
    Groups,
    Stats,
    Queue,
    Deleted,
}

pub struct MusicState {
    pub tracks: Rc<Vec<MusicTrack>>,
    pub list: ListState,
    pub groups: Rc<Vec<MusicGroup>>,
    pub group_list: ListState,
    pub group_cols: usize,
    pub stats: Option<Stats>,
    pub span: &'static str,
    /// The queue from the song playing on (the web's `P.queueIds`), and where that is.
    pub queue: Rc<Vec<MusicTrack>>,
    pub queue_pos: usize,
    queue_fetch: u64,
    /// Sort by column (None: the view's own order, «Todo» by the newest).
    pub sort: Option<(SortColumn, SortOrder)>,
    pub compact: bool,
    pub low_quality: bool,
    pub selecting: bool,
    pub selected: HashSet<SharedString>,
    last_index: Option<usize>,
    /// «← Artistas»: where a child view goes back to.
    pub back: Option<Entry>,
    pub menu: Option<MusicMenu>,
    pub toasts: Toasts,
    pub toast_actions: HashMap<u64, ToastAction>,
    pub play: PlayState,
    pub lyrics_open: bool,
    lyrics: Option<(SharedString, Option<Lyrics>)>,
    /// The A of «Repetir un tramo» before its B.
    pub ab_from: Option<f32>,
    pub loaded: Option<ListKey>,
    /// Lists read (C38: each one answers the newest request only).
    pub reads: u64,
    pub skip_secs: u32,
    pub dragging: Option<usize>,
    /// The list's last pointer hover (the header's tick shows then).
    pub hover_list: bool,
    /// The width the rows' height hints were given for: GPUI's list forgets them when its width
    /// changes, and without them a fast flick stops where the measured rows end (C69).
    pub hinted_w: Option<f32>,
    /// «Eliminadas» of Música (`library_deleted`'s songs).
    pub trash: Rc<Vec<super::data::Trashed>>,
    /// Its rows, drawn virtually: 730 songs built 2252 nodes and dropped a 155 ms frame (C917).
    pub trash_list: ListState,
    /// A mirror sync is being watched (polled while it runs).
    pub mirror_watch: bool,
    /// The online lookups (β part 7): polled while MusicBrainz or LRCLIB runs.
    pub lookups_watch: bool,
    /// The song whose lyrics LRCLIB is being asked for.
    pub ly_fetching: Option<SharedString>,
    /// What the panel says instead of «no tiene letra» after a lookup (song, text).
    pub ly_note: Option<(SharedString, SharedString)>,
    /// Songs whose lyrics were looked for by themselves already («Buscar siempre»).
    pub ly_auto_tried: HashSet<SharedString>,
}

impl MusicState {
    pub fn new(compact: bool, skip_secs: u32) -> MusicState {
        MusicState {
            tracks: Rc::new(vec![]),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            groups: Rc::new(vec![]),
            group_list: ListState::new(0, ListAlignment::Top, px(400.)),
            group_cols: 1,
            stats: None,
            span: "month",
            queue: Rc::new(vec![]),
            queue_pos: 0,
            queue_fetch: 0,
            sort: None,
            compact,
            low_quality: false,
            selecting: false,
            selected: HashSet::new(),
            last_index: None,
            back: None,
            menu: None,
            toasts: Toasts::default(),
            toast_actions: HashMap::new(),
            play: PlayState::default(),
            lyrics_open: false,
            lyrics: None,
            ab_from: None,
            loaded: None,
            reads: 0,
            skip_secs,
            dragging: None,
            hover_list: false,
            hinted_w: None,
            trash: Rc::new(vec![]),
            trash_list: ListState::new(0, ListAlignment::Top, px(400.)),
            mirror_watch: false,
            lookups_watch: false,
            ly_fetching: None,
            ly_note: None,
            ly_auto_tried: HashSet::new(),
        }
    }

    pub fn row_height(&self) -> f32 {
        MusicRow::height(self.compact) + crate::tokens::SP_2
    }
}

/// `fmtAdded`: hoy / ayer / hace N días / the date.
pub fn fmt_added(at: f64, now: f64) -> SharedString {
    if at <= 0.0 {
        return SharedString::default();
    }
    let days = ((now - at) / 86400.0).floor();
    if days < 1.0 {
        return t("hoy");
    }
    if days < 2.0 {
        return t("ayer");
    }
    if days < 7.0 {
        return bakin_core::i18n::tr_vars("hace {n} días", &[("n", &(days as i64).to_string())]).into();
    }
    date_text(at)
}

/// `toLocaleDateString(LOCALE, {day: 'numeric', month: 'short', year: 'numeric'})`.
pub fn date_text(at: f64) -> SharedString {
    let (y, m, d) = civil(at);
    if bakin_core::i18n::lang() == bakin_core::i18n::Lang::En {
        const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {d}, {y}", EN[m as usize - 1]).into()
    } else {
        const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
        format!("{d} {} {y}", ES[m as usize - 1]).into()
    }
}

/// The local calendar date of a unix time (the music core's clock: `chrono::Local`).
fn civil(at: f64) -> (i64, u32, u32) {
    let day = bakin_core::music::local_day(at);
    let mut it = day.split('-').map(|p| p.parse::<i64>().unwrap_or(1));
    (it.next().unwrap_or(1970), it.next().unwrap_or(1) as u32, it.next().unwrap_or(1) as u32)
}

/// `toLocaleTimeString(LOCALE, {hour: '2-digit', minute: '2-digit'})`: «23:30».
pub fn hhmm(at: f64) -> String {
    bakin_core::music::local_time(at, "%H:%M")
}

/// «m:ss».
pub fn clock(secs: f32) -> String {
    crate::bakin::clock(secs)
}

/// What a track looks like in a [`MusicRow`].
/// ecent: «Escuchadas hace poco», when it was played in the «Agregada» column (C925).
pub fn row_song(tk: &MusicTrack, now: f64, top: bool, recent: bool) -> crate::bakin::sample::Song {
    let format = if top {
        // «Más escuchadas»: «{n} vez/veces» in the format's place (C87)
        format!("{} {}", tk.plays, if tk.plays == 1 { t("vez") } else { t("veces") }).into()
    } else {
        tk.format_text()
    };
    crate::bakin::sample::Song {
        id: 0,
        title: tk.title.clone(),
        file: tk.name.clone(),
        artist: tk.artist.clone(),
        album: tk.album.clone(),
        added: fmt_added(if recent && tk.last_played > 0.0 { tk.last_played } else { tk.date }, now),
        duration: tk.duration.unwrap_or(0.0) as f32,
        format,
        low_quality: tk.low_quality && !top,
        lossless: tk.lossless && !top,
        fav: tk.fav,
        cover: tk.cover.clone(),
    }
}

/// `Radio de «{name}»`, the name cut at 38 (+ «…») when longer than 40.
pub fn radio_title(name: &str) -> SharedString {
    let n: Vec<char> = name.chars().collect();
    let shown = if n.len() > 40 { format!("{}…", n[..38].iter().collect::<String>()) } else { name.to_string() };
    bakin_core::i18n::tr_vars("Radio de «{name}»", &[("name", &shown)]).into()
}

impl MainWindow {
    pub fn music_kind(&self) -> Kind {
        match &self.music.entry {
            Entry::View("artists") | Entry::View("albums") => Kind::Groups,
            Entry::View("stats") => Kind::Stats,
            Entry::View("queue") => Kind::Queue,
            Entry::View("deleted") => Kind::Deleted,
            _ => Kind::Songs,
        }
    }

    /// The list asked for now.
    pub fn music_query(&self) -> MusicQuery {
        let s = &self.music;
        let m = &self.mus;
        let mut q = MusicQuery {
            q: s.q.clone(),
            low_quality: m.low_quality,
            sort: m.sort.map(|(c, o)| sort_key(c, o)).unwrap_or("new").into(),
            ..MusicQuery::default()
        };
        match &s.entry {
            Entry::View(v) => q.view = (*v).into(),
            Entry::Mix(id) => {
                q.view = "mix".into();
                q.value = id.clone();
            }
            Entry::Playlist(id) => {
                q.view = "playlist".into();
                q.value = id.clone();
            }
            Entry::Collection(id) => {
                q.view = "songs".into();
                q.collection = Some(id.clone());
            }
            Entry::Child { view, value, artist, .. } => {
                q.view = view.clone();
                q.value = value.clone();
                q.artist = artist.clone();
            }
        }
        q
    }

    fn list_key(&self) -> ListKey {
        ListKey {
            entry: self.music.entry.clone(),
            q: self.music.q.clone(),
            sort: self.mus.sort,
            low_quality: self.mus.low_quality,
            queue_version: if self.music_kind() == Kind::Queue { self.mus.queue_fetch } else { 0 },
        }
    }

    /// Before drawing: read the list again if what it shows changed.
    pub fn music_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.music_poll_player(cx);
        if !self.is_music() || self.view != View::Music {
            return;
        }
        let key = self.list_key();
        if self.mus.loaded.as_ref() == Some(&key) {
            return;
        }
        let same_place = self.mus.loaded.as_ref().is_some_and(|k| k.entry == key.entry);
        self.music_load(same_place, window, cx);
    }

    /// Reads the list (whole: it's drawn virtually). `in_place` keeps the scroll (C81).
    pub fn music_load(&mut self, in_place: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("music.list_load");
        let read = bakin_core::perf::span("list", "music.load");
        let key = self.list_key();
        // a new place leaves the selection (`exitSelecting` on a new list)
        if !in_place {
            self.mus.selecting = false;
            self.mus.selected.clear();
            self.mus.menu = None;
        }
        self.mus.reads += 1;
        let top = if in_place { Some(self.mus.list.logical_scroll_top()) } else { None };
        match self.music_kind() {
            Kind::Songs => {
                let q = self.music_query();
                let tracks = self.library.music_list(&q);
                self.mus.tracks = Rc::new(tracks);
                self.reset_list(top);
            }
            Kind::Queue => {
                self.mus.tracks = self.mus.queue.clone();
                self.reset_list(top);
                if self.mus.loaded.as_ref().map(|k| &k.entry) != Some(&key.entry) {
                    self.music_fetch_queue(cx);
                }
            }
            Kind::Groups => {
                let by = if self.music.entry == Entry::View("artists") { "artist" } else { "album" };
                let q = self.music_query();
                self.mus.groups = Rc::new(self.library.music_groups(by, &q));
                self.reset_groups(window);
            }
            Kind::Stats => {
                self.mus.stats = Some(self.library.music_stats(self.mus.span));
            }
            Kind::Deleted => {
                self.mus.tracks = Rc::new(vec![]);
                self.load_trash();
            }
        }
        self.mus.loaded = Some(key);
        let rows = match self.music_kind() {
            Kind::Groups => self.mus.groups.len(),
            _ => self.mus.tracks.len(),
        };
        read.end(&[("rows", rows as f64), ("searching", (!self.music.q.is_empty()) as u8 as f64)]);
        self.music_publish();
        cx.notify();
    }

    fn reset_list(&mut self, top: Option<gpui::ListOffset>) {
        let n = self.mus.tracks.len();
        // the header is item 0 (none on an empty list: `body.list-empty` hides it)
        let items = if n == 0 { 0 } else { n + 1 };
        self.mus.list.reset_with_uniform_height(items, px(self.mus.row_height()));
        let w = f32::from(self.mus.list.viewport_bounds().size.width);
        self.mus.hinted_w = (w > 0.0).then_some(w);
        if let Some(top) = top {
            if top.item_ix < items {
                self.mus.list.scroll_to(top);
            }
        }
    }

    /// After the list's width changed (or its first layout), the rows' height hints again,
    /// keeping the place: every row counts in the scroll range from the start.
    pub fn rehint_list(&mut self, cx: &mut Context<Self>) {
        let w = f32::from(self.mus.list.viewport_bounds().size.width);
        if w <= 0.0 || self.mus.hinted_w == Some(w) {
            return;
        }
        let top = self.mus.list.logical_scroll_top();
        self.reset_list(Some(top));
        self.mus.hinted_w = Some(w);
        cx.notify();
    }

    pub fn reset_groups(&mut self, window: &Window) {
        let cols = self.group_columns(window);
        self.mus.group_cols = cols;
        let rows = self.mus.groups.len().div_ceil(cols.max(1));
        self.mus.group_list.reset(rows);
    }

    /// Cards per row (`.lib-groups`: `repeat(auto-fill, minmax(160px, 1fr))`, gap 12). It was
    /// 9.5rem, and with the list's scrollbar not counted a fourth card was cut at 720 and 980 px
    /// (C771).
    pub fn group_columns(&self, window: &Window) -> usize {
        let w = self.groups_width(window);
        ((w + 12.0) / (160.0 + 12.0)).floor().max(1.0) as usize
    }

    /// The cards' room: the card's inner width less the list's scrollbar column (Artistas and
    /// Álbumes scroll as soon as there are more than two rows).
    pub fn groups_width(&self, window: &Window) -> f32 {
        // the bar's column (`components::scrollbar::GUTTER`, 11) and its 1 px apart
        (self.content_width(window) - 12.0).max(160.0)
    }

    /// The card's inner width (the list's room).
    pub fn content_width(&self, window: &Window) -> f32 {
        let vw = f32::from(window.viewport_size().width);
        let layout = super::Layout::for_width(vw);
        let side = if layout.narrow || !self.view.is_library() {
            0.0
        } else if self.side_collapsed {
            crate::bakin::sidebar::WIDTH_FOLDED + super::GAP
        } else {
            crate::bakin::sidebar::WIDTH + super::GAP
        };
        let lyrics = if self.mus.lyrics_open && self.mus.play.track.is_some() { crate::bakin::lyrics::WIDTH.min(vw * 0.4) + super::GAP } else { 0.0 };
        (vw - 2.0 * super::PAD - side - lyrics - 2.0 * crate::tokens::SP_16).max(200.0)
    }

    /// The playing song's cover: the list's or the queue's, else the library's, so the player bar
    /// and the cover's tint have it whatever list is shown (C923).
    pub fn now_cover(&self) -> Option<SharedString> {
        let tk = self.mus.play.track.as_ref()?;
        self.mus.tracks.iter().chain(self.mus.queue.iter()).find(|t| t.id == tk.id).and_then(|t| t.cover.clone()).or_else(|| self.library.music_cover(&tk.id, &tk.path))
    }

    /// The queue, from the song playing on, fetched off the UI thread.
    pub fn music_fetch_queue(&mut self, cx: &mut Context<Self>) {
        let p = self.playback.clone();
        let task = cx.background_executor().spawn(async move { p.queue() });
        cx.spawn(async move |this, cx| {
            let (tracks, pos) = task.await;
            let _ = this.update(cx, |m, cx| {
                // with their covers, as the lists draw them (C922)
                let now: Vec<MusicTrack> = tracks
                    .iter()
                    .skip(pos)
                    .map(|t| {
                        let mut tk = track_of_player(t);
                        tk.cover = m.library.music_cover(&tk.id, &tk.path);
                        tk
                    })
                    .collect();
                m.mus.queue = Rc::new(now);
                m.mus.queue_pos = pos;
                m.mus.queue_fetch += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The player's state, the notices it asked for, the lyrics of a new song.
    pub fn music_poll_player(&mut self, cx: &mut Context<Self>) {
        let st = self.playback.state();
        let changed_version = st.version != self.mus.play.version;
        let new_song = st.track.as_ref().map(|t| t.id.clone()) != self.mus.play.track.as_ref().map(|t| t.id.clone());
        let count_changed = st.count != self.mus.play.count || st.pos != self.mus.play.pos;
        self.mus.play = st;
        for n in self.playback.take_notices() {
            self.toast(t(&n), None, cx);
        }
        if (changed_version && count_changed || new_song) && self.music.entry == Entry::View("queue") {
            self.music_fetch_queue(cx);
        }
        if new_song {
            self.mus.ab_from = None;
            self.mus.lyrics = None;
            // «Con el color de la portada» (Apariencia)
            self.refresh_cover_tint(cx);
        }
    }

    pub fn music_publish(&self) {
        #[cfg(feature = "probe")]
        let side: serde_json::Map<String, Value> = {
            let mo = self.library.music();
            super::MUSIC_VIEWS.iter().map(|(k, _)| (k.to_string(), json!(self.music_view_count(&mo, k)))).collect()
        };
        #[cfg(feature = "probe")]
        crate::probe::publish(
            "music",
            json!({
                "kind": format!("{:?}", self.music_kind()),
                "rows": self.mus.tracks.len(),
                "groups": self.mus.groups.len(),
                // the cards (C914): name, artist, «Varios artistas», songs
                "group_list": self.mus.groups.iter().take(300).map(|g| json!([g.name.to_string(), g.artist.to_string(), g.various, g.count])).collect::<Vec<_>>(),
                "titles": self.mus.tracks.iter().take(300).map(|t| json!([t.shown_title().to_string(), t.artist.to_string(), t.duration])).collect::<Vec<_>>(),
                "reads": self.mus.reads,
                "selected": self.mus.selected.len(),
                "selecting": self.mus.selecting,
                "compact": self.mus.compact,
                "low_quality": self.mus.low_quality,
                "sort": self.mus.sort.map(|(c, o)| sort_key(c, o)),
                "first": self.mus.tracks.first().map(|t| t.id.to_string()),
                "last": self.mus.tracks.last().map(|t| t.id.to_string()),
                "dialog": self.dialog.as_ref().map(|d| d.id()),
                "menu": self.mus.menu.as_ref().map(|m| format!("{m:?}")),
                "lyrics": self.mus.lyrics_open,
                "toasts": self.mus.toasts.items().iter().map(|t| t.text.to_string()).collect::<Vec<_>>(),
                "title": self.title().to_string(),
                // Cola's number in the sidebar (C632)
                "side_queue": self.queue_left(),
                // every view's number in the sidebar, as drawn (C1020)
                "side": side,
                "mixes": self.library.mixes().iter().map(|m| json!([m.id.to_string(), m.name.to_string(), m.count])).collect::<Vec<_>>(),
                "trash": self.mus.trash.iter().map(|d| json!({"id": d.id.to_string(), "in_bin": d.in_bin, "yt": d.yt, "meta": d.meta.to_string()})).collect::<Vec<_>>(),
                "keep_alive": self.keep_alive(),
                "mirror_watch": self.mus.mirror_watch,
                "clean": self.clean_state(),
                "lyrics_state": {"fetching": self.mus.ly_fetching.as_ref().map(|s| s.to_string()), "note": self.lyrics_note().map(|s| s.to_string()), "has": self.mus.lyrics.as_ref().map(|l| l.1.is_some())},
                // the rows with a cover (C922: Cola had none)
                "covers": self.mus.tracks.iter().filter(|t| t.cover.is_some()).count(),
                "player": {
                    "id": self.mus.play.track.as_ref().map(|t| t.id.to_string()),
                    "cover": self.now_cover().is_some(), // C923
                    "count": self.mus.play.count,
                    "pos": self.mus.play.pos,
                    "playing": self.mus.play.playing,
                    "time": self.mus.play.time,
                    "shuffle": self.mus.play.shuffle,
                    "kind": self.mus.play.shuffle_kind.map(PlayState::mode_of),
                    "repeat": self.mus.play.repeat.map(PlayState::repeat_name),
                    "ab": self.mus.play.ab.map(|(a, b)| vec![a, b]),
                    "ab_from": self.mus.ab_from,
                    "muted": self.mus.play.muted,
                    "volume": self.mus.play.volume,
                },
            }),
        );
    }

    // ------------------------------------------------------------------ toasts

    /// A toast (the music screen's stack: several at once, an action each).
    pub fn toast(&mut self, text: impl Into<SharedString>, action: Option<(&str, ToastAction)>, cx: &mut Context<Self>) {
        self.toast_for(text, action, None, cx)
    }

    pub fn toast_for(&mut self, text: impl Into<SharedString>, action: Option<(&str, ToastAction)>, wait: Option<Duration>, cx: &mut Context<Self>) {
        self.toast_keyed(text, None, action, wait, cx)
    }

    /// With a `key` (gm-toast's): the toast with that key, while on screen, changes instead of
    /// another one stacking.
    pub fn toast_keyed(&mut self, text: impl Into<SharedString>, key: Option<&str>, action: Option<(&str, ToastAction)>, wait: Option<Duration>, cx: &mut Context<Self>) {
        let label = action.as_ref().map(|(l, _)| t(l).to_string());
        let (id, generation) = self.mus.toasts.show(text, key, label.as_deref(), wait);
        self.mus.toast_actions.remove(&id);
        if let Some((_, a)) = action {
            self.mus.toast_actions.insert(id, a);
        }
        let wait = self.mus.toasts.items().iter().find(|t| t.id == id).map(|t| t.duration).unwrap_or(Duration::from_secs(5));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |m, cx| {
                m.mus.toasts.expire(id, generation);
                if !m.mus.toasts.items().iter().any(|t| t.id == id) {
                    m.mus.toast_actions.remove(&id);
                }
                cx.notify();
            });
        })
        .detach();
        self.did(format!("toast {}", self.mus.toasts.items().last().map(|t| t.text.to_string()).unwrap_or_default()));
        cx.notify();
    }

    pub fn toast_action(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.mus.toasts.dismiss(id);
        let Some(a) = self.mus.toast_actions.remove(&id) else { return };
        match a {
            ToastAction::Restore(ids) => match self.library.music_call("library_restore", json!({ "ids": ids })) {
                Ok(r) => {
                    let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                    self.after_change(window, cx);
                    if !msg.is_empty() {
                        self.toast_for(t(&msg), None, Some(Duration::from_secs(6)), cx);
                    }
                }
                Err(e) => self.toast(t(&e), None, cx),
            },
            ToastAction::RestorePlaylist(pl) => {
                let _ = self.library.music_call("music_playlist_restore", json!({ "playlist": pl }));
                self.after_change(window, cx);
            }
            ToastAction::UndoTags => match self.library.music_call("music_tags_undo", json!({})) {
                Ok(_) => self.after_change(window, cx),
                Err(e) => self.toast(t(&e), None, cx),
            },
            ToastAction::LyricsAlways => {
                self.prefs.set("ly-auto", "on");
            }
            ToastAction::UndoPhotos { ids, paths } => self.photos_undo_delete(ids, paths, cx),
            ToastAction::ShowDownloads => {
                self.hub_close(cx);
                self.set_view(super::View::Downloads, window, cx);
            }
            ToastAction::OpenDownloadsFolder => {
                let _ = self.dl.call("open_dir", json!({"key": 0}));
            }
            ToastAction::ShowPhotos => {
                self.hub_close(cx);
                self.set_view(super::View::Photos, window, cx);
            }
        }
        cx.notify();
    }

    /// After an action changed the library: the list again in place, the sidebar's numbers.
    pub fn after_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.library.changed();
        self.music_load(true, window, cx);
        // a mirrored playlist that changed: its folder follows (the sync's news come by poll)
        if self.library.playlists().iter().any(|p| !p.mirror.is_empty()) {
            self.watch_mirror(cx);
        }
    }

    // ------------------------------------------------------------------ the list

    /// A click on a row (`rowFor`'s click): select with Ctrl/Shift/tick or while selecting, jump
    /// in Cola, otherwise play the whole list from it (C6).
    pub fn row_click(&mut self, i: usize, ctrl: bool, shift: bool, tick: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tr) = self.mus.tracks.get(i).cloned() else { return };
        if ctrl || shift || tick || self.mus.selecting {
            self.mus.selecting = true;
            if shift {
                let from = self.mus.last_index.unwrap_or(i);
                let (a, b) = (from.min(i), from.max(i));
                for x in &self.mus.tracks[a..=b] {
                    self.mus.selected.insert(x.id.clone());
                }
            } else if !self.mus.selected.remove(&tr.id) {
                self.mus.selected.insert(tr.id.clone());
            }
            self.mus.last_index = Some(i);
            self.did(format!("selección {}", self.mus.selected.len()));
            self.music_publish();
            cx.notify();
            return;
        }
        if self.music.entry == Entry::View("queue") {
            self.playback.post(json!({"cmd": "jump", "pos": self.mus.queue_pos + i}));
            self.did(format!("salta a {}", self.mus.queue_pos + i));
            self.music_fetch_queue(cx);
            return;
        }
        self.play_list(Some(i), false, window, cx);
    }

    /// `playList` / `playFromLibrary`: the whole list as the queue, from `start` (or the first;
    /// a random one with shuffle on), with the list's title as its source.
    pub fn play_list(&mut self, start: Option<usize>, shuffle: bool, _window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("music.play_list");
        let tracks: Vec<Value> = self.mus.tracks.iter().take(bakin_core::music::MAX_QUEUE).map(MusicTrack::to_player).collect();
        if tracks.is_empty() {
            self.toast(t("No hay temas en esta lista."), None, cx);
            return;
        }
        let start = match start {
            Some(i) => i,
            None if shuffle => (bakin_core::music::now() as usize).wrapping_mul(2654435761) % tracks.len(),
            None => 0,
        };
        if shuffle {
            self.playback.post(json!({"cmd": "set", "shuffle": true}));
        } else if start == 0 && self.mus.play.shuffle && !shuffle && self.mus.selecting {
            // «▶ Reproducir» of a selection plays it in order
        }
        let source = self.title().to_string();
        self.playback.post(json!({"cmd": "load", "tracks": tracks, "start": start, "play": true, "source": source}));
        // a mix played goes to the top of Mixes (QA C1021)
        if let Entry::Mix(id) = &self.music.entry {
            let _ = self.library.music_call("music_mix_used", json!({"id": id.as_ref()}));
        }
        self.did(format!("reproduce {} desde {start}", self.mus.tracks.len()));
        cx.notify();
    }

    /// The selection's songs, in the list's order.
    pub fn selected_tracks(&self) -> Vec<MusicTrack> {
        self.mus.tracks.iter().filter(|t| self.mus.selected.contains(&t.id)).cloned().collect()
    }

    pub fn selected_ids(&self) -> Vec<String> {
        self.selected_tracks().iter().map(|t| t.id.to_string()).collect()
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if matches!(self.music_kind(), Kind::Songs) && !self.mus.tracks.is_empty() {
            self.mus.selecting = true;
            self.mus.selected = self.mus.tracks.iter().map(|t| t.id.clone()).collect();
            self.did(format!("selección {}", self.mus.selected.len()));
            self.music_publish();
            cx.notify();
        } else if matches!(self.music_kind(), Kind::Deleted) && !self.mus.trash.is_empty() {
            // Eliminadas: every row ticked (QA C1024)
            self.mus.selecting = true;
            self.mus.selected = self.mus.trash.iter().map(|d| d.id.clone()).collect();
            self.did(format!("selección {}", self.mus.selected.len()));
            self.music_publish();
            cx.notify();
        }
    }

    pub fn exit_selecting(&mut self, cx: &mut Context<Self>) {
        self.mus.selecting = false;
        self.mus.selected.clear();
        self.mus.menu = None;
        self.did("deja de elegir");
        self.music_publish();
        cx.notify();
    }

    pub fn set_sort(&mut self, col: SortColumn, order: SortOrder, window: &mut Window, cx: &mut Context<Self>) {
        self.mus.sort = Some((col, order));
        self.did(format!("orden {}", sort_key(col, order)));
        self.music_load(false, window, cx);
    }

    pub fn toggle_compact(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mus.compact = !self.mus.compact;
        self.prefs.set(PREF_COMPACT, if self.mus.compact { "1" } else { "0" });
        self.did(if self.mus.compact { "vista compacta" } else { "vista normal" });
        self.music_load(true, window, cx);
    }

    pub fn toggle_low_quality(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mus.low_quality = !self.mus.low_quality;
        self.music_load(false, window, cx);
    }

    /// ♥ of a row (or the bar's, F): the library, the player's copy, the list in place.
    pub fn set_favorite(&mut self, ids: Vec<String>, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        if let Err(e) = self.library.music_call("library_set_favorite", json!({"ids": ids, "value": on})) {
            self.toast(t(&e), None, cx);
            return;
        }
        for id in &ids {
            self.playback.post(json!({"cmd": "fav", "id": id, "value": on}));
        }
        self.did(format!("{} {}", if on { "favorita" } else { "quita favorita" }, ids.len()));
        self.after_change(window, cx);
    }

    /// `plEnqueue`: after the song playing.
    pub fn enqueue(&mut self, tracks: Vec<MusicTrack>, cx: &mut Context<Self>) {
        if tracks.is_empty() {
            return;
        }
        let n = tracks.len();
        let first = tracks[0].shown_title();
        let list: Vec<Value> = tracks.iter().map(MusicTrack::to_player).collect();
        if self.mus.play.count == 0 {
            self.playback.post(json!({"cmd": "load", "tracks": list, "start": 0, "play": false, "source": self.title().to_string()}));
        } else {
            self.playback.post(json!({"cmd": "enqueue", "tracks": list}));
        }
        let msg: SharedString = if n == 1 {
            bakin_core::i18n::tr_vars("«{x}» suena a continuación.", &[("x", &first)]).into()
        } else {
            bakin_core::i18n::tr_vars("{tracks} temas agregados a la cola.", &[("tracks", &n)]).into()
        };
        self.toast(msg, None, cx);
    }

    /// «Radio desde este tema»: kept as a mix, on top of Mixes, and opened (QA C1021; it used to be
    /// a list that went away). Where it can't be kept, the list on its own as before.
    pub fn open_radio(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.mus.tracks.iter().find(|t| t.id == id).map(|t| t.shown_title()).unwrap_or_default();
        let title = radio_title(&name);
        self.mus.back = None;
        match self.library.music_call("music_radio_save", json!({"id": id.as_ref(), "name": title.as_ref()})) {
            Ok(r) if r.get("id").and_then(Value::as_str).is_some_and(|m| !m.is_empty()) => {
                let mix: SharedString = r["id"].as_str().unwrap_or_default().to_string().into();
                self.library.changed();
                self.did(format!("radio guardada {mix}"));
                self.select(Entry::Mix(mix), window, cx);
            }
            _ => self.select(Entry::Child { view: "radio".into(), value: id, artist: SharedString::default(), name: title }, window, cx),
        }
    }

    /// «Quitar de Mixes» on a radio the user made; out of it if it was open.
    pub fn remove_radio(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.library.music_call("music_radio_remove", json!({"id": id.as_ref()})) {
            self.toast(t(&e), None, cx);
            return;
        }
        self.library.changed();
        self.did(format!("quita la radio {id}"));
        if self.music.entry == Entry::Mix(id) {
            self.select(Entry::View("songs"), window, cx);
        }
        cx.notify();
    }

    /// A card of Artistas/Álbumes (or an artist of Estadísticas): its songs, with «←».
    pub fn open_group(&mut self, g: MusicGroup, window: &mut Window, cx: &mut Context<Self>) {
        let (view, none) = if self.music.entry == Entry::View("albums") { ("album", "Sin álbum") } else { ("artist", "Sin artista") };
        let name = if g.name.is_empty() { t(none) } else { g.name.clone() };
        let back = self.music.entry.clone();
        self.select(Entry::Child { view: view.into(), value: g.name, artist: if view == "album" { g.artist } else { SharedString::default() }, name }, window, cx);
        self.mus.back = Some(back);
    }

    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.mus.back.take() {
            self.select(b, window, cx);
        }
    }

    pub fn set_span(&mut self, span: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.mus.span = span;
        self.music_load(true, window, cx);
    }

    // ------------------------------------------------------------------ the queue

    pub fn queue_edit(&mut self, e: QueueEdit, cx: &mut Context<Self>) {
        let base = self.mus.queue_pos;
        match e {
            QueueEdit::Move { from, to } => {
                if from == 0 || to == 0 || from == to {
                    return;
                }
                self.playback.post(json!({"cmd": "move", "from": base + from, "to": base + to}));
                let mut q = (*self.mus.queue).clone();
                crate::bakin::queue::apply(&mut q, e);
                self.mus.queue = Rc::new(q);
                self.did(format!("cola mueve {from} → {to}"));
            }
            QueueEdit::Remove(i) => {
                if i == 0 {
                    return;
                }
                self.playback.post(json!({"cmd": "remove", "pos": base + i}));
                let mut q = (*self.mus.queue).clone();
                if i < q.len() {
                    q.remove(i);
                }
                self.mus.queue = Rc::new(q);
                self.did(format!("cola quita {i}"));
            }
            QueueEdit::Jump(i) => {
                self.playback.post(json!({"cmd": "jump", "pos": base + i}));
            }
        }
        self.mus.queue_fetch += 1;
        self.mus.dragging = None;
        self.music_fetch_queue(cx);
        cx.notify();
    }

    pub fn queue_clear(&mut self, cx: &mut Context<Self>) {
        self.playback.post(json!({"cmd": "clear_after"}));
        let q: Vec<MusicTrack> = self.mus.queue.iter().take(1).cloned().collect();
        self.mus.queue = Rc::new(q);
        self.mus.queue_fetch += 1;
        self.did("vacía lo que sigue");
        self.music_fetch_queue(cx);
        cx.notify();
    }

    /// The title of Cola (`Cola · desde {source}`).
    pub fn queue_title(&self) -> SharedString {
        if self.mus.play.source.is_empty() {
            t("Cola")
        } else {
            bakin_core::i18n::tr_vars("Cola · desde {source}", &[("source", &self.mus.play.source)]).into()
        }
    }

    // ------------------------------------------------------------------ the player bar

    pub fn player_action(&mut self, a: PlayerAction, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.playback.clone();
        let st = self.mus.play.clone();
        match a {
            PlayerAction::Locate => self.locate_playing(window, cx),
            PlayerAction::Shuffle => p.post(json!({"cmd": "set", "shuffle": !st.shuffle})),
            PlayerAction::ShuffleMenu(at) => self.mus.menu = Some(MusicMenu::PlayerShuffle(at)),
            PlayerAction::Back => p.post(json!({"cmd": "skip_secs", "secs": -(self.mus.skip_secs as f64)})),
            PlayerAction::Forward => p.post(json!({"cmd": "skip_secs", "secs": self.mus.skip_secs as f64})),
            PlayerAction::PrevSong => p.post(json!({"cmd": "prev"})),
            PlayerAction::NextSong => p.post(json!({"cmd": "next"})),
            PlayerAction::PlayPause => p.post(json!({"cmd": "toggle"})),
            PlayerAction::Repeat => {
                let next = st.repeat.unwrap_or(Repeat::Off).next();
                p.post(json!({"cmd": "set", "repeat": PlayState::repeat_name(next)}));
            }
            PlayerAction::Seek(s) => p.post(json!({"cmd": "seek", "time": s})),
            PlayerAction::AbMenu(s, at) => self.mus.menu = Some(MusicMenu::Ab(at, s)),
            PlayerAction::Fav => {
                if let Some(tk) = st.track.clone() {
                    let on = !self.track_fav(&tk.id, tk.fav);
                    self.set_favorite(vec![tk.id.to_string()], on, window, cx);
                }
            }
            PlayerAction::Lyrics => {
                self.mus.lyrics_open = !self.mus.lyrics_open;
                self.did(if self.mus.lyrics_open { "letra abierta" } else { "letra cerrada" });
                if self.music_kind() == Kind::Groups {
                    self.reset_groups(window);
                }
            }
            PlayerAction::Queue => {
                self.select(Entry::View("queue"), window, cx);
            }
            PlayerAction::Timer => self.open_dialog(super::music_dialogs::MusicDialog::Timer, window, cx),
            PlayerAction::Mini => {
                if let Err(e) = crate::system::call("mini_toggle", json!({}), cx) {
                    self.toast(e, None, cx);
                }
            }
            PlayerAction::Mute => p.post(json!({"cmd": "set", "muted": !st.muted})),
            PlayerAction::Volume(v) => p.post(json!({"cmd": "set", "volume": v})),
        }
        self.music_poll_player(cx);
        self.did(format!("reproductor {a:?}"));
        cx.notify();
    }

    /// The song's ♥ as the list knows it (the player's copy may be older).
    pub fn track_fav(&self, id: &str, fallback: bool) -> bool {
        self.mus.tracks.iter().find(|t| t.id.as_ref() == id).map(|t| t.fav).unwrap_or(fallback)
    }

    /// The kinds of shuffle (⤨'s right click, «Aleatorio ⌄»): turns it on, «Aleatorio: {tipo}.».
    pub fn set_shuffle_kind(&mut self, k: ShuffleKind, play_list: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.playback.post(json!({"cmd": "set", "shuffle": true, "shuffle_mode": PlayState::mode_of(k)}));
        self.mus.menu = None;
        if play_list {
            self.play_list(None, true, window, cx);
        } else {
            let name = t(k.label().0);
            self.toast(bakin_core::i18n::tr_vars("Aleatorio: {x}.", &[("x", &name.to_lowercase())]), None, cx);
        }
        self.music_poll_player(cx);
        cx.notify();
    }

    /// «Desde {t} (A)» / «Hasta {t} (B)» / «Quitar la repetición».
    pub fn ab_pick(&mut self, what: &str, at: f32, cx: &mut Context<Self>) {
        match what {
            "a" => {
                self.mus.ab_from = Some(at);
                self.playback.post(json!({"cmd": "set", "ab": Value::Null}));
                self.toast(bakin_core::i18n::tr_vars("Desde {t}: ahora elige el final con otro clic derecho.", &[("t", &clock(at))]), None, cx);
            }
            "b" => {
                if let Some(a) = self.mus.ab_from.take() {
                    self.playback.post(json!({"cmd": "set", "ab": [a, at]}));
                }
            }
            _ => {
                self.mus.ab_from = None;
                self.playback.post(json!({"cmd": "set", "ab": Value::Null}));
            }
        }
        self.mus.menu = None;
        self.music_poll_player(cx);
        self.did(format!("tramo {what} {at:.0}"));
        cx.notify();
    }

    /// The timer's chips (`playopts`): minutes, «end», or off.
    pub fn set_sleep(&mut self, what: &str, cx: &mut Context<Self>) {
        let v = match what {
            "end" => json!("end"),
            "off" => json!(0),
            m => json!(m.parse::<f64>().unwrap_or(0.0)),
        };
        self.playback.post(json!({"cmd": "set", "sleep": v}));
        self.music_poll_player(cx);
        cx.notify();
    }

    /// The badge: «Para al terminar el tema» / «Para a las {hh:mm}».
    pub fn sleep_line(&self) -> Option<SharedString> {
        match self.mus.play.sleep {
            Sleep::Off => None,
            Sleep::End => Some(t("Para al terminar el tema")),
            Sleep::At(at) => {
                let hm = hhmm(at);
                Some(bakin_core::i18n::tr_vars("Para a las {time}", &[("time", &hm)]).into())
            }
        }
    }

    /// `locatePlaying` (C29): the song in the list on screen, else Cola has it first.
    pub fn locate_playing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tk) = self.mus.play.track.clone() else { return };
        if self.view != View::Music {
            self.set_view(View::Music, window, cx);
        }
        if matches!(self.music_kind(), Kind::Groups | Kind::Stats | Kind::Deleted) {
            self.select(Entry::View("songs"), window, cx);
        }
        self.music_sync(window, cx);
        let i = self.mus.tracks.iter().position(|t| t.id == tk.id);
        let i = match i {
            Some(i) => i,
            None => {
                self.select(Entry::View("queue"), window, cx);
                self.music_sync(window, cx);
                0
            }
        };
        // straight there, in the middle (the header is item 0)
        self.mus.list.scroll_to_reveal_item(i + 1);
        self.did(format!("muestra el tema {i}"));
        cx.notify();
    }

    /// The lyrics of the song playing (read once per song). With «Buscar siempre» on, a song
    /// without them is looked for by itself, once (only if «Buscar letras en LRCLIB» is on: the
    /// app checks it and sends nothing otherwise).
    pub fn lyrics_now(&mut self, cx: &mut Context<Self>) -> Option<Lyrics> {
        let tk = self.mus.play.track.clone()?;
        if self.mus.lyrics.as_ref().map(|l| &l.0) != Some(&tk.id) {
            let l = self.playback.lyrics(&tk.id, &tk.path);
            self.mus.lyrics = Some((tk.id.clone(), l));
            self.music_publish();
        }
        let l = self.mus.lyrics.as_ref().and_then(|l| l.1.clone());
        if l.is_none() && self.prefs.get("ly-auto").as_deref() == Some("on") && self.mus.ly_auto_tried.insert(tk.id.clone()) {
            if let Ok(r) = self.library.music_call("music_lyrics_fetch", json!({"id": tk.id.as_ref(), "auto": true})) {
                if r.get("pending").and_then(Value::as_bool) == Some(true) {
                    self.mus.ly_fetching = Some(tk.id.clone());
                    self.watch_lookups(cx);
                }
            }
        }
        l
    }

    /// What the lyrics panel says while a lookup runs or after one found nothing.
    pub fn lyrics_note(&self) -> Option<SharedString> {
        let id = self.mus.play.track.as_ref().map(|t| t.id.clone())?;
        if self.mus.ly_fetching.as_ref() == Some(&id) {
            return Some(t("Buscando la letra en LRCLIB…"));
        }
        self.mus.ly_note.as_ref().filter(|(i, _)| *i == id).map(|(_, n)| n.clone())
    }

    /// «Buscar en LRCLIB»: looks in the background (the panel says so); off, it asks first
    /// (what is sent, and that it stays on). The first time by hand, the one-time question.
    pub fn fetch_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.mus.play.track.as_ref().map(|t| t.id.clone()) else { return };
        match self.library.music_call("music_lyrics_fetch", json!({"id": id.as_ref()})) {
            Ok(r) if r.get("off").and_then(Value::as_bool) == Some(true) => {
                self.ask(
                    "dlg-lyrics-online",
                    t("¿Buscar letras en LRCLIB?"),
                    t("Bakin le pide la letra a LRCLIB (gratis y abierta) mandando el título, el artista, el álbum y la duración del tema; nada más. Queda prendido en Configuración › Música › «Buscar letras en LRCLIB»."),
                    t("Buscar"),
                    super::music_more::AskThen::EnableLyrics,
                    cx,
                );
                return;
            }
            Ok(r) if r.get("pending").and_then(Value::as_bool) == Some(true) => {
                self.mus.ly_fetching = Some(id);
                self.mus.ly_note = None;
                self.did("busca la letra");
                self.watch_lookups(cx);
            }
            Ok(r) => {
                let e = r.get("error").and_then(Value::as_str).unwrap_or("").to_string();
                self.toast_for(t(&e), None, Some(Duration::from_secs(6)), cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        if self.prefs.get(PREF_LY_ASKED).is_none() {
            self.prefs.set(PREF_LY_ASKED, "1");
            self.toast_for(
                t("¿Buscar la letra sola cada vez que un tema no la tenga?"),
                Some(("Buscar siempre", ToastAction::LyricsAlways)),
                Some(Duration::from_secs(10)),
                cx,
            );
        }
        self.music_publish();
        cx.notify();
    }

    /// LRCLIB answered (a `lyrics` event): found → the panel reads the new .lrc; nothing or an
    /// error → it says so (an error by hand also as a toast).
    pub fn lyrics_event(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let id: SharedString = ev.get("id").and_then(Value::as_str).unwrap_or("").to_string().into();
        if self.mus.ly_fetching.as_ref() == Some(&id) {
            self.mus.ly_fetching = None;
        }
        let auto = ev.get("auto").and_then(Value::as_bool).unwrap_or(false);
        let b = |k: &str| ev.get(k).and_then(Value::as_bool).unwrap_or(false);
        if !b("ok") {
            let e = t(ev.get("error").and_then(Value::as_str).unwrap_or(""));
            self.mus.ly_note = Some((id, e.clone()));
            if !auto {
                self.toast_for(e, None, Some(Duration::from_secs(6)), cx);
            }
        } else if !b("found") {
            self.mus.ly_note = Some((id, t("LRCLIB tampoco la tiene.")));
        } else if b("instrumental") {
            self.mus.ly_note = Some((id, t("Instrumental: sin letra.")));
        } else {
            self.mus.ly_note = None;
            // read again from the new .lrc (the same file the Tauri app reads)
            self.mus.lyrics = None;
            self.did("letra encontrada");
        }
        self.music_publish();
        cx.notify();
    }

    // ------------------------------------------------------------------ keys

    /// The music screen's keys (PAR §21): the list's (Ctrl A, Supr, Esc) and the player's
    /// (Espacio, Ctrl ←/→, ←/→, F, M, S, R, Q, L, N). True when handled.
    pub fn music_key(&mut self, key: &str, m: gpui::Modifiers, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Configuración over Música: its fields and controls get their keys (B6, QA C595)
        if self.view != View::Music || self.dialog.is_some() || self.dialog_open() || self.settings.is_some() {
            return false;
        }
        // the focused control keeps the keys it uses itself: a field its letters, a slider its
        // arrows, a button its Space (the interceptor runs before it; B6, QA C595)
        let focused = crate::registry::snapshot(window).into_iter().find(|n| n.focused);
        if focused.as_ref().is_some_and(|n| focused_keeps(n.role, &n.id, key, m)) {
            return false;
        }
        if self.mus.menu.is_some() {
            if key == "escape" {
                self.mus.menu = None;
                cx.notify();
                return true;
            }
            return false;
        }
        let typing = self.search.read(cx).focus_handle(cx).is_focused(window);
        if typing {
            return false;
        }
        let plain = !m.modified();
        match key {
            "a" if m.control && !m.shift && !m.alt => {
                self.select_all(cx);
                return matches!(self.music_kind(), Kind::Songs | Kind::Deleted);
            }
            "escape" if plain && self.mus.selecting => {
                self.exit_selecting(cx);
                return true;
            }
            "delete" if plain && self.mus.selecting && !self.mus.selected.is_empty() => {
                let ids = self.selected_ids();
                self.ask_delete(ids, window, cx);
                return true;
            }
            _ => {}
        }
        // the player's keys: only with a queue
        if self.mus.play.count == 0 {
            return false;
        }
        let a = match (key, m.control, m.shift || m.alt || m.platform) {
            ("space", false, false) => PlayerAction::PlayPause,
            ("left", true, false) => PlayerAction::PrevSong,
            ("right", true, false) => PlayerAction::NextSong,
            ("left", false, false) => PlayerAction::Back,
            ("right", false, false) => PlayerAction::Forward,
            ("f", false, false) => PlayerAction::Fav,
            ("m", false, false) => PlayerAction::Mute,
            ("s", false, false) => PlayerAction::Shuffle,
            ("r", false, false) => PlayerAction::Repeat,
            ("q", false, false) => PlayerAction::Queue,
            ("l", false, false) => PlayerAction::Locate,
            ("n", false, false) => PlayerAction::Mini,
            _ => return false,
        };
        self.player_action(a, window, cx);
        true
    }
}

/// Whether the focused control (`role`, test id `id`) handles `key` itself, so the window's
/// shortcuts leave it alone: a field or a list it types into takes everything; a slider its
/// arrows; a button, check or toggle its Space. A song row isn't a control: Space still plays.
pub fn focused_keeps(role: crate::registry::Role, id: &str, key: &str, m: gpui::Modifiers) -> bool {
    use crate::registry::Role as R;
    let plain = !m.control && !m.alt && !m.platform;
    match role {
        R::Input | R::Select | R::Spin => true,
        R::Slider => plain && matches!(key, "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown"),
        R::Button if id.starts_with("row-") => false,
        R::Button | R::Toggle | R::Check | R::Chip | R::Segment | R::Tab | R::Link | R::MenuItem => plain && matches!(key, "space" | "enter"),
        _ => false,
    }
}

/// A queue row from the player's track JSON.
pub fn track_of_player(t: &Value) -> MusicTrack {
    let s = |k: &str| SharedString::from(t.get(k).and_then(Value::as_str).unwrap_or("").to_string());
    MusicTrack {
        id: s("id"),
        path: s("path"),
        name: {
            let n = s("name");
            if n.is_empty() { t.get("path").and_then(Value::as_str).unwrap_or("").rsplit(['\\', '/']).next().unwrap_or("").to_string().into() } else { n }
        },
        title: s("title"),
        artist: s("artist"),
        album: s("album"),
        duration: t.get("duration").and_then(Value::as_f64),
        fav: t.get("fav").and_then(Value::as_bool).unwrap_or(false),
        ..MusicTrack::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_reads_like_the_web() {
        let now = 1_800_000_000.0;
        assert_eq!(fmt_added(now - 100.0, now).as_ref(), "hoy");
        assert_eq!(fmt_added(now - 86400.0 * 1.5, now).as_ref(), "ayer");
        assert_eq!(fmt_added(now - 86400.0 * 3.2, now).as_ref(), "hace 3 días");
        assert!(fmt_added(now - 86400.0 * 30.0, now).ends_with("2026") || fmt_added(now - 86400.0 * 30.0, now).ends_with("2027"));
        assert_eq!(fmt_added(0.0, now).as_ref(), "");
    }

    #[test]
    fn radio_titles_are_cut_at_38() {
        assert_eq!(radio_title("Corta").as_ref(), "Radio de «Corta»");
        let long = "x".repeat(45);
        assert_eq!(radio_title(&long).as_ref(), format!("Radio de «{}…»", "x".repeat(38)));
    }
}
