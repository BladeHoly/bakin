//! Music and video downloads through yt-dlp (`bakin/mediadl.py`, PLAN-1.0 D1): presets and
//! `media.json`, «¿audio o video?», yt-dlp's arguments, the runner that turns its lines into
//! events, the friendly errors (the same texts: the smoke checks them), cookies (browser, file or
//! the vault), `archive.txt` and «registrar lo que ya tengo».
//!
//! Presets are kept as JSON objects, in the engine's key order: they travel inside `queue.json`'s
//! items and `media.json` as Python wrote them, and both sides read each other's (R41).

pub mod archive;
pub mod args;
pub mod cookies;
pub mod errors;
pub mod run;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

pub use args::{build_args, cap_template, parse_section, safe_name_args};
pub use errors::friendly_error;

pub type Preset = Map<String, Value>;

pub const ARCHIVE: &str = "archive.txt";
/// Marks a media folder as a library collection.
pub const MARKER: &str = ".bakin-media.json";
pub const AUDIO_FORMATS: [&str; 7] = ["mp3", "m4a", "opus", "flac", "ogg", "wav", "best"];
pub const AUDIO_QUALITIES: [&str; 4] = ["0", "320", "192", "128"];
pub const BROWSERS: [&str; 8] = ["brave", "firefox", "chrome", "edge", "chromium", "opera", "vivaldi", "whale"];
/// Browsers whose cookies yt-dlp can't read on Windows (app-bound encryption).
pub const LOCKED_BROWSERS: [&str; 7] = ["brave", "chrome", "chromium", "edge", "opera", "vivaldi", "whale"];
pub const AUDIO_EXT: [&str; 7] = ["mp3", "m4a", "opus", "flac", "ogg", "wav", "aac"];
pub const LIKED_MUSIC_URL: &str = "https://music.youtube.com/playlist?list=LM";
/// The cookies imported into Bakin's vault.
pub const VAULT_COOKIES: &str = "cookies-youtube";

pub const TEMPLATES: [(&str, &str); 5] = [
    ("artist", "%(uploader)s - %(title)s [%(id)s].%(ext)s"),
    ("index", "%(playlist_index)02d - %(title)s [%(id)s].%(ext)s"),
    ("title", "%(title)s [%(id)s].%(ext)s"),
    ("date", "%(upload_date>%Y%m%d)s - %(title)s [%(id)s].%(ext)s"),
    ("artist_folder", "%(uploader)s\\%(title)s [%(id)s].%(ext)s"),
];
pub const SPONSORBLOCK: [(&str, &str); 4] =
    [("off", ""), ("conservative", "sponsor"), ("moderate", "sponsor,selfpromo"), ("aggressive", "sponsor,selfpromo,intro,outro")];

pub fn template(key: &str) -> &'static str {
    TEMPLATES.iter().find(|t| t.0 == key).map(|t| t.1).unwrap_or(TEMPLATES[0].1)
}

/// Something that stops a download before it starts (no yt-dlp, the cookies aren't there…).
#[derive(Debug, Clone, PartialEq)]
pub struct MediaError(pub String);

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MediaError {}

pub(crate) fn re(p: &'static str) -> Regex {
    Regex::new(p).expect("a valid pattern")
}

macro_rules! lazy_re {
    ($name:ident, $p:expr) => {
        pub(crate) fn $name() -> &'static regex::Regex {
            static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
            R.get_or_init(|| crate::mediadl::re($p))
        }
    };
}
pub(crate) use lazy_re;

// ------------------------------------------------------------------ Python's conversions

/// Python's `str(v)`.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Null => "None".into(),
        Value::Number(n) => match n.as_i64().map(|i| i.to_string()).or_else(|| n.as_u64().map(|u| u.to_string())) {
            Some(s) => s,
            None => crate::pyjson::float_repr(n.as_f64().unwrap_or(0.0)),
        },
        other => other.to_string(),
    }
}

/// Python's `int(v)`, None where it raises.
pub fn py_int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().replace('_', "").parse::<i64>().ok(),
        _ => None,
    }
}

pub fn truthy(v: &Value) -> bool {
    crate::queue::truthy(v)
}

fn chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A text field of a preset (`p["k"]`), "" when missing.
pub fn text<'a>(p: &'a Preset, k: &str) -> &'a str {
    p.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn int(p: &Preset, k: &str) -> i64 {
    p.get(k).and_then(py_int).unwrap_or(0)
}

pub fn flag(p: &Preset, k: &str) -> bool {
    p.get(k).is_some_and(truthy)
}

// ------------------------------------------------------------------ presets

fn new_id() -> String {
    let r = std::collections::hash_map::RandomState::new();
    use std::hash::{BuildHasher, Hasher};
    let mut h = r.build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())[..10].to_string()
}

/// `new_preset(name, **kw)`: every key in the engine's order, then `kw` over it.
pub fn new_preset(name: &str, kw: &[(&str, Value)]) -> Preset {
    let mut p: Preset = match json!({
        "id": new_id(), "name": name, "description": "",
        "folder": "Música",
        "mode": "audio",
        "audio_format": "mp3", "audio_quality": "0",
        "video_max_height": 0,
        "template": template("artist"),
        "embed_thumbnail": true, "embed_metadata": true,
        "sponsorblock": "",
        "sleep_min": 4, "sleep_max": 9, "playlist_delay": 20,
        "rate_limit": "", "playlist_items": "",
        "archive": true, "retries": 5,
        "cookies_mode": "off",
        "cookies_source": "browser",
        "cookies_browser": "brave", "cookies_profile": "", "cookies_file": "",
        "builtin": false,
        "subtitles": "",
        "section": "", "split_chapters": false,
    }) {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    for (k, v) in kw {
        p.insert(k.to_string(), v.clone());
    }
    p
}

lazy_re!(re_not_id, r"[^a-z0-9]");
lazy_re!(re_split, r"[\s,]+");
lazy_re!(re_sb_cat, r"^[a-z_]+$");
lazy_re!(re_rate, r"(?i)^\s*(\d+(\.\d+)?[KMG]?)?\s*$");
lazy_re!(re_items, r"^[\d:,\-\s]*$");
lazy_re!(re_sub, r"^(?:[A-Za-z]{2,3}(-[A-Za-z0-9]{2,4})?(\.\*)?|all)$");
lazy_re!(re_profile, r"[\r\n:]");
lazy_re!(re_tpl_parts, r"[\\/]+");
lazy_re!(re_tpl_abs, r"^([A-Za-z]:|[\\/])");
lazy_re!(re_tpl_field, r"%\(([^)]*)\)");
// a field: names (with `.`/`,` alternatives and `+-` offsets), then at most a `>` date format of
// `%x` codes and plain separators: no `&` replacement, `|` default, or dots after the `>`
lazy_re!(re_tpl_inner, r"^[A-Za-z0-9_.,+\-]+(>[%A-Za-z0-9 _\-]*)?$");

/// `clean_preset`: a preset from the page or a file, made safe (SEC §5, §12.5: a template never
/// climbs out of its folder nor names a drive).
pub fn clean_preset(p: &Preset) -> Preset {
    let name = p.get("name").filter(|v| truthy(v)).map(py_str).unwrap_or_else(|| "Preset".into());
    let base = new_preset(&chars(&name, 60), &[]);
    let mut out = base.clone();
    for k in base.keys() {
        if let Some(v) = p.get(k) {
            out.insert(k.clone(), v.clone());
        }
    }
    let s = |out: &Preset, k: &str| out.get(k).map(py_str).unwrap_or_default();
    let id = chars(&re_not_id().replace_all(&s(&out, "id").to_lowercase(), ""), 16);
    out.insert("id".into(), json!(if id.is_empty() { base["id"].as_str().unwrap().to_string() } else { id }));
    let pick = |v: String, ok: &[&str], d: &str| if ok.contains(&v.as_str()) { v } else { d.to_string() };
    let mode = pick(out.get("mode").and_then(Value::as_str).unwrap_or("").into(), &["audio", "video"], "audio");
    out.insert("mode".into(), json!(mode));
    let af = pick(out.get("audio_format").and_then(Value::as_str).unwrap_or("").into(), &AUDIO_FORMATS, "mp3");
    out.insert("audio_format".into(), json!(af));
    let aq = pick(s(&out, "audio_quality"), &AUDIO_QUALITIES, "0");
    out.insert("audio_quality".into(), json!(aq));
    let cm = pick(out.get("cookies_mode").and_then(Value::as_str).unwrap_or("").into(), &["off", "auto", "always"], "off");
    out.insert("cookies_mode".into(), json!(cm));
    let cs = pick(out.get("cookies_source").and_then(Value::as_str).unwrap_or("").into(), &["browser", "file", "vault"], "browser");
    out.insert("cookies_source".into(), json!(cs));
    let cb = pick(out.get("cookies_browser").and_then(Value::as_str).unwrap_or("").into(), &BROWSERS, "brave");
    out.insert("cookies_browser".into(), json!(cb));
    let prof = chars(&re_profile().replace_all(&s(&out, "cookies_profile"), ""), 80);
    out.insert("cookies_profile".into(), json!(prof));
    for (k, lo, hi) in [("sleep_min", 0, 600), ("sleep_max", 0, 600), ("playlist_delay", 0, 3600), ("retries", 1, 20), ("video_max_height", 0, 8640)] {
        let v = out.get(k).and_then(py_int).map(|v| v.clamp(lo, hi)).unwrap_or_else(|| base[k].as_i64().unwrap());
        out.insert(k.into(), json!(v));
    }
    let (smin, smax) = (int(&out, "sleep_min"), int(&out, "sleep_max"));
    out.insert("sleep_max".into(), json!(smax.max(smin)));
    let sb: Vec<String> = re_split().split(&s(&out, "sponsorblock").to_lowercase()).filter(|c| re_sb_cat().is_match(c)).map(str::to_string).collect();
    out.insert("sponsorblock".into(), json!(sb.join(",")));
    let rate = s(&out, "rate_limit");
    out.insert("rate_limit".into(), json!(if re_rate().is_match(&rate) { rate.trim().to_string() } else { String::new() }));
    let items = s(&out, "playlist_items");
    out.insert("playlist_items".into(), json!(if re_items().is_match(&items) { items.trim().to_string() } else { String::new() }));
    let subs: Vec<String> = re_split().split(&s(&out, "subtitles")).filter(|x| re_sub().is_match(x)).map(str::to_string).collect();
    out.insert("subtitles".into(), json!(subs.join(",")));
    out.insert("section".into(), json!(parse_section(&s(&out, "section"))));
    let split = flag(&out, "split_chapters");
    out.insert("split_chapters".into(), json!(split));
    let mut tpl = s(&out, "template").trim().to_string();
    if tpl.is_empty() {
        tpl = template("artist").into();
    }
    // subfolders are fine («%(uploader)s/%(title)s»); climbing out or a drive is not
    // nor through yt-dlp's own syntax: a replacement or default (`%(id&..|)s`, `%(x|..)s`) or a
    // date format that writes `..` (`%(upload_date>..)s`) is literal text yt-dlp doesn't clean,
    // and the extension comes last (never `a.%(ext)s.bat`): B5, QA C588
    let fields_ok = re_tpl_field().captures_iter(&tpl).all(|c| re_tpl_inner().is_match(&c[1]));
    if re_tpl_parts().split(&tpl).any(|p| p == "..") || re_tpl_abs().is_match(&tpl) || !fields_ok || (tpl.contains("%(ext)s") && !tpl.ends_with(".%(ext)s")) {
        tpl = template("artist").into();
    }
    if !tpl.contains("%(ext)s") {
        tpl.push_str(".%(ext)s");
    }
    out.insert("template".into(), json!(tpl));
    let folder = s(&out, "folder").trim().to_string();
    // relative to the download folder, never above it (`..\..\AppData\…\Startup`); an absolute
    // folder the user picked stays (B5, QA C588)
    let climbs = re_tpl_parts().split(&folder).any(|p| p.trim() == "..");
    out.insert("folder".into(), json!(if folder.is_empty() || climbs { "Música".to_string() } else { folder }));
    for k in ["embed_thumbnail", "embed_metadata", "archive", "builtin"] {
        let b = flag(&out, k);
        out.insert(k.into(), json!(b));
    }
    out
}

/// The presets Bakin ships with. Stable ids: added once per install, edits kept, a deleted one not
/// brought back automatically.
pub fn builtin_presets(music_folder: &str) -> Vec<Preset> {
    let music = |extra: &[(&'static str, Value)]| -> Vec<(&'static str, Value)> {
        let mut kw: Vec<(&'static str, Value)> =
            vec![("folder", json!(music_folder)), ("mode", json!("audio")), ("audio_format", json!("opus")), ("audio_quality", json!("0")), ("cookies_mode", json!("auto")), ("builtin", json!(true))];
        for (k, v) in extra {
            if let Some(slot) = kw.iter_mut().find(|x| x.0 == *k) {
                slot.1 = v.clone();
            } else {
                kw.push((k, v.clone()));
            }
        }
        kw
    };
    let with = |name: &str, id: &str, kw: Vec<(&'static str, Value)>| {
        let mut all = vec![("id", json!(id))];
        all.extend(kw);
        new_preset(name, &all)
    };
    vec![
        with("Música", "bimusic", music(&[("description", json!("El audio original de YouTube en OPUS, sin recodificar. Cookies solo si el sitio las pide."))])),
        with(
            "Me gusta de YouTube Music",
            "biliked",
            music(&[
                ("cookies_mode", json!("always")),
                ("description", json!("Tu lista «Me gusta» (privada): usa cookies siempre. Misma carpeta y registro que «Música», así nada se baja dos veces. Cierra Brave antes de empezar.")),
            ]),
        ),
        with(
            "Playlist o álbum en orden",
            "biplaylist",
            music(&[
                ("template", json!("%(playlist_title)s\\%(playlist_index)03d - %(title)s [%(id)s].%(ext)s")),
                ("description", json!("Una subcarpeta por playlist, con los temas numerados en su orden.")),
            ]),
        ),
        with(
            "MP3 compatible",
            "bimp3",
            vec![
                ("folder", json!(music_folder)),
                ("mode", json!("audio")),
                ("audio_format", json!("mp3")),
                ("audio_quality", json!("0")),
                ("cookies_mode", json!("auto")),
                ("builtin", json!(true)),
                ("description", json!("MP3 a la máxima calidad variable, para el auto o equipos viejos.")),
            ],
        ),
        with(
            "Video",
            "bivideo",
            vec![
                ("folder", json!("Videos")),
                ("mode", json!("video")),
                ("template", json!(template("date"))),
                ("cookies_mode", json!("auto")),
                ("builtin", json!(true)),
                ("description", json!("MP4 en la máxima resolución disponible.")),
            ],
        ),
        with(
            "Video para compartir",
            "bishare",
            vec![
                ("folder", json!("Videos")),
                ("mode", json!("video")),
                ("video_max_height", json!(1080)),
                ("template", json!(template("date"))),
                ("cookies_mode", json!("auto")),
                ("builtin", json!(true)),
                ("description", json!("MP4 hasta 1080p: más liviano, para mandar o ver en el celular.")),
            ],
        ),
    ]
}

// ------------------------------------------------------------------ media.json

pub fn settings_path(app_dir: &Path) -> PathBuf {
    app_dir.join("media.json")
}

/// Where this user keeps music: the folder of their default (or first) audio preset.
fn music_folder(presets: &[Preset], default_id: Option<&str>) -> String {
    let audio: Vec<&Preset> = presets.iter().filter(|p| text(p, "mode") == "audio").collect();
    let pick = audio.iter().find(|p| Some(text(p, "id")) == default_id).or(audio.first());
    pick.map(|p| text(p, "folder").to_string()).unwrap_or_else(|| "Música".into())
}

lazy_re!(re_site, r"^[a-z0-9.-]{1,100}$");

fn clean_site_prefs(raw: Option<&Value>, ids: &[String]) -> Map<String, Value> {
    let Some(Value::Object(m)) = raw else { return Map::new() };
    m.iter()
        .take(500)
        .filter(|(k, v)| re_site().is_match(k) && ids.contains(&py_str(v)))
        .map(|(k, v)| (chars(k, 100), json!(py_str(v))))
        .collect()
}

/// `load_settings()`: `media.json` with its presets cleaned, the built-ins added once, the limits;
/// saved when that changed something (ids stay stable from then on).
pub fn load_settings(app_dir: &Path) -> Map<String, Value> {
    let data: Map<String, Value> = std::fs::read_to_string(settings_path(app_dir))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut presets: Vec<Preset> = data.get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).map(clean_preset).collect();
    let first_run = presets.is_empty();
    let mut seen: Vec<String> = data.get("builtins_seen").and_then(Value::as_array).into_iter().flatten().map(py_str).collect();
    let mut changed = false;
    if first_run {
        presets = builtin_presets("Música");
        seen = presets.iter().map(|p| text(p, "id").to_string()).collect();
        changed = true;
    } else {
        let have: Vec<String> = presets.iter().map(|p| text(p, "id").to_string()).collect();
        let folder = music_folder(&presets, data.get("default_preset").and_then(Value::as_str));
        for b in builtin_presets(&folder) {
            let id = text(&b, "id").to_string();
            if !seen.contains(&id) {
                seen.push(id.clone());
                changed = true;
                if !have.contains(&id) {
                    presets.push(b);
                }
            }
        }
    }
    let ids: Vec<String> = presets.iter().map(|p| text(p, "id").to_string()).collect();
    let default = data.get("default_preset").and_then(Value::as_str).filter(|d| ids.iter().any(|i| i == d)).map(str::to_string).unwrap_or_else(|| ids[0].clone());
    let hours = data.get("hours").and_then(Value::as_object).cloned().unwrap_or_default();
    let hour = |k: &str, d: i64| {
        let v = hours.get(k);
        let n = match v {
            None => d,
            Some(v) if !truthy(v) => 0,
            Some(v) => py_int(v).unwrap_or(0),
        };
        n.clamp(0, 23)
    };
    let today = match data.get("downloads_today") {
        Some(v) if truthy(v) => v.clone(),
        _ => json!({}),
    };
    let limit = match data.get("daily_limit") {
        Some(v) if truthy(v) => py_int(v).unwrap_or(0).max(0),
        _ => 0,
    };
    let out = match json!({
        "presets": presets.into_iter().map(Value::Object).collect::<Vec<_>>(),
        "default_preset": default,
        "builtins_seen": seen,
        "daily_limit": limit,
        "hours": {"enabled": hours.get("enabled").is_some_and(truthy), "from": hour("from", 1), "to": hour("to", 8)},
        "downloads_today": today,
        "site_prefs": clean_site_prefs(data.get("site_prefs"), &ids),
        "verbose": data.get("verbose").is_some_and(truthy),
        "auto_update": data.get("auto_update").is_none_or(truthy),
        "cookies_imported_from": data.get("cookies_imported_from").filter(|v| truthy(v)).map(py_str).unwrap_or_default(),
    }) {
        Value::Object(m) => m,
        _ => unreachable!(),
    };
    if changed {
        let _ = save_settings(app_dir, &out);
    }
    out
}

/// `save_settings`: stamped with its version, like the engine writes it (indent 1, CRLF).
pub fn save_settings(app_dir: &Path, s: &Map<String, Value>) -> std::io::Result<()> {
    let stamped = crate::migrate::stamp("media.json", s.clone());
    crate::write_json_atomic(&settings_path(app_dir), &Value::Object(stamped), Some(1))
}

/// The presets of a settings map.
pub fn presets(s: &Map<String, Value>) -> Vec<Preset> {
    s.get("presets").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).cloned().collect()
}

pub fn preset_by_id(s: &Map<String, Value>, id: &str) -> Option<Preset> {
    presets(s).into_iter().find(|p| text(p, "id") == id)
}

/// Put back the shipped presets the user deleted (edited ones are kept).
pub fn restore_builtins(app_dir: &Path) -> usize {
    let mut s = load_settings(app_dir);
    let ps = presets(&s);
    let have: Vec<&str> = ps.iter().map(|p| text(p, "id")).collect();
    let folder = music_folder(&ps, s.get("default_preset").and_then(Value::as_str));
    let missing: Vec<Preset> = builtin_presets(&folder).into_iter().filter(|b| !have.contains(&text(b, "id"))).collect();
    let n = missing.len();
    if n > 0 {
        let mut all: Vec<Value> = ps.into_iter().map(Value::Object).collect();
        all.extend(missing.into_iter().map(Value::Object));
        s.insert("presets".into(), Value::Array(all));
        let _ = save_settings(app_dir, &s);
    }
    n
}

/// Presets from YT-Download.ps1 (`yt-dlp-presets.json`) or its last config (`yt-dlp-config.json`).
pub fn import_script_presets(path: &Path) -> Result<Vec<Preset>, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let obj = data.as_object().ok_or("no es un objeto")?;
    let entries: Vec<(String, Value)> = if obj.contains_key("Format") {
        vec![("Configuración del script".into(), json!({ "Config": data }))]
    } else {
        obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    };
    let mut out = Vec::new();
    for (name, entry) in entries {
        let c = entry.get("Config").filter(|v| truthy(v)).cloned().unwrap_or(json!({}));
        let extra = c.get("ExtraOpts").filter(|v| truthy(v)).cloned().unwrap_or(json!({}));
        let delays = c.get("Delays").filter(|v| truthy(v)).cloned().unwrap_or(json!({}));
        let get = |v: &Value, k: &str, d: &str| v.get(k).filter(|x| truthy(x)).map(py_str).unwrap_or_else(|| d.to_string());
        let cookies = get(&c, "Cookies", "none");
        let sb = match c.get("SponsorBlock") {
            Some(Value::Bool(true)) => json!(SPONSORBLOCK[3].1),
            Some(Value::Bool(false)) | None | Some(Value::Null) => json!(""),
            Some(v) if !truthy(v) => json!(""),
            Some(v) => v.clone(),
        };
        let delay = |k: &str, d: i64| delays.get(k).cloned().unwrap_or(json!(d));
        let mut p = new_preset(
            &chars(&name, 60),
            &[
                ("description", json!(get(&entry, "Description", ""))),
                ("folder", json!(get(&c, "OutputDir", "Música"))),
                ("mode", json!(if extra.get("DownloadVideo").is_some_and(truthy) { "video" } else { "audio" })),
                ("audio_format", json!(get(&c, "Format", "mp3").to_lowercase())),
                ("audio_quality", json!(get(&c, "Quality", "0"))),
                ("template", json!(get(&c, "OutputTemplate", template("artist")))),
                ("sponsorblock", sb),
                ("sleep_min", delay("Min", 4)),
                ("sleep_max", delay("Max", 9)),
                ("playlist_delay", delay("Playlist", 20)),
                ("rate_limit", json!(get(&extra, "RateLimit", ""))),
                ("playlist_items", json!(get(&extra, "PlaylistItems", ""))),
            ],
        );
        if let Some(file) = cookies.strip_prefix("file:") {
            p.insert("cookies_mode".into(), json!("always"));
            p.insert("cookies_source".into(), json!("file"));
            p.insert("cookies_file".into(), json!(file));
        } else if BROWSERS.contains(&cookies.as_str()) {
            p.insert("cookies_mode".into(), json!("always"));
            p.insert("cookies_source".into(), json!("browser"));
            p.insert("cookies_browser".into(), json!(cookies));
        }
        out.push(clean_preset(&p));
    }
    Ok(out)
}

// ------------------------------------------------------------------ sites, audio or video

/// The site a link is from, as preferences are kept: «youtube.com», «music.youtube.com»,
/// «soundcloud.com» (www. and m. dropped).
pub fn site_of(url: &str) -> String {
    let u = url.trim();
    let Some(i) = u.find("://") else { return String::new() };
    let rest = &u[i + 3..];
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let auth = auth.rsplit('@').next().unwrap_or("");
    let host = if let Some(h) = auth.strip_prefix('[') { h.split(']').next().unwrap_or("") } else { auth.split(':').next().unwrap_or("") };
    let mut host = host.to_lowercase();
    for prefix in ["www.", "m."] {
        if let Some(h) = host.strip_prefix(prefix) {
            host = h.to_string();
        }
    }
    host
}

pub const AUDIO_EXTRACTORS: [&str; 13] = [
    "Soundcloud", "SoundcloudSet", "SoundcloudPlaylist", "SoundcloudUser", "Bandcamp", "BandcampAlbum", "BandcampWeekly", "Audiomack", "AudiomackAlbum",
    "Mixcloud", "MixcloudPlaylist", "MixcloudUser", "YoutubeMusicSearchURL",
];
pub const AUDIO_SITES: [&str; 5] = ["soundcloud.com", "bandcamp.com", "audiomack.com", "mixcloud.com", "music.youtube.com"];

fn audio_site(site: &str) -> bool {
    AUDIO_SITES.iter().any(|s| site == *s || site.ends_with(&format!(".{s}")))
}

fn vtext(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(x) if truthy(x) => py_str(x),
        _ => String::new(),
    }
}

/// `{"kind": "audio" | "video" | "unknown", "why"}` for what `yt-dlp -J --flat-playlist` said.
pub fn classify_media(info: &Value, url: &str) -> Value {
    let sites: Vec<String> = [site_of(url), site_of(&vtext(info, "webpage_url"))].into_iter().filter(|s| !s.is_empty()).collect();
    let key = {
        let k = vtext(info, "extractor_key");
        if k.is_empty() {
            vtext(info, "ie_key")
        } else {
            k
        }
    };
    let found = sites.iter().find(|s| audio_site(s));
    if AUDIO_EXTRACTORS.contains(&key.as_str()) || found.is_some() {
        let who = found.cloned().or_else(|| sites.first().cloned()).unwrap_or_else(|| "el sitio".into());
        return json!({"kind": "audio", "why": format!("{who} es de música")});
    }
    if let Some(entries) = info.get("entries").filter(|e| !e.is_null()) {
        let keys: Vec<String> = entries.as_array().into_iter().flatten().filter(|e| e.is_object()).map(|e| vtext(e, "ie_key")).collect();
        if !keys.is_empty() && keys.iter().all(|k| AUDIO_EXTRACTORS.contains(&k.as_str())) {
            return json!({"kind": "audio", "why": "la lista es de un sitio de música"});
        }
        return json!({"kind": "unknown", "why": "una lista puede tener música o videos"});
    }
    let formats: Vec<&Value> = info.get("formats").and_then(Value::as_array).into_iter().flatten().filter(|f| f.is_object()).collect();
    let codec = |f: &Value, k: &str| {
        let c = vtext(f, k);
        if c.is_empty() {
            "none".to_string()
        } else {
            c
        }
    };
    if !formats.is_empty() && formats.iter().all(|f| codec(f, "vcodec") == "none") {
        return json!({"kind": "audio", "why": "solo tiene audio"});
    }
    if info.get("track").is_some_and(truthy) && (info.get("artist").is_some_and(truthy) || info.get("artists").is_some_and(truthy)) {
        return json!({"kind": "audio", "why": "está marcado como canción"});
    }
    if info.get("categories").and_then(Value::as_array).is_some_and(|c| c.iter().any(|x| x == "Music")) {
        return json!({"kind": "audio", "why": "está en la categoría Música"});
    }
    if !formats.is_empty() {
        return json!({"kind": "video", "why": "tiene video"});
    }
    json!({"kind": "unknown", "why": "no se pudo saber"})
}

/// The preset a link starts with: the one the user chose for its site, else the default music or
/// video preset for what was detected.
pub fn suggest_preset(settings: &Map<String, Value>, url: &str, detected: &Value) -> Value {
    let ps = presets(settings);
    let site = site_of(url);
    if let Some(chosen) = settings.get("site_prefs").and_then(|s| s.get(&site)).and_then(Value::as_str) {
        if ps.iter().any(|p| text(p, "id") == chosen) {
            return json!({"preset": chosen, "why": format!("lo elegiste para {site}"), "site": site});
        }
    }
    let mode = match detected.get("kind").and_then(Value::as_str) {
        Some("audio") => "audio",
        Some("video") => "video",
        _ => return json!({"preset": null, "why": "", "site": site}),
    };
    let default = settings.get("default_preset").and_then(Value::as_str).unwrap_or("");
    let pick = ps
        .iter()
        .find(|p| text(p, "id") == default && text(p, "mode") == mode)
        .or_else(|| ps.iter().find(|p| text(p, "mode") == mode && ["bimusic", "bivideo"].contains(&text(p, "id"))))
        .or_else(|| ps.iter().find(|p| text(p, "mode") == mode));
    json!({"preset": pick.map(|p| text(p, "id")), "why": detected.get("why").and_then(Value::as_str).unwrap_or(""), "site": site})
}

/// A Spotify link: yt-dlp can't download it (DRM); its songs are found on YouTube Music instead.
pub fn is_spotify(url: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"(?i)^(spotify:|https?://([a-z]+\.)?spotify\.com/)")).is_match(url.trim())
}

/// YouTube's private auto-playlists: Liked Music (LM) and Liked videos (LL).
pub fn is_private_list(url: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"[?&]list=(LM|LL)(&|$)")).is_match(url)
}

/// Most items one link brings without asking (QA C952): a bigger playlist downloads its first
/// ones unless the user chose «all» (`_all_items`); an endless mix can never run unbounded.
pub const PLAYLIST_CAP: usize = 500;

/// The query parameters of a link, in order (`key`, `value`), and where the query starts/ends.
fn query_of(url: &str) -> Option<(usize, usize, Vec<(&str, &str)>)> {
    let q = url.find('?')? + 1;
    let end = url[q..].find('#').map(|i| q + i).unwrap_or(url.len());
    let pairs = url[q..end].split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').unwrap_or((p, ""))).collect();
    Some((q, end, pairs))
}

/// A YouTube (or YouTube Music) link to one video that may carry a list: `…/watch?v=ID…`,
/// `youtu.be/ID?…`, `…/shorts/ID?…`.
pub fn is_youtube_video(url: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"(?i)^(https?://)?((www|m|music)\.)?(youtube\.com/(watch\?(.*&)?v=[\w-]{6,}|shorts/[\w-]{6,})|youtu\.be/[\w-]{6,})"))
        .is_match(url.trim())
}

/// What a link's `list` is (QA C950, C951): `"radio"` for a video with YouTube's auto-generated
/// mix or radio (a list id starting with RD: RDMM, RDAMVM, RDCLAK, RDEM, RDQM…, or
/// `start_radio=1`), endless; `"mixed"` for a video inside a real playlist (PL…, OLAK5uy_…);
/// `""` for anything else (a video alone, a playlist page, another site).
pub fn link_kind(url: &str) -> &'static str {
    let url = url.trim();
    if !is_youtube_video(url) {
        return "";
    }
    let Some((_, _, q)) = query_of(url) else { return "" };
    let list = q.iter().find(|(k, _)| *k == "list").map(|(_, v)| *v).unwrap_or("");
    if list.starts_with("RD") || q.iter().any(|(k, v)| *k == "start_radio" && *v == "1") {
        "radio"
    } else if !list.is_empty() {
        "mixed"
    } else {
        ""
    }
}

/// The link without its list (`list`, `start_radio`, `index`, `pp`): only that video.
pub fn without_list(url: &str) -> String {
    let url = url.trim();
    let Some((q, end, pairs)) = query_of(url) else { return url.to_string() };
    let kept: Vec<String> = pairs
        .iter()
        .filter(|(k, _)| !matches!(*k, "list" | "start_radio" | "index" | "pp"))
        .map(|(k, v)| if v.is_empty() { k.to_string() } else { format!("{k}={v}") })
        .collect();
    let head = &url[..q - 1];
    let tail = &url[end..];
    if kept.is_empty() { format!("{head}{tail}") } else { format!("{head}?{}{tail}", kept.join("&")) }
}

/// The link a download takes (QA C950, C951): a radio or mix is only its song, always; a video
/// inside a real playlist is the song unless the whole list was chosen («Elegir formato y
/// preset…»: «¿Solo este tema o toda la playlist?»). Links from the clipboard, the extension, the
/// phone and follows go through here too (`downloads::media_item`).
pub fn link_for(url: &str, whole_list: bool) -> String {
    match link_kind(url) {
        "radio" => without_list(url),
        "mixed" if !whole_list => without_list(url),
        _ => url.trim().to_string(),
    }
}

/// `_is_web_url`.
pub fn is_web_url(url: &str) -> bool {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| re(r"(?i)^https?://[^\s/$.?#].[^\s]*$")).is_match(url.trim())
}

/// Where a preset's files go: its folder, relative to the download folder, or absolute.
pub fn destination(preset: &Preset, root: &Path) -> PathBuf {
    let folder = PathBuf::from(text(preset, "folder"));
    if folder.is_absolute() {
        folder
    } else {
        root.join(folder)
    }
}

/// Why a preset's folder isn't allowed (inside Bakin's private data), or None.
pub fn check_folder(preset: &Preset, root: &Path, app_dir: &Path) -> Option<String> {
    let d = destination(preset, root);
    crate::paths::is_private(&d, app_dir).then(|| "La carpeta del preset no puede estar dentro de los datos privados de Bakin.".into())
}

/// Marks a folder as Bakin's media folder (a library collection).
pub fn mark_folder(out_dir: &Path, preset: &Preset) -> std::io::Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let marker = out_dir.join(MARKER);
    if !marker.exists() {
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let v = json!({"preset": text(preset, "name"), "created": now});
        std::fs::write(marker, crate::pyjson::to_string(&v, None))?;
    }
    Ok(())
}

pub fn is_media_folder(d: &Path) -> bool {
    d.join(MARKER).is_file()
}

/// The stats of a download (`MediaStats`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaStats {
    pub urls: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub bytes: u64,
    pub files: Vec<String>,
    pub blocked: bool,
    pub limit_reached: bool,
    /// The preset's cookies no longer log in.
    pub cookies_bad: bool,
    /// Why songs failed, readable (the first few).
    pub errors: Vec<String>,
}

impl MediaStats {
    pub fn as_value(&self) -> Value {
        json!({"urls": self.urls, "done": self.done, "skipped": self.skipped, "failed": self.failed, "bytes": self.bytes})
    }
}
