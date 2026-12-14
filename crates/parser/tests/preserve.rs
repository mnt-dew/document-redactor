//! Свойства построения дерева СЕ (S1-16): сохранение текста, `validate()`, детерминизм.
//!
//! «Сохранение текста»: текст всех СЕ дерева в порядке обхода плюс их номера равен тексту
//! исходника (без учёта пробелов: разделители номеров — свойство СЕ, не текст).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, bold};
use proptest::prelude::*;
use rdk_model::{
    CeKind, Inline, NumberSuffix, NumberWord, Part, SeqIds, SourceBlock, SourceDocument,
};
use rdk_parser::{BuildOptions, build_tree};

const WORDS: [&str; 12] = [
    "Продавец",
    "передает",
    "здание",
    "Покупателю",
    "в срок",
    "оплата",
    "производится",
    "Утратил силу.",
    "Предмет Договора",
    "Общие положения",
    "Приложение № 1",
    "Подписи Сторон",
];

const PREFIXES: [&str; 16] = [
    "",
    "",
    "",
    "1. ",
    "2. ",
    "1.1. ",
    "1.2. ",
    "1.1.1. ",
    "а) ",
    "б) ",
    "1) ",
    "I. ",
    "II. ",
    "Глава III ",
    "Статья 4. ",
    "12.1. ",
];

#[derive(Debug, Clone)]
enum Line {
    Para {
        prefix: usize,
        words: Vec<usize>,
        bold: bool,
        centered: bool,
    },
    Table(Vec<Vec<usize>>),
    Empty,
}

fn line() -> impl Strategy<Value = Line> {
    prop_oneof![
        8 => (0..PREFIXES.len(), proptest::collection::vec(0..WORDS.len(), 0..5), any::<bool>(), any::<bool>())
            .prop_map(|(prefix, words, bold, centered)| Line::Para { prefix, words, bold, centered }),
        1 => proptest::collection::vec(proptest::collection::vec(0..WORDS.len(), 0..3), 1..3)
            .prop_map(Line::Table),
        1 => Just(Line::Empty),
    ]
}

fn source(lines: &[Line]) -> SourceDocument {
    let mut b = B::new();
    for l in lines {
        match l {
            Line::Para {
                prefix,
                words,
                bold: is_bold,
                centered,
            } => {
                let text = format!(
                    "{}{}",
                    PREFIXES[*prefix],
                    words
                        .iter()
                        .map(|w| WORDS[*w])
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                let mut p = common::para(if *is_bold && !text.is_empty() {
                    vec![bold(&text)]
                } else if text.is_empty() {
                    Vec::new()
                } else {
                    vec![Inline::text(text)]
                });
                if *centered {
                    p.props.align = Some(rdk_model::TextAlign::Center);
                }
                b.raw(p);
            }
            Line::Table(rows) => {
                let owned: Vec<Vec<String>> = rows
                    .iter()
                    .map(|r| r.iter().map(|w| WORDS[*w].to_owned()).collect())
                    .collect();
                let refs: Vec<Vec<&str>> = owned
                    .iter()
                    .map(|r| r.iter().map(String::as_str).collect())
                    .collect();
                let rows: Vec<&[&str]> = refs.iter().map(Vec::as_slice).collect();
                b.table(&rows);
            }
            Line::Empty => {
                b.p("");
            }
        }
    }
    b.src()
}

fn plain(content: &[Inline]) -> String {
    content
        .iter()
        .map(|i| match i {
            Inline::Text { text, .. } => text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn src_text(blocks: &[SourceBlock], out: &mut String) {
    for b in blocks {
        match b {
            SourceBlock::Paragraph(p) => out.push_str(&plain(&p.content)),
            SourceBlock::Table(t) => {
                for r in &t.rows {
                    for c in &r.cells {
                        src_text(&c.content, out);
                    }
                }
            }
        }
    }
}

fn word(w: NumberWord) -> &'static str {
    match w {
        NumberWord::Razdel => "Раздел",
        NumberWord::Glava => "Глава",
        NumberWord::Statya => "Статья",
        NumberWord::Podrazdel => "Подраздел",
        NumberWord::Punkt => "Пункт",
    }
}

fn tree_text(doc: &rdk_model::Document) -> String {
    let mut out = String::new();
    doc.walk(&mut |ce, place| {
        if place.part != Part::Body {
            return;
        }
        if let Some(n) = &ce.number {
            if let Some(w) = n.word {
                out.push_str(word(w));
            }
            out.push_str(&n.text);
            match n.suffix {
                NumberSuffix::Dot => out.push('.'),
                NumberSuffix::Paren => out.push(')'),
                NumberSuffix::None => {}
            }
        }
        if let Some(h) = &ce.heading {
            out.push_str(&plain(h));
        }
        if ce.kind == CeKind::Paragraph {
            out.push_str(&plain(ce.content.as_deref().unwrap_or(&[])));
        }
    });
    out
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Построение не падает, дерево проходит `validate()`, текст СЕ + номера = текст исходника.
    #[test]
    fn text_is_preserved(lines in proptest::collection::vec(line(), 0..24)) {
        let src = source(&lines);
        let mut ids = SeqIds::starting_at(100);
        let built = build_tree(&src, &BuildOptions::default(), &mut ids)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let mut want = String::new();
        src_text(&src.blocks, &mut want);
        prop_assert_eq!(squash(&tree_text(&built.document)), squash(&want));
    }

    /// Результат не зависит от источника UUID, кроме самих идентификаторов (структура та же).
    #[test]
    fn structure_is_deterministic(lines in proptest::collection::vec(line(), 0..16)) {
        let src = source(&lines);
        let a = build_tree(&src, &BuildOptions::default(), &mut SeqIds::starting_at(100))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let b = build_tree(&src, &BuildOptions::default(), &mut SeqIds::starting_at(100_000))
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(rdk_parser::outline(&a.document), rdk_parser::outline(&b.document));
    }
}
