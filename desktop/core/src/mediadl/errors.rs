//! What goes wrong with a download, in plain words (`friendly_error` and its patterns). The texts
//! are the engine's, letter by letter: the smoke and the web page look for them.

use super::lazy_re;

lazy_re!(
    auth_errors,
    r"(?i)sign in to confirm|confirm your age|age[- ]restricted|inappropriate for some users|members[- ]only|join this channel|private video|login required|requires authentication|only available for registered users|use --cookies|playlist type is unviewable|the playlist does not exist|this playlist is private"
);
// Cookies that no longer log in: yt-dlp says so when YouTube rotated them.
lazy_re!(cookies_expired, r"(?i)cookies are no longer valid|rotated in the browser");
lazy_re!(account_needed, r"(?i)confirm your age|age[- ]restricted|inappropriate for some users|login required|requires authentication|use --cookies");
// YouTube pushing back on volume: stop asking (the queue pauses) instead of failing every item.
lazy_re!(blocked_errors, r"(?i)not a bot|HTTP Error 429|too many requests|rate.limit");
lazy_re!(disk_full_errors, r"(?i)No space left on device|Errno 28|not enough space on the disk|WinError 112");
lazy_re!(
    offline_errors,
    r"(?i)getaddrinfo failed|Failed to resolve|Name or service not known|name resolution|Network is unreachable|WinError 1006[01]|WinError 11001|Connection refused|Read timed out|timed out"
);
lazy_re!(
    gone_errors,
    r"(?i)Private video|Video unavailable|video is not available|removed by the uploader|account associated with this video has been terminated|This video has been removed"
);
lazy_re!(cookie_db_errors, r"(?i)could not copy .*cookie database|failed to decrypt with dpapi|cookie database|app.bound encryption|failed to load cookies");
lazy_re!(app_bound, r"(?i)decrypt with dpapi|app.bound");

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// yt-dlp's English error → what Bakin says (the raw text stays after, cut).
pub fn friendly_error(msg: &str) -> String {
    if app_bound().is_match(msg) {
        return format!(
            "Las cookies de Brave, Chrome y Edge están cifradas por el propio navegador y yt-dlp no puede leerlas en Windows. Usa en el preset un archivo cookies.txt (exportado desde una ventana privada) o Firefox. ({})",
            cut(msg, 120)
        );
    }
    if blocked_errors().is_match(msg) {
        return format!(
            "YouTube está frenando las descargas desde tu conexión («confirma que no eres un bot» o 429), por la cantidad de pedidos. Se pasa solo en unas horas; no hace falta usar tu cuenta. ({})",
            cut(msg, 120)
        );
    }
    // before «sign in»: a private video says both, and signing in won't fix it
    if gone_errors().is_match(msg) {
        return format!("El video es privado o ya no está disponible. ({})", cut(msg, 160));
    }
    if cookie_db_errors().is_match(msg) {
        return format!(
            "No se pudieron leer las cookies del navegador. Si usas Brave u otro navegador Chromium, ciérralo por completo y reintenta, o usa un archivo cookies.txt. ({})",
            cut(msg, 160)
        );
    }
    if auth_errors().is_match(msg) {
        return format!("El sitio pide iniciar sesión para este contenido (usa cookies en el preset). ({})", cut(msg, 200));
    }
    if disk_full_errors().is_match(msg) {
        return format!(
            "No queda espacio en el disco de la carpeta de descargas. Libera espacio o cambia la carpeta en Configuración › Descargas; lo terminado se conserva. ({})",
            cut(msg, 120)
        );
    }
    if offline_errors().is_match(msg) {
        return format!("No hay conexión a internet, o el sitio no responde. Lo terminado se conserva; reintenta en un rato. ({})", cut(msg, 120));
    }
    if msg.contains("[DRM]") || msg.contains("DRM protection") {
        return "Este sitio protege su contenido (DRM): no se puede bajar. De Spotify, Bakin toma los nombres y baja cada tema de YouTube Music: pega el enlace en «Descargar» y elige «Buscar estos temas en YouTube Music».".into();
    }
    if msg.contains("HTTP Error 403") {
        return format!("El sitio rechazó la descarga (403). Actualiza yt-dlp desde Herramientas y reintenta. ({})", cut(msg, 160));
    }
    cut(msg, 400)
}

/// The sentences `friendly_error` puts before yt-dlp's own words (and the list's lead-in). The
/// board keeps them in Spanish (the engine's, read by the smoke and the web); they're drawn in the
/// interface's language with [`localized`].
pub const SENTENCES: [&str; 10] = [
    "Las cookies de Brave, Chrome y Edge están cifradas por el propio navegador y yt-dlp no puede leerlas en Windows. Usa en el preset un archivo cookies.txt (exportado desde una ventana privada) o Firefox.",
    "YouTube está frenando las descargas desde tu conexión («confirma que no eres un bot» o 429), por la cantidad de pedidos. Se pasa solo en unas horas; no hace falta usar tu cuenta.",
    "El video es privado o ya no está disponible.",
    "No se pudieron leer las cookies del navegador. Si usas Brave u otro navegador Chromium, ciérralo por completo y reintenta, o usa un archivo cookies.txt.",
    "El sitio pide iniciar sesión para este contenido (usa cookies en el preset).",
    "No queda espacio en el disco de la carpeta de descargas. Libera espacio o cambia la carpeta en Configuración › Descargas; lo terminado se conserva.",
    "No hay conexión a internet, o el sitio no responde. Lo terminado se conserva; reintenta en un rato.",
    "Este sitio protege su contenido (DRM): no se puede bajar. De Spotify, Bakin toma los nombres y baja cada tema de YouTube Music: pega el enlace en «Descargar» y elige «Buscar estos temas en YouTube Music».",
    "El sitio rechazó la descarga (403). Actualiza yt-dlp desde Herramientas y reintenta.",
    "No se pudo leer la lista:",
];

/// A problem's reason in the interface's language: Bakin's sentences translated, yt-dlp's own
/// words (in parentheses) as they came.
pub fn localized(msg: &str) -> String {
    localized_in(crate::i18n::lang(), msg)
}

pub fn localized_in(lang: crate::i18n::Lang, msg: &str) -> String {
    let mut out = msg.to_string();
    for s in SENTENCES {
        if out.contains(s) {
            out = out.replacen(s, &crate::i18n::tr_in(lang, s), 1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every sentence `friendly_error` writes is one `localized` knows, and each has its English.
    #[test]
    fn the_reasons_are_drawn_in_english_too() {
        for raw in ["Private video", "HTTP Error 429", "No space left on device", "getaddrinfo failed", "HTTP Error 403: Forbidden", "[DRM] x", "Sign in to confirm your age", "could not copy Chrome cookie database", "Failed to decrypt with DPAPI"] {
            let msg = friendly_error(raw);
            assert!(SENTENCES.iter().any(|s| msg.starts_with(s)), "{msg}");
        }
        for s in SENTENCES {
            assert!(crate::i18n::english_of(s).is_some(), "no English: {s}");
        }
        let en = localized_in(crate::i18n::Lang::En, &friendly_error("ERROR: [youtube] abc: Private video"));
        assert_eq!(en, "The video is private or no longer available. (ERROR: [youtube] abc: Private video)");
    }
}
