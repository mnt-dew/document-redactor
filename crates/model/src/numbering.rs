//! Номера СЕ и подсчёт абзацев (MODEL-3…MODEL-6, ED-3, NUM-2; план этапа 1, S1-06).
//!
//! Модель хранит порядок СЕ и готовый текст номера ([`crate::CeNumber::text`]), но не номера
//! абзацев (риск R-10): здесь — чистые функции форматирования, разбора и подсчёта, которые
//! можно менять без миграции формата.
//!
//! Принятые толкования норм (Приказ Минюста № 222):
//! - п. 19: подпункты нумеруются строчными буквами русского алфавита; «если подпунктов больше,
//!   чем букв, используется цифровая нумерация». Ряд — как у Word (ADR-0008 п. 2.4): 29 букв
//!   без «ё», «й», «ъ», «ь». Генерация следующего номера на 30-м подпункте даёт
//!   [`NumberError::Overflow`]; переход на цифры делает вызывающий. Разбор и форматирование
//!   понимают и удвоенные «аа», «бб» (так Word нумерует после «я»), чтобы импорт не терял номера.
//! - п. 53: номер-вставка «5(1)»; каноническая запись — со скобками, надстрочный «5¹»
//!   (`InsertStyle::Superscript`) — вид отображения.
//! - п. 21, 37 и MODEL-6: абзацы нумеруются внутри СЕ, первым считается тот абзац, с которого
//!   начинается СЕ (в модели это первый потомок-`paragraph`). Прочие потомки (подпункты и др.)
//!   не считаются, но порядок абзацев не нарушают.
//! - п. 9 и MODEL-5: преамбула в подсчёт не входит; MODEL-4: утратившие силу абзацы считаются.
//!   Исключённые (`excluded`) тоже считаются: СЕ остаётся в дереве и держит свой номер
//!   (толкование, уточняется на этапе 4, R-10).
//! - Абзацы вне СЕ-родителя (прямо в `body`) и в ячейках таблиц не нумеруются.

use std::collections::BTreeMap;

use crate::{Ce, CeId, CeKind, Document, InsertStyle, NumberFormat};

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
    /// Формат без правил разбора (`other`) или значение не подходит формату.
    #[error("формат номера не поддерживается")]
    Unsupported,
}

/// Числовое значение номера.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Label {
    /// Один уровень: «3», «IV», «б».
    Single(u32),
    /// Многоуровневый «2.3.1».
    Multi(Vec<u32>),
    /// Вставка «5(1)» / «2.3(2)»: основа и порядковый номер вставки.
    Insert { base: Vec<u32>, n: u32 },
}

/// Букв в ряду русского алфавита у Word.
pub const RUSSIAN_LEN: u32 = 29;
/// Букв в латинском ряду.
pub const LATIN_LEN: u32 = 26;
/// Наибольшее число повторов буквы («ааааааааа»), которое форматируем и разбираем.
pub const MAX_LETTER_REPEAT: u32 = 9;
/// Наибольшее римское число.
pub const MAX_ROMAN: u32 = 3999;

/// Ряд русских букв Word (ADR-0008 п. 2.4): без «ё», «й», «ъ», «ь».
pub const RUSSIAN_LETTERS: [char; 29] = [
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с', 'т', 'у',
    'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ы', 'э', 'ю', 'я',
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

/// «2.3.1».
pub fn format_multi(parts: &[u32]) -> Result<String, NumberError> {
    if parts.is_empty() {
        return Err(NumberError::OutOfRange);
    }
    let v: Result<Vec<String>, _> = parts.iter().map(|&p| format_decimal(p)).collect();
    Ok(v?.join("."))
}

/// Разбор «2.3.1» (один уровень тоже допустим).
pub fn parse_multi(s: &str) -> Result<Vec<u32>, NumberError> {
    s.split('.').map(parse_decimal).collect()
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

fn format_letters(n: u32, alphabet: &[char], upper: bool) -> Result<String, NumberError> {
    let len = alphabet.len() as u32;
    if n == 0 || (n - 1) / len >= MAX_LETTER_REPEAT {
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

fn parse_letters(s: &str, alphabet: &[char], upper: bool) -> Result<u32, NumberError> {
    let mut it = s.chars();
    let first = it.next().ok_or(NumberError::Parse)?;
    let count = 1 + it.clone().count() as u32;
    if it.any(|c| c != first) || count > MAX_LETTER_REPEAT {
        return Err(NumberError::Parse);
    }
    let lower = if upper {
        first.to_lowercase().next().unwrap_or(first)
    } else {
        first
    };
    let idx = alphabet
        .iter()
        .position(|&c| c == lower)
        .ok_or(NumberError::Parse)? as u32;
    // Верхний регистр должен быть именно верхним: «А», а не «а».
    if upper && lower == first {
        return Err(NumberError::Parse);
    }
    Ok((count - 1) * alphabet.len() as u32 + idx + 1)
}

/// «а», «б»… (п. 19); после «я» (n > 29) — «аа», «бб», как у Word.
pub fn format_russian(n: u32, upper: bool) -> Result<String, NumberError> {
    format_letters(n, &RUSSIAN_LETTERS, upper)
}

/// Разбор русской буквы, включая удвоенные «аа», «бб».
pub fn parse_russian(s: &str, upper: bool) -> Result<u32, NumberError> {
    parse_letters(s, &RUSSIAN_LETTERS, upper)
}

/// «a», «b»… ; после «z» — «aa», «bb».
pub fn format_latin(n: u32, upper: bool) -> Result<String, NumberError> {
    format_letters(n, &LATIN_LETTERS, upper)
}

/// Разбор латинской буквы, включая удвоенные.
pub fn parse_latin(s: &str, upper: bool) -> Result<u32, NumberError> {
    parse_letters(s, &LATIN_LETTERS, upper)
}

// ---------- вставки ----------

/// Каноническая запись вставки «5(1)» / «2.3(2)» (п. 53).
pub fn format_insert(base: &[u32], n: u32) -> Result<String, NumberError> {
    Ok(format!("{}({})", format_multi(base)?, format_decimal(n)?))
}

/// Запись вставки в заданном виде: «5(1)» или «5¹» (`insert_style`, ED-3).
pub fn format_insert_styled(
    base: &[u32],
    n: u32,
    style: InsertStyle,
) -> Result<String, NumberError> {
    match style {
        InsertStyle::Brackets => format_insert(base, n),
        InsertStyle::Superscript => {
            let sup: String = format_decimal(n)?
                .bytes()
                .map(|b| SUPERSCRIPT[usize::from(b - b'0')])
                .collect();
            Ok(format!("{}{}", format_multi(base)?, sup))
        }
    }
}

/// Разбор вставки в любой из двух записей; возвращает основу, номер и вид записи.
pub fn parse_insert(s: &str) -> Result<(Vec<u32>, u32, InsertStyle), NumberError> {
    if let Some(body) = s.strip_suffix(')') {
        let (base, n) = body.split_once('(').ok_or(NumberError::Parse)?;
        return Ok((parse_multi(base)?, parse_decimal(n)?, InsertStyle::Brackets));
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
        parse_multi(&s[..tail_start])?,
        parse_decimal(&digits)?,
        InsertStyle::Superscript,
    ))
}

/// Следующая вставка: «5» → «5(1)», «5(1)» → «5(2)» (канонический вид).
pub fn next_insert(label: &str) -> Result<String, NumberError> {
    match parse_insert(label) {
        Ok((base, n, _)) => format_insert(&base, n.checked_add(1).ok_or(NumberError::OutOfRange)?),
        Err(_) => format_insert(&parse_multi(label)?, 1),
    }
}

// ---------- общий интерфейс по формату ----------

/// Текст номера по значению и формату (без знака после номера — он в `CeNumber.suffix`).
/// Вставки пишутся канонически — «5(1)».
pub fn format_label(format: NumberFormat, label: &Label) -> Result<String, NumberError> {
    match (format, label) {
        (NumberFormat::Decimal, Label::Single(n)) => format_decimal(*n),
        (NumberFormat::DecimalMulti, Label::Multi(p)) => format_multi(p),
        (NumberFormat::RussianLower, Label::Single(n)) => format_russian(*n, false),
        (NumberFormat::RussianUpper, Label::Single(n)) => format_russian(*n, true),
        (NumberFormat::LatinLower, Label::Single(n)) => format_latin(*n, false),
        (NumberFormat::RomanUpper, Label::Single(n)) => format_roman(*n, true),
        (NumberFormat::RomanLower, Label::Single(n)) => format_roman(*n, false),
        (NumberFormat::Insert, Label::Insert { base, n }) => format_insert(base, *n),
        _ => Err(NumberError::Unsupported),
    }
}

/// Разбор текста номера в заданном формате. Для `Insert` принимает обе записи.
pub fn parse_label(format: NumberFormat, s: &str) -> Result<Label, NumberError> {
    Ok(match format {
        NumberFormat::Decimal => Label::Single(parse_decimal(s)?),
        NumberFormat::DecimalMulti => Label::Multi(parse_multi(s)?),
        NumberFormat::RussianLower => Label::Single(parse_russian(s, false)?),
        NumberFormat::RussianUpper => Label::Single(parse_russian(s, true)?),
        NumberFormat::LatinLower => Label::Single(parse_latin(s, false)?),
        NumberFormat::RomanUpper => Label::Single(parse_roman(s, true)?),
        NumberFormat::RomanLower => Label::Single(parse_roman(s, false)?),
        NumberFormat::Insert => {
            let (base, n, _) = parse_insert(s)?;
            Label::Insert { base, n }
        }
        NumberFormat::Other => return Err(NumberError::Unsupported),
    })
}

/// Следующее значение в ряду. Для букв при исчерпании ряда («я» у русского, «z» у латинского)
/// — [`NumberError::Overflow`] (п. 19: дальше цифры, переход делает вызывающий); у римских
/// после 3999 — `OutOfRange`. Для `Insert` — следующая вставка той же основы.
pub fn next_label(format: NumberFormat, label: &Label) -> Result<Label, NumberError> {
    // Проверка соответствия формату — через форматирование текущего значения.
    format_label(format, label)?;
    let inc = |n: u32| n.checked_add(1).ok_or(NumberError::OutOfRange);
    Ok(match (format, label) {
        (NumberFormat::RussianLower | NumberFormat::RussianUpper, Label::Single(n)) => {
            if *n >= RUSSIAN_LEN {
                return Err(NumberError::Overflow);
            }
            Label::Single(n + 1)
        }
        (NumberFormat::LatinLower, Label::Single(n)) => {
            if *n >= LATIN_LEN {
                return Err(NumberError::Overflow);
            }
            Label::Single(n + 1)
        }
        (_, Label::Single(n)) => {
            let next = inc(*n)?;
            format_label(format, &Label::Single(next))?;
            Label::Single(next)
        }
        (_, Label::Multi(p)) => {
            let mut p = p.clone();
            if let Some(last) = p.last_mut() {
                *last = inc(*last)?;
            }
            Label::Multi(p)
        }
        (_, Label::Insert { base, n }) => Label::Insert {
            base: base.clone(),
            n: inc(*n)?,
        },
    })
}

/// Следующий номер текстом: «а» → «б», «2.3» → «2.4», «IV» → «V».
pub fn next_text(format: NumberFormat, s: &str) -> Result<String, NumberError> {
    format_label(format, &next_label(format, &parse_label(format, s)?)?)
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
/// вида `paragraph` самой СЕ (MODEL-6, п. 37); утратившие силу считаются (MODEL-4).
/// Для преамбулы и прочих видов, не входящих в подсчёт, — пусто (MODEL-5).
pub fn paragraph_numbers(parent: &Ce) -> Vec<(CeId, u32)> {
    if !counts_paragraphs(parent.kind) {
        return Vec::new();
    }
    parent
        .children
        .iter()
        .filter(|c| c.kind == CeKind::Paragraph)
        .zip(1u32..)
        .map(|(c, n)| (c.id, n))
        .collect()
}

/// Число абзацев СЕ.
pub fn count_paragraphs(parent: &Ce) -> usize {
    paragraph_numbers(parent).len()
}

/// Номера всех абзацев документа (основной текст): абзац → номер внутри своей СЕ.
/// Абзацы преамбулы, колонтитулов, сносок, ячеек таблиц и абзацы прямо в корне `body`
/// в карту не попадают.
pub fn document_paragraph_numbers(doc: &Document) -> BTreeMap<CeId, u32> {
    fn rec(ce: &Ce, out: &mut BTreeMap<CeId, u32>) {
        out.extend(paragraph_numbers(ce));
        for c in &ce.children {
            rec(c, out);
        }
    }
    let mut out = BTreeMap::new();
    for ce in &doc.body {
        rec(ce, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CeStatus, IdSource, SeqIds};
    use proptest::prelude::*;

    fn rt(format: NumberFormat, label: Label) {
        let s = format_label(format, &label).unwrap();
        assert_eq!(parse_label(format, &s).unwrap(), label, "{s}");
    }

    #[test]
    fn russian_series() {
        assert_eq!(format_russian(1, false).unwrap(), "а");
        assert_eq!(format_russian(6, false).unwrap(), "е");
        assert_eq!(format_russian(7, false).unwrap(), "ж"); // «ё» пропущена
        assert_eq!(format_russian(10, false).unwrap(), "к"); // «й» пропущена
        assert_eq!(format_russian(11, false).unwrap(), "л");
        assert_eq!(format_russian(29, false).unwrap(), "я");
        assert_eq!(format_russian(30, false).unwrap(), "аа");
        assert_eq!(format_russian(31, false).unwrap(), "бб");
        assert_eq!(format_russian(58, false).unwrap(), "яя");
        assert_eq!(format_russian(59, false).unwrap(), "ааа");
        assert_eq!(format_russian(2, true).unwrap(), "Б");
        assert_eq!(parse_russian("аа", false), Ok(30));
        assert_eq!(parse_russian("бб", false), Ok(31));
        assert_eq!(parse_russian("ё", false), Err(NumberError::Parse));
        assert_eq!(parse_russian("ь", false), Err(NumberError::Parse));
        assert_eq!(parse_russian("аб", false), Err(NumberError::Parse));
        assert_eq!(parse_russian("А", false), Err(NumberError::Parse));
        assert_eq!(parse_russian("а", true), Err(NumberError::Parse));
        assert_eq!(parse_russian("", false), Err(NumberError::Parse));
    }

    #[test]
    fn russian_overflow_at_30th() {
        let f = NumberFormat::RussianLower;
        assert_eq!(next_text(f, "а").unwrap(), "б");
        assert_eq!(next_text(f, "э").unwrap(), "ю");
        assert_eq!(next_text(f, "ю").unwrap(), "я");
        assert_eq!(next_text(f, "я"), Err(NumberError::Overflow));
        assert_eq!(next_text(f, "аа"), Err(NumberError::Overflow));
        assert_eq!(
            next_text(NumberFormat::LatinLower, "z"),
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
        assert_eq!(next_text(NumberFormat::RomanUpper, "IV").unwrap(), "V");
        assert_eq!(
            next_text(NumberFormat::RomanUpper, "MMMCMXCIX"),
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
            next_text(NumberFormat::DecimalMulti, "2.3.9").unwrap(),
            "2.3.10"
        );
        assert_eq!(next_text(NumberFormat::Decimal, "9").unwrap(), "10");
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
        assert_eq!(next_insert("5").unwrap(), "5(1)");
        assert_eq!(next_insert("5(1)").unwrap(), "5(2)");
        assert_eq!(next_insert("5¹").unwrap(), "5(2)");
        assert_eq!(next_insert("5(9)").unwrap(), "5(10)");
        assert!(next_insert("x").is_err());
    }

    #[test]
    fn mismatch_and_other() {
        assert_eq!(
            format_label(NumberFormat::Decimal, &Label::Multi(vec![1])),
            Err(NumberError::Unsupported)
        );
        assert_eq!(
            parse_label(NumberFormat::Other, "1"),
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
            rt(NumberFormat::Insert, Label::Insert { base: parts.clone(), n: m });
            let s = format_insert_styled(&parts, m, InsertStyle::Superscript).unwrap();
            prop_assert_eq!(parse_insert(&s).unwrap(), (parts, m, InsertStyle::Superscript));
        }

        #[test]
        fn next_is_successor(k in 1u32..29) {
            let f = NumberFormat::RussianLower;
            let next = next_label(f, &Label::Single(k)).unwrap();
            prop_assert_eq!(next, Label::Single(k + 1));
        }

        #[test]
        fn parse_never_panics(s in "\\PC{0,12}") {
            for f in [NumberFormat::Decimal, NumberFormat::DecimalMulti, NumberFormat::RussianLower,
                NumberFormat::RomanUpper, NumberFormat::LatinLower, NumberFormat::Insert] {
                let _ = parse_label(f, &s);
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
