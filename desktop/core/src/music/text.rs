//! Python's string rules where the music code depends on them (RYP §7 rule 4).
//!
//! * `casefold`: `str.casefold()`. Rust's `to_lowercase` plus the full foldings that
//!   matter for song titles (ß/ẞ → ss, ſ → s, final ς → σ, µ → μ, the Latin ligatures
//!   ﬀ…ﬆ, the Greek symbol variants ϐϑϕϖϰϱϵ). Not folded like Python: Cherokee small
//!   letters, Armenian «և» and the Greek letters with a ypogegrammeni (docs/QA.md › C213).
//! * `py_re`: a pattern written for Python's `re` with `\s`, `\w`, `\W` meaning what they
//!   mean there (Python's whitespace includes U+001C–U+001F; its word characters are letters,
//!   numbers and `_`, without the combining marks Rust's `\w` adds). `\b` stays Rust's.
//! * `strip` / `ws`: `str.strip()` and `re.sub(r"\s+", " ", s).strip()`.

use regex::Regex;
use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

/// `str.isspace()`: Unicode White_Space plus the four information separators.
pub fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

/// `re.sub(r"\s+", " ", s).strip()`.
pub fn ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if is_py_space(c) {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

/// `str.casefold()` (see the module notes for what isn't folded like Python).
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ſ' => out.push('s'),
            'ς' => out.push('σ'),
            'µ' => out.push('μ'),
            'ϐ' => out.push('β'),
            'ϑ' => out.push('θ'),
            'ϕ' => out.push('φ'),
            'ϖ' => out.push('π'),
            'ϰ' => out.push('κ'),
            'ϱ' => out.push('ρ'),
            'ϵ' => out.push('ε'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            c => out.extend(c.to_lowercase()),
        }
    }
    // Python folds Σ to σ everywhere (no final-sigma rule in casefold)
    if out.contains('ς') {
        out = out.replace('ς', "σ");
    }
    out
}

/// `unicodedata.normalize("NFKD", casefold(s))` without the combining marks (é → e, ñ → n).
pub fn fold_accents(s: &str) -> String {
    casefold(s).nfkd().filter(|c| canonical_combining_class(*c) == 0).collect()
}

/// `unicodedata.normalize("NFKC", s)`.
pub fn nfkc(s: &str) -> String {
    s.nfkc().collect()
}

/// A Python `re` pattern as a Rust regex (see the module notes).
pub fn py_re(pattern: &str) -> Regex {
    let mut out = String::with_capacity(pattern.len() + 32);
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('s') => out.push_str(r"[\s\x1C-\x1F]"),
                Some('w') => out.push_str(r"[\p{L}\p{N}_]"),
                Some('W') => out.push_str(r"[^\p{L}\p{N}_]"),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    Regex::new(&out).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

/// Characters `[a..b)` of `s` (Python's `s[a:b]` on code points).
pub fn chars_len(s: &str) -> usize {
    s.chars().count()
}

/// `s[0].upper() + s[1:]`.
pub fn upper_first(s: &str) -> String {
    let mut it = s.chars();
    match it.next() {
        Some(c) => c.to_uppercase().chain(it).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casefold_like_python() {
        // str.casefold() results, checked with CPython 3.12
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(casefold("ΣΊΣΥΦΟΣ"), "σίσυφοσ");
        assert_eq!(casefold("ﬁn"), "fin");
        assert_eq!(casefold("BEYONCÉ"), "beyoncé");
        assert_eq!(fold_accents("Canción ÑANDÚ"), "cancion nandu");
    }

    #[test]
    fn python_whitespace_and_classes() {
        assert_eq!(ws("  a \u{1f} b\u{3000}c  "), "a b c");
        assert_eq!(strip("\u{1c} x \u{a0}"), "x");
        let re = py_re(r"[\W_]+");
        assert_eq!(re.replace_all("a_b-c\u{301}d", " "), "a b c d"); // a combining mark is \W in Python
        assert!(py_re(r"^\s$").is_match("\u{1e}"));
    }
}
