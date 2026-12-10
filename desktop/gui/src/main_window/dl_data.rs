//! What Descargas, Convertir and the «Descargar» hub show (PLAN-1.0 α6 D4–D6), behind
//! [`Downloads`]: the native binary's queue (`app/src/downloads.rs`) or [`FakeDownloads`]
//! (sample rows, the comparison with the web and the layer-1 tests).
//!
//! [`Board`] turns the jobs' events (the engine's names: `start`, `media_item`, `media_progress`,
//! `media_post`, `media_file`, `error`, `finished`, `convert_file`…) into the rows, as `app.js`
//! does: «Bajando ahora» with its phase, «Con problemas» (they don't go by themselves), «Listas ·
//! hoy», the log (400 lines) and the files of a conversion.

use std::cell::RefCell;

use serde_json::{json, Value};

/// The job running.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Running {
    pub title: String,
    /// The song or file it's on, or the job's own line.
    pub sub: String,
    /// 0–1, None while there's no total.
    pub progress: Option<f32>,
    /// «42 % · 3,1 MB/s · 0:48», «Convirtiendo el audio…».
    pub line: String,
    /// media | convert | wallhaven
    pub kind: String,
    /// The song or video it's on (`media_item`), once yt-dlp says it: the row's title, the job
    /// under it (`dlRenderNow`), with its uploader (`{title} · {uploader}`).
    pub item: String,
    /// In a list: which one of how many (`{job} ({index} de {count})` under the title).
    pub of: Option<(u64, u64)>,
}

/// A job waiting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waiting {
    pub id: u64,
    pub title: String,
    pub kind: String,
    /// Its lane is held.
    pub held: bool,
}

/// Something that went wrong (it stays until the user retries or removes it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    pub key: u64,
    pub title: String,
    pub message: String,
    pub url: String,
    pub preset: String,
    /// «Reintentar» is offered (not after YouTube's pushback: it would only make it last longer).
    pub retry: bool,
}

/// A file that came today (the web's `DL.done`: one row per `media_file`, B13 QA C736): «Listas ·
/// hoy» offers «Reproducir» for a song, «Ver» for a picture, «Abrir» for a video, and «Mostrar en
/// carpeta» for each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub key: u64,
    /// The song or file, with its artist when known (`{title} · {artist}`).
    pub title: String,
    /// The job it came in, when that isn't the file itself.
    pub message: String,
    pub dir: Option<String>,
    pub ok: bool,
    /// The file on disk, and what it is: `audio` | `video` | `image`.
    pub path: String,
    pub kind: String,
    /// Seconds, when yt-dlp said it.
    pub duration: f64,
}

impl Done {
    /// «3:21 · MP3» (the web's state line: the length and the extension).
    pub fn state(&self) -> String {
        let ext = std::path::Path::new(&self.path).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        [if self.duration > 0.0 { clock(self.duration) } else { String::new() }, ext].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

/// `dlKindOf`: a picture, a song or else a video, by the file's extension.
pub fn file_kind(path: &str) -> &'static str {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match bakin_core::ids::kind_of(&ext) {
        "image" => "image",
        "audio" => "audio",
        _ => "video",
    }
}

/// A file of «Convertir».
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConvertFile {
    pub src: String,
    pub name: String,
    /// working | done | error | waiting
    pub status: String,
    pub progress: f32,
    pub message: String,
    pub out: String,
}

/// The pause banner (`dlRenderBanner`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pause {
    /// «Descargas en pausa:» / «Música en pausa:».
    pub head: String,
    pub why: String,
    pub by_user: bool,
    pub resumable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub running: Option<Running>,
    pub waiting: Vec<Waiting>,
    /// Waiting in all (the list shows up to 50 a lane).
    pub total_waiting: usize,
    pub problems: Vec<Problem>,
    pub done: Vec<Done>,
    pub pause: Option<Pause>,
    /// (downloads today, daily limit) when there's a limit.
    pub today: Option<(u64, u64)>,
    pub log: Vec<String>,
    pub convert: Vec<ConvertFile>,
    /// What «Convertir» may produce: (image, audio, video) targets.
    pub formats: (Vec<String>, Vec<String>, Vec<String>),
    /// The engine (catalogue, Spotify, Wallhaven) can be asked.
    pub engine: bool,
    /// The last job that ended (the web's `finished` event → `doneToast`).
    pub finished: Option<Finished>,
}

/// A job that ended (`finished`): what the web's «Listo: {n} descarga lista» toast says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Finished {
    /// Counts up with each one: the window toasts each once.
    pub seq: u64,
    /// `media`, `wallhaven`…
    pub lane: String,
    pub count: u64,
    pub skipped: u64,
    /// It has a folder to open.
    pub dir: bool,
    pub message: String,
    /// `ok`, `cancelled`, `stopped`, `error`.
    pub outcome: String,
}

/// The downloads as the window sees them.
pub trait Downloads {
    fn snapshot(&self) -> Snapshot;
    /// An action by the engine's method name (`start`, `cancel_current`, `remove_queued`,
    /// `pause_queue`, `resume_queue`, `dl_clear`, `dl_retry`, `open_dir`, `media_analyze`,
    /// `media_settings`, `media_set_site_pref`, `follow_add`, `convert_start`, `convert_add`,
    /// `catalog_search`, `spotify_resolve`, `wallhaven_search`…).
    fn call(&self, method: &str, params: Value) -> Result<Value, String>;
    /// The same, off the window's thread (an analysis runs yt-dlp; the catalogue wakes the
    /// engine): `done` gets the answer, from any thread.
    fn call_async(&self, method: &str, params: Value, done: Box<dyn FnOnce(Result<Value, String>) + Send>) {
        done(self.call(method, params));
    }
    /// Something changed (from any thread): the window draws again.
    fn watch(&self, f: Box<dyn Fn() + Send + Sync>);
    /// It runs jobs (the native queue): «Volver a bajar» and «Mejorar calidad» can queue.
    fn live(&self) -> bool {
        false
    }
}

pub const LOG_LINES: usize = 400;

/// The events → the rows.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub running: Option<Running>,
    pub problems: Vec<Problem>,
    pub done: Vec<Done>,
    pub log: Vec<String>,
    pub convert: Vec<ConvertFile>,
    pub finished: Option<Finished>,
    next_key: u64,
    url: String,
    preset: String,
    /// The song yt-dlp is on (`media_item`): its artist and length for the file it becomes.
    entry: Option<(String, String, f64)>,
}

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// «3,1 MB/s» (the web's `fmtBytes`, with a comma).
pub fn bytes(n: f64) -> String {
    let (v, u) = if n >= 1e9 {
        (n / 1e9, "GB")
    } else if n >= 1e6 {
        (n / 1e6, "MB")
    } else if n >= 1e3 {
        (n / 1e3, "KB")
    } else {
        (n, "B")
    };
    if u == "B" {
        format!("{v:.0} B")
    } else {
        format!("{v:.1} {u}").replace('.', ",")
    }
}

/// The web's `dlRate`: «3,1 MB/s» (1024², one decimal at most, the language's comma) or
/// «32 KB/s» (no decimals).
pub fn rate(b: f64) -> String {
    let num = |v: f64, digits: i32| {
        let p = 10f64.powi(digits);
        let r = (v * p).round() / p;
        let s = if digits > 0 && r.fract() != 0.0 { format!("{r:.1}") } else { format!("{r:.0}") };
        if bakin_core::i18n::lang() == bakin_core::i18n::Lang::Es { s.replace('.', ",") } else { s }
    };
    if b >= 1_048_576.0 {
        format!("{} MB/s", num(b / 1_048_576.0, 1))
    } else {
        format!("{} KB/s", num(b / 1024.0, 0))
    }
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// yt-dlp's post-processing step, in words.
pub fn phase(step: &str) -> &'static str {
    match step {
        "ExtractAudio" | "FFmpegExtractAudio" => "Convirtiendo el audio…",
        "EmbedThumbnail" => "Agregando la portada…",
        "FFmpegMetadata" | "Metadata" => "Agregando los datos del tema…",
        "Merger" | "FFmpegMerger" => "Uniendo video y audio…",
        "SponsorBlock" | "ModifyChapters" => "Quitando los segmentos…",
        "MoveFiles" => "Guardando…",
        _ => "Procesando…",
    }
}

impl Board {
    fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    fn log_line(&mut self, line: String) {
        if line.is_empty() {
            return;
        }
        self.log.push(line);
        let n = self.log.len();
        if n > LOG_LINES {
            self.log.drain(..n - LOG_LINES);
        }
    }

    /// One event of a job.
    pub fn apply(&mut self, ev: &Value) {
        let kind = s(ev, "kind");
        match kind.as_str() {
            "start" => {
                self.url = s(ev, "url");
                self.preset = s(ev, "preset_id");
                self.running = Some(Running { title: s(ev, "title"), sub: s(ev, "message"), progress: None, line: "Empezando…".into(), kind: s(ev, "mode"), item: String::new(), of: None });
                if s(ev, "mode") == "convert" {
                    self.convert.iter_mut().filter(|f| f.status == "waiting").for_each(|_| {});
                }
                self.log_line(s(ev, "message"));
            }
            "media_item" => {
                self.entry = Some((s(ev, "title"), s(ev, "uploader"), ev.get("duration").and_then(Value::as_f64).unwrap_or(0.0)));
                if let Some(r) = &mut self.running {
                    let t = s(ev, "title");
                    if !t.is_empty() {
                        r.sub = t.clone();
                        // `dlRenderNow`: «{title} · {uploader}»
                        let up = s(ev, "uploader");
                        r.item = if up.is_empty() { t } else { format!("{t} · {up}") };
                    }
                    let count = ev.get("n_entries").and_then(Value::as_u64).unwrap_or(0);
                    r.of = (count > 0).then(|| (ev.get("playlist_index").and_then(Value::as_u64).unwrap_or(0), count));
                    r.progress = None;
                    r.line = "Empezando…".into();
                }
            }
            "media_progress" => {
                if let Some(r) = &mut self.running {
                    let done = ev.get("downloaded").and_then(Value::as_f64);
                    let total = ev.get("total").and_then(Value::as_f64).filter(|t| *t > 0.0);
                    if s(ev, "status") == "finished" {
                        r.progress = Some(1.0);
                        r.line = "Procesando…".into();
                    } else if let (Some(d), Some(t)) = (done, total) {
                        let f = (d / t).clamp(0.0, 1.0) as f32;
                        r.progress = Some(f);
                        let mut parts = vec![format!("{} %", (f * 100.0).round() as i64)];
                        if let Some(sp) = ev.get("speed").and_then(Value::as_f64).filter(|x| *x > 0.0) {
                            parts.push(rate(sp));
                        }
                        if let Some(eta) = ev.get("eta").and_then(Value::as_f64) {
                            parts.push(clock(eta));
                        }
                        r.line = parts.join(" · ");
                    }
                }
            }
            "media_post" => {
                if let Some(r) = &mut self.running {
                    r.line = phase(&s(ev, "step")).into();
                }
            }
            "media_file" => {
                let path = s(ev, "path");
                let base = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let title = Some(s(ev, "title")).filter(|t| !t.is_empty()).unwrap_or(base);
                self.log_line(format!("Listo: {title}"));
                if !path.is_empty() {
                    // the song it was on gives its artist and length (the same id or title)
                    let (artist, duration) = match &self.entry {
                        Some((t, a, d)) if *t == title || ev.get("id").is_some_and(|i| !i.is_null()) => (a.clone(), *d),
                        _ => (String::new(), 0.0),
                    };
                    let running = self.running.as_ref();
                    let kind = if running.is_some_and(|r| r.kind == "wallhaven") { "image" } else { file_kind(&path) };
                    let job = running.map(|r| r.title.clone()).filter(|j| *j != title).unwrap_or_default();
                    // a wallpaper asked bigger than its original: the original was kept, and its row says so (QA C287)
                    let job = if ev.get("smaller").and_then(Value::as_bool) == Some(true) { bakin_core::i18n::tr("Más chica que lo pedido: quedó el original").to_string() } else { job };
                    let dir = std::path::Path::new(&path).parent().map(|d| d.display().to_string());
                    let key = self.key();
                    let shown = if artist.is_empty() { title.clone() } else { format!("{title} · {artist}") };
                    self.done.insert(0, Done { key, title: shown, message: job, dir, ok: true, path, kind: kind.into(), duration });
                    self.done.truncate(200);
                }
            }
            "error" => {
                let msg = s(ev, "message");
                // the song it was on, else the job (never the start message «Descargando <url> con …»)
                let title = self.running.as_ref().map(|r| if r.item.is_empty() || r.kind != "media" { r.title.clone() } else { r.item.clone() }).unwrap_or_default();
                let retry = !msg.starts_with("YouTube está frenando");
                let key = self.key();
                self.problems.push(Problem { key, title, message: msg.clone(), url: self.url.clone(), preset: self.preset.clone(), retry });
                self.log_line(format!("Error: {msg}"));
            }
            "info" | "warn" | "media_raw" => self.log_line(s(ev, "message")),
            "finished" => {
                let title = self.running.take().map(|r| r.title).unwrap_or_default();
                let outcome = s(ev, "outcome");
                let msg = s(ev, "message");
                // «Listas · hoy» has the files (`media_file`), as the web; a job that failed as a
                // whole, with no error of its own before, goes to «Con problemas»
                if outcome == "error" && !self.problems.iter().any(|p| p.url == self.url && !self.url.is_empty()) {
                    let key = self.key();
                    self.problems.push(Problem { key, title: title.clone(), message: msg.clone(), url: self.url.clone(), preset: self.preset.clone(), retry: true });
                }
                self.entry = None;
                let seq = self.finished.as_ref().map(|f| f.seq).unwrap_or(0) + 1;
                let n = |k: &str| ev.get(k).and_then(Value::as_u64).unwrap_or(0);
                let dir = ev.get("dir").and_then(Value::as_str).is_some_and(|d| !d.is_empty());
                self.finished = Some(Finished { seq, lane: s(ev, "lane"), count: n("count"), skipped: n("skipped"), dir, message: msg.clone(), outcome: outcome.clone() });
                self.log_line(msg);
            }
            "convert_file" => {
                let src = s(ev, "src");
                let f = ConvertFile {
                    src: src.clone(),
                    name: s(ev, "name"),
                    status: s(ev, "status"),
                    progress: ev.get("progress").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    message: s(ev, "message"),
                    out: s(ev, "out"),
                };
                match self.convert.iter_mut().find(|x| x.src == src) {
                    Some(x) => *x = f,
                    None => self.convert.push(f),
                }
                if let Some(r) = &mut self.running {
                    r.sub = s(ev, "name");
                    let (i, n) = (ev.get("index").and_then(Value::as_u64).unwrap_or(0), ev.get("count").and_then(Value::as_u64).unwrap_or(0));
                    r.progress = Some(((i.saturating_sub(1)) as f32 + ev.get("progress").and_then(Value::as_f64).unwrap_or(0.0) as f32) / n.max(1) as f32);
                    r.line = format!("{i} de {n}");
                }
            }
            _ => {}
        }
    }

    /// «Limpiar las listas»: the ended ones go (problems and done).
    pub fn clear(&mut self) {
        self.problems.clear();
        self.done.clear();
    }

    pub fn drop_problem(&mut self, key: u64) -> Option<Problem> {
        let i = self.problems.iter().position(|p| p.key == key)?;
        Some(self.problems.remove(i))
    }
}

/// `pause_banner`'s texts for the queue's state (`dlRenderBanner`).
pub fn pause_of(state: &Value) -> Option<Pause> {
    if state.get("paused").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let reason = state.get("reason").and_then(Value::as_str).unwrap_or("");
    let scope = state.get("scope").and_then(Value::as_str).unwrap_or("all");
    let head = match scope {
        "media" => "Música en pausa:",
        "wallhaven" => "Wallhaven en pausa:",
        "convert" => "Conversiones en pausa:",
        _ => "Descargas en pausa:",
    };
    let until = state.get("paused_until").and_then(Value::as_f64).map(when);
    Some(Pause {
        head: head.into(),
        why: crate::bakin::pause_banner::why_text(Some(reason), until.as_deref()),
        by_user: reason == crate::bakin::pause_banner::USER_PAUSE,
        resumable: crate::bakin::pause_banner::can_resume(reason),
    })
}

/// «hoy a las 18:00» / «mañana a las 00:05» / «el jueves a las 9:00».
pub fn when(ts: f64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(t) = Local.timestamp_opt(ts as i64, 0).single() else { return String::new() };
    let now = Local::now();
    let days = (t.date_naive() - now.date_naive()).num_days();
    let hm = t.format("%H:%M").to_string();
    let day = match days {
        0 => "hoy".to_string(),
        1 => "mañana".to_string(),
        _ => ["el lunes", "el martes", "el miércoles", "el jueves", "el viernes", "el sábado", "el domingo"][t.weekday().num_days_from_monday() as usize].to_string(),
    };
    format!("{day} a las {hm}")
}

/// Rows the window shows on a quiet sample day (generated names; the web reference's own).
pub struct FakeDownloads {
    pub board: RefCell<Board>,
    pub calls: RefCell<Vec<(String, Value)>>,
    pub waiting: RefCell<Vec<Waiting>>,
    pub paused: RefCell<Option<Pause>>,
}

impl Default for FakeDownloads {
    fn default() -> Self {
        let mut b = Board::default();
        for ev in [
            json!({"kind": "start", "mode": "media", "title": "youtube.com/watch?v=m1 · Música (OPUS)", "message": "Descargando", "url": "https://www.youtube.com/watch?v=m1", "preset_id": "bimusic"}),
            json!({"kind": "media_item", "title": "Luz de muestra"}),
            json!({"kind": "media_progress", "status": "downloading", "downloaded": 4200000, "total": 10000000, "speed": 3100000.0, "eta": 48}),
        ] {
            b.apply(&ev);
        }
        b.problems.push(Problem { key: 900, title: "Tema privado de muestra".into(), message: "El video es privado o ya no está disponible. (Private video)".into(), url: "https://www.youtube.com/watch?v=p1".into(), preset: "bimusic".into(), retry: true });
        b.done.push(Done { key: 901, title: "Luz de muestra · Artista de muestra".into(), message: "Lista de muestra".into(), dir: Some(r"C:\Muestras".into()), ok: true, path: r"C:\Muestras\Luz de muestra.opus".into(), kind: "audio".into(), duration: 201.0 });
        b.done.push(Done { key: 902, title: "Fondo de muestra".into(), message: String::new(), dir: Some(r"C:\Muestras".into()), ok: true, path: r"C:\Muestras\Fondo de muestra.jpg".into(), kind: "image".into(), duration: 0.0 });
        b.log = vec!["Descargando https://www.youtube.com/watch?v=m1 con «Música»".into(), "Listo: Otro tema de muestra".into()];
        FakeDownloads {
            board: RefCell::new(b),
            calls: RefCell::new(Vec::new()),
            waiting: RefCell::new(vec![
                Waiting { id: 1, title: "youtube.com/watch?v=n1 · Música (OPUS)".into(), kind: "media".into(), held: false },
                Waiting { id: 2, title: "soundcloud.com/muestra/tema · Música (OPUS)".into(), kind: "media".into(), held: false },
            ]),
            paused: RefCell::new(None),
        }
    }
}

impl FakeDownloads {
    /// Nothing running, nothing waiting, nothing ended.
    pub fn empty() -> Self {
        FakeDownloads { board: RefCell::new(Board::default()), calls: RefCell::new(Vec::new()), waiting: RefCell::new(Vec::new()), paused: RefCell::new(None) }
    }
}

impl Downloads for FakeDownloads {
    fn snapshot(&self) -> Snapshot {
        let b = self.board.borrow();
        let w = self.waiting.borrow().clone();
        Snapshot {
            running: b.running.clone(),
            total_waiting: w.len(),
            waiting: w,
            problems: b.problems.clone(),
            done: b.done.clone(),
            pause: self.paused.borrow().clone(),
            today: None,
            log: b.log.clone(),
            convert: b.convert.clone(),
            formats: (
                ["jpg", "png", "webp", "avif"].map(String::from).to_vec(),
                ["mp3", "m4a", "opus", "flac", "ogg", "wav"].map(String::from).to_vec(),
                ["mp4", "webm", "mkv", "gif"].map(String::from).to_vec(),
            ),
            engine: false,
            finished: b.finished.clone(),
        }
    }
    fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        self.calls.borrow_mut().push((method.to_string(), params.clone()));
        match method {
            "remove_queued" => {
                let id = params.get("item_id").and_then(Value::as_u64).unwrap_or(0);
                self.waiting.borrow_mut().retain(|w| w.id != id);
                Ok(json!({"ok": true}))
            }
            "cancel_current" => {
                self.board.borrow_mut().running = None;
                Ok(json!({"ok": true}))
            }
            "pause_queue" => {
                *self.paused.borrow_mut() = Some(Pause { head: "Descargas en pausa:".into(), why: "Pausada por ti.".into(), by_user: true, resumable: true });
                Ok(json!({"ok": true}))
            }
            "resume_queue" => {
                *self.paused.borrow_mut() = None;
                Ok(json!({"ok": true}))
            }
            "dl_clear" => {
                self.board.borrow_mut().clear();
                Ok(json!({"ok": true}))
            }
            "dl_retry" | "dl_forget" => {
                let key = params.get("key").and_then(Value::as_u64).unwrap_or(0);
                self.board.borrow_mut().drop_problem(key);
                Ok(json!({"ok": true}))
            }
            "convert_add" => {
                let mut b = self.board.borrow_mut();
                for p in params.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                    let name = std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if !b.convert.iter().any(|c| c.src == p) {
                        b.convert.push(ConvertFile { src: p.into(), name, status: "waiting".into(), ..ConvertFile::default() });
                    }
                }
                Ok(json!({"ok": true}))
            }
            "convert_clear" => {
                self.board.borrow_mut().convert.clear();
                Ok(json!({"ok": true}))
            }
            "convert_remove" => {
                let src = params.get("src").and_then(Value::as_str).unwrap_or("").to_string();
                self.board.borrow_mut().convert.retain(|f| f.src != src || f.status == "working");
                Ok(json!({"ok": true}))
            }
            "media_analyze" => Ok(json!({"ok": true, "type": "video", "title": "Tema de muestra", "uploader": "Artista de muestra", "duration": 201,
                "detected": {"kind": "audio", "why": "music.youtube.com es de música"}, "suggested": {"preset": "bimusic", "why": "music.youtube.com es de música", "site": "music.youtube.com"}})),
            "media_settings" => Ok(json!({"presets": [{"id": "bimusic", "name": "Música", "mode": "audio", "audio_format": "opus"}, {"id": "bivideo", "name": "Video", "mode": "video", "audio_format": "mp3"}], "default_preset": "bimusic"})),
            // sample answers for the rest of the hub and the sidebar (generated names, no network)
            "follows_list" => Ok(json!({"follows": [{"id": "f1", "kind": "media", "url": "https://www.youtube.com/playlist?list=PLmuestra", "title": "Lista de muestra", "preset": "bimusic", "every_hours": 24,
                "history": [{"at": 0, "outcome": "ok", "new": 2, "skipped": 1, "failed": ["El video es privado."]}]}]})),
            "tools_status" => Ok(json!({"yt-dlp": {"installed": true, "managed": true, "version": "2026.10.26", "size": "23 MB"}, "ffmpeg": {"installed": true, "managed": false, "version": "N-121", "size": "200 MB"}, "deno": {"installed": false, "managed": false, "size": "43 MB"}})),
            "tools_progress" => Ok(json!({"busy": false, "progress": {}})),
            "tools_check" => Ok(json!({"updates": {"yt-dlp": true, "ffmpeg": null, "deno": null}, "tools": {"yt-dlp": {"installed": true, "managed": true}, "ffmpeg": {"installed": true}, "deno": {"installed": false}}})),
            "spotify_resolve" => Ok(json!({"ok": true, "name": "Lista de muestra", "count": 2, "limited": false, "tracks": [{"title": "Tema uno", "artists": ["Artista"], "duration": 180}, {"title": "Tema dos", "artists": ["Otro"], "duration": 200}]})),
            "spotify_events" => Ok(json!({"total": 3, "events": if params.get("after").and_then(Value::as_u64).unwrap_or(0) > 0 { json!([]) } else { json!([
                {"kind": "sp_track", "index": 0, "verdict": "sure", "why": "mismo título y duración", "match": {"id": "a1", "title": "Tema uno", "artist": "Artista", "duration": 181}, "alternatives": [{"id": "a2", "title": "Tema uno (en vivo)", "artist": "Artista", "duration": 240}]},
                {"kind": "sp_track", "index": 1, "verdict": "none", "match": null, "alternatives": [{"id": "b1", "title": "Tema dos?", "artist": "Nadie", "duration": 90}]},
                {"kind": "sp_done", "found": 1, "count": 2, "note": ""}]) }})),
            "wallhaven_search" => Ok(json!({"ok": true, "page": 1, "last_page": 1, "items": (0..6).map(|i| json!({"id": format!("w{i}"), "thumb": format!("https://th.wallhaven.cc/small/w{i}.jpg"), "width": 1920, "height": if i % 2 == 0 { 1080 } else { 1200 }, "resolution": "1920x1080", "have": i == 5})).collect::<Vec<_>>()})),
            "catalog_thumbs" => Ok(json!({"thumbs": {}})),
            "catalog_search" => Ok(match params.get("kind").and_then(Value::as_str).unwrap_or("songs") {
                "songs" => json!({"ok": true, "items": [{"kind": "song", "id": "s1", "title": "Tema de muestra", "artist": "Artista", "album": "Disco", "duration": 180, "available": true}, {"kind": "song", "id": "s2", "title": "Otro tema", "artist": "Artista", "duration": 200, "available": true, "have": true}]}),
                "artists" => json!({"ok": true, "items": [{"kind": "artist", "id": "UCmuestra", "title": "Artista de muestra"}]}),
                _ => json!({"ok": true, "items": [{"kind": "album", "id": "MPREb_1", "title": "Disco de muestra", "type": "Album", "artist": "Artista", "year": "2026", "playlist": "OLAK5uy_1"}, {"kind": "album", "id": "MPREb_2", "title": "Sencillo", "type": "Single", "artist": "Artista", "year": "2025"}]}),
            }),
            "catalog_page" => Ok(if params.get("kind").and_then(Value::as_str) == Some("artist") {
                json!({"ok": true, "page": {"kind": "artist", "id": "UCmuestra", "title": "Artista de muestra", "songs": [{"kind": "song", "id": "s9", "title": "Su tema", "artist": "Artista de muestra", "available": true}], "albums": [{"kind": "album", "id": "MPREb_1", "title": "Disco de muestra", "type": "Album", "year": "2026"}]}})
            } else {
                json!({"ok": true, "page": {"kind": "album", "id": "MPREb_1", "title": "Disco de muestra", "type": "Album", "artist": "Artista", "year": "2026", "playlist": "OLAK5uy_1", "tracks": [{"kind": "song", "id": "t1", "title": "Pista uno", "artist": "Artista", "available": true}, {"kind": "song", "id": "t2", "title": "Pista dos", "artist": "Artista", "available": true}]}})
            }),
            "catalog_download" => Ok(json!({"ok": true, "queued": params.get("items").and_then(Value::as_array).map(Vec::len).unwrap_or(0), "message": "1 en cola."})),
            _ => Ok(json!({"ok": true, "waiting": 0})),
        }
    }
    fn watch(&self, _f: Box<dyn Fn() + Send + Sync>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_become_rows() {
        let mut b = Board::default();
        b.apply(&json!({"kind": "start", "mode": "media", "title": "T", "message": "Descargando", "url": "https://x", "preset_id": "bimusic"}));
        b.apply(&json!({"kind": "media_item", "title": "Canción"}));
        b.apply(&json!({"kind": "media_progress", "status": "downloading", "downloaded": 50, "total": 100, "speed": 3300000.0, "eta": 48}));
        let r = b.running.clone().unwrap();
        // the web's `dlRate`: MiB with one decimal at most, KiB with none (B13 final, QA C795)
        assert_eq!((r.sub.as_str(), r.progress, r.line.as_str()), ("Canción", Some(0.5), "50 % · 3,1 MB/s · 0:48"));
        assert_eq!((rate(32768.0), rate(3_145_728.0)), ("32 KB/s".to_string(), "3 MB/s".to_string()));
        b.apply(&json!({"kind": "media_post", "step": "ExtractAudio"}));
        assert_eq!(b.running.as_ref().unwrap().line, "Convirtiendo el audio…");
        b.apply(&json!({"kind": "error", "message": "YouTube está frenando las descargas…"}));
        assert!(!b.problems[0].retry); // never «Reintentar» after the pushback
        b.apply(&json!({"kind": "media_item", "title": "Canción", "uploader": "Grupo", "duration": 201}));
        b.apply(&json!({"kind": "media_file", "id": "x1", "title": "Canción", "path": "C:\\M\\Canción.mp3"}));
        b.apply(&json!({"kind": "finished", "outcome": "ok", "message": "Listo: 1 descargado.", "dir": "C:\\M"}));
        assert!(b.running.is_none());
        // «Listas · hoy»: the file, as the web (QA C736)
        let d = &b.done[0];
        assert_eq!((d.title.as_str(), d.message.as_str(), d.kind.as_str(), d.state()), ("Canción · Grupo", "T", "audio", "3:21 · MP3".to_string()));
        assert_eq!(d.dir.as_deref(), Some("C:\\M"));
        assert_eq!(b.done.len(), 1, "one row per file, none per job");
        for i in 0..500 {
            b.apply(&json!({"kind": "info", "message": format!("l{i}")}));
        }
        assert_eq!(b.log.len(), LOG_LINES);
    }

    /// QA C656: the song is the title (the job under it); a problem never says the start message.
    #[test]
    fn board_titles_are_the_song_or_the_job() {
        let mut b = Board::default();
        b.apply(&json!({"kind": "start", "mode": "media", "title": "youtube.com/watch?v=x · Música", "message": "Descargando https://x con «Música»", "url": "https://x"}));
        assert_eq!(b.running.as_ref().unwrap().item, "");
        b.apply(&json!({"kind": "error", "message": "El video es privado."}));
        assert_eq!(b.problems[0].title, "youtube.com/watch?v=x · Música");
        b.apply(&json!({"kind": "media_item", "title": "Canción"}));
        assert_eq!(b.running.as_ref().unwrap().item, "Canción");
        b.apply(&json!({"kind": "error", "message": "Otra cosa."}));
        assert_eq!(b.problems[1].title, "Canción");
        // `dlRenderNow`: «{title} · {uploader}», and which one of the list (B13 final, C795)
        b.apply(&json!({"kind": "media_item", "title": "Tema", "uploader": "Canal", "playlist_index": 4, "n_entries": 14}));
        let r = b.running.as_ref().unwrap();
        assert_eq!((r.item.as_str(), r.of), ("Tema · Canal", Some((4, 14))));
    }
}
