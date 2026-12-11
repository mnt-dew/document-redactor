//! `rdk-layout` — раскладка страниц (пагинация).
//!
//! Требования: ТЗ 9, ED-1, ED-2, RISK-1, RISK-5; ADR-0001, ADR-0002.
//!
//! Этап 0, прототип P-1 (задачи S0-20, S0-21): ядро само формирует глифы по поставляемым
//! шрифтам, переносит строки и разбивает текст на страницы; интерфейс и PDF показывают
//! результат как есть (ADR-0001, вариант C). Все размеры — целые EMU.
//!
//! Модуль не зависит от Tauri и UI (ТЗ 4.4), не обращается к системным шрифтам и к сети.
#![forbid(unsafe_code)]

#[cfg(any(test, feature = "corpus"))]
pub mod corpus;
mod engine;
pub mod fonts;
mod shaping;
pub mod types;
pub mod units;

pub use engine::layout;
pub use fonts::{FaceId, FaceMetrics, FontSet, ResolvedFont, Substitution, font_set};
pub use shaping::{Measured, measure};
pub use types::{
    Align, LayoutCompat, LayoutRequest, LayoutResult, LineBox, PageGeometry, PageLayout,
    ParagraphInput, RunInput, Timings,
};
pub use units::Emu;

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "layout";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Ошибки раскладки. Сообщения — по-русски, без текста документа (NFR-5).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LayoutError {
    /// Неверные входные данные (код `invalid_argument`).
    #[error("неверные параметры раскладки: {0}")]
    InvalidArgument(String),
    /// Ошибка поставляемых шрифтов (код `font`).
    #[error("ошибка шрифта: {0}")]
    Font(String),
    /// Внутренняя ошибка раскладки (код `layout`).
    #[error("внутренняя ошибка раскладки: {0}")]
    Internal(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "layout");
        assert!(!VERSION.is_empty());
    }
}
