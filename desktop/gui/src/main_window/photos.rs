//! Imágenes (PLAN-1.0 α7 P4–P6; PAR §4.2, §4.4, §4.5, §5.2, §6): the state and what the user does
//! there. Drawing is in [`super::photos_view`].
//!
//! What the user comes here for: to look at their pictures, keep the good ones (♥, tags), get
//! rid of the bad ones (many at once, with one «Deshacer»), put one on the desktop of a monitor
//! (framed to its shape), and, for a Wallhaven wallpaper, get it again in another size. Where
//! Bakin used to limit them without being asked, it now warns or asks instead:
//!
//! * **Deleting many**: photos go to the Recycle Bin and «Eliminadas» (`library_delete`),
//!   Wallhaven's wallpapers to the Recycle Bin and out of «ya la tienes» (`wh_delete`); the toast's
//!   one «Deshacer» brings back both (docs/research/2026-11-11-fondos-descargas.md rule 5).
//! * **Files changed outside Bakin**: the index's watcher says so ([`super::Library::on_disk_change`])
//!   and the grid is read again in place, the selection kept for what's still there.
//! * **The same wallpaper in several sizes**: «Volver a bajar en otra medida…» queues another size
//!   (they live side by side, nothing asked); only the same size asks «¿Reemplazarlo?» (rule 2).
//! * **Mistakes**: deleting asks first and can be undone; the framing has «Centrar»; a filter that
//!   leaves nothing says so and offers to clear it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, Context, Focusable, ListAlignment, ListState, Pixels, Point, SharedString, Window};
use serde_json::{json, Value};

use super::data::Trashed;
use super::music::ToastAction;
use super::music_dialogs::MusicDialog;
use super::photo_data::{shown_by_path, Monitor, Photo, PhotoFilters};
use super::{t, Entry, MainWindow, View};

/// The tiles' minimum width (`--gm-media-min: 132px`) and the gap between them
/// (`.gm-media-grid`: `--gm-space-md`, 12 px; it was 8 until B13).
pub const TILE_MIN: f32 = 132.0;
pub const TILE_GAP: f32 = 12.0;
/// The viewer's bars fade after this long without the pointer moving (`wakeViewer`).
pub const VIEWER_IDLE: Duration = Duration::from_millis(2200);

#[derive(Clone, Debug, PartialEq)]
pub enum PhotoMenu {
    /// A tile's right click (or the viewer's «Poner de fondo…»): its actions and the monitors.
    Tile { at: Point<Pixels>, index: usize, monitors: Vec<Monitor>, lock: bool },
    /// The selection bar's ⋯.
    SelMore,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewerState {
    pub index: usize,
    pub details: bool,
    pub idle: bool,
    pub moved: u64,
}

/// «Ajustar encuadre…»: the photo, the monitor chosen and where the box is.
#[derive(Clone, Debug, PartialEq)]
pub struct Framing {
    pub index: usize,
    pub monitors: Vec<Monitor>,
    pub monitor: usize,
    pub focus: (f32, f32),
    /// Where it was framed before, per monitor shape (`"1080x1920"`): each monitor opens there.
    pub saved: HashMap<String, (f32, f32)>,
}

impl Framing {
    /// The box's place for monitor `i`: as framed before, or the centre.
    pub fn focus_for(&self, i: usize) -> (f32, f32) {
        self.monitors.get(i).and_then(|m| self.saved.get(&format!("{}x{}", m.w, m.h)).copied()).unwrap_or((0.5, 0.5))
    }
}

/// The monitor «Ajustar encuadre…» starts on: the one that cuts the most (a landscape photo, the
/// vertical one), like the web's `openFrame`.
pub fn first_frame_monitor(monitors: &[Monitor], dims: Option<(u32, u32)>) -> usize {
    let wide = dims.is_none_or(|(w, h)| w >= h);
    monitors.iter().position(|m| m.vertical == wide).unwrap_or(0)
}

/// «Volver a bajar en otra medida…» for one Wallhaven wallpaper.
#[derive(Clone, Debug, PartialEq)]
pub struct Redownload {
    pub photo: Photo,
    pub id: String,
    /// The folder it goes to (where this one is).
    pub label: String,
    /// The sizes on the disk now (`original`, `1920x1080`).
    pub have: Vec<String>,
    pub sizes: Vec<(SharedString, SharedString)>,
    pub size: SharedString,
    pub mode: SharedString,
    /// The same size is there: the one question is showing.
    pub asking: bool,
}

pub struct PhotoState {
    pub items: Rc<Vec<Photo>>,
    pub list: ListState,
    pub cols: usize,
    /// The filters the list was read for (None: read it).
    pub loaded: Option<Value>,
    pub filters: PhotoFilters,
    pub color_open: bool,
    pub selecting: bool,
    /// The tile whose click started selecting (a double click there takes it back).
    pub started_by: Option<usize>,
    pub selected: HashSet<SharedString>,
    last_index: Option<usize>,
    pub menu: Option<PhotoMenu>,
    pub viewer: Option<ViewerState>,
    pub framing: Option<Framing>,
    pub redl: Option<Redownload>,
    /// «Eliminadas» of Imágenes.
    pub trash: Rc<Vec<Trashed>>,
    /// path (lowercase) → the monitors showing it («Fondo N»).
    pub shown: HashMap<String, Vec<u32>>,
    pub reads: u64,
    /// The watcher saw a change on the disk (set from its thread).
    pub disk: Arc<AtomicBool>,
}

impl PhotoState {
    pub fn new(prefs: &dyn super::Prefs) -> PhotoState {
        let get = |k: &str| prefs.get(k).unwrap_or_default();
        let filters = PhotoFilters {
            kind: get("ph.kind").into(),
            orient: get("ph.orient").into(),
            min_px: get("ph.minpx").parse().unwrap_or(0),
            color: u32::from_str_radix(&get("ph.color"), 16).ok().filter(|c| *c <= 0xffffff),
            sort: Some(get("ph.sort")).filter(|s| ["new", "old", "name", "size"].contains(&s.as_str())).unwrap_or_else(|| "new".into()).into(),
        };
        PhotoState {
            items: Rc::new(vec![]),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            cols: 1,
            loaded: None,
            filters,
            color_open: false,
            selecting: false,
            started_by: None,
            selected: HashSet::new(),
            last_index: None,
            menu: None,
            viewer: None,
            framing: None,
            redl: None,
            trash: Rc::new(vec![]),
            shown: HashMap::new(),
            reads: 0,
            disk: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// The sizes «Volver a bajar en otra medida» offers: the original, each monitor's, the usual ones.
pub fn sizes_for(monitors: &[Monitor]) -> Vec<(SharedString, SharedString)> {
    let mut out: Vec<(SharedString, SharedString)> = vec![("original".into(), t("Original"))];
    for m in monitors {
        let s = format!("{}x{}", m.w, m.h);
        if !out.iter().any(|o| o.0.as_ref() == s) {
            let label = bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(&s));
            out.push((s.into(), bakin_core::i18n::tr_vars("{size} (tu monitor)", &[("size", &label)]).into()));
        }
    }
    for s in ["3840x2160", "2560x1440", "1920x1080"] {
        if !out.iter().any(|o| o.0.as_ref() == s) {
            out.push((s.into(), bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(s)).into()));
        }
    }
    out
}

/// «Fondo · abc123 · Original» for a wallpaper's details.
pub fn wallhaven_line(p: &Photo) -> Option<String> {
    let (id, size) = p.wallhaven()?;
    Some(format!("Wallhaven · {id} · {}", bakin_core::wallhaven::size_label(size)))
}

impl MainWindow {
    pub fn photos_scope(&self) -> &'static str {
        match self.photos.entry {
            Entry::View("deleted") => "deleted",
            Entry::View("favorites") => "favorites",
            _ => "all",
        }
    }

    fn photo_filters_json(&self) -> Value {
        let mut f = self.ph.filters.to_json(&self.photos.entry, &self.photos.q, &self.photos.tags);
        if self.photos_scope() == "deleted" {
            f["deleted"] = json!(true);
        }
        f
    }

    /// Called while drawing Imágenes: the list is read again when its place, search or filters
    /// changed, or the disk did.
    pub fn photos_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view != View::Photos {
            return;
        }
        let disk = self.ph.disk.swap(false, Ordering::SeqCst);
        if disk {
            self.library.changed();
        }
        let want = self.photo_filters_json();
        if disk || self.ph.loaded.as_ref() != Some(&want) {
            let in_place = self.ph.loaded.as_ref().is_some_and(|l| l == &want);
            self.photos_load(want, in_place, window, cx);
        }
        let cols = self.photo_columns(window);
        if cols != self.ph.cols {
            self.ph.cols = cols;
            let rows = self.ph.items.len().div_ceil(cols.max(1));
            self.ph.list.reset(rows);
        }
    }

    /// Tiles per row (`repeat(auto-fill, minmax(132px, 1fr))`).
    pub fn photo_columns(&self, window: &Window) -> usize {
        let w = self.photo_width(window);
        ((w + TILE_GAP) / (TILE_MIN + TILE_GAP)).floor().max(1.0) as usize
    }

    /// The card's inner width.
    pub fn photo_width(&self, window: &Window) -> f32 {
        let vw = f32::from(window.viewport_size().width);
        let layout = super::Layout::for_width(vw);
        let side = if layout.narrow {
            0.0
        } else if self.side_collapsed {
            crate::bakin::sidebar::WIDTH_FOLDED + super::GAP
        } else {
            crate::bakin::sidebar::WIDTH + super::GAP
        };
        (vw - 2.0 * super::PAD - side - 2.0 * crate::tokens::SP_16).max(200.0)
    }

    fn photos_load(&mut self, want: Value, in_place: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("photos.list_load");
        let read = bakin_core::perf::span("list", "photos.load");
        self.ph.reads += 1;
        if self.photos_scope() == "deleted" {
            let v = self.library.photo_call("library_deleted", json!({})).unwrap_or(json!({"items": []}));
            self.ph.trash = Rc::new(super::music_more::trash_where(&v, false));
            self.ph.items = Rc::new(vec![]);
        } else {
            let mut f = want.clone();
            if let Some(o) = f.as_object_mut() {
                o.remove("deleted");
            }
            self.ph.items = Rc::new(self.library.photo_list(&f));
        }
        // what's gone leaves the selection; the viewer stays on its photo if it's still there
        let ids: HashSet<SharedString> = self.ph.items.iter().map(|p| p.id.clone()).collect();
        self.ph.selected.retain(|i| ids.contains(i));
        if !in_place {
            self.ph.last_index = None;
        }
        if let Some(v) = self.ph.viewer.as_mut() {
            if self.ph.items.is_empty() {
                self.ph.viewer = None;
            } else {
                v.index = v.index.min(self.ph.items.len() - 1);
            }
        }
        self.ph.loaded = Some(want);
        read.end(&[("rows", self.ph.items.len() as f64)]);
        self.ph.cols = self.photo_columns(window);
        let rows = self.ph.items.len().div_ceil(self.ph.cols.max(1));
        if in_place {
            let top = self.ph.list.logical_scroll_top();
            self.ph.list.reset(rows);
            self.ph.list.scroll_to(top);
        } else {
            self.ph.list.reset(rows);
        }
        self.ph.shown = self.library.photo_call("wallpaper_shown", json!({})).map(|v| shown_by_path(&v)).unwrap_or_default();
        self.photos_publish();
        cx.notify();
    }

    /// Read the list again where it is (after a change).
    pub fn photos_reload(&mut self, cx: &mut Context<Self>) {
        self.library.changed();
        self.ph.disk.store(true, Ordering::SeqCst);
        cx.notify();
    }

    /// The watcher's news (any thread): the grid is read again on the next frame.
    pub fn photos_watch(&mut self, cx: &mut Context<Self>) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let flag = self.ph.disk.clone();
        self.library.on_disk_change(Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            let _ = tx.unbounded_send(());
        }));
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while rx.next().await.is_some() {
                while rx.try_recv().is_ok() {}
                if this
                    .update(cx, |m, cx| {
                        m.library.changed();
                        m.did("imágenes: cambió el disco");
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

    pub fn set_photo_filter(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        let f = &mut self.ph.filters;
        match key {
            "kind" => f.kind = value.to_string().into(),
            "orient" => f.orient = value.to_string().into(),
            "minpx" => f.min_px = value.parse().unwrap_or(0),
            "color" => f.color = u32::from_str_radix(value, 16).ok(),
            "sort" => f.sort = value.to_string().into(),
            _ => return,
        }
        self.prefs.set(&format!("ph.{key}"), value);
        self.ph.color_open = false;
        self.did(format!("imágenes: filtro {key}={value}"));
        cx.notify();
    }

    /// «Quitar los filtros» (a filter that left nothing).
    pub fn clear_photo_filters(&mut self, cx: &mut Context<Self>) {
        for k in ["kind", "orient", "minpx", "color"] {
            self.prefs.set(&format!("ph.{k}"), "");
        }
        let sort = self.ph.filters.sort.clone();
        self.ph.filters = PhotoFilters { sort, ..PhotoFilters::default() };
        self.photos.tags.clear();
        cx.notify();
    }

    // ------------------------------------------------------------------ selecting

    /// A tile clicked: with Ctrl/Shift, its tick, or while selecting it's picked; otherwise the
    /// viewer opens on it (`tileFor`'s click).
    pub fn tile_click(&mut self, i: usize, ctrl: bool, shift: bool, tick: bool, cx: &mut Context<Self>) {
        self.tile_click_n(i, ctrl, shift, tick, 1, cx)
    }

    /// `count`: GPUI's click count. A double click on a picture always opens the viewer (B13: a
    /// stray Ctrl or Shift on the first click turned it into «seleccionar» with nothing ticked):
    /// the first click's tick is taken back, and selecting ends if that click started it.
    pub fn tile_click_n(&mut self, i: usize, ctrl: bool, shift: bool, tick: bool, count: usize, cx: &mut Context<Self>) {
        let Some(p) = self.ph.items.get(i).cloned() else { return };
        if count >= 2 && !tick {
            if self.ph.selecting {
                if !self.ph.selected.remove(&p.id) {
                    self.ph.selected.insert(p.id.clone());
                }
                if self.ph.started_by == Some(i) && self.ph.selected.is_empty() {
                    self.ph.selecting = false;
                }
            }
            self.ph.started_by = None;
            self.open_viewer(i, cx);
            return;
        }
        if ctrl || shift || tick || self.ph.selecting {
            self.ph.started_by = if self.ph.selecting { None } else { Some(i) };
            self.ph.selecting = true;
            if shift {
                let from = self.ph.last_index.unwrap_or(i);
                let (a, b) = (from.min(i), from.max(i));
                for x in &self.ph.items[a..=b] {
                    self.ph.selected.insert(x.id.clone());
                }
            } else if !self.ph.selected.remove(&p.id) {
                self.ph.selected.insert(p.id.clone());
            }
            self.ph.last_index = Some(i);
            self.photos_publish();
            cx.notify();
            return;
        }
        self.open_viewer(i, cx);
    }

    pub fn photos_select_all(&mut self, cx: &mut Context<Self>) {
        self.ph.selecting = true;
        self.ph.selected = self.ph.items.iter().map(|p| p.id.clone()).collect();
        self.ph.menu = None;
        self.photos_publish();
        cx.notify();
    }

    pub fn photos_exit_selecting(&mut self, cx: &mut Context<Self>) {
        self.ph.selecting = false;
        self.ph.selected.clear();
        self.ph.menu = None;
        self.photos_publish();
        cx.notify();
    }

    pub fn photo_selected_ids(&self) -> Vec<String> {
        self.ph.items.iter().filter(|p| self.ph.selected.contains(&p.id)).map(|p| p.id.to_string()).collect()
    }

    // ------------------------------------------------------------------ actions

    pub fn photos_set_favorite(&mut self, ids: Vec<String>, on: bool, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        match self.library.photo_call("library_set_favorite", json!({"ids": ids, "value": on})) {
            Ok(_) => {
                self.ph.menu = None;
                self.photos_reload(cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
    }

    pub fn photos_open_tags(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.ph.menu = None;
        let mut existing: Vec<SharedString> = vec![];
        for p in self.ph.items.iter().filter(|p| ids.iter().any(|i| *i == p.id.as_ref())) {
            for tag in &p.tags {
                if !existing.iter().any(|e| e.to_lowercase() == tag.to_lowercase()) {
                    existing.push(tag.clone());
                }
            }
        }
        let inp = super::music_dialogs::input(window, cx, "Tags separados por coma", "");
        let focus = inp.read(cx).focus_handle(cx);
        window.defer(cx, move |w, cx| focus.focus(w, cx));
        self.open_dialog(MusicDialog::Tags { ids, input: inp, existing, remove: HashSet::new() }, window, cx);
    }

    /// «Eliminar»: asks once (the web's `confirmDelete`), then [`Self::photos_delete`].
    pub fn photos_ask_delete(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.ph.menu = None;
        let text: SharedString = if ids.len() == 1 {
            let name = self.ph.items.iter().find(|p| p.id.as_ref() == ids[0]).map(|p| p.name.clone()).unwrap_or_default();
            bakin_core::i18n::tr_vars("«{name}» se enviará a la Papelera de Windows.", &[("name", &name)]).into()
        } else {
            bakin_core::i18n::tr_vars("{n} archivos se enviarán a la Papelera de Windows.", &[("n", &ids.len())]).into()
        };
        self.open_dialog(MusicDialog::Delete { ids, text }, window, cx);
    }

    /// Many at once: Wallhaven's wallpapers by `wh_delete` (out of «ya la tienes»), the other
    /// photos by `library_delete` («Eliminadas»); one toast, one «Deshacer» for all of them.
    pub fn photos_delete(&mut self, ids: Vec<String>, _window: &mut Window, cx: &mut Context<Self>) {
        let pick: Vec<Photo> = self.ph.items.iter().filter(|p| ids.iter().any(|i| *i == p.id.as_ref())).cloned().collect();
        let (wh, photos): (Vec<Photo>, Vec<Photo>) = pick.into_iter().partition(|p| p.wallhaven().is_some());
        let mut gone_paths: Vec<String> = vec![];
        let mut gone_ids: Vec<String> = vec![];
        let mut failed: Vec<String> = vec![];
        if !wh.is_empty() {
            let paths: Vec<String> = wh.iter().map(|p| p.path.to_string()).collect();
            match self.library.photo_call("wh_delete", json!({"paths": paths})) {
                Ok(r) => {
                    gone_paths = r.get("deleted").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                    failed.extend(paths.iter().filter(|p| !gone_paths.contains(p)).cloned());
                }
                Err(e) => failed.push(e),
            }
        }
        if !photos.is_empty() {
            let pids: Vec<String> = photos.iter().map(|p| p.id.to_string()).collect();
            match self.library.photo_call("library_delete", json!({"ids": pids})) {
                Ok(r) => {
                    let bad: Vec<String> = r.get("failed").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.get("name").and_then(Value::as_str)).map(String::from).collect();
                    gone_ids = pids.into_iter().filter(|id| !bad.iter().any(|b| id.ends_with(&format!("|{b}")))).collect();
                    failed.extend(bad);
                }
                Err(e) => failed.push(e),
            }
        }
        let n = gone_paths.len() + gone_ids.len();
        let mut msg = bakin_core::i18n::tn("{n} enviado a la Papelera de Windows.", "{n} enviados a la Papelera de Windows.", n as i64, &[]);
        if !failed.is_empty() {
            msg.push(' ');
            msg.push_str(&bakin_core::i18n::tn("{n} no se pudo.", "{n} no se pudieron.", failed.len() as i64, &[]));
        }
        self.did(format!("imágenes: borradas {n} ({} fondos)", gone_paths.len()));
        self.ph.selecting = false;
        self.ph.selected.clear();
        let action = (n > 0).then(|| ("Deshacer", ToastAction::UndoPhotos { ids: gone_ids, paths: gone_paths }));
        self.toast_for(msg, action, Some(Duration::from_secs(8)), cx);
        self.photos_reload(cx);
    }

    /// The one «Deshacer»: the wallpapers back from the Recycle Bin, the photos from «Eliminadas».
    pub fn photos_undo_delete(&mut self, ids: Vec<String>, paths: Vec<String>, cx: &mut Context<Self>) {
        let mut back = 0;
        if !paths.is_empty() {
            back += self.library.photo_call("wh_undo_delete", json!({"paths": paths})).ok().and_then(|r| r.get("restored").and_then(Value::as_u64)).unwrap_or(0);
        }
        if !ids.is_empty() {
            back += self.library.photo_call("library_restore", json!({"ids": ids})).ok().and_then(|r| r.get("restored").and_then(Value::as_u64)).unwrap_or(0);
        }
        self.did(format!("imágenes: deshacer {back}"));
        self.toast_for(bakin_core::i18n::tn("{n} restaurado.", "{n} restaurados.", back as i64, &[]), None, Some(Duration::from_secs(6)), cx);
        self.photos_reload(cx);
    }

    pub fn photo_trash_restore(&mut self, id: SharedString, cx: &mut Context<Self>) {
        match self.library.photo_call("library_restore", json!({"ids": [id.to_string()]})) {
            Ok(r) => {
                let msg = r.get("message").and_then(Value::as_str).unwrap_or("").to_string();
                if !msg.is_empty() {
                    self.toast(t(&msg), None, cx);
                }
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.photos_reload(cx);
    }

    pub fn photo_trash_forget(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let _ = self.library.photo_call("library_forget", json!({"ids": [id.to_string()]}));
        self.photos_reload(cx);
    }

    pub fn photo_reveal(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(p) = self.ph.items.get(i).cloned() {
            // the file's folder with it selected (QA C1014); a file gone says so
            if let Err(e) = self.library.photo_call("library_reveal", json!({"item_id": p.id})) {
                self.toast(t(&e), None, cx);
            }
            self.did(format!("imágenes: mostrar en carpeta {}", p.name));
        }
        self.ph.menu = None;
        cx.notify();
    }

    pub fn photo_open_with(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(p) = self.ph.items.get(i) {
            let _ = self.library.photo_call("library_open", json!({"item_id": p.id, "with": true}));
            self.did(format!("imágenes: abrir con {}", p.name));
        }
        cx.notify();
    }

    // ------------------------------------------------------------------ the viewer

    pub fn open_viewer(&mut self, i: usize, cx: &mut Context<Self>) {
        if i >= self.ph.items.len() {
            return;
        }
        self.ph.menu = None;
        self.ph.viewer = Some(ViewerState { index: i, details: false, idle: false, moved: 0 });
        self.did(format!("imágenes: visor {i}"));
        self.viewer_wake(cx);
        self.photos_publish();
        cx.notify();
    }

    /// The pointer moved: the bars come back and fade again after a while.
    pub fn viewer_wake(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.ph.viewer.as_mut() else { return };
        v.moved += 1;
        let was_idle = std::mem::replace(&mut v.idle, false);
        let n = v.moved;
        if was_idle {
            self.photos_publish();
            cx.notify();
        }
        // with animations off (the smoke) the bars stay, unless the copy asks for the fade with its
        // own wait (BAKIN_VIEWER_IDLE_MS, QA C22)
        let wait = match std::env::var("BAKIN_VIEWER_IDLE_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
            Some(ms) => Duration::from_millis(ms),
            None if std::env::var_os("BAKIN_NO_ANIM").is_some() => return,
            None => VIEWER_IDLE,
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |m, cx| {
                if let Some(v) = m.ph.viewer.as_mut().filter(|v| v.moved == n && !v.details) {
                    v.idle = true;
                    m.photos_publish();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn viewer_action(&mut self, a: crate::bakin::viewer::ViewerAction, window: &mut Window, cx: &mut Context<Self>) {
        use crate::bakin::viewer::ViewerAction as A;
        let Some(v) = self.ph.viewer.clone() else { return };
        let i = v.index;
        match a {
            A::Prev if i > 0 => self.ph.viewer.as_mut().unwrap().index = i - 1,
            A::Next if i + 1 < self.ph.items.len() => self.ph.viewer.as_mut().unwrap().index = i + 1,
            A::Prev | A::Next => {}
            A::Details => {
                let vs = self.ph.viewer.as_mut().unwrap();
                vs.details = !vs.details;
                vs.idle = false;
            }
            A::Fav => {
                if let Some(p) = self.ph.items.get(i).cloned() {
                    self.photos_set_favorite(vec![p.id.to_string()], !p.fav, cx);
                }
            }
            A::Close => {
                self.ph.viewer = None;
                self.did("imágenes: visor cerrado");
            }
            A::Open => self.photo_open_with(i, cx),
            A::Wallpaper => {
                let vw = f32::from(window.viewport_size().width);
                let at = gpui::point(px(vw - 160.0), px(120.0));
                self.open_tile_menu(i, at, cx);
            }
            A::Reveal => self.photo_reveal(i, cx),
            A::Delete => {
                if let Some(p) = self.ph.items.get(i) {
                    let id = p.id.to_string();
                    self.photos_ask_delete(vec![id], window, cx);
                }
            }
            A::Untag(tag) => {
                if let Some(p) = self.ph.items.get(i) {
                    let _ = self.library.photo_call("library_tag", json!({"ids": [p.id.to_string()], "add": [], "remove": [tag.to_string()]}));
                    self.photos_reload(cx);
                }
            }
        }
        self.photos_publish();
        cx.notify();
    }

    /// Imágenes' keys: the viewer's (← → I F Esc Supr), and in the grid Ctrl+A, Supr and Esc.
    pub fn photos_key(&mut self, key: &str, m: gpui::Modifiers, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.view != View::Photos || self.dialog.is_some() || self.pending.is_some() || self.settings.is_some() || self.ph.framing.is_some() || self.ph.redl.is_some() {
            return false;
        }
        if self.ph.menu.is_some() {
            return false;
        }
        if self.ph.viewer.is_some() {
            if m.control || m.alt || m.platform {
                return false;
            }
            if key == "delete" {
                self.viewer_action(crate::bakin::viewer::ViewerAction::Delete, window, cx);
                return true;
            }
            if let Some(a) = crate::bakin::viewer::key_action(key) {
                self.viewer_wake(cx);
                self.viewer_action(a, window, cx);
                return true;
            }
            return false;
        }
        if key == "escape" && !m.modified() && self.ph.color_open {
            self.ph.color_open = false;
            cx.notify();
            return true;
        }
        let typing = self.search.read(cx).focus_handle(cx).is_focused(window);
        if typing {
            return false;
        }
        match key {
            "a" if m.control && !m.shift && !m.alt => {
                if self.photos_scope() != "deleted" && !self.ph.items.is_empty() {
                    self.photos_select_all(cx);
                    return true;
                }
                false
            }
            "delete" if !m.modified() && !self.ph.selected.is_empty() => {
                let ids = self.photo_selected_ids();
                self.photos_ask_delete(ids, window, cx);
                true
            }
            "escape" if !m.modified() && self.ph.selecting => {
                self.photos_exit_selecting(cx);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------------ «Poner de fondo»

    /// A tile's menu at the pointer: its actions, then «Poner de fondo en» each monitor (read
    /// now: one may have been plugged in), «Todos», «Ajustar encuadre…», the lock screen.
    pub fn open_tile_menu(&mut self, i: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(p) = self.ph.items.get(i) else { return };
        let (monitors, lock) = if p.is_image() {
            match self.library.photo_call("wallpaper_monitors", json!({})) {
                Ok(v) => (Monitor::list(&v), v.get("lock").and_then(Value::as_bool).unwrap_or(false) && self.prefs.get("lock").as_deref() != Some("no")),
                Err(e) => {
                    self.toast(t(&e), None, cx);
                    (vec![], false)
                }
            }
        } else {
            (vec![], false)
        };
        self.ph.menu = Some(PhotoMenu::Tile { at, index: i, monitors, lock });
        self.did(format!("imágenes: menú {i}"));
        self.photos_publish();
        cx.notify();
    }

    pub fn photo_wallpaper(&mut self, i: usize, number: Option<u32>, cx: &mut Context<Self>) {
        let _slow = bakin_core::perf::action("photos.set_wallpaper");
        self.ph.menu = None;
        let Some(p) = self.ph.items.get(i).cloned() else { return };
        match self.library.photo_call("wallpaper_set", json!({"path": p.path, "number": number})) {
            Ok(r) if r.get("ok").and_then(Value::as_bool) != Some(false) => {
                let msg = match number {
                    Some(n) => bakin_core::i18n::tr_vars("Listo: fondo del monitor {number}.", &[("number", &n)]),
                    None => t("Listo: fondo de todos los monitores.").to_string(),
                };
                self.did(format!("imágenes: fondo {:?} {}", number, p.name));
                self.toast(msg, None, cx);
                self.ph.shown = self.library.photo_call("wallpaper_shown", json!({})).map(|v| shown_by_path(&v)).unwrap_or_default();
            }
            Ok(r) => self.toast(t(r.get("error").and_then(Value::as_str).unwrap_or("Windows no aceptó el fondo.")), None, cx),
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.photos_publish();
        cx.notify();
    }

    pub fn photo_lockscreen(&mut self, i: usize, cx: &mut Context<Self>) {
        self.ph.menu = None;
        let Some(p) = self.ph.items.get(i).cloned() else { return };
        match self.library.photo_call("lockscreen_set", json!({"path": p.path})) {
            Ok(r) if r.get("set").and_then(Value::as_bool) == Some(true) => self.toast(t("Listo: pantalla de bloqueo."), None, cx),
            Ok(r) if r.get("supported").and_then(Value::as_bool) != Some(true) => self.toast(t("La pantalla de bloqueo no se puede cambiar desde una app en esta edición de Windows."), None, cx),
            Ok(_) => {
                // it won't change its mind: stop offering it
                self.prefs.set("lock", "no");
                self.toast(t("Windows no deja cambiar la pantalla de bloqueo desde Bakin (solo lo permite a apps de la Tienda). No se vuelve a ofrecer."), None, cx);
            }
            Err(e) => self.toast(t(&e), None, cx),
        }
        cx.notify();
    }

    /// «Ajustar encuadre…» for one monitor's shape (the first, or the one in the menu).
    pub fn open_framing(&mut self, i: usize, monitors: Vec<Monitor>, cx: &mut Context<Self>) {
        self.ph.menu = None;
        let Some(p) = self.ph.items.get(i).cloned() else { return };
        if monitors.is_empty() {
            return;
        }
        let saved: HashMap<String, (f32, f32)> = self
            .library
            .photo_call("wallpaper_focus_get", json!({"path": p.path}))
            .ok()
            .and_then(|v| v.as_object().cloned())
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k, (v.get(0)?.as_f64()? as f32, v.get(1)?.as_f64()? as f32))))
            .collect();
        let monitor = first_frame_monitor(&monitors, p.dims);
        let mut f = Framing { index: i, monitors, monitor, focus: (0.5, 0.5), saved };
        f.focus = f.focus_for(monitor);
        self.ph.framing = Some(f);
        self.did("imágenes: encuadre");
        self.photos_publish();
        cx.notify();
    }

    /// «Poner de fondo» from the framing: the box's place kept for that photo and monitor shape,
    /// then the photo on that monitor.
    pub fn framing_apply(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.ph.framing.take() else { return };
        let Some(p) = self.ph.items.get(f.index).cloned() else { return };
        let Some(m) = f.monitors.get(f.monitor).cloned() else { return };
        let r = self.library.photo_call("wallpaper_focus_set", json!({"path": p.path, "w": m.w, "h": m.h, "x": f.focus.0, "y": f.focus.1}));
        if let Err(e) = r {
            self.toast(t(&e), None, cx);
            return;
        }
        self.photo_wallpaper(f.index, Some(m.number), cx);
    }

    // ------------------------------------------------------------------ another size (rule 2)

    /// «Volver a bajar en otra medida…»: the sizes on offer, with the ones on the disk said.
    pub fn open_redownload(&mut self, i: usize, monitors: Vec<Monitor>, cx: &mut Context<Self>) {
        self.ph.menu = None;
        let Some(p) = self.ph.items.get(i).cloned() else { return };
        let Some((id, _)) = p.wallhaven() else { return };
        let have: Vec<String> = self.ph.items.iter().filter_map(|x| x.wallhaven()).filter(|(x, _)| *x == id).map(|(_, s)| bakin_core::wallhaven::Size::key(s)).collect();
        let parent = std::path::Path::new(p.path.as_ref()).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // next to the one they have (sizes live side by side)
        let label = if parent.is_empty() || parent.eq_ignore_ascii_case(bakin_core::wallhaven::FOLDER) { bakin_core::wallhaven::HERE.to_string() } else { parent };
        let sizes = sizes_for(&monitors);
        // the first size they don't have yet
        let size = sizes.iter().map(|s| s.0.clone()).find(|s| !have.iter().any(|h| h == s.as_ref())).unwrap_or_else(|| "original".into());
        let mode = self.prefs.get("wh.mode").unwrap_or_else(|| "fill".into()).into();
        self.ph.redl = Some(Redownload { photo: p, id, label, have, sizes, size, mode, asking: false });
        self.did("imágenes: volver a bajar en otra medida");
        self.photos_publish();
        cx.notify();
    }

    /// «Descargar» in it: another size goes at once; the same size asks once (`wh_queue` «ask»).
    pub fn redownload_go(&mut self, on_exists: &str, cx: &mut Context<Self>) {
        let Some(r) = self.ph.redl.clone() else { return };
        let want = json!({"id": r.id, "size": r.size, "mode": r.mode});
        match self.library.photo_call("wh_queue", json!({"wants": [want], "on_exists": on_exists, "label": r.label})) {
            Ok(v) if v.get("ask").and_then(Value::as_bool) == Some(true) => {
                if let Some(x) = self.ph.redl.as_mut() {
                    x.asking = true;
                }
            }
            Ok(v) if v.get("ok").and_then(Value::as_bool) == Some(true) => {
                self.ph.redl = None;
                let q = v.get("queued").and_then(Value::as_u64).unwrap_or(0);
                let msg = if q > 0 {
                    bakin_core::i18n::tr_vars("Fondo {id} en cola en {size}: queda junto al que ya tienes.", &[("id", &r.id), ("size", &bakin_core::wallhaven::size_label(bakin_core::wallhaven::Size::parse(&r.size)))])
                } else {
                    t("No se bajó nada: ya lo tenías en esa medida.").to_string()
                };
                self.did(format!("imágenes: en cola {} {}", r.id, r.size));
                self.toast(msg, None, cx);
            }
            Ok(v) => self.toast(t(v.get("error").and_then(Value::as_str).unwrap_or("No se pudo poner en cola.")), None, cx),
            Err(e) => self.toast(t(&e), None, cx),
        }
        self.photos_publish();
        cx.notify();
    }

    pub fn photos_modal(&self) -> bool {
        self.ph.viewer.is_some() || self.ph.framing.is_some() || self.ph.redl.is_some()
    }

    /// What the probe reads (the smoke's checks).
    pub fn photos_publish(&self) {
        #[cfg(feature = "probe")]
        crate::probe::publish(
            "photos",
            json!({
                "scope": self.photos_scope(),
                "rows": self.ph.items.len(),
                // the sidebar's «Todo» (C971: it counts what Todo lists)
                "all": self.library.photos().all,
                "names": self.ph.items.iter().take(400).map(|p| p.name.to_string()).collect::<Vec<_>>(),
                "cols": self.ph.cols,
                "reads": self.ph.reads,
                "selecting": self.ph.selecting,
                "selected": self.ph.selected.len(),
                "filters": self.ph.filters.to_json(&self.photos.entry, "", &[]),
                "viewer": self.ph.viewer.as_ref().map(|v| json!({"index": v.index, "name": self.ph.items.get(v.index).map(|p| p.name.to_string()), "details": v.details, "idle": v.idle})),
                "menu": self.ph.menu.as_ref().map(|m| match m { PhotoMenu::Tile { index, monitors, .. } => json!({"tile": index, "monitors": monitors.len()}), PhotoMenu::SelMore => json!("sel-more") }),
                "framing": self.ph.framing.as_ref().map(|f| json!({"monitor": f.monitor, "focus": [f.focus.0, f.focus.1]})),
                "redl": self.ph.redl.as_ref().map(|r| json!({"id": r.id, "size": r.size, "have": r.have, "asking": r.asking})),
                "trash": self.ph.trash.len(),
                "shown": self.ph.shown.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>(),
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_offer_the_monitors_once_and_the_usual_ones() {
        let m = vec![Monitor { number: 1, w: 1920, h: 1080, vertical: false }, Monitor { number: 2, w: 1080, h: 1920, vertical: true }];
        let s: Vec<String> = sizes_for(&m).into_iter().map(|x| x.0.to_string()).collect();
        assert_eq!(s, ["original", "1920x1080", "1080x1920", "3840x2160", "2560x1440"]);
    }
}
