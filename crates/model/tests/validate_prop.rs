//! Свойства `validate()` (S1-05): случайное корректное дерево проходит проверку,
//! после случайной порчи — нет.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, bold, number, sections_from_first_leaf};
use proptest::prelude::*;
use rdk_model::{
    AssetId, Ce, CeId, CeKind, CeStatus, Cell, Document, FieldKind, HeaderFooter, HfId, HfRefs,
    Inline, LineRule, LineSpacing, ParagraphProps, RunProps, VMerge, mm,
};

/// Генератор корректного документа из последовательности выборов (исчерпанная
/// последовательность даёт нули — минимальные варианты, поэтому построение конечно).
struct Gen<'a> {
    s: &'a [u8],
    i: usize,
    b: B,
    footnotes: Vec<Ce>,
}

const ASSET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.png";

impl Gen<'_> {
    /// Статус и прямое форматирование: допустимы у любой СЕ (MODEL-4).
    fn decorate(&mut self, ce: &mut Ce) {
        ce.status = match self.n(5) {
            1 => CeStatus::Repealed,
            2 => CeStatus::Excluded,
            _ => CeStatus::Active,
        };
        if self.n(3) == 3 {
            ce.props = ParagraphProps {
                indent_left: Some(mm(10)),
                first_line: Some(-mm(5)),
                space_before: Some(0),
                space_after: Some(mm(6)),
                line_spacing: Some(match self.n(2) {
                    0 => LineSpacing::SINGLE,
                    1 => LineSpacing {
                        rule: LineRule::Exact,
                        value: mm(6),
                    },
                    _ => LineSpacing {
                        rule: LineRule::AtLeast,
                        value: 1,
                    },
                }),
                list_marker: Some("–".to_owned()),
                ..ParagraphProps::default()
            };
        }
    }

    /// Число от 0 до `max` включительно.
    fn n(&mut self, max: u8) -> u8 {
        let v = self.s.get(self.i).copied().unwrap_or(0);
        self.i += 1;
        v % (max + 1)
    }

    fn para(&mut self, notes: bool) -> Ce {
        let mut content = match self.n(8) {
            5 => vec![
                Inline::text("см. "),
                Inline::Image {
                    asset: AssetId::new(ASSET),
                    width: mm(50),
                    height: mm(30),
                    alt: Some("схема".to_owned()),
                },
            ],
            6 => vec![
                Inline::Field {
                    kind: FieldKind::Page,
                    instruction: None,
                    result: "1".to_owned(),
                },
                Inline::Field {
                    kind: FieldKind::Other,
                    instruction: Some("DATE".to_owned()),
                    result: String::new(),
                },
            ],
            7 => vec![
                Inline::Text {
                    text: "сайт".to_owned(),
                    marks: RunProps {
                        size: Some(28),
                        color: Some("FF00A0".to_owned()),
                        font: Some("Times New Roman".to_owned()),
                        ..RunProps::default()
                    },
                    style: None,
                    link: Some("https://example.com/a".to_owned()),
                },
                Inline::text(" и почта"),
            ],
            0 | 8.. => vec![Inline::text("Текст.")],
            1 => Vec::new(),
            2 => vec![Inline::text("Продавец "), bold("обязан"), Inline::text(":")],
            3 => vec![Inline::text("а"), Inline::Tab, Inline::text("б")],
            _ => vec![Inline::text("строка"), Inline::LineBreak],
        };
        if notes && self.n(5) == 5 {
            let id = self.b.id();
            content.push(Inline::FootnoteRef { id });
            let p = self.b.p("Сноска.");
            self.footnotes
                .push(Ce::with_children(id, CeKind::Footnote, vec![p]));
        }
        let mut p = Ce::paragraph(self.b.id(), content);
        self.decorate(&mut p);
        p
    }

    fn table(&mut self, depth: u32) -> Ce {
        let cols = 1 + usize::from(self.n(2));
        let rows = 1 + usize::from(self.n(2));
        let merge = self.n(1) == 1;
        let mut children = Vec::new();
        for _ in 0..cols {
            children.push(Ce::new(self.b.id(), CeKind::TableColumn));
        }
        for r in 0..rows {
            let mut cells = Vec::new();
            let wide = cols >= 2 && !merge && self.n(1) == 1;
            let mut at = 0;
            while at < cols {
                let span = if wide && at == 0 { 2 } else { 1 };
                let v_merge = match (merge && at == 0, r) {
                    (false, _) => None,
                    (true, 0) => Some(VMerge::Restart),
                    (true, _) => Some(VMerge::Continue),
                };
                let content = if depth < 4 && self.n(4) == 4 {
                    vec![self.table(depth + 1)]
                } else {
                    vec![self.para(true)]
                };
                cells.push(Cell {
                    grid_span: span,
                    v_merge,
                    content,
                });
                at += usize::from(span);
            }
            let mut row = Ce::new(self.b.id(), CeKind::TableRow);
            row.cells = Some(cells);
            if self.n(3) == 3 {
                row.number = Some(number("1"));
            }
            self.decorate(&mut row);
            children.push(row);
        }
        Ce::with_children(self.b.id(), CeKind::Table, children)
    }

    fn other(&mut self) -> Ce {
        let mut children = vec![self.para(true)];
        if self.n(3) == 3 {
            children.push(self.table(1));
        }
        Ce::with_children(self.b.id(), CeKind::Other, children)
    }

    fn subpoint(&mut self, depth: u32) -> Ce {
        let mut children = vec![self.para(true)];
        for _ in 0..self.n(2) {
            children.push(match self.n(2) {
                0 if depth < 4 => self.subpoint(depth + 1),
                1 => self.table(1),
                _ => self.para(true),
            });
        }
        let mut ce = Ce::with_children(self.b.id(), CeKind::Subpoint, children);
        ce.number = Some(number("а"));
        self.decorate(&mut ce);
        ce
    }

    fn point(&mut self) -> Ce {
        let mut children = vec![self.para(true)];
        for _ in 0..self.n(3) {
            children.push(match self.n(3) {
                0 => self.subpoint(1),
                1 => self.table(1),
                2 => self.other(),
                _ => self.para(true),
            });
        }
        let mut ce = Ce::with_children(self.b.id(), CeKind::Point, children);
        ce.number = Some(number("1"));
        self.decorate(&mut ce);
        ce
    }

    fn section(&mut self, depth: u32) -> Ce {
        let mut children = Vec::new();
        for _ in 0..self.n(3) {
            children.push(match self.n(4) {
                0 if depth < 4 => self.section(depth + 1),
                1 => self.para(true),
                2 => self.table(1),
                3 => self.other(),
                _ => self.point(),
            });
        }
        let mut ce = Ce::with_children(self.b.id(), CeKind::Section, children);
        if ce.children.is_empty() || self.n(1) == 1 {
            ce.heading = Some(vec![Inline::text("Наименование")]);
        }
        if self.n(2) == 2 {
            ce.number = Some(number("I"));
        }
        self.decorate(&mut ce);
        ce
    }

    fn wrap(&mut self, kind: CeKind) -> Ce {
        let mut children = vec![self.para(false)];
        if kind != CeKind::Title && kind != CeKind::Preamble && self.n(1) == 1 {
            children.push(self.table(1));
        }
        Ce::with_children(self.b.id(), kind, children)
    }

    /// Потомки корня или приложения в порядке зон.
    fn zones(&mut self, appendix_depth: u32) -> Vec<Ce> {
        let mut out = Vec::new();
        for kind in [CeKind::Title, CeKind::Header, CeKind::Preamble] {
            if self.n(1) == 1 {
                out.push(self.wrap(kind));
            }
        }
        out.push(self.point());
        for _ in 0..self.n(4) {
            out.push(match self.n(4) {
                0 => self.section(1),
                1 => self.para(true),
                2 => self.table(1),
                3 => self.other(),
                _ => self.point(),
            });
        }
        if self.n(1) == 1 {
            out.push(self.wrap(CeKind::Signatures));
        }
        if appendix_depth < 3 {
            for _ in 0..self.n(2) {
                let children = self.zones(appendix_depth + 1);
                let mut a = Ce::with_children(self.b.id(), CeKind::Appendix, children);
                a.heading = Some(vec![Inline::text("Приложение")]);
                if self.n(1) == 1 {
                    a.number = Some(number("1"));
                }
                self.decorate(&mut a);
                out.push(a);
            }
        }
        if self.n(2) == 2 {
            out.push(self.other());
        }
        out
    }
}

fn gen_doc(seed: &[u8]) -> Document {
    let mut g = Gen {
        s: seed,
        i: 0,
        b: B::new(),
        footnotes: Vec::new(),
    };
    let mut d = Document::new();
    d.body = g.zones(0);
    d.footnotes = std::mem::take(&mut g.footnotes);
    sections_from_first_leaf(&mut d);
    // Колонтитулы: номер страницы по центру.
    for i in 0..g.n(2) {
        let id = g.b.id();
        let field = Inline::Field {
            kind: FieldKind::Page,
            instruction: None,
            result: "1".to_owned(),
        };
        let mut p = Ce::paragraph(id, vec![field]);
        p.props.align = Some(rdk_model::TextAlign::Center);
        d.headers_footers
            .insert(HfId::new(format!("h{i}")), HeaderFooter { blocks: vec![p] });
    }
    let hf_ids: Vec<HfId> = d.headers_footers.keys().cloned().collect();
    if let Some(h) = hf_ids.first() {
        d.sections[0].headers = HfRefs {
            default: Some(h.clone()),
            first: hf_ids.get(1).cloned(),
            even: None,
        };
        d.sections[0].footers.default = Some(h.clone());
        d.sections[0].title_page = g.n(1) == 1;
    }
    // Ещё до двух разделов — с более поздними листовыми СЕ (строго по порядку обхода).
    let leaves: Vec<CeId> = d.section_leaves().iter().map(|c| c.id).collect();
    let mut at = 0usize;
    for _ in 0..g.n(2) {
        at += 1 + usize::from(g.n(3));
        let Some(&id) = leaves.get(at) else { break };
        let mut s = d.sections[0].clone();
        s.starts_at = id;
        s.title_page = false;
        s.page.margins.left = mm(20 + i32::from(g.n(10)));
        d.sections.push(s);
    }
    d
}

/// СЕ основного дерева (без ячеек) по номеру в порядке обхода.
fn nth_mut(d: &mut Document, k: usize) -> &mut Ce {
    fn count(ces: &[Ce]) -> usize {
        ces.iter().map(|c| 1 + count(&c.children)).sum()
    }
    fn find(ces: &mut [Ce], mut k: usize) -> Result<&mut Ce, usize> {
        for c in ces {
            if k == 0 {
                return Ok(c);
            }
            k -= 1;
            let n = count(&c.children);
            if k < n {
                return find(&mut c.children, k);
            }
            k -= n;
        }
        Err(k)
    }
    let total = count(&d.body);
    find(&mut d.body, k % total).unwrap()
}

fn unreferenced_note() -> Ce {
    let p = Ce::paragraph(
        CeId::parse("00000000-0000-4000-8000-fffffffffffc").unwrap(),
        Vec::new(),
    );
    Ce::with_children(
        CeId::parse("00000000-0000-4000-8000-fffffffffffb").unwrap(),
        CeKind::Footnote,
        vec![p],
    )
}

/// Первая СЕ (абзац) в ячейке любой таблицы основного дерева.
fn first_cell_ce(ces: &mut [Ce]) -> Option<&mut Ce> {
    for c in ces {
        if let Some(cells) = &mut c.cells
            && let Some(p) = cells
                .iter_mut()
                .flat_map(|cell| cell.content.iter_mut())
                .next()
        {
            return Some(p);
        }
        if let Some(found) = first_cell_ce(&mut c.children) {
            return Some(found);
        }
    }
    None
}

/// Порча, которая всегда нарушает хотя бы один инвариант.
fn corrupt(d: &mut Document, how: u8, k: usize) {
    let other_id = d.body[0].id;
    let fresh = CeId::parse("00000000-0000-4000-8000-ffffffffffff").unwrap();
    let x = nth_mut(d, k);
    match how % 11 {
        // Повтор UUID.
        0 => {
            if x.id == other_id {
                x.children.push(Ce::paragraph(other_id, Vec::new()));
            } else {
                x.id = other_id;
            }
        }
        // Потомок у листа или `content` не у абзаца.
        1 => {
            if x.kind == CeKind::Paragraph {
                x.children.push(Ce::paragraph(fresh, Vec::new()));
            } else {
                x.content = Some(Vec::new());
            }
        }
        // Наименование не у раздела/приложения или ненормализованный текст.
        2 => {
            x.heading = Some(vec![Inline::text("и\u{0306}")]);
        }
        // Номер не на месте или пустой.
        3 => {
            let mut n = number("1");
            if matches!(
                x.kind,
                CeKind::Section
                    | CeKind::Point
                    | CeKind::Subpoint
                    | CeKind::Appendix
                    | CeKind::TableRow
            ) {
                n.text.clear();
            }
            x.number = Some(n);
        }
        // `cells` не у строки.
        4 => x.cells = Some(Vec::new()),
        // Сноска внутри дерева.
        5 => {
            let p = Ce::paragraph(fresh, Vec::new());
            let note = Ce::with_children(
                CeId::parse("00000000-0000-4000-8000-fffffffffffe").unwrap(),
                CeKind::Footnote,
                vec![p],
            );
            if x.kind == CeKind::Paragraph {
                x.children.push(note);
            } else {
                x.children.insert(0, note);
            }
        }
        // Ссылка с недопустимой схемой.
        6 => {
            let bad = Inline::Text {
                text: "x".to_owned(),
                marks: RunProps::default(),
                style: None,
                link: Some("javascript:alert(1)".to_owned()),
            };
            if x.kind == CeKind::Paragraph {
                x.content = Some(vec![bad]);
            } else {
                x.heading = Some(vec![bad]);
            }
        }
        // Порча в ячейке таблицы.
        7 => {
            if let Some(c) = first_cell_ce(&mut d.body) {
                c.content = Some(vec![Inline::text("и\u{0306}")]);
            } else {
                d.footnotes.push(unreferenced_note());
            }
        }
        // Порча в сноске.
        8 => {
            if let Some(p) = d.footnotes.first_mut().and_then(|f| f.children.first_mut()) {
                p.content = Some(vec![Inline::text("a\u{0007}")]);
            } else {
                d.footnotes.push(unreferenced_note());
            }
        }
        // Порча в колонтитуле или ссылка на отсутствующий колонтитул.
        9 => {
            if let Some(p) = d
                .headers_footers
                .values_mut()
                .next()
                .and_then(|h| h.blocks.first_mut())
            {
                p.content = Some(vec![Inline::FootnoteRef { id: fresh }]);
            } else {
                d.sections[0].headers.default = Some(HfId::new("нет такого"));
            }
        }
        // Значение вне диапазона.
        10 => {
            x.props.line_spacing = Some(LineSpacing {
                rule: LineRule::Auto,
                value: 0,
            });
        }
        // Сноска без ссылки.
        _ => {
            let p = Ce::paragraph(fresh, Vec::new());
            d.footnotes.push(Ce::with_children(
                CeId::parse("00000000-0000-4000-8000-fffffffffffd").unwrap(),
                CeKind::Footnote,
                vec![p],
            ));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn random_valid_tree_passes(seed in proptest::collection::vec(any::<u8>(), 0..400)) {
        let d = gen_doc(&seed);
        prop_assert_eq!(d.validate(), Ok(()));
    }

    #[test]
    fn json_roundtrip_keeps_valid_tree(seed in proptest::collection::vec(any::<u8>(), 0..400)) {
        let d = gen_doc(&seed);
        let json = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&back, &d);
        prop_assert_eq!(back.validate(), Ok(()));
    }

    #[test]
    fn corrupted_tree_fails(
        seed in proptest::collection::vec(any::<u8>(), 0..400),
        how in any::<u8>(),
        k in any::<usize>(),
    ) {
        let mut d = gen_doc(&seed);
        corrupt(&mut d, how, k);
        prop_assert!(d.validate().is_err());
    }
}
