//! `rdk-model` — модель документа (дерево СЕ), сериализация .rdk.
//!
//! Требования: ТЗ 5.1–5.2, MODEL-1…MODEL-8; решения — ADR-0006 (дерево СЕ), ADR-0007 (`.rdk`).
//!
//! Этап 1, S1-05: типы модели, инварианты `Document::validate()`, `IdSource`, профиль
//! оформления ГОСТ по умолчанию и `resolve()` итоговых свойств. Модуль не зависит от Tauri
//! и UI (ТЗ 4.4).
#![forbid(unsafe_code)]

pub mod card;
pub mod ce;
pub mod container;
pub mod document;
pub mod edit;
pub mod ids;
pub mod inline;
pub mod link;
pub mod numbering;
pub mod props;
pub mod rdk;
pub mod source;
pub mod style;
pub mod validate;

pub use card::{CardLinks, DocKind, DocStatus, DocumentCard, PartyExtract, PartyKind};
pub use ce::{
    Ce, CeKind, CeNumber, CeStatus, Cell, DocRef, InsertStyle, NumberFormat, NumberSeparator,
    NumberSource, NumberSuffix, NumberWord, VMerge,
};
pub use document::{
    Document, FORMAT_VERSION, HeaderFooter, HfRefs, LayoutCompat, MAX_PAGE_SIDE, Margins,
    Orientation, PageSetup, Part, Place, SectionSetup,
};
pub use ids::{AssetId, CeId, HfId, IdSource, RandomIds, SeqIds, StyleId};
pub use inline::{FieldKind, Inline, canonicalize};
pub use numbering::{LettersOverflow, NumberingRules, RussianAlphabet};
pub use props::{
    EMU_PER_MM, Emu, Highlight, LineRule, LineSpacing, ParagraphProps, ResolvedParagraph,
    ResolvedRun, RunProps, TextAlign, Underline, VertAlign, mm,
};
pub use rdk::{Asset, RdkError, RdkFile, RdkRead, RdkWarning};
pub use source::{
    AutoNumber, ImportWarning, ImportWarningCode, RdkBookmark, SectionBreak, SourceBlock,
    SourceCell, SourceDocument, SourceFootnote, SourceHeaderFooter, SourceHfRefs, SourceParagraph,
    SourceRow, SourceSection, SourceTable,
};
pub use style::{Style, StyleKind, StyleProfile};
pub use validate::{Invariant, Rule};

/// Имя модуля ядра (каталог в `crates/`).
pub const MODULE_NAME: &str = "model";

/// Версия модуля (общая версия рабочего пространства).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        assert_eq!(MODULE_NAME, "model");
        assert!(!VERSION.is_empty());
    }
}
