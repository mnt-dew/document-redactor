//! Инварианты дерева СЕ (ADR-0006, таблица инвариантов): по одному нарушению на правило,
//! положительные и отрицательные случаи (S1-05).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, bold, doc, number, rules, sections_from_first_leaf};
use rdk_model::{
    CeKind, CeStatus, DocRef, Document, HeaderFooter, HfId, HfRefs, Inline, InsertStyle,
    NumberFormat, PageSetup, Rule, RunProps, SectionSetup, VMerge,
};

fn ok(d: &Document) {
    assert_eq!(d.validate(), Ok(()), "ожидался корректный документ");
}

fn only(d: &Document, rule: Rule) {
    assert_eq!(rules(d), vec![rule]);
}

// ---------- Пример ADR-0006: договор из трёх пунктов со сноской ----------

#[test]
fn adr_example_is_valid_and_roundtrips() {
    let mut b = B::new();
    let title = {
        let p = b.p("ДОГОВОР купли-продажи");
        b.ce(CeKind::Title, vec![p])
    };
    let p1 = {
        let id = b.id();
        let mut pt = b.ce(
            CeKind::Point,
            vec![rdk_model::Ce::paragraph(
                id,
                vec![
                    Inline::text("Продавец передаёт, а Покупатель принимает "),
                    bold("Объект"),
                    Inline::text("."),
                ],
            )],
        );
        pt.number = Some(number("1"));
        pt
    };
    let mut p2 = b.point("2");
    p2.status = CeStatus::Repealed;
    p2.changed_by = Some(DocRef {
        doc_id: "ds-1".to_owned(),
        label: "Дополнительное соглашение № 1".to_owned(),
    });
    let note_id = b.id();
    let mut p3 = b.point("3");
    p3.children[0].content = Some(vec![
        Inline::text("Цена Объекта указана в сноске"),
        Inline::FootnoteRef { id: note_id },
        Inline::text("."),
    ]);
    let note = {
        let p = b.p("Без НДС.");
        rdk_model::Ce::with_children(note_id, CeKind::Footnote, vec![p])
    };
    let mut d = doc(vec![title, p1, p2, p3]);
    d.footnotes.push(note);
    ok(&d);

    let json = serde_json::to_string(&d).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(back, d);
    assert_eq!(serde_json::to_string(&back).unwrap(), json);
}

#[test]
fn empty_document_is_valid() {
    ok(&Document::new());
}

// ---------- Зоны корня ----------

#[test]
fn zones_full_order_is_valid() {
    let mut b = B::new();
    let body = vec![
        {
            let p = b.p("ДОГОВОР");
            b.ce(CeKind::Title, vec![p])
        },
        {
            let t = b.table(2, 1);
            b.ce(CeKind::Header, vec![t])
        },
        {
            let p = b.p("Стороны заключили настоящий договор:");
            b.ce(CeKind::Preamble, vec![p])
        },
        {
            let pt = b.point("1.1");
            b.section(Some("Предмет"), vec![pt])
        },
        b.point("2"),
        b.p("Абзац основной части."),
        b.table(1, 1),
        {
            let p = b.p("Не распознано.");
            b.ce(CeKind::Other, vec![p])
        },
        {
            let t = b.table(2, 2);
            b.ce(CeKind::Signatures, vec![t])
        },
        {
            let pt = b.point("1");
            b.appendix(vec![pt])
        },
        // `other` в зоне завершения — лист ознакомления.
        {
            let p = b.p("Лист ознакомления.");
            b.ce(CeKind::Other, vec![p])
        },
        {
            let pt = b.point("1");
            b.appendix(vec![pt])
        },
    ];
    ok(&doc(body));
}

#[test]
fn zones_header_before_title() {
    let mut b = B::new();
    let h = {
        let p = b.p("г. Москва");
        b.ce(CeKind::Header, vec![p])
    };
    let t = {
        let p = b.p("ДОГОВОР");
        b.ce(CeKind::Title, vec![p])
    };
    only(&doc(vec![h, t]), Rule::ZoneOrder);
}

#[test]
fn zones_main_after_closing() {
    let mut b = B::new();
    let s = {
        let p = b.p("Подписи");
        b.ce(CeKind::Signatures, vec![p])
    };
    let pt = b.point("1");
    only(&doc(vec![s, pt]), Rule::ZoneOrder);

    // Основная часть после приложения — тоже нарушение.
    let a = {
        let pt = b.point("1");
        b.appendix(vec![pt])
    };
    let p = b.p("Абзац.");
    only(&doc(vec![a, p]), Rule::ZoneOrder);
}

#[test]
fn zones_duplicates() {
    let mut b = B::new();
    for kind in [
        CeKind::Title,
        CeKind::Header,
        CeKind::Preamble,
        CeKind::Signatures,
    ] {
        let x = {
            let p = b.p("x");
            b.ce(kind, vec![p])
        };
        let y = {
            let p = b.p("y");
            b.ce(kind, vec![p])
        };
        only(&doc(vec![x, y]), Rule::ZoneDuplicate);
    }
}

#[test]
fn zones_kind_not_allowed_at_root() {
    let mut b = B::new();
    for kind in [
        CeKind::Subpoint,
        CeKind::Footnote,
        CeKind::TableRow,
        CeKind::TableColumn,
    ] {
        let p = b.p("x");
        let mut ce = b.ce(kind, vec![p]);
        if kind == CeKind::Subpoint {
            ce.number = Some(number("а"));
        }
        let mut d = doc(vec![b.point("1"), ce]);
        if matches!(kind, CeKind::TableRow | CeKind::TableColumn) {
            // У строк и граф нет потомков — оставляем только нарушение места.
            d.body[1].children.clear();
            if kind == CeKind::TableRow {
                d.body[1].cells = Some(Vec::new());
            }
        }
        only(&d, Rule::ChildNotAllowed);
    }
}

#[test]
fn other_in_main_part_between_points() {
    let mut b = B::new();
    let o = {
        let p = b.p("?");
        b.ce(CeKind::Other, vec![p])
    };
    ok(&doc(vec![b.point("1"), o, b.point("2")]));
}

// ---------- Приложения ----------

#[test]
fn appendix_zones_and_nesting_up_to_three() {
    let mut b = B::new();
    let inner3 = {
        let pt = b.point("1");
        b.appendix(vec![pt])
    };
    let inner2 = {
        let t = {
            let p = b.p("ПОЛОЖЕНИЕ");
            b.ce(CeKind::Title, vec![p])
        };
        let pr = {
            let p = b.p("Преамбула приложения.");
            b.ce(CeKind::Preamble, vec![p])
        };
        let pt = b.point("1");
        let s = {
            let p = b.p("Подписи");
            b.ce(CeKind::Signatures, vec![p])
        };
        b.appendix(vec![t, pr, pt, s, inner3])
    };
    let top = {
        let pt = b.point("1");
        b.appendix(vec![pt, inner2])
    };
    ok(&doc(vec![b.point("1"), top]));
}

#[test]
fn appendix_too_deep() {
    let mut b = B::new();
    let mut a = {
        let pt = b.point("1");
        b.appendix(vec![pt])
    };
    for _ in 0..3 {
        a = b.appendix(vec![a]);
    }
    only(&doc(vec![b.point("1"), a]), Rule::AppendixTooDeep);
}

#[test]
fn appendix_zone_order_inside() {
    let mut b = B::new();
    let s = {
        let p = b.p("Подписи");
        b.ce(CeKind::Signatures, vec![p])
    };
    let pt = b.point("1");
    let a = b.appendix(vec![s, pt]);
    only(&doc(vec![b.point("1"), a]), Rule::ZoneOrder);
}

#[test]
fn appendix_heading_only_and_empty() {
    let mut b = B::new();
    let a = b.appendix(Vec::new());
    ok(&doc(vec![b.point("1"), a]));
    let mut a = b.appendix(Vec::new());
    a.heading = None;
    only(&doc(vec![b.point("1"), a]), Rule::EmptySection);
}

// ---------- Разделы ----------

#[test]
fn section_heading_only_is_valid() {
    let mut b = B::new();
    let s = b.section(Some("Раздел без пунктов"), Vec::new());
    ok(&doc(vec![s, b.point("1")]));
}

#[test]
fn section_without_heading_and_children() {
    let mut b = B::new();
    let s = b.section(None, Vec::new());
    only(&doc(vec![b.point("1"), s]), Rule::EmptySection);
    // Без наименования, но с потомками — допустимо.
    let pt = b.point("1");
    let s = b.section(None, vec![pt]);
    ok(&doc(vec![s]));
}

#[test]
fn section_nesting_up_to_four() {
    let mut b = B::new();
    let mut s = {
        let pt = b.point("1.1.1.1.1");
        b.section(Some("4"), vec![pt])
    };
    for _ in 0..3 {
        s = b.section(Some("n"), vec![s]);
    }
    ok(&doc(vec![s.clone()]));
    let s5 = b.section(Some("5"), vec![s]);
    only(&doc(vec![s5]), Rule::SectionTooDeep);
}

#[test]
fn section_children_kinds() {
    let mut b = B::new();
    let sp = b.subpoint("а", Vec::new());
    let s = b.section(Some("Раздел"), vec![sp]);
    only(&doc(vec![s]), Rule::ChildNotAllowed);

    let a = {
        let pt = b.point("1");
        b.appendix(vec![pt])
    };
    let s = b.section(Some("Раздел"), vec![a]);
    only(&doc(vec![s]), Rule::ChildNotAllowed);

    let o = {
        let p = b.p("?");
        b.ce(CeKind::Other, vec![p])
    };
    let t = b.table(1, 1);
    let p = b.p("абзац");
    let pt = b.point("1.1");
    let s = b.section(Some("Раздел"), vec![p, pt, t, o]);
    ok(&doc(vec![s]));
}

// ---------- Пункты и подпункты ----------

#[test]
fn point_first_child_must_be_paragraph() {
    let mut b = B::new();
    let sp = b.subpoint("а", Vec::new());
    let p = b.p("после подпункта");
    let mut pt = b.ce(CeKind::Point, vec![sp, p]);
    pt.number = Some(number("1"));
    only(&doc(vec![pt]), Rule::FirstChildNotParagraph);
}

#[test]
fn point_without_children() {
    let mut b = B::new();
    let mut pt = b.ce(CeKind::Point, Vec::new());
    pt.number = Some(number("1"));
    let mut d = doc(vec![pt, b.point("2")]);
    sections_from_first_leaf(&mut d);
    only(&d, Rule::ChildrenMissing);
}

#[test]
fn point_with_subpoints_tables_other() {
    let mut b = B::new();
    let mut pt = b.point("1");
    let sp1 = b.subpoint("а", Vec::new());
    let sp2 = b.subpoint("б", Vec::new());
    let p = b.p("абзац после подпунктов");
    let t = b.table(2, 2);
    let o = {
        let p = b.p("?");
        b.ce(CeKind::Other, vec![p])
    };
    pt.children.extend([sp1, sp2, p, t, o]);
    ok(&doc(vec![pt]));

    let mut pt = b.point("2");
    let s = b.section(Some("x"), Vec::new());
    pt.children.push(s);
    only(&doc(vec![pt]), Rule::ChildNotAllowed);
}

#[test]
fn subpoint_nesting_up_to_four() {
    let mut b = B::new();
    let mut sp = b.subpoint("а", Vec::new());
    for _ in 0..3 {
        sp = b.subpoint("а", vec![sp]);
    }
    let mut pt = b.point("1");
    pt.children.push(sp.clone());
    ok(&doc(vec![pt]));

    let sp5 = b.subpoint("а", vec![sp]);
    let mut pt = b.point("1");
    pt.children.push(sp5);
    only(&doc(vec![pt]), Rule::SubpointTooDeep);
}

#[test]
fn subpoint_first_child_must_be_paragraph() {
    let mut b = B::new();
    let inner = b.subpoint("1)", Vec::new());
    let mut sp = b.ce(CeKind::Subpoint, vec![inner]);
    sp.number = Some(number("а"));
    let mut pt = b.point("1");
    pt.children.push(sp);
    only(&doc(vec![pt]), Rule::FirstChildNotParagraph);
}

// ---------- Заголовок, шапка, преамбула, подписи, `other` ----------

#[test]
fn title_and_preamble_paragraphs_only() {
    let mut b = B::new();
    for kind in [CeKind::Title, CeKind::Preamble] {
        let t = b.table(1, 1);
        let ce = b.ce(kind, vec![t]);
        only(&doc(vec![ce, b.point("1")]), Rule::ChildNotAllowed);
        let ce = b.ce(kind, Vec::new());
        only(&doc(vec![ce, b.point("1")]), Rule::ChildrenMissing);
    }
}

#[test]
fn header_signatures_other_need_paragraph_or_table() {
    let mut b = B::new();
    for kind in [CeKind::Header, CeKind::Signatures, CeKind::Other] {
        let p = b.p("x");
        let t = b.table(2, 1);
        let ce = b.ce(kind, vec![p, t]);
        let d = if kind == CeKind::Header {
            doc(vec![ce, b.point("1")])
        } else {
            doc(vec![b.point("1"), ce])
        };
        ok(&d);
        let ce = b.ce(kind, Vec::new());
        let d = if kind == CeKind::Header {
            doc(vec![ce, b.point("1")])
        } else {
            doc(vec![b.point("1"), ce])
        };
        only(&d, Rule::ChildrenMissing);
        let pt = b.point("1");
        let ce = b.ce(kind, vec![pt]);
        let d = if kind == CeKind::Header {
            doc(vec![ce, b.point("1")])
        } else {
            doc(vec![b.point("1"), ce])
        };
        only(&d, Rule::ChildNotAllowed);
    }
}

// ---------- Абзац и поля по виду ----------

#[test]
fn paragraph_is_leaf_with_content() {
    let mut b = B::new();
    let mut p = b.p("абзац");
    let child = b.p("вложенный");
    p.children.push(child);
    only(&doc(vec![p]), Rule::LeafHasChildren);

    let mut p = b.p("абзац");
    p.content = None;
    let mut d = doc(vec![p]);
    d.body.insert(0, b.p("первый"));
    sections_from_first_leaf(&mut d);
    only(&d, Rule::ContentMismatch);

    // Пустой абзац допустим.
    ok(&doc(vec![b.p("")]));

    let mut pt = b.point("1");
    pt.content = Some(Vec::new());
    only(&doc(vec![pt]), Rule::ContentMismatch);
}

#[test]
fn number_allowed_kinds() {
    let mut b = B::new();
    let mut p = b.p("абзац");
    p.number = Some(number("1"));
    only(&doc(vec![p]), Rule::NumberNotAllowed);

    let s = {
        let pt = b.point("1.1");
        let mut s = b.section(Some("Предмет"), vec![pt]);
        s.number = Some(number("1"));
        s
    };
    let mut t = b.table(1, 2);
    t.children[1].number = Some(number("1"));
    let a = {
        let pt = b.point("1");
        let mut a = b.appendix(vec![pt]);
        a.number = Some(number("2"));
        a
    };
    ok(&doc(vec![s, t, a]));
}

#[test]
fn number_text_and_insert_style() {
    let mut b = B::new();
    let mut pt = b.point("1");
    pt.number.as_mut().unwrap().text = String::new();
    only(&doc(vec![pt]), Rule::NumberEmpty);

    let mut pt = b.point("1");
    pt.number.as_mut().unwrap().insert_style = Some(InsertStyle::Brackets);
    only(&doc(vec![pt]), Rule::InsertStyleWithoutInsert);

    let mut pt = b.point("5(1)");
    let n = pt.number.as_mut().unwrap();
    n.insert_style = Some(InsertStyle::Superscript);
    n.run_props = Some(RunProps {
        bold: Some(true),
        ..RunProps::default()
    });
    ok(&doc(vec![pt]));
}

#[test]
fn heading_allowed_kinds() {
    let mut b = B::new();
    let mut pt = b.point("1");
    pt.heading = Some(vec![Inline::text("Наименование")]);
    only(&doc(vec![pt]), Rule::HeadingNotAllowed);
}

#[test]
fn repealed_keeps_text() {
    let mut b = B::new();
    let mut pt = b.point("1");
    pt.status = CeStatus::Repealed;
    let mut s = b.section(Some("Раздел"), Vec::new());
    s.status = CeStatus::Excluded;
    ok(&doc(vec![pt, s]));
}

// ---------- Таблицы ----------

#[test]
fn table_valid_with_spans_and_merges() {
    let mut b = B::new();
    let mut t = b.table(3, 0);
    let r1 = {
        let c = vec![b.cell(2, None), b.cell(1, Some(VMerge::Restart))];
        b.row(c)
    };
    let r2 = {
        let c = vec![
            b.cell(1, None),
            b.cell(1, None),
            b.cell(1, Some(VMerge::Continue)),
        ];
        b.row(c)
    };
    let r3 = {
        let c = vec![b.cell(2, None), b.cell(1, Some(VMerge::Continue))];
        b.row(c)
    };
    t.children.extend([r1, r2, r3]);
    ok(&doc(vec![t]));
}

#[test]
fn table_columns_before_rows() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    let col = t.children.remove(0);
    t.children.push(col);
    only(&doc(vec![t]), Rule::TableOrder);
}

#[test]
fn table_needs_columns_and_rows() {
    let mut b = B::new();
    let t = b.table(2, 0);
    only(&doc(vec![t]), Rule::ChildrenMissing);
}

#[test]
fn table_children_kinds() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    let p = b.p("x");
    t.children.push(p);
    only(&doc(vec![t]), Rule::ChildNotAllowed);
}

#[test]
fn table_grid_span_sum() {
    let mut b = B::new();
    let mut t = b.table(2, 1);
    t.children[2].cells.as_mut().unwrap()[0].grid_span = 2;
    only(&doc(vec![t]), Rule::GridSpanMismatch);

    let mut t = b.table(2, 1);
    let cells = t.children[2].cells.as_mut().unwrap();
    cells[0].grid_span = 0;
    cells[1].grid_span = 2;
    only(&doc(vec![t]), Rule::GridSpanMismatch);
}

#[test]
fn table_v_merge_continue_needs_start_of_same_width() {
    let mut b = B::new();
    // Продолжение в первой строке.
    let mut t = b.table(1, 1);
    t.children[1].cells.as_mut().unwrap()[0].v_merge = Some(VMerge::Continue);
    only(&doc(vec![t]), Rule::VMergeOrphan);

    // Над продолжением ячейка без объединения.
    let mut t = b.table(2, 2);
    t.children[3].cells.as_mut().unwrap()[1].v_merge = Some(VMerge::Continue);
    only(&doc(vec![t]), Rule::VMergeOrphan);

    // Над продолжением начало другой ширины.
    let mut t = b.table(2, 0);
    let r1 = {
        let c = vec![b.cell(2, Some(VMerge::Restart))];
        b.row(c)
    };
    let r2 = {
        let c = vec![b.cell(1, Some(VMerge::Continue)), b.cell(1, None)];
        b.row(c)
    };
    t.children.extend([r1, r2]);
    only(&doc(vec![t]), Rule::VMergeOrphan);
}

#[test]
fn table_nesting_up_to_four() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    for _ in 0..3 {
        let mut outer = b.table(1, 1);
        outer.children[1].cells.as_mut().unwrap()[0].content.push(t);
        t = outer;
    }
    ok(&doc(vec![t.clone()]));
    let mut outer = b.table(1, 1);
    outer.children[1].cells.as_mut().unwrap()[0].content.push(t);
    only(&doc(vec![outer]), Rule::TableTooDeep);
}

#[test]
fn cell_content_paragraph_or_table() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    let pt = b.point("1");
    t.children[1].cells.as_mut().unwrap()[0].content.push(pt);
    only(&doc(vec![t]), Rule::CellContentNotAllowed);
}

#[test]
fn cells_only_on_rows() {
    let mut b = B::new();
    let mut p = b.p("x");
    p.cells = Some(Vec::new());
    only(&doc(vec![p]), Rule::CellsMismatch);

    let mut t = b.table(1, 1);
    t.children[1].cells = None;
    only(&doc(vec![t]), Rule::CellsMismatch);
}

#[test]
fn width_only_on_columns() {
    let mut b = B::new();
    let mut p = b.p("x");
    p.width = Some(100);
    only(&doc(vec![p]), Rule::WidthMismatch);

    let mut t = b.table(1, 1);
    t.children[0].width = Some(0);
    only(&doc(vec![t]), Rule::WidthMismatch);

    let mut t = b.table(1, 1);
    t.children[0].width = None;
    ok(&doc(vec![t]));
}

#[test]
fn row_and_column_are_leaves() {
    let mut b = B::new();
    let mut t = b.table(1, 1);
    let p = b.p("x");
    t.children[0].children.push(p);
    only(&doc(vec![t]), Rule::LeafHasChildren);
}

// ---------- Сноски ----------

fn with_footnote(b: &mut B, refs: usize) -> Document {
    let note_id = b.id();
    let mut pt = b.point("1");
    let mut content = vec![Inline::text("Текст")];
    for _ in 0..refs {
        content.push(Inline::FootnoteRef { id: note_id });
    }
    pt.children[0].content = Some(content);
    let p = b.p("Сноска.");
    let mut d = doc(vec![pt]);
    d.footnotes.push(rdk_model::Ce::with_children(
        note_id,
        CeKind::Footnote,
        vec![p],
    ));
    d
}

#[test]
fn footnote_exactly_one_ref() {
    let mut b = B::new();
    ok(&with_footnote(&mut b, 1));
    only(&with_footnote(&mut b, 0), Rule::FootnoteRefCount);
    only(&with_footnote(&mut b, 2), Rule::FootnoteRefCount);
}

#[test]
fn footnote_ref_in_cell_and_heading_counts() {
    let mut b = B::new();
    let note_id = b.id();
    let mut t = b.table(1, 1);
    t.children[1].cells.as_mut().unwrap()[0].content[0].content =
        Some(vec![Inline::text("x"), Inline::FootnoteRef { id: note_id }]);
    let p = b.p("Сноска.");
    let mut d = doc(vec![t]);
    d.footnotes.push(rdk_model::Ce::with_children(
        note_id,
        CeKind::Footnote,
        vec![p],
    ));
    ok(&d);
}

#[test]
fn footnote_ref_unknown() {
    let mut b = B::new();
    let ghost = b.id();
    let mut pt = b.point("1");
    pt.children[0].content = Some(vec![Inline::FootnoteRef { id: ghost }]);
    only(&doc(vec![pt]), Rule::FootnoteRefUnknown);
}

#[test]
fn footnote_ref_misplaced() {
    let mut b = B::new();
    let mut d = with_footnote(&mut b, 1);
    let note_id = d.footnotes[0].id;
    // Вторая ссылка — из самой сноски.
    d.footnotes[0].children[0].content = Some(vec![Inline::FootnoteRef { id: note_id }]);
    only(&d, Rule::FootnoteRefMisplaced);
}

#[test]
fn footnote_children_and_kind() {
    let mut b = B::new();
    let mut d = with_footnote(&mut b, 1);
    let t = b.table(1, 1);
    d.footnotes[0].children.push(t);
    only(&d, Rule::ChildNotAllowed);

    let mut d = with_footnote(&mut b, 1);
    d.footnotes[0].kind = CeKind::Other;
    only(&d, Rule::ChildNotAllowed);

    let mut d = with_footnote(&mut b, 1);
    d.footnotes[0].children.clear();
    only(&d, Rule::ChildrenMissing);
}

// ---------- UUID ----------

#[test]
fn duplicate_ids_anywhere() {
    let mut b = B::new();
    let pt = b.point("1");
    let mut p = b.p("x");
    p.id = pt.id;
    only(&doc(vec![pt, p]), Rule::DuplicateId);

    // Повтор между ячейкой и сноской.
    let mut d = with_footnote(&mut b, 1);
    let t = b.table(1, 1);
    let cell_par = t.children[1].cells.as_ref().unwrap()[0].content[0].id;
    d.body.push(t);
    d.footnotes[0].children[0].id = cell_par;
    only(&d, Rule::DuplicateId);

    // Повтор между колонтитулом и телом.
    let mut d = doc(vec![b.point("1")]);
    let mut hp = b.p("стр.");
    hp.id = d.body[0].id;
    d.headers_footers
        .insert(HfId::new("h1"), HeaderFooter { blocks: vec![hp] });
    only(&d, Rule::DuplicateId);
}

// ---------- Текст: NFC и символы XML 1.0 ----------

#[test]
fn text_nfc() {
    let mut b = B::new();
    ok(&doc(vec![b.p("й")]));
    only(&doc(vec![b.p("и\u{0306}")]), Rule::TextNotNfc);
    let mut s = b.section(None, Vec::new());
    s.heading = Some(vec![Inline::text("Разде\u{0306}л")]);
    only(&doc(vec![b.point("1"), s]), Rule::TextNotNfc);
}

#[test]
fn text_xml_chars() {
    let mut b = B::new();
    // NBSP, мягкий перенос, «№», кавычки, тире сохраняются.
    ok(&doc(vec![b.p("№\u{00A0}1 «а» – б\u{00AD}в")]));
    for bad in ["a\u{0007}b", "a\tb", "a\nb", "a\u{FFFE}", "a\u{FFFF}"] {
        only(&doc(vec![b.p(bad)]), Rule::TextInvalidChar);
    }
    let mut pt = b.point("1");
    pt.number.as_mut().unwrap().text = "1\u{0001}".to_owned();
    only(&doc(vec![pt]), Rule::TextInvalidChar);
}

#[test]
fn inline_canonical_form() {
    let mut b = B::new();
    let mut p = b.p("x");
    p.content = Some(vec![Inline::text("а"), Inline::text("б")]);
    only(&doc(vec![p]), Rule::InlineNotCanonical);

    let mut p = b.p("x");
    p.content = Some(vec![Inline::text("")]);
    only(&doc(vec![p]), Rule::InlineNotCanonical);

    let mut p = b.p("x");
    p.content = Some(vec![
        Inline::text("а"),
        bold("б"),
        Inline::text("в"),
        Inline::Tab,
        Inline::text("г"),
    ]);
    ok(&doc(vec![p]));
}

#[test]
fn color_format() {
    let mut b = B::new();
    let mk = |b: &mut B, c: &str| {
        let mut p = b.p("x");
        p.content = Some(vec![Inline::Text {
            text: "x".to_owned(),
            marks: RunProps {
                color: Some(c.to_owned()),
                ..RunProps::default()
            },
            style: None,
            link: None,
        }]);
        doc(vec![p])
    };
    ok(&mk(&mut b, "FF00A0"));
    only(&mk(&mut b, "red"), Rule::ColorInvalid);
    only(&mk(&mut b, "ff00a0"), Rule::ColorInvalid);
}

// ---------- Разделы документа (SectionSetup) ----------

fn setup(at: rdk_model::CeId) -> SectionSetup {
    SectionSetup {
        starts_at: at,
        page: PageSetup::gost_a4(),
        title_page: false,
        headers: HfRefs::default(),
        footers: HfRefs::default(),
    }
}

#[test]
fn sections_missing() {
    let mut b = B::new();
    let mut d = doc(vec![b.point("1")]);
    d.sections.clear();
    only(&d, Rule::SectionsMissing);
}

#[test]
fn sections_in_traversal_order() {
    let mut b = B::new();
    let t = b.table(1, 1);
    let d0 = doc(vec![b.point("1"), b.point("2"), t]);
    let leaves: Vec<_> = d0.section_leaves().iter().map(|c| c.id).collect();
    assert_eq!(leaves.len(), 3);

    let mut d = d0.clone();
    d.sections.push(setup(leaves[2]));
    ok(&d);

    // Первый раздел — не с первой листовой СЕ.
    let mut d = d0.clone();
    d.sections = vec![setup(leaves[1])];
    only(&d, Rule::SectionStartInvalid);

    // Не по порядку.
    let mut d = d0.clone();
    d.sections = vec![setup(leaves[0]), setup(leaves[2]), setup(leaves[1])];
    only(&d, Rule::SectionStartInvalid);

    // Не листовая СЕ (пункт).
    let mut d = d0.clone();
    d.sections.push(setup(d0.body[1].id));
    only(&d, Rule::SectionStartInvalid);

    // Абзац в ячейке.
    let mut d = d0.clone();
    let in_cell = d0.body[2].children[1].cells.as_ref().unwrap()[0].content[0].id;
    d.sections.push(setup(in_cell));
    only(&d, Rule::SectionStartInvalid);
}

#[test]
fn sections_not_in_footnote() {
    let mut b = B::new();
    let mut d = with_footnote(&mut b, 1);
    let note_par = d.footnotes[0].children[0].id;
    d.sections.push(setup(note_par));
    only(&d, Rule::SectionStartInvalid);
}

#[test]
fn sections_page_and_headers() {
    let mut b = B::new();
    let mut d = doc(vec![b.point("1")]);
    d.sections[0].page.margins.left = d.sections[0].page.width;
    only(&d, Rule::PageInvalid);

    let mut d = doc(vec![b.point("1")]);
    d.sections[0].headers.default = Some(HfId::new("h1"));
    only(&d, Rule::HeaderFooterMissing);
    let p = b.p("стр.");
    d.headers_footers
        .insert(HfId::new("h1"), HeaderFooter { blocks: vec![p] });
    d.sections[0].footers.first = Some(HfId::new("h1"));
    d.sections[0].title_page = true;
    ok(&d);

    // В колонтитуле — только абзацы и таблицы.
    let pt = b.point("1");
    d.headers_footers
        .insert(HfId::new("h2"), HeaderFooter { blocks: vec![pt] });
    only(&d, Rule::ChildNotAllowed);
}

#[test]
fn errors_do_not_contain_text() {
    // NFR-5: сообщение содержит только правило и UUID.
    let mut b = B::new();
    let d = doc(vec![b.p("Секретный\u{0007}текст")]);
    let errs = d.validate().unwrap_err();
    for e in errs {
        let s = e.to_string();
        assert!(!s.contains("Секретный"), "{s}");
    }
}

#[test]
fn strict_json_rejects_unknown_fields() {
    let mut b = B::new();
    let d = doc(vec![b.point("1")]);
    let mut v: serde_json::Value = serde_json::to_value(&d).unwrap();
    v["body"][0]["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<Document>(v).is_err());
    let mut v: serde_json::Value = serde_json::to_value(&d).unwrap();
    v["sections"][0]["page"]["dpi"] = serde_json::json!(96);
    assert!(serde_json::from_value::<Document>(v).is_err());
}

#[test]
fn walk_visits_all_including_cells() {
    let mut b = B::new();
    let mut d = with_footnote(&mut b, 1);
    let t = b.table(2, 2);
    d.body.push(t);
    let p = b.p("стр.");
    d.headers_footers
        .insert(HfId::new("h1"), HeaderFooter { blocks: vec![p] });
    let mut n = 0;
    d.walk(&mut |_, _| n += 1);
    // пункт + абзац; таблица + 2 графы + 2 строки + 4 абзаца ячеек; сноска + абзац; колонтитул.
    assert_eq!(n, 2 + 9 + 2 + 1);
    ok(&d);
}

#[test]
fn insert_base_format_rules() {
    let mut b = B::new();
    let mut pt = b.point("а");
    pt.number.as_mut().unwrap().insert_base_format = Some(NumberFormat::RussianLower);
    only(&doc(vec![pt]), Rule::InsertBaseWithoutInsert);

    let mut pt = b.point("в(1)");
    let n = pt.number.as_mut().unwrap();
    n.insert_base_format = Some(NumberFormat::Other);
    only(&doc(vec![pt]), Rule::InsertBaseInvalid);

    let mut pt = b.point("IV(1)");
    let n = pt.number.as_mut().unwrap();
    n.insert_base_format = Some(NumberFormat::RomanUpper);
    ok(&doc(vec![pt]));
}

#[test]
fn decimal_insert_base_is_not_stored() {
    let mut b = B::new();
    for f in [NumberFormat::Decimal, NumberFormat::DecimalMulti] {
        let mut pt = b.point("5(1)");
        pt.number.as_mut().unwrap().insert_base_format = Some(f);
        only(&doc(vec![pt]), Rule::InsertBaseInvalid);
    }
}

#[test]
fn number_text_must_match_format() {
    let mut b = B::new();
    // «а» при десятичном формате.
    let mut pt = b.point("1");
    pt.number.as_mut().unwrap().text = "а".to_owned();
    only(&doc(vec![pt]), Rule::NumberTextInvalid);
    // «IV(1)» при основе, заданной русским рядом.
    let mut pt = b.point("IV(1)");
    pt.number.as_mut().unwrap().insert_base_format = Some(NumberFormat::RussianLower);
    only(&doc(vec![pt]), Rule::NumberTextInvalid);
    // вставка без скобок.
    let mut pt = b.point("5(1)");
    pt.number.as_mut().unwrap().text = "5".to_owned();
    only(&doc(vec![pt]), Rule::NumberTextInvalid);
    // «Other» не проверяется.
    let mut pt = b.point("1");
    let n = pt.number.as_mut().unwrap();
    n.format = NumberFormat::Other;
    n.text = "§ 7".to_owned();
    ok(&doc(vec![pt]));
    // «C(1)» при римской и при латинской основе — оба корректны.
    for f in [NumberFormat::RomanUpper, NumberFormat::LatinUpper] {
        let mut pt = b.point("C(1)");
        pt.number.as_mut().unwrap().insert_base_format = Some(f);
        ok(&doc(vec![pt]));
    }
}
