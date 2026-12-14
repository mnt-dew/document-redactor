//! Построение дерева СЕ из `SourceDocument` (S1-16; PARSE-1, PARSE-2, MODEL-1…4).
//!
//! Вход — [`analyze`] поверх исходного документа, выход — [`Document`], проходящий
//! `validate()`, и находки. Порядок абзацев не меняется: дерево — те же блоки исходника, у
//! которых вычислены зона, вид и вложенность.
//!
//! # Этапы
//! 1. **Подготовка** ([`prepare`]): номера уточняются — кандидаты `weak_candidate` принимаются
//!    по ряду соседей (I перед II, V после IV, X после IX) или по явным признакам заголовка;
//!    номер «12.1. настоящего договора» (строчная после номера, ряд не продолжается) остаётся
//!    текстом с находкой.
//! 2. **Зоны**: заголовок → шапка → преамбула → основная часть → реквизиты и подписи →
//!    приложения. Зоны определяются закладками/стилями (`kind_hint`, свой экспорт) либо
//!    признаками абзацев.
//! 3. **Основная часть**: стек открытых СЕ. Номер задаёт «семейство» (ряд, число уровней,
//!    знак после номера, слово); встретилось семейство, уже открытое в стеке, — новая СЕ его
//!    сосед, иначе потомок вершины стека. Вид — по родителю (в разделе или корне — пункт,
//!    в пункте — подпункт); раздел — римские номера, слова «Глава/Раздел/Статья», номер вида
//!    `1.` с признаками заголовка (PARSE-2) в договоре. Абзацы без номера — в текущую СЕ,
//!    таблицы — в СЕ, где стоят.
//! 4. **Идентификаторы**: якоря-закладки → карта структуры → новые UUID (см. [`crate::idmap`]).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;

use rdk_model::numbering::Label;
use rdk_model::validate::MAX_LENGTH;
use rdk_model::{
    Ce, CeId, CeKind, Cell, DocKind, Document, HeaderFooter, HfId, HfRefs, IdSource, Inline,
    Invariant, NumberFormat, NumberSeparator, NumberSource, NumberSuffix, NumberWord, PageSetup,
    RdkBookmark, SectionSetup, SeqIds, SourceBlock, SourceDocument, SourceHfRefs, SourceParagraph,
    SourceTable, StyleProfile, TextAlign, canonicalize,
};

use crate::analysis::{Analysis, AnalyzedParagraph, FindingCode, analyze};
use crate::features::{ParagraphFeatures, paragraph_features};
use crate::idmap::{Restorer, StructureMap};
use crate::numbers::ParsedNumber;
use crate::paragraph::cut_prefix;
use crate::roles::{
    doc_word_kind, has_date, heading_score, is_appendix_text, is_header_like, is_signature_heading,
    is_signature_text, kind_has_flat_points, plain_text, repeal_status, strong_heading,
};

/// Параметры построения.
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildOptions<'a> {
    /// Профиль оформления: итоговые признаки абзацев (жирность, выравнивание).
    pub profile: Option<&'a StyleProfile>,
    /// Вид документа; `None` — определяется по заголовку («ДОГОВОР…», «ПРИКАЗ…»).
    pub doc_kind: Option<DocKind>,
    /// Карта структуры (`customXml`) своего экспорта: восстановление UUID.
    pub id_map: Option<&'a StructureMap>,
}

/// Находка построения: код, СЕ и абзац исходника (если известны).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildFinding {
    pub code: FindingCode,
    pub ce: Option<CeId>,
    /// `SourceParagraph::index`.
    pub paragraph: Option<u32>,
}

/// Результат построения.
#[derive(Debug, Clone)]
pub struct Built {
    pub document: Document,
    /// Вид документа: заданный параметром или определённый по заголовку.
    pub kind: DocKind,
    pub findings: Vec<BuildFinding>,
}

/// Построенное дерево не прошло `validate()` (ошибка построителя, а не входа).
#[derive(Debug, Clone)]
pub struct BuildError {
    pub violations: Vec<Invariant>,
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "дерево СЕ не прошло проверку: {} нарушений",
            self.violations.len()
        )?;
        if let Some(v) = self.violations.first() {
            write!(f, " (первое: {v})")?;
        }
        Ok(())
    }
}

impl std::error::Error for BuildError {}

/// Строит дерево СЕ. `ids` выдаёт UUID СЕ без закладки и без пары в карте.
pub fn build_tree<I: IdSource>(
    src: &SourceDocument,
    opts: &BuildOptions<'_>,
    ids: &mut I,
) -> Result<Built, BuildError> {
    let analysis = analyze(src, opts.profile);
    let mut findings: Vec<BuildFinding> = Vec::new();
    let items = prepare(src, &analysis, opts.profile, &mut findings);

    let mut b = Builder {
        map_kinds: opts
            .id_map
            .map(|m| m.entries.iter().map(|e| (e.id, e.kind)).collect())
            .unwrap_or_default(),
        placeholders: SeqIds::starting_at(1 << 40),
        pending: HashSet::new(),
        used: HashSet::new(),
        findings,
        para_ce: HashMap::new(),
        footnote_ids: HashMap::new(),
        leaf: vec![None; src.blocks.len()],
    };

    // Сноски идут первыми: ссылки на них в тексте переписываются по `footnote_ids`.
    let mut footnotes = b.footnotes(src);
    let (mut body, kind) = b.body(&items, opts);
    let mut headers_footers = b.headers_footers(src);

    // UUID: якоря уже учтены; промежутки между якорями — по карте; остальное — новые.
    let mut renames: HashMap<CeId, CeId> = HashMap::new();
    let mut taken = b.used.clone();
    if let Some(map) = opts.id_map {
        let mut r = Restorer::new(map, b.used.clone());
        r.restore_tree(&mut body, None, false, &mut b.pending);
        r.restore_tree(&mut footnotes, None, true, &mut b.pending);
        renames.extend(r.renames);
        taken = r.used;
        for id in r.ambiguous {
            b.findings.push(BuildFinding {
                code: FindingCode::IdNotRestored,
                ce: Some(id),
                paragraph: None,
            });
        }
    }
    let mut assign = |ce: &mut Ce| {
        if b.pending.remove(&ce.id) {
            // Новый UUID не должен совпасть с закреплённым за другой СЕ (якорь, карта).
            let mut new = ids.next_id();
            while !taken.insert(new) {
                new = ids.next_id();
            }
            renames.insert(ce.id, new);
            ce.id = new;
        }
    };
    for ce in &mut body {
        walk_mut(ce, &mut assign);
    }
    for ce in &mut footnotes {
        walk_mut(ce, &mut assign);
    }
    for h in &mut headers_footers {
        for ce in &mut h.blocks {
            walk_mut(ce, &mut assign);
        }
    }
    let remap = |id: CeId| renames.get(&id).copied().unwrap_or(id);
    let mut rewrite = |ce: &mut Ce| {
        for inl in ce
            .content
            .iter_mut()
            .flatten()
            .chain(ce.heading.iter_mut().flatten())
        {
            if let Inline::FootnoteRef { id } = inl {
                *id = remap(*id);
            }
        }
    };
    for ce in &mut body {
        walk_mut(ce, &mut rewrite);
    }

    let mut doc = Document::new();
    doc.body = body;
    doc.footnotes = footnotes;
    doc.compat = src.compat;
    doc.even_and_odd_headers = src.even_and_odd_headers;
    doc.numbering = analysis.rules;
    let mut hf_map = std::collections::BTreeMap::new();
    for (i, h) in headers_footers.into_iter().enumerate() {
        hf_map.insert(hf_id(i), h);
    }
    doc.headers_footers = hf_map;
    let leaf: Vec<Option<CeId>> = b.leaf.iter().map(|l| l.map(remap)).collect();
    doc.sections = sections(src, &leaf, &doc);

    // Находки анализа и построения: СЕ — по первому абзацу исходника.
    let mut out = Vec::new();
    for f in &analysis.findings {
        out.push(BuildFinding {
            code: f.code,
            ce: f
                .paragraph
                .and_then(|p| b.para_ce.get(&p).copied().map(remap)),
            paragraph: f.paragraph,
        });
    }
    for f in b.findings {
        out.push(BuildFinding {
            ce: f
                .ce
                .or_else(|| f.paragraph.and_then(|p| b.para_ce.get(&p).copied()))
                .map(remap),
            ..f
        });
    }

    doc.validate()
        .map_err(|violations| BuildError { violations })?;
    Ok(Built {
        document: doc,
        kind,
        findings: out,
    })
}

fn hf_id(i: usize) -> HfId {
    HfId::new(format!("hf{}", i + 1))
}

fn walk_mut(ce: &mut Ce, f: &mut impl FnMut(&mut Ce)) {
    f(ce);
    for c in &mut ce.children {
        walk_mut(c, f);
    }
    for cell in ce.cells.iter_mut().flatten() {
        for c in &mut cell.content {
            walk_mut(c, f);
        }
    }
}

// ---------- разделы документа ----------

/// `SectionSetup` из `SourceSection`: первая листовая СЕ раздела — первый лист на блоке
/// `first_block` или позже. Раздел без листа и повтор листа пропускаются; без разделов в
/// исходнике, но с листьями — один раздел с параметрами ГОСТ.
fn sections(src: &SourceDocument, leaf: &[Option<CeId>], doc: &Document) -> Vec<SectionSetup> {
    let hf = |r: &SourceHfRefs| HfRefs {
        default: ref_of(r.default, src),
        first: ref_of(r.first, src),
        even: ref_of(r.even, src),
    };
    fn ref_of(i: Option<u32>, src: &SourceDocument) -> Option<HfId> {
        let i = i? as usize;
        (i < src.headers_footers.len()).then(|| hf_id(i))
    }
    // Первая листовая СЕ в порядке обхода дерева (включая пустой абзац пустого раздела).
    let first_leaf = doc.section_leaves().first().map(|c| c.id);
    let mut out: Vec<SectionSetup> = Vec::new();
    for s in &src.sections {
        let from = (s.first_block as usize).min(leaf.len());
        let Some(at) = leaf
            .get(from..)
            .and_then(|t| t.iter().flatten().next())
            .copied()
        else {
            continue;
        };
        if out.last().is_some_and(|p| p.starts_at == at) {
            continue;
        }
        out.push(SectionSetup {
            starts_at: at,
            page: s.page,
            title_page: s.title_page,
            headers: hf(&s.headers),
            footers: hf(&s.footers),
        });
    }
    // Первый раздел начинается с первого листа документа.
    if let (Some(first), Some(fl)) = (out.first_mut(), first_leaf) {
        first.starts_at = fl;
    }
    if out.is_empty()
        && let Some(fl) = first_leaf
    {
        out.push(SectionSetup {
            starts_at: fl,
            page: PageSetup::gost_a4(),
            title_page: false,
            headers: HfRefs::default(),
            footers: HfRefs::default(),
        });
    }
    out
}

// ---------- подготовка: уточнение номеров ----------

/// Абзац верхнего уровня после уточнения номера.
struct P<'a> {
    sp: &'a SourceParagraph,
    ap: &'a AnalyzedParagraph,
    number: Option<ParsedNumber>,
    /// Вырезанное начало (номер, набранный вручную).
    removed: Vec<Inline>,
    /// Содержимое без номера.
    text: Vec<Inline>,
    f: ParagraphFeatures,
}

enum Item<'a> {
    Para(Box<P<'a>>),
    Table(&'a SourceTable),
}

struct It<'a> {
    /// Индекс блока верхнего уровня в `SourceDocument::blocks`.
    block: usize,
    item: Item<'a>,
}

impl P<'_> {
    fn plain(&self) -> String {
        plain_text(&self.text)
    }

    /// Содержимое вместе с номером (где номер СЕ невозможен): ручной — как был набран,
    /// автономер — меткой с разделителем.
    fn full(&self) -> Vec<Inline> {
        let mut v = match &self.number {
            Some(n) if n.source == NumberSource::Auto => label_prefix(self.sp),
            Some(_) => self.removed.clone(),
            None => Vec::new(),
        };
        v.extend(self.text.iter().cloned());
        canonicalize(&mut v);
        v
    }

    fn droppable(&self) -> bool {
        self.f.is_empty
            && self.number.is_none()
            && self.sp.bookmarks.is_empty()
            && self.sp.id_hint.is_none()
    }
}

impl It<'_> {
    fn droppable(&self) -> bool {
        matches!(&self.item, Item::Para(p) if p.droppable())
    }

    fn para(&self) -> Option<&P<'_>> {
        match &self.item {
            Item::Para(p) => Some(p),
            Item::Table(_) => None,
        }
    }

    /// Начало структуры: номер или вид СЕ по закладке/стилю.
    fn struct_start(&self) -> bool {
        self.para()
            .is_some_and(|p| p.number.is_some() || struct_hint(p.sp).is_some())
    }
}

/// Метка автономера как текст: метка и разделитель.
fn label_prefix(sp: &SourceParagraph) -> Vec<Inline> {
    let Some(a) = sp
        .auto_number
        .as_ref()
        .filter(|a| !a.label.trim().is_empty())
    else {
        return Vec::new();
    };
    let mut v = vec![Inline::text(a.label.clone())];
    match a.suff {
        NumberSeparator::Tab => v.push(Inline::Tab),
        NumberSeparator::Space => v.push(Inline::text(" ")),
        NumberSeparator::None => {}
    }
    v
}

/// Содержимое абзаца вне основного дерева (ячейки, сноски, колонтитулы): текст целиком,
/// метка автономера — текстом.
fn plain_content(sp: &SourceParagraph) -> Vec<Inline> {
    let mut v = label_prefix(sp);
    v.extend(sp.content.iter().cloned());
    canonicalize(&mut v);
    v
}

/// Вид СЕ из закладок (самая внешняя подходящая) либо, если закладок нет, из стиля.
fn hint_of(sp: &SourceParagraph, pick: impl Fn(CeKind) -> bool) -> Option<CeKind> {
    if sp.bookmarks.is_empty() {
        sp.kind_hint.filter(|k| pick(*k))
    } else {
        sp.bookmarks
            .iter()
            .filter_map(|b| b.kind)
            .find(|k| pick(*k))
    }
}

fn zone_hint(sp: &SourceParagraph) -> Option<CeKind> {
    hint_of(sp, |k| {
        matches!(
            k,
            CeKind::Title
                | CeKind::Header
                | CeKind::Preamble
                | CeKind::Signatures
                | CeKind::Appendix
        )
    })
}

fn struct_hint(sp: &SourceParagraph) -> Option<CeKind> {
    hint_of(sp, |k| {
        matches!(k, CeKind::Section | CeKind::Point | CeKind::Subpoint)
    })
}

type SKey = (u8, bool);

fn word_code(w: Option<NumberWord>) -> u8 {
    w.map_or(0, |w| w as u8 + 1)
}

/// Ключ ряда для кандидатов и номеров со словом: (слово, римский) и значение.
fn skey(n: &ParsedNumber) -> Option<(SKey, u32)> {
    let Some(Label::Single(v)) = &n.label else {
        return None;
    };
    match n.format {
        NumberFormat::RomanUpper => Some(((word_code(n.word), true), *v)),
        NumberFormat::Decimal if n.word.is_some() => Some(((word_code(n.word), false), *v)),
        _ => None,
    }
}

/// Уровни и значения десятичного номера (без вставок).
fn dec_levels(n: &ParsedNumber) -> Option<Vec<u32>> {
    if n.word.is_some() || n.suffix != NumberSuffix::Dot {
        return None;
    }
    match (&n.label, n.format) {
        (Some(Label::Single(v)), NumberFormat::Decimal) => Some(vec![*v]),
        (Some(Label::Multi(v)), NumberFormat::DecimalMulti) => Some(v.clone()),
        _ => None,
    }
}

fn prepare<'a>(
    src: &'a SourceDocument,
    an: &'a Analysis,
    profile: Option<&StyleProfile>,
    findings: &mut Vec<BuildFinding>,
) -> Vec<It<'a>> {
    let by_index: HashMap<u32, &AnalyzedParagraph> =
        an.paragraphs.iter().map(|a| (a.index, a)).collect();
    let mut items: Vec<It<'a>> = Vec::with_capacity(src.blocks.len());
    for (block, b) in src.blocks.iter().enumerate() {
        match b {
            SourceBlock::Paragraph(sp) => {
                let Some(ap) = by_index.get(&sp.index).copied() else {
                    continue;
                };
                items.push(It {
                    block,
                    item: Item::Para(Box::new(P {
                        sp,
                        ap,
                        number: ap.number.clone(),
                        removed: ap.removed.clone(),
                        text: ap.text.clone(),
                        f: ap.features.clone(),
                    })),
                });
            }
            SourceBlock::Table(t) => items.push(It {
                block,
                item: Item::Table(t),
            }),
        }
    }

    // Следующее значение того же ряда (для «I перед II»), обратным проходом.
    let para_pos: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.para().is_some())
        .map(|(k, _)| k)
        .collect();
    let vals: Vec<Option<(SKey, u32)>> = para_pos
        .iter()
        .map(|&k| {
            let p = items[k].para()?;
            p.number
                .as_ref()
                .or(p.ap.weak_candidate.as_ref())
                .and_then(skey)
        })
        .collect();
    let mut next_val: Vec<Option<u32>> = vec![None; vals.len()];
    let mut later: HashMap<SKey, u32> = HashMap::new();
    for (pos, v) in vals.iter().enumerate().rev() {
        if let Some((k, val)) = v {
            next_val[pos] = later.get(k).copied();
            later.insert(*k, *val);
        }
    }

    let mut prev: HashMap<SKey, u32> = HashMap::new();
    let mut last_dec: HashMap<usize, Vec<u32>> = HashMap::new();
    for (pos, &k) in para_pos.iter().enumerate() {
        let Some(It {
            item: Item::Para(p),
            ..
        }) = items.get_mut(k)
        else {
            continue;
        };
        // Кандидат с пониженным доверием: ряд соседей или явные признаки заголовка.
        if p.number.is_none()
            && let Some(c) = p.ap.weak_candidate.clone()
            && let Some((key, v)) = skey(&c)
        {
            let (removed, rest) = cut_prefix(&p.sp.content, c.raw.chars().count());
            let f2 = paragraph_features(p.sp, &rest, profile);
            let in_series = match prev.get(&key) {
                Some(pv) => pv + 1 == v,
                None => v == 1 && next_val[pos] == Some(2),
            };
            let ok = !f2.starts_lowercase
                && ((in_series && heading_score(&f2) >= 1) || strong_heading(&f2));
            if ok {
                if c.cyrillic_fixed {
                    findings.push(BuildFinding {
                        code: FindingCode::RomanCyrillicFixed,
                        ce: None,
                        paragraph: Some(p.sp.index),
                    });
                }
                p.number = Some(ParsedNumber {
                    low_confidence: false,
                    ..c
                });
                p.removed = removed;
                p.text = rest;
                p.f = f2;
            }
        }
        if let Some(n) = p.number.clone() {
            if let Some((key, v)) = skey(&n) {
                prev.insert(key, v);
            }
            // «12.1. настоящего договора»: строчная после десятичного номера и ряд не продолжается.
            if n.source == NumberSource::Manual
                && let Some(vs) = dec_levels(&n)
            {
                let levels = vs.len();
                let last = vs.last().copied().unwrap_or(0);
                let prefix = vs.get(..levels - 1).unwrap_or(&[]);
                let continues = if levels == 1 {
                    last_dec
                        .get(&1)
                        .map_or(last == 1, |l| l.last().copied().unwrap_or(0) + 1 == last)
                } else {
                    // Родитель («12» у «12.1») встречался, и это первый потомок или следующий.
                    last_dec
                        .get(&(levels - 1))
                        .is_some_and(|par| par.as_slice() == prefix)
                        && (last == 1
                            || last_dec.get(&levels).is_some_and(|l| {
                                l.get(..levels - 1) == Some(prefix)
                                    && l.last().copied().unwrap_or(0) + 1 == last
                            }))
                };
                if p.f.starts_lowercase && !continues {
                    findings.push(BuildFinding {
                        code: FindingCode::FalseNumberSuspected,
                        ce: None,
                        paragraph: Some(p.sp.index),
                    });
                    let mut t = p.removed.clone();
                    t.extend(p.text.iter().cloned());
                    canonicalize(&mut t);
                    p.number = None;
                    p.removed = Vec::new();
                    p.f = paragraph_features(p.sp, &t, profile);
                    p.text = t;
                    continue;
                }
                last_dec.insert(levels, vs);
            }
        }
    }
    items
}

// ---------- семейства номеров и роли ----------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Fam {
    Num {
        format: NumberFormat,
        levels: usize,
        suffix: NumberSuffix,
        word: Option<NumberWord>,
    },
    /// СЕ без номера (по закладке или стилю): соседи только такого же вида.
    Bare(CeKind),
}

fn canon_format(f: NumberFormat) -> NumberFormat {
    if f == NumberFormat::DecimalMulti {
        NumberFormat::Decimal
    } else {
        f
    }
}

fn fam_of(n: &ParsedNumber) -> Fam {
    let (format, levels) = match &n.label {
        Some(Label::Single(_)) => (canon_format(n.format), 1),
        Some(Label::Multi(v)) => (NumberFormat::Decimal, v.len()),
        Some(Label::Insert {
            base_format, base, ..
        }) => (canon_format(*base_format), base.len().max(1)),
        None => (NumberFormat::Other, 0),
    };
    Fam::Num {
        format,
        levels,
        suffix: n.suffix,
        word: n.word,
    }
}

fn is_dec1(n: &ParsedNumber) -> bool {
    matches!(
        fam_of(n),
        Fam::Num {
            format: NumberFormat::Decimal,
            levels: 1,
            suffix: NumberSuffix::Dot | NumberSuffix::None,
            word: None
        }
    )
}

/// Номер раздела безусловно: римский (не «I)») или со словом «Раздел», «Глава», «Статья».
fn is_section_number(n: &ParsedNumber) -> bool {
    match n.word {
        Some(NumberWord::Punkt) => false,
        Some(_) => true,
        None => matches!(
            fam_of(n),
            Fam::Num {
                format: NumberFormat::RomanUpper,
                suffix: NumberSuffix::Dot | NumberSuffix::None,
                ..
            }
        ),
    }
}

#[derive(Debug, Clone, Copy)]
struct Scope {
    /// `1.` — заголовки разделов (договор), а не сквозные пункты.
    dec1_section: bool,
}

fn scope_of(items: &[It<'_>], range: Range<usize>, flat: bool) -> Scope {
    let slice = items.get(range).unwrap_or(&[]);
    let mut roman = false;
    let (mut heading, mut total) = (0usize, 0usize);
    for (k, it) in slice.iter().enumerate() {
        let Some(p) = it.para() else { continue };
        let Some(n) = &p.number else { continue };
        if is_section_number(n) {
            roman = true;
        }
        if is_dec1(n) {
            let hint = struct_hint(p.sp);
            if matches!(hint, Some(CeKind::Point | CeKind::Subpoint)) {
                continue;
            }
            total += 1;
            let mut score = heading_score(&p.f);
            if hint == Some(CeKind::Section) {
                score += 2;
            }
            // За «1.» сразу следует «1.1.»: заголовок раздела.
            let v = match &n.label {
                Some(Label::Single(v)) => *v,
                _ => 0,
            };
            let next = slice
                .iter()
                .skip(k + 1)
                .filter_map(It::para)
                .find_map(|q| q.number.as_ref());
            if let Some(Label::Multi(m)) = next.and_then(|q| q.label.as_ref())
                && m.len() == 2
                && m.first() == Some(&v)
            {
                score += 1;
            }
            if score >= 2 {
                heading += 1;
            }
        }
    }
    Scope {
        dec1_section: !flat && !roman && total > 0 && heading * 2 >= total,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Section,
    /// Пункт или подпункт — по родителю.
    Struct,
    Plain,
}

fn role_of(p: &P<'_>, scope: Scope) -> Role {
    let hint = struct_hint(p.sp);
    let by_class = match &p.number {
        Some(n) => {
            if is_section_number(n) || (is_dec1(n) && scope.dec1_section) {
                Role::Section
            } else {
                Role::Struct
            }
        }
        None => Role::Plain,
    };
    match hint {
        Some(CeKind::Section) => Role::Section,
        Some(_) => Role::Struct,
        None => by_class,
    }
}

// ---------- зоны ----------

#[derive(Debug, Clone, Copy)]
struct Bounds {
    title_end: usize,
    header_end: usize,
    pre_end: usize,
    main_end: usize,
    sig_end: usize,
}

fn table_text(t: &SourceTable) -> String {
    fn blocks(bs: &[SourceBlock], out: &mut String) {
        for b in bs {
            match b {
                SourceBlock::Paragraph(p) => {
                    out.push_str(&plain_text(&p.content));
                    out.push(' ');
                }
                SourceBlock::Table(t) => out.push_str(&table_text(t)),
            }
        }
    }
    let mut s = String::new();
    for r in &t.rows {
        for c in &r.cells {
            blocks(&c.content, &mut s);
        }
    }
    s
}

fn is_title_item(it: &It<'_>, first: bool) -> bool {
    let Some(p) = it.para() else { return false };
    if p.number.is_some() || struct_hint(p.sp).is_some() || p.f.char_len > 200 {
        return false;
    }
    let text = p.plain();
    if is_appendix_text(&text, &p.f) {
        return false;
    }
    if first && doc_word_kind(&text).is_some() {
        return true;
    }
    let formatted = p.f.all_bold || p.f.all_caps || p.f.align == Some(TextAlign::Center);
    formatted && !is_header_like(&text, &p.f) && !(p.f.ends_with_dot && p.f.char_len > 80)
}

fn is_header_item(it: &It<'_>) -> bool {
    match &it.item {
        Item::Para(p) => p.number.is_none() && is_header_like(&p.plain(), &p.f),
        Item::Table(t) => {
            let text = table_text(t);
            t.rows.len() <= 3 && has_date(&text) && text.chars().count() <= 200
        }
    }
}

fn is_appendix_item(it: &It<'_>) -> bool {
    it.para().is_some_and(|p| {
        p.number.is_none()
            && (zone_hint(p.sp) == Some(CeKind::Appendix) || is_appendix_text(&p.plain(), &p.f))
    })
}

/// Строка блока подписей (абзац или таблица).
fn is_sig_item(it: &It<'_>) -> bool {
    match &it.item {
        Item::Para(p) => p.number.is_none() && is_signature_text(&p.plain(), p.f.char_len),
        Item::Table(t) => {
            let n = table_text(t).to_lowercase();
            n.contains("м.п.") || n.contains("подпись") || n.contains("____")
        }
    }
}

/// Короткая строка-подпись к блоку («ПРОДАВЕЦ:», «Генеральный директор ООО «Ромашка»»).
fn is_sig_label(it: &It<'_>) -> bool {
    it.para()
        .is_some_and(|p| p.number.is_none() && p.f.char_len <= 80 && !p.f.ends_with_dot)
}

/// Границы зон и начала приложений по признакам абзацев.
fn bounds_heuristic(items: &[It<'_>]) -> (Bounds, Vec<usize>) {
    let n = items.len();
    let first = items.iter().position(|i| !i.droppable()).unwrap_or(n);

    let (mut i, mut count, mut title_end) = (first, 0usize, first);
    while i < n && count < 4 {
        if items[i].droppable() {
            i += 1;
            continue;
        }
        if !is_title_item(&items[i], count == 0) {
            break;
        }
        count += 1;
        i += 1;
        title_end = i;
    }

    let (mut i, mut header_end) = (title_end, title_end);
    while i < n {
        if items[i].droppable() {
            i += 1;
            continue;
        }
        if !is_header_item(&items[i]) {
            break;
        }
        i += 1;
        header_end = i;
    }

    let b3 = (header_end..n)
        .find(|&k| items[k].struct_start())
        .unwrap_or(n);
    let app_from = if b3 < n { b3 + 1 } else { header_end + 1 };
    let app_starts: Vec<usize> = (app_from..n)
        .filter(|&k| is_appendix_item(&items[k]))
        .collect();
    let a0 = app_starts.first().copied().unwrap_or(n);

    let pre_end = if b3 < a0 {
        (header_end..b3)
            .find(|&k| matches!(items[k].item, Item::Table(_)))
            .unwrap_or(b3)
    } else {
        header_end
    };

    // Блок подписей: заголовок («Подписи Сторон») или хвост из строк подписи.
    let main_range = pre_end..a0;
    let by_heading = main_range.clone().find(|&k| {
        items[k]
            .para()
            .is_some_and(|p| p.number.is_none() && is_signature_heading(&p.plain(), &p.f))
    });
    let main_end = by_heading.unwrap_or_else(|| {
        // Хвост: строки подписи, перед ними — до трёх коротких подписей-меток.
        let (mut k, mut sig, mut labels) = (a0, false, 0usize);
        while k > pre_end {
            let it = &items[k - 1];
            if it.droppable() {
                k -= 1;
            } else if is_sig_item(it) {
                sig = true;
                labels = 0;
                k -= 1;
            } else if sig && labels < 3 && is_sig_label(it) {
                labels += 1;
                k -= 1;
            } else {
                break;
            }
        }
        if sig { k } else { a0 }
    });
    (
        Bounds {
            title_end,
            header_end,
            pre_end,
            main_end,
            sig_end: a0,
        },
        app_starts,
    )
}

/// Границы зон по закладкам и стилям (`kind_hint`, свой экспорт); `None` — подсказок нет.
fn bounds_hinted(items: &[It<'_>]) -> Option<(Bounds, Vec<usize>)> {
    let n = items.len();
    let hints: Vec<Option<CeKind>> = items
        .iter()
        .map(|it| {
            if it.droppable() {
                None
            } else {
                it.para().and_then(|p| zone_hint(p.sp))
            }
        })
        .collect();
    if hints.iter().all(Option::is_none) {
        return None;
    }
    let rank = |k: CeKind| match k {
        CeKind::Title => 0usize,
        CeKind::Header => 1,
        CeKind::Preamble => 2,
        CeKind::Signatures => 4,
        _ => 5,
    };
    let mut start: [Option<usize>; 6] = [None; 6];
    let mut app_starts = Vec::new();
    let mut cur: Option<usize> = None;
    for (i, it) in items.iter().enumerate() {
        if it.droppable() {
            continue;
        }
        let z = hints[i]
            .map(rank)
            .or_else(|| (it.struct_start() && cur.is_none_or(|c| c < 3)).then_some(3));
        let Some(z) = z else { continue };
        if z == 5 {
            app_starts.push(i);
            start[5].get_or_insert(i);
            cur = Some(5);
        } else if cur.is_none_or(|c| z > c) {
            start[z] = Some(i);
            cur = Some(z);
        }
    }
    // Подряд идущие приложения: первое — граница зоны приложений.
    // Пропущенные зоны пусты; абзацы до первой зоны входят в неё.
    if let Some(r0) = start.iter().position(Option::is_some) {
        start[r0] = Some(0);
    }
    let b = |k: usize| start.iter().skip(k + 1).find_map(|s| *s).unwrap_or(n);
    Some((
        Bounds {
            title_end: b(0),
            header_end: b(1),
            pre_end: b(2),
            main_end: b(3),
            sig_end: b(4),
        },
        app_starts,
    ))
}

// ---------- построитель ----------

struct Frame {
    ce: Ce,
    fam: Fam,
    section: bool,
}

struct Builder {
    /// Вид СЕ по карте: якорь с другим видом не принимается.
    map_kinds: HashMap<CeId, CeKind>,
    placeholders: SeqIds,
    /// Временные идентификаторы, ещё не заменённые настоящими.
    pending: HashSet<CeId>,
    /// UUID, уже закреплённые за СЕ.
    used: HashSet<CeId>,
    findings: Vec<BuildFinding>,
    /// Абзац исходника → первая СЕ, созданная из него.
    para_ce: HashMap<u32, CeId>,
    /// Идентификатор сноски в исходнике → идентификатор СЕ.
    footnote_ids: HashMap<CeId, CeId>,
    /// Блок верхнего уровня → его первая листовая СЕ.
    leaf: Vec<Option<CeId>>,
}

impl Builder {
    fn fresh(&mut self) -> CeId {
        let id = self.placeholders.next_id();
        self.pending.insert(id);
        id
    }

    fn id_for(&mut self, anchor: Option<CeId>, kind: CeKind) -> CeId {
        if let Some(id) = anchor
            && !self.used.contains(&id)
            && self.map_kinds.get(&id).is_none_or(|k| *k == kind)
        {
            self.used.insert(id);
            return id;
        }
        self.fresh()
    }

    /// Идентификаторы СЕ, начинающихся с этого абзаца (`slots` — от внешней к внутренней):
    /// закладки подходят по коду вида, закладки без кода — по порядку.
    fn assign(&mut self, slots: &[CeKind], sp: &SourceParagraph) -> Vec<CeId> {
        let synthetic;
        let bookmarks: &[RdkBookmark] = if sp.bookmarks.is_empty() {
            match sp.id_hint {
                Some(id) => {
                    synthetic = [RdkBookmark {
                        id,
                        kind: sp.kind_hint,
                        duplicate: false,
                    }];
                    &synthetic
                }
                None => &[],
            }
        } else {
            &sp.bookmarks
        };
        let mut cand: Vec<Option<CeId>> = vec![None; slots.len()];
        let mut legacy = Vec::new();
        for bm in bookmarks {
            if bm.duplicate {
                self.findings.push(BuildFinding {
                    code: FindingCode::BookmarkDuplicate,
                    ce: None,
                    paragraph: Some(sp.index),
                });
                continue;
            }
            match bm.kind {
                Some(k) => {
                    if let Some(i) = (0..slots.len()).find(|&i| slots[i] == k && cand[i].is_none())
                    {
                        cand[i] = Some(bm.id);
                    }
                }
                None => legacy.push(bm.id),
            }
        }
        for id in legacy {
            if let Some(i) = cand.iter().position(Option::is_none) {
                cand[i] = Some(id);
            }
        }
        let ids: Vec<CeId> = slots
            .iter()
            .zip(cand)
            .map(|(k, c)| self.id_for(c, *k))
            .collect();
        if let Some(first) = ids.first() {
            self.para_ce.entry(sp.index).or_insert(*first);
        }
        ids
    }

    /// Содержимое с заменой идентификаторов сносок.
    fn conv(&self, v: &[Inline]) -> Vec<Inline> {
        v.iter()
            .map(|i| match i {
                Inline::FootnoteRef { id } => Inline::FootnoteRef {
                    id: self.footnote_ids.get(id).copied().unwrap_or(*id),
                },
                other => other.clone(),
            })
            .collect()
    }

    /// Абзац-СЕ. `repeal` — искать «Утратил силу.» в самом абзаце (у пункта статус — на пункте).
    fn para_ce(&self, id: CeId, sp: &SourceParagraph, content: &[Inline], repeal: bool) -> Ce {
        let mut ce = Ce::paragraph(id, self.conv(content));
        ce.style = sp.style.clone();
        ce.props = sp.props.clone();
        if repeal && let Some(st) = repeal_status(&plain_text(content), false) {
            ce.status = st;
        }
        ce
    }

    /// Таблица там, где таблиц нет (заголовок, преамбула, сноска): абзацы ячеек подряд.
    fn flat_table(&mut self, t: &SourceTable) -> Vec<Ce> {
        let mut out = Vec::new();
        for r in &t.rows {
            for c in &r.cells {
                out.extend(self.flat_paragraphs(&c.content));
            }
        }
        out
    }

    // ----- сноски, колонтитулы -----

    fn footnotes(&mut self, src: &SourceDocument) -> Vec<Ce> {
        // Идентификаторы сначала: ссылки в тексте и в самих сносках переписываются по ним.
        for f in &src.footnotes {
            if !f.temporary {
                self.used.insert(f.id);
            }
        }
        for f in &src.footnotes {
            let id = if f.temporary
                || self
                    .map_kinds
                    .get(&f.id)
                    .is_some_and(|k| *k != CeKind::Footnote)
            {
                self.fresh()
            } else {
                f.id
            };
            self.footnote_ids.insert(f.id, id);
        }
        let mut out = Vec::new();
        for f in &src.footnotes {
            let id = self.footnote_ids.get(&f.id).copied().unwrap_or(f.id);
            let mut ce = Ce::new(id, CeKind::Footnote);
            ce.children = self.flat_paragraphs(&f.blocks);
            if ce.children.is_empty() {
                let pid = self.fresh();
                ce.children.push(Ce::paragraph(pid, Vec::new()));
            }
            out.push(ce);
        }
        out
    }

    /// Абзацы блоков подряд: таблицы разворачиваются в абзацы ячеек (где таблицы недопустимы).
    fn flat_paragraphs(&mut self, blocks: &[SourceBlock]) -> Vec<Ce> {
        let mut out = Vec::new();
        for b in blocks {
            match b {
                SourceBlock::Paragraph(sp) => {
                    let id = self.assign(&[CeKind::Paragraph], sp)[0];
                    out.push(self.para_ce(id, sp, &plain_content(sp), false));
                }
                SourceBlock::Table(t) => {
                    out.extend(self.flat_table(t));
                }
            }
        }
        out
    }

    fn headers_footers(&mut self, src: &SourceDocument) -> Vec<HeaderFooter> {
        let mut out = Vec::new();
        for h in &src.headers_footers {
            let mut blocks = Vec::new();
            for b in &h.blocks {
                match b {
                    SourceBlock::Paragraph(sp) => {
                        let id = self.fresh();
                        blocks.push(self.para_ce(id, sp, &plain_content(sp), false));
                    }
                    SourceBlock::Table(t) => {
                        if let Some(ce) = self.table_ce(t) {
                            blocks.push(ce);
                        }
                    }
                }
            }
            out.push(HeaderFooter { blocks });
        }
        out
    }

    // ----- таблицы -----

    /// Таблица как СЕ. Идентификаторы таблицы, строки и графы берутся из закладок первого
    /// абзаца своей ячейки (ADR-0008, п. 3); `anchored` — таблица верхнего уровня (с закладками).
    fn table_ce(&mut self, t: &SourceTable) -> Option<Ce> {
        if t.rows.is_empty() {
            return None;
        }
        let span = |c: &rdk_model::SourceCell| usize::from(c.grid_span.max(1));
        let widest = t
            .rows
            .iter()
            .map(|r| r.cells.iter().map(span).sum::<usize>())
            .max()
            .unwrap_or(1);
        let cols = t.grid.len().max(widest).max(1);
        let mut table_id: Option<CeId> = None;
        let mut col_ids: Vec<Option<CeId>> = vec![None; cols];
        let mut rows: Vec<Ce> = Vec::new();
        for (r, row) in t.rows.iter().enumerate() {
            let mut cells = Vec::new();
            let mut row_id: Option<CeId> = None;
            let mut at = 0usize;
            for (c, cell) in row.cells.iter().enumerate() {
                let mut slots = Vec::new();
                if r == 0 && c == 0 {
                    slots.push(CeKind::Table);
                }
                if c == 0 {
                    slots.push(CeKind::TableRow);
                }
                if r == 0 {
                    slots.push(CeKind::TableColumn);
                }
                let mut content = Vec::new();
                let mut first = true;
                for blk in &cell.content {
                    match blk {
                        SourceBlock::Paragraph(sp) => {
                            let mut s = if first { slots.clone() } else { Vec::new() };
                            s.push(CeKind::Paragraph);
                            let ids = self.assign(&s, sp);
                            if first {
                                let mut it = ids.iter();
                                for k in &slots {
                                    let id = it.next().copied();
                                    match k {
                                        CeKind::Table => table_id = id,
                                        CeKind::TableRow => row_id = id,
                                        CeKind::TableColumn => {
                                            if let Some(slot) = col_ids.get_mut(at) {
                                                *slot = id;
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            let pid = ids.last().copied().unwrap_or_else(|| self.fresh());
                            content.push(self.para_ce(pid, sp, &plain_content(sp), false));
                        }
                        SourceBlock::Table(inner) => {
                            if let Some(ce) = self.table_ce(inner) {
                                content.push(ce);
                            }
                        }
                    }
                    first = false;
                }
                cells.push(Cell {
                    grid_span: cell.grid_span.max(1),
                    v_merge: cell.v_merge,
                    content,
                });
                at += span(cell);
            }
            // Строка короче сетки: добивается пустой ячейкой (Σ grid_span = числу граф).
            let sum: usize = row.cells.iter().map(span).sum();
            if sum < cols {
                cells.push(Cell {
                    grid_span: u16::try_from(cols - sum).unwrap_or(u16::MAX),
                    v_merge: None,
                    content: Vec::new(),
                });
            }
            let id = match row_id {
                Some(id) => id,
                None => self.fresh(),
            };
            let mut row_ce = Ce::new(id, CeKind::TableRow);
            row_ce.cells = Some(cells);
            rows.push(row_ce);
        }
        let mut children = Vec::new();
        for (c, id) in col_ids.into_iter().enumerate() {
            let id = match id {
                Some(id) => id,
                None => self.fresh(),
            };
            let mut col = Ce::new(id, CeKind::TableColumn);
            col.width = t
                .grid
                .get(c)
                .copied()
                .flatten()
                .filter(|w| (1..=MAX_LENGTH).contains(w));
            children.push(col);
        }
        children.extend(rows);
        let id = match table_id {
            Some(id) => id,
            None => self.fresh(),
        };
        Some(Ce::with_children(id, CeKind::Table, children))
    }

    // ----- основной текст -----

    fn body(&mut self, items: &[It<'_>], opts: &BuildOptions<'_>) -> (Vec<Ce>, DocKind) {
        let n = items.len();
        let (bounds, app_starts) = bounds_hinted(items).unwrap_or_else(|| bounds_heuristic(items));
        let Bounds {
            title_end,
            header_end,
            pre_end,
            main_end,
            sig_end,
        } = bounds;

        let kind = opts.doc_kind.unwrap_or_else(|| {
            items
                .get(..title_end)
                .unwrap_or(&[])
                .iter()
                .find_map(|it| it.para().filter(|p| !p.droppable()))
                .and_then(|p| doc_word_kind(&p.plain()))
                .unwrap_or_default()
        });
        let flat = kind_has_flat_points(kind);

        let mut body = Vec::new();
        for (k, r) in [
            (CeKind::Title, 0..title_end),
            (CeKind::Header, title_end..header_end),
            (CeKind::Preamble, header_end..pre_end),
        ] {
            if let Some(ce) = self.zone(items, r, k) {
                body.push(ce);
            }
        }
        let scope = scope_of(items, pre_end..main_end, flat);
        body.extend(self.main(items, pre_end..main_end, scope));
        if let Some(ce) = self.zone(items, main_end..sig_end, CeKind::Signatures) {
            body.push(ce);
        }
        let mut bounds_app: Vec<usize> = app_starts.into_iter().filter(|&k| k >= sig_end).collect();
        bounds_app.push(n);
        for w in bounds_app.windows(2) {
            if let [a, z] = *w
                && let Some(ce) = self.appendix(items, a..z, flat)
            {
                body.push(ce);
            }
        }
        (body, kind)
    }

    fn mark_leaf(&mut self, block: usize, id: CeId) {
        if let Some(slot) = self.leaf.get_mut(block)
            && slot.is_none()
        {
            *slot = Some(id);
        }
    }

    /// Зона из абзацев и таблиц подряд: заголовок, шапка, преамбула, подписи.
    fn zone(&mut self, items: &[It<'_>], range: Range<usize>, kind: CeKind) -> Option<Ce> {
        let mut children = Vec::new();
        let mut zone_id: Option<CeId> = None;
        let mut first = true;
        for it in items.get(range)? {
            match &it.item {
                Item::Para(p) => {
                    if p.droppable() {
                        continue;
                    }
                    let (zid, pid) = if first {
                        let ids = self.assign(&[kind, CeKind::Paragraph], p.sp);
                        (Some(ids[0]), ids[1])
                    } else {
                        (None, self.assign(&[CeKind::Paragraph], p.sp)[0])
                    };
                    if zid.is_some() {
                        zone_id = zid;
                    }
                    first = false;
                    self.mark_leaf(it.block, pid);
                    children.push(self.para_ce(pid, p.sp, &p.full(), false));
                }
                Item::Table(t) => {
                    first = false;
                    if kind == CeKind::Title || kind == CeKind::Preamble {
                        // В заголовке и преамбуле таблиц нет: текст ячеек — абзацами.
                        let paras = self.flat_table(t);
                        if let Some(f) = paras.first() {
                            self.mark_leaf(it.block, f.id);
                        }
                        children.extend(paras);
                    } else if let Some(ce) = self.table_ce(t) {
                        self.mark_leaf(it.block, ce.id);
                        children.push(ce);
                    }
                }
            }
        }
        if children.is_empty() {
            return None;
        }
        let id = match zone_id {
            Some(id) => id,
            None => self.fresh(),
        };
        Some(Ce::with_children(id, kind, children))
    }

    fn appendix(&mut self, items: &[It<'_>], range: Range<usize>, flat: bool) -> Option<Ce> {
        let head = range.clone().find(|&k| !items[k].droppable())?;
        let p = items[head].para()?;
        let ids = self.assign(&[CeKind::Appendix], p.sp);
        let heading = self.conv(&p.full());
        let mut ce = Ce::new(ids[0], CeKind::Appendix);
        ce.heading = (!heading.is_empty()).then_some(heading);
        ce.style = p.sp.style.clone();
        ce.props = p.sp.props.clone();
        let rest = head + 1..range.end;
        let scope = scope_of(items, rest.clone(), flat);
        ce.children = self.main(items, rest, scope);
        Some(ce)
    }

    fn close(&mut self, stack: &mut Vec<Frame>, out: &mut Vec<Ce>) {
        let Some(mut f) = stack.pop() else { return };
        if f.ce.kind == CeKind::Section && f.ce.heading.is_none() && f.ce.children.is_empty() {
            // Раздел без наименования и без содержимого: пустой абзац, чтобы СЕ не пропала.
            let id = self.fresh();
            f.ce.children.push(Ce::paragraph(id, Vec::new()));
        }
        match stack.last_mut() {
            Some(parent) => parent.ce.children.push(f.ce),
            None => out.push(f.ce),
        }
    }

    fn push_leaf(stack: &mut [Frame], out: &mut Vec<Ce>, ce: Ce) {
        match stack.last_mut() {
            Some(parent) => parent.ce.children.push(ce),
            None => out.push(ce),
        }
    }

    /// Место новой СЕ в стеке: сосед открытого семейства либо потомок вершины.
    fn place(&mut self, stack: &mut Vec<Frame>, out: &mut Vec<Ce>, fam: &Fam, section: bool) {
        if let Some(k) = stack.iter().position(|f| f.fam == *fam) {
            while stack.len() > k {
                self.close(stack, out);
            }
        }
        if section {
            while stack.last().is_some_and(|f| !f.section) {
                self.close(stack, out);
            }
            if stack.iter().filter(|f| f.section).count() >= 4 {
                self.close(stack, out);
            }
        } else if stack
            .iter()
            .filter(|f| f.ce.kind == CeKind::Subpoint)
            .count()
            >= 4
        {
            self.close(stack, out);
        }
    }

    fn main(&mut self, items: &[It<'_>], range: Range<usize>, scope: Scope) -> Vec<Ce> {
        let mut out = Vec::new();
        let mut stack: Vec<Frame> = Vec::new();
        let mut i = range.start;
        let end = range.end.min(items.len());
        while i < end {
            let it = &items[i];
            i += 1;
            match &it.item {
                Item::Table(t) => {
                    if let Some(ce) = self.table_ce(t) {
                        self.mark_leaf(it.block, ce.id);
                        Self::push_leaf(&mut stack, &mut out, ce);
                    }
                }
                Item::Para(p) => {
                    if p.droppable() {
                        continue;
                    }
                    match role_of(p, scope) {
                        Role::Plain => {
                            let id = self.assign(&[CeKind::Paragraph], p.sp)[0];
                            self.mark_leaf(it.block, id);
                            let ce = self.para_ce(id, p.sp, &p.text, true);
                            Self::push_leaf(&mut stack, &mut out, ce);
                        }
                        Role::Section => {
                            let fam = match &p.number {
                                Some(n) => fam_of(n),
                                None => Fam::Bare(CeKind::Section),
                            };
                            self.place(&mut stack, &mut out, &fam, true);
                            let ids = self.assign(&[CeKind::Section], p.sp);
                            let mut ce = Ce::new(ids[0], CeKind::Section);
                            ce.number = p.number.as_ref().map(ParsedNumber::to_ce_number);
                            ce.style = p.sp.style.clone();
                            ce.props = p.sp.props.clone();
                            let mut heading = p.text.clone();
                            if p.f.is_empty {
                                // «Глава I» и наименование отдельным абзацем.
                                let next = (i..end).find(|&k| !items[k].droppable());
                                if let Some(k) = next
                                    && let Item::Para(q) = &items[k].item
                                    && q.number.is_none()
                                    && struct_hint(q.sp).is_none()
                                    && zone_hint(q.sp).is_none()
                                    && q.f.char_len <= 150
                                    && !q.f.ends_with_dot
                                    && !is_appendix_text(&q.plain(), &q.f)
                                {
                                    heading = q.text.clone();
                                    self.para_ce.entry(q.sp.index).or_insert(ids[0]);
                                    i = k + 1;
                                }
                            }
                            let heading = self.conv(&heading);
                            if let Some(st) = repeal_status(&plain_text(&heading), true) {
                                ce.status = st;
                            }
                            ce.heading = (!heading.is_empty()).then_some(heading);
                            stack.push(Frame {
                                ce,
                                fam,
                                section: true,
                            });
                        }
                        Role::Struct => {
                            let fam = match &p.number {
                                Some(n) => fam_of(n),
                                None => Fam::Bare(struct_hint(p.sp).unwrap_or(CeKind::Point)),
                            };
                            self.place(&mut stack, &mut out, &fam, false);
                            let kind = if stack.last().is_none_or(|f| f.section) {
                                CeKind::Point
                            } else {
                                CeKind::Subpoint
                            };
                            let ids = self.assign(&[kind, CeKind::Paragraph], p.sp);
                            self.mark_leaf(it.block, ids[1]);
                            let mut ce = Ce::new(ids[0], kind);
                            ce.number = p.number.as_ref().map(ParsedNumber::to_ce_number);
                            if let Some(st) = repeal_status(&p.plain(), true) {
                                ce.status = st;
                            }
                            let para = self.para_ce(ids[1], p.sp, &p.text, false);
                            ce.children.push(para);
                            stack.push(Frame {
                                ce,
                                fam,
                                section: false,
                            });
                        }
                    }
                }
            }
        }
        while !stack.is_empty() {
            self.close(&mut stack, &mut out);
        }
        out
    }
}
