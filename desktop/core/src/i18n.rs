//! The interface's language (PLAN 0.22.3, PLAN-1.0 U11), for the native windows and the tray.
//!
//! Spanish is the source, as in the web interface (`desktop/ui/i18n.js`): the text in the code
//! is the key, and the table of `desktop/ui/i18n/en.js` maps it to English (gettext style). A
//! text without a translation shows in Spanish, so nothing ever goes blank. The table is
//! `i18n_en.rs`, generated from en.js by `tools/geni18n` (`go -C tools/geni18n run .`); a test
//! here fails when it's behind en.js, so the texts are the web's, identical.
//!
//! The choice is the `lang` setting of `ui-settings.json` (`auto` | `es` | `en`): `es` (or none
//! yet) is Spanish, `en` English, `auto` follows Windows' display language. Changing it
//! redraws: [`set_lang`] bumps [`generation`], which a window compares with what it drew.

use std::borrow::Cow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

include!("i18n_en.rs");
include!("i18n_native.rs");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    /// The code for dates and numbers (`LOCALE` in i18n.js).
    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "es",
            Lang::En => "en",
        }
    }
}

/// The setting as a language: `en` English, `auto` Windows' language, anything else Spanish
/// (Spanish unless chosen, an English Windows too).
pub fn resolve(pref: &str) -> Lang {
    resolve_with(pref, system_spanish())
}

/// `resolve` with the system's language given (tests).
pub fn resolve_with(pref: &str, system_spanish: bool) -> Lang {
    match pref {
        "en" => Lang::En,
        "auto" if !system_spanish => Lang::En,
        _ => Lang::Es,
    }
}

/// Windows' display language is Spanish (any country).
#[cfg(windows)]
pub fn system_spanish() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // the primary language is the low 10 bits; LANG_SPANISH = 0x0a
    // SAFETY: a plain query without arguments or pointers
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x0a }
}

#[cfg(not(windows))]
pub fn system_spanish() -> bool {
    std::env::var("LANG").map(|l| l.starts_with("es")).unwrap_or(true)
}

/// The language `ui-settings.json` in the data folder asks for.
pub fn from_settings(data_dir: &Path) -> Lang {
    let pref = std::fs::read(data_dir.join("ui-settings.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("lang").and_then(|l| l.as_str()).map(str::to_string))
        .unwrap_or_default();
    resolve(&pref)
}

static CURRENT: AtomicU8 = AtomicU8::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The language the interface is drawn in now.
pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Es }
}

/// Change the language; windows redraw when [`generation`] moves.
pub fn set_lang(lang: Lang) {
    let v = if lang == Lang::En { 1 } else { 0 };
    if CURRENT.swap(v, Ordering::Relaxed) != v {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Bumped on each change of language.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// The English of a Spanish text, if the table has it.
pub fn english_of(es: &str) -> Option<&'static str> {
    EN.binary_search_by(|(k, _)| (*k).cmp(es))
        .ok()
        .map(|i| EN[i].1)
        // texts only the native app has (i18n_native.rs, written by hand)
        .or_else(|| NATIVE_EN.iter().find(|(k, _)| *k == es).map(|(_, v)| *v))
        .filter(|en| !en.is_empty())
}

/// `tr(text)` in a given language.
pub fn tr_in<'a>(lang: Lang, es: &'a str) -> Cow<'a, str> {
    match lang {
        Lang::En => english_of(es).map(Cow::Borrowed).unwrap_or(Cow::Borrowed(es)),
        Lang::Es => Cow::Borrowed(es),
    }
}

/// `tr(text)`: the text in the interface's language.
pub fn tr(es: &str) -> Cow<'_, str> {
    tr_in(lang(), es)
}

/// `tr(text, vars)`: with `{name}` filled in from `vars` (unknown names stay as they are).
pub fn tr_vars(es: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    fill(&tr(es), vars)
}

/// `tn(one, many, n, vars)`: singular or plural by n; `{n}` is filled in too.
pub fn tn(one: &str, many: &str, n: i64, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    tn_in(lang(), one, many, n, vars)
}

pub fn tn_in(lang: Lang, one: &str, many: &str, n: i64, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let text = tr_in(lang, if n == 1 { one } else { many });
    // `{ n, ...vars }`: a var named n wins over the count
    let mut all: Vec<(&str, &dyn std::fmt::Display)> = vec![("n", &n)];
    all.extend_from_slice(vars);
    fill(&text, &all)
}

/// `{name}` → the value of the last var with that name (JavaScript's `\w`: ASCII letters,
/// digits and `_`); unknown names stay.
pub fn fill(text: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    if vars.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let name_len = after.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        if name_len > 0 && after.as_bytes().get(name_len) == Some(&b'}') {
            let name = &after[..name_len];
            match vars.iter().rev().find(|(k, _)| *k == name) {
                Some((_, v)) => out.push_str(&v.to_string()),
                None => out.push_str(&rest[i..i + name_len + 2]),
            }
            rest = &after[name_len + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_is_the_key_and_unknown_stays_spanish() {
        assert_eq!(tr_in(Lang::En, "Abrir Bakin"), "Open Bakin");
        assert_eq!(tr_in(Lang::En, "Modo mínimo"), "Mini player");
        assert_eq!(tr_in(Lang::En, "algo nuevo"), "algo nuevo");
        assert_eq!(tr_in(Lang::Es, "Abrir Bakin"), "Abrir Bakin");
    }

    #[test]
    fn vars_and_plurals_like_i18n_js() {
        assert_eq!(tr_in(Lang::En, "Copia guardada: {path}"), "Backup saved: {path}");
        assert_eq!(fill("Copia guardada: {path}", &[("path", &"C:\\x")]), "Copia guardada: C:\\x");
        assert_eq!(fill("{a} {b} {} {a-b} {", &[("a", &1)]), "1 {b} {} {a-b} {");
        let left = 3;
        assert_eq!(
            fill(&tr_in(Lang::En, "hoy quedan {left}: el resto sigue mañana"), &[("left", &left)]),
            "3 left today: the rest goes tomorrow"
        );
        assert_eq!(tn_in(Lang::Es, "{n} tema", "{n} temas", 1, &[]), "1 tema");
        assert_eq!(tn_in(Lang::Es, "{n} tema", "{n} temas", 4, &[]), "4 temas");
        assert_eq!(tn_in(Lang::Es, "{n} tema", "{n} temas", 4, &[("n", &"cuatro")]), "cuatro temas"); // vars win
    }

    #[test]
    fn automatic_follows_windows() {
        assert_eq!(resolve_with("auto", true), Lang::Es);
        assert_eq!(resolve_with("auto", false), Lang::En);
        assert_eq!(resolve_with("en", true), Lang::En);
        for pref in ["es", "", "fr"] {
            assert_eq!(resolve_with(pref, false), Lang::Es, "{pref}"); // Spanish unless chosen
        }
        let t = tempfile::tempdir().unwrap();
        assert_eq!(from_settings(t.path()), Lang::Es);
        std::fs::write(t.path().join("ui-settings.json"), r#"{"_v": 1, "lang": "en"}"#).unwrap();
        assert_eq!(from_settings(t.path()), Lang::En);
    }

    #[test]
    fn changing_the_language_bumps_the_generation() {
        let g = generation();
        set_lang(Lang::En);
        assert_eq!(lang(), Lang::En);
        assert!(generation() > g);
        let g = generation();
        set_lang(Lang::En);
        assert_eq!(generation(), g); // no change, no redraw
        set_lang(Lang::Es);
        assert_eq!(tr("Abrir Bakin"), "Abrir Bakin");
    }

    /// The table is en.js, all of it and nothing else: run `go -C tools/geni18n run .` when
    /// this fails (bakincheck runs the tool's -check too).
    #[test]
    fn the_table_is_current_with_en_js() {
        let js = include_str!("../../ui/i18n/en.js");
        let json = &js[js.find('{').unwrap()..=js.rfind('}').unwrap()];
        let want: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json).expect("en.js is plain JSON");
        let mut want: Vec<(String, String)> =
            want.into_iter().map(|(k, v)| (k, v.as_str().unwrap_or_default().to_string())).collect();
        want.sort();
        let got: Vec<(String, String)> = EN.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(got.len(), want.len(), "i18n_en.rs is not current: go -C tools/geni18n run .");
        assert!(got == want, "i18n_en.rs is not current: go -C tools/geni18n run .");
        assert!(EN.windows(2).all(|w| w[0].0 < w[1].0), "sorted, for the binary search");
    }
}
