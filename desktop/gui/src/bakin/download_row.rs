//! A row of Descargas (`dlRow`, `.dl-row`): the kind's icon (or a thumbnail), the title and its
//! job, the state (a meter while it downloads, then the line: «42 % · 3,1 MB/s · 0:48», «En
//! cola», the reason of an error in red, «En pausa» in amber) and the actions. «Bajando ahora»
//! is the stronger row with its meter. The actions show on hover or keyboard focus (always on the
//! row that's downloading, whose ✕ is the way to cancel).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, FontWeight, IntoElement, RenderOnce, SharedString, Window};

use super::{icon, icons, tabular, REM};
use crate::components::{focus_handle, ui_font, ui_font_weight};
use crate::registry::{self, Meta, Role};
use crate::{color, images, tokens};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Warning,
    Danger,
}

/// A button of the row: a chip with text (and maybe a ▶), or a round ✕.
#[derive(Clone)]
pub struct DownloadAction {
    pub id: SharedString,
    pub label: SharedString,
    /// An accessible name longer than the label («Quitar «X» de la cola»).
    pub aria: Option<SharedString>,
    pub icon: Option<&'static str>,
    pub round: bool,
}

impl DownloadAction {
    pub fn chip(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), label: label.into(), aria: None, icon: None, round: false }
    }
    pub fn play(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { icon: Some(icons::DL_PLAY), ..Self::chip(id, label) }
    }
    pub fn cancel(id: impl Into<SharedString>, aria: impl Into<SharedString>) -> Self {
        let a: SharedString = aria.into();
        Self { id: id.into(), label: a.clone(), aria: Some(a), icon: Some(icons::DL_X), round: true }
    }
    pub fn aria(mut self, a: impl Into<SharedString>) -> Self {
        self.aria = Some(a.into());
        self
    }
}

type OnId = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct DownloadRow {
    test_id: SharedString,
    tab_index: isize,
    art: &'static str,
    picture: Option<SharedString>,
    title: SharedString,
    sub: Option<SharedString>,
    state: SharedString,
    /// The meter: `Some(None)` busy without a total, `Some(Some(x))` x of 1.
    meter: Option<Option<f32>>,
    tone: Tone,
    now: bool,
    hovered: bool,
    actions: Vec<DownloadAction>,
    on_action: Option<OnId>,
    stacked: bool,
}

impl DownloadRow {
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, title: impl Into<SharedString>) -> Self {
        Self {
            test_id: test_id.into(),
            tab_index,
            art: icons::DL_MEDIA,
            picture: None,
            title: title.into(),
            sub: None,
            state: SharedString::default(),
            meter: None,
            tone: Tone::Normal,
            now: false,
            hovered: false,
            actions: Vec::new(),
            on_action: None,
            stacked: false,
        }
    }
    /// The card is 760 px or less (`@container (max-width: 760px)`): the state goes under the
    /// title and the job instead of in its own column.
    pub fn stacked(mut self, on: bool) -> Self {
        self.stacked = on;
        self
    }
    /// The kind's icon (`DL_ICON`).
    pub fn art(mut self, svg: &'static str) -> Self {
        self.art = svg;
        self
    }
    /// A thumbnail instead of the icon.
    pub fn picture(mut self, key: Option<SharedString>) -> Self {
        self.picture = key;
        self
    }
    pub fn job(mut self, s: impl Into<SharedString>) -> Self {
        self.sub = Some(s.into());
        self
    }
    pub fn state(mut self, s: impl Into<SharedString>) -> Self {
        self.state = s.into();
        self
    }
    pub fn meter(mut self, m: Option<f32>) -> Self {
        self.meter = Some(m);
        self
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }
    /// «Bajando ahora»: the stronger row, the actions always shown.
    pub fn now(mut self, on: bool) -> Self {
        self.now = on;
        self
    }
    pub fn hovered(mut self, on: bool) -> Self {
        self.hovered = on;
        self
    }
    pub fn action(mut self, a: DownloadAction) -> Self {
        self.actions.push(a);
        self
    }
    pub fn on_action(mut self, f: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(f));
        self
    }
}

/// `.dl-art`: 2.5rem; `.dl-state`: up to 14rem.
const ART: f32 = 2.5 * REM;
const STATE_W: f32 = 14.0 * REM;

impl RenderOnce for DownloadRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let group: SharedString = format!("{}#g", self.test_id).into();
        let row_focus = focus_handle(&self.test_id, self.tab_index, window, cx).tab_stop(false);
        let art_ink = match self.tone {
            Tone::Danger => tokens::C_DANGER_SOFT,
            _ if self.now => tokens::GM_INK,
            _ => tokens::GM_INK_MUTED,
        };
        let art = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(ART))
            .rounded(px(tokens::R_8))
            .overflow_hidden()
            .bg(color(tokens::C_FILL_2))
            .child(match &self.picture {
                Some(k) => images::thumb(k, ART, ART, window, cx).rounded(px(tokens::R_8)).into_any_element(),
                None => icon(self.art, 1.25 * REM, art_ink).into_any_element(),
            });
        let line = |t: SharedString, size: f32, ink: u32| {
            div()
                .min_w(px(0.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(size))
                .line_height(px(if size >= 14.0 { 19.0 } else { 16.0 }))
                .text_color(color(ink))
                .child(t)
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_2))
            .min_w(px(0.))
            .flex_basis(px(0.))
            .flex_grow(1.0)
            .child(line(self.title.clone(), tokens::FS_14, tokens::GM_INK).font(ui_font_weight(FontWeight::SEMIBOLD)))
            .when_some(self.sub.clone(), |d, s| d.child(line(s, tokens::FS_12, tokens::GM_INK_MUTED)));
        let state_ink = match self.tone {
            Tone::Danger => tokens::C_DANGER_SOFT,
            Tone::Warning => tokens::C_WARN_SOFT,
            Tone::Normal => tokens::GM_INK_MUTED,
        };
        let meter = self.meter.map(|m| {
            // .gm-meter: 0.4rem, the ink at 22 % under it
            let track = div().relative().w_full().h(px(6.4)).rounded(px(tokens::R_PILL)).bg(color(0xffffff38)).overflow_hidden();
            match m {
                Some(v) => track.child(div().absolute().top_0().left_0().h_full().w(gpui::relative(v.clamp(0.0, 1.0))).rounded(px(tokens::R_PILL)).bg(color(tokens::GM_INK))),
                // busy: a 35 % segment (the web slides it; here it rests at the start, see RESULTS)
                None => track.child(div().absolute().top_0().left_0().h_full().w(gpui::relative(0.35)).rounded(px(tokens::R_PILL)).bg(color(tokens::GM_INK))),
            }
        });
        let spoken = self.state.clone();
        let state = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SP_4))
            .min_w(px(0.))
            .when(!self.stacked, |d| d.flex_basis(px(STATE_W)).flex_grow(0.0).flex_shrink(1.0))
            .font_features(tabular())
            .children(meter)
            // an error's reason in up to two lines (`-webkit-line-clamp: 2`), the rest in one
            .child(if self.tone == Tone::Danger {
                div().min_w(px(0.)).max_h(px(32.)).line_clamp(2).text_ellipsis().text_size(px(tokens::FS_12)).line_height(px(16.)).text_color(color(state_ink)).child(self.state.clone())
            } else {
                line(self.state.clone(), tokens::FS_12, state_ink)
            });

        // `.dl-actions`: always there, like the web's (B13, QA C654)
        let mut actions = div().flex().flex_none().items_center().justify_end().gap(px(tokens::SP_4));
        let mut any_focused = false;
        for (tab, a) in (self.tab_index..).zip(self.actions.iter()) {
            let focus = focus_handle(&a.id, tab, window, cx);
            any_focused |= focus.is_focused(window);
            let name = a.aria.clone().unwrap_or_else(|| a.label.clone());
            // the focus ring as an overlay: a GPUI shadow shows through these see-through chips as a
            // white fill that hides the label (B13 final, QA C800)
            let ring = crate::components::kit::focus_visible(&focus, window);
            let mut b = if a.round {
                div()
                    .id(a.id.clone())
                    .accessibility_id(a.id.clone())
                    .role(gpui::Role::Button)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(tokens::HIT))
                    .rounded(px(tokens::R_PILL))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                    .when(ring, |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
                    .child(icon(a.icon.unwrap_or(icons::DL_X), 14.0, tokens::GM_INK))
            } else {
                div()
                    .id(a.id.clone())
                    .accessibility_id(a.id.clone())
                    .role(gpui::Role::Button)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .gap(px(tokens::SP_4))
                    .min_h(px(tokens::HIT))
                    .px(px(tokens::SP_10))
                    .rounded(px(tokens::R_PILL))
                    .font(ui_font())
                    .text_size(px(tokens::FS_13))
                    .line_height(px(17.))
                    .whitespace_nowrap()
                    .text_color(color(tokens::GM_INK))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(tokens::GM_CHIP_FILL_HOVER)))
                    .when(ring, |d| d.child(crate::components::kit::focus_ring_el(tokens::R_PILL)))
                    .when_some(a.icon, |d, svg| d.child(icon(svg, 12.0, tokens::GM_INK)))
                    .child(a.label.clone())
            };
            b = b.aria_label(name.clone()).track_focus(&focus);
            if let Some(f) = self.on_action.clone() {
                let id = a.id.clone();
                b = b.on_click(move |_, w, cx| f(&id, w, cx));
            }
            actions = actions.child(b.child(registry::overlay(Meta::new(a.id.clone(), Role::Button).tab(tab, &focus).label(name))));
        }
        let _ = any_focused;

        let bg = if self.now || self.hovered { tokens::C_FILL_2 } else { tokens::C_FILL_1 };
        div()
            .id(self.test_id.clone())
            .accessibility_id(self.test_id.clone())
            .role(gpui::Role::ListItem)
            .aria_label(self.title.clone())
            .track_focus(&row_focus)
            .group(group)
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_12))
            .w_full()
            .px(px(tokens::SP_8))
            .py(px(if self.now { tokens::SP_10 } else { tokens::SP_6 }))
            .rounded(px(tokens::R_12))
            .bg(color(bg))
            .hover(|s| s.bg(color(tokens::C_FILL_2)))
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(art)
            .children(if self.stacked {
                // 'art body act' / 'art state act', 4 px between the rows
                let empty = self.state.is_empty() && self.meter.is_none();
                vec![div().flex().flex_col().gap(px(tokens::SP_4)).min_w(px(0.)).flex_basis(px(0.)).flex_grow(1.0).child(body.w_full()).when(!empty, |c| c.child(state)).into_any_element()]
            } else {
                vec![body.into_any_element(), state.into_any_element()]
            })
            .child(actions)
            // the accessible name says what the row says: its title, its second line (the job, or a
            // note such as «Más chica que lo pedido», QA C287) and its state (a screen reader, the probe)
            .child(registry::overlay(Meta::new(self.test_id, Role::Region).label(
                [Some(self.title), self.sub, Some(spoken)].into_iter().flatten().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(" · "),
            )))
    }
}
