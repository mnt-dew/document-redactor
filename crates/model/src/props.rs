//! Свойства оформления абзаца и фрагмента текста (ADR-0006 п. 5–6).
//!
//! Все поля необязательные: `None` — «как в стиле» (наследуется), значение — прямое
//! форматирование. Итоговые свойства даёт [`crate::StyleProfile::resolve_paragraph`] и
//! [`crate::StyleProfile::resolve_run`]. Единицы — целые (ADR-0006 п. 6): длины в EMU,
//! кегль в полупунктах, межстрочный интервал при правиле `auto` — в 240-х долях строки.

use serde::{Deserialize, Serialize};

/// Длина в EMU (English Metric Unit): 914 400 на дюйм, 36 000 на миллиметр (ADR-0001 п. 3).
/// `i32` хватает на ±59 м; 64-битные числа в контракте не используются (ADR-0003 п. 3).
pub type Emu = i32;

/// EMU в одном миллиметре.
pub const EMU_PER_MM: Emu = 36_000;

/// Миллиметры в EMU.
pub const fn mm(v: i32) -> Emu {
    v * EMU_PER_MM
}

/// Выравнивание абзаца.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

/// Правило межстрочного интервала (как `w:lineRule` в OOXML).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineRule {
    /// Множитель: `value` в 240-х долях строки (240 = 1,0; 360 = 1,5).
    Auto,
    /// Точно: `value` в EMU.
    Exact,
    /// Минимум: `value` в EMU.
    AtLeast,
}

/// Межстрочный интервал.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LineSpacing {
    pub rule: LineRule,
    /// 240-е доли строки (`auto`) или EMU (`exact`, `atLeast`).
    pub value: i32,
}

impl LineSpacing {
    /// Одинарный интервал (ТЗ 9: 1,0).
    pub const SINGLE: Self = Self {
        rule: LineRule::Auto,
        value: 240,
    };
}

/// Прямое форматирование абзаца (`w:pPr`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParagraphProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// Отступ слева.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent_left: Option<Emu>,
    /// Отступ справа.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent_right: Option<Emu>,
    /// Отступ первой строки (1,25 см = 450 000); отрицательный — выступ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_line: Option<Emu>,
    /// Интервал перед абзацем.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_before: Option<Emu>,
    /// Интервал после абзаца.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space_after: Option<Emu>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_spacing: Option<LineSpacing>,
    /// Не отрывать от следующего (`w:keepNext`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    /// Не разрывать абзац (`w:keepLines`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_lines: Option<bool>,
    /// С новой страницы (`w:pageBreakBefore`); не путать с атомом `pageBreak` (ADR-0006 п. 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_break_before: Option<bool>,
    /// Запрет висячих строк (`w:widowControl`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widow_control: Option<bool>,
    /// Маркер маркированного списка («–», «•»); номером СЕ не является (ADR-0006 п. 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_marker: Option<String>,
}

/// Подчёркивание (`w:u`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Underline {
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    Wave,
    /// Только слова, без пробелов.
    Words,
}

/// Вертикальное положение (`w:vertAlign`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VertAlign {
    Baseline,
    Superscript,
    Subscript,
}

/// Цвет выделения (набор `w:highlight` OOXML).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Highlight {
    None,
    Black,
    Blue,
    Cyan,
    Green,
    Magenta,
    Red,
    Yellow,
    White,
    DarkBlue,
    DarkCyan,
    DarkGreen,
    DarkMagenta,
    DarkRed,
    DarkYellow,
    DarkGray,
    LightGray,
}

/// Прямое форматирование фрагмента текста (`w:rPr`) — марки фрагмента (ADR-0006 п. 4).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunProps {
    /// Жирный.
    #[serde(rename = "b", default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    /// Курсив.
    #[serde(rename = "i", default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(rename = "u", default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<Underline>,
    /// Зачёркивание.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vert_align: Option<VertAlign>,
    /// Имя шрифта как в документе (подстановка — в раскладке, ADR-0002 п. 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Кегль в полупунктах (28 = 14 пт).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u16>,
    /// Цвет `RRGGBB` (шестнадцатеричный, верхний регистр).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Highlight>,
    /// Скрытый текст (`w:vanish`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
}

impl RunProps {
    /// Нет ни одного свойства.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Накладывает `over` поверх `self`: заданные в `over` свойства заменяют свойства `self`.
    pub fn overlay(&mut self, over: &RunProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if over.$f.is_some() { self.$f.clone_from(&over.$f); } )* };
        }
        take!(
            bold, italic, underline, strike, vert_align, font, size, color, highlight, hidden
        );
    }
}

impl ParagraphProps {
    /// Нет ни одного свойства.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Накладывает `over` поверх `self`.
    pub fn overlay(&mut self, over: &ParagraphProps) {
        macro_rules! take {
            ($($f:ident),*) => { $( if over.$f.is_some() { self.$f.clone_from(&over.$f); } )* };
        }
        take!(
            align,
            indent_left,
            indent_right,
            first_line,
            space_before,
            space_after,
            line_spacing,
            keep_next,
            keep_lines,
            page_break_before,
            widow_control,
            list_marker
        );
    }
}

/// Итоговые свойства абзаца после `resolve()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedParagraph {
    pub align: TextAlign,
    pub indent_left: Emu,
    pub indent_right: Emu,
    pub first_line: Emu,
    pub space_before: Emu,
    pub space_after: Emu,
    pub line_spacing: LineSpacing,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    pub list_marker: Option<String>,
}

impl ResolvedParagraph {
    /// Значения, когда свойство не задано нигде (как в Word без `docDefaults`).
    pub fn base() -> Self {
        Self {
            align: TextAlign::Left,
            indent_left: 0,
            indent_right: 0,
            first_line: 0,
            space_before: 0,
            space_after: 0,
            line_spacing: LineSpacing::SINGLE,
            keep_next: false,
            keep_lines: false,
            page_break_before: false,
            widow_control: true,
            list_marker: None,
        }
    }

    pub(crate) fn apply(&mut self, p: &ParagraphProps) {
        macro_rules! set {
            ($($f:ident),*) => { $( if let Some(v) = &p.$f { self.$f = v.clone(); } )* };
        }
        set!(
            align,
            indent_left,
            indent_right,
            first_line,
            space_before,
            space_after,
            line_spacing,
            keep_next,
            keep_lines,
            page_break_before,
            widow_control
        );
        if p.list_marker.is_some() {
            self.list_marker.clone_from(&p.list_marker);
        }
    }
}

/// Итоговые свойства фрагмента после `resolve()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRun {
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    pub strike: bool,
    pub vert_align: VertAlign,
    pub font: String,
    pub size: u16,
    /// `None` — автоматический цвет.
    pub color: Option<String>,
    pub highlight: Highlight,
    pub hidden: bool,
}

impl ResolvedRun {
    /// Значения, когда свойство не задано нигде (OOXML: кегль 10 пт).
    pub fn base() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: Underline::None,
            strike: false,
            vert_align: VertAlign::Baseline,
            font: "Times New Roman".to_owned(),
            size: 20,
            color: None,
            highlight: Highlight::None,
            hidden: false,
        }
    }

    pub(crate) fn apply(&mut self, r: &RunProps) {
        macro_rules! set {
            ($($f:ident),*) => { $( if let Some(v) = &r.$f { self.$f = v.clone(); } )* };
        }
        set!(
            bold, italic, underline, strike, vert_align, font, size, highlight, hidden
        );
        if r.color.is_some() {
            self.color.clone_from(&r.color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mm_to_emu() {
        assert_eq!(mm(210), 7_560_000);
        assert_eq!(mm(297), 10_692_000);
    }

    #[test]
    fn empty_props_serialize_to_empty_object() {
        assert_eq!(serde_json::to_string(&RunProps::default()).unwrap(), "{}");
        assert_eq!(
            serde_json::to_string(&ParagraphProps::default()).unwrap(),
            "{}"
        );
        let r = RunProps {
            bold: Some(true),
            ..RunProps::default()
        };
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"b":true}"#);
        assert!(serde_json::from_str::<RunProps>(r#"{"bold":true}"#).is_err());
    }

    #[test]
    fn overlay_replaces_only_set_fields() {
        let mut a = RunProps {
            bold: Some(true),
            size: Some(28),
            ..RunProps::default()
        };
        a.overlay(&RunProps {
            bold: Some(false),
            italic: Some(true),
            ..RunProps::default()
        });
        assert_eq!(a.bold, Some(false));
        assert_eq!(a.italic, Some(true));
        assert_eq!(a.size, Some(28));
    }
}
