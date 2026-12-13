//! Ошибки чтения пакета DOCX (ADR-0005 п. 3, 6, 9; план этапа 1, раздел 3.3, `ErrorCode`).
//!
//! В сообщениях — код, вид нарушения и (в поле `part`, не в тексте) имя части OPC: без текста
//! документа и имени файла (NFR-5).

use rdk_model::container::ContainerError;
use std::fmt;

/// Нарушение при разборе XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XmlError {
    /// `<!DOCTYPE` (внешние сущности, «миллиард смехов»): `corrupted`.
    Doctype,
    /// XML не well-formed: `corrupted`.
    Malformed,
    /// Неизвестная сущность или неверная числовая ссылка: `corrupted`.
    BadEntity,
    /// Неопределённый префикс пространства имён: `corrupted`.
    UnboundPrefix,
    /// Кодировка части — не UTF-8/UTF-16: `unsupported_format`.
    UnsupportedEncoding,
    /// Глубина вложенности больше лимита: `limits_exceeded`.
    TooDeep,
    /// Атрибутов у элемента больше лимита: `limits_exceeded`.
    TooManyAttributes,
    /// Значение атрибута длиннее лимита: `limits_exceeded`.
    AttributeTooLong,
    /// Текстовый узел длиннее лимита: `limits_exceeded`.
    TextTooLong,
    /// `mc:MustUnderstand` требует непонятного пространства имён: `unsupported_format` (ADR-0008).
    MustUnderstand,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Doctype => "объявление DOCTYPE запрещено",
            Self::Malformed => "XML повреждён",
            Self::BadEntity => "недопустимая сущность или ссылка на символ",
            Self::UnboundPrefix => "неопределённый префикс пространства имён",
            Self::UnsupportedEncoding => "кодировка части не UTF-8 и не UTF-16",
            Self::TooDeep => "слишком глубокая вложенность XML",
            Self::TooManyAttributes => "слишком много атрибутов у элемента",
            Self::AttributeTooLong => "слишком длинное значение атрибута",
            Self::TextTooLong => "слишком длинный текстовый узел",
            Self::MustUnderstand => "документ требует возможностей, которые не поддерживаются",
        })
    }
}

/// Нарушение структуры пакета OPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpcProblem {
    /// Нет `[Content_Types].xml`, `_rels/.rels` или части, на которую ведёт связь.
    MissingPart,
    /// Нет связи `officeDocument` в `_rels/.rels`.
    NoMainDocument,
    /// Несколько связей `officeDocument`.
    AmbiguousMainDocument,
    /// Неверный корневой элемент или обязательный атрибут части OPC.
    BadStructure,
    /// Недопустимый путь части или цель связи.
    BadPartName,
    /// Две части с одним именем (без учёта регистра и формы Unicode).
    DuplicatePart,
    /// Повторяющийся `Id` связи.
    DuplicateRelationshipId,
    /// У части нет типа содержимого.
    NoContentType,
}

impl fmt::Display for OpcProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingPart => "нет обязательной части пакета",
            Self::NoMainDocument => "в пакете нет основной части документа",
            Self::AmbiguousMainDocument => "в пакете несколько основных частей документа",
            Self::BadStructure => "неверная структура части пакета",
            Self::BadPartName => "недопустимое имя части или цель связи",
            Self::DuplicatePart => "повторяющееся имя части",
            Self::DuplicateRelationshipId => "повторяющийся идентификатор связи",
            Self::NoContentType => "у части нет типа содержимого",
        })
    }
}

/// Формат, который приложение не читает (`unsupported_format`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedFormat {
    /// OLE-контейнер вместо ZIP: зашифрованный паролем документ или старый формат `.doc`.
    OleContainer,
    /// Документ с макросами (`.docm`).
    MacroEnabled,
    /// Основная часть — не документ Word (шаблон, другой тип содержимого).
    NotWordDocument,
    /// Кодировка XML-части не UTF-8/UTF-16.
    Encoding,
    /// Документ требует (`mc:MustUnderstand`) возможностей, которых приложение не понимает.
    MustUnderstand,
}

impl UnsupportedFormat {
    /// Понятное пользователю сообщение (без имени файла и текста документа).
    #[must_use]
    pub fn message(&self) -> &'static str {
        match self {
            Self::OleContainer => {
                "Файл зашифрован паролем или сохранён в старом формате .doc и не может быть \
                 открыт как DOCX. Снимите пароль в Word либо преобразуйте документ в .docx."
            }
            Self::MacroEnabled => {
                "Документы с макросами (.docm) не поддерживаются. Сохраните документ в Word как \
                 .docx (без макросов) и откройте снова."
            }
            Self::NotWordDocument => {
                "Основная часть файла не является документом Word (возможно, это шаблон или файл \
                 другого типа). Сохраните документ в Word как .docx."
            }
            Self::Encoding => {
                "Часть документа записана в неподдерживаемой кодировке. Пересохраните документ в \
                 Word как .docx."
            }
            Self::MustUnderstand => {
                "Документ требует возможностей Word, которые приложение не поддерживает, и не может \
                 быть открыт без искажений. Сохраните документ в Word без них и откройте снова."
            }
        }
    }
}

/// Лимит содержимого документа (ADR-0005 п. 4), `limits_exceeded`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentLimit {
    /// Абзацев больше 200 000.
    Paragraphs,
    /// Элементов содержимого абзацев больше предела (память разбора, ADR-0005 п. 5).
    Atoms,
    /// Всего блоков, строк и ячеек таблиц больше предела.
    Elements,
    /// Сносок больше предела.
    Footnotes,
}

impl fmt::Display for ContentLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Paragraphs => "число абзацев",
            Self::Atoms => "число элементов содержимого",
            Self::Elements => "число элементов таблиц",
            Self::Footnotes => "число сносок",
        })
    }
}

/// Ошибка чтения пакета DOCX.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DocxError {
    /// Ошибка ZIP-контейнера (`limits_exceeded`, `corrupted`, `internal`).
    #[error(transparent)]
    Container(#[from] ContainerError),
    /// Формат не поддерживается (`unsupported_format`).
    #[error("{}", .0.message())]
    Unsupported(UnsupportedFormat),
    /// Ошибка разбора XML-части.
    #[error("часть пакета не прочитана: {error}")]
    Xml {
        /// Вид нарушения.
        error: XmlError,
        /// Имя части OPC (в сообщение не выводится).
        part: Option<String>,
    },
    /// Превышен лимит содержимого документа (`limits_exceeded`).
    #[error("превышен лимит документа: {0}")]
    Limit(ContentLimit),
    /// Нарушена структура пакета OPC (`corrupted`).
    #[error("файл повреждён: {problem}")]
    Opc {
        /// Вид нарушения.
        problem: OpcProblem,
        /// Имя части OPC (в сообщение не выводится).
        part: Option<String>,
    },
}

impl DocxError {
    /// Код ошибки для интерфейса (`ErrorCode`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Container(e) => e.code(),
            Self::Unsupported(_) => "unsupported_format",
            Self::Xml { error, .. } => match error {
                XmlError::UnsupportedEncoding => "unsupported_format",
                XmlError::TooDeep
                | XmlError::TooManyAttributes
                | XmlError::AttributeTooLong
                | XmlError::TextTooLong => "limits_exceeded",
                _ => "corrupted",
            },
            Self::Limit(_) => "limits_exceeded",
            Self::Opc { .. } => "corrupted",
        }
    }

    pub(crate) fn opc(problem: OpcProblem, part: &str) -> Self {
        Self::Opc {
            problem,
            part: Some(part.to_string()),
        }
    }

    pub(crate) fn xml(error: XmlError, part: &str) -> Self {
        if error == XmlError::UnsupportedEncoding {
            return Self::Unsupported(UnsupportedFormat::Encoding);
        }
        if error == XmlError::MustUnderstand {
            return Self::Unsupported(UnsupportedFormat::MustUnderstand);
        }
        Self::Xml {
            error,
            part: Some(part.to_string()),
        }
    }
}
