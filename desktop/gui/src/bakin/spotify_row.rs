//! A row of the Spotify import (`spRow` + `drawSpMatch`): the kit's Check, the song as Spotify
//! has it, what Bakin found on YouTube Music (or «…» while it looks, «No está en YouTube Music»),
//! the badges («revisar», «ya la tienes») and «Otro…» — the kit's Select with the other results —
//! to pick another by hand (then the line says «elegido a mano» and the row is ticked).

use std::rc::Rc;

use gpui::{div, prelude::*, px, App, IntoElement, RenderOnce, SharedString, Window};

use crate::components::{Badge, Check, CheckState, Select, Tone};
use crate::registry::{self, Meta, Role};
use crate::{color, tokens};

type OnTick = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What was found for one song.
#[derive(Clone, Debug, PartialEq)]
pub enum Match {
    /// Still looking.
    Pending,
    /// Nothing (or the error).
    None(SharedString),
    /// The pick: title and its line («Artista · 3:40 · {why}»).
    Found { title: SharedString, line: SharedString },
}

#[derive(IntoElement)]
pub struct SpotifyRow {
    test_id: SharedString,
    tab_index: isize,
    title: SharedString,
    line: SharedString,
    found: Match,
    ticked: bool,
    doubt: bool,
    have: bool,
    others: Vec<SharedString>,
    on_tick: Option<OnTick>,
    on_pick: Option<OnPick>,
}

impl SpotifyRow {
    /// Tab stops: the tick, then «Otro…».
    pub fn new(test_id: impl Into<SharedString>, tab_index: isize, title: impl Into<SharedString>, line: impl Into<SharedString>, found: Match) -> Self {
        Self { test_id: test_id.into(), tab_index, title: title.into(), line: line.into(), found, ticked: false, doubt: false, have: false, others: Vec::new(), on_tick: None, on_pick: None }
    }
    pub fn ticked(mut self, on: bool) -> Self {
        self.ticked = on;
        self
    }
    /// «revisar»: not sure it's the same song.
    pub fn doubt(mut self, on: bool) -> Self {
        self.doubt = on;
        self
    }
    pub fn have(mut self, on: bool) -> Self {
        self.have = on;
        self
    }
    /// The other results «Otro…» offers («Título · Artista · 3:40»).
    pub fn others(mut self, o: Vec<SharedString>) -> Self {
        self.others = o;
        self
    }
    pub fn on_tick(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_tick = Some(Rc::new(f));
        self
    }
    /// An option of «Otro…» was chosen (its index in `others`).
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(f));
        self
    }
    pub fn select_id(test_id: &str) -> SharedString {
        format!("{test_id}-other").into()
    }
}

fn two_lines(top: SharedString, bottom: SharedString, top_size: f32, top_ink: u32) -> gpui::Div {
    let line = |t: SharedString, size: f32, ink: u32| div().text_size(px(size)).text_color(color(ink)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(t);
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .child(line(top, top_size, top_ink))
        .when(!bottom.is_empty(), |d| d.child(line(bottom, tokens::FS_12, tokens::GM_INK_MUTED)))
}

impl RenderOnce for SpotifyRow {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.test_id.clone();
        let found = matches!(self.found, Match::Found { .. });
        let mut check = Check::new(format!("{id}-check"), self.tab_index, format!("Bajar «{}»", self.title), if self.ticked { CheckState::On } else { CheckState::Off }).disabled(!found);
        if let Some(f) = self.on_tick.clone() {
            check = check.on_change(move |s, w, cx| f(s == CheckState::On, w, cx));
        }
        let to = match &self.found {
            Match::Pending => two_lines("…".into(), "".into(), tokens::FS_14, tokens::GM_INK_MUTED),
            Match::None(why) => two_lines(why.clone(), "".into(), tokens::FS_14, tokens::GM_INK_MUTED),
            Match::Found { title, line } => two_lines(title.clone(), line.clone(), tokens::FS_14, tokens::GM_INK),
        };
        let select = (self.others.len() > 1 || (!found && !self.others.is_empty())).then(|| {
            let mut s = Select::new(SpotifyRow::select_id(&id), self.tab_index + 1, "Elegir otro resultado")
                .placeholder(if found { "Otro…" } else { "Elegir…" })
                .w(px(9.0 * 16.0));
            for (i, o) in self.others.iter().enumerate() {
                s = s.option(i.to_string(), o.clone());
            }
            if let Some(f) = self.on_pick.clone() {
                s = s.on_change(move |v, w, cx| {
                    if let Ok(i) = v.parse::<usize>() {
                        f(i, w, cx)
                    }
                });
            }
            s
        });
        // the badges over «Otro…», as the web stacks them in its last column
        let end = div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(tokens::SP_4))
            .flex_none()
            .when(self.have, |d| d.child(Badge::new(format!("{id}-have"), "ya la tienes").tone(Tone::Success)))
            .when(self.doubt, |d| d.child(Badge::new(format!("{id}-doubt"), "revisar").tone(Tone::Warning)))
            .children(select);
        div()
            .id(id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SP_12))
            .px(px(tokens::SP_10))
            .py(px(tokens::SP_8))
            .rounded(px(tokens::R_12))
            .hover(|s| s.bg(color(tokens::C_FILL_1)))
            .text_color(color(tokens::GM_INK))
            .child(check)
            .child(div().flex_basis(px(0.)).flex_grow(1.0).min_w(px(0.)).child(two_lines(self.title.clone(), self.line.clone(), tokens::FS_13, tokens::GM_INK)))
            .child(div().flex_basis(px(0.)).flex_grow(1.2).min_w(px(0.)).child(to))
            .child(end)
            .child(registry::overlay(Meta::new(id, Role::Region).label(self.title)))
    }
}
