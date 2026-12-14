//! Признаки роли абзаца в документе (S1-16; PARSE-1, PARSE-2): заголовок раздела или пункт,
//! шапка, приложение, реквизиты и подписи, «утратил силу».
//!
//! Все проверки — по строке и признакам абзаца ([`ParagraphFeatures`]); без регулярных
//! выражений. Только описывают абзац: решение принимает построитель дерева, а при
//! противоречии признаков — находка (S1-17).

use rdk_model::{CeStatus, DocKind, Inline, TextAlign};

use crate::features::ParagraphFeatures;

/// Текст содержимого: фрагменты как есть, табуляция и перевод строки — пробел, остальное пропущено.
pub(crate) fn plain_text(content: &[Inline]) -> String {
    let mut s = String::new();
    for i in content {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Tab | Inline::LineBreak => s.push(' '),
            _ => {}
        }
    }
    s
}

/// Строчные буквы, «ё» → «е», пробелы схлопнуты, края обрезаны: для сравнения со словарём.
pub(crate) fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = true;
    for c in s.chars() {
        if c.is_whitespace() {
            if !space {
                out.push(' ');
            }
            space = true;
            continue;
        }
        space = false;
        for l in c.to_lowercase() {
            out.push(if l == 'ё' { 'е' } else { l });
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Оценка «похоже на заголовок раздела» по PARSE-2: стиль и структура, выравнивание, жирный
/// или прописной текст, длина, отсутствие точки в конце. Заголовок — оценка не меньше 2.
pub(crate) fn heading_score(f: &ParagraphFeatures) -> i32 {
    let mut s = 0;
    if f.all_bold {
        s += 2;
    }
    if f.all_caps {
        s += 2;
    }
    if f.align == Some(TextAlign::Center) {
        s += 2;
    }
    match f.outline_level {
        Some(0..=8) => s += 3,
        Some(_) => s -= 3,
        None => {}
    }
    if f.ends_with_dot {
        s -= 2;
    } else {
        s += 1;
    }
    if f.ends_with_colon || f.ends_with_semicolon {
        s -= 2;
    }
    if f.char_len <= 100 {
        s += 1;
    } else if f.char_len > 200 {
        s -= 2;
    }
    if f.word_count > 15 {
        s -= 1;
    }
    if f.starts_lowercase {
        s -= 2;
    }
    s
}

/// Явные признаки заголовка без опоры на ряд номеров: жирный, прописной, по центру или уровень
/// структуры, и при этом коротко и без точки.
pub(crate) fn strong_heading(f: &ParagraphFeatures) -> bool {
    (f.all_bold
        || f.all_caps
        || f.align == Some(TextAlign::Center)
        || matches!(f.outline_level, Some(0..=8)))
        && f.char_len <= 120
        && !f.ends_with_dot
}

const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

fn digit_run(b: &[char], from: usize) -> (usize, usize) {
    let mut j = from;
    while b.get(j).is_some_and(char::is_ascii_digit) {
        j += 1;
    }
    (j - from, j)
}

/// Есть дата: `дд.мм.гггг`, «12 декабря 2026», ««__» ____ 20__ г.».
pub(crate) fn has_date(s: &str) -> bool {
    let lower = s.to_lowercase();
    if lower.contains("20__") || lower.contains("____ г") {
        return true;
    }
    if lower.chars().any(|c| c.is_ascii_digit()) && MONTHS.iter().any(|m| lower.contains(m)) {
        return true;
    }
    let b: Vec<char> = lower.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_digit()) {
            let (n1, j) = digit_run(&b, i);
            if (1..=2).contains(&n1) && b.get(j) == Some(&'.') {
                let (n2, k) = digit_run(&b, j + 1);
                if n2 == 2 && b.get(k) == Some(&'.') && digit_run(&b, k + 1).0 == 4 {
                    return true;
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    false
}

/// Строка шапки: место («г. Москва»), номер («№ 12»), дата.
pub(crate) fn is_header_like(text: &str, f: &ParagraphFeatures) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    let n = normalize(t);
    let place = n.starts_with("г. ")
        || n.starts_with("город ")
        || (n.starts_with("г.") && t.chars().nth(2).is_some_and(char::is_uppercase));
    place || n.starts_with('№') || (f.char_len <= 120 && has_date(t))
}

/// Слово вида документа в начале строки («ДОГОВОР № 12», «Положение о …», «ДОПОЛНИТЕЛЬНОЕ СОГЛАШЕНИЕ»).
pub(crate) fn doc_word_kind(text: &str) -> Option<DocKind> {
    let n = normalize(text);
    let mut words = n
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty());
    let first = words.next()?;
    Some(match first {
        "договор" | "контракт" => DocKind::Dogovor,
        "дополнительное" if words.next() == Some("соглашение") => {
            DocKind::DopSoglashenie
        }
        "соглашение" => DocKind::DopSoglashenie,
        "положение" => DocKind::Polozhenie,
        "регламент" => DocKind::Reglament,
        "инструкция" => DocKind::Instrukciya,
        "правила" => DocKind::Pravila,
        "порядок" => DocKind::Poryadok,
        "приказ" => DocKind::Prikaz,
        "распоряжение" => DocKind::Rasporyazhenie,
        "решение" => DocKind::Reshenie,
        "протокол" => DocKind::Protokol,
        "устав" => DocKind::Ustav,
        "постановление" | "акт" | "заявление" => DocKind::Other,
        _ => return None,
    })
}

/// Виды, где `1.` — всегда пункт, а не заголовок раздела: приказы и им подобные, изменяющие
/// документы (перечень изменений).
pub(crate) fn kind_has_flat_points(k: DocKind) -> bool {
    matches!(
        k,
        DocKind::Prikaz
            | DocKind::Rasporyazhenie
            | DocKind::Reshenie
            | DocKind::Protokol
            | DocKind::DopSoglashenie
    )
}

/// «Утратил силу.» → `repealed`, «Исключен.» → `excluded` (MODEL-4); текст СЕ сохраняется.
/// `numbered` — абзац с номером: после слов «утратил силу» допустима ссылка на акт.
pub(crate) fn repeal_status(text: &str, numbered: bool) -> Option<CeStatus> {
    let n = normalize(text);
    let n = n.trim_start_matches(|c: char| !c.is_alphanumeric());
    let limit = if numbered { 300 } else { 80 };
    if n.chars().count() > limit {
        return None;
    }
    let repealed = ["утратил силу", "утратила силу", "утратили силу"]
        .iter()
        .any(|p| n.starts_with(p));
    if repealed {
        return Some(CeStatus::Repealed);
    }
    let word = n.trim_end_matches(|c: char| !c.is_alphanumeric());
    matches!(word, "исключен" | "исключена" | "исключено" | "исключены")
        .then_some(CeStatus::Excluded)
}

/// Строка — начало приложения: «Приложение № 1 к …», «ПРИЛОЖЕНИЕ». Абзац без номера.
pub(crate) fn is_appendix_text(text: &str, f: &ParagraphFeatures) -> bool {
    let n = normalize(text);
    let Some(rest) = n.strip_prefix("приложение") else {
        return false;
    };
    if f.char_len > 150 {
        return false;
    }
    let formatted =
        matches!(f.align, Some(TextAlign::Right | TextAlign::Center)) || f.all_bold || f.all_caps;
    let rest = rest.trim_start();
    formatted
        || (!f.ends_with_dot
            && (rest.is_empty()
                || rest.starts_with('№')
                || rest.starts_with(|c: char| c.is_ascii_digit())))
}

/// Заголовок блока подписей: «Подписи Сторон», «Реквизиты и подписи сторон». Абзац без номера
/// (с номером это раздел договора, как «8. Адреса и платежные реквизиты Сторон»).
pub(crate) fn is_signature_heading(text: &str, f: &ParagraphFeatures) -> bool {
    if f.char_len > 70 {
        return false;
    }
    let n = normalize(text);
    [
        "подписи сторон",
        "подписи",
        "реквизиты и подписи",
        "реквизиты сторон",
        "адреса и реквизиты",
        "адреса, реквизиты",
        "юридические адреса",
        "реквизиты и адреса",
    ]
    .iter()
    .any(|p| n.starts_with(p))
}

/// Есть два инициала подряд («И.И.», «И. И.»).
fn has_initials(s: &str) -> bool {
    let b: Vec<char> = s.chars().collect();
    b.windows(2).enumerate().any(|(i, w)| {
        if !(w[0].is_uppercase() && w[1] == '.') {
            return false;
        }
        let mut j = i + 2;
        while b.get(j) == Some(&' ') || b.get(j) == Some(&'\u{a0}') {
            j += 1;
        }
        b.get(j).is_some_and(|c| c.is_uppercase()) && b.get(j + 1) == Some(&'.')
    })
}

/// Строка блока подписей: «М.П.», «(подпись)», линия для подписи, «Директор … И.И. Иванов».
pub(crate) fn is_signature_text(text: &str, char_len: u32) -> bool {
    let n = normalize(text);
    n.contains("м.п.")
        || n.contains("подпись)")
        || n.contains("____")
        || n.starts_with("подпись")
        || (char_len <= 100 && has_initials(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(text: &str) -> ParagraphFeatures {
        let c = text.chars().count() as u32;
        ParagraphFeatures {
            style: None,
            kind_hint: None,
            outline_level: None,
            align: None,
            indent_left: None,
            indent_right: None,
            first_line: None,
            all_bold: false,
            all_caps: false,
            ends_with_dot: text.trim_end().ends_with('.'),
            ends_with_colon: false,
            ends_with_semicolon: false,
            starts_lowercase: false,
            char_len: c,
            word_count: text.split_whitespace().count() as u32,
            is_empty: false,
            has_objects: false,
            has_list_marker: false,
            has_auto_number: false,
        }
    }

    #[test]
    fn dates() {
        assert!(has_date("г. Москва 24.09.2026"));
        assert!(has_date("«24» сентября 2026 г."));
        assert!(has_date("«__» ________ 20__ г."));
        assert!(!has_date("пункт 1.1.2026а"));
        assert!(!has_date("Статья 15 ГК РФ"));
    }

    #[test]
    fn header_and_titles() {
        let t = "г. Новоградск    24.09.2026";
        assert!(is_header_like(t, &f(t)));
        assert!(is_header_like("№ 12", &f("№ 12")));
        assert!(!is_header_like("ДОГОВОР № 12", &f("ДОГОВОР № 12")));
        assert_eq!(doc_word_kind("ДОГОВОР № 12"), Some(DocKind::Dogovor));
        assert_eq!(
            doc_word_kind("Дополнительное соглашение № 1"),
            Some(DocKind::DopSoglashenie)
        );
        assert_eq!(doc_word_kind("Общие положения"), None);
    }

    #[test]
    fn repeal() {
        assert_eq!(
            repeal_status("Утратил силу.", true),
            Some(CeStatus::Repealed)
        );
        assert_eq!(
            repeal_status("Утратила силу с 1 января 2026 г. – Приказ № 5", true),
            Some(CeStatus::Repealed)
        );
        assert_eq!(repeal_status("Исключён.", true), Some(CeStatus::Excluded));
        assert_eq!(repeal_status("Договор утратил силу в части", false), None);
    }

    #[test]
    fn appendix_and_signatures() {
        assert!(is_appendix_text("Приложение № 1", &f("Приложение № 1")));
        let long = "Приложение к настоящему Договору является его неотъемлемой частью.";
        assert!(!is_appendix_text(long, &f(long)));
        assert!(is_signature_heading("Подписи Сторон", &f("Подписи Сторон")));
        assert!(is_signature_text(
            "Директор ____________ / И.И. Иванов /",
            40
        ));
        assert!(!is_signature_text(
            "Продавец передаёт здание Покупателю.",
            36
        ));
    }
}
