//! Ручная нумерация эталона `tests/golden/dkp-zdanie-ds1` (S1-15; PARSE-1, PARSE-2): номера,
//! набранные вручную, разбираются так, как в `structure.txt`, и не теряются.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use rdk_io_docx::{DocxReadOptions, read_docx};
use rdk_model::{Inline, NumberFormat, NumberSource, NumberSuffix, NumberWord, canonicalize};
use rdk_parser::analyze;

fn golden() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/golden/dkp-zdanie-ds1")
}

/// Номера из `structure.txt`: раздел `N`, пункт и подпункт — как записаны.
fn expected_numbers() -> Vec<String> {
    std::fs::read_to_string(golden().join("structure.txt"))
        .unwrap()
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = l
                .strip_prefix("section ")
                .or_else(|| l.strip_prefix("point "))
                .or_else(|| l.strip_prefix("subpoint "))?;
            Some(rest.split(' ').next()?.to_owned())
        })
        .collect()
}

#[test]
fn golden_manual_numbers_match_structure() {
    let bytes = std::fs::read(golden().join("before.docx")).unwrap();
    let import = read_docx(&bytes, &DocxReadOptions::default()).unwrap();
    let a = analyze(&import.source, Some(&import.styles));

    let manual: Vec<_> = a
        .paragraphs
        .iter()
        .filter(|p| !p.in_table)
        .filter_map(|p| p.number.as_ref().map(|n| (p, n)))
        .collect();
    let got: Vec<String> = manual.iter().map(|(_, n)| n.text.clone()).collect();
    assert_eq!(got, expected_numbers());

    // Все номера набраны вручную; номер не теряется: вырезанное + остаток = содержимое.
    for p in a.paragraphs.iter().filter(|p| p.number.is_some()) {
        let n = p.number.as_ref().unwrap();
        assert_eq!(n.source, NumberSource::Manual);
        let mut joined = p.removed.clone();
        joined.extend(p.text.clone());
        canonicalize(&mut joined);
        let src = import
            .source
            .blocks
            .iter()
            .find_map(|b| match b {
                rdk_model::SourceBlock::Paragraph(sp) if sp.index == p.index => Some(sp),
                _ => None,
            })
            .unwrap();
        assert_eq!(joined, src.content);
        let removed_text: String = p
            .removed
            .iter()
            .filter_map(|i| match i {
                Inline::Text { text, .. } => Some(text.as_str()),
                Inline::Tab => Some("\t"),
                _ => None,
            })
            .collect();
        assert_eq!(removed_text, n.raw);
    }

    // Разделы «N.» — десятичные с точкой, пункты — многоуровневые; слов и вставок нет.
    for (_, n) in &manual {
        assert_eq!(n.suffix, NumberSuffix::Dot, "{}", n.text);
        assert!(n.word.is_none() || n.word == Some(NumberWord::Punkt));
        let single = !n.text.contains('.');
        assert_eq!(
            n.format,
            if single {
                NumberFormat::Decimal
            } else {
                NumberFormat::DecimalMulti
            }
        );
    }
    assert!(a.findings.is_empty(), "{:?}", a.findings);

    // Ложных номеров нет: заголовок, шапка с датой и преамбула без номера.
    let numbered = a.paragraphs.iter().filter(|p| p.number.is_some()).count();
    assert_eq!(numbered, manual.len());
}
