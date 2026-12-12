//! Профиль оформления — `styles.json` (ТЗ 9, ED-2, ED-11; ADR-0006 п. 5).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::document::{FORMAT_VERSION, PageSetup};
use crate::ids::StyleId;
use crate::props::{
    LineSpacing, ParagraphProps, ResolvedParagraph, ResolvedRun, RunProps, TextAlign,
};

/// Идентификаторы стилей профиля ГОСТ (ED-2; ADR-0008: вид СЕ передаётся именованным стилем).
pub mod ids {
    /// «Обычный».
    pub const NORMAL: &str = "normal";
    /// «Заголовок раздела».
    pub const SECTION_HEADING: &str = "sectionHeading";
    /// «Пункт».
    pub const POINT: &str = "point";
    /// «Подпункт».
    pub const SUBPOINT: &str = "subpoint";
    /// «Абзац».
    pub const PARAGRAPH: &str = "paragraph";
}

/// Глубина цепочки `based_on`, после которой она считается циклом.
const MAX_BASED_ON: usize = 32;

/// Вид стиля.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StyleKind {
    /// Стиль абзаца (задаёт и свойства абзаца, и свойства текста).
    Paragraph,
    /// Стиль символа (только свойства текста).
    Character,
}

/// Стиль.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Style {
    /// Отображаемое имя («Пункт»); по нему распознаются стили профиля в DOCX (S1-11).
    pub name: String,
    pub kind: StyleKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub based_on: Option<StyleId>,
    #[serde(default, skip_serializing_if = "ParagraphProps::is_empty")]
    pub paragraph: ParagraphProps,
    #[serde(default, skip_serializing_if = "RunProps::is_empty")]
    pub run: RunProps,
}

/// Профиль оформления документа.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StyleProfile {
    pub format_version: u32,
    /// Страница нового документа и раздела.
    pub page: PageSetup,
    /// Свойства абзаца по умолчанию (`w:docDefaults/w:pPrDefault`).
    #[serde(default, skip_serializing_if = "ParagraphProps::is_empty")]
    pub paragraph_defaults: ParagraphProps,
    /// Свойства текста по умолчанию (`w:docDefaults/w:rPrDefault`).
    #[serde(default, skip_serializing_if = "RunProps::is_empty")]
    pub run_defaults: RunProps,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub styles: BTreeMap<StyleId, Style>,
}

impl StyleProfile {
    /// Профиль ГОСТ Р 7.0.97-2025 по умолчанию (ТЗ 9): A4, поля 30/10/20/20 мм (п. 6.1),
    /// Times New Roman 14 (п. 3.3), интервал 1,0 и абзацный отступ 1,25 см (п. 3.4),
    /// выравнивание по ширине (п. 3.5). Стили видов СЕ (ED-2): «Обычный»,
    /// «Заголовок раздела», «Пункт», «Подпункт», «Абзац».
    pub fn gost_default() -> Self {
        let para = |name: &str, based_on: Option<&str>, p: ParagraphProps, r: RunProps| Style {
            name: name.to_owned(),
            kind: StyleKind::Paragraph,
            based_on: based_on.map(StyleId::new),
            paragraph: p,
            run: r,
        };
        let normal = Some(ids::NORMAL);
        let styles = [
            (
                ids::NORMAL,
                para(
                    "Обычный",
                    None,
                    ParagraphProps::default(),
                    RunProps::default(),
                ),
            ),
            (
                ids::SECTION_HEADING,
                para(
                    "Заголовок раздела",
                    normal,
                    ParagraphProps {
                        align: Some(TextAlign::Center),
                        first_line: Some(0),
                        keep_next: Some(true),
                        ..ParagraphProps::default()
                    },
                    RunProps {
                        bold: Some(true),
                        ..RunProps::default()
                    },
                ),
            ),
            (
                ids::POINT,
                para(
                    "Пункт",
                    normal,
                    ParagraphProps::default(),
                    RunProps::default(),
                ),
            ),
            (
                ids::SUBPOINT,
                para(
                    "Подпункт",
                    normal,
                    ParagraphProps::default(),
                    RunProps::default(),
                ),
            ),
            (
                ids::PARAGRAPH,
                para(
                    "Абзац",
                    normal,
                    ParagraphProps::default(),
                    RunProps::default(),
                ),
            ),
        ];
        Self {
            format_version: FORMAT_VERSION,
            page: PageSetup::gost_a4(),
            paragraph_defaults: ParagraphProps {
                align: Some(TextAlign::Justify),
                indent_left: Some(0),
                indent_right: Some(0),
                // 1,25 см.
                first_line: Some(450_000),
                space_before: Some(0),
                space_after: Some(0),
                line_spacing: Some(LineSpacing::SINGLE),
                ..ParagraphProps::default()
            },
            run_defaults: RunProps {
                font: Some("Times New Roman".to_owned()),
                // 14 пт.
                size: Some(28),
                ..RunProps::default()
            },
            styles: styles
                .into_iter()
                .map(|(id, s)| (StyleId::new(id), s))
                .collect(),
        }
    }

    /// Цепочка стилей от самого базового к `id` (без повторов: цикл `based_on` обрывается).
    fn chain(&self, id: Option<&StyleId>) -> Vec<&Style> {
        let mut out: Vec<(&StyleId, &Style)> = Vec::new();
        let mut cur = id;
        while let Some(sid) = cur {
            if out.len() >= MAX_BASED_ON || out.iter().any(|(seen, _)| *seen == sid) {
                break;
            }
            let Some(style) = self.styles.get(sid) else {
                break;
            };
            out.push((sid, style));
            cur = style.based_on.as_ref();
        }
        out.into_iter().rev().map(|(_, s)| s).collect()
    }

    /// Итоговые свойства абзаца: значения по умолчанию → цепочка стиля абзаца → прямое
    /// форматирование (ADR-0006 п. 5). Неизвестный стиль не применяется.
    pub fn resolve_paragraph(
        &self,
        style: Option<&StyleId>,
        direct: &ParagraphProps,
    ) -> ResolvedParagraph {
        let mut out = ResolvedParagraph::base();
        out.apply(&self.paragraph_defaults);
        for s in self.chain(style) {
            out.apply(&s.paragraph);
        }
        out.apply(direct);
        out
    }

    /// Итоговые свойства фрагмента: значения по умолчанию → стиль абзаца → стиль символа →
    /// прямое форматирование (марки фрагмента).
    pub fn resolve_run(
        &self,
        paragraph_style: Option<&StyleId>,
        character_style: Option<&StyleId>,
        direct: &RunProps,
    ) -> ResolvedRun {
        let mut out = ResolvedRun::base();
        out.apply(&self.run_defaults);
        for s in self.chain(paragraph_style) {
            out.apply(&s.run);
        }
        for s in self.chain(character_style) {
            out.apply(&s.run);
        }
        out.apply(direct);
        out
    }
}

impl Default for StyleProfile {
    fn default() -> Self {
        Self::gost_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{LineRule, mm};

    #[test]
    fn gost_default_matches_tz9() {
        let p = StyleProfile::gost_default();
        assert_eq!(p.page.width, mm(210));
        assert_eq!(p.page.height, mm(297));
        assert_eq!(
            (
                p.page.margins.left,
                p.page.margins.right,
                p.page.margins.top,
                p.page.margins.bottom
            ),
            (mm(30), mm(10), mm(20), mm(20))
        );
        let names: Vec<&str> = p.styles.values().map(|s| s.name.as_str()).collect();
        for n in ["Обычный", "Заголовок раздела", "Пункт", "Подпункт", "Абзац"]
        {
            assert!(names.contains(&n), "{n}");
        }

        let point = StyleId::new(ids::POINT);
        let rp = p.resolve_paragraph(Some(&point), &ParagraphProps::default());
        assert_eq!(rp.align, TextAlign::Justify);
        assert_eq!(rp.first_line, 450_000); // 1,25 см
        assert_eq!(rp.line_spacing.rule, LineRule::Auto);
        assert_eq!(rp.line_spacing.value, 240); // 1,0
        let rr = p.resolve_run(Some(&point), None, &RunProps::default());
        assert_eq!(rr.font, "Times New Roman");
        assert_eq!(rr.size, 28);
        assert!(!rr.bold);
    }

    #[test]
    fn resolve_order_style_then_direct() {
        let p = StyleProfile::gost_default();
        let h = StyleId::new(ids::SECTION_HEADING);
        let rp = p.resolve_paragraph(Some(&h), &ParagraphProps::default());
        assert_eq!(rp.align, TextAlign::Center);
        assert_eq!(rp.first_line, 0);
        assert!(rp.keep_next);
        let rp = p.resolve_paragraph(
            Some(&h),
            &ParagraphProps {
                align: Some(TextAlign::Left),
                ..ParagraphProps::default()
            },
        );
        assert_eq!(rp.align, TextAlign::Left);
        // Стиль абзаца → прямое форматирование.
        let rr = p.resolve_run(
            Some(&h),
            None,
            &RunProps {
                bold: Some(false),
                italic: Some(true),
                ..RunProps::default()
            },
        );
        assert!(!rr.bold);
        assert!(rr.italic);
        // Неизвестный стиль — только значения по умолчанию.
        let rr = p.resolve_run(Some(&StyleId::new("нет")), None, &RunProps::default());
        assert_eq!(rr.size, 28);
    }

    #[test]
    fn character_style_over_paragraph_style() {
        let mut p = StyleProfile::gost_default();
        p.styles.insert(
            StyleId::new("emph"),
            Style {
                name: "Выделение".to_owned(),
                kind: StyleKind::Character,
                based_on: None,
                paragraph: ParagraphProps::default(),
                run: RunProps {
                    bold: Some(false),
                    size: Some(24),
                    ..RunProps::default()
                },
            },
        );
        let rr = p.resolve_run(
            Some(&StyleId::new(ids::SECTION_HEADING)),
            Some(&StyleId::new("emph")),
            &RunProps::default(),
        );
        assert!(!rr.bold);
        assert_eq!(rr.size, 24);
    }

    #[test]
    fn based_on_cycle_terminates() {
        let mut p = StyleProfile::gost_default();
        for (a, b) in [("a", "b"), ("b", "a")] {
            p.styles.insert(
                StyleId::new(a),
                Style {
                    name: a.to_owned(),
                    kind: StyleKind::Paragraph,
                    based_on: Some(StyleId::new(b)),
                    paragraph: ParagraphProps::default(),
                    run: RunProps {
                        size: Some(if a == "a" { 30 } else { 32 }),
                        ..RunProps::default()
                    },
                },
            );
        }
        let rr = p.resolve_run(Some(&StyleId::new("a")), None, &RunProps::default());
        // Цепочка a → b, затем цикл обрывается; применяется b, потом a.
        assert_eq!(rr.size, 30);
    }

    #[test]
    fn profile_roundtrips_json() {
        let p = StyleProfile::gost_default();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<StyleProfile>(&json).unwrap(), p);
    }
}
