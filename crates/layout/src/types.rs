//! Входные и выходные типы раскладки — контракт из плана этапа 0, раздел 3.
//! Координаты — целые EMU от левого верхнего угла страницы (ADR-0001 п. 3), смещения в тексте
//! абзаца — UTF-16 code units (ADR-0001 п. 4).

use serde::{Deserialize, Serialize};

use crate::LayoutError;
use crate::units::{Emu, mm};

/// Геометрия страницы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageGeometry {
    pub width_emu: Emu,
    pub height_emu: Emu,
    pub margin_top_emu: Emu,
    pub margin_bottom_emu: Emu,
    pub margin_left_emu: Emu,
    pub margin_right_emu: Emu,
}

impl PageGeometry {
    /// Профиль ГОСТ по умолчанию (ТЗ 9; ГОСТ Р 7.0.97-2025 п. 6.1): A4 210 × 297 мм,
    /// поля: левое 30, правое 10, верхнее 20, нижнее 20 мм.
    pub const fn gost_a4() -> Self {
        Self {
            width_emu: mm(210),
            height_emu: mm(297),
            margin_top_emu: mm(20),
            margin_bottom_emu: mm(20),
            margin_left_emu: mm(30),
            margin_right_emu: mm(10),
        }
    }

    /// Ширина области текста.
    pub const fn content_width(&self) -> Emu {
        self.width_emu - self.margin_left_emu - self.margin_right_emu
    }

    fn validate(&self) -> Result<(), LayoutError> {
        // Не больше 5 м: запас до переполнения i32 при сложении координат.
        const MAX: Emu = mm(5000);
        let all = [
            self.width_emu,
            self.height_emu,
            self.margin_top_emu,
            self.margin_bottom_emu,
            self.margin_left_emu,
            self.margin_right_emu,
        ];
        if all.iter().any(|v| !(0..=MAX).contains(v)) {
            return Err(LayoutError::InvalidArgument(
                "размеры страницы и полей должны быть от 0 до 5 м".to_owned(),
            ));
        }
        if self.margin_left_emu + self.margin_right_emu >= self.width_emu
            || self.margin_top_emu + self.margin_bottom_emu >= self.height_emu
        {
            return Err(LayoutError::InvalidArgument(
                "поля не оставляют места для текста".to_owned(),
            ));
        }
        Ok(())
    }
}

impl Default for PageGeometry {
    fn default() -> Self {
        Self::gost_a4()
    }
}

/// Фрагмент текста с одним оформлением.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunInput {
    pub text: String,
    /// Имя шрифта из документа; подстановка — в ядре (ADR-0002).
    pub font_family: String,
    /// Кегль в полупунктах (28 = 14 пт), как `w:sz` в OOXML.
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Выравнивание абзаца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

/// Абзац.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphInput {
    /// UUID абзаца (на этапе 1 — UUID СЕ, MODEL-2).
    pub id: String,
    pub runs: Vec<RunInput>,
    pub align: Align,
    /// Абзацный отступ первой строки (1,25 см = 450 000); отрицательный — выступ.
    pub first_line_indent_emu: Emu,
    /// Межстрочный интервал в 1/240 (240 = 1,0; 360 = 1,5), как `w:line` при `w:lineRule="auto"`.
    pub line_spacing240: u16,
    pub space_before_emu: Emu,
    pub space_after_emu: Emu,
}

/// Запрос раскладки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRequest {
    pub geometry: PageGeometry,
    pub paragraphs: Vec<ParagraphInput>,
}

/// Наибольшая длина текста абзаца, байты UTF-8 (защита от чрезмерных входных данных).
pub const MAX_PARAGRAPH_BYTES: usize = 1 << 20;
/// Наибольший кегль: 1638 пт, как в Word.
pub const MAX_SIZE_HALF_PT: u16 = 3276;
/// Наибольший межстрочный интервал: 10 строк.
pub const MAX_LINE_SPACING_240: u16 = 2400;

impl LayoutRequest {
    /// Проверка аргументов (ТЗ 4.3: аргументы команд проверяются в Rust). Сообщения не
    /// содержат текста документа (NFR-5).
    pub fn validate(&self) -> Result<(), LayoutError> {
        self.geometry.validate()?;
        let content_w = self.geometry.content_width();
        let page_h = self.geometry.height_emu;
        for (i, p) in self.paragraphs.iter().enumerate() {
            let bad = |what: &str| {
                Err(LayoutError::InvalidArgument(format!(
                    "абзац № {}: {what}",
                    i + 1
                )))
            };
            if p.id.is_empty() || p.id.len() > 64 {
                return bad("идентификатор должен быть непустым и не длиннее 64 символов");
            }
            if !(1..=MAX_LINE_SPACING_240).contains(&p.line_spacing240) {
                return bad("межстрочный интервал вне диапазона 1…2400");
            }
            if !(0..=page_h).contains(&p.space_before_emu)
                || !(0..=page_h).contains(&p.space_after_emu)
            {
                return bad("интервал до или после абзаца вне диапазона");
            }
            if p.first_line_indent_emu.unsigned_abs() >= content_w.unsigned_abs() {
                return bad("абзацный отступ не меньше ширины текста");
            }
            let mut total = 0usize;
            for r in &p.runs {
                if !(2..=MAX_SIZE_HALF_PT).contains(&r.size_half_pt) {
                    return bad("кегль вне диапазона 1…1638 пт");
                }
                if r.font_family.len() > 256 {
                    return bad("слишком длинное имя шрифта");
                }
                total = total.saturating_add(r.text.len());
            }
            if total > MAX_PARAGRAPH_BYTES {
                return bad("слишком длинный текст абзаца");
            }
        }
        Ok(())
    }
}

/// Строка на странице.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineBox {
    pub paragraph_id: String,
    /// Начало строки в тексте абзаца, UTF-16 code units.
    pub start: u32,
    /// Конец строки (не включая), UTF-16. Диапазоны строк абзаца идут подряд и покрывают весь
    /// текст; пробелы в конце строки входят в диапазон, но не в ширину.
    pub end: u32,
    /// Левый край строки от левого края страницы.
    pub x_emu: Emu,
    /// Базовая линия от верхнего края страницы.
    pub baseline_emu: Emu,
    /// Ширина строки без висячих пробелов, с учётом добавки на пробелы при выравнивании по
    /// ширине и знака переноса при разрыве на мягком переносе.
    pub width_emu: Emu,
    pub height_emu: Emu,
    /// Добавка к каждому пробелу U+0020 строки (выравнивание по ширине), иначе 0.
    pub extra_word_spacing_emu: Emu,
}

/// Страница.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLayout {
    pub index: u32,
    pub lines: Vec<LineBox>,
}

/// Время этапов раскладки, микросекунды (для K3/K4). В снимки не входит.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    pub shaping_us: u32,
    pub breaking_us: u32,
    pub total_us: u32,
}

/// Результат раскладки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutResult {
    pub engine_version: String,
    pub font_set_hash: String,
    pub pages: Vec<PageLayout>,
    pub timings: Timings,
}
