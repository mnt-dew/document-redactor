//! Пакет OPC: фикстуры собираются в тестах (без данных заказчика).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use rdk_io_docx::opc::{CT_WORD_MAIN, REL_OFFICE_DOCUMENT};
use rdk_io_docx::{DocxError, OpcProblem, Package, Target, UnsupportedFormat, XmlError};
use rdk_model::container::{Limits, Method, WriteEntry, write};

const CT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;

fn root_rels(ty: &str, target: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{ty}" Target="{target}"/></Relationships>"#
    )
}

const DOC: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Привет</w:t></w:r></w:p></w:body></w:document>"#;

const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image%201.png"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="http://example.com/" TargetMode="External"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="file://server/share/x.png" TargetMode="External"/></Relationships>"#;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let list: Vec<WriteEntry<'_>> = entries
        .iter()
        .map(|(n, d)| WriteEntry {
            name: n,
            data: d,
            method: Method::Deflated,
        })
        .collect();
    write(&list, &Limits::default()).unwrap()
}

fn word_docx() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
        ("word/_rels/document.xml.rels", DOC_RELS.as_bytes()),
        ("word/styles.xml", b"<w:styles xmlns:w=\"x\"/>"),
        ("word/media/image 1.png", b"\x89PNG"),
    ])
}

fn open(bytes: &[u8]) -> Result<Package<'_>, DocxError> {
    Package::open(bytes, &Limits::default())
}

#[test]
fn minimal_word_docx() {
    let bytes = word_docx();
    let mut p = open(&bytes).unwrap();
    assert_eq!(p.main_part(), "word/document.xml");
    assert!(!p.is_strict());
    assert_eq!(p.content_type("word/document.xml"), Some(CT_WORD_MAIN));
    assert!(
        p.content_type("/WORD/Styles.xml")
            .unwrap()
            .ends_with("styles+xml")
    );
    assert_eq!(p.content_type("word/media/image 1.png"), Some("image/png"));
    assert!(p.content_type("word/unknown.bin").is_none());
    let rels = p.relationships("word/document.xml").unwrap();
    assert_eq!(rels.len(), 4);
    assert_eq!(rels[0].target, Target::Internal("word/styles.xml".into()));
    // percent-кодирование раскрыто, имя — как в архиве
    assert_eq!(
        rels[1].target,
        Target::Internal("word/media/image 1.png".into())
    );
    // внешние цели не загружаются, только описываются
    assert!(matches!(rels[2].target, Target::External(_)));
    assert!(matches!(&rels[3].target, Target::External(t) if t.starts_with("file:")));
    assert_eq!(
        p.related(
            "word/document.xml",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"
        )
        .unwrap()
        .len(),
        1
    );
    assert!(p.relationships("word/styles.xml").unwrap().is_empty());
    let xml = p.read_xml_part("word/document.xml").unwrap();
    assert!(xml.contains("Привет"));
    assert_eq!(
        p.read_binary_part("word/media/image 1.png").unwrap(),
        b"\x89PNG"
    );
}

#[test]
fn main_part_by_relationship_not_by_name_and_case_insensitive() {
    let bytes = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes().to_vec().as_slice()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "/Word/Main.XML").as_bytes(),
        ),
        ("word/MAIN.xml", DOC.as_bytes()),
    ]);
    // Тип по умолчанию application/xml: это не документ Word.
    assert_eq!(
        open(&bytes).err(),
        Some(DocxError::Unsupported(UnsupportedFormat::NotWordDocument))
    );
    let ct = CT_XML.replace("/word/document.xml", "/WORD/main.xml");
    let bytes = zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "/Word/Main.XML").as_bytes(),
        ),
        ("word/MAIN.xml", DOC.as_bytes()),
    ]);
    let mut p = open(&bytes).unwrap();
    assert_eq!(p.main_part(), "word/MAIN.xml");
    assert!(p.read_xml_part("WORD/main.xml").unwrap().contains("w:body"));
}

#[test]
fn strict_package() {
    let ct = CT_XML;
    let rels = root_rels(
        "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument",
        "word/document.xml",
    );
    let bytes = zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    let p = open(&bytes).unwrap();
    assert!(p.is_strict());
    assert_eq!(p.main_part(), "word/document.xml");
}

#[test]
fn docm_is_unsupported() {
    let ct = CT_XML.replace(
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        "application/vnd.ms-word.document.macroEnabled.main+xml",
    );
    let bytes = zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
        ("word/vbaProject.bin", b"\xD0\xCF\x11\xE0"),
    ]);
    let Err(e) = open(&bytes) else { panic!() };
    assert_eq!(e, DocxError::Unsupported(UnsupportedFormat::MacroEnabled));
    assert_eq!(e.code(), "unsupported_format");
    assert!(e.to_string().contains(".docm"));
}

#[test]
fn template_accepted_macro_template_rejected() {
    let ct = CT_XML.replace("document.main+xml", "template.main+xml");
    let bytes = zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(open(&bytes).is_ok());
    let ct = CT_XML.replace(
        "wordprocessingml.document.main+xml",
        "wordprocessingml.template.macroEnabledTemplate.main+xml",
    );
    let bytes = zip(&[
        ("[Content_Types].xml", ct.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert_eq!(
        open(&bytes).err(),
        Some(DocxError::Unsupported(UnsupportedFormat::MacroEnabled))
    );
}

#[test]
fn ole_container_is_unsupported() {
    let mut ole = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole.extend(vec![0u8; 512]);
    let Err(e) = open(&ole) else { panic!() };
    assert_eq!(e, DocxError::Unsupported(UnsupportedFormat::OleContainer));
    assert_eq!(e.code(), "unsupported_format");
    assert!(e.to_string().contains("зашифрован"));
}

#[test]
fn not_zip_is_corrupted() {
    for junk in [&b""[..], b"hello", b"PK\x03\x04", &[0u8; 100][..]] {
        let Err(e) = open(junk) else { panic!() };
        assert_eq!(e.code(), "corrupted");
    }
}

#[test]
fn doctype_in_part_is_corrupted() {
    let doc_ct = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE Types [<!ENTITY a \"b\">]>{}",
        CT_XML.split_once("?>").unwrap().1
    );
    let bytes = zip(&[
        ("[Content_Types].xml", doc_ct.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    let Err(e) = open(&bytes) else { panic!() };
    assert!(matches!(
        e,
        DocxError::Xml {
            error: XmlError::Doctype,
            ..
        }
    ));
    assert_eq!(e.code(), "corrupted");

    // и в основной части — при чтении
    let bytes = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        ("_rels/.rels", root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes()),
        ("word/document.xml", b"<?xml version=\"1.0\"?><!DOCTYPE d [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><d>&x;</d>"),
    ]);
    let mut p = open(&bytes).unwrap();
    let text = p.read_xml_part("word/document.xml").unwrap();
    let mut r = rdk_io_docx::xml::XmlReader::new(&text);
    assert_eq!(r.next_event(), Err(XmlError::Doctype));
}

#[test]
fn deep_xml_part_is_limits_exceeded() {
    let deep = "<a>".repeat(10_000);
    let bytes = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", deep.as_bytes()),
    ]);
    let mut p = open(&bytes).unwrap();
    let text = p.read_xml_part("word/document.xml").unwrap();
    let mut r = rdk_io_docx::xml::XmlReader::new(&text);
    let err = loop {
        match r.next_event() {
            Ok(Some(_)) => {}
            Ok(None) => panic!("deep XML accepted"),
            Err(e) => break e,
        }
    };
    assert_eq!(err, XmlError::TooDeep);
    assert_eq!(
        DocxError::Xml {
            error: err,
            part: None
        }
        .code(),
        "limits_exceeded"
    );
}

#[test]
fn structure_errors() {
    let rels_ok = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml");
    // нет [Content_Types].xml
    let b = zip(&[
        ("_rels/.rels", rels_ok.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::MissingPart,
            ..
        })
    ));
    // нет связи officeDocument
    let b = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        (
            "_rels/.rels",
            root_rels("urn:other", "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::NoMainDocument,
            ..
        })
    ));
    // цель связи — отсутствующая часть
    let b = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        ("_rels/.rels", rels_ok.as_bytes()),
    ]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::MissingPart,
            ..
        })
    ));
    // выход выше корня, обратные слэши, внешняя основная часть
    for target in ["../../x.xml", "..\\x.xml", "word//document.xml", "%zz"] {
        let b = zip(&[
            ("[Content_Types].xml", CT_XML.as_bytes()),
            (
                "_rels/.rels",
                root_rels(REL_OFFICE_DOCUMENT, target).as_bytes(),
            ),
            ("word/document.xml", DOC.as_bytes()),
        ]);
        assert!(
            matches!(
                open(&b),
                Err(DocxError::Opc {
                    problem: OpcProblem::BadPartName,
                    ..
                })
            ),
            "{target}"
        );
    }
    let ext = rels_ok.replace(
        "Target=\"word/document.xml\"",
        "Target=\"http://x/\" TargetMode=\"External\"",
    );
    let b = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        ("_rels/.rels", ext.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(open(&b).is_err());
    // две связи officeDocument
    let two = rels_ok.replace("</Relationships>", &format!("<Relationship Id=\"rId2\" Type=\"{REL_OFFICE_DOCUMENT}\" Target=\"word/document.xml\"/></Relationships>"));
    let b = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        ("_rels/.rels", two.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::AmbiguousMainDocument,
            ..
        })
    ));
    // повтор Id
    let dup = rels_ok.replace(
        "</Relationships>",
        "<Relationship Id=\"rId1\" Type=\"urn:x\" Target=\"word/document.xml\"/></Relationships>",
    );
    let b = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        ("_rels/.rels", dup.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::DuplicateRelationshipId,
            ..
        })
    ));
}

#[test]
fn nfc_duplicate_parts_rejected() {
    // «й» целиком и «и» + U+0306 — одна часть после NFC.
    let a = "word/\u{439}.xml";
    let b = "word/\u{438}\u{306}.xml";
    let bytes = zip(&[
        ("[Content_Types].xml", CT_XML.as_bytes()),
        (
            "_rels/.rels",
            root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").as_bytes(),
        ),
        ("word/document.xml", DOC.as_bytes()),
        (a, b"1"),
        (b, b"2"),
    ]);
    assert!(matches!(
        open(&bytes),
        Err(DocxError::Opc {
            problem: OpcProblem::DuplicatePart,
            ..
        })
    ));
}

#[test]
fn truncated_and_mutated_files_do_not_panic() {
    let bytes = word_docx();
    for n in (0..bytes.len()).step_by(7) {
        let _ = open(&bytes[..n]);
    }
    let mut x = bytes.clone();
    for i in (0..x.len()).step_by(11) {
        let old = x[i];
        x[i] ^= 0xFF;
        let _ = open(&x);
        x[i] = old;
    }
}

fn docx_with(ct: &str, rels: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut v: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", ct.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("word/document.xml", DOC.as_bytes()),
    ];
    v.extend_from_slice(extra);
    zip(&v)
}

#[test]
fn percent_encoded_names_compare_equal() {
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml");
    // `%64` = `d`: две записи — одна часть.
    let b = docx_with(CT_XML, &rels, &[("word/%64ocument.xml", b"x")]);
    assert!(matches!(
        open(&b),
        Err(DocxError::Opc {
            problem: OpcProblem::DuplicatePart,
            ..
        })
    ));
    // Override с пробелом в имени и цель связи с %20
    let ct = CT_XML.replace(
        "</Types>",
        "<Override PartName=\"/word/a%20b.xml\" ContentType=\"text/x-a\"/></Types>",
    );
    let b = docx_with(&ct, &rels, &[("word/a b.xml", b"x")]);
    let p = open(&b).unwrap();
    assert_eq!(p.content_type("word/a b.xml"), Some("text/x-a"));
    assert_eq!(p.content_type("/word/a%20b.xml"), Some("text/x-a"));
    // цель в связи с %-кодированием находит часть
    let b = word_docx();
    let mut p = open(&b).unwrap();
    let r = p.relationships("word/document.xml").unwrap();
    assert_eq!(
        r[1].target,
        Target::Internal("word/media/image 1.png".into())
    );
    // двойное кодирование не раскрывается дважды
    assert_ne!(
        p.has_part("word/media/image%25201.png"),
        p.has_part("word/media/image 1.png")
    );
}

#[test]
fn bad_non_main_relationships_are_skipped_with_warning() {
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").replace(
        "</Relationships>",
        "<Relationship Id=\"rId9\" Type=\"urn:x\" Target=\"../../../x\"/><Relationship Id=\"rId8\" Type=\"urn:x\" Target=\"a.xml\" TargetMode=\"Weird\"/><Relationship Type=\"urn:x\" Target=\"a\"/></Relationships>",
    );
    let b = docx_with(CT_XML, &rels, &[]);
    let p = open(&b).unwrap();
    assert_eq!(p.warnings().len(), 3);
    assert_eq!(p.warnings()[0].code, "relationshipSkipped");
    // а связь officeDocument — строго
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml")
        .replace("Target=", "TargetMode=\"Weird\" Target=");
    assert!(open(&docx_with(CT_XML, &rels, &[])).is_err());
}

#[test]
fn content_types_duplicates_and_case() {
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml");
    let dup_default = CT_XML.replace(
        "</Types>",
        "<Default Extension=\"XML\" ContentType=\"a/b\"/></Types>",
    );
    assert!(open(&docx_with(&dup_default, &rels, &[])).is_err());
    let dup_override = CT_XML.replace(
        "</Types>",
        "<Override PartName=\"/WORD/document.xml\" ContentType=\"a/b\"/></Types>",
    );
    assert!(open(&docx_with(&dup_override, &rels, &[])).is_err());
    let upper = CT_XML.replace(
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        "Application/VND.openxmlformats-officedocument.wordprocessingml.Document.main+xml",
    );
    assert!(open(&docx_with(&upper, &rels, &[])).is_ok());
}

#[test]
fn unsupported_encoding_is_unsupported_format() {
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml");
    let ct = format!(
        "<?xml version=\"1.0\" encoding=\"windows-1251\"?>{}",
        CT_XML.split_once("?>").unwrap().1
    );
    let b = docx_with(&ct, &rels, &[]);
    let e = open(&b).err().unwrap();
    assert_eq!(e, DocxError::Unsupported(UnsupportedFormat::Encoding));
    assert_eq!(e.code(), "unsupported_format");
}

#[test]
fn ole_message_does_not_force_save_as() {
    let msg = UnsupportedFormat::OleContainer.message();
    assert!(msg.contains("пароль") && msg.contains(".doc"));
}

#[test]
fn missing_target_skipped_and_no_double_decoding() {
    let rels = root_rels(REL_OFFICE_DOCUMENT, "word/document.xml").replace(
        "</Relationships>",
        "<Relationship Id=\"rId2\" Type=\"urn:x\" Target=\"word/a%2541.xml\"/><Relationship Id=\"rId3\" Type=\"urn:x\" Target=\"word/%+A.xml\"/></Relationships>",
    );
    // Часть `word/A.xml` есть: `%2541` раскрывается один раз (`%41`), а не в `A`.
    let b = docx_with(CT_XML, &rels, &[("word/A.xml", b"x")]);
    let mut p = open(&b).unwrap();
    assert_eq!(p.warnings().len(), 2);
    assert_eq!(p.relationships("").unwrap().len(), 1);
}
