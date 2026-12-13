//! Содержимое DOCX → `SourceDocument` (S1-13, S1-14; IO-1, IO-7, PARSE-3, MODEL-1; ADR-0008,
//! п. 4 перечня).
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
//! - разделы (`w:sectPr` в абзаце и в конце тела) и их колонтитулы (`default`/`first`/`even`);
//! - сноски и концевые сноски (`footnotes.xml`, `endnotes.xml`; разделители пропускаются);
//! - изображения (`w:drawing`, VML `w:pict` с `v:imagedata`): формат по сигнатуре, хранятся как
//!   есть, `assets/<sha256>.<ext>` ([`crate::image`]); плавающие становятся встроенными;
//! - исправления (`ins`/`del`/`moveFrom`/`moveTo`, метка абзаца, строки и ячейки таблиц,
//!   `rPrChange`/`pPrChange`/`tcPrChange`/`tblGridChange`/`sectPrChange`) — по режиму
//!   [`TrackedChanges`];
//! - номера автонумерации: `numPr` стиля раскрывается по цепочке `basedOn` здесь, затем
//!   абзац подаётся отрисовщику (S1-12) в порядке документа;
//! - NFC, недопустимые символы удаляются, значения приводятся к допустимым для `validate()`.
//!
//! Примечания и OLE/формулы/`altChunk` отбрасываются **с предупреждением**: молчаливых потерь
//! нет.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rdk_model::validate::MAX_IMAGE_SIDE;
use rdk_model::{
    Asset, AssetId, AutoNumber, CeId, CeKind, FieldKind, ImportWarningCode as W, Inline,
    LayoutCompat, NumberSeparator, PageSetup, ParagraphProps, RdkBookmark, RunProps, SourceBlock,
    SourceCell, SourceDocument, SourceFootnote, SourceHeaderFooter, SourceHfRefs, SourceParagraph,
    SourceRow, SourceSection, SourceTable, StyleId, VMerge, canonicalize, link::link_allowed,
    rdk::asset_id_for,
};
use unicode_normalization::{UnicodeNormalization, is_nfc};

use crate::error::{ContentLimit, DocxError, XmlError};
use crate::image::{ImageError, MAX_IMAGE_BYTES, sniff};
use crate::mc::{MC_NS, read_alternate};
use crate::numbering::{Numbering, NumberingRenderer, ParagraphNum, Suff};
use crate::opc::{Package, Relationship, Target};
use crate::props::{
    NumRef, ParsedPPr, ParsedSect, PropsReport, R_NS, ThemeFonts, W_NS, clean_text, int, len,
    read_ppr, read_rpr, read_sect_pr, skip_subtree,
};
use crate::styles::{ImportedStyles, normalize_style_id};
use crate::warnings::Warnings;
use crate::xml::{Element, XmlEvent, XmlReader};
use rdk_model::container::ContainerError;

/// Пространство имён формул Office Math.
const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
/// Пространство имён DrawingML (`a:`).
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// Пространство имён рисунков в тексте (`wp:`).
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
/// Идентификатор `a:graphicData` для обычной картинки.
const PIC_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
/// Пространство имён VML.
const VML_NS: &str = "urn:schemas-microsoft-com:vml";
/// Начало типа связи пакета.
const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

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
/// Предел сносок и концевых сносок вместе (S1-14).
pub const MAX_NOTES: usize = 50_000;
/// Предел вложенных составных полей в абзаце.
const MAX_FIELD_DEPTH: usize = 64;
/// Предел длины кода поля, символов.
const MAX_INSTR: usize = 4096;
/// Предел длины адреса ссылки, символов.
const MAX_LINK: usize = 4096;
/// Предел цепочки `basedOn` при раскрытии `numPr` стиля (как в модели).
const MAX_BASED_ON: usize = 32;
/// Предел длины замещающего текста изображения, символов.
const MAX_ALT: usize = 1000;
/// EMU в пикселе при 96 dpi (размер изображения, когда в документе его нет).
const EMU_PER_PX: i64 = 9525;

/// Режим обработки непринятых исправлений (`w:ins`/`w:del`/`w:moveFrom`/`w:moveTo`, метка
/// абзаца, строки и ячейки таблиц, `*PrChange`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackedChanges {
    /// Не решать за пользователя: импорт возвращает число исправлений (содержимое — как при
    /// принятии), оболочка спрашивает и повторяет импорт с выбором.
    #[default]
    Fail,
    /// Принять все: вставленное остаётся, удалённое пропадает.
    AcceptAll,
    /// Отклонить все: вставленное пропадает, удалённое возвращается, свойства — прежние.
    RejectAll,
}

/// Внутренняя ошибка разбора содержимого.
#[derive(Debug)]
pub(crate) enum BodyErr {
    Xml(XmlError),
    Limit(ContentLimit),
    /// Ошибка пакета при чтении связанной части (изображение, колонтитул, сноски).
    Docx(DocxError),
}

impl From<XmlError> for BodyErr {
    fn from(e: XmlError) -> Self {
        Self::Xml(e)
    }
}

impl From<DocxError> for BodyErr {
    fn from(e: DocxError) -> Self {
        Self::Docx(e)
    }
}

/// Входные данные разбора содержимого.
pub(crate) struct BodyEnv<'a> {
    pub styles: &'a ImportedStyles,
    pub theme: &'a ThemeFonts,
    pub numbering: &'a Numbering,
    pub mode: TrackedChanges,
}

/// Результат разбора содержимого.
pub(crate) struct BodyOut {
    pub doc: SourceDocument,
    pub tracked_found: u32,
    pub assets: BTreeMap<AssetId, Asset>,
}

/// Разбирает содержимое пакета: сноски, основную часть, колонтитулы разделов.
pub(crate) fn read_content(
    pkg: &mut Package<'_>,
    env: &BodyEnv<'_>,
    warn: &mut Warnings,
) -> Result<BodyOut, DocxError> {
    let main = pkg.main_part().to_owned();
    let mut imp = Importer::new(env, warn, pkg, main);
    imp.run_all().map_err(|e| imp.lift(e))?;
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
    /// Сноски, на которые в абзаце поставлены ссылки (концевая?): в документ попадают только те,
    /// чья ссылка осталась в содержимом (не в коде поля и не в результате `PAGE`).
    notes: Vec<(SourceFootnote, bool)>,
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

/// Разобранный абзац до построения: ждёт, не сольётся ли он со следующим (метка абзаца).
struct RawPara {
    content: Vec<Inline>,
    bookmarks: Vec<RdkBookmark>,
    ppr: ParsedPPr,
}

/// Принятое изображение: имя в `assets/` и размер в пикселях (если известен).
type LoadedImage = (AssetId, Option<(u32, u32)>);

/// Что известно об изображении в `w:drawing`/`w:pict`.
#[derive(Default)]
struct PicInfo {
    floating: bool,
    cx: Option<i64>,
    cy: Option<i64>,
    descr: Option<String>,
    title: Option<String>,
    /// Объектов, кроме картинки (фигуры, текстовые рамки, диаграммы), или несколько картинок.
    other: bool,
    pics: u32,
    embed: Option<String>,
    /// Картинка не встроена, а связана (`r:link`).
    linked: bool,
    cropped: bool,
}

struct Importer<'a, 'w, 'p> {
    env: &'a BodyEnv<'a>,
    warn: &'w mut Warnings,
    pkg: &'w mut Package<'p>,
    main: String,
    /// Имя разбираемой части (для сообщений об ошибке).
    cur_part: String,
    /// Связи основной части (колонтитулы).
    main_rels: HashMap<String, Relationship>,
    /// Связи разбираемой части: `r:id` → связь.
    rels: HashMap<String, Relationship>,
    /// `r:id` → внешний адрес разбираемой части (`TargetMode="External"`, тип `hyperlink`).
    links: HashMap<String, String>,
    renderer: NumberingRenderer<'a>,
    /// `w:styleId` стиля абзаца по умолчанию.
    default_docx_id: Option<String>,
    /// Итоговый `numPr` стиля с учётом `basedOn`.
    style_num: HashMap<StyleId, Option<NumRef>>,
    seen_ids: HashSet<CeId>,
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
    /// Абзацы с удалённой меткой ждут следующего абзаца своего контейнера (слой на контейнер).
    carry: Vec<Option<RawPara>>,
    /// Идёт разбор сноски или колонтитула: ссылки на сноски недопустимы.
    in_part: bool,
    /// Определения сносок и концевых сносок: (концевая?, `w:id`) → блоки.
    note_defs: HashMap<(bool, i64), Vec<SourceBlock>>,
    footnotes: Vec<SourceFootnote>,
    synth: u64,
    hf_parts: Vec<SourceHeaderFooter>,
    hf_by_part: HashMap<String, Option<u32>>,
    assets: BTreeMap<AssetId, Asset>,
    img_cache: HashMap<String, Option<LoadedImage>>,
    /// В таблице удалены строки или ячейки (нужно поправить `vMerge`).
    comments_part: bool,
    sections_out: Vec<SourceSection>,
}

impl<'a, 'w, 'p> Importer<'a, 'w, 'p> {
    fn new(
        env: &'a BodyEnv<'a>,
        warn: &'w mut Warnings,
        pkg: &'w mut Package<'p>,
        main: String,
    ) -> Self {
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
            pkg,
            cur_part: main.clone(),
            main,
            main_rels: HashMap::new(),
            rels: HashMap::new(),
            links: HashMap::new(),
            renderer: env.numbering.renderer(),
            default_docx_id,
            style_num: HashMap::new(),
            seen_ids: HashSet::new(),
            paragraphs: 0,
            elements: 0,
            tracked: 0,
            atoms: 0,
            pending: Vec::new(),
            blocks: Vec::new(),
            section_ends: Vec::new(),
            final_sect: None,
            base_page: env.styles.profile.page,
            carry: Vec::new(),
            in_part: false,
            note_defs: HashMap::new(),
            footnotes: Vec::new(),
            synth: 0,
            hf_parts: Vec::new(),
            hf_by_part: HashMap::new(),
            assets: BTreeMap::new(),
            img_cache: HashMap::new(),
            comments_part: false,
            sections_out: Vec::new(),
        }
    }

    fn lift(&self, e: BodyErr) -> DocxError {
        match e {
            BodyErr::Xml(x) => DocxError::xml(x, &self.cur_part),
            BodyErr::Limit(l) => DocxError::Limit(l),
            BodyErr::Docx(d) => d,
        }
    }

    /// Все части содержимого: сноски, основная часть, колонтитулы разделов.
    fn run_all(&mut self) -> Result<(), BodyErr> {
        let main = self.main.clone();
        let rels = self.pkg.relationships(&main)?;
        self.comments_part = rels
            .iter()
            .any(|r| r.rel_type == format!("{REL_BASE}comments"));
        self.main_rels = rels.into_iter().map(|r| (r.id.clone(), r)).collect();
        self.read_notes("footnotes", false)?;
        self.read_notes("endnotes", true)?;
        self.begin_part(&main)?;
        let xml = self.pkg.read_xml_part(&main)?;
        let mut r = XmlReader::new(&xml);
        self.run(&mut r)?;
        self.end_part(&r);
        if self.comments_part && !self.warn.has(W::CommentsDropped) {
            self.warn.one(W::CommentsDropped);
        }
        // Сноски без ссылки из тела пропадают (в том числе с удалёнными ссылками).
        if !self.note_defs.is_empty() {
            self.warn.add(
                W::UnknownContentDropped,
                u32::try_from(self.note_defs.len()).unwrap_or(u32::MAX),
            );
        }
        Ok(())
    }

    /// Переключение на часть: имя, связи, внешние адреса.
    fn begin_part(&mut self, name: &str) -> Result<(), BodyErr> {
        self.cur_part = name.to_owned();
        let rels = self.pkg.relationships(name)?;
        self.links = rels
            .iter()
            .filter_map(|r| match &r.target {
                Target::External(url) if r.rel_type == format!("{REL_BASE}hyperlink") => {
                    Some((r.id.clone(), url.clone()))
                }
                _ => None,
            })
            .collect();
        self.rels = rels.into_iter().map(|r| (r.id.clone(), r)).collect();
        Ok(())
    }

    /// Итоги разбора части: недопустимые символы и Strict.
    fn end_part(&mut self, r: &XmlReader<'_>) {
        self.warn
            .add(W::InvalidCharsRemoved, r.invalid_chars_removed());
        if r.is_strict() && !self.warn.has(W::StrictOoxml) {
            self.warn.one(W::StrictOoxml);
        }
    }

    /// Первая внутренняя часть основной части по типу связи.
    fn main_part_of(&self, kind: &str) -> Option<String> {
        let mut rels: Vec<&Relationship> = self
            .main_rels
            .values()
            .filter(|r| r.rel_type == format!("{REL_BASE}{kind}"))
            .collect();
        rels.sort_by(|a, b| a.id.cmp(&b.id));
        rels.into_iter().find_map(|r| match &r.target {
            Target::Internal(n) => Some(n.clone()),
            Target::External(_) => None,
        })
    }

    /// `footnotes.xml`/`endnotes.xml`: определения сносок. В порядок документа они попадают по
    /// порядку ссылок из тела.
    fn read_notes(&mut self, kind: &str, endnote: bool) -> Result<(), BodyErr> {
        let Some(name) = self.main_part_of(kind) else {
            return Ok(());
        };
        if !self.pkg.has_part(&name) {
            self.warn.one(W::PartUnreadable);
            return Ok(());
        }
        self.begin_part(&name)?;
        let xml = self.pkg.read_xml_part(&name)?;
        let mut r = XmlReader::new(&xml);
        let (root, item) = if endnote {
            ("endnotes", "endnote")
        } else {
            ("footnotes", "footnote")
        };
        match r.next_event()? {
            Some(XmlEvent::Start(e)) if e.is(W_NS, root) => {}
            _ => return Err(XmlError::Malformed.into()),
        }
        self.in_part = true;
        let saved = std::mem::replace(&mut self.renderer, self.env.numbering.renderer());
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if !e.is(W_NS, item) {
                        skip_subtree(&mut r)?;
                        continue;
                    }
                    let id = int(e.attr(W_NS, "id"), &mut PropsReport::default());
                    let special = matches!(
                        e.attr(W_NS, "type").map(str::trim),
                        Some("separator" | "continuationSeparator" | "continuationNotice")
                    );
                    match id {
                        Some(id) if !special => {
                            if self.note_defs.len() >= MAX_NOTES {
                                return Err(BodyErr::Limit(ContentLimit::Footnotes));
                            }
                            let blocks = self.container(&mut r)?;
                            if self.note_defs.insert((endnote, id), blocks).is_some() {
                                self.warn.one(W::UnknownContentDropped);
                            }
                        }
                        _ => skip_subtree(&mut r)?,
                    }
                }
            }
        }
        self.warn.numbering(&self.renderer.warnings());
        self.renderer = saved;
        self.in_part = false;
        self.end_part(&r);
        Ok(())
    }

    /// Блоки одного контейнера (сноска, колонтитул) до его конца; незакрытые закладки пропадают
    /// с предупреждением.
    fn container(&mut self, r: &mut XmlReader<'_>) -> Result<Vec<SourceBlock>, BodyErr> {
        let mut out = Vec::new();
        self.carry.push(None);
        self.blocks_in(r, &mut out, 0, false)?;
        self.flush_carry(&mut out, false);
        self.carry.pop();
        self.drop_pending();
        Ok(out)
    }

    fn drop_pending(&mut self) {
        let n = u32::try_from(self.pending.len()).unwrap_or(u32::MAX);
        self.warn.add(W::BookmarkOrphaned, n);
        self.pending.clear();
    }

    /// Временный UUID сноски без закладки (`parser` назначит свой).
    fn synth_id(&mut self) -> Option<CeId> {
        for _ in 0..64 {
            self.synth = self.synth.saturating_add(1);
            if let Some(id) = CeId::parse(&format!("53594e46-0000-4000-8000-{:012x}", self.synth))
                && self.seen_ids.insert(id)
            {
                return Some(id);
            }
        }
        None
    }

    fn finish(mut self) -> BodyOut {
        match self.env.mode {
            TrackedChanges::AcceptAll => self.warn.add(W::TrackedChangesAccepted, self.tracked),
            TrackedChanges::RejectAll => self.warn.add(W::TrackedChangesRejected, self.tracked),
            TrackedChanges::Fail => {}
        }
        self.warn.numbering(&self.renderer.warnings());
        let mut blocks = std::mem::take(&mut self.blocks);
        let sections = std::mem::take(&mut self.sections_out);
        let mut footnotes = std::mem::take(&mut self.footnotes);
        let mut hf = std::mem::take(&mut self.hf_parts);
        // Номера блоков — сквозные в порядке: тело, сноски, колонтитулы.
        let mut n = 0u32;
        renumber(&mut blocks, &mut n);
        for f in &mut footnotes {
            renumber(&mut f.blocks, &mut n);
        }
        for h in &mut hf {
            renumber(&mut h.blocks, &mut n);
        }
        BodyOut {
            doc: SourceDocument {
                blocks,
                sections,
                compat: LayoutCompat::default(),
                footnotes,
                headers_footers: hf,
                even_and_odd_headers: false,
            },
            tracked_found: self.tracked,
            assets: self.assets,
        }
    }

    /// Разделы: первый блок — сразу после конца предыдущего; последний раздел — по `sectPr`
    /// тела. Раздел без блоков (последний абзац уже закрыл раздел) отбрасывается. Колонтитулы
    /// раздела, которых в нём нет, наследуются от предыдущего (как в Word).
    fn build_sections(&mut self, n_blocks: usize) -> Result<Vec<SourceSection>, BodyErr> {
        let ends = std::mem::take(&mut self.section_ends);
        let mut rep = PropsReport::default();
        let mut out = Vec::new();
        let mut start = 0usize;
        // Нет `sectPr` в теле, а разделы в абзацах есть: хвост — раздел с параметрами по умолчанию.
        let tail = self
            .final_sect
            .take()
            .or_else(|| (!ends.is_empty()).then(ParsedSect::default));
        let all: Vec<(Option<usize>, ParsedSect)> = ends
            .into_iter()
            .map(|(end, s)| (Some(end), s))
            .chain(tail.map(|s| (None, s)))
            .collect();
        let mut inherit: [Option<u32>; 6] = [None; 6];
        for (end, s) in all {
            let s = if self.env.mode == TrackedChanges::RejectAll {
                s.reverted()
            } else {
                s
            };
            // Колонтитулы — только у оставшихся разделов (пустой хвост отбрасывается).
            if start < n_blocks {
                for (i, slot) in inherit.iter_mut().enumerate() {
                    if let Some(rid) = s.hf.get(i).and_then(Option::as_ref) {
                        *slot = self.hf_index(rid)?;
                    }
                }
                out.push(SourceSection {
                    first_block: u32::try_from(start).unwrap_or(u32::MAX),
                    page: s.page(&self.base_page, &mut rep),
                    title_page: s.title_page,
                    break_kind: s.break_kind,
                    headers: SourceHfRefs {
                        default: inherit[0],
                        first: inherit[1],
                        even: inherit[2],
                    },
                    footers: SourceHfRefs {
                        default: inherit[3],
                        first: inherit[4],
                        even: inherit[5],
                    },
                });
            }
            if let Some(e) = end {
                start = e + 1;
            }
        }
        self.warn.props(&rep);
        Ok(out)
    }

    /// Колонтитул по `r:id` из `w:headerReference`/`w:footerReference`: индекс в списке
    /// колонтитулов; одна часть разбирается один раз, сколько бы разделов на неё ни ссылалось.
    fn hf_index(&mut self, rid: &str) -> Result<Option<u32>, BodyErr> {
        let Some(rel) = self.main_rels.get(rid).cloned() else {
            self.warn.one(W::PartUnreadable);
            return Ok(None);
        };
        let header = rel.rel_type == format!("{REL_BASE}header");
        let Target::Internal(name) = rel.target else {
            self.warn.one(W::PartUnreadable);
            return Ok(None);
        };
        if !header && rel.rel_type != format!("{REL_BASE}footer") {
            self.warn.one(W::PartUnreadable);
            return Ok(None);
        }
        if let Some(v) = self.hf_by_part.get(&name) {
            return Ok(*v);
        }
        let idx = self.read_hf(&name, header)?;
        self.hf_by_part.insert(name, idx);
        Ok(idx)
    }

    fn read_hf(&mut self, name: &str, header: bool) -> Result<Option<u32>, BodyErr> {
        if !self.pkg.has_part(name) {
            self.warn.one(W::PartUnreadable);
            return Ok(None);
        }
        self.begin_part(name)?;
        let xml = self.pkg.read_xml_part(name)?;
        let mut r = XmlReader::new(&xml);
        let root = if header { "hdr" } else { "ftr" };
        match r.next_event()? {
            Some(XmlEvent::Start(e)) if e.is(W_NS, root) => {}
            _ => return Err(XmlError::Malformed.into()),
        }
        self.in_part = true;
        let saved = std::mem::replace(&mut self.renderer, self.env.numbering.renderer());
        let blocks = self.container(&mut r)?;
        self.warn.numbering(&self.renderer.warnings());
        self.renderer = saved;
        self.in_part = false;
        self.end_part(&r);
        let idx = u32::try_from(self.hf_parts.len()).unwrap_or(u32::MAX);
        self.hf_parts.push(SourceHeaderFooter { blocks });
        Ok(Some(idx))
    }

    fn run(&mut self, r: &mut XmlReader<'_>) -> Result<(), BodyErr> {
        match r.next_event()? {
            Some(XmlEvent::Start(e)) if e.is(W_NS, "document") => {}
            _ => return Err(XmlError::Malformed.into()),
        }
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "body") {
                        let mut top = Vec::new();
                        self.carry.push(None);
                        self.blocks_in(r, &mut top, 0, true)?;
                        self.flush_carry(&mut top, true);
                        self.carry.pop();
                        self.drop_pending();
                        self.blocks = top;
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
        let n = self.blocks.len();
        self.sections_out = self.build_sections(n)?;
        Ok(())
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
            let mut raw = self.paragraph_raw(r)?;
            // Метка абзаца удалена (при принятии) или вставлена (при отклонении): абзац сливается
            // со следующим абзацем контейнера, и его свойства — свойства следующего (Word).
            let merge = match self.env.mode {
                TrackedChanges::RejectAll => raw.ppr.mark_ins,
                _ => raw.ppr.mark_del,
            };
            if let Some(mut c) = self.carry.last_mut().and_then(Option::take) {
                c.content.append(&mut raw.content);
                c.bookmarks.append(&mut raw.bookmarks);
                raw.content = c.content;
                raw.bookmarks = c.bookmarks;
            }
            if merge && let Some(slot) = self.carry.last_mut() {
                *slot = Some(raw);
            } else {
                self.push_para(raw, out, top);
            }
        } else if e.is(W_NS, "tbl") {
            self.flush_carry(out, top);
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
            let s = read_sect_pr(r)?;
            self.tracked += s.tracked;
            self.final_sect = Some(s);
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

    /// Строит абзац и кладёт его в `out`; `sectPr` абзаца закрывает раздел.
    fn push_para(&mut self, raw: RawPara, out: &mut Vec<SourceBlock>, top: bool) {
        let (p, sect) = self.build_raw(raw);
        out.push(SourceBlock::Paragraph(p));
        if top && let Some(s) = sect {
            self.section_ends.push((out.len().saturating_sub(1), s));
        }
    }

    /// Абзац, ждавший следующего, а следующего нет (конец контейнера, таблица): остаётся как есть.
    fn flush_carry(&mut self, out: &mut Vec<SourceBlock>, top: bool) {
        if let Some(raw) = self.carry.last_mut().and_then(Option::take) {
            self.push_para(raw, out, top);
        }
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
            index: 0,
            grid: Vec::new(),
            rows: Vec::new(),
        };
        self.table_children(r, &mut t, depth)?;
        let before = t.rows.len();
        t.rows.retain(|r| !r.cells.is_empty());
        if t.rows.len() != before {
            self.warn.one(W::EmptyTableDropped);
        }
        fix_vmerge(&mut t);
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
                        if let Some(row) = self.row(r, depth)? {
                            t.rows.push(row);
                        }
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
                    } else if e.is(W_NS, "tblPr") {
                        // Оформление таблицы в модели не хранится; исправление считается.
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(c)) => {
                                    if c.is(W_NS, "tblPrChange") {
                                        self.tracked += 1;
                                    }
                                    skip_subtree(r)?;
                                }
                            }
                        }
                    } else {
                        // `tblPrEx` и прочее: в модели не хранится.
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    fn grid(&mut self, r: &mut XmlReader<'_>, t: &mut SourceTable) -> Result<(), BodyErr> {
        let mut rep = PropsReport::default();
        let mut old: Option<Vec<Option<rdk_model::Emu>>> = None;
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "gridCol") {
                        self.grid_col(&e, &mut t.grid, &mut rep);
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "tblGridChange") {
                        // Прежняя сетка (`w:tblGridChange/w:tblGrid`): при отклонении — она.
                        self.tracked += 1;
                        let mut prev = Vec::new();
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(g)) => {
                                    if g.is(W_NS, "tblGrid") {
                                        loop {
                                            match r.next_event()? {
                                                None => return Err(XmlError::Malformed.into()),
                                                Some(XmlEvent::End) => break,
                                                Some(XmlEvent::Text(_)) => {}
                                                Some(XmlEvent::Start(c)) => {
                                                    if c.is(W_NS, "gridCol") {
                                                        self.grid_col(&c, &mut prev, &mut rep);
                                                    }
                                                    skip_subtree(r)?;
                                                }
                                            }
                                        }
                                    } else {
                                        skip_subtree(r)?;
                                    }
                                }
                            }
                        }
                        old = Some(prev);
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
        if self.env.mode == TrackedChanges::RejectAll
            && let Some(prev) = old
        {
            t.grid = prev;
        }
        self.warn.props(&rep);
        Ok(())
    }

    fn grid_col(
        &mut self,
        e: &Element,
        grid: &mut Vec<Option<rdk_model::Emu>>,
        rep: &mut PropsReport,
    ) {
        if grid.len() >= MAX_GRID {
            self.warn.one(W::TableGridTrimmed);
        } else {
            let w = int(e.attr(W_NS, "w"), rep).map(|v| len(v, 0, rdk_model::MAX_PAGE_SIDE, rep));
            grid.push(w);
        }
    }

    fn row(&mut self, r: &mut XmlReader<'_>, depth: u32) -> Result<Option<SourceRow>, BodyErr> {
        self.count_element()?;
        let mut row = SourceRow::default();
        let mut dropped = false;
        self.row_children(r, &mut row, depth, &mut dropped)?;
        if dropped {
            // Строка вставлена (отклонение) или удалена (принятие): её нет.
            return Ok(None);
        }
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
        Ok(Some(row))
    }

    fn row_children(
        &mut self,
        r: &mut XmlReader<'_>,
        row: &mut SourceRow,
        depth: u32,
        dropped: &mut bool,
    ) -> Result<(), BodyErr> {
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok(()),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "trPr") {
                        let (ins, del) = self.row_marks(r)?;
                        *dropped |= match self.env.mode {
                            TrackedChanges::RejectAll => ins,
                            _ => del,
                        };
                    } else if *dropped {
                        // Строка не войдёт в документ: её содержимое не разбирается (и не
                        // сдвигает нумерацию).
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "tc") {
                        if let Some(c) = self.cell(r, depth)? {
                            row.cells.push(c);
                        }
                    } else if e.is(W_NS, "sdt") {
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(c)) => {
                                    if c.is(W_NS, "sdtContent") {
                                        self.row_children(r, row, depth, dropped)?;
                                    } else {
                                        skip_subtree(r)?;
                                    }
                                }
                            }
                        }
                    } else if e.is(W_NS, "bookmarkStart") {
                        self.pending_bookmark(r, &e)?;
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
    }

    /// Читает `trPr` до конца: строка вставлена (`ins`, `moveTo`) или удалена (`del`,
    /// `moveFrom`); `trPrChange` только считается (свойств строки в модели нет).
    fn row_marks(&mut self, r: &mut XmlReader<'_>) -> Result<(bool, bool), BodyErr> {
        let (mut ins, mut del) = (false, false);
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => return Ok((ins, del)),
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "ins") || e.is(W_NS, "moveTo") {
                        ins = true;
                        self.tracked += 1;
                    } else if e.is(W_NS, "del") || e.is(W_NS, "moveFrom") {
                        del = true;
                        self.tracked += 1;
                    } else if e.is(W_NS, "trPrChange") {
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

    fn cell(&mut self, r: &mut XmlReader<'_>, depth: u32) -> Result<Option<SourceCell>, BodyErr> {
        self.count_element()?;
        let mut cell = SourceCell {
            grid_span: 1,
            v_merge: None,
            content: Vec::new(),
        };
        let mut content = Vec::new();
        let mut dropped = false;
        self.carry.push(None);
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if e.is(W_NS, "tcPr") {
                        dropped = self.cell_props(r, &mut cell)?;
                    } else if dropped {
                        skip_subtree(r)?;
                    } else {
                        self.block_child(r, &e, &mut content, depth, false)?;
                    }
                }
            }
        }
        self.flush_carry(&mut content, false);
        self.carry.pop();
        // Закладка `_rdk…` в ячейке привязывается только к абзацу этой же ячейки.
        self.drop_pending();
        if dropped {
            return Ok(None);
        }
        cell.content = content;
        Ok(Some(cell))
    }

    /// Читает `tcPr`; результат — ячейка вставлена (при отклонении) или удалена (при принятии)
    /// и должна быть исключена.
    fn cell_props(
        &mut self,
        r: &mut XmlReader<'_>,
        cell: &mut SourceCell,
    ) -> Result<bool, BodyErr> {
        let mut rep = PropsReport::default();
        let (mut ins, mut del) = (false, false);
        // Прежние свойства (`tcPrChange/tcPr`) и состояние объединения (`cellMerge`).
        let mut old: Option<(u16, Option<VMerge>)> = None;
        let mut merge: Option<(Option<VMerge>, Option<VMerge>)> = None;
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => break,
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    if cell_prop(&e, &mut cell.grid_span, &mut cell.v_merge, &mut rep) {
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "cellIns") {
                        ins = true;
                        self.tracked += 1;
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "cellDel") {
                        del = true;
                        self.tracked += 1;
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "cellMerge") {
                        self.tracked += 1;
                        let v = |n| match e.attr(W_NS, n).map(str::trim) {
                            Some("rest") => Some(VMerge::Restart),
                            Some("cont") => Some(VMerge::Continue),
                            _ => None,
                        };
                        merge = Some((v("vMerge"), v("vMergeOrig")));
                        skip_subtree(r)?;
                    } else if e.is(W_NS, "tcPrChange") {
                        self.tracked += 1;
                        let (mut span, mut vm) = (1u16, None);
                        loop {
                            match r.next_event()? {
                                None => return Err(XmlError::Malformed.into()),
                                Some(XmlEvent::End) => break,
                                Some(XmlEvent::Text(_)) => {}
                                Some(XmlEvent::Start(t)) => {
                                    if t.is(W_NS, "tcPr") {
                                        loop {
                                            match r.next_event()? {
                                                None => return Err(XmlError::Malformed.into()),
                                                Some(XmlEvent::End) => break,
                                                Some(XmlEvent::Text(_)) => {}
                                                Some(XmlEvent::Start(c)) => {
                                                    cell_prop(&c, &mut span, &mut vm, &mut rep);
                                                    skip_subtree(r)?;
                                                }
                                            }
                                        }
                                    } else {
                                        skip_subtree(r)?;
                                    }
                                }
                            }
                        }
                        old = Some((span, vm));
                    } else {
                        skip_subtree(r)?;
                    }
                }
            }
        }
        self.warn.props(&rep);
        let reject = self.env.mode == TrackedChanges::RejectAll;
        if reject && let Some((span, vm)) = old {
            cell.grid_span = span;
            cell.v_merge = vm;
        }
        if let Some((cur, orig)) = merge {
            cell.v_merge = if reject { orig } else { cur };
        }
        Ok(if reject { ins } else { del })
    }

    // ---------- абзацы ----------

    fn paragraph_raw(&mut self, r: &mut XmlReader<'_>) -> Result<RawPara, BodyErr> {
        self.paragraphs += 1;
        if self.paragraphs > MAX_PARAGRAPHS {
            return Err(BodyErr::Limit(ContentLimit::Paragraphs));
        }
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
        // Поле не закрыто в абзаце (составное поле на несколько абзацев): закрывается здесь,
        // предупреждение — одно на абзац.
        if !acc.frames.is_empty() || acc.overflow > 0 {
            self.warn.one(W::FieldResultOnly);
        }
        while !acc.frames.is_empty() {
            self.finish_field(&mut acc, false);
        }
        self.atoms += acc.count;
        let present: HashSet<CeId> = acc
            .out
            .iter()
            .filter_map(|i| match i {
                Inline::FootnoteRef { id } => Some(*id),
                _ => None,
            })
            .collect();
        for (n, endnote) in std::mem::take(&mut acc.notes) {
            if present.contains(&n.id) {
                if endnote {
                    self.warn.one(W::EndnotesAsFootnotes);
                }
                self.footnotes.push(n);
            } else {
                self.warn.one(W::UnknownContentDropped);
            }
        }
        Ok(RawPara {
            content: std::mem::take(&mut acc.out),
            bookmarks: acc.bookmarks,
            ppr: ppr.unwrap_or_default(),
        })
    }

    /// Строит абзац; при отклонении исправлений свойства возвращаются к прежним (`pPrChange`,
    /// `sectPrChange`).
    fn build_raw(&mut self, raw: RawPara) -> (SourceParagraph, Option<ParsedSect>) {
        let RawPara {
            mut content,
            bookmarks,
            mut ppr,
        } = raw;
        canonicalize(&mut content);
        let reject = self.env.mode == TrackedChanges::RejectAll;
        if reject && let Some(old) = ppr.old.take() {
            ppr.props = old.props;
            ppr.style = old.style;
            ppr.num = old.num;
        }
        let sect = ppr
            .section
            .clone()
            .map(|s| if reject { s.reverted() } else { s });
        let p = self.build_paragraph(content, bookmarks, ppr);
        (p, sect)
    }

    fn build_paragraph(
        &mut self,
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
            index: 0,
            content,
            style,
            props,
            auto_number,
            id_hint: last.map(|b| b.id),
            kind_hint: last.and_then(|b| b.kind).or(style_kind),
            bookmarks,
            outline_level: ppr
                .outline_level
                .or_else(|| eff_style.as_ref().and_then(|s| self.style_outline(s))),
        }
    }

    /// `outlineLvl` стиля: ближайший стиль цепочки `basedOn`, где он задан (S1-15).
    fn style_outline(&self, sid: &StyleId) -> Option<u8> {
        let styles = self.env.styles;
        let mut seen: BTreeSet<&StyleId> = BTreeSet::new();
        let mut cur = Some(sid);
        while let Some(id) = cur {
            if !seen.insert(id) || seen.len() > MAX_BASED_ON {
                break;
            }
            if let Some(o) = styles.style_outline.get(id) {
                return Some(*o);
            }
            cur = styles
                .profile
                .styles
                .get(id)
                .and_then(|s| s.based_on.as_ref());
        }
        None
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
                self.finish_field(acc, true);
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
        let url = self.links.get(id)?.clone();
        self.check_link(&url)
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
                let mut p = read_rpr(r, self.env.theme)?;
                self.warn.props(&p.report);
                self.tracked += p.tracked;
                // Отклонение `rPrChange`: прежнее форматирование.
                if self.env.mode == TrackedChanges::RejectAll
                    && let Some(old) = p.old.take()
                {
                    p.props = old.props;
                    p.style = old.style;
                }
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
                            self.finish_field(acc, true);
                        }
                    }
                    _ => {}
                }
                skip_subtree(r)?;
            }
            "drawing" => self.picture(r, false, st, acc, link)?,
            "pict" => self.picture(r, true, st, acc, link)?,
            "object" => {
                self.warn.one(W::ObjectDropped);
                skip_subtree(r)?;
            }
            "footnoteReference" | "endnoteReference" => {
                flush(st, acc, link);
                self.note_ref(e, e.name.local == "endnoteReference", acc);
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

    // ---------- изображения и сноски ----------

    /// Читает `w:drawing` (`vml == false`) или `w:pict` (`vml == true`) до конца и собирает данные
    /// об изображении.
    fn pic_walk(&mut self, r: &mut XmlReader<'_>, vml: bool) -> Result<PicInfo, BodyErr> {
        let mut d = PicInfo::default();
        let mut depth = 0usize;
        loop {
            match r.next_event()? {
                None => return Err(XmlError::Malformed.into()),
                Some(XmlEvent::End) => {
                    if depth == 0 {
                        return Ok(d);
                    }
                    depth -= 1;
                }
                Some(XmlEvent::Text(_)) => {}
                Some(XmlEvent::Start(e)) => {
                    depth += 1;
                    if vml {
                        vml_el(&e, &mut d);
                    } else {
                        dml_el(&e, &mut d);
                    }
                }
            }
        }
    }

    /// Изображение в тексте: одна картинка — `Inline::Image`, иное (фигуры, текстовые рамки,
    /// диаграммы, группы, несколько картинок) — `objectDropped`.
    fn picture(
        &mut self,
        r: &mut XmlReader<'_>,
        vml: bool,
        st: &mut RunState,
        acc: &mut Acc,
        link: Option<&str>,
    ) -> Result<(), BodyErr> {
        let d = self.pic_walk(r, vml)?;
        if d.other || d.pics != 1 || d.linked {
            self.warn.one(W::ObjectDropped);
            return Ok(());
        }
        flush(st, acc, link);
        if let Some(i) = self.make_image(&d)? {
            acc.push(i);
        }
        Ok(())
    }

    fn make_image(&mut self, d: &PicInfo) -> Result<Option<Inline>, BodyErr> {
        let Some(rel) = d.embed.as_ref().and_then(|id| self.rels.get(id)).cloned() else {
            self.warn.one(W::ObjectDropped);
            return Ok(None);
        };
        let Target::Internal(name) = rel.target else {
            self.warn.one(W::ObjectDropped);
            return Ok(None);
        };
        if rel.rel_type != format!("{REL_BASE}image") {
            self.warn.one(W::ObjectDropped);
            return Ok(None);
        }
        let Some((asset, pixels)) = self.load_image(&name)? else {
            return Ok(None);
        };
        if d.floating {
            self.warn.one(W::FloatingObjectInlined);
        }
        if d.cropped {
            self.warn.one(W::FormatDropped);
        }
        let px = |v: u32| i64::from(v).saturating_mul(EMU_PER_PX);
        let side = |given: Option<i64>, px: Option<i64>, warn: &mut Warnings| -> i32 {
            let v = given.filter(|v| *v > 0).or(px).unwrap_or(914_400);
            let c = v.clamp(1, i64::from(MAX_IMAGE_SIDE));
            if c != v {
                warn.one(W::PropsClamped);
            }
            i32::try_from(c).unwrap_or(1)
        };
        let width = side(d.cx, pixels.map(|(w, _)| px(w)), self.warn);
        let height = side(d.cy, pixels.map(|(_, h)| px(h)), self.warn);
        let alt = [&d.descr, &d.title]
            .into_iter()
            .flatten()
            .map(|a| clean_text(a))
            .find(|a| !a.is_empty())
            .map(|a| a.chars().take(MAX_ALT).collect::<String>());
        Ok(Some(Inline::Image {
            asset,
            width,
            height,
            alt,
        }))
    }

    /// Читает часть-изображение (один раз), проверяет формат и пределы, кладёт в `assets`.
    /// `None` — изображение отброшено (`objectDropped`); ошибка контейнера (бомба сжатия)
    /// прерывает импорт.
    fn load_image(&mut self, name: &str) -> Result<Option<LoadedImage>, BodyErr> {
        if let Some(c) = self.img_cache.get(name) {
            if c.is_none() {
                self.warn.one(W::ObjectDropped);
            }
            return Ok(c.clone());
        }
        // Заявленный размер сверяется до чтения; повреждённые данные — потеря только картинки.
        let declared_ok = self
            .pkg
            .part_size(name)
            .is_some_and(|n| n <= MAX_IMAGE_BYTES as u64);
        let bytes = if declared_ok {
            match self.pkg.read_binary_part(name) {
                Ok(b) => Some(b),
                Err(DocxError::Container(ContainerError::Corrupted { .. })) => None,
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        let res = bytes.and_then(|bytes| match sniff(&bytes) {
            Ok(info) => asset_id_for(&bytes, info.ext).map(|id| {
                self.assets
                    .entry(id.clone())
                    .or_insert_with(|| Asset::new(bytes));
                (id, info.pixels)
            }),
            Err(ImageError::Unknown | ImageError::TooLarge | ImageError::TooManyPixels) => None,
        });
        if res.is_none() {
            self.warn.one(W::ObjectDropped);
        }
        self.img_cache.insert(name.to_owned(), res.clone());
        Ok(res)
    }

    /// Ссылка на сноску или концевую сноску: определение переходит в `footnotes` (порядок —
    /// по первой ссылке); повторная или висячая ссылка — `unknownContentDropped`.
    fn note_ref(&mut self, e: &Element, endnote: bool, acc: &mut Acc) {
        if self.in_part {
            self.warn.one(W::UnknownContentDropped);
            return;
        }
        let id = int(e.attr(W_NS, "id"), &mut PropsReport::default());
        let Some(blocks) = id.and_then(|i| self.note_defs.remove(&(endnote, i))) else {
            self.warn.one(W::UnknownContentDropped);
            return;
        };
        // Закладка `_rdkf_…` на первом абзаце сноски — UUID сноски (у абзаца её нет); иначе
        // временный.
        let mut blocks = blocks;
        let mut hint = None;
        if let Some(SourceBlock::Paragraph(p)) = blocks.first_mut()
            && let Some(pos) = p
                .bookmarks
                .iter()
                .position(|b| !b.duplicate && b.kind == Some(CeKind::Footnote))
        {
            hint = Some(p.bookmarks.remove(pos).id);
            let last = p.bookmarks.iter().rev().find(|b| !b.duplicate).copied();
            p.id_hint = last.map(|b| b.id);
            let style_kind = p.style.as_ref().and_then(|s| kind_of_style(s.as_str()));
            p.kind_hint = last.and_then(|b| b.kind).or(style_kind);
        }
        let temporary = hint.is_none();
        let Some(id) = hint.or_else(|| self.synth_id()) else {
            self.warn.one(W::UnknownContentDropped);
            return;
        };
        acc.notes.push((
            SourceFootnote {
                id,
                temporary,
                blocks,
            },
            endnote,
        ));
        acc.push(Inline::FootnoteRef { id });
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

    /// Закрывает кадр поля; `count` — учитывать ли `fieldResultOnly` (у незакрытых полей
    /// абзаца предупреждение одно на абзац).
    fn finish_field(&mut self, acc: &mut Acc, count: bool) {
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
                if count {
                    self.warn.one(W::FieldResultOnly);
                }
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

/// Сквозная нумерация блоков (абзацы и таблицы; содержимое ячеек — после самой таблицы).
fn renumber(blocks: &mut [SourceBlock], n: &mut u32) {
    for b in blocks {
        match b {
            SourceBlock::Paragraph(p) => {
                p.index = *n;
                *n = n.saturating_add(1);
            }
            SourceBlock::Table(t) => {
                t.index = *n;
                *n = n.saturating_add(1);
                for row in &mut t.rows {
                    for c in &mut row.cells {
                        renumber(&mut c.content, n);
                    }
                }
            }
        }
    }
}

/// Свойство ячейки `gridSpan`/`vMerge`; `true`, если элемент распознан.
fn cell_prop(e: &Element, span: &mut u16, vm: &mut Option<VMerge>, rep: &mut PropsReport) -> bool {
    if e.is(W_NS, "gridSpan") {
        if let Some(v) = int(e.attr(W_NS, "val"), rep) {
            let c = v.clamp(1, i64::try_from(MAX_GRID).unwrap_or(64));
            if c != v {
                rep.clamped += 1;
            }
            *span = u16::try_from(c).unwrap_or(1);
        }
        true
    } else if e.is(W_NS, "vMerge") {
        *vm = Some(match e.attr(W_NS, "val").map(str::trim) {
            Some("restart") => VMerge::Restart,
            _ => VMerge::Continue,
        });
        true
    } else {
        false
    }
}

/// Продолжение вертикального объединения без начала (та же графа и ширина в строке выше, как
/// `validate`: `VMergeOrphan`) становится началом. Линейно по числу ячеек.
fn fix_vmerge(t: &mut SourceTable) {
    let mut prev: Vec<(usize, u16)> = Vec::new();
    for row in &mut t.rows {
        let mut at = 0usize;
        let mut j = 0usize;
        let mut merged = Vec::new();
        for c in &mut row.cells {
            if c.v_merge == Some(VMerge::Continue) {
                while prev.get(j).is_some_and(|m| m.0 < at) {
                    j += 1;
                }
                if prev.get(j) != Some(&(at, c.grid_span)) {
                    c.v_merge = Some(VMerge::Restart);
                }
            }
            if c.v_merge.is_some() {
                merged.push((at, c.grid_span));
            }
            at += usize::from(c.grid_span).max(1);
        }
        prev = merged;
    }
}

/// Пространство имён Office (`o:`), атрибуты VML.
const O_NS: &str = "urn:schemas-microsoft-com:office:office";

/// Длина VML (`12pt`, `1in`, `3cm`, `20mm`, `40px`) в EMU.
fn vml_len(v: &str) -> Option<i64> {
    let v = v.trim();
    let split = v.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))?;
    let (num, unit) = v.split_at(split);
    let n: f64 = num.parse().ok()?;
    let k = match unit.trim() {
        "pt" => 12_700.0,
        "in" => 914_400.0,
        "cm" => 360_000.0,
        "mm" => 36_000.0,
        "px" => 9_525.0,
        _ => return None,
    };
    let emu = n * k;
    (emu.is_finite() && emu.abs() < 1e12).then_some(emu.round() as i64)
}

/// Значение свойства CSS-подобной строки `style` VML.
fn style_prop<'s>(style: &'s str, name: &str) -> Option<&'s str> {
    style.split(';').find_map(|kv| {
        let (k, v) = kv.split_once(':')?;
        (k.trim() == name).then_some(v.trim())
    })
}

fn vml_el(e: &Element, d: &mut PicInfo) {
    if e.name.ns.as_ref() != VML_NS {
        return;
    }
    match e.name.local.as_str() {
        "shape" => {
            if let Some(style) = e.attr("", "style") {
                if d.cx.is_none() {
                    d.cx = style_prop(style, "width").and_then(vml_len);
                }
                if d.cy.is_none() {
                    d.cy = style_prop(style, "height").and_then(vml_len);
                }
                d.floating |= style_prop(style, "position") == Some("absolute");
            }
            if d.descr.is_none() {
                d.descr = e.attr("", "alt").map(str::to_owned);
            }
        }
        "imagedata" => {
            d.pics += 1;
            d.embed = e.attr(R_NS, "id").map(str::to_owned);
            d.linked |= e.attr(R_NS, "pict").is_some() && d.embed.is_none();
            if d.title.is_none() {
                d.title = e.attr(O_NS, "title").map(str::to_owned);
            }
        }
        "textbox" | "rect" | "oval" | "line" | "group" | "roundrect" | "polyline" | "curve"
        | "arc" => d.other = true,
        _ => {}
    }
}

fn dml_el(e: &Element, d: &mut PicInfo) {
    let ns = e.name.ns.as_ref();
    let name = e.name.local.as_str();
    if ns == WP_NS {
        match name {
            "inline" => d.floating = false,
            "anchor" => d.floating = true,
            "extent" if d.cx.is_none() && d.cy.is_none() => {
                d.cx = e.attr("", "cx").and_then(|v| v.trim().parse().ok());
                d.cy = e.attr("", "cy").and_then(|v| v.trim().parse().ok());
            }
            "docPr" if d.descr.is_none() && d.title.is_none() => {
                d.descr = e.attr("", "descr").map(str::to_owned);
                d.title = e.attr("", "title").map(str::to_owned);
            }
            _ => {}
        }
    } else if ns == A_NS {
        match name {
            // Фигуры, диаграммы, группы: не картинка.
            "graphicData" => d.other |= e.attr("", "uri") != Some(PIC_URI),
            "blip" => {
                d.pics += 1;
                d.embed = e.attr(R_NS, "embed").map(str::to_owned);
                d.linked |= e.attr(R_NS, "link").is_some();
            }
            "srcRect" => {
                d.cropped |= e
                    .attrs
                    .iter()
                    .any(|a| a.value.trim().parse::<i64>().is_ok_and(|v| v != 0));
            }
            _ => {}
        }
    }
}
