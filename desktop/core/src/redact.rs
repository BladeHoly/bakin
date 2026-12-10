//! Secret redaction for logs, errors and anything shown (`bakin/redact.py`): cookie and session
//! names with their values, header lines, and exact secrets registered at run time. What yt-dlp
//! prints goes through [`redact`] before it reaches a log, an event or the probe's `/state`.

use std::sync::{Mutex, OnceLock};

use regex::Regex;

pub const SENSITIVE_NAMES: [&str; 27] = [
    "SID", "HSID", "SSID", "APISID", "SAPISID", "__Secure-1PSID", "__Secure-3PSID", "__Secure-1PAPISID", "__Secure-3PAPISID",
    "__Secure-1PSIDTS", "__Secure-3PSIDTS", "__Secure-1PSIDCC", "__Secure-3PSIDCC", "SIDCC", "LOGIN_INFO", "po_token", "sessionid",
    "csrftoken", "authorization", "password", "apikey",
    // tokens in URLs and JSON (the shell's log, PLAN-1.0 P3; the same list in bakin/redact.py)
    "token", "access_token", "refresh_token", "id_token", "signature", "sig",
];
// B5 (QA C590): cookies in a dict or JSON (`{'Cookie': '…'}`, yt-dlp's per-format `"cookies"`),
// a proxy's credentials, Google's `key=`, signed URLs' `lsig=` and YouTube's `pot=`
const EXTRA: [&str; 8] = ["x-api-key", "cookie", "cookies", "set-cookie", "proxy-authorization", "key", "lsig", "pot"];

static KNOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn patterns() -> &'static [Regex; 6] {
    static P: OnceLock<[Regex; 6]> = OnceLock::new();
    P.get_or_init(|| {
        let alt = SENSITIVE_NAMES.iter().chain(EXTRA.iter()).map(|n| regex::escape(n)).collect::<Vec<_>>().join("|");
        [
            // name=value (cookies, query strings, form bodies)
            Regex::new(&format!(r#"(?i)\b({alt})=([^;&\s'"]+)"#)).unwrap(),
            // "name": "value" / 'name': 'value'
            Regex::new(&format!(r#"(?i)(['"](?:{alt})['"]\s*:\s*['"])([^'"]+)"#)).unwrap(),
            // header lines
            Regex::new(r"(?i)\b(cookie|set-cookie|x-api-key|authorization|proxy-authorization)(\s*[:=]\s*)([^\r\n]+)").unwrap(),
            // a cookies.txt line (Netscape format): domain, flag, path, secure, expiry, name, VALUE
            Regex::new(r"(?m)^((?:#HttpOnly_)?[^\t\r\n#][^\t\r\n]*\t(?:TRUE|FALSE)\t[^\t\r\n]*\t(?:TRUE|FALSE)\t-?\d+\t[^\t\r\n]+\t)[^\r\n]*").unwrap(),
            // https://user:password@host (a proxy in yt-dlp's verbose output): was only in the log
            Regex::new(r"(?i)\b([a-z][a-z0-9+.-]*://)[^/\s:@]+:[^/\s@]+@").unwrap(),
            // a bare bearer token
            Regex::new(r"(?i)\b(bearer\s+)[A-Za-z0-9._~+/=-]{8,}").unwrap(),
        ]
    })
}

/// Remember an exact secret so it's scrubbed wherever it appears (6 characters or more).
pub fn register_secret(value: &str) {
    if value.chars().count() >= 6 {
        let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if !k.iter().any(|s| s == value) {
            k.push(value.to_string());
            k.sort_by_key(|s| std::cmp::Reverse(s.len()));
        }
    }
}

pub fn clear_secrets() {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn redact(text: &str) -> String {
    let mut s = text.to_string();
    for secret in KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        if s.contains(secret.as_str()) {
            s = s.replace(secret.as_str(), "[REDACTED]");
        }
    }
    let [a, b, c, d, userinfo, bearer] = patterns();
    let s = a.replace_all(&s, "${1}=[REDACTED]").into_owned();
    let s = b.replace_all(&s, "${1}[REDACTED]").into_owned();
    let s = c.replace_all(&s, "${1}${2}[REDACTED]").into_owned();
    let s = d.replace_all(&s, "${1}[REDACTED]").into_owned();
    let s = userinfo.replace_all(&s, "${1}[REDACTED]@").into_owned();
    bearer.replace_all(&s, "${1}[REDACTED]").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_reaches_the_window_and_the_queue_is_scrubbed_too() {
        // QA C590: yt-dlp's verbose lines and errors (shown, kept in queue.json), not only the log
        let o = redact("[debug] Proxy map: {'all': 'http://ren:hunter2@proxy:8080'}");
        assert!(!o.contains("hunter2") && o.contains("proxy:8080"), "{o}");
        let o = redact(r#"{"cookies": "VISITOR_INFO1_LIVE=abc123; Domain=.youtube.com"}"#);
        assert!(!o.contains("abc123"), "{o}");
        let o = redact(r#"{'Cookie': 'NID=zz9; YSC=yy8'}"#);
        assert!(!o.contains("zz9") && !o.contains("yy8"), "{o}");
        let o = redact("https://x/y?key=AIzaSECRET&lsig=LSIG1&pot=POT1&itag=18");
        assert!(!o.contains("AIzaSECRET") && !o.contains("LSIG1") && !o.contains("POT1") && o.contains("itag=18"), "{o}");
        let o = redact("sending Bearer abcdefgh12345678");
        assert!(!o.contains("abcdefgh12345678"), "{o}");
        assert_eq!(redact("monkey=1 apikey2 sort by key"), "monkey=1 apikey2 sort by key", "only whole names");
    }

    #[test]
    fn names_values_headers_and_known_secrets() {
        assert_eq!(redact("SID=abc123; PREF=x"), "SID=[REDACTED]; PREF=x");
        assert_eq!(redact(r#"{"SAPISID": "zz"}"#), r#"{"SAPISID": "[REDACTED]"}"#);
        assert_eq!(redact("Cookie: a=b; c=d"), "Cookie: [REDACTED]");
        register_secret("supersecretvalue");
        assert_eq!(redact("x supersecretvalue y"), "x [REDACTED] y");
        register_secret("abc");
        assert_eq!(redact("abc"), "abc");
    }

    #[test]
    fn url_tokens_and_cookie_file_lines() {
        // QA C497: the same cases as tests/test_redact.py
        let out = redact("GET https://x.example/a?token=T0KEN123&sig=S1G456&ok=1 access_token=AT789xyz");
        assert!(!out.contains("T0KEN123") && !out.contains("S1G456") && !out.contains("AT789xyz") && out.contains("ok=1"), "{out}");
        let jar = ".youtube.com\tTRUE\t/\tTRUE\t1900000000\tSAPISID\tvalue123\n#HttpOnly_.google.com\tTRUE\t/\tTRUE\t0\tNID\tvalue456\n";
        let out = redact(jar);
        assert!(!out.contains("value123") && !out.contains("value456") && out.contains("SAPISID"), "{out}");
        assert_eq!(redact("Authorization: Bearer abcdef123456"), "Authorization: [REDACTED]");
    }
}
