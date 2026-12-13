//! Инварианты дерева СЕ — `Document::validate()` по таблице ADR-0006.
//!
//! Сообщения об ошибках не содержат текста документа (NFR-5): только правило и UUID СЕ.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use unicode_normalization::is_nfc;

use crate::card::DocumentCard;
use crate::ce::{Ce, CeKind, CeNumber, DocRef, NumberFormat, VMerge};
use crate::document::{Document, MAX_PAGE_SIDE, Orientation, PageSetup, Part};
use crate::ids::{AssetId, CeId};
use crate::inline::{FieldKind, Inline, same_format};
use crate::props::{Emu, LineRule, ParagraphProps, RunProps, mm};
use crate::style::{StyleKind, StyleProfile};

/// Предельная вложенность `section` в `section` (ADR-0006, таблица инвариантов).
pub const MAX_SECTION_DEPTH: u32 = 4;
/// Предельная вложенность `subpoint` в `subpoint`.
pub const MAX_SUBPOINT_DEPTH: u32 = 4;
/// Предельная вложенность `appendix` в `appendix` (приложение к приложению, п. 23 Приказа № 222).
pub const MAX_APPENDIX_DEPTH: u32 = 3;
/// Предельная вложенность таблиц (таблица в ячейке таблицы).
pub const MAX_TABLE_DEPTH: u32 = 4;

/// Предельная длина (поле, отступ, интервал, ширина графы, высота строки): 10 ширин A4.
/// Защита от враждебных значений: `validate()` — единственный барьер при чтении .rdk
/// (ADR-0007 п. 3.5); реальные значения в сотни раз меньше.
pub const MAX_LENGTH: Emu = MAX_PAGE_SIDE;
/// Предельный кегль в полупунктах (максимум `w:sz` в OOXML: 1638 пт).
pub const MAX_FONT_SIZE: u16 = 3276;
/// Предельный множитель межстрочного интервала `auto` в 240-х долях строки (10 строк).
pub const MAX_LINE_AUTO: i32 = 2400;
/// Предельная сторона изображения: 10 высот страницы A4.
pub const MAX_IMAGE_SIDE: Emu = 10 * mm(297);

/// Нарушенное правило.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// UUID встречается дважды (во всём документе, включая сноски, колонтитулы и ячейки).
    DuplicateId,
    /// Вид потомка недопустим для родителя.
    ChildNotAllowed,
    /// Нарушен порядок зон: заголовок → шапка → преамбула → основная часть → завершение.
    ZoneOrder,
    /// `title`, `header`, `preamble` или `signatures` больше одного на уровне.
    ZoneDuplicate,
    /// Нет обязательных потомков.
    ChildrenMissing,
    /// Первый потомок пункта или подпункта — не абзац.
    FirstChildNotParagraph,
    /// У `section` или `appendix` нет ни наименования, ни потомков.
    EmptySection,
    /// Превышена вложенность `section` (≤ 4).
    SectionTooDeep,
    /// Превышена вложенность `subpoint` (≤ 4).
    SubpointTooDeep,
    /// Превышена вложенность `appendix` (≤ 3).
    AppendixTooDeep,
    /// Превышена вложенность таблиц (≤ 4).
    TableTooDeep,
    /// Номер у вида, которому он не положен.
    NumberNotAllowed,
    /// Пустой текст номера.
    NumberEmpty,
    /// `insert_style` при `format`, отличном от `insert`.
    InsertStyleWithoutInsert,
    /// `insert_base_format` при `format`, отличном от `insert`.
    InsertBaseWithoutInsert,
    /// `insert_base_format` = `insert`, `other`, `decimal` или `decimalMulti` (десятичная
    /// основа — каноническое отсутствие поля).
    InsertBaseInvalid,
    /// `text` не разбирается в заданных `format` и `insert_base_format` (кроме `other`).
    NumberTextInvalid,
    /// Наименование у вида, которому оно не положено.
    HeadingNotAllowed,
    /// `content` есть не у абзаца или нет у абзаца.
    ContentMismatch,
    /// `cells` есть не у строки таблицы или нет у строки.
    CellsMismatch,
    /// `width` есть не у графы таблицы или не положительна.
    WidthMismatch,
    /// Потомки у листа (`paragraph`, `tableRow`, `tableColumn`).
    LeafHasChildren,
    /// Графы таблицы не идут перед строками.
    TableOrder,
    /// Сумма `grid_span` ячеек строки не равна числу граф (или `grid_span` = 0).
    GridSpanMismatch,
    /// Продолжение вертикального объединения не под началом той же ширины.
    VMergeOrphan,
    /// В ячейке СЕ не `paragraph`/`table`.
    CellContentNotAllowed,
    /// На сноску нет ровно одной ссылки `footnoteRef` из текста.
    FootnoteRefCount,
    /// Ссылка `footnoteRef` на несуществующую сноску.
    FootnoteRefUnknown,
    /// Ссылка `footnoteRef` вне основного текста (в сноске или колонтитуле).
    FootnoteRefMisplaced,
    /// Текст не в NFC.
    TextNotNfc,
    /// Символ, недопустимый в XML 1.0, или управляющий символ (табуляция и разрыв — атомы).
    TextInvalidChar,
    /// Inline-содержимое не в канонической форме (пустой фрагмент или несклеенные соседи).
    InlineNotCanonical,
    /// Цвет не в форме `RRGGBB`.
    ColorInvalid,
    /// В документе есть листовые СЕ, но нет ни одного раздела.
    SectionsMissing,
    /// `starts_at` — не листовая СЕ основного текста, не по порядку обхода, или первый
    /// раздел начинается не с первой листовой СЕ.
    SectionStartInvalid,
    /// Размеры страницы или поля недопустимы.
    PageInvalid,
    /// Ссылка на отсутствующий колонтитул.
    HeaderFooterMissing,
    /// Числовое свойство вне допустимого диапазона (кегль, отступы, интервалы, ширина, размер
    /// изображения).
    PropsOutOfRange,
    /// Идентификатор вложения не вида `<sha256 hex>.<ext>`.
    AssetIdInvalid,
    /// Схема гиперссылки не из белого списка (`http`, `https`, `mailto`, якорь `#…`).
    LinkSchemeInvalid,
    /// `ceRef` на несуществующую СЕ (или на сноску).
    CeRefUnknown,
    /// Дата не в форме `yyyy-mm-dd` или не существует в календаре.
    DateInvalid,
    /// Стиль не найден в профиле оформления.
    StyleUnknown,
    /// Вид стиля не подходит: у СЕ — не стиль абзаца, у фрагмента текста — не стиль символа.
    StyleKindMismatch,
    /// `based_on` указывает на несуществующий стиль или стиль другого вида либо образует цикл.
    BasedOnInvalid,
    /// Стиль символа содержит свойства абзаца.
    CharStyleHasParagraphProps,
    /// `formatVersion` части не равен текущей версии формата.
    FormatVersionInvalid,
    /// Идентификатор документа в `DocRef` не вида `[a-z0-9_-]{1,64}` без зарезервированных имён Windows.
    DocRefInvalid,
    /// Код поля (`instruction`) у поля не вида `other`.
    FieldInstructionMismatch,
    /// Ориентация страницы не согласована с шириной и высотой.
    OrientationMismatch,
}

/// Нарушение инварианта: правило и СЕ, где оно найдено (если применимо).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invariant {
    pub rule: Rule,
    pub ce: Option<CeId>,
}

impl fmt::Display for Invariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.ce {
            Some(id) => write!(f, "{:?} (СЕ {id})", self.rule),
            None => write!(f, "{:?}", self.rule),
        }
    }
}

impl std::error::Error for Invariant {}

#[derive(Debug, Clone, Copy)]
struct Ctx {
    part: Part,
    section_depth: u32,
    subpoint_depth: u32,
    appendix_depth: u32,
    table_depth: u32,
}

struct Validator {
    errors: Vec<Invariant>,
    /// Ссылки на сноски из основного текста: id сноски → число ссылок.
    footnote_refs: BTreeMap<CeId, u32>,
    /// СЕ, содержащие ссылки на сноски (для сообщения о неизвестной сноске).
    ref_holders: Vec<(CeId, CeId)>,
    /// Ссылки `ceRef`: (СЕ, где ссылка; цель).
    ce_ref_holders: Vec<(CeId, CeId)>,
}

impl Validator {
    /// Проверяющий без дерева: для профиля и карточки.
    fn standalone() -> Self {
        Self {
            errors: Vec::new(),
            footnote_refs: BTreeMap::new(),
            ref_holders: Vec::new(),
            ce_ref_holders: Vec::new(),
        }
    }

    fn finish(self) -> Result<(), Vec<Invariant>> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors)
        }
    }

    fn push(&mut self, rule: Rule, at: Option<CeId>) {
        self.errors.push(Invariant { rule, ce: at });
    }

    fn err(&mut self, rule: Rule, ce: &Ce) {
        self.errors.push(Invariant {
            rule,
            ce: Some(ce.id),
        });
    }

    /// Потомки корня или приложения: зоны (ADR-0006, таблица инвариантов).
    fn zones(&mut self, children: &[Ce]) {
        let mut pos = 0u8;
        let mut seen = BTreeSet::new();
        for c in children {
            let p = match c.kind {
                CeKind::Title => 0,
                CeKind::Header => 1,
                CeKind::Preamble => 2,
                CeKind::Section | CeKind::Point | CeKind::Paragraph | CeKind::Table => 3,
                // `other` — в основной части или в зоне завершения (лист ознакомления и т.п.).
                CeKind::Other => pos.max(3),
                CeKind::Signatures | CeKind::Appendix => 4,
                _ => {
                    self.err(Rule::ChildNotAllowed, c);
                    continue;
                }
            };
            if p < pos {
                self.err(Rule::ZoneOrder, c);
            } else {
                pos = p;
            }
            if matches!(
                c.kind,
                CeKind::Title | CeKind::Header | CeKind::Preamble | CeKind::Signatures
            ) && !seen.insert(c.kind)
            {
                self.err(Rule::ZoneDuplicate, c);
            }
        }
    }

    /// Потомки допустимых видов, минимум один (если `at_least_one`).
    fn only(&mut self, ce: &Ce, allowed: &[CeKind], at_least_one: bool) {
        if at_least_one && ce.children.is_empty() {
            self.err(Rule::ChildrenMissing, ce);
        }
        for c in &ce.children {
            if !allowed.contains(&c.kind) {
                self.err(Rule::ChildNotAllowed, c);
            }
        }
    }

    fn ce(&mut self, ce: &Ce, ctx: Ctx) {
        self.fields(ce, ctx);
        let mut child_ctx = ctx;
        match ce.kind {
            CeKind::Appendix => {
                child_ctx = Ctx {
                    appendix_depth: ctx.appendix_depth + 1,
                    section_depth: 0,
                    subpoint_depth: 0,
                    ..ctx
                };
                if child_ctx.appendix_depth > MAX_APPENDIX_DEPTH {
                    self.err(Rule::AppendixTooDeep, ce);
                }
                if heading_missing(ce) && ce.children.is_empty() {
                    self.err(Rule::EmptySection, ce);
                }
                self.zones(&ce.children);
            }
            CeKind::Title | CeKind::Preamble => self.only(ce, &[CeKind::Paragraph], true),
            CeKind::Header | CeKind::Signatures | CeKind::Other => {
                self.only(ce, &[CeKind::Paragraph, CeKind::Table], true);
            }
            CeKind::Section => {
                child_ctx.section_depth = ctx.section_depth + 1;
                if child_ctx.section_depth > MAX_SECTION_DEPTH {
                    self.err(Rule::SectionTooDeep, ce);
                }
                if heading_missing(ce) && ce.children.is_empty() {
                    self.err(Rule::EmptySection, ce);
                }
                self.only(
                    ce,
                    &[
                        CeKind::Section,
                        CeKind::Point,
                        CeKind::Paragraph,
                        CeKind::Table,
                        CeKind::Other,
                    ],
                    false,
                );
            }
            CeKind::Point | CeKind::Subpoint => {
                if ce.kind == CeKind::Subpoint {
                    child_ctx.subpoint_depth = ctx.subpoint_depth + 1;
                    if child_ctx.subpoint_depth > MAX_SUBPOINT_DEPTH {
                        self.err(Rule::SubpointTooDeep, ce);
                    }
                }
                // Первый потомок — «абзац первый» (п. 37 Приказа № 222, MODEL-6).
                match ce.children.first() {
                    None => self.err(Rule::ChildrenMissing, ce),
                    Some(first) if first.kind != CeKind::Paragraph => {
                        self.err(Rule::FirstChildNotParagraph, ce);
                    }
                    Some(_) => {}
                }
                self.only(
                    ce,
                    &[
                        CeKind::Paragraph,
                        CeKind::Subpoint,
                        CeKind::Table,
                        CeKind::Other,
                    ],
                    false,
                );
            }
            CeKind::Footnote => self.only(ce, &[CeKind::Paragraph], true),
            CeKind::Table => {
                child_ctx.table_depth = ctx.table_depth + 1;
                if child_ctx.table_depth > MAX_TABLE_DEPTH {
                    self.err(Rule::TableTooDeep, ce);
                }
                self.table(ce);
            }
            CeKind::Paragraph | CeKind::TableRow | CeKind::TableColumn => {
                if !ce.children.is_empty() {
                    self.err(Rule::LeafHasChildren, ce);
                }
            }
        }
        for c in &ce.children {
            self.ce(c, child_ctx);
        }
        for cell in ce.cells.iter().flatten() {
            for c in &cell.content {
                if !matches!(c.kind, CeKind::Paragraph | CeKind::Table) {
                    self.err(Rule::CellContentNotAllowed, c);
                }
                self.ce(c, child_ctx);
            }
        }
    }

    /// Поля, допустимые для вида (ADR-0006 п. 1, общие правила).
    fn fields(&mut self, ce: &Ce, ctx: Ctx) {
        if let Some(n) = &ce.number {
            if !matches!(
                ce.kind,
                CeKind::Section
                    | CeKind::Point
                    | CeKind::Subpoint
                    | CeKind::Appendix
                    | CeKind::TableRow
            ) {
                self.err(Rule::NumberNotAllowed, ce);
            }
            self.number(ce, n);
        }
        if let Some(h) = &ce.heading {
            if !matches!(ce.kind, CeKind::Section | CeKind::Appendix) {
                self.err(Rule::HeadingNotAllowed, ce);
            }
            // Пустое наименование — не каноническая форма: «нет наименования» — `None`.
            if h.is_empty() {
                self.err(Rule::InlineNotCanonical, ce);
            }
            self.inlines(ce, h, ctx);
        }
        match (&ce.content, ce.kind == CeKind::Paragraph) {
            (Some(content), true) => self.inlines(ce, content, ctx),
            (None, false) => {}
            _ => self.err(Rule::ContentMismatch, ce),
        }
        if ce.cells.is_some() != (ce.kind == CeKind::TableRow) {
            self.err(Rule::CellsMismatch, ce);
        }
        let width_ok = match ce.width {
            Some(w) => ce.kind == CeKind::TableColumn && w > 0,
            None => true,
        };
        if !width_ok {
            self.err(Rule::WidthMismatch, ce);
        }
        if ce.width.is_some_and(|w| w > MAX_LENGTH) {
            self.err(Rule::PropsOutOfRange, ce);
        }
        self.para_props(Some(ce.id), &ce.props);
        if let Some(d) = &ce.changed_by {
            self.doc_ref(Some(ce.id), d);
        }
    }

    /// Ссылка на документ: идентификатор и подпись.
    fn doc_ref(&mut self, at: Option<CeId>, d: &DocRef) {
        if !doc_id_valid(&d.doc_id) {
            self.push(Rule::DocRefInvalid, at);
        }
        self.text(at, &d.label);
    }

    /// Диапазоны прямого форматирования абзаца.
    fn para_props(&mut self, at: Option<CeId>, p: &ParagraphProps) {
        let abs_ok =
            |v: Option<Emu>| v.is_none_or(|v| v.unsigned_abs() <= MAX_LENGTH.unsigned_abs());
        let pos_ok = |v: Option<Emu>| v.is_none_or(|v| (0..=MAX_LENGTH).contains(&v));
        let line_ok = p.line_spacing.is_none_or(|l| match l.rule {
            LineRule::Auto => (1..=MAX_LINE_AUTO).contains(&l.value),
            LineRule::Exact | LineRule::AtLeast => (1..=MAX_LENGTH).contains(&l.value),
        });
        if !(abs_ok(p.indent_left)
            && abs_ok(p.indent_right)
            && abs_ok(p.first_line)
            && pos_ok(p.space_before)
            && pos_ok(p.space_after)
            && line_ok)
        {
            self.push(Rule::PropsOutOfRange, at);
        }
        if let Some(m) = &p.list_marker {
            self.text(at, m);
        }
    }

    fn number(&mut self, ce: &Ce, n: &CeNumber) {
        if n.text.is_empty() {
            self.err(Rule::NumberEmpty, ce);
        }
        self.text(Some(ce.id), &n.text);
        if n.insert_style.is_some() && n.format != NumberFormat::Insert {
            self.err(Rule::InsertStyleWithoutInsert, ce);
        }
        let mut base_ok = true;
        if let Some(b) = n.insert_base_format {
            if n.format != NumberFormat::Insert {
                self.err(Rule::InsertBaseWithoutInsert, ce);
                base_ok = false;
            } else if matches!(
                b,
                NumberFormat::Insert
                    | NumberFormat::Other
                    | NumberFormat::Decimal
                    | NumberFormat::DecimalMulti
            ) {
                self.err(Rule::InsertBaseInvalid, ce);
                base_ok = false;
            }
        }
        if base_ok
            && !n.text.is_empty()
            && !n.text.chars().any(char::is_control)
            && n.format != NumberFormat::Other
            && crate::numbering::parse_number(n, crate::numbering::NumberingRules::SUPERSET)
                .is_err()
        {
            self.err(Rule::NumberTextInvalid, ce);
        }
        if let Some(r) = &n.run_props {
            self.run_props(Some(ce.id), r);
        }
    }

    fn run_props(&mut self, at: Option<CeId>, r: &RunProps) {
        if let Some(c) = &r.color
            && !color_valid(c)
        {
            self.push(Rule::ColorInvalid, at);
        }
        if let Some(f) = &r.font {
            self.text(at, f);
        }
        if r.size.is_some_and(|s| !(1..=MAX_FONT_SIZE).contains(&s)) {
            self.push(Rule::PropsOutOfRange, at);
        }
    }

    /// Текст: NFC и символы XML 1.0 без управляющих (ADR-0006 п. 7).
    fn text(&mut self, at: Option<CeId>, s: &str) {
        if s.chars().any(|c| {
            c < ' ' || ('\u{7F}'..='\u{9F}').contains(&c) || c == '\u{FFFE}' || c == '\u{FFFF}'
        }) {
            self.push(Rule::TextInvalidChar, at);
        }
        if !is_nfc(s) {
            self.push(Rule::TextNotNfc, at);
        }
    }

    fn inlines(&mut self, ce: &Ce, items: &[Inline], ctx: Ctx) {
        let mut prev: Option<&Inline> = None;
        for item in items {
            match item {
                Inline::Text {
                    text, marks, link, ..
                } => {
                    if text.is_empty() || prev.is_some_and(|p| same_format(p, item)) {
                        self.err(Rule::InlineNotCanonical, ce);
                    }
                    self.text(Some(ce.id), text);
                    self.run_props(Some(ce.id), marks);
                    if let Some(l) = link {
                        self.text(Some(ce.id), l);
                        if !link_allowed(l) {
                            self.err(Rule::LinkSchemeInvalid, ce);
                        }
                    }
                }
                Inline::FootnoteRef { id } => {
                    if ctx.part == Part::Body {
                        *self.footnote_refs.entry(*id).or_default() += 1;
                        self.ref_holders.push((ce.id, *id));
                    } else {
                        self.err(Rule::FootnoteRefMisplaced, ce);
                    }
                }
                Inline::Image {
                    asset,
                    width,
                    height,
                    alt,
                } => {
                    if !asset_id_valid(asset) {
                        self.err(Rule::AssetIdInvalid, ce);
                    }
                    if !(1..=MAX_IMAGE_SIDE).contains(width)
                        || !(1..=MAX_IMAGE_SIDE).contains(height)
                    {
                        self.err(Rule::PropsOutOfRange, ce);
                    }
                    if let Some(a) = alt {
                        self.text(Some(ce.id), a);
                    }
                }
                Inline::Field {
                    kind,
                    instruction,
                    result,
                } => {
                    if let Some(i) = instruction {
                        self.text(Some(ce.id), i);
                        // Код поля хранится только у `other` (ADR-0006 п. 4).
                        if *kind != FieldKind::Other {
                            self.err(Rule::FieldInstructionMismatch, ce);
                        }
                    }
                    self.text(Some(ce.id), result);
                }
                Inline::CeRef { id } => self.ce_ref_holders.push((ce.id, *id)),
                Inline::LineBreak | Inline::PageBreak | Inline::Tab => {}
            }
            prev = Some(item);
        }
    }

    /// Таблица: графы, затем строки; Σ `grid_span` = числу граф; `v_merge`.
    fn table(&mut self, t: &Ce) {
        let mut cols = 0usize;
        let mut rows: Vec<&Ce> = Vec::new();
        for c in &t.children {
            match c.kind {
                CeKind::TableColumn => {
                    if !rows.is_empty() {
                        self.err(Rule::TableOrder, c);
                    }
                    cols += 1;
                }
                CeKind::TableRow => rows.push(c),
                _ => self.err(Rule::ChildNotAllowed, c),
            }
        }
        if cols == 0 || rows.is_empty() {
            self.err(Rule::ChildrenMissing, t);
        }
        // Начало и ширина ячеек предыдущей строки, у которых есть v_merge.
        // Отсортирован по началу (ячейки идут слева направо), поэтому поиск — двумя указателями,
        // линейно по числу ячеек (иначе враждебный файл даёт квадратичное время).
        let mut prev_merged: Vec<(usize, u16)> = Vec::new();
        for row in rows {
            let Some(cells) = &row.cells else { continue };
            let mut at = 0usize;
            let mut merged = Vec::new();
            let mut j = 0usize;
            for cell in cells {
                if cell.grid_span == 0 {
                    self.err(Rule::GridSpanMismatch, row);
                }
                if cell.v_merge == Some(VMerge::Continue) {
                    while prev_merged.get(j).is_some_and(|m| m.0 < at) {
                        j += 1;
                    }
                    if prev_merged.get(j) != Some(&(at, cell.grid_span)) {
                        self.err(Rule::VMergeOrphan, row);
                    }
                }
                if cell.v_merge.is_some() {
                    merged.push((at, cell.grid_span));
                }
                at += usize::from(cell.grid_span);
            }
            if at != cols {
                self.err(Rule::GridSpanMismatch, row);
            }
            prev_merged = merged;
        }
    }
}

impl Document {
    /// Проверка инвариантов дерева СЕ (ADR-0006, таблица инвариантов). Возвращает все
    /// найденные нарушения.
    pub fn validate(&self) -> Result<(), Vec<Invariant>> {
        let mut v = Validator {
            errors: Vec::new(),
            footnote_refs: BTreeMap::new(),
            ref_holders: Vec::new(),
            ce_ref_holders: Vec::new(),
        };
        let base = Ctx {
            part: Part::Body,
            section_depth: 0,
            subpoint_depth: 0,
            appendix_depth: 0,
            table_depth: 0,
        };

        // Дерево основного текста.
        v.zones(&self.body);
        for ce in &self.body {
            v.ce(ce, base);
        }

        // Сноски: вид `footnote`, потомки — абзацы; ровно одна ссылка из текста.
        let notes = Ctx {
            part: Part::Footnotes,
            ..base
        };
        let mut footnote_ids = BTreeSet::new();
        for f in &self.footnotes {
            if f.kind != CeKind::Footnote {
                v.err(Rule::ChildNotAllowed, f);
            }
            footnote_ids.insert(f.id);
            v.ce(f, notes);
            if v.footnote_refs.get(&f.id).copied().unwrap_or(0) != 1 {
                v.err(Rule::FootnoteRefCount, f);
            }
        }
        for (holder, target) in std::mem::take(&mut v.ref_holders) {
            if !footnote_ids.contains(&target) {
                v.errors.push(Invariant {
                    rule: Rule::FootnoteRefUnknown,
                    ce: Some(holder),
                });
            }
        }

        // Колонтитулы: абзацы и таблицы.
        let hf = Ctx {
            part: Part::HeaderFooter,
            ..base
        };
        for h in self.headers_footers.values() {
            for ce in &h.blocks {
                if !matches!(ce.kind, CeKind::Paragraph | CeKind::Table) {
                    v.err(Rule::ChildNotAllowed, ce);
                }
                v.ce(ce, hf);
            }
        }

        // UUID уникальны во всём документе.
        let mut ids = BTreeSet::new();
        let mut ce_ids = BTreeSet::new();
        let mut dups = Vec::new();
        self.walk(&mut |ce, _| {
            if !ids.insert(ce.id) {
                dups.push(ce.id);
            }
            if ce.kind != CeKind::Footnote {
                ce_ids.insert(ce.id);
            }
        });
        // `ceRef` указывает на существующую СЕ, но не на сноску.
        for (holder, target) in std::mem::take(&mut v.ce_ref_holders) {
            if !ce_ids.contains(&target) {
                v.errors.push(Invariant {
                    rule: Rule::CeRefUnknown,
                    ce: Some(holder),
                });
            }
        }
        v.errors.extend(dups.into_iter().map(|id| Invariant {
            rule: Rule::DuplicateId,
            ce: Some(id),
        }));

        self.validate_sections(&mut v.errors);

        if v.errors.is_empty() {
            Ok(())
        } else {
            Err(v.errors)
        }
    }

    /// `SectionSetup` (ADR-0006 п. 10).
    fn validate_sections(&self, errors: &mut Vec<Invariant>) {
        let leaves: BTreeMap<CeId, usize> = self
            .section_leaves()
            .into_iter()
            .enumerate()
            .map(|(i, ce)| (ce.id, i))
            .collect();
        if !leaves.is_empty() && self.sections.is_empty() {
            errors.push(Invariant {
                rule: Rule::SectionsMissing,
                ce: None,
            });
        }
        let mut prev: Option<usize> = None;
        for s in &self.sections {
            let at = leaves.get(&s.starts_at).copied();
            let ok = match (prev, at) {
                (None, Some(i)) => i == 0,
                (Some(p), Some(i)) => i > p,
                (_, None) => false,
            };
            if !ok {
                errors.push(Invariant {
                    rule: Rule::SectionStartInvalid,
                    ce: Some(s.starts_at),
                });
            }
            if at.is_some() {
                prev = at;
            }
            if !s.page.is_valid() {
                errors.push(Invariant {
                    rule: Rule::PageInvalid,
                    ce: Some(s.starts_at),
                });
            } else if !s.page.orientation_matches() {
                errors.push(Invariant {
                    rule: Rule::OrientationMismatch,
                    ce: Some(s.starts_at),
                });
            }
            for id in s.headers.iter().chain(s.footers.iter()) {
                if !self.headers_footers.contains_key(id) {
                    errors.push(Invariant {
                        rule: Rule::HeaderFooterMissing,
                        ce: Some(s.starts_at),
                    });
                }
            }
        }
    }
}

/// Нет наименования: `None` или пустое (пустое — не каноническая форма, ловится отдельно).
fn heading_missing(ce: &Ce) -> bool {
    ce.heading.as_ref().is_none_or(Vec::is_empty)
}

/// Белый список схем гиперссылок: `http`, `https`, `mailto`, внутренний якорь `#…`.
pub fn link_allowed(l: &str) -> bool {
    if let Some(rest) = l.strip_prefix('#') {
        return !rest.is_empty();
    }
    let Some((scheme, rest)) = l.split_once(':') else {
        return false;
    };
    !rest.is_empty()
        && ["http", "https", "mailto"]
            .iter()
            .any(|s| scheme.eq_ignore_ascii_case(s))
}

/// `<sha256, 64 символа [0-9a-f]>.<расширение [a-z0-9]{1,5}>` (ADR-0007 п. 1).
pub(crate) fn asset_id_valid(a: &AssetId) -> bool {
    let Some((hash, ext)) = a.as_str().split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && (1..=5).contains(&ext.len())
        && ext
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

/// Идентификатор документа в `DocRef`: `[a-z0-9_-]{1,64}`. Он станет именем каталога
/// `refs/<docId>/` хранилища (ТЗ 5.5): только строчные буквы (на Windows регистр в именах не
/// различается), без разделителей путей и точек, без зарезервированных имён устройств Windows
/// (`con`, `prn`, `aux`, `nul`, `com0`–`com9`, `lpt0`–`lpt9`).
fn doc_id_valid(id: &str) -> bool {
    let reserved = matches!(id, "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|p| {
            id.strip_prefix(p)
                .is_some_and(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit())
        });
    (1..=64).contains(&id.len())
        && !reserved
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_' || b == b'-')
}

/// Цвет `RRGGBB` (заглавные шестнадцатеричные цифры).
fn color_valid(c: &str) -> bool {
    c.len() == 6
        && c.bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
}

/// Дата `yyyy-mm-dd`: четыре цифры года (не 0000), существующий день по григорианскому
/// календарю.
fn date_valid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |r: std::ops::Range<usize>| -> Option<u32> {
        let part = b.get(r)?;
        if !part.iter().all(u8::is_ascii_digit) {
            return None;
        }
        part.iter().try_fold(0u32, |a, d| {
            a.checked_mul(10)?.checked_add(u32::from(d - b'0'))
        })
    };
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    y >= 1 && (1..=days).contains(&d)
}

impl PageSetup {
    /// Ориентация согласована с размерами: книжная — не шире, чем высока; альбомная — не уже
    /// (квадрат допустим в обеих).
    pub fn orientation_matches(&self) -> bool {
        match self.orientation {
            Orientation::Portrait => self.width <= self.height,
            Orientation::Landscape => self.width >= self.height,
        }
    }
}

impl Document {
    /// Проверка ссылок на стили профиля: `Ce.style` — стиль абзаца, `Inline::Text.style` —
    /// стиль символа (ADR-0006 п. 5). Вызывается вместе с [`Document::validate`] при чтении
    /// `.rdk` (`RdkFile::validate`).
    pub fn validate_styles(&self, profile: &StyleProfile) -> Result<(), Vec<Invariant>> {
        let mut errors = Vec::new();
        let mut check = |id: &crate::ids::StyleId, want: StyleKind, at: CeId| {
            let rule = match profile.styles.get(id) {
                None => Some(Rule::StyleUnknown),
                Some(s) if s.kind != want => Some(Rule::StyleKindMismatch),
                Some(_) => None,
            };
            if let Some(rule) = rule {
                errors.push(Invariant { rule, ce: Some(at) });
            }
        };
        self.walk(&mut |ce, _| {
            if let Some(s) = &ce.style {
                check(s, StyleKind::Paragraph, ce.id);
            }
            for inl in ce.heading.iter().chain(ce.content.iter()).flatten() {
                if let Inline::Text { style: Some(s), .. } = inl {
                    check(s, StyleKind::Character, ce.id);
                }
            }
        });
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl StyleProfile {
    /// Проверка профиля оформления: страница и ориентация, диапазоны свойств, NFC и допустимые
    /// символы в строках, `color` — `RRGGBB`, `based_on` — на существующий стиль того же вида
    /// без циклов, стиль символа без свойств абзаца.
    pub fn validate(&self) -> Result<(), Vec<Invariant>> {
        let mut v = Validator::standalone();
        if !self.page.is_valid() {
            v.push(Rule::PageInvalid, None);
        } else if !self.page.orientation_matches() {
            v.push(Rule::OrientationMismatch, None);
        }
        v.para_props(None, &self.paragraph_defaults);
        v.run_props(None, &self.run_defaults);
        // Стили, чья цепочка `based_on` приходит в цикл: каждый стиль обходится один раз
        // (состояние «в пути» / «проверен»), поэтому время линейно по числу стилей.
        let mut cyclic: BTreeMap<&crate::ids::StyleId, bool> = BTreeMap::new();
        for start in self.styles.keys() {
            if cyclic.contains_key(start) {
                continue;
            }
            let mut path: Vec<&crate::ids::StyleId> = Vec::new();
            let mut on_path: BTreeSet<&crate::ids::StyleId> = BTreeSet::new();
            let mut cur = Some(start);
            let mut bad = false;
            while let Some(c) = cur {
                if let Some(&b) = cyclic.get(c) {
                    bad = b;
                    break;
                }
                if !on_path.insert(c) {
                    bad = true;
                    break;
                }
                path.push(c);
                cur = self.styles.get(c).and_then(|x| x.based_on.as_ref());
            }
            for p in path {
                cyclic.insert(p, bad);
            }
        }
        for (id, s) in &self.styles {
            v.text(None, id.as_str());
            v.text(None, &s.name);
            v.para_props(None, &s.paragraph);
            v.run_props(None, &s.run);
            if s.kind == StyleKind::Character && !s.paragraph.is_empty() {
                v.push(Rule::CharStyleHasParagraphProps, None);
            }
            if let Some(b) = &s.based_on {
                match self.styles.get(b) {
                    Some(base) if base.kind == s.kind => {}
                    _ => v.push(Rule::BasedOnInvalid, None),
                }
                if cyclic.get(id).copied().unwrap_or(false) {
                    v.push(Rule::BasedOnInvalid, None);
                }
            }
        }
        v.finish()
    }
}

impl DocumentCard {
    /// Проверка карточки: NFC и допустимые символы во всех строках, даты `yyyy-mm-dd`,
    /// идентификаторы документов в связях.
    pub fn validate(&self) -> Result<(), Vec<Invariant>> {
        let mut v = Validator::standalone();
        v.text(None, &self.title);
        for s in [&self.number, &self.place, &self.responsible]
            .into_iter()
            .flatten()
        {
            v.text(None, s);
        }
        for d in [&self.date, &self.in_force_from, &self.valid_until]
            .into_iter()
            .flatten()
        {
            if !date_valid(d) {
                v.push(Rule::DateInvalid, None);
            }
        }
        for t in &self.tags {
            v.text(None, t);
        }
        for p in &self.parties {
            for s in [
                &p.role,
                &p.name,
                &p.representative,
                &p.basis,
                &p.id_document,
                &p.ogrn,
                &p.inn,
                &p.kpp,
                &p.address,
            ]
            .into_iter()
            .flatten()
            {
                v.text(None, s);
            }
        }
        let links = &self.links;
        for d in links
            .amends
            .iter()
            .chain(&links.amended_by)
            .chain(&links.refers_to)
        {
            v.doc_ref(None, d);
        }
        v.finish()
    }
}
