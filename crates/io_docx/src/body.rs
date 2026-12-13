//! `word/document.xml` → `SourceDocument` (S1-13; IO-1, MODEL-1; ADR-0008, п. 4 перечня).
//!
//! Разбор потоковый, без дерева DOM. Что делает:
//! - абзацы, фрагменты (`w:r`) с прямым форматированием, `w:tab`, `w:br`, мягкий перенос,
//!   неразрывный дефис, `w:sym`;
//! - поля: `w:fldSimple` и составные (`w:fldChar`/`w:instrText`) — `PAGE`/`NUMPAGES` остаются
//!   полем, `HYPERLINK` становится ссылкой, прочие — текстом результата (`fieldResultOnly`);
//! - гиперссылки (только `http`, `https`, `mailto`; остальное — текст и `unsafeLinkDropped`),
//!   `w:sdt`, `w:smartTag`, `w:customXml` раскрываются, `mc:AlternateContent` — по ADR-0008;
//! - закладки `_rdk…` → `id_hint`/`kind_hint`, стили профиля → `kind_hint`;
//! - таблицы (`gridSpan`, `vMerge`, вложенные до глубины 4: глубже — текст ячеек выносится в
//!   родительскую ячейку с предупреждением `nestingTooDeep`);
//! - разделы (`w:sectPr` в абзаце и в конце тела);
//! - номера автонумерации: `numPr` стиля раскрывается по цепочке `basedOn` здесь, затем
//!   абзац подаётся отрисовщику (S1-12) в порядке документа;
//! - NFC, недопустимые символы удаляются, значения приводятся к допустимым для `validate()`.
//!
//! Изображения, сноски, колонтитулы и примечания — S1-14: их элементы отбрасываются **с
//! предупреждением**, молчаливых потерь нет.

use std::collections::{BTreeSet, HashMap, HashSet};

use rdk_model::{
    AutoNumber, CeId, CeKind, FieldKind, ImportWarningCode as W, Inline, LayoutCompat,
    NumberSeparator, PageSetup, ParagraphProps, RdkBookmark, RunProps, SourceBlock, SourceCell,
    SourceDocument, SourceParagraph, SourceRow, SourceSection, SourceTable, StyleId, VMerge,
    canonicalize, link::link_allowed,
};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::error::{ContentLimit, DocxError, XmlError};
use crate::mc::{MC_NS, read_alternate};
use crate::numbering::{Numbering, NumberingRenderer, ParagraphNum, Suff};
use crate::props::{
    NumRef, ParsedPPr, ParsedSect, PropsReport, ThemeFonts, W_NS, clean_text, int, len, read_ppr,
    read_rpr, read_sect_pr, skip_subtree,
};
use crate::styles::{ImportedStyles, normalize_style_id};
use crate::warnings::Warnings;
use crate::xml::{Element, XmlEvent, XmlReader};

/// Пространство имён отношений (`r:id`).
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Пространство имён формул Office Math.
const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// Предел абзацев документа (ADR-0005 п. 4).
pub const MAX_PARAGRAPHS: u32 = 200_000;
/// Предел блоков, строк и ячеек таблиц вместе (защита от таблиц-бомб из пустых ячеек).
pub const MAX_ELEMENTS: u32 = 1_000_000;
/// Предел элементов содержимого абзацев (фрагменты, табуляции, разрывы, поля) на документ:
/// держит память разбора в пределах ADR-0005 п. 5 (≈ 100 байт на элемент).
pub const MAX_ATOMS: usize = 1_000_000;
/// Предел вложенности таблиц (ADR-0005 п. 4, `validate::MAX_TABLE_DEPTH`).
pub const MAX_TABLE_DEPTH: u32 = 4;
/// Предел граф сетки и `gridSpan` (ADR-0005 п. 4).
pub const MAX_GRID: usize = 64;
/// Предел вложенных составных полей в абзаце.
const MAX_FIELD_DEPTH: usize = 64;
/// Предел длины кода поля, символов.
const MAX_INSTR: usize = 4096;
/// Предел длины адреса ссылки, символов.
const MAX_LINK: usize = 4096;
/// Предел цепочки `basedOn` при раскрытии `numPr` стиля (как в модели).
const MAX_BASED_ON: usize = 32;

/// Режим обработки непринятых исправлений (`w:ins`/`w:del`/`w:moveFrom`/`w:moveTo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackedChanges {
    /// Не решать за пользователя: импорт возвращает число исправлений (содержимое — как при
    /// принятии), оболочка спрашивает и повторяет импорт с выбором.
    #[default]
    Fail,
    /// Принять все: вставленное остаётся, удалённое пропадает.
    AcceptAll,
    /// Отклонить все: вставленное пропадает, удалённое возвращается.
    RejectAll,
}

/// Внутренняя ошибка разбора содержимого.
#[derive(Debug)]
pub(crate) enum BodyErr {
    Xml(XmlError),
    Limit(ContentLimit),
}

impl From<XmlError> for BodyErr {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}

/// Входные данные разбора содержимого.
pub(crate) struct BodyEnv<'a> {
    pub styles: &'a ImportedStyles,
    pub theme: &'a ThemeFonts,
    pub numbering: &'a Numbering,
    /// `r:id` → внешний адрес (`TargetMode="External"`, тип `hyperlink`).
    pub links: &'a HashMap<String, String>,
    pub mode: TrackedChanges,
}

/// Результат разбора содержимого.
pub(crate) struct BodyOut {
    pub doc: SourceDocument,
    pub tracked_found: u32,
}

/// Разбирает `document.xml`.
pub(crate) fn read_body(
    xml: &str,
    env: &BodyEnv<'_>,
    warn: &mut Warnings,
) -> Result<BodyOut, DocxError> {
    let mut r = XmlReader::new(xml);
    let part = "word/document.xml";
    let mut imp = Importer::new(env, warn);
    imp.run(&mut r).map_err(|e| match e {
        BodyErr::Xml(x) => DocxError::xml(x, part),
        BodyErr::Limit(l) => DocxError::Limit(l),
    })?;
    imp.warn
        .add(W::InvalidCharsRemoved, r.invalid_chars_removed());
    if r.is_strict() {
        imp.warn.one(W::StrictOoxml);
    }
    Ok(imp.finish())
}

/// Накопитель содержимого абзаца: поля могут быть вложенными.
#[derive(Default)]
struct Acc {
    out: Vec<Inline>,
    frames: Vec<Frame>,
    /// Начала полей сверх предела вложенности: их конец не закрывает кадр.
    overflow: usize,
    bookmarks: Vec<RdkBookmark>,
    /// Сколько элементов содержимого создано в абзаце (предел памяти, ADR-0005 п. 5).
    count: usize,
}

struct Frame {
    instr: String,
    /// Длина `instr` в символах (счётчик, чтобы не пересчитывать на каждом куске).
    instr_len: usize,
    in_result: bool,
    result: Vec<Inline>,
}

impl Acc {
    fn push(&mut self, i: Inline) {
        self.count = self.count.saturating_add(1);
        match self.frames.last_mut() {
            // Результат поля — в кадр; код поля (до `separate`) текстом не считается.
            Some(f) if f.in_result => f.result.push(i),
            Some(_) => {}
            None => self.out.push(i),
        }
    }
}

struct RunState {
    marks: RunProps,
    style: Option<StyleId>,
    buf: String,
}

struct Importer<'a, 'w> {
    env: &'a BodyEnv<'a>,
    warn: &'w mut Warnings,
    renderer: NumberingRenderer<'a>,
    /// `w:styleId` стиля абзаца по умолчанию.
    default_docx_id: Option<String>,
    /// Итоговый `numPr` стиля с учётом `basedOn`.
    style_num: HashMap<StyleId, Option<NumRef>>,
    seen_ids: HashSet<CeId>,
    index: u32,
    paragraphs: u32,
    elements: u32,
    tracked: u32,
    /// Элементов содержимого абзацев всего.
    atoms: usize,
    /// Закладки `_rdk…` вне абзаца: относятся к следующему абзацу.
    pending: Vec<RdkBookmark>,
    blocks: Vec<SourceBlock>,
    /// Конец раздела: индекс последнего блока верхнего уровня и `sectPr`.
    section_ends: Vec<(usize, ParsedSect)>,
    final_sect: Option<ParsedSect>,
    base_page: PageSetup,
}

impl<'a, 'w> Importer<'a, 'w> {
    fn new(env: &'a BodyEnv<'a>, warn: &'w mut Warnings) -> Self {
        let default_docx_id = env.styles.default_paragraph.as_ref().and_then(|s| {
            env.styles
                .ids
                .iter()
                .find(|(_, v)| *v == s)
                .map(|(d, _)| d.clone())
        });
        Self {
            env,
            warn,
            renderer: env.numbering.renderer(),
            default_docx_id,
            style_num: HashMap::new(),
            seen_ids: HashSet::new(),
            index: 0,
            paragraphs: 0,
            elements: 0,
            tracked: 0,
            atoms: 0,
            pending: Vec::new(),
            blocks: Vec::new(),
            section_ends: Vec::new(),
            final_sect: None,
            base_page: env.styles.profile.page,
        }
    }

    fn finish(mut self) -> BodyOut {
        match self.env.mode {
            TrackedChanges::AcceptAll => self.warn.add(W::TrackedChangesAccepted, self.tracked),
            TrackedChanges::RejectAll => self.warn.add(W::TrackedChangesRejected, self.tracked),
            TrackedChanges::Fail => {}
        }
        self.warn.numbering(&self.renderer.warnings());
        let blocks = std::mem::take(&mut self.blocks);
        let sections = self.sections(blocks.len());
        BodyOut {
            doc: SourceDocument {
                blocks,
                sections,
                compat: LayoutCompat::default(),
            },
            tracked_found: self.tracked,
        }
    }

    /// Разделы: первый блок — сразу после конца предыдущего; последний раздел — по `sectPr`
    /// тела. Раздел без блоков (последний абзац уже закрыл раздел) отбрасывается.
    fn sections(&mut self, n_blocks: usize) -> Vec<SourceSection> {
        let ends = std::mem::take(&mut self.section_ends);
        let mut rep = PropsReport::default();
        let mut out = Vec::new();
        let mut start = 0usize;
        // Нет `sectPr` в теле, а разделы в абзацах есть: хвост — раздел с параметрами по умолчанию.
        let tail = self
            .final_sect
            .take()
            .or_else(|| (!ends.is_empty()).then(ParsedSect::default));
        let all = ends
            .into_iter()
            .map(|(end, s)| (Some(end), s))
            .chain(tail.map(|s| (None, s)));
        for (end, s) in all {
            if start < n_blocks {
                out.push(SourceSection {
                    first_block: u32::try_from(start).unwrap_or(u32::MAX),
                    page: s.page(&self.base_page, &mut rep),
                    title_page: s.title_page,
                    break_kind: s.break_kind,
                });
            }
            if let Some(e) = end {
                start = e + 1;
            }
        }
        self.warn.props(&rep);
        out
    }

    fn run(&mut self, r: &mut XmlReader<'_>) -> Result<(), BodyErr> {
        match r.next_event()? {
            Some(XmlEvent::Start(e)) if e.is(W_NS, "document") => {}
            _ => return Err(XmlError::Malformed.into()),
        }
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "body") {
                        let mut top = Vec::new();
                        self.blocks_in(r, &mut top, 0, true)?;
                        self.blocks = top;
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    // ---------- блоки ----------

    /// Дети контейнера блоков до его конца. `depth` — число объемлющих таблиц; `top` — блоки
    /// верхнего уровня (на них ссылаются разделы).
    fn blocks_in(
        &mut self,
        r: &mut XmlReader<'_>,
        out: &mut Vec<SourceBlock>,
        depth: u32,
        top: bool,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => self.block_child(r, &e, out, depth, top)?,
            }
        }
    }

    fn block_child(
        &mut self,
        r: &mut XmlReader<'_>,
        e: &Element,
        out: &mut Vec<SourceBlock>,
        depth: u32,
        top: bool,
    ) -> Result<(), BodyErr> {
        if e.is(W_NS, "p") {
            let (p, sect) = self.paragraph(r)?;
            out.push(SourceBlock::Paragraph(p));
            if top && let Some(s) = sect {
                self.section_ends.push((out.len().saturating_sub(1), s));
            }
        } else if e.is(W_NS, "tbl") {
            let t = self.table(r, depth + 1)?;
            if t.rows.is_empty() {
                // Без строк и ячеек таблицу `validate()` не примет.
                self.warn.one(W::EmptyTableDropped);
            } else if depth + 1 > MAX_TABLE_DEPTH {
                // Глубже предела: текст ячеек — в родительскую ячейку, по порядку.
                self.warn.one(W::NestingTooDeep);
                for row in t.rows {
                    for cell in row.cells {
                        out.extend(cell.content);
                    }
                }
            } else {
                out.push(SourceBlock::Table(t));
            }
        } else if e.is(W_NS, "sdt") {
            self.sdt_blocks(r, out, depth, top)?;
        } else if e.is(W_NS, "sectPr") && top && depth == 0 {
            self.final_sect = Some(read_sect_pr(r)?);
        } else if e.is(W_NS, "customXml") || e.is(W_NS, "smartTag") {
            self.blocks_in(r, out, depth, top)?;
        } else if e.is(MC_NS, "AlternateContent") {
            read_alternate(r, |r, c| self.block_child(r, c, out, depth, top))?;
        } else if e.is(W_NS, "ins") || e.is(W_NS, "moveTo") {
            self.tracked += 1;
            if self.env.mode == TrackedChanges::RejectAll {
                skip_subtree(r)?;
            } else {
                self.blocks_in(r, out, depth, top)?;
            }
        } else if e.is(W_NS, "del") || e.is(W_NS, "moveFrom") {
            self.tracked += 1;
            if self.env.mode == TrackedChanges::RejectAll {
                self.blocks_in(r, out, depth, top)?;
            } else {
                skip_subtree(r)?;
            }
        } else if e.is(W_NS, "bookmarkStart") {
            self.pending_bookmark(r, e)?;
        } else {
            // Служебное пропускается молча, остальное — с предупреждением.
            if e.is(W_NS, "altChunk") {
                self.warn.one(W::ObjectDropped);
            } else if !(e.name.ns.as_ref() == W_NS && is_silent(&e.name.local)) {
                self.warn.one(W::UnknownContentDropped);
            }
            skip_subtree(r)?;
        }
        Ok(())
    }

    fn sdt_blocks(
        &mut self,
        r: &mut XmlReader<'_>,
        out: &mut Vec<SourceBlock>,
        depth: u32,
        top: bool,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "sdtContent") {
                        self.blocks_in(r, out, depth, top)?;
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    fn next_index(&mut self) -> u32 {
        let i = self.index;
        self.index = self.index.saturating_add(1);
        i
    }

    fn count_element(&mut self) -> Result<(), BodyErr> {
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(BodyErr::Limit(ContentLimit::Elements));
        }
        Ok(())
    }

    // ---------- таблицы ----------

    fn table(&mut self, r: &mut XmlReader<'_>, depth: u32) -> Result<SourceTable, BodyErr> {
        self.count_element()?;
        let mut t = SourceTable {
            index: self.next_index(),
            grid: Vec::new(),
            rows: Vec::new(),
        };
        self.table_children(r, &mut t, depth)?;
        let before = t.rows.len();
        t.rows.retain(|r| !r.cells.is_empty());
        if t.rows.len() != before {
            self.warn.one(W::EmptyTableDropped);
        }
        // Сетка не уже самой широкой строки (Σ gridSpan ≤ число граф).
        let widest = t
            .rows
            .iter()
            .map(|row| {
                row.cells
                    .iter()
                    .map(|c| usize::from(c.grid_span))
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
        if widest > t.grid.len() {
            if !t.grid.is_empty() {
                self.warn.one(W::TableGridTrimmed);
            }
            t.grid.resize(widest, None);
        }
        Ok(t)
    }

    fn table_children(
        &mut self,
        r: &mut XmlReader<'_>,
        t: &mut SourceTable,
        depth: u32,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "tblGrid") {
                        self.grid(r, t)?;
                    } else if e.is(W_NS, "tr") {
                        let row = self.row(r, depth)?;
                        t.rows.push(row);
                    } else if e.is(W_NS, "sdt") {
                        // `w:sdt` вокруг строк: раскрывается.
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(c)) => {
                                    if c.is(W_NS, "sdtContent") {
                                        self.table_children(r, t, depth)?;
                                    } else {
                                        skip_subtree(r)?;
                                    }
                                }
                            }
                        }
                    } else if e.is(W_NS, "bookmarkStart") {
                        self.pending_bookmark(r, &e)?;
                    } else {
                        // `tblPr`, `tblPrEx`: оформление таблицы в модели не хранится.
                        if e.is(W_NS, "tblPrChange") {
                            self.tracked += 1;
                        }
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    fn grid(&mut self, r: &mut XmlReader<'_>, t: &mut SourceTable) -> Result<(), BodyErr> {
        let mut rep = PropsReport::default();
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "gridCol") {
                        if t.grid.len() >= MAX_GRID {
                            self.warn.one(W::TableGridTrimmed);
                        } else {
                            let w = int(e.attr(W_NS, "w"), &mut rep)
                                .map(|v| len(v, 0, rdk_model::MAX_PAGE_SIDE, &mut rep));
                            t.grid.push(w);
                        }
                    }
                    skip_subtree(r)?;
                }
            }
        }
        self.warn.props(&rep);
        Ok(())
    }

    fn row(&mut self, r: &mut XmlReader<'_>, depth: u32) -> Result<SourceRow, BodyErr> {
        self.count_element()?;
        let mut row = SourceRow::default();
        self.row_children(r, &mut row, depth)?;
        // Σ `gridSpan` не больше предела; лишнее содержимое переносится в последнюю ячейку.
        let mut sum = 0usize;
        let mut cells: Vec<SourceCell> = Vec::with_capacity(row.cells.len());
        for mut c in row.cells {
            let want = usize::from(c.grid_span).max(1);
            let room = MAX_GRID - sum;
            if room == 0 {
                self.warn.one(W::TableGridTrimmed);
                if let Some(last) = cells.last_mut() {
                    last.content.append(&mut c.content);
                }
                continue;
            }
            let span = want.min(room);
            if span != want {
                self.warn.one(W::TableGridTrimmed);
            }
            c.grid_span = u16::try_from(span).unwrap_or(1);
            sum += span;
            cells.push(c);
        }
        row.cells = cells;
        Ok(row)
    }

    fn row_children(
        &mut self,
        r: &mut XmlReader<'_>,
        row: &mut SourceRow,
        depth: u32,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "tc") {
                        let c = self.cell(r, depth)?;
                        row.cells.push(c);
                    } else if e.is(W_NS, "sdt") {
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(c)) => {
                                    if c.is(W_NS, "sdtContent") {
                                        self.row_children(r, row, depth)?;
                                    } else {
                                        skip_subtree(r)?;
                                    }
                                }
                            }
                        }
                    } else if e.is(W_NS, "bookmarkStart") {
                        self.pending_bookmark(r, &e)?;
                    } else if e.is(W_NS, "trPr") {
                        self.count_marks(r, &["ins", "del", "trPrChange"])?;
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    /// Читает свойства (`trPr`) до конца, считая пометки исправлений с такими именами.
    fn count_marks(&mut self, r: &mut XmlReader<'_>, names: &[&str]) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.name.ns.as_ref() == W_NS && names.contains(&e.name.local.as_str()) {
                        self.tracked += 1;
                    }
                    skip_subtree(r)?;
                }
            }
        }
    }

    /// `w:bookmarkStart` вне абзаца: `_rdk…` относится к следующему абзацу, прочие пропускаются.
    fn pending_bookmark(&mut self, r: &mut XmlReader<'_>, e: &Element) -> Result<(), BodyErr> {
        if let Some(b) = self.rdk_bookmark(e) {
            self.pending.push(b);
        }
        skip_subtree(r)?;
        Ok(())
    }

    fn cell(&mut self, r: &mut XmlReader<'_>, depth: u32) -> Result<SourceCell, BodyErr> {
        self.count_element()?;
        let mut cell = SourceCell {
            grid_span: 1,
            v_merge: None,
            content: Vec::new(),
        };
        let mut content = Vec::new();
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "tcPr") {
                        self.cell_props(r, &mut cell)?;
                    } else {
                        self.block_child(r, &e, &mut content, depth, false)?;
                    }
                }
            }
        }
        cell.content = content;
        Ok(cell)
    }

    fn cell_props(&mut self, r: &mut XmlReader<'_>, cell: &mut SourceCell) -> Result<(), BodyErr> {
        let mut rep = PropsReport::default();
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "gridSpan") {
                        if let Some(v) = int(e.attr(W_NS, "val"), &mut rep) {
                            let c = v.clamp(1, i64::try_from(MAX_GRID).unwrap_or(64));
                            if c != v {
                                rep.clamped += 1;
                            }
                            cell.grid_span = u16::try_from(c).unwrap_or(1);
                        }
                    } else if ["cellIns", "cellDel", "cellMerge", "tcPrChange"]
                        .iter()
                        .any(|n| e.is(W_NS, n))
                    {
                        self.tracked += 1;
                    } else if e.is(W_NS, "vMerge") {
                        cell.v_merge = Some(match e.attr(W_NS, "val").map(str::trim) {
                            Some("restart") => VMerge::Restart,
                            _ => VMerge::Continue,
                        });
                    }
                    skip_subtree(r)?;
                }
            }
        }
        self.warn.props(&rep);
        Ok(())
    }

    // ---------- абзацы ----------

    fn paragraph(
        &mut self,
        r: &mut XmlReader<'_>,
    ) -> Result<(SourceParagraph, Option<ParsedSect>), BodyErr> {
        self.paragraphs += 1;
        if self.paragraphs > MAX_PARAGRAPHS {
            return Err(BodyErr::Limit(ContentLimit::Paragraphs));
        }
        let index = self.next_index();
        let mut acc = Acc {
            bookmarks: std::mem::take(&mut self.pending),
            ..Acc::default()
        };
        let mut ppr: Option<ParsedPPr> = None;
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "pPr") {
                        let p = read_ppr(r)?;
                        self.warn.props(&p.report);
                        self.tracked += p.tracked;
                        ppr = Some(p);
                    } else {
                        self.inline_child(r, &e, &mut acc, None)?;
                    }
                }
            }
        }
        // Поле не закрыто в абзаце (составное поле на несколько абзацев): закрывается здесь.
        if !acc.frames.is_empty() || acc.overflow > 0 {
            self.warn.one(W::FieldResultOnly);
        }
        while !acc.frames.is_empty() {
            self.finish_field(&mut acc);
        }
        self.atoms += acc.count;
        let mut content = std::mem::take(&mut acc.out);
        canonicalize(&mut content);
        let ppr = ppr.unwrap_or_default();
        let sect = ppr.section.clone();
        let p = self.build_paragraph(index, content, acc.bookmarks, ppr);
        Ok((p, sect))
    }

    fn build_paragraph(
        &mut self,
        index: u32,
        content: Vec<Inline>,
        bookmarks: Vec<RdkBookmark>,
        ppr: ParsedPPr,
    ) -> SourceParagraph {
        let styles = self.env.styles;
        let docx_id = ppr
            .style
            .as_deref()
            .map(normalize_style_id)
            .filter(|s| !s.is_empty());
        let style = docx_id.as_ref().and_then(|s| styles.ids.get(s).cloned());
        // Для нумерации — стиль абзаца, иначе стиль по умолчанию.
        let eff_style = style.clone().or_else(|| styles.default_paragraph.clone());
        let style_id = docx_id.or_else(|| self.default_docx_id.clone());
        let style_num = eff_style.as_ref().and_then(|s| self.style_numref(s));
        let num = self.renderer.next(ParagraphNum {
            direct: ppr.num.as_ref(),
            style: style_num.as_ref(),
            style_id: style_id.as_deref(),
        });
        let mut props: ParagraphProps = ppr.props;
        let mut auto_number = None;
        if let Some(n) = num {
            if n.bullet {
                let m = bullet_marker(&n.label);
                if !m.is_empty() {
                    props.list_marker = Some(m);
                }
            } else {
                auto_number = Some(AutoNumber {
                    label: n.label,
                    num_id: n.num_id,
                    ilvl: n.ilvl,
                    suff: match n.suff {
                        Suff::Tab => NumberSeparator::Tab,
                        Suff::Space => NumberSeparator::Space,
                        Suff::Nothing => NumberSeparator::None,
                    },
                    run_props: n.run_props,
                });
            }
        }
        let style_kind = style.as_ref().and_then(|s| kind_of_style(s.as_str()));
        let last = bookmarks.iter().rev().find(|b| !b.duplicate).copied();
        SourceParagraph {
            index,
            content,
            style,
            props,
            auto_number,
            id_hint: last.map(|b| b.id),
            kind_hint: last.and_then(|b| b.kind).or(style_kind),
            bookmarks,
        }
    }

    /// `numPr` стиля с учётом `basedOn` (поле за полем: ближайший стиль цепочки со значением).
    fn style_numref(&mut self, sid: &StyleId) -> Option<NumRef> {
        if let Some(c) = self.style_num.get(sid) {
            return *c;
        }
        let styles = self.env.styles;
        let mut merged = NumRef::default();
        let mut seen: BTreeSet<&StyleId> = BTreeSet::new();
        let mut cur = Some(sid);
        while let Some(id) = cur {
            if !seen.insert(id) || seen.len() > MAX_BASED_ON {
                break;
            }
            if let Some(n) = styles.style_num.get(id) {
                merged.num_id = merged.num_id.or(n.num_id);
                merged.ilvl = merged.ilvl.or(n.ilvl);
            }
            cur = styles
                .profile
                .styles
                .get(id)
                .and_then(|s| s.based_on.as_ref());
        }
        let res = (merged.num_id.is_some() || merged.ilvl.is_some()).then_some(merged);
        self.style_num.insert(sid.clone(), res);
        res
    }

    // ---------- содержимое абзаца ----------

    fn inline_container(
        &mut self,
        r: &mut XmlReader<'_>,
        acc: &mut Acc,
        link: Option<&str>,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => self.inline_child(r, &e, acc, link)?,
            }
        }
    }

    fn inline_child(
        &mut self,
        r: &mut XmlReader<'_>,
        e: &Element,
        acc: &mut Acc,
        link: Option<&str>,
    ) -> Result<(), BodyErr> {
        if e.is(W_NS, "r") {
            self.run_el(r, acc, link)?;
        } else if e.is(W_NS, "hyperlink") {
            let own = self.hyperlink_target(e);
            self.inline_container(r, acc, own.as_deref().or(link))?;
        } else if e.is(W_NS, "fldSimple") {
            let instr: String = e
                .attr(W_NS, "instr")
                .unwrap_or("")
                .chars()
                .take(MAX_INSTR)
                .collect();
            self.begin_field(acc, instr, true);
            self.inline_container(r, acc, link)?;
            // Если начало поля не поместилось в предел вложенности, закрывать нечего.
            if acc.overflow > 0 {
                acc.overflow -= 1;
            } else {
                self.finish_field(acc);
            }
        } else if e.is(W_NS, "smartTag")
            || e.is(W_NS, "customXml")
            || e.is(W_NS, "sdtContent")
            || e.is(W_NS, "dir")
            || e.is(W_NS, "bdo")
        {
            self.inline_container(r, acc, link)?;
        } else if e.is(W_NS, "sdt") {
            loop {
                match r.next_event()? {
                    None => return Err(XmlError::Malformed.into()),
                    Some(XmlEvent::End) => break,
                    Some(XmlEvent::Text(_)) => {}
                    Some(XmlEvent::Start(c)) => {
                        if c.is(W_NS, "sdtContent") {
                            self.inline_container(r, acc, link)?;
                        } else {
                            skip_subtree(r)?;
                        }
                    }
                }
            }
        } else if e.is(W_NS, "ins") || e.is(W_NS, "moveTo") {
            self.tracked += 1;
            if self.env.mode == TrackedChanges::RejectAll {
                skip_subtree(r)?;
            } else {
                self.inline_container(r, acc, link)?;
            }
        } else if e.is(W_NS, "del") || e.is(W_NS, "moveFrom") {
            self.tracked += 1;
            if self.env.mode == TrackedChanges::RejectAll {
                self.inline_container(r, acc, link)?;
            } else {
                skip_subtree(r)?;
            }
        } else if e.is(MC_NS, "AlternateContent") {
            read_alternate(r, |r, c| self.inline_child(r, c, acc, link))?;
        } else if e.is(W_NS, "bookmarkStart") {
            self.bookmark(e, acc);
            skip_subtree(r)?;
        } else if e.is(M_NS, "oMath") || e.is(M_NS, "oMathPara") {
            self.warn.one(W::ObjectDropped);
            skip_subtree(r)?;
        } else {
            if !(e.name.ns.as_ref() == W_NS && is_silent(&e.name.local)) {
                self.warn.one(W::UnknownContentDropped);
            }
            skip_subtree(r)?;
        }
        Ok(())
    }

    /// Адрес ссылки `w:hyperlink`: внешний допустимый — `Some`; внутренний (`w:anchor`) — текст.
    fn hyperlink_target(&mut self, e: &Element) -> Option<String> {
        let id = e.attr(R_NS, "id")?;
        let url = self.env.links.get(id)?;
        self.check_link(url)
    }

    /// Допустимая схема (`http`, `https`, `mailto`), без пробелов и управляющих символов;
    /// иначе — `None` и `unsafeLinkDropped` (текст ссылки остаётся обычным текстом).
    fn check_link(&mut self, url: &str) -> Option<String> {
        let clean: String = url
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .nfc()
            .collect();
        if clean.chars().count() <= MAX_LINK
            && !clean.chars().any(char::is_whitespace)
            && !clean.starts_with('#')
            && link_allowed(&clean)
        {
            Some(clean)
        } else {
            self.warn.one(W::UnsafeLinkDropped);
            None
        }
    }

    /// Закладка `_rdk…`; повтор UUID помечается `duplicate`.
    fn rdk_bookmark(&mut self, e: &Element) -> Option<RdkBookmark> {
        let (kind, id) = parse_rdk_bookmark(e.attr(W_NS, "name")?)?;
        let duplicate = !self.seen_ids.insert(id);
        if duplicate {
            self.warn.one(W::BookmarkDuplicate);
        }
        Some(RdkBookmark {
            id,
            kind,
            duplicate,
        })
    }

    fn bookmark(&mut self, e: &Element, acc: &mut Acc) {
        if let Some(b) = self.rdk_bookmark(e) {
            acc.bookmarks.push(b);
        }
    }

    fn check_atoms(&self, acc: &Acc) -> Result<(), BodyErr> {
        if self.atoms.saturating_add(acc.count) > MAX_ATOMS {
            return Err(BodyErr::Limit(ContentLimit::Atoms));
        }
        Ok(())
    }

    // ---------- фрагменты ----------

    fn run_el(
        &mut self,
        r: &mut XmlReader<'_>,
        acc: &mut Acc,
        link: Option<&str>,
    ) -> Result<(), BodyErr> {
        let mut st = RunState {
            marks: RunProps::default(),
            style: None,
            buf: String::new(),
        };
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    self.run_child(r, &e, &mut st, acc, link)?;
                    self.check_atoms(acc)?;
                }
            }
        }
        flush(&mut st, acc, link);
        Ok(())
    }

    fn run_child(
        &mut self,
        r: &mut XmlReader<'_>,
        e: &Element,
        st: &mut RunState,
        acc: &mut Acc,
        link: Option<&str>,
    ) -> Result<(), BodyErr> {
        if e.name.ns.as_ref() != W_NS {
            if e.is(MC_NS, "AlternateContent") {
                return read_alternate(r, |r, c| self.run_child(r, c, st, acc, link));
            }
            if e.is(M_NS, "oMath") || e.is(M_NS, "oMathPara") {
                self.warn.one(W::ObjectDropped);
            } else {
                self.warn.one(W::UnknownContentDropped);
            }
            skip_subtree(r)?;
            return Ok(());
        }
        match e.name.local.as_str() {
            "rPr" => {
                let p = read_rpr(r, self.env.theme)?;
                self.warn.props(&p.report);
                self.tracked += p.tracked;
                st.marks = p.props;
                st.style = p
                    .style
                    .as_deref()
                    .map(normalize_style_id)
                    .and_then(|s| self.env.styles.ids.get(&s).cloned());
            }
            "t" | "delText" => {
                let t = read_text(r)?;
                self.add_text(&t, st);
            }
            "instrText" | "delInstrText" => {
                let t = read_text(r)?;
                if let Some(f) = acc.frames.last_mut()
                    && !f.in_result
                    && f.instr_len < MAX_INSTR
                {
                    // Не больше оставшегося места: время линейно по размеру части.
                    let before = f.instr.len();
                    f.instr.extend(t.chars().take(MAX_INSTR - f.instr_len));
                    f.instr_len += f.instr[before..].chars().count();
                }
            }
            "tab" => {
                flush(st, acc, link);
                acc.push(Inline::Tab);
                skip_subtree(r)?;
            }
            "br" => {
                flush(st, acc, link);
                acc.push(match e.attr(W_NS, "type").map(str::trim) {
                    Some("page") => Inline::PageBreak,
                    _ => Inline::LineBreak,
                });
                skip_subtree(r)?;
            }
            "cr" => {
                flush(st, acc, link);
                acc.push(Inline::LineBreak);
                skip_subtree(r)?;
            }
            "softHyphen" => {
                st.buf.push('\u{00AD}');
                skip_subtree(r)?;
            }
            "noBreakHyphen" => {
                st.buf.push('\u{2011}');
                skip_subtree(r)?;
            }
            "sym" => {
                let c = e
                    .attr(W_NS, "char")
                    .and_then(|h| u32::from_str_radix(h.trim(), 16).ok())
                    .and_then(char::from_u32)
                    .map(|c| map_symbol(c).unwrap_or(c))
                    .filter(|c| !c.is_control() && *c != '\u{FFFE}' && *c != '\u{FFFF}');
                if let Some(c) = c {
                    st.buf.push(c);
                } else {
                    self.warn.one(W::UnknownContentDropped);
                }
                skip_subtree(r)?;
            }
            "pgNum" => {
                flush(st, acc, link);
                acc.push(Inline::Field {
                    kind: FieldKind::Page,
                    instruction: None,
                    result: String::new(),
                });
                skip_subtree(r)?;
            }
            "fldChar" => {
                flush(st, acc, link);
                match e.attr(W_NS, "fldCharType").map(str::trim) {
                    Some("begin") => self.begin_field(acc, String::new(), false),
                    Some("separate") => {
                        if acc.overflow == 0
                            && let Some(f) = acc.frames.last_mut()
                        {
                            f.in_result = true;
                        }
                    }
                    Some("end") => {
                        if acc.overflow > 0 {
                            acc.overflow -= 1;
                        } else {
                            self.finish_field(acc);
                        }
                    }
                    _ => {}
                }
                skip_subtree(r)?;
            }
            "drawing" | "pict" | "object" => {
                self.warn.one(W::ObjectDropped);
                skip_subtree(r)?;
            }
            "footnoteReference" | "endnoteReference" => {
                // Сноски — S1-14: пока ссылка отбрасывается с предупреждением.
                self.warn.one(W::UnknownContentDropped);
                skip_subtree(r)?;
            }
            "commentReference" => {
                self.warn.one(W::CommentsDropped);
                skip_subtree(r)?;
            }
            other => {
                if !is_silent(other) {
                    self.warn.one(W::UnknownContentDropped);
                }
                skip_subtree(r)?;
            }
        }
        Ok(())
    }

    /// Текст `w:t`: переводы строк и табуляции — пробелом, управляющие символы удаляются.
    fn add_text(&mut self, t: &str, st: &mut RunState) {
        let mut removed = 0u32;
        for c in t.chars() {
            match c {
                '\t' | '\n' | '\r' => st.buf.push(' '),
                c if c.is_control() || c == '\u{FFFE}' || c == '\u{FFFF}' => removed += 1,
                c => st.buf.push(c),
            }
        }
        self.warn.add(W::InvalidCharsRemoved, removed);
    }

    // ---------- поля ----------

    fn begin_field(&mut self, acc: &mut Acc, instr: String, in_result: bool) {
        if acc.frames.len() >= MAX_FIELD_DEPTH {
            acc.overflow += 1;
            return;
        }
        let instr_len = instr.chars().count();
        acc.frames.push(Frame {
            instr,
            instr_len,
            in_result,
            result: Vec::new(),
        });
    }

    fn finish_field(&mut self, acc: &mut Acc) {
        let Some(f) = acc.frames.pop() else { return };
        let instr = f.instr.trim().to_owned();
        let word = instr
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        match word.as_str() {
            "PAGE" | "NUMPAGES" => {
                let kind = if word == "PAGE" {
                    FieldKind::Page
                } else {
                    FieldKind::NumPages
                };
                acc.push(Inline::Field {
                    kind,
                    instruction: None,
                    result: plain_text(&f.result),
                });
            }
            "HYPERLINK" => {
                let url = hyperlink_instr(&instr).and_then(|u| self.check_link(&u));
                for mut i in f.result {
                    if let (Some(u), Inline::Text { link, .. }) = (&url, &mut i)
                        && link.is_none()
                    {
                        *link = Some(u.clone());
                    }
                    acc.push(i);
                }
            }
            _ => {
                self.warn.one(W::FieldResultOnly);
                for i in f.result {
                    acc.push(i);
                }
            }
        }
    }
}

/// Выталкивает накопленный текст фрагмента в содержимое (NFC).
fn flush(st: &mut RunState, acc: &mut Acc, link: Option<&str>) {
    if st.buf.is_empty() {
        return;
    }
    let mut text = std::mem::take(&mut st.buf);
    if !is_nfc(&text) {
        text = text.nfc().collect();
    }
    acc.push(Inline::Text {
        text,
        marks: st.marks.clone(),
        style: st.style.clone(),
        link: link.map(str::to_owned),
    });
}

/// Читает текст элемента (`w:t`) до его конца.
fn read_text(r: &mut XmlReader<'_>) -> Result<String, XmlError> {
    let mut s = String::new();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(s),
            Some(XmlEvent::Text(t)) => s.push_str(&t),
            Some(XmlEvent::Start(_)) => skip_subtree(r)?,
        }
    }
}

/// Простой текст результата поля: без управляющих символов.
fn plain_text(items: &[Inline]) -> String {
    let mut s = String::new();
    for i in items {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Tab | Inline::LineBreak | Inline::PageBreak => s.push(' '),
            Inline::Field { result, .. } => s.push_str(result),
            _ => {}
        }
    }
    s
}

/// Адрес из кода `HYPERLINK url …` или `HYPERLINK "url" …` (первое слово не-ключ; значения
/// ключей `\o "…"`, `\t "…"`, `\m` пропускаются); ссылка на закладку (`\l`) — `None`.
fn hyperlink_instr(instr: &str) -> Option<String> {
    // Слова; слово в кавычках — одно слово.
    let mut words: Vec<(String, bool)> = Vec::new();
    let mut it = instr.chars().peekable();
    while let Some(&c) = it.peek() {
        if c.is_whitespace() {
            it.next();
        } else if c == '"' {
            it.next();
            let w: String = it.by_ref().take_while(|&ch| ch != '"').collect();
            words.push((w, true));
        } else {
            let mut w = String::new();
            while let Some(&ch) = it.peek() {
                if ch.is_whitespace() {
                    break;
                }
                w.push(ch);
                it.next();
            }
            words.push((w, false));
        }
        if words.len() > 64 {
            break;
        }
    }
    let mut iter = words.into_iter().skip(1); // «HYPERLINK»
    let mut url = None;
    while let Some((w, quoted)) = iter.next() {
        if !quoted && w.starts_with('\\') {
            if w.eq_ignore_ascii_case("\\l") {
                return None;
            }
            // `\o`, `\t` — со значением; `\m`, `\n` — без.
            if w.eq_ignore_ascii_case("\\o") || w.eq_ignore_ascii_case("\\t") {
                iter.next();
            }
        } else if url.is_none() && !w.is_empty() {
            url = Some(w);
        }
    }
    url
}

/// Служебные элементы без видимого эффекта (ADR-0008, «служебное без видимого эффекта»).
fn is_silent(local: &str) -> bool {
    matches!(
        local,
        "bookmarkStart"
            | "bookmarkEnd"
            | "proofErr"
            | "permStart"
            | "permEnd"
            | "commentRangeStart"
            | "commentRangeEnd"
            | "moveFromRangeStart"
            | "moveFromRangeEnd"
            | "moveToRangeStart"
            | "moveToRangeEnd"
            | "lastRenderedPageBreak"
            | "annotationRef"
            | "separator"
            | "continuationSeparator"
            | "footnoteRef"
            | "endnoteRef"
            | "noProof"
            | "webHidden"
            | "sdtPr"
            | "sdtEndPr"
            | "tblPrEx"
            | "customXmlPr"
            | "smartTagPr"
            | "customXmlInsRangeStart"
            | "customXmlInsRangeEnd"
            | "customXmlDelRangeStart"
            | "customXmlDelRangeEnd"
    )
}

/// Вид СЕ по коду закладки `_rdk<k>_…` (ADR-0008, раздел 3).
fn kind_of_code(c: char) -> Option<CeKind> {
    Some(match c {
        't' => CeKind::Title,
        'h' => CeKind::Header,
        'e' => CeKind::Preamble,
        's' => CeKind::Section,
        'p' => CeKind::Point,
        'u' => CeKind::Subpoint,
        'a' => CeKind::Paragraph,
        'b' => CeKind::Table,
        'r' => CeKind::TableRow,
        'c' => CeKind::TableColumn,
        'x' => CeKind::Appendix,
        'g' => CeKind::Signatures,
        'o' => CeKind::Other,
        'f' => CeKind::Footnote,
        _ => return None,
    })
}

/// Строгий разбор имени закладки: `_rdk<k>_<32 hex, нижний регистр, UUID v4>` (ADR-0008,
/// раздел 3). Принимается и прежняя форма спайка S1-03 `_rdk_<32 hex>` (без кода вида).
pub(crate) fn parse_rdk_bookmark(name: &str) -> Option<(Option<CeKind>, CeId)> {
    let rest = name.strip_prefix("_rdk")?;
    let (kind, hex) = if let Some(h) = rest.strip_prefix('_') {
        (None, h)
    } else {
        let mut it = rest.chars();
        let k = kind_of_code(it.next()?)?;
        (Some(k), it.as_str().strip_prefix('_')?)
    };
    let b = hex.as_bytes();
    if b.len() != 32
        || !b
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
    {
        return None;
    }
    // Версия 4 и вариант RFC 4122.
    if b.get(12) != Some(&b'4') || !matches!(b.get(16), Some(b'8' | b'9' | b'a' | b'b')) {
        return None;
    }
    let s = format!(
        "{}-{}-{}-{}-{}",
        hex.get(0..8)?,
        hex.get(8..12)?,
        hex.get(12..16)?,
        hex.get(16..20)?,
        hex.get(20..32)?
    );
    CeId::parse(&s).map(|id| (kind, id))
}

/// Вид СЕ по стилю профиля (ADR-0008, раздел 3: стили видов СЕ).
fn kind_of_style(id: &str) -> Option<CeKind> {
    use crate::styles::extra_ids as x;
    use rdk_model::style::ids;
    Some(match id {
        i if i == ids::SECTION_HEADING => CeKind::Section,
        i if i == ids::POINT => CeKind::Point,
        i if i == ids::SUBPOINT => CeKind::Subpoint,
        i if i == ids::PARAGRAPH => CeKind::Paragraph,
        i if i == x::DOCUMENT_TITLE => CeKind::Title,
        i if i == x::PREAMBLE => CeKind::Preamble,
        i if i == x::APPENDIX => CeKind::Appendix,
        i if i == x::REQUISITES => CeKind::Signatures,
        _ => return None,
    })
}

/// Известные символы Symbol/Wingdings из области частного использования (U+F0xx), которыми Word
/// записывает маркеры и `w:sym`, → обычные символы Юникода.
fn map_symbol(c: char) -> Option<char> {
    Some(match c {
        '\u{F0B7}' => '•',
        '\u{F0A7}' => '▪',
        '\u{F0D8}' => '➢',
        '\u{F0FC}' => '✓',
        _ => return None,
    })
}

/// Маркер списка: известные символы U+F0xx заменяются обычными («•», «▪», «➢», «✓»), прочие
/// из этой области — «•»; остальное — как есть (NFC).
fn bullet_marker(label: &str) -> String {
    let s: String = label
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            map_symbol(c).unwrap_or(if ('\u{F000}'..='\u{F0FF}').contains(&c) {
                '•'
            } else {
                c
            })
        })
        .collect();
    clean_text(&s)
}
