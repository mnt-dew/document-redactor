//! Диапазоны значений, схемы ссылок, вложения, `ceRef`, пустое наименование (замечания
//! ревью S1-05): `validate()` — единственный барьер при чтении .rdk (ADR-0007 п. 3.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use std::time::{Duration, Instant};

use common::{B, doc, number, rules};
use rdk_model::{
    AssetId, Ce, CeKind, Cell, Document, Inline, LineRule, LineSpacing, ParagraphProps, Rule,
    RunProps, VMerge, mm,
};

fn only(d: &Document, rule: Rule) {
    assert_eq!(rules(d), vec![rule]);
}

fn ok(d: &Document) {
    assert_eq!(d.validate(), Ok(()));
}

fn para_with(b: &mut B, props: ParagraphProps) -> Document {
    let mut p = b.p("x");
    p.props = props;
    doc(vec![p])
}

fn para_inline(b: &mut B, item: Inline) -> Document {
    doc(vec![Ce::paragraph(b.id(), vec![item])])
}

fn text_link(link: &str) -> Inline {
    Inline::Text {
        text: "x".to_owned(),
        marks: RunProps::default(),
        style: None,
        link: Some(link.to_owned()),
    }
}

fn image(asset: &str, w: i32, h: i32) -> Inline {
    Inline::Image {
        asset: AssetId::new(asset),
        width: w,
        height: h,
        alt: None,
    }
}

const MAX: i32 = rdk_model::validate::MAX_LENGTH;
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

// ---------- Пустое наименование ----------

#[test]
fn empty_heading_is_not_canonical() {
    let mut b = B::new();
    let pt = b.point("1");
    let mut s = b.section(Some("x"), vec![pt]);
    s.heading = Some(Vec::new());
    only(&doc(vec![s]), Rule::InlineNotCanonical);
    // Без потомков пустое наименование — то же, что его отсутствие.
    let mut s = b.section(Some("x"), Vec::new());
    s.heading = Some(Vec::new());
    assert_eq!(
        rules(&doc(vec![b.point("1"), s])),
        vec![Rule::EmptySection, Rule::InlineNotCanonical]
    );
    let mut a = b.appendix(Vec::new());
    a.heading = Some(Vec::new());
    assert!(rules(&doc(vec![b.point("1"), a])).contains(&Rule::EmptySection));
}

// ---------- Диапазоны ----------

#[test]
fn font_size_range() {
    let mut b = B::new();
    let mk = |b: &mut B, size: u16| {
        para_inline(
            b,
            Inline::Text {
                text: "x".to_owned(),
                marks: RunProps {
                    size: Some(size),
                    ..RunProps::default()
                },
                style: None,
                link: None,
            },
        )
    };
    ok(&mk(&mut b, 1));
    ok(&mk(&mut b, 3276));
    only(&mk(&mut b, 0), Rule::PropsOutOfRange);
    only(&mk(&mut b, 3277), Rule::PropsOutOfRange);
}

#[test]
fn paragraph_spacing_and_indents_range() {
    let mut b = B::new();
    let p = |f: fn(&mut ParagraphProps)| {
        let mut p = ParagraphProps::default();
        f(&mut p);
        p
    };

    ok(&para_with(&mut b, p(|p| p.space_before = Some(mm(6)))));
    ok(&para_with(&mut b, p(|p| p.first_line = Some(-mm(10)))));
    ok(&para_with(&mut b, p(|p| p.indent_left = Some(MAX))));
    for (name, bad) in [
        ("space_before<0", p(|p| p.space_before = Some(-1))),
        ("space_after<0", p(|p| p.space_after = Some(-1))),
        ("space_after>max", p(|p| p.space_after = Some(i32::MAX))),
        ("indent_left>max", p(|p| p.indent_left = Some(MAX + 1))),
        ("indent_right<-max", p(|p| p.indent_right = Some(-MAX - 1))),
        ("first_line min", p(|p| p.first_line = Some(i32::MIN))),
    ] {
        let d = para_with(&mut b, bad);
        assert_eq!(rules(&d), vec![Rule::PropsOutOfRange], "{name}");
    }
}

#[test]
fn line_spacing_range() {
    let mut b = B::new();
    let mk = |b: &mut B, rule, value| {
        para_with(
            b,
            ParagraphProps {
                line_spacing: Some(LineSpacing { rule, value }),
                ..ParagraphProps::default()
            },
        )
    };
    ok(&mk(&mut b, LineRule::Auto, 240));
    ok(&mk(&mut b, LineRule::Auto, 2400));
    ok(&mk(&mut b, LineRule::Exact, mm(5)));
    ok(&mk(&mut b, LineRule::AtLeast, 1));
    for (rule, v) in [
        (LineRule::Auto, 0),
        (LineRule::Auto, 2401),
        (LineRule::Auto, -240),
        (LineRule::Exact, 0),
        (LineRule::Exact, -1),
        (LineRule::AtLeast, i32::MAX),
    ] {
        only(&mk(&mut b, rule, v), Rule::PropsOutOfRange);
    }
}

#[test]
fn run_props_in_number_checked() {
    let mut b = B::new();
    let mut pt = b.point("1");
    pt.number.as_mut().unwrap().run_props = Some(RunProps {
        size: Some(0),
        ..RunProps::default()
    });
    only(&doc(vec![pt]), Rule::PropsOutOfRange);
}

#[test]
fn image_size_range() {
    let mut b = B::new();
    let a = format!("{HASH}.png");
    ok(&para_inline(&mut b, image(&a, mm(100), mm(50))));
    for (w, h) in [(0, 10), (10, 0), (-5, 10), (mm(3000), 10), (10, i32::MAX)] {
        only(&para_inline(&mut b, image(&a, w, h)), Rule::PropsOutOfRange);
    }
}

#[test]
fn column_width_range() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    t.children[0].width = Some(i32::MAX);
    only(&doc(vec![t]), Rule::PropsOutOfRange);
}

#[test]
fn page_setup_ranges() {
    let mut b = B::new();
    let mut d = doc(vec![b.p("x")]);
    d.sections[0].page.header_distance = -1;
    only(&d, Rule::PageInvalid);
    let mut d = doc(vec![b.p("x")]);
    d.sections[0].page.footer_distance = d.sections[0].page.height;
    only(&d, Rule::PageInvalid);
    let mut d = doc(vec![b.p("x")]);
    d.sections[0].page.width = i32::MAX;
    only(&d, Rule::PageInvalid);
    let mut d = doc(vec![b.p("x")]);
    d.sections[0].page.header_distance = mm(12);
    ok(&d);
}

// ---------- AssetId ----------

#[test]
fn asset_id_format() {
    let mut b = B::new();
    for good in [
        format!("{HASH}.png"),
        format!("{HASH}.jpeg"),
        format!("{HASH}.7z"),
    ] {
        ok(&para_inline(&mut b, image(&good, 100, 100)));
    }
    let upper = HASH.to_uppercase();
    for bad in [
        String::new(),
        HASH.to_owned(),
        format!("{HASH}."),
        format!("{HASH}.PNG"),
        format!("{HASH}.toolong"),
        format!("{upper}.png"),
        format!("{}.png", &HASH[1..]),
        format!("{HASH}a.png"),
        format!("../{HASH}.png"),
        format!("{HASH}.p/g"),
        format!("{HASH}.png.png"),
        format!("{}g.png", &HASH[1..]),
    ] {
        let d = para_inline(&mut b, image(&bad, 100, 100));
        assert_eq!(rules(&d), vec![Rule::AssetIdInvalid], "{bad}");
    }
}

// ---------- Символы, ссылки, ceRef ----------

#[test]
fn del_and_c1_forbidden() {
    let mut b = B::new();
    for bad in ["a\u{007F}", "a\u{0080}", "a\u{0085}", "a\u{009F}"] {
        only(&doc(vec![b.p(bad)]), Rule::TextInvalidChar);
    }
    ok(&doc(vec![b.p("a\u{00A0}б\u{00A1}")]));
}

#[test]
fn link_scheme_whitelist() {
    let mut b = B::new();
    for good in [
        "http://example.com",
        "https://example.com/a?b=1",
        "HTTPS://example.com",
        "mailto:a@example.com",
        "#bookmark",
    ] {
        ok(&para_inline(&mut b, text_link(good)));
    }
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
        "ftp://x",
        "example.com",
        "",
        "#",
        "http:",
        "//example.com",
    ] {
        let d = para_inline(&mut b, text_link(bad));
        assert!(rules(&d).contains(&Rule::LinkSchemeInvalid), "{bad}");
    }
}

#[test]
fn ce_ref_must_point_to_existing_non_footnote() {
    let mut b = B::new();
    let target = b.point("1");
    let tid = target.children[0].id;
    let mk = |b: &mut B, to| {
        let mut p = b.p("x");
        p.content = Some(vec![Inline::CeRef { id: to }]);
        p
    };
    let p = mk(&mut b, tid);
    ok(&doc(vec![target, p]));

    // Несуществующая.
    let target = b.point("1");
    let nid = b.id();
    let p = mk(&mut b, nid);
    only(&doc(vec![target, p]), Rule::CeRefUnknown);

    // Сноска — не СЕ для ссылки.
    let mut target = b.point("1");
    let note_id = b.id();
    target.children[0].content = Some(vec![Inline::FootnoteRef { id: note_id }]);
    let mut d = doc(vec![target, mk(&mut b, note_id)]);
    let np = b.p("Сноска.");
    d.footnotes
        .push(Ce::with_children(note_id, CeKind::Footnote, vec![np]));
    only(&d, Rule::CeRefUnknown);
}

// ---------- vMerge: линейная проверка ----------

#[test]
fn v_merge_check_is_linear() {
    const N: usize = 200_000;
    let mut b = B::new();
    let mut children = Vec::with_capacity(N + 2);
    for _ in 0..N {
        children.push(Ce::new(b.id(), CeKind::TableColumn));
    }
    for v in [VMerge::Restart, VMerge::Continue] {
        let cells = (0..N)
            .map(|_| Cell {
                grid_span: 1,
                v_merge: Some(v),
                content: Vec::new(),
            })
            .collect();
        children.push(b.row(cells));
    }
    let t = b.ce(CeKind::Table, children);
    let d = doc(vec![t]);
    let start = Instant::now();
    // Строки «continue» без таблицы-ячеек не нарушают другие правила (без ячеек СЕ нет).
    let r = d.validate();
    let spent = start.elapsed();
    assert_eq!(r, Ok(()));
    // Квадратичная проверка заняла бы минуты; порог с запасом на медленный debug.
    assert!(spent < Duration::from_secs(10), "validate: {spent:?}");
}

#[test]
fn number_helper_unused_guard() {
    // Номера строк таблицы допустимы (используются генератором свойств).
    let mut b = B::new();
    let mut t = b.table(1, 1);
    t.children[1].number = Some(number("1"));
    ok(&doc(vec![t]));
}
