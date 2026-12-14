//! `rdk-io-pdf` — импорт текстового PDF и экспорт в PDF.
//!
//! Требования: IO-3, IO-8, CONS-3, SHELL-4.
//!
//! Этап 0, прототип P-1 (S0-24; RISK-1, IO-8; ADR-0001, ADR-0002): экспорт готовой раскладки
//! [`rdk_layout`] в PDF — [`export_pdf`]. Строки, их координаты, межсловные интервалы
//! и глифы берутся из раскладки ядра, собственной раскладки здесь нет. Шрифты — поставляемые
//! (ADR-0002), встраиваются подмножествами (Type0 / CIDFontType2 с ToUnicode).
//!
//! Модуль не зависит от Tauri и UI (ТЗ 4.4), не пишет файлов (байты PDF возвращаются
//! вызывающему) и не логирует текст документа (NFR-5).
#![forbid(unsafe_code)]

mod export;
mod fonts;
mod sfnt;

pub use export::{export_pdf, is_invisible};

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "io_pdf";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Ошибки экспорта в PDF. Сообщения — по-русски, без текста документа (NFR-5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PdfError {
    /// Ошибка раскладки или поставляемых шрифтов.
    #[error(transparent)]
    Layout(#[from] rdk_layout::LayoutError),
    /// Раскладка не соответствует абзацам документа (строка ссылается на неизвестный абзац
    /// или выходит за его текст).
    #[error("раскладка не соответствует документу: {0}")]
    Mismatch(&'static str),
    /// Не удалось подготовить шрифт для встраивания.
    #[error("ошибка встраивания шрифта: {0}")]
    Font(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "io_pdf");
        assert!(!VERSION.is_empty());
    }
}
