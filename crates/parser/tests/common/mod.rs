//! Построитель синтетических `SourceDocument` для тестов дерева СЕ (S1-16). Данные вымышленные.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use rdk_model::{
    CeId, CeKind, Inline, ParagraphProps, RdkBookmark, RunProps, SourceBlock, SourceCell,
    SourceDocument, SourceFootnote, SourceParagraph, SourceRow, SourceTable, TextAlign,
};

pub fn id(n: u32) -> CeId {
    CeId::parse(&format!("00000000-0000-4000-8000-{n:012}")).expect("UUID")
}

#[derive(Default)]
pub struct B {
    pub blocks: Vec<SourceBlock>,
    pub footnotes: Vec<SourceFootnote>,
    next: u32,
}

impl B {
    pub fn new() -> Self {
        Self::default()
    }

    fn take(&mut self) -> u32 {
        let n = self.next;
        self.next += 1;
        n
    }

    pub fn raw(&mut self, mut p: SourceParagraph) -> &mut Self {
        p.index = self.take();
        self.blocks.push(SourceBlock::Paragraph(p));
        self
    }

    /// Обычный абзац.
    pub fn p(&mut self, text: &str) -> &mut Self {
        self.raw(para(text_inlines(text)))
    }

    /// Жирный абзац по центру (заголовок).
    pub fn head(&mut self, text: &str) -> &mut Self {
        let mut p = para(vec![bold(text)]);
        p.props.align = Some(TextAlign::Center);
        self.raw(p)
    }

    /// Жирный абзац без выравнивания.
    pub fn bold(&mut self, text: &str) -> &mut Self {
        self.raw(para(vec![bold(text)]))
    }

    /// Абзац с закладками `_rdk…` (от внешней СЕ к внутренней).
    pub fn pb(&mut self, text: &str, bms: &[(u32, Option<CeKind>)]) -> &mut Self {
        let mut p = para(vec![Inline::text(text)]);
        p.bookmarks = bms
            .iter()
            .map(|(n, k)| RdkBookmark {
                id: id(*n),
                kind: *k,
                duplicate: false,
            })
            .collect();
        p.id_hint = p.bookmarks.last().map(|b| b.id);
        p.kind_hint = p.bookmarks.last().and_then(|b| b.kind);
        self.raw(p)
    }

    pub fn table(&mut self, rows: &[&[&str]]) -> &mut Self {
        let index = self.take();
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(1);
        let rows = rows
            .iter()
            .map(|r| SourceRow {
                cells: r
                    .iter()
                    .map(|t| SourceCell {
                        grid_span: 1,
                        v_merge: None,
                        content: vec![SourceBlock::Paragraph({
                            let mut p = para(vec![Inline::text(*t)]);
                            p.index = self.take();
                            p
                        })],
                    })
                    .collect(),
            })
            .collect();
        self.blocks.push(SourceBlock::Table(SourceTable {
            index,
            grid: vec![Some(1_000_000); cols],
            rows,
        }));
        self
    }

    pub fn src(&self) -> SourceDocument {
        SourceDocument {
            blocks: self.blocks.clone(),
            footnotes: self.footnotes.clone(),
            ..SourceDocument::default()
        }
    }
}

pub fn para(content: Vec<Inline>) -> SourceParagraph {
    SourceParagraph {
        index: 0,
        content,
        style: None,
        props: ParagraphProps::default(),
        auto_number: None,
        id_hint: None,
        kind_hint: None,
        bookmarks: Vec::new(),
        outline_level: None,
    }
}

pub fn bold(s: &str) -> Inline {
    Inline::Text {
        text: s.to_owned(),
        marks: RunProps {
            bold: Some(true),
            ..RunProps::default()
        },
        style: None,
        link: None,
    }
}

/// Текст с табуляциями: каждая `\t` — атом `Inline::Tab`.
pub fn text_inlines(s: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    for (i, part) in s.split('\t').enumerate() {
        if i > 0 {
            out.push(Inline::Tab);
        }
        if !part.is_empty() {
            out.push(Inline::text(part));
        }
    }
    out
}

impl B {
    /// Абзац с закладками по готовым UUID.
    pub fn pbi(&mut self, text: &str, bms: &[(CeId, Option<CeKind>)]) -> &mut Self {
        let mut p = para(vec![Inline::text(text)]);
        p.bookmarks = bms
            .iter()
            .map(|(i, k)| RdkBookmark {
                id: *i,
                kind: *k,
                duplicate: false,
            })
            .collect();
        p.id_hint = p.bookmarks.last().map(|b| b.id);
        p.kind_hint = p.bookmarks.last().and_then(|b| b.kind);
        self.raw(p)
    }
}
