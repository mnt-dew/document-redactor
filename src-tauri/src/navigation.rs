//! Белый список адресов, на которые может переходить окно приложения (SHELL-2).

use tauri::Url;

/// Источники встроенного интерфейса Tauri 2: `tauri://localhost` (Linux),
/// `http://tauri.localhost` / `https://tauri.localhost` (Windows, WebView2).
const APP_ORIGINS: [(&str, &str); 3] = [
    ("tauri", "localhost"),
    ("http", "tauri.localhost"),
    ("https", "tauri.localhost"),
];

/// Разрешён ли переход на `url`. `dev_url` передаётся только в debug-сборке.
pub fn is_allowed(url: &Url, dev_url: Option<&Url>) -> bool {
    let host = url.host_str().unwrap_or_default();
    if url.port().is_none()
        && APP_ORIGINS
            .iter()
            .any(|(scheme, h)| url.scheme() == *scheme && host == *h)
    {
        return true;
    }
    dev_url.is_some_and(|dev| dev.origin() == url.origin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn app_origins_allowed() {
        assert!(is_allowed(&u("tauri://localhost/index.html"), None));
        assert!(is_allowed(&u("http://tauri.localhost/"), None));
        assert!(is_allowed(&u("https://tauri.localhost/assets/x.js"), None));
    }

    #[test]
    fn external_denied() {
        for s in [
            "https://example.com/",
            "http://localhost:1420/",
            "http://tauri.localhost.evil.ru/",
            "http://tauri.localhost:8080/",
            "file:///C:/Windows/",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "about:blank",
        ] {
            assert!(!is_allowed(&u(s), None), "{s}");
        }
    }

    #[test]
    fn dev_url_only_when_given() {
        let dev = u("http://127.0.0.1:1420");
        assert!(is_allowed(
            &u("http://127.0.0.1:1420/src/main.tsx"),
            Some(&dev)
        ));
        assert!(!is_allowed(&u("http://127.0.0.1:1421/"), Some(&dev)));
        assert!(!is_allowed(&u("http://127.0.0.1:1420/"), None));
    }
}
