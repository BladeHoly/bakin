//! Toast (glass-midas `gm-toast`): one frosted message at the bottom center, over everything,
//! dialogs included (the owner draws it after them). One at a time; it stays 5–9 s depending on
//! its length ([`Toast::duration`]); an optional action ("Deshacer") is a tab stop.

use std::time::Duration;

use gpui::{div, prelude::*, px, AnyElement, App, IntoElement, RenderOnce, SharedString, Window};

use super::{lift, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, motion, tokens};

#[derive(IntoElement)]
pub struct Toast {
    test_id: SharedString,
    text: SharedString,
    action: Option<AnyElement>,
    /// Drawn in place (inside a [`ToastStack`]), not as its own layer.
    inline: bool,
}

impl Toast {
    pub fn new(test_id: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), text: text.into(), action: None, inline: false }
    }
    /// A chip or button for the toast's action (it brings its own test id and tab index).
    pub fn action(mut self, el: impl IntoElement) -> Self {
        self.action = Some(el.into_any_element());
        self
    }

    /// Drawn where it is placed instead of as the bottom layer (the glass comparison's board).
    pub fn inline(mut self) -> Self {
        self.inline = true;
        self
    }

    /// How long a toast with this text stays (DESIGN §5: 5–9 s by length).
    pub fn duration(text: &str) -> Duration {
        let n = text.chars().count() as u64;
        Duration::from_millis((5000 + n * 40).clamp(5000, 9000))
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let r = px(tokens::SP_20 + tokens::SP_2); // gm-toast: 22px
        let pill = div()
            .id(self.test_id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_12))
            .min_h(px(tokens::HIT + tokens::SP_12))
            .pl(px(tokens::SP_16 + tokens::SP_2))
            .pr(px(if self.action.is_some() { tokens::SP_10 } else { tokens::SP_16 + tokens::SP_2 }))
            .rounded(r)
            .shadow(lift())
            .font(ui_font())
            // the page's 16 px (gm-toast inherits it; compared in RESULTS-bakin.md, «toasts»)
            .text_size(px(tokens::FS_16))
            .text_color(color(tokens::GM_INK))
            // glass-midas' glass (gm-toast: radius 22, bezel 14), following Apariencia
            .children(super::kit::frost_layers(f32::from(r)))
            // its text is a polite live region: a screen reader says it when it shows (B6, QA C597)
            // a long one wraps inside the window (`.gm-toasts { max-width: calc(100vw - 2rem) }`)
            .max_w_full()
            .child(super::live_region(format!("{}-live", self.test_id), gpui::accesskit::Role::Status, self.text.clone(), div().relative().min_w(px(0.)).flex_shrink(1.).child(self.text.clone())))
            .children(self.action.map(|a| div().relative().flex_none().child(a)))
            .child(registry::overlay(Meta::new(self.test_id.clone(), Role::Toast).label(self.text)));
        if self.inline {
            return pill.into_any_element();
        }
        // the layer: bottom center of the window
        div()
            .absolute()
            .bottom(px(tokens::SP_16))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(motion::rise_in(SharedString::from(format!("{}-in", self.test_id)), tokens::SP_8, pill))
            .into_any_element()
    }
}

/// One toast of a [`Toasts`] list.
#[derive(Clone, Debug, PartialEq)]
pub struct ToastSpec {
    /// Stays the same when a toast with the same key is updated.
    pub id: u64,
    pub key: Option<SharedString>,
    pub text: SharedString,
    /// The action's label («Ver», «Deshacer», «Descargar»).
    pub action: Option<SharedString>,
    pub duration: Duration,
    /// Bumped on every update: a timer started for an older one doesn't dismiss it.
    pub generation: u64,
}

/// The toasts on screen (gm-toast's `toast(message, { duration, key, action })`): at most 3, the
/// oldest goes; a toast shown with the `key` of one still on screen **updates it in place** (its
/// text and action change, its timer starts over: «Bajando…» → «En cola: 2 por delante.»,
/// «Listo: 3 fondos nuevos» counting up). The owner starts a timer for `(id, generation)` after
/// each [`Toasts::show`] and calls [`Toasts::expire`] when it ends; an action's click runs it and
/// then [`Toasts::dismiss`]es the toast.
#[derive(Default, Debug)]
pub struct Toasts {
    items: Vec<ToastSpec>,
    next: u64,
}

impl Toasts {
    pub const MAX: usize = 3;

    /// Shows (or, with the key of one on screen, updates) a toast; returns `(id, generation)` for
    /// its timer. `duration` None: by its length ([`Toast::duration`]).
    pub fn show(&mut self, text: impl Into<SharedString>, key: Option<&str>, action: Option<&str>, duration: Option<Duration>) -> (u64, u64) {
        let text: SharedString = text.into();
        let duration = duration.unwrap_or_else(|| Toast::duration(&text));
        let action = action.map(|a| SharedString::from(a.to_string()));
        if let Some(k) = key {
            if let Some(t) = self.items.iter_mut().find(|t| t.key.as_deref() == Some(k)) {
                t.text = text;
                t.action = action;
                t.duration = duration;
                t.generation += 1;
                return (t.id, t.generation);
            }
        }
        self.next += 1;
        let t = ToastSpec { id: self.next, key: key.map(|k| SharedString::from(k.to_string())), text, action, duration, generation: 0 };
        self.items.push(t);
        if self.items.len() > Self::MAX {
            self.items.remove(0);
        }
        (self.next, 0)
    }
    /// A timer ended: goes only if the toast wasn't updated since.
    pub fn expire(&mut self, id: u64, generation: u64) {
        self.items.retain(|t| !(t.id == id && t.generation == generation));
    }
    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
    }
    pub fn items(&self) -> &[ToastSpec] {
        &self.items
    }
}

thread_local! {
    /// Where the last press on a toast landed (QA C80, see [`pressed_on_a_toast`]).
    static TOAST_PRESS: std::cell::Cell<Option<gpui::Point<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
}

/// The press at `at` landed on a toast (the toasts are drawn over everything, so their handler
/// runs first): a dialog's dim doesn't close for it. Taken once.
pub fn pressed_on_a_toast(at: gpui::Point<gpui::Pixels>) -> bool {
    TOAST_PRESS.with(|p| p.take() == Some(at))
}

/// The toasts, stacked at the bottom center (`.gm-toasts`: a column, 0.5rem apart, the newest
/// last), over everything. `action(spec)` makes each one's action chip.
pub fn toast_stack(test_id: &str, toasts: &Toasts, mut action: impl FnMut(&ToastSpec) -> Option<AnyElement>) -> impl IntoElement {
    let mut col = div().flex().flex_col().items_center().gap(px(tokens::SP_8)).max_w_full().min_w(px(0.));
    for t in toasts.items() {
        let mut toast = Toast::new(SharedString::from(format!("{test_id}-{}", t.id)), t.text.clone());
        toast.inline = true;
        if let Some(a) = action(t) {
            toast.action = Some(a);
        }
        col = col.child(toast);
    }
    // QA C80: a click on a toast is the toast's, never the dialog's dim under it (that closed
    // Configuración). The press is remembered where it happened and the dim lets it be; nothing
    // else under the toast changes (its wheel and clicks go on as before)
    let col = col.on_mouse_down(gpui::MouseButton::Left, |e, _, _| TOAST_PRESS.with(|p| p.set(Some(e.position))));
    // 1rem from each side of the window (B13 final, C805)
    div().absolute().bottom(px(tokens::SP_16)).left_0().right_0().px(px(tokens::SP_16)).flex().justify_center().child(col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_updates_the_toast_in_place_and_restarts_its_timer() {
        let mut t = Toasts::default();
        let (a, g0) = t.show("Bajando…", Some("job-start"), Some("Ver"), None);
        t.show("Se borró la lista.", None, Some("Deshacer"), None);
        let (b, g1) = t.show("En cola: 2 por delante.", Some("job-start"), Some("Ver"), Some(Duration::from_secs(4)));
        assert_eq!(a, b, "same toast");
        assert_eq!(g1, g0 + 1);
        assert_eq!(t.items().len(), 2);
        assert_eq!(t.items()[0].text.as_ref(), "En cola: 2 por delante.");
        // the first timer doesn't take the updated one away; the new one does
        t.expire(a, g0);
        assert_eq!(t.items().len(), 2);
        t.expire(a, g1);
        assert_eq!(t.items().len(), 1);
        // at most three: the oldest goes
        for n in 0..4 {
            t.show(format!("Aviso {n}"), None, None, None);
        }
        assert_eq!(t.items().len(), 3);
        assert_eq!(t.items()[0].text.as_ref(), "Aviso 1");
    }

    #[test]
    fn a_press_on_a_toast_is_not_the_dims() {
        // QA C80: the dim under a toast lets that one press be, once, and only at that point
        let at = gpui::point(gpui::px(100.), gpui::px(700.));
        TOAST_PRESS.with(|p| p.set(Some(at)));
        assert!(!pressed_on_a_toast(gpui::point(gpui::px(10.), gpui::px(10.))), "another place: the dim's");
        TOAST_PRESS.with(|p| p.set(Some(at)));
        assert!(pressed_on_a_toast(at));
        assert!(!pressed_on_a_toast(at), "taken once");
    }

    #[test]
    fn toasts_stay_five_to_nine_seconds() {
        assert_eq!(Toast::duration("Listo"), Duration::from_millis(5200));
        assert_eq!(Toast::duration(""), Duration::from_secs(5));
        assert_eq!(Toast::duration(&"x".repeat(500)), Duration::from_secs(9));
    }
}
