//! Свойства `validate()` (S1-05): случайное корректное дерево проходит проверку,
//! после случайной порчи — нет.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::number;
use common::treegen::gen_doc;
use proptest::prelude::*;
use rdk_model::{Ce, CeId, CeKind, Document, HfId, Inline, LineRule, LineSpacing, RunProps};

/// СЕ основного дерева (без ячеек) по номеру в порядке обхода.
fn nth_mut(d: &mut Document, k: usize) -> &mut Ce {
    fn count(ces: &[Ce]) -> usize {
        ces.iter().map(|c| 1 + count(&c.children)).sum()
    }
    fn find(ces: &mut [Ce], mut k: usize) -> Result<&mut Ce, usize> {
        for c in ces {
            if k == 0 {
                return Ok(c);
            }
            k -= 1;
            let n = count(&c.children);
            if k < n {
                return find(&mut c.children, k);
            }
            k -= n;
        }
        Err(k)
    }
    let total = count(&d.body);
    find(&mut d.body, k % total).unwrap()
}

fn unreferenced_note() -> Ce {
    let p = Ce::paragraph(
        CeId::parse("00000000-0000-4000-8000-fffffffffffc").unwrap(),
        Vec::new(),
    );
    Ce::with_children(
        CeId::parse("00000000-0000-4000-8000-fffffffffffb").unwrap(),
        CeKind::Footnote,
        vec![p],
    )
}

/// Первая СЕ (абзац) в ячейке любой таблицы основного дерева.
fn first_cell_ce(ces: &mut [Ce]) -> Option<&mut Ce> {
    for c in ces {
        if let Some(cells) = &mut c.cells
            && let Some(p) = cells
                .iter_mut()
                .flat_map(|cell| cell.content.iter_mut())
                .next()
        {
            return Some(p);
        }
        if let Some(found) = first_cell_ce(&mut c.children) {
            return Some(found);
        }
    }
    None
}

/// Порча, которая всегда нарушает хотя бы один инвариант.
fn corrupt(d: &mut Document, how: u8, k: usize) {
    let other_id = d.body[0].id;
    let fresh = CeId::parse("00000000-0000-4000-8000-ffffffffffff").unwrap();
    let x = nth_mut(d, k);
    match how % 11 {
        // Повтор UUID.
        0 => {
            if x.id == other_id {
                x.children.push(Ce::paragraph(other_id, Vec::new()));
            } else {
                x.id = other_id;
            }
        }
        // Потомок у листа или `content` не у абзаца.
        1 => {
            if x.kind == CeKind::Paragraph {
                x.children.push(Ce::paragraph(fresh, Vec::new()));
            } else {
                x.content = Some(Vec::new());
            }
        }
        // Наименование не у раздела/приложения или ненормализованный текст.
        2 => {
            x.heading = Some(vec![Inline::text("и\u{0306}")]);
        }
        // Номер не на месте или пустой.
        3 => {
            let mut n = number("1");
            if matches!(
                x.kind,
                CeKind::Section
                    | CeKind::Point
                    | CeKind::Subpoint
                    | CeKind::Appendix
                    | CeKind::TableRow
            ) {
                n.text.clear();
            }
            x.number = Some(n);
        }
        // `cells` не у строки.
        4 => x.cells = Some(Vec::new()),
        // Сноска внутри дерева.
        5 => {
            let p = Ce::paragraph(fresh, Vec::new());
            let note = Ce::with_children(
                CeId::parse("00000000-0000-4000-8000-fffffffffffe").unwrap(),
                CeKind::Footnote,
                vec![p],
            );
            if x.kind == CeKind::Paragraph {
                x.children.push(note);
            } else {
                x.children.insert(0, note);
            }
        }
        // Ссылка с недопустимой схемой.
        6 => {
            let bad = Inline::Text {
                text: "x".to_owned(),
                marks: RunProps::default(),
                style: None,
                link: Some("javascript:alert(1)".to_owned()),
            };
            if x.kind == CeKind::Paragraph {
                x.content = Some(vec![bad]);
            } else {
                x.heading = Some(vec![bad]);
            }
        }
        // Порча в ячейке таблицы.
        7 => {
            if let Some(c) = first_cell_ce(&mut d.body) {
                c.content = Some(vec![Inline::text("и\u{0306}")]);
            } else {
                d.footnotes.push(unreferenced_note());
            }
        }
        // Порча в сноске.
        8 => {
            if let Some(p) = d.footnotes.first_mut().and_then(|f| f.children.first_mut()) {
                p.content = Some(vec![Inline::text("a\u{0007}")]);
            } else {
                d.footnotes.push(unreferenced_note());
            }
        }
        // Порча в колонтитуле или ссылка на отсутствующий колонтитул.
        9 => {
            if let Some(p) = d
                .headers_footers
                .values_mut()
                .next()
                .and_then(|h| h.blocks.first_mut())
            {
                p.content = Some(vec![Inline::FootnoteRef { id: fresh }]);
            } else {
                d.sections[0].headers.default = Some(HfId::new("нет такого"));
            }
        }
        // Значение вне диапазона.
        10 => {
            x.props.line_spacing = Some(LineSpacing {
                rule: LineRule::Auto,
                value: 0,
            });
        }
        // Сноска без ссылки.
        _ => {
            let p = Ce::paragraph(fresh, Vec::new());
            d.footnotes.push(Ce::with_children(
                CeId::parse("00000000-0000-4000-8000-fffffffffffd").unwrap(),
                CeKind::Footnote,
                vec![p],
            ));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn random_valid_tree_passes(seed in proptest::collection::vec(any::<u8>(), 0..400)) {
        let d = gen_doc(&seed);
        prop_assert_eq!(d.validate(), Ok(()));
    }

    #[test]
    fn json_roundtrip_keeps_valid_tree(seed in proptest::collection::vec(any::<u8>(), 0..400)) {
        let d = gen_doc(&seed);
        let json = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &d);
        prop_assert_eq!(back.validate(), Ok(()));
    }

    #[test]
    fn corrupted_tree_fails(
        seed in proptest::collection::vec(any::<u8>(), 0..400),
        how in any::<u8>(),
        k in any::<usize>(),
    ) {
        let mut d = gen_doc(&seed);
        corrupt(&mut d, how, k);
        prop_assert!(d.validate().is_err());
    }
}
