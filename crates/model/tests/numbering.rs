//! Граничные случаи номеров и подсчёта абзацев (S1-06; MODEL-3…6, ED-3, NUM-2;
//! Приказ Минюста № 222, пп. 19, 21, 37, 53) — через публичный API.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use proptest::prelude::*;
use rdk_model::numbering::{
    Label, LettersOverflow, MAX_LETTER_REPEAT, NumberError, NumberingRules, count_paragraphs,
    document_paragraph_numbers, format_decimal, format_insert, format_insert_styled, format_label,
    format_latin, format_multi, format_roman, format_russian, next_insert, next_label, next_text,
    paragraph_numbers, parse_decimal, parse_insert, parse_label, parse_latin, parse_multi,
    parse_roman, parse_russian,
};
use rdk_model::{
    Ce, CeId, CeKind, CeStatus, Document, IdSource, InsertStyle, NumberFormat, SeqIds,
};

const ALL_FORMATS: [NumberFormat; 9] = [
    NumberFormat::Decimal,
    NumberFormat::DecimalMulti,
    NumberFormat::RussianLower,
    NumberFormat::RussianUpper,
    NumberFormat::LatinLower,
    NumberFormat::RomanUpper,
    NumberFormat::RomanLower,
    NumberFormat::Insert,
    NumberFormat::Other,
];

// ---------- десятичные ----------

#[test]
fn decimal_zero_and_empty() {
    assert_eq!(format_decimal(0), Err(NumberError::OutOfRange));
    assert_eq!(format_decimal(u32::MAX).unwrap(), "4294967295");
    assert_eq!(parse_decimal(""), Err(NumberError::Parse));
    assert_eq!(parse_decimal("0"), Err(NumberError::Parse));
    assert_eq!(parse_decimal("4294967295"), Ok(u32::MAX));
    assert_eq!(parse_decimal("4294967296"), Err(NumberError::Parse));
}

#[test]
fn decimal_rejects_non_ascii_digits_and_spaces() {
    for bad in [
        "１", "١", "५", "¹", "²", "①", "+1", "-1", " 1", "1 ", "1\n", "1_0", "1e1", "0x1", "01",
        "1,5", "١٢",
    ] {
        assert!(parse_decimal(bad).is_err(), "{bad:?}");
        assert!(parse_multi(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn multi_edges() {
    assert_eq!(format_multi(&[]), Err(NumberError::OutOfRange));
    assert_eq!(format_multi(&[1, 0]), Err(NumberError::OutOfRange));
    assert_eq!(format_multi(&[7]).unwrap(), "7");
    assert_eq!(parse_multi("7"), Ok(vec![7]));
    assert_eq!(parse_multi("1.2.3.4.5.6.7.8.9").unwrap().len(), 9);
    assert!(parse_multi("1.2.3.4.5.6.7.8.9.10").is_err()); // не более 9 уровней
    assert!(parse_multi("1. 2").is_err());
    assert!(parse_multi("1,2").is_err());
    assert!(parse_multi("1.0").is_err());
    assert!(parse_multi("1.4294967296").is_err());
}

#[test]
fn next_decimal_overflow_u32() {
    assert_eq!(
        next_text(
            NumberFormat::Decimal,
            "4294967295",
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_text(
            NumberFormat::DecimalMulti,
            "1.4294967295",
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_text(
            NumberFormat::DecimalMulti,
            "4294967295.1",
            NumberingRules::SUPERSET
        )
        .unwrap(),
        "4294967295.2"
    );
    assert_eq!(
        next_text(
            NumberFormat::Decimal,
            "4294967294",
            NumberingRules::SUPERSET
        )
        .unwrap(),
        "4294967295"
    );
}

// ---------- русские буквы ----------

#[test]
fn russian_skipped_letters_never_produced() {
    let all: Vec<String> = (1..=29)
        .map(|n| format_russian(n, false, NumberingRules::SUPERSET).unwrap())
        .collect();
    for banned in ["ё", "й", "ъ", "ь"] {
        assert!(!all.iter().any(|s| s == banned), "{banned}");
        assert_eq!(
            parse_russian(banned, false, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
    }
    for banned in ["Ё", "Й", "Ъ", "Ь"] {
        assert_eq!(
            parse_russian(banned, true, NumberingRules::SUPERSET),
            Err(NumberError::Parse)
        );
    }
    assert_eq!(all.concat(), "абвгдежзиклмнопрстуфхцчшщыэюя");
}

#[test]
fn russian_upper_series_and_case_strictness() {
    assert_eq!(
        format_russian(1, true, NumberingRules::SUPERSET).unwrap(),
        "А"
    );
    assert_eq!(
        format_russian(29, true, NumberingRules::SUPERSET).unwrap(),
        "Я"
    );
    assert_eq!(
        format_russian(30, true, NumberingRules::SUPERSET).unwrap(),
        "АА"
    );
    assert_eq!(parse_russian("ЯЯ", true, NumberingRules::SUPERSET), Ok(58));
    assert_eq!(
        parse_russian("Аа", true, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(
        parse_russian("аА", false, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(
        parse_russian("яЯ", false, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(
        parse_russian("Я", false, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
}

#[test]
fn russian_max_repeat_boundary() {
    let last = 29 * MAX_LETTER_REPEAT; // «яяяяяяяяя»
    assert_eq!(
        format_russian(last, false, NumberingRules::SUPERSET).unwrap(),
        "я".repeat(9)
    );
    assert_eq!(
        format_russian(last + 1, false, NumberingRules::SUPERSET),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        format_russian(0, false, NumberingRules::SUPERSET),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        format_russian(u32::MAX, true, NumberingRules::SUPERSET),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        parse_russian(&"я".repeat(9), false, NumberingRules::SUPERSET),
        Ok(last)
    );
    assert_eq!(
        parse_russian(&"а".repeat(9), false, NumberingRules::SUPERSET),
        Ok(1 + 8 * 29)
    );
    assert_eq!(
        parse_russian(&"а".repeat(10), false, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(
        parse_russian(&"а".repeat(1000), false, NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
}

#[test]
fn russian_whitespace_and_junk() {
    for bad in [
        " а",
        "а ",
        "а)",
        "а.",
        "а\u{301}",
        "a",
        "ａ",
        "1",
        "аб",
        "а\u{200b}",
        "ӑ",
        "\0",
    ] {
        assert!(
            parse_russian(bad, false, NumberingRules::SUPERSET).is_err(),
            "{bad:?}"
        );
        assert!(
            parse_russian(bad, true, NumberingRules::SUPERSET).is_err(),
            "{bad:?}"
        );
    }
    // латинская «a» внешне похожа на «а», но не принимается
    assert!(parse_russian("a", false, NumberingRules::SUPERSET).is_err());
}

#[test]
fn russian_overflow_matrix() {
    for f in [NumberFormat::RussianLower, NumberFormat::RussianUpper] {
        let upper = f == NumberFormat::RussianUpper;
        // По умолчанию (как Word): 29 → 30 («аа») и дальше до предела повторов.
        for n in [28, 29, 30, 58, 59, 260] {
            assert_eq!(
                next_label(f, &Label::Single(n), NumberingRules::SUPERSET),
                Ok(Label::Single(n + 1)),
                "{n}"
            );
        }
        // за пределом повторов и вне диапазона текущего формата — OutOfRange
        for n in [261, 262] {
            assert_eq!(
                next_label(f, &Label::Single(n), NumberingRules::SUPERSET),
                Err(NumberError::OutOfRange),
                "{n}"
            );
        }
        // «цифры»: после «я» — Overflow (п. 19), значение «аа» вне ряда
        let digits = NumberingRules {
            letters_overflow: LettersOverflow::Digits,
            ..NumberingRules::SUPERSET
        };
        assert_eq!(
            next_label(f, &Label::Single(28), digits),
            Ok(Label::Single(29))
        );
        assert_eq!(
            next_label(f, &Label::Single(29), digits),
            Err(NumberError::Overflow)
        );
        assert_eq!(
            next_label(f, &Label::Single(0), NumberingRules::SUPERSET),
            Err(NumberError::OutOfRange)
        );
        let ya = format_russian(29, upper, NumberingRules::SUPERSET).unwrap();
        assert_eq!(next_text(f, &ya, digits), Err(NumberError::Overflow));
    }
}

// ---------- латинские ----------

#[test]
fn latin_series() {
    assert_eq!(format_latin(1, false).unwrap(), "a");
    assert_eq!(format_latin(26, false).unwrap(), "z");
    assert_eq!(format_latin(27, false).unwrap(), "aa");
    assert_eq!(format_latin(26 * 9, true).unwrap(), "Z".repeat(9));
    assert_eq!(
        format_latin(26 * 9 + 1, false),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(format_latin(0, false), Err(NumberError::OutOfRange));
    assert_eq!(parse_latin("z", false), Ok(26));
    assert_eq!(parse_latin("zz", false), Ok(52));
    assert_eq!(parse_latin("Z", true), Ok(26));
    assert_eq!(parse_latin("Z", false), Err(NumberError::Parse));
    assert_eq!(parse_latin("z", true), Err(NumberError::Parse));
    assert_eq!(parse_latin("я", false), Err(NumberError::Parse));
    assert_eq!(parse_latin("", false), Err(NumberError::Parse));
    assert_eq!(parse_latin(&"a".repeat(10), false), Err(NumberError::Parse));
}

#[test]
fn latin_overflow() {
    let f = NumberFormat::LatinLower;
    assert_eq!(next_text(f, "y", NumberingRules::SUPERSET).unwrap(), "z");
    assert_eq!(
        next_text(f, "z", NumberingRules::SUPERSET),
        Err(NumberError::Overflow)
    );
    assert_eq!(
        next_text(f, "aa", NumberingRules::SUPERSET),
        Err(NumberError::Overflow)
    );
    assert_eq!(
        next_text(f, "A", NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
}

/// Канонический вид: если разбор принял текст, форматирование значения обязано вернуть
/// тот же текст. Турецкая «İ» (U+0130) и знак Кельвина «K» (U+212A) в нижнем регистре
/// превращаются в «i» и «k» и ошибочно принимаются как верхний регистр.
#[test]
fn latin_upper_parse_is_canonical_only() {
    for bad in ["\u{130}", "\u{212A}"] {
        assert!(
            parse_latin(bad, true).is_err(),
            "{bad:?} принят как {:?}",
            parse_latin(bad, true)
        );
    }
}

// ---------- римские ----------

#[test]
fn roman_boundaries() {
    assert_eq!(format_roman(0, true), Err(NumberError::OutOfRange));
    assert_eq!(format_roman(4000, false), Err(NumberError::OutOfRange));
    assert_eq!(format_roman(u32::MAX, true), Err(NumberError::OutOfRange));
    assert_eq!(format_roman(3999, true).unwrap(), "MMMCMXCIX");
    assert_eq!(format_roman(3888, true).unwrap(), "MMMDCCCLXXXVIII");
    for (n, s) in [
        (4, "IV"),
        (9, "IX"),
        (40, "XL"),
        (90, "XC"),
        (400, "CD"),
        (900, "CM"),
    ] {
        assert_eq!(format_roman(n, true).unwrap(), s);
        assert_eq!(parse_roman(s, true), Ok(n));
    }
    assert_eq!(parse_roman("MMMM", true), Err(NumberError::Parse));
    assert_eq!(parse_roman("MMMMCMXCIX", true), Err(NumberError::Parse));
    assert_eq!(
        parse_roman("M".repeat(100_000).as_str(), true),
        Err(NumberError::Parse)
    );
}

#[test]
fn roman_non_canonical_and_lookalikes_rejected() {
    for bad in [
        "IIII", "VV", "VX", "IL", "IC", "ID", "XM", "XD", "LC", "DM", "IXI", "IIV", "VIV", "CMC",
        "MCMC", "XXXX", "LL", "DD", "0", "N", " I", "I ", "I.", "Ⅳ", "ⅳ", "ХІ", "I\u{301}",
        "\u{131}", "ſ",
    ] {
        assert!(parse_roman(bad, true).is_err(), "{bad:?}");
        assert!(parse_roman(bad, false).is_err(), "{bad:?}");
    }
}

#[test]
fn roman_case_strictness() {
    assert!(parse_roman("iv", true).is_err());
    assert!(parse_roman("IV", false).is_err());
    assert!(parse_roman("Iv", false).is_err());
    assert!(parse_roman("iV", true).is_err());
    assert_eq!(parse_roman("mmmcmxcix", false), Ok(3999));
}

#[test]
fn roman_next_boundaries() {
    for f in [NumberFormat::RomanUpper, NumberFormat::RomanLower] {
        assert_eq!(
            next_label(f, &Label::Single(3998), NumberingRules::SUPERSET),
            Ok(Label::Single(3999))
        );
        assert_eq!(
            next_label(f, &Label::Single(3999), NumberingRules::SUPERSET),
            Err(NumberError::OutOfRange)
        );
        assert_eq!(
            next_label(f, &Label::Single(0), NumberingRules::SUPERSET),
            Err(NumberError::OutOfRange)
        );
        assert_eq!(
            next_label(f, &Label::Single(u32::MAX), NumberingRules::SUPERSET),
            Err(NumberError::OutOfRange)
        );
    }
    assert_eq!(
        next_text(NumberFormat::RomanLower, "iii", NumberingRules::SUPERSET).unwrap(),
        "iv"
    );
    assert_eq!(
        next_text(NumberFormat::RomanUpper, "VIII", NumberingRules::SUPERSET).unwrap(),
        "IX"
    );
    assert_eq!(
        next_text(NumberFormat::RomanUpper, "XXXIX", NumberingRules::SUPERSET).unwrap(),
        "XL"
    );
}

// ---------- вставки ----------

#[test]
fn insert_invalid_forms() {
    for bad in [
        "",
        "()",
        "5(1)(1)",
        "5(1)¹",
        "5¹(1)",
        "5(1))",
        "((1))",
        "5((1))",
        "5(01)",
        "5(+1)",
        "5( 1)",
        "5 (1)",
        "5(1) ",
        " 5(1)",
        "5(1)\n",
        "5(",
        "5)",
        "5(1]",
        "5[1]",
        "5(-1)",
        "5(4294967296)",
        "5⁰",
        "5¹ ",
        "5 ¹",
        "¹²",
        "5¹.",
        "5.¹",
        ".5¹",
        "5₁",
        "5(１)",
        "５(1)",
        "5⁺",
        "5¹⁻",
        "0(1)",
        "5(0)",
        "0¹",
        "5.0(1)",
        "5..3(1)",
        "5.(1)",
        "1.2.",
        "5¹a",
    ] {
        assert!(parse_insert(bad).is_err(), "{bad:?}");
        assert!(
            parse_label(NumberFormat::Insert, bad, NumberingRules::SUPERSET).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn insert_multilevel_base_and_styles() {
    assert_eq!(
        parse_insert("2.3.1(4)"),
        Ok((vec![2, 3, 1], 4, InsertStyle::Brackets))
    );
    assert_eq!(
        parse_insert("2.3.1⁴"),
        Ok((vec![2, 3, 1], 4, InsertStyle::Superscript))
    );
    assert_eq!(
        format_insert_styled(&[2, 3, 1], 4, InsertStyle::Superscript).unwrap(),
        "2.3.1⁴"
    );
    assert_eq!(format_insert(&[2, 3, 1], 4).unwrap(), "2.3.1(4)");
    assert_eq!(
        next_insert("2.3.1", NumberingRules::SUPERSET).unwrap(),
        "2.3.1(1)"
    );
    assert_eq!(
        next_insert("2.3.1(4)", NumberingRules::SUPERSET).unwrap(),
        "2.3.1(5)"
    );
    assert_eq!(
        next_insert("2.3.1⁴", NumberingRules::SUPERSET).unwrap(),
        "2.3.1(5)"
    );
}

#[test]
fn insert_all_superscript_digits() {
    let s = format_insert_styled(&[5], 1_234_567_890, InsertStyle::Superscript).unwrap();
    assert_eq!(s, "5¹²³⁴⁵⁶⁷⁸⁹⁰");
    assert_eq!(
        parse_insert(&s),
        Ok((vec![5], 1_234_567_890, InsertStyle::Superscript))
    );
    // «⁰» допустим внутри числа, но не как всё число
    assert_eq!(
        parse_insert("5¹⁰"),
        Ok((vec![5], 10, InsertStyle::Superscript))
    );
    assert!(parse_insert("5⁰").is_err());
    assert!(parse_insert("5⁰¹").is_err());
}

#[test]
fn insert_zero_and_overflow() {
    assert_eq!(format_insert(&[5], 0), Err(NumberError::OutOfRange));
    assert_eq!(format_insert(&[], 1), Err(NumberError::OutOfRange));
    assert_eq!(format_insert(&[0], 1), Err(NumberError::OutOfRange));
    assert_eq!(
        format_insert_styled(&[5], 0, InsertStyle::Superscript),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        format_insert_styled(&[], 1, InsertStyle::Superscript),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_insert("5(4294967295)", NumberingRules::SUPERSET),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_insert("5(4294967294)", NumberingRules::SUPERSET).unwrap(),
        "5(4294967295)"
    );
    assert_eq!(
        next_insert("", NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(
        next_insert("5(1)(1)", NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
    assert_eq!(next_insert("а", NumberingRules::SUPERSET).unwrap(), "а(1)");
}

#[test]
fn insert_u32_superscript_overflow() {
    // 4294967296 надстрочными цифрами
    assert!(parse_insert("5⁴²⁹⁴⁹⁶⁷²⁹⁶").is_err());
    assert_eq!(
        parse_insert("5⁴²⁹⁴⁹⁶⁷²⁹⁵"),
        Ok((vec![5], u32::MAX, InsertStyle::Superscript))
    );
}

#[test]
fn insert_next_label_through_formats() {
    let l = Label::Insert {
        base_format: NumberFormat::DecimalMulti,
        base: vec![5],
        n: 1,
    };
    assert_eq!(
        next_label(NumberFormat::Insert, &l, NumberingRules::SUPERSET),
        Ok(Label::Insert {
            base_format: NumberFormat::DecimalMulti,
            base: vec![5],
            n: 2
        })
    );
    assert_eq!(
        next_label(
            NumberFormat::Insert,
            &Label::Insert {
                base_format: NumberFormat::DecimalMulti,
                base: vec![5],
                n: u32::MAX
            },
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_label(
            NumberFormat::Insert,
            &Label::Insert {
                base_format: NumberFormat::DecimalMulti,
                base: vec![],
                n: 1
            },
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_text(NumberFormat::Insert, "5(1)", NumberingRules::SUPERSET).unwrap(),
        "5(2)"
    );
    assert_eq!(
        next_text(NumberFormat::Insert, "5¹", NumberingRules::SUPERSET).unwrap(),
        "5(2)"
    );
    // голая основа без вставки в формате Insert не разбирается
    assert_eq!(
        next_text(NumberFormat::Insert, "5", NumberingRules::SUPERSET),
        Err(NumberError::Parse)
    );
}

// ---------- общий интерфейс ----------

#[test]
fn label_format_mismatch_matrix() {
    let single = Label::Single(1);
    let multi = Label::Multi(vec![1, 2]);
    let ins = Label::Insert {
        base_format: NumberFormat::DecimalMulti,
        base: vec![1],
        n: 1,
    };
    for f in ALL_FORMATS {
        let ok_single = matches!(
            f,
            NumberFormat::Decimal
                | NumberFormat::RussianLower
                | NumberFormat::RussianUpper
                | NumberFormat::LatinLower
                | NumberFormat::RomanUpper
                | NumberFormat::RomanLower
        );
        assert_eq!(
            format_label(f, &single, NumberingRules::SUPERSET).is_ok(),
            ok_single,
            "{f:?}"
        );
        assert_eq!(
            format_label(f, &multi, NumberingRules::SUPERSET).is_ok(),
            f == NumberFormat::DecimalMulti,
            "{f:?}"
        );
        assert_eq!(
            format_label(f, &ins, NumberingRules::SUPERSET).is_ok(),
            f == NumberFormat::Insert,
            "{f:?}"
        );
        if !ok_single {
            assert_eq!(
                format_label(f, &single, NumberingRules::SUPERSET),
                Err(NumberError::Unsupported)
            );
            assert_eq!(
                next_label(f, &single, NumberingRules::SUPERSET),
                Err(NumberError::Unsupported)
            );
        }
    }
    assert_eq!(
        parse_label(NumberFormat::Other, "", NumberingRules::SUPERSET),
        Err(NumberError::Unsupported)
    );
    assert_eq!(
        next_text(NumberFormat::Other, "1", NumberingRules::SUPERSET),
        Err(NumberError::Unsupported)
    );
}

#[test]
fn empty_string_parses_nowhere() {
    for f in ALL_FORMATS {
        assert!(
            parse_label(f, "", NumberingRules::SUPERSET).is_err(),
            "{f:?}"
        );
    }
}

#[test]
fn multi_label_with_empty_vec_rejected_by_next() {
    assert_eq!(
        next_label(
            NumberFormat::DecimalMulti,
            &Label::Multi(vec![]),
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
    assert_eq!(
        next_label(
            NumberFormat::DecimalMulti,
            &Label::Multi(vec![1, 0]),
            NumberingRules::SUPERSET
        ),
        Err(NumberError::OutOfRange)
    );
}

#[test]
fn big_inputs_do_not_panic() {
    let big = "9".repeat(100_000);
    let sup = "¹".repeat(100_000);
    let dots = ".".repeat(100_000);
    for f in ALL_FORMATS {
        for s in [&big, &sup, &dots] {
            let _ = parse_label(f, s, NumberingRules::SUPERSET);
        }
    }
    let _ = parse_insert(&format!("5{sup}"));
    let _ = parse_insert(&format!("{big}({big})"));
}

proptest! {
    #[test]
    fn arbitrary_unicode_never_panics(s in any::<String>()) {
        for f in ALL_FORMATS {
            let _ = parse_label(f, &s, NumberingRules::SUPERSET);
            let _ = next_text(f, &s, NumberingRules::SUPERSET);
        }
        let _ = parse_insert(&s);
        let _ = next_insert(&s, NumberingRules::SUPERSET);
        let _ = parse_russian(&s, true, NumberingRules::SUPERSET);
        let _ = parse_latin(&s, true);
        let _ = parse_roman(&s, false);
    }

    /// Всё, что разобрано, форматируется обратно в тот же текст (канонический вид).
    #[test]
    fn parsed_text_is_canonical(s in "[ivxlcdmIVXLCDM0-9a-zA-Zа-яА-ЯёЁ().¹²³⁴⁵⁶⁷⁸⁹⁰ ]{0,12}") {
        for f in ALL_FORMATS {
            if let Ok(l) = parse_label(f, &s, NumberingRules::SUPERSET) && f != NumberFormat::Insert {
                prop_assert_eq!(format_label(f, &l, NumberingRules::SUPERSET).unwrap(), s.clone(), "{:?}", f);
            }
        }
    }

    #[test]
    fn next_is_strictly_greater_decimal(n in 1u32..u32::MAX) {
        let l = next_label(NumberFormat::Decimal, &Label::Single(n), NumberingRules::SUPERSET).unwrap();
        prop_assert_eq!(l, Label::Single(n + 1));
    }

    #[test]
    fn next_roman_matches_value(n in 1u32..3999) {
        let t = format_roman(n, true).unwrap();
        prop_assert_eq!(next_text(NumberFormat::RomanUpper, &t, NumberingRules::SUPERSET).unwrap(), format_roman(n + 1, true).unwrap());
    }
}

// ---------- подсчёт абзацев ----------

fn p(ids: &mut SeqIds) -> Ce {
    Ce::paragraph(ids.next_id(), vec![])
}

fn node(kind: CeKind, children: Vec<Ce>, ids: &mut SeqIds) -> Ce {
    Ce::with_children(ids.next_id(), kind, children)
}

#[test]
fn count_empty_ce_and_leaf_kinds() {
    let mut ids = SeqIds::new();
    for kind in [
        CeKind::Section,
        CeKind::Point,
        CeKind::Subpoint,
        CeKind::Appendix,
    ] {
        let ce = node(kind, vec![], &mut ids);
        assert!(paragraph_numbers(&ce).is_empty(), "{kind:?}");
        assert_eq!(count_paragraphs(&ce), 0);
    }
    // СЕ только из подпунктов — своих абзацев нет
    let sub = node(CeKind::Subpoint, vec![p(&mut ids)], &mut ids);
    let pt = node(CeKind::Point, vec![sub], &mut ids);
    assert_eq!(count_paragraphs(&pt), 0);
}

#[test]
fn count_only_for_counting_kinds() {
    let mut ids = SeqIds::new();
    for kind in [
        CeKind::Title,
        CeKind::Header,
        CeKind::Preamble,
        CeKind::Table,
        CeKind::TableRow,
        CeKind::TableColumn,
        CeKind::Signatures,
        CeKind::Other,
        CeKind::Paragraph,
        CeKind::Footnote,
    ] {
        let ce = node(kind, vec![p(&mut ids), p(&mut ids)], &mut ids);
        assert!(paragraph_numbers(&ce).is_empty(), "{kind:?}");
    }
    let app = node(CeKind::Appendix, vec![p(&mut ids), p(&mut ids)], &mut ids);
    assert_eq!(count_paragraphs(&app), 2);
}

#[test]
fn paragraphs_after_subpoints_continue_numbering() {
    let mut ids = SeqIds::new();
    let a = p(&mut ids);
    let s1 = node(CeKind::Subpoint, vec![p(&mut ids), p(&mut ids)], &mut ids);
    let b = p(&mut ids);
    let s2 = node(CeKind::Subpoint, vec![p(&mut ids)], &mut ids);
    let c = p(&mut ids);
    let (ia, ib, ic) = (a.id, b.id, c.id);
    let pt = node(CeKind::Point, vec![a, s1, b, s2, c], &mut ids);
    assert_eq!(paragraph_numbers(&pt), vec![(ia, 1), (ib, 2), (ic, 3)]);
}

#[test]
fn repealed_counted_excluded_not_including_nested() {
    let mut ids = SeqIds::new();
    let mut a = p(&mut ids);
    a.status = CeStatus::Repealed;
    let mut b = p(&mut ids);
    b.status = CeStatus::Excluded;
    let c = p(&mut ids);
    let ic = c.id;
    // утратившие силу подпункт с абзацами внутри и сам пункт
    let mut sub = node(CeKind::Subpoint, vec![p(&mut ids), p(&mut ids)], &mut ids);
    sub.status = CeStatus::Repealed;
    let mut pt = node(CeKind::Point, vec![a, b, sub, c], &mut ids);
    pt.status = CeStatus::Repealed;
    let nums = paragraph_numbers(&pt);
    assert_eq!(nums.len(), 2); // исключённый b не считается (п. 47 пп. 3)
    assert_eq!(nums[1], (ic, 2));
    // абзацы внутри утратившего силу подпункта нумеруются с 1 по-своему
    assert_eq!(count_paragraphs(&pt.children[2]), 2);
    let mut doc = Document::new();
    doc.body = vec![pt];
    let m = document_paragraph_numbers(&doc);
    assert_eq!(m.len(), 4);
    assert_eq!(m.values().filter(|&&n| n == 1).count(), 2);
}

#[test]
fn document_map_nested_sections_and_appendix() {
    let mut ids = SeqIds::new();
    let deep = p(&mut ids);
    let deep_id = deep.id;
    let pt = node(CeKind::Point, vec![deep], &mut ids);
    let own = p(&mut ids);
    let own_id = own.id;
    let sec = node(CeKind::Section, vec![own, pt], &mut ids);
    let ap = p(&mut ids);
    let ap_id = ap.id;
    let app = node(CeKind::Appendix, vec![ap], &mut ids);
    let in_table = p(&mut ids);
    let it_id = in_table.id;
    let row = node(CeKind::TableRow, vec![in_table], &mut ids);
    let table = node(CeKind::Table, vec![row], &mut ids);
    let sig_p = p(&mut ids);
    let sig_id = sig_p.id;
    let sig = node(CeKind::Signatures, vec![sig_p], &mut ids);
    let mut doc = Document::new();
    doc.body = vec![sec, app, table, sig];
    let m = document_paragraph_numbers(&doc);
    assert_eq!(m.get(&own_id), Some(&1));
    assert_eq!(m.get(&deep_id), Some(&1)); // у пункта свой отсчёт
    assert_eq!(m.get(&ap_id), Some(&1));
    assert!(!m.contains_key(&it_id));
    assert!(!m.contains_key(&sig_id));
    assert_eq!(m.len(), 3);
}

#[test]
fn empty_document_and_many_paragraphs() {
    let doc = Document::new();
    assert!(document_paragraph_numbers(&doc).is_empty());
    let mut ids = SeqIds::new();
    let kids: Vec<Ce> = (0..5000).map(|_| p(&mut ids)).collect();
    let last: CeId = kids[4999].id;
    let pt = node(CeKind::Point, kids, &mut ids);
    let nums = paragraph_numbers(&pt);
    assert_eq!(nums.last(), Some(&(last, 5000)));
    assert!(nums.windows(2).all(|w| w[1].1 == w[0].1 + 1));
}
