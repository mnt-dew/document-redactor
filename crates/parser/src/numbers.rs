//! Номера, набранные вручную в начале текста абзаца (S1-15; PARSE-1, PARSE-2).
//!
//! Разбор — ручной, за один проход слева направо, без возвратов и без регулярных выражений:
//! время линейно по длине просматриваемого начала (не больше [`HEAD_CHARS`] символов), остальной
//! текст не читается. Сами ряды (десятичные, римские, русские и латинские буквы, вставки)
//! разбирает `model::numbering` по объединению рядов [`NumberingRules::SUPERSET`]; здесь —
//! только грамматика начала строки и защита от ложных срабатываний.
//!
//! # Формы
//! `1.` · `1.1.` · `1.1.1.` · `1)` · `а)` · `аа)` · `I.` · `Глава I` · `Раздел 1` · `Статья 1.` ·
//! `5(1).` · `5¹` · `в¹)` · `Глава 3¹`; после номера — пробел, неразрывный пробел, табуляция
//! или ничего (если дальше сразу прописная буква).
//!
//! # Правило против ложных номеров
//! Номер признаётся, только если выполнены **все** условия (иначе абзац без номера):
//! 1. Число уровней — цифры только ASCII, в каждом сегменте 1–3 цифры без ведущего нуля.
//!    Годы («2026 г.», «2026.»), даты («24.09.2026», «01.02.2026») и телефоны не проходят.
//! 2. Буквенный номер — только повтор одной буквы и только со скобкой: `а)`, `аа)`. Буква с
//!    точкой («А. С. Пушкин», «г. Москва», «п. 5») номером не считается.
//! 3. Римский номер — с точкой (`IV.`) или после слова («Глава IV»); одиночные `C`, `D`, `L`,
//!    `M` (инициалы) не принимаются, значение не больше 399.
//! 4. Слово («Глава», «Раздел», «Статья», «Подраздел», «Пункт») — с прописной первой буквой.
//!    Без знака после номера принимается только если номер — весь абзац либо за ним табуляция
//!    или перевод строки: «Статья 15 ГК РФ устанавливает…» — не заголовок.
//! 5. Номер со знаком (`.` или `)`) должен быть отделён пробелом, табуляцией, концом строки
//!    либо за ним сразу прописная буква или кавычка-ёлочка: «1.5 млн» (дробное число) не
//!    номер, потому что `.5` — не знак после номера, а «5 млн» — не прописная.
//! 6. Номер без знака после него («1.1 Продавец», «5¹ Текст») — только многоуровневый или
//!    вставка, и дальше обязательны пробел и прописная буква; «1.5 млн руб.», «3.2 раза»
//!    не проходят. Одноуровневое «1 Предмет» без знака — только при табуляции.
//! 7. Цифры сразу после знака («1.5», «3.14») — это число, а не номер «1.» с текстом «5».
//!
//! Кириллические римские («ХІ», «Х», «І», «С», «М» вместо латинских) приводятся к латинице;
//! признак [`ParsedNumber::cyrillic_fixed`] даёт находку «исправлено».

use rdk_model::numbering::{self, Label};
use rdk_model::{
    CeNumber, InsertStyle, NumberFormat, NumberSeparator, NumberSource, NumberSuffix, NumberWord,
    NumberingRules, RunProps,
};

/// Сколько символов начала строки просматривается.
pub const HEAD_CHARS: usize = 120;
/// Не больше пробелов перед номером.
const MAX_LEAD_WS: usize = 30;
/// Не больше пробелов после номера.
const MAX_TRAIL_WS: usize = 30;
/// Цифр в одном сегменте номера.
const MAX_SEG_DIGITS: usize = 3;
/// Предел римских номеров в тексте (главы, разделы): `CCCXCIX`.
const MAX_ROMAN: u32 = 399;
/// Предел строчных римских номеров («iv)»).
const MAX_ROMAN_LOWER: u32 = 99;
/// Не больше букв в буквенном номере (римские до 399 — до 11: `CCCLXXXVIII`).
const MAX_LETTERS: usize = 12;

const RULES: NumberingRules = NumberingRules::SUPERSET;

const SUPERSCRIPT: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];

/// Разобранный номер.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedNumber {
    /// Слово перед номером («Глава I»).
    pub word: Option<NumberWord>,
    pub format: NumberFormat,
    /// Каноническая запись: «2.3», «а», «IV», вставка — «5(1)»; без слова и знака после номера.
    pub text: String,
    pub suffix: NumberSuffix,
    /// Как была записана вставка: «5(1)» или «5¹».
    pub insert_style: Option<InsertStyle>,
    /// Ряд основы вставки; `None` — десятичная.
    pub insert_base_format: Option<NumberFormat>,
    pub separator: NumberSeparator,
    /// Числовое значение; `None` — формат `other` (метка автономера, не разобранная).
    pub label: Option<Label>,
    /// Римский номер набран кириллицей и приведён к латинице (находка «исправлено»).
    pub cyrillic_fixed: bool,
    /// Пониженное доверие: похоже на номер, но может быть началом предложения или инициалами
    /// («I. Общие положения» и «I. Ivanov»; «Раздел 1 Договора изложить…»). Из текста не вырезается;
    /// решение принимает S1-16 по признакам абзаца (жирный, прописные, длина, стиль).
    pub low_confidence: bool,
    /// Откуда номер.
    pub source: NumberSource,
    /// Что вырезано из текста: начало строки как есть (пробелы, слово, номер, знак, пробелы
    /// после номера). Надстрочные цифры вставки — Unicode-надстрочные. Пусто у автономера.
    pub raw: String,
    /// Оформление самого номера (у автономера, `w:lvl/w:rPr`).
    pub run_props: Option<RunProps>,
}

impl ParsedNumber {
    /// Номер модели (`CeNumber`).
    pub fn to_ce_number(&self) -> CeNumber {
        CeNumber {
            text: self.text.clone(),
            format: self.format,
            suffix: self.suffix,
            insert_style: self.insert_style,
            insert_base_format: self.insert_base_format,
            separator: self.separator,
            run_props: self.run_props.clone(),
            word: self.word,
            source: self.source,
        }
    }
}

/// Результат [`split_number`]: номер и остаток строки; `raw` номера + `rest` = исходная строка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split<'a> {
    pub number: ParsedNumber,
    pub rest: &'a str,
}

/// Отделяет номер, набранный вручную, от начала строки; `None` — номера нет.
pub fn split_number(s: &str) -> Option<Split<'_>> {
    let sc = Scan::new(s);
    let (number, end) = sc.number(false)?;
    Some(Split {
        number,
        rest: s.get(end..).unwrap_or(""),
    })
}

/// Номер автонумерации Word из отрисованной метки («2.1.», «в)», «5(1).», «Глава I»).
/// Не разобранная метка — формат `other` с текстом метки как есть.
pub fn parse_auto_label(
    label: &str,
    separator: NumberSeparator,
    run_props: Option<RunProps>,
) -> ParsedNumber {
    let sc = Scan::new(label);
    let parsed = sc.number(true).filter(|(_, end)| {
        // Метка разобрана целиком (хвостовые пробелы допустимы).
        label.get(*end..).is_some_and(|r| r.trim().is_empty())
    });
    let mut n = match parsed {
        Some((n, _)) => n,
        None => ParsedNumber {
            word: None,
            format: NumberFormat::Other,
            text: label.trim().to_owned(),
            suffix: NumberSuffix::None,
            insert_style: None,
            insert_base_format: None,
            separator,
            label: None,
            low_confidence: false,
            cyrillic_fixed: false,
            source: NumberSource::Auto,
            raw: String::new(),
            run_props: None,
        },
    };
    n.separator = separator;
    n.source = NumberSource::Auto;
    n.raw = String::new();
    n.run_props = run_props;
    n
}

// ---------- сканер ----------

struct Scan<'a> {
    s: &'a str,
    /// Первые `HEAD_CHARS + 1` символов с байтовыми смещениями.
    c: Vec<(usize, char)>,
    /// Строка длиннее просматриваемого начала: `None` из `ch` — не обязательно её конец.
    truncated: bool,
}

/// Итог проверки того, что стоит после номера.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Acc {
    No,
    High,
    Low,
}

/// Знак после номера и индекс следующего за ним символа.
#[derive(Clone, Copy)]
struct Mark {
    suffix: NumberSuffix,
    /// Индекс первого символа после знака.
    after: usize,
}

/// Номер без слова: ряд, значение, вставка.
struct Tok {
    format: NumberFormat,
    label: Label,
    text: String,
    insert_style: Option<InsertStyle>,
    insert_base_format: Option<NumberFormat>,
    fixed: bool,
    /// Уровней у десятичного номера (для правила «без знака»).
    levels: usize,
    is_insert: bool,
    is_digits: bool,
    /// Буквенный номер из одной буквы.
    single: bool,
}

impl<'a> Scan<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            s,
            c: s.char_indices().take(HEAD_CHARS + 1).collect(),
            truncated: s.chars().nth(HEAD_CHARS + 1).is_some(),
        }
    }

    fn ch(&self, i: usize) -> Option<char> {
        self.c.get(i).map(|x| x.1)
    }

    /// Байтовое смещение символа `i`; за концом строки — длина строки.
    fn off(&self, i: usize) -> usize {
        self.c.get(i).map_or(self.s.len(), |x| x.0)
    }

    fn skip_ws(&self, mut i: usize, max: usize) -> usize {
        let start = i;
        while i - start < max && self.ch(i).is_some_and(is_ws) {
            i += 1;
        }
        i
    }

    /// Начало строки: пробелы и невидимые символы (BOM, U+200B, U+2060) — только перед номером.
    fn skip_lead(&self, max: usize) -> usize {
        let mut i = 0;
        while i < max
            && self
                .ch(i)
                .is_some_and(|c| is_ws(c) || matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}'))
        {
            i += 1;
        }
        i
    }

    fn text(&self, a: usize, b: usize) -> String {
        self.c
            .get(a..b)
            .map(|v| v.iter().map(|x| x.1).collect())
            .unwrap_or_default()
    }

    /// Слово перед номером и индекс первого символа после обязательных пробелов.
    fn word(&self, i: usize) -> Option<(NumberWord, usize)> {
        let first = self.ch(i)?;
        if !first.is_uppercase() {
            return None;
        }
        let mut j = i;
        while self.ch(j).is_some_and(char::is_alphabetic) && j - i <= 10 {
            j += 1;
        }
        let w = self.text(i, j);
        let after = self.skip_ws(j, MAX_TRAIL_WS);
        if after == j {
            return None;
        }
        // Первая буква прописная, остальные — все строчные или все прописные.
        let tail: Vec<char> = w.chars().skip(1).collect();
        let case_ok =
            tail.iter().all(|c| c.is_lowercase()) || tail.iter().all(|c| c.is_uppercase());
        if !case_ok {
            return None;
        }
        let kind = match w.to_lowercase().as_str() {
            "раздел" => NumberWord::Razdel,
            "глава" => NumberWord::Glava,
            "статья" => NumberWord::Statya,
            "подраздел" => NumberWord::Podrazdel,
            "пункт" => NumberWord::Punkt,
            _ => return None,
        };
        Some((kind, after))
    }

    /// Номер с начала строки: пробелы, слово, номер, знак, пробелы. `lenient` — метка
    /// автонумерации Word: знак после номера не обязателен.
    fn number(&self, lenient: bool) -> Option<(ParsedNumber, usize)> {
        let start = self.skip_lead(MAX_LEAD_WS);
        self.ch(start)?;
        let (word, i) = match self.word(start) {
            Some((w, j)) => (Some(w), j),
            None => (None, start),
        };
        let (tok, mark) = self.token(i, word.is_some(), lenient)?;
        let ws_end = self.skip_ws(mark.after, MAX_TRAIL_WS);
        let ws_text = self.text(mark.after, ws_end);
        let next = self.ch(ws_end);
        // Начало строки обрезано по `HEAD_CHARS`: конец строки неизвестен, номер не признаётся.
        if next.is_none() && self.truncated {
            return None;
        }
        let acc = self.accepted(
            &tok,
            mark,
            word.is_some(),
            lenient,
            &ws_text,
            (next, ws_end),
        );
        if acc == Acc::No {
            return None;
        }
        let separator = if ws_text.is_empty() {
            NumberSeparator::None
        } else if ws_text.contains('\t') {
            NumberSeparator::Tab
        } else {
            NumberSeparator::Space
        };
        let end = self.off(ws_end);
        Some((
            ParsedNumber {
                word,
                format: tok.format,
                text: tok.text,
                suffix: mark.suffix,
                insert_style: tok.insert_style,
                insert_base_format: tok.insert_base_format,
                separator,
                label: Some(tok.label),
                cyrillic_fixed: tok.fixed,
                low_confidence: acc == Acc::Low,
                source: NumberSource::Manual,
                raw: self.s.get(..end).unwrap_or("").to_owned(),
                run_props: None,
            },
            end,
        ))
    }

    /// Правила 4–6 и инициалы из описания модуля: допустимо ли то, что стоит после номера.
    fn accepted(
        &self,
        tok: &Tok,
        mark: Mark,
        word: bool,
        lenient: bool,
        ws: &str,
        (next, ws_end): (Option<char>, usize),
    ) -> Acc {
        let at_end = next.is_none();
        let tab = ws.contains('\t');
        let upper_next = next.is_some_and(|c| c.is_uppercase());
        if mark.suffix != NumberSuffix::None {
            if word && mark.suffix == NumberSuffix::Paren {
                return Acc::No;
            }
            // Знак — и дальше: конец, пробел, перевод строки или «прописная»/ёлочка вплотную.
            let ok = match next {
                None | Some('\n') => true,
                Some(_) if !ws.is_empty() => true,
                Some(c) => c.is_uppercase() || c == '«',
            };
            if !ok {
                return Acc::No;
            }
            // Одиночная римская буква с точкой — возможно, инициал («Х. Харитонов»).
            if !word
                && !lenient
                && tok.single
                && tok.format == NumberFormat::RomanUpper
                && mark.suffix == NumberSuffix::Dot
                && !tab
            {
                if upper_next {
                    return match self.ch(ws_end + 1) {
                        // «Х.Х. Фамилия», «Х. Х. Фамилия» — инициалы.
                        Some('.') => Acc::No,
                        // Слово с прописной и продолжением: имя или заголовок — решает S1-16.
                        Some(c) if c.is_lowercase() => Acc::Low,
                        _ => Acc::High,
                    };
                }
                // Кириллическая «Х.»/«І.» не перед прописной и не перед табуляцией — не номер.
                if tok.fixed {
                    return Acc::No;
                }
            }
            return Acc::High;
        }
        // Без знака после номера.
        if lenient {
            return Acc::High;
        }
        if word {
            if at_end || tab || next == Some('\n') {
                return Acc::High;
            }
            if ws.is_empty() || !upper_next {
                return Acc::No;
            }
            // «Глава I Общие положения» — заголовок; «Раздел I Договора изложить…» и десятичные
            // («Глава 1 Общие…», «Раздел 1 Договора изложить…») неотличимы по строке — кандидат
            // с пониженным доверием. Римский — заголовок, если остаток прописной или короткий
            // и без глагола-инфинитива.
            return if tok.format == NumberFormat::RomanUpper
                && heading_like(self.s.get(self.off(ws_end)..).unwrap_or(""))
            {
                Acc::High
            } else {
                Acc::Low
            };
        }
        let follower = next.is_some_and(|c| c.is_uppercase() || c == '«');
        if tok.is_digits && tok.levels == 1 && !tok.is_insert {
            return if tab && follower { Acc::High } else { Acc::No };
        }
        if !(tok.is_digits || tok.is_insert) {
            return Acc::No;
        }
        if at_end || (!ws.is_empty() && follower) {
            Acc::High
        } else {
            Acc::No
        }
    }

    /// Номер (без слова) с позиции `i` и знак после него.
    fn token(&self, i: usize, word: bool, lenient: bool) -> Option<(Tok, Mark)> {
        let first = self.ch(i)?;
        if first.is_ascii_digit() {
            return self.digits_token(i, word);
        }
        if first.is_alphabetic() {
            return self.letters_token(i, word, lenient);
        }
        None
    }

    /// Хвост вставки после основы: «(1)» или надстрочные цифры; `(n, style, индекс после)`.
    fn insert_tail(&self, j: usize) -> Option<(u32, InsertStyle, usize)> {
        match self.ch(j) {
            Some('(') => {
                let mut k = j + 1;
                while self.ch(k).is_some_and(|c| c.is_ascii_digit()) && k - j <= MAX_SEG_DIGITS + 1
                {
                    k += 1;
                }
                if self.ch(k) != Some(')') || k == j + 1 {
                    return None;
                }
                let n = numbering::parse_decimal(&self.text(j + 1, k)).ok()?;
                (k - j - 1 <= MAX_SEG_DIGITS).then_some((n, InsertStyle::Brackets, k + 1))
            }
            Some(c) if SUPERSCRIPT.contains(&c) => {
                let mut k = j;
                let mut digits = String::new();
                while let Some(d) = self
                    .ch(k)
                    .and_then(|c| SUPERSCRIPT.iter().position(|x| *x == c))
                {
                    if k - j >= MAX_SEG_DIGITS {
                        return None;
                    }
                    digits.push(char::from(b'0' + u8::try_from(d).ok()?));
                    k += 1;
                }
                let n = numbering::parse_decimal(&digits).ok()?;
                Some((n, InsertStyle::Superscript, k))
            }
            _ => None,
        }
    }

    fn mark(&self, j: usize) -> Mark {
        match self.ch(j) {
            Some('.') => Mark {
                suffix: NumberSuffix::Dot,
                after: j + 1,
            },
            Some(')') => Mark {
                suffix: NumberSuffix::Paren,
                after: j + 1,
            },
            _ => Mark {
                suffix: NumberSuffix::None,
                after: j,
            },
        }
    }

    /// «1», «1.1», «1.1.1», «5(1)», «5¹».
    fn digits_token(&self, i: usize, _word: bool) -> Option<(Tok, Mark)> {
        let mut j = i;
        loop {
            let seg = j;
            while self.ch(j).is_some_and(|c| c.is_ascii_digit()) {
                j += 1;
                if j - seg > MAX_SEG_DIGITS {
                    return None;
                }
            }
            // Точка внутри номера — только если за ней цифра («1.1»); иначе это знак.
            if self.ch(j) == Some('.') && self.ch(j + 1).is_some_and(|c| c.is_ascii_digit()) {
                j += 1;
            } else {
                break;
            }
        }
        let base_text = self.text(i, j);
        let base = numbering::parse_multi(&base_text).ok()?;
        let levels = base.len();
        // Цифра, слитая с буквой («3а», «2026г»), — не номер.
        if let Some(tail) = self.insert_tail(j) {
            let (n, style, after) = tail;
            let mark = self.mark(after);
            let text = numbering::format_insert_of(
                NumberFormat::DecimalMulti,
                &base,
                n,
                InsertStyle::Brackets,
                RULES,
            )
            .ok()?;
            let tok = Tok {
                format: NumberFormat::Insert,
                label: Label::insert(NumberFormat::DecimalMulti, base, n),
                text,
                insert_style: Some(style),
                insert_base_format: None,
                fixed: false,
                levels,
                is_insert: true,
                is_digits: true,
                single: false,
            };
            return Some((tok, mark));
        }
        if self.ch(j).is_some_and(char::is_alphanumeric) {
            return None;
        }
        let mark = self.mark(j);
        let (format, label) = if levels == 1 {
            (NumberFormat::Decimal, Label::Single(*base.first()?))
        } else {
            (NumberFormat::DecimalMulti, Label::Multi(base))
        };
        let tok = Tok {
            format,
            label,
            text: base_text,
            insert_style: None,
            insert_base_format: None,
            fixed: false,
            levels,
            is_insert: false,
            is_digits: true,
            single: false,
        };
        Some((tok, mark))
    }

    /// Буквенный номер: русские и латинские буквы, римские; вставка с буквенной основой.
    fn letters_token(&self, i: usize, word: bool, lenient: bool) -> Option<(Tok, Mark)> {
        let mut j = i;
        while self.ch(j).is_some_and(char::is_alphabetic) {
            j += 1;
            if j - i > MAX_LETTERS {
                return None;
            }
        }
        let letters = self.text(i, j);
        let (n_ins, style, after) = match self.insert_tail(j) {
            Some((n, s, a)) => (Some(n), Some(s), a),
            None => (None, None, j),
        };
        if n_ins.is_none() && self.ch(j).is_some_and(char::is_alphanumeric) {
            return None;
        }
        let mark = self.mark(after);
        let (format, value, fixed) = classify_letters(&letters, mark.suffix, word, lenient)?;
        let tok = match n_ins {
            None => Tok {
                format,
                label: Label::Single(value),
                text: numbering::format_label(format, &Label::Single(value), RULES).ok()?,
                insert_style: None,
                insert_base_format: None,
                fixed,
                levels: 1,
                is_insert: false,
                is_digits: false,
                single: letters.chars().count() == 1,
            },
            Some(n) => Tok {
                format: NumberFormat::Insert,
                label: Label::insert(format, vec![value], n),
                text: numbering::format_insert_of(
                    format,
                    &[value],
                    n,
                    InsertStyle::Brackets,
                    RULES,
                )
                .ok()?,
                insert_style: style,
                insert_base_format: Some(format),
                fixed,
                levels: 1,
                is_insert: true,
                is_digits: false,
                single: letters.chars().count() == 1,
            },
        };
        Some((tok, mark))
    }
}

/// Пробел внутри строки (не перевод строки): обычный, неразрывный, узкий, табуляция.
fn is_ws(c: char) -> bool {
    c != '\n' && c.is_whitespace()
}

/// Кириллическая «двойка» латинской римской цифры.
fn roman_lookalike(c: char) -> Option<char> {
    Some(match c {
        'І' => 'I',
        'Х' => 'X',
        'С' => 'C',
        'М' => 'M',
        'і' => 'i',
        'х' => 'x',
        'с' => 'c',
        'м' => 'm',
        _ => return None,
    })
}

/// Римское число из прописных букв (латинских и кириллических двойников): `(значение, были ли
/// кириллические)`. Одиночные принимаются только `I`, `V`, `X`.
fn roman_upper(t: &str) -> Option<(u32, bool)> {
    let mut fixed = false;
    let mut norm = String::new();
    let mut count = 0usize;
    for c in t.chars() {
        count += 1;
        let l = match roman_lookalike(c) {
            Some(l) => {
                fixed = true;
                l
            }
            None => c,
        };
        if !"IVXLCDM".contains(l) {
            return None;
        }
        norm.push(l);
    }
    if count == 1 && !matches!(norm.as_str(), "I" | "V" | "X") {
        return None;
    }
    let v = numbering::parse_roman(&norm, true).ok()?;
    (v <= MAX_ROMAN).then_some((v, fixed))
}

/// Ряд и значение буквенного номера по знаку после него.
fn classify_letters(
    t: &str,
    suffix: NumberSuffix,
    word: bool,
    lenient: bool,
) -> Option<(NumberFormat, u32, bool)> {
    let upper = t.chars().all(char::is_uppercase);
    let lower = t.chars().all(char::is_lowercase);
    if !upper && !lower {
        return None;
    }
    let roman_up = |t: &str| roman_upper(t).map(|(v, f)| (NumberFormat::RomanUpper, v, f));
    if word {
        // «Глава IV», «Раздел ХІ»: только римские.
        return if upper { roman_up(t) } else { None };
    }
    match suffix {
        NumberSuffix::Dot => {
            // Буква с точкой — инициал; номером бывает только римская прописная.
            if upper { roman_up(t) } else { None }
        }
        NumberSuffix::Paren => paren_letters(t, upper),
        NumberSuffix::None => {
            if lenient {
                paren_letters(t, upper)
            } else {
                None
            }
        }
    }
}

/// Буквенный номер со скобкой: `а)`, `аа)`, `А)`, `a)`, `IV)`, `iv)`.
fn paren_letters(t: &str, upper: bool) -> Option<(NumberFormat, u32, bool)> {
    let ascii = t.is_ascii();
    if upper {
        if !ascii {
            // Русская буква («Х)» — тоже буква); иначе римский с кириллическими двойниками.
            if let Ok(v) = numbering::parse_russian(t, true, RULES) {
                return Some((NumberFormat::RussianUpper, v, false));
            }
            return roman_upper(t).map(|(v, f)| (NumberFormat::RomanUpper, v, f));
        }
        if let Some((v, f)) = roman_upper(t) {
            return Some((NumberFormat::RomanUpper, v, f));
        }
        return numbering::parse_latin(t, true)
            .ok()
            .map(|v| (NumberFormat::LatinUpper, v, false));
    }
    if !ascii {
        return numbering::parse_russian(t, false, RULES)
            .ok()
            .map(|v| (NumberFormat::RussianLower, v, false));
    }
    if t.len() >= 2
        && let Ok(v) = numbering::parse_roman(&t.to_uppercase(), true)
        && v <= MAX_ROMAN_LOWER
        && t.chars().all(|c| "ivxlcdm".contains(c))
    {
        return Some((NumberFormat::RomanLower, v, false));
    }
    numbering::parse_latin(t, false)
        .ok()
        .map(|v| (NumberFormat::LatinLower, v, false))
}

/// Остаток строки после «Глава I» похож на название: целиком прописной или не больше шести
/// слов без глагола в неопределённой форме («изложить», «дополнить»).
fn heading_like(rest: &str) -> bool {
    let letters = || rest.chars().filter(|c| c.is_alphabetic());
    if letters().count() >= 2 && letters().all(char::is_uppercase) {
        return true;
    }
    let words: Vec<&str> = rest.split_whitespace().take(7).collect();
    let infinitive = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase();
        w.chars().count() > 4
            && ["ить", "ать", "ять", "еть", "уть", "ыть", "оть", "ться"]
                .iter()
                .any(|e| w.ends_with(e))
    };
    words.len() <= 6 && !words.iter().any(|w| infinitive(w))
}
