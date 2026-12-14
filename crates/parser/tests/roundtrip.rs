//! Закладки и стили своего экспорта (`kind_hint`, `id_hint`) воспроизводят дерево и UUID (S1-16).
//! Разделы страницы и колонтитулы переносятся в `Document`. Все тексты вымышлены.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, para};
use rdk_model::{
    Ce, CeId, CeKind, Document, Inline, NumberSuffix, NumberWord, PageSetup, RdkBookmark, SeqIds,
    SourceBlock, SourceCell, SourceDocument, SourceHeaderFooter, SourceHfRefs, SourceParagraph,
    SourceRow, SourceSection, SourceTable,
};
use rdk_parser::{BuildOptions, build_tree, outline};

fn bm(id: CeId, k: CeKind) -> RdkBookmark {
    RdkBookmark {
        id,
        kind: Some(k),
        duplicate: false,
    }
}

fn number_text(ce: &Ce) -> String {
    let Some(n) = &ce.number else {
        return String::new();
    };
    let w = match n.word {
        Some(NumberWord::Glava) => "Глава ",
        Some(NumberWord::Razdel) => "Раздел ",
        Some(NumberWord::Statya) => "Статья ",
        _ => "",
    };
    let s = match n.suffix {
        NumberSuffix::Dot => ".",
        NumberSuffix::Paren => ")",
        NumberSuffix::None => "",
    };
    format!("{w}{}{s} ", n.text)
}

fn text_of(c: &[Inline]) -> String {
    c.iter()
        .map(|i| match i {
            Inline::Text { text, .. } => text.as_str(),
            _ => "",
        })
        .collect()
}

/// Дерево обратно в плоский документ с закладками, как это делает экспорт в DOCX (ADR-0008).
fn export(doc: &Document) -> SourceDocument {
    fn push(out: &mut Vec<SourceBlock>, text: String, bms: Vec<RdkBookmark>) {
        let mut p: SourceParagraph = para(if text.is_empty() {
            Vec::new()
        } else {
            vec![Inline::text(text)]
        });
        p.index = u32::try_from(out.len()).unwrap();
        p.id_hint = bms.last().map(|b| b.id);
        p.kind_hint = bms.last().and_then(|b| b.kind);
        p.bookmarks = bms;
        out.push(SourceBlock::Paragraph(p));
    }
    fn rec(ce: &Ce, out: &mut Vec<SourceBlock>) {
        let first_text = |c: &Ce| text_of(c.content.as_deref().unwrap_or(&[]));
        match ce.kind {
            CeKind::Title | CeKind::Header | CeKind::Preamble | CeKind::Signatures => {
                let mut first = true;
                for c in &ce.children {
                    match c.kind {
                        CeKind::Paragraph => {
                            let mut b = Vec::new();
                            if first {
                                b.push(bm(ce.id, ce.kind));
                            }
                            b.push(bm(c.id, CeKind::Paragraph));
                            push(out, first_text(c), b);
                        }
                        _ => rec(c, out),
                    }
                    first = false;
                }
            }
            CeKind::Section | CeKind::Appendix => {
                let h = ce.heading.as_deref().map(text_of).unwrap_or_default();
                push(
                    out,
                    format!("{}{h}", number_text(ce)),
                    vec![bm(ce.id, ce.kind)],
                );
                for c in &ce.children {
                    rec(c, out);
                }
            }
            CeKind::Point | CeKind::Subpoint => {
                let mut first = true;
                for c in &ce.children {
                    match c.kind {
                        CeKind::Paragraph if first => push(
                            out,
                            format!("{}{}", number_text(ce), first_text(c)),
                            vec![bm(ce.id, ce.kind), bm(c.id, CeKind::Paragraph)],
                        ),
                        _ => rec(c, out),
                    }
                    first = false;
                }
            }
            CeKind::Paragraph => push(out, first_text(ce), vec![bm(ce.id, CeKind::Paragraph)]),
            CeKind::Table => {
                let mut t = SourceTable {
                    index: u32::try_from(out.len()).unwrap(),
                    grid: Vec::new(),
                    rows: Vec::new(),
                };
                let cols: Vec<&Ce> = ce
                    .children
                    .iter()
                    .filter(|c| c.kind == CeKind::TableColumn)
                    .collect();
                t.grid = vec![Some(1_000_000); cols.len()];
                for (r, row) in ce
                    .children
                    .iter()
                    .filter(|c| c.kind == CeKind::TableRow)
                    .enumerate()
                {
                    let mut at = 0usize;
                    let mut cells = Vec::new();
                    for (c, cell) in row.cells.iter().flatten().enumerate() {
                        let mut content = Vec::new();
                        for (k, p) in cell.content.iter().enumerate() {
                            let mut sp = para(p.content.clone().unwrap_or_default());
                            if k == 0 {
                                if r == 0 && c == 0 {
                                    sp.bookmarks.push(bm(ce.id, CeKind::Table));
                                }
                                if c == 0 {
                                    sp.bookmarks.push(bm(row.id, CeKind::TableRow));
                                }
                                if r == 0
                                    && let Some(col) = cols.get(at)
                                {
                                    sp.bookmarks.push(bm(col.id, CeKind::TableColumn));
                                }
                            }
                            sp.bookmarks.push(bm(p.id, CeKind::Paragraph));
                            sp.id_hint = sp.bookmarks.last().map(|b| b.id);
                            sp.kind_hint = sp.bookmarks.last().and_then(|b| b.kind);
                            content.push(SourceBlock::Paragraph(sp));
                        }
                        at += usize::from(cell.grid_span);
                        cells.push(SourceCell {
                            grid_span: cell.grid_span,
                            v_merge: cell.v_merge,
                            content,
                        });
                    }
                    t.rows.push(SourceRow { cells });
                }
                out.push(SourceBlock::Table(t));
            }
            _ => {}
        }
    }
    let mut blocks = Vec::new();
    for ce in &doc.body {
        rec(ce, &mut blocks);
    }
    // Сквозные номера блоков: абзацы ячеек — после таблицы.
    let mut n = 0u32;
    fn renumber(bs: &mut [SourceBlock], n: &mut u32) {
        for b in bs {
            match b {
                SourceBlock::Paragraph(p) => {
                    p.index = *n;
                    *n += 1;
                }
                SourceBlock::Table(t) => {
                    t.index = *n;
                    *n += 1;
                    for r in &mut t.rows {
                        for c in &mut r.cells {
                            renumber(&mut c.content, n);
                        }
                    }
                }
            }
        }
    }
    renumber(&mut blocks, &mut n);
    SourceDocument {
        blocks,
        ..SourceDocument::default()
    }
}

fn flat(doc: &Document) -> Vec<(CeKind, CeId)> {
    let mut v = Vec::new();
    doc.walk(&mut |ce: &Ce, _| v.push((ce.kind, ce.id)));
    v
}

fn corpus() -> Vec<SourceDocument> {
    let mut c = Vec::new();
    let mut b = B::new();
    b.head("ДОГОВОР № 1")
        .p("г. Новоградск\t\t24.09.2026")
        .p("Стороны заключили настоящий Договор о нижеследующем:")
        .p("1. Предмет")
        .p("1.1. Продавец передает здание.")
        .p("а) акт;")
        .p("Абзац пункта 1.1.")
        .p("2. Цена")
        .p("2.1. Цена составляет 1 рубль.")
        .table(&[&["Продавец", "Покупатель"]])
        .p("Подписи Сторон")
        .p("Директор ____________ / П.П. Петров /")
        .p("Приложение № 1")
        .p("1. Акт подписан.");
    c.push(b.src());
    let mut b = B::new();
    b.head("ПОЛОЖЕНИЕ о комиссии")
        .p("I. Общие положения")
        .p("1. Комиссия создается приказом.")
        .p("II. Порядок")
        .p("2. Заседания проводятся ежемесячно.")
        .p("1) повестка;")
        .p("III. Заключительные положения")
        .p("3. Положение вступает в силу.");
    c.push(b.src());
    c
}

#[test]
fn own_export_keeps_tree_and_uuids() {
    for src in corpus() {
        let first = build_tree(
            &src,
            &BuildOptions::default(),
            &mut SeqIds::starting_at(1000),
        )
        .unwrap();
        let exported = export(&first.document);
        // Другой источник UUID: все идентификаторы обязаны прийти из закладок.
        let again = build_tree(
            &exported,
            &BuildOptions::default(),
            &mut SeqIds::starting_at(900_000),
        )
        .unwrap();
        assert_eq!(outline(&again.document), outline(&first.document));
        assert_eq!(flat(&again.document), flat(&first.document));
        assert!(again.findings.is_empty(), "{:?}", again.findings);
    }
}

#[test]
fn sections_and_headers_footers_are_attached() {
    let mut b = B::new();
    b.p("1. Первый пункт.")
        .p("2. Второй пункт.")
        .p("3. Третий пункт.")
        .p("4. Четвертый пункт.");
    let mut src = b.src();
    let page = PageSetup::gost_a4();
    let hf = |text: &str| SourceHeaderFooter {
        blocks: vec![SourceBlock::Paragraph({
            let mut p = para(vec![Inline::text(text)]);
            p.index = 50;
            p
        })],
    };
    src.headers_footers = vec![hf("Колонтитул")];
    let refs = SourceHfRefs {
        default: Some(0),
        first: None,
        even: None,
    };
    let sec = |first_block: u32| SourceSection {
        first_block,
        page,
        title_page: false,
        break_kind: rdk_model::SectionBreak::NextPage,
        headers: refs,
        footers: SourceHfRefs::default(),
    };
    src.sections = vec![sec(0), sec(2)];
    let built = build_tree(
        &src,
        &BuildOptions::default(),
        &mut SeqIds::starting_at(1000),
    )
    .unwrap();
    let d = &built.document;
    assert_eq!(d.sections.len(), 2);
    assert_eq!(d.headers_footers.len(), 1);
    assert_eq!(d.sections[0].starts_at, d.body[0].children[0].id);
    assert_eq!(d.sections[1].starts_at, d.body[2].children[0].id);
    assert!(d.sections[0].headers.default.is_some());
    // Раздел без листа (начинается за пределами) пропускается, документ остаётся допустимым.
    src.sections.push(sec(99));
    assert!(
        build_tree(
            &src,
            &BuildOptions::default(),
            &mut SeqIds::starting_at(1000)
        )
        .is_ok()
    );
}

#[test]
fn row_shorter_than_grid_is_padded() {
    let mut src = B::new().src();
    let mut p = para(vec![Inline::text("Ячейка")]);
    p.index = 1;
    src.blocks.push(SourceBlock::Table(SourceTable {
        index: 0,
        grid: vec![Some(1_000_000), Some(1_000_000), Some(1_000_000)],
        rows: vec![SourceRow {
            cells: vec![SourceCell {
                grid_span: 1,
                v_merge: None,
                content: vec![SourceBlock::Paragraph(p)],
            }],
        }],
    }));
    let built = build_tree(
        &src,
        &BuildOptions::default(),
        &mut SeqIds::starting_at(1000),
    )
    .unwrap();
    assert_eq!(outline(&built.document), "table 1×3\n");
}
