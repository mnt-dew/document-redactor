//! Свойства разбора номеров (S1-15): «номер + текст = исходная строка», разбор того, что
//! сформатировала `model::numbering`, и сохранение содержимого абзаца без потерь.

use proptest::prelude::*;
use rdk_model::numbering::{self, Label};
use rdk_model::{
    Inline, InsertStyle, NumberFormat, NumberingRules, RunProps, VertAlign, canonicalize,
};
use rdk_parser::{split_number, split_paragraph};

const RULES: NumberingRules = NumberingRules::SUPERSET;

/// Строки, похожие на начало абзаца с номером: цифры, точки, скобки, буквы, римские, пробелы.
fn numberish() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just("1".to_owned()),
            Just("12".to_owned()),
            Just(".".to_owned()),
            Just(")".to_owned()),
            Just("(".to_owned()),
            Just("¹".to_owned()),
            Just("а".to_owned()),
            Just("я".to_owned()),
            Just("I".to_owned()),
            Just("V".to_owned()),
            Just("Х".to_owned()),
            Just("І".to_owned()),
            Just("Глава ".to_owned()),
            Just("Статья ".to_owned()),
            Just(" ".to_owned()),
            Just("\u{a0}".to_owned()),
            Just("\t".to_owned()),
            Just("\n".to_owned()),
            Just("Текст".to_owned()),
            Just("текст".to_owned()),
            any::<char>().prop_map(|c| c.to_string()),
        ],
        0..12,
    )
    .prop_map(|v| v.concat())
}

proptest! {
    /// Что бы ни было на входе: паники нет, вырезанное начало + остаток = исходная строка.
    #[test]
    fn split_is_lossless(s in prop_oneof![numberish(), ".{0,300}"]) {
        if let Some(sp) = split_number(&s) {
            prop_assert_eq!(format!("{}{}", sp.number.raw, sp.rest), s);
        }
    }

    /// Номер из ряда модели + знак + разделитель + текст разбирается обратно в то же значение.
    #[test]
    fn formatted_number_roundtrip(
        kind in 0u8..7,
        a in 1u32..=999,
        b in 1u32..=999,
        k in 1u32..=29,
        r in 1u32..=399,
        ins in 1u32..=99,
        sep in prop_oneof![Just(" "), Just("\u{a0}"), Just("\t"), Just("  ")],
        tail in "[А-Я][а-я ]{0,20}",
    ) {
        let (num, expect_label, expect_format): (String, Label, NumberFormat) = match kind {
            0 => (format!("{a}."), Label::Single(a), NumberFormat::Decimal),
            1 => (format!("{a}.{b}."), Label::Multi(vec![a, b]), NumberFormat::DecimalMulti),
            2 => (format!("{a}.{b}.{k}."), Label::Multi(vec![a, b, k]), NumberFormat::DecimalMulti),
            3 => (
                format!("{})", numbering::format_russian(k, false, RULES).unwrap()),
                Label::Single(k),
                NumberFormat::RussianLower,
            ),
            4 => (
                format!("{}.", numbering::format_roman(r, true).unwrap()),
                Label::Single(r),
                NumberFormat::RomanUpper,
            ),
            5 => (
                format!("{}.", numbering::format_insert(&[a], ins).unwrap()),
                Label::insert(NumberFormat::DecimalMulti, vec![a], ins),
                NumberFormat::Insert,
            ),
            _ => (
                format!(
                    "{}.",
                    numbering::format_insert_styled(&[a], ins, InsertStyle::Superscript).unwrap()
                ),
                Label::insert(NumberFormat::DecimalMulti, vec![a], ins),
                NumberFormat::Insert,
            ),
        };
        // Римские: одиночные C, D, L, M и значения, в записи которых нет допустимой формы, не номера.
        let single_excluded = kind == 4 && matches!(r, 50 | 100 | 500 | 1000);
        let s = format!("{num}{sep}{tail}");
        match split_number(&s) {
            Some(sp) => {
                // Одиночные I, V, X с точкой и словом с прописной дальше — кандидат с пониженным доверием.
                prop_assert!(!sp.number.low_confidence || (kind == 4 && matches!(r, 1 | 5 | 10)));
                prop_assert_eq!(sp.number.format, expect_format);
                prop_assert_eq!(sp.number.label.as_ref(), Some(&expect_label));
                prop_assert_eq!(sp.rest, tail.as_str());
                prop_assert_eq!(format!("{}{}", sp.number.raw, sp.rest), s);
            }
            None => prop_assert!(single_excluded, "номер не разобран: {s:?}"),
        }
    }
}

proptest! {
    /// Даты, суммы, «n (прописью) дней» и инициалы с фамилией — не номера.
    #[test]
    fn false_numbers_are_never_numbers(
        d in 1u32..=31,
        m in 1u32..=12,
        y in 1000u32..=2999,
        n in 1u32..=999_999,
        words in "[а-я]{3,12}",
        initial in "[АБВГДЕЖЗКЛНОПРТУФЦЧШЩЭЮЯ]",
        surname in "[А-Я][а-я]{2,12}",
        pad in prop_oneof![Just(""), Just("0")],
    ) {
        let cases = [
            format!("{pad}{d}.{pad}{m}.{y} г."),
            format!("{d}.{m}.{y}"),
            format!("{d}.{m}.{y}. Договор"),
            format!("{n} руб."),
            format!("{n} ({words}) дней"),
            format!("{d}.{m} млн руб."),
            format!("{initial}. {surname}"),
            format!("{initial}.{surname}"),
            format!("{initial}. {initial}. {surname}"),
        ];
        for s in &cases {
            prop_assert!(split_number(s).is_none(), "{s:?}");
        }
    }
}

fn arb_inline() -> impl Strategy<Value = Inline> {
    prop_oneof![
        ("[0-9.)а-яА-Я ¹\t]{1,6}", any::<bool>(), any::<bool>()).prop_map(|(t, bold, sup)| {
            Inline::Text {
                text: t,
                marks: RunProps {
                    bold: bold.then_some(true),
                    vert_align: sup.then_some(VertAlign::Superscript),
                    ..RunProps::default()
                },
                style: None,
                link: None,
            }
        }),
        Just(Inline::Tab),
        Just(Inline::LineBreak),
    ]
}

proptest! {
    /// Вырезанное начало + остаток = исходное содержимое абзаца (в канонической форме).
    #[test]
    fn paragraph_split_keeps_content(content in proptest::collection::vec(arb_inline(), 0..8)) {
        let mut canon = content.clone();
        canonicalize(&mut canon);
        let sp = split_paragraph(&canon);
        let mut joined = sp.removed.clone();
        joined.extend(sp.rest.clone());
        canonicalize(&mut joined);
        prop_assert_eq!(joined, canon.clone());
        if sp.number.is_none() {
            prop_assert!(sp.removed.is_empty());
            prop_assert_eq!(sp.rest, canon);
        }
    }
}
