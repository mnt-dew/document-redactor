//! Свойства разбора содержимого (S1-13): текст всех абзацев сохраняется без потерь; произвольная
//! «каша» из тегов не вызывает паники.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Docx, texts};
use proptest::prelude::*;
use rdk_io_docx::{DocxReadOptions, read_docx};

/// Символы текста: кириллица (в том числе «ё»), латиница, цифры, пробелы (в том числе неразрывный),
/// знаки, символы, которые надо экранировать в XML, и символ вне BMP.
const CHARS: &[char] = &[
    'а', 'б', 'в', 'г', 'д', 'е', 'ё', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с',
    'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я', 'А', 'Б', 'Я', 'a', 'b',
    'Z', '0', '7', ' ', ' ', ' ', '\u{00A0}', '.', ',', ';', ':', '«', '»', '–', '—', '(', ')',
    '№', '§', '&', '<', '>', '"', '\'', '😀', '\u{00AD}',
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(CHARS.to_vec()), 0..24)
        .prop_map(|v| v.into_iter().collect())
}

#[derive(Debug, Clone)]
enum Simple {
    Text(String, bool),
    Tab,
    Br,
    PageBr,
    /// Поле номера страницы: простое (`true`) или составное; результат — текст.
    PageField(String, bool),
    /// Поле с кодом не PAGE: остаётся текст результата.
    OtherField(String, bool),
}

#[derive(Debug, Clone)]
enum Wrap {
    None,
    Hyperlink,
    SmartTag,
    Sdt,
    Ins,
}

#[derive(Debug, Clone)]
struct Piece(Wrap, Vec<Simple>);

#[derive(Debug, Clone)]
enum Block {
    Para(Vec<Piece>),
    Table(Vec<Vec<Vec<Vec<Piece>>>>),
}

fn simple() -> impl Strategy<Value = Simple> {
    prop_oneof![
        4 => (text(), any::<bool>()).prop_map(|(t, b)| Simple::Text(t, b)),
        1 => Just(Simple::Tab),
        1 => Just(Simple::Br),
        1 => Just(Simple::PageBr),
        1 => (text(), any::<bool>()).prop_map(|(t, s)| Simple::PageField(t, s)),
        1 => (text(), any::<bool>()).prop_map(|(t, s)| Simple::OtherField(t, s)),
    ]
}

fn piece() -> impl Strategy<Value = Piece> {
    (
        prop_oneof![
            4 => Just(Wrap::None),
            1 => Just(Wrap::Hyperlink),
            1 => Just(Wrap::SmartTag),
            1 => Just(Wrap::Sdt),
            1 => Just(Wrap::Ins),
        ],
        prop::collection::vec(simple(), 1..4),
    )
        .prop_map(|(w, s)| Piece(w, s))
}

fn para() -> impl Strategy<Value = Vec<Piece>> {
    prop::collection::vec(piece(), 0..5)
}

fn block() -> impl Strategy<Value = Block> {
    prop_oneof![
        4 => para().prop_map(Block::Para),
        1 => prop::collection::vec(
            prop::collection::vec(prop::collection::vec(para(), 1..3), 1..3),
            1..3
        )
        .prop_map(Block::Table),
    ]
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn run(inner: &str) -> String {
    format!("<w:r>{inner}</w:r>")
}

fn t(s: &str, bold: bool) -> String {
    let rpr = if bold { "<w:rPr><w:b/></w:rPr>" } else { "" };
    run(&format!(
        r#"{rpr}<w:t xml:space="preserve">{}</w:t>"#,
        esc(s)
    ))
}

fn field(instr: &str, result: &str, simple: bool) -> String {
    if simple {
        format!(
            r#"<w:fldSimple w:instr="{instr}">{}</w:fldSimple>"#,
            t(result, false)
        )
    } else {
        format!(
            r#"{}{}{}{}{}"#,
            run(r#"<w:fldChar w:fldCharType="begin"/>"#),
            run(&format!(
                r#"<w:instrText xml:space="preserve"> {instr} </w:instrText>"#
            )),
            run(r#"<w:fldChar w:fldCharType="separate"/>"#),
            t(result, false),
            run(r#"<w:fldChar w:fldCharType="end"/>"#)
        )
    }
}

fn simple_xml(s: &Simple) -> String {
    match s {
        Simple::Text(x, b) => t(x, *b),
        Simple::Tab => run("<w:tab/>"),
        Simple::Br => run("<w:br/>"),
        Simple::PageBr => run(r#"<w:br w:type="page"/>"#),
        Simple::PageField(x, s) => field("PAGE", x, *s),
        Simple::OtherField(x, s) => field("REF _Ref1 \\h", x, *s),
    }
}

fn simple_text(s: &Simple) -> String {
    match s {
        Simple::Text(x, _) | Simple::PageField(x, _) | Simple::OtherField(x, _) => x.clone(),
        Simple::Tab => "\t".into(),
        Simple::Br | Simple::PageBr => "\n".into(),
    }
}

fn piece_xml(p: &Piece) -> String {
    let inner: String = p.1.iter().map(simple_xml).collect();
    match p.0 {
        Wrap::None => inner,
        Wrap::Hyperlink => format!(r#"<w:hyperlink r:id="rId10">{inner}</w:hyperlink>"#),
        Wrap::SmartTag => format!(r#"<w:smartTag w:uri="u" w:element="e">{inner}</w:smartTag>"#),
        Wrap::Sdt => format!("<w:sdt><w:sdtPr/><w:sdtContent>{inner}</w:sdtContent></w:sdt>"),
        Wrap::Ins => format!(r#"<w:ins w:id="1" w:author="a">{inner}</w:ins>"#),
    }
}

fn para_xml(p: &[Piece]) -> String {
    format!("<w:p>{}</w:p>", p.iter().map(piece_xml).collect::<String>())
}

fn para_text(p: &[Piece]) -> String {
    p.iter().flat_map(|x| x.1.iter()).map(simple_text).collect()
}

fn blocks_xml(b: &[Block]) -> String {
    let mut out = String::new();
    for x in b {
        match x {
            Block::Para(p) => out += &para_xml(p),
            Block::Table(rows) => {
                out += "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"1000\"/></w:tblGrid>";
                for row in rows {
                    out += "<w:tr>";
                    for cell in row {
                        out += "<w:tc>";
                        for p in cell {
                            out += &para_xml(p);
                        }
                        out += "</w:tc>";
                    }
                    out += "</w:tr>";
                }
                out += "</w:tbl>";
            }
        }
    }
    out
}

fn expected(b: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for x in b {
        match x {
            Block::Para(p) => out.push(para_text(p)),
            Block::Table(rows) => {
                for row in rows {
                    for cell in row {
                        for p in cell {
                            out.push(para_text(p));
                        }
                    }
                }
            }
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Текст всех абзацев (в том числе в ячейках) сохраняется без потерь и в том же порядке.
    #[test]
    fn paragraph_text_is_preserved(blocks in prop::collection::vec(block(), 0..6)) {
        let d = Docx::new(&blocks_xml(&blocks)).link("rId10", "https://example.org/");
        let i = read_docx(&d.build(), &DocxReadOptions::default()).unwrap();
        prop_assert_eq!(texts(&i.source), expected(&blocks));
        // Сохраняются и числа абзацев в порядке индексов.
        prop_assert!(i.warnings.iter().all(|w| w.code != rdk_model::ImportWarningCode::UnknownContentDropped));
    }
}

const TAGS: &[&str] = &[
    "w:p",
    "w:r",
    "w:t",
    "w:tbl",
    "w:tr",
    "w:tc",
    "w:hyperlink",
    "w:sdt",
    "w:sdtContent",
    "w:fldSimple",
    "w:pPr",
    "w:rPr",
    "w:sectPr",
    "w:ins",
    "w:del",
    "w:tcPr",
    "w:tblGrid",
    "w:gridCol",
    "w:fldChar",
    "w:instrText",
    "w:br",
    "w:tab",
    "mc:AlternateContent",
    "mc:Choice",
    "mc:Fallback",
    "w:numPr",
    "w:bookmarkStart",
    "w:smartTag",
    "w:drawing",
    "w:vMerge",
    "w:gridSpan",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Произвольные последовательности тегов (в том числе несбалансированные) — `Ok` или ошибка,
    /// но не паника; при `Ok` предупреждения не нарушают порядок кодов.
    #[test]
    fn tag_soup_never_panics(
        parts in prop::collection::vec(
            (prop::sample::select(TAGS.to_vec()), 0u8..3, text()), 0..40)
    ) {
        let mut body = String::new();
        for (tag, kind, txt) in &parts {
            match kind {
                0 => body += &format!("<{tag}>{}", esc(txt)),
                1 => body += &format!("</{tag}>"),
                _ => body += &format!(r#"<{tag} w:val="{}" w:id="1" w:name="_rdkp_0a1b2c3d111142228333444455556666" w:fldCharType="begin"/>"#, 7),
            }
        }
        let d = Docx::new("");
        let xml = d.build_with_document(&format!(
            r#"<w:document {} {} {} {}><w:body>{body}</w:body></w:document>"#,
            common::W, common::R, common::MC, common::W14
        ));
        let r = read_docx(&xml, &DocxReadOptions::default());
        if let Ok(i) = r {
            let codes: Vec<_> = i.warnings.iter().map(|w| w.code).collect();
            let mut s = codes.clone();
            s.sort();
            s.dedup();
            prop_assert_eq!(codes, s);
        }
    }
}
