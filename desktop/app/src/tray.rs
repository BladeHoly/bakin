//! The tray (PAR §23; α2 M4 for the mini, β B2 for the whole app): `tray-icon` + `muda` on GPUI's
//! thread, their events handed to a GPUI task through a channel (nothing polls). A left click (or
//! a double click: Windows sends it as two) opens Bakin.
//!
//! What the Tauri tray got wrong once, and this one keeps from repeating (QA C350):
//! * one icon per Bakin, gone when it quits — the icon is dropped before `cx.quit()`, so no
//!   ghost icon stays in the corner until the mouse passes over it;
//! * reopening from the tray never changes what plays (0.12.1 came back paused) and never reloads
//!   (R1, C10): the window was only hidden;
//! * a test copy never shows a Windows notification (C276): this tray shows none at all; what it
//!   has to say goes in its tooltip or the window.
//!
//! Every item shown does something now (the user, α1.0.0·9: «algunos de estos botones no andan»,
//! QA C1005): an item that has nothing to do isn't shown, rather than sitting there greyed —
//! «Salir del modo gaming» only while the mini lets the clicks through; one downloads item that
//! says what it will do («Pausar descargas» while something is queued, «Reanudar descargas» while
//! the queue is paused, none when there's nothing); the two wallpaper items only while a monitor
//! rotates; «Actualizar a Bakin X» above «Salir de Bakin» only while an update is ready. The
//! texts are in the window's language and follow a change of it at once (C1006).

use std::path::Path;

use futures::channel::mpsc::UnboundedSender;
#[cfg(feature = "probe")]
use serde_json::json;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};

/// The tray's texts (PAR §23): Spanish, or English from `bakin_core::i18n` (en.js's table).
pub fn tr(es: &'static str, english: bool) -> &'static str {
    bakin_ui::mini::tr(es, english)
}

/// `wallpapers.json` (the shell's rotation): whether a monitor rotates, and if it's paused.
pub fn rotation(data_dir: &Path) -> (bool, bool) {
    let v = std::fs::read_to_string(data_dir.join("wallpapers.json")).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let Some(v) = v else { return (false, false) };
    let any = v["monitors"].as_object().is_some_and(|m| m.values().any(|r| r["on"].as_bool() == Some(true)));
    (any, v["paused"].as_bool() == Some(true))
}

/// The downloads item from the queue's state: `Some(true)` «Reanudar descargas» (paused, for
/// whatever reason: the user, YouTube's limit, the hours), `Some(false)` «Pausar descargas»
/// (something queued or running), None: no item (pausing an empty queue would only hold back
/// the next download without a word).
pub fn downloads_item(paused: bool, total: i64) -> Option<bool> {
    if paused {
        Some(true)
    } else if total > 0 {
        Some(false)
    } else {
        None
    }
}

/// What the menu shows, apart from the menu (tested without a tray).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// the mini lets the clicks through («Salir del modo gaming»)
    pub mouse: bool,
    /// [`downloads_item`]
    pub downloads: Option<bool>,
    /// a monitor rotates: Some(paused)
    pub rotation: Option<bool>,
    /// «Actualizar a Bakin X…»
    pub update: bool,
}

/// The menu's ids in order, `sep` between groups that have something (never two in a row, none
/// at either end).
pub fn layout(s: &Shown) -> Vec<&'static str> {
    let groups: [Vec<&'static str>; 4] = [
        [Some("open"), Some("mini"), s.mouse.then_some("mini_mouse")].into_iter().flatten().collect(),
        s.downloads.map(|_| "downloads").into_iter().collect(),
        if s.rotation.is_some() { vec!["wp_next", "wp_pause"] } else { vec![] },
        [s.update.then_some("update"), Some("quit")].into_iter().flatten().collect(),
    ];
    let mut out = Vec::new();
    for g in groups.into_iter().filter(|g| !g.is_empty()) {
        if !out.is_empty() {
            out.push("sep");
        }
        out.extend(g);
    }
    out
}

pub struct Tray {
    icon: tray_icon::TrayIcon,
    menu: Menu,
    open: MenuItem,
    mini: MenuItem,
    mouse: MenuItem,
    downloads: MenuItem,
    wp_next: MenuItem,
    wp_pause: MenuItem,
    update: MenuItem,
    quit: MenuItem,
    shown: Shown,
    /// the ids in the menu now
    laid: Vec<&'static str>,
    tooltip: String,
    english: bool,
}

/// The tray's icon at the size Windows draws it (16 px at 100 %, 20 at 125 %, 24 at 150 %…): the
/// exe's own `bakin.ico` (resource 1, `app/build.rs`), whose small sizes are the user's «B»
/// drawn for that size. Without the resource, the 32 px PNG of the same set.
fn icon() -> Result<tray_icon::Icon, String> {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
        let side = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256) as u32;
        if let Ok(icon) = tray_icon::Icon::from_resource(1, Some((side, side))) {
            return Ok(icon);
        }
    }
    let png = image::load_from_memory(include_bytes!("../../../assets/brand/icons/32x32.png")).map_err(|e| e.to_string())?.into_rgba8();
    let (w, h) = png.dimensions();
    tray_icon::Icon::from_rgba(png.into_raw(), w, h).map_err(|e| e.to_string())
}

pub const IDS: [&str; 8] = ["open", "mini", "mini_mouse", "downloads", "wp_next", "wp_pause", "update", "quit"];

/// The icon's own clicks that open Bakin: the left button let go. A double click is two of them
/// (Windows sends down, up, double-click, up), and opening is the same however many times.
pub fn opens(e: &tray_icon::TrayIconEvent) -> bool {
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
    matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. })
}

/// What Windows sends for a double click with the left button on the icon, in order: down, up,
/// double click, up (the test and the probe's `tray_icon_double_click` feed these to [`opens`]).
pub fn double_click() -> Vec<tray_icon::TrayIconEvent> {
    use tray_icon::{MouseButton, MouseButtonState, Rect, TrayIconEvent, TrayIconId};
    let click = |button_state| TrayIconEvent::Click { id: TrayIconId::new("bakin"), position: Default::default(), rect: Rect::default(), button: MouseButton::Left, button_state };
    vec![
        click(MouseButtonState::Down),
        click(MouseButtonState::Up),
        TrayIconEvent::DoubleClick { id: TrayIconId::new("bakin"), position: Default::default(), rect: Rect::default(), button: MouseButton::Left },
        click(MouseButtonState::Up),
    ]
}

/// The tray icon and its menu (only what has something to do: Abrir, Modo mínimo, Salir until the
/// app says more); events go to `tx`.
pub fn build(english: bool, tx: UnboundedSender<&'static str>) -> Result<Tray, String> {
    let item = |id: &str| MenuItem::with_id(id, "", true, None);
    let menu = Menu::new();
    let icon = tray_icon::TrayIconBuilder::new()
        .with_id("bakin")
        .with_tooltip("Bakin")
        .with_icon(icon()?)
        .with_menu(Box::new(menu.clone()))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;
    // both handlers run on GPUI's thread (its message loop pumps the tray's window): they only
    // pass the item on to a GPUI task
    let menu_tx = tx.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Some(id) = IDS.iter().find(|i| **i == e.id().as_ref()) {
            let _ = menu_tx.unbounded_send(*id);
        }
    }));
    tray_icon::TrayIconEvent::set_event_handler(Some(move |e: tray_icon::TrayIconEvent| {
        if opens(&e) {
            let _ = tx.unbounded_send("open");
        }
    }));
    let mut me = Tray {
        icon,
        menu,
        open: item("open"),
        mini: item("mini"),
        mouse: item("mini_mouse"),
        downloads: item("downloads"),
        wp_next: item("wp_next"),
        wp_pause: item("wp_pause"),
        update: item("update"),
        quit: item("quit"),
        shown: Shown::default(),
        laid: Vec::new(),
        tooltip: "Bakin".into(),
        english,
    };
    me.retext();
    me.relayout();
    Ok(me)
}

impl Tray {
    fn item(&self, id: &str) -> Option<&MenuItem> {
        Some(match id {
            "open" => &self.open,
            "mini" => &self.mini,
            "mini_mouse" => &self.mouse,
            "downloads" => &self.downloads,
            "wp_next" => &self.wp_next,
            "wp_pause" => &self.wp_pause,
            "update" => &self.update,
            "quit" => &self.quit,
            _ => return None,
        })
    }

    /// The texts in the tray's language, from the state (the update's own text is the app's).
    fn retext(&self) {
        let t = |es| tr(es, self.english);
        self.open.set_text(t("Abrir Bakin"));
        self.mini.set_text(t("Modo mínimo"));
        self.mouse.set_text(t("Salir del modo gaming"));
        self.downloads.set_text(if self.shown.downloads == Some(true) { t("Reanudar descargas") } else { t("Pausar descargas") });
        self.wp_next.set_text(t("Siguiente fondo"));
        self.wp_pause.set_text(if self.shown.rotation == Some(true) { t("Reanudar la rotación de fondos") } else { t("Pausar la rotación de fondos") });
        self.quit.set_text(t("Salir de Bakin"));
    }

    /// The menu as [`layout`] says, rebuilt only when what's shown changed.
    fn relayout(&mut self) {
        let want = layout(&self.shown);
        if want != self.laid {
            while self.menu.remove_at(0).is_some() {}
            for id in &want {
                let r = match self.item(id) {
                    Some(i) => self.menu.append(i),
                    None => self.menu.append(&PredefinedMenuItem::separator()),
                };
                if let Err(e) = r {
                    eprintln!("bakin: the tray's menu ({id}): {e}");
                }
            }
            self.laid = want;
        }
        self.publish();
    }

    /// The probe's /state shows the menu as built (C191, C350, C1005): texts, order, enabled.
    pub fn publish(&self) {
        #[cfg(feature = "probe")]
        {
            let list: Vec<serde_json::Value> = self.laid.iter().filter_map(|id| self.item(id)).map(|i| json!({ "id": i.id().as_ref(), "text": i.text(), "enabled": i.is_enabled() })).collect();
            let seps: Vec<&str> = self.laid.windows(2).filter(|w| w[1] == "sep").map(|w| w[0]).collect();
            bakin_ui::probe::publish("tray", json!({ "tooltip": self.tooltip, "items": list, "separators_after": seps, "icons": 1, "english": self.english }));
        }
    }

    /// «Salir del modo gaming», shown while the mini lets the clicks through.
    pub fn set_mouse(&mut self, on: bool) {
        self.shown.mouse = on;
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("tray_mouse", json!(on));
        self.relayout();
    }

    /// The downloads item ([`downloads_item`]).
    pub fn set_downloads(&mut self, item: Option<bool>) {
        if self.shown.downloads != item {
            self.shown.downloads = item;
            self.retext();
            self.relayout();
        }
    }

    /// «Actualizar a Bakin X…» above «Salir de Bakin» (None: gone).
    pub fn set_update(&mut self, item: Option<(String, bool)>) {
        if let Some((text, enabled)) = &item {
            self.update.set_text(text);
            self.update.set_enabled(*enabled);
        }
        self.shown.update = item.is_some();
        self.relayout();
    }

    /// «Siguiente fondo» and «Pausar/Reanudar la rotación de fondos» follow `wallpapers.json`
    /// (Configuración or the tray changed it): shown while a monitor rotates.
    pub fn set_rotation(&mut self, rotating: bool, paused: bool) {
        self.shown.rotation = rotating.then_some(paused);
        self.retext();
        self.relayout();
    }

    /// The window's language changed: the menu speaks it from now on.
    pub fn set_english(&mut self, english: bool) {
        if self.english != english {
            self.english = english;
            self.retext();
            self.publish();
        }
    }

    pub fn set_tooltip(&mut self, text: &str) {
        if self.tooltip != text {
            let _ = self.icon.set_tooltip(Some(text));
            self.tooltip = text.to_string();
            self.publish();
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // gone from the corner now, not when the mouse next passes over it (C350)
        let _ = self.icon.set_visible(false);
        #[cfg(feature = "probe")]
        bakin_ui::probe::publish("tray", json!({ "icons": 0 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_speaks_both_languages() {
        for es in ["Abrir Bakin", "Modo mínimo", "Salir del modo gaming", "Pausar descargas", "Reanudar descargas", "Siguiente fondo", "Pausar la rotación de fondos", "Reanudar la rotación de fondos", "Salir de Bakin"] {
            assert_eq!(tr(es, false), es);
            assert_ne!(tr(es, true), es);
        }
    }

    #[test]
    fn the_rotation_items_follow_wallpapers_json() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(rotation(dir.path()), (false, false));
        std::fs::write(dir.path().join("wallpapers.json"), r#"{"paused": true, "monitors": {"a": {"on": false}, "b": {"on": true}}}"#).unwrap();
        assert_eq!(rotation(dir.path()), (true, true));
    }

    #[test]
    fn every_item_reaches_the_app() {
        // every id the layout can show is passed on by the event handler
        let all = Shown { mouse: true, downloads: Some(false), rotation: Some(false), update: true };
        for id in layout(&all).into_iter().filter(|i| *i != "sep") {
            assert!(IDS.contains(&id), "{id}");
        }
        assert_eq!(layout(&all).iter().filter(|i| **i != "sep").count(), IDS.len());
    }

    /// C1005: nothing greyed and dead — an item with nothing to do isn't there.
    #[test]
    fn only_items_with_something_to_do_are_shown() {
        // a Bakin with nothing queued, no rotation, the mini not in gaming mode
        assert_eq!(layout(&Shown::default()), ["open", "mini", "sep", "quit"]);
        let busy = Shown { downloads: Some(false), rotation: Some(true), ..Shown::default() };
        assert_eq!(layout(&busy), ["open", "mini", "sep", "downloads", "sep", "wp_next", "wp_pause", "sep", "quit"]);
        let gaming = Shown { mouse: true, update: true, ..Shown::default() };
        assert_eq!(layout(&gaming), ["open", "mini", "mini_mouse", "sep", "update", "quit"]);
    }

    /// C1005: one downloads item, saying what it will do.
    #[test]
    fn the_downloads_item_follows_the_queue() {
        assert_eq!(downloads_item(false, 0), None, "nothing to pause: no item");
        assert_eq!(downloads_item(false, 3), Some(false), "«Pausar descargas»");
        assert_eq!(downloads_item(true, 3), Some(true), "«Reanudar descargas»");
        assert_eq!(downloads_item(true, 0), Some(true), "paused with nothing left: still «Reanudar»");
    }

    /// C1007 (a): a double click on the icon is two left-button-ups; both open Bakin, the right
    /// button and the button going down never do.
    #[test]
    fn a_click_or_double_click_opens_bakin() {
        use tray_icon::{MouseButton, MouseButtonState, Rect, TrayIconEvent, TrayIconId};
        let click = |button, button_state| TrayIconEvent::Click { id: TrayIconId::new("bakin"), position: Default::default(), rect: Rect::default(), button, button_state };
        assert!(opens(&click(MouseButton::Left, MouseButtonState::Up)));
        assert!(!opens(&click(MouseButton::Left, MouseButtonState::Down)));
        assert!(!opens(&click(MouseButton::Right, MouseButtonState::Up)));
        let double = TrayIconEvent::DoubleClick { id: TrayIconId::new("bakin"), position: Default::default(), rect: Rect::default(), button: MouseButton::Left };
        assert!(!opens(&double), "the double click's own event comes between the two ups: not a third open");
        assert_eq!(double_click().iter().filter(|e| opens(e)).count(), 2, "a double click opens Bakin twice (the same thing)");
    }
}
