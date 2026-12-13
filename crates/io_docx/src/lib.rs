//! `rdk-io-docx` — импорт и экспорт .docx.
//!
//! Требования: IO-1, IO-2, IO-6, IO-7, SHELL-4.
//!
//! Сейчас: пакет OPC и безопасное чтение XML (S1-10, ADR-0005, ADR-0008). Содержимое
//! документа (S1-11…S1-14) и экспорт (S1-20) — следующие задачи. Модуль не зависит от Tauri и UI
//! (ТЗ 4.4).
#![forbid(unsafe_code)]

pub mod error;
pub mod opc;
pub mod xml;

pub use error::{DocxError, OpcProblem, UnsupportedFormat, XmlError};
pub use opc::{OpcWarning, Package, Relationship, Target};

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
