//! The sidebar (`#side-library`, PAR §4): Bakin's [`Sidebar`] piece with the window's data.
//!
//! * Música: the 11 views with their numbers (`renderMusicCard`: a zero shows nothing), «Mixes»
//!   (only with mixes), «Playlists» with «+» and its hint; then «Carpetas» with «+» and, on the
//!   folders the user added, a ✕ that asks «¿Quitar esta carpeta de la biblioteca?».
//! * Imágenes: «Todo», «Favoritas», «Eliminadas»; «Colecciones»; «Tags» (chips; folded, one
//!   button that opens the sidebar).
//! * Folded (Ctrl B, wide window): a 58 px column of icons, names in tooltips. At 900 px and under
//!   it's a drawer (`MainWindow::render`).

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString, Window};

use super::data::CollectionKind;
use super::{Entry, Layout, MainWindow, MUSIC_VIEWS, PHOTO_SCOPES};
use crate::bakin::sidebar::{SideItem, SideSection, Sidebar, WIDTH, WIDTH_FOLDED};
use crate::bakin::{icon, icons, section_title};
use crate::components::{focus_handle, focus_ring, hint, Chip, Link, Material, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The sidebar's tab stops come after the top row's.
pub const TAB_SIDE: isize = 100;
pub const TAB_TAGS: isize = 400;
/// Mixes shown before «Ver todos (N)» (QA C1021): with one more, they all show.
pub const MIXES_SHOWN: usize = 6;
/// «Ver todos (N)» / «Ver menos» under Mixes.
pub const MIXES_MORE: &str = "mixes-more";

fn view_icon(key: &str) -> &'static str {
    match key {
        "queue" => icons::QUEUE,
        "songs" => icons::SONGS,
        "favorites" => icons::HEART,
        "artists" => icons::ARTISTS,
        "albums" => icons::ALBUMS,
        "top" => icons::TOP,
        "recent" => icons::RECENT,
        "added" => icons::PLUS,
        "never" => icons::NEVER,
        "stats" => icons::STATS,
        "deleted" => icons::TRASH,
        "all" => icons::GRID,
        _ => icons::LIST,
    }
}

/// `textContent = n || ''`.
fn n(v: usize) -> Option<String> {
    (v > 0).then(|| v.to_string())
}

impl MainWindow {
    /// The number beside a Música view (None: none shown). Every list's own total from the
    /// library's counts, before it's opened (QA C1020: «Escuchadas hace poco» and «Agregadas hace
    /// poco» had none, so the only number was the list's once read).
    pub fn music_view_count(&self, mo: &super::data::MusicOverview, k: &str) -> Option<String> {
        match k {
            // what's left from the song playing on (`P.state.count - P.state.pos`), B13
            "queue" => n(self.queue_left()),
            "songs" | "added" => Some(mo.songs.to_string()),
            "favorites" => n(mo.favorites),
            "artists" => Some(mo.artists.to_string()),
            "albums" => Some(mo.albums.to_string()),
            "top" => n(mo.played),
            "recent" => n(mo.recent),
            "never" => Some(mo.never.to_string()),
            "deleted" => n(mo.deleted),
            _ => None,
        }
    }

    pub(super) fn render_side(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let folded = self.side_collapsed && !layout.narrow;
        let music = self.is_music();
        let cur = self.space().entry.clone();
        let mut side = Sidebar::new("side-library", TAB_SIDE).folded(folded);

        if music {
            let mo = self.library.music();
            let count = |k: &str| self.music_view_count(&mo, k);
            let views: Vec<SideItem> = MUSIC_VIEWS
                .iter()
                .map(|(k, name)| {
                    let it = SideItem::view(format!("mv-{k}"), view_icon(k), super::t(name), count(k).as_deref()).current(cur == Entry::View(k) || cur.parent_view() == Some(*k));
                    if *k == "favorites" { it.fav() } else { it }
                })
                .collect();
            // Mixes (QA C1021): the last one played or made first; past MIXES_SHOWN the rest fold
            // under «Ver todos (N)», but the one open always shows (a radio just made is on top)
            let all = self.library.mixes();
            let total = all.len();
            let folds = total > MIXES_SHOWN + 1;
            let mut mixes: Vec<SideItem> = all
                .into_iter()
                .enumerate()
                .filter(|(i, m)| !folds || self.mixes_all || *i < MIXES_SHOWN || cur == Entry::Mix(m.id.clone()))
                .map(|(_, m)| {
                    let it = SideItem::boxed(format!("mix-{}", m.id), icons::MIX, m.name.clone(), &m.count.to_string())
                        .title(m.desc.clone())
                        .current(cur == Entry::Mix(m.id.clone()));
                    if m.saved {
                        it.removable(format!("mix-{}-remove", m.id), bakin_core::i18n::tr_vars("Quitar {name} de Mixes", &[("name", &m.name)]))
                    } else {
                        it
                    }
                })
                .collect();
            if folds {
                let label: SharedString =
                    if self.mixes_all { crate::main_window::t("Ver menos") } else { bakin_core::i18n::tr_vars("Ver todos ({n})", &[("n", &total.to_string())]).into() };
                mixes.push(SideItem::view(MIXES_MORE, icons::CHEVRON, label, None));
            }
            let lists: Vec<SideItem> = self
                .library
                .playlists()
                .into_iter()
                .map(|p| {
                    let it = SideItem::boxed(format!("pl-{}", p.id), if p.smart { icons::SMART } else { icons::PLAYLIST }, p.name.clone(), &p.count.to_string())
                        .current(cur == Entry::Playlist(p.id.clone()));
                    if p.smart { it.title(crate::main_window::t("Inteligente: se llena sola según sus reglas")) } else { it }
                })
                .collect();
            let mut card = vec![SideSection::new(views)];
            if !mixes.is_empty() {
                card.push(SideSection::new(mixes).titled(crate::main_window::t("Mixes")).fold_hides());
            }
            card.push(
                SideSection::new(lists)
                    .titled(crate::main_window::t("Playlists"))
                    .add("btn-new-playlist", crate::main_window::t("Nueva playlist"))
                    .hint(crate::main_window::t("Selecciona temas y usa «Agregar a playlist…», o crea una inteligente con el +."))
                    .fold_hides(),
            );
            side = side.card(card);
        } else {
            let po = self.library.photos();
            let scopes: Vec<SideItem> = PHOTO_SCOPES
                .iter()
                .map(|(k, name)| {
                    let c = match *k {
                        "all" => po.all,
                        "favorites" => po.favorites,
                        _ => po.deleted,
                    };
                    let it = SideItem::view(format!("scope-{k}"), view_icon(k), super::t(name), Some(&c.to_string())).current(cur == Entry::View(k) || cur.parent_view() == Some(*k));
                    if *k == "favorites" { it.fav() } else { it }
                })
                .collect();
            side = side.card(vec![SideSection::new(scopes)]);
        }

        // Carpetas / Colecciones: each space its own
        let cols: Vec<SideItem> = self
            .library
            .collections()
            .into_iter()
            .filter(|c| if music { c.music } else { c.photos })
            .map(|c| {
                let count = if c.exists { c.count.to_string() } else { crate::main_window::t("no encontrada").to_string() };
                let mut it = SideItem::collection(format!("col-{}", c.id), c.cover.clone(), c.name.clone(), &count)
                    .title(c.path.clone())
                    .current(cur == Entry::Collection(c.id.clone()));
                if c.kind == CollectionKind::Folder {
                    it = it.removable(format!("col-{}-remove", c.id), bakin_core::i18n::tr_vars("Quitar {name} de la biblioteca", &[("name", &c.name)]));
                }
                it
            })
            .collect();
        side = side.card(vec![SideSection::new(cols)
            .titled(if music { crate::main_window::t("Carpetas") } else { crate::main_window::t("Colecciones") })
            .add("btn-add-folder", crate::main_window::t("Agregar una carpeta tuya"))
            .hint(if music {
                crate::main_window::t("Las carpetas con música aparecen aquí. Agrega otra con el +.")
            } else {
                crate::main_window::t("Baja fondos de Wallhaven o agrega una carpeta tuya con el botón +.")
            })]);

        let this = cx.entity();
        side = side
            .on_select({
                let this = this.clone();
                move |id, w, cx| {
                    if id == MIXES_MORE {
                        this.update(cx, |m, cx| {
                            m.mixes_all = !m.mixes_all;
                            m.did(if m.mixes_all { "mixes: todos" } else { "mixes: menos" });
                            cx.notify()
                        });
                        return;
                    }
                    let entry = entry_for(id);
                    if let Some(e) = entry {
                        this.update(cx, |m, cx| m.select(e, w, cx));
                    }
                }
            })
            .on_add({
                let this = this.clone();
                move |id, w, cx| {
                    this.update(cx, |m, cx| match id.as_ref() {
                        "btn-add-folder" => m.add_folder(cx),
                        _ => m.open_playlist_form(None, w, cx),
                    })
                }
            })
            .on_remove({
                let this = this.clone();
                move |id, w, cx| {
                    if let Some(mix) = id.strip_prefix("mix-") {
                        let mix: SharedString = mix.to_string().into();
                        this.update(cx, |m, cx| m.remove_radio(mix, w, cx));
                        return;
                    }
                    let col = id.strip_prefix("col-").unwrap_or(id).to_string();
                    this.update(cx, |m, cx| m.ask_remove(&col, cx));
                }
            });

        let mut column = div().flex().flex_col().gap(px(super::GAP)).child(side);
        if !music {
            column = column.child(self.render_tags(folded, window, cx));
        }
        // `.sidebar`: scrolls on its own (and to what has the keyboard focus), 4 px around for the
        // cards' lift, 10 below
        // (`ScrollArea`: the web's thin scrollbar in its own column at the right edge, the cards
        // narrower while it shows, B13)
        crate::components::ScrollArea::new("side-scroll")
            .flex_none()
            .h_full()
            .mx(px(-4.))
            .when(!layout.narrow, |d| d.w(px((if folded { WIDTH_FOLDED } else { WIDTH }) + 8.)))
            .child(div().pt(px(tokens::SP_4)).px(px(tokens::SP_4)).pb(px(super::PAD)).child(column))
            .into_any_element()
    }

    /// The Tags card (Imágenes): the chips, «Quitar filtro»; folded, one button that opens the
    /// sidebar on them (green with a filter on).
    fn render_tags(&mut self, folded: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tags = self.library.tags();
        let on = self.photos.tags.clone();
        let mut card = Surface::new("tags-card").material(Material::Frost).radius(if folded { tokens::R_16 } else { tokens::R_24 }).padding(0.0);
        if folded {
            let f = focus_handle(&"tags-fold".into(), TAB_TAGS, window, cx);
            let ink = if on.is_empty() { tokens::GM_INK_MUTED } else { tokens::C_OK };
            card = card.child(
                div().px(px(tokens::SP_4)).py(px(tokens::SP_6)).child(
                    div()
                        .id("tags-fold")
                        .accessibility_id("tags-fold")
                        .role(gpui::Role::Button)
                        .aria_label(crate::main_window::t("Tags"))
                        .relative()
                        .flex()
                        .justify_center()
                        .w_full()
                        .py(px(tokens::SP_8))
                        .rounded(px(tokens::R_12))
                        .cursor_pointer()
                        .track_focus(&f)
                        .hover(|s| s.bg(color(tokens::C_FILL_2)))
                        .focus_visible(|s| s.shadow(focus_ring()))
                        .tooltip(hint(crate::main_window::t("Tags")))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_side(window, cx)))
                        .child(icon(icons::TAG, 18.0, ink))
                        .child(registry::overlay(Meta::new("tags-fold", Role::Button).tab(TAB_TAGS, &f).label(crate::main_window::t("Tags")))),
                ),
            );
            return card.into_any_element();
        }
        let mut head = div().flex().items_center().justify_between().gap(px(tokens::SP_12)).child(section_title(crate::main_window::t("Tags")));
        if !on.is_empty() {
            let this = cx.entity();
            head = head.child(Link::new("btn-tags-clear", TAB_TAGS, crate::main_window::t("Quitar filtro")).size(tokens::FS_12).on_click(move |_, _, cx| {
                this.update(cx, |m, cx| {
                    m.photos.tags.clear();
                    cx.notify();
                })
            }));
        }
        let mut chips = div().flex().flex_wrap().items_center().gap(px(tokens::SP_4));
        for (i, t) in tags.iter().enumerate() {
            let name = t.name.clone();
            let this = cx.entity();
            chips = chips.child(
                Chip::new(SharedString::from(format!("tag-{}", t.name)), TAB_TAGS + 1 + i as isize, format!("{} · {}", t.name, t.count))
                    .selected(on.contains(&t.name))
                    .on_click(move |_, _, cx| this.update(cx, |m, cx| m.toggle_tag(name.clone(), cx))),
            );
        }
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_8))
            .px(px(tokens::SP_12))
            .pt(px(tokens::SP_12))
            .pb(px(tokens::SP_16))
            .child(head)
            .when(!tags.is_empty(), |d| d.child(chips))
            .when(tags.is_empty(), |d| {
                d.child(div().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).child(crate::main_window::t("Selecciona fotos y usa «Etiquetar» para agregar tags.")))
            });
        card.child(body).into_any_element()
    }
}

/// The entry a sidebar id stands for.
fn entry_for(id: &str) -> Option<Entry> {
    if let Some(k) = id.strip_prefix("mv-") {
        return MUSIC_VIEWS.iter().find(|(v, _)| *v == k).map(|(v, _)| Entry::View(*v));
    }
    if let Some(k) = id.strip_prefix("scope-") {
        return PHOTO_SCOPES.iter().find(|(v, _)| *v == k).map(|(v, _)| Entry::View(*v));
    }
    if let Some(m) = id.strip_prefix("mix-") {
        return Some(Entry::Mix(m.to_string().into()));
    }
    if let Some(p) = id.strip_prefix("pl-") {
        return Some(Entry::Playlist(p.to_string().into()));
    }
    id.strip_prefix("col-").map(|c| Entry::Collection(c.to_string().into()))
}
