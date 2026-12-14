//! Сноски, колонтитулы, изображения, исправления, примечания (S1-14): фикстуры собираются в
//! тестах; ни одна потеря не проходит без `ImportWarning`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Docx, dump, p, texts};
use rdk_io_docx::image::{ImageError, MAX_IMAGE_BYTES, sniff};
use rdk_io_docx::{DocxError, DocxReadOptions, TrackedChanges, read_docx};
use rdk_model::{ImportWarningCode as C, Inline, SourceBlock, SourceParagraph};

fn import(d: &Docx) -> rdk_io_docx::DocxImport {
    import_mode(d, TrackedChanges::Fail)
}

fn import_mode(d: &Docx, m: TrackedChanges) -> rdk_io_docx::DocxImport {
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

fn codes(i: &rdk_io_docx::DocxImport) -> Vec<C> {
    i.warnings.iter().map(|w| w.code).collect()
}

fn paras(b: &[SourceBlock]) -> Vec<&SourceParagraph> {
    b.iter()
        .filter_map(|x| match x {
            SourceBlock::Paragraph(p) => Some(p),
            SourceBlock::Table(_) => None,
        })
        .collect()
}

const UUID_F: &str = "5d1c03a0-0000-4000-8000-0000000000f1";

// ---------- сноски ----------

fn note(id: i64, text: &str) -> String {
    format!(
        r#"<w:footnote w:id="{id}"><w:p><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> {text}</w:t></w:r></w:p></w:footnote>"#
    )
}

const SEPARATORS: &str = r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>"#;

fn fref(id: i64) -> String {
    format!(r#"<w:r><w:footnoteReference w:id="{id}"/></w:r>"#)
}

#[test]
fn footnotes_in_order_of_reference_separators_skipped() {
    let notes = format!("{SEPARATORS}{}{}", note(1, "первая"), note(2, "вторая"));
    let body = format!(
        "<w:p><w:r><w:t>а</w:t></w:r>{}</w:p><w:p><w:r><w:t>б</w:t></w:r>{}</w:p>",
        fref(2),
        fref(1)
    );
    let i = import(&Docx::new(&body).footnotes(&notes));
    let d = &i.source;
    assert_eq!(d.footnotes.len(), 2);
    assert_eq!(texts(d), ["а", "б"]);
    // Порядок — по ссылкам из тела: сначала «вторая».
    let t = |k: usize| common::plain(&paras(&d.footnotes[k].blocks)[0].content);
    assert_eq!(t(0), " вторая");
    assert_eq!(t(1), " первая");
    // Ссылки указывают на сноски.
    let refs: Vec<_> = paras(&d.blocks)
        .iter()
        .flat_map(|p| p.content.iter())
        .filter_map(|x| match x {
            Inline::FootnoteRef { id } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(refs, [d.footnotes[0].id, d.footnotes[1].id]);
    assert_ne!(d.footnotes[0].id, d.footnotes[1].id);
    // Номера блоков сквозные: тело, затем сноски.
    assert_eq!(paras(&d.blocks)[1].index, 1);
    assert_eq!(paras(&d.footnotes[0].blocks)[0].index, 2);
    assert_eq!(paras(&d.footnotes[1].blocks)[0].index, 3);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
}

#[test]
fn footnote_rdk_bookmark_gives_the_id() {
    let id = UUID_F.replace('-', "");
    let n = format!(
        r#"<w:footnote w:id="3"><w:p><w:bookmarkStart w:id="5" w:name="_rdkf_{id}"/><w:r><w:t>текст</w:t></w:r><w:bookmarkEnd w:id="5"/></w:p></w:footnote>"#
    );
    let i = import(&Docx::new(&format!("<w:p>{}</w:p>", fref(3))).footnotes(&n));
    assert_eq!(i.source.footnotes[0].id.to_string(), UUID_F);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
}

#[test]
fn endnotes_become_footnotes_with_warning() {
    let en = r#"<w:endnote w:id="1"><w:p><w:r><w:t>концевая</w:t></w:r></w:p></w:endnote>"#;
    let body = format!(
        "<w:p>{}{}</w:p>",
        fref(1),
        r#"<w:r><w:endnoteReference w:id="1"/></w:r>"#
    );
    let i = import(&Docx::new(&body).footnotes(&note(1, "обычная")).endnotes(en));
    assert_eq!(i.source.footnotes.len(), 2);
    assert_eq!(warn(&i, C::EndnotesAsFootnotes), 1);
    assert_eq!(codes(&i), [C::EndnotesAsFootnotes]);
}

#[test]
fn dangling_repeated_and_orphan_notes_warn() {
    let body = format!("<w:p>{}{}{}</w:p>", fref(1), fref(1), fref(9));
    let notes = format!("{}{}", note(1, "а"), note(2, "без ссылки"));
    let i = import(&Docx::new(&body).footnotes(&notes));
    assert_eq!(i.source.footnotes.len(), 1);
    // Повтор, висячая ссылка и сноска без ссылки.
    assert_eq!(warn(&i, C::UnknownContentDropped), 3);
}

#[test]
fn nested_note_reference_is_dropped_with_warning() {
    let n = format!(
        r#"<w:footnote w:id="1"><w:p><w:r><w:t>а</w:t></w:r>{}</w:p></w:footnote>"#,
        fref(1)
    );
    let i = import(&Docx::new(&format!("<w:p>{}</w:p>", fref(1))).footnotes(&n));
    assert_eq!(i.source.footnotes.len(), 1);
    assert_eq!(warn(&i, C::UnknownContentDropped), 1);
}

#[test]
fn deleted_reference_in_reject_and_accept_modes() {
    let body = format!(
        r#"<w:p><w:r><w:t>а</w:t></w:r><w:del w:id="1" w:author="x"><w:r>{}</w:r></w:del></w:p>"#,
        r#"<w:footnoteReference w:id="1"/>"#
    );
    let d = Docx::new(&body).footnotes(&note(1, "н"));
    let acc = import_mode(&d, TrackedChanges::AcceptAll);
    assert!(acc.source.footnotes.is_empty());
    // Сноска без ссылки пропала — об этом предупреждение.
    assert_eq!(
        codes(&acc),
        [C::TrackedChangesAccepted, C::UnknownContentDropped]
    );
    let rej = import_mode(&d, TrackedChanges::RejectAll);
    assert_eq!(rej.source.footnotes.len(), 1);
}

#[test]
fn notes_have_their_own_numbering_and_hyperlinks() {
    let n = r#"<w:footnote w:id="1"><w:p><w:hyperlink r:id="rIdL"><w:r><w:t>сайт</w:t></w:r></w:hyperlink></w:p></w:footnote>"#;
    let d = Docx::new(&format!("<w:p>{}</w:p>", fref(1)))
        .footnotes(n)
        .part_rel(
            "footnotes.xml",
            r#"<Relationship Id="rIdL" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/" TargetMode="External"/>"#,
        );
    let i = import(&d);
    let Inline::Text { link, .. } = &paras(&i.source.footnotes[0].blocks)[0].content[0] else {
        panic!()
    };
    assert_eq!(link.as_deref(), Some("https://example.org/"));
}

// ---------- колонтитулы ----------

fn sect(refs: &str, extra: &str) -> String {
    format!(r#"<w:sectPr>{refs}<w:pgSz w:w="11906" w:h="16838"/>{extra}</w:sectPr>"#)
}

const PAGE_FIELD: &str = r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>Стр. </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t> из </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>5</w:t></w:r></w:fldSimple></w:p>"#;

#[test]
fn headers_and_footers_by_kind_with_inheritance() {
    let body = format!(
        r#"{}<w:p><w:pPr>{}</w:pPr><w:r><w:t>конец раздела 1</w:t></w:r></w:p>{}<w:p><w:pPr>{}</w:pPr><w:r><w:t>конец 2</w:t></w:r></w:p>{}{}"#,
        p("раздел 1"),
        sect(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:headerReference w:type="first" r:id="rIdH2"/><w:footerReference w:type="default" r:id="rIdF1"/>"#,
            "<w:titlePg/>"
        ),
        p("раздел 2"),
        // Второй раздел: свой верхний default, остальное наследуется.
        sect(
            r#"<w:headerReference w:type="default" r:id="rIdH3"/><w:headerReference w:type="even" r:id="rIdH1"/>"#,
            ""
        ),
        p("раздел 3"),
        sect("", "") // третий — всё унаследовано
    );
    let d = Docx::new(&body)
        .hf("rIdH1", "header", &p("шапка 1"))
        .hf("rIdH2", "header", &p("шапка первой"))
        .hf("rIdH3", "header", &p("шапка 2"))
        .hf("rIdF1", "footer", PAGE_FIELD);
    let mut d = d;
    d.settings = Some(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:settings {}><w:evenAndOddHeaders/></w:settings>"#,
        common::W
    ));
    let i = import(&d);
    let s = &i.source;
    assert!(s.even_and_odd_headers);
    // Одна часть (rIdH1) разобрана один раз, хотя на неё ссылаются два раздела.
    assert_eq!(s.headers_footers.len(), 4);
    assert_eq!(s.sections.len(), 3);
    let (a, b, c) = (&s.sections[0], &s.sections[1], &s.sections[2]);
    assert!(a.title_page);
    assert_eq!(a.headers.default, Some(0));
    assert_eq!(a.headers.first, Some(1));
    assert_eq!(a.headers.even, None);
    assert_eq!(a.footers.default, Some(2));
    assert_eq!(b.headers.default, Some(3));
    assert_eq!(b.headers.first, Some(1)); // унаследовано
    assert_eq!(b.headers.even, Some(0));
    assert_eq!(b.footers, a.footers);
    assert_eq!(c.headers, b.headers);
    assert_eq!(c.footers, a.footers);
    // Поля PAGE и NUMPAGES — `Inline::Field`.
    let f = &paras(&s.headers_footers[2].blocks)[0].content;
    let kinds: Vec<_> = f
        .iter()
        .filter_map(|x| match x {
            Inline::Field { kind, result, .. } => Some((*kind, result.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            (rdk_model::FieldKind::Page, "1".to_owned()),
            (rdk_model::FieldKind::NumPages, "5".to_owned())
        ]
    );
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    insta::assert_snapshot!("headers_footers", dump(s));
}

#[test]
fn unreadable_header_references_warn() {
    let body = format!(
        "<w:p><w:r><w:t>а</w:t></w:r></w:p>{}",
        sect(
            r#"<w:headerReference w:type="default" r:id="rIdNo"/><w:headerReference w:type="first" r:id="rIdH"/>"#,
            ""
        )
    );
    // `rIdH` — связь есть, части нет; `rIdNo` — связи нет.
    let mut d = Docx::new(&body);
    d.rels.push((
        "rIdH".into(),
        "header".into(),
        "header-missing.xml".into(),
        false,
    ));
    let r = read_docx(&d.build(), &DocxReadOptions::default());
    // Отсутствующая часть — ошибка пакета (`corrupted`), как у любой связи с пустотой.
    match r {
        Ok(i) => assert!(warn(&i, C::PartUnreadable) >= 1),
        Err(e) => assert_eq!(e.code(), "corrupted"),
    }
}

#[test]
fn header_without_such_relationship_warns() {
    let body = format!(
        "<w:p><w:r><w:t>а</w:t></w:r></w:p>{}",
        sect(r#"<w:headerReference w:type="default" r:id="rIdNo"/>"#, "")
    );
    let i = import(&Docx::new(&body));
    assert_eq!(warn(&i, C::PartUnreadable), 1);
    assert_eq!(i.source.sections[0].headers.default, None);
}

#[test]
fn header_part_with_wrong_root_is_an_error() {
    let body = format!(
        "<w:p><w:r><w:t>а</w:t></w:r></w:p>{}",
        sect(r#"<w:headerReference w:type="default" r:id="rIdH"/>"#, "")
    );
    let d = Docx::new(&body).part("rIdH", "header", "h.xml", b"<a/>");
    let e = read_docx(&d.build(), &DocxReadOptions::default()).unwrap_err();
    assert_eq!(e.code(), "corrupted");
}

// ---------- изображения ----------

pub fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    v
}

fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    v.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    v.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 8]);
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    v
}

fn gif(w: u16, h: u16) -> Vec<u8> {
    let mut v = b"GIF89a".to_vec();
    v.extend_from_slice(&w.to_le_bytes());
    v.extend_from_slice(&h.to_le_bytes());
    v.extend_from_slice(&[0; 8]);
    v
}

fn bmp(w: u32, h: i32) -> Vec<u8> {
    let mut v = b"BM".to_vec();
    v.extend_from_slice(&[0; 12]);
    v.extend_from_slice(&40u32.to_le_bytes());
    v.extend_from_slice(&w.to_le_bytes());
    v.extend_from_slice(&h.to_le_bytes());
    v.extend_from_slice(&[0; 28]);
    v
}

fn emf() -> Vec<u8> {
    let mut v = 1u32.to_le_bytes().to_vec();
    v.extend_from_slice(&[0; 36]);
    v.extend_from_slice(b" EMF");
    v.extend_from_slice(&[0; 44]);
    v
}

fn wmf_placeable() -> Vec<u8> {
    let mut v = vec![0xD7, 0xCD, 0xC6, 0x9A];
    v.extend_from_slice(&[0; 20]);
    v
}

fn wmf_plain() -> Vec<u8> {
    vec![1, 0, 9, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

const DRAWING_NS: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;

fn drawing(
    rid: &str,
    extent: Option<(i64, i64)>,
    descr: &str,
    anchor: bool,
    extra: &str,
) -> String {
    let tag = if anchor { "wp:anchor" } else { "wp:inline" };
    let ext = extent.map_or(String::new(), |(x, y)| {
        format!(r#"<wp:extent cx="{x}" cy="{y}"/>"#)
    });
    format!(
        r#"<w:r><w:drawing {DRAWING_NS}><{tag}>{ext}<wp:docPr id="1" name="Рисунок 1" descr="{descr}"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:embed="{rid}"/>{extra}</pic:blipFill></pic:pic></a:graphicData></a:graphic></{tag}></w:drawing></w:r>"#
    )
}

fn images_of(i: &rdk_io_docx::DocxImport) -> Vec<(String, i32, i32, Option<String>)> {
    paras(&i.source.blocks)
        .iter()
        .flat_map(|p| p.content.iter())
        .filter_map(|x| match x {
            Inline::Image {
                asset,
                width,
                height,
                alt,
            } => Some((asset.to_string(), *width, *height, alt.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn inline_png_becomes_image_with_asset_and_alt() {
    let bytes = png(100, 50);
    let body = format!(
        "<w:p><w:r><w:t>до</w:t></w:r>{}<w:r><w:t>после</w:t></w:r></w:p>",
        drawing(
            "rIdI",
            Some((1_905_000, 952_500)),
            "Герб &amp; флаг",
            false,
            ""
        )
    );
    let i = import(&Docx::new(&body).image("rIdI", "image1.png", &bytes));
    let id = rdk_model::rdk::asset_id_for(&bytes, "png").unwrap();
    assert_eq!(
        images_of(&i),
        [(
            id.to_string(),
            1_905_000,
            952_500,
            Some("Герб & флаг".to_owned())
        )]
    );
    assert_eq!(i.assets.len(), 1);
    assert_eq!(i.assets[&id].bytes, bytes);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    // Текст вокруг сохранён, изображение между фрагментами.
    let ps = paras(&i.source.blocks);
    assert_eq!(common::inlines(&ps[0].content).matches('«').count(), 2);
}

#[test]
fn the_same_image_twice_is_one_asset_and_format_is_by_signature() {
    // Расширение части — .png, а содержимое — JPEG: формат по сигнатуре, имя — `.jpg`.
    let bytes = jpeg(640, 480);
    let body = format!(
        "<w:p>{}{}</w:p>",
        drawing("rIdA", None, "", false, ""),
        drawing("rIdB", None, "", false, "")
    );
    let i = import(
        &Docx::new(&body)
            .image("rIdA", "a.png", &bytes)
            .image("rIdB", "b.png", &bytes),
    );
    assert_eq!(i.assets.len(), 1);
    let imgs = images_of(&i);
    assert_eq!(imgs.len(), 2);
    assert!(imgs[0].0.ends_with(".jpg"));
    // Размер не задан в документе: пиксели при 96 dpi (1 пиксель = 9525 EMU).
    assert_eq!((imgs[0].1, imgs[0].2), (640 * 9525, 480 * 9525));
}

#[test]
fn all_supported_formats_are_stored_as_is() {
    for (bytes, ext) in [
        (png(2, 2), "png"),
        (jpeg(2, 2), "jpg"),
        (gif(2, 2), "gif"),
        (bmp(2, -2), "bmp"),
        (emf(), "emf"),
        (wmf_placeable(), "wmf"),
        (wmf_plain(), "wmf"),
    ] {
        assert_eq!(sniff(&bytes).unwrap().ext, ext);
        let body = format!(
            "<w:p>{}</w:p>",
            drawing("rIdI", Some((9525, 9525)), "", false, "")
        );
        let i = import(&Docx::new(&body).image("rIdI", "x.png", &bytes));
        assert_eq!(i.assets.len(), 1, "{ext}");
        assert!(i.assets.keys().next().unwrap().as_str().ends_with(ext));
        assert!(i.warnings.is_empty());
    }
}

#[test]
fn not_an_image_is_dropped_with_warning_whatever_the_extension() {
    let body = format!(
        "<w:p><w:r><w:t>а</w:t></w:r>{}</w:p>",
        drawing("rIdI", None, "", false, "")
    );
    for bytes in [
        b"MZ\x90\x00 not an image".to_vec(),
        b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
        Vec::new(),
        // Обрезанный PNG и нулевой размер.
        png(1, 1)[..20].to_vec(),
        png(0, 5),
    ] {
        let i = import(&Docx::new(&body).image("rIdI", "x.png", &bytes));
        assert!(i.assets.is_empty());
        assert!(images_of(&i).is_empty());
        assert_eq!(warn(&i, C::ObjectDropped), 1);
    }
}

#[test]
fn size_and_pixel_limits() {
    assert_eq!(sniff(&png(20_000, 20_000)), Err(ImageError::TooManyPixels));
    assert_eq!(sniff(&png(10_000, 10_000)).unwrap().ext, "png");
    assert_eq!(sniff(&jpeg(20_000, 20_000)), Err(ImageError::TooManyPixels));
    assert_eq!(sniff(&gif(60_000, 60_000)), Err(ImageError::TooManyPixels));
    assert_eq!(
        sniff(&bmp(100_000, 100_000)),
        Err(ImageError::TooManyPixels)
    );
    let mut big = png(1, 1);
    big.resize(MAX_IMAGE_BYTES + 1, 0);
    assert_eq!(sniff(&big), Err(ImageError::TooLarge));
    big.truncate(MAX_IMAGE_BYTES);
    assert!(sniff(&big).is_ok());
    // Через импорт: слишком большое по пикселям — предупреждение, не ошибка.
    let body = format!("<w:p>{}</w:p>", drawing("rIdI", None, "", false, ""));
    let i = import(&Docx::new(&body).image("rIdI", "x.png", &png(30_000, 30_000)));
    assert_eq!(warn(&i, C::ObjectDropped), 1);
    assert!(i.assets.is_empty());
}

#[test]
fn jpeg_without_size_is_rejected_and_garbage_before_sof_is_skipped() {
    // Одни заполняющие байты и нулевая длина сегмента: размера нет — не принимается.
    let mut v = vec![0xFF, 0xD8, 0xFF];
    v.extend(std::iter::repeat_n(0xFF, 10_000));
    assert_eq!(sniff(&v), Err(ImageError::Unknown));
    let v2 = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x00, 1, 2, 3];
    assert_eq!(sniff(&v2), Err(ImageError::Unknown));
    // Мусор между сегментами и огромный SOF: отвергается по пикселям, а не пропускается.
    let mut v3 = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0, 0];
    v3.extend_from_slice(&[1, 2, 3, 4, 5]);
    v3.extend_from_slice(&[
        0xFF, 0xC0, 0x00, 0x11, 8, 0xEA, 0x60, 0xEA, 0x60, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1,
    ]);
    assert_eq!(sniff(&v3), Err(ImageError::TooManyPixels));
}

#[test]
fn floating_image_becomes_inline_with_warning_and_extent_is_clamped() {
    let body = format!(
        "<w:p>{}</w:p>",
        drawing("rIdI", Some((9_000_000_000, -5)), "", true, "")
    );
    let i = import(&Docx::new(&body).image("rIdI", "x.png", &png(10, 10)));
    assert_eq!(warn(&i, C::FloatingObjectInlined), 1);
    assert_eq!(warn(&i, C::PropsClamped), 1);
    let img = &images_of(&i)[0];
    assert_eq!(img.1, 10 * rdk_model::mm(297));
    // Нулевой/отрицательный размер — из пикселей.
    assert_eq!(img.2, 10 * 9525);
}

#[test]
fn cropped_picture_warns_about_dropped_format() {
    let body = format!(
        "<w:p>{}</w:p>",
        drawing(
            "rIdI",
            Some((9525, 9525)),
            "",
            false,
            r#"<a:srcRect l="10000"/>"#
        )
    );
    let i = import(&Docx::new(&body).image("rIdI", "x.png", &png(1, 1)));
    assert_eq!(images_of(&i).len(), 1);
    assert_eq!(warn(&i, C::FormatDropped), 1);
}

#[test]
fn shapes_charts_and_missing_images_are_dropped_with_warning() {
    let shape = format!(
        r#"<w:r><w:drawing {DRAWING_NS}><wp:inline><wp:extent cx="9525" cy="9525"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"/></a:graphic></wp:inline></w:drawing></w:r>"#
    );
    let linked = r#"<w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><wp:inline><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:blipFill><a:blip r:link="rIdX"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#;
    let body = format!(
        "<w:p>{shape}</w:p><w:p>{linked}</w:p><w:p>{}</w:p><w:p>{}</w:p>",
        // Связи нет вовсе.
        drawing("rIdNone", None, "", false, ""),
        // Связь есть, части нет.
        drawing("rIdMissing", None, "", false, "")
    );
    let mut d = Docx::new(&body);
    d.rels.push((
        "rIdMissing".into(),
        "image".into(),
        "media/none.png".into(),
        false,
    ));
    match read_docx(&d.build(), &DocxReadOptions::default()) {
        Ok(i) => {
            assert_eq!(warn(&i, C::ObjectDropped), 4);
            assert!(images_of(&i).is_empty());
        }
        // Связь с отсутствующей частью пакет отвергает как повреждённый.
        Err(e) => assert_eq!(e.code(), "corrupted"),
    }
    let d = Docx::new(&body);
    let i = import(&d);
    assert_eq!(warn(&i, C::ObjectDropped), 4);
}

#[test]
fn vml_picture_and_ole_object() {
    let pict = r#"<w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><v:shape style="position:absolute;width:72pt;height:36pt" alt="Подпись"><v:imagedata r:id="rIdI" o:title="t"/></v:shape></w:pict></w:r>"#;
    let textbox = r#"<w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml"><v:shape style="width:1pt;height:1pt"><v:textbox><w:txbxContent><w:p/></w:txbxContent></v:textbox></v:shape></w:pict></w:r>"#;
    let ole =
        r#"<w:r><w:object><v:shape xmlns:v="urn:schemas-microsoft-com:vml"/></w:object></w:r>"#;
    let body = format!("<w:p>{pict}</w:p><w:p>{textbox}</w:p><w:p>{ole}</w:p>");
    let i = import(&Docx::new(&body).image("rIdI", "x.gif", &gif(3, 3)));
    assert_eq!(
        images_of(&i)
            .iter()
            .map(|x| (x.1, x.2, x.3.clone()))
            .collect::<Vec<_>>(),
        [(72 * 12_700, 36 * 12_700, Some("Подпись".to_owned()))]
    );
    assert_eq!(warn(&i, C::FloatingObjectInlined), 1);
    assert_eq!(warn(&i, C::ObjectDropped), 2);
}

#[test]
fn images_in_footnotes_and_headers_are_stored_too() {
    let n = format!(
        r#"<w:footnote w:id="1"><w:p>{}</w:p></w:footnote>"#,
        drawing("rIdN", Some((9525, 9525)), "", false, "")
    );
    let body = format!(
        "<w:p>{}</w:p>{}",
        fref(1),
        sect(r#"<w:headerReference w:type="default" r:id="rIdH"/>"#, "")
    );
    let d = Docx::new(&body)
        .footnotes(&n)
        .part_rel(
            "footnotes.xml",
            r#"<Relationship Id="rIdN" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/n.png"/>"#,
        )
        .image("rIdUnused", "n.png", &png(4, 4))
        .hf(
            "rIdH",
            "header",
            &format!("<w:p>{}</w:p>", drawing("rIdG", Some((9525, 9525)), "", false, "")),
        )
        .part_rel(
            "header-rIdH.xml",
            r#"<Relationship Id="rIdG" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/g.gif"/>"#,
        )
        .image("rIdUnused2", "g.gif", &gif(5, 5));
    let i = import(&d);
    assert_eq!(i.assets.len(), 2);
    assert!(i.warnings.is_empty(), "{:?}", i.warnings);
    let fnp = paras(&i.source.footnotes[0].blocks)[0];
    assert!(matches!(fnp.content[0], Inline::Image { .. }));
    let hp = paras(&i.source.headers_footers[0].blocks)[0];
    assert!(matches!(hp.content[0], Inline::Image { .. }));
}

// ---------- примечания ----------

#[test]
fn comments_are_dropped_with_warning_even_without_references() {
    let body = r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>в</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>"#;
    let i = import(&Docx::new(body));
    assert_eq!(warn(&i, C::CommentsDropped), 1);
    // Часть примечаний есть, ссылок в теле нет.
    let c = r#"<?xml version="1.0"?><w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#;
    let d = Docx::new(&p("а")).part("rIdC", "comments", "comments.xml", c.as_bytes());
    let i = import(&d);
    assert_eq!(warn(&i, C::CommentsDropped), 1);
    assert_eq!(texts(&i.source), ["а"]);
}

// ---------- mc:MustUnderstand ----------

#[test]
fn must_understand_with_unknown_namespace_is_unsupported_format() {
    let doc = |req: &str| {
        format!(
            r#"<w:document {} {} {} {} xmlns:zz="urn:unknown:ext" mc:Ignorable="zz"><w:body><w:p mc:MustUnderstand="{req}"><w:r><w:t>а</w:t></w:r></w:p></w:body></w:document>"#,
            common::W,
            common::R,
            common::MC,
            common::W14
        )
    };
    let d = Docx::default();
    let bad = read_docx(
        &d.build_with_document(&doc("zz")),
        &DocxReadOptions::default(),
    );
    match bad {
        Err(e @ DocxError::Unsupported(_)) => assert_eq!(e.code(), "unsupported_format"),
        other => panic!("{other:?}"),
    }
    // Неопределённый префикс — тоже непонятное.
    let bad = read_docx(
        &d.build_with_document(&doc("w14 qq")),
        &DocxReadOptions::default(),
    );
    assert!(matches!(bad, Err(DocxError::Unsupported(_))));
    // Понятные пространства — можно.
    let ok = read_docx(
        &d.build_with_document(&doc("w14 w")),
        &DocxReadOptions::default(),
    )
    .unwrap();
    assert_eq!(texts(&ok.source), ["а"]);
}

#[test]
fn emf_and_wmf_sizes_come_from_headers() {
    let mut e = emf();
    e[8..12].copy_from_slice(&0i32.to_le_bytes());
    e[16..20].copy_from_slice(&99i32.to_le_bytes());
    e[20..24].copy_from_slice(&49i32.to_le_bytes());
    assert_eq!(sniff(&e).unwrap().pixels, Some((100, 50)));
    e[16..20].copy_from_slice(&200_000i32.to_le_bytes());
    e[20..24].copy_from_slice(&200_000i32.to_le_bytes());
    assert_eq!(sniff(&e), Err(ImageError::TooManyPixels));
    // WMF: bbox 0..1440 × 0..720 при 1440 единиц на дюйм = 96 × 48 пикселей.
    let mut w = wmf_placeable();
    w[10..12].copy_from_slice(&1440i16.to_le_bytes());
    w[12..14].copy_from_slice(&720i16.to_le_bytes());
    w[14..16].copy_from_slice(&1440u16.to_le_bytes());
    assert_eq!(sniff(&w).unwrap().pixels, Some((96, 48)));
    assert_eq!(sniff(&wmf_plain()).unwrap().pixels, None);
}

#[test]
fn reference_in_field_code_or_page_result_does_not_add_a_footnote() {
    let body = format!(
        r#"<w:p><w:fldSimple w:instr=" PAGE ">{}</w:fldSimple></w:p><w:p>{}</w:p>"#,
        fref(1),
        fref(2)
    );
    let notes = format!("{}{}", note(1, "в PAGE"), note(2, "обычная"));
    let i = import(&Docx::new(&body).footnotes(&notes));
    assert_eq!(i.source.footnotes.len(), 1);
    assert_eq!(
        common::plain(&paras(&i.source.footnotes[0].blocks)[0].content),
        " обычная"
    );
    // Сноска из PAGE и нет ссылки: одно предупреждение.
    assert_eq!(warn(&i, C::UnknownContentDropped), 1);
}

#[test]
fn temporary_footnote_ids_are_marked_and_bookmark_is_not_left_on_the_paragraph() {
    let id = UUID_F.replace('-', "");
    let with = format!(
        r#"<w:footnote w:id="3"><w:p><w:bookmarkStart w:id="5" w:name="_rdkf_{id}"/><w:r><w:t>текст</w:t></w:r></w:p></w:footnote>"#
    );
    let notes = format!("{with}{}", note(4, "без закладки"));
    let i = import(&Docx::new(&format!("<w:p>{}{}</w:p>", fref(3), fref(4))).footnotes(&notes));
    let (a, b) = (&i.source.footnotes[0], &i.source.footnotes[1]);
    assert!(!a.temporary && b.temporary);
    let p = paras(&a.blocks)[0];
    assert!(p.id_hint.is_none() && p.kind_hint.is_none() && p.bookmarks.is_empty());
}

#[test]
fn image_declared_over_the_limit_is_dropped_before_reading() {
    // Случайные байты не сжимаются: запись в архиве больше 32 МБ.
    let mut v = png(2, 2);
    let mut x = 0x1234_5678_9abc_def0u64;
    while v.len() < MAX_IMAGE_BYTES + 1024 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.extend_from_slice(&x.to_le_bytes());
    }
    let body = format!("<w:p>{}</w:p>", drawing("rIdI", None, "", false, ""));
    let i = import(&Docx::new(&body).image("rIdI", "big.png", &v));
    assert!(i.assets.is_empty());
    assert_eq!(warn(&i, C::ObjectDropped), 1);
}

#[test]
fn must_understand_is_not_checked_in_unselected_alternate_branches() {
    let body = |choice_req: &str| {
        format!(
            r#"<w:p><w:r><mc:AlternateContent><mc:Choice Requires="{choice_req}"><w:t mc:MustUnderstand="zz">а</w:t></mc:Choice><mc:Fallback><w:t>б</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p>"#
        )
    };
    let doc = |b: &str| {
        format!(
            r#"<w:document {} {} {} {} xmlns:zz="urn:unknown:ext"><w:body>{b}</w:body></w:document>"#,
            common::W,
            common::R,
            common::MC,
            common::W14
        )
    };
    let d = Docx::default();
    // Choice не принят (wps не понимаем): внутри него требование не проверяется.
    let ok = read_docx(
        &d.build_with_document(&doc(&body("wps"))),
        &DocxReadOptions::default(),
    )
    .unwrap();
    assert_eq!(texts(&ok.source), ["б"]);
    // Choice принят (w14): требование действует.
    let bad = read_docx(
        &d.build_with_document(&doc(&body("w14"))),
        &DocxReadOptions::default(),
    );
    assert!(matches!(bad, Err(DocxError::Unsupported(_))));
}

#[test]
fn headers_of_the_dropped_tail_section_are_not_read() {
    // Последний абзац закрывает раздел; хвостовой sectPr без блоков отбрасывается вместе с
    // его колонтитулами.
    let body = format!(
        r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>а</w:t></w:r></w:p>{}"#,
        sect("", ""),
        sect(r#"<w:headerReference w:type="default" r:id="rIdH"/>"#, "")
    );
    let i = import(&Docx::new(&body).hf("rIdH", "header", &p("шапка")));
    assert_eq!(i.source.sections.len(), 1);
    assert!(i.source.headers_footers.is_empty());
}
