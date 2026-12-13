//! Общие помощники тестов содержимого DOCX (S1-13): сборка пакета и текстовый дамп
//! `SourceDocument` для снимков.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fmt::Write as _;

use rdk_io_docx::opc::REL_OFFICE_DOCUMENT;
use rdk_model::container::{Limits, Method, WriteEntry, write};
use rdk_model::{
    Inline, RunProps, SourceBlock, SourceCell, SourceDocument, SourceParagraph, SourceTable,
};

pub const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
pub const R: &str =
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
pub const MC: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
pub const W14: &str = r#"xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Default Extension="bmp" ContentType="image/bmp"/><Default Extension="emf" ContentType="image/x-emf"/><Default Extension="wmf" ContentType="image/x-wmf"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;

/// Части пакета DOCX.
#[derive(Default, Clone)]
pub struct Docx {
    pub body: String,
    pub styles: Option<String>,
    pub numbering: Option<String>,
    pub settings: Option<String>,
    /// `(имя части, содержимое)` темы; связь `theme` ведёт на неё.
    pub theme: Option<(String, String)>,
    /// Лишние части без связей: `(имя, содержимое)`.
    pub loose: Vec<(String, String)>,
    /// Дополнительные связи документа: `(id, type-суффикс, target, external)`.
    pub rels: Vec<(String, String, String, bool)>,
    /// Части, на которые ведут связи документа: `(id, тип связи, имя в word/, содержимое)`.
    pub parts: Vec<(String, String, String, Vec<u8>)>,
    /// Связи частей: `(имя части в word/, внутренность Relationships)`.
    pub part_rels: Vec<(String, String)>,
}

impl Docx {
    pub fn new(body: &str) -> Self {
        Self {
            body: body.to_owned(),
            ..Self::default()
        }
    }

    pub fn styles(mut self, xml: &str) -> Self {
        self.styles = Some(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:styles {W}>{xml}</w:styles>"#
        ));
        self
    }

    pub fn numbering(mut self, xml: &str) -> Self {
        self.numbering = Some(format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:numbering {W}>{xml}</w:numbering>"#
        ));
        self
    }

    pub fn link(mut self, id: &str, url: &str) -> Self {
        self.rels
            .push((id.to_owned(), "hyperlink".to_owned(), url.to_owned(), true));
        self
    }

    /// Часть пакета со связью из документа (колонтитул, сноски, изображение).
    pub fn part(mut self, id: &str, ty: &str, name: &str, data: &[u8]) -> Self {
        self.parts
            .push((id.to_owned(), ty.to_owned(), name.to_owned(), data.to_vec()));
        self
    }

    /// `word/footnotes.xml` (корень и пространства имён добавляются).
    pub fn footnotes(self, inner: &str) -> Self {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes {W} {R} {MC} {W14}>{inner}</w:footnotes>"#
        );
        self.part("rIdFn", "footnotes", "footnotes.xml", xml.as_bytes())
    }

    /// `word/endnotes.xml`.
    pub fn endnotes(self, inner: &str) -> Self {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:endnotes {W} {R} {MC} {W14}>{inner}</w:endnotes>"#
        );
        self.part("rIdEn", "endnotes", "endnotes.xml", xml.as_bytes())
    }

    /// Колонтитул: `kind` — `header` или `footer`.
    pub fn hf(self, id: &str, kind: &str, inner: &str) -> Self {
        let root = if kind == "header" { "hdr" } else { "ftr" };
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:{root} {W} {R} {MC} {W14}>{inner}</w:{root}>"#
        );
        self.part(id, kind, &format!("{kind}-{id}.xml"), xml.as_bytes())
    }

    /// Изображение `word/media/<name>` со связью `id`.
    pub fn image(self, id: &str, name: &str, data: &[u8]) -> Self {
        self.part(id, "image", &format!("media/{name}"), data)
    }

    /// Связь части (`name` — имя части в `word/`), например изображение колонтитула.
    pub fn part_rel(mut self, name: &str, rels_inner: &str) -> Self {
        self.part_rels
            .push((name.to_owned(), rels_inner.to_owned()));
        self
    }

    pub fn document_xml(&self) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document {W} {R} {MC} {W14}><w:body>{}</w:body></w:document>"#,
            self.body
        )
    }

    pub fn build(&self) -> Vec<u8> {
        self.build_with_document(&self.document_xml())
    }

    /// Пакет с произвольным текстом `document.xml`.
    pub fn build_with_document(&self, document: &str) -> Vec<u8> {
        let mut rels = String::new();
        let mut parts: Vec<(String, Vec<u8>)> = vec![
            ("[Content_Types].xml".into(), CT.as_bytes().to_vec()),
            (
                "_rels/.rels".into(),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL_OFFICE_DOCUMENT}" Target="word/document.xml"/></Relationships>"#
                )
                .into_bytes(),
            ),
            ("word/document.xml".into(), document.as_bytes().to_vec()),
        ];
        if let Some(s) = &self.styles {
            rels +=
                &format!(r#"<Relationship Id="rIdS" Type="{REL}/styles" Target="styles.xml"/>"#);
            parts.push(("word/styles.xml".into(), s.clone().into_bytes()));
        }
        if let Some(s) = &self.numbering {
            rels += &format!(
                r#"<Relationship Id="rIdN" Type="{REL}/numbering" Target="numbering.xml"/>"#
            );
            parts.push(("word/numbering.xml".into(), s.clone().into_bytes()));
        }
        if let Some(s) = &self.settings {
            rels += &format!(
                r#"<Relationship Id="rIdT" Type="{REL}/settings" Target="settings.xml"/>"#
            );
            parts.push(("word/settings.xml".into(), s.clone().into_bytes()));
        }
        if let Some((name, xml)) = &self.theme {
            rels += &format!(r#"<Relationship Id="rIdH" Type="{REL}/theme" Target="{name}"/>"#);
            parts.push((format!("word/{name}"), xml.clone().into_bytes()));
        }
        for (id, ty, name, data) in &self.parts {
            rels += &format!(r#"<Relationship Id="{id}" Type="{REL}/{ty}" Target="{name}"/>"#);
            parts.push((format!("word/{name}"), data.clone()));
        }
        for (name, inner) in &self.part_rels {
            let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
            let d = if dir.is_empty() {
                "word".to_owned()
            } else {
                format!("word/{dir}")
            };
            parts.push((
                format!("{d}/_rels/{file}.rels"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{inner}</Relationships>"#
                )
                .into_bytes(),
            ));
        }
        for (n, x) in &self.loose {
            parts.push((n.clone(), x.clone().into_bytes()));
        }
        for (id, ty, target, ext) in &self.rels {
            let mode = if *ext {
                r#" TargetMode="External""#
            } else {
                ""
            };
            rels += &format!(
                r#"<Relationship Id="{id}" Type="{REL}/{ty}" Target="{}"{mode}/>"#,
                target.replace('&', "&amp;")
            );
        }
        parts.push((
            "word/_rels/document.xml.rels".into(),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
            )
            .into_bytes(),
        ));
        let list: Vec<WriteEntry<'_>> = parts
            .iter()
            .map(|(n, d)| WriteEntry {
                name: n,
                data: d,
                method: Method::Deflated,
            })
            .collect();
        write(&list, &Limits::default()).unwrap()
    }
}

/// Абзац с одним фрагментом.
pub fn p(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

// ---------- дамп для снимков ----------

fn marks(m: &RunProps) -> String {
    let mut s = String::new();
    if m.bold == Some(true) {
        s += "b";
    }
    if m.italic == Some(true) {
        s += "i";
    }
    if let Some(u) = m.underline {
        let _ = write!(s, "u={u:?}");
    }
    if m.strike == Some(true) {
        s += "s";
    }
    if let Some(v) = m.vert_align {
        let _ = write!(s, "va={v:?}");
    }
    if let Some(f) = &m.font {
        let _ = write!(s, "f={f}");
    }
    if let Some(z) = m.size {
        let _ = write!(s, "z={z}");
    }
    if let Some(c) = &m.color {
        let _ = write!(s, "c={c}");
    }
    if let Some(h) = m.highlight {
        let _ = write!(s, "hl={h:?}");
    }
    if m.hidden == Some(true) {
        s += "H";
    }
    s
}

fn props(p: &rdk_model::ParagraphProps) -> String {
    let mut s = String::new();
    macro_rules! f {
        ($($n:ident),*) => { $( if let Some(v) = &p.$n { let _ = write!(s, "{}={v:?},", stringify!($n)); } )* };
    }
    f!(
        align,
        indent_left,
        indent_right,
        first_line,
        space_before,
        space_after,
        line_spacing,
        keep_next,
        keep_lines,
        page_break_before,
        widow_control
    );
    s
}

pub fn inlines(items: &[Inline]) -> String {
    let mut out = String::new();
    for i in items {
        match i {
            Inline::Text {
                text,
                marks: m,
                style,
                link,
            } => {
                let mut tags = marks(m);
                if let Some(st) = style {
                    let _ = write!(tags, "|st={st}");
                }
                if let Some(l) = link {
                    let _ = write!(tags, "|link={l}");
                }
                if tags.is_empty() {
                    let _ = write!(out, "«{text}»");
                } else {
                    let _ = write!(out, "«{text}»[{tags}]");
                }
            }
            Inline::Tab => out += "<tab>",
            Inline::LineBreak => out += "<br>",
            Inline::PageBreak => out += "<pagebreak>",
            Inline::Field { kind, result, .. } => {
                let _ = write!(out, "<field {kind:?} «{result}»>");
            }
            other => {
                let _ = write!(out, "<{other:?}>");
            }
        }
    }
    out
}

fn para(p: &SourceParagraph, ind: &str, out: &mut String) {
    let mut head = format!("{ind}P{}", p.index);
    if let Some(s) = &p.style {
        let _ = write!(head, " style={s}");
    }
    if let Some(k) = p.kind_hint {
        let _ = write!(head, " kind={k:?}");
    }
    if let Some(id) = p.id_hint {
        let _ = write!(head, " id={id}");
    }
    if p.bookmarks.len() > 1 {
        let _ = write!(head, " bookmarks={}", p.bookmarks.len());
    }
    if let Some(n) = &p.auto_number {
        let _ = write!(
            head,
            " num={:?}/{}/{}/{:?}",
            n.label, n.num_id, n.ilvl, n.suff
        );
    }
    if let Some(m) = &p.props.list_marker {
        let _ = write!(head, " bullet={m:?}");
    }
    let mut pr = p.props.clone();
    pr.list_marker = None;
    if !pr.is_empty() {
        let _ = write!(head, " props={{{}}}", props(&pr));
    }
    let _ = writeln!(out, "{head}: {}", inlines(&p.content));
}

fn cell(c: &SourceCell, ind: &str, out: &mut String) {
    let _ = writeln!(out, "{ind}cell span={} vmerge={:?}", c.grid_span, c.v_merge);
    blocks(&c.content, &format!("{ind}  "), out);
}

fn table(t: &SourceTable, ind: &str, out: &mut String) {
    let _ = writeln!(out, "{ind}T{} grid={:?}", t.index, t.grid);
    for r in &t.rows {
        let _ = writeln!(out, "{ind}  row");
        for c in &r.cells {
            cell(c, &format!("{ind}    "), out);
        }
    }
}

pub fn blocks(b: &[SourceBlock], ind: &str, out: &mut String) {
    for x in b {
        match x {
            SourceBlock::Paragraph(p) => para(p, ind, out),
            SourceBlock::Table(t) => table(t, ind, out),
        }
    }
}

/// Текстовый дамп документа: блоки, разделы, совместимость.
pub fn dump(d: &SourceDocument) -> String {
    let mut out = String::new();
    blocks(&d.blocks, "", &mut out);
    for s in &d.sections {
        let _ = writeln!(
            out,
            "SECTION first={} {}x{} {:?} margins={}/{}/{}/{} hf={}/{} titlePg={} break={:?}",
            s.first_block,
            s.page.width,
            s.page.height,
            s.page.orientation,
            s.page.margins.top,
            s.page.margins.right,
            s.page.margins.bottom,
            s.page.margins.left,
            s.page.header_distance,
            s.page.footer_distance,
            s.title_page,
            s.break_kind
        );
    }
    for s in &d.sections {
        let (h, f) = (&s.headers, &s.footers);
        if *h != Default::default() || *f != Default::default() {
            let _ = writeln!(
                out,
                "SECTION first={} headers={:?}/{:?}/{:?} footers={:?}/{:?}/{:?}",
                s.first_block, h.default, h.first, h.even, f.default, f.first, f.even
            );
        }
    }
    if d.compat != rdk_model::LayoutCompat::default() {
        let _ = writeln!(out, "COMPAT {:?}", d.compat);
    }
    if d.even_and_odd_headers {
        let _ = writeln!(out, "EVEN_AND_ODD_HEADERS");
    }
    for (i, f) in d.footnotes.iter().enumerate() {
        let _ = writeln!(out, "FOOTNOTE {i} id={}", f.id);
        blocks(&f.blocks, "  ", &mut out);
    }
    for (i, h) in d.headers_footers.iter().enumerate() {
        let _ = writeln!(out, "HF {i}");
        blocks(&h.blocks, "  ", &mut out);
    }
    out
}

/// Плоский текст абзацев документа (в порядке обхода, включая ячейки): абзац — строка.
/// Табуляция — `\t`, разрывы — `\n`, поле — его результат.
pub fn texts(d: &SourceDocument) -> Vec<String> {
    fn walk(b: &[SourceBlock], out: &mut Vec<String>) {
        for x in b {
            match x {
                SourceBlock::Paragraph(p) => out.push(plain(&p.content)),
                SourceBlock::Table(t) => {
                    for r in &t.rows {
                        for c in &r.cells {
                            walk(&c.content, out);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(&d.blocks, &mut out);
    out
}

pub fn plain(items: &[Inline]) -> String {
    let mut s = String::new();
    for i in items {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Tab => s.push('\t'),
            Inline::LineBreak | Inline::PageBreak => s.push('\n'),
            Inline::Field { result, .. } => s.push_str(result),
            _ => {}
        }
    }
    s
}
