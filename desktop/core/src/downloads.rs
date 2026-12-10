//! What the engine's service did around a download or a conversion (`service._start_media`,
//! `_media_job`, `_expand_job`, `convert_start`, `_convert_job`, `media_*`), so a binary with its
//! own queue (the native `bakin`, PLAN-1.0 α6) runs jobs with no Python at all: it builds the item
//! `queue.json` keeps, runs it here, and gets back what `run_media` / `run_expand` / `run_convert`
//! answered (`outcome`, `blocked`, `history`, `dir`, `outputs`…), with the same events on the way.
//!
//! The library's side of a job (a better copy replacing the old file, a preset's folder joining
//! the library, the index read again) goes through [`Hooks`]: the caller owns the library.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::convert;
use crate::job::Cancel;
use crate::mediadl::run::{download, Opts, Runner};
use crate::mediadl::{self as m, archive, cookies, MediaError, MediaStats};
use crate::redact::redact;
use crate::tools::{self, Tools};

/// The library's part of a job (the caller's: it owns the index, meta and plays).
pub trait Hooks {
    /// Something landed or changed: the library is read again.
    fn invalidate(&self) {}
    /// A preset's folder outside the download folder joins the library as a folder of its own.
    fn join_folder(&self, _out_dir: &Path, _root: &Path) {}
    /// «Mejorar calidad»: the new file replaces the old one (favourites, tags, plays follow; the
    /// old one to the Recycle Bin). `files` are what was downloaded.
    fn finish_upgrade(&self, _replaces: &Value, _files: &[String], _emit: &dyn Fn(Value)) {}
}

/// No library (tests).
pub struct NoHooks;
impl Hooks for NoHooks {}

/// Where a job runs.
pub struct Ctx<'a> {
    pub app_dir: &'a Path,
    pub tools: Tools,
    pub emit: &'a dyn Fn(Value),
    pub cancel: Cancel,
    pub hooks: &'a dyn Hooks,
}

/// `_library_root(None)`: the download folder.
pub fn library_root(app_dir: &Path) -> PathBuf {
    crate::index::library_root(app_dir)
}

/// The smoke's fake (BAKIN_FAKE_ENGINE=1), never outside a test copy (BAKIN_HOME).
pub fn fake_engine() -> bool {
    std::env::var("BAKIN_FAKE_ENGINE").as_deref() == Ok("1") && std::env::var_os("BAKIN_HOME").is_some()
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn err(e: &str) -> Value {
    json!({"ok": false, "error": e})
}

/// What a link becomes.
pub enum Start {
    /// Jobs for the queue (its rules decide: duplicates, limits).
    Queue(Vec<Map<String, Value>>),
    /// An answer as it is (an error, Spotify).
    Answer(Value),
    /// A Wallhaven link: `wallhaven::parse_url` makes its job.
    Wallhaven,
}

/// A Wallhaven link (`wallhaven.parse_url`'s side: the site, any page of it).
pub fn is_wallhaven(url: &str) -> bool {
    let s = m::site_of(url);
    s == "wallhaven.cc" || s.ends_with(".wallhaven.cc") || s == "whvn.cc"
}

/// `start("download", url, options)`.
pub fn start(app_dir: &Path, url: &str, options: &Value) -> Start {
    let url = url.trim();
    if is_wallhaven(url) {
        return Start::Wallhaven;
    }
    if m::is_spotify(url) {
        // never to yt-dlp (DRM): the window opens the Spotify importer instead
        return Start::Answer(json!({"ok": false, "field": "url", "spotify": true, "error":
            "Spotify no se baja directo (DRM): Bakin busca esos temas en YouTube Music. Pega el enlace en «Descargar» y elige «Buscar estos temas en YouTube Music»."}));
    }
    if !m::is_web_url(url) {
        return Start::Answer(json!({"ok": false, "field": "url", "error": "Eso no es un enlace válido. Pega un enlace http(s): Wallhaven, YouTube, SoundCloud…"}));
    }
    match media_item(app_dir, url, options, None, None, false, None) {
        Ok(item) => Start::Queue(vec![item]),
        Err(v) => Start::Answer(v),
    }
}

/// The tools a download needs that aren't anywhere (none with the smoke's fake).
pub fn missing_tools(app_dir: &Path) -> Vec<String> {
    // the smoke's fakes (a test copy only) need nothing else
    if fake_engine() || tools::fake("yt-dlp").is_some() {
        return vec![];
    }
    tools::missing(app_dir, &["yt-dlp", "ffmpeg", "deno"])
}

/// `_start_media`: the queue item for a link (or the «Me gusta» list read once).
pub fn media_item(app_dir: &Path, url: &str, options: &Value, preset_obj: Option<m::Preset>, title: Option<String>, retry_on_partial: bool, replaces: Option<Value>) -> Result<Map<String, Value>, Value> {
    let missing = missing_tools(app_dir);
    if !missing.is_empty() {
        return Err(json!({"ok": false, "field": "tools", "missing": missing,
            "error": format!("Para música y video Bakin necesita {}. Instálalas desde «Herramientas».", missing.join(", "))}));
    }
    let ms = m::load_settings(app_dir);
    let pid = options
        .get("preset")
        .filter(|v| crate::queue::truthy(v))
        .map(m::py_str)
        .or_else(|| ms.get("site_prefs").and_then(|s| s.get(m::site_of(url))).and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| ms["default_preset"].as_str().unwrap_or("").to_string());
    let from_obj = preset_obj.is_some();
    let mut preset = match preset_obj.or_else(|| m::preset_by_id(&ms, &pid)) {
        Some(p) => p,
        None => return Err(err("Ese preset ya no existe.")),
    };
    // one-off choices made in the download dialog, without changing the saved preset
    if let Some(o) = options.get("override").and_then(Value::as_object) {
        let keys = ["mode", "audio_format", "audio_quality", "video_max_height", "playlist_items", "section", "split_chapters", "subtitles"];
        let picked: Vec<(&String, &Value)> = o.iter().filter(|(k, _)| keys.contains(&k.as_str())).collect();
        if !picked.is_empty() {
            for (k, v) in picked {
                preset.insert(k.clone(), v.clone());
            }
            preset = m::clean_preset(&preset);
        }
    }
    // a radio or mix is only its song; a video inside a real playlist too, unless the whole list
    // was chosen (C950, C951); a list bigger than the cap only when asked for all (C952)
    let flag_on = |k: &str| options.get(k).is_some_and(crate::queue::truthy);
    let url = &m::link_for(url, flag_on("whole_list"));
    if flag_on("all_items") {
        preset.insert("_all_items".into(), json!(true));
    }
    let root = library_root(app_dir);
    if let Some(why) = m::check_folder(&preset, &root, app_dir) {
        return Err(err(&why));
    }
    let root_s = json!(root.display().to_string());
    if m::is_private_list(url) && !from_obj {
        let child = if m::preset_by_id(&ms, "bimusic").is_some() { "bimusic".to_string() } else { m::text(&preset, "id").to_string() };
        return Ok(json!({"kind": "expand", "title": "Me gusta de YouTube Music", "mode": "download", "url": url,
            "list_preset": m::text(&preset, "id"), "child_preset": child, "root": root_s}).as_object().cloned().unwrap());
    }
    let short: String = {
        let s = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).unwrap_or(url);
        let s = s.strip_prefix("www.").unwrap_or(s);
        s.chars().take(60).collect()
    };
    let what = if m::text(&preset, "mode") == "audio" { m::text(&preset, "audio_format").to_uppercase() } else { "Video".into() };
    let title = title.unwrap_or_else(|| format!("{short} · {} ({what})", m::text(&preset, "name")));
    Ok(json!({"kind": "media", "title": title, "mode": "download", "url": url, "preset": Value::Object(preset), "root": root_s,
        "retry_on_partial": retry_on_partial, "replaces": replaces.unwrap_or(Value::Null), "counts": true})
    .as_object()
    .cloned()
    .unwrap())
}

/// `_count_downloads`: today's count in `media.json`.
pub fn count_downloads(app_dir: &Path, n: usize) {
    if n == 0 {
        return;
    }
    let mut ms = m::load_settings(app_dir);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let used = ms.get("downloads_today").cloned().unwrap_or(json!({}));
    let before = if used.get("date").and_then(Value::as_str) == Some(today.as_str()) { used.get("count").and_then(Value::as_u64).unwrap_or(0) } else { 0 };
    ms.insert("downloads_today".into(), json!({"date": today, "count": before + n as u64}));
    let _ = m::save_settings(app_dir, &ms);
}

/// (limit, downloads today).
pub fn budget(app_dir: &Path) -> (u64, u64) {
    let ms = m::load_settings(app_dir);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let used = ms.get("downloads_today").cloned().unwrap_or(json!({}));
    let n = if used.get("date").and_then(Value::as_str) == Some(today.as_str()) { used.get("count").and_then(Value::as_u64).unwrap_or(0) } else { 0 };
    (ms.get("daily_limit").and_then(Value::as_u64).unwrap_or(0), n)
}

/// yt-dlp's stand-in for the smoke (C12): two seconds of progress, then a short silent WAV in the
/// preset's folder, with the events a real song sends. No network, no tools.
pub fn fake_download(urls: &[String], preset: &m::Preset, root: &Path, emit: &dyn Fn(Value), cancel: &Cancel) -> MediaStats {
    let out = m::destination(preset, root);
    let _ = m::mark_folder(&out, preset);
    let mut stats = MediaStats { urls: urls.len(), ..MediaStats::default() };
    for (i, url) in urls.iter().enumerate() {
        let last = url.rsplit('=').next().unwrap_or("").rsplit('/').next().unwrap_or("");
        let vid: String = last.chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-').take(20).collect();
        let vid = if vid.is_empty() { format!("tema{i}") } else { vid };
        let title = format!("Tema de prueba {vid}");
        emit(json!({"kind": "media_url", "url": url, "index": i + 1, "count": urls.len()}));
        emit(json!({"kind": "media_item", "id": vid, "title": title, "uploader": "Bakin (prueba)", "duration": 1, "playlist_index": null,
            "n_entries": null, "playlist_title": null, "extractor_key": "Generic"}));
        let total = 16044u64;
        for step in 1..=8u64 {
            if cancel.wait(std::time::Duration::from_millis(250)) {
                return stats;
            }
            emit(json!({"kind": "media_progress", "status": "downloading", "downloaded": total * step / 8, "total": total, "speed": 32000.0, "eta": (8 - step) / 4}));
        }
        let path = out.join(format!("{title}.wav"));
        let _ = std::fs::write(&path, silent_wav(8000, 8000));
        emit(json!({"kind": "media_progress", "status": "finished", "downloaded": total, "total": total, "speed": null, "eta": 0}));
        emit(json!({"kind": "media_file", "id": vid, "title": title, "path": path.display().to_string()}));
        stats.done += 1;
        stats.files.push(path.display().to_string());
    }
    stats
}

/// A mono 16-bit WAV of silence.
pub fn silent_wav(rate: u32, frames: u32) -> Vec<u8> {
    let data = frames * 2;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    v.resize(44 + data as usize, 0);
    v
}

fn s(item: &Map<String, Value>, k: &str) -> String {
    item.get(k).map(m::py_str).unwrap_or_default()
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `run_media`: one music/video job, its events, the daily count, better copies, cookies that
/// stopped working; what it means for the queue goes back (`outcome`, `blocked`, `history`…).
pub fn media_job(ctx: &Ctx, item: &Map<String, Value>) -> Value {
    let emit = ctx.emit;
    let preset = item.get("preset").and_then(Value::as_object).cloned().unwrap_or_default();
    let url = s(item, "url");
    let root = PathBuf::from(s(item, "root"));
    let replaces = item.get("replaces").filter(|r| crate::queue::truthy(r)).cloned();
    emit(json!({"kind": "start", "mode": "media", "target_kind": "media", "title": item.get("title").cloned().unwrap_or(json!("")),
        "url": url, "preset_id": m::text(&preset, "id"), "message": format!("Descargando {url} con «{}»", m::text(&preset, "name"))}));
    let ms = m::load_settings(ctx.app_dir);
    let out_dir = m::destination(&preset, &root);
    let (mut outcome, mut message): (String, String);
    let (mut stats, mut blocked) = (None::<MediaStats>, false);
    let (limit, used) = budget(ctx.app_dir);
    let counts = item.get("counts").is_none_or(crate::queue::truthy);
    let max_downloads = (limit > 0 && counts).then(|| limit.saturating_sub(used).max(1));
    let joined = std::cell::Cell::new(false);
    let ev = |e: Value| {
        // each song as it lands: the library reads it at once
        if e.get("kind").and_then(Value::as_str) == Some("media_file") {
            if !joined.get() && replaces.is_none() {
                joined.set(true);
                ctx.hooks.join_folder(&out_dir, &root);
            }
            ctx.hooks.invalidate();
        }
        emit(e);
    };
    let urls = vec![url.clone()];
    let result: Result<MediaStats, MediaError> = if fake_engine() {
        Ok(fake_download(&urls, &preset, &root, &ev, &ctx.cancel))
    } else {
        let mut runner = Runner::new(&ev, ctx.cancel.clone(), ms.get("verbose").is_some_and(crate::queue::truthy), ctx.tools.ytdlp.clone());
        let o = Opts { verbose: false, retry_on_partial: item.get("retry_on_partial").is_some_and(crate::queue::truthy), mark: replaces.is_none(), max_downloads };
        download(&urls, &preset, &root, ctx.app_dir, &ctx.tools, &ev, &ctx.cancel, &mut runner, o)
    };
    match result {
        Err(e) => {
            outcome = "error".into();
            message = e.0;
        }
        Ok(st) => {
            count_downloads(ctx.app_dir, st.done);
            if let Some(r) = &replaces {
                ctx.hooks.finish_upgrade(r, &st.files, emit);
            } else {
                ctx.hooks.join_folder(&out_dir, &root);
            }
            if ctx.cancel.is_set() {
                outcome = "cancelled".into();
                message = "Cancelado. Lo terminado se conserva; los archivos a medias se retoman la próxima vez.".into();
            } else {
                let mut parts = vec![plural(st.done, "descargado", "descargados")];
                if st.skipped > 0 {
                    parts.push(format!("{} ya estaba{} (archive)", st.skipped, if st.skipped != 1 { "n" } else { "" }));
                }
                if st.failed > 0 {
                    parts.push(format!("{} con error", st.failed));
                }
                outcome = if st.failed > 0 && st.done == 0 && st.skipped == 0 { "error".into() } else { "ok".into() };
                message = format!("Listo: {}.", parts.join(", "));
                if let Some(first) = st.errors.first() {
                    let who = item.get("title").filter(|t| crate::queue::truthy(t)).map(|t| format!("«{}»", m::py_str(t))).unwrap_or_else(|| "Un tema".into());
                    message.push_str(&format!(" {who} no se pudo bajar: {first}"));
                }
                if st.blocked {
                    blocked = true;
                    outcome = "paused".into();
                    message = "YouTube frenó las descargas: la cola se reanuda sola en 6 horas.".into();
                } else if st.limit_reached {
                    outcome = "requeue".into();
                    message = "Se llegó al límite diario a mitad de la lista: sigue mañana desde donde quedó.".into();
                }
            }
            if st.cookies_bad && m::text(&preset, "cookies_mode") != "off" && cookies::mark_bad(ctx.app_dir, &preset) {
                emit(json!({"kind": "cookies_bad", "file": cookie_key(&preset), "preset": m::text(&preset, "name")}));
            }
            if m::text(&preset, "mode") == "audio" && !ctx.cancel.is_set() {
                let left = archive::leftover_videos(&out_dir);
                if !left.is_empty() {
                    emit(json!({"kind": "media_leftovers", "preset": m::text(&preset, "id"), "folder": out_dir.display().to_string(),
                        "items": left.iter().take(50).cloned().collect::<Vec<_>>(), "count": left.len()}));
                }
            }
            stats = Some(st);
        }
    }
    let failed: Vec<String> = match &stats {
        Some(st) => st.errors.iter().take(5).filter(|e| !e.is_empty()).map(|e| redact(&m::friendly_error(e)).chars().take(200).collect()).collect(),
        None => [message.clone()].iter().filter(|e| !e.is_empty()).map(|e| redact(&m::friendly_error(e)).chars().take(200).collect()).collect(),
    };
    let done = stats.as_ref().map(|s| s.done).unwrap_or(0);
    let skipped = stats.as_ref().map(|s| s.skipped).unwrap_or(0);
    let history = json!({"at": now(), "outcome": outcome, "new": done, "skipped": skipped, "failed": failed});
    ctx.hooks.invalidate();
    let dir = out_dir.is_dir().then(|| out_dir.display().to_string());
    emit(json!({"kind": "finished", "mode": "media", "outcome": outcome, "message": redact(&message), "stats": null,
        "media_stats": stats.as_ref().map(MediaStats::as_value), "lane": "media", "count": done, "skipped": skipped, "dir": dir}));
    json!({"outcome": outcome, "blocked": blocked, "limit_reached": stats.as_ref().is_some_and(|s| s.limit_reached),
        "history": history, "count": done, "skipped": skipped, "dir": dir})
}

fn cookie_key(p: &m::Preset) -> String {
    match m::text(p, "cookies_source") {
        "vault" => "vault:youtube".into(),
        "file" => m::text(p, "cookies_file").into(),
        _ => format!("browser:{}", m::text(p, "cookies_browser")),
    }
}

/// `run_expand`: a private list (YouTube Music «Me gusta») read once with the cookies; its songs
/// that aren't in the archive yet go to the queue as public videos (`ids`, `child_preset`).
pub fn expand_job(ctx: &Ctx, item: &Map<String, Value>) -> Value {
    let emit = ctx.emit;
    let ms = m::load_settings(ctx.app_dir);
    let lp = m::preset_by_id(&ms, &s(item, "list_preset"));
    let cp = m::preset_by_id(&ms, &s(item, "child_preset"));
    emit(json!({"kind": "start", "mode": "media", "target_kind": "media", "title": item.get("title").cloned().unwrap_or(json!("")),
        "message": "Leyendo la lista (una sola vez, con tus cookies)…"}));
    let finished = |outcome: &str, msg: &str| emit(json!({"kind": "finished", "mode": "media", "outcome": outcome, "message": msg, "stats": null, "dir": null}));
    let (Some(lp), Some(cp)) = (lp, cp) else {
        finished("error", "Falta un preset de la lista.");
        return json!({"outcome": "error"});
    };
    let ids = match m::run::list_ids(&s(item, "url"), &lp, ctx.app_dir, &ctx.tools, &ctx.cancel) {
        Ok(ids) => ids,
        Err(e) => {
            finished("error", &e.0);
            return json!({"outcome": "error"});
        }
    };
    let have = archive::archived_ids(&m::destination(&cp, Path::new(&s(item, "root"))));
    let new: Vec<String> = ids.iter().filter(|i| !have.contains(*i)).cloned().collect();
    finished("ok", &format!("La lista tiene {} canciones; {} ya estaban. {} en cola, sin usar tu cuenta.", ids.len(), ids.len() - new.len(), new.len()));
    json!({"outcome": "ok", "ids": new, "child_preset": Value::Object(cp)})
}

/// `_convert_input`: a path the user picked or dropped (absolute, a file, not Bakin's private data).
pub fn convert_input(app_dir: &Path, raw: &str) -> Option<PathBuf> {
    let p = crate::index::expand_user(raw);
    if !p.is_absolute() {
        return None;
    }
    let p = crate::paths::resolve(&p);
    (p.is_file() && !crate::paths::is_private(&p, app_dir)).then_some(p)
}

/// `convert_start`: the queue item for files and options (`skipped`: files that can't become it).
pub fn convert_item(app_dir: &Path, paths: &[String], options: &Value, tools: &Tools) -> Result<(Map<String, Value>, usize), Value> {
    let mut o = convert::clean_options(options).map_err(|e| err(&e.0))?;
    if !o.out_dir.is_empty() {
        let d = crate::index::expand_user(&o.out_dir);
        if !d.is_absolute() || crate::paths::is_private(&d, app_dir) {
            return Err(err("Elige una carpeta de salida válida."));
        }
        o.out_dir = crate::paths::resolve(&d).display().to_string();
    }
    let files: Vec<PathBuf> = paths.iter().take(500).filter_map(|p| convert_input(app_dir, p)).collect();
    if files.is_empty() {
        return Err(err("No hay archivos para convertir."));
    }
    let bad: Vec<String> = files.iter().filter_map(|f| convert::can_convert(f, &o.target)).collect();
    if bad.len() == files.len() {
        return Err(err(&bad[0]));
    }
    let files: Vec<PathBuf> = files.into_iter().filter(|f| convert::can_convert(f, &o.target).is_none()).collect();
    if convert::target_kind(&o.target) != "image" && tools.ffmpeg.is_none() || (["webp", "avif"].contains(&o.target.as_str()) && tools.ffmpeg.is_none()) {
        return Err(json!({"ok": false, "field": "tools", "missing": ["ffmpeg"], "error": "Para audio y video hace falta ffmpeg: instálalo desde «Herramientas»."}));
    }
    let n = files.len();
    let title = format!("Convertir {n} archivo{} a {}", if n != 1 { "s" } else { "" }, o.target.to_uppercase());
    let item = json!({"kind": "convert", "title": title, "mode": "convert", "files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(), "opts": o.to_value()});
    Ok((item.as_object().cloned().unwrap(), bad.len()))
}

/// `run_convert`.
pub fn convert_job(ctx: &Ctx, item: &Map<String, Value>) -> Value {
    let emit = ctx.emit;
    let title = s(item, "title");
    emit(json!({"kind": "start", "mode": "convert", "target_kind": "convert", "title": title, "message": title}));
    let o = match convert::clean_options(item.get("opts").unwrap_or(&json!({}))) {
        Ok(o) => o,
        Err(e) => {
            emit(json!({"kind": "finished", "mode": "convert", "outcome": "error", "message": e.0, "stats": null, "outputs": [], "dir": null}));
            return json!({"outcome": "error", "outputs": [], "dir": null});
        }
    };
    let files: Vec<PathBuf> = item.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(PathBuf::from)).collect();
    let st = convert::convert_files(&files, &o, &ctx.tools, emit, &ctx.cancel);
    let (outcome, message) = if ctx.cancel.is_set() {
        ("cancelled", format!("Cancelado. {} convertido{}; los originales no se tocaron.", st.done, if st.done != 1 { "s" } else { "" }))
    } else {
        let mut msg = format!("Listo: {} convertido{}", st.done, if st.done != 1 { "s" } else { "" });
        msg.push_str(&if st.failed > 0 { format!(", {} con error.", st.failed) } else { ".".into() });
        (if st.failed > 0 && st.done == 0 { "error" } else { "ok" }, msg)
    };
    let dir = st.outputs.first().and_then(|o| Path::new(o).parent().map(|p| p.display().to_string()));
    ctx.hooks.invalidate();
    emit(json!({"kind": "finished", "mode": "convert", "outcome": outcome, "message": message, "stats": null,
        "outputs": st.outputs.iter().take(200).collect::<Vec<_>>(), "dir": dir}));
    json!({"outcome": outcome, "outputs": st.outputs, "dir": dir})
}

/// `media_analyze`: what a link holds before downloading (`BAKIN_FAKE_ANALYZE` in a test copy
/// answers from a saved `yt-dlp -J`).
pub fn analyze(app_dir: &Path, url: &str, preset_id: &str, whole_list: bool, tools: &Tools) -> Value {
    let asked = url.trim();
    if !m::is_web_url(asked) {
        return err("Eso no es un enlace http(s).");
    }
    // a radio is only its song; a video in a playlist too unless the whole list was chosen (C950, C951)
    let link = m::link_for(asked, whole_list);
    let url = link.as_str();
    let ms = m::load_settings(app_dir);
    let want = if preset_id.is_empty() { ms["default_preset"].as_str().unwrap_or("").to_string() } else { preset_id.to_string() };
    let preset = m::preset_by_id(&ms, &want).unwrap_or_else(|| m::presets(&ms).remove(0));
    let fake = std::env::var_os("BAKIN_FAKE_ANALYZE").filter(|_| std::env::var_os("BAKIN_HOME").is_some());
    let mut info = if let Some(f) = fake {
        match std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            Some(v) => crate::mediadl::run::summarize(&v, url),
            None => return err("análisis de prueba: no se pudo leer"),
        }
    } else {
        if tools.ytdlp.is_none() {
            return json!({"ok": false, "field": "tools", "missing": ["yt-dlp"], "error": "Falta yt-dlp: instálalo desde «Herramientas»."});
        }
        match crate::mediadl::run::analyze(url, &preset, app_dir, tools, None) {
            Ok(v) => v,
            Err(e) => return err(&e.0),
        }
    };
    let detected = info.get("detected").cloned().unwrap_or(json!({}));
    info["suggested"] = m::suggest_preset(&ms, url, &detected);
    if info["type"] == "playlist" {
        let done = archive::archived_ids(&m::destination(&preset, &library_root(app_dir)));
        if let Some(entries) = info["entries"].as_array_mut() {
            for e in entries {
                let have = e.get("id").and_then(Value::as_str).is_some_and(|i| done.contains(i));
                e["have"] = json!(have);
            }
        }
    }
    let mut out = json!({"ok": true});
    for (k, v) in info.as_object().unwrap() {
        out[k] = v.clone();
    }
    // what the dialog asks: «¿Solo este tema o toda la playlist?» (mixed), «Bajar todos» (C952)
    out["list_kind"] = json!(m::link_kind(asked));
    out["cap"] = json!(m::PLAYLIST_CAP);
    out
}

// ------------------------------------------------------------------ media settings (`media_*`)

/// `media_settings`: the presets, the tools, the templates.
pub fn settings(app_dir: &Path) -> Value {
    let ms = m::load_settings(app_dir);
    let mut out = Value::Object(ms);
    out["tools"] = tools::status(app_dir);
    out["browsers"] = json!(m::BROWSERS);
    out["liked_url"] = json!(m::LIKED_MUSIC_URL);
    out["templates"] = Value::Object(m::TEMPLATES.iter().map(|(k, v)| (k.to_string(), json!(v))).collect());
    out["sponsorblock"] = Value::Object(m::SPONSORBLOCK.iter().map(|(k, v)| (k.to_string(), json!(v))).collect());
    out["root"] = json!(library_root(app_dir).display().to_string());
    out
}

pub fn save_preset(app_dir: &Path, preset: &Value) -> Value {
    let p = m::clean_preset(preset.as_object().unwrap_or(&Map::new()));
    if let Some(why) = m::check_folder(&p, &library_root(app_dir), app_dir) {
        return err(&why);
    }
    let mut ms = m::load_settings(app_dir);
    let mut ps = m::presets(&ms);
    let id = m::text(&p, "id").to_string();
    match ps.iter().position(|x| m::text(x, "id") == id) {
        Some(i) => ps[i] = p.clone(),
        None => ps.push(p.clone()),
    }
    ms.insert("presets".into(), Value::Array(ps.into_iter().map(Value::Object).collect()));
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true, "preset": Value::Object(p)})
}

pub fn delete_preset(app_dir: &Path, id: &str) -> Value {
    let mut ms = m::load_settings(app_dir);
    let ps: Vec<m::Preset> = m::presets(&ms).into_iter().filter(|p| m::text(p, "id") != id).collect();
    if ps.is_empty() {
        return err("Tiene que quedar al menos un preset.");
    }
    ms.insert("presets".into(), Value::Array(ps.into_iter().map(Value::Object).collect()));
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true})
}

pub fn set_option(app_dir: &Path, key: &str, value: &Value) -> Value {
    let mut ms = m::load_settings(app_dir);
    match key {
        "default_preset" if m::preset_by_id(&ms, &m::py_str(value)).is_some() => {
            ms.insert(key.into(), json!(m::py_str(value)));
        }
        "daily_limit" => match m::py_int(value) {
            Some(n) => {
                ms.insert(key.into(), json!(n.clamp(0, 100000)));
            }
            None => return err("número inválido"),
        },
        "verbose" | "auto_update" => {
            ms.insert(key.into(), json!(crate::queue::truthy(value)));
        }
        _ => return err("opción inválida"),
    }
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true})
}

/// `set_hours`: the download hours (`media.json`).
pub fn set_hours(app_dir: &Path, enabled: bool, from: i64, to: i64) -> Value {
    let mut ms = m::load_settings(app_dir);
    ms.insert("hours".into(), json!({"enabled": enabled, "from": from.clamp(0, 23), "to": to.clamp(0, 23)}));
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true, "hours": ms["hours"]})
}

pub fn set_site_pref(app_dir: &Path, url: &str, preset_id: &str) -> Value {
    let site = m::site_of(url);
    if site.is_empty() || site.len() > 100 || !site.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-') {
        return err("Ese enlace no tiene un sitio.");
    }
    let mut ms = m::load_settings(app_dir);
    let mut prefs = ms.get("site_prefs").and_then(Value::as_object).cloned().unwrap_or_default();
    if !preset_id.is_empty() {
        if m::preset_by_id(&ms, preset_id).is_none() {
            return err("Ese preset ya no existe.");
        }
        prefs.insert(site.clone(), json!(preset_id));
    } else {
        prefs.shift_remove(&site);
    }
    ms.insert("site_prefs".into(), Value::Object(prefs));
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true, "site": site, "preset": if preset_id.is_empty() { Value::Null } else { json!(preset_id) }})
}

pub fn import_presets(app_dir: &Path, path: &Path) -> Value {
    let found = match m::import_script_presets(path) {
        Ok(f) => f,
        Err(_) => return err("No se pudo leer ese archivo de presets."),
    };
    let mut ms = m::load_settings(app_dir);
    let mut ps = m::presets(&ms);
    let names: Vec<String> = ps.iter().map(|p| m::text(p, "name").to_string()).collect();
    let n = found.len();
    for mut p in found {
        if names.iter().any(|x| x == m::text(&p, "name")) {
            let name = format!("{} (script)", m::text(&p, "name"));
            p.insert("name".into(), json!(name));
        }
        ps.push(p);
    }
    ms.insert("presets".into(), Value::Array(ps.into_iter().map(Value::Object).collect()));
    let _ = m::save_settings(app_dir, &ms);
    json!({"ok": true, "imported": n})
}

/// `media_scan_folder` (-ScanOnly): what's already in a preset's folder goes into its archive.
pub fn scan_folder(app_dir: &Path, preset_id: &str, tools: &Tools) -> Value {
    let ms = m::load_settings(app_dir);
    let Some(p) = m::preset_by_id(&ms, preset_id) else { return err("Ese preset ya no existe.") };
    let folder = m::destination(&p, &library_root(app_dir));
    let probe = tools.ffprobe.clone();
    let res = archive::scan_existing(&folder, &|f| probe.as_ref().and_then(|pr| archive::id_from_tags(pr, f)), &|_, _| {});
    let mut out = json!({"ok": true, "folder": folder.display().to_string()});
    for (k, v) in res.as_object().unwrap() {
        out[k] = v.clone();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_becomes_a_job_or_an_answer() {
        let t = tempfile::tempdir().unwrap();
        // no tools: the answer says which (unless the smoke's fake)
        if !fake_engine() && tools::find(t.path(), "yt-dlp", None).is_none() {
            match start(t.path(), "https://youtu.be/abcdefghijk", &json!({})) {
                Start::Answer(v) => assert_eq!(v["field"], "tools"),
                _ => panic!("expected the tools answer"),
            }
        }
        assert!(matches!(start(t.path(), "https://open.spotify.com/track/x", &json!({})), Start::Answer(v) if v["spotify"] == true));
        assert!(matches!(start(t.path(), "no es un enlace", &json!({})), Start::Answer(v) if v["field"] == "url"));
        assert!(matches!(start(t.path(), "https://wallhaven.cc/search?q=x", &json!({})), Start::Wallhaven));
    }

    #[test]
    fn the_fake_wav_is_a_wav() {
        let w = silent_wav(8000, 8000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 16000);
    }
}
