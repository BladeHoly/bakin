//! Drawing the Música screen (PLAN-1.0 α4 U5–U9): the card with its heading, actions, selection
//! bar and the list (or the cards, the statistics, the queue), the menus, the player bar and the
//! lyrics panel. The state and the actions are in [`super::music`].

use std::rc::Rc;

use gpui::{div, list, prelude::*, px, AnyElement, Context, MouseButton, SharedString, Window};
use serde_json::json;

use super::music::{date_text, row_song, Kind, MusicMenu};
use super::music_data::MusicQuery;
use super::player::Lyrics;
use super::{t, Entry, Layout, MainWindow};
use crate::bakin::context_menu::{under, ContextMenu};
use crate::bakin::cover::Cover;
use crate::bakin::lyrics::line_at;
use crate::bakin::music_row::Columns;
use crate::bakin::player_bar::ShuffleKind;
use crate::bakin::queue::{DragGhost, QueueDrag, QueueEdit};
use crate::bakin::{icon, icons, LyricsPanel, ListHeader, MusicRow, PlayerBar, SplitButton};
use crate::components::{Action, ActionBar, CheckState, Chip, EmptyState, IconButton, IconKind, Label, Menu, MenuItem, Stat, StatGrid, Surface};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// Tab stops: the card's actions, the list, the player bar, menus.
pub const TAB_ACTIONS: isize = 1000;
pub const TAB_LIST: isize = 1100;
pub const TAB_PLAYER: isize = 3000;
pub const TAB_LYRICS: isize = 3100;
pub const TAB_MENU: isize = 4000;
/// Above an empty list's text: the web's `.card` grid puts its 12 px gap twice there (the empty
/// `#lib-grid`, then `.gm-empty`), B13.
/// `#music-actions`' chips: the page's 16 px (they inherit it), `min-height: 2.1rem`.
pub const ACT_TEXT: f32 = tokens::FS_16;
pub const ACT_MIN_H: f32 = 2.1 * 16.0;
pub const EMPTY_TOP: f32 = tokens::SP_12;
/// The list runs down to the card's bottom edge, like the web's runs to the player (QA C894: it
/// ended at the card's padding, and a row cut in half sat over a strip of empty card). It stops
/// this short of the edge, so no row pokes past the card's round corners…
pub const LIST_EDGE: f32 = 3.0;
/// …and its last item carries the rest of the card's padding: at the end of the list the last row
/// rests whole above the edge, as before.
pub const LIST_END: f32 = tokens::SP_16 - LIST_EDGE;

impl MainWindow {
    /// The Música card (`.lib-card`): heading, actions, the list.
    pub fn render_music_card(&mut self, layout: Layout, heading: AnyElement, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let kind = self.music_kind();
        let mut head_row = div().flex().flex_wrap().items_center().justify_between().gap(px(tokens::SP_12)).min_w(px(0.));
        let mut left = div().flex().items_center().gap(px(tokens::SP_8)).min_w(px(0.));
        if let Some(back) = self.mus.back.clone() {
            let label = match &back {
                Entry::View(v) => super::MUSIC_VIEWS.iter().find(|(k, _)| k == v).map(|(_, n)| t(n)).unwrap_or_else(|| t("Todo")),
                _ => t("Todo"),
            };
            let me = cx.entity();
            left = left.child(Chip::new("lib-back", TAB_ACTIONS - 1, format!("← {label}")).on_click(move |_, w, cx| me.update(cx, |m, cx| m.go_back(w, cx))));
        }
        left = left.child(heading);
        head_row = head_row.child(left);
        // the actions stay while selecting (the web hides only ☑ then), B13
        head_row = head_row.child(self.render_music_actions(kind, window, cx));
        let mut card = Surface::new("lib-card").radius(28.0).padding(tokens::SP_16).flex_1().child(head_row);
        if let Some(head) = self.render_page_head() {
            card = card.child(head);
        }
        if self.mus.selecting && kind != Kind::Deleted {
            card = card.child(self.render_selbar(cx));
        }
        let body: AnyElement = match kind {
            Kind::Songs => self.render_song_list(layout, window, cx),
            Kind::Queue => self.render_queue(window, cx),
            Kind::Groups => self.render_groups(window, cx),
            Kind::Stats => self.render_stats(window, cx),
            Kind::Deleted => self.render_trash(window, cx),
        };
        // a scrolling list runs into the card's bottom padding, to the edge (C894)
        let runs = match kind {
            Kind::Songs | Kind::Queue => !self.mus.tracks.is_empty(),
            Kind::Groups => !self.mus.groups.is_empty(),
            Kind::Stats | Kind::Deleted => false,
        };
        card.child(div().flex().flex_col().flex_1().min_h(px(0.)).mt(px(tokens::SP_12)).when(runs, |d| d.mb(px(-LIST_END))).child(body)).into_any_element()
    }

    /// An album's or an artist's page opens with its cover, what it is, its name and its numbers
    /// (C928: it was the bare list under «← Álbumes»). Round for an artist, square for an album.
    fn render_page_head(&self) -> Option<AnyElement> {
        let Entry::Child { view, artist, name, .. } = &self.music.entry else { return None };
        let album = match view.as_ref() {
            "album" => true,
            "artist" => false,
            _ => return None,
        };
        let tracks = &self.mus.tracks;
        if tracks.is_empty() {
            return None;
        }
        let (kind, meta) = page_head_text(album, artist, tracks);
        let cover = tracks.iter().find_map(|t| t.cover.clone());
        let size = 88.0;
        Some(
            div()
                .id("page-head")
                .relative()
                .flex()
                .items_center()
                .gap(px(tokens::SP_16))
                .mt(px(tokens::SP_12))
                .min_w(px(0.))
                .child(div().flex_none().child(Cover::new("page-head-cover", cover, size).radius(tokens::R_12).round(!album).icon(Some(0.4))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SP_2))
                        .min_w(px(0.))
                        .child(Label::new("page-head-kind", kind.clone()).muted().size(tokens::FS_12))
                        .child(
                            div()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(Label::new("page-head-name", name.clone()).size(tokens::FS_22).weight(gpui::FontWeight::SEMIBOLD)),
                        )
                        .child(Label::new("page-head-meta", meta.clone()).muted().size(tokens::FS_13)),
                )
                .child(registry::overlay(Meta::new("page-head", Role::Region).label(format!("{kind}: {name} · {meta}"))))
                .into_any_element(),
        )
    }

    /// `#music-actions`: «▶ Reproducir», «Aleatorio ⌄», «Baja calidad», a playlist's buttons,
    /// «Vaciar lo que sigue», ⋯; and ☑.
    fn render_music_actions(&mut self, kind: Kind, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        // `.chips`: 4 px between them
        let mut row = div().flex().flex_wrap().items_center().gap(px(tokens::SP_4));
        let empty = self.mus.tracks.is_empty();
        let mut tab = TAB_ACTIONS;
        let mut next = || {
            tab += 1;
            tab
        };
        if matches!(kind, Kind::Songs) && !empty {
            let me = cx.entity();
            row = row.child(Chip::new("mus-play", next(), t("▶ Reproducir")).primary(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, w, cx| me.update(cx, |m, cx| m.play_list(None, false, w, cx))));
            let (a, b, c, d) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
            let k = self.mus.play.shuffle_kind.unwrap_or(ShuffleKind::Random);
            row = row.child(
                SplitButton::new("mus-shuffle", next(), t("Aleatorio"))
                    .kind(k)
                    .open(self.mus.menu == Some(MusicMenu::ShuffleKinds))
                    .on_main(move |w, cx| a.update(cx, |m, cx| m.play_list(None, true, w, cx)))
                    .on_more(move |_, cx| {
                        b.update(cx, |m, cx| {
                            m.mus.menu = if m.mus.menu == Some(MusicMenu::ShuffleKinds) { None } else { Some(MusicMenu::ShuffleKinds) };
                            m.music_publish();
                            cx.notify()
                        })
                    })
                    .on_kind(move |k, w, cx| c.update(cx, |m, cx| m.set_shuffle_kind(k, true, w, cx)))
                    .on_dismiss(move |_, cx| {
                        d.update(cx, |m, cx| {
                            m.mus.menu = None;
                            cx.notify()
                        })
                    }),
            );
            next();
            next();
            next();
            next();
        }
        if matches!(kind, Kind::Songs) && (!empty || self.mus.low_quality) {
            let me = cx.entity();
            row = row.child(Chip::new("lib-lowq", next(), t("Baja calidad")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).selected(self.mus.low_quality).on_click(move |_, w, cx| me.update(cx, |m, cx| m.toggle_low_quality(w, cx))));
        }
        if let Entry::Playlist(pid) = self.music.entry.clone() {
            let smart = self.library.playlists().iter().find(|p| p.id == pid).is_some_and(|p| p.smart);
            let _ = smart;
            let (a, b, c) = (cx.entity(), cx.entity(), cx.entity());
            let (pa, pb, pc) = (pid.clone(), pid.clone(), pid.clone());
            row = row
                .child(Chip::new("pl-edit", next(), t("Editar")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, w, cx| {
                    let p = pa.clone();
                    a.update(cx, |m, cx| m.open_playlist_form(Some(p), w, cx))
                }))
                .child({
                    // «Carpeta espejo…» / «Espejo ✓» and its menu (`onMirrorClick`)
                    let mirror = self.library.playlists().into_iter().find(|p| p.id == pid).map(|p| p.mirror).unwrap_or_default();
                    let (m1, pm) = (cx.entity(), pid.clone());
                    let label = if mirror.is_empty() { t("Carpeta espejo…") } else { t("Espejo ✓") };
                    let hint: SharedString = if mirror.is_empty() {
                        t("Una carpeta (el auto, el celular, otro reproductor) que Bakin mantiene igual a esta playlist")
                    } else {
                        bakin_core::i18n::tr_vars("Se mantiene igual a la playlist: {mirrored}", &[("mirrored", &mirror)]).into()
                    };
                    let mut wrap = div().relative().child(Chip::new("pl-mirror", next(), label).plain(true).text_size(ACT_TEXT, ACT_MIN_H).title(hint).on_click(move |_, _, cx| {
                        let p = pm.clone();
                        m1.update(cx, |m, cx| m.mirror_click(p, cx))
                    }));
                    if self.mus.menu == Some(MusicMenu::Mirror) && !mirror.is_empty() {
                        let e = || cx.entity();
                        let (a, b, c, d) = (e(), e(), e(), e());
                        let (p1, p2, p3) = (pid.clone(), pid.clone(), pid.clone());
                        let menu = Menu::new("mirror-menu", TAB_MENU)
                            .group(mirror.clone())
                            .item(MenuItem::new("mirror-sync", t("Sincronizar ahora"), move |_, cx| {
                                let p = p1.clone();
                                a.update(cx, |m, cx| m.mirror_sync(p, false, cx))
                            }))
                            .item(MenuItem::new("mirror-open", t("Abrir la carpeta"), move |_, cx| {
                                let p = p2.clone();
                                b.update(cx, |m, cx| m.mirror_open(p, cx))
                            }))
                            .separator()
                            .item(MenuItem::new("mirror-off", t("Dejar de mantenerla"), move |_, cx| {
                                let p = p3.clone();
                                c.update(cx, |m, cx| m.mirror_off(p, cx))
                            }))
                            .on_dismiss(move |_, cx| {
                                d.update(cx, |m, cx| {
                                    m.mus.menu = None;
                                    cx.notify()
                                })
                            });
                        wrap = wrap.child(under(menu));
                    }
                    wrap
                })
                .child(Chip::new("pl-export", next(), t("Exportar")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, _, cx| {
                    let p = pb.clone();
                    b.update(cx, |m, cx| m.export_playlist(p, cx))
                }))
                .child(Chip::new("pl-delete", next(), t("Borrar")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, w, cx| {
                    let p = pc.clone();
                    c.update(cx, |m, cx| m.delete_playlist(p, w, cx))
                }));
        }
        // Eliminadas (QA C1024): the ones ticked restored or forgotten at once; «Vaciar» all
        if matches!(kind, Kind::Deleted) && !self.mus.trash.is_empty() {
            let n = self.mus.selected.len();
            let all = n == self.mus.trash.len();
            let (a, b, c, d) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
            if n > 0 {
                let label = |es: &str| -> SharedString { bakin_core::i18n::tr_vars(es, &[("n", &n.to_string())]).into() };
                row = row
                    .child(Chip::new("trash-sel-restore", next(), label("Restaurar ({n})")).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, w, cx| {
                        a.update(cx, |m, cx| {
                            let ids: Vec<String> = m.mus.selected.iter().map(|s| s.to_string()).collect();
                            m.trash_restore_many(ids, w, cx)
                        })
                    }))
                    .child(Chip::new("trash-sel-forget", next(), label("Quitar de la lista ({n})")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).title(t("Deja de mostrarlas aquí; siguen en la Papelera de Windows")).on_click(move |_, w, cx| {
                        b.update(cx, |m, cx| {
                            let ids: Vec<String> = m.mus.selected.iter().map(|s| s.to_string()).collect();
                            m.trash_forget_many(ids, w, cx)
                        })
                    }));
            }
            row = row.child(
                Chip::new("trash-sel-all", next(), if all { t("Ninguna") } else { t("Elegir todas") }).plain(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, _, cx| {
                    c.update(cx, |m, cx| if all { m.exit_selecting(cx) } else { m.select_all(cx) })
                }),
            );
            row = row.child(
                Chip::new("trash-empty", next(), t("Vaciar")).plain(true).danger(true).text_size(ACT_TEXT, ACT_MIN_H).title(t("Borra para siempre todo lo de esta lista que sigue en la Papelera de Windows")).on_click(move |_, _, cx| d.update(cx, |m, cx| m.ask_trash_empty(cx))),
            );
        }
        if matches!(kind, Kind::Queue) && self.mus.queue.len() > 1 {
            let me = cx.entity();
            row = row.child(Chip::new("queue-clear", next(), t("Vaciar lo que sigue")).plain(true).text_size(ACT_TEXT, ACT_MIN_H).on_click(move |_, _, cx| me.update(cx, |m, cx| m.queue_clear(cx))));
        }
        if matches!(kind, Kind::Songs | Kind::Queue) {
            let me = cx.entity();
            let open = self.mus.menu == Some(MusicMenu::More);
            let mut more = div().relative().child(IconButton::new("mus-more", next(), IconKind::More, t("Vista y arreglar la biblioteca")).size(2.5 * 16.0).icon_size(20.0).expanded(open).on_click(move |_, _, cx| {
                me.update(cx, |m, cx| {
                    m.mus.menu = if m.mus.menu == Some(MusicMenu::More) { None } else { Some(MusicMenu::More) };
                    m.music_publish();
                    cx.notify()
                })
            }));
            if open {
                let (a, b, c, d) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
                let menu = Menu::new("mus-menu", TAB_MENU)
                    .group(t("Vista"))
                    .item(MenuItem::new("mus-compact", t("Vista compacta"), move |w, cx| a.update(cx, |m, cx| m.toggle_compact(w, cx))).checked(self.mus.compact))
                    .group(t("Arreglar la biblioteca"))
                    .item(MenuItem::new("mus-clean", t("Limpiar títulos y artistas…"), move |w, cx| {
                        b.update(cx, |m, cx| {
                            let ids = m.selected_ids();
                            m.open_clean(ids, w, cx)
                        })
                    }))
                    .item(MenuItem::new("mus-dupes", t("Buscar duplicados…"), move |w, cx| c.update(cx, |m, cx| m.open_dupes(w, cx))))
                    .on_dismiss(move |_, cx| {
                        d.update(cx, |m, cx| {
                            m.mus.menu = None;
                            cx.notify()
                        })
                    });
                more = more.child(under(menu));
            }
            row = row.child(more);
        }
        if matches!(kind, Kind::Songs) && !empty && !self.mus.selecting {
            let me = cx.entity();
            let tab = next();
            let focus = crate::components::focus_handle(&SharedString::from("btn-select"), tab, _window, cx);
            row = row.child(
                crate::bakin::chip_hover(crate::bakin::round_button("btn-select", 2.5 * 16.0).aria_label(t("Seleccionar")))
                    .track_focus(&focus)
                    .child(icon(icons::SELECT, 18.0, tokens::GM_INK))
                    .on_click(move |_, _, cx| {
                        me.update(cx, |m, cx| {
                            m.mus.selecting = true;
                            m.music_publish();
                            cx.notify()
                        })
                    })
                    .child(registry::overlay(Meta::new("btn-select", Role::Button).tab(tab, &focus).label(t("Seleccionar")))),
            );
        }
        // ↻ «Volver a leer la biblioteca» (si cambiaste archivos fuera de Bakin): always there
        {
            let me = cx.entity();
            let tab = next();
            let focus = crate::components::focus_handle(&SharedString::from("btn-lib-refresh"), tab, _window, cx);
            row = row.child(
                crate::bakin::chip_hover(crate::bakin::round_button("btn-lib-refresh", 2.5 * 16.0).aria_label(t("Volver a leer la biblioteca")))
                    .track_focus(&focus)
                    .child(icon(icons::REFRESH, 20.0, tokens::GM_INK))
                    .tooltip(crate::components::hint(t("Volver a leer la biblioteca (si cambiaste archivos fuera de Bakin)")))
                    .on_click(move |_, w, cx| me.update(cx, |m, cx| m.refresh_library(w, cx)))
                    .child(registry::overlay(Meta::new("btn-lib-refresh", Role::Button).tab(tab, &focus).label(t("Volver a leer la biblioteca")))),
            );
        }
        row.into_any_element()
    }

    /// `#selbar`: «{n} seleccionadas» and the actions, in the filters' place.
    fn render_selbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let n = self.mus.selected.len();
        let none = n == 0;
        let count = bakin_core::i18n::tn("{n} seleccionada", "{n} seleccionadas", n as i64, &[]);
        let tab = TAB_ACTIONS + 50;
        let e = || cx.entity();
        let (a, b, c, d, f, g) = (e(), e(), e(), e(), e(), e());
        let favs = self.selected_tracks().iter().all(|t| t.fav) && !none;
        let mut bar = ActionBar::new("selbar", count)
            .action(Action::new("sel-play", tab, t("▶ Reproducir")).on_click(move |_, w, cx| a.update(cx, |m, cx| m.play_selection(w, cx))))
            .action(Action::new("sel-queue", tab + 1, t("Agregar a la cola")).on_click(move |_, _, cx| {
                b.update(cx, |m, cx| {
                    let tr = m.selected_tracks();
                    m.enqueue(tr, cx)
                })
            }))
            .action(Action::new("sel-addpl", tab + 2, t("Agregar a playlist…")).on_click(move |_, w, cx| {
                c.update(cx, |m, cx| {
                    let ids = m.selected_ids();
                    m.open_add_to_playlist(ids, w, cx)
                })
            }))
            .action(Action::new("sel-fav", tab + 3, if favs { t("Quitar ♥") } else { t("♥ Favorita") }).on_click(move |_, w, cx| {
                d.update(cx, |m, cx| {
                    let ids = m.selected_ids();
                    m.set_favorite(ids, !favs, w, cx)
                })
            }))
            .action(Action::new("sel-tag", tab + 4, t("Etiquetar…")).on_click(move |_, w, cx| {
                f.update(cx, |m, cx| {
                    let ids = m.selected_ids();
                    m.open_tags(ids, w, cx)
                })
            }));
        let sel_menu = if self.mus.menu == Some(MusicMenu::SelMore) {
            let all = self.mus.selected.len() == self.mus.tracks.len();
            let normal_pl = matches!(&self.music.entry, Entry::Playlist(id) if !self.library.playlists().iter().any(|p| p.id == *id && p.smart));
            // «Mejorar calidad» queues a download: only where this binary has the queue
            let upgrade_ok = self.library.queues("library_upgrade_audio");
            let (a, b, c, d, f, h) = (e(), e(), e(), e(), e(), e());
            let mut menu = Menu::new("sel-menu", TAB_MENU);
            if !all {
                menu = menu.item(MenuItem::new("sel-all", t("Seleccionar todo"), move |_, cx| a.update(cx, |m, cx| m.select_all(cx))));
            }
            menu = menu.item(
                MenuItem::new("sel-unfav", t("Quitar ♥"), move |w, cx| {
                    b.update(cx, |m, cx| {
                        let ids = m.selected_ids();
                        m.set_favorite(ids, false, w, cx)
                    })
                })
                .disabled(none),
            );
            if normal_pl {
                menu = menu.item(MenuItem::new("sel-rmpl", t("Quitar de la playlist"), move |w, cx| c.update(cx, |m, cx| m.remove_from_playlist(w, cx))).disabled(none));
            }
            menu = menu
                // the selected files to Convertir (`sel-convert`)
                .item(
                    MenuItem::new("sel-convert", t("Convertir…"), move |w, cx| {
                        f.update(cx, |m, cx| {
                            let paths: Vec<String> = m.selected_tracks().iter().map(|t| t.path.to_string()).collect();
                            m.exit_selecting(cx);
                            m.set_view(super::View::Convert, w, cx);
                            m.convert_add(paths, cx)
                        })
                    })
                    .disabled(none),
                )
                .item(MenuItem::new("sel-upgrade", t("Mejorar calidad…"), move |w, cx| {
                    d.update(cx, |m, cx| {
                        let ids = m.selected_ids();
                        m.open_upgrade(ids, w, cx)
                    })
                }).disabled(none || !upgrade_ok))
                // the selection's titles and artists, with MusicBrainz if the user wants (β part 7)
                .item(
                    MenuItem::new("sel-clean", t("Limpiar títulos y artistas…"), {
                        let k = e();
                        move |w, cx| {
                            k.update(cx, |m, cx| {
                                let ids = m.selected_ids();
                                m.open_clean(ids, w, cx)
                            })
                        }
                    })
                    .disabled(none),
                )
                .on_dismiss(move |_, cx| {
                    h.update(cx, |m, cx| {
                        if m.mus.menu == Some(MusicMenu::SelMore) {
                            m.mus.menu = None;
                        }
                        cx.notify()
                    })
                });
            Some(menu)
        } else {
            None
        };
        let sel_open = sel_menu.is_some();
        let (del, done) = (e(), e());
        // ⋯ with its menu under it (centred on it, like gm-menu's anchor)
        let more = div()
            .relative()
            .child(IconButton::new("sel-more", tab + 5, IconKind::More, t("Más acciones")).expanded(sel_open).on_click(move |_, _, cx| {
                g.update(cx, |m, cx| {
                    m.mus.menu = if m.mus.menu == Some(MusicMenu::SelMore) { None } else { Some(MusicMenu::SelMore) };
                    m.music_publish();
                    cx.notify()
                })
            }))
            .when_some(sel_menu, |d, m| d.child(under(m)));
        bar = bar
            .element(more)
            // in sight like the web's (B13; they were under ⋯)
            .action(Action::new("sel-delete", tab + 6, t("Eliminar")).danger().on_click(move |_, w, cx| {
                del.update(cx, |m, cx| {
                    let ids = m.selected_ids();
                    if !ids.is_empty() {
                        m.ask_delete(ids, w, cx)
                    }
                })
            }))
            .action(Action::new("sel-done", tab + 7, t("Listo")).primary().on_click(move |_, _, cx| done.update(cx, |m, cx| m.exit_selecting(cx))));
        let wrap = div().relative().mt(px(tokens::SP_12)).child(bar);
        wrap.into_any_element()
    }

    /// The songs: the header and the rows, virtual (C69: thousands of rows, smooth).
    fn render_song_list(&mut self, _layout: Layout, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.mus.tracks.is_empty() {
            return self.render_empty(cx);
        }
        self.rehint_list(cx);
        let vw = f32::from(window.viewport_size().width);
        let cols = Columns::for_list(vw, self.content_width(window), self.mus.lyrics_open && self.mus.play.track.is_some());
        let tracks = self.mus.tracks.clone();
        let me = cx.entity();
        let compact = self.mus.compact;
        let selecting = self.mus.selecting;
        let selected = Rc::new(self.mus.selected.clone());
        let playing = self.mus.play.track.as_ref().map(|t| t.id.clone());
        let ordered = MusicQuery::ordered(self.music_query().view.as_ref());
        let top = self.music_query().view.as_ref() == "top";
        let recent = self.music_query().view.as_ref() == "recent";
        let sort = if ordered { None } else { Some(self.mus.sort.unwrap_or((crate::bakin::SortColumn::Added, crate::bakin::SortOrder::Down))) };
        let all = if selected.is_empty() {
            CheckState::Off
        } else if selected.len() >= tracks.len() {
            CheckState::On
        } else {
            CheckState::Some
        };
        let show_check = self.mus.hover_list || selecting;
        let now = bakin_core::music::now();
        // the header stays on top while the rows scroll under it (C924): it's outside the list,
        // whose item 0 is a 1 px spacer (the rows keep their places, `ix + 1`)
        let (a, b) = (me.clone(), me.clone());
        let header = ListHeader::new("list-head", TAB_LIST)
            .sort(sort)
            .ordered(ordered)
            .all(all)
            .show_check(show_check)
            .columns(cols)
            .plays(top)
            .listened(recent)
            .on_sort(move |c, o, w, cx| a.update(cx, |m, cx| m.set_sort(c, o, w, cx)))
            .on_select_all(move |on, _, cx| {
                b.update(cx, |m, cx| {
                    if on {
                        m.select_all(cx)
                    } else {
                        m.mus.selected.clear();
                        m.music_publish();
                        cx.notify()
                    }
                })
            });
        let el = list(self.mus.list.clone(), move |i, _window, _cx| {
            if i == 0 {
                return div().h(px(1.)).into_any_element();
            }
            let ix = i - 1;
            let Some(tk) = tracks.get(ix) else { return div().into_any_element() };
            let (a, b, c, d, u) = (me.clone(), me.clone(), me.clone(), me.clone(), me.clone());
            let id = tk.id.clone();
            let (id2, id3, id4) = (id.clone(), id.clone(), id.clone());
            let fav_on = tk.fav;
            let end = if ix + 1 == tracks.len() { LIST_END } else { 0.0 };
            div()
                .pb(px(tokens::SP_2 + end))
                .child(
                    MusicRow::new(SharedString::from(format!("row-{id}")), TAB_LIST + 10 + ix as isize, row_song(tk, now, top, recent))
                        .compact(compact)
                        .columns(cols)
                        .selecting(selecting)
                        .selected(selected.contains(&id))
                        .playing(playing.as_ref() == Some(&id))
                        .on_click(move |e, w, cx| {
                            let m = e.modifiers();
                            a.update(cx, |me, cx| me.row_click(ix, m.control, m.shift, false, w, cx))
                        })
                        .on_tick(move |_, w, cx| b.update(cx, |me, cx| me.row_click(ix, false, false, true, w, cx)))
                        .on_fav(move |on, w, cx| {
                            let id = id2.to_string();
                            c.update(cx, |me, cx| me.set_favorite(vec![id], on, w, cx))
                        })
                        .on_menu(move |at, _, cx| {
                            let id = id3.clone();
                            d.update(cx, |me, cx| {
                                me.mus.menu = Some(MusicMenu::Row { at, id });
                                me.music_publish();
                                cx.notify()
                            })
                        })
                        .on_upgrade(move |w, cx| {
                            let id = id4.to_string();
                            u.update(cx, |me, cx| me.open_upgrade(vec![id], w, cx))
                        }),
                )
                .when(fav_on, |d| d)
                .into_any_element()
        })
        .size_full();
        let me = cx.entity();
        let me2 = cx.entity();
        div()
            .id("lib-grid")
            .flex_1()
            .min_h(px(0.))
            .size_full()
            .on_hover(move |on, _, cx| {
                let on = *on;
                me.update(cx, |m, cx| {
                    if m.mus.hover_list != on {
                        m.mus.hover_list = on;
                        cx.notify();
                    }
                })
            })
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                me2.update(cx, |_, _| {});
            })
            .relative()
            .flex()
            .flex_col()
            .child(header)
            .child(div().flex_1().min_h(px(0.)).child(el))
            .child(registry::overlay(Meta::new("lib-grid", Role::Region).label(t("Archivos"))))
            .into_any_element()
    }

    /// `showListState`: the view's own empty text (PAR §5.4) and what to do about it.
    fn render_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let q = self.music_query();
        let me = cx.entity();
        let (title, text): (SharedString, SharedString) = if !self.music.q.is_empty() {
            let x = self.music.q.clone();
            let e = me.clone();
            let action = Chip::new("lib-empty-web", TAB_LIST, bakin_core::i18n::tr_vars("Buscar «{q}» para bajar", &[("q", &x)])).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| {
                let x = x.clone();
                e.update(cx, |m, cx| m.open_pending(super::Pending::Hub { section: "catalog".into(), text: Some(x) }, cx))
            });
            return div()
                .flex_1()
                .pt(px(EMPTY_TOP))
                .child(
                    EmptyState::new("lib-empty", bakin_core::i18n::tr_vars("No tienes nada de «{q}»", &[("q", &self.music.q)]))
                        .in_card().art(IconKind::Music)
                        .text(t("Esta búsqueda es de tu biblioteca. ¿Lo bajas? Bakin lo busca en YouTube Music y eliges qué temas."))
                        .action(action),
                )
                .into_any_element();
        } else if self.mus.low_quality {
            (t("Nada coincide con el filtro"), t("Prueba quitando algún filtro."))
        } else {
            match q.view.as_ref() {
                "top" => (t("Todavía no escuchaste nada en Bakin"), t("Un tema cuenta cuando escuchas la mitad o cuatro minutos. Lo que más suena aparece aquí.")),
                "recent" => (t("Todavía no escuchaste nada en Bakin"), t("Lo último que escuches aparece aquí.")),
                "favorites" => (t("Todavía no tienes temas favoritos"), t("Toca el ♥ del reproductor mientras suena un tema (o la tecla F), o selecciona temas y usa «♥ Favorita».")),
                "playlist" => (t("La playlist está vacía"), t("Selecciona temas en la biblioteca y usa «Agregar a playlist…». Si es inteligente, revisa sus reglas con «Editar».")),
                "mix" => (t("Este mix ya no tiene temas"), t("Los mixes se arman con lo que escuchas: vuelve mañana.")),
                "never" if self.library.music().songs > 0 => (
                    t("Ya escuchaste todo"),
                    t("Cada tema de tu biblioteca sonó al menos una vez. Lo que bajes de ahora en adelante aparece aquí hasta que lo escuches."),
                ),
                "queue" => (t("La cola está vacía"), t("Elige un tema para que empiece a sonar, o usa «Reproducir» en cualquier lista: lo que sigue aparece aquí.")),
                _ => (
                    t("Todavía no hay música en la biblioteca"),
                    t("Busca música para bajar, o agrega la carpeta donde ya tienes tu música: Bakin no la mueve ni la cambia."),
                ),
            }
        };
        let mut e = EmptyState::new("lib-empty", title).in_card().art(IconKind::Music).text(text);
        if self.library.music().songs == 0 && self.music.q.is_empty() {
            let (a, b) = (me.clone(), me.clone());
            e = e
                .action(Chip::new("lib-empty-dl", TAB_LIST, t("Buscar música para bajar")).primary(true).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| {
                    a.update(cx, |m, cx| m.open_pending(super::Pending::Hub { section: "catalog".into(), text: None }, cx))
                }))
                .action(Chip::new("lib-empty-folder", TAB_LIST + 1, t("Agregar una carpeta…")).plain(true).text_size(tokens::FS_16, 40.0).on_click(move |_, _, cx| b.update(cx, |m, cx| m.add_folder(cx))));
        }
        div().flex_1().pt(px(EMPTY_TOP)).child(e).into_any_element()
    }

    /// Cola: from the song playing on; ✕ and Supr take one out, drag or Alt ↑/↓ move it.
    fn render_queue(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.mus.tracks.is_empty() {
            let me = cx.entity();
            let _ = me;
            return div()
                .flex_1()
                .pt(px(EMPTY_TOP))
                .child(
                    EmptyState::new("lib-empty", t("La cola está vacía"))
                        .in_card().art(IconKind::Music)
                        .text(t("Elige un tema para que empiece a sonar, o usa «Reproducir» en cualquier lista: lo que sigue aparece aquí.")),
                )
                .into_any_element();
        }
        self.rehint_list(cx);
        let tracks = self.mus.tracks.clone();
        let n = tracks.len();
        let me = cx.entity();
        let dragging = self.mus.dragging;
        let el = list(self.mus.list.clone(), move |i, window, cx| {
            if i == 0 {
                return div().h(px(1.)).into_any_element();
            }
            let ix = i - 1;
            let Some(tk) = tracks.get(ix) else { return div().into_any_element() };
            let id: SharedString = format!("queue-row-{ix}").into();
            let focus = crate::components::focus_handle(&id, TAB_LIST + 10 + ix as isize, window, cx);
            let title = tk.shown_title();
            let label: SharedString = if ix == 0 { format!("{title} (sonando)").into() } else { title.clone() };
            let (a, b, c, d) = (me.clone(), me.clone(), me.clone(), me.clone());
            let mut row = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::ListItem)
                .aria_label(label.clone())
                .track_focus(&focus)
                .group(SharedString::from(format!("{id}#g")))
                .relative()
                .w_full() // the whole width: the lengths and the ✕ line up in a column (C922)
                .flex()
                .items_center()
                .gap(px(tokens::SP_10))
                .px(px(tokens::SP_8))
                .py(px(tokens::SP_4))
                .mb(px(tokens::SP_2))
                .rounded(px(tokens::R_12))
                .text_size(px(tokens::FS_13))
                .text_color(color(tokens::GM_INK))
                .cursor_pointer()
                .hover(|s| s.bg(color(tokens::C_FILL_2)))
                .when(ix == 0, |d| d.bg(color(tokens::C_FILL_3)))
                .when(dragging == Some(ix), |d| d.opacity(0.45))
                .focus_visible(|s| s.shadow(crate::bakin::music_row::inset_ring(tokens::C_INK_SOFT)))
                .child(Cover::new(format!("{id}-cover"), tk.cover.clone(), 2.2 * 16.0).icon(Some(0.5)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.))
                        .child(div().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(color(if ix == 0 { tokens::C_OK } else { tokens::GM_INK })).child(title.clone()))
                        .child(div().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(tk.artist.clone())),
                )
                .child(div().text_color(color(tokens::GM_INK_MUTED)).child(crate::bakin::clock(tk.duration.unwrap_or(0.0) as f32)))
                .on_click(move |_, _, cx| a.update(cx, |m, cx| m.queue_edit(QueueEdit::Jump(ix), cx)))
                .on_key_down(move |e: &gpui::KeyDownEvent, _, cx| {
                    let m = &e.keystroke.modifiers;
                    if m.control || m.shift || m.platform {
                        return;
                    }
                    if let Some(edit) = crate::bakin::queue::key_move(e.keystroke.key.as_str(), m.alt, ix, n) {
                        cx.stop_propagation();
                        b.update(cx, |me, cx| me.queue_edit(edit, cx));
                    }
                });
            if ix > 0 {
                let ghost = title.clone();
                let x_id: SharedString = format!("{id}-remove").into();
                let x_tab = TAB_LIST + 10 + n as isize + ix as isize;
                let x_focus = crate::components::focus_handle(&x_id, x_tab, window, cx);
                row = row
                    .cursor(gpui::CursorStyle::PointingHand)
                    .on_drag(QueueDrag { from: ix }, move |_, _, _, cx| cx.new(|_| DragGhost(ghost.clone())))
                    .drag_over::<QueueDrag>(|s, _, _, _| {
                        s.shadow(vec![gpui::BoxShadow { color: color(tokens::C_OK), offset: gpui::point(px(0.), px(2.)), blur_radius: px(0.), spread_radius: px(0.), inset: true }])
                    })
                    .on_drop(move |dr: &QueueDrag, _, cx| {
                        let from = dr.from;
                        c.update(cx, |me, cx| me.queue_edit(QueueEdit::Move { from, to: ix }, cx))
                    })
                    .child(
                        div()
                            .id(x_id.clone())
                            .accessibility_id(x_id.clone())
                            .role(gpui::Role::Button)
                            .aria_label(t("Quitar de la cola"))
                            .track_focus(&x_focus)
                            .focus_visible(|s| s.shadow(crate::bakin::music_row::inset_ring(tokens::C_INK_SOFT)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(tokens::HIT_MIN))
                            .rounded(px(tokens::R_8))
                            .text_color(color(tokens::GM_INK_MUTED))
                            .hover(|s| s.bg(color(tokens::C_FILL_3)))
                            .child("✕")
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                d.update(cx, |me, cx| me.queue_edit(QueueEdit::Remove(ix), cx))
                            })
                            .child(registry::overlay(Meta::new(x_id, Role::Button).tab(x_tab, &x_focus).label(t("Quitar de la cola")))),
                    );
            }
            if ix == 0 {
                // the song playing has no ✕: its length stays in the others' column
                row = row.child(div().flex_none().w(px(tokens::HIT_MIN)));
            }
            let meta = Meta::new(id, Role::Button).tab(TAB_LIST + 10 + ix as isize, &focus).label(label);
            // the hand, dragged or clicked (QA C1003: GPUI draws its open hand as the arrow on Windows)
            let row = row.child(registry::overlay(meta));
            // the last one rests whole above the card's edge (C894)
            if ix + 1 == n {
                return div().w_full().pb(px(LIST_END)).child(row).into_any_element();
            }
            row.into_any_element()
        })
        .size_full();
        div().id("queue-list").flex_1().min_h(px(0.)).size_full().child(el).into_any_element()
    }

    /// Artistas / Álbumes: the cards, a row of them per list item.
    fn render_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let cols = self.group_columns(window);
        if cols != self.mus.group_cols {
            self.reset_groups(window);
        }
        let groups = self.mus.groups.clone();
        if groups.is_empty() {
            return div().flex_1().child(EmptyState::new("lib-empty", t("Nada coincide con el filtro")).in_card().art(IconKind::Music).text(t("Prueba quitando algún filtro."))).into_any_element();
        }
        let artists = self.music.entry == Entry::View("artists");
        let me = cx.entity();
        let w = self.groups_width(window);
        let card_w = ((w - (cols as f32 - 1.0) * 12.0) / cols as f32).floor();
        let last_row = groups.len().div_ceil(cols.max(1)).saturating_sub(1);
        let el = list(self.mus.group_list.clone(), move |r, window, cx| {
            // the last row of cards rests whole above the card's edge (C894)
            let mut row = div().flex().gap(px(12.)).pb(px(12. + if r == last_row { LIST_END } else { 0.0 }));
            for k in 0..cols {
                let i = r * cols + k;
                let Some(g) = groups.get(i) else { break };
                let id: SharedString = format!("group-{i}").into();
                let name = if g.name.is_empty() { t(if artists { "Sin artista" } else { "Sin álbum" }) } else { g.name.clone() };
                let mut sub: Vec<String> = vec![];
                if !artists && g.various {
                    sub.push(t("Varios artistas").to_string());
                } else if !artists && !g.artist.is_empty() {
                    sub.push(g.artist.to_string());
                }
                sub.push(bakin_core::i18n::tn("{n} tema", "{n} temas", g.count as i64, &[]));
                if g.plays > 0 {
                    sub.push(bakin_core::i18n::tn("{n} reproducción", "{n} reproducciones", g.plays, &[]));
                }
                let m = me.clone();
                let gg = g.clone();
                let tab = TAB_LIST + 10 + i as isize;
                let focus = crate::components::focus_handle(&id, tab, window, cx);
                row = row.child(
                    div()
                        .id(id.clone())
                        .track_focus(&focus)
                        .focus_visible(|s| s.shadow(crate::bakin::music_row::inset_ring(tokens::C_INK_SOFT)))
                        .w(px(card_w))
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SP_4))
                        .p(px(tokens::SP_8))
                        .rounded(px(tokens::R_16))
                        .cursor_pointer()
                        .hover(|s| s.bg(color(tokens::C_FILL_2)))
                        .child(Cover::new(format!("{id}-art"), g.cover.clone(), card_w - 16.0).round(artists).icon(Some(0.34)))
                        .child(div().text_size(px(tokens::FS_13)).font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name.clone()))
                        .child(div().text_size(px(tokens::FS_12)).text_color(color(tokens::GM_INK_MUTED)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(sub.join(" · ")))
                        .on_click(move |_, w, cx| {
                            let g = gg.clone();
                            m.update(cx, |m, cx| m.open_group(g, w, cx))
                        })
                        .child(registry::overlay(Meta::new(id, Role::Button).tab(tab, &focus).label(name))),
                );
            }
            row.into_any_element()
        })
        .size_full();
        // a region the smoke measures the cards against (C771)
        div()
            .id("lib-groups")
            .relative()
            .flex_1()
            .min_h(px(0.))
            .size_full()
            .child(el)
            .child(registry::overlay(Meta::new("lib-groups", Role::Region).label(t(if artists { "Artistas" } else { "Álbumes" }))))
            .into_any_element()
    }

    /// Estadísticas: the period's chips, the tiles, the two lists, the 24 bars, the lines
    /// (`.lib-stats`, B13: like the web's to the pixel where it can).
    fn render_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let st = self.mus.stats.clone().unwrap_or_default();
        // `.chips.group`: one pill track, the four sharing it
        let mut chips = div()
            .relative()
            .flex()
            .gap(px(tokens::SP_2))
            .p(px(tokens::SP_2))
            .rounded(px(tokens::R_PILL))
            .bg(color(tokens::C_FILL_2))
            .child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_PILL)).border_1().border_color(color(0xffffff0d)));
        for (i, (v, label)) in [("week", "Semana"), ("month", "Mes"), ("year", "Año"), ("all", "Todo")].into_iter().enumerate() {
            let m = cx.entity();
            chips = chips.child(
                Chip::new(format!("st-span-{v}"), TAB_ACTIONS + 1 + i as isize, t(label))
                    .plain(true)
                    .grow(true)
                    .text_size(tokens::FS_13, 32.0)
                    .selected(self.mus.span == v)
                    .on_click(move |_, w, cx| m.update(cx, |m, cx| m.set_span(v, w, cx))),
            );
        }
        let n = |x: i64| SharedString::from(x.to_string());
        // `@media (max-width: 760px)`: the tiles and the two lists one under the other
        let one_col = f32::from(window.viewport_size().width) <= 760.0;
        let tiles = StatGrid::new("st-grid", if one_col { 1 } else { 3 })
            .stat(Stat::new("st-plays", t("Reproducciones"), n(st.plays)))
            .stat(Stat::new("st-minutes", t("Minutos"), n(st.minutes)))
            .stat(Stat::new("st-songs", t("Temas distintos"), n(st.songs)));
        // `.st-list li.hint`: 14 px, muted, the row's padding
        let none = || div().px(px(tokens::SP_8)).py(px(tokens::SP_6)).child(Label::new("st-none", t("Nada todavía en este período.")).muted().size(tokens::FS_14)).into_any_element();
        // `.st-list li`: the place (muted, right), the name (and « · artist» muted), the plays
        let line = |rid: SharedString, i: usize, main: SharedString, sub: Option<SharedString>, plays: i64, tab: isize, window: &mut Window, cx: &mut Context<Self>| {
            let focus = crate::components::focus_handle(&rid, tab, window, cx);
            div()
                .id(rid.clone())
                .track_focus(&focus)
                .focus_visible(|s| s.shadow(crate::bakin::music_row::inset_ring(tokens::C_INK_SOFT)))
                .flex()
                .items_center()
                .gap(px(tokens::SP_8))
                .px(px(tokens::SP_8))
                .py(px(tokens::SP_6))
                .rounded(px(tokens::R_12))
                .cursor_pointer()
                .hover(|s| s.bg(color(tokens::C_FILL_2)))
                .text_size(px(tokens::FS_14))
                .line_height(crate::components::kit::lh(tokens::FS_14))
                .child(div().flex_none().w(px(1.6 * 16.0)).text_right().font_features(crate::bakin::tabular()).text_color(color(tokens::GM_INK_MUTED)).child((i + 1).to_string()))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(match sub {
                            Some(a) if !a.is_empty() => gpui::StyledText::new(format!("{main} · {a}"))
                                .with_highlights([(main.len()..main.len() + 4 + a.len(), gpui::HighlightStyle { color: Some(color(tokens::GM_INK_MUTED)), ..Default::default() })])
                                .into_any_element(),
                            _ => main.clone().into_any_element(),
                        }),
                )
                .child(div().flex_none().font_weight(gpui::FontWeight::SEMIBOLD).font_features(crate::bakin::tabular()).text_color(color(tokens::GM_INK_MUTED)).child(plays.to_string()))
                .child(registry::overlay(Meta::new(rid, Role::Button).tab(tab, &focus).label(main)))
        };
        let mut songs = div().flex().flex_col().gap(px(tokens::SP_2));
        if st.top_songs.is_empty() {
            songs = songs.child(none());
        }
        for (i, (id, title, artist, plays)) in st.top_songs.iter().enumerate() {
            let m = cx.entity();
            let id = id.clone();
            let rid: SharedString = format!("st-song-{i}").into();
            let el = line(rid, i, title.clone(), Some(artist.clone()), *plays as i64, TAB_LIST + 10 + i as isize, window, cx);
            songs = songs.child(el.on_click(move |_, w, cx| {
                let id = id.clone();
                m.update(cx, |m, cx| m.play_song_id(id, w, cx))
            }));
        }
        let mut artists = div().flex().flex_col().gap(px(tokens::SP_2));
        if st.top_artists.is_empty() {
            artists = artists.child(none());
        }
        for (i, (artist, plays)) in st.top_artists.iter().enumerate() {
            let m = cx.entity();
            let a = artist.clone();
            let rid: SharedString = format!("st-artist-{i}").into();
            let el = line(rid, i, artist.clone(), None, *plays as i64, TAB_LIST + 30 + i as isize, window, cx);
            artists = artists.child(el.on_click(move |_, w, cx| {
                let a = a.clone();
                m.update(cx, |m, cx| {
                    let back = m.music.entry.clone();
                    m.select(Entry::Child { view: "artist".into(), value: a.clone(), artist: SharedString::default(), name: a }, w, cx);
                    m.mus.back = Some(back);
                })
            }));
        }
        // `.st-hours`: 24 columns 2 px apart, 5 rem tall, `--c-ok` at 55 %, round corners
        let max = st.hours.iter().copied().max().unwrap_or(0).max(1) as f32;
        let mut bars = div().id("st-hours").flex().items_end().gap(px(tokens::SP_2)).h(px(80.));
        for (h, v) in st.hours.iter().enumerate() {
            bars = bars.child(
                div()
                    .flex_1()
                    .h(px(80.0 * (*v as f32) / max))
                    .min_h(px(2.))
                    .rounded(px(tokens::R_4))
                    .bg(color(crate::components::kit::mix(tokens::C_OK, 0.55)))
                    .child(registry::overlay(Meta::new(format!("st-hour-{h}"), Role::Region).label(format!("{h} h: {v}")))),
            );
        }
        // `.lib-stats h3`: 12 px, semibold, upper case, muted, 6 px over what it names
        let section = |id: &str, title: &str, body: AnyElement| {
            div()
                .flex()
                .flex_col()
                .min_w(px(0.))
                .child(div().mb(px(tokens::SP_6)).child(Label::new(SharedString::from(id.to_string()), t(title).to_uppercase()).weight(gpui::FontWeight::SEMIBOLD).muted().size(tokens::FS_12)))
                .child(body)
        };
        let mut col = div()
            .id("lib-stats")
            .flex()
            .flex_col()
            .gap(px(tokens::SP_16))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .pt(px(tokens::SP_6))
            .px(px(tokens::SP_4))
            .pb(px(tokens::SP_16))
            .child(chips)
            .child(tiles)
            .child(
                div()
                    .flex()
                    .when(one_col, |d| d.flex_col())
                    .gap(px(tokens::SP_16))
                    .child(div().flex_1().flex_basis(px(0.)).min_w(px(0.)).child(section("st-h-songs", "Lo más escuchado", songs.into_any_element())))
                    .child(div().flex_1().flex_basis(px(0.)).min_w(px(0.)).child(section("st-h-artists", "Artistas", artists.into_any_element()))),
            )
            .child(section("st-h-hours", "A qué hora escuchas", bars.into_any_element()));
        if !st.new_artists.is_empty() {
            let names: Vec<String> = st.new_artists.iter().take(12).map(|s| s.to_string()).collect();
            let more = if st.new_artists.len() > 12 { "…" } else { "" };
            col = col.child(Label::new("st-new", bakin_core::i18n::tr_vars("Artistas nuevos para ti: {new_artists}{x}.", &[("new_artists", &names.join(", ")), ("x", &more)])).muted().size(tokens::FS_12));
        } else {
            // the web's empty `#st-new` still takes its 16 px gap
            col = col.child(div());
        }
        let since: SharedString = match st.since_log {
            Some(at) => bakin_core::i18n::tr_vars("Cuenta desde el {x}, cuando Bakin empezó a guardar la hora de cada tema.", &[("x", &date_text(at))]).into(),
            None => t("Bakin empieza a contar desde ahora: escucha algo y vuelve."),
        };
        col.child(Label::new("st-since", since).muted().size(tokens::FS_12)).into_any_element()
    }

    /// The menus at the pointer: a row's, ⤨'s kinds, «Repetir un tramo».
    pub fn render_music_menu(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.mus.menu.clone()?;
        let e = || cx.entity();
        let dismiss = {
            let m = e();
            move |_: &mut Window, cx: &mut gpui::App| {
                m.update(cx, |m, cx| {
                    m.mus.menu = None;
                    m.music_publish();
                    cx.notify()
                })
            }
        };
        Some(match menu {
            MusicMenu::Row { at, id } => {
                let tk = self.mus.tracks.iter().find(|t| t.id == id).cloned()?;
                let ids = vec![id.to_string()];
                let (a, b, c, d, f, g, h, k, l) = (e(), e(), e(), e(), e(), e(), e(), e(), e());
                let (i1, i2, i3, i4, i5, i6, i7, i8) = (id.clone(), tk.clone(), ids.clone(), ids.clone(), id.clone(), ids.clone(), ids.clone(), ids.clone());
                let fav = tk.fav;
                let mut cm = ContextMenu::new("row-menu", TAB_MENU, at)
                    .item(MenuItem::new("row-play", t("▶ Reproducir"), move |w, cx| {
                        let id = i1.clone();
                        a.update(cx, |m, cx| m.play_song_id(id, w, cx))
                    }))
                    .item(MenuItem::new("row-queue", t("Agregar a la cola"), move |_, cx| {
                        let tk = i2.clone();
                        b.update(cx, |m, cx| m.enqueue(vec![tk], cx))
                    }))
                    .item(MenuItem::new("row-addpl", t("Agregar a playlist…"), move |w, cx| {
                        let ids = i3.clone();
                        c.update(cx, |m, cx| m.open_add_to_playlist(ids, w, cx))
                    }))
                    .item(MenuItem::new("row-fav", if fav { t("Quitar ♥") } else { t("♥ Favorita") }, move |w, cx| {
                        let ids = i4.clone();
                        d.update(cx, |m, cx| m.set_favorite(ids, !fav, w, cx))
                    }))
                    .separator()
                    .item(MenuItem::new("row-radio", t("Radio desde este tema"), move |w, cx| {
                        let id = i5.clone();
                        f.update(cx, |m, cx| m.open_radio(id, w, cx))
                    }))
                    .item(MenuItem::new("row-clean", t("Limpiar título y artista…"), move |w, cx| {
                        let ids = i6.clone();
                        g.update(cx, |m, cx| m.open_clean(ids, w, cx))
                    }));
                if tk.yt && !tk.lossless {
                    cm = cm.item(
                        MenuItem::new("row-upgrade", t("Mejorar calidad…"), move |w, cx| {
                            let ids = i7.clone();
                            h.update(cx, |m, cx| m.open_upgrade(ids, w, cx))
                        })
                        .disabled(!self.library.queues("library_upgrade_audio")),
                    );
                }
                let rid = id.to_string();
                cm.separator()
                    .item(MenuItem::new("row-reveal", t("Mostrar en la carpeta"), move |_, cx| {
                        let id = rid.clone();
                        k.update(cx, |m, cx| {
                            if let Err(e) = m.library.music_call("library_reveal", json!({"item_id": id})) {
                                m.toast(t(&e), None, cx);
                            }
                        })
                    }))
                    .item(MenuItem::new("row-delete", t("Eliminar"), move |w, cx| {
                        let ids = i8.clone();
                        l.update(cx, |m, cx| m.ask_delete(ids, w, cx))
                    }))
                    .on_dismiss(dismiss)
                    .into_any_element()
            }
            MusicMenu::PlayerShuffle(at) => {
                let cur = self.mus.play.shuffle.then(|| self.mus.play.shuffle_kind.unwrap_or(ShuffleKind::Random));
                let mut cm = ContextMenu::new("shuffle-menu", TAB_MENU, at).min_width(17.0 * 16.0);
                for k in ShuffleKind::ALL {
                    let (name, line) = k.label();
                    let m = e();
                    cm = cm.item(
                        MenuItem::new(format!("shuffle-{}", super::player::PlayState::mode_of(k)), t(name), move |w, cx| m.update(cx, |m, cx| m.set_shuffle_kind(k, false, w, cx)))
                            .chosen(cur == Some(k))
                            .second_line(t(line)),
                    );
                }
                cm.on_dismiss(dismiss).into_any_element()
            }
            MusicMenu::Ab(at, secs) => {
                let a_at = self.mus.ab_from;
                let has = a_at.is_some() || self.mus.play.ab.is_some();
                let (a, b, c) = (e(), e(), e());
                let mut cm = ContextMenu::new("ab-menu", TAB_MENU, at)
                    .label(t("Repetir un tramo"))
                    .item(MenuItem::new("ab-a", bakin_core::i18n::tr_vars("Desde {t} (A)", &[("t", &crate::bakin::clock(secs))]), move |_, cx| a.update(cx, |m, cx| m.ab_pick("a", secs, cx))));
                if let Some(from) = a_at {
                    cm = cm.item(
                        MenuItem::new("ab-b", bakin_core::i18n::tr_vars("Hasta {t} (B)", &[("t", &crate::bakin::clock(secs))]), move |_, cx| b.update(cx, |m, cx| m.ab_pick("b", secs, cx)))
                            .disabled(secs <= from + 1.0),
                    );
                }
                if has {
                    cm = cm.item(MenuItem::new("ab-off", t("Quitar la repetición"), move |_, cx| c.update(cx, |m, cx| m.ab_pick("off", secs, cx))));
                }
                cm.on_dismiss(dismiss).into_any_element()
            }
            _ => return None,
        })
    }

    /// The player bar (`#player`): hidden without a queue.
    pub fn render_player(&mut self, narrow: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.mus.play.clone();
        if st.count == 0 {
            return None;
        }
        let tk = st.track.clone()?;
        let cover = self.now_cover();
        let fav = self.track_fav(&tk.id, tk.fav);
        let ab = match (self.mus.ab_from, st.ab) {
            (Some(a), _) => Some((a, None)),
            (None, Some((a, b))) => Some((a, Some(b))),
            _ => None,
        };
        let me = cx.entity();
        Some(
            div()
                .flex_none()
                .pb(px(super::PAD))
                .child(
                    PlayerBar::new("player", TAB_PLAYER)
                        .song(tk.shown_title(), tk.subtitle(), cover)
                        .playing(st.playing)
                        .shuffle(st.shuffle.then(|| st.shuffle_kind.unwrap_or(ShuffleKind::Random)))
                        .repeat(st.repeat.unwrap_or(crate::bakin::player_bar::Repeat::Off))
                        .fav(fav)
                        .lyrics(self.mus.lyrics_open)
                        .timer(self.sleep_line())
                        .muted(st.muted)
                        .volume(st.volume)
                        .time(st.time, st.duration)
                        .ab(ab)
                        .skip(self.mus.skip_secs)
                        .two_rows(narrow)
                        .on_action(move |a, w, cx| me.update(cx, |m, cx| m.player_action(a, w, cx))),
                )
                .into_any_element(),
        )
    }

    /// The lyrics panel, at the right; the list makes room for it.
    pub fn render_lyrics(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.mus.lyrics_open || self.view != super::View::Music {
            return None;
        }
        let vw = f32::from(window.viewport_size().width);
        let w = crate::bakin::lyrics::WIDTH.min(vw * 0.4);
        let me = cx.entity();
        let (a, b, c) = (me.clone(), me.clone(), me.clone());
        let mut panel = match self.mus.play.track.clone() {
            None => LyricsPanel::new("lyrics", TAB_LYRICS, "").empty(t("Nada sonando."), false),
            Some(tk) => {
                let p = LyricsPanel::new("lyrics", TAB_LYRICS, tk.shown_title());
                match self.lyrics_now(cx) {
                    Some(Lyrics::Synced(lines)) => {
                        let now = line_at(&lines, self.mus.play.time);
                        p.synced(&lines).now(now)
                    }
                    Some(Lyrics::Plain(text)) => p.plain(&text),
                    Some(Lyrics::Instrumental) => p.empty(t("Instrumental: sin letra."), false),
                    // while LRCLIB is asked, or what it said
                    None => match self.lyrics_note() {
                        Some(n) => p.empty(n, self.mus.ly_fetching.is_none()),
                        None => p.empty(t("Este tema no tiene letra guardada."), true),
                    },
                }
            }
        };
        let h = f32::from(window.viewport_size().height) - super::TOP_H - 2.0 * super::PAD - if self.mus.play.count > 0 { 96.0 } else { 0.0 };
        panel = panel
            .height(h.max(200.0))
            .on_seek(move |s, _, cx| a.update(cx, |m, cx| m.playback.post(json!({"cmd": "seek", "time": s})).pipe(|_| cx.notify())))
            .on_close(move |_, cx| {
                b.update(cx, |m, cx| {
                    m.mus.lyrics_open = false;
                    cx.notify()
                })
            })
            .on_fetch(move |_, cx| c.update(cx, |m, cx| m.fetch_lyrics(cx)));
        Some(div().flex_none().w(px(w)).min_h(px(0.)).child(panel).into_any_element())
    }

    /// The toasts of the music screen (with their actions), over everything.
    pub fn render_music_toasts(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.mus.toasts.items().is_empty() {
            return None;
        }
        let me = cx.entity();
        Some(
            crate::components::toast_stack("music-toast", &self.mus.toasts, |spec| {
                let label = spec.action.clone()?;
                let m = me.clone();
                let id = spec.id;
                Some(
                    Chip::new(format!("music-toast-{id}-action"), 9000 + id as isize, label)
                        .on_click(move |_, w, cx| m.update(cx, |m, cx| m.toast_action(id, w, cx)))
                        .into_any_element(),
                )
            })
            .into_any_element(),
        )
    }

    pub fn play_song_id(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("music.play_song");
        if let Some(i) = self.mus.tracks.iter().position(|t| t.id == id) {
            self.play_list(Some(i), false, window, cx);
        } else {
            let q = MusicQuery::of("songs");
            let all = self.library.music_list(&q);
            if let Some(tk) = all.into_iter().find(|t| t.id == id) {
                self.playback.post(json!({"cmd": "load", "tracks": [tk.to_player()], "start": 0, "play": true, "source": self.title().to_string()}));
            }
        }
        self.mus.menu = None;
        cx.notify();
    }

    /// «▶ Reproducir» of the selection (source «{n} temas elegidos»).
    pub fn play_selection(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let tracks: Vec<serde_json::Value> = self.selected_tracks().iter().map(|t| t.to_player()).collect();
        if tracks.is_empty() {
            return;
        }
        let source = bakin_core::i18n::tr_vars("{n} temas elegidos", &[("n", &tracks.len())]);
        self.playback.post(json!({"cmd": "load", "tracks": tracks, "start": 0, "play": true, "source": source}));
        self.exit_selecting(cx);
    }

    /// «Exportar»: Windows' save dialog, then `.m3u8`.
    pub fn export_playlist(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let name = self.library.playlists().into_iter().find(|p| p.id == id).map(|p| p.name).unwrap_or_default();
        let dir = bakin_core::paths::user_home().unwrap_or_default(); // a test copy: its BAKIN_HOME
        let rx = cx.prompt_for_new_path(&dir, Some(&format!("{name}.m3u8")));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |m, cx| match m.library.music_call("music_playlist_export", json!({"id": id.as_ref(), "path": path.to_string_lossy()})) {
                    Ok(r) => {
                        let n = r.get("count").and_then(serde_json::Value::as_u64).unwrap_or(0);
                        let p = r.get("path").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                        m.toast(bakin_core::i18n::tr_vars("Guardada: {path} ({count} temas).", &[("path", &p), ("count", &n)]), None, cx);
                    }
                    Err(e) => m.toast(t(&e), None, cx),
                });
            }
        })
        .detach();
    }
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}


/// The page head's «Álbum» / «Artista» and its line of numbers: an album's artist («Varios
/// artistas» for a compilation's card), an artist's albums, the songs and how long they last.
pub fn page_head_text(album: bool, artist: &str, tracks: &[super::music_data::MusicTrack]) -> (SharedString, String) {
    let mut meta: Vec<String> = vec![];
    if album {
        let mut who: Vec<&str> = tracks.iter().map(|t| t.artist.as_ref()).filter(|a| !a.trim().is_empty()).collect();
        who.sort_unstable();
        who.dedup();
        if !artist.is_empty() {
            meta.push(artist.to_string());
        } else if who.len() > 1 {
            meta.push(t("Varios artistas").to_string());
        } else if let Some(a) = who.first() {
            meta.push(a.to_string());
        }
    } else {
        let albums: std::collections::HashSet<String> =
            tracks.iter().filter(|t| !t.album.trim().is_empty()).map(|t| bakin_core::music::views::album_fold(&t.album)).collect();
        if !albums.is_empty() {
            meta.push(bakin_core::i18n::tn("{n} álbum", "{n} álbumes", albums.len() as i64, &[]));
        }
    }
    meta.push(bakin_core::i18n::tn("{n} tema", "{n} temas", tracks.len() as i64, &[]));
    let secs: f64 = tracks.iter().filter_map(|t| t.duration).sum();
    if secs >= 60.0 {
        let mins = (secs / 60.0).round() as i64;
        meta.push(if mins >= 60 {
            bakin_core::i18n::tr_vars("{h} h {m} min", &[("h", &(mins / 60)), ("m", &(mins % 60))])
        } else {
            bakin_core::i18n::tr_vars("{m} min", &[("m", &mins)])
        });
    }
    (t(if album { "Álbum" } else { "Artista" }), meta.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::page_head_text;
    use crate::main_window::music_data::MusicTrack;

    // QA C928: the album's and the artist's page say what they are and their numbers
    #[test]
    fn a_page_head_counts_songs_albums_and_time() {
        let tk = |artist: &str, album: &str, d: f64| MusicTrack { artist: artist.into(), album: album.into(), duration: Some(d), ..MusicTrack::default() };
        let songs = [tk("Kanye West", "808s", 1800.0), tk("Kanye West feat. Mr Hudson", "808S", 1500.0), tk("Kanye West", "Graduation", 600.0)];
        assert_eq!(page_head_text(false, "", &songs).1, "2 álbumes · 3 temas · 1 h 5 min");
        assert_eq!(page_head_text(true, "Kanye West", &songs[..1]).1, "Kanye West · 1 tema · 30 min");
        let wire = [tk("Tom Waits", "Wire", 100.0), tk("Steve Earle", "Wire", 30.0)];
        assert_eq!(page_head_text(true, "", &wire), ("Álbum".into(), "Varios artistas · 2 temas · 2 min".into()));
        assert_eq!(page_head_text(false, "", &[tk("X", "", 20.0)]).1, "1 tema");
    }
}