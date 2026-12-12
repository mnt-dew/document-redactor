//! Спайк S1-03 (план этапа 1): наш DOCX в Word — автонумерация и скрытые закладки.
//! Одноразовый пример, в поставку не входит; рабочий экспорт — S1-21/S1-22.
//! Требования: IO-7, MODEL-2. Риски этапа: R-1 (нумерация), R-2 (закладки), R-5 (файл
//! открывается в Word без сообщений). Порядок ручной проверки — `docs/research/docx-p1.md`.
//!
//! ```text
//! cargo run -p rdk-io-docx --example spike_docx -- write docs/research/docx-p1/s1-03-spike.docx
//! cargo run -p rdk-io-docx --example spike_docx -- read  <пересохранённый.docx>
//! ```
//!
//! `write` собирает DOCX из готовых XML-шаблонов:
//! - многоуровневый список `1.` / `1.1.` / `1.1.1.` (`w:num` 1);
//! - пункт-вставка с постоянным `lvlText` `5(1).` (отдельный `w:num` 2, ADR-0008 вариант «в»);
//! - 30 подпунктов `russianLower` с суффиксом `)` (`w:num` 3) — какие буквы покажет Word;
//! - скрытая закладка `_rdk_<uuid без дефисов>` на каждом абзаце основного текста;
//! - сноска и верхний колонтитул; именованные стили «Пункт», «Подпункт», «Абзац».
//!
//! `read` печатает абзацы файла (стиль, `numId`/`ilvl`, закладки), уровни `numbering.xml`
//! и сверку закладок с ожидаемыми: какие пережили пересохранение, какие потеряны или
//! повторяются, у каких абзацев закладки нет. Документ синтетический, ПДн в нём нет.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::process::ExitCode;

use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

type Error = Box<dyn std::error::Error>;

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Число подпунктов с буквами: больше 28 букв ряда, чтобы увидеть, что Word ставит после «я».
const LETTER_ITEMS: u32 = 30;

/// Автонумерация абзаца: экземпляр списка (`w:numId`) и уровень (`w:ilvl`).
#[derive(Clone, Copy)]
struct Num {
    id: u32,
    ilvl: u32,
}

/// Абзац основного текста шаблона.
struct Para {
    /// Номер, который мы ожидаем увидеть в Word ("" — без номера).
    expected: String,
    style: &'static str,
    num: Option<Num>,
    text: String,
    /// Ссылка на сноску 1 в конце абзаца.
    footnote: bool,
}

fn p(expected: &str, style: &'static str, num: Option<(u32, u32)>, text: &str) -> Para {
    Para {
        expected: expected.to_owned(),
        style,
        num: num.map(|(id, ilvl)| Num { id, ilvl }),
        text: text.to_owned(),
        footnote: false,
    }
}

/// Абзацы документа в порядке следования.
fn paragraphs() -> Vec<Para> {
    let mut v = vec![
        p(
            "",
            "Zagolovok",
            None,
            "ДОГОВОР № 1 (тестовый файл проверки S1-03)",
        ),
        p(
            "",
            "Abzac",
            None,
            "Тестовый документ без персональных данных. Номера пунктов поставлены \
             автонумерацией Word, а не набраны вручную.",
        ),
        p("1.", "Punkt", Some((1, 0)), "Первый пункт, уровень 1."),
        p("1.1.", "Punkt", Some((1, 1)), "Пункт 1.1, уровень 2."),
        p(
            "1.1.1.",
            "Podpunkt",
            Some((1, 2)),
            "Подпункт 1.1.1, уровень 3.",
        ),
        p(
            "1.1.2.",
            "Podpunkt",
            Some((1, 2)),
            "Подпункт 1.1.2, уровень 3.",
        ),
        Para {
            footnote: true,
            ..p("1.2.", "Punkt", Some((1, 1)), "Пункт 1.2 со сноской.")
        },
        p("", "Abzac", None, "Второй абзац пункта 1.2 (без номера)."),
        p("2.", "Punkt", Some((1, 0)), "Второй пункт."),
        p("2.1.", "Punkt", Some((1, 1)), "Пункт 2.1."),
        p("2.2.", "Punkt", Some((1, 1)), "Пункт 2.2."),
        p(
            "3.",
            "Punkt",
            Some((1, 0)),
            "Третий пункт. Подпункты с буквами (номер по порядку указан в тексте):",
        ),
    ];
    for i in 1..=LETTER_ITEMS {
        v.push(p(
            "?)",
            "Podpunkt",
            Some((3, 0)),
            &format!("подпункт по порядку № {i};"),
        ));
    }
    v.extend([
        p("4.", "Punkt", Some((1, 0)), "Четвертый пункт."),
        p("5.", "Punkt", Some((1, 0)), "Пятый пункт."),
        p(
            "5(1).",
            "Punkt",
            Some((2, 0)),
            "Пункт-вставка 5(1): номер постоянный, Word его не пересчитывает.",
        ),
        p(
            "6.",
            "Punkt",
            Some((1, 0)),
            "Шестой пункт: после вставки 5(1) нумерация продолжается с 6.",
        ),
        p("6.1.", "Punkt", Some((1, 1)), "Пункт 6.1."),
    ]);
    v
}

/// Детерминированный UUID вида v4 для абзаца `i` (в рабочем коде — `IdSource`, ADR-0006).
fn uuid_for(i: usize) -> String {
    format!("5d1c03a0-0000-4000-8000-{i:012x}")
}

/// Имя скрытой закладки СЕ (ADR-0008): `_rdk_` + UUID без дефисов, 37 символов (Word — до 40).
fn bookmark_name(uuid: &str) -> String {
    format!("_rdk_{}", uuid.replace('-', ""))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn content_types() -> String {
    let wml = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    format!(
        "{XML_DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/word/document.xml\" ContentType=\"{wml}.document.main+xml\"/>\
<Override PartName=\"/word/styles.xml\" ContentType=\"{wml}.styles+xml\"/>\
<Override PartName=\"/word/numbering.xml\" ContentType=\"{wml}.numbering+xml\"/>\
<Override PartName=\"/word/settings.xml\" ContentType=\"{wml}.settings+xml\"/>\
<Override PartName=\"/word/footnotes.xml\" ContentType=\"{wml}.footnotes+xml\"/>\
<Override PartName=\"/word/header1.xml\" ContentType=\"{wml}.header+xml\"/>\
<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
</Types>"
    )
}

fn package_rels() -> String {
    format!(
        "{XML_DECL}<Relationships xmlns=\"{PKG_REL_NS}\">\
<Relationship Id=\"rId1\" Type=\"{REL_NS}/officeDocument\" Target=\"word/document.xml\"/>\
<Relationship Id=\"rId2\" Type=\"{REL_NS}/extended-properties\" Target=\"docProps/app.xml\"/>\
</Relationships>"
    )
}

/// `docProps/app.xml` без автора и времени; `core.xml` не пишется (ADR-0008).
fn app_props() -> String {
    format!(
        "{XML_DECL}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\">\
<Application>Редакция</Application></Properties>"
    )
}

fn document_rels() -> String {
    format!(
        "{XML_DECL}<Relationships xmlns=\"{PKG_REL_NS}\">\
<Relationship Id=\"rId1\" Type=\"{REL_NS}/styles\" Target=\"styles.xml\"/>\
<Relationship Id=\"rId2\" Type=\"{REL_NS}/numbering\" Target=\"numbering.xml\"/>\
<Relationship Id=\"rId3\" Type=\"{REL_NS}/settings\" Target=\"settings.xml\"/>\
<Relationship Id=\"rId4\" Type=\"{REL_NS}/footnotes\" Target=\"footnotes.xml\"/>\
<Relationship Id=\"rId5\" Type=\"{REL_NS}/header\" Target=\"header1.xml\"/>\
</Relationships>"
    )
}

/// Стили по ТЗ 9 (Times New Roman 14, интервал 1,0, отступ 1,25 см, по ширине).
/// Порядок дочерних элементов — по схеме ECMA-376 (риск R-5).
fn styles() -> String {
    let para_style = |id: &str, name: &str, ppr: &str, rpr: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"{id}\">\
<w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>{ppr}{rpr}</w:style>"
        )
    };
    let first_line = "<w:pPr><w:ind w:firstLine=\"709\"/></w:pPr>";
    format!(
        "{XML_DECL}<w:styles xmlns:w=\"{W_NS}\">\
<w:docDefaults><w:rPrDefault><w:rPr>\
<w:rFonts w:ascii=\"Times New Roman\" w:eastAsia=\"Times New Roman\" w:hAnsi=\"Times New Roman\" w:cs=\"Times New Roman\"/>\
<w:sz w:val=\"28\"/><w:szCs w:val=\"28\"/><w:lang w:val=\"ru-RU\" w:eastAsia=\"ru-RU\" w:bidi=\"ar-SA\"/>\
</w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/><w:jc w:val=\"both\"/></w:pPr></w:pPrDefault>\
</w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
<w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\"><w:name w:val=\"Default Paragraph Font\"/><w:uiPriority w:val=\"1\"/><w:semiHidden/><w:unhideWhenUsed/></w:style>\
{zag}{punkt}{podpunkt}{abzac}\
<w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/>\
<w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/><w:basedOn w:val=\"DefaultParagraphFont\"/>\
<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Header\"><w:name w:val=\"header\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:jc w:val=\"right\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/></w:rPr></w:style>\
</w:styles>",
        zag = para_style(
            "Zagolovok",
            "Заголовок документа",
            "<w:pPr><w:jc w:val=\"center\"/></w:pPr>",
            "<w:rPr><w:b/><w:bCs/></w:rPr>"
        ),
        punkt = para_style("Punkt", "Пункт", first_line, ""),
        podpunkt = para_style("Podpunkt", "Подпункт", first_line, ""),
        abzac = para_style("Abzac", "Абзац", first_line, ""),
    )
}

/// Уровень списка: номер в начале красной строки (1,25 см), после номера — пробел.
fn lvl(ilvl: u32, fmt: &str, text: &str) -> String {
    format!(
        "<w:lvl w:ilvl=\"{ilvl}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/>\
<w:suff w:val=\"space\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/>\
<w:pPr><w:ind w:left=\"0\" w:firstLine=\"709\"/></w:pPr></w:lvl>"
    )
}

/// `numbering.xml`: все `abstractNum`, затем все `num` (порядок схемы).
fn numbering() -> String {
    format!(
        "{XML_DECL}<w:numbering xmlns:w=\"{W_NS}\">\
<w:abstractNum w:abstractNumId=\"0\"><w:nsid w:val=\"5D1C0301\"/><w:multiLevelType w:val=\"multilevel\"/>\
{l0}{l1}{l2}</w:abstractNum>\
<w:abstractNum w:abstractNumId=\"1\"><w:nsid w:val=\"5D1C0302\"/><w:multiLevelType w:val=\"singleLevel\"/>\
{ins}</w:abstractNum>\
<w:abstractNum w:abstractNumId=\"2\"><w:nsid w:val=\"5D1C0303\"/><w:multiLevelType w:val=\"singleLevel\"/>\
{letters}</w:abstractNum>\
<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>\
<w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num>\
<w:num w:numId=\"3\"><w:abstractNumId w:val=\"2\"/></w:num>\
</w:numbering>",
        l0 = lvl(0, "decimal", "%1."),
        l1 = lvl(1, "decimal", "%1.%2."),
        l2 = lvl(2, "decimal", "%1.%2.%3."),
        // Постоянный номер вставки: в lvlText нет %1, Word выводит текст как есть.
        ins = lvl(0, "decimal", "5(1)."),
        letters = lvl(0, "russianLower", "%1)"),
    )
}

fn settings() -> String {
    format!(
        "{XML_DECL}<w:settings xmlns:w=\"{W_NS}\">\
<w:defaultTabStop w:val=\"709\"/><w:characterSpacingControl w:val=\"doNotCompress\"/>\
<w:footnotePr><w:footnote w:id=\"-1\"/><w:footnote w:id=\"0\"/></w:footnotePr>\
<w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat>\
</w:settings>"
    )
}

fn footnotes() -> String {
    let sep = |kind: &str, id: i32, el: &str| {
        format!(
            "<w:footnote w:type=\"{kind}\" w:id=\"{id}\"><w:p><w:pPr><w:spacing w:after=\"0\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr>\
<w:r><w:{el}/></w:r></w:p></w:footnote>"
        )
    };
    format!(
        "{XML_DECL}<w:footnotes xmlns:w=\"{W_NS}\">{s}{c}\
<w:footnote w:id=\"1\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr>\
<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r>\
<w:r><w:t xml:space=\"preserve\"> Текст сноски к пункту 1.2.</w:t></w:r></w:p></w:footnote>\
</w:footnotes>",
        s = sep("separator", -1, "separator"),
        c = sep("continuationSeparator", 0, "continuationSeparator"),
    )
}

fn header() -> String {
    format!(
        "{XML_DECL}<w:hdr xmlns:w=\"{W_NS}\"><w:p><w:pPr><w:pStyle w:val=\"Header\"/></w:pPr>\
<w:r><w:t>Колонтитул: проверка S1-03</w:t></w:r></w:p></w:hdr>"
    )
}

/// Основной текст. Закладка охватывает содержимое абзаца: `pPr`, `bookmarkStart`, прогоны,
/// `bookmarkEnd` (CT_P допускает закладки среди прогонов).
fn document(paras: &[Para]) -> String {
    let mut body = String::new();
    for (i, para) in paras.iter().enumerate() {
        body.push_str("<w:p><w:pPr>");
        body.push_str(&format!("<w:pStyle w:val=\"{}\"/>", para.style));
        if let Some(n) = para.num {
            body.push_str(&format!(
                "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>",
                n.ilvl, n.id
            ));
        }
        body.push_str("</w:pPr>");
        body.push_str(&format!(
            "<w:bookmarkStart w:id=\"{i}\" w:name=\"{}\"/>",
            bookmark_name(&uuid_for(i))
        ));
        body.push_str(&format!(
            "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
            esc(&para.text)
        ));
        if para.footnote {
            body.push_str(
                "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"1\"/></w:r>",
            );
        }
        body.push_str(&format!("<w:bookmarkEnd w:id=\"{i}\"/></w:p>"));
    }
    // Лист A4, поля по ТЗ 9: левое 30 мм, правое 10 мм, верхнее и нижнее 20 мм.
    format!(
        "{XML_DECL}<w:document xmlns:w=\"{W_NS}\" xmlns:r=\"{R_NS}\"><w:body>{body}\
<w:sectPr><w:headerReference w:type=\"default\" r:id=\"rId5\"/>\
<w:pgSz w:w=\"11906\" w:h=\"16838\"/>\
<w:pgMar w:top=\"1134\" w:right=\"567\" w:bottom=\"1134\" w:left=\"1701\" w:header=\"709\" w:footer=\"709\" w:gutter=\"0\"/>\
<w:cols w:space=\"708\"/><w:docGrid w:linePitch=\"360\"/></w:sectPr>\
</w:body></w:document>"
    )
}

/// Части пакета в фиксированном порядке; `[Content_Types].xml` — первым.
fn parts() -> Vec<(&'static str, String)> {
    let paras = paragraphs();
    vec![
        ("[Content_Types].xml", content_types()),
        ("_rels/.rels", package_rels()),
        ("docProps/app.xml", app_props()),
        ("word/document.xml", document(&paras)),
        ("word/_rels/document.xml.rels", document_rels()),
        ("word/styles.xml", styles()),
        ("word/numbering.xml", numbering()),
        ("word/settings.xml", settings()),
        ("word/footnotes.xml", footnotes()),
        ("word/header1.xml", header()),
    ]
}

/// Собирает DOCX. Время записей — 1980-01-01 00:00 (без feature `time`), файл детерминирован.
fn build_docx() -> Result<Vec<u8>, Error> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6));
    for (name, xml) in parts() {
        zip.start_file(name, opts)?;
        zip.write_all(xml.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

// ---------------------------------------------------------------- чтение

/// Абзац основного текста прочитанного файла.
#[derive(Default)]
struct ReadPara {
    style: Option<String>,
    num_id: Option<String>,
    ilvl: Option<String>,
    bookmarks: Vec<String>,
    text: String,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attr(e: &BytesStart<'_>, key: &str) -> Result<Option<String>, Error> {
    for a in e.attributes() {
        let a = a?;
        if local(a.key.as_ref()) == key {
            return Ok(Some(
                a.normalized_value(XmlVersion::Implicit1_0)?.into_owned(),
            ));
        }
    }
    Ok(None)
}

/// Абзацы `w:body` (включая абзацы в таблицах). Закладка, стоящая между абзацами,
/// относится к следующему абзацу.
fn read_paragraphs(xml: &str) -> Result<Vec<ReadPara>, Error> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut out = Vec::new();
    let mut cur: Option<ReadPara> = None;
    let mut pending: Vec<String> = Vec::new();
    let mut in_text = false;
    loop {
        match reader.read_event()? {
            Event::Start(e) if local(e.name().as_ref()) == "p" => {
                cur = Some(ReadPara {
                    bookmarks: std::mem::take(&mut pending),
                    ..ReadPara::default()
                });
            }
            Event::Empty(e) if local(e.name().as_ref()) == "p" => {
                // Пустой абзац `<w:p/>`.
                out.push(ReadPara {
                    bookmarks: std::mem::take(&mut pending),
                    ..ReadPara::default()
                });
            }
            Event::End(e) if local(e.name().as_ref()) == "p" => {
                if let Some(para) = cur.take() {
                    out.push(para);
                }
            }
            Event::Start(e) | Event::Empty(e) => {
                let name = e.name();
                let ln = local(name.as_ref());
                match (ln, cur.as_mut()) {
                    ("bookmarkStart", Some(para)) => {
                        if let Some(n) = attr(&e, "name")? {
                            para.bookmarks.push(n);
                        }
                    }
                    ("bookmarkStart", None) => {
                        if let Some(n) = attr(&e, "name")? {
                            pending.push(n);
                        }
                    }
                    ("pStyle", Some(para)) => para.style = attr(&e, "val")?,
                    ("numId", Some(para)) => para.num_id = attr(&e, "val")?,
                    ("ilvl", Some(para)) => para.ilvl = attr(&e, "val")?,
                    ("t", Some(_)) => in_text = true,
                    _ => {}
                }
            }
            Event::Text(t) if in_text => {
                if let Some(para) = cur.as_mut() {
                    para.text.push_str(&t.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(r) if in_text => {
                if let Some(para) = cur.as_mut() {
                    if let Some(ch) = r.resolve_char_ref()? {
                        para.text.push(ch);
                    } else {
                        let s = match r.as_ref() {
                            "amp" => "&",
                            "lt" => "<",
                            "gt" => ">",
                            "quot" => "\"",
                            "apos" => "'",
                            _ => "",
                        };
                        para.text.push_str(s);
                    }
                }
            }
            Event::End(e) if local(e.name().as_ref()) == "t" => in_text = false,
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

/// Уровни `numbering.xml`: (abstractNumId, ilvl, numFmt, lvlText) и `num` → `abstractNum`.
struct NumberingSummary {
    levels: Vec<(String, String, String, String)>,
    nums: Vec<(String, String)>,
}

fn read_numbering(xml: &str) -> Result<NumberingSummary, Error> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut levels = Vec::new();
    let mut nums = Vec::new();
    let mut abs = String::new();
    let mut ilvl = String::new();
    let mut fmt = String::new();
    let mut text = String::new();
    let mut in_lvl = false;
    let mut num_id: Option<String> = None;
    loop {
        match reader.read_event()? {
            Event::Start(e) | Event::Empty(e) => match local(e.name().as_ref()) {
                "abstractNum" => abs = attr(&e, "abstractNumId")?.unwrap_or_default(),
                "lvl" => {
                    in_lvl = true;
                    ilvl = attr(&e, "ilvl")?.unwrap_or_default();
                    fmt.clear();
                    text.clear();
                }
                "numFmt" if in_lvl => fmt = attr(&e, "val")?.unwrap_or_default(),
                "lvlText" if in_lvl => text = attr(&e, "val")?.unwrap_or_default(),
                "num" => num_id = attr(&e, "numId")?,
                "abstractNumId" => {
                    if let Some(id) = num_id.take() {
                        nums.push((id, attr(&e, "val")?.unwrap_or_default()));
                    }
                }
                _ => {}
            },
            Event::End(e) if local(e.name().as_ref()) == "lvl" => {
                in_lvl = false;
                levels.push((abs.clone(), ilvl.clone(), fmt.clone(), text.clone()));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(NumberingSummary { levels, nums })
}

fn zip_part(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Option<String>, Error> {
    // Имена частей OPC сравниваются без учёта регистра (ADR-0005).
    let Some(idx) = (0..archive.len()).find(|&i| {
        archive
            .name_for_index(i)
            .is_some_and(|n| n.is_ok_and(|n| n.eq_ignore_ascii_case(name)))
    }) else {
        return Ok(None);
    };
    let mut s = String::new();
    archive.by_index(idx)?.read_to_string(&mut s)?;
    Ok(Some(s))
}

/// Итог сверки закладок с ожидаемыми.
struct BookmarkCheck {
    /// Ожидаемый номер → индексы абзацев, где найдена его закладка.
    found: BTreeMap<usize, Vec<usize>>,
    /// Ожидаемые абзацы, закладка которых не найдена.
    lost: Vec<usize>,
    /// Индексы абзацев прочитанного файла без закладки `_rdk_`.
    without: Vec<usize>,
}

fn check_bookmarks(read: &[ReadPara]) -> BookmarkCheck {
    let expected: BTreeMap<String, usize> = (0..paragraphs().len())
        .map(|i| (bookmark_name(&uuid_for(i)), i))
        .collect();
    let mut found: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut without = Vec::new();
    for (k, para) in read.iter().enumerate() {
        let mut any = false;
        for b in &para.bookmarks {
            // Word может сменить регистр имени закладки — сравниваем без учёта регистра.
            if let Some(&i) = expected.get(&b.to_ascii_lowercase()) {
                found.entry(i).or_default().push(k);
                any = true;
            }
        }
        if !any {
            without.push(k);
        }
    }
    let lost = (0..expected.len())
        .filter(|i| !found.contains_key(i))
        .collect();
    BookmarkCheck {
        found,
        lost,
        without,
    }
}

fn report(bytes: &[u8], out: &mut impl Write) -> Result<(), Error> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let doc = zip_part(&mut archive, "word/document.xml")?.ok_or("нет word/document.xml")?;
    let read = read_paragraphs(&doc)?;
    let expected = paragraphs();

    writeln!(out, "== Абзацы ({}):", read.len())?;
    for (k, para) in read.iter().enumerate() {
        let marks: Vec<String> = para
            .bookmarks
            .iter()
            .map(|b| {
                (0..expected.len())
                    .find(|&i| bookmark_name(&uuid_for(i)).eq_ignore_ascii_case(b))
                    .map_or_else(|| format!("{b} (чужая)"), |i| format!("#{i}"))
            })
            .collect();
        let preview: String = para.text.chars().take(50).collect();
        writeln!(
            out,
            "{k:3} стиль={:<10} num={}/{} закладки=[{}] «{preview}»",
            para.style.as_deref().unwrap_or("-"),
            para.num_id.as_deref().unwrap_or("-"),
            para.ilvl.as_deref().unwrap_or("-"),
            marks.join(", ")
        )?;
    }

    if let Some(num) = zip_part(&mut archive, "word/numbering.xml")? {
        let s = read_numbering(&num)?;
        writeln!(out, "== numbering.xml: num → abstractNum")?;
        for (n, a) in &s.nums {
            writeln!(out, "  num {n} → abstractNum {a}")?;
        }
        writeln!(
            out,
            "== numbering.xml: уровни (abstractNum, ilvl, numFmt, lvlText)"
        )?;
        for (a, l, f, t) in &s.levels {
            writeln!(out, "  {a} {l} {f} «{t}»")?;
        }
    }

    let c = check_bookmarks(&read);
    writeln!(out, "== Закладки _rdk_:")?;
    writeln!(
        out,
        "  ожидалось {}, найдено {}, потеряно {}, повторяются {}",
        expected.len(),
        c.found.len(),
        c.lost.len(),
        c.found.values().filter(|v| v.len() > 1).count()
    )?;
    for i in &c.lost {
        writeln!(
            out,
            "  потеряна #{i} (ожидался номер «{}»)",
            expected.get(*i).map_or("", |e| e.expected.as_str())
        )?;
    }
    for (i, ks) in c.found.iter().filter(|(_, v)| v.len() > 1) {
        writeln!(out, "  повтор #{i}: абзацы {ks:?}")?;
    }
    writeln!(out, "  абзацы без закладки _rdk_: {:?}", c.without)?;
    Ok(())
}

fn run() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["write", path] => {
            std::fs::write(path, build_docx()?)?;
            Ok(())
        }
        ["read", path] => {
            let bytes = std::fs::read(path)?;
            report(&bytes, &mut std::io::stdout().lock())
        }
        _ => Err("использование: spike_docx write <out.docx> | read <in.docx>".into()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("spike_docx: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_parts_are_well_formed_xml() {
        for (name, xml) in parts() {
            let mut r = quick_xml::Reader::from_str(&xml);
            loop {
                match r.read_event() {
                    Ok(Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("{name}: {e}"),
                }
            }
        }
    }

    #[test]
    fn deterministic_and_content_types_first() {
        let a = build_docx().unwrap();
        assert_eq!(a, build_docx().unwrap());
        let archive = ZipArchive::new(Cursor::new(a.as_slice())).unwrap();
        assert_eq!(
            archive.name_for_index(0).unwrap().unwrap(),
            "[Content_Types].xml"
        );
    }

    #[test]
    fn bookmark_names_fit_word_limit() {
        let name = bookmark_name(&uuid_for(0));
        assert_eq!(name.len(), 37);
        assert!(name.len() <= 40 && name.starts_with('_'));
    }

    #[test]
    fn own_file_round_trips_bookmarks_and_numbering() {
        let bytes = build_docx().unwrap();
        let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
        let doc = zip_part(&mut archive, "word/document.xml")
            .unwrap()
            .unwrap();
        let read = read_paragraphs(&doc).unwrap();
        let expected = paragraphs();
        assert_eq!(read.len(), expected.len());
        let c = check_bookmarks(&read);
        assert!(c.lost.is_empty() && c.without.is_empty());
        assert!(c.found.iter().all(|(i, ks)| ks == &vec![*i]));
        for (r, e) in read.iter().zip(&expected) {
            assert_eq!(r.style.as_deref(), Some(e.style));
            assert_eq!(r.num_id, e.num.map(|n| n.id.to_string()));
            assert_eq!(r.text, e.text);
        }

        let num = zip_part(&mut archive, "word/numbering.xml")
            .unwrap()
            .unwrap();
        let s = read_numbering(&num).unwrap();
        assert!(
            s.levels
                .contains(&("1".into(), "0".into(), "decimal".into(), "5(1).".into()))
        );
        assert!(
            s.levels
                .contains(&("2".into(), "0".into(), "russianLower".into(), "%1)".into()))
        );
        assert_eq!(s.nums.len(), 3);

        let mut out = Vec::new();
        report(&bytes, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("потеряно 0, повторяются 0"));
    }

    /// Закладка между абзацами (так её может переставить Word) относится к следующему абзацу.
    #[test]
    fn bookmark_between_paragraphs_goes_to_next() {
        let xml = format!(
            "<w:document xmlns:w=\"{W_NS}\"><w:body>\
<w:p><w:r><w:t>a</w:t></w:r></w:p>\
<w:bookmarkStart w:id=\"0\" w:name=\"_rdk_x\"/>\
<w:p><w:r><w:t>b</w:t></w:r><w:bookmarkEnd w:id=\"0\"/></w:p>\
</w:body></w:document>"
        );
        let read = read_paragraphs(&xml).unwrap();
        assert_eq!(read.len(), 2);
        assert!(read[0].bookmarks.is_empty());
        assert_eq!(read[1].bookmarks, vec!["_rdk_x".to_owned()]);
        assert_eq!(read[1].text, "b");
    }
}
