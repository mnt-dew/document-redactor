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
