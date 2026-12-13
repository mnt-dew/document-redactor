//! Структурная единица (СЕ) — узел дерева документа (MODEL-1, MODEL-3; ADR-0006 п. 1–3, 11).

use serde::{Deserialize, Serialize};

use crate::ids::{CeId, StyleId};
use crate::inline::Inline;
use crate::props::{Emu, ParagraphProps, RunProps};

/// Вид СЕ (план этапа 1, раздел 3.3).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CeKind {
    /// Заголовок документа (вид и название).
    Title,
    /// Шапка: место, дата, номер.
    Header,
    /// Преамбула (п. 9 Приказа № 222: в подсчёт абзацев не входит, MODEL-5).
    Preamble,
    /// Раздел, глава, статья, подраздел (слово — в `CeNumber.word`).
    Section,
    Point,
    Subpoint,
    /// Абзац — лист дерева с inline-содержимым.
    Paragraph,
    Table,
    /// Строка таблицы (СЕ по ТЗ 1.3, R14).
    TableRow,
    /// Графа таблицы (СЕ по ТЗ 1.3, R14).
    TableColumn,
    /// Сноска — только в `Document.footnotes`.
    Footnote,
    Appendix,
    /// Реквизиты и подписи сторон.
    Signatures,
    /// Не распознано (PARSE-3), всегда с находкой распознавания.
    Other,
}

/// Статус СЕ (MODEL-3, MODEL-4).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CeStatus {
    /// Действует.
    #[default]
    Active,
    /// Утратил силу: СЕ и её текст остаются в дереве (MODEL-4).
    Repealed,
    /// Исключён.
    Excluded,
}

impl CeStatus {
    fn is_active(&self) -> bool {
        *self == Self::Active
    }
}

/// Ряд номера.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberFormat {
    /// «3».
    Decimal,
    /// Многоуровневый «2.3.1».
    DecimalMulti,
    /// «а», «б» (п. 19 Приказа № 222).
    RussianLower,
    RussianUpper,
    LatinLower,
    /// «A», «B» (`upperLetter` Word).
    LatinUpper,
    /// «IV» (главы, п. 17).
    RomanUpper,
    RomanLower,
    /// Номер-вставка «5(1)» (п. 53 Приказа № 222).
    Insert,
    Other,
}

/// Знак после номера.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberSuffix {
    #[serde(rename = ".")]
    Dot,
    #[serde(rename = ")")]
    Paren,
    #[serde(rename = "")]
    None,
}

/// Вид записи номера-вставки (п. 53 Приказа № 222; ED-3).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InsertStyle {
    /// «5(1)».
    Brackets,
    /// «5» с надстрочным «1».
    Superscript,
}

/// Что стоит после номера (как `w:suff`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberSeparator {
    Tab,
    Space,
    None,
}

/// Слово перед номером: «Глава I», «Статья 1».
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberWord {
    Razdel,
    Glava,
    Statya,
    Podrazdel,
    Punkt,
}

/// Происхождение номера — справочное поле: экспорт его не учитывает, в сравнение
/// структуры не входит (ADR-0006 п. 3).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberSource {
    /// Автонумерация Word.
    Auto,
    /// Набран вручную.
    Manual,
}

/// Номер СЕ — её свойство, в тексте абзаца номера нет (MODEL-3, ED-3; ADR-0006 п. 3).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CeNumber {
    /// Каноническая запись как есть: «2.3», «а», «IV»; вставка — всегда «5(1)».
    pub text: String,
    pub format: NumberFormat,
    pub suffix: NumberSuffix,
    /// Только при `format = insert`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_style: Option<InsertStyle>,
    /// Ряд основы номера-вставки: «в(1)» — `russianLower`, «IV(1)» — `romanUpper` (п. 53
    /// относится к любым СЕ). Только при `format = insert`, не `insert` и не `other`;
    /// нет поля — основа десятичная («5(1)», «2.3(1)»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_base_format: Option<NumberFormat>,
    pub separator: NumberSeparator,
    /// Оформление самого номера, если отличается от абзаца.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_props: Option<RunProps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<NumberWord>,
    pub source: NumberSource,
}

/// Ссылка на изменяющий документ, установивший текущую редакцию СЕ (MODEL-3; с этапа 3).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DocRef {
    pub doc_id: String,
    pub label: String,
}

/// Вертикальное объединение ячеек (`w:vMerge`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VMerge {
    /// Начало объединения.
    Restart,
    /// Продолжение: ячейка под началом той же ширины.
    Continue,
}

/// Ячейка строки таблицы (ADR-0006 п. 11). Сама ячейка не СЕ, её содержимое —
/// СЕ `paragraph`/`table` с UUID.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cell {
    /// Число граф сетки, которые занимает ячейка.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub grid_span: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v_merge: Option<VMerge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<Ce>,
}

/// Узел дерева СЕ (ADR-0006 п. 1). Какие поля допустимы для какого вида, проверяет
/// [`crate::Document::validate`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ce {
    pub id: CeId,
    pub kind: CeKind,
    /// Только у `section`, `point`, `subpoint`, `appendix`, `tableRow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<CeNumber>,
    #[serde(default, skip_serializing_if = "CeStatus::is_active")]
    pub status: CeStatus,
    /// Наименование — только у `section`, `appendix` (R18); в подсчёт абзацев не входит.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<Vec<Inline>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<DocRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<StyleId>,
    #[serde(default, skip_serializing_if = "ParagraphProps::is_empty")]
    pub props: ParagraphProps,
    /// Ширина графы — только у `tableColumn` (сетка таблицы; дополнение к ADR-0006 п. 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Emu>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Ce>,
    /// Только у `paragraph` (обязательно, может быть пустым).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Vec<Inline>>,
    /// Только у `tableRow` (обязательно).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<Vec<Cell>>,
}

impl Ce {
    /// Пустая СЕ вида `kind` без номера, оформления и потомков.
    pub fn new(id: CeId, kind: CeKind) -> Self {
        Self {
            id,
            kind,
            number: None,
            status: CeStatus::Active,
            heading: None,
            changed_by: None,
            style: None,
            props: ParagraphProps::default(),
            width: None,
            children: Vec::new(),
            content: None,
            cells: None,
        }
    }

    /// Абзац с содержимым.
    pub fn paragraph(id: CeId, content: Vec<Inline>) -> Self {
        Self {
            content: Some(content),
            ..Self::new(id, CeKind::Paragraph)
        }
    }

    /// СЕ с потомками.
    pub fn with_children(id: CeId, kind: CeKind, children: Vec<Ce>) -> Self {
        Self {
            children,
            ..Self::new(id, kind)
        }
    }

    /// Лист в смысле разделов документа (ADR-0006 п. 10): абзац или таблица.
    pub fn is_section_leaf(&self) -> bool {
        matches!(self.kind, CeKind::Paragraph | CeKind::Table)
    }
}

const fn one() -> u16 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)] // сигнатура skip_serializing_if
fn is_one(v: &u16) -> bool {
    *v == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{IdSource, SeqIds};

    #[test]
    fn defaults_are_omitted() {
        let mut ids = SeqIds::new();
        let mut p = Ce::with_children(
            ids.next_id(),
            CeKind::Point,
            vec![Ce::paragraph(ids.next_id(), vec![Inline::text("Текст.")])],
        );
        p.number = Some(CeNumber {
            text: "1".to_owned(),
            format: NumberFormat::Decimal,
            suffix: NumberSuffix::Dot,
            insert_style: None,
            insert_base_format: None,
            separator: NumberSeparator::Tab,
            run_props: None,
            word: None,
            source: NumberSource::Manual,
        });
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"id":"00000000-0000-4000-8000-000000000001","kind":"point","#,
                r#""number":{"text":"1","format":"decimal","suffix":".","separator":"tab","source":"manual"},"#,
                r#""children":[{"id":"00000000-0000-4000-8000-000000000002","kind":"paragraph","#,
                r#""content":[{"t":"text","text":"Текст."}]}]}"#
            )
        );
        assert_eq!(serde_json::from_str::<Ce>(&json).unwrap(), p);
        assert!(
            serde_json::from_str::<Ce>(
                r#"{"id":"00000000-0000-4000-8000-000000000001","kind":"point","extra":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn cell_grid_span_default() {
        let c = Cell {
            grid_span: 1,
            v_merge: None,
            content: Vec::new(),
        };
        assert_eq!(serde_json::to_string(&c).unwrap(), "{}");
        let c: Cell = serde_json::from_str(r#"{"gridSpan":2,"vMerge":"restart"}"#).unwrap();
        assert_eq!(c.grid_span, 2);
        assert_eq!(c.v_merge, Some(VMerge::Restart));
    }
}
