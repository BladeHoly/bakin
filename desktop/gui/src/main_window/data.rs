//! What the main window shows, behind two traits: [`Library`] (the sidebar's counts, collections,
//! mixes, playlists and tags: `library_overview` + `music_overview` today) and [`Status`] (the
//! version, the downloads' ring, the update pill). The real ones arrive with the Rust index (α3)
//! and the music core (α4 U1); until then the window runs on [`FakeLibrary`] / [`FakeStatus`]:
//! made-up names and numbers, never the user's.

use std::cell::RefCell;
use std::path::Path;

use gpui::SharedString;
use serde_json::Value;

use super::music_data::{MusicGroup, MusicQuery, MusicTrack, SampleMusic, Stats, SAMPLE_SONGS};

/// `music_overview` (PAR §4.3): what the Música card counts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicOverview {
    pub songs: usize,
    pub favorites: usize,
    pub artists: usize,
    pub albums: usize,
    /// «Más escuchadas»: songs with plays.
    pub played: usize,
    /// «Escuchadas hace poco»: the last ones played, at most `RECENT_MAX` (QA C1020).
    pub recent: usize,
    pub never: usize,
    pub deleted: usize,
    /// Songs still to play in the queue (`count - pos`).
    pub queue_left: usize,
}

/// `library_overview` (PAR §4.2): the Imágenes card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhotoOverview {
    pub all: usize,
    pub favorites: usize,
    pub deleted: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionKind {
    /// A folder the user added: it has a ✕ («Quitar de la biblioteca»).
    Folder,
    /// One Bakin made (downloads, Wallhaven): no ✕.
    Bakin,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: SharedString,
    pub name: SharedString,
    pub path: SharedString,
    pub count: usize,
    pub exists: bool,
    /// Shown in Música's Carpetas (a music folder).
    pub music: bool,
    /// Shown in Imágenes' Carpetas: not a music folder, or one the user added from Imágenes
    /// (QA C970). A folder can be in both.
    pub photos: bool,
    pub kind: CollectionKind,
    /// A thumbnail key for its picture, or the folder icon.
    pub cover: Option<SharedString>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mix {
    pub id: SharedString,
    pub name: SharedString,
    pub count: usize,
    pub desc: SharedString,
    /// A radio the user made («Radio desde este tema»): it has a ✕ («Quitar de Mixes»).
    pub saved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub id: SharedString,
    pub name: SharedString,
    pub count: usize,
    pub smart: bool,
    /// Its mirror folder («Espejo ✓»), or empty.
    pub mirror: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub name: SharedString,
    pub count: usize,
}

/// The library as the sidebar sees it.
pub trait Library {
    fn music(&self) -> MusicOverview;
    fn photos(&self) -> PhotoOverview;
    fn collections(&self) -> Vec<Collection>;
    fn mixes(&self) -> Vec<Mix>;
    fn playlists(&self) -> Vec<Playlist>;
    fn tags(&self) -> Vec<Tag>;
    /// `library_add_folder`: the new collection's id. `photos`: added from Imágenes (it shows
    /// there whole even if it's a music folder too), else from Música (QA C970).
    fn add_folder(&self, path: &Path, photos: bool) -> Result<SharedString, String>;
    /// `library_remove_folder`: forgets the folder; its files are never touched.
    fn remove_folder(&self, id: &str) -> Result<(), String>;

    // ---- Música (α4 U5–U10)

    /// The songs of a list, in its order (`library_items` with `filters.music`, whole).
    fn music_list(&self, _q: &MusicQuery) -> Vec<MusicTrack> {
        vec![]
    }
    /// Artistas / Álbumes (`music_groups(by, filters)`).
    fn music_groups(&self, _by: &str, _q: &MusicQuery) -> Vec<MusicGroup> {
        vec![]
    }
    /// Estadísticas (`music_stats(span)`).
    fn music_stats(&self, _span: &str) -> Stats {
        Stats::default()
    }
    /// An action, by the engine's method name and params (see `music_data`).
    fn music_call(&self, method: &str, _params: Value) -> Result<Value, String> {
        Err(super::music_data::engine_unavailable(method))
    }
    /// A song's cover key (the image cache's), whatever list it's in: the queue and the player
    /// bar draw it even when the list shown doesn't have the song (QA C922, C923).
    fn music_cover(&self, _id: &str, _path: &str) -> Option<SharedString> {
        None
    }
    /// Something changed the library: the sidebar's numbers are read again.
    fn changed(&self) {}
    /// This binary can queue `method` («Volver a bajar», «Mejorar calidad»): only with a download
    /// queue of its own (the shell's, α5/α6); otherwise those stay disabled with their reason.
    fn queues(&self, _method: &str) -> bool {
        false
    }

    // ---- Imágenes (α7 P4–P6)

    /// The files of Imágenes for these filters (`library_items`, whole: the grid is virtual).
    fn photo_list(&self, _filters: &Value) -> Vec<super::photo_data::Photo> {
        vec![]
    }
    /// A photo's action (`library_*`, `wallpaper_*`, `wh_delete` / `wh_undo_delete` / `wh_queue`).
    fn photo_call(&self, method: &str, params: Value) -> Result<Value, String> {
        self.music_call(method, params)
    }
    /// Called (on any thread) when the library's folders changed on the disk: a file deleted or
    /// copied in from outside Bakin (the index's watcher).
    fn on_disk_change(&self, _f: Box<dyn Fn() + Send + Sync>) {}
}

/// A song of «Eliminadas» (`library_deleted`'s item).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trashed {
    pub id: SharedString,
    pub name: SharedString,
    /// «{collection} · {when} · {size}» and « · ya no está en la Papelera de Windows».
    pub meta: SharedString,
    pub in_bin: bool,
    /// It came from YouTube: «Volver a bajar».
    pub yt: bool,
}

/// The downloads' ring (`#tb-progress`).
#[derive(Clone, Debug, PartialEq)]
pub struct Downloads {
    /// 0–1 of the job running; None without a total.
    pub done: Option<f32>,
    /// Downloads left, the running one included.
    pub left: usize,
    pub paused: Option<SharedString>,
}

/// What the top bar shows besides the library.
pub trait Status {
    /// «v…» next to the brand.
    fn version(&self) -> SharedString;
    /// None: nothing runs and nothing waits (the ring is hidden).
    fn downloads(&self) -> Option<Downloads>;
    /// «Actualizar a {version}», when there is one.
    fn update(&self) -> Option<SharedString>;
}

// ------------------------------------------------------------------ the fakes

/// Sample data (generated names, made-up numbers), the same the web reference page showed
/// before B3 removed the web app.
pub struct FakeLibrary {
    collections: RefCell<Vec<Collection>>,
    next: RefCell<usize>,
    /// The sample songs (generated: `music_data::sample_song`), built on first use.
    music: RefCell<Option<SampleMusic>>,
    songs: usize,
    /// (overview, playlists) until something changes: the window asks every frame, and counting
    /// 5214 sample songs each time made the sample's frames slower than the real library's.
    counts: RefCell<Option<(MusicOverview, Vec<Playlist>)>>,
    /// Imágenes' sample (generated pictures), built on first use.
    photos: RefCell<Option<super::photo_data::SamplePhotos>>,
}

impl FakeLibrary {
    /// A sample library with `n` songs (the default has [`SAMPLE_SONGS`]).
    pub fn with_songs(n: usize) -> FakeLibrary {
        FakeLibrary { songs: n, ..FakeLibrary::default() }
    }
    fn counts(&self) -> (MusicOverview, Vec<Playlist>) {
        if let Some(c) = self.counts.borrow().clone() {
            return c;
        }
        let c = (self.with_music(|m| m.overview()), self.count_playlists());
        *self.counts.borrow_mut() = Some(c.clone());
        c
    }
    fn count_playlists(&self) -> Vec<Playlist> {
        let lists = self.with_music(|m| m.playlists.clone());
        lists
            .iter()
            .map(|p| {
                let count = self.with_music(|m| m.list(&MusicQuery { view: "playlist".into(), value: p.0.clone().into(), ..MusicQuery::default() }).len());
                let mirror = self.with_music(|m| m.mirrors.get(&p.0).cloned().unwrap_or_default());
                Playlist { id: p.0.clone().into(), name: p.1.clone().into(), count, smart: p.2 == "smart", mirror: mirror.into() }
            })
            .collect()
    }
    fn with_music<R>(&self, f: impl FnOnce(&mut SampleMusic) -> R) -> R {
        let mut m = self.music.borrow_mut();
        f(m.get_or_insert_with(|| SampleMusic::new(self.songs)))
    }
}

impl Default for FakeLibrary {
    fn default() -> Self {
        let c = |id: &str, name: &str, path: &str, count, music, kind, cover: Option<usize>| Collection {
            id: id.to_string().into(),
            name: name.to_string().into(),
            path: path.to_string().into(),
            count,
            exists: true,
            music,
            photos: !music,
            kind,
            cover: cover.map(crate::images::sample_key),
        };
        FakeLibrary {
            collections: RefCell::new(vec![
                c("music-main", "Música", r"D:\Muestras\Música", 4870, true, CollectionKind::Folder, Some(21)),
                c("music-dl", "Descargas de Bakin", r"D:\Muestras\Bakin\Música", 344, true, CollectionKind::Bakin, None),
                c("photos-wh", "Wallhaven", r"D:\Muestras\Bakin\Wallhaven", 212, false, CollectionKind::Bakin, Some(12)),
                c("photos-mine", "Fondos de prueba", r"D:\Muestras\Fondos", 48, false, CollectionKind::Folder, None),
            ]),
            next: RefCell::new(0),
            music: RefCell::new(None),
            songs: SAMPLE_SONGS,
            counts: RefCell::new(None),
            photos: RefCell::new(None),
        }
    }
}

impl FakeLibrary {
    fn with_photos<R>(&self, f: impl FnOnce(&mut super::photo_data::SamplePhotos) -> R) -> R {
        let mut p = self.photos.borrow_mut();
        f(p.get_or_insert_with(|| super::photo_data::SamplePhotos::new(SAMPLE_PHOTOS)))
    }
}

/// The sample's Imágenes (the sidebar's «Todo»).
pub const SAMPLE_PHOTOS: usize = 260;

impl Library for FakeLibrary {
    fn music(&self) -> MusicOverview {
        self.counts().0
    }
    fn photos(&self) -> PhotoOverview {
        let (all, favorites, deleted) = self.with_photos(|p| p.counts());
        PhotoOverview { all, favorites, deleted }
    }
    fn photo_list(&self, filters: &Value) -> Vec<super::photo_data::Photo> {
        self.with_photos(|p| p.list(filters))
    }
    fn photo_call(&self, method: &str, params: Value) -> Result<Value, String> {
        match self.with_photos(|p| p.call(method, &params)) {
            Some(r) => r,
            None => self.music_call(method, params),
        }
    }
    fn collections(&self) -> Vec<Collection> {
        self.collections.borrow().clone()
    }
    fn mixes(&self) -> Vec<Mix> {
        self.with_music(|m| m.mix_list())
    }
    fn playlists(&self) -> Vec<Playlist> {
        self.counts().1
    }
    fn music_list(&self, q: &MusicQuery) -> Vec<MusicTrack> {
        self.with_music(|m| m.list(q))
    }
    fn music_groups(&self, by: &str, q: &MusicQuery) -> Vec<MusicGroup> {
        self.with_music(|m| m.groups(by, q))
    }
    fn music_stats(&self, span: &str) -> Stats {
        self.with_music(|m| m.stats(span))
    }
    fn music_cover(&self, id: &str, _path: &str) -> Option<SharedString> {
        super::music_data::SampleMusic::cover_of(id)
    }
    fn music_call(&self, method: &str, params: Value) -> Result<Value, String> {
        if !matches!(method, "music_mirror_poll" | "library_deleted" | "music_playlist_get" | "music_rules_preview" | "music_dupes" | "music_clean_preview") {
            *self.counts.borrow_mut() = None;
        }
        self.with_music(|m| m.call(method, &params))
    }
    fn changed(&self) {
        *self.counts.borrow_mut() = None;
    }
    fn tags(&self) -> Vec<Tag> {
        vec![Tag { name: "montañas".into(), count: 21 }, Tag { name: "noche".into(), count: 9 }, Tag { name: "mar".into(), count: 6 }]
    }
    fn add_folder(&self, path: &Path, photos: bool) -> Result<SharedString, String> {
        let mut n = self.next.borrow_mut();
        *n += 1;
        let id: SharedString = format!("added-{n}").into();
        let name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
        self.collections.borrow_mut().push(Collection {
            id: id.clone(),
            name: name.into(),
            path: path.display().to_string().into(),
            count: 0,
            exists: true,
            music: !photos,
            photos,
            kind: CollectionKind::Folder,
            cover: None,
        });
        Ok(id)
    }
    fn remove_folder(&self, id: &str) -> Result<(), String> {
        let mut c = self.collections.borrow_mut();
        let before = c.len();
        c.retain(|x| !(x.id.as_ref() == id && x.kind == CollectionKind::Folder));
        if c.len() == before {
            return Err("No es una carpeta agregada".into());
        }
        Ok(())
    }
}

/// No downloads, no update: the window as it opens on a quiet day.
#[derive(Default)]
pub struct FakeStatus {
    pub downloads: RefCell<Option<Downloads>>,
    pub update: RefCell<Option<SharedString>>,
}

impl Status for FakeStatus {
    fn version(&self) -> SharedString {
        "v0.25.0".into()
    }
    fn downloads(&self) -> Option<Downloads> {
        self.downloads.borrow().clone()
    }
    fn update(&self) -> Option<SharedString> {
        self.update.borrow().clone()
    }
}
