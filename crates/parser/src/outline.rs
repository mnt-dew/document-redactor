//! Текстовое описание дерева СЕ — `outline()` (формат `structure.txt` эталонов, `tests/golden/README.md`, п. 2а).
//!
//! Одна СЕ — одна строка, вложенность — 2 пробела на уровень. Строка: `<вид> [<номер>]
//! [«<наименование>»] [¶<число собственных абзацев>]`, затем статус (`[утратил силу]`,
//! `[исключён]`). Номер — `CeNumber.text` без знака после номера. Абзацы пунктов, подпунктов,
//! разделов и приложений отдельными строками не выводятся — только числом `¶N`; у заголовка,
//! шапки, преамбулы, подписей и корня абзацы перечисляются. Таблица — `table <строк>×<граф>`
//! (содержимое не выводится). Сноски и колонтитулы не выводятся.

use rdk_model::{Ce, CeKind, CeStatus, Document};

use crate::roles::plain_text;

/// Дерево основного текста документа в виде строк (каждая строка оканчивается `\n`).
pub fn outline(doc: &Document) -> String {
    let mut out = String::new();
    for ce in &doc.body {
        line(ce, 0, &mut out);
    }
    out
}

fn kind_name(k: CeKind) -> &'static str {
    match k {
        CeKind::Title => "title",
        CeKind::Header => "header",
        CeKind::Preamble => "preamble",
        CeKind::Section => "section",
        CeKind::Point => "point",
        CeKind::Subpoint => "subpoint",
        CeKind::Paragraph => "paragraph",
        CeKind::Table => "table",
        CeKind::TableRow => "tableRow",
        CeKind::TableColumn => "tableColumn",
        CeKind::Footnote => "footnote",
        CeKind::Appendix => "appendix",
        CeKind::Signatures => "signatures",
        CeKind::Other => "other",
    }
}

/// Абзацы СЕ этих видов считаются числом (`¶N`), а не строками.
fn counts_paragraphs(k: CeKind) -> bool {
    matches!(
        k,
        CeKind::Section | CeKind::Point | CeKind::Subpoint | CeKind::Appendix
    )
}

fn line(ce: &Ce, depth: usize, out: &mut String) {
    out.push_str(&"  ".repeat(depth));
    out.push_str(kind_name(ce.kind));
    if ce.kind == CeKind::Table {
        let rows = ce
            .children
            .iter()
            .filter(|c| c.kind == CeKind::TableRow)
            .count();
        let cols = ce
            .children
            .iter()
            .filter(|c| c.kind == CeKind::TableColumn)
            .count();
        out.push_str(&format!(" {rows}×{cols}\n"));
        return;
    }
    if let Some(n) = &ce.number {
        out.push(' ');
        out.push_str(&n.text);
    }
    if let Some(h) = &ce.heading {
        out.push_str(" «");
        out.push_str(&plain_text(h));
        out.push('»');
    }
    let counted = counts_paragraphs(ce.kind);
    if counted {
        let n = ce
            .children
            .iter()
            .filter(|c| c.kind == CeKind::Paragraph)
            .count();
        if n > 0 {
            out.push_str(&format!(" ¶{n}"));
        }
    }
    match ce.status {
        CeStatus::Active => {}
        CeStatus::Repealed => out.push_str(" [утратил силу]"),
        CeStatus::Excluded => out.push_str(" [исключён]"),
    }
    out.push('\n');
    for c in &ce.children {
        if counted && c.kind == CeKind::Paragraph {
            continue;
        }
        line(c, depth + 1, out);
    }
}
