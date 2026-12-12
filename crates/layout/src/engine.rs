//! Перенос строк, выравнивание и разбиение на страницы (ADR-0001 п. 2–4; ТЗ 9; ED-1, ED-2).
//!
//! Правила (прототип P-1):
//! - точки допустимого переноса — UAX #14 (`unicode-linebreak`); неразрывный пробел U+00A0 не
//!   даёт точки переноса; после мягкого переноса U+00AD перенос разрешён, и только при реальном
//!   разрыве на нём в конце строки рисуется дефис (`LineBox::hyphen`, ширина дефиса входит в
//!   ширину строки); в конце абзаца, перед принудительным разрывом и перед пробелом дефиса нет;
//! - перенос жадный (first-fit, как в Word); слово длиннее строки режется по кластерам в той же
//!   строке, ведущие пробелы не выносятся на отдельную строку; символ шире всей строки ставится
//!   в строку один и выходит за правое поле (без масштабирования, как в Word);
//! - принудительный разрыв (`\n`, U+2028 и др., Shift+Enter в Word) завершает строку; если он
//!   стоит в конце абзаца, после него идёт пустая строка `[len..len)`, как `<w:br/>` в Word;
//! - пробелы в конце строки «висят»: входят в диапазон строки, но не в её ширину;
//! - выравнивание по ширине распределяет остаток поровну между пробелами U+0020 строки
//!   (неразрывный пробел не растягивается, как в Word); последняя строка абзаца не
//!   растягивается; строка перед принудительным разрывом растягивается, как в Word по
//!   умолчанию, если не задан `LayoutCompat::do_not_expand_shift_return`;
//! - высота строки = (ascender + descender + lineGap из `hhea`) × кегль × `lineSpacing240`/240,
//!   по наибольшему шрифту строки; базовая линия — по модели CSS (половина интерлиньяжа сверху);
//! - интервал перед абзацем не добавляется, если абзац начинается с верха страницы (кроме первой);
//!   интервал после абзаца у низа страницы просто «съедается».
//!
//! Все вычисления — в целых EMU (`i64` внутри, `i32` в API).

use std::time::{Duration, Instant};

use unicode_linebreak::{BreakOpportunity, linebreaks};

use crate::LayoutError;
use crate::fonts::{FontSet, font_set};
use crate::shaping::{Cluster, Shaper, StyleKey};
use crate::types::{
    Align, LayoutCompat, LayoutRequest, LayoutResult, LineBox, LineFont, PageGeometry, PageLayout,
    ParagraphInput, Timings,
};
use crate::units::{Emu, LINE_240, half_pt_to_emu, units_to_emu};

/// Шрифт пустого абзаца (профиль ГОСТ по умолчанию, ТЗ 9: Times New Roman 14).
const DEFAULT_FAMILY: &str = "Times New Roman";
const DEFAULT_SIZE_HALF_PT: u16 = 28;

/// Мягкий перенос.
pub(crate) const SHY: char = '\u{00AD}';

/// Символы принудительного разрыва строки внутри абзаца (ширина 0).
pub(crate) fn is_forced_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
    )
}

/// «Висящие» пробелы в конце строки.
fn is_trailing_space(c: char) -> bool {
    c == ' ' || is_forced_break(c)
}

/// Начертание, кегль и вертикальные метрики стиля в EMU.
#[derive(Debug, Clone, Copy)]
struct Style {
    key: StyleKey,
    /// Кегль в полупунктах (для шрифта пустой строки, `LineBox::empty_font`).
    size_half_pt: u16,
    upm: u16,
    ascent: i64,
    descent: i64,
    natural: i64,
    /// Ширина дефиса U+002D (для мягкого переноса), единицы шрифта.
    hyphen_units: i32,
}

/// Абзац после shaping.
pub(crate) struct Prepared {
    text: String,
    styles: Vec<Style>,
    clusters: Vec<Cluster>,
    /// UTF-16 смещение для каждой байтовой позиции-границы символа (`len = text.len() + 1`).
    utf16_at: Vec<u32>,
    /// Стиль для пустых строк.
    default_style: u16,
}

fn make_style(
    fonts: &FontSet,
    family: &str,
    size_half_pt: u16,
    bold: bool,
    italic: bool,
) -> Result<Style, LayoutError> {
    let face = fonts.resolve(family, bold, italic).face;
    let m = fonts
        .metrics(face)
        .ok_or_else(|| LayoutError::Font("нет начертания".to_owned()))?;
    let size_emu = half_pt_to_emu(size_half_pt);
    let asc = i64::from(m.ascender);
    let desc = i64::from(m.descender);
    let gap = i64::from(m.line_gap).max(0);
    Ok(Style {
        key: StyleKey { face, size_emu },
        size_half_pt,
        upm: m.units_per_em,
        ascent: units_to_emu(asc, size_emu, m.units_per_em),
        descent: units_to_emu(desc, size_emu, m.units_per_em),
        natural: units_to_emu(asc + desc + gap, size_emu, m.units_per_em),
        hyphen_units: fonts.char_advance(face, '-').map_or(0, i32::from),
    })
}

/// Шрифт строки абзаца по умолчанию («strut»): по нему считается высота и базовая линия
/// пустой строки. Это первый фрагмент с текстом, иначе первый фрагмент, а у абзаца без
/// фрагментов — шрифт профиля ГОСТ по умолчанию (Times New Roman 14, ТЗ 9). Имя шрифта —
/// как в документе, подстановка — [`FontSet::resolve`]. Интерфейс ставит этот шрифт на блок
/// строки, чтобы базовая линия совпала с раскладкой (S0-22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrutStyle<'a> {
    pub font_family: &'a str,
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// [`StrutStyle`] абзаца.
pub fn paragraph_strut(p: &ParagraphInput) -> StrutStyle<'_> {
    let run = p
        .runs
        .iter()
        .find(|r| !r.text.is_empty())
        .or_else(|| p.runs.first());
    match run {
        Some(r) => StrutStyle {
            font_family: &r.font_family,
            size_half_pt: r.size_half_pt,
            bold: r.bold,
            italic: r.italic,
        },
        None => StrutStyle {
            font_family: DEFAULT_FAMILY,
            size_half_pt: DEFAULT_SIZE_HALF_PT,
            bold: false,
            italic: false,
        },
    }
}

pub(crate) fn prepare(
    fonts: &FontSet,
    shaper: &mut Shaper<'_>,
    p: &ParagraphInput,
) -> Result<Prepared, LayoutError> {
    let mut text = String::new();
    let mut styles: Vec<Style> = Vec::new();
    let mut clusters = Vec::new();
    for run in &p.runs {
        let style = make_style(
            fonts,
            &run.font_family,
            run.size_half_pt,
            run.bold,
            run.italic,
        )?;
        let idx = match styles.iter().position(|s| s.key == style.key) {
            Some(i) => i,
            None => {
                styles.push(style);
                styles.len() - 1
            }
        };
        let idx = u16::try_from(idx).map_err(|_| {
            LayoutError::InvalidArgument("слишком много стилей в абзаце".to_owned())
        })?;
        let base = u32::try_from(text.len())
            .map_err(|_| LayoutError::InvalidArgument("слишком длинный абзац".to_owned()))?;
        shaper.shape(style.key.face, idx, &run.text, base, &mut clusters)?;
        text.push_str(&run.text);
    }
    // Стиль пустых строк — strut абзаца (paragraph_strut); его же получает интерфейс.
    let strut = paragraph_strut(p);
    let strut = make_style(
        fonts,
        strut.font_family,
        strut.size_half_pt,
        strut.bold,
        strut.italic,
    )?;
    let default_style = match styles.iter().position(|s| s.key == strut.key) {
        Some(i) => i,
        None => {
            styles.push(strut);
            styles.len() - 1
        }
    };
    let default_style = u16::try_from(default_style)
        .map_err(|_| LayoutError::InvalidArgument("слишком много стилей в абзаце".to_owned()))?;
    for c in &mut clusters {
        if is_forced_break(c.ch) || c.ch == SHY {
            c.units = 0;
        }
    }

    let mut utf16_at = vec![0u32; text.len() + 1];
    let mut u = 0u32;
    for (b, ch) in text.char_indices() {
        if let Some(slot) = utf16_at.get_mut(b) {
            *slot = u;
        }
        u += ch.len_utf16() as u32;
    }
    if let Some(last) = utf16_at.last_mut() {
        *last = u;
    }

    Ok(Prepared {
        text,
        styles,
        clusters,
        utf16_at,
        default_style,
    })
}

/// Накопитель ширины: сумма единиц шрифта по отрезкам одного стиля, деление один раз на отрезок.
#[derive(Debug, Clone, Copy, Default)]
struct Acc {
    closed: i64,
    open: Option<(u16, i64)>,
}

impl Acc {
    fn push(&mut self, styles: &[Style], style: u16, units: i64) {
        match self.open {
            Some((s, u)) if s == style => self.open = Some((s, u + units)),
            Some(prev) => {
                self.closed += Self::emu(styles, prev);
                self.open = Some((style, units));
            }
            None => self.open = Some((style, units)),
        }
    }

    fn emu(styles: &[Style], (style, units): (u16, i64)) -> i64 {
        styles
            .get(usize::from(style))
            .map_or(0, |s| units_to_emu(units, s.key.size_emu, s.upm))
    }

    fn width(&self, styles: &[Style]) -> i64 {
        self.closed + self.open.map_or(0, |o| Self::emu(styles, o))
    }
}

/// Строка абзаца в индексах кластеров.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RawLine {
    start: usize,
    /// Конец без висячих пробелов.
    body_end: usize,
    end: usize,
    /// Ширина без висячих пробелов, с дефисом, если строка разорвана на мягком переносе.
    width: i64,
    /// Последняя строка абзаца.
    last: bool,
    /// Строка заканчивается принудительным разрывом (`\n` и т.п., Shift+Enter в Word).
    forced: bool,
    /// Строка разорвана на мягком переносе: рисуется дефис.
    hyphen: bool,
    first: bool,
}

struct LineBuilder {
    start: usize,
    /// Ширина всего содержимого строки, включая висячие пробелы последнего куска.
    acc: Acc,
    /// Ширина без висячих пробелов, с дефисом мягкого переноса (если строка на нём закончится).
    body: Acc,
    body_end: usize,
    end: usize,
    empty: bool,
    /// Последний добавленный кусок заканчивается мягким переносом без пробела после него.
    hyphen: bool,
}

impl LineBuilder {
    fn new(start: usize) -> Self {
        Self {
            start,
            acc: Acc::default(),
            body: Acc::default(),
            body_end: start,
            end: start,
            empty: true,
            hyphen: false,
        }
    }

    /// В строке есть видимое содержимое (не только пробелы).
    fn has_body(&self) -> bool {
        self.body_end > self.start
    }
}

fn push_range(acc: &mut Acc, styles: &[Style], clusters: &[Cluster], from: usize, to: usize) {
    for c in clusters.get(from..to).unwrap_or(&[]) {
        acc.push(styles, c.style, i64::from(c.units));
    }
}

/// Перенос строк абзаца (жадный, first-fit).
pub(crate) fn break_lines(p: &Prepared, first_avail: i64, avail: i64) -> Vec<RawLine> {
    let clusters = &p.clusters;
    let styles = &p.styles;
    // Точки переноса в индексах кластеров: (конец куска, принудительный разрыв).
    // Принудительный — если кусок заканчивается символом разрыва строки (UAX #14, класс BK/CR/LF/NL),
    // в том числе в конце абзаца: тогда после него идёт пустая строка, как `<w:br/>` в Word.
    let mut pieces: Vec<(usize, bool)> = Vec::new();
    for (byte, opp) in linebreaks(&p.text) {
        let Ok(byte) = u32::try_from(byte) else {
            continue;
        };
        let idx = if byte as usize >= p.text.len() {
            clusters.len()
        } else {
            match clusters.binary_search_by_key(&byte, |c| c.byte) {
                Ok(i) => i,
                Err(_) => continue, // внутри кластера переносить нельзя
            }
        };
        let forced = opp == BreakOpportunity::Mandatory
            && idx > 0
            && clusters.get(idx - 1).is_some_and(|c| is_forced_break(c.ch));
        match pieces.last_mut() {
            Some(last) if last.0 == idx => last.1 |= forced,
            _ => pieces.push((idx, forced)),
        }
    }

    let mut lines: Vec<RawLine> = Vec::new();
    let mut lb = LineBuilder::new(0);
    let finish = |lb: &LineBuilder, forced: bool, lines: &mut Vec<RawLine>| {
        // Дефис — только при разрыве строки на мягком переносе, не перед принудительным разрывом.
        let hyphen = lb.hyphen && !forced;
        let width = if hyphen {
            lb.body.width(styles)
        } else {
            let mut a = Acc::default();
            push_range(&mut a, styles, clusters, lb.start, lb.body_end);
            a.width(styles)
        };
        lines.push(RawLine {
            start: lb.start,
            body_end: lb.body_end,
            end: lb.end,
            width,
            last: false,
            forced,
            hyphen,
            first: lines.is_empty(),
        });
    };
    let mut s = 0usize;
    let mut ended_forced = false;
    for &(e, forced) in &pieces {
        // Кусок [s, e): тело [s, b) и висячие пробелы [b, e).
        let mut b = e;
        while b > s && clusters.get(b - 1).is_some_and(|c| is_trailing_space(c.ch)) {
            b -= 1;
        }
        // Мягкий перенос в самом конце куска (без пробела и разрыва после него) и не в конце
        // абзаца: если строка на нём закончится, рисуется дефис.
        let shy_style = if b == e && b > s && e < clusters.len() {
            clusters.get(b - 1).filter(|c| c.ch == SHY).map(|c| c.style)
        } else {
            None
        };
        loop {
            let limit = if lines.is_empty() { first_avail } else { avail };
            let mut body = lb.acc;
            push_range(&mut body, styles, clusters, s, b);
            if let Some(st) = shy_style {
                let hy = styles.get(usize::from(st)).map_or(0, |x| x.hyphen_units);
                body.push(styles, st, i64::from(hy));
            }
            if body.width(styles) <= limit {
                lb.body = body;
                push_range(&mut lb.acc, styles, clusters, s, e);
                lb.body_end = b;
                lb.end = e;
                lb.empty = false;
                lb.hyphen = shy_style.is_some();
                break;
            }
            if lb.has_body() {
                finish(&lb, false, &mut lines);
                lb = LineBuilder::new(s);
                continue;
            }
            // Строка пуста или содержит только пробелы, а слово длиннее строки: режем слово по
            // кластерам в этой же строке (ведущие пробелы не выносятся на отдельную пустую
            // строку); в строке минимум один кластер слова.
            let mut k = s;
            let mut acc = lb.acc;
            while k < b {
                let mut t = acc;
                if let Some(c) = clusters.get(k) {
                    t.push(styles, c.style, i64::from(c.units));
                }
                if t.width(styles) > limit && k > s {
                    break;
                }
                acc = t;
                k += 1;
            }
            if k >= b && shy_style.is_some() && b > s + 1 {
                // Слово целиком помещается только без дефиса мягкого переноса. Аварийный
                // разрыв: строка заканчивается перед U+00AD без знака дефиса (иначе дефис вышел
                // бы за поле), сам U+00AD (нулевой ширины) начинает следующую строку.
                k = b - 1;
                acc = lb.acc;
                push_range(&mut acc, styles, clusters, s, k);
            }
            lb.acc = acc;
            lb.body = acc;
            lb.body_end = k;
            lb.end = k;
            lb.empty = false;
            lb.hyphen = false;
            if k >= b {
                // Слово поместилось целиком; висячие пробелы куска входят в эту строку.
                push_range(&mut lb.acc, styles, clusters, b, e);
                lb.end = e;
                break;
            }
            finish(&lb, false, &mut lines);
            lb = LineBuilder::new(k);
            s = k;
        }
        s = e;
        ended_forced = forced;
        if forced {
            finish(&lb, true, &mut lines);
            lb = LineBuilder::new(e);
        }
    }
    // Последняя строка; после принудительного разрыва в конце абзаца — пустая строка [len..len).
    if !lb.empty || lines.is_empty() || ended_forced {
        finish(&lb, false, &mut lines);
    }
    if let Some(last) = lines.last_mut() {
        last.last = true;
    }
    lines
}
/// Стиль пустой строки (диапазон `[start..start)`): символ в этой позиции, иначе последний
/// символ абзаца (пустая строка после принудительного разрыва в конце абзаца, как `<w:br/>`
/// в Word берёт оформление разрыва), у пустого абзаца — strut ([`paragraph_strut`]).
fn empty_line_style(p: &Prepared, line: &RawLine) -> u16 {
    p.clusters
        .get(line.start)
        .or_else(|| p.clusters.last())
        .map_or(p.default_style, |c| c.style)
}

/// Шрифт пустой строки для интерфейса (`LineBox::empty_font`): по нему интерфейс строит
/// высоту строки и курсора (S0-23).
fn empty_line_font(fonts: &FontSet, p: &Prepared, line: &RawLine) -> Option<LineFont> {
    if line.start != line.end {
        return None;
    }
    let style = p.styles.get(usize::from(empty_line_style(p, line)))?;
    let face = style.key.face;
    let (bold, italic) = fonts.face_style(face)?;
    Some(LineFont {
        layout_family: fonts.family_name(face)?.to_owned(),
        size_half_pt: style.size_half_pt,
        bold,
        italic,
    })
}

/// Вертикальные метрики строки: (высота, смещение базовой линии от верха строки).
fn line_metrics(p: &Prepared, line: &RawLine, spacing240: u16) -> (i64, i64) {
    let mut ascent = 0i64;
    let mut descent = 0i64;
    let mut natural = 0i64;
    let mut add = |style: u16| {
        if let Some(s) = p.styles.get(usize::from(style)) {
            ascent = ascent.max(s.ascent);
            descent = descent.max(s.descent);
            natural = natural.max(s.natural);
        }
    };
    let range = p.clusters.get(line.start..line.end).unwrap_or(&[]);
    if range.is_empty() {
        add(empty_line_style(p, line));
    }
    for c in range {
        add(c.style);
    }
    let height = natural * i64::from(spacing240) / LINE_240;
    let baseline = (height - ascent - descent).div_euclid(2) + ascent;
    (height, baseline)
}

fn to_emu(v: i64) -> Result<Emu, LayoutError> {
    Emu::try_from(v).map_err(|_| LayoutError::Internal("координата вне диапазона i32".to_owned()))
}

/// Раскладывает абзацы по страницам.
pub(crate) struct Pager<'a> {
    geom: &'a PageGeometry,
    compat: LayoutCompat,
    fonts: &'a FontSet,
    pages: Vec<PageLayout>,
    lines: Vec<LineBox>,
    y: i64,
}

impl<'a> Pager<'a> {
    pub(crate) fn new(geom: &'a PageGeometry, compat: LayoutCompat, fonts: &'a FontSet) -> Self {
        Self {
            geom,
            compat,
            fonts,
            pages: Vec::new(),
            lines: Vec::new(),
            y: i64::from(geom.margin_top_emu),
        }
    }

    fn top(&self) -> i64 {
        i64::from(self.geom.margin_top_emu)
    }

    fn bottom(&self) -> i64 {
        i64::from(self.geom.height_emu) - i64::from(self.geom.margin_bottom_emu)
    }

    fn new_page(&mut self) -> Result<(), LayoutError> {
        let index = u32::try_from(self.pages.len())
            .map_err(|_| LayoutError::Internal("слишком много страниц".to_owned()))?;
        self.pages.push(PageLayout {
            index,
            lines: std::mem::take(&mut self.lines),
        });
        self.y = self.top();
        Ok(())
    }

    pub(crate) fn place(
        &mut self,
        para: &ParagraphInput,
        p: &Prepared,
        raw: &[RawLine],
    ) -> Result<(), LayoutError> {
        let at_top = self.y == self.top() && self.lines.is_empty();
        if !(at_top && !self.pages.is_empty()) {
            self.y += i64::from(para.space_before_emu);
        }
        let content_w = i64::from(self.geom.content_width());
        let margin_left = i64::from(self.geom.margin_left_emu);
        let indent = i64::from(para.first_line_indent_emu);
        for line in raw {
            let (height, baseline) = line_metrics(p, line, para.line_spacing240);
            if self.y + height > self.bottom() && !self.lines.is_empty() {
                self.new_page()?;
            }
            let (left, avail) = if line.first {
                (margin_left + indent, content_w - indent)
            } else {
                (margin_left, content_w)
            };
            let mut width = line.width;
            let mut extra = 0i64;
            let free = (avail - width).max(0);
            let x = match para.align {
                Align::Left => left,
                Align::Center => left + free.div_euclid(2),
                Align::Right => left + free,
                Align::Justify => {
                    let stretch =
                        !line.last && !(line.forced && self.compat.do_not_expand_shift_return);
                    if stretch && free > 0 {
                        let spaces = p
                            .clusters
                            .get(line.start..line.body_end)
                            .unwrap_or(&[])
                            .iter()
                            .filter(|c| c.ch == ' ')
                            .count() as i64;
                        if spaces > 0 {
                            extra = free / spaces;
                            width += extra * spaces;
                        }
                    }
                    left
                }
            };
            let byte_at = |i: usize| p.clusters.get(i).map_or(p.text.len(), |c| c.byte as usize);
            let u16_at = |i: usize| p.utf16_at.get(byte_at(i)).copied().unwrap_or(0);
            self.lines.push(LineBox {
                paragraph_id: para.id.clone(),
                start: u16_at(line.start),
                end: u16_at(line.end),
                body_end: u16_at(line.body_end),
                x_emu: to_emu(x)?,
                top_emu: to_emu(self.y)?,
                baseline_emu: to_emu(self.y + baseline)?,
                width_emu: to_emu(width)?,
                height_emu: to_emu(height)?,
                extra_word_spacing_emu: to_emu(extra)?,
                hyphen: line.hyphen,
                empty_font: empty_line_font(self.fonts, p, line),
            });
            self.y += height;
        }
        self.y += i64::from(para.space_after_emu);
        if self.y > self.bottom() {
            // Интервал после абзаца у низа страницы «съедается».
            self.y = self.bottom();
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<Vec<PageLayout>, LayoutError> {
        if !self.lines.is_empty() || self.pages.is_empty() {
            self.new_page()?;
        }
        Ok(self.pages)
    }
}

pub(crate) fn micros(d: Duration) -> u32 {
    u32::try_from(d.as_micros()).unwrap_or(u32::MAX)
}

/// Полная раскладка документа (ADR-0001, вариант C).
pub fn layout(req: &LayoutRequest) -> Result<LayoutResult, LayoutError> {
    let t0 = Instant::now();
    req.validate()?;
    let fonts = font_set()?;
    let mut shaper = Shaper::new(fonts);
    let mut shaping = Duration::ZERO;
    let mut breaking = Duration::ZERO;
    let mut pager = Pager::new(&req.geometry, req.compat, fonts);
    let content_w = i64::from(req.geometry.content_width());
    for para in &req.paragraphs {
        let ts = Instant::now();
        let prepared = prepare(fonts, &mut shaper, para)?;
        let tb = Instant::now();
        shaping += tb - ts;
        let indent = i64::from(para.first_line_indent_emu);
        let raw = break_lines(&prepared, content_w - indent, content_w);
        pager.place(para, &prepared, &raw)?;
        breaking += tb.elapsed();
    }
    let pages = pager.finish()?;
    Ok(LayoutResult {
        engine_version: format!("rdk-layout {}", crate::VERSION),
        font_set_hash: fonts.hash().to_owned(),
        pages,
        timings: Timings {
            shaping_us: micros(shaping),
            breaking_us: micros(breaking),
            total_us: micros(t0.elapsed()),
        },
    })
}
