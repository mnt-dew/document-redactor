//! Безопасное чтение XML (S1-10, ADR-0005 п. 6).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use rdk_io_docx::error::XmlError;
use rdk_io_docx::xml::{XmlEvent, XmlReader, decode_xml, map_strict};

fn events(xml: &str) -> Result<Vec<XmlEvent>, XmlError> {
    let mut r = XmlReader::new(xml);
    let mut v = Vec::new();
    while let Some(e) = r.next_event()? {
        v.push(e);
    }
    Ok(v)
}

fn text_of(xml: &str) -> Result<(String, u32), XmlError> {
    let mut r = XmlReader::new(xml);
    let mut s = String::new();
    while let Some(e) = r.next_event()? {
        if let XmlEvent::Text(t) = e {
            s.push_str(&t);
        }
    }
    Ok((s, r.invalid_chars_removed()))
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

#[test]
fn namespaces_by_uri_not_prefix() {
    let ev = events(r#"<x:p xmlns:x="http://schemas.openxmlformats.org/wordprocessingml/2006/main" x:val="1"/>"#).unwrap();
    let XmlEvent::Start(e) = &ev[0] else { panic!() };
    assert!(e.is(W, "p"));
    assert_eq!(e.attr(W, "val"), Some("1"));
    assert_eq!(ev[1], XmlEvent::End);
}

#[test]
fn strict_namespaces_mapped() {
    let ev = events(
        r#"<w:p xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main"
            xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships" r:id="a"/>"#,
    )
    .unwrap();
    let XmlEvent::Start(e) = &ev[0] else { panic!() };
    assert!(e.is(W, "p"));
    assert_eq!(
        e.attr(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "id"
        ),
        Some("a")
    );
    assert_eq!(
        map_strict("http://purl.oclc.org/ooxml/drawingml/main").0,
        "http://schemas.openxmlformats.org/drawingml/2006/main"
    );
    assert_eq!(
        map_strict("http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument").0,
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
    );
    assert!(!map_strict("urn:other").1);
}

#[test]
fn doctype_rejected_even_with_entities() {
    let xml = r#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY lol "lol"><!ENTITY lol2 "&lol;&lol;">]><a>&lol2;</a>"#;
    assert_eq!(events(xml), Err(XmlError::Doctype));
    assert_eq!(events("<!DOCTYPE a><a/>"), Err(XmlError::Doctype));
}

#[test]
fn only_standard_entities() {
    assert_eq!(
        text_of("<a>&lt;&gt;&amp;&quot;&apos;&#65;&#x42;</a>")
            .unwrap()
            .0,
        "<>&\"'AB"
    );
    assert_eq!(text_of("<a>&nbsp;</a>"), Err(XmlError::BadEntity));
    assert_eq!(text_of("<a>&#99999999999;</a>"), Err(XmlError::BadEntity));
    assert_eq!(text_of("<a>&#;</a>"), Err(XmlError::BadEntity));
    let r = events(r#"<a b="&foo;"/>"#);
    assert_eq!(r, Err(XmlError::BadEntity));
}

#[test]
fn invalid_chars_removed_and_counted() {
    let (t, n) = text_of("<a>a&#0;b&#x1;c&#xD800;d&#xFFFF;e\u{1}f</a>").unwrap();
    assert_eq!(t, "abcdef");
    assert_eq!(n, 5);
    let ev = events(r#"<a v="x&#0;y"/>"#).unwrap();
    let XmlEvent::Start(e) = &ev[0] else { panic!() };
    assert_eq!(e.attr("", "v"), Some("xy"));
}

#[test]
fn eol_normalized_cdata_included() {
    assert_eq!(
        text_of("<a>x\r\ny\rz<![CDATA[<k>]]></a>").unwrap().0,
        "x\ny\nz<k>"
    );
}

#[test]
fn depth_limit_no_stack_overflow() {
    let deep = "<a>".repeat(10_000);
    assert_eq!(events(&deep), Err(XmlError::TooDeep));
    // Ровно на пределе — проходит.
    let ok = format!("{}{}", "<a>".repeat(256), "</a>".repeat(256));
    assert!(events(&ok).is_ok());
    let over = format!("{}{}", "<a>".repeat(257), "</a>".repeat(257));
    assert_eq!(events(&over), Err(XmlError::TooDeep));
}

#[test]
fn attribute_limits() {
    let many: String = (0..129).map(|i| format!(" a{i}=\"1\"")).collect();
    assert_eq!(
        events(&format!("<a{many}/>")),
        Err(XmlError::TooManyAttributes)
    );
    let ok: String = (0..128).map(|i| format!(" a{i}=\"1\"")).collect();
    assert!(events(&format!("<a{ok}/>")).is_ok());
    let long = "x".repeat(64 * 1024 + 1);
    assert_eq!(
        events(&format!("<a v=\"{long}\"/>")),
        Err(XmlError::AttributeTooLong)
    );
    assert_eq!(events(r#"<a b="1" b="2"/>"#), Err(XmlError::Malformed));
}

#[test]
fn text_node_limit() {
    let big = "x".repeat(4 * 1024 * 1024 + 1);
    assert_eq!(events(&format!("<a>{big}</a>")), Err(XmlError::TextTooLong));
}

#[test]
fn malformed_inputs_are_errors_not_panics() {
    for bad in [
        "",
        "<a>",
        "<a></b>",
        "</a>",
        "<a/><b/>",
        "text",
        "<a/>text",
        "<p:a/>",
        "<a b=1/>",
        "<a",
        "<a><!-- x",
        "<?xml version=\"1.0\"?>",
    ] {
        assert!(events(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn encodings() {
    assert_eq!(decode_xml(b"\xEF\xBB\xBF<a/>").unwrap(), "<a/>");
    let mut le = vec![0xFF, 0xFE];
    le.extend("<a>я</a>".encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(decode_xml(&le).unwrap(), "<a>я</a>");
    let mut be = vec![0xFE, 0xFF];
    be.extend("<a/>".encode_utf16().flat_map(u16::to_be_bytes));
    assert_eq!(decode_xml(&be).unwrap(), "<a/>");
    assert_eq!(decode_xml(b"<a>\xFF</a>"), Err(XmlError::Malformed));
    assert_eq!(
        events(r#"<?xml version="1.0" encoding="windows-1251"?><a/>"#),
        Err(XmlError::UnsupportedEncoding)
    );
    assert!(events(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a/>"#).is_ok());
}

#[test]
fn error_codes() {
    use rdk_io_docx::DocxError;
    let e = |x| DocxError::Xml {
        error: x,
        part: None,
    };
    assert_eq!(e(XmlError::Doctype).code(), "corrupted");
    assert_eq!(e(XmlError::TooDeep).code(), "limits_exceeded");
    assert_eq!(
        e(XmlError::UnsupportedEncoding).code(),
        "unsupported_format"
    );
}

#[test]
fn xmlns_attack_is_rejected_fast() {
    let t = std::time::Instant::now();
    // 100 000 объявлений в одном элементе.
    let decls: String = (0..100_000)
        .map(|i| format!(" xmlns:p{i}=\"u{i}\""))
        .collect();
    assert_eq!(
        events(&format!("<a{decls}/>")),
        Err(XmlError::TooManyAttributes)
    );
    // Вложенные элементы с 128 объявлениями каждый: суммарный стек ограничен.
    let d: String = (0..128).map(|i| format!(" xmlns:p{i}=\"u\"")).collect();
    let nested: String = (0..64).map(|_| format!("<a{d}>")).collect();
    assert_eq!(events(&nested), Err(XmlError::TooManyAttributes));
    // 300 000 элементов под одним корнем с объявлениями на корне.
    let body = "<b p0:x=\"1\"/>".repeat(300_000);
    let doc = format!("<a{d}>{body}</a>");
    assert!(events(&doc).is_ok());
    assert!(t.elapsed().as_secs() < 10, "{:?}", t.elapsed());
}

#[test]
fn text_limit_covers_whole_node_across_references() {
    let one = format!("<a>x{}</a>", "&amp;".repeat(10));
    assert_eq!(events(&one).unwrap().len(), 3);
    let big = format!("<a>{}</a>", "&amp;".repeat(4 * 1024 * 1024 + 1));
    assert_eq!(events(&big), Err(XmlError::TextTooLong));
    let ok = format!("<a>{}</a>", "&amp;".repeat(4 * 1024 * 1024));
    assert!(events(&ok).is_ok());
    // CDATA + текст + ссылки склеиваются в один узел
    let ev = events("<a>1<![CDATA[2]]>&#51;4</a>").unwrap();
    assert_eq!(ev[1], XmlEvent::Text("1234".into()));
}

#[test]
fn lookup_prefix_reports_in_scope_uri() {
    let mut r = XmlReader::new(
        r#"<a xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" xmlns="urn:d"><b xmlns:w="urn:inner"><c/></b><d/></a>"#,
    );
    assert_eq!(r.lookup_prefix("w"), None);
    r.next_event().unwrap(); // <a>
    assert_eq!(r.lookup_prefix("w"), Some(W));
    assert_eq!(r.lookup_prefix(""), Some("urn:d"));
    assert!(r.lookup_prefix("q").is_none());
    r.next_event().unwrap(); // <b>
    assert_eq!(r.lookup_prefix("w"), Some("urn:inner"));
    r.next_event().unwrap(); // <c>
    r.next_event().unwrap(); // </c>
    r.next_event().unwrap(); // </b>
    assert_eq!(r.lookup_prefix("w"), Some(W));
    assert_eq!(
        r.lookup_prefix("xml"),
        Some("http://www.w3.org/XML/1998/namespace")
    );
}

#[test]
fn strict_exceptions() {
    let t = |s: &str| map_strict(s).0.into_owned();
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/extendedProperties"),
        "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"
    );
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/customProperties"),
        "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties"
    );
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties"),
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties"
    );
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/relationships/customProperties"),
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties"
    );
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/relationships/customXml"),
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml"
    );
    assert_eq!(
        t("http://purl.oclc.org/ooxml/officeDocument/math"),
        "http://schemas.openxmlformats.org/officeDocument/2006/math"
    );
}

#[test]
fn namespace_declaration_errors() {
    assert_eq!(events(r#"<a xmlns:p=""/>"#), Err(XmlError::Malformed));
    assert_eq!(
        events(r#"<a xmlns:xml="urn:x"/>"#),
        Err(XmlError::Malformed)
    );
    assert_eq!(
        events(r#"<a xmlns:xmlns="urn:x"/>"#),
        Err(XmlError::Malformed)
    );
    assert_eq!(
        events(r#"<a xmlns:q="http://www.w3.org/XML/1998/namespace"/>"#),
        Err(XmlError::Malformed)
    );
    assert!(events(r#"<a xmlns:xml="http://www.w3.org/XML/1998/namespace" xmlns=""/>"#).is_ok());
    // два префикса одного URI — повторный атрибут
    assert_eq!(
        events(r#"<a xmlns:p="u" xmlns:q="u" p:x="1" q:x="2"/>"#),
        Err(XmlError::Malformed)
    );
    assert!(events(r#"<a xmlns:p="u" xmlns:q="v" p:x="1" q:x="2"/>"#).is_ok());
}

#[test]
fn namespace_uri_longer_than_256_bytes_rejected() {
    let ok = format!(r#"<a xmlns:p="{}"/>"#, "u".repeat(256));
    assert!(events(&ok).is_ok());
    let long = format!(r#"<a xmlns:p="{}"/>"#, "u".repeat(257));
    assert_eq!(events(&long), Err(XmlError::AttributeTooLong));
}
