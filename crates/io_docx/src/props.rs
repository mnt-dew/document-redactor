//! Прямое форматирование `w:pPr` / `w:rPr` → `ParagraphProps` / `RunProps` (S1-11, IO-1, ED-2).
//!
//! Одни и те же сопоставления используют `styles.xml` (здесь) и `document.xml` (S1-13), экспорт
//! (S1-20) пишет обратно по тем же таблицам. Единицы — как в модели (ADR-0006 п. 6): длины в
//! EMU (1 твип = 635 EMU), кегль в полупунктах, интервал `auto` — в 240-х долях строки.
//! Значения приводятся к допустимым для `validate()`; каждый случай считается в
//! [`PropsReport`] (вызывающий превращает счётчики в предупреждения). Имена шрифтов — как в
//! документе (ADR-0002 п. 4), только NFC и без управляющих символов.
//!
//! Переключатели (`b`, `i`, `strike`, `vanish`) читаются как есть, без правил §17.7.3
//! ECMA-376 (ADR-0008, «Уточнения S1-11»).

use rdk_model::{
    Emu, Highlight, LineRule, LineSpacing, MAX_PAGE_SIDE, Margins, Orientation, PageSetup,
    ParagraphProps, RunProps, SectionBreak, TextAlign, Underline, VertAlign,
};
use unicode_normalization::UnicodeNormalization;

use crate::error::XmlError;
use crate::xml::{Element, XmlEvent, XmlReader};

/// Пространство имён WordprocessingML (Transitional).
pub const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// Пространство имён отношений (`r:id`).
pub const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// EMU в одном твипе (1/20 пункта): 12 700 EMU в пункте.
const EMU_PER_TWIP: i64 = 635;
/// Наибольший межстрочный интервал `auto` (как `validate::MAX_LINE_AUTO`).
const MAX_LINE_AUTO: i32 = 2400;
/// Наибольший кегль, полупункты.
const MAX_SIZE: u16 = 3276;

/// Шрифты темы документа (`theme1.xml`, `a:fontScheme`, `a:latin`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThemeFonts {
    /// Шрифт заголовков (`majorFont`).
    pub major: Option<String>,
    /// Шрифт основного текста (`minorFont`).
    pub minor: Option<String>,
}

const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// Читает шрифты темы из `word/theme/theme1.xml`. Часть ищется только по связи
/// `/relationships/theme` от основной части; ошибка чтения означает «темы нет»
/// (`ThemeFonts::default()` и предупреждение), а не провал импорта.
///
/// # Errors
/// [`XmlError`] чтения; корень не `a:theme` — `Malformed`.
pub fn read_theme_fonts(xml: &str) -> Result<ThemeFonts, XmlError> {
    let mut r = XmlReader::new(xml);
    match r.next_event()? {
        Some(XmlEvent::Start(e)) if e.is(A_NS, "theme") => {}
        _ => return Err(XmlError::Malformed),
    }
    let mut out = ThemeFonts::default();
    // Путь локальных имён открытых элементов.
    let mut path: Vec<(bool, String)> = vec![(true, "theme".to_owned())];
    while let Some(ev) = r.next_event()? {
        match ev {
            XmlEvent::Start(e) => {
                if e.is(A_NS, "latin") && path.len() >= 2 {
                    let face = e
                        .attr("", "typeface")
                        .map(clean_font)
                        .filter(|f| !f.is_empty());
                    let n = path.len();
                    let (in_a, parent) = (&path[n - 1], &path[n - 2]);
                    if parent.0 && parent.1 == "fontScheme" && in_a.0 {
                        match in_a.1.as_str() {
                            "majorFont" => out.major = out.major.take().or(face),
                            "minorFont" => out.minor = out.minor.take().or(face),
                            _ => {}
                        }
                    }
                }
                path.push((&*e.name.ns == A_NS, e.name.local));
            }
            XmlEvent::End => {
                path.pop();
            }
            XmlEvent::Text(_) => {}
        }
    }
    Ok(out)
}

/// Ссылка на нумерацию в `w:numPr` (разбирает S1-12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NumRef {
    /// `w:numId`.
    pub num_id: Option<u32>,
    /// `w:ilvl`.
    pub ilvl: Option<u8>,
}

/// Счётчики случаев при разборе свойств.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PropsReport {
    /// Значения, приведённые к допустимым.
    pub clamped: u32,
    /// Значения не в твипах/числах (например, Strict «12pt»): свойство пропущено.
    pub bad_values: u32,
    /// Ссылки на шрифт темы, когда темы нет.
    pub theme_missing: u32,
    /// Форматирование, которого нет в модели (`caps`, `smallCaps`).
    pub dropped: u32,
}

impl PropsReport {
    /// Прибавляет счётчики другого отчёта.
    pub fn add(&mut self, o: &PropsReport) {
        self.clamped += o.clamped;
        self.bad_values += o.bad_values;
        self.theme_missing += o.theme_missing;
        self.dropped += o.dropped;
    }
}

/// Параметры `w:sectPr` как в файле (твипы, до приведения к `PageSetup`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedSect {
    /// `w:pgSz/@w:w`.
    pub width: Option<i64>,
    /// `w:pgSz/@w:h`.
    pub height: Option<i64>,
    /// `w:pgSz/@w:orient="landscape"`.
    pub landscape: bool,
    /// `w:pgMar/@w:top`.
    pub top: Option<i64>,
    /// `w:pgMar/@w:right`.
    pub right: Option<i64>,
    /// `w:pgMar/@w:bottom`.
    pub bottom: Option<i64>,
    /// `w:pgMar/@w:left`.
    pub left: Option<i64>,
    /// `w:pgMar/@w:header`.
    pub header: Option<i64>,
    /// `w:pgMar/@w:footer`.
    pub footer: Option<i64>,
    /// `w:titlePg`.
    pub title_page: bool,
    /// `w:type`.
    pub break_kind: SectionBreak,
    /// Ссылки на колонтитулы: `r:id` по видам, порядок [`HF_KINDS`] (верхние — 0..3, нижние —
    /// 3..6): `default`, `first`, `even`.
    pub hf: [Option<String>; 6],
    /// `w:sectPrChange` (S1-14).
    pub tracked: u32,
    /// Прежние параметры из `w:sectPrChange/w:sectPr` (откат при отклонении).
    pub old: Option<Box<ParsedSect>>,
    /// Разбор: сейчас внутри `sectPrChange`.
    pub(crate) in_change: bool,
    /// Нечисловые значения (пропущены).
    pub report: PropsReport,
}

/// Виды колонтитулов в [`ParsedSect::hf`].
pub const HF_KINDS: [&str; 3] = ["default", "first", "even"];

impl ParsedSect {
    /// Разбор потомка `w:sectPr`: `depth` — 1 для прямого потомка.
    pub(crate) fn event(&mut self, depth: usize, e: &Element) {
        if depth == 1 {
            self.in_change = e.is(W_NS, "sectPrChange");
            if self.in_change {
                self.tracked += 1;
            } else {
                sect_child(e, self);
            }
        } else if self.in_change {
            if depth == 2 {
                if e.is(W_NS, "sectPr") {
                    self.old.get_or_insert_with(Box::default);
                }
            } else if depth == 3
                && let Some(o) = self.old.as_mut()
            {
                sect_child(e, o);
            }
        }
    }

    /// Параметры до исправления (отклонение `sectPrChange`): страница, `titlePg` и тип разрыва
    /// — прежние, ссылки на колонтитулы — текущие.
    #[must_use]
    pub fn reverted(self) -> Self {
        match self.old {
            Some(old) => {
                let mut o = *old;
                o.hf = self.hf;
                o.report.add(&self.report);
                o.tracked = self.tracked;
                o
            }
            None => self,
        }
    }

    /// Приводит значения к `PageSetup`, допустимому для `validate()`: чего нет в файле — берётся
    /// из `base`; отрицательные поля (Word читает их как «точно») — по модулю; значения
    /// вне допустимых пределов приводятся (`report.clamped`); если страница всё равно
    /// недопустима (поля не оставляют места) — `base` целиком и `clamped`.
    #[must_use]
    pub fn page(&self, base: &PageSetup, report: &mut PropsReport) -> PageSetup {
        let mut rep = PropsReport::default();
        let mut pick = |v: Option<i64>, lo: Emu, hi: Emu, dflt: Emu| -> Emu {
            v.map_or(dflt, |t| len(t.saturating_abs(), lo, hi, &mut rep))
        };
        let mut page = PageSetup {
            width: pick(self.width, 1, MAX_PAGE_SIDE, base.width),
            height: pick(self.height, 1, MAX_PAGE_SIDE, base.height),
            orientation: if self.landscape {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            },
            margins: Margins {
                top: pick(self.top, 0, MAX_PAGE_SIDE, base.margins.top),
                right: pick(self.right, 0, MAX_PAGE_SIDE, base.margins.right),
                bottom: pick(self.bottom, 0, MAX_PAGE_SIDE, base.margins.bottom),
                left: pick(self.left, 0, MAX_PAGE_SIDE, base.margins.left),
            },
            header_distance: pick(self.header, 0, MAX_PAGE_SIDE, base.header_distance),
            footer_distance: pick(self.footer, 0, MAX_PAGE_SIDE, base.footer_distance),
        };
        if page.width > page.height && !self.landscape {
            page.orientation = Orientation::Landscape;
        }
        report.add(&rep);
        report.bad_values += self.report.bad_values;
        if page.is_valid() {
            page
        } else {
            report.clamped += 1;
            *base
        }
    }
}

fn sect_child(e: &Element, out: &mut ParsedSect) {
    let rep = &mut out.report;
    if e.is(W_NS, "pgSz") {
        out.width = int(e.attr(W_NS, "w"), rep);
        out.height = int(e.attr(W_NS, "h"), rep);
        out.landscape = e.attr(W_NS, "orient").map(str::trim) == Some("landscape");
    } else if e.is(W_NS, "pgMar") {
        out.top = int(e.attr(W_NS, "top"), rep);
        out.right = int(e.attr(W_NS, "right"), rep);
        out.bottom = int(e.attr(W_NS, "bottom"), rep);
        out.left = int(e.attr(W_NS, "left"), rep);
        out.header = int(e.attr(W_NS, "header"), rep);
        out.footer = int(e.attr(W_NS, "footer"), rep);
    } else if e.is(W_NS, "headerReference") || e.is(W_NS, "footerReference") {
        let base = if e.is(W_NS, "footerReference") { 3 } else { 0 };
        if let (Some(t), Some(id)) = (e.attr(W_NS, "type"), e.attr(R_NS, "id"))
            && let Some(k) = HF_KINDS.iter().position(|k| *k == t.trim())
            && let Some(slot) = out.hf.get_mut(base + k)
        {
            *slot = Some(id.trim().to_owned());
        }
    } else if e.is(W_NS, "titlePg") {
        out.title_page = toggle(e);
    } else if e.is(W_NS, "type") {
        out.break_kind = match val(e) {
            Some("continuous") => SectionBreak::Continuous,
            Some("evenPage") => SectionBreak::EvenPage,
            Some("oddPage") => SectionBreak::OddPage,
            Some("nextColumn") => SectionBreak::NextColumn,
            _ => SectionBreak::NextPage,
        };
    }
}

/// Разбирает `w:sectPr` (после `Start(sectPr)`): размер, поля и расстояния до колонтитулов,
/// `titlePg`, тип разрыва. Ссылки на колонтитулы читает S1-14.
///
/// # Errors
/// [`XmlError`] чтения.
pub fn read_sect_pr(reader: &mut XmlReader<'_>) -> Result<ParsedSect, XmlError> {
    let mut out = ParsedSect::default();
    walk(reader, |depth, e| out.event(depth, e))?;
    Ok(out)
}

/// Результат разбора `w:pPr`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedPPr {
    /// Свойства абзаца.
    pub props: ParagraphProps,
    /// `w:pStyle` — `w:styleId` стиля абзаца.
    pub style: Option<String>,
    /// `w:numPr`, если есть.
    pub num: Option<NumRef>,
    /// `w:outlineLvl`: уровень структуры 0..=8; 9 — «основной текст» (S1-15); `None` — не задан.
    pub outline_level: Option<u8>,
    /// `w:sectPr` в `w:pPr`: абзац — последний в разделе.
    pub section: Option<ParsedSect>,
    /// Исправления в свойствах: пометки в `w:rPr` метки абзаца (`ins`/`del`/`moveFrom`/`moveTo`) и
    /// `w:pPrChange`, `rPrChange` метки и `sectPrChange`; применяются при принятии или отклонении
    /// (S1-14).
    pub tracked: u32,
    /// Метка абзаца вставлена (`rPr/ins`, `rPr/moveTo`): при отклонении абзац сливается со
    /// следующим.
    pub mark_ins: bool,
    /// Метка абзаца удалена (`rPr/del`, `rPr/moveFrom`): при принятии абзац сливается со
    /// следующим.
    pub mark_del: bool,
    /// Прежние свойства из `w:pPrChange/w:pPr` (откат при отклонении).
    pub old: Option<Box<ParsedPPr>>,
    /// Что пришлось исправить или пропустить.
    pub report: PropsReport,
}

/// Результат разбора `w:rPr`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedRPr {
    /// Свойства текста.
    pub props: RunProps,
    /// `w:rStyle` — `w:styleId` стиля символа.
    pub style: Option<String>,
    /// Пометки исправлений в `w:rPr` (`ins`/`del`/`moveFrom`/`moveTo`/`rPrChange`).
    pub tracked: u32,
    /// Прежние свойства из `w:rPrChange/w:rPr` (откат при отклонении, S1-14).
    pub old: Option<Box<ParsedRPr>>,
    /// Что пришлось исправить или пропустить.
    pub report: PropsReport,
}

/// Булево значение переключателя OOXML (`w:b`, `w:keepNext`): без `w:val` — истина.
pub(crate) fn toggle(e: &Element) -> bool {
    !matches!(
        e.attr(W_NS, "val").map(str::trim),
        Some("0" | "false" | "off")
    )
}

pub(crate) fn val(e: &Element) -> Option<&str> {
    e.attr(W_NS, "val").map(str::trim)
}

/// Целое из атрибута; присутствующее, но не целое (Strict «12pt») считается в `bad_values`.
pub(crate) fn int(s: Option<&str>, rep: &mut PropsReport) -> Option<i64> {
    let s = s?;
    let v = s.trim().parse::<i64>().ok();
    if v.is_none() {
        rep.bad_values += 1;
    }
    v
}

/// Твипы → EMU с приведением к `lo..=hi`.
pub(crate) fn len(twips: i64, lo: Emu, hi: Emu, rep: &mut PropsReport) -> Emu {
    let emu = twips.saturating_mul(EMU_PER_TWIP);
    let c = emu.clamp(i64::from(lo), i64::from(hi));
    if c != emu {
        rep.clamped += 1;
    }
    // `c` в пределах `lo..=hi`, то есть в i32.
    i32::try_from(c).unwrap_or(0)
}

/// Читает содержимое `pPr`/`rPr` (после `Start` самого элемента) до его конца; на каждый
/// потомок вызывает `f(глубина, элемент)`; глубина прямого потомка — 1.
fn walk(reader: &mut XmlReader<'_>, mut f: impl FnMut(usize, &Element)) -> Result<(), XmlError> {
    let mut depth = 0usize;
    loop {
        match reader.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::Start(e)) => {
                depth += 1;
                f(depth, &e);
            }
            Some(XmlEvent::End) => {
                if depth == 0 {
                    return Ok(());
                }
                depth -= 1;
            }
            Some(XmlEvent::Text(_)) => {}
        }
    }
}

/// Пропускает поддерево (после `Start` элемента) до его конца.
///
/// # Errors
/// [`XmlError`] чтения.
pub fn skip_subtree(reader: &mut XmlReader<'_>) -> Result<(), XmlError> {
    walk(reader, |_, _| {})
}

/// Разбирает `w:pPr`; вызывать сразу после `Start(pPr)`, читает до его `End`.
///
/// # Errors
/// [`XmlError`] чтения.
pub fn read_ppr(reader: &mut XmlReader<'_>) -> Result<ParsedPPr, XmlError> {
    let mut out = ParsedPPr::default();
    // Прежние свойства из `w:pPrChange/w:pPr` (откат при отклонении исправления).
    let mut old = ParsedPPr::default();
    let mut have_old = false;
    let mut in_num = false;
    let mut in_sect = false;
    let mut in_rpr = false;
    let mut in_change = false;
    let mut in_old_num = false;
    walk(reader, |depth, e| {
        if depth == 1 {
            in_rpr = e.is(W_NS, "rPr");
            in_change = e.is(W_NS, "pPrChange");
            if in_change {
                out.tracked += 1;
            }
            in_num = e.is(W_NS, "numPr");
            in_sect = e.is(W_NS, "sectPr");
            if in_num {
                out.num.get_or_insert_with(NumRef::default);
            }
            if in_sect {
                out.section.get_or_insert_with(ParsedSect::default);
            }
            ppr_child(e, &mut out);
        } else if in_change {
            if depth == 2 {
                have_old |= e.is(W_NS, "pPr");
                in_old_num = false;
            } else if depth == 3 {
                in_old_num = e.is(W_NS, "numPr");
                if in_old_num {
                    old.num.get_or_insert_with(NumRef::default);
                }
                ppr_child(e, &mut old);
            } else if depth == 4
                && in_old_num
                && let Some(n) = old.num.as_mut()
            {
                num_child(e, n, &mut old.report);
            }
        } else if depth == 2 && in_rpr {
            if is_tracked_mark(e) {
                out.tracked += 1;
                if e.is(W_NS, "ins") || e.is(W_NS, "moveTo") {
                    out.mark_ins = true;
                } else {
                    out.mark_del = true;
                }
            } else if e.is(W_NS, "rPrChange") {
                out.tracked += 1;
            }
        } else if in_sect && let Some(s) = out.section.as_mut() {
            s.event(depth - 1, e);
        } else if depth == 2
            && in_num
            && let Some(n) = out.num.as_mut()
        {
            num_child(e, n, &mut out.report);
        }
    })?;
    if have_old {
        out.report.add(&old.report);
        out.old = Some(Box::new(old));
    }
    if let Some(s) = out.section.as_ref() {
        out.tracked += s.tracked;
    }
    Ok(out)
}

fn num_child(e: &Element, n: &mut NumRef, report: &mut PropsReport) {
    if e.is(W_NS, "ilvl") {
        // Отрицательный и > 255 приводятся к 255: отрисовщик ограничит до 8 (`ilvlOutOfRange`).
        n.ilvl = int(val(e), report).map(|v| u8::try_from(v).unwrap_or(u8::MAX));
    } else if e.is(W_NS, "numId") {
        n.num_id = int(val(e), report).and_then(|v| u32::try_from(v).ok());
    }
}
fn ppr_child(e: &Element, out: &mut ParsedPPr) {
    let p = &mut out.props;
    let c = &mut out.report;
    if e.is(W_NS, "pStyle") {
        out.style = val(e).map(str::to_owned);
    } else if e.is(W_NS, "outlineLvl") {
        out.outline_level = int(val(e), c)
            .and_then(|v| u8::try_from(v).ok())
            .filter(|v| *v <= 9);
    } else if e.is(W_NS, "jc") {
        // ECMA-376 17.18.44: left/start, right/end, center, both/distribute и др. (по ширине).
        p.align = match val(e) {
            Some("left" | "start") => Some(TextAlign::Left),
            Some("right" | "end") => Some(TextAlign::Right),
            Some("center") => Some(TextAlign::Center),
            Some(
                "both" | "distribute" | "mediumKashida" | "highKashida" | "lowKashida"
                | "thaiDistribute",
            ) => Some(TextAlign::Justify),
            _ => p.align,
        };
    } else if e.is(W_NS, "ind") {
        let abs = |v: i64, c: &mut PropsReport| len(v, -MAX_PAGE_SIDE, MAX_PAGE_SIDE, c);
        if let Some(v) = int(e.attr(W_NS, "left").or_else(|| e.attr(W_NS, "start")), c) {
            p.indent_left = Some(abs(v, c));
        }
        if let Some(v) = int(e.attr(W_NS, "right").or_else(|| e.attr(W_NS, "end")), c) {
            p.indent_right = Some(abs(v, c));
        }
        // `hanging` перекрывает `firstLine` (17.3.1.12): выступ — отрицательный первый отступ.
        if let Some(v) = int(e.attr(W_NS, "hanging"), c) {
            p.first_line = Some(abs(v.saturating_neg(), c));
        } else if let Some(v) = int(e.attr(W_NS, "firstLine"), c) {
            p.first_line = Some(abs(v, c));
        }
    } else if e.is(W_NS, "spacing") {
        if let Some(v) = int(e.attr(W_NS, "before"), c) {
            p.space_before = Some(len(v, 0, MAX_PAGE_SIDE, c));
        }
        if let Some(v) = int(e.attr(W_NS, "after"), c) {
            p.space_after = Some(len(v, 0, MAX_PAGE_SIDE, c));
        }
        if let Some(v) = int(e.attr(W_NS, "line"), c) {
            p.line_spacing = Some(line_spacing(v, e.attr(W_NS, "lineRule"), c));
        }
    } else if e.is(W_NS, "keepNext") {
        p.keep_next = Some(toggle(e));
    } else if e.is(W_NS, "keepLines") {
        p.keep_lines = Some(toggle(e));
    } else if e.is(W_NS, "pageBreakBefore") {
        p.page_break_before = Some(toggle(e));
    } else if e.is(W_NS, "widowControl") {
        p.widow_control = Some(toggle(e));
    }
}

/// `w:spacing/@w:line`: `auto` — 240-е доли строки, `exact`/`atLeast` — твипы. Нулевой и
/// отрицательный интервал (для `atLeast = 0` Word даёт одинарный) заменяется одинарным.
fn line_spacing(v: i64, rule: Option<&str>, rep: &mut PropsReport) -> LineSpacing {
    let (rule, exact) = match rule.map(str::trim) {
        Some("exact") => (LineRule::Exact, true),
        Some("atLeast") => (LineRule::AtLeast, true),
        _ => (LineRule::Auto, false),
    };
    if v <= 0 {
        rep.clamped += 1;
        return LineSpacing::SINGLE;
    }
    if exact {
        LineSpacing {
            rule,
            value: len(v, 1, MAX_PAGE_SIDE, rep),
        }
    } else {
        let c = v.min(i64::from(MAX_LINE_AUTO));
        if c != v {
            rep.clamped += 1;
        }
        LineSpacing {
            rule,
            value: i32::try_from(c).unwrap_or(MAX_LINE_AUTO),
        }
    }
}

/// Разбирает `w:rPr`; вызывать сразу после `Start(rPr)`, читает до его `End`. `theme` —
/// шрифты темы для `w:rFonts/@w:*Theme`.
///
/// # Errors
/// [`XmlError`] чтения.
pub fn read_rpr(reader: &mut XmlReader<'_>, theme: &ThemeFonts) -> Result<ParsedRPr, XmlError> {
    let mut out = ParsedRPr::default();
    let mut old = ParsedRPr::default();
    let mut have_old = false;
    let mut in_change = false;
    walk(reader, |depth, e| {
        if depth == 1 {
            in_change = e.is(W_NS, "rPrChange");
            rpr_child(e, theme, &mut out);
        } else if in_change {
            if depth == 2 {
                have_old |= e.is(W_NS, "rPr");
            } else if depth == 3 {
                rpr_child(e, theme, &mut old);
            }
        }
    })?;
    if have_old {
        out.report.add(&old.report);
        old.tracked = 0;
        out.old = Some(Box::new(old));
    }
    Ok(out)
}

/// Шрифт слота `rFonts`: тема главнее явного имени (17.3.2.26). `None` — слот не задан.
fn font_slot(
    e: &Element,
    explicit: &str,
    themed: &str,
    theme: &ThemeFonts,
    rep: &mut PropsReport,
) -> Option<String> {
    if let Some(t) = e.attr(W_NS, themed) {
        let face = if t.starts_with("major") {
            theme.major.as_ref()
        } else if t.starts_with("minor") {
            theme.minor.as_ref()
        } else {
            None
        };
        if let Some(f) = face {
            return Some(f.clone());
        }
        // Тема не раскрылась: берём явное имя того же слота.
        rep.theme_missing += 1;
    }
    e.attr(W_NS, explicit)
        .map(clean_font)
        .filter(|n| !n.is_empty())
}

fn rpr_child(e: &Element, theme: &ThemeFonts, out: &mut ParsedRPr) {
    if is_tracked_mark(e) || e.is(W_NS, "rPrChange") {
        out.tracked += 1;
    }
    let r = &mut out.props;
    let rep = &mut out.report;
    if e.is(W_NS, "rStyle") {
        out.style = val(e).map(str::to_owned);
    } else if e.is(W_NS, "rFonts") {
        // Имя как в документе (ADR-0002 п. 4): слот hAnsi, затем ascii; `cs` и `eastAsia`
        // (другие письменности) игнорируются.
        let (mut a, mut b) = (PropsReport::default(), PropsReport::default());
        let name = font_slot(e, "hAnsi", "hAnsiTheme", theme, &mut a)
            .or_else(|| font_slot(e, "ascii", "asciiTheme", theme, &mut b));
        rep.theme_missing += a.theme_missing.max(b.theme_missing);
        if name.is_some() {
            r.font = name;
        }
    } else if e.is(W_NS, "b") {
        r.bold = Some(toggle(e));
    } else if e.is(W_NS, "i") {
        r.italic = Some(toggle(e));
    } else if e.is(W_NS, "strike") {
        // `strike` и `dstrike` в модели — одно свойство; ложное значение не сбрасывает истинное.
        if toggle(e) {
            r.strike = Some(true);
        } else if r.strike.is_none() {
            r.strike = Some(false);
        }
    } else if e.is(W_NS, "dstrike") {
        if toggle(e) {
            r.strike = Some(true);
        }
    } else if e.is(W_NS, "caps") || e.is(W_NS, "smallCaps") {
        // Нет в модели (ADR-0008, «Уточнения S1-11»).
        if toggle(e) {
            rep.dropped += 1;
        }
    } else if e.is(W_NS, "u") {
        r.underline = match val(e) {
            Some("none") => Some(Underline::None),
            Some("single") => Some(Underline::Single),
            Some("double") => Some(Underline::Double),
            Some("thick") => Some(Underline::Thick),
            Some("dotted" | "dottedHeavy") => Some(Underline::Dotted),
            Some(
                "dash" | "dashedHeavy" | "dashLong" | "dashLongHeavy" | "dotDash" | "dashDotHeavy"
                | "dotDotDash" | "dashDotDotHeavy",
            ) => Some(Underline::Dashed),
            Some("wave" | "wavyHeavy" | "wavyDouble") => Some(Underline::Wave),
            Some("words") => Some(Underline::Words),
            // `w:u` без `w:val` — одинарное.
            None => Some(Underline::Single),
            Some(_) => r.underline,
        };
    } else if e.is(W_NS, "vertAlign") {
        r.vert_align = match val(e) {
            Some("superscript") => Some(VertAlign::Superscript),
            Some("subscript") => Some(VertAlign::Subscript),
            Some("baseline") => Some(VertAlign::Baseline),
            _ => r.vert_align,
        };
    } else if e.is(W_NS, "sz") {
        if let Some(v) = int(val(e), rep) {
            let c = v.clamp(1, i64::from(MAX_SIZE));
            if c != v {
                rep.clamped += 1;
            }
            r.size = u16::try_from(c).ok();
        }
    } else if e.is(W_NS, "color") {
        // «auto» модель выразить не может (цвет — `RRGGBB`): не задаёт цвет (ADR-0008).
        r.color = match val(e) {
            Some("auto") => None,
            Some(c) if is_hex6(c) => Some(c.to_ascii_uppercase()),
            _ => r.color.clone(),
        };
    } else if e.is(W_NS, "highlight") {
        r.highlight = val(e).and_then(highlight);
    } else if e.is(W_NS, "vanish") || e.is(W_NS, "specVanish") {
        // ADR-0008: скрытый текст → марка `hidden` (находка `hiddenText` — при разборе содержимого).
        r.hidden = Some(toggle(e) || r.hidden == Some(true));
    }
}

fn is_hex6(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Строка из документа: управляющие символы → пробел, повторные пробелы схлопнуты, NFC.
#[must_use]
pub fn clean_text(s: &str) -> String {
    let spaced: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .nfc()
        .collect()
}

fn clean_font(s: &str) -> String {
    clean_text(s)
}

fn highlight(s: &str) -> Option<Highlight> {
    Some(match s {
        "none" => Highlight::None,
        "black" => Highlight::Black,
        "blue" => Highlight::Blue,
        "cyan" => Highlight::Cyan,
        "green" => Highlight::Green,
        "magenta" => Highlight::Magenta,
        "red" => Highlight::Red,
        "yellow" => Highlight::Yellow,
        "white" => Highlight::White,
        "darkBlue" => Highlight::DarkBlue,
        "darkCyan" => Highlight::DarkCyan,
        "darkGreen" => Highlight::DarkGreen,
        "darkMagenta" => Highlight::DarkMagenta,
        "darkRed" => Highlight::DarkRed,
        "darkYellow" => Highlight::DarkYellow,
        "darkGray" => Highlight::DarkGray,
        "lightGray" => Highlight::LightGray,
        _ => return None,
    })
}

/// Пометка исправления: `w:ins`, `w:del`, `w:moveFrom`, `w:moveTo`.
fn is_tracked_mark(e: &Element) -> bool {
    ["ins", "del", "moveFrom", "moveTo"]
        .iter()
        .any(|n| e.is(W_NS, n))
}
