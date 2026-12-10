//! Layer 1 for Configuración, Apariencia and the first-run guide (PLAN-1.0 α7 P7–P10, QA
//! C310–C329): headless, no GPU, a temporary data folder.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use bakin_ui::images::{self, GeneratedThumbs, ImageCache, SharedCache};
use bakin_ui::look::{self, Glass, Look, Preset, WindowFill};
use bakin_ui::main_window::prefs::{MemoryPrefs, Prefs};
use bakin_ui::main_window::settings::{FolderHost, SettingsHost, SECTIONS};
use bakin_ui::main_window::{FakeLibrary, FakeStatus, MainWindow, Pending};
use bakin_ui::registry::{self, Node};
use gpui::{point, px, size, AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext};
use serde_json::{json, Value};

struct GameHost(std::path::PathBuf);
impl SettingsHost for GameHost {
    fn data_dir(&self) -> std::path::PathBuf {
        self.0.clone()
    }
    fn game_mode(&self) -> bool {
        true
    }
}

fn open(cx: &mut TestAppContext, dir: &Path, prefs: Rc<MemoryPrefs>) -> (AnyWindowHandle, Entity<MainWindow>) {
    cx.update(|cx| {
        bakin_ui::init(cx);
        if cx.try_global::<SharedCache>().is_none() {
            let c = ImageCache::new(Arc::new(GeneratedThumbs), images::CAP_BYTES, 0, cx);
            cx.set_global(SharedCache(c));
        }
    });
    let dir = dir.to_path_buf();
    cx.update(|cx| {
        let bounds = Bounds { origin: point(px(0.), px(0.)), size: size(px(1280.), px(860.)) };
        let mut view = None;
        let p: Rc<dyn Prefs> = prefs;
        let (handle, _) = gpui_kit::open_window(bakin_ui::window::options(bounds, "Bakin"), cx, |window, cx| {
            let v = cx.new(|cx| {
                let mut m = MainWindow::new(Rc::new(FakeLibrary::default()), Rc::new(FakeStatus::default()), p, window, cx);
                m.set_settings_host(Rc::new(FolderHost(dir)), cx);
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

fn file(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("ui-settings.json")).unwrap()).unwrap()
}

/// C310, C311: ⚙ opens Configuración on General with its nine sections; each section shows only
/// its own settings; it remembers the last one; Esc closes it.
#[gpui::test]
fn every_section_once(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let prefs = Rc::new(MemoryPrefs::default());
    let (h, m) = open(cx, t.path(), prefs.clone());
    m.update(cx, |m, cx| m.open_pending(Pending::Settings, cx));
    let ns = nodes(cx, h);
    assert!(has(&ns, "settings"), "the dialog");
    for (k, _) in SECTIONS {
        assert!(has(&ns, &format!("set-nav-{k}")), "{k} in the nav");
    }
    assert!(has(&ns, "set-sec-general") && has(&ns, "ui-lang") && has(&ns, "data-dir"));
    for (k, own) in [("appearance", "look-preset"), ("wallpapers", "wp-paused"), ("music", "po-fade"), ("keys", "hk-gaming"), ("downloads", "out-dir"), ("accounts", "wh-key"), ("home", "lan-on"), ("usage", "usage-refresh")] {
        m.update(cx, |m, cx| m.settings_section(k, cx));
        let ns = nodes(cx, h);
        assert!(has(&ns, &format!("set-sec-{k}")) && has(&ns, own), "{k} shows {own}");
        assert!(!has(&ns, "ui-lang"), "{k} shows only its own");
    }
    assert_eq!(prefs.get("settings.section").as_deref(), Some("usage"));
    m.update(cx, |m, cx| m.close_settings(cx));
    m.update(cx, |m, cx| m.open_settings(None, cx));
    assert_eq!(m.read_with(cx, |m, _| m.settings.as_ref().map(|s| s.section)), Some("usage"), "opens where it was");
    m.update(cx, |m, cx| m.open_settings(Some("music"), cx));
    assert_eq!(m.read_with(cx, |m, _| m.settings.as_ref().map(|s| s.section)), Some("music"), "or on the section asked for");
}

/// C312 (C93 moved from pytest): «Portadas en los resultados» and the hourly limit write only the
/// engine's keys, cleaned; the hub's own switch follows.
#[gpui::test]
fn catalog_covers_and_limit(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let prefs = Rc::new(MemoryPrefs::default());
    let (_h, m) = open(cx, t.path(), prefs.clone());
    m.update(cx, |m, cx| {
        m.open_settings(Some("downloads"), cx);
        m.settings_set(json!({"catalog_covers": false, "catalog_hourly": 5000, "out_dir": "C:/hack"}), cx);
    });
    let f = file(t.path());
    assert_eq!((f["catalog_covers"].clone(), f["catalog_hourly"].clone()), (json!(false), json!(1000)));
    assert_ne!(f["out_dir"], json!("C:/hack"));
    assert_eq!(prefs.get("catalog.covers").as_deref(), Some("off"));
    m.update(cx, |m, cx| m.settings_set(json!({"catalog_covers": true}), cx));
    assert_eq!(prefs.get("catalog.covers").as_deref(), Some("on"));
}

/// C313–C315: presets and «Personalizado» on glass-midas' tokens, drawn at once; game mode is
/// Sobrio without losing the choice; the cover tint and «Refractar el escritorio» start off.
#[gpui::test]
fn appearance(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let prefs = Rc::new(MemoryPrefs::default());
    let (h, m) = open(cx, t.path(), prefs.clone());
    let current = |cx: &mut TestAppContext| cx.update(|cx| look::current(cx)).expect("a look");
    // a new Bakin starts on Bakin Original (the web 0.24 look), saved so later starts keep it
    assert_eq!(current(cx).preset, Preset::NEW_INSTALL);
    assert_eq!(prefs.get(look::PREF_PRESET).as_deref(), Some("original"));
    m.update(cx, |m, cx| m.set_preset(Preset::Sobrio, cx));
    assert_eq!(current(cx), Look::preset(Preset::Sobrio));
    assert_eq!(prefs.get(look::PREF_PRESET).as_deref(), Some("sobrio"));
    // Personalizado starts from what's drawn
    m.update(cx, |m, cx| m.set_preset(Preset::Custom, cx));
    assert_eq!(current(cx).glass, Glass::Solid);
    // C981: Noche / OLED's black ground reaches the background; Personalizado starts from it
    m.update(cx, |m, cx| m.set_preset(Preset::Noche, cx));
    assert!(m.read_with(cx, |m, _| m.backdrop_state().black()), "Noche / OLED: the background goes black");
    m.update(cx, |m, cx| m.set_preset(Preset::Custom, cx));
    assert_eq!((current(cx).preset, current(cx).ground), (Preset::Custom, look::Ground::Black));
    m.update(cx, |m, cx| m.set_look(Look { preset: Preset::Custom, window: WindowFill::Transparent, amount: 80, glass: Glass::Frost, ..Look::preset(Preset::Original) }, cx));
    assert!((current(cx).fill_alpha() - 0.2).abs() < 1e-6);
    assert!(!m.read_with(cx, |m, _| m.backdrop_state().black()));
    m.update(cx, |m, cx| m.open_settings(Some("appearance"), cx));
    let ns = nodes(cx, h);
    assert!(has(&ns, "look-warning"), "80 % warns (never refuses)");
    assert!(has(&ns, "look-amount") && has(&ns, "look-glass") && has(&ns, "look-ground"));
    // C983: one tile per preset
    for p in Preset::ALL {
        assert!(has(&ns, &format!("look-preset-{}", p.key())), "{p:?}");
    }
    // a new frost was asked for when the blur changed
    m.update(cx, |m, cx| m.set_look(Look { blur: look::Level::Low, ..m.look() }, cx));
    assert_eq!(m.read_with(cx, |m, _| m.backdrop_state().frost().blur), bakin_ui::tokens::GM_BLUR_SM);
    // off by default
    assert!(!m.read_with(cx, |m, _| m.refract_on()));
    assert_ne!(prefs.get("bg.tint").as_deref(), Some("on"));
    // game mode: Sobrio drawn, the choice kept
    m.update(cx, |m, cx| m.set_settings_host(Rc::new(GameHost(t.path().to_path_buf())), cx));
    assert_eq!(current(cx), Look::preset(Preset::Sobrio));
    assert_eq!(m.read_with(cx, |m, _| m.look().preset), Preset::Custom);
}

/// C1002: game mode coming or going while the window is open: Sobrio is drawn while it lasts, and
/// the saved look (Cristal) comes back whole after, without touching Apariencia.
#[gpui::test]
fn game_mode_coming_and_going_restores_the_look(cx: &mut TestAppContext) {
    struct SwitchHost(std::path::PathBuf, Rc<std::cell::Cell<bool>>);
    impl SettingsHost for SwitchHost {
        fn data_dir(&self) -> std::path::PathBuf {
            self.0.clone()
        }
        fn game_mode(&self) -> bool {
            self.1.get()
        }
    }
    let t = tempfile::tempdir().unwrap();
    let prefs = Rc::new(MemoryPrefs::default());
    let (h, m) = open(cx, t.path(), prefs.clone());
    let gaming = Rc::new(std::cell::Cell::new(false));
    m.update(cx, |m, cx| m.set_settings_host(Rc::new(SwitchHost(t.path().to_path_buf(), gaming.clone())), cx));
    m.update(cx, |m, cx| m.set_preset(Preset::Cristal, cx));
    let current = |cx: &mut TestAppContext| cx.update(|cx| look::current(cx)).expect("a look");
    assert_eq!(current(cx), Look::preset(Preset::Cristal));
    gaming.set(true);
    let _ = nodes(cx, h); // a frame
    assert_eq!(current(cx), Look::preset(Preset::Sobrio), "game mode draws Sobrio");
    assert_eq!(prefs.get(look::PREF_PRESET).as_deref(), Some("cristal"), "the choice is kept");
    gaming.set(false);
    let _ = nodes(cx, h);
    assert_eq!(current(cx), Look::preset(Preset::Cristal), "Cristal comes back after game mode");
}

/// C982: a choice saved before the presets changed maps to the new one at start: «vidrio» →
/// Bakin Original; a «Personalizado» equal to the old Cristal → Cristal; the user's own tuning stays.
#[gpui::test]
fn old_presets_migrate_once(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let vidrio = Rc::new(MemoryPrefs::default());
    vidrio.set(look::PREF_PRESET, "vidrio");
    let (_h, _m) = open(cx, t.path(), vidrio.clone());
    assert_eq!(vidrio.get(look::PREF_PRESET).as_deref(), Some("original"));
    assert_eq!(cx.update(|cx| look::current(cx)).unwrap(), Look::preset(Preset::Original));
    let old = |pairs: &[(&str, &str)]| {
        let p = Rc::new(MemoryPrefs::default());
        for (k, v) in pairs {
            p.set(k, v);
        }
        p
    };
    let cristal = old(&[("look.preset", "custom"), ("look.window", "blurred"), ("look.amount", "35"), ("look.glass", "refraction"), ("look.blur", "high"), ("look.thickness", "mid"), ("look.tint", "dark"), ("look.saturation", "md")]);
    let (_h, _m) = open(cx, t.path(), cristal.clone());
    assert_eq!(cristal.get(look::PREF_PRESET).as_deref(), Some("cristal"));
    assert_eq!(cx.update(|cx| look::current(cx)).unwrap(), Look::preset(Preset::Cristal));
    // the user's own tuning (their report: transparent 100 %, frosted, light tint) stays
    let mine = old(&[("look.preset", "custom"), ("look.window", "transparent"), ("look.amount", "100"), ("look.glass", "frost"), ("look.blur", "high"), ("look.thickness", "mid"), ("look.tint", "light"), ("look.saturation", "md")]);
    let (_h, _m) = open(cx, t.path(), mine.clone());
    assert_eq!(mine.get(look::PREF_PRESET).as_deref(), Some("custom"));
    let l = cx.update(|cx| look::current(cx)).unwrap();
    assert_eq!((l.window, l.amount, l.light), (WindowFill::Transparent, 100, true));
}

/// C811: a Bakin used before starts on Bakin Original (the look it drew) when nothing is saved,
/// saved now; a saved preset is never touched, whatever the folder.
#[gpui::test]
fn an_existing_profile_keeps_its_preset(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("ui-settings.json"), r#"{"lang": "es"}"#).unwrap();
    let prefs = Rc::new(MemoryPrefs::default());
    let (_h, _m) = open(cx, t.path(), prefs.clone());
    assert_eq!(cx.update(|cx| look::current(cx)).unwrap().preset, Preset::Original);
    assert_eq!(prefs.get(look::PREF_PRESET).as_deref(), Some("original"));
    let fresh = tempfile::tempdir().unwrap();
    for dir in [t.path(), fresh.path()] {
        let saved = Rc::new(MemoryPrefs::default());
        saved.set(look::PREF_PRESET, "sobrio");
        let (_h, _m) = open(cx, dir, saved.clone());
        assert_eq!(saved.get(look::PREF_PRESET).as_deref(), Some("sobrio"), "never changed");
        assert_eq!(cx.update(|cx| look::current(cx)).unwrap().preset, Preset::Sobrio);
    }
}

/// C316: Atajos keeps the shell's rules: another action's combination is refused with why;
/// cleared, it's free again.
#[gpui::test]
fn hotkeys(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let (_h, m) = open(cx, t.path(), Rc::new(MemoryPrefs::default()));
    m.update(cx, |m, cx| {
        m.open_settings(Some("keys"), cx);
        m.settings_record(Some("mini"), cx);
        m.settings_hotkey("mini", "ctrl+shift+KeyG", cx);
    });
    let note = m.read_with(cx, |m, _| m.settings.as_ref().unwrap().hotkey_note.clone());
    assert!(note.is_some_and(|(a, _)| a == "mini"), "refused, with why");
    m.update(cx, |m, cx| m.settings_hotkey("mini", "ctrl+alt+KeyM", cx));
    let hk = m.read_with(cx, |m, _| m.settings.as_ref().unwrap().hotkeys.clone());
    assert_eq!(hk[1], ("mini".to_string(), "ctrl+alt+KeyM".to_string()));
    assert!(m.read_with(cx, |m, _| m.settings.as_ref().unwrap().recording.is_none()));
}

/// C317: a new download folder with Bakin's folders in the old one asks «¿Mover tus
/// descargas?»; «Solo cambiar la carpeta» leaves them where they are.
#[gpui::test]
fn the_download_folder_asks_before_moving(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(old.path().join("Música")).unwrap();
    std::fs::write(old.path().join("Música").join(".bakin-media.json"), "{}").unwrap();
    std::fs::create_dir_all(old.path().join("Mis cosas")).unwrap();
    bakin_core::settings::save(t.path(), &{
        let mut s = bakin_core::settings::load(t.path());
        s.insert("out_dir".into(), json!(old.path().display().to_string()));
        s
    })
    .unwrap();
    let (_h, m) = open(cx, t.path(), Rc::new(MemoryPrefs::default()));
    m.update(cx, |m, cx| {
        m.open_settings(Some("downloads"), cx);
        m.settings_out_dir(new.path().to_path_buf(), cx);
    });
    let ask = m.read_with(cx, |m, _| m.settings.as_ref().unwrap().move_ask.clone()).expect("it asks");
    assert_eq!(ask.folders, vec!["Música".to_string()], "only Bakin's folders");
    m.update(cx, |m, cx| m.settings_switch_out_dir(new.path(), cx));
    assert_eq!(file(t.path())["out_dir"], json!(new.path().display().to_string()));
    assert!(old.path().join("Música").is_dir(), "nothing moved");
    // a folder inside the data folder is refused with why
    m.update(cx, |m, cx| m.settings_switch_out_dir(&t.path().join("x"), cx));
    assert!(m.read_with(cx, |m, _| m.settings.as_ref().unwrap().note.clone()).is_some());
    assert_eq!(file(t.path())["out_dir"], json!(new.path().display().to_string()), "and the folder stays");
}

/// C318, C319: a new Bakin opens the guide; the language changes as often as wanted; a folder
/// added can be taken out again; the privacy step lists what leaves the PC; «Empezar» or
/// «Saltar» end it for good.
#[gpui::test]
fn the_first_run_guide(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let music = tempfile::tempdir().unwrap();
    let (h, m) = open(cx, t.path(), Rc::new(MemoryPrefs::default()));
    m.update(cx, |m, cx| m.welcome_if_first_run(cx));
    let ns = nodes(cx, h);
    assert!(has(&ns, "welcome") && has(&ns, "welcome-lang") && has(&ns, "welcome-out-pick"));
    for lang in ["en", "es", "en", "es"] {
        m.update(cx, |m, cx| m.welcome_lang(lang, cx));
        assert_eq!(bakin_core::i18n::lang().code(), lang, "every change counts");
    }
    m.update(cx, |m, cx| {
        m.welcome_step(2, cx);
        m.welcome_add_folder(music.path().to_path_buf(), cx);
    });
    let folders = m.read_with(cx, |m, _| m.welcome.as_ref().unwrap().folders.clone());
    assert_eq!(folders.len(), 1);
    assert!(has(&nodes(cx, h), "welcome-folder-0-remove"));
    m.update(cx, |m, cx| m.welcome_remove_folder(&folders[0].0, cx));
    assert!(m.read_with(cx, |m, _| m.welcome.as_ref().unwrap().folders.is_empty()), "undone");
    m.update(cx, |m, cx| m.welcome_step(4, cx));
    let ns = nodes(cx, h);
    assert!(has(&ns, "privacy-0") && has(&ns, "privacy-7") && has(&ns, "welcome-privacy-lead"));
    cx.update_window(h, |_, window, cx| m.update(cx, |m, cx| m.welcome_done(true, window, cx))).unwrap();
    assert!(m.read_with(cx, |m, _| m.welcome.is_none()));
    assert!(t.path().join("ui-settings.json").is_file(), "a used Bakin now");
    assert!(!bakin_core::settings::first_run(t.path()));
    m.update(cx, |m, cx| m.welcome_if_first_run(cx));
    assert!(m.read_with(cx, |m, _| m.welcome.is_none()), "never again");
}

/// C320: Música's settings reach the player (fade, EQ, output) and the settings file (even
/// volume); an output that's gone says so and plays on Windows' default.
#[gpui::test]
fn music_settings_reach_the_player(cx: &mut TestAppContext) {
    let t = tempfile::tempdir().unwrap();
    let (h, m) = open(cx, t.path(), Rc::new(MemoryPrefs::default()));
    m.update(cx, |m, cx| {
        m.open_settings(Some("music"), cx);
        m.settings_set(json!({"loudness_mode": "loud", "loudness_preamp": 9}), cx);
    });
    let f = file(t.path());
    assert_eq!((f["loudness_mode"].clone(), f["loudness_preamp"].clone()), (json!("off"), json!(6.0)));
    m.update(cx, |m, cx| {
        m.playback.post(json!({"cmd": "set", "device": "un-parlante-que-ya-no-está"}));
        m.open_settings(Some("music"), cx);
    });
    assert!(has(&nodes(cx, h), "out-gone"));
    let audio = m.read_with(cx, |m, _| m.playback.audio());
    assert_eq!(audio["device"], json!("un-parlante-que-ya-no-está"));
}
