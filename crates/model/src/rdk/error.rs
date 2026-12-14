//! Ошибки формата `.rdk` (ADR-0007 п. 3–5). Коды для интерфейса — `limits_exceeded`,
//! `corrupted`, `newer_format`, `invalid_argument`, `internal` (план этапа 1, раздел 3.3).
//!
//! Сообщения (`Display`) не содержат текста документа и имён файлов (NFR-5): только вид
//! нарушения и UUID СЕ. Поле `Corrupted.part` — имя записи из недоверенного файла, в `Display`
//! оно не входит.

use std::fmt;

use crate::container::ContainerError;
use crate::validate::Invariant;

/// Сколько нарушений инвариантов хранится в ошибке (остальные только считаются).
pub const MAX_VIOLATIONS: usize = 64;

/// Что не так с JSON (без текста документа).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonProblem {
    /// Синтаксическая ошибка (в том числе превышена глубина вложенности).
    Syntax,
    /// JSON оборван.
    UnexpectedEnd,
    /// Лишнее поле, которого нет в формате.
    UnknownField,
    /// Нет обязательного поля.
    MissingField,
    /// Значение неверного типа или вне допустимых значений.
    InvalidValue,
}

impl fmt::Display for JsonProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "синтаксическая ошибка JSON",
            Self::UnexpectedEnd => "JSON оборван",
            Self::UnknownField => "лишнее поле",
            Self::MissingField => "нет обязательного поля",
            Self::InvalidValue => "неверное значение",
        })
    }
}

/// Вид нарушения структуры `.rdk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corruption {
    /// `mimetype` не первая запись или имеет другое содержимое.
    BadMimetype,
    /// Запись вне состава контейнера (ADR-0007 п. 1): не `mimetype`, не JSON-часть и не `assets/…`.
    UnexpectedEntry,
    /// JSON-часть не разбирается.
    Json(JsonProblem),
    /// `formatVersion` в частях разный.
    VersionMismatch,
    /// Версия старее текущей, а миграции для неё нет.
    UnsupportedVersion,
    /// Миграция не смогла преобразовать данные.
    MigrationFailed,
    /// Имя вложения не вида `<sha256>.<ext>`.
    AssetNameInvalid,
    /// SHA-256 содержимого вложения не совпадает с именем.
    AssetHashMismatch,
}

impl fmt::Display for Corruption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMimetype => f.write_str("запись mimetype неверна или не первая"),
            Self::UnexpectedEntry => f.write_str("посторонняя запись в контейнере"),
            Self::Json(p) => p.fmt(f),
            Self::VersionMismatch => f.write_str("версии формата частей различаются"),
            Self::UnsupportedVersion => f.write_str("версия формата не поддерживается"),
            Self::MigrationFailed => f.write_str("не удалось преобразовать старую версию формата"),
            Self::AssetNameInvalid => f.write_str("недопустимое имя вложения"),
            Self::AssetHashMismatch => f.write_str("содержимое вложения не совпадает с хэшем"),
        }
    }
}

/// Нарушения инвариантов модели в одной части.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violations {
    /// Часть: `document.json`, `meta.json`, `styles.json`.
    pub part: &'static str,
    /// Сколько всего найдено нарушений.
    pub total: usize,
    /// Первые [`MAX_VIOLATIONS`] нарушений.
    pub items: Vec<Invariant>,
}

impl Violations {
    pub(crate) fn new(part: &'static str, mut items: Vec<Invariant>) -> Self {
        let total = items.len();
        items.truncate(MAX_VIOLATIONS);
        Self { part, total, items }
    }
}

impl fmt::Display for Violations {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: нарушений {}", self.part, self.total)?;
        for (i, v) in self.items.iter().take(3).enumerate() {
            f.write_str(if i == 0 { " (" } else { ", " })?;
            write!(f, "{v}")?;
        }
        if !self.items.is_empty() {
            f.write_str(if self.total > 3 { ", …)" } else { ")" })?;
        }
        Ok(())
    }
}

/// Ошибка записи или чтения `.rdk`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RdkError {
    /// Ошибка контейнера: лимиты или структура ZIP (`limits_exceeded`, `corrupted`).
    #[error(transparent)]
    Container(#[from] ContainerError),
    /// Нарушена структура `.rdk` (`corrupted`).
    #[error("файл повреждён: {reason}")]
    Corrupted {
        /// Вид нарушения.
        reason: Corruption,
        /// Имя записи контейнера, если нарушение относится к одной записи. Имя берётся из
        /// недоверенного файла (для вложений — любая строка автора): не выводить в интерфейс и
        /// журнал как есть, обрезать (NFR-5).
        part: Option<String>,
    },
    /// Файл создан более новой версией «Редакции» (`newer_format`).
    #[error("Файл создан более новой версией „Редакции“")]
    NewerFormat {
        /// Версия формата в файле.
        found: u32,
        /// Наибольшая поддерживаемая версия.
        supported: u32,
    },
    /// Прочитанная модель не прошла `validate()` (`corrupted`).
    #[error("файл повреждён: нарушены инварианты модели ({0})")]
    Invalid(Violations),
    /// Записываемая модель не проходит `validate()` (`invalid_argument`): такой файл потом не
    /// откроется (NFR-3).
    #[error("модель документа некорректна ({0})")]
    InvalidModel(Violations),
    /// Имя вложения при записи не соответствует SHA-256 его содержимого (`invalid_argument`).
    #[error("имя вложения не соответствует его содержимому")]
    AssetMismatch,
    /// Внутренний сбой (`internal`).
    #[error("внутренняя ошибка формата .rdk")]
    Internal,
}

impl RdkError {
    /// Код ошибки для интерфейса (`ErrorCode`, план этапа 1, раздел 3.3).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Container(e) => e.code(),
            Self::Corrupted { .. } | Self::Invalid(_) => "corrupted",
            Self::NewerFormat { .. } => "newer_format",
            Self::InvalidModel(_) | Self::AssetMismatch => "invalid_argument",
            Self::Internal => "internal",
        }
    }

    pub(crate) fn corrupted(reason: Corruption, part: &str) -> Self {
        Self::Corrupted {
            reason,
            part: Some(part.to_owned()),
        }
    }
}

/// Предупреждение при чтении (ADR-0007 п. 4); файл при этом открывается.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RdkWarning {
    /// Вложение без ссылок из документа отброшено.
    AssetUnreferenced(crate::ids::AssetId),
    /// Ссылка на отсутствующее вложение: интерфейс показывает заглушку-изображение.
    AssetMissing(crate::ids::AssetId),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let c = |reason| RdkError::Corrupted { reason, part: None };
        assert_eq!(c(Corruption::BadMimetype).code(), "corrupted");
        assert_eq!(
            RdkError::NewerFormat {
                found: 2,
                supported: 1
            }
            .code(),
            "newer_format"
        );
        assert_eq!(RdkError::AssetMismatch.code(), "invalid_argument");
        assert_eq!(RdkError::Internal.code(), "internal");
        assert_eq!(
            RdkError::Invalid(Violations::new("document.json", Vec::new())).code(),
            "corrupted"
        );
    }

    #[test]
    fn newer_format_message() {
        let e = RdkError::NewerFormat {
            found: 9,
            supported: 1,
        };
        assert_eq!(e.to_string(), "Файл создан более новой версией „Редакции“");
    }
}
