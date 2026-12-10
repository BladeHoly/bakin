//! Configuración › General › «Copia de seguridad» and › «En tu casa» (PLAN-1.0 α7 P3, P7b; β):
//! what the window shows and asks; the work is the app's ([`BackupOps`], [`HomeOps`]: the
//! `bakin_core::backup` and `bakin_core::lan` of the native binary), always off the window's thread.
//!
//! What the user wants (the general questions first):
//! * From a backup: to keep what they built safe and bring it back on this or another PC, without
//!   fear of breaking what's here. So export asks only where; import shows first what the copy
//!   brings (and what would act on its own), warns instead of refusing (another version, a copy
//!   imported already, a damaged file), never deletes, and can be undone — asking first when
//!   something changed since (C420–C425).
//! * From «En tu casa»: to send a link or listen from the phone without a cloud. Bakin limits it
//!   to the home network (that's the safety), so it says plainly when the phone can't get there
//!   (another network, no private address), how the code works and what a wrong code does
//!   (C430–C436).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString, Window};
use serde_json::{json, Value};

use super::settings_view::{hint, para, row};
use super::{t, MainWindow};
use crate::bakin::qr::QrBlock;
use crate::components::{Button, Chip, Label, Note, Tone, ToggleRow};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// The app's backups (`bakin_core::backup`). Every call may take a while: run off the window.
pub trait BackupOps: Send + Sync {
    /// The zip into this folder (or this .zip): `{"path", "files", "size"}`.
    fn export(&self, dest: &Path) -> Result<Value, String>;
    /// What a copy holds and what to say about it (`backup::inspect`).
    fn inspect(&self, zip: &Path) -> Result<Value, String>;
    /// Merges it (safety copy and undo journal first): what changed.
    fn import(&self, zip: &Path) -> Result<Value, String>;
    /// The last import that can be undone, if any.
    fn last(&self) -> Option<Value>;
    /// Files that changed since that import (undoing puts them back too).
    fn undo_check(&self) -> Result<Vec<String>, String>;
    fn undo(&self) -> Result<Value, String>;
}

/// The app's home server (`bakin_core::lan`): `{"running", "url", "code", "private", "loopback",
/// "error"}` from each call.
pub trait HomeOps: Send + Sync {
    fn status(&self) -> Value;
    /// On or off; saves `lan_enabled` only when it really started (or stopped).
    fn set(&self, on: bool) -> Value;
    /// A new code: every phone has to pair again.
    fn new_code(&self) -> Value;
}

/// What the backup part of General shows.
#[derive(Default)]
pub struct BackupUi {
    /// Exporting, reading or importing (what for the line).
    pub busy: Option<&'static str>,
    /// The copy picked and its preview, before «Importar».
    pub preview: Option<(PathBuf, Value)>,
    /// The last result line (export or import), and whether it went wrong.
    pub result: Option<(SharedString, bool)>,
    /// The import that can be undone.
    pub last: Option<Value>,
    /// «Deshacer» asked: these files changed since the import.
    pub undo_ask: Option<Vec<String>>,
    /// The home server's state (`HomeOps::status`).
    pub home: Option<Value>,
    /// «¿Cambiar el código?» asked.
    pub code_ask: bool,
}

/// A test copy's answer to the pickers (`BAKIN_FAKE_BACKUP_DIR` / `BAKIN_FAKE_BACKUP_ZIP`):
/// the smoke never opens Windows' dialogs.
fn fake(var: &str) -> Option<PathBuf> {
    crate::window::is_test_copy().then(|| std::env::var_os(var).map(PathBuf::from)).flatten()
}

fn n(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

/// The import's result in one line: what was added, what was left out and why.
pub fn import_summary(r: &Value) -> String {
    let mut parts = Vec::new();
    let mut add = |k: &str, one: &str, many: &str| {
        let x = n(r, k);
        if x > 0 {
            parts.push(bakin_core::i18n::tn(&format!("{{n}} {one}"), &format!("{{n}} {many}"), x, &[]));
        }
    };
    add("plays", "reproducción", "reproducciones");
    add("playlists_added", "playlist nueva", "playlists nuevas");
    add("playlists_updated", "playlist más nueva", "playlists más nuevas");
    add("favourites", "favorito", "favoritos");
    add("tags", "etiqueta", "etiquetas");
    add("presets", "preset", "presets");
    add("follows", "seguimiento", "seguimientos");
    add("lyrics", "letra", "letras");
    add("folders", "carpeta", "carpetas");
    add("settings", "ajuste", "ajustes");
    let mut s = if parts.is_empty() { t("No había nada nuevo: ya estaba todo.").to_string() } else { format!("{} {}.", t("Importado:"), parts.join(", ")) };
    if r.get("already_imported").and_then(Value::as_bool) == Some(true) {
        s.push(' ');
        s.push_str(&t("Ya la habías importado: las reproducciones no se sumaron otra vez."));
    }
    let skipped = r.get("collections_skipped").and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    if skipped > 0 {
        s.push(' ');
        s.push_str(&bakin_core::i18n::tr_vars("{n} carpetas de la copia no están en esta PC: sus favoritas quedaron afuera.", &[("n", &skipped)]));
    }
    if n(r, "presets") > 0 {
        s.push(' ');
        s.push_str(&t("Los presets nuevos llegan con las cookies apagadas."));
    }
    s
}

impl MainWindow {
    fn backup_ui(&mut self) -> Option<&mut BackupUi> {
        self.settings.as_mut().map(|s| &mut s.backup)
    }

    /// When General shows: the import that can be undone.
    pub fn backup_opened(&mut self) {
        let last = self.host.backup().and_then(|b| b.last());
        if let Some(b) = self.backup_ui() {
            b.last = last;
        }
    }

    pub fn backup_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ops) = self.host.backup() else { return };
        let pick = match fake("BAKIN_FAKE_BACKUP_DIR") {
            Some(p) => futures::FutureExt::boxed(futures::future::ready(Some(p))),
            None => super::pick_folder(t("Dónde guardar la copia"), cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let Some(dir) = pick.await else { return };
            let _ = this.update(cx, |m, cx| {
                if let Some(b) = m.backup_ui() {
                    b.busy = Some("export");
                    b.result = None;
                }
                cx.notify();
            });
            let r = cx.background_executor().spawn(async move { ops.export(&dir) }).await;
            let _ = this.update(cx, |m, cx| {
                let line = match &r {
                    Ok(v) => (bakin_core::i18n::tr_vars("Copia guardada: {path}", &[("path", &v["path"].as_str().unwrap_or(""))]).into(), false),
                    Err(e) => (t(e), true),
                };
                m.did(format!("copia exportada: {}", r.is_ok()));
                if let Some(b) = m.backup_ui() {
                    b.busy = None;
                    b.result = Some(line);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// «Importar…»: pick a .zip, read it, show what it brings (nothing changes yet).
    pub fn backup_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ops) = self.host.backup() else { return };
        let pick: futures::future::BoxFuture<'static, Option<PathBuf>> = match fake("BAKIN_FAKE_BACKUP_ZIP") {
            Some(p) => futures::FutureExt::boxed(futures::future::ready(Some(p))),
            None => {
                let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t("Importar una copia de Bakin")) });
                futures::FutureExt::boxed(async move { rx.await.ok().and_then(|r| r.ok()).flatten().and_then(|v| v.into_iter().next()) })
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let Some(zip) = pick.await else { return };
            let _ = this.update(cx, |m, cx| {
                if let Some(b) = m.backup_ui() {
                    b.busy = Some("inspect");
                    b.result = None;
                    b.preview = None;
                }
                cx.notify();
            });
            let z = zip.clone();
            let r = cx.background_executor().spawn(async move { ops.inspect(&z) }).await;
            let _ = this.update(cx, |m, cx| {
                m.did(format!("copia leída: {}", r.is_ok()));
                if let Some(b) = m.backup_ui() {
                    b.busy = None;
                    match r {
                        Ok(v) => b.preview = Some((zip, v)),
                        Err(e) => b.result = Some((t(&e), true)),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn backup_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ops) = self.host.backup() else { return };
        let Some((zip, _)) = self.backup_ui().and_then(|b| b.preview.take()) else { return };
        if let Some(b) = self.backup_ui() {
            b.busy = Some("import");
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let o = ops.clone();
            let r = cx.background_executor().spawn(async move { o.import(&zip) }).await;
            let last = ops.last();
            let _ = this.update_in(cx, |m, window, cx| {
                m.did(format!("copia importada: {}", r.is_ok()));
                let line = match &r {
                    Ok(v) => (import_summary(v).into(), false),
                    Err(e) => (t(e), true),
                };
                if let Some(b) = m.backup_ui() {
                    b.busy = None;
                    b.result = Some(line);
                    b.last = last;
                }
                m.backup_reload(window, cx);
            });
        })
        .detach();
    }

    /// «Deshacer»: asks first when something changed since the import.
    pub fn backup_undo(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ops) = self.host.backup() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let o = ops.clone();
            let changed = cx.background_executor().spawn(async move { o.undo_check() }).await;
            if let (Ok(c), false) = (&changed, force) {
                if !c.is_empty() {
                    let c = c.clone();
                    let _ = this.update(cx, |m, cx| {
                        if let Some(b) = m.backup_ui() {
                            b.undo_ask = Some(c);
                        }
                        cx.notify();
                    });
                    return;
                }
            }
            let o = ops.clone();
            let r = cx.background_executor().spawn(async move { o.undo() }).await;
            let last = ops.last();
            let _ = this.update_in(cx, |m, window, cx| {
                m.did(format!("importación deshecha: {}", r.is_ok()));
                if let Some(b) = m.backup_ui() {
                    b.undo_ask = None;
                    b.last = last;
                    b.result = Some(match &r {
                        Ok(_) => (t("Importación deshecha: todo quedó como antes de importar."), false),
                        Err(e) => (t(e), true),
                    });
                }
                m.backup_reload(window, cx);
            });
        })
        .detach();
    }

    /// After an import or its undo: the settings, shortcuts, library and plays read again.
    fn backup_reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let data = self.host.data_dir();
        if let Some(s) = self.settings.as_mut() {
            s.values = bakin_core::settings::load(&data);
        }
        self.host.hotkeys_changed();
        let hk = self.settings_hotkeys_load(cx);
        if let Some(s) = self.settings.as_mut() {
            s.hotkeys = hk;
        }
        let _ = self.library.music_call("data_reloaded", json!({}));
        self.library.changed();
        self.music_load(false, window, cx);
        cx.notify();
    }

    // ------------------------------------------------------------------ En tu casa

    /// When «En tu casa» shows: the server's state now.
    pub fn home_opened(&mut self, cx: &mut Context<Self>) {
        let Some(ops) = self.host.home() else { return };
        self.home_run(move || ops.status(), cx);
    }

    pub fn home_set(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(ops) = self.host.home() else {
            self.settings_set(json!({"lan_enabled": on}), cx);
            return;
        };
        self.did(format!("en tu casa: {on}"));
        self.home_run(move || ops.set(on), cx);
    }

    pub fn home_new_code(&mut self, cx: &mut Context<Self>) {
        let Some(ops) = self.host.home() else { return };
        if let Some(b) = self.backup_ui() {
            b.code_ask = false;
        }
        self.did("en tu casa: código nuevo");
        self.home_run(move || ops.new_code(), cx);
    }

    fn home_run(&mut self, f: impl FnOnce() -> Value + Send + 'static, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { f() });
        cx.spawn(async move |this, cx| {
            let v = task.await;
            let _ = this.update(cx, |m, cx| {
                let data = m.host.data_dir();
                if let Some(s) = m.settings.as_mut() {
                    // the switch follows what really happened (saved only when it started)
                    s.values = bakin_core::settings::load(&data);
                    s.backup.home = Some(v);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------------ drawn

    /// General › «Copia de seguridad».
    pub(super) fn backup_block(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // the preview and «¿Deshacer…?» right under the buttons that opened them
        let asks = self.backup_asks(cx);
        let ops = self.host.backup();
        let Some(b) = self.settings.as_ref().map(|s| &s.backup) else { return div().into_any_element() };
        let busy = b.busy.is_some();
        let (m1, m2) = (cx.entity(), cx.entity());
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(super::settings_view::h3("h-backup", t("Copia de seguridad")))
            .child(hint("backup-hint", t("Tus playlists, reproducciones, favoritas y etiquetas, presets, seguidos, letras, atajos y ajustes en un .zip; nunca cookies, claves ni registros. Importar suma: no se borra nada.")));
        let mut r = super::settings_view::compact_row()
            .child(Chip::new("backup-export", 317, t("Exportar…")).compact(true).disabled(ops.is_none() || busy).on_click(move |_, window, cx| m1.update(cx, |m, cx| m.backup_export(window, cx))))
            .child(Chip::new("backup-import", 318, t("Importar…")).compact(true).disabled(ops.is_none() || busy).on_click(move |_, window, cx| m2.update(cx, |m, cx| m.backup_pick(window, cx))));
        if b.last.is_some() && b.preview.is_none() {
            let m3 = cx.entity();
            r = r.child(Chip::new("backup-undo", 470, t("Deshacer la última importación")).compact(true).disabled(busy).on_click(move |_, window, cx| m3.update(cx, |m, cx| m.backup_undo(false, window, cx))));
        }
        out = out.child(r);
        if ops.is_none() {
            return out.child(hint("backup-later", t("Esta copia de Bakin no escribe tus datos: exporta e importa desde la app que usas."))).into_any_element();
        }
        if let Some(what) = b.busy {
            let line = match what {
                "export" => t("Guardando la copia…"),
                "inspect" => t("Leyendo la copia…"),
                _ => t("Importando… (antes se guarda una copia de lo de ahora)"),
            };
            out = out.child(para("backup-busy", line, true, tokens::FS_12));
        }
        if let Some((text, bad)) = &b.result {
            out = out.child(Note::new("backup-result", text.clone()).tone(if *bad { Tone::Danger } else { Tone::Success }));
        }
        out.children(asks).into_any_element()
    }

    /// The questions of «Copia de seguridad» and «En tu casa» (the preview, «¿Deshacer…?»,
    /// «¿Cambiar el código?»): right under the controls that opened them.
    pub(super) fn backup_asks(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some((section, code_ask)) = self.settings.as_ref().map(|s| (s.section, s.backup.code_ask)) else { return Vec::new() };
        let mut out = Vec::new();
        if section == "home" && code_ask {
            out.push(self.home_code_ask(cx));
        }
        if section != "general" {
            return out;
        }
        let Some(b) = self.settings.as_ref().map(|s| &s.backup) else { return out };
        if let Some(files) = b.undo_ask.clone() {
            let (m4, m5) = (cx.entity(), cx.entity());
            out.push(
                box_("backup-undo-ask")
                    .child(Label::new("backup-undo-title", t("¿Deshacer la importación?")).weight(FontWeight::SEMIBOLD))
                    .child(para("backup-undo-changed", bakin_core::i18n::tr_vars("Desde que importaste cambiaron: {files}. Deshacer también vuelve eso a como estaba antes de importar.", &[("files", &files.join(", "))]), false, tokens::FS_13))
                    .child(
                        row()
                            .justify_end()
                            .child(Chip::new("backup-undo-cancel", 471, t("Cancelar")).on_click(move |_, _, cx| {
                                m4.update(cx, |m, cx| {
                                    if let Some(b) = m.backup_ui() {
                                        b.undo_ask = None;
                                    }
                                    cx.notify();
                                })
                            }))
                            .child(Button::new("backup-undo-go", 472, t("Deshacer igual")).primary(true).on_click(move |_, window, cx| m5.update(cx, |m, cx| m.backup_undo(true, window, cx)))),
                    )
                    .into_any_element(),
            );
        }
        if let Some((zip, v)) = b.preview.clone() {
            out.push(self.backup_preview(&zip, &v, cx));
        }
        out
    }

    fn backup_preview(&self, zip: &Path, v: &Value, cx: &mut Context<Self>) -> AnyElement {
        let (m1, m2) = (cx.entity(), cx.entity());
        let strs = |x: &Value| -> Vec<String> { x.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect() };
        let version = v["manifest"]["bakin_version"].as_str().unwrap_or("").to_string();
        let created = v["manifest"]["created"].as_str().unwrap_or("").chars().take(10).collect::<String>();
        let mut d = box_("backup-preview")
            .child(Label::new("backup-preview-title", t("¿Importar esta copia?")).weight(FontWeight::SEMIBOLD))
            .child(hint("backup-preview-file", format!("{} · {} {} · Bakin {}", zip.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), t("del"), created, version)))
            .child(para("backup-preview-lines", strs(&v["lines"]).iter().map(|l| t(l).to_string()).collect::<Vec<_>>().join(" · "), false, tokens::FS_13));
        for (i, w) in strs(&v["warnings"]).iter().enumerate() {
            d = d.child(Note::new(format!("backup-warn-{i}"), t(w)).tone(Tone::Warning));
        }
        // what acts on its own, by name (security review 2026-11-07)
        let review = &v["review"];
        for (k, title) in [("folders", "Carpetas que se suman a la biblioteca (y a los celulares de «En tu casa»):"), ("follows", "Seguimientos que bajan solos:"), ("presets", "Presets (con las cookies apagadas) y dónde guardan:")] {
            let items = strs(&review[k]);
            if !items.is_empty() {
                let shown: Vec<String> = items.iter().take(6).cloned().collect();
                let more = if items.len() > 6 { format!(" (+{})", items.len() - 6) } else { String::new() };
                d = d.child(hint(format!("backup-review-{k}"), format!("{} {}{more}", t(title), shown.join(", "))));
            }
        }
        d.child(hint("backup-preview-hint", t("Se suma a lo que ya tienes: nada se borra ni se reemplaza, y no se prenden «En tu casa», las búsquedas en internet ni otra carpeta de descargas. Antes se guarda una copia de lo de ahora, y después puedes deshacerlo.")))
            .child(
                row()
                    .justify_end()
                    .child(Chip::new("backup-import-cancel", 473, t("Cancelar")).on_click(move |_, _, cx| {
                        m1.update(cx, |m, cx| {
                            if let Some(b) = m.backup_ui() {
                                b.preview = None;
                            }
                            cx.notify();
                        })
                    }))
                    .child(Button::new("backup-import-go", 474, t("Importar")).primary(true).on_click(move |_, window, cx| m2.update(cx, |m, cx| m.backup_import(window, cx)))),
            )
            .into_any_element()
    }

    /// «En tu casa», drawn.
    pub(super) fn home_block(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let asks = self.backup_asks(cx);
        let Some(s) = self.settings.as_ref() else { return div().into_any_element() };
        let on = s.on("lan_enabled");
        let ops = self.host.home();
        let st = s.backup.home.clone().unwrap_or(Value::Null);

        let me = cx.entity();
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_12))
            .child(super::settings_view::lead("lan-lead", t("Escucha tu biblioteca desde el celular, por el wifi de tu casa. Sin nube: los temas van directo de esta PC al teléfono.")))
            .child(ToggleRow::new("lan-on", 430, t("Compartir en la red de casa"), on).hint(t("Solo en redes privadas (el wifi de tu casa); nunca hacia internet. Cualquiera con tu wifi y el código puede escuchar. Mientras está prendido, Bakin queda abierto en segundo plano.")).on_toggle(move |v, _, cx| me.update(cx, |m, cx| m.home_set(v, cx))));
        if let Some(e) = st.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
            // the server's error is shown, never swallowed (PAR §28.30)
            out = out.child(Note::new("lan-error", t(e)).tone(Tone::Danger));
        }
        let running = st.get("running").and_then(Value::as_bool).unwrap_or(false);
        let url = st.get("url").and_then(Value::as_str).unwrap_or("").to_string();
        let code = st.get("code").and_then(Value::as_str).unwrap_or("").to_string();
        match (on, ops.is_some(), running) {
            (true, false, _) => {
                out = out.child(Note::new("lan-status", t("Esta copia de Bakin no sirve la música a la red (la que usas sí lo hace).")).tone(Tone::Info));
            }
            (true, true, true) if !url.is_empty() => {
                let m = cx.entity();
                out = out.child(QrBlock::new("lan-pair", 431, url.clone(), code).on_new_code(move |_, cx| {
                    m.update(cx, |m, cx| {
                        if let Some(b) = m.backup_ui() {
                            b.code_ask = true;
                        }
                        cx.notify();
                    })
                }));
                if st.get("loopback").and_then(Value::as_bool) == Some(true) {
                    out = out.child(Note::new("lan-loopback", t("Copia de prueba: solo escucha en esta PC (127.0.0.1), nunca en la red.")).tone(Tone::Info));
                }
                out = out.child(hint("lan-phone", t("Abre esa dirección en el celular, o escanea el código QR. El celular tiene que estar en el mismo wifi que esta PC: con datos móviles o en el wifi de invitados no la encuentra.")));
            }
            (true, true, true) => {
                out = out.child(Note::new("lan-no-network", t("Bakin está compartiendo, pero esta PC no está en una red privada (o no tiene red): el celular no la va a encontrar. Conéctala al wifi de tu casa.")).tone(Tone::Warning));
            }
            _ => {}
        }
        out.children(asks)
            .child(hint("lan-hint", t("La contraseña es un código de Bakin, no una tuya. Cambiarlo desconecta a todos los celulares: así se quita uno. La primera vez Windows pregunta por el firewall: marca «Redes privadas». La conexión dentro de tu casa no va cifrada (como cualquier servidor de música casero).")))
            .child(hint("lan-wrong-code", t("Si el celular dice que la contraseña no es correcta, revisa el código (sin la O ni el 0, sin la I ni el 1). Tras 10 intentos fallidos ese celular espera un minuto.")))
            .into_any_element()
    }

    fn home_code_ask(&mut self, cx: &mut Context<Self>) -> AnyElement {
        {
            let (m1, m2) = (cx.entity(), cx.entity());
            box_("lan-code-ask")
                    .child(Label::new("lan-code-title", t("¿Cambiar el código?")).weight(FontWeight::SEMIBOLD))
                    .child(para("lan-code-text", t("Todos los celulares tienen que conectarse de nuevo con el código nuevo. Así se saca uno que ya no quieres."), false, tokens::FS_13))
                    .child(
                        row()
                            .justify_end()
                            .child(Chip::new("lan-code-cancel", 433, t("Cancelar")).on_click(move |_, _, cx| {
                                m1.update(cx, |m, cx| {
                                    if let Some(b) = m.backup_ui() {
                                        b.code_ask = false;
                                    }
                                    cx.notify();
                                })
                            }))
                            .child(Button::new("lan-code-go", 434, t("Cambiar el código")).primary(true).on_click(move |_, _, cx| m2.update(cx, |m, cx| m.home_new_code(cx)))),
                    )
                    .into_any_element()
        }
    }

    #[cfg(feature = "probe")]
    pub(super) fn backup_publish(&self) -> Value {
        let Some(s) = &self.settings else { return Value::Null };
        let b = &s.backup;
        json!({
            "busy": b.busy,
            "preview": b.preview.as_ref().map(|(p, v)| json!({"zip": p, "info": v})),
            "result": b.result.as_ref().map(|(t, bad)| json!({"text": t.to_string(), "error": bad})),
            "last": b.last,
            "undo_ask": b.undo_ask,
            "home": b.home,
            "code_ask": b.code_ask,
        })
    }
}

/// A question or preview box inside the section (like «¿Mover tus descargas?»).
fn box_(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(tokens::SP_8))
        .p(px(tokens::SP_12))
        .rounded(px(tokens::R_16))
        .bg(color(tokens::C_FILL_2))
        .border_1()
        .border_color(color(tokens::C_LINE))
        .relative()
        .child(registry::overlay(Meta::new(id, Role::Region)))
}

/// Shared with the app's hosts: an `Arc` of either.
pub type Backups = Arc<dyn BackupOps>;
pub type Home = Arc<dyn HomeOps>;

#[cfg(test)]
mod tests {
    use super::import_summary;
    use serde_json::json;

    /// C421/C422: the result says what came, what didn't and why, in one line.
    #[test]
    fn the_import_summary_says_what_came_and_what_stayed_out() {
        assert!(import_summary(&json!({})).starts_with("No había nada nuevo"));
        let s = import_summary(&json!({"plays": 3, "playlists_added": 2, "presets": 1, "already_imported": false, "collections_skipped": ["Z:\\nope"]}));
        assert!(s.starts_with("Importado:") && s.contains('3') && s.contains("playlists nuevas"), "{s}");
        assert!(s.contains("cookies apagadas") && s.contains("no están en esta PC"), "{s}");
        let again = import_summary(&json!({"already_imported": true, "tags": 1}));
        assert!(again.contains("no se sumaron otra vez") && again.contains("1 etiqueta"), "{again}");
    }
}
