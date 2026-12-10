//! Made-up content for the gallery, the tests and the comparison with the web: no song, cover or
//! photo of the user. Pictures are the generated thumbnails (`images::sample_key`).

use gpui::SharedString;

/// A song as a row shows it (what `rowFor` reads from a library item).
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub id: u64,
    pub title: SharedString,
    /// The file's name: shown under the title only when there's a title but no artist (C111).
    pub file: SharedString,
    pub artist: SharedString,
    pub album: SharedString,
    /// «hoy», «ayer», «hace 3 días» or a date (the web's `fmtAdded`, done by the owner).
    pub added: SharedString,
    pub duration: f32,
    /// «FLAC · 912 kbps», «MP3 · 128 kbps».
    pub format: SharedString,
    pub low_quality: bool,
    pub lossless: bool,
    pub fav: bool,
    /// The thumbnail's key (generated); `None` draws the note icon.
    pub cover: Option<SharedString>,
}

const TITLES: &[&str] = &[
    "Luces de la avenida",
    "Marea baja",
    "Un verano en Quilmes",
    "Ruido blanco",
    "Las cosas que no dijimos",
    "Kilómetro cero",
    "Canción para nadie",
    "Viento norte",
];
const ARTISTS: &[&str] = &["Los Faroles", "Clara Ríos", "Banda Sintética", "", "Orquesta del Sur", "Mateo Vidal", "Clara Ríos", "Los Faroles"];
const ALBUMS: &[&str] = &["Noches largas", "Costa", "Postales", "Estática", "Antes del alba", "Ruta 3", "Costa", "Noches largas"];
const ADDED: &[&str] = &["hoy", "ayer", "hace 3 días", "12 oct 2026", "hace 5 días", "2 sept 2026", "hoy", "28 ago 2026"];
const DURATIONS: &[f32] = &[214.0, 187.0, 263.0, 95.0, 301.0, 242.0, 178.0, 225.0];
const FORMATS: &[(&str, bool, bool)] = &[
    ("FLAC · 912 kbps", false, true),
    ("OPUS · 160 kbps", false, false),
    ("MP3 · 128 kbps", true, false),
    ("M4A · 256 kbps", false, false),
    ("MP3 · 96 kbps", true, false),
    ("OPUS · 251 kbps", false, false),
    ("FLAC · 1011 kbps", false, true),
    ("M4A · 129 kbps", false, false),
];

/// The `n`-th sample song (they repeat every 8 with another id).
pub fn song(n: usize) -> Song {
    let i = n % TITLES.len();
    let (format, low, lossless) = FORMATS[i];
    Song {
        id: n as u64 + 1,
        title: TITLES[i].into(),
        file: format!("{}.{}", TITLES[i].to_lowercase().replace(' ', "-"), if lossless { "flac" } else { "mp3" }).into(),
        artist: ARTISTS[i].into(),
        album: ALBUMS[i].into(),
        added: ADDED[i].into(),
        duration: DURATIONS[i],
        format: format.into(),
        low_quality: low,
        lossless,
        fav: i.is_multiple_of(3),
        cover: (i != 5).then(|| crate::images::sample_key(i)),
    }
}

/// Synced lyrics: (seconds, line). An empty line is a pause («♪»).
pub fn lyrics() -> Vec<(f32, SharedString)> {
    [
        (8.0, "Las luces de la avenida"),
        (12.5, "se apagan una por una"),
        (17.0, "y yo sigo caminando"),
        (21.0, ""),
        (25.0, "con la ciudad a oscuras"),
        (29.5, "buscando lo que dijimos"),
        (34.0, "antes de que salga el sol"),
        (38.5, "las luces de la avenida"),
        (43.0, "son todo lo que quedó"),
    ]
    .into_iter()
    .map(|(t, s)| (t, s.into()))
    .collect()
}

/// The 29 colours of Wallhaven's palette (`WP_PALETTE` in `app.js`), as 0xRRGGBB.
pub const PALETTE: [u32; 29] = [
    0x660000, 0x990000, 0xcc0000, 0xcc3333, 0xea4c88, 0x993399, 0x663399, 0x333399, 0x0066cc, 0x0099cc, 0x66cccc,
    0x77cc33, 0x669900, 0x336600, 0x666600, 0x999900, 0xcccc33, 0xffff00, 0xffcc33, 0xff9900, 0xff6600, 0xcc6633,
    0x996633, 0x663300, 0x000000, 0x999999, 0xcccccc, 0xffffff, 0x424153,
];

/// The LAN sample: a private address and a made-up 12-character code.
pub const LAN_URL: &str = "http://192.168.0.24:4533";
pub const LAN_CODE: &str = "kd7q-m2xp-9fwa";
