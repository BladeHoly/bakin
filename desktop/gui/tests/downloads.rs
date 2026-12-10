//! Layer 1 for Descargas, Convertir and the «Descargar» hub (PLAN-1.0 α6 D4–D6, QA C260–C266):
//! headless, over [`FakeDownloads`] (sample rows: nothing runs, nothing downloads). The rows and
//! their buttons, the pause banner, «Limpiar las listas», the log; files into Convertir and
//! «Convertir»; the hub's sections, a pasted link in «Un enlace», analysis and «Descargar».

use std::rc::Rc;
use std::sync::Arc;

use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::main_window::prefs::{MemoryPrefs, Prefs};
use bakin_ui::main_window::{Downloads, FakeDownloads, FakeLibrary, FakeStatus, MainWindow, Pending, View};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, TestAppContext, VisualTestContext};

fn open(cx: &mut TestAppContext, dl: Rc<FakeDownloads>) -> (AnyWindowHandle, Entity<MainWindow>) {
    open_sized(cx, dl, 840.0)
}

/// A taller window: a whole dialog in view without scrolling it.
fn open_sized(cx: &mut TestAppContext, dl: Rc<FakeDownloads>, height: f32) -> (AnyWindowHandle, Entity<MainWindow>) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1280.), px(height)) };
        let mut view = None;
        let p: Rc<dyn Prefs> = Rc::new(MemoryPrefs::with(&[("tabs", "downloads,convert")]));
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "Bakin"), cx, |window, cx| {
            let v = cx.new(|cx| {
                let mut m = MainWindow::new(Rc::new(FakeLibrary::default()), Rc::new(FakeStatus::default()), p, window, cx);
                m.set_downloads(dl, cx);
                m
            });
            view = Some(v.clone());
            v
        })
        .expect("open window");
        (handle, view.unwrap())
    })
}

fn nodes(cx: &mut TestAppContext, h: AnyWindowHandle) -> Vec<Node> {
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, window, _| registry::snapshot(window)).unwrap()
}

fn has(ns: &[Node], id: &str) -> bool {
    ns.iter().any(|n| n.id.as_ref() == id)
}

fn node(ns: &[Node], id: &str) -> Node {
    ns.iter().find(|n| n.id.as_ref() == id).unwrap_or_else(|| panic!("no node {id}: {:?}", ns.iter().map(|n| n.id.to_string()).collect::<Vec<_>>())).clone()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let at = node(&nodes(cx, h), id).bounds.center();
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_click(at, Modifiers::default());
    vcx.run_until_parked();
}

/// What a node says: its text, or its accessible name (buttons, badges).
fn say(ns: &[Node], id: &str) -> Option<String> {
    let n = node(ns, id);
    n.text.or(n.label).map(|s| s.to_string())
}

fn calls(dl: &FakeDownloads) -> Vec<String> {
    // the sidebar reads the follows and the presets on its own
    dl.calls.borrow().iter().map(|c| c.0.clone()).filter(|c| c != "follows_list" && c != "media_settings").collect()
}

/// C260: Descargas shows what runs, waits, failed and ended, and each row's button does its part.
#[gpui::test]
fn descargas_rows_and_their_buttons(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    click(cx, h, "view-downloads");
    assert_eq!(cx.update(|cx| v.read(cx).view), View::Downloads);
    let ns = nodes(cx, h);
    for id in ["dl-now", "dl-q-1", "dl-q-2", "dl-p-900", "dl-d-901", "dl-pause", "dl-clear", "dl-log-toggle"] {
        assert!(has(&ns, id), "{id}");
    }
    assert_eq!(node(&ns, "lib-title").text.as_deref(), Some("Descargas"));
    click(cx, h, "dl-q-1-x");
    assert!(!has(&nodes(cx, h), "dl-q-1"), "✕ takes it out of the queue");
    click(cx, h, "dl-pause");
    assert!(has(&nodes(cx, h), "dl-banner"), "the pause banner says why");
    click(cx, h, "dl-pause");
    assert!(!has(&nodes(cx, h), "dl-banner"));
    click(cx, h, "dl-p-900-retry");
    assert!(!has(&nodes(cx, h), "dl-p-900"), "«Reintentar» takes it off «Con problemas»");
    click(cx, h, "dl-log-toggle");
    assert!(has(&nodes(cx, h), "dl-log"));
    click(cx, h, "dl-clear");
    assert!(!has(&nodes(cx, h), "dl-d-901"));
    click(cx, h, "dl-now-x");
    assert_eq!(calls(&dl), ["remove_queued", "pause_queue", "resume_queue", "dl_retry", "dl_clear", "cancel_current"]);
}

/// C930: in Descargas the top search doesn't say «Buscar en Música» (it reads like a search of the
/// downloads): it goes back to the library, and says so. (The long placeholder: with the test
/// text system's one-em glyphs it doesn't fit the room and the box says «Buscar», C1038.)
#[gpui::test]
fn the_search_in_descargas_says_it_searches_the_library(cx: &mut TestAppContext) {
    let (h, v) = open(cx, Rc::new(FakeDownloads::default()));
    let long = |cx: &mut TestAppContext| cx.update(|cx| v.read(cx).search_placeholder_for(false));
    assert_eq!(long(cx).as_ref(), "Buscar en Música");
    click(cx, h, "view-downloads");
    assert_eq!(long(cx).as_ref(), "Buscar en la biblioteca");
    click(cx, h, "view-photos");
    assert_eq!(long(cx).as_ref(), "Buscar en Imágenes");
}

/// C261: nothing at all: the empty state, and its «Descargar» opens the hub.
#[gpui::test]
fn descargas_empty(cx: &mut TestAppContext) {
    let (h, v) = open(cx, Rc::new(FakeDownloads::empty()));
    click(cx, h, "view-downloads");
    let ns = nodes(cx, h);
    assert!(has(&ns, "dl-empty") && !has(&ns, "dl-pause"), "no «Pausar» with nothing");
    click(cx, h, "dl-empty-go");
    assert!(matches!(cx.update(|cx| v.read(cx).pending.clone()), Some(Pending::Hub { .. })));
}

/// C262: files into Convertir, the kind and the format, «Convertir» queues them.
#[gpui::test]
fn convertir_files_and_format(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::empty());
    let (h, v) = open(cx, dl.clone());
    click(cx, h, "view-convert");
    let ns = nodes(cx, h);
    assert!(has(&ns, "cv-drop") && has(&ns, "cv-go"));
    assert!(!node(&ns, "cv-go").enabled, "nothing to convert yet");
    cx.update(|cx| v.update(cx, |m, cx| m.convert_add(vec![r"C:\Muestras\foto.png".into(), r"C:\Muestras\otra.jpg".into()], cx)));
    let ns = nodes(cx, h);
    assert!(has(&ns, "cv-f-0") && has(&ns, "cv-f-1"));
    click(cx, h, "cv-kind-audio");
    click(cx, h, "cv-kind-image");
    click(cx, h, "cv-format-webp");
    assert_eq!(cx.update(|cx| v.read(cx).cv_target.clone()), "webp");
    click(cx, h, "cv-go");
    let last = dl.calls.borrow().last().cloned().unwrap();
    assert_eq!(last.0, "convert_start");
    assert_eq!(last.1["options"]["target"], "webp");
    assert_eq!(last.1["paths"].as_array().unwrap().len(), 2);
}

/// C263 (B13: the web's link box): the hub: four sections, a pasted link lands in «Un enlace» with
/// its choices under it; «Elegir formato y preset…» analyses, then «Descargar».
#[gpui::test]
fn the_hub_with_a_link(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "link".into(), text: Some("https://music.youtube.com/watch?v=abc".into()) }, cx)));
    let ns = nodes(cx, h);
    for id in ["hub", "hub-nav", "hub-link", "hub-link-result-0", "hub-link-result-1", "hub-link-result-2", "hub-liked-go"] {
        assert!(has(&ns, id), "{id}");
    }
    assert!(!has(&ns, "hub-presets") && !has(&ns, "btn-tools") && !has(&ns, "hub-close"), "no buttons at the bottom, as the web");
    assert_eq!(say(&ns, "hub-link-result-0").as_deref(), Some("Elegir formato y preset…"));
    assert_eq!(say(&ns, "hub-link-result-1").as_deref(), Some("Descargar music.youtube.com/watch?v=abc"));
    // «Elegir formato y preset…»: the hub gives way to `#media-dialog`, analysed at once (QA C731)
    click(cx, h, "hub-link-result-0");
    let ns = nodes(cx, h);
    assert!(has(&ns, "media-dialog") && !has(&ns, "hub-nav"), "the format dialog alone, as the web");
    assert!(node(&ns, "md-preset").focused, "it opens with the preset focused, as `showModal` (C797)");
    assert_eq!(say(&ns, "md-detected-kind").as_deref(), Some("Música"));
    assert!(say(&ns, "md-detected-why").unwrap_or_default().contains("se baja con «Música»"));
    assert_eq!(say(&ns, "md-title").as_deref(), Some("Tema de muestra"));
    for id in ["md-urls", "md-preset", "md-mode-audio", "md-format-opus", "md-quality-0", "md-clip", "md-summary", "md-go", "md-cancel"] {
        assert!(has(&ns, id), "{id}");
    }
    click(cx, h, "md-format-flac");
    assert!(!has(&nodes(cx, h), "md-quality-0"), "FLAC has no quality to choose");
    click(cx, h, "md-mode-video");
    let ns = nodes(cx, h);
    assert!(has(&ns, "md-height-720") && !has(&ns, "md-format-mp3"));
    click(cx, h, "md-height-720");
    click(cx, h, "md-go");
    let start = dl.calls.borrow().iter().find(|c| c.0 == "start").cloned().expect("start");
    assert_eq!(start.1["url"], "https://music.youtube.com/watch?v=abc");
    assert_eq!(start.1["options"]["preset"], "bimusic");
    assert_eq!(start.1["options"]["override"], serde_json::json!({"mode": "video", "video_max_height": 720}));
    assert!(cx.update(|cx| v.read(cx).hub.is_none()), "queued: the dialog closes");
    // «Bajando… [Ver]» (QA C737)
    let ns = nodes(cx, h);
    assert!(ns.iter().any(|n| n.label.as_deref() == Some("Bajando…") || n.text.as_deref() == Some("Bajando…")), "the web's toast");
    // the link is remembered: the empty box offers it (QA C736)
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "link".into(), text: None }, cx)));
    let ns = nodes(cx, h);
    assert_eq!(say(&ns, "hub-link-result-0").as_deref(), Some("music.youtube.com/watch?v=abc"));
    click(cx, h, "hub-link-result-0");
    assert_eq!(dl.calls.borrow().iter().filter(|c| c.0 == "start").count(), 2, "a recent link downloads with Enter");
    // the other sections are there
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "catalog".into(), text: None }, cx)));
    assert!(has(&nodes(cx, h), "cat-search"));
    click(cx, h, "hub-nav-spotify");
    assert!(has(&nodes(cx, h), "sp-resolve"));
    click(cx, h, "hub-nav-wallhaven");
    assert!(has(&nodes(cx, h), "wh-download"));
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_keystrokes("escape");
    vcx.run_until_parked();
    assert!(cx.update(|cx| v.read(cx).pending.is_none()), "Esc closes it");
    let _ = dl.snapshot();
}

/// C760: what the user chose by hand in «Descargar música o video» (Video, a resolution) stays when
/// the link's analysis answers after the click (it used to put the detected preset back: the full
/// smoke's C731 clicked «Video» before the analysis of a youtube.com link ended).
#[gpui::test]
fn a_late_analysis_keeps_the_choice_by_hand(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    let url = "https://music.youtube.com/watch?v=abc";
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "link".into(), text: Some(url.into()) }, cx)));
    click(cx, h, "hub-link-result-0");
    click(cx, h, "md-mode-video");
    click(cx, h, "md-height-720");
    let late = serde_json::json!({"ok": true, "detected": {"kind": "audio"}, "suggested": {"preset": "bimusic"}});
    cx.update(|cx| v.update(cx, |m, cx| m.md_analyzed(url, Ok(late), cx)));
    let md = cx.update(|cx| v.read(cx).hub.as_ref().and_then(|h| h.md.as_ref()).map(|m| (m.mode.to_string(), m.height.to_string())));
    assert_eq!(md, Some(("video".into(), "720".into())), "the late analysis undid the choice");
    assert!(has(&nodes(cx, h), "md-height-720"));
}

/// C272: Descargas' sidebar: the summary, «Configurar descargas…», «Herramientas», and each follow
/// with what its last check brought, «Revisar» and «Dejar de seguir» (C97 natively).
#[gpui::test]
fn descargas_sidebar_and_follows(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, _v) = open(cx, dl.clone());
    click(cx, h, "view-downloads");
    let ns = nodes(cx, h);
    for id in ["side-downloads", "dl-sum", "dl-settings", "dl-card", "fl-card", "fl-0-check", "fl-0-x", "fl-all"] {
        assert!(has(&ns, id), "{id}");
    }
    assert_eq!(node(&ns, "fl-0-line").text.as_deref(), Some("2 nuevos · 1 ya estaba · 1 falló (El video es privado.)"));
    click(cx, h, "fl-0-check");
    assert!(dl.calls.borrow().iter().any(|c| c.0 == "follow_check_now" && c.1["follow_id"] == "f1"));
    // «Configurar descargas…»: Configuración › Descargas, as the web
    click(cx, h, "dl-settings");
    assert!(has(&nodes(cx, h), "btn-set-tools"), "Configuración › Descargas, with Presets and Herramientas");
}

/// C270: Herramientas: each tool with its state, «Instalar lo que falta» asks only for those.
#[gpui::test]
fn herramientas_installs_what_is_missing(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| {
        m.open_pending(Pending::Hub { section: "link".into(), text: None }, cx);
        m.hub_panel(Some("tools"), cx);
    }));
    let ns = nodes(cx, h);
    assert_eq!(say(&ns, "tl-deno-badge").as_deref(), Some("Falta"));
    assert_eq!(say(&ns, "tl-yt-dlp-badge").as_deref(), Some("Lista"));
    assert_eq!(say(&ns, "tl-ffmpeg-meta").as_deref(), Some("N-121 · del sistema"));
    assert_eq!(say(&ns, "tl-install").as_deref(), Some("Instalar lo que falta"));
    click(cx, h, "tl-install");
    let call = dl.calls.borrow().iter().find(|c| c.0 == "tools_install").cloned().expect("tools_install");
    assert_eq!(call.1["names"], serde_json::json!(["deno"]));
    click(cx, h, "tl-check");
    assert_eq!(say(&nodes(cx, h), "tl-yt-dlp-badge").as_deref(), Some("Hay versión nueva"));
    click(cx, h, "tl-close");
    assert!(cx.update(|cx| v.read(cx).hub.is_none()), "its own dialog: «Cerrar» closes it");
}

/// C271 / C733: the web's whole preset editor: the preset to edit, every field, «Guardar».
#[gpui::test]
fn presets_list_and_editor(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open_sized(cx, dl.clone(), 1600.0);
    cx.update(|cx| v.update(cx, |m, cx| {
        m.open_pending(Pending::Hub { section: "link".into(), text: None }, cx);
        m.hub_panel(Some("presets"), cx);
    }));
    let ns = nodes(cx, h);
    for id in ["preset-dialog", "ps-pick", "ps-new", "ps-dup", "ps-del", "ps-name", "ps-desc", "ps-folder", "ps-mode", "ps-format", "ps-quality", "ps-template",
        "ps-sb", "ps-smin", "ps-smax", "ps-pdelay", "ps-rate", "ps-items", "ps-archive", "ps-thumb", "ps-meta", "ps-cookies-box-summary", "ps-import", "ps-scan", "ps-restore", "ps-close", "ps-save"] {
        assert!(has(&ns, id), "{id}");
    }
    assert!(!has(&ns, "ps-cmode"), "cookies folded while they're off");
    // B13 final (C797, C803): the picker focused; the folder button inside the folder's box
    assert!(node(&ns, "ps-pick").focused, "it opens with the preset to edit focused");
    let (folder, pick) = (node(&ns, "ps-folder").bounds, node(&ns, "ps-folder-pick").bounds);
    assert!(pick.left() >= folder.left() && pick.right() <= folder.right() && pick.top() >= folder.top() && pick.bottom() <= folder.bottom(), "`.gm-input-group`: {pick:?} inside {folder:?}");
    click(cx, h, "ps-cookies-box-summary");
    assert!(has(&nodes(cx, h), "ps-cmode") && has(&nodes(cx, h), "ps-cbrowser"));
    click(cx, h, "ps-name");
    let mut vcx = VisualTestContext::from_window(h, cx);
    vcx.simulate_input(" nueva");
    vcx.run_until_parked();
    click(cx, h, "ps-save");
    let save = dl.calls.borrow().iter().find(|c| c.0 == "media_save_preset").cloned().expect("save");
    assert_eq!(save.1["preset"]["id"], "bimusic");
    assert_eq!(save.1["preset"]["name"], "Música nueva");
    assert_eq!(save.1["preset"]["mode"], "audio");
    assert_eq!(save.1["preset"]["cookies_mode"], "off");
    // «Nuevo»: a copy of the default with its name, saved at once (the web's)
    click(cx, h, "ps-new");
    let n = dl.calls.borrow().iter().filter(|c| c.0 == "media_save_preset").last().cloned().unwrap();
    assert_eq!((n.1["preset"]["id"].as_str(), n.1["preset"]["name"].as_str()), (Some(""), Some("Preset nuevo")));
}

/// C732: «Seguir…» opens `#follow-dialog`: the preset, every how long, only what's new.
#[gpui::test]
fn follow_dialog(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "link".into(), text: Some("https://www.youtube.com/@canal".into()) }, cx)));
    assert_eq!(say(&nodes(cx, h), "hub-link-result-2").as_deref(), Some("Seguir…"));
    click(cx, h, "hub-link-result-2");
    let ns = nodes(cx, h);
    for id in ["follow-dialog", "fw-lead", "fw-preset", "fw-every-24", "fw-new", "fw-go"] {
        assert!(has(&ns, id), "{id}");
    }
    // B13 final (C797, C804): the preset focused; the lead wraps instead of ending in «…»
    assert!(node(&ns, "fw-preset").focused, "it opens with the preset focused");
    assert!(!node(&ns, "fw-lead").clipped && node(&ns, "fw-lead").bounds.size.height > px(30.), "the lead in two lines");
    click(cx, h, "fw-every-168");
    click(cx, h, "fw-go");
    let f = dl.calls.borrow().iter().find(|c| c.0 == "follow_add").cloned().expect("follow_add");
    assert_eq!(f.1["every_hours"], 168);
    assert_eq!(f.1["only_new"], true);
    assert_eq!(f.1["preset_id"], "bimusic");
    assert!(cx.update(|cx| v.read(cx).hub.is_none()));
}

/// C738: Herramientas from Configuración opens over it; closing it leaves Configuración there.
#[gpui::test]
fn tools_over_settings(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    click(cx, h, "view-downloads");
    click(cx, h, "dl-settings");
    click(cx, h, "btn-set-tools");
    let ns = nodes(cx, h);
    assert!(has(&ns, "tl-install") && has(&ns, "btn-set-tools"), "both: Herramientas over Configuración");
    click(cx, h, "tl-close");
    let ns = nodes(cx, h);
    assert!(!has(&ns, "tl-install") && has(&ns, "btn-set-tools"), "Configuración stays");
    assert_eq!(cx.update(|cx| v.read(cx).pending.clone()), Some(Pending::Settings));
}

/// C734 / C735: a file off Convertir's list, «Abrir» / «Mostrar» a converted one; «Listas · hoy»
/// by type: a song plays, a picture is «Ver», each «Mostrar en carpeta».
#[gpui::test]
fn convert_and_done_files(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    click(cx, h, "view-convert");
    cx.update(|cx| v.update(cx, |m, cx| m.convert_add(vec![r"C:\Muestras\foto.png".into(), r"C:\Muestras\otra.jpg".into()], cx)));
    click(cx, h, "cv-f-0-x");
    let ns = nodes(cx, h);
    assert!(has(&ns, "cv-f-0") && !has(&ns, "cv-f-1"), "one file left");
    {
        let mut b = dl.board.borrow_mut();
        b.convert[0].status = "done".into();
        b.convert[0].out = r"C:\Muestras\otra.webp".into();
    }
    let ns = nodes(cx, h);
    assert!(has(&ns, "cv-f-0-open") && has(&ns, "cv-f-0-show") && !has(&ns, "cv-f-0-x"));
    click(cx, h, "cv-f-0-show");
    let c = dl.calls.borrow().iter().find(|c| c.0 == "convert_open").cloned().expect("convert_open");
    assert_eq!((c.1["path"].as_str(), c.1["reveal"].as_bool()), (Some(r"C:\Muestras\otra.webp"), Some(true)));
    click(cx, h, "view-downloads");
    let ns = nodes(cx, h);
    assert!(has(&ns, "dl-d-901-play") && has(&ns, "dl-d-901-open"), "a song: «Reproducir» and «Mostrar en carpeta»");
    assert_eq!(say(&ns, "dl-d-902-view").as_deref(), Some("Abrir Fondo de muestra"), "a picture: «Ver» (named for the reader)");
    click(cx, h, "dl-d-902-view");
    let o = dl.calls.borrow().iter().find(|c| c.0 == "dl_open").cloned().expect("dl_open");
    assert_eq!(o.1["path"], r"C:\Muestras\Fondo de muestra.jpg");
}

/// C91 / C113 natively: Spotify row by row; a doubtful one has «Otro…», a missing one «Elegir…».
#[gpui::test]
fn spotify_row_by_row(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "spotify".into(), text: None }, cx)));
    click(cx, h, "sp-resolve");
    let ns = nodes(cx, h);
    for id in ["sp-lead", "sp-0", "sp-1", "sp-0-other", "sp-1-other", "sp-status", "sp-download"] {
        assert!(has(&ns, id), "{id}");
    }
    assert_eq!(node(&ns, "sp-status").text.as_deref(), Some("1 de 2 encontrados."));
    assert_eq!(say(&ns, "sp-download").as_deref(), Some("Bajar (1)"));
    cx.update(|cx| {
        v.update(cx, |m, _| {
            let sp = m.hub.as_mut().unwrap().sp.as_mut().unwrap();
            sp.picked.insert(1, 0);
            sp.ticks.insert(1, true);
        })
    });
    assert_eq!(say(&nodes(cx, h), "sp-download").as_deref(), Some("Bajar (2)"));
    click(cx, h, "sp-download");
    let call = dl.calls.borrow().iter().find(|c| c.0 == "catalog_download").cloned().expect("catalog_download");
    let ids: Vec<&str> = call.1["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["a1", "b1"]);
}

/// C40 natively: Wallhaven's grid, «Ya lo tienes» can't be picked, «Bajar (n)» queues the ids.
#[gpui::test]
fn wallhaven_grid_picks_and_queues(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "wallhaven".into(), text: None }, cx)));
    click(cx, h, "wh-go");
    let ns = nodes(cx, h);
    assert!(has(&ns, "wh-grid-0") && has(&ns, "wh-grid-5"), "{:?} {:?}", calls(&dl), ns.iter().filter(|n| n.id.starts_with("wh")).map(|n| n.id.to_string()).collect::<Vec<_>>());
    assert!(dl.calls.borrow().iter().any(|c| c.0 == "catalog_thumbs" && c.1["urls"].as_array().unwrap().len() == 6), "thumbnails through the shell's cache");
    click(cx, h, "wh-grid-0");
    click(cx, h, "wh-grid-5");
    // one you have can be picked too (another size, or replaced after asking: QA C281, C282)
    assert_eq!(say(&nodes(cx, h), "wh-download").as_deref(), Some("Bajar (2)"));
    // picks close together are saved once, the last state (QA C49: calls could land out of order)
    cx.executor().advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(dl.calls.borrow().iter().filter(|c| c.0 == "wh_selection" && c.1.get("items").is_some()).count(), 1, "one save for both picks");
    let saved = dl.calls.borrow().iter().rev().find(|c| c.0 == "wh_selection" && c.1.get("items").is_some()).cloned().expect("the Selección is saved");
    assert_eq!(saved.1["items"].as_array().unwrap().len(), 2);
    click(cx, h, "wh-download");
    let call = dl.calls.borrow().iter().find(|c| c.0 == "wh_queue").cloned().expect("wh_queue");
    let ids: Vec<&str> = call.1["wants"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["w0", "w5"]);
    assert_eq!(call.1["on_exists"], "ask", "asks once if some are already there in that size");
}

/// α6 leftover (QA C277): «Buscar música» with «Álbumes» / «Artistas»: tiles that open their page,
/// «Bajar todo» queues the album as one list, «← Resultados» goes back; songs ticked on a page add up.
#[gpui::test]
fn catalog_tiles_open_their_page(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::default());
    let (h, v) = open(cx, dl.clone());
    cx.update(|cx| v.update(cx, |m, cx| m.open_pending(Pending::Hub { section: "catalog".into(), text: Some("muestra".into()) }, cx)));
    let _ = nodes(cx, h);
    click(cx, h, "cat-kind-albums");
    let ns = nodes(cx, h);
    let search = dl.calls.borrow().iter().rev().find(|c| c.0 == "catalog_search").cloned().expect("a search");
    assert_eq!(search.1["kind"], "albums");
    assert!(has(&ns, "cat-t-0") && has(&ns, "cat-t-1"), "two album tiles");
    assert!(node(&ns, "hub").bounds.size.width > px(700.), "tiles widen the hub");
    click(cx, h, "cat-t-0");
    let ns = nodes(cx, h);
    assert_eq!(node(&ns, "cat-page-title").text.as_deref(), Some("Disco de muestra"));
    assert_eq!(node(&ns, "cat-page-sub").text.as_deref(), Some("Album · Artista · 2026 · 2 temas"));
    assert!(has(&ns, "cat-0") && has(&ns, "cat-1") && has(&ns, "cat-page-all"));
    click(cx, h, "cat-0-check");
    assert_eq!(say(&nodes(cx, h), "cat-download").as_deref(), Some("Bajar (1)"));
    click(cx, h, "cat-page-all");
    let call = dl.calls.borrow().iter().rev().find(|c| c.0 == "catalog_download").cloned().expect("Bajar todo");
    assert_eq!(call.1["items"][0]["kind"], "album");
    assert_eq!(call.1["items"][0]["playlist"], "OLAK5uy_1");
    click(cx, h, "cat-back");
    let ns = nodes(cx, h);
    assert!(!has(&ns, "cat-page-title") && has(&ns, "cat-t-0"), "back to the results");
    click(cx, h, "cat-kind-artists");
    click(cx, h, "cat-t-0");
    let ns = nodes(cx, h);
    assert!(has(&ns, "cat-albums-title") && !has(&ns, "cat-page-all"), "an artist: its songs and albums, no «Bajar todo»");
    click(cx, h, "cat-download");
    let call = dl.calls.borrow().iter().rev().find(|c| c.0 == "catalog_download").cloned().unwrap();
    assert_eq!(call.1["items"].as_array().unwrap().len(), 1, "the song ticked on the album's page");
}

/// C793 (B13 final): a job that ends says so, as the web's `finished` / `doneToast`: «Listo: {n}
/// descarga lista» growing in one toast while jobs keep ending, «Error: …» with «Ver» when it fails.
/// Before, the native app said nothing at the end («Bajando…» was the last word).
#[gpui::test]
fn a_job_that_ends_says_so(cx: &mut TestAppContext) {
    let dl = Rc::new(FakeDownloads::empty());
    let (h, v) = open(cx, dl.clone());
    let toasts = |cx: &mut TestAppContext| cx.update(|cx| v.read(cx).mus.toasts.items().iter().map(|t| t.text.to_string()).collect::<Vec<_>>());
    let end = |cx: &mut TestAppContext, ev: serde_json::Value| {
        dl.board.borrow_mut().apply(&ev);
        cx.update(|cx| v.update(cx, |m, cx| m.job_finished_toast(cx)));
    };
    end(cx, serde_json::json!({"kind": "finished", "outcome": "ok", "message": "Listo", "lane": "media", "count": 1, "skipped": 0, "dir": "C:\\M"}));
    assert_eq!(toasts(cx), ["Listo: 1 descarga lista"]);
    end(cx, serde_json::json!({"kind": "finished", "outcome": "ok", "message": "Listo", "lane": "media", "count": 2, "skipped": 1, "dir": "C:\\M"}));
    assert_eq!(toasts(cx), ["Listo: 3 descargas listas · 1 ya estaba"], "the same toast grows");
    end(cx, serde_json::json!({"kind": "finished", "outcome": "error", "message": "El video es privado o ya no está disponible. (Private video)"}));
    assert!(toasts(cx).iter().any(|t| t == "Error: El video es privado o ya no está disponible. (Private video)"));
    // the same end seen again (a redraw) is not toasted twice
    cx.update(|cx| v.update(cx, |m, cx| m.job_finished_toast(cx)));
    assert_eq!(toasts(cx).len(), 2);
    // C805: the engine's tally becomes what failed and why; a long toast wraps inside the window
    let long = format!("Listo: 0 descargados, 1 con error. «{}» no se pudo bajar: El video es privado o ya no está disponible. (Private video)", "x".repeat(180));
    end(cx, serde_json::json!({"kind": "finished", "outcome": "error", "message": long}));
    assert!(toasts(cx).iter().any(|t| t.starts_with("Error: «xxx") && !t.contains("Listo: 0")), "{:?}", toasts(cx));
    let ns = nodes(cx, h);
    for n in ns.iter().filter(|n| n.id.starts_with("music-toast-") && !n.id.ends_with("-action")) {
        assert!(n.bounds.left() >= px(0.) && n.bounds.right() <= px(1280.), "{} past the window: {:?}", n.id, n.bounds);
    }
}

/// C790 (B13 final): Convertir's empty state sits one 12 px gap lower than right after the head,
/// as the web's (the empty `ul.cv-list` before it takes the card's gap).
#[gpui::test]
fn convertir_empty_state_where_the_web_has_it(cx: &mut TestAppContext) {
    let (h, _v) = open(cx, Rc::new(FakeDownloads::empty()));
    click(cx, h, "view-convert");
    let ns = nodes(cx, h);
    let (head, empty) = (node(&ns, "cv-drop-title").bounds, node(&ns, "cv-drop-empty").bounds);
    assert!(empty.top() - head.bottom() >= px(24.), "12 px gap + the empty list's 12: {head:?} / {empty:?}");
}
