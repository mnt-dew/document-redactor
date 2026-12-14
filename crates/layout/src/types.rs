//! Входные и выходные типы раскладки — контракт из плана этапа 0, раздел 3.
//! Координаты — целые EMU от левого верхнего угла страницы (ADR-0001 п. 3), смещения в тексте
//! абзаца — UTF-16 code units (ADR-0001 п. 4).

use serde::{Deserialize, Serialize};

use crate::LayoutError;
use crate::units::{Emu, mm};

/// Геометрия страницы.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

    pub(crate) fn validate(&self) -> Result<(), LayoutError> {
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Hash, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

/// Абзац.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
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

/// Параметры совместимости с Word (аналоги `w:compat` в OOXML). По умолчанию — поведение Word
/// без флагов совместимости. Заполняются при импорте DOCX (этапы 1–2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutCompat {
    /// Аналог `w:doNotExpandShiftReturn`: не растягивать при выравнивании по ширине строку,
    /// которая заканчивается принудительным разрывом строки (Shift+Enter). По умолчанию `false` —
    /// такая строка растягивается, как в Word.
    pub do_not_expand_shift_return: bool,
}

/// Запрос раскладки.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutRequest {
    pub geometry: PageGeometry,
    pub paragraphs: Vec<ParagraphInput>,
    #[serde(default)]
    pub compat: LayoutCompat,
}

/// Наибольшая длина текста абзаца, байты UTF-8 (защита от чрезмерных входных данных).
pub const MAX_PARAGRAPH_BYTES: usize = 1 << 20;
/// Наибольшее число фрагментов в абзаце.
pub const MAX_RUNS_PER_PARAGRAPH: usize = 10_000;
/// Наибольшее число абзацев в запросе (документ ~1 000 страниц с запасом).
pub const MAX_PARAGRAPHS: usize = 200_000;
/// Наибольший суммарный объём текста запроса, байты UTF-8 (~16 млн; 100 страниц ≈ 0,5 МБ).
pub const MAX_REQUEST_BYTES: usize = 16 << 20;
/// Наибольший кегль: 1638 пт, как в Word.
pub const MAX_SIZE_HALF_PT: u16 = 3276;
/// Наибольший межстрочный интервал: 10 строк.
pub const MAX_LINE_SPACING_240: u16 = 2400;

impl LayoutRequest {
    /// Проверка аргументов (ТЗ 4.3: аргументы команд проверяются в Rust). Сообщения не
    /// содержат текста документа (NFR-5).
    pub fn validate(&self) -> Result<(), LayoutError> {
        self.geometry.validate()?;
        check_paragraph_count(self.paragraphs.len())?;
        let mut request_bytes = 0usize;
        for (i, p) in self.paragraphs.iter().enumerate() {
            let total = p.validate(&self.geometry, i + 1)?;
            request_bytes = request_bytes.saturating_add(total);
        }
        check_request_bytes(request_bytes)
    }
}

/// Не больше [`MAX_PARAGRAPHS`] абзацев.
pub(crate) fn check_paragraph_count(n: usize) -> Result<(), LayoutError> {
    if n > MAX_PARAGRAPHS {
        return Err(LayoutError::InvalidArgument(format!(
            "слишком много абзацев (больше {MAX_PARAGRAPHS})"
        )));
    }
    Ok(())
}

/// Не больше [`MAX_REQUEST_BYTES`] текста в документе.
pub(crate) fn check_request_bytes(bytes: usize) -> Result<(), LayoutError> {
    if bytes > MAX_REQUEST_BYTES {
        return Err(LayoutError::InvalidArgument(
            "слишком большой объём текста в запросе".to_owned(),
        ));
    }
    Ok(())
}

/// Наибольшая длина идентификатора абзаца, байты.
pub const MAX_ID_BYTES: usize = 64;

impl ParagraphInput {
    /// Проверка абзаца (ТЗ 4.3). `number` — номер абзаца для сообщения (с 1). Возвращает
    /// объём текста абзаца в байтах UTF-8.
    pub(crate) fn validate(
        &self,
        geometry: &PageGeometry,
        number: usize,
    ) -> Result<usize, LayoutError> {
        let p = self;
        let content_w = geometry.content_width();
        let page_h = geometry.height_emu;
        let bad = |what: &str| {
            Err(LayoutError::InvalidArgument(format!(
                "абзац № {number}: {what}"
            )))
        };
        if p.id.is_empty() || p.id.len() > MAX_ID_BYTES {
            return bad("идентификатор должен быть непустым и не длиннее 64 символов");
        }
        if !(1..=MAX_LINE_SPACING_240).contains(&p.line_spacing240) {
            return bad("межстрочный интервал вне диапазона 1…2400");
        }
        if !(0..=page_h).contains(&p.space_before_emu) || !(0..=page_h).contains(&p.space_after_emu)
        {
            return bad("интервал до или после абзаца вне диапазона");
        }
        // Выступ (отрицательный отступ) — не левее края листа; отступ — меньше ширины текста.
        if p.first_line_indent_emu < -geometry.margin_left_emu
            || p.first_line_indent_emu >= content_w
        {
            return bad("абзацный отступ выходит за пределы листа или ширины текста");
        }
        if p.runs.len() > MAX_RUNS_PER_PARAGRAPH {
            return bad("слишком много фрагментов в абзаце");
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
        Ok(total)
    }
}

/// Строка на странице.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineBox {
    pub paragraph_id: String,
    /// Начало строки в тексте абзаца, UTF-16 code units.
    pub start: u32,
    /// Конец строки (не включая), UTF-16. Диапазоны строк абзаца идут подряд и покрывают весь
    /// текст; пробелы в конце строки входят в диапазон, но не в ширину.
    pub end: u32,
    /// Конец видимой части строки, UTF-16: `end` без висячих пробелов и принудительных
    /// разрывов в конце (`start <= bodyEnd <= end`). Интерфейс рисует `[start, bodyEnd)`,
    /// чтобы не повторять правила висячих символов ядра (S0-22).
    pub body_end: u32,
    /// Левый край строки от левого края страницы.
    pub x_emu: Emu,
    /// Верх строки от верхнего края страницы (`topEmu + heightEmu` — низ строки).
    pub top_emu: Emu,
    /// Базовая линия от верхнего края страницы.
    pub baseline_emu: Emu,
    /// Ширина строки без висячих пробелов, с учётом добавки на пробелы при выравнивании по
    /// ширине и знака дефиса при разрыве на мягком переносе (`hyphen`).
    ///
    /// Единственный случай, когда строка шире поля: один кластер (символ) шире всей строки —
    /// он ставится в строку один и выходит за правое поле, текст не масштабируется
    /// (так же поступает Word).
    pub width_emu: Emu,
    pub height_emu: Emu,
    /// Добавка к каждому пробелу U+0020 строки (выравнивание по ширине), иначе 0.
    pub extra_word_spacing_emu: Emu,
    /// Строка разорвана на мягком переносе U+00AD: в её конце рисуется дефис «-».
    /// Только при реальном разрыве (не в конце абзаца, не перед принудительным разрывом
    /// и не перед пробелом).
    pub hyphen: bool,
    /// Только у пустой строки (`start == end`): шрифт, по которому ядро посчитало её высоту
    /// и базовую линию. Это шрифт символа в этой позиции, у пустой строки после
    /// принудительного разрыва в конце абзаца — шрифт последнего символа, у пустого абзаца —
    /// strut абзаца. Интерфейс ставит его на пустую строку, чтобы высота строки и курсора
    /// совпала с раскладкой (S0-23).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub empty_font: Option<LineFont>,
}

/// Шрифт после подстановки (ADR-0002 п. 3): поставляемая гарнитура, кегль и начертание
/// выбранного файла.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineFont {
    /// Поставляемая гарнитура, например «PT Astra Serif».
    pub layout_family: String,
    /// Кегль в полупунктах (28 = 14 пт).
    pub size_half_pt: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Инкрементальный пересчёт (ADR-0001, вариант C1): изменения абзацев открытого сеанса
/// раскладки.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutPatch {
    /// Сеанс из ответа на открытие документа.
    pub session_id: String,
    /// Новые и изменённые абзацы (целиком).
    pub upsert: Vec<ParagraphInput>,
    /// Удалённые абзацы.
    pub remove: Vec<String>,
    /// Актуальный порядок id всех абзацев. `null` — порядок не менялся: тогда в `upsert`
    /// только уже существующие абзацы, а `remove` пуст (не передаём список всех id на
    /// каждое нажатие клавиши).
    pub order: Option<Vec<String>>,
}

/// Ответ на [`LayoutPatch`].
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutDelta {
    /// Изменившиеся страницы по возрастанию индекса; первая — первая изменённая. Страницы,
    /// которые не изменились, не передаются; страницы с индексом `>= pageCount` удалены.
    pub changed_pages: Vec<PageLayout>,
    pub page_count: u32,
    /// Сколько абзацев пересчитано заново (не найдено в кэше по хэшу абзаца).
    pub shaped_paragraphs: u32,
    pub timings: Timings,
}

/// Страница.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageLayout {
    pub index: u32,
    pub lines: Vec<LineBox>,
}

/// Время этапов раскладки, микросекунды (для K3/K4). В снимки не входит.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    pub shaping_us: u32,
    pub breaking_us: u32,
    pub total_us: u32,
}

/// Результат раскладки.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutResult {
    pub engine_version: String,
    pub font_set_hash: String,
    pub pages: Vec<PageLayout>,
    pub timings: Timings,
}
