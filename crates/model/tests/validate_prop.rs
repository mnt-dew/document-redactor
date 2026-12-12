//! Свойства `validate()` (S1-05): случайное корректное дерево проходит проверку,
//! после случайной порчи — нет.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::{B, bold, number, sections_from_first_leaf};
use proptest::prelude::*;
use rdk_model::{Ce, CeId, CeKind, Cell, Document, Inline, VMerge};

/// Генератор корректного документа из последовательности выборов (исчерпанная
/// последовательность даёт нули — минимальные варианты, поэтому построение конечно).
struct Gen<'a> {
    s: &'a [u8],
    i: usize,
    b: B,
    footnotes: Vec<Ce>,
}

impl Gen<'_> {
    /// Число от 0 до `max` включительно.
    fn n(&mut self, max: u8) -> u8 {
        let v = self.s.get(self.i).copied().unwrap_or(0);
        self.i += 1;
        v % (max + 1)
    }

    fn para(&mut self, notes: bool) -> Ce {
        let mut content = match self.n(4) {
            0 => vec![Inline::text("Текст.")],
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
        Ce::paragraph(self.b.id(), content)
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
    // Иногда второй раздел — с последней листовой СЕ.
    let leaves: Vec<CeId> = d.section_leaves().iter().map(|c| c.id).collect();
    if leaves.len() > 1 && g.n(1) == 1 {
        let mut s = d.sections[0].clone();
        s.starts_at = leaves[leaves.len() - 1];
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

/// Порча, которая всегда нарушает хотя бы один инвариант.
fn corrupt(d: &mut Document, how: u8, k: usize) {
    let other_id = d.body[0].id;
    let fresh = CeId::parse("00000000-0000-4000-8000-ffffffffffff").unwrap();
    let x = nth_mut(d, k);
    match how % 7 {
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
