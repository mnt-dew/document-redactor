//! Документ: дерево СЕ, сноски, разделы и колонтитулы (MODEL-1; ADR-0006 п. 9–11).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ce::Ce;
use crate::ids::HfId;
use crate::numbering::NumberingRules;
use crate::props::{Emu, mm};

/// Текущая версия формата `document.json`, `meta.json`, `styles.json` (ADR-0007 п. 3).
pub const FORMAT_VERSION: u32 = 1;

/// Наибольшая сторона страницы, поле или длина в модели: 10 ширин A4 (2 100 мм). Защита от
/// враждебных значений при чтении `.rdk` (ADR-0007 п. 3.5); реальные документы — в разы меньше.
pub const MAX_PAGE_SIDE: Emu = 10 * mm(210);

/// Ориентация страницы.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

/// Поля страницы.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Margins {
    pub top: Emu,
    pub right: Emu,
    pub bottom: Emu,
    pub left: Emu,
}

/// Размер, ориентация и поля страницы.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageSetup {
    pub width: Emu,
    pub height: Emu,
    pub orientation: Orientation,
    pub margins: Margins,
    /// Расстояние от верхнего края страницы до верхнего колонтитула (`w:pgMar/@w:header`).
    pub header_distance: Emu,
    /// Расстояние от нижнего края страницы до нижнего колонтитула (`w:pgMar/@w:footer`).
    pub footer_distance: Emu,
}

impl PageSetup {
    /// ТЗ 9; ГОСТ Р 7.0.97-2025 п. 6.1: A4 210 × 297 мм, поля: левое 30, правое 10,
    /// верхнее 20, нижнее 20 мм. Верхний колонтитул (номер страницы по центру верхнего поля)
    /// — на расстоянии 10 мм от края (ГОСТ, п. 3.2). Нижний колонтитул ГОСТом не
    /// регламентируется; взято то же 10 мм: симметрично верхнему и целиком внутри нижнего
    /// поля 20 мм.
    pub const fn gost_a4() -> Self {
        Self {
            width: mm(210),
            height: mm(297),
            orientation: Orientation::Portrait,
            margins: Margins {
                top: mm(20),
                right: mm(10),
                bottom: mm(20),
                left: mm(30),
            },
            header_distance: mm(10),
            footer_distance: mm(10),
        }
    }

    /// Размеры положительные и не больше [`MAX_PAGE_SIDE`], поля и расстояния до колонтитулов
    /// неотрицательные (и не больше [`MAX_PAGE_SIDE`]), поля оставляют место для текста.
    pub fn is_valid(&self) -> bool {
        let m = &self.margins;
        let lens = [
            m.top,
            m.right,
            m.bottom,
            m.left,
            self.header_distance,
            self.footer_distance,
        ];
        self.width > 0
            && self.height > 0
            && self.width <= MAX_PAGE_SIDE
            && self.height <= MAX_PAGE_SIDE
            && lens.iter().all(|v| (0..=MAX_PAGE_SIDE).contains(v))
            && self.header_distance < self.height
            && self.footer_distance < self.height
            && i64::from(m.left) + i64::from(m.right) < i64::from(self.width)
            && i64::from(m.top) + i64::from(m.bottom) < i64::from(self.height)
    }
}

/// Колонтитулы раздела; `None` — как у предыдущего раздела (как в Word).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HfRefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<HfId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first: Option<HfId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub even: Option<HfId>,
}

impl HfRefs {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Заданные ссылки.
    pub fn iter(&self) -> impl Iterator<Item = &HfId> {
        [&self.default, &self.first, &self.even]
            .into_iter()
            .flatten()
    }
}

/// Раздел документа (`w:sectPr`), привязанный к дереву (ADR-0006 п. 10).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SectionSetup {
    /// Первая листовая СЕ раздела (`paragraph` или `table`, не в ячейке и не в сноске).
    pub starts_at: crate::CeId,
    pub page: PageSetup,
    /// Особый колонтитул первой страницы.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub title_page: bool,
    #[serde(default, skip_serializing_if = "HfRefs::is_empty")]
    pub headers: HfRefs,
    #[serde(default, skip_serializing_if = "HfRefs::is_empty")]
    pub footers: HfRefs,
}

/// Колонтитул: абзацы и таблицы.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeaderFooter {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Ce>,
}

/// Параметры совместимости с Word (ADR-0001 п. 2, ADR-0008).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayoutCompat {
    /// `w:doNotExpandShiftReturn`: не растягивать строку перед разрывом строки.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub do_not_expand_shift_return: bool,
    /// `w:compatSetting compatibilityMode` (14 — Word 2010, 15 — Word 2013 и новее).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility_mode: Option<u16>,
}

impl LayoutCompat {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Документ — `document.json` (MODEL-1, MODEL-8).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    pub format_version: u32,
    /// Корень дерева СЕ.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub body: Vec<Ce>,
    /// Сноски (вид `footnote`), привязка — атомом `footnoteRef` (ADR-0006 п. 9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footnotes: Vec<Ce>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionSetup>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers_footers: BTreeMap<HfId, HeaderFooter>,
    /// Разные колонтитулы чётных и нечётных страниц (`w:evenAndOddHeaders`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub even_and_odd_headers: bool,
    #[serde(default, skip_serializing_if = "LayoutCompat::is_default")]
    pub compat: LayoutCompat,
    /// Ряд букв подпунктов (S1-06a): алфавит и что после последней буквы. Последнее поле;
    /// при умолчании (ряд Word, «аа») не пишется.
    #[serde(default, skip_serializing_if = "NumberingRules::is_default")]
    pub numbering: NumberingRules,
}

impl Document {
    /// Пустой документ текущей версии формата.
    pub fn new() -> Self {
        Self {
            format_version: FORMAT_VERSION,
            body: Vec::new(),
            footnotes: Vec::new(),
            sections: Vec::new(),
            headers_footers: BTreeMap::new(),
            even_and_odd_headers: false,
            compat: LayoutCompat::default(),
            numbering: NumberingRules::default(),
        }
    }

    /// Обход всех СЕ документа в порядке документа (ADR-0006 п. 11): дерево `body`
    /// (у строки таблицы после неё — содержимое её ячеек), затем сноски, затем колонтитулы.
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Ce, Place)) {
        fn rec<'a>(ce: &'a Ce, place: Place, f: &mut impl FnMut(&'a Ce, Place)) {
            f(ce, place);
            for c in &ce.children {
                rec(c, place, f);
            }
            for cell in ce.cells.iter().flatten() {
                for c in &cell.content {
                    rec(
                        c,
                        Place {
                            in_cell: true,
                            ..place
                        },
                        f,
                    );
                }
            }
        }
        let body = Place {
            part: Part::Body,
            in_cell: false,
        };
        for ce in &self.body {
            rec(ce, body, f);
        }
        let notes = Place {
            part: Part::Footnotes,
            in_cell: false,
        };
        for ce in &self.footnotes {
            rec(ce, notes, f);
        }
        let hf = Place {
            part: Part::HeaderFooter,
            in_cell: false,
        };
        for h in self.headers_footers.values() {
            for ce in &h.blocks {
                rec(ce, hf, f);
            }
        }
    }

    /// Листовые СЕ разделов (`paragraph`, `table` основного текста вне ячеек) по порядку
    /// обхода — допустимые значения `SectionSetup.starts_at` (ADR-0006 п. 10).
    pub fn section_leaves(&self) -> Vec<&Ce> {
        fn rec<'a>(ce: &'a Ce, out: &mut Vec<&'a Ce>) {
            if ce.is_section_leaf() {
                out.push(ce);
            } else {
                for c in &ce.children {
                    rec(c, out);
                }
            }
        }
        let mut out = Vec::new();
        for ce in &self.body {
            rec(ce, &mut out);
        }
        out
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

/// Часть документа, где находится СЕ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Body,
    Footnotes,
    HeaderFooter,
}

/// Положение СЕ при обходе [`Document::walk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub part: Part,
    /// Внутри ячейки таблицы.
    pub in_cell: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gost_page_is_valid() {
        let p = PageSetup::gost_a4();
        assert!(p.is_valid());
        assert_eq!(p.width, 7_560_000);
        assert_eq!(p.margins.left, 1_080_000);
        let mut bad = p;
        bad.margins.left = p.width;
        assert!(!bad.is_valid());
        assert_eq!(p.header_distance, 360_000);
        let mut bad = p;
        bad.header_distance = -1;
        assert!(!bad.is_valid());
    }

    #[test]
    fn empty_document_json() {
        let d = Document::new();
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, r#"{"formatVersion":1}"#);
        assert_eq!(serde_json::from_str::<Document>(&json).unwrap(), d);
    }
}
