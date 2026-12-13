//! Лимиты контейнера по умолчанию (ADR-0005 п. 4, числа уточнены в S1-07).
//! «МБ» здесь и в ADR — 2^20 байт.

/// 1 МБ (2^20 байт).
const MIB: u64 = 1 << 20;

/// Лимиты чтения и записи контейнера. Одни и те же для чтения и записи (ADR-0007 п. 5):
/// нельзя сохранить файл, который потом не откроется.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// Размер всего файла, байт.
    pub max_file_size: u64,
    /// Число записей в архиве (включая записи каталогов).
    pub max_entries: usize,
    /// Одна запись в распакованном виде, байт.
    pub max_entry_size: u64,
    /// Сумма распакованных XML/JSON-частей, байт: всё, что прочитано через
    /// `SafeZip::read_structured` (независимо от имени), и, дополнительно и консервативно, всё,
    /// что читается через `SafeZip::read` и имеет расширение `.xml`, `.rels`, `.json`.
    pub max_structured_total: u64,
    /// Сумма распакованного всего, байт.
    pub max_total: u64,
    /// Наибольший коэффициент сжатия (распакованный размер / сжатый) записи…
    pub max_ratio: u64,
    /// …если распакованный размер записи больше этого порога, байт.
    pub ratio_threshold: u64,
    /// Длина имени записи в байтах UTF-8.
    pub max_name_len: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_size: 64 * MIB,
            max_entries: 4096,
            max_entry_size: 64 * MIB,
            max_structured_total: 64 * MIB,
            max_total: 256 * MIB,
            max_ratio: 200,
            ratio_threshold: MIB,
            max_name_len: 1024,
        }
    }
}

/// XML/JSON-часть по расширению (дополнительная консервативная проверка), без учёта регистра.
/// Основной учёт — по способу использования: `SafeZip::read_structured`.
pub(crate) fn is_structured(name: &str) -> bool {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "xml" | "rels" | "json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_by_extension() {
        assert!(is_structured("word/document.xml"));
        assert!(is_structured("_rels/.rels"));
        assert!(is_structured("document.JSON"));
        assert!(!is_structured("word/media/image1.png"));
        assert!(!is_structured("mimetype"));
    }
}
