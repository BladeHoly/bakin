//! Layer 1 (PLAN-1.0 §8, M5) for «Modo mínimo» (`bakin_ui::mini`, QA C116, C36, C41, C60, C61,
//! C67, C68, C77, C107): the view in a headless window with a fake player. Shapes, ⋯ and its
//! order, the gaming question once, the wheel, ⏮/⏭, keys, what's remembered. No GPU, no input
//! reaches the system; the Win32 parts (topmost, click-through, sizing) need a real window and
//! are the native smoke's (packaging/ui-smoke.mjs, the mini block).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::mini::view::{self, Pop, MENU_IDS};
use bakin_ui::mini::{Command, HostEvent, Layout, MiniView, NowPlaying, Port, Prefs, Song};
use bakin_ui::registry::{self, Node};
use futures::channel::mpsc::{unbounded, UnboundedSender};
use gpui::{
    point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, MouseButton, ScrollDelta, ScrollEvent,
    TestAppContext, TouchPhase, VisualTestContext,
};

struct Fake {
    now: RefCell<NowPlaying>,
    sent: RefCell<Vec<Command>>,
}

impl Port for Fake {
    fn now(&self) -> NowPlaying {
        self.now.borrow().clone()
    }
    fn send(&self, cmd: Command) {
        self.sent.borrow_mut().push(cmd);
    }
}

fn song() -> NowPlaying {
    NowPlaying {
        song: Some(Song { id: "s1".into(), title: "Tema de prueba".into(), artist: "Artista".into(), album: "Disco".into(), cover: Some("sample-1".into()) }),
        playing: false,
        time: 65.0,
        duration: 200.0,
        volume: 0.8,
        lyric: Some("Una línea".into()),
    }
}

fn home(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("bakin-mini-l1-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Mini {
    h: AnyWindowHandle,
    view: Entity<MiniView>,
    fake: Rc<Fake>,
    wake: UnboundedSender<()>,
    events: Rc<RefCell<Vec<HostEvent>>>,
    dir: PathBuf,
}

fn open(cx: &mut TestAppContext, dir: PathBuf, now: NowPlaying) -> Mini {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let fake = Rc::new(Fake { now: RefCell::new(now), sent: RefCell::new(Vec::new()) });
    let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
    let (tx, rx) = unbounded();
    let (port, ev, d) = (fake.clone() as Rc<dyn Port>, events.clone(), dir.clone());
    let (h, view) = cx.update(|cx| {
        let prefs = Prefs::load(&d);
        let (w, hh) = prefs.shown(false).size(prefs.card);
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(w), px(hh + 200.)) };
        let mut built = None;
        let h = cx
            .open_window(bakin_ui::window::options(bounds, "mini"), |window, cx| {
                let v = cx.new(|cx| {
                    MiniView::new(port, rx, d, window, cx).on_host(move |e, _, _| ev.borrow_mut().push(e))
                });
                built = Some(v.clone());
                v
            })
            .unwrap();
        (h.into(), built.unwrap())
    });
    Mini { h, view, fake, wake: tx, events, dir }
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn find(ns: &[Node], id: &str) -> Option<Node> {
    ns.iter().find(|n| n.id.as_ref() == id).cloned()
}

fn ids(ns: &[Node]) -> Vec<String> {
    ns.iter().map(|n| n.id.to_string()).collect()
}

fn click(cx: &mut TestAppContext, m: &Mini, id: &str) {
    let at = find(&nodes(cx, m.h), id).unwrap_or_else(|| panic!("no {id}")).bounds.center();
    let mut v = VisualTestContext::from_window(m.h, cx);
    v.simulate_click(at, Modifiers::default());
    v.run_until_parked();
}

fn right_click(cx: &mut TestAppContext, m: &Mini, id: &str) {
    let at = find(&nodes(cx, m.h), id).unwrap().bounds.center();
    let mut v = VisualTestContext::from_window(m.h, cx);
    v.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    v.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    v.run_until_parked();
}

fn action(cx: &mut TestAppContext, m: &Mini, a: impl gpui::Action) {
    cx.update_window(m.h, |_, window, cx| window.dispatch_action(Box::new(a), cx)).unwrap();
    cx.run_until_parked();
}

fn read<T>(cx: &mut TestAppContext, m: &Mini, f: impl FnOnce(&MiniView) -> T) -> T {
    cx.update(|cx| f(m.view.read(cx)))
}

fn wheel(cx: &mut TestAppContext, m: &Mini, lines: f32) {
    let mut v = VisualTestContext::from_window(m.h, cx);
    v.simulate_event(ScrollEvent { position: point(px(100.), px(20.)), delta: ScrollDelta::Lines(point(0., lines)), modifiers: Modifiers::default(), touch_phase: TouchPhase::Moved, source: Default::default() });
    v.run_until_parked();
}

#[gpui::test]
fn the_bar_has_everything_in_sight_with_names_tab_stops_and_24_px(cx: &mut TestAppContext) {
    let m = open(cx, home("bar"), song());
    let ns = nodes(cx, m.h);
    for id in ["m-title", "m-artist", "m-time", "m-seek", "m-prev", "m-play", "m-next", "m-expand", "m-more"] {
        assert!(find(&ns, id).is_some_and(|n| n.visible), "{id} not shown: {:?}", ids(&ns));
    }
    // the window's own buttons are ⤢ and ⋯ only (C107)
    let buttons: Vec<String> = ns.iter().filter(|n| n.role.interactive()).map(|n| n.id.to_string()).collect();
    assert_eq!(buttons, ["m-prev", "m-play", "m-next", "m-expand", "m-more"]);
    for n in ns.iter().filter(|n| n.role.interactive()) {
        assert!(n.tab_index.is_some() && n.label.as_ref().is_some_and(|l| !l.is_empty()), "{} without a tab stop or a name", n.id);
        assert!(n.bounds.size.width >= px(23.9) && n.bounds.size.height >= px(23.9), "{} under 24 px", n.id);
    }
    assert_eq!(find(&ns, "m-title").unwrap().text.as_deref(), Some("Tema de prueba"));
    assert_eq!(find(&ns, "m-artist").unwrap().text.as_deref(), Some("Artista · Disco"));
    assert_eq!(find(&ns, "m-time").unwrap().text.as_deref(), Some("1:05 / 3:20"));
    assert!(find(&ns, "m-title").unwrap().bounds.size.width >= px(120.), "the song's title has room (C60)");
    assert_eq!(read(cx, &m, |v| v.layout()), Layout::Bar);
}

#[gpui::test]
fn nothing_playing_says_so(cx: &mut TestAppContext) {
    let m = open(cx, home("empty"), NowPlaying::default());
    let ns = nodes(cx, m.h);
    assert_eq!(find(&ns, "m-title").unwrap().text.as_deref(), Some("Nada sonando"));
    assert_eq!(find(&ns, "m-time").unwrap().text.as_deref(), Some(""));
}

#[gpui::test]
fn skip_buttons_jump_seconds_and_a_right_click_changes_the_song(cx: &mut TestAppContext) {
    let dir = home("skip");
    let mut st = bakin_core::ui_state::UiState::default();
    st.set("skip", "5");
    st.save(&bakin_core::ui_state::path(&dir)).unwrap();
    let m = open(cx, dir, song());
    click(cx, &m, "m-prev");
    click(cx, &m, "m-next");
    click(cx, &m, "m-play");
    right_click(cx, &m, "m-prev");
    right_click(cx, &m, "m-next");
    assert_eq!(*m.fake.sent.borrow(), vec![Command::SkipSecs(-5.0), Command::SkipSecs(5.0), Command::Toggle, Command::Prev, Command::Next]);
    let ns = nodes(cx, m.h);
    assert!(find(&ns, "m-prev").unwrap().label.unwrap().contains("atrasar 5 s"));
}

#[gpui::test]
fn the_wheel_is_the_volume_said_over_the_song(cx: &mut TestAppContext) {
    let m = open(cx, home("wheel"), song());
    wheel(cx, &m, -3.0); // one notch down (3 lines)
    wheel(cx, &m, -3.0);
    wheel(cx, &m, 3.0);
    let sent = m.fake.sent.borrow().clone();
    assert_eq!(sent.len(), 3);
    let Command::Volume(v) = sent[2] else { panic!("{sent:?}") };
    assert!((v - 0.75).abs() < 1e-4, "{sent:?}");
    let ns = nodes(cx, m.h);
    assert_eq!(find(&ns, "m-volnote").and_then(|n| n.text).as_deref(), Some("Volumen 75 %"));
}

#[gpui::test]
fn the_card_is_the_cover_with_its_controls_on_hover_and_it_is_remembered(cx: &mut TestAppContext) {
    let m = open(cx, home("card"), song());
    action(cx, &m, view::ShowCard);
    assert_eq!(read(cx, &m, |v| v.layout()), Layout::Card);
    // at rest: the cover, the line being sung, the progress hairline; nothing to press
    let ns = nodes(cx, m.h);
    assert!(find(&ns, "m-play").is_none() && find(&ns, "m-title").is_none(), "{:?}", ids(&ns));
    assert_eq!(find(&ns, "m-lyric").and_then(|n| n.text).as_deref(), Some("Una línea"));
    action(cx, &m, view::HoverOn);
    let ns = nodes(cx, m.h);
    for id in ["m-expand", "m-more", "m-prev", "m-play", "m-next", "m-title", "m-time", "m-grip"] {
        assert!(find(&ns, id).is_some(), "{id} not on hover: {:?}", ids(&ns));
    }
    // the title and the time never overlap (C68)
    let (t, tm) = (find(&ns, "m-title").unwrap().bounds, find(&ns, "m-time").unwrap().bounds);
    assert!(t.bottom() <= tm.top() + px(1.) || t.right() <= tm.left(), "title {t:?} time {tm:?}");
    action(cx, &m, view::HoverOff);
    assert!(find(&nodes(cx, m.h), "m-play").is_none());
    // mini.json keeps the shape, in the shell's format
    let p = Prefs::load(&m.dir);
    assert_eq!(p.layout, Layout::Card);
    action(cx, &m, view::ShowBar);
    assert_eq!(Prefs::load(&m.dir).layout, Layout::Bar);
}

#[gpui::test]
fn more_opens_the_window_options_in_order_and_closes(cx: &mut TestAppContext) {
    let m = open(cx, home("menu"), song());
    click(cx, &m, "m-more");
    assert_eq!(read(cx, &m, |v| v.pop()), Some(Pop::Menu));
    let ns = nodes(cx, m.h);
    let items: Vec<Node> = ns.iter().filter(|n| n.role == bakin_ui::registry::Role::MenuItem).cloned().collect();
    assert_eq!(ids(&items), MENU_IDS);
    let labels: Vec<String> = items.iter().map(|n| n.label.clone().unwrap().to_string()).collect();
    assert_eq!(labels, ["Siempre encima", "Ver como tarjeta", "Modo gaming", "Cerrar y seguir en la bandeja"]);
    // vertical, under the song (C61, C67)
    for w in items.windows(2) {
        assert!(w[1].bounds.top() > w[0].bounds.top());
    }
    let shape_bottom = find(&ns, "m-more").unwrap().bounds.bottom();
    assert!(find(&ns, "m-menu").unwrap().bounds.top() >= shape_bottom, "the menu covers the song");
    // «Siempre encima» flips the layer (top by default)
    assert!(read(cx, &m, |v| v.on_top()));
    click(cx, &m, "mm-top");
    assert!(!read(cx, &m, |v| v.on_top()));
    click(cx, &m, "mm-top");
    assert!(read(cx, &m, |v| v.on_top()));
    // Esc closes the menu, then goes back to the full window
    let mut v = VisualTestContext::from_window(m.h, cx);
    v.simulate_keystrokes("escape");
    v.run_until_parked();
    assert_eq!(read(cx, &m, |v| v.pop()), None);
    assert!(m.events.borrow().is_empty());
    cx.update_window(m.h, |_, window, cx| m.view.update(cx, |v, cx| v.expand(window, cx))).unwrap();
    assert_eq!(*m.events.borrow(), vec![HostEvent::Expand]);
    // the layout item says what it switches to
    click(cx, &m, "m-more");
    click(cx, &m, "mm-layout");
    assert_eq!(read(cx, &m, |v| (v.layout(), v.pop())), (Layout::Card, None));
    assert_eq!(read(cx, &m, |v| v.menu_texts()[1]), "Ver como barra");
}

/// QA C751: the room ⋯ makes is what the menu measures plus the pop's 6 px above and below, not
/// a fixed guess (the user saw the window grow «de más»); a wrapped line in the narrowest card
/// makes more room; the question too; closed, no room. Items 29 px, 30 apart.
#[gpui::test]
fn the_room_for_more_is_what_the_menu_needs(cx: &mut TestAppContext) {
    let pad = 2.0 * bakin_ui::tokens::SP_6;
    let m = open(cx, home("room-bar"), song());
    click(cx, &m, "m-more");
    let menu = find(&nodes(cx, m.h), "m-menu").unwrap().bounds;
    let room = read(cx, &m, |v| v.pop_room());
    assert!((room - (f32::from(menu.size.height) + pad).ceil()).abs() < 0.5, "room {room} for a menu of {:?}", menu.size);
    // (the test platform's text runs wider than DirectWrite's, so «Cerrar…» may wrap here: the
    // estimates POP_MENU/POP_ASK and the last item are checked with real fonts by the native smoke)
    let items: Vec<Node> = nodes(cx, m.h).into_iter().filter(|n| n.role == bakin_ui::registry::Role::MenuItem).collect();
    for n in &items[..3] {
        assert!((f32::from(n.bounds.size.height) - 29.0).abs() < 0.5, "{} is {:?} tall", n.id, n.bounds.size);
    }
    for w in items[..3].windows(2) {
        let step = f32::from(w[1].bounds.top() - w[0].bounds.top());
        assert!(step == 30.0, "{} to {}: {step} px (30)", w[0].id, w[1].id);
    }
    click(cx, &m, "m-more");
    assert_eq!(read(cx, &m, |v| v.pop_room()), 0.0);
    click(cx, &m, "m-more");
    click(cx, &m, "mm-gaming");
    let ask = find(&nodes(cx, m.h), "m-ask").unwrap().bounds;
    let room = read(cx, &m, |v| v.pop_room());
    assert!((room - (f32::from(ask.size.height) + pad).ceil()).abs() < 0.5, "room {room} for a question of {:?}", ask.size);

    // the narrowest card: «Cerrar y seguir en la bandeja» takes two lines, the room grows with it
    let dir = home("room-card");
    Prefs { layout: Layout::Card, card: bakin_ui::mini::CARD_MIN, ..Prefs::default() }.save(&dir);
    let m = open(cx, dir, song());
    action(cx, &m, view::HoverOn);
    click(cx, &m, "m-more");
    let narrow = find(&nodes(cx, m.h), "m-menu").unwrap().bounds;
    let room = read(cx, &m, |v| v.pop_room());
    assert!((room - (f32::from(narrow.size.height) + pad).ceil()).abs() < 0.5, "room {room} for a menu of {:?}", narrow.size);
    assert!(narrow.size.height > menu.size.height, "a long item wraps, it doesn't run out: {narrow:?} against {menu:?}");
    for n in nodes(cx, m.h).iter().filter(|n| n.role == bakin_ui::registry::Role::MenuItem) {
        assert!(n.bounds.right() <= narrow.right() + px(0.5), "{} runs out of the menu: {:?}", n.id, n.bounds);
    }
}

#[gpui::test]
fn the_gaming_mode_asks_once_then_goes_straight_on(cx: &mut TestAppContext) {
    let m = open(cx, home("gaming"), song());
    click(cx, &m, "m-more");
    click(cx, &m, "mm-gaming");
    assert_eq!(read(cx, &m, |v| v.pop()), Some(Pop::Ask));
    let ns = nodes(cx, m.h);
    assert!(find(&ns, "m-ask").is_some() && find(&ns, "m-ask-yes").is_some() && find(&ns, "m-ask-no").is_some());
    click(cx, &m, "m-ask-no");
    assert_eq!(read(cx, &m, |v| (v.pop(), v.through())), (None, false));
    click(cx, &m, "m-more");
    click(cx, &m, "mm-gaming");
    click(cx, &m, "m-ask-yes");
    assert_eq!(read(cx, &m, |v| (v.through(), v.layout())), (true, Layout::Info));
    assert_eq!(*m.events.borrow(), vec![HostEvent::Through(true)]);
    // the song only: nothing to press
    let ns = nodes(cx, m.h);
    assert!(ns.iter().all(|n| !n.role.interactive()), "{:?}", ids(&ns));
    // the way back (the tray), and the next time no question
    action(cx, &m, view::ThroughOff);
    assert_eq!(read(cx, &m, |v| (v.through(), v.layout())), (false, Layout::Bar));
    click(cx, &m, "m-more");
    click(cx, &m, "mm-gaming");
    assert_eq!(read(cx, &m, |v| (v.through(), v.pop())), (true, None));
    read(cx, &m, |v| v.flush());
    let told = bakin_core::ui_state::UiState::load(&bakin_core::ui_state::path(&m.dir));
    assert_eq!(told.get("mini.through-told"), Some("1"));
}

#[gpui::test]
fn space_plays_and_the_view_follows_the_player(cx: &mut TestAppContext) {
    let m = open(cx, home("space"), song());
    let mut v = VisualTestContext::from_window(m.h, cx);
    v.simulate_keystrokes("space");
    v.run_until_parked();
    assert_eq!(*m.fake.sent.borrow(), vec![Command::Toggle]);
    // the player changed: one wake-up, the new state drawn
    m.fake.now.borrow_mut().song.as_mut().unwrap().title = "Otro tema".into();
    m.wake.unbounded_send(()).unwrap();
    let ns = nodes(cx, m.h);
    assert_eq!(find(&ns, "m-title").unwrap().text.as_deref(), Some("Otro tema"));
}

#[gpui::test]
fn close_and_stay_in_the_tray_is_the_last_item(cx: &mut TestAppContext) {
    let m = open(cx, home("tray"), song());
    click(cx, &m, "m-more");
    click(cx, &m, "mm-tray");
    assert_eq!(*m.events.borrow(), vec![HostEvent::CloseToTray]);
}

#[gpui::test]
fn it_speaks_english_when_bakin_does(cx: &mut TestAppContext) {
    let dir = home("en");
    std::fs::write(dir.join("ui-settings.json"), r#"{"lang": "en"}"#).unwrap();
    let m = open(cx, dir, NowPlaying::default());
    let ns = nodes(cx, m.h);
    assert_eq!(find(&ns, "m-title").unwrap().text.as_deref(), Some("Nothing playing"));
    assert_eq!(read(cx, &m, |v| v.menu_texts()), vec!["Always on top", "Show as a card", "Gaming mode", "Close and keep playing in the tray"]);
}
