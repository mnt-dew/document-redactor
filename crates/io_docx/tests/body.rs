//! Содержимое DOCX → `SourceDocument` (S1-13): фикстуры собираются в тестах.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Docx, W, dump, p, texts};
use rdk_io_docx::{DocxError, DocxReadOptions, TrackedChanges, read_docx};
use rdk_model::{ImportWarningCode as C, SourceBlock};

fn import(d: &Docx) -> rdk_io_docx::DocxImport {
    read_docx(&d.build(), &DocxReadOptions::default()).unwrap()
}

fn warn(i: &rdk_io_docx::DocxImport, code: C) -> u32 {
    i.warnings
        .iter()
        .find(|w| w.code == code)
        .map_or(0, |w| w.count)
}

const STYLES: &str = r#"
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:sz w:val="28"/></w:rPr></w:rPrDefault></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style>
<w:style w:type="character" w:default="1" w:styleId="a0"><w:name w:val="Default Paragraph Font"/></w:style>
<w:style w:type="paragraph" w:styleId="a4"><w:name w:val="Пункт"/><w:basedOn w:val="a"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Sub"><w:name w:val="Подпункт"/><w:basedOn w:val="a4"/><w:pPr><w:numPr><w:ilvl w:val="1"/></w:numPr></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="Custom"><w:name w:val="Мой стиль"/><w:basedOn w:val="Sub"/></w:style>
<w:style w:type="paragraph" w:styleId="Head"><w:name w:val="Заголовок раздела"/><w:basedOn w:val="a"/></w:style>
<w:style w:type="character" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style>
"#;

const NUMBERING: &str = r#"
<w:abstractNum w:abstractNumId="0">
  <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
  <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="russianLower"/><w:lvlText w:val="%2)"/><w:suff w:val="space"/></w:lvl>
</w:abstractNum>
<w:abstractNum w:abstractNumId="1">
  <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="&#xF0B7;"/></w:lvl>
</w:abstractNum>
<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
<w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>
"#;

#[test]
fn runs_marks_tabs_breaks() {
    let body = r#"<w:p><w:pPr><w:jc w:val="center"/><w:keepNext/></w:pPr>
<w:r><w:t>Привет, </w:t></w:r>
<w:r><w:rPr><w:b/><w:i/><w:sz w:val="32"/><w:color w:val="ff0000"/><w:vanish/></w:rPr><w:t xml:space="preserve">мир </w:t></w:r>
<w:r><w:tab/><w:t>после</w:t><w:br/><w:t>строка</w:t><w:br w:type="page"/><w:t>стр</w:t></w:r>
<w:r><w:t>мягкий</w:t><w:softHyphen/><w:t>пере</w:t><w:noBreakHyphen/><w:t>нос</w:t></w:r>
<w:r><w:rPr><w:rStyle w:val="Strong"/></w:rPr><w:t>стиль</w:t></w:r>
</w:p>"#;
    let i = import(&Docx::new(body).styles(STYLES));
    insta::assert_snapshot!("runs_marks_tabs_breaks", dump(&i.source));
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
}

#[test]
fn text_is_nfc_and_controls_are_removed() {
    // «и» + U+0306 (комбинируемая бревис) → «й»; C1 удаляется с предупреждением.
    let body = "<w:p><w:r><w:t>и\u{0306}\u{0085}x</w:t></w:r></w:p>";
    let i = import(&Docx::new(body));
    assert_eq!(texts(&i.source), ["йx"]);
    assert_eq!(warn(&i, C::InvalidCharsRemoved), 1);
}

#[test]
fn fields_hyperlinks_and_sdt() {
    let body = r#"
<w:p><w:r><w:t>Стр. </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>3</w:t></w:r></w:fldSimple><w:r><w:t> из </w:t></w:r>
 <w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:r><w:t>См. </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> REF _Ref123 \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>пункт 5</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:p><w:hyperlink r:id="rId10"><w:r><w:t>сайт</w:t></w:r></w:hyperlink><w:r><w:t> </w:t></w:r>
 <w:hyperlink r:id="rId11"><w:r><w:t>файл</w:t></w:r></w:hyperlink><w:r><w:t> </w:t></w:r>
 <w:hyperlink w:anchor="_Toc1"><w:r><w:t>якорь</w:t></w:r></w:hyperlink><w:r><w:t> </w:t></w:r>
 <w:hyperlink r:id="rId12"><w:r><w:t>почта</w:t></w:r></w:hyperlink><w:r><w:t> </w:t></w:r>
 <w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> HYPERLINK "https://example.org/a" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>поле-ссылка</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>
<w:sdt><w:sdtPr><w:alias w:val="x"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>в sdt</w:t></w:r></w:p></w:sdtContent></w:sdt>
<w:p><w:smartTag w:uri="u" w:element="e"><w:r><w:t>смарт</w:t></w:r></w:smartTag><w:sdt><w:sdtContent><w:r><w:t>-sdt</w:t></w:r></w:sdtContent></w:sdt></w:p>
"#;
    let d = Docx::new(body)
        .link("rId10", "http://example.com/?a=1&b=2")
        .link("rId11", "file://server/share/x.docx")
        .link("rId12", "mailto:a@example.com");
    let i = import(&d);
    insta::assert_snapshot!("fields_hyperlinks_sdt", dump(&i.source));
    assert_eq!(warn(&i, C::FieldResultOnly), 1);
    assert_eq!(warn(&i, C::UnsafeLinkDropped), 1);
}

#[test]
fn rdk_bookmarks_and_style_hints() {
    let id1 = "0a1b2c3d-1111-4222-8333-444455556666";
    let hex1 = id1.replace('-', "");
    let id2 = "0a1b2c3d-9999-4222-b333-444455556666";
    let hex2 = id2.replace('-', "");
    let body = format!(
        r#"
<w:p><w:bookmarkStart w:id="0" w:name="_rdks_{hex1}"/><w:bookmarkStart w:id="1" w:name="_rdkp_{hex2}"/><w:r><w:t>две закладки</w:t></w:r><w:bookmarkEnd w:id="1"/><w:bookmarkEnd w:id="0"/></w:p>
<w:p><w:bookmarkStart w:id="2" w:name="_rdk_{hex2}"/><w:r><w:t>повтор uuid</w:t></w:r></w:p>
<w:p><w:bookmarkStart w:id="3" w:name="_rdk_0a1b2c3d111142228333444455556667"/><w:r><w:t>прежний формат</w:t></w:r></w:p>
<w:p><w:bookmarkStart w:id="4" w:name="_rdkz_{hex1}"/><w:bookmarkStart w:id="5" w:name="_rdkp_0a1b2c3d111132228333444455556667"/><w:bookmarkStart w:id="6" w:name="_Toc123"/><w:r><w:t>чужие и неверные</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Head"/></w:pPr><w:r><w:t>раздел</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Unknown"/></w:pPr><w:r><w:t>нет стиля</w:t></w:r></w:p>
"#
    );
    let i = import(&Docx::new(&body).styles(STYLES));
    insta::assert_snapshot!("rdk_bookmarks_and_style_hints", dump(&i.source));
    assert_eq!(warn(&i, C::BookmarkDuplicate), 1);
}

#[test]
fn numbering_direct_style_and_bullets() {
    let body = r#"
<w:p><w:pPr><w:pStyle w:val="a4"/></w:pPr><w:r><w:t>пункт по стилю</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Sub"/></w:pPr><w:r><w:t>подпункт по стилю, basedOn пункта</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="Custom"/></w:pPr><w:r><w:t>стиль на базе Sub (numId от a4, ilvl от Sub)</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="a4"/></w:pPr><w:r><w:t>снова пункт</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="a4"/><w:numPr><w:numId w:val="0"/></w:numPr></w:pPr><w:r><w:t>номер снят</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr><w:r><w:t>маркер</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>прямой numPr</w:t></w:r></w:p>
<w:p><w:r><w:t>без номера</w:t></w:r></w:p>
"#;
    let i = import(&Docx::new(body).styles(STYLES).numbering(NUMBERING));
    insta::assert_snapshot!("numbering_direct_style_and_bullets", dump(&i.source));
}

#[test]
fn tables_span_vmerge_and_nesting() {
    fn tbl(depth: u32) -> String {
        if depth == 0 {
            return p("дно");
        }
        format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}{}</w:tc></w:tr></w:tbl>"#,
            p(&format!("ур{depth}")),
            tbl(depth - 1)
        )
    }
    let body = format!(
        r#"
<w:tbl><w:tblPr><w:tblStyle w:val="x"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="3000"/><w:gridCol w:w="4000"/></w:tblGrid>
 <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>{}</w:tc><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr>{}</w:tc></w:tr>
 <w:tr><w:tc>{}</w:tc><w:tc>{}</w:tc><w:tc><w:tcPr><w:vMerge/></w:tcPr>{}</w:tc></w:tr>
 <w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>{}</w:tc><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>
</w:tbl>
{}
{}"#,
        p("А"),
        p("Б"),
        p("В"),
        p("Г"),
        "<w:p/>",
        p("Д"),
        p("Е"),
        p("Ж лишняя"),
        p("после"),
        tbl(5),
    );
    let i = import(&Docx::new(&body));
    insta::assert_snapshot!("tables_span_vmerge_nesting", dump(&i.source));
    assert!(warn(&i, C::NestingTooDeep) >= 1);
    assert!(warn(&i, C::TableGridTrimmed) >= 1);
}

#[test]
fn sections_page_setup() {
    let body = format!(
        r#"{}<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="567" w:bottom="1134" w:left="1701" w:header="567" w:footer="400"/><w:titlePg/></w:sectPr></w:pPr><w:r><w:t>конец 1</w:t></w:r></w:p>
{}<w:p><w:pPr><w:sectPr><w:type w:val="continuous"/><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134" w:header="708" w:footer="708"/></w:sectPr></w:pPr></w:p>
{}<w:sectPr><w:type w:val="oddPage"/><w:pgSz w:w="1" w:h="1"/><w:pgMar w:top="900" w:right="900" w:bottom="900" w:left="900" w:header="-50" w:footer="708"/></w:sectPr>"#,
        p("а"),
        p("б"),
        p("в")
    );
    let i = import(&Docx::new(&body));
    insta::assert_snapshot!("sections_page_setup", dump(&i.source));
    for s in &i.source.sections {
        assert!(s.page.is_valid());
    }
}

#[test]
fn section_closed_by_last_paragraph_has_no_empty_tail() {
    let body = r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#;
    let i = import(&Docx::new(body));
    assert_eq!(i.source.sections.len(), 1);
    assert_eq!(i.source.sections[0].first_block, 0);
}

#[test]
fn values_are_clamped_with_warnings() {
    let body = r#"
<w:p><w:pPr><w:spacing w:line="9999" w:lineRule="auto" w:before="-5"/></w:pPr><w:r><w:t>а</w:t></w:r></w:p>
<w:p><w:pPr><w:spacing w:line="0" w:lineRule="atLeast"/></w:pPr><w:r><w:t>б</w:t></w:r></w:p>
<w:p><w:r><w:rPr><w:sz w:val="99999"/></w:rPr><w:t>в</w:t></w:r></w:p>
<w:p><w:hyperlink r:id="rId5"><w:r><w:t>tel</w:t></w:r></w:hyperlink></w:p>
"#;
    let i = import(&Docx::new(body).link("rId5", "tel:+79990000000"));
    insta::assert_snapshot!("values_clamped", dump(&i.source));
    assert!(warn(&i, C::PropsClamped) >= 3);
    assert_eq!(warn(&i, C::UnsafeLinkDropped), 1);
}

#[test]
fn alternate_content_picks_understood_branch() {
    let body = r#"
<w:p><mc:AlternateContent><mc:Choice Requires="w14"><w:r><w:t>выбор</w:t></w:r></mc:Choice><mc:Fallback><w:r><w:t>запас</w:t></w:r></mc:Fallback></mc:AlternateContent></w:p>
<w:p><mc:AlternateContent><mc:Choice Requires="wps"><w:r><w:t>непонятное</w:t></w:r></mc:Choice><mc:Fallback><w:r><w:t>запас</w:t></w:r></mc:Fallback></mc:AlternateContent></w:p>
<w:p><w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing/></mc:Choice><mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent><w:t>после</w:t></w:r></w:p>
"#;
    // `wps` не объявлен: префикс без объявления не понят — ветка Fallback.
    let i = import(&Docx::new(body));
    assert_eq!(texts(&i.source), ["выбор", "запас", "после"]);
    assert_eq!(warn(&i, C::ObjectDropped), 1);
}

#[test]
fn unsupported_content_is_never_dropped_silently() {
    let body = r#"
<w:p><w:r><w:t>а</w:t></w:r><w:r><w:drawing><wp:inline xmlns:wp="urn:x"/></w:drawing></w:r></w:p>
<w:p><w:r><w:t>б</w:t><w:footnoteReference w:id="2"/></w:r></w:p>
<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>в</w:t><w:commentReference w:id="0"/></w:r></w:p>
<w:p><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></w:p>
<w:altChunk r:id="rId9"/>
<w:p><w:r><w:t>г</w:t><w:lastRenderedPageBreak/><w:proofErr w:type="spellStart"/></w:r></w:p>
"#;
    let i = import(&Docx::new(body));
    assert_eq!(texts(&i.source), ["а", "б", "в", "", "г"]);
    assert_eq!(warn(&i, C::ObjectDropped), 3);
    assert_eq!(warn(&i, C::UnknownContentDropped), 1); // ссылка на сноску (S1-14)
    assert_eq!(warn(&i, C::CommentsDropped), 1);
}

#[test]
fn tracked_changes_modes() {
    let body = r#"<w:p><w:r><w:t>начало </w:t></w:r><w:ins w:id="1" w:author="a"><w:r><w:t>вставка </w:t></w:r></w:ins><w:del w:id="2" w:author="a"><w:r><w:delText>удалено </w:delText></w:r></w:del><w:r><w:t>конец</w:t></w:r></w:p>"#;
    let d = Docx::new(body).build();
    let run = |m| {
        read_docx(
            &d,
            &DocxReadOptions {
                tracked_changes: m,
                ..DocxReadOptions::default()
            },
        )
        .unwrap()
    };
    let fail = run(TrackedChanges::Fail);
    assert_eq!(fail.tracked_changes_found, 2);
    assert_eq!(texts(&fail.source), ["начало вставка конец"]);
    assert!(fail.warnings.is_empty());
    let acc = run(TrackedChanges::AcceptAll);
    assert_eq!(texts(&acc.source), ["начало вставка конец"]);
    assert_eq!(warn(&acc, C::TrackedChangesAccepted), 2);
    let rej = run(TrackedChanges::RejectAll);
    assert_eq!(texts(&rej.source), ["начало удалено конец"]);
    assert_eq!(warn(&rej, C::TrackedChangesRejected), 2);
}

#[test]
fn theme_by_relationship_only() {
    let theme = |font: &str| {
        format!(
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme name="x"><a:majorFont><a:latin typeface="Major"/></a:majorFont><a:minorFont><a:latin typeface="{font}"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#
        )
    };
    let body = r#"<w:p><w:r><w:rPr><w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi"/></w:rPr><w:t>т</w:t></w:r></w:p>"#;
    let mut d = Docx::new(body).styles(STYLES);
    // Связанная тема лежит не в `theme1.xml`; настоящий `theme1.xml` без связи игнорируется.
    d.theme = Some(("theme/other.xml".into(), theme("Arial")));
    d.loose
        .push(("word/theme/theme1.xml".into(), theme("Wrong")));
    let i = import(&d);
    insta::assert_snapshot!("theme_by_relationship", dump(&i.source));
    assert!(i.warnings.is_empty());

    // Повреждённая тема — «темы нет» и предупреждение, не провал импорта.
    let mut bad = Docx::new(body).styles(STYLES);
    bad.theme = Some(("theme/theme1.xml".into(), "<a:theme".into()));
    let i = import(&bad);
    assert_eq!(texts(&i.source), ["т"]);
    assert!(warn(&i, C::ThemeMissing) >= 1);
}

#[test]
fn compat_from_settings() {
    let mut d = Docx::new(&p("x"));
    d.settings = Some(format!(
        r#"<w:settings {W}><w:compat><w:doNotExpandShiftReturn/><w:compatSetting w:name="compatibilityMode" w:uri="x" w:val="15"/></w:compat></w:settings>"#
    ));
    let i = import(&d);
    assert!(i.source.compat.do_not_expand_shift_return);
    assert_eq!(i.source.compat.compatibility_mode, Some(15));
}

#[test]
fn warnings_unify_sources() {
    // Strict-пространство имён, нечисловое значение, дубль стиля, номер без `w:num`.
    let styles = r#"<w:style w:type="paragraph" w:styleId="a"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="a"><w:name w:val="Dup"/></w:style>"#;
    let body = r#"<w:p><w:pPr><w:numPr><w:numId w:val="77"/></w:numPr><w:ind w:left="12pt"/></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#;
    let i = import(&Docx::new(body).styles(styles).numbering(NUMBERING));
    assert_eq!(warn(&i, C::StyleDuplicate), 1);
    assert_eq!(warn(&i, C::NumMissing), 1);
    assert_eq!(warn(&i, C::BadValue), 1);
    // По одному предупреждению на код, в порядке кодов.
    let codes: Vec<_> = i.warnings.iter().map(|w| w.code).collect();
    let mut sorted = codes.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(codes, sorted);
}

#[test]
fn paragraph_limit_is_enforced() {
    let body = "<w:p/>".repeat(200_001);
    let d = Docx::new(&body).build();
    let err = read_docx(&d, &DocxReadOptions::default()).unwrap_err();
    assert!(matches!(err, DocxError::Limit(_)), "{err:?}");
    assert_eq!(err.code(), "limits_exceeded");
    let ok = Docx::new(&"<w:p/>".repeat(1000)).build();
    assert!(read_docx(&ok, &DocxReadOptions::default()).is_ok());
}

#[test]
fn paragraph_indexes_follow_document_order() {
    let body = format!(
        "{}<w:tbl><w:tr><w:tc>{}{}</w:tc></w:tr></w:tbl>{}",
        p("0"),
        p("2"),
        p("3"),
        p("4")
    );
    let i = import(&Docx::new(&body));
    let mut idx = Vec::new();
    for b in &i.source.blocks {
        match b {
            SourceBlock::Paragraph(p) => idx.push(p.index),
            SourceBlock::Table(t) => idx.push(t.index),
        }
    }
    assert_eq!(idx, [0, 1, 4]);
}

#[test]
fn malformed_document_is_an_error() {
    let d = Docx::new("");
    let bytes =
        d.build_with_document(r#"<w:document xmlns:w="x"><w:body><w:p></w:body></w:document>"#);
    assert!(read_docx(&bytes, &DocxReadOptions::default()).is_err());
    let bytes = d.build_with_document("<!DOCTYPE x><a/>");
    assert!(read_docx(&bytes, &DocxReadOptions::default()).is_err());
}

// ---------- правки по ревью ----------

/// Дешёвый ГПСЧ: плохо сжимаемые данные (иначе контейнер отвергнет «бомбу» раньше разбора).
fn noise(seed: &mut u64, n: usize) -> String {
    const A: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    (0..n)
        .map(|_| {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            char::from(A[usize::try_from(*seed >> 33).unwrap() % A.len()])
        })
        .collect()
}

#[test]
fn instr_text_is_linear() {
    let mut seed = 1u64;
    let mut body = String::from(r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#);
    // 3 млн символов кода поля в 20 000 кусках: прежний пересчёт длины был квадратичным.
    for _ in 0..20_000 {
        body += &format!(
            "<w:r><w:instrText>{}</w:instrText></w:r>",
            noise(&mut seed, 150)
        );
    }
    body += r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>итог</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let bytes = Docx::new(&body).build();
    let t = std::time::Instant::now();
    let i = read_docx(&bytes, &DocxReadOptions::default()).unwrap();
    assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
    assert_eq!(texts(&i.source), ["итог"]);
}

#[test]
fn too_many_atoms_is_limits_exceeded() {
    let mut seed = 7u64;
    let mut body = String::from("<w:p><w:r>");
    for _ in 0..1_000_100 {
        body += &format!(r#"<w:tab w:x="{}"/>"#, noise(&mut seed, 8));
    }
    body += "</w:r></w:p>";
    let bytes = Docx::new(&body).build();
    let err = read_docx(&bytes, &DocxReadOptions::default()).unwrap_err();
    assert!(
        matches!(err, DocxError::Limit(rdk_io_docx::ContentLimit::Atoms)),
        "{err:?}"
    );
    assert_eq!(err.code(), "limits_exceeded");
}

const ID_A: &str = "0a1b2c3d-1111-4222-8333-444455556666";
const ID_B: &str = "0a1b2c3d-2222-4222-8333-444455556666";

fn bm(k: char, id: &str) -> String {
    format!(
        r#"<w:bookmarkStart w:id="1" w:name="_rdk{k}_{}"/><w:bookmarkEnd w:id="1"/>"#,
        id.replace('-', "")
    )
}

#[test]
fn bookmarks_outside_paragraph_go_to_next_paragraph() {
    let body = format!(
        r#"{}{}<w:tbl><w:tblGrid><w:gridCol w:w="1000"/></w:tblGrid>{}<w:tr>{}<w:tc>{}<w:bookmarkStart w:id="9" w:name="_Toc1"/>{}</w:tc></w:tr></w:tbl>"#,
        bm('s', ID_A),
        p("после закладки в теле"),
        bm('b', ID_B),
        "<w:bookmarkStart w:id=\"7\" w:name=\"чужая\"/>",
        "",
        p("первый абзац таблицы")
    );
    let i = import(&Docx::new(&body));
    let SourceBlock::Paragraph(p0) = &i.source.blocks[0] else {
        panic!()
    };
    assert_eq!(p0.id_hint.map(|x| x.to_string()), Some(ID_A.to_owned()));
    assert_eq!(p0.kind_hint, Some(rdk_model::CeKind::Section));
    let SourceBlock::Table(t) = &i.source.blocks[1] else {
        panic!()
    };
    let SourceBlock::Paragraph(p1) = &t.rows[0].cells[0].content[0] else {
        panic!()
    };
    assert_eq!(p1.id_hint.map(|x| x.to_string()), Some(ID_B.to_owned()));
    assert_eq!(p1.kind_hint, Some(rdk_model::CeKind::Table));
}

#[test]
fn duplicate_bookmarks_are_kept_with_flag() {
    let body = format!(
        "<w:p>{}<w:r><w:t>а</w:t></w:r></w:p><w:p>{}{}<w:r><w:t>б</w:t></w:r></w:p>",
        bm('p', ID_A),
        bm('p', ID_A),
        bm('a', ID_B)
    );
    let i = import(&Docx::new(&body));
    let SourceBlock::Paragraph(p1) = &i.source.blocks[1] else {
        panic!()
    };
    assert_eq!(p1.bookmarks.len(), 2);
    assert!(p1.bookmarks[0].duplicate && !p1.bookmarks[1].duplicate);
    // Подсказка — последняя закладка, не являющаяся повтором.
    assert_eq!(p1.id_hint.map(|x| x.to_string()), Some(ID_B.to_owned()));
    assert_eq!(warn(&i, C::BookmarkDuplicate), 1);
}

#[test]
fn tracked_changes_in_properties_are_counted() {
    let body = r#"
<w:p><w:pPr><w:rPr><w:ins w:id="1" w:author="a"/></w:rPr></w:pPr><w:r><w:t>а</w:t></w:r></w:p>
<w:p><w:pPr><w:pPrChange w:id="2" w:author="a"><w:pPr/></w:pPrChange></w:pPr><w:r><w:rPr><w:rPrChange w:id="3" w:author="a"><w:rPr/></w:rPrChange></w:rPr><w:t>б</w:t></w:r></w:p>
<w:tbl><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr><w:trPr><w:ins w:id="4" w:author="a"/></w:trPr><w:tc><w:tcPr><w:cellIns w:id="5" w:author="a"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#;
    let i = import(&Docx::new(body));
    assert_eq!(i.tracked_changes_found, 5);
}

#[test]
fn sym_is_mapped_and_bad_sym_warns() {
    let body = r#"<w:p><w:r><w:sym w:font="Wingdings" w:char="F0FC"/><w:t>а</w:t><w:sym w:font="x" w:char="zz"/><w:sym w:font="x" w:char="0007"/></w:r></w:p>"#;
    let i = import(&Docx::new(body));
    assert_eq!(texts(&i.source), ["✓а"]);
    assert_eq!(warn(&i, C::UnknownContentDropped), 2);
}

#[test]
fn empty_tables_and_rows_are_dropped_with_warning() {
    let body = format!(
        r#"{}<w:tbl><w:tblGrid/></w:tbl><w:tbl><w:tblGrid><w:gridCol w:w="1"/></w:tblGrid><w:tr/><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        p("до"),
        p("в ячейке")
    );
    let i = import(&Docx::new(&body));
    assert_eq!(i.source.blocks.len(), 2);
    assert_eq!(texts(&i.source), ["до", "в ячейке"]);
    assert_eq!(warn(&i, C::EmptyTableDropped), 2);
}

#[test]
fn tail_without_body_sectpr_gets_a_section() {
    let body = format!(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:pPr><w:r><w:t>а</w:t></w:r></w:p>{}"#,
        p("хвост")
    );
    let i = import(&Docx::new(&body));
    assert_eq!(i.source.sections.len(), 2);
    assert_eq!(i.source.sections[1].first_block, 1);
    assert!(i.source.sections[1].page.is_valid());
}

#[test]
fn hyperlink_field_forms() {
    let field = |instr: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{instr}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>т</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let body = [
        field(r#" HYPERLINK https://a.example/x "#),
        field(r#" HYPERLINK \o "подсказка" https://b.example/ "#),
        field(r#" HYPERLINK \l "якорь" "#),
        field(r#" HYPERLINK "https://c.example/" \t "_blank" "#),
    ]
    .concat();
    let i = import(&Docx::new(&body));
    let links: Vec<_> = i
        .source
        .blocks
        .iter()
        .map(|b| match b {
            SourceBlock::Paragraph(p) => match &p.content[0] {
                rdk_model::Inline::Text { link, .. } => link.clone(),
                _ => panic!(),
            },
            SourceBlock::Table(_) => panic!(),
        })
        .collect();
    assert_eq!(
        links,
        [
            Some("https://a.example/x".to_owned()),
            Some("https://b.example/".to_owned()),
            None,
            Some("https://c.example/".to_owned())
        ]
    );
}

#[test]
fn field_spanning_paragraphs_warns() {
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> HYPERLINK "https://a.example/" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>один</w:t></w:r></w:p><w:p><w:r><w:t>два</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let i = import(&Docx::new(body));
    assert_eq!(texts(&i.source), ["один", "два"]);
    assert_eq!(warn(&i, C::FieldResultOnly), 1);
}

/// S1-15: прямой `w:outlineLvl` попадает в `SourceParagraph::outline_level` (9 и мусор — нет).
#[test]
fn outline_level_direct() {
    let body = r#"<w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>а</w:t></w:r></w:p>
<w:p><w:pPr><w:outlineLvl w:val="2"/></w:pPr><w:r><w:t>б</w:t></w:r></w:p>
<w:p><w:pPr><w:outlineLvl w:val="9"/></w:pPr><w:r><w:t>в</w:t></w:r></w:p>
<w:p><w:r><w:t>г</w:t></w:r></w:p>"#;
    let i = import(&Docx::new(body).styles(STYLES));
    let levels: Vec<Option<u8>> = i
        .source
        .blocks
        .iter()
        .filter_map(|b| match b {
            SourceBlock::Paragraph(p) => Some(p.outline_level),
            SourceBlock::Table(_) => None,
        })
        .collect();
    assert_eq!(levels, vec![Some(0), Some(2), Some(9), None]);
}

/// S1-15: `outlineLvl` стиля наследуется по `basedOn`; прямое значение перекрывает стиль.
#[test]
fn outline_level_from_style() {
    let styles = r#"<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="H1"><w:name w:val="H1"/><w:basedOn w:val="a"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style>
<w:style w:type="paragraph" w:styleId="H1b"><w:name w:val="H1b"/><w:basedOn w:val="H1"/></w:style>"#;
    let body = r#"<w:p><w:pPr><w:pStyle w:val="H1b"/></w:pPr><w:r><w:t>а</w:t></w:r></w:p>
<w:p><w:pPr><w:pStyle w:val="H1b"/><w:outlineLvl w:val="9"/></w:pPr><w:r><w:t>б</w:t></w:r></w:p>
<w:p><w:r><w:t>в</w:t></w:r></w:p>"#;
    let i = import(&Docx::new(body).styles(styles));
    let levels: Vec<Option<u8>> = i
        .source
        .blocks
        .iter()
        .filter_map(|b| match b {
            SourceBlock::Paragraph(p) => Some(p.outline_level),
            SourceBlock::Table(_) => None,
        })
        .collect();
    assert_eq!(levels, vec![Some(0), Some(9), None]);
}
