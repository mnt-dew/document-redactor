//! Ряд букв подпунктов — настройка документа (S1-06a; MODEL-3, ED-3, NUM-2; п. 19 Приказа
//! № 222; решение заказчика 13.12.2026).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, doc, number};
use proptest::prelude::*;
use rdk_model::numbering::{
    Label, MAX_LETTER_REPEAT, NumberError, format_insert_of, format_label, format_russian,
    infer_letter_rules, next_insert, next_label, next_text, parse_insert_any, parse_insert_with,
    parse_label, parse_number, parse_russian, rule_mismatches,
};
use rdk_model::{
    CeNumber, InsertStyle, LettersOverflow, NumberFormat, NumberingRules, RussianAlphabet,
};

fn rules(a: RussianAlphabet, o: LettersOverflow) -> NumberingRules {
    NumberingRules {
        russian_alphabet: a,
        letters_overflow: o,
    }
}

fn all_rules() -> [NumberingRules; 4] {
    use LettersOverflow::{Digits, Doubled};
    use RussianAlphabet::{WithoutYeru, Word};
    [
        rules(Word, Doubled),
        rules(WithoutYeru, Doubled),
        rules(Word, Digits),
        rules(WithoutYeru, Digits),
    ]
}

fn max_n(r: NumberingRules) -> u32 {
    match r.letters_overflow {
        LettersOverflow::Doubled => r.russian_len() * MAX_LETTER_REPEAT,
        LettersOverflow::Digits => r.russian_len(),
    }
}

fn without_yeru() -> NumberingRules {
    rules(RussianAlphabet::WithoutYeru, LettersOverflow::Doubled)
}

fn digits() -> NumberingRules {
    rules(RussianAlphabet::Word, LettersOverflow::Digits)
}

proptest! {
    #[test]
    fn roundtrip_for_every_combination(k in 0usize..4, f in 0u32..1000, m in 1u32..1000, upper in any::<bool>()) {
        let r = all_rules()[k];
        let n = f % max_n(r) + 1;
        let fmt = if upper { NumberFormat::RussianUpper } else { NumberFormat::RussianLower };
        let s = format_russian(n, upper, r).unwrap();
        prop_assert_eq!(parse_russian(&s, upper, r).unwrap(), n);
        prop_assert_eq!(parse_label(fmt, &s, r).unwrap(), Label::Single(n));
        // вне ряда
        prop_assert_eq!(format_russian(max_n(r) + 1, upper, r), Err(NumberError::OutOfRange));
        // вставки с буквенной основой
        for style in [InsertStyle::Brackets, InsertStyle::Superscript] {
            let ins = format_insert_of(fmt, &[n], m, style, r).unwrap();
            let p = parse_insert_with(fmt, &ins, r).unwrap();
            prop_assert_eq!((p.base_format, p.base, p.n, p.style), (fmt, vec![n], m, style));
        }
        // следующий — по ряду
        if n < max_n(r) {
            prop_assert_eq!(next_label(fmt, &Label::Single(n), r).unwrap(), Label::Single(n + 1));
        }
    }
}

#[test]
fn yeru_word_vs_without() {
    let f = NumberFormat::RussianLower;
    let word = NumberingRules::default();
    assert_eq!(next_text(f, "щ", word).unwrap(), "ы");
    assert_eq!(parse_russian("ы", false, word), Ok(26));
    assert_eq!(parse_russian("э", false, word), Ok(27));
    let w = without_yeru();
    assert_eq!(next_text(f, "щ", w).unwrap(), "э");
    assert_eq!(parse_russian("э", false, w), Ok(26));
    assert_eq!(parse_russian("ы", false, w), Err(NumberError::NotInSeries));
    assert_eq!(parse_russian("Ы", true, w), Err(NumberError::NotInSeries));
    assert_eq!(format_russian(28, false, w).unwrap(), "я");
    assert_eq!(format_russian(29, false, w).unwrap(), "аа");
    assert_eq!(parse_russian("ёё", false, w), Err(NumberError::Parse));
    assert_eq!(parse_russian("x", false, w), Err(NumberError::Parse));
    assert_eq!(russian_len(w), 28);
    assert_eq!(russian_len(word), 29);
}

fn russian_len(r: NumberingRules) -> u32 {
    r.russian_len()
}

#[test]
fn after_last_letter() {
    let f = NumberFormat::RussianLower;
    for r in [NumberingRules::default(), without_yeru()] {
        assert_eq!(next_text(f, "я", r).unwrap(), "аа");
        assert_eq!(next_text(f, "яя", r).unwrap(), "ааа");
        assert_eq!(next_text(f, "аа", r).unwrap(), "бб");
        // предел повторов
        let last = "я".repeat(MAX_LETTER_REPEAT as usize);
        assert_eq!(next_text(f, &last, r), Err(NumberError::OutOfRange));
        // основа вставки
        assert_eq!(next_insert("я(1)", r).unwrap(), "я(2)");
    }
    let d = digits();
    assert_eq!(next_text(f, "я", d), Err(NumberError::Overflow));
    assert_eq!(parse_russian("аа", false, d), Err(NumberError::NotInSeries));
    assert_eq!(parse_label(f, "аа", d), Err(NumberError::NotInSeries));
    assert_eq!(format_russian(30, false, d), Err(NumberError::OutOfRange));
    // латиница не меняется
    assert_eq!(
        next_text(NumberFormat::LatinLower, "z", NumberingRules::default()),
        Err(NumberError::Overflow)
    );
    assert_eq!(next_text(NumberFormat::LatinLower, "y", d).unwrap(), "z");
    assert_eq!(
        parse_label(NumberFormat::LatinLower, "aa", d).unwrap(),
        Label::Single(27)
    );
}

#[test]
fn insert_base_follows_rules() {
    let w = without_yeru();
    assert_eq!(parse_insert_any("ы(1)", w), Err(NumberError::NotInSeries));
    assert_eq!(next_insert("ы", w), Err(NumberError::NotInSeries));
    assert_eq!(parse_insert_any("ё(1)", w), Err(NumberError::Parse));
    assert_eq!(
        parse_insert_with(NumberFormat::RussianLower, "ы(1)", w),
        Err(NumberError::NotInSeries)
    );
    assert_eq!(parse_insert_any("э(1)", w).unwrap().base, vec![26]);
    assert_eq!(
        parse_insert_any("э¹", NumberingRules::default())
            .unwrap()
            .base,
        vec![27]
    );
}

fn num_rus(text: &str) -> CeNumber {
    let mut n = number("1");
    n.text = text.to_owned();
    n.format = NumberFormat::RussianLower;
    n
}

#[test]
fn validate_independent_of_rules_but_mismatches_found() {
    let mut b = B::new();
    let mut sub_y = b.subpoint("а", vec![]);
    sub_y.number = Some(num_rus("ы"));
    let mut sub_aa = b.subpoint("а", vec![]);
    sub_aa.number = Some(num_rus("аа"));
    let mut sub_e = b.subpoint("а", vec![]);
    sub_e.number = Some(num_rus("э"));
    let (y, aa) = (sub_y.id, sub_aa.id);
    let pt = {
        let mut p = b.point("1.");
        p.children.extend([sub_y, sub_aa, sub_e]);
        p
    };
    let mut d = doc(vec![pt]);
    for r in all_rules() {
        d.numbering = r;
        assert_eq!(d.validate(), Ok(()), "{r:?}");
    }
    d.numbering = NumberingRules::default();
    assert!(rule_mismatches(&d).is_empty());
    d.numbering = without_yeru();
    assert_eq!(rule_mismatches(&d), vec![y]);
    d.numbering = digits();
    assert_eq!(rule_mismatches(&d), vec![aa]);
    d.numbering = rules(RussianAlphabet::WithoutYeru, LettersOverflow::Digits);
    assert_eq!(rule_mismatches(&d), vec![y, aa]);
}

#[test]
fn mismatch_for_insert_with_russian_base() {
    let mut b = B::new();
    let mut sub = b.subpoint("а", vec![]);
    let mut n = number("а(1)");
    n.text = "ы(1)".to_owned();
    n.format = NumberFormat::Insert;
    n.insert_base_format = Some(NumberFormat::RussianLower);
    sub.number = Some(n);
    let id = sub.id;
    let mut pt = b.point("1.");
    pt.children.push(sub);
    let mut d = doc(vec![pt]);
    assert_eq!(d.validate(), Ok(()));
    assert!(rule_mismatches(&d).is_empty());
    d.numbering = without_yeru();
    assert_eq!(d.validate(), Ok(()));
    assert_eq!(rule_mismatches(&d), vec![id]);
}

#[test]
fn without_yeru_with_digits_overflows_after_last_letter() {
    let r = rules(RussianAlphabet::WithoutYeru, LettersOverflow::Digits);
    let f = NumberFormat::RussianLower;
    assert_eq!(next_text(f, "ю", r).unwrap(), "я");
    assert_eq!(next_text(f, "я", r), Err(NumberError::Overflow));
}

#[test]
fn mismatch_ignores_other_formats_and_garbage() {
    let mut b = B::new();
    let pt = b.point("1.2");
    let mut d = doc(vec![pt]);
    d.numbering = without_yeru();
    assert!(rule_mismatches(&d).is_empty());
    let n = num_rus("ы");
    assert_eq!(
        parse_number(&n, without_yeru()),
        Err(NumberError::NotInSeries)
    );
    assert!(parse_number(&n, NumberingRules::SUPERSET).is_ok());
}

#[test]
fn infer() {
    let g = infer_letter_rules([["а", "щ", "э", "ю"].as_slice()]);
    assert_eq!(g.rules.russian_alphabet, RussianAlphabet::WithoutYeru);
    assert!(!g.conflict);
    let g = infer_letter_rules([["щ", "ы", "э"].as_slice()]);
    assert_eq!(g.rules, NumberingRules::default());
    assert!(!g.conflict);
    let g = infer_letter_rules([["щ", "э"].as_slice(), ["ы"].as_slice()]);
    assert!(g.conflict);
    assert_eq!(g.rules, NumberingRules::default());
    let g = infer_letter_rules([["я", "аа"].as_slice()]);
    assert_eq!(g.rules.letters_overflow, LettersOverflow::Doubled);
    assert!(!g.conflict);
    let g = infer_letter_rules([["Щ", "Э"].as_slice()]);
    assert_eq!(g.rules.russian_alphabet, RussianAlphabet::WithoutYeru);
    // «щ» и «э» в разных списках или не подряд — не признак
    let g = infer_letter_rules([
        ["щ"].as_slice(),
        ["э"].as_slice(),
        ["щ", "я", "э"].as_slice(),
    ]);
    assert_eq!(g.rules, NumberingRules::default());
    let g = infer_letter_rules(std::iter::empty::<&[&str]>());
    assert_eq!(g.rules, NumberingRules::default());
    assert!(!g.conflict);
}

#[test]
fn format_label_respects_rules() {
    let w = without_yeru();
    assert_eq!(
        format_label(NumberFormat::RussianLower, &Label::Single(26), w).unwrap(),
        "э"
    );
}
