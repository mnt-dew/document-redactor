//! `rdk-parser` — распознавание структуры документа (нумерация, разделы, абзацы).
//!
//! Требования: ТЗ 6.5, PARSE-1…PARSE-4. Модуль не зависит от Tauri и UI (ТЗ 4.4).
//!
//! S1-15 (блок E): номера, набранные вручную ([`numbers`], [`paragraph`]), признаки абзаца
//! ([`features`]) и разбор документа ([`analysis`]). Дерево СЕ — S1-16.
#![forbid(unsafe_code)]

pub mod analysis;
pub mod features;
pub mod numbers;
pub mod paragraph;

pub use analysis::{Analysis, AnalyzedParagraph, Finding, FindingCode, analyze, analyze_paragraph};
pub use features::{ParagraphFeatures, paragraph_features};
pub use numbers::{ParsedNumber, Split, parse_auto_label, split_number};
pub use paragraph::{SplitParagraph, split_paragraph};

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "parser";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "parser");
        assert!(!VERSION.is_empty());
    }
}
