//! Прямое форматирование `w:pPr` / `w:rPr` → `ParagraphProps` / `RunProps` (S1-11, IO-1, ED-2).
//!
//! Одни и те же сопоставления используют `styles.xml` (здесь) и `document.xml` (S1-13), экспорт
//! (S1-20) пишет обратно по тем же таблицам. Единицы — как в модели (ADR-0006 п. 6): длины в
//! EMU (1 твип = 635 EMU), кегль в полупунктах, интервал `auto` — в 240-х долях строки.
//! Значения приводятся к допустимым для `validate()`; каждое приведение считается в `clamped`
//! (вызывающий превращает счётчик в предупреждение). Имена шрифтов — как в документе
//! (ADR-0002 п. 4), только NFC и без управляющих символов.

use rdk_model::{
    Emu, Highlight, LineRule, LineSpacing, MAX_PAGE_SIDE, ParagraphProps, RunProps, TextAlign,
    Underline, VertAlign,
};
use unicode_normalization::UnicodeNormalization;

use crate::error::XmlError;
use crate::xml::{Element, XmlEvent, XmlReader};

/// Пространство имён WordprocessingML (Transitional).
pub const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// EMU в одном твипе (1/20 пункта): 12 700 EMU в пункте.
const EMU_PER_TWIP: i64 = 635;
/// Наибольший межстрочный интервал `auto` (как `validate::MAX_LINE_AUTO`).
const MAX_LINE_AUTO: i32 = 2400;
/// Наибольший кегль, полупункты.
const MAX_SIZE: u16 = 3276;

/// Ссылка на нумерацию в `w:numPr` (разбирает S1-12).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NumRef {
    /// `w:numId`.
    pub num_id: Option<u32>,
    /// `w:ilvl`.
    pub ilvl: Option<u8>,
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
    /// Сколько значений пришлось привести к допустимым.
    pub clamped: u32,
}

/// Результат разбора `w:rPr`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedRPr {
    /// Свойства текста.
    pub props: RunProps,
    /// `w:rStyle` — `w:styleId` стиля символа.
    pub style: Option<String>,
    /// Сколько значений пришлось привести к допустимым.
    pub clamped: u32,
}

/// Булево значение переключателя OOXML (`w:b`, `w:keepNext`): без `w:val` — истина.
fn toggle(e: &Element) -> bool {
    !matches!(
        e.attr(W_NS, "val").map(str::trim),
        Some("0" | "false" | "off")
    )
}

fn val(e: &Element) -> Option<&str> {
    e.attr(W_NS, "val").map(str::trim)
}

/// Целое из атрибута; нечисловое — `None`.
fn int(s: Option<&str>) -> Option<i64> {
    s?.trim().parse::<i64>().ok()
}

/// Твипы → EMU с приведением к `lo..=hi`.
fn len(twips: i64, lo: Emu, hi: Emu, clamped: &mut u32) -> Emu {
    let emu = twips.saturating_mul(EMU_PER_TWIP);
    let c = emu.clamp(i64::from(lo), i64::from(hi));
    if c != emu {
        *clamped += 1;
    }
    // `c` в пределах `lo..=hi`, то есть в i32.
    i32::try_from(c).unwrap_or(0)
}

/// Читает содержимое `pPr`/`rPr` (после `Start` самого элемента) до его конца; на каждый
/// прямой потомок и на его потомков вызывает `f(глубина, элемент)`; глубина потомка — 1.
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
    let mut in_num = false;
    walk(reader, |depth, e| {
        if depth == 1 {
            in_num = e.is(W_NS, "numPr");
            if in_num {
                out.num.get_or_insert_with(NumRef::default);
            }
            ppr_child(e, &mut out);
        } else if depth == 2
            && in_num
            && let Some(n) = out.num.as_mut()
        {
            if e.is(W_NS, "ilvl") {
                n.ilvl = int(val(e)).and_then(|v| u8::try_from(v).ok());
            } else if e.is(W_NS, "numId") {
                n.num_id = int(val(e)).and_then(|v| u32::try_from(v).ok());
            }
        }
    })?;
    Ok(out)
}

fn ppr_child(e: &Element, out: &mut ParsedPPr) {
    let p = &mut out.props;
    let c = &mut out.clamped;
    if e.is(W_NS, "pStyle") {
        out.style = val(e).map(str::to_owned);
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
        let abs = |v: i64, c: &mut u32| len(v, -MAX_PAGE_SIDE, MAX_PAGE_SIDE, c);
        if let Some(v) = int(e.attr(W_NS, "left").or_else(|| e.attr(W_NS, "start"))) {
            p.indent_left = Some(abs(v, c));
        }
        if let Some(v) = int(e.attr(W_NS, "right").or_else(|| e.attr(W_NS, "end"))) {
            p.indent_right = Some(abs(v, c));
        }
        // `hanging` перекрывает `firstLine` (17.3.1.12): выступ — отрицательный первый отступ.
        if let Some(v) = int(e.attr(W_NS, "hanging")) {
            p.first_line = Some(abs(v.saturating_neg(), c));
        } else if let Some(v) = int(e.attr(W_NS, "firstLine")) {
            p.first_line = Some(abs(v, c));
        }
    } else if e.is(W_NS, "spacing") {
        if let Some(v) = int(e.attr(W_NS, "before")) {
            p.space_before = Some(len(v, 0, MAX_PAGE_SIDE, c));
        }
        if let Some(v) = int(e.attr(W_NS, "after")) {
            p.space_after = Some(len(v, 0, MAX_PAGE_SIDE, c));
        }
        if let Some(v) = int(e.attr(W_NS, "line")) {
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
fn line_spacing(v: i64, rule: Option<&str>, clamped: &mut u32) -> LineSpacing {
    let (rule, exact) = match rule.map(str::trim) {
        Some("exact") => (LineRule::Exact, true),
        Some("atLeast") => (LineRule::AtLeast, true),
        _ => (LineRule::Auto, false),
    };
    if v <= 0 {
        *clamped += 1;
        return LineSpacing::SINGLE;
    }
    if exact {
        LineSpacing {
            rule,
            value: len(v, 1, MAX_PAGE_SIDE, clamped),
        }
    } else {
        let c = v.min(i64::from(MAX_LINE_AUTO));
        if c != v {
            *clamped += 1;
        }
        LineSpacing {
            rule,
            value: i32::try_from(c).unwrap_or(MAX_LINE_AUTO),
        }
    }
}

/// Разбирает `w:rPr`; вызывать сразу после `Start(rPr)`, читает до его `End`.
///
/// # Errors
/// [`XmlError`] чтения.
pub fn read_rpr(reader: &mut XmlReader<'_>) -> Result<ParsedRPr, XmlError> {
    let mut out = ParsedRPr::default();
    walk(reader, |depth, e| {
        if depth == 1 {
            rpr_child(e, &mut out);
        }
    })?;
    Ok(out)
}

fn rpr_child(e: &Element, out: &mut ParsedRPr) {
    let r = &mut out.props;
    if e.is(W_NS, "rStyle") {
        out.style = val(e).map(str::to_owned);
    } else if e.is(W_NS, "rFonts") {
        // Имя как в документе (ADR-0002 п. 4): ascii, затем hAnsi, затем cs. Темы шрифтов
        // (`asciiTheme`) не раскрываются: без явного имени остаётся значение по умолчанию.
        let name = ["ascii", "hAnsi", "cs", "eastAsia"]
            .iter()
            .find_map(|a| e.attr(W_NS, a))
            .map(clean_font)
            .filter(|n| !n.is_empty());
        if name.is_some() {
            r.font = name;
        }
    } else if e.is(W_NS, "b") {
        r.bold = Some(toggle(e));
    } else if e.is(W_NS, "i") {
        r.italic = Some(toggle(e));
    } else if e.is(W_NS, "strike") || e.is(W_NS, "dstrike") {
        r.strike = Some(toggle(e));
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
        if let Some(v) = int(val(e)) {
            let c = v.clamp(1, i64::from(MAX_SIZE));
            if c != v {
                out.clamped += 1;
            }
            r.size = u16::try_from(c).ok();
        }
    } else if e.is(W_NS, "color") {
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

fn clean_font(s: &str) -> String {
    s.nfc()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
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
