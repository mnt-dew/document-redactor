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
    // `\` — разделитель путей Windows; `:` — буква диска и потоки NTFS.
    if name
        .chars()
        .any(|c| c == '\\' || c == ':' || c.is_control())
    {
        return Err(bad());
    }
    let (body, is_dir) = match name.strip_suffix('/') {
        Some(b) => (b, true),
        None => (name, false),
    };
    if body
        .split('/')
        .any(|s| s.is_empty() || s == "." || s == "..")
    {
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
