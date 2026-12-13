//! Генератор корректных документов для свойств (S1-05, S1-08): общий для `validate_prop` и `rdk`.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::{B, bold, number, sections_from_first_leaf};
use rdk_model::{
    AssetId, Ce, CeId, CeKind, CeStatus, Cell, Document, FieldKind, HeaderFooter, HfId, HfRefs,
    Inline, LineRule, LineSpacing, ParagraphProps, RunProps, VMerge, mm,
};

/// Генератор корректного документа из последовательности выборов (исчерпанная
/// последовательность даёт нули — минимальные варианты, поэтому построение конечно).
pub struct Gen<'a> {
    s: &'a [u8],
    i: usize,
    b: B,
    footnotes: Vec<Ce>,
    asset: AssetId,
}

pub const ASSET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.png";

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
                    asset: self.asset.clone(),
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

pub fn gen_doc(seed: &[u8]) -> Document {
    gen_doc_with_asset(seed, AssetId::new(ASSET))
}

/// То же, но изображения ссылаются на вложение `asset`.
pub fn gen_doc_with_asset(seed: &[u8], asset: AssetId) -> Document {
    let mut g = Gen {
        s: seed,
        i: 0,
        b: B::new(),
        footnotes: Vec::new(),
        asset,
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

/// Поток выборов из байтов (исчерпанный даёт нули).
struct Pick<'a> {
    s: &'a [u8],
    i: usize,
}

impl Pick<'_> {
    fn n(&mut self, max: u8) -> u8 {
        let v = self.s.get(self.i).copied().unwrap_or(0);
        self.i += 1;
        v % (max + 1)
    }

    fn flag(&mut self) -> bool {
        self.n(1) == 1
    }

    fn opt(&mut self, pool: &[&str]) -> Option<String> {
        self.flag().then(|| self.word(pool))
    }

    fn word(&mut self, pool: &[&str]) -> String {
        pool[usize::from(self.n(u8::try_from(pool.len() - 1).unwrap()))].to_owned()
    }

    fn date(&mut self) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            1990 + u32::from(self.n(60)),
            1 + u32::from(self.n(11)),
            1 + u32::from(self.n(27))
        )
    }

    fn doc_ref(&mut self) -> rdk_model::DocRef {
        let id = self.word(&["doc-1", "a_b", "11111111-2222-4333-8444-555555555555", "x"]);
        rdk_model::DocRef {
            doc_id: id,
            label: self.word(&["ДС № 1", "Приказ № 5 от 01.02.2026", "ёж"]),
        }
    }
}

const WORDS: &[&str] = &[
    "Продавец",
    "ООО «Ромашка»",
    "г. Москва",
    "7701234567",
    "ё",
    "\u{103}",
];

/// Корректная карточка со случайными необязательными полями (стороны, связи, даты, теги).
pub fn gen_card(seed: &[u8]) -> rdk_model::DocumentCard {
    use rdk_model::{DocKind, DocStatus, DocumentCard, PartyExtract, PartyKind};
    let mut p = Pick { s: seed, i: 0 };
    let kinds = [
        DocKind::Dogovor,
        DocKind::DopSoglashenie,
        DocKind::Prikaz,
        DocKind::Other,
    ];
    let mut c = DocumentCard::new(kinds[usize::from(p.n(3))], p.word(WORDS));
    c.number = p.opt(&["1", "12/А", "№ 5"]);
    c.date = p.flag().then(|| p.date());
    c.place = p.opt(WORDS);
    c.status = [DocStatus::Draft, DocStatus::Signed, DocStatus::Repealed][usize::from(p.n(2))];
    c.in_force_from = p.flag().then(|| p.date());
    c.valid_until = p.flag().then(|| p.date());
    c.responsible = p.opt(WORDS);
    for _ in 0..p.n(3) {
        c.tags.push(p.word(WORDS));
    }
    for _ in 0..p.n(2) {
        let kind = [
            PartyKind::Person,
            PartyKind::Organization,
            PartyKind::Unknown,
        ][usize::from(p.n(2))];
        c.parties.push(PartyExtract {
            role: p.opt(WORDS),
            kind,
            name: p.opt(WORDS),
            representative: p.opt(WORDS),
            basis: p.opt(WORDS),
            id_document: p.opt(WORDS),
            ogrn: p.opt(WORDS),
            inn: p.opt(WORDS),
            kpp: p.opt(WORDS),
            address: p.opt(WORDS),
            sources: Vec::new(),
        });
    }
    for _ in 0..p.n(2) {
        let r = p.doc_ref();
        c.links.amends.push(r);
    }
    for _ in 0..p.n(2) {
        let r = p.doc_ref();
        c.links.amended_by.push(r);
    }
    for _ in 0..p.n(2) {
        let r = p.doc_ref();
        c.links.refers_to.push(r);
    }
    c
}

/// Корректный профиль: ГОСТ по умолчанию плюс случайные стили (`based_on` — только на
/// ранее созданный стиль того же вида, поэтому без циклов), цвета `RRGGBB`.
pub fn gen_profile(seed: &[u8]) -> rdk_model::StyleProfile {
    use rdk_model::{Style, StyleId, StyleKind, StyleProfile};
    let mut p = Pick { s: seed, i: 0 };
    let mut prof = StyleProfile::gost_default();
    let colors = ["000000", "FF0000", "1F2A3B", "ABCDEF"];
    prof.run_defaults.color = p.opt(&colors);
    let mut made: Vec<(StyleId, StyleKind)> = Vec::new();
    for i in 0..p.n(6) {
        let kind = if p.flag() {
            StyleKind::Paragraph
        } else {
            StyleKind::Character
        };
        let same: Vec<&StyleId> = made
            .iter()
            .filter(|(_, k)| *k == kind)
            .map(|(i, _)| i)
            .collect();
        let based_on = if p.flag() && !same.is_empty() {
            Some(same[usize::from(p.n(u8::try_from(same.len() - 1).unwrap()))].clone())
        } else if kind == StyleKind::Paragraph && p.flag() {
            Some(StyleId::new("normal"))
        } else {
            None
        };
        let mut s = Style {
            name: format!("Стиль {i}"),
            kind,
            based_on,
            paragraph: ParagraphProps::default(),
            run: RunProps {
                bold: p.flag().then_some(true),
                color: p.opt(&colors),
                size: p.flag().then(|| 20 + u16::from(p.n(20))),
                ..RunProps::default()
            },
        };
        if kind == StyleKind::Paragraph && p.flag() {
            s.paragraph.first_line = Some(mm(i32::from(p.n(20))));
            s.paragraph.keep_next = Some(true);
        }
        let id = StyleId::new(format!("st{i}"));
        made.push((id.clone(), kind));
        prof.styles.insert(id, s);
    }
    prof
}
