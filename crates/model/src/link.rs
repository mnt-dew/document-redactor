//! Допустимые адреса гиперссылок (ADR-0008, п. 4 перечня; ADR-0007).

/// Белый список: `http://хост…`, `https://хост…`, `mailto:адрес`, внутренний якорь `#…`.
/// `http:foo` (без `//`) и пустые части не проходят.
#[must_use]
pub fn link_allowed(l: &str) -> bool {
    if let Some(rest) = l.strip_prefix('#') {
        return !rest.is_empty();
    }
    let Some((scheme, rest)) = l.split_once(':') else {
        return false;
    };
    if scheme.eq_ignore_ascii_case("mailto") {
        return !rest.is_empty();
    }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        return rest
            .strip_prefix("//")
            .is_some_and(|h| !h.is_empty() && !h.starts_with('/'));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::link_allowed as ok;

    #[test]
    fn whitelist() {
        assert!(ok("https://example.org/a"));
        assert!(ok("HTTP://x.ru"));
        assert!(ok("mailto:a@b.ru"));
        assert!(ok("#anchor"));
        assert!(!ok("http:foo"));
        assert!(!ok("http://"));
        assert!(!ok("https:///x"));
        assert!(!ok("mailto:"));
        assert!(!ok("tel:+7"));
        assert!(!ok("file://srv/x"));
        assert!(!ok("javascript:alert(1)"));
        assert!(!ok("#"));
        assert!(!ok("noscheme"));
    }
}
