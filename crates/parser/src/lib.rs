//! `rdk-parser` — распознавание структуры документа (нумерация, разделы, абзацы).
//!
//! Требования: ТЗ 6.5, PARSE-1…PARSE-4. Модуль не зависит от Tauri и UI (ТЗ 4.4).
//!
//! S1-15 (блок E): номера, набранные вручную ([`numbers`], [`paragraph`]), признаки абзаца
//! ([`features`]) и разбор документа ([`analysis`]); S1-16 — дерево СЕ ([`tree`]), восстановление
//! UUID по карте структуры ([`idmap`]) и текстовый вид дерева ([`outline`]).
#![forbid(unsafe_code)]

pub mod analysis;
pub mod features;
pub mod idmap;
pub mod numbers;
pub mod outline;
pub mod paragraph;
pub(crate) mod roles;
pub mod tree;

pub use analysis::{Analysis, AnalyzedParagraph, Finding, FindingCode, analyze, analyze_paragraph};
pub use features::{ParagraphFeatures, paragraph_features};
pub use idmap::{MapEntry, StructureMap};
pub use numbers::{ParsedNumber, Split, parse_auto_label, split_number};
pub use outline::outline;
pub use paragraph::{SplitParagraph, cut_prefix, split_paragraph};
pub use tree::{BuildError, BuildFinding, BuildOptions, Built, build_tree};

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
