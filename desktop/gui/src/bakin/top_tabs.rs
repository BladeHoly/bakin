//! The tabs on top (`#view`, a frosted `gm-segmented` «Vista») and their «+» (`#view-more`):
//! «Música» and «Imágenes» always; «Descargas» (with a green dot while something downloads) and
//! «Convertir» only if chosen in the «+» menu («Pestañas arriba», check items that don't close the
//! menu). The chosen tab sits on the droplet. One bar height for all: 2.5rem.

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use super::context_menu::under;
use crate::components::menu::OnPick;
use crate::components::{Menu, MenuItem};
use super::{icon, icons, chip_hover, round_button, REM};
use crate::components::{focus_handle, lift, ui_font, RIM};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

/// `.toolbar { --tb-h: 2.5rem }`.
pub const BAR_H: f32 = 2.5 * REM;

type OnValue = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;
type OnUnit = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct TopTabs {
    test_id: SharedString,
    tab_index: isize,
    /// (value, text) of the tabs shown.
    tabs: Vec<(SharedString, SharedString)>,
    value: SharedString,
    /// «Descargas» is downloading: the dot.
    busy: bool,
    menu_open: bool,
    /// (value, text, on) of the tabs the «+» can show.
    optional: Vec<(SharedString, SharedString, bool)>,
    on_change: Option<OnValue>,
    on_plus: Option<OnUnit>,
    on_toggle_tab: Option<OnValue>,
    on_dismiss: Option<OnUnit>,
    /// A segment's side padding (`.view-switch .gm-segment`): 16, 12 under 1100 px, 10 under 640.
    seg_pad: f32,
    /// The «+» (hidden under 640 px: the search needs the room).
    plus: bool,
}

impl TopTabs {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, value: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            tabs: Vec::new(),
            value: value.into(),
            busy: false,
            menu_open: false,
            optional: Vec::new(),
            on_change: None,
            on_plus: None,
            on_toggle_tab: None,
            on_dismiss: None,
            seg_pad: tokens::SP_16,
            plus: true,
        }
    }
    pub fn seg_pad(mut self, px: f32) -> Self {
        self.seg_pad = px;
        self
    }
    pub fn plus(mut self, on: bool) -> Self {
        self.plus = on;
        self
    }
    pub fn tab(mut self, value: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        self.tabs.push((value.into(), text.into()));
        self
    }
    pub fn busy(mut self, on: bool) -> Self {
        self.busy = on;
        self
    }
    pub fn menu_open(mut self, on: bool) -> Self {
        self.menu_open = on;
        self
    }
    /// A tab the «+» can show or hide.
    pub fn optional(mut self, value: impl Into<SharedString>, text: impl Into<SharedString>, on: bool) -> Self {
        self.optional.push((value.into(), text.into(), on));
        self
    }
    pub fn on_change(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
    pub fn on_plus(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_plus = Some(Rc::new(f));
        self
    }
    pub fn on_toggle_tab(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle_tab = Some(Rc::new(f));
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }

    pub fn tab_id(test_id: &str, value: &str) -> SharedString {
        format!("{test_id}-{value}").into()
    }
}

impl RenderOnce for TopTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // the frosted bar (`gm-segmented material=frost`): 4 px around, 2 px between
        let mut bar = div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::RadioGroup)
            .aria_label("Vista")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .p(px(4.))
            .h(px(BAR_H))
            .rounded(px(tokens::R_PILL))
            .shadow(lift())
            // glass-midas' glass (segmented: bezel 14), following Apariencia
            .children(crate::components::glass::layers(tokens::R_PILL, 14.0, false, cx));
        let mut tab = self.tab_index;
        for (value, text) in &self.tabs {
            let id = TopTabs::tab_id(&self.test_id, value);
            let focus = focus_handle(&id, tab, window, cx);
            let on = *value == self.value;
            let mut seg = div()
                .id(id.clone())
                .accessibility_id(id.clone())
                .role(gpui::Role::RadioButton)
                .aria_label(text.clone())
                .aria_selected(on)
                .track_focus(&focus)
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h_full()
                .px(px(self.seg_pad))
                .rounded(px(tokens::R_PILL))
                .font(ui_font())
                .text_size(px(tokens::FS_14))
                .line_height(px(19.))
                .whitespace_nowrap()
                .text_color(color(if on { tokens::GM_INK } else { tokens::GM_INK_MUTED }))
                // the droplet under the chosen one
                .when(on, |d| d.bg(color(tokens::GM_HIGHLIGHT_GLOW)).border_1().border_color(color(RIM)))
                .cursor_pointer()
                // a ring around it, not a GPUI shadow: the shadow fills under the see-through
                // droplet and the chosen tab went white with white text (B13 final, C775)
                .when(crate::components::kit::focus_visible(&focus, window), |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
                .child(text.clone());
            if value.as_ref() == "downloads" && self.busy {
                seg = seg.child(div().ml(px(tokens::SP_6)).size(px(7.)).rounded(px(tokens::R_PILL)).bg(color(tokens::GM_STATUS_SUCCESS)));
            }
            if let Some(f) = self.on_change.clone() {
                let v = value.clone();
                seg = seg.on_click(move |_, w, cx| f(&v, w, cx));
            }
            let label: SharedString = if value.as_ref() == "downloads" && self.busy { format!("{text} (descargando)").into() } else { text.clone() };
            bar = bar.child(seg.child(registry::overlay(Meta::new(id, Role::Segment).tab(tab, &focus).label(label))));
            tab += 1;
        }
        let bar = bar.child(registry::overlay(Meta::new(self.test_id.clone(), Role::Segmented).label("Vista")));

        // «+»: `.gm-chip-plain.gm-chip-round.tb-more`, 2.5rem, a 15 px plus
        let plus_id: SharedString = format!("{}-more", self.test_id).into();
        let plus_focus = focus_handle(&plus_id, tab, window, cx);
        let mut plus = chip_hover(round_button(plus_id.clone(), BAR_H))
            .aria_label("Mostrar u ocultar secciones")
            .aria_expanded(self.menu_open)
            .track_focus(&plus_focus)
            .when(self.menu_open, |d| d.bg(color(tokens::GM_CHIP_FILL_HOVER)))
            .child(icon(icons::PLUS, 15.0, tokens::GM_INK));
        if let Some(f) = self.on_plus.clone() {
            plus = plus.on_click(move |_, w, cx| f(w, cx));
        }
        let plus = plus.child(registry::overlay(Meta::new(plus_id, Role::Button).tab(tab, &plus_focus).label(bakin_core::i18n::tr("Mostrar u ocultar secciones").to_string())));
        tab += 1;

        let mut plus_box = div().relative().flex_none().child(plus);
        if self.menu_open {
            let mut items = vec![MenuItem::Group(bakin_core::i18n::tr("Pestañas arriba").to_string().into())];
            for (value, text, on) in &self.optional {
                items.push(MenuItem::plain(TopTabs::tab_id(&format!("{}-menu", self.test_id), value), text.clone()).checked(*on));
            }
            let tid = self.test_id.clone();
            let toggle = self.on_toggle_tab.clone();
            let opts: Vec<SharedString> = self.optional.iter().map(|o| o.0.clone()).collect();
            let pick: OnPick = Rc::new(move |id, w, cx| {
                if let (Some(v), Some(f)) = (opts.iter().find(|v| TopTabs::tab_id(&format!("{tid}-menu"), v) == *id), &toggle) {
                    f(v, w, cx);
                }
            });
            // the web focuses the first option on open (`gm-menu`); here too, unless the focus is
            // already on one of them (B13 final, QA C814)
            let handles: Vec<_> = self.optional.iter().enumerate().map(|(i, (v, _, _))| focus_handle(&TopTabs::tab_id(&format!("{}-menu", self.test_id), v), tab + i as isize, window, cx)).collect();
            if let Some(first) = handles.first() {
                if !handles.iter().any(|h| h.is_focused(window)) {
                    let first = first.clone();
                    window.defer(cx, move |w, cx| first.focus(w, cx));
                }
            }
            let menu_id: SharedString = format!("{}-menu", self.test_id).into();
            // check items: several in a row without closing (`e.preventDefault()`)
            let p = Menu::new(menu_id, tab)
                .items(items)
                .keep_open(true)
                .on_pick_rc(Some(pick))
                .on_dismiss_rc(self.on_dismiss.clone())
                .build(window, cx);
            plus_box = plus_box.child(under(p));
        }
        div().flex().items_center().gap(px(tokens::SP_6)).child(bar).when(self.plus, |d| d.child(plus_box))
    }
}
