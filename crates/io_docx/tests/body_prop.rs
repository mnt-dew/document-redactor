//! Свойства разбора содержимого (S1-13): текст всех абзацев сохраняется без потерь (в том числе
//! при исправлениях, вложенных и многоабзацных полях, `w:sym`, `mc:AlternateContent`,
//! объединённых и вложенных таблицах); произвольные теги не вызывают паники.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Docx, texts};
use proptest::prelude::*;
use rdk_io_docx::{DocxReadOptions, TrackedChanges, read_docx};
use rdk_model::{Inline, SourceBlock};
use unicode_normalization::UnicodeNormalization;

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Символы текста: кириллица (в том числе «ё»), латиница, цифры, пробелы (в том числе неразрывный),
/// знаки, символы, которые надо экранировать в XML, символ вне BMP, комбинируемая бревис (NFC),
/// управляющие символы C1 и табуляция внутри `w:t`.
const CHARS: &[char] = &[
    'а', 'б', 'в', 'г', 'д', 'е', 'ё', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п', 'р', 'с',
    'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я', 'А', 'Б', 'Я', 'a', 'b',
    'Z', '0', '7', ' ', ' ', ' ', '\u{00A0}', '.', ',', ';', ':', '«', '»', '–', '—', '(', ')',
    '№', '§', '&', '<', '>', '"', '\'', '😀', '\u{00AD}', '\u{0306}', '\u{0085}', '\t',
];

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(CHARS.to_vec()), 0..24)
        .prop_map(|v| v.into_iter().collect())
}

/// Что остаётся от текста `w:t`: табуляция и переводы строк — пробел, C1 удаляются.
fn effective(s: &str) -> String {
    s.chars()
        .filter(|c| !('\u{80}'..='\u{9F}').contains(c))
        .map(|c| if c == '\t' { ' ' } else { c })
        .collect()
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
    /// Поле REF, в результате которого — поле PAGE.
    Nested(String, String),
    /// `w:sym` с кириллической буквой.
    Sym(u32),
    /// `mc:AlternateContent`: понятная ветка (`true` — `w14`) и запасная.
    Alt(String, String, bool),
}

#[derive(Debug, Clone, Copy)]
enum Wrap {
    None,
    Hyperlink,
    SmartTag,
    Sdt,
    Ins,
    Del,
    MoveFrom,
    MoveTo,
}

#[derive(Debug, Clone)]
struct Piece(Wrap, Vec<Simple>);

#[derive(Debug, Clone)]
struct Cell {
    span: u8,
    vm: u8,
    content: Vec<Block>,
}

#[derive(Debug, Clone)]
enum Block {
    Para(Vec<Piece>),
    Table(Vec<Vec<Cell>>),
}

#[derive(Debug, Clone)]
enum Top {
    B(Block),
    /// Поле на два абзаца: начало (куски, текст результата) и конец (текст результата, куски).
    Split(Vec<Piece>, String, String, Vec<Piece>),
}

fn simple() -> impl Strategy<Value = Simple> {
    prop_oneof![
        4 => (text(), any::<bool>()).prop_map(|(t, b)| Simple::Text(t, b)),
        1 => Just(Simple::Tab),
        1 => Just(Simple::Br),
        1 => Just(Simple::PageBr),
        1 => (text(), any::<bool>()).prop_map(|(t, s)| Simple::PageField(t, s)),
        1 => (text(), any::<bool>()).prop_map(|(t, s)| Simple::OtherField(t, s)),
        1 => (text(), text()).prop_map(|(a, b)| Simple::Nested(a, b)),
        1 => (0x0410u32..0x0450).prop_map(Simple::Sym),
        1 => (text(), text(), any::<bool>()).prop_map(|(a, b, c)| Simple::Alt(a, b, c)),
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
            1 => Just(Wrap::Del),
            1 => Just(Wrap::MoveFrom),
            1 => Just(Wrap::MoveTo),
        ],
        prop::collection::vec(simple(), 1..4),
    )
        .prop_map(|(w, s)| Piece(w, s))
}

fn para() -> impl Strategy<Value = Vec<Piece>> {
    prop::collection::vec(piece(), 0..5)
}

fn block() -> impl Strategy<Value = Block> {
    para()
        .prop_map(Block::Para)
        .prop_recursive(6, 24, 3, |inner| {
            prop::collection::vec(
                prop::collection::vec(
                    (1u8..4, 0u8..3, prop::collection::vec(inner.clone(), 1..3))
                        .prop_map(|(span, vm, content)| Cell { span, vm, content }),
                    1..3,
                ),
                1..3,
            )
            .prop_map(Block::Table)
        })
}

fn top() -> impl Strategy<Value = Top> {
    prop_oneof![
        5 => block().prop_map(Top::B),
        1 => (para(), text(), text(), para()).prop_map(|(a, m, n, b)| Top::Split(a, m, n, b)),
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

fn fld(part: &str) -> String {
    run(&format!(r#"<w:fldChar w:fldCharType="{part}"/>"#))
}

fn instr(i: &str) -> String {
    run(&format!(
        r#"<w:instrText xml:space="preserve"> {i} </w:instrText>"#
    ))
}

fn field(i: &str, result: &str, simple: bool) -> String {
    if simple {
        format!(
            r#"<w:fldSimple w:instr="{i}">{}</w:fldSimple>"#,
            t(result, false)
        )
    } else {
        format!(
            "{}{}{}{}{}",
            fld("begin"),
            instr(i),
            fld("separate"),
            t(result, false),
            fld("end")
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
        Simple::Nested(a, b) => format!(
            "{}{}{}{}{}{}",
            fld("begin"),
            instr("REF _Ref2"),
            fld("separate"),
            t(a, false),
            field("PAGE", b, false),
            fld("end")
        ),
        Simple::Sym(c) => run(&format!(r#"<w:sym w:font="Arial" w:char="{c:04X}"/>"#)),
        Simple::Alt(a, b, understood) => {
            let req = if *understood { "w14" } else { "wps" };
            format!(
                r#"<mc:AlternateContent><mc:Choice Requires="{req}">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
                t(a, false),
                t(b, false)
            )
        }
    }
}

fn simple_text(s: &Simple) -> String {
    match s {
        Simple::Text(x, _) | Simple::PageField(x, _) | Simple::OtherField(x, _) => effective(x),
        Simple::Tab => "\t".into(),
        Simple::Br | Simple::PageBr => "\n".into(),
        Simple::Nested(a, b) => effective(a) + &effective(b),
        Simple::Sym(c) => char::from_u32(*c).unwrap().to_string(),
        Simple::Alt(a, b, understood) => effective(if *understood { a } else { b }),
    }
}

fn piece_xml(p: &Piece) -> String {
    let mut inner: String = p.1.iter().map(simple_xml).collect();
    if matches!(p.0, Wrap::Del | Wrap::MoveFrom) {
        // В удалённом тексте Word пишет `w:delText`.
        inner = inner
            .replace("<w:t ", "<w:delText ")
            .replace("</w:t>", "</w:delText>");
    }
    match p.0 {
        Wrap::None => inner,
        Wrap::Hyperlink => format!(r#"<w:hyperlink r:id="rId10">{inner}</w:hyperlink>"#),
        Wrap::SmartTag => format!(r#"<w:smartTag w:uri="u" w:element="e">{inner}</w:smartTag>"#),
        Wrap::Sdt => format!("<w:sdt><w:sdtPr/><w:sdtContent>{inner}</w:sdtContent></w:sdt>"),
        Wrap::Ins => format!(r#"<w:ins w:id="1" w:author="a">{inner}</w:ins>"#),
        Wrap::Del => format!(r#"<w:del w:id="1" w:author="a">{inner}</w:del>"#),
        Wrap::MoveFrom => format!(r#"<w:moveFrom w:id="1" w:author="a">{inner}</w:moveFrom>"#),
        Wrap::MoveTo => format!(r#"<w:moveTo w:id="1" w:author="a">{inner}</w:moveTo>"#),
    }
}

/// Остаётся ли содержимое обёртки при режиме исправлений.
fn kept(w: Wrap, mode: TrackedChanges) -> bool {
    let rejected = mode == TrackedChanges::RejectAll;
    match w {
        Wrap::Ins | Wrap::MoveTo => !rejected,
        Wrap::Del | Wrap::MoveFrom => rejected,
        _ => true,
    }
}

fn para_xml(p: &[Piece]) -> String {
    format!("<w:p>{}</w:p>", p.iter().map(piece_xml).collect::<String>())
}

fn para_text(p: &[Piece], mode: TrackedChanges) -> String {
    p.iter()
        .filter(|x| kept(x.0, mode))
        .flat_map(|x| x.1.iter())
        .map(simple_text)
        .collect()
}

fn block_xml(x: &Block) -> String {
    match x {
        Block::Para(p) => para_xml(p),
        Block::Table(rows) => {
            let mut out =
                String::from("<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"1000\"/></w:tblGrid>");
            for row in rows {
                out += "<w:tr>";
                for c in row {
                    let vm = match c.vm {
                        0 => "",
                        1 => r#"<w:vMerge w:val="restart"/>"#,
                        _ => "<w:vMerge/>",
                    };
                    out += &format!(
                        r#"<w:tc><w:tcPr><w:gridSpan w:val="{}"/>{vm}</w:tcPr>"#,
                        c.span
                    );
                    for b in &c.content {
                        out += &block_xml(b);
                    }
                    out += "</w:tc>";
                }
                out += "</w:tr>";
            }
            out + "</w:tbl>"
        }
    }
}

fn block_expected(x: &Block, mode: TrackedChanges, out: &mut Vec<String>) {
    match x {
        Block::Para(p) => out.push(para_text(p, mode)),
        Block::Table(rows) => {
            for row in rows {
                for c in row {
                    for b in &c.content {
                        block_expected(b, mode, out);
                    }
                }
            }
        }
    }
}

fn document(tops: &[Top]) -> (String, impl Fn(TrackedChanges) -> Vec<String> + '_) {
    let mut xml = String::new();
    for x in tops {
        match x {
            Top::B(b) => xml += &block_xml(b),
            Top::Split(a, mid, mid2, b) => {
                xml += &format!(
                    "<w:p>{}{}{}{}{}</w:p>",
                    a.iter().map(piece_xml).collect::<String>(),
                    fld("begin"),
                    instr("REF _Ref3"),
                    fld("separate"),
                    t(mid, false)
                );
                xml += &format!(
                    "<w:p>{}{}{}</w:p>",
                    t(mid2, false),
                    fld("end"),
                    b.iter().map(piece_xml).collect::<String>()
                );
            }
        }
    }
    let expected = move |mode| {
        let mut out = Vec::new();
        for x in tops {
            match x {
                Top::B(b) => block_expected(b, mode, &mut out),
                Top::Split(a, mid, mid2, b) => {
                    out.push(para_text(a, mode) + &effective(mid));
                    out.push(effective(mid2) + &para_text(b, mode));
                }
            }
        }
        out
    };
    (xml, expected)
}

fn all_text_nfc_and_clean(blocks: &[SourceBlock]) -> bool {
    blocks.iter().all(|b| match b {
        SourceBlock::Paragraph(p) => p.content.iter().all(|i| match i {
            Inline::Text { text, .. } => {
                !text.is_empty()
                    && nfc(text) == *text
                    && !text
                        .chars()
                        .any(|c| c < ' ' || ('\u{7F}'..='\u{9F}').contains(&c))
            }
            _ => true,
        }),
        SourceBlock::Table(t) => t
            .rows
            .iter()
            .all(|r| r.cells.iter().all(|c| all_text_nfc_and_clean(&c.content))),
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Текст всех абзацев (в том числе в ячейках, при исправлениях и составных полях)
    /// сохраняется без потерь и в том же порядке; текст — NFC без управляющих символов.
    #[test]
    fn paragraph_text_is_preserved(
        tops in prop::collection::vec(top(), 0..6),
        mode in prop_oneof![
            Just(TrackedChanges::Fail),
            Just(TrackedChanges::AcceptAll),
            Just(TrackedChanges::RejectAll)
        ],
    ) {
        let (xml, expected) = document(&tops);
        let d = Docx::new(&xml).link("rId10", "https://example.org/");
        let i = read_docx(
            &d.build(),
            &DocxReadOptions { tracked_changes: mode, ..DocxReadOptions::default() },
        ).unwrap();
        // Сравнение с точностью до NFC: комбинируемый знак в начале фрагмента с другой разметкой
        // остаётся отдельным фрагментом, и склейка при сравнении — только по тексту.
        let got: Vec<String> = texts(&i.source).iter().map(|s| nfc(s)).collect();
        let want: Vec<String> = expected(mode).iter().map(|s| nfc(s)).collect();
        prop_assert_eq!(got, want);
        prop_assert!(all_text_nfc_and_clean(&i.source.blocks));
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
    "w:trPr",
    "w:cellIns",
    "w:sym",
    "w:pgSz",
    "w:pgMar",
    "w:footnoteReference",
    "w:endnoteReference",
    "w:pPrChange",
    "w:rPrChange",
    "w:tcPrChange",
    "w:cellDel",
    "w:cellMerge",
    "w:tblGridChange",
    "w:sectPrChange",
    "w:headerReference",
    "w:pict",
    "w:object",
    "w:moveFrom",
    "w:moveTo",
];

const ATTRS: &str = r#" w:val="7" w:id="1" w:w="3000" w:h="4000" w:name="_rdkp_0a1b2c3d111142228333444455556666" w:fldCharType="begin" w:char="F0B7" Requires="w14" w:type="default" r:id="rIdH1" r:embed="rIdH1""#;

fn wrap_document(body: &str) -> Vec<u8> {
    Docx::new("").build_with_document(&format!(
        r#"<w:document {} {} {} {}><w:body>{body}</w:body></w:document>"#,
        common::W,
        common::R,
        common::MC,
        common::W14
    ))
}

fn check_ok(bytes: &[u8]) -> Result<(), TestCaseError> {
    if let Ok(i) = read_docx(bytes, &DocxReadOptions::default()) {
        let codes: Vec<_> = i.warnings.iter().map(|w| w.code).collect();
        let mut s = codes.clone();
        s.sort();
        s.dedup();
        prop_assert_eq!(codes, s);
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct Node(&'static str, bool, String, Vec<Node>);

fn node() -> impl Strategy<Value = Node> {
    let leaf = (prop::sample::select(TAGS.to_vec()), any::<bool>(), text())
        .prop_map(|(t, a, s)| Node(t, a, s, vec![]));
    leaf.prop_recursive(8, 64, 4, |inner| {
        (
            prop::sample::select(TAGS.to_vec()),
            any::<bool>(),
            text(),
            prop::collection::vec(inner, 0..4),
        )
            .prop_map(|(t, a, s, c)| Node(t, a, s, c))
    })
}

fn render(n: &Node, out: &mut String) {
    let attrs = if n.1 { ATTRS } else { "" };
    out.push_str(&format!("<{}{attrs}>{}", n.0, esc(&n.2)));
    for c in &n.3 {
        render(c, out);
    }
    out.push_str(&format!("</{}>", n.0));
}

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
                _ => body += &format!("<{tag}{ATTRS}/>"),
            }
        }
        check_ok(&wrap_document(&body))?;
    }

    /// То же для сбалансированных деревьев: они доходят до глубины разбора (поля, таблицы,
    /// `sdt`, `mc:AlternateContent`), куда несбалансированная «каша» не проникает.
    #[test]
    fn balanced_tag_trees_never_panic(nodes in prop::collection::vec(node(), 0..6)) {
        let mut body = String::new();
        for n in &nodes {
            render(n, &mut body);
        }
        check_ok(&wrap_document(&body))?;
        // Внутри абзаца и ячейки тоже.
        let mut inner = String::new();
        for n in &nodes {
            render(n, &mut inner);
        }
        check_ok(&wrap_document(&format!("<w:p>{inner}</w:p>")))?;
        check_ok(&wrap_document(&format!("<w:tbl><w:tr><w:tc>{inner}</w:tc></w:tr></w:tbl>")))?;
    }
}

// ---------- S1-14: сноски, колонтитулы, метка абзаца ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Ins,
    Del,
}

#[derive(Debug, Clone)]
struct NotePara {
    text: String,
    /// Текст в `w:ins`/`w:del` целиком.
    wrap: Mark,
    /// Исправление метки абзаца.
    mark: Mark,
    /// Сноска, на которую ссылается абзац (внутри обёртки).
    note: Option<String>,
}

fn note_para() -> impl Strategy<Value = NotePara> {
    let mark = || {
        prop_oneof![
            3 => Just(Mark::None),
            1 => Just(Mark::Ins),
            1 => Just(Mark::Del),
        ]
    };
    (text(), mark(), mark(), prop::option::of(text())).prop_map(|(text, wrap, mark, note)| {
        NotePara {
            text,
            wrap,
            mark,
            note,
        }
    })
}

fn kept_mark(m: Mark, mode: TrackedChanges) -> bool {
    match (m, mode == TrackedChanges::RejectAll) {
        (Mark::None, _) => true,
        (Mark::Ins, rejected) => !rejected,
        (Mark::Del, rejected) => rejected,
    }
}

/// Абзац сливается со следующим: метка удалена (принятие) или вставлена (отклонение).
fn merges(m: Mark, mode: TrackedChanges) -> bool {
    match mode {
        TrackedChanges::RejectAll => m == Mark::Ins,
        _ => m == Mark::Del,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    /// Текст абзацев, сносок и колонтитулов сохраняется в режимах `Fail`/`AcceptAll`/`RejectAll`
    /// при исправлениях в тексте и в метке абзаца: абзацы с удалённой (при принятии) или
    /// вставленной (при отклонении) меткой сливаются со следующим; сноски идут в порядке ссылок
    /// и только на сохранившиеся ссылки.
    #[test]
    fn notes_headers_and_paragraph_marks_are_preserved(
        paras in prop::collection::vec(note_para(), 0..7),
        head in text(),
        foot in text(),
        mode in prop_oneof![
            Just(TrackedChanges::Fail),
            Just(TrackedChanges::AcceptAll),
            Just(TrackedChanges::RejectAll)
        ],
    ) {
        let mut body = String::new();
        let mut notes = String::new();
        for (i, p) in paras.iter().enumerate() {
            let mark = match p.mark {
                Mark::None => String::new(),
                Mark::Ins => r#"<w:pPr><w:rPr><w:ins w:id="1" w:author="a"/></w:rPr></w:pPr>"#.into(),
                Mark::Del => r#"<w:pPr><w:rPr><w:del w:id="1" w:author="a"/></w:rPr></w:pPr>"#.into(),
            };
            let tag = if p.wrap == Mark::Del { "delText" } else { "t" };
            let mut inner = format!(
                r#"<w:r><w:{tag} xml:space="preserve">{}</w:{tag}></w:r>"#,
                esc(&p.text)
            );
            if p.note.is_some() {
                inner += &format!(r#"<w:r><w:footnoteReference w:id="{}"/></w:r>"#, i + 1);
            }
            let inner = match p.wrap {
                Mark::None => inner,
                Mark::Ins => format!(r#"<w:ins w:id="2" w:author="a">{inner}</w:ins>"#),
                Mark::Del => format!(r#"<w:del w:id="2" w:author="a">{inner}</w:del>"#),
            };
            body += &format!("<w:p>{mark}{inner}</w:p>");
            if let Some(n) = &p.note {
                notes += &format!(
                    r#"<w:footnote w:id="{}"><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:footnote>"#,
                    i + 1,
                    esc(n)
                );
            }
        }
        body += r#"<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/><w:footerReference w:type="default" r:id="rIdF"/></w:sectPr>"#;
        let hp = |t: &str| format!(r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, esc(t));
        let d = Docx::new(&body)
            .footnotes(&notes)
            .hf("rIdH", "header", &hp(&head))
            .hf("rIdF", "footer", &hp(&foot));
        let i = read_docx(
            &d.build(),
            &DocxReadOptions { tracked_changes: mode, ..DocxReadOptions::default() },
        ).unwrap();

        // Ожидаемые абзацы тела: слияние по метке и уцелевшие ссылки.
        let mut want: Vec<String> = Vec::new();
        let mut want_notes: Vec<String> = Vec::new();
        let mut carry: Option<String> = None;
        for p in &paras {
            let mut text = carry.take().unwrap_or_default();
            if kept_mark(p.wrap, mode) {
                text += &effective(&p.text);
                if let Some(n) = &p.note {
                    want_notes.push(effective(n));
                }
            }
            if merges(p.mark, mode) {
                carry = Some(text);
            } else {
                want.push(text);
            }
        }
        if let Some(c) = carry {
            want.push(c);
        }
        let norm = |v: &[String]| v.iter().map(|s| nfc(s)).collect::<Vec<_>>();
        prop_assert_eq!(norm(&texts(&i.source)), norm(&want));
        let got_notes: Vec<String> = i.source.footnotes.iter()
            .map(|f| nfc(&common::texts(&rdk_model::SourceDocument {
                blocks: f.blocks.clone(),
                ..Default::default()
            }).concat()))
            .collect();
        prop_assert_eq!(got_notes, norm(&want_notes));
        // Колонтитулы — только у оставшихся разделов: без блоков раздела нет.
        prop_assert_eq!(i.source.headers_footers.len(), if want.is_empty() { 0 } else { 2 });
        let hf_text = |k: usize| nfc(&common::texts(&rdk_model::SourceDocument {
            blocks: i.source.headers_footers[k].blocks.clone(),
            ..Default::default()
        }).concat());
        if !want.is_empty() {
            prop_assert_eq!(hf_text(0), nfc(&effective(&head)));
            prop_assert_eq!(hf_text(1), nfc(&effective(&foot)));
        }
        prop_assert!(all_text_nfc_and_clean(&i.source.blocks));
        // Предупреждения: по одному на код, порядок по коду.
        let codes: Vec<_> = i.warnings.iter().map(|w| w.code).collect();
        let mut sorted = codes.clone();
        sorted.sort();
        sorted.dedup();
        prop_assert_eq!(codes, sorted);
        // Индексы блоков идут подряд по документу: тело, сноски, колонтитулы.
        let mut idx = Vec::new();
        let mut collect = |b: &[SourceBlock]| for x in b {
            if let SourceBlock::Paragraph(p) = x { idx.push(p.index) }
        };
        collect(&i.source.blocks);
        for f in &i.source.footnotes { collect(&f.blocks); }
        for h in &i.source.headers_footers { collect(&h.blocks); }
        prop_assert_eq!(idx.clone(), (0..u32::try_from(idx.len()).unwrap()).collect::<Vec<_>>());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// `sniff` не паникует на произвольных и обрезанных байтах (с настоящими сигнатурами и без).
    #[test]
    fn sniff_never_panics(
        head in prop::sample::select(vec![
            &b""[..], &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &b"\xFF\xD8\xFF"[..],
            &b"GIF89a"[..], &b"BM"[..], &b"\xD7\xCD\xC6\x9A"[..], &b"\x01\0\0\0"[..],
            &b"\x01\0\x09\0\0\x03"[..],
        ]),
        tail in prop::collection::vec(any::<u8>(), 0..200),
        cut in 0usize..220,
    ) {
        let mut v = head.to_vec();
        v.extend(tail);
        v.truncate(cut.min(v.len()));
        let _ = rdk_io_docx::image::sniff(&v);
    }
}
