//! `word/styles.xml` → `StyleProfile` документа (S1-11, IO-1, ED-2; ADR-0008).
//!
//! - `docDefaults` → `paragraph_defaults` / `run_defaults`; `latentStyles` и стили таблиц и
//!   нумерации пропускаются;
//! - стили абзаца и символа с `basedOn` (цикл разрывается при чтении, `resolve` ему тоже не
//!   подвержен);
//! - стили профиля распознаются по `w:name`, а не по `w:styleId` (Word переименовывает id:
//!   `Punkt` → `a4`, S1-03); прочие стили сохраняют `styleId` как идентификатор;
//! - имена шрифтов — как в документе (ADR-0002 п. 4).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rdk_model::{
    FORMAT_VERSION, PageSetup, ParagraphProps, RunProps, Style, StyleId, StyleKind, StyleProfile,
    style::ids,
};
use unicode_normalization::UnicodeNormalization;

use crate::error::XmlError;
use crate::props::{W_NS, read_ppr, read_rpr, skip_subtree};
use crate::xml::{XmlEvent, XmlReader};

/// Идентификаторы видов СЕ, которых нет в `gost_default` (ADR-0008, ED-2).
pub mod extra_ids {
    /// «Заголовок документа».
    pub const DOCUMENT_TITLE: &str = "documentTitle";
    /// «Преамбула».
    pub const PREAMBLE: &str = "preamble";
    /// «Приложение».
    pub const APPENDIX: &str = "appendix";
    /// «Реквизиты».
    pub const REQUISITES: &str = "requisites";
}

/// Предел числа стилей (защита от враждебных файлов, SHELL-4).
pub const MAX_STYLES: usize = 10_000;
/// Предел длины цепочки `basedOn`, как в модели.
const MAX_BASED_ON: usize = 32;

/// Предупреждение чтения стилей (в `ImportWarning`/находки превращает S1-13/S1-25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleWarning {
    /// Код: `hiddenText` (в стилях есть `w:vanish`), `propsClamped` (значения приведены к
    /// допустимым), `styleCycle` (цикл `basedOn` разорван), `styleDuplicate` (повтор `styleId`
    /// проигнорирован), `styleLimit` (стилей больше предела).
    pub code: &'static str,
    /// Сколько случаев.
    pub count: u32,
}

/// Результат чтения `styles.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedStyles {
    /// Профиль документа: значения по умолчанию и стили как в файле.
    pub profile: StyleProfile,
    /// `w:styleId` → идентификатор в профиле (для `w:pStyle`/`w:rStyle` в содержимом).
    pub ids: BTreeMap<String, StyleId>,
    /// Стиль абзаца по умолчанию (`w:default="1"`).
    pub default_paragraph: Option<StyleId>,
    /// Стиль символа по умолчанию.
    pub default_character: Option<StyleId>,
    /// Предупреждения.
    pub warnings: Vec<StyleWarning>,
}

impl Default for ImportedStyles {
    /// Документ без `styles.xml`: пустые значения по умолчанию, без стилей.
    fn default() -> Self {
        Self {
            profile: empty_profile(),
            ids: BTreeMap::new(),
            default_paragraph: None,
            default_character: None,
            warnings: Vec::new(),
        }
    }
}

fn empty_profile() -> StyleProfile {
    StyleProfile {
        format_version: FORMAT_VERSION,
        page: PageSetup::gost_a4(),
        paragraph_defaults: ParagraphProps::default(),
        run_defaults: RunProps::default(),
        styles: BTreeMap::new(),
    }
}

/// Идентификатор профиля по отображаемому имени (`w:name`), без учёта регистра.
/// «Normal» — внутреннее имя «Обычного» в файле Word.
#[must_use]
pub fn profile_id_by_name(name: &str) -> Option<&'static str> {
    let n = name.trim().to_lowercase();
    Some(match n.as_str() {
        "обычный" | "normal" => ids::NORMAL,
        "заголовок раздела" => ids::SECTION_HEADING,
        "пункт" => ids::POINT,
        "подпункт" => ids::SUBPOINT,
        "абзац" => ids::PARAGRAPH,
        "заголовок документа" => extra_ids::DOCUMENT_TITLE,
        "преамбула" => extra_ids::PREAMBLE,
        "приложение" => extra_ids::APPENDIX,
        "реквизиты" => extra_ids::REQUISITES,
        _ => return None,
    })
}

struct Raw {
    docx_id: String,
    name: String,
    kind: StyleKind,
    default: bool,
    based_on: Option<String>,
    paragraph: ParagraphProps,
    run: RunProps,
}

#[derive(Default)]
struct Counters {
    hidden: u32,
    clamped: u32,
    cycles: u32,
    duplicates: u32,
    limit: u32,
}

/// Читает `word/styles.xml` (декодированный текст, [`crate::xml::decode_xml`]).
///
/// # Errors
/// [`XmlError`] чтения; корень не `w:styles` — `Malformed`.
pub fn read_styles(xml: &str) -> Result<ImportedStyles, XmlError> {
    let mut r = XmlReader::new(xml);
    match r.next_event()? {
        Some(XmlEvent::Start(e)) if e.is(W_NS, "styles") => {}
        _ => return Err(XmlError::Malformed),
    }
    let mut out = ImportedStyles::default();
    let mut cnt = Counters::default();
    let mut raws: Vec<Raw> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some(ev) = r.next_event()? {
        let XmlEvent::Start(e) = ev else { continue };
        if e.is(W_NS, "docDefaults") {
            read_defaults(&mut r, &mut out.profile, &mut cnt)?;
        } else if e.is(W_NS, "style") {
            let kind = match e.attr(W_NS, "type") {
                Some("paragraph") | None => Some(StyleKind::Paragraph),
                Some("character") => Some(StyleKind::Character),
                Some(_) => None,
            };
            let docx_id = e.attr(W_NS, "styleId").map(str::to_owned);
            let default = e
                .attr(W_NS, "default")
                .is_some_and(|v| matches!(v.trim(), "1" | "true" | "on"));
            let raw = read_style(&mut r, kind, docx_id, default, &mut cnt)?;
            if let Some(raw) = raw {
                if raws.len() >= MAX_STYLES {
                    cnt.limit += 1;
                } else if !seen.insert(raw.docx_id.clone()) {
                    cnt.duplicates += 1;
                } else {
                    raws.push(raw);
                }
            }
        } else {
            // `latentStyles` и прочее.
            skip_subtree(&mut r)?;
        }
    }
    build(raws, &mut out, &mut cnt);
    for (code, count) in [
        ("hiddenText", cnt.hidden),
        ("propsClamped", cnt.clamped),
        ("styleCycle", cnt.cycles),
        ("styleDuplicate", cnt.duplicates),
        ("styleLimit", cnt.limit),
    ] {
        if count > 0 {
            out.warnings.push(StyleWarning { code, count });
        }
    }
    Ok(out)
}

fn read_defaults(
    r: &mut XmlReader<'_>,
    profile: &mut StyleProfile,
    cnt: &mut Counters,
) -> Result<(), XmlError> {
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(()),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                let is_p = e.is(W_NS, "pPrDefault");
                let is_r = e.is(W_NS, "rPrDefault");
                if !(is_p || is_r) {
                    skip_subtree(r)?;
                    continue;
                }
                // Внутри — один `w:pPr`/`w:rPr`.
                loop {
                    match r.next_event()? {
                        None => return Err(XmlError::Malformed),
                        Some(XmlEvent::End) => break,
                        Some(XmlEvent::Text(_)) => {}
                        Some(XmlEvent::Start(c)) => {
                            if is_p && c.is(W_NS, "pPr") {
                                let p = read_ppr(r)?;
                                cnt.clamped += p.clamped;
                                profile.paragraph_defaults = p.props;
                            } else if is_r && c.is(W_NS, "rPr") {
                                let p = read_rpr(r)?;
                                cnt.clamped += p.clamped;
                                cnt.hidden += u32::from(p.props.hidden == Some(true));
                                profile.run_defaults = p.props;
                            } else {
                                skip_subtree(r)?;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn read_style(
    r: &mut XmlReader<'_>,
    kind: Option<StyleKind>,
    docx_id: Option<String>,
    default: bool,
    cnt: &mut Counters,
) -> Result<Option<Raw>, XmlError> {
    let mut name = None;
    let mut based_on = None;
    let mut paragraph = ParagraphProps::default();
    let mut run = RunProps::default();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => break,
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "name") {
                    name = e.attr(W_NS, "val").map(clean);
                    skip_subtree(r)?;
                } else if e.is(W_NS, "basedOn") {
                    based_on = e.attr(W_NS, "val").map(str::to_owned);
                    skip_subtree(r)?;
                } else if e.is(W_NS, "pPr") {
                    let p = read_ppr(r)?;
                    cnt.clamped += p.clamped;
                    paragraph = p.props;
                } else if e.is(W_NS, "rPr") {
                    let p = read_rpr(r)?;
                    cnt.clamped += p.clamped;
                    cnt.hidden += u32::from(p.props.hidden == Some(true));
                    run = p.props;
                } else {
                    skip_subtree(r)?;
                }
            }
        }
    }
    let (Some(kind), Some(docx_id)) = (kind, docx_id) else {
        return Ok(None);
    };
    let name = name
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| docx_id.clone());
    if kind == StyleKind::Character {
        // Стиль символа задаёт только свойства текста.
        paragraph = ParagraphProps::default();
    }
    Ok(Some(Raw {
        docx_id,
        name,
        kind,
        default,
        based_on,
        paragraph,
        run,
    }))
}

fn clean(s: &str) -> String {
    s.nfc()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

fn build(raws: Vec<Raw>, out: &mut ImportedStyles, cnt: &mut Counters) {
    // Идентификаторы: по имени (только стили абзаца), иначе — `styleId`; без коллизий.
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut by_docx: HashMap<String, StyleId> = HashMap::new();
    // Сначала стили профиля, чтобы чужой `styleId` не занял их идентификатор.
    for raw in &raws {
        if raw.kind == StyleKind::Paragraph
            && let Some(pid) = profile_id_by_name(&raw.name)
            && taken.insert(pid.to_owned())
        {
            by_docx.insert(raw.docx_id.clone(), StyleId::new(pid));
        }
    }
    for raw in &raws {
        if by_docx.contains_key(&raw.docx_id) {
            continue;
        }
        let mut id = raw.docx_id.clone();
        let mut n = 2u32;
        while !taken.insert(id.clone()) {
            id = format!("{}~{n}", raw.docx_id);
            n += 1;
        }
        by_docx.insert(raw.docx_id.clone(), StyleId::new(id));
    }
    // `basedOn` по `styleId` → идентификатор профиля; тип должен совпадать.
    let kinds: HashMap<&str, StyleKind> =
        raws.iter().map(|r| (r.docx_id.as_str(), r.kind)).collect();
    let mut based: BTreeMap<StyleId, Option<StyleId>> = BTreeMap::new();
    for raw in &raws {
        let Some(me) = by_docx.get(&raw.docx_id) else {
            continue;
        };
        let parent = raw
            .based_on
            .as_deref()
            .filter(|b| kinds.get(b) == Some(&raw.kind))
            .and_then(|b| by_docx.get(b))
            .filter(|p| *p != me)
            .cloned();
        based.insert(me.clone(), parent);
    }
    break_cycles(&mut based, cnt);
    for raw in raws {
        let Some(id) = by_docx.get(&raw.docx_id).cloned() else {
            continue;
        };
        if raw.default {
            match raw.kind {
                StyleKind::Paragraph => out.default_paragraph.get_or_insert_with(|| id.clone()),
                StyleKind::Character => out.default_character.get_or_insert_with(|| id.clone()),
            };
        }
        out.profile.styles.insert(
            id.clone(),
            Style {
                name: raw.name,
                kind: raw.kind,
                based_on: based.get(&id).cloned().flatten(),
                paragraph: raw.paragraph,
                run: raw.run,
            },
        );
    }
    out.ids = by_docx.into_iter().collect();
}

/// Разрывает циклы `basedOn`: звено, замыкающее цикл, теряет родителя.
fn break_cycles(based: &mut BTreeMap<StyleId, Option<StyleId>>, cnt: &mut Counters) {
    let keys: Vec<StyleId> = based.keys().cloned().collect();
    for start in keys {
        let mut path: Vec<StyleId> = vec![start.clone()];
        let mut cur = start;
        while let Some(Some(next)) = based.get(&cur).cloned() {
            if path.contains(&next) || path.len() >= MAX_BASED_ON {
                if let Some(slot) = based.get_mut(&cur) {
                    *slot = None;
                }
                cnt.cycles += 1;
                break;
            }
            path.push(next.clone());
            cur = next;
        }
    }
}
