//! `rdk-io-docx` — импорт и экспорт .docx.
//!
//! Требования: IO-1, IO-2, IO-6, IO-7, SHELL-4.
//!
//! Сейчас: пакет OPC, безопасное чтение XML (S1-10), стили и форматирование (S1-11), отрисовщик
//! нумерации (S1-12), содержимое документа: тело, сноски, колонтитулы, изображения, исправления
//! (S1-13, S1-14). Экспорт (S1-20) — следующая задача.
//! Модуль не зависит от Tauri и UI
//! (ТЗ 4.4).
#![forbid(unsafe_code)]

pub mod body;
pub mod compat;
pub mod error;
pub mod image;
pub mod mc;
pub mod numbering;
pub mod opc;
pub mod props;
pub mod read;
pub mod styles;
pub mod warnings;
pub mod xml;

pub use body::TrackedChanges;
pub use compat::read_compat;
pub use error::{ContentLimit, DocxError, OpcProblem, UnsupportedFormat, XmlError};
pub use numbering::{
    Numbering, NumberingRenderer, NumberingWarning, NumberingWarningCode, ParagraphNum,
    RenderedNumber, Suff, read_numbering,
};
pub use opc::{OpcWarning, Package, Relationship, Target};
pub use props::{
    NumRef, ParsedPPr, ParsedRPr, PropsReport, ThemeFonts, read_ppr, read_rpr, read_theme_fonts,
};
pub use read::{DocxImport, DocxReadOptions, read_docx};
pub use styles::{
    ImportedStyles, NumberingStyle, StyleWarning, StyleWarningCode, normalize_style_id, read_styles,
};

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "io_docx";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "io_docx");
        assert!(!VERSION.is_empty());
    }
}
