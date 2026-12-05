//! The trusted shell pages: served from the `quill` custom scheme, embedded
//! in the binary. The window splits into the base chrome WebView
//! ([`INDEX_URL`]: header, loading/error stage, bottom buttons, header toast)
//! and a transparent overlay WebView ([`OVERLAY_URL`]: menu and popups,
//! shown only while open). The bot page loads in its own sibling WebView so
//! its origin and DOM remain isolated from the shell.

pub const SCHEME: &str = "quill";

/// The shell's origin as the web view sees it. wry maps custom schemes to
/// `https://<scheme>.<host>/` on Windows (WebView2 has no custom-scheme
/// handler) and keeps `<scheme>://<host>/` elsewhere.
#[cfg(target_os = "windows")]
pub const ORIGIN: &str = "https://quill.localhost/";
#[cfg(not(target_os = "windows"))]
pub const ORIGIN: &str = "quill://localhost/";

#[cfg(target_os = "windows")]
pub const INDEX_URL: &str = "https://quill.localhost/index.html";
#[cfg(not(target_os = "windows"))]
pub const INDEX_URL: &str = "quill://localhost/index.html";

#[cfg(target_os = "windows")]
pub const OVERLAY_URL: &str = "https://quill.localhost/index.html?overlay=1";
#[cfg(not(target_os = "windows"))]
pub const OVERLAY_URL: &str = "quill://localhost/index.html?overlay=1";

const INDEX_HTML: &str = include_str!("shell/index.html");
const PAGE_CSS: &str = include_str!("shell/page.css");
const PAGE_JS: &str = include_str!("shell/page.js");

/// `(mime, body)` of one shell asset, by path without the leading slash.
pub fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "" | "index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "page.css" => Some(("text/css; charset=utf-8", PAGE_CSS)),
        "page.js" => Some(("text/javascript; charset=utf-8", PAGE_JS)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_and_overlay_urls_are_inside_the_origin() {
        assert!(INDEX_URL.starts_with(ORIGIN));
        assert!(OVERLAY_URL.starts_with(ORIGIN));
        assert!(OVERLAY_URL.ends_with("?overlay=1"));
        assert!(asset("index.html").is_some());
        assert!(asset("").is_some());
        assert!(asset("../Cargo.toml").is_none());
    }

    #[test]
    fn shell_has_strict_csp_and_no_iframe() {
        assert!(!INDEX_HTML.contains("<iframe"));
        assert!(!INDEX_HTML.contains("frame-src"));
        assert!(!PAGE_JS.contains("<iframe"));
        assert!(!PAGE_JS.contains("createElement('iframe')"));
        assert!(!PAGE_JS.contains("createElement(\"iframe\")"));
        assert!(INDEX_HTML.contains("Content-Security-Policy"));
        assert!(INDEX_HTML.contains("default-src 'none'"));
        assert!(INDEX_HTML.contains("connect-src 'none'"));
    }
}
