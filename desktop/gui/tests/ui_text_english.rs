//! QA C861 (B13 final pass, area d): every text the native window hands to `t(…)`, `tr(…)` or
//! `tr_vars(…)` has its English, so an English interface never shows Spanish (the «Carpeta de
//! datos» dialog, the equalizer, Consumo's rows and the updater's lines did). Test code is skipped.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The string literals right after `t(`, `tr(` or `tr_vars(` (plain ones, with `\"` and `\\`).
fn literals(src: &str) -> Vec<String> {
    let mut found = Vec::new();
    for call in ["t(\"", "tr(\"", "tr_vars(\""] {
        let mut rest = src;
        while let Some(i) = rest.find(call) {
            // a whole word: `t(` is not the end of `split(` or `format(`
            let before = rest[..i].chars().next_back();
            rest = &rest[i + call.len()..];
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let mut s = String::new();
            let mut chars = rest.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => match chars.next() {
                        Some('n') => s.push('\n'),
                        Some(o) => s.push(o),
                        None => break,
                    },
                    '"' => break,
                    _ => s.push(c),
                }
            }
            found.push(s);
        }
    }
    found
}

#[test]
fn every_window_text_has_its_english() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for dir in ["gui/src", "app/src"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut missing = Vec::new();
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap();
        // the code under test (sample tracks named «a», «b»…) isn't the interface
        let src = src.split("#[cfg(test)]").next().unwrap_or("");
        for s in literals(src) {
            if !s.chars().any(|c| c.is_lowercase()) || bakin_core::i18n::english_of(&s).is_some() {
                continue;
            }
            missing.push(format!("{}: «{s}»", f.strip_prefix(&root).unwrap_or(&f).display()));
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "texts without English (add them to core/src/i18n_native.rs):\n{}", missing.join("\n"));
}
