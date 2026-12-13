//! Проверки профиля оформления, карточки и ссылок на стили (S1-08, перенос из ревью S1-05
//! пп. 5 и 10): по одному нарушению на правило, положительные и отрицательные случаи.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, doc};
use rdk_model::{
    Ce, CeKind, DocKind, DocRef, DocumentCard, FieldKind, Inline, Invariant, Orientation,
    PartyExtract, Rule, RunProps, Style, StyleId, StyleKind, StyleProfile,
};

fn rules(r: Result<(), Vec<Invariant>>) -> Vec<Rule> {
    let mut v: Vec<Rule> = r
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.rule)
        .collect();
    v.sort();
    v.dedup();
    v
}

fn style(kind: StyleKind, based_on: Option<&str>) -> Style {
    Style {
        name: "Стиль".to_owned(),
        kind,
        based_on: based_on.map(StyleId::new),
        paragraph: Default::default(),
        run: RunProps::default(),
    }
}

// ---------- StyleProfile ----------

#[test]
fn default_profile_is_valid() {
    assert_eq!(StyleProfile::gost_default().validate(), Ok(()));
}

#[test]
fn profile_color_must_be_rrggbb() {
    for (c, ok) in [
        ("FF0000", true),
        ("ff0000", false),
        ("FF00", false),
        ("GG0000", false),
    ] {
        let mut p = StyleProfile::gost_default();
        p.run_defaults.color = Some(c.to_owned());
        let want = if ok { vec![] } else { vec![Rule::ColorInvalid] };
        assert_eq!(rules(p.validate()), want, "{c}");
    }
}

#[test]
fn profile_strings_nfc_and_chars() {
    let mut p = StyleProfile::gost_default();
    p.run_defaults.font = Some("и\u{306}".to_owned());
    assert_eq!(rules(p.validate()), vec![Rule::TextNotNfc]);

    let mut p = StyleProfile::gost_default();
    p.styles.get_mut(&StyleId::new("point")).unwrap().name = "При\u{7}каз".to_owned();
    assert_eq!(rules(p.validate()), vec![Rule::TextInvalidChar]);

    let mut p = StyleProfile::gost_default();
    p.paragraph_defaults.list_marker = Some("\u{0}".to_owned());
    assert_eq!(rules(p.validate()), vec![Rule::TextInvalidChar]);
}

#[test]
fn profile_based_on() {
    // Несуществующий.
    let mut p = StyleProfile::gost_default();
    p.styles
        .insert(StyleId::new("x"), style(StyleKind::Paragraph, Some("нет")));
    assert_eq!(rules(p.validate()), vec![Rule::BasedOnInvalid]);

    // Существующий того же вида.
    let mut p = StyleProfile::gost_default();
    p.styles.insert(
        StyleId::new("x"),
        style(StyleKind::Paragraph, Some("point")),
    );
    assert_eq!(p.validate(), Ok(()));

    // Другого вида.
    let mut p = StyleProfile::gost_default();
    p.styles.insert(
        StyleId::new("x"),
        style(StyleKind::Character, Some("point")),
    );
    assert_eq!(rules(p.validate()), vec![Rule::BasedOnInvalid]);

    // Цикл и самоссылка.
    let mut p = StyleProfile::gost_default();
    p.styles
        .insert(StyleId::new("a"), style(StyleKind::Paragraph, Some("b")));
    p.styles
        .insert(StyleId::new("b"), style(StyleKind::Paragraph, Some("a")));
    p.styles
        .insert(StyleId::new("c"), style(StyleKind::Paragraph, Some("c")));
    assert_eq!(rules(p.validate()), vec![Rule::BasedOnInvalid]);

    // Хвост, ведущий в цикл, тоже нарушение (не зависает).
    let mut p = StyleProfile::gost_default();
    p.styles
        .insert(StyleId::new("a"), style(StyleKind::Paragraph, Some("b")));
    p.styles
        .insert(StyleId::new("b"), style(StyleKind::Paragraph, Some("b")));
    assert_eq!(rules(p.validate()), vec![Rule::BasedOnInvalid]);
}

#[test]
fn character_style_has_no_paragraph_props() {
    let mut p = StyleProfile::gost_default();
    let mut s = style(StyleKind::Character, None);
    s.run.bold = Some(true);
    p.styles.insert(StyleId::new("strong"), s.clone());
    assert_eq!(p.validate(), Ok(()));
    s.paragraph.first_line = Some(0);
    p.styles.insert(StyleId::new("strong"), s);
    assert_eq!(rules(p.validate()), vec![Rule::CharStyleHasParagraphProps]);
}

#[test]
fn profile_page_and_orientation() {
    let mut p = StyleProfile::gost_default();
    p.page.orientation = Orientation::Landscape;
    assert_eq!(rules(p.validate()), vec![Rule::OrientationMismatch]);
    std::mem::swap(&mut p.page.width, &mut p.page.height);
    assert_eq!(p.validate(), Ok(()));
    p.page.width = 0;
    assert_eq!(rules(p.validate()), vec![Rule::PageInvalid]);
}

#[test]
fn profile_props_range() {
    let mut p = StyleProfile::gost_default();
    p.paragraph_defaults.indent_left = Some(i32::MAX);
    assert_eq!(rules(p.validate()), vec![Rule::PropsOutOfRange]);
}

// ---------- DocumentCard ----------

fn card() -> DocumentCard {
    let mut c = DocumentCard::new(DocKind::Dogovor, "Договор");
    c.date = Some("2026-01-15".to_owned());
    c
}

#[test]
fn card_ok() {
    assert_eq!(card().validate(), Ok(()));
    let mut c = card();
    c.date = Some("2024-02-29".to_owned());
    c.in_force_from = Some("2026-12-31".to_owned());
    c.valid_until = Some("9999-01-01".to_owned());
    assert_eq!(c.validate(), Ok(()));
}

#[test]
fn card_dates() {
    for bad in [
        "2026-02-30",
        "2023-02-29",
        "1900-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
        "2026-1-01",
        "26-01-01",
        "2026/01/01",
        "2026-01-011",
        "0000-01-01",
        "２０２６-01-01",
        "",
        "-026-01-01",
        "+026-01-01",
    ] {
        for field in 0..3 {
            let mut c = card();
            let slot = match field {
                0 => &mut c.date,
                1 => &mut c.in_force_from,
                _ => &mut c.valid_until,
            };
            *slot = Some(bad.to_owned());
            assert_eq!(rules(c.validate()), vec![Rule::DateInvalid], "{bad:?}");
        }
    }
    let mut c = card();
    c.date = Some("2000-02-29".to_owned());
    assert_eq!(c.validate(), Ok(()));
}

#[test]
fn card_strings() {
    let mut c = card();
    c.title = "и\u{306}".to_owned();
    assert_eq!(rules(c.validate()), vec![Rule::TextNotNfc]);

    let mut c = card();
    c.tags = vec!["ок".to_owned(), "пло\u{1}хо".to_owned()];
    assert_eq!(rules(c.validate()), vec![Rule::TextInvalidChar]);

    let mut c = card();
    c.parties = vec![PartyExtract {
        inn: Some("77\u{0}".to_owned()),
        ..PartyExtract::default()
    }];
    assert_eq!(rules(c.validate()), vec![Rule::TextInvalidChar]);

    let mut c = card();
    c.number = Some("\u{FFFF}".to_owned());
    assert_eq!(rules(c.validate()), vec![Rule::TextInvalidChar]);
}

#[test]
fn card_doc_refs() {
    let r = |id: &str| DocRef {
        doc_id: id.to_owned(),
        label: "ДС № 1".to_owned(),
    };
    let mut c = card();
    c.links.amends = vec![r("a1-b_2")];
    c.links.amended_by = vec![r("11111111-2222-4333-8444-555555555555")];
    assert_eq!(c.validate(), Ok(()));
    for bad in [
        "",
        "../x",
        "A1",
        "con",
        "nul",
        "aux",
        "prn",
        "com1",
        "lpt9",
        "com0",
        "a/b",
        "a.b",
        "a b",
        "ё",
        &"x".repeat(65),
    ] {
        let mut c = card();
        c.links.refers_to = vec![r(bad)];
        assert_eq!(rules(c.validate()), vec![Rule::DocRefInvalid], "{bad:?}");
    }
}

// ---------- Document: DocRef, Field.instruction, ориентация, ссылки на стили ----------

#[test]
fn changed_by_doc_id() {
    for (id, ok) in [("doc-1", true), ("", false), ("../x", false)] {
        let mut b = B::new();
        let mut p = b.p("Текст");
        p.changed_by = Some(DocRef {
            doc_id: id.to_owned(),
            label: "Приказ".to_owned(),
        });
        let d = doc(vec![p]);
        let want = if ok {
            vec![]
        } else {
            vec![Rule::DocRefInvalid]
        };
        assert_eq!(rules(d.validate()), want, "{id:?}");
    }
}

fn field_doc(kind: FieldKind, instruction: Option<&str>) -> rdk_model::Document {
    let mut b = B::new();
    let id = b.id();
    let p = Ce::paragraph(
        id,
        vec![Inline::Field {
            kind,
            instruction: instruction.map(str::to_owned),
            result: "1".to_owned(),
        }],
    );
    doc(vec![p])
}

#[test]
fn field_instruction_only_for_other() {
    assert_eq!(field_doc(FieldKind::Other, Some("DATE")).validate(), Ok(()));
    assert_eq!(field_doc(FieldKind::Other, None).validate(), Ok(()));
    assert_eq!(field_doc(FieldKind::Page, None).validate(), Ok(()));
    for kind in [FieldKind::Page, FieldKind::NumPages] {
        assert_eq!(
            rules(field_doc(kind, Some("PAGE")).validate()),
            vec![Rule::FieldInstructionMismatch]
        );
    }
}

#[test]
fn section_orientation_matches_size() {
    let mut b = B::new();
    let p = b.p("Текст");
    let mut d = doc(vec![p]);
    d.sections[0].page.orientation = Orientation::Landscape;
    assert_eq!(rules(d.validate()), vec![Rule::OrientationMismatch]);
    let page = &mut d.sections[0].page;
    std::mem::swap(&mut page.width, &mut page.height);
    assert_eq!(d.validate(), Ok(()));
    d.sections[0].page.orientation = Orientation::Portrait;
    assert_eq!(rules(d.validate()), vec![Rule::OrientationMismatch]);
}

#[test]
fn style_references() {
    let profile = StyleProfile::gost_default();
    let mut b = B::new();
    let mut p = b.p("Текст");
    p.style = Some(StyleId::new("point"));
    let d = doc(vec![p.clone()]);
    assert_eq!(d.validate_styles(&profile), Ok(()));

    // Нет стиля.
    let mut q = p.clone();
    q.style = Some(StyleId::new("нет"));
    assert_eq!(
        rules(doc(vec![q]).validate_styles(&profile)),
        vec![Rule::StyleUnknown]
    );

    // Стиль символа у СЕ.
    let mut with_char = profile.clone();
    with_char
        .styles
        .insert(StyleId::new("strong"), style(StyleKind::Character, None));
    let mut q = p.clone();
    q.style = Some(StyleId::new("strong"));
    assert_eq!(
        rules(doc(vec![q]).validate_styles(&with_char)),
        vec![Rule::StyleKindMismatch]
    );

    // Фрагмент текста: стиль символа — да, стиль абзаца — нет, неизвестный — нет.
    let text_with = |s: &str| {
        let mut b = B::new();
        let id = b.id();
        let p = Ce::paragraph(
            id,
            vec![Inline::Text {
                text: "т".to_owned(),
                marks: RunProps::default(),
                style: Some(StyleId::new(s)),
                link: None,
            }],
        );
        doc(vec![p])
    };
    assert_eq!(text_with("strong").validate_styles(&with_char), Ok(()));
    assert_eq!(
        rules(text_with("point").validate_styles(&with_char)),
        vec![Rule::StyleKindMismatch]
    );
    assert_eq!(
        rules(text_with("нет").validate_styles(&with_char)),
        vec![Rule::StyleUnknown]
    );
    // Заголовок СЕ тоже проверяется; тип СЕ не важен.
    let mut sec = b.section(Some("Раздел"), vec![]);
    sec.heading = Some(vec![Inline::Text {
        text: "Раздел".to_owned(),
        marks: RunProps::default(),
        style: Some(StyleId::new("point")),
        link: None,
    }]);
    assert_eq!(sec.kind, CeKind::Section);
    assert_eq!(
        rules(doc(vec![sec]).validate_styles(&with_char)),
        vec![Rule::StyleKindMismatch]
    );
}

#[test]
fn doc_id_similar_to_reserved_names_is_ok() {
    for id in ["console", "com10", "com", "lpt", "nul1", "x-con"] {
        let mut c = card();
        c.links.refers_to = vec![DocRef {
            doc_id: id.to_owned(),
            label: "л".to_owned(),
        }];
        assert_eq!(c.validate(), Ok(()), "{id}");
    }
}

#[test]
fn based_on_check_is_linear() {
    // Длинная цепочка и длинный цикл: проверка не квадратична (иначе враждебный styles.json
    // подвесит открытие файла).
    let n = 100_000usize;
    let mut p = StyleProfile::gost_default();
    for i in 0..n {
        let base = if i + 1 < n {
            format!("s{}", i + 1)
        } else {
            "normal".to_owned()
        };
        p.styles.insert(
            StyleId::new(format!("s{i}")),
            style(StyleKind::Paragraph, Some(&base)),
        );
    }
    let t = std::time::Instant::now();
    assert_eq!(p.validate(), Ok(()));
    // Замыкаем цепочку в цикл.
    p.styles.insert(
        StyleId::new(format!("s{}", n - 1)),
        style(StyleKind::Paragraph, Some("s0")),
    );
    assert_eq!(rules(p.validate()), vec![Rule::BasedOnInvalid]);
    assert!(
        t.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        t.elapsed()
    );
}
