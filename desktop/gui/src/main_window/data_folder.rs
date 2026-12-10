//! «Carpeta de datos» (PAR §15 General › «Datos de Bakin»; PLAN 0.18.4): where Bakin keeps its
//! data, «Mover…» (copied whole and checked, then used from the next start; nothing changes if
//! the copy fails), «Volver a la carpeta de siempre» to undo it, and what to do when the moved
//! folder can't be found (R30). Opened with the `OpenDataFolder` action: Configuración's
//! «Datos de Bakin» dispatches it.

use gpui::{actions, div, prelude::*, px, AnyElement, Context, SharedString};
use serde_json::{json, Value};

use super::settings_view::para;
use super::{t, MainWindow};
use crate::components::{Button, Chip, Dialog};
use crate::tokens;

// `ProbeToasts`: only answered by a build with the probe (B13 captures the toast stack)
actions!(bakin, [OpenDataFolder, ProbeToasts]);

/// The dialog's state while it's open.
#[derive(Clone, Debug, Default)]
pub struct DataFolder {
    /// `data_dir_info`: path, default, moved, missing.
    pub info: Value,
    pub busy: bool,
    pub note: Option<SharedString>,
}

impl MainWindow {
    pub fn open_data_folder(&mut self, cx: &mut Context<Self>) {
        self.did("abre la carpeta de datos");
        self.data_folder = Some(DataFolder::default());
        self.data_folder_load(cx);
        cx.notify();
    }

    fn data_folder_load(&mut self, cx: &mut Context<Self>) {
        self.dl_do("data_dir_info", json!({}), |m, r, cx| {
            if let (Some(d), Ok(v)) = (m.data_folder.as_mut(), r) {
                d.info = v;
            }
            cx.notify();
        }, cx);
    }

    fn data_folder_move(&mut self, cx: &mut Context<Self>) {
        let pick = super::pick_folder(t("Carpeta nueva para los datos de Bakin").to_string(), cx);
        cx.spawn(async move |this, cx| {
            let Some(dest) = pick.await else { return };
            let _ = this.update(cx, |m, cx| {
                if let Some(d) = m.data_folder.as_mut() {
                    d.busy = true;
                    d.note = Some(t("Copiando los datos…"));
                }
                m.dl_do("data_dir_move", json!({"dest": dest.to_string_lossy()}), |m, r, cx| {
                    if let Some(d) = m.data_folder.as_mut() {
                        d.busy = false;
                        d.note = Some(match &r {
                            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                                bakin_core::i18n::tr_vars("Listo: desde el próximo arranque Bakin usa {path}. La carpeta de antes queda como estaba.", &[("path", &v["path"].as_str().unwrap_or(""))]).into()
                            }
                            Ok(v) => t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo mover.")),
                            Err(e) => e.clone().into(),
                        });
                    }
                    m.data_folder_load(cx);
                }, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn data_folder_restore(&mut self, cx: &mut Context<Self>) {
        self.dl_do("data_dir_restore", json!({}), |m, r, cx| {
            if let Some(d) = m.data_folder.as_mut() {
                d.note = Some(match r {
                    Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => t("Desde el próximo arranque Bakin vuelve a su carpeta de siempre."),
                    Ok(v) => t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo.")),
                    Err(e) => e.into(),
                });
            }
            m.data_folder_load(cx);
        }, cx);
    }

    pub(super) fn render_data_folder(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.data_folder.clone()?;
        let s = |k: &str| d.info.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let (path, moved, missing) = (s("path"), s("moved"), s("missing"));
        let (me, me2, close, cancel) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let mut dlg = Dialog::new("dlg-data", t("Carpeta de datos"))
            // B13: these wrap (a long path or sentence ended in «…»)
            .body(para("data-lead", t("Bakin guarda acá tus listas, favoritas, ajustes y cookies cifradas. Tus descargas no se mueven con esto."), true, tokens::FS_12))
            .body(div().font_weight(gpui::FontWeight::MEDIUM).child(para("data-path", path, false, tokens::FS_13)));
        if !missing.is_empty() {
            // R30: the folder it moved to isn't there (an unplugged drive): say so, offer the way back
            dlg = dlg.body(para("data-missing", bakin_core::i18n::tr_vars("No se encuentra {path}: Bakin está usando su carpeta de siempre.", &[("path", &missing)]), false, tokens::FS_12));
        } else if !moved.is_empty() {
            dlg = dlg.body(para("data-moved", bakin_core::i18n::tr_vars("Movida a {path}.", &[("path", &moved)]), true, tokens::FS_12));
        }
        if let Some(n) = d.note.clone() {
            dlg = dlg.body(para("data-note", n, false, tokens::FS_12));
        }
        let mut row = div().flex().flex_wrap().gap(px(tokens::SP_8)).child(Button::new("data-move", 1, t("Mover…")).disabled(d.busy).on_click(move |_, _, cx| me.update(cx, |m, cx| m.data_folder_move(cx))));
        if !moved.is_empty() || !missing.is_empty() {
            row = row.child(Chip::new("data-restore", 2, t("Volver a la carpeta de siempre")).disabled(d.busy).on_click(move |_, _, cx| me2.update(cx, |m, cx| m.data_folder_restore(cx))));
        }
        Some(
            dlg.body(row)
                .button(Button::new("data-close", 3, t("Cerrar")).on_click(move |_, _, cx| {
                    close.update(cx, |m, cx| {
                        m.data_folder = None;
                        cx.notify();
                    })
                }))
                .on_cancel(move |_, cx| {
                    cancel.update(cx, |m, cx| {
                        m.data_folder = None;
                        cx.notify();
                    })
                })
                .into_any_element(),
        )
    }
}
