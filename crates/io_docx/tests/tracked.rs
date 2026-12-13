//! Исправления (PARSE-3, S1-14): метка абзаца, строки и ячейки таблиц, откат свойств
//! (`pPrChange`, `rPrChange`, `tcPrChange`, `tblGridChange`, `sectPrChange`) в режимах
//! `Fail`/`AcceptAll`/`RejectAll`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Docx, dump, p, texts};
use rdk_io_docx::{DocxReadOptions, TrackedChanges, read_docx};
use rdk_model::{ImportWarningCode as C, Inline, SourceBlock, TextAlign, VMerge};

use TrackedChanges::{AcceptAll, Fail, RejectAll};

fn run(d: &Docx, m: TrackedChanges) -> rdk_io_docx::DocxImport {
    read_docx(
        &d.build(),
        &DocxReadOptions {
            tracked_changes: m,
            ..DocxReadOptions::default()
        },
    )
    .unwrap()
}

fn warn(i: &rdk_io_docx::DocxImport, code: C) -> u32 {
    i.warnings
        .iter()
        .find(|w| w.code == code)
        .map_or(0, |w| w.count)
}

/// Абзац с меткой `mark` (`ins` или `del`) и текстом `text` (внутри `w:ins`/`w:del` или обычным).
fn pm(mark: &str, wrap: Option<&str>, text: &str) -> String {
    let t = if wrap == Some("del") { "delText" } else { "t" };
    let run = format!("<w:r><w:{t}>{text}</w:{t}></w:r>");
    let body = match wrap {
        Some(w) => format!(r#"<w:{w} w:id="9" w:author="a">{run}</w:{w}>"#),
        None => run,
    };
    format!(r#"<w:p><w:pPr><w:rPr><w:{mark} w:id="8" w:author="a"/></w:rPr></w:pPr>{body}</w:p>"#)
}

// ---------- метка абзаца ----------

#[test]
fn deleted_paragraph_mark_merges_with_next_on_accept() {
    // «А» + «Б» с удалённой меткой первого: при принятии — один абзац «АБ».
    let body = format!("{}{}{}", pm("del", None, "А"), p("Б"), p("В"));
    let d = Docx::new(&body);
    let acc = run(&d, AcceptAll);
    assert_eq!(texts(&acc.source), ["АБ", "В"]);
    assert_eq!(acc.tracked_changes_found, 1);
    assert_eq!(warn(&acc, C::TrackedChangesAccepted), 1);
    // Fail — как принятие, число исправлений возвращается.
    let f = run(&d, Fail);
    assert_eq!(texts(&f.source), ["АБ", "В"]);
    assert_eq!(f.tracked_changes_found, 1);
    // Отклонение: метка остаётся, абзацы раздельно.
    let rej = run(&d, RejectAll);
    assert_eq!(texts(&rej.source), ["А", "Б", "В"]);
    // Индексы блоков — по порядку, без пропусков.
    let idx: Vec<u32> = rej
        .source
        .blocks
        .iter()
        .map(|b| match b {
            SourceBlock::Paragraph(p) => p.index,
            SourceBlock::Table(t) => t.index,
        })
        .collect();
    assert_eq!(idx, [0, 1, 2]);
}

#[test]
fn inserted_paragraph_is_removed_on_reject_and_kept_on_accept() {
    // Вставленный абзац целиком: текст в `w:ins` и метка вставлена.
    let body = format!(
        "{}{}{}",
        p("до"),
        pm("ins", Some("ins"), "новый"),
        p("после")
    );
    let d = Docx::new(&body);
    assert_eq!(texts(&run(&d, AcceptAll).source), ["до", "новый", "после"]);
    let rej = run(&d, RejectAll);
    assert_eq!(texts(&rej.source), ["до", "после"]);
    assert_eq!(warn(&rej, C::TrackedChangesRejected), 2);
}

#[test]
fn deleted_paragraph_with_deleted_text_vanishes_on_accept() {
    let body = format!(
        "{}{}{}",
        p("до"),
        pm("del", Some("del"), "удалён"),
        p("после")
    );
    let d = Docx::new(&body);
    assert_eq!(texts(&run(&d, AcceptAll).source), ["до", "после"]);
    assert_eq!(texts(&run(&d, RejectAll).source), ["до", "удалён", "после"]);
}

#[test]
fn chain_of_deleted_marks_and_last_paragraph_without_next() {
    let body = format!(
        "{}{}{}{}",
        pm("del", None, "1"),
        pm("del", None, "2"),
        p("3"),
        pm("del", None, "последний")
    );
    let acc = run(&Docx::new(&body), AcceptAll);
    // Три абзаца слиты; последний с удалённой меткой остаётся: сливать не с чем.
    assert_eq!(texts(&acc.source), ["123", "последний"]);
}

#[test]
fn merge_stays_inside_the_cell_and_before_a_table() {
    let cell = |inner: &str| format!("<w:tc>{inner}</w:tc>");
    let body = format!(
        r#"{}<w:tbl><w:tblGrid><w:gridCol w:w="100"/><w:gridCol w:w="100"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>{}"#,
        pm("del", None, "перед таблицей"),
        cell(&pm("del", None, "в ячейке")),
        cell(&p("соседняя")),
        p("после")
    );
    let acc = run(&Docx::new(&body), AcceptAll);
    // Абзац перед таблицей и абзац в ячейке без следующего в своём контейнере не сливаются.
    assert_eq!(
        texts(&acc.source),
        ["перед таблицей", "в ячейке", "соседняя", "после"]
    );
}

#[test]
fn merged_paragraph_takes_properties_and_numbering_of_the_following_one() {
    let numbering = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#;
    let np = |inner: &str, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>{inner}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    // Первый абзац пункта 1 с удалённой меткой сливается со вторым: нумерация считает один пункт.
    let body = format!(
        "{}{}{}",
        np(r#"<w:rPr><w:del w:id="1" w:author="a"/></w:rPr>"#, "один "),
        np("", "два"),
        np("", "три")
    );
    let i = run(&Docx::new(&body).numbering(numbering), AcceptAll);
    let labels: Vec<_> = i
        .source
        .blocks
        .iter()
        .filter_map(|b| match b {
            SourceBlock::Paragraph(p) => p.auto_number.as_ref().map(|n| n.label.clone()),
            SourceBlock::Table(_) => None,
        })
        .collect();
    assert_eq!(labels, ["1.", "2."]);
    assert_eq!(texts(&i.source), ["один два", "три"]);
    // При отклонении оба пункта на месте.
    let r = run(&Docx::new(&body).numbering(numbering), RejectAll);
    assert_eq!(texts(&r.source), ["один ", "два", "три"]);
}

#[test]
fn bookmarks_of_merged_paragraph_are_kept() {
    let id = "5d1c03a0000040008000000000000001";
    let first = format!(
        r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="a"/></w:rPr></w:pPr><w:bookmarkStart w:id="1" w:name="_rdkp_{id}"/><w:r><w:t>а</w:t></w:r></w:p>"#
    );
    let i = run(&Docx::new(&format!("{first}{}", p("б"))), AcceptAll);
    let SourceBlock::Paragraph(p0) = &i.source.blocks[0] else {
        panic!()
    };
    assert_eq!(p0.bookmarks.len(), 1);
    assert_eq!(
        p0.id_hint.map(|x| x.to_string().replace('-', "")),
        Some(id.to_owned())
    );
}

// ---------- pPrChange / rPrChange ----------

#[test]
fn ppr_change_is_reverted_on_reject() {
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Head"/><w:jc w:val="center"/><w:pPrChange w:id="1" w:author="a"><w:pPr><w:jc w:val="left"/><w:keepNext/></w:pPr></w:pPrChange></w:pPr><w:r><w:t>а</w:t></w:r></w:p>"#;
    let styles = r#"<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Head"><w:name w:val="H"/></w:style>"#;
    let d = Docx::new(body).styles(styles);
    let props = |m| {
        let i = run(&d, m);
        let SourceBlock::Paragraph(p) = &i.source.blocks[0] else {
            panic!()
        };
        (
            p.props.align,
            p.props.keep_next,
            p.style.is_some(),
            i.tracked_changes_found,
        )
    };
    assert_eq!(props(AcceptAll), (Some(TextAlign::Center), None, true, 1));
    assert_eq!(props(Fail), (Some(TextAlign::Center), None, true, 1));
    // Прежнее состояние: выравнивание слева, `keepNext`, стиля абзаца в `old` нет.
    assert_eq!(
        props(RejectAll),
        (Some(TextAlign::Left), Some(true), false, 1)
    );
}

#[test]
fn rpr_change_is_reverted_on_reject() {
    let body = r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="1" w:author="a"><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>текст</w:t></w:r></w:p>"#;
    let d = Docx::new(body);
    let marks = |m| {
        let i = run(&d, m);
        let SourceBlock::Paragraph(p) = &i.source.blocks[0] else {
            panic!()
        };
        let Inline::Text { marks, .. } = &p.content[0] else {
            panic!()
        };
        (marks.bold, marks.italic, i.tracked_changes_found)
    };
    assert_eq!(marks(AcceptAll), (Some(true), None, 1));
    assert_eq!(marks(RejectAll), (None, Some(true), 1));
}

#[test]
fn paragraph_mark_rpr_change_is_counted() {
    let body = r#"<w:p><w:pPr><w:rPr><w:rPrChange w:id="1" w:author="a"><w:rPr/></w:rPrChange></w:rPr></w:pPr><w:r><w:t>а</w:t></w:r></w:p>"#;
    assert_eq!(run(&Docx::new(body), Fail).tracked_changes_found, 1);
}

// ---------- таблицы ----------

fn tbl(rows: &[String]) -> String {
    format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/></w:tblGrid>{}</w:tbl>"#,
        rows.concat()
    )
}

fn row(trpr: &str, cells: &[&str]) -> String {
    let trpr = if trpr.is_empty() {
        String::new()
    } else {
        format!("<w:trPr>{trpr}</w:trPr>")
    };
    let cs: String = cells
        .iter()
        .map(|t| format!("<w:tc>{}</w:tc>", p(t)))
        .collect();
    format!("<w:tr>{trpr}{cs}</w:tr>")
}

const INS: &str = r#"<w:ins w:id="1" w:author="a"/>"#;
const DEL: &str = r#"<w:del w:id="2" w:author="a"/>"#;

#[test]
fn inserted_and_deleted_rows() {
    let body = tbl(&[
        row("", &["a1", "a2"]),
        row(INS, &["вставленная", "x"]),
        row(DEL, &["удалённая", "y"]),
        row("", &["b1", "b2"]),
    ]);
    let d = Docx::new(&body);
    let acc = run(&d, AcceptAll);
    assert_eq!(
        texts(&acc.source),
        ["a1", "a2", "вставленная", "x", "b1", "b2"]
    );
    assert_eq!(acc.tracked_changes_found, 2);
    let rej = run(&d, RejectAll);
    assert_eq!(
        texts(&rej.source),
        ["a1", "a2", "удалённая", "y", "b1", "b2"]
    );
}

#[test]
fn removed_rows_do_not_shift_numbering_and_all_rows_removed_drops_the_table() {
    let body = format!(
        "{}{}",
        tbl(&[row(DEL, &["x", "y"]), row(DEL, &["z", "w"])]),
        p("после")
    );
    let acc = run(&Docx::new(&body), AcceptAll);
    assert_eq!(texts(&acc.source), ["после"]);
    assert_eq!(warn(&acc, C::EmptyTableDropped), 1);
}

#[test]
fn removing_the_first_row_of_a_vertical_merge_restarts_it() {
    let merged = |first: bool| {
        let vm = if first {
            r#"<w:vMerge w:val="restart"/>"#
        } else {
            "<w:vMerge/>"
        };
        format!(
            "<w:tc><w:tcPr>{vm}</w:tcPr>{}</w:tc>{}",
            p("m"),
            "<w:tc>".to_owned() + &p("c") + "</w:tc>"
        )
    };
    let body = tbl(&[
        format!("<w:tr><w:trPr>{DEL}</w:trPr>{}</w:tr>", merged(true)),
        format!("<w:tr>{}</w:tr>", merged(false)),
        format!("<w:tr>{}</w:tr>", merged(false)),
    ]);
    let i = run(&Docx::new(&body), AcceptAll);
    let SourceBlock::Table(t) = &i.source.blocks[0] else {
        panic!()
    };
    assert_eq!(t.rows.len(), 2);
    assert_eq!(t.rows[0].cells[0].v_merge, Some(VMerge::Restart));
    assert_eq!(t.rows[1].cells[0].v_merge, Some(VMerge::Continue));
}

#[test]
fn inserted_and_deleted_cells() {
    let tc = |pr: &str, t: &str| format!("<w:tc><w:tcPr>{pr}</w:tcPr>{}</w:tc>", p(t));
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1"/><w:gridCol w:w="1"/><w:gridCol w:w="1"/></w:tblGrid><w:tr>{}{}{}</w:tr></w:tbl>"#,
        tc("", "кл1"),
        tc(r#"<w:cellIns w:id="1" w:author="a"/>"#, "вставленная"),
        tc(r#"<w:cellDel w:id="2" w:author="a"/>"#, "удалённая"),
    );
    let d = Docx::new(&body);
    assert_eq!(texts(&run(&d, AcceptAll).source), ["кл1", "вставленная"]);
    assert_eq!(texts(&run(&d, RejectAll).source), ["кл1", "удалённая"]);
    assert_eq!(run(&d, Fail).tracked_changes_found, 2);
}

#[test]
fn row_with_all_cells_removed_is_dropped_with_warning() {
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:cellDel w:id="1" w:author="a"/></w:tcPr>{}</w:tc></w:tr><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        p("а"),
        p("б")
    );
    let i = run(&Docx::new(&body), AcceptAll);
    assert_eq!(texts(&i.source), ["б"]);
    assert_eq!(warn(&i, C::EmptyTableDropped), 1);
}

#[test]
fn tc_pr_change_and_cell_merge_and_grid_change() {
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="2000"/><w:tblGridChange w:id="5"><w:tblGrid><w:gridCol w:w="500"/><w:gridCol w:w="600"/><w:gridCol w:w="700"/></w:tblGrid></w:tblGridChange></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:tcPrChange w:id="1" w:author="a"><w:tcPr><w:gridSpan w:val="1"/></w:tcPr></w:tcPrChange></w:tcPr>{}</w:tc></w:tr><w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/><w:cellMerge w:id="3" w:author="a" w:vMerge="cont" w:vMergeOrig="rest"/></w:tcPr>{}</w:tc></w:tr></w:tbl>"#,
        p("а"),
        p("б")
    );
    let d = Docx::new(&body);
    let get = |m| {
        let i = run(&d, m);
        let SourceBlock::Table(t) = &i.source.blocks[0] else {
            panic!()
        };
        (
            t.grid.clone(),
            t.rows[0].cells[0].grid_span,
            t.rows[1].cells[0].v_merge,
            i.tracked_changes_found,
        )
    };
    let (g, span, vm, n) = get(AcceptAll);
    // Продолжение без начала в строке выше становится началом.
    assert_eq!((g.len(), span, vm, n), (2, 2, Some(VMerge::Restart), 3));
    let (g, span, vm, n) = get(RejectAll);
    assert_eq!((g.len(), span, vm, n), (3, 1, Some(VMerge::Restart), 3));
}

#[test]
fn tbl_pr_change_and_tr_pr_change_are_counted() {
    let body = format!(
        r#"<w:tbl><w:tblPr><w:tblPrChange w:id="1" w:author="a"><w:tblPr/></w:tblPrChange></w:tblPr><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:trPr><w:trPrChange w:id="2" w:author="a"><w:trPr/></w:trPrChange></w:trPr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        p("а")
    );
    assert_eq!(run(&Docx::new(&body), Fail).tracked_changes_found, 2);
}

// ---------- разделы ----------

#[test]
fn sect_pr_change_is_counted_and_reverted_on_reject() {
    let body = format!(
        r#"{}<w:sectPr><w:pgSz w:w="12000" w:h="16838"/><w:sectPrChange w:id="1" w:author="a"><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:sectPrChange></w:sectPr>"#,
        p("а")
    );
    let d = Docx::new(&body);
    let acc = run(&d, AcceptAll);
    assert_eq!(acc.tracked_changes_found, 1);
    assert_eq!(acc.source.sections[0].page.width, 12000 * 635);
    let rej = run(&d, RejectAll);
    assert_eq!(rej.source.sections[0].page.width, 11906 * 635);
    // То же внутри абзаца.
    let body = r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="12000" w:h="16838"/><w:sectPrChange w:id="1" w:author="a"><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:sectPrChange></w:sectPr></w:pPr><w:r><w:t>а</w:t></w:r></w:p>"#;
    let d = Docx::new(body);
    assert_eq!(run(&d, Fail).tracked_changes_found, 1);
    assert_eq!(
        run(&d, RejectAll).source.sections[0].page.width,
        11906 * 635
    );
}

// ---------- закладки и поля ----------

#[test]
fn orphan_rdk_bookmarks_warn_and_stay_in_their_container() {
    let id = |n: u8| format!("5d1c03a0000040008000{n:012x}");
    let bm = |k: char, n: u8| {
        format!(
            r#"<w:bookmarkStart w:id="{n}" w:name="_rdk{k}_{}"/>"#,
            id(n)
        )
    };
    // 1: закладка в конце ячейки (после последнего абзаца) не уходит в следующую ячейку.
    // 2: закладка в конце тела — предупреждение.
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1"/><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:tc>{}{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>{}"#,
        p("первая"),
        bm('a', 1),
        p("вторая"),
        bm('a', 2)
    );
    let i = run(&Docx::new(&body), Fail);
    let SourceBlock::Table(t) = &i.source.blocks[0] else {
        panic!()
    };
    let SourceBlock::Paragraph(second) = &t.rows[0].cells[1].content[0] else {
        panic!()
    };
    assert!(second.bookmarks.is_empty());
    assert_eq!(warn(&i, C::BookmarkOrphaned), 2);
}

#[test]
fn unclosed_fields_count_field_result_only_once_per_paragraph() {
    // Два вложенных незакрытых поля в одном абзаце: одно предупреждение (а не по кадру).
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> FOO </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> BAR </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>итог</w:t></w:r></w:p>"#;
    let i = run(&Docx::new(body), Fail);
    assert_eq!(texts(&i.source), ["итог"]);
    assert_eq!(warn(&i, C::FieldResultOnly), 1);
    // Закрытое неизвестное поле — своё предупреждение.
    let closed = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> FOO </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>р</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    assert_eq!(warn(&run(&Docx::new(closed), Fail), C::FieldResultOnly), 1);
}

#[test]
fn dump_of_a_mixed_document_is_stable() {
    let body = format!(
        "{}{}{}",
        pm("del", None, "А"),
        p("Б"),
        tbl(&[row(INS, &["вст", "x"]), row("", &["ряд", "y"])])
    );
    let i = run(&Docx::new(&body), RejectAll);
    insta::assert_snapshot!("tracked_mixed_reject", dump(&i.source));
}

/// Правило `validate` (VMergeOrphan): продолжение объединения имеет в строке выше ячейку с
/// объединением на той же графе и той же ширины.
fn no_orphans(t: &rdk_model::SourceTable) -> bool {
    let mut prev: Vec<(usize, u16)> = Vec::new();
    for row in &t.rows {
        let (mut at, mut merged) = (0usize, Vec::new());
        for c in &row.cells {
            if c.v_merge == Some(VMerge::Continue) && !prev.contains(&(at, c.grid_span)) {
                return false;
            }
            if c.v_merge.is_some() {
                merged.push((at, c.grid_span));
            }
            at += usize::from(c.grid_span);
        }
        prev = merged;
    }
    true
}

#[test]
fn any_imported_table_has_no_orphan_vertical_merge() {
    let c = |span: u8, vm: &str| {
        let v = match vm {
            "r" => r#"<w:vMerge w:val="restart"/>"#,
            "c" => "<w:vMerge/>",
            _ => "",
        };
        format!(
            r#"<w:tc><w:tcPr><w:gridSpan w:val="{span}"/>{v}</w:tcPr>{}</w:tc>"#,
            p("я")
        )
    };
    // Продолжение в первой строке, другая ширина, другая графа, пустая строка между.
    let rows = [
        format!("<w:tr>{}{}</w:tr>", c(1, "c"), c(2, "r")),
        format!("<w:tr>{}{}</w:tr>", c(2, "c"), c(1, "c")),
        "<w:tr/>".to_owned(),
        format!("<w:tr>{}{}</w:tr>", c(1, "c"), c(2, "c")),
    ];
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1"/><w:gridCol w:w="1"/><w:gridCol w:w="1"/></w:tblGrid>{}</w:tbl>"#,
        rows.concat()
    );
    for m in [Fail, AcceptAll, RejectAll] {
        let i = run(&Docx::new(&body), m);
        let SourceBlock::Table(t) = &i.source.blocks[0] else {
            panic!()
        };
        assert!(no_orphans(t), "{m:?}");
    }
}
