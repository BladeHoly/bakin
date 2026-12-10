//! `bakin --gallery bakin`: every Bakin piece with sample data, live (click, keys, menus), and
//! `bakin --piece <name>`: one piece in a fixed state on the flat window colour (once the native
//! half of the comparison with the web; B3 removed the web and its reference pages).
//!
//! The owner of every piece's state is [`BakinGallery`]; what the user did lands in `log` (the
//! layer-1 tests read it).

use std::collections::HashSet;

use gpui::{div, prelude::*, px, Context, IntoElement, Pixels, Point, Render, SharedString, Window};

use super::color_dots::ColorFilter;
use super::context_menu::ContextMenu;
use crate::components::MenuItem;
use super::crop_box::CropBox;
use super::download_row::{DownloadAction, DownloadRow, Tone};
use super::eq::Equalizer;
use super::hotkey::{HotkeyRecorder, Recorded};
use super::list_header::{ListHeader, SortColumn, SortOrder};
use super::lyrics::{line_at, LyricsPanel};
use super::music_row::{Columns, MusicRow};
use super::photo_tile::PhotoTile;
use crate::components::CheckState;
use super::player_bar::{PlayerAction, PlayerBar, Repeat, ShuffleKind};
use super::qr::QrBlock;
use super::sample::{self, Song};
use super::sidebar::{SideItem, SideSection, Sidebar};
use super::split_button::SplitButton;
use super::top_tabs::TopTabs;
use super::{clock, icons};
use crate::components::{ui_font, Label};
use crate::{color, images, registry, tokens};

/// The pieces, by the name `--piece` and the reference pages use.
pub const PIECES: [&str; 15] = [
    "music-row",
    "list-header",
    "photo-tile",
    "player-bar",
    "split-button",
    "sidebar",
    "top-tabs",
    "context-menu",
    "download-row",
    "eq",
    "lyrics",
    "color-dots",
    "crop-box",
    "hotkey",
    "qr",
];

/// The size (logical px) of each piece's comparison window.
pub fn piece_size(name: &str) -> (f32, f32) {
    match name {
        // over 1100 px: the web shows every column of the list only there
        "music-row" => (1180.0, 300.0),
        "list-header" => (1180.0, 170.0),
        "photo-tile" => (640.0, 380.0),
        "player-bar" => (1180.0, 220.0),
        "split-button" => (420.0, 400.0),
        "sidebar" => (400.0, 640.0),
        "top-tabs" => (1180.0, 200.0),
        "context-menu" => (560.0, 380.0),
        "download-row" => (960.0, 280.0),
        "eq" => (560.0, 560.0),
        "lyrics" => (460.0, 400.0),
        "color-dots" => (420.0, 400.0),
        // 58vh ≥ the photo: the web stage caps the picture at 58 % of the window
        "crop-box" => (560.0, 480.0),
        "hotkey" => (620.0, 200.0),
        "qr" => (640.0, 200.0),
        other => super::gallery_more::more_size(other).unwrap_or((600.0, 400.0)),
    }
}

/// A tooltip with the full text (the folded sidebar's names).
pub struct Tip(pub SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(tokens::SP_8))
            .py(px(tokens::SP_4))
            .rounded(px(tokens::R_8))
            .bg(color(tokens::GM_TINT_SOLID))
            .text_color(color(tokens::GM_INK))
            .text_size(px(tokens::FS_12))
            .font(ui_font())
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKind {
    Row,
    Ab,
    Photo,
}

pub struct Hotkey {
    pub name: &'static str,
    pub combo: Option<String>,
    pub conflict: bool,
}

/// The state of every piece (what a screen will own).
pub struct BakinGallery {
    /// `Some(name)`: one piece alone on the flat window colour.
    pub piece: Option<SharedString>,
    /// The fixed sample state of the comparison (hovers drawn, menus open, selecting).
    pub preview: bool,
    pub log: Vec<String>,
    // music list
    pub songs: Vec<Song>,
    pub playing_id: Option<u64>,
    pub selecting: bool,
    pub selected: HashSet<u64>,
    pub compact: bool,
    pub sort: Option<(SortColumn, SortOrder)>,
    // photos
    pub photo_fav: [bool; 4],
    pub photo_selecting: bool,
    pub photo_selected: HashSet<usize>,
    // player
    pub playing: bool,
    pub shuffle: Option<ShuffleKind>,
    pub repeat: Repeat,
    pub fav: bool,
    pub lyrics_open: bool,
    pub timer: Option<SharedString>,
    pub muted: bool,
    pub volume: f32,
    pub position: f32,
    pub ab: Option<(f32, Option<f32>)>,
    // «Aleatorio ⌄»
    pub split_open: bool,
    pub split_kind: ShuffleKind,
    // sidebar
    pub side_folded: bool,
    pub side_current: SharedString,
    // tabs
    pub view: SharedString,
    pub tabs_menu: bool,
    pub show_downloads: bool,
    pub show_convert: bool,
    // context menu
    pub menu: Option<(Point<Pixels>, MenuKind, f32)>,
    // EQ
    pub eq_on: bool,
    pub gains: [i32; 10],
    // colours
    pub color: Option<u32>,
    pub color_open: bool,
    // crop
    pub crop: (f32, f32),
    // hotkeys
    pub hotkeys: Vec<Hotkey>,
    pub recording: Option<usize>,
    pub hotkey_hint: Option<SharedString>,
    // LAN
    pub lan_code: SharedString,
    /// The second batch (gallery_more.rs).
    pub more: super::gallery_more::More,
}

impl Default for BakinGallery {
    fn default() -> Self {
        Self::new(None)
    }
}

impl BakinGallery {
    /// The sample state both the gallery and the comparison start from.
    pub fn new(piece: Option<SharedString>) -> Self {
        let preview = piece.is_some();
        Self {
            piece,
            preview,
            log: Vec::new(),
            songs: (0..6).map(sample::song).collect(),
            playing_id: Some(3),
            selecting: preview,
            selected: if preview { [4u64].into_iter().collect() } else { HashSet::new() },
            compact: false,
            sort: Some((SortColumn::Title, SortOrder::Up)),
            photo_fav: [true, false, false, true],
            photo_selecting: false,
            photo_selected: HashSet::new(),
            playing: true,
            shuffle: Some(ShuffleKind::Smart),
            repeat: Repeat::One,
            fav: true,
            lyrics_open: true,
            timer: Some("Para a las 23:30".into()),
            muted: false,
            volume: 0.8,
            position: 74.0,
            ab: Some((60.0, Some(120.0))),
            split_open: preview,
            split_kind: ShuffleKind::Smart,
            side_folded: false,
            side_current: "side-songs".into(),
            view: "music".into(),
            tabs_menu: preview,
            show_downloads: true,
            show_convert: false,
            menu: None,
            eq_on: true,
            gains: super::eq::PRESETS[1].2,
            color: Some(0x0066cc),
            color_open: preview,
            crop: (0.3, 0.5),
            hotkeys: vec![
                Hotkey { name: "Modo gaming: modo mínimo encima de todo, el mouse pasa a través", combo: Some("ctrl+shift+KeyG".into()), conflict: false },
                Hotkey { name: "Reproducir o pausar", combo: None, conflict: false },
                Hotkey { name: "Tema siguiente", combo: Some("ctrl+alt+ArrowRight".into()), conflict: true },
            ],
            recording: if preview { Some(1) } else { None },
            hotkey_hint: None,
            lan_code: sample::LAN_CODE.into(),
            more: super::gallery_more::More::new(preview),
        }
    }

    fn preview(&self) -> bool {
        self.preview
    }

    /// One piece alone, live: the gallery's starting state (nothing hovered or open), for the
    /// layer-1 tests.
    pub fn live(piece: &str) -> Self {
        let mut g = Self::new(None);
        g.piece = Some(SharedString::from(piece.to_string()));
        g
    }

    pub(crate) fn note(&mut self, s: impl Into<String>, cx: &mut Context<Self>) {
        self.log.push(s.into());
        cx.notify();
    }

    fn duration(&self) -> f32 {
        sample::song(2).duration
    }

    // ------------------------------------------------------------------ pieces
    fn music_rows(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let this = cx.entity();
        let mut list = div().flex().flex_col().gap(px(tokens::SP_2)).w_full();
        for (i, s) in self.songs.iter().enumerate() {
            let id = s.id;
            let compact = self.compact || (self.preview() && i == 5);
            let (t1, t2, t3, t4) = (this.clone(), this.clone(), this.clone(), this.clone());
            let row = MusicRow::new(SharedString::from(format!("row-{id}")), 310 + i as isize, s.clone())
                .playing(self.playing_id == Some(id))
                .selecting(self.selecting)
                .selected(self.selected.contains(&id))
                .compact(compact)
                .hovered(self.preview() && i == 1)
                .columns(Columns::default())
                .on_click(move |e, _, cx| {
                    t1.update(cx, |g, cx| {
                        if g.selecting || e.modifiers().control || e.modifiers().shift {
                            g.selecting = true;
                            if !g.selected.remove(&id) {
                                g.selected.insert(id);
                            }
                            g.note(format!("select {id}"), cx);
                        } else {
                            g.playing_id = Some(id);
                            g.note(format!("play {id}"), cx);
                        }
                    })
                })
                .on_tick(move |_, _, cx| {
                    t2.update(cx, |g, cx| {
                        g.selecting = true;
                        if !g.selected.remove(&id) {
                            g.selected.insert(id);
                        }
                        g.note(format!("tick {id}"), cx);
                    })
                })
                .on_fav(move |v, _, cx| {
                    t3.update(cx, |g, cx| {
                        if let Some(s) = g.songs.iter_mut().find(|s| s.id == id) {
                            s.fav = v;
                        }
                        g.note(format!("fav {id} {v}"), cx);
                    })
                })
                .on_menu(move |p, _, cx| {
                    t4.update(cx, |g, cx| {
                        g.menu = Some((p, MenuKind::Row, 0.0));
                        g.note(format!("menu {id}"), cx);
                    })
                });
            list = list.child(row);
        }
        list.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn header(&self, id: &str, tab: isize, sort: Option<(SortColumn, SortOrder)>, all: CheckState, show: bool, ordered: bool, cx: &mut Context<Self>) -> ListHeader {
        let (a, b) = (cx.entity(), cx.entity());
        ListHeader::new(SharedString::from(id.to_string()), tab)
            .sort(sort)
            .all(all)
            .show_check(show)
            .ordered(ordered)
            .on_sort(move |c, o, _, cx| a.update(cx, |g, cx| {
                g.sort = Some((c, o));
                g.note(format!("sort {c:?} {o:?}"), cx);
            }))
            .on_select_all(move |on, _, cx| b.update(cx, |g, cx| {
                g.selecting = true;
                g.selected = if on { g.songs.iter().map(|s| s.id).collect() } else { HashSet::new() };
                g.note(format!("all {on}"), cx);
            }))
    }

    fn all_state(&self) -> CheckState {
        if self.selected.is_empty() {
            CheckState::Off
        } else if self.selected.len() == self.songs.len() {
            CheckState::On
        } else {
            CheckState::Some
        }
    }

    fn headers(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut col = div().flex().flex_col().gap(px(tokens::SP_16)).w_full();
        col = col.child(self.header("head", 300, self.sort, self.all_state(), self.selecting, false, cx));
        if self.preview() {
            col = col
                .child(self.header("head-b", 320, Some((SortColumn::Added, SortOrder::Down)), CheckState::On, true, false, cx))
                .child(self.header("head-c", 340, None, CheckState::Off, false, true, cx));
        }
        col.into_any_element()
    }

    fn tiles(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let _ = window;
        let names = ["Costa al atardecer", "Ciudad de noche", "Bosque con niebla", "Desierto rojo"];
        let mut grid = div().flex().flex_wrap().gap(px(tokens::SP_12)).w(px(2.0 * 288.0 + tokens::SP_12));
        for i in 0..4 {
            let this = cx.entity();
            let t2 = cx.entity();
            let t3 = cx.entity();
            let selected = self.photo_selected.contains(&i) || (self.preview() && i == 2);
            let selecting = self.photo_selecting || (self.preview() && i == 2);
            let tile = PhotoTile::new(SharedString::from(format!("tile-{i}")), 400 + i as isize, images::sample_key(10 + i), names[i], 288.0)
                .size_label(["3840×2160", "2560×1440", "1920×1080", "5120×2880"][i])
                .fav(self.photo_fav[i])
                .wallpaper(if i == 0 || i == 1 { vec![1] } else if i == 3 { vec![2, 1] } else { vec![] })
                .below_max(i == 3)
                .hovered(self.preview() && i == 1)
                .selecting(selecting)
                .selected(selected)
                .on_click(move |e, _, cx| this.update(cx, |g, cx| {
                    if g.photo_selecting || e.modifiers().control {
                        g.photo_selecting = true;
                        if !g.photo_selected.remove(&i) {
                            g.photo_selected.insert(i);
                        }
                        g.note(format!("tile select {i}"), cx);
                    } else {
                        g.note(format!("tile open {i}"), cx);
                    }
                }))
                .on_tick(move |_, _, cx| t2.update(cx, |g, cx| {
                    g.photo_selecting = true;
                    if !g.photo_selected.remove(&i) {
                        g.photo_selected.insert(i);
                    }
                    g.note(format!("tile tick {i}"), cx);
                }))
                .on_menu(move |p, _, cx| t3.update(cx, |g, cx| {
                    g.menu = Some((p, MenuKind::Photo, 0.0));
                    g.note(format!("tile menu {i}"), cx);
                }));
            grid = grid.child(tile);
        }
        grid.into_any_element()
    }

    fn player(&self, second: bool, cx: &mut Context<Self>) -> gpui::AnyElement {
        let s = sample::song(2);
        let this = cx.entity();
        let dur = self.duration();
        // the second one with a soundtrack's long title and artist list (QA C1032: it ran under
        // the controls)
        let (title, sub): (gpui::SharedString, String) = if second {
            (
                "Mitologías de la avenida que no dijimos (versión extendida del compositor, remasterizada)".into(),
                "Orquesta Paraná, Coro Austral, Banda Sintética, Clara Ríos, Mateo Vidal, Lucía Méndez · Banda sonora original completa, edición de lujo".into(),
            )
        } else {
            (s.title.clone(), format!("{} · {}", s.artist, s.album))
        };
        let bar = PlayerBar::new(if second { "player-b" } else { "player" }, if second { 650 } else { 600 })
            .song(title, sub, s.cover.clone())
            .time(self.position, dur)
            .skip(10)
            .on_action(move |a, _, cx| this.update(cx, |g, cx| g.player_action(a, cx)));
        if second {
            bar.playing(false).shuffle(None).repeat(Repeat::Off).fav(false).muted(true).volume(0.0).ab(Some((40.0, None))).into_any_element()
        } else {
            bar.playing(self.playing)
                .shuffle(self.shuffle)
                .repeat(self.repeat)
                .fav(self.fav)
                .lyrics(self.lyrics_open)
                .timer(self.timer.clone())
                .muted(self.muted)
                .volume(self.volume)
                .ab(self.ab)
                .into_any_element()
        }
    }

    pub fn player_action(&mut self, a: PlayerAction, cx: &mut Context<Self>) {
        let dur = self.duration();
        match a {
            PlayerAction::PlayPause => self.playing = !self.playing,
            PlayerAction::Shuffle => self.shuffle = if self.shuffle.is_some() { None } else { Some(self.split_kind) },
            PlayerAction::Repeat => self.repeat = self.repeat.next(),
            PlayerAction::Fav => self.fav = !self.fav,
            PlayerAction::Lyrics => self.lyrics_open = !self.lyrics_open,
            PlayerAction::Timer => self.timer = if self.timer.is_some() { None } else { Some("Para al terminar el tema".into()) },
            PlayerAction::Mute => self.muted = !self.muted,
            PlayerAction::Volume(v) => self.volume = v,
            PlayerAction::Seek(t) => self.position = t.clamp(0.0, dur),
            PlayerAction::Back => self.position = (self.position - 10.0).max(0.0),
            PlayerAction::Forward => self.position = (self.position + 10.0).min(dur),
            PlayerAction::AbMenu(t, p) => self.menu = Some((p, MenuKind::Ab, t)),
            PlayerAction::ShuffleMenu(_) | PlayerAction::PrevSong | PlayerAction::NextSong | PlayerAction::Queue | PlayerAction::Mini | PlayerAction::Locate => {}
        }
        self.note(format!("player {a:?}"), cx);
    }

    fn split(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (a, b, c, d) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SP_4))
            .child(
                SplitButton::new("shuffle-split", 500, "Aleatorio")
                    .kind(self.split_kind)
                    .open(self.split_open)
                    .on_main(move |_, cx| a.update(cx, |g, cx| {
                        g.shuffle = Some(g.split_kind);
                        g.note("shuffle list", cx)
                    }))
                    .on_more(move |_, cx| b.update(cx, |g, cx| {
                        g.split_open = !g.split_open;
                        g.note("shuffle more", cx)
                    }))
                    .on_kind(move |k, _, cx| c.update(cx, |g, cx| {
                        g.split_kind = k;
                        g.shuffle = Some(k);
                        g.note(format!("shuffle kind {k:?}"), cx)
                    }))
                    .on_dismiss(move |_, cx| d.update(cx, |g, cx| {
                        g.split_open = false;
                        cx.notify()
                    })),
            )
            .into_any_element()
    }

    /// `id` prefixes every entry's test id ("side": the live one; the comparison adds a folded copy).
    fn sidebar(&self, folded: bool, id: &str, cx: &mut Context<Self>) -> gpui::AnyElement {
        let k = |name: &str| -> SharedString { format!("{id}-{name}").into() };
        let cur = |name: &str| self.side_current.as_ref() == format!("{id}-{name}");
        let views = vec![
            SideItem::view(k("queue"), icons::QUEUE, "Cola", Some("12")).current(cur("queue")),
            SideItem::view(k("songs"), icons::SONGS, "Todo", Some("5.214")).current(cur("songs")),
            SideItem::view(k("favs"), icons::HEART, "Favoritas", Some("318")).current(cur("favs")).fav(),
            SideItem::view(k("artists"), icons::ARTISTS, "Artistas", Some("642")).current(cur("artists")),
            SideItem::view(k("albums"), icons::ALBUMS, "Álbumes", Some("488")).current(cur("albums")),
            SideItem::view(k("top"), icons::TOP, "Más escuchadas", Some("150")).current(cur("top")),
            SideItem::view(k("recent"), icons::RECENT, "Escuchadas hace poco", None).current(cur("recent")),
            SideItem::view(k("deleted"), icons::TRASH, "Eliminadas", Some("3")).current(cur("deleted")),
        ];
        let lists = vec![
            SideItem::collection(k("pl-0"), None, "Para correr", "42").current(cur("pl-0")),
            SideItem::collection(k("pl-1"), Some(images::sample_key(20)), "Domingo tranquilo", "18").current(cur("pl-1")),
        ];
        let folders = vec![
            SideItem::collection(k("dir-0"), Some(images::sample_key(21)), "Música", "4.870").current(cur("dir-0")),
            SideItem::collection(k("dir-1"), None, "Descargas de Bakin", "344").current(cur("dir-1")),
        ];
        let (a, b) = (cx.entity(), cx.entity());
        Sidebar::new(SharedString::from(id.to_string()), if id == "side" { 200 } else { 260 })
            .folded(folded)
            .hovered(if self.preview() && !folded { Some(k("dir-0")) } else { None })
            .card(vec![
                SideSection::new(views),
                SideSection::new(lists).titled("Playlists").add(k("new-playlist"), "Nueva playlist").fold_hides(),
            ])
            .card(vec![SideSection::new(folders).titled("Carpetas").add(k("add-folder"), "Agregar una carpeta tuya")])
            .on_select(move |item, _, cx| a.update(cx, |g, cx| {
                g.side_current = item.clone();
                g.note(format!("side {item}"), cx)
            }))
            .on_add(move |item, _, cx| b.update(cx, |g, cx| g.note(format!("side add {item}"), cx)))
            .into_any_element()
    }

    fn tabs(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (a, b, c, d) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let mut t = TopTabs::new("view", 100, self.view.clone()).tab("music", "Música").tab("photos", "Imágenes");
        if self.show_downloads || self.view.as_ref() == "downloads" {
            t = t.tab("downloads", "Descargas");
        }
        if self.show_convert || self.view.as_ref() == "convert" {
            t = t.tab("convert", "Convertir");
        }
        t.busy(true)
            .menu_open(self.tabs_menu)
            .optional("downloads", "Descargas", self.show_downloads)
            .optional("convert", "Convertir", self.show_convert)
            .on_change(move |v, _, cx| a.update(cx, |g, cx| {
                g.view = v.clone();
                g.note(format!("view {v}"), cx)
            }))
            .on_plus(move |_, cx| b.update(cx, |g, cx| {
                g.tabs_menu = !g.tabs_menu;
                cx.notify()
            }))
            .on_toggle_tab(move |v, _, cx| c.update(cx, |g, cx| {
                match v.as_ref() {
                    "downloads" => g.show_downloads = !g.show_downloads,
                    _ => g.show_convert = !g.show_convert,
                }
                g.note(format!("tab {v}"), cx)
            }))
            .on_dismiss(move |_, cx| d.update(cx, |g, cx| {
                g.tabs_menu = false;
                cx.notify()
            }))
            .into_any_element()
    }

    fn menu_items(kind: MenuKind, at: f32, ab: Option<(f32, Option<f32>)>, menu: ContextMenu) -> ContextMenu {
        match kind {
            MenuKind::Row => menu
                .item(MenuItem::plain("ctx-play", "▶ Reproducir"))
                .item(MenuItem::plain("ctx-queue", "Agregar a la cola"))
                .item(MenuItem::plain("ctx-playlist", "Agregar a playlist…"))
                .separator()
                .item(MenuItem::plain("ctx-fav", "♥ Favorita"))
                .item(MenuItem::plain("ctx-tag", "Etiquetar…"))
                .item(MenuItem::plain("ctx-folder", "Mostrar en la carpeta"))
                .separator()
                .item(MenuItem::plain("ctx-delete", "Eliminar")),
            MenuKind::Ab => {
                let a = ab.map(|x| x.0);
                let m = menu.label("Repetir un tramo").item(MenuItem::plain("ab-a", format!("Desde {} (A)", clock(at))));
                let m = m.item(MenuItem::plain("ab-b", format!("Hasta {} (B)", clock(at))).disabled(a.is_none_or(|a| at <= a + 1.0)));
                if ab.is_some() {
                    m.separator().item(MenuItem::plain("ab-clear", "Quitar la repetición"))
                } else {
                    m
                }
            }
            MenuKind::Photo => menu
                .min_width(15.0 * super::REM)
                .item(MenuItem::plain("ph-fav", "♥ Favorita"))
                .item(MenuItem::plain("ph-tag", "Etiquetar…"))
                .item(MenuItem::plain("ph-folder", "Mostrar en la carpeta"))
                .item(MenuItem::plain("ph-delete", "Eliminar"))
                .separator()
                .label("Poner de fondo en")
                .item(MenuItem::plain("ph-mon-1", "Monitor 1 · 2560×1440"))
                .item(MenuItem::plain("ph-mon-2", "Monitor 2 · 1080×1920 (vertical)"))
                .separator()
                .item(MenuItem::plain("ph-all", "Todos los monitores"))
                .separator()
                .item(MenuItem::plain("ph-frame", "Ajustar encuadre…")),
        }
    }

    fn open_menu(&self, cx: &mut Context<Self>) -> Option<ContextMenu> {
        let (p, kind, at) = self.menu?;
        let (a, b) = (cx.entity(), cx.entity());
        let m = ContextMenu::new("ctx", 1400, p)
            .on_pick(move |id, _, cx| a.update(cx, |g, cx| g.note(format!("pick {id}"), cx)))
            .on_dismiss(move |_, cx| b.update(cx, |g, cx| {
                g.menu = None;
                cx.notify()
            }));
        Some(Self::menu_items(kind, at, self.ab, m))
    }

    fn menus_inline(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let row = Self::menu_items(MenuKind::Row, 0.0, None, ContextMenu::new("ctx-row", 1450, Default::default())).inline(window, cx);
        let ab = Self::menu_items(MenuKind::Ab, 61.0, Some((60.0, None)), ContextMenu::new("ctx-ab", 1470, Default::default())).inline(window, cx);
        div().flex().items_start().gap(px(tokens::SP_24)).child(row).child(ab).into_any_element()
    }

    fn downloads(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let this = cx.entity();
        let note = move |id: &SharedString, _: &mut Window, cx: &mut gpui::App| this.update(cx, |g, cx| g.note(format!("dl {id}"), cx));
        let n1 = note.clone();
        let n2 = note.clone();
        let n3 = note.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_4))
            .w_full()
            .child(
                DownloadRow::new("dl-now", 700, "Luces de la avenida · Los Faroles")
                    .art(icons::DL_MEDIA)
                    .job("Noches largas (4 de 14)")
                    .meter(Some(0.42))
                    .state("42 % · 3,1 MB/s · 0:48")
                    .now(true)
                    .action(DownloadAction::cancel("dl-now-cancel", "Cancelar esta descarga (la cola sigue)"))
                    .on_action(note),
            )
            .child(
                DownloadRow::new("dl-next", 710, "Marea baja")
                    .art(icons::DL_MEDIA)
                    .job("Música")
                    .state("En pausa")
                    .tone(Tone::Warning)
                    .action(DownloadAction::cancel("dl-next-x", "Quitar «Marea baja» de la cola"))
                    .on_action(n1),
            )
            .child(
                DownloadRow::new("dl-err", 720, "Ruido blanco")
                    .art(icons::DL_ERROR)
                    .job("Estática")
                    .state("El video es privado: no se puede bajar.")
                    .tone(Tone::Danger)
                    .action(DownloadAction::chip("dl-err-retry", "Reintentar"))
                    .action(DownloadAction::chip("dl-err-drop", "Quitar"))
                    .on_action(n2),
            )
            .child(
                DownloadRow::new("dl-done", 730, "Viento norte · Los Faroles")
                    .art(icons::DL_MEDIA)
                    .job("Noches largas")
                    .state("3:45 · OPUS")
                    .hovered(self.preview())
                    .action(DownloadAction::play("dl-done-play", "Reproducir").aria("Reproducir Viento norte"))
                    .action(DownloadAction::chip("dl-done-folder", "Mostrar en carpeta").aria("Mostrar Viento norte en la carpeta"))
                    .on_action(n3),
            )
            .into_any_element()
    }

    fn eqs(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (a, b, c) = (cx.entity(), cx.entity(), cx.entity());
        let mut col = div().flex().flex_col().gap(px(tokens::SP_24)).w(px(520.)).child(
            Equalizer::new("eq", 800, self.eq_on, self.gains)
                .on_toggle(move |v, _, cx| a.update(cx, |g, cx| {
                    g.eq_on = v;
                    g.note(format!("eq {v}"), cx)
                }))
                .on_preset(move |p, gains, _, cx| b.update(cx, |g, cx| {
                    g.gains = gains;
                    g.eq_on = p != "flat";
                    g.note(format!("eq preset {p}"), cx)
                }))
                .on_band(move |i, v, _, cx| c.update(cx, |g, cx| {
                    g.gains[i] = v;
                    g.note(format!("eq band {i} {v}"), cx)
                })),
        );
        if self.preview() {
            col = col.child(Equalizer::new("eq-off", 830, false, super::eq::PRESETS[2].2));
        }
        col.into_any_element()
    }

    fn lyrics(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let lines = sample::lyrics();
        let now = line_at(&lines, if self.preview() { 26.0 } else { self.position.min(44.0) });
        let (a, b) = (cx.entity(), cx.entity());
        LyricsPanel::new("lyrics", 900, "Luces de la avenida")
            .synced(&lines)
            .now(now)
            .height(360.0)
            .on_seek(move |t, _, cx| a.update(cx, |g, cx| {
                g.position = t;
                g.note(format!("lyrics seek {t}"), cx)
            }))
            .on_close(move |_, cx| b.update(cx, |g, cx| {
                g.lyrics_open = false;
                g.note("lyrics close", cx)
            }))
            .into_any_element()
    }

    fn colors(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (a, b, c) = (cx.entity(), cx.entity(), cx.entity());
        let picked = ColorFilter::new("color", 1000, self.color)
            .open(self.color_open)
            .on_open(move |_, cx| a.update(cx, |g, cx| {
                g.color_open = !g.color_open;
                cx.notify()
            }))
            .on_pick(move |v, _, cx| b.update(cx, |g, cx| {
                g.color = v;
                g.color_open = false;
                g.note(format!("color {v:?}"), cx)
            }))
            .on_dismiss(move |_, cx| c.update(cx, |g, cx| {
                g.color_open = false;
                cx.notify()
            }));
        let mut col = div().flex().items_start().gap(px(tokens::SP_16)).child(picked);
        if self.preview() {
            col = col.child(ColorFilter::new("color-none", 1040, None));
        }
        col.into_any_element()
    }

    fn crop(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let this = cx.entity();
        let (w, h, ar) = (480.0, 270.0, 9.0 / 16.0);
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(
                CropBox::new("crop", 1100, images::sample_key(30), w, h, ar).focus(self.crop).on_move(move |f, _, cx| {
                    this.update(cx, |g, cx| {
                        g.crop = f;
                        g.note(format!("crop {:.2} {:.2}", f.0, f.1), cx)
                    })
                }),
            )
            .child(Label::new("crop-hint", CropBox::hint(w, h, ar)).muted().size(tokens::FS_12))
            .into_any_element()
    }

    fn hotkeys(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let mut col = div().flex().flex_col().gap(px(tokens::SP_4)).w(px(580.));
        for (i, h) in self.hotkeys.iter().enumerate() {
            let (a, b) = (cx.entity(), cx.entity());
            col = col.child(
                HotkeyRecorder::new(SharedString::from(format!("hk-{i}")), 1200 + i as isize, h.name, h.combo.as_deref())
                    .recording(self.recording == Some(i))
                    .hint(if self.recording == Some(i) { self.hotkey_hint.clone() } else { None })
                    .conflict(h.conflict)
                    .on_start(move |w, cx| a.update(cx, |g, cx| {
                        g.recording = Some(i);
                        g.hotkey_hint = None;
                        g.note(format!("hk record {i}"), cx);
                        let _ = w;
                    }))
                    .on_recorded(move |r, _, cx| b.update(cx, |g, cx| {
                        match &r {
                            Recorded::Cancel => g.recording = None,
                            Recorded::Clear => {
                                g.hotkeys[i].combo = None;
                                g.recording = None
                            }
                            Recorded::NeedModifier => g.hotkey_hint = Some("Con Ctrl, Alt o Shift…".into()),
                            Recorded::Combo(c) => {
                                g.hotkeys[i].combo = Some(c.clone());
                                g.hotkeys[i].conflict = false;
                                g.recording = None
                            }
                        }
                        g.note(format!("hk {i} {r:?}"), cx)
                    })),
            );
        }
        col.into_any_element()
    }

    fn qr(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let this = cx.entity();
        div()
            .w(px(600.))
            .text_size(px(tokens::FS_16))
            .line_height(px(21.))
            .child(QrBlock::new("lan", 1300, sample::LAN_URL, self.lan_code.clone()).on_new_code(move |_, cx| this.update(cx, |g, cx| g.note("lan new code", cx))))
            .into_any_element()
    }

    /// One piece, by name.
    pub fn render_piece(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        match name {
            "music-row" => self.music_rows(cx),
            "list-header" => self.headers(cx),
            "photo-tile" => self.tiles(window, cx),
            "player-bar" => {
                let mut col = div().flex().flex_col().gap(px(tokens::SP_16)).w_full().child(self.player(false, cx));
                if self.preview() {
                    col = col.child(self.player(true, cx));
                }
                col.into_any_element()
            }
            "split-button" => self.split(cx),
            "sidebar" => div()
                .flex()
                .items_start()
                .gap(px(tokens::SP_24))
                .child(self.sidebar(self.side_folded, "side", cx))
                .when(self.preview(), |d| d.child(self.sidebar(true, "fold", cx)))
                .into_any_element(),
            "top-tabs" => self.tabs(cx),
            "context-menu" => self.menus_inline(window, cx),
            "download-row" => self.downloads(cx),
            "eq" => self.eqs(cx),
            "lyrics" => self.lyrics(cx),
            "color-dots" => self.colors(cx),
            "crop-box" => self.crop(cx),
            "hotkey" => self.hotkeys(cx),
            "qr" => self.qr(cx),
            other => self.render_more(other, window, cx).unwrap_or_else(|| div().child(format!("No hay una pieza «{name}»")).into_any_element()),
        }
    }
}

fn title(t: &'static str) -> impl IntoElement {
    div().text_size(px(tokens::FS_11)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(color(tokens::GM_INK_MUTED)).child(t)
}

impl Render for BakinGallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(name) = self.piece.clone() {
            // the comparison: the piece alone, 16 px from the corner, on the flat window colour
            registry::begin_frame(window);
            if let Some(cache) = cx.try_global::<images::SharedCache>().map(|c| c.0.clone()) {
                cache.update(cx, |c, cx| c.begin_frame(window, cx));
            }
            let piece = self.render_piece(&name, window, cx);
            let menu = self.open_menu(cx);
            return div()
                .id("piece")
                .size_full()
                .bg(color(tokens::C_BASE))
                .font(ui_font())
                .text_color(color(tokens::GM_INK))
                .p(px(tokens::SP_16))
                .child(piece)
                .children(menu)
                .into_any_element();
        }
        let sections: [(&str, &str); 27] = [
            ("PESTAÑAS DE ARRIBA", "top-tabs"),
            ("BARRA LATERAL", "sidebar"),
            ("ENCABEZADO DE LA LISTA", "list-header"),
            ("FILAS DE MÚSICA", "music-row"),
            ("ALEATORIO ⌄", "split-button"),
            ("MOSAICOS DE IMÁGENES", "photo-tile"),
            ("BARRA DEL REPRODUCTOR", "player-bar"),
            ("MENÚ CONTEXTUAL", "context-menu"),
            ("DESCARGAS", "download-row"),
            ("ECUALIZADOR", "eq"),
            ("LETRA", "lyrics"),
            ("FILTRO DE COLOR", "color-dots"),
            ("ENCUADRE", "crop-box"),
            ("ATAJOS", "hotkey"),
            ("EN TU CASA", "qr"),
            ("VISOR DE FOTOS", "viewer"),
            ("FONDOS DE WALLHAVEN", "wallhaven-grid"),
            ("COLA (ARRASTRAR O ALT+FLECHAS)", "queue"),
            ("ANILLO DE DESCARGAS", "progress-ring"),
            ("DESCARGAS EN PAUSA", "pause-banner"),
            ("CATÁLOGO", "catalog"),
            ("SPOTIFY", "spotify-row"),
            ("CONVERTIR: SOLTAR ARCHIVOS", "drop-zone"),
            ("PORTADAS", "cover"),
            ("VER EL REGISTRO", "disclosure"),
            ("CLAVE DE WALLHAVEN", "password"),
            ("AVISOS", "toasts"),
        ];
        let scroll = crate::components::kit::keyed(&"bakin-gallery-scroll".into(), "scroll", window, cx, gpui::ScrollHandle::new).read(cx).clone();
        crate::components::follow_focus(&"bakin-gallery-scroll".into(), &scroll, window, cx);
        let mut page = div()
            .id("bakin-gallery-scroll")
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .p(px(tokens::SP_16));
        for (t, name) in sections {
            page = page.child(title(t)).child(self.render_piece(name, window, cx));
        }
        if let Some(m) = self.log.last() {
            page = page.child(Label::new("bakin-last", format!("Último: {m}")).muted().size(tokens::FS_12));
        }
        let menu = self.open_menu(cx);
        div().relative().size_full().child(page).children(menu).into_any_element()
    }
}
