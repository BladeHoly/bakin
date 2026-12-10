//! The frame every Bakin window shares (title bar, background, frost) and the main window, which
//! is empty in α1: its screens arrive from α2 on (PLAN-1.0 §5).

use std::time::Instant;

use gpui::{
    canvas, div, prelude::*, px, AnyView, AnyWindowHandle, App, Context, FocusHandle, IntoElement, Render, SharedString,
    Window,
};

use crate::backdrop::{self, Backdrop, HasBackdrop};
use crate::components::{ui_font, Label, Surface, TitleBar};
use crate::images::SharedCache;
use crate::{color, registry, tokens, window as win};

/// The root of a Bakin window: background, title bar and the view below it.
pub struct Frame {
    title: SharedString,
    backdrop: Backdrop,
    content: AnyView,
    /// Holds the keyboard focus while no control has it, so the first Tab already moves (with
    /// nothing focused GPUI dispatches keys at the window root, outside gpui-kit's «Root»
    /// context that binds Tab: found by the probe, A5).
    focus: Option<FocusHandle>,
}

impl HasBackdrop for Frame {
    fn backdrop(&mut self) -> &mut Backdrop {
        &mut self.backdrop
    }
}

impl Frame {
    pub fn new(title: impl Into<SharedString>, content: impl Into<AnyView>) -> Self {
        Self { title: title.into(), backdrop: Backdrop::default(), content: content.into(), focus: None }
    }

    pub fn backdrop_images(&self) -> Option<&std::rc::Rc<backdrop::Images>> {
        self.backdrop.images()
    }
}

impl Render for Frame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        registry::begin_frame(window);
        self.backdrop.ensure(window, cx);
        if let Some(cache) = cx.try_global::<SharedCache>().map(|c| c.0.clone()) {
            cache.update(cx, |c, cx| c.begin_frame(window, cx));
        }
        let focus = match &self.focus {
            Some(f) => f.clone(),
            None => {
                let f = cx.focus_handle();
                self.focus = Some(f.clone());
                f
            }
        };
        // at open, and whenever the focused control went away (a dialog or menu that closed with
        // its buttons): back to the frame, so Tab goes on from the start instead of doing nothing.
        // Inside the window only: this never asks Windows for the foreground.
        if window.focused(cx).is_none() {
            let first = focus.clone();
            window.defer(cx, move |w, cx| {
                if w.focused(cx).is_none() {
                    first.focus(w, cx);
                }
            });
        }
        div()
            .id("bakin-frame")
            .track_focus(&focus)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font(ui_font())
            .text_color(color(tokens::GM_INK))
            .child(
                canvas(|_, _, _| {}, |_, _, window, _| backdrop::paint_background(window))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(TitleBar::new(self.title.clone()))
            .child(div().relative().flex_1().min_h(px(0.)).child(self.content.clone()))
    }
}

/// The main window's content in α1: one empty frost card where the screens will go.
pub struct EmptyMain;

impl Render for EmptyMain {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p(px(tokens::SP_10)).pt(px(0.)).flex().child(
            Surface::new("main-card")
                .flex_1()
                .child(Label::new("main-empty", "Aquí aparecerán tu música y tus imágenes.").muted()),
        )
    }
}

/// Opens a Bakin window, shown without activating (see [`win::options`]). Returns the handle and
/// when the first frame was ready.
pub fn open(
    title: &str,
    w: f32,
    h: f32,
    at: Option<(f32, f32)>,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> AnyView,
) -> gpui::Result<(AnyWindowHandle, Instant)> {
    let bounds = match at {
        Some((x, y)) => gpui::Bounds { origin: gpui::point(px(x), px(y)), size: gpui::size(px(w), px(h)) },
        None => win::centered(cx, w, h),
    };
    let title: SharedString = title.to_string().into();
    let mut options = win::options(bounds, &title);
    // GPUI places the window on this display (its bounds must fall inside it)
    options.display_id = cx.displays().iter().find(|d| d.bounds().contains(&bounds.center())).map(|d| d.id());
    let (handle, _) = gpui_kit::open_window(options, cx, move |window, cx| {
        let content = build(window, cx);
        cx.new(|_| Frame::new(title, content))
    })?;
    // the window's edge: the quiet hairline of the Tauri app (window.rs, quiet_border)
    let _ = handle.update(cx, |_, window, _| win::quiet_border(window));
    // GPUI showed it without activating (SW_SHOWNOACTIVATE) and drew the first frame inside
    // open_window (Z1).
    Ok((handle, Instant::now()))
}

/// Closing to the tray (α2 wires it to the tray icon): hides the window and empties the image
/// cache, the only thing that gives the atlas' VRAM back (Z6, OPT C7).
pub fn close_to_tray(window: &mut Window, cx: &mut App) {
    win::hide(window);
    if let Some(cache) = cx.try_global::<SharedCache>().map(|c| c.0.clone()) {
        cache.update(cx, |c, cx| c.clear(Some(window), cx));
    }
}

/// Quit when the last window closes (until there's a tray, α2), forgetting per-window state.
pub fn quit_with_last_window(cx: &mut App) {
    cx.on_window_closed(|cx, id| {
        registry::forget(id);
        Backdrop::forget(id);
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}
