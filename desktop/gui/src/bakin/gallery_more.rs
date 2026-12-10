//! The second batch of pieces in the gallery and the comparison (QA C184–C187): the viewer,
//! Wallhaven's justified grid, the queue you reorder, the downloads' ring and pause banner, the
//! catalogue's rows and tiles, the Spotify row, Convertir's drop zone, the cover stand-in, «Ver el
//! registro», the password field and the toasts with a key. Their state lives in [`More`].

use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, Context, IntoElement, SharedString, Window};
use gpui_kit::component::input::InputState;

use super::catalog::{CatalogSong, CatalogTile, TileKind};
use super::cover::Cover;
use super::disclosure::Disclosure;
use super::drop_zone::DropZone;
use super::gallery::BakinGallery;
use super::pause_banner::{can_resume, why_text, PauseBanner};
use super::progress_ring::ProgressRing;
use super::queue::{apply, QueueEdit, QueueList};
use super::spotify_row::{Match, SpotifyRow};
use super::viewer::{PhotoViewer, ViewerAction};
use super::wallhaven_grid::{ratio, WallhavenGrid, WhItem};
use super::{sample, REM};
use crate::components::{toast_stack, Chip, Log, LogLine, PasswordField, Tone, Toasts};
use crate::{images, tokens};

/// The new pieces, by the name `--piece` and the reference pages use.
pub const MORE: [&str; 12] = [
    "viewer",
    "wallhaven-grid",
    "queue",
    "progress-ring",
    "pause-banner",
    "catalog",
    "spotify-row",
    "drop-zone",
    "cover",
    "disclosure",
    "password",
    "toasts",
];

pub fn more_size(name: &str) -> Option<(f32, f32)> {
    Some(match name {
        "viewer" => (1000.0, 640.0),
        "wallhaven-grid" => (940.0, 420.0),
        "queue" => (640.0, 330.0),
        "progress-ring" => (300.0, 120.0),
        "pause-banner" => (720.0, 180.0),
        "catalog" => (760.0, 520.0),
        "spotify-row" => (1000.0, 260.0),
        "drop-zone" => (760.0, 400.0),
        "cover" => (520.0, 220.0),
        "disclosure" => (640.0, 380.0),
        "password" => (560.0, 160.0),
        "toasts" => (640.0, 220.0),
        _ => return None,
    })
}

/// (ratio source size) of the Wallhaven sample: wide, tall, ultrawide, square…
const WH: [(u32, u32, &str); 9] = [
    (3840, 2160, "3840x2160"),
    (2560, 1440, "2560x1440"),
    (1080, 1920, "1080x1920"),
    (5120, 1440, "5120x1440"),
    (1920, 1200, "1920x1200"),
    (2048, 2048, "2048x2048"),
    (3440, 1440, "3440x1440"),
    (2560, 1600, "2560x1600"),
    (1440, 2560, "1440x2560"),
];

/// The state of the second batch.
pub struct More {
    pub viewer_index: usize,
    pub viewer_fav: bool,
    pub viewer_details: bool,
    pub wh_picked: Vec<bool>,
    pub queue: Vec<usize>,
    pub cat_ticked: [bool; 3],
    pub sp_ticked: [bool; 3],
    pub sp_pick: Option<usize>,
    pub dropped: usize,
    pub log_open: bool,
    pub pw_revealed: bool,
    pub toasts: Toasts,
    pub toast_n: usize,
}

impl More {
    pub fn new(preview: bool) -> Self {
        let mut toasts = Toasts::default();
        if preview {
            toasts.show("Se borró «Domingo tranquilo».", None, Some("Deshacer"), None);
            toasts.show("Listo: 3 fondos nuevos", Some("done-wallhaven"), Some("Ver"), None);
        }
        Self {
            viewer_index: 2,
            viewer_fav: true,
            viewer_details: preview,
            wh_picked: (0..WH.len()).map(|i| preview && i == 1).collect(),
            queue: (0..6).collect(),
            cat_ticked: [preview, false, false],
            sp_ticked: [preview, false, false],
            sp_pick: None,
            dropped: 0,
            log_open: preview,
            pw_revealed: false,
            toasts,
            toast_n: 0,
        }
    }
}

impl BakinGallery {
    fn show_toast(&mut self, text: String, key: Option<&str>, action: Option<&str>, cx: &mut Context<Self>) {
        let (id, generation) = self.more.toasts.show(text, key, action, Some(Duration::from_secs(6)));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let _ = this.update(cx, |g, cx| {
                g.more.toasts.expire(id, generation);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// One of the second batch, by name.
    pub(crate) fn render_more(&self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let preview = self.preview;
        let m = &self.more;
        Some(match name {
            "viewer" => {
                let this = cx.entity();
                PhotoViewer::new("viewer", 1500, images::sample_key(10 + m.viewer_index % 4), (3840.0, 2160.0), format!("atardecer-{}.jpg", m.viewer_index + 1))
                    .at(m.viewer_index, 120)
                    .fav(m.viewer_fav)
                    .details(m.viewer_details)
                    .meta(vec!["Fondos".into(), "Imagen · 3840×2160 · 4,2 MB".into(), "12 oct 2026, 21:40".into(), format!("{} de 120", m.viewer_index + 1).into()])
                    .tags(vec!["paisaje".into(), "costa".into()])
                    .area(960.0, 600.0)
                    .on_action(move |a, _, cx| {
                        this.update(cx, |g, cx| {
                            match &a {
                                ViewerAction::Prev => g.more.viewer_index = g.more.viewer_index.saturating_sub(1),
                                ViewerAction::Next => g.more.viewer_index = (g.more.viewer_index + 1).min(119),
                                ViewerAction::Fav => g.more.viewer_fav = !g.more.viewer_fav,
                                ViewerAction::Details => g.more.viewer_details = !g.more.viewer_details,
                                _ => {}
                            }
                            g.note(format!("viewer {a:?}"), cx)
                        })
                    })
                    .into_any_element()
            }
            "wallhaven-grid" => {
                let items = WH
                    .iter()
                    .enumerate()
                    .map(|(i, (w, h, res))| WhItem { picture: images::sample_key(10 + i % 4), res: (*res).into(), ratio: ratio(Some(*w), Some(*h)), picked: m.wh_picked[i], have: i == 4, marks: None })
                    .collect();
                let (a, b) = (cx.entity(), cx.entity());
                WallhavenGrid::new("wh", 1600, 900.0, items)
                    .hovered(if preview { Some(3) } else { None })
                    .on_pick(move |i, _, cx| a.update(cx, |g, cx| {
                        g.more.wh_picked[i] = !g.more.wh_picked[i];
                        g.note(format!("wh pick {i}"), cx)
                    }))
                    .on_zoom(move |i, _, cx| b.update(cx, |g, cx| g.note(format!("wh zoom {i}"), cx)))
                    .into_any_element()
            }
            "queue" => {
                let this = cx.entity();
                let mut q = QueueList::new("queue", 1700);
                for &n in &m.queue {
                    let s = sample::song(n);
                    q = q.row(s.title.clone(), s.artist.clone(), s.cover.clone(), super::clock(s.duration));
                }
                if preview {
                    q = q.preview(3, 1);
                }
                div()
                    .w(px(600.))
                    .child(q.on_edit(move |e, _, cx| {
                        this.update(cx, |g, cx| {
                            if !matches!(e, QueueEdit::Jump(_)) {
                                apply(&mut g.more.queue, e);
                            }
                            g.note(format!("queue {e:?}"), cx)
                        })
                    }))
                    .into_any_element()
            }
            "progress-ring" => {
                let (a, b) = (cx.entity(), cx.entity());
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SP_16))
                    .child(ProgressRing::new("ring", 1800, Some(0.63), 4).on_click(move |_, cx| a.update(cx, |g, cx| g.note("ring open", cx))))
                    .child(ProgressRing::new("ring-wait", 1801, None, 1).paused(Some("Límite diario alcanzado.".into())).on_click(move |_, cx| b.update(cx, |g, cx| g.note("ring open", cx))))
                    .into_any_element()
            }
            "pause-banner" => {
                let this = cx.entity();
                let blocked = "YouTube respondió 429: vamos más despacio.";
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_12))
                    .w(px(680.))
                    .child(PauseBanner::new("banner-wait", 1900, "Descargas en pausa:", why_text(Some(blocked), Some("hoy a las 23:10"))).resumable(can_resume(blocked)))
                    .child(
                        PauseBanner::new("banner-user", 1901, "Música en pausa:", why_text(Some(super::pause_banner::USER_PAUSE), None))
                            .by_user(true)
                            .on_resume(move |_, cx| this.update(cx, |g, cx| g.note("banner resume", cx))),
                    )
                    .into_any_element()
            }
            "catalog" => {
                let rows = [("Luces de la avenida", "Los Faroles · Noches largas", "3:34", Some(0), false, true), ("Marea baja", "Clara Ríos · Costa", "3:07", None, true, true), ("Kilómetro cero", "Mateo Vidal · Ruta 3", "4:02", Some(7), false, false)];
                let mut col = div().flex().flex_col().gap(px(tokens::SP_2)).w(px(720.));
                for (i, (t, l, d, pic, have, avail)) in rows.into_iter().enumerate() {
                    let this = cx.entity();
                    col = col.child(
                        CatalogSong::new(SharedString::from(format!("cat-{i}")), 2000 + i as isize, t, l, d)
                            .picture(pic.map(images::sample_key))
                            .ticked(m.cat_ticked[i])
                            .have(have)
                            .explicit(i == 0)
                            .available(avail)
                            .on_tick(move |v, _, cx| this.update(cx, |g, cx| {
                                g.more.cat_ticked[i] = v;
                                g.note(format!("cat tick {i} {v}"), cx)
                            })),
                    );
                }
                let mut tiles = div().flex().gap(px(tokens::SP_10)).mt(px(tokens::SP_12));
                for (i, (k, n, l, pic)) in [(TileKind::Album, "Noches largas", "Álbum · Los Faroles · 2021 · 12 temas", Some(20)), (TileKind::Artist, "Clara Ríos", "Artista", Some(21)), (TileKind::Playlist, "Para correr", "Playlist · 42 temas", None)].into_iter().enumerate() {
                    let this = cx.entity();
                    tiles = tiles.child(CatalogTile::new(SharedString::from(format!("cat-tile-{i}")), 2010 + i as isize, k, n, l, 160.0).picture(pic.map(images::sample_key)).on_open(move |_, cx| this.update(cx, |g, cx| g.note(format!("cat open {i}"), cx))));
                }
                col.child(tiles).into_any_element()
            }
            "spotify-row" => {
                let others: Vec<SharedString> = vec!["Luces de la avenida · Los Faroles · 3:34".into(), "Luces de la avenida (en vivo) · Los Faroles · 4:10".into(), "Luces de la avenida · Banda Sintética · 3:30".into()];
                let picked = m.sp_pick.map(|i| others[i].clone());
                let (a, b) = (cx.entity(), cx.entity());
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_4))
                    .w(px(960.))
                    .child(
                        SpotifyRow::new(
                            "sp-0",
                            2100,
                            "Luces de la avenida",
                            "Los Faroles · 3:34",
                            Match::Found {
                                title: picked.clone().unwrap_or_else(|| "Luces de la avenida (en vivo)".into()),
                                line: if picked.is_some() { "elegido a mano".into() } else { "Los Faroles · 4:10 · otra duración".into() },
                            },
                        )
                        .ticked(m.sp_ticked[0])
                        .doubt(m.sp_pick.is_none())
                        .others(others)
                        .on_tick(move |v, _, cx| a.update(cx, |g, cx| {
                            g.more.sp_ticked[0] = v;
                            g.note(format!("sp tick {v}"), cx)
                        }))
                        .on_pick(move |i, _, cx| b.update(cx, |g, cx| {
                            g.more.sp_pick = Some(i);
                            g.more.sp_ticked[0] = true;
                            g.note(format!("sp pick {i}"), cx)
                        })),
                    )
                    .child(SpotifyRow::new("sp-1", 2110, "Marea baja", "Clara Ríos · 3:07", Match::Found { title: "Marea baja".into(), line: "Clara Ríos · 3:07".into() }).have(true))
                    .child(SpotifyRow::new("sp-2", 2120, "Una canción rarísima", "Nadie · 2:01", Match::Pending))
                    .into_any_element()
            }
            "drop-zone" => {
                let (a, b) = (cx.entity(), cx.entity());
                div()
                    .w(px(720.))
                    .h(px(360.))
                    .child(
                        DropZone::new("drop", 2200)
                            .over(preview)
                            .chips(crate::components::Chip::new("drop-add", 2200, "Agregar archivos…").on_click(move |_, _, cx| b.update(cx, |g, cx| g.note("drop add", cx))).into_any_element())
                            .on_files(move |files, _, cx| a.update(cx, |g, cx| {
                                g.more.dropped += files.len();
                                g.note(format!("drop {}", files.len()), cx)
                            })),
                    )
                    .into_any_element()
            }
            "cover" => div()
                .flex()
                .items_end()
                .gap(px(tokens::SP_16))
                .child(Cover::new("cover-row", None, 2.2 * REM).icon(Some(0.5)))
                .child(Cover::new("cover-row-pic", Some(images::sample_key(0)), 2.2 * REM))
                .child(Cover::new("cover-player", None, 44.0).radius(tokens::R_12).icon(Some(0.5)))
                .child(Cover::new("cover-group", None, 160.0).radius(tokens::R_12).icon(Some(0.34)))
                .child(Cover::new("cover-artist", None, 120.0).round(true).icon(None))
                .into_any_element(),
            "disclosure" => {
                let this = cx.entity();
                div()
                    .w(px(600.))
                    .child(
                        Disclosure::new("activity", 2300, "Ver el registro", m.log_open)
                            .on_toggle(move |v, _, cx| this.update(cx, |g, cx| {
                                g.more.log_open = v;
                                g.note(format!("log {v}"), cx)
                            }))
                            .child(
                                Log::new("log")
                                    .line(LogLine::new("21:40", "Bajando «Luces de la avenida»…").tone(Tone::Info))
                                    .line(LogLine::new("21:41", "Listo: Luces de la avenida").tone(Tone::Success))
                                    .line(LogLine::new("21:43", "El video es privado: no se puede bajar.").tone(Tone::Danger)),
                            )
                            .child(div().text_size(px(tokens::FS_12)).text_color(crate::color(tokens::GM_INK_MUTED)).child("Registro detallado (sin secretos): C:\\Bakin\\bakin.log")),
                    )
                    .into_any_element()
            }
            "password" => {
                let state = window.use_keyed_state(gpui::ElementId::Name("pw-state".into()), cx, |w, cx| InputState::new(w, cx).masked(true).placeholder("Clave de API").default_value("demo-0123456789abcdef"));
                let this = cx.entity();
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_8))
                    .child(
                        PasswordField::new("wh-key", 2400, "Clave de API de Wallhaven", &state).revealed(m.pw_revealed).on_reveal(move |v, _, cx| this.update(cx, |g, cx| {
                            g.more.pw_revealed = v;
                            g.note(format!("pw reveal {v}"), cx)
                        })),
                    )
                    .child(div().text_size(px(tokens::FS_12)).text_color(crate::color(tokens::GM_INK_MUTED)).child("Sin clave: solo lo público."))
                    .into_any_element()
            }
            "toasts" => {
                let (a, b) = (cx.entity(), cx.entity());
                let stack = toast_stack("toast", &m.toasts, |t| {
                    let label = t.action.clone()?;
                    let (id, this) = (t.id, cx.entity());
                    Some(
                        Chip::new(SharedString::from(format!("toast-{id}-action")), 2510 + id as isize, label.clone())
                            .on_click(move |_, _, cx| this.update(cx, |g, cx| {
                                g.more.toasts.dismiss(id);
                                g.note(format!("toast action {label}"), cx)
                            }))
                            .into_any_element(),
                    )
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_8))
                    .w(px(600.))
                    .child(
                        div()
                            .flex()
                            .gap(px(tokens::SP_8))
                            .child(Chip::new("toast-show", 2500, "Mostrar un aviso").on_click(move |_, _, cx| a.update(cx, |g, cx| {
                                g.more.toast_n += 1;
                                let n = g.more.toast_n;
                                g.show_toast(format!("Se borró la lista {n}."), None, Some("Deshacer"), cx)
                            })))
                            .child(Chip::new("toast-key", 2501, "Otro listo (misma clave)").on_click(move |_, _, cx| b.update(cx, |g, cx| {
                                g.more.toast_n += 1;
                                let n = g.more.toast_n;
                                g.show_toast(format!("Listo: {n} fondos nuevos"), Some("done-wallhaven"), Some("Ver"), cx)
                            }))),
                    )
                    .child(div().relative().h(px(150.)).w_full().child(stack))
                    .into_any_element()
            }
            _ => return None,
        })
    }
}
