//! Apariencia (PLAN-1.0 α7 P8): how see-through the window is and what its glass looks like,
//! built only from glass-midas' tokens (`--gm-tint-*`, `--gm-blur-*`, `--gm-thickness-*`,
//! `--gm-saturation-*`). Nothing here compiles or allocates on the GPU when a control moves: the
//! window's background is a DWM accent, the frost is the backdrop's pre-blurred copy (built once
//! per change, off the UI thread), and the surfaces read a few numbers per frame.
//!
//! Presets (the user, 2026-12-07: «presets más claros», each a whole bundle; QA C980–C999):
//! * **Bakin Original**: the web 0.24 look, exactly (opaque window, Bakin's lights, glass-midas'
//!   refraction tier). The default of a new install and of a Bakin that never chose.
//! * **Cristal**: the desktop through the window, blurred and frosted by Windows (acrylic), under
//!   Bakin's glass.
//! * **Transparente**: clear glass: the desktop lightly blurred, a white tint.
//! * **Vívido**: Bakin Original with livelier colours through thicker glass.
//! * **Sobrio**: opaque, solid glass: no frost, the lightest on the GPU.
//! * **Noche / OLED**: pure black, minimal glass (frosted, no rim light, thin).
//! * **Personalizado**: each part on its own; it starts from the preset that was on.
//!
//! Old saved choices (Vidrio, Cristal, Sobrio, and a «Personalizado» equal to one of them) map to
//! the new presets once ([`migrate`]). In game mode the window is always Sobrio (OPT B3), whatever
//! was chosen; the choice comes back when the game goes.

use gpui::{App, Global, WindowBackgroundAppearance};

use crate::backdrop::Frost;
use crate::components::Material;
use crate::tokens;
use crate::window::SystemBackdrop;

/// `ui-state.json` keys (native only; `bg.tint` is the web's own).
pub const PREF_PRESET: &str = "look.preset";
pub const PREF_WINDOW: &str = "look.window";
pub const PREF_AMOUNT: &str = "look.amount";
pub const PREF_GLASS: &str = "look.glass";
pub const PREF_BLUR: &str = "look.blur";
pub const PREF_THICKNESS: &str = "look.thickness";
pub const PREF_TINT: &str = "look.tint";
pub const PREF_SATURATION: &str = "look.saturation";
pub const PREF_GROUND: &str = "look.ground";
/// «Refractar el escritorio»: `on` only after the user turned it on (never by a preset).
pub const PREF_REFRACT: &str = "look.refract";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Original,
    Cristal,
    Transparente,
    Vivido,
    Sobrio,
    Noche,
    Custom,
}

impl Preset {
    pub const ALL: [Preset; 7] = [Preset::Original, Preset::Cristal, Preset::Transparente, Preset::Vivido, Preset::Sobrio, Preset::Noche, Preset::Custom];
    /// What a Bakin draws when nothing is saved: the web 0.24 look.
    pub const DEFAULT: Preset = Preset::Original;
    /// The user's decision (2026-12-07, replaces D1's Cristal): a new install starts on Bakin
    /// Original ([`first_preset`]).
    pub const NEW_INSTALL: Preset = Preset::Original;
    pub fn key(self) -> &'static str {
        match self {
            Preset::Original => "original",
            Preset::Cristal => "cristal",
            Preset::Transparente => "transparente",
            Preset::Vivido => "vivido",
            Preset::Sobrio => "sobrio",
            Preset::Noche => "noche",
            Preset::Custom => "custom",
        }
    }
    /// A saved key, the old ones too («vidrio» was the 0.24 look: Bakin Original now).
    pub fn parse(v: &str) -> Option<Preset> {
        match v {
            "vidrio" => Some(Preset::Original),
            _ => Preset::ALL.into_iter().find(|p| p.key() == v),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Preset::Original => "Bakin Original",
            Preset::Cristal => "Cristal",
            Preset::Transparente => "Transparente",
            Preset::Vivido => "Vívido",
            Preset::Sobrio => "Sobrio",
            Preset::Noche => "Noche / OLED",
            Preset::Custom => "Personalizado",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Preset::Original => "Como siempre: el fondo de Bakin bajo un vidrio esmerilado.",
            Preset::Cristal => "Se ve el escritorio detrás, desenfocado, bajo el vidrio esmerilado.",
            Preset::Transparente => "Vidrio claro: el escritorio detrás, apenas desenfocado.",
            Preset::Vivido => "El de siempre con colores más vivos y un vidrio más grueso.",
            Preset::Sobrio => "Opaca y sin vidrio: la más liviana.",
            Preset::Noche => "Negro puro y un vidrio mínimo: para pantallas OLED y de noche.",
            Preset::Custom => "Elige cada parte. Empieza del estilo que tenías.",
        }
    }
}

/// The window itself (Personalizado › «Ventana»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowFill {
    Opaque,
    /// The desktop as it is.
    Transparent,
    /// The desktop lightly blurred.
    Soft,
    /// The desktop blurred and frosted (acrylic).
    Blurred,
}

impl WindowFill {
    pub const ALL: [WindowFill; 4] = [WindowFill::Opaque, WindowFill::Transparent, WindowFill::Soft, WindowFill::Blurred];
    pub fn key(self) -> &'static str {
        match self {
            WindowFill::Opaque => "opaque",
            WindowFill::Transparent => "transparent",
            WindowFill::Soft => "soft",
            WindowFill::Blurred => "blurred",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            WindowFill::Opaque => "Opaca",
            WindowFill::Transparent => "Transparente",
            WindowFill::Soft => "Desenfoque suave",
            WindowFill::Blurred => "Desenfocada",
        }
    }
    /// What Windows draws behind it.
    pub fn backdrop(self) -> SystemBackdrop {
        match self {
            WindowFill::Opaque => SystemBackdrop::None,
            WindowFill::Transparent => SystemBackdrop::Clear,
            WindowFill::Soft => SystemBackdrop::Soft,
            WindowFill::Blurred => SystemBackdrop::Acrylic,
        }
    }
}

/// glass-midas' levels: `solid` / frost / refraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glass {
    Solid,
    Frost,
    Refraction,
}

impl Glass {
    pub const ALL: [Glass; 3] = [Glass::Solid, Glass::Frost, Glass::Refraction];
    pub fn key(self) -> &'static str {
        match self {
            Glass::Solid => "solid",
            Glass::Frost => "frost",
            Glass::Refraction => "refraction",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Glass::Solid => "Sólido",
            Glass::Frost => "Esmerilado",
            Glass::Refraction => "Refracción",
        }
    }
}

/// sm / md / lg (blur) and thin / md / thick (thickness).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Mid,
    High,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Low, Level::Mid, Level::High];
    pub fn key(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Mid => "mid",
            Level::High => "high",
        }
    }
}

/// Bakin's own background: the web's four soft lights, or pure black (Noche / OLED).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Lights,
    Black,
}

impl Ground {
    pub const ALL: [Ground; 2] = [Ground::Lights, Ground::Black];
    pub fn key(self) -> &'static str {
        match self {
            Ground::Lights => "lights",
            Ground::Black => "black",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Ground::Lights => "Luces de Bakin",
            Ground::Black => "Negro",
        }
    }
}

/// The look, as chosen (or a preset's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub preset: Preset,
    pub window: WindowFill,
    /// How see-through the window is, 0–100 % (an opaque window ignores it).
    pub amount: u8,
    pub glass: Glass,
    pub blur: Level,
    pub thickness: Level,
    /// `--gm-tint-light` instead of `--gm-tint-dark`.
    pub light: bool,
    /// `--gm-saturation-lg` instead of `-md`.
    pub vivid: bool,
    pub ground: Ground,
}

impl Default for Look {
    fn default() -> Self {
        Look::preset(Preset::DEFAULT)
    }
}

/// Above this, text over the desktop gets hard to read: Apariencia says so (it doesn't forbid).
pub const AMOUNT_WARN: u8 = 70;

impl Look {
    /// A preset's values («Personalizado» alone starts from Bakin Original's; picking it in
    /// Apariencia starts from the preset that was on, `MainWindow::set_preset`).
    pub fn preset(p: Preset) -> Look {
        // the web 0.24: opaque, Bakin's lights, glass-midas' refraction tier, blur lg, saturation md
        let base = Look {
            preset: p,
            window: WindowFill::Opaque,
            amount: 0,
            glass: Glass::Refraction,
            blur: Level::High,
            thickness: Level::Mid,
            light: false,
            vivid: false,
            ground: Ground::Lights,
        };
        match p {
            Preset::Original | Preset::Custom => base,
            Preset::Cristal => Look { window: WindowFill::Blurred, amount: 75, ..base },
            Preset::Transparente => Look { window: WindowFill::Soft, amount: 80, blur: Level::Low, thickness: Level::Low, light: true, ..base },
            Preset::Vivido => Look { vivid: true, thickness: Level::High, ..base },
            Preset::Sobrio => Look { glass: Glass::Solid, ..base },
            Preset::Noche => Look { glass: Glass::Frost, blur: Level::Low, thickness: Level::Low, ground: Ground::Black, ..base },
        }
    }

    /// The same look whatever its name (two looks that draw the same are the same).
    fn drawn(&self) -> Look {
        let mut l = Look { preset: Preset::Custom, ..*self };
        if l.window == WindowFill::Opaque || l.amount == 0 {
            l.window = WindowFill::Opaque;
            l.amount = 0;
        }
        l
    }

    /// The named preset that draws exactly this, if one does.
    pub fn matching_preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().filter(|p| *p != Preset::Custom).find(|p| Look::preset(*p).drawn() == self.drawn())
    }

    /// From `ui-state.json`: a preset gives its values; «Personalizado» reads each part (a part
    /// missing or unknown takes Bakin Original's).
    pub fn from_prefs(get: impl Fn(&str) -> Option<String>) -> Look {
        let preset = get(PREF_PRESET).and_then(|v| Preset::parse(&v)).unwrap_or(Preset::DEFAULT);
        let mut l = Look::preset(preset);
        if preset != Preset::Custom {
            return l;
        }
        let pick = |k: &str| get(k).unwrap_or_default();
        if let Some(w) = WindowFill::ALL.into_iter().find(|w| w.key() == pick(PREF_WINDOW)) {
            l.window = w;
        }
        if let Ok(a) = pick(PREF_AMOUNT).parse::<u8>() {
            l.amount = a.min(100);
        }
        if let Some(g) = Glass::ALL.into_iter().find(|g| g.key() == pick(PREF_GLASS)) {
            l.glass = g;
        }
        if let Some(b) = Level::ALL.into_iter().find(|b| b.key() == pick(PREF_BLUR)) {
            l.blur = b;
        }
        if let Some(t) = Level::ALL.into_iter().find(|t| t.key() == pick(PREF_THICKNESS)) {
            l.thickness = t;
        }
        if let Some(g) = Ground::ALL.into_iter().find(|g| g.key() == pick(PREF_GROUND)) {
            l.ground = g;
        }
        l.light = pick(PREF_TINT) == "light";
        l.vivid = pick(PREF_SATURATION) == "lg";
        l
    }

    /// What to write in `ui-state.json` (every part, so «Personalizado» opens where it was).
    pub fn to_prefs(&self) -> Vec<(&'static str, String)> {
        vec![
            (PREF_PRESET, self.preset.key().into()),
            (PREF_WINDOW, self.window.key().into()),
            (PREF_AMOUNT, self.amount.to_string()),
            (PREF_GLASS, self.glass.key().into()),
            (PREF_BLUR, self.blur.key().into()),
            (PREF_THICKNESS, self.thickness.key().into()),
            (PREF_TINT, if self.light { "light" } else { "dark" }.into()),
            (PREF_SATURATION, if self.vivid { "lg" } else { "md" }.into()),
            (PREF_GROUND, self.ground.key().into()),
        ]
    }

    /// What is drawn now: in game mode always Sobrio (the choice stays saved).
    pub fn effective(&self, game_mode: bool) -> Look {
        if game_mode {
            Look::preset(Preset::Sobrio)
        } else {
            *self
        }
    }

    /// Whether the desktop shows through the window.
    pub fn see_through(&self) -> bool {
        self.window != WindowFill::Opaque && self.amount > 0
    }

    /// How GPUI clears the window: transparent whenever the desktop shows through.
    pub fn appearance(&self) -> WindowBackgroundAppearance {
        if self.see_through() {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }

    /// What Windows draws behind the window ([`crate::window::set_system_backdrop`]).
    pub fn system_backdrop(&self) -> SystemBackdrop {
        if self.see_through() {
            self.window.backdrop()
        } else {
            SystemBackdrop::None
        }
    }

    /// How much of Bakin's own background (and the frost) is painted: 1 opaque, less lets the
    /// desktop through.
    pub fn fill_alpha(&self) -> f32 {
        if self.window == WindowFill::Opaque {
            1.0
        } else {
            1.0 - self.amount.min(100) as f32 / 100.0
        }
    }

    /// The window's base colour under the background (`--c-base`, or black for Noche / OLED).
    pub fn base(&self) -> u32 {
        match self.ground {
            Ground::Lights => tokens::C_BASE,
            Ground::Black => 0x000000ff,
        }
    }

    /// The surfaces' material.
    pub fn material(&self) -> Material {
        match self.glass {
            Glass::Solid => Material::Solid,
            Glass::Frost | Glass::Refraction => Material::Frost,
        }
    }

    /// The glass' tint (`--gm-tint-solid` / `-dark` / `-light`).
    pub fn tint(&self) -> u32 {
        match (self.glass, self.light) {
            (Glass::Solid, _) => tokens::GM_TINT_SOLID,
            (_, true) => tokens::GM_TINT_LIGHT,
            (_, false) => tokens::GM_TINT_DARK,
        }
    }

    /// `--gm-blur-*` and `--gm-saturation-*`: how the frost is built.
    pub fn frost(&self) -> Frost {
        Frost {
            blur: match self.blur {
                Level::Low => tokens::GM_BLUR_SM,
                Level::Mid => tokens::GM_BLUR_MD,
                Level::High => tokens::GM_BLUR_LG,
            },
            saturation: if self.vivid { tokens::GM_SATURATION_LG } else { tokens::GM_SATURATION_MD },
        }
    }

    /// `--gm-thickness-*`: how far the glass stands off what's under it (the lift's blur).
    pub fn thickness_px(&self) -> f32 {
        match self.thickness {
            Level::Low => tokens::GM_THICKNESS_THIN,
            Level::Mid => tokens::GM_THICKNESS_MD,
            Level::High => tokens::GM_THICKNESS_THICK,
        }
    }

    /// glass-midas' refraction tier: the rim light (`components::glass`). «Esmerilado» is the
    /// blur tier (frost without it).
    pub fn refraction(&self) -> bool {
        self.glass == Glass::Refraction
    }

    /// A warning for what the user picked (never a refusal).
    pub fn warning(&self) -> Option<&'static str> {
        (self.window != WindowFill::Opaque && self.amount >= AMOUNT_WARN)
            .then_some("Muy transparente: con algo claro detrás, el texto puede costar leerse.")
    }
}

/// The look the old presets (before 2026-12-07) drew, to recognise a «Personalizado» that was
/// one of them: Vidrio, Cristal, Sobrio.
fn old_presets() -> [(Look, Preset); 3] {
    let vidrio = Look::preset(Preset::Original);
    [
        (vidrio, Preset::Original),
        (Look { window: WindowFill::Blurred, amount: 35, ..vidrio }, Preset::Cristal),
        (Look { glass: Glass::Solid, ..vidrio }, Preset::Sobrio),
    ]
}

/// What to rewrite in `ui-state.json` for a choice saved before the presets changed (QA C982):
/// «vidrio» → «original»; a «Personalizado» that draws exactly an old preset → its new one. The
/// user's other choices (any other «Personalizado», a new key) stay as they are. None: nothing to
/// change. Run once at start, before the look is read.
pub fn migrate(get: impl Fn(&str) -> Option<String>) -> Option<Preset> {
    let saved = get(PREF_PRESET)?;
    match saved.as_str() {
        "vidrio" => Some(Preset::Original),
        "custom" => {
            // the old «Personalizado» had no `look.ground`: it was always the lights
            if get(PREF_GROUND).is_some() {
                return None;
            }
            let l = Look::from_prefs(&get).drawn();
            old_presets().into_iter().find(|(old, _)| old.drawn() == l).map(|(_, p)| p)
        }
        _ => None,
    }
}

/// The preset to save when none is saved yet: Bakin Original for everyone (the user,
/// 2026-12-07: it replaces D1's Cristal for new installs; a Bakin used before drew the same, so
/// nothing changes for it); a test copy keeps a fixed one (`test_wish`: `BAKIN_TEST_PRESET`, else
/// Bakin Original) so its captures never depend on the desktop behind it. Saved once.
pub fn first_preset(_fresh: bool, test_copy: bool, test_wish: Option<&str>) -> Preset {
    if test_copy {
        test_wish.and_then(Preset::parse).unwrap_or(Preset::DEFAULT)
    } else {
        Preset::NEW_INSTALL
    }
}

/// The look every window draws with now (set by the main window; none in the galleries and the
/// kit's comparisons, which keep glass-midas' defaults).
pub struct Current(pub Look);
impl Global for Current {}

/// The look in effect, if the app set one.
pub fn current(cx: &App) -> Option<Look> {
    cx.try_global::<Current>().map(|c| c.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn prefs(l: &Look) -> HashMap<&'static str, String> {
        l.to_prefs().into_iter().collect()
    }

    /// C980: each preset is the bundle it says, and switching changes the window's background.
    #[test]
    fn each_preset_is_its_bundle() {
        let o = Look::preset(Preset::Original);
        // the web 0.24: opaque, the lights, refraction tier, blur lg, saturation md, dark tint
        assert_eq!((o.window, o.glass, o.blur, o.thickness, o.light, o.vivid, o.ground), (WindowFill::Opaque, Glass::Refraction, Level::High, Level::Mid, false, false, Ground::Lights));
        assert_eq!((o.appearance(), o.system_backdrop(), o.fill_alpha()), (WindowBackgroundAppearance::Opaque, SystemBackdrop::None, 1.0));
        assert_eq!(o.frost(), Frost::default(), "the frost Z2 approved");
        assert_eq!((o.tint(), o.base()), (tokens::GM_TINT_DARK, tokens::C_BASE));
        assert!(o.refraction());

        let c = Look::preset(Preset::Cristal);
        assert_eq!((c.appearance(), c.system_backdrop()), (WindowBackgroundAppearance::Transparent, SystemBackdrop::Acrylic));
        assert!((c.fill_alpha() - 0.25).abs() < 1e-6 && c.refraction() && !c.light);

        let t = Look::preset(Preset::Transparente);
        assert_eq!((t.appearance(), t.system_backdrop()), (WindowBackgroundAppearance::Transparent, SystemBackdrop::Soft));
        assert!(t.light && (t.fill_alpha() - 0.2).abs() < 1e-6);
        assert_eq!(t.tint(), tokens::GM_TINT_LIGHT);

        let v = Look::preset(Preset::Vivido);
        assert_eq!((v.system_backdrop(), v.frost().saturation, v.thickness), (SystemBackdrop::None, tokens::GM_SATURATION_LG, Level::High));

        let s = Look::preset(Preset::Sobrio);
        assert_eq!((s.material(), s.tint(), s.system_backdrop()), (Material::Solid, tokens::GM_TINT_SOLID, SystemBackdrop::None));

        let n = Look::preset(Preset::Noche);
        assert_eq!((n.ground, n.base(), n.glass, n.system_backdrop()), (Ground::Black, 0x000000ff, Glass::Frost, SystemBackdrop::None));
        assert!(!n.refraction(), "minimal glass: no rim light");

        // every named preset draws something different, and is recognised as itself
        for p in Preset::ALL.into_iter().filter(|p| *p != Preset::Custom) {
            assert_eq!(Look::preset(p).matching_preset(), Some(p), "{p:?}");
        }
        // and each round-trips through ui-state.json
        for p in Preset::ALL {
            let m = prefs(&Look::preset(p));
            assert_eq!(Look::from_prefs(|k| m.get(k).cloned()), Look::preset(p), "{p:?}");
        }
        assert_eq!(Look::default().preset, Preset::Original);
        assert_eq!(Preset::ALL.map(|p| p.name()), ["Bakin Original", "Cristal", "Transparente", "Vívido", "Sobrio", "Noche / OLED", "Personalizado"]);
    }

    #[test]
    fn custom_goes_and_comes_back_and_bad_values_fall_back() {
        let l = Look { preset: Preset::Custom, window: WindowFill::Transparent, amount: 80, glass: Glass::Refraction, blur: Level::Low, thickness: Level::High, light: true, vivid: true, ground: Ground::Black };
        let m = prefs(&l);
        assert_eq!(Look::from_prefs(|k| m.get(k).cloned()), l);
        assert_eq!(l.frost(), Frost { blur: tokens::GM_BLUR_SM, saturation: tokens::GM_SATURATION_LG });
        assert_eq!((l.tint(), l.thickness_px()), (tokens::GM_TINT_LIGHT, tokens::GM_THICKNESS_THICK));
        assert_eq!(l.system_backdrop(), SystemBackdrop::Clear);
        assert!(l.warning().is_some(), "80 % warns");
        // a preset ignores the saved parts; garbage takes Bakin Original's
        let mut m2 = m.clone();
        m2.insert(PREF_PRESET, "sobrio".into());
        assert_eq!(Look::from_prefs(|k| m2.get(k).cloned()), Look::preset(Preset::Sobrio));
        let junk = |k: &str| Some(if k == PREF_PRESET { "custom".into() } else { "???".into() });
        assert_eq!(Look::from_prefs(junk), Look::preset(Preset::Custom));
        assert_eq!(Look::from_prefs(|_| None), Look::preset(Preset::DEFAULT));
        // the old «vidrio» reads as Bakin Original
        assert_eq!(Look::from_prefs(|k| (k == PREF_PRESET).then(|| "vidrio".to_string())), Look::preset(Preset::Original));
    }

    /// C982: the old presets map to the new ones, once; any other choice stays.
    #[test]
    fn old_presets_map_to_the_new_ones() {
        let get = |pairs: Vec<(&'static str, &'static str)>| {
            let m: HashMap<&str, String> = pairs.into_iter().map(|(k, v)| (k, v.to_string())).collect();
            migrate(|k| m.get(k).cloned())
        };
        // a named old preset
        assert_eq!(get(vec![(PREF_PRESET, "vidrio")]), Some(Preset::Original));
        assert_eq!(get(vec![(PREF_PRESET, "cristal")]), None, "same key: the new Cristal");
        assert_eq!(get(vec![(PREF_PRESET, "sobrio")]), None);
        assert_eq!(get(vec![]), None, "nothing saved: first_preset's job");
        // the old app wrote every part with the preset; a «Personalizado» equal to an old preset
        let old = |w: &'static str, a: &'static str, g: &'static str| {
            vec![(PREF_PRESET, "custom"), (PREF_WINDOW, w), (PREF_AMOUNT, a), (PREF_GLASS, g), (PREF_BLUR, "high"), (PREF_THICKNESS, "mid"), (PREF_TINT, "dark"), (PREF_SATURATION, "md")]
        };
        assert_eq!(get(old("opaque", "0", "refraction")), Some(Preset::Original));
        assert_eq!(get(old("opaque", "45", "refraction")), Some(Preset::Original), "an opaque window ignores the amount");
        assert_eq!(get(old("blurred", "35", "refraction")), Some(Preset::Cristal));
        assert_eq!(get(old("opaque", "0", "solid")), Some(Preset::Sobrio));
        // the user's own tuning stays (the report: transparent 100 %, frosted, light tint)
        let mut mine = old("transparent", "100", "frost");
        mine[6] = (PREF_TINT, "light");
        assert_eq!(get(mine), None);
        // a «Personalizado» saved by this version (it has `look.ground`) is never touched
        let mut new = old("opaque", "0", "refraction");
        new.push((PREF_GROUND, "lights"));
        assert_eq!(get(new), None);
    }

    #[test]
    fn everyone_starts_on_bakin_original() {
        assert_eq!(first_preset(true, false, None), Preset::Original, "a new Bakin");
        assert_eq!(first_preset(false, false, None), Preset::Original, "a Bakin used before: the same look it drew");
        assert_eq!(first_preset(true, true, None), Preset::Original, "a test copy: fixed");
        assert_eq!(first_preset(true, true, Some("sobrio")), Preset::Sobrio);
        assert_eq!(first_preset(true, true, Some("cristal")), Preset::Cristal);
        assert_eq!(first_preset(true, true, Some("vidrio")), Preset::Original);
        assert_eq!(first_preset(true, true, Some("???")), Preset::Original);
    }

    #[test]
    fn game_mode_is_always_sobrio_and_zero_is_opaque() {
        let c = Look::preset(Preset::Cristal);
        assert_eq!(c.effective(true), Look::preset(Preset::Sobrio));
        assert_eq!(c.effective(false), c);
        let z = Look { amount: 0, ..c };
        assert_eq!((z.appearance(), z.system_backdrop()), (WindowBackgroundAppearance::Opaque, SystemBackdrop::None));
        assert_eq!(Look { window: WindowFill::Opaque, amount: 90, ..c }.fill_alpha(), 1.0);
        assert!(Look { window: WindowFill::Opaque, amount: 90, ..c }.warning().is_none());
    }
}
