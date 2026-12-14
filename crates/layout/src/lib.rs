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
mod glyphs;
mod session;
mod shaping;
pub mod types;
pub mod units;

pub use engine::{StrutStyle, layout, paragraph_strut};
pub use fonts::{FaceId, FaceMetrics, FontSet, ResolvedFont, Substitution, font_set};
pub use glyphs::{GlyphStyle, ParagraphGlyphs, ShapedGlyph, paragraph_glyphs};
pub use session::LayoutSession;
pub use shaping::{Measured, measure};
pub use types::{
    Align, LayoutCompat, LayoutDelta, LayoutPatch, LayoutRequest, LayoutResult, LineBox, LineFont,
    PageGeometry, PageLayout, ParagraphInput, RunInput, Timings,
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

    fn run(text: &str, family: &str, size: u16, bold: bool) -> RunInput {
        RunInput {
            text: text.to_owned(),
            font_family: family.to_owned(),
            size_half_pt: size,
            bold,
            italic: false,
        }
    }

    fn paragraph(runs: Vec<RunInput>) -> ParagraphInput {
        ParagraphInput {
            id: "p".to_owned(),
            runs,
            align: Align::Left,
            first_line_indent_emu: 0,
            line_spacing240: 240,
            space_before_emu: 0,
            space_after_emu: 0,
        }
    }

    #[test]
    fn strut_is_first_run_with_text_or_default() {
        let p = paragraph(vec![
            run("", "Arial", 20, false),
            run("а", "Courier New", 24, true),
        ]);
        let s = paragraph_strut(&p);
        assert_eq!(
            (s.font_family, s.size_half_pt, s.bold),
            ("Courier New", 24, true)
        );
        let p = paragraph(vec![run("", "Arial", 20, false)]);
        assert_eq!(paragraph_strut(&p).font_family, "Arial");
        // Пустой абзац без фрагментов — профиль ГОСТ: Times New Roman 14 (ТЗ 9).
        let empty = paragraph(Vec::new());
        let s = paragraph_strut(&empty);
        assert_eq!(
            (s.font_family, s.size_half_pt, s.bold, s.italic),
            ("Times New Roman", 28, false, false)
        );
    }
}
