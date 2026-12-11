//! S0-20: шрифты, shaping, целые EMU, fontSetHash (RISK-1, RISK-5, ED-2; ADR-0001, ADR-0002).

// Интеграционный тест: вспомогательные функции вне #[test] тоже могут паниковать.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use rdk_layout::{Substitution, font_set, measure};

/// Таблица ширин эталона из `tools/font-metrics/reference` (S0-34).
fn reference(name: &str) -> (u16, BTreeMap<String, u16>) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/font-metrics/reference")
        .join(name);
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let upm = v["unitsPerEm"].as_u64().unwrap() as u16;
    let adv = v["advances"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_u64().unwrap() as u16))
        .collect();
    (upm, adv)
}

const KNOWN: &[&str] = &[
    "Договор",
    "ДОГОВОР №\u{00A0}01-09/Д",
    "3\u{00A0}500\u{00A0}000 (три миллиона пятьсот тысяч) рублей",
    "«Цена» и „внутренние“ – тире — длинное § 5 (1,5 %)",
    "Съешь же ещё этих мягких французских булок, да выпей чаю.",
    "AVATAR To Ту fi ffl Wa",
];

/// Ширины строк совпадают с суммой ширин Times New Roman / Arial / Courier New по таблице
/// эталона (кернинг и лигатуры выключены, ширины метрически совместимы — ADR-0002).
#[test]
fn widths_match_microsoft_reference() {
    let fonts = font_set().unwrap();
    let cases = [
        ("Times New Roman", "TimesNewRoman"),
        ("Arial", "Arial"),
        ("Courier New", "CourierNew"),
    ];
    for (family, file) in cases {
        for (bold, italic, suffix) in [
            (false, false, "Regular"),
            (true, false, "Bold"),
            (false, true, "Italic"),
            (true, true, "BoldItalic"),
        ] {
            let (upm, adv) = reference(&format!("{file}-{suffix}.json"));
            for text in KNOWN {
                let m = measure(fonts, text, family, 28, bold, italic).unwrap();
                let expected: i64 = text
                    .chars()
                    .map(|c| {
                        let key = format!("U+{:04X}", u32::from(c));
                        i64::from(*adv.get(&key).unwrap_or_else(|| panic!("{key}")))
                    })
                    .sum();
                assert_eq!(m.units_per_em, upm);
                assert_eq!(m.total_units, expected, "{family} {suffix}: «{text}»");
                assert_eq!(m.width_emu, expected * 177_800 / i64::from(upm));
            }
        }
    }
}

/// Кернинг и лигатуры выключены: один кластер на символ, ширина = сумма hmtx.
#[test]
fn kerning_and_ligatures_disabled() {
    let fonts = font_set().unwrap();
    for family in ["Times New Roman", "Arial"] {
        let face = fonts.resolve(family, false, false).face;
        for text in ["AV", "To", "Ту", "fi", "ffl", "Wa", "LT"] {
            let m = measure(fonts, text, family, 24, false, false).unwrap();
            assert_eq!(
                m.cluster_units.len(),
                text.chars().count(),
                "{family} {text}"
            );
            let hmtx: Vec<i32> = text
                .chars()
                .map(|c| i32::from(fonts.char_advance(face, c).unwrap()))
                .collect();
            assert_eq!(m.cluster_units, hmtx, "{family} {text}");
        }
    }
}

#[test]
fn soft_hyphen_is_invisible_inside_line() {
    let fonts = font_set().unwrap();
    let with = measure(
        fonts,
        "пред\u{00AD}усмотренных",
        "Times New Roman",
        28,
        false,
        false,
    )
    .unwrap();
    let without = measure(
        fonts,
        "предусмотренных",
        "Times New Roman",
        28,
        false,
        false,
    )
    .unwrap();
    assert_eq!(with.total_units, without.total_units);
}

#[test]
fn substitution_keeps_metric_compatibility() {
    let fonts = font_set().unwrap();
    assert_eq!(
        fonts.resolve("Times New Roman", false, false).substitution,
        Substitution::MetricCompatible
    );
    assert_eq!(
        fonts.resolve("Calibri", false, false).substitution,
        Substitution::Fallback
    );
}

/// Снимок ширин известных строк в целых EMU: одинаков на Windows и Linux (K2).
#[test]
fn snapshot_known_widths() {
    let fonts = font_set().unwrap();
    let mut out = String::new();
    let _ = writeln!(out, "fontSetHash: {}", fonts.hash());
    for family in ["Times New Roman", "Arial", "Courier New", "Calibri"] {
        for size in [24u16, 26, 28] {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                for text in KNOWN {
                    let m = measure(fonts, text, family, size, bold, italic).unwrap();
                    let _ = writeln!(
                        out,
                        "{family} {size} b={} i={} -> {} units={} emu={} |{}|",
                        u8::from(bold),
                        u8::from(italic),
                        m.face_file,
                        m.total_units,
                        m.width_emu,
                        text.replace('\u{00A0}', "·")
                    );
                }
            }
        }
    }
    insta::assert_snapshot!(out);
}
