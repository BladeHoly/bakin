//! Dialog (glass-midas `gm-dialog`): frosted glass over a dimmed window, rising in once. Modal:
//! the dim takes every click, Tab stays inside (focus trap), Escape or a click on the dim cancels.
//! The owner draws it last (and a [`Toast`](super::Toast) after it, so toasts stay on top).

use std::rc::Rc;

use gpui::{
    div, prelude::*, px, AnyElement, App, FontWeight, IntoElement, KeyDownEvent, ParentElement, RenderOnce,
    SharedString, Window,
};
use gpui_kit::base::FocusTrapElement;

use super::{lift, ui_font};
use crate::registry::{self, Meta, Role};
use crate::{color, motion, tokens};

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

thread_local! {
    /// The dialog drawn last (the one on top), for giving the focus back to the right one.
    static TOP: std::cell::RefCell<Option<SharedString>> = const { std::cell::RefCell::new(None) };
}

/// Dialog width (glass-midas: 28rem).
pub const WIDTH: f32 = 448.0;
/// `.gm-dialog-panel::backdrop`: rgb(0 0 0 / 0.35), over the window and under the panel's frost.
pub const DIM: u32 = 0x00000059;

#[derive(IntoElement)]
pub struct Dialog {
    test_id: SharedString,
    title: SharedString,
    body: Vec<AnyElement>,
    buttons: Vec<AnyElement>,
    on_cancel: Option<Action>,
    width: f32,
}

impl Dialog {
    pub fn new(test_id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self { test_id: test_id.into(), title: title.into(), body: Vec::new(), buttons: Vec::new(), on_cancel: None, width: WIDTH }
    }
    /// A line of text (muted, like the CSS) or any element.
    pub fn body(mut self, el: impl IntoElement) -> Self {
        self.body.push(el.into_any_element());
        self
    }
    /// A button in the row at the bottom, right-aligned (the last one is the main one).
    pub fn button(mut self, el: impl IntoElement) -> Self {
        self.buttons.push(el.into_any_element());
        self
    }
    /// A wider dialog (the «Descargar» hub: its grids and lists, like the web's #download-hub).
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn on_cancel(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let trap = super::focus_handle(&self.test_id, 0, window, cx).tab_stop(false);
        // When it opens (once), focus goes to its first control, and Tab stays inside (the
        // trap). The panel is a tab group: from its own handle, focus_next lands inside.
        let opened = window.use_keyed_state(
            gpui::ElementId::Name(format!("{}#opened", self.test_id).into()),
            cx,
            |_, _| false,
        );
        if !*opened.read(cx) {
            opened.update(cx, |o, _| *o = true);
            let t = trap.clone();
            window.defer(cx, move |w, cx| {
                if !t.contains_focused(w, cx) {
                    t.focus(w, cx);
                    w.focus_next(cx);
                }
            });
        } else if !trap.contains_focused(window, cx) {
            // the focus left it (its control went away: a panel replaced by another, a row removed): the
            // focus comes back to the dialog, so Escape and Tab still work (QA C279) — only to the one
            // on top: a dialog opened over another keeps it (QA C291)
            let t = trap.clone();
            let me = self.test_id.clone();
            window.defer(cx, move |w, cx| {
                let top = TOP.with(|x| x.borrow().clone());
                if top.as_ref() == Some(&me) && !t.contains_focused(w, cx) {
                    t.focus(w, cx);
                }
            });
        }
        // drawn in order: the last one drawn this frame is the one on top
        TOP.with(|x| *x.borrow_mut() = Some(self.test_id.clone()));
        let cancel_key = self.on_cancel.clone();
        let cancel_dim = self.on_cancel.clone();
        let vp = window.viewport_size();
        let width = self.width.min(f32::from(vp.width) - tokens::SP_32);
        // every dialog opens with its top at the same height and grows down (app.css
        // --dialog-top: clamp(16px, 8vh, 72px); QA C111)
        let top = (f32::from(vp.height) * 0.08).clamp(tokens::SP_16, 72.0);
        // glass-midas' gm-dialog: lite (the blur tier), its frost seeing the page through the
        // dim (`::backdrop` rgb(0 0 0 / 0.35) is painted under the panel, so the panel's
        // backdrop-filter blurs the dimmed page); Apariencia picks the tier
        let [frost, skin] = super::glass::overlay_layers(tokens::R_24, 18.0, true, cx);
        let frosted = super::glass::tier(true, cx) != super::glass::Tier::Solid;
        // The native frost can't blur the page under the panel (only the window's background), so
        // where it doesn't cover it (Cristal's see-through frost) the list, ▶ and the column
        // titles showed through the dialog's text (C772): the panel stands on the window's base
        // colour there. Vidrio's frost is opaque already; Sobrio keeps glass-midas' solid tint
        // at 88 % (the user's decision, C840).
        let backed = super::glass::panel_backed(cx);
        #[cfg(feature = "probe")]
        super::glass::publish_panel("dialog", cx);
        let panel = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::Dialog)
            .aria_label(self.title.clone())
            .track_focus(&trap)
            .tab_group()
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .rounded(px(tokens::R_24))
            .shadow(lift())
            .occlude()
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .on_key_down(move |e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    if let Some(f) = &cancel_key {
                        f(w, cx);
                    }
                }
            })
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(backed, |d| d.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_24)).bg(color(tokens::C_BASE))))
            .child(frost)
            .when(frosted, |d| d.child(div().absolute().top_0().left_0().size_full().rounded(px(tokens::R_24)).bg(color(DIM))))
            .child(skin)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SP_6))
                    .px(px(tokens::SP_24 - tokens::SP_2))
                    .py(px(tokens::SP_20))
                    .child(
                        div()
                            .text_size(px(tokens::FS_18))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SP_8))
                            .text_size(px(tokens::FS_14))
                            .text_color(color(tokens::GM_INK_MUTED))
                            .children(self.body),
                    )
                    .when(!self.buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_end()
                                .gap(px(tokens::SP_8))
                                .mt(px(tokens::SP_12))
                                .children(self.buttons),
                        )
                    }),
            )
            .child(registry::overlay(Meta::new(self.test_id.clone(), Role::Dialog).label(self.title)))
            .focus_trap(SharedString::from(format!("{}-trap", self.test_id)), &trap);

        // the dim over the whole window: modal, a click on it cancels
        div()
            .id(SharedString::from(format!("{}-dim", self.test_id)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(top))
            .bg(color(DIM))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, move |e, w, cx| {
                // a press on a toast over the dim is the toast's (QA C80)
                if super::toast::pressed_on_a_toast(e.position) {
                    return;
                }
                if let Some(f) = &cancel_dim {
                    f(w, cx);
                }
            })
            .child(motion::rise_in(SharedString::from(format!("{}-in", self.test_id)), tokens::SP_12, panel))
    }
}
