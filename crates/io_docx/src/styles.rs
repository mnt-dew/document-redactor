//! `word/styles.xml` → `StyleProfile` документа (S1-11, IO-1, ED-2; ADR-0008).
//!
//! - `docDefaults` → `paragraph_defaults` / `run_defaults`; `latentStyles` и стили таблиц
//!   пропускаются;
//! - стили абзаца и символа с `basedOn` (цикл разрывается при чтении, `resolve` ему тоже не
//!   подвержен); `numPr` стилей абзаца и стили `type="numbering"` сохраняются для S1-12;
//! - стили профиля распознаются по `w:name` (запасной путь — `w:aliases`), а не по `w:styleId`
//!   (Word переименовывает id: `Punkt` → `a4`, S1-03); прочие стили сохраняют `styleId`;
//! - имена шрифтов — как в документе (ADR-0002 п. 4); шрифты темы берутся из [`ThemeFonts`].

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rdk_model::{
    FORMAT_VERSION, PageSetup, ParagraphProps, RunProps, Style, StyleId, StyleKind, StyleProfile,
    style::ids,
};

use crate::error::XmlError;
use crate::props::{
    NumRef, PropsReport, ThemeFonts, W_NS, clean_text, read_ppr, read_rpr, skip_subtree,
};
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

/// Вид предупреждения чтения стилей (в `ImportWarning` превращает слой импорта).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StyleWarningCode {
    /// Значения приведены к допустимым.
    PropsClamped,
    /// Значение не число (например, Strict «12pt»): свойство пропущено.
    BadValue,
    /// Цикл (или слишком длинная цепочка) `basedOn` разорван.
    StyleCycle,
    /// Повтор `styleId` проигнорирован.
    StyleDuplicate,
    /// Стилей больше предела.
    StyleLimit,
    /// У стиля нет `styleId` (или он пуст после очистки): стиль отброшен.
    StyleIdInvalid,
    /// `basedOn` указывает на несуществующий стиль или стиль другого вида: связь снята.
    BasedOnInvalid,
    /// Ссылка на шрифт темы, а темы нет: шрифт не задан.
    ThemeMissing,
    /// Форматирование, которого нет в модели (`caps`, `smallCaps`), отброшено.
    FormatDropped,
}

impl StyleWarningCode {
    /// Код для `ImportWarning` (camelCase).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PropsClamped => "propsClamped",
            Self::BadValue => "badValue",
            Self::StyleCycle => "styleCycle",
            Self::StyleDuplicate => "styleDuplicate",
            Self::StyleLimit => "styleLimit",
            Self::StyleIdInvalid => "styleIdInvalid",
            Self::BasedOnInvalid => "basedOnInvalid",
            Self::ThemeMissing => "themeMissing",
            Self::FormatDropped => "formatDropped",
        }
    }
}

/// Предупреждение чтения стилей.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleWarning {
    /// Вид.
    pub code: StyleWarningCode,
    /// Сколько случаев.
    pub count: u32,
}

/// Стиль нумерации (`w:type="numbering"`): данные для S1-12.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NumberingStyle {
    /// Отображаемое имя.
    pub name: String,
    /// `w:numPr` стиля (обычно `numId`).
    pub num: Option<NumRef>,
}

/// Результат чтения `styles.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedStyles {
    /// Профиль документа: значения по умолчанию и стили как в файле.
    pub profile: StyleProfile,
    /// Нормализованный `w:styleId` (см. [`normalize_style_id`]) → идентификатор в профиле
    /// (для `w:pStyle`/`w:rStyle` в содержимом).
    pub ids: BTreeMap<String, StyleId>,
    /// Стиль абзаца по умолчанию (`w:default="1"`).
    pub default_paragraph: Option<StyleId>,
    /// Стиль символа по умолчанию.
    pub default_character: Option<StyleId>,
    /// `w:numPr` стилей абзаца (нумерация через стиль, ADR-0008).
    pub style_num: BTreeMap<StyleId, NumRef>,
    /// `w:outlineLvl` стилей абзаца (0..=9; 9 — «основной текст»), только заданные в самом стиле (S1-15).
    pub style_outline: BTreeMap<StyleId, u8>,
    /// Стили нумерации по нормализованному `styleId`.
    pub numbering_styles: BTreeMap<String, NumberingStyle>,
    /// Предупреждения.
    pub warnings: Vec<StyleWarning>,
}

impl Default for ImportedStyles {
    /// Документ без `styles.xml`: пустые значения по умолчанию, без стилей.
    fn default() -> Self {
        Self {
            profile: StyleProfile {
                format_version: FORMAT_VERSION,
                page: PageSetup::gost_a4(),
                paragraph_defaults: ParagraphProps::default(),
                run_defaults: RunProps::default(),
                styles: BTreeMap::new(),
            },
            ids: BTreeMap::new(),
            default_paragraph: None,
            default_character: None,
            style_num: BTreeMap::new(),
            style_outline: BTreeMap::new(),
            numbering_styles: BTreeMap::new(),
            warnings: Vec::new(),
        }
    }
}

/// Нормализация `w:styleId`/`w:basedOn`/`w:pStyle`: NFC, без управляющих символов и
/// повторных пробелов. Пустой результат — недопустимый id.
#[must_use]
pub fn normalize_style_id(s: &str) -> String {
    clean_text(s)
}

/// Идентификатор профиля по отображаемому имени (`w:name`), без учёта регистра.
/// «Normal» — внутреннее имя «Обычного» в файле Word.
#[must_use]
pub fn profile_id_by_name(name: &str) -> Option<&'static str> {
    let n = clean_text(name).to_lowercase();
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ty {
    Paragraph,
    Character,
    Numbering,
}

struct Raw {
    docx_id: String,
    name: String,
    aliases: Vec<String>,
    ty: Ty,
    default: bool,
    based_on: Option<String>,
    num: Option<NumRef>,
    outline: Option<u8>,
    paragraph: ParagraphProps,
    run: RunProps,
}

#[derive(Default)]
struct Counters {
    props: PropsReport,
    cycles: u32,
    duplicates: u32,
    limit: u32,
    bad_id: u32,
    bad_based_on: u32,
}

/// Читает `word/styles.xml` (декодированный текст, [`crate::xml::decode_xml`]). `theme` —
/// шрифты темы ([`crate::props::read_theme_fonts`]); без темы — `ThemeFonts::default()`.
///
/// # Errors
/// [`XmlError`] чтения; корень не `w:styles` — `Malformed`.
pub fn read_styles(xml: &str, theme: &ThemeFonts) -> Result<ImportedStyles, XmlError> {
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
            read_defaults(&mut r, &mut out.profile, theme, &mut cnt)?;
        } else if e.is(W_NS, "style") {
            let ty = match e.attr(W_NS, "type") {
                Some("paragraph") | None => Some(Ty::Paragraph),
                Some("character") => Some(Ty::Character),
                Some("numbering") => Some(Ty::Numbering),
                Some(_) => None,
            };
            let docx_id = e
                .attr(W_NS, "styleId")
                .map(normalize_style_id)
                .filter(|s| !s.is_empty());
            let default = e
                .attr(W_NS, "default")
                .is_some_and(|v| matches!(v.trim(), "1" | "true" | "on"));
            let raw = read_style(&mut r, ty, docx_id, default, theme, &mut cnt)?;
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
    use StyleWarningCode as C;
    for (code, count) in [
        (C::PropsClamped, cnt.props.clamped),
        (C::BadValue, cnt.props.bad_values),
        (C::ThemeMissing, cnt.props.theme_missing),
        (C::FormatDropped, cnt.props.dropped),
        (C::StyleCycle, cnt.cycles),
        (C::StyleDuplicate, cnt.duplicates),
        (C::StyleLimit, cnt.limit),
        (C::StyleIdInvalid, cnt.bad_id),
        (C::BasedOnInvalid, cnt.bad_based_on),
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
    theme: &ThemeFonts,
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
                                cnt.props.add(&p.report);
                                profile.paragraph_defaults = p.props;
                            } else if is_r && c.is(W_NS, "rPr") {
                                let p = read_rpr(r, theme)?;
                                cnt.props.add(&p.report);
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
    ty: Option<Ty>,
    docx_id: Option<String>,
    default: bool,
    theme: &ThemeFonts,
    cnt: &mut Counters,
) -> Result<Option<Raw>, XmlError> {
    let mut name = None;
    let mut aliases = Vec::new();
    let mut based_on = None;
    let mut num = None;
    let mut outline = None;
    let mut paragraph = ParagraphProps::default();
    let mut run = RunProps::default();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => break,
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "name") {
                    name = e.attr(W_NS, "val").map(clean_text);
                    skip_subtree(r)?;
                } else if e.is(W_NS, "aliases") {
                    // Части через запятую.
                    aliases = e
                        .attr(W_NS, "val")
                        .map(|v| {
                            v.split(',')
                                .map(clean_text)
                                .filter(|a| !a.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    skip_subtree(r)?;
                } else if e.is(W_NS, "basedOn") {
                    based_on = e.attr(W_NS, "val").map(normalize_style_id);
                    skip_subtree(r)?;
                } else if e.is(W_NS, "pPr") {
                    let p = read_ppr(r)?;
                    cnt.props.add(&p.report);
                    num = p.num;
                    outline = p.outline_level;
                    paragraph = p.props;
                } else if e.is(W_NS, "rPr") {
                    let p = read_rpr(r, theme)?;
                    cnt.props.add(&p.report);
                    run = p.props;
                } else {
                    skip_subtree(r)?;
                }
            }
        }
    }
    let Some(ty) = ty else {
        return Ok(None);
    };
    let Some(docx_id) = docx_id else {
        cnt.bad_id += 1;
        return Ok(None);
    };
    let name = name
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| docx_id.clone());
    if ty == Ty::Character {
        // Стиль символа задаёт только свойства текста.
        paragraph = ParagraphProps::default();
        num = None;
    }
    Ok(Some(Raw {
        docx_id,
        name,
        aliases,
        ty,
        default,
        based_on,
        num,
        outline,
        paragraph,
        run,
    }))
}

fn build(raws: Vec<Raw>, out: &mut ImportedStyles, cnt: &mut Counters) {
    // Стили нумерации — отдельно, в профиль не попадают.
    let (numbering, raws): (Vec<Raw>, Vec<Raw>) =
        raws.into_iter().partition(|r| r.ty == Ty::Numbering);
    for n in numbering {
        out.numbering_styles.insert(
            n.docx_id,
            NumberingStyle {
                name: n.name,
                num: n.num,
            },
        );
    }

    // Идентификаторы: по имени, затем по `w:aliases` (только стили абзаца), иначе — `styleId`.
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut by_docx: HashMap<String, StyleId> = HashMap::new();
    for raw in &raws {
        if raw.ty == Ty::Paragraph
            && let Some(pid) = profile_id_by_name(&raw.name)
            && taken.insert(pid.to_owned())
        {
            by_docx.insert(raw.docx_id.clone(), StyleId::new(pid));
        }
    }
    for raw in &raws {
        if raw.ty == Ty::Paragraph
            && !by_docx.contains_key(&raw.docx_id)
            && let Some(pid) = raw.aliases.iter().find_map(|a| profile_id_by_name(a))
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
            id = format!("{}_{n}", raw.docx_id);
            n += 1;
        }
        by_docx.insert(raw.docx_id.clone(), StyleId::new(id));
    }
    // `basedOn` по `styleId` → идентификатор профиля; тип должен совпадать.
    let kinds: HashMap<&str, Ty> = raws.iter().map(|r| (r.docx_id.as_str(), r.ty)).collect();
    let mut based: BTreeMap<StyleId, Option<StyleId>> = BTreeMap::new();
    for raw in &raws {
        let Some(me) = by_docx.get(&raw.docx_id) else {
            continue;
        };
        let parent = raw.based_on.as_deref().and_then(|b| {
            let ok = kinds.get(b) == Some(&raw.ty) && b != raw.docx_id;
            if !ok {
                cnt.bad_based_on += 1;
            }
            ok.then(|| by_docx.get(b)).flatten()
        });
        based.insert(me.clone(), parent.cloned());
    }
    break_cycles(&mut based, cnt);
    for raw in raws {
        let Some(id) = by_docx.get(&raw.docx_id).cloned() else {
            continue;
        };
        if raw.default {
            match raw.ty {
                Ty::Character => out.default_character.get_or_insert_with(|| id.clone()),
                _ => out.default_paragraph.get_or_insert_with(|| id.clone()),
            };
        }
        if let Some(n) = raw.num {
            out.style_num.insert(id.clone(), n);
        }
        if let Some(o) = raw.outline {
            out.style_outline.insert(id.clone(), o);
        }
        out.profile.styles.insert(
            id.clone(),
            Style {
                name: raw.name,
                kind: if raw.ty == Ty::Character {
                    StyleKind::Character
                } else {
                    StyleKind::Paragraph
                },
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
