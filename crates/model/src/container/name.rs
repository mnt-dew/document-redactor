//! Проверка имён записей (ADR-0005 п. 3): имена — только ключи, но обход путей, абсолютные
//! пути и управляющие символы запрещены, чтобы никакой потребитель (в том числе будущий) не
//! получил опасный путь. Сравнение — без учёта регистра (части OPC, ECMA-376 ч. 2).

use super::error::{ContainerError, Corruption, LimitKind};

/// Проверенное имя записи.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EntryName {
    /// Имя как в архиве.
    pub name: String,
    /// Ключ сравнения без учёта регистра.
    pub key: String,
    /// Запись каталога (имя оканчивается на `/`).
    pub is_dir: bool,
}

/// Ключ сравнения имён без учёта регистра. Строже ASCII-сравнения OPC: Unicode-нижний регистр.
pub(crate) fn name_key(name: &str) -> String {
    name.to_lowercase()
}

/// Невидимые символы форматирования (категория Cf): нулевой ширины, управление направлением
/// письма, BOM, мягкий перенос.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}'
        | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{2069}'
        | '\u{FEFF}')
}

/// Имя устройства Windows (CON, PRN, AUX, NUL, COM0–9, LPT0–9) в сегменте: в любом регистре и
/// с любым расширением (`nul.txt` тоже открывает устройство).
fn is_windows_device(segment: &str) -> bool {
    // Завершающие пробелы Windows отбрасывает: `con .xml` — тоже устройство.
    let stem = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let up = stem.to_ascii_uppercase();
    if matches!(
        up.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    ["COM", "LPT"].iter().any(|p| {
        up.strip_prefix(p).is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

/// Проверяет сырое имя записи.
pub(crate) fn check_name(raw: &[u8], max_len: usize) -> Result<EntryName, ContainerError> {
    let bad = || ContainerError::corrupted(Corruption::BadName);
    if raw.len() > max_len {
        return Err(ContainerError::limit(LimitKind::NameLength));
    }
    let name = std::str::from_utf8(raw).map_err(|_| bad())?;
    if name.is_empty() || name.starts_with('/') {
        return Err(bad());
    }
    // `\` — разделитель путей Windows; `:` — буква диска и потоки NTFS; `<>"|?*` запрещены в
    // именах Windows; невидимые символы (Cf) позволяют подделать вид имени.
    if name.chars().any(|c| {
        matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
            || c.is_control()
            || is_invisible(c)
    }) {
        return Err(bad());
    }
    let (body, is_dir) = match name.strip_suffix('/') {
        Some(b) => (b, true),
        None => (name, false),
    };
    if body.split('/').any(|s| {
        s.is_empty()
            || s == "."
            || s == ".."
            // Windows отбрасывает завершающие точки и пробелы: «a.» и «a» — одно имя.
            || s.ends_with('.')
            || s.ends_with(' ')
            || is_windows_device(s)
    }) {
        return Err(bad());
    }
    Ok(EntryName {
        name: name.to_string(),
        key: name_key(name),
        is_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> bool {
        check_name(s.as_bytes(), 1024).is_ok()
    }

    #[test]
    fn normal_names() {
        assert!(ok("word/document.xml"));
        assert!(ok("[Content_Types].xml"));
        assert!(ok("_rels/.rels"));
        assert!(ok("assets/ab12.png"));
        assert!(ok("word/media/рисунок.png"));
        let dir = check_name(b"word/", 1024);
        assert!(matches!(dir, Ok(EntryName { is_dir: true, .. })));
    }

    #[test]
    fn traversal_and_absolute() {
        for s in [
            "../evil.xml",
            "word/../../evil",
            "./a",
            "a/./b",
            "/etc/passwd",
            "C:/Windows/x",
            "C:evil",
            "a\\..\\b",
            "\\\\server\\share",
            "a//b",
            "/",
            "",
            "a\u{0}b",
            "a\nb",
            "..",
            "../",
        ] {
            assert!(!ok(s), "{s:?}");
        }
    }

    #[test]
    fn windows_devices_and_trailing_dots() {
        for s in [
            "CON",
            "con",
            "word/NUL",
            "word/nul.txt",
            "com0",
            "LPT0.xml",
            "con .xml",
            "Aux.tar.gz",
            "prn.xml",
            "COM1",
            "com9.bin",
            "LPT1",
            "a/lpt5.png/b",
            "COM\u{b9}",
            "CONIN$",
            "a.",
            "word/a. /b",
            "a ",
            "word./x",
            "x/y ",
        ] {
            assert!(!ok(s), "{s:?}");
        }
        // Похожие, но безопасные имена.
        for s in [
            "console.xml",
            "com10",
            "lpt",
            "auxiliary/nul1",
            "a.b",
            "_rels/.rels",
        ] {
            assert!(ok(s), "{s:?}");
        }
    }

    #[test]
    fn forbidden_chars_and_invisible() {
        for s in [
            "a<b",
            "a>b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "a\u{200B}b",
            "a\u{200F}",
            "\u{202E}fdp.exe",
            "\u{2066}a",
            "a\u{2069}",
            "\u{FEFF}a",
            "a\u{202A}b",
            "a\u{AD}b",
        ] {
            assert!(!ok(s), "{s:?}");
        }
    }

    #[test]
    fn not_utf8_and_too_long() {
        assert_eq!(
            check_name(&[0x80, 0x81], 1024),
            Err(ContainerError::corrupted(Corruption::BadName))
        );
        assert_eq!(
            check_name(&[b'a'; 11], 10),
            Err(ContainerError::limit(LimitKind::NameLength))
        );
    }

    #[test]
    fn key_is_case_insensitive() {
        assert_eq!(name_key("Word/Document.XML"), name_key("word/document.xml"));
        assert_eq!(name_key("Рисунок.PNG"), name_key("рисунок.png"));
    }
}
