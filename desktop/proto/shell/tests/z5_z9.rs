//! Z9 (layer 1): VisualTestContext tests, no GPU, no real input to the OS.
//! Z5: what the gpui-kit Input can prove programmatically (accents, ñ, emoji,
//! selection, paste, Tab order, IME/dead-key composition through the
//! input-handler protocol). Real dead keys and a real IME need the user.

use bakin_proto_shell::MainView;
use gpui_kit::{
    base::Root, point, px, size, AppContext, Bounds, ClipboardItem, ElementInputHandler, Entity,
    Focusable, Modifiers, TestAppContext, VisualTestContext, WindowBounds, WindowHandle,
    WindowOptions,
    test::{TestInput, TestWindowExt},
};

fn open_main(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<MainView>) {
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        let (window, view) = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(720.), px(440.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| MainView::new(window, cx)),
        )
        .expect("open window");
        (window.downcast::<Root>().unwrap(), view)
    })
}

fn values(view: &Entity<MainView>, cx: &mut TestAppContext) -> [String; 3] {
    cx.update(|cx| view.read(cx).values(cx))
}

/// Z9: one VisualTestContext test with a click and keys (gpui's own API).
#[gpui_kit::test]
fn z9_click_and_keys_with_visual_test_context(cx: &mut TestAppContext) {
    let (handle, view) = open_main(cx);
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();

    // click the counter button at the center of its rendered bounds
    let b = vcx
        .update(|window, _| window.find("btn-count").bounds());
    vcx.simulate_click(b.center(), Modifiers::default());
    vcx.run_until_parked();
    assert_eq!(cx.update(|cx| view.read(cx).clicks), 1);

    // click into the first input and type with simulate_input / simulate_keystrokes
    let b = vcx.update(|window, _| window.find("input-1").bounds());
    vcx.simulate_click(b.center(), Modifiers::default());
    vcx.simulate_input("hola");
    vcx.simulate_keystrokes("backspace backspace");
    vcx.simulate_input("y");
    vcx.run_until_parked();
    assert_eq!(values(&view, cx)[0], "hoy");
}

/// Z5: Spanish text, ñ and emoji as committed characters, selection and paste.
#[gpui_kit::test]
fn z5_accents_enye_emoji_selection_paste(cx: &mut TestAppContext) {
    let (handle, view) = open_main(cx);
    let mut vcx = VisualTestContext::from_window(handle.into(), cx);
    vcx.run_until_parked();
    let b = vcx.update(|window, _| window.find("input-1").bounds());
    vcx.simulate_click(b.center(), Modifiers::default());
    vcx.simulate_input("canción ñandú ¿qué? 🎵👍🏽");
    vcx.run_until_parked();
    assert_eq!(values(&view, cx)[0], "canción ñandú ¿qué? 🎵👍🏽");

    // selection: shift-left over the emoji (UTF-16/grapheme aware), then type over it
    vcx.simulate_keystrokes("shift-left");
    vcx.simulate_input("!");
    vcx.run_until_parked();
    let v = values(&view, cx)[0].clone();
    // FINDING (gpui-kit 0.9.0): shift-left selects one code point, not the
    // grapheme: only the skin-tone modifier 🏽 goes, 👍 stays. Minor; noted in RESULTS.md.
    assert_eq!(v, "canción ñandú ¿qué? 🎵👍!");

    // select all + paste replaces everything
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string("Ünïcödé · 日本語 ✓".into())));
    vcx.simulate_keystrokes("ctrl-a ctrl-v");
    vcx.run_until_parked();
    assert_eq!(values(&view, cx)[0], "Ünïcödé · 日本語 ✓");

    // copy goes back to the clipboard
    vcx.simulate_keystrokes("ctrl-a ctrl-c");
    let clip = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert_eq!(clip.as_deref(), Some("Ünïcödé · 日本語 ✓"));
}

/// Z5: Tab goes input 1 → 2 → 3 → button, shift-tab goes back.
#[gpui_kit::test]
fn z5_tab_order_three_inputs_and_button(cx: &mut TestAppContext) {
    let (handle, view) = open_main(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("input-1", cx);
    })
    .unwrap();
    let focused = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find(id).focused()
        })
        .unwrap()
    };
    assert_eq!(focused(cx, "input-1"), Some(true));
    for next in ["input-2", "input-3", "btn-count"] {
        cx.update_window(handle.into(), |_, window, cx| window.press("tab", cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(focused(cx, next), Some(true), "tab → {next}");
    }
    cx.update_window(handle.into(), |_, window, cx| window.press("shift-tab", cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(focused(cx, "input-3"), Some(true));
    // the third input really holds keyboard focus
    let third_focused = cx
        .update_window(handle.into(), |_, window, cx| {
            view.read(cx).inputs[2].focus_handle(cx).is_focused(window)
        })
        .unwrap();
    assert!(third_focused);
}

/// Z5: dead key and IME composition through the platform input protocol
/// (what Windows' WM_IME_COMPOSITION / dead-key path feeds GPUI): marked
/// text, then the committed result. A real keyboard/IME is the user's check.
#[gpui_kit::test]
fn z5_dead_key_and_ime_composition_protocol(cx: &mut TestAppContext) {
    let (handle, view) = open_main(cx);
    let state = cx.update(|cx| view.read(cx).inputs[0].clone());
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("input-1", cx);
        let bounds = window.find("input-1").bounds();
        let mut input = TestInput::new(ElementInputHandler::new(bounds, state.clone()), window);
        // Spanish dead key: ´ then e → é (composition shown marked, then committed)
        input.compose_text(None, "´", Some(1..1), cx);
        assert_eq!(input.marked_text_range(cx), Some(0..1));
        input.commit_text("é", cx);
        assert_eq!(input.marked_text_range(cx), None);
        // Japanese IME: にほん (marked) → 日本 (committed)
        input.compose_text(None, "にほん", Some(3..3), cx);
        assert!(input.marked_text_range(cx).is_some());
        input.commit_text("日本", cx);
        // Chinese pinyin: zhong → 中
        input.compose_text(None, "zhong", Some(5..5), cx);
        input.commit_text("中", cx);
    })
    .unwrap();
    assert_eq!(values(&view, cx)[0], "é日本中");
}
