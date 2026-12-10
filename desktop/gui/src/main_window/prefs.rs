//! The window's remembered state (💾 in PAR): the web keeps it in `localStorage`, the native window
//! in `ui-state.json` through `bakin_core::ui_state::Store` (A12; the app wires it). Same keys as
//! the web without `bakin.`, same values and defaults, so what the user chose in the web app
//! comes along. [`MemoryPrefs`] is for tests and the comparison shots.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{point, px, size, Bounds, Pixels};

/// `bakin.view`: the space it opens on (`music` | `photos`; default `music`).
pub const VIEW: &str = "view";
/// `bakin.tabs`: the extra tabs chosen in «+» (`downloads,convert`; default none).
pub const TABS: &str = "tabs";
/// `bakin.side`: `open` | `collapsed` (default `open`).
pub const SIDE: &str = "side";
/// `bakin.hub`: «Descargar»'s last section (default `catalog`).
pub const HUB: &str = "hub";
/// `bakin.bg.tint`: «Con el color de la portada» (`on` | `off`, default `off`).
pub const BG_TINT: &str = "bg.tint";
/// New in the native window: its place and size, `x,y,w,h` in logical px, `,max` if maximized.
pub const WINDOW: &str = "win.main";

pub trait Prefs {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    /// Write now what waits for its debounce (quitting).
    fn flush(&self) {}
}

#[derive(Default)]
pub struct MemoryPrefs(pub RefCell<HashMap<String, String>>);

impl MemoryPrefs {
    pub fn with(pairs: &[(&str, &str)]) -> Self {
        Self(RefCell::new(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()))
    }
}

impl Prefs for MemoryPrefs {
    fn get(&self, key: &str) -> Option<String> {
        self.0.borrow().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) {
        self.0.borrow_mut().insert(key.to_string(), value.to_string());
    }
}

/// The window's place as stored in [`WINDOW`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub bounds: Bounds<Pixels>,
    pub maximized: bool,
}

impl Placement {
    pub fn encode(&self) -> String {
        let b = self.bounds;
        let r = |p: Pixels| f32::from(p).round() as i64;
        format!(
            "{},{},{},{}{}",
            r(b.origin.x),
            r(b.origin.y),
            r(b.size.width),
            r(b.size.height),
            if self.maximized { ",max" } else { "" }
        )
    }

    /// None for anything malformed or smaller than the window's minimum.
    pub fn decode(s: &str) -> Option<Placement> {
        let mut it = s.split(',');
        let mut n = || it.next()?.trim().parse::<f32>().ok().filter(|v| v.is_finite());
        let (x, y, w, h) = (n()?, n()?, n()?, n()?);
        let maximized = s.ends_with(",max");
        if w < crate::window::MIN_W || h < crate::window::MIN_H || w > 20000.0 || h > 20000.0 {
            return None;
        }
        Some(Placement { bounds: Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) }, maximized })
    }
}

/// The tabs chosen in «+», in the web's order.
pub const EXTRA_TABS: [&str; 2] = ["downloads", "convert"];

pub fn parse_tabs(v: Option<&str>) -> Vec<&'static str> {
    let chosen: Vec<&str> = v.unwrap_or("").split(',').map(str::trim).collect();
    EXTRA_TABS.into_iter().filter(|t| chosen.contains(t)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placement_goes_and_comes_back() {
        let p = Placement { bounds: Bounds { origin: point(px(-1900.), px(40.)), size: size(px(1280.), px(840.)) }, maximized: true };
        assert_eq!(p.encode(), "-1900,40,1280,840,max");
        assert_eq!(Placement::decode(&p.encode()), Some(p));
        assert_eq!(Placement::decode("10,20,1280,840").map(|p| p.maximized), Some(false));
        // under the minimum, broken or absurd: forgotten (the window opens centred)
        for bad in ["10,20,300,840", "a,b,c,d", "1,2,3", "", "0,0,1e9,800", "0,0,NaN,800"] {
            assert_eq!(Placement::decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn tabs_are_the_webs() {
        assert_eq!(parse_tabs(None), Vec::<&str>::new());
        assert_eq!(parse_tabs(Some("convert,downloads,music,x")), vec!["downloads", "convert"]);
    }
}
