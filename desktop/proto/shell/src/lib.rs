//! Bakin 1.0 step zero, the shell prototype (Z1, Z4, Z5, Z7, Z9). Throwaway.
//!
//! The views live here so `cargo test` (VisualTestContext, no GPU) and the
//! real binary share them. Every interactive element gets a test id that the
//! probe registry records with its bounds on each frame.

pub mod registry;

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    canvas, div, px, rgb, App, Div, Context, Entity, IntoElement, Render, SharedString, Window,
    WindowControlArea,
};

/// Wraps an element so the probe registry learns its bounds every frame.
pub fn tracked(id: &'static str, role: &'static str, child: impl IntoElement) -> Div {
    div().relative().child(child).child(
        canvas(
            move |bounds, _window, _cx| registry::record(id, role, bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// The «main» test window: own title bar (drag, min, max, close areas), three
/// inputs and a button, Tab order input 1 → 2 → 3 → button.
pub struct MainView {
    pub inputs: [Entity<InputState>; 3],
    pub clicks: usize,
    pub title: SharedString,
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            inputs: std::array::from_fn(|i| {
                cx.new(|cx| {
                    InputState::new(window, cx).placeholder(["Buscar", "Artista", "Álbum"][i])
                })
            }),
            clicks: 0,
            title: "Bakin · prototipo".into(),
        }
    }

    pub fn values(&self, cx: &App) -> [String; 3] {
        std::array::from_fn(|i| self.inputs[i].read(cx).value().to_string())
    }
}

pub const TITLEBAR_H: f32 = 36.;

fn caption_button(
    id: &'static str,
    label: &'static str,
    area: WindowControlArea,
) -> impl IntoElement {
    tracked(
        id,
        "caption",
        div()
            .id(id)
            .w(px(46.))
            .h(px(TITLEBAR_H))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgb(0xe8e8ec))
            .hover(|s| s.bg(rgb(0x3a3a44)))
            .window_control_area(area)
            .child(label),
    )
}

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let titlebar = div()
            .flex()
            .flex_row()
            .w_full()
            .h(px(TITLEBAR_H))
            .bg(rgb(0x1b1b22))
            .child(tracked(
                "titlebar-drag",
                "drag",
                div()
                    .id("titlebar-drag")
                    .w_full()
                    .h(px(TITLEBAR_H))
                    .pl_3()
                    .flex()
                    .items_center()
                    .text_color(rgb(0xc8c8d0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(self.title.clone()),
            ).flex_1())
            .child(caption_button("btn-min", "–", WindowControlArea::Min))
            .child(caption_button("btn-max", "□", WindowControlArea::Max))
            .child(caption_button("btn-close", "✕", WindowControlArea::Close));

        let body = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .children((0..3).map(|i| {
                let id = ["input-1", "input-2", "input-3"][i];
                tracked(id, "input", Input::new(&self.inputs[i]).id(id).w(px(320.)))
            }))
            .child(div().w(px(320.)).child(tracked(
                "btn-count",
                "button",
                Button::new("btn-count")
                    .label(format!("Clics: {}", self.clicks))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clicks += 1;
                        cx.notify();
                    })),
            )))
            .child(
                // generated sample content (no user images): a gradient strip
                tracked(
                    "sample-art",
                    "image",
                    div()
                        .w(px(320.))
                        .h(px(48.))
                        .rounded_md()
                        .bg(gpui_kit::linear_gradient(
                            90.,
                            gpui_kit::linear_color_stop(rgb(0x6a4cff), 0.),
                            gpui_kit::linear_color_stop(rgb(0x18c0a8), 1.),
                        )),
                ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x121218))
            .text_color(rgb(0xe8e8ec))
            .child(titlebar)
            .child(body)
    }
}

/// The mini-bar-sized window: left half is the click-through region in Z4.
pub struct MiniView;

impl Render for MiniView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_row()
            .child(tracked(
                "mini-left",
                "region",
                div().w(px(180.)).h_full().bg(rgb(0x2b6cb0)).child("pasa"),
            ))
            .child(tracked(
                "mini-right",
                "region",
                div()
                    .id("mini-drag")
                    .size_full()
                    .bg(rgb(0xc05621))
                    .window_control_area(WindowControlArea::Drag)
                    .child("mini"),
            ).flex_1().h_full())
    }
}
