//! Ошибки контейнера (ADR-0005 п. 3, 4, 9). Коды для интерфейса — `limits_exceeded` и
//! `corrupted` (план этапа 1, раздел 3.3, `ErrorCode`).
//!
//! В сообщениях — только вид нарушения и, где полезно, имя части OPC (поле `part`, в текст
//! сообщения не выводится): без текста документа и имени файла (NFR-5).

use std::fmt;

/// Какой лимит превышен (`Limits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitKind {
    /// Размер всего файла.
    FileSize,
    /// Число записей в архиве.
    Entries,
    /// Размер одной записи в распакованном виде.
    EntrySize,
    /// Сумма распакованных XML/JSON-частей.
    StructuredTotal,
    /// Сумма распакованного всего.
    Total,
    /// Коэффициент сжатия записи.
    CompressionRatio,
    /// Длина имени записи.
    NameLength,
}

impl fmt::Display for LimitKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FileSize => "размер файла",
            Self::Entries => "число записей в архиве",
            Self::EntrySize => "размер записи",
            Self::StructuredTotal => "сумма XML/JSON-частей",
            Self::Total => "сумма распакованного",
            Self::CompressionRatio => "коэффициент сжатия",
            Self::NameLength => "длина имени записи",
        })
    }
}

/// Вид нарушения структуры архива.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corruption {
    /// Нет записи конца каталога (EOCD) или файл короче её.
    NoEndOfCentralDirectory,
    /// Больше одной записи конца каталога или сигнатуры ZIP в комментарии архива.
    MultipleEndOfCentralDirectory,
    /// Многотомный архив.
    MultiDisk,
    /// Неверная запись ZIP64.
    BadZip64,
    /// Неверный центральный каталог.
    BadCentralDirectory,
    /// Неверный локальный заголовок записи.
    BadLocalHeader,
    /// Локальный заголовок не совпадает с центральным каталогом.
    HeaderMismatch,
    /// Данные перед первой записью (самораспаковывающийся архив, склейка файлов).
    DataBeforeFirstEntry,
    /// Записи перекрываются или между ними есть посторонние данные.
    OverlapOrGap,
    /// Неверный дескриптор данных (флаг 3).
    BadDataDescriptor,
    /// Шифрованная запись.
    Encrypted,
    /// Метод сжатия кроме stored (0) и deflate (8).
    UnsupportedMethod,
    /// Недопустимое имя записи (обход путей, абсолютный путь, управляющие символы, не UTF-8).
    BadName,
    /// Повторяющееся имя записи (в том числе с точностью до регистра).
    DuplicateName,
    /// Фактический размер или CRC не совпадает с заявленным, поток deflate повреждён.
    BadData,
    /// Нет обязательной части.
    MissingPart,
}

impl fmt::Display for Corruption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoEndOfCentralDirectory => "нет конца центрального каталога",
            Self::MultipleEndOfCentralDirectory => "несколько концов центрального каталога",
            Self::MultiDisk => "многотомный архив",
            Self::BadZip64 => "неверная запись ZIP64",
            Self::BadCentralDirectory => "неверный центральный каталог",
            Self::BadLocalHeader => "неверный локальный заголовок",
            Self::HeaderMismatch => "локальный заголовок не совпадает с каталогом",
            Self::DataBeforeFirstEntry => "данные перед первой записью",
            Self::OverlapOrGap => "записи перекрываются или разделены посторонними данными",
            Self::BadDataDescriptor => "неверный дескриптор данных",
            Self::Encrypted => "шифрованная запись",
            Self::UnsupportedMethod => "неподдерживаемый метод сжатия",
            Self::BadName => "недопустимое имя записи",
            Self::DuplicateName => "повторяющееся имя записи",
            Self::BadData => "данные записи повреждены",
            Self::MissingPart => "нет обязательной части",
        })
    }
}

/// Ошибка чтения или записи контейнера.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContainerError {
    /// Превышен лимит (код `limits_exceeded`).
    #[error("превышен лимит контейнера: {limit}")]
    LimitsExceeded {
        /// Какой лимит.
        limit: LimitKind,
        /// Имя части OPC, если нарушение относится к одной записи.
        part: Option<String>,
    },
    /// Файл повреждён или небезопасен (код `corrupted`).
    #[error("файл повреждён или небезопасен: {reason}")]
    Corrupted {
        /// Вид нарушения.
        reason: Corruption,
        /// Имя части OPC, если нарушение относится к одной записи.
        part: Option<String>,
    },
    /// Внутренний сбой при записи (не вина входных данных; код `internal`).
    #[error("внутренняя ошибка контейнера")]
    Internal {
        /// Имя части OPC, если сбой относится к одной записи.
        part: Option<String>,
    },
}

impl ContainerError {
    /// Код ошибки для интерфейса (`ErrorCode`, план этапа 1, раздел 3.3).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::LimitsExceeded { .. } => "limits_exceeded",
            Self::Corrupted { .. } => "corrupted",
            Self::Internal { .. } => "internal",
        }
    }

    pub(crate) fn limit(limit: LimitKind) -> Self {
        Self::LimitsExceeded { limit, part: None }
    }

    pub(crate) fn limit_in(limit: LimitKind, part: &str) -> Self {
        Self::LimitsExceeded {
            limit,
            part: Some(part.to_string()),
        }
    }

    pub(crate) fn internal(part: Option<&str>) -> Self {
        Self::Internal {
            part: part.map(str::to_string),
        }
    }

    pub(crate) fn corrupted(reason: Corruption) -> Self {
        Self::Corrupted { reason, part: None }
    }

    pub(crate) fn corrupted_in(reason: Corruption, part: &str) -> Self {
        Self::Corrupted {
            reason,
            part: Some(part.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(ContainerError::internal(None).code(), "internal");
        assert_eq!(ContainerError::internal(Some("a")).code(), "internal");
        assert_eq!(
            ContainerError::limit(LimitKind::Total).code(),
            "limits_exceeded"
        );
        assert_eq!(
            ContainerError::corrupted(Corruption::BadData).code(),
            "corrupted"
        );
    }
}
