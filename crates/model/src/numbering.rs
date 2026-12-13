//! Номера СЕ и подсчёт абзацев (MODEL-3…MODEL-6, ED-3, NUM-2; план этапа 1, S1-06).
//!
//! Модель хранит порядок СЕ и готовый текст номера ([`crate::CeNumber::text`]), но не номера
//! абзацев (риск R-10): здесь — чистые функции форматирования, разбора и подсчёта, которые
//! можно менять без миграции формата.
//!
//! Принятые толкования норм (Приказ Минюста № 222):
//! - п. 19: подпункты нумеруются строчными буквами русского алфавита; «если подпунктов больше,
//!   чем букв, используется цифровая нумерация». Ряд — как у Word (ADR-0008 п. 2.4): 29 букв
//!   без «ё», «й», «ъ», «ь». По умолчанию, как у Word, после «я» идут «аа», «бб»; только при
//!   настройке «цифры» ([`LettersOverflow::Digits`]) `next_*` после последней буквы даёт
//!   [`NumberError::Overflow`], а переход на цифры делает вызывающий. Ряд задаёт
//!   [`NumberingRules`] (S1-06a).
//! - п. 53: номер-вставка «5(1)»; каноническая запись — со скобками, надстрочный «5¹»
//!   (`InsertStyle::Superscript`) — вид отображения. П. 53 относится к любым СЕ, поэтому основа
//!   вставки может быть не только арабской: «в(1)», «IV(1)», «а¹» (ряд основы — в
//!   [`Label::Insert::base_format`], в модели — `CeNumber::insert_base_format`). При разборе
//!   без явного ряда основа определяется по знакам. Общее правило для неоднозначных записей:
//!   прописная запись, допустимая как римская (включая C, D, L, M, II…), — римская; строчная,
//!   допустимая как латинская («i», «v», «x»), — латинская; иначе по порядку: десятичная,
//!   русская, латинская, римская. Для номеров модели ряд известен — [`parse_number`] его не
//!   угадывает; [`parse_insert_with`] — то же для строки.
//! - п. 21, 37 и MODEL-6: абзацы нумеруются внутри СЕ, первым считается тот абзац, с которого
//!   начинается СЕ (в модели это первый потомок-`paragraph`). Прочие потомки (подпункты и др.)
//!   не считаются, но порядок абзацев не нарушают.
//! - п. 9 и MODEL-5: преамбула в подсчёт не входит. MODEL-4 и п. 47 пп. 3: утратившие силу
//!   (`repealed`) абзацы считаются, номера последующих не меняются. Исключённые (`excluded`)
//!   абзацы не считаются: «при исключении абзацев из акта, не вступившего в силу, пересчет
//!   абзацев осуществляется» (п. 47 пп. 3), поэтому последующие абзацы сдвигаются.
//! - Позиционный подсчёт верен при соблюдении п. 47 пп. 1–2 и п. 52 абз. 2: абзацы
//!   добавляются только в конец СЕ, а вставка абзаца в середину — только новой редакцией СЕ.
//!   Контроль этого правила — не здесь (этап 4, проверки VAL).
//! - Абзацы вне СЕ-родителя (прямо в `body`) и в ячейках таблиц не нумеруются.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Ce, CeId, CeKind, CeNumber, CeStatus, Document};
pub use crate::{InsertStyle, NumberFormat};

/// Алфавит русских букв подпунктов (S1-06a; решение заказчика 13.12.2026).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RussianAlphabet {
    /// Ряд Word, 29 букв: без «ё», «й», «ъ», «ь» («ы» входит).
    #[default]
    Word,
    /// 28 букв: ряд Word без «ы».
    WithoutYeru,
}

/// Что идёт после последней буквы ряда (п. 19 Приказа № 222).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LettersOverflow {
    /// «аа», «бб»… как у Word.
    #[default]
    Doubled,
    /// Цифровая нумерация (п. 19): `next_*` после последней буквы даёт `Overflow`.
    Digits,
}

/// Настройка ряда букв подпунктов документа: `Document.numbering` (S1-06a, ADR-0006).
/// Действует на `russianLower`/`russianUpper`, в том числе на основу вставки; латиница не
/// меняется.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NumberingRules {
    #[serde(default, skip_serializing_if = "is_default_value")]
    pub russian_alphabet: RussianAlphabet,
    #[serde(default, skip_serializing_if = "is_default_value")]
    pub letters_overflow: LettersOverflow,
}

fn is_default_value<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

impl NumberingRules {
    /// Объединение рядов для `validate()` и распознавания: ряд Word с удвоениями (= умолчание).
    /// Каждый алфавит — подмножество ряда Word (правило для будущих вариантов).
    pub const SUPERSET: Self = Self {
        russian_alphabet: RussianAlphabet::Word,
        letters_overflow: LettersOverflow::Doubled,
    };

    /// Умолчание (ряд Word, «аа»); при нём поле в `.rdk` не пишется.
    pub fn is_default(&self) -> bool {
        *self == Self::SUPERSET
    }

    /// Букв в русском ряду: 29 или 28.
    pub fn russian_len(self) -> u32 {
        self.alphabet().len() as u32
    }

    fn alphabet(self) -> &'static [char] {
        match self.russian_alphabet {
            RussianAlphabet::Word => &RUSSIAN_LETTERS,
            RussianAlphabet::WithoutYeru => &RUSSIAN_LETTERS_WITHOUT_YERU,
        }
    }

    fn max_repeat(self) -> u32 {
        match self.letters_overflow {
            LettersOverflow::Doubled => MAX_LETTER_REPEAT,
            LettersOverflow::Digits => 1,
        }
    }
}

/// Ошибка форматирования или разбора номера.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NumberError {
    /// Значение вне допустимого диапазона (ноль, римские > 3999, слишком длинный повтор букв).
    #[error("номер вне допустимого диапазона")]
    OutOfRange,
    /// Ряд букв исчерпан: по п. 19 Приказа № 222 дальше — цифровая нумерация.
    #[error("ряд букв исчерпан, нужна цифровая нумерация (п. 19 Приказа № 222)")]
    Overflow,
    /// Текст не разобран в этом формате.
    #[error("номер не разобран")]
    Parse,
    /// Формат номера без правил разбора (`other`) или значение не подходит формату.
    #[error("формат номера не поддерживается")]
    Unsupported,
    /// Запись допустима в объединении рядов, но не в ряду настройки документа («ы» при ряде
    /// без «ы», «аа» при настройке «цифры»); S1-06a.
    #[error("номер вне ряда, выбранного в настройках документа")]
    NotInSeries,
}

/// Числовое значение номера.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// Один уровень: «3», «IV», «б».
    Single(u32),
    /// Многоуровневый «2.3.1».
    Multi(Vec<u32>),
    /// Вставка «5(1)», «2.3(2)», «в(1)», «IV(1)» (п. 53).
    Insert {
        /// Ряд основы: десятичный (`Decimal` — один уровень, `DecimalMulti`), буквы, римские.
        base_format: NumberFormat,
        /// Значения основы: у однозначных рядов один элемент.
        base: Vec<u32>,
        /// Порядковый номер вставки с 1.
        n: u32,
    },
}

impl Label {
    /// Вставка; десятичная основа приводится к `DecimalMulti`, чтобы `parse(format(x)) == x`.
    pub fn insert(base_format: NumberFormat, base: Vec<u32>, n: u32) -> Self {
        Label::Insert {
            base_format: canonical_base_format(base_format),
            base,
            n,
        }
    }
}

/// Составные части разобранной вставки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertParts {
    pub base_format: NumberFormat,
    pub base: Vec<u32>,
    pub n: u32,
    pub style: InsertStyle,
}

/// Букв в ряду русского алфавита у Word (для настройки — [`NumberingRules::russian_len`]).
pub const RUSSIAN_LEN: u32 = 29;
/// Букв в латинском ряду.
pub const LATIN_LEN: u32 = 26;
/// Наибольшее число повторов буквы («ааааааааа»), которое форматируем и разбираем.
pub const MAX_LETTER_REPEAT: u32 = 9;
/// Наибольшее римское число.
pub const MAX_ROMAN: u32 = 3999;
/// Наибольшее число уровней многоуровневого номера («1.1.1.1.1.1.1.1.1»).
pub const MAX_LEVELS: usize = 9;

/// Ряд русских букв Word (ADR-0008 п. 2.4): без «ё», «й», «ъ», «ь».
pub const RUSSIAN_LETTERS: [char; 29] = [
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с', 'т', 'у',
    'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ы', 'э', 'ю', 'я',
];
/// Ряд без «ы» (S1-06a): 28 букв, …щ, э, ю, я.
pub const RUSSIAN_LETTERS_WITHOUT_YERU: [char; 28] = [
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с', 'т', 'у',
    'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'э', 'ю', 'я',
];
const LATIN_LETTERS: [char; 26] = [
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z',
];
const ROMAN: [(u32, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];
const SUPERSCRIPT: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

// ---------- десятичные ----------

/// «3» (п. 17–18).
pub fn format_decimal(n: u32) -> Result<String, NumberError> {
    if n == 0 {
        return Err(NumberError::OutOfRange);
    }
    Ok(n.to_string())
}

/// Разбор «3»: только ASCII-цифры, без ведущих нулей, значение ≥ 1.
pub fn parse_decimal(s: &str) -> Result<u32, NumberError> {
    if s.is_empty() || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NumberError::Parse);
    }
    s.parse::<u32>().map_err(|_| NumberError::Parse)
}

/// «2.3.1»: от 1 до [`MAX_LEVELS`] уровней.
pub fn format_multi(parts: &[u32]) -> Result<String, NumberError> {
    if parts.is_empty() || parts.len() > MAX_LEVELS {
        return Err(NumberError::OutOfRange);
    }
    let v: Result<Vec<String>, _> = parts.iter().map(|&p| format_decimal(p)).collect();
    Ok(v?.join("."))
}

/// Разбор «2.3.1» (один уровень тоже допустим); больше [`MAX_LEVELS`] уровней — `Parse`.
pub fn parse_multi(s: &str) -> Result<Vec<u32>, NumberError> {
    let parts: Vec<&str> = s.split('.').take(MAX_LEVELS + 1).collect();
    if parts.len() > MAX_LEVELS {
        return Err(NumberError::Parse);
    }
    parts.into_iter().map(parse_decimal).collect()
}

// ---------- римские ----------

/// «IV» / «iv», 1…3999.
pub fn format_roman(n: u32, upper: bool) -> Result<String, NumberError> {
    if n == 0 || n > MAX_ROMAN {
        return Err(NumberError::OutOfRange);
    }
    let mut rest = n;
    let mut out = String::new();
    for (v, s) in ROMAN {
        while rest >= v {
            out.push_str(s);
            rest -= v;
        }
    }
    Ok(if upper { out } else { out.to_lowercase() })
}

/// Разбор римского числа; недопустимые записи («IIII», «VX», смешанный регистр) отвергаются
/// сверкой с канонической формой.
pub fn parse_roman(s: &str, upper: bool) -> Result<u32, NumberError> {
    if s.is_empty() {
        return Err(NumberError::Parse);
    }
    let canon = if upper {
        s.to_owned()
    } else {
        s.to_uppercase()
    };
    let mut total = 0u32;
    let mut prev = 0u32;
    for ch in canon.chars().rev() {
        let v = match ch {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return Err(NumberError::Parse),
        };
        if v < prev {
            total = total.checked_sub(v).ok_or(NumberError::Parse)?;
        } else {
            total += v;
            prev = v;
        }
        if total > MAX_ROMAN {
            return Err(NumberError::Parse);
        }
    }
    if format_roman(total, upper).as_deref() == Ok(s) {
        Ok(total)
    } else {
        Err(NumberError::Parse)
    }
}

// ---------- буквы ----------

fn format_letters(
    n: u32,
    alphabet: &[char],
    upper: bool,
    max_repeat: u32,
) -> Result<String, NumberError> {
    let len = alphabet.len() as u32;
    if n == 0 || (n - 1) / len >= max_repeat {
        return Err(NumberError::OutOfRange);
    }
    let c = alphabet[((n - 1) % len) as usize];
    let c = if upper {
        c.to_uppercase().next().unwrap_or(c)
    } else {
        c
    };
    Ok(std::iter::repeat_n(c, ((n - 1) / len + 1) as usize).collect())
}

/// Разбор повтора одной буквы; результат сверяется с канонической формой, поэтому
/// посторонние символы с «особым» регистром («İ» U+0130, «K» U+212A) не проходят.
fn parse_letters(
    s: &str,
    alphabet: &[char],
    upper: bool,
    max_repeat: u32,
) -> Result<u32, NumberError> {
    // Не более max_repeat + 1 символов: длинную строку целиком не обходим.
    let chars: Vec<char> = s.chars().take(max_repeat as usize + 1).collect();
    let first = *chars.first().ok_or(NumberError::Parse)?;
    if chars.len() > max_repeat as usize || chars.iter().any(|&c| c != first) {
        return Err(NumberError::Parse);
    }
    let lower = first.to_lowercase().next().unwrap_or(first);
    let idx = alphabet
        .iter()
        .position(|&c| c == lower)
        .ok_or(NumberError::Parse)? as u32;
    let n = (chars.len() as u32 - 1) * alphabet.len() as u32 + idx + 1;
    if format_letters(n, alphabet, upper, max_repeat).as_deref() == Ok(s) {
        Ok(n)
    } else {
        Err(NumberError::Parse)
    }
}

/// «а», «б»… (п. 19 Приказа № 222); после последней буквы — «аа», «бб» как у Word (настройка
/// «удвоенные») или `OutOfRange` (настройка «цифры»: переход на цифры делает вызывающий).
pub fn format_russian(n: u32, upper: bool, rules: NumberingRules) -> Result<String, NumberError> {
    format_letters(n, rules.alphabet(), upper, rules.max_repeat())
}

/// Разбор русской буквы по настройке документа. Запись, допустимая в объединении рядов
/// ([`NumberingRules::SUPERSET`]), но не в выбранном ряду, — [`NumberError::NotInSeries`].
pub fn parse_russian(s: &str, upper: bool, rules: NumberingRules) -> Result<u32, NumberError> {
    match parse_letters(s, rules.alphabet(), upper, rules.max_repeat()) {
        Err(NumberError::Parse) if !rules.is_default() => {
            let sup = NumberingRules::SUPERSET;
            if parse_letters(s, sup.alphabet(), upper, sup.max_repeat()).is_ok() {
                Err(NumberError::NotInSeries)
            } else {
                Err(NumberError::Parse)
            }
        }
        r => r,
    }
}

/// «a», «b»… ; после «z» — «aa», «bb».
pub fn format_latin(n: u32, upper: bool) -> Result<String, NumberError> {
    format_letters(n, &LATIN_LETTERS, upper, MAX_LETTER_REPEAT)
}

/// Разбор латинской буквы, включая удвоенные.
pub fn parse_latin(s: &str, upper: bool) -> Result<u32, NumberError> {
    parse_letters(s, &LATIN_LETTERS, upper, MAX_LETTER_REPEAT)
}

// ---------- вставки ----------

/// Десятичная основа хранится одним рядом — `DecimalMulti` (`Decimal` приводится к нему).
fn canonical_base_format(f: NumberFormat) -> NumberFormat {
    if f == NumberFormat::Decimal {
        NumberFormat::DecimalMulti
    } else {
        f
    }
}

/// Ряды, допустимые для основы вставки.
fn base_format_ok(f: NumberFormat) -> bool {
    !matches!(f, NumberFormat::Insert | NumberFormat::Other)
}

/// Текст основы в ряду `f`; у однозначных рядов — ровно один элемент.
fn format_base(
    f: NumberFormat,
    base: &[u32],
    rules: NumberingRules,
) -> Result<String, NumberError> {
    if !base_format_ok(f) {
        return Err(NumberError::Unsupported);
    }
    if f == NumberFormat::DecimalMulti {
        return format_multi(base);
    }
    match base {
        [n] => format_label(f, &Label::Single(*n), rules),
        _ => Err(NumberError::OutOfRange),
    }
}

fn parse_base(f: NumberFormat, s: &str, rules: NumberingRules) -> Result<Vec<u32>, NumberError> {
    match parse_label(f, s, rules)? {
        Label::Single(n) => Ok(vec![n]),
        Label::Multi(p) => Ok(p),
        Label::Insert { .. } => Err(NumberError::Unsupported),
    }
}

/// Порядок определения ряда основы, когда он неизвестен (см. doc модуля).
const BASE_GUESS: [NumberFormat; 7] = [
    NumberFormat::DecimalMulti,
    NumberFormat::RussianLower,
    NumberFormat::RussianUpper,
    NumberFormat::LatinLower,
    NumberFormat::RomanUpper,
    NumberFormat::LatinUpper,
    NumberFormat::RomanLower,
];

fn parse_base_any(s: &str, rules: NumberingRules) -> Result<(NumberFormat, Vec<u32>), NumberError> {
    let mut not_in_series = false;
    for f in BASE_GUESS {
        match parse_base(f, s, rules) {
            Ok(b) => return Ok((f, b)),
            Err(NumberError::NotInSeries) => not_in_series = true,
            Err(_) => {}
        }
    }
    Err(if not_in_series {
        NumberError::NotInSeries
    } else {
        NumberError::Parse
    })
}

/// Каноническая запись вставки с десятичной основой «5(1)» / «2.3(2)» (п. 53).
pub fn format_insert(base: &[u32], n: u32) -> Result<String, NumberError> {
    format_insert_of(
        NumberFormat::DecimalMulti,
        base,
        n,
        InsertStyle::Brackets,
        NumberingRules::SUPERSET,
    )
}

/// Запись вставки с десятичной основой в заданном виде: «5(1)» или «5¹» (`insert_style`, ED-3).
pub fn format_insert_styled(
    base: &[u32],
    n: u32,
    style: InsertStyle,
) -> Result<String, NumberError> {
    format_insert_of(
        NumberFormat::DecimalMulti,
        base,
        n,
        style,
        NumberingRules::SUPERSET,
    )
}

/// Запись вставки с основой любого ряда: «в(1)», «IV¹».
pub fn format_insert_of(
    base_format: NumberFormat,
    base: &[u32],
    n: u32,
    style: InsertStyle,
    rules: NumberingRules,
) -> Result<String, NumberError> {
    let b = format_base(base_format, base, rules)?;
    match style {
        InsertStyle::Brackets => Ok(format!("{b}({})", format_decimal(n)?)),
        InsertStyle::Superscript => {
            let sup: String = format_decimal(n)?
                .bytes()
                .map(|d| SUPERSCRIPT[usize::from(d - b'0')])
                .collect();
            Ok(format!("{b}{sup}"))
        }
    }
}

/// Разделяет запись вставки на основу и номер; основа — как есть.
fn split_insert(s: &str) -> Result<(&str, u32, InsertStyle), NumberError> {
    if let Some(body) = s.strip_suffix(')') {
        let (base, n) = body.split_once('(').ok_or(NumberError::Parse)?;
        return Ok((base, parse_decimal(n)?, InsertStyle::Brackets));
    }
    // Надстрочный: хвост из надстрочных цифр.
    let tail_start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| SUPERSCRIPT.contains(c))
        .last()
        .map(|(i, _)| i)
        .ok_or(NumberError::Parse)?;
    let digits: String = s[tail_start..]
        .chars()
        .filter_map(|c| SUPERSCRIPT.iter().position(|&x| x == c))
        .map(|d| char::from(b'0' + d as u8))
        .collect();
    Ok((
        &s[..tail_start],
        parse_decimal(&digits)?,
        InsertStyle::Superscript,
    ))
}

/// Разбор вставки с десятичной основой в любой из двух записей.
pub fn parse_insert(s: &str) -> Result<(Vec<u32>, u32, InsertStyle), NumberError> {
    let (base, n, style) = split_insert(s)?;
    Ok((parse_multi(base)?, n, style))
}

/// Разбор вставки, когда ряд основы известен.
/// Десятичная основа всегда возвращается как `DecimalMulti` (каноническая форма).
pub fn parse_insert_with(
    base_format: NumberFormat,
    s: &str,
    rules: NumberingRules,
) -> Result<InsertParts, NumberError> {
    let (base, n, style) = split_insert(s)?;
    let base_format = canonical_base_format(base_format);
    Ok(InsertParts {
        base_format,
        base: parse_base(base_format, base, rules)?,
        n,
        style,
    })
}

/// Разбор вставки с определением ряда основы по знакам (порядок — в doc модуля).
///
/// Только для распознавания при импорте; для номеров модели — [`parse_number`] (ряд основы
/// там известен, а не угадывается).
pub fn parse_insert_any(s: &str, rules: NumberingRules) -> Result<InsertParts, NumberError> {
    let (base, n, style) = split_insert(s)?;
    let (base_format, base) = parse_base_any(base, rules)?;
    Ok(InsertParts {
        base_format,
        base,
        n,
        style,
    })
}

/// Следующая вставка в каноническом виде: «5» → «5(1)», «5(1)» → «5(2)», «в» → «в(1)»,
/// «IV¹» → «IV(2)». Ряд основы определяется по знакам.
pub fn next_insert(label: &str, rules: NumberingRules) -> Result<String, NumberError> {
    match parse_insert_any(label, rules) {
        Ok(p) => format_insert_of(
            p.base_format,
            &p.base,
            p.n.checked_add(1).ok_or(NumberError::OutOfRange)?,
            InsertStyle::Brackets,
            rules,
        ),
        Err(_) => {
            let (f, base) = parse_base_any(label, rules)?;
            format_insert_of(f, &base, 1, InsertStyle::Brackets, rules)
        }
    }
}

// ---------- общий интерфейс по формату ----------

/// Текст номера по значению и формату (без знака после номера — он в `CeNumber.suffix`).
/// Вставки пишутся канонически — «5(1)».
pub fn format_label(
    format: NumberFormat,
    label: &Label,
    rules: NumberingRules,
) -> Result<String, NumberError> {
    match (format, label) {
        (NumberFormat::Decimal, Label::Single(n)) => format_decimal(*n),
        (NumberFormat::DecimalMulti, Label::Multi(p)) => format_multi(p),
        (NumberFormat::RussianLower, Label::Single(n)) => format_russian(*n, false, rules),
        (NumberFormat::RussianUpper, Label::Single(n)) => format_russian(*n, true, rules),
        (NumberFormat::LatinLower, Label::Single(n)) => format_latin(*n, false),
        (NumberFormat::LatinUpper, Label::Single(n)) => format_latin(*n, true),
        (NumberFormat::RomanUpper, Label::Single(n)) => format_roman(*n, true),
        (NumberFormat::RomanLower, Label::Single(n)) => format_roman(*n, false),
        (
            NumberFormat::Insert,
            Label::Insert {
                base_format,
                base,
                n,
            },
        ) => format_insert_of(*base_format, base, *n, InsertStyle::Brackets, rules),
        _ => Err(NumberError::Unsupported),
    }
}

/// Разбор текста номера в заданном формате. Для `Insert` принимает обе записи, ряд основы
/// определяется по знакам ([`parse_insert_any`]). Для `Insert` — только для распознавания
/// при импорте; для номеров модели — [`parse_number`].
pub fn parse_label(
    format: NumberFormat,
    s: &str,
    rules: NumberingRules,
) -> Result<Label, NumberError> {
    Ok(match format {
        NumberFormat::Decimal => Label::Single(parse_decimal(s)?),
        NumberFormat::DecimalMulti => Label::Multi(parse_multi(s)?),
        NumberFormat::RussianLower => Label::Single(parse_russian(s, false, rules)?),
        NumberFormat::RussianUpper => Label::Single(parse_russian(s, true, rules)?),
        NumberFormat::LatinLower => Label::Single(parse_latin(s, false)?),
        NumberFormat::LatinUpper => Label::Single(parse_latin(s, true)?),
        NumberFormat::RomanUpper => Label::Single(parse_roman(s, true)?),
        NumberFormat::RomanLower => Label::Single(parse_roman(s, false)?),
        NumberFormat::Insert => {
            let p = parse_insert_any(s, rules)?;
            Label::Insert {
                base_format: p.base_format,
                base: p.base,
                n: p.n,
            }
        }
        NumberFormat::Other => return Err(NumberError::Unsupported),
    })
}

/// Разбор номера модели: для `Insert` ряд основы берётся из `insert_base_format` (нет поля —
/// десятичная основа), иначе по `format`. В отличие от [`parse_label`] не угадывает ряд:
/// «C(1)» при `romanUpper`-основе — римское 100, при `latinUpper` — «C».
pub fn parse_number(n: &CeNumber, rules: NumberingRules) -> Result<Label, NumberError> {
    if n.format == NumberFormat::Insert {
        let p = parse_insert_with(
            n.insert_base_format.unwrap_or(NumberFormat::DecimalMulti),
            &n.text,
            rules,
        )?;
        Ok(Label::insert(p.base_format, p.base, p.n))
    } else {
        parse_label(n.format, &n.text, rules)
    }
}

/// Следующее значение в ряду. У русских букв после «я» — «аа» (умолчание) или
/// [`NumberError::Overflow`] при настройке «цифры» (п. 19; переход делает вызывающий), за
/// пределом повторов — `OutOfRange`; у латинских после «z» — `Overflow`; у римских
/// после 3999 — `OutOfRange`. Для `Insert` — следующая вставка той же основы.
pub fn next_label(
    format: NumberFormat,
    label: &Label,
    rules: NumberingRules,
) -> Result<Label, NumberError> {
    // Проверка соответствия формату — через форматирование текущего значения.
    format_label(format, label, rules)?;
    let inc = |n: u32| n.checked_add(1).ok_or(NumberError::OutOfRange);
    Ok(match (format, label) {
        (NumberFormat::RussianLower | NumberFormat::RussianUpper, Label::Single(n)) => {
            let next = inc(*n)?;
            match rules.letters_overflow {
                // «Цифры»: после последней буквы ряда — цифровая нумерация (п. 19).
                LettersOverflow::Digits if *n >= rules.russian_len() => {
                    return Err(NumberError::Overflow);
                }
                // «Удвоенные»: «я» → «аа»; за пределом повторов — OutOfRange.
                _ => {
                    format_label(format, &Label::Single(next), rules)?;
                }
            }
            Label::Single(next)
        }
        (NumberFormat::LatinLower | NumberFormat::LatinUpper, Label::Single(n)) => {
            if *n >= LATIN_LEN {
                return Err(NumberError::Overflow);
            }
            Label::Single(n + 1)
        }
        (_, Label::Single(n)) => {
            let next = inc(*n)?;
            format_label(format, &Label::Single(next), rules)?;
            Label::Single(next)
        }
        (_, Label::Multi(p)) => {
            let mut p = p.clone();
            if let Some(last) = p.last_mut() {
                *last = inc(*last)?;
            }
            Label::Multi(p)
        }
        (
            _,
            Label::Insert {
                base_format,
                base,
                n,
            },
        ) => Label::Insert {
            base_format: *base_format,
            base: base.clone(),
            n: inc(*n)?,
        },
    })
}

/// Следующий номер текстом: «а» → «б», «2.3» → «2.4», «IV» → «V».
pub fn next_text(
    format: NumberFormat,
    s: &str,
    rules: NumberingRules,
) -> Result<String, NumberError> {
    let cur = parse_label(format, s, rules)?;
    format_label(format, &next_label(format, &cur, rules)?, rules)
}

// ---------- настройка ряда: проверки и распознавание (S1-06a) ----------

/// СЕ, номера которых допустимы в объединении рядов (иначе `validate()` отклонил бы документ),
/// но не соответствуют `doc.numbering` («ы)» при ряде без «ы», «аа)» при «цифрах»). Мягкая
/// проверка для интерфейса и VAL (этап 4), а не нарушение инварианта (ADR-0006, «Уточнения
/// S1-06a»). Порядок — порядок обхода документа.
pub fn rule_mismatches(doc: &Document) -> Vec<CeId> {
    let mut out = Vec::new();
    if doc.numbering.is_default() {
        return out;
    }
    doc.walk(&mut |ce, _| {
        if let Some(n) = &ce.number
            && n.format != NumberFormat::Other
            && parse_number(n, NumberingRules::SUPERSET).is_ok()
            && parse_number(n, doc.numbering).is_err()
        {
            out.push(ce.id);
        }
    });
    out
}

/// Результат [`infer_letter_rules`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LetterRulesGuess {
    pub rules: NumberingRules,
    /// Признаки противоречат друг другу («щ, э» в одном списке и «ы» в другом): взято
    /// умолчание, нужна находка PARSE-3 `letterSeriesMixed`.
    pub conflict: bool,
}

/// Русская буква номера «а», «бб», «Я»: `(буква в нижнем регистре, число повторов)`.
fn russian_letter(s: &str) -> Option<(char, usize)> {
    let mut it = s.chars();
    let first = it.next()?;
    let count = 1 + it.clone().count();
    if it.any(|c| c != first) {
        return None;
    }
    let lower = first.to_lowercase().next()?;
    RUSSIAN_LETTERS.contains(&lower).then_some((lower, count))
}

/// Вывод настройки ряда из ручных номеров документа (S1-15): `lists` — тексты номеров
/// соседних СЕ одного списка по порядку. Есть «ы» — Word; в каком-либо списке за «щ» сразу
/// идёт «э» и «ы» нигде нет — «без ы»; оба признака — конфликт и умолчание. «Удвоенные»
/// — умолчание (с удвоениями или без), «цифры» из документа не выводятся (неотличимы).
pub fn infer_letter_rules<'a>(lists: impl IntoIterator<Item = &'a [&'a str]>) -> LetterRulesGuess {
    let (mut yeru, mut skip) = (false, false);
    for list in lists {
        let letters: Vec<Option<(char, usize)>> = list.iter().map(|s| russian_letter(s)).collect();
        yeru |= letters.iter().flatten().any(|(c, _)| *c == 'ы');
        skip |= letters
            .windows(2)
            .any(|w| matches!(w, [Some(('щ', a)), Some(('э', b))] if a == b));
    }
    let rules = NumberingRules {
        russian_alphabet: if skip && !yeru {
            RussianAlphabet::WithoutYeru
        } else {
            RussianAlphabet::Word
        },
        letters_overflow: LettersOverflow::Doubled,
    };
    LetterRulesGuess {
        rules,
        conflict: yeru && skip,
    }
}

// ---------- подсчёт абзацев ----------

/// Виды СЕ, абзацы которых считаются (п. 21, 37; MODEL-5: преамбула исключена).
fn counts_paragraphs(kind: CeKind) -> bool {
    matches!(
        kind,
        CeKind::Section | CeKind::Point | CeKind::Subpoint | CeKind::Appendix
    )
}

/// Номера абзацев внутри СЕ `parent`: `(id абзаца, номер с 1)`. Первый абзац — первый потомок
/// вида `paragraph` самой СЕ (MODEL-6, п. 37). Утратившие силу считаются (MODEL-4, п. 47
/// пп. 3), исключённые — нет (п. 47 пп. 3, пересчёт), в результат они не входят.
/// Для преамбулы и прочих видов, не входящих в подсчёт, — пусто (MODEL-5).
pub fn paragraph_numbers(parent: &Ce) -> Vec<(CeId, u32)> {
    if !counts_paragraphs(parent.kind) {
        return Vec::new();
    }
    parent
        .children
        .iter()
        .filter(|c| c.kind == CeKind::Paragraph && c.status != CeStatus::Excluded)
        .zip(1u32..)
        .map(|(c, n)| (c.id, n))
        .collect()
}

/// Число абзацев СЕ (без исключённых).
pub fn count_paragraphs(parent: &Ce) -> usize {
    paragraph_numbers(parent).len()
}

/// Номера всех абзацев документа (основной текст): абзац → номер внутри своей СЕ.
/// Абзацы преамбулы, колонтитулов, сносок, ячеек таблиц, исключённые и абзацы прямо в корне
/// `body` в карту не попадают. Обход итеративный (глубина не ограничена стеком).
pub fn document_paragraph_numbers(doc: &Document) -> BTreeMap<CeId, u32> {
    let mut out = BTreeMap::new();
    let mut stack: Vec<&Ce> = doc.body.iter().collect();
    while let Some(ce) = stack.pop() {
        out.extend(paragraph_numbers(ce));
        stack.extend(ce.children.iter());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CeStatus, IdSource, SeqIds};
    use proptest::prelude::*;

    fn rt(format: NumberFormat, label: Label) {
        let s = format_label(format, &label, NumberingRules::SUPERSET).unwrap();
        assert_eq!(
            parse_label(format, &s, NumberingRules::SUPERSET).unwrap(),
            label,
            "{s}"
        );
    }

    #[test]
    fn russian_series() {
        assert_eq!(
            format_russian(1, false, NumberingRules::SUPERSET).unwrap(),
            "а"
        );
        assert_eq!(
            format_russian(6, false, NumberingRules::SUPERSET).unwrap(),
            "е"
        );
        assert_eq!(
            format_russian(7, false, NumberingRules::SUPERSET).unwrap(),
            "ж"
        ); // «ё» пропущена
        assert_eq!(
            format_russian(10, false, NumberingRules::SUPERSET).unwrap(),
            "к"
        ); // «й» пропущена
        assert_eq!(
            format_russian(11, false, NumberingRules::SUPERSET).unwrap(),
            "л"
        );
        assert_eq!(
            format_russian(29, false, NumberingRules::SUPERSET).unwrap(),
            "я"
        );
        assert_eq!(
            format_russian(30, false, NumberingRules::SUPERSET).unwrap(),
            "аа"
        );
        assert_eq!(
            format_russian(31, false, NumberingRules::SUPERSET).unwrap(),
            "бб"
        );
        assert_eq!(
            format_russian(58, false, NumberingRules::SUPERSET).unwrap(),
            "яя"
        );
        assert_eq!(
            format_russian(59, false, NumberingRules::SUPERSET).unwrap(),
            "ааа"
        );
        assert_eq!(
            format_russian(2, true, NumberingRules::SUPERSET).unwrap(),
            "Б"
        );
        assert_eq!(parse_russian("аа", false, NumberingRules::SUPERSET), Ok(30));
        assert_eq!(parse_russian("бб", false, NumberingRules::SUPERSET), Ok(31));
        assert_eq!(
            parse_russian("ё", false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
        assert_eq!(
            parse_russian("ь", false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
        assert_eq!(
            parse_russian("аб", false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
        assert_eq!(
            parse_russian("А", false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
        assert_eq!(
            parse_russian("а", true, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
        assert_eq!(
            parse_russian("", false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
    }

    #[test]
    fn russian_overflow_at_30th() {
        let f = NumberFormat::RussianLower;
        assert_eq!(next_text(f, "а", NumberingRules::SUPERSET).unwrap(), "б");
        assert_eq!(next_text(f, "э", NumberingRules::SUPERSET).unwrap(), "ю");
        assert_eq!(next_text(f, "ю", NumberingRules::SUPERSET).unwrap(), "я");
        // По умолчанию (как Word) после «я» — «аа»; Overflow только при настройке «цифры».
        assert_eq!(next_text(f, "я", NumberingRules::SUPERSET).unwrap(), "аа");
        let digits = NumberingRules {
            letters_overflow: LettersOverflow::Digits,
            ..NumberingRules::SUPERSET
        };
        assert_eq!(next_text(f, "я", digits), Err(NumberError::Overflow));
        assert_eq!(
            next_text(NumberFormat::LatinLower, "z", NumberingRules::SUPERSET),
            Err(NumberError::Overflow)
        );
    }

    #[test]
    fn roman() {
        assert_eq!(format_roman(4, true).unwrap(), "IV");
        assert_eq!(format_roman(1994, true).unwrap(), "MCMXCIV");
        assert_eq!(format_roman(3999, false).unwrap(), "mmmcmxcix");
        assert_eq!(format_roman(0, true), Err(NumberError::OutOfRange));
        assert_eq!(format_roman(4000, true), Err(NumberError::OutOfRange));
        for bad in ["IIII", "VX", "IC", "Iv", "", "MMMM", "ХІ"] {
            assert!(parse_roman(bad, true).is_err(), "{bad}");
        }
        assert_eq!(parse_roman("iv", false), Ok(4));
        assert!(parse_roman("IV", false).is_err());
        assert_eq!(
            next_text(NumberFormat::RomanUpper, "IV", NumberingRules::SUPERSET).unwrap(),
            "V"
        );
        assert_eq!(
            next_text(
                NumberFormat::RomanUpper,
                "MMMCMXCIX",
                NumberingRules::SUPERSET
            ),
            Err(NumberError::OutOfRange)
        );
    }

    #[test]
    fn decimal_multi() {
        assert_eq!(parse_multi("2.3.1"), Ok(vec![2, 3, 1]));
        for bad in ["", "2.", ".2", "2..3", "02", "0", "a", "2.3.", "1 .2"] {
            assert!(parse_multi(bad).is_err(), "{bad}");
        }
        assert_eq!(
            next_text(
                NumberFormat::DecimalMulti,
                "2.3.9",
                NumberingRules::SUPERSET
            )
            .unwrap(),
            "2.3.10"
        );
        assert_eq!(
            next_text(NumberFormat::Decimal, "9", NumberingRules::SUPERSET).unwrap(),
            "10"
        );
        assert_eq!(parse_decimal("99999999999"), Err(NumberError::Parse));
    }

    #[test]
    fn inserts() {
        assert_eq!(format_insert(&[5], 1).unwrap(), "5(1)");
        assert_eq!(
            format_insert_styled(&[5], 1, InsertStyle::Superscript).unwrap(),
            "5¹"
        );
        assert_eq!(
            format_insert_styled(&[2, 3], 12, InsertStyle::Superscript).unwrap(),
            "2.3¹²"
        );
        assert_eq!(
            parse_insert("5(1)"),
            Ok((vec![5], 1, InsertStyle::Brackets))
        );
        assert_eq!(
            parse_insert("5¹"),
            Ok((vec![5], 1, InsertStyle::Superscript))
        );
        assert_eq!(
            parse_insert("2.3¹²"),
            Ok((vec![2, 3], 12, InsertStyle::Superscript))
        );
        for bad in ["5", "5()", "(1)", "5(0)", "5(1", "¹", "5(a)", "5¹x"] {
            assert!(parse_insert(bad).is_err(), "{bad}");
        }
        assert_eq!(next_insert("5", NumberingRules::SUPERSET).unwrap(), "5(1)");
        assert_eq!(
            next_insert("5(1)", NumberingRules::SUPERSET).unwrap(),
            "5(2)"
        );
        assert_eq!(next_insert("5¹", NumberingRules::SUPERSET).unwrap(), "5(2)");
        assert_eq!(
            next_insert("5(9)", NumberingRules::SUPERSET).unwrap(),
            "5(10)"
        );
        assert!(next_insert("ё", NumberingRules::SUPERSET).is_err());
    }

    #[test]
    fn mismatch_and_other() {
        assert_eq!(
            format_label(
                NumberFormat::Decimal,
                &Label::Multi(vec![1]),
                NumberingRules::SUPERSET
            ),
            Err(NumberError::Unsupported)
        );
        assert_eq!(
            parse_label(NumberFormat::Other, "1", NumberingRules::SUPERSET),
            Err(NumberError::Unsupported)
        );
    }

    proptest! {
        #[test]
        fn roundtrip_all_series(n in 1u32..=3999, k in 1u32..=(29 * 9), parts in proptest::collection::vec(1u32..100_000, 1..5), m in 1u32..10_000) {
            rt(NumberFormat::Decimal, Label::Single(n));
            rt(NumberFormat::RomanUpper, Label::Single(n));
            rt(NumberFormat::RomanLower, Label::Single(n));
            rt(NumberFormat::RussianLower, Label::Single(k));
            rt(NumberFormat::RussianUpper, Label::Single(k));
            rt(NumberFormat::LatinLower, Label::Single(k.min(26 * 9)));
            rt(NumberFormat::DecimalMulti, Label::Multi(parts.clone()));
            rt(NumberFormat::Insert, Label::Insert { base_format: NumberFormat::DecimalMulti, base: parts.clone(), n: m });
            rt(NumberFormat::LatinUpper, Label::Single(k.min(26 * 9)));
            for (bf, bv) in [(NumberFormat::RussianLower, k), (NumberFormat::RussianUpper, k), (NumberFormat::LatinLower, k.min(26 * 9)), (NumberFormat::RomanUpper, n)] {
                let s = format_insert_of(bf, &[bv], m, InsertStyle::Brackets, NumberingRules::SUPERSET).unwrap();
                let p = parse_insert_with(bf, &s, NumberingRules::SUPERSET).unwrap();
                prop_assert_eq!((p.base_format, p.base, p.n), (bf, vec![bv], m));
            }
            let s = format_insert_styled(&parts, m, InsertStyle::Superscript).unwrap();
            prop_assert_eq!(parse_insert(&s).unwrap(), (parts, m, InsertStyle::Superscript));
        }

        #[test]
        fn next_is_successor(k in 1u32..29) {
            let f = NumberFormat::RussianLower;
            let next = next_label(f, &Label::Single(k), NumberingRules::SUPERSET).unwrap();
            prop_assert_eq!(next, Label::Single(k + 1));
        }

        #[test]
        fn parse_never_panics(s in "\\PC{0,12}") {
            for f in [NumberFormat::Decimal, NumberFormat::DecimalMulti, NumberFormat::RussianLower,
                NumberFormat::RomanUpper, NumberFormat::LatinLower, NumberFormat::Insert] {
                let _ = parse_label(f, &s, NumberingRules::SUPERSET);
            }
        }
    }

    // ---- подсчёт абзацев ----

    fn para(ids: &mut SeqIds) -> Ce {
        Ce::paragraph(ids.next_id(), vec![])
    }

    /// Пример п. 21: пункт 9 из трёх абзацев — «Отчет Подразделения…», «Отчет Учреждения…»,
    /// «Министерство рассматривает…».
    #[test]
    fn prikaz_p21_point_with_three_paragraphs() {
        let mut ids = SeqIds::new();
        let ps: Vec<Ce> = (0..3).map(|_| para(&mut ids)).collect();
        let want: Vec<CeId> = ps.iter().map(|p| p.id).collect();
        let point = Ce::with_children(ids.next_id(), CeKind::Point, ps);
        let got = paragraph_numbers(&point);
        assert_eq!(got, vec![(want[0], 1), (want[1], 2), (want[2], 3)]);
        assert_eq!(count_paragraphs(&point), 3);
    }

    /// Пример п. 21: подпункт «а)» с текстом и двумя абзацами-перечислениями — это
    /// абзацы 1, 2, 3 подпункта; подпункты соседних СЕ считаются отдельно.
    #[test]
    fn prikaz_p21_subpoint_paragraphs() {
        let mut ids = SeqIds::new();
        let ps: Vec<Ce> = (0..3).map(|_| para(&mut ids)).collect();
        let sub = Ce::with_children(ids.next_id(), CeKind::Subpoint, ps);
        let b = Ce::with_children(ids.next_id(), CeKind::Subpoint, vec![para(&mut ids)]);
        let head = para(&mut ids);
        let point = Ce::with_children(ids.next_id(), CeKind::Point, vec![head, sub, b]);
        assert_eq!(count_paragraphs(&point), 1);
        assert_eq!(count_paragraphs(&point.children[1]), 3);
        assert_eq!(paragraph_numbers(&point.children[2])[0].1, 1);
    }

    /// П. 37: «абзац двадцать пятый» — первым считается абзац, с которого начинается СЕ;
    /// утратившие силу считаются (MODEL-4), подпункты порядок не сбивают.
    #[test]
    fn prikaz_p37_first_is_own_paragraph_repealed_counted() {
        let mut ids = SeqIds::new();
        let mut children = Vec::new();
        for i in 0..30 {
            let mut p = para(&mut ids);
            if i == 4 {
                p.status = CeStatus::Repealed;
            }
            children.push(p);
            if i == 9 {
                children.push(Ce::with_children(ids.next_id(), CeKind::Subpoint, vec![]));
            }
        }
        let want = children
            .iter()
            .filter(|c| c.kind == CeKind::Paragraph)
            .nth(24)
            .unwrap()
            .id;
        let part = Ce::with_children(ids.next_id(), CeKind::Section, children);
        let nums = paragraph_numbers(&part);
        assert_eq!(nums.len(), 30);
        assert_eq!(nums[0].1, 1);
        assert_eq!(nums[24], (want, 25));
        assert_eq!(nums[4].1, 5);
    }

    #[test]
    fn preamble_not_counted() {
        let mut ids = SeqIds::new();
        let pre = Ce::with_children(ids.next_id(), CeKind::Preamble, vec![para(&mut ids)]);
        assert!(paragraph_numbers(&pre).is_empty());
        let point = Ce::with_children(ids.next_id(), CeKind::Point, vec![para(&mut ids)]);
        let mut doc = Document::new();
        let pid = point.children[0].id;
        let pre_p = pre.children[0].id;
        let loose = para(&mut ids);
        let loose_id = loose.id;
        doc.body = vec![pre, loose, point];
        let m = document_paragraph_numbers(&doc);
        assert_eq!(m.get(&pid), Some(&1));
        assert!(!m.contains_key(&pre_p));
        assert!(!m.contains_key(&loose_id));
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::{IdSource, SeqIds};

    #[test]
    fn letter_inserts_and_roman_inserts() {
        assert_eq!(next_insert("а", NumberingRules::SUPERSET).unwrap(), "а(1)");
        assert_eq!(
            next_insert("в(1)", NumberingRules::SUPERSET).unwrap(),
            "в(2)"
        );
        assert_eq!(next_insert("а¹", NumberingRules::SUPERSET).unwrap(), "а(2)");
        assert_eq!(
            next_insert("IV", NumberingRules::SUPERSET).unwrap(),
            "IV(1)"
        );
        assert_eq!(
            next_insert("IV(1)", NumberingRules::SUPERSET).unwrap(),
            "IV(2)"
        );
        assert_eq!(
            next_insert("IV¹", NumberingRules::SUPERSET).unwrap(),
            "IV(2)"
        );
        let p = parse_insert_any("в(1)", NumberingRules::SUPERSET).unwrap();
        assert_eq!(
            (p.base_format, p.base.clone(), p.n),
            (NumberFormat::RussianLower, vec![3], 1)
        );
        let p = parse_insert_any("IV¹", NumberingRules::SUPERSET).unwrap();
        assert_eq!(p.base_format, NumberFormat::RomanUpper);
        assert_eq!(p.style, InsertStyle::Superscript);
        assert_eq!(
            format_insert_of(
                NumberFormat::RussianLower,
                &[1],
                1,
                InsertStyle::Superscript,
                NumberingRules::SUPERSET
            )
            .unwrap(),
            "а¹"
        );
        // Явный ряд снимает неоднозначность «i» (латиница) и «I» (римское).
        let p =
            parse_insert_with(NumberFormat::RomanLower, "i(1)", NumberingRules::SUPERSET).unwrap();
        assert_eq!(p.base, vec![1]);
        let l = parse_label(NumberFormat::Insert, "в(1)", NumberingRules::SUPERSET).unwrap();
        assert_eq!(
            format_label(NumberFormat::Insert, &l, NumberingRules::SUPERSET).unwrap(),
            "в(1)"
        );
        assert!(
            format_insert_of(
                NumberFormat::Insert,
                &[1],
                1,
                InsertStyle::Brackets,
                NumberingRules::SUPERSET
            )
            .is_err()
        );
        assert!(
            format_insert_of(
                NumberFormat::RussianLower,
                &[1, 2],
                1,
                InsertStyle::Brackets,
                NumberingRules::SUPERSET
            )
            .is_err()
        );
        assert!(parse_insert_any("ё(1)", NumberingRules::SUPERSET).is_err());
    }

    #[test]
    fn latin_upper_and_canonical_letters() {
        assert_eq!(format_latin(2, true).unwrap(), "B");
        assert_eq!(
            next_text(NumberFormat::LatinUpper, "Y", NumberingRules::SUPERSET).unwrap(),
            "Z"
        );
        assert_eq!(
            next_text(NumberFormat::LatinUpper, "Z", NumberingRules::SUPERSET),
            Err(NumberError::Overflow)
        );
        assert_eq!(
            next_text(NumberFormat::RussianUpper, "Я", NumberingRules::SUPERSET).unwrap(),
            "АА"
        );
        for bad in ["\u{130}", "\u{212A}", "ß", "ǅ"] {
            assert!(parse_latin(bad, true).is_err(), "{bad:?}");
            assert!(parse_latin(bad, false).is_err(), "{bad:?}");
            assert!(
                parse_russian(bad, true, NumberingRules::SUPERSET).is_err(),
                "{bad:?}"
            );
        }
        assert_eq!(parse_russian("Я", true, NumberingRules::SUPERSET), Ok(29));
    }

    #[test]
    fn multi_levels_limit() {
        assert_eq!(parse_multi("1.2.3.4.5.6.7.8.9").unwrap().len(), 9);
        assert_eq!(parse_multi("1.2.3.4.5.6.7.8.9.10"), Err(NumberError::Parse));
        assert_eq!(format_multi(&[1; 10]), Err(NumberError::OutOfRange));
        assert_eq!(parse_multi(&"1.".repeat(100_000)), Err(NumberError::Parse));
        assert!(parse_russian(&"а".repeat(100_000), false, NumberingRules::SUPERSET).is_err());
    }

    #[test]
    fn excluded_paragraphs_are_not_counted() {
        let mut ids = SeqIds::new();
        let a = Ce::paragraph(ids.next_id(), vec![]);
        let mut b = Ce::paragraph(ids.next_id(), vec![]);
        b.status = CeStatus::Excluded;
        let mut r = Ce::paragraph(ids.next_id(), vec![]);
        r.status = CeStatus::Repealed;
        let c = Ce::paragraph(ids.next_id(), vec![]);
        let (ia, ic, ir) = (a.id, c.id, r.id);
        let pt = Ce::with_children(ids.next_id(), CeKind::Point, vec![a, b, r, c]);
        assert_eq!(paragraph_numbers(&pt), vec![(ia, 1), (ir, 2), (ic, 3)]);
    }

    #[test]
    fn document_map_section_point_subpoint_and_cells() {
        let mut ids = SeqIds::new();
        let mk = |ids: &mut SeqIds| Ce::paragraph(ids.next_id(), vec![]);
        let (p1, p2, p3) = (mk(&mut ids), mk(&mut ids), mk(&mut ids));
        let want = (p1.id, p2.id, p3.id);
        let sub = Ce::with_children(ids.next_id(), CeKind::Subpoint, vec![p3]);
        let pt = Ce::with_children(ids.next_id(), CeKind::Point, vec![p2, sub]);
        let cell_p = mk(&mut ids);
        let cell_id = cell_p.id;
        let mut row = Ce::new(ids.next_id(), CeKind::TableRow);
        row.cells = Some(vec![crate::Cell {
            grid_span: 1,
            v_merge: None,
            content: vec![cell_p],
        }]);
        let table = Ce::with_children(ids.next_id(), CeKind::Table, vec![row]);
        let sec = Ce::with_children(ids.next_id(), CeKind::Section, vec![p1, pt, table]);
        let mut doc = Document::new();
        doc.body = vec![sec];
        let m = document_paragraph_numbers(&doc);
        assert_eq!(m.get(&want.0), Some(&1));
        assert_eq!(m.get(&want.1), Some(&1));
        assert_eq!(m.get(&want.2), Some(&1));
        assert!(!m.contains_key(&cell_id));
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn parse_never_panics_all_formats() {
        for s in [
            "",
            "İ",
            "K",
            "(",
            ")",
            "5(",
            "¹",
            "\u{0}",
            "ёё",
            "IV(1",
            "аааааааааа",
        ] {
            for f in [
                NumberFormat::Decimal,
                NumberFormat::DecimalMulti,
                NumberFormat::RussianLower,
                NumberFormat::RussianUpper,
                NumberFormat::LatinLower,
                NumberFormat::LatinUpper,
                NumberFormat::RomanUpper,
                NumberFormat::RomanLower,
                NumberFormat::Insert,
                NumberFormat::Other,
            ] {
                let _ = parse_label(f, s, NumberingRules::SUPERSET);
            }
        }
    }
}

#[cfg(test)]
mod parse_number_tests {
    use super::*;
    use crate::{CeNumber, NumberSeparator, NumberSource, NumberSuffix};

    fn num(text: &str, format: NumberFormat, base: Option<NumberFormat>) -> CeNumber {
        CeNumber {
            text: text.to_owned(),
            format,
            suffix: NumberSuffix::Dot,
            insert_style: None,
            insert_base_format: base,
            separator: NumberSeparator::Tab,
            run_props: None,
            word: None,
            source: NumberSource::Manual,
        }
    }

    #[test]
    fn base_format_decides_c_insert() {
        let roman = num("C(1)", NumberFormat::Insert, Some(NumberFormat::RomanUpper));
        assert_eq!(
            parse_number(&roman, NumberingRules::SUPERSET).unwrap(),
            Label::Insert {
                base_format: NumberFormat::RomanUpper,
                base: vec![100],
                n: 1
            }
        );
        let latin = num("C(1)", NumberFormat::Insert, Some(NumberFormat::LatinUpper));
        assert_eq!(
            parse_number(&latin, NumberingRules::SUPERSET).unwrap(),
            Label::Insert {
                base_format: NumberFormat::LatinUpper,
                base: vec![3],
                n: 1
            }
        );
        assert_eq!(
            parse_insert_any("C(1)", NumberingRules::SUPERSET)
                .unwrap()
                .base_format,
            NumberFormat::RomanUpper
        );
        assert_eq!(
            parse_insert_any("i(1)", NumberingRules::SUPERSET)
                .unwrap()
                .base_format,
            NumberFormat::LatinLower
        );
    }

    #[test]
    fn decimal_base_is_canonical() {
        let n = num("5(2)", NumberFormat::Insert, None);
        let l = parse_number(&n, NumberingRules::SUPERSET).unwrap();
        assert_eq!(l, Label::insert(NumberFormat::Decimal, vec![5], 2));
        assert_eq!(
            l,
            parse_label(NumberFormat::Insert, "5(2)", NumberingRules::SUPERSET).unwrap()
        );
        let p = parse_insert_with(NumberFormat::Decimal, "5(2)", NumberingRules::SUPERSET).unwrap();
        assert_eq!(p.base_format, NumberFormat::DecimalMulti);
        assert_eq!(
            format_label(NumberFormat::Insert, &l, NumberingRules::SUPERSET).unwrap(),
            "5(2)"
        );
        let plain = num("2.3", NumberFormat::DecimalMulti, None);
        assert_eq!(
            parse_number(&plain, NumberingRules::SUPERSET).unwrap(),
            Label::Multi(vec![2, 3])
        );
        assert!(
            parse_number(
                &num("x", NumberFormat::Decimal, None),
                NumberingRules::SUPERSET
            )
            .is_err()
        );
    }
}
