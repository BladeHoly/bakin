//! What Imágenes shows (PLAN-1.0 α7 P4; PAR §4.2, §6.1): a [`Photo`] per file (from the index's
//! `library_items`, or the sample library's), the filters as the index takes them
//! ([`PhotoFilters::to_json`] = the web's `libFilters()`), and [`SamplePhotos`]: generated
//! pictures and names for the sample window and the tests, never the user's.

use std::collections::{BTreeMap, HashMap};

use gpui::SharedString;
use serde_json::{json, Value};

use super::Entry;

/// One file of Imágenes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Photo {
    /// `"<collection>|<rel>"`.
    pub id: SharedString,
    pub name: SharedString,
    pub path: SharedString,
    /// `image`, `video` or `other`.
    pub kind: SharedString,
    pub ext: SharedString,
    pub dims: Option<(u32, u32)>,
    pub size: u64,
    /// Seconds.
    pub date: i64,
    pub fav: bool,
    pub tags: Vec<SharedString>,
    pub col: SharedString,
    /// The thumbnail's key in the image cache (images and nothing else).
    pub thumb: Option<SharedString>,
}

impl Photo {
    /// From an index item (`Item::to_json`) and its thumbnail key.
    pub fn from_item(v: &Value, thumb: Option<SharedString>) -> Photo {
        let s = |k: &str| SharedString::from(v.get(k).and_then(Value::as_str).unwrap_or("").to_string());
        let dims = match (v.get("width").and_then(Value::as_u64), v.get("height").and_then(Value::as_u64)) {
            (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as u32, h as u32)),
            _ => None,
        };
        Photo {
            id: s("id"),
            name: s("name"),
            path: s("path"),
            kind: s("kind"),
            ext: s("ext"),
            dims,
            size: v.get("size").and_then(Value::as_u64).unwrap_or(0),
            date: v.get("date").and_then(Value::as_i64).unwrap_or(0),
            fav: v.get("fav").and_then(Value::as_bool).unwrap_or(false),
            tags: v.get("tags").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|t| SharedString::from(t.to_string())).collect(),
            col: s("col"),
            thumb,
        }
    }

    /// «3840×2160», or the extension when the size isn't known (`tileFor`'s badge).
    pub fn size_label(&self) -> SharedString {
        match self.dims {
            Some((w, h)) => format!("{w}×{h}").into(),
            None if !self.ext.is_empty() => self.ext.trim_start_matches('.').to_uppercase().into(),
            None => super::t(kind_label(&self.kind)),
        }
    }

    /// A Wallhaven wallpaper by its name: its id and its size (None: the original).
    pub fn wallhaven(&self) -> Option<(String, Option<bakin_core::wallhaven::Size>)> {
        bakin_core::wallhaven::parse_name(&self.name)
    }

    pub fn is_image(&self) -> bool {
        self.kind.as_ref() == "image"
    }
}

/// `KIND_LABEL`.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "image" => "Imagen",
        "video" => "Video",
        "audio" => "Audio",
        _ => "Archivo",
    }
}

/// The filters of the Imágenes card (Tipo, Fondos, Ordenar) and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct PhotoFilters {
    /// `""` (Todo), `image`, `video`, `other`.
    pub kind: SharedString,
    /// `""`, `landscape`, `portrait`, `square`.
    pub orient: SharedString,
    /// The shorter side at least this (0: any).
    pub min_px: u32,
    pub color: Option<u32>,
    pub sort: SharedString,
}

impl Default for PhotoFilters {
    fn default() -> Self {
        PhotoFilters { kind: SharedString::default(), orient: SharedString::default(), min_px: 0, color: None, sort: "new".into() }
    }
}

impl PhotoFilters {
    /// The «Fondos» filters apply (`wpFiltersShown`): Todo or Fotos.
    pub fn wallpaper_filters(&self) -> bool {
        self.kind.is_empty() || self.kind.as_ref() == "image"
    }

    /// How many filters are on (besides the order).
    pub fn active(&self) -> usize {
        usize::from(!self.kind.is_empty()) + usize::from(self.wallpaper_filters() && !self.orient.is_empty()) + usize::from(self.wallpaper_filters() && self.min_px > 0) + usize::from(self.wallpaper_filters() && self.color.is_some())
    }

    /// `libFilters()` for this place of Imágenes.
    pub fn to_json(&self, entry: &Entry, q: &str, tags: &[SharedString]) -> Value {
        let kinds: Vec<&str> = if self.kind.is_empty() { vec!["image", "video", "other"] } else { vec![self.kind.as_ref()] };
        let mut f = json!({
            "collections": match entry { Entry::Collection(c) => vec![c.to_string()], _ => vec![] },
            "kinds": kinds,
            "favorites": *entry == Entry::View("favorites"),
            "tags": tags.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
            "q": q,
            "sort": self.sort.to_string(),
        });
        if self.wallpaper_filters() {
            f["orient"] = json!(self.orient.to_string());
            f["min_px"] = json!(self.min_px);
            f["color"] = json!(self.color.map(|c| format!("{c:06x}")).unwrap_or_default());
        }
        f
    }
}

/// A monitor as «Poner de fondo» offers it (`wallpaper_monitors`).
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub number: u32,
    pub w: u32,
    pub h: u32,
    pub vertical: bool,
}

impl Monitor {
    pub fn list(v: &Value) -> Vec<Monitor> {
        v.get("monitors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|m| Monitor {
                number: m["number"].as_u64().unwrap_or(1) as u32,
                w: m["w"].as_u64().unwrap_or(0) as u32,
                h: m["h"].as_u64().unwrap_or(0) as u32,
                vertical: m["vertical"].as_bool().unwrap_or(false),
            })
            .collect()
    }
    /// «Monitor 2 · 1080×1920 (vertical)».
    pub fn label(&self) -> SharedString {
        let mut s = bakin_core::i18n::tr_vars("Monitor {number} · {w}×{h}", &[("number", &self.number), ("w", &self.w), ("h", &self.h)]);
        if self.vertical {
            s.push_str(&bakin_core::i18n::tr(" (vertical)"));
        }
        s.into()
    }
}

/// What each monitor shows (`wallpaper_shown`: number → path), as path → the monitors.
pub fn shown_by_path(v: &Value) -> HashMap<String, Vec<u32>> {
    let mut out: HashMap<String, Vec<u32>> = HashMap::new();
    for (n, p) in v.get("shown").and_then(Value::as_object).into_iter().flatten() {
        if let (Ok(n), Some(p)) = (n.parse::<u32>(), p.as_str()) {
            out.entry(p.to_lowercase()).or_default().push(n);
        }
    }
    for v in out.values_mut() {
        v.sort_unstable();
    }
    out
}

// ------------------------------------------------------------------ the sample library

/// The sample window's Imágenes: generated pictures (`sample-N` keys), made-up names and sizes;
/// favourites, tags, deleting, restoring and «Poner de fondo» kept in memory.
pub struct SamplePhotos {
    pub items: Vec<Photo>,
    pub deleted: Vec<(Photo, String)>,
    /// monitor → path
    pub shown: BTreeMap<u32, String>,
    /// path → the Recycle Bin (wallpapers deleted by `wh_delete`)
    pub binned: Vec<Photo>,
}

const SAMPLE_COLORS: [u32; 6] = [0x0066cc, 0x336600, 0xcc3333, 0x424153, 0xffcc33, 0x999999];

impl SamplePhotos {
    pub fn new(n: usize) -> SamplePhotos {
        let sizes = [(3840u32, 2160u32), (1920, 1080), (2560, 1440), (1080, 1920), (3440, 1440), (1200, 1200), (1280, 720)];
        let tags = ["montañas", "noche", "mar"];
        let items = (0..n)
            .map(|i| {
                let (w, h) = sizes[i % sizes.len()];
                let wh = i % 5 == 1;
                let name = if wh { format!("wallhaven-mx{i:04}.jpg") } else { format!("Muestra {:02}.jpg", i + 1) };
                let col = if wh { "photos-wh" } else { "photos-mine" };
                let video = i % 23 == 7;
                Photo {
                    id: format!("{col}|{name}").into(),
                    name: if video { format!("Clip {:02}.mp4", i + 1).into() } else { name.clone().into() },
                    path: format!("D:\\Muestras\\{col}\\{name}").into(),
                    kind: if video { "video" } else { "image" }.into(),
                    ext: if video { "mp4" } else { "jpg" }.into(),
                    dims: (!video).then_some((w, h)),
                    size: 400_000 + 37_000 * i as u64,
                    date: 1_790_000_000 - 3600 * i as i64,
                    fav: i % 9 == 0,
                    tags: if i % 4 == 0 { vec![tags[i % 3].into()] } else { vec![] },
                    col: col.into(),
                    thumb: (!video).then(|| crate::images::sample_key(100 + i)),
                }
            })
            .collect();
        SamplePhotos { items, deleted: Vec::new(), shown: BTreeMap::new(), binned: Vec::new() }
    }

    fn color_of(&self, p: &Photo) -> u32 {
        let k = p.id.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        SAMPLE_COLORS[k % SAMPLE_COLORS.len()]
    }

    /// `library_items` on the sample (the same filters the index takes).
    pub fn list(&self, f: &Value) -> Vec<Photo> {
        let s = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let kinds: Vec<String> = f.get("kinds").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let cols: Vec<String> = f.get("collections").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
        let tags: Vec<String> = f.get("tags").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect();
        let favs = f.get("favorites").and_then(Value::as_bool).unwrap_or(false);
        let q = s("q").to_lowercase();
        let orient = s("orient");
        let min_px = f.get("min_px").and_then(Value::as_u64).unwrap_or(0) as u32;
        let color = s("color");
        let mut out: Vec<Photo> = self
            .items
            .iter()
            .filter(|p| kinds.is_empty() || kinds.iter().any(|k| *k == p.kind.as_ref()))
            .filter(|p| cols.is_empty() || cols.iter().any(|c| *c == p.col.as_ref()))
            .filter(|p| !favs || p.fav)
            .filter(|p| tags.iter().all(|t| p.tags.iter().any(|x| x.to_lowercase() == *t)))
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.tags.iter().any(|t| t.to_lowercase().contains(&q)))
            .filter(|p| {
                if orient.is_empty() && min_px == 0 && color.is_empty() {
                    return true;
                }
                let Some((w, h)) = p.dims else { return false };
                (orient.is_empty() || bakin_core::imageinfo::orientation(w, h) == orient) && w.min(h) >= min_px && (color.is_empty() || format!("{:06x}", self.color_of(p)) == color)
            })
            .cloned()
            .collect();
        match s("sort").as_str() {
            "old" => out.sort_by_key(|p| p.date),
            "name" => out.sort_by_key(|p| p.name.to_lowercase()),
            "size" => out.sort_by_key(|p| std::cmp::Reverse(p.size)),
            _ => out.sort_by_key(|p| std::cmp::Reverse(p.date)),
        }
        out
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        (self.items.len(), self.items.iter().filter(|p| p.fav).count(), self.deleted.len())
    }

    fn ids(p: &Value) -> Vec<String> {
        p.get("ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
    }
    fn paths(p: &Value) -> Vec<String> {
        p.get("paths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
    }

    /// The photo calls, answered in memory like the index and the queue answer them.
    pub fn call(&mut self, method: &str, p: &Value) -> Option<Result<Value, String>> {
        Some(Ok(match method {
            "library_set_favorite" => {
                let (ids, on) = (Self::ids(p), p.get("value").and_then(Value::as_bool).unwrap_or(false));
                let mut n = 0;
                for x in self.items.iter_mut().filter(|x| ids.iter().any(|i| *i == x.id.as_ref())) {
                    x.fav = on;
                    n += 1;
                }
                json!({"ok": true, "changed": n})
            }
            "library_tag" => {
                let ids = Self::ids(p);
                let list = |k: &str| p.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect::<Vec<_>>();
                let (add, remove) = (list("add"), list("remove"));
                for x in self.items.iter_mut().filter(|x| ids.iter().any(|i| *i == x.id.as_ref())) {
                    x.tags.retain(|t| !remove.iter().any(|r| r.to_lowercase() == t.to_lowercase()));
                    for a in &add {
                        if !x.tags.iter().any(|t| t.to_lowercase() == a.to_lowercase()) {
                            x.tags.push(a.clone().into());
                        }
                    }
                }
                json!({"ok": true})
            }
            "library_delete" => {
                let ids = Self::ids(p);
                let (gone, keep): (Vec<Photo>, Vec<Photo>) = std::mem::take(&mut self.items).into_iter().partition(|x| ids.iter().any(|i| *i == x.id.as_ref()));
                self.items = keep;
                let n = gone.len();
                self.deleted.extend(gone.into_iter().map(|g| (g, "2026-11-11T12:00:00Z".to_string())));
                json!({"ok": true, "deleted": n, "failed": [], "message": format!("{n} enviado{} a la Papelera de Windows.", if n == 1 { "" } else { "s" })})
            }
            "library_restore" => {
                let ids = Self::ids(p);
                let (back, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deleted).into_iter().partition(|(x, _)| ids.iter().any(|i| *i == x.id.as_ref()));
                self.deleted = keep;
                let n = back.len();
                self.items.extend(back.into_iter().map(|(x, _)| x));
                json!({"ok": true, "restored": n, "failed": [], "message": format!("{n} restaurado{}.", if n == 1 { "" } else { "s" })})
            }
            "library_forget" => {
                let ids = Self::ids(p);
                self.deleted.retain(|(x, _)| !ids.iter().any(|i| *i == x.id.as_ref()));
                json!({"ok": true})
            }
            "library_deleted" => {
                json!({"items": self.deleted.iter().map(|(x, at)| json!({"id": x.id, "name": x.name, "kind": x.kind, "collection": if x.col.as_ref() == "photos-wh" { "Wallhaven" } else { "Fondos de prueba" }, "size": x.size, "deleted_at": at, "in_recycle_bin": true, "yt_id": ""})).collect::<Vec<_>>()})
            }
            "wh_delete" => {
                let paths = Self::paths(p);
                let (gone, keep): (Vec<Photo>, Vec<Photo>) = std::mem::take(&mut self.items).into_iter().partition(|x| paths.iter().any(|q| *q == x.path.as_ref()));
                self.items = keep;
                let deleted: Vec<String> = gone.iter().map(|g| g.path.to_string()).collect();
                self.binned.extend(gone);
                json!({"ok": !deleted.is_empty(), "deleted": deleted})
            }
            "wh_undo_delete" => {
                let paths = Self::paths(p);
                let (back, keep): (Vec<Photo>, Vec<Photo>) = std::mem::take(&mut self.binned).into_iter().partition(|x| paths.iter().any(|q| *q == x.path.as_ref()));
                self.binned = keep;
                let n = back.len();
                self.items.extend(back);
                json!({"ok": n > 0, "restored": n})
            }
            "wallpaper_monitors" => {
                let m = bakin_core::wallpaper::monitors().unwrap_or_default();
                json!({"monitors": m.iter().map(|m| m.to_json()).collect::<Vec<_>>(), "dry": true, "lock": false})
            }
            "wallpaper_set" => {
                let path = p.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                let all: Vec<u32> = bakin_core::wallpaper::monitors().unwrap_or_default().iter().map(|m| m.number as u32).collect();
                let nums: Vec<u32> = match p.get("number").and_then(Value::as_u64) {
                    Some(n) => vec![n as u32],
                    None => all,
                };
                for n in &nums {
                    self.shown.insert(*n, path.clone());
                }
                json!({"ok": true, "monitors": nums})
            }
            "wallpaper_shown" => json!({"shown": self.shown.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>()}),
            "wallpaper_focus_set" | "library_reveal" | "library_open" => json!({"ok": true}),
            "wallpaper_focus_get" => json!({}),
            "lockscreen_set" => json!({"supported": false, "set": false}),
            "wh_queue" => json!({"ok": true, "queued": p.get("wants").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0), "skipped": 0}),
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_like_the_web_and_the_sample_answers_them() {
        let f = PhotoFilters { kind: "".into(), orient: "portrait".into(), min_px: 1080, color: Some(0x0066cc), sort: "new".into() };
        let j = f.to_json(&Entry::View("favorites"), "x", &["mar".into()]);
        assert_eq!(j["kinds"], json!(["image", "video", "other"]));
        assert_eq!((j["favorites"].as_bool(), j["color"].as_str(), j["min_px"].as_u64()), (Some(true), Some("0066cc"), Some(1080)));
        let v = PhotoFilters { kind: "video".into(), ..f.clone() };
        assert!(v.to_json(&Entry::View("all"), "", &[]).get("orient").is_none(), "«Fondos» only for photos");
        assert_eq!(f.active(), 3);
        let s = SamplePhotos::new(40);
        let all = s.list(&PhotoFilters::default().to_json(&Entry::View("all"), "", &[]));
        assert_eq!(all.len(), 40);
        let vertical = s.list(&PhotoFilters { orient: "portrait".into(), ..PhotoFilters::default() }.to_json(&Entry::View("all"), "", &[]));
        assert!(!vertical.is_empty() && vertical.iter().all(|p| p.dims.is_some_and(|(w, h)| h > w)));
        assert!(all.iter().any(|p| p.wallhaven().is_some()), "some wallpapers by their name");
    }

    #[test]
    fn deleting_many_comes_back_with_one_undo() {
        let mut s = SamplePhotos::new(10);
        let wh: Vec<String> = s.items.iter().filter(|p| p.wallhaven().is_some()).map(|p| p.path.to_string()).collect();
        let photos: Vec<String> = s.items.iter().filter(|p| p.wallhaven().is_none()).take(2).map(|p| p.id.to_string()).collect();
        let r = s.call("wh_delete", &json!({"paths": wh})).unwrap().unwrap();
        assert_eq!(r["deleted"].as_array().unwrap().len(), wh.len());
        s.call("library_delete", &json!({"ids": photos})).unwrap().unwrap();
        assert_eq!(s.items.len(), 10 - wh.len() - 2);
        s.call("wh_undo_delete", &json!({"paths": wh})).unwrap().unwrap();
        s.call("library_restore", &json!({"ids": photos})).unwrap().unwrap();
        assert_eq!(s.items.len(), 10);
        assert_eq!(shown_by_path(&json!({"shown": {"2": "C:\\A.jpg", "1": "c:\\a.jpg"}}))["c:\\a.jpg"], vec![1, 2]);
    }
}
