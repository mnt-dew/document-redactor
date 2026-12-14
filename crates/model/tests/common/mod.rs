//! Построитель документов для тестов модели.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rdk_model::{
    Ce, CeId, CeKind, CeNumber, Cell, Document, IdSource, Inline, NumberFormat, NumberSeparator,
    NumberSource, NumberSuffix, PageSetup, RunProps, SectionSetup, SeqIds, VMerge,
};

pub struct B {
    pub ids: SeqIds,
}

impl B {
    pub fn new() -> Self {
        Self { ids: SeqIds::new() }
    }

    pub fn id(&mut self) -> CeId {
        self.ids.next_id()
    }

    pub fn p(&mut self, text: &str) -> Ce {
        let content = if text.is_empty() {
            Vec::new()
        } else {
            vec![Inline::text(text)]
        };
        Ce::paragraph(self.id(), content)
    }

    pub fn ce(&mut self, kind: CeKind, children: Vec<Ce>) -> Ce {
        Ce::with_children(self.id(), kind, children)
    }

    /// Пункт с номером и одним абзацем.
    pub fn point(&mut self, n: &str) -> Ce {
        let p = self.p("Текст пункта.");
        let mut ce = self.ce(CeKind::Point, vec![p]);
        ce.number = Some(number(n));
        ce
    }

    pub fn subpoint(&mut self, n: &str, mut extra: Vec<Ce>) -> Ce {
        let mut children = vec![self.p("Текст подпункта;")];
        children.append(&mut extra);
        let mut ce = self.ce(CeKind::Subpoint, children);
        ce.number = Some(number(n));
        ce
    }

    pub fn section(&mut self, heading: Option<&str>, children: Vec<Ce>) -> Ce {
        let mut ce = self.ce(CeKind::Section, children);
        ce.heading = heading.map(|h| vec![Inline::text(h)]);
        ce
    }

    pub fn appendix(&mut self, children: Vec<Ce>) -> Ce {
        let mut ce = self.ce(CeKind::Appendix, children);
        ce.heading = Some(vec![Inline::text("Приложение")]);
        ce
    }

    /// Таблица `cols` × `rows` с одним абзацем в каждой ячейке.
    pub fn table(&mut self, cols: usize, rows: usize) -> Ce {
        let mut children = Vec::new();
        for _ in 0..cols {
            let mut c = self.ce(CeKind::TableColumn, Vec::new());
            c.width = Some(1_000_000);
            children.push(c);
        }
        for _ in 0..rows {
            let cells = (0..cols).map(|_| self.cell(1, None)).collect();
            children.push(self.row(cells));
        }
        self.ce(CeKind::Table, children)
    }

    pub fn cell(&mut self, span: u16, v_merge: Option<VMerge>) -> Cell {
        Cell {
            grid_span: span,
            v_merge,
            content: vec![self.p("ячейка")],
        }
    }

    pub fn row(&mut self, cells: Vec<Cell>) -> Ce {
        let mut r = self.ce(CeKind::TableRow, Vec::new());
        r.cells = Some(cells);
        r
    }
}

/// Номер с форматом, согласованным с текстом (иначе `validate()` даст `NumberTextInvalid`).
pub fn number(text: &str) -> CeNumber {
    use rdk_model::numbering::{NumberingRules, parse_insert_any, parse_label};
    let (format, base) = if let Ok(p) = parse_insert_any(text, NumberingRules::SUPERSET) {
        let b = (p.base_format != NumberFormat::DecimalMulti).then_some(p.base_format);
        (NumberFormat::Insert, b)
    } else {
        let f = [
            NumberFormat::Decimal,
            NumberFormat::DecimalMulti,
            NumberFormat::RussianLower,
            NumberFormat::LatinLower,
            NumberFormat::RomanUpper,
        ]
        .into_iter()
        .find(|&f| parse_label(f, text, NumberingRules::SUPERSET).is_ok())
        .unwrap_or(NumberFormat::Other);
        (f, None)
    };
    CeNumber {
        text: text.to_owned(),
        format,
        suffix: NumberSuffix::Dot,
        insert_style: None,
        insert_base_format: base,
        separator: NumberSeparator::Tab,
        run_props: None,
        word: None,
        source: NumberSource::Manual,
    }
}

pub fn bold(text: &str) -> Inline {
    Inline::Text {
        text: text.to_owned(),
        marks: RunProps {
            bold: Some(true),
            ..RunProps::default()
        },
        style: None,
        link: None,
    }
}

/// Документ с телом `body` и одним разделом с первой листовой СЕ.
pub fn doc(body: Vec<Ce>) -> Document {
    let mut d = Document::new();
    d.body = body;
    sections_from_first_leaf(&mut d);
    d
}

pub fn sections_from_first_leaf(d: &mut Document) {
    d.sections = d
        .section_leaves()
        .first()
        .map(|leaf| SectionSetup {
            starts_at: leaf.id,
            page: PageSetup::gost_a4(),
            title_page: false,
            headers: Default::default(),
            footers: Default::default(),
        })
        .into_iter()
        .collect();
}

/// Нарушенные правила (отсортированные, без повторов).
pub fn rules(d: &Document) -> Vec<rdk_model::Rule> {
    let mut r: Vec<_> = match d.validate() {
        Ok(()) => Vec::new(),
        Err(e) => e.into_iter().map(|i| i.rule).collect(),
    };
    r.sort();
    r.dedup();
    r
}
pub mod treegen;
