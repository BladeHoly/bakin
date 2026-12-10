//! `bakin-fake-ytdlp`: yt-dlp's stand-in for tests and the smoke's copy (`BAKIN_FAKE_YTDLP`, only
//! with `BAKIN_HOME`). It reads Bakin's real arguments and answers the way yt-dlp does, with no
//! network: `[bakin-s]` / `[bakin-p]` / `[bakin-d]` lines and a generated WAV where `--output`
//! says, `-J` with a canned video, `--print` with ids. What it does depends on the link:
//!
//! * `…slow…`: 30 s of progress, with a child process of its own (like yt-dlp.exe's two
//!   processes): the ✕ must end both. The child's pid goes to `fake-child.pid` next to the output.
//! * `…bot…`: «Sign in to confirm you're not a bot», exit 1.
//! * `…gone…`: «Video unavailable», exit 1.
//! * `…age…`: the age gate, unless `--cookies` came.
//! * anything else: one song, 1 s of progress (its arguments go to ake-args.txt next to it).

use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1).cloned())
}

fn wav() -> Vec<u8> {
    let (rate, frames) = (8000u32, 8000u32);
    let data = frames * 2;
    let mut v = Vec::new();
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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let url = args.iter().position(|a| a == "--").and_then(|i| args.get(i + 1).cloned()).unwrap_or_default();
    let vid: String = {
        let last = url.rsplit('=').next().unwrap_or("").rsplit('/').next().unwrap_or("");
        let v: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(11).collect();
        if v.is_empty() {
            "fakefakefak".into()
        } else {
            v
        }
    };
    let out = std::io::stdout();
    let mut o = out.lock();
    if args.iter().any(|a| a == "--version") {
        let _ = writeln!(o, "2099.01.01");
        return;
    }
    // ffmpeg's and ffprobe's way (the installer's tests use this program as their stand-in too)
    if args.iter().any(|a| a == "-version") {
        let _ = writeln!(o, "ffmpeg version N-fake Copyright");
        return;
    }
    if args.iter().any(|a| a == "-J") {
        if url.contains("list=") {
            let _ = writeln!(o, r#"{{"title": "Lista de prueba", "uploader": "Bakin", "webpage_url": "{url}", "extractor_key": "YoutubeTab", "entries": [{{"id": "aaaaaaaaaaa", "title": "Uno", "duration": 61, "ie_key": "Youtube"}}, {{"id": "bbbbbbbbbbb", "title": "Dos", "duration": 62, "ie_key": "Youtube"}}]}}"#);
        } else {
            let _ = writeln!(o, r#"{{"id": "{vid}", "title": "Tema de prueba {vid}", "channel": "Bakin (prueba)", "duration": 1, "extractor_key": "Youtube", "webpage_url": "{url}", "categories": ["Music"], "formats": [{{"vcodec": "none", "acodec": "opus", "abr": 160}}, {{"vcodec": "avc1", "acodec": "none", "height": 1080}}]}}"#);
        }
        return;
    }
    if let Some(p) = arg(&args, "--print") {
        for id in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
            let _ = writeln!(o, "{}", if p.contains("ie_key") { format!("Youtube {id}") } else { id.to_string() });
        }
        return;
    }
    let output = arg(&args, "--output").unwrap_or_default();
    // the folder: what comes before the template's first field, up to its last separator
    let pre = output.split("%(").next().unwrap_or("");
    let dir = PathBuf::from(pre.rfind(['\\', '/']).map(|i| &pre[..i]).unwrap_or(pre));
    if url.contains("bot") {
        let _ = writeln!(o, "ERROR: [youtube] {vid}: Sign in to confirm you're not a bot. This helps protect our community.");
        std::process::exit(1);
    }
    if url.contains("gone") {
        let _ = writeln!(o, "ERROR: [youtube] {vid}: Video unavailable");
        std::process::exit(1);
    }
    if url.contains("age") && !args.iter().any(|a| a == "--cookies") {
        let _ = writeln!(o, "ERROR: [youtube] {vid}: Sign in to confirm your age. This video may be inappropriate for some users.");
        std::process::exit(1);
    }
    let title = format!("Tema de prueba {vid}");
    let _ = writeln!(o, r#"[bakin-s]{{"id": "{vid}", "title": "{title}", "uploader": "Bakin (prueba)", "duration": 1, "playlist_index": null, "n_entries": null, "playlist_title": null, "extractor_key": "Generic", "webpage_url": "{url}"}}"#);
    let _ = o.flush();
    let slow = url.contains("slow");
    let mut child = None;
    if slow {
        let _ = std::fs::create_dir_all(&dir);
        // a process of its own, like yt-dlp.exe's second one
        child = std::process::Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().ok();
        if let Some(c) = &child {
            let _ = std::fs::write(dir.join("fake-child.pid"), c.id().to_string());
        }
    }
    let steps = if slow { 120 } else { 4 };
    let total = 16044u64;
    for step in 1..=steps {
        std::thread::sleep(Duration::from_millis(250));
        let _ = writeln!(o, r#"[bakin-p]{{"status": "downloading", "downloaded_bytes": {}, "total_bytes": {total}, "speed": 32000.0, "eta": {}}}"#, total * step / steps, (steps - step) / 4);
        let _ = o.flush();
    }
    let _ = std::fs::create_dir_all(&dir);
    // what Bakin asked for, for the smoke's C121 (the hostile-names guard in the arguments)
    let _ = std::fs::write(dir.join("fake-args.txt"), args.join("\n"));
    let path = dir.join(format!("{title} [{vid}].wav"));
    let _ = std::fs::write(&path, wav());
    if let Some(archive) = arg(&args, "--download-archive") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(archive).unwrap();
        let _ = writeln!(f, "youtube {vid}");
    }
    let fp = path.display().to_string().replace('\\', "\\\\");
    let _ = writeln!(o, r#"[bakin-d]{{"id": "{vid}", "title": "{title}", "filepath": "{fp}", "extractor_key": "Generic"}}"#);
    if let Some(mut c) = child {
        let _ = c.kill();
    }
}
