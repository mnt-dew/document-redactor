//! `word/numbering.xml` → отрисовщик номеров Word (S1-12, IO-1, MODEL-3; ADR-0008 п. 1, R-1).
//!
//! Чтение даёт [`Numbering`] (определения `abstractNum`/`num`), [`NumberingRenderer`] идёт по
//! абзацам документа по порядку и выдаёт [`AutoNumber`] — текст номера, как его показывает Word.
//! Отрисовщик публичный: экспорт (S1-21) отрисовывает им свой `numbering.xml` для сверки.
//!
//! Что воспроизводится:
//! - `abstractNum` / `num`, `lvlOverride` (`startOverride` и полная замена `w:lvl`);
//! - `numStyleLink` / `styleLink`: `abstractNum` без своих уровней ссылается на стиль нумерации,
//!   стиль указывает `numId`, тот — другой `abstractNum` (цепочка до 8 звеньев, цикл разрывается);
//! - нумерация через стиль абзаца (в том числе привязка уровня `w:lvl/w:pStyle`);
//! - `start`, `lvlRestart` (0 — без перезапуска, `k` — перезапуск после уровня `k`), `isLgl`,
//!   `lvlText` с `%1…%9`, `w:suff`, `rPr` номера;
//! - форматы `decimal`, `upperRoman`/`lowerRoman`, `russianLower`/`russianUpper` (ряд Word:
//!   29 букв, затем «аа», `model::numbering`), `lowerLetter`/`upperLetter`, `bullet`, `none`;
//!   прочие (`decimalZero`, `ordinal`, …) — как `decimal` с находкой `numberFormatUnsupported`.
//!
//! Решения там, где ECMA-376 и Word неоднозначны (на фикстурах S1-03 они не проверялись):
//! - Счётчики общие у всех `w:num` одного `abstractNum` (Word продолжает список), кроме `w:num`
//!   со `startOverride`: у такого свой счётчик, начинающийся со значения `startOverride`.
//! - Ссылка `%n` на ещё не начатый уровень даёт его `start` (а не 0): «1.1», а не «0.1».
//! - `w:start` по умолчанию 0 (ECMA-376 17.9.25); значение 0 пишется цифрой «0» в любом формате.
//! - `numPr` стиля нужно раскрывать по `basedOn` до вызова отрисовщика (`ImportedStyles.style_num`
//!   хранит только прямой `numPr` стиля).
//!
//! Безопасность: лимиты числа `abstractNum`/`num`, цикл `numStyleLink`, `ilvl` вне 0..8,
//! `numId = 0` (снятие нумерации); паник нет.

use std::collections::{BTreeMap, BTreeSet};

use rdk_model::RunProps;
use rdk_model::numbering::{NumberingRules, format_latin, format_roman, format_russian};

use crate::error::XmlError;
use crate::props::{NumRef, ThemeFonts, W_NS, read_rpr, skip_subtree};
use crate::styles::{ImportedStyles, normalize_style_id};
use crate::xml::{Element, XmlEvent, XmlReader};

/// Предел числа `w:abstractNum` (защита от враждебных файлов, SHELL-4).
pub const MAX_ABSTRACT_NUMS: usize = 4096;
/// Предел числа `w:num`.
pub const MAX_NUMS: usize = 8192;
/// Число уровней списка.
pub const LEVELS: usize = 9;
/// Предел звеньев цепочки `numStyleLink`.
const MAX_LINK_HOPS: usize = 8;
/// Предел значения счётчика (дальше номер не растёт; защита от переполнения).
const MAX_COUNTER: u32 = 1_000_000;
/// Предел длины `lvlText` в символах.
const MAX_LVL_TEXT: usize = 512;

/// Знак после номера (`w:suff`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Suff {
    /// Табуляция (по умолчанию).
    #[default]
    Tab,
    /// Пробел.
    Space,
    /// Ничего.
    Nothing,
}

/// Номер абзаца, как его показывает Word (ADR-0008, «Результат»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoNumber {
    /// Текст номера, например «2.1.», «в)», «5(1).».
    pub label: String,
    /// `w:numId` экземпляра списка.
    pub num_id: u32,
    /// Уровень 0..=8.
    pub ilvl: u8,
    /// Что стоит после номера.
    pub suff: Suff,
    /// Свойства текста номера (`w:lvl/w:rPr`).
    pub run_props: Option<RunProps>,
}

/// Вид предупреждения (в `ImportWarning` превращает слой импорта).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NumberingWarningCode {
    /// Формат номера не поддерживается: отрисован как `decimal`.
    NumberFormatUnsupported,
    /// Число не помещается в формат (римские > 3999 и т.п.): отрисовано цифрами.
    NumberFallback,
    /// `abstractNum`/`num` больше предела: лишние отброшены.
    NumberingLimit,
    /// Цикл (или слишком длинная цепочка) `numStyleLink`: список без уровней.
    NumStyleLinkCycle,
    /// `numStyleLink` ведёт на несуществующий стиль, `numId` или `abstractNum`: список без уровней.
    NumStyleLinkMissing,
    /// Повтор `w:abstractNum`/`w:num`/`w:lvl`/`w:lvlOverride` с тем же номером: первый оставлен.
    NumberingDuplicate,
    /// `numPr` ссылается на несуществующий `w:num`: абзац без номера.
    NumMissing,
    /// У `abstractNum` нет определения нужного уровня: абзац без номера.
    LevelMissing,
    /// `ilvl` вне 0..8: приведён к допустимому.
    IlvlOutOfRange,
}

impl NumberingWarningCode {
    /// Код для `ImportWarning` (camelCase).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NumberFormatUnsupported => "numberFormatUnsupported",
            Self::NumberFallback => "numberFallback",
            Self::NumberingLimit => "numberingLimit",
            Self::NumStyleLinkCycle => "numStyleLinkCycle",
            Self::NumStyleLinkMissing => "numStyleLinkMissing",
            Self::NumberingDuplicate => "numberingDuplicate",
            Self::NumMissing => "numMissing",
            Self::LevelMissing => "levelMissing",
            Self::IlvlOutOfRange => "ilvlOutOfRange",
        }
    }
}

/// Предупреждение нумерации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberingWarning {
    /// Вид.
    pub code: NumberingWarningCode,
    /// Сколько случаев.
    pub count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fmt {
    Decimal,
    RomanUpper,
    RomanLower,
    RussianUpper,
    RussianLower,
    LatinUpper,
    LatinLower,
    Bullet,
    None,
}

#[derive(Debug, Clone, PartialEq)]
struct Lvl {
    start: u32,
    fmt: Fmt,
    text: String,
    is_lgl: bool,
    /// `w:lvlRestart`: `None` — по умолчанию (после любого вышестоящего уровня).
    restart: Option<u32>,
    suff: Suff,
    p_style: Option<String>,
    run_props: Option<RunProps>,
}

#[derive(Debug, Clone, Default)]
struct AbstractNum {
    levels: [Option<Lvl>; LEVELS],
    num_style_link: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct LvlOverride {
    start: Option<u32>,
    lvl: Option<Lvl>,
}

#[derive(Debug, Clone, Default)]
struct NumDef {
    abstract_id: i64,
    overrides: BTreeMap<usize, LvlOverride>,
}

impl NumDef {
    /// Есть ли у экземпляра `startOverride` — тогда у него свой счётчик.
    fn restarts(&self) -> bool {
        self.overrides.values().any(|o| o.start.is_some())
    }
}

/// Определения нумерации документа (`numbering.xml`).
#[derive(Debug, Clone, Default)]
pub struct Numbering {
    abstracts: BTreeMap<i64, AbstractNum>,
    nums: BTreeMap<u32, NumDef>,
    /// `abstractNumId` → `abstractNumId`, из которого берутся уровни (после `numStyleLink`).
    /// Нет записи — список без уровней (цикл).
    effective: BTreeMap<i64, i64>,
    warnings: Vec<NumberingWarning>,
}

#[derive(Default)]
struct ReadCnt {
    unsupported: u32,
    limit: u32,
    cycle: u32,
    link_missing: u32,
    duplicates: u32,
}

/// Читает `word/numbering.xml` (декодированный текст). `styles` — стили нумерации для
/// `numStyleLink`, `theme` — шрифты темы для `rPr` уровней.
///
/// # Errors
/// [`XmlError`] чтения; корень не `w:numbering` — `Malformed`.
pub fn read_numbering(
    xml: &str,
    styles: &ImportedStyles,
    theme: &ThemeFonts,
) -> Result<Numbering, XmlError> {
    let mut r = XmlReader::new(xml);
    match r.next_event()? {
        Some(XmlEvent::Start(e)) if e.is(W_NS, "numbering") => {}
        _ => return Err(XmlError::Malformed),
    }
    let mut out = Numbering::default();
    let mut cnt = ReadCnt::default();
    while let Some(ev) = r.next_event()? {
        let XmlEvent::Start(e) = ev else { continue };
        if e.is(W_NS, "abstractNum") {
            let id = int_attr(&e, "abstractNumId");
            let a = read_abstract(&mut r, theme, &mut cnt)?;
            if let Some(id) = id {
                if out.abstracts.len() >= MAX_ABSTRACT_NUMS {
                    cnt.limit += 1;
                } else {
                    put_first(&mut out.abstracts, id, a, &mut cnt.duplicates);
                }
            }
        } else if e.is(W_NS, "num") {
            let id = int_attr(&e, "numId").and_then(|v| u32::try_from(v).ok());
            let n = read_num(&mut r, theme, &mut cnt)?;
            if let (Some(id), Some(n)) = (id, n) {
                if out.nums.len() >= MAX_NUMS {
                    cnt.limit += 1;
                } else {
                    put_first(&mut out.nums, id, n, &mut cnt.duplicates);
                }
            }
        } else {
            skip_subtree(&mut r)?;
        }
    }
    out.resolve_links(styles, &mut cnt);
    use NumberingWarningCode as C;
    for (code, count) in [
        (C::NumberFormatUnsupported, cnt.unsupported),
        (C::NumberingLimit, cnt.limit),
        (C::NumStyleLinkCycle, cnt.cycle),
        (C::NumStyleLinkMissing, cnt.link_missing),
        (C::NumberingDuplicate, cnt.duplicates),
    ] {
        if count > 0 {
            out.warnings.push(NumberingWarning { code, count });
        }
    }
    Ok(out)
}

fn val(e: &Element) -> Option<&str> {
    e.attr(W_NS, "val").map(str::trim)
}

fn int_attr(e: &Element, local: &str) -> Option<i64> {
    e.attr(W_NS, local).and_then(|v| v.trim().parse().ok())
}

fn flag(e: &Element) -> bool {
    !matches!(val(e), Some("0" | "false" | "off"))
}

fn level_index(v: Option<i64>) -> Option<usize> {
    v.and_then(|v| usize::try_from(v).ok())
        .filter(|&v| v < LEVELS)
}

fn read_abstract(
    r: &mut XmlReader<'_>,
    theme: &ThemeFonts,
    cnt: &mut ReadCnt,
) -> Result<AbstractNum, XmlError> {
    let mut a = AbstractNum::default();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(a),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "lvl") {
                    let idx = level_index(int_attr(&e, "ilvl"));
                    let lvl = read_lvl(r, theme, cnt)?;
                    if let Some(i) = idx
                        && let Some(slot) = a.levels.get_mut(i)
                    {
                        if slot.is_some() {
                            cnt.duplicates += 1;
                        } else {
                            *slot = Some(lvl);
                        }
                    }
                } else if e.is(W_NS, "numStyleLink") {
                    a.num_style_link = val(&e).map(normalize_style_id).filter(|s| !s.is_empty());
                    skip_subtree(r)?;
                } else {
                    // `styleLink` — метка определяющего списка: сама по себе на номера не влияет.
                    skip_subtree(r)?;
                }
            }
        }
    }
}

fn read_num(
    r: &mut XmlReader<'_>,
    theme: &ThemeFonts,
    cnt: &mut ReadCnt,
) -> Result<Option<NumDef>, XmlError> {
    let mut abstract_id = None;
    let mut overrides = BTreeMap::new();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => break,
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "abstractNumId") {
                    abstract_id = int_attr(&e, "val");
                    skip_subtree(r)?;
                } else if e.is(W_NS, "lvlOverride") {
                    let idx = level_index(int_attr(&e, "ilvl"));
                    let o = read_override(r, theme, cnt)?;
                    if let Some(i) = idx {
                        put_first(&mut overrides, i, o, &mut cnt.duplicates);
                    }
                } else {
                    skip_subtree(r)?;
                }
            }
        }
    }
    Ok(abstract_id.map(|abstract_id| NumDef {
        abstract_id,
        overrides,
    }))
}

fn read_override(
    r: &mut XmlReader<'_>,
    theme: &ThemeFonts,
    cnt: &mut ReadCnt,
) -> Result<LvlOverride, XmlError> {
    let mut o = LvlOverride::default();
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(o),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "startOverride") {
                    o.start = int_attr(&e, "val").map(clamp_start);
                    skip_subtree(r)?;
                } else if e.is(W_NS, "lvl") {
                    o.lvl = Some(read_lvl(r, theme, cnt)?);
                } else {
                    skip_subtree(r)?;
                }
            }
        }
    }
}

fn clamp_start(v: i64) -> u32 {
    u32::try_from(v.clamp(0, i64::from(MAX_COUNTER))).unwrap_or(0)
}

/// Пространство имён разметки совместимости.
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
/// Расширения, которые мы понимаем в `mc:Choice/@Requires` (ADR-0008, `mc:AlternateContent`):
/// основное пространство `w` и `w14` (Word 2010; для нумерации это `numFmt custom`, который
/// отрисовывается как `decimal` с находкой `numberFormatUnsupported`).
const UNDERSTOOD_NS: [&str; 2] = [W_NS, "http://schemas.microsoft.com/office/word/2010/wordml"];

fn read_lvl(r: &mut XmlReader<'_>, theme: &ThemeFonts, cnt: &mut ReadCnt) -> Result<Lvl, XmlError> {
    let mut l = Lvl {
        start: 0,
        fmt: Fmt::Decimal,
        text: String::new(),
        is_lgl: false,
        restart: None,
        suff: Suff::Tab,
        p_style: None,
        run_props: None,
    };
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(l),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(MC_NS, "AlternateContent") {
                    read_alternate(r, &mut l, theme, cnt)?;
                } else {
                    lvl_child(r, &e, &mut l, theme, cnt)?;
                }
            }
        }
    }
}

/// `mc:AlternateContent` внутри `w:lvl`: первый `Choice`, все префиксы `Requires` которого
/// понятны, иначе `Fallback`; потомки выбранной ветки читаются как прямые потомки `w:lvl`.
fn read_alternate(
    r: &mut XmlReader<'_>,
    l: &mut Lvl,
    theme: &ThemeFonts,
    cnt: &mut ReadCnt,
) -> Result<(), XmlError> {
    let mut chosen = false;
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(()),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                let take = if chosen {
                    false
                } else if e.is(MC_NS, "Choice") {
                    let ok = e.attr("", "Requires").is_some_and(|req| {
                        let mut any = false;
                        let all = req.split_whitespace().all(|p| {
                            any = true;
                            r.lookup_prefix(p)
                                .is_some_and(|u| UNDERSTOOD_NS.contains(&u))
                        });
                        any && all
                    });
                    chosen = ok;
                    ok
                } else if e.is(MC_NS, "Fallback") {
                    chosen = true;
                    true
                } else {
                    false
                };
                if take {
                    loop {
                        match r.next_event()? {
                            None => return Err(XmlError::Malformed),
                            Some(XmlEvent::End) => break,
                            Some(XmlEvent::Text(_)) => {}
                            Some(XmlEvent::Start(c)) => lvl_child(r, &c, l, theme, cnt)?,
                        }
                    }
                } else {
                    skip_subtree(r)?;
                }
            }
        }
    }
}

/// Один потомок `w:lvl`; читает элемент до конца.
fn lvl_child(
    r: &mut XmlReader<'_>,
    e: &Element,
    l: &mut Lvl,
    theme: &ThemeFonts,
    cnt: &mut ReadCnt,
) -> Result<(), XmlError> {
    if e.is(W_NS, "rPr") {
        let p = read_rpr(r, theme)?;
        l.run_props = Some(p.props);
        return Ok(());
    }
    if e.is(W_NS, "start") {
        l.start = int_attr(e, "val").map_or(0, clamp_start);
    } else if e.is(W_NS, "numFmt") {
        l.fmt = match val(e) {
            Some("decimal") => Fmt::Decimal,
            Some("upperRoman") => Fmt::RomanUpper,
            Some("lowerRoman") => Fmt::RomanLower,
            Some("russianUpper") => Fmt::RussianUpper,
            Some("russianLower") => Fmt::RussianLower,
            Some("upperLetter") => Fmt::LatinUpper,
            Some("lowerLetter") => Fmt::LatinLower,
            Some("bullet") => Fmt::Bullet,
            Some("none") => Fmt::None,
            // `custom`, `decimalZero`, `ordinal` и прочие.
            _ => {
                cnt.unsupported += 1;
                Fmt::Decimal
            }
        };
    } else if e.is(W_NS, "lvlRestart") {
        l.restart = int_attr(e, "val").map(clamp_start);
    } else if e.is(W_NS, "isLgl") {
        l.is_lgl = flag(e);
    } else if e.is(W_NS, "suff") {
        l.suff = match val(e) {
            Some("space") => Suff::Space,
            Some("nothing") => Suff::Nothing,
            _ => Suff::Tab,
        };
    } else if e.is(W_NS, "lvlText") {
        l.text = e
            .attr(W_NS, "val")
            .map(|v| v.chars().take(MAX_LVL_TEXT).collect())
            .unwrap_or_default();
    } else if e.is(W_NS, "pStyle") {
        l.p_style = val(e).map(normalize_style_id).filter(|s| !s.is_empty());
    }
    skip_subtree(r)
}

impl Numbering {
    /// Предупреждения чтения.
    #[must_use]
    pub fn warnings(&self) -> &[NumberingWarning] {
        &self.warnings
    }

    /// Новый отрисовщик: счётчики с нуля, абзацы подаются в порядке документа.
    #[must_use]
    pub fn renderer(&self) -> NumberingRenderer<'_> {
        NumberingRenderer {
            numbering: self,
            rules: NumberingRules::default(),
            state: BTreeMap::new(),
            cnt: RenderCnt::default(),
        }
    }

    /// Есть ли `w:num` с таким номером.
    #[must_use]
    pub fn has_num(&self, num_id: u32) -> bool {
        self.nums.contains_key(&num_id)
    }

    /// Раскрывает `numStyleLink`: стиль нумерации → `numId` → `w:num` → `abstractNum`.
    fn resolve_links(&mut self, styles: &ImportedStyles, cnt: &mut ReadCnt) {
        let ids: Vec<i64> = self.abstracts.keys().copied().collect();
        for start in ids {
            let mut cur = start;
            let mut seen = BTreeSet::new();
            // 0 — найден список с уровнями; 1 — нет стиля/numId/abstractNum; 2 — цикл или длинная цепочка.
            let mut res = 2u8;
            for _ in 0..=MAX_LINK_HOPS {
                if !seen.insert(cur) {
                    break;
                }
                let Some(a) = self.abstracts.get(&cur) else {
                    res = 1;
                    break;
                };
                let link = a
                    .num_style_link
                    .as_ref()
                    .filter(|_| a.levels.iter().all(Option::is_none));
                let Some(link) = link else {
                    res = 0;
                    break;
                };
                let next = styles
                    .numbering_styles
                    .get(link)
                    .and_then(|s| s.num.as_ref())
                    .and_then(|n| n.num_id)
                    .and_then(|id| self.nums.get(&id))
                    .map(|n| n.abstract_id);
                match next {
                    Some(n) => cur = n,
                    None => {
                        res = 1;
                        break;
                    }
                }
            }
            match res {
                0 => {
                    self.effective.insert(start, cur);
                }
                1 => cnt.link_missing += 1,
                _ => cnt.cycle += 1,
            }
        }
    }

    fn levels_of(&self, abstract_id: i64) -> Option<(i64, &AbstractNum)> {
        let eff = *self.effective.get(&abstract_id)?;
        self.abstracts.get(&eff).map(|a| (eff, a))
    }
}

/// Откуда взят `numPr` абзаца.
#[derive(Debug, Clone, Copy, Default)]
pub struct ParagraphNum<'a> {
    /// `w:numPr` самого абзаца (приоритетнее стиля, поле за полем).
    pub direct: Option<&'a NumRef>,
    /// `w:numPr` стиля абзаца (с учётом `basedOn`).
    pub style: Option<&'a NumRef>,
    /// `w:styleId` стиля абзаца: уровень, привязанный к стилю (`w:lvl/w:pStyle`), если `ilvl` не задан.
    pub style_id: Option<&'a str>,
}

#[derive(Default)]
struct RenderCnt {
    fallback: u32,
    num_missing: u32,
    level_missing: u32,
    ilvl_range: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum StateKey {
    Abstract(i64),
    Num(u32),
}

/// Счётчики уровней списка: `None` — уровень ещё не начат (или перезапущен).
type Counters = [Option<u32>; LEVELS];

/// Отрисовщик номеров: подавать абзацы в порядке документа.
pub struct NumberingRenderer<'a> {
    numbering: &'a Numbering,
    rules: NumberingRules,
    state: BTreeMap<StateKey, Counters>,
    cnt: RenderCnt,
}

impl NumberingRenderer<'_> {
    /// Номер абзаца или `None`: нумерации нет, `numId = 0` (снятие), нет `w:num` или уровня.
    pub fn next(&mut self, p: ParagraphNum<'_>) -> Option<AutoNumber> {
        let num_id = p
            .direct
            .and_then(|n| n.num_id)
            .or_else(|| p.style.and_then(|n| n.num_id))?;
        if num_id == 0 {
            return None;
        }
        let numbering = self.numbering;
        let Some(def) = numbering.nums.get(&num_id) else {
            self.cnt.num_missing += 1;
            return None;
        };
        let Some((eff, abs)) = numbering.levels_of(def.abstract_id) else {
            self.cnt.level_missing += 1;
            return None;
        };
        let ilvl = self.pick_level(&p, abs, def);
        let level = def
            .overrides
            .get(&ilvl)
            .and_then(|o| o.lvl.as_ref())
            .or_else(|| abs.levels.get(ilvl).and_then(Option::as_ref));
        if level.is_none() {
            self.cnt.level_missing += 1;
            return None;
        }

        let key = if def.restarts() {
            StateKey::Num(num_id)
        } else {
            StateKey::Abstract(eff)
        };
        let counters = self.state.entry(key).or_insert([None; LEVELS]);
        let lvl_at = |i: usize| -> Option<&Lvl> {
            def.overrides
                .get(&i)
                .and_then(|o| o.lvl.as_ref())
                .or_else(|| abs.levels.get(i).and_then(Option::as_ref))
        };
        let start_at = |i: usize| -> u32 {
            def.overrides
                .get(&i)
                .and_then(|o| o.start)
                .or_else(|| lvl_at(i).map(|l| l.start))
                // Уровень не определён (в `%n` на него) — считается цифрами со значением 1; у
                // определённого уровня `start` по умолчанию 0 (ECMA-376), см. `read_lvl`.
                .unwrap_or(1)
        };

        // Шаг счётчика текущего уровня.
        let cur = match counters.get(ilvl).copied().flatten() {
            Some(c) => c.saturating_add(1).min(MAX_COUNTER),
            None => start_at(ilvl),
        };
        if let Some(c) = counters.get_mut(ilvl) {
            *c = Some(cur);
        }
        // Перезапуск нижних уровней: lvlRestart = 0 — не сбрасывать; k — сбрасывать, если
        // текущий уровень (с 1) не глубже k.
        for m in (ilvl + 1)..LEVELS {
            let keep = match lvl_at(m).and_then(|l| l.restart) {
                Some(0) => true,
                Some(k) => usize::try_from(k).is_ok_and(|k| ilvl >= k),
                None => false,
            };
            if !keep && let Some(c) = counters.get_mut(m) {
                *c = None;
            }
        }
        let level = lvl_at(ilvl)?;
        let mut values = [0u32; LEVELS];
        let mut fmts = [Fmt::Decimal; LEVELS];
        for j in 0..LEVELS {
            if let Some(v) = values.get_mut(j) {
                *v = counters
                    .get(j)
                    .copied()
                    .flatten()
                    .unwrap_or_else(|| start_at(j));
            }
            if let Some(f) = fmts.get_mut(j) {
                *f = lvl_at(j).map_or(Fmt::Decimal, |l| l.fmt);
            }
        }
        let label = self.render_label(level, &values, &fmts);
        Some(AutoNumber {
            label,
            num_id,
            ilvl: u8::try_from(ilvl).unwrap_or(0),
            suff: level.suff,
            run_props: level.run_props.clone(),
        })
    }

    /// Уровень абзаца: `ilvl` абзаца; иначе уровень, привязанный к стилю; иначе `ilvl` стиля; иначе 0.
    fn pick_level(&mut self, p: &ParagraphNum<'_>, abs: &AbstractNum, def: &NumDef) -> usize {
        let raw = p.direct.and_then(|n| n.ilvl).map(usize::from).or_else(|| {
            let by_style = p.style_id.map(normalize_style_id).and_then(|sid| {
                (0..LEVELS).find(|&i| {
                    let l = def
                        .overrides
                        .get(&i)
                        .and_then(|o| o.lvl.as_ref())
                        .or_else(|| abs.levels.get(i).and_then(Option::as_ref));
                    l.is_some_and(|l| l.p_style.as_deref() == Some(sid.as_str()))
                })
            });
            by_style.or_else(|| p.style.and_then(|n| n.ilvl).map(usize::from))
        });
        match raw {
            None => 0,
            Some(i) if i < LEVELS => i,
            Some(_) => {
                self.cnt.ilvl_range += 1;
                LEVELS - 1
            }
        }
    }

    fn render_label(
        &mut self,
        level: &Lvl,
        values: &[u32; LEVELS],
        fmts: &[Fmt; LEVELS],
    ) -> String {
        if level.fmt == Fmt::Bullet {
            return level.text.clone();
        }
        let mut out = String::new();
        let mut chars = level.text.chars().peekable();
        while let Some(c) = chars.next() {
            let digit = if c == '%' {
                chars
                    .peek()
                    .and_then(|d| d.to_digit(10))
                    .filter(|d| (1..=9).contains(d))
            } else {
                None
            };
            let Some(d) = digit else {
                out.push(c);
                continue;
            };
            chars.next();
            let j = usize::try_from(d - 1).unwrap_or(0);
            let n = values.get(j).copied().unwrap_or(0);
            let fmt = if level.is_lgl {
                Fmt::Decimal
            } else {
                fmts.get(j).copied().unwrap_or(Fmt::Decimal)
            };
            out.push_str(&self.format_value(fmt, n));
        }
        out
    }

    fn format_value(&mut self, fmt: Fmt, n: u32) -> String {
        let r = match fmt {
            Fmt::None | Fmt::Bullet => return String::new(),
            // Ноль и «десятичные» — всегда цифрой.
            _ if n == 0 => return "0".to_owned(),
            Fmt::Decimal => return n.to_string(),
            Fmt::RomanUpper => format_roman(n, true),
            Fmt::RomanLower => format_roman(n, false),
            Fmt::RussianUpper => format_russian(n, true, self.rules),
            Fmt::RussianLower => format_russian(n, false, self.rules),
            Fmt::LatinUpper => format_latin(n, true),
            Fmt::LatinLower => format_latin(n, false),
        };
        r.unwrap_or_else(|_| {
            self.cnt.fallback += 1;
            n.to_string()
        })
    }

    /// Предупреждения отрисовки (накопленные к этому моменту).
    #[must_use]
    pub fn warnings(&self) -> Vec<NumberingWarning> {
        use NumberingWarningCode as C;
        [
            (C::NumberFallback, self.cnt.fallback),
            (C::NumMissing, self.cnt.num_missing),
            (C::LevelMissing, self.cnt.level_missing),
            (C::IlvlOutOfRange, self.cnt.ilvl_range),
        ]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(code, count)| NumberingWarning { code, count })
        .collect()
    }
}

/// Вставляет, если ключа ещё нет; иначе первый остаётся, повтор считается.
fn put_first<K: Ord, V>(m: &mut BTreeMap<K, V>, k: K, v: V, dups: &mut u32) {
    match m.entry(k) {
        std::collections::btree_map::Entry::Vacant(e) => {
            e.insert(v);
        }
        std::collections::btree_map::Entry::Occupied(_) => *dups += 1,
    }
}
