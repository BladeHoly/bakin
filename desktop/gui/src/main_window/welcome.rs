//! The first-run guide (PLAN-1.0 α7 P10, PAR §19; `#welcome-dialog`, QA C102): a new Bakin (none
//! of `settings::USED_MARKS` in its data folder) opens it once.
//!
//! 1. The language (changeable as many times as wanted: the web listened only once) and where
//!    downloads go («Cambiar…»).
//! 2. «¿Ya tienes música en esta PC?»: folders added show in a list, each with «Quitar» (a wrong
//!    folder is undone right there).
//! 3. Where each thing is.
//! 4. What leaves this PC (the privacy notice, SEC §9/§12.4): which service gets what, and when;
//!    the optional ones say they're off until turned on. No telemetry.
//!
//! «Saltar» (any step) or «Empezar» end it for good: `ui-settings.json` is written, which makes
//! the data folder a used one. Esc and a click outside are «Saltar» too. In a test copy it shows
//! only with `BAKIN_WELCOME=1` (the smoke's other windows start on a fresh folder).

use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString, Window};
use serde_json::json;

use super::settings_view::para;
use super::{t, MainWindow, View};
use crate::components::{Button, Chip, Dialog, Label, Select};
use crate::{color, tokens};

pub const STEPS: usize = 4;

/// The privacy notice: (who, what is sent, when).
pub const PRIVACY: [(&str, &str, &str); 8] = [
    ("Wallhaven", "lo que buscas; tu clave de API solo si la pones", "al buscar, bajar o seguir fondos"),
    ("Los sitios que bajas (vía yt-dlp)", "el enlace; tus cookies de ese sitio solo si el preset las usa", "al analizar o bajar"),
    ("YouTube Music", "lo que buscas", "en «Buscar música»"),
    ("Spotify", "el enlace de la lista (se presenta como un navegador para leer la página pública)", "al pegar un enlace de Spotify"),
    ("LRCLIB", "título, artista, álbum y duración", "solo si prendes «Buscar letras en LRCLIB»"),
    ("MusicBrainz y Cover Art Archive", "título, artista y duración de los temas que elijas; la portada se pide por el disco encontrado", "solo si prendes «Consultar MusicBrainz»"),
    ("GitHub", "la versión de Bakin", "al buscar actualizaciones e instalar herramientas"),
    ("Tu red de casa", "tu biblioteca, a quien tenga el código", "solo si prendes «En tu casa»"),
];

/// The setting behind a [`PRIVACY`] row that's off until the user turns it on.
pub fn privacy_switch(who: &str) -> Option<&'static str> {
    match who {
        "LRCLIB" => Some("lyrics_online"),
        "MusicBrainz y Cover Art Archive" => Some("musicbrainz"),
        "Tu red de casa" => Some("lan_enabled"),
        _ => None,
    }
}

/// A folder in `.welcome-row code` (which wraps anywhere): a zero-width space after each
/// separator lets the line break there, so a long path fills the box instead of leaving «C:»
/// alone on the first line (B13 final d, QA C863). The probe still reads the real path.
fn path_para(id: &'static str, path: String) -> AnyElement {
    let shown = path.replace('\\', "\\\u{200B}").replace('/', "/\u{200B}");
    div()
        .relative()
        .min_w(px(0.))
        .text_size(px(tokens::FS_13))
        .line_height(px((tokens::FS_13 * 1.4).round()))
        .text_color(color(tokens::GM_INK))
        .child(shown)
        .child(crate::registry::overlay(crate::registry::Meta::new(id, crate::registry::Role::Label).label(path)))
        .into_any_element()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Welcome {
    pub step: usize,
    /// The music folders added here (ids, shown paths).
    pub folders: Vec<(SharedString, String)>,
    pub note: Option<SharedString>,
}

/// Whether the guide shows on this start.
pub fn should_show(data_dir: &std::path::Path) -> bool {
    let test = crate::window::is_test_copy();
    bakin_core::settings::first_run(data_dir) && (!test || std::env::var("BAKIN_WELCOME").is_ok_and(|v| v == "1"))
}

impl MainWindow {
    /// Opens the guide if this is a new Bakin (the app calls it once, after the window opened).
    pub fn welcome_if_first_run(&mut self, cx: &mut Context<Self>) {
        if should_show(&self.host.data_dir()) {
            self.welcome = Some(Welcome { step: 1, ..Default::default() });
            self.did("bienvenida");
            cx.notify();
        }
    }

    pub fn welcome_step(&mut self, step: usize, cx: &mut Context<Self>) {
        if let Some(w) = self.welcome.as_mut() {
            w.step = step.clamp(1, STEPS);
            w.note = None;
        }
        cx.notify();
    }

    /// «Saltar» or «Empezar»: never again (`ui-settings.json` written: a used Bakin).
    pub fn welcome_done(&mut self, finished: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(w) = self.welcome.take() else { return };
        let data = self.host.data_dir();
        if self.host.writable() {
            let s = self.settings_mem.clone().unwrap_or_else(|| bakin_core::settings::load(&data));
            let _ = bakin_core::settings::save(&data, &s);
        }
        self.did(if finished { "bienvenida: empezar" } else { "bienvenida: saltar" });
        if !w.folders.is_empty() {
            self.set_view(View::Music, window, cx);
        }
        cx.notify();
    }

    /// The language now (the guide redraws in it).
    pub fn welcome_lang(&mut self, lang: &str, cx: &mut Context<Self>) {
        let data = self.host.data_dir();
        let changes = json!({"lang": lang});
        let changes = changes.as_object().expect("object");
        if self.host.writable() {
            let _ = bakin_core::settings::set(&data, changes);
        } else {
            let mut v = self.settings_mem.clone().unwrap_or_else(|| bakin_core::settings::load(&data));
            let _ = bakin_core::settings::apply(&mut v, changes);
            self.settings_mem = Some(v);
        }
        self.did(format!("bienvenida: idioma {lang}"));
        self.set_language(lang, cx);
    }

    /// The download folder, from step 1 (nothing to move yet on a new Bakin).
    pub fn welcome_out_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let data = self.host.data_dir();
        let mut v = self.settings_mem.clone().unwrap_or_else(|| bakin_core::settings::load(&data));
        let r = bakin_core::settings::set_out_dir(&data, &mut v, &dir);
        match r {
            Ok(()) => {
                if self.host.writable() {
                    let _ = bakin_core::settings::save(&data, &v);
                } else {
                    self.settings_mem = Some(v);
                }
                self.did(format!("bienvenida: carpeta {}", dir.display()));
            }
            Err(e) => {
                if let Some(w) = self.welcome.as_mut() {
                    w.note = Some(t(&e));
                }
            }
        }
        cx.notify();
    }

    pub fn welcome_add_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let r = self.library.add_folder(&dir, false);
        let Some(w) = self.welcome.as_mut() else { return };
        match r {
            Ok(id) => {
                if !w.folders.iter().any(|(i, _)| *i == id) {
                    w.folders.push((id, dir.display().to_string()));
                }
                w.note = None;
            }
            Err(e) => w.note = Some(e.into()),
        }
        cx.notify();
    }

    /// «Quitar»: the folder leaves the library again (its files are never touched).
    pub fn welcome_remove_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.library.remove_folder(id);
        if let Some(w) = self.welcome.as_mut() {
            w.folders.retain(|(i, _)| i.as_ref() != id);
        }
        self.did(format!("bienvenida: quitada {id}"));
        cx.notify();
    }

    fn welcome_out_text(&self) -> String {
        let data = self.host.data_dir();
        let v = self.settings_mem.clone().unwrap_or_else(|| bakin_core::settings::load(&data));
        v.get("out_dir").and_then(|x| x.as_str()).unwrap_or_default().to_string()
    }

    pub(super) fn render_welcome(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.welcome.clone()?;
        #[cfg(feature = "probe")]
        crate::probe::publish("welcome", json!({"step": w.step, "folders": w.folders.iter().map(|f| f.1.clone()).collect::<Vec<_>>(), "lang": bakin_core::i18n::lang().code()}));
        let mut body = div().flex().flex_col().gap(px(tokens::SP_8)).min_w(px(0.));
        // `.welcome-step h3`: 16 px, 16 px over it and 6 under (the column's 8 counts)
        let h3 = |id: &str, text: SharedString| div().pt(px(tokens::SP_8)).child(Label::new(SharedString::from(id.to_string()), text).weight(FontWeight::SEMIBOLD).size(tokens::FS_16));
        match w.step {
            1 => {
                let me = cx.entity();
                let me2 = cx.entity();
                let lang = bakin_core::i18n::lang().code();
                body = body
                    .child(para("welcome-lead", t("Bakin junta tu música y tus fondos de pantalla, los baja de internet y los reproduce. Cuatro pasos y listo."), true, tokens::FS_14))
                    .child(div().flex().items_center().gap(px(tokens::SP_10)).child(Label::new("welcome-lang-label", t("Idioma")).size(tokens::FS_14).muted()).child(Select::new("welcome-lang", 501, t("Idioma")).option("es", "Español").option("en", "English").value(lang).on_change(move |v, _, cx| {
                        let v = v.to_string();
                        me.update(cx, |m, cx| m.welcome_lang(&v, cx))
                    })))
                    .child(h3("welcome-h-out", t("¿Dónde guardamos lo que bajes?")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(tokens::SP_10))
                            // `.welcome-row code`: the folder in a box that wraps it anywhere
                            .child(div().flex_1().flex_basis(px(224.)).min_w(px(0.)).px(px(tokens::SP_10)).py(px(tokens::SP_8)).rounded(px(tokens::R_12)).bg(color(tokens::C_FILL_2)).font(crate::components::mono_font()).child(path_para("welcome-out", self.welcome_out_text())))
                            .child(Chip::new("welcome-out-pick", 502, t("Cambiar…")).on_click(move |_, _, cx| {
                                let pick = super::settings::pick_download_folder(cx);
                                let me = me2.clone();
                                cx.spawn(async move |cx| {
                                    if let Some(p) = pick.await {
                                        let _ = me.update(cx, |m, cx| m.welcome_out_dir(p, cx));
                                    }
                                })
                                .detach();
                            })),
                    )
                    .child(para("welcome-out-hint", t("Bakin arma ahí una carpeta por tipo (Música, Videos, Wallhaven…). Se puede cambiar después en Configuración › Descargas."), true, tokens::FS_12));
            }
            2 => {
                let me = cx.entity();
                body = body.child(h3("welcome-h-music", t("¿Ya tienes música en esta PC?"))).child(para("welcome-music-lead", t("Agrega tus carpetas y aparecen en Música, con sus portadas. Bakin no mueve ni cambia tus archivos."), true, tokens::FS_14));
                for (i, (id, path)) in w.folders.iter().enumerate() {
                    let me = cx.entity();
                    let id = id.to_string();
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SP_8))
                            .child(div().flex_1().min_w(px(0.)).child(para(format!("welcome-folder-{i}"), path.clone(), true, tokens::FS_14)))
                            .child(Chip::new(format!("welcome-folder-{i}-remove"), 510 + i as isize, t("Quitar")).on_click(move |_, _, cx| me.update(cx, |m, cx| m.welcome_remove_folder(&id, cx)))),
                    );
                }
                // as wide as its words, not the whole row (B13 final d, QA C863)
                body = body.child(div().flex().child(Chip::new("welcome-add", 503, t("Agregar una carpeta…")).on_click(move |_, _, cx| {
                    let pick = super::pick_folder(t("Agregar una carpeta con música"), cx);
                    let me = me.clone();
                    cx.spawn(async move |cx| {
                        if let Some(p) = pick.await {
                            let _ = me.update(cx, |m, cx| m.welcome_add_folder(p, cx));
                        }
                    })
                    .detach();
                })));
            }
            3 => {
                body = body.child(h3("welcome-h-map", t("Dónde está cada cosa")));
                for (i, (what, where_)) in [
                    ("Imágenes", "Tus fotos y fondos; clic derecho › «Poner de fondo»."),
                    ("Música", "Tu biblioteca, playlists y mixes. El reproductor sigue sonando con la ventana cerrada."),
                    ("Descargar", "Pega un enlace en la búsqueda de arriba, o busca en YouTube Music y en Wallhaven."),
                    ("Configuración", "El engranaje: sonido, fondos, cuentas y el celular («En tu casa»)."),
                ]
                .iter()
                .enumerate()
                {
                    // `.welcome-map`: a two-column list, the name bold, what it is muted
                    body = body.child(div().flex().gap(px(tokens::SP_16)).child(div().flex_none().w(px(104.)).child(Label::new(format!("welcome-map-{i}"), t(what)).weight(FontWeight::SEMIBOLD).size(tokens::FS_14))).child(div().flex_1().min_w(px(0.)).child(para(format!("welcome-map-{i}-what"), t(where_), true, tokens::FS_14))));
                }
            }
            _ => {
                body = body.child(h3("welcome-h-privacy", t("Qué sale de tu PC"))).child(para("welcome-privacy-lead", t("Bakin no manda nada a nadie por su cuenta: sin cuentas propias ni estadísticas de uso. Esto es lo único que sale, y cuándo:"), true, tokens::FS_14));
                for (i, (who, what, when)) in PRIVACY.iter().enumerate() {
                    body = body.child(
                        div()
                            .id(SharedString::from(format!("privacy-{i}")))
                            .relative()
                            .child(crate::registry::overlay(crate::registry::Meta::new(format!("privacy-{i}"), crate::registry::Role::Region)))
                            .flex()
                            .flex_col()
                            .px(px(tokens::SP_8))
                            .py(px(tokens::SP_4))
                            .rounded(px(tokens::R_8))
                            .bg(color(tokens::C_FILL_1))
                            .child(Label::new(format!("privacy-{i}-who"), t(who)).weight(FontWeight::SEMIBOLD).size(tokens::FS_13))
                            .child(para(format!("privacy-{i}-what"), format!("{} · {}", t(what), t(when)), true, tokens::FS_12)),
                    );
                }
                body = body.child(Label::new("welcome-privacy-more", t("Los detalles están en SECURITY.md, junto a Bakin.")).muted().size(tokens::FS_12));
            }
        }
        if let Some(n) = &w.note {
            body = body.child(para("welcome-note", n.clone(), false, tokens::FS_12));
        }
        body = body.child(Label::new("welcome-step", bakin_core::i18n::tr_vars("Paso {n} de {total}", &[("n", &w.step), ("total", &STEPS)])).muted().size(tokens::FS_12));
        let (skip, back, next, cancel) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let step = w.step;
        let mut d = Dialog::new("welcome", t("Te damos la bienvenida a Bakin")).body(body).button(Chip::new("welcome-skip", 520, t("Saltar")).plain(true).on_click(move |_, window, cx| skip.update(cx, |m, cx| m.welcome_done(false, window, cx))));
        if step > 1 {
            d = d.button(Chip::new("welcome-back", 521, t("Atrás")).plain(true).on_click(move |_, _, cx| back.update(cx, |m, cx| m.welcome_step(step - 1, cx))));
        }
        let last = step >= STEPS;
        d = d
            .button(Button::new("welcome-next", 522, if last { t("Empezar") } else { t("Siguiente") }).primary(true).on_click(move |_, window, cx| {
                next.update(cx, |m, cx| if last { m.welcome_done(true, window, cx) } else { m.welcome_step(step + 1, cx) })
            }))
            .on_cancel(move |window, cx| cancel.update(cx, |m, cx| m.welcome_done(false, window, cx)));
        Some(d.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// «Qué sale de tu PC» (the welcome and Configuración › General) names every online lookup with
    /// exactly what it sends and the switch that keeps it off (β part 7, QA C567).
    #[test]
    fn the_privacy_list_says_what_the_lookups_send() {
        let row = |who: &str| PRIVACY.iter().find(|r| r.0 == who).copied().unwrap_or_else(|| panic!("{who}"));
        let (who, what, when) = row("MusicBrainz y Cover Art Archive");
        assert!(what.starts_with("título, artista y duración") && what.contains("portada"), "{what}");
        assert!(when.contains("«Consultar MusicBrainz»"));
        for s in [who, what] {
            assert!(bakin_core::i18n::english_of(s).is_some(), "{s}");
        }
        let (_, what, when) = row("LRCLIB");
        assert_eq!(what, "título, artista, álbum y duración");
        assert!(when.contains("«Buscar letras en LRCLIB»"));
        assert_eq!(privacy_switch("MusicBrainz y Cover Art Archive"), Some("musicbrainz"));
        assert_eq!(privacy_switch("LRCLIB"), Some("lyrics_online"));
        assert_eq!(privacy_switch("Tu red de casa"), Some("lan_enabled"));
        assert_eq!(privacy_switch("GitHub"), None);
    }
}
