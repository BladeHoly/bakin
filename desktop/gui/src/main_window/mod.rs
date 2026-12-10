//! The main window (PLAN-1.0 α4 U2–U4): the frame every screen lives in, like the web app's
//! `index.html` + `app.css` (PAR §1–§4, §27.9).
//!
//! * [`chrome`]: the caption buttons, the drag areas, where it opens and how it remembers it.
//! * [`topbar`]: the brand and ☰, the tabs and their «+», the search, the downloads' ring,
//!   «Descargar», ⚙ and the update pill.
//! * [`side`]: the sidebar (Música / Imágenes, Mixes, Playlists, Carpetas, Tags): folded to a
//!   58 px column of icons, or a drawer at 900 px and under; each number shown once (§4.1).
//! * The background (U3) is [`crate::backdrop`]: static, four lights, deterministic grain, drawn
//!   again only when the size settles (350 ms) or the cover's colour changes, fading in over 0.8 s;
//!   its pre-blurred copy is the frost of every card.
//! * [`data`]: what it shows comes through [`Library`] and [`Status`] (fakes until the Rust index
//!   and music core land); [`prefs`]: what it remembers (`ui-state.json`, A12).
//!
//! Keys (PAR §21): Ctrl B the sidebar, Ctrl K / Ctrl F the search, Ctrl D «Descargar», Esc closes
//! the drawer (dialogs and menus close themselves). Nothing here moves the foreground.

pub mod chrome;
pub mod data;
pub mod data_folder;
pub mod dl_data;
mod dl_dialogs;
mod dl_kit;
mod dl_more;
mod dl_view;
pub mod music;
pub mod music_data;
pub mod music_dialogs;
pub mod music_more;
/// MusicBrainz in «Limpiar títulos…» and LRCLIB's answers (β part 7)
pub mod music_lookups;
/// P10: Novedades, the update's dialog, the browser extension (β part 2)
pub mod news;
mod music_view;
pub mod photo_data;
pub mod photos;
mod photos_view;
pub mod player;
pub mod prefs;
pub mod settings;
pub mod settings_backup;
mod settings_view;
mod side;
pub mod welcome;
mod topbar;
/// Development Performance Telemetry: screens, searches and slow actions (`bakin_core::perf`)
mod perf;

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    canvas, div, prelude::*, px, AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, KeystrokeEvent, Render,
    SharedString, Subscription, Task, Window,
};
use gpui_kit::component::input::{InputEvent, InputState};

pub use data::{Collection, FakeLibrary, FakeStatus, Library, Status};
pub use dl_data::{Board, Downloads, FakeDownloads};
pub use dl_view::Hub;
pub use music::{Kind as MusicKind, MusicMenu, MusicState};
pub use music_data::{MusicGroup, MusicQuery, MusicTrack, SampleMusic, Stats};
pub use music_dialogs::MusicDialog;
pub use player::{Lyrics, NowTrack, PlayState, Playback, SamplePlayback, Sleep};
pub use prefs::{MemoryPrefs, Prefs};

use crate::backdrop::{self, Backdrop, HasBackdrop};
use crate::components::{ui_font, Button, Dialog, Label, Surface};
use crate::{color, registry, tokens};

/// `--top-h`, `--gap`, `--pad`.
pub const TOP_H: f32 = 52.0;
pub const GAP: f32 = 10.0;
pub const PAD: f32 = 10.0;
/// The search waits this long after the last key (`app.js`: 250 ms).
pub const SEARCH_DEBOUNCE_MS: u64 = 250;
/// The background is drawn again this long after the window stops changing size (`wireBackdrop`).
pub const BACKDROP_SETTLE_MS: u64 = 350;

/// What the window shows at a width (PAR §27.9, `app.css` media queries).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub width: f32,
    /// ≤ 900: the sidebar is a drawer, the brand is only ☰.
    pub narrow: bool,
    /// > 1100: «Ctrl K» in the search.
    pub kbd: bool,
    /// > 1000: «Descargar» with its word.
    pub dl_text: bool,
    /// ≤ 640: no «+», narrower caption buttons, tighter bar.
    pub tiny: bool,
    /// The tabs' side padding.
    pub seg_pad: f32,
}

impl Layout {
    pub fn for_width(w: f32) -> Layout {
        Layout {
            width: w,
            narrow: w <= 900.0,
            kbd: w > 1100.0,
            dl_text: w > 1000.0,
            tiny: w <= 640.0,
            seg_pad: if w <= 640.0 {
                tokens::SP_10
            } else if w <= 1100.0 {
                tokens::SP_12
            } else {
                tokens::SP_16
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Music,
    Photos,
    Downloads,
    Convert,
}

impl View {
    pub fn value(self) -> &'static str {
        match self {
            View::Music => "music",
            View::Photos => "photos",
            View::Downloads => "downloads",
            View::Convert => "convert",
        }
    }
    pub fn parse(v: &str) -> Option<View> {
        Some(match v {
            "music" => View::Music,
            "photos" | "library" => View::Photos,
            "downloads" => View::Downloads,
            "convert" => View::Convert,
            _ => return None,
        })
    }
    pub fn text(self) -> &'static str {
        match self {
            View::Music => "Música",
            View::Photos => "Imágenes",
            View::Downloads => "Descargas",
            View::Convert => "Convertir",
        }
    }
    pub fn is_library(self) -> bool {
        matches!(self, View::Music | View::Photos)
    }
}

/// Where a space of the library is (`L.mview` / `L.scope` / `L.collection`).
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A view of the Música card (`queue`, `songs`…) or a scope of Imágenes (`all`, `favorites`,
    /// `deleted`).
    View(&'static str),
    Mix(SharedString),
    Playlist(SharedString),
    Collection(SharedString),
    /// A list opened from another one (Música): an artist, an album, «Radio desde este tema».
    Child { view: SharedString, value: SharedString, artist: SharedString, name: SharedString },
}

impl Entry {
    /// The sidebar's view a child list belongs to (an artist → «Artistas»).
    pub fn parent_view(&self) -> Option<&'static str> {
        match self {
            Entry::Child { view, .. } if view.as_ref() == "artist" => Some("artists"),
            Entry::Child { view, .. } if view.as_ref() == "album" => Some("albums"),
            _ => None,
        }
    }
}

/// Each space keeps its own place, search and tags (`L.saved[space]`, PAR §0).
#[derive(Clone, Debug, PartialEq)]
pub struct SpaceState {
    pub entry: Entry,
    pub q: SharedString,
    pub tags: Vec<SharedString>,
}

impl SpaceState {
    fn start(music: bool) -> Self {
        SpaceState { entry: Entry::View(if music { "songs" } else { "all" }), q: SharedString::default(), tags: Vec::new() }
    }
}

/// The 11 views of the Música card, in order: (key, name).
pub const MUSIC_VIEWS: [(&str, &str); 11] = [
    ("queue", "Cola"),
    ("songs", "Todo"),
    ("favorites", "Favoritas"),
    ("artists", "Artistas"),
    ("albums", "Álbumes"),
    ("top", "Más escuchadas"),
    ("recent", "Escuchadas hace poco"),
    ("added", "Agregadas hace poco"),
    ("never", "Nunca escuchadas"),
    ("stats", "Estadísticas"),
    ("deleted", "Eliminadas"),
];
/// The Imágenes card's scopes.
pub const PHOTO_SCOPES: [(&str, &str); 3] = [("all", "Todo"), ("favorites", "Favoritas"), ("deleted", "Eliminadas")];

/// The big dialogs over the window: «Descargar», Configuración, Novedades, the update, the
/// extension. Each has its real screen now (`render_pending`'s «llega en una etapa próxima» box is
/// only a fallback no variant reaches; the unused «Nueva playlist» one went in C1000's sweep).
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// «Descargar» on its section (`bakin.hub`), with a pasted link.
    Hub { section: SharedString, text: Option<SharedString> },
    Settings,
    News,
    Update(SharedString),
    /// «Extensión del navegador…» (news.rs)
    Extension,
}

impl Pending {
    fn title(&self) -> SharedString {
        match self {
            Pending::Hub { .. } => crate::main_window::t("Descargar").into(),
            Pending::Settings => crate::main_window::t("Configuración").into(),
            Pending::News => crate::main_window::t("Novedades de esta versión").into(),
            Pending::Update(v) => bakin_core::i18n::tr_vars("Actualizar a {version}", &[("version", v)]).into(),
            Pending::Extension => crate::main_window::t("Extensión del navegador").into(),
        }
    }
}

pub struct MainWindow {
    pub library: Rc<dyn Library>,
    pub status: Rc<dyn Status>,
    prefs: Rc<dyn Prefs>,
    pub view: View,
    /// The tabs chosen in «+» (`bakin.tabs`).
    pub extra_tabs: Vec<&'static str>,
    pub tabs_menu: bool,
    /// Folded to icons (`bakin.side`), wide windows only.
    pub side_collapsed: bool,
    /// Mixes shows all of them («Ver todos (N)»), not only the newest (QA C1021).
    pub mixes_all: bool,
    /// The drawer, narrow windows only.
    pub drawer_open: bool,
    last_narrow: Option<bool>,
    pub music: SpaceState,
    pub photos: SpaceState,
    pub search: Entity<InputState>,
    /// What the box says now (the debounce turns it into the space's `q`).
    typed: SharedString,
    /// The top search says only «Buscar» (narrow window, B13 final C813).
    search_short: bool,
    /// The room the top search had last frame (with the tabs showing): under [	opbar::SEARCH_MIN_W]
    /// it folds to its magnifier (C841).
    search_room: f32,
    /// The long placeholder's box width last frame (C1038): less room than this says «Buscar».
    search_long_w: f32,
    search_task: Option<Task<()>>,
    pub pending: Option<Pending>,
    /// «¿Quitar esta carpeta de la biblioteca?» for this one.
    pub remove: Option<Collection>,
    /// «Carpeta de datos» (data_folder.rs), while open.
    pub data_folder: Option<data_folder::DataFolder>,
    backdrop: Backdrop,
    focus: Option<FocusHandle>,
    /// What the user did, in words (layer-1 tests, the probe's `published`).
    pub log: Vec<String>,
    /// Música (α4 U5–U10): the list, its menus, the player's state.
    pub mus: MusicState,
    pub playback: Arc<dyn Playback>,
    /// A Música dialog (U10).
    pub dialog: Option<MusicDialog>,
    dialog_subs: Vec<Subscription>,
    /// Draws the time twice a second while a song plays.
    ticker: Option<Task<()>>,
    /// Descargas, Convertir and the hub (α6): the native queue, or sample rows.
    pub dl: Rc<dyn Downloads>,
    pub dl_log_open: bool,
    /// Descargas' «Seguidos» (ollows_list), read when Descargas opens and after each change.
    pub dl_follows: Option<Vec<serde_json::Value>>,
    pub hub: Option<Hub>,
    /// Convertir: «Imagen» / «Audio» / «Video» and the format.
    /// Convertir's options and Descargas' summary (B13).
    pub dlx: dl_view::DlExtra,
    pub cv_kind: SharedString,
    pub cv_target: SharedString,
    /// Configuración (α7 P7–P9): its dialog, what it can ask other parts of Bakin, and the
    /// settings kept in memory when this binary may not write the user's files.
    pub settings: Option<settings::SettingsUi>,
    host: Rc<dyn settings::SettingsHost>,
    settings_mem: Option<serde_json::Map<String, serde_json::Value>>,
    applied_appearance: Option<(gpui::WindowBackgroundAppearance, crate::window::SystemBackdrop)>,
    /// The accent Windows took for it (the probe's `window_look`).
    applied_accent: Option<u32>,
    /// Game mode as it was when the look was applied (C1002: Sobrio follows it).
    look_gaming: bool,
    /// The first-run guide (α7 P10).
    pub welcome: Option<welcome::Welcome>,
    /// Imágenes (α7 P4–P6): the grid, its filters, the selection, the viewer.
    pub ph: photos::PhotoState,
    /// Development Performance Telemetry (`bakin_core::perf`, off by default): what it times.
    perf: perf::Watch,
    _subs: Vec<Subscription>,
}

impl HasBackdrop for MainWindow {
    fn backdrop(&mut self) -> &mut Backdrop {
        &mut self.backdrop
    }
}

impl MainWindow {
    pub fn new(library: Rc<dyn Library>, status: Rc<dyn Status>, prefs: Rc<dyn Prefs>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let view = prefs.get(prefs::VIEW).and_then(|v| View::parse(&v)).filter(|v| v.is_library()).unwrap_or(View::Music);
        // the view it opened on (a 0.24 user's, from ui-state.json) and the version it says (C530, C531)
        #[cfg(feature = "probe")]
        crate::probe::publish("main", serde_json::json!({ "log": Vec::<String>::new(), "view": view.value(), "version": status.version().to_string() }));
        let extra_tabs = prefs::parse_tabs(prefs.get(prefs::TABS).as_deref());
        let side_collapsed = prefs.get(prefs::SIDE).as_deref() == Some("collapsed");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(if view == View::Photos { crate::main_window::t("Buscar en Imágenes") } else { crate::main_window::t("Buscar en Música") }));
        let mut subs = vec![cx.subscribe_in(&search, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if let InputEvent::Change = ev {
                this.search_changed(window, cx);
            }
        })];
        // Ctrl B / K / F / D and Esc before anything focused sees them (the search box binds
        // some of these keys itself): this window's keys only
        let me = cx.entity().downgrade();
        let wid = window.window_handle().window_id();
        subs.push(cx.intercept_keystrokes(move |e: &KeystrokeEvent, window, cx| {
            if window.window_handle().window_id() != wid {
                return;
            }
            registry::note_input();
            let _slow = bakin_core::perf::action("key");
            let ks = e.keystroke.clone();
            let handled = me.update(cx, |this, cx| this.key(&ks.key, ks.modifiers, window, cx)).unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        }));
        // remember the window's place (written by the prefs' own debounce)
        subs.push(cx.observe_window_bounds(window, |this, window, _| {
            this.prefs.set(prefs::WINDOW, &chrome::placement(window).encode());
        }));
        subs.push(cx.on_app_quit(|this, _| {
            this.prefs.flush();
            async {}
        }));
        // the ✕ (`syncKeepAlive`, PLAN-1.0 U8): Configuración › General › «Al cerrar la ventana»
        // (QA C1011): to the tray, to the tray only while music plays, or Bakin ends
        {
            let me = cx.entity().downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                // a monitor rotating its wallpaper also keeps Bakin in the tray (β part 2, C391)
                let rotating = crate::system::info("rotation", cx).is_some_and(|r| {
                    r.get("paused").and_then(|p| p.as_bool()) != Some(true) && r.get("monitors").and_then(|m| m.as_array()).is_some_and(|m| m.iter().any(|x| x.get("on").and_then(|o| o.as_bool()) == Some(true)))
                });
                let tray = crate::system::has_tray(cx);
                let (choice, playing) = me.update(cx, |m, _| (m.close_choice(), m.mus.play.playing)).unwrap_or((music_more::CloseChoice::Tray, false));
                match music_more::on_close(choice, playing, rotating, tray) {
                    music_more::OnClose::Tray => {
                        // β B2: the tray holds Bakin now; the window hides (and gives its images back)
                        crate::shell::close_to_tray(window, cx);
                        let _ = me.update(cx, |m, _| m.did(format!("cerrar: a la bandeja ({})", choice.key())));
                        false
                    }
                    music_more::OnClose::Minimize => {
                        window.minimize_window();
                        let _ = me.update(cx, |m, _| m.did(format!("cerrar: minimizada ({})", choice.key())));
                        false
                    }
                    music_more::OnClose::Quit => {
                        let _ = me.update(cx, |m, _| {
                            m.prefs.flush();
                            m.did(format!("cerrar: Bakin termina ({})", choice.key()));
                        });
                        // Bakin ends the way «Salir de Bakin» does (the window's place and the
                        // music saved, the tray icon gone, an update «al salir»), never by Windows
                        // destroying the window under GPUI first: that left GPUI's own clean-up
                        // working on a dead window («Invalid window handle», QA C1012). Without
                        // the system layer (the gallery, layer-1 tests) the window just closes.
                        crate::system::call("quit", serde_json::json!({}), cx).is_err()
                    }
                }
            });
        }
        let backdrop = Backdrop::with_settle(BACKDROP_SETTLE_MS);
        let compact = prefs.get(music::PREF_COMPACT).as_deref() == Some("1");
        let skip = prefs.get(music::PREF_SKIP).and_then(|v| v.parse().ok()).unwrap_or(10);
        let ph = photos::PhotoState::new(prefs.as_ref());
        let mut me = MainWindow {
            library,
            status,
            prefs,
            view,
            extra_tabs,
            tabs_menu: false,
            side_collapsed,
            mixes_all: false,
            drawer_open: false,
            last_narrow: None,
            music: SpaceState::start(true),
            photos: SpaceState::start(false),
            search,
            typed: SharedString::default(),
            search_short: false,
            search_room: 0.0,
            search_long_w: 0.0,
            search_task: None,
            pending: None,
            remove: None,
            data_folder: None,
            backdrop,
            focus: None,
            log: Vec::new(),
            mus: MusicState::new(compact, skip),
            playback: Arc::new(SamplePlayback::new()),
            dialog: None,
            dialog_subs: Vec::new(),
            ticker: None,
            dl: Rc::new(FakeDownloads::default()),
            dl_log_open: false,
            dl_follows: None,
            hub: None,
            dlx: Default::default(),
            cv_kind: "image".into(),
            cv_target: "jpg".into(),
            settings: None,
            host: Rc::new(settings::FolderHost(host_dir())),
            settings_mem: None,
            applied_appearance: None,
            applied_accent: None,
            look_gaming: false,
            welcome: None,
            ph,
            perf: perf::Watch::default(),
            _subs: subs,
        };
        me.photos_watch(cx);
        me.set_playback(Arc::new(SamplePlayback::new()), cx);
        me.apply_look(cx);
        me
    }

    /// The player this window drives (the app's `bakin_media` one, or the sample's): its changes
    /// wake the window.
    pub fn set_playback(&mut self, p: Arc<dyn Playback>, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        p.watch(Box::new(move || {
            let _ = tx.unbounded_send(());
        }));
        self.playback = p;
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while rx.next().await.is_some() {
                // a burst of changes is one redraw
                while rx.try_recv().is_ok() {}
                let alive = this.update(cx, |m, cx| {
                    m.music_poll_player(cx);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        self.music_poll_player(cx);
    }

    /// While a song plays, a redraw twice a second for its time (`time` every 500 ms).
    fn keep_ticking(&mut self, cx: &mut Context<Self>) {
        if !self.mus.play.playing || self.ticker.is_some() {
            return;
        }
        self.ticker = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let go = this
                .update(cx, |m, cx| {
                    m.music_poll_player(cx);
                    cx.notify();
                    m.mus.play.playing
                })
                .unwrap_or(false);
            if !go {
                let _ = this.update(cx, |m, _| m.ticker = None);
                break;
            }
        }));
    }

    pub fn backdrop_state(&self) -> &Backdrop {
        &self.backdrop
    }

    /// The song's cover changed (`retintBackdrop`): with «Con el color de la portada» on
    /// (`bakin.bg.tint`), the background takes its colour ([`backdrop::cover_tint`]); off, or a
    /// grey cover, the usual one. True when it will be drawn again.
    pub fn set_cover_tint(&mut self, tint: Option<backdrop::Tint>, cx: &mut Context<Self>) -> bool {
        let on = self.prefs.get(prefs::BG_TINT).as_deref() == Some("on");
        let changed = self.backdrop.set_tint(if on { tint } else { None });
        if changed {
            cx.notify();
        }
        changed
    }

    /// The space shown (Descargas and Convertir keep the last library space's state).
    pub fn space(&self) -> &SpaceState {
        if self.view == View::Photos {
            &self.photos
        } else {
            &self.music
        }
    }
    fn space_mut(&mut self) -> &mut SpaceState {
        if self.view == View::Photos {
            &mut self.photos
        } else {
            &mut self.music
        }
    }
    pub fn is_music(&self) -> bool {
        self.view != View::Photos
    }

    fn did(&mut self, what: impl Into<String>) {
        self.log.push(what.into());
        #[cfg(feature = "probe")]
        crate::probe::publish("main", serde_json::json!({ "log": self.log, "view": self.view.value(), "version": self.status.version().to_string() }));
    }

    // ------------------------------------------------------------------ tabs

    /// The tabs shown: Música and Imágenes, the chosen ones, and the open view's own while it's
    /// open (`syncTabs`).
    pub fn shown_tabs(&self) -> Vec<View> {
        let mut out = vec![View::Music, View::Photos];
        for v in [View::Downloads, View::Convert] {
            if self.extra_tabs.contains(&v.value()) || self.view == v {
                out.push(v);
            }
        }
        out
    }

    pub fn set_view(&mut self, v: View, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("view.switch");
        if v == self.view {
            return;
        }
        let was_library = self.view.is_library();
        self.view = v;
        if v.is_library() {
            self.prefs.set(prefs::VIEW, v.value());
            // the box shows this space's search
            let q = self.space().q.clone();
            let placeholder = self.search_placeholder();
            self.typed = q.clone();
            self.search.update(cx, |s, cx| {
                s.set_value(q.to_string(), window, cx);
                s.set_placeholder(placeholder, window, cx);
            });
        } else if was_library && !self.typed.is_empty() {
            // the box searches the library only
            self.search_task = None;
            self.typed = SharedString::default();
            self.space_mut().q = SharedString::default();
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
        }
        if !v.is_library() {
            // «Buscar en la biblioteca» (C930)
            let p = self.search_placeholder();
            self.search.update(cx, |s, cx| s.set_placeholder(p, window, cx));
        }
        self.did(format!("vista {}", v.value()));
        cx.notify();
    }

    pub fn toggle_tab(&mut self, tab: &str, cx: &mut Context<Self>) {
        let Some(t) = prefs::EXTRA_TABS.iter().find(|t| **t == tab).copied() else { return };
        if self.extra_tabs.contains(&t) {
            self.extra_tabs.retain(|x| *x != t);
        } else {
            self.extra_tabs.push(t);
            self.extra_tabs.sort_by_key(|x| prefs::EXTRA_TABS.iter().position(|y| y == x));
        }
        self.prefs.set(prefs::TABS, &self.extra_tabs.join(","));
        cx.notify();
    }

    // ------------------------------------------------------------------ sidebar

    /// ☰ / Ctrl B: folds the sidebar (wide window) or opens the drawer (narrow).
    pub fn toggle_side(&mut self, window: &Window, cx: &mut Context<Self>) {
        if Layout::for_width(f32::from(window.viewport_size().width)).narrow {
            self.drawer_open = !self.drawer_open;
            self.did(if self.drawer_open { "cajón abierto" } else { "cajón cerrado" });
        } else {
            self.side_collapsed = !self.side_collapsed;
            self.prefs.set(prefs::SIDE, if self.side_collapsed { "collapsed" } else { "open" });
            self.did(if self.side_collapsed { "lateral plegada" } else { "lateral abierta" });
        }
        cx.notify();
    }

    /// An entry of the sidebar was picked (in the drawer, that closes it).
    pub fn select(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("sidebar.select");
        // Mixes and playlists live in Música; a collection in its space
        if matches!(entry, Entry::Mix(_) | Entry::Playlist(_) | Entry::Child { .. }) && self.view != View::Music {
            self.set_view(View::Music, window, cx);
        }
        self.mus.back = None;
        let home = if self.is_music() { "songs" } else { "all" };
        let space = self.space_mut();
        // a collection clicked again: deselected (`selectCollection(null)`)
        space.entry = match (&space.entry, &entry) {
            (Entry::Collection(a), Entry::Collection(b)) if a == b => Entry::View(home),
            _ => entry,
        };
        self.drawer_open = false;
        self.did(format!("entrada {:?}", self.space().entry));
        cx.notify();
    }

    pub fn toggle_tag(&mut self, tag: SharedString, cx: &mut Context<Self>) {
        let s = &mut self.photos;
        if let Some(i) = s.tags.iter().position(|t| *t == tag) {
            s.tags.remove(i);
        } else {
            s.tags.push(tag);
            // in Eliminadas, a tag goes back to «Todo»
            if s.entry == Entry::View("deleted") {
                s.entry = Entry::View("all");
            }
        }
        cx.notify();
    }

    pub fn ask_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remove = self.library.collections().into_iter().find(|c| c.id.as_ref() == id);
        cx.notify();
    }

    pub fn confirm_remove(&mut self, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("library.remove_folder");
        if let Some(c) = self.remove.take() {
            if self.library.remove_folder(&c.id).is_ok() {
                for (s, home) in [(&mut self.music, "songs"), (&mut self.photos, "all")] {
                    if s.entry == Entry::Collection(c.id.clone()) {
                        s.entry = Entry::View(home);
                    }
                }
                self.did(format!("carpeta quitada {}", c.id));
            }
        }
        cx.notify();
    }

    /// «+» of Carpetas: Windows' folder dialog (`Agregar una carpeta a la biblioteca`).
    pub fn add_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(crate::main_window::t("Agregar una carpeta a la biblioteca").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                if let Some(p) = paths.into_iter().next() {
                    let _ = this.update(cx, |m, cx| m.folder_added(&p, cx));
                }
            }
        })
        .detach();
    }

    /// A folder came back from the dialog.
    pub fn folder_added(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let work = bakin_core::perf::span("work", "library.import_folder");
        let added = self.library.add_folder(path, !self.is_music());
        work.end(&[("ok", added.is_ok() as u8 as f64)]);
        match added {
            Ok(id) => {
                self.space_mut().entry = Entry::Collection(id);
                self.show_toast(crate::main_window::t("Carpeta agregada a la biblioteca."), cx);
            }
            Err(e) => self.show_toast(e, cx),
        }
    }

    // ------------------------------------------------------------------ search

    pub fn search_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.search.read(cx).value();
        if value == self.typed {
            return;
        }
        let before = std::mem::replace(&mut self.typed, value.clone());
        self.perf.typed_at = Some(std::time::Instant::now());
        // a link pasted (or typed whole) into an empty box opens «Descargar» on «Un enlace»
        if before.is_empty() && is_link(&value) {
            self.typed = SharedString::default();
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.open_pending(Pending::Hub { section: "link".into(), text: Some(value.trim().to_string().into()) }, cx);
            return;
        }
        // typing from Descargas or Convertir goes back to the library (C33)
        if !self.view.is_library() {
            let back = View::parse(&self.prefs.get(prefs::VIEW).unwrap_or_default()).filter(|v| v.is_library()).unwrap_or(View::Music);
            self.view = back;
            let p = self.search_placeholder();
            self.search.update(cx, |s, cx| s.set_placeholder(p, window, cx));
        }
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(SEARCH_DEBOUNCE_MS)).await;
            let _ = this.update(cx, |m, cx| {
                m.space_mut().q = m.typed.trim().to_string().into();
                m.perf_search_applied();
                m.did(format!("buscar «{}»", m.space().q));
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }

    // ------------------------------------------------------------------ dialogs

    /// Where downloads and conversions come from (the app's queue): its changes wake the window.
    pub fn set_downloads(&mut self, dl: Rc<dyn Downloads>, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        dl.watch(Box::new(move || {
            let _ = tx.unbounded_send(());
        }));
        self.dlx.finished_seen = dl.snapshot().finished.map(|f| f.seq).unwrap_or(0);
        self.dl = dl;
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while rx.next().await.is_some() {
                while rx.try_recv().is_ok() {}
                // a burst of progress is one redraw, at most ~8 a second
                cx.background_executor().timer(Duration::from_millis(120)).await;
                while rx.try_recv().is_ok() {}
                if this
                    .update(cx, |m, cx| {
                        m.job_finished_toast(cx);
                        cx.notify()
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn open_pending(&mut self, p: Pending, cx: &mut Context<Self>) {
        if p == Pending::Settings {
            self.open_settings(None, cx);
            return;
        }
        if let Pending::Hub { section, text } = &p {
            let (section, text) = (section.clone(), text.clone());
            self.pending = Some(p);
            self.open_hub(section, text, cx);
            return;
        }
        self.did(format!("abre {}", p.title()));
        self.pending = Some(p);
        self.tabs_menu = false;
        cx.notify();
    }

    /// «Descargar» (the button): the last section used (`bakin.hub`, default `catalog`).
    pub fn open_download(&mut self, cx: &mut Context<Self>) {
        let section = self.prefs.get(prefs::HUB).unwrap_or_else(|| "catalog".into());
        self.open_pending(Pending::Hub { section: section.into(), text: None }, cx);
    }

    pub fn dialog_open(&self) -> bool {
        self.pending.is_some() || self.remove.is_some() || self.dialog.is_some() || self.data_folder.is_some() || self.welcome.is_some() || self.photos_modal()
    }

    /// A toast, in the one stack every toast shares (`.gm-toasts`: three at most, the newest
    /// last). B13: these used to be a second, single toast drawn over the stack's.
    pub fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast(text, None, cx);
    }

    // ------------------------------------------------------------------ keys

    /// The window's keys (`wireSkeleton`'s keydown). True when handled.
    pub fn key(&mut self, key: &str, m: gpui::Modifiers, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Imágenes: the viewer's keys, and Ctrl+A / Supr / Esc in the grid
        if self.photos_key(key, m, window, cx) {
            return true;
        }
        if key == "escape" && !m.modified() {
            // Configuración and the guide close with Esc even when the focus left them
            if self.settings_escape(window, cx) {
                return true;
            }
            if self.drawer_open && !self.dialog_open() {
                self.drawer_open = false;
                self.did("cajón cerrado");
                cx.notify();
                return true;
            }
            // the search box: Esc empties it (a `type=search` input)
            let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
            if focused && !self.typed.is_empty() && !self.dialog_open() {
                self.search.update(cx, |s, cx| s.set_value("", window, cx));
                self.typed = SharedString::default();
                self.search_task = None;
                self.space_mut().q = SharedString::default();
                cx.notify();
                return true;
            }
            return self.music_key(key, m, window, cx);
        }
        if self.music_key(key, m, window, cx) {
            return true;
        }
        if !m.control || m.alt || m.platform || m.shift || self.dialog_open() {
            return false;
        }
        match key {
            "b" => self.toggle_side(window, cx),
            "k" | "f" => self.focus_search(window, cx),
            // Ctrl D: the link section (`openLinkDialog`)
            "d" => self.open_pending(Pending::Hub { section: "link".into(), text: None }, cx),
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------------ counts and titles

    /// Cola's number: the songs from the one playing on (the web's `mc-queue`).
    pub fn queue_left(&self) -> usize {
        let p = &self.mus.play;
        p.count.saturating_sub(p.pos)
    }

    /// The sidebar's number for the current entry (None: the entry shows none).
    pub fn side_count(&self) -> Option<usize> {
        let mo = self.library.music();
        let po = self.library.photos();
        let n = match &self.space().entry {
            Entry::View(v) if self.is_music() => match *v {
                "queue" => self.queue_left(),
                "songs" => mo.songs,
                "favorites" => mo.favorites,
                "artists" => mo.artists,
                "albums" => mo.albums,
                "top" => mo.played,
                "recent" => mo.recent,
                "added" => mo.songs,
                "never" => mo.never,
                "deleted" => mo.deleted,
                _ => 0,
            },
            Entry::View(v) => match *v {
                "favorites" => po.favorites,
                "deleted" => po.deleted,
                _ => po.all,
            },
            Entry::Mix(id) => self.library.mixes().iter().find(|x| x.id == *id).map(|x| x.count).unwrap_or(0),
            Entry::Playlist(id) => self.library.playlists().iter().find(|x| x.id == *id).map(|x| x.count).unwrap_or(0),
            Entry::Collection(id) => self.library.collections().iter().find(|x| x.id == *id).map(|x| x.count).unwrap_or(0),
            Entry::Child { .. } => 0,
        };
        // `MUSIC.favorites || ''`: a zero shows nothing, but Todo, Artistas, Álbumes and «Nunca
        // escuchadas» show theirs even at 0 (the sidebar's «0» hides the title's count, B13)
        // Imágenes' sidebar shows every view's number, a zero too (Favoritas 0, Eliminadas 0): an
        // empty Eliminadas said «0 archivos» beside its title (B13 final, C842)
        let always = match &self.space().entry {
            Entry::View("songs" | "artists" | "albums" | "never") => self.is_music(),
            Entry::View(_) => !self.is_music(),
            _ => false,
        };
        (n > 0 || always).then_some(n)
    }

    /// Whether the sidebar shows its numbers right now (not folded, not a closed drawer).
    pub fn side_seen(&self, layout: Layout) -> bool {
        self.view.is_library() && if layout.narrow { self.drawer_open } else { !self.side_collapsed }
    }

    /// `libTitle()`.
    pub fn title(&self) -> SharedString {
        match self.view {
            View::Downloads | View::Convert => return t(self.view.text()),
            _ => {}
        }
        let s = self.space();
        if s.entry == Entry::View("deleted") {
            return crate::main_window::t("Eliminadas").into();
        }
        if !s.q.is_empty() {
            return bakin_core::i18n::tr_vars("Resultados de «{q}»", &[("q", &s.q)]).into();
        }
        let name: SharedString = match &s.entry {
            Entry::View("queue") if self.is_music() => self.queue_title(),
            Entry::Child { name, .. } => name.clone(),
            Entry::View(v) if self.is_music() => MUSIC_VIEWS.iter().find(|(k, _)| k == v).map(|(_, n)| t(n)).unwrap_or_else(|| t("Todo")),
            Entry::View(v) => PHOTO_SCOPES.iter().find(|(k, _)| k == v).map(|(_, n)| t(n)).unwrap_or_else(|| t("Todo")),
            Entry::Mix(id) => self.library.mixes().into_iter().find(|x| x.id == *id).map(|x| x.name).unwrap_or_default(),
            Entry::Playlist(id) => self.library.playlists().into_iter().find(|x| x.id == *id).map(|x| x.name).unwrap_or_default(),
            Entry::Collection(id) => self.library.collections().into_iter().find(|x| x.id == *id).map(|x| x.name).unwrap_or_default(),
        };
        if !self.is_music() && !s.tags.is_empty() {
            let tags: Vec<String> = s.tags.iter().map(|t| format!("#{t}")).collect();
            return format!("{name} · {}", tags.join(" ")).into();
        }
        name
    }

    /// The list's count beside the title (`#lib-count`). Música: always, like the web shows
    /// «5187 temas» next to «Todo» (QA C890, the user's OK; the web's `showCount` hides it when
    /// the sidebar has the number, but its list loads before the sidebar's numbers, so «Todo»
    /// kept it). Imágenes: only when the sidebar isn't already showing that number (PAR §4.1).
    pub fn count_text(&self, layout: Layout) -> Option<SharedString> {
        if !self.view.is_library() {
            return None;
        }
        let s = self.space();
        // (`L.lowq` too: «Baja calidad» on, the title says how many)
        let filtered = !s.q.is_empty() || !s.tags.is_empty() || (!self.is_music() && self.ph.filters.active() > 0) || (self.is_music() && self.mus.low_quality);
        let side_number = self.side_count();
        if !self.is_music() && !filtered && side_number.is_some() && self.side_seen(layout) {
            return None;
        }
        if s.entry == Entry::View("stats") {
            return None;
        }
        let music = self.is_music();
        let mut n = side_number.unwrap_or(0);
        if music && self.mus.loaded.is_some() {
            // the list on screen (U5): what it really holds
            // the cards of named artists or albums: the sidebar's number, without the «Sin
            // artista» / «Sin álbum» card (C919); Eliminadas, the songs it lists (C916)
            n = match self.music_kind() {
                music::Kind::Groups => self.mus.groups.iter().filter(|g| !g.name.is_empty()).count(),
                music::Kind::Deleted => self.mus.trash.len(),
                _ => self.mus.tracks.len(),
            };
        } else if !music && self.ph.loaded.is_some() && s.entry != Entry::View("deleted") {
            // Imágenes (α7 P4): what the grid really holds
            n = self.ph.items.len();
        } else if !music && s.entry == Entry::View("deleted") && self.ph.loaded.is_some() {
            n = self.ph.trash.len();
        }
        Some(match &s.entry {
            Entry::View("artists") if music => format!("{n} {}", t("artistas")).into(),
            Entry::View("albums") if music => format!("{n} {}", t("álbumes")).into(),
            Entry::View("queue") if music => plural(n, "tema", "temas"),
            Entry::View("deleted") => plural(n, "archivo", "archivos"),
            _ if music => plural(n, "tema", "temas"),
            _ => plural(n, "archivo", "archivos"),
        })
    }
}

/// The data folder the window's settings read and write until the app hands it its own host: the
/// real one, except in a test binary without `BAKIN_HOME`, which gets a folder of its own in the
/// temp folder (QA C910: the GUI tests used to read and write the user's real settings).
fn host_dir() -> std::path::PathBuf {
    if bakin_core::paths::in_test_build() && bakin_core::paths::test_home().is_none() {
        let d = std::env::temp_dir().join(format!("bakin-ui-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    bakin_core::paths::data_dir()
}

/// Windows' folder picker, or — in a test copy (`BAKIN_HOME`) with `BAKIN_FAKE_PICK` — that path
/// at once: the smoke never gets a system dialog that would take the foreground.
pub fn pick_folder(prompt: impl Into<String>, cx: &mut gpui::App) -> futures::future::BoxFuture<'static, Option<std::path::PathBuf>> {
    use futures::FutureExt as _;
    if std::env::var_os("BAKIN_HOME").is_some() {
        if let Some(p) = std::env::var_os("BAKIN_FAKE_PICK") {
            return futures::future::ready(Some(std::path::PathBuf::from(p))).boxed();
        }
    }
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(prompt.into().into()) });
    async move { rx.await.ok().and_then(|r| r.ok()).flatten().and_then(|v| v.into_iter().next()) }.boxed()
}

/// A text in the interface's language (`bakin_core::i18n::tr`, the web's own table).
pub fn t(es: &str) -> SharedString {
    bakin_core::i18n::tr(es).into_owned().into()
}

fn plural(n: usize, one: &str, many: &str) -> SharedString {
    // `tn('{n} tema', '{n} temas', n)`: the web's own keys
    bakin_core::i18n::tn(&format!("{{n}} {one}"), &format!("{{n}} {many}"), n as i64, &[]).into()
}

/// What `classifyMany` takes as a link: a whole http(s) URL, nothing else around it.
pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with("https://") || t.starts_with("http://")) && t.len() > 10 && !t.contains(char::is_whitespace)
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        registry::begin_frame(window);
        self.perf_before_render();
        self.sync_window_look(window, cx);
        self.backdrop.ensure(window, cx);        if let Some(cache) = cx.try_global::<crate::images::SharedCache>().map(|c| c.0.clone()) {
            cache.update(cx, |c, cx| c.begin_frame(window, cx));
        }
        let layout = Layout::for_width(f32::from(window.viewport_size().width));
        self.music_sync(window, cx);
        self.keep_ticking(cx);
        // crossing 900 px closes the drawer (`narrow.addEventListener('change')`)
        if self.last_narrow.is_some_and(|n| n != layout.narrow) {
            self.drawer_open = false;
        }
        self.last_narrow = Some(layout.narrow);

        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        if window.focused(cx).is_none() {
            let first = focus.clone();
            window.defer(cx, move |w, cx| {
                if w.focused(cx).is_none() {
                    first.focus(w, cx);
                }
            });
        }

        // the background, and the old one under it while a new one fades in; a see-through
        // window (Apariencia) paints less of it
        let fading = self.backdrop.fading();
        let look = crate::look::current(cx);
        let fill = look.map(|l| l.fill_alpha()).unwrap_or(1.0);
        let base_rgb = look.map(|l| l.base()).unwrap_or(tokens::C_BASE);
        let base = if fill < 1.0 { (base_rgb & 0xffffff00) | ((fill * 255.0).round() as u32) } else { base_rgb };
        let mut root = div()
            .id("bakin-main")
            .track_focus(&focus)
            .on_action(cx.listener(|m, _: &data_folder::OpenDataFolder, _, cx| m.open_data_folder(cx)))
            .relative()
            .when(cfg!(feature = "probe"), |d| {
                // B13's capture of the toasts (QA C700): three in the stack, the last with an action
                d.on_action(cx.listener(|m, _: &data_folder::ProbeToasts, _, cx| {
                    m.show_toast("Copia guardada: C:\\Bakin\\copia.zip", cx);
                    m.show_toast("Aleatorio: por álbum.", cx);
                    m.toast("Se borró la lista.", Some(("Deshacer", music::ToastAction::UndoTags)), cx);
                }))
            })
            .size_full()
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .bg(color(base));
        // while a new one fades in, the two together cover exactly the look's fill (QA C1015: the
        // old one used to be whole, so a see-through look went opaque for the fade)
        let (old_op, new_op) = match &fading {
            Some((_, t)) => backdrop::fade_opacities(fill, crate::motion::ease_out(*t)),
            None => (0.0, fill),
        };
        if let Some((old, _)) = &fading {
            let old = old.clone();
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .when(old_op < 1.0, |d| d.opacity(old_op))
                    .child(canvas(|_, _, _| {}, move |_, _, w, _| backdrop::paint_images(&old, w)).size_full()),
            );
        }
        root = root.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(new_op < 1.0, |d| d.opacity(new_op))
                .child(canvas(|_, _, _| {}, |_, _, w, _| backdrop::paint_background(w)).size_full()),
        );
        self.note_ground(fill, fading.is_some(), backdrop::covered(old_op, new_op));

        let top = self.render_topbar(layout, window, cx);
        let body = self.render_body(layout, window, cx);
        let player = self.render_player(layout.narrow, cx);
        root = root.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .px(px(PAD))
                .child(top)
                .child(body)
                .children(player),
        );
        // the drawer over everything (`.sidebar` fixed, z 20), a click outside closes it
        if layout.narrow && self.drawer_open && (self.view.is_library() || matches!(self.view, View::Downloads | View::Convert)) {
            root = root.child(
                div()
                    .id("drawer-dim")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.drawer_open = false;
                        cx.notify();
                    })),
            );
            let w = (layout.width * 0.86).min(300.0);
            let side = match self.view {
                View::Downloads => self.render_dl_side(window, cx),
                View::Convert => self.render_cv_side(window, cx),
                _ => self.render_side(layout, window, cx),
            };
            root = root.child(
                div()
                    .id("drawer")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(px(w))
                    .p(px(PAD))
                    .bg(color(tokens::C_BASE_2))
                    .shadow(vec![gpui::BoxShadow {
                        color: color(tokens::C_SHADE_3),
                        offset: gpui::point(px(8.), px(0.)),
                        blur_radius: px(32.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .occlude()
                    .child(side),
            );
        }
        for el in self.render_photo_overlays(window, cx) {
            root = root.child(el);
        }
        if let Some(menu) = self.render_music_menu(window, cx) {
            root = root.child(menu);
        }
        if let Some(d) = self.render_music_dialog(window, cx) {
            root = root.child(d);
        }
        if let Some(p) = self.pending.clone() {
            if matches!(p, Pending::Hub { .. }) {
                if let Some(h) = self.render_hub(window, cx) {
                    root = root.child(h);
                }
            } else if p == Pending::Settings {
                if let Some(d) = self.render_settings(window, cx) {
                    root = root.child(d);
                }
                // Presets and Herramientas open over Configuración, as the web's dialogs (B13)
                if self.hub.is_some() {
                    if let Some(h) = self.render_hub(window, cx) {
                        root = root.child(h);
                    }
                }
            } else {
                root = root.child(self.render_pending(p, window, cx));
            }
        }
        if let Some(c) = self.remove.clone() {
            root = root.child(self.render_remove(c, cx));
        }
        if let Some(d) = self.render_data_folder(cx) {
            root = root.child(d);
        }
        if let Some(w) = self.render_welcome(window, cx) {
            root = root.child(w);
        }
        if let Some(ts) = self.render_music_toasts(cx) {
            root = root.child(ts);
        }
        // the probe reads what this frame shows
        self.music_publish();
        // painted last: the frame's work time ends here (`scroll_frame_p95_ms`, the probe's /metrics)
        self.perf_after_render();
        root.child(registry::frame_end("main"))
    }
}

impl MainWindow {
    /// Row 2: the sidebar column (wide windows) and the content.
    fn render_body(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div().flex().flex_row().flex_1().min_h(px(0.)).gap(px(GAP));
        if !layout.narrow && self.view.is_library() {
            row = row.child(self.render_side(layout, window, cx));
        }
        let mut heading = div()
            .flex()
            .items_baseline()
            .gap(px(tokens::SP_12))
            .min_w(px(0.))
            .child(
                div()
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(px(tokens::FS_16))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(Label::new("lib-title", self.title()).size(tokens::FS_16).weight(gpui::FontWeight::SEMIBOLD)),
            );
        if let Some(n) = self.count_text(layout) {
            heading = heading.child(div().flex_none().child(Label::new("lib-count", n).muted().size(tokens::FS_12)));
        }
        if self.view == View::Music {
            // Música (U5–U9): the card fills the column and its list scrolls inside it
            let card = self.render_music_card(layout, heading.into_any_element(), window, cx);
            // the web's column scrollbar: right of the card, in its own column, while the list
            // is longer than the card (B13)
            let list = match self.music_kind() {
                music::Kind::Songs | music::Kind::Queue => Some(self.mus.list.clone()),
                music::Kind::Groups => Some(self.mus.group_list.clone()),
                _ => None,
            };
            let bar = list.clone().filter(crate::components::ListScrollbar::shows);
            // the list learns its height while painting: draw again when the bar's need changed
            let drawn = bar.is_some();
            let recheck = gpui::canvas(|_, _, _| {}, move |_, _, w, _| {
                if list.as_ref().is_some_and(|l| crate::components::ListScrollbar::shows(l) != drawn) {
                    w.refresh();
                }
            })
            .absolute()
            .size_0();
            let content = div()
                .id("content")
                .flex()
                .flex_row()
                .flex_1()
                .min_w(px(0.))
                .min_h(px(0.))
                .pt(px(tokens::SP_4))
                .px(px(tokens::SP_4))
                .pb(px(PAD))
                .mx(px(-4.))
                .when(bar.is_some(), |d| d.pr(px(0.)))
                .child(div().flex().flex_col().flex_1().min_w(px(0.)).min_h(px(0.)).child(card))
                .child(recheck)
                .when_some(bar, |d, l| d.child(div().ml(px(tokens::SP_4)).mt(px(-tokens::SP_4)).mb(px(-PAD)).child(crate::components::ListScrollbar::new("content-bar", l))));
            row = row.child(content);
            if let Some(l) = self.render_lyrics(window, cx) {
                row = row.child(div().pt(px(tokens::SP_4)).pb(px(PAD)).flex().child(l));
            }
            return row.into_any_element();
        }
        if self.view == View::Photos {
            let card = self.render_photos_card(layout, heading.into_any_element(), window, cx);
            let content = div().id("content").flex().flex_col().flex_1().min_w(px(0.)).min_h(px(0.)).pt(px(tokens::SP_4)).px(px(tokens::SP_4)).pb(px(PAD)).mx(px(-4.)).child(card);
            return row.child(content).into_any_element();
        }
        if matches!(self.view, View::Downloads | View::Convert) {
            // their own sidebar (`#side-downloads`, `#side-convert`), a drawer when narrow (B13)
            if !layout.narrow {
                let side = if self.view == View::Downloads { self.render_dl_side(window, cx) } else { self.render_cv_side(window, cx) };
                row = row.child(side);
            }
            let card = if self.view == View::Downloads { self.render_downloads(layout, window, cx) } else { self.render_convert(layout, window, cx) };
            let content = div().id("content").flex().flex_col().flex_1().min_w(px(0.)).min_h(px(0.)).overflow_y_scroll().pt(px(tokens::SP_4)).px(px(tokens::SP_4)).pb(px(PAD)).mx(px(-4.)).child(card);
            return row.child(content).into_any_element();
        }
        // `.content`: scrolls on its own, 4 px around for the cards' lift, 10 below
        let content = div()
            .id("content")
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_y_scroll()
            .pt(px(tokens::SP_4))
            .px(px(tokens::SP_4))
            .pb(px(PAD))
            .mx(px(-4.))
            .child(
                Surface::new("lib-card")
                    .radius(28.0)
                    .padding(tokens::SP_16)
                    .flex_1()
                    .child(div().flex().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.)).child(heading)),
            );
        row.child(content).into_any_element()
    }

    fn render_pending(&mut self, p: Pending, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(d) = self.render_p10(&p, window, cx) {
            return d;
        }
        let close = cx.entity();
        let cancel = cx.entity();
        let mut d = Dialog::new("dlg-pending", p.title()).body(crate::main_window::t("Esta parte llega en una etapa próxima de la 1.0."));
        if let Pending::Hub { text: Some(t), .. } = &p {
            d = d.body(Label::new("dlg-pending-link", format!("Enlace: {t}")).muted());
        }
        d.button(Button::new("dlg-pending-close", 1, crate::main_window::t("Cerrar")).primary(true).on_click(move |_, _, cx| {
            close.update(cx, |m, cx| {
                m.pending = None;
                cx.notify();
            })
        }))
        .on_cancel(move |_, cx| {
            cancel.update(cx, |m, cx| {
                m.pending = None;
                cx.notify();
            })
        })
        .into_any_element()
    }

    fn render_remove(&mut self, c: Collection, cx: &mut Context<Self>) -> AnyElement {
        let ok = cx.entity();
        let cancel = cx.entity();
        let cancel2 = cx.entity();
        Dialog::new("dlg-remove-folder", crate::main_window::t("¿Quitar esta carpeta de la biblioteca?"))
            .body(Label::new("dlg-remove-text", format!("{} ({})", c.name, c.path)))
            .body(
                Label::new(
                    "dlg-remove-hint",
                    crate::main_window::t("Sus archivos no se tocan: solo deja de mostrarse en Bakin (sus favoritas y tags se conservan si la vuelves a agregar)."),
                )
                .muted()
                .size(tokens::FS_12),
            )
            .button(Button::new("dlg-remove-cancel", 1, crate::main_window::t("Cancelar")).on_click(move |_, _, cx| {
                cancel.update(cx, |m, cx| {
                    m.remove = None;
                    cx.notify();
                })
            }))
            .button(Button::new("dlg-remove-ok", 2, crate::main_window::t("Quitar")).primary(true).on_click(move |_, _, cx| ok.update(cx, |m, cx| m.confirm_remove(cx))))
            .on_cancel(move |_, cx| {
                cancel2.update(cx, |m, cx| {
                    m.remove = None;
                    cx.notify();
                })
            })
            .into_any_element()
    }
}

/// Everything the main window needs, opened the Bakin way: hidden from the foreground (shown
/// without activating), where it was last time (maximized without activating, too), with the
/// DWM border. Returns the window and the view.
pub fn open(
    library: Rc<dyn Library>,
    status: Rc<dyn Status>,
    prefs: Rc<dyn Prefs>,
    playback: Option<Arc<dyn Playback>>,
    size: Option<(f32, f32)>,
    at: Option<(f32, f32)>,
    cx: &mut App,
) -> gpui::Result<(gpui::AnyWindowHandle, Entity<MainWindow>)> {
    let saved = prefs.get(prefs::WINDOW).and_then(|s| prefs::Placement::decode(&s));
    let (bounds, maximized) = chrome::initial_bounds(saved, size, at, cx);
    let mut options = crate::window::options(bounds, "Bakin");
    options.display_id = cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id());
    let mut view = None;
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let v = cx.new(|cx| {
            let mut m = MainWindow::new(library, status, prefs, window, cx);
            if let Some(p) = playback {
                m.set_playback(p, cx);
            }
            m
        });
        view = Some(v.clone());
        v
    })?;
    let _ = handle.update(cx, |_, window, cx| {
        crate::window::clear_kit_root(window, cx);
        crate::window::quiet_border(window);
        if maximized {
            chrome::maximize_quietly(window);
        }
    });
    Ok((handle, view.expect("the view was built")))
}
